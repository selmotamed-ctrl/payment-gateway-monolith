# Payment gateway performance: report and agent plan

Repo: `selmotamed-ctrl/payment-gateway-monolith`, reviewed at commit `8882fe0` (2026-12-25).
Paths below are relative to `backend-rs/` unless noted.

## 0. Rules for the agent

1. Follow the repo's `AGENTS.md` (FULL mode). Its invariants override this plan.
2. Do not deploy, and do not touch any remote server. Work and benchmark locally.
3. Never lower durability (`fsync`, `synchronous_commit`) to get a better number.
4. Make one commit per task. Record before and after numbers for each.
5. If the code disagrees with this plan, stop and report it. Do not improvise.
6. Do not edit a released migration. Add a new one.

## 1. Report

### What the earlier campaign already achieved

Campaign v2 (R10) reports 1,352 checkout journeys/s on a 16-thread local host. Its profile shows
writes to `payment_attempts` (1 insert, 3 updates) as the largest database cost, with 0% HOT
updates. A non-HOT update writes new index entries, including into the trigram (GIN) search index.

### New measurement

Throwaway PostgreSQL 18, the repo's schema, 150k synthetic attempts, 15k payment lifecycles per
run, 3 runs each. Triggers and foreign keys were off, with one connection.

| Setup | WAL per payment | Time per payment (median) |
|---|---|---|
| Current indexes | 31.3 KB | 0.93 ms |
| Tasks 1 and 2 applied | 21.1 KB (**-33%**) | 1.00 ms |

**Claim only the WAL reduction.** It was stable across runs. Latency did not improve in this
run (timings were noisy), so higher throughput is unproven until `pg-bench` shows it. Less WAL
means less disk, checkpoint and replication work.

A search by full idempotency key was checked with `EXPLAIN ANALYZE` on the new indexes. The
planner used `BitmapOr` with the new B-tree index, with no sequential scan.

### Findings

| # | Finding | Confidence |
|---|---|---|
| F1 | `idempotency_key` in the trigram index is expensive to maintain | Measured |
| F2 | 3 indexes look unused or covered by others | Needs verification |
| F3 | `pool.rs` keeps sqlx's default `test_before_acquire = true` (a ping per reused connection) | Confirmed in code, gain not measured |
| F4 | R5 profile: about 4.7M FK lookups on `merchants` for 154k payments | Observed, cause unknown |

**Keep `payment_attempts_merchant_rail_idx`.** It serves the merchant rail picker
(`bins/core-rs/src/routes/merchant/commerce.rs`, around line 528) and was added on purpose in
migration `20261207121000`.

## 2. Plan

### Task 0: baseline

- Run `pg-bench` `checkout-e2e` locally (steps in `BENCHMARKS.md`), 3 runs per concurrency level.
- Record: journeys/s, p50, p95, p99, errors.
- Record WAL per payment: `pg_current_wal_lsn()` before and after, divided by completed payments.
- Save `pg_stat_user_indexes` for `payment_attempts` and the top 30 of `pg_stat_statements`.

### Task 1: search index (F1)

**Behavior change, approve before running:** global search will match an idempotency key only in
full and case-sensitively. Partial matches stop working.

Code, in `bins/core-rs/src/routes/search/providers.rs`:

- In `push_attempt_match` and `payment_attempts_gin_branch`, remove `idempotency_key` from the
  `ILIKE` column loops.
- Add an exact arm inside the same `OR` group, binding `parsed.term` (not `term_lower`):
  `<prefix>idempotency_key = $term`.

Tests, in `bins/core-rs/src/routes/search/tests.rs`:

- Update the parity query (around line 455) to use `a.idempotency_key = $1`.
- Add cases: full key is found; partial key is not found by key.

Migration `db/migrations/20261226090000_attempt_search_index_slim/migration.sql`:

```sql
-- pgw:no-transaction
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_idempotency_key_idx";
CREATE INDEX CONCURRENTLY "payment_attempts_idempotency_key_idx"
  ON "payment_attempts" ("idempotency_key");

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_trgm_search_idx_new";
CREATE INDEX CONCURRENTLY "payment_attempts_trgm_search_idx_new"
  ON "payment_attempts" USING gin (
    "reference" gin_trgm_ops,
    "provider_reference" gin_trgm_ops,
    "gateway_reference" gin_trgm_ops,
    "network_reference" gin_trgm_ops
  ) WITH (fastupdate = on, gin_pending_list_limit = 16384);

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_trgm_search_idx";
ALTER INDEX "payment_attempts_trgm_search_idx_new"
  RENAME TO "payment_attempts_trgm_search_idx";

RESET lock_timeout;
```

Acceptance:

- Search tests pass, including Arabic, short-term and merchant-scoped cases.
- `EXPLAIN ANALYZE` on populated data (all reference columns filled) shows no sequential scan on
  `payment_attempts` for a full idempotency key or a rare reference.
- The admin transactions list search still works (it does not search this column).

Rollback: a new migration restoring the 5-column index, and revert the code.

### Task 2: drop unused indexes (F2)

Candidates:

| Index | Why it is a candidate | Check first |
|---|---|---|
| `idx_payment_attempts_provider_created` | The merchant360 filter casts the column to text, so it cannot use this index for that filter | Report engine and dynamic filters on `provider_source` or `provider_environment` |
| `payment_attempts_merchant_id_status_created_at_idx` | 0 scans in the R5 profile | Merchant and admin lists filtered by merchant and status |
| `payment_attempts_status_next_check_at_idx` | The poll claim fits `..._active_poll_partial_idx` | It had 88 scans in R5: find which queries |

For each one:

1. Search the whole workspace for queries it could serve.
2. Run those queries with `EXPLAIN (ANALYZE, BUFFERS)` on the 500k-row dataset, with and without
   the index. Dropping it inside a rolled-back transaction is fine on a local copy.
3. Drop it only if no query gets meaningfully slower. Otherwise keep it and say why.

Migration `20261226091000_drop_unused_attempt_indexes`: `-- pgw:no-transaction`, a `lock_timeout`,
and `DROP INDEX CONCURRENTLY IF EXISTS` for the approved ones only. Put each index's original
`CREATE INDEX` statement in the report as the rollback.

### After tasks 1 and 2 (required repo upkeep)

- Update `db/migrations.sha256`, the schema snapshot and generated schema files.
- Update the trigram index fingerprint in `db/sql-only-objects.allowlist.json`
  (`core-rs schema check-sql-objects`, see `--help` for writing fingerprints).
- Index-only changes did not bump the schema version before. Confirm that with the schema gate.
- Update the relevant `project-design/parts/**` files and `project-design/TRACKER.md`.

### Task 3: connection ping (F3)

In `crates/pg-db/src/pool.rs`, `connect_pool`:

```rust
use sqlx::Connection; // for ping()

const PING_AFTER_IDLE: Duration = Duration::from_secs(30);

// on PgPoolOptions:
.test_before_acquire(false)
.before_acquire(|conn, meta| {
    Box::pin(async move {
        if meta.idle_for > PING_AFTER_IDLE {
            conn.ping().await?;
        }
        Ok(true)
    })
})
```

Risk: after a database restart or dropped connection, one request per recently used connection can
fail instead of reconnecting silently. Before keeping this change:

- Test it by running `pg_terminate_backend` on pool connections under load.
- Confirm that a failure right after a successful rail call leaves the attempt recoverable by the
  existing workers, with balanced ledger entries and no double posting.

Keep it only if both pass and `pg-bench` shows a repeatable gain. Otherwise revert.

### Task 4: explain the `merchants` FK lookups (F4, investigation only)

- On a local stack, set `pg_stat_statements.track = all`, reset the stats, and run exactly 1,000
  payments with workers running.
- Count calls of the `FOR KEY SHARE` query on `merchants`, per payment.
- Find the source with `auto_explain` (`log_analyze`, `log_triggers`, `log_nested_statements`).
- Report the table, constraint and statement responsible. **Do not remove any foreign key.**

### Optional, later: PGO

Try a profile-guided build of `core-rs` using `pg-bench` as the training load. Report CPU per
payment before and after. Do not change the deploy pipeline without approval.

## 3. Out of scope

- A separate search side table (tested: no WAL saving).
- Rewriting JSON or row decoding without a CPU profile that points there.
- Dropping `payment_attempts_merchant_rail_idx` or any unique or primary key index.

## 4. Final gate and report

```bash
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- routes check
sha256sum -c tests/golden-vectors/MANIFEST.sha256
cd ..
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
```

The final report must list, per task: what changed, before and after numbers, what was not
verified, and anything reverted. A result within run-to-run noise counts as "no gain".
