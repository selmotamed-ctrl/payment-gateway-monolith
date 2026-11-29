# `db/audit` — audit-database migrations (P10-T02)

The audit database is not Prisma-managed. Its DDL now lives in two versioned migrations and is
applied by `core-rs migrate audit deploy` (or `migrate audit status`), which keeps a small
`schema_migrations` table instead of `_prisma_migrations`.

| Migration | Contents |
| :--- | :--- |
| `20261129130000_audit_database_bootstrap` | `audit_records`, indexes, least-privilege writer role (`gw_audit_writer` by default) |
| `20261129130100_audit_integrity` | gap-free hash-chain trigger, `verify_audit_chain()`, immutability trigger, grants |

Both scripts are idempotent, so a database provisioned by the TypeScript deploy engine is adopted
in place: `schema_migrations` is created if absent, every migration runs, and `ON CONFLICT (name)`
updates the history row on a retry. A database left behind by a failed run is repaired by running
the same command again; `--reapply` additionally clears an interrupted row and replays every
migration.

```bash
core-rs migrate audit deploy --database-url "$AUDIT_DATABASE_URL" --json
core-rs migrate audit status --database-url "$AUDIT_DATABASE_URL" --check
core-rs migrate lint --history audit
```

`schema_migrations.id` is `UUID`; the migrator binds the generated id as text and casts the
placeholder (`$1::uuid`) in both the insert and the interrupted-row delete. Without the cast
PostgreSQL rejects the history write with
`column "id" is of type uuid but expression is of type text`.

Checksums are Prisma's; `migrations.sha256` covers both scripts and `lint-baseline.json` is empty
because these are new, reviewed migrations. Do not edit a released migration; add a new directory.
