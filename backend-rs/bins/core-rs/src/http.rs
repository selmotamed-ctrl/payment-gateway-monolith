//! The HTTP boundary of the core shell: request pipeline, body limits and the error envelope.
//!
//! Port of `core-back/index.ts:40-191` (middleware order, request id, JSON limits, error handler)
//! and `core-back/lib/rawBody/index.ts` (which routes take raw bytes and at what limit, chapter 2
//! §2).
//!
//! Pipeline order reproduced by [`crate::app::dispatch`]:
//!
//! 1. request id (`x-request-id` accepted when it matches `^[A-Za-z0-9._:-]{1,128}$`);
//! 2. the request timer and the short console id start;
//! 3. raw-body routes, then JSON (24 MB under `/internal/{admin,merchant}/report-engine`, else
//!    1 MB), then urlencoded (1 MB): an oversized body is refused before routing, like Express;
//! 4. the router (mTLS channel guard, then the route handler);
//! 5. the response headers (`x-request-id`), the request log and the access-log sink;
//! 6. the error envelope (`{code,message,reference?,details?}`).
//!
//! One deliberate quirk is copied from the TS error handler: an oversized **plain** JSON/raw body
//! becomes `500 SERVER_ERROR` (Express's `PayloadTooLargeError` is neither an `ApiError` nor a
//! `SyntaxError`), while the report-engine prefix is wrapped and answers `413 PAYLOAD_TOO_LARGE`.
//! A malformed JSON body is `400 SERVER_ERROR` (a `SyntaxError`).

#![forbid(unsafe_code)]

use std::sync::{Arc, OnceLock};

use ntex::http::header::{HeaderName, HeaderValue, CONTENT_LENGTH, CONTENT_TYPE};
use ntex::http::StatusCode;
use ntex::web::HttpRequest;
use ntex::web::HttpResponse;
use pg_http::limits::{
    json_limit_for, raw_body_limit_for, REPORT_ENGINE_JSON_LIMIT, URLENCODED_LIMIT,
};
use pg_http::metrics::HttpMetricsRegistry;
use pg_http::request_id::REQUEST_ID_HEADER;
use pg_http::RequestId;

pub use pg_http::ApiError;

use crate::logging::{self, AccessLogRecord, AccessLogSink, RequestLine, Started};

/// The Prometheus registry installed by `serve()` when `METRICS_BIND` is configured (S-OPS-02).
///
/// It is a module singleton so [`finish`] can observe every response without changing the
/// dispatcher signature in `app.rs`. A process that does not serve `/metrics` never installs it and
/// the request path pays one relaxed load instead of an atomic increment.
static HTTP_METRICS: OnceLock<Arc<HttpMetricsRegistry>> = OnceLock::new();

/// Install the process metrics registry. The first install wins; later calls are ignored.
pub fn install_http_metrics(registry: Arc<HttpMetricsRegistry>) {
    let _ = HTTP_METRICS.set(registry);
}

/// The installed registry, when this process serves the loopback `/metrics` endpoint.
#[must_use]
pub fn http_metrics() -> Option<&'static HttpMetricsRegistry> {
    HTTP_METRICS.get().map(Arc::as_ref)
}

/// The request id extension stored on every request.
pub type RequestIdExtension = RequestId;

/// Read the request id the pipeline stored (`reference` of every error).
#[must_use]
pub fn request_id(request: &HttpRequest) -> Option<String> {
    request
        .extensions()
        .get::<RequestIdExtension>()
        .map(|id| id.0.clone())
}

/// The `x-request-id` header value, when present.
#[must_use]
pub fn incoming_request_id(request: &HttpRequest) -> Option<String> {
    request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// Attach the request id to a request so handlers and the error envelope can read it.
pub fn attach_request_id(request: &HttpRequest, request_id: &RequestId) {
    request.extensions_mut().insert(request_id.clone());
}

/// Build the JSON error response, attaching the request id as `reference`.
///
/// S-SEC-07: the message and the structured `details` are passed through the PAN redactor so an
/// error never echoes card data into a log or an API response.
#[must_use]
pub fn error_response(request: &HttpRequest, error: ApiError) -> HttpResponse {
    let mut error = error;
    if error.reference.is_none() {
        error.reference = request_id(request);
    }
    error.message = crate::security::pan::redact_text(&error.message);
    if let Some(details) = error.details.take() {
        error.details = Some(crate::security::pan::redact_json(&details));
    }
    let status = StatusCode::from_u16(error.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    HttpResponse::builder(status)
        .content_type("application/json; charset=utf-8")
        .body(error.to_json())
}

/// `toErrorEnvelope` for a non-`ApiError` failure: `500 SERVER_ERROR` with the reference.
#[must_use]
pub fn server_error_response(request: &HttpRequest) -> HttpResponse {
    error_response(request, ApiError::server_error())
}

/// Run a handler future, converting a panic into the same `500 SERVER_ERROR` envelope Express's
/// error handler produces for a thrown handler error.
///
/// ntex does not wrap the default service in `catch_unwind`: a panicking handler unwinds the worker
/// future and the client sees a dropped connection instead of a response. A panic message may quote
/// request data, so it is PAN-redacted before it is logged.
///
/// # Wiring (coordinator)
///
/// `src/app.rs` should wrap the routed future:
///
/// ```ignore
/// let response = http::catch_panic(&request, route(state.as_ref(), &request, payload)).await;
/// ```
pub async fn catch_panic<F>(request: &HttpRequest, future: F) -> HttpResponse
where
    F: std::future::Future<Output = HttpResponse>,
{
    use futures_util::FutureExt;
    match std::panic::AssertUnwindSafe(future).catch_unwind().await {
        Ok(response) => response,
        Err(payload) => {
            let message = panic_message(payload.as_ref());
            tracing::error!(
                message = %crate::security::pan::redact_text(&message),
                "request handler panicked"
            );
            server_error_response(request)
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&'static str>()
        .map(|value| (*value).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "request handler panicked".to_owned())
}

/// What kind of body a path accepts (chapter 2 §2 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyLimit {
    Raw(u64),
    Json(u64),
    Urlencoded(u64),
    None,
}

impl BodyLimit {
    #[must_use]
    pub fn limit(self) -> Option<u64> {
        match self {
            Self::Raw(limit) | Self::Json(limit) | Self::Urlencoded(limit) => Some(limit),
            Self::None => None,
        }
    }
}

/// True when the content type is JSON for the Express parser (`application/json` or `+json`).
#[must_use]
pub fn is_json_content_type(content_type: &str) -> bool {
    let base = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    base == "application/json" || (base.starts_with("application/") && base.ends_with("+json"))
}

/// True when the content type is the urlencoded parser's.
#[must_use]
pub fn is_urlencoded_content_type(content_type: &str) -> bool {
    content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("application/x-www-form-urlencoded")
}

/// Select the parser (and limit) for a request, mirroring the middleware order.
#[must_use]
pub fn body_limit_for(path: &str, content_type: Option<&str>) -> BodyLimit {
    if let Some(limit) = raw_body_limit_for(path) {
        return BodyLimit::Raw(limit);
    }
    match content_type {
        Some(content_type) if is_json_content_type(content_type) => {
            BodyLimit::Json(json_limit_for(path))
        }
        Some(content_type) if is_urlencoded_content_type(content_type) => {
            BodyLimit::Urlencoded(URLENCODED_LIMIT)
        }
        _ => BodyLimit::None,
    }
}

/// The error an oversized body produces.
///
/// `report-engine` answers the wrapped 413; every other body parser's `entity.too.large` reaches
/// the TS error handler as a non-`ApiError`/non-`SyntaxError` and becomes `500 SERVER_ERROR`.
#[must_use]
pub fn oversize_error(path: &str, limit: u64) -> ApiError {
    if (path.starts_with("/internal/admin/report-engine")
        || path.starts_with("/internal/merchant/report-engine"))
        && limit == REPORT_ENGINE_JSON_LIMIT
    {
        return ApiError::new(
            413,
            "PAYLOAD_TOO_LARGE",
            "The request body exceeds the report-engine size limit",
        )
        .with_details(serde_json::json!({ "limit": REPORT_ENGINE_JSON_LIMIT }));
    }
    ApiError::server_error()
}

/// The declared-content-length guard. Returns the refusal when the body is already known too big.
///
/// A chunked body without `Content-Length` is not refused here; a handler that reads a body must
/// use [`read_payload`], which enforces the same limit while streaming.
#[must_use]
pub fn declared_body_error(request: &HttpRequest) -> Option<ApiError> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let limit = body_limit_for(request.path(), content_type).limit()?;
    let declared = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())?;
    if declared > limit {
        return Some(oversize_error(request.path(), limit));
    }
    None
}

/// The matched route's declared [`pg_http::BodyRule`], attached by `app::route`.
#[derive(Debug, Clone)]
pub struct RouteBodyRuleExtension(pub pg_http::BodyRule);

/// Attach the matched route's declared body rule to the request.
pub fn attach_route_body_rule(request: &HttpRequest, rule: &pg_http::BodyRule) {
    request
        .extensions_mut()
        .insert(RouteBodyRuleExtension(rule.clone()));
}

/// Return the effective JSON body limit for the request, preferring the matched route's
/// declared `BodyRule::Json { limit }` when available.
#[must_use]
pub fn route_json_limit_for(request: &HttpRequest) -> u64 {
    let global = json_limit_for(request.path());
    request
        .extensions()
        .get::<RouteBodyRuleExtension>()
        .and_then(|ext| match ext.0 {
            pg_http::BodyRule::Json { limit } => Some(limit),
            _ => None,
        })
        .unwrap_or(global)
}

/// Enforce the matched route's declared `Content-Length` limit (catches per-route limits
/// tighter than the global path-prefix limit checked before routing).
#[must_use]
pub fn declared_route_body_error(
    request: &HttpRequest,
    rule: &pg_http::BodyRule,
) -> Option<ApiError> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())?;
    let limit = if is_json_content_type(content_type) {
        match rule {
            pg_http::BodyRule::Json { limit } | pg_http::BodyRule::Raw { limit } => *limit,
            _ => return None,
        }
    } else if is_urlencoded_content_type(content_type) {
        match rule {
            pg_http::BodyRule::Urlencoded { limit } | pg_http::BodyRule::Raw { limit } => *limit,
            pg_http::BodyRule::Json { .. } => URLENCODED_LIMIT,
            _ => return None,
        }
    } else {
        return None;
    };
    let declared = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())?;
    if declared > limit {
        return Some(oversize_error(request.path(), limit));
    }
    None
}

/// Read a payload with a hard byte limit (used by handlers that accept a body).
///
/// The TS parsers abort as soon as the limit is crossed, so this stops reading at `limit + 1`
/// bytes instead of buffering the whole stream first.
pub async fn read_payload(
    mut payload: ntex::web::types::Payload,
    limit: u64,
) -> Result<ntex::util::Bytes, ApiError> {
    let mut buffered = ntex::util::BytesMut::new();
    let mut seen: u64 = 0;
    loop {
        match payload.recv().await {
            None => break,
            Some(Ok(chunk)) => {
                seen = seen.saturating_add(chunk.len() as u64);
                if seen > limit {
                    return Err(ApiError::new(
                        413,
                        "PAYLOAD_TOO_LARGE",
                        "Request body is too large",
                    ));
                }
                buffered.extend_from_slice(&chunk);
            }
            Some(Err(_)) => return Err(ApiError::server_error()),
        }
    }
    Ok(buffered.freeze())
}

/// Parse a JSON body, mapping a syntax failure to the TS `400 SERVER_ERROR` envelope.
pub fn parse_json_body(body: &[u8]) -> Result<serde_json::Value, ApiError> {
    serde_json::from_slice(body).map_err(|_| ApiError::malformed_json())
}

/// Parse a JSON body and apply the S-SEC-07 PAN/CVV guard for the request path.
///
/// This is the helper payer and merchant handlers should call after
/// [`read_payload`]. The plain [`parse_json_body`] stays for admin/read-only parsing; the report
/// lists every handler that still calls it directly.
///
/// # Errors
/// `400 SERVER_ERROR` for malformed JSON and `400 PAN_NOT_ACCEPTED` for card data.
pub fn parse_json_body_for_path(path: &str, body: &[u8]) -> Result<serde_json::Value, ApiError> {
    let value = parse_json_body(body)?;
    crate::security::pan::assert_no_pan_json(path, &value)?;
    Ok(value)
}

/// The edge-reported client address, honoured only for a verified edge channel.
///
/// S-SEC-05: `x-real-client-ip` is authoritative only when the caller has already passed the mTLS
/// CN table. Every mounted `/internal/*` path names an edge CN (`pg_mtls::allowed_channel_cns`), so
/// only there is the header read; on `/api/*` and `/health` it is ignored. The value must also parse
/// as an IP address, so a malformed header cannot become a header-controlled rate-limit or
/// allow-list key.
#[must_use]
pub fn forwarded_client_ip(request: &HttpRequest) -> Option<String> {
    // The CN check (not just the path prefix) is the trust anchor: a plain-HTTP development
    // request has no certificate and therefore no trusted forwarded address.
    let common_name = crate::auth::edge_common_name(request)?;
    forwarded_client_ip_with_cn(request, Some(&common_name))
}

/// [`forwarded_client_ip`] when the caller has already resolved the verified edge CN.
#[must_use]
pub fn forwarded_client_ip_with_cn(request: &HttpRequest, edge_cn: Option<&str>) -> Option<String> {
    let common_name = edge_cn?;
    let address = crate::auth::forwarded_ip_from_header(request.headers())?;
    // Record the edge identity next to the client address. This is the operational audit trail;
    // persisting the CN in `http_access_logs`/`audit_outbox` needs a schema column (reported).
    tracing::debug!(
        edge_cn = %common_name,
        client_ip = %address,
        "trusted edge-forwarded client address"
    );
    Some(address)
}

/// `clientIp(request)`: the edge-forwarded address when it is trusted, else the socket peer.
#[must_use]
pub fn client_ip(request: &HttpRequest) -> Option<String> {
    forwarded_client_ip(request).or_else(|| socket_peer_ip(request))
}

/// [`client_ip`] when the caller has already resolved the verified edge CN.
#[must_use]
pub fn client_ip_with_edge_cn(request: &HttpRequest, edge_cn: Option<&str>) -> Option<String> {
    forwarded_client_ip_with_cn(request, edge_cn).or_else(|| socket_peer_ip(request))
}

/// The raw socket peer (never the forwarded header).
#[must_use]
pub fn socket_peer_ip(request: &HttpRequest) -> Option<String> {
    request.peer_addr().map(|address| address.ip().to_string())
}

/// The address the request is attributed to (TS `request.ip` with `trust proxy`).
///
/// Named for compatibility with the existing audit callers; it returns
/// [`client_ip`] now. Before, it returned the socket peer, so the console line and
/// `http_access_logs.client_ip` recorded the edge address instead of the payer/merchant one.
#[must_use]
pub fn peer_ip(request: &HttpRequest) -> Option<String> {
    client_ip(request)
}

/// [`peer_ip`] when the caller has already resolved the verified edge CN.
#[must_use]
pub fn peer_ip_with_edge_cn(request: &HttpRequest, edge_cn: Option<&str>) -> Option<String> {
    client_ip_with_edge_cn(request, edge_cn)
}

/// Response content length as the logger prints it.
#[must_use]
fn response_length(response: &HttpResponse) -> Option<u64> {
    response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
}

/// What the pipeline knows about the request when it finishes it.
#[derive(Debug, Clone)]
pub struct RequestMeta {
    pub request_id: RequestId,
    pub started: Started,
    pub short: String,
    pub method: String,
    pub path: String,
    /// Matched static route template (`route.policy.path`) set by `app::route`, avoiding a
    /// duplicate `routes::find()` lookup in [`finish_with_metrics`].
    pub route_pattern: Option<&'static str>,
    pub peer: Option<String>,
    /// The verified edge CN of the request (S-SEC-05), when the caller presented a channel
    /// certificate. Set by the dispatcher before [`finish`].
    pub edge_cn: Option<String>,
    /// S-OPS-01 `actorId`: set by the dispatcher once the principal is resolved.
    pub actor_id: Option<uuid::Uuid>,
    /// S-OPS-01 `dbQueries`: set by a handler/driver that counts SQL statements.
    pub db_queries: i32,
    /// S-OPS-01 `dbDurationMs`.
    pub db_duration_ms: i32,
}

impl RequestMeta {
    #[must_use]
    pub fn new(request_id: RequestId, started: Started, method: &str, path: &str) -> Self {
        Self {
            // One request id: the console short id is derived from the id the header and the
            // access-log row use, instead of a second random value.
            short: crate::security::ops::short_request_id(&request_id.0),
            request_id,
            started,
            method: method.to_owned(),
            path: path.to_owned(),
            route_pattern: None,
            peer: None,
            edge_cn: None,
            actor_id: None,
            db_queries: 0,
            db_duration_ms: 0,
        }
    }

    /// Record the verified edge CN with the request (S-SEC-05).
    pub fn set_edge_cn(&mut self, edge_cn: Option<String>) {
        self.edge_cn = edge_cn;
    }

    /// Record the matched static route template (`route.policy.path`).
    pub fn set_route_pattern(&mut self, pattern: &'static str) {
        self.route_pattern = Some(pattern);
    }

    /// Record the authenticated actor and optional SQL counters before [`finish`].
    pub fn set_actor(&mut self, principal: Option<&pg_domain_auth::Principal>) {
        self.actor_id = crate::security::ops::actor_id(principal)
            .and_then(|value| value.parse::<uuid::Uuid>().ok());
    }

    /// Record the SQL counters of the request.
    pub fn set_db_stats(&mut self, queries: i32, duration_ms: i32) {
        self.db_queries = queries.max(0);
        self.db_duration_ms = duration_ms.max(0);
    }
}

/// The access-log `routePattern` of a request: the matched policy template (`/internal/admin/merchants/:id`),
/// `None` for an unmounted path. `HEAD` is served by the `GET` policy, like Express.
#[must_use]
pub fn access_log_route_pattern(method: &str, path: &str) -> Option<String> {
    let lookup = if method.eq_ignore_ascii_case("HEAD") {
        "GET"
    } else {
        method
    };
    crate::routes::find(lookup, path)
        .map(|route| crate::security::pan::redact_text(&route.policy.path))
}

/// Finish a response: echo the request id, print the request line, queue the access-log row.
///
/// Every response of the dispatcher passes here, including error envelopes, the Express 404 page,
/// body-limit refusals and mTLS channel refusals, so this is the one place that records the
/// Prometheus sample (status code and elapsed milliseconds).
#[must_use]
pub fn finish(
    meta: &RequestMeta,
    sink: Option<&AccessLogSink>,
    response: HttpResponse,
) -> HttpResponse {
    finish_with_metrics(meta, sink, response, http_metrics())
}

/// [`finish`] with an explicit registry (unit tests, embedders).
///
/// The dashboard contract (`pg-deploy-plan/src/observability.rs`) expects the `pg_core_http_*`
/// series, so the registry prefix is `pg_core`; per-route labels are deliberately omitted to keep
/// cardinality bounded.
#[must_use]
pub fn finish_with_metrics(
    meta: &RequestMeta,
    sink: Option<&AccessLogSink>,
    mut response: HttpResponse,
    metrics: Option<&HttpMetricsRegistry>,
) -> HttpResponse {
    if let Ok(value) = HeaderValue::from_str(&meta.request_id.0) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER), value);
    }
    let status = response.status().as_u16();
    let duration_ms = meta.started.elapsed_ms();
    // S-SEC-07: a PAN-shaped query value must not reach the console or the access log.
    let logged_path = crate::security::pan::redact_text(&meta.path);
    // `accessLogSink` stores the matched route template (`req.route?.path`), never the concrete
    // URL: merchant/user ids and other path parameters must not be copied into the log database.
    // Static route templates come directly from `meta.route_pattern` without re-matching or
    // running `redact_text`.
    let route_pattern = match meta.route_pattern {
        Some(pattern) => pattern.to_owned(),
        None => logged_path.clone(),
    };
    if logging::request_log_stdout_enabled() {
        // S-SEC-05: the console attribution shows the verified edge CN next to the forwarded
        // client address. The access-log row keeps the IP alone (the log schema has a 45-char
        // `client_ip` and no CN column); persisting the CN needs a schema/logging change, reported
        // separately.
        let client_display = match (meta.peer.as_deref(), meta.edge_cn.as_deref()) {
            (Some(address), Some(common_name)) => Some(format!("{address} via {common_name}")),
            (Some(address), None) => Some(address.to_owned()),
            (None, Some(common_name)) => Some(format!("via {common_name}")),
            (None, None) => None,
        };
        let line = logging::format_request_line(&RequestLine {
            started_at: meta.started.at,
            short: &meta.short,
            method: &meta.method,
            path: &logged_path,
            status,
            duration_ms,
            content_length: response_length(&response),
            client_ip: client_display.as_deref(),
            colour: logging::stdout_is_terminal(),
        });
        logging::emit_request_line(status, &line);
    }
    if let Some(metrics) = metrics {
        metrics.observe(status, duration_ms);
    }
    if let Some(sink) = sink {
        sink.write(AccessLogRecord {
            request_id: meta.request_id.0.clone(),
            channel: logging::access_log_channel(&meta.path),
            method: meta.method.clone(),
            route_pattern,
            status_code: i32::from(status),
            duration_ms,
            db_queries: meta.db_queries,
            db_duration_ms: meta.db_duration_ms,
            actor_id: meta.actor_id,
            client_ip: meta.peer.clone(),
            created_at: meta.started.at,
        });
    }
    response
}

/// Express's default 404 page (`finalhandler`), reproduced for parity.
///
/// The core has no explicit 404 handler (`chapter 2 §3`), so an unknown route answers this HTML
/// page instead of a JSON envelope.
#[must_use]
pub fn not_found_response(method: &str, path: &str) -> HttpResponse {
    let escaped = path
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Error</title>\n</head>\n<body>\n<pre>Cannot {method} {escaped}</pre>\n</body>\n</html>\n"
    );
    HttpResponse::builder(StatusCode::NOT_FOUND)
        .content_type("text/html; charset=utf-8")
        .body(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_http::limits::{
        MAX_JSON_BODY_BYTES_DEFAULT, RAW_AML_EVIDENCE, RAW_RECONCILIATION_UPLOAD,
    };

    #[test]
    fn raw_routes_win_over_json_limits() {
        assert_eq!(
            body_limit_for(
                "/internal/admin/reconciliation/upload",
                Some("application/json")
            ),
            BodyLimit::Raw(RAW_RECONCILIATION_UPLOAD)
        );
        assert_eq!(
            body_limit_for("/internal/admin/aml/cases/abc/evidence", Some("image/png")),
            BodyLimit::Raw(RAW_AML_EVIDENCE)
        );
        assert_eq!(
            body_limit_for("/internal/checkout/inbound/foo", Some("application/json")),
            BodyLimit::Raw(26_214_400)
        );
        assert_eq!(
            body_limit_for("/internal/admin/merchants", Some("application/json")),
            BodyLimit::Json(MAX_JSON_BODY_BYTES_DEFAULT)
        );
        assert_eq!(
            body_limit_for(
                "/internal/merchant/report-engine/specs",
                Some("application/json; charset=utf-8")
            ),
            BodyLimit::Json(REPORT_ENGINE_JSON_LIMIT)
        );
        assert_eq!(
            body_limit_for("/internal/admin/merchants", Some("text/plain")),
            BodyLimit::None,
            "Express skips both parsers for an unexpected content type"
        );
        assert_eq!(
            body_limit_for(
                "/internal/admin/x",
                Some("application/x-www-form-urlencoded")
            ),
            BodyLimit::Urlencoded(URLENCODED_LIMIT)
        );
    }

    #[test]
    fn json_content_type_accepts_structured_suffixes() {
        assert!(is_json_content_type("application/json"));
        assert!(is_json_content_type("Application/JSON; charset=utf-8"));
        assert!(is_json_content_type("application/merge-patch+json"));
        assert!(!is_json_content_type("application/xml"));
    }

    #[test]
    fn oversize_is_413_only_for_the_report_engine_prefix() {
        let report = oversize_error(
            "/internal/admin/report-engine/specs",
            REPORT_ENGINE_JSON_LIMIT,
        );
        assert_eq!(report.status, 413);
        assert_eq!(report.code, "PAYLOAD_TOO_LARGE");
        assert_eq!(
            report.details.as_ref().and_then(|value| value.get("limit")),
            Some(&serde_json::json!(REPORT_ENGINE_JSON_LIMIT))
        );

        let default = oversize_error("/internal/admin/merchants", MAX_JSON_BODY_BYTES_DEFAULT);
        assert_eq!(default.status, 500);
        assert_eq!(default.code, "SERVER_ERROR");
    }

    #[test]
    fn declared_content_length_is_enforced_before_routing() {
        let request = ntex::web::test::TestRequest::default()
            .method(ntex::http::Method::POST)
            .uri("/internal/admin/report-engine/specs")
            .header("content-type", "application/json")
            .header("content-length", "25165825")
            .to_http_request();
        assert_eq!(
            request
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok()),
            Some("25165825")
        );
        let content_type = request
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok());
        let limit = body_limit_for(request.path(), content_type);
        assert_eq!(limit, BodyLimit::Json(REPORT_ENGINE_JSON_LIMIT));
        assert_eq!(limit.limit(), Some(REPORT_ENGINE_JSON_LIMIT));
        let error = declared_body_error(&request).expect("oversize");
        assert_eq!(error.status, 413);
        assert_eq!(error.code, "PAYLOAD_TOO_LARGE");
    }

    #[test]
    fn malformed_json_is_a_400_server_error() {
        let error = parse_json_body(b"{not json").expect_err("syntax");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "SERVER_ERROR");
        assert_eq!(
            parse_json_body(br#"{"a":1}"#).expect("json"),
            serde_json::json!({"a": 1})
        );
    }

    #[test]
    fn payer_json_bodies_reject_card_data() {
        let error = parse_json_body_for_path(
            "/internal/checkout/pay/LINK/initiate",
            br#"{"customerFields":{"card_number":"4111111111111111"}}"#,
        )
        .expect_err("pan");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "PAN_NOT_ACCEPTED");
        // The same body for an admin route is parsed (the guard is scoped to payer/merchant).
        assert!(parse_json_body_for_path(
            "/internal/admin/merchants",
            br#"{"customerFields":{"card_number":"4111111111111111"}}"#,
        )
        .is_ok());
    }

    #[test]
    fn route_body_rule_tighter_than_prefix_is_enforced() {
        let request = ntex::web::test::TestRequest::default()
            .method(ntex::http::Method::POST)
            .uri("/internal/merchant/external/reports/sales/execute")
            .header("content-type", "application/json")
            .header("content-length", "262145")
            .to_http_request();
        let rule = pg_http::BodyRule::Json { limit: 256 * 1024 };
        assert!(declared_route_body_error(&request, &rule).is_some());
        attach_route_body_rule(&request, &rule);
        assert_eq!(route_json_limit_for(&request), 256 * 1024);

        let webhook_req = ntex::web::test::TestRequest::default()
            .method(ntex::http::Method::POST)
            .uri("/internal/merchant/external/webhooks/endpoints")
            .header("content-type", "application/json")
            .header("content-length", "65537")
            .to_http_request();
        let webhook_rule = pg_http::BodyRule::Json { limit: 64 * 1024 };
        assert!(declared_route_body_error(&webhook_req, &webhook_rule).is_some());
        attach_route_body_rule(&webhook_req, &webhook_rule);
        assert_eq!(route_json_limit_for(&webhook_req), 64 * 1024);
    }

    #[test]
    fn a_forwarded_address_needs_a_verified_edge_certificate() {
        // A `TestRequest` has no peer certificate, so the header is never trusted even on an
        // internal path. The channel table is covered by `auth::edge_channel`; a real mTLS request
        // reaches this function only after `require_channel_identity` has proven the CN.
        let internal = ntex::web::test::TestRequest::default()
            .uri("/internal/admin/merchants")
            .header("x-real-client-ip", "10.1.2.3")
            .to_http_request();
        assert_eq!(forwarded_client_ip(&internal), None);

        let public = ntex::web::test::TestRequest::default()
            .uri("/api/public/links")
            .header("x-real-client-ip", "10.1.2.3")
            .to_http_request();
        assert_eq!(forwarded_client_ip(&public), None);
    }

    #[test]
    fn access_log_keeps_the_route_template() {
        let path = "/internal/admin/merchants/0b7f8f36-5f4e-4f1d-9d6f-6a3f0e1d2c3b";
        assert_eq!(
            access_log_route_pattern("GET", path).as_deref(),
            Some("/internal/admin/merchants/:id")
        );
        // HEAD is served by the GET policy.
        assert_eq!(
            access_log_route_pattern("HEAD", "/health").as_deref(),
            Some("/health")
        );
        assert_eq!(access_log_route_pattern("GET", "/not-mounted"), None);
    }

    #[tokio::test]
    async fn a_panicking_handler_becomes_a_500_envelope() {
        let request = ntex::web::test::TestRequest::default()
            .uri("/internal/admin/merchants")
            .to_http_request();
        attach_request_id(&request, &RequestId::from_incoming(Some("panic-test-1")));
        let response = catch_panic(&request, async { panic!("boom in the handler") }).await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = ntex::web::test::read_body(response).await;
        let body = String::from_utf8_lossy(&body).into_owned();
        assert!(body.contains("SERVER_ERROR"));
        assert!(body.contains("panic-test-1"));
        // The envelope never echoes the panic message.
        assert!(!body.contains("boom in the handler"));
    }

    #[test]
    fn one_request_id_drives_the_console_and_the_access_log() {
        let request_id = RequestId::from_incoming(Some("0123abcd-4567-4000-8000-000000000000"));
        let mut meta = RequestMeta::new(
            request_id.clone(),
            Started::now(),
            "GET",
            "/internal/admin/merchants",
        );
        assert_eq!(meta.request_id.0, request_id.0);
        assert_eq!(meta.short, "0123ab");
        assert_eq!(meta.route_pattern, None);
        meta.set_route_pattern("/internal/admin/merchants");
        assert_eq!(meta.route_pattern, Some("/internal/admin/merchants"));
        assert_eq!(meta.db_queries, 0);
        assert_eq!(meta.db_duration_ms, 0);
        assert_eq!(meta.actor_id, None);
    }

    #[tokio::test]
    async fn error_envelopes_never_echo_card_data() {
        let request = ntex::web::test::TestRequest::default()
            .uri("/internal/checkout/pay")
            .to_http_request();
        let error = ApiError::new(400, "INVALID_BODY", "card 4111111111111111 was refused")
            .with_details(serde_json::json!({"cvv": "123", "note": "4111 1111 1111 1111"}));
        let response = error_response(&request, error);
        let body = ntex::web::test::read_body(response).await;
        let body = String::from_utf8_lossy(&body).into_owned();
        assert!(!body.contains("4111111111111111"));
        assert!(!body.contains("4111 1111 1111 1111"));
        assert!(body.contains("[REDACTED_PAN]"));
        assert!(body.contains("[REDACTED]"));
    }

    #[test]
    fn express_404_page_is_reproduced() {
        let response = not_found_response("GET", "/nope");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(format!("{:?}", response.headers().get(CONTENT_TYPE))
            .contains("text/html; charset=utf-8"));
    }

    fn finished(status: u16, metrics: Option<&HttpMetricsRegistry>) -> HttpResponse {
        let meta = RequestMeta::new(
            RequestId::from_incoming(Some("metrics-test-1")),
            Started::now(),
            "GET",
            "/health",
        );
        let status = StatusCode::from_u16(status).expect("test status is a valid code");
        let response = HttpResponse::new(status);
        finish_with_metrics(&meta, None, response, metrics)
    }

    #[test]
    fn finishing_a_response_observes_the_status_class_and_duration() {
        let registry = HttpMetricsRegistry::new("pg_core");
        for status in [200_u16, 204, 404, 503] {
            let response = finished(status, Some(&registry));
            assert_eq!(response.status().as_u16(), status);
            // The request id is still echoed by the finish step.
            let echoed = response.headers().get(REQUEST_ID_HEADER);
            assert!(echoed.and_then(|value| value.to_str().ok()).is_some());
        }

        let text = registry.render();
        assert!(text.contains("pg_core_http_requests_total 4\n"));
        assert!(text.contains("pg_core_http_responses_total{class=\"2xx\"} 2\n"));
        assert!(text.contains("pg_core_http_responses_total{class=\"4xx\"} 1\n"));
        assert!(text.contains("pg_core_http_responses_total{class=\"5xx\"} 1\n"));
        assert!(text.contains("# TYPE pg_core_http_request_duration_ms histogram\n"));
        assert!(text.contains("pg_core_http_request_duration_ms_count 4\n"));
    }

    #[test]
    fn finishing_without_a_registry_is_a_no_op() {
        // The metrics-disabled path must stay panic-free and must not create a global.
        let response = finished(500, None);
        assert_eq!(response.status().as_u16(), 500);
    }
}
