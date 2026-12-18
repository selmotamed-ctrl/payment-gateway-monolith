//! The ntex HTTP shell of the merchant edge.
//!
//! Port of `merchant-back/index.ts`: security headers, CORS allow-list, request logging (the
//! structured `tracing` line replaces the ANSI request logger), `/health`, the 2 MiB / 24 MiB JSON
//! parsers, the multipart pre-checks (before buffering), the `/api/v1` router and the 404 handler.
//!
//! The TS edge terminates no TLS (nginx does), so the Rust service listens on plain HTTP as well.

#![forbid(unsafe_code)]

use std::sync::Arc;

use ntex::web::{self, App, HttpRequest, HttpResponse, HttpServer};
use ntex::{time::Seconds, SharedCfg};
use pg_edge::MULTIPART_OVERHEAD_BYTES;
use pg_http::metrics::{HttpMetricsRegistry, LoopbackMetricsServer};
use tracing::{info, warn};

use crate::app::{AppState, IncomingRequest};
use crate::config::EdgeConfig;
use crate::error::EdgeApiError;
use crate::http::{resolve_request_id, EdgeResponse, ResponseBody};
use crate::routes::{body_policy, BodyPolicy};

/// Prometheus prefix of this edge (`pg_merchant_edge_http_requests_total`, …).
pub const METRICS_PREFIX: &str = "pg_merchant_edge";

/// Spawn the optional loopback `/metrics` listener (`METRICS_BIND`).
///
/// The `pg-http` listener refuses a non-loopback address before opening a socket, so a
/// misconfiguration is a startup failure instead of a publicly reachable scrape endpoint.
pub fn spawn_metrics_listener(
    registry: Arc<HttpMetricsRegistry>,
) -> Result<Option<LoopbackMetricsServer>, String> {
    let Some(bind) = pg_http::metrics::metrics_bind_from_env() else {
        return Ok(None);
    };
    LoopbackMetricsServer::spawn(&bind, registry)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// Run the edge until SIGTERM/SIGINT.
pub async fn serve(config: EdgeConfig, release: String, commit: String) -> std::io::Result<()> {
    let bind = format!("{}:{}", config.bind_host, config.port);
    let port = config.port;
    let bind_host = config.bind_host.clone();
    let max_streams = config.max_streams_per_ip;
    let mut state = AppState::production(config, release, commit).map_err(std::io::Error::other)?;
    let metrics = Arc::new(HttpMetricsRegistry::new(METRICS_PREFIX));
    state.metrics = Arc::clone(&metrics);
    let app_state = Arc::new(state);
    let metrics_server = spawn_metrics_listener(metrics).map_err(std::io::Error::other)?;
    let metrics_addr = metrics_server.as_ref().map_or_else(
        || "disabled".to_owned(),
        |server| server.local_addr().to_string(),
    );
    let workers = edge_workers();
    info!(
        bind = %bind,
        max_streams_per_ip = max_streams,
        metrics = %metrics_addr,
        "merchant-edge listening"
    );
    HttpServer::new(async move |_| {
        let state = Arc::clone(&app_state);
        App::new().service(web::resource("/{tail}*").to(
            async move |req: HttpRequest, payload: web::types::Payload| {
                handle(Arc::clone(&state), req, payload).await
            },
        ))
    })
    .workers(workers)
    .graceful_shutdown_timeout(Seconds(10))
    .bind(bind, SharedCfg::new("merchant-edge"))?
    .run()
    .await
    .map_err(|error| std::io::Error::other(format!("{bind_host}:{port}: {error}")))
}

/// Number of ntex worker threads for the merchant edge (`EDGE_WORKERS`, clamped `>= 1`).
pub fn edge_workers() -> usize {
    std::env::var("EDGE_WORKERS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|count| count.max(1))
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(std::num::NonZeroUsize::get)
                .unwrap_or(1)
        })
}

/// The body policy of the matched route, before reading a single byte.
fn request_body_policy(state: &AppState, request: &mut IncomingRequest) -> Option<BodyPolicy> {
    let matched = crate::routes::match_route(&request.method, &request.path)?;
    let policy = body_policy(matched.0, &request.path, &state.config);
    request.matched_route = Some(matched);
    Some(policy)
}

fn policy_cap(state: &AppState, policy: BodyPolicy) -> u64 {
    match policy {
        BodyPolicy::None => 0,
        BodyPolicy::Json(limit) => limit,
        BodyPolicy::Multipart => state
            .config
            .max_upload_bytes
            .saturating_add(MULTIPART_OVERHEAD_BYTES),
    }
}

pub async fn handle(
    state: Arc<AppState>,
    req: HttpRequest,
    payload: web::types::Payload,
) -> HttpResponse {
    let started = std::time::Instant::now();
    let method = req.method().as_str().to_owned();
    let path = req.path().to_owned();
    let query = req.query_string().to_owned();
    let logged_method = method.clone();
    let logged_path = path.clone();
    let logged_query = query.clone();
    let headers = convert_headers(req.headers());
    let actor = crate::access_log::actor_of(&headers);
    let peer = req
        .peer_addr()
        .map(|address| address.ip())
        .unwrap_or_else(|| std::net::IpAddr::from([0, 0, 0, 0]));
    let request_id = resolve_request_id(&headers);
    let content_length = headers
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());

    // CORS preflight (`cors` middleware) before any route work. With an allow-list configured the
    // TS `cors` handler ends *every* OPTIONS request with `204` (even without an
    // `Access-Control-Request-Method` or for a disallowed origin); only the allow-origin header
    // depends on the origin.
    if method == "OPTIONS" && state.config.cors.is_enabled() {
        let origin = headers.get("origin").and_then(|value| value.to_str().ok());
        let requested_method = headers
            .get("access-control-request-method")
            .and_then(|value| value.to_str().ok());
        let requested_headers = headers
            .get("access-control-request-headers")
            .and_then(|value| value.to_str().ok());
        let preflight = state
            .config
            .cors
            .preflight(origin, requested_method, requested_headers);
        let mut response = EdgeResponse::empty(204);
        response.set_header("content-length", "0");
        response.set_header(
            "access-control-allow-methods",
            "GET,HEAD,PUT,PATCH,POST,DELETE",
        );
        if let Some(requested) = requested_headers {
            response.set_header("access-control-allow-headers", requested);
        }
        if origin.is_some() || preflight.is_empty() {
            response.set_header("vary", "Origin");
        }
        for (name, value) in preflight {
            response.set_header(&name, &value);
        }
        response.finalize(&state.config.cors, origin);
        return finish(
            response,
            &request_id,
            &logged_method,
            &logged_path,
            &logged_query,
            started,
            actor.as_deref(),
            &state.metrics,
        );
    }

    // Express's default OPTIONS responder (router): a known path answers `200` with the sorted,
    // comma+space joined `Allow` list, `text/plain` and `nosniff`. It runs after the router-level
    // limiters in TS; the edge skips that part of the pipeline but never authenticates OPTIONS.
    if method == "OPTIONS" {
        let allowed = crate::routes::allowed_methods(&path);
        if !allowed.is_empty() {
            let mut response = options_response(&allowed);
            response.finalize(&state.config.cors, None);
            return finish(
                response,
                &request_id,
                &logged_method,
                &logged_path,
                &logged_query,
                started,
                actor.as_deref(),
                &state.metrics,
            );
        }
    }

    let mut request = IncomingRequest {
        method,
        path,
        query,
        headers,
        peer,
        body: Vec::new(),
        content_length,
        upload_admitted: false,
        matched_route: None,
    };

    // Multipart: refuse an invalid credential / oversized declared body before buffering a file.
    let policy = request_body_policy(&state, &mut request);
    if matches!(policy, Some(BodyPolicy::Multipart)) {
        let client_ip = crate::http::resolve_client(
            &request.headers,
            request.peer,
            &state.config.trusted_proxies,
        );
        if let Err(mut refusal) = state
            .preflight_upload(
                &request.headers,
                &client_ip,
                request.content_length,
                &request.method,
                &request.path,
            )
            .await
        {
            refusal.finalize(&state.config.cors, None);
            return finish(
                refusal,
                &request_id,
                &logged_method,
                &logged_path,
                &logged_query,
                started,
                actor.as_deref(),
                &state.metrics,
            );
        }
        request.upload_admitted = true;
    }

    if let Some(policy) = policy.filter(|policy| *policy != BodyPolicy::None) {
        let cap = policy_cap(&state, policy);
        if content_length.is_some_and(|declared| declared > cap) {
            let mut refusal = EdgeResponse::from_error(&too_large(&request, policy));
            refusal.finalize(&state.config.cors, None);
            return finish(
                refusal,
                &request_id,
                &logged_method,
                &logged_path,
                &logged_query,
                started,
                actor.as_deref(),
                &state.metrics,
            );
        }
        match read_body(payload, cap).await {
            Ok(body) => request.body = body,
            Err(ReadError::TooLarge) => {
                let mut refusal = EdgeResponse::from_error(&too_large(&request, policy));
                refusal.finalize(&state.config.cors, None);
                return finish(
                    refusal,
                    &request_id,
                    &logged_method,
                    &logged_path,
                    &logged_query,
                    started,
                    actor.as_deref(),
                    &state.metrics,
                );
            }
            Err(ReadError::Payload(error)) => {
                warn!(error = %error, "request body read failed");
                let mut refusal = EdgeResponse::from_error(&EdgeApiError::bad_request_body());
                refusal.finalize(&state.config.cors, None);
                return finish(
                    refusal,
                    &request_id,
                    &logged_method,
                    &logged_path,
                    &logged_query,
                    started,
                    actor.as_deref(),
                    &state.metrics,
                );
            }
        }
    }

    let head = request.method == "HEAD";
    let response =
        crate::app::serve_with_request_id(&state, request, Some(request_id.clone())).await;
    let response = if head {
        suppress_head(response)
    } else {
        response
    };
    finish(
        response,
        &request_id,
        &logged_method,
        &logged_path,
        &logged_query,
        started,
        actor.as_deref(),
        &state.metrics,
    )
}

/// The Express default OPTIONS response: `Allow` sorted and comma+space joined, `text/plain`,
/// `nosniff`, status `200`, body equal to the header value.
fn options_response(methods: &[&str]) -> EdgeResponse {
    let allow = methods.join(", ");
    let mut response = EdgeResponse::bytes(200, allow.clone().into_bytes());
    response.set_header("allow", &allow);
    response.set_header("content-length", &allow.len().to_string());
    response.set_header("content-type", "text/plain");
    response.set_header("x-content-type-options", "nosniff");
    response
}

/// Express sends the GET headers without a body for HEAD, keeping `content-length` of the body it
/// would have sent. A streamed GET has no known length, so the stream is dropped without a length.
fn suppress_head(mut response: EdgeResponse) -> EdgeResponse {
    let length = match &response.body {
        ResponseBody::Bytes(bytes) => Some(bytes.len() as u64),
        // A stream has no known length; the body is dropped and no length is advertised.
        ResponseBody::Stream(_) | ResponseBody::DeclaredEmpty(_) => None,
    };
    match length {
        Some(length) => {
            response.set_header("content-length", &length.to_string());
            response.body = ResponseBody::DeclaredEmpty(length);
        }
        None => {
            response.body = ResponseBody::Bytes(Vec::new());
        }
    }
    response
}

/// Echo the request id, observe the request, emit the access-log line and render the response.
#[allow(clippy::too_many_arguments)]
fn finish(
    response: EdgeResponse,
    request_id: &str,
    method: &str,
    path: &str,
    query: &str,
    started: std::time::Instant,
    actor: Option<&str>,
    metrics: &HttpMetricsRegistry,
) -> HttpResponse {
    let mut http = response.into_http();
    // Exactly one request-id header, even if a handler or relay produced one already.
    crate::access_log::apply_request_id(http.headers_mut(), request_id);
    let status = http.status().as_u16();
    let upstream = http
        .headers()
        .get(crate::access_log::UPSTREAM_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    metrics.observe(status, duration_ms as f64);
    crate::access_log::record(&crate::access_log::AccessRecord {
        request_id,
        method,
        path,
        query,
        status,
        duration_ms,
        // An edge issues no SQL (`HttpAccessLogRecord` shape parity).
        db_queries: 0,
        db_duration_ms: 0,
        actor_id: actor,
        upstream: upstream.as_deref(),
    });
    http
}

fn too_large(request: &IncomingRequest, policy: BodyPolicy) -> EdgeApiError {
    if matches!(policy, BodyPolicy::Multipart) || request.upload_admitted {
        EdgeApiError::from_edge(pg_edge::EdgeError::UploadTooLarge(
            pg_edge::UploadKind::Document,
        ))
    } else {
        EdgeApiError::payload_too_large()
    }
}

enum ReadError {
    TooLarge,
    Payload(String),
}

async fn read_body(mut payload: web::types::Payload, cap: u64) -> Result<Vec<u8>, ReadError> {
    use futures_util::StreamExt as _;
    let mut output = Vec::new();
    while let Some(chunk) = payload.next().await {
        let chunk = chunk.map_err(|error| ReadError::Payload(error.to_string()))?;
        if output.len() as u64 + chunk.len() as u64 > cap {
            return Err(ReadError::TooLarge);
        }
        output.extend_from_slice(&chunk);
    }
    Ok(output)
}

fn convert_headers(headers: &ntex::http::HeaderMap) -> http::HeaderMap {
    let mut map = http::HeaderMap::new();
    for (name, value) in headers {
        let Ok(name) = http::header::HeaderName::from_bytes(name.as_str().as_bytes()) else {
            continue;
        };
        if let Ok(value) = http::header::HeaderValue::from_bytes(value.as_bytes()) {
            map.append(name, value);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use ntex::http::body::MessageBody;

    #[test]
    fn header_conversion_preserves_repeated_cookie_headers() {
        let mut source = ntex::http::HeaderMap::new();
        let name = ntex::http::header::HeaderName::from_static("cookie");
        source.append(name.clone(), "a=1".parse().expect("value"));
        source.append(name, "b=2".parse().expect("value"));
        let converted = convert_headers(&source);
        assert_eq!(converted.get_all("cookie").iter().count(), 2);
    }

    #[test]
    fn finish_echoes_the_request_id_exactly_once() {
        let mut response = EdgeResponse::json(200, &serde_json::json!({}));
        response.set_header("x-request-id", "stale");
        response.set_header("x-pg-served-by", "core-1");
        let registry = pg_http::metrics::HttpMetricsRegistry::new(METRICS_PREFIX);
        let http = finish(
            response,
            "req-1",
            "GET",
            "/health",
            "",
            std::time::Instant::now(),
            None,
            &registry,
        );
        assert_eq!(
            http.headers()
                .get("x-request-id")
                .and_then(|value| value.to_str().ok()),
            Some("req-1")
        );
        assert_eq!(http.headers().get_all("x-request-id").count(), 1);
        assert_eq!(registry.requests_total(), 1);
    }

    #[test]
    fn head_keeps_the_get_content_length() {
        let response = EdgeResponse::json(200, &serde_json::json!({ "ok": true }));
        let length = response.body_bytes().map(<[u8]>::len).unwrap_or(0);
        let head = suppress_head(response);
        let expected = length.to_string();
        assert_eq!(head.body_bytes().map(<[u8]>::len), Some(0));
        assert_eq!(head.header("content-length"), Some(expected.as_str()));
        let http = head.into_http();
        assert!(matches!(
            http.body().size(),
            ntex::http::body::BodySize::Sized(declared) if declared == length as u64
        ));
    }

    #[test]
    fn the_default_options_response_matches_express() {
        let response = options_response(&["GET", "HEAD", "POST"]);
        assert_eq!(response.status, 200);
        assert_eq!(response.header("allow"), Some("GET, HEAD, POST"));
        assert_eq!(response.header("content-type"), Some("text/plain"));
        assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(response.body_bytes(), Some(&b"GET, HEAD, POST"[..]));
    }
}
