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
//!   here (see the historical compatibility note).
//! - A one-second bridge copies the `pg_workers` snapshot into `AppState.workers`. No secret is logged:
//!   configuration is logged by key name only and connector URLs are never printed.
//!
//! ## Ports the binary supplies
//!
//! [`WorkerPorts`] carries the adapters a caller may override: the gateway inquiry engine, the
//! callback handler, the object vault and the route-health probe. The production engine and
//! stored-callback adapters are used when no override is supplied. [`start_inner`] builds the KYB
//! content reader, the reporting cipher/generator and the audit anchor signer. Without a port the
//! affected worker is either skipped with one warning (KYB scan, regulatory report, audit anchor and
//! audit shipper) or runs in its documented degraded mode (the sweeper and the poll worker retry
//! their schedules with "inquiry runtime is not configured" only when no inquiry engine exists, and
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
use pg_objstore::{BlobStore, KekKeyring};
use rust_decimal::Decimal;
use sqlx::PgPool;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{watch, OnceCell};
use tracing::{info, warn};

use pg_workers::checkpoint::{AutoRepairPolicy, CheckpointConfig, LedgerCheckpointWorker};
use pg_workers::compliance_workers::{
    create_compliance_workers, create_kyb_scanner, AmlMonitoringConfig, AnchorSigner,
    AuditChainAnchorConfig, BlobStoreWormPublisher, CommissionNettingConfig, CompliancePorts,
    ComplianceWorkersConfig, KybExpiryConfig, KybScanConfig, PeriodicScreeningConfig,
    RegulatoryReportConfig, UnavailableWormPublisher, VaultReportPayloadCipher,
    WormAnchorPublisher,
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
use pg_workers::platform_workers::{
    CredentialCheckPort, DekRewrapper, GatewayHealthConfig, GatewayHealthWorker,
    LedgerInvariantConfig, LedgerInvariantWorker, LedgerShardScalerConfig, LedgerShardScalerWorker,
    ObjectStorageMaintenanceWorker, ObjectStorageWorkerConfig, PlatformWorkersConfig,
    RouteHealthProbe, RouteHealthProbeService, ScalerPolicy,
};
use pg_workers::policy_registry::PolicyRegistry;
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
use pg_workers::webhook_fanout::MerchantWebhookFanout;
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

/// F6: the lifecycle family owns the durable background-job drainer. Refuse to start with the
/// queue enabled and no drainer unless another runtime was explicitly handed the queue.
pub fn validate_lifecycle_queue_drain(
    lifecycle_family_enabled: bool,
    background_jobs_enabled: bool,
    background_jobs_drained_externally: bool,
) -> Result<(), String> {
    if !lifecycle_family_enabled && background_jobs_enabled && !background_jobs_drained_externally {
        return Err(
            "WORKER_LIFECYCLE_ENABLED is disabled while WORKER_BACKGROUND_JOBS_ENABLED is enabled; the BackgroundJobWorker cannot drain statement uploads or dispute intake. Enable the lifecycle family, set WORKER_BACKGROUND_JOBS_ENABLED=false, or set WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true when another runtime drains the queue."
                .to_owned(),
        );
    }
    Ok(())
}

/// F6: the audit-outbox mirror must be enabled only when the dedicated audit database AND the
/// `AuditShipperWorker` (lifecycle family) are actually registered to drain it.
#[must_use]
pub fn audit_shipper_should_register(
    lifecycle_family_enabled: bool,
    audit_shipper_worker_enabled: bool,
    audit_pool_present: bool,
) -> bool {
    lifecycle_family_enabled && audit_shipper_worker_enabled && audit_pool_present
}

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

/// Every worker name the TypeScript `productionRuntime` can register (17 base + 7 compliance +
/// 5 lifecycle = 29 unique), with the short aliases `WORKER_DISABLED` also accepts.
///
/// The list is the TS class name of each worker; a `WORKER_DISABLED` entry is matched
/// case-insensitively against either spelling. Before this table only the 17 base workers could be
/// disabled, so `WORKER_DISABLED=MerchantWebhookWorker` silently left the worker running.
pub const WORKER_DISABLE_ALIASES: [(&str, &[&str]); 29] = [
    ("OutboxRelayWorker", &["OutboxRelayWorker", "OutboxRelay"]),
    (
        "AuditShipperWorker",
        &["AuditShipperWorker", "AuditShipper"],
    ),
    ("ExpirySweeper", &["ExpirySweeper", "ExpirySweeperWorker"]),
    ("Poll", &["Poll", "PollWorker"]),
    ("InboundInbox", &["InboundInbox", "InboundInboxWorker"]),
    (
        "LedgerInvariant",
        &["LedgerInvariant", "LedgerInvariantWorker"],
    ),
    (
        "LedgerCheckpoint",
        &["LedgerCheckpoint", "LedgerCheckpointWorker"],
    ),
    (
        "LedgerShardScaler",
        &["LedgerShardScaler", "LedgerShardScalerWorker"],
    ),
    (
        "JoinRequestExpiryWorker",
        &["JoinRequestExpiryWorker", "JoinRequestExpiry"],
    ),
    ("RetentionWorker", &["RetentionWorker", "Retention"]),
    (
        "JournalPartitionWorker",
        &["JournalPartitionWorker", "JournalPartition"],
    ),
    (
        "ExpiryHousekeepingWorker",
        &["ExpiryHousekeepingWorker", "ExpiryHousekeeping"],
    ),
    (
        "StatementScheduleWorker",
        &["StatementScheduleWorker", "StatementSchedule"],
    ),
    (
        "ConsistencyAuditWorker",
        &["ConsistencyAuditWorker", "ConsistencyAudit"],
    ),
    (
        "ObjectStorageMaintenance",
        &["ObjectStorageMaintenance", "ObjectStorageMaintenanceWorker"],
    ),
    ("GatewayHealth", &["GatewayHealth", "GatewayHealthWorker"]),
    (
        "PlatformMonitor",
        &["PlatformMonitor", "PlatformMonitorWorker"],
    ),
    (
        "PeriodicScreeningWorker",
        &["PeriodicScreeningWorker", "PeriodicScreening"],
    ),
    ("KybExpiryWorker", &["KybExpiryWorker", "KybExpiry"]),
    ("KybScanWorker", &["KybScanWorker", "KybScan"]),
    (
        "RegulatoryReportWorker",
        &["RegulatoryReportWorker", "RegulatoryReport"],
    ),
    (
        "AuditChainAnchorWorker",
        &["AuditChainAnchorWorker", "AuditChainAnchor"],
    ),
    (
        "CommissionNettingWorker",
        &["CommissionNettingWorker", "CommissionNetting"],
    ),
    (
        "AmlMonitoringWorker",
        &["AmlMonitoringWorker", "AmlMonitoring"],
    ),
    (
        "OutboxNotificationWorker",
        &["OutboxNotificationWorker", "OutboxNotification"],
    ),
    (
        "BackgroundJobWorker",
        &["BackgroundJobWorker", "BackgroundJobs"],
    ),
    (
        "ExpiryNoticeWorker",
        &["ExpiryNoticeWorker", "ExpiryNotice"],
    ),
    ("DeadlineWorker", &["DeadlineWorker", "Deadline"]),
    (
        "MerchantWebhookWorker",
        &["MerchantWebhookWorker", "MerchantWebhook"],
    ),
];

/// The accepted names of one worker in `WORKER_DISABLED`: the Rust registration key and the
/// TypeScript class name.
#[must_use]
pub fn disable_aliases(name: &str) -> &'static [&'static str] {
    WORKER_DISABLE_ALIASES
        .iter()
        .find(|(worker, _)| *worker == name)
        .map_or(&[], |(_, aliases)| *aliases)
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

/// Everything the runtime reads from the environment. No worker reads `std::env` itself (a
/// historical compatibility boundary): the binary is the only configuration boundary.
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
    pub lifecycle: LifecycleSettings,
    /// `WORKER_LIFECYCLE_ENABLED` (parsed from [`Env`], never `std::env` directly).
    pub lifecycle_family_enabled: bool,
    /// `WORKER_COMPLIANCE_ENABLED` (parsed from [`Env`]).
    pub compliance_family_enabled: bool,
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
    /// `AUDIT_ANCHOR_WORM_ENABLED`: publish every new anchor to object storage as a WORM object.
    pub audit_anchor_worm_enabled: bool,
    /// `AUDIT_ANCHOR_WORM_RETENTION_DAYS` (default 2555 = seven years).
    pub audit_anchor_worm_retention_days: u32,
    /// The daily AML transaction-monitoring sweep (`WORKER_AML_MONITORING_*`).
    pub aml_monitoring_enabled: bool,
    pub aml_monitoring_interval_ms: u64,
    pub aml_lookback_hours: i64,
    pub aml_batch_size: i64,
    pub aml_structuring_floor_ratio: Decimal,
    pub aml_sla_hours: i64,
    pub kyb_expiry_interval_ms: u64,
    pub kyb_expiry_batch_size: i64,
    pub commission_netting_enabled: bool,
    pub commission_netting_interval_ms: u64,
    pub commission_netting_dry_run: bool,
    pub commission_netting_cron: String,
    pub commission_receivable_aging_days: i64,
}

/// The lifecycle family's environment (`productionRuntime.ts:521-697`).
///
/// Before this struct the five lifecycle workers were built with their class defaults and only
/// `WORKER_LIFECYCLE_ENABLED`/`WORKER_DISABLED` controlled them, so every documented `WORKER_*`
/// knob (intervals, batches, deadline leads, webhook limits) was ignored.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq)]
pub struct LifecycleSettings {
    pub background_jobs_enabled: bool,
    pub background_jobs_interval_ms: i64,
    pub background_jobs_batch_size: i64,
    pub background_jobs_lease_seconds: i64,
    pub deadline_enabled: bool,
    pub deadline_interval_ms: i64,
    pub deadline_batch_size: i64,
    pub deadline_case_reminder_lead_minutes: i64,
    pub deadline_join_reminder_lead_hours: i64,
    pub deadline_catchup_hours: i64,
    pub deadline_case_sla_hours: i64,
    pub dispute_reminder_hours: Vec<i64>,
    pub dispute_ruling_sla_days: i64,
    pub cashout_sla_business_hours: f64,
    pub cashout_reminder_ratio: f64,
    pub emergency_grace_hours: i64,
    pub emergency_escalate_every_hours: i64,
    pub emergency_reminder_hours: Vec<i64>,
    pub report_reminder_business_days: i64,
    pub expiry_notice_enabled: bool,
    pub expiry_notice_interval_ms: i64,
    pub token_notice_days: Vec<i64>,
    pub credential_notice_days: Vec<i64>,
    pub credential_case_days: i64,
    pub credential_reverify_after_hours: i64,
    pub credential_reverify_batch_size: i64,
    pub credential_reverify_dry_run: bool,
    pub merchant_webhook_enabled: bool,
    pub merchant_webhook_interval_ms: i64,
    pub merchant_webhook_batch_size: i64,
    pub merchant_webhook_timeout_ms: u64,
    pub merchant_webhook_concurrency: usize,
    pub merchant_webhook_allow_insecure: bool,
    pub merchant_webhook_disable_after_days: i64,
    pub outbox_max_attempts: i32,
    pub outbox_retention_ms: i64,
    pub outbox_notification_interval_ms: i64,
    pub outbox_notification_batch_size: i64,
}

impl LifecycleSettings {
    fn from_env(env: &Env) -> Result<Self, WorkerRuntimeError> {
        // The TS schema constrains the ratio to `(0, 1)`; a value outside it would remind after the
        // SLA had already passed (>= 1) or at once (<= 0), so it is refused instead of clamped.
        let cashout_reminder_ratio = number(env, "CASHOUT_SLA_REMINDER_RATIO", 0.75)?;
        if !(cashout_reminder_ratio > 0.0 && cashout_reminder_ratio < 1.0) {
            return Err(WorkerRuntimeError::Config(
                "CASHOUT_SLA_REMINDER_RATIO: must be greater than 0 and less than 1".to_owned(),
            ));
        }
        Ok(Self {
            background_jobs_enabled: flag(env, "WORKER_BACKGROUND_JOBS_ENABLED", true)?,
            background_jobs_interval_ms: count(env, "WORKER_BACKGROUND_JOBS_INTERVAL_MS", 2_000)?,
            background_jobs_batch_size: count(env, "WORKER_BACKGROUND_JOBS_BATCH_SIZE", 10)?
                .clamp(1, 1_000),
            background_jobs_lease_seconds: count(env, "WORKER_BACKGROUND_JOBS_LEASE_SECONDS", 300)?
                .max(1),
            deadline_enabled: flag(env, "WORKER_DEADLINE_ENABLED", true)?,
            deadline_interval_ms: count(env, "WORKER_DEADLINE_INTERVAL_MS", 300_000)?,
            deadline_batch_size: count(env, "WORKER_DEADLINE_BATCH_SIZE", 100)?.clamp(1, 2_000),
            deadline_case_reminder_lead_minutes: count(
                env,
                "DEADLINE_CASE_REMINDER_LEAD_MINUTES",
                60,
            )?,
            deadline_join_reminder_lead_hours: count(env, "DEADLINE_JOIN_REMINDER_LEAD_HOURS", 24)?,
            deadline_catchup_hours: count(env, "DEADLINE_CATCHUP_HOURS", 72)?,
            deadline_case_sla_hours: count(env, "DEADLINE_CASE_SLA_HOURS", 24)?,
            dispute_reminder_hours: number_list(env, "DISPUTE_REMINDER_HOURS", &[72, 24]),
            dispute_ruling_sla_days: count(env, "DISPUTE_RULING_SLA_DAYS", 30)?,
            cashout_sla_business_hours: number(env, "CASHOUT_SLA_BUSINESS_HOURS", 24.0)?,
            cashout_reminder_ratio,
            emergency_grace_hours: count(env, "EMERGENCY_RATIFICATION_GRACE_HOURS", 48)?,
            emergency_escalate_every_hours: count(env, "EMERGENCY_ESCALATE_EVERY_HOURS", 4)?,
            emergency_reminder_hours: number_list(env, "EMERGENCY_REMINDER_HOURS", &[4, 1]),
            report_reminder_business_days: count(
                env,
                "REGULATORY_REPORT_REMINDER_BUSINESS_DAYS",
                3,
            )?,
            expiry_notice_enabled: flag(env, "WORKER_EXPIRY_NOTICE_ENABLED", true)?,
            expiry_notice_interval_ms: count(env, "WORKER_EXPIRY_NOTICE_INTERVAL_MS", 3_600_000)?,
            token_notice_days: number_list(env, "TOKEN_EXPIRY_NOTICE_DAYS", &[30, 7, 1]),
            credential_notice_days: number_list(env, "CREDENTIAL_EXPIRY_NOTICE_DAYS", &[30, 7, 1]),
            credential_case_days: count(env, "CREDENTIAL_EXPIRY_CASE_DAYS", 7)?,
            credential_reverify_after_hours: count(env, "CREDENTIAL_REVERIFY_AFTER_HOURS", 24)?,
            credential_reverify_batch_size: count(env, "CREDENTIAL_REVERIFY_BATCH_SIZE", 5)?
                .clamp(1, 100),
            credential_reverify_dry_run: flag(env, "CREDENTIAL_REVERIFY_DRY_RUN", true)?,
            merchant_webhook_enabled: flag(env, "WORKER_MERCHANT_WEBHOOK_ENABLED", true)?,
            merchant_webhook_interval_ms: count(env, "WORKER_MERCHANT_WEBHOOK_INTERVAL_MS", 2_000)?,
            merchant_webhook_batch_size: count(env, "WORKER_MERCHANT_WEBHOOK_BATCH_SIZE", 50)?
                .clamp(1, 1_000),
            merchant_webhook_timeout_ms: millis(env, "MERCHANT_WEBHOOK_TIMEOUT_MS", 10_000)?,
            outbox_notification_interval_ms: count(
                env,
                "WORKER_OUTBOX_NOTIFICATION_INTERVAL_MS",
                5_000,
            )?,
            outbox_notification_batch_size: count(
                env,
                "WORKER_OUTBOX_NOTIFICATION_BATCH_SIZE",
                50,
            )?
            .clamp(1, 1_000),
            merchant_webhook_concurrency: usize::try_from(
                count(env, "MERCHANT_WEBHOOK_CONCURRENCY", 8)?.clamp(1, 64),
            )
            .unwrap_or(8),
            merchant_webhook_allow_insecure: flag(env, "MERCHANT_WEBHOOK_ALLOW_INSECURE", false)?,
            merchant_webhook_disable_after_days: count(
                env,
                "MERCHANT_WEBHOOK_DISABLE_AFTER_DAYS",
                5,
            )?
            .max(1),
            outbox_max_attempts: i32::try_from(count(env, "OUTBOX_MAX_ATTEMPTS", 10)?.max(1))
                .unwrap_or(10),
            outbox_retention_ms: count(env, "STORAGE_OUTBOX_RETENTION_MS", 3_600_000)?.max(0),
        })
    }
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

/// `parseHourList` (`productionRuntime.ts:322-325`): a comma list of positive integers, or the
/// default when nothing parses.
fn number_list(env: &Env, key: &str, default: &[i64]) -> Vec<i64> {
    let raw = env.get(key).unwrap_or_default();
    pg_workers::lifecycle_workers::parse_number_list(&raw, default)
}

impl WorkerSettings {
    pub fn from_env(env: &Env) -> Result<Self, WorkerRuntimeError> {
        // The switch names are the TS ones where they exist and Rust-only (documented in the module
        // header) otherwise. Retention stays opt-in: it removes regulatory evidence.
        let lifecycle_family_enabled = flag(env, "WORKER_LIFECYCLE_ENABLED", true)?;
        let compliance_family_enabled = flag(env, "WORKER_COMPLIANCE_ENABLED", true)?;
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

        let mut outbox = OutboxRelayConfig {
            interval_ms: i64::try_from(millis(env, "STORAGE_OUTBOX_INTERVAL_MS", 250)?)
                .unwrap_or(250),
            max_attempts: i32::try_from(count(env, "OUTBOX_MAX_ATTEMPTS", 10)?.max(1))
                .unwrap_or(10),
            ..OutboxRelayConfig::default()
        };
        let lifecycle = LifecycleSettings::from_env(env)?;
        if let Some(retention) = outbox.retention.as_mut() {
            retention.retention_ms = lifecycle.outbox_retention_ms;
        }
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
            audit_anchor_worm_enabled: flag(env, "AUDIT_ANCHOR_WORM_ENABLED", false)?,
            audit_anchor_worm_retention_days: u32::try_from(
                count(env, "AUDIT_ANCHOR_WORM_RETENTION_DAYS", 2_555)?.clamp(1, 3_650),
            )
            .unwrap_or(2_555),
            aml_monitoring_enabled: flag(env, "WORKER_AML_MONITORING_ENABLED", true)?,
            aml_monitoring_interval_ms: millis(
                env,
                "WORKER_AML_MONITORING_INTERVAL_MS",
                86_400_000,
            )?,
            aml_lookback_hours: count(env, "AML_MONITORING_LOOKBACK_HOURS", 24)?.clamp(1, 720),
            aml_batch_size: count(env, "AML_MONITORING_BATCH_SIZE", 200)?.clamp(1, 5_000),
            aml_structuring_floor_ratio: decimal(env, "AML_MONITORING_STRUCTURING_FLOOR_PCT", 80)?
                .checked_div(Decimal::from(100))
                .unwrap_or_else(|| Decimal::new(8, 1))
                .max(Decimal::ZERO)
                .min(Decimal::ONE),
            aml_sla_hours: count(env, "AML_MONITORING_SLA_HOURS", 24)?.clamp(1, 720),
            kyb_expiry_interval_ms: millis(env, "WORKER_KYB_EXPIRY_INTERVAL_MS", 21_600_000)?,
            kyb_expiry_batch_size: count(env, "WORKER_KYB_EXPIRY_BATCH_SIZE", 200)?
                .clamp(1, 10_000),
            commission_netting_enabled: flag(env, "WORKER_COMMISSION_NETTING_ENABLED", true)?,
            commission_netting_interval_ms: millis(
                env,
                "WORKER_COMMISSION_NETTING_INTERVAL_MS",
                60_000,
            )?,
            commission_netting_dry_run: flag(env, "COMMISSION_NETTING_DRY_RUN", true)?,
            commission_netting_cron: env
                .get_non_empty("COMMISSION_NETTING_CRON")
                .unwrap_or_else(|| "30 0 * * *".to_owned()),
            commission_receivable_aging_days: count(env, "COMMISSION_RECEIVABLE_AGING_DAYS", 30)?
                .max(1),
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
            reconcile_every_ticks: u64::try_from(count(
                env,
                "WORKER_POLL_RECONCILE_EVERY_TICKS",
                12,
            )?)
            .unwrap_or(12),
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
            ..InboxConfig::default()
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
            batch_size: count(env, "WORKER_LEDGER_CHECKPOINT_BATCH_SIZE", 500)?.clamp(1, 5_000),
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
            lifecycle,
            lifecycle_family_enabled,
            compliance_family_enabled,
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
    /// Overrides the gateway inquiry engine (`engine.inquire`). When `None` the production engine
    /// adapter is used, so the sweeper and the poll worker always ask the gateway first.
    pub inquiry: Option<Arc<dyn InquiryPort>>,
    /// Overrides the callback inbound handler. When `None` the production stored-callback handler
    /// is used, so the webhook inbox always drains.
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
        // One selection for every path (`routes::object_store::plan`): a production or
        // multi-node core without a daemon URL must not write to its own disk. The maintenance
        // worker degrades to DB-only on a refusal instead of failing boot.
        let settings = crate::routes::object_store::BlobStoreSettings {
            daemon_url: env.get_non_empty("OBJECT_STORAGE_DAEMON_URL"),
            ca_cert_path: env.get_non_empty("OBJECT_STORAGE_TLS_CA_PATH"),
            client_cert_path: env.get_non_empty("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH"),
            client_key_path: env.get_non_empty("OBJECT_STORAGE_TLS_CLIENT_KEY_PATH"),
            timeout_ms: env
                .u64("OBJECT_STORAGE_DAEMON_TIMEOUT_MS", 30_000)
                .unwrap_or(30_000),
            root_dir: env.get_non_empty("OBJECT_STORAGE_ROOT_DIR"),
            node_env: env.get_non_empty("NODE_ENV"),
            core_node_count: env
                .u64("CLUSTER_CORE_NODE_COUNT", 1)
                .or_else(|_| env.u64("CORE_NODE_COUNT", 1))
                .unwrap_or(1)
                .max(1),
            allow_insecure_http: env
                .get("OBJECT_STORAGE_ALLOW_INSECURE_HTTP")
                .is_some_and(|raw| {
                    matches!(
                        raw.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes" | "on"
                    )
                }),
        };
        let blob: Option<Arc<dyn BlobStore>> = match crate::routes::object_store::open_with(
            &settings,
        )
        .await
        {
            Ok(store) => Some(store.into_arc()),
            Err(error) => {
                warn!(%error, "object storage: the store is unavailable; maintenance runs DB-only");
                None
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
        let rewrapper: Option<Arc<dyn pg_workers::platform_workers::DekRewrapper>> =
            keyring.as_ref().map(|kr| {
                Arc::new(pg_workers::platform_workers::Pgos1DekRewrapper::new(
                    Arc::clone(kr),
                )) as Arc<dyn pg_workers::platform_workers::DekRewrapper>
            });
        Self {
            object_blob_store: blob,
            object_keyring: keyring,
            object_dek_rewrapper: rewrapper,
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

    fn leader_key(&self) -> &'static str {
        "PlatformMonitorWorker"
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
    tls: Option<pg_redis::RedisTlsConfig>,
}

#[async_trait]
impl ServiceProbe for RedisPingProbe {
    async fn probe(&self) -> Result<bool, String> {
        let client = pg_redis::build_redis_client(&self.url, self.tls.as_ref())
            .map_err(|e| e.to_string())?;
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
// WORM publisher
// ------------------------------------------------------------------------------------------------

/// Builds the `E-SEC-08` WORM anchor publisher from the flag, the retention and the shared vault.
///
/// WORM is opt-in (`AUDIT_ANCHOR_WORM_ENABLED`, default off). When it is on and the object store is
/// available every new anchor is also written as a WORM object; when it is on and the store is NOT
/// available the [`UnavailableWormPublisher`] makes the anchor tick fail loudly instead of silently
/// skipping the external anchor the operator asked for.
fn build_worm_publisher(
    enabled: bool,
    retention_days: u32,
    store: Option<&Arc<dyn BlobStore>>,
) -> Option<Arc<dyn WormAnchorPublisher>> {
    if !enabled {
        return None;
    }
    let retention_days = retention_days.max(1);
    match store {
        Some(store) => {
            info!(
                retention_days,
                "audit anchor WORM publication enabled (object storage)"
            );
            Some(Arc::new(BlobStoreWormPublisher::new(
                store.clone(),
                retention_days,
            )))
        }
        None => {
            warn!(
                retention_days,
                "AUDIT_ANCHOR_WORM_ENABLED is on but object storage is unavailable; anchor publication will fail"
            );
            Some(Arc::new(UnavailableWormPublisher::new(
                "object storage is not configured",
                retention_days,
            )))
        }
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

/// Per-tick evaluator of a feature flag through the same evaluator the admin UI uses.
struct FeatureFlagV2DrainPolicy {
    key: &'static str,
    plane: String,
}

#[async_trait]
impl pg_workers::inbox::V2DrainPolicy for FeatureFlagV2DrainPolicy {
    async fn v2_enabled(&self, pool: &PgPool) -> bool {
        match crate::routes::admin_evolution::feature_flag_enabled(
            pool,
            self.key,
            &self.plane,
            None,
        )
        .await
        {
            Ok(enabled) => enabled,
            Err(error) => {
                warn!(%error, key = self.key, "feature flag could not be evaluated; queue stays off");
                false
            }
        }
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
    let lifecycle_family_enabled = settings.lifecycle_family_enabled;
    validate_lifecycle_queue_drain(
        lifecycle_family_enabled,
        state.config.background_jobs_enabled,
        state.config.background_jobs_drained_externally,
    )
    .map_err(WorkerRuntimeError::Refused)?;
    // Mirror every worker/system audit row into `audit_outbox` only when the dedicated audit
    // database AND the registered shipper exist (the lifecycle family can be disabled).
    let audit_shipper_registered = audit_shipper_should_register(
        lifecycle_family_enabled,
        plan.is_enabled("AuditShipperWorker"),
        state.pools.audit.is_some(),
    );
    pg_workers::set_system_audit_outbox_enabled(audit_shipper_registered);
    if state.pools.audit.is_some() && !audit_shipper_registered {
        warn!(
            lifecycle_family_enabled,
            audit_shipper_worker_enabled = plan.is_enabled("AuditShipperWorker"),
            "dedicated audit database configured but AuditShipperWorker is not registered; audit_outbox mirror stays disabled"
        );
    }

    // Prefer dedicated worker login pool (`pgw_worker_login`) when configured, falling back to main.
    let pool = state
        .pools
        .worker
        .as_ref()
        .unwrap_or(&state.pools.main)
        .clone();
    let plane = state.config.execution_plane.as_str().to_owned();
    // `async_inbound_v2` (`rules_json`, `F2.3`): evaluated per tick by the inbox worker through
    // this gate so a flag change takes effect without a restart (and the ingress route checks the
    // same flag per request).
    let v2_drain_policy: Arc<dyn pg_workers::inbox::V2DrainPolicy> =
        Arc::new(FeatureFlagV2DrainPolicy {
            key: "async_inbound_v2",
            plane: plane.clone(),
        });
    let async_inbound_v2 = v2_drain_policy.v2_enabled(&pool).await;
    if !async_inbound_v2 {
        info!("inbound_events_v2 drain is off: the async_inbound_v2 feature flag is disabled");
    }
    // `F2.3`: the runtime policy tables (`retry_policies`, `sla_policies`, `jurisdictions`,
    // `business_calendar`) are loaded once at start and shared by the workers that own those knobs.
    // A load failure keeps the seeded defaults: a policy table must never stop a worker.
    let policy = Arc::new(match PolicyRegistry::load(&pool).await {
        Ok(registry) => {
            info!(
                source = ?registry.source(),
                retry = registry.retry_names().len(),
                sla = registry.sla_rows().len(),
                "runtime policies loaded"
            );
            registry
        }
        Err(error) => {
            warn!(%error, "runtime policies could not be loaded; using the seeded defaults");
            PolicyRegistry::fallback()
        }
    });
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
    let inbound_handler: Arc<dyn InboundEventHandler> = ports
        .inbound_handler
        .clone()
        .unwrap_or_else(|| production_ports.inbound_handler.clone());
    let inquiry = ports
        .inquiry
        .clone()
        .unwrap_or_else(|| production_ports.inquiry.clone());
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

    // A lifecycle worker can be switched off by its own documented key as well as by
    // `WORKER_DISABLED`; a disabled worker is not registered and not reported stale.
    let merchant_webhook_enabled = lifecycle_family_enabled
        && settings.lifecycle.merchant_webhook_enabled
        && !is_disabled("MerchantWebhookWorker", &settings.disabled);
    if plan.is_enabled("OutboxRelayWorker") {
        // The registry projects `merchant_events` and fans merchant-facing topics out to
        // `merchant_webhook_deliveries` when `MerchantWebhookWorker` is active (AUTO-34).
        // `rm_ledger_daily_balances` is NOT projected here: every posting path updates it inline in
        // its own transaction (`pg_ledger::projection`), so an outbox consumer would double-count.
        let mut outbox_registry = OutboxRegistry::new();
        let fanout =
            Arc::new(MerchantWebhookFanout::new().with_deliveries(merchant_webhook_enabled));
        for topic in [
            "attempt.transitioned",
            "payment.authorized",
            "payment.captured",
            "payment.refunded",
            "payment.reversed",
            "link.expired",
            "link.created",
            "link.cancelled",
            "dispute.opened",
            "dispute.closed",
            "cashout.requested",
            "cashout.paid",
            "cashout.failed",
        ] {
            outbox_registry = outbox_registry.with_fanout(topic, fanout.clone());
        }
        workers.push(Arc::new(
            OutboxRelayWorker::new(
                pool.clone(),
                Arc::new(outbox_registry),
                settings.outbox.clone(),
            )
            .with_policy(Some(policy.as_ref())),
        ));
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
            settings
                .inbox
                .clone()
                .with_policy(Some(policy.clone()))
                .with_v2_enabled(async_inbound_v2)
                .with_v2_drain_policy(v2_drain_policy.clone()),
            inbound_handler,
        )));
    }
    if plan.is_enabled("LedgerInvariant") {
        workers.push(Arc::new(LedgerInvariantWorker::new(
            pool.clone(),
            settings.ledger_invariant.clone(),
        )));
    }
    // Automated incremental financial integrity monitor (read/detect/alert only; never mutates
    // balances or posts corrections).
    workers.push(Arc::new(
        pg_workers::platform_workers::FinancialIntegrityWorker::new(
            pool.clone(),
            pg_workers::platform_workers::FinancialIntegrityConfig {
                execution_plane: state.config.execution_plane.as_str().to_owned(),
                ..pg_workers::platform_workers::FinancialIntegrityConfig::default()
            },
        ),
    ));
    // Durable Sandbox refund recovery: finalizes provider-confirmed local failures, safely
    // replays ambiguous operations only when the provider contract declares idempotency support,
    // and parks non-idempotent unknowns for operator reconciliation.
    workers.push(Arc::new(
        crate::worker_ports::sandbox_refund_recovery::SandboxRefundRecoveryWorker::new(
            state.clone(),
        ),
    ));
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
        // Merchant notices are queued IN_APP + EMAIL: without the Vault cipher only the in-app row
        // would be created and the merchant would never see the e-mail the TypeScript sends.
        workers.push(Arc::new(JoinRequestExpiryWorker::new(
            pool.clone(),
            settings.join_request_expiry.clone(),
            Some(Arc::new(VaultNoticeCipher::new())),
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
            Some(Arc::new(VaultNoticeCipher::new())),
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
            redis_probe: state.config.redis_url.clone().map(|url| {
                Arc::new(RedisPingProbe {
                    url,
                    tls: state.config.redis_tls.clone(),
                }) as Arc<dyn ServiceProbe>
            }),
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
        // Configuration errors in the monitoring adapters must fail startup instead of silently
        // running without certificate, backup, communication or object-storage checks.
        let extra = crate::worker_ports::monitoring::additional_platform_checks(env, pool.clone())
            .map_err(|error| {
                WorkerRuntimeError::Config(format!(
                    "platform monitor: additional checks could not be registered: {error}"
                ))
            })?;
        checks.extend(extra);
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
    if settings.compliance_family_enabled {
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
            periodic_screening: Some(PeriodicScreeningConfig {
                interval_ms: millis(env, "WORKER_PERIODIC_SCREENING_INTERVAL_MS", 60_000)?,
                ..PeriodicScreeningConfig::default()
            }),
            kyb_expiry: Some(KybExpiryConfig {
                interval_ms: settings.compliance.kyb_expiry_interval_ms.max(1),
                batch_size: settings.compliance.kyb_expiry_batch_size,
            }),
            kyb_scan,
            regulatory_report,
            audit_chain_anchor: audit_anchor,
            commission_netting: settings.compliance.commission_netting_enabled.then(|| {
                CommissionNettingConfig {
                    interval_ms: settings.compliance.commission_netting_interval_ms.max(1),
                    dry_run: settings.compliance.commission_netting_dry_run,
                    daily_cron: settings.compliance.commission_netting_cron.clone(),
                    aging_days: settings.compliance.commission_receivable_aging_days,
                    ..CommissionNettingConfig::default()
                }
            }),
            // `AUTO-24` companion: the daily AML transaction-monitoring sweep (`F3`).
            aml_monitoring: (settings.compliance.aml_monitoring_enabled
                && !is_disabled("AmlMonitoringWorker", &settings.disabled))
            .then_some(AmlMonitoringConfig {
                interval_ms: settings.compliance.aml_monitoring_interval_ms,
                lookback_hours: settings.compliance.aml_lookback_hours,
                batch_size: settings.compliance.aml_batch_size,
                structuring_floor_ratio: settings.compliance.aml_structuring_floor_ratio,
                sla_hours: settings.compliance.aml_sla_hours,
            }),
        };
        let anchor_signer: Option<Arc<dyn AnchorSigner>> =
            Some(Arc::new(anchor::process_vault_signer()));
        let worm_publisher = build_worm_publisher(
            settings.compliance.audit_anchor_worm_enabled,
            settings.compliance.audit_anchor_worm_retention_days,
            ports.object_blob_store.as_ref(),
        );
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
            worm_publisher,
            policy_registry: Some(policy.clone()),
            cursor_store: None,
        };
        workers.extend(create_compliance_workers(config, compliance_ports));
    }
    if lifecycle_family_enabled {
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
            outbox_notification: Some({
                let mut config = OutboxNotificationConfig::new(pool.clone());
                config.claim_lease_seconds = settings.poll.claim_lease_seconds.max(1);
                config.interval_ms = settings.lifecycle.outbox_notification_interval_ms.max(1);
                config.batch_size = settings.lifecycle.outbox_notification_batch_size.max(1);
                config
            }),
            // `WORKER_BACKGROUND_JOBS_ENABLED=false` with `..._DRAINED_EXTERNALLY=true` hands the
            // queue to another process; starting the drainer anyway would make the hand-off a no-op.
            background_jobs: (settings.lifecycle.background_jobs_enabled
                && state.config.background_jobs_enabled)
                .then(|| {
                    let mut config = BackgroundJobConfig::new(pool.clone());
                    config.interval_ms = settings.lifecycle.background_jobs_interval_ms.max(1);
                    config.batch_size = settings.lifecycle.background_jobs_batch_size;
                    config.lease_seconds = settings.lifecycle.background_jobs_lease_seconds;
                    config
                }),
            expiry_notice: (settings.lifecycle.expiry_notice_enabled
                && !is_disabled("ExpiryNoticeWorker", &settings.disabled))
            .then(|| {
                let mut config = ExpiryNoticeConfig::new(pool.clone());
                config.interval_ms = settings.lifecycle.expiry_notice_interval_ms.max(1);
                config.token_notice_days = settings.lifecycle.token_notice_days.clone();
                config.credential_notice_days = settings.lifecycle.credential_notice_days.clone();
                config.credential_case_days = settings.lifecycle.credential_case_days;
                config.catchup_hours = settings.lifecycle.deadline_catchup_hours;
                config.case_sla_hours = settings.lifecycle.deadline_case_sla_hours;
                config.reverify_after_hours = settings.lifecycle.credential_reverify_after_hours;
                config.reverify_batch_size = settings.lifecycle.credential_reverify_batch_size;
                config.reverify_dry_run = settings.lifecycle.credential_reverify_dry_run;
                config
            }),
            deadline: (settings.lifecycle.deadline_enabled
                && !is_disabled("DeadlineWorker", &settings.disabled))
            .then(|| {
                let mut config = DeadlineConfig::new(pool.clone());
                config.interval_ms = settings.lifecycle.deadline_interval_ms.max(1);
                config.batch_size = settings.lifecycle.deadline_batch_size;
                config.catchup_hours = settings.lifecycle.deadline_catchup_hours;
                config.case_reminder_lead_minutes =
                    settings.lifecycle.deadline_case_reminder_lead_minutes;
                config.join_reminder_lead_hours =
                    settings.lifecycle.deadline_join_reminder_lead_hours;
                config.case_sla_hours = settings.lifecycle.deadline_case_sla_hours;
                config.dispute_reminder_hours = settings.lifecycle.dispute_reminder_hours.clone();
                config.dispute_ruling_sla_days = settings.lifecycle.dispute_ruling_sla_days;
                config.cashout_sla_business_hours = settings.lifecycle.cashout_sla_business_hours;
                config.cashout_reminder_ratio = settings.lifecycle.cashout_reminder_ratio;
                config.emergency_grace_hours = settings.lifecycle.emergency_grace_hours;
                config.emergency_escalate_every_hours =
                    settings.lifecycle.emergency_escalate_every_hours;
                config.emergency_reminder_hours =
                    settings.lifecycle.emergency_reminder_hours.clone();
                config.report_reminder_business_days =
                    settings.lifecycle.report_reminder_business_days;
                config.with_policy(Some(policy.clone()))
            }),
            merchant_webhook: merchant_webhook_enabled.then(|| {
                let mut config = MerchantWebhookConfig::new(pool.clone());
                config.interval_ms = settings.lifecycle.merchant_webhook_interval_ms.max(1);
                config.batch_size = settings.lifecycle.merchant_webhook_batch_size;
                config.timeout_ms = settings.lifecycle.merchant_webhook_timeout_ms.max(1);
                config.concurrency = settings.lifecycle.merchant_webhook_concurrency.max(1);
                config.allow_insecure = settings.lifecycle.merchant_webhook_allow_insecure;
                config.disable_after_ms = settings
                    .lifecycle
                    .merchant_webhook_disable_after_days
                    .max(1)
                    .saturating_mul(86_400_000);
                config.with_policy(Some(policy.clone()))
            }),
        };
        workers.extend(create_lifecycle_workers(config, ports));
    }

    // Apply `WORKER_DISABLED` to the families appended above too (the plan covers the 17 base names).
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
        control_pool: Some(pool.clone()),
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
            singleton: worker.singleton,
            ticks: worker.ticks,
            failures: worker.failures,
            interval_ms: worker.interval_ms,
            started_at: worker.started_at,
            last_tick_at: worker.last_run_at,
            last_success_at: worker.last_success_at,
            last_error_at: worker.last_error_at,
            last_error: worker.last_error,
            last_duration_ms: worker.last_duration_ms,
            last_processed: worker.last_processed,
            processed_total: worker.processed_total,
            backlog: worker.backlog,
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
    fn the_registration_list_is_exactly_the_twenty_nine_workers() {
        use std::collections::BTreeSet;
        let mut all: Vec<&str> = PRODUCTION_ORDER.to_vec();
        all.extend(pg_workers::compliance_workers::COMPLIANCE_WORKER_ORDER);
        all.extend(pg_workers::lifecycle_workers::LIFECYCLE_WORKER_ORDER);
        let unique: BTreeSet<&str> = all.iter().copied().collect();
        assert_eq!(
            all.len(),
            30,
            "17 base + 7 compliance + 6 lifecycle entries"
        );
        assert_eq!(
            unique.len(),
            29,
            "the audit shipper appears in two families"
        );
        assert!(
            unique.contains("AuditShipperWorker"),
            "the audit shipper is registered by the lifecycle family only"
        );
        assert!(
            unique.contains("AmlMonitoringWorker"),
            "the daily AML sweep is a registered, disable-able worker"
        );
        let alias_names: BTreeSet<&str> = WORKER_DISABLE_ALIASES
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(
            alias_names, unique,
            "every worker can be disabled and every alias names a real worker"
        );
        // The lifecycle family registers the audit shipper once, not once per family.
        let lifecycle = pg_workers::lifecycle_workers::LIFECYCLE_WORKER_ORDER;
        assert_eq!(
            lifecycle
                .iter()
                .filter(|name| **name == "AuditShipperWorker")
                .count(),
            1
        );
        assert!(
            !pg_workers::lifecycle_workers::LIFECYCLE_WORKER_ORDER.contains(&"OutboxRelayWorker")
        );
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
    fn all_twenty_nine_workers_are_disable_able() {
        // 17 base + 7 compliance + 5 lifecycle.
        assert_eq!(WORKER_DISABLE_ALIASES.len(), 29);
        let mut names: Vec<&str> = WORKER_DISABLE_ALIASES
            .iter()
            .map(|(name, _)| *name)
            .collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 29, "no worker is listed twice");
        for name in PRODUCTION_ORDER {
            assert!(
                WORKER_DISABLE_ALIASES
                    .iter()
                    .any(|(entry, _)| *entry == name),
                "the base worker {name} must be disable-able"
            );
        }
        for name in [
            "PeriodicScreeningWorker",
            "KybExpiryWorker",
            "KybScanWorker",
            "RegulatoryReportWorker",
            "AuditChainAnchorWorker",
            "CommissionNettingWorker",
            "AmlMonitoringWorker",
            "OutboxNotificationWorker",
            "BackgroundJobWorker",
            "ExpiryNoticeWorker",
            "DeadlineWorker",
            "MerchantWebhookWorker",
        ] {
            assert!(
                is_disabled(name, &[name.to_owned()]),
                "{name} must be disable-able by its TypeScript name"
            );
            assert!(
                WORKER_DISABLE_ALIASES
                    .iter()
                    .any(|(entry, _)| *entry == name),
                "{name} is missing from the alias table"
            );
        }
        // A name outside the table is never treated as disabled.
        assert!(!is_disabled(
            "SomeFutureWorker",
            &["SomeFutureWorker".to_owned()]
        ));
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
    fn the_worm_and_aml_settings_are_read_from_the_environment() {
        let defaults = WorkerSettings::from_env(&Env::default()).expect("defaults");
        assert!(
            !defaults.compliance.audit_anchor_worm_enabled,
            "WORM publication is opt-in"
        );
        assert_eq!(defaults.compliance.audit_anchor_worm_retention_days, 2_555);
        assert!(defaults.compliance.aml_monitoring_enabled);
        assert_eq!(defaults.compliance.aml_monitoring_interval_ms, 86_400_000);
        assert_eq!(defaults.compliance.aml_lookback_hours, 24);
        assert_eq!(defaults.compliance.aml_batch_size, 200);
        assert_eq!(defaults.compliance.aml_sla_hours, 24);
        assert_eq!(
            defaults.compliance.aml_structuring_floor_ratio,
            Decimal::new(8, 1),
            "80 % in the params/100 scale the worker parses"
        );

        let env = Env::default()
            .with_value("AUDIT_ANCHOR_WORM_ENABLED", "true")
            .with_value("AUDIT_ANCHOR_WORM_RETENTION_DAYS", "3650")
            .with_value("WORKER_AML_MONITORING_ENABLED", "false")
            .with_value("AML_MONITORING_LOOKBACK_HOURS", "48")
            .with_value("AML_MONITORING_BATCH_SIZE", "1000")
            .with_value("AML_MONITORING_STRUCTURING_FLOOR_PCT", "50")
            .with_value("AML_MONITORING_SLA_HOURS", "12");
        let settings = WorkerSettings::from_env(&env).expect("overrides");
        assert!(settings.compliance.audit_anchor_worm_enabled);
        assert_eq!(settings.compliance.audit_anchor_worm_retention_days, 3_650);
        assert!(!settings.compliance.aml_monitoring_enabled);
        assert_eq!(settings.compliance.aml_lookback_hours, 48);
        assert_eq!(settings.compliance.aml_batch_size, 1_000);
        assert_eq!(settings.compliance.aml_sla_hours, 12);
        assert_eq!(
            settings.compliance.aml_structuring_floor_ratio,
            Decimal::new(5, 1)
        );
        // A percentage outside 0..=100 is clamped, never trusted.
        let env = Env::default().with_value("AML_MONITORING_STRUCTURING_FLOOR_PCT", "500");
        let settings = WorkerSettings::from_env(&env).expect("clamped");
        assert_eq!(
            settings.compliance.aml_structuring_floor_ratio,
            Decimal::ONE
        );
    }

    #[test]
    fn the_worm_publisher_is_built_only_when_enabled() {
        assert!(
            build_worm_publisher(false, 30, None).is_none(),
            "the default deployment publishes no WORM object"
        );
        let publisher = build_worm_publisher(true, 30, None).expect("unavailable publisher");
        assert_eq!(publisher.retention_days(), 30);
        // The retention floor is one day, so a misconfigured 0 cannot mean "no retention".
        let publisher = build_worm_publisher(true, 0, None).expect("publisher");
        assert_eq!(publisher.retention_days(), 1);
    }

    #[test]
    fn the_settings_defaults_match_the_typescript_env() {
        let settings = WorkerSettings::from_env(&Env::default()).expect("defaults");
        assert!(settings.lifecycle_family_enabled);
        assert!(settings.compliance_family_enabled);
        let disabled = WorkerSettings::from_env(
            &Env::default()
                .with_value("WORKER_LIFECYCLE_ENABLED", "false")
                .with_value("WORKER_COMPLIANCE_ENABLED", "0"),
        )
        .expect("disabled families");
        assert!(!disabled.lifecycle_family_enabled);
        assert!(!disabled.compliance_family_enabled);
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
        assert_eq!(settings.compliance.kyb_expiry_interval_ms, 21_600_000);
        assert_eq!(settings.compliance.kyb_expiry_batch_size, 200);
        assert!(settings.compliance.commission_netting_enabled);
        assert_eq!(settings.compliance.commission_netting_interval_ms, 60_000);
        assert!(settings.compliance.commission_netting_dry_run);
        assert_eq!(settings.compliance.commission_netting_cron, "30 0 * * *");
        assert_eq!(settings.compliance.commission_receivable_aging_days, 30);
        assert_eq!(settings.ledger_invariant.interval_ms, 60_000);
        assert!(settings.ledger_invariant.verify_shards);
        assert_eq!(settings.ledger_invariant.shard_verify_batch, 32);
        assert_eq!(settings.ledger_checkpoint.interval_ms, 30_000);
        assert_eq!(settings.ledger_checkpoint.batch_size, 500);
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
        // Lifecycle family defaults (`productionRuntime.ts` + `lib/env/index.ts`).
        assert_eq!(settings.lifecycle.background_jobs_interval_ms, 2_000);
        assert_eq!(settings.lifecycle.background_jobs_batch_size, 10);
        assert_eq!(settings.lifecycle.background_jobs_lease_seconds, 300);
        assert_eq!(settings.lifecycle.deadline_interval_ms, 300_000);
        assert_eq!(settings.lifecycle.deadline_batch_size, 100);
        assert_eq!(settings.lifecycle.deadline_case_reminder_lead_minutes, 60);
        assert_eq!(settings.lifecycle.deadline_join_reminder_lead_hours, 24);
        assert_eq!(settings.lifecycle.deadline_catchup_hours, 72);
        assert_eq!(settings.lifecycle.deadline_case_sla_hours, 24);
        assert_eq!(settings.lifecycle.dispute_reminder_hours, vec![72, 24]);
        assert_eq!(settings.lifecycle.dispute_ruling_sla_days, 30);
        assert_eq!(settings.lifecycle.cashout_sla_business_hours, 24.0);
        assert_eq!(settings.lifecycle.cashout_reminder_ratio, 0.75);
        assert_eq!(settings.lifecycle.emergency_grace_hours, 48);
        assert_eq!(settings.lifecycle.emergency_escalate_every_hours, 4);
        assert_eq!(settings.lifecycle.emergency_reminder_hours, vec![4, 1]);
        assert_eq!(settings.lifecycle.report_reminder_business_days, 3);
        assert_eq!(settings.lifecycle.expiry_notice_interval_ms, 3_600_000);
        assert_eq!(settings.lifecycle.token_notice_days, vec![30, 7, 1]);
        assert_eq!(settings.lifecycle.credential_case_days, 7);
        assert_eq!(settings.lifecycle.credential_reverify_after_hours, 24);
        assert_eq!(settings.lifecycle.credential_reverify_batch_size, 5);
        assert!(settings.lifecycle.credential_reverify_dry_run);
        assert_eq!(settings.lifecycle.merchant_webhook_interval_ms, 2_000);
        assert_eq!(settings.lifecycle.merchant_webhook_batch_size, 50);
        assert_eq!(settings.lifecycle.merchant_webhook_timeout_ms, 10_000);
        assert_eq!(settings.lifecycle.merchant_webhook_concurrency, 8);
        assert!(!settings.lifecycle.merchant_webhook_allow_insecure);
        assert_eq!(settings.lifecycle.merchant_webhook_disable_after_days, 5);
        assert_eq!(settings.lifecycle.outbox_max_attempts, 10);
        assert_eq!(settings.lifecycle.outbox_retention_ms, 3_600_000);
        assert_eq!(
            settings
                .outbox
                .retention
                .as_ref()
                .map(|retention| retention.retention_ms),
            Some(3_600_000)
        );
    }

    #[test]
    fn the_lifecycle_keys_override_their_defaults() {
        let env = Env::default()
            .with_value("WORKER_BACKGROUND_JOBS_INTERVAL_MS", "1500")
            .with_value("WORKER_BACKGROUND_JOBS_BATCH_SIZE", "25")
            .with_value("WORKER_BACKGROUND_JOBS_LEASE_SECONDS", "60")
            .with_value("DISPUTE_REMINDER_HOURS", "48,24,2")
            .with_value("TOKEN_EXPIRY_NOTICE_DAYS", "90,30,7")
            .with_value("CREDENTIAL_REVERIFY_DRY_RUN", "false")
            .with_value("WORKER_MERCHANT_WEBHOOK_ENABLED", "false")
            .with_value("MERCHANT_WEBHOOK_CONCURRENCY", "3")
            .with_value("OUTBOX_MAX_ATTEMPTS", "6")
            .with_value("STORAGE_OUTBOX_RETENTION_MS", "0")
            .with_value("WORKER_BACKGROUND_JOBS_ENABLED", "false")
            .with_value("COMMISSION_NETTING_DRY_RUN", "false")
            .with_value("COMMISSION_NETTING_CRON", "15 1 * * *")
            .with_value("WORKER_KYB_EXPIRY_BATCH_SIZE", "150");
        let settings = WorkerSettings::from_env(&env).expect("overrides");
        assert_eq!(settings.lifecycle.background_jobs_interval_ms, 1_500);
        assert_eq!(settings.lifecycle.background_jobs_batch_size, 25);
        assert_eq!(settings.lifecycle.background_jobs_lease_seconds, 60);
        assert_eq!(settings.lifecycle.dispute_reminder_hours, vec![48, 24, 2]);
        assert_eq!(settings.lifecycle.token_notice_days, vec![90, 30, 7]);
        assert!(!settings.lifecycle.credential_reverify_dry_run);
        assert!(!settings.lifecycle.merchant_webhook_enabled);
        assert_eq!(settings.lifecycle.merchant_webhook_concurrency, 3);
        assert_eq!(settings.lifecycle.outbox_max_attempts, 6);
        assert_eq!(settings.outbox.max_attempts, 6);
        assert_eq!(settings.lifecycle.outbox_retention_ms, 0);
        assert!(!settings.lifecycle.background_jobs_enabled);
        assert!(!settings.compliance.commission_netting_dry_run);
        assert_eq!(settings.compliance.commission_netting_cron, "15 1 * * *");
        assert_eq!(settings.compliance.kyb_expiry_batch_size, 150);
        assert_eq!(
            settings
                .outbox
                .retention
                .as_ref()
                .map(|retention| retention.retention_ms),
            Some(0)
        );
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
    fn an_invalid_cashout_reminder_ratio_is_refused() {
        for ratio in ["1.5", "0", "-0.2"] {
            let env = Env::default().with_value("CASHOUT_SLA_REMINDER_RATIO", ratio);
            let error = WorkerSettings::from_env(&env).expect_err("must be refused");
            assert!(
                error.to_string().contains("CASHOUT_SLA_REMINDER_RATIO"),
                "{error}"
            );
        }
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

    #[test]
    fn lifecycle_disabled_refuses_to_strand_the_background_queue() {
        assert!(validate_lifecycle_queue_drain(true, true, false).is_ok());
        assert!(validate_lifecycle_queue_drain(false, false, false).is_ok());
        assert!(validate_lifecycle_queue_drain(false, true, true).is_ok());
        assert!(validate_lifecycle_queue_drain(false, true, false)
            .expect_err("stranded queue")
            .contains("WORKER_LIFECYCLE_ENABLED"));
    }

    #[test]
    fn audit_outbox_mirror_requires_the_registered_shipper() {
        assert!(audit_shipper_should_register(true, true, true));
        assert!(!audit_shipper_should_register(false, true, true));
        assert!(!audit_shipper_should_register(true, false, true));
        assert!(!audit_shipper_should_register(true, true, false));
    }

    #[tokio::test]
    async fn the_v2_drain_policy_is_re_evaluated_on_each_call() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Toggle(AtomicBool);
        #[async_trait]
        impl pg_workers::inbox::V2DrainPolicy for Toggle {
            async fn v2_enabled(&self, _pool: &PgPool) -> bool {
                self.0.load(Ordering::SeqCst)
            }
        }
        use pg_workers::inbox::V2DrainPolicy as _;
        let toggle = Arc::new(Toggle(AtomicBool::new(false)));
        // The trait is object-safe and callable with a lazy pool; verify state changes are read
        // live rather than cached at construction.
        let lazy = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        assert!(!toggle.v2_enabled(&lazy).await);
        toggle.0.store(true, Ordering::SeqCst);
        assert!(toggle.v2_enabled(&lazy).await);
    }
}
