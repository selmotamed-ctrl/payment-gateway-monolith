import type {
  DataLabAction,
  KnownBugItem,
  PortalRouteCoverageItem,
  RustDeviationItem,
  SafeguardCoverageItem,
  TranscriptCoverageItem,
  WorkerCoverageItem,
} from "./types.ts";

/**
 * Complete master coverage of all 28 core-back production workers, 2 core
 * in-process storage timers, and 3 fake-rails-back background loops (33 total).
 */
export const WORKER_COVERAGE: WorkerCoverageItem[] = [
  // ── CORE_STORAGE (8 workers) ──────────────────────────────────────────────
  {
    name: "OutboxRelayWorker",
    layer: "CORE_STORAGE",
    cadence: "250 ms (idle backoff to 2 s)",
    singleton: false,
    purpose:
      "Drains transactional outbox_events in batches, fans out merchant webhooks, projects attempt.transitioned into rm_merchant_daily_stats / rm_route_daily_volumes, and parks poisoned events after OUTBOX_MAX_ATTEMPTS.",
    rustStatus: "PARTIAL_DEVIATION",
    stepIds: ["act02-s04", "act06-s02", "act06-s03", "act07-s03", "act07-s04", "act08-s04", "act16-s02"],
  },
  {
    name: "AuditShipperWorker",
    layer: "CORE_STORAGE",
    cadence: "500 ms",
    singleton: true,
    purpose:
      "Claims audit_outbox rows with a lease, appends idempotently to the dedicated PostgreSQL audit hash-chain database under advisory xact lock, and marks shipped_at.",
    rustStatus: "PORTED",
    stepIds: ["act02-s04", "act11-s04"],
  },
  {
    name: "LedgerInvariantWorker",
    layer: "CORE_STORAGE",
    cadence: "60 s",
    singleton: true,
    purpose:
      "Runs O(shards) system-wide double-entry balance invariant verification across all gl_account_shards; opens one P1 MISMATCH operator case (ledger.invariant) on non-zero drift.",
    rustStatus: "PORTED",
    stepIds: ["act01-s03", "act04-s04", "act09-s03"],
  },
  {
    name: "LedgerCheckpointWorker",
    layer: "CORE_STORAGE",
    cadence: "30 s",
    singleton: true,
    purpose:
      "Advances verified O(delta) shard checkpoints without table locks; raises per-shard P1 operator cases on proof failure and emits hourly LEDGER_CHECKPOINT_SWEEP audit summaries.",
    rustStatus: "PORTED",
    stepIds: ["act02-s04", "act09-s03"],
  },
  {
    name: "LedgerShardScalerWorker",
    layer: "CORE_STORAGE",
    cadence: "30 s",
    singleton: true,
    purpose:
      "Measures per-shard journal lines/sec and dynamically widens hot gl_accounts shard counts (audited GL_ACCOUNT_SHARDS_SCALED, or dry-run proposals).",
    rustStatus: "PORTED",
    stepIds: ["act02-s04", "act09-s03"],
  },
  {
    name: "JournalPartitionWorker",
    layer: "CORE_STORAGE",
    cadence: "6 h",
    singleton: true,
    purpose:
      "Ensures the next 6 monthly journal_lines partitions exist ahead of time and opens urgent cases (ledger.partition.default_rows / ensure_failed) on spillover or DDL failure.",
    rustStatus: "PORTED",
    stepIds: ["act09-s02"],
  },
  {
    name: "AuditChainAnchorWorker",
    layer: "CORE_STORAGE",
    cadence: "24 h",
    singleton: true,
    purpose:
      "Verifies the dedicated audit database hash chain since the prior anchor and writes a Vault-signed cryptographic anchor (audit-anchor/v1|seq|hash|rows).",
    rustStatus: "PORTED",
    stepIds: ["act11-s04"],
  },
  {
    name: "ObjectStorageMaintenanceWorker",
    layer: "CORE_STORAGE",
    cadence: "5 min",
    singleton: true,
    purpose:
      "Runs shared pgos1 vault housekeeping: AV fallback, staging garbage collection, orphan blob sweep, integrity scrub, lock reconciliation, and KEK DEK-rewrap passes.",
    rustStatus: "PORTED",
    stepIds: ["act10-s04", "act14-s02"],
  },

  // ── CORE_BASE (20 workers) ────────────────────────────────────────────────
  {
    name: "ExpirySweeperWorker",
    layer: "CORE_BASE",
    cadence: "5 s",
    singleton: true,
    purpose:
      "Sweeps overdue non-AML_HOLD payment attempts, inquires inquiry-capable routes first, holds post-point-of-no-return AUTHORIZING/VERIFYING attempts as UNKNOWN, and releases slots on terminal expiry.",
    rustStatus: "PORTED",
    stepIds: ["act08-s02"],
  },
  {
    name: "PollWorker",
    layer: "CORE_BASE",
    cadence: "5 s (120 s claim lease)",
    singleton: false,
    purpose:
      "Drains due payment_attempts inquiry schedules with route backoff [5,15,30,60,120,300]s, finalizes terminal outcomes atomically, and escalates exhausted UNKNOWN attempts to operator cases.",
    rustStatus: "PORTED",
    stepIds: ["act07-s03", "act08-s02", "act08-s03"],
  },
  {
    name: "InboundInboxWorker",
    layer: "CORE_BASE",
    cadence: "5 s (120 s claim lease)",
    singleton: true,
    purpose:
      "Retries transiently failed inbound gateway callbacks (RETRY_PENDING) via engine.verifyCallback and opens an UNKNOWN operator case when retry attempts exhaust.",
    rustStatus: "PORTED",
    stepIds: ["act07-s04", "act08-s01", "act08-s02"],
  },
  {
    name: "OutboxNotificationWorker",
    layer: "CORE_BASE",
    cadence: "5 s (120 s claim lease)",
    singleton: false,
    purpose:
      "Drains queued notifications, enforces tipping-off prohibition and AML redaction, opens Vault-sealed MFA codes at send time, and dispatches via SMTP/SMS/webhook/log transports with backoff.",
    rustStatus: "PORTED",
    stepIds: ["act01-s02", "act01-s04", "act02-s02", "act02-s04", "act05-s01", "act05-s03", "act08-s03"],
  },
  {
    name: "JoinRequestExpiryWorker",
    layer: "CORE_BASE",
    cadence: "5 s",
    singleton: true,
    purpose:
      "Expires abandoned DRAFT join requests (>30d) and overdue SUBMITTED/IN_REVIEW/INFO_REQUESTED reviews while never touching PENDING_CHECKER, writing JOIN_REQUEST_EXPIRED audits and neutral merchant notices.",
    rustStatus: "PORTED",
    stepIds: ["act05-s03"],
  },
  {
    name: "PeriodicScreeningWorker",
    layer: "CORE_BASE",
    cadence: "5 s poll / 24 h rescreen interval",
    singleton: true,
    purpose:
      "Re-screens active merchants and beneficial owners against refreshed watchlists (L2); auto-suspends and opens SCREENING_CONFIRMED_MATCH cases on confirmed hits.",
    rustStatus: "PORTED",
    stepIds: ["act12-s01"],
  },
  {
    name: "KybExpiryWorker",
    layer: "CORE_BASE",
    cadence: "6 h",
    singleton: true,
    purpose:
      "Marks expired KYB documents, queues 30-day and 7-day expiry notices, suspends past-grace merchants, opens periodic revalidations, and expires overdue revalidations.",
    rustStatus: "PORTED",
    stepIds: ["act05-s04"],
  },
  {
    name: "KybScanWorker",
    layer: "CORE_BASE",
    cadence: "60 s (5 min claim lease)",
    singleton: false,
    purpose:
      "Fetches pgos1 KYB blobs, scans PENDING documents (and periodic CLEAN rescans) via ClamAV clamd or built-in gate, promotes CLEAN blobs, and quarantines INFECTED uploads with P1 cases.",
    rustStatus: "PORTED",
    stepIds: ["act05-s02", "act05-s04", "act14-s02"],
  },
  {
    name: "RetentionWorker",
    layer: "CORE_BASE",
    cadence: "1 h (opt-in disabled by default)",
    singleton: true,
    purpose:
      "Purges aged notifications, inbound events, step logs, audit logs, and terminal attempts beyond the OD-4 / 5-year cutoff while strictly preserving journal_entries, journal_lines, and AML/KYB evidence.",
    rustStatus: "PORTED",
    stepIds: ["act11-s04"],
  },
  {
    name: "BackgroundJobWorker",
    layer: "CORE_BASE",
    cadence: "2 s (300 s lease)",
    singleton: false,
    purpose:
      "Drains durable background_jobs (RECONCILIATION_RUN, ADJUSTMENT_EXECUTION, REFUND_INQUIRY) with exponential backoff and expired-lease recovery.",
    rustStatus: "PORTED",
    stepIds: ["act01-s01", "act02-s04", "act09-s04", "act10-s03", "act10-s04", "act16-s02"],
  },
  {
    name: "ExpiryNoticeWorker",
    layer: "CORE_BASE",
    cadence: "1 h",
    singleton: true,
    purpose:
      "Emits exactly-once 30/7/1-day expiry alerts for API tokens and gateway credential sets, opens P1 cases before credential expiry, retires expired sets, and runs scheduled credential checks.",
    rustStatus: "PORTED",
    stepIds: ["act03-s03"],
  },
  {
    name: "DeadlineWorker",
    layer: "CORE_BASE",
    cadence: "5 min",
    singleton: true,
    purpose:
      "Evaluates 6 isolated SLA deadline rules guarded by deadline_stages (operator cases, AML cases, join requests, D1 disputes, D2 cash-outs in Libyan business hours, D7 emergency ratification).",
    rustStatus: "PORTED",
    stepIds: ["act08-s03", "act10-s02", "act10-s04", "act11-s03", "act12-s02", "act12-s04"],
  },
  {
    name: "ExpiryHousekeepingWorker",
    layer: "CORE_BASE",
    cadence: "15 min",
    singleton: true,
    purpose:
      "Runs 6 bounded housekeeping passes: closes expired approvals, revokes stale staff invitations, expires payment links, prunes old MFA challenges and session revocations, and scrubs completed notification secrets.",
    rustStatus: "PORTED",
    stepIds: ["act08-s04", "act11-s01", "act11-s03"],
  },
  {
    name: "StatementScheduleWorker",
    layer: "CORE_BASE",
    cadence: "5 min",
    singleton: true,
    purpose:
      "Monitors scheduled gateway statement arrival windows and opens/resolves keyed missing-statement operator cases per statement source slot.",
    rustStatus: "PORTED",
    stepIds: ["act09-s04"],
  },
  {
    name: "ConsistencyAuditWorker",
    layer: "CORE_BASE",
    cadence: "1 h",
    singleton: true,
    purpose:
      "Audits payment_links active slot counter consistency against active attempts (report-only by default; repairs when CONSISTENCY_AUDIT_REPAIR is enabled).",
    rustStatus: "PORTED",
    stepIds: ["act08-s04"],
  },
  {
    name: "MerchantWebhookWorker",
    layer: "CORE_BASE",
    cadence: "2 s (2 min claim lease)",
    singleton: false,
    purpose:
      "Signs Standard Webhooks payloads with whsec_ HMAC-SHA256, dispatches to SSRF-pinned merchant URLs, retries up to 8 attempts with jitter, and auto-disables dead endpoints after 5 days.",
    rustStatus: "PORTED",
    stepIds: ["act06-s02", "act06-s03", "act08-s04"],
  },
  {
    name: "RegulatoryReportWorker",
    layer: "CORE_BASE",
    cadence: "1 h",
    singleton: true,
    purpose:
      "Drafts periodic CBL returns (PSP-M, AML-Q, AML-A) and business-day LTR batches and generates sealed XML/XLSX output packages for human review and filing.",
    rustStatus: "PARTIAL_DEVIATION",
    stepIds: ["act12-s04"],
  },
  {
    name: "CommissionNettingWorker",
    layer: "CORE_BASE",
    cadence: "60 s poll (daily 00:30 Africa/Tripoli cron)",
    singleton: true,
    purpose:
      "Nets merchant-direct commission receivables against merchant wallet balances after the Tripoli business-day close (dry-run by default).",
    rustStatus: "PORTED",
    stepIds: ["act09-s03"],
  },
  {
    name: "GatewayHealthWorker",
    layer: "CORE_BASE",
    cadence: "60 s",
    singleton: true,
    purpose:
      "Rebuilds 5-minute route outcome buckets, advances circuit-breaker health states, executes read-only recovery probes, clears expired admin overrides, and opens keyed unhealthy-route cases.",
    rustStatus: "PORTED",
    stepIds: ["act03-s01", "act03-s04"],
  },
  {
    name: "PlatformMonitorWorker",
    layer: "CORE_BASE",
    cadence: "60 s",
    singleton: true,
    purpose:
      "Evaluates all 14 autonomous infrastructure and money-path checks plus meta self-failure detection (platform.monitor_check_failed:<id>), opening and auto-resolving keyed operator cases.",
    rustStatus: "PARTIAL_DEVIATION",
    stepIds: ["act01-s01", "act14-s03"],
  },

  // ── CORE_TIMER (2 in-process timers) ──────────────────────────────────────
  {
    name: "DedicatedPostgresLogSink",
    layer: "CORE_TIMER",
    cadence: "Periodic async batch flush timer",
    singleton: false,
    purpose:
      "Buffers structured request/access logs in memory and flushes batches asynchronously to the dedicated PostgreSQL log database without blocking HTTP handlers.",
    rustStatus: "N/A",
    stepIds: ["act14-s03"],
  },
  {
    name: "PostgresReplicaReadStore",
    layer: "CORE_TIMER",
    cadence: "Periodic replica lag & health probe timer",
    singleton: false,
    purpose:
      "Monitors PostgreSQL read-replica replication lag and routes eligible read endpoints (emitting x-pg-served-by / x-pg-min-lsn) with automatic read-after-write primary fallback.",
    rustStatus: "N/A",
    stepIds: ["act14-s03"],
  },

  // ── FAKE_RAILS (3 emulator loops) ─────────────────────────────────────────
  {
    name: "AutoApprovalScheduler",
    layer: "FAKE_RAILS",
    cadence: "1 s (FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS)",
    singleton: true,
    purpose:
      "Advances pending async/push/QR Fake Payment Rails transactions to PAID on their configured delay and enqueues payment.paid webhooks.",
    rustStatus: "PORTED",
    stepIds: ["act04-s02", "act04-s03"],
  },
  {
    name: "holdSweeper",
    layer: "FAKE_RAILS",
    cadence: "60 s",
    singleton: true,
    purpose:
      "Releases expired authorization holds on simulated fake_accounts so emulator balances remain accurate across prolonged UAT sessions.",
    rustStatus: "PORTED",
    stepIds: ["act04-s02", "act04-s03"],
  },
  {
    name: "WebhookDispatcher",
    layer: "FAKE_RAILS",
    cadence: "Event-driven timer queue with retry/delay",
    singleton: true,
    purpose:
      "Persists fake_webhook_deliveries, signs payloads per rail profile, applies chaos delay/corruption rules, and delivers callbacks to checkout-back.",
    rustStatus: "PARTIAL_DEVIATION",
    stepIds: ["act04-s02", "act04-s03"],
  },
];

/**
 * All 26 AI transcripts, migration prompt fixtures, and provisional regulatory schemas:
 * 5 Report/Chrome transcripts + 6 Migration prompt fixtures + 8 Gateway AI Spec Importer
 * transcripts + 7 Baseline CBL regulatory schemas = 26 entries.
 */
export const TRANSCRIPT_COVERAGE: TranscriptCoverageItem[] = [
  // ── 5 Released Report & Chrome Transcripts ────────────────────────────────
  {
    id: "transcript-admin-report",
    category: "REPORT_ENGINE",
    filenameOrCode: "transcript_admin.md (v1.1 · 12 staff golden cases)",
    description:
      "Full and domain/model-filtered staff ReportDescriptorSpec v1.0 AI authoring transcript with optimization rules, forbidden columns, and bilingual EN/AR schema.",
    rustParity: "EXACT",
    stepIds: ["act13-s01", "act13-s02", "act16-s01"],
  },
  {
    id: "transcript-admin-chrome",
    category: "REPORT_ENGINE",
    filenameOrCode: "transcript_chrome_admin.md (v1.1)",
    description:
      "Institutional A4 header/footer ChromeDescriptorSpec AI authoring transcript with sanitized HTML/CSS/SVG margin box rules and runtime variables.",
    rustParity: "EXACT",
    stepIds: ["act13-s02", "act13-s03", "act16-s01"],
  },
  {
    id: "transcript-merchant-assets",
    category: "REPORT_ENGINE",
    filenameOrCode: "transcript_merchant_assets.md (v1.1)",
    description:
      "Merchant self-service Report AI transcript scoped to the 6 allow-listed models with .zip asset bundle instructions enabled.",
    rustParity: "EXACT",
    stepIds: ["act13-s04", "act16-s01"],
  },
  {
    id: "transcript-merchant-no-assets",
    category: "REPORT_ENGINE",
    filenameOrCode: "transcript_merchant_no_assets.md (v1.1)",
    description:
      "Merchant self-service Report AI transcript scoped to the 6 allow-listed models with asset bundle uploads disabled.",
    rustParity: "EXACT",
    stepIds: ["act13-s04", "act16-s01"],
  },
  {
    id: "transcript-merchant-chrome",
    category: "REPORT_ENGINE",
    filenameOrCode: "transcript_chrome_merchant.md (v1.1)",
    description:
      "Merchant-owned A4 institutional chrome AI authoring transcript with platform chrome fallback rules.",
    rustParity: "EXACT",
    stepIds: ["act13-s04", "act16-s01"],
  },

  // ── 6 Golden Migration Prompt Fixtures ────────────────────────────────────
  {
    id: "mig-report",
    category: "MIGRATION_PROMPT",
    filenameOrCode: "prompts/report.md",
    description:
      "Staff report upgrade migration prompt embedding compatibility diagnostics and target v1.1 schema instructions.",
    rustParity: "EXACT",
    stepIds: ["act13-s03"],
  },
  {
    id: "mig-report-merchant",
    category: "MIGRATION_PROMPT",
    filenameOrCode: "prompts/report-merchant.md",
    description:
      "Merchant report upgrade migration prompt scoped to merchant 6-model catalog diagnostics.",
    rustParity: "EXACT",
    stepIds: ["act13-s03"],
  },
  {
    id: "mig-chrome",
    category: "MIGRATION_PROMPT",
    filenameOrCode: "prompts/chrome.md",
    description:
      "Institutional chrome upgrade migration prompt with layout/variable compatibility issues.",
    rustParity: "EXACT",
    stepIds: ["act13-s03"],
  },
  {
    id: "mig-report-empty-version",
    category: "MIGRATION_PROMPT",
    filenameOrCode: "prompts/report-empty-target-version.md",
    description:
      "Report migration prompt edge fixture verifying empty target_transcript_version handling.",
    rustParity: "EXACT",
    stepIds: ["act13-s03"],
  },
  {
    id: "mig-chrome-no-issues",
    category: "MIGRATION_PROMPT",
    filenameOrCode: "prompts/chrome-no-issues.md",
    description:
      "Chrome migration prompt fixture when zero schema issues are reported.",
    rustParity: "EXACT",
    stepIds: ["act13-s03"],
  },
  {
    id: "mig-report-full-transcript",
    category: "MIGRATION_PROMPT",
    filenameOrCode: "prompts/report-full-transcript.md",
    description:
      "End-to-end report migration prompt embedding the complete released v1.1 staff transcript.",
    rustParity: "EXACT",
    stepIds: ["act13-s03"],
  },

  // ── 8 Gateway AI Spec Importer Transcripts ────────────────────────────────
  {
    id: "gateway-ai-generic",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-transcript-generic.md",
    description:
      "Full generic Gateway IntegrationSpec AI onboarding transcript covering all collection modes, auth methods, and transform vocabulary.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },
  {
    id: "gateway-ai-otp",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-repair-prompt.md (buildRepairPrompt)",
    description:
      "Deterministic 4-layer Gateway AI Spec Importer repair prompt generated on structural/semantic/simulator/collision verification failure.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },
  {
    id: "gateway-ai-otp_pull",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-transcript-otp_pull.md",
    description:
      "Gateway AI onboarding transcript tailored for OTP_PULL mobile wallet / voucher pull flows.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },
  {
    id: "gateway-ai-redirect",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-transcript-redirect.md",
    description:
      "Gateway AI onboarding transcript tailored for hosted REDIRECT / 3DS checkout flows.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },
  {
    id: "gateway-ai-embedded",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-transcript-embedded.md",
    description:
      "Gateway AI onboarding transcript tailored for EMBEDDED iframe / SDK widget rails.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },
  {
    id: "gateway-ai-qr_display",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-transcript-qr_display.md",
    description:
      "Gateway AI onboarding transcript tailored for dynamic QR_DISPLAY wallet payment rails.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },
  {
    id: "gateway-ai-push_approval",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-transcript-push_approval.md",
    description:
      "Gateway AI onboarding transcript tailored for async PUSH_APPROVAL mobile-app confirmation rails.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },
  {
    id: "gateway-ai-hybrid",
    category: "GATEWAY_AI_IMPORTER",
    filenameOrCode: "ai-integration-transcript-hybrid.md",
    description:
      "Gateway AI onboarding transcript tailored for HYBRID multi-phase card/wallet rails.",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act03-s01"],
  },

  // ── 7 Baseline CBL Regulatory Schemas ─────────────────────────────────────
  {
    id: "cbl-goaml-str-v1",
    category: "REGULATORY_SCHEMA",
    filenameOrCode: "cbl-goaml-str-v1 (XML)",
    description:
      "Provisional CBL/FIU Libya goAML Suspicious Transaction Report XML schema and blueprint.",
    rustParity: "KNOWN_DEVIATION",
    stepIds: ["act12-s03", "act12-s04"],
  },
  {
    id: "cbl-goaml-ltr-v1",
    category: "REGULATORY_SCHEMA",
    filenameOrCode: "cbl-goaml-ltr-v1 (XML)",
    description:
      "Provisional CBL/FIU Libya goAML Large Transaction Report XML schema and blueprint.",
    rustParity: "KNOWN_DEVIATION",
    stepIds: ["act12-s03", "act12-s04"],
  },
  {
    id: "cbl-goaml-ltr-xlsx-v1",
    category: "REGULATORY_SCHEMA",
    filenameOrCode: "cbl-goaml-ltr-xlsx-v1 (XLSX)",
    description:
      "Provisional CBL/FIU Libya Large Transaction Report supporting workbook XLSX template.",
    rustParity: "KNOWN_DEVIATION",
    stepIds: ["act12-s03", "act12-s04"],
  },
  {
    id: "cbl-psp-m-v1",
    category: "REGULATORY_SCHEMA",
    filenameOrCode: "cbl-psp-m-v1 (XLSX)",
    description:
      "Provisional Central Bank of Libya Monthly Payment Service Provider (PSP-M) statistical return XLSX.",
    rustParity: "KNOWN_DEVIATION",
    stepIds: ["act12-s03", "act12-s04"],
  },
  {
    id: "cbl-aml-q-v1",
    category: "REGULATORY_SCHEMA",
    filenameOrCode: "cbl-aml-q-v1 (XLSX)",
    description:
      "Provisional Central Bank of Libya Quarterly AML/CFT compliance return (AML-Q) XLSX.",
    rustParity: "KNOWN_DEVIATION",
    stepIds: ["act12-s03", "act12-s04"],
  },
  {
    id: "cbl-aml-a-v1",
    category: "REGULATORY_SCHEMA",
    filenameOrCode: "cbl-aml-a-v1 (XLSX)",
    description:
      "Provisional Central Bank of Libya Annual AML/CFT return (AML-A) XLSX with narrative risk/audit sheets.",
    rustParity: "KNOWN_DEVIATION",
    stepIds: ["act12-s03", "act12-s04"],
  },
  {
    id: "cbl-incident-docx-v1",
    category: "REGULATORY_SCHEMA",
    filenameOrCode: "cbl-incident-docx-v1 (DOCX)",
    description:
      "Provisional Central Bank of Libya Operational Incident Report DOCX template (summary, impact, root cause, timeline, remediation).",
    rustParity: "RUST_501_DEFERRED",
    stepIds: ["act12-s03", "act12-s04"],
  },
];

/**
 * All 25 Safeguard Cards from admin-front/src/content/guide/generated/cards.en.json
 * (20 currently wired via useSafeguard(), 5 catalog-only pending UI modal wiring).
 */
export const SAFEGUARD_COVERAGE: SafeguardCoverageItem[] = [
  { cardId: "sg-approve-request", actionName: "Approve a request from another person", wiredInUi: true, stepIds: ["act11-s01", "act11-s02", "act11-s03"] },
  { cardId: "sg-reject-request", actionName: "Reject a request", wiredInUi: true, stepIds: ["act11-s01"] },
  { cardId: "sg-propose-adjustment", actionName: "Propose an adjustment", wiredInUi: true, stepIds: ["act10-s03"] },
  { cardId: "sg-process-cashout", actionName: "Process or approve a cash-out", wiredInUi: true, stepIds: ["act10-s02"] },
  { cardId: "sg-reject-cashout", actionName: "Reject a cash-out", wiredInUi: true, stepIds: ["act10-s02"] },
  { cardId: "sg-resolve-unknown", actionName: "Resolve an UNKNOWN payment by hand", wiredInUi: true, stepIds: ["act08-s03"] },
  { cardId: "sg-release-reservation", actionName: "Release a link reservation", wiredInUi: false, stepIds: ["act08-s04", "act15-s01"] },
  { cardId: "sg-bulk-inquiry", actionName: "Run a bulk inquiry", wiredInUi: true, stepIds: ["act08-s03"] },
  { cardId: "sg-approve-join-request", actionName: "Approve a join request", wiredInUi: true, stepIds: ["act05-s03"] },
  { cardId: "sg-reject-join-request", actionName: "Reject a join request", wiredInUi: true, stepIds: ["act05-s03"] },
  { cardId: "sg-suspend-merchant", actionName: "Suspend a merchant", wiredInUi: true, stepIds: ["act06-s04", "act11-s03"] },
  { cardId: "sg-reinstate-merchant", actionName: "Reinstate a merchant", wiredInUi: true, stepIds: ["act06-s04"] },
  { cardId: "sg-edit-merchant-sensitive", actionName: "Submit a sensitive merchant change", wiredInUi: true, stepIds: ["act06-s04"] },
  { cardId: "sg-aml-propose-resolution", actionName: "Propose an AML case resolution", wiredInUi: true, stepIds: ["act12-s02"] },
  { cardId: "sg-aml-disposition", actionName: "Decide a screening match", wiredInUi: true, stepIds: ["act12-s01"] },
  { cardId: "sg-aml-rule-change", actionName: "Create or change an AML rule", wiredInUi: true, stepIds: ["act12-s02"] },
  { cardId: "sg-aml-report", actionName: "Create or save a regulatory report", wiredInUi: true, stepIds: ["act12-s03", "act12-s04"] },
  { cardId: "sg-submit-gateway-version", actionName: "Submit a gateway version for approval", wiredInUi: true, stepIds: ["act03-s02"] },
  { cardId: "sg-edit-route", actionName: "Create or change a route", wiredInUi: true, stepIds: ["act03-s04"] },
  { cardId: "sg-ai-import-draft", actionName: "Create a draft from an AI-generated spec", wiredInUi: true, stepIds: ["act03-s01"] },
  { cardId: "sg-run-reconciliation", actionName: "Run a statement file", wiredInUi: true, stepIds: ["act09-s04"] },
  { cardId: "sg-trigger-backup", actionName: "Run a backup now", wiredInUi: false, stepIds: ["act14-s01", "act15-s01"] },
  { cardId: "sg-run-restore-drill", actionName: "Run a restore drill", wiredInUi: false, stepIds: ["act14-s01", "act15-s01"] },
  { cardId: "sg-update-backup-policy", actionName: "Change the backup schedule or retention", wiredInUi: false, stepIds: ["act14-s01", "act15-s01"] },
  { cardId: "sg-place-legal-hold", actionName: "Place or lift a storage legal hold", wiredInUi: false, stepIds: ["act14-s02", "act15-s01"] },
];

/**
 * All 10 real codebase defects verified during repository analysis so UAT testers
 * distinguish known issues from regressions.
 */
export const KNOWN_BUGS: KnownBugItem[] = [
  {
    id: "BUG-01",
    area: "merchant-front / merchant-back",
    severity: "MEDIUM",
    summary:
      "Merchant Wallets (/portal/wallets) and Cashouts (/portal/cashouts) call unmounted /v1/merchant/options/applications and /v1/merchant/options/wallets endpoints, producing HTTP 404 errors.",
    affectsStacks: "BOTH",
    stepIds: ["act06-s01", "act10-s01", "act16-s03"],
  },
  {
    id: "BUG-02",
    area: "merchant-front Sandbox Studio & Mirror",
    severity: "LOW",
    summary:
      "Internal cross-links inside Merchant Sandbox Studio and Sandbox Mirror pages omit the /portal prefix, causing 404 navigation redirects.",
    affectsStacks: "BOTH",
    stepIds: ["act06-s03", "act16-s03"],
  },
  {
    id: "BUG-03",
    area: "merchant-front Dashboard",
    severity: "MEDIUM",
    summary:
      "/portal/dashboard period selector sends period=today vs last_7d|30d|90d with query parameter mismatch against backend summary aggregation.",
    affectsStacks: "BOTH",
    stepIds: ["act06-s01", "act16-s03"],
  },
  {
    id: "BUG-04",
    area: "merchant-front Payment Links",
    severity: "HIGH",
    summary:
      "Live /portal/links create/edit dialog payload uses title/maxUses/allowedRails fields that mismatch backend useCount/redirectUrl/railWhitelist schema fields.",
    affectsStacks: "BOTH",
    stepIds: ["act07-s01", "act16-s03"],
  },
  {
    id: "BUG-05",
    area: "merchant-front Developer Tokens",
    severity: "MEDIUM",
    summary:
      "/portal/developers/tokens omits the ipWhitelistEnabled toggle in the UI form and displays dot-vs-colon scope syntax mismatch in hints.",
    affectsStacks: "BOTH",
    stepIds: ["act06-s02", "act16-s03"],
  },
  {
    id: "BUG-06",
    area: "merchant-front Onboarding Step 4",
    severity: "HIGH",
    summary:
      "/portal/onboarding Step 4 (Bank Details) lacks an explicit Save button and saveProfile omits payout bank account fields when persisting draft progress.",
    affectsStacks: "BOTH",
    stepIds: ["act05-s02", "act16-s03"],
  },
  {
    id: "BUG-07",
    area: "merchant-front Router Guard (Statements)",
    severity: "HIGH",
    summary:
      "Direct navigation to /portal/statements fails or triggers default-deny in the merchant-front router guard because Statements is missing from routesAuthorities in src/layouts/sections.tsx.",
    affectsStacks: "BOTH",
    stepIds: ["act10-s01", "act16-s03"],
  },
  {
    id: "BUG-08",
    area: "checkout-front Routing & Push UX",
    severity: "MEDIUM",
    summary:
      "Unknown 404 paths in checkout-front can redirect into a Dashboard loop, and SHOW_PUSH_OR_TRANSFER lacks a Cancel/Back control while awaiting manual proof or push approval.",
    affectsStacks: "BOTH",
    stepIds: ["act07-s02", "act07-s03", "act16-s03"],
  },
  {
    id: "BUG-09",
    area: "fake-rails-back Code Aliasing & Webhook Path",
    severity: "MEDIUM",
    summary:
      "Gateway code aliases (ly_pay vs cbl_lypay, evopay vs evo_pay) diverge across descriptors/routers, and WebhookDispatcher.defaultUrlFor() inserts an extra /webhook/ segment vs checkout's /api/v1/inbound/:gateway/:env/:pathToken.",
    affectsStacks: "BOTH",
    stepIds: ["act04-s03", "act16-s03"],
  },
  {
    id: "BUG-10",
    area: "admin-front Global Search (Ctrl+K)",
    severity: "LOW",
    summary:
      "Clicking a payment_attempt hit in Ctrl+K Global Search routes via targets.ts to MerchantDetail (?tab=transactions&reference=...) and returns null (dead click) when merchantId is absent instead of opening /transactions.",
    affectsStacks: "BOTH",
    stepIds: ["act01-s03", "act16-s03"],
  },
];

/**
 * All 9 Track P behavioral deviations (backend-rs/DEVIATIONS.md) plus the 4 major
 * deferred 501 surface groups (13 total entries).
 */
export const RUST_DEVIATIONS: RustDeviationItem[] = [
  // ── 9 Behavioral Deviations ───────────────────────────────────────────────
  {
    id: "DEV-019",
    category: "DEVIATION",
    surface: "pg-domain-flow · VisibleRailsResolver",
    summary:
      "Status/health/canary filtering is exact, but Rust orders visible rails by weight + route ID only (EFFECTIVE_COST and STRICT_PRIORITY cost strategies are not ported yet).",
    stepIds: ["act03-s04", "act07-s02", "act16-s03"],
  },
  {
    id: "DEV-037",
    category: "DEVIATION",
    surface: "pg-workers · OutboxRelayWorker",
    summary:
      "OutboxRelayWorker folds and acknowledges attempt.transitioned events in Rust, but the rm_merchant_daily_stats / rm_route_daily_volumes SQL read-model projector is not ported yet.",
    stepIds: ["act08-s04", "act16-s03"],
  },
  {
    id: "DEV-046",
    category: "DEVIATION",
    surface: "bins/fake-rails-rs · Transport & Chaos",
    summary:
      "Webhook delivery is plain HTTP only (HTTPS fails with clear error), RSA_SHA256 signing returns 501, SOCKET_RESET closes with HTTP 499/Connection: close instead of raw TCP RST, and dates use fixed UTC+2 Tripoli.",
    stepIds: ["act04-s02", "act04-s03", "act08-s02", "act16-s03"],
  },
  {
    id: "DEV-047",
    category: "DEVIATION",
    surface: "bins/fake-rails-rs · Statement XLSX",
    summary:
      "Fake Rails statement XLSX writer emits inline strings rather than typed numeric Excel cells (CSV and JSON exports are byte-exact).",
    stepIds: ["act04-s02", "act04-s03", "act16-s03"],
  },
  {
    id: "DEV-049",
    category: "DEVIATION",
    surface: "bins/backup-daemon-rs · Remote Tiers",
    summary:
      "S3/MinIO and SSH/rclone backup tiers fail closed with S3_NOT_CONFIGURED / SSH_VAULT_NOT_PORTED (local filesystem tiers and PGBKv2 are complete).",
    stepIds: ["act14-s01", "act16-s03"],
  },
  {
    id: "DEV-050",
    category: "DEVIATION",
    surface: "bins/backup-daemon-rs · Continuous WAL & Vault Copy",
    summary:
      "Archive push, wal-fetch, and PITR restore of partial WAL segments are ported, but continuous supervised pg_receivewal streaming and object-storage blob copy/KEK escrow are not yet ported.",
    stepIds: ["act14-s01", "act16-s03"],
  },
  {
    id: "DEV-053",
    category: "DEVIATION",
    surface: "bins/admin-edge · HTTP Relay & Parsing",
    summary:
      "Relays response bodies byte-for-byte without JSON re-serialization, parses multipart after LAN/auth limiters, uses flat query parsing (no qs brackets), and omits RateLimit-* headers.",
    stepIds: ["act16-s03"],
  },
  {
    id: "DEV-063",
    category: "DEVIATION",
    surface: "pg-ledger · Raw-SQL Posting & CAS Repair",
    summary:
      "Refuses LEDGER_RAW_SQL=false, always scopes GL account lookups by currency, generates UUIDv7 in Rust, reads shard widths per posting, and applies shard repairs via compare-and-set instead of FOR UPDATE + tail read.",
    stepIds: ["act09-s02", "act09-s03", "act16-s03"],
  },
  {
    id: "DEV-076",
    category: "DEVIATION",
    surface: "bins/core-rs · P4 Read Routes & Malformed UUIDs",
    summary:
      "Validates UUID path params up front and returns typed 404/400 instead of Prisma's 500 SERVER_ERROR; read routes currently use pools.main until replica routing is wired.",
    stepIds: ["act06-s01", "act08-s01", "act14-s03", "act16-s03"],
  },

  // ── 4 Major Deferred 501 Groups ───────────────────────────────────────────
  {
    id: "RUST-501-AI-IMPORTER",
    category: "RUST_501",
    surface: "bins/core-rs · Gateway AI Spec Importer",
    summary:
      "Gateway AI transcript download, 4-layer spec verification/simulation, and draft materialization routes answer 501 NOT_IMPLEMENTED_ROUTE in Rust (DEV-089).",
    stepIds: ["act03-s01", "act16-s03"],
  },
  {
    id: "RUST-501-APPROVAL-8",
    category: "RUST_501",
    surface: "pg-gov-exec · 8 Deferred Approval Subjects",
    summary:
      "Executing approvals for REGULATORY_REPORT, FILING_ADAPTER, REPORTING_RULE_SCHEMA_BINDING, REPORTING_RULE, REGULATORY_REPORT_SCHEMA, AML_RULE, STORAGE_LEGAL_HOLD, or GATEWAY_VERSION returns 501 APPROVAL_SUBJECT_NOT_PORTED in Rust.",
    stepIds: ["act03-s02", "act11-s02", "act12-s02", "act12-s03", "act12-s04", "act14-s02", "act16-s03"],
  },
  {
    id: "RUST-501-REG-STUDIO",
    category: "RUST_501",
    surface: "bins/core-rs · Regulatory Authoring & Custom Outputs",
    summary:
      "Regulatory Studio XSD authoring/compile/simulate routes and custom stored-template XML/XLSX/DOCX generation (/generate-output) answer 501 REGULATORY_OUTPUT_GENERATOR_NOT_PORTED in Rust (DEV-089/DEV-091).",
    stepIds: ["act12-s03", "act12-s04", "act16-s03"],
  },
  {
    id: "RUST-501-SERVER-PDF",
    category: "RUST_501",
    surface: "core-back & bins/core-rs · Report Engine SERVER_PDF",
    summary:
      "Server-side PDF rendering is unconfigured on BOTH TypeScript and Rust stacks and intentionally returns 501 SERVER_PDF_NOT_CONFIGURED (client Paged.js vector PDF is the supported renderer).",
    stepIds: ["act13-s01", "act16-s03"],
  },
];

/**
 * Master route coverage matrix across all 5 portals (admin-front, merchant-front,
 * checkout-front, fake-rails-front, companion-app).
 */
export const PORTAL_ROUTE_COVERAGE: PortalRouteCoverageItem[] = [
  // ── admin-front (Auth, Core, Commerce, Finance, Risk, Reports, System, Guide, Academy, Sandbox) ──
  { portal: "admin-front", route: "/login", screenName: "Staff Login & MFA Challenge", stepIds: ["act01-s02"] },
  { portal: "admin-front", route: "/accept-invitation", screenName: "Staff Invitation Acceptance", stepIds: ["act01-s04"] },
  { portal: "admin-front", route: "/forgot-password", screenName: "Staff Forgot Password", stepIds: ["act01-s02"] },
  { portal: "admin-front", route: "/reset-password", screenName: "Staff Reset Password", stepIds: ["act01-s02"] },
  { portal: "admin-front", route: "/dashboard", screenName: "Admin Executive Dashboard & Ctrl+K Search", stepIds: ["act01-s03"] },
  { portal: "admin-front", route: "/users", screenName: "Staff Users & RBAC Management", stepIds: ["act01-s04"] },
  { portal: "admin-front", route: "/users/:id", screenName: "Staff User Detail & Sessions", stepIds: ["act01-s04"] },
  { portal: "admin-front", route: "/settings/platform", screenName: "Platform Settings & Communications", stepIds: ["act02-s01", "act02-s02"] },
  { portal: "admin-front", route: "/settings/checkout-help", screenName: "Checkout Help Content Editor", stepIds: ["act02-s03"] },
  { portal: "admin-front", route: "/system/jobs-outbox", screenName: "Jobs, Outbox & Worker Telemetry", stepIds: ["act02-s04", "act14-s03"] },
  { portal: "admin-front", route: "/system/backups", screenName: "Backup Control & Restore Drills", stepIds: ["act14-s01"] },
  { portal: "admin-front", route: "/system/object-storage", screenName: "Shared Object Storage Vault (pgos1)", stepIds: ["act14-s02"] },
  { portal: "admin-front", route: "/gateways", screenName: "Payment Gateways Catalog", stepIds: ["act03-s01", "act03-s02"] },
  { portal: "admin-front", route: "/gateways/ai-import", screenName: "Gateway AI Spec Importer", stepIds: ["act03-s01"] },
  { portal: "admin-front", route: "/gateways/wizard/:id", screenName: "Gateway Version Flow Wizard & Simulator", stepIds: ["act03-s02"] },
  { portal: "admin-front", route: "/credential-sets", screenName: "Vault Credential Sets & Rotation", stepIds: ["act03-s03"] },
  { portal: "admin-front", route: "/rails", screenName: "Payment Rails & Customer Fields", stepIds: ["act03-s04"] },
  { portal: "admin-front", route: "/routes", screenName: "Rail Routes, Weights & Circuit Breakers", stepIds: ["act03-s04"] },
  { portal: "admin-front", route: "/join-requests", screenName: "Merchant Join Requests Queue", stepIds: ["act05-s03"] },
  { portal: "admin-front", route: "/join-requests/new", screenName: "Assisted Staff Join Request", stepIds: ["act05-s03"] },
  { portal: "admin-front", route: "/join-requests/:id", screenName: "Join Request Review & 4-Eyes Activation", stepIds: ["act05-s03"] },
  { portal: "admin-front", route: "/kyb", screenName: "KYB Verification & Revalidation Queue", stepIds: ["act05-s04"] },
  { portal: "admin-front", route: "/kyb/:id", screenName: "KYB Document Detail & AV Verdict", stepIds: ["act05-s04"] },
  { portal: "admin-front", route: "/merchants", screenName: "Merchants Directory", stepIds: ["act06-s04"] },
  { portal: "admin-front", route: "/merchants/:id", screenName: "Merchant 360 Detail & Lifecycle Actions", stepIds: ["act06-s04"] },
  { portal: "admin-front", route: "/wallets", screenName: "Platform & Merchant Wallets", stepIds: ["act06-s04", "act09-s02"] },
  { portal: "admin-front", route: "/wallets/:id", screenName: "Wallet Detail & GL Shards", stepIds: ["act06-s04", "act09-s02"] },
  { portal: "admin-front", route: "/applications", screenName: "Merchant Applications Overview", stepIds: ["act06-s04"] },
  { portal: "admin-front", route: "/transactions", screenName: "Transactions & Attempt Inspector", stepIds: ["act08-s01"] },
  { portal: "admin-front", route: "/operator-cases", screenName: "Operator Cases Queue & Bulk Inquiry", stepIds: ["act08-s03", "act08-s04", "act14-s03"] },
  { portal: "admin-front", route: "/operator-cases/inquiries", screenName: "Gateway Inquiry Schedules Monitor", stepIds: ["act08-s03"] },
  { portal: "admin-front", route: "/operator-cases/:id", screenName: "Operator Case Detail & Manual Resolution", stepIds: ["act08-s03"] },
  { portal: "admin-front", route: "/finance/pricing", screenName: "Commission Profiles & Fee Tiers", stepIds: ["act09-s01"] },
  { portal: "admin-front", route: "/finance/profitability", screenName: "Platform & Rail Profitability", stepIds: ["act09-s01"] },
  { portal: "admin-front", route: "/finance/liquidity", screenName: "Liquidity & Clearing Exposure", stepIds: ["act09-s01"] },
  { portal: "admin-front", route: "/finance/journal-entries", screenName: "Double-Entry Journal Explorer", stepIds: ["act09-s02"] },
  { portal: "admin-front", route: "/finance/invariant", screenName: "Ledger Invariant, Checkpoints & Shard Repair", stepIds: ["act09-s03"] },
  { portal: "admin-front", route: "/reconciliation", screenName: "Statement Reconciliation & Settlement Sweeps", stepIds: ["act09-s04"] },
  { portal: "admin-front", route: "/cashouts", screenName: "Admin Cash-Out Processing & Payouts", stepIds: ["act10-s02"] },
  { portal: "admin-front", route: "/adjustments", screenName: "Manual Adjustments & Refunds", stepIds: ["act10-s03"] },
  { portal: "admin-front", route: "/disputes", screenName: "Disputes & Chargeback Reserves", stepIds: ["act10-s04"] },
  { portal: "admin-front", route: "/approvals", screenName: "Four-Eyes Approvals & Emergency Ratification", stepIds: ["act11-s01", "act11-s02", "act11-s03"] },
  { portal: "admin-front", route: "/audit-logs", screenName: "Immutable Audit Logs & Chain Verification", stepIds: ["act11-s04"] },
  { portal: "admin-front", route: "/aml/screenings", screenName: "AML Watchlist Screenings & Dispositions", stepIds: ["act12-s01"] },
  { portal: "admin-front", route: "/aml/cases", screenName: "Confidential AML Cases Queue", stepIds: ["act12-s02"] },
  { portal: "admin-front", route: "/aml/rules", screenName: "AML Monitoring Rules Engine", stepIds: ["act12-s02"] },
  { portal: "admin-front", route: "/aml/reporting-studio", screenName: "Regulatory Reporting Schema & Template Studio", stepIds: ["act12-s03"] },
  { portal: "admin-front", route: "/aml/reports", screenName: "CBL / FIU Regulatory Reports Queue", stepIds: ["act12-s04"] },
  { portal: "admin-front", route: "/incidents", screenName: "Operational Incidents & CBL Notices", stepIds: ["act12-s04"] },
  { portal: "admin-front", route: "/filing-adapters", screenName: "Regulatory Filing Adapters", stepIds: ["act12-s04"] },
  { portal: "admin-front", route: "/reports/catalog", screenName: "Dynamic Report Catalog & A4 Paged.js Runner", stepIds: ["act13-s01"] },
  { portal: "admin-front", route: "/reports/studio", screenName: "Admin Report Studio (5-Layer Verify & AML Bypass)", stepIds: ["act13-s02"] },
  { portal: "admin-front", route: "/reports/chrome", screenName: "Institutional Chrome Studio (Header/Footer)", stepIds: ["act13-s03"] },
  { portal: "admin-front", route: "/reports/needs-migration", screenName: "Reports Needs-Migration Queue", stepIds: ["act13-s03"] },
  { portal: "admin-front", route: "/reports/chrome/needs-migration", screenName: "Chrome Needs-Migration Queue", stepIds: ["act13-s03"] },
  { portal: "admin-front", route: "/reports/merchant-reports", screenName: "Merchant Report Studio Oversight", stepIds: ["act13-s03"] },
  { portal: "admin-front", route: "/guide", screenName: "Admin Interactive Guide v2 Home (14 Books)", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/guide/book/:bookId", screenName: "Guide Book Reader", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/guide/a/:articleId", screenName: "Guide Article Reader (137 Articles)", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/guide/glossary/:slug?", screenName: "Interactive Glossary (154 Terms)", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/guide/playbook/:id?", screenName: "Operational Playbooks (32 Situations)", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/guide/cards/:id?", screenName: "Safeguard Cards Library (25 Cards)", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/guide/edge-cases", screenName: "Edge Cases Encyclopedia (140 Cases A–I)", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/guide/tools/:tool?", screenName: "5 Interactive decimal.js Simulators", stepIds: ["act15-s01"] },
  { portal: "admin-front", route: "/academy", screenName: "Employee Academy Home", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/tracks", screenName: "Academy Tracks & Progress (8 Tracks)", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/track/:trackId", screenName: "Academy Track Detail", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/module/:moduleId", screenName: "Academy Module Detail (11 Modules)", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/lesson/:lessonId", screenName: "Academy Lesson & Checks (51 Lessons)", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/lab/:labId", screenName: "Browser-Graded Interactive Lab (16 Labs)", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/exam/:examId", screenName: "Server-Graded Certification Exam (8 Exams)", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/help", screenName: "Academy Staging Drills (11 Drills)", stepIds: ["act15-s02"] },
  { portal: "admin-front", route: "/academy/certificate/:badgeId", screenName: "Printable Formal Staff Certificate", stepIds: ["act15-s03"] },
  { portal: "admin-front", route: "/academy/team", screenName: "SECURITY_ADMIN Team Governance & Revocation", stepIds: ["act15-s03"] },
  { portal: "admin-front", route: "/sandbox/overview", screenName: "Admin Sandbox Plane Overview", stepIds: ["act04-s01"] },
  { portal: "admin-front", route: "/sandbox/merchants", screenName: "Admin Sandbox Merchants & Seeding", stepIds: ["act04-s01"] },
  { portal: "admin-front", route: "/sandbox/merchants/:id", screenName: "Admin Sandbox Merchant Detail", stepIds: ["act04-s01"] },
  { portal: "admin-front", route: "/sandbox/fake-rails", screenName: "Admin Embedded Fake Rails Control", stepIds: ["act04-s02"] },
  { portal: "admin-front", route: "/sandbox/mirror/*", screenName: "Admin Sandbox Mirror Suite (34 Mirror Routes)", stepIds: ["act04-s04"] },

  // ── merchant-front (Public Auth, Live Portal, Sandbox Studio, Sandbox Mirror, Reports, Guide) ──
  { portal: "merchant-front", route: "/", screenName: "Merchant Public Landing Page", stepIds: ["act05-s01"] },
  { portal: "merchant-front", route: "/login", screenName: "Merchant Login & MFA", stepIds: ["act05-s01"] },
  { portal: "merchant-front", route: "/register", screenName: "Merchant Self-Registration", stepIds: ["act05-s01"] },
  { portal: "merchant-front", route: "/verify-email", screenName: "Merchant Email Verification", stepIds: ["act05-s01"] },
  { portal: "merchant-front", route: "/forgot-password", screenName: "Merchant Forgot Password", stepIds: ["act05-s01"] },
  { portal: "merchant-front", route: "/reset-password", screenName: "Merchant Reset Password", stepIds: ["act05-s01"] },
  { portal: "merchant-front", route: "/auth/google/finish", screenName: "Merchant Google OAuth Callback", stepIds: ["act05-s01"] },
  { portal: "merchant-front", route: "/portal/dashboard", screenName: "Merchant Executive Dashboard", stepIds: ["act06-s01"] },
  { portal: "merchant-front", route: "/portal/onboarding", screenName: "Merchant 5-Step KYB Onboarding Wizard", stepIds: ["act05-s02"] },
  { portal: "merchant-front", route: "/portal/wallets", screenName: "Merchant Wallets & Balances", stepIds: ["act06-s01"] },
  { portal: "merchant-front", route: "/portal/statements", screenName: "Merchant Statements & Ledger Export", stepIds: ["act10-s01"] },
  { portal: "merchant-front", route: "/portal/applications", screenName: "Merchant Applications Management", stepIds: ["act06-s01"] },
  { portal: "merchant-front", route: "/portal/links", screenName: "Merchant Payment Links Builder", stepIds: ["act07-s01"] },
  { portal: "merchant-front", route: "/portal/pos", screenName: "Merchant POS Terminals Management", stepIds: ["act07-s01"] },
  { portal: "merchant-front", route: "/portal/pos/screen/:code", screenName: "Live POS Customer Display (SSE)", stepIds: ["act07-s01"] },
  { portal: "merchant-front", route: "/portal/payments", screenName: "Merchant Payments & Refund Requests", stepIds: ["act07-s01", "act10-s03"] },
  { portal: "merchant-front", route: "/portal/disputes", screenName: "Merchant Dispute Evidence & Response", stepIds: ["act10-s04"] },
  { portal: "merchant-front", route: "/portal/cashouts", screenName: "Merchant Cash-Out Requests", stepIds: ["act10-s01"] },
  { portal: "merchant-front", route: "/portal/developers/tokens", screenName: "Merchant API Keys & IP Allowlist", stepIds: ["act06-s02"] },
  { portal: "merchant-front", route: "/portal/developers/webhooks", screenName: "Merchant Webhooks & Delivery Logs", stepIds: ["act06-s02"] },
  { portal: "merchant-front", route: "/portal/credentials", screenName: "Merchant-Owned Gateway Credentials", stepIds: ["act06-s02"] },
  { portal: "merchant-front", route: "/portal/team", screenName: "Merchant Team Members & Roles", stepIds: ["act06-s02"] },
  { portal: "merchant-front", route: "/portal/reports", screenName: "Merchant Report Catalog & Runner", stepIds: ["act13-s04"] },
  { portal: "merchant-front", route: "/portal/reports/studio", screenName: "Merchant Report Studio (6-Model Sandbox)", stepIds: ["act13-s04"] },
  { portal: "merchant-front", route: "/portal/reports/chrome", screenName: "Merchant Chrome Templates", stepIds: ["act13-s04"] },
  { portal: "merchant-front", route: "/portal/reports/needs-migration", screenName: "Merchant Reports Needs-Migration", stepIds: ["act13-s04"] },
  { portal: "merchant-front", route: "/portal/reports/chrome/needs-migration", screenName: "Merchant Chrome Needs-Migration", stepIds: ["act13-s04"] },
  { portal: "merchant-front", route: "/portal/guide", screenName: "Merchant Guide (First-5 & M-01..M-10)", stepIds: ["act15-s04"] },
  { portal: "merchant-front", route: "/portal/guide/developers", screenName: "Merchant Developer Studio (D-01..D-05)", stepIds: ["act15-s04"] },
  { portal: "merchant-front", route: "/portal/sandbox/overview", screenName: "Merchant Sandbox Studio Overview", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/wallets", screenName: "Merchant Sandbox Wallets", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/wallets/:id", screenName: "Merchant Sandbox Wallet Detail", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/applications", screenName: "Merchant Sandbox Applications", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/applications/:id", screenName: "Merchant Sandbox Application Detail", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/links", screenName: "Merchant Sandbox Links", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/links/:id", screenName: "Merchant Sandbox Link Detail", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/payments", screenName: "Merchant Sandbox Payments", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/payments/:id", screenName: "Merchant Sandbox Payment Detail", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/accounts", screenName: "Merchant Sandbox Test Accounts", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/tokens", screenName: "Merchant Sandbox API Tokens", stepIds: ["act06-s03"] },
  { portal: "merchant-front", route: "/portal/sandbox/mirror/*", screenName: "Merchant Sandbox Mirror Suite (14 Mirror Routes)", stepIds: ["act06-s03"] },

  // ── checkout-front (4 routes) ─────────────────────────────────────────────
  { portal: "checkout-front", route: "/", screenName: "Checkout Landing / Health Fallback", stepIds: ["act07-s02"] },
  { portal: "checkout-front", route: "/pay/:linkKey", screenName: "Hosted Checkout Experience (All 9 Modes + Sandbox Inspector)", stepIds: ["act07-s02", "act07-s03", "act07-s04"] },
  { portal: "checkout-front", route: "/verify/certificate/:publicId", screenName: "Public Unauthenticated Certificate Verifier", stepIds: ["act15-s03"] },
  { portal: "checkout-front", route: "/:pathMatch(.*)*", screenName: "Checkout Not-Found Guard (BUG-08 Watch)", stepIds: ["act07-s02"] },

  // ── fake-rails-front (7 routes) ───────────────────────────────────────────
  { portal: "fake-rails-front", route: "/login", screenName: "Fake Rails Tester Portal Login", stepIds: ["act04-s03"] },
  { portal: "fake-rails-front", route: "/dashboard", screenName: "Fake Rails Emulator Dashboard & SSE Stream", stepIds: ["act04-s03"] },
  { portal: "fake-rails-front", route: "/transactions", screenName: "Fake Rails Simulated Transactions & Webhooks", stepIds: ["act04-s03"] },
  { portal: "fake-rails-front", route: "/chaos-matrix", screenName: "Fake Rails Chaos Matrix & Fault Injection", stepIds: ["act04-s03", "act08-s02"] },
  { portal: "fake-rails-front", route: "/statements", screenName: "Fake Rails Settlement & Statement Generator", stepIds: ["act04-s03", "act09-s04"] },
  { portal: "fake-rails-front", route: "/hosted/redirect/:sessionId", screenName: "Fake Rails Hosted 3DS / Redirect Page", stepIds: ["act07-s03"] },
  { portal: "fake-rails-front", route: "/hosted/widget-frame", screenName: "Fake Rails Embedded Widget Frame", stepIds: ["act07-s03"] },

  // ── companion-app (6 route groups) ────────────────────────────────────────
  { portal: "companion-app", route: "/today", screenName: "Companion Today & Daily Learning Feed", stepIds: ["act15-s04"] },
  { portal: "companion-app", route: "/guide", screenName: "Offline Guide (Books, Glossary, Cards, Playbooks, Tools)", stepIds: ["act15-s04"] },
  { portal: "companion-app", route: "/academy", screenName: "Offline Academy (Tracks, Modules, Lessons, Labs)", stepIds: ["act15-s04"] },
  { portal: "companion-app", route: "/academy/practice-exam", screenName: "Offline Practice Exam (Zero Official Bank Leak)", stepIds: ["act15-s04"] },
  { portal: "companion-app", route: "/search", screenName: "Offline Full-Text Guide & Glossary Search", stepIds: ["act15-s04"] },
  { portal: "companion-app", route: "/settings", screenName: "Offline Bundle Status & Ed25519 OTA Updates", stepIds: ["act15-s04"] },
];

/**
 * All 25 canonical Data Lab actions wired into server/dataControl.ts.
 */
export const DATA_LAB_ACTIONS: DataLabAction[] = [
  // ── CLI_SEEDER (5) ────────────────────────────────────────────────────────
  {
    id: "cli-dev-users",
    category: "CLI_SEEDER",
    title: "Seed Dev Admin & Merchant Persona Users",
    description:
      "Creates deterministic local development admin staff (Super Admin, Maker, Checker, Compliance, Finance) and merchant test users.",
    targetPlane: "BOTH",
    riskLevel: "SAFE",
    appendOnlyNote: "Idempotent upsert; never deletes ledger or audit records.",
    relatedActIds: ["act-01", "act-05", "act-11"],
    previewCommands: ["cd core-back && bun ./scripts/create-dev-users.ts"],
  },
  {
    id: "cli-db-seed",
    category: "CLI_SEEDER",
    title: "Run Core Base Prisma Seed",
    description:
      "Seeds canonical platform GL accounts, commission defaults, CBL regulatory baseline schemas, institutional report chrome, notification templates, and platform settings.",
    targetPlane: "BOTH",
    riskLevel: "SAFE",
    appendOnlyNote: "Idempotent baseline seed; preserves append-only financial tables.",
    relatedActIds: ["act-01", "act-02", "act-09", "act-12", "act-13"],
    previewCommands: ["cd core-back && bun ./prisma/seed.ts"],
  },
  {
    id: "cli-seed-fake-rails",
    category: "CLI_SEEDER",
    title: "Seed Fake Payment Rails Gateways & Routes",
    description:
      "Seeds all 20 Fake Payment Rails gateway versions, flows, routes, webhook channels, and test credential sets in core-back.",
    targetPlane: "BOTH",
    riskLevel: "SAFE",
    appendOnlyNote: "Idempotent catalog seed targeting test/sandbox Fake Rails hosts only.",
    relatedActIds: ["act-03", "act-04", "act-07", "act-14"],
    previewCommands: ["cd core-back && bun ./prisma/seedFakeRails.ts"],
  },
  {
    id: "cli-seed-case-showcase",
    category: "CLI_SEEDER",
    title: "Seed Operator Case Showcase Dataset",
    description:
      "Generates curated UNKNOWN, CONFLICT, late-success, and reconciliation-mismatch operator cases for Act 8 & Act 14 UAT walkthroughs.",
    targetPlane: "SANDBOX",
    riskLevel: "SAFE",
    appendOnlyNote: "Appends showcase fixtures without modifying existing ledger entries.",
    relatedActIds: ["act-08", "act-14"],
    previewCommands: ["cd core-back && bun ./scripts/seedOperatorCaseShowcase.ts"],
  },
  {
    id: "cli-seed-synthetic-compact",
    category: "CLI_SEEDER",
    title: "Run Multi-Year Synthetic Seeder (COMPACT)",
    description:
      "Runs all 9 chronological generators (65 merchants, 8,500 links, 15,000 attempts, 3.5 years) through the 5-layer SeederSafetyGate with postSeedAudit (0.0000 drift).",
    targetPlane: "SANDBOX",
    riskLevel: "MODERATE",
    appendOnlyNote:
      "Guarded by 5-layer SeederSafetyGate and platform_settings idempotency marker; writes synthetic history only on test servers.",
    relatedActIds: ["act-09", "act-12", "act-13", "act-14"],
    previewCommands: [
      "cd core-back && SYNTHETIC_SEED_PROFILE=COMPACT bun ./prisma/syntheticSeeder/index.ts",
    ],
    params: [
      {
        name: "profile",
        label: "Volume Profile",
        type: "select",
        defaultValue: "COMPACT",
        options: ["COMPACT", "STANDARD", "STRESS"],
      },
      {
        name: "seed",
        label: "Seed Key",
        type: "text",
        defaultValue: "uat-studio-compact-v1",
        placeholder: "uat-studio-compact-v1",
      },
      {
        name: "months",
        label: "History Span (Months)",
        type: "text",
        defaultValue: "42",
        placeholder: "42",
      },
    ],
  },

  // ── VERIFICATION_GATE (6) ─────────────────────────────────────────────────
  {
    id: "cli-verify-transcripts",
    category: "VERIFICATION_GATE",
    title: "Verify 31 Report & Chrome Transcript Artefacts",
    description:
      "Checks byte-for-byte parity between TypeScript and Rust report/chrome transcripts, schema catalogs, and all 6 migration prompt fixtures.",
    targetPlane: "LOCAL_CLI",
    riskLevel: "SAFE",
    appendOnlyNote: "Read-only verification command (--check); modifies zero files or DB rows.",
    relatedActIds: ["act-13", "act-16"],
    previewCommands: ["bun backend-rs/tools/report-transcripts/gen.ts --check"],
  },
  {
    id: "cli-verify-route-inventory",
    category: "VERIFICATION_GATE",
    title: "Verify 610 Core + 544 Edge Route Inventory",
    description:
      "Validates TS-vs-Rust route inventory parity (610 unique core routes, 544 edge routes, 605 error groups, 8 env schemas).",
    targetPlane: "LOCAL_CLI",
    riskLevel: "SAFE",
    appendOnlyNote: "Read-only verification command (--check); modifies zero files or DB rows.",
    relatedActIds: ["act-01", "act-16"],
    previewCommands: ["bun backend-rs/tools/route-inventory/index.ts --check"],
  },
  {
    id: "cli-verify-golden",
    category: "VERIFICATION_GATE",
    title: "Verify All 148 TS-vs-Rust Golden Vectors",
    description:
      "Runs all 8 cryptographic/money/framing golden vector suites: fnv-shares, money-decimal, js-key-order, js-dates, vault, webhooks, canonical, pgos1.",
    targetPlane: "LOCAL_CLI",
    riskLevel: "SAFE",
    appendOnlyNote: "Read-only golden vector check; modifies zero files or DB rows.",
    relatedActIds: ["act-09", "act-14", "act-16"],
    previewCommands: ["bun backend-rs/tools/golden/check.ts"],
  },
  {
    id: "cli-verify-codegen",
    category: "VERIFICATION_GATE",
    title: "Verify Rust Codegen (123 Models / 131 Enums)",
    description:
      "Confirms generated Rust Prisma models, quoted sqlx enums, metadata, and report catalog match core-back/prisma/schema.prisma.",
    targetPlane: "LOCAL_CLI",
    riskLevel: "SAFE",
    appendOnlyNote: "Read-only verification command (--check); modifies zero files or DB rows.",
    relatedActIds: ["act-16"],
    previewCommands: ["bun backend-rs/tools/codegen/gen.ts --check"],
  },
  {
    id: "cli-verify-companion",
    category: "VERIFICATION_GATE",
    title: "Verify Companion App Snapshot & Zero Exam Leak",
    description:
      "Runs companion-app content:check confirming canonical Guide/Academy snapshot SHA-256 parity and zero leakage of the 224-question official exam bank.",
    targetPlane: "LOCAL_CLI",
    riskLevel: "SAFE",
    appendOnlyNote: "Read-only verification command; modifies zero files or DB rows.",
    relatedActIds: ["act-15"],
    previewCommands: ["cd companion-app && bun run content:check"],
  },
  {
    id: "cli-parity-replay",
    category: "VERIFICATION_GATE",
    title: "Run TS-vs-Rust HTTP & DB Parity Replay",
    description:
      "Executes normalized side-by-side HTTP journeys and dual-DB semantic diffs (gl_account_shards, journal_totals, outbox_events).",
    targetPlane: "LOCAL_CLI",
    riskLevel: "SAFE",
    appendOnlyNote: "Runs against ephemeral/sandbox parity targets; never targets production.",
    relatedActIds: ["act-16"],
    previewCommands: ["bun backend-rs/tools/parity/replay.ts"],
  },

  // ── SANDBOX_API (4) ───────────────────────────────────────────────────────
  {
    id: "sbx-seed-demo",
    category: "SANDBOX_API",
    title: "Seed Sandbox Demo Merchant Fixtures",
    description:
      "Calls the Sandbox API to provision a ready-to-test demo merchant with wallet, application, payment link, and test credentials.",
    targetPlane: "SANDBOX",
    riskLevel: "SAFE",
    appendOnlyNote: "Scoped exclusively to the SANDBOX execution plane.",
    relatedActIds: ["act-04", "act-06", "act-07"],
    previewCommands: ["POST /api/v1/sandbox/merchants/:merchantId/seed-demo"],
    params: [
      {
        name: "merchantId",
        label: "Merchant ID",
        type: "text",
        defaultValue: "demo-merchant",
        placeholder: "UUID or demo-merchant",
      },
      {
        name: "bearerToken",
        label: "Admin/Merchant Bearer Token",
        type: "text",
        placeholder: "Paste JWT bearer token",
      },
    ],
  },
  {
    id: "sbx-seed-history",
    category: "SANDBOX_API",
    title: "Seed Sandbox Multi-Day Transaction History",
    description:
      "Populates realistic multi-day payment attempts, ledger entries, and webhook deliveries for a sandbox merchant.",
    targetPlane: "SANDBOX",
    riskLevel: "SAFE",
    appendOnlyNote: "Appends synthetic sandbox history; never touches LIVE data.",
    relatedActIds: ["act-04", "act-06", "act-09"],
    previewCommands: ["POST /api/v1/sandbox/merchants/:merchantId/seed-history"],
    params: [
      {
        name: "merchantId",
        label: "Merchant ID",
        type: "text",
        defaultValue: "demo-merchant",
        placeholder: "UUID or demo-merchant",
      },
      {
        name: "days",
        label: "Days of History",
        type: "text",
        defaultValue: "14",
        placeholder: "14",
      },
      {
        name: "bearerToken",
        label: "Admin/Merchant Bearer Token",
        type: "text",
        placeholder: "Paste JWT bearer token",
      },
    ],
  },
  {
    id: "sbx-reset-merchant",
    category: "SANDBOX_API",
    title: "Reset Single Merchant Sandbox Data",
    description:
      "Resets only the selected merchant's sandbox payment links, attempts, webhooks, and sandbox wallet balances via the sanctioned Sandbox API.",
    targetPlane: "SANDBOX",
    riskLevel: "MODERATE",
    requiresConfirmPhrase: "RESET SANDBOX MERCHANT",
    appendOnlyNote:
      "Scoped strictly to one merchant in SANDBOX plane; uses API reset semantics without bypassing LIVE append-only triggers.",
    relatedActIds: ["act-04", "act-06"],
    previewCommands: ["POST /api/v1/sandbox/merchants/:merchantId/reset"],
    params: [
      {
        name: "merchantId",
        label: "Merchant ID",
        type: "text",
        defaultValue: "demo-merchant",
        placeholder: "UUID or demo-merchant",
      },
      {
        name: "bearerToken",
        label: "Admin/Merchant Bearer Token",
        type: "text",
        placeholder: "Paste JWT bearer token",
      },
    ],
  },
  {
    id: "sbx-reset-global",
    category: "SANDBOX_API",
    title: "Reset Global Sandbox Environment",
    description:
      "Wipes and re-initializes the entire SANDBOX plane across all sandbox merchants while leaving LIVE plane completely untouched.",
    targetPlane: "SANDBOX",
    riskLevel: "DESTRUCTIVE",
    requiresConfirmPhrase: "RESET GLOBAL SANDBOX",
    appendOnlyNote:
      "Affects SANDBOX database/plane only; LIVE ledger and audit tables are completely isolated.",
    relatedActIds: ["act-04", "act-06"],
    previewCommands: ["POST /api/v1/sandbox/reset-global"],
    params: [
      {
        name: "bearerToken",
        label: "Admin Bearer Token",
        type: "text",
        placeholder: "Paste Super Admin JWT bearer token",
      },
    ],
  },

  // ── FAKE_RAILS (4) ────────────────────────────────────────────────────────
  {
    id: "fr-reset-accounts",
    category: "FAKE_RAILS",
    title: "Reset Fake Rails Simulated Customer Accounts",
    description:
      "Restores all simulated customer wallet/card balances and clears active authorization holds in fake-rails-back.",
    targetPlane: "FAKE_RAILS",
    riskLevel: "MODERATE",
    appendOnlyNote: "Operates solely on Fake Rails SQLite emulator state (:4104).",
    relatedActIds: ["act-04", "act-07", "act-08"],
    previewCommands: ["POST http://127.0.0.1:4104/portal-api/accounts/reset"],
    params: [
      {
        name: "fakeRailsToken",
        label: "Fake Rails Control Token",
        type: "text",
        placeholder: "Optional (defaults to env FAKE_RAILS_CONTROL_TOKEN)",
      },
    ],
  },
  {
    id: "fr-chaos-preset",
    category: "FAKE_RAILS",
    title: "Apply Fake Rails Chaos Matrix Preset",
    description:
      "Injects deterministic chaos profiles (healthy, timeout, decline, slow-webhook, unknown-drift, duplicate-callback) globally or for a single rail.",
    targetPlane: "FAKE_RAILS",
    riskLevel: "SAFE",
    appendOnlyNote: "Modifies in-memory/SQLite Fake Rails chaos rules only; zero DB impact on core-back.",
    relatedActIds: ["act-04", "act-08"],
    previewCommands: ["POST http://127.0.0.1:4104/portal-api/chaos"],
    params: [
      {
        name: "preset",
        label: "Chaos Preset",
        type: "select",
        defaultValue: "healthy",
        options: [
          "healthy",
          "timeout",
          "decline",
          "slow-webhook",
          "unknown-drift",
          "duplicate-callback",
        ],
      },
      {
        name: "railCode",
        label: "Target Rail Code (blank = global)",
        type: "text",
        defaultValue: "MDF",
        placeholder: "MDF, SADAD, TADAWUL, LY_PAY...",
      },
      {
        name: "fakeRailsToken",
        label: "Fake Rails Control Token",
        type: "text",
        placeholder: "Optional (defaults to env FAKE_RAILS_CONTROL_TOKEN)",
      },
    ],
  },
  {
    id: "fr-generate-statement",
    category: "FAKE_RAILS",
    title: "Generate Fake Rails Clearing Statement",
    description:
      "Generates a downloadable CSV/JSON/XLSX clearing statement from settled Fake Rails transactions for Act 9 Reconciliation testing.",
    targetPlane: "FAKE_RAILS",
    riskLevel: "SAFE",
    appendOnlyNote: "Read-and-snapshot clearing statement generation inside Fake Rails emulator.",
    relatedActIds: ["act-04", "act-09"],
    previewCommands: ["POST http://127.0.0.1:4104/portal-api/clearing/generate-statement"],
    params: [
      {
        name: "railCode",
        label: "Rail Code",
        type: "text",
        defaultValue: "MDF",
        placeholder: "MDF",
      },
      {
        name: "currency",
        label: "Currency",
        type: "select",
        defaultValue: "LYD",
        options: ["LYD", "USD", "EUR"],
      },
    ],
  },
  {
    id: "fr-settle-clearing",
    category: "FAKE_RAILS",
    title: "Settle Pending Fake Rails Clearing Batch",
    description:
      "Transitions captured Fake Rails transactions into settled clearing batches so statement generation and reconciliation sweeps match.",
    targetPlane: "FAKE_RAILS",
    riskLevel: "SAFE",
    appendOnlyNote: "Advances simulated clearing state inside Fake Rails emulator only.",
    relatedActIds: ["act-04", "act-09"],
    previewCommands: ["POST http://127.0.0.1:4104/portal-api/clearing/settle"],
    params: [
      {
        name: "railCode",
        label: "Rail Code (optional)",
        type: "text",
        defaultValue: "MDF",
        placeholder: "MDF",
      },
    ],
  },

  // ── PG_SCOPED_RESET (6) ───────────────────────────────────────────────────
  {
    id: "pg-reset-onboarding",
    category: "PG_SCOPED_RESET",
    title: "Scoped Reset: Onboarding Drafts & KYB Revalidations",
    description:
      "Clears non-finalized onboarding join_requests, beneficial_owners, and kyb_revalidation_requests for a clean Act 5 re-run.",
    targetPlane: "SANDBOX",
    riskLevel: "MODERATE",
    requiresConfirmPhrase: "RESET ONBOARDING",
    appendOnlyNote:
      "Never touches append-only ledger (journal_entries/journal_lines), audit_log, or storage_objects/storage_object_locks.",
    relatedActIds: ["act-05"],
    previewCommands: [
      "SQL scoped delete on sandbox DB: join_requests (DRAFT/REJECTED), kyb_revalidation_requests",
    ],
    params: [
      {
        name: "merchantId",
        label: "Optional Merchant ID scope",
        type: "text",
        placeholder: "Leave blank for all sandbox drafts",
      },
      {
        name: "databaseUrl",
        label: "Sandbox DATABASE_URL (optional)",
        type: "text",
        placeholder: "Defaults to UAT_SANDBOX_DATABASE_URL",
      },
    ],
  },
  {
    id: "pg-reset-links-pos",
    category: "PG_SCOPED_RESET",
    title: "Scoped Reset: Payment Links & POS Sessions",
    description:
      "Clears draft/unused payment_links, pos_screens, and attempt_groups that have zero posted journal entries for a clean Act 7 re-run.",
    targetPlane: "SANDBOX",
    riskLevel: "MODERATE",
    requiresConfirmPhrase: "RESET LINKS POS",
    appendOnlyNote:
      "Strictly skips any attempt linked to a journal_entry; append-only ledger and audit_log remain untouched.",
    relatedActIds: ["act-06", "act-07"],
    previewCommands: [
      "SQL scoped delete on sandbox DB: unused payment_links, pos_screens, unposted attempt_groups",
    ],
    params: [
      {
        name: "merchantId",
        label: "Optional Merchant ID scope",
        type: "text",
        placeholder: "Leave blank for all sandbox links/POS",
      },
      {
        name: "databaseUrl",
        label: "Sandbox DATABASE_URL (optional)",
        type: "text",
        placeholder: "Defaults to UAT_SANDBOX_DATABASE_URL",
      },
    ],
  },
  {
    id: "pg-reset-webhooks-notifs",
    category: "PG_SCOPED_RESET",
    title: "Scoped Reset: Webhook Deliveries & Notification Outbox",
    description:
      "Clears merchant webhook delivery logs, queued notifications, and processed inbound_events in sandbox for clean Act 2 / Act 6 / Act 8 retries.",
    targetPlane: "SANDBOX",
    riskLevel: "MODERATE",
    requiresConfirmPhrase: "RESET WEBHOOKS NOTIFS",
    appendOnlyNote:
      "Deletes only operational delivery queues; never touches ledger, audit_log, or storage_objects.",
    relatedActIds: ["act-02", "act-06", "act-08"],
    previewCommands: [
      "SQL scoped delete on sandbox DB: merchant_webhook_deliveries, notifications, inbound_events",
    ],
    params: [
      {
        name: "merchantId",
        label: "Optional Merchant ID scope",
        type: "text",
        placeholder: "Leave blank for all sandbox deliveries",
      },
      {
        name: "databaseUrl",
        label: "Sandbox DATABASE_URL (optional)",
        type: "text",
        placeholder: "Defaults to UAT_SANDBOX_DATABASE_URL",
      },
    ],
  },
  {
    id: "pg-reset-jobs-inquiries",
    category: "PG_SCOPED_RESET",
    title: "Scoped Reset: Background Jobs & Inquiry Schedules",
    description:
      "Clears completed/failed background_jobs, gateway_inquiry_schedules, and deadline_stages in sandbox for clean worker replay.",
    targetPlane: "SANDBOX",
    riskLevel: "MODERATE",
    requiresConfirmPhrase: "RESET JOBS INQUIRIES",
    appendOnlyNote:
      "Operational queue tables only; never touches ledger, audit_log, or storage_object_locks.",
    relatedActIds: ["act-02", "act-08", "act-09"],
    previewCommands: [
      "SQL scoped delete on sandbox DB: background_jobs, gateway_inquiry_schedules, deadline_stages",
    ],
    params: [
      {
        name: "databaseUrl",
        label: "Sandbox DATABASE_URL (optional)",
        type: "text",
        placeholder: "Defaults to UAT_SANDBOX_DATABASE_URL",
      },
    ],
  },
  {
    id: "pg-reset-academy-progress",
    category: "PG_SCOPED_RESET",
    title: "Scoped Reset: Academy Progress, Exams & Certificates",
    description:
      "Resets Employee Academy user progress revisions, exam attempt cooldowns, and test certificates so Act 15 certification journeys can be replayed cleanly.",
    targetPlane: "SANDBOX",
    riskLevel: "MODERATE",
    requiresConfirmPhrase: "RESET ACADEMY PROGRESS",
    appendOnlyNote:
      "Touches only academy_* tables; financial ledger, compliance records, and audit_log remain untouched.",
    relatedActIds: ["act-15"],
    previewCommands: [
      "SQL scoped delete on sandbox DB: academy_exam_attempts, academy_certificates, academy_user_progress",
    ],
    params: [
      {
        name: "userId",
        label: "Optional User ID scope",
        type: "text",
        placeholder: "Leave blank to reset all test learners",
      },
      {
        name: "databaseUrl",
        label: "Sandbox DATABASE_URL (optional)",
        type: "text",
        placeholder: "Defaults to UAT_SANDBOX_DATABASE_URL",
      },
    ],
  },
  {
    id: "pg-reset-full-sandbox-db",
    category: "PG_SCOPED_RESET",
    title: "Full Sandbox Database Rebuild (prepare-databases.sh)",
    description:
      "Drops and recreates the dedicated local sandbox PostgreSQL 18 database, runs all Prisma migrations, and re-applies canonical triggers from scratch.",
    targetPlane: "SANDBOX",
    riskLevel: "DESTRUCTIVE",
    requiresConfirmPhrase: "REBUILD FULL SANDBOX DB",
    appendOnlyNote:
      "Destructive rebuild of local development/sandbox databases only; refuses LIVE plane unless explicitly overridden.",
    relatedActIds: ["act-01", "act-04", "act-14", "act-16"],
    previewCommands: ["cd core-back && bash ./scripts/prepare-databases.sh"],
    params: [
      {
        name: "runScript",
        label: "Execute prepare-databases.sh",
        type: "select",
        defaultValue: "true",
        options: ["true", "false"],
      },
    ],
  },
];
