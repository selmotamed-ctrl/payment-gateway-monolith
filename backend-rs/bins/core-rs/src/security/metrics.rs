//! S-OPS-02: Prometheus text on a loopback-only `/metrics` listener (additive, Rust only).
//!
//! `METRICS_BIND` is disabled unless set. A non-loopback address is refused at bind time:
//!
//! ```text
//! METRICS_BIND_NOT_LOOPBACK: 0.0.0.0:9100 is not a loopback address
//! ```
//!
//! The registry is process-global and lock-free; the request pipeline records one sample per
//! response in [`record_request`]. The counters intentionally avoid per-route labels (unbounded
//! cardinality); route-level histograms are an E-OPS item.
//!
//! ## Wiring (coordinator)
//!
//! In `serve()` after the main listener is bound (a metrics failure must not stop core):
//!
//! ```ignore
//! if let Some(bind) = env.get_non_empty("METRICS_BIND") {
//!     if let Err(error) = core_rs::security::metrics::spawn_listener(&bind).await {
//!         warn!(error = %error, "metrics listener disabled");
//!     }
//! }
//! ```

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::LazyLock;
use std::time::Instant;

use ntex::http::StatusCode;
use ntex::web;

/// Why the metrics listener could not start.
#[derive(Debug, thiserror::Error)]
pub enum MetricsBindError {
    /// The configured address is not a loopback address.
    #[error("METRICS_BIND_NOT_LOOPBACK: {0} is not a loopback address")]
    NotLoopback(String),
    /// The configured address is not a `host:port` socket address.
    #[error("METRICS_BIND_INVALID: {0}")]
    Invalid(String),
}

/// Parse and enforce the loopback-only rule.
///
/// # Errors
/// [`MetricsBindError::Invalid`] for a non socket address (including a hostname: resolve it to an
/// IP literal so the rule is checked on the address that binds) and
/// [`MetricsBindError::NotLoopback`] for a non-loopback IP.
pub fn ensure_loopback(bind: &str) -> Result<SocketAddr, MetricsBindError> {
    let address: SocketAddr = bind
        .trim()
        .parse()
        .map_err(|_| MetricsBindError::Invalid(bind.to_owned()))?;
    if !address.ip().is_loopback() {
        return Err(MetricsBindError::NotLoopback(bind.to_owned()));
    }
    Ok(address)
}

/// Process-global counters.
#[derive(Debug)]
pub struct Metrics {
    started: Instant,
    requests_total: AtomicU64,
    duration_us_total: AtomicU64,
    responses_2xx: AtomicU64,
    responses_3xx: AtomicU64,
    responses_4xx: AtomicU64,
    responses_5xx: AtomicU64,
}

impl Metrics {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            requests_total: AtomicU64::new(0),
            duration_us_total: AtomicU64::new(0),
            responses_2xx: AtomicU64::new(0),
            responses_3xx: AtomicU64::new(0),
            responses_4xx: AtomicU64::new(0),
            responses_5xx: AtomicU64::new(0),
        }
    }

    /// Record one finished response.
    pub fn observe(&self, status: u16, duration_ms: f64) {
        self.requests_total.fetch_add(1, Ordering::Relaxed);
        let micros = (duration_ms.max(0.0) * 1_000.0).round();
        self.duration_us_total
            .fetch_add(micros.min(u64::MAX as f64) as u64, Ordering::Relaxed);
        match status {
            200..=299 => &self.responses_2xx,
            300..=399 => &self.responses_3xx,
            400..=499 => &self.responses_4xx,
            _ => &self.responses_5xx,
        }
        .fetch_add(1, Ordering::Relaxed);
    }

    /// Prometheus text exposition (`text/plain; version=0.0.4`).
    #[must_use]
    pub fn render(&self) -> String {
        let requests = self.requests_total.load(Ordering::Relaxed);
        let duration_us = self.duration_us_total.load(Ordering::Relaxed);
        let uptime = self.started.elapsed().as_secs();
        let mut output = String::new();
        output.push_str(
            "# HELP pg_core_http_requests_total Responses served by this core process.\n\
             # TYPE pg_core_http_requests_total counter\n",
        );
        output.push_str(&format!("pg_core_http_requests_total {requests}\n"));
        output.push_str(
            "# HELP pg_core_http_request_duration_ms_sum Cumulative response time in milliseconds.\n\
             # TYPE pg_core_http_request_duration_ms_sum counter\n",
        );
        output.push_str(&format!(
            "pg_core_http_request_duration_ms_sum {}\n",
            duration_us as f64 / 1_000.0
        ));
        output.push_str(
            "# HELP pg_core_http_request_duration_ms_count Number of timed responses.\n\
             # TYPE pg_core_http_request_duration_ms_count counter\n",
        );
        output.push_str(&format!(
            "pg_core_http_request_duration_ms_count {requests}\n"
        ));
        output.push_str(
            "# HELP pg_core_http_responses_total Responses by status class.\n\
             # TYPE pg_core_http_responses_total counter\n",
        );
        for (class, counter) in [
            ("2xx", &self.responses_2xx),
            ("3xx", &self.responses_3xx),
            ("4xx", &self.responses_4xx),
            ("5xx", &self.responses_5xx),
        ] {
            output.push_str(&format!(
                "pg_core_http_responses_total{{class=\"{class}\"}} {}\n",
                counter.load(Ordering::Relaxed)
            ));
        }
        output.push_str(
            "# HELP pg_core_uptime_seconds Process uptime in seconds.\n\
             # TYPE pg_core_uptime_seconds gauge\n",
        );
        output.push_str(&format!("pg_core_uptime_seconds {uptime}\n"));
        output
    }
}

/// The process-wide registry.
pub static GLOBAL: LazyLock<Metrics> = LazyLock::new(Metrics::new);

/// Record a finished response in the global registry (called from the request pipeline).
pub fn record_request(status: u16, duration_ms: f64) {
    GLOBAL.observe(status, duration_ms);
}

async fn metrics_handler() -> web::HttpResponse {
    web::HttpResponse::builder(StatusCode::OK)
        .content_type("text/plain; version=0.0.4; charset=utf-8")
        .body(GLOBAL.render())
}

/// Bind and serve `/metrics` on a loopback address.
///
/// The listener is spawned; a failure to bind is returned before anything is spawned.
///
/// # Errors
/// [`MetricsBindError::NotLoopback`] / [`MetricsBindError::Invalid`] and any bind I/O error.
pub async fn spawn_listener(bind: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let address = ensure_loopback(bind)?;
    let server = web::HttpServer::new(async move |_| {
        web::App::new().route("/metrics", web::get().to(metrics_handler))
    })
    .workers(1)
    .bind(address, ntex::SharedCfg::new("pg-core-metrics"))?
    .run();
    tokio::spawn(async move {
        let _ = server.await;
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_addresses_are_accepted() {
        for bind in ["127.0.0.1:9100", "[::1]:9100", "127.0.0.1:0"] {
            assert!(ensure_loopback(bind).is_ok(), "{bind} must be accepted");
        }
        for bind in [
            "0.0.0.0:9100",
            "[::]:9100",
            "10.1.2.3:9100",
            "localhost:9100",
        ] {
            let error = ensure_loopback(bind).expect_err(bind);
            assert!(
                matches!(
                    error,
                    MetricsBindError::NotLoopback(_) | MetricsBindError::Invalid(_)
                ),
                "{bind}: {error}"
            );
            assert!(error.to_string().starts_with("METRICS_BIND_"));
        }
    }

    #[test]
    fn the_refusal_names_the_reason() {
        let error = ensure_loopback("0.0.0.0:9100").expect_err("public");
        assert_eq!(
            error.to_string(),
            "METRICS_BIND_NOT_LOOPBACK: 0.0.0.0:9100 is not a loopback address"
        );
    }

    #[test]
    fn rendering_is_prometheus_text() {
        let metrics = Metrics::new();
        metrics.observe(200, 12.5);
        metrics.observe(503, 2.25);
        let text = metrics.render();
        assert!(text.contains("# TYPE pg_core_http_requests_total counter"));
        assert!(text.contains("pg_core_http_requests_total 2"));
        assert!(text.contains("pg_core_http_request_duration_ms_sum 14.75"));
        assert!(text.contains("pg_core_http_request_duration_ms_count 2"));
        assert!(text.contains("pg_core_http_responses_total{class=\"2xx\"} 1"));
        assert!(text.contains("pg_core_http_responses_total{class=\"5xx\"} 1"));
        assert!(text.contains("pg_core_http_responses_total{class=\"4xx\"} 0"));
        assert!(text.contains("pg_core_uptime_seconds "));
    }

    #[tokio::test]
    async fn a_public_bind_is_refused_before_any_listener_exists() {
        let error = spawn_listener("0.0.0.0:19100")
            .await
            .expect_err("public bind must be refused");
        assert!(error.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));
    }
}
