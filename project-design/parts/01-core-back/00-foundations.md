---
id: core.foundations
title: Core Foundations
status: implemented
confidence: high
last_verified: 2026-12-02
verified_against: final-audit-2026-12-02
code:
  - backend-rs/bins/core-rs/src/main.rs
  - backend-rs/bins/core-rs/src/app.rs
  - backend-rs/bins/core-rs/src/http.rs
  - backend-rs/bins/core-rs/src/auth.rs
  - backend-rs/bins/core-rs/src/state.rs
  - backend-rs/bins/core-rs/src/config.rs
  - backend-rs/bins/core-rs/src/health.rs
  - backend-rs/bins/core-rs/src/logging.rs
  - backend-rs/bins/core-rs/src/routes/mod.rs
  - backend-rs/crates/pg-http/src/**
  - backend-rs/crates/pg-mtls/src/lib.rs
  - backend-rs/crates/pg-db/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/crates/pg-config/src/**
  - backend-rs/crates/pg-redis/src/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#21-service-roles-boundaries-and-security-constraints
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#22-mutual-tls-mtls-inter-service-transport-architecture
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#41-core-back-mtls-server--channel-bound-cn-guard
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#28-delivery-run-4--postgresql-18-storage-engine-backups-and-horizontal-scaling
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#21-core-port-interfaces-core-backlibstorageengineportsts
tests:
  - backend-rs/bins/core-rs/tests/shell.rs
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
  - backend-rs/crates/pg-db/tests/live_pg.rs
  - backend-rs/crates/pg-domain-auth/tests/golden_session_jwt.rs
  - backend-rs/crates/pg-domain-auth/tests/golden_api_token.rs
gaps:
  - There is no `/api/public` mount; the unauthenticated core surfaces are `GET /health`, `GET /internal/auth/jwks.json` and the auth routes reached through the edges.
  - `METRICS_BIND` is opt-in and must be a loopback `ip:port`; a deployment without it serves no Prometheus endpoint.
  - A malformed JSON body keeps the parity envelope `400 SERVER_ERROR` rather than a dedicated `INVALID_JSON` code.
  - Ed25519 session signing, refresh-token families and Vault v2 writes are behind `SESSION_SIGNING_V2_ENABLED` / `VAULT_V2_WRITE_ENABLED`; HS256 and Vault v1 remain the defaults until the flags are turned on per environment.
  - `pg_db::rls::apply_merchant_tenant_context` exists, but a route must opt into it (the UoW does when `tenant_merchant_id` is set); RLS is not a blanket process-wide enforcement layer.
  - Access-log `db_queries`/`db_duration_ms` are zero unless a handler explicitly records SQL counters.
---

# Core Foundations

## 1. Purpose and scope

This part describes the process boundary and the foundation layer of `core-rs`: the ntex/Tokio application, the request pipeline, the mounted route registry, authentication and authority checks, raw-body and JSON limits, the error envelope, the PostgreSQL pools and boot gates, the mTLS listener, Redis wiring, metrics and health, and the access-log sink.

It is the entry point for `01-core-back/**`. It does not enumerate every route (`01-api-surface.md`) or the rail engine (`02-engine.md`), but it defines the request lifecycle those parts assume.

## 2. Design intent (extracted and synthesized from ./design)

The historical design makes the core the only trusted service:

- It owns the database, the database credentials, the KMS master key, the ledger and the outbound gateway engine.
- It listens only on the private LAN with mTLS 1.3 and client-certificate verification.
- It serves internal namespaces, each bound to one edge certificate common name.
- It re-validates every request: bearer/API credential, user/merchant state, authority, payload schema, link/attempt state and the money invariants.
- It keeps the raw bytes for webhook and upload routes.
- It returns a stable error envelope with a request reference.
- It refuses to serve a database outside the release's schema window.

The Rust implementation keeps that boundary and adds the boot-time schema gate and execution-plane fence that the earlier TypeScript service lacked.

## 3. As-built architecture

### 3.1 Process boundary and boot order

`bins/core-rs/src/main.rs` is the binary. `core-rs serve` (the default when no subcommand is given):

1. Loads `.env`, process environment and systemd credentials through `pg_config::Env` and validates `CoreConfig` (`config validate` is also a standalone command).
2. Validates the mTLS files exist and asserts the background-job queue is drainable (`assert_background_job_queue_drainable`): the statement upload and dispute intake are queue-only `202` routes, so `WORKER_ENABLED=false` (or background jobs disabled) without `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true` refuses to start.
3. Validates the listener options (`SO_REUSEPORT`, optional readiness port) and refuses a non-loopback or malformed `METRICS_BIND` before opening a socket.
4. Builds `AppState::connect`, which opens the main pool, proves the schema window and the execution plane, opens the audit/log/leader pools and read replicas, verifies leader-election session safety when workers are enabled, and connects Redis.
5. Optionally reconciles report chrome defaults (best effort, never fatal).
6. Builds the rustls configuration from the reloadable mTLS material, binds the service listener (HTTP is allowed only outside the production identity posture), optionally starts the readiness listener, and reports `READY=1` to systemd.
7. Starts the worker runtime after the listener is bound; a process that could not serve never takes leader locks or drains a shared queue.
8. On `SIGTERM`/`SIGINT` sends `STOPPING=1`, stops accepting connections, drains for up to 10 s, stops workers, releases leader keys and closes every pool.

`AppState` is process-global: it owns the pools (`main`, `audit`, `log`, `leader`), the `AuthService`, the leader election, the worker registry, the checkout money-path ports, the access-log sink and the start instant. The realtime bus and read-replica router are module singletons installed once per process.

### 3.2 Request pipeline

`app::dispatch` composes the pipeline explicitly (there is no Express-style middleware chain):

```text
TCP + TLS 1.3 handshake (client certificate required when MTLS_REQUIRED)
-> ntex HttpServer -> default service
-> request id (x-request-id validated or UUIDv4) attached + echoed
-> declared Content-Length guard for the path
-> mounted route lookup (method + path; HEAD is served by GET)
-> mTLS channel CN guard for /internal/*
-> policy authorisation: authentication, principal guard, merchant scope, MFA, authorities
-> handler (Health, ChannelHealth, AuthMe or a domain handler)
-> error envelope on ApiError
-> access-log row + Prometheus sample + request line
```

A path outside the mounted inventory returns the Express-compatible HTML 404 page. There is no prefix-based `501` fallback: every inventory route is mounted. The only deliberate `501` left is `SERVER_PDF_NOT_CONFIGURED` when a report request asks for a server-rendered PDF.

### 3.3 Route registry and channels

`routes::mounted_routes()` declares every route once with a `Policy` (method, path, channel, authentication, authorities, merchant-scope rule, body rule, origin). `core-rs routes export` writes `bins/core-rs/routes-policy.json`; `core-rs routes check` is the CI gate and fails on an unknown route, a missing mounted route, a duplicate or an empty origin.

At verification time the registry mounts **672 routes**:

| Channel | Routes | Caller identity |
| :--- | ---: | :--- |
| `admin` | 456 | client certificate CN `admin-back` |
| `merchant` | 126 | client certificate CN `merchant-back` |
| `sandbox` | 67 | `merchant-back` or `admin-back` (parallel Sandbox plane) |
| `checkout` | 20 | client certificate CN `checkout-back` |
| `internal` | 3 | `GET /health`, `GET /internal/auth/jwks.json` and `POST /internal/auth/introspect` (mTLS CN allow-list) |

The CN table (`pg_mtls::allowed_channel_cns`) matches whole path segments. `/internal/sandbox` accepts both edge identities; any unknown `/internal/*` path fails closed with an empty allow-list. `/health` accepts any valid client certificate but has no CN check. The CN strings keep the historical `*-back` names for certificate compatibility; the Rust binaries are `admin-edge`, `merchant-edge` and `checkout-edge`.

Route lookup prefers an exact path over a `:parameter` template, and a static route (`/disputes/export`) wins over a template (`/disputes/:id`). The table is immutable after first use.

### 3.4 Authentication and authorisation

`bins/core-rs/src/auth.rs` implements the double check:

- A bearer token is required where the policy says `session`, `api_token` or `session_or_api_token`.
- `pg_live_…` / `pg_test_…` v1 tokens and the v2 `pg_<plane>_<publicId>_<secret>` format resolve an API-token principal by hash/prefix, plane, revocation, scopes, IP allow-list, expiry, merchant state and `last_used_at`.
- Otherwise a session JWT is verified: HS256 by default, Ed25519 (`SESSION_SIGNING_V2_ENABLED=true`) in v2, audience and expiry, `jti` revocation (shared Redis auth-state first, `session_revocations` table as the durable copy), user `ACTIVE`, `sessionsInvalidBefore`, and a non-empty authority set. `session_v2` adds JWKS publication at `GET /internal/auth/jwks.json`, dual-accept verification during rotation and refresh-token family rotation with reuse detection.
- The route policy then applies the principal guard (`staff`/`merchant`), an API token is refused on merchant session routes (`403 API_TOKEN_SCOPE_VIOLATION`), merchant scope is required where declared (`S-SEC-02`), MFA is re-checked centrally before authority probing (`S-SEC-04`), and authorities use OR semantics (with `*` satisfying).
- The dispatcher never decides business authority itself; handlers still enforce central-core checks. Edge and UI authorities are advisory.

`SYSTEM_AUTOMATION` can be a maker but is rejected as a checker and as a human actor.

### 3.5 Body limits and raw bytes

`pg_http::limits` and `bins/core-rs/src/http.rs` mirror the Express parser contract:

- raw-body paths (checkout inbound, KYB upload, reconciliation upload, assets, AML evidence, dispute attachments) read the exact bytes with a per-path cap (25 MB default, 100 MB reconciliation, 50 MB AML evidence, 5 MB assets);
- JSON under `/internal/{admin,merchant}/report-engine` has a 24 MB limit and answers the wrapped `413 PAYLOAD_TOO_LARGE`; every other JSON body is 1 MB;
- urlencoded bodies are 1 MB;
- a declared `Content-Length` above the limit is refused before routing; a chunked body is capped while streaming;
- malformed JSON maps to the parity envelope `400 SERVER_ERROR`.

Handlers that accept JSON call `parse_json_body_for_path`, which runs the PAN/CVV guard (`security::pan`) before the request reaches business logic. Error messages and structured details are PAN-redacted before they are logged or returned.

### 3.6 Error envelope and 404

`pg_http::ApiError` serialises as:

```json
{ "code": "STRING", "message": "STRING", "reference": "request-id", "details": {} }
```

`reference` is filled from the request id when absent. `details` is optional. A non-`ApiError` failure becomes `500 SERVER_ERROR` with the same reference. A panic in a handler is caught (`http::catch_panic`) and becomes the same 500 envelope, with the message PAN-redacted before logging. Unknown paths return the Express `finalhandler` HTML page (`Cannot GET /path`), not a JSON envelope.

### 3.7 Request ids, logging and access logs

`RequestId::from_incoming` accepts `x-request-id` when it matches `^[A-Za-z0-9._:-]{1,128}$`; otherwise it generates a UUIDv4. One value is used for the response header, the error `reference`, the console short id and the access-log row.

`logging::format_request_line` prints the ISO timestamp, a six-character short id, method, path, status, duration and optional length. The access-log sink batches rows into the dedicated log database (`http_access_logs`) with a bounded buffer (`STORAGE_LOG_BUFFER_MAX`, 250 ms flush); a closed sink or a database error only drops rows. The row stores the matched route template, never the concrete URL with ids, plus channel, status, duration, actor id and client IP. The edge-forwarded `x-real-client-ip` is honoured only for a verified edge channel and must parse as an IP; otherwise the socket peer is used.

### 3.8 Database pools, unit of work and read replicas

`pg_db::pool` normalises PostgreSQL URLs, parses `DATABASE_URL`, `DATABASE_REPLICA_URLS`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `LEADER_ELECTION_DATABASE_URL` and `REPORT_READONLY_DATABASE_URL`, and opens sqlx pools with a bounded acquire timeout and statement cache. The main pool is the runtime role (`pgw_core_rt` / a member of `pgw_app` in a deployed environment), not the migration owner.

`pg_db::uow` is the transaction envelope: `statement_timeout = max(1000, timeoutMs − 250)`, buffered `outbox_events` and `audit_outbox` rows flushed in the transaction, and a commit LSN (`pg_current_wal_flush_lsn()` after commit, with the in-transaction `pg_current_wal_lsn()` fallback). It is the shared seam used by the ledger, governance and checkout paths; no domain module opens long ad-hoc transactions where a UoW is expected.

`pg_db::replica` routes reads to a lag-bounded replica: the monitor samples `pg_last_wal_replay_lsn()` every 150 ms, marks a node unhealthy after two consecutive failures, and falls back to the primary when the requested consistency (`Primary`, `Replica { max_lag_ms }`, `AtLeastLsn`) cannot be met. Replicas are best effort at boot.

### 3.9 Schema gate, execution-plane fence and transport posture

Before any listener or worker exists, `AppState::connect`:

1. requires `KMS_MASTER_KEY` (session verification and the vault);
2. opens the main pool and calls `pg_db::assert_schema_compatible`, which accepts only `[REQUIRED_SCHEMA_VERSION − 1, REQUIRED_SCHEMA_VERSION]` (currently `[47, 48]`) and reports `SCHEMA_VERSION_INCOMPATIBLE have=X need=[47,48]` (or `have=missing`);
3. calls `security::plane_fence::assert_boot_fence`, which reads `system_execution_plane` and matches it against `EXECUTION_PLANE` (`LIVE`/`SANDBOX`); a production (client-certificate) process refuses a mismatch, a development/test process logs it;
4. refuses plain HTTP in production or on a non-loopback bind (`security::transport`).

Read replicas must serve the same execution plane as the primary; a replica on the other plane is fatal in the production identity posture and skipped otherwise. A process can never read Live data through a Sandbox pool or vice versa.

### 3.10 Storage, Redis and leader election

The process does not have a `getStorageEngine()` singleton any more. `AppState` owns the pools and the domain crates own their SQL:

- `pg-ledger` owns posting, checkpoints, shard reads and the daily-balance projection;
- `pg-db` owns the UoW, audit append, replica router, list contract, RLS helper and leader election;
- `pg-workers` owns the outbox relay, audit shipper, background-job queue and every worker;
- `pg-redis` owns the cache conventions, velocity Lua script, sliding-window limiter, revocation/auth-state store and realtime bus.

Redis is optional at boot. A Redis failure only disables the fast paths: session revocation falls back to the `session_revocations` table and the bind-check state uses the process fallback; velocity uses `REDIS_VELOCITY_FAILURE_POLICY` (`local-fallback` default, `fail-open`, `fail-closed`).

Singleton workers use `pg_db::PgLeaderElection` over the session-safe `LEADER_ELECTION_DATABASE_URL` (direct PostgreSQL or a PgBouncer `pool_mode=session` alias). When workers are enabled the boot probe proves that a second client cannot acquire the probe key and that `pg_locks` ownership survives; every tick re-proves the backend PID and the advisory row, failing closed. The leader pool is one connection.

### 3.11 TLS, mTLS and certificate reload

The server uses rustls with TLS 1.3, HTTP/1.1 ALPN, `requestCert` semantics and a client CA. `pg_mtls::ReloadableTlsMaterial` loads the CA, leaf and optional CRLs; `MTLS_RELOAD_SECONDS` (default 60, 0 disables) and `SIGHUP` reload changed material without rebinding. A CRL policy can be configured; an invalid reload keeps the previous material and logs a warning.

The CN table is the first authorization decision for `/internal/*`, but it is not the only one: the bearer principal, merchant scope, MFA and authorities are re-checked in core. The edge's forwarded client address is trusted only after the CN check.

### 3.12 Configuration surface

`CoreConfig::from_env` reads, among others:

- process: `HOST` (127.0.0.1), `PORT` (4000), `APP_RELEASE`, `APP_COMMIT`/`GIT_COMMIT`, `NODE_ID`, `METRICS_BIND`, readiness/SO_REUSEPORT options;
- identity: `MTLS_REQUIRED`, `MTLS_CA_CERT_PATH`, `MTLS_SERVER_CERT_PATH`, `MTLS_SERVER_KEY_PATH`, `MTLS_CRL_PATH`, `MTLS_RELOAD_SECONDS`, `KMS_MASTER_KEY` (≥16 chars), `EXECUTION_PLANE`;
- data: `DATABASE_URL`, `DATABASE_REPLICA_URLS`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `LEADER_ELECTION_DATABASE_URL`, `REPORT_READONLY_DATABASE_URL`, `PGBOUNCER_ENABLED`, `PG_POOL_CONNECT_TIMEOUT_MS`, `PG_STATEMENT_CACHE`;
- cache/realtime: `REDIS_URL`, `REDIS_NODES`;
- workers: `WORKER_ENABLED`, `WORKER_BACKGROUND_JOBS_ENABLED`, `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY`, `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS`, worker cadences and `WORKER_DISABLED`;
- logging: `STORAGE_LOG_BUFFER_MAX`, `STORAGE_LOG_FLUSH_INTERVAL_MS`;
- Evolution security: `SESSION_SIGNING_V2_ENABLED`, `SESSION_SIGNING_ED25519_SEED`, `SESSION_SIGNING_KEY_ID`, `SESSION_REFRESH_TOKENS_ENABLED`, `SESSION_REFRESH_TTL_SECONDS`, `VAULT_V2_WRITE_ENABLED`, `VAULT_V2_ACTIVE_VERSIONS`, `VAULT_V2_BOUND_AAD_ENABLED`.

Unknown keys are ignored like the process environment. Secrets are never printed; connector URLs are redacted in errors.

### 3.13 Health and readiness

`GET /health` (client certificate, no CN check) always answers 200 with:

```json
{
  "msg": "OK|DEGRADED",
  "status": "ok|degraded",
  "service": "core-back",
  "release": "…|null",
  "commit": "…|null",
  "leader": { "endpoint": {...}, "held": [...], "expected": [...], "backendPid": …, "lastProbeAt": …, "lostCount": …, "probeOk": … } | null,
  "queue": { "enabled", "queued", "oldestQueuedAgeMs", "thresholdMs", "degraded", "error"? },
  "workers": [ … ],
  "implementation": "rust"
}
```

It degrades when workers/background jobs are disabled, the queue probe fails, or the oldest queued job exceeds `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS` (default 300 s). The `workers` array is the worker runtime snapshot (running, leader, interval, ticks, failures, last success/error, processed, backlog). Channel health routes (`/internal/{admin,merchant,checkout}/health`) return the static channel payload after the CN check.

An optional readiness listener (`PGCTL_READINESS_PORT`) answers the release identity for load balancers. `METRICS_BIND` starts a separate loopback Prometheus listener with `pg_core_http_requests_total`, duration histograms, uptime, pool gauges, worker gauges and one `pg_core_leader_held{key=…}` series per expected singleton key.

## 4. Contracts and invariants

1. **Core is not a public HTTP service.** It is reachable only over the private LAN with mTLS; the edges are the public surface.
2. **No route runs before the channel CN guard** on `/internal/*`; an unknown internal prefix fails closed.
3. **The schema gate runs at boot, before any listener or worker.** A database outside `[N−1, N]` cannot serve.
4. **The process and database execution planes must match.** A production process refuses a cross-plane database.
5. **Every response carries one request id**, used as the error reference and in the access log.
6. **Raw bytes precede JSON parsing** for the inbound/KYB/reconciliation upload paths.
7. **Business errors use the envelope**; unexpected failures do not leak internals.
8. **The main pool uses the runtime role, never the migration owner.**
9. **A worker runtime is only started after the listener is bound** and is stopped during graceful shutdown.
10. **Ed25519/Vault v2/RLS are opt-in capabilities**, not implicit behaviour; the defaults remain HS256, Vault v1 and explicit tenant context.

## 5. Data / API / config / deployment surface

### 5.1 Foundation code paths

| Concern | Code |
| :--- | :--- |
| Binary, CLI, boot/shutdown, metrics | `backend-rs/bins/core-rs/src/main.rs` |
| Request pipeline | `backend-rs/bins/core-rs/src/app.rs` |
| Body limits, error envelope, logging finish | `backend-rs/bins/core-rs/src/http.rs` |
| Request id | `backend-rs/crates/pg-http/src/request_id.rs` |
| Route registry and policy check | `backend-rs/bins/core-rs/src/routes/mod.rs`, `routes-policy.json` |
| Session/API-token double check, revocation | `backend-rs/bins/core-rs/src/auth.rs`, `crates/pg-domain-auth/src/**` |
| Process state, pools, replicas, Redis, leader | `backend-rs/bins/core-rs/src/state.rs`, `crates/pg-db/src/**` |
| Schema gate | `backend-rs/crates/pg-db/src/schema_gate.rs` |
| Plane fence / transport refusal | `backend-rs/bins/core-rs/src/security/{plane_fence,transport}.rs` |
| mTLS material, CN table, CRL/reload | `backend-rs/crates/pg-mtls/src/lib.rs`, `main.rs` |
| Config | `backend-rs/bins/core-rs/src/config.rs`, `crates/pg-config/src/**` |
| Health | `backend-rs/bins/core-rs/src/health.rs` |
| Access-log sink | `backend-rs/bins/core-rs/src/logging.rs`, `crates/pg-db/src/audit.rs` |
| UoW / outbox / audit outbox | `backend-rs/crates/pg-db/src/uow.rs` |
| Read replicas | `backend-rs/crates/pg-db/src/replica.rs` |
| List contract | `backend-rs/crates/pg-db/src/list_query.rs` |
| RLS helper | `backend-rs/crates/pg-db/src/rls.rs` |

### 5.2 Foundation routes

- `GET /health` — process health.
- `GET /internal/admin/health`, `GET /internal/merchant/health`, `GET /internal/checkout/health` — channel health.
- `GET /internal/auth/jwks.json` — Ed25519 public keys for v2 session verification.
- `GET /internal/admin/auth/me` — authenticated staff probe (used by the session double check).
- Every business route under `/internal/{admin,merchant,sandbox,checkout}`; there is no `/api/*` mount.

### 5.3 Environment essentials

`DATABASE_URL`, `LEADER_ELECTION_DATABASE_URL`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `REDIS_URL`, `KMS_MASTER_KEY`, `MTLS_*`, `EXECUTION_PLANE`, `WORKER_ENABLED`, `WORKER_BACKGROUND_JOBS_ENABLED`, `METRICS_BIND`, `APP_RELEASE`. The generated `appendices/env-and-config-matrix.md` is authoritative for the full set.

## 6. Operational usage

### 6.1 Local boot

1. `mtls` certificates (deploy: `pgctl pki dev`).
2. Set `DATABASE_URL`, `KMS_MASTER_KEY`, `EXECUTION_PLANE=LIVE`.
3. `core-rs migrate deploy` (or `migrate status --check` first).
4. Optional: `core-rs seed base`.
5. `core-rs serve`; probe `/health` over mTLS with a client certificate.
6. For a development shell without certificates: `MTLS_REQUIRED=false` and a loopback bind only.

### 6.2 Diagnosing a start failure

| Message | Meaning |
| :--- | :--- |
| `SCHEMA_VERSION_INCOMPATIBLE have=… need=[47,48]` | Run the matching `core-rs migrate deploy`; do not start an older binary against a newer schema. |
| `PLANE_FENCE_VIOLATION` / plane mismatch | `EXECUTION_PLANE` and `system_execution_plane` disagree; wire the process to its own database. |
| `AUTH_REQUIRED` on a route you expected anonymous | The route policy requires a session; only channel health and the edge auth routes are unauthenticated. |
| `mTLS certificates are not configured; serving plain HTTP` | `MTLS_REQUIRED=false`; never use this in production. |
| `Refusing to start core-back: WORKER_ENABLED is disabled…` | Enable workers or set `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true`. |

### 6.3 Adding a route

1. Add a `Policy` and handler to the owning module (`routes/{merchant,checkout,admin_*}`), with channel, authentication, authorities, merchant-scope rule and body rule.
2. Run `core-rs routes export` and commit `routes-policy.json`; `core-rs routes check` must pass.
3. Add the channel CN only if a new edge identity is introduced; otherwise reuse the existing table.
4. Add a test that proves the authority/scope and the error envelope.

## 7. Status and deviations

### Implemented

- ntex/Tokio server with the request pipeline, route registry and Express-compatible 404.
- 672 mounted routes with a policy for each and a CI route-contract gate (schema 54, 83 migrations).
- mTLS 1.3, CN channel binding, CRL-aware reloadable material.
- Boot-time schema window [N−1, N] and execution-plane fence.
- Session (HS256/Ed25519 v2), API token v1/v2, revocation, MFA and authority checks.
- PostgreSQL pools, UoW with outbox/audit and commit LSN, replica router, RLS helper.
- Redis cache/velocity/realtime/revocation wiring with documented fallbacks.
- Bounded body limits, PAN redaction, stable error envelope.
- Access-log sink, metrics listener, readiness listener, health payload, systemd notifications.
- Graceful shutdown that stops workers and releases leader keys.

### Partial

- **Metrics.** HTTP and process metrics exist, but per-route labels are deliberately omitted, and `db_queries`/`db_duration_ms` are recorded only when a handler counts them.
- **RLS.** The helper and policies are installed; only callers that set a tenant context get enforcement.
- **Public surface.** There is no `/api/public`; the design's optional public namespace is not part of the Rust core.
- **Parity error semantics.** Malformed JSON and oversized plain bodies keep the historical `SERVER_ERROR` codes rather than a precise taxonomy.

### Missing / deferred

- A per-request timeout middleware (handlers own their timeouts).
- A request-drain counter beyond ntex's 10 s graceful shutdown window.
- A public discovery/health surface.
- Automatic key rotation orchestration for Ed25519/Vault v2 (the settings exist; the operational rotation is deploy-driven).

### Known risks

- A stale binary can still start against the N−1 schema (that is the intended rolling window); it must not be run against N−2.
- A misconfigured `MTLS_REQUIRED=false` on a non-loopback host is refused, but a loopback plain-HTTP process is still possible in development.
- `KMS_MASTER_KEY` is a process secret; losing it invalidates sessions and Vault ciphertext.

## 8. Verification and tests

- `backend-rs/bins/core-rs/tests/shell.rs` covers health, channel mounting, request ids, the error envelope and the mTLS guard.
- `backend-rs/crates/pg-db/tests/live_pg.rs` covers pools, UoW, replica routing and the schema gate against PostgreSQL.
- `backend-rs/crates/pg-domain-auth/tests/{golden_session_jwt,golden_api_token,golden_mfa,idor_matrix}.rs` pin session/API-token/MFA behaviour and cross-tenant reads.
- `backend-rs/bins/core-rs/tests/migrate_pg.rs` covers the migrator the boot gate depends on.
- The full workspace gate is `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace`, `cargo test --workspace --doc`, `core-rs migrate lint`, `core-rs routes check`, `sha256sum -c tests/golden-vectors/MANIFEST.sha256`.

Verified 2026-12-02: 653 routes, 59 migrations, 5,301 tests passed / 3 skipped / 0 failed. 2026-12-17 audit closure: 672 routes, schema 53 / 82 migrations, integrated fresh-PG18 + Redis workspace suite green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored), `migrate lint` 82/0, schema gates 544/0/0.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §2.1 service roles, §2.2 mTLS transport.
- `design/90-archive/delivery-logs/opencode_technical_delivery_design.md` §4.1 server/CN guard, §28 storage runtime.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §2.1 ports and §2.2 unit of work.

### Code paths

- `backend-rs/bins/core-rs/src/{main,app,http,auth,state,config,health,logging}.rs`
- `backend-rs/bins/core-rs/src/routes/mod.rs`
- `backend-rs/crates/pg-http/src/**`, `pg-mtls/src/lib.rs`, `pg-db/src/**`, `pg-domain-auth/src/**`, `pg-config/src/**`, `pg-redis/src/**`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/code-surface-map.md`

## 10. Change history

- 2026-11-03: Initial canonical core foundations part written against the TypeScript tree.
- 2026-12-02: Rewritten for the Rust/ntex implementation: boot schema gate and plane fence, request pipeline, 653-route registry, session/API-token v2, mTLS reload/CRL, pools/UoW/replicas, metrics/readiness and the embedded Rust CLI. Retired TS/Express/Prisma paths and resolved the stale "no boot schema gate" gap.
