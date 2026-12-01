# Database audits (S-DB-07, S-DB-08, S-DB-09)

Read-only SQL that decides whether a database change from
[`design/14-rust-port/04_database_v2.md`](../../../design/14-rust-port/04_database_v2.md) §2.3 and §3 is safe to
apply. Nothing here writes: every script opens `BEGIN TRANSACTION READ ONLY` and PostgreSQL refuses a write
inside that transaction. No script adds, drops or validates a constraint.

Run them with the owner/migration connection of the database under review, never through PgBouncer's transaction
pool (a long analytical query there holds a server connection and defeats the pool). `psql` is enough:

```bash
psql "<owner-or-migration-connection-string>" -v ON_ERROR_STOP=1 -f backend-rs/db/audits/constraint-candidates.sql
psql "<owner-or-migration-connection-string>" -v ON_ERROR_STOP=1 -f backend-rs/db/audits/updated_at-null.sql
psql "<owner-or-migration-connection-string>" -v ON_ERROR_STOP=1 -f backend-rs/db/audits/index-usage.sql
```

Each script sets `TIME ZONE 'UTC'`, because many timestamp columns are `timestamp(3)` without time zone and a
read-only session is the one place where the session time zone is not already pinned by the application.

## `constraint-candidates.sql` (S-DB-07)

Reports the data state behind the missing foreign keys and CHECKs:

| Section | What it decides |
| :--- | :--- |
| `presence` | which referenced tables exist (an older schema skips cleanly) |
| `fk-candidate` | nullable/orphan counts for `payment_attempts.wallet_id`, `wallet_gl_account_id`, `reconciliation_items.gateway_id`, `gl_shard_repairs.actor_id`, `approval_request_id`, and the TEXT/UUID problem of `reconciliation_items.operator_case_id` |
| `check-candidate` | total = requested + surcharge, negative amounts, wallet-snapshot consistency |
| `currency-check` | rows that would fail `currency ~ '^[A-Z]{3}$'` |
| `status-values` | distinct free-text statuses and modes (write a CHECK only after reviewing them) |
| `shard-seq` | pre-genesis rows versus the `shard_seq > 0` NOT VALID constraint |
| `fk-blockers` | one number: how many orphan rows block the five plain UUID foreign keys |

A `rows_orphan` or `violating_rows` count must be 0 (or explained by a documented NULL/legacy rule) before the
constraint is added. Add the constraint as `NOT VALID` first, then `VALIDATE CONSTRAINT` in a separate migration
after this audit is clean.

## `updated_at-null.sql` (S-DB-09)

Verifies the state created by `20261130140000_db_integrity_hardening`:

* every mutable table with `updated_at` has the `pgw_touch_updated_at` trigger and a column DEFAULT;
* no mutable column is of a type other than `timestamp`/`timestamptz`;
* no row has a NULL `updated_at`, a future value, or a value before `created_at`.

`journal_entries`, `journal_lines` and `audit_log` are listed as `is_append_only = true` and are not scanned: their
UPDATE guards make the trigger meaningless and the partitioned journal is expensive to scan. `schema_versions` is
the one SQL-only system table with `updated_at`; every migration sets it explicitly, so it is listed as
`is_system_table = true` and exempt. The `missing-*` sections and the `summary` counters must be empty/zero for
every other table.

## `index-usage.sql` (S-DB-08)

Prints the 14-day evidence needed before dropping an index on `payment_attempts` or `background_jobs`:

* whether `pg_stat_database.stats_reset` is old enough for `idx_scan = 0` to mean anything;
* write activity (inserts, updates, HOT updates, dead tuples) and vacuum/analyze recency;
* every index with size, scans and definition, marking unique/primary indexes;
* unused non-unique candidates, prefix/duplicate indexes and their definitions;
* `reloptions` (the `fillfactor = 80` recommendation) and the index count;
* the upper bound of reclaimable bytes.

`idx_scan = 0` is only half of the rule. An index that no counter used in 14 days can still be required by a rare
plan, so pair this report with the route parity suite under `auto_explain` (or `EXPLAIN (ANALYZE, BUFFERS)` of the
real list queries), and measure insert/update latency and WAL bytes per attempt before and after the drop.

## Test

`core-back/test/db-integrity-migration.test.ts` checks the migration text and the audit files without a database.
It can additionally execute all three scripts against a migrated, current **test** database:

```bash
cd core-back
PGW_RUN_DB_AUDITS=1 bun test test/db-integrity-migration.test.ts
```

The opt-in env var keeps the normal suite fast: the scripts scan whole tables and are meant for an off-peak run,
not for every test invocation. The scripts require the current schema (they reference columns added through schema
version 47); an older database should be migrated first.
