# Round 2 — Batch Plan (29 workers' idle tax, queue hygiene, egress)

**Baseline:** R0 W6 60 s idle = 182.25 SQL/s / 0.70% core CPU (10,935 calls). Target: **<50 SQL/s**.
**Build:** thin LTO, scoped to `core-rs` (+ `pg-workers`, `pg-flow-engine`, `pg-db` dependency rebuilds).

## Measurement first
- R1's W6 v2 adds a 90 s settle + second 60 s window, so backlog drain (cases, notifications) is
  separated from the permanent idle floor. The R2 comparison uses the **steady-state** window and the
  same first-window number for continuity.
- Attribute the remaining top statements with `pg_stat_statements` (calls + query text).

## Batches (highest value first; each is independently reversible)

1. **Case storm + audit actor (A4-01, -02, -20)**
   - `raise_keyed_case`: `INSERT … ON CONFLICT (kind,subject_key) WHERE state<>'RESOLVED' DO NOTHING
     RETURNING id`; fall back to one `SELECT`; fold into the caller transaction.
   - `write_system_audit`: one-entry `OnceLock<Uuid>` actor cache, reset on creation/FK failure.
   - `PlatformMonitor.checkpoint_stale`: one case per GL account (shard list/count in detail) and a
     per-check finding cap with `partial` semantics; no auto-clear of capped findings.
   - Target: −60 to −70% of the case-statement burst.

2. **Notification pipeline (A4-03..-07, -17)**
   - Cache the communication configuration snapshot per worker tick + 30 s TTL keyed by setting
     versions; early return when SMS is not configured.
   - Resolve the template once per notification; bounded template cache (256, 60 s TTL).
   - Flush `communication_channel_status` at most once per channel per tick.
   - Fold the recipient user/merchant join into the claim (`FOR UPDATE OF n SKIP LOCKED`).
   - Batch terminal status writes per status group via `unnest`.
   - Env keys for interval/batch size.

3. **Claim/tick overhead (A4-08, -12, -13, -14)**
   - Drop `BEGIN…COMMIT` around single-statement claims where the lease is in the statement.
   - Adaptive idle back-off for inbound inbox (2→10 s), background jobs (2→15 s), merchant webhooks
     (2→10 s), matching the outbox relay/audit shipper pattern.
   - Poll reconcile at most once per minute (or only when due schedules exist).
   - Periodic screening cadence gate (60 s) + one `list_versions()` per tick.

4. **Attempt paths (A4-09, -10, -11, -15)**
   - Partial index `payment_attempts (grace_expires_at, status) INCLUDE (id, substatus)
     WHERE terminal_at IS NULL`; drop the dead `COALESCE` in the expiry claim.
   - Batched schedule lookup + unnest `set_next_check` with `IS DISTINCT FROM` guards.
   - Batched expiry terminal path (conditional `UPDATE … RETURNING`, one outbox insert, one audit
     insert, one slot release); keep the per-row reload for the AML-hold branch.
   - Dry-run/batch-size wiring for OutboxNotification and BackgroundJob workers.

5. **Egress (A4-18)**
   - `spawn_blocking` for DNS resolution; 30 s bounded cache that still enforces public-IP pinning
     (never cache an error or a non-public answer).

## Invariants kept
`SKIP LOCKED` + write-lease-before-commit; conditional terminal writes; one open case per key;
append-only events/audit; outbox consumers inside the relay transaction; audit append-before-mark;
leader verification per tick; no secrets in caches/logs; durability unchanged
(`synchronous_commit=on`, `fsync=on`); D1-D5 untouched; no dev-parity flags.

## Artifacts / gates
- Same 60 s idle capture, W6 endpoint matrix, W8 sanitization, all five round files.
- `cargo test -p pg-workers` + the automation suites, `cargo test -p core-rs --lib`, DB tests for the
  affected workers, `migrate lint`/snapshot/check-sql-objects, golden vectors.
