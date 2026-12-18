//! App-wide state shared by the rail server, the tester portal and the control plane.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use pg_http::metrics::HttpMetricsRegistry;

use crate::clock::BusinessZone;
use crate::config::Config;
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::events::Hub;
use crate::net::{CidrAllowlist, TrustProxy};
use crate::tx_store::ShardedTxStore;
use crate::webhook::WebhookService;

pub struct AppState {
    pub config: Arc<Config>,
    pub db: Db,
    pub hub: Hub,
    pub webhooks: WebhookService,
    /// Round 6 fast-test mode: 64-shard in-memory transaction & account store.
    pub tx_store: Option<Arc<ShardedTxStore>>,
    /// The parsed `FAKE_RAILS_TRUST_PROXY` value (loopback by default).
    pub trust_proxy: TrustProxy,
    /// The parsed `FAKE_RAILS_ALLOWED_CIDRS` matcher, evaluated against the real TCP peer.
    pub allowlist: CidrAllowlist,
    /// Single-use SSE tickets: `jti -> exp (epoch seconds)`.
    pub used_tickets: Arc<Mutex<HashMap<String, i64>>>,
    /// Single-use hosted-action tokens: `jti -> exp (epoch seconds)`.
    pub used_hosted_actions: Arc<Mutex<HashMap<String, i64>>>,
    /// Background loop observability for `/ready`.
    pub auto_approval_ticks: Arc<AtomicU64>,
    pub hold_sweep_ticks: Arc<AtomicU64>,
    pub last_auto_approval_at_ms: Arc<AtomicU64>,
    pub last_hold_sweep_at_ms: Arc<AtomicU64>,
    /// Login failures per bucket (`ip:<addr>` and `acct:<username>`): epoch milliseconds.
    pub login_attempts: Arc<Mutex<HashMap<String, Vec<i64>>>>,
    pub started_at: chrono::DateTime<chrono::Utc>,
    /// S-OPS-02: process HTTP metrics; the loopback listener is spawned by `main`.
    pub metrics: Arc<HttpMetricsRegistry>,
    /// Rail protocol requests observed (`pg_fake_rails_rail_requests_total`).
    pub rail_requests: Arc<AtomicU64>,
    /// `SOCKET_RESET_MID_STREAM` aborts observed (`pg_fake_rails_socket_resets_total`).
    pub socket_resets: Arc<AtomicU64>,
}

impl Clone for AppState {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            db: self.db.clone(),
            hub: self.hub.clone(),
            webhooks: self.webhooks.clone(),
            tx_store: self.tx_store.clone(),
            trust_proxy: self.trust_proxy.clone(),
            allowlist: self.allowlist.clone(),
            used_tickets: self.used_tickets.clone(),
            used_hosted_actions: self.used_hosted_actions.clone(),
            auto_approval_ticks: self.auto_approval_ticks.clone(),
            hold_sweep_ticks: self.hold_sweep_ticks.clone(),
            last_auto_approval_at_ms: self.last_auto_approval_at_ms.clone(),
            last_hold_sweep_at_ms: self.last_hold_sweep_at_ms.clone(),
            login_attempts: self.login_attempts.clone(),
            started_at: self.started_at,
            metrics: self.metrics.clone(),
            rail_requests: self.rail_requests.clone(),
            socket_resets: self.socket_resets.clone(),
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
        // Validate configured invariants at startup as well as when loaded from the environment,
        // so a directly constructed Config cannot bypass production hardening or plane checks.
        config.validate()?;
        let business_zone = BusinessZone::parse(&config.timezone).ok_or_else(|| {
            ApiError::new(
                500,
                "CONFIG_ERROR",
                format!(
                    "FAKE_RAILS_TIMEZONE must be a valid IANA time zone (got '{}')",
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
        let plane = crate::plane::normalize_plane(&config.execution_plane).ok_or_else(|| {
            ApiError::new(
                500,
                "CONFIG_ERROR",
                "execution plane must be SANDBOX or LIVE",
            )
        })?;
        let db = if config.store_mode == "postgres" {
            if config.in_memory_tx {
                return Err(ApiError::new(
                    500,
                    "CONFIG_ERROR",
                    "FAKE_RAILS_IN_MEMORY_TX is not supported with the PostgreSQL store",
                ));
            }
            let url = config.database_url.as_deref().ok_or_else(|| {
                ApiError::new(
                    500,
                    "CONFIG_ERROR",
                    "FAKE_RAILS_DATABASE_URL is required when FAKE_RAILS_STORE=postgres",
                )
            })?;
            Db::open_postgres_with_zone_and_plane(url, business_zone, plane)?
        } else {
            Db::open_with_zone_and_plane(&config.db_path, business_zone, plane)?
        };
        crate::chaos::ensure_default_scenarios_in_plane(&db, plane)?;
        crate::accounts::ensure_default_accounts_in_plane(&db, plane)?;
        crate::provider_auth::ensure_bootstrap_credential(&db, &config)?;
        let tx_store = if config.in_memory_tx {
            let accounts = crate::accounts::list_all_accounts(&db)?;
            Some(Arc::new(ShardedTxStore::new(accounts)))
        } else {
            None
        };
        let hub = Hub::new();
        let config = Arc::new(config);
        let webhooks = WebhookService::new(db.clone(), config.clone(), hub.clone());
        let metrics = Arc::new(HttpMetricsRegistry::new("pg_fake_rails"));
        let rail_requests = metrics.register_counter(
            "pg_fake_rails_rail_requests_total",
            "Gateway rail protocol requests served.",
        );
        let socket_resets = metrics.register_counter(
            "pg_fake_rails_socket_resets_total",
            "Rail requests terminated with a TCP reset (SOCKET_RESET_MID_STREAM).",
        );
        Ok(Self {
            config,
            db,
            hub,
            webhooks,
            tx_store,
            trust_proxy,
            allowlist,
            used_tickets: Arc::new(Mutex::new(HashMap::new())),
            used_hosted_actions: Arc::new(Mutex::new(HashMap::new())),
            auto_approval_ticks: Arc::new(AtomicU64::new(0)),
            hold_sweep_ticks: Arc::new(AtomicU64::new(0)),
            last_auto_approval_at_ms: Arc::new(AtomicU64::new(0)),
            last_hold_sweep_at_ms: Arc::new(AtomicU64::new(0)),
            login_attempts: Arc::new(Mutex::new(HashMap::new())),
            started_at: chrono::Utc::now(),
            metrics,
            rail_requests,
            socket_resets,
        })
    }

    /// Records one gateway rail request (the listener observes HTTP metrics separately).
    pub fn observe_rail_request(&self) {
        self.rail_requests.fetch_add(1, Ordering::Relaxed);
    }

    /// Records one `SOCKET_RESET_MID_STREAM` transport abort.
    pub fn observe_socket_reset(&self) {
        self.socket_resets.fetch_add(1, Ordering::Relaxed);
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
    fn rejects_invalid_timezone_and_trust_proxy_values() {
        let mut config = Config::test_config(":memory:");
        config.timezone = "Europe/Atlantis".to_owned();
        assert_eq!(
            AppState::new(config).expect_err("zone").code,
            "CONFIG_ERROR"
        );
        let mut config = Config::test_config(":memory:");
        config.timezone = "Europe/London".to_owned();
        assert!(AppState::new(config).is_ok());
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
        assert_eq!(state.db.business_zone(), BusinessZone::UTC);
        assert!(!state.db.business_date().is_empty());
    }

    #[test]
    fn metrics_registry_exposes_http_rail_and_reset_counters() {
        let mut config = Config::test_config(":memory:");
        config.timezone = "Europe/London".to_owned();
        let state = AppState::new(config).expect("state");
        state.observe_rail_request();
        state.observe_rail_request();
        state.observe_socket_reset();
        state.metrics.observe(200, 1.5);
        state.metrics.observe(499, 0.5);
        let rendered = state.metrics.render();
        assert!(rendered.contains("pg_fake_rails_http_requests_total 2"));
        assert!(rendered.contains("pg_fake_rails_rail_requests_total 2"));
        assert!(rendered.contains("pg_fake_rails_socket_resets_total 1"));
        assert!(rendered.contains("class=\"4xx\""));
    }
}
