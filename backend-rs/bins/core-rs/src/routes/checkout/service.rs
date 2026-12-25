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
use pg_flow_engine::policy::OutboundPolicyOptions;
use pg_flow_engine::ports::{Attempt, FlowStore, ReconciliationScheduler, ReportingEvaluator};
use pg_flow_engine::step::{StepExecutor, StepExecutorOptions};
use pg_http::ApiError;
use pg_provider_policy::{
    DeploymentEnvironment, ExecutionPlane as ProviderExecutionPlane, PolicyContext,
    ProviderEnvironment, ProviderSource,
};
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::worker_ports::refund_scheduler::PgRefundInquiryScheduler;
use crate::worker_ports::reporting_evaluator::PgReportingEvaluator;

/// Captured testing-server attestation material re-verified at runtime so an expired
/// attestation immediately deactivates emulated Live providers (POL-02).
#[derive(Clone)]
struct AttestationWatch {
    raw: String,
    pubkey: Option<String>,
    keyring_raw: Option<String>,
    fingerprint: String,
    allowed_key_ids: Vec<String>,
    deployment_name: String,
    deployment_environment: DeploymentEnvironment,
}

impl AttestationWatch {
    fn capture(env: &pg_config::Env) -> Option<Self> {
        if !env_truthy_env(env, "TESTING_SERVER") {
            return None;
        }
        let deployment_environment_name = env
            .get_non_empty("DEPLOYMENT_ENV")
            .or_else(|| env.get_non_empty("DEPLOYMENT_ENVIRONMENT"))
            .or_else(|| env.get_non_empty("ENVIRONMENT"))
            .unwrap_or_else(|| {
                if env.get_non_empty("NODE_ENV").as_deref() == Some("production") {
                    "production".to_owned()
                } else {
                    "development".to_owned()
                }
            });
        let deployment_environment = DeploymentEnvironment::parse(&deployment_environment_name)
            .unwrap_or(DeploymentEnvironment::Development);
        if deployment_environment.is_production() {
            return None;
        }
        let allowed_key_ids: Vec<String> = env
            .get_non_empty("TESTING_SERVER_ATTESTATION_KEY_IDS")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            raw: env.get_non_empty("TESTING_SERVER_ATTESTATION")?,
            pubkey: env.get_non_empty("TESTING_SERVER_ATTESTATION_PUBKEY"),
            keyring_raw: env.get_non_empty("TESTING_SERVER_ATTESTATION_PUBKEYS"),
            fingerprint: env.get_non_empty("TESTING_SERVER_CONFIG_FINGERPRINT")?,
            allowed_key_ids,
            deployment_name: env
                .get_non_empty("DEPLOYMENT_NAME")
                .unwrap_or_else(|| "payment-gateway".to_owned()),
            deployment_environment,
        })
    }

    fn verify_now(&self) -> bool {
        let now = chrono::Utc::now().timestamp();
        let keyring = self
            .keyring_raw
            .as_deref()
            .map(pg_provider_policy::parse_attestation_keyring);
        match (keyring, self.pubkey.as_deref()) {
            (Some(Ok(keys)), _) if !keys.is_empty() => {
                pg_provider_policy::verify_testing_server_attestation_keyring(
                    &self.raw,
                    &keys,
                    &self.deployment_name,
                    self.deployment_environment,
                    Some(&self.fingerprint),
                    &self.allowed_key_ids,
                    now,
                )
                .is_ok()
            }
            (Some(Err(_)), _) => false,
            (_, Some(public_key)) => pg_provider_policy::decode_verifying_key(public_key)
                .ok()
                .and_then(|verifying_key| {
                    pg_provider_policy::verify_testing_server_attestation_bound(
                        &self.raw,
                        &verifying_key,
                        &self.deployment_name,
                        self.deployment_environment,
                        Some(&self.fingerprint),
                        &self.allowed_key_ids,
                        now,
                    )
                    .ok()
                })
                .is_some(),
            _ => false,
        }
    }
}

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
    /// Runtime provider-policy context (deployment × plane × attestation × opt-in).
    policy_context: PolicyContext,
    /// Re-evaluates the attestation expiry on every egress bind/send and policy read.
    policy_context_provider: Arc<dyn Fn() -> PolicyContext + Send + Sync>,
    /// Scoped emulator (Fake Rails) host allowlist. Used only for EMULATED_FAKE_RAILS attempts.
    emulator_hosts: Vec<String>,
    /// Extra ports permitted only for emulated endpoints.
    emulator_extra_ports: Vec<u16>,
}

impl std::fmt::Debug for CheckoutPorts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CheckoutPorts")
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field("policy_context", &self.policy_context)
            .field("emulator_hosts", &self.emulator_hosts.len())
            .field("emulator_extra_ports", &self.emulator_extra_ports)
            .finish_non_exhaustive()
    }
}

impl CheckoutPorts {
    /// Build the process-wide ports from the main pool and the deployment env.
    #[must_use]
    pub fn new(pool: PgPool) -> Arc<Self> {
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let policy_context = policy_context_from_env(&env);
        Self::build(pool, policy_context, &env)
    }

    fn build(pool: PgPool, policy_context: PolicyContext, env: &pg_config::Env) -> Arc<Self> {
        let attestation_watch = AttestationWatch::capture(env);
        let base_policy_context = policy_context;
        let watch_for_policy = attestation_watch.clone();
        let policy_context_provider: Arc<dyn Fn() -> PolicyContext + Send + Sync> =
            Arc::new(move || {
                let mut context = base_policy_context;
                if context.testing_server_attested
                    && !watch_for_policy
                        .as_ref()
                        .is_some_and(AttestationWatch::verify_now)
                {
                    context.testing_server_attested = false;
                    context.allow_official_sandbox_on_live = false;
                }
                context
            });
        let allow_insecure_http = env_truthy_env(env, "FAKE_RAILS_ALLOW_INSECURE_HTTP")
            || env_truthy_env(env, "PROVIDER_EMULATOR_ALLOW_INSECURE_HTTP");
        let allow_private_hosts = env_truthy_env(env, "ALLOW_PRIVATE_OUTBOUND_HOSTS");
        let allow_any_host = env_truthy_env(env, "ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST");
        let emulator_hosts = emulator_hosts_from_env(env);
        let mut emulator_extra_ports = vec![4104, 8444];
        for key in [
            "FAKE_RAILS_PUBLIC_BASE_URL",
            "PROVIDER_EMULATOR_BASE_URL",
            "FAKE_RAILS_CONTROL_URL",
        ] {
            if let Some(raw) = env.get_non_empty(key) {
                if let Ok(parsed) = url::Url::parse(raw.trim()) {
                    if let Some(port) = parsed.port() {
                        if !emulator_extra_ports.contains(&port) {
                            emulator_extra_ports.push(port);
                        }
                    }
                }
            }
        }
        if let Some(raw) = env.get_non_empty("PROVIDER_EMULATOR_ALLOWED_PORTS") {
            for entry in raw.split(',') {
                if let Ok(port) = entry.trim().parse::<u16>() {
                    if port != 0 && !emulator_extra_ports.contains(&port) {
                        emulator_extra_ports.push(port);
                    }
                }
            }
        }
        let trust_roots_pem = emulator_trust_roots(env);
        let egress_config = EgressAdapterConfig {
            allow_insecure_http,
            allow_private_hosts,
            extra_ports: emulator_extra_ports.clone(),
            allow_any_host,
            trust_roots_pem: Vec::new(),
            emulator_trust_roots_pem: trust_roots_pem,
            resolver: None,
            connect_timeout: Duration::from_millis(5_000),
            read_timeout: Duration::from_millis(30_000),
            total_timeout: Duration::from_millis(30_000),
            policy_context: Some(policy_context),
            policy_context_provider: Some(policy_context_provider.clone()),
            // A short bounded TTL keeps credential rotations and gateway allowlist changes
            // visible across replicas without a restart while preserving hot-path caching.
            cache_ttl: Duration::from_secs(1),
            emulator_hosts: emulator_hosts.clone(),
            emulator_extra_ports: emulator_extra_ports.clone(),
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
            policy_context,
            policy_context_provider,
            emulator_hosts,
            emulator_extra_ports,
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
        let identity = attempt_provider_identity(&self.pool, &attempt.id).await?;
        let policy = self.outbound_policy(&identity);
        let bound = Arc::new(bound);
        let executor = StepExecutor::new(bound.clone(), self.clock.clone(), self.rng.clone())
            .with_options(StepExecutorOptions {
                allowed_hosts: None,
                allow_any_host: false,
                allow_insecure_http: self.allow_insecure_http,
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
                ..StepExecutorOptions::default()
            })
            .with_outbound_policy(policy);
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

    /// Builds the runtime outbound policy for one attempt from its verified provider identity.
    #[must_use]
    pub(crate) fn outbound_policy(
        &self,
        identity: &AttemptProviderIdentity,
    ) -> OutboundPolicyOptions {
        OutboundPolicyOptions {
            policy_context: self.current_policy_context(),
            provider_source: Some(identity.provider_source.clone()),
            provider_environment: Some(identity.provider_environment.clone()),
            endpoint_class: None,
            gateway_allowed_hosts: identity.gateway_allowed_hosts.clone(),
            emulator_hosts: self.emulator_hosts.clone(),
            emulator_extra_ports: self.emulator_extra_ports.clone(),
            allow_insecure_http_emulator: self.allow_insecure_http,
            official_extra_ports: Vec::new(),
        }
    }

    /// The current runtime provider-policy context, re-validating the attestation expiry so an
    /// expired testing-server attestation stops permitting emulated providers immediately.
    #[must_use]
    fn current_policy_context(&self) -> PolicyContext {
        (self.policy_context_provider)()
    }

    /// The runtime provider-policy context of this process.
    #[must_use]
    pub(crate) fn policy_context(&self) -> PolicyContext {
        self.current_policy_context()
    }

    /// Builds `StepExecutorOptions` for a request whose attempt identity is already resolved.
    #[must_use]
    pub(crate) fn step_executor_options(&self) -> StepExecutorOptions {
        StepExecutorOptions {
            allowed_hosts: None,
            allow_any_host: false,
            allow_insecure_http: self.allow_insecure_http,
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
            ..StepExecutorOptions::default()
        }
    }
}

/// The attempt's persisted provider classification snapshot plus the pinned gateway
/// environment host allowlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AttemptProviderIdentity {
    pub provider_source: String,
    pub provider_environment: String,
    pub gateway_allowed_hosts: Vec<String>,
}

/// Reads and validates the provider classification snapshot of an attempt.
///
/// Fails closed: a lookup error, a missing attempt row, a missing/unknown classification or a
/// disagreement between the attempt snapshot, its gateway and its pinned route are errors. Live
/// execution never falls back to a legacy unclassified policy.
pub(crate) async fn attempt_provider_identity(
    pool: &PgPool,
    attempt_id: &str,
) -> Result<AttemptProviderIdentity, ApiError> {
    let Ok(attempt_uuid) = Uuid::parse_str(attempt_id) else {
        return Err(ApiError::new(
            500,
            "PROVIDER_POLICY_UNRESOLVED",
            "The payment attempt has no provider classification snapshot",
        ));
    };
    let row: Result<Option<AttemptIdentityRow>, sqlx::Error> = sqlx::query_as(
        "SELECT a.provider_source::text AS attempt_source,
                a.provider_environment::text AS attempt_environment,
                g.provider_source::text AS gateway_source,
                g.provider_environment::text AS gateway_environment,
                rr.provider_source::text AS route_source,
                rr.provider_environment::text AS route_environment,
                COALESCE(
                    (SELECT ge.allowed_hosts FROM gateway_environments ge
                      WHERE ge.gateway_version_id = a.gateway_version_id AND ge.env = a.env),
                    '[]'::jsonb
                ) AS gateway_allowed_hosts
           FROM payment_attempts a
           JOIN gateway_versions gv ON gv.id = a.gateway_version_id
           JOIN gateways g ON g.id = gv.gateway_id
           JOIN rail_routes rr ON rr.id = a.route_id
          WHERE a.id = $1",
    )
    .bind(attempt_uuid)
    .fetch_optional(pool)
    .await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => {
            return Err(ApiError::new(
                500,
                "PROVIDER_POLICY_UNRESOLVED",
                "The payment attempt has no provider classification snapshot",
            ))
        }
        Err(error) => {
            tracing::error!(%error, "provider identity lookup for attempt failed");
            return Err(ApiError::new(
                503,
                "PROVIDER_IDENTITY_UNAVAILABLE",
                "The provider classification of the attempt could not be read",
            ));
        }
    };
    validate_attempt_identity_row(row)
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct AttemptIdentityRow {
    attempt_source: String,
    attempt_environment: String,
    gateway_source: String,
    gateway_environment: String,
    route_source: String,
    route_environment: String,
    gateway_allowed_hosts: Value,
}

fn validate_attempt_identity_row(
    row: AttemptIdentityRow,
) -> Result<AttemptProviderIdentity, ApiError> {
    let attempt_source = normalized_classification(&row.attempt_source);
    let attempt_environment = normalized_classification(&row.attempt_environment);
    let gateway_source = normalized_classification(&row.gateway_source);
    let gateway_environment = normalized_classification(&row.gateway_environment);
    let route_source = normalized_classification(&row.route_source);
    let route_environment = normalized_classification(&row.route_environment);
    if attempt_source.is_empty()
        || attempt_environment.is_empty()
        || ProviderSource::parse(&attempt_source).is_none()
        || ProviderEnvironment::parse(&attempt_environment).is_none()
    {
        return Err(ApiError::new(
            500,
            "PROVIDER_POLICY_UNRESOLVED",
            "The payment attempt has no valid provider classification snapshot",
        ));
    }
    if attempt_source != gateway_source
        || attempt_environment != gateway_environment
        || attempt_source != route_source
        || attempt_environment != route_environment
    {
        return Err(ApiError::new(
            409,
            "PROVIDER_IDENTITY_MISMATCH",
            "The payment attempt provider classification disagrees with its pinned gateway or route",
        ));
    }
    let gateway_allowed_hosts = match row.gateway_allowed_hosts {
        Value::Array(entries) => entries
            .into_iter()
            .filter_map(|entry| entry.as_str().map(str::to_owned))
            .filter(|entry| !entry.trim().is_empty())
            .collect(),
        Value::Null => Vec::new(),
        _ => {
            return Err(ApiError::new(
                500,
                "PROVIDER_POLICY_UNRESOLVED",
                "The pinned gateway environment host allowlist is malformed",
            ))
        }
    };
    Ok(AttemptProviderIdentity {
        provider_source: attempt_source,
        provider_environment: attempt_environment,
        gateway_allowed_hosts,
    })
}

fn normalized_classification(value: &str) -> String {
    value.trim().to_ascii_uppercase()
}

/// Reconstructs the runtime policy context from the same environment keys `CoreConfig` reads.
/// The Ed25519 testing-server attestation is verified here as well, so a forged `TESTING_SERVER`
/// flag without a valid attestation stays false. Production never activates testing-server
/// behaviour.
pub(crate) fn policy_context_from_env(env: &pg_config::Env) -> PolicyContext {
    let plane = env
        .get_non_empty("EXECUTION_PLANE")
        .and_then(|value| ProviderExecutionPlane::parse(&value))
        .unwrap_or(ProviderExecutionPlane::Live);
    let deployment_environment_name = env
        .get_non_empty("DEPLOYMENT_ENV")
        .or_else(|| env.get_non_empty("DEPLOYMENT_ENVIRONMENT"))
        .or_else(|| env.get_non_empty("ENVIRONMENT"))
        .unwrap_or_else(|| {
            if env.get_non_empty("NODE_ENV").as_deref() == Some("production") {
                "production".to_owned()
            } else {
                "development".to_owned()
            }
        });
    let deployment_environment = DeploymentEnvironment::parse(&deployment_environment_name)
        .unwrap_or(DeploymentEnvironment::Development);
    let deployment_name = env
        .get_non_empty("DEPLOYMENT_NAME")
        .unwrap_or_else(|| "payment-gateway".to_owned());
    let testing_server_requested = env_truthy_env(env, "TESTING_SERVER");
    let testing_server_attested = if testing_server_requested
        && !deployment_environment.is_production()
    {
        let raw = env.get_non_empty("TESTING_SERVER_ATTESTATION");
        let pubkey = env.get_non_empty("TESTING_SERVER_ATTESTATION_PUBKEY");
        let fingerprint = env.get_non_empty("TESTING_SERVER_CONFIG_FINGERPRINT");
        let keyring_raw = env.get_non_empty("TESTING_SERVER_ATTESTATION_PUBKEYS");
        let allowed_key_ids: Vec<String> = env
            .get_non_empty("TESTING_SERVER_ATTESTATION_KEY_IDS")
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let now = chrono::Utc::now().timestamp();
        match (raw, fingerprint) {
            (Some(raw), Some(fingerprint)) => {
                let keyring = keyring_raw
                    .as_deref()
                    .map(pg_provider_policy::parse_attestation_keyring);
                match (keyring, pubkey) {
                    (Some(Ok(keys)), _) if !keys.is_empty() => {
                        pg_provider_policy::verify_testing_server_attestation_keyring(
                            &raw,
                            &keys,
                            &deployment_name,
                            deployment_environment,
                            Some(&fingerprint),
                            &allowed_key_ids,
                            now,
                        )
                        .is_ok()
                    }
                    (Some(Err(_)), _) => false,
                    (_, Some(public_key)) => pg_provider_policy::decode_verifying_key(&public_key)
                        .ok()
                        .and_then(|verifying_key| {
                            pg_provider_policy::verify_testing_server_attestation_bound(
                                &raw,
                                &verifying_key,
                                &deployment_name,
                                deployment_environment,
                                Some(&fingerprint),
                                &allowed_key_ids,
                                now,
                            )
                            .ok()
                        })
                        .is_some(),
                    _ => false,
                }
            }
            _ => false,
        }
    } else {
        false
    };
    let allow_official_sandbox_on_live = (env_truthy_env(env, "ALLOW_OFFICIAL_SANDBOX_ON_LIVE")
        || env_truthy_env(env, "PROVIDER_ALLOW_OFFICIAL_SANDBOX_ON_LIVE"))
        && testing_server_attested
        && !deployment_environment.is_production();
    PolicyContext {
        deployment_environment,
        testing_server_attested,
        allow_official_sandbox_on_live,
        execution_plane: plane,
    }
}

fn env_truthy_env(env: &pg_config::Env, key: &str) -> bool {
    env.get(key).is_some_and(|value| truthy(&value))
}

/// The scoped emulator (Fake Rails) host allowlist. Falls back to the legacy Fake Rails env for
/// Sandbox cores; the deploy engine should render an explicit `PROVIDER_EMULATOR_ALLOWED_HOSTS`
/// for an attested testing-server Live core.
fn emulator_hosts_from_env(env: &pg_config::Env) -> Vec<String> {
    for key in [
        "PROVIDER_EMULATOR_ALLOWED_HOSTS",
        "EMULATOR_ALLOWED_HOSTS",
        "FAKE_RAILS_ALLOWED_HOSTS",
    ] {
        if let Some(raw) = env.get_non_empty(key) {
            let hosts: Vec<String> = raw
                .split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned)
                .collect();
            if !hosts.is_empty() {
                return hosts;
            }
        }
    }
    Vec::new()
}

/// Internal CA trust roots for emulated provider endpoints configured over HTTPS. Official
/// provider calls keep the system trust store (trust roots are never disabled or bypassed).
fn emulator_trust_roots(env: &pg_config::Env) -> Vec<String> {
    for key in [
        "PROVIDER_EGRESS_CA_PATH",
        "FAKE_RAILS_CA_CERT_PATH",
        // Deployment internal CA delivered through systemd `LoadCredential` (`MTLS_CA_CERT_PATH`).
        "MTLS_CA_CERT_PATH",
    ] {
        if let Some(path) = env.get_non_empty(key) {
            match std::fs::read_to_string(path.trim()) {
                Ok(pem) if !pem.trim().is_empty() => return vec![pem],
                Ok(_) => tracing::warn!(key, "configured egress CA file is empty"),
                Err(error) => {
                    tracing::warn!(key, %error, "configured egress CA file is unreadable")
                }
            }
        }
    }
    Vec::new()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        attempt_source: &str,
        attempt_environment: &str,
        gateway_source: &str,
        gateway_environment: &str,
        route_source: &str,
        route_environment: &str,
        hosts: Value,
    ) -> AttemptIdentityRow {
        AttemptIdentityRow {
            attempt_source: attempt_source.to_owned(),
            attempt_environment: attempt_environment.to_owned(),
            gateway_source: gateway_source.to_owned(),
            gateway_environment: gateway_environment.to_owned(),
            route_source: route_source.to_owned(),
            route_environment: route_environment.to_owned(),
            gateway_allowed_hosts: hosts,
        }
    }

    #[test]
    fn attempt_identity_requires_matching_attempt_gateway_and_route_snapshots() {
        let identity = validate_attempt_identity_row(row(
            "EMULATED_FAKE_RAILS",
            "EMULATOR",
            "EMULATED_FAKE_RAILS",
            "EMULATOR",
            "EMULATED_FAKE_RAILS",
            "EMULATOR",
            json!(["fake-rails.internal"]),
        ))
        .expect("consistent snapshot");
        assert_eq!(identity.provider_source, "EMULATED_FAKE_RAILS");
        assert_eq!(identity.provider_environment, "EMULATOR");
        assert_eq!(identity.gateway_allowed_hosts, vec!["fake-rails.internal"]);

        for mismatch in [
            row(
                "EMULATED_FAKE_RAILS",
                "EMULATOR",
                "OFFICIAL_PROVIDER",
                "PRODUCTION",
                "EMULATED_FAKE_RAILS",
                "EMULATOR",
                json!([]),
            ),
            row(
                "EMULATED_FAKE_RAILS",
                "EMULATOR",
                "EMULATED_FAKE_RAILS",
                "EMULATOR",
                "OFFICIAL_PROVIDER",
                "SANDBOX",
                json!([]),
            ),
        ] {
            let error = validate_attempt_identity_row(mismatch).expect_err("mismatch");
            assert_eq!(error.code, "PROVIDER_IDENTITY_MISMATCH");
            assert_eq!(error.status, 409);
        }
    }

    #[test]
    fn attempt_identity_fails_closed_on_missing_unknown_or_malformed_values() {
        let missing = validate_attempt_identity_row(row(
            "",
            "EMULATOR",
            "",
            "EMULATOR",
            "",
            "EMULATOR",
            json!([]),
        ))
        .expect_err("missing classification");
        assert_eq!(missing.code, "PROVIDER_POLICY_UNRESOLVED");

        let unknown = validate_attempt_identity_row(row(
            "LEGACY_UNKNOWN",
            "PRODUCTION",
            "LEGACY_UNKNOWN",
            "PRODUCTION",
            "LEGACY_UNKNOWN",
            "PRODUCTION",
            json!([]),
        ))
        .expect_err("unknown classification");
        assert_eq!(unknown.code, "PROVIDER_POLICY_UNRESOLVED");

        let malformed_hosts = validate_attempt_identity_row(row(
            "OFFICIAL_PROVIDER",
            "SANDBOX",
            "OFFICIAL_PROVIDER",
            "SANDBOX",
            "OFFICIAL_PROVIDER",
            "SANDBOX",
            json!({"not": "an array"}),
        ))
        .expect_err("malformed allowlist");
        assert_eq!(malformed_hosts.code, "PROVIDER_POLICY_UNRESOLVED");
    }

    #[test]
    fn policy_context_is_derived_from_the_verified_environment() {
        let production = pg_config::Env::process()
            .with_value("EXECUTION_PLANE", "LIVE")
            .with_value("DEPLOYMENT_ENV", "production")
            .with_value("TESTING_SERVER", "true")
            .with_value("TESTING_SERVER_ATTESTATION", "{}")
            .with_value("TESTING_SERVER_ATTESTATION_PUBKEY", "invalid")
            .with_value("ALLOW_OFFICIAL_SANDBOX_ON_LIVE", "true");
        // Even with forged/unknown attestation values, production never activates testing-server
        // emulation or official sandbox on Live.
        let context = policy_context_from_env(&production);
        assert_eq!(
            context.deployment_environment,
            DeploymentEnvironment::Production
        );
        assert_eq!(context.execution_plane, ProviderExecutionPlane::Live);
        assert!(!context.testing_server_attested);
        assert!(!context.allow_official_sandbox_on_live);
        assert!(!context.testing_server_active());

        let test_env = pg_config::Env::process()
            .with_value("EXECUTION_PLANE", "SANDBOX")
            .with_value("DEPLOYMENT_ENV", "test")
            .with_value("TESTING_SERVER", "false")
            .with_value("ALLOW_OFFICIAL_SANDBOX_ON_LIVE", "true");
        let context = policy_context_from_env(&test_env);
        assert_eq!(context.deployment_environment, DeploymentEnvironment::Test);
        assert_eq!(context.execution_plane, ProviderExecutionPlane::Sandbox);
        assert!(!context.testing_server_attested);
        assert!(!context.allow_official_sandbox_on_live);
    }

    #[test]
    fn emulator_trust_roots_default_to_the_deployment_internal_ca() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ca = dir.path().join("internal-ca.crt");
        let pem = "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n";
        std::fs::write(&ca, pem).expect("write ca");
        let env =
            pg_config::Env::default().with_value("MTLS_CA_CERT_PATH", ca.display().to_string());
        assert_eq!(emulator_trust_roots(&env), vec![pem.to_owned()]);

        // An explicit emulator CA still wins over the deployment CA fallback.
        let explicit = dir.path().join("explicit-ca.crt");
        let explicit_pem = "-----BEGIN CERTIFICATE-----\nMIIC\n-----END CERTIFICATE-----\n";
        std::fs::write(&explicit, explicit_pem).expect("write explicit ca");
        let env = env.with_value("FAKE_RAILS_CA_CERT_PATH", explicit.display().to_string());
        assert_eq!(emulator_trust_roots(&env), vec![explicit_pem.to_owned()]);
    }
}
