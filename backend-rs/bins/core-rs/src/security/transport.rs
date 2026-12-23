//! the historical compatibility note: production guard for the plain-HTTP development mode.
//!
//! `MTLS_REQUIRED=false` serves plain HTTP and skips the client-certificate CN gate. That is useful
//! for local development and for unit tests (which build `CoreConfig::for_tests` with port 0), but it
//! must never be a production posture: without mTLS every internal channel check, every
//! `x-real-client-ip` trust decision and every audit identity becomes caller-controlled.
//!
//! The rule:
//!
//! - `MTLS_REQUIRED=true` (the default, and the only deployed value) always passes;
//! - otherwise a production marker (`APP_RELEASE`, or `NODE_ENV=production`) is a hard refusal;
//! - otherwise the listener must still be loopback-only (`localhost`, `127.0.0.0/8`, `::1`), so a
//!   developer cannot accidentally expose a plain-HTTP core to the network.
//!
//! The check is pure so it is tested without a process environment; [`check_process`] supplies
//! `NODE_ENV`.

#![forbid(unsafe_code)]

use std::fmt;
use std::net::IpAddr;

/// Stable prefix of every refusal.
pub const INSECURE_TRANSPORT: &str = "INSECURE_TRANSPORT";

/// Why a plain-HTTP configuration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportPostureError {
    /// A production marker is set while mTLS is disabled.
    ProductionPlainHttp { marker: &'static str },
    /// mTLS is disabled and the listener is not loopback-only.
    NonLoopbackPlainHttp { host: String },
}

impl TransportPostureError {
    /// The exact line the process prints before exiting.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::ProductionPlainHttp { marker } => format!(
                "{}_IN_PRODUCTION: MTLS_REQUIRED=false is refused because {marker} \
                 is set; serve mTLS or run a loopback-only development process",
                INSECURE_TRANSPORT
            ),
            Self::NonLoopbackPlainHttp { host } => format!(
                "{}_NON_LOOPBACK: MTLS_REQUIRED=false must bind a loopback \
                 address, not '{host}'",
                INSECURE_TRANSPORT
            ),
        }
    }
}

impl fmt::Display for TransportPostureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for TransportPostureError {}

/// True for `localhost`, any `127.0.0.0/8` address and `::1` (with or without brackets).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(trimmed);
    unbracketed
        .parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

/// The pure decision.
///
/// # Errors
/// [`TransportPostureError::ProductionPlainHttp`] when `APP_RELEASE` is non-empty or `NODE_ENV` is
/// `production`, and [`TransportPostureError::NonLoopbackPlainHttp`] for a non-loopback bind.
pub fn check_plain_http_posture(
    mtls_required: bool,
    app_release: Option<&str>,
    node_env: Option<&str>,
    host: &str,
) -> Result<(), TransportPostureError> {
    if mtls_required {
        return Ok(());
    }
    if app_release.is_some_and(|value| !value.trim().is_empty()) {
        return Err(TransportPostureError::ProductionPlainHttp {
            marker: "APP_RELEASE",
        });
    }
    if node_env.is_some_and(|value| value.trim().eq_ignore_ascii_case("production")) {
        return Err(TransportPostureError::ProductionPlainHttp {
            marker: "NODE_ENV=production",
        });
    }
    if !is_loopback_host(host) {
        return Err(TransportPostureError::NonLoopbackPlainHttp {
            host: host.trim().to_owned(),
        });
    }
    Ok(())
}

/// [`check_plain_http_posture`] with `NODE_ENV` read from the process.
///
/// # Errors
/// As [`check_plain_http_posture`].
pub fn check_process(
    mtls_required: bool,
    app_release: Option<&str>,
    host: &str,
) -> Result<(), TransportPostureError> {
    check_plain_http_posture(
        mtls_required,
        app_release,
        std::env::var("NODE_ENV").ok().as_deref(),
        host,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mtls_always_passes() {
        assert!(check_plain_http_posture(true, Some("r1"), Some("production"), "0.0.0.0").is_ok());
    }

    #[test]
    fn a_production_marker_refuses_plain_http() {
        let error = check_plain_http_posture(false, Some("20261129"), None, "127.0.0.1")
            .expect_err("app release");
        assert_eq!(
            error,
            TransportPostureError::ProductionPlainHttp {
                marker: "APP_RELEASE"
            }
        );
        assert!(error.message().contains("APP_RELEASE"));
        assert!(error.message().starts_with(INSECURE_TRANSPORT));

        let error = check_plain_http_posture(false, None, Some("production"), "127.0.0.1")
            .expect_err("node env");
        assert_eq!(
            error,
            TransportPostureError::ProductionPlainHttp {
                marker: "NODE_ENV=production"
            }
        );
    }

    #[test]
    fn an_empty_release_or_another_node_env_is_not_production() {
        assert!(check_plain_http_posture(false, Some("  "), Some("test"), "127.0.0.1").is_ok());
        assert!(check_plain_http_posture(false, None, Some("development"), "localhost").is_ok());
    }

    #[test]
    fn plain_http_must_bind_loopback() {
        for host in [
            "127.0.0.1",
            "127.8.9.10",
            "localhost",
            " LOCALHOST ",
            "::1",
            "[::1]",
        ] {
            assert!(
                check_plain_http_posture(false, None, None, host).is_ok(),
                "{host} must be accepted"
            );
        }
        for host in ["0.0.0.0", "[::]", "10.1.2.3", "core.internal", ""] {
            let error = check_plain_http_posture(false, None, None, host).expect_err(host);
            assert_eq!(
                error,
                TransportPostureError::NonLoopbackPlainHttp {
                    host: host.trim().to_owned()
                }
            );
            assert!(error.message().contains("must bind a loopback"));
        }
    }
}
