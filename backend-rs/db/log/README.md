# `db/log` — log-database migrations (P10-T02)

The log database is not Prisma-managed. Its DDL lives in two versioned migrations and is applied
by `core-rs migrate log deploy` (or `migrate log status`), which keeps a small `schema_migrations`
table instead of `_prisma_migrations`.

| Migration | Contents |
| :--- | :--- |
| `20261129130000_log_database_bootstrap` | partitioned `attempt_step_logs` / `http_access_logs`, indexes, writer role (`gw_log_writer` by default) |
| `20261129130100_log_default_partitions_and_alerts` | DEFAULT partitions, `log_partition_alerts`, `pgw_ensure_log_partitions`, `pgw_repair_log_default_partition`, compatibility `ensure_log_partitions` |

Both scripts are idempotent, so an existing database is adopted in place. The migrator records the
history row first (autocommit for a `-- pgw:no-transaction` file), so an interruption leaves a
visible row; a retry updates it through `ON CONFLICT (name)`, and `--reapply` clears the interrupted
row and replays every migration. The history table is shared with the audit migrator; the same
text-to-uuid cast (`$1::uuid`) is required and is covered by a regression test.

```bash
core-rs migrate log deploy --database-url "$LOG_DATABASE_URL" --json
core-rs migrate log status --database-url "$LOG_DATABASE_URL" --check
core-rs migrate lint --history log
```

`migrations.sha256` covers both scripts and `lint-baseline.json` is empty because these are new,
reviewed migrations. Do not edit a released migration; add a new directory.
