//! S-OPS-02: the optional loopback Prometheus listener of the admin edge.
//!
//! `METRICS_BIND` is disabled unless configured. When it is set, [`spawn`] validates that the
//! value is a loopback `ip:port`, binds a **separate** socket (never the admin listener) and
//! serves `/metrics` from a dedicated background thread. The process-wide
//! [`HttpMetricsRegistry`] is shared with the request pipeline, which observes every response.
//!
//! The Rust edges are additive here: `admin-back` (Express) exposes no Prometheus endpoint, so
//! this listener is enabled only by an explicit operator setting and defaults to off.

#![forbid(unsafe_code)]

use std::io;
use std::sync::Arc;

use pg_http::metrics::{
    parse_metrics_bind, validate_loopback_bind, HttpMetricsRegistry, LoopbackMetricsServer,
};

/// Prometheus prefix of this edge (`pg_admin_edge_http_requests_total`, …).
pub const PREFIX: &str = "pg_admin_edge";

/// A fresh registry with this edge's prefix.
#[must_use]
pub fn registry() -> Arc<HttpMetricsRegistry> {
    Arc::new(HttpMetricsRegistry::new(PREFIX))
}

/// Validate and normalise `METRICS_BIND` (blank means disabled).
///
/// # Errors
/// A non-loopback IP or a value that is not an `ip:port` literal is refused before any socket is
/// opened, exactly as [`pg_http::metrics`] documents.
pub fn validated_bind(raw: Option<&str>) -> io::Result<Option<String>> {
    let Some(bind) = parse_metrics_bind(raw) else {
        return Ok(None);
    };
    validate_loopback_bind(&bind).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(Some(bind))
}

/// Spawn the loopback `/metrics` listener; `None` when metrics are disabled.
///
/// The listener runs on its own thread and socket, independent of the admin listener: a scrape
/// never competes with an admin request for a connection and stopping the edge stops both.
///
/// # Errors
/// [`io::Error`] when the bind is invalid/public or the loopback socket cannot be bound.
pub fn spawn(
    bind: Option<&str>,
    registry: Arc<HttpMetricsRegistry>,
) -> io::Result<Option<LoopbackMetricsServer>> {
    let Some(bind) = validated_bind(bind)? else {
        return Ok(None);
    };
    let server = LoopbackMetricsServer::spawn(&bind, registry)
        .map_err(|error| io::Error::other(error.to_string()))?;
    Ok(Some(server))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::net::{Shutdown, TcpStream};
    use std::time::Duration;

    fn scrape(addr: std::net::SocketAddr, request: &[u8]) -> String {
        let mut stream = TcpStream::connect(addr).expect("connect to loopback metrics");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout");
        stream.write_all(request).expect("write request");
        let _ = stream.shutdown(Shutdown::Write);
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("read response");
        response
    }

    #[test]
    fn the_prefix_is_a_valid_prometheus_identifier() {
        assert_eq!(PREFIX, "pg_admin_edge");
        assert_eq!(registry().prefix(), PREFIX);
        assert!(registry()
            .render()
            .contains("# TYPE pg_admin_edge_http_requests_total counter"));
    }

    #[test]
    fn a_blank_bind_disables_the_listener() {
        assert_eq!(validated_bind(None).expect("none"), None);
        assert_eq!(validated_bind(Some("   ")).expect("blank"), None);
        let server = spawn(None, registry()).expect("spawn");
        assert!(server.is_none());
    }

    #[test]
    fn a_public_bind_is_refused_before_a_socket_opens() {
        for bind in ["0.0.0.0:9199", "[::]:9199", "10.0.0.8:9199"] {
            let error = validated_bind(Some(bind)).expect_err(bind);
            assert!(
                error.to_string().contains("METRICS_BIND_NOT_LOOPBACK"),
                "{bind}: {error}"
            );
            assert!(spawn(Some(bind), registry()).is_err(), "{bind}");
        }
        // A hostname is rejected too: the rule is checked on the exact address that binds.
        assert!(validated_bind(Some("localhost:9199")).is_err());
    }

    #[test]
    fn a_loopback_listener_serves_the_shared_registry() {
        let registry = registry();
        let server = spawn(Some("127.0.0.1:0"), Arc::clone(&registry))
            .expect("spawn")
            .expect("enabled");
        assert!(server.local_addr().ip().is_loopback());
        registry.observe(200, 3.0);
        registry.observe(404, 7.0);

        let response = scrape(
            server.local_addr(),
            b"GET /metrics HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n",
        );
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(
            response.contains("pg_admin_edge_http_requests_total 2\n"),
            "{response}"
        );
        assert!(
            response.contains("pg_admin_edge_http_responses_total{class=\"2xx\"} 1\n"),
            "{response}"
        );
        assert!(
            response.contains("pg_admin_edge_http_responses_total{class=\"4xx\"} 1\n"),
            "{response}"
        );

        // Only `/metrics` exists on this listener, and stopping it releases the loopback port.
        let missing = scrape(server.local_addr(), b"GET /health HTTP/1.1\r\n\r\n");
        assert!(
            missing.starts_with("HTTP/1.1 404 Not Found\r\n"),
            "{missing}"
        );
        server.shutdown();
    }
}
