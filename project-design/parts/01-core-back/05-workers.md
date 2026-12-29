---
id: core.workers
title: Background Workers and Outboxes
status: implemented
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - backend-rs/crates/pg-workers/src/**
  - backend-rs/bins/core-rs/src/worker_runtime.rs
  - backend-rs/bins/core-rs/src/worker_ports/**
  - backend-rs/bins/core-rs/src/worker_ports/scenario_poster.rs
  - backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs
  - backend-rs/crates/pg-domain-recon/src/**
  - backend-rs/bins/core-rs/src/workers.rs
  - backend-rs/crates/pg-db/src/**
  - backend-rs/crates/pg-ledger/src/projection.rs
  - backend-rs/bins/core-rs/src/health.rs
design_sources:
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#phase-4-onboarding-kyb-aml-program-disputes-reconciliation-workers-core-back
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#105-governance-execution-screening-layers-and-observability
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#28-delivery-run-4-postgresql-18-storage-engine-backups-and-horizontal-scaling
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#91-the-nine-governing-state-machine-rules
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#32
  - design/10-fixes/_0001_operator_cases.md
  - design/11-automation/background_automation_and_workers_plan.md
tests:
  - backend-rs/crates/pg-workers/tests/db_workers.rs
  - backend-rs/crates/pg-workers/tests/remaining_workers.rs
  - backend-rs/crates/pg-workers/tests/worker_remediation.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
  - backend-rs/crates/pg-domain-recon/src/**
  - backend-rs/crates/pg-workers/tests/golden_outbox_payloads.rs
  - backend-rs/crates/pg-workers/tests/golden_audit_hash.rs
  - backend-rs/crates/pg-workers/tests/enum_bind.rs
  - backend-rs/bins/core-rs/tests/shell.rs
gaps:
  - KYB scanning requires a scanner and the object vault; without them the worker is not registered (documented, not silent).
  - Regulatory report generation, audit-chain anchoring and audit shipping require their optional adapters (report cipher/generator, dedicated audit database, signer); a missing port skips the worker with one warning.
  - `RetentionWorker` is opt-in because it removes evidence; the ledger and audit chain are never purged by it.
  - The daily-balance projection is inline in the posting transaction, not an outbox consumer; adding a consumer would double-count.
  - Inbound async v2 requires the evaluated `async_inbound_v2` feature flag (the ingress `x-pg-ack-mode: async` header cannot bypass it). Sandbox clearing imports now call the shared reconciliation worker follow-up/settlement path; `payment.authorized`/`payment.captured` outbox rows are emitted in the same transaction as terminal SUCCEEDED transitions (merchant webhooks also derive terminal attempt events).
  - The optional XLSX statement parser remains unavailable by documented decision; strict CSV/MT940/CAMT.053 parsing is implemented.
  - A live 30-60 minute distributed soak and cross-host worker failover lab are not recorded; single-host benchmarks and fresh-PG worker remediation tests exist.
---

# Background Workers and Outboxes

## Checkout window lifecycle

ExpirySweeper claims due checkout closures with row locks and SKIP LOCKED. Only open OTP_PULL attempts in AWAITING_CUSTOMER before the point of no return qualify. AML holds and voids are excluded. The last registered window closing starts a 30-second grace period. A new view clears the deadline. Closed view keys prevent late opens or duplicate closes from resetting the deadline. After 32 closes the session timeout takes over. The worker commits cancellation, slot release, transition outbox and ATTEMPT_ABANDONED audit together.

## 1. Purpose and scope

This part owns the background loops that drain durable work in `core-rs`: attempt expiry/polling, inbound inbox, notification delivery, ledger checkpoint/invariant/scaling, onboarding/KYB lifecycle, screening, regulatory drafts, webhooks, retention, partition maintenance, statement schedules, consistency audit, object-storage maintenance, platform monitoring and the durable background-job queue. It also documents the runtime, worker controls, policy registry and health contract.

It does not own the business logic a worker invokes (engine, ledger, governance, communications). Those are documented in their own parts.

## 2. Design intent (extracted and synthesized from ./design)

The design requires stateless workers using PostgreSQL as the durable timer/queue:

- attempts are selected with `FOR UPDATE SKIP LOCKED`; an expiring attempt is asked (`inquire`) before it expires when the route supports inquiry;
- inbound events are inbox-first and deduplicated;
- terminal transitions are applied at most once and the ledger invariant is checked continuously;
- reconciliation and dispute/adjustment execution use a durable queue with leases/backoff/crash recovery;
- retention removes evidence without moving a balance;
- the transactional outbox projects read models and ships audit rows to a dedicated audit database with a hash chain;
- singleton work is leader-elected so a fleet never duplicates it.

The Rust runtime implements those rules and adds runtime `worker_controls`, a policy registry, a partitioned inbound v2 queue, merchant event/webhook fan-out and a platform monitor.

## 3. As-built architecture

### 3.1 Worker runtime

`bins/core-rs/src/worker_runtime.rs` starts after the HTTP listener is bound. It:

- runs workers on a dedicated Tokio runtime (`WORKER_RUNTIME_THREADS`, default 2) so a slow tick never delays an HTTP request;
- runs one tick at a time per worker, with ±10% jitter per tick and a startup jitter;
- honours `WORKER_DISABLED` before registration (a disabled worker does not run and does not appear in `/health.workers`), accepting the TypeScript class name and the short alias;
- reports a health snapshot (`running`, `leader`, interval, ticks, failures, consecutive failures, last success/error, duration, processed, backlog) to `WorkerRegistry`;
- stops every worker during graceful shutdown.

Singleton workers acquire `pgw:worker:<ClassName>` through `PgLeaderElection` on the session-safe leader connection, re-proving the backend PID and `pg_locks` row on every tick; a lost lock fails the tick closed. Non-singletons use `SKIP LOCKED` claims and durable leases where a handler runs outside the claim transaction.

The boot gate (`assert_background_job_queue_drainable`) refuses to start without a queue drain because statement upload and dispute intake answer `202`.

### 3.2 Dynamic worker controls and policy registry

`worker_controls` is read on every tick (or the runtime refresh interval) and may change:

- `enabled` — a worker can be switched off at runtime;
- `interval_ms` — cadence override;
- `batch_size`, `concurrency`, `dry_run`;
- `paused_until` — a temporary pause;
- `version` — optimistic control.

Pre-rename slugs are mapped to the runtime worker by `WORKER_DISABLE_ALIASES`; a control row that names an old slug still applies. The admin route `GET/PUT /internal/admin/workers/v1[/:name]` edits the same rows behind an approval (`WORKER_CONTROL`).

`PolicyRegistry` loads `retry_policies`, `sla_policies`, `jurisdictions` and `business_calendar` once at start and refreshes on a 60 s TTL. Workers that own retry/schedule/calendar knobs (merchant webhook, inbox/outbox, deadlines, reporting) consult it; a missing table keeps the seeded defaults and a database error is visible in the log.

### 3.3 Worker inventory

The runtime registers up to **29 worker classes** (17 base + 7 compliance + 5 lifecycle). The exact set depends on flags and optional adapters.

| Worker | Default cadence | Claim/lock | Behaviour |
| :--- | :--- | :--- | :--- |
| `OutboxRelayWorker` | 250 ms idle → 2 s | `FOR UPDATE SKIP LOCKED`, batch ack | Projects `attempt.transitioned` read models, fans merchant topics out to `merchant_webhook_deliveries`, parks poison events after max attempts, prunes processed rows |
| `AuditShipperWorker` | 500 ms → 5 s | lease claim | Bulk-appends `audit_outbox` to the dedicated audit DB hash chain (`audit_chain_head`), marks shipped, prunes |
| `ExpirySweeper` | poll interval (5 s) | `SKIP LOCKED`, batch | Inquires inquiry-capable routes; expires only when no money may have moved (`point_of_no_return` with `AUTHORIZING`/`VERIFYING` becomes `UNKNOWN`); releases the slot on terminal failure/expiry |
| `Poll` | poll interval | `SKIP LOCKED`, batch | Reconciles inquiry schedules, applies route backoff, resolves `UNKNOWN`/`VERIFYING`, terminal writes once |
| `InboundInbox` | poll interval | `SKIP LOCKED` + durable lease | Drains legacy `inbound_events` and v2 `inbound_events_v2` when `async_inbound_v2` is on; retries only transient errors; opens a case on terminal failure |
| `LedgerInvariant` | 60 s | singleton | O(shards) system equation; one P1 `ledger.invariant` case on drift |
| `LedgerCheckpoint` | configured | singleton | Per-shard capture with the gapless/parity proof; retries failures; hourly sweep audit |
| `LedgerShardScaler` | configured | singleton | Samples shard line rates and widens hot accounts (dry run optional) |
| `JoinRequestExpiryWorker` | poll interval | `SKIP LOCKED`, per-batch transaction | Expires abandoned drafts/overdue reviews, excluding `PENDING_CHECKER` and paused SLAs; audits and notifies |
| `RetentionWorker` | hourly, enabled only when opted in | bounded per table | Purges expired operational evidence (`gateway_wire_logs`, notifications, inbound, step logs, audit/detail logs, terminal attempts); never the ledger |
| `JournalPartitionWorker` | 6 h | singleton | Ensures next monthly `journal_lines` partitions exist via the security-definer function; raises partition cases |
| `ExpiryHousekeepingWorker` | 15 min | singleton | Closes undecided approvals, revokes invitations, expires links, purges MFA/revocations, scrubs sealed secrets |
| `StatementScheduleWorker` | 5 min | singleton | Keyed missing-statement cases per missed slot, auto-resolved when the statement arrives |
| `ConsistencyAuditWorker` | 1 h | singleton | Reports (repairs only behind `CONSISTENCY_AUDIT_REPAIR`) payment-link slot counter drift |
| `ObjectStorageMaintenance` | configured | singleton per plane | Scrubs/quarantines/retention/GC/legal-hold/rewrap; the orphan blob sweep is disabled when planes share a vault |
| `GatewayHealth` | configured | singleton | Passive health buckets and canary; read-only credential/base-URL probes; expiring overrides |
| `PlatformMonitor` | 60 s | singleton | Keyed platform cases for worker/queue/checkpoint/backup/cert/redis/storage/stale-unknown/refund conditions |
| `PeriodicScreeningWorker` | 24 h rescreen | `SKIP LOCKED` + merchant row lock | Re-screens active merchants/owners; confirmed match → case + suspend |
| `KybExpiryWorker` | 6 h | bounded passes | Expiry, 30/7-day notices, grace suspension, revalidations |
| `KybScanWorker` | 60 s | `SKIP LOCKED` + 5 min lease | ClamAV/EICAR scan, fail closed, quarantine INFECTED |
| `RegulatoryReportWorker` | 1 h | singleton | Drafts scheduled returns/batches and generates required outputs (DRAFT only) |
| `AuditChainAnchorWorker` | 24 h | singleton | Verifies the audit chain since the last anchor and stores a signed anchor (dedicated audit DB only) |
| `CommissionNettingWorker` | daily 00:30 Africa/Tripoli | singleton | Nets merchant-direct commission receivable against the wallet; dry run by default |
| `AmlMonitoringWorker` | daily | singleton | Structuring/anomaly sweep over a lookback window; keyed cases |
| `OutboxNotificationWorker` | poll interval | `SKIP LOCKED` | Drains `notifications`: template/tipping-off guard, redaction, SMTP/SMS/webhook, retries |
| `BackgroundJobWorker` | 2 s | `SKIP LOCKED` claim + lease | Drains `RECONCILIATION_RUN`, `ADJUSTMENT_EXECUTION` (incl. `DISPUTE_INTAKE`) and `REFUND_INQUIRY` |
| `ExpiryNoticeWorker` | hourly | singleton | Token/credential expiry notices, credential re-verification, credential-set deactivation |
| `DeadlineWorker` | 5 min | singleton | Operator/AML/join/dispute/cash-out/emergency SLAs with exactly-once `deadline_stages` |
| `MerchantWebhookWorker` | 2 s | `SKIP LOCKED` + 2 min lease | Signs and delivers merchant webhooks, backs off, parks, disables after sustained failure |

The `PlatformMonitor` additionally registers certificate, backup-daemon, communication, object-storage and KYB-backlog checks from `worker_ports::monitoring`; a check that fails three times raises `platform.monitor_check_failed:<id>`. Standard checks include `worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, `kyb_scan_backlog`, `journal_default_rows`, `cert_expiry`, `redis_unreachable`, `stale_unknown` and `refund_unscheduled`.

### 3.4 Expiry and poll

`ExpirySweeperWorker` selects attempts in `CREATED`, `INITIATING`, `AWAITING_CUSTOMER`, `AUTHORIZING` or `VERIFYING` at capture grace, excluding `AML_HOLD` and `AML_VOID`. Before grace, local OTP waits (`OTP_PULL` or `SHOW_OTP_FORM` in the first three states) expire directly at the stored provider session deadline, capped at 20 minutes for OTP_PULL. The conditional write rechecks eligibility so a concurrent confirmation retains its slot. Browser exit has no authority to cancel. At capture grace the worker asks the gateway first when the route supports inquiry:

- a definitive terminal outcome is applied with a conditional update in the same transaction as the slot/terminal state write;
- an inquiry error moves the attempt to `UNKNOWN` with a 60 s next check;
- no definitive answer with money possibly moved (`point_of_no_return` and `AUTHORIZING`/`VERIFYING`) holds `UNKNOWN`/`next_check_at=now`, keeps the slot and writes `ATTEMPT_EXPIRY_HELD_UNKNOWN`;
- otherwise it expires with one conditional statement repeating the whole rule (`terminal_at IS NULL AND status = observed AND NOT (point_of_no_return AND status IN ('AUTHORIZING','VERIFYING'))`), releases the slot, writes the terminal transition/outbox and audits atomically.

`PollWorker` selects due `next_check_at` rows including `UNKNOWN`, reconciles persisted inquiry schedules, applies backoff `[5,15,30,60,120,300]` s within a 900 s default window, applies terminal states with conditional writes (atomic with terminal transition/outbox/slot release), and releases the slot on `FAILED`/`CANCELLED`/`EXPIRED`. A route `stopOnStates` match completes the schedule. Effective-dated retry/SLA/calendar settings are filtered by `effective_from`/`effective_to`.

### 3.5 Inbound inbox and webhook delivery

`InboundInboxWorker` drains both queues:

- legacy `inbound_events` with a durable `claimed_at`/`claimed_by` lease (120 s) and conditional result writes;
- v2 `inbound_events_v2` (partitioned) with the `inbound_event_dedupe` registry, a durable claim/lease, per-tick dynamic feature-flag evaluation (not frozen at boot), signature/evidence updates on the v2 table, and retry backoff; a failed processing attempt releases the claim/lease so a gateway retry is not silently swallowed as a duplicate. Only transient errors retry (connection/timeout/lock/resource SQLSTATEs and our own 502/503/504); a deterministic 4xx/failed verification is `SKIPPED`. A terminal failure opens an `UNKNOWN` case with a 4 h SLA. The checkout route remains the synchronous producer; a transient route failure answers `503 Retry-After` and leaves the row for this worker, so a database blip cannot drop a "payment succeeded" webhook. The ingress route always evaluates the `async_inbound_v2` feature flag; the `x-pg-ack-mode: async` header cannot override a disabled flag.

`MerchantWebhookWorker` delivers rows created by the outbox fan-out:

- one `merchant_webhook_deliveries` row per `(endpoint, event)`; the unique key makes replay idempotent;
- one `webhook_delivery_attempts` row per try (request id, status, error), readable from the portal;
- Standard Webhooks signing, HTTPS-only egress with pinned DNS, exponential backoff with jitter, park after the configured attempts, disable an endpoint after sustained failure and notify the merchant.

### 3.6 Notification delivery

`OutboxNotificationWorker` drains `notifications`, not `outbox_events`. Per row it finds the template by code/channel/language, treats missing/tipping-off templates as a delivery failure, redacts AML payload keys for non-INTERNAL classes, renders subject/body, sends through the configured transport, and marks `SENT`/`DELIVERED` or re-queues with exponential backoff (8 attempts). `IN_APP` is delivered by the row itself. The v46 transport supports SMTP e-mail and the signed SMS webhook; codes are sealed at rest and opened only at send time. The rendered body of an `INTERNAL` template is never logged.

### 3.7 Ledger, checkpoint and scaling workers

`LedgerInvariantWorker` runs the shard equation every 60 s and opens one P1 `ledger.invariant` case on drift. `LedgerCheckpointWorker` captures shards with the most pending lines or an aged pending line; a failed proof records the failure and opens `ledger.shard:<account>:<shard>`. `LedgerShardScalerWorker` samples `line_seq`, computes per-shard lines/s, and widens hot accounts through `apply_shard_width`; see `03-ledger.md` §3.5–3.10 for the proofs and thresholds.

`rm_ledger_daily_balances` is **not** projected by the outbox relay: every posting and commission-netting transaction updates it inline. A second outbox projector would count every entry twice; `core-rs ledger rebuild-daily-balances` is the repair path.

### 3.8 Onboarding, screening, KYB and retention

- `JoinRequestExpiryWorker` expires abandoned drafts and overdue reviews; it excludes `PENDING_CHECKER` and paused SLAs, writes per-request audits and queues neutral merchant notices.
- `PeriodicScreeningWorker` refreshes watch-list versions, screens the merchant and active owners, applies owner statuses, raises one case for a confirmed match and suspends an active merchant. A potential match stays in the screening queue. Suppressions can mark `FALSE_POSITIVE`.
- `KybExpiryWorker` performs five bounded passes: mark expired documents, queue 30/7-day notices, suspend after grace, start periodic revalidations, expire overdue revalidations.
- `KybScanWorker` scans PENDING and re-scans CLEAN documents after `KYB_RESCAN_DAYS`; a scanner error keeps PENDING with backoff, an INFECTED verdict quarantines (`REJECTED`, P1 case, audit, notice), and a failed re-scan never downgrades a CLEAN document.
- `RetentionWorker` is opt-in and bounded per table. It purges notifications, inbound events, step logs, audit/detail logs, terminal attempts and dependents, and expired `gateway_wire_logs`; it never purges `journal_entries`/`journal_lines` or legal-hold objects.

### 3.9 Background job queue

`BackgroundJobWorker` is the durable queue:

- claims `QUEUED` jobs with `available_at <= now` and marks them `RUNNING` with a lease/owner in one transaction; every transition is fenced by the lease owner so a stale worker cannot overwrite a recovered/reclaimed job, and a retry increments `attempts`;
- recovers expired leases (default 300 s);
- retries with exponential backoff (30 s base, 30 min cap) up to `max_attempts` (default 5), then `FAILED`;
- on success sets `SUCCEEDED`, `completed_at` and clears the lease.

Handlers:

- `RECONCILIATION_RUN` — parse a statement (strict CSV/MT940/CAMT.053; optional XLSX parser unavailable by decision), match attempts constrained by gateway/environment/credential/currency with an explicit ambiguous-match case rather than global LIMIT 1, post settlement sweeps and fee-variance true-ups through the real transactional `LedgerScenarioPoster` (`worker_ports/scenario_poster.rs`), and hold chargeback follow-ups under a lock;
- `ADJUSTMENT_EXECUTION` — `DISPUTE_INTAKE` opens the dispute/drafted adjustment/reserve; `ADJUSTMENT_EXECUTION` executes the approved adjustment with the recorded checker;
- `REFUND_INQUIRY` — resolves a refund stuck in `EXECUTING`; dry run by default (audits and hands to an operator), with a definitive answer booking/rejecting as the canonical system principal when enabled.

The job payload never carries an independent checker. `WorkerRuntime` boot refuses disabling `WORKER_LIFECYCLE_ENABLED` while background jobs are enabled without an external drainer, and `AuditShipperWorker`/audit-outbox registration requires the lifecycle family + dedicated audit pool.

### 3.10 Outbox relay and audit shipper

`OutboxRelayWorker` claims unprocessed `outbox_events` with `FOR UPDATE SKIP LOCKED`, runs consumers inside the transaction (batch savepoint first, then one-by-one so a poison event cannot block the batch), acknowledges with one `UPDATE … WHERE id = ANY(...)`, and:

- `attempt.transitioned` → `rm_merchant_daily_stats`/`rm_route_daily_volumes`;
- merchant-facing topics → `merchant_webhook_deliveries` via `MerchantWebhookFanout`; `PARTIALLY_REFUNDED` maps to `payment.refunded`, `REFUNDED` to `payment.refunded`, `DISPUTED` emits only the dispute events (not a fake payment failure); `payment.authorized`/`payment.captured` are emitted directly on terminal SUCCEEDED transitions, `payment.cancelled`/`payment.voided`/`payment.reversed` on their terminal flows, and webhook event IDs prefer durable payload `dedupeKey`;
- unknown topic → acknowledged with `UNKNOWN_TOPIC` in `last_error` and counted;
- failure → attempts++, `last_error`, park at `OUTBOX_MAX_ATTEMPTS` (10) with one `outbox.parked:<topic>` case and an `OUTBOX_EVENT_PARKED` audit per event;
- processed rows pruned after `STORAGE_OUTBOX_RETENTION_MS` (default 1 h) strictly below the oldest unprocessed id.

`AuditShipperWorker` claims `audit_outbox` rows with a lease, appends them to the dedicated audit database in multi-row batches (500 rows per statement, one `audit_chain_head` lock), marks `shipped_at`, and prunes shipped rows after the retention window. It is registered only with a dedicated audit database; the audit DB trigger computes `prev_hash`/`row_hash`/`seq_no` under an advisory transaction lock.

### 3.11 Realtime and SSE

Attempt transitions are published to `PgTransitionSink` and bridged to the Redis realtime bus. Checkout status SSE uses a Redis ring buffer with `Last-Event-ID` replay and a database-poll fallback; POS screen streams use the same bus with their own event type. The bus is best effort: a Redis failure leaves the poll fallback.

### 3.12 Startup and health

`/health` reports the queue (`enabled`, `queued`, oldest age, threshold, degraded) and a `workers` array from the registry. It degrades when workers/background jobs are disabled, the queue probe fails, or the oldest job exceeds `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS` (300 s). Worker records are informational and never change `status`.

`METRICS_BIND` exposes `pg_core_workers_registered`, `pg_core_workers_unhealthy`, `pg_core_leader_held{key=…}`, the HTTP counters and pool gauges. Shutdown stops workers after the listener drains and releases leader keys.

### 3.13 A14 audit remediation (2026-12-17)

- Reconciliation settlement sweeps/fee-variance true-ups now post real ledger entries in the worker transaction through `worker_ports::scenario_poster::LedgerScenarioPoster` (stable per-attempt/batch/economic-event idempotency refs, advisory locks, durable `worker_cursors` posting state with ledger-derived fallback, incremental revised-fee deltas, sweepable/accrued context filtering, overlapping-run idempotency, gateway/env/credential/currency context, atomic ledger+outbox+audit); Sandbox clearing imports now use this shared worker path.
- Strict statement/MT940/CAMT.053 parsers reject malformed/missing amounts rather than coercing to zero; statement attempt matching is scoped by gateway/environment/credential/currency and raises ambiguous-match cases; chargeback follow-up is lock-protected; duplicate/ambiguous clearing references are contained.
- Inbound v2 uses durable dedupe leases, dynamic feature-flag drain evaluation, evidence updates on the correct row and failure release; background-job leases carry owner fencing and increment attempts on retry; expiry/poll terminal transitions are atomic with terminal/outbox writes; worker settings/policies honour `effective_from`/`effective_to`.
- Lifecycle/compliance worker family env flags are typed (no direct `std::env`), the lifecycle queue-drain guard is enforced in `main` and the worker runtime, and `AuditShipperWorker`/audit-outbox mirror registration requires the lifecycle family + dedicated audit pool.
- `pg-workers/src/webhook_fanout.rs` maps `PARTIALLY_REFUNDED` to `payment.refunded` and keeps `DISPUTED` out of payment webhook events; tests pin the mapping.
- Residuals: optional XLSX parsing remains unavailable (UI/API reject it); live 30–60 minute distributed soak/cross-host worker failover lab is unrecorded.

## 4. Contracts and invariants

The scheduled poll claim excludes `OTP_PULL` and stored `SHOW_OTP_FORM` actions while created, initiating or awaiting customer input, including wrong-code retries. The transition to `AWAITING_CUSTOMER` clears `next_check_at` for OTP pull payments so idle challenges stay out of the partial polling index. The authorization claim restores scheduling in the same update, with an initial delay before inquiry. The claim filter protects older rows and mixed-mode challenges. External approvals and post-submit recovery remain eligible. Expiry and reconciliation retain their separate policies. PostgreSQL tests cover both the poll filter and the schedule across retry and reauthorization.

1. A worker tick is single-flight per process; fleet duplication is prevented by leader election or a durable claim/lease.
2. A disabled worker is not registered and cannot be reported stale.
3. Terminal writes are conditional (`terminal_at IS NULL`, observed status), never blind overwrites.
4. An inquiry is attempted before an expiring attempt is closed when the route supports it.
5. Money-moving `UNKNOWN`/`VERIFYING` is never expired; it is held for inquiry/poll.
6. The outbox acknowledges only what a consumer accepted; poison events park, never block the queue.
7. Audit shipping is idempotent per source id and chain-serialized.
8. The ledger and audit chain are never purged by retention.
9. The daily-balance projection is inline, once per posting.
10. A policy table/worker-control change takes effect without a restart.

## 5. Data / API / config / deployment surface

### Tables

`outbox_events`, `audit_outbox`, `background_jobs`, `notifications`, `inbound_events`, `inbound_events_v2`, `inbound_event_dedupe`, `attempt_step_logs`, `payment_attempts`, `payment_links`, `gateway_inquiry_schedules`, `worker_controls`, `retry_policies`, `sla_policies`, `jurisdictions`, `business_calendar`, `deadline_stages`, `merchant_webhook_endpoints`, `merchant_webhook_deliveries`, `webhook_delivery_attempts`, `merchant_events`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`, `rm_ledger_daily_balances`, `storage_objects`.

### Environment

`WORKER_ENABLED`, `WORKER_BACKGROUND_JOBS_ENABLED`, `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY`, `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS`, `WORKER_DISABLED`, `WORKER_RUNTIME_THREADS`, `WORKER_STARTUP_JITTER_MS`, `WORKER_SLOW_TICK_WARNING_MS`, per-worker cadences/batches (`WORKER_POLL_INTERVAL_MS`, `WORKER_BATCH_SIZE`, `WORKER_LEDGER_*`, `WORKER_KYB_*`, `WORKER_REGULATORY_*`, `WORKER_MERCHANT_WEBHOOK_*`, `WORKER_DEADLINE_*`, `WORKER_RETENTION_*`, `WORKER_JOURNAL_PARTITION_*`, `WORKER_STATEMENT_SCHEDULE_*`, `WORKER_CONSISTENCY_AUDIT_*`, `WORKER_OBJECT_STORAGE_*`, `WORKER_GATEWAY_HEALTH_*`, `WORKER_PLATFORM_MONITOR_*`), `WORKER_COMPLIANCE_ENABLED`, `WORKER_LIFECYCLE_ENABLED`, `WORKER_RETENTION_ENABLED`, `LEDGER_*`, `OUTBOX_MAX_ATTEMPTS`, `STORAGE_OUTBOX_RETENTION_MS`, `STORAGE_AUDIT_OUTBOX_RETENTION_MS`, `CONSISTENCY_AUDIT_REPAIR`, `KYB_SCANNER_MODE`, `KYB_CLAMD_ADDRESS`, `AML_MONITORING_*`, `COMMISSION_NETTING_CRON`, `REFUND_INQUIRY_DRY_RUN`.

### Surfaces

`GET /health`, `GET /internal/admin/system/jobs`, `/outbox`, `/audit-outbox`, `/notifications`, `POST /system/jobs/:id/requeue`, `POST /system/notifications/:id/retry`, `GET/PUT /internal/admin/workers/v1`, `GET /internal/admin/policies/v1`, and the Jobs & Outbox tiles.

## 6. Operational usage

### Start/stop

Workers start only after the listener binds; `WORKER_ENABLED=false` with `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true` is the hand-off mode. On shutdown the server drains, workers stop, leader keys release and pools close.

### Observe

`/health.workers` gives ticks/failures/backlog; `/metrics` gives gauges; the Jobs & Outbox page lists jobs/outbox/audit-outbox/notifications with requeue/retry. Platform cases surface stale queues, checkpoint drift, backup/cert/storage failures and stale UNKNOWNs.

### Tune

Use `worker_controls` for a temporary cadence/batch/pause; use env for the durable default. Retry/SLA/calendar policies are data and reload on the 60 s TTL. Alert on `worker_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age` and `checkpoint_stale` first.

### Add a worker

1. Implement `Worker` (name, interval, singleton, tick) in `pg-workers`.
2. Register it in `worker_runtime` in the production order, with an alias and optional ports.
3. Report `WorkerOutcome::Processed/Skipped/Deferred`, no secrets in errors.
4. Add a DB-backed test and a monitor expectation/ignore entry.

## 7. Status and deviations

### Implemented

- 29 worker classes with a dedicated runtime, jitter, singleton leadership, health, shutdown.
- Dynamic worker controls and policy registry.
- Outbox relay with park/dead-letter, merchant fan-out and read-model projection.
- Audit shipper with a leased, bulk hash-chain append.
- Legacy and v2 inbox with leases/dedupe, transient classification.
- Expiry/poll inquiry-first behaviour and UNKNOWN protection.
- Background jobs with leases, backoff, recovery and dispute/refund handlers.
- Checkpoint/invariant/scaler, onboarding/KYB, screening, AML monitoring, regulatory drafts, webhook delivery, retention, partitions, statement schedule, consistency audit and platform monitor.
- Merchant event fan-out and webhook attempt history with partial-refund event mapping.
- Real reconciliation settlement/fee-variance ledger posting, strict statement parsing, scoped matching and lease-fenced background jobs; atomic expiry/poll transitions; lifecycle/compliance family gates and audit-shipper registration guard.
- Effective-dated retry/SLA/calendar/settings readers.

### Partial

- **Optional adapters.** KYB scanning, regulatory generation, audit anchoring and audit shipping need their ports; without them the worker is skipped with a warning.
- **Retention.** Opt-in only; coverage excludes legal-hold objects and the ledger.
- **Commission netting.** Dry run by default until the target policy is confirmed.
- **Refund inquiry.** Dry run by default.
- **Inbound/clearing residuals.** Inbound async v2 is gated by the evaluated `async_inbound_v2` feature flag; sandbox clearing import uses its own path and does not yet invoke worker settlement follow-ups; direct authorized/captured outbox producers are absent.

### Missing / deferred

- A fully automatic schema/partition retention policy beyond partition creation.
- Cross-node singleton coverage for workers that are non-singletons by design (they rely on claims/leases).
- A distributed scheduler for cron jobs outside the worker cadence.
- XLSX statement parsing (documented unavailable).

### Known risks

- A slow tick can delay the next tick of that worker (per-worker single-flight); the dedicated runtime protects HTTP only.
- A database blip during a non-retryable webhook can lose a delivery; the attempt rows and monitor case make it visible.
- Policy/worker-control changes are admin-approval controlled but take effect within the 60 s TTL.
- Effective-dated policy rows are read on the worker path; an incorrect effective window silently selects the prior/default policy.

## 8. Verification and tests

- `crates/pg-workers/tests/db_workers.rs` — outbox, inbox, checkpoint, scaler, background jobs and lifecycle against PostgreSQL.
- `remaining_workers.rs` — retention, partitions, statement schedule, consistency, expiry housekeeping.
- `worker_remediation.rs` (pg-workers 14 cases, core-rs 3 cases, `core-rs --lib worker_runtime::tests` 19) — strict parsing, scoped matching, overlapping/revised statement settlement/fee-variance idempotency, inbound/outbox/expiry remediation against fresh PostgreSQL schema 53.
- `golden_outbox_payloads.rs` / `golden_audit_hash.rs` — payload/audit-chain invariants, including PARTIALLY_REFUNDED/DISPUTED event mapping.
- `bins/core-rs/tests/shell.rs` — health/worker snapshot and startup gate.
- Campaign verification (2026-12-17 closure): `pg-workers --lib` 347 pass; fresh PG `worker_remediation` suites (14) and runtime tests pass; final fresh-PG18 + Redis workspace suite results are recorded in `project-design/TRACKER.md`. Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/11-automation/background_automation_and_workers_plan.md`.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §9.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §3.2.
- `design/10-fixes/_0001_operator_cases.md`.

### Code paths

- `backend-rs/crates/pg-workers/src/{runtime,outbox,inbox,expiry,poll,health,policy_registry,webhook_fanout,monitor,monitor_checks}.rs`
- `backend-rs/crates/pg-workers/src/{compliance_workers,lifecycle_workers,platform_workers,remaining_workers}/**`
- `backend-rs/bins/core-rs/src/{worker_runtime,workers}.rs`, `worker_ports/**`
- `backend-rs/crates/pg-db/src/{uow,leader_pg}.rs`, `pg-ledger/src/projection.rs`

### Generated appendices

- `project-design/appendices/{schema-catalog,env-and-config-matrix,test-inventory}.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): Sandbox refund recovery parks `RECONCILIATION_REQUIRED` instead of re-dispatching, fences confirmed/rejected outcome updates on attempt generation, records bounded finalize backoff/park and writes recovery audit rows through the system automation actor; `payment.reversed` is a known outbox/fanout topic and chargeback `attempt.transitioned` events no longer map to merchant `payment.refunded`; default known-topic test updated (12 baseline topics).

- 2026-12-14 — v3opt 17: `queue_prefixed_merchant_notice` loads the merchant and its earliest active `MERCHANT_ADMIN` in one `LEFT JOIN LATERAL` statement (fallible `try_get` decoding) instead of two reads. A missing merchant returns no notice, an inactive-only admin leaves the recipient null for the merchant-contact fallback, and the per-channel writes, caller connection and replay-safe event ids are unchanged.
- 2026-12-14 — v3opt 16: `ensure_notice_templates` inserts every template of every supplied definition with one `jsonb_to_recordset` statement on the caller's connection (audience class per row) instead of an insert per row. An empty definition list is a no-op, a duplicate row is absorbed by the unchanged conflict clause, and there is no process-global memo, so a rollback is retried on the next call.
- 2026-11-03: Initial canonical worker part written against the TypeScript runtime.
- 2026-12-02: Rewritten for the Rust runtime: 29 workers, `worker_controls` hot reload, policy registry, v2 inbox, outbox park/fan-out/attempts, daily AML monitoring, inline daily balances, platform monitor and the Evolution ops summary. Retired PM2/TS worker paths and stale "idle inbox/outbox" claims.
- 2026-12-18 (round-3 remediation): terminal lifecycle outbox events (`payment.authorized`/`captured`/`cancelled`/`voided`/`reversed` and per-adjustment refund dedupe keys), webhook fan-out dedupeKey event IDs, fail-closed shared login/MFA throttles, monitor adapter startup failure instead of silent skip, durable Sandbox refund operations (migration 83 / schema 54); XLSX statement parsing remains unavailable and UI/API now reject it.
- 2026-12-17 (audit remediation): real transactional settlement/fee-variance `LedgerScenarioPoster`; inbound v2 durable dedupe leases/dynamic flag drain/evidence updates; background-job lease fencing/attempt increment; lifecycle/compliance family env gates + drain guard + audit-shipper registration; `PARTIALLY_REFUNDED` webhook mapping; scoped statement matching/ambiguous cases/chargeback lock; atomic expiry/poll terminal transitions; effective-dated settings reads; strict statement/MT940/CAMT.053 parsing. Residuals: sandbox clearing import follow-up, authorized/captured producers, XLSX parsing unavailable.

## 2026-12-29 — FinancialIntegrityWorker, checkpoint guards & commission netting

- Registered `FinancialIntegrityWorker` (`pg-workers/src/platform_workers/financial_integrity.rs` wired in `core-rs/src/worker_runtime.rs`) to execute bounded read-only financial integrity sweeps and persist `financial_integrity_audit_runs`/`financial_integrity_findings` without altering posted journals or balances.
- Hardened `pg-workers/src/checkpoint.rs` with distinct-sequence, gap and monotonic checkpoint guards.
- Routed `pg-workers/src/compliance_workers/commission_netting.rs` through `pg_ledger::post_entry` instead of direct SQL ledger writes.
