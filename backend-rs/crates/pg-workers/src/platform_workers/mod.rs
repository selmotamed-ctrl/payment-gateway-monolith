//! Platform workers (P6-T07/T08).
//!
//! | Module | Worker | TypeScript source |
//! | :--- | :--- | :--- |
//! | [`ledger`] | [`LedgerInvariantWorker`] | `engine/workers/LedgerInvariantWorker.ts`, `engine/ledger/InvariantVerifier.ts` |
//! | [`ledger`] | [`LedgerShardScalerWorker`] | `engine/workers/LedgerShardScalerWorker.ts`, `engine/ledger/ShardScaler.ts` |
//! | [`object_storage`] | [`ObjectStorageMaintenanceWorker`] | `engine/workers/ObjectStorageWorkers.ts` |
//! | [`gateway_health`] | [`GatewayHealthWorker`] | `engine/routeHealth/{GatewayHealthWorker,decision,policy,RouteHealthProbeService}.ts` |
//!
//! [`create_platform_workers`] returns them in the `productionRuntime` order so a runtime can splice the
//! list into its registration order:
//!
//! `LedgerInvariant` → `LedgerShardScaler` → `ObjectStorageMaintenance` → `GatewayHealth`
//! (`productionRuntime.ts` positions 5, 7, 23 and 25).
//!
//! Every worker is a cluster singleton, delegates its clock to the runtime, takes an explicit
//! configuration struct (no environment reads; the binary owns `WORKER_*`) and returns the number of
//! rows it touched so the health registry can report it.
//!
//! Money is `rust_decimal::Decimal`; rates are `f64` because they are lines/second, never an amount.
//! Secrets, DEKs, KEKs, ciphertext and object content are never logged.

#![forbid(unsafe_code)]

pub mod financial_integrity;
pub mod gateway_health;
pub mod ledger;
pub mod object_storage;

use std::sync::Arc;

use sqlx::PgPool;

use crate::runtime::Worker;

pub use financial_integrity::{
    FinancialIntegrityConfig, FinancialIntegrityWorker, FINANCIAL_INTEGRITY_CURSOR,
};
pub use gateway_health::{
    bucket_start_ms, canary_selected, classify_attempt_outcome, decide_route_health,
    parse_route_health_policy, percentile, AttemptOutcomeClass, CredentialCheckPort,
    CredentialVerdict, GatewayHealthConfig, GatewayHealthWorker, RouteHealthCounts,
    RouteHealthDecision, RouteHealthMode, RouteHealthPolicy, RouteHealthProbe,
    RouteHealthProbeResult, RouteHealthProbeService, DEFAULT_GATEWAY_HEALTH_INTERVAL_MS,
    DEFAULT_SAMPLE_BUCKET_SECONDS, POLICY_CACHE_MS, ROUTE_HEALTH_POLICY_KEY,
};
pub use ledger::{
    aggregate_daily_balance_deltas, apply_entry_to_daily_balances, apply_shard_width,
    decide_shard_width, ensure_account_shards, invariant_drift_notes, js_number,
    ApplyShardWidthInput, ApplyShardWidthResult, DailyBalanceDelta, LedgerInvariantConfig,
    LedgerInvariantWorker, LedgerShardScalerConfig, LedgerShardScalerWorker, ScalerAction,
    ScalerDecision, ScalerInput, ScalerPolicy, ScalerState, DEFAULT_ALPHA, DEFAULT_CONSECUTIVE,
    DEFAULT_COOLDOWN_MS, DEFAULT_INVARIANT_INTERVAL_MS, DEFAULT_MAX_STEP, DEFAULT_MAX_WIDTH,
    DEFAULT_SCALER_INTERVAL_MS, DEFAULT_SHARD_VERIFY_BATCH, DEFAULT_UP_LINES_PER_SEC,
    INVARIANT_CASE_SUBJECT,
};
pub use object_storage::{
    base64_standard, classify_scan, contains_active_content, infected_signature,
    parse_storage_status, DekRewrapper, HolderType, ObjectStorageMaintenanceWorker,
    ObjectStorageWorkerConfig, Pgos1DekRewrapper, RewrappedDek, ScanVerdict,
    ACTIVE_CONTENT_SIGNATURE, EICAR_MARKER, MAX_BATCH,
};

/// The stable worker names, in the order the runtime registers them.
///
/// The names match `pg_db::EXPECTED_SINGLETON_KEYS` and the health registry; `WORKER_DISABLED`
/// accepts them and the TypeScript class names as aliases (`worker_disabled_matches`).
pub const PLATFORM_WORKER_NAMES: [&str; 4] = [
    "LedgerInvariant",
    "LedgerShardScaler",
    "ObjectStorageMaintenance",
    "GatewayHealth",
];

/// The ports and configuration of the four platform workers.
#[derive(Clone, Default)]
pub struct PlatformWorkersConfig {
    pub ledger_invariant: LedgerInvariantConfig,
    pub ledger_shard_scaler: LedgerShardScalerConfig,
    pub object_storage: ObjectStorageWorkerConfig,
    pub gateway_health: GatewayHealthConfig,
    /// The vault (`FsBlobStore` locally, the mTLS daemon remotely). Without it GC and the vault sweep
    /// are skipped; lock reconcile still runs.
    pub object_blob_store: Option<Arc<dyn pg_objstore::BlobStore>>,
    /// The parsed `OBJECT_STORAGE_KEK_KEYRING`; required by the scrub and the AV fallback.
    pub object_keyring: Option<Arc<pg_objstore::KekKeyring>>,
    /// KEK rotation port (see the historical compatibility note).
    pub object_dek_rewrapper: Option<Arc<dyn DekRewrapper>>,
    /// Read-only recovery probes for the route-health worker.
    pub route_health_probe: Option<Arc<dyn RouteHealthProbe>>,
}

impl std::fmt::Debug for PlatformWorkersConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlatformWorkersConfig")
            .field("ledger_invariant", &self.ledger_invariant)
            .field("ledger_shard_scaler", &self.ledger_shard_scaler)
            .field("object_storage", &self.object_storage)
            .field("gateway_health", &self.gateway_health)
            .field("object_blob_store", &self.object_blob_store.is_some())
            .field("object_keyring", &self.object_keyring.is_some())
            .field("object_dek_rewrapper", &self.object_dek_rewrapper.is_some())
            .field("route_health_probe", &self.route_health_probe.is_some())
            .finish()
    }
}

/// Builds the four workers for registration with [`crate::runtime::WorkerRuntime`].
///
/// The caller decides enablement (`WORKER_*_ENABLED`, `WORKER_DISABLED`) and passes only the enabled
/// workers; nothing here starts a timer.
#[must_use]
pub fn create_platform_workers(
    pool: PgPool,
    config: &PlatformWorkersConfig,
) -> Vec<Arc<dyn Worker>> {
    vec![
        Arc::new(LedgerInvariantWorker::new(
            pool.clone(),
            config.ledger_invariant.clone(),
        )),
        Arc::new(LedgerShardScalerWorker::new(
            pool.clone(),
            config.ledger_shard_scaler.clone(),
        )),
        Arc::new(ObjectStorageMaintenanceWorker::new(
            pool.clone(),
            config.object_blob_store.clone(),
            config.object_keyring.clone(),
            config.object_dek_rewrapper.clone(),
            config.object_storage.clone(),
        )),
        Arc::new(GatewayHealthWorker::new(
            pool,
            config.gateway_health.clone(),
            config.route_health_probe.clone(),
        )),
    ]
}

/// `WORKER_DISABLED` matching: the runtime key or the TypeScript class name.
///
/// The TS worker is disabled by its class name (`LedgerInvariantWorker`); the Rust runtime registers the
/// short key of `pg_db::EXPECTED_SINGLETON_KEYS` (`LedgerInvariant`), so both names are accepted.
#[must_use]
pub fn worker_disabled_matches(names: &[&str], disabled: &[String]) -> bool {
    disabled.iter().any(|entry| {
        names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(entry.trim()))
    })
}

/// The accepted disable aliases of every platform worker.
#[must_use]
pub fn platform_worker_aliases(name: &str) -> &'static [&'static str] {
    match name {
        "LedgerInvariant" => &["LedgerInvariant", "LedgerInvariantWorker"],
        "LedgerShardScaler" => &["LedgerShardScaler", "LedgerShardScalerWorker"],
        "ObjectStorageMaintenance" => {
            &["ObjectStorageMaintenance", "ObjectStorageMaintenanceWorker"]
        }
        "GatewayHealth" => &["GatewayHealth", "GatewayHealthWorker"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registration_order_matches_the_typescript_runtime() {
        // The list is documentation but the assertion keeps it from drifting from the module docs.
        assert_eq!(
            PLATFORM_WORKER_NAMES,
            [
                "LedgerInvariant",
                "LedgerShardScaler",
                "ObjectStorageMaintenance",
                "GatewayHealth"
            ]
        );
        for name in PLATFORM_WORKER_NAMES {
            assert!(
                platform_worker_aliases(name).contains(&name),
                "{name} must be its own alias"
            );
        }
    }

    #[test]
    fn disabled_lists_accept_the_short_and_the_class_name() {
        let disabled = vec!["LedgerInvariantWorker".to_owned()];
        assert!(worker_disabled_matches(
            platform_worker_aliases("LedgerInvariant"),
            &disabled
        ));
        let disabled = vec![" ledgershardscaler ".to_owned()];
        assert!(worker_disabled_matches(
            platform_worker_aliases("LedgerShardScaler"),
            &disabled
        ));
        let disabled = vec!["GatewayHealth".to_owned()];
        assert!(worker_disabled_matches(
            platform_worker_aliases("GatewayHealth"),
            &disabled
        ));
        assert!(!worker_disabled_matches(
            platform_worker_aliases("GatewayHealth"),
            &["PollWorker".to_owned()]
        ));
        assert!(!worker_disabled_matches(&[], &["Anything".to_owned()]));
    }
}
