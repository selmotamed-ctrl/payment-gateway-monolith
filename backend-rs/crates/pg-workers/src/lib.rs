//! Worker runtime and the concrete background workers (P6).
//!
//! Ports the shape of `core-back/engine/workers/workerRuntime.ts` and
//! `productionRuntime.ts` (jitter, single-tick execution, singleton advisory locks, cancellation,
//! `/health.workers`) plus the concrete workers of the P6 task catalogue:
//!
//! | Module | TypeScript source |
//! | :--- | :--- |
//! | [`outbox`] | `lib/storageEngine/outboxWorkers.ts` (`OutboxRelayWorker`) |
//! | [`inbox`] | `engine/workers/InboundInboxWorker.ts` |
//! | [`expiry`] | `engine/workers/ExpirySweeperWorker.ts` |
//! | [`poll`] | `engine/workers/PollWorker.ts` + `GatewayInquirySchedules.ts` |
//! | [`checkpoint`] | `engine/ledger/CheckpointService.ts` + `LedgerCheckpointWorker.ts` |
//! | [`monitor`] | `engine/workers/PlatformMonitorWorker.ts` |
//! | [`monitor_checks`] | `engine/workers/{platform,backup,communication,objectStorage,moneyPath}MonitorChecks.ts` |
//! | [`cases`] | `lib/operatorCases/{caseCatalog,caseService}.ts`, `engine/ledger/ledgerAlerts.ts` |
//! | [`remaining_workers`] | `JournalPartitionWorker`, `JoinRequestExpiryWorker`, `ExpiryHousekeepingWorker`, `StatementScheduleWorker`, `ConsistencyAuditWorker`, `RetentionWorker` |
//! | [`cron`] | `lib/cron.ts` (five-field cron in `Africa/Tripoli`) |
//! | [`notices`] | `lib/automationNotices.ts` (bilingual notice outbox) |
//! | [`lifecycle_workers`] | `OutboxNotificationWorker`, `BackgroundJobWorker`, `ExpiryNoticeWorker`, `DeadlineWorker`, `MerchantWebhookWorker`, `AuditShipperWorker` |
//! | [`compliance_workers`] | `PeriodicScreeningWorker`, `KybExpiryWorker`, `KybScanWorker`, `RegulatoryReportWorker`, `AuditChainAnchorWorker`, `CommissionNettingWorker` |
//! | [`platform_workers`] | `LedgerInvariantWorker`, `LedgerShardScalerWorker`, `ObjectStorageMaintenanceWorker`, `GatewayHealthWorker` |
//!
//! All 28 workers of `productionRuntime.ts` are present. The binary injects the ports it owns
//! (object vault, gateway inquiry, callback handler, KYB scanner/content, report cipher/generator,
//! audit anchor signer, notification transport, webhook sender).
//!
//! Money is `rust_decimal::Decimal`; no floating point type is used for money. Secrets, ciphertext
//! and webhook payload bodies are never logged.

#![forbid(unsafe_code)]

pub mod cases;
pub mod checkpoint;
pub mod compliance_workers;
pub mod cron;
pub mod db;
pub mod expiry;
pub mod health;
pub mod inbox;
pub mod leader;
pub mod lifecycle_workers;
pub mod monitor;
pub mod monitor_checks;
pub mod notices;
pub mod outbox;
pub mod platform_workers;
pub mod policy_registry;
pub mod poll;
pub mod remaining_workers;
pub mod runtime;
pub mod webhook_fanout;

pub use cases::{
    set_system_audit_outbox_enabled, system_audit_outbox_enabled, CaseKind, CaseMetadata,
    CaseTypeDefinition, KeyedCaseInput, KeyedCaseResult, MonitorPriority, SystemAudit,
};
pub use checkpoint::{
    should_auto_repair, AutoRepairPolicy, AutoRepairVerdict, CheckpointCandidate, CheckpointConfig,
    CheckpointService, LedgerCheckpointWorker, ShardCaptureResult, ShardCaptureStatus,
};
pub use cron::{
    last_scheduled_at_or_before, local_clock, parse_cron, time_zone_offset_minutes, CronError,
    LocalClock, ParsedCron, DEFAULT_MAX_LOOKBACK_DAYS, DEFAULT_TIME_ZONE,
    TRIPOLI_UTC_OFFSET_MINUTES,
};
pub use expiry::{
    AttemptRow, ExpirySweeperConfig, ExpirySweeperWorker, InquiryOutcome, InquiryPort,
};
pub use health::{
    CertExpiryWarning, OpsMetricsSummary, ReplicaLagStatus, WorkerSnapshot, WorkerState,
};
pub use inbox::{
    InboundDecision, InboundError, InboundEventHandler, InboundEventRow, InboundInboxWorker,
    InboundOutcome, InboxConfig,
};
pub use leader::PgLeaderLock;
pub use monitor::{
    MonitorCaseClear, MonitorCaseRaise, MonitorCaseSink, MonitorCheckResult, MonitorConfig,
    MonitorContext, MonitorFinding, MonitorTickSummary, PgMonitorCaseSink, PlatformMonitorCheck,
    PlatformMonitorWorker,
};
pub use monitor_checks::{
    create_standard_platform_checks, BackupCheck, BackupOverview, BackupOverviewSource,
    CertificateExpiryCheck, CertificateFile, CertificateValidityReader,
    CommunicationReadinessCheck, CommunicationSettingsSource, ObjectStorageCheck,
    ObjectStorageProbe, ServiceProbe, ServiceReachabilityCheck, StaleUnknownCheck,
    StandardChecksConfig, UnscheduledRefundCheck, WorkerStalenessCheck,
};
pub use notices::{
    bilingual_notice, ensure_notice_templates, has_real_address, mask_notice_address, queue_notice,
    NoticeAddressCipher, NoticeDefinition, NoticeTemplate, QueueNoticeInput, MAX_EVENT_ID_LENGTH,
    NOTICE_ADDRESS_AAD,
};
pub use outbox::{
    aggregate_attempt_transitions, apply_attempt_read_model_deltas, rebuild_attempt_read_models,
    AttemptReadModelDeltas, AttemptReadModelProjector, DrainOutcome, MerchantDailyDelta,
    NoopConsumer, OutboxBacklogStats, OutboxConsumer, OutboxEnvelope, OutboxParkedEvent,
    OutboxRegistry, OutboxRelayConfig, OutboxRelayCounters, OutboxRelayWorker, RouteDailyDelta,
    DEFAULT_KNOWN_TOPICS, DEFAULT_OUTBOX_MAX_ATTEMPTS, OUTBOX_UNKNOWN_TOPIC_ERROR,
};
pub use policy_registry::{
    merge_holiday_sources, CalendarDayKind, JurisdictionRow, PolicyCache, PolicyRegistry,
    PolicySource, ReportingCalendar, RetryPolicyRow, SlaPolicyRow, POLICY_CACHE_TTL,
    RETRY_GATEWAY_INQUIRY, RETRY_INBOUND_INBOX, RETRY_MERCHANT_WEBHOOK, RETRY_OUTBOX_RELAY,
};
pub use poll::{compute_backoff_delay_seconds, PollConfig, PollPolicy, PollWorker};
pub use remaining_workers::{
    create_remaining_workers, retention_days_from_setting, sanitize_error_message,
    statement_missing_subject_key, ConsistencyAuditConfig, ConsistencyAuditSummary,
    ConsistencyAuditWorker, ExpiredJoinRequest, ExpiryHousekeepingConfig, ExpiryHousekeepingWorker,
    HousekeepingCounts, HousekeepingPass, HousekeepingSummary, JoinRequestExpiryConfig,
    JoinRequestExpiryReason, JoinRequestExpiryWorker, JournalPartitionConfig, JournalPartitionTick,
    JournalPartitionWorker, PartitionInspection, RemainingWorkerError, RemainingWorkersConfig,
    RetentionConfig, RetentionSummary, RetentionWorker, StatementScheduleConfig,
    StatementScheduleSummary, StatementScheduleWorker, APPROVAL_SUBJECTS_WITH_OWN_LIFECYCLE,
    DAYS_PER_YEAR, DEFAULT_JOIN_REQUEST_DRAFT_TTL_MS, DEFAULT_RETENTION_DAYS,
    JOURNAL_PARTITION_CASE_DEFAULT_ROWS, JOURNAL_PARTITION_CASE_ENSURE_FAILED,
    MAX_PARTITION_MONTHS_AHEAD, REMAINING_WORKER_NAMES, RETENTION_MS_PER_DAY,
    RETENTION_SETTING_KEY, SLOT_HOLDING_STATUSES,
};
pub use runtime::{
    canonical_control_name, worker_control_names, LeaderLock, LocalLeaderLock, Worker,
    WorkerContext, WorkerControlSnapshot, WorkerError, WorkerHandle, WorkerOutcome, WorkerRuntime,
    WorkerRuntimeConfig, WORKER_CONTROL_ALIASES,
};
pub use webhook_fanout::{
    attempt_status_event, endpoint_subscribes, serialize_webhook_body, webhook_event_id,
    webhook_event_type_of, MerchantWebhookFanout, WebhookCandidate, ATTEMPT_TOPICS, LINK_TOPICS,
    MERCHANT_DOMAIN_EVENT_TYPES, WEBHOOK_EVENT_TYPES,
};
