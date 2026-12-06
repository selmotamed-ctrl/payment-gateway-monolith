# CI failure and checkout-optimization audit — 2026-12-06

Scope: the latest `master` commit `8a79c973` ("Optimize checkout stress path: direct DB, sharded
projection, AML indexes/caches") and the GitHub Actions run it triggered.

## CI evidence

GitHub Actions run **`47668145883`** (`CI`, `master`, `8a79c973`) completed with **failure**.

The fix commit `79f444cb` was pushed as run **`47685762610`**; that run completed **success**
(`design`, `tests-workspace`, `rust`, `ui`, the four frontend builds, both unit-test jobs,
`uat-studio` and `codespaces` all green). The `rust` job passed the schema gates, the full
`cargo nextest` suite and the doc tests.

| Job | Job id | Failing step | Result |
| :--- | ---: | :--- | :--- |
| `tests-workspace` | `146140770375` | 6. Root Vitest suite | 2 failed / 632 passed (`unit/migrations-contracts.test.ts`) |
| `rust` | `146140770695` | 13. Apply migrations and verify PostgreSQL 18 schema gates | `schema snapshot --check` failed after `migrate deploy` |

### Failure 1 — stale migration contract literals

```
AssertionError: expected [ …(60) ] to have a length of 59 but got 60
AssertionError: expected '//! Imported Prisma migration history…' to contain '59,'
```

`8a79c973` added the 60th migration
(`20261206150000_ledger_projection_shards_and_hot_indexes`) and updated the Rust history test to
60, but `tests/unit/migrations-contracts.test.ts` still pinned `59`, the old last migration name
and a 60-line manifest (59 migrations + `migration_lock.toml`). The manifest itself already had
the correct 61 lines.

The same stale count existed in `backend-rs/bins/core-rs/tests/migrate_pg.rs` (six assertions
pinned 59/58 migrations). It would have failed the `rust` job's `cargo nextest` step after the
snapshot gate was fixed.

**Fix:** the TypeScript test now derives the expected count from the migration directory and checks
the manifest against it, and checks the last name in the Rust history instead of a hard-coded
literal. The Rust migration test now pins 60/59. A future migration cannot fail the TypeScript test
merely because a number was not updated by hand; the Rust history test remains the intentional
pin.

### Failure 2 — schema snapshot generated from a development-only table shape

The rust job applied all 60 migrations to a fresh PostgreSQL 18.7 database and then ran:

```
core-rs schema snapshot --check
SQL_OBJECT_CHECK_FAILED: live schema differs from backend-rs/db/schema-snapshot.sql
```

Reproduced locally on a fresh PostgreSQL 18.6 database (`pg_repro_snapshot`) after
`core-rs migrate deploy` (60 migrations, schema 48). The complete diff was one line:

```diff
-    shard_id smallint DEFAULT 0 CONSTRAINT rm_ledger_daily_balances_shards_shard_id_not_null NOT NULL,
+    shard_id smallint DEFAULT 0 NOT NULL,
```

Root cause: the committed snapshot was regenerated on a development database where
`rm_ledger_daily_balances` had briefly been created as `rm_ledger_daily_balances_shards` and then
renamed by the migration's compatibility `DO` block. PostgreSQL 18 keeps the auto-generated
NOT NULL constraint name from the temporary table (`..._shards_shard_id_not_null`). A fresh
database runs `ALTER TABLE ... ADD COLUMN shard_id ... NOT NULL` instead; `pg_dump` 18.6 prints no
name and 18.7 prints `rm_ledger_daily_balances_shard_id_not_null`. The snapshot check therefore
depended on how the table had been built and on the `pg_dump` minor version.

**Fix:** `normalize_pg_dump` now removes auto-generated `*_not_null` constraint names while
keeping the `NOT NULL` keyword, and `db/schema-snapshot.sql` was regenerated from a fresh
migrated database. The check is now independent of the table-creation path and the `pg_dump`
minor version.

## Additional audit findings

| # | Finding | Severity | Action |
| :--- | :--- | :--- | :--- |
| 1 | The route daily-total cache key used the **UTC hour** (`timestamp / 3600`). For a gateway timezone whose offset is not a whole hour (e.g. `Asia/Kolkata`, +05:30) the previous local day's totals stayed cached for up to 30 minutes after local midnight. | medium (daily-cap eligibility) | Fixed: the key is the **local business date** via `chrono-tz`, so it changes exactly at the gateway's local midnight. A regression test covers Tripoli and Kolkata. |
| 2 | The cache comment and the optimization report said the daily total is "visibility-only / never the money authorization". The value also feeds the daily-cap eligibility check in `route_exclusion`, so a 1 s TTL can delay a cap boundary by up to 1 s. | low (documentation) | Corrected the code comment and the report; `ROUTE_DAILY_TOTAL_CACHE_MS=0` disables the cache for an exact boundary. |
| 3 | `projection.rs` said "the `rm_ledger_daily_balances` **view** sums the shards"; the summing object is `rm_ledger_daily_balances_summary`, and the base table is the sharded table. Readers of the base table must group by the original grain. | low (documentation) | Corrected. |
| 4 | The data-schema part still said the SQL-only allowlist fingerprints **525** objects; the new summary view makes it **526** (verified by `schema check-sql-objects --strict`). | low (documentation) | Corrected in the part; the generated design/status were regenerated. |
| 5 | The AML 24-hour window is cached for 1 s per merchant/application/currency. Attempts created in the current second are not counted until the cache expires; the AML velocity stage and other rules still run on every attempt, and `AML_WINDOW_CACHE_MS=0` disables the cache. | accepted trade-off (documented) | No code change; the part already records the trade-off. |
| 6 | `merchant_events_default_dedupe_idx` exists only on the current default partition. The table has no partition-creation path today; a future one must create the same index on each partition. | accepted (maintenance note) | Documented in the migration and the optimization report. |
| 7 | The two `payment_attempts` AML indexes use `CREATE INDEX CONCURRENTLY` inside a `-- pgw:no-transaction` migration. A failed concurrent build leaves an `INVALID` index with the final name, and `IF NOT EXISTS` will not rebuild it on retry. | accepted (operational) | The migration lint and the existing `20261130140000_db_integrity_hardening` comment already call for `pg_index.indisvalid`; no change in this pass. |
| 8 | The two `admin_extras` KYB content tests selected `SELECT id FROM merchants LIMIT 1` and attached their document to another test's merchant; that test's cleanup then failed on the `kyb_documents_merchant_id_fkey` RESTRICT when the parallel suite ran. | test isolation flake | The tests now create and delete a dedicated merchant. |
| 9 | `detail_routes_match_the_path_template_and_authorize` selected a dispute row owned by another parallel test; the row could be deleted between the SELECT and the detail call. | test isolation flake | It retries a fresh row and always exercises the missing-row 404 path. |

## Safe optimizations implemented

1. **Snapshot normalization** (root fix for failure 2). The `NOT NULL` keyword stays; only the
   generated constraint name is dropped. This removes a class of false CI failures caused by
   transient development table shapes.
2. **Migration-contract test derives its counts** from the directory/manifest and the last history
   name, so adding a migration no longer requires editing a second literal in the test.
3. **Local-date cache key** for route daily totals (correctness fix, no extra query; the timezone is
   parsed once per call with the already-compiled `chrono-tz` workspace crate).
4. **Documentation accuracy** for the cache semantics, the projection view name and the SQL-only
   object count.

No money path, ledger posting SQL, API contract, migration semantics or index definition was
changed.

## Verification

All commands ran locally against a fresh PostgreSQL 18.6 database migrated from the committed
history (60 migrations, schema 48) plus a migrated audit/log database, with Valkey on `127.0.0.1:6379`.

| Command | Result |
| :--- | :--- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `core-rs migrate lint` | 60 checked, 0 failing |
| `core-rs routes check` | 653 routes |
| `core-rs schema check-sql-objects --strict` | 526 checked, 0 missing, 0 drifted, 0 unfingerprinted |
| `core-rs schema snapshot --check` | matches (`716,764` bytes) |
| `core-rs schema codegen --check` | 157 tables / 131 enums / 2,060 columns; 153 models match |
| `cargo test -p pg-guard -p pg-ledger -p pg-workers --lib` | 72 + 38 + 343 pass |
| `cargo test -p pg-ledger --test live_pg` | 16 pass |
| `cargo test -p core-rs --lib` | 1,288 pass / 1 ignored (standalone) |
| `cargo test -p core-rs --test migrate_pg` | 6 pass (after the 60/59 assertion fix) |
| `cargo test -p pg-bench` | 17 pass |
| `tests` root Vitest | 634 pass |
| `bun scripts/project-design/build.ts --check` / `check.ts` | pass |
| `git diff --check` | pass |

The final full `cargo test --workspace --no-fail-fast` run passed: **169 test binaries, 0
failures**. The earlier attempts exposed and then fixed three test-only issues: the stale 59/58
assertions in `migrate_pg`, the KYB content tests attaching a document to another test's merchant,
and the dispute detail test selecting a row another test deletes. `cargo test --workspace --doc`
also passed. An earlier run was stopped by the host disk filling with 63 GB of incremental
artifacts, not by a test failure; the final runs used `CARGO_INCREMENTAL=0`.
