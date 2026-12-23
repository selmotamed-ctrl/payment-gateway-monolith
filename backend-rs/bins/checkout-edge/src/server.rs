//! ntex HTTP adapter.
//!
//! The TS edge terminates no TLS itself (Nginx does), so the Rust edge serves plain HTTP. The
//! middleware reproduces `checkout-back/index.ts`: security headers, CORS allow-list, request id
//! and the request log line, then the health route, the inbound router, the pay limiter, the
//! global body parser, the api router and the 404 handler.

#![forbid(unsafe_code)]

use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Instant;

use ntex::http::body::{Body, BodySize, MessageBody};
use ntex::http::header::{HeaderName, HeaderValue};
use ntex::http::{HeaderMap, Method, StatusCode};
use ntex::util::Bytes;
use ntex::web::{self, middleware::from_fn, App, HttpRequest, HttpResponse, WebAppConfig};
use pg_http::metrics::{HttpMetricsRegistry, LoopbackMetricsServer};
use pg_http::RequestId;

use crate::logging::{apply_request_id, record, AccessRecord, UPSTREAM_HEADER};
use crate::routes::match_route;
use crate::service::{Classification, EdgeService, RequestMeta};
use crate::EdgeFailure;

/// Prometheus prefix of this edge (`pg_checkout_edge_http_requests_total`, …).
pub const METRICS_PREFIX: &str = "pg_checkout_edge";

const SECURITY_HEADERS: [(HeaderName, HeaderValue); 6] = [
    (
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    ),
    (
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    ),
    (
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    ),
    (
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static("frame-ancestors 'none'"),
    ),
    // checkout-back/lib/security/index.ts uses `cross-origin`, unlike the shared prose in
    // chapter 2 §2. TS wins (track P).
    (
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    ),
    (
        HeaderName::from_static("cache-control"),
        HeaderValue::from_static("no-store"),
    ),
];

/// The application chain. It is expanded in [`run_server`] and in the test pipeline because the
/// ntex `AppServices` type only implements `IntoServiceFactory` (not a nameable `ServiceFactory`).
macro_rules! app_for {
    ($service:expr) => {
        App::new()
            .with_config(WebAppConfig::new().set_value($service))
            .middleware(from_fn(async |req, next| {
                let started = Instant::now();
                let request_id = RequestId::from_incoming(
                    req.headers()
                        .get(pg_http::request_id::REQUEST_ID_HEADER)
                        .and_then(|value| value.to_str().ok())
                        .map(str::trim)
                        .filter(|value| !value.is_empty()),
                );
                req.extensions_mut().insert(request_id.clone());
                let method = req.method().clone();
                let path = req.path().to_owned();
                let query = req.query_string().to_owned();
                let service = req.app_value::<Arc<EdgeService>>().cloned();

                // CORS preflight: only when `CORS_ALLOWED_ORIGINS` is configured. With the list
                // configured the TS `cors` handler ends *every* OPTIONS request with `204`, even
                // without `Access-Control-Request-Method` or for a disallowed origin; only the
                // allow-origin header depends on the origin.
                if method == Method::OPTIONS {
                    if let Some(service) = &service {
                        if service.config().cors.is_enabled() {
                            let origin = req
                                .headers()
                                .get(ntex::http::header::ORIGIN)
                                .and_then(|value| value.to_str().ok());
                            let requested_headers = req
                                .headers()
                                .get("access-control-request-headers")
                                .and_then(|value| value.to_str().ok());
                            let allow_origin = service.config().cors.allow_origin(origin);
                            let mut builder = HttpResponse::builder(StatusCode::NO_CONTENT);
                            builder.header("content-length", "0");
                            // `cors` default methods, not the requested method echoed back.
                            builder.header(
                                "access-control-allow-methods",
                                "GET,HEAD,PUT,PATCH,POST,DELETE",
                            );
                            if let Some(allowed) = allow_origin {
                                builder.header("access-control-allow-origin", allowed);
                                builder.header("vary", "Origin");
                            } else {
                                // The `cors` package always varies by Origin for a function
                                // origin, including when the origin is absent or disallowed.
                                builder.header("vary", "Origin");
                            }
                            if let Some(requested) = requested_headers {
                                builder.header("access-control-allow-headers", requested);
                            }
                            let mut response = req.into_response(builder.body(Vec::new()));
                            finish_response(
                                &mut response,
                                &request_id,
                                &method,
                                &path,
                                &query,
                                started,
                                Some(service),
                            );
                            return Ok(response);
                        }
                    }
                }

                let mut response = next.call(req).await?;
                finish_response(
                    &mut response,
                    &request_id,
                    &method,
                    &path,
                    &query,
                    started,
                    service.as_ref(),
                );
                Ok(response)
            }))
            .configure(configure)
    };
}

/// Serve the edge on plain HTTP (Nginx terminates TLS).
pub async fn run_server(service: Arc<EdgeService>, bind: String) -> std::io::Result<()> {
    let listener = std::net::TcpListener::bind(&bind)?;
    run_server_with_listener(service, listener).await
}

/// Serve on a pre-bound listener (SO_REUSEPORT handoff, chapter 7 §10).
pub async fn run_server_with_listener(
    service: Arc<EdgeService>,
    listener: std::net::TcpListener,
) -> std::io::Result<()> {
    let bind = listener
        .local_addr()
        .map(|address| address.to_string())
        .unwrap_or_else(|_| "<listener>".to_owned());
    let server = ntex::web::HttpServer::new(async move |_| app_for!(service.clone()))
        .workers(edge_workers())
        .graceful_shutdown_timeout(ntex::time::Seconds(10))
        .listen(listener, ntex::SharedCfg::new("pg-edge-rs"))?;
    tracing::info!("checkout-back listening on {bind}");
    server.run().await
}

fn edge_workers() -> usize {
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

/// Spawn the optional loopback `/metrics` listener (`METRICS_BIND`).
///
/// A non-loopback address is refused before a socket is opened (`METRICS_BIND_NOT_LOOPBACK`).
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

fn configure(config: &mut web::ServiceConfig<(), ()>) {
    config.service(web::resource("/{tail}*").to(dispatch));
}

/// The integration-test pipeline (no socket, no TLS server).
pub async fn init_test_pipeline(
    service: Arc<EdgeService>,
) -> ntex::service::Pipeline<
    ntex::http::Request,
    ntex::http::Response,
    ntex::web::WebError<(), ntex::web::DefaultError>,
> {
    ntex::web::test::init_service(app_for!(service)).await
}

fn finish_response(
    response: &mut web::WebResponse,
    request_id: &RequestId,
    method: &Method,
    path: &str,
    query: &str,
    started: Instant,
    service: Option<&Arc<EdgeService>>,
) {
    for (name, value) in SECURITY_HEADERS {
        if !response.headers().contains_key(&name) {
            response.headers_mut().insert(name, value);
        }
    }
    if let Some(service) = service {
        if service.config().cors.is_enabled() {
            // The cors package always varies by Origin when the option is configured,
            // including when the origin is absent or disallowed.
            response.headers_mut().insert(
                HeaderName::from_static("vary"),
                HeaderValue::from_static("Origin"),
            );
            let allowed = response
                .request()
                .headers()
                .get(ntex::http::header::ORIGIN)
                .and_then(|value| value.to_str().ok())
                .and_then(|origin| service.config().cors.allow_origin(Some(origin)));
            if let Some(allowed) = allowed {
                if let Ok(value) = HeaderValue::from_str(&allowed) {
                    response.headers_mut().insert(
                        HeaderName::from_static("access-control-allow-origin"),
                        value,
                    );
                }
            }
        }
    }
    // Chapter 2 §2: every response echoes the resolved request id. `insert` keeps exactly one
    // copy; the id alphabet is validated, so the header value can never be split. The TypeScript
    // checkout edge forwards the id but never echoes it (the historical compatibility note, same as admin).
    apply_request_id(response.headers_mut(), request_id.as_str());
    let status = response.status().as_u16();
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if let Some(service) = service {
        service.metrics().observe(status, duration_ms as f64);
    }
    let upstream = response
        .headers()
        .get(UPSTREAM_HEADER)
        .and_then(|value| value.to_str().ok());
    record(&AccessRecord {
        request_id: request_id.as_str(),
        method: method.as_str(),
        path,
        query,
        status,
        duration_ms,
        // An edge issues no SQL (`HttpAccessLogRecord` shape parity).
        db_queries: 0,
        db_duration_ms: 0,
        // Checkout payer and inbound requests carry no session: there is no actor to name.
        actor_id: None,
        upstream,
    });
}

async fn dispatch(req: HttpRequest, payload: web::types::Payload) -> HttpResponse {
    let Some(service) = req.app_value::<Arc<EdgeService>>().cloned() else {
        return suppress_head(req.method(), EdgeFailure::server_error().to_response());
    };
    let request_id = req
        .extensions()
        .get::<RequestId>()
        .cloned()
        .unwrap_or_else(RequestId::generate);
    let meta = RequestMeta {
        method: req.method().clone(),
        path: req.path().to_owned(),
        query: req.query_string().to_owned(),
        headers: req.headers().clone(),
        peer: req.peer_addr(),
        request_id: request_id.to_string(),
    };
    let method = meta.method.clone();
    // Express's default OPTIONS responder: a known route path answers `200` with the sorted,
    // comma+space joined `Allow` list, `text/plain`, `nosniff`. `/api/v1/inbound` is a `router.all`
    // route (its own 405 guard) and an unknown path has no default answer. The pay limiter runs
    // before the api router in TS, so it is honoured for a pay OPTIONS too.
    if method == Method::OPTIONS {
        let allowed = crate::routes::allowed_methods(&meta.path);
        if !allowed.is_empty() {
            if let Some(response) = service.check_pay_limiter(&meta).await {
                return suppress_head(&method, response);
            }
            return suppress_head(&method, options_response(&allowed));
        }
    }
    let response = match service.classify(&meta) {
        Classification::Health => service.health(),
        Classification::Inbound => service.handle_inbound(meta, payload).await,
        Classification::Api => {
            if let Some(response) = service.check_pay_limiter(&meta).await {
                return suppress_head(&method, response);
            }
            let body = match service.read_body(&meta, payload).await {
                Ok(body) => body,
                Err(failure) => return suppress_head(&method, failure.to_response()),
            };
            match match_route(&method, &meta.path) {
                Some(matched) => service.handle_api(meta, matched, body).await,
                None => EdgeFailure::not_found(method.as_str(), &meta.path).to_response(),
            }
        }
    };
    suppress_head(&method, response)
}

/// The Express default OPTIONS response: `Allow` sorted and comma+space joined, `text/plain`,
/// `nosniff`, status `200`, body equal to the header value.
fn options_response(methods: &[&str]) -> HttpResponse {
    let allow = methods.join(", ");
    HttpResponse::builder(StatusCode::OK)
        .header("allow", allow.as_str())
        .header("content-length", allow.len().to_string())
        .header("content-type", "text/plain")
        .header("x-content-type-options", "nosniff")
        .body(allow.into_bytes())
}

/// A bodyless message that still advertises a length (a HEAD response).
struct EmptyWithLength {
    length: u64,
}

impl MessageBody for EmptyWithLength {
    fn size(&self) -> BodySize {
        BodySize::Sized(self.length)
    }

    fn poll_next_chunk(
        &mut self,
        _context: &mut Context<'_>,
    ) -> Poll<Option<Result<Bytes, Rc<dyn std::error::Error>>>> {
        Poll::Ready(None)
    }
}

/// Express suppresses the body of a HEAD response but keeps `content-length`.
fn suppress_head(method: &Method, response: ntex::http::Response) -> ntex::http::Response {
    if *method != Method::HEAD {
        return response;
    }
    let status = response.status();
    let size = response.body().size();
    let headers: HeaderMap = response.headers().clone();
    let mut builder = HttpResponse::builder(status);
    for (name, value) in &headers {
        builder.header(name.clone(), value.clone());
    }
    let has_length = headers.contains_key(ntex::http::header::CONTENT_LENGTH);
    let body = match size {
        BodySize::Sized(length) => {
            if !has_length {
                builder.header("content-length", length.to_string());
            }
            Body::from_message(EmptyWithLength { length })
        }
        BodySize::Empty => {
            if !has_length {
                builder.header("content-length", "0");
            }
            Body::Empty
        }
        // An unknown-length stream is dropped without inventing a length.
        BodySize::None | BodySize::Stream => Body::None,
    };
    builder.body(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_echoes_the_request_id_exactly_once() {
        let mut response = web::WebResponse::new(
            HttpResponse::new(StatusCode::OK),
            ntex::web::test::TestRequest::default().to_http_request(),
        );
        response.headers_mut().insert(
            HeaderName::from_static("x-request-id"),
            HeaderValue::from_static("stale"),
        );
        let request_id = RequestId::from_incoming(Some("req-1"));
        finish_response(
            &mut response,
            &request_id,
            &Method::GET,
            "/health",
            "",
            Instant::now(),
            None,
        );
        let values: Vec<&str> = response
            .headers()
            .get_all("x-request-id")
            .filter_map(|value| value.to_str().ok())
            .collect();
        assert_eq!(values, vec!["req-1"]);
    }

    #[test]
    fn head_keeps_the_get_content_length() {
        let response = HttpResponse::builder(StatusCode::OK)
            .header("content-type", "application/json")
            .body(b"{\"ok\":true}".to_vec());
        let response = suppress_head(&Method::HEAD, response);
        assert_eq!(
            response
                .headers()
                .get("content-length")
                .and_then(|value| value.to_str().ok()),
            Some("11")
        );
        // The body declares the GET length but yields no bytes.
        assert!(matches!(response.body().size(), BodySize::Sized(11)));
    }

    #[test]
    fn a_get_response_is_not_suppressed() {
        let response = HttpResponse::builder(StatusCode::OK).body(b"body".to_vec());
        let response = suppress_head(&Method::GET, response);
        assert!(matches!(response.body().size(), BodySize::Sized(4)));
    }

    #[test]
    fn the_default_options_response_matches_express() {
        let response = options_response(&["GET", "HEAD", "POST"]);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get("allow")
                .and_then(|value| value.to_str().ok()),
            Some("GET, HEAD, POST")
        );
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("text/plain")
        );
        assert_eq!(
            response
                .headers()
                .get("x-content-type-options")
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
    }

    #[test]
    fn the_edge_registry_uses_its_own_prefix() {
        let registry = HttpMetricsRegistry::new(METRICS_PREFIX);
        registry.observe(502, 12.0);
        let text = registry.render();
        assert!(text.contains("pg_checkout_edge_http_requests_total 1"));
        assert!(text.contains("pg_checkout_edge_http_responses_total{class=\"5xx\"} 1"));
    }
}
