---
id: fake-rails.backend
title: Fake Rails Backend Architecture
status: partial
confidence: high
last_verified: 2026-12-05
verified_against: fake-rails-auto-approval-cpu-2026-12-05
code:
  - backend-rs/bins/fake-rails-rs/src/**
design_sources:
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#1-service-topology-isolation-boundary-workspace-layout
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#2-deployment-engine-integration-production-guardrails
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#3-single-user-authentication-architecture
tests:
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/fake-rails-rs/tests/golden_prng.rs
gaps:
  - Inbound rail requests are not authenticated or signature-verified; the emulator accepts any request that matches a route.
  - The SQLite store is a single-process writer; horizontal scaling and multi-instance shared state are unsupported.
  - The tester portal session token is still kept in browser localStorage by `fake-rails-front` (GAP-019 residual).
  - HTTPS webhook delivery and RSA-SHA256 signing shell out to `curl`/`openssl` because the pinned dependency set has no HTTP/RSA client; a host without them fails the delivery/signing.
  - A legacy v1 `fake_accounts` table (table-level unique `(rail_code, identifier)`) is not rebuilt into the v2 partial indexes; fresh and v2 stores are fine.
  - The SSE hub has no replay cursor and no client count (`sseClients` is omitted from the summary, matching the TypeScript JSON drop).
  - The auto-approval tick emits no log line or metric, so an operator cannot see approvals, skips or capture failures (FR-GAP-07).
  - `FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS` is not rendered by `pg-deploy-plan::service_env`; tuning it requires editing the service environment (FR-GAP-08).
  - Portal, rail and hosted approval paths still ignore `capture_hold` errors (TypeScript parity); only the auto-approval tick fails closed (FR-GAP-09).
---

# Fake Rails Backend Architecture

## 1. Purpose and scope

`fake-rails-rs` is a standalone, out-of-process payment-rails emulator. It exposes twenty gateway-shaped HTTP APIs, drop-in SDK scripts, a single-user tester portal API, a Sandbox control plane, a chaos engine, an outbound webhook queue, a settlement-statement generator and a stateful test-account ledger. It is used by the synthetic seeder, the Sandbox execution plane, the exhaustive rail suites and local/staging end-to-end journeys.

This part owns the process, configuration, isolated storage, HTTP composition and authentication surfaces of that service. It does not own the protocol matrix (`fake-rails.protocol`), the chaos/portal behaviour (`fake-rails.chaos`) or the core seeding/deployment wiring (`fake-rails.integration`).

The service is optional. `services.fake_rails.enabled` defaults to `false` in the deploy plan.

## 2. Design intent (extracted and synthesized from ./design)

The historical design requires a tier that is indistinguishable from real external switches from core's point of view while remaining completely isolated from the gateway database:

1. **Out-of-process isolation.** No PostgreSQL client, no `DATABASE_URL`, no `KMS_MASTER_KEY`, no shared memory with core. It persists transactions, step events, webhook deliveries, statements, accounts and portal audit rows in an embedded SQLite WAL store.
2. **All collection modes and phases.** The design promises nine collection modes and ten declarative phases.
3. **Zero-install operation.** A single Rust binary and an embedded SQLite file; no Redis, no external queue, no database service.
4. **Single tester identity.** One username/password from the environment, a signed JWT and a constant-time login comparison.
5. **Production deployability with hard guards.** The process refuses production mode unless `FAKE_RAILS_ALLOW_IN_PRODUCTION=true`, refuses weak/placeholder credentials and binds narrowly by default.
6. **Raw wire visibility.** Every rail request/response is recorded and exposed to the portal, including injected faults, latency and correlation ids.
7. **Seeder synchronisation.** The synthetic seeder handshakes and bulk-loads historical transactions/events through a shared seeder token or HMAC request signature.

Nginx terminates public TLS and serves the SPA. The Rust service can also terminate TLS itself when the optional certificate paths are set (`S-SEC-10`).

## 3. As-built architecture

### 3.1 Process entry point

`fake-rails-rs` is an ntex binary with three commands:

```bash
fake-rails-rs serve        # HTTP server (default)
fake-rails-rs db migrate   # create/upgrade the SQLite schema
fake-rails-rs db reset     # delete the store (WAL/SHM too) and recreate it
```

`serve`:

1. parses and validates the environment **before** creating the listener (a bad config exits non-zero);
2. builds optional rustls server material (TLS 1.3; client-certificate verification when a CA is set);
3. opens the SQLite store, seeds default scenarios and the five-per-rail test accounts;
4. starts the background loops (async auto-approval, expired-hold sweep) and the optional loopback `/metrics` listener;
5. starts the readiness listener when configured and serves the ntex app;
6. logs the environment and production opt-in flag; SIGTERM/SIGINT shut down cleanly.

`GET /health` returns `{status:"ok", service:"fake-rails-back", release, commit}`; `GET /hosted/health` returns `{ok:true, service:"fake-rails-hosted"}`.

### 3.2 Environment and guardrails

`src/config.rs` validates the environment (an optional `.env` is loaded by `pg_config::Env`). Required: `FAKE_RAILS_ADMIN_USER` (4–128), `FAKE_RAILS_ADMIN_PASSWORD` (12–512), `FAKE_RAILS_JWT_SECRET` (32–512) and `FAKE_RAILS_SEEDER_TOKEN` (32–512).

| Key | Default | Purpose |
| :--- | :--- | :--- |
| `NODE_ENV` | `development` | `development`/`test`/`production`. |
| `HOST` / `PORT` | `127.0.0.1` / `4104` | Listener binding. |
| `LOG_LEVEL` | `info` | Tracing filter. |
| `FAKE_RAILS_ENABLED` | `true` | Must be true to start. |
| `FAKE_RAILS_ALLOW_IN_PRODUCTION` | `false` | Explicit production opt-in. |
| `FAKE_RAILS_PUBLIC_BASE_URL` | `http://127.0.0.1:8444` | Hosted/SDK URLs and default webhook base. |
| `FAKE_RAILS_DATA_DIR` | `shared/data` | SQLite parent directory. |
| `FAKE_RAILS_DB_PATH` | `<data>/fake-rails.sqlite` | Store path (`:memory:` supported for tests). |
| `CORE_INBOUND_BASE_URL` | `http://127.0.0.1:4103/api/v1/inbound` | Default webhook target. |
| `FAKE_RAILS_CONTROL_TOKEN` | unset | `/control/*` bearer; production refuses an unset token. |
| `FAKE_RAILS_TRUST_PROXY` | `loopback` | `proxy-addr` semantics for the resolved client. |
| `FAKE_RAILS_PORTAL_ACCOUNT_LOCKOUT` | `5` | Per-account failed-login ceiling. |
| `FAKE_RAILS_ALLOWED_CIDRS` | `127.0.0.1/32,10.0.0.0/8,192.168.0.0/16` | Real-TCP-peer allowlist. |
| `FAKE_RAILS_WEBHOOK_ALLOWED_HOSTS` | empty | Extra webhook target hosts (SSRF allowlist). |
| `FAKE_RAILS_WEBHOOK_TIMEOUT_MS` | `10000` | Outbound webhook timeout. |
| `FAKE_RAILS_MAX_BODY_BYTES` | `10485760` | Request body cap. |
| `FAKE_RAILS_PORTAL_RATE_LIMIT` / `_WINDOW_MS` | `10` / `900000` | Failed logins per resolved client. |
| `FAKE_RAILS_TIMEOUT_HANG_MS` | `20000` | Timeout-hang fault delay. |
| `FAKE_RAILS_TIMEZONE` | `Africa/Tripoli` | IANA zone for daily limits/business dates. |
| `FAKE_RAILS_TLS_CERT_PATH` / `_KEY_PATH` | unset | PEM chain/key; must be set together. |
| `FAKE_RAILS_TLS_CA_PATH` | unset | Require and verify client certificates against this CA. |
| `METRICS_BIND` | unset | Loopback-only Prometheus listener. |
| `FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS` | `1000` | Auto-approval loop interval. |
| `APP_RELEASE` / `APP_COMMIT` | empty | `/health` payload. |

Startup guards emit stable codes and exit non-zero:

- `FAKE_RAILS_PRODUCTION_GUARD_BLOCKED` — production without the opt-in.
- `FAKE_RAILS_DISABLED` — `FAKE_RAILS_ENABLED=false`.
- `FAKE_RAILS_WEAK_CREDENTIALS` — default/placeholder/entropy-poor password, JWT secret or seeder token; equal JWT and seeder secrets; tester username equal to the password.
- `CONFIG_ERROR` — invalid IANA zone, TLS material, trust-proxy value or port.

### 3.3 Isolated SQLite store

`src/db.rs` opens one `rusqlite::Connection` behind a `Mutex` (the emulator is a single-box tester service), creates the data directory, applies `PRAGMA journal_mode=WAL`, `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout=5000`, then executes the embedded `schema.sql`. `now_iso()` produces RFC 3339 milliseconds with `Z` (the JS `toISOString()` shape); ids are UUIDv7.

`schema.sql` has 13 tables:

| Table | Purpose |
| :--- | :--- |
| `fake_rail_scenarios` | Per-rail persisted chaos configuration. |
| `fake_transactions` | Emulated payment records (wire/normalized amount, env, references, status, fate, account binding, webhook/redirect URLs). |
| `fake_step_events` | Wire request/response journal (redacted headers, raw body, response, fault, duration). |
| `fake_webhook_deliveries` | Durable outbound queue (attempts, state, schedule, signature-valid flag, response). |
| `fake_statements` | Generated statement metadata. |
| `fake_portal_audit` | Tester action audit. |
| `fake_accounts` | v2 test customers (5 personas × 20 rails, per-merchant copies, balances/limits/status/OTP/fault). |
| `fake_account_holds` | Atomic reservations with expiry. |
| `fake_account_movements` | Ledger of holds/captures/releases/refunds. |
| `fake_merchant_clearing_pools` | Per-merchant/rail clearing pools. |
| `fake_clearing_entries` | Clearing lines with statement run/include markers. |
| `fake_account_resets` | Reset audit. |
| `fake_schema_version` | Store schema version. |

Money is stored and calculated as decimal strings/integer micros (`1 LYD = 10 000`), never floating point.

#### 3.3.1 Background scheduler performance

`automation::spawn_background` starts the async auto-approval tick
(`FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS`, default 1000 ms, minimum 250 ms) and a 60-second
expired-hold sweep. The tick is a four-step read:

1. `chaos::scenario_map` reads every scenario once (one row per rail) and `canonical_rail_code`
   normalises the keys;
2. if no scenario has a positive `autoApproveAsyncAfterSec`, the tick returns `0` without reading
   `fake_transactions`;
3. otherwise it selects at most 200 pending rows with
   `status IN ('AWAITING_ACTION','INITIATED') AND is_seeded_historical = 0`
   (the partial index `idx_fake_tx_pending_created` matches the predicate exactly);
4. it captures the account hold, updates with `WHERE id = ? AND status IN (...)` so a concurrent
   portal action cannot be overwritten, and dispatches `payment.paid` only when the update changed
   a row.

The 2026-12-05 investigation found that the old tick full-scanned `fake_transactions` every
second, even with no rail configured, and called `get_scenario` per pending row (which re-ran the
twenty `INSERT OR IGNORE` default-scenario statements). On the 26 MB test store with 509 seeded
pending rows this was ~14.5 % CPU and ~18 MB/s of reads. The same tick now reads 20 scenario rows
per second when idle; enabling auto-approval costs one partial-index lookup (1–3 ms) instead of a
20–46 ms full scan. See `docs/reports/2026-12-05-fake-rails-auto-approval-cpu.md` for the evidence.

### 3.4 HTTP composition

`src/http.rs` routes:

- `GET /health`, `GET /hosted/health`;
- `GET /sdk` (script list + SRI) and `GET /sdk/{moamalat-lightbox.js|mpgs-session.js}`;
- `GET /rails/{gatewayCode}` (the base-URL reachability probe; returns a 200 health payload with the gateway/rail code and collection modes) and `/rails/{gatewayCode}/...` — the 20-rail protocol dispatcher;
- `/portal-api/...` — the tester portal (JSON/form/multipart-text body parsing);
- `/control/...` — the Sandbox control plane (same handlers, control token instead of tester JWT).

The TCP peer is checked against `FAKE_RAILS_ALLOWED_CIDRS` **before** routing; forwarded headers never widen or narrow that network boundary. The trusted-proxy client IP (`FAKE_RAILS_TRUST_PROXY`) is used only for login limiting and audit identity. Body parsing supports JSON/`+json`, form-urlencoded and a minimal text-part multipart parser (no file parts).

Errors are `{code, message, details?}` (no wrapper): a parse failure is `400 INVALID_BODY` with `details:[{path,message}]`, a missing route `404 NOT_FOUND`, an unexpected failure `500 SERVER_ERROR` with no stack trace.

### 3.5 Authentication surfaces

| Surface | Credential |
| :--- | :--- |
| `POST /portal-api/auth/login` | Tester username/password; constant-time SHA-256 comparison; per-IP and per-account failure windows; account lockout. |
| `/portal-api/*` | HS256 JWT (`role=FAKE_RAILS_TESTER`, 12 h) signed with `FAKE_RAILS_JWT_SECRET`. |
| `GET /portal-api/transactions/stream` | A single-use 30 s SSE ticket (`POST /transactions/stream-ticket`) in `?ticket=`; the tester token is never accepted in the query string. |
| `/portal-api/hosted/*` | Public; the session read returns a 15-minute transaction-bound `action_token`; the action POST requires `x-hosted-action-token`. |
| `/portal-api/internal/*` | `x-fake-rails-seeder-token` or a valid `x-fake-rails-seeder-signature`. |
| `/control/*` | `x-fake-rails-control-token` or a valid `x-fake-rails-control-signature`; an unset token is refused in production. |

Request signatures (`S-SEC-10`) use:

```text
t=<unix-seconds>,v1=<hex HMAC-SHA256(secret, "{t}.{METHOD}.{path}.{query-json}.{sha256(body)}")>
```

`query-json` is the sorted query map (`{}` when empty), the body hash is lowercase hex and `t` must be within 300 s. A present signature is authoritative: an invalid/stale signature fails closed even when a valid bearer token is also present. Both shared secrets are compared through fixed-length SHA-256 digests, so the comparison does not leak length.

`/hosted/session/:reference` returns a public projection with no `expected_otp` and no `webhook_url`; testers read the OTP on authenticated portal routes.

### 3.6 Portal routers, SSE and SDK

`src/portal.rs` mounts hosted, auth, transactions, scenarios, webhooks, statements, accounts, checkout-helper, clearing and internal seeder routes. `GET /portal-api/transactions/stream` is a real streamed `text/event-stream` (ready frame, events, 15 s ping comments). `src/events.rs` fans out to every connected tester; there is no replay cursor or client count.

`src/sdk.rs` serves the two generated scripts:

- `/sdk/moamalat-lightbox.js` — `window.Lightbox.Checkout.configure()/open()`;
- `/sdk/mpgs-session.js` — `window.PaymentSession.configure()/showLightbox()`.

Both build an iframe against `FAKE_RAILS_PUBLIC_BASE_URL/hosted/widget-frame`, pass configuration as query params and bridge `fake-rails:complete|error|cancel` messages. `GET /sdk` returns the scripts with a `sha384-<base64>` SRI hash; the seeded widget definitions still store an empty SRI array (see `fake-rails.integration`).

### 3.7 Redaction, metrics and observability

`src/redact.rs` replaces credential-bearing header values (`authorization`, `cookie`, `x-api-key`, `*-token`, the Fake Rails control/seeder tokens and signatures) with `[REDACTED]` when a step event is written and when it is read, so pre-existing rows are hidden too. `src/crypto.rs` never logs a secret or private key.

With `METRICS_BIND`, a loopback Prometheus endpoint serves `pg_fake_rails_http_*`, `pg_fake_rails_rail_requests_total` and `pg_fake_rails_socket_resets_total`. The access layer observes status/duration for every request.

## 4. Contracts and invariants

1. **No gateway database access.** No PostgreSQL/sqlx pool exists in the crate.
2. **One writable SQLite file.** The default is `FAKE_RAILS_DATA_DIR/fake-rails.sqlite`; WAL allows readers while a write is active, but the process assumes a single writer.
3. **Reference identity.** A transaction is resolved by gateway code plus our/provider/network reference, or by internal id; provider references are unique by schema.
4. **Money is exact.** Wire and normalized amounts are decimal strings backed by integer micros; no float arithmetic.
5. **Status vocabulary.** Rail rows use `INITIATED`, `AWAITING_ACTION`, `PAID`, `FAILED`, `CANCELLED`, `REFUNDED`; the core's attempt state machine is not mirrored.
6. **Deterministic OTP.** `derive_otp(seeder_token, rail_code, reference, length)` returns the same OTP for the same transaction; a static account OTP overrides it.
7. **Deterministic webhook secrets.** `derive_secret(seeder_token, gateway_code, purpose)` is shared with `core-rs seed fake-rails`.
8. **No implicit authentication of rails.** The emulator accepts any route-matching rail request (a documented protocol-fidelity gap).

## 5. Data / API / config / deployment surface

| Group | Base path | Notes |
| :--- | :--- | :--- |
| Rail emulation | `/rails/:gatewayCode/*` | 20 descriptors/22 gateway codes + aliases. |
| Rail health probe | `GET /rails/:gatewayCode` | 200 `{status,gateway,railCode,collectionModes}`; the core route-health base-URL probe uses it. |
| SDK | `/sdk`, `/sdk/{script}` | Generated scripts and SRI. |
| Tester portal | `/portal-api/*` | Tester JWT, hosted public subset, seeder token. |
| Control plane | `/control/*` | Sandbox control token/signature. |
| Health | `/health`, `/hosted/health` | Public. |

The deployment-facing keys are rendered by `pg-deploy-plan` from `services.fake_rails`; the crate's own schema is authoritative for defaults and validation.

## 6. Operational usage

```bash
cd backend-rs
cargo run -p fake-rails-rs -- serve
cargo run -p fake-rails-rs -- db migrate
cargo run -p fake-rails-rs -- db reset
cargo test -p fake-rails-rs
```

- Health: `curl http://127.0.0.1:4104/health`.
- Login: `POST /portal-api/auth/login`; then use the returned JWT on `/portal-api/*`.
- The tester SPA is `fake-rails-front` on port 5104 in development or the Nginx vhost in deployment.
- Delete the SQLite file (and `-wal`/`-shm`) or run `db reset` to start clean.
- Behind Nginx, forward `/rails`, `/portal-api`, `/sdk` and `/health` to the backend and keep the backend loopback-only. `/hosted/*` pages are served by the SPA; `/control/*` must not be exposed on a public vhost (core reaches it directly).

## 7. Status and deviations

### Implemented

- Standalone ntex service with no gateway-database dependency.
- SQLite WAL store with 13 tables, v2 accounts/holds/clearing and schema versioning.
- Rust environment validation with production/weak-credential/IANA-zone/TLS guards.
- Single-tester login, lockout, HS256 JWT, single-use SSE tickets, hosted action tokens, seeder/control shared secrets with optional HMAC request signatures.
- Seeder handshake/bulk seed; SSE hub; request redaction; error envelope.
- Generated Moamalat/MPGS SDK scripts with SRI.
- Optional TLS 1.3 listener and mTLS client verification.
- Stateful accounts/capture/release/refund/clearing, auto-approval and hold sweep.
- Loopback Prometheus metrics.

### Partial

- Rail requests are not authenticated, despite the design's protocol-fidelity claim.
- Portal rate limiting and JWT revocation are process-local and restart-scoped.
- SQLite is a single-process writer.
- HTTPS webhook delivery and RSA signing depend on external `curl`/`openssl`.
- SSE has no replay or client count.

### Missing / deferred

- A persistent tester session/revocation store.
- A formal SQLite migration framework beyond idempotent schema + `fake_schema_version`.
- Multi-instance/shared state.
- File-part multipart parsing (text parts only).

### Known risks

- A tester can approve a transaction without a real payment — intentional for spoof testing, but the control plane and portal must never be reachable from an untrusted network.
- The login limiter trusts the resolved client only from a configured trusted proxy; a bad proxy chain can collapse or spoof limiter identity (the CIDR allowlist still uses the real peer).
- Raw request bodies are stored (headers are redacted) in `fake_step_events`; the service must remain isolated.
- A rail handler can move a row between statuses directly; there is no state-machine enforcement beyond the route logic.

## 8. Verification and tests

```bash
cd backend-rs
cargo fmt -p fake-rails-rs -- --check
cargo clippy -p fake-rails-rs --all-targets -- -D warnings
cargo test -p fake-rails-rs
```

Coverage:

- `tests/http.rs` (35 ntex integration tests, fresh `:memory:` store plus a real temp-file restart): health, login/lockout/tickets, trusted-proxy limiter identity, seeder handshake + JSON/NDJSON bulk seed, Edfali/Sadad OTP (invoice_no, `x-pg-environment: LIVE`, wrong OTP, static account OTP, magic faults), 20-rail scenario catalogue/presets, transaction actions, webhook duplicate/tamper/dispute, SSRF target refusal, statements CSV/JSON/XLSX, hosted token flow, accounts CRUD/restore/reset, clearing, checkout-helper simulation, control token, a real-TCP socket-reset abort, metrics, redirect/embedded/push/wallet protocol shapes, unknown gateway/endpoint errors and SQLite persistence.
- In-file unit tests: PRNG/chaos/magic values (8), crypto canonicalisation/SRI/JWT (8), CIDR/trust-proxy (9), money (3), accounts ledger (9), webhook allowlist/dispatch (3), statements (6), TLS material (4), redaction (3), schema/db (4), config guards (5), SDK (3), routes/portal/http (~20).
- `tests/golden_prng.rs` (2): the committed TypeScript PRNG stream is reproduced bit-for-bit.
- `scripts/codespaces-smoke.ts` and `tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts` exercise the live binary when the stack is running.

## 9. Source references

### Design sections

- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` sections 1, 2 and 3.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` section 5.3 for the SQLite intent.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` section 8 for the implementation checklist.

### Code paths

- `backend-rs/bins/fake-rails-rs/src/{main,http,state,config,db}.rs`
- `backend-rs/bins/fake-rails-rs/src/schema.sql`
- `backend-rs/bins/fake-rails-rs/src/{portal,events,sdk,tls,net,redact,error}.rs`
- `backend-rs/bins/fake-rails-rs/src/{rails,accounts,chaos,webhook,statements,automation,money,crypto}.rs`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-03: initial canonical part (TypeScript `fake-rails-back`).
- 2026-11-13: v2 stateful accounts, holds, clearing and control plane.
- 2026-12-02: rewritten for `fake-rails-rs` (Rust/ntex): SQLite/rusqlite store, TLS listener, request signatures, redaction, auto-approval, metrics, real Rust tests and current gaps.
- 2026-12-05: fixed the idle auto-approval CPU burn: early exit when no rail has a delay, scenario map preloaded once per tick, partial index for pending live rows, seeded historical rows excluded, capture failures no longer mark `PAID`, guarded status update, and a `(state, expires_at)` hold-sweep index (schema v3).
- 2026-12-06: `GET /rails/{gatewayCode}` (and the equivalent empty path) now returns a 200 health payload. The route-health credential/base-URL probe GETs the configured gateway base URL; before this, every Fake Rails probe recorded a 404 and routes could never recover from `OPEN_BREAKER` on a Fake Rails test server. Other methods/paths are unchanged.
