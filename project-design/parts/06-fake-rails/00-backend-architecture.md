---
id: fake-rails.backend
title: Fake Rails Backend Architecture
status: partial
confidence: high
last_verified: 2026-12-18
verified_against: round3-remediation-2026-12-18
code:
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/fake-rails-rs/migrations/**
  - backend-rs/bins/fake-rails-rs/migrations/postgres/0001_init.sql
  - backend-rs/bins/fake-rails-rs/migrations/postgres/0002_portal_sessions.sql
  - backend-rs/bins/fake-rails-rs/src/bin/fake-rails-load.rs
  - backend-rs/bins/fake-rails-rs/migrations/sqlite/**
  - provider-contracts/**
  - scripts/provider-contracts/build.ts
  - scripts/provider-contracts/runtime.ts
design_sources:
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#1-service-topology-isolation-boundary-workspace-layout
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#2-deployment-engine-integration-production-guardrails
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#3-single-user-authentication-architecture
tests:
  - backend-rs/bins/fake-rails-rs/src/provider_auth.rs
  - backend-rs/bins/fake-rails-rs/src/idempotency.rs
  - backend-rs/bins/fake-rails-rs/src/http.rs
  - backend-rs/bins/fake-rails-rs/src/lifecycle.rs
  - backend-rs/bins/fake-rails-rs/src/plane.rs
  - backend-rs/bins/fake-rails-rs/src/migrations.rs
  - backend-rs/bins/fake-rails-rs/src/redact.rs
  - backend-rs/bins/fake-rails-rs/src/statements.rs
  - backend-rs/bins/fake-rails-rs/src/sql_compat.rs
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - backend-rs/bins/fake-rails-rs/src/contracts_data.rs
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/portal_postgres.rs
  - backend-rs/bins/fake-rails-rs/src/webhook.rs
  - backend-rs/bins/fake-rails-rs/tests/golden_prng.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - fake-rails-front/tests/**
  - tests/unit/sandbox-provider-ui.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
  - tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts
  - tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts
gaps:
  - Fake Rails runs on its dedicated PostgreSQL 18 store when `FAKE_RAILS_STORE=postgres` (`sql_compat` bounded writer/read pools with `FOR UPDATE` row locks, transactional batch isolation, reconnect/readiness/schema reporting, `migrations/postgres/0001_init.sql` through `0004_portal_security_lifecycle.sql` schema version 4; SQLite schema version 9 is unit/dev only and production refuses any non-PostgreSQL store at the service boundary as well as deploy validation). 12 real-PG store tests + `portal_postgres` cover migration idempotence, lifecycle/refunds/statements, idempotency/concurrent single-slot writes, restart/reconnect/plane isolation, credentials, rollback and portal session persistence; durable `fake_refunds` records make provider refund references/replays unique and idempotent, and bounded PG writer queue/pool sizing (`FAKE_RAILS_PG_WRITER_QUEUE_MAX`, `FAKE_RAILS_DB_POOL_SIZE`) backpressure overload with `503 DB_WRITER_BUSY`; deferred clearing-pool upserts commit/rollback atomically with each transaction. Reference-host load/soak: 709 req/s, p99 85 ms at concurrency 32 and 563 req/s / p99 109 ms over a 60 s soak with 0 errors/invariant failures and 13 flat DB connections. Residual: live multi-host deploy unrecorded; one emulator process/database still serves both planes with plane-namespaced rows.
  - Runtime contract tables are generated from the 20 provider manifests into embedded Rust (`contracts.rs`/`contracts_data.rs` via `scripts/provider-contracts/runtime.ts`; fail-closed descriptors, auth families incl. token-endpoint/request-signature/mTLS fallback and overlap rotation, request validation/error catalog, canonical responses, capabilities/lifecycle/hosted/testing/examples contracts, guarded atomic transitions, partial capture OTP/post-confirm handling, holds/partial capture/clearing/partial reversal/dispute states, idempotency canonicalization/content-type/replay/recovery, csv/json/xlsx statements with cursors/totals/checksums, webhook signing profiles incl. RSA `evo_pay`, retries/claims/events/path tokens). `tests/provider_conformance.rs` (12 pass) calls every endpoint of all 20 manifests over HTTP. Webhook signing resolves a derived per-credential HMAC secret or the runtime RSA key (persistent `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH` in deployments; issue/rotate returns `webhookSecret`/`webhookPublicKey` for core seeding) and canonicalization matches core null/UTF-16 ordering; auto-approval captures holds/status/outbox atomically and `SENDING` webhook claims use lease recovery. Residual: optional XLSX statement/format parsing remains unavailable by documented decision (UI/API reject it), external official-provider certification is BLOCKED_EXTERNAL, committed onepay/neompay mTLS emulator fixtures remain test credentials, and live-stack E2E/browser journeys are not recorded. Provider credential lookups are authoritative and uncached (DB or writer-transaction connection), webhook signing key ids are preloaded outside write transactions, portal/control idempotency executes only after authentication/authorization scoped to actor/merchant/hosted token, and `POST /portal-api/sessions/revoke` revokes portal sessions.
  - Provider request authentication is enforced when `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true`, a credential exists for the gateway/plane, or production (mandatory); credential lookups hit the authoritative DB (or the writer transaction connection) rather than a process cache. HTTP idempotency is persisted with a 24 h default TTL and canonical replay/conflict/in-progress semantics; portal/control idempotency runs after authentication/authorization and is scoped to actor/merchant/hosted token.
  - `fake-rails-front` is rebuilt on `@pg/ui` with provider docs/credentials/accounts/scenarios/webhooks/statements/diagnostics/help and EN/AR/theme controls; it has 26 unit tests (`fake-rails-front/tests`), mocked-API Playwright specs (`exhaustive-fake-rails-portal.spec.ts` 28 pass plus the login-geometry surface spec) and a local live-backend browser smoke (20 providers, provider detail docs with shared `@pg/ui` `dc` factory, accounts, transactions, diagnostics 8/8, statements, webhooks, help). The tester portal now uses persistent revocable sessions (`fake_portal_sessions`), HttpOnly SameSite cookie support plus bearer compatibility, CSRF double-submit on cookie mutations, logout revocation, `POST /portal-api/sessions/revoke`, durable DB-backed login lockout and optional multi-user admin/tester roles with plane/merchant-scope checks; residual: no automated live-stack portal journey, background session pruning and full row-level merchant list/detail filtering remain open.
  - The SSE hub is process-local with no persisted replay cursor/multi-instance fan-out; the webhook dispatcher does not consult a transaction's pinned `WEBHOOK` failure fate; statement generation is download-only (no automated server-side delivery into core reconciliation).
---

# Fake Rails Backend Architecture

## 1. Purpose and scope

`fake-rails-rs` is the standalone, mandatory Fake Payment Rails emulator. It exposes the
provider-shaped `/rails/{gateway}/...` HTTP APIs, hosted pages and SDK scripts, a tester portal
API, a Sandbox control plane, provider credential management, deterministic chaos, stateful test
accounts/holds/clearing, webhooks, statements and a plane namespace. It is deployed in every
environment including production; the Sandbox plane (and an attested non-production testing
server's Live plane through normal provider configuration) uses it, while production/non-testing
Live must never use emulated providers.

It does not own the core ledger, PostgreSQL database or provider-contract generator. Those are
covered by `01-core-back/**`, `06-fake-rails/01-protocol-matrix.md` and
`project-design/parts/00-platform/05-sandbox-execution-plane.md`.

## 2. As-built architecture

### 2.1 Process and persistence

- One ntex binary (`serve` default, `db migrate`, `db reset`). It loads configuration before
  binding; bad configuration exits non-zero.
- **Persistence:** two supported modes behind one repository layer. `FAKE_RAILS_STORE=sqlite` (embedded rusqlite with WAL, versioned schema version 7 including portal sessions) is the unit/dev default; a store advertising a newer schema version refuses to open. `FAKE_RAILS_STORE=postgres` with `FAKE_RAILS_DATABASE_URL` opens the dedicated PostgreSQL 18 store through `src/sql_compat.rs` (bounded `sqlx` writer connections default 8 + 4 read connections, savepoint-isolated batch transactions, row/advisory locks and deferred clearing-pool upserts committed atomically, reconnect handling, `migrations/postgres/0001_init.sql` + `0002_portal_sessions.sql` schema version 2, readiness/schema reporting). Production refuses SQLite at `Config::validate` as well as deploy validation; local launchers create the dedicated Fake Rails database, migrate it and persist a 0600 RSA webhook key. Eleven real-PG tests in `tests/postgres.rs` cover migration idempotence, lifecycle/refunds/statements, idempotency/concurrent single-slot atomicity, multi-instance/restart persistence, plane isolation, credentials, rollback and deferred clearing atomicity, and `tests/portal_postgres.rs` covers session/logout/lockout persistence.
- **Execution-plane namespace:** every mutable table carries `execution_plane` (`SANDBOX` default or `LIVE`); `src/plane.rs` resolves the request plane from `x-pg-plane`/`x-pg-environment`/`x-execution-plane` headers, explicit portal/control query/body fields or the configured `FAKE_RAILS_EXECUTION_PLANE`/`FAKE_RAILS_PLANE_NAMESPACE`, rejecting unknown explicit values with `400 INVALID_EXECUTION_PLANE`. Accounts/scenarios/statements/transactions/webhooks are seeded and queried per plane. Residual: one emulator process and one store/database serve both plane namespaces (rows are plane-qualified and cross-plane inquiry fallback is removed).
- Optional TLS/mTLS listener (`FAKE_RAILS_TLS_CERT_PATH`/`KEY_PATH`/`CA_PATH`), loopback `METRICS_BIND`, and TLS/health endpoints as before; a `GET /rails/<gateway>` base-URL probe answers 200 with a descriptor/health payload (including the effective plane) for core route-health probes.

### 2.2 Configuration and production hardening

`src/config.rs` validates before listening:

- `FAKE_RAILS_ENABLED` must be true; `NODE_ENV=production` no longer requires an
  `FAKE_RAILS_ALLOW_IN_PRODUCTION` opt-in (deprecated/ignored). Production additionally requires
  `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true` and a strong `FAKE_RAILS_CONTROL_TOKEN`.
- Strong non-placeholder `FAKE_RAILS_ADMIN_USER`/`PASSWORD`, `FAKE_RAILS_JWT_SECRET` and
  `FAKE_RAILS_SEEDER_TOKEN` are required; weak/default/placeholder values and equal JWT/seeder
  tokens or username=password are rejected (`FAKE_RAILS_WEAK_CREDENTIALS`). Optional
  `FAKE_RAILS_PORTAL_USERS` JSON adds multi-user admin/tester accounts with optional plane/merchant scope; `Config` implements redacted `Debug`. Production refuses `FAKE_RAILS_STORE=sqlite` (`CONFIG_ERROR`).
- New keys: `FAKE_RAILS_EXECUTION_PLANE`/`FAKE_RAILS_PLANE_NAMESPACE`,
  `FAKE_RAILS_STORE`/`FAKE_RAILS_DATABASE_URL`, `FAKE_RAILS_DB_POOL_SIZE`,
  `FAKE_RAILS_PG_WRITER_CONNECTIONS`/`_PG_WRITER_BATCH_MAX`, `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH`,
  `FAKE_RAILS_REQUIRE_PROVIDER_AUTH`, `FAKE_RAILS_PROVIDER_API_KEY`/`_SECRET`,
  `FAKE_RAILS_ROTATION_OVERLAP_SECONDS`, `FAKE_RAILS_IDEMPOTENCY_TTL_SECONDS`,
  `FAKE_RAILS_TIMEZONE`, `FAKE_RAILS_TLS_*`, `METRICS_BIND`, `FAKE_RAILS_IN_MEMORY_TX`
  (refused in production and when PostgreSQL is selected).
- Public base URL, expected inbound URL and timezone are validated; trusted-proxy, CIDR allowlist
  and portal lockout/rate settings are unchanged from the earlier port. Deploy validation requires
  a dedicated Fake Rails PostgreSQL database/role/pool plus provider credentials/SSL in production.

### 2.3 Provider authentication and credentials

`src/provider_auth.rs` adds a plane-scoped provider credential domain (`fake_provider_credentials`):

- Issue/list/rotate/revoke through the control/portal API
  (`/control/credentials`, `/credentials` GET/POST, `/credentials/:id/rotate`, `revoke`); issue
  and rotate return the plaintext secret once (`keyId.secret` token and API key/secret fields).
  Secrets are stored as HMAC-SHA256 hashes keyed by the seeder token (`secret_hash`, never
  plaintext). Credentials have `provider`, optional `merchant_id`, `execution_plane`, `scheme`
  (`API_KEY`/`BEARER`), status, expiry and rotation lineage.
- `authenticate_provider_request` protects `/rails/*` requests when authentication is required
  (production default, explicit flag or existence of a credential for that gateway/plane).
  Accepted forms: `Authorization: Bearer <keyId>.<secret>`, `X-Api-Key` + `X-Api-Secret`, or a
  secret-only credential. Revoked/expired return 403; merchant-bound credentials require a
  matching `x-pg-merchant-id` (or `x-merchant-id`); unknown/invalid returns 401.
- A deterministic bootstrap credential can be configured with `FAKE_RAILS_PROVIDER_API_KEY` +
  `FAKE_RAILS_PROVIDER_API_SECRET` (validated pair).
- `/control/*` still uses `x-fake-rails-control-token` (or request signature) when configured and
  requires it in production; the portal keeps its own JWT. `/providers/{provider}/v1/*` is mounted
  as a provider-shaped alias of `/rails/{provider}` (same handlers, provider auth and plane
  resolution), canonical manifest paths are mounted as additive aliases where they differ from
  legacy paths, and handler-only generic operations (`GET /credential/check`, `POST
  /pre-initiate`, `POST /reversal[/:ref]`) answer without creating a transaction. Generated
  embedded manifest tables (`src/contracts.rs`/`contracts_data.rs`, emitted by
  `scripts/provider-contracts/runtime.ts`) drive endpoint/alias resolution, auth families and
  payloads (API_KEY, BASIC, PERMANENT_TOKEN, TOKEN_ENDPOINT, REQUEST_SIGNATURE incl. mTLS
  fallback, rotation overlap and revocation), request validation/error catalogue, canonical
  response fields, expected-status guarded transitions, statements and webhook signing.
  `resolve_runtime_endpoint` and `tests/provider_conformance.rs` (12 pass) prove every endpoint of
  all 20 manifests resolves and answers through `/providers/{provider}/v1/*` without
  unknown-route/gateway or 5xx. `/control/providers` plus `/control/providers/:code`,
  `.../openapi.json`, `.../asyncapi.json` and `.../docs` expose descriptor-derived contract views;
  `docs/providers/**` is regenerated by the same manifest generator.

### 2.4 Lifecycle, holds and statements

- `src/lifecycle.rs` is a central state-machine guard (`validate_operation`, `is_open_status`,
  `is_refundable_status`, `is_captured_status`, `refund_result_status`) shared by rail handlers
  and portal actions: duplicate confirmation/capture, cancelling a paid transaction, refunding a
  released/cancelled/terminal state or reopening terminal rows return `409 INVALID_STATE`.
  `refund_result_status` distinguishes `REFUNDED` from `PARTIALLY_REFUNDED`; transitions are
  atomic/canonical, OTP attempts have an expiry/cap, refunds/voids/capture/release/cancel and
  reversal/dispute states are enforced, and a negative or malformed amount cannot change a
  balance.
- Accounts/holds enforce hold state before capture (`CAPTURE_HOLD_NOT_ACTIVE` / `HOLD_NOT_CAPTURABLE`),
  carry `execution_plane` and `currency` through accounts/holds/movements/clearing and are seeded
  per plane; `capture_hold_conn`/`release_hold_conn` run inside transactions and update
  account/clearing balances atomically. A capture without an active held hold is refused and
  leaves the transaction unchanged. Statements filter by plane, include `PARTIALLY_REFUNDED`,
  use manifest negotiation (csv/json/xlsx with cursor/totals/checksum headers); CSV is RFC 4180
  and formula-prefix neutralised. The optional XLSX statement/format parser remains unavailable
  by documented decision.
- **Residual:** external official-provider sandbox certification and live-stack browser journeys
  are `BLOCKED_EXTERNAL`/unrecorded; direct non-HTTP callers do not use the HTTP idempotency
  cache; the SSE hub has no replay cursor.

### 2.5 Portal, control and evidence safety

`src/portal.rs` serves the tester portal API and `/control/*` for the Sandbox core. New endpoints
include provider listing (`providers` with `providerAuthRequired`) and credential management;
all portal/control reads filter by the resolved execution plane. The hosted action token is
single-use (`jti` consumed, expiry checked) and scoped to the transaction. Stored request/response
bodies and headers are redacted on read and field-aware body redaction (`src/redact.rs`, JSON and
form-urlencoded: OTP/PIN/PAN/CVV/tokens/secrets/passwords/cookies/authorization) protects step
events, while payloads keep non-sensitive references/amounts. Webhook targets are allow-listed at
acceptance and send time; redirects are not followed.

## 3. Provider documentation tooling

`provider-contracts/<provider>/v1/manifest.json` (20 families) and
`provider-manifest.schema.json` are validated by `scripts/provider-contracts/` and generate
`docs/providers/**` (per-provider README/auth/endpoints/lifecycle/webhooks/errors/testing/
reconciliation/examples/changelog, OpenAPI 3.1 and AsyncAPI 3.0, plus `INDEX.md`) and the embedded
Rust runtime descriptors (`scripts/provider-contracts/runtime.ts` → `src/contracts.rs` /
`contracts_data.rs`). The generator's `--check` gate verifies schema/reference integrity, 20-family
coverage against `RAIL_DESCRIPTORS` and `blueprints.json`, and output drift. `tests/provider_conformance.rs`
provides black-box HTTP coverage of every manifest endpoint, and `tests/postgres.rs` verifies the
dedicated PostgreSQL store end to end. Provider docs include Arabic overview/getting-started/authentication/errors for all 20 with English
portal chrome/glossary/learning content.

## 4. Contracts and invariants

1. Never touch the PostgreSQL gateway database; state stays in the Fake Rails store.
2. Production requires strong distinct secrets, provider auth and the control token; no weak or
   default credential starts.
3. Provider credentials are plane/merchant scoped and stored hashed; plaintext only on issue/rotate.
4. Shared container/lifecycle rules refuse duplicate/terminal transitions; hold capture requires
   a held amount; only transactional, canonical expected-status transitions are allowed.
5. URLs and bodies are redacted; callback targets are allow-listed; no raw secret is logged.
6. Mutable state is plane-namespaced; unknown explicit planes are rejected; a cross-plane inquiry
   cannot read the other plane's transaction.
7. PostgreSQL production deploy requires strong secrets, provider auth, control token and a
   dedicated database; replies are sent only after commit.

## 5. Verification and change history

Tests live beside the modules (`provider_auth.rs`, `idempotency.rs`, `lifecycle.rs`, `plane.rs`,
`migrations.rs`, `sql_compat.rs`, `contracts.rs`, `redact.rs`, `statements.rs`, `config.rs`) and
in `tests/http.rs` (47 pass), `tests/postgres.rs` (12 real-PG pass), `tests/portal_postgres.rs` (1
pass), `tests/provider_conformance.rs` (12 pass), `tests/golden_prng.rs` and the lib suite (168
pass). `fake-rails-front/tests` has 26 unit tests across 3 files; mocked-API Playwright specs
(`tests/e2e/exhaustive/exhaustive-fake-rails-{portal,surface}.spec.ts`, 28 portal pass) and a
local live-backend smoke cover the rebuilt portal (revocable cookie/CSRF sessions, multi-user
roles, logout, durable lockout). Integrated verification (2026-12-17): workspace `cargo test`
green on fresh PostgreSQL 18 + Redis, format/clippy clean; no live multi-host deploy or automated
live-stack browser journey is recorded.

- 2026-12-17: provider authentication/credentials, persisted idempotency, `/providers/{provider}/v1/*` alias surface and descriptor-derived provider docs endpoints, plane namespace, versioned SQLite migrations,
  lifecycle state guard, production hardening without `allow_in_production`, field-aware body
  redaction, plane-scoped statements with RFC 4180/injection-safe CSV, portal credential/plane
  endpoints, hosted token single-use, and provider contract manifests + generated docs.
- 2026-12-17 (follow-up): canonical provider-contract path aliases and handler-only generic
  operations, `resolve_runtime_endpoint`, all-20-manifest HTTP conformance suite; Fake Rails portal
  live-backend smoke and shared `@pg/ui` `dc` re-export fix.
- 2026-12-18 (round-3 remediation): PostgreSQL schema v4 (`0003_refunds_and_mtls.sql`, `0004_portal_security_lifecycle.sql`) with durable refund records, per-credential mTLS certificate pinning, bounded writer queue/pool sizing and fresh authoritative credential lookups; portal/control idempotency moved after auth with actor/merchant/hosted-token scope; session revoke route; mid-flight reversal/dispute lifecycle with partial amounts; provider descriptor/docs alignment (rotation paths `/control/credentials*`, mTLS CA wording, dpay no SDK script, statement schedule truth, Arabic overview/getting-started/authentication/errors for all 20, runtime contract tables include capabilities/lifecycle/hosted/testing/examples).
- 2026-12-17 (audit closure): dedicated PostgreSQL 18 store (`sql_compat`, `migrations/postgres/0001_init.sql`,
  bounded writer/read pools with row locks, readiness/schema, 12 real-PG store tests + 1 portal/session PG test), generated manifest runtime contract
  tables (auth/validation/atomic transitions/OTP/hold/statements/webhook signing/idempotency),
  cross-plane inquiry fallback removed, capture requires active hold, portal statement parity
  (window/amount/filter/download), Fake Rails portal 26 unit tests / 28 mocked Playwright pass;
  residuals: multi-instance HA claims/restart recovery, live multi-host deploy, XLSX parsing,
  portal row-level merchant-scope/session pruning, SSE replay and live browser certification (BLOCKED_EXTERNAL).
- 2026-12-05: idle auto-approval CPU fix (partial index, no full scan when no async delay).
- 2026-11-13/14: Fake Rails v2 accounts/holds/clearing/statements and Sandbox Studio controls.
