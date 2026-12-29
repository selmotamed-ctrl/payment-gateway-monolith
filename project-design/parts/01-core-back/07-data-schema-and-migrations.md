---
id: core.data
title: Data Schema and Migrations
status: implemented
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - backend-rs/db/migrations/**
  - backend-rs/db/migrations.sha256
  - backend-rs/db/schema-snapshot.sql
  - backend-rs/db/sql-only-objects.allowlist.json
  - backend-rs/db/lint-baseline.json
  - backend-rs/crates/pg-types/src/generated/**
  - backend-rs/bins/core-rs/src/migrate/**
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/crates/pg-db/src/**
  - backend-rs/crates/pg-ledger/src/projection.rs
  - backend-rs/db/migrations/20261217090000_provider_identity_and_plane_policy
  - backend-rs/db/migrations/20261217091000_provider_identity_indexes
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/core-rs/src/seed/data/emulator/**
  - backend-rs/bins/core-rs/src/seed/fake_rails.rs
  - backend-rs/bins/core-rs/src/seed/blueprints.rs
  - tests/unit/migrations-contracts.test.ts
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#7-database-schema
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#5-database-schema
  - design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md#4-database-schema
  - design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#4-segment-3--postgresql-18-ddl-partialcoveringgin-indexes--dedicated-auditlog-schemas
tests:
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
  - backend-rs/bins/core-rs/tests/seed_base_db.rs
  - backend-rs/bins/core-rs/tests/seed_sandbox_providers_db.rs
  - backend-rs/crates/pg-db/tests/live_pg.rs
  - backend-rs/crates/pg-ledger/tests/live_pg.rs
  - tests/unit/migrations-contracts.test.ts
gaps:
  - The migration history is forward-only; there are no down migrations. Recovery is restore/PITR or a new forward migration.
  - Schema 54 is the current version constant (window `[51,54]`), with 83 migrations, 158 models/tables, 133 enums and 544 fingerprinted SQL-only objects regenerated for the provider-identity/plane-policy, object-storage plane-isolation, crypto-profile tolerance and Sandbox refund operation migrations.
  - Migration `20261217090000_provider_identity_and_plane_policy` performs a destructive cleanup/backfill for pre-existing development databases: it deletes non-plane `gateway_environments`/`gateway_auth`/`credential_sets` rows, backfills classification from URLs/plane heuristics, and fails with `PROVIDER_POLICY_VIOLATION` on a Live database containing legacy Fake Rails gateways without testing-server flags. Fresh provisioning/reseed is the supported upgrade path for legacy dev data; a reviewed production-shaped data migration is not implemented.
  - `20261217120000_object_storage_plane_isolation` adds execution-plane columns/defaults/fence triggers and GC claim recovery to `storage_objects`/`storage_object_locks`/`storage_object_access_logs` and safely backfills populated `storage_object_access_logs` with trigger disable/re-enable plus dynamic plane defaults before dropping defaults; pre-schema-52 blobs on disk need the documented vault rebuild/copy procedure because legacy rows lack plane namespaces.
  - `20261217130000_crypto_profile_tolerance_seconds` adds `crypto_profiles.tolerance_seconds INTEGER NOT NULL DEFAULT 300` with a 0–86400 check constraint.
  - Legacy tables use `timestamp(3)` without time zone; new/Evolution tables use `timestamptz(3)`. `core-rs schema list-naive-timestamps` reports the remaining naive columns by relation size.
  - The SQL-only allowlist fingerprints the reviewed objects (544; exact list in `db/sql-only-objects.allowlist.json`); a changed definition with the same name is detected only when the fingerprint changes, not by a semantic diff.
  - The generated metadata/codegen is a compatibility bridge; there is no runtime Prisma client. Fake Rails has its own separate PostgreSQL schema (`fake-rails-rs/migrations/postgres/0001_init.sql` through `0004_portal_security_lifecycle.sql`, LATEST_POSTGRES_VERSION=4; SQLite dev schema version 9) outside the core migration history.
---

# Data Schema and Migrations

## Checkout window lifecycle

Migration `20261228110000_checkout_window_abandonment` adds bounded application-managed `checkout_open_views` and `checkout_closed_views` text arrays and a nullable UTC `checkout_abandon_at` timestamp to payment_attempts. Existing rows remain unscheduled.

## 1. Purpose and scope

This part owns the PostgreSQL 18 relational model, the committed migration history, the schema-version gate, the SQL-only object/fingerprint gates and the deterministic seeders.

As-built:

- **schema version 55** (`REQUIRED_SCHEMA_VERSION` in `pg-types::generated::meta`, consumed by `pg-db`);
- **91 migrations** in `backend-rs/db/migrations` (+ `migration_lock.toml`);
- **160 modeled tables / 164 live tables** and **133 enums** (generated metadata and catalog agree);
- **544 fingerprinted SQL-only objects** (triggers, functions, views, constraints/indexes that the metadata cannot express; current count is regenerated in `sql-only-objects.allowlist.json`).

The generated `appendices/schema-catalog.md` and `migration-catalog.md` are authoritative for the per-table and per-migration lists. The canonical DDL snapshot is `backend-rs/db/schema-snapshot.sql`.

It does not own domain state machines, ledger templates, API behaviour or storage adapters. Those are `02-engine.md`, `03-ledger.md`, `06-storage-engine.md`.

## 2. Design intent (extracted and synthesized from ./design)

- PostgreSQL 18 is the only runtime database; money is `DECIMAL(18,4)`/`Decimal`, never floating point.
- Payments, ledger entries, outbox and audit rows are written atomically.
- The ledger is append-only, partitioned by month and enforced by constraints/triggers.
- Maker-checker is a database-enforced rule, not only an application convention.
- Migrations are versioned, checked at boot and safe on a populated database.
- Read models and the dedicated audit/log databases are separate physical targets.
- Every migration is forward-applicable; there are no down migrations.

## 3. As-built architecture

### 3.1 Schema ownership and generated metadata

There is no runtime Prisma schema/client. The source of truth is the SQL migration history plus the catalog snapshot:

| Artifact | Role |
| :--- | :--- |
| `backend-rs/db/migrations/**` | forward-only migration history (Prisma-shaped names/checksums) |
| `backend-rs/db/migrations.sha256` | checksum manifest |
| `backend-rs/db/schema-snapshot.sql` | canonical DDL snapshot; `core-rs schema snapshot --check` |
| `backend-rs/db/sql-only-objects.allowlist.json` | reviewed fingerprints for objects not expressible in metadata (544) |
| `backend-rs/db/lint-baseline.json` | allowed findings for the imported history (155) |
| `backend-rs/crates/pg-types/src/generated/{meta,models,enums}.rs` | 158 table metadata entries, 158 model structs and 133 enums generated from the live catalog |
| `backend-rs/db/schema/introspected.rs` | read-only catalog introspection (`schema codegen`) |

`core-rs schema codegen [--check] [--write-pg-types]` diffs the live catalog against the committed metadata; `schema snapshot --check` verifies the DDL snapshot; `schema check-sql-objects --strict` verifies every trigger/function/view/fingerprint. CI runs all three. The snapshot normalizer drops auto-generated `<table>_<column>_not_null` constraint names (the `NOT NULL` keyword stays), because PostgreSQL 18 `pg_dump` emits those names for columns created with the table but not for columns added by `ALTER TABLE`, so the check must not depend on how a table was built.

### 3.2 Schema version and boot gate

`REQUIRED_SCHEMA_VERSION = 52`. `schema_versions` is a single row (`id = 1`), updated by the migration that introduces a schema change. The boot gate (`pg_db::assert_schema_compatible`) accepts `[51, 52]`:

- N−1 is the rolling-deploy window: the new binary may run while the previous schema is still applied;
- older/newer versions are refused with `SCHEMA_VERSION_INCOMPATIBLE have=X need=[51,53]` (or `have=missing`);
- a missing table/row is refused, not treated as empty;
- migrations run before a deploy starts the new binary; the seeders also call `ensure_schema_version`.

Later migrations added objects inside the 48 window, then schema-49 access roles, schema-50 additions, schema 51 (`20261217090000_provider_identity_and_plane_policy` adds explicit provider classification/immutability/plane-policy triggers, owner-only `system_execution_plane`, unconditional fences, channel execution-plane binding and attempt/wire-log/route snapshots and sets `schema_versions.version = 51`; `20261217091000_provider_identity_indexes` adds the supporting indexes) schema 52 (`20261217120000_object_storage_plane_isolation` adds `execution_plane` columns/defaults/immutable fence triggers and GC claim recovery to the object-storage control-plane tables and sets `schema_versions.version = 52`) schema 53 (`20261217130000_crypto_profile_tolerance_seconds` adds `crypto_profiles.tolerance_seconds` with default 300 and a 0–86400 check) and schema 54 (`20261218100000_sandbox_refund_operations` adds durable Sandbox refund operation columns/checks and concurrent indexes on `adjustments`; see §3.3 phase table).

### 3.3 Migration history in phases

The history is generated in the migration catalog; the phases are:

| Phase | Migrations | What they add |
| :--- | :--- | :--- |
| Baseline (schema 7–8) | `20261103000000_postgres18_init`, `…120000_storage_engine`, `…130000_cqrs_read_models`, `…180000_storage_hardening` | tables/enums/FKs, trigram/BRIN/covering indexes, `rm_merchant_daily_stats`/`rm_route_daily_volumes`, `journal_lines` monthly partitions + `ensure_journal_line_partitions` |
| Read/write optimisation | `20261104090000_db_read_write_optimisation` | index consolidation, worker-claim partial indexes, audit/outbox lease columns |
| Security baseline | `20261104120000_mfa_challenges`, `20261108100000_session_revocations`, `20261105090000_append_only_ledger_guards`, `20261105130000_statement_unique_source_file_hash` | MFA challenges, durable revocations, append-only roles/triggers, per-source statement hash |
| Sequenced ledger | `20261107090000_shard_sequenced_checkpoints`, `20261107120000_inbound_event_claims`, `20261107150000_shard_repairs`, `20261108090000_partition_truncate_guard`, `20261109210000_ledger_query_and_index_optimization`, `20261110090000_resilient_journal_partitions`, `20261112090000_journal_partition_storage_and_race` | per-shard sequences/checkpoints, inbox claims, repair history, partition guards/autovacuum, covering/pruning indexes, resilient partitions |
| Automation | `20261109110000…20261109200000` | refund job type, outbox dead-letter/cursors, partition worker, expiry housekeeping, deadline stages, reconciliation automation, KYB scan, audit anchors, regulatory reports, merchant webhooks |
| Reporting/objects | `20261110120000…20261112000000` | report-engine SDK/merchant/AML, regulatory schemas/outputs/incidents/filing, object-storage control plane, tenant/filing integrity |
| Sandbox/health/cases | `20261113120000_v38_sandbox_execution_plane`, `20261114090000_v39_sandbox_studio`, `20261116090000_merchant_chrome_tenant_integrity`, `20261116120000_route_health_automation`, `20261116130000_case_management_taxonomy`, `20261116130000_schema_version_agreement` | planes, Studio fields, chrome integrity, route health, case taxonomy, version agreement |
| Certificates/guards/currency | `20261123100000_opaque_academy_certificates`, `20261124120000_append_only_case_and_storage_guards`, `20261124150000_currency_context_and_aggregates`, `20261124170000_attempt_wallet_snapshot` | durable certificates, case/storage guards, reconciliation currency/context, attempt wallet snapshot |
| Communication/retention | `20261126100000_communication_channels`, `20261129160000_retention_role_and_purge`, `20261130120000_incident_array_not_null`, `20261130140000_db_integrity_hardening` | SMTP/SMS/Google settings, retention role/purge, incident arrays, integrity hardening |
| Evolution (schema 48) | `20261201090000_evolution_database_v2`, `20261201090100_evolution_v2_concurrent_indexes` | runtime roles/RLS, balanced-entry trigger + `payload_hash`, `payment_attempt_details`, partitioned v2 queues, archives, `rm_ledger_daily_balances`, concurrent indexes |
| Checkout hot-path indexes (schema 48) | `20261206150000_ledger_projection_shards_and_hot_indexes` | shards `rm_ledger_daily_balances` by `shard_id` + summary view, `merchant_events` dedupe index, AML covering indexes |
| System finalization | `20261202090000_system_finalization_checkout_and_logs`, `20261202100000_gateway_wire_logs`, `20261203090000_system_finalization_runtime`, `20261203100000_finalization_followups` | client action/OTP resend, `gateway_wire_logs` + corrected report lineage, inbound dedupe/webhook attempts/refresh MFA/wire-log index |
| Campaign v2 hot paths (schema 48) | `20261207010000_r1_ledger_shards_trigger_hot_indexes` … `20261207080000_r9_outbox_autovacuum_and_index`, `20261207120000_v2_r1_created_keyset_index`, `20261207121000_v2_r1_merchant_read_indexes`, `20261207122000_v2_r1_search_recency_indexes` | ledger/shard trigger + route/AML/reporting-rules indexes, outbox autovacuum; `payment_attempts (created_at DESC, id DESC)` for the admin list/search recency window, `payment_attempts (merchant_id, rail_id)` and `adjustments (source_attempt_id)`, ordered-scan indexes for the secondary search providers; index-only 20k search window (covering index, replaces the plain created/id index); grace-expiry partial index; unused `created_at_tz` index dropped |
| Access roles & schema 49 | `20261209120000_approval_single_open_subject`, `20261210000000_access_roles_and_direct_authorities`, `20261210010000_schema_version_49` | single-open-approval integrity index (schema 48); `access_roles`, `access_role_authorities`, `user_access_roles`, `users.{direct,denied}_authorities` + lossless backfill; forward `schema_versions.version = 49` bump |
| Sandbox refund operations (schema 54) | `20261218100000_sandbox_refund_operations` | durable provider intent/evidence/reconciliation columns and concurrent unique/recovery indexes on `adjustments` |
| Provider identity & plane policy (schema 51) | `20261217090000_provider_identity_and_plane_policy`, `20261217091000_provider_identity_indexes` | `ProviderSource`/`ProviderEnvironment` enums, gateway classification columns/check/immutability, `confirmation_channels.execution_plane`, attempt/wire-log/route snapshots, unconditional plane fences, owner-maintained `system_execution_plane`, backfill/cleanup and provider indexes |
| Object storage plane isolation (schema 52) | `20261217120000_object_storage_plane_isolation` | `execution_plane` columns/defaults/immutable triggers on `storage_objects`, `storage_object_locks` and `storage_object_access_logs`; plane-aware indexes; GC claim-recovery lease; populated access-log backfill with trigger scoping; `schema_versions.version = 52` |
| Crypto profile tolerance (schema 53) | `20261217130000_crypto_profile_tolerance_seconds` | `crypto_profiles.tolerance_seconds INTEGER NOT NULL DEFAULT 300` + 0–86400 check; `schema_versions.version = 53` |

### 3.4 Constraints and triggers

The database enforces the invariants that must not depend on a caller:

| Constraint/trigger | Definition | Purpose |
| :--- | :--- | :--- |
| `journal_entry_balanced` | `DEFERRABLE INITIALLY DEFERRED` constraint trigger on `journal_lines`; counts lines and nets debit/credit at the deferred point; `JOURNAL_ENTRY_UNBALANCED` (23514) | Balanced journal entries |
| `journal_lines_amount_positive` | `amount > 0` | No zero/negative lines |
| `journal_lines_shard_seq_positive` | `shard_seq > 0` (NOT VALID) | Every line has a shard sequence |
| `attempt_groups_single_success` | `success_count <= 1` | One success per attempt group |
| `payment_links_slot_reservation_invariant` | `infinite_use OR confirmed_count + active_locked_count <= use_count` | No slot over-reservation |
| `approval_requests_checker_not_maker_insert` + update trigger | checker null or ≠ maker | Four-eyes at the database |
| `gl_account_shards_shard_id_range` / `gl_accounts_shard_count_range` / `journal_lines_shard_id_range` | 0..255 / 1..256 | Shard bounds |
| append-only row/truncate guards | `journal_entries`, `journal_lines` (each partition), `audit_log`, `operator_case_events`, `gl_shard_repairs`, `storage_object_access_logs`, `audit_chain_anchors`, `storage_objects` | No mutation/truncate outside a scoped maintenance bypass |
| `pgw_tenant_isolation` | RLS on 15 tenant tables | Tenant isolation through `pgw_merchant_rt` + `app.tenant_id` |

Uniques include `journal_entries(ref_type, ref_id)`, `payment_attempts(reference)`, `payment_attempts(ledger_entry_id)`, `payment_attempts(link_id, idempotency_key)`, `inbound_events(channel_id, dedupe_key)`, `inbound_event_dedupe(gateway_code, dedupe_key)`, `users(email)`, `user_identities(kind, identifier_normalized)`, `payment_links(key)`, `access_tokens(token_hash)`, `gateways(code)`, `gateway_versions(content_hash)`, `adjustments(dispute_id)`, `adjustments(journal_entry_id)`, `platform_settings(key, scope, version)` and the report/output revision keys.

### 3.5 Indexes and partitioning

Four layers:

1. baseline FK/uniques;
2. worker-claim partial indexes (`outbox_events_unprocessed_idx`, `audit_outbox_unshipped_idx`, active attempt expiry/poll, inbound/background jobs/notifications);
3. covering/BRIN/keyset indexes (`journal_lines_entry_id_created_at_idx` and `journal_lines_account_id_cov_idx` with INCLUDE payloads, `journal_lines_shard_seq_idx`, `payment_attempts_merchant_keyset_cov_idx`, `payment_attempts_search_recency_cov_idx` `(created_at DESC, id DESC) INCLUDE (search columns, merchant_id)` for the admin transaction list and the index-only search recency window, `payment_attempts_merchant_rail_idx`, `journal_entries_created_at_idx`, `journal_entries_trgm_search_idx`, gateway wire-log and dedupe indexes);
4. trigram GIN indexes for search candidates.

`journal_lines` is monthly range-partitioned by `created_at`, with a default partition and the `ensure_journal_line_partitions(months_ahead)` function (security-definer, bounded) run by the partition worker and deploy. Every partition keeps `autovacuum_vacuum_insert_scale_factor = 0.01` and `autovacuum_vacuum_insert_threshold = 1000` so Index-Only Scans see the Visibility Map. A truncate guard is installed on the parent and every partition. Evolution adds concurrent indexes on the hot control-plane tables.

### 3.6 UUID and timestamp conventions

- IDs are native `uuid`; new domain rows use UUIDv7 (time-ordered), generated in Rust (`pg_types::new_v7`) or the database default.
- Infrastructure tables use their own keys: `outbox_events.id` is `BIGINT` identity; `inbound_events_v2.id` is `BIGINT`; the audit/log databases use their own identity/primary keys.
- Domain `created_at/updated_at` are `timestamp(3)` without time zone (UTC by convention, pools pin `timezone=UTC`). Storage/Evolution/finalization tables (`gl_account_shards`, `outbox_events`, `audit_outbox`, `rm_*`, `gateway_wire_logs`, `inbound_events_v2`, `audit_chain_*`) use `timestamptz(3)`.
- `schema_versions` uses `timestamptz(3)` in raw SQL.
- `core-rs schema list-naive-timestamps` reports the remaining naive columns ordered by relation size (E-DB-01); new tables should use `timestamptz(3)` unless there is a documented reason.

Column names are snake_case in SQL; generated Rust structs use the domain naming. Money is `numeric(18,4)`.

### 3.7 Roles and RLS

Evolution creates `pgw_core_rt` (BYPASSRLS), `pgw_merchant_rt` (NOBYPASSRLS), `pgw_worker_rt` (BYPASSRLS) and `pgw_report_ro` (SELECT-only); the append-only migration creates `pgw_app` and `pgw_ledger_maintenance`. Production connects as `pgw_app_login`, a non-owner login with `BYPASSRLS` because the core serves staff, checkout and reporting across tenants; migrations run as `pgw_migrator`/the owner. The 15 tenant tables carry `pgw_tenant_isolation`; `pg_db::rls` sets the role/tenant locally when a UoW caller opts in, and `find_tables_missing_tenant_rls` audits the catalog. Per-request merchant RLS is not wired through the pooled HTTP handlers yet, so merchant routes scope by `merchant_id` in SQL and the app login bypasses the policies (GAP-092).

### 3.8 Seeding

`core-rs seed base` (port of the Prisma seed) is idempotent and safe on both planes; it no longer seeds production blueprints by default (`SeedOptions::blueprints = false`):

- platform settings, including `join_request.four_eyes_policy`, `onboarding.required_documents`, `kyb.refresh_policy`, `screening.fail_closed`, `SELF_PAYMENT_POLICY`, `calendar.holidays`;
- system GL accounts for `LYD`/`USD`/`EUR` with stable `seed_key`s;
- bilingual notification templates, reporting rules and checkout support;
- the Evolution policy/worker/flag seeds.

Blueprints/provider integrations are seeded by `core-rs seed sandbox-providers` (alias `seed fake-rails`) only against a SANDBOX database (refuses Live): it provisionally seeds all **20 emulator provider families** from the generated fixture catalogue (`seed/data/emulator/providers.json`: 20 families, 100 flows, 60 channels, 80 status rules per gateway (1,600 total), emulator RSA/mTLS fixtures) in one advisory-lock transaction with explicit `provider_family`/classification (`EMULATED_FAKE_RAILS`/`EMULATOR`, provenance `EMULATOR_FIXTURE`), creates only the plane's `gateway_environments`/`gateway_auth`/`credential_sets` with independent Fake Rails credentials issued via the control API and sealed in the Vault as `VERIFIED`, reuses an unchanged fixture revision without churn, preserves operator edits and official integrations, and reports a collision instead of overwriting an official provider code. No credential is derived from `FAKE_RAILS_SEEDER_TOKEN`. Official production/sandbox integrations are created through the normal admin integration flow; testing-server Live emulated integration uses the same normal flow. `core-rs seed synthetic` is the multi-year history seeder (see `10-synthetic-seeder.md`); it requires the testing-server/Fake Rails safety gate, uses the runtime system principal, writes a completed-run marker and filters credential sets by the database plane.

Seeders call `ensure_schema_version` first and refuse a mismatch.

### 3.9 Migration workflow

```bash
cd backend-rs
cargo run -p core-rs -- migrate status --check
cargo run -p core-rs -- migrate deploy
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- schema check-sql-objects --strict
cargo run -p core-rs -- schema snapshot --check
cargo run -p core-rs -- schema codegen --check
```

To add a migration:

1. `core-rs migrate new <name>` scaffolds a Prisma-shaped directory.
2. Write online-safe SQL (`SET lock_timeout`, `CONCURRENTLY` outside a transaction, `NOT VALID` constraints, no volatile default on an existing table).
3. If the schema version changes, update `schema_versions` in the migration and the Rust constants/codegen.
4. Add SQL-only objects to the allowlist after review (`--write`), then run `--strict`.
5. Regenerate `schema-snapshot.sql`/metadata and regenerate project-design appendices via the generator.
6. `migrate lint` must have 0 findings outside the baseline (155 baseline findings are allowed for the imported history).

`migrate deploy` is Prisma-compatible: `pg_advisory_lock(72707369)`, `_prisma_migrations` with padded SHA-256 checksums, dirty/changed-checksum refusal, one transaction per migration (or autocommit for `-- pgw:no-transaction`), no creation over a non-empty schema without a migrations table. `migrate rehearse` applies the whole history to a throwaway database/schema; `migrate resolve` marks a failed row rolled back/applied; `migrate reset` drops/recreates and re-applies (non-LIVE only).

## 4. Contracts and invariants

1. PostgreSQL 18 only; no MySQL/MariaDB.
2. Money is `NUMERIC(18,4)`; no float.
3. The schema version is a single row; the boot gate accepts only `[N−1, N]`.
4. Migrations are forward-only and checksum-verified; a changed applied migration refuses a deploy.
5. Every new migration must pass `migrate lint`; online-safe patterns are mandatory for populated tables.
6. The SQL-only object allowlist is reviewed; an unlisted trigger/function/view fails `--strict`.
7. `journal_lines` is append-only, monthly-partitioned and balanced at the database.
8. Maker-checker, slot, shard and approval invariants are database-enforced.
9. The seeded baseline is idempotent; seeders refuse a stale schema.
10. The generated metadata/snapshot/catalog are outputs, never hand-edited.

## 5. Data / API / config / deployment surface

### Artifacts

- `backend-rs/db/migrations/**`, `migrations.sha256`, `schema-snapshot.sql`, `sql-only-objects.allowlist.json`, `lint-baseline.json`
- `backend-rs/db/{audit,log}/migrations/**` (dedicated databases)
- `backend-rs/crates/pg-types/src/generated/**`, `backend-rs/db/schema/introspected.rs`

### Commands

`core-rs migrate {deploy,status,rehearse,lint,new,resolve,reset,audit,log}`, `core-rs schema {version,check-sql-objects,codegen,snapshot,list-naive-timestamps}`, `core-rs seed {base,sandbox-providers,fake-rails,synthetic}` (`fake-rails` is a historical alias of `sandbox-providers`).

### Environment

`DATABASE_URL`, `PG_MIGRATIONS_DIR`, `POSTGRES_TEST_DATABASE_URL`/`STORAGE_TEST_DATABASE_URL`, `DATABASE_REPLICA_URLS`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `FAKE_RAILS_*` for the bridge, `SYNTHETIC_SEED_*` for the history. The deploy provisioner writes the cluster defaults (UTC, TLS/HBA, roles, archive) and applies the audit/log DDL when it owns those databases.

### Deployment

Fresh install: `migrate deploy` runs the 83 migrations in order, then `seed base`; the Sandbox plane additionally runs `seed sandbox-providers` (wired in `pgctl up` and both local launchers; see `05-sandbox-execution-plane.md`). Fake Rails maintains its own PostgreSQL schema (`fake-rails-rs db migrate`, schema version 1) in a dedicated database/role. Update: `migrate status --check` → pre-migration dump (deploy) → `migrate deploy` → new binary passes the boot gate. A managed database must provision the runtime/append-only roles and RLS policies itself; the migration reports a notice when `CREATE ROLE` is forbidden.

## 6. Operational usage

### Add a table/column

1. New migration with `lock_timeout`, nullable column + backfill + `SET NOT NULL` for a populated table; concurrent index outside a transaction.
2. Update `schema_versions` if this is a schema release.
3. Regenerate metadata/snapshot and run the three schema gates.
4. Add a schema/constraint test and a seed/backfill note.
5. Run `migrate rehearse` against a throwaway database; then deploy.

### Diagnose a failed deploy

- `migrate status --json` classifies applied/pending/failed/modified/missing.
- A dirty row is refused until `migrate resolve --rolled-back` (or a manual fix); never delete a migration row to hide it.
- A checksum mismatch means the applied SQL changed; restore the exact file or add a new forward migration.
- A lock timeout means another migrator holds `pg_advisory_lock(72707369)`; wait, do not kill blindly.
- A boot `SCHEMA_VERSION_INCOMPATIBLE` means the binary and database are not in the same release window.

### Rebuild derived data

- Read models: `rebuild_attempt_read_models` after a bulk load.
- Daily ledger balances: `core-rs ledger rebuild-daily-balances`.
- Shard projections: repair (never a journal edit); see `03-ledger.md`.

## 7. Status and deviations

### Implemented

- Schema 54 with 83 migrations and the schema boot gate.
- 158 tables/metadata entries and 133 enums.
- Prisma-compatible migrator, checksums, lock, rehearse, lint, resolve, reset.
- SQL-only object fingerprints (544) and DDL snapshot/codegen gates.
- Alembic-style online-migration lint with an imported-history baseline (155).
- Monthly journal partitions + worker, covering/BRIN/trigram indexes, insert autovacuum.
- Balanced-entry trigger, append-only guards, maker-checker/slot/shard constraints, RLS roles.
- Bundle/UUIDv7/timestamp conventions and a naive-timestamp report.
- Idempotent base/Sandbox-providers (20 families, independent credentials)/synthetic seeders with the schema gate; base no longer seeds provider blueprints or credential sets.
- Object-storage execution-plane columns/triggers/GC claim recovery (migration 81).

### Partial

- **Timestamps.** Mixed `timestamp`/`timestamptz`; the report guides new work to `timestamptz`.
- **Fingerprints.** A changed definition with the same name is caught only by a fingerprint change, not a semantic diff.
- **Migration baseline.** 155 lint findings remain allowed for the imported history; new migrations must be clean.

### Missing / deferred

- Down migrations or automated rollback (intentional).
- Automatic retention for every high-volume table.
- A fully semantic (not fingerprint) SQL-only object comparator.

### Known risks

- A manual migration that forgets the `schema_versions` update leaves the boot gate at the old version; the deploy then refuses or runs an N−1 binary.
- The default partition can accumulate out-of-range rows; the partition worker/monitor reports it.
- A legacy naive timestamp compared across a non-UTC session can be wrong; pools pin UTC.

## 8. Verification and tests

- `bins/core-rs/tests/migrate_pg.rs` — deploy/status/checksum/rehearse/reset against PostgreSQL. The expected migration count comes from the migration.sql entries in the checksum manifest, excluding migration_lock.toml.
- `bins/core-rs/tests/seed_base_db.rs` / `seed_sandbox_providers_db.rs` — idempotent base seed, Sandbox-only 20-family provider seed, credential issue/verify/seal, operator preservation and collision reporting.
- `crates/pg-db/tests/live_pg.rs` — schema gate and catalog checks.
- `crates/pg-ledger/tests/live_pg.rs` — balanced-trigger/payload-hash/shard constraints.
- Gates (2026-12-17): `migrate lint` (82 checked, 0 failing), `schema check-sql-objects --strict` (544/0/0), `schema snapshot --check`, `schema codegen --check`, `sha256sum -c migrations.sha256`; fresh PG18.7 schema 53 (82 migrations) applied to Live+Sandbox scratch; `tests/unit/migrations-contracts.test.ts` updated.
- Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §7.
- `design/90-archive/superseded-architecture/{payment-gateway-refined-design-v4.1,Dynamic-Payment-Gateway-Management-Design-v2}.md` database sections.
- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md`.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §4.

### Code paths

- `backend-rs/db/**`, `backend-rs/crates/pg-types/src/generated/**`
- `backend-rs/bins/core-rs/src/migrate/**`, `seed/**`, `synthetic_seed/**`
- `backend-rs/crates/pg-db/src/{schema_gate,rls}.rs`
- `backend-rs/crates/pg-ledger/src/projection.rs`

### Generated appendices

- `project-design/appendices/schema-catalog.md`
- `project-design/appendices/migration-catalog.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-17 — schema 51, 80 migrations, 158 models/tables, 133 enums: provider identity/plane policy migration and indexes, owner-maintained `system_execution_plane`, immutable provider classification, attempt/wire-log/route snapshots, unconditional fences and seed split (`base` no blueprints, `sandbox-providers` Sandbox-only).
- 2026-12-17 (audit remediation) — schema 53 / 82 migrations: `20261217120000_object_storage_plane_isolation` adds execution-plane columns/defaults/immutable triggers and GC claim recovery to object-storage tables; 544 SQL-only fingerprints; 20-family emulator fixture seed with independent vault-sealed credentials, idempotent revision reuse, operator/official preservation; seed base no credential sets; Fake Rails dedicated PostgreSQL schema (v1) in its own database.

- 2026-12-13 — migration contract test tail (v3opt 01): `tests/unit/migrations-contracts.test.ts` now asserts the current last migration directory `20261211140000_merchant_runtime_default_privileges` (the manifest, Rust history and directory already agreed); every other contract check is unchanged.
- 2026-11-03: Initial canonical data part.
- 2026-12-02: Rewritten for the Rust migrator/schema: 59 migrations, schema 48, 157 tables/153 metadata/131 enums, 525 SQL-only fingerprints, 155 lint baseline findings, runtime roles/RLS, balanced trigger, `gateway_wire_logs` and forward-only workflow. Retired Prisma/`schema.prisma`/`migrate dev` paths.

- 2026-12-09 — additive migration 74 (`20261209120000_approval_single_open_subject`): expires duplicate open approvals, expires stale USER activation requests for active accounts, and installs the partial unique index `approval_requests_one_open_subject_idx` on `(upper(subject_type), subject_id)` for `DRAFT`/`PENDING_REVIEW`/`APPROVED`. `-- pgw:no-transaction` with `CREATE UNIQUE INDEX CONCURRENTLY`; no schema-version bump. The SQL-only allowlist gained the index fingerprint (527).
- 2026-12-10 — access-role migration kept immutable: `20261210000000_access_roles_and_direct_authorities` remains byte-identical (`dae87720…`) because it is already applied on deployed databases; its two historical findings (`LOCK_TIMEOUT_MISSING`, `CREATE_INDEX_NOT_CONCURRENT`) are now allowed in `db/lint-baseline.json`. `db/schema-snapshot.sql`, `db/schema/introspected.rs`, `crates/pg-types/src/generated/**` and `db/report-schema-catalog.json` were regenerated from a fresh PostgreSQL 18 migration run (160 tables, 156 models, 131 enums; the original single-open access-role index is retained in the snapshot). The deploy engine was hardened so Redis restarts before the TLS `CONFIG SET` (with timeouts) and release archives are extracted with traversable directories. `core-rs migrate lint` (0 failing) and `schema snapshot --check` pass.
- 2026-12-09 — migrations 75–76 and schema 49: migration 75 (`20261210000000_access_roles_and_direct_authorities`) added `access_roles`, `access_role_authorities`, `user_access_roles`, and `users.{direct,denied}_authorities` with lossless backfill while `meta.rs` bumped `REQUIRED_SCHEMA_VERSION = 49`; migration 76 (`20261210010000_schema_version_49`) advances `schema_versions.version` to `49` without modifying the immutable migration 75 script.
- 2026-12-06 — schema 48, 60th migration: sharded daily-balance projection (base table + summary view), `merchant_events` default-partition dedupe index, and AML covering indexes. Migration is `-- pgw:no-transaction` because the two `payment_attempts` indexes use `CONCURRENTLY`; the codegen/snapshot/SQL-only allowlist were regenerated and verified against the live catalog (157 tables, 131 enums, 2,060 columns, 526 SQL-only objects).
- 2026-12-23 (UAT redesign): no schema migration was needed for the product fixes (AML detail/search, checkout return/OTP, poll-race UNKNOWN, attempt projection/group success/link filter were query/handler changes); schema 54 / 83 migrations and the Fake Rails PostgreSQL schema v5 remain current.

## 2026-12-29 — Schema 55 financial integrity guards and indexes (91 migrations)

- `20261229120000_financial_integrity_guards/migration.sql` adds `WALLET_RECLASSIFICATION` adjustment type, `gl_accounts.lifecycle_status` (archiving orphan merchant-owned `MERCHANT_WALLET` GL accounts), `wallets_id_gl_account_id_key`, `NOT VALID` `payment_attempts_wallet_pair_check` & `payment_attempts_wallet_binding_fkey`, durable `financial_integrity_audit_runs` & `financial_integrity_findings` tables (with `financial_integrity_findings_status_sev_idx`), `adjustments.{source_gl_account_id,original_journal_entry_id,reverses_adjustment_id,finding_id}` linkage columns, and bumps `schema_versions.version` to **55**.
- `20261229121000_financial_integrity_indexes/migration.sql` (`-- pgw:no-transaction`) builds concurrent indexes including `gl_accounts_global_singleton_key` preventing duplicate global singleton GL accounts per `(account_type, currency)`.
- Regenerated `migrations.sha256` (91 entries OK), `crates/pg-types/src/generated/{enums,models,meta}.rs` (`REQUIRED_SCHEMA_VERSION = 55`, `160` modeled tables, `133` enums), `db/report-schema-catalog.json` (`schemaVersion: 55`, `160` models), `db/schema/introspected.rs` (`164` live tables, `133` enums, `2,211` columns) and `db/schema-snapshot.sql`. `core-rs migrate lint` reports 91 checked, 157 allowed, 0 failing; `schema check-sql-objects --strict` reports 544 checked, 0 missing, 0 drifted, 0 unfingerprinted.
