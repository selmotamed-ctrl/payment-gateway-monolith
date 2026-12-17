---
id: fake-rails.backend
title: Fake Rails Backend Architecture
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/fake-rails-rs/migrations/**
  - provider-contracts/**
  - scripts/provider-contracts/build.ts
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
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/fake-rails-rs/tests/golden_prng.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - fake-rails-front/tests/**
  - tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts
  - tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts
gaps:
  - Fake Rails is mandatory infrastructure and production-hardened, but the runtime still uses the embedded SQLite store; `FAKE_RAILS_STORE=postgres` validates a URL and ships a committed PostgreSQL schema artifact (`migrations/postgres/0001_init.sql`) yet fails at startup with `FAKE_RAILS_STORE_UNAVAILABLE`. Multi-instance PostgreSQL persistence is not implemented.
  - Mutable rows are plane-namespaced (`execution_plane` column) inside one SQLite file, not a separate store/instance per execution plane.
  - The provider-contract manifests under `provider-contracts/` are not loaded or enforced by the Fake Rails runtime; `rails.rs` still carries a hand-maintained route table (not generated from manifests), though it now mounts canonical manifest endpoint aliases plus generic `/credential/check`, `/pre-initiate`, `/reversal[/:ref]` operations and `tests/provider_conformance.rs` loads all 20 manifests, resolves every endpoint to a mounted handler and calls every endpoint through `/providers/{provider}/v1/*` asserting no unknown route/gateway or 5xx. Per-provider validators/currency/amount-scale enforcement is not implemented.
  - Provider request authentication is enforced only when `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true`, a provider credential exists for the gateway/plane, or in production (production requires it). Non-production defaults do not authenticate legacy/lab calls.
  - Idempotency is persisted for HTTP mutations (`POST`/`PATCH`/`PUT`/`DELETE`) on `/rails/*`, `/providers/*`, `/portal-api/*` and `/control/*` with a 24 h default TTL; it is not wired into non-HTTP callers or multi-instance concurrency guarantees beyond the single SQLite writer.
  - `fake-rails-front` has been rebuilt with provider docs/credentials/accounts/scenarios/webhooks/diagnostics/help pages and EN/AR/theme controls; it has `bun run test:unit` (11 catalogue/helper tests), mocked-API Playwright specs (`exhaustive-fake-rails-portal.spec.ts` plus the login-geometry surface spec) and a local live-backend browser smoke (login/dashboard 20 providers/providers+detail/accounts/transactions/diagnostics 8/8/scenarios/statements/webhooks/help, no page errors after its stale local `dc` copy was replaced by the shared `@pg/ui` factory), but no automated live-stack portal journey is recorded yet.
  - SSE feed is process-local with no replay cursor; high-concurrency/multi-instance soak tests are not recorded (per-manifest HTTP conformance now exists in `tests/provider_conformance.rs`).
  - Capture/hold and lifecycle guards now validate open states, but some portal/hosted action paths still ignore hold-capture errors (`let _ = ...` observed in the tree) and the refund/capture/void operation matrix is not verified per provider.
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
- **Persistence:** embedded SQLite via rusqlite with WAL, opened through a versioned migration
  runner (`src/migrations.rs` and `migrations/sqlite/0001..0006`). A store advertising a newer
  schema version refuses to open. The committed `migrations/postgres/0001_init.sql` is a
  reference artifact only: selecting `FAKE_RAILS_STORE=postgres` with a validated
  `FAKE_RAILS_DATABASE_URL` currently fails at startup with `FAKE_RAILS_STORE_UNAVAILABLE` in the
  embedded build.
- **Execution-plane namespace:** every mutable table carries `execution_plane` (`SANDBOX` default
  or `LIVE`); `src/plane.rs` resolves the request plane from `x-pg-plane`/`x-pg-environment`/
  `x-execution-plane` headers, explicit portal/control query/body fields or the configured
  `FAKE_RAILS_EXECUTION_PLANE`/`FAKE_RAILS_PLANE_NAMESPACE`, rejecting unknown explicit values
  with `400 INVALID_EXECUTION_PLANE`. Accounts/scenarios/statements/transactions/webhooks are
  seeded and queried per plane. One SQLite file is still shared by both namespaces.
- Optional TLS/mTLS listener (`FAKE_RAILS_TLS_CERT_PATH`/`KEY_PATH`/`CA_PATH`), loopback
  `METRICS_BIND`, and TLS/health endpoints as before.

### 2.2 Configuration and production hardening

`src/config.rs` validates before listening:

- `FAKE_RAILS_ENABLED` must be true; `NODE_ENV=production` no longer requires an
  `FAKE_RAILS_ALLOW_IN_PRODUCTION` opt-in (deprecated/ignored). Production additionally requires
  `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true` and a strong `FAKE_RAILS_CONTROL_TOKEN`.
- Strong non-placeholder `FAKE_RAILS_ADMIN_USER`/`PASSWORD`, `FAKE_RAILS_JWT_SECRET` and
  `FAKE_RAILS_SEEDER_TOKEN` are required; weak/default/placeholder values and equal JWT/seeder
  tokens or username=password are rejected (`FAKE_RAILS_WEAK_CREDENTIALS`).
- New keys: `FAKE_RAILS_EXECUTION_PLANE`/`FAKE_RAILS_PLANE_NAMESPACE`,
  `FAKE_RAILS_STORE`/`FAKE_RAILS_DATABASE_URL`, `FAKE_RAILS_REQUIRE_PROVIDER_AUTH`,
  `FAKE_RAILS_PROVIDER_API_KEY`/`_SECRET`, `FAKE_RAILS_IDEMPOTENCY_TTL_SECONDS`,
  `FAKE_RAILS_TIMEZONE`, `FAKE_RAILS_TLS_*`, `METRICS_BIND`.
- Public base URL, expected inbound URL and timezone are validated; trusted-proxy, CIDR allowlist
  and portal lockout/rate settings are unchanged from the earlier port.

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
  requires it in production; the portal keeps its own JWT. `/providers/{provider}/v1/*` is now
  mounted as a provider-shaped alias of `/rails/{provider}` (same handlers, provider auth and
  plane resolution), canonical manifest paths are mounted as additive aliases where they differ
  from legacy paths, and handler-only generic operations (`GET /credential/check`,
  `POST /pre-initiate`, `POST /reversal[/:ref]`) answer without creating a transaction. A
  `resolve_runtime_endpoint` helper and `tests/provider_conformance.rs` prove every endpoint of
  all 20 manifests resolves and answers without unknown-route/gateway or 5xx errors.
  `/control/providers` plus `/control/providers/:code`, `.../openapi.json`, `.../asyncapi.json`
  and `.../docs` expose descriptor-derived provider contract views (the runtime still uses its
  hand-maintained route table, not the manifest files).

### 2.4 Lifecycle, holds and statements

- `src/lifecycle.rs` is a central state-machine guard (`validate_operation`, `is_open_status`,
  `is_refundable_status`, `is_captured_status`, `refund_result_status`) shared by rail handlers
  and portal actions: duplicate confirmation/capture, cancelling a paid transaction, refunding a
  released/cancelled/terminal state or reopening terminal rows return `409 INVALID_STATE`.
  `refund_result_status` distinguishes `REFUNDED` from `PARTIALLY_REFUNDED`.
- Accounts/holds now enforce hold state before capture (`HOLD_NOT_CAPTURABLE` when not `HELD`),
  carry `execution_plane` and `currency` through accounts/holds/movements/clearing and are seeded
  per plane; `capture_hold_conn`/`release_hold_conn` run inside transactions. Statements filter
  by plane, include `PARTIALLY_REFUNDED`, escape RFC 4180 CSV fields and neutralise spreadsheet
  formula prefixes; statement rows remain LYD-defaulted.
- **Residual:** some portal/hosted action paths still discard hold-capture errors with `let _ =`;
  the conformance suite proves every manifest endpoint is routed and answers without 5xx, but
  complete per-provider happy-path business outcomes (void/partial refund/capture/settlement per
  provider) are not yet proven. Idempotency is implemented in HTTP (`idempotency.rs`) but the
  underlying provider resource idempotency contract is not applied to direct Rust calls.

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
reconciliation/examples/changelog, OpenAPI 3.1 and AsyncAPI 3.0, plus `INDEX.md`). The generator's
`--check` gate verifies schema/reference integrity, coverage against `RAIL_DESCRIPTORS` and
`blueprints.json`, and output drift. The runtime does not yet load these manifests (see gaps);
`tests/provider_conformance.rs` provides black-box coverage of every manifest endpoint.

## 4. Contracts and invariants

1. Never touch the PostgreSQL gateway database; state stays in the Fake Rails store.
2. Production requires strong distinct secrets, provider auth and the control token; no weak or
   default credential starts.
3. Provider credentials are plane/merchant scoped and stored hashed; plaintext only on issue/rotate.
4. Shared container/lifecycle rules refuse duplicate/terminal transitions; hold capture requires
   a held amount.
5. URLs and bodies are redacted; callback targets are allow-listed; no raw secret is logged.
6. Mutable state is plane-namespaced; unknown explicit planes are rejected.

## 5. Verification and change history

Tests live beside the new modules (`provider_auth.rs`, `idempotency.rs`, `lifecycle.rs`, `plane.rs`, `migrations.rs`,
`redact.rs`, `statements.rs`, `config.rs`) and in `tests/http.rs` (covering readiness/health, provider credential issue/rotate/revoke, `/providers` auth, bootstrap credential auth, provider docs endpoints and idempotency replay/conflict/in-progress/expiry). `tests/provider_conformance.rs` loads every committed provider manifest, verifies all 20 descriptors/gateway codes/aliases and calls every manifest endpoint through `/providers/{provider}/v1/*` (no unknown-route/gateway, no 5xx). `tests/golden_prng.rs` pins the PRNG stream, and `fake-rails-front/tests/{catalogue,helpers}.test.ts` (11 tests) plus mocked-API Playwright specs (`tests/e2e/exhaustive/exhaustive-fake-rails-{portal,surface}.spec.ts`) cover the rebuilt portal; a local live-backend browser smoke also passed every major portal route. No automated live-stack portal test run is recorded; the tracker records code-verification results.

- 2026-12-17: provider authentication/credentials, persisted idempotency, `/providers/{provider}/v1/*` alias surface and descriptor-derived provider docs endpoints, plane namespace, versioned SQLite migrations,
  lifecycle state guard, production hardening without `allow_in_production`, field-aware body
  redaction, plane-scoped statements with RFC 4180/injection-safe CSV, portal credential/plane
  endpoints, hosted token single-use, and provider contract manifests + generated docs.
- 2026-12-17 (follow-up): canonical provider-contract path aliases and handler-only generic
  operations, `resolve_runtime_endpoint`, all-20-manifest HTTP conformance suite; Fake Rails portal
  live-backend smoke and shared `@pg/ui` `dc` re-export fix.
- 2026-12-05: idle auto-approval CPU fix (partial index, no full scan when no async delay).
- 2026-11-13/14: Fake Rails v2 accounts/holds/clearing/statements and Sandbox Studio controls.
