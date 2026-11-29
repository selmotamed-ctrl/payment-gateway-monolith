//! Background worker startup for `core-rs` (P6).
//!
//! The binary builds the process worker runtime here: leader election is already in [`AppState`]; this
//! module registers the `pg_workers` workers in the `productionRuntime` order, applies `WORKER_DISABLED`
//! and `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY`, and reports progress to `AppState.workers` so
//! `GET /health` keeps the TypeScript shape.
//!
//! The HTTP server must not start workers when it fails to listen: `main` calls [`start`] **after** the
//! listener is bound and [`stop`] during graceful shutdown. That ordering is a documented deviation from
//! `index.ts` (where workers start before `listen`), invisible to clients.
//!
//! ## Shape
//!
//! - Workers run on a dedicated Tokio runtime (`WORKER_RUNTIME_THREADS`, default 2) so a slow tick never
//!   delays an HTTP handler (design chapter 3 §2). Both runtimes share the same `Arc` pools.
//! - Singleton workers acquire `worker:<name>` through `state.leader` (the session-safe
//!   `LEADER_ELECTION_DATABASE_URL` connection); every tick re-proves ownership and fails closed.
//! - `WORKER_DISABLED` filters workers **before** registration: a disabled worker is not started and does
//!   not appear in `/health.workers` (P0-T03 on both implementations). The short runtime key and the
//!   TypeScript class name are both accepted (`LedgerInvariant` or `LedgerInvariantWorker`).
//!   The four platform workers report the short keys of `pg_db::EXPECTED_SINGLETON_KEYS`; the older
//!   `pg_workers` workers still report their TypeScript class names, so both spellings are accepted
//!   here (see `DEVIATIONS.md` DEV-079).
//! - A one-second bridge copies the `pg_workers` snapshot into `AppState.workers`. No secret is logged:
//!   configuration is logged by key name only and connector URLs are never printed.
//!
//! ## Ports the binary supplies
//!
//! [`WorkerPorts`] carries the adapters the worker crate cannot own: the gateway inquiry engine,
//! the callback handler, the object vault, the route-health probe, and (built by [`start_inner`])
//! the KYB content reader, the reporting cipher/generator and the audit anchor signer. Without a
//! port the affected worker is either skipped with one warning (the inbound inbox, KYB scan,
//! regulatory report, audit anchor and audit shipper) or runs in its documented degraded mode (the
//! sweeper and the poll worker retry their schedules with "inquiry runtime is not configured", and
//! the probe records `SKIPPED` / `PROBE_NOT_CONFIGURED`, exactly like the TypeScript probe service
//! with a null credential check).
//!
//! The 28 workers of `productionRuntime.ts` are registered here when their ports exist:
//! OutboxRelay, AuditShipper, ExpirySweeper, Poll, InboundInbox, LedgerInvariant,
//! LedgerCheckpoint, LedgerShardScaler, JoinRequestExpiry, Retention, JournalPartition,
//! ExpiryHousekeeping, StatementSchedule, ConsistencyAudit, ObjectStorageMaintenance, GatewayHealth,
//! PlatformMonitor, the six compliance workers and the five notification/lifecycle workers.

#![forbid(unsafe_code)]

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use pg_config::Env;
use pg_objstore::{BlobStore, FsBlobStore, KekKeyring, RemoteMtlsBlobStore, RemoteTlsConfig};
use rust_decimal::Decimal;
use sqlx::PgPool;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{watch, OnceCell};
use tracing::{info, warn};

use pg_workers::checkpoint::{AutoRepairPolicy, CheckpointConfig, LedgerCheckpointWorker};
use pg_workers::compliance_workers::{
    create_compliance_workers, create_kyb_scanner, AnchorSigner, AuditChainAnchorConfig,
    CommissionNettingConfig, CompliancePorts, ComplianceWorkersConfig, KybExpiryConfig,
    KybScanConfig, PeriodicScreeningConfig, RegulatoryReportConfig, VaultReportPayloadCipher,
};
use pg_workers::expiry::{ExpirySweeperConfig, ExpirySweeperWorker, InquiryPort};
use pg_workers::inbox::{InboundEventHandler, InboundInboxWorker, InboxConfig};
use pg_workers::lifecycle_workers::{
    create_lifecycle_workers, AuditShipperConfig, BackgroundJobConfig, CredentialVerifier,
    DeadlineConfig, ExpiryNoticeConfig, LifecyclePorts, LifecycleWorkersConfig,
    MerchantWebhookConfig, OutboxNotificationConfig, ProcessVault, RuntimeNotificationTransport,
    SmtpEmailSender, VaultNoticeCipher,
};
use pg_workers::monitor::{
    MonitorCaseSink, MonitorConfig, MonitorSinkConfig, PgMonitorCaseSink, PlatformMonitorCheck,
    PlatformMonitorWorker,
};
use pg_workers::monitor_checks::{
    create_standard_platform_checks, ServiceProbe, StandardChecksConfig,
};
use pg_workers::outbox::{OutboxRegistry, OutboxRelayConfig, OutboxRelayWorker};
use pg_workers::webhook_fanout::MerchantWebhookFanout;
use pg_workers::platform_workers::{
    CredentialCheckPort, DekRewrapper, GatewayHealthConfig, GatewayHealthWorker,
    LedgerInvariantConfig, LedgerInvariantWorker, LedgerShardScalerConfig, LedgerShardScalerWorker,
    ObjectStorageMaintenanceWorker, ObjectStorageWorkerConfig, PlatformWorkersConfig,
    RouteHealthProbe, RouteHealthProbeService, ScalerPolicy,
};
use pg_workers::poll::{PollConfig, PollWorker};
use pg_workers::remaining_workers::{
    ConsistencyAuditConfig, ConsistencyAuditWorker, ExpiryHousekeepingConfig,
    ExpiryHousekeepingWorker, JoinRequestExpiryConfig, JoinRequestExpiryWorker,
    JournalPartitionConfig, JournalPartitionWorker, RetentionConfig, RetentionWorker,
    StatementScheduleConfig, StatementScheduleWorker,
};
use pg_workers::runtime::{
    LeaderLock, LocalLeaderLock, Worker, WorkerContext, WorkerError, WorkerHandle, WorkerOutcome,
    WorkerRuntime, WorkerRuntimeConfig,
};
use pg_workers::WorkerSnapshot as Snapshot;

use crate::state::AppState;
use crate::worker_ports::anchor;
use crate::worker_ports::credentials::CredentialCheckService;
use crate::worker_ports::kyb::ObjectStorageKybContentSource;
use crate::worker_ports::production::{build_production_ports, VaultObjectReader};
use crate::worker_ports::reporting::BaselineReportOutputGenerator;
use crate::workers::WorkerView;

/// The production registration order (`productionRuntime.ts:415-763`), restricted to the workers this
/// build can construct. Names are the `Worker::name` values the health registry reports.
pub const PRODUCTION_ORDER: [&str; 17] = [
    "OutboxRelayWorker",
    "AuditShipperWorker",
    "ExpirySweeper",
    "Poll",
    "InboundInbox",
    "LedgerInvariant",
    "LedgerCheckpoint",
    "LedgerShardScaler",
    "JoinRequestExpiryWorker",
    "RetentionWorker",
    "JournalPartitionWorker",
    "ExpiryHousekeepingWorker",
    "StatementScheduleWorker",
    "ConsistencyAuditWorker",
    "ObjectStorageMaintenance",
    "GatewayHealth",
    "PlatformMonitor",
];

/// The default startup jitter (`WORKER_STARTUP_JITTER_MS`, Rust-only).
pub const DEFAULT_STARTUP_JITTER_MS: u64 = 1_000;
/// The default slow-tick warning (`WORKER_SLOW_TICK_WARNING_MS`, Rust-only).
pub const DEFAULT_SLOW_TICK_WARNING_MS: u64 = 30_000;
/// `WORKER_RUNTIME_THREADS` default (design chapter 3 §2).
pub const DEFAULT_RUNTIME_THREADS: usize = 2;
/// How often the health bridge copies the worker snapshot (`/health.workers`).
pub const HEALTH_BRIDGE_INTERVAL: Duration = Duration::from_millis(1_000);

#[derive(Debug, thiserror::Error)]
pub enum WorkerRuntimeError {
    #[error("worker configuration: {0}")]
    Config(String),
    #[error("worker runtime: {0}")]
    Runtime(String),
    #[error("worker registration refused: {0}")]
    Refused(String),
}

// ------------------------------------------------------------------------------------------------
// Plan (pure, unit-tested)
// ------------------------------------------------------------------------------------------------

/// Which worker classes this process should start (`WORKER_*_ENABLED`).
///
/// One bool per class mirrors the environment schema; a bitset would obscure the mapping.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerFlags {
    pub outbox: bool,
    pub audit_shipper: bool,
    pub expiry_sweeper: bool,
    pub poll: bool,
    pub inbound_inbox: bool,
    pub ledger_invariant: bool,
    pub ledger_checkpoint: bool,
    pub ledger_shard_scaler: bool,
    pub join_request_expiry: bool,
    pub retention: bool,
    pub journal_partition: bool,
    pub expiry_housekeeping: bool,
    pub statement_schedule: bool,
    pub consistency_audit: bool,
    pub object_storage: bool,
    pub gateway_health: bool,
    pub platform_monitor: bool,
}

impl Default for WorkerFlags {
    fn default() -> Self {
        Self {
            outbox: true,
            audit_shipper: true,
            expiry_sweeper: true,
            poll: true,
            inbound_inbox: true,
            ledger_invariant: true,
            ledger_checkpoint: true,
            ledger_shard_scaler: true,
            join_request_expiry: true,
            // The record retention worker removes regulatory evidence: off unless the deployment asks
            // for it (`WORKER_RETENTION_ENABLED=false` in the TS schema).
            retention: false,
            journal_partition: true,
            expiry_housekeeping: true,
            statement_schedule: true,
            consistency_audit: true,
            object_storage: true,
            gateway_health: true,
            platform_monitor: true,
        }
    }
}

impl WorkerFlags {
    /// The flag of one [`PRODUCTION_ORDER`] entry.
    #[must_use]
    pub fn enabled(&self, name: &str) -> bool {
        match name {
            "OutboxRelayWorker" => self.outbox,
            "AuditShipperWorker" => self.audit_shipper,
            "ExpirySweeper" => self.expiry_sweeper,
            "Poll" => self.poll,
            "InboundInbox" => self.inbound_inbox,
            "LedgerInvariant" => self.ledger_invariant,
            "LedgerCheckpoint" => self.ledger_checkpoint,
            "LedgerShardScaler" => self.ledger_shard_scaler,
            "JoinRequestExpiryWorker" => self.join_request_expiry,
            "RetentionWorker" => self.retention,
            "JournalPartitionWorker" => self.journal_partition,
            "ExpiryHousekeepingWorker" => self.expiry_housekeeping,
            "StatementScheduleWorker" => self.statement_schedule,
            "ConsistencyAuditWorker" => self.consistency_audit,
            "ObjectStorageMaintenance" => self.object_storage,
            "GatewayHealth" => self.gateway_health,
            "PlatformMonitor" => self.platform_monitor,
            _ => false,
        }
    }
}

/// The workers this process starts, in production order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkerPlan {
    pub enabled: Vec<&'static str>,
}

impl WorkerPlan {
    #[must_use]
    pub fn is_enabled(&self, name: &str) -> bool {
        self.enabled.contains(&name)
    }
}

/// The accepted names of one worker in `WORKER_DISABLED`: the Rust registration key and the TypeScript
/// class name.
#[must_use]
pub fn disable_aliases(name: &str) -> &'static [&'static str] {
    match name {
        "OutboxRelayWorker" => &["OutboxRelayWorker", "OutboxRelay"],
        "AuditShipperWorker" => &["AuditShipperWorker", "AuditShipper"],
        "ExpirySweeper" => &["ExpirySweeper", "ExpirySweeperWorker"],
        "Poll" => &["Poll", "PollWorker"],
        "InboundInbox" => &["InboundInbox", "InboundInboxWorker"],
        "LedgerInvariant" => &["LedgerInvariant", "LedgerInvariantWorker"],
        "LedgerCheckpoint" => &["LedgerCheckpoint", "LedgerCheckpointWorker"],
        "LedgerShardScaler" => &["LedgerShardScaler", "LedgerShardScalerWorker"],
        "JoinRequestExpiryWorker" => &["JoinRequestExpiryWorker", "JoinRequestExpiry"],
        "RetentionWorker" => &["RetentionWorker", "Retention"],
        "JournalPartitionWorker" => &["JournalPartitionWorker", "JournalPartition"],
        "ExpiryHousekeepingWorker" => &["ExpiryHousekeepingWorker", "ExpiryHousekeeping"],
        "StatementScheduleWorker" => &["StatementScheduleWorker", "StatementSchedule"],
        "ConsistencyAuditWorker" => &["ConsistencyAuditWorker", "ConsistencyAudit"],
        "ObjectStorageMaintenance" => {
            &["ObjectStorageMaintenance", "ObjectStorageMaintenanceWorker"]
        }
        "GatewayHealth" => &["GatewayHealth", "GatewayHealthWorker"],
        "PlatformMonitor" => &["PlatformMonitor", "PlatformMonitorWorker"],
        _ => &[],
    }
}

/// `WORKER_DISABLED` filtering, applied before registration so a disabled worker never ticks and never
/// appears in `/health.workers`.
#[must_use]
pub fn is_disabled(name: &str, disabled: &[String]) -> bool {
    let aliases = disable_aliases(name);
    disabled.iter().any(|entry| {
        let entry = entry.trim();
        aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(entry))
    })
}

/// Builds the plan of one process. `flags` selects the classes, `disabled` removes them.
#[must_use]
pub fn plan_workers(flags: &WorkerFlags, disabled: &[String]) -> WorkerPlan {
    let enabled = PRODUCTION_ORDER
        .into_iter()
        .filter(|name| flags.enabled(name) && !is_disabled(name, disabled))
        .collect();
    WorkerPlan { enabled }
}

// ------------------------------------------------------------------------------------------------
// Settings (`WORKER_*`)
// ------------------------------------------------------------------------------------------------

/// Everything the runtime reads from the environment. No worker reads `std::env` itself (`DEVIATIONS.md`
/// DEV-078): the binary is the only configuration boundary.
#[derive(Debug, Clone)]
pub struct WorkerSettings {
    pub flags: WorkerFlags,
    pub disabled: Vec<String>,
    pub startup_jitter_ms: u64,
    pub slow_tick_warning_ms: u64,
    pub runtime_threads: usize,
    pub outbox: OutboxRelayConfig,
    pub audit_shipper: AuditShipperSettings,
    pub compliance: ComplianceSettings,
    pub expiry_sweeper: ExpirySweeperConfig,
    pub poll: PollConfig,
    pub inbox: InboxConfig,
    pub ledger_invariant: LedgerInvariantConfig,
    pub ledger_checkpoint: CheckpointConfig,
    pub ledger_shard_scaler: LedgerShardScalerConfig,
    pub join_request_expiry: JoinRequestExpiryConfig,
    pub retention: RetentionConfig,
    pub journal_partition: JournalPartitionConfig,
    pub expiry_housekeeping: ExpiryHousekeepingConfig,
    pub statement_schedule: StatementScheduleConfig,
    pub consistency_audit: ConsistencyAuditConfig,
    pub object_storage: ObjectStorageWorkerConfig,
    pub gateway_health: GatewayHealthConfig,
    pub monitor: MonitorConfig,
    pub monitor_checks: MonitorCheckSettings,
}

/// The scalar platform-monitor check knobs (the adapter traits are built at start, not stored).
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorCheckSettings {
    pub worker_stale_multiplier: Option<f64>,
    pub worker_stale_ignore: Vec<String>,
    pub checkpoint_max_age_ms: Option<i64>,
    pub outbox_max_age_ms: Option<i64>,
    pub audit_outbox_max_age_ms: Option<i64>,
    pub background_job_max_age_ms: Option<i64>,
    pub journal_default_partition: bool,
}

/// `AuditShipperWorker` knobs (`STORAGE_AUDIT_OUTBOX_RETENTION_MS` and the class defaults).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditShipperSettings {
    pub interval_ms: u64,
    pub batch_size: i64,
    pub lease_ms: i64,
    pub retention_ms: i64,
    pub prune_batch_size: i64,
    pub prune_interval_ms: i64,
}

/// The compliance workers' environment (the ports themselves are built in [`start_inner`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComplianceSettings {
    pub kyb_scan_enabled: bool,
    pub kyb_scan_interval_ms: u64,
    pub kyb_scan_batch_size: i64,
    pub kyb_rescan_days: i64,
    pub kyb_max_attempts: i32,
    pub kyb_scanner_mode: Option<String>,
    pub kyb_clamd_address: Option<String>,
    pub kyb_clamd_timeout_ms: Option<u64>,
    pub regulatory_report_enabled: bool,
    pub regulatory_report_interval_ms: u64,
    pub regulatory_max_periods: usize,
    pub regulatory_max_batches: usize,
    pub regulatory_max_batch_lines: usize,
    pub audit_anchor_enabled: bool,
    pub audit_anchor_interval_ms: u64,
    pub audit_anchor_key_id: String,
    pub audit_anchor_segment_rows: i64,
    pub audit_anchor_max_segments_per_tick: u32,
}

fn env_flag(key: &str, default: bool) -> bool {
    std::env::var(key)
        .ok()
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(default)
}

fn config_error(key: &str, error: pg_config::ConfigError) -> WorkerRuntimeError {
    WorkerRuntimeError::Config(format!("{key}: {}", error.message))
}

fn flag(env: &Env, key: &str, default: bool) -> Result<bool, WorkerRuntimeError> {
    env.bool(key, default)
        .map_err(|error| config_error(key, error))
}

fn millis(env: &Env, key: &str, default: u64) -> Result<u64, WorkerRuntimeError> {
    env.u64(key, default)
        .map_err(|error| config_error(key, error))
}

fn count(env: &Env, key: &str, default: i64) -> Result<i64, WorkerRuntimeError> {
    env.i64(key, default)
        .map_err(|error| config_error(key, error))
}

fn number(env: &Env, key: &str, default: f64) -> Result<f64, WorkerRuntimeError> {
    match env.get_non_empty(key) {
        Some(raw) => raw
            .trim()
            .parse::<f64>()
            .map_err(|_| WorkerRuntimeError::Config(format!("{key}: must be a number"))),
        None => Ok(default),
    }
}

fn decimal(env: &Env, key: &str, default: i64) -> Result<Decimal, WorkerRuntimeError> {
    match env.get_non_empty(key) {
        Some(raw) => Decimal::from_str(raw.trim())
            .map_err(|_| WorkerRuntimeError::Config(format!("{key}: must be a decimal"))),
        None => Ok(Decimal::from(default)),
    }
}

impl WorkerSettings {
    pub fn from_env(env: &Env) -> Result<Self, WorkerRuntimeError> {
        // The switch names are the TS ones where they exist and Rust-only (documented in the module
        // header) otherwise. Retention stays opt-in: it removes regulatory evidence.
        let flags = WorkerFlags {
            outbox: flag(env, "WORKER_OUTBOX_ENABLED", true)?,
            audit_shipper: flag(env, "WORKER_AUDIT_SHIPPER_ENABLED", true)?,
            expiry_sweeper: flag(env, "WORKER_EXPIRY_SWEEPER_ENABLED", true)?,
            poll: flag(env, "WORKER_POLL_ENABLED", true)?,
            inbound_inbox: flag(env, "WORKER_INBOUND_INBOX_ENABLED", true)?,
            ledger_invariant: flag(env, "WORKER_LEDGER_INVARIANT_ENABLED", true)?,
            ledger_checkpoint: flag(env, "WORKER_LEDGER_CHECKPOINT_ENABLED", true)?,
            ledger_shard_scaler: flag(env, "WORKER_LEDGER_SHARD_SCALER_ENABLED", true)?,
            join_request_expiry: flag(env, "WORKER_JOIN_REQUEST_EXPIRY_ENABLED", true)?,
            retention: flag(env, "WORKER_RETENTION_ENABLED", false)?,
            journal_partition: flag(env, "WORKER_JOURNAL_PARTITION_ENABLED", true)?,
            expiry_housekeeping: flag(env, "WORKER_EXPIRY_HOUSEKEEPING_ENABLED", true)?,
            statement_schedule: flag(env, "WORKER_STATEMENT_SCHEDULE_ENABLED", true)?,
            consistency_audit: flag(env, "WORKER_CONSISTENCY_AUDIT_ENABLED", true)?,
            object_storage: flag(env, "WORKER_OBJECT_STORAGE_ENABLED", true)?,
            gateway_health: flag(env, "WORKER_ROUTE_HEALTH_ENABLED", true)?,
            platform_monitor: flag(env, "WORKER_PLATFORM_MONITOR_ENABLED", true)?,
        };

        let batch_size = count(env, "WORKER_BATCH_SIZE", 50)?.clamp(1, 1_000);
        let runtime_threads = usize::try_from(
            env.u64("WORKER_RUNTIME_THREADS", DEFAULT_RUNTIME_THREADS as u64)
                .map_err(|error| config_error("WORKER_RUNTIME_THREADS", error))?,
        )
        .unwrap_or(DEFAULT_RUNTIME_THREADS)
        .max(1);

        let outbox = OutboxRelayConfig {
            interval_ms: i64::try_from(millis(env, "STORAGE_OUTBOX_INTERVAL_MS", 250)?)
                .unwrap_or(250),
            ..OutboxRelayConfig::default()
        };
        let audit_shipper = AuditShipperSettings {
            interval_ms: millis(env, "WORKER_AUDIT_SHIPPER_INTERVAL_MS", 500)?,
            batch_size: count(env, "WORKER_AUDIT_SHIPPER_BATCH_SIZE", 100)?.clamp(1, 10_000),
            lease_ms: count(env, "WORKER_AUDIT_SHIPPER_LEASE_MS", 30_000)?.max(1_000),
            retention_ms: count(env, "STORAGE_AUDIT_OUTBOX_RETENTION_MS", 3_600_000)?.max(0),
            prune_batch_size: count(env, "WORKER_AUDIT_SHIPPER_PRUNE_BATCH_SIZE", 5_000)?
                .clamp(1, 100_000),
            prune_interval_ms: count(env, "WORKER_AUDIT_SHIPPER_PRUNE_INTERVAL_MS", 60_000)?.max(0),
        };
        let compliance = ComplianceSettings {
            kyb_scan_enabled: flag(env, "WORKER_KYB_SCAN_ENABLED", true)?,
            kyb_scan_interval_ms: millis(env, "WORKER_KYB_SCAN_INTERVAL_MS", 60_000)?,
            kyb_scan_batch_size: count(env, "WORKER_KYB_SCAN_BATCH_SIZE", 20)?.clamp(1, 1_000),
            kyb_rescan_days: count(env, "KYB_RESCAN_DAYS", 30)?.max(0),
            kyb_max_attempts: i32::try_from(count(env, "KYB_SCAN_MAX_ATTEMPTS", 8)?.max(1))
                .unwrap_or(8),
            kyb_scanner_mode: env.get_non_empty("KYB_SCANNER_MODE"),
            kyb_clamd_address: env.get_non_empty("KYB_CLAMD_ADDRESS"),
            kyb_clamd_timeout_ms: env
                .get_non_empty("KYB_CLAMD_TIMEOUT_MS")
                .and_then(|value| value.trim().parse::<u64>().ok()),
            regulatory_report_enabled: flag(env, "WORKER_REGULATORY_REPORT_ENABLED", true)?,
            regulatory_report_interval_ms: millis(
                env,
                "WORKER_REGULATORY_REPORT_INTERVAL_MS",
                3_600_000,
            )?,
            regulatory_max_periods: usize::try_from(
                count(env, "REGULATORY_REPORT_MAX_PERIODS", 2)?.clamp(1, 24),
            )
            .unwrap_or(2),
            regulatory_max_batches: usize::try_from(
                count(env, "REGULATORY_REPORT_MAX_BATCHES", 3)?.clamp(1, 24),
            )
            .unwrap_or(3),
            regulatory_max_batch_lines: usize::try_from(
                count(env, "REGULATORY_REPORT_MAX_BATCH_LINES", 5_000)?.clamp(1, 100_000),
            )
            .unwrap_or(5_000),
            audit_anchor_enabled: flag(env, "WORKER_AUDIT_ANCHOR_ENABLED", true)?,
            audit_anchor_interval_ms: millis(env, "WORKER_AUDIT_ANCHOR_INTERVAL_MS", 86_400_000)?,
            audit_anchor_key_id: env
                .get_non_empty("AUDIT_ANCHOR_KEY_ID")
                .unwrap_or_else(|| "audit-anchor-v1".to_owned()),
            audit_anchor_segment_rows: count(env, "AUDIT_ANCHOR_SEGMENT_ROWS", 5_000)?
                .clamp(1, 100_000),
            audit_anchor_max_segments_per_tick: u32::try_from(
                count(env, "AUDIT_ANCHOR_MAX_SEGMENTS_PER_TICK", 40)?.clamp(1, 1_000),
            )
            .unwrap_or(40),
        };
        let expiry_sweeper = ExpirySweeperConfig {
            interval_ms: millis(env, "WORKER_EXPIRY_SWEEPER_INTERVAL_MS", 5_000)?,
            batch_size,
        };
        let claim_lease_seconds = count(env, "WORKER_CLAIM_LEASE_SECONDS", 120)?;
        let poll = PollConfig {
            interval_ms: millis(env, "WORKER_POLL_INTERVAL_MS", 5_000)?,
            batch_size,
            claim_lease_seconds,
            ..PollConfig::default()
        };
        let inbox = InboxConfig {
            interval_ms: millis(env, "WORKER_INBOUND_INBOX_INTERVAL_MS", 2_000)?,
            batch_size,
            claim_lease_seconds,
            max_attempts: i32::try_from(count(env, "WORKER_MAX_ATTEMPTS", 3)?).unwrap_or(3),
            worker_id: env
                .get_non_empty("NODE_ID")
                .unwrap_or_else(|| format!("core-rs:{}", std::process::id())),
        };
        let ledger_invariant = LedgerInvariantConfig {
            interval_ms: millis(env, "WORKER_LEDGER_INVARIANT_INTERVAL_MS", 60_000)?,
            verify_shards: flag(env, "LEDGER_INVARIANT_VERIFY_SHARDS", true)?,
            shard_verify_batch: count(env, "LEDGER_INVARIANT_SHARD_BATCH", 32)?.max(1),
        };
        let auto_repair = AutoRepairPolicy {
            enabled: flag(env, "LEDGER_SHARD_AUTO_REPAIR_ENABLED", true)?,
            min_consecutive_failures: i32::try_from(count(
                env,
                "LEDGER_SHARD_AUTO_REPAIR_MIN_FAILURES",
                3,
            )?)
            .unwrap_or(3),
            max_abs_delta: decimal(env, "LEDGER_SHARD_AUTO_REPAIR_MAX_ABS_DRIFT", 100)?,
            ..AutoRepairPolicy::default()
        };
        let ledger_checkpoint = CheckpointConfig {
            interval_ms: millis(env, "WORKER_LEDGER_CHECKPOINT_INTERVAL_MS", 30_000)?,
            batch_size: count(env, "WORKER_LEDGER_CHECKPOINT_BATCH_SIZE", 50)?.clamp(1, 1_000),
            min_lines: count(env, "LEDGER_CHECKPOINT_MIN_LINES", 5_000)?.max(1),
            max_age_ms: i64::try_from(millis(env, "LEDGER_CHECKPOINT_MAX_AGE_MS", 900_000)?)
                .unwrap_or(900_000),
            auto_repair: Some(auto_repair),
            ..CheckpointConfig::default()
        };
        let ledger_shard_scaler = LedgerShardScalerConfig {
            interval_ms: millis(env, "WORKER_LEDGER_SHARD_SCALER_INTERVAL_MS", 30_000)?,
            dry_run: flag(env, "LEDGER_SHARD_SCALER_DRY_RUN", false)?,
            policy: ScalerPolicy {
                up_lines_per_sec: number(env, "LEDGER_SHARD_UP_LINES_PER_SEC", 150.0)?,
                max_width: u32::try_from(count(env, "LEDGER_SHARD_MAX_WIDTH", 64)?.clamp(1, 256))
                    .unwrap_or(64),
                cooldown_ms: count(env, "LEDGER_SHARD_COOLDOWN_MS", 600_000)?.max(1),
                ..ScalerPolicy::default()
            },
        };
        let join_request_expiry = JoinRequestExpiryConfig {
            interval_ms: millis(env, "WORKER_JOIN_REQUEST_EXPIRY_INTERVAL_MS", 5_000)?,
            batch_size,
            ..JoinRequestExpiryConfig::default()
        };
        let retention = RetentionConfig {
            interval_ms: millis(env, "WORKER_RETENTION_INTERVAL_MS", 3_600_000)?,
            batch_size: count(env, "WORKER_RETENTION_BATCH_SIZE", 500)?.clamp(1, 10_000),
            dry_run: flag(env, "RETENTION_DRY_RUN", false)?,
            ..RetentionConfig::default()
        };
        let journal_partition = JournalPartitionConfig {
            interval_ms: millis(env, "WORKER_JOURNAL_PARTITION_INTERVAL_MS", 21_600_000)?,
            ..JournalPartitionConfig::default()
        };
        let expiry_housekeeping = ExpiryHousekeepingConfig {
            interval_ms: millis(env, "WORKER_EXPIRY_HOUSEKEEPING_INTERVAL_MS", 900_000)?,
            batch_size: count(env, "WORKER_EXPIRY_HOUSEKEEPING_BATCH_SIZE", 200)?.clamp(1, 5_000),
            ..ExpiryHousekeepingConfig::default()
        };
        let statement_schedule = StatementScheduleConfig {
            interval_ms: millis(env, "WORKER_STATEMENT_SCHEDULE_INTERVAL_MS", 300_000)?,
            batch_size,
            ..StatementScheduleConfig::default()
        };
        let consistency_audit = ConsistencyAuditConfig {
            interval_ms: millis(env, "WORKER_CONSISTENCY_AUDIT_INTERVAL_MS", 3_600_000)?,
            batch_size,
            repair: flag(env, "CONSISTENCY_AUDIT_REPAIR", false)?,
            ..ConsistencyAuditConfig::default()
        };
        let object_storage = ObjectStorageWorkerConfig {
            interval_ms: millis(env, "WORKER_OBJECT_STORAGE_INTERVAL_MS", 60_000)?,
            batch_size: count(env, "WORKER_OBJECT_STORAGE_BATCH_SIZE", 25)?.clamp(1, 1_000),
            orphan_sweep_enabled: flag(env, "OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED", true)?,
            trash_retention_days: count(env, "OBJECT_STORAGE_TRASH_RETENTION_DAYS", 7)?
                .clamp(1, 365),
            gc_grace_hours: count(env, "OBJECT_STORAGE_GC_GRACE_HOURS", 24)?.clamp(1, 720),
            ..ObjectStorageWorkerConfig::default()
        };
        let gateway_health = GatewayHealthConfig {
            interval_ms: millis(env, "WORKER_ROUTE_HEALTH_INTERVAL_MS", 60_000)?,
            ..GatewayHealthConfig::default()
        };
        let monitor = MonitorConfig {
            interval_ms: millis(env, "WORKER_PLATFORM_MONITOR_INTERVAL_MS", 60_000)?,
            check_timeout_ms: millis(env, "PLATFORM_MONITOR_CHECK_TIMEOUT_MS", 15_000)?,
            check_failure_threshold: u32::try_from(count(
                env,
                "PLATFORM_MONITOR_CHECK_FAILURE_THRESHOLD",
                3,
            )?)
            .unwrap_or(3),
        };
        let audit_outbox_max_age_ms = match env.get_non_empty("AUDIT_DATABASE_URL") {
            Some(_) => Some(
                i64::try_from(millis(
                    env,
                    "PLATFORM_MONITOR_AUDIT_OUTBOX_MAX_AGE_MS",
                    300_000,
                )?)
                .unwrap_or(300_000),
            ),
            None => None,
        };
        let monitor_checks = MonitorCheckSettings {
            worker_stale_multiplier: Some(number(
                env,
                "PLATFORM_MONITOR_WORKER_STALE_MULTIPLIER",
                3.0,
            )?),
            worker_stale_ignore: env.csv("PLATFORM_MONITOR_WORKER_STALE_IGNORE"),
            checkpoint_max_age_ms: flags.ledger_checkpoint.then_some(
                i64::try_from(millis(env, "LEDGER_CHECKPOINT_MAX_AGE_MS", 900_000)?)
                    .unwrap_or(900_000),
            ),
            outbox_max_age_ms: Some(
                i64::try_from(millis(env, "PLATFORM_MONITOR_OUTBOX_MAX_AGE_MS", 300_000)?)
                    .unwrap_or(300_000),
            ),
            audit_outbox_max_age_ms,
            background_job_max_age_ms: Some(
                i64::try_from(millis(
                    env,
                    "WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS",
                    300_000,
                )?)
                .unwrap_or(300_000),
            ),
            journal_default_partition: true,
        };

        Ok(Self {
            flags,
            disabled: env.csv("WORKER_DISABLED"),
            startup_jitter_ms: millis(env, "WORKER_STARTUP_JITTER_MS", DEFAULT_STARTUP_JITTER_MS)?,
            slow_tick_warning_ms: millis(
                env,
                "WORKER_SLOW_TICK_WARNING_MS",
                DEFAULT_SLOW_TICK_WARNING_MS,
            )?,
            runtime_threads,
            outbox,
            audit_shipper,
            compliance,
            expiry_sweeper,
            poll,
            inbox,
            ledger_invariant,
            ledger_checkpoint,
            ledger_shard_scaler,
            join_request_expiry,
            retention,
            journal_partition,
            expiry_housekeeping,
            statement_schedule,
            consistency_audit,
            object_storage,
            gateway_health,
            monitor,
            monitor_checks,
        })
    }
}

// ------------------------------------------------------------------------------------------------
// Ports
// ------------------------------------------------------------------------------------------------

/// Adapters the binary must supply; [`WorkerPorts::from_env`] builds what it can from configuration.
#[derive(Default)]
pub struct WorkerPorts {
    /// The gateway inquiry engine (`engine.inquire`). Without it the sweeper closes attempts that have no
    /// inquiry and the poll worker retries its schedules with a documented reason.
    pub inquiry: Option<Arc<dyn InquiryPort>>,
    /// The callback inbound handler. Without it `InboundInboxWorker` is **not** registered (a worker that
    /// can only fail would escalate a case per gateway callback).
    pub inbound_handler: Option<Arc<dyn InboundEventHandler>>,
    pub object_blob_store: Option<Arc<dyn BlobStore>>,
    pub object_keyring: Option<Arc<KekKeyring>>,
    pub object_dek_rewrapper: Option<Arc<dyn DekRewrapper>>,
    /// Read-only route-health probes; defaults to the read-only [`RouteHealthProbeService`] without a
    /// credential-check port (`SKIPPED` / `PROBE_NOT_CONFIGURED`).
    pub route_health_probe: Option<Arc<dyn RouteHealthProbe>>,
}

impl std::fmt::Debug for WorkerPorts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorkerPorts")
            .field("inquiry", &self.inquiry.is_some())
            .field("inbound_handler", &self.inbound_handler.is_some())
            .field("object_blob_store", &self.object_blob_store.is_some())
            .field("object_keyring", &self.object_keyring.is_some())
            .field("object_dek_rewrapper", &self.object_dek_rewrapper.is_some())
            .field("route_health_probe", &self.route_health_probe.is_some())
            .finish()
    }
}

impl WorkerPorts {
    /// Builds the object-storage ports from `OBJECT_STORAGE_*`; every failure is a warning, never a boot
    /// error (the maintenance worker degrades to its DB-only operations).
    pub async fn from_env(env: &Env) -> Self {
        let blob: Option<Arc<dyn BlobStore>> = match env.get_non_empty("OBJECT_STORAGE_DAEMON_URL")
        {
            Some(url) => {
                let tls = RemoteTlsConfig {
                    ca_cert_path: env.get_non_empty("OBJECT_STORAGE_TLS_CA_PATH"),
                    client_cert_path: env.get_non_empty("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH"),
                    client_key_path: env.get_non_empty("OBJECT_STORAGE_TLS_CLIENT_KEY_PATH"),
                    timeout_ms: env
                        .u64("OBJECT_STORAGE_DAEMON_TIMEOUT_MS", 30_000)
                        .unwrap_or(30_000),
                };
                match RemoteMtlsBlobStore::new(url.trim(), tls) {
                    Ok(store) => Some(Arc::new(store)),
                    Err(error) => {
                        warn!(%error, "object storage: the daemon client could not be built");
                        None
                    }
                }
            }
            None => {
                match env.get_non_empty("OBJECT_STORAGE_ROOT_DIR") {
                    Some(root) => match FsBlobStore::new(root).await {
                        Ok(store) => Some(Arc::new(store)),
                        Err(error) => {
                            warn!(%error, "object storage: the local vault could not be opened");
                            None
                        }
                    },
                    None => {
                        warn!("object storage: no daemon URL or root directory; maintenance runs DB-only");
                        None
                    }
                }
            }
        };
        let keyring = env
            .get_non_empty("OBJECT_STORAGE_KEK_KEYRING")
            .and_then(|spec| {
                let active = env
                    .get_non_empty("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
                    .and_then(|value| value.parse::<u32>().ok());
                match KekKeyring::parse(&spec, active) {
                    Ok(keyring) => Some(Arc::new(keyring)),
                    Err(error) => {
                        // The spec is a secret: only the error is logged.
                        warn!(%error, "object storage: OBJECT_STORAGE_KEK_KEYRING is invalid");
                        None
                    }
                }
            });
        Self {
            object_blob_store: blob,
            object_keyring: keyring,
            ..Self::default()
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Leader adapter
// ------------------------------------------------------------------------------------------------

/// Routes the runtime's leader calls to the process-wide election (`AppState.leader`), so the worker
/// singleton keys and `/health.leader` describe the same connection.
struct SharedLeader(Arc<pg_db::PgLeaderElection>);

#[async_trait]
impl LeaderLock for SharedLeader {
    async fn try_acquire(&self, worker: &str) -> Result<bool, WorkerError> {
        self.0
            .try_acquire(worker)
            .await
            .map_err(|error| WorkerError::Leader(error.to_string()))
    }

    async fn verify(&self, worker: &str) -> Result<bool, WorkerError> {
        self.0
            .verify(worker)
            .await
            .map_err(|error| WorkerError::Leader(error.to_string()))
    }

    async fn release(&self, worker: &str) -> Result<(), WorkerError> {
        self.0
            .release(worker)
            .await
            .map_err(|error| WorkerError::Leader(error.to_string()))
    }
}

// ------------------------------------------------------------------------------------------------
// Deferred platform monitor
// ------------------------------------------------------------------------------------------------

/// The platform monitor reads the health registry of every sibling worker, which only exists once the
/// runtime is built. This adapter constructs it on the first tick with the runtime's own snapshot
/// (`WorkerContext.snapshot`), so one `WorkerRuntime` still owns every worker.
struct DeferredMonitorWorker {
    pool: PgPool,
    checks: Vec<Arc<dyn PlatformMonitorCheck>>,
    sink: Arc<dyn MonitorCaseSink>,
    config: MonitorConfig,
    inner: OnceCell<Arc<PlatformMonitorWorker>>,
}

#[async_trait]
impl Worker for DeferredMonitorWorker {
    fn name(&self) -> &'static str {
        "PlatformMonitor"
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(1))
    }

    fn singleton(&self) -> bool {
        true
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        let inner = self
            .inner
            .get_or_try_init(|| async {
                PlatformMonitorWorker::new(
                    self.pool.clone(),
                    self.checks.clone(),
                    self.sink.clone(),
                    ctx.snapshot.clone(),
                    self.config.clone(),
                )
                .map(Arc::new)
            })
            .await?;
        let summary = inner.tick_once().await?;
        if summary.processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(summary.processed as u64))
        }
    }
}

/// Redis reachability probe (`createStandardPlatformChecks` → `redis_unreachable`).
struct RedisPingProbe {
    url: String,
}

#[async_trait]
impl ServiceProbe for RedisPingProbe {
    async fn probe(&self) -> Result<bool, String> {
        let client = redis::Client::open(self.url.as_str()).map_err(|error| error.to_string())?;
        let mut connection = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|error| error.to_string())?;
        let pong: String = redis::cmd("PING")
            .query_async(&mut connection)
            .await
            .map_err(|error| error.to_string())?;
        Ok(pong.eq_ignore_ascii_case("PONG"))
    }
}

// ------------------------------------------------------------------------------------------------
// Public runtime API
// ------------------------------------------------------------------------------------------------

/// Owns the dedicated runtime, the worker tasks and the health bridge.
pub struct WorkerRuntimeHandle {
    inner: Option<WorkerRuntimeInner>,
    names: Vec<&'static str>,
}

struct WorkerRuntimeInner {
    workers: WorkerHandle,
    runtime: Runtime,
    bridge_stop: watch::Sender<bool>,
    bridge: tokio::task::JoinHandle<()>,
    snapshot: Snapshot,
}

impl std::fmt::Debug for WorkerRuntimeHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorkerRuntimeHandle")
            .field("workers", &self.names)
            .field("running", &self.inner.is_some())
            .finish()
    }
}

impl WorkerRuntimeHandle {
    fn disabled() -> Self {
        Self {
            inner: None,
            names: Vec::new(),
        }
    }

    /// The names of the workers this handle started (empty when disabled).
    #[must_use]
    pub fn names(&self) -> &[&'static str] {
        &self.names
    }

    /// True when the process is running workers.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.inner.is_some()
    }

    /// The live `pg_workers` snapshot (test/diagnostic view).
    #[must_use]
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.inner.as_ref().map(|inner| inner.snapshot.clone())
    }

    /// Stops every worker, waits for the current tick and drops the dedicated runtime.
    pub async fn stop(mut self) {
        let Some(inner) = self.inner.take() else {
            return;
        };
        let WorkerRuntimeInner {
            workers,
            runtime,
            bridge_stop,
            bridge,
            snapshot,
        } = inner;
        let _ = bridge_stop.send(true);
        let _ = bridge.await;
        workers.shutdown().await;
        // `shutdown_background` never blocks, so it is safe from the HTTP runtime's async context.
        runtime.shutdown_background();
        info!(
            workers = snapshot.len(),
            "worker runtime stopped and leader locks released"
        );
    }
}

/// Starts the background worker runtime for `state`.
///
/// Returns an empty handle (and logs it) when `WORKER_ENABLED=false`; every other refusal is an error so
/// `main` can exit non-zero instead of serving traffic no worker will ever drain.
pub async fn start(state: Arc<AppState>) -> Result<WorkerRuntimeHandle, WorkerRuntimeError> {
    let env = Env::load_default().unwrap_or_else(|_| Env::process());
    let ports = WorkerPorts::from_env(&env).await;
    start_inner(state, ports, &env).await
}

/// [`start`] with explicit ports (tests, a future callback handler, an inquiry engine).
pub async fn start_with_ports(
    state: Arc<AppState>,
    ports: WorkerPorts,
) -> Result<WorkerRuntimeHandle, WorkerRuntimeError> {
    let env = Env::load_default().unwrap_or_else(|_| Env::process());
    start_inner(state, ports, &env).await
}

async fn start_inner(
    state: Arc<AppState>,
    ports: WorkerPorts,
    env: &Env,
) -> Result<WorkerRuntimeHandle, WorkerRuntimeError> {
    let settings = WorkerSettings::from_env(env)?;
    if !state.config.workers_enabled {
        info!("worker runtime not started: WORKER_ENABLED=false");
        return Ok(WorkerRuntimeHandle::disabled());
    }
    // `assertBackgroundJobQueueDrainable` already ran in `main`; keep the invariant explicit here too
    // because a future caller could start the runtime without the boot gate.
    if !state.config.background_jobs_enabled && !state.config.background_jobs_drained_externally {
        return Err(WorkerRuntimeError::Refused(
            "WORKER_BACKGROUND_JOBS_ENABLED is disabled while another runtime does not drain the queue \
             (set WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true)"
                .to_owned(),
        ));
    }
    let plan = plan_workers(&settings.flags, &settings.disabled);
    if plan.enabled.is_empty() {
        warn!(
            disabled = settings.disabled.len(),
            "worker runtime: every worker is disabled; nothing to start"
        );
        return Ok(WorkerRuntimeHandle::disabled());
    }
    let audit_shipper_registered =
        plan.is_enabled("AuditShipperWorker") && state.pools.audit.is_some();
    // Mirror every worker/system audit row into `audit_outbox` exactly when the dedicated audit
    // database (and therefore the shipper) exists, like `lib/audit/writeAudit.ts`.
    pg_workers::set_system_audit_outbox_enabled(state.pools.audit.is_some());

    let pool = state.pools.main.clone();
    let plane = state.config.execution_plane.as_str().to_owned();
    // AUTO-26 credential re-verification and the route-health half-open probe share one service,
    // bound to the checkout egress adapter (the same auth recipe/Vault/policy a real payment uses).
    // The route probe calls it with `persist = false`.
    let credential_check = Arc::new(CredentialCheckService::new(
        pool.clone(),
        state.checkout.egress.clone(),
    ));
    // The universal rail engine: expiry/poll always ASK the gateway before they expire or fail an
    // attempt (`productionRuntime.ts:362-374`). Without it the sweeper closes attempts by time alone.
    // The reconciliation statement reader (shared pgos1 vault) is built once and reused by the job.
    let object_reader: Option<Arc<dyn pg_workers::lifecycle_workers::ObjectReader>> =
        match (&ports.object_blob_store, &ports.object_keyring) {
            (Some(store), Some(keyring)) => {
                let content = Arc::new(ObjectStorageKybContentSource::new(
                    pool.clone(),
                    store.clone(),
                    keyring.clone(),
                ));
                Some(Arc::new(VaultObjectReader::new(content)))
            }
            _ => None,
        };
    let production_ports = build_production_ports(
        state.checkout.clone(),
        pool.clone(),
        object_reader,
        state.pools.audit.is_some(),
    );
    let inquiry = production_ports.inquiry.clone();
    // AUTO-20: while REFUND_INQUIRY_DRY_RUN is true (the TS default) a definitive answer is only
    // audited and handed to an operator case. With it false the refund is booked/rejected as the
    // canonical disabled system principal.
    let refund_policy = crate::worker_ports::refunds::RefundInquiryPolicy::from_env(env)
        .map_err(WorkerRuntimeError::Config)?;
    let background_jobs = production_ports.background_jobs.clone().with_handler(
        "REFUND_INQUIRY",
        crate::worker_ports::refunds::refund_inquiry_handler(
            pool.clone(),
            Arc::new(crate::worker_ports::production::EngineRefundInquiry::new(
                state.checkout.clone(),
            )),
            state.pools.audit.is_some(),
            &refund_policy,
        ),
    );
    let screening = production_ports.screening.clone();
    let mut workers: Vec<Arc<dyn Worker>> = Vec::new();

    if plan.is_enabled("OutboxRelayWorker") {
        // The registry projects `attempt.transitioned` into the read model and fans the
        // merchant-facing topics out to `merchant_webhook_deliveries` in the relay transaction
        // (AUTO-34). `MerchantWebhookWorker` drains the deliveries.
        let mut outbox_registry = OutboxRegistry::new();
        for topic in [
            "attempt.transitioned",
            "link.expired",
            "dispute.opened",
            "dispute.closed",
            "cashout.paid",
            "cashout.failed",
        ] {
            outbox_registry = outbox_registry
                .with_fanout(topic, Arc::new(MerchantWebhookFanout::new()));
        }
        workers.push(Arc::new(OutboxRelayWorker::new(
            pool.clone(),
            Arc::new(outbox_registry),
            settings.outbox.clone(),
        )));
    }
    if plan.is_enabled("ExpirySweeper") {
        workers.push(Arc::new(ExpirySweeperWorker::new(
            pool.clone(),
            settings.expiry_sweeper.clone(),
            Some(inquiry.clone()),
        )));
    }
    if plan.is_enabled("Poll") {
        workers.push(Arc::new(PollWorker::new(
            pool.clone(),
            settings.poll.clone(),
            Some(inquiry.clone()),
        )));
    }
    if plan.is_enabled("InboundInbox") {
        workers.push(Arc::new(InboundInboxWorker::new(
            pool.clone(),
            settings.inbox.clone(),
            production_ports.inbound_handler.clone(),
        )));
    }
    if plan.is_enabled("LedgerInvariant") {
        workers.push(Arc::new(LedgerInvariantWorker::new(
            pool.clone(),
            settings.ledger_invariant.clone(),
        )));
    }
    if plan.is_enabled("LedgerCheckpoint") {
        workers.push(Arc::new(LedgerCheckpointWorker::new(
            pool.clone(),
            settings.ledger_checkpoint.clone(),
        )));
    }
    if plan.is_enabled("LedgerShardScaler") {
        workers.push(Arc::new(LedgerShardScalerWorker::new(
            pool.clone(),
            settings.ledger_shard_scaler.clone(),
        )));
    }
    if plan.is_enabled("JoinRequestExpiryWorker") {
        workers.push(Arc::new(JoinRequestExpiryWorker::new(
            pool.clone(),
            settings.join_request_expiry.clone(),
            None,
        )));
    }
    if plan.is_enabled("RetentionWorker") {
        workers.push(Arc::new(RetentionWorker::new(
            pool.clone(),
            settings.retention.clone(),
        )));
    }
    if plan.is_enabled("JournalPartitionWorker") {
        workers.push(Arc::new(JournalPartitionWorker::new(
            pool.clone(),
            settings.journal_partition.clone(),
        )));
    }
    if plan.is_enabled("ExpiryHousekeepingWorker") {
        workers.push(Arc::new(ExpiryHousekeepingWorker::new(
            pool.clone(),
            settings.expiry_housekeeping.clone(),
            None,
        )));
    }
    if plan.is_enabled("StatementScheduleWorker") {
        workers.push(Arc::new(StatementScheduleWorker::new(
            pool.clone(),
            settings.statement_schedule.clone(),
        )));
    }
    if plan.is_enabled("ConsistencyAuditWorker") {
        workers.push(Arc::new(ConsistencyAuditWorker::new(
            pool.clone(),
            settings.consistency_audit.clone(),
        )));
    }
    if plan.is_enabled("ObjectStorageMaintenance") {
        workers.push(Arc::new(ObjectStorageMaintenanceWorker::new(
            pool.clone(),
            ports.object_blob_store.clone(),
            ports.object_keyring.clone(),
            ports.object_dek_rewrapper.clone(),
            ObjectStorageWorkerConfig {
                execution_plane: plane.clone(),
                ..settings.object_storage.clone()
            },
        )));
    }
    if plan.is_enabled("GatewayHealth") {
        let probe: Arc<dyn RouteHealthProbe> =
            ports.route_health_probe.clone().unwrap_or_else(|| {
                Arc::new(RouteHealthProbeService::new(
                    pool.clone(),
                    Some(credential_check.clone() as Arc<dyn CredentialCheckPort>),
                    plane.clone(),
                ))
            });
        workers.push(Arc::new(GatewayHealthWorker::new(
            pool.clone(),
            GatewayHealthConfig {
                env: plane.clone(),
                ..settings.gateway_health.clone()
            },
            Some(probe),
        )));
    }
    if plan.is_enabled("PlatformMonitor") {
        // A worker that is switched off is not registered, so it cannot be reported stale.
        let mut worker_stale_ignore = settings.monitor_checks.worker_stale_ignore.clone();
        if !plan.is_enabled("InboundInbox") {
            // The class is enabled but the handler is missing: it is not registered, so not stale.
            worker_stale_ignore.push("InboundInbox".to_owned());
        }
        if !audit_shipper_registered {
            worker_stale_ignore.push("AuditShipperWorker".to_owned());
        }
        worker_stale_ignore.extend(
            PRODUCTION_ORDER
                .iter()
                .filter(|name| !plan.is_enabled(name))
                .map(|name| (*name).to_owned()),
        );
        // A configured dedicated audit database must have a shipper: a singleton that never
        // registered cannot be reported stale, so it is asserted explicitly.
        let mut expected_workers = Vec::new();
        if audit_shipper_registered {
            expected_workers.push("AuditShipperWorker".to_owned());
        }
        let mut checks = create_standard_platform_checks(StandardChecksConfig {
            worker_stale_multiplier: settings.monitor_checks.worker_stale_multiplier,
            worker_stale_ignore,
            checkpoint_max_age_ms: settings.monitor_checks.checkpoint_max_age_ms,
            outbox_max_age_ms: settings.monitor_checks.outbox_max_age_ms,
            audit_outbox_max_age_ms: settings.monitor_checks.audit_outbox_max_age_ms,
            background_job_max_age_ms: settings.monitor_checks.background_job_max_age_ms,
            kyb_scan_backlog_max_age_ms: None,
            journal_default_partition: Some(settings.monitor_checks.journal_default_partition),
            // The certificate, backup, communication and object-storage adapters are appended
            // below from `worker_ports::monitoring`; the standard builder stays empty here so a
            // check is never registered twice.
            certificate_files: Vec::new(),
            certificate_warn_within_ms: None,
            certificate_reader: None,
            redis_probe: state
                .config
                .redis_url
                .clone()
                .map(|url| Arc::new(RedisPingProbe { url }) as Arc<dyn ServiceProbe>),
            redis_timeout_ms: Some(2_000),
            // Money-path checks the TypeScript registers in `extraChecks`.
            unknown_attempt_case_sla_hours: env
                .u64("UNKNOWN_ATTEMPT_CASE_SLA_HOURS", 24)
                .ok()
                .and_then(|hours| i64::try_from(hours).ok()),
            unscheduled_refund: true,
            expected_workers,
            ..StandardChecksConfig::default()
        });
        // AUTO-03/AUTO-06/AUTO-27 adapters the worker crate cannot own: certificate PEM validity,
        // communication readiness, object-storage health, backup-daemon overview and KYB backlog.
        match crate::worker_ports::monitoring::additional_platform_checks(env, pool.clone()) {
            Ok(extra) => checks.extend(extra),
            Err(error) => {
                warn!(%error, "platform monitor: additional checks not registered");
            }
        }
        workers.push(Arc::new(DeferredMonitorWorker {
            pool: pool.clone(),
            checks,
            sink: Arc::new(PgMonitorCaseSink::new(
                pool.clone(),
                MonitorSinkConfig::default(),
            )),
            config: settings.monitor.clone(),
            inner: OnceCell::new(),
        }));
    }

    // P6 compliance and lifecycle families. Their optional adapters (KYB object reader, screening
    // provider, report cipher, audit signer, SMTP provider) are injected here; without an adapter a
    // worker stays idle or fails closed as documented, it never fakes a result. The two families
    // can be disabled independently.
    if env_flag("WORKER_COMPLIANCE_ENABLED", true) {
        let scanner = match create_kyb_scanner(
            settings.compliance.kyb_scanner_mode.as_deref(),
            settings.compliance.kyb_clamd_address.as_deref(),
            settings.compliance.kyb_clamd_timeout_ms,
        ) {
            Ok(scanner) => scanner,
            Err(error) => {
                warn!(%error, "KybScanWorker: the configured scanner could not be built");
                None
            }
        };
        let kyb_content: Option<Arc<dyn pg_workers::compliance_workers::KybContentSource>> =
            match (&ports.object_blob_store, &ports.object_keyring) {
                (Some(store), Some(keyring)) => Some(Arc::new(ObjectStorageKybContentSource::new(
                    pool.clone(),
                    store.clone(),
                    keyring.clone(),
                ))),
                _ => None,
            };
        let kyb_scan =
            if settings.compliance.kyb_scan_enabled && scanner.is_some() && kyb_content.is_some() {
                Some(KybScanConfig {
                    interval_ms: settings.compliance.kyb_scan_interval_ms,
                    batch_size: settings.compliance.kyb_scan_batch_size,
                    rescan_days: settings.compliance.kyb_rescan_days,
                    max_attempts: settings.compliance.kyb_max_attempts,
                    ..KybScanConfig::default()
                })
            } else {
                warn!(
                    enabled = settings.compliance.kyb_scan_enabled,
                    scanner = scanner.is_some(),
                    vault = kyb_content.is_some(),
                    "KybScanWorker not registered: a scanner and the object vault are required"
                );
                None
            };
        let audit_anchor = (settings.compliance.audit_anchor_enabled
            && state.pools.audit.is_some())
        .then(|| AuditChainAnchorConfig {
            interval_ms: settings.compliance.audit_anchor_interval_ms,
            key_id: settings.compliance.audit_anchor_key_id.clone(),
            segment_rows: settings.compliance.audit_anchor_segment_rows,
            max_segments_per_tick: settings.compliance.audit_anchor_max_segments_per_tick,
            full_chain_check: false,
            ..AuditChainAnchorConfig::default()
        });
        if audit_anchor.is_none() && settings.compliance.audit_anchor_enabled {
            warn!(
                "AuditChainAnchorWorker not registered: no dedicated audit database is configured"
            );
        }
        let regulatory_report =
            settings
                .compliance
                .regulatory_report_enabled
                .then(|| RegulatoryReportConfig {
                    interval_ms: settings.compliance.regulatory_report_interval_ms,
                    max_periods: settings.compliance.regulatory_max_periods,
                    max_batches: settings.compliance.regulatory_max_batches,
                    max_batch_lines: settings.compliance.regulatory_max_batch_lines,
                    ..RegulatoryReportConfig::default()
                });
        let config = ComplianceWorkersConfig {
            periodic_screening: Some(PeriodicScreeningConfig::default()),
            kyb_expiry: Some(KybExpiryConfig::default()),
            kyb_scan,
            regulatory_report,
            audit_chain_anchor: audit_anchor,
            commission_netting: Some(CommissionNettingConfig::default()),
        };
        let anchor_signer: Option<Arc<dyn AnchorSigner>> =
            Some(Arc::new(anchor::process_vault_signer()));
        let compliance_ports = CompliancePorts {
            pool: pool.clone(),
            audit_pool: state.pools.audit.clone(),
            notice_cipher: Some(Arc::new(VaultNoticeCipher::new())),
            kyb_content,
            kyb_scanner: scanner,
            screening: Some(screening.clone()),
            report_payload_cipher: Some(Arc::new(VaultReportPayloadCipher::new(
                pg_crypto::vault::EnvironmentKeyResolver::from_process_env(),
            ))),
            report_generation: Some(Arc::new(BaselineReportOutputGenerator::from_process_env(
                pool.clone(),
            ))),
            anchor_signer,
            cursor_store: None,
        };
        workers.extend(create_compliance_workers(config, compliance_ports));
    }
    if env_flag("WORKER_LIFECYCLE_ENABLED", true) {
        let sms = Arc::new(
            crate::worker_transports::HttpSmsSender::new().map_err(WorkerRuntimeError::Config)?,
        );
        let transport = RuntimeNotificationTransport::new(pool.clone())
            .with_email(Arc::new(SmtpEmailSender))
            .with_sms(sms);
        let ports = LifecyclePorts {
            notification_transport: Arc::new(transport),
            merchant_webhook_sender: Arc::new(
                crate::worker_transports::HttpPinnedWebhookSender::new(),
            ),
            notice_cipher: Some(Arc::new(VaultNoticeCipher::new())),
            address_vault: Some(Arc::new(ProcessVault::from_process_env())),
            credential_verifier: Some(credential_check.clone() as Arc<dyn CredentialVerifier>),
            emergency_reverters: std::collections::BTreeMap::new(),
            background_jobs: background_jobs.clone(),
        };
        let audit_shipper = if audit_shipper_registered {
            state
                .pools
                .audit
                .clone()
                .map(|audit_pool| AuditShipperConfig {
                    interval_ms: settings.audit_shipper.interval_ms,
                    batch_size: settings.audit_shipper.batch_size,
                    lease_ms: settings.audit_shipper.lease_ms,
                    retention_ms: settings.audit_shipper.retention_ms,
                    prune_batch_size: settings.audit_shipper.prune_batch_size,
                    prune_interval_ms: settings.audit_shipper.prune_interval_ms,
                    ..AuditShipperConfig::new(pool.clone(), audit_pool)
                })
        } else {
            None
        };
        let config = LifecycleWorkersConfig {
            audit_shipper,
            outbox_notification: Some(OutboxNotificationConfig::new(pool.clone())),
            background_jobs: Some(BackgroundJobConfig::new(pool.clone())),
            expiry_notice: Some(ExpiryNoticeConfig::new(pool.clone())),
            deadline: Some(DeadlineConfig::new(pool.clone())),
            merchant_webhook: Some(MerchantWebhookConfig::new(pool.clone())),
        };
        workers.extend(create_lifecycle_workers(config, ports));
    }

    // Apply `WORKER_DISABLED` to the families appended above too (the plan covers the original 16).
    workers.retain(|worker| !is_disabled(worker.name(), &settings.disabled));

    let leader: Arc<dyn LeaderLock> = match &state.leader {
        Some(election) => Arc::new(SharedLeader(election.clone())),
        None => {
            warn!(
                "worker runtime: no leader election attached; singleton workers run with a local lock"
            );
            Arc::new(LocalLeaderLock)
        }
    };
    let names: Vec<&'static str> = workers.iter().map(|worker| worker.name()).collect();
    let config = WorkerRuntimeConfig {
        jitter_ms: settings.startup_jitter_ms,
        slow_tick_warning: Duration::from_millis(settings.slow_tick_warning_ms.max(1)),
        // Filtered before registration, so the runtime never sees a disabled worker; the list is kept
        // empty on purpose (a disabled worker must not appear in `/health.workers`).
        disabled: Vec::new(),
    };
    let runtime = Builder::new_multi_thread()
        .worker_threads(settings.runtime_threads)
        .thread_name("pg-workers")
        .enable_all()
        .build()
        .map_err(|error| WorkerRuntimeError::Runtime(error.to_string()))?;
    let worker_runtime = WorkerRuntime::new(workers, leader, config);
    let snapshot = worker_runtime.snapshot();
    let (bridge_stop, bridge_rx) = watch::channel(false);
    let (workers, bridge) = {
        // Bind the spawned tasks (and the bridge) to the dedicated runtime.
        let _guard = runtime.enter();
        let workers = worker_runtime.spawn();
        let bridge = runtime.spawn(bridge_health(state.clone(), snapshot.clone(), bridge_rx));
        (workers, bridge)
    };
    info!(
        workers = names.len(),
        threads = settings.runtime_threads,
        jitter_ms = settings.startup_jitter_ms,
        "worker runtime started"
    );
    Ok(WorkerRuntimeHandle {
        inner: Some(WorkerRuntimeInner {
            workers,
            runtime,
            bridge_stop,
            bridge,
            snapshot,
        }),
        names,
    })
}

/// Stops the runtime (see [`WorkerRuntimeHandle::stop`]).
pub async fn stop(handle: WorkerRuntimeHandle) {
    handle.stop().await;
}

/// Copies the `pg_workers` snapshot into the `/health` registry once per second.
async fn bridge_health(state: Arc<AppState>, snapshot: Snapshot, mut stop: watch::Receiver<bool>) {
    let mut interval = tokio::time::interval(HEALTH_BRIDGE_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = interval.tick() => copy_snapshot(&state, &snapshot),
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    copy_snapshot(&state, &snapshot);
                    return;
                }
            }
        }
    }
}

fn copy_snapshot(state: &AppState, snapshot: &Snapshot) {
    for worker in snapshot.all() {
        state.workers.register(WorkerView {
            name: worker.name,
            running: worker.running,
            leader: worker.leader,
            ticks: worker.ticks,
            failures: worker.failures,
            last_tick_at: worker.last_run_at,
            last_success_at: worker.last_success_at,
            last_error: worker.last_error,
            last_duration_ms: worker.last_duration_ms,
        });
    }
}

/// The worker configuration the binary built (diagnostic view; no secrets).
#[must_use]
pub fn describe(settings: &WorkerSettings, plan: &WorkerPlan, ports: &WorkerPorts) -> String {
    format!(
        "workers={} disabled={} threads={} ports={{inquiry:{}, inbound:{}, vault:{}, keyring:{}, probe:{}}}",
        plan.enabled.join(","),
        settings.disabled.len(),
        settings.runtime_threads,
        ports.inquiry.is_some(),
        ports.inbound_handler.is_some(),
        ports.object_blob_store.is_some(),
        ports.object_keyring.is_some(),
        ports.route_health_probe.is_some(),
    )
}

/// Keeps the platform-worker config type reachable for embedders that build it directly.
#[must_use]
pub fn platform_config_from(
    settings: &WorkerSettings,
    ports: &WorkerPorts,
) -> PlatformWorkersConfig {
    PlatformWorkersConfig {
        ledger_invariant: settings.ledger_invariant.clone(),
        ledger_shard_scaler: settings.ledger_shard_scaler.clone(),
        object_storage: settings.object_storage.clone(),
        gateway_health: settings.gateway_health.clone(),
        object_blob_store: ports.object_blob_store.clone(),
        object_keyring: ports.object_keyring.clone(),
        object_dek_rewrapper: ports.object_dek_rewrapper.clone(),
        route_health_probe: ports.route_health_probe.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_production_order_is_the_ts_registration_order() {
        let order: Vec<&str> = PRODUCTION_ORDER.to_vec();
        let position = |name: &str| order.iter().position(|entry| *entry == name);
        assert!(position("OutboxRelayWorker") < position("AuditShipperWorker"));
        assert!(position("AuditShipperWorker") < position("ExpirySweeper"));
        assert!(position("ExpirySweeper") < position("Poll"));
        assert!(position("LedgerInvariant") < position("LedgerCheckpoint"));
        assert!(position("LedgerCheckpoint") < position("LedgerShardScaler"));
        assert!(position("LedgerShardScaler") < position("JoinRequestExpiryWorker"));
        assert!(position("RetentionWorker") < position("JournalPartitionWorker"));
        assert!(position("ExpiryHousekeepingWorker") < position("StatementScheduleWorker"));
        assert!(position("StatementScheduleWorker") < position("ConsistencyAuditWorker"));
        assert!(position("ObjectStorageMaintenance") < position("GatewayHealth"));
        assert!(position("GatewayHealth") < position("PlatformMonitor"));
        assert_eq!(order.last().copied(), Some("PlatformMonitor"));
        assert_eq!(order.len(), 17);
    }

    #[test]
    fn the_default_flags_start_everything_except_retention() {
        let flags = WorkerFlags::default();
        for name in PRODUCTION_ORDER {
            if name == "RetentionWorker" {
                assert!(!flags.enabled(name), "retention is opt-in");
            } else {
                assert!(flags.enabled(name), "{name} is on by default");
            }
        }
        assert!(!flags.enabled("SomethingElse"));
    }

    #[test]
    fn the_plan_keeps_production_order_and_applies_the_disabled_list() {
        let flags = WorkerFlags::default();
        let plan = plan_workers(&flags, &[]);
        assert_eq!(plan.enabled.len(), 16);
        assert_eq!(plan.enabled.first().copied(), Some("OutboxRelayWorker"));
        assert_eq!(plan.enabled.last().copied(), Some("PlatformMonitor"));

        let plan = plan_workers(
            &flags,
            &["LedgerInvariantWorker".to_owned(), "poll".to_owned()],
        );
        assert!(!plan.is_enabled("LedgerInvariant"));
        assert!(!plan.is_enabled("Poll"));
        assert!(plan.is_enabled("LedgerCheckpoint"));
        assert_eq!(plan.enabled.len(), 14);
        // Order survives filtering.
        assert_eq!(plan.enabled.first().copied(), Some("OutboxRelayWorker"));
    }

    #[test]
    fn the_disabled_list_accepts_both_names_and_is_case_insensitive() {
        assert!(is_disabled(
            "LedgerInvariant",
            &["LedgerInvariant".to_owned()]
        ));
        assert!(is_disabled(
            "LedgerInvariant",
            &[" ledgerinvariantworker ".to_owned()]
        ));
        assert!(is_disabled(
            "PlatformMonitor",
            &["PlatformMonitorWorker".to_owned()]
        ));
        assert!(!is_disabled("PlatformMonitor", &["PollWorker".to_owned()]));
        assert!(!is_disabled("UnknownWorker", &["PollWorker".to_owned()]));
        // Every production name disables itself by both aliases.
        for name in PRODUCTION_ORDER {
            for alias in disable_aliases(name) {
                assert!(
                    is_disabled(name, &[(*alias).to_owned()]),
                    "{name} must be disabled by {alias}"
                );
            }
            assert_eq!(disable_aliases(name).first().copied(), Some(name));
        }
    }

    #[test]
    fn a_plan_can_be_empty() {
        let flags = WorkerFlags {
            outbox: false,
            audit_shipper: false,
            expiry_sweeper: false,
            poll: false,
            inbound_inbox: false,
            ledger_invariant: false,
            ledger_checkpoint: false,
            ledger_shard_scaler: false,
            join_request_expiry: false,
            retention: false,
            journal_partition: false,
            expiry_housekeeping: false,
            statement_schedule: false,
            consistency_audit: false,
            object_storage: false,
            gateway_health: false,
            platform_monitor: false,
        };
        assert!(plan_workers(&flags, &[]).enabled.is_empty());
    }

    #[test]
    fn the_settings_defaults_match_the_typescript_env() {
        let settings = WorkerSettings::from_env(&Env::default()).expect("defaults");
        assert_eq!(settings.runtime_threads, DEFAULT_RUNTIME_THREADS);
        assert_eq!(settings.startup_jitter_ms, DEFAULT_STARTUP_JITTER_MS);
        assert_eq!(settings.slow_tick_warning_ms, DEFAULT_SLOW_TICK_WARNING_MS);
        assert!(settings.disabled.is_empty());
        assert!(settings.flags.ledger_checkpoint);
        assert!(settings.flags.object_storage);
        assert!(settings.flags.gateway_health);
        assert!(settings.flags.audit_shipper);
        assert!(!settings.flags.retention);
        assert_eq!(settings.audit_shipper.interval_ms, 500);
        assert_eq!(settings.audit_shipper.batch_size, 100);
        assert_eq!(settings.audit_shipper.lease_ms, 30_000);
        assert_eq!(settings.audit_shipper.retention_ms, 3_600_000);
        assert_eq!(settings.compliance.kyb_scan_interval_ms, 60_000);
        assert_eq!(settings.compliance.kyb_scan_batch_size, 20);
        assert_eq!(settings.compliance.kyb_rescan_days, 30);
        assert_eq!(settings.compliance.regulatory_report_interval_ms, 3_600_000);
        assert_eq!(settings.compliance.regulatory_max_periods, 2);
        assert_eq!(settings.compliance.audit_anchor_key_id, "audit-anchor-v1");
        assert_eq!(settings.compliance.audit_anchor_segment_rows, 5_000);
        assert_eq!(settings.ledger_invariant.interval_ms, 60_000);
        assert!(settings.ledger_invariant.verify_shards);
        assert_eq!(settings.ledger_invariant.shard_verify_batch, 32);
        assert_eq!(settings.ledger_checkpoint.interval_ms, 30_000);
        assert_eq!(settings.ledger_checkpoint.batch_size, 50);
        assert_eq!(settings.ledger_checkpoint.min_lines, 5_000);
        assert!(settings
            .ledger_checkpoint
            .auto_repair
            .as_ref()
            .is_some_and(|policy| policy.enabled));
        assert_eq!(settings.ledger_shard_scaler.policy.up_lines_per_sec, 150.0);
        assert_eq!(settings.ledger_shard_scaler.policy.max_width, 64);
        assert_eq!(settings.ledger_shard_scaler.policy.cooldown_ms, 600_000);
        assert!(!settings.ledger_shard_scaler.dry_run);
        assert_eq!(settings.object_storage.interval_ms, 60_000);
        assert_eq!(settings.object_storage.batch_size, 25);
        assert!(settings.object_storage.orphan_sweep_enabled);
        assert_eq!(settings.object_storage.trash_retention_days, 7);
        assert_eq!(settings.object_storage.gc_grace_hours, 24);
        assert_eq!(settings.gateway_health.interval_ms, 60_000);
        assert_eq!(settings.monitor.interval_ms, 60_000);
        assert_eq!(settings.monitor.check_failure_threshold, 3);
        assert_eq!(settings.outbox.interval_ms, 250);
    }

    #[test]
    fn the_environment_overrides_the_worker_knobs() {
        let env = Env::default()
            .with_value("WORKER_DISABLED", "PollWorker, LedgerShardScaler")
            .with_value("WORKER_LEDGER_SHARD_SCALER_ENABLED", "false")
            .with_value("LEDGER_SHARD_SCALER_DRY_RUN", "true")
            .with_value("LEDGER_SHARD_UP_LINES_PER_SEC", "200.5")
            .with_value("LEDGER_SHARD_MAX_WIDTH", "900")
            .with_value("WORKER_OBJECT_STORAGE_BATCH_SIZE", "5000")
            .with_value("OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED", "false")
            .with_value("WORKER_RETENTION_ENABLED", "true")
            .with_value("RETENTION_DRY_RUN", "true")
            .with_value("WORKER_RUNTIME_THREADS", "4")
            .with_value("LEDGER_SHARD_AUTO_REPAIR_MAX_ABS_DRIFT", "250.5");
        let settings = WorkerSettings::from_env(&env).expect("overrides");
        assert_eq!(
            settings.disabled,
            vec!["PollWorker".to_owned(), "LedgerShardScaler".to_owned()]
        );
        assert!(!settings.flags.ledger_shard_scaler);
        assert!(settings.ledger_shard_scaler.dry_run);
        assert_eq!(settings.ledger_shard_scaler.policy.up_lines_per_sec, 200.5);
        assert_eq!(
            settings.ledger_shard_scaler.policy.max_width, 256,
            "clamped to the schema maximum"
        );
        assert_eq!(settings.object_storage.batch_size, 1_000, "hard cap");
        assert!(!settings.object_storage.orphan_sweep_enabled);
        assert!(settings.flags.retention);
        assert!(settings.retention.dry_run);
        assert_eq!(settings.runtime_threads, 4);
        assert_eq!(
            settings
                .ledger_checkpoint
                .auto_repair
                .as_ref()
                .map(|policy| policy.max_abs_delta),
            Some(Decimal::from_str("250.5").expect("decimal"))
        );
        // The disabled list removes the two names from the plan.
        let plan = plan_workers(&settings.flags, &settings.disabled);
        assert!(!plan.is_enabled("Poll"));
        assert!(!plan.is_enabled("LedgerShardScaler"));
    }

    #[test]
    fn malformed_numbers_are_refused_not_silently_defaulted() {
        let env = Env::default().with_value("LEDGER_SHARD_UP_LINES_PER_SEC", "fast");
        let error = WorkerSettings::from_env(&env).expect_err("must be refused");
        let text = error.to_string();
        assert!(text.contains("LEDGER_SHARD_UP_LINES_PER_SEC"), "{text}");
    }

    #[test]
    fn the_describe_line_names_the_ports_without_secrets() {
        let settings = WorkerSettings::from_env(&Env::default()).expect("defaults");
        let plan = plan_workers(&settings.flags, &settings.disabled);
        let text = describe(&settings, &plan, &WorkerPorts::default());
        assert!(text.contains("workers=OutboxRelayWorker"));
        assert!(text.contains("vault:false"));
        assert!(text.contains("keyring:false"));
        assert!(!text.contains("postgresql://"));
    }

    #[test]
    fn the_platform_config_carries_every_port() {
        let settings = WorkerSettings::from_env(&Env::default()).expect("defaults");
        let ports = WorkerPorts::default();
        let config = platform_config_from(&settings, &ports);
        assert_eq!(config.ledger_invariant, settings.ledger_invariant);
        assert!(config.object_blob_store.is_none());
        assert!(config.route_health_probe.is_none());
        assert!(config.object_dek_rewrapper.is_none());
    }
}
