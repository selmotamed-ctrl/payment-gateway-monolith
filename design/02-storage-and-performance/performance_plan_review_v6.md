# Review of plans v2–v5, and what to do first (v6)

Repo checked at `003a5dc` (no `backend-rs/` changes since the plans' `3c3c6c47`).
This file replaces the **execution order** in v2–v5. Use those files as a backlog of leads, not as
instructions. Their throughput targets are projections; none has been measured.

## 1. Verdict

| Plan | Use it for | Problem |
|---|---|---|
| v2 | Regressions and index leads. The best of the four | Its main lock fix does not work by itself (§3) |
| v3 | Log database routing, outbox and ledger leads | Large redesigns; one false "no readers" claim |
| v4 | Worker, webhook, auth and gauge bugs | Mixes real bugs with a new architecture |
| v5 | Screening bug, deploy configuration | Replaces the ledger again; changes a money invariant |

The ledger is redesigned three times (v2 single statement, v3 stored function, v5 in-memory
sequencer), each replacing the last. Do not start any of them yet.

## 2. Verified

Measured on PostgreSQL 18 with the repo schema, 1 CPU, synthetic rows. Ratios matter more than
milliseconds.

| # | Finding | Evidence |
|---|---|---|
| V1 | `WHERE a.id::text = $1` (`routes/checkout/service.rs:488`, runs on every engine build) cannot look up the primary key | 150k rows: 22 ms, about 585 buffers, against 0.055 ms and 4 buffers |
| V2 | `insert_transition_outbox` (`pg-flow-engine/.../store.rs`) checks `NOT EXISTS` on `aggregate_id`, which has no index | 300k rows: 55 ms sequential scan, 0.055 ms with an index |
| V3 | The outbox pruner deletes at most 5,000 rows per 60 s (`pg-workers/src/outbox.rs`), about 83/s per relay | Read in code |
| V4 | The finalize row lock blocks `FOR KEY SHARE` even under `FOR NO KEY UPDATE` | Two-session test, see §3 |
| V5 | `FoundationGauges` sums `journal_lines` for every account shard, with no time bound, every 15 s | Read in code (`metrics_gauges.rs`) |
| V6 | Merchant tax ID, phone and card alias after the first identifier are screened as **names** | Read in code (`pg-guard/src/pipeline.rs`, about line 1980) |
| V7 | `bcrypt` runs without `spawn_blocking` | Read in code (`merchant/auth_writes.rs`) |
| V8 | The webhook sender builds a new HTTP client for every POST | Read in code (`worker_transports.rs`) |
| V9 | The `io_uring` probe tests that a file exists, not its value | `storage/postgres.rs:786` |

**V2 and V3 together are the most serious.** No plan connects them. At 2 or more outbox rows per
payment, a sustained rate above about 40 payments/s outgrows the pruner. The table then grows without
limit, and every successful payment scans it inside the finalize transaction.

## 3. Corrections before an agent acts

1. **The lock fix needs two changes.** Finalize sets `ledger_entry_id`, which has a non-partial unique
   index. PostgreSQL then takes the stronger `FOR UPDATE` lock anyway.

   | Test | Concurrent `FOR KEY SHARE` |
   |---|---|
   | Update `status` only | not blocked |
   | Also set `ledger_entry_id` | **blocked** |
   | Same, unique index made partial | not blocked |

2. **The 36x step-log stall is an inference.** It compares two different benchmark runs. Fix the lock,
   then measure.
3. **v3: `rm_ledger_daily_balances` does have readers.** `db/report-schema-catalog.json` exposes it to
   the report engine. Making it asynchronous can make reports stale.
4. **v5: `wal_compression = lz4` is already the deploy default** (`storage/settings.rs`).
5. **v2: the cast in `catalog.rs:8235` is on `gateway_versions`,** a small table. It is not urgent.
6. **Round 1 (mine): the pool snippet never pings.** `idle_timeout` is 30 s and so was my threshold.
   Use a 15 s threshold, or raise `idle_timeout`.
7. **v4: do not replace webhook DNS pinning with one shared client.** Cache one client per
   (host, pinned address, TLS identity), as `pg-egress` `client_for` already does.

## 4. Patterns, and what they add

| Pattern | Seen in | Action |
|---|---|---|
| A query quietly stops using an index | V1, V2 | Buffers-per-call check (§6) |
| Fixed batch plus fixed sleep becomes a hard throughput cap | V3, v4's worker list | For every worker, compute batch / interval and compare with the arrival rate. Drain until a short batch |
| Work that grows with all history | V2, V5, v4's netting and health workers | Bound by checkpoint, time range or rollup |
| Gains lost within weeks | v2's eight regressions after R10 | Run §6 in CI |

## 5. Order of work

Follow `AGENTS.md`, one commit per task, never edit a released migration, never lower durability.

### Batch A: small fixes, do now

**A1.** `service.rs:488`: use `WHERE a.id = $1::uuid`.

**A2.** Index the outbox lookup (`-- pgw:no-transaction`):

```sql
DROP INDEX CONCURRENTLY IF EXISTS "outbox_events_aggregate_id_idx";
CREATE INDEX CONCURRENTLY "outbox_events_aggregate_id_idx"
  ON "outbox_events" ("aggregate_id");
```

Keep the `NOT EXISTS` checks. Removing them needs a separate proof that no other path can insert twice.

**A3.** Prune in a loop until a batch returns fewer than 5,000 rows, with a per-tick time budget.
Accept: under load, the count of processed rows older than the retention time returns to zero.

**A4.** Lock fix, both parts in one task:

```sql
-- pgw:no-transaction
DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_ledger_entry_id_key_new";
CREATE UNIQUE INDEX CONCURRENTLY "payment_attempts_ledger_entry_id_key_new"
  ON "payment_attempts" ("ledger_entry_id") WHERE "ledger_entry_id" IS NOT NULL;
DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_ledger_entry_id_key";
ALTER INDEX "payment_attempts_ledger_entry_id_key_new"
  RENAME TO "payment_attempts_ledger_entry_id_key";
```

Then change `FOR UPDATE OF pa` to `FOR NO KEY UPDATE OF pa` (`store.rs:560`). No foreign key
references this column. Add a two-session test. Run the double-confirm tests.

For A2 and A4, update the schema snapshot, `migrations.sha256` and the SQL-only allowlist as needed.

### Batch B: real, needs care and tests

- **B1.** V6 screening identifiers. This is a compliance correctness bug, so fix it on its own and
  get the matching rules reviewed.
- **B2.** V7: `spawn_blocking` behind a semaphore.
- **B3.** V5: compute only rows after the checkpoint, and keep the full check as a daily job or drill.
- **B4.** V8: pinned-client cache (correction 7).
- **B5.** V9: read the sysctl value. Treat a missing file according to kernel support.
- **B6.** Pool ping (correction 6) and the trigram and unused-index tasks from the round 1 plan.
- **B7.** v2's trigger `UPDATE` fast path and ledger shard-lock loop. Confirm each in code and by
  statement counts first. I did not verify them.

### Batch C: only if a profile still points there

`attempt_step_logs` in the log database, fewer commits per journey, removing redundant indexes on
other tables, PGO, PostgreSQL settings (one at a time, measured on the target disk).

### Not now

| Proposal | Reason |
|---|---|
| Call the rail before writing anything (v4) | A crash leaves a rail-side session with no record, and its webhook finds no attempt |
| In-memory authoritative ledger (v5) | New failure modes around money, fencing and recovery |
| `BIGINT` money (v5) | Changes an invariant across the whole system |
| Active/history table split (v3) | Rewrites every reader of `payment_attempts` |
| Single merged binary (v5) | Removes the process secret boundary |
| Custom wire protocol, compiled flow engine, `pgrx` | High complexity, no profile justifying them |
| Dropping ledger foreign keys (v3) | Trades a safety net for unmeasured speed |

## 6. Guard against losing gains

On a seeded database of at least 500k attempts, reset `pg_stat_statements`, run `pg-bench`, then:

```sql
SELECT calls,
       (shared_blks_hit + shared_blks_read) / calls AS buffers_per_call,
       left(query, 160) AS query
FROM pg_stat_statements
WHERE calls > 100
ORDER BY 2 DESC
LIMIT 20;
```

Fail CI when a hot-path statement exceeds its budget (start at 100 buffers, with a short allowlist for
batch writes). V1 and V2 would both exceed it. Also record commits and WAL bytes per payment, and fail
on a rise above run-to-run noise.

## 7. Report back

Per task: what changed, numbers before and after, what was not verified, and anything reverted.
