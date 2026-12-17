//! Shared checkout money-path wiring (P5-T06..T08).
//!
//! Builds the long-lived ports once (store, slots, provider, egress factory, ledger, vault,
//! transition sink, case sink, post-settlement reporting evaluator and the refund inquiry scheduler)
//! and a per-attempt [`RailEngine`] whose egress/credential ports are bound to the attempt's pinned
//! gateway version and credential set (`PgEgressAdapter::bind`).
//!
//! The wiring is intentionally thin: every adapter is the tested `pg-flow-engine` one; this module
//! only chooses the process-wide configuration (env knobs) and the executor limits.

#![forbid(unsafe_code)]

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use pg_flow_engine::adapters::{
    EgressAdapterConfig, PgCaseSink, PgEgressAdapter, PgFinalizeUnit, PgFlowProvider, PgFlowStore,
    PgLedgerAdapter, PgSlotStore, PgTransitionSink, PgVaultAdapter,
};
use pg_flow_engine::clock::{OsRng, SystemClock};
use pg_flow_engine::engine::{RailEngine, RailEngineOptions};
use pg_flow_engine::ports::{Attempt, FlowStore, ReconciliationScheduler, ReportingEvaluator};
use pg_flow_engine::step::{StepExecutor, StepExecutorOptions};
use pg_http::ApiError;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::worker_ports::refund_scheduler::PgRefundInquiryScheduler;
use crate::worker_ports::reporting_evaluator::PgReportingEvaluator;

/// Long-lived checkout ports.
pub struct CheckoutPorts {
    pub pool: PgPool,
    pub store: Arc<PgFlowStore>,
    pub slots: Arc<PgSlotStore>,
    pub flow: Arc<PgFlowProvider>,
    pub egress: Arc<PgEgressAdapter>,
    pub ledger: Arc<PgLedgerAdapter>,
    /// One-transaction finalize seam (claim + slot + ledger + status), TS `transactionRunner(finalize)`.
    pub finalizer: Arc<PgFinalizeUnit>,
    pub vault: Arc<PgVaultAdapter>,
    pub transitions: Arc<PgTransitionSink>,
    pub cases: Arc<PgCaseSink>,
    /// Post-settlement `ReportingRuleEvaluator` (`DynamicRailEngine.evaluateReporting`).
    pub reporting: Arc<PgReportingEvaluator>,
    /// Refund `UNKNOWN`/`FAILED` inquiry scheduler (`createRefundInquiryScheduler`).
    pub refund_inquiry: Arc<PgRefundInquiryScheduler>,
    /// Return-inquiry cooldown; Redis when configured, process-local only when `REDIS_URL` is
    /// absent. [`Self::set_return_inquiry`] installs the deployment store before requests start.
    return_inquiry: OnceLock<Arc<dyn super::return_cooldown::ReturnInquiryCooldown>>,
    pub clock: Arc<SystemClock>,
    pub rng: Arc<OsRng>,
    allow_insecure_http: bool,
    fake_rails_hosts: Vec<String>,
}

impl std::fmt::Debug for CheckoutPorts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CheckoutPorts")
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field("fake_rails_hosts", &self.fake_rails_hosts.len())
            .finish_non_exhaustive()
    }
}

impl CheckoutPorts {
    /// Build the process-wide ports from the main pool and the deployment env.
    #[must_use]
    pub fn new(pool: PgPool) -> Arc<Self> {
        let allow_insecure_http = std::env::var("FAKE_RAILS_ALLOW_INSECURE_HTTP")
            .ok()
            .is_some_and(|value| truthy(&value));
        let allow_private_hosts = std::env::var("ALLOW_PRIVATE_OUTBOUND_HOSTS")
            .ok()
            .is_some_and(|value| truthy(&value));
        let allow_any_host = std::env::var("ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST")
            .ok()
            .is_some_and(|value| truthy(&value));
        let fake_rails_hosts = std::env::var("FAKE_RAILS_ALLOWED_HOSTS")
            .or_else(|_| std::env::var("ALLOW_FAKE_RAILS_HOSTS"))
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let mut extra_ports = vec![4104, 8444, 4000, 4005];
        for key in ["FAKE_RAILS_PUBLIC_BASE_URL", "FAKE_RAILS_CONTROL_URL"] {
            if let Ok(raw) = std::env::var(key) {
                if let Ok(parsed) = url::Url::parse(raw.trim()) {
                    if let Some(port) = parsed.port() {
                        if !extra_ports.contains(&port) {
                            extra_ports.push(port);
                        }
                    }
                }
            }
        }
        let egress_config = EgressAdapterConfig {
            allow_insecure_http,
            allow_private_hosts,
            extra_ports,
            allow_any_host,
            trust_roots_pem: Vec::new(),
            resolver: None,
            connect_timeout: Duration::from_millis(5_000),
            read_timeout: Duration::from_millis(30_000),
            total_timeout: Duration::from_millis(30_000),
        };
        let vault = Arc::new(PgVaultAdapter::from_process_env());
        let egress = Arc::new(PgEgressAdapter::new(
            pool.clone(),
            vault.clone(),
            egress_config,
        ));
        let store = Arc::new(
            PgFlowStore::new(pool.clone())
                .with_context_cipher(vault.clone())
                .with_async_step_log_batcher(),
        );
        let account_cache =
            Arc::new(pg_ledger::AccountCache::new().with_fallback_ttl(Duration::from_secs(5)));
        let slots =
            Arc::new(PgSlotStore::new(pool.clone()).with_account_cache(account_cache.clone()));
        let ledger = Arc::new(PgLedgerAdapter::new(pool.clone()).with_account_cache(account_cache));
        let finalizer = Arc::new(PgFinalizeUnit::new(
            pool.clone(),
            store.clone(),
            slots.clone(),
            Some(ledger.clone()),
        ));
        let reporting = Arc::new(PgReportingEvaluator::from_process_env(pool.clone()));
        let refund_inquiry = Arc::new(PgRefundInquiryScheduler::new(pool.clone()));
        Arc::new(Self {
            store,
            slots,
            flow: Arc::new(PgFlowProvider::new(pool.clone())),
            ledger,
            finalizer,
            cases: Arc::new(PgCaseSink::new(pool.clone())),
            transitions: Arc::new(PgTransitionSink::new(256)),
            reporting,
            refund_inquiry,
            clock: Arc::new(SystemClock),
            rng: Arc::new(OsRng),
            return_inquiry: OnceLock::new(),
            egress,
            vault,
            pool,
            allow_insecure_http,
            fake_rails_hosts,
        })
    }

    /// Install the deployment return-inquiry cooldown. Called once from `AppState::connect`
    /// before the listener or any handler exists; hand-built test state keeps the process-local
    /// fallback.
    pub(crate) fn set_return_inquiry(
        &self,
        store: Arc<dyn super::return_cooldown::ReturnInquiryCooldown>,
    ) {
        let _ = self.return_inquiry.set(store);
    }

    /// The cooldown store. A state that was never configured uses the documented process-local
    /// fallback (tests and non-Redis deployments).
    #[must_use]
    pub(crate) fn return_inquiry(&self) -> &Arc<dyn super::return_cooldown::ReturnInquiryCooldown> {
        self.return_inquiry.get_or_init(|| {
            Arc::new(super::return_cooldown::ProcessReturnInquiryCooldown::default())
                as Arc<dyn super::return_cooldown::ReturnInquiryCooldown>
        })
    }

    /// The post-settlement reporting evaluator (`DynamicRailEngine.evaluateReporting`).
    #[must_use]
    pub(crate) fn reporting_port(&self) -> Arc<dyn ReportingEvaluator> {
        self.reporting.clone()
    }

    /// The refund inquiry scheduler (`DynamicRailEngine.reconciliationScheduler`).
    #[must_use]
    pub(crate) fn reconciliation_port(&self) -> Arc<dyn ReconciliationScheduler> {
        self.refund_inquiry.clone()
    }

    /// Load one attempt through the flow store.
    pub async fn load_attempt(&self, attempt_id: &str) -> Result<Option<Attempt>, ApiError> {
        self.store.load_attempt(attempt_id).await.map_err(|error| {
            tracing::error!(error = %error, "checkout attempt load failed");
            ApiError::server_error()
        })
    }

    /// Build the engine for one attempt. The egress and credential ports are bound to the attempt's
    /// pinned gateway version/credential set; everything else is shared.
    pub async fn engine(&self, attempt: &Attempt) -> Result<RailEngine, ApiError> {
        let bound = self.egress.bind(attempt).await.map_err(|error| {
            tracing::error!(error = %error, "checkout egress binding failed");
            ApiError::server_error()
        })?;
        let (provider_source, provider_environment) =
            attempt_provider_identity(&self.pool, &attempt.id).await;
        let bound = Arc::new(bound);
        let executor = StepExecutor::new(bound.clone(), self.clock.clone(), self.rng.clone())
            .with_options(StepExecutorOptions {
                allowed_hosts: None,
                allow_any_host: false,
                allow_insecure_http: self.allow_insecure_http,
                fake_rails_hosts: self.fake_rails_hosts.clone(),
                literal_secrets: Vec::new(),
                pan_field_names: vec![
                    "cardNumber".to_owned(),
                    "pan".to_owned(),
                    "card_number".to_owned(),
                    "cvv".to_owned(),
                    "cvc".to_owned(),
                ],
                max_response_bytes: 2 * 1024 * 1024,
                max_json_depth: 64,
                default_timeout_ms: 30_000,
                egress_policy: None,
                resolver: None,
                sandbox_plane_pinned: crate::routes::checkout::sandbox_plane_pinned(),
                provider_source,
                provider_environment,
            });
        Ok(RailEngine::new(RailEngineOptions {
            store: self.store.clone(),
            slots: self.slots.clone(),
            flow: self.flow.clone(),
            executor: Arc::new(executor),
            clock: self.clock.clone(),
            vault: Some(self.vault.clone()),
            ledger: Some(self.ledger.clone()),
            credentials: Some(bound),
            transition_sink: Some(self.transitions.clone()),
            callback_verifier: None,
            callback_inbox: None,
            reconciliation: Some(self.reconciliation_port()),
            cases: Some(self.cases.clone()),
            reporting: Some(self.reporting_port()),
            pan_field_names: vec![
                "cardNumber".to_owned(),
                "pan".to_owned(),
                "card_number".to_owned(),
            ],
        }))
    }
}

/// Reads the provider classification snapshot of an attempt (the same fields persisted by the
/// database trigger at attempt creation). The flow executor uses it to allow official provider
/// sandbox APIs inside the Sandbox execution plane while keeping emulated providers pinned to
/// the scoped Fake Rails endpoint allowlist.
pub(crate) async fn attempt_provider_identity(
    pool: &PgPool,
    attempt_id: &str,
) -> (Option<String>, Option<String>) {
    let row: Result<Option<(String, String)>, _> = sqlx::query_as(
        "SELECT provider_source::text, provider_environment::text \
           FROM payment_attempts WHERE id::text = $1",
    )
    .bind(attempt_id)
    .fetch_optional(pool)
    .await;
    match row {
        Ok(Some((source, environment))) => (Some(source), Some(environment)),
        Ok(None) => (None, None),
        Err(error) => {
            tracing::warn!(%error, "provider identity lookup for attempt failed; using legacy policy");
            (None, None)
        }
    }
}

fn truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// Persist the hydration snapshot of one attempt (`client_action`, `public_outputs` and the
/// normalized rail metadata) in one upsert.
///
/// The engine's state write and this snapshot are two statements: the flow store owns the attempt
/// transaction (and the caller may already have finalized the payment), so the snapshot is written
/// immediately after the engine returns and is deliberately **best effort**. A telemetry failure
/// must never turn a committed payment into a `500`; callers log the error. `payment_attempts`
/// keeps the canonical `public_outputs` for hydration, while this row carries the same values next
/// to `client_action` and `rail_metadata` for replay/audit.
pub(crate) async fn persist_attempt_details(
    pool: &PgPool,
    attempt_id: Uuid,
    attempt: &Attempt,
    client_action: Option<&Value>,
    public_outputs: &Map<String, Value>,
) -> Result<(), sqlx::Error> {
    let rail_metadata = json!({
        "gatewayId": attempt.gateway_id,
        "gatewayVersionId": attempt.gateway_version_id,
        "routeId": attempt.route_id,
        "railId": attempt.rail_id,
        "credentialSetId": attempt.credential_set_id,
        "walletId": attempt.wallet_id,
        "subMode": attempt.sub_mode,
        "env": attempt.env.as_str(),
        "ownershipMode": attempt.ownership_mode.as_str(),
        "feeBearer": match attempt.fee_bearer {
            pg_flow_engine::ports::FeeBearer::MerchantAbsorbs => "MERCHANT_ABSORBS",
            pg_flow_engine::ports::FeeBearer::PayerSurcharge => "PAYER_SURCHARGE",
            pg_flow_engine::ports::FeeBearer::Split => "SPLIT",
        },
        "currency": attempt.currency,
        "reference": attempt.reference,
    });
    let client_action = client_action.cloned().unwrap_or(Value::Null);
    let public_outputs = Value::Object(public_outputs.clone());
    sqlx::query(
        "INSERT INTO payment_attempt_details
             (attempt_id, client_action, public_outputs, rail_metadata)
         VALUES ($1, $2::jsonb, $3::jsonb, $4::jsonb)
         ON CONFLICT (attempt_id) DO UPDATE
           SET client_action = EXCLUDED.client_action,
               public_outputs = EXCLUDED.public_outputs,
               rail_metadata = EXCLUDED.rail_metadata,
               updated_at = now()",
    )
    .bind(attempt_id)
    .bind(client_action)
    .bind(public_outputs)
    .bind(rail_metadata)
    .execute(pool)
    .await
    .map(|_| ())
}
