# Round 2 — Audit Findings (29 workers' idle tax, queues, egress)

**Baseline (R0 W6, 60 s, 0 user traffic, 521k-asset scale DB):** 182.25 SQL/s (10,935 calls), 0.70%
core CPU. Target: **<50 SQL/s**, <2% idle host CPU.

**Attribution (A4, read-only code audit + the R0 `pg_stat_statements` profile):**

| Contributor | Statements/60s | Share | Nature |
| :--- | ---: | ---: | :--- |
| Operator-case creation (monitor/deadline/poll/statement) | ~5,800-6,000 | 54% | backlog drain, but **9 statements/case** |
| Notification delivery (settings ×2, templates ×2, address, channel-status, updates) | ~2,900-3,200 | 28% | drain, ~10 statements/row |
| Poll + expiry claiming 50 attempts/tick | ~1,400-1,800 | 14% | poll is a fixed 5 s re-poll of open attempts |
| Claim transactions + empty 2 s polls | ~500 | 5% | **permanent leak** |
| Outbox relay + audit shipper | ~40 | <1% | already optimal |

## Findings (all read-only, exact code paths in A4's report)

### [R2-A4-01] Operator-case creation costs 9 statements + a private transaction per case
- **Severity P1** · `pg-workers/src/cases.rs:881-1029`, callers `monitor.rs:225-304`, `deadline.rs` (8 sites), `poll.rs:663-702`, `statement_schedule.rs:336-363`
- **Fix:** `INSERT … ON CONFLICT (kind,subject_key) WHERE state<>'RESOLVED' DO NOTHING RETURNING id`; batch `raise_keyed_cases_bulk` (one unnest insert + one event insert + one audit insert); fold into the caller's transaction. `PlatformMonitor` one tx per check, `DeadlineWorker` one tx per rule batch, `PollWorker` one tx per claimed batch.
- **Target:** ~9 → ~2.5 statements/case; 646-case minute ~5,800 → ~1,600 statements.

### [R2-A4-02] `write_system_audit` re-resolves the system actor per row
- **Severity P2** · `cases.rs:1119-1145`, `:1195-1237`
- **Fix:** one-entry `OnceLock<Uuid>` cache (no TTL; disabled unique never-deleted principal; reset on creation or FK failure). −650 statements/min in the window, −1 per audit row everywhere.

### [R2-A4-03] Notification delivery reloads communication settings twice per notification
- **Severity P1** · `outbox_notification.rs:292-402`, `notification.rs:1643-1688`, `:601-647`
- **Fix:** shared config snapshot per tick + 30 s TTL keyed by setting versions, invalidated by the settings write; early `!sms.configured` return before template/phone work; never cache a failed load as unconfigured. −1,180/min at the measured rate.

### [R2-A4-04] Notification template resolved twice per email, never cached
- **Severity P2** · `outbox_notification.rs:185-214`, `:305-311`, `notification.rs:930-967`
- **Fix:** resolve once per notification, pass to `fan_out_sms`; bounded cache (256, 60 s TTL, invalidated on template publish). −300/min measured.

### [R2-A4-05] `communication_channel_status` upsert per delivery
- **Severity P2** · `notification.rs:893-927`
- **Fix:** flush at most one row per channel per tick. 300 → 24 writes/min.

### [R2-A4-06] Up to 2 extra queries to resolve the recipient
- **Severity P2** · `notification.rs:1494-1560`
- **Fix:** LEFT JOIN users/merchants in the claim (`FOR UPDATE OF n SKIP LOCKED`), keep sealed-ciphertext precedence and masking.

### [R2-A4-07] Notification status writes are per row
- **Severity P3** · `outbox_notification.rs:404-504`
- **Fix:** one `UPDATE … FROM unnest(...)` per terminal-status group (≤3 per tick). ~600 → ≤36/min.

### [R2-A4-08] Poll reconcile runs every 5 s regardless of due schedules
- **Severity P2** · `poll.rs:210-223`, `:496-552`
- **Fix:** run once per minute or when the claim was empty and an active schedule exists; add `next_run_at <= now() OR status='RUNNING'` so `(status,next_run_at)` is usable. −22 executions/min; stale schedules cleaned within 60 s (document).

### [R2-A4-09] Per-attempt poll round trips (schedule lookup + `set_next_check`)
- **Severity P1** · `poll.rs:284-444`, `:554-568`
- **Fix:** one `ANY($1)` schedule lookup per claimed batch; one unnest `UPDATE payment_attempts … WHERE next_check_at IS DISTINCT FROM v.ts`; batched schedule status writes; when the inquiry port is absent, one batch deferral instead of per-attempt re-arms. 1,200 → ~24 statements/min.

### [R2-A4-10] Expiry claim cannot use any index (full scan 12×/min)
- **Severity P1** · `expiry.rs:107-120`; `grace_expires_at` is NOT NULL but has no index
- **Fix:** partial index `payment_attempts (grace_expires_at, status) INCLUDE (id, substatus) WHERE terminal_at IS NULL`; drop the dead COALESCE. 12 full scans/min → index range scans.

### [R2-A4-11] Expiry pays reload + terminate + outbox tx + audit tx + slot update per attempt
- **Severity P2** · `expiry.rs:246-303`, `:490-537`, `:540-577`, `:595-609`
- **Fix:** one tx per claimed batch: conditional `UPDATE … FROM unnest(ids,statuses) … WHERE terminal_at IS NULL AND status=v.status RETURNING`, one multi-row outbox, one multi-row audit (cached actor), one slot release. Keep reload only for the AML-hold branch. ~8 stmts + 2 txs → ~4 per 50-attempt batch.

### [R2-A4-12] Single-statement claims wrapped in BEGIN…COMMIT
- **Severity P2** · `poll.rs:270-282`, `expiry.rs:230-244`, `inbox.rs:406-423`, `kyb_scan.rs:728-749`, `outbox_notification.rs:117-152`, `merchant_webhook.rs:466-500`, `periodic_screening.rs:738-760`
- **Fix:** run the single-statement claims on the pool (lease write is in the same statement); `BackgroundJobWorker` becomes one `WITH due … UPDATE … RETURNING`. Keep transactions where a follow-up depends on the lock (join-request expiry, outbox relay).

### [R2-A4-13] 2-second polling of empty queues (inbox, background jobs, merchant webhooks)
- **Severity P1** · `worker_runtime.rs:792,536,574`
- **Fix:** adaptive idle back-off (base 2 s → max 10/15/10 s) like the outbox relay/audit shipper. ~−500 messages/min/core; adds ≤10-15 s latency only after an empty queue.

### [R2-A4-14] `PeriodicScreeningWorker` ticks every 5 s with 6-8 statements and two settings reads
- **Severity P1** · `periodic_screening.rs:456-503`, `worker_ports/production.rs:160-185`
- **Fix:** coarse cadence gate (60 s), one `list_versions()` per tick, watchlist version cache. ~80 → ~8 messages/min/core.

### [R2-A4-15] No-op `next_check_at` writes re-fire 4 triggers and create a row version
- **Severity P2** · `poll.rs:130-136,509-568`, `expiry.rs`
- **Fix:** `IS DISTINCT FROM` guards in the batched writes; never skip a real status change. ~−40% WAL/trigger executions for these paths.

### [R2-A4-16] `worker_controls.dry_run`/`batch_size` ignored by 23/29 workers
- **Severity P2** · `runtime.rs:499-527`; only outbox/inbox/webhook/retention/ledger honour it
- **Fix:** make `OutboxNotificationWorker` and `BackgroundJobWorker` honour `ctx.control`; warn once for workers that cannot. Prevents an operator believing an irreversible path is paused.

### [R2-A4-17] `OutboxNotificationWorker` interval/batch are hard-coded
- **Severity P3** · `outbox_notification.rs:58-71`
- **Fix:** `WORKER_OUTBOX_NOTIFICATION_INTERVAL_MS`/`_BATCH_SIZE` env keys.

### [R2-A4-18] Egress resolves DNS synchronously on the async worker thread
- **Severity P3** · `pg-egress/src/target.rs:79-99`, `:396-403`
- **Fix:** `spawn_blocking` + 30 s bounded resolution cache that still enforces public-IP pinning (never cache an error or a non-public answer; re-resolve on expiry).

### [R2-A4-19] Leader ownership re-proved per singleton tick
- **Severity P3** · `runtime.rs:528-548`, `leader_pg.rs:122-173`
- **Disposition:** accepted cost (fail-closed GAP-012 control). Document; do not cache.

### [R2-A4-20] `PlatformMonitor.checkpoint_stale` raises up to 100 cases in one tick
- **Severity P2** · `monitor_checks.rs:187-255`, limit `:1387-1395`
- **Fix:** one case per GL account (shard list/count in detail), cap per-check findings at ~20 and mark the check `partial` with the remainder count. −100-150 cases in the first tick, ~578 shard cases → a handful.

## Optimal workers (leave alone)
`CommissionNettingWorker` (zero SQL idle gate), `OutboxRelayWorker`, `AuditShipperWorker`,
`RetentionWorker`, `JournalPartitionWorker`, `KybExpiryWorker`, `RegulatoryReportWorker`,
`AuditChainAnchorWorker`, `AmlMonitoringWorker`, `ExpiryNoticeWorker`, `ConsistencyAuditWorker`,
`ExpiryHousekeepingWorker`, `StatementScheduleWorker`, `DeadlineWorker` (cadence; its case write path
is R2-A4-01), `GatewayHealthWorker` (5 s policy cache is the reference cache shape).

## R2 batch plan
1. Cases: ON CONFLICT + bulk + one tx; system-actor cache; checkpoint-stale aggregation/cap. (expect 182 → ~75/s)
2. Notifications: config/template caches, channel-status flush, recipient join, batched status writes, env keys. (→ ~50/s drain)
3. Claim/tick overhead: drop redundant transactions, adaptive back-offs, screening cadence, poll reconcile. (idle floor → ~13/s)
4. Attempt paths: grace-expiry index, batched poll/expiry, no-op guards, dry-run wiring, egress blocking fix.
