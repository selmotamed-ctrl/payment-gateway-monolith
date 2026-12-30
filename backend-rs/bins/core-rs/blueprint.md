<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# core-rs blueprint

Generated from: `core.foundations`, `core.api`, `core.engine`, `core.ledger`, `core.governance`, `core.workers`, `core.storage`, `core.data`, `core.search`, `core.backup`, `core.seeder`, `core.tests`.

## Core Foundations

> Status: `implemented` · Last verified: 2026-12-02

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

## Core API Surface

> Status: `implemented` · Last verified: 2026-12-29

## Route and summary regression coverage

The merchant route test checks the 49 frozen GETs plus the Rust payment detail GET at `/internal/merchant/payments/:id`. The application summary fixture counts its single UNKNOWN attempt, yielding a success rate of 0.00%.

## Admin earnings fields

The attempt detail exposes four-place strings `confirmationIncome`, `confirmationCost` and `currentNetRevenue` from the linked confirmation journal. The current figure includes posted income and expense changes from executed adjustments and fee variances. Missing confirmation and support redaction yield null. Profitability adds `allTimePlatformIncome`, `earningsMismatch` and a Sandbox-only `journalNetRevenue` comparison (null on Live). The export uses the same snapshot.

## Checkout window lifecycle

The link-scoped cancel endpoint accepts an optional `windowEvent` of `OPEN` or `CLOSE` with a required per-document `idempotencyKey`. These notifications return the observed attempt status. They never invoke the gateway cancel phase. An ordinary cancel request retains its existing behavior.

## 1. Purpose and scope

This part maps the Rust core's internal HTTP surface: the channel namespaces, the route families, authentication and authority behaviour, the shared list/export/summary contract, the maker-checker subjects and execution, and the checkout/inbound paths. The generated `appendices/api-route-matrix.md` is the authoritative one-row-per-route inventory.

At verification time `core-rs routes check` reports **679 mounted routes** (schema 55). The registry is declared once in `routes::mounted_routes()` (modules under `bins/core-rs/src/routes/**`) and exported to `bins/core-rs/routes-policy.json`; a route cannot exist without a policy, and a policy cannot name a route the binary does not mount. The 2026-12-17 audit campaign added `GET /internal/admin/provider-policy` and `POST /internal/auth/introspect` (plus per-plane/object-storage route scoping and route-policy entries for the new provider-identity enumeration), taking the inventory from 653 to 672; the 2026-12-28 admin detail remediation added `GET /internal/admin/applications/:id/summary` and `GET /internal/admin/payment-links/:id` (672 → 675); the 2026-12-29 financial integrity remediation added four `/internal/admin/finance/integrity/*` routes (675 → 679).

## 2. Design intent (extracted and synthesized from ./design)

The design defines three machine surfaces and one optional public surface:

- **Admin internal API** `/internal/admin/*`, called only by `admin-edge` over mTLS: users, onboarding/KYB, merchants, approvals, AML, gateways/rails/routes, credentials, reconciliation, disputes, adjustments, cash-outs, commissions, velocity, finance, settings, incidents, audit, backups, object storage, reports and academy.
- **Merchant internal API** `/internal/merchant/*`, called only by `merchant-edge`: auth, onboarding, wallets, applications, links, payments, disputes, cash-outs, tokens, credential sets, users, POS, webhooks, report studio and the external API. External calls use `pg_live_`/`pg_test_` tokens with scopes and optional CIDRs.
- **Checkout internal API** `/internal/checkout/*`, called only by `checkout-edge`: link resolution, initiate, confirm/resend/cancel/capture/settlement-fetch, browser return, SSE status and raw inbound webhooks. It never accepts a client-supplied amount or currency.
- **Sandbox plane** `/internal/sandbox/*` on the second core process: merchant/admin Studio read models, Fake Rails control and destructive sandbox actions, authorised by the same edge identities.
- **Public API** `/api/public/*` was reserved; the Rust core does not mount it.

The design expects a stable error envelope, validation at the edge and in core, stable list contracts, export/summary variants, maker-checker on every sensitive decision and authority checks on every admin operation.

## 3. As-built architecture

### 3.1 Channels, mounting and authentication

| Channel | Prefix | Edge identity | Route count | Bearer behaviour |
| :--- | :--- | :--- | ---: | :--- |
| Admin | `/internal/admin` | `admin-back` | 462 | session after the auth routes; 353 routes declare explicit authorities |
| Merchant | `/internal/merchant` | `merchant-back` | 127 | session, except the public auth routes and the 14 `session_or_api_token` external routes |
| Sandbox | `/internal/sandbox` | `merchant-back` or `admin-back` | 67 | session; the handler scopes the merchant from the principal |
| Checkout | `/internal/checkout` | `checkout-back` | 20 | no bearer; link key/attempt token capability |
| Internal | `/health`, `/internal/auth/jwks.json`, `/internal/auth/introspect` | any valid certificate / none | 3 | `/health` none; introspect/JWKS mTLS CN allow-list |

Only 52 routes have `authn: none` (health, channel health, admin/merchant auth entry points, JWKS, introspection and certificate verification). 609 are session-only and 14 accept a session or an API token; API tokens are rejected on all session-only routes (`403 API_TOKEN_SCOPE_VIOLATION`). 107 routes require a merchant binding (`merchantScope: required`).

The checkout edge maps `/api/v1/pay/* → /internal/checkout/pay/*`, `/api/v1/return/* → /internal/checkout/return/*` and `/api/v1/inbound/* → /internal/checkout/inbound/*`. The merchant edge maps `/api/v1/merchant/*` to the merchant channel and `/api/v1/external/*` to `/internal/merchant/external/*`; the admin edge maps `/api/v1/admin/*` to `/internal/admin/*`. Edge-specific behaviour belongs to `02-edge-services/**`.

Authentication is the double check described in `00-foundations.md` §3.4: session JWT (HS256 or Ed25519 v2), API token v1/v2, revocation, MFA re-check, principal guard and OR-semantics authorities. An API token may call only `/internal/merchant/external/*`; any merchant session route answers `403 API_TOKEN_SCOPE_VIOLATION` when presented with one.

### 3.2 Admin namespace

The admin surface is grouped by URL prefix. Counts are route rows, including list/export/summary variants.

| Family | Routes | Representative routes | Authorities |
| :--- | ---: | :--- | :--- |
| Auth | 10 | `POST /auth/login`, `/auth/mfa`, `/auth/mfa/resend`, `/auth/password/forgot`, `/auth/password/reset`, `/auth/logout`, `/auth/change-password`, `/auth/accept-invitation`, `POST /auth/refresh`, `GET /auth/me` | public entry points; `me` session |
| Users | 9 | `GET/POST /users`, `PATCH /users` (bulk by id), `GET/PATCH /users/:id`, summaries/exports; detail returns authority-scoped `capabilities`, audit events by/about the user and recent MFA challenges. The list enriches roles, direct/denied authorities, provenance, SoD warnings and the state version with three set-based queries for the whole page (`pg_gov_exec::access_roles::enrich_users`), not per row; the detail uses the same enrichment for one user | `user:*` / `security:*` (`security:write` for MFA and maker/checker fields) |
| Join requests / KYB | 28 | list/export/summary, `admin-assisted`, profile, beneficial owners, documents, `submit`, `withdraw`, `checklist`, `screening/retry`, `assign`, `request-info`, `decide`; `/kyb-documents/:id/{review,request-replacement,request-revalidation}` | `kyb:*` / `compliance:*` |
| Merchants / 360 | 28 | list/export/summary, detail, transactions, applications, wallets, cash-outs, disputes, adjustments, notifications, audit events, stats, pending/detail changes, owners, `propose-edit`, `suspend`, `reinstate`, `close`, `revalidations` | `merchant:*` |
| Approvals | 9 | list/export/summary/detail, `approve`, `reject`, `extend-emergency`, `withdraw` | `approval:read`, `approval:check` + domain checker |
| AML | 67 | screenings, matches, cases/evidence, rules, reporting rules and bindings, report schemas/compile/simulate/template/workbook, reports/payload/outputs/request-approval/submit/acknowledge/file, filing adapters, schema defaults, context catalog | confidential AML or reporting authority |
| Incidents | 16 | list/export/summary/detail, create/patch/transition/timeline/responders/actions/links/communications/report | `case:*` / `security:*` |
| Operator cases / inquiries | 19 | list/export/summary/detail, bulk inquire/assign/state, resolve, acknowledge; gateway inquiry schedules | `case:*` / `operator:*` |
| Gateways / rails / routes / credentials | 61 | gateways, versions, environment/auth/settings/crypto/flows/channels/status-rules/error-maps, dry-run/run-suite/submit-approval/rollback, spec transcript/verify/import, rails/fields, routes/state, route health/probe/override, assets, wire logs, credential sets | `gateway:*`, `credential:*` |
| Finance | 18 | profitability, liquidity, route caps, invariant check, journal entries, GL accounts/shards/checkpoint/repair, settlement sweeps, fee variances | `finance:*` |
| Reconciliation | 10 | sources, runs, summary/export, upload, MT940/CAMT.053 preview | `reconciliation:*` |
| Disputes / adjustments / cash-outs | 24 | list/export/summary/detail, evidence, create; adjustments; cash-outs and `process` | `dispute:*`, `finance:*`, `cashout:*` |
| Commission / velocity | 10 | profiles/history/create/expire, velocity rules/history/create/deactivate (create may propose an approval) | `commission:*`, `velocity:*` |
| Settings / config / control | 31 | platform settings/history/restore, checkout support, config v1 definitions/values/history/rollback, workers v1, feature flags, policies, sandbox sync | `settings:*`, `system:*`, `ops:*` |
| System / audit / stats | 22 | stats overview/recent activity/exports, audit logs/export/summary/client export, jobs/outbox/audit-outbox/notifications + requeue/retry, backups overview/catalog/trigger/policy/drill. `GET /system/jobs-outbox/summary` resolves its independent scalars (unpublished/oldest outbox, audit queue/oldest, failed notifications, 24 h job breakdown) in one statement with scalar subqueries instead of seven sequential queries | `security:*`, authenticated stats |
| Object storage | 7 | summary, objects, object detail, access logs, legal hold, maintenance | `system:storage` / `security:*` |
| Report engine | 31 | catalog, specs/versions/publish/default/suspend, chrome, execute/preview/export/migration, merchant report oversight | `report_engine:*`, `report:*` |
| Academy | 9 | progress, certificates/revalidation/revoke, exams eligibility/start/submit, team/export | session / `SECURITY_ADMIN` |
| Wallets / applications / transactions | 24 | wallets, applications, transactions, payment links, POS terminals, access tokens, attempts, inbound events | `merchant:*`, `gateway:*`, `attempt:*` |
| Operations / health / search | 4 | operations, health, options, global search | session |

Admin list endpoints apply `settings:read`, `gateway:read`, etc., as declared per route; `GET /stats/overview` and `POST /search` require a session but no additional authority.

**AML detail and case-ref search (UAT redesign, 2026-12-23).** `GET /internal/admin/aml/cases/:id` reads the pinned hold journal entry with `ref_type::text` (`admin_aml.rs`), so the PostgreSQL enum projects as text. The AML cases list splits a `search` value of the form `AML-<suffix>` (`split_case_ref_search`) and searches the hyphen-stripped case UUID suffix (`push_case_ref_condition`), so `search=AML-00021565` returns the canonical Case B record and `AML-FFFFFFFF` returns none.

Global search runs providers sequentially. The payment-attempt provider splits attempt-column matches from merchant-name matches so each can use its own index. A non-UUID term first reads the newest 20,000 attempts index-only through `payment_attempts_search_recency_cov_idx` (covering the five search columns and merchant id); if that window holds the candidate count the result is final. Otherwise the exact fallback runs: the attempt branch materialises the matching ids through the trigram GIN (`payment_attempts_trgm_search_idx`) in a `MATERIALIZED` CTE — forcing the index the planner otherwise skips in favour of an ordered 521k-row recency walk (697 ms measured; 4.9 ms via GIN) — and the merchant-name branch takes the newest `take` attempts per matching merchant through a covering-index `LATERAL` (a plain join flipped to a generic plan after five executions and walked all 521k rows for a term matching zero merchants; 0.33-0.47 ms after the rewrite). UUID terms go straight to the exact branch. Both branches apply the same Arabic-normalised predicate and the newest-`take` merge is exact.

### 3.3 Merchant namespace

| Family | Routes | Representative routes |
| :--- | ---: | :--- |
| Health/auth | 18 | `health`, `auth/register`, `auth/email/verify`, `auth/email/resend`, `auth/login`, `auth/refresh`, `auth/logout`, `auth/google/start|callback|exchange`, `auth/password/forgot|reset`, `auth/mfa/verify|resend`, `auth/accept-invitation`, `auth/me` |
| Onboarding | 9 | `GET/PUT onboarding/join-request`, `withdraw`, `submit`, `kyb-documents`, `beneficial-owners` (+ delete), `kyb-revalidations` |
| Wallets | 6 | list/create/detail, balance, statements, monthly export |
| Applications / links | 9 | applications list/create/detail/patch; links list/create/detail/attempts/cancel |
| Payments / disputes | 8 | payments list; disputes list/detail/evidence/attachments (+ content/delete) |
| Cash-outs | 2 | list/create |
| Tokens | 4 | list/create, `PUT /tokens/:id/ips`, delete |
| Credential sets | 5 | list/create/detail/rotate/verify |
| Users | 4 | list/create/patch/patch-by-id (application-scoped) |
| POS | 7 | terminals list/create/detail/patch, screens create, SSE stream, cancel |
| Webhooks | 9 | event types, endpoints list/create/patch/rotate-secret/test, deliveries list/redeliver/attempts |
| Report engine | 23 | catalog/execute, studio specs/chrome/usage/transcript/verify/preview/publish/archive/templates/clone/migration, autocomplete, merchant asset signed URL/download |
| External API (session or token) | 16 | links create/get/cancel, payments get/refund, events/events schema/openapi, webhooks endpoints/deliveries, reports catalog/execute/signed asset |
| Stats/options/events/assets | 6 | `stats/overview`, `options/:kind`, merchant events, report assets, sandbox mirror |
| Sandbox mirror | — | served by the Sandbox plane `/internal/sandbox/merchant/*`; the portal rewrites `/api/v1/merchant/sandbox/*` to it |

All merchant business routes carry a merchant binding and are tenant-filtered by `merchant_id` and, where the user is scoped, `app_scope_ids`. The external API binds the token to one application; a request naming another application answers `403 APP_SCOPE_VIOLATION`, and by-id reads answer `404` outside the token's application. Merchant API tokens use the v2 `pg_<plane>_<publicId>_<secret>` format with O(1) HMAC lookup; v1 remains accepted.

Merchant **domain events** (`/internal/merchant/events`), webhook **delivery attempts**, the OpenAPI 3.1 document and the signed report-asset URL are Evolution additions. The webhook fan-out stores one `merchant_webhook_deliveries` row per endpoint and event and one attempt row per delivery try; the portal reads attempts through `GET /webhooks/deliveries/:id/attempts`.

### 3.4 Checkout namespace

| Route | Behaviour |
| :--- | :--- |
| `GET /health` | channel health (CN only) |
| `GET /academy/certificates/:publicId` | public certificate verification; returns holder, track, badge, dates, status and content version only |
| `GET /pay/:linkKey` | resolves link, merchant, fee breakdown, visible rails, excluded reasons, support config and rail fields |
| `POST /pay/:linkKey/initiate` | validates rail/form/idempotency, resolves the visible route, runs the guard pipeline, creates the attempt and calls the engine initiate |
| `GET /pay/:linkKey/logs/:attemptId` | attempt state summary with hydrated `clientAction` and `publicOutputs` |
| `GET /pay/:linkKey/logs/:attemptId/status` | SSE stream with a Redis ring buffer and `Last-Event-ID` resume; database poll fallback |
| `POST …/confirm` | atomic claim, engine SUBMIT, trusted success, atomic ledger post |
| `POST …/resend` | atomic OTP resend reserve with `lastOtpSentAt`/max attempts; the gateway call is the rail's own resend step |
| `POST …/cancel` | atomic cancel and slot release before the point of no return |
| `POST …/capture` | CAPTURE phase (`E-F07`) |
| `POST …/settlement-fetch` | SETTLEMENT_FETCH phase (`E-F07`) |
| `POST …/client-event` | untrusted hint; triggers inquiry; monetary fields are rejected |
| `GET|POST /return/:attemptToken` | resolves the attempt by reference and runs the rate-limited inquiry; plain requests redirect to the configured checkout status page, while `?format=json` returns the core JSON payload directly (see `02-edge-services/03-checkout-back.md`) |
| `POST /inbound/:gateway/:env/:pathToken` | raw bytes, channel/environment check, dedupe, inbox row, synchronous verification, ack template; a transient failure answers `503 Retry-After` and leaves the row for the inbox worker |
| `GET /pay/:linkKey/sandbox-accounts`, `GET/PATCH …/sandbox-accounts/:id` | Sandbox payer inspector |
| `GET …/movements`, `GET …/sandbox-inspector` | Sandbox account ledger and attempt inspector |
| `POST …/sandbox-simulate` | Sandbox-only payment outcome/QR/webhook simulation |

Checkout has no bearer auth. The attempt token/`reference` is the capability. The route never accepts amount or currency; the edges additionally reject monetary fields before forwarding.

**OTP on the initial form (UAT redesign, 2026-12-23).** Visible-rail fields whose type is `OTP` (case-insensitive) are skipped by the initial pay summary (`checkout/pay.rs`) and are not required on initiate (`checkout/initiate_writes.rs`, unit test `otp_fields_are_not_required_on_initiate`). The payer submits the first form, the gateway returns the OTP client action, and the checkout shows the OTP screen with the payment reference; a retryable OTP step accepts only the OTP input.

### 3.5 Sandbox control plane

The Sandbox core mounts three families under `/internal/sandbox`:

- **merchant (30)**: Studio overview, wallets/applications/links/payments/tokens read models, wallet ledger, seed-history/seed-demo/reset, balance/cash-out/refund/dispute simulation, webhook test, reconciliation import.
- **admin (24)**: portfolio overview, merchant list/detail/overview, audits, Fake Rails accounts/scenarios/transactions/webhooks/statements, reset.
- **fake-rails (13)**: accounts/movements/holds/clearing, create/restore/adjust/reset, generate statement, settle.

Every action is scoped to the Sandbox database; the API is never allowed to touch the Live plane. The edge proxy adds the Sandbox-only path prefix and the `EXECUTION_PLANE=SANDBOX` process refuses a Live database (see `00-platform/05-sandbox-execution-plane.md`).

### 3.6 List, export and summary contract

`pg_db::list_query` is the shared contract:

- `page >= 1`, `pageSize` clamped to 1..200 (default 50), `sortDirection` `asc|desc`, `includeTotal` to skip the COUNT.
- `search` ORs over mapped paths; `contains`, `equals`, `in`, `booleans`, date ranges (`from`/`to` and `<name>From`/`<name>To`) and numeric ranges (`amountMin`/`amountMax`, score ranges) are ANDed.
- An unknown `sortKey` silently falls back to the default sort; `id DESC` is always appended as the tie-break.
- Offset pagination is the default. When every ORDER BY term is a top-level NOT NULL column (`createdAt`, `updatedAt`, `id` plus spec `keysetFields`), the query is keyset-eligible and a full page returns an opaque base64url `nextCursor`; a valid `cursor` replaces OFFSET. An invalid cursor is ignored. `total` is the filtered total; on a cursor page it follows the TypeScript legacy behaviour (the keyset predicate is part of the COUNT), with a dedicated cursor-total contract change tracked as a gap.
- The response is `{ [key]: rows, total?, page, pageSize, nextCursor? }`; `includeTotal=false` omits the COUNT.
- A filter mapped to a `uuid` column parses its value before binding; a malformed UUID is `400 INVALID_FILTER`, never a database `22P02`/500.
- An enum filter binds `$n::"EnumType"` instead of casting the column (`status::text`), so the enum index stays usable; filter keys are separate from the textual sort keys, so ordering is unchanged. Enum values are validated against the route's closed catalogue before rendering.

Keyset adoption (2026-12-02): merchant payments and links, AML cases/reports/rules, admin disputes, incidents, object-storage objects/access logs and report-engine merchant specs. Other lists remain offset-paged.

Exports reuse the list filters, fetch at most 5,000 rows without OFFSET, include `exported`/`truncated` (and sometimes `total`), write an audit row and return JSON. The portals render XLSX/CSV through the shared frontend export pipeline; core does not stream a server-side spreadsheet from these routes.

### 3.7 Maker-checker subjects and execution

The approval read model explains the request in human terms. `GET /internal/admin/approvals` hydrates `subjectContext` for the page in **one query per normalized subject type** (the same projection used by `GET /internal/admin/approvals/:id`, widened from `= $1` to `= ANY($1)`), plus per-subject fallbacks for string-keyed settings/flags and the confidential AML gate. List and detail contexts are byte-identical; the previous one-query-per-row hydration (up to the 200-row cap) is gone. `GET /internal/admin/approvals/summary` is one grouped aggregate over `(subject_type, state, mode)` (with expiry and ratification buckets), so the number of rows it reads is bounded by the number of groups, not the queue size. The context is a subject-specific projection: `USER` includes e-mail, role, status, maker/checker flags, MFA, `passwordSet`, `invitationAccepted`, invitation expiry, authority map, invited-by and timestamps; cash-out includes the merchant, amount, currency and wallet; AML, reporting, credential-set, legal-hold, shard-repair and the other modelled subjects carry their own human fields. No password hash, MFA secret, credential ciphertext or token hash is ever selected. AML case context keeps the confidential AML gate. `GET /internal/admin/users/:id` also returns `pendingApproval` (the open `USER` approval for that account, when one exists) so the console can link to the existing request instead of offering another one. The polled AML and regulatory summaries are single statements: `GET /internal/admin/aml/{screenings,cases,rules,reports}/summary` resolve their scalar counts and distributions together in one round trip (distributions through `jsonb_object_agg`) instead of 4-8 sequential queries, with the same payload and text-sorted count keys. The polled operations summaries follow the same rule: `GET /internal/admin/{disputes,adjustments,cashouts}/summary` resolves their distributions (status/state/type), per-currency roll-up, open (and executed) buckets, overdue/due-soon counts and oldest timestamps in one `UNION ALL` statement each; `GET /internal/admin/audit-logs/summary` resolves its total, 24 h and distinct-actor scalars in one statement beside the two grouped distributions (5 → 3 statements). `GET /internal/admin/merchants/export` runs the merchant count once and sets `includeTotal=false` on every page after the first, so a 201-row export executes exactly one count statement (verified with `pg_stat_statements`). `GET /internal/admin/merchants` resolves each page's pending-approval counts and latest join request in one `UNION ALL` statement (2 → 1 per page). `GET /internal/admin/settings/summary` (the live route) uses the same single-statement shape as the export helper: a `DISTINCT ON (key)` latest-version CTE with scalar counts and a `jsonb_object_agg` scope distribution, instead of streaming every settings version. `GET /internal/admin/finance/liquidity` aggregates the cash-out queue per currency (`FILTER` counts plus the next-day demand sum) and the 90-day settlement ageing into three buckets in SQL, instead of streaming every cash-out and every successful attempt. `GET /internal/admin/merchants/summary` groups the portfolio distributions (status/kyb/risk/channel), the two KYB-review buckets and the pending-approval scalar in one statement instead of streaming every merchant row and running a second count. `GET /internal/admin/finance/journal-entries/summary` resolves its total, 24 h and unbalanced-entry scalars in one statement beside the volume distribution (4 → 2 statements). `GET /internal/admin/merchants/:id/wallets` (Merchant 360) now reads the page's live balance, shard-checkpoint sum and pending cash-out count as scalar columns on the list statement, instead of the shared wallet reader plus two set-based queries; the merchant-wide wallet load is gone, so a page costs **6 → 2 statements** for financial users and renders identical balances. The sandbox Studio wallet list resolves its four per-wallet counters (applications, links, pending cash-outs, payments) in one `UNION ALL` statement instead of four grouped queries, and the same helper feeds the wallet detail counts. The sandbox admin merchant-detail route reads its wallets together with the live shard sums and checkpoint summaries in one statement (the shared wallet-amount reader was a second round trip for the same wallet set). The shared sandbox wallet-amount reader resolves live shard sums and the checkpoint summary in one statement now (`LEFT JOIN` of the shard-total and checkpoint aggregates per account), so every sandbox screen that lists wallet balances (merchant detail, overview, Studio wallets) spends one fewer round trip. `GET /internal/sandbox/admin/merchants/:merchantId/overview` resolves its five compact counters (applications, links, attempts, cash-outs, disputes) in one scalar-subquery statement instead of five queries (7 → 3 statements with the wallet and audit reads). The sandbox Studio links and payments summaries compute their state/status distribution and their amount/use/confirmed (or charged/settled/fees/commission/net) totals in one statement each via a cross-joined `totals` CTE, with all-zero totals when the filter matches nothing (3 → 2 statements each). The sandbox Studio wallet, application and token summaries resolve their page counters (applications, links, payments, pending cash-outs; token total/active/revoked/expiring) in one scalar-subquery statement each instead of one query per counter. `GET /internal/admin/settings/checkout-support/summary` reads the latest config version plus the version count in one statement (instead of streaming every version), and the sandbox Studio overview aggregates payment counts, money totals and the 24 h sums per status in one grouped statement instead of streaming every attempt row. `GET /internal/admin/users/summary` and `GET /internal/admin/settings/summary` aggregate their staff-role/status/maker-checker counts and their keys/versions/scopes/time buckets in one grouped statement each (each was streaming every user or every settings version). `GET /internal/admin/{commission-profiles,velocity-rules}/summary` aggregate their counters and distributions in SQL (`GROUP BY calc_type, rail_code` / `scope_type, action` with `count(*) FILTER` buckets and `max(window_seconds)`), so the summaries transfer one row per group instead of every configuration row. `GET /internal/admin/merchants/:id/stats` derives the requested-currency wallet ids from the shared wallet-balance read (no duplicate wallet query) and resolves open disputes plus pending merchant approvals in one statement (8 → 6 statements). `GET /internal/admin/gateway-inquiries/summary` folds the overdue-schedule count into its status distribution (2 → 1 statement; `byStatus` still sums to `total`). `GET /internal/admin/gateways/:id/health` batches its per-route health samples and 30-day daily volumes into one statement each (`route_id = ANY(...)`), with the per-route 100-sample window applied in Rust after grouping, so a gateway with N routes costs 4 statements instead of 3 + 2N. `GET /internal/admin/routes/summary` aggregates the effective route health in SQL with the same CASE the helper applies (unexpired override wins, else computed state), so the summary counts groups instead of transferring every route row; `byHealth` and `byStatus` still sum to `total`. `GET /internal/merchant/stats/overview` reads the merchant wallets together with their shard-sum balances and per-wallet pending cash-out counts in one statement (the card sums only the selected currency's wallets) (one fewer round trip per dashboard poll; the natural-sign conversion is unchanged). `GET /internal/sandbox/admin/merchants/summary` derives the portfolio total from its status groups and resolves attempts, pending cash-outs and open disputes in one statement. `GET /internal/sandbox/admin/overview` resolves its ten sandbox catalogue/portfolio counters in one statement (12 → 3 statements with the plane row and sync audits). `GET /internal/sandbox/merchant/overview` resolves its eight Studio counters (applications, links, attempts, sandbox tokens, pending cash-outs, rails, gateways, routes) in one scalar-subquery statement beside the sync-audit page (10 → 3 statements). `GET /internal/admin/object-storage/summary` resolves its five independent storage scalars (active locks, legal holds, quarantine backlog, scrub errors/objects, total objects) in one statement beside the status and namespace roll-ups (6 → 3 statements). `GET /internal/admin/wallets/summary` folds the pending-cash-out wallet count into the wallet count statement (3 → 2 statements per request; the money-bearing per-currency balance query stays separate). The onboarding summaries also aggregate in SQL: `GET /internal/admin/join-requests/summary` and `GET /internal/admin/kyb-documents/summary` compute their status/risk/doc distributions, open-queue/SLA buckets, expiry windows and cross-merchant duplicate count in one grouped statement each instead of aggregating every row in Rust. `GET /internal/admin/stats/overview` resolves the merchant counts, UNKNOWN backlog and the join-request/AML/operator queue scalars in one statement, and aggregates the pending-approval queue by subject type in SQL (group counts, oldest, expired and emergency due) instead of transferring every pending row (11 → 6 statements per poll). `transactions/summary` folds the escalated-attempt count into the status distribution, and `reconciliation/summary` fetches the source count and every run's stats in one `UNION ALL` (the result distribution stays a second grouped query) (amounts stay typed `numeric` and are formatted by the shared `money4` path, so the payload is unchanged and `byCurrency` stays currency-sorted).

Approval concurrency is enforced by the partial unique index `approval_requests_one_open_subject_idx` on `(upper(subject_type), subject_id)` for `state IN ('DRAFT','PENDING_REVIEW','APPROVED')`. `write_support::create_approval_on` checks first and maps a concurrent unique violation to `409 APPROVAL_ALREADY_PENDING` with the existing `approvalRequestId` when available; the other producers that insert directly use the same helper. Executing a `USER` approval expires every other open request for that account, and a no-op `PATCH /users/:id` (the proposed values already match the row) answers `409 USER_NO_CHANGES` instead of creating an empty request.

Approvals live in `approval_requests` and are executed by `pg_gov_exec::execute_approval_subject` inside the checker's transaction. The dispatcher enforces a checker, system-automation refusal, maker ≠ checker and a domain checker role before dispatch. **27 subject types are executable**:

| Family | Subjects |
| :--- | :--- |
| Commerce | `MERCHANT`, `WALLET`, `APPLICATION`, `POS_TERMINAL`, `USER`, `JOIN_REQUEST`, `BENEFICIAL_OWNER`, `COMMISSION_PROFILE`, `VELOCITY_RULE` |
| Finance / ledger | `ADJUSTMENT`, `AML_CASE`, `OPERATOR_CASE`, `GL_SHARD_REPAIR`, `ROUTE_HEALTH_OVERRIDE` |
| Compliance / reporting | `AML_RULE`, `REPORTING_RULE`, `REPORTING_RULE_SCHEMA_BINDING`, `REGULATORY_REPORT`, `REGULATORY_REPORT_SCHEMA`, `FILING_ADAPTER` |
| Storage | `STORAGE_LEGAL_HOLD` |
| Gateway | `GATEWAY_VERSION` (twelve go-live gates) |
| Evolution / settings | `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING`, `CASHOUT_REQUEST` |

Execution is atomic with the subject mutation, the ledger posting where money moves, the audit row and the approval state change. Unknown/inapplicable subjects answer `409 NO_EXECUTABLE_SUBJECT`. `GATEWAY_VERSION` also evaluates the twelve gates (`MAKER_CHECKER_APPROVAL`, `SANDBOX_SCENARIO_SUITE`, amount/reference/crypto contracts, channel strength, rollback, route limits, evidence level, PCI scope, canary plan, alerts/runbooks) and supersedes the previous live version in the same transaction.

Approval lifecycle: `PENDING_REVIEW → APPROVED → EXECUTED`, or terminal `REJECTED` / `WITHDRAWN` / `EXPIRED`. Emergency suspension can execute immediately and is ratified later; unratified emergency actions escalate and lapse per the 24 h + 48 h policy. `extend-emergency` extends once, with a second officer.

Commission and velocity creation: an authorised maker may create directly, or set `proposeApproval: true` to create a `COMMISSION_PROFILE`/`VELOCITY_RULE` approval whose `subject_id` is pre-allocated and whose payload is `{kind: CREATE, ...}`; the checker transaction inserts the row (`catalog_create.rs`). Expiry/deactivation is always an approval.

### 3.8 Evolution endpoints

The Evolution Phase adds route families that are part of the surface, not side tables:

- `GET /internal/admin/config/v1/{definitions,values,history}`, `PUT /values`, `POST /rollback` — typed dynamic configuration with version history.
- `GET /internal/admin/workers/v1`, `PUT /workers/v1/:name` — worker controls batch/concurrency/dry-run/interval (approval).
- `GET/PUT /internal/admin/feature-flags[/:key]` — plane-aware flags with `rules_json`.
- `GET /internal/admin/policies/v1`, `POST /calendar`, `PUT /retry/:name` — retry/SLA/business-calendar policy.
- `GET/POST /internal/admin/sandbox/sync` — controlled Live→Sandbox reference-data sync (`pgctl sandbox sync`).
- `GET /internal/merchant/payments/:id` — merchant-safe single-payment inspection (attempt scalars, rail, gateway, link, application, wallet, safe adjustments/`refundableAmount`, disputes, and phase-level timeline without raw payloads, headers, GL internals, or Sandbox inspector); enforces `payment:read`, `merchant_id`, and `app_scope_ids`.
- `GET /internal/merchant/events`, `/external/events`, `/external/events/schema`, `/external/openapi.json` — merchant event catalogue and OpenAPI 3.1.
- `GET /internal/auth/jwks.json`, `POST /internal/{admin,merchant}/auth/refresh` — Ed25519 JWKS and refresh rotation.
- `GET /internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url` — HMAC-signed, expiring report asset URLs.

### 3.6 Provider identity, plane policy and auth introspection (schema 51–53, 2026-12-17)

- `GET /internal/admin/provider-policy` returns the deployment/plane policy context: deployment environment, execution plane, testing-server/attestation state and `allowedProviderClasses` derived from `pg-provider-policy` (no secrets). `POST /internal/auth/introspect` is an mTLS-only Live endpoint (CN allow-list) that verifies a presented session/token and returns the authoritative user/merchant/plane/MFA/maker-checker/authority context for Sandbox mirroring; `/internal/auth/jwks.json` is also mTLS-gated.
- Gateway/provider fields: `POST /internal/admin/gateways` accepts explicit `providerFamily` (defaults to `code`), `providerSource`, `providerEnvironment`, `provenance`, `contractVersion`, `contractHash`; omitted class defaults to the plane's legal pair (Sandbox emulated/emulator; Live official/production). Forbidden/illegal pairs return `400 PROVIDER_POLICY_VIOLATION` before insert and again at the DB trigger; classification is immutable (a change requires a new integration). `GET /internal/admin/gateways`, credentials, routes/route-health and attempts expose provider fields and accept equality filters. `PUT` env/auth and credential create reject a plane mismatch (`PROVIDER_ENVIRONMENT_MISMATCH`, `CREDENTIAL_ENV_MISMATCH`).
- Checkout `GET /internal/checkout/pay/:linkKey` adds `executionPlane`, `provider` (selected route's source/environment or null), `testMode` and `sandboxInspectorEnabled`, with per-rail `providerSource`/`providerEnvironment`. Inbound processing validates the channel's `execution_plane`, correlates the reference within the channel gateway/version/route/provider snapshot, checks the attempt's pinned credential set belongs to the channel gateway/environment and evaluates IPv4/IPv6 allowlists.
- Sandbox mirror requests (`admin`/`merchant`) resolve through normal route tables/schemas/mappers/authorities and forward on the Sandbox plane; the reconciliation summary/export aliases map to the core routes. `GET /internal/sandbox/merchant/fake-rails/accounts/summary` is a server-side aggregate. Per-route `sandbox:*` authorities separate reads/writes/secrets/global reset; the Sandbox admin vault-maintenance/backup routes are refused (403) and Sandbox reset cleans its plane's storage.
- Seed commands: `seed base` seeds reference data only (no blueprints/credential sets); `seed sandbox-providers` (alias `seed fake-rails`) runs only against a SANDBOX database and provisions all 20 emulator families with independent vault-sealed credentials. Route inventory is **675** (admin 458, merchant 127, sandbox 67, checkout 20, internal 3; 355 GET, 248 POST, 30 PATCH, 28 PUT, 14 DELETE).

### Sandbox merchant portfolio

`GET /internal/sandbox/admin/merchants` searches the UUID text alongside trade, legal and display names. The `merchantId` filter matches all or part of the UUID, case-insensitively. Search, ID, status and creation dates are combined before counting and paging.

## 4. Contracts and invariants

Checkout initiation serializes the saved attempt status in both execution planes. A successful challenge dispatch returns `AWAITING_CUSTOMER` with the client action. Confirmation includes the updated `otpAttempts` count for immediate retry feedback. A duplicate confirm observing `AUTHORIZING` returns the pending snapshot without calling the finalizer.

1. **Internal routes require the channel certificate.** There is no bearer-only path from a non-edge caller.
2. **Every route has a policy and an origin.** `routes check` refuses a route without one and fails CI on drift.
3. **Admin routes check authorities in core**, not only in the edge/UI. OR semantics, `*` satisfies.
4. **Merchant routes are tenant-scoped.** `merchant_id` and `app_scope_ids` are enforced server-side; a token is bound to one application.
5. **Checkout never accepts money fields.** Amount and currency come from the link/attempt.
6. **Confirm is single-winner.** The atomic claim allows only one SUBMIT; duplicates return the persisted state.
7. **Approvals require a different checker and the domain role.** The database also enforces maker ≠ checker.
8. **List filters and sorts are server-side.** Page size is capped at 200; keyset is used where eligible.
9. **Exports are bounded and audited.** The default cap is 5,000 rows.
10. **The error envelope is stable.** `ApiError → {code,message,reference?,details?}`.

## 5. Data / API / config / deployment surface

### 5.1 Route counts

| Channel | Routes |
| :--- | ---: |
| Admin | 458 |
| Merchant | 127 |
| Sandbox | 67 |
| Checkout | 20 |
| Internal | 3 |
| **Total** | **675** |

Method distribution: 355 GET, 248 POST, 30 PATCH, 28 PUT, 14 DELETE.

### 5.2 Edge mapping

| Edge path | Core path | Edge binary |
| :--- | :--- | :--- |
| `/api/v1/admin/*` | `/internal/admin/*` | `admin-edge` |
| `/api/v1/merchant/*` | `/internal/merchant/*` | `merchant-edge` |
| `/api/v1/external/*` | `/internal/merchant/external/*` | `merchant-edge` |
| `/api/v1/merchant/sandbox/*` | `/internal/sandbox/merchant/*` | `merchant-edge` |
| `/api/v1/admin/sandbox/*` | `/internal/sandbox/admin/*` | `admin-edge` |
| `/api/v1/pay/*`, `/api/v1/return/*`, `/api/v1/inbound/*` | `/internal/checkout/*` | `checkout-edge` |

### 5.3 Keyset and export keys

`ListSpec` names `search`, `contains`, `equals`, `in`, `booleans`, `dates`, `ranges`, `sortable`, `defaultSort`, `defaultPageSize` and `keysetFields`. The generated route matrix and the per-domain table registry (`admin-front/src/tables/tableRegistry.ts`) are the source of the per-endpoint subset.

## 6. Operational usage

### 6.1 Exercise an admin route

```bash
curl --cert certs/admin-back.crt --key certs/admin-back.key \
     --cacert certs/internal-ca.crt \
     -H "Authorization: Bearer $ADMIN_SESSION" \
     "https://127.0.0.1:4000/internal/admin/merchants?page=1&pageSize=20&sortKey=createdAt&sortDirection=desc"
```

A wrong channel certificate fails at the CN guard (`403 FORBIDDEN_SERVICE_IDENTITY`); a missing/invalid session at `401 AUTH_REQUIRED`; a missing authority at `403 AUTHORITY_REQUIRED` with `details.required`.

### 6.2 Exercise checkout

1. `GET /internal/checkout/pay/:linkKey` for visible rails.
2. `POST …/initiate` with `railCode`, `formData`, `idempotencyKey`.
3. Subscribe to `GET …/logs/:attemptId/status` or wait for the webhook.
4. `POST …/confirm` with the OTP (payer `evidence` is ignored).
5. `POST …/cancel` only before the point of no return; `capture`/`settlement-fetch` when the rail declares those phases.

### 6.3 Add a route or subject

1. Define the `Policy` in the owning module (channel, authn, authorities, merchant scope, body rule) and export the registry.
2. Add an integration test for the authority/scope and the error envelope.
3. For a new approval subject, add the dispatcher branch (or `NO_EXECUTABLE_SUBJECT` is returned), the domain checker roles, the execution transaction and a maker ≠ checker test.
4. Regenerate `api-route-matrix.md`; never hand-edit it.

## 7. Status and deviations

### Implemented

- 675 mounted routes with policy export/check and route-contract tests (schema 54, 83 migrations).
- Admin, merchant, sandbox and checkout namespaces with the documented auth model; provider-policy and introspection endpoints; plane-neutral fail-closed session revocation, refresh-family/idle timeout and API-token rejection on session routes.
- Session + API token v1/v2, merchant/application scoping, MFA re-check, channel-pinned audiences.
- Keyset-capable list contract with adoption on the F3 route set.
- Bounded/audited JSON exports and summaries with consolidated SQL summaries.
- 27 executable approval subjects with domain checkers and atomic execution.
- Evolution config/worker/flag/policy/sandbox-sync/event/OpenAPI routes; semantic sandbox sync rejects immutable `gateways` rather than materialising them.
- Full checkout lifecycle including capture/settlement-fetch and the provider-aware server-gated Sandbox inspector.
- 20-family Sandbox provider seed with independent vault-sealed credentials; per-plane object-storage route scoping and Sandbox vault-maintenance refusal.

### Partial

- **Pagination adoption.** Keyset exists but the long tail of admin lists still uses offset + COUNT.
- **Rate limiting.** `rateClass` is declared; enforcement lives in the edges using shared Redis windows when configured with bounded local fallback.
- **Report PDF.** Only the client Paged.js print path is supported; server PDF is a `501`.
- **Direct-vs-approval creation.** Commission/velocity create supports both paths; only the approval path is four-eyes.
- **Provider/edge residuals.** Official-provider sandbox/emulated Live external certification is `BLOCKED_EXTERNAL`; no live multi-host deploy or automated live-stack browser journey is recorded. Inbound async v2 is gated by the evaluated `async_inbound_v2` feature flag (the header cannot override it); Fake Rails `CREDENTIAL.*` profile refs and timestamp-selector headers are normalized during inbound verification; `crypto_profiles.tolerance_seconds` is persisted in schema 53; Sandbox clearing imports share the reconciliation worker path and Sandbox refunds use the provider flow transactionally.

### Missing / deferred

- A `/api/public` namespace.
- A server-side XLSX stream from the list/export routes (the portals export client-side).
- Full keyset coverage for every admin list.
- Per-session CSRF binding and shared edge rate-limit buckets.

### Known risks

- An export audit row is written by the route after the read; a failed audit write does not always prevent the response.
- A direct commission/velocity create bypasses the approval queue by design; the UI should steer operators to `proposeApproval`.

## 8. Verification and tests

- `bins/core-rs/tests/route_contract.rs` — every mounted route matches its `routes-policy.json` entry (method, path, channel and authentication) and policy validation passes.
- `bins/core-rs/tests/shell.rs` — health, channel identity, auth and error envelope.
- `bins/core-rs/tests/evolution_e2e.rs` — Evolution config/flags/worker/policy/events routes against PostgreSQL.
- `crates/pg-db/tests/golden_cursor.rs` — cursor encoding/decoding and keyset predicates.
- `crates/pg-gov-exec/tests/cashout_netting_live.rs` — cash-out approval/execution against live PostgreSQL.
- `routes check` (663) and `cargo nextest run --workspace` are the gates.

Verified 2026-12-02: schema 48; 5,301 tests passed / 3 skipped / 0 failed. 2026-12-17 campaign closure: `routes check` 672, schema/check-sql-objects 544, migration lint 82/0 failing; targeted core/edge/provider/flow tests pass, and the integrated fresh-PG18 + Redis `cargo test --workspace --no-fail-fast -- --test-threads=1` is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored; see `project-design/TRACKER.md`).

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §16.1–16.3.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §15.4 four-eyes matrix.
- `design/10-fixes/_0001_operator_cases.md` for the operator-case family.

### Code paths

- `backend-rs/bins/core-rs/src/routes/**`, `routes-policy.json`
- `backend-rs/bins/core-rs/src/{app,auth}.rs`
- `backend-rs/crates/pg-http/src/**`, `pg-domain-auth/src/**`, `pg-domain-gov/src/**`, `pg-gov-exec/src/**`
- `backend-rs/crates/pg-db/src/list_query.rs`

### Generated appendices

- `project-design/appendices/api-route-matrix.md` (authoritative inventory)
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-12-14 — v3opt 09: the access-token summary counts `access_token_ips` in a scalar subquery of the same statement as the five token counters (previously a second query). The counters and the independent CIDR count cannot multiply each other.
- 2026-12-14 — v3opt 08: the merchant detail financial block now fetches `openDisputes` and `pendingCashouts` with one statement of two scalar subqueries (previously two separate count queries). The predicates are unchanged, the counts cannot multiply each other, and neither query nor field is emitted without financial access.
- 2026-12-14 — v3opt 07: the route health detail (`GET /internal/admin/routes/:id/health`) now reads the rail code/name, gateway code/name and override-setter e-mail in the route SELECT with `LEFT JOIN`s instead of 2-3 dependent lookups. A missing required label fails closed through `col_text`; a null rail name (defensive, the column is NOT NULL) and an absent setter map to JSON null; samples/probes/events queries are unchanged.
- 2026-12-14 — v3opt 06: `GET /internal/admin/routes/summary/export` now reuses `admin_gateways::route_health::route_summary` instead of a second implementation in `admin_extras` that fetched every route and recomputed effective health in Rust. The shared summary already groups status, effective health (unexpired override wins) and rail/gateway pairs in SQL; the export keeps its checklist, authorization and `ROUTE_SUMMARY_EXPORTED` audit, and `with_exported_at`.
- 2026-12-13 — v3opt 02: the `api_token_double_check_happy_path_and_failures` shell test now polls `access_tokens.last_used_at` for up to one second instead of racing the authenticator's spawned touch; the assertion and the negative cases are unchanged.
- 2026-11-03: Initial canonical core API part written against the TypeScript tree.
- 2026-12-10: Audited and exported the 10 `/internal/admin/roles/**` and `/internal/admin/authorities/:key/holders` routes (`routes-policy.json` 663 routes), added `roleId` list filtering on `GET /internal/admin/users`, added `hasAuthority` filtering and full archive/delete diff metadata on access roles, and added `ACCESS_ROLE` / RBAC user context to approvals.
- 2026-12-17 (audit remediation): 672 routes (added `/internal/admin/provider-policy`, `/internal/auth/introspect` and per-plane/sandbox/provider-identity additions), schema 52, provider policy/gateway classification API validation and filters, inbound correlation/credential-binding validation, 20-family Sandbox seed, semantic sandbox sync, fail-closed session/API-token boundaries and Sandbox vault-maintenance 403.
- 2026-12-23 (UAT redesign / R8): AML `ref_type::text` and case-ref search fix, checkout `?format=json` return and initial-OTP behaviour, WP-17 attempt projection/group-success/link filter, and `route_contract.rs` replacement for the removed migration-comparison route-inventory test.
- 2026-12-28 (admin detail remediation): 675 routes (admin 458; +2: `GET /internal/admin/applications/:id/summary`, `GET /internal/admin/payment-links/:id`), application `businessUseDescription`, enriched payment-link rows, paginated GL shard snapshot with account-wide `shardSummary` and wallet/merchant refs, journal line `glAccount.walletId`, adjustments `walletId` filter.

## 2026-12-27 Payment link options

GET `/internal/merchant/options/link-rails` requires an in-scope applicationId and returns unblocked rail codes and bilingual names filtered by merchant, wallet currency and application whitelist. Link creation rejects codes outside an explicit application list. Omitting expiresAt leaves expiry null.

### Admin link lookup · 2026-12-28

The merchant-read payment link list accepts an exact UUID `linkId`. Without that filter, a complete payment reference in `search` selects its link and adds `matchedAttempt` with the ID and reference of that exact payment on the matching row. Otherwise key substring search applies. Merchant, application, wallet, date and state constraints still scope the result and count. Attempt history uses the existing transactions list with `linkId`.

### Admin detail-page APIs · 2026-12-28

- `GET /internal/admin/applications/:id/summary` (authority `merchant:read`) returns the last-30-day payment volume, successful/counted payments and success rate, total attempts, active/total links, API tokens and POS terminals, pending approvals and wallet identity for the application. `GET /internal/admin/applications` and `:id` include `businessUseDescription` (also validated on PATCH).
- `GET /internal/admin/payment-links/:id` returns `{ paymentLink }` with identity, title/description, state, environment, redirect URL, allowed rails, split ratio, expiry/updated timestamps and merchant/application/wallet ownership. List rows carry the same enriched fields plus `matchedAttempt`.
- `GET /internal/admin/finance/gl-accounts/:id` accepts `page`/`pageSize` (shards are paginated independently of the ten-line preview/rollup queries) and returns `shardsTotal`, `shardsPage`, `shardsPageSize`, account-wide `shardSummary` (stored/natural totals, drift, pending lines, parity/gap/integrity counts) and `wallet`/`merchant` references. Existing accepted `limit`/page semantics remain compatible.
- `GET /internal/admin/finance/journal-entries/:id` line `glAccount` objects include `walletId` for wallet drill-through.
- `GET /internal/admin/adjustments` accepts the UUID filter `walletId` (invalid UUIDs return `400 INVALID_FILTER`); cash-out and dispute lists already accept server filters used by the detail related tables.
- All amounts remain decimal strings (`NUMERIC(18,4)`); no migration was required by this remediation.

## 2026-12-29 — Financial integrity routes (schema 55, 679 core routes)

- Added four admin routes under `/internal/admin/finance/integrity/*` (`admin_ledger/integrity.rs`):
  - `GET /internal/admin/finance/integrity/summary` (`finance:read`) — persisted audit run summary, currency-separated exposure counts/totals, cutoff, freshness and completeness.
  - `GET /internal/admin/finance/integrity/findings` (`finance:read`) — paginated/filterable findings list (`status`, `severity`, `code`, `currency`, `merchantId`, `walletId`, `executionPlane`).
  - `POST /internal/admin/finance/integrity/audit` (`finance:write`) — triggers a read-only audit run (optionally persisted) and never modifies posted journals or balances.
  - `POST /internal/admin/finance/integrity/findings/:id/propose-correction` (`finance:write`) — creates a maker-checker `WALLET_RECLASSIFICATION` adjustment proposal (`source_gl_account_id != target_gl_account_id`, linked `finding_id`, `original_journal_entry_id`) without executing or auto-approving.
- `GET /internal/admin/finance/profitability` now reports audit coverage/freshness metadata (`auditRunId`, `auditCutoffAt`, `auditComplete`, `auditFresh`, `openEarningsFindings`) from persisted integrity audits rather than relying on request-time full-history scans.
- `GET /internal/admin/wallets/:id`, `GET /internal/admin/transactions/:id` (attempt Financials) and `GET /internal/admin/finance/journal-entries/:id` expose wallet posting verification and integrity payloads; `GET /internal/merchant/payments/:id` exposes merchant-safe `postingStatus` (`RECONCILIATION_PENDING` when a mismatch exists).
- Sandbox refund reserve/finalize SQL fixed in `routes/sandbox/writes.rs` (`JOIN rail_routes rr ON rr.id = pa.route_id JOIN gateways g ON g.id = rr.gateway_id`, fixing the non-existent `pa.gateway_id` column reference) and wallet top-up uses `post_wallet_adjustment_mode(..., WalletMode::Credit, ...)`.

## Core Engine

> Status: `implemented` · Last verified: 2026-12-30

Core sends the attempt’s pinned gateway fee as four-decimal `x-pg-gateway-fee` metadata on emulated Fake Rails API calls only. The transport reserves the header against flow overrides and excludes it from token requests and official providers.

## 1. Purpose and scope

This part describes the universal rail engine of `core-rs`: the declarative gateway model, the attempt state machine, the phase/step executor, outbound authentication and SSRF policy, the closed transform and compute vocabularies, visible-rail selection, the spec importer, go-live gates and the mock gateway.

It covers the engine and its supporting primitives. Ledger posting is owned by `03-ledger.md`, workers by `05-workers.md`, storage by `06-storage-engine.md`. Where the engine calls those subsystems, this part describes the boundary.

## 2. Design intent (extracted and synthesized from ./design)

An operator describes a gateway declaratively:

1. authentication (`GatewayAuth`, credential sets);
2. customer fields (`RailField`);
3. HTTP steps for pre-initiate, initiate, submit, verify, cancel, refund, void, capture and settlement fetch (`Flow`, `FlowStep`, parameters/outputs);
4. how the result arrives (`ConfirmationChannel`);
5. status/error mapping (`StatusRule`, `ErrorMap`);
6. how money settles (`CredentialSet` ownership and the ledger).

The design's invariants:

- browser callbacks and return URLs are never trusted;
- timeout/reset/5xx/extraction failure on a `MOVES_MONEY` step becomes `UNKNOWN`, never a blind retry;
- trusted success requires status, reference, amount within tolerance, currency and environment;
- a slot is held through `UNKNOWN` and released only on terminal non-success;
- gateway configuration is immutable per version and pinned on the attempt;
- the transform library is closed and pure; no scripting;
- secrets are host-pinned and redacted;
- the engine never posts money; the ledger poster is the only posting path.

## 3. As-built architecture

### 3.1 Crate split and composition

The engine is split so the pure rules are testable without a database:

| Crate | Role |
| :--- | :--- |
| `pg-domain-flow` | Pure state machine (`PaymentStatus`, `ALLOWED_TRANSITIONS`, `finalize_guard`), `FlowPhase`, `ClientAction`, slot rules, visible-route selection, guards |
| `pg-flow-engine` | `RailEngine`, `StepExecutor`, transforms, compute registry, finalize seam, flow/materialization helpers, ports and adapters |
| `pg-egress` | `ApiConsumer` auth, body preparation, target validation/DNS pinning, token cache, outbound executor, webhook signing |
| `pg-spec-importer` | Integration spec decoder, semantic validator, simulator, transcript, materializer |
| `pg-crypto` | `Vault` v1, `VaultV2`, canonicalisation/signing, PAN redaction and PII blind indexes |
| `pg-domain-ledger` | Ledger scenario/template builders used by the engine's finalize seam |

`routes/checkout/service.rs` builds the long-lived ports once: `PgFlowStore`, `PgSlotStore`, `PgFlowProvider`, `PgEgressAdapter`, `PgLedgerAdapter`, `PgFinalizeUnit`, `PgVaultAdapter`, `PgTransitionSink`, `PgCaseSink`, `PgReportingEvaluator` and `PgRefundInquiryScheduler`. `CheckoutPorts::engine(attempt)` binds the egress/auth ports to the attempt's pinned gateway version and credential set and returns a per-attempt `RailEngine`. The worker runtime builds the same engine for inquiry, callback and refund follow-up.

### 3.2 Attempt state machine

The 14 statuses are:

```text
CREATED, INITIATING, AWAITING_CUSTOMER, AUTHORIZING, VERIFYING,
UNKNOWN, SUCCEEDED, FAILED, EXPIRED, CANCELLED, BLOCKED,
PARTIALLY_REFUNDED, REFUNDED, DISPUTED
```

`ALLOWED_TRANSITIONS` is explicit. Noteworthy edges:

- `CREATED → INITIATING | AWAITING_CUSTOMER | VERIFYING | BLOCKED | CANCELLED | EXPIRED | FAILED`
- `INITIATING → AWAITING_CUSTOMER | VERIFYING | FAILED | BLOCKED | CANCELLED | EXPIRED | UNKNOWN`
- `AWAITING_CUSTOMER → AUTHORIZING | AWAITING_CUSTOMER (retryable OTP) | VERIFYING | FAILED | CANCELLED | EXPIRED | BLOCKED | UNKNOWN`
- `AUTHORIZING/VERIFYING → VERIFYING | SUCCEEDED | FAILED | UNKNOWN | AWAITING_CUSTOMER`
- `UNKNOWN → VERIFYING | SUCCEEDED | FAILED | UNKNOWN`
- `SUCCEEDED → PARTIALLY_REFUNDED | REFUNDED | DISPUTED`
- `FAILED/EXPIRED → UNKNOWN | SUCCEEDED` (late success)

Every write is compare-and-set against the status the engine observed; a lost race is `409 ATTEMPT_STATE_CONFLICT`, and the public entry points return the persisted state. `finalize_guard` classifies `SUCCEEDED`, `PARTIALLY_REFUNDED`, `REFUNDED` and `DISPUTED` as idempotent, `CANCELLED`/`BLOCKED` as refused, and `FAILED`/`EXPIRED` as recoverable. A terminal transition publishes `attempt.transitioned` through `PgTransitionSink` and enqueues the outbox event; terminal attempts get `terminal_at` and lose `next_check_at`.

### 3.3 Engine methods

`RailEngine` (crate `pg-flow-engine`) exposes:

| Method | Behaviour |
| :--- | :--- |
| `initiate` / `initiate_with_candidates` | Normalises/validates the form, runs `PRE_INITIATE`, reserves the slot (unless the caller did), transitions to `INITIATING`, runs `INITIATE`, persists outputs, returns `AWAITING_CUSTOMER` or a terminal status |
| `advance_step` / `advance_step_with_input` | Runs one step of a phase and persists the cursor/sealed context/public outputs after every step, so a crash resumes at the next step |
| `confirm` | Atomic claim (`claim_authorizing`) allows one SUBMIT; payer input is only `otp`; runs `SUBMIT`; `UNKNOWN`, retryable OTP, `FAILED`, `VERIFYING` and trusted success are handled explicitly |
| `inquire` | Runs `VERIFY`; `FAILED`/`EXPIRED` are late-success candidates and are not forced back to `VERIFYING`; a conflicting trusted signal freezes as `UNKNOWN` (`CONFLICTING_TRUSTED_SIGNALS`) and opens a P1 case |
| `verify_callback` | Verifies the channel, dedupes, checks the callback environment, optionally inquires, verifies trusted facts or finalises |
| `refund` | Chooses `VOID` when there is no settled amount, otherwise `REFUND`; `UNKNOWN`/`FAILED` schedule reconciliation; posts no journal (the governance finalizer books it) |
| `cancel` | Atomic local cancel and slot release (`cancelAttemptAtomically`) |
| `cancel_at_gateway` | Runs the `CANCEL` flow phase (when defined), then the atomic local cancel |
| `capture` | Runs the `CAPTURE` phase for authorize-then-capture rails; a success finalises |
| `fetch_settlement` | Runs the read-only `SETTLEMENT_FETCH` phase and returns its public outputs |
| `resend_otp` | Re-runs `INITIATE` with `{resend:true}` without a new attempt or slot reservation |
| `after_finalize` | Publishes the transition, seals `trustedSuccessObserved`, opens the P2 late-success case and evaluates reporting rules |

`FlowPhase` has ten values: `PRE_INITIATE`, `INITIATE`, `SUBMIT`, `VERIFY`, `CANCEL`, `REFUND`, `VOID`, `CAPTURE`, `SETTLEMENT_FETCH`, `CREDENTIAL_CHECK`. The first nine are runtime phases; `CREDENTIAL_CHECK` is the separate probe path.

### 3.4 Finalize seam

`pg_flow_engine::finalize` owns the one-transaction success sequence:

1. `claim_finalize` (`FINALIZING` substatus) — exactly one writer;
2. `commit_slot` — advance counters or route an excess settlement to `SUSPENSE` with a refund draft and P1 case;
3. `post_confirmation` — the ledger confirmation, or the AML-held escrow;
4. the `SUCCEEDED` / `SUSPENSE_SETTLEMENT` status write.

Everything after the transaction (transition publish, context seal, late-success case, reporting evaluation) is `RailEngine::after_finalize`. The helper never begins, commits or rolls back a transaction; a caller-owned transaction means an error rolls back the whole unit. A terminal `SUCCEEDED` (or `SUSPENSE_SETTLEMENT`) write clears any stale `canonical_error` recorded while the attempt was unresolved (`AttemptPatch.clear_canonical_error`).

Commission is taken from the pinned `platformCommissionAmount`; there is no default rate (`COMMISSION_NOT_RESOLVED`). A merchant-direct confirmation with zero commission posts no journal and still settles.

### 3.5 Trusted success

`verify_trusted_success_facts` requires all five:

| Fact | Check |
| :--- | :--- |
| `status` | one of `SUCCESS`, `SUCCEEDED`, `PAID`, `CAPTURED`, `CONFIRMED`, `APPROVED` |
| `reference` | equal to `gatewayReference` or `reference` |
| `amount` | equal to `totalChargedAmount`, or within the pinned route tolerance |
| `currency` | equal to the attempt currency |
| `environment` | equal to the attempt environment |

Facts come only from the SUBMIT step response, a verified webhook or an inquiry. Payer `evidence` is never merged. A missing environment makes the result untrusted. A verified late success on `FAILED`/`EXPIRED` is accepted and opens a P2 `LATE_SUCCESS` case; an `AML_VOID` attempt is refused (`ATTEMPT_TERMINAL`) because its money was already returned.

### 3.6 Step executor

Six step types:

| Type | Behaviour |
| :--- | :--- |
| `HTTP` | Builds and sends the request, maps status rules, extracts outputs, retries only safe non-money steps |
| `COMPUTE` | Resolves a built-in compute operation, applies transforms |
| `RENDER` | Builds a declarative `ClientAction` payload |
| `WAIT` | Waits with a bounded timeout (max 24 h) |
| `ASSERT` | Evaluates assertions and fails on mismatch |
| `BRANCH` | Returns a `then`/`else` branch inside the stack |

Parameter places: `HEADERS`, `QUERY`, `PATH`, `BODY`, `FORM`, `MULTIPART`, `XML`.
Parameter sources: `GATEWAY_META`, `ROUTE_META`, `CREDENTIAL`, `ATTEMPT`, `CUSTOMER_FIELD`, `STATE`, `PREVIOUS_RESPONSE`, `URLS`, `CLIENT_CONTEXT`, `CONSTANT`, `NOW`, `RANDOM`, `COMPUTED`, `CRYPTO_SIGNATURE`.
Output stores: `STATE`, `PUBLIC`, `SETTLED_AMOUNT`, `PROVIDER_FEE`, `PROVIDER_REF`, `NETWORK_REF`.

HTTP behaviour:

- content type is selected by MIME (`json`, `x-www-form-urlencoded`, `multipart`, `xml`); the persisted enum is mapped to MIME before the body builder runs;
- a `FormData`/multipart body is passed through untouched and the boundary header is left to the client;
- URL templates support `{name}`/`{{name}}`, path parameters are encoded and may not contain `/`, `\`, CR, LF or NUL;
- headers reject CR/LF/NUL;
- query arrays support indices, brackets and repeats;
- XML placeholders are escaped;
- idempotency can inject a rendered key as a header or body field;
- `CRYPTO_SIGNATURE` resolves a crypto profile and signs the canonical payload;
- a `MOVES_MONEY` step never retries; safe steps retry on retryable status/errors up to `max_attempts`;
- an unmatched 2xx is `SUCCEEDED`; an unmatched non-2xx on a money step is `UNKNOWN`, otherwise `FAILED`;
- a missing required output on a money step is `UNKNOWN`;
- response cap 2 MiB, JSON depth 64, XML DTD/entity blocked, redirects not followed;
- PAN field names are wiped from customer fields and state after the step.

The production compute registry has three operations: `MOAMALAT_LIGHTBOX_PAYLOAD`, `NEOMPAY_QR_PAYLOAD`, `LOCAL_SETTLEMENT_RECONCILE`. A missing operation is `UNKNOWN_COMPUTE_OPERATION`. A `RENDER` returns one of five client actions: `SHOW_OTP_FORM`, `HTTP_REDIRECT`, `RENDER_EMBEDDED`, `SHOW_QR_OR_CODE`, `SHOW_PUSH_OR_TRANSFER`.

### 3.6a Audit remediation: egress policy, status contracts, inbound binding (2026-12-17)

- **Egress policy.** `pg-flow-engine/src/policy.rs` resolves every outbound step's destination through `pg_provider_policy::evaluate_outbound_target` using the attempt's pinned provider snapshot and execution plane. The previous Fake Rails URL-substring/host heuristics and injected `x-pg-environment`/credential headers were removed. A missing/unknown attempt provider identity (`None`) fails closed on the Sandbox/Live policy path rather than falling back to legacy behavior; emulated providers are pinned to the scoped Fake Rails allowlist, official sandbox providers to normal HTTPS/public egress, and every outbound credential/path is host-pinned.
- **Inbound correlation.** `checkout/inbound_writes.rs` resolves callbacks only inside the channel's gateway/pinned version/route/provider-classification binding, verifies the attempt's provider snapshot matches the gateway (when both exist), checks the attempt's pinned credential set belongs to the channel gateway/environment, resolves references against `reference`/`provider_reference`/`network_reference`/`gateway_reference` newest-first, and rejects unknown or ambiguous correlation. Routes carry a credential policy. Only the credential set pinned on the matched attempt supplies verification keys. After channel and attempt lookup, verification issues one credential query. Inquiry-only methods read gateway and environment only, while signed methods validate both in the same read that loads keys. Unsigned inquiry-only callbacks cannot establish success from the payload. A callback arriving after OTP success returns the persisted success without another posting. Channel allowlists evaluate both IPv4 and IPv6 client addresses.
- **Gateway response contracts.** Canonical provider status mapping now reads provider-specific fields (Moamalat `ActionCode 09` is `VERIFYING`, not terminal failure); an unmatched 2xx on a `MOVES_MONEY` step with no mapping becomes `UNKNOWN`; a required output/path whose resolved value is null is rejected (not treated as present); refund requests include the pinned amount, adjustment/state-derived idempotency key and `adjustmentId`; `pg-guard` resolver contract tests pin the visible-route/provider policy decisions.
- **Spec importer and simulator.** The admin AI importer and `pg-spec-importer` require explicit provider source/environment classification (or apply the legal plane context before materialisation), enforce plane filtering and classification immutability, map policy rejections to stable 400 error envelopes, and update golden fixture transcripts/vectors. The offline flow simulator reports `AWAITING_CUSTOMER` for INITIATE and uses the mock gateway (documented as offline).

### 3.6b UAT redesign fixes (2026-12-23)

- **Poll-race UNKNOWN.** `VERIFYING → UNKNOWN` is allowed on an ambiguous submit (`pg-domain-flow/src/transition.rs`, `verifying_can_become_unknown_on_ambiguous_submit`). When the SUBMIT step times out or returns a 2xx missing a required output while a concurrent poll has already moved the attempt to `VERIFYING`, `confirm` now records `UNKNOWN` (canonical error `MISSING_REQUIRED_OUTPUT: status, provider_reference` for the 504 shape) instead of returning a conflict (`pg-flow-engine/src/engine.rs`, `submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`).
- **Held-attempt poll guard.** `PollWorker` excludes attempts whose substatus is `AML_HOLD`/`AML_VOID` (`POLL_CLAIM_SQL`; `held_attempts_are_not_claimed_by_poll_worker`) so an AML-held attempt keeps its `CREATED`/`AML_HOLD` fixture state until the case is resolved.
- **Initial OTP form.** Visible-rail OTP fields are excluded from the initial pay form and are not required on initiate; the OTP step accepts only the OTP input and displays the payment reference.
- **Fake Rails readiness probe.** `fake-rails-rs` answers `GET /rails/<gateway>` with a 200 health payload for the core base-URL probe; the deployment Nginx Fake Rails vhost proxies `location = /ready` to the Fake Rails backend `/ready` (and `/health`) so the readiness URL returns JSON rather than the SPA HTML (`pg-deploy-plan/src/nginx.rs`, `fake_rails_vhost_proxies_ready_and_health`).

### 3.7 Outbound auth, egress and SSRF

`ApiConsumerAuth` has ten methods: `NONE`, `API_KEY` (header/query/body), `PERMANENT_TOKEN`, `TOKEN_ENDPOINT`, `REFRESH_TOKEN`, `USERNAME_PASSWORD`, `BASIC`, `REQUEST_SIGNATURE` (HMAC-SHA256/512), `OAUTH2_CLIENT_CREDENTIALS`, `MUTUAL_TLS`.

The PostgreSQL egress adapter resolves the pinned `gateway_auth`/`gateway_environments` row. `gateway_auth.env` is `TEXT`, so it compares as `a.env = $2::text`; `gateway_environments.env` is the `GatewayEnvironmentType` enum, so it must be cast with `e.env = $2::text::"GatewayEnvironmentType"`. Casting the auth side to the enum made every live inquiry fail with `operator does not exist: text = "GatewayEnvironmentType"` (found on the 102.203.203.96 test deployment and fixed 2026-12-03).

A Fake Rails target is resolved through `pg-provider-policy` and the attempt's provider snapshot (not URL/host guesses). Only an integration classified `EMULATED_FAKE_RAILS`/`EMULATOR` uses the scoped Fake Rails relaxation (`ALLOW_FAKE_RAILS_HOSTS`, exact host in both `FAKE_RAILS_ALLOWED_HOSTS` and the version's `allowed_hosts`), which is the only case allowed plain HTTP (`FAKE_RAILS_ALLOW_INSECURE_HTTP`) and a private address. `OFFICIAL_PROVIDER`/`SANDBOX` integrations use normal HTTPS/public egress and target Fake Rails is rejected (`PROVIDER_POLICY_VIOLATION`); official production providers are forbidden on Sandbox. The executor compares `gateway_auth.env` as `TEXT` (`a.env = $2::text`) and the environment enum with an explicit enum cast (`e.env = $2::text::"GatewayEnvironmentType"`); a wrong cast previously made every live inquiry fail with `operator does not exist: text = "GatewayEnvironmentType"` (fixed 2026-12-03).

`pg-egress` enforces one validated destination per call:

1. URL syntax, length, no control characters, no backslash, no encoded separators, no `.`/`..` segments;
2. HTTPS only (explicit development opt-in may allow HTTP);
3. no credentials, no fragment, port 443 or an explicit allow-list;
4. a configured host allow-list must contain the host; an empty allow-list fails closed unless `ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST=true`;
5. no local names or private/loopback/link-local literals;
6. the host resolves **once**, every address must be public, and the first address is pinned for the connection;
7. no proxy, no redirects, connect/read/total timeouts, a 2 MiB response cap and bounded JSON/XML.

Token auth is single-flight with a cache; a rotated refresh token is persisted through the caller's callback before the refresh resolves; a 401/403 on a safe pre-money step triggers one refresh and one retry, never on a money step. Mutual TLS uses credential-provided cert/key/CA. Secrets never appear in `Debug` or errors.

### 3.8 Crypto and transform library

`pg-crypto` provides AES-256-GCM Vault v1 (`keyId:iv:tag:ciphertext`, key id as AAD, HKDF per key or `KMS_KEYS_JSON`), Vault v2 (row/column-bound AAD, versioned keys, envelope-encrypted DEKs, dual-read and rewrap), the canonicalisation/signing algorithms (`HMAC_SHA256/512`, `RSA_SHA256`, `SHA256`) and the redaction/blind-index helpers used by the engine and logging.

The transform library is closed at **39 operations** (from `scale` and `MUL_INT` through `rsa_sha256_sign`). Validation enforces arity, integer positions, rounding modes, decimal divisors, timezones, phone styles, key encodings and non-empty secret references. `validate_for_store` forbids `to_number` on `SETTLED_AMOUNT`/`PROVIDER_FEE` so money never passes through a float. The spec importer's `SPEC_TRANSFORM_OPERATIONS` is the same list and a golden test asserts equality.

### 3.9 Visible rails and routing

The pure `pg-domain-flow::visible_rails` owns the status/health/canary slice:

- a route must be `ACTIVE`;
- `OPEN_BREAKER` is excluded; `DEGRADED` is admitted only to its canary cohort (`FNV-1a` over the UTF-16 canary key, default 5%);
- degraded routes are ordered first (so canary traffic keeps probing), then healthy routes by weight (descending, then route id);
- `min_healthy` (Rust-only) may admit degraded routes when fewer than N healthy routes survive and reports `degraded_shortfall`;
- exclusion reasons are `ROUTE_NOT_ACTIVE`, `ROUTE_NOT_HEALTHY`, `ROUTE_DEGRADED_CANARY_EXCLUDED`.

The full checkout resolver (`routes/checkout/visible_rails.rs`) implements the complete formula:

```text
visible =
  application rail whitelist ∩ link rail whitelist
  ∩ rail not blocked
  ∩ rail currency = link currency
  ∩ a live commission profile (merchant+application+rail → merchant+rail → platform+rail → platform+default)
  ∩ at least one route with a verified credential set (PLATFORM / MERCHANT_REQUIRED / MERCHANT_OR_PLATFORM)
  ∩ route ACTIVE and effective health (override expiry applied)
  ∩ amount within min/max
  ∩ daily cap not exceeded (business day in the gateway timezone, default Africa/Tripoli)
  ∩ outside maintenance windows
  ∩ merchant/application/risk-tier/channel scope
```

Routes are ranked by `EFFECTIVE_COST` (default; effective cost then priority), `STRICT_PRIORITY` (priority desc) or `WEIGHTED` (weight desc), with a deterministic tie-break. Exclusion reasons are returned to checkout.

### 3.10 Spec importer and materialisation

`pg-spec-importer` implements four verification layers:

1. **Schema/version:** `IntegrationSpec` decoder for spec `1.0` and `1.1` (spec 1.1 adds `trusted_success_statuses`, `client_action_mapping`, `ack_mode`), with diagnostics that keep the path/code/message an external AI can fix.
2. **Semantic/security guard:** closed vocabularies, URL templates, credential references, unsafe combinations, mobile/inquiry requirements, channel verification strength and PAN handling; explicit provider classification is required and filtered by execution plane (incompatible rows fail with stable 400 policy codes rather than 500s).
3. **Offline simulation:** the real step executor runs the spec's `test_vectors` against synthetic secrets and an in-memory transport; no gateway is contacted. INITIATE maps to `AWAITING_CUSTOMER`; run-suite remains offline.
4. **Collision check:** gateway/rail code and version count.

`build_repair_prompt` turns the diagnostics into an AI repair prompt; `build_transcript_kit` emits the Markdown/schema kit with the closed vocabularies. `materialize_spec` re-runs verification in core (double-check rule) and in one transaction creates/reuses the gateway, a `DRAFT` `GatewayVersion` with a SHA-256 snapshot, environments, auth, settings, crypto profiles, rails/fields, flows/steps/parameters/outputs, status rules, error maps, confirmation channels, a route and an optional credential set. It encrypts supplied secrets and never marks the version live.

### 3.11 Go-live gates and credential checks

`pg-gov-exec::gateway` evaluates the **twelve gates** against persisted evidence: `MAKER_CHECKER_APPROVAL`, `SANDBOX_SCENARIO_SUITE`, `AMOUNT_PIPELINE_CONTRACT`, `REFERENCE_FORMAT_CONTRACT`, `CRYPTO_SIGNATURE_CONTRACT`, `CHANNEL_VERIFICATION_STRENGTH`, `ROLLBACK_VERSION`, `ROUTE_LIMITS_AND_PREVIEWS`, `EVIDENCE_LEVEL`, `PCI_SCOPE_REVIEW`, `CANARY_TRAFFIC_PLAN`, `ALERTS_AND_RUNBOOKS`. Gate 2 requires all 15 mock scenarios. Activation and the previous-version `SUPERSEDED` write commit with the gate decision in the checker's transaction.

`CredentialCheckService` (admin route `POST /credential-sets/:id/verify`) resolves the pinned/live version, runs a declared `CREDENTIAL_CHECK` flow when present, otherwise probes the base URL with the auth recipe, and records `VERIFIED`/`FAILING` plus `last_verified_at`. It is also called by the gateway health worker (persist = false) and lazily on first use where configured.

### 3.12 Mock gateway and sandbox pinning

`bins/core-rs/src/mock_gateway.rs` is the in-process mock and the sandbox suite runner. It implements the six engine methods plus a loopback HTTP server with six endpoints, deterministic references (`MOCK-` + SHA-256 prefix), latency/error injection, request-signature verification and the 15 scenarios:

```text
HAPPY_PATH, WRONG_OTP_RETRY_SUCCESS, EXPIRED_OTP, INSUFFICIENT_FUNDS,
CUSTOMER_LIMIT_HIT, CANCEL, CONFIRM_5XX, CONFIRM_TIMEOUT,
MALFORMED_RESPONSE, DUPLICATE_WEBHOOK, OUT_OF_ORDER_WEBHOOK,
LATE_WEBHOOK_AFTER_EXPIRY, AMOUNT_MISMATCH, THREE_DECIMAL_ROUNDING,
CROSS_ENVIRONMENT_WEBHOOK
```

The mock is used by the admin dry-run/suite routes and tests, not by the live engine path. A production `NATIVE_ADAPTER` registration is not wired.

Sandbox plane pinning (F3, extended by provider policy 2026-12-17): the executor receives the attempt's `provider_source`/`provider_environment` snapshot alongside `sandbox_plane_pinned`.

- For `EMULATED_FAKE_RAILS` (or legacy unclassified `None`), a Sandbox-plane step must target a scoped Fake Rails host (`FAKE_RAILS_ALLOWED_HOSTS`/`fake_rails_hosts` ∩ version allow-list) or it fails with `SANDBOX_TARGET_NOT_FAKE_RAILS`.
- For `OFFICIAL_PROVIDER`, the Sandbox plane requires `provider_environment = SANDBOX` (`PROVIDER_ENVIRONMENT_MISMATCH`) and a non-Fake-Rails target; such integrations use the normal HTTPS/public-address host allowlist and egress policy (no Fake Rails private-address/plain-HTTP relaxation, no `x-pg-environment` injection). An official provider targeting Fake Rails is refused (`PROVIDER_POLICY_VIOLATION`) on every plane. Unknown provider sources are refused (`PROVIDER_SOURCE_FORBIDDEN`).
- A Sandbox flow can still never call an official production provider (`provider_environment=PRODUCTION`) and a Live flow cannot call Fake Rails without the attested testing-server policy.

### 3.13 Attempt projection and pinning

The `PgFlowStore` projects `payment_attempts` into an `Attempt`, deriving:

- `ownership_mode`: `INTERNAL` for a first-party gateway, `MERCHANT_DIRECT` for a merchant-direct settlement, otherwise `PLATFORM_CLEARING`;
- `gatewayId` from the pinned gateway version;
- mismatch tolerance from the pinned route;
- fee accrual from the pinned route;
- amounts as 4-decimal `Decimal` strings.

An attempt uses its pinned version, route, credential set and commission profile, never the latest live rows. The attempt's wallet was snapshotted in schema 45 so a later wallet change cannot change the currency of a refund/chargeback.

## 4. Contracts and invariants

The status of an INITIATE step describes that step alone. Initiation returns the transitioned attempt status, and a successful OTP resend preserves that status. With deferred finalization, the owner of a verified SUBMIT always receives a phase patch, even when empty. A duplicate receives no patch and cannot finalize another request's pending claim. A SUBMIT that returns `AWAITING_CUSTOMER` with `RETRYABLE_OTP` in either the canonical error or the seeded rule substatus follows the lockout policy and preserves the challenge until its limit. The rail tests cover these distinctions across OTP, redirect, widget, push and QR flows.

1. **Pinned configuration.** The engine reads the attempt's pinned rows.
2. **Single-winner confirm.** The atomic claim is the only way to run SUBMIT.
3. **Point of no return.** `UNKNOWN`/`VERIFYING` with the flag cannot be resubmitted.
4. **Five trusted facts.** Status, reference, amount within tolerance, currency, environment.
5. **Money steps never retry.** Enforced by the step executor and the egress executor.
6. **Slot invariant.** A single-use link never commits more than its `use_count`; excess goes to `SUSPENSE`.
7. **Atomic success.** Slot commit + ledger posting + `SUCCEEDED` share one transaction.
8. **No default commission.** A missing pinned commission is an error.
9. **Closed vocabularies.** 10 phases, 6 step types, 10 auth methods, 39 transforms, 3 compute operations, 5 client actions, 14 statuses.
10. **One validated destination per call.** DNS is resolved once and pinned; private hosts are refused unless the scoped Fake Rails policy applies.
11. **Secrets are host-pinned and redacted.** No decrypted secret is logged.

## 5. Data / API / config / deployment surface

### 5.1 Engine data model

`gateways`, `gateway_versions`, `gateway_version_evidence`, `gateway_environments`, `gateway_auth`, `gateway_settings`, `credential_sets`; `rails`, `rail_fields`, `rail_routes`; `flows`, `flow_steps`, `step_parameters`, `step_outputs`, `status_rules`, `error_maps`, `crypto_profiles`, `confirmation_channels`, `widget_definitions`, `redirect_definitions`, `poll_policies`; `payment_attempts`, `payment_attempt_details`, `attempt_step_logs`, `inbound_events`, `inbound_events_v2`; `commission_profiles`, `velocity_rules`, `operator_cases`, `journal_entries`, `journal_lines`.

### 5.2 Engine routes

- Admin: `GET /gateways/ai-transcript`, `POST /gateways/spec-verify`, `POST /gateways/spec-import`; `POST /gateway-versions/:vid/{dry-run,run-suite,submit-approval}`; `POST /credential-sets/:id/verify`; `GET /gateways/:id/wire-logs`; `PATCH /gateways/:id`.
- Merchant: `POST /credential-sets/:id/verify`.
- Checkout: `POST /pay/:linkKey/initiate`, `…/confirm`, `…/resend`, `…/cancel`, `…/capture`, `…/settlement-fetch`, `…/client-event`, `GET|POST /return/:attemptToken`, `POST /inbound/...`.
- Admin inquiry: `POST /attempts/:id/inquire`.
- Worker inquiry: `ExpirySweeper`, `Poll`, `REFUND_INQUIRY`.

### 5.3 Environment

`KMS_MASTER_KEY`, optional `KMS_KEYS_JSON`, `VAULT_V2_*`; per-step timeouts; `WORKER_*` for inquiry/poll/expiry; `FAKE_RAILS_ENABLED`, `FAKE_RAILS_ALLOWED_HOSTS`, `ALLOW_FAKE_RAILS_HOSTS`, `FAKE_RAILS_ALLOW_INSECURE_HTTP`; `ALLOW_PRIVATE_OUTBOUND_HOSTS`, `ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST`; `EXECUTION_PLANE` for sandbox pinning.

## 6. Operational usage

### 6.1 Add a declarative gateway

1. Build the spec/transcript (admin AI import or the builder).
2. `POST /gateways/spec-verify` and inspect all four layers.
3. `POST /gateways/spec-import` in `CREATE_NEW` or `NEW_VERSION`.
4. Bind secrets; `POST /credential-sets/:id/verify`.
5. Run the sandbox suite; collect the twelve go-live evidence items.
6. Submit the version for approval; a different checker activates it.
7. Route attempts pin the new version.

### 6.2 Diagnose an attempt

- `GET /internal/admin/attempts/:id` for status/substatus/context.
- `POST /internal/admin/attempts/:id/inquire` to resolve `UNKNOWN`.
- `GET /internal/admin/gateways/:id/wire-logs` for the redacted gateway exchange.
- Inspect `attempt_step_logs` for the phase/step outcome.
- Check `operator_cases` for `CONFLICT`, `LATE_SUCCESS`, `SUSPENSE_SETTLEMENT` or `UNMATCHED_STATEMENT`.
- Check the journal entry and lines for the money outcome.

### 6.3 Re-run a sandbox scenario

`POST /gateway-versions/:vid/run-suite` runs the 15 deterministic scenarios and persists evidence for gate 2. The mock never contacts a partner.

### 6.4 Sandbox payment

`EXECUTION_PLANE=SANDBOX` + attempt provider snapshot: emulated providers are pinned to scoped Fake Rails hosts; official provider sandbox integrations use the normal HTTPS/host-allowlisted destination and are refused if they target Fake Rails. Official production providers, unclassified sources and provider mismatches fail closed before the request. The inbound build path reads the same snapshot (`attempt_provider_identity`).

## 7. Status and deviations

### Implemented

- 14-status compare-and-set state machine with late success and the finalize guard.
- Ten-phase vocabulary; runtime initiate/advance/confirm/inquire/callback/refund/cancel/capture/settlement-fetch/resend.
- Single-transaction finalize seam, slot commit/SUSPENSE and AML-held escrow.
- Trusted-success facts, retryable OTP, conflicting signals, UNKNOWN resolution and inquiry.
- Six step types, all parameter places/sources/output stores, idempotency and crypto signatures.
- Ten auth methods, token refresh, SSRF/DNS pinning, redirect/size/XML limits, egress policy evaluation through `pg-provider-policy` with fail-closed attempt provider identity.
- 39 transforms and 3 compute operations with monetary-store validation.
- Vault v1/v2, canonicalisation/signing and redaction.
- Full visible-rails formula, all three routing strategies, daily caps, maintenance windows and canary health.
- Four-layer spec importer with explicit provider classification/plane filtering, transcript/repair prompt, DRAFT materialisation and offline simulator.
- Twelve go-live gates, credential checks and the 15-scenario mock.
- Sandbox-plane provider policy: emulated Fake Rails pinning through `evaluate_outbound_target`, official-provider sandbox HTTPS path, fail-closed identity and rejection of production/Fake Rails mismatches; inbound correlation/credential-binding and IPv4/IPv6 allowlists; canonical gateway status interpretation and required-output null rejection.

### Partial

- **Native adapters.** The mock adapter and types exist; production does not register one; simulator/run-suite are offline.
- **Credential probe.** A base-URL/auth-recipe probe when the version has no `CREDENTIAL_CHECK` flow proves connectivity/auth, not payment capability.
- **Refund totality.** The engine prices one refund; the governance finalizer closes cumulative partial refunds.
- **Environment fact.** A sync flow must explicitly map `environment`.
- **Tolerance persistence.** `crypto_profiles.tolerance_seconds` is persisted on the profile (migration 82, schema 53, default 300 s, range 0–86400) and returned/forwarded through the admin API/wizard contract.
- **External certification.** Official-provider sandbox and attested testing-server Live E2E are BLOCKED_EXTERNAL (no external credentials/hosts); controlled fixtures and HTTP/config policy tests pass.

### Missing / deferred

- A production native-adapter registry/invocation path.
- A universal live partner certification harness (the 20-blueprint matrix is a repository test).
- Server-side PDF rendering for reports (separate part).

### Known risks

- A `MOVES_MONEY` step with a 2xx but a missing required output is `UNKNOWN`; resolution depends on inquiry/poll/operator.
- The commit-LSN map is per core process; an `x-pg-min-lsn` read on another node may not observe it.
- Private-host relaxations are deployment-wide; the Fake Rails policy should be scoped to the Sandbox plane and allow-list.

## 8. Verification and tests

- `crates/pg-flow-engine/tests/egress_policy.rs` (11) / `gateway_contract.rs` (12) — provider policy matrix, destination evaluation and gateway status/contract cases.
- `crates/pg-guard/tests/resolver_contract.rs` — visible-route/resolver contract checks against PostgreSQL.
- `crates/pg-domain-flow/src/transition.rs` (`verifying_can_become_unknown_on_ambiguous_submit`), `crates/pg-flow-engine/src/engine.rs` (`submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`) and `crates/pg-workers/src/poll.rs` (`held_attempts_are_not_claimed_by_poll_worker`) — UAT redesign poll/UNKNOWN fixes.
- `crates/pg-flow-engine/tests/rails.rs` — state transitions, gates, finalize, visible routes and engine scenarios.
- `step_executor.rs` — step types, HTTP/compute/render, retry boundaries, idempotency, assertions, branches.
- `adapters_egress.rs` / `adapters_db.rs` — egress/auth/SSRF and the PostgreSQL adapters.
- `golden_transforms.rs` / `transforms.rs` — 39 operations and monetary-store rejection.
- `spec_materialize.rs` — four layers, explicit classification, repair prompt and atomic DRAFT materialisation.
- `bins/core-rs/tests/evolution_e2e.rs` — capture/settlement/cancel and Evolution surfaces.
- `bins/core-rs/src/routes/checkout/{service,inbound_writes}.rs` tests — inbound correlation/binding/allowlist and provider identity.
- `crates/pg-gov-exec/src/gateway.rs` tests pin the twelve gate ids and failure reasons.

Verified 2026-12-17 campaign closure: `pg-flow-engine` lib/tests and `pg-guard` (114 lib + resolver_contract), `egress_policy`, `gateway_contract` and core checkout 127 lib tests pass; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §8 engine contract, §8.2 six methods, §8.4 transforms, §9 state machine/slot, §14 go-live gates.
- `design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md` §5 flow engine, §9 confirmation.
- `design/08-ai-onboarding/smart_ai_rail_and_voucher_onboarding_plan.md`.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` (emulator intent only; implementation is `fake-rails-rs`).

### Code paths

- `backend-rs/crates/pg-domain-flow/src/{status,transition,phase,slots,visible_rails,guards}.rs`
- `backend-rs/crates/pg-flow-engine/src/{engine,finalize,step,transform,compute,schema,ports}.rs` and `src/adapters/**`
- `backend-rs/crates/pg-egress/src/**`
- `backend-rs/crates/pg-spec-importer/src/**`
- `backend-rs/crates/pg-crypto/src/**`
- `backend-rs/bins/core-rs/src/routes/checkout/**`, `src/mock_gateway.rs`
- `backend-rs/crates/pg-gov-exec/src/gateway.rs`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: Initial canonical core engine part written against the TypeScript tree.
- 2026-12-17: Provider snapshot-aware Sandbox flow execution: emulated Fake Rails pinning alongside official provider sandbox APIs, explicit environment/source validation, Fake Rails-target refusal and policy error codes.
- 2026-12-17 (audit remediation): `pg-flow-engine/src/policy.rs` calls `evaluate_outbound_target` for every outbound step (URL/host heuristics and injected x-pg headers removed, fail-closed attempt provider identity); inbound correlation scoped to channel gateway/version/route/provider snapshot + credential-set binding + IPv4/IPv6 allowlists; canonical gateway status (Moamalat ActionCode 09 verifying, unmatched 2xx money step UNKNOWN), required-output/path null rejection, refund amount/adjustmentId/idempotency suffix; spec importer explicit classification/plane filtering/stable 400s and golden updates; simulator INITIATE -> AWAITING_CUSTOMER; `pg-guard` resolver contract. Residuals: external live official-sandbox/attested certification BLOCKED_EXTERNAL; no live multi-host deploy or automated live-stack browser journey recorded.
- 2026-12-02: Rewritten for the Rust crates: ten phases including capture/settlement-fetch/cancel, compare-and-set transitions, one-transaction finalize seam, pg-egress SSRF/token model, 39 transforms, full visible-rails formula, spec importer v1.0/1.1, twelve gates and sandbox pinning. Resolved the stale "no CAPTURE/CANCEL executor" claims.
- 2026-12-03: fixed the egress adapter's environment comparison; `gateway_auth.env` is `TEXT` and must not be cast to the `GatewayEnvironmentType` enum, while `gateway_environments.env` must. A live seeded poll inquiry had failed with `operator does not exist: text = "GatewayEnvironmentType"`.
- 2026-12-06: scoped Fake Rails recognition when a gateway version has no host list (`allowed_hosts: None`), so an HTTP Fake Rails test endpoint is not refused as an insecure live URL. The AML `STRUCTURING` window query's amount-band predicate was also corrected: `QueryBuilder::separated(" OR ")` produced `... >= OR $n OR ...` (a PostgreSQL syntax error on every payment with structuring rules), now one parenthesized band predicate per operand; guard server errors also log SQLSTATE/constraint and the checkout route logs the refusal.

## Campaign v2 (2026-12-08)

- Flow phases hold the provider's cached `Arc<Vec<FlowStep>>` (no deep clone per phase/step;
  cancel/resend load once); `render_context_template` resolves from the root maps without cloning
  them per placeholder; the AML window stats are shared by `Arc`.
- 2026-12-23 (UAT redesign / R8): poll-race `VERIFYING → UNKNOWN` fix, held-attempt poll exclusion, initial OTP fields, Fake Rails `/rails/<gateway>` health and `/ready` proxy; renamed resolver test to `resolver_contract.rs`.
- 2026-12-28 (retryable OTP cancellation): `handle_retryable_otp` clears `point_of_no_return` when returning a definitively rejected OTP attempt to `AWAITING_CUSTOMER` (under max attempts), so manual cancel and abandoned-window cancellation remain eligible; `claim_authorizing_on` re-sets `point_of_no_return = true` atomically on the next submission.

## Double-Entry Ledger

> Status: `implemented` · Last verified: 2026-12-29

## 1. Purpose and scope

This part owns the chart of accounts, journal construction and posting, posting idempotency, per-shard projection and sequences, per-shard checkpoints, shard repair, the daily-balance projection and the system-wide double-entry invariant. It is the only code path allowed to write `journal_entries` and `journal_lines`.

It does not own commission calculation (the engine pins the commission onto the attempt), payment lifecycle transitions, approval workflows or retention. Callers must pass a resolved amount, commission, fee and ownership mode; the ledger rejects an invented fee or an unbalanced template rather than guessing.

Primary crates:

- `backend-rs/crates/pg-domain-ledger` — pure account types, templates, shard routing, fold/sequence arithmetic, repair planning, rounding.
- `backend-rs/crates/pg-ledger` — SQL poster, account resolution/cache, shard reads, checkpoints/invariant reads, projection and repair.
- `backend-rs/crates/pg-workers/src/{checkpoint,platform_workers/ledger}.rs` — checkpoint, invariant and scaler workers.
- `backend-rs/bins/core-rs/src/routes/{admin_ledger,admin_writes/finance}.rs` — finance/GL APIs.
- `backend-rs/crates/pg-gov-exec/src/{finance,evolution,templates}.rs` — adjustment, cash-out, chargeback and AML postings.

## 2. Design intent (extracted and synthesized from ./design)

The design requires an append-only, double-entry ledger with a fixed chart of accounts, `NUMERIC(18,4)` money and a continuously checked system invariant. It must support three fee-bearer modes and three ownership modes without letting the caller decide the money arbitrarily.

### Fee-bearer modes

| Mode | Payer pays | Merchant receives | Platform books |
| :--- | :--- | :--- | :--- |
| `MERCHANT_ABSORBS` | link amount | link amount − commission | commission gross |
| `PAYER_SURCHARGE` | link amount + surcharge | link amount | commission gross |
| `SPLIT` | link amount + payer share | link amount − merchant share | commission gross |

`buildPaymentConfirmationTemplate` selects the scenario from `feeBearer`, `feeAccrual` and `ownershipMode`. A platform-held confirmation without accrual deducts the provider fee at source; with accrual it books `GATEWAY_FEE_EXPENSE` and `GATEWAY_FEE_ACCRUAL`.

### Ownership modes

| Mode | Meaning | Confirmation |
| :--- | :--- | :--- |
| `PLATFORM_CLEARING` | the gateway owes the platform until settlement | debit `GATEWAY_CLEARING`, book fees, credit wallet and income |
| `INTERNAL` | first-party rail; no external clearing | `INTERNAL_CONFIRMATION`: debit `TREASURY`, credit wallet and income |
| `MERCHANT_DIRECT` | merchant owns the gateway account and receives the money directly | commission only: debit `COMMISSION_RECEIVABLE`, credit `PLATFORM_INCOME`; netting later moves wallet against receivable; a refund reverses only the commission |

`PROVIDER_HELD` is a valid `settlementTarget` in the schema and is projected as `PLATFORM_CLEARING`.

### System-wide invariant

```text
TREASURY + SUM(GATEWAY_CLEARING) + SUM(COMMISSION_RECEIVABLE)
==
SUM(MERCHANT_WALLET) + PLATFORM_INCOME
− PROVIDER_FEE_EXPENSE − GATEWAY_FEE_EXPENSE
+ GATEWAY_FEE_ACCRUAL + AML_HOLD + CHARGEBACK_RESERVE + SUSPENSE
```

The verifier applies the equation to natural balances (debit-positive as-is, credit-positive negated). The database now also enforces a balanced entry through a deferred constraint trigger (`journal_entry_balanced`), so drift must come from a projection or data fault, not an unbalanced application insert.

### Earnings and liquidity dashboards

All-time platform income uses the natural credit balance of PLATFORM_INCOME for the selected currency. Deduct the debit balances of GATEWAY_FEE_EXPENSE and PROVIDER_FEE_EXPENSE once. The accrual is a liability. Contribution additionally deducts the chargeback reserve. Liquidity uses the natural wallet and reserve balances directly. Sandbox compares income and both expenses with posted lines in one snapshot and flags differences without rewriting projections.

Period revenue uses successful attempts in the selected window, including the currency breakdown. Today begins at midnight UTC. Period contribution deducts executed chargebacks and the commission actually debited to income on linked refund journals. Refund principal is excluded.

## 3. As-built architecture

### 3.1 Chart of accounts and scoping

There are **11 `AccountType` values**:

| Account type | Scope | Natural side |
| :--- | :--- | :--- |
| `TREASURY` | global | debit |
| `GATEWAY_CLEARING` | gateway + env + credential set | debit |
| `MERCHANT_WALLET` | merchant + currency | credit |
| `PLATFORM_INCOME` | global | credit |
| `PROVIDER_FEE_EXPENSE` | global | debit |
| `GATEWAY_FEE_EXPENSE` | global | debit |
| `GATEWAY_FEE_ACCRUAL` | global | credit |
| `COMMISSION_RECEIVABLE` | global | debit |
| `AML_HOLD` | global | credit |
| `CHARGEBACK_RESERVE` | global | credit |
| `SUSPENSE` | global | credit |

`resolve_account_ids` (`pg-ledger/src/accounts.rs`) resolves each line:

1. explicit `selector.account_id`;
2. the caller's `context.accounts[accountType]` override;
3. a scoped lookup by type plus owner/gateway/credential set/env/currency where the type carries that dimension;
4. a platform-wide fallback with the same type and currency and null scope dimensions;
5. `GL_ACCOUNT_NOT_FOUND`.

The seed creates all 11 system account types per supported currency (`LYD`, `USD`, `EUR`) with a stable `seed_key`. A new currency needs seeded system accounts or an explicit mapping; production confirmation is strict and never falls back to a convenience default.

The resolved-account cache is bounded (`ACCOUNT_CACHE_MAX_ENTRIES`) and TTL'd; a cache miss is one batched query. Explicit/context/cache-resolved accounts are still checked against the journal template currency (`LEDGER_CURRENCY_MISMATCH`), so currency isolation cannot be bypassed by an override.

### 3.2 Posting pipeline

`pg_ledger::post_entry(conn, template, options)` runs on the caller's transaction and never begins/commits one:

1. `validate_template`: non-empty reference, at least two lines, every amount > 0, debit total == credit total; `require_currency` refuses an empty currency.
2. Compute `payload_hash = canonical_template_hash(template)` and insert the entry with `INSERT … ON CONFLICT (ref_type, ref_id) DO NOTHING RETURNING`.
3. On conflict, read the existing entry. If it has a `payload_hash` and it differs, return `LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH`; otherwise return the existing entry with `created: false`, `idempotent: true` and empty lines.
4. Resolve accounts (account cache + one scoped query) and validate that every resolved account currency matches the template currency (including explicit `selector.account_id`/context/cache overrides); a mismatch returns `LEDGER_CURRENCY_MISMATCH` before any shard mutation.
5. Route every line to a shard (`fnv1a(refId) % width`; balance-reducing `MERCHANT_WALLET` debits always to shard 0).
6. Fold per `(account, shard)`, sort, and run one `INSERT … SELECT FROM unnest(...) ON CONFLICT DO UPDATE` that adds the signed delta and line count to `current_balance`/`line_seq`, returning the new high-water marks.
7. Insert the lines in one `unnest` statement with `shard_seq = high_water − n + j` and UUIDv7 ids.
8. Apply the daily-balance projection in the same transaction (`rm_ledger_daily_balances`, sharded by `shard_id`).
9. Optionally enqueue `ledger.entry_posted` (`options.emit_outbox`, off by default because no consumer projects from it).

The shard row lock is held until commit, so the sequence of a shard is serialized and **commit order equals sequence order**. A rolled-back posting rolls back its sequence bump; an idempotent replay returns before any shard work.

`LEDGER_RAW_SQL=false` is a process-wide kill switch: the Rust poster refuses to post and does not silently fall back to a slower path.

### 3.3 Scenarios and worked entries

`pg-domain-ledger` defines **18 `LedgerScenario` values** (the original 15 plus `SPLIT_SURCHARGE_CONFIRMATION`, `SUSPENSE_SETTLEMENT` and `SUSPENSE_REFUND`); `MerchantDirectConfirmation`, `AmlHoldAndRelease` and `ChargebackReserveAndLost` have multiple stages. Examples with `amount = 100.0000`, `commission = 3.0000`, `providerFee = 1.0000`, `gatewayFee = 0.8000`, `merchantAmount = 97.0000`:

| Scenario | Stage / ref type | Entry |
| :--- | :--- | :--- |
| `PLATFORM_HELD_CONFIRMATION` | confirm, `PAYMENT_ATTEMPT` | `Dr TREASURY 99.0000`; `Dr PROVIDER_FEE_EXPENSE 1.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `PLATFORM_HELD_FEE_ACCRUAL` | confirm | `Dr GATEWAY_CLEARING 100.0000`; `Dr GATEWAY_FEE_EXPENSE 0.8000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000`; `Cr GATEWAY_FEE_ACCRUAL 0.8000` |
| `SETTLEMENT_SWEEP` | `SETTLEMENT_SWEEP` | `Dr TREASURY 99.2000`; `Dr GATEWAY_FEE_ACCRUAL 0.8000`; `Cr GATEWAY_CLEARING 100.0000` |
| `FEE_VARIANCE_TRUE_UP` | `FEE_VARIANCE` | `Dr GATEWAY_FEE_EXPENSE 0.1000`; `Cr GATEWAY_FEE_ACCRUAL 0.1000` |
| `PAYER_SURCHARGE_CONFIRMATION` | confirm | `Dr GATEWAY_CLEARING 103.0000`; `Dr GATEWAY_FEE_EXPENSE 0.8000`; `Cr MERCHANT_WALLET 100.0000`; `Cr PLATFORM_INCOME 3.0000`; `Cr GATEWAY_FEE_ACCRUAL 0.8000` |
| `SPLIT_SURCHARGE_CONFIRMATION` | confirm | `Dr GATEWAY_CLEARING 101.5000`; `Dr GATEWAY_FEE_EXPENSE 0.8000`; `Cr MERCHANT_WALLET 98.5000`; `Cr PLATFORM_INCOME 3.0000`; `Cr GATEWAY_FEE_ACCRUAL 0.8000` |
| `MERCHANT_DIRECT_CONFIRMATION` | confirm | `Dr COMMISSION_RECEIVABLE 3.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `MERCHANT_DIRECT_CONFIRMATION` | netting, `COMMISSION_NETTING` | `Dr MERCHANT_WALLET 3.0000`; `Cr COMMISSION_RECEIVABLE 3.0000` |
| `MERCHANT_DIRECT_CONFIRMATION` | refund, `ADJUSTMENT` | `Dr PLATFORM_INCOME 3.0000`; `Cr COMMISSION_RECEIVABLE 3.0000` |
| `AML_HOLD_AND_RELEASE` | hold | `Dr GATEWAY_CLEARING 100.0000`; `Cr AML_HOLD 100.0000` |
| `AML_HOLD_AND_RELEASE` | release, `AML_RELEASE` | `Dr AML_HOLD 100.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `CASHOUT` | `ADJUSTMENT` | `Dr MERCHANT_WALLET 100.0000`; `Cr TREASURY 100.0000` |
| `FULL_REFUND` | `ADJUSTMENT` | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr TREASURY 100.0000` |
| `CHARGEBACK_RESERVE_AND_LOST` | reserve | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr CHARGEBACK_RESERVE 100.0000` |
| `CHARGEBACK_RESERVE_AND_LOST` | lost | `Dr CHARGEBACK_RESERVE 100.0000`; `Cr TREASURY 100.0000` |
| `AML_VOID` | `AML_VOID` | `Dr AML_HOLD 100.0000`; `Cr TREASURY 100.0000` |
| `CHARGEBACK_WON` | `DISPUTE_OUTCOME` | `Dr CHARGEBACK_RESERVE 100.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `INTERNAL_CONFIRMATION` | confirm | `Dr TREASURY 100.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `INTERNAL_REFUND` | refund | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr TREASURY 100.0000` |
| `CHARGEBACK_INSUFFICIENT` | outcome | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr CHARGEBACK_RESERVE 100.0000` |
| `SUSPENSE_SETTLEMENT` | settlement | `Dr TREASURY` for `INTERNAL`, else `Dr GATEWAY_CLEARING 100.0000`; `Cr SUSPENSE 100.0000` |
| `SUSPENSE_REFUND` | refund, `ADJUSTMENT` | `Dr SUSPENSE 100.0000`; `Cr TREASURY 100.0000` |

Refund selection is centralized in `refund_scenario_for(ownershipMode)` / the governance finalizer, so the engine, the seeder and the approval path cannot diverge. A merchant-direct refund with nothing to reverse posts no journal and the adjustment becomes `EXECUTED` with a null `journal_entry_id`. A refund of a suspense settlement uses `SUSPENSE_REFUND`, never the wallet template.

### 3.4 Shards, sequences and routing

Every account owns shard rows `0 .. shard_count−1`. `gl_accounts.shard_count` is 1..256 (default 16 system, 1 wallet); a database trigger creates the shard rows with the account. `gl_account_shards.line_seq` is the shard's gapless high-water and `current_balance` the signed sum of its lines.

- Width is cached for 3 s and loaded in one batched query on a miss. A stale width is harmless: a line stores its shard, and shard rows are never deleted.
- `routeLine` uses `fnv1a(ref_id) % width`; balance-reducing wallet debits are pinned to shard 0 so cash-out/chargeback ceiling checks read one row.
- The shard upsert locks touched rows in `(account, shard)` order, adds the delta and count, and returns the high-water mark. Lines get `high_water − n + j`; the CHECK `journal_lines_shard_seq_positive (shard_seq > 0) NOT VALID` rejects a line that forgot its sequence.
- The covering index `journal_lines_shard_seq_idx (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount)` serves range scans.
- Live balances are the shard sum (`live_balances`), converted to the account's natural sign. There is no journal fallback.

### 3.5 Per-shard checkpoints

A checkpoint is a verified `(balance, sequence)` pair in `gl_shard_checkpoints`; a shard without a row is `(0, 0)`. The boundary is the shard's own gapless sequence, never a timestamp.

`inspect_shard` / `capture_shard` read in one snapshot the shard `(B, S)`, the checkpoint `(Bc, Sc)` and `n = COUNT, delta = SUM` of lines with `shard_seq in (Sc, S]`, then prove:

- **gapless** `n = S − Sc`;
- **parity** `Bc + delta = B`.

Only then does a second monotonic upsert (`WHERE checkpoint_seq < EXCLUDED.checkpoint_seq`) move the checkpoint. A capture is O(lines since the last checkpoint), takes no lock on the shard/account and never blocks a posting; a racing capture reports `NOOP`. A GAP/PARITY failure does not move the checkpoint: it records status/failure kind/consecutive failures, opens a P1 `MISMATCH` case keyed `ledger.shard:<account>:<shard>` and audits `LEDGER_SHARD_CHECKPOINT_FAILED`.

`LedgerCheckpointWorker` runs it automatically; `POST /finance/gl-accounts/:id/checkpoint` ("Run checkpoint rollup") runs it for every shard of one account.

### 3.6 Shard repair

A shard is a projection of the immutable journal. A repair recomputes the projection from the journal; it never posts an adjusting entry to make a shard agree (that would change the journal and leave the shard as wrong, plus record a false economic event). A real money error is corrected through Adjustments.

`plan_shard_repair` reads the shard and all its lines and decides from sequence integrity above `baseline_seq`:

- **RECOMPUTE** (sequence intact; only the stored balance/checkpoint differs): `current_balance := sum(all shard lines)`, checkpoint := `(sum, line_seq)`. Safe to automate.
- **REBASELINE** (sequence damaged): `current_balance := journal sum`, `line_seq := max(line_seq, highest sequence found)`, checkpoint and `baseline_seq` := that point. A person decides; the damaged history is exempt from the gapless proof.

`apply_shard_repair` takes `FOR UPDATE` on the shard (every line insert needs it first), re-plans under the lock, refuses when the plan hash changed (`SHARD_REPAIR_PLAN_CHANGED`), applies the change, appends `gl_shard_repairs`, audits `GL_SHARD_REPAIRED` and annotates the open per-shard case. Timeouts: `lock_timeout 10s`, `statement_timeout 120s`.

### 3.6a Reconciliation ledger posting (2026-12-17)

`core-rs/src/worker_ports/scenario_poster.rs` (`LedgerScenarioPoster`) replaces the no-op scenario poster: background reconciliation (`SETTLEMENT_SWEEP` and `FEE_VARIANCE_TRUE_UP`) posts through `pg_gov_exec::templates::build_ledger_template` and `pg_ledger::post_entry` on the worker's own transaction with `Decimal` amounts rounded half-away-from-zero to `NUMERIC(18,4)`, a posting context carrying gateway/environment/credential set/currency (so `GATEWAY_CLEARING`/`GATEWAY_FEE_ACCRUAL` resolve in the right scope), stable idempotency references (`settlement:<batch>:<gateway>:<env>:<credential>:<currency>`, `fee-variance:<attempt>:<run>`) and atomic journal-line/shard/daily-projection/outbox/system-audit writes. A replay returns the existing entry and writes no second audit/outbox row. Account resolution also fixes `owned_account` global-account matching so global accounts are never constrained by merchant/gateway dimensions.

| | Automatic | Manual single user | Manual approved |
| :--- | :--- | :--- | :--- |
| PARITY, intact (RECOMPUTE) | yes, guarded | yes (`finance:write`, reason, preview hash) | yes |
| GAP / damaged (REBASELINE) | never | refused (`409 SHARD_REPAIR_NEEDS_APPROVAL`) | yes (`GL_SHARD_REPAIR`, maker ≠ checker, bound to the plan hash) |

Automatic repair runs only after `LEDGER_SHARD_AUTO_REPAIR_MIN_FAILURES` consecutive PARITY failures (default 3), with an intact sequence and a correction ≤ `LEDGER_SHARD_AUTO_REPAIR_MAX_ABS_DRIFT` (default 100); the guard is re-evaluated under the lock.

### 3.7 Invariant verifier

`pg_ledger::system_equation` reads each account's shard balance and shard checkpoint and computes the invariant in O(shards), independent of history. The chain from the journal is maintained by the checkpointer (it proves checkpoint + sequence range = shard balance) and by the restore drill (it re-derives balances, checkpoints and sequence counts from the whole journal).

`LedgerInvariantWorker` checks every 60 s and opens one `MISMATCH`/P1 case keyed `ledger.invariant` on non-zero drift; the admin finance/invariant endpoint computes the same snapshot on demand.

### 3.8 Balance reads and locks

Every live balance is the shard sum via `live_balances`. The cash-out and chargeback ceiling checks use `lock_wallet_ledger_balance`:

- a transaction-scoped advisory lock on the wallet is taken **first**, before any shard row;
- a caller that knows the posting (cash-out) then calls `lock_shards_for(template, context, tx)`, which locks every shard row the posting will update in one statement in the global `(account, shard)` order;
- only then does the final sum read the shards.

This makes wallet debits serialize with each other without holding a shard row while waiting, and prevents a confirmation/refund opposite-order cycle. Gateway-clearing aging buckets are net movement in bounded SQL, not checkpoint-dependent.

### 3.9 Daily balance projection

`rm_ledger_daily_balances` is updated **inline** in the posting transaction (`apply_entry_to_daily_balances`), keyed by `(balance_date, gl_account_id, currency, shard_id)`, the same routing shard as the journal line. There is deliberately no asynchronous projector, which would double-count. `rebuild_daily_balances` recomputes from `journal_lines` for a date window and is exposed as `core-rs ledger rebuild-daily-balances`; the commission-netting worker also updates it for netting entries. `rm_ledger_daily_balances_summary` sums the shards back to the original `(date, account, currency)` grain for reports/reconciliation.

### 3.10 Automation workers and scaling

- **`LedgerCheckpointWorker`** (leader-elected, default on): captures shards with the most pending lines above `LEDGER_CHECKPOINT_MIN_LINES`, or any pending shard older than `LEDGER_CHECKPOINT_MAX_AGE_MS`, one shard per call, bounded by `WORKER_LEDGER_CHECKPOINT_BATCH_SIZE`; failed shards retry every 10 minutes; one hourly `LEDGER_CHECKPOINT_SWEEP` audit row.
- **`LedgerShardScalerWorker`** (leader-elected, live by default): samples each shard's `line_seq`, converts the delta to lines/s per shard, and calls `decide_shard_width`. It widens when the EWMA stays above `LEDGER_SHARD_UP_LINES_PER_SEC` for two samples and the 10-minute cooldown (persisted as `gl_accounts.shard_scaled_at`) has passed. The target is half the threshold per shard, at most 4× per step, capped at `LEDGER_SHARD_MAX_WIDTH` (default 64, schema max 256). A debit-bound wallet whose shard 0 is the only hot shard is not widened. `LEDGER_SHARD_SCALER_DRY_RUN=true` only audits `GL_ACCOUNT_SHARDS_SCALE_PROPOSED`.
- **`apply_shard_width`** (worker and `POST /finance/gl-accounts/:id/shards/scale`, `finance:write`, reason): one transaction takes `FOR NO KEY UPDATE` on the account, updates width/timestamp, creates missing shard rows and audits `GL_ACCOUNT_SHARDS_SCALED`. Narrowing only changes where new lines go.

### 3.11 Query and index rules

1. **Bound `created_at` when reading `journal_lines` by `entry_id`**: the table is monthly range-partitioned by `created_at`; bound by the parent entry's timestamp ±5 minutes (never by an older business object).
2. **Never scan `journal_lines` for a live balance.** Use the shard sum. Full-history scans in checkpoints/repair/restore are deliberate proofs.
3. **Compute statement counts and sums in one covering `GROUP BY`** over the page predicate; do not add a separate count.
4. **Preserve the covering payloads and insert-autovacuum settings.** `journal_lines_entry_id_created_at_idx INCLUDE (gl_account_id, direction, amount, id)` and `journal_lines_account_id_cov_idx INCLUDE (direction, amount, entry_id, id)`; every monthly partition keeps `autovacuum_vacuum_insert_scale_factor = 0.01` and `autovacuum_vacuum_insert_threshold = 1000` so Index-Only Scans see the Visibility Map. `journal_entries_created_at_idx` (INCLUDE `id, ref_type, ref_id`) and the trigram search index serve admin lists/search.

### 3.12 Database guards and roles

- **Balanced entry:** `journal_entry_balanced` is a `DEFERRABLE INITIALLY DEFERRED` constraint trigger on `journal_lines`; it counts lines and sums debit−credit at the deferred point and raises `JOURNAL_ENTRY_UNBALANCED` (SQLSTATE 23514). `pgw.enforce_journal_balance=off` is an explicit test/maintenance bypass.
- **Append-only:** `BEFORE UPDATE OR DELETE` row triggers and `BEFORE TRUNCATE` statement triggers on `journal_entries`, `journal_lines` (parent and every partition) and `audit_log`. The ledger maintenance bypass requires the transaction setting `pgw.ledger_maintenance='on'` **and** a superuser or membership in `pgw_ledger_maintenance`; audit retention requires `pgw.audit_retention='on'` and only deletes `audit_log`.
- **Related histories:** `operator_case_events`, `gl_shard_repairs`, `storage_object_access_logs`, `audit_chain_anchors` and `storage_objects` have TRUNCATE guards; the first two also reject UPDATE/DELETE. The bypass needs both `pgw.append_only_maintenance='on'` and owner/maintenance membership.
- **Roles:** `pgw_core_rt` (BYPASSRLS), `pgw_merchant_rt` (NOBYPASSRLS), `pgw_worker_rt` (BYPASSRLS) and `pgw_report_ro` (SELECT-only) are created by the Evolution migration; `pgw_app`/`pgw_ledger_maintenance` by the append-only migration. Production connects as a runtime role, never the migration owner.

## 4. Contracts and invariants

1. Every journal entry has ≥1 debit and ≥1 credit, equal totals, and every line amount > 0 (`validate_template`, plus the deferred database trigger).
2. `(ref_type, ref_id)` is unique; a replay returns the existing entry with `created: false`, `idempotent: true`, empty lines; a different `payload_hash` is refused.
3. Money is `NUMERIC(18,4)` / `rust_decimal::Decimal`; no float in posting or validation.
4. Journal lines and entries are append-only; retention never purges them.
5. A zero optional leg is omitted, never booked as zero.
6. Account resolution never invents an account; a missing scoped account falls back only to same type/currency, then fails.
7. Shard balance and sequence are updated in the same transaction as the lines; a shard sequence is gapless.
8. A checkpoint is a verified `(balance, sequence)` pair; checkpointing takes no shard lock.
9. A shard repair recomputes from the journal; it never posts a journal.
10. The invariant is the authoritative system check; non-zero drift is a P1 incident.
11. Adjustment/refund/chargeback/cash-out/AML/suspense postings use the same ledger and idempotency contract.

## 5. Data / API / config / deployment surface

### Schema

- `gl_accounts`: type, owner, gateway, credential set, env, currency, `shard_count`, `shard_scaled_at`, `seed_key`. No account checkpoint columns.
- `gl_account_shards`: PK `(gl_account_id, shard_id)`, `current_balance`, `line_seq`, `updated_at`.
- `gl_shard_checkpoints`: `(gl_account_id, shard_id)`, `checkpoint_balance`, `checkpoint_seq`, `baseline_seq`, status/failure kind/consecutive failures.
- `gl_shard_repairs`: append-only repair history.
- `journal_entries`: unique `(ref_type, ref_id)`, `payload_hash`; ref types `PAYMENT_ATTEMPT`, `ADJUSTMENT`, `AML_RELEASE`, `AML_VOID`, `SETTLEMENT_SWEEP`, `FEE_VARIANCE`, `COMMISSION_NETTING`, `DISPUTE_OUTCOME`.
- `journal_lines`: PK `(id, created_at)`, `shard_id`, `shard_seq`, covering indexes, monthly partitions and a default partition.
- `rm_ledger_daily_balances`: `(balance_date, gl_account_id, currency, shard_id)` with debit/credit/net/line count; `rm_ledger_daily_balances_summary` is the summed view.

### Configuration

- `STORAGE_SHARD_COUNT` — initial system-account width (default 16, 1..256; deploy config `services.core.storage_shard_count`).
- `LEDGER_RAW_SQL` — kill switch (default on).
- `LEDGER_CHECKPOINT_*`, `LEDGER_SHARD_*` — checkpoint cadence, auto-repair thresholds, scaler threshold/cooldown/max width/dry run.
- `LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH` — refusal code for a reused reference with a different template.

### Read surfaces

- Merchant: `GET /internal/merchant/wallets/:id/balance`, statements.
- Admin: `GET /internal/admin/finance/{profitability,liquidity,route-caps,invariant-check}`, journal entries/lines, GL accounts/shards/checkpoint/repair, settlement sweeps, fee variances.
- Workers: invariant every 60 s, checkpoint/scaler as configured.
- No public ledger API exists; edges never receive database credentials.

## 6. Operational usage

### Post a payment confirmation

Use the finalize seam or `postPaymentConfirmation` with the pinned `ownershipMode`, `feeBearer`, `feeAccrual`, amount, surcharge, commission, merchant amount, gateway fee and provider fee. Do not rely on raw builder defaults.

Use `postScenario` for settlement sweeps, fee variance, suspense, AML and adjustments. Set a stable `refId`; the ledger dedupes on `(ref_type, ref_id)` and compares the payload hash.

### Add an account or currency

1. Seed `gl_accounts` for every currency-scoped type.
2. The `gl_accounts_create_shards` trigger creates shard rows; set `shard_count`.
3. Add the currency to validation before accepting payments.
4. Verify a posting resolves every type it uses.

### Investigate a balance

1. The GL drawer shows the live shard sum, each shard's line sequence, pending lines and checkpoint.
2. `PARITY` means balance ≠ checkpoint + journal lines; `GAP` means the sequence range is missing/duplicated. The checkpoint did not move and a P1 case is open.
3. Run the invariant verifier.
4. Use **Repair** to preview the correction. An intact sequence is recomputed immediately (or automatically after repeated failures); a damaged sequence is submitted to Approvals as a re-baseline. A real money error goes through Adjustments, never a shard edit.

## 7. Status and deviations

### Implemented

- 11 account types, currency-scoped system accounts.
- 18 scenario builders and a strict confirmation builder.
- Balanced-template validation, payload-hash idempotency, positive-line validation.
- Sequenced shard writer with wallet shard-0 rule and O(shards) reads.
- Per-shard verified checkpoints, automatic capture and manual rollup.
- RECOMPUTE/REBASELINE repair, automatic guarded repair and the `GL_SHARD_REPAIR` approval.
- O(shards) invariant worker and on-demand verifier.
- Inline daily-balance projection and rebuild command.
- Database balanced-entry trigger, append-only guards and runtime roles.
- Suspense, AML hold/release/void, adjustment, refund, chargeback, cash-out, settlement and fee-variance postings; reconciliation sweeps/fee variances use the real transactional `LedgerScenarioPoster`.
- Global-account (`owned_account`) resolution ignores merchant/gateway dimensions.

### Partial

- **Scaler calibration.** Defaults come from a local benchmark; tune `LEDGER_SHARD_UP_LINES_PER_SEC` on target hardware, or observe with the dry run.
- **Scenario coverage.** Some scenarios are exercised mainly by template/exhaustive tests, not by a live runtime path.
- **Repair automation.** Only persistent PARITY with an intact sequence and a bounded correction is automated; everything else is human.

### Missing / deferred

- Automatic scale-down of shard widths.
- Journal archiving and archive-aware repair (see `future.ledger-archive`).
- A checkpoint history table beyond the audit rows and checkpoint status columns.

### Known risks

- A reused `(ref_type, ref_id)` for a different economic event is refused by `payload_hash`; a legacy entry without a hash cannot detect the substitution.
- The daily-balance projection is not sharded; a hot account serializes on its daily row.
- A single hot shard is about 25–30% slower than the pre-sequence path; the scaler is the relief.

## 8. Verification and tests

- `crates/pg-ledger/tests/live_pg.rs` — posting, idempotency, shards, checkpoints, invariant and repair against PostgreSQL.
- `crates/pg-flow-engine/tests/rails.rs` — confirmation/finalize/suspense/AML scenarios.
- `bins/core-rs/tests/admin_ledger.rs` — finance/GL routes, checkpoints and repair endpoints.
- `crates/pg-workers/tests/{db_workers,remaining_workers,worker_remediation}.rs` — checkpoint/invariant/scaler workers, reconciliation scenario poster, retention guard and worker remediation.
- Golden/exhaustive template tests in `pg-domain-ledger` pin the 18 scenarios and the fee-bearer matrix.
- `bins/core-rs/tests/worker_remediation.rs` / `pg-workers/tests/worker_remediation.rs` (2026-12-17) cover real settlement/fee-variance posting, idempotency and atomic audit/outbox in the worker transaction against PostgreSQL.

Verified 2026-12-17 campaign closure: `pg-ledger` lib + live DB tests and `worker_remediation` suites pass (including overlapping/revised statement-run and concurrent-worker idempotency tests); final fresh-PG18 + Redis workspace suite results are recorded in `project-design/TRACKER.md`. Historical baseline 2026-12-02: schema 48 with `journal_entry_balanced`, payload hash and append-only guards; full workspace suite 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §11 — fee bearers, invariant, worked entries.
- `design/90-archive/superseded-architecture/{payment-gateway-refined-design-v4.1,Dynamic-Payment-Gateway-Management-Design-v2}.md` — ledger model and clearing rationale.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §3.1 — sharded sub-accounts.

### Code paths

- `backend-rs/crates/pg-domain-ledger/src/{template,shard,repair,fold,rounding}.rs`
- `backend-rs/crates/pg-ledger/src/{poster,accounts,projection,reads,repair,template}.rs`
- `backend-rs/crates/pg-workers/src/{checkpoint,platform_workers/ledger}.rs`
- `backend-rs/bins/core-rs/src/routes/{admin_ledger/**,admin_writes/finance.rs}`
- `backend-rs/crates/pg-gov-exec/src/{finance,evolution,templates}.rs`
- `backend-rs/db/migrations/20261105090000_append_only_ledger_guards`, `20261201090000_evolution_database_v2`

### Generated appendices

- `project-design/appendices/schema-catalog.md`
- `project-design/appendices/migration-catalog.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-09 — Ledger query/index optimisation.
- 2026-11-03 — Initial canonical extraction.
- 2026-12-02 — Rewritten for the Rust ledger: 18 scenarios, payload-hash idempotency, `journal_entry_balanced` deferred trigger, runtime roles, inline daily balances, per-shard checkpoint/repair workers and archive note. Resolved the stale "no database balance trigger" and "idempotent replay ignores the template" gaps.
- 2026-12-06 — sharded the inline daily-balance projection by `shard_id` (migration `20261206150000_ledger_projection_shards_and_hot_indexes`) and added the summing `rm_ledger_daily_balances_summary` view. A single hot account no longer serialises every posting on one projection row; the benchmark showed ~63 ms → ~11 ms per projection call.
- 2026-12-17 (audit remediation) — real transactional `LedgerScenarioPoster` wired for reconciliation settlement sweeps/fee variances (`worker_ports/scenario_poster.rs`), shard/currency posting context, stable idempotent references, atomic journal+outbox+audit; global/owned-account resolver fix. Schema 52 (81 migrations) adds object-storage plane isolation but does not alter ledger tables; residual settlement-worker scope in sandbox clearing import and archive/scale-down remain open.

- 2026-12-19 (round-4 remediation): `post_entry` shard updates now acquire explicit `SELECT ... FOR UPDATE` locks per shard in one defensively sorted `(gl_account_id, shard_id)` order before batching the `UPDATE gl_account_shards ... FROM unnest(...)`; the unordered join plan had produced 48 deadlocks at 32 posters in W4. Post-fix W4 (`--posters 1,8,16,32,64 --duration 15s`) has 0 failures at every stage, 11,060.7 postings/s at 16 posters (10,708.1 at 32), 0.15–0.29 application CPU ms/posting and D1–D5 invariants true at every stage.

## 2026-12-29 — Financial integrity remediation (strict account resolution & read-only audit)

- **Root cause fixed (P0):** `pg-flow-engine/src/adapters/ledger.rs` (`post_confirmation_on`) previously dropped `posting.wallet_gl_account_id`, causing `pg-ledger/src/accounts.rs` to fall back to `ORDER BY id ASC` on `(MERCHANT_WALLET, owner_id, currency)` and silently credit the oldest orphan merchant-owned GL account (reproduced on baseline `7c2476f4` with `wallet_pin_pg.rs` crediting orphan GL A `24.2500 LYD` instead of intended wallet C). Confirmation now pins `posting.wallet_gl_account_id` directly on `AccountType::MerchantWallet` lines, `adapters/slots.rs` reads the actual credited `SUSPENSE` line, and `adapters/store.rs` joins `wallets` to validate binding/owner/currency alongside `pg-guard/src/pipeline.rs`.
- **Strict centralized resolution (`pg-ledger/src/{accounts,error,template,poster,projection}.rs`):** Distinguishes explicitly pinned, uniquely scoped, legitimate global singleton (`gl_accounts_global_singleton_key`), historical reversal/correction (`WALLET_RECLASSIFICATION`) and unresolvable/ambiguous accounts. Eliminates silent `ORDER BY id ASC`, cross-merchant/global fallbacks and `DuplicateContextOverride` line collapse; rejects invalid pins, archived/closed `lifecycle_status`, mismatched owner/currency/plane and tampered idempotency replays (`LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH`).
- **Hot-path round-trip reduction (`pg-ledger/src/poster.rs`):** Folds `gl_accounts` currency, account type, owner, gateway, credential set, env, `lifecycle_status` and `shard_count` checks into a single set-based query and removes the redundant `SELECT id, shard_count` and `SELECT to_regclass` probes — cutting **2 client SQL round trips per posting** (9 → 7 incl. `BEGIN`/`COMMIT`) and cutting `gl_accounts` buffer reads from `4.0` to `1.0 blks/call`. Paired Round-4-style benchmarks (`pg-bench ledger`, 10 pairs, `p=16`) show **+4.00% throughput**, **-3.45% p95**, **-2.59% p99**, **-9.92% CPU/posting** (`PASS`).
- **Read-only reconciliation & verifier (`pg-ledger/src/integrity.rs`):** Classifies `PAYMENT_WALLET_ACCOUNT_MISMATCH`, `WALLET_ORPHAN_GL_ACCOUNT`, `HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED` (restricted to `AuditMode::Full` so `SCOPED` runs preserve unrelated `OPEN` findings), shard parity/gap defects and exposure per currency (`Money4` `{:.4}`). Exposed via `core-rs ledger audit` and `FinancialIntegrityWorker`.
- **Governance & reversals (`pg-gov-exec/src/finance.rs`):** Adds maker-checker `WALLET_RECLASSIFICATION` (`source_gl_account_id != target_gl_account_id`, linked `finding_id`, `original_journal_entry_id`, `reverses_adjustment_id`), advisory-lock balance ceiling on `MANUAL_DEBIT`/`CASHOUT_SUBTRACTION`, original-line pinning on refunds/`CHARGEBACK_WON`/AML release, and `SHARD_WIDTH_CANNOT_SHRINK` guard in `apply_shard_width`.
- **Regression tests:** `pg-flow-engine/tests/wallet_pin_pg.rs` (fails on baseline `7c2476f4`, passes on candidate), `pg-ledger/tests/financial_integrity_pg.rs` (5/5 pass), and updated `pg-ledger/tests/live_pg.rs` (17/17 pass, asserting fail-closed `AccountNotFound` instead of global fallback).

## 2026-12-30 — Blood optimizations audit and zero-regression hot-path hardening

- **Audit findings vs `design/02-storage-and-performance/blood/`:** Already present in `backend-rs/` — `mimalloc` global allocator across all 9 binaries, `lto = "fat"`, `codegen-units = 1`, `panic = "unwind"` (AD-10), `debug = "line-tables-only"`, single-RTT PostgreSQL `UNNEST` with sorted `(gl_account_id, shard_id)` locking, `cargo-nextest`, `zeroize`/`subtle`/`secrecy`, `DashMap`/`moka`/`parking_lot`, and `#![forbid(unsafe_code)]`. Deliberately skipped or deferred: `aws-lc-rs` (RustCrypto retained; no cmake/NASM in build image), `panic = "abort"` (violates AD-10 and `Drop` zeroization), unconditional `-C target-cpu=x86-64-v3` (breaks heterogeneous/ARM64 deployments), unseeded hashing on untrusted keys (HashDoS), Rust `1.101.0` `#[optimize]`/`trim-paths` (workspace pinned to `1.100.1`), and uninstalled external tools (`mold`/`wild`, `gungraun`, `kani`, `cargo-pgo`/`llvm-bolt`, `cargo-mutants`, `stateright`, `dhat`).
- **Implemented (`#![forbid(unsafe_code)]` preserved across all production crates):**
  - `pg-domain-ledger/src/minor_units.rs`: `#[repr(transparent)]` `MinorUnits4(i64)` covering exact `NUMERIC(18,4)` (`±99_999_999_999_999.9999`) with checked arithmetic, non-truncating `try_from_decimal`, `try_from_decimal_round_half_up`, and stack `write_fixed_4_ascii` (differential oracle vs `rust_decimal` over 10,000 samples).
  - `pg-domain-ledger/src/template.rs`: `validate_template` skips rounding when `scale <= 4` and accumulates exact `NUMERIC(18,4)` totals in `i64` checked arithmetic with seamless `Decimal` fallback on out-of-range lines or sum overflow.
  - `pg-domain-ledger/src/fold.rs`: added `fold_lines_into` (0 allocs when caller buffer is warm) and single-allocation sorted-insert `fold_lines` for `<= 32` lines with `BTreeMap` fallback for `> 32` lines to preserve `O(n log n)` scaling.
  - `pg-domain-ledger/src/shard.rs` & `pg-crypto/src/fnv.rs`: ASCII byte fast path for `fnv1a32_utf16` with differential oracle against `encode_utf16`.
  - `pg-ledger/src/{poster,projection,accounts}.rs`: streaming `canonical_resolved_hash` into `Sha256` using `SmallVec<[_; 8]>` and exact `serde_json` string-escaping/lexicographic-amount parity (15 allocs / 2,419 B → 1 alloc / 64 B); zero-`HashMap` shard-sequence lookup aligned to sorted `folds` (binary search above 16 folds, matching `RETURNING` rows by key); `SmallVec` unnest arrays with `&'static str` directions in `bump_shards`, `insert_lines`, and `projection::apply_entry_deltas_unchecked`; `SmallVec` daily balance fold with `BTreeMap` fallback above 32 rows; typed `EntryPostedPayload` outbox serialization with stack-encoded UUID; lazy `seen_keys` and `SmallVec` in `accounts::resolve_and_validate_accounts`.
  - `pg-crypto/src/digest.rs`: `timing_safe_string_equal` compares stack `Zeroizing<[u8; 32]>` SHA-256 digests (2 heap allocs → 0, wiped on drop).
  - `pg-http/src/rate_limit.rs`: `FixedWindowLimiter::check` hits existing entries via `get_mut` without cloning `key` or reading `SystemTime` until window rollover while retaining `DashMap` SipHash-1-3 HashDoS safety (1 alloc → 0, 641.50 ns → 56.05 ns).
- **Deterministic allocation-budget CI gates:** Test-only `tests/alloc_budget.rs` binaries in `pg-domain-ledger`, `pg-ledger`, `pg-crypto`, and `pg-http` (delegating `CountingAlloc` to `std::alloc::System`). Live PostgreSQL 18.7 verification: `financial_integrity_pg` 5/5 (seeded), `live_pg` 17/17 (clean), `pg-bench ledger` 25,493 postings across 1/8/16/32 posters with 0 failures and D1–D5 passing (see `testing.benchmarks`).

## Governance and Compliance

> Status: `implemented` · Last verified: 2026-12-19

## 1. Purpose and scope

This part owns the four-eyes approval wrapper and executable governance, the authority model, merchant onboarding and KYB, AML screening/rules/cases, disputes and adjustments, cash-outs, regulatory reporting and filing, incidents, operator cases and confidentiality/tipping-off controls.

It does not own the ledger templates (`03-ledger.md`), the rail engine (`02-engine.md`) or the case-management taxonomy details (`15-case-management.md`); it calls those subsystems inside its transactions.

## 2. Design intent (extracted and synthesized from ./design)

The design defines ten staff roles (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`, plus the merchant roles) and a closed authority catalogue. Every sensitive action goes through one `approval_requests` wrapper with maker ≠ checker, an execution handler and an audit trail.

The four-eyes matrix covers adjustments, cash-outs, commission/velocity changes, sensitive merchant/application fields, AML/velocity rules, AML case release/void, regulatory report submission, join-request decisions, merchant suspension/reinstatement, gateway go-live and admin user authority changes. Emergency suspension may execute immediately and be ratified within 24 h; reinstatement is never emergency.

The design also specifies the onboarding state machine, KYB controls, the seven-layer AML program, declarative AML rules, dispute intake with drafted adjustments, regulatory reporting as configuration, operator cases and strict no-tipping-off rules.

## 3. As-built architecture

### 3.1 Authority model

Authentication resolves a principal (session or API token) in `pg-domain-auth`. A staff session carries a role and a non-empty authority list; `require_authorities` is an OR check and `*` satisfies for staff. The merchant catalogue is closed (`17` authorities plus a v2 token scope catalogue of `7`); unknown strings and `*` are rejected for merchants, implications are applied (`merchant:read`/`merchant:write`, `link:write` → `link:read`/`payment:read`, etc.) and the UI projection is derived, not authoritative. The staff catalogue has 58 canonical keys including the four dedicated Sandbox control authorities (`sandbox:read`, `sandbox:write`, `sandbox:secrets`, `sandbox:global_reset`); Sandbox handlers enforce them per route (Fake Rails account secrets and destructive resets are separated from ordinary reads/writes, with wildcard-only escalation) and the gateway/security system roles receive them in the authority baseline.

`actor_from_request` requires a human user, rejects `SYSTEM_AUTOMATION` as a human actor/checker and marks a checker only with `approval:check`. Checker equality compares UUIDs canonically (upper-case/simple/braced forms are the same checker, malformed values mismatch), staff wildcard `*` satisfies the checker authority check, and the approval action/route requires `approval:write` + `approval:check`; the domain checker role is additionally enforced by the executor. The admin routes declare authorities per policy; the edge/UI duplicates are advisory. Executing `USER`, `MERCHANT` or `ACCESS_ROLE` approvals drops the process MFA-required cache, updates shared auth-context snapshots for the Sandbox mirror, advances `users.sessions_invalid_before`/revokes refresh families (and merchant-status USER/MERCHANT changes invalidate every affected staff/merchant user's sessions and refresh families in the same transaction); suspension/closure/reinstatement never removes the revocation cutoff.

AML reads require `has_confidential_aml_access`: role `COMPLIANCE`/`MLRO`, or `aml:read`/`aml:write`. Reporting submit/acknowledge additionally requires `assert_reporting_authority` (MLRO/COMPLIANCE or the reporting authority list). The approval route also enforces the domain checker role, so `approval:check` alone cannot approve an AML case.

### 3.2 Approval lifecycle and execution

`pg-domain-gov` owns the pure lifecycle; the admin route adapter owns the HTTP envelope and the state machine:

- `propose` creates `PENDING_REVIEW` (some producers may start from a draft);
- `approve` requires a pending/approved request, a different checker, a valid base version, an unexpired request and the domain checker role; it executes the subject and sets `APPROVED` or `EXECUTED`;
- `reject` requires a reason and sets `REJECTED`; a withdrawal (maker, or an authorised `approval:write` officer) sets `WITHDRAWN`; an undecided expired request is closed as `EXPIRED`; the withdrawal authority is enforced at core;
- emergency execution records `EMERGENCY_RATIFICATION`, a deadline and a ratifier; the ratifier does not re-run the execution;
- `extend-emergency` extends once with a second officer; unratified emergency actions escalate and lapse per D7.

`pg_gov_exec::execute_approval_subject` runs inside the checker's transaction and enforces:

1. a checker is present;
2. `SYSTEM_AUTOMATION` (by id or by the canonical e-mail) can never be a checker;
3. maker ≠ checker;
4. the subject type is normalized and the domain checker role is allowed;
5. the subject handler runs; unknown subjects answer `409 NO_EXECUTABLE_SUBJECT`.

The subject mutation, the ledger posting where money moves, the audit row and the approval state change commit together. The dispatcher never invents a checker; a queued adjustment uses the checker recorded on the approval.

**27 executable subject types:**

| Family | Subjects |
| :--- | :--- |
| Commerce | `MERCHANT`, `WALLET`, `APPLICATION`, `POS_TERMINAL`, `USER`, `JOIN_REQUEST`, `BENEFICIAL_OWNER`, `COMMISSION_PROFILE`, `VELOCITY_RULE` |
| Finance/ledger | `ADJUSTMENT`, `AML_CASE`, `OPERATOR_CASE`, `GL_SHARD_REPAIR`, `ROUTE_HEALTH_OVERRIDE` |
| Compliance/reporting | `AML_RULE`, `REPORTING_RULE`, `REPORTING_RULE_SCHEMA_BINDING`, `REGULATORY_REPORT`, `REGULATORY_REPORT_SCHEMA`, `FILING_ADAPTER` |
| Storage | `STORAGE_LEGAL_HOLD` |
| Gateway | `GATEWAY_VERSION` |
| Evolution/settings | `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING`, `CASHOUT_REQUEST` |

Domain checkers (`DOMAIN_CHECKER_ROLES`): adjustment/wallet/shard repair → `FINANCE`; AML case/rule and regulatory report/filing adapter → `MLRO`; reporting rule/schema → `MLRO` or `COMPLIANCE`; user/gateway → `SECURITY_ADMIN`; merchant/join request → `COMPLIANCE`/`MLRO`/`OPERATOR`; legal hold → `SECURITY_ADMIN`/`COMPLIANCE`; operator case → `FINANCE`/`OPERATOR`/`COMPLIANCE`/`SECURITY_ADMIN`.

Commission/velocity creation is special: `POST /commission-profiles` and `POST /velocity-rules` may carry `proposeApproval: true`. The route pre-allocates the row id and proposes `{kind: CREATE, ...}`; the checker inserts the row stamped with `approval_request_id` and writes the `*_CREATED` audit (`catalog_create.rs`). A replayed approval is idempotent; an id owned by another approval is refused.

### 3.3 Evolution governance

`pg-domain-gov::subject_v2` adds policy-as-data approvals: a `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING` or `CASHOUT_REQUEST` approval carries the policy/M-of-N context, field-level detail changes (`diff_json_fields`), and a decision is evaluated with `evaluate_multi_approvals`. The executor (`pg-gov-exec::evolution`) applies the change and audits it; a cash-out approval writes the same `CASHOUT_EXECUTED`/`CASHOUT_REJECTED` vocabulary as the admin process route. The merchant cash-out request creates a `CASHOUT_REQUEST` approval with the cash-out id as `subject_id`, so the staff decision can be a checker rather than the requester.

### 3.4 Detail change log

Admin merchant descriptive edits write `detail_change_logs` directly. Emergency suspension writes status field rows tied to the approval. An approved sensitive merchant patch writes one row per JSON-Patch operation with the checker as actor, the approval id as request id and source `ADMIN`. `DetailChangeService`/`diff_json_fields` implements recursive diffing and optional redaction; coverage is narrower than "every edit" (the actor recorded is the checker, not the maker).

### 3.5 Onboarding and KYB

The join-request state machine is implemented in `admin_writes` and the merchant onboarding routes:

- admin-assisted creation starts in `DRAFT`; submit validates profile/owners/documents, runs onboarding screening, computes the four-eyes decision, refreshes duplicate flags and sets `SUBMITTED`/`IN_REVIEW`/a screening outcome;
- assign moves to `IN_REVIEW`;
- request-info pauses the SLA (`sla_paused_at`, remaining seconds) and sets `INFO_REQUESTED`;
- decide enforces readiness, blocks open confirmed-match cases and either creates a `JOIN_REQUEST` approval or executes inline when four eyes is not required;
- withdraw supersedes a pending approval (`WITHDRAWN`) and records the reason/checklist;
- `JoinRequestExpiryWorker` expires abandoned drafts and overdue reviews, excluding `PENDING_CHECKER` and paused SLAs.

Readiness requires the canonical checklist, required accepted/unexpired documents, active beneficial owners meeting the threshold, owner screening status, a non-blocked screening result and payout details. Duplicate detection compares tax id, registration, phone and e-mail and hashes the payout account, owner national id and document SHA-256. Approval requires every canonical review checklist item; a partial checklist is `409 JOIN_REQUEST_CHECKLIST_INCOMPLETE`.

`join_request.four_eyes_policy` supports `ALWAYS`, `RISK_BASED`, `NEVER`. Risk-based triggers include high risk tier, any screening match, PEP owners, large ownership, high-risk category, previous rejection, duplicate/related flags, payout-owner mismatch and expected volume.

KYB controls implement document expiry, actionable-document rules, duplicate justification, payout-holder comparison, configurable required documents and refresh policy. `KybExpiryWorker` marks expiry, queues 30/7-day notices, suspends after grace and starts periodic revalidations; `KybScanWorker` scans PENDING (and re-scans CLEAN after `KYB_RESCAN_DAYS`) with ClamAV/EICAR, fails closed, quarantines INFECTED and opens a P1 case.

### 3.6 AML program

| Layer | Implementation |
| :--- | :--- |
| L1 onboarding screening | `pg-guard::merchant_screening` on join-request submit; a confirmed sanctions match raises a case and blocks activation; provider error fails closed |
| L2 ongoing screening | `PeriodicScreeningWorker` re-screens active merchants and owners; confirmed match → case + suspend; `FALSE_POSITIVE` suppression supported |
| L3 transaction-time posture | `AttemptGuardPipeline` checks merchant status, velocity, watch-list and AML rules inside attempt creation; a confirmed match or BLOCK creates a terminal blocked attempt |
| L4 transaction monitoring | `AmlMonitoringWorker` runs a daily structuring/anomaly sweep over a lookback window and opens keyed cases; attempts also evaluate rules at initiation |
| L5 case management | `aml_cases` with severity, SLA, reviewer, confidentiality; propose → a different MLRO approves; release/void posts the ledger |
| L6 regulatory reporting | `RegulatoryReportWorker` drafts scheduled returns; evaluator creates DRAFT reports on settlement; schema registry + generator produce validated XML/XLSX/DOCX; filing gate blocks provisional schemas |
| L7 record keeping | Audit rows, rule versions, detail changes and the opt-in retention worker |

The AML rule engine supports `SINGLE_AMOUNT`, `CUMULATIVE_WINDOW`, `STRUCTURING`, `RISK_TIER`, `COUNTERPARTY_COUNTRY`, `RAIL` and `MERCHANT_DIRECT_AMOUNT`, with `HOLD`/`FLAG`/`BLOCK`/`CASE_ONLY`. Severity starts at the rule base and correlates with velocity, tier, volume, open cases, confirmed sanctions and potential PEP. On HOLD the guard records `AML_HOLD_PENDING_CAPTURE`; the escrow is booked only after a verified capture (merchant-direct holds are case-only).

The 24-hour merchant window is read with enum-typed status constants inlined (not a bound text array), so PostgreSQL uses `payment_attempts_aml_merchant_cov_idx` / `payment_attempts_aml_application_cov_idx` as index-only scans. A short per-merchant/application/currency cache (`AML_WINDOW_CACHE_MS`, default 1 s, `0` disables) avoids rerunning the same 24-hour aggregate for every attempt in a burst; the next attempt sees the previous second's additions.

AML case resolution:

- `RELEASE`: requires the verified-capture escrow; posts the release, sets `SUCCEEDED`, clears the hold substatus and commits the slot.
- `REJECT`: posts `AML_VOID` only when an escrow exists; a not-yet-captured hold fails with no posting.
- `ESCALATE`: leaves money in `AML_HOLD`, sets `ESCALATED_STR` and opens a P1 case.
- `HOLD`: freezes the case without moving money.
- `MERCHANT_DIRECT`: never posts.

A confirmed sanctions match in periodic screening auto-drafts an STR (`DRAFT`) through the reporting engine.

**AML detail projection and case-ref search (UAT redesign, 2026-12-23).** The AML case detail selects the pinned hold journal entry with `ref_type::text` (`admin_aml.rs`), avoiding an enum decode failure. The cases list splits `search=AML-<suffix>` (`split_case_ref_search`) and filters by the hyphen-stripped case-id suffix (`push_case_ref_condition`), so the canonical Case B reference `AML-00021565` returns exactly that case and a non-matching suffix returns none; `aml_case_detail_reads_hold_journal_entry_ref_type` and `aml_case_search_by_case_ref_returns_the_case` cover both paths.

### 3.7 Disputes and adjustments

Dispute intake is `POST /admin/disputes`. The route queues an `ADJUSTMENT_EXECUTION`/`DISPUTE_INTAKE` job and answers `202`; the worker transaction:

1. dedupes on `(gateway_id, external_dispute_ref)`;
2. locks the attempt, caps the chargeback to the unrefunded amount;
3. creates the dispute and a `CHARGEBACK` adjustment in `PENDING_REVIEW` plus a `SYSTEM_AUTOMATION` approval;
4. posts the reserve leg for non-`MERCHANT_DIRECT` settlements;
5. writes audit rows.

`ADJUSTMENT` execution supports:

- `REFUND` — three phases (claim, gateway refund, finalize); the claim refuses a non-settled/`AML_HOLD` attempt before the gateway call; the finalizer books the approved reversal, not the engine;
- `CHARGEBACK` — won/lost/insufficient; a non-merchant-direct reserve posts only the reserve→treasury leg on LOST; merchant-direct LOST reverses only commission and WON posts nothing; a LOST above `negativeBalanceCeiling` (posting-currency wallet) is held and opens a case;
- `CORRECTION`/`MANUAL_DEBIT`/`CASHOUT_SUBTRACTION`/`MANUAL_CREDIT` — use their ledger templates; a rejected adjustment releases an existing reserve once and is idempotent.

Refunds are capped to the unrefunded settled amount and idempotent on the adjustment id. The template follows the attempt ownership mode (see `03-ledger.md` §3.3).

### 3.8 Cash-outs

A merchant creates a `CashoutRequest` (PENDING) with a destination snapshot and a `CASHOUT_REQUEST` approval. The admin `POST /cashouts/:id/process` and the approval executor both converge on the same state machine:

- unresolved AML cases in `OPEN`, `IN_REVIEW`, `PENDING_CHECKER`, `FROZEN`, `ESCALATED_STR` block a payout;
- the wallet debit is serialized by the advisory lock and pre-locked shards;
- commission netting may occur before the payout (`net_commission_before_cashout`, `netting_at_cashout_enabled`);
- success posts `CASHOUT` (`Dr MERCHANT_WALLET` / `Cr TREASURY`), writes `CASHOUT_EXECUTED` and sets `COMPLETE`/`SUBTRACTED`;
- rejection writes `CASHOUT_REJECTED` and sets `REJECTED`;
- a replayed payout of a terminal cash-out is an idempotent skip; another terminal state is a conflict.

The reviewer is by construction a different user from the merchant requester.

### 3.9 Regulatory reporting and filing

Reporting is format-aware:

- a canonical encrypted JSON payload plus zero or more outputs: XML validated against a compiled XSD, XLSX generated from a declarative workbook/template, DOCX narrative;
- a `RegulatoryReportSchema` registry and per-(authority, report type, report code, format) default bindings; a rule can pin a schema per format;
- schema lifecycle `DRAFT → PROVISIONAL → PENDING_APPROVAL → CONFIRMED → SUPERSEDED → ARCHIVED`, promoted by a `REGULATORY_REPORT_SCHEMA` approval.

`ReportingRuleEvaluator` evaluates a settled attempt against effective rules and creates DRAFT reports with `reportCode` and `requiredOutputFormats`; `RegulatoryReportWorker` drafts scheduled returns (PSP-M monthly, AML-Q quarterly, AML-A annual, LTR business-day batch) per closed `Africa/Tripoli` period. Aggregates filter `payment_attempts.env = 'LIVE'`, so Sandbox traffic cannot enter a filing.

Output generation:

- XML: compile the uploaded XSD into a safe AST, walk `xs:sequence`, apply mapping/transform, escape values, validate cardinality/types/facets/enums and cross-field assertions;
- XLSX: load an uploaded workbook or generate the declared workbook server-side, fill rows/totals/narrative, guard formula injection, validate required columns/totals/sections;
- encrypt and hash every output (revision, schema version, validation status `NOT_GENERATED`/`PROVISIONAL_SCHEMA`/`VALIDATED`/`INVALID`).

Submission enforces `pg_compliance::gate`: the report must be `APPROVED`, every required output current/`VALIDATED` with a matching payload hash, and the schema `CONFIRMED`. `PROVISIONAL_SCHEMA`/`INVALID`/missing outputs block filing (`REPORT_SCHEMA_NOT_CONFIRMED`). The seven baseline schemas and five baseline return kinds (STR, LTR, PSP-M, AML-Q, AML-A) are provisional because no FIU XSD/CBL workbook is committed.

KYB document detail (`GET /internal/admin/kyb-documents/:id`, `admin_operations/onboarding.rs::kyb_detail`) returns `duplicateMatches`, the same SHA-256 under other merchants (newest 20, with merchant and join-request status). The duplicate counts are derived from that list. It also returns `openRevalidations` (`OPEN` only), `openJoinRequest` (the linked request when open, otherwise the merchant's newest `SUBMITTED`/`IN_REVIEW`/`INFO_REQUESTED`/`PENDING_CHECKER` one), `canRequestReplacement` (an open join request exists) and `canRequestRevalidation` (merchant `ACTIVE`, document not `UPLOADED`, no open join request, no open revalidation). `readiness` is `null` on this route; the join-request detail carries it. The KYB content route decodes `size_bytes` (`INTEGER`) as `int8` and a nullable `join_request_id`.

The baseline schemas and their default bindings are created lazily by `ensure_baseline_reporting_schemas` (`routes/admin_writes/aml.rs`) on the first `GET /aml/report-schemas`, `GET /aml/report-schema-defaults` or output generation. The Reporting Studio issues the two reads in parallel, so seeding runs in one transaction under a PostgreSQL advisory lock, and the schema insert absorbs a conflict on either unique index (`seed_key` or `(authority, schema_code, version)`). Before 2026-12-03 the losing first-use call answered `500`.

External filing adapters are encrypted, maker-checker configured and transport-tested; a filing creates a `PENDING` submission before dispatch, records the authority reference and reconciles the result. Manual filing records the evidence without an adapter.

### 3.10 Incidents and operator cases

Incidents have a state machine, timeline, responders, actions, links and communications; an INC report can be generated. Operator cases are type-aware (see `15-case-management.md`): a payment case can `MARK_SUCCEEDED`/`MARK_FAILED`/`CLOSE_CASE`; an operational case only acknowledges/closes with a resolution code. `POST /operator-cases/:id/resolve` proposes `OPERATOR_CASE`; `acknowledge` is single-actor triage. Source-cleared monitor/route/statement/report cases resolve with a system event; a recurrence opens a new case. Bulk inquiry schedules a `GatewayInquirySchedule` after eligibility checks; the poll worker owns execution.

### 3.11 Confidentiality and tipping-off

`pg-domain-comms::tipping_off` rejects non-`INTERNAL` templates whose subject/body references AML variables, classifies confidential cases and redacts AML-like payload keys for non-INTERNAL classes. The notification worker calls the guard before delivery; a refused template is a delivery failure, not a sent message. `template_store` validates operator templates for empty body, variable allow-list and the same tipping-off rule.

AML reads are gated by `has_confidential_aml_access` on every `/admin/aml/*` route; reporting actions additionally require the reporting authority. Support cannot read confidential AML data.

## 3.x Provider classification and governance (2026-12-17)

Provider classification (`provider_source`/`provider_environment`) is immutable on a gateway and enforced by schema-51 triggers and the shared `pg-provider-policy` matrix; creating a forbidden class is rejected at the core API (`400 PROVIDER_POLICY_VIOLATION`) rather than via an approval, and changing classification requires a new integration row. The testing-server designation is a deployment/signed-attestation control (production refused), not an approval subject. Platform setting/provider-policy questions recorded in the deferred/known-gap list remain unchanged.

### 3.x Session invalidation, maker-checker and flow-guard remediation (2026-12-17)

- Merchant suspension/closure/session/role changes and executed `USER`/`ACCESS_ROLE` approvals revoke refresh token families and advance `sessions_invalid_before` inside the same governance transaction; refresh-token rotation binds an optional device hash (mismatch revokes the family), replay of a rotated token revokes all the user's refresh families and cuts off older access tokens, and `logout all sessions`/password reset revoke older families while preserving the replacement session.
- The route resolver used by `pg-guard`/`pg-gov-exec` is shared (credential policy/owner binding, route health/canary, commission hierarchy with effective windows and currency), with contract tests against the core checkout resolver. Effective-dated settings readers now filter on `effective_from`/`effective_to` in worker and governance paths.
- Approval subject context, one-open-per-record (`approval_requests_one_open_subject_idx`), canonical UUID checker comparison and wildcard checker authority are enforced with tests; `SYSTEM_AUTOMATION` remains unable to check.

## 4. Contracts and invariants

1. Maker and checker are different users; the database enforces this on insert/update and the application re-checks.
2. `SYSTEM_AUTOMATION` can be a maker but never a checker, ratifier or human actor.
3. An approval executes only from a decidable state, unexpired and with a matching base version; otherwise `APPROVAL_NOT_PENDING`/`BASE_VERSION_MISMATCH`. A record can have only one open (`DRAFT`/`PENDING_REVIEW`/`APPROVED`) approval: the partial unique index `approval_requests_one_open_subject_idx` enforces it at the database, `create_approval_on` returns `409 APPROVAL_ALREADY_PENDING`, and successful `USER` execution expires any other open request for the same account. A repeated staff PATCH that proposes the current values is refused as `USER_NO_CHANGES` rather than queued.
4. A rejection requires a reason and never executes.
5. An approved subject executes atomically with its state change and ledger posting where money moves.
6. AML release/void is the only writer for an `AML_HOLD` attempt; expiry/cancel exclude held attempts.
7. A chargeback requires a finance checker; an unknown outcome or a ceiling breach is held, not posted.
8. A refund cannot exceed the unrefunded settled amount and is idempotent on the adjustment id.
9. `PROVISIONAL` reporting schemas can create internal drafts but never file.
10. Non-`INTERNAL` notifications cannot reference AML variables.
11. AML data is restricted to confidential roles at `/aml/*`; support cannot read it.
12. A cash-out is never paid while an AML case is open/reviewing/frozen/escalated.

## 5. Data / API / config / deployment surface

### Schema

- `approval_requests`, `detail_change_logs`, `audit_log`, `operator_cases`, `operator_case_events/links`.
- `join_requests`, `kyb_documents`, `kyb_revalidations`, `beneficial_owners`.
- `aml_screenings`, `aml_screening_matches`, `aml_rules`, `aml_cases`, `aml_case_evidence`.
- `disputes`, `dispute_attachments`, `adjustments`, `cashout_requests`.
- `reporting_rules`, `regulatory_reports`, `regulatory_report_schemas`, `regulatory_report_outputs`, `regulatory_schema_default_bindings`, `regulatory_rule_schema_bindings`, `external_filing_adapters`, `external_submissions`.
- `incidents`, `incident_*`, `platform_settings`, `worker_controls`, `feature_flags`, `config_definition_overrides`.

### Admin routes (representative)

- Approvals: `GET /approvals`, `/summary`, `/export`, `/:id`; `POST /:id/{approve,reject,extend-emergency,withdraw}`.
- Onboarding/KYB: `/join-requests/**`, `/kyb-documents/**`, `/merchants/:id/{beneficial-owners,revalidations}`.
- AML: `/aml/screenings`, `/matches/:id/disposition`, `/cases` + evidence + propose, `/rules`, `/reporting-rules` + bindings, `/report-schemas` + compile/simulate/template/workbook/promote, `/reports` + payload/outputs/request-approval/submit/acknowledge/file, `/filing-adapters`, defaults/context catalog.
- Incidents: `/incidents` + transition/timeline/responders/actions/links/communications/report.
- Money/cases: `/adjustments`, `/cashouts/:id/process`, `/disputes`, `/operator-cases/:id/{acknowledge,resolve}`, `/gateway-inquiries/**`, `/merchants/:id/{propose-edit,suspend,reinstate,close}`, `/pending-changes`, `/detail-changes`.

### Settings and environment

`join_request.four_eyes_policy`, `onboarding.required_documents`, `kyb.refresh_policy`, `screening.watchlist`, `screening.fail_closed`, `SELF_PAYMENT_POLICY`, `calendar.holidays`, `route_health.policy`, the reporting/filing settings and the Evolution worker/flag/policy rows. `AUDIT_DATABASE_URL` controls audit mirroring; `KYB_SCANNER_MODE`/`KYB_CLAMD_ADDRESS` control scanning; `AML_MONITORING_*` controls the daily sweep.

## 6. Operational usage

### Apply a sensitive change

1. Maker proposes (`POST /adjustments`, `/merchants/:id/propose-edit`, a commission/velocity create with `proposeApproval`, etc.).
2. A different staff user with the domain checker role opens `/approvals/:id` and approves or rejects with a reason.
3. Execution commits the subject, ledger and audit; the case/source is released on rejection or expiry.
4. For emergency suspension, execute and record ratification within the window; extend once if justified.

### Onboard a merchant

Create/assist → collect profile/owners/KYB → submit → screening → checklist → decide (approval when four eyes is required) → merchant ACTIVE/KYB VERIFIED. A blocked screening or incomplete checklist blocks approval.

### Investigate AML

The screening queue gives potential matches; a disposition is audited. A confirmed match raises a case and, where applicable, suspends the merchant. Release requires the captured escrow; escalate opens a P1 case and auto-drafts an STR.

### Prepare a regulatory return

The worker drafts the report and outputs. Review the payload/narrative, generate outputs, promote the schema only when the authority contract is confirmed, request approval, then file through the adapter or record a manual submission.

## 7. Status and deviations

### Implemented

- 27 executable subjects, domain checker roles and atomic execution.
- Multi-signature/Evolution approvals, platform settings, worker/flag/config changes and cash-out approvals.
- Onboarding, KYB lifecycle/scanning and the four-eyes decision.
- Screening, AML rules, daily monitoring, case resolution and hold escrow.
- Dispute intake, chargeback/fee corrections and cash-out safeguards.
- Format-aware reporting with XML/XLSX/DOCX outputs, schema promotions and a filing gate; strict regulatory/AML parsing.
- Incidents, operator cases, inquiry schedules and source-cleared resolution.
- Confidential AML access and tipping-off guards.
- Canonical UUID maker-checker comparison, wildcard staff authority, explicit withdraw authority and immediate session/refresh-family cut-off on user/merchant/role approval execution.
- Shared route-resolver contract in `pg-guard`/`pg-gov-exec` and effective-dated settings reads.

### Partial

- **Filing contracts.** The seven baseline schemas and four returns are provisional; no FIU XSD/CBL workbook is committed.
- **Merchant-direct AML hold.** Case-only; no escrow to release.
- **Detail change coverage.** Sensitive edits are logged; not every edit carries source/request/IP.
- **Tipping-off.** Template/payload scoped, not a free-text DLP engine.

### Missing / deferred

- FIU-confirmed schemas/workbooks and production filing credentials.
- Live external filing certification per authority.
- A generic scan of operator free text for tipping-off.

### Known risks

- A direct commission/velocity create bypasses the approval queue; the UI must steer to `proposeApproval`.
- An approval of a subject whose business state changed may execute against a stale base version; base-version checks cover the supported subjects.
- Reporting aggregates are LIVE-only; a mislabelled plane would distort a return (the plane fence is the compensating control).

## 8. Verification and tests

- `pg-domain-gov` unit/golden tests — lifecycle, maker/checker, subject catalogue, multi-sig, detail diff.
- `pg-gov-exec` tests — every subject family, domain checker roles, cash-out netting against PostgreSQL, gateway gates.
- `pg-guard` golden screening tests — Arabic normalisation, match classification, suppressions.
- `pg-workers` tests — AML monitoring, KYB scan/expiry, regulatory drafts, deadline/expiry housekeeping.
- `bins/core-rs/tests/evolution_e2e.rs` — worker/flag/config/setting/cash-out approvals end to end.
- `crates/pg-workers/tests/{worker_remediation,db_workers}.rs` and `bins/core-rs/tests/worker_remediation.rs` — strict statement/MT940/CAMT.053, reconciliation/chargeback/settlement follow-ups and effective-dated settings against PostgreSQL.
- `crates/pg-guard/tests/resolver_contract.rs` — route-resolver contract checks with core checkout.
- Campaign verification (2026-12-17 closure): `pg-gov-exec` and `pg-guard` tests pass; core `admin_operations` approval-action tests pass; final fresh-PG18 + Redis workspace suite results are recorded in `project-design/TRACKER.md`. Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` Part IX.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §15–§20.
- `design/10-fixes/_0001_operator_cases.md`.
- `design/11-automation/declarative_regulatory_reporting_engine_final_design.md`.

### Code paths

- `backend-rs/crates/pg-domain-gov/src/{approval,subject,subject_v2,states}.rs`
- `backend-rs/crates/pg-gov-exec/src/{commerce,catalog_create,finance,compliance,evolution,gateway,storage}.rs`
- `backend-rs/crates/pg-guard/src/{screening,merchant_screening,aml,velocity}.rs`
- `backend-rs/crates/pg-compliance/src/**`, `pg-office/src/**`
- `backend-rs/crates/pg-domain-comms/src/{tipping_off,template_store}.rs`
- `backend-rs/bins/core-rs/src/routes/{admin_writes/**,admin_aml/**,admin_operations/**,merchant/**}`

### Generated appendices

- `project-design/appendices/{schema-catalog,migration-catalog,api-route-matrix,test-inventory}.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): `pg-gov-exec` chargeback execution now enforces the cumulative refund+chargeback refundable cap, nets prior commission reversals proportionally, advances `DISPUTED` attempts to `PARTIALLY_REFUNDED`/`REFUNDED` and emits `attempt.transitioned` (chargeback) plus `payment.reversed`; refund finalization transitions a first full refund from `SUCCEEDED` to `REFUNDED`.

- 2026-12-17: provider classification immutability/policy enforcement in schema 51 and shared `pg-provider-policy`; testing-server designation is deployment attestation (production forbidden), not an approval subject.
- 2026-12-18 (round-3 remediation): login/MFA/scope throttles fail closed when the configured shared auth-state store is unavailable; session idle and 90-day absolute lifetimes and MFA-required state without a process cache are enforced; Fake Rails lifecycle events/currency isolation/observability gauges and signed backup manifests are covered in their owning parts.
- 2026-12-17 (audit remediation): canonical UUID checker comparison, wildcard staff authority, explicit approval withdraw authority, session/refresh-family cut-off on user/merchant/role changes and approval execution, refresh-family device binding/reuse revocation, shared route-resolver contract in `pg-guard`/`pg-gov-exec`, effective-dated settings readers and strict statement parsing; `DISPUTED` transitions no longer emit payment events and `PARTIALLY_REFUNDED` maps to `payment.refunded`.

- 2026-12-14 — v3opt 15: `pg-gov-exec` governance lifecycle notifications ensure the six rows (3 codes × IN_APP/EMAIL, EN) with one `jsonb_to_recordset` insert on the caller's connection before queueing, instead of one insert per row. The conflict clause is unchanged, and a failure still rolls back or retries with the caller's transaction.
- 2026-12-14 — v3opt 14: the admin merchant lifecycle (six rows: 3 codes × IN_APP/EMAIL, EN) and KYB (twenty rows) notification helpers share an `ensure_templates` batch that inserts all rows with one `jsonb_to_recordset` statement on the caller's connection (`ON CONFLICT DO NOTHING` unchanged). The swallow-and-return behaviour on a seeding failure is preserved.
- 2026-12-14 — v3opt 13: merchant KYB notifications ensure the twenty code-owned templates (five codes × IN_APP/EMAIL × EN/AR) with one pooled connection and one `jsonb_to_recordset` statement (`ON CONFLICT DO NOTHING` unchanged) before recipient reads; the connection is released before the merchant/user lookups, so no pool lease is held during them.
- 2026-12-14 — v3opt 11: `ensure_baseline_reporting_schemas` collects the resolved default bindings and inserts them with one `jsonb_to_recordset` statement (`ON CONFLICT ... DO NOTHING` unchanged) instead of one insert per seed. Schema inserts, hash computation and the transaction-scoped advisory lock are unchanged; a binding failure still rolls the whole transaction back.
- 2026-11-03: Initial canonical governance part written against the TypeScript tree.
- 2026-12-10: Added `ACCESS_ROLE` (`28` executable approval subjects in `SECURITY`) and fixed RBAC-only `USER` approvals in `pg-gov-exec::commerce` (`roleIds` / `directAuthorities` / `deniedAuthorities` execute cleanly without requiring legacy column updates, enforce self-change check before RBAC writes, and record RBAC before/after audit snapshots).
- 2026-12-02: Rewritten for the Rust implementation: 27 executable subjects including Evolution/platform-setting/cash-out, domain checker roles, daily AML monitoring, format-aware reporting/filing, incidents and the tipping-off guard. Retired the stale "missing APPLICATION/CASHOUT_REQUEST/PLATFORM_SETTING handlers" and "no daily monitoring" claims.
- 2026-12-06: fixed the AML `STRUCTURING` window query. The amount-band predicate used `QueryBuilder::separated(" OR ")`, which inserts the separator before every bind and produced `... >= OR $n OR ...` (PostgreSQL syntax error, HTTP 500 on every payment while a structuring rule was active). `push_amount_band_predicates` now builds one parenthesized `(amount >= $n AND amount < $m)` operand per band and joins them manually; a regression test asserts the SQL. Guard server errors now log SQLSTATE/constraint and the checkout route logs guard refusals with status/code/SQLSTATE, so the next database-side guard failure is diagnosable without turning on debug logging.

- 2026-12-06: reduced AML window CPU. Inlined the fixed active-status set as enum literals (a bound `text[]` parameter made PostgreSQL choose a generic plan and ignore the status index), added covering AML indexes, and added the configurable 1 s per-merchant window cache. On the test server the window read dropped from ~323 calls/43 s to ~78 calls/8.3 s; the trade-off is at most one second of window lag and is configurable.

## Campaign v2 (2026-12-08)

- Velocity windows use one `UNION ALL` aggregate for all matching rules (4-7 scans/round trips per
  initiate reduced to one; a single rule keeps the original query). Predicates and Decimal sums are
  unchanged; `AmlEvaluationContext.window_stats` is an `Arc` (no per-initiate amount-vector copy).
- 2026-12-23 (UAT redesign / R8): AML detail `ref_type::text` and case-ref search fixes; renamed resolver test to `resolver_contract.rs`.

## Background Workers and Outboxes

> Status: `implemented` · Last verified: 2026-12-29

## Checkout window lifecycle

ExpirySweeper claims due checkout closures with row locks and SKIP LOCKED. Only open OTP_PULL attempts in AWAITING_CUSTOMER before the point of no return qualify. AML holds and voids are excluded. The last registered window closing starts a 30-second grace period. A new view clears the deadline. Closed view keys prevent late opens or duplicate closes from resetting the deadline. After 32 closes the session timeout takes over. The worker commits cancellation, slot release, transition outbox and ATTEMPT_ABANDONED audit together.

## 1. Purpose and scope

This part owns the background loops that drain durable work in `core-rs`: attempt expiry/polling, inbound inbox, notification delivery, ledger checkpoint/invariant/scaling, onboarding/KYB lifecycle, screening, regulatory drafts, webhooks, retention, partition maintenance, statement schedules, consistency audit, object-storage maintenance, platform monitoring and the durable background-job queue. It also documents the runtime, worker controls, policy registry and health contract.

It does not own the business logic a worker invokes (engine, ledger, governance, communications). Those are documented in their own parts.

## 2. Design intent (extracted and synthesized from ./design)

The design requires stateless workers using PostgreSQL as the durable timer/queue:

- attempts are selected with `FOR UPDATE SKIP LOCKED`; an expiring attempt is asked (`inquire`) before it expires when the route supports inquiry;
- inbound events are inbox-first and deduplicated;
- terminal transitions are applied at most once and the ledger invariant is checked continuously;
- reconciliation and dispute/adjustment execution use a durable queue with leases/backoff/crash recovery;
- retention removes evidence without moving a balance;
- the transactional outbox projects read models and ships audit rows to a dedicated audit database with a hash chain;
- singleton work is leader-elected so a fleet never duplicates it.

The Rust runtime implements those rules and adds runtime `worker_controls`, a policy registry, a partitioned inbound v2 queue, merchant event/webhook fan-out and a platform monitor.

## 3. As-built architecture

### 3.1 Worker runtime

`bins/core-rs/src/worker_runtime.rs` starts after the HTTP listener is bound. It:

- runs workers on a dedicated Tokio runtime (`WORKER_RUNTIME_THREADS`, default 2) so a slow tick never delays an HTTP request;
- runs one tick at a time per worker, with ±10% jitter per tick and a startup jitter;
- honours `WORKER_DISABLED` before registration (a disabled worker does not run and does not appear in `/health.workers`), accepting the TypeScript class name and the short alias;
- reports a health snapshot (`running`, `leader`, interval, ticks, failures, consecutive failures, last success/error, duration, processed, backlog) to `WorkerRegistry`;
- stops every worker during graceful shutdown.

Singleton workers acquire `pgw:worker:<ClassName>` through `PgLeaderElection` on the session-safe leader connection, re-proving the backend PID and `pg_locks` row on every tick; a lost lock fails the tick closed. Non-singletons use `SKIP LOCKED` claims and durable leases where a handler runs outside the claim transaction.

The boot gate (`assert_background_job_queue_drainable`) refuses to start without a queue drain because statement upload and dispute intake answer `202`.

### 3.2 Dynamic worker controls and policy registry

`worker_controls` is read on every tick (or the runtime refresh interval) and may change:

- `enabled` — a worker can be switched off at runtime;
- `interval_ms` — cadence override;
- `batch_size`, `concurrency`, `dry_run`;
- `paused_until` — a temporary pause;
- `version` — optimistic control.

Pre-rename slugs are mapped to the runtime worker by `WORKER_DISABLE_ALIASES`; a control row that names an old slug still applies. The admin route `GET/PUT /internal/admin/workers/v1[/:name]` edits the same rows behind an approval (`WORKER_CONTROL`).

`PolicyRegistry` loads `retry_policies`, `sla_policies`, `jurisdictions` and `business_calendar` once at start and refreshes on a 60 s TTL. Workers that own retry/schedule/calendar knobs (merchant webhook, inbox/outbox, deadlines, reporting) consult it; a missing table keeps the seeded defaults and a database error is visible in the log.

### 3.3 Worker inventory

The runtime registers up to **29 worker classes** (17 base + 7 compliance + 5 lifecycle). The exact set depends on flags and optional adapters.

| Worker | Default cadence | Claim/lock | Behaviour |
| :--- | :--- | :--- | :--- |
| `OutboxRelayWorker` | 250 ms idle → 2 s | `FOR UPDATE SKIP LOCKED`, batch ack | Projects `attempt.transitioned` read models, fans merchant topics out to `merchant_webhook_deliveries`, parks poison events after max attempts, prunes processed rows |
| `AuditShipperWorker` | 500 ms → 5 s | lease claim | Bulk-appends `audit_outbox` to the dedicated audit DB hash chain (`audit_chain_head`), marks shipped, prunes |
| `ExpirySweeper` | poll interval (5 s) | `SKIP LOCKED`, batch | Inquires inquiry-capable routes; expires only when no money may have moved (`point_of_no_return` with `AUTHORIZING`/`VERIFYING` becomes `UNKNOWN`); releases the slot on terminal failure/expiry |
| `Poll` | poll interval | `SKIP LOCKED`, batch | Reconciles inquiry schedules, applies route backoff, resolves `UNKNOWN`/`VERIFYING`, terminal writes once |
| `InboundInbox` | poll interval | `SKIP LOCKED` + durable lease | Drains legacy `inbound_events` and v2 `inbound_events_v2` when `async_inbound_v2` is on; retries only transient errors; opens a case on terminal failure |
| `LedgerInvariant` | 60 s | singleton | O(shards) system equation; one P1 `ledger.invariant` case on drift |
| `LedgerCheckpoint` | configured | singleton | Per-shard capture with the gapless/parity proof; retries failures; hourly sweep audit |
| `LedgerShardScaler` | configured | singleton | Samples shard line rates and widens hot accounts (dry run optional) |
| `JoinRequestExpiryWorker` | poll interval | `SKIP LOCKED`, per-batch transaction | Expires abandoned drafts/overdue reviews, excluding `PENDING_CHECKER` and paused SLAs; audits and notifies |
| `RetentionWorker` | hourly, enabled only when opted in | bounded per table | Purges expired operational evidence (`gateway_wire_logs`, notifications, inbound, step logs, audit/detail logs, terminal attempts); never the ledger |
| `JournalPartitionWorker` | 6 h | singleton | Ensures next monthly `journal_lines` partitions exist via the security-definer function; raises partition cases |
| `ExpiryHousekeepingWorker` | 15 min | singleton | Closes undecided approvals, revokes invitations, expires links, purges MFA/revocations, scrubs sealed secrets |
| `StatementScheduleWorker` | 5 min | singleton | Keyed missing-statement cases per missed slot, auto-resolved when the statement arrives |
| `ConsistencyAuditWorker` | 1 h | singleton | Reports (repairs only behind `CONSISTENCY_AUDIT_REPAIR`) payment-link slot counter drift |
| `ObjectStorageMaintenance` | configured | singleton per plane | Scrubs/quarantines/retention/GC/legal-hold/rewrap; the orphan blob sweep is disabled when planes share a vault |
| `GatewayHealth` | configured | singleton | Passive health buckets and canary; read-only credential/base-URL probes; expiring overrides |
| `PlatformMonitor` | 60 s | singleton | Keyed platform cases for worker/queue/checkpoint/backup/cert/redis/storage/stale-unknown/refund conditions |
| `PeriodicScreeningWorker` | 24 h rescreen | `SKIP LOCKED` + merchant row lock | Re-screens active merchants/owners; confirmed match → case + suspend |
| `KybExpiryWorker` | 6 h | bounded passes | Expiry, 30/7-day notices, grace suspension, revalidations |
| `KybScanWorker` | 60 s | `SKIP LOCKED` + 5 min lease | ClamAV/EICAR scan, fail closed, quarantine INFECTED |
| `RegulatoryReportWorker` | 1 h | singleton | Drafts scheduled returns/batches and generates required outputs (DRAFT only) |
| `AuditChainAnchorWorker` | 24 h | singleton | Verifies the audit chain since the last anchor and stores a signed anchor (dedicated audit DB only) |
| `CommissionNettingWorker` | daily 00:30 Africa/Tripoli | singleton | Nets merchant-direct commission receivable against the wallet; dry run by default |
| `AmlMonitoringWorker` | daily | singleton | Structuring/anomaly sweep over a lookback window; keyed cases |
| `OutboxNotificationWorker` | poll interval | `SKIP LOCKED` | Drains `notifications`: template/tipping-off guard, redaction, SMTP/SMS/webhook, retries |
| `BackgroundJobWorker` | 2 s | `SKIP LOCKED` claim + lease | Drains `RECONCILIATION_RUN`, `ADJUSTMENT_EXECUTION` (incl. `DISPUTE_INTAKE`) and `REFUND_INQUIRY` |
| `ExpiryNoticeWorker` | hourly | singleton | Token/credential expiry notices, credential re-verification, credential-set deactivation |
| `DeadlineWorker` | 5 min | singleton | Operator/AML/join/dispute/cash-out/emergency SLAs with exactly-once `deadline_stages` |
| `MerchantWebhookWorker` | 2 s | `SKIP LOCKED` + 2 min lease | Signs and delivers merchant webhooks, backs off, parks, disables after sustained failure |

The `PlatformMonitor` additionally registers certificate, backup-daemon, communication, object-storage and KYB-backlog checks from `worker_ports::monitoring`; a check that fails three times raises `platform.monitor_check_failed:<id>`. Standard checks include `worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, `kyb_scan_backlog`, `journal_default_rows`, `cert_expiry`, `redis_unreachable`, `stale_unknown` and `refund_unscheduled`.

### 3.4 Expiry and poll

`ExpirySweeperWorker` selects attempts in `CREATED`, `INITIATING`, `AWAITING_CUSTOMER`, `AUTHORIZING` or `VERIFYING` at capture grace, excluding `AML_HOLD` and `AML_VOID`. Before grace, local OTP waits (`OTP_PULL` or `SHOW_OTP_FORM` in the first three states) expire directly at the stored provider session deadline, capped at 20 minutes for OTP_PULL. The conditional write rechecks eligibility so a concurrent confirmation retains its slot. Browser exit has no authority to cancel. At capture grace the worker asks the gateway first when the route supports inquiry:

- a definitive terminal outcome is applied with a conditional update in the same transaction as the slot/terminal state write;
- an inquiry error moves the attempt to `UNKNOWN` with a 60 s next check;
- no definitive answer with money possibly moved (`point_of_no_return` and `AUTHORIZING`/`VERIFYING`) holds `UNKNOWN`/`next_check_at=now`, keeps the slot and writes `ATTEMPT_EXPIRY_HELD_UNKNOWN`;
- otherwise it expires with one conditional statement repeating the whole rule (`terminal_at IS NULL AND status = observed AND NOT (point_of_no_return AND status IN ('AUTHORIZING','VERIFYING'))`), releases the slot, writes the terminal transition/outbox and audits atomically.

`PollWorker` selects due `next_check_at` rows including `UNKNOWN`, reconciles persisted inquiry schedules, applies backoff `[5,15,30,60,120,300]` s within a 900 s default window, applies terminal states with conditional writes (atomic with terminal transition/outbox/slot release), and releases the slot on `FAILED`/`CANCELLED`/`EXPIRED`. A route `stopOnStates` match completes the schedule. Effective-dated retry/SLA/calendar settings are filtered by `effective_from`/`effective_to`.

### 3.5 Inbound inbox and webhook delivery

`InboundInboxWorker` drains both queues:

- legacy `inbound_events` with a durable `claimed_at`/`claimed_by` lease (120 s) and conditional result writes;
- v2 `inbound_events_v2` (partitioned) with the `inbound_event_dedupe` registry, a durable claim/lease, per-tick dynamic feature-flag evaluation (not frozen at boot), signature/evidence updates on the v2 table, and retry backoff; a failed processing attempt releases the claim/lease so a gateway retry is not silently swallowed as a duplicate. Only transient errors retry (connection/timeout/lock/resource SQLSTATEs and our own 502/503/504); a deterministic 4xx/failed verification is `SKIPPED`. A terminal failure opens an `UNKNOWN` case with a 4 h SLA. The checkout route remains the synchronous producer; a transient route failure answers `503 Retry-After` and leaves the row for this worker, so a database blip cannot drop a "payment succeeded" webhook. The ingress route always evaluates the `async_inbound_v2` feature flag; the `x-pg-ack-mode: async` header cannot override a disabled flag.

`MerchantWebhookWorker` delivers rows created by the outbox fan-out:

- one `merchant_webhook_deliveries` row per `(endpoint, event)`; the unique key makes replay idempotent;
- one `webhook_delivery_attempts` row per try (request id, status, error), readable from the portal;
- Standard Webhooks signing, HTTPS-only egress with pinned DNS, exponential backoff with jitter, park after the configured attempts, disable an endpoint after sustained failure and notify the merchant.

### 3.6 Notification delivery

`OutboxNotificationWorker` drains `notifications`, not `outbox_events`. Per row it finds the template by code/channel/language, treats missing/tipping-off templates as a delivery failure, redacts AML payload keys for non-INTERNAL classes, renders subject/body, sends through the configured transport, and marks `SENT`/`DELIVERED` or re-queues with exponential backoff (8 attempts). `IN_APP` is delivered by the row itself. The v46 transport supports SMTP e-mail and the signed SMS webhook; codes are sealed at rest and opened only at send time. The rendered body of an `INTERNAL` template is never logged.

### 3.7 Ledger, checkpoint and scaling workers

`LedgerInvariantWorker` runs the shard equation every 60 s and opens one P1 `ledger.invariant` case on drift. `LedgerCheckpointWorker` captures shards with the most pending lines or an aged pending line; a failed proof records the failure and opens `ledger.shard:<account>:<shard>`. `LedgerShardScalerWorker` samples `line_seq`, computes per-shard lines/s, and widens hot accounts through `apply_shard_width`; see `03-ledger.md` §3.5–3.10 for the proofs and thresholds.

`rm_ledger_daily_balances` is **not** projected by the outbox relay: every posting and commission-netting transaction updates it inline. A second outbox projector would count every entry twice; `core-rs ledger rebuild-daily-balances` is the repair path.

### 3.8 Onboarding, screening, KYB and retention

- `JoinRequestExpiryWorker` expires abandoned drafts and overdue reviews; it excludes `PENDING_CHECKER` and paused SLAs, writes per-request audits and queues neutral merchant notices.
- `PeriodicScreeningWorker` refreshes watch-list versions, screens the merchant and active owners, applies owner statuses, raises one case for a confirmed match and suspends an active merchant. A potential match stays in the screening queue. Suppressions can mark `FALSE_POSITIVE`.
- `KybExpiryWorker` performs five bounded passes: mark expired documents, queue 30/7-day notices, suspend after grace, start periodic revalidations, expire overdue revalidations.
- `KybScanWorker` scans PENDING and re-scans CLEAN documents after `KYB_RESCAN_DAYS`; a scanner error keeps PENDING with backoff, an INFECTED verdict quarantines (`REJECTED`, P1 case, audit, notice), and a failed re-scan never downgrades a CLEAN document.
- `RetentionWorker` is opt-in and bounded per table. It purges notifications, inbound events, step logs, audit/detail logs, terminal attempts and dependents, and expired `gateway_wire_logs`; it never purges `journal_entries`/`journal_lines` or legal-hold objects.

### 3.9 Background job queue

`BackgroundJobWorker` is the durable queue:

- claims `QUEUED` jobs with `available_at <= now` and marks them `RUNNING` with a lease/owner in one transaction; every transition is fenced by the lease owner so a stale worker cannot overwrite a recovered/reclaimed job, and a retry increments `attempts`;
- recovers expired leases (default 300 s);
- retries with exponential backoff (30 s base, 30 min cap) up to `max_attempts` (default 5), then `FAILED`;
- on success sets `SUCCEEDED`, `completed_at` and clears the lease.

Handlers:

- `RECONCILIATION_RUN` — parse a statement (strict CSV/MT940/CAMT.053; optional XLSX parser unavailable by decision), match attempts constrained by gateway/environment/credential/currency with an explicit ambiguous-match case rather than global LIMIT 1, post settlement sweeps and fee-variance true-ups through the real transactional `LedgerScenarioPoster` (`worker_ports/scenario_poster.rs`), and hold chargeback follow-ups under a lock;
- `ADJUSTMENT_EXECUTION` — `DISPUTE_INTAKE` opens the dispute/drafted adjustment/reserve; `ADJUSTMENT_EXECUTION` executes the approved adjustment with the recorded checker;
- `REFUND_INQUIRY` — resolves a refund stuck in `EXECUTING`; dry run by default (audits and hands to an operator), with a definitive answer booking/rejecting as the canonical system principal when enabled.

The job payload never carries an independent checker. `WorkerRuntime` boot refuses disabling `WORKER_LIFECYCLE_ENABLED` while background jobs are enabled without an external drainer, and `AuditShipperWorker`/audit-outbox registration requires the lifecycle family + dedicated audit pool.

### 3.10 Outbox relay and audit shipper

`OutboxRelayWorker` claims unprocessed `outbox_events` with `FOR UPDATE SKIP LOCKED`, runs consumers inside the transaction (batch savepoint first, then one-by-one so a poison event cannot block the batch), acknowledges with one `UPDATE … WHERE id = ANY(...)`, and:

- `attempt.transitioned` → `rm_merchant_daily_stats`/`rm_route_daily_volumes`;
- merchant-facing topics → `merchant_webhook_deliveries` via `MerchantWebhookFanout`; `PARTIALLY_REFUNDED` maps to `payment.refunded`, `REFUNDED` to `payment.refunded`, `DISPUTED` emits only the dispute events (not a fake payment failure); `payment.authorized`/`payment.captured` are emitted directly on terminal SUCCEEDED transitions, `payment.cancelled`/`payment.voided`/`payment.reversed` on their terminal flows, and webhook event IDs prefer durable payload `dedupeKey`;
- unknown topic → acknowledged with `UNKNOWN_TOPIC` in `last_error` and counted;
- failure → attempts++, `last_error`, park at `OUTBOX_MAX_ATTEMPTS` (10) with one `outbox.parked:<topic>` case and an `OUTBOX_EVENT_PARKED` audit per event;
- processed rows pruned after `STORAGE_OUTBOX_RETENTION_MS` (default 1 h) strictly below the oldest unprocessed id.

`AuditShipperWorker` claims `audit_outbox` rows with a lease, appends them to the dedicated audit database in multi-row batches (500 rows per statement, one `audit_chain_head` lock), marks `shipped_at`, and prunes shipped rows after the retention window. It is registered only with a dedicated audit database; the audit DB trigger computes `prev_hash`/`row_hash`/`seq_no` under an advisory transaction lock.

### 3.11 Realtime and SSE

Attempt transitions are published to `PgTransitionSink` and bridged to the Redis realtime bus. Checkout status SSE uses a Redis ring buffer with `Last-Event-ID` replay and a database-poll fallback; POS screen streams use the same bus with their own event type. The bus is best effort: a Redis failure leaves the poll fallback.

### 3.12 Startup and health

`/health` reports the queue (`enabled`, `queued`, oldest age, threshold, degraded) and a `workers` array from the registry. It degrades when workers/background jobs are disabled, the queue probe fails, or the oldest job exceeds `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS` (300 s). Worker records are informational and never change `status`.

`METRICS_BIND` exposes `pg_core_workers_registered`, `pg_core_workers_unhealthy`, `pg_core_leader_held{key=…}`, the HTTP counters and pool gauges. Shutdown stops workers after the listener drains and releases leader keys.

### 3.13 A14 audit remediation (2026-12-17)

- Reconciliation settlement sweeps/fee-variance true-ups now post real ledger entries in the worker transaction through `worker_ports::scenario_poster::LedgerScenarioPoster` (stable per-attempt/batch/economic-event idempotency refs, advisory locks, durable `worker_cursors` posting state with ledger-derived fallback, incremental revised-fee deltas, sweepable/accrued context filtering, overlapping-run idempotency, gateway/env/credential/currency context, atomic ledger+outbox+audit); Sandbox clearing imports now use this shared worker path.
- Strict statement/MT940/CAMT.053 parsers reject malformed/missing amounts rather than coercing to zero; statement attempt matching is scoped by gateway/environment/credential/currency and raises ambiguous-match cases; chargeback follow-up is lock-protected; duplicate/ambiguous clearing references are contained.
- Inbound v2 uses durable dedupe leases, dynamic feature-flag drain evaluation, evidence updates on the correct row and failure release; background-job leases carry owner fencing and increment attempts on retry; expiry/poll terminal transitions are atomic with terminal/outbox writes; worker settings/policies honour `effective_from`/`effective_to`.
- Lifecycle/compliance worker family env flags are typed (no direct `std::env`), the lifecycle queue-drain guard is enforced in `main` and the worker runtime, and `AuditShipperWorker`/audit-outbox mirror registration requires the lifecycle family + dedicated audit pool.
- `pg-workers/src/webhook_fanout.rs` maps `PARTIALLY_REFUNDED` to `payment.refunded` and keeps `DISPUTED` out of payment webhook events; tests pin the mapping.
- Residuals: optional XLSX parsing remains unavailable (UI/API reject it); live 30–60 minute distributed soak/cross-host worker failover lab is unrecorded.

## 4. Contracts and invariants

The scheduled poll claim excludes `OTP_PULL` and stored `SHOW_OTP_FORM` actions while created, initiating or awaiting customer input, including wrong-code retries. The transition to `AWAITING_CUSTOMER` clears `next_check_at` for OTP pull payments so idle challenges stay out of the partial polling index. The authorization claim restores scheduling in the same update, with an initial delay before inquiry. The claim filter protects older rows and mixed-mode challenges. External approvals and post-submit recovery remain eligible. Expiry and reconciliation retain their separate policies. PostgreSQL tests cover both the poll filter and the schedule across retry and reauthorization.

1. A worker tick is single-flight per process; fleet duplication is prevented by leader election or a durable claim/lease.
2. A disabled worker is not registered and cannot be reported stale.
3. Terminal writes are conditional (`terminal_at IS NULL`, observed status), never blind overwrites.
4. An inquiry is attempted before an expiring attempt is closed when the route supports it.
5. Money-moving `UNKNOWN`/`VERIFYING` is never expired; it is held for inquiry/poll.
6. The outbox acknowledges only what a consumer accepted; poison events park, never block the queue.
7. Audit shipping is idempotent per source id and chain-serialized.
8. The ledger and audit chain are never purged by retention.
9. The daily-balance projection is inline, once per posting.
10. A policy table/worker-control change takes effect without a restart.

## 5. Data / API / config / deployment surface

### Tables

`outbox_events`, `audit_outbox`, `background_jobs`, `notifications`, `inbound_events`, `inbound_events_v2`, `inbound_event_dedupe`, `attempt_step_logs`, `payment_attempts`, `payment_links`, `gateway_inquiry_schedules`, `worker_controls`, `retry_policies`, `sla_policies`, `jurisdictions`, `business_calendar`, `deadline_stages`, `merchant_webhook_endpoints`, `merchant_webhook_deliveries`, `webhook_delivery_attempts`, `merchant_events`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`, `rm_ledger_daily_balances`, `storage_objects`.

### Environment

`WORKER_ENABLED`, `WORKER_BACKGROUND_JOBS_ENABLED`, `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY`, `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS`, `WORKER_DISABLED`, `WORKER_RUNTIME_THREADS`, `WORKER_STARTUP_JITTER_MS`, `WORKER_SLOW_TICK_WARNING_MS`, per-worker cadences/batches (`WORKER_POLL_INTERVAL_MS`, `WORKER_BATCH_SIZE`, `WORKER_LEDGER_*`, `WORKER_KYB_*`, `WORKER_REGULATORY_*`, `WORKER_MERCHANT_WEBHOOK_*`, `WORKER_DEADLINE_*`, `WORKER_RETENTION_*`, `WORKER_JOURNAL_PARTITION_*`, `WORKER_STATEMENT_SCHEDULE_*`, `WORKER_CONSISTENCY_AUDIT_*`, `WORKER_OBJECT_STORAGE_*`, `WORKER_GATEWAY_HEALTH_*`, `WORKER_PLATFORM_MONITOR_*`), `WORKER_COMPLIANCE_ENABLED`, `WORKER_LIFECYCLE_ENABLED`, `WORKER_RETENTION_ENABLED`, `LEDGER_*`, `OUTBOX_MAX_ATTEMPTS`, `STORAGE_OUTBOX_RETENTION_MS`, `STORAGE_AUDIT_OUTBOX_RETENTION_MS`, `CONSISTENCY_AUDIT_REPAIR`, `KYB_SCANNER_MODE`, `KYB_CLAMD_ADDRESS`, `AML_MONITORING_*`, `COMMISSION_NETTING_CRON`, `REFUND_INQUIRY_DRY_RUN`.

### Surfaces

`GET /health`, `GET /internal/admin/system/jobs`, `/outbox`, `/audit-outbox`, `/notifications`, `POST /system/jobs/:id/requeue`, `POST /system/notifications/:id/retry`, `GET/PUT /internal/admin/workers/v1`, `GET /internal/admin/policies/v1`, and the Jobs & Outbox tiles.

## 6. Operational usage

### Start/stop

Workers start only after the listener binds; `WORKER_ENABLED=false` with `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true` is the hand-off mode. On shutdown the server drains, workers stop, leader keys release and pools close.

### Observe

`/health.workers` gives ticks/failures/backlog; `/metrics` gives gauges; the Jobs & Outbox page lists jobs/outbox/audit-outbox/notifications with requeue/retry. Platform cases surface stale queues, checkpoint drift, backup/cert/storage failures and stale UNKNOWNs.

### Tune

Use `worker_controls` for a temporary cadence/batch/pause; use env for the durable default. Retry/SLA/calendar policies are data and reload on the 60 s TTL. Alert on `worker_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age` and `checkpoint_stale` first.

### Add a worker

1. Implement `Worker` (name, interval, singleton, tick) in `pg-workers`.
2. Register it in `worker_runtime` in the production order, with an alias and optional ports.
3. Report `WorkerOutcome::Processed/Skipped/Deferred`, no secrets in errors.
4. Add a DB-backed test and a monitor expectation/ignore entry.

## 7. Status and deviations

### Implemented

- 29 worker classes with a dedicated runtime, jitter, singleton leadership, health, shutdown.
- Dynamic worker controls and policy registry.
- Outbox relay with park/dead-letter, merchant fan-out and read-model projection.
- Audit shipper with a leased, bulk hash-chain append.
- Legacy and v2 inbox with leases/dedupe, transient classification.
- Expiry/poll inquiry-first behaviour and UNKNOWN protection.
- Background jobs with leases, backoff, recovery and dispute/refund handlers.
- Checkpoint/invariant/scaler, onboarding/KYB, screening, AML monitoring, regulatory drafts, webhook delivery, retention, partitions, statement schedule, consistency audit and platform monitor.
- Merchant event fan-out and webhook attempt history with partial-refund event mapping.
- Real reconciliation settlement/fee-variance ledger posting, strict statement parsing, scoped matching and lease-fenced background jobs; atomic expiry/poll transitions; lifecycle/compliance family gates and audit-shipper registration guard.
- Effective-dated retry/SLA/calendar/settings readers.

### Partial

- **Optional adapters.** KYB scanning, regulatory generation, audit anchoring and audit shipping need their ports; without them the worker is skipped with a warning.
- **Retention.** Opt-in only; coverage excludes legal-hold objects and the ledger.
- **Commission netting.** Dry run by default until the target policy is confirmed.
- **Refund inquiry.** Dry run by default.
- **Inbound/clearing residuals.** Inbound async v2 is gated by the evaluated `async_inbound_v2` feature flag; sandbox clearing import uses its own path and does not yet invoke worker settlement follow-ups; direct authorized/captured outbox producers are absent.

### Missing / deferred

- A fully automatic schema/partition retention policy beyond partition creation.
- Cross-node singleton coverage for workers that are non-singletons by design (they rely on claims/leases).
- A distributed scheduler for cron jobs outside the worker cadence.
- XLSX statement parsing (documented unavailable).

### Known risks

- A slow tick can delay the next tick of that worker (per-worker single-flight); the dedicated runtime protects HTTP only.
- A database blip during a non-retryable webhook can lose a delivery; the attempt rows and monitor case make it visible.
- Policy/worker-control changes are admin-approval controlled but take effect within the 60 s TTL.
- Effective-dated policy rows are read on the worker path; an incorrect effective window silently selects the prior/default policy.

## 8. Verification and tests

- `crates/pg-workers/tests/db_workers.rs` — outbox, inbox, checkpoint, scaler, background jobs and lifecycle against PostgreSQL.
- `remaining_workers.rs` — retention, partitions, statement schedule, consistency, expiry housekeeping.
- `worker_remediation.rs` (pg-workers 14 cases, core-rs 3 cases, `core-rs --lib worker_runtime::tests` 19) — strict parsing, scoped matching, overlapping/revised statement settlement/fee-variance idempotency, inbound/outbox/expiry remediation against fresh PostgreSQL schema 53.
- `golden_outbox_payloads.rs` / `golden_audit_hash.rs` — payload/audit-chain invariants, including PARTIALLY_REFUNDED/DISPUTED event mapping.
- `bins/core-rs/tests/shell.rs` — health/worker snapshot and startup gate.
- Campaign verification (2026-12-17 closure): `pg-workers --lib` 347 pass; fresh PG `worker_remediation` suites (14) and runtime tests pass; final fresh-PG18 + Redis workspace suite results are recorded in `project-design/TRACKER.md`. Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/11-automation/background_automation_and_workers_plan.md`.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §9.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §3.2.
- `design/10-fixes/_0001_operator_cases.md`.

### Code paths

- `backend-rs/crates/pg-workers/src/{runtime,outbox,inbox,expiry,poll,health,policy_registry,webhook_fanout,monitor,monitor_checks}.rs`
- `backend-rs/crates/pg-workers/src/{compliance_workers,lifecycle_workers,platform_workers,remaining_workers}/**`
- `backend-rs/bins/core-rs/src/{worker_runtime,workers}.rs`, `worker_ports/**`
- `backend-rs/crates/pg-db/src/{uow,leader_pg}.rs`, `pg-ledger/src/projection.rs`

### Generated appendices

- `project-design/appendices/{schema-catalog,env-and-config-matrix,test-inventory}.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): Sandbox refund recovery parks `RECONCILIATION_REQUIRED` instead of re-dispatching, fences confirmed/rejected outcome updates on attempt generation, records bounded finalize backoff/park and writes recovery audit rows through the system automation actor; `payment.reversed` is a known outbox/fanout topic and chargeback `attempt.transitioned` events no longer map to merchant `payment.refunded`; default known-topic test updated (12 baseline topics).

- 2026-12-14 — v3opt 17: `queue_prefixed_merchant_notice` loads the merchant and its earliest active `MERCHANT_ADMIN` in one `LEFT JOIN LATERAL` statement (fallible `try_get` decoding) instead of two reads. A missing merchant returns no notice, an inactive-only admin leaves the recipient null for the merchant-contact fallback, and the per-channel writes, caller connection and replay-safe event ids are unchanged.
- 2026-12-14 — v3opt 16: `ensure_notice_templates` inserts every template of every supplied definition with one `jsonb_to_recordset` statement on the caller's connection (audience class per row) instead of an insert per row. An empty definition list is a no-op, a duplicate row is absorbed by the unchanged conflict clause, and there is no process-global memo, so a rollback is retried on the next call.
- 2026-11-03: Initial canonical worker part written against the TypeScript runtime.
- 2026-12-02: Rewritten for the Rust runtime: 29 workers, `worker_controls` hot reload, policy registry, v2 inbox, outbox park/fan-out/attempts, daily AML monitoring, inline daily balances, platform monitor and the Evolution ops summary. Retired PM2/TS worker paths and stale "idle inbox/outbox" claims.
- 2026-12-18 (round-3 remediation): terminal lifecycle outbox events (`payment.authorized`/`captured`/`cancelled`/`voided`/`reversed` and per-adjustment refund dedupe keys), webhook fan-out dedupeKey event IDs, fail-closed shared login/MFA throttles, monitor adapter startup failure instead of silent skip, durable Sandbox refund operations (migration 83 / schema 54); XLSX statement parsing remains unavailable and UI/API now reject it.
- 2026-12-17 (audit remediation): real transactional settlement/fee-variance `LedgerScenarioPoster`; inbound v2 durable dedupe leases/dynamic flag drain/evidence updates; background-job lease fencing/attempt increment; lifecycle/compliance family env gates + drain guard + audit-shipper registration; `PARTIALLY_REFUNDED` webhook mapping; scoped statement matching/ambiguous cases/chargeback lock; atomic expiry/poll terminal transitions; effective-dated settings reads; strict statement/MT940/CAMT.053 parsing. Residuals: sandbox clearing import follow-up, authorized/captured producers, XLSX parsing unavailable.

## 2026-12-29 — FinancialIntegrityWorker, checkpoint guards & commission netting

- Registered `FinancialIntegrityWorker` (`pg-workers/src/platform_workers/financial_integrity.rs` wired in `core-rs/src/worker_runtime.rs`) to execute bounded read-only financial integrity sweeps and persist `financial_integrity_audit_runs`/`financial_integrity_findings` without altering posted journals or balances.
- Hardened `pg-workers/src/checkpoint.rs` with distinct-sequence, gap and monotonic checkpoint guards.
- Routed `pg-workers/src/compliance_workers/commission_netting.rs` through `pg_ledger::post_entry` instead of direct SQL ledger writes.

## Storage Engine

> Status: `implemented` · Last verified: 2026-12-02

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

## Data Schema and Migrations

> Status: `implemented` · Last verified: 2026-12-29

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

## Global Search

> Status: `partial` · Last verified: 2026-12-28

## 1. Purpose and scope

Global search is the admin back-office deep-search feature that finds records across 21 domain groups and links the operator to the canonical page or drawer for the record.

It owns:

- the pure query/rank/scope library in `pg-search` (`query.rs`, `rank.rs`, `types.rs`, `scope.rs`, `fts.rs`);
- the provider SQL in `core-rs` (`routes/search/providers.rs`);
- the core internal route `POST /internal/admin/search` (`routes/search.rs`);
- the mTLS admin BFF limiter and forwarding in `admin-edge`;
- the admin-front command palette (`Ctrl+K` / `Cmd+K`), local page/guide search, recent queries and the client-side target registry; the guide-only palette uses `Ctrl+Shift+K` / `Cmd+Shift+K`;
- the `useOpenQuery` deep-link composable that opens a record from a query parameter.

It does not own domain authorization policy (core is the enforcement point), the underlying record APIs, or the guide content itself.

## 2. Design intent (extracted and synthesized from ./design)

The historical deep-search design defines a federated, plugin-based search:

- the server exposes a fixed set of record groups, each with an explicit authority predicate;
- providers fetch candidates independently and decide whether to appear based on the actor's authorities;
- a shared parser understands free text, UUID/reference, email, phone variants and scoped tokens such as `type:merchant` and `status:ACTIVE`;
- ranking is deterministic: exact field matches rank above prefix matches, which rank above substring matches, with recency as a tie-breaker;
- sensitive fields are never returned in results; audit/AML data is filtered by confidentiality rules;
- the admin BFF rate-limits search per session;
- the frontend registry maps each server group to a route/drawer target and enforces the same route visibility on the client;
- `useOpenQuery` turns a search result into a one-shot deep link (`?open=<id>`) that the destination page opens and then clears.

The design's "20 groups" is stale: the working tree registers **21** providers (the `credential_set` group is the 21st). Its stronger claims are not reproduced:

- the search is not full-text across all fields; it is a set of `ILIKE`/`contains` filters with an Arabic-normalised fallback, scored in memory over a small candidate window;
- providers run sequentially (not concurrently) and only on the main pool;
- token kind does not narrow the provider set;
- the rate limiter is per admin-edge process, not a shared Redis limiter;
- there is no concurrent-load benchmark for deep search; the 2026-12-12 check measured single-client SQL latency on a 520,000-attempt disposable database.

## 3. As-built architecture

### 3.1 The 21 provider groups

`pg-search/src/types.rs` declares `SearchType` and `PROVIDERS: [ProviderSpec; 21]`. `core-rs/routes/search/providers.rs` implements SQL for all 21, in the same execution order.

| Order | Type | Aliases | Access predicate |
| ---: | :--- | :--- | :--- |
| 10 | `merchant` | `merchants`, `mer`, `store` | `merchant:read` |
| 20 | `payment_attempt` | `attempt`, `attempts`, `tx`, `transaction`, `payment` | `attempt:read` and `merchant:read` |
| 30 | `operator_case` | `case`, `cases` | `case:read` or `operator:read` |
| 40 | `gateway_inquiry` | `inquiry`, `inquiries` | `case:read` or `operator:read` |
| 50 | `approval` | `approvals`, `maker_checker` | `approval:read` |
| 60 | `join_request` | `onboarding`, `join`, `kyb` | `kyb:read` or `compliance:read` |
| 70 | `kyb_document` | `doc`, `docs`, `document` | `kyb:read` or `compliance:read` |
| 80 | `dispute` | `disputes`, `chargeback` | `dispute:read` |
| 90 | `adjustment` | `adjustments`, `refund`, `fee_adjustment` | `finance:read` |
| 100 | `cashout` | `cashouts`, `payout`, `withdrawal` | `cashout:read` |
| 110 | `reconciliation_run` | `recon`, `reconciliation`, `statement` | `reconciliation:read` |
| 120 | `aml_case` | `aml` | confidential AML (`COMPLIANCE`/`MLRO` role or `aml:read`/`aml:write`) |
| 130 | `aml_screening` | `screening` | confidential AML |
| 140 | `aml_rule` | `aml_rules` | confidential AML |
| 150 | `aml_report` | `str`, `sar`, `regulatory_report` | confidential AML |
| 160 | `gateway` | `gateways`, `gw` | `gateway:read` |
| 165 | `credential_set` | `credential_sets`, `credentials`, `credential` | `credential:read`/`credential:write` or `gateway:read`/`gateway:write` |
| 170 | `rail` | `rails` | `gateway:read` |
| 180 | `route` | `routes`, `rail_route` | `gateway:read` |
| 190 | `user` | `users`, `staff`, `admin` | `user:read` or `security:read` |
| 200 | `audit_log` | `audit`, `logs` | `security:read` |

Merchant tax/registration fields are searchable only for sensitive-access actors; the merchant provider adjusts both its WHERE clause and its ranking signals for the actor, so a non-sensitive actor gets no match rather than a redacted row. The credential-set provider never selects `entriesCiphertext` or the mTLS certificate (a test asserts the projection).

### 3.2 Registry and execution

`SearchProviderRegistry` semantics live in `pg-search::types` (`all_ordered`, aliases, `ProviderSpec`). `execute` is `routes/search.rs::search_inner`:

1. Validates the body against the strict request contract: trimmed query length 2–120, optional `types` array (each 1–64 characters), limit 1–10 default 5; unknown keys are `400 INVALID_BODY`.
2. Rejects unknown requested types with `400 SEARCH_TYPE_UNSUPPORTED` before any provider runs.
3. Parses the query (`parse_query_with_limit`) and applies `type:`/`is:`/`kind:` alias scoping. An unknown alias is ignored; a matched alias intersects with any explicit `types` filter.
4. Iterates providers in registration order, filtering by the explicit set, `can_access` and `implemented`.
5. Runs each provider with `take = limit * 3`; a provider error marks the response `partial = true` and is logged (the term and results are never logged).
6. Ranks each provider's candidates and slices to the limit; a group is emitted only when it has at least one item.
7. Returns `{ query, groups, total, tookMs, partial }` with `Cache-Control: no-store, no-cache, must-revalidate`.

The staff request needs one of `STAFF_READ_AUTHORITIES` (OR semantics). There is no 750 ms slow-query log in the Rust route.

### 3.3 Parser and token kinds

`pg-search::query::parse_query`:

- trims and caps raw input at 120 characters and enforces the 2-character minimum;
- recognizes `type:`, `is:` and `kind:` aliases for scoped types;
- recognizes `status:` and `merchant:`;
- keeps the remaining tokens as the term;
- builds Libyan phone variants for `+218`, `00218`, leading-zero national numbers and nine-digit local numbers;
- classifies the term as `SHA256_HEX`, `EMAIL`, `PHONE`, `ID_OR_REF` or `FREE_TEXT`.

`TokenKind` is reported on the parsed query but no provider narrows on it; it is used indirectly by phone-variant generation and id/reference filters. `HARD_LIMIT_CAP` is 50 for the internal parse function; the admin route applies the stricter 1–10 contract so the edge and the core agree.

### 3.4 Arabic normalisation and the FTS helper

`pg-search::fts` mirrors the database function installed by migration `20261201090000_evolution_database_v2`:

- `normalize_arabic_fts` strips tashkeel/tatweel and normalises `أ إ آ ٱ → ا`, `ى → ي`, `ة → ه`, `ؤ → و`, `ئ → ي`, lowercases Latin and collapses whitespace.
- `build_simple_prefix_tsquery` builds a safe conjunction `token:* & token:*` expression for `to_tsquery('simple', …)`.

Providers do not use `tsvector` ranking. Each provider's text predicates are built by `or_like`, which adds an extra `pgw_normalize_arabic(column) LIKE '%' || normalized || '%'` branch when the term contains Arabic characters and the `arabic_fts_search` feature flag is on. The flag is read per provider run (`admin_evolution::feature_flag_enabled`) and defaults to enabled if the read fails. The database installs the matching GIN expression indexes.

### 3.5 Ranking and sanitization

`pg-search::rank` scores every candidate from three signal classes:

| Signal class | Exact | Prefix | Substring |
| :--- | ---: | ---: | ---: |
| `exactFields` | 1000 | 750 | 450 |
| `primaryTextFields` | 900 | 650 | 350 |
| `secondaryTextFields` | 250 | 200 | 150 |

An unmatched candidate still gets 100, so a provider can return a record whose searchable fields are related (for example a nested merchant) below every real match. `rank_and_slice` deduplicates by result id, sorts by score descending, then timestamp descending, then id ascending, slices to the limit and reports `truncated` when more than the limit survived.

`sanitize_hit` keeps only `id`, `title`, `subtitle`, `reference`, `status`, `merchantId`, `operatorCaseId` and scalar `meta` values, and drops any key matching a forbidden name or fragment:

- ciphertext, secret, password, payout, bank, match list, `beforeJson`, `afterJson`, `rawPayload`, tax id, tax number, registration number, commercial registry.

It is a defensive allow-list plus deny-list; it does not redact text inside allowed fields.

### 3.6 Provider query pattern

Each provider builds parameterised SQL with a status scoping helper and an `OR` array of `ILIKE '%' || $n || '%'` predicates. The term reaches PostgreSQL only as a bind value; wildcards are composed in SQL, never concatenated in Rust. Nested relations are searched with `EXISTS`/joins. Each provider selects a narrow projection, orders by its domain timestamp and limits to `take`. Every enum column in a provider projection is cast with `::text` before sqlx decodes it; a missing cast makes `fetch_all` fail on the first returned row and marks the whole search `partial` (the `adjustments.type` cast was missing until 2026-12-12, so any term matching an adjustment hid that group and set `partial`).

Examples:

- `merchant` searches id, legal/trade/display name, contact email/phone and conditionally tax/registration, plus phone variants.
- `payment_attempt` searches id, reference, provider/gateway/network reference, idempotency key and nested merchant trade/legal name. Its SQL is tiered by term length: terms of three or more characters first try the newest 20,000 attempts through the covering `(created_at DESC, id DESC)` index and fall back to the unbounded GIN-driven branches when the window holds fewer than `take` matches; terms shorter than three characters cannot use the trigram GIN, so the covering index is walked with early stop over the newest **2,000** attempts (`LIMIT take` inside a materialised CTE, response joins after it). If that bounded window holds fewer than `take` matches, the query falls through to the unbounded OR branches, so the result is still the exact newest-`take` set. On the 2026-12-12 520,000-attempt fixture (remote 16-core host, three paired trials): common `PA` 81.6 ms → 0.41 ms, old-match `QZ` 52.2 ms → 34.8 ms (bounded window + fallback), absent `ZZ` 49.9 ms → 31.7 ms; an earlier unbounded short-term variant was 110–115 ms for the last two terms.
- `operator_case` searches the case reference/title/summary/subject and nested attempt/merchant references.
- `join_request`, `kyb_document`, `dispute`, `adjustment` and `cashout` search the relevant references and nested merchant names.
- `reconciliation_run` searches run references and file names.
- `approval` searches subject type/id and related references.
- `gateway`, `credential_set`, `rail` and `route` search codes/names/operator, with nested rail/gateway names for routes.
- `user` searches id, email, phone and phone variants.
- `provider_source`/`provider_environment` are selected and shown in subtitles/meta for payment attempts, gateways, routes and credential sets (with `provider_family` searchable on gateways); a provider-identity filter is not yet a first-class search facet.
- `audit_log` reads the core `audit_log` table through the main pool.

### 3.7 Core route and BFF

Core route: `POST /internal/admin/search` (`routes/search.rs`). It requires a staff session and `STAFF_READ_AUTHORITIES`, parses the JSON body with the route's limit, and returns `no-store`.

Admin BFF (`admin-edge`):

- forwards `/api/v1/admin/search` to `/internal/admin/search`;
- applies a sliding-window limiter of 120 requests per 60 s keyed on `sha256(client_ip|subject)`, so token rotation does not create a new bucket;
- expired buckets are swept; the map refuses new keys rather than growing without bound;
- answers `429 SEARCH_RATE_LIMITED` with `Retry-After`;
- access logging redacts query-string credentials and tokens.

### 3.8 Admin palette and local commands

`admin-front/src/components/search/GlobalSearchPalette.tsx` implements:

- a dialog palette opened by the app-bar trigger and the global `Ctrl+K`/`Cmd+K` shortcut;
- a 250 ms debounce before the server call;
- a minimum of two characters for record search, while page and guide search can run on shorter input;
- cancellation of the previous request through `AbortController` and a sequence guard;
- a 60-second in-memory session cache for non-partial responses;
- an 8-entry recent-query store in `localStorage`;
- tabs for All, Records, Pages and Guide;
- local page search over navigation items and local guide search via `searchGuideFn`;
- partial/error banners and keyboard navigation;
- result rendering through `SearchResultRow` with safe highlighting.

`localCommands.ts` searches the navigation catalogue and guide entries; it does not query the server. The guide palette is a separate surface bound to `Ctrl+Shift+K`.

### 3.9 Client target registry and access checks

`admin-front/src/components/search/targets.ts` registers one target plugin per server type with icon, bilingual group/kind labels, a primary route name, optional additional route names and a `resolveTarget` function. A payment hit opens `PaymentAttemptDetail` by ID. Its navigation parent is `Transactions`. A merchant ID is no longer required for navigation. Target shapes include:

- route-param targets such as `MerchantDetail`, `OperatorCaseDetail`, `JoinRequestDetail`, `KybReviewDetail`, `GatewayWizard` and `AdminUserDetail`;
- drawer targets with `?open=<id>` for approvals, disputes, adjustments, cashouts, reconciliations, AML cases/screenings/rules/reports, rails, routes and audit logs;
- a `?highlight=<id>` target for credential sets;
- a search-prefill fallback for gateway inquiries when no operator case is linked.

`filterAndNormalizeServerGroups` drops any group without a registered plugin, drops groups whose primary/additional route is not visible to the user, resolves each item to a target, validates it and re-checks the target route. Route visibility checks authorities, roles and the visible route-name set with parent lineage. This is advisory UI filtering; core remains the authority.

### 3.10 `useOpenQuery`

`admin-front/src/composables/useOpenQuery.ts`:

- watches a query parameter (default `open`);
- normalizes string or array values;
- uses loaded rows first unless `alwaysFetchDetail` is set;
- otherwise calls the page's `fetchById`;
- invokes `onOpenRecord` once per id and guards against reactive re-opens;
- calls `onNotFound` on null or failure;
- exposes `clearOpenQueryParam()` and `isResolvingOpenQuery`.

It is used by approvals, AML cases/screenings/rules/reports, disputes, adjustments, cashouts, reconciliation, rails, routes, applications and audit logs. The one-shot guard means a page must clear or change the query parameter to re-open the same record.

## 4. Contracts and invariants

- Request body is strict: no unknown keys. Query is trimmed, 2–120 characters. Limit is 1–10 and defaults to 5.
- A response group only contains authorized providers. `partial = true` when at least one authorized provider fails.
- Unknown requested types are rejected in core before any provider runs.
- Scoped type aliases narrow the requested set only when at least one alias resolves; an unknown alias does not silently disable all search.
- Result items never include ciphertext, secrets, payout/bank details, AML match-list data, audit before/after JSON, raw payloads or tax/registration fields. The sanitizer is the last line of defence; providers should not select forbidden fields in the first place.
- `id`, `title` and all returned scalar fields are coerced to strings; empty optional fields are omitted.
- The frontend must not render a result whose target route is not visible to the user.
- `useOpenQuery` opens a record once per id per mount; destinations must fetch the record when it is not in the loaded page.
- BFF search responses are non-cacheable (`no-store`). The client cache is memory-only and only stores non-partial responses.
- The BFF limiter is advisory abuse control, not an authority boundary. Core applies its own authentication and provider predicates.

## 5. Data / API / config / deployment surface

### APIs

| Layer | Method and path | Notes |
| :--- | :--- | :--- |
| Core | `POST /internal/admin/search` | mTLS internal route, staff session, `no-store` |
| Admin BFF | `POST /api/v1/admin/search` | mTLS to core, 120 req/min per `(ip, subject)`, `no-store` |
| Admin front | `v1/admin/search` | via the shared API client |

Request:

```json
{ "query": "PG-12345", "types": ["payment_attempt"], "limit": 5 }
```

Response:

```json
{
  "query": "PG-12345",
  "groups": [{ "type": "payment_attempt", "items": [], "truncated": false }],
  "total": 0,
  "tookMs": 4,
  "partial": false
}
```

### Data dependencies

- Core OLTP tables: merchants, attempts, links, operator cases, gateway inquiry schedules, approvals, join requests, KYB documents, disputes, adjustments, cashouts, reconciliation runs, AML cases/screenings/rules/reports, gateways, credential sets, rails, routes, users.
- Audit table: `audit_log` in the core database.
- GIN trigram and Arabic-expression indexes support the `ILIKE` filters; they are not used for `ts_rank`.
- The payment-attempt provider probes the newest 20,000 attempts (covering recency index) for every non-UUID term, then falls back to an exact trigram-GIN-driven `MATERIALIZED` id CTE (attempt columns) and a per-merchant covering-index `LATERAL` for merchant-name matches. The GIN path must be forced: under `ORDER BY created_at DESC LIMIT n` PostgreSQL otherwise walks the covering recency index and filters the whole table (697 ms measured vs 4.9 ms), and the parameterised merchant join flips to a generic plan that walks all attempts (293 ms) unless the per-merchant `LIMIT` bounds it.

### Configuration

| Key | Purpose |
| :--- | :--- |
| `DATABASE_URL` | Main pool used by every provider |
| `AUDIT_DATABASE_URL` | Dedicated audit service; not wired to the search provider in this build |
| `DATABASE_REPLICA_URLS` | Accepted by the pool set, but the search route does not select a replica |
| `READ_REPLICA_MAX_LAG_MS` | Replica lag ceiling; unused by this route |
| Feature flag `arabic_fts_search` | Enables the `pgw_normalize_arabic` predicate branch |

### Frontend routes and components

- `admin-front/src/components/search/GlobalSearchPalette.tsx`
- `admin-front/src/components/search/targets.ts`
- `admin-front/src/components/search/api.ts`
- `admin-front/src/components/search/localCommands.ts`
- `admin-front/src/components/search/recents.ts`
- `admin-front/src/components/search/SearchResultRow.tsx`
- `admin-front/src/composables/useOpenQuery.ts`
- `admin-front/src/layouts/default.tsx` (palette wiring and shortcuts)

## 6. Operational usage

- Use `Ctrl+K`/`Cmd+K` in the admin portal to open the record palette; `Ctrl+Shift+K` opens the guide palette. `?` opens the shortcut help.
- Type at least two characters for record search. Page and guide results can appear earlier.
- Use the filter tabs to switch between all results, records, pages and guide entries. Tabs are applied client-side over the returned groups.
- Use `type:merchant`, `status:ACTIVE` or `merchant:<uuid>` tokens inside the query to scope server-side. The UI does not expose a separate type picker.
- Results open the canonical detail page or a drawer with the record id. The destination page uses `useOpenQuery` to load the record if it is not in the current page data.
- If a group is missing from the response, check the actor's authorities and the core log for a provider failure. A `partial: true` response means another group may still be usable.
- If search returns 429, wait for `Retry-After`. The limiter is per admin-edge process; a multi-node deployment can produce inconsistent limits until a shared limiter is introduced.
- If a just-written record is missing from a list, read the canonical detail endpoint; the search route does not accept the `x-pg-min-lsn` watermark in this build.

## 7. Status and deviations

### Implemented

- The 21-group server registry with aliases, order and authority predicates.
- Strict request validation, scoped type/status/merchant tokens and Libyan phone variants.
- Arabic-aware predicates behind the `arabic_fts_search` feature flag, matching `pgw_normalize_arabic` and its GIN indexes.
- Deterministic in-memory ranking with exact/prefix/substring weights and recency tie-break.
- Sensitive-field sanitization and per-provider narrow projections.
- Partial-result semantics on provider failure.
- Admin BFF proxy with per-process `(ip, subject)` rate limiting and no-store headers.
- Frontend palette with debounce, abort, sequence guard, session cache, recents, local pages/guides, keyboard navigation, RTL support and partial/error states.
- Client target registry for every server type and route/drawer deep links.
- `useOpenQuery` one-shot deep links across the wired pages.
- Unit and E2E coverage for parser/ranking/sanitization, client registry, recents, palette behaviour and deep links.

### Partial

- Execution model: providers are sequential and main-pool only. A slow provider delays every later group; there is no replica routing.
- Audit search: the provider reads the core `audit_log` table. A dedicated-audit deployment does not get audit rows here and reports the provider partial.
- Token kind: `TokenKind` exists but no provider uses it to narrow the set.
- Missing fields: several schema columns are not in any provider WHERE clause. Examples: merchant `supportEmail`, `supportPhone`, `businessCategory` and `country`; payment attempt link key and attempt-group fingerprint; audit `requestId` and `clientIp`; KYB `docType` (scored, not filtered) and `storageKey`.
- Frontend types filter: the palette sends only `query` and `limit`. The All/Records/Pages/Guide tabs do not send a `types` array, so server work is not narrowed by tab.
- Rate limiting: in-memory per edge process, not shared across admin-edge nodes.
- Merchant scope: `pg-search::scope` defines the merchant/attempt/transaction narrowing and is unit-tested, but no merchant search route mounts it.

### Missing / deferred

- SQL-side full-text ranking (`tsvector`, `websearch_to_tsquery`, `ts_rank`).
- Cursor pagination or "show all" for a group. Each group is capped at 10 and the palette displays at most that slice.
- Typo tolerance/fuzzy matching beyond trigram-backed substring filters, prefix expansion or synonyms.
- Cross-group deduplication (the same attempt can appear under multiple groups).
- A shared/distributed rate limiter.
- A deep-search scale benchmark with realistic record counts, broad queries, 21 providers and p95 latency.
- Search analytics (zero-result queries, slow providers).
- Saved searches or per-user search history on the server.
- Server-side `types` filtering from the UI tabs.

### Known bugs / risks

- Candidate truncation: `take = limit * 3` before ranking means a provider with many substring matches can return three mediocre rows and miss the exact match.
- `compute_match_score` returns 100 for a row with no matching signals; if a provider's fetch filter is broader than its signals (nested relation matches), unrelated-looking rows can survive.
- Merchant tax/registration fields are searchable only for sensitive-access actors, and only selected for those actors. A non-sensitive actor searching a tax id gets no match rather than a redacted result. Product decision, not a bug.
- The audit provider does not search `requestId` or `clientIp`. Operators must use the audit list endpoint for those fields.
- The palette client cache does not include the actor/authority set in its key. After a role change in the same tab session, a cached group can remain visible until the 60-second TTL expires; the target-route filter still applies.
- `filterAndNormalizeServerGroups` silently drops a group if the client target registry lacks its type, so a server/client version skew hides results without an error.
- `useOpenQuery` marks an id handled before the fetch completes. If the fetch fails transiently, the same id will not retry until the query parameter changes or the component remounts.
- No test asserts multi-node rate-limit or shared-cache behaviour, because neither exists.

## 8. Verification and tests

Relevant test files:

- `backend-rs/crates/pg-search/src/*.rs` — parser, token kinds, phone variants, Arabic normalisation and tsquery, ranking weights, sanitizer, scope helpers.
- `backend-rs/bins/core-rs/src/routes/search/tests.rs` — DB-gated provider/authority/route tests (skips when PostgreSQL is unreachable) and the request-contract unit tests.
- `tests/unit/global-search.test.ts` — client target registry, local commands, recent-query storage, highlighting, access filtering.
- `tests/e2e/admin/global-search.spec.ts` — app-bar trigger vs drawer guide search, `Ctrl+K` on every route (including the guide), `Ctrl+Shift+K` for the guide palette, debounce, Enter-to-open, one-character behaviour, mocked API.
- 2026-12-17 campaign (audit closure): provider identity metadata added to search results (provider-fact catalog extension); `core-rs` search route/provider tests, root unit tests (62 files / 681 pass) and mocked Playwright (admin+merchant+checkout 176 pass / 11 live skips) passed; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). No scale benchmark was rerun.

Commands:

```bash
cd backend-rs && cargo test -p pg-search
cd backend-rs && cargo test -p core-rs routes::search
cd tests && bun run test:unit
cd tests && bunx playwright test -c playwright.config.ts -g "global search"
```

The `pg-search` suite is pure. The core route suite needs PostgreSQL 18 and skips otherwise. The Playwright suite uses mocked API responses. There is no live-stack deep-search scale test and no benchmark.

## 9. Source references

### Old design sections

- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#1-executive-summary--why-a-declarative-plugin-architecture-is-required`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#2-product-behavior--ux-contract`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#3-api-contract--shared-security-predicates`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#4-server-side-plugin-architecture-core-back`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#5-admin-bff-layer-admin-back`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#6-frontend-plugin-registry--global-command-palette-admin-front`
- `design/02-storage-and-performance/deep_search_plugin_architecture_plan.md#7-universal-one-shot-deep-link-composable-useopenquery--page-wiring`
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#3-2-outbox-driven-read-models--uncompromised-20-group-deep-search-on-replicas`

### Code paths

- `backend-rs/crates/pg-search/src/{lib,types,query,rank,scope,fts}.rs`
- `backend-rs/bins/core-rs/src/routes/search.rs`
- `backend-rs/bins/core-rs/src/routes/search/providers.rs`
- `backend-rs/bins/core-rs/src/routes/search/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_evolution.rs` (feature flag read)
- `backend-rs/bins/admin-edge/src/{dispatch,limits,access_log}.rs`
- `backend-rs/db/migrations/20261201090000_evolution_database_v2/migration.sql` (`pgw_normalize_arabic`, GIN indexes)
- `admin-front/src/components/search/**`
- `admin-front/src/composables/useOpenQuery.ts`
- `admin-front/src/layouts/default.tsx`

### Generated appendices

- `project-design/appendices/api-route-matrix.md` — search routes across core, BFF and portal
- `project-design/appendices/schema-catalog.md` — indexed search columns and schema fields
- `project-design/appendices/test-inventory.md` — global-search test files and skip conditions

## 10. Change history

- 2026-11-03 — Initial canonical extraction. Records the 20 providers, registry, parser, ranking weights, authority predicates, BFF limiter, palette/targets/`useOpenQuery`, and the actual gaps: dormant `supportsTokenKind`, missing fields, no full-text search, per-process limiter and no deep-search scale benchmark.
- 2026-11-06 — Credential-set provider added (21st group).
- 2026-12-02 — Rewritten for the Rust implementation: `pg-search` + provider SQL, 21 groups, Arabic FTS flag, sequential/main-pool execution and the missing replica/merchant-scope work. Retired the `core-back`/Prisma paths.

## Campaign v2 (2026-12-08)

- The `arabic_fts_search` flag is read once per search request (was once per provider, up to 21
  flag queries); the payment-attempt fallback uses a `MATERIALIZED` GIN CTE for rare terms and a
  per-merchant covering-index `LATERAL` for merchant names (see the provider section).

## 2026-12-17 audit remediation

Search providers for payment attempts, gateways, routes and credential sets now select and expose the provider identity columns (`provider_source`, `provider_environment`, `provider_family`, `provenance`) in result subtitles and `meta` (`providerSource`/`providerEnvironment`/`providerFamily`/`provenance`); gateway `provider_family` is part of the text predicates. This accompanies the Fake Rails/Sandbox redesign provider-identity rollout; legacy rows show no badge rather than a guessed class.

## Backup Control

> Status: `implemented` · Last verified: 2026-12-02

## 1. Purpose and scope

Backup control is the administrator-facing plane for PostgreSQL point-in-time recovery, the dedicated audit database, the log database and optional Redis snapshots. It spans three layers:

- `core-rs` internal read/write routes and the backup control client;
- the standalone `backup-daemon-rs` binary, which owns the engines, repository tiers, schedule, catalog and restore drill;
- the admin edge and the admin portal backup page.

It owns:

- the backup daemon contract (`/health`, `/v1/overview`, `/v1/backups/trigger`, `/v1/policy`, `/v1/runs`, `/v1/drills/run`, `/v1/drills`, `PUT /v1/wal/:target/:file`);
- target selection (`all`, `postgres_core`, `audit_db`, `redis`);
- full, delta, logical and WAL-archive backup execution;
- the in-process full/delta/drill scheduler and UTC cron parser;
- the JSON catalog of runs, drills and policy;
- the maker-checker policy update workflow;
- the scratch-restore and invariant drill;
- catalog synchronization into `backup_catalog_runs` and `backup_restore_drills`;
- the admin UI overview, trigger, drill and policy forms.

It does not own the core database schema, the ledger itself, or the deployment certificate PKI. Those are documented in `core.data`, `core.ledger` and `07-deploy`.

## 2. Design intent (extracted and synthesized from ./design)

The historical storage blueprint defines an admin-managed backup orchestrator:

- a dedicated daemon wraps WAL-G and Barman, so operators do not run ad-hoc commands;
- the daemon is reached over mTLS from core, and core is the only service allowed to call it;
- administrators can trigger full/delta backups, run restore drills and change the schedule/retention policy;
- policy changes require maker-checker approval;
- backups cover the core database, the dedicated audit database, the log database and Redis;
- the daemon writes to a primary S3/MinIO/R2 bucket and optionally mirrors to a secondary SSH vault;
- a restore drill restores the latest base backup plus WAL to a scratch PostgreSQL instance, then verifies double-entry zero drift, sharded balance parity and audit hash-chain integrity;
- the drill report is signed and stored;
- the scheduler runs weekly full, weekday delta and weekly drill jobs.

The implementation goes beyond or corrects the design:

- the deployment default engine is `pg-native` (`pg_basebackup` + `pg_receivewal` + `pg_combinebackup`), a 3-2-1 artifact repository (local → S3 → SSH) and signed manifests; WAL-G and Barman remain explicit options selected by `BACKUP_ENGINE_MODE`;
- `pg-native` streams WAL to `PUT /v1/wal/:target/:file` and restores with its own `wal-fetch` subcommand;
- the scheduler evaluates five-field cron expressions in UTC, not Tripoli local time;
- Redis has no hourly BGSAVE schedule;
- the drill also proves object-storage parity when the shared vault is backed up.

## 3. As-built architecture

### 3.1 Core internal API

Reads live in `routes/admin_extras/backups.rs`; writes in `routes/admin_extras/writes.rs`. All routes require an internal mTLS principal and authorities:

| Route | Authorities | Behavior |
| :--- | :--- | :--- |
| `GET /internal/admin/system/backups/overview` | `security:read` and `gateway:read` | Reads local catalog runs/drills, optionally fetches the daemon overview, syncs the daemon catalog into local tables, returns a merged payload with `walArchiveHealthy` |
| `GET /internal/admin/system/backups/catalog` | `security:read` and `gateway:read` | Returns only the local `backup_catalog_runs` and `backup_restore_drills`; never calls the daemon |
| `POST /internal/admin/system/backups/trigger` | `security:write` | Validates `{ target, kind }`, requires a configured daemon, calls the daemon, inserts a local `QUEUED` run, audits and forwards a well-formed `Idempotency-Key` |
| `POST /internal/admin/system/backups/drill` | `security:write` | Requires a configured daemon, calls the daemon, inserts a local `QUEUED` drill, forwards a well-formed `Idempotency-Key` |
| `PUT /internal/admin/system/backups/policy` | `security:write` | Creates or executes a maker-checker approval, then updates the daemon policy |

The policy schema is strict: three five-field cron expressions, `fullRetentionDays`, `walRetentionDays`, `alertLagSeconds` and an optional `approvalRequestId`. Defaults exposed when the daemon is absent are:

- full: `0 2 * * 0`;
- delta: `0 2 * * 1-6`;
- drill: `0 4 * * 0`;
- full retention: 56 days;
- WAL retention: 14 days;
- alert lag: 60 seconds.

The trigger schema defaults `target` to `all` and `kind` to `full`.

### 3.2 Core policy maker-checker

`PUT /policy` without `approvalRequestId` creates an `ApprovalRequest`:

- `subjectType = "BACKUP_POLICY"`;
- `subjectId = "backup-policy"`;
- `payloadDiffJson` = the validated policy;
- `mode = "STANDARD"`;
- `makerUserId` = the current actor;
- `state = "PENDING_REVIEW"`;
- expiry 7 days.

It returns HTTP 202 with `checkerRequired: true` and the approval id.

With `approvalRequestId`, the route delegates to `execute_backup_policy_approval` in `routes/admin_operations/approval_actions.rs`. The same function backs `POST /approvals/:id/approve` for a `BACKUP_POLICY` approval, so the two entry points cannot differ:

1. the caller must hold the domain checker role (`BACKUP_POLICY_CHECKER_ROLE_REQUIRED`); `security:write` alone is refused;
2. it loads the approval and requires `subjectType = "BACKUP_POLICY"` (`404 APPROVAL_NOT_FOUND` otherwise);
3. it rejects `makerUserId === actor.userId` with `409 APPROVAL_MAKER_EQUALS_CHECKER`;
4. it requires state `PENDING_REVIEW` or `DRAFT` (`409 APPROVAL_NOT_PENDING`) and an unexpired request (`409 APPROVAL_EXPIRED`);
5. it requires the daemon to be configured (`503`);
6. it CLAIMS the approval with a conditional update (pending → `APPROVED`, `checkerUserId` set) BEFORE calling the daemon, so two checkers racing apply the policy exactly once;
7. it applies `approval.payloadDiffJson` (not the current request body) to the daemon; if the daemon call fails the claim is released so the request can be retried;
8. in one transaction it marks the approval `EXECUTED`, records `checkerUserId`, increments `baseVersion` and writes a `BACKUP_POLICY_UPDATED` audit row with before/after JSON and a stable-JSON checksum prefix.

Residual: if the process dies after the daemon accepted the policy but before step 8, the approval stays `APPROVED` with the checker recorded and the policy is already live; the daemon call is idempotent, but there is no automatic resume of that state.

There is no maker-checker on `POST /trigger` or `POST /drill`; both are direct `security:write` actions.

### 3.3 Catalog synchronization

`GET /overview` adds `walArchiveHealthy` (daemon healthy AND `wal.archiveLagSeconds` within the policy `alertLagSeconds`; false when the daemon is unconfigured or unreachable), which certification gate 10 reads. It reads local runs and drills first, then:

- if `BACKUP_DAEMON_URL` is set, calls `GET /v1/overview`;
- on success, upserts every daemon backup run into `backup_catalog_runs` by id and every drill into `backup_restore_drills`;
- converts `sizeBytes` to bigint and stores `storageTargets`/checks as JSON;
- swallows per-row write errors so a partial sync does not fail the overview;
- returns the daemon view plus `localCatalog: { backups, drills }`.

If the daemon is unreachable the response returns local rows with `daemonReachable: false` and `daemonError`. `GET /catalog` never calls the daemon.

### 3.4 Backup control client

`routes/admin_extras/backup_client.rs`:

- reads `BACKUP_DAEMON_URL` and `BACKUP_DAEMON_TIMEOUT_MS` (default 15 s, capped at 120 s);
- uses TLS 1.3 with `BACKUP_DAEMON_CA_CERT_PATH` / `BACKUP_DAEMON_CLIENT_CERT_PATH` / `BACKUP_DAEMON_CLIENT_KEY_PATH` for an `https:` endpoint;
- accepts `application/json`, caps the response body at 8 MiB;
- maps daemon error envelopes to the typed error message and an unreachable/timeout error to the overview's `daemonError`.

The read client has no retries, backoff or circuit breaker. The write half (trigger/drill/policy) is implemented locally in `admin_extras/writes.rs` and `approval_actions.rs`.

### 3.5 Daemon HTTP API

`backup-daemon-rs` serves an mTLS HTTP API (plain HTTP only with `BACKUP_ALLOW_INSECURE_HTTP=true`):

| Method | Path | Behavior |
| :--- | :--- | :--- |
| `GET` | `/health` | `{ status: "ok", engineMode, version }` |
| `GET` | `/v1/overview` | Engine health, WAL health, storage targets, schedule, policy, recent runs, latest/recent drills |
| `POST` | `/v1/backups/trigger` | Validates target/kind, allocates an id, queues a background run, returns 202 |
| `PUT` | `/v1/policy` | Validates and persists cron/retention/alert policy, returns the updated policy |
| `GET` | `/v1/runs?limit=` | Recent catalog runs |
| `POST` | `/v1/drills/run` | Queues a restore drill, returns 202 |
| `GET` | `/v1/drills?limit=` | Recent drill reports |
| `PUT` | `/v1/wal/:target/:file` | WAL segment ingest from the primary's `archive_command` |

The server:

- caps request bodies (256 KiB control, WAL push cap `BACKUP_WAL_PUSH_MAX_BYTES`, default 64 MiB);
- validates with typed schemas and returns structured `{ error: { code, message, details } }` envelopes;
- adds a request id and `cache-control: no-store`;
- redacts configured secret values and credential-shaped keys from responses and logs;
- tracks background tasks for graceful shutdown;
- assigns unique ids and refuses conflicts with existing catalog ids;
- authorizes WAL clients separately: the `wal-archive-client` certificate CN may only use `PUT /v1/wal/...`.

### 3.6 Engines and repository tiers

`engine.rs` defines `BACKUP_TARGETS = ["all", "postgres_core", "audit_db", "redis"]`, `BACKUP_KINDS = ["full", "delta"]`, `RECOVERY_TARGETS = ["postgres_core", "audit_db"]` and `ENGINE_MODES = ["pg-native", "wal-g", "barman"]`.

**pg-native** (default):

- full: `pg_basebackup` with `--wal-method=stream`, manifest and tablespace check;
- delta: `pg_basebackup --incremental` against the previous manifest, combined on restore with `pg_combinebackup`;
- continuous WAL: `pg_receivewal` to a spool, pushed to `PUT /v1/wal/:target/:file`; the `archive_command` uses the daemon or `wal-fetch`;
- logical dumps (`pg_dump --format=custom`) give a cluster-free restore path and are the only audit backup when audit shares the primary cluster;
- verify: `pg_verifybackup --no-parse-wal`;
- manifests are signed, encrypted with `BACKUP_ENCRYPTION_KEY_HEX`, and every artifact is mirrored to the configured tiers.

**WAL-G**:

- `wal-g backup-push [--delta]`, `wal-g st ls`, `wal-g backup-list --json`, `wal-g delete retain FULL <count> --confirm`, `wal-g backup-fetch` + generated `recovery_target_time`/promote config;
- off-site mirror with `rclone copy|sync` or `rsync -a` (delete only with `BACKUP_SECONDARY_MIRROR_DELETE=true`);
- Redis: `redis-cli BGSAVE`, `redis-cli --rdb`, then upload.

**Barman**:

- `barman check/backup/backup --incremental`, `barman-cloud-backup` to the primary S3 target, `barman list-backup`, `barman recover --target-time`;
- no daemon-side prune; Barman applies its own `retention_policy`;
- no secondary mirror (only WAL-G mirrors).

`backupDataDir`/the engine refuse the audit target when `PG_AUDIT_DATA_DIR` is absent, so `target=all` fails rather than silently backing up the core data directory under the audit prefix. Redis writes only to the core prefix.

### 3.7 3-2-1 artifact repository

`artifacts.rs` addresses every artifact by a relative forward-slash key (`backups/postgres_core/<id>.tar.zst.enc`, `wal/postgres_core/<segment>.zst.enc`, `logical/<db>/<id>.dump.enc`):

- tier 1 — local content repository under `BACKUP_LOCAL_REPO_DIR` (default in pg-native mode);
- tier 2 — S3/MinIO `s3_store.rs` with SigV4, credentials read from systemd `LoadCredential` files and exported by the launcher;
- tier 3 — off-site SSH/rclone vault `ssh_vault.rs`.

Restores try tiers in order; a bit-rotted local copy does not stop a restore a good copy could serve. The S3 bucket may embed a path prefix.

### 3.8 WAL archive and restore contract

For pg-native, the deploy plan sets:

- `archive_command` to the daemon/WAL ingest path, authenticated by the dedicated `wal-archive-client` certificate;
- `restore_command = '<program> wal-fetch <postgres_core|audit_db> %f %p'`, where `<program>` is the daemon binary by default.

The daemon `wal-fetch` subcommand decrypts `wal/<target>/<file>.zst.enc` into `%p` and prints the SHA-256. The standalone `wal-fetch` binary is a different tool: it reads plaintext WAL from a directory or an `s3://` prefix (`wal-fetch <target> <file> <dest>`), used when `WAL_FETCH_TARGET` names a plaintext/S3 archive. The argument lists are not interchangeable.

WAL ingest is idempotent per segment name, and health counts lag only while a completed segment waits or the archiver is failing, so an idle database does not raise a false alert. `BACKUP_STREAM_ALERT_BYTES` (default 256 MiB) alerts when the receive stream falls behind.

### 3.9 Scheduler

`scheduler.rs` implements an in-process scheduler:

- `SCHEDULED_JOBS = ["full", "delta", "drill"]`;
- policy changes are re-read every tick, so `PUT /v1/policy` takes effect without restart;
- `nextCronRun` is computed in UTC (`cron.rs` uses `DateTime<Utc>`; no timezone or DST configuration);
- a tick skips a due job if another backup/drill is still running and logs a warning;
- full/delta run `triggerBackup("all", kind)`;
- after a successful full run the scheduler prunes full backups (WAL-G; pg-native uses the live policy);
- after a successful backup it syncs the shared object-storage vault;
- drill runs the restore drill and adds the report to the catalog;
- a failed job produces a `FAILED` catalog entry; a failed drill gets a signed failed report.

Defaults: full Sunday 02:00, delta Monday–Saturday 02:00, drill Sunday 04:00, tick every 30 seconds.

When `SCHEDULER_ENABLED=false`, the deploy plan writes a `/etc/cron.d/pg-backup` file with the same three jobs. Host cron uses the host time zone, so it is not equivalent to the UTC scheduler.

### 3.10 Catalog

`catalog.rs` is a JSON catalog at `BACKUP_CATALOG_PATH`:

- `BackupCatalog = { runs, drills, policy }`;
- atomic write-through temp file plus rename;
- load-time validation with a warning and fallback when the file is corrupt;
- in-memory operation continues when persistence fails, with `isPersistent()`/`getPersistenceError()`;
- default policy `fullRetentionDays: 56`, `walRetentionDays: 14`, `alertLagSeconds: 300`;
- in-memory cap of 500 runs and 100 drills, independent of the policy retention fields.

The catalog is daemon-local. Core synchronizes it into PostgreSQL only when `/overview` is fetched successfully. There is no reverse synchronization from core to the daemon.

### 3.11 Restore drill

`drill.rs`:

1. computes `targetTime` (explicit `targetTime` or now − 5 minutes);
2. stops and removes both scratch directories (`BACKUP_SCRATCH_DIR`, `BACKUP_SCRATCH_AUDIT_DIR`);
3. recovers the core and audit clusters through `engine.recover` (pg-native chain/`pg_combinebackup`, WAL-G fetch, or Barman), falling back to the newest logical dump;
4. runs `initdb` when the restore produced no `PG_VERSION`;
5. appends recovery settings, forces `archive_mode = off`/`archive_command = ''` and creates `recovery.signal`;
6. starts both scratch clusters on loopback at their configured ports;
7. verifies double-entry drift is zero;
8. counts journal lines;
9. verifies per-shard parity (sequence gapless, balance, checkpoint prefix) against `gl_accounts`/`gl_account_shards`/`gl_shard_checkpoints`;
10. verifies the audit hash chain;
11. when object storage is backed up, compares the restored ACTIVE set with `object-storage/active-manifest.json` (missing/extra/changed fail) and decrypts up to `OBJECT_STORAGE_DRILL_SAMPLE` blobs with the escrowed KEK keyring;
12. stops and removes the scratch directories in `finally`;
13. returns a report with checks, counts, drift, replayed LSN, error and an HMAC-SHA256 signature over stable JSON using `BACKUP_ENCRYPTION_KEY_HEX`.

The scratch clusters use `--auth=trust` and listen only on loopback; the forced safety settings prevent a promoted scratch cluster from writing timeline-2 WAL into the production archive. The drill does not restore Redis.

### 3.12 Admin edge and UI

`admin-edge` proxies overview/catalog/trigger/drill/policy under `/api/v1/admin/system/backups` with the same authority split as core, forwards a well-formed `Idempotency-Key`, and applies a backup-job rate limiter.

`admin-front/src/pages/system/backups/index.tsx`:

- loads the overview on mount and polls it;
- shows daemon reachability, engine mode, WAL health, target health, schedule, policy, recent backups and latest drill;
- displays double-entry, parity, audit-chain and object-storage checks from the drill report;
- opens a trigger dialog with target and kind;
- runs a drill with a confirmation dialog;
- opens a policy dialog and submits `PUT /policy`; because the first call returns `PENDING_REVIEW`, the page surfaces the approval id rather than pretending the policy changed;
- disables actions when the daemon is not configured or unreachable.

## 4. Contracts and invariants

- Only core may call the control API in a deployment; the listener is private and requires mTLS by default.
- The daemon must be configured before trigger/drill/policy; without `BACKUP_DAEMON_URL` the result is 503, never a silent no-op.
- `target` is one of `all`, `postgres_core`, `audit_db`, `redis`; `kind` is `full` or `delta`.
- `target=all` includes core, audit and Redis when configured. If the audit target needs a data directory and it is missing, the whole trigger fails; the core data directory is never used for the audit prefix.
- Policy changes require a different maker and checker and a domain checker role; the approved payload, not the current request body, is applied.
- The in-process scheduler uses five-field cron expressions evaluated in UTC. The fallback `/etc/cron.d` file is interpreted by host cron in its local time zone.
- A full scheduled backup prunes in WAL-G mode; delta does not prune. pg-native prunes by the live policy.
- Restore drills target an explicit time or now − five minutes, are destructive only to scratch directories, run loopback-only and are cleaned up before the report returns.
- Drill reports are signed and stored; core copies the signature when it syncs.
- Catalog writes are atomic at the file level; a failed write is surfaced but does not stop the daemon.
- The daemon must never return or log encryption keys, S3 credentials, database passwords or private key material.

## 5. Data / API / config / deployment surface

### Core models and routes

- `BackupCatalogRun` — id, target, kind, engine, status, timestamps, duration, size, start/end LSN, storage targets JSON, error.
- `BackupRestoreDrill` — id, status, timestamps, target time, replayed LSN, double-entry drift, balance mismatches, audit broken links, journal line count, checks JSON, signature, error.
- `ApprovalRequest` — backs the policy maker-checker workflow with `subjectType = "BACKUP_POLICY"`.

### Daemon environment (selected)

| Key | Purpose | Default |
| :--- | :--- | :--- |
| `BACKUP_ENGINE_MODE` / `BACKUP_COMPRESSION` / `BACKUP_ENCRYPTION_KEY_HEX` | Engine, compression, encryption/signing key | mode required, `zstd`, key required |
| `BACKUP_PRIMARY_S3_*` / `BACKUP_CORE_S3_PREFIX` / `BACKUP_AUDIT_S3_PREFIX` | Primary bucket and per-database prefixes | endpoint/bucket required; prefixes are WAL-G/Barman only |
| `BACKUP_SECONDARY_SSH_TARGET` | Optional secondary vault | empty |
| `BACKUP_FULL_CRON` / `BACKUP_DELTA_CRON` / `BACKUP_DRILL_CRON` | UTC schedules | `0 2 * * 0`, `0 2 * * 1-6`, `0 4 * * 0` |
| `BACKUP_RETENTION_FULL_COUNT` / `BACKUP_RETENTION_WAL_DAYS` | WAL-G full count / Barman window and displayed policy | `8` / `14` |
| `BACKUP_ALERT_LAG_SECONDS` / `SCHEDULER_ENABLED` / `SCHEDULER_TICK_MS` | Alert threshold and scheduler | `300`, `true`, `30000` |
| `BACKUP_DAEMON_PORT` / `BACKUP_DAEMON_BIND_HOST` / `BACKUP_DAEMON_CERT_PATH` / `BACKUP_DAEMON_KEY_PATH` / `BACKUP_DAEMON_CA_CERT_PATH` / `BACKUP_ALLOW_INSECURE_HTTP` | Listener and mTLS | `4090`, `127.0.0.1`, unset, `false` |
| `METRICS_BIND` | Optional loopback Prometheus listener | empty |
| `PG_PRIMARY_*` / `PG_AUDIT_DB_NAME` / `PG_AUDIT_DATA_DIR` / `PG_LOG_DB_NAME` / `PG_REPLICA_NODES` | Database connections, audit/log targets, replica nodes for lag | local defaults, unset |
| `PG_DATA_DIR` / `PG_BIN_DIR` / `WALG_BIN` / `BARMAN_BIN` / `BARMAN_CLOUD_BIN` | Data and binaries | PostgreSQL 18 defaults, standard names |
| `BARMAN_SERVER` / `BARMAN_AUDIT_SERVER` / `BACKUP_CATALOG_PATH` | Barman names and catalog | core DB name / audit DB name, `/var/lib/pg-backup/catalog.json` |
| `BACKUP_SCRATCH_DIR` / `BACKUP_SCRATCH_PORT` / `BACKUP_SCRATCH_AUDIT_DIR` / `BACKUP_SCRATCH_AUDIT_PORT` / `BACKUP_COMMAND_TIMEOUT_MS` | Drill scratch and command ceiling | `/var/lib/pg-backup/scratch`, 55432/55433, 30 minutes |
| `BACKUP_WAL_PUSH_MAX_BYTES` / `BACKUP_STREAM_ALERT_BYTES` / `BACKUP_WAL_CLIENT_CNS` | WAL push size, stream lag alert, allowed CNs | 64 MiB / 256 MiB / `wal-archive-client` |
| `BACKUP_LOCAL_REPO_DIR` / `BACKUP_SECONDARY_MIRROR_DELETE` | Tier 1 repository and mirror delete opt-in | pg-native default / `false` |
| `REDIS_URL` / `REDIS_CLI_BIN` | Optional Redis snapshot | unset / `redis-cli` |

### Deploy surface

`pg-deploy-plan::backup_daemon` renders `/etc/pg-backup/backup.env`, the WAL-G/Barman environment, the `pgbackup` unit (with `LoadCredential` for S3 keys and the master key), the launcher that exports the S3 pair from `$CREDENTIALS_DIRECTORY`, `archive_command`/`restore_command`, `/etc/cron.d/pg-backup`, and the trigger/restore-drill scripts. It also emits `METRICS_BIND` when set.

`pgctl` uploads the daemon binary, the credentials, the CA/client certificates and the certificate owner; `hostPlanner` injects `BACKUP_DAEMON_URL`, client cert paths and `BACKUP_DAEMON_TIMEOUT_MS` into core whenever `BACKUP_ENABLED`, independent of the storage configuration. When the daemon runs on another host, `OBJECT_STORAGE_NODE`/shared storage validation applies.

## 6. Operational usage

- Set `BACKUP_DAEMON_URL` and client CA/cert/key paths in core. Use HTTPS in production; plain HTTP is local only.
- Ensure the daemon has a repository and an encryption key. A typo fails at boot, not during a restore.
- For a manual backup, call the admin page or `POST /trigger`; poll `/overview` or `/runs` for completion.
- For `target=all`, the audit database is backed up logically when it shares the primary cluster, or physically when `PG_AUDIT_DATA_DIR`/`PG_AUDIT_HOST` mark a dedicated cluster; confirm it is reachable.
- For a policy change, submit without an approval id, then have a different authorised checker submit with the returned id.
- Watch `archiveLagSeconds` against `BACKUP_ALERT_LAG_SECONDS`. A non-zero lag with a healthy bucket usually means `archive_command`, credentials or the archive process is failing.
- Inspect `backup_catalog_runs` and `backup_restore_drills` for the local copy and the daemon catalog for the in-process view. A failed drill's checks identify double-entry, parity, audit-chain or object-storage failure.
- After a real restore, verify the current schema version (53), the ledger invariant, shard parity and the audit chain.
- Do not rely on policy `fullRetentionDays` for WAL-G pruning; WAL-G uses `BACKUP_RETENTION_FULL_COUNT` and Barman uses its server-side policy.

## 7. Status and deviations

### Implemented

- Core backup internal routes and authority checks.
- mTLS backup control client with typed errors and timeouts.
- Daemon `/health`, overview, trigger, policy, runs, drills and WAL ingest.
- pg-native full/incremental/logical/WAL pipeline with signed manifests and a 3-2-1 repository.
- WAL-G base/delta/verify/list/mirror/prune/recover builders and Barman check/backup/list/recover paths.
- Redis BGSAVE/RDB/upload when configured.
- In-process UTC cron scheduler with policy hot-reload and skip-on-overlap.
- JSON catalog with atomic writes, validation, in-memory fallback and caps.
- Policy maker-checker through `ApprovalRequest`, with maker ≠ checker and a domain checker role.
- Restore drill with double-entry, per-shard parity, audit-chain and object-storage checks, signed reports and scratch cleanup.
- Catalog synchronization from daemon overview into core tables.
- Admin edge proxy and admin backup page with trigger/drill/policy flows.
- Unit and live-PostgreSQL PITR tests for pg-native; live single-host drill evidence.

### Partial

- Target-aware backups: `all` works, but Redis is coupled to `all` and has no independent schedule.
- Secondary vault: WAL-G core/audit backups mirror; pg-native mirrors every artifact; Barman and Redis do not.
- Retention: the policy is stored and displayed; effective WAL-G/Barman behaviour is driven by other settings.
- Health: WAL health uses SQL archive/replay queries and can be degraded by an empty archive; Barman health uses `barman check` and the daemon's own S3 client (never WAL-G).
- Drill: core and audit are unit-tested with fake command runners; pg-native has live PITR tests, but no live WAL-G/Barman restore.
- Object storage: the drill comparison is covered by an automated test with an in-memory repository; a live two-host parity drill is manual.
- Policy: only policy updates are maker-checker protected; trigger and drill are single-actor actions.

### Missing / deferred

- Live WAL-G/Barman restore proofs and live two-host object-storage parity.
- Redis schedule: no `redis` cron; a `delta` Redis run still performs a full snapshot.
- UTC cron: the in-process scheduler has no timezone field; the system-cron fallback uses host local time.
- Destructive-action controls: trigger/drill are not maker-checker protected.
- `BACKUP_ARTIFACTS` remains a reserved namespace; the daemon does not upload its artifacts through the core object-storage SDK.

### Known bugs / risks

- None specific to the backup control plane beyond the open gaps above.

## 10. Change history

- 2026-11-03 — Initial canonical extraction.
- 2026-11-06 — Backup engine reliability implementation: `walArchiveHealthy`, `Idempotency-Key` forwarding, `/catalog` edge route.
- 2026-12-02 — Rewritten for `backup-daemon-rs`: pg-native default, 3-2-1 artifact repository with S3 credentials via `LoadCredential`, WAL ingest and `wal-fetch` contract, per-shard and object-storage drill checks, admin routes moved to `admin_extras`/`admin_operations`. Retired the `deploy/backup-daemon` TypeScript paths.

## Synthetic Seeder

> Status: `implemented` · Last verified: 2026-12-29

## 1. Purpose and scope

The synthetic seeder builds a deterministic, multi-year operational history for a designated non-production testing-server deployment wired to the Fake Payment Rails emulator. It exists so the portals, lists, filters, reconciliation, AML, operator cases, ledger checkpoints, daily-balance read models and dashboard views have realistic data without copying production records.

It owns:

- the five-layer safety gate;
- the three scale profiles and environment parsing;
- the chronological simulation clock and Libyan market seasonality;
- the nine domain generators plus route health and checkpoints;
- the in-memory 56-collection dataset;
- the topological, chunked bulk writer;
- the daily-balance and merchant/route read-model projections;
- Fake Rails transaction/event synchronization;
- KYB and reconciliation-statement enrichment through the shared object vault;
- the completed-run registry in `platform_settings`;
- the in-memory and post-seed invariant audit.

It does not own the baseline seed (reference data vs. provider blueprints) or the Fake Rails emulator implementation. Since 2026-12-17 `core-rs seed base` no longer seeds provider blueprints; the Sandbox database is provisioned by `core-rs seed sandbox-providers` (alias `seed fake-rails`), and an attested non-production testing server's Live database can be provisioned by the explicit opt-in `core-rs seed testing-live-providers` (alias `testing-live-emulators`) or by configuring emulated integrations through the normal admin integration flow. The seed is optional and must never run against production.

The implementation is the Rust binary command `core-rs seed synthetic` (`bins/core-rs/src/synthetic_seed`, about 14k lines). The CLI uses the already-loaded `CoreConfig` to re-verify the signed testing-server attestation at run time and derive the policy context (`execute_verified`). `pgctl up` runs it in Stage 13c after Nginx and provider bootstrap; `pgctl release` does not execute the seeder.

## 2. Design intent (extracted and synthesized from ./design)

The historical seeder specification describes:

- a test-server-only seeder guarded by an explicit environment declaration and a live Fake Rails handshake;
- three scale profiles (COMPACT, STANDARD, STRESS) with a multi-year span;
- realistic Libyan market seasonality: weekday/weekend rhythm, Ramadan/Eid peaks, salary-day spikes and historical outages;
- coverage of the entire schema, including every attempt state, ledger templates, checkpoints, reconciliation, disputes, AML and maker-checker queues;
- a two-phase design: build an in-memory chronological graph, then bulk-write it in foreign-key order;
- Fake Rails bulk synchronization so inquiries, refunds and statement reconciliation hit the emulator coherently;
- encrypted KYB document payloads, not fake plaintext;
- a post-seed audit that proves zero ledger drift and balanced entries.

The implementation keeps the two-phase design, the safety gate and the audit. Differences:

- the dataset has 56 collections; 48 are written by the `WRITE_ORDER`, and two more tables (`gl_account_shards`, `gl_shard_checkpoints`) are upserted after the journal lines, for 50 written tables;
- the safety gate derives the declared testing-server state from the verified runtime policy context, checks the database execution-plane row/flags and inspects only emulated provider gateways/hosts; the bulk writer is not transactional;
- `amlCases`/`reconciliationItems` are bounds, not exact counts.

## 3. As-built architecture

### 3.1 Safety gate

`synthetic_seed/safety.rs` implements five checks before any context is created, plus a database-plane check before writes:

1. The CLI `seed synthetic` uses `CoreConfig::runtime_policy_context(now)` (signed Ed25519 testing-server attestation re-verified on every call for signature, keyring, deployment binding and expiry) and `SafetyConfig::apply_verified_policy` so raw `TESTING_SERVER=true` in an unverified environment cannot unlock Live emulated seeding. Production or an invalid/expired attestation fails closed (`SEEDER_BLOCKED_PRODUCTION`/`SEEDER_BLOCKED_NOT_TEST_SERVER`); the legacy `IS_TEST_SERVER` alias is honoured only for unverified test fixtures and never unlocks production.
2. The shared provider policy allows `EMULATED` providers for the deployment environment + execution plane (`EXECUTION_PLANE`, default `LIVE`).
3. `FAKE_RAILS_ENABLED === "true"` and `FAKE_RAILS_PUBLIC_BASE_URL` is set — otherwise `SEEDER_BLOCKED_FAKE_RAILS_DISABLED`.
4. `FAKE_RAILS_ALLOWED_HOSTS` is non-empty and every configured emulated gateway base URL host is in that set (`SEEDER_BLOCKED_EXTERNAL_HOST_DETECTED`; invalid URLs/empty baseline fail closed). The reference loader only selects `EMULATED_FAKE_RAILS`/`EMULATOR` gateways and their target-plane children; official production/sandbox gateways are not used as synthetic baseline.
5. A live `POST /portal-api/internal/seeder-handshake` with `x-fake-rails-seeder-token` and `x-pg-plane` must return `ok=true`, `ready=true` and `executionPlane` equal to the target plane within 10 seconds (`SEEDER_BLOCKED_FAKE_RAILS_UNREACHABLE`, `SEEDER_BLOCKED_FAKE_RAILS_NOT_READY`, `SEEDER_BLOCKED_FAKE_RAILS_PLANE_MISMATCH`). The client supports `http://` and internal-CA `https://`; missing/invalid CA fails closed and never disables certificate verification.

Before any write, `assert_database_plane` reads `system_execution_plane(id=1)` and requires `plane` to equal `EXECUTION_PLANE` and (for Live) `allow_fake_rails=true` (`SEEDER_BLOCKED_DATABASE_PLANE` / `SEEDER_BLOCKED_DATABASE_PLANE_FLAGS`). The baseline pre-flight requires at least one emulated gateway/version, an ACTIVE route and a non-revoked PLATFORM credential set for that plane (`SEEDER_BLOCKED_NO_EMULATED_PROVIDER_BASELINE`, naming `core-rs seed testing-live-providers` or `core-rs seed sandbox-providers`). `--dry-run` runs layers 1–4 and the baseline check without writing or calling the handshake.

The CLI never exposes `TESTING_SERVER`, `IS_TEST_SERVER`, `NODE_ENV` or the Fake Rails variables as flags: a command line must not be able to declare a production host a test server. `--skip-fake-rails-sync` skips only layer 5 and the bulk sync; layers 1–4, the DB plane check and the emulated baseline stay mandatory.

The gate does not inspect the database hostname (it verifies the database's own plane metadata/flags); rows in the seeder dataset are bound to the target plane: `gateway_environments.env`, `gateway_auth.env`, `credential_sets.env`, `confirmation_channels.execution_plane`, `payment_links.env`, `payment_attempts.env` and `access_tokens.env` all carry the target plane so the plane-fence triggers accept them and a Live/Sandbox run cannot mix environments.

### 3.2 Configuration and profiles

`synthetic_seed/config.rs` defines:

- `SyntheticProfile = COMPACT | STANDARD | STRESS`;
- 19 `ProfileVolumes` fields;
- `PROFILES` with the three volume sets (byte-identical to the historical table);
- `SyntheticSeedOptions::from_env()` reading `SYNTHETIC_SEED_PROFILE` (or `SYNTHETIC_DATA_PROFILE`), `SYNTHETIC_SEED_KEY` (or `SYNTHETIC_DATA_SEED`), `SYNTHETIC_DATA_NAMESPACE`, `SYNTHETIC_SEED_YEARS_SPAN`/`SYNTHETIC_YEARS_SPAN`/`SYNTHETIC_DATA_YEARS`, `SYNTHETIC_SEED_VERBOSE` and `SEED_PLAINTEXT_SECRETS`/`SYNTHETIC_SEED_PLAINTEXT`.

| Profile | Merchants | Payment links | Attempts | Recon items | Operator cases | Approvals | Years |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| COMPACT | 65 | 8,500 | 15,000 | 12,000 | 450 | 160 | 3.5 |
| STANDARD | 250 | 65,000 | 120,000 | 95,000 | 2,900 | 900 | 3.5 |
| STRESS | 1,200 | 280,000 | 500,000 | 400,000 | 11,500 | 4,000 | 4.0 |

Every volume field drives generation directly. `yearsSpan` is used by the timeline; the value must be a number in (0, 10]. `--dry-run` validates the options, schema version, marker and safety layers 1–4 and writes nothing. `--reset-marker` deletes only the completed-run marker before the skip check (never generated rows). `--finalize-existing` verifies a history that was written by an interrupted run but never marked complete: it removes orphan attempt groups (a group with no attempt is never valid), checks the database ledger/referential invariants and records the marker with the database counts instead of generating a second history. `--plaintext` stores derived sensitive columns in clear text for a lab without a Vault key; it is refused when `NODE_ENV=production` and the safety gate still applies. Per-volume flags (`--merchants`, `--attempts`, …) are a Rust lab addition; any explicit flag makes the whole volume table explicit.

### 3.3 Context and ID factory

`createContext` loads existing references (gateways, versions, rails, routes, credentials, GL accounts, admin users, statement sources), builds a seeded PRNG from `seedKey`, builds the timeline, creates an empty dataset and creates the id factory.

Ids are `<8 hex>-<4 hex>-7<3 hex>-8<3 hex>-<12 hex counter>` where the first 64 bits come from `sha256(namespace, seedKey)`. Two different keys or namespaces therefore never collide while a run stays deterministic. Rows keep unique keys that matter for re-runs (`seed_key` of GL accounts and commission profiles, e-mails, references) namespaced by seed key as well.

`SeedReferences.gatewayStateKeys` maps each gateway code to the attempt-state variables its flows read. Generator 04 writes them into the encrypted `context_ciphertext` of every attempt that reached the gateway (`order_id`, `payment_id`, `payment_uuid`, `transfer_uuid`, `request_id` carry the provider reference; `MerchantReference`, `AmountTrxn` and `SecureHash` carry the real reference, wire amount and a hash). Without them, a seeded in-flight attempt fails the ExpirySweeper/PollWorker inquiry with `URL parameter 'order_id' is missing`.

### 3.4 Timeline

`synthetic_seed/timeline.rs`:

- `build_timeline(now, yearsSpan)` sets `start = now - round(yearsSpan * 12) months` at 08:00 Tripoli and `end = now`;
- `adoptionMultiplier` grows from 1.0 to 8.0 over the span;
- `dayVolumeMultiplier` applies Friday 0.72, Saturday 1.05, salary window 1.35, Ramadan 1.8, Eid al-Adha ten-day 1.5 and the Eid trough 0.55;
- `businessHour` returns a Tripoli hour distribution that shifts Ramadan traffic after iftar and skips the Friday prayer window;
- timestamps are `Africa/Tripoli` wall-clock hours (UTC+2, no DST) stored as `hour - 2` UTC.

Seasonality tables cover 2021–2028.

### 3.5 The nine generators

| Generator | Main outputs |
| :--- | :--- |
| `g01_admin` | 13 platform staff seats and the disabled system drafter; flat authority lists and maker/checker flags from the admin plan; the drafter REUSES the runtime-created row's id (`ensureSystemAutomationUser`, canonical e-mail) instead of generating a second id for the same unique e-mail; velocity rules; AML rules whose `params` keys match the engine. |
| `g02_merchants` | Merchants with a full lifecycle (request → submission → review → proposal → decision → activation → suspension/closure), category profiles, unique phones, IBAN-shaped payout accounts, earlier rejected/expired/withdrawn join requests linked by `resubmission_of_id`, KYB chains (superseded copies, expiry, 30-day notice, duplicate-hash showcase), owners summing to 100 %, wallets + GL accounts, applications, users and identities, tokens, POS terminals for counter categories, merchant credentials, negotiated commission profiles and the historical platform default. National ids are queued for Vault encryption. |
| `g03_gateway` | Later versions next to the baseline LIVE version (ROLLED_BACK, SANDBOX_VERIFIED/DRAFT, PENDING_APPROVAL) with environments, auth, settings and evidence; webhook channels only for baseline versions without one; statement sources; route health DERIVED from the generated attempts (last 30 days). |
| `g04_links_attempts` | Heavy-tailed merchant volumes, category ticket bands, rail popularity, per-rail decline/abandon pressure; links with fee bearer, reuse and expiry; attempts built from engine-valid status paths with monotonic timestamps; pricing mirrored from checkout (`money.rs`); step logs, inbound webhooks, attempt groups; a live tail of in-flight/UNKNOWN/held attempts near `T_NOW`; late successes and SUSPENSE settlements. |
| `g05_ledger` | Confirmation, AML hold/release/void and SUSPENSE postings through the engine templates; AML hold cases; then (last, after every posting) per-shard sequencing: every line is routed with the engine's `routeLine` at its account's `shardCount` (system accounts 16, wallets 1), sequenced gaplessly per (account, shard) in posting order, shard balances/`line_seq`, and one checkpoint per shard at the end of the last complete UTC month. |
| `g06_recon` | Per-source windows fed by the settled attempts (each once); MATCHED lines carry the settled amount and fee; exceptions (mismatch, missing at gateway, missing locally, duplicate) within the operator-case budget; `SETTLEMENT_SWEEP` for platform-cleared matched lines. |
| `g07_disputes_cashouts` | Executed REFUND adjustments with `FULL_REFUND`/`INTERNAL_REFUND` journals and the REFUNDED/PARTIALLY_REFUNDED step; disputes with the reserve journal, drafted CHARGEBACK adjustments and WON/LOST outcomes; cash-outs and manual debits sized so wallets never go negative; manual credits and corrections; open refund requests. |
| `g08_aml_governance` | Onboarding/owner/periodic screenings with matches, screening AML cases, STR reports, approvals bound to real subjects with maker ≠ checker and role flags, notifications from the baseline catalogue, audit rows derived from real events, detail change logs. |
| `g09_operator_cases` | Operator cases from reconciliation exceptions, UNKNOWN/CONFLICT attempts, held/escalated payments, late successes and SUSPENSE settlements; only an UNKNOWN attempt can carry a proposed MARK_* action; maker-checker resolutions. The rows are legacy-shaped (`kind` plus links); the API classifier or `cases backfill` adds the case taxonomy. |

### 3.6 The 56 in-memory collections

`synthetic_seed/dataset.rs` defines 56 arrays:

- Identity and onboarding: `users`, `userIdentities`, `merchants`, `joinRequests`, `kybDocuments`, `beneficialOwners`, `wallets`, `glAccounts`, `applications`, `accessTokens`, `accessTokenIps`, `posTerminals`, `posScreens`, `commissionProfiles`.
- Catalogue and credentials: `credentialSets`, `gatewayVersions`, `gatewayVersionEvidence`, `gatewayEnvironments`, `gatewayAuths`, `gatewaySettings`, `confirmationChannels`, `statementSources`.
- Reference collections loaded from the baseline: `rails`, `railFields`, `railRoutes`, `widgets`, `redirects`, `pollPolicies`.
- Collection flow: `paymentLinks`, `attemptGroups`, `paymentAttempts`, `attemptStepLogs`, `inboundEvents`, `journalEntries`, `journalLines`, `gatewayHealthSamples`, `glAccountShards`.
- Reconciliation: `reconciliationRuns`, `reconciliationItems`, `disputes`, `adjustments`, `cashoutRequests`.
- Risk and governance: `amlScreenings`, `amlScreeningMatches`, `amlCases`, `regulatoryReports`, `operatorCases`, `approvalRequests`, `notifications`, `auditLogs`, `detailChangeLogs`, `velocityRules`, `amlRules`, `reportingRules`, `platformSettings`.

`gl_shard_checkpoints` is generated into a separate `checkpoints` map, not a dataset collection.

### 3.7 Bulk writer

`synthetic_seed/writer.rs` writes the dataset in topological FK order. `WRITE_ORDER` has **48 steps**; after them `gl_account_shards` and `gl_shard_checkpoints` are upserted, so a run writes **50 tables**:

- merchants before users, because users carry `merchant_id`;
- GL accounts before wallets;
- journal entries before attempts, because attempts carry `ledger_entry_id`;
- journal lines after attempts and inbound events;
- disputes and adjustments initially strip their circular references, then link them in a second pass;
- shard rows and checkpoints are written last (the shard step comes right AFTER `journal_lines`; the live checkpoint worker runs while the seeder writes, and a shard whose `line_seq` is ahead of its lines fails its proof and raises a P1 operator case);
- shard rows/checkpoints use chunked `INSERT ... ON CONFLICT DO UPDATE` over `unnest` arrays; journal lines carry `shard_id`/`shard_seq` (>= 1).

Each model is written in 250-row `INSERT … VALUES` chunks with `ON CONFLICT DO NOTHING`, skipping duplicates; shard rows and checkpoints use 2,500-row `unnest` upserts. The writer skips an empty collection. The six read-only reference collections are expected from the baseline blueprint seed. The writer fails loudly if a non-empty collection has no write spec.

`journal_lines` is the exception to chunk-level autocommit: schema 48 added the deferred `journal_entry_balanced` constraint trigger, and a 250-row chunk can end in the middle of a multi-line entry. The writer wraps every `journal_lines` chunk in one transaction so the trigger fires only after all lines of every entry are present; per-chunk commits would raise `JOURNAL_ENTRY_UNBALANCED` (net = the missing half of the straddling entry).

Reference loading is target-plane and emulated-provider scoped: `load_references` filters gateways/versions/environments/rails/routes/credentials/GL accounts/statement sources/channels/state keys to `provider_source='EMULATED_FAKE_RAILS'`, `provider_environment='EMULATOR'`, and reads `system_execution_plane.plane` to select only the matching environment/credential/channel rows. `SeederContext.execution_plane` drives every generated plane-fenced child row (`gateway_environments`, `gateway_auth`, `credential_sets`, `confirmation_channels`, `payment_links`, `payment_attempts`, `access_tokens`); `pick_route` selects only a platform credential for that plane. Without this a Live seed could trip `SANDBOX_FENCE_VIOLATION` or mix credentials.

The writer is not a transaction. A failure partway through leaves the previous chunks committed; the completed-run marker is written only at the end. Re-running the generator on such a database is **not safe**: the id sequence shifts with the wall clock, the new links collide on their unique key while their child attempt groups reference the new ids, and the run fails `attempt_groups_link_id_fkey` (observed 2026-12-14). The seeder now detects rows carrying its deterministic id prefix and refuses a second history unless `--finalize-existing` is set; that path removes orphan attempt groups, verifies the ledger/referential invariants and records the marker from the database counts. A genuinely partial graph still needs a database reset. The `journal_lines` step is the only all-in-one transaction (see the deferred balance trigger above); a custom writer must preserve that property.

**The system drafting principal.** The running core creates the non-human maker `system-drafter@payment-gateway.internal` (`ensureSystemAutomationUser`) as soon as a worker drafts a chargeback, report or ledger alert, and PostgreSQL assigns its UUID. The seeder MUST reuse that id: `runSyntheticSeeder` calls `ensureSystemAutomationUser` before `createContext` (so `loadReferences` sees the row) and `g01_admin` takes the id from the references instead of the id factory. Generating a second id for the same unique e-mail made the `users` chunk skip the row and left approvals violating `approval_requests_maker_user_id_fkey` (found 2026-11-27 on a fresh deploy whose workers booted before step 12). The constants live in `pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL` and `pg_workers::cases`, so DB-free generator tests do not import the env-bound governance module.

### 3.8 Read models and daily balances

The seeder appends `journal_lines` directly; it does not run the posting path. After the bulk write it:

- rebuilds `rm_ledger_daily_balances` once from the journal with `pg_ledger::rebuild_daily_balances` (range `None..None`). Every real posting updates the projection inline in its own transaction, so this is a backfill, not a second projection;
- projects `rm_merchant_daily_stats` and the route daily volumes with `write_read_models`, mirroring `projectAttemptTransition` semantics.

`core-rs ledger rebuild-daily-balances` exposes the same rebuild for repair.

### 3.9 Fake Rails synchronization

`synthetic_seed/sync.rs::fake_rails_bulk_sync` maps attempts and step logs to the Fake Rails schema and posts them in batches of 5,000:

- `POST /portal-api/internal/bulk-seed` with `x-fake-rails-seeder-token` and `x-pg-plane: <target plane>`; HTTP or internal-CA HTTPS (`FAKE_RAILS_CA_CERT_PATH`, fallback `FAKE_RAILS_CONTROL_CA_PATH`) with no redirects, no ambient proxy and an 8 MiB response cap;
- transactions first, then events;
- status mapping from core statuses to Fake Rails statuses (`SUCCEEDED`/`PARTIALLY_REFUNDED`/`DISPUTED` → `PAID`, `REFUNDED` → `REFUNDED`, in-flight and `UNKNOWN` → `INITIATED`/`AWAITING_ACTION`); BLOCKED and never-dispatched attempts are not synced; an `UNKNOWN` attempt gets `inquiry_override_status` = the recorded gateway truth (`PAID` or `FAILED`), so "Inquire now" resolves it;
- provider references, OTP code selection, amounts, timestamps and gateway/rail codes;
- the Live/Sandbox plane header is set so a Live history lands in the Live emulator store.

Fake Rails stores the history in the plane namespace (`x-pg-plane` from the seeding plane) so "Inquire now" on a seeded UNKNOWN attempt, refunds on seeded successes and statement reconciliation return coherent answers. Fake Rails `seeder-handshake` counts transactions for that plane (`WHERE execution_plane = ?`) and returns `executionPlane`; credential issuance/verification also carry the target plane. The sync does not create refunds, disputes or cash-out records in Fake Rails; those remain core-side histories.

### 3.10 KYB and reconciliation-statement enrichment

`synthetic_seed/enrich.rs` runs after the bulk write and adds data the synchronous generators cannot produce:

- generates a tiny valid PDF preview per KYB document, encrypts it with the Vault and uploads it to the shared object vault (`KYB_DOCUMENTS`), binding the object;
- sets `originalFileName`/`uploadedById` where missing;
- creates missing required documents for ACTIVE merchants according to `readRequiredDocuments`;
- creates owner `OWNER_ID` documents for active beneficial owners;
- sets `nextKybReviewAt` for ACTIVE merchants that lack one;
- creates periodic revalidation requests and sets those merchants to `KYB PENDING`;
- stages synthetic reconciliation statement CSVs in the vault and binds them to their `reconciliation_runs` rows, so the reconciliation download and parse paths have real files.

Unlike the base generators, this enrichment uses the real Vault and object-storage client. The operator must pass `OBJECT_STORAGE_DAEMON_URL`, the mTLS client certificate/key, the CA, `OBJECT_STORAGE_KEK_KEYRING` and `OBJECT_STORAGE_ACTIVE_KEK_VERSION`. If those are omitted the client falls back to the local `/tmp/pg-object-storage-dev` filesystem store, the blobs are sealed with a different KEK, and a later backup/restore drill fails its object-storage decryption check even though the database write succeeded. The verified local COMPACT run with the daemon environment produced 616 ACTIVE blobs and a passing object-storage drill (616/616 restored, 10/10 samples).

### 3.11 Completed-run registry

`synthetic_seed/registry.rs` stores a `PlatformSetting`:

- scope `SYNTHETIC_SEED`;
- key `synthetic.seed.completed:<seedKey>`;
- value includes seed key, namespace, profile, years span, completion time and optional attempt/journal/drift counts.

`runSyntheticSeeder` checks `find_completed_seed_run` before the safety gate. A completed key is skipped with a message. `find_other_completed_seed_run` also skips, with an explanatory message, when a completed run exists under a *different* key in the same namespace: generated rows carry key-independent unique values (e-mails), so a second history cannot be layered. Keep the existing key or reset the database to reseed. A failed or interrupted run never writes the marker; a retry detects the existing rows and either refuses (default) or runs the `--finalize-existing` recovery path (orphan-group cleanup, database invariants, marker from DB counts). `record_completed_seed_run` upserts version 1.

### 3.12 Post-seed audit

`synthetic_seed/invariants.rs` + `audit.rs` run `audit_in_memory` on the graph before the write (a violation aborts) and `post_seed_audit` after it, then compares the database with the dataset. Exact money (BigInt scaled by 10^4) is used throughout. It asserts, per rule name:

- **relations**: every foreign key (`FK_EDGES`, 78 edges incl. baseline references) points at an existing row; wallet GL account is the merchant's `MERCHANT_WALLET`; link wallet/application/merchant coherence; unique ids, e-mails, references, idempotency keys, journal `(ref_type, ref_id)`, dispute `(gateway, ref)`;
- **ledger**: every entry balanced, every line > 0 and 4-decimal, system drift exactly 0, lines dated like their entry, nothing in the future; per shard (`shard.seq-gapless`) the sequence `1..line_seq` is present exactly once and `line_seq` = the line count, (`shard.sum`) the shard balance = the signed sum of ALL its lines, (`shard.checkpoint-live`) shard balance = `checkpoint_balance` + the lines after `checkpoint_seq` (checkpointed lines exactly those at or before the cut, a prefix of the sequence, the cut not in the future);
- **settlement math**: wallet credit = `net_merchant_amount`, income credit = commission, fee accrual = gateway fee, MERCHANT_DIRECT never credits a wallet, the credited wallet is the link's wallet;
- **lifecycle**: each attempt's path is made of engine transitions (`lifecycle.rs`), starts at CREATED/BLOCKED, ends at its status, timestamps monotonic and ≤ `T_NOW`, `terminal_at` iff terminal, in-flight attempts still inside their TTL, amounts consistent with the fee-bearer breakdown, settled amount only on settled statuses, ledger entry only on settled attempts and unique;
- **links**: `confirmed_count`/`active_locked_count` equal the attempts, no slot overflow, COMPLETED exactly when full, no stale PENDING, attempt-group success counts;
- **governance**: maker ≠ checker, maker `is_maker`, checker `is_checker`, decided approvals have a checker, pending ones none; adjustments executed iff journaled, refunds ≤ charge, REFUNDED iff refunds sum to the charge, dispute ↔ adjustment bidirectional and consistent with status, cash-outs linked, wallets never below `-negative_balance_ceiling` at any instant, reconciliation stats and windows;
- **time**: no `created_at` after `T_NOW`, `updated_at ≥ created_at` everywhere;
- **volumes**: every profile field equals the generated count when feasible; business-hour share, negative wallets and volume ratios are reported as metrics;
- **operator cases**: the case audit (evidence, backlinks, maker-checker, SLA timestamps, duplicates).

After the write, `post_seed_audit` asserts that the database row counts of attempts, journal entries, journal lines, links, merchants, adjustments and disputes equal the dataset (a skipped duplicate is a failure) and that the SQL ledger drift and unbalanced-entry count are zero.

### 3.13 Execution flow

`synthetic_seed/runner.rs`:

1. load config;
2. `ensureSchemaVersion()`;
3. skip when the seed key (or another key in the namespace) already completed;
4. run the verified safety gate (attestation policy context, DB plane flags) and print Fake Rails plane health;
5. resolve the runtime system-automation principal, then load references and reject empty gateways/rails;
6. run the generators in order: admin → merchants → gateway → links/attempts → route health → ledger → reconciliation → disputes/cash-outs/adjustments → AML/governance → operator cases → checkpoints (every posting is final before the shard balances are computed);
7. run the in-memory audit and fail on any violation;
8. encrypt every pending sensitive column with the Vault (or plaintext with `--plaintext`), then bulk-write;
9. rebuild the daily-balance projection, project the `rm_*` read models, attach reconciliation statements, enrich KYB documents;
10. sync transactions/events to Fake Rails;
11. run the post-seed audit (database/dataset equality + SQL drift) and fail on any violation;
12. record the completed run.

The console summary reports profile, span, phase timings, rows written, KYB/statement enrichment counts, Fake Rails sync counts and final attempts/journal lines/drift.

## 4. Contracts and invariants

- The seeder must never run unless a non-production signed testing-server attestation is verified through `CoreConfig`, the database execution plane matches `EXECUTION_PLANE` (and Live has `allow_fake_rails=true`), Fake Rails is enabled with a public URL, every emulated gateway host is allowed and the plane-checked live handshake succeeds. Legacy `IS_TEST_SERVER` is only a deploy/config alias outside production.
- The seeder requires the baseline seed (platform reference data, GL accounts, statement sources, settings) and an emulated provider baseline: `seed testing-live-providers` (20 emulator families on an attested non-production testing-server Live database via explicit opt-in) or `seed sandbox-providers` (20 emulator families on Sandbox), or equivalent admin-configured emulated providers. Empty/emulated-missing gateways or rails abort before writes.
- The dataset must be deterministic for a given `seedKey`, profile and current time. The PRNG and the chronological clock are seeded from the key.
- The generated ledger must satisfy `SUM(DEBIT) = SUM(CREDIT)` per entry and system-wide, exactly.
- Every SUCCEEDED attempt must have a journal entry; attempts in flight must match each link's `active_locked_count`.
- Every non-MATCHED reconciliation item must have a candidate operator case.
- Maker-checker approvals must have `makerUserId <> checkerUserId`, an `is_maker` maker and an `is_checker` checker.
- The full invariant list of section 3.12 holds before any row is written and again after the write.
- All linked evidence (attempt, reconciliation item, confirmation channel, inbound event) must exist and be consistent.
- The completed-run marker is written only after the post-seed audit passes.
- Re-running the same seed key is a no-op. Ids and unique keys are namespaced by seed key; a different key adds a parallel history and fails loudly on a non-empty database.
- `--dry-run` writes nothing; `--reset-marker` never deletes generated rows.

## 5. Data / API / config / deployment surface

### Commands

```bash
backend-rs/target/release/core-rs seed testing-live-providers
core-rs seed synthetic --profile COMPACT --seed-key lab-1
core-rs seed synthetic --dry-run
core-rs seed synthetic --seed-key lab-1 --reset-marker
core-rs ledger rebuild-daily-balances
```

The deploy engine runs the same command with environment-derived options.

### Environment

| Key | Purpose |
| :--- | :--- |
| `TESTING_SERVER` | Must be `true` (non-production designation; canonical key) |
| `DEPLOYMENT_ENV` / `ENVIRONMENT` | Non-production deployment profile; production is always refused (legacy `IS_TEST_SERVER` alias only outside production) |
| `FAKE_RAILS_ENABLED` | Must be `true` |
| `FAKE_RAILS_PUBLIC_BASE_URL` | Public emulator base URL |
| `IS_TEST_SERVER` | Deprecated non-production alias; `FAKE_RAILS_ALLOW_IN_PRODUCTION` is ignored |
| `FAKE_RAILS_ALLOWED_HOSTS` | Comma-separated allowed emulator hosts |
| `FAKE_RAILS_SEEDER_TOKEN` | Shared handshake/bulk-seed token |
| `SYNTHETIC_SEED_PROFILE` | `COMPACT`, `STANDARD`, `STRESS`; an unknown value is a typed error |
| `SYNTHETIC_SEED_KEY` | Completed-run key and PRNG seed |
| `SYNTHETIC_DATA_NAMESPACE` | Namespace used in ids/e-mails/references (default `synthv1`) |
| `SYNTHETIC_SEED_YEARS_SPAN` / `SYNTHETIC_YEARS_SPAN` | Timeline span |
| `SYNTHETIC_SEED_VERBOSE` | Prints per-model written counts |
| `SEED_PLAINTEXT_SECRETS` / `SYNTHETIC_SEED_PLAINTEXT` | Development-only plaintext sensitive columns |
| `SYNTHETIC_SEED_DB_TESTS` | Opts the live COMPACT fixture test in |
| `KMS_MASTER_KEY` / `OBJECT_STORAGE_KEK_KEYRING` | Vault and object-vault keys for enrichment |

### Deploy surface

`pg-deploy-config`/`pg-deploy-plan` define `RUN_SYNTHETIC_HISTORY_SEED`, `SYNTHETIC_SEED_PROFILE`, `SYNTHETIC_SEED_KEY`, `SYNTHETIC_YEARS_SPAN` and `SEED_TESTING_LIVE_EMULATORS`, with validation that the synthetic run requires non-production `TESTING_SERVER=true`, shared policy allowance and Fake Rails enabled (production is always refused; no production override). `seed.testing_live_emulators` defaults false; setting it in production fails `TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`, and without a testing server fails `TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`. `pgctl up` Stage 13a runs the Sandbox provider seed, Stage 13b runs `seed testing-live-providers` when the flag is enabled, and Stage 13c runs `seed synthetic` after Nginx/provider bootstrap; the deploy config declares the flags in `run_fingerprint`. The historical one-hour deploy timeout and “last lines” logging were part of the retired TypeScript deploy engine.

### Fake Rails endpoints

- `POST /portal-api/internal/seeder-handshake`
- `POST /portal-api/internal/bulk-seed`

Both require the seeder token and are implemented in `fake-rails-rs`.

## 6. Operational usage

- Provision a test server, install Fake Rails (dedicated PostgreSQL store via the deploy or launcher), run the baseline seed; `pgctl up` provisions `seed sandbox-providers` on the Sandbox database and, with explicit `SEED_TESTING_LIVE_EMULATORS=true` (or `pgctl up --with-testing-live-emulator`) on an attested non-production testing server, runs `seed testing-live-providers` against the Live database (20 emulator families each). Manual operators can run the same commands directly.
- Set `TESTING_SERVER=true` on a non-production deployment, `FAKE_RAILS_ENABLED=true`, `FAKE_RAILS_PUBLIC_BASE_URL`, `FAKE_RAILS_ALLOWED_HOSTS`, a strong `FAKE_RAILS_SEEDER_TOKEN` and the `SYNTHETIC_*` controls; the synthetic run needs `RUN_SYNTHETIC_HISTORY_SEED=true` and, for a fresh Live testing server, `SEED_TESTING_LIVE_EMULATORS=true`.
- Choose `COMPACT` for a laptop, `STANDARD` for a shared test host and `STRESS` only with enough disk, memory and time. The deploy step allows up to one hour.
- Use a new `SYNTHETIC_SEED_KEY` for every intentionally distinct history. Reusing a key is a no-op; changing the key does not clean the previous synthetic rows.
- Run `core-rs seed synthetic` (or the deploy). Watch the phase timings and the final audit line. A nonzero drift, unbalanced entries, succeeded-without-ledger count or slot violation aborts before the completion marker.
- If Fake Rails sync or the object-storage enrichment fails after the database write, fix the dependency and rerun with `--finalize-existing` (or set `SYNTHETIC_SEED_FINALIZE_EXISTING=true` in the deployment document). The graph is already written; the seeder verifies it, removes any orphan attempt groups left by a retry, and records the marker. Without that flag it refuses to layer a second history.
- To rebuild cleanly, recreate the database and rerun the baseline seed, the Sandbox provider/bootstrap stage (`seed sandbox-providers` on the Sandbox DB or normal admin configuration on a testing-server Live DB) and the synthetic seeder. Deleting only the marker is not a clean rebuild because the old synthetic rows remain.
- The deploy `orchestrate.rs` Stage 13a/13b/13c and both local launchers seed Sandbox providers always and Live testing emulators only behind the explicit attestation-gated flag; fake-rails control/handshake/sync carry the target plane. `pgctl verify` requires the 20-family Sandbox seed and either zero Live emulated rows or, when enabled, 20 Live families/routes/LIVE credentials.
- Do not run the seeder against a production database or a non-Fake-Rails gateway set.
- To give the Sandbox plane a copy of operator-customised reference data, use `pgctl sandbox sync` (Live → Sandbox, audited and plane-fenced). The seeder is for synthetic operational history, not for copying live reference configuration.

## 7. Status and deviations

### Implemented

- Five-layer safety gate with verified attestation policy context, DB execution-plane/flag check and plane-checked live Fake Rails handshake (HTTP or internal-CA HTTPS).
- Three profiles, a deterministic PRNG and a multi-year Tripoli timeline.
- Nine generators covering admin/staff, merchant/onboarding, gateway lifecycle, links/attempts, ledger/checkpoints, reconciliation, disputes/cash-outs/adjustments, AML/governance and operator cases.
- 56 in-memory collections and a 48-step topological writer plus two projection tables.
- Daily-balance rebuild and `rm_*` read-model projection.
- Fake Rails transaction/event synchronization in 5,000-row batches.
- Vault/object-storage KYB and reconciliation-statement enrichment.
- Completed-run registry in `platform_settings`.
- In-memory and post-seed invariant audits.
- CLI with dry-run, reset-marker, finalize-existing, plaintext, skip-sync and lab volume overrides.
- Deploy config import (profile/key/span flags, `seed.testing_live_emulators`/`SEED_TESTING_LIVE_EMULATORS`) and safety validation; Stage 13b Live provider bootstrap and Stage 13c synthetic ordering.
- Live COMPACT and STANDARD runs (STANDARD: 1.4M rows, 119k attempts, 535k journal lines, drift 0).

### Partial

- Collection coverage: 48 write steps plus two upserted projection tables; the six reference collections come from the baseline.
- Notifications use the baseline catalogue codes only where a template for the channel/language exists; the seeder creates no templates.
- Safety: the gate checks the declared test flag and gateway hosts, not the database host or existing data.
- Baseline versions are not backdated.
- The live COMPACT fixture test is opt-in; CI without `SYNTHETIC_SEED_DB_TESTS` exercises only the DB-free path.

### Known bugs / risks

- The bulk writer is not transactional. An interrupted run leaves partial rows; the retry skips duplicates and the post-seed audit fails loudly instead of passing silently.
- The seeder does not clear previously seeded rows. A rebuild requires a database reset.
- Seeding is not idempotent across seed keys: ids are namespaced by key but e-mails, phones and similar unique values derive from the index and namespace. A second key on a non-empty database fails the post-seed audit and leaves partial rows.
- Engine observations found while mirroring rules (the seeder works around them; not changed here): INTERNAL rails with a payer surcharge cannot balance; AML release books no gateway fee accrual; the ledger resolver credits the merchant's first wallet; the refund commission split is not rounded to 4 decimals; the guard writes BLOCKED attempts with the real bearer's amounts; settlement sweeps dedupe by batch reference.
- The object-storage enrichment needs a Vault key and a reachable vault; without them the run fails after the database write (the rows remain and the marker is absent, so a retry after fixing the client is possible).

## 8. Verification and tests

Relevant test files:

- `backend-rs/bins/core-rs/src/synthetic_seed/**` — DB-free unit tests over config, ids, PRNG, timeline, money, lifecycle, ledger templates, writer order, invariants and the nine generators; the `db_tests.rs` COMPACT fixture is opt-in and runs the real writer, vault enrichment and audit.
- `backend-rs/bins/core-rs/tests/seed_base_db.rs` — live baseline seed checks.
- `backend-rs/bins/fake-rails-rs/tests/**` — seeder handshake and bulk-seed endpoints.
- The full workspace suite reports 5,301 passed / 3 skipped; the synthetic seeder's DB fixture is one of the skip candidates without `SYNTHETIC_SEED_DB_TESTS`.

Commands:

```bash
cd backend-rs && cargo test -p core-rs synthetic_seed
cd backend-rs && SYNTHETIC_SEED_DB_TESTS=1 DATABASE_URL=... cargo test -p core-rs synthetic_seed::db_tests
cd backend-rs && cargo test -p fake-rails-rs
cd backend-rs && cargo run -p core-rs -- seed synthetic --dry-run
```

## 9. Source references

### Old design sections

- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#executive-summary--architectural-vision`
- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#1-pre-flight-safety-gate--fake-rails-dependency-verification`
- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#2-chronological-simulation-engine--volume-scaling-profiles`
- `design/04-fake-rails-and-seeder/synthetic_operational_data_seeder_architecture.md#4-two-phase-seeder-execution--fake-rails-bulk-synchronization-pipeline`
- `design/00-process/blueprint-management.md#5-documentation-corrections-backlog`

### Code paths

- `backend-rs/bins/core-rs/src/synthetic_seed/{runner,config,safety,context,dataset,timeline,prng,builders,ids,registry,audit,invariants,enrich,sync,writer,cli}.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/{g01_admin,g02_merchants,g03_gateway,g04_links_attempts,g05_ledger,g06_recon,g07_disputes_cashouts,g08_aml_governance,g09_operator_cases}.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/{ledger,ledger_templates,lifecycle,money,objstore,catalog}.rs`
- `backend-rs/crates/pg-ledger/src/projection.rs`
- `backend-rs/bins/core-rs/src/seed/**`
- `backend-rs/bins/fake-rails-rs/src/**`
- `backend-rs/crates/pg-deploy-config/src/**`, `backend-rs/crates/pg-deploy-plan/src/**`

### Generated appendices

- `project-design/appendices/schema-catalog.md` — models targeted by the seeder
- `project-design/appendices/env-and-config-matrix.md` — synthetic seeder and Fake Rails keys
- `project-design/appendices/test-inventory.md` — seeder test files and skip conditions

## 10. Change history

- 2026-11-03 — Initial canonical extraction. Records the safety gate, profiles, nine generators, 55 collections, 49-model bulk writer, timeline, Fake Rails sync, KYB enrichment, run registry, post-seed audit and the unused volumes/template coverage/ciphertext/authority/deploy mismatch issues.
- 2026-11-04 — Realism rework: engine-template ledger, lifecycle-valid attempts, profile volumes drive generation, Tripoli time, Vault-encrypted columns, approvals bound to real subjects, namespaced ids, derived route health, read models, full invariant suite and DB/dataset equality.
- 2026-11-27 — Fixed the `approval_requests_maker_user_id_fkey` failure on a fresh deploy by reusing the runtime system-drafter id.
- 2026-12-02 — Rewritten for the Rust seeder: `core-rs seed synthetic`, 56 collections / 48 write steps + 2 projection tables, daily-balance rebuild, object-vault statement/KYB enrichment, CLI safety and the opt-in DB fixture. Retired all `core-back/prisma/syntheticSeeder` paths.
- 2026-12-17 — documentation updated for the provider redesign: testing-server naming, Sandbox-only provider seed (`seed sandbox-providers`, 20 emulator families with independent Vault-sealed credentials), dedicated Fake Rails PostgreSQL store, plane-scoped Fake Rails sync; synthetic seeder itself unchanged and still requires the testing-server gate.
- 2026-12-17 (audit remediation verification) — `seed sandbox-providers` verification: `core-rs --lib seed::` pass; fresh PG `seed_base_db` (2) and `seed_sandbox_providers_db` (1) pass covering 20 families, idempotency, credential issue/verify, operator preservation, collision skip, LIVE refusal and base credential safety; `provider-contracts build --check` pass; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored).
- 2026-12-03 — Plane-aware credentials (`credential_sets.env` filtered by `system_execution_plane`) and a single transaction for the `journal_lines` step so the deferred balanced-entry trigger accepts chunk boundaries. Verified a COMPACT run through the real object vault: 14,831 attempts, 62,047 journal lines, 0 drift, 0 unbalanced entries, 616 ACTIVE blobs, Fake Rails sync 14,197 transactions / 37,296 events.

- 2026-12-20 (testing-live emulator & synthetic seed) — `seed testing-live-providers` (alias `testing-live-emulators`) provisions the 20 emulated provider families into an attested non-production testing-server Live database with DB plane/`allow_fake_rails` and runtime attestation guards; `SEED_TESTING_LIVE_EMULATORS`/`--with-testing-live-emulator` validation and deploy Stage 13b/13c ordering; synthetic seeder uses verified `CoreConfig` policy context, DB plane check, strict emulated baseline filtering/pre-flight, plane-scoped generator output, and HTTP/internal-CA HTTPS Fake Rails sync with `x-pg-plane`; Fake Rails handshake counts per plane and returns `executionPlane`. Verified: `pg-deploy-config` 123; `pgctl` 553; `core-rs synthetic_seed` 116 + DB COMPACT fixture; `seed_sandbox_providers_db` 2 (Live testing-server + Sandbox); `fake-rails-rs` handshake/bulk-seed plane tests; `pg-egress` extra-header token/gateway propagation and `pg-flow-engine` emulated-plane selection tests. Local single-host update deployment evidence recorded in `project-design/TRACKER.md`; destructive fresh/`--force-fresh` verification remains pending explicit approval.

## 2026-12-29 — Financial integrity hardening

- `synthetic_seed/{writer,ledger,runner,audit}.rs` now defaults seeded GL accounts to `shard_count = 64`, uses `ON CONFLICT DO NOTHING` (never overwriting live wallet/shard state), refuses non-empty databases and verifies ledger parity in the post-seed audit.

## Tests and Benchmarks

> Status: `partial` · Last verified: 2026-12-23

## 1. Purpose and scope

This part documents the verification surface of the repository: what suites exist, what they actually exercise, which suites require PostgreSQL/Redis/browsers/live hosts, which suites skip silently, and which benchmark claims are not backed by executable tests.

It covers:

- the Rust workspace (`backend-rs`): 31 crates and 9 binaries;
- golden vectors, route inventory and the live-shadow/VM lab;
- the live-shadow runner, the VM lab and the allocator benchmark;
- `packages/ui` and the four portals;
- `tests/**` — Playwright E2E and Vitest unit suites;
- `uat-studio`;
- `scripts/run-benchmarks.sh` and `scripts/run-exhaustive-suite.sh`.

It does not define product behaviour. It records whether the behaviour described in the other parts has executable proof, and where that proof is weaker than the historical test plan.

## 2. Design intent (extracted and synthesized from ./design)

The historical master exhaustive test plan targets roughly 38,500 test cases/assertions across 11 suites:

1. schema, models, enums, FKs, triggers and indexes;
2. ledger templates, fee bearers, commission hierarchy and a 10,000-iteration money fuzzer;
3. transform pipeline, selectors, URL compiler and crypto lab;
4. 20 gateways × phases × 24 chaos scenarios;
5. API/RBAC/IDOR/schema/mTLS matrix;
6. concurrency, slot locks and multi-worker clusters;
7. onboarding, KYB, AML, disputes, reconciliation and go-live gates;
8. 140 edge cases, 24 STRIDE threats and 15 safeguards;
9. PostgreSQL storage engine, replicas, audit/log DBs, backups and restore drills;
10. full-surface Playwright UI, filter, dialog, RTL/LTR and geometry matrix;
11. cross-service E2E journeys, synthetic seeder and deploy engine.

The 2026-12-02 gate recorded **5,301 Rust tests** (plus 18 doc tests) on a fresh PostgreSQL 18 + Redis, 570 root Vitest tests, 437 `@pg/ui` package tests, 34 admin + 5 merchant + 3 checkout Playwright specs, 7 UAT Studio tests and the portal builds. The 2026-12-19 Round 4 serial run on fresh PostgreSQL 18.7 + Redis is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), **5,949 passed / 0 failed / 10 ignored**; includes Fake Rails PostgreSQL 13, provider conformance 11/12, egress/gateway-contract/worker-remediation/seed DB tests), with 682 root Vitest tests (62 files), 459 `@pg/ui` tests, 31 library crates including `pg-provider-policy`, `fake-rails-front` 26 unit tests, live four-portal Playwright 5/5, and Playwright mocked admin+merchant+checkout 176 passed / 11 live skips plus fake-rails exhaustive 28 pass (spec counts 41 admin / 8 merchant / 4 checkout / 6 exhaustive). The historical assertion target is not a meaningful comparison: the Rust suite is organised by crate and by binary route family, and a matrix loop can contain hundreds of assertions inside one `#[test]`.

The plan's `core-back/test/exhaustive/09-storage-backup/` directory no longer exists; storage and backup coverage lives in the real crates' `tests/` directories and the daemon suites.

## 3. As-built architecture

### 3.1 Workspace test inventory

`cargo test --workspace --no-fail-fast -- --test-threads=1` on fresh PostgreSQL 18.7 + Redis (Round 4, 2026-12-19) is green (**181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,949 passed / 0 failed / 10 ignored**; includes `fake-rails-rs` PostgreSQL 13 tests, provider conformance 11, worker/seed/egress/gateway-contract/resolver-contract tests and the deploy crates); the 2026-12-02 historical baseline was 5,301 passed / 3 skipped / 0 failed across 133 test binaries. Doc tests were run historically (18 doc tests); opt-in lab/PITR tests are `#[ignore]`d and require host PostgreSQL binaries or an explicit database.

| Area | Where | What it proves |
| :--- | :--- | :--- |
| Pure domain/adapter crates | `crates/pg-types`, `pg-crypto`, `pg-search`, `pg-domain-*`, `pg-ledger`, `pg-flow-engine`, `pg-guard`, `pg-gov-exec`, `pg-report-engine`, `pg-compliance`, `pg-office`, `pg-spec-importer`, `pg-objstore`, `pg-deploy-config` | parsers, money/decimal, crypto vectors, report AST/compiler/verifier, guard stages, governance dispatch, schema/deploy planning |
| Database and service crates | `crates/pg-db/tests/live_pg.rs`, `crates/pg-ledger/tests/live_pg.rs` | pool pinning, leader election, list/cursor queries, RLS, outbox/audit UoW, ledger balance/shard/idempotency/repair |
| Core binary | `bins/core-rs/src/**` (unit/integration modules) and `bins/core-rs/tests/*.rs` | route contracts, auth/authority matrices, checkout money path, report routes (including DB-backed SERVER_PDF 501 handlers), search providers, seeder, migration/seed/migrator, route-contract checks |
| Edges | `bins/admin-edge/src/http_tests.rs`, `bins/admin-edge/src/contract_tests.rs`, `bins/merchant-edge/tests/**`, `bins/checkout-edge/tests/**` | mTLS refusal, contract translation, limiters, SSE, sandbox mirror, upload guards, error/logger, zero-trust matrix |
| Fake Rails | `bins/fake-rails-rs/tests/**` | 20 rail protocols, chaos, portal/JWT/SSE, accounts/clearing, seeder, CIDR/webhook allowlists |
| Backup daemon | `bins/backup-daemon-rs/tests/**` | config/cron/catalog/queue/server/mTLS, pg-native full/delta/WAL, WAL-G/Barman builders, object-storage manifest/drill, live PostgreSQL 18 PITR |
| Object-storage daemon | `bins/object-storage-daemon-rs` | `/v1/*` routes, traversal refusal, mTLS CN/SAN gate, `fsck` |
| `pgctl` | `bins/pgctl/src/**` | config/plan/release/PKI/storage/provision/lab/stress and `sandbox sync` (dry-run, plan and execute) |
| Golden vectors | `backend-rs/tests/golden-vectors` | 27 top-level JSON files (+18 report-transcript snapshots) / 1,523 cases (FNV, vault, pgos1, PGBKv2, sessions, API tokens, MFA, audit hashes, decimals, JS key order/dates, flow transitions, report transforms, report transcripts, academy exam, screening, templates, webhooks, Redis messages) |
| Contract gates | `bins/core-rs` (`routes`, `schema`, `migrate`), `backend-rs/tests/golden-vectors` | route policy export/check, migration lint, SQL-only-object/snapshot/codegen checks, frozen golden manifest |
| Live shadow | `backend-rs/tools/live` | release binaries on a scratch stack: health, guards, admin/merchant/checkout and object-storage request matrix (32/32 on 2026-12-01) |
| VM lab | `backend-rs/tools/lab/vm` | three Debian guests (`store`, `core`, `backup`) on an isolated L2, snapshots and generated lab configs |
| Allocator bench | `backend-rs/tools/allocator-bench` | system vs mimalloc vs jemalloc (JSON path and peak RSS) |

`backend-rs/.config/nextest.toml` keeps the heavy database families (`remaining_workers`, `db_workers`, `audit_shipper`, `one_thousand_concurrent_confirms`) in a `serial-db` group with `max-threads = 1`; the rest of the workspace runs in parallel. A `REQUIRE_DB_TESTS=1` run fails instead of skipping when PostgreSQL or Redis is absent.

### 3.2 Frontend, portal and UAT suites

- `packages/ui` — 29 test files and a typecheck; includes the governance audit (forbidden raw controls, token usage, overlay ownership), provider-identity and Vapor reactivity regressions.
- `admin-front` — `type-check`, 3 content tests + 38 Vitest tests and a production build.
- `merchant-front` — `type-check`, 23 content tests and a build.
- `checkout-front` — typecheck and build (payer flow covered by Playwright); `fake-rails-front` — typecheck, build, 26 unit tests (`bun run test:unit`: catalogue/helper coverage, readiness/deliveries/security), mocked-API Playwright 28 portal pass + surface geometry and a local live-backend browser smoke.
- `tests/unit` — 62 files / 682 pass (client registries, i18n catalogue, guide/academy content, report SDK mirror, UI authority/route maps, provider contracts, sandbox-provider UI/seed-wiring, CI content/Playwright gates and system finalization static contracts).
- `tests/e2e` — 41 admin, 8 merchant, 4 checkout and 6 exhaustive Playwright specs (including `exhaustive-fake-rails-portal.spec.ts`); `tests/e2e-live/round4-live.spec.ts` exercises the real deployed four portals (5/5 pass in Round 4, login/EN-AR/light-dark/mobile-desktop/no-overflow matrix). `playwright.config.ts` starts the four portal preview servers and mocks the APIs; `playwright.exhaustive.config.ts` covers the admin/merchant/checkout/fake-rails surface matrix; `playwright.live.config.ts` targets a deployed stack.
- `uat-studio` — The Part Wall L5: **76 tests / 6 files / 5,784 expect() calls** (2026-12-23) across `l5-server.test.ts`, `l5-datalab.test.ts`, `l5-verifiers.test.ts`, `l5-catalog.test.ts`, `l5-i18n.test.ts` and `l5-no-parity.test.ts`; the contract is 42 routes, 18 wall actions, 18 areas, 3 Data Lab actions (`prepare-case-a`, `reset-case-a`, `find-case-b`), 40 read-only verifiers, 184 terms, 8 recipes and 47/47 EN/AR chrome keys. `tests/unit/guide-academy-contracts.test.ts` pins the same counts; `design/16-uat-redesign/build/gates/gate-01`..`gate-12` drive the live/content/browser/R8 gates (gate-10 is Phase 5 evidence only).
- R8 replacement tests (2026-12-23): `bins/core-rs/tests/route_contract.rs` (mounted routes match `routes-policy.json`), `crates/pg-deploy-plan/tests/planner_expected_plan.rs` + `tests/fixtures/expected_plan/{example.env,example.plan.json}`, `crates/pg-guard/tests/resolver_contract.rs`, `crates/pg-report-engine/tests/spec_hash_contract.rs`, `crates/pg-spec-importer/tests/{schema_issue_contract,transcript_golden}.rs`, `crates/pg-workers/tests/outbox_read_model_pg.rs` (strict `REQUIRE_DB_TESTS=1`; after its SQL assertions and rollback it prints the exact marker `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2`), the DB-backed `SERVER_PDF` 501 handler tests (`admin_server_pdf_render_mode_returns_501_server_pdf_not_configured`, `merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured`), and WP-17 named DB tests: `attempt_detail_projects_enum_columns_as_text`, `transaction_list_filters_by_link_id` (`core-rs`) and `slot_commit_increments_attempt_group_success_count_once` (`pg-flow-engine/tests/adapters_db.rs`).
- `companion-app` — content check, typecheck, 72 tests and a build.

### 3.3 Schema, migration and route gates

The deploy/CI gate runs:

- `core-rs migrate lint` (83 migrations, 0 failing);
- `core-rs routes check` (672 mounted routes against `routes-policy.json`);
- `core-rs schema check-sql-objects --strict` (544 fingerprinted SQL-only objects), `schema snapshot --check`, `schema codegen --check`;
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`;
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check`.

These gates are what prevents a document count (routes, tables, migrations) from drifting silently.

### 3.4 Performance suites and benchmarks

`scripts/run-benchmarks.sh` is the storage regression runner. It requires one of `DATABASE_URL`, `POSTGRES_TEST_DATABASE_URL` or `STORAGE_TEST_DATABASE_URL`, exits 2 otherwise, sets `REQUIRE_DB_TESTS=1`, and runs:

- `cargo test --release -p pg-db --test live_pg`;
- `cargo test --release -p pg-ledger --test live_pg`;
- `cargo test --release -p core-rs --test migrate_pg --test seed_base_db --test admin_ledger`.

`BENCHMARK_FILTER` narrows the test filter. The runner is a correctness/regression gate; it prints timings but does not archive them or compare against a baseline.

`backend-rs/BENCHMARKS.md` records the measured baselines:

- **BL-1 ledger posting** (TypeScript harness against the production write path): median 1,030 posts/s at 8 posters, 632 at 32, 581 at 128 on the shared host, with p95 18.1 / 170.2 / 796.7 ms and the D1–D5 invariants passing. The Rust harness is not written yet; the Rust acceptance target (S1 ≥ 4,500/s, S2 ≤ 1.0 ms CPU/posting) is unproven.
- **BL-2 storage engine** (TypeScript suite): outbox drain 34.1 ms/1,000, audit chain append+verify 262.1 ms/1,000, Redis Lua velocity 113.6 ms/1,000.
- **BL-3…BL-9** (checkout stress, edge overhead, hot reads, memory, SSE streams, workers, deploy): not measured. BL-8 is partial (the three worker numbers above).
- **Allocator**: mimalloc is 1.02–1.65× faster on the JSON/serde path and peaks 17% lower at load; it is the chosen global allocator.

The TypeScript load harness (`test/load/ledger-load.ts`) is retired with the TypeScript backend, so a Rust ledger load runner is a missing benchmark class.

## 4. Contracts and invariants

- A test that requires PostgreSQL 18 or Redis must skip explicitly when the service is absent. It must not silently pass a mock that claims to prove live behaviour.
- `REQUIRE_DB_TESTS=1` must turn a missing service into a failure, not a skip.
- A live suite must be opt-in and must not be counted as part of the default gate.
- Performance tests must assert a finite upper bound and print the measured value; they must not assert a machine-dependent lower bound.
- Benchmark scripts must fail when no database URL is configured rather than quietly running only pure tests.
- Backup/restore tests that use fake runners must be labelled as unit tests, not restore proofs.
- UI tests that mock APIs prove rendering/navigation behaviour, not backend integration.
- Golden vectors are frozen contracts: the TypeScript generators were retired, so a deliberate wire change must update the Rust reference consumer, the vector and `MANIFEST.sha256` in one change; never hand-edit only the hash or only the vector.
- The canonical verification gate is the repository gate in `AGENTS.md`: project-design build/check, Rust fmt/clippy/test, migrate/routes, golden manifest, `@pg/ui` gates, portal builds, companion and UAT. A green exhaustive runner is not a substitute.
- Skipped database/live suites must be reported explicitly when claiming completion.

## 5. Data / API / config / deployment surface

### Commands

```bash
# Rust workspace (DB suites skip without services)
cd backend-rs && cargo test --workspace
cd backend-rs && cargo nextest run --workspace --no-fail-fast
cd backend-rs && cargo test --workspace --doc

# CI-equivalent database run
DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
AUDIT_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_audit_test \
LOG_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_log_test \
STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379 \
SCHEMA_GATE_DB_TESTS=1 REQUIRE_DB_TESTS=1 EXECUTION_PLANE=LIVE \
cargo nextest run --workspace --no-fail-fast

# Quality and contract gates
cd backend-rs && cargo fmt --all --check
cd backend-rs && cargo clippy --workspace --all-targets -- -D warnings
cd backend-rs && cargo deny check
cd backend-rs && cargo run -p core-rs -- migrate lint
cd backend-rs && cargo run -p core-rs -- routes check
cd backend-rs && cargo run -p core-rs -- schema check-sql-objects --strict
cd backend-rs && cargo run -p core-rs -- schema snapshot --check
cd backend-rs && cargo run -p core-rs -- schema codegen --check
cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256
cd backend-rs && cargo run -p core-rs -- routes export --out bins/core-rs/routes-policy.json

# Storage regression
DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
  ./scripts/run-benchmarks.sh
BENCHMARK_FILTER=pg_ledger ./scripts/run-benchmarks.sh

# Live shadow (release binaries, scratch PostgreSQL + Redis)
bun backend-rs/tools/live/run.ts

# Sandbox reference sync (dry-run by default)
cargo run -p pgctl -- sandbox sync

# VM lab
cd backend-rs/tools/lab/vm && ./up.sh --smoke

# Allocator
cd backend-rs/tools/allocator-bench && cargo bench --no-default-features

# UI and portals
bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test
cd admin-front && bun run test:unit && bun run build
cd tests && bun run test:unit
cd tests && bunx playwright test -c playwright.config.ts
cd tests && bunx playwright test -c playwright.exhaustive.config.ts
cd tests && bunx playwright test -c playwright.live.config.ts
cd uat-studio && bun test
```

### Environment

| Key | Purpose |
| :--- | :--- |
| `DATABASE_URL` | Core test database; also the default for live suites |
| `POSTGRES_TEST_DATABASE_URL` / `STORAGE_TEST_DATABASE_URL` | Alternative test databases |
| `AUDIT_DATABASE_URL` / `LOG_DATABASE_URL` | Dedicated audit/log test databases |
| `STORAGE_TEST_REDIS_URL` | Live Redis suite URL |
| `REQUIRE_DB_TESTS` | Fails instead of skipping when services are absent |
| `SCHEMA_GATE_DB_TESTS` | Enables the schema-enforcement database tests |
| `EXECUTION_PLANE` | `LIVE`/`SANDBOX` for plane-aware tests |
| `SYNTHETIC_SEED_DB_TESTS` | Opts the live COMPACT seeder fixture in |
| `BENCHMARK_FILTER` | Filters the benchmark runner's test selection |
| `BENCHMARK_COLLECTION` / `LAB_*` | Live-shadow filesystem collection, lab credentials |
| `PLAYWRIGHT_CHROME_PATH` | Optional Chromium executable |
| `FAKE_RAILS_*` / `KMS_*` / `OBJECT_STORAGE_*` | Required by live Fake Rails, seeder and object-storage tests |

### Test assets

- `backend-rs/tests/golden-vectors/**` — frozen cross-language vectors and their manifest.
- `backend-rs/tools/live/**` — live-shadow runner and its fixture/collection.
- `backend-rs/tools/lab/**` — VM lab definitions and generated configs.
- `backend-rs/tools/allocator-bench/**` — standalone criterion project.
- `tests/e2e/fixtures.ts` — Playwright API mocking and shared page fixtures.
- `tests/playwright*.config.ts` — mocked, exhaustive and live configurations.

## 6. Operational usage

- Run the smallest relevant crate or route test first, then the workspace gate.
- For a core change, run the focused crate test and `cargo test -p core-rs <module>`; if the change touches the database, run the live test with a throwaway PostgreSQL 18 + Redis and `REQUIRE_DB_TESTS=1`.
- Always state whether PostgreSQL, Redis, Chrome or a live stack were available. A skipped suite is not a passing suite.
- Before claiming exhaustive coverage, run `scripts/run-exhaustive-suite.sh` with a real database and Redis, and report skipped groups.
- For benchmarks, use a dedicated test database and stable hardware. Compare printed values with `BENCHMARKS.md`; do not treat the regression ceilings as service-level objectives.
- For UI changes, run the relevant Playwright project. The default/exhaustive configs use mocked APIs; only the live config proves cross-service behaviour.
- For backup changes, run the daemon suite and, separately, the live pg-native PITR lab; do not describe a fake-runner test as a restore proof.
- Do not add a benchmark that asserts a minimum throughput on shared CI hardware without a recorded baseline and a tolerance policy.

## 7. Status and deviations

### Implemented

- The 2026-12-02 gate recorded a 5,301-test Rust workspace across 30 crates and 9 binaries; the 2026-12-19 Round 4 serial run recorded 5,949 passed / 0 failed / 10 ignored across 181 summaries (31 library crates including `pg-provider-policy`), with live PostgreSQL 18 and Redis coverage.
- Route, schema, migration, SQL-only-object, codegen and golden-vector gates in CI.
- Live-shadow release-binary smoke matrix (32/32 on 2026-12-01).
- Backup daemon unit, mTLS, PGBKv2 and live PostgreSQL 18 PITR tests.
- Object-storage daemon unit/routing/mTLS/`fsck` tests.
- Edge zero-trust, contract and limiter suites for all three BFFs and Fake Rails.
- Frozen golden vectors (27 top-level files + 18 report-transcript snapshots / 1,523 cases, originally cross-language) verified by SHA-256.
- `@pg/ui` governance audit and package tests; four portal builds.
- Root Vitest, Playwright (mocked/exhaustive/live) and UAT Studio suites.
- A storage regression runner and an allocator benchmark.

### Partial

- Database/Redis suites return early when services are absent; only `REQUIRE_DB_TESTS=1` turns that into a failure.
- The exhaustive runner's `--deploy` path and the live Playwright matrix need a real stack and are not part of the default gate.
- The backup restore drill is unit-tested with fake command runners; the pg-native live PITR test is real, but the two-host object-storage/restore drill is manual.
- The `tools/live` runner is a smoke matrix, not a dual-database replay or a sustained load test.
- W4 direct ledger (`pg-bench ledger`) measured S1/S2 and D1–D5 in Round 4; W1–W3 checkout/edge benchmarks, W5 profiler export and W6–W7 scale/soak targets remain unmeasured. Fake Rails paired/sustained/mixed results are in `testing.benchmarks`.

### Missing / deferred

- A Rust BL-1 ledger load harness and BL-3…BL-9 measurements.
- A production-scale (50M–500M record) query benchmark with realistic indexes and data.
- A deep-search benchmark across 21 providers with p95/p99 and partial-rate measurement.
- A live backup/restore benchmark with WAL-G/Barman, real S3, WAL replay and drill verification.
- A multi-node concurrency benchmark for workers, outbox relay, audit shipper and replica reads.
- An automated check that a required database-backed suite actually ran in every CI environment.
- Coverage reporting, mutation testing or a test-to-design traceability gate.
- A benchmark result archive for comparing runs over time.

### Known bugs / risks

- Silent skips can make a green local run misleading; the CI job sets `REQUIRE_DB_TESTS=1`, but a developer run without it does not.
- Golden vectors are frozen historical contracts whose generators no longer exist; a legitimate wire change needs a coordinated Rust reference + vector + manifest update, otherwise the SHA-256 gate blocks it.
- Performance thresholds in the historical TS suites are machine-dependent; the Rust suite has no equivalent latency gates yet.
- Playwright preview servers reuse an existing server, so a stale local preview can serve old assets.
- Fake Rails/backup daemon tests use fakes for some external systems, so protocol/credential mismatches can survive until a live deployment.

## 8. Verification and tests

The verification surface is the suites listed in section 3. The canonical gate is the repository gate in `AGENTS.md`. The final full run on 2026-12-02 reported:

- `cargo nextest run --workspace --no-fail-fast`: **5,301 passed / 3 skipped / 0 failed**;
- `cargo test --workspace --doc`: 18 passed;
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check`;
- `core-rs migrate lint` 59 / 0 failing; `core-rs routes check` 653;
- schema snapshot/codegen/SQL-only-object gates;
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`;
- `ui:audit` 0, `ui:icons:check`, `ui:typecheck`, `ui:test` 437;
- all four portal typechecks and builds; root Vitest (683 at 2026-12-23); companion 72; Part Wall UAT 76 tests / 6 files;
- project-design build/check and `git diff --check`.

Database-backed suites require PostgreSQL 18; Redis-backed suites require Redis. The live Playwright config requires a deployed stack and the live cross-service journey is opt-in. No benchmark was run for this documentation change.

## 9. Source references

### Old design sections

- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#executive-summary--testing-philosophy`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#1-master-test-volume--coverage-matrix-38500-assertions`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#10-suite-09-postgresql-18-storage-engine-replicas-auditlog-databases-backups--restore-drills-900-tests`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#11-suite-10-full-surface-playwright-ui-filter-dialog-rtlltr--geometry-matrix-across-all-4-portals-2300-tests`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#12-suite-11-full-cross-service-end-to-end-journeys-synthetic-seeder--deploy-engine-verification-1200-tests`
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#7-step-by-step-opencode-execution-plan`
- `design/00-process/blueprint-management.md#5-documentation-corrections-backlog`

### Code paths

- `backend-rs/Cargo.toml`
- `backend-rs/.config/nextest.toml`
- `backend-rs/crates/*/src/**` (unit tests) and `backend-rs/crates/*/tests/**` (live/integration)
- `backend-rs/bins/*/src/**` (unit tests) and `backend-rs/bins/*/tests/**`
- `backend-rs/tests/golden-vectors/**` and `MANIFEST.sha256`
- `backend-rs/tools/live/**`
- `backend-rs/tools/lab/**`
- `backend-rs/tools/allocator-bench/**`
- `backend-rs/BENCHMARKS.md`
- `packages/ui/test/**`
- `tests/unit/**`, `tests/e2e/**`, `tests/e2e-live/live.spec.ts`
- `tests/playwright.config.ts`, `playwright.exhaustive.config.ts`, `playwright.live.config.ts`
- `uat-studio/**`
- `scripts/run-benchmarks.sh`, `scripts/run-exhaustive-suite.sh`
- `.github/workflows/ci.yml`

### Generated appendices

- `project-design/appendices/test-inventory.md` — authoritative generated test file inventory and skip conditions
- `project-design/appendices/env-and-config-matrix.md` — test/benchmark environment keys
- `project-design/appendices/api-route-matrix.md` — API surfaces exercised by the route matrices

## 10. Change history

- 2026-11-03 — Initial canonical extraction. Records the actual TS test inventory, database/Redis/browser/live skip behaviour, the missing exhaustive storage suite, the benchmark scripts and thresholds, and the absent 1,000+ TPS, scale, deep-search and restore benchmarks.
- 2026-11-05 — Security regression suites.
- 2026-11-06 — Admin UI completion suites.
- 2026-12-17 (audit closure) — Integrated fresh PG18.7 + Redis workspace run green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored; Fake Rails PostgreSQL 12, provider conformance 11, worker/seed/egress/gateway-contract/resolver-contract tests), deploy crates 121/289+3/7/546+4, root Vitest 62 files/681, `@pg/ui` 459, fake-rails 26 unit + 28 mocked Playwright, Playwright admin+merchant+checkout 176 passed/11 live skips, Companion 72, UAT 10 tests/6,418 assertions; external live certification `BLOCKED_EXTERNAL`.
- 2026-12-02 — Rewritten for the Rust workspace: 5,301 tests, nextest serial-db groups, golden vectors, live-shadow runner, VM lab, allocator benchmark, Playwright/Vitest/UAT counts and the missing Rust ledger load harness. Retired every `core-back/test/**` path.

- 2026-12-19 (round-4 remediation) — Serial PG18.7 + Redis workspace 5,949 passed / 0 failed / 10 ignored (181 summaries), Fake Rails PostgreSQL 13, root Vitest 682, live four-portal Playwright 5/5; W4 direct ledger benchmark measured; Fake Rails paired/sustained/mixed results tracked in `testing.benchmarks`; remaining W1–W3/W5–W7/DR gaps recorded.
- 2026-12-23 (UAT redesign / R8): removed migration-parity wording, renamed/replaced the removed parity tests with `route_contract.rs`, `planner_expected_plan.rs`, `resolver_contract.rs`, `spec_hash_contract.rs`, `schema_issue_contract.rs`, `transcript_golden.rs` and the strict live-PG `outbox_read_model_pg.rs` marker; added DB-backed SERVER_PDF 501 handler tests and WP-17 named DB tests; updated UAT Studio to The Part Wall L5 (76 tests / 6 files, 42 routes, 3 Data Lab actions, 40 verifiers) and the twelve `design/16-uat-redesign/build/gates` gates.
