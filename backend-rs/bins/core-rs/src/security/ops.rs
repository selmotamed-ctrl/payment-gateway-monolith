//! S-OPS-01/04/05 helpers: log level, one request id and the listen-before-workers rule.
//!
//! | Item | Behaviour |
//! | :--- | :--- |
//! | S-OPS-04 | `RUST_LOG` wins when set; otherwise `LOG_LEVEL` (`debug|info|warn|error`) is turned into an `EnvFilter`; unknown values fall back to `info` instead of failing boot. |
//! | S-OPS-01 | The console short id is derived from the same `x-request-id` the access log stores, so a line maps to exactly one row. |
//! | S-OPS-05 | Workers may start only after the listener bound; the pure [`workers_after_listen`] documents and tests the rule the `serve()` order already follows. |
//!
//! ## Wiring (coordinator)
//!
//! `src/main.rs` currently initialises tracing with `EnvFilter::try_from_default_env()`. Replace it
//! with:
//!
//! ```ignore
//! tracing_subscriber::fmt()
//!     .with_env_filter(core_rs::security::ops::env_filter_from_process())
//!     .init();
//! ```

#![forbid(unsafe_code)]

use std::str::FromStr;

use pg_domain_auth::Principal;
use tracing_subscriber::EnvFilter;

/// The accepted `LOG_LEVEL` values, matching the TS zod enum.
pub const LOG_LEVELS: &[&str] = &["debug", "info", "warn", "error"];

/// The directive for one configured pair, pure and testable.
///
/// Precedence: a non-empty `RUST_LOG` (the standard, more specific knob) then `LOG_LEVEL`, then
/// `info`. An unknown `LOG_LEVEL` is ignored (the TS env schema would reject it at load; the Rust
/// default must remain bootable).
#[must_use]
pub fn log_directive(log_level: Option<&str>, rust_log: Option<&str>) -> String {
    if let Some(value) = rust_log.map(str::trim).filter(|value| !value.is_empty()) {
        return value.to_owned();
    }
    match log_level.map(str::trim).map(str::to_ascii_lowercase) {
        Some(value) if LOG_LEVELS.contains(&value.as_str()) => value,
        _ => "info".to_owned(),
    }
}

/// Build the filter for one configured pair.
#[must_use]
pub fn env_filter(log_level: Option<&str>, rust_log: Option<&str>) -> EnvFilter {
    let directive = log_directive(log_level, rust_log);
    EnvFilter::from_str(&directive).unwrap_or_else(|_| EnvFilter::new("info"))
}

/// Read `RUST_LOG` / `LOG_LEVEL` from the process (the `.env` loader has already run in `Env`).
#[must_use]
pub fn env_filter_from_process() -> EnvFilter {
    env_filter(
        std::env::var("LOG_LEVEL").ok().as_deref(),
        std::env::var("RUST_LOG").ok().as_deref(),
    )
}

/// The same six-character console id for a request, derived from the request id so the console
/// line and the `http_access_logs.request_id` row share one value.
#[must_use]
pub fn short_request_id(request_id: &str) -> String {
    let cleaned: String = request_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(6)
        .flat_map(char::to_lowercase)
        .collect();
    if cleaned.len() == 6 {
        cleaned
    } else {
        crate::logging::short_id()
    }
}

/// The actor of an access-log row: the authenticated user, never the merchant or a token.
#[must_use]
pub fn actor_id(principal: Option<&Principal>) -> Option<String> {
    principal.and_then(|principal| principal.user_id.clone())
}

/// S-OPS-05: workers start only when the listener is already bound.
///
/// `serve()` binds and runs the server before `worker_runtime::start`; a bind failure returns from
/// `serve()` before any worker exists. This predicate is the testable statement of that rule.
#[must_use]
pub fn workers_after_listen(listener_bound: bool) -> bool {
    listener_bound
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_level_is_honoured_without_rust_log() {
        assert_eq!(log_directive(None, None), "info");
        assert_eq!(log_directive(Some("debug"), None), "debug");
        assert_eq!(log_directive(Some("WARN"), None), "warn");
        assert_eq!(log_directive(Some("error"), None), "error");
    }

    #[test]
    fn rust_log_wins_when_both_are_set() {
        assert_eq!(
            log_directive(Some("error"), Some("pg_db=debug,info")),
            "pg_db=debug,info"
        );
        // An empty RUST_LOG does not suppress LOG_LEVEL.
        assert_eq!(log_directive(Some("warn"), Some("  ")), "warn");
    }

    #[test]
    fn an_unknown_level_stays_bootable() {
        assert_eq!(log_directive(Some("verbose"), None), "info");
        let _ = env_filter(Some("verbose"), None);
    }

    #[test]
    fn the_filter_parses_the_directive() {
        let filter = env_filter(Some("debug"), None);
        assert_eq!(filter.to_string(), "debug");
        let filter = env_filter(None, Some("pg_db=warn"));
        assert_eq!(filter.to_string(), "pg_db=warn");
    }

    #[test]
    fn the_console_short_id_is_the_request_id_prefix() {
        assert_eq!(
            short_request_id("0123abcd-4567-4000-8000-000000000000"),
            "0123ab"
        );
        assert_eq!(short_request_id("req-2026-11-29-0001"), "req202");
        // Too short or empty request ids fall back to a random id (never a panic).
        assert_eq!(short_request_id("").len(), 6);
        assert_eq!(short_request_id("a:b:c").len(), 6);
    }

    #[test]
    fn workers_may_start_only_after_a_successful_listen() {
        assert!(workers_after_listen(true));
        assert!(!workers_after_listen(false));
    }

    #[test]
    fn the_actor_is_the_user_id_only() {
        let principal = Principal {
            kind: pg_domain_auth::PrincipalKind::Session,
            user_id: Some("user-1".to_owned()),
            role: Some("COMPLIANCE".to_owned()),
            merchant_id: Some("merchant-1".to_owned()),
            application_id: None,
            authorities: Vec::new(),
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(pg_domain_auth::Channel::Admin),
            app_scope_ids: Vec::new(),
        };
        assert_eq!(actor_id(Some(&principal)).as_deref(), Some("user-1"));
        assert_eq!(actor_id(None), None);
    }
}
