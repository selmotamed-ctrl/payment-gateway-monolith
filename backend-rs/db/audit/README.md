# `db/audit` — audit-database migrations (P10-T02)

Reserved. The audit database DDL is currently rendered inline by
`deploy/provisioners/auditAndLogDbProvisioner.ts` (`AUDIT_DB_BASE`: roles, the append-only chain
trigger, `verify_audit_chain()`, indexes) and executed by the deploy engine. DEV-071 records the
temporary duplication.

P10-T02 will move that DDL into numbered migrations here (`NNNNNNNNNNNNNN_name/migration.sql`) and
run them with the same `core-rs migrate deploy --dir db/audit/migrations` protocol. Audit/log
databases are not Prisma-managed, so P10-T02 will add a small `schema_migrations` variant instead of
`_prisma_migrations`. Do not add SQL to this directory before that decision.
