//! App-wide state shared by the rail server, the tester portal and the control plane.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::clock::BusinessZone;
use crate::config::Config;
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::events::Hub;
use crate::net::{CidrAllowlist, TrustProxy};
use crate::webhook::WebhookService;

pub struct AppState {
    pub config: Arc<Config>,
    pub db: Db,
    pub hub: Hub,
    pub webhooks: WebhookService,
    /// The parsed `FAKE_RAILS_TRUST_PROXY` value (loopback by default).
    pub trust_proxy: TrustProxy,
    /// The parsed `FAKE_RAILS_ALLOWED_CIDRS` matcher, evaluated against the real TCP peer.
    pub allowlist: CidrAllowlist,
    /// Single-use SSE tickets: `jti -> exp (epoch seconds)`.
    pub used_tickets: Arc<Mutex<HashMap<String, i64>>>,
    /// Login failures per bucket (`ip:<addr>` and `acct:<username>`): epoch milliseconds.
    pub login_attempts: Arc<Mutex<HashMap<String, Vec<i64>>>>,
    pub started_at: chrono::DateTime<chrono::Utc>,
}

impl Clone for AppState {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            db: self.db.clone(),
            hub: self.hub.clone(),
            webhooks: self.webhooks.clone(),
            trust_proxy: self.trust_proxy.clone(),
            allowlist: self.allowlist.clone(),
            used_tickets: self.used_tickets.clone(),
            login_attempts: self.login_attempts.clone(),
            started_at: self.started_at,
        }
    }
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("node_env", &self.config.node_env)
            .field("business_zone", &self.db.business_zone())
            .finish_non_exhaustive()
    }
}

impl AppState {
    pub fn new(config: Config) -> ApiResult<Self> {
        let business_zone = BusinessZone::parse(&config.timezone).ok_or_else(|| {
            ApiError::new(
                500,
                "CONFIG_ERROR",
                format!(
                    "FAKE_RAILS_TIMEZONE must be 'Africa/Tripoli' or 'UTC' (got '{}')",
                    config.timezone
                ),
            )
        })?;
        let trust_proxy = TrustProxy::parse(&config.trust_proxy).map_err(|reason| {
            ApiError::new(
                500,
                "CONFIG_ERROR",
                format!("FAKE_RAILS_TRUST_PROXY/TRUSTED_PROXY_CIDRS {reason}"),
            )
        })?;
        let allowlist = CidrAllowlist::parse(&config.allowed_cidrs);
        let db = Db::open_with_zone(&config.db_path, business_zone)?;
        crate::chaos::ensure_default_scenarios(&db)?;
        crate::accounts::ensure_default_accounts(&db)?;
        let hub = Hub::new();
        let config = Arc::new(config);
        let webhooks = WebhookService::new(db.clone(), config.clone(), hub.clone());
        Ok(Self {
            config,
            db,
            hub,
            webhooks,
            trust_proxy,
            allowlist,
            used_tickets: Arc::new(Mutex::new(HashMap::new())),
            login_attempts: Arc::new(Mutex::new(HashMap::new())),
            started_at: chrono::Utc::now(),
        })
    }

    #[must_use]
    pub fn now_ms() -> i64 {
        chrono::Utc::now().timestamp_millis()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsupported_timezone_and_trust_proxy_values() {
        let mut config = Config::test_config(":memory:");
        config.timezone = "Europe/London".to_owned();
        assert_eq!(
            AppState::new(config).expect_err("zone").code,
            "CONFIG_ERROR"
        );
        let mut config = Config::test_config(":memory:");
        config.trust_proxy = "not-a-proxy".to_owned();
        assert_eq!(
            AppState::new(config).expect_err("trust proxy").code,
            "CONFIG_ERROR"
        );
    }

    #[test]
    fn the_store_carries_the_configured_business_zone() {
        let config = Config {
            timezone: "UTC".to_owned(),
            ..Config::test_config(":memory:")
        };
        let state = AppState::new(config).expect("state");
        assert_eq!(state.db.business_zone(), BusinessZone::Utc);
        assert!(!state.db.business_date().is_empty());
    }
}
