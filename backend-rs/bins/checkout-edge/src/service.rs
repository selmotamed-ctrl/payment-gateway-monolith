//! The checkout edge request pipeline.
//!
//! Port of `checkout-back/index.ts` and `checkout-back/api/public/*`:
//! * the global JSON/urlencoded parser runs after the pay limiter and before the API router;
//! * the inbound router runs before both, with its own method guard, raw parser and two limiters;
//! * every handler forwards to the core with `callCore`/`callCoreRaw`/`proxyCoreStream` semantics;
//! * the SSE route relays the core stream and enforces `MAX_STREAMS_PER_IP`.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures_util::{Stream, StreamExt};
use ntex::http::{HeaderMap, Method, StatusCode};
use ntex::util::Bytes as NtexBytes;
use ntex::web::HttpResponse;
use pg_edge::{digest_key_part, resolve_client_ip};
use pg_http::{FixedWindowLimiter, RateDecision};
use pg_upstream::{CoreMethod, Plane, PoolError, QueryValue};

use crate::body::{read_decoded, read_request_body, BodyReadCounter, ParsedBody};
use crate::config::CheckoutConfig;
use crate::core::{CoreCall, CoreClient, CoreResponse, StreamBody};
use crate::error::{
    map_core_http_error, parse_json_buffer, to_public_inbound_error, EdgeFailure, INBOUND_REJECTED,
    INBOUND_UNAVAILABLE,
};
use crate::inbound::{
    inbound_limiter_keys, pick_forwardable_headers, translate_inbound_environment,
    CoreInboundEnvironment,
};
use crate::monetary::assert_no_monetary_fields;
use crate::routes::{
    has_prefix_segments, is_health_path, iter_path_segments, Route, RouteMatch, INBOUND_PREFIX,
    PAY_PREFIX,
};
use crate::validation::{
    parse_cancel, parse_capture, parse_client_event, parse_confirm, parse_inbound_params,
    parse_initiate, parse_resend, parse_sandbox_create, parse_sandbox_patch,
    parse_sandbox_simulate, validate_attempt_id, validate_attempt_token, validate_link_key,
    validate_public_id,
};

/// The inbound webhook timeout (`checkout-back/api/public/inbound.ts` `timeoutMs: 10_000`).
pub const INBOUND_TIMEOUT: Duration = Duration::from_secs(10);
/// The checkout status stream deadline (chapter 2 §23).
pub const STATUS_STREAM_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// A request as the edge sees it, before any body has been read.
#[derive(Debug, Clone)]
pub struct RequestMeta {
    pub method: Method,
    /// The raw request path (no query string), exactly as `req.path` returns it.
    pub path: String,
    /// The raw query string without the leading `?`.
    pub query: String,
    pub headers: HeaderMap,
    pub peer: Option<SocketAddr>,
    pub request_id: String,
}

impl RequestMeta {
    /// The resolved client address (`TRUSTED_PROXY_CIDRS`; never a raw header from an untrusted
    /// peer).
    #[must_use]
    pub fn client_ip(&self, config: &CheckoutConfig) -> Option<IpAddr> {
        self.peer.map(|peer| {
            let real = self
                .headers
                .get("x-real-ip")
                .and_then(|value| value.to_str().ok());
            let client = self
                .headers
                .get("x-real-client-ip")
                .and_then(|value| value.to_str().ok());
            resolve_client_ip(peer.ip(), &config.trusted_proxies, real, client)
        })
    }

    /// The `x-real-client-ip` value forwarded to core (empty when the peer is unknown).
    #[must_use]
    pub fn client_ip_string(&self, config: &CheckoutConfig) -> String {
        self.client_ip(config)
            .map_or_else(String::new, |address| address.to_string())
    }

    #[must_use]
    pub fn user_agent(&self) -> String {
        self.headers
            .get(ntex::http::header::USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    }

    /// The raw path segments (for mount detection and inbound channel keys).
    #[must_use]
    pub fn segments(&self) -> Vec<String> {
        crate::routes::path_segments(&self.path)
    }
}

/// The three top-level pipeline classes of the TS app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classification {
    /// `app.get("/health")`, before both body parsers.
    Health,
    /// `app.use("/api/v1/inbound", inboundRouter)`, before the pay limiter and the parsers.
    Inbound,
    /// Everything else: pay limiter (when mounted) → JSON/urlencoded → api router → 404.
    Api,
}

/// A per-IP stream slot; dropping it releases the slot (request end, client abort or upstream
/// error).
pub struct StreamSlot {
    service: Arc<EdgeService>,
    key: String,
}

impl std::fmt::Debug for StreamSlot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StreamSlot")
            .field("key", &self.key)
            .finish()
    }
}

impl Drop for StreamSlot {
    fn drop(&mut self) {
        let mut slots = self
            .service
            .streams
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = slots.get(&self.key).copied().unwrap_or(1);
        if current <= 1 {
            slots.remove(&self.key);
        } else {
            slots.insert(self.key.clone(), current - 1);
        }
    }
}

struct GuardedStream {
    inner: Pin<Box<dyn Stream<Item = Result<NtexBytes, io::Error>> + Send + 'static>>,
    _slot: StreamSlot,
}

impl Stream for GuardedStream {
    type Item = Result<NtexBytes, io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

/// Edge fixed-window limiter: shared Redis counter when available, bounded process-local
/// fallback otherwise.
struct EdgeLimiter {
    local: FixedWindowLimiter,
    shared: Option<(String, pg_redis::DistributedFixedWindow)>,
    window: std::time::Duration,
}

impl EdgeLimiter {
    fn new(
        shared: &pg_redis::DistributedFixedWindow,
        namespace: &str,
        window: std::time::Duration,
        max_keys: usize,
    ) -> Self {
        Self {
            local: FixedWindowLimiter::new(window, max_keys),
            shared: Some((namespace.to_owned(), shared.clone())),
            window,
        }
    }

    async fn check(&self, key: &str, limit: u64) -> RateDecision {
        if let Some((namespace, distributed)) = &self.shared {
            let window_ms = u64::try_from(self.window.as_millis())
                .unwrap_or(u64::MAX)
                .max(1);
            if let Some(decision) = distributed
                .hit(&format!("{namespace}:{key}"), window_ms, limit)
                .await
            {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_secs())
                    .unwrap_or(0);
                return RateDecision {
                    allowed: decision.allowed,
                    limit: decision.limit,
                    remaining: decision.remaining,
                    retry_after_seconds: decision.retry_after_seconds,
                    reset_epoch_seconds: now
                        + if decision.allowed {
                            decision
                                .retry_after_seconds
                                .max(self.window.as_secs().max(1))
                        } else {
                            decision.retry_after_seconds.max(1)
                        },
                };
            }
        }
        self.local.check(key, limit)
    }
}

/// The checkout edge.
pub struct EdgeService {
    config: Arc<CheckoutConfig>,
    core: Arc<CoreClient>,
    metrics: Arc<pg_http::metrics::HttpMetricsRegistry>,
    pay_limiter: EdgeLimiter,
    return_limiter: EdgeLimiter,
    certificate_limiter: EdgeLimiter,
    inbound_client_limiter: EdgeLimiter,
    inbound_channel_limiter: EdgeLimiter,
    streams: Mutex<HashMap<String, usize>>,
    body_reads: BodyReadCounter,
    started: Instant,
    stream_sequence: AtomicU64,
}

impl std::fmt::Debug for EdgeService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EdgeService")
            .field("config", &self.config)
            .field("core", &self.core)
            .finish_non_exhaustive()
    }
}

impl EdgeService {
    #[must_use]
    pub fn new(config: Arc<CheckoutConfig>, core: Arc<CoreClient>) -> Self {
        let distributed = pg_redis::DistributedFixedWindow::new(
            config.redis_url.clone(),
            config.redis_tls.clone(),
        );
        Self {
            pay_limiter: EdgeLimiter::new(
                &distributed,
                "checkout:pay",
                config.pay_rate_limit_window,
                50_000,
            ),
            return_limiter: EdgeLimiter::new(
                &distributed,
                "checkout:return",
                config.pay_rate_limit_window,
                50_000,
            ),
            certificate_limiter: EdgeLimiter::new(
                &distributed,
                "checkout:certificate",
                config.pay_rate_limit_window,
                50_000,
            ),
            inbound_client_limiter: EdgeLimiter::new(
                &distributed,
                "checkout:inbound-client",
                config.inbound_rate_limit_window,
                50_000,
            ),
            inbound_channel_limiter: EdgeLimiter::new(
                &distributed,
                "checkout:inbound-channel",
                config.inbound_rate_limit_window,
                50_000,
            ),
            config,
            core,
            metrics: Arc::new(pg_http::metrics::HttpMetricsRegistry::new(
                crate::server::METRICS_PREFIX,
            )),
            streams: Mutex::new(HashMap::new()),
            body_reads: BodyReadCounter::default(),
            started: Instant::now(),
            stream_sequence: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub fn config(&self) -> &Arc<CheckoutConfig> {
        &self.config
    }

    /// Process-wide HTTP metrics (`METRICS_BIND` listener; independent of core).
    #[must_use]
    pub fn metrics(&self) -> &Arc<pg_http::metrics::HttpMetricsRegistry> {
        &self.metrics
    }

    #[must_use]
    pub fn core(&self) -> &Arc<CoreClient> {
        &self.core
    }

    /// Test hook: how many body reads have started (proves a limiter ran before the body).
    #[must_use]
    pub fn body_reads(&self) -> u64 {
        self.body_reads.get()
    }

    /// Test hook: stream slots currently open for one address.
    #[must_use]
    pub fn active_streams(&self, ip: &str) -> usize {
        self.streams
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(ip)
            .copied()
            .unwrap_or(0)
    }

    #[must_use]
    pub fn started(&self) -> Instant {
        self.started
    }

    #[must_use]
    pub fn classify(&self, meta: &RequestMeta) -> Classification {
        if (meta.method == Method::GET || meta.method == Method::HEAD) && is_health_path(&meta.path)
        {
            return Classification::Health;
        }
        if has_prefix_segments(&meta.path, INBOUND_PREFIX) {
            return Classification::Inbound;
        }
        Classification::Api
    }

    /// `app.use("/api/v1/pay", payLimiter)`: runs before the JSON parser for any path under the
    /// mount, including an unknown sub-path.
    pub async fn check_pay_limiter(&self, meta: &RequestMeta) -> Option<HttpResponse> {
        if !has_prefix_segments(&meta.path, PAY_PREFIX) {
            return None;
        }
        let key = self.config.limiter_key(meta.client_ip(&self.config));
        let decision = self
            .pay_limiter
            .check(&key, self.config.pay_rate_limit_max)
            .await;
        (!decision.allowed).then(|| {
            rate_limited_response(
                EdgeFailure::rate_limited("Too many checkout requests, please retry later"),
                decision,
                self.config.pay_rate_limit_window.as_secs().max(1),
                // `checkout-back/api/public/pay.ts` uses `standardHeaders: true`.
                true,
            )
        })
    }

    /// `GET /health` (`app.get` before the parsers).
    #[must_use]
    pub fn health(&self) -> HttpResponse {
        let body = pg_http::EdgeHealth::new(
            "checkout-back",
            &self.config.release,
            &self.config.commit,
            self.started.elapsed().as_secs(),
        );
        json_response(
            StatusCode::OK,
            &serde_json::to_value(body).unwrap_or_default(),
        )
    }

    /// The global body parser (`express.json` + `express.urlencoded`). Returns
    /// [`ParsedBody::Missing`] when no parser matches the content type.
    pub async fn read_body(
        &self,
        meta: &RequestMeta,
        payload: ntex::web::types::Payload,
    ) -> Result<ParsedBody, EdgeFailure> {
        read_request_body(
            payload,
            &meta.headers,
            self.config.json_limit,
            Some(&self.body_reads),
        )
        .await
    }

    /// `POST|GET /api/v1/inbound/:gateway/:env/:pathToken` and the router-level guards.
    pub async fn handle_inbound(
        self: &Arc<Self>,
        meta: RequestMeta,
        payload: ntex::web::types::Payload,
    ) -> HttpResponse {
        // The method guard is the first router middleware.
        if !matches!(meta.method, Method::GET | Method::HEAD | Method::POST) {
            let mut response = HttpResponse::builder(StatusCode::METHOD_NOT_ALLOWED);
            response.header("allow", "GET, HEAD, POST");
            return response
                .content_type("application/json; charset=utf-8")
                .body(
                    serde_json::to_vec(&serde_json::json!({
                        "code": "METHOD_NOT_ALLOWED",
                        "message": "Only GET and POST are accepted",
                    }))
                    .unwrap_or_default(),
                );
        }

        let inbound_segments: Vec<&str> = iter_path_segments(&meta.path).skip(3).collect();
        // The limiter is keyed on the raw path (Express `req.path`), the validation and the core
        // path use the `decodeURIComponent` form.
        let client_key = self.config.limiter_key(meta.client_ip(&self.config));
        let keys = inbound_limiter_keys(&client_key, &inbound_segments);

        let client_limit = self.config.inbound_rate_limit_max.saturating_mul(5);
        let client_decision = self
            .inbound_client_limiter
            .check(&keys.client, client_limit)
            .await;
        if !client_decision.allowed {
            // `checkout-back/api/public/inbound.ts` sets `standardHeaders: false` on the coarse
            // per-address ceiling, so it emits no `RateLimit-*` and no `Retry-After`.
            return rate_limited_response(
                EdgeFailure::rate_limited("Inbound webhook rate limit exceeded"),
                client_decision,
                self.config.inbound_rate_limit_window.as_secs().max(1),
                false,
            );
        }
        let channel_decision = self
            .inbound_channel_limiter
            .check(&keys.channel, self.config.inbound_rate_limit_max)
            .await;
        if !channel_decision.allowed {
            return rate_limited_response(
                EdgeFailure::rate_limited("Inbound webhook rate limit exceeded"),
                channel_decision,
                self.config.inbound_rate_limit_window.as_secs().max(1),
                true,
            );
        }

        let raw = match read_decoded(
            payload,
            &meta.headers,
            self.config.inbound_limit,
            Some(&self.body_reads),
        )
        .await
        {
            Ok(raw) => raw,
            Err(failure) => return failure.to_response(),
        };

        if inbound_segments.len() != 3 {
            return EdgeFailure::not_found(meta.method.as_str(), &meta.path).to_response();
        }
        let mut decoded = Vec::with_capacity(3);
        for segment in &inbound_segments {
            match crate::routes::decode_segment(segment) {
                Some(value) => decoded.push(value),
                None => return EdgeFailure::body_parser(400).to_response(),
            }
        }
        let params = match parse_inbound_params(&decoded[0], &decoded[1], &decoded[2]) {
            Ok(params) => params,
            Err(failure) => return failure.to_response(),
        };
        let environment = match translate_inbound_environment(&params.env) {
            Ok(environment) => environment,
            Err(failure) => return failure.to_response(),
        };
        let plane = match environment {
            CoreInboundEnvironment::Sandbox => Plane::Sandbox,
            CoreInboundEnvironment::Live => Plane::Live,
        };
        let method = match meta.method {
            Method::GET => CoreMethod::Get,
            Method::HEAD => CoreMethod::Head,
            _ => CoreMethod::Post,
        };
        let path = format!(
            "/internal/checkout/inbound/{}/{}/{}",
            encode_uri_component(&params.gateway),
            environment.as_str(),
            encode_uri_component(&params.path_token)
        );
        let content_type = meta
            .headers
            .get(ntex::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let mut call = CoreCall::new(plane, method, path)
            .with_identity(
                meta.request_id.clone(),
                meta.client_ip_string(&self.config),
                meta.user_agent(),
            )
            .with_headers(pick_forwardable_headers(&meta.headers))
            .with_body(raw)
            .with_timeout(INBOUND_TIMEOUT);
        if let Some(content_type) = content_type {
            call = call.with_raw_content_type(content_type);
        }
        let response = match self.core.call(call).await {
            Ok(response) => response,
            Err(error) => {
                let failure = if error.status() == 400 && error.code() == "CORE_HEADER_INVALID" {
                    INBOUND_REJECTED.to_failure()
                } else {
                    INBOUND_UNAVAILABLE.to_failure()
                };
                return failure.to_response();
            }
        };
        if response.status >= 400 {
            let mut out = to_public_inbound_error(response.status).to_response();
            crate::logging::relay_rate_limit_headers(&response, &mut out);
            return out;
        }
        inbound_success_response(response)
    }

    /// The `apiRouter` (`/api/v1`), after the pay limiter and the global body parser.
    pub async fn handle_api(
        self: &Arc<Self>,
        meta: RequestMeta,
        matched: RouteMatch,
        body: ParsedBody,
    ) -> HttpResponse {
        if matched.malformed_path {
            return EdgeFailure::body_parser(400).to_response();
        }
        match self.dispatch_api(&meta, &matched, &body).await {
            Ok(response) => response,
            Err(failure) => failure.to_response(),
        }
    }

    async fn dispatch_api(
        self: &Arc<Self>,
        meta: &RequestMeta,
        matched: &RouteMatch,
        body: &ParsedBody,
    ) -> Result<HttpResponse, EdgeFailure> {
        match matched.route {
            Route::Health => Ok(self.health()),
            Route::Inbound => Err(EdgeFailure::not_found(meta.method.as_str(), &meta.path)),
            Route::PayLink => {
                let link_key = validate_link_key(require_param(&matched.link_key)?)?;
                let path = format!("/internal/checkout/pay/{}", encode_uri_component(&link_key));
                let call =
                    self.api_call(meta, Plane::from_link_key(&link_key), CoreMethod::Get, path);
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::Initiate => {
                assert_no_monetary_fields(body.as_value())?;
                let link_key = validate_link_key(require_param(&matched.link_key)?)?;
                let payload = parse_initiate(body.as_value())?;
                let path = format!(
                    "/internal/checkout/pay/{}/initiate",
                    encode_uri_component(&link_key)
                );
                let call = self
                    .api_call(
                        meta,
                        Plane::from_link_key(&link_key),
                        CoreMethod::Post,
                        path,
                    )
                    .with_body(serde_json::to_vec(&payload).unwrap_or_default());
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::CREATED, response.body))
            }
            Route::AttemptLogs => {
                let (link_key, attempt_id) = self.link_and_attempt(matched)?;
                let path = format!(
                    "/internal/checkout/pay/{}/logs/{}",
                    encode_uri_component(&link_key),
                    encode_uri_component(&attempt_id)
                );
                let call =
                    self.api_call(meta, Plane::from_link_key(&link_key), CoreMethod::Get, path);
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::AttemptStatus => {
                let (link_key, attempt_id) = self.link_and_attempt(matched)?;
                let path = format!(
                    "/internal/checkout/pay/{}/logs/{}/status",
                    encode_uri_component(&link_key),
                    encode_uri_component(&attempt_id)
                );
                self.proxy_status_stream(meta, Plane::from_link_key(&link_key), path)
                    .await
            }
            Route::Confirm
            | Route::Resend
            | Route::Cancel
            | Route::Capture
            | Route::ClientEvent => {
                assert_body_monetary_safe(matched.route, body)?;
                let (link_key, attempt_id) = self.link_and_attempt(matched)?;
                let (payload, suffix) = match matched.route {
                    Route::Confirm => (parse_confirm(body.as_value())?, "confirm"),
                    Route::Resend => (parse_resend(Some(&body.value_or_empty_object()))?, "resend"),
                    Route::Cancel => (parse_cancel(Some(&body.value_or_empty_object()))?, "cancel"),
                    Route::Capture => (parse_capture(body.as_value())?, "capture"),
                    Route::ClientEvent => (parse_client_event(body.as_value())?, "client-event"),
                    _ => return Err(EdgeFailure::server_error()),
                };
                let path = format!(
                    "/internal/checkout/pay/{}/logs/{}/{}",
                    encode_uri_component(&link_key),
                    encode_uri_component(&attempt_id),
                    suffix
                );
                let call = self
                    .api_call(
                        meta,
                        Plane::from_link_key(&link_key),
                        CoreMethod::Post,
                        path,
                    )
                    .with_body(serde_json::to_vec(&payload).unwrap_or_default());
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::SandboxAccountsList => {
                let link_key = validate_link_key(require_param(&matched.link_key)?)?;
                assert_sandbox_link(&link_key)?;
                let mut query = Vec::new();
                if let Some(rail_code) =
                    single_query_value(&meta.query, "railCode").filter(|value| !value.is_empty())
                {
                    query.push(("railCode".to_owned(), QueryValue::Text(rail_code)));
                }
                let path = format!(
                    "/internal/checkout/pay/{}/sandbox-accounts",
                    encode_uri_component(&link_key)
                );
                let call = self
                    .api_call(meta, Plane::Sandbox, CoreMethod::Get, path)
                    .with_query(query);
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::SandboxAccountsCreate => {
                let link_key = validate_link_key(require_param(&matched.link_key)?)?;
                assert_sandbox_link(&link_key)?;
                let payload = parse_sandbox_create(body.as_value())?;
                let path = format!(
                    "/internal/checkout/pay/{}/sandbox-accounts",
                    encode_uri_component(&link_key)
                );
                let call = self
                    .api_call(meta, Plane::Sandbox, CoreMethod::Post, path)
                    .with_body(serde_json::to_vec(&payload).unwrap_or_default());
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::CREATED, response.body))
            }
            Route::SandboxAccountMovements => {
                let (link_key, account_id) = self.link_and_account(matched)?;
                assert_sandbox_link(&link_key)?;
                let path = format!(
                    "/internal/checkout/pay/{}/sandbox-accounts/{}/movements",
                    encode_uri_component(&link_key),
                    encode_uri_component(&account_id)
                );
                let call = self.api_call(meta, Plane::Sandbox, CoreMethod::Get, path);
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::SandboxAccountPatch => {
                let (link_key, account_id) = self.link_and_account(matched)?;
                assert_sandbox_link(&link_key)?;
                let payload = parse_sandbox_patch(body.as_value())?;
                let path = format!(
                    "/internal/checkout/pay/{}/sandbox-accounts/{}",
                    encode_uri_component(&link_key),
                    encode_uri_component(&account_id)
                );
                let call = self
                    .api_call(meta, Plane::Sandbox, CoreMethod::Patch, path)
                    .with_body(serde_json::to_vec(&payload).unwrap_or_default());
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::SandboxInspector => {
                let (link_key, attempt_id) = self.link_and_attempt(matched)?;
                assert_sandbox_link(&link_key)?;
                let path = format!(
                    "/internal/checkout/pay/{}/logs/{}/sandbox-inspector",
                    encode_uri_component(&link_key),
                    encode_uri_component(&attempt_id)
                );
                let call = self.api_call(meta, Plane::Sandbox, CoreMethod::Get, path);
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::SandboxSimulate => {
                let (link_key, attempt_id) = self.link_and_attempt(matched)?;
                assert_sandbox_link(&link_key)?;
                let payload = parse_sandbox_simulate(body.as_value())?;
                let path = format!(
                    "/internal/checkout/pay/{}/logs/{}/sandbox-simulate",
                    encode_uri_component(&link_key),
                    encode_uri_component(&attempt_id)
                );
                let call = self
                    .api_call(meta, Plane::Sandbox, CoreMethod::Post, path)
                    .with_body(serde_json::to_vec(&payload).unwrap_or_default());
                let response = self.call_raw(call).await?;
                Ok(raw_json_response(StatusCode::OK, response.body))
            }
            Route::Return => {
                let token = validate_attempt_token(require_param(&matched.attempt_token)?)?;
                self.handle_return(meta, token).await
            }
            Route::Certificate => {
                let public_id = validate_public_id(require_param(&matched.public_id)?)?;
                self.handle_certificate(meta, public_id).await
            }
        }
    }

    fn link_and_attempt(&self, matched: &RouteMatch) -> Result<(String, String), EdgeFailure> {
        let link_key = validate_link_key(require_param(&matched.link_key)?)?;
        let attempt_id = validate_attempt_id(require_param(&matched.attempt_id)?)?;
        Ok((link_key, attempt_id))
    }

    fn link_and_account(&self, matched: &RouteMatch) -> Result<(String, String), EdgeFailure> {
        let link_key = validate_link_key(require_param(&matched.link_key)?)?;
        let account_id = validate_account_id(require_param(&matched.account_id)?)?;
        Ok((link_key, account_id))
    }

    fn api_call(
        &self,
        meta: &RequestMeta,
        plane: Plane,
        method: CoreMethod,
        path: String,
    ) -> CoreCall {
        CoreCall::new(plane, method, path).with_identity(
            meta.request_id.clone(),
            meta.client_ip_string(&self.config),
            meta.user_agent(),
        )
    }

    async fn call_raw(&self, call: CoreCall) -> Result<CoreResponse, EdgeFailure> {
        let response = self.core.call(call).await.map_err(map_pool_error)?;
        if response.status >= 400 {
            let value = parse_json_buffer(&response.body);
            return Err(map_core_http_error(response.status, &value)
                .with_relay_headers(crate::logging::rate_limit_headers(&response)));
        }
        Ok(response)
    }

    async fn call_json(&self, call: CoreCall) -> Result<serde_json::Value, EdgeFailure> {
        let response = self.call_raw(call).await?;
        Ok(parse_json_buffer(&response.body))
    }

    async fn handle_return(
        &self,
        meta: &RequestMeta,
        attempt_token: String,
    ) -> Result<HttpResponse, EdgeFailure> {
        let decision = self
            .return_limiter
            .check(
                &return_limiter_key(&self.config, meta),
                self.config.pay_rate_limit_max,
            )
            .await;
        if !decision.allowed {
            return Ok(rate_limited_response(
                EdgeFailure::rate_limited("Too many return callbacks, please retry later"),
                decision,
                self.config.pay_rate_limit_window.as_secs().max(1),
                true,
            ));
        }
        let path = format!(
            "/internal/checkout/return/{}",
            encode_uri_component(&attempt_token)
        );
        let make_call = |plane: Plane| {
            let mut call = self.api_call(meta, plane, CoreMethod::Get, path.clone());
            // TS: `method: req.method === "GET" ? "GET" : "POST"`. Express routes HEAD through the
            // GET handler but `req.method` remains HEAD, so a HEAD probe becomes a POST (parity).
            if meta.method == Method::GET {
                let query = single_value_query(&meta.query);
                call = call.with_query(query);
            } else {
                call.method = CoreMethod::Post;
                call = call.with_body(
                    serde_json::to_vec(&serde_json::json!({
                        "hint": "browser_return"
                    }))
                    .unwrap_or_default(),
                );
            }
            call
        };
        // The attempt token is opaque (the attempt reference) and carries no plane prefix. Try
        // the Live plane first and fall back to the Sandbox plane only when the token is not
        // found there (`404 PAYMENT_ATTEMPT_NOT_FOUND`); never send a Sandbox return to Live
        // unconditionally. A Sandbox token has no side effect on Live (no matching row).
        let value = match self.call_json(make_call(Plane::Live)).await {
            Ok(value) => value,
            Err(failure)
                if failure.status == 404
                    && failure.code == "PAYMENT_ATTEMPT_NOT_FOUND"
                    && self.core.sandbox_pool().is_some() =>
            {
                self.call_json(make_call(Plane::Sandbox)).await?
            }
            Err(failure) => return Err(failure),
        };
        if single_query_value(&meta.query, "format")
            .is_some_and(|format| format.trim().eq_ignore_ascii_case("json"))
        {
            let body = serde_json::to_vec(&value).unwrap_or_default();
            let mut response = HttpResponse::builder(StatusCode::OK);
            response.header("cache-control", "no-store");
            return Ok(response
                .content_type("application/json; charset=utf-8")
                .body(body));
        }
        let reference = value
            .get("reference")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty());
        let location = self.build_status_url(&attempt_token, reference);
        let mut response = HttpResponse::builder(StatusCode::FOUND);
        response.header("location", location.clone());
        Ok(response
            .content_type("text/plain; charset=utf-8")
            .body(format!("Found. Redirecting to {location}")))
    }

    #[must_use]
    pub fn build_status_url(&self, attempt_token: &str, reference: Option<&str>) -> String {
        build_status_url(
            &self.config.checkout_front_base_url,
            &self.config.checkout_front_status_path,
            attempt_token,
            reference,
        )
    }

    async fn handle_certificate(
        &self,
        meta: &RequestMeta,
        public_id: String,
    ) -> Result<HttpResponse, EdgeFailure> {
        let decision = self
            .certificate_limiter
            .check(
                &format!(
                    "{}|certificate",
                    self.config.limiter_key(meta.client_ip(&self.config))
                ),
                self.config.pay_rate_limit_max,
            )
            .await;
        if !decision.allowed {
            return Ok(rate_limited_response(
                EdgeFailure::rate_limited(
                    "Too many certificate verification requests, please retry later",
                ),
                decision,
                self.config.pay_rate_limit_window.as_secs().max(1),
                true,
            ));
        }
        let path = format!(
            "/internal/checkout/academy/certificates/{}",
            encode_uri_component(&public_id)
        );
        let call = self.api_call(meta, Plane::Live, CoreMethod::Get, path);
        let core_response = self.call_raw(call).await?;
        let body = if core_response.body.is_empty() {
            b"{}".to_vec()
        } else {
            core_response.body
        };
        let mut response = HttpResponse::builder(StatusCode::OK);
        response.header("cache-control", "no-store");
        Ok(response
            .content_type("application/json; charset=utf-8")
            .body(body))
    }

    async fn proxy_status_stream(
        self: &Arc<Self>,
        meta: &RequestMeta,
        plane: Plane,
        path: String,
    ) -> Result<HttpResponse, EdgeFailure> {
        let client_ip = meta.client_ip_string(&self.config);
        // TS keys the stream slots by the resolved client address (not the /56 limiter group).
        let slot_key = if client_ip.is_empty() {
            "unknown".to_owned()
        } else {
            client_ip
        };
        let slot = self.acquire_stream_slot(&slot_key)?;
        let mut call = self
            .api_call(meta, plane, CoreMethod::Get, path)
            .with_timeout(STATUS_STREAM_TIMEOUT);
        if let Some(last_event_id) = meta
            .headers
            .get("last-event-id")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            call.extra_headers
                .push(("last-event-id".to_owned(), last_event_id.to_owned()));
        }
        let response = match self.core.open_stream(call).await {
            Ok(response) => response,
            Err(error) => {
                return Err(map_pool_error(error));
            }
        };
        if response.status >= 400 {
            let body = match response.body {
                StreamBody::Buffered(body) => body,
                StreamBody::Live(mut stream) => {
                    let mut collected = Vec::new();
                    while let Some(chunk) = stream.next().await {
                        if let Ok(chunk) = chunk {
                            if collected.len() as u64 + chunk.len() as u64
                                > self.config.max_response_bytes
                            {
                                return Err(map_pool_error(PoolError::response_too_large(
                                    self.config.max_response_bytes,
                                )));
                            }
                            collected.extend_from_slice(&chunk);
                        }
                    }
                    collected
                }
            };
            let value = parse_json_buffer(&body);
            return Err(map_core_http_error(response.status, &value)
                .with_relay_headers(crate::logging::rate_limit_headers_from(&response.headers)));
        }
        let content_type = response
            .header("content-type")
            .unwrap_or("text/event-stream")
            .to_owned();
        let status = StatusCode::from_u16(response.status).unwrap_or(StatusCode::OK);
        let mut builder = HttpResponse::builder(status);
        builder.content_type(content_type);
        builder.header("cache-control", "no-cache, no-transform");
        builder.header("connection", "keep-alive");
        builder.header("x-accel-buffering", "no");
        match response.body {
            StreamBody::Buffered(body) => {
                drop(slot);
                Ok(builder.body(body))
            }
            StreamBody::Live(stream) => {
                let guarded = GuardedStream {
                    inner: stream,
                    _slot: slot,
                };
                Ok(builder.streaming(Box::pin(guarded)))
            }
        }
    }

    fn acquire_stream_slot(self: &Arc<Self>, key: &str) -> Result<StreamSlot, EdgeFailure> {
        let mut slots = self
            .streams
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = slots.get(key).copied().unwrap_or(0);
        if current >= self.config.max_streams_per_ip {
            return Err(EdgeFailure::new(
                429,
                "STREAM_LIMIT_REACHED",
                "Too many concurrent event streams for this client",
            ));
        }
        slots.insert(key.to_owned(), current + 1);
        let _sequence = self.stream_sequence.fetch_add(1, Ordering::Relaxed);
        drop(slots);
        Ok(StreamSlot {
            service: Arc::clone(self),
            key: key.to_owned(),
        })
    }
}

fn require_param(value: &Option<String>) -> Result<&str, EdgeFailure> {
    value.as_deref().ok_or_else(EdgeFailure::server_error)
}

/// The monetary guard for one API route.
///
/// A widget `postMessage` carries the gateway's own view (`{reference, amount, status}`) in
/// `payload`; the payer never sets it and core ignores it (the client event always re-inquires the
/// gateway, never trusts the body). Scanning inside `payload` therefore rejected every
/// `fake-rails:complete` event with `400 AMOUNT_NOT_ACCEPTED`. Top-level monetary keys are still
/// refused for every route.
fn assert_body_monetary_safe(route: Route, body: &ParsedBody) -> Result<(), EdgeFailure> {
    let Some(value) = body.as_value() else {
        return Ok(());
    };
    if route != Route::ClientEvent {
        return assert_no_monetary_fields(Some(value));
    }
    let scrubbed = match value {
        serde_json::Value::Object(map) => {
            let mut map = map.clone();
            map.remove("payload");
            serde_json::Value::Object(map)
        }
        other => other.clone(),
    };
    assert_no_monetary_fields(Some(&scrubbed))
}

fn assert_sandbox_link(link_key: &str) -> Result<(), EdgeFailure> {
    if link_key.starts_with("sbx_") {
        Ok(())
    } else {
        Err(EdgeFailure::sandbox_inspector_forbidden())
    }
}

fn validate_account_id(raw: &str) -> Result<String, EdgeFailure> {
    let length = raw.chars().count();
    if length == 0 {
        return Err(EdgeFailure::validation(serde_json::json!([{
            "code": "too_small",
            "path": ["accountId"],
            "message": "Too small: expected string to have >= 1 character",
        }])));
    }
    if length > 128 {
        return Err(EdgeFailure::validation(serde_json::json!([{
            "code": "too_big",
            "path": ["accountId"],
            "message": "Too big: expected string to have <= 128 characters",
        }])));
    }
    Ok(raw.to_owned())
}

/// Port of `buildStatusUrl` (`checkout-back/api/public/return.ts:34-43`).
#[must_use]
pub fn build_status_url(
    base_url: &str,
    status_path: &str,
    attempt_token: &str,
    reference: Option<&str>,
) -> String {
    let base = base_url.trim_end_matches('/');
    let status_path = if status_path.starts_with('/') {
        status_path.to_owned()
    } else {
        format!("/{status_path}")
    };
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    serializer.append_pair("attempt_token", attempt_token);
    if let Some(reference) = reference.filter(|value| !value.is_empty()) {
        serializer.append_pair("reference", reference);
    }
    format!("{base}{status_path}?{}", serializer.finish())
}

fn map_pool_error(error: PoolError) -> EdgeFailure {
    EdgeFailure::new(error.status(), error.code(), error.message())
}

/// Render a refused limiter with the `express-rate-limit` headers.
///
/// `standard` mirrors the TS `standardHeaders` option: `true` (every checkout limiter except the
/// coarse inbound per-address ceiling) emits `RateLimit-Policy`/`-Limit`/`-Remaining`/`-Reset`
/// plus `Retry-After`; `false` emits nothing at all.
fn rate_limited_response(
    failure: EdgeFailure,
    decision: RateDecision,
    window_seconds: u64,
    standard: bool,
) -> HttpResponse {
    let mut response = HttpResponse::builder(StatusCode::TOO_MANY_REQUESTS);
    for (name, value) in pg_edge::rate_limit::standard_headers(
        standard,
        decision.limit,
        decision.remaining,
        decision.retry_after_seconds,
        window_seconds,
        true,
    ) {
        if let (Ok(name), Ok(value)) = (
            ntex::http::header::HeaderName::from_bytes(name.as_bytes()),
            ntex::http::header::HeaderValue::from_str(&value),
        ) {
            response.header(name, value);
        }
    }
    let body = serde_json::to_vec(&failure.envelope()).unwrap_or_else(|_| {
        br#"{"code":"SERVER_ERROR","message":"Unexpected server error"}"#.to_vec()
    });
    response
        .content_type("application/json; charset=utf-8")
        .body(body)
}

/// `res.json(status, payload)`: `application/json; charset=utf-8`.
#[must_use]
pub fn json_response(status: StatusCode, value: &serde_json::Value) -> HttpResponse {
    let body = serde_json::to_vec(value).unwrap_or_default();
    let mut response = HttpResponse::builder(status);
    response
        .content_type("application/json; charset=utf-8")
        .body(body)
}

fn raw_json_response(status: StatusCode, body: Vec<u8>) -> HttpResponse {
    let body = if body.is_empty() {
        b"{}".to_vec()
    } else {
        body
    };
    let mut response = HttpResponse::builder(status);
    response
        .content_type("application/json; charset=utf-8")
        .body(body)
}

fn inbound_success_response(mut response: CoreResponse) -> HttpResponse {
    let mut builder = HttpResponse::builder(
        StatusCode::from_u16(response.status).unwrap_or(StatusCode::BAD_GATEWAY),
    );
    if let Some(content_type) = response.header("content-type") {
        builder.content_type(content_type);
    }
    // HEAD suppression happens once in the ntex adapter so `content-length` keeps the length the
    // body would have had.
    let body = std::mem::take(&mut response.body);
    let mut out = builder.body(body);
    crate::logging::relay_rate_limit_headers(&response, &mut out);
    out
}

fn return_limiter_key(config: &CheckoutConfig, meta: &RequestMeta) -> String {
    config.limiter_key(meta.client_ip(config))
}

/// `URLSearchParams` semantics for the return query: a repeated key becomes an array and the TS
/// code drops it (`typeof value === "string"`).
#[must_use]
pub fn single_value_query(query: &str) -> Vec<(String, QueryValue)> {
    let mut seen: Vec<(String, Vec<String>)> = Vec::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        let key = key.into_owned();
        let value = value.into_owned();
        match seen.iter_mut().find(|(existing, _)| *existing == key) {
            Some((_, values)) => values.push(value),
            None => seen.push((key, vec![value])),
        }
    }
    seen.into_iter()
        .filter_map(|(key, values)| {
            (values.len() == 1).then(|| (key, QueryValue::Text(values[0].clone())))
        })
        .collect()
}

/// One query parameter when it occurs exactly once.
#[must_use]
pub fn single_query_value(query: &str, key: &str) -> Option<String> {
    single_value_query(query)
        .into_iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, value)| match value {
            QueryValue::Text(text) => Some(text),
            _ => None,
        })
}

/// `encodeURIComponent` (the WHATWG/JSC set of unreserved characters).
#[must_use]
pub fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(char::from(*byte));
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

/// Digest used by the tests to mirror `channelOf`.
#[must_use]
pub fn channel_digest(value: &str) -> String {
    digest_key_part(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_url_matches_the_ts_builder() {
        assert_eq!(
            build_status_url(
                "http://localhost:5103/",
                "/pay/status",
                "attempttoken123",
                Some("REF-RETURN-1")
            ),
            "http://localhost:5103/pay/status?attempt_token=attempttoken123&reference=REF-RETURN-1"
        );
        assert_eq!(
            build_status_url(
                "http://localhost:5103",
                "pay/status",
                "attempttoken123",
                None
            ),
            "http://localhost:5103/pay/status?attempt_token=attempttoken123"
        );
    }

    #[test]
    fn query_parsing_drops_repeated_keys() {
        assert_eq!(
            single_value_query("reference=R1&token=abc&token=def"),
            vec![("reference".to_owned(), QueryValue::Text("R1".to_owned()))]
        );
        assert_eq!(
            single_query_value("railCode=MOAMALAT", "railCode").as_deref(),
            Some("MOAMALAT")
        );
        assert_eq!(
            single_query_value("railCode=A&railCode=B", "railCode"),
            None
        );
    }

    #[test]
    fn bracket_syntax_stays_flat_like_express_5_simple_queries() {
        assert_eq!(
            single_query_value("filter%5Bstatus%5D=ACTIVE", "filter[status]").as_deref(),
            Some("ACTIVE")
        );
        assert_eq!(
            single_query_value("filter%5Bstatus%5D=ACTIVE", "filter"),
            None
        );
        assert_eq!(
            single_query_value("list[]=a", "list[]").as_deref(),
            Some("a")
        );
    }

    #[test]
    fn uri_component_encoding_matches_javascript() {
        assert_eq!(encode_uri_component("LNKTESTKEY1"), "LNKTESTKEY1");
        assert_eq!(encode_uri_component("a b/c?d"), "a%20b%2Fc%3Fd");
        assert_eq!(encode_uri_component("!'()*~-._"), "!'()*~-._");
        assert_eq!(encode_uri_component("é"), "%C3%A9");
    }

    #[test]
    fn the_monetary_guard_exempts_only_the_client_event_payload_object() {
        let widget = ParsedBody::Value(serde_json::json!({
            "event": "fake-rails:complete",
            "payload": { "reference": "REF-1", "amount": "10.0000", "status": "SUCCESS" },
        }));
        assert!(assert_body_monetary_safe(Route::ClientEvent, &widget).is_ok());
        let parsed = parse_client_event(widget.as_value()).expect("client event");
        assert_eq!(parsed["event"], "completeCallback");
        assert_eq!(parsed["payload"]["amount"], "10.0000");

        // A top-level money field is still refused for a client event...
        let top_level = ParsedBody::Value(serde_json::json!({
            "event": "fake-rails:complete",
            "amount": "10.0000",
            "payload": { "reference": "REF-1" },
        }));
        let failure = assert_body_monetary_safe(Route::ClientEvent, &top_level)
            .expect_err("top-level amount");
        assert_eq!(failure.code, "AMOUNT_NOT_ACCEPTED");
        assert_eq!(
            failure.details,
            Some(serde_json::json!({"field": "amount"}))
        );

        // ...and the payload exemption never applies to any other route.
        let confirm = ParsedBody::Value(serde_json::json!({
            "otp": "123456",
            "payload": { "amount": "10.0000" },
        }));
        let failure =
            assert_body_monetary_safe(Route::Confirm, &confirm).expect_err("confirm payload");
        assert_eq!(failure.code, "AMOUNT_NOT_ACCEPTED");
        assert_eq!(
            failure.details,
            Some(serde_json::json!({"field": "payload.amount"}))
        );
    }
}
