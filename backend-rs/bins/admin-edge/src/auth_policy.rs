//! Refreshes the admin sign-in limiter from the `security.login_attempt_limit` Platform Setting.
//!
//! The admin edge owns the per-address sign-in limiter, but operators change the policy in the
//! admin Platform Settings workspace, which lives in the core database. A short poll over the
//! edge→core mTLS channel keeps the limiter in sync without a restart. A core outage keeps the
//! last known policy, so the edge never silently stops protecting the login endpoint.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use pg_upstream::{CoreMethod, HeaderSet, Plane, RetryOptions};
use serde_json::Value;
use tracing::{debug, warn};

use crate::client::CoreRequest;
use crate::dispatch::AppState;

const POLICY_PATH: &str = "/internal/admin/runtime/auth-limit";
const POLICY_REQUEST_ID: &str = "admin-edge-auth-policy";

struct AuthLimitPolicy {
    enabled: bool,
    max_attempts: u64,
    window_seconds: u64,
}

/// Start the background refresher. It fetches once immediately, then every
/// `AUTH_POLICY_REFRESH_MS` (default 30 s).
pub fn spawn(state: Arc<AppState>) {
    let interval = Duration::from_millis(state.config.auth_policy_refresh_ms);
    tokio::spawn(async move {
        let mut warned = false;
        loop {
            match refresh(&state).await {
                Ok(()) => warned = false,
                Err(error) => {
                    if !warned {
                        warn!(
                            error = %error,
                            "admin auth policy refresh failed; keeping the current limiter policy"
                        );
                        warned = true;
                    }
                }
            }
            tokio::time::sleep(interval).await;
        }
    });
}

async fn refresh(state: &AppState) -> Result<(), String> {
    let request = CoreRequest {
        method: CoreMethod::Get,
        path: POLICY_PATH.to_owned(),
        query: Vec::new(),
        headers: HeaderSet::from_pairs(&[("x-request-id", POLICY_REQUEST_ID)]),
        body: None,
        timeout_ms: 5_000,
        retry: RetryOptions::default(),
        idempotency_key: None,
    };
    let response = state
        .client
        .call(Plane::Live, &request)
        .await
        .map_err(|error| format!("{} {}", error.status, error.code))?;
    if response.status != 200 {
        return Err(format!("core answered {}", response.status));
    }
    let value: Value = serde_json::from_slice(&response.body).map_err(|error| error.to_string())?;
    let policy = AuthLimitPolicy {
        enabled: value
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        max_attempts: value
            .get("maxAttempts")
            .and_then(Value::as_u64)
            .unwrap_or(10),
        window_seconds: value
            .get("windowSeconds")
            .and_then(Value::as_u64)
            .unwrap_or(900),
    };
    state.limiters.auth.set_policy(
        policy.enabled,
        policy.max_attempts.clamp(1, 1_000),
        Duration::from_secs(policy.window_seconds.clamp(1, 86_400)),
    );
    debug!(
        enabled = policy.enabled,
        max_attempts = policy.max_attempts,
        window_seconds = policy.window_seconds,
        "admin auth policy refreshed"
    );
    Ok(())
}
