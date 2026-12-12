---
id: core.storage
title: Storage Engine
status: implemented
confidence: high
last_verified: 2026-12-02
verified_against: final-audit-2026-12-02
code:
  - backend-rs/crates/pg-db/src/**
  - backend-rs/crates/pg-ledger/src/**
  - backend-rs/crates/pg-redis/src/**
  - backend-rs/crates/pg-config/src/**
  - backend-rs/bins/core-rs/src/state.rs
  - backend-rs/bins/core-rs/src/logging.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/**
  - backend-rs/bins/core-rs/src/routes/admin_system/**
  - backend-rs/bins/core-rs/src/routes/admin_gateways/gateways.rs
design_sources:
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#28-delivery-run-4--postgresql-18-storage-engine-backups-and-horizontal-scaling
tests:
  - backend-rs/crates/pg-db/tests/live_pg.rs
  - backend-rs/crates/pg-db/tests/golden_cursor.rs
  - backend-rs/crates/pg-ledger/tests/live_pg.rs
  - backend-rs/crates/pg-workers/tests/db_workers.rs
  - backend-rs/bins/core-rs/tests/evolution_e2e.rs
gaps:
  - Replica reads are used by the routes that ask for a consistency level (search, merchant/admin lists and selected reads); most admin list/export/summary handlers still read the primary.
  - `http_access_logs.db_queries`/`db_duration_ms` are zero unless a handler records SQL counters.
  - There is no on-disk log spool; a full log buffer drops rows rather than spilling.
  - Object storage is a separate engine (`13-object-storage.md`); the object vault is not a PostgreSQL table.
  - The backup control client is route-level (`BACKUP_DAEMON_*`), not a storage port.
---

# Storage Engine

## 1. Purpose and scope

The storage layer is the boundary between domain code and PostgreSQL 18, Redis, the dedicated audit database and the dedicated log database. In the Rust tree it is a set of crates and the process state, not a `getStorageEngine()` singleton. It owns:

- pool construction and URL/role normalization;
- the transactional unit of work (outbox/audit buffers, timeouts, commit LSN);
- primary/replica routing and lag tracking;
- the list contract (offset and keyset);
- Redis cache, velocity counters, sliding-window limits, revocation/auth state and the realtime bus;
- the dedicated audit hash-chain append and query adapter;
- the buffered access-log sink;
- ledger shard arithmetic, checkpoints and the daily-balance projection (shared with `03-ledger.md`);
- the read models and the `gateway_wire_logs` query path;
- RLS helpers and runtime roles.

It does not own the schema/migration workflow (`07-data-schema-and-migrations.md`), the backup daemon (`07-deploy/06-backup-daemon.md`), the object-storage engine (`13-object-storage.md`) or domain decisions.

## 2. Design intent (extracted and synthesized from ./design)

The design requires:

- PostgreSQL 18 only, `sqlx`/decimal money, no floating point;
- one unit of work that couples domain writes, `outbox_events` and `audit_outbox`;
- a post-commit LSN watermark so a client can read its own write from a replica;
- lag-bounded replica reads that fall back to the primary;
- Redis only for cache, velocity and realtime, with a documented fallback;
- a dedicated audit database with a tamper-evident hash chain and a dedicated log database;
- sharded GL accounts and a journal that stays the source of truth.

## 3. As-built architecture

### 3.1 Composition root

`AppState::connect` (see `00-foundations.md`) owns the pools and passes them to the domain crates:

| Component | Owner |
| :--- | :--- |
| `main`, `audit`, `log`, `leader` pools | `AppState` |
| URL parsing/role normalization | `pg-db::url`, `pg-db::pool` |
| UoW, outbox/audit buffers, commit LSN | `pg-db::uow` |
| Audit append/query | `pg-db::audit` |
| Replica router | `pg-db::replica` |
| List contract | `pg-db::list_query` |
| RLS helper | `pg-db::rls` |
| Leader election | `pg-db::leader_pg` |
| Schema gate | `pg-db::schema_gate` |
| Ledger posting/projection/reads/repair | `pg-ledger` |
| Cache/velocity/limits/realtime/revocation | `pg-redis` |
| Access-log sink | `bins/core-rs/src/logging.rs` |
| Object vault | `pg-objstore` / `object-storage-daemon-rs` |

There is no process-global ORM client. A route receives `&PgPool` or `&AppState` and uses sqlx with `rust_decimal::Decimal`.

### 3.2 Pools and roles

`pg_db::pool` parses the primary, replicas, audit, log, leader and report-readonly URLs. `parse_database_url` requires `postgresql://`/`postgres://`, rejects a MySQL/MariaDB scheme, percent-decodes credentials and fails closed on an unknown `sslmode` (no silent TLS downgrade). Pools set an application name (`pg-core-back`, `pg-core-back-leader`, `report_engine_readonly_line`), a bounded acquire timeout, idle timeout and statement cache.

The runtime roles are:

| Role | Use |
| :--- | :--- |
| `pgw_app_login` | non-owner runtime login used by `core-rs`; `BYPASSRLS` because the core serves staff, checkout and reporting across tenants (member of `pgw_app` and `pgw_merchant_rt`) |
| `pgw_core_rt` | staff/core runtime group (BYPASSRLS, inherits `pgw_merchant_rt`) |
| `pgw_merchant_rt` | tenant-scoped reads through RLS (`NOBYPASSRLS`) |
| `pgw_worker_rt` | workers (BYPASSRLS, explicit grants) |
| `pgw_report_ro` | report-engine read-only queries |
| `pgw_app` | legacy non-owner application role with append-only revokes |
| `pgw_migrator` | migration owner/maintenance (never the runtime URL) |

Merchant routes still bind the authenticated `merchant_id` in their list/detail SQL; RLS remains enabled and is available for a future dedicated merchant login. The app login is `BYPASSRLS` because per-request `SET ROLE`/tenant context is not wired through the pooled HTTP handlers yet (see `core.security` section 3.11 and GAP-092).

The deploy provisions a non-owner login; migrations run as the owner. A managed database that forbids role creation reports it and requires manual provisioning.

### 3.3 Unit of work and outbox

`pg_db::uow`:

- sets `statement_timeout = max(1000, timeout_ms − 250)` with `SET LOCAL`;
- waits at most `maxWait` (default 2,500 ms) for a pooled connection;
- buffers `OutboxEnvelope` rows (topic, aggregate, merchant, payload) and `AuditEnvelope` rows;
- flushes domain writes, then `outbox_events`, then `audit_outbox` inside the transaction;
- returns a commit LSN from `pg_current_wal_flush_lsn()` after commit, with the in-transaction `pg_current_wal_lsn()` fallback;
- optionally switches to `pgw_merchant_rt` and sets `app.tenant_id` when `tenant_merchant_id` is supplied (RLS).

The outbox relay and audit shipper are documented in `05-workers.md`; the daily-balance projection is inline in the posting transaction.

### 3.4 Audit database and log sink

`pg_db::audit` appends `audit_records` to the dedicated audit database. The database trigger computes `prev_hash`, `row_hash` and `seq_no` inside `pg_advisory_xact_lock(994001)`; since S-DB-14 the chain head is one `audit_chain_head` row held `FOR UPDATE` until commit, and the shipper sends multi-row inserts (500 rows, one chain lock per statement). `append_audit_records_bulk` is idempotent on the source id.

The log sink (`bins/core-rs/src/logging.rs`) is a bounded in-memory channel flushed every 250 ms into `http_access_logs` on `LOG_DATABASE_URL`. A closed sink or a database error drops rows and increments `dropped()`; it never fails a request. The record stores request id, channel, method, route pattern, status, duration, db counters, actor id, client IP and created-at. `gateway_wire_logs` is a separate PostgreSQL table with its own retention and admin query (`GET /internal/admin/gateways/:id/wire-logs`); it is not part of the log database.

### 3.5 Replica routing and consistency

`pg_db::replica` monitors each replica every 150 ms:

- `pg_last_wal_replay_lsn()` and replay lag;
- unhealthy after two consecutive failures;
- round-robin healthy replicas;
- `ReadConsistency::{Primary, Replica{max_lag_ms}, AtLeastLsn{lsn,max_wait_ms}}`;
- fall back to the primary when the requested consistency cannot be met (250 ms default wait, 1 s cap);
- no background task: `refresh_if_stale` runs from the request path, primed once at boot.

A replica must serve the same execution plane as the primary; a cross-plane replica is fatal in the production identity posture and skipped otherwise. the routes that ask for a replica use the router; the rest read the primary.

### 3.6 Redis: cache, velocity, limits, realtime

`pg-redis` owns:

- **Cache:** `pgcache:<key>` JSON values with a 30 s in-process L1; TTL clamped to ≥1 s.
- **Velocity:** the byte-for-byte `VELOCITY_LUA_SCRIPT` sorted set (`pgcache:vel:<ruleId>:<scopeKey>:<windowSeconds>`), member `<amountMinor>:<nowMs>:<seq>`, a 250 ms command budget and the failure policy `REDIS_VELOCITY_FAILURE_POLICY` (`local-fallback` default, `fail-open`, `fail-closed`).
- **Sliding window:** a Lua sorted-set limiter (`E-SEC-07`) with a local fallback, shared by edges/core for auth/pay/external quotas.
- **Revocation/auth state:** `RedisAuthStateStore` with a process fallback (`FallbackAuthStateStore`); the durable `session_revocations` row re-warms a lost flag.
- **Realtime bus:** RESP3 pub/sub for `attempt:transition`, POS and checkout SSE, with local broadcast fallback, ring buffers, reconnect backoff and `Last-Event-ID` resume.

Redis is optional at boot; a failure only disables fast paths.

### 3.7 List contract and keyset

`pg_db::list_query` builds SQL, not an ORM query:

- page/pageSize (1..200, default 50), sort direction and `includeTotal`;
- `search` OR over mapped paths, `contains`/`equals`/`in`/`booleans`, dates and ranges;
- an unknown sort key falls back to the default; `id DESC` is the tie-break;
- keyset eligibility on top-level NOT NULL columns (`createdAt`, `updatedAt`, `id` plus `keysetFields`);
- base64url opaque cursor; invalid cursor falls back to OFFSET;
- `nextCursor` for a full page; `includeTotal=false` skips COUNT;
- a dot path is mapped to a SQL expression; an unmapped path is a programming error.

Adoption is listed in `01-api-surface.md` §3.6. A route that asks for a replica uses `read_router_for`; there is no response header that names the serving node.

### 3.8 Shards and ledger reads

Shard routing, sequences, checkpoints, repair and the daily projection are owned by `03-ledger.md`. From the storage angle:

- `gl_account_shards` is the live-balance source; `live_balances` reads the shard sum in O(shards);
- `lock_wallet_ledger_balance` takes the wallet advisory lock first and pre-locks the posting's shard rows in global order;
- `journal_lines` is monthly range-partitioned and append-only; queries bound `created_at`;
- `rm_ledger_daily_balances` is updated inline by `post_entry` and the commission-netting path; `rebuild_daily_balances` is the repair.

### 3.9 Read models and wire logs

The read models are:

- `rm_merchant_daily_stats` — created/terminal attempts, gross/net/success/success-net amounts, projected from `attempt.transitioned`;
- `rm_route_daily_volumes` — SUCCEEDED volume per route/day/currency, projected from the same event;
- `rm_ledger_daily_balances` — debit/credit/net/line count per account/day/currency, written inline.

`pg_workers::rebuild_attempt_read_models` recomputes the first two after a bulk load that bypasses the outbox (the synthetic seeder). They are derived data, never the source of truth.

`gateway_wire_logs` stores the redacted, size-capped gateway request/response exchange per attempt/gateway. It is indexed for the gateway-scoped list, retained by `RetentionWorker`, and never includes secrets, PAN or ciphertext.

### 3.10 RLS

`pg_db::rls` defines the 15 tenant tables (`payment_attempts`, `payment_links`, `applications`, `wallets`, `access_tokens`, webhook endpoints/deliveries, `cashout_requests`, `disputes`, `adjustments`, `notifications`, `merchant_events`, merchant report specs/chrome, `rm_merchant_daily_stats`) and the `pgw_tenant_isolation` policy. `apply_merchant_tenant_context` sets `ROLE pgw_merchant_rt` and `app.tenant_id` locally; the UoW calls it when a caller passes a tenant. `find_tables_missing_tenant_rls` is the schema audit. RLS is opt-in per transaction, not a blanket process setting.

### 3.11 Backup-control boundary

Core does not own the backup daemon. The admin backup routes (`/internal/admin/system/backups/*`) call the daemon over mTLS with `BACKUP_DAEMON_URL`, `BACKUP_DAEMON_TIMEOUT_MS` (15 s, capped at 120 s), `BACKUP_DAEMON_CA_CERT_PATH`, `BACKUP_DAEMON_CLIENT_CERT_PATH` and `BACKUP_DAEMON_CLIENT_KEY_PATH`. The daemon is documented in `07-deploy/06-backup-daemon.md`; object-storage backup parity is in `13-object-storage.md`.

### 3.12 Health and metrics

Storage health is exposed through `/health` (queue probe, leader, workers), the finance/GL endpoints (invariant, shards), the Jobs & Outbox page (outbox/audit-outbox/background jobs) and the optional Prometheus listener (pool size/idle, worker gauges, leader keys, HTTP counters). There is no separate storage-adapter health object.

## 4. Contracts and invariants

1. PostgreSQL 18 only; money is `NUMERIC(18,4)`/`Decimal`; no float.
2. Domain writes, outbox and audit for a critical path commit atomically.
3. A commit LSN is reported after commit so a caller can request `AtLeastLsn`.
4. A replica read falls back to the primary when the lag/consistency budget cannot be met.
5. Redis is never the source of truth: cache/velocity/realtime/revocation all have a documented fallback or fail policy.
6. The access-log sink never fails a request.
7. The audit chain is serialized in the dedicated database; the shipper is idempotent per source id.
8. `journal_lines` is append-only and partition-pruned; live balances come from shards.
9. `rm_*` tables are derived and rebuildable.
10. A tenant-scoped transaction uses `pgw_merchant_rt` + `app.tenant_id`; otherwise the core role applies.

## 5. Data / API / config / deployment surface

### Tables

`outbox_events`, `audit_outbox`, `background_jobs`, `http_access_logs` (log DB), `audit_records`/`audit_chain_head` (audit DB), `schema_versions`, `_prisma_migrations`, `gl_accounts`/`gl_account_shards`/`gl_shard_checkpoints`/`gl_shard_repairs`, `journal_entries`/`journal_lines`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`, `rm_ledger_daily_balances`, `gateway_wire_logs`.

### Internal surfaces

`GET /health` (queue/leader/workers), `GET /internal/admin/system/{jobs,outbox,audit-outbox,notifications}`, `POST /system/{jobs/:id/requeue,notifications/:id/retry}`, `GET /internal/admin/finance/invariant-check`, GL account/shards/checkpoint/repair, `GET /internal/admin/gateways/:id/wire-logs`, `GET /internal/admin/object-storage/*` (separate engine).

### Environment

`DATABASE_URL`, `DATABASE_REPLICA_URLS`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `LEADER_ELECTION_DATABASE_URL`, `REPORT_READONLY_DATABASE_URL`, `PGBOUNCER_ENABLED`, `PG_POOL_CONNECT_TIMEOUT_MS`, `PG_STATEMENT_CACHE`, `REDIS_URL`, `REDIS_NODES`, `REDIS_VELOCITY_FAILURE_POLICY`, `STORAGE_LOG_BUFFER_MAX`, `STORAGE_LOG_FLUSH_INTERVAL_MS`, `STORAGE_OUTBOX_RETENTION_MS`, `STORAGE_AUDIT_OUTBOX_RETENTION_MS`, `BACKUP_DAEMON_*`.

### Deployment

PostgreSQL 18 primary + optional replicas, PgBouncer (session alias for leader election and migrations), Redis with AOF/volatile TTLs, dedicated audit/log clusters (or shared with explicit URLs), and the backup/object-storage daemons. The deploy provisioner writes UTC, `hostssl`/`hostnossl` rules, runtime roles and the audit-chain DDL; a managed database must apply the provisioning SQL itself.

## 6. Operational usage

### Diagnose a slow read

1. Check whether the route asks for a replica or the primary (`ReadConsistency`/`x-pg-min-lsn`).
2. Inspect replica lag/health in the deployment; a lagging replica falls back to the primary.
3. For a list, check the `ListSpec`/indexes; keyset avoids deep OFFSET.
4. For the ledger, follow `03-ledger.md` §3.11 (partition bound, covering index, shard sum).

### Diagnose outbox/audit backlog

1. `/internal/admin/system/outbox` and `/audit-outbox` show age/attempts/last error.
2. A parked event opens `outbox.parked:<topic>`; fix the consumer/payload and requeue.
3. Audit backlog with a healthy shipper points at the dedicated audit DB or the chain lock.

### Add a pool/read path

1. Extend `pg_db::pool`/`DatabaseConfig` with the URL and role.
2. Open it in `AppState` only if required; close it in `AppState::close`.
3. For a replica read, pass a `ReadConsistency`; use `x-pg-min-lsn` when read-your-write is required.
4. Add a live-PostgreSQL test for failover/fallback.

## 7. Status and deviations

### Implemented

- Primary/replica/audit/log/leader pools with URL and role normalization.
- UoW with statement timeout, outbox/audit buffers and commit LSN.
- Dedicated audit hash chain and bulk shipper append.
- Bounded access-log sink and `gateway_wire_logs`.
- Redis cache, velocity Lua, sliding-window limiter, revocation/auth state and realtime bus.
- Lag-bounded replica routing with fallback.
- Offset + keyset list contract.
- Shard-aware reads/writes and inline daily balances.
- Three read models and rebuild commands.
- RLS roles/policies and tenant-context helper.
- mTLS backup-control client at the route layer.

### Partial

- **Replica adoption.** Only some routes ask for a replica; the long tail reads the primary.
- **SQL counters.** `db_queries`/`db_duration_ms` are usually zero.
- **Log spool.** A full buffer drops rows; there is no disk spill.
- **RLS enforcement.** Opt-in per transaction, not global.

### Missing / deferred

- Automatic partition/retention for every table (only the journal has a partition worker).
- A per-route read-consistency policy instead of per-handler choices.
- A storage-adapter health object (health is assembled from pools/workers/queue).

### Known risks

- A handler that forgets `created_at` bounds on `journal_lines` probes every partition.
- The daily-balance projection is not sharded; a hot account serializes on its row.
- A lagging replica can serve an older read unless the client requests `AtLeastLsn` with `x-pg-min-lsn`.

## 8. Verification and tests

- `crates/pg-db/tests/live_pg.rs` — pools, UoW, replica router, schema gate, audit append, RLS.
- `crates/pg-db/tests/golden_cursor.rs` — cursor/keyset parity.
- `crates/pg-ledger/tests/live_pg.rs` — projection and shard reads.
- `crates/pg-workers/tests/db_workers.rs` — outbox/audit shipper/backlog behaviour.
- `bins/core-rs/tests/evolution_e2e.rs` — config/worker/job surfaces.
- Full workspace gate 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md`.
- `design/90-archive/delivery-logs/opencode_technical_delivery_design.md` §28.

### Code paths

- `backend-rs/crates/pg-db/src/{url,pool,uow,audit,replica,list_query,rls,leader_pg,schema_gate}.rs`
- `backend-rs/crates/pg-redis/src/{cache,velocity,sliding_window,auth_state,revocation,bus}.rs`
- `backend-rs/crates/pg-ledger/src/{poster,projection,reads,repair}.rs`
- `backend-rs/bins/core-rs/src/{state,logging}.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/{backups,backup_client,writes}.rs`

### Generated appendices

- `project-design/appendices/{schema-catalog,migration-catalog,env-and-config-matrix,test-inventory}.md`

## 10. Change history

- 2026-11-04 — DB read/write optimisation.
- 2026-11-09 — Ledger query/index optimisation.
- 2026-12-02 — Rewritten for the Rust storage layer: pools/UoW/commit LSN, replica consistency, Redis limits/realtime, audit chain head, RLS roles, keyset list and `gateway_wire_logs`. Removed the false "no gateway_wire_logs" and Prisma/`getStorageEngine` claims.
