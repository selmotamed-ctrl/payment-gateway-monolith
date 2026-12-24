---
id: platform.runtime
title: Runtime and Configuration
status: implemented
confidence: high
last_verified: 2026-12-19
verified_against: round4-remediation-2026-12-19
code:
  - backend-rs/bins/core-rs/src/main.rs
  - backend-rs/bins/core-rs/src/config.rs
  - backend-rs/bins/core-rs/src/state.rs
  - backend-rs/bins/core-rs/src/worker_runtime.rs
  - backend-rs/bins/core-rs/src/health.rs
  - backend-rs/bins/core-rs/src/logging.rs
  - backend-rs/bins/core-rs/src/http.rs
  - backend-rs/crates/pg-config/src/**
  - backend-rs/crates/pg-http/src/**
  - backend-rs/crates/pg-db/src/**
  - backend-rs/crates/pg-workers/src/**
  - backend-rs/crates/pg-redis/src/**
  - backend-rs/crates/pg-crypto/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/bins/admin-edge/src/config.rs
  - backend-rs/bins/merchant-edge/src/config.rs
  - backend-rs/bins/checkout-edge/src/config.rs
  - backend-rs/bins/fake-rails-rs/src/config.rs
  - backend-rs/bins/object-storage-daemon-rs/src/main.rs
  - backend-rs/bins/backup-daemon-rs/src/config.rs
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/security/plane_fence.rs
  - backend-rs/bins/pgctl/src/**
  - backend-rs/bins/fake-rails-rs/src/state.rs
  - backend-rs/bins/fake-rails-rs/src/sql_compat.rs
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#21-service-roles-boundaries-and-security-constraints
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#91-the-nine-governing-state-machine-rules
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#28-delivery-run-4--postgresql-18-storage-engine-backups-and-horizontal-scaling
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#2-segment-1--the-core-back-storage-driver-engine-core-backlibstorageengine
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#11-high-level-system--storage-topology-diagram
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#6-ordered-14-step-multi-host-deployment-pipeline
tests:
  - backend-rs/bins/core-rs/tests/**
  - backend-rs/crates/pg-db/tests/**
  - backend-rs/crates/pg-workers/tests/**
  - backend-rs/crates/pg-http/src/limits.rs
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - backend-rs/bins/core-rs/src/worker_runtime.rs
  - backend-rs/crates/pg-config/src/**
  - backend-rs/bins/admin-edge/src/config.rs
  - backend-rs/bins/merchant-edge/src/config.rs
  - backend-rs/bins/checkout-edge/src/config.rs
  - backend-rs/bins/pgctl/src/**
gaps:
  - A production-shaped multi-host deploy and a live worker hot-reload exercise are not recorded; single-host live runs are.
  - SQL query counts/durations in access logs are plumbed (`set_db_stats`) but no driver populates them yet, so they read 0.
  - The runtime does not reload process env; every non-dynamic setting needs a restart (the Evolution registry, flags, policies and worker controls are the dynamic surface).
  - Step-log persistence runs in the flow-engine error path: an insert failure can fail the step, unlike the best-effort access/wire sinks.
  - `runtime-config.js` is rendered by `pg-deploy-plan::portal` for the portals (including checkout), but `pgctl` still does not inject `VITE_*` build constants; portals use runtime-config plus committed build defaults.
  - Fake Rails opens its dedicated PostgreSQL 18 store when `FAKE_RAILS_STORE=postgres` (bounded writer/read pools with `FAKE_RAILS_DB_POOL_SIZE`/`FAKE_RAILS_PG_WRITER_QUEUE_MAX`, row locks, readiness/schema reporting, PostgreSQL migrations 0001–0005 to schema v5 including portal sessions/refunds/lifecycle/credential schemes, 13 real-PG store tests plus portal PG test); production refuses SQLite at the service boundary and embedded SQLite is unit/dev only. Runtime auth/route/validation tables are generated from the 20 provider manifests into embedded Rust tables by `scripts/provider-contracts/runtime.ts`; no filesystem manifest load is required at runtime. Deploy delivers distinct per-plane Live/Sandbox vault client certificates, fail-closed per-plane KEK keyrings, and Redis URL/client material to edges for shared rate limiting, and `crypto_profiles.tolerance_seconds` is persisted in schema 53.
  - `DEPLOYMENT_ENV`/`DEPLOYMENT_NAME` and testing-server variables are rendered by the deploy engine and read by core; the legacy `IS_TEST_SERVER` remains parseable as a non-production deprecated alias (synthetic-seeder safety uses canonical `TESTING_SERVER` and ignores `FAKE_RAILS_ALLOW_IN_PRODUCTION`), and the `services.core.is_test_server` model field still exists. Attestation checks the deployment config fingerprint, allowed key ids and rotation-overlap public keys; deploy renders Sandbox Live auth introspection, converges `system_execution_plane` flags for managed databases only and refuses external policy convergence.
  - Edge limiters use shared Redis fixed/sliding windows when `REDIS_URL`/`REDIS_NODES` is configured with bounded local fallback; admin/merchant cookie mode validates the session-bound `x-pg-csrf` token delivered in `pg_csrf`; admin/merchant portal session storage remains browser JWT (the Fake Rails tester portal uses revocable cookie/CSRF sessions and multi-user roles).
  - Inbound async v2 is gated by the evaluated `async_inbound_v2` feature flag; the `x-pg-ack-mode: async` header cannot override a disabled flag.
---

# Runtime and Configuration

## 1. Purpose and scope

This part describes how the platform processes start, how configuration is read and validated, in which order `core-rs` composes its transport, pools, leader election and workers, how health and degradation are reported, how request IDs and logging work, how the realtime/invalidation bus is wired, how the Evolution dynamic-configuration surfaces behave, and which runtime/deploy flags exist.

It covers `core-rs` startup in detail and summarizes the edge and daemon env surfaces. Full key-by-key values are generated in `project-design/appendices/env-and-config-matrix.md`; this part records the grouping, defaults, consumers and known unused keys.

## 2. Design intent (extracted and synthesized from ./design)

The historical design requires:

- A private-LAN core process that reads its database and KMS configuration only from its own env.
- Edge processes with no database or KMS variables; their upstream configuration is the core URL pool and their mTLS material.
- PostgreSQL 18 through one storage engine with unit-of-work, read-store, cache/velocity, audit and log ports.
- Durable workers that start with core and claim work with `FOR UPDATE SKIP LOCKED`.
- A queue-drainability guard: queue-only routes must not accept work when no worker can drain it.
- Redis Pub/Sub invalidation across core nodes when Redis is available, with a local fallback.
- Request IDs propagated from edge to core and returned in responses.
- Dedicated audit and log databases; logging must never block or fail a payment.
- Build-time UI flags injected by the deploy engine and runtime-config values written into the deployed release (design intent; the current Rust deploy parses the admin flags but does not apply them — see 3.11).
- A startup schema-version gate so a stale binary cannot serve a newer/older schema.

## 3. As-built architecture

### 3.1 Environment loader

`pg-config::Env` loads configuration once per process:

- **Precedence:** systemd credentials (`$CREDENTIALS_DIRECTORY/<KEY>`) win over the process environment, which wins over the `.env` file. A `.env` file never overrides a process variable.
- **Strict typing:** booleans accept `true/1/yes` (plus `on` for daemons), numbers are bounded by their documented ranges, and a PostgreSQL URL must be a PostgreSQL URL.
- **Errors:** `ConfigError` names the key and never echoes the value. A production `core-rs` prints the invalid key names and exits 1; the edges and daemons do the same with their own `ConfigIssue` shape.
- **Secrets:** `SecretValue` and `LoadCredential` keep key material out of argv and the environment where systemd credentials are available.

Core reads `NODE_ENV`, `APP_RELEASE`/`APP_COMMIT` and `NODE_ID` for identity. The edges read `APP_RELEASE`/`APP_COMMIT` for `/health` and deploy verification.

### 3.2 Full core environment surface (grouped)

#### Process and network

`PORT` (4000), `HOST` (127.0.0.1), `NODE_ENV`, `EXECUTION_PLANE` (`LIVE`/`SANDBOX`), `NODE_ID`, `APP_RELEASE`, `APP_COMMIT`, `METRICS_BIND` (loopback `ip:port`; invalid/public values are refused), `PGCTL_LISTEN_REUSE_PORT`, `PGCTL_READINESS_PORT`.

#### Deployment identity and provider policy

- `DEPLOYMENT_ENV` (fallbacks `DEPLOYMENT_ENVIRONMENT`/`ENVIRONMENT`, default `development` unless `NODE_ENV=production` → `production`), `DEPLOYMENT_NAME` (default `payment-gateway`).
- `TESTING_SERVER` (non-production only; `NODE_ENV=production` or `DEPLOYMENT_ENV=production` + `TESTING_SERVER=true` is a config error), `TESTING_SERVER_ATTESTATION`, `TESTING_SERVER_ATTESTATION_PUBKEY`, optional rotation-overlap `TESTING_SERVER_ATTESTATION_PUBKEYS` and `TESTING_SERVER_ATTESTATION_KEY_IDS` (all delivered via systemd `LoadCredential` with `_PATH` variants). Core verifies the Ed25519 signature, deployment name/environment, config fingerprint and allowed key id at config load and rechecks expiry at runtime; `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` (alias `PROVIDER_ALLOW_OFFICIAL_SANDBOX_ON_LIVE`) requires an attested non-production testing server.
- `IS_TEST_SERVER` is retained as a deploy/import compatibility alias only; the core reads `TESTING_SERVER`.

#### Database, storage and cache

- `DATABASE_URL` (required), `DATABASE_REPLICA_URLS`, `LEADER_ELECTION_DATABASE_URL`, `PGBOUNCER_ENABLED`.
- `AUTH_REVOCATION_REDIS_URL` (shared plane-neutral revocation Redis logical DB; defaults to DB 0 of `REDIS_URL`); session revocation falls back to durable `session_revocations` and fails closed when neither authority answers.
- On a co-located single-host deployment the core may connect directly to PostgreSQL with `PGBOUNCER_ENABLED=false` (the session leader URL is then the direct primary); this removes the pooler hop and was worth ~+25% checkout throughput at 2 vCPU in the 2026-12-06 stress run. Multi-node deployments keep PgBouncer: one pooler per database host, `server_tls_sslmode=require`, and a 1 GiB/3 GiB `shared_buffers`/`effective_cache_size` baseline on a 4 GiB host (`PG_RAM_GB=4`).
- `DATABASE_SSLMODE` (effective libpq mode rendered by the deploy) and, for an external TLS database, `PGSSLROOTCERT`/`PGSSLCERT`/`PGSSLKEY` paths. The deployment-time `[database]` fields `tls`, `tls_mode` (`managed`/`external`/`off`), `ca_cert`, `client_cert`, `client_key` and `sslmode` (import keys `DATABASE_TLS_MODE`, `DATABASE_SSL_MODE`/`PG_SSL_MODE`, `DATABASE_CA_CERT`, `DATABASE_CLIENT_CERT`, `DATABASE_CLIENT_KEY`) select this; `managed` keeps the internal CA, `external` uses the operator paths or the host root store, and `off` sends no certificate environment.
- `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `REPORT_READONLY_DATABASE_URL`, `REPORT_READONLY_SERVED_BY`.
- `REDIS_URL`, `REDIS_NODES`.
- `PG_POOL_CONNECT_TIMEOUT_MS`, `PG_STATEMENT_CACHE`; the replica lag ceiling (2,000 ms) and the `x-pg-min-lsn` wait (250 ms, capped at 1,000 ms) are compiled defaults in `pg-db`, not env keys.
- `STORAGE_LOG_BUFFER_MAX`, `STORAGE_LOG_FLUSH_INTERVAL_MS`, `STORAGE_OUTBOX_RETENTION_MS`, `STORAGE_AUDIT_OUTBOX_RETENTION_MS`.
- `STORAGE_SHARD_COUNT` (initial width of system GL accounts, 1..256), `BASE_CURRENCY` (default `LYD`), `LEDGER_STRICT_CONTEXT`.
- `ROUTE_DAILY_TOTAL_CACHE_MS` (default 1,000; `0` disables) bounds how long the checkout route daily-total aggregate (rail visibility and daily-cap eligibility) may be reused; `AML_WINDOW_CACHE_MS` (default 1,000; `0` disables) does the same for the 24-hour AML merchant/application/currency window. Both are process-local and never cache a ledger balance.
- Merchant report limits (`MERCHANT_REPORT_EXECUTE_PER_HOUR`, `MERCHANT_REPORT_VERIFY_PER_HOUR`, `MERCHANT_REPORT_DAILY_DB_TIME_MS`); the 50-code/20-version Studio quotas are compiled constants.

#### mTLS, sessions and Vault

- `MTLS_CA_CERT_PATH`, `MTLS_SERVER_CERT_PATH`, `MTLS_SERVER_KEY_PATH`, `MTLS_REQUIRED`, `MTLS_CRL_PATH`, `MTLS_RELOAD_SECONDS`.
- `KMS_MASTER_KEY`, `KMS_KEYS_JSON`.
- `SESSION_SIGNING_V2_ENABLED`, `SESSION_SIGNING_ED25519_SEED`, `SESSION_SIGNING_KEY_ID`, `SESSION_REFRESH_TOKENS_ENABLED`, `SESSION_REFRESH_TTL_SECONDS`.
- `VAULT_V2_WRITE_ENABLED`, `VAULT_V2_ACTIVE_VERSIONS`, `VAULT_V2_BOUND_AAD_ENABLED`.
- `AUTH_REVOCATION_REDIS_URL` (plane-neutral shared revocation Redis logical DB; defaults to DB 0 of `REDIS_URL`), optional `REDIS_URL`; session revocation fails closed (`503 AUTH_STATE_UNAVAILABLE`) when neither the shared flag store nor durable `session_revocations` answers. Live introspection client uses the existing internal mTLS material (`TESTING_SERVER_*`/`MTLS_*` not reused for auth; Live URL derived from deployment config).

#### Workers

- `WORKER_ENABLED`, `WORKER_BACKGROUND_JOBS_ENABLED`, `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY`.
- `WORKER_POLL_INTERVAL_MS`, `WORKER_BATCH_SIZE`, `WORKER_MAX_ATTEMPTS`, `WORKER_CLAIM_LEASE_SECONDS`, `WORKER_BACKGROUND_JOBS_*`, `WORKER_DISABLED`.
- Worker-family intervals/batches: expiry sweeper, poll, inbound inbox, ledger invariant, ledger checkpoint, shard scaler, join-request expiry, retention, journal partition, expiry housekeeping, statement schedule, consistency audit, object storage, gateway/route health, platform monitor, commission netting, KYB, screening, regulatory report, audit anchor, AML monitoring, notification, expiry notice, deadline and merchant webhook.
- Ledger thresholds: `LEDGER_CHECKPOINT_MIN_LINES`, `LEDGER_CHECKPOINT_MAX_AGE_MS`, `LEDGER_SHARD_AUTO_REPAIR_*`, `LEDGER_SHARD_SCALER_DRY_RUN`, `LEDGER_SHARD_UP_LINES_PER_SEC`, `LEDGER_SHARD_MAX_WIDTH`, `LEDGER_SHARD_COOLDOWN_MS`.
- Retention: `WORKER_RETENTION_ENABLED`, `WORKER_RETENTION_INTERVAL_MS`, `WORKER_RETENTION_BATCH_SIZE`, `RETENTION_DRY_RUN`.

#### Object storage, backup and communication

- `OBJECT_STORAGE_DAEMON_URL`, `OBJECT_STORAGE_TLS_CA_PATH`, `OBJECT_STORAGE_TLS_CLIENT_CERT_PATH`, `OBJECT_STORAGE_TLS_CLIENT_KEY_PATH`, `OBJECT_STORAGE_DAEMON_TIMEOUT_MS`, `OBJECT_STORAGE_KEK_KEYRING`, `OBJECT_STORAGE_LIVE_KEK_KEYRING`, `OBJECT_STORAGE_SANDBOX_KEK_KEYRING`, `OBJECT_STORAGE_ACTIVE_KEK_VERSION`, `OBJECT_STORAGE_TRASH_RETENTION_DAYS`, `OBJECT_STORAGE_GC_GRACE_HOURS`, `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED`, `CLUSTER_CORE_NODE_COUNT`. The core selects its vault namespace from `EXECUTION_PLANE` (`<root>/live` or `<root>/sandbox`, daemon path `/v1/planes/{PLANE}`) and requires explicit distinct `OBJECT_STORAGE_LIVE_KEK_KEYRING` / `OBJECT_STORAGE_SANDBOX_KEK_KEYRING` in production (fail-closed when either is missing; the shared `OBJECT_STORAGE_KEK_KEYRING` is a non-production fallback only) and derives the plane-separated HKDF KEK from the configured plane keyring. The daemon enables `OBJECT_STORAGE_PLANES` (default derived from enabled planes), `OBJECT_STORAGE_PLANE` (default route plane) and `OBJECT_STORAGE_CLIENT_PLANES` (identity→planes ACL; required when both planes are served over mTLS).
- The deploy never writes the object-storage keyring or the Fake Rails control token into `config.env`. Each core service receives the matching per-plane keyring and certificate as systemd `LoadCredential` files (`object_storage_live_kek_keyring`/`object_storage_live_client.*` for Live, `object_storage_sandbox_kek_keyring`/`object_storage_sandbox_client.*` for Sandbox, plus `FAKE_RAILS_CONTROL_TOKEN` on the Sandbox core), the unit exports the matching `OBJECT_STORAGE_LIVE_KEK_KEYRING_PATH`/`OBJECT_STORAGE_KEK_KEYRING_PATH` and `FAKE_RAILS_CONTROL_TOKEN_PATH`, and `core-rs` hydrates the values into the process environment before `AppState::connect` and the workers start. Production fails closed when the per-plane keyring is absent.
- `BACKUP_DAEMON_URL`, `BACKUP_DAEMON_CA_CERT_PATH`, `BACKUP_DAEMON_CLIENT_CERT_PATH`, `BACKUP_DAEMON_CLIENT_KEY_PATH`, `BACKUP_DAEMON_TIMEOUT_MS`.
- `SMTP_*`, `SMS_*`, `COMMUNICATION_*`, `GOOGLE_*`, `NOTIFICATION_WEBHOOK_*` and the `communication.email`/`communication.sms`/`communication.policy`/`auth.google` Platform Settings (with encrypted secrets). The environment is the first-run bootstrap input (`core-rs comms bootstrap`); an administrator-saved setting wins.

#### Fake Rails and sandbox

- Sandbox core (and only the Sandbox core) receives `FAKE_RAILS_ENABLED`, `FAKE_RAILS_PUBLIC_BASE_URL`, `ALLOW_FAKE_RAILS_HOSTS`, `FAKE_RAILS_ALLOWED_HOSTS`, `FAKE_RAILS_ALLOW_INSECURE_HTTP`/`ALLOW_PRIVATE_OUTBOUND_HOSTS` (non-production plain-HTTP endpoints), `FAKE_RAILS_SEEDER_TOKEN`, `FAKE_RAILS_CONTROL_URL`, `FAKE_RAILS_CONTROL_TOKEN`, `FAKE_RAILS_CONTROL_CA_PATH`, `FAKE_RAILS_CONTROL_CLIENT_CERT_PATH`, `FAKE_RAILS_CONTROL_CLIENT_KEY_PATH`, `FAKE_RAILS_CONTROL_SERVER_NAME`, plus `SANDBOX_DB_NAME` when applicable. `FAKE_RAILS_BROWSER_BASE_URL` is read by the Sandbox provider seeder.
- The Live core receives **no** Fake Rails flags/URLs/credentials or client certificates; it receives only `TESTING_SERVER`/attestation when the deployment is an attested testing server. `PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE` and the session-GUC plane fence escape are removed; `FAKE_RAILS_ALLOW_IN_PRODUCTION` is deprecated/ignored on the deploy side (`FAKE_RAILS_ENABLED` is mandatory true).

### 3.3 Edge environment groups

| Edge | Key group |
| :--- | :--- |
| `admin-edge` | `PORT` (4101), `ADMIN_BIND_HOST` (127.0.0.1), `CORE_BACK_URL(S)`, `SANDBOX_CORE_BACK_URL(S)`, mTLS paths, `CORE_REQUEST_TIMEOUT_MS`/`CORE_TOTAL_DEADLINE_MS`/`CORE_MAX_RESPONSE_BYTES`, `TRUSTED_PROXY_CIDRS`, `ADMIN_LAN_CIDRS`, `ADMIN_AUTHORITY_HINTS`, `MAX_JSON_BODY_BYTES` (4 MiB), `MAX_UPLOAD_BYTES` (20 MiB), `UPLOAD_ALLOWED_MIME`, `UPLOAD_RATE_LIMIT_MAX`, `ADMIN_RATE_LIMIT_*`, `AUTH_RATE_LIMIT_*`, `BACKUP_JOB_RATE_LIMIT_MAX`, `SESSION_COOKIE_MODE`, `SESSION_COOKIE_SECURE`, `RECONCILIATION_TIMEOUT_MS`, `METRICS_BIND` |
| `merchant-edge` | `PORT` (4102), `BIND_HOST` (0.0.0.0), core and Sandbox URL pools, mTLS paths, timeouts/limits, `TRUSTED_PROXY_CIDRS`, `MAX_JSON_BODY_BYTES` (2 MiB), `MAX_UPLOAD_BYTES` (10 MiB), `UPLOAD_ALLOWED_MIME`, `UPLOAD_RATE_LIMIT_MAX`, `PG_LIVE_TOKEN_PREFIX`, `AUTH_RATE_LIMIT_*` / `API_RATE_LIMIT_*` / `EXTERNAL_RATE_LIMIT_*` (`_MAX`, `_WINDOW_MS`), `TOKEN_MAX_SCOPES`, `TOKEN_MAX_TTL_DAYS`, `TOKEN_DEFAULT_TTL_DAYS`, `CORS_ALLOWED_ORIGINS`, `SESSION_COOKIE_MODE`, `SESSION_COOKIE_SECURE`, `MAX_STREAMS_PER_IP`, `POS_STREAM_TIMEOUT_MS`, `METRICS_BIND` |
| `checkout-edge` | `PORT` (4103), `BIND_HOST` (0.0.0.0), core and Sandbox URL pools, mTLS paths, timeouts/limits, `TRUSTED_PROXY_CIDRS`, `MAX_JSON_BODY_BYTES` (1 MiB), `MAX_INBOUND_BODY_BYTES` (1 MiB), `CHECKOUT_FRONT_BASE_URL`, `CHECKOUT_FRONT_STATUS_PATH` (`/pay/status`), `PAY_RATE_LIMIT_*`, `INBOUND_RATE_LIMIT_*`, `CORS_ALLOWED_ORIGINS`, `MAX_STREAMS_PER_IP`, `METRICS_BIND` |
| `fake-rails-rs` | `HOST` (127.0.0.1), `PORT` (4104), `LOG_LEVEL`, `FAKE_RAILS_ENABLED`, `FAKE_RAILS_ALLOW_IN_PRODUCTION` (deprecated/ignored), `FAKE_RAILS_EXECUTION_PLANE`/`FAKE_RAILS_PLANE_NAMESPACE` (`SANDBOX` default or `LIVE`), `FAKE_RAILS_STORE` (`sqlite` dev/unit only; `postgres` dedicated PostgreSQL 18 store; production refuses SQLite), `FAKE_RAILS_DATABASE_URL`, `FAKE_RAILS_DB_POOL_SIZE`, `FAKE_RAILS_PG_WRITER_CONNECTIONS` (8) / `FAKE_RAILS_PG_WRITER_BATCH_MAX` (16), `FAKE_RAILS_REQUIRE_PROVIDER_AUTH` (default true when `NODE_ENV=production`), `FAKE_RAILS_PROVIDER_API_KEY`/`_SECRET`, `FAKE_RAILS_ROTATION_OVERLAP_SECONDS`, `FAKE_RAILS_IDEMPOTENCY_TTL_SECONDS`, `FAKE_RAILS_PUBLIC_BASE_URL`, `FAKE_RAILS_DATA_DIR`, `FAKE_RAILS_DB_PATH`, `CORE_INBOUND_BASE_URL`, admin credentials, `FAKE_RAILS_PORTAL_USERS`, JWT secret, seeder/control tokens, trust-proxy/lockout, allowed CIDRs, webhook allowed hosts/signing secret/`FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH`/timeout, max body, portal rate limits, `FAKE_RAILS_TIMEZONE`, TLS cert/key/CA, `METRICS_BIND`, `FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS`, `FAKE_RAILS_IN_MEMORY_TX` (refused in production and with PostgreSQL). |

The Fake Rails loader refuses to start without a strong non-default admin password, JWT secret and seeder token, validates the execution plane/store mode, and accepts production without an opt-in flag (the service is mandatory); production additionally requires `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true`, a strong `FAKE_RAILS_CONTROL_TOKEN`, a PostgreSQL store (the service refuses SQLite in production as well as deploy validation), and rejects weak/placeholder secret values (`FAKE_RAILS_INSECURE_PROVIDER_AUTH` / `FAKE_RAILS_WEAK_CREDENTIALS` otherwise). The deploy model carries dedicated Fake Rails store settings (`FAKE_RAILS_STORE`, `FAKE_RAILS_DATABASE_URL`, `FAKE_RAILS_DB_NAME`, `FAKE_RAILS_DB_USER`, `FAKE_RAILS_DB_HOST/PORT`, `FAKE_RAILS_DB_PASSWORD`, `FAKE_RAILS_DB_POOL_SIZE`, `FAKE_RAILS_PROVIDER_API_KEY/SECRET`, `FAKE_RAILS_REQUIRE_PROVIDER_AUTH`, `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY`, `FAKE_RAILS_SSL_CERT_PATH/KEY_PATH`); the provisioner creates the dedicated database/role, the launchers generate/persist the 0600 webhook RSA key path, and the deploy injects `OBJECT_STORAGE_LIVE_KEK_KEYRING_PATH`/`OBJECT_STORAGE_SANDBOX_KEK_KEYRING_PATH` plus per-plane client certificates to matching cores and `LIVE_AUTH_INTROSPECT_URL` to the Sandbox core. Runtime auth/route/validation descriptors are generated from the 20 provider manifests into embedded Rust tables (`contracts.rs`/`contracts_data.rs`) by `scripts/provider-contracts/runtime.ts`.

### 3.4 Startup order

`core-rs serve` executes in this order:

1. **Config load and file validation.** The env is parsed (credentials → process → `.env`); the mTLS certificate/key/CA files and testing-server attestation/fingerprint/key-id set are checked before any pool opens.
2. **Queue-drainability assertion.** `assert_background_job_queue_drainable` throws when `WORKER_ENABLED` or `WORKER_BACKGROUND_JOBS_ENABLED` is false and the process is not declared externally drained; the worker runtime also calls `validate_lifecycle_queue_drain` so disabling `WORKER_LIFECYCLE_ENABLED` while background jobs are enabled cannot strand accepted jobs. Statement upload and dispute intake are queue-only routes, so booting without a drain would strand accepted work.
3. **Listener and metrics validation.** `PGCTL_READINESS_PORT` must not collide with the service port; `METRICS_BIND` must be a loopback literal.
4. **AppState connect.** `security::transport` refuses a plain HTTP deployed listener; the master key is required; the main pool opens; the schema gate reads `schema_versions`; the execution-plane, testing-server attestation (name/environment/config fingerprint/key id/runtime expiry) and provider-policy fence runs in every posture (plane equality, stored `system_execution_plane` flags against the attested policy context, and every stored gateway classification against `pg-provider-policy`), including configured replicas; audit/log/report pools and replicas open; Redis is connected best-effort; leader election connects and probes the session endpoint; session revocation uses the plane-neutral shared logical DB/durable fallback.
5. **Report chrome reconciliation.** Incompatible default chrome is revoked best-effort (never stops the process).
6. **TLS material.** The reloadable rustls config is built from the leaf/CA/CRL files; a missing file fails; a reload task is spawned.
7. **Metrics listener.** When `METRICS_BIND` is set, the loopback Prometheus listener starts on its own thread and the HTTP registry is installed.
8. **Bind and readiness.** The service listener binds (optionally with `SO_REUSEPORT`); a loopback readiness listener reports the release; systemd is notified ready.
9. **Workers start after listen.** A process that could not serve must not drain a shared queue or take leader locks. `WorkerRuntime` starts the registered workers on a dedicated Tokio runtime and `WORKER_DISABLED` filters workers before registration.
10. **Signals.** `SIGTERM`/`SIGINT` stop accepting, drain the server, stop workers, flush logs, close pools, stop metrics and release the leader locks; systemd sees `STOPPING=1` first.

The worker-after-listen ordering is a documented deviation from the retired implementation (which started workers before the listener bound); it is invisible to clients and prevents a failed bind from leaving a worker set running.

### 3.5 Schema version gate

`REQUIRED_SCHEMA_VERSION = 52`. `pg-db::schema_gate` refuses to serve unless `schema_versions.version` is inside `[REQUIRED_SCHEMA_VERSION - 1, REQUIRED_SCHEMA_VERSION]`. The current release requires **52**, so it accepts 51 (rolling deploy window) and 52. The failure is a stable line:

```text
SCHEMA_VERSION_INCOMPATIBLE have=51 need=[51,53]
```

A missing table/row reports `have=missing`. The gate runs in `AppState::connect` before any other pool, worker or listener; the CLI `core-rs schema version` reports the same comparison. Migrations are deployed separately with `core-rs migrate deploy` (`migrate status`, `rehearse`, `lint` and `resolve/reset` are the operator tools); the core binary never applies migrations at boot.

### 3.6 Worker composition

`worker_runtime::start` registers the production worker set (28 historical workers plus the Evolution-era additions) against real ports:

- **Platform/base:** `OutboxRelayWorker`, `AuditShipperWorker`, `ExpirySweeper`, `Poll`, `InboundInbox`, `LedgerInvariant`, `LedgerCheckpoint`, `LedgerShardScaler`, `JoinRequestExpiryWorker`, `RetentionWorker`, `JournalPartitionWorker`, `ExpiryHousekeepingWorker`, `StatementScheduleWorker`, `ConsistencyAuditWorker`, `ObjectStorageMaintenance`, `GatewayHealth`, `PlatformMonitor`.
- **Compliance:** `PeriodicScreeningWorker`, `KybExpiryWorker`, `KybScanWorker`, `RegulatoryReportWorker`, `AuditChainAnchorWorker`, `CommissionNettingWorker`, `AmlMonitoringWorker`.
- **Lifecycle/notifications:** `OutboxNotificationWorker`, `BackgroundJobWorker`, `ExpiryNoticeWorker`, `DeadlineWorker`, `MerchantWebhookWorker`.

Workers run in-process. Non-singletons rely on database claims (`FOR UPDATE SKIP LOCKED`, conditional terminal updates and leases); singletons (`ExpirySweeper`, `InboundInbox`, `JoinRequestExpiry`, `KybExpiry`, `LedgerInvariant`, `PeriodicScreening`, `Retention`, `LedgerCheckpoint`, `LedgerShardScaler`, the partition/monitor/anchor workers) additionally hold a PostgreSQL session advisory lock through `LEADER_ELECTION_DATABASE_URL` and re-prove backend/lock ownership on every tick. `WORKER_LIFECYCLE_ENABLED`/`WORKER_COMPLIANCE_ENABLED` family flags are parsed from the typed env (never `std::env` directly); `validate_lifecycle_queue_drain` refuses a runtime that disables the lifecycle family while background jobs are enabled without an external drainer, and `AuditShipperWorker` (and the audit-outbox mirror) registers only when the lifecycle family, the shipper worker and the dedicated audit pool are all present.

### 3.7 Health and degradation

`GET /health` on the core listener:

- Computes `workersEnabled = WORKER_ENABLED && WORKER_BACKGROUND_JOBS_ENABLED`.
- Reads the `background_jobs` queued count and oldest `QUEUED` age with a 2-second probe budget.
- Treats a database read failure as `queueReachable = false` and returns a zeroed queue with `error: "QUEUE_HEALTH_UNAVAILABLE"`.
- Degrades when workers are disabled, the queue is unreachable, or the oldest queued job exceeds `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS`.
- Includes `release`, `commit`, the leader snapshot (held/expected keys, backend PID, probe status) and the worker health array.
- Always responds HTTP 200 with `{ msg, status, service, release, commit, leader, queue, workers, implementation: "rust" }`.

The worker health array exposes, per worker: running, leader, singleton, ticks, failures, consecutive failures, interval, started/last-run/last-success/last-error timestamps, last duration, last processed, processed total and backlog. The platform monitor uses the same snapshot for its `worker_stale` check.

### 3.8 Request IDs, logging and body limits

`RequestId` accepts an incoming `x-request-id` matching `^[A-Za-z0-9._:-]{1,128}$`, otherwise mints a UUID. The same id is used by the console line, the response header and the `http_access_logs` row (the console short id is derived from it, so console and table correlate).

The logger writes one terminal line per request and, on finish, one access record: `request_id`, `channel` (path prefix), `method`, `route_pattern` (policy template), `status_code`, `duration_ms`, `db_queries`, `db_duration_ms`, `actor_id`, `client_ip` and `created_at`. The access-log sink is bounded and batched into the log database (flush 250 ms); a failure drops rows and never fails the request. `actor_id`, `db_queries` and `db_duration_ms` are plumbed but not populated yet, so they read null/0.

Core/edges use `tracing` with `RUST_LOG` (non-TTY). The Fake Rails binary uses `LOG_LEVEL`. W3C `traceparent` is preserved/advanced across edge → core; `pg_http::trace` renders OTLP-compatible span metadata for an external exporter, but no exporter ships.

Body limits (`pg-http::limits`):

| Route class | Limit |
| :--- | ---: |
| Default JSON | 1 MiB |
| Report-engine JSON (admin/merchant) | 24 MiB |
| URL-encoded | 1 MiB |
| Checkout inbound / default raw | 25 MiB |
| KYB document raw | 25 MiB |
| Reconciliation upload raw | 100 MiB |
| AML evidence raw | 50 MiB |
| Dispute attachment raw | 25 MiB |
| Asset upload raw | 5 MiB |
| Admin/merchant/checkout edge JSON | 4 MiB / 2 MiB / 1 MiB |

### 3.9 Realtime and invalidation bus

`pg-redis::RealtimeBus` is a process singleton with a local emitter and an optional Redis publisher/subscriber:

- Namespace default `payment-gateway`; channel format `<namespace>:invalidation:<topic>`.
- Topics include attempt transitions, POS updates, credential/gateway invalidation and configuration events.
- Trailing-`*` wildcard subscriptions; LRU de-duplication of event ids.
- When Redis is configured, a received message is ignored unless its namespace matches and its id is unseen; on Redis failure the bus stays local.
- Core publishes attempt transitions and administratively triggered invalidations; the checkout/POS SSE streams read them.

### 3.10 Evolution dynamic configuration

The Evolution surfaces are data-backed and versioned:

- **Config registry.** `config_definitions` and scoped values (`PLATFORM`, `MERCHANT`, `ENVIRONMENT`) with effective windows, version history and rollback. Admin routes: `GET/PUT /internal/admin/config/v1/values`, `GET /history`, `POST /rollback`, `GET /definitions`.
- **Feature flags.** `feature_flags` with `FlagRules` evaluated per plane/merchant/time; admin list/update routes and runtime evaluation on the checkout surface.
- **Policies.** `retry_policies`, `sla_policies`, `business_calendar`, `jurisdictions` and `regulator_profiles`, exposed through `/internal/admin/policies/v1` and reloaded by the policy registry.
- **Worker controls.** `worker_controls` rows (enabled, interval, batch, concurrency, dry run, paused-until, version) are read by the worker runtime each tick. Money-critical workers (`OutboxRelayWorker`, `LedgerCheckpoint`, `LedgerInvariant`, `ExpirySweeper`, `Poll`, `MerchantWebhookWorker`) require maker-checker before a disabling change.
- **Sandbox reference sync.** `GET/POST /internal/admin/sandbox/sync` list the allow-list/audits and record a validated plan; `pgctl sandbox sync` performs the real copy of the 12 allow-listed reference tables from Live to Sandbox with a plane check, staging merge and `sandbox_sync_audits` row. PII, credentials, tokens and ledger tables are refused.
- **Operations metrics.** `GET /internal/admin/operations/metrics` returns the `OpsMetricsSummary` (workers, backlog, replica lag, certificate expiry).

### 3.11 Deploy-time flags and runtime config

The deploy document models the historical admin UI flags (`show_checklists`, `show_snapshot_export_checklist`, `show_help_panels`) and every service carries `APP_RELEASE`/`APP_COMMIT`. Current behavior:

- `APP_RELEASE`/`APP_COMMIT` are injected into every core/edge/Fake Rails environment; `/health` exposes them and the deploy verification requires the expected release.
- `pgctl` service units add `PGCTL_LISTEN_REUSE_PORT` and `PGCTL_READINESS_PORT` during a zero-downtime handoff; `METRICS_BIND` is rendered from the plan.
- The admin portal reads `window.__PG_RUNTIME_CONFIG__` from `admin-front/public/runtime-config.js` and falls back to its `VITE_*` build constants. The Rust deploy engine parses the admin visibility flags but does not render that file or inject `VITE_*`; a deployed portal therefore uses the committed runtime-config/build defaults (`showChecklists`/`showHelpPanels` true, no certificate verification URL unless the file is supplied).
- `FIREWALL_ENABLED` (`network.firewall_enabled`, default true) gates the nftables stage. `pgctl up --skip-firewall` overrides it for one run; both are refused in production without `--i-know-what-i-am-doing`. The flag exists for hosts whose kernel has no `nf_conntrack_netlink` (the `ct state established,related` rule cannot be loaded) and for an externally managed firewall.
- `SYNTHETIC_SEED_FINALIZE_EXISTING` (`seed.finalize_existing`, default false) is passed to `core-rs seed synthetic --finalize-existing`: when a previous run wrote the graph but not the completion marker, the seeder verifies the database invariants, removes orphan attempt groups and records the marker instead of generating a second history (which would fail the link foreign key).

### 3.11a UAT Studio credentials, database path and checkout base URL

- **UAT identity env keys.** Non-secret inline unit env in `pg-uat-studio.service`: `UAT_HOST=127.0.0.1`, `PORT`/`UAT_PORT` (5299), `UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite`, `NODE_ENV`, `UAT_ADMIN_API`, `UAT_MERCHANT_API`, `UAT_CHECKOUT_API`, `UAT_PUBLIC_CHECKOUT_URL`, `UAT_ADMIN_PORTAL_URL`, `UAT_MERCHANT_PORTAL_URL`, `UAT_CHECKOUT_PORTAL_URL`, `UAT_FAKE_RAILS_PORTAL_URL`, `UAT_LAB_MERCHANT_ID`, `UAT_ALLOWED_HOSTS`, optional `UAT_PUBLIC_ORIGIN`, and identity emails `UAT_DATA_LAB_EMAIL`, `UAT_OPERATOR_EMAIL`, `UAT_VERIFIER_EMAIL`, `UAT_CASE_B_OWNER_EMAIL`. There is no UAT `config.env`/`EnvironmentFile`: the deploy unit carries inline env plus four `LoadCredential` files.
- **UAT credentials.** `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD` and `UAT_CASE_B_OWNER_PASSWORD` are secret references (`secret:uat_*_password`). Deploy resolves each one independently: a trimmed non-empty explicit `UAT_*_PASSWORD` reference wins; otherwise `DEV_PASSWORD` (`admin_bootstrap.dev_password`) is used in non-production. A present explicit reference that is missing from the secret store is an error naming only the key/reference (no fallback, no generated value); with neither source it prints `[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit UAT_*_PASSWORD) in deploy/deploy.local.env; the operator must add it.` and stops. The values are uploaded as root-owned `0400` files under `/etc/pg/credentials/pg-uat-studio/` with uppercase `LoadCredential` ids and passed to `core-rs admin seed-uat` only on stdin.
- **UAT SQLite path resolution.** `resolveDbPath(explicit)` in `uat-studio/server/index.ts` returns the trimmed explicit argument when given, else the trimmed `UAT_DB_PATH`, else `/var/lib/pg-uat/uat-studio.sqlite`; both `createUatServer` and `main` use it, and `/api/health` reports `dbPath` plus `schemaVersion` (3 after WP-01; the v3 store adds `uat_v3_*` runs/step/check/confirmation/defect/action/runner tables while legacy v2 tables remain until WP-10) and the legacy `{screens, steps, areas, actions, verifiers}` summary. `UAT_STUDIO_TRACKS` is rejected by v2 configuration validation.
- **`core-rs admin seed-uat`.** The CLI takes no flags/argv passwords: it reads the four `UAT_*_PASSWORD` variables from the process environment, refuses production (`SEED_UAT_FORBIDDEN_IN_PRODUCTION`), validates the authority catalogue, seeds the operator/datalab/verifier staff accounts and the merchant Case B owner in one transaction with bcrypt cost 12, and reports `CASE_B_MERCHANT_NOT_FOUND` when the canonical merchant/case join is absent.
- **Checkout base URL derivation.** `CHECKOUT_PUBLIC_BASE_URL` maps to the optional `services.edges.checkout.public_base_url` override. The shared `pg_deploy_plan::service_env::checkout_front_base_url(config, plan)` rule has three priorities: (1) this explicit override (trimmed, trailing `/` removed); (2) `checkout.public_host` when `checkout.ssl=true` or the environment is staging/production, with the standard port omitted and any non-standard port appended (`https` when TLS); (3) the planned checkout edge listener and public port. Local development with `deploy/deploy.local.env` (`CHECKOUT_DOMAIN=checkout.pg.lan`, `CHECKOUT_SSL=false`, `CHECKOUT_HTTP_PORT=8083`) therefore renders `http://127.0.0.1:8083` (never `checkout.pg.lan`/`:5103`); the checkout edge's bare default when the variable is unset is `http://localhost:5103`.
- **UAT allowed hosts/origin.** `UAT_ALLOWED_HOSTS` (comma list, default `127.0.0.1,localhost,[::1]`) gates both the Host header and the optional non-loopback bind; `UAT_PUBLIC_ORIGIN` is emitted when configured.
- **UAT v3.2 runner credentials and database roles (WP-02).** In addition to the four fixture password files, `pg-uat-studio.service` loads `UAT_SANDBOX_DATABASE_URL`, `UAT_LIVE_READONLY_DATABASE_URL` and `UAT_LIVE_SHADOW_ADMIN_URL` from root-owned `0400` `/etc/pg/credentials/pg-uat-studio/uat_{sandbox_database_url,live_readonly_database_url,shadow_admin_url}` files, plus root-read Sandbox core credentials `KMS_MASTER_KEY`, `FAKE_RAILS_CONTROL_TOKEN`, `FAKE_RAILS_SEEDER_TOKEN`, `TESTING_SERVER_ATTESTATION*`, `tls-ca`, `obj-client-cert`, `obj-client-key`, `obj-live-client-cert`, `obj-live-client-key` and `object_storage_sandbox_kek_keyring`. The `obj-live-client-*` pair is the Live plane leaf from `/etc/pg/credentials/pg-core-back/object-storage-live-client.{crt,key}` used by the environment diagnostics probe; `obj-client-*` remains the Sandbox leaf for the Data Lab CLI runner. Non-secret inline runner env includes `UAT_CORE_BIN=/opt/pg-uat/current/backend-rs/target/release/core-rs` (fallback `/opt/pg/current/bin/core-rs`), `UAT_PGCTL_BIN`, `UAT_RUNNER_ROOT=/opt/pg-uat/current`, `UAT_RUNNER_DEPLOYMENT_ENV`, `UAT_RUNNER_DEPLOYMENT_NAME`, `UAT_RUNNER_TESTING_SERVER`, `UAT_RUNNER_CONFIG_FINGERPRINT`, `UAT_RUNNER_SANDBOX_DB_NAME`, Fake Rails control/allowed-host URLs, object-storage URL and `UAT_LIVE_SHADOW_BIN_DIR`/`REPORT_DIR`/`RUNNER_HOME`. Deploy provisions three least-privilege/scratch roles reusing the existing application password: `pgw_uat_lab` (Sandbox database DML/sequences/execute + CREATE for sync staging + BYPASSRLS and non-inherited `gw_core_user` membership so only the owner-maintained sync revision update succeeds), `pgw_uat_live_ro` (Live SELECT only on the 12 sync-safe reference tables plus `system_execution_plane`), and `pgw_uat_shadow` (CREATEDB + admin options on runtime groups for scratch live-shadow migrations; non-production UAT only). `admin_bootstrap.dev_merchant_unscoped` maps `DEV_MERCHANT_UNSCOPED` for `core-rs admin dev-users` (test-server fallback so the unlocked practice merchant can create custom Sandbox links despite Live/Sandbox app UUID divergence).

### 3.12 Object-storage and backup daemon configuration

- `object-storage-daemon-rs`: `OBJECT_STORAGE_DAEMON_PORT` (4095), `OBJECT_STORAGE_DAEMON_BIND_HOST`, `OBJECT_STORAGE_ROOT_DIR` (with per-plane `live/` and `sandbox/` roots), `OBJECT_STORAGE_PLANES`/`OBJECT_STORAGE_PLANE`/`OBJECT_STORAGE_CLIENT_PLANES`, `OBJECT_STORAGE_REQUIRE_MTLS`, the three `OBJECT_STORAGE_DAEMON_TLS_*` files, `OBJECT_STORAGE_ALLOWED_CLIENT_CNS`, per-plane KEK keyrings, GC/trash/retention flags and `METRICS_BIND`. Production refuses to start without mTLS; development can opt out explicitly.
- `backup-daemon-rs`: its own `BACKUP_*` schema (engine mode, repository, S3/SSH, schedule, mTLS, scratch ports, object-storage KEK escrow and `OBJECT_STORAGE_BACKUP_PLANES`/`BACKUP_SANDBOX_PG_*` for per-plane object-storage backups/drills). It is validated by the daemon binary, not by core.

## 4. Contracts and invariants

1. **Invalid production config does not boot.** The loader exits with code 1 and prints only key names.
2. **Queue-only routes require a drain.** Core refuses to boot when workers or background jobs are disabled without the external-drain declaration.
3. **The schema gate runs before any pool/worker/listener.** A stale or newer schema cannot serve traffic.
4. **The execution plane is a boot fence.** A process whose `EXECUTION_PLANE` differs from `system_execution_plane.plane` is refused in the production posture.
5. **Access and wire logging never block a payment.** Those writes are best-effort; step-log persistence is inside the engine path and can return an error, so it is not a fire-and-forget sink.
6. **The raw body is preserved before JSON parsing.** Webhook signatures and uploaded bytes must be exact.
7. **A request id is always returned.** Invalid or missing client values are replaced.
8. **Redis is never authoritative for money.** Cache/velocity/throttle/revocation fall back to memory or the database.
9. **Schema version 54 is the contract.** Migrations run separately (83 migrations; schema 52 adds object-storage plane isolation, schema 53 adds `crypto_profiles.tolerance_seconds`, schema 54 adds durable Sandbox refund operations).
10. **Workers are stateless across nodes.** Coordination is by database claims and session advisory locks, not an in-memory scheduler.
11. **Dynamic configuration is versioned.** Every config/flag/worker-control change records a version and an audit actor; money-critical worker changes go through maker-checker.
12. **Release identity is deployment-owned and verified.** A deployed service reports the release/commit the deploy wrote; a stale listener fails verification. Admin UI visibility flags are parsed by the deploy document but not applied by the current Rust deploy.

## 5. Data / API / config / deployment surface

### 5.1 Runtime surfaces

- Core TLS listener: `HOST:PORT` (4000 Live, 4005 Sandbox).
- Core health: `GET /health`; channel healths: `GET /internal/{admin,merchant,checkout}/health`.
- Loopback metrics: `GET /metrics` when `METRICS_BIND` is set.
- Edge healths: `GET /health` on 4101/4102/4103; Fake Rails on 4104; backup/object daemons on 4090/4095.
- Storage ports: primary, replicas, cache, audit, logs, report read-only, unit of work, object vault.
- Realtime channels: `payment-gateway:invalidation:<topic>`.
- CLI: `core-rs serve|config validate|schema …|routes export|check|migrate …|seed base|sandbox-providers|fake-rails|synthetic|admin create|dev-users|seed-uat|cases …|audit …|ledger …|comms …`. `seed base` seeds reference data without provider blueprints; `seed sandbox-providers` (alias `seed fake-rails`) refuses non-SANDBOX planes and provisions blueprints + Fake Rails only on the Sandbox database.

### 5.2 Startup dependencies

| Dependency | Required | Failure behavior |
| :--- | :--- | :--- |
| mTLS server key/cert/CA | Yes in a deployed posture | Startup throws a clear error |
| PostgreSQL primary | Yes | Startup fails; the schema gate cannot pass |
| Schema version in `[51,53]` | Yes | `SCHEMA_VERSION_INCOMPATIBLE` before listen |
| Execution-plane row and provider policy | Yes in every posture | Boot fence refuses plane/flag/classification violations (`FATAL_PLANE_FENCE_VIOLATION`) |
| Testing-server attestation | Only when `TESTING_SERVER=true` | Config/boot refuses missing/expired/forged/wrong-fingerprint/wrong-key-id attestation; production refuses the flag |
| Redis | No | Warning; memory cache/throttle/revocation with DB fallback |
| Audit DB | No | Audit store is null; audit shipping is not started |
| Log DB | No | Access logs are dropped; step logs remain in the core database |
| Backup daemon | No | Backup writes return 503 |
| Object vault | Yes in production/multi-node | Storage routes 503; multi-node refuses to boot |
| Notification SMTP/SMS | Conditional | Email-primary auth returns maintenance when unconfigured |
| Fake Rails | Mandatory deployment service (not a core DB dependency) | Sandbox control/provider routes 503 if unavailable; Live core never requires it |

### 5.3 Config consumers outside the core loader

- The synthetic seeder and Fake Rails seed commands read their own Fake Rails variables.
- The object-storage and backup daemons have their own environment schemas.
- `pgctl` reads the typed TOML document and imports the legacy `deploy.env` key set once (`pgctl config import`).
- The frontends receive `VITE_*` build constants and the deployed admin runtime config.

## 6. Operational usage

### 6.1 Start core locally

```bash
cd backend-rs
cargo run -p pgctl -- pki dev --dir ../.local/certs
export DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith
export KMS_MASTER_KEY="$(openssl rand -base64 32)"
cargo run -p core-rs -- migrate deploy
cargo run -p core-rs -- seed base
cargo run -p core-rs -- serve
```

### Worker tuning keys

The production worker runtime reads these in addition to the `core/config.rs` keys (the generated env matrix scans `config.rs`, so these are documented here):

| Key | Default | Effect |
| :--- | :--- | :--- |
| `WORKER_PERIODIC_SCREENING_INTERVAL_MS` | `60000` | Periodic screening tick (was 5 s; Campaign v2 R2); the watch-list fingerprint still updates on the tick. |
| `WORKER_POLL_RECONCILE_EVERY_TICKS` | `12` | Gateway-inquiry reconcile cadence (12 x 5 s = 60 s). |
| `WORKER_COMMUNICATION_CONFIG_TTL_MS` | `30000` | Per-process communication settings snapshot TTL; `0` disables the cache. |
| `WORKER_NOTIFICATION_TEMPLATE_TTL_MS` | `60000` | Notification template cache TTL (bounded 256 entries, per `(code, channel, lang)`). |
| `WORKER_OUTBOX_NOTIFICATION_INTERVAL_MS` / `_BATCH_SIZE` | `5000` / `50` | Outbox notification worker cadence/batch (Campaign v2 R2). |
| `AUTH_MFA_CACHE_TTL_MS` | `5000` | Bounded (16k, ≤30 s) cache of `users.mfa_required` used by the staff/merchant MFA guard; `0` disables. |

`migrate deploy` applies the 83 migrations (schema 54); `seed base` loads the reference catalog; the Sandbox database additionally runs `seed sandbox-providers` (20 emulator families). A fresh database that has not been migrated fails the schema gate before serving.

### 6.2 Configure storage

- Set `DATABASE_URL` to the primary URL (through PgBouncer in a deployed stack).
- Set `DATABASE_REPLICA_URLS` for replica reads.
- Set `AUDIT_DATABASE_URL` and `LOG_DATABASE_URL` for the dedicated audit store and access-log sink (step logs stay in the core database).
- Set `REDIS_URL` or `REDIS_NODES` for shared cache/velocity, throttles, revocation and invalidation.
- `STORAGE_SHARD_COUNT` is the initial width of system GL accounts (default 16, range 1..256). The shard scaler widens hot accounts afterwards; `LEDGER_SHARD_SCALER_DRY_RUN=true` observes without widening.

### 6.3 Diagnose degradation

1. `GET /health` over mTLS and read `status`, `queue`, `leader` and `workers`.
2. `queue.error = QUEUE_HEALTH_UNAVAILABLE` means the database probe failed; check the primary/pooler.
3. `queue.oldestQueuedAgeMs` above threshold means the background-job worker is behind or failing; inspect `workers` for the offending worker and its `last_error`.
4. `leader.probeOk = false` or a missing expected key means singleton work is unprotected; check `LEADER_ELECTION_DATABASE_URL` and the session backend.
5. `/health` does not include storage, Redis, audit/log or backup health; use `/internal/admin/operations/metrics`, the backup overview and the object-storage console for those.

### 6.4 Rotate config

- Process env is read once; restart after a change. Certificate material reloads through `MTLS_RELOAD_SECONDS`/SIGHUP.
- Redis and pool URLs require a restart.
- Worker intervals/flags have both the env default and the dynamic `worker_controls` override; the override is applied on the next tick.
- Config values, feature flags and policies are versioned rows; a change is effective according to its window and is audited.
- Admin UI flags require a rebuild or a runtime-config update.

## 7. Status and deviations

### Implemented

- Strict Rust env schema with PostgreSQL-only URL validation and systemd-credential support.
- Schema-version boot gate, execution-plane fence, testing-server attestation/fingerprint/key-id checks and queue/lifecycle drain guard.
- TLS material hot reload, loopback metrics, readiness/SO_REUSEPORT handoff.
- Storage pools, replicas, audit/log/report pools, Redis fallback, plane-neutral fail-closed revocation and leader election.
- The production worker set with in-process runtime, claims, leases, advisory-lock leadership and lifecycle/compliance family gates.
- Rich `/health` (queue, leader, workers, release/commit), `tracing` logs and an access-log sink.
- Raw-body limits per route class and request-id propagation.
- Local/Redis realtime bus and the Evolution config/flags/policies/worker-control/sandbox-sync surfaces.
- Release identity (`APP_RELEASE`/`APP_COMMIT`) in every health payload.
- Fake Rails dedicated PostgreSQL store mode and manifest-derived embedded contract tables; per-plane object-storage/vault env.

### Partial

- **Access-log DB metrics.** The columns and setters exist; no driver populates them, so they read 0.
- **Process reload.** Only TLS material, dynamic config/flags/policies/worker controls and admin runtime config can change without a restart; everything else needs a process restart.
- **Admin UI flags.** The deploy document parses the visibility flags, but the Rust deploy does not apply them; the portal uses its committed runtime-config/build defaults.
- **Multi-host evidence.** Readiness/SO_REUSEPORT, node arrays and rolling plans exist; only single-host live runs are recorded.

### Missing / deferred

- A metrics/tracing exporter (Prometheus scrape is local and loopback; no OTLP exporter or tracing backend ships).
- A runtime config endpoint that mutates arbitrary env.
- Cron-style per-worker schedules beyond interval controls (deadlines use the business calendar).
- A boot-time object-vault health probe that blocks serving (storage routes report 503 instead).

### Known bugs / risks

- **Code risk:** the schema gate accepts N-1 by design, so a process can serve an older schema during a rolling deploy; the migration must remain backward-compatible for that window.
- **Operational risk:** `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY` disables protection against an undrained queue; use it only for a migration host.
- **Operational risk:** a plain `bind` without `PGCTL_LISTEN_REUSE_PORT`/readiness has the historical brief restart gap.
- **Documentation gap:** the old `LOG_LEVEL` knob is still a Fake Rails setting; core/edges use `RUST_LOG`.

## 8. Verification and tests

- `backend-rs/bins/core-rs/tests/**` covers the CLI, schema/migration rehearsal and Evolution end-to-end.
- `backend-rs/crates/pg-db/tests/live_pg.rs` covers the schema gate, pools, replicas and leader/session behavior (live PostgreSQL).
- `backend-rs/crates/pg-workers/tests/**` covers worker claims, health, retention and the remaining workers.
- `backend-rs/crates/pg-http/src/limits.rs`, `policy.rs` and `metrics.rs` cover body limits, policies and the loopback metrics registry.
- `backend-rs/crates/pg-config/src/**` covers env parsing, flags, policies, worker controls and sandbox sync plans.
- `backend-rs/bins/admin-edge/src/config.rs`, `merchant-edge/src/config.rs` and `checkout-edge/src/config.rs` cover edge validation and defaults.
- `backend-rs/bins/pgctl/src/commands_local.rs` covers the rendered service env, including session signing, Vault v2 and the sandbox core.

The finalization run executed `cargo nextest run --workspace` against PostgreSQL 18 + Redis (5,301 passed / 3 skipped / 0 failed) plus `core-rs migrate lint` (59), `routes check` (653), the schema gates and `git diff --check`.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §2.1 roles and boundaries, §9.1 durable timers/state rules.
- `design/90-archive/delivery-logs/opencode_technical_delivery_design.md` §28 PostgreSQL 18, storage engine, workers and horizontal scaling.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §2 storage engine ports and §3 outbox/read models.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` §6 ordered pipeline and env delivery.
- The historical Rust port architecture/features design documents were removed in the 2026-12-23 R8 cleanup; this part is current.

### Code paths

- `backend-rs/bins/core-rs/src/{main,config,state,worker_runtime,health,logging,http}.rs`.
- `backend-rs/crates/pg-config/src/{env,registry,flags,policies,workers,sandbox_sync}.rs`.
- `backend-rs/crates/pg-db/src/{lib,schema_gate,replica,uow,rls}.rs`.
- `backend-rs/crates/pg-workers/src/{runtime,health,monitor_checks,policy_registry}.rs`.
- `backend-rs/crates/pg-redis/src/{bus,invalidation,auth_state,revocation,sliding_window}.rs`.
- `backend-rs/crates/pg-http/src/{limits,metrics,trace,net,security}.rs`.
- `backend-rs/bins/{admin-edge,merchant-edge,checkout-edge,fake-rails-rs,object-storage-daemon-rs,backup-daemon-rs}/src/config.rs`.
- `backend-rs/bins/fake-rails-rs/src/{state,sql_compat,contracts,migrations}.rs` and `backend-rs/crates/pg-objstore/src/plane.rs`.
- Campaign closure (2026-12-17): `core-rs` config/attestation tests (14), worker-runtime lifecycle-drain tests, `pg-deploy-config` 121, `pg-deploy-plan` 289 + 3, `pg-provider-policy` 7, `pgctl` 546 + 4, fake-rails lib 167 + `tests/postgres.rs` 12 real-PG + portal_postgres 1 + conformance 11 + http 46; `pg-objstore` 35+1/object-storage-daemon plane tests 18; root Vitest 681. Integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored); no live multi-host deploy or browser run (external certification `BLOCKED_EXTERNAL`).
- `backend-rs/crates/pg-deploy-config/src/**` and `backend-rs/bins/pgctl/src/{commands_local,commands}.rs`.

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/stale-claims-register.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): the Fake Rails service environment sets `FAKE_RAILS_TRUST_PROXY_CLIENT_CERT=true` so only configured trusted proxies may forward `X-Ssl-Client-Cert` from the Nginx TLS listener; `ADMIN_SHOW_CHECKLISTS`/`ADMIN_SHOW_HELP_PANELS` runtime flags remain unchanged. Distributed edge limiter/Redis reconnect settings are unchanged.

- 2026-12-14 — v3opt 12: `ensure_communication_templates` inserts all sixteen auth templates (four codes × EMAIL/SMS × EN/AR) with one `jsonb_to_recordset` statement instead of one insert per row; `ON CONFLICT DO NOTHING` is unchanged, so a second or concurrent seeding and an operator-edited row are preserved.
- 2026-12-14 — v3opt 10: `ensure_evolution_seeded` batches the on-demand defaults: registry `config_definitions` (one `jsonb_to_recordset` upsert, `COALESCE(...,'null')` so a missing schema/default stays JSON null), `worker_controls` (`ON CONFLICT DO NOTHING`, operator edits win) and the four built-in `feature_flags` (`ON CONFLICT DO NOTHING`) each take one statement instead of one per row. The legacy worker-slug migration and the retry/SLA policy statements are unchanged.
- 2026-11-03: Initial canonical runtime/config part written against `5a24f6f+working-tree`.
- 2026-11-05: Security config keys (scanner, uploads, proxy trust, limiters).
- 2026-11-08: Pool wait budgets, raw SQL ledger switch, admin upload limits.
- 2026-11-13/26: Sandbox keys and the communication-channel bootstrap.
- 2026-12-17: Deployment identity/testing-server attestation env, mandatory Fake Rails/Sandbox limits, provider-policy boot fence, schema 51 contract and the `sandbox-providers` seed command.
- 2026-12-18 (round-3 remediation): schema 54 / 83 migrations; `FAKE_RAILS_DB_POOL_SIZE`/`FAKE_RAILS_PG_WRITER_QUEUE_MAX` bound Fake Rails PG resources; edges receive shared Redis URL/client credential paths and implement distributed fixed/sliding windows; cookie sessions use session-bound CSRF tokens; login/MFA throttles fail closed on shared-store failure; sandbox refunds/dedup queues; backup manifests signed; external PG policy convergence runs `core-rs migrate plane-policy`; provider docs Arabic coverage added.
- 2026-12-17 (audit remediation): schema 53 / 82 migrations; testing-server attestation key-id/fingerprint/rotation-overlap delivery and runtime recheck; lifecycle/compliance worker family gates + drain guard; `AUTH_REVOCATION_REDIS_URL` plane-neutral fail-closed revocation; Fake Rails PostgreSQL store opens (dedicated DB/role config, `FAKE_RAILS_DB_POOL_SIZE`) with manifest-derived embedded runtime contract tables; per-plane object-storage roots/KEK env and per-plane backup config. Residuals: per-process edge limiters, unwired per-session CSRF binding, Fake Rails portal session pruning/row-level merchant filtering, external live certification BLOCKED_EXTERNAL, pre-schema-52 manual vault upgrade and live two-host vault drill unrecorded.
- 2026-12-01/02: Rewritten for the Rust runtime: typed env loader, schema gate, plane fence, rustls reload, loopback metrics, readiness handoff, 28-worker runtime, worker health/leader health, Evolution config/flags/policies/worker controls, and the 48/59 migration contract.
- 2026-12-06: **remote Fake Rails control plane (DC-07, deploy side).** A Fake Rails host that does not also run a core is now accepted by validation (a remote host with no core at all still fails `FAKE_RAILS_CONTROL_REQUIRES_CORE`, and `seed.run_synthetic` is refused with `FAKE_RAILS_REMOTE_SEED_UNSUPPORTED` because the seeder speaks plain HTTP). `pg-deploy-plan::fake_rails` owns the control port (`nginx_port + 1`), the remote-topology test and the per-core decision. A remote core receives `FAKE_RAILS_CONTROL_URL=https://<rails-peer>:<nginx_port+1>` in `config.env`; systemd exports `FAKE_RAILS_CONTROL_CA_PATH=%d/tls-ca`, `FAKE_RAILS_CONTROL_CLIENT_CERT_PATH=%d/fake-rails-client-cert` and `FAKE_RAILS_CONTROL_CLIENT_KEY_PATH=%d/fake-rails-client-key` from `LoadCredential`. The co-located path stays `http://127.0.0.1:<port>` with no client leaf. The synthetic seeder remains co-located-only.
- 2026-12-06: external TLS database posture (`DATABASE_TLS_MODE`, `DATABASE_SSL_MODE`/`PG_SSL_MODE`, `DATABASE_CA_CERT`, `DATABASE_CLIENT_CERT`, `DATABASE_CLIENT_KEY`; `[database] tls_mode/ca_cert/client_cert/client_key/sslmode`) rendered into `DATABASE_SSLMODE` and the libpq certificate paths; managed clusters keep the internal CA.
- 2026-12-24 (UAT Studio v3.2 WP-01): SQLite `schema_version`/`PRAGMA user_version` advanced to 3 with additive `uat_v3_*` tables; `/api/health` reports `schemaVersion: 3`.
- 2026-12-23 (UAT redesign / R8): added UAT credential/env keys and LoadCredential names, `resolveDbPath` order (`UAT_DB_PATH` default `/var/lib/pg-uat/uat-studio.sqlite`), `DEV_PASSWORD` fallback resolution, `CHECKOUT_PUBLIC_BASE_URL`/`checkout_front_base_url`, UAT allowed hosts/origin and `core-rs admin seed-uat`; removed historical port-plan links.
