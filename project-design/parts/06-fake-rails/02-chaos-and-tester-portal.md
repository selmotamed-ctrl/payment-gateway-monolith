---
id: fake-rails.chaos
title: Fake Rails Chaos Engine and Tester Portal
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/portal.rs
  - backend-rs/bins/fake-rails-rs/src/webhook.rs
  - backend-rs/bins/fake-rails-rs/src/provider_auth.rs
  - backend-rs/bins/fake-rails-rs/src/plane.rs
  - fake-rails-front/src/**
  - packages/ui/src/**
design_sources:
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#5-probabilistic-chaos-failure-injection-engine
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#6-single-user-tester-portal-dashboard-architecture-fake-rails-front
tests:
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/portal.rs
  - backend-rs/bins/fake-rails-rs/src/provider_auth.rs
  - backend-rs/bins/fake-rails-rs/src/plane.rs
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - fake-rails-front/tests/**
  - tests/unit/sandbox-provider-ui.test.ts
  - tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts
  - tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts
gaps:
  - `fake-rails-front` has been rebuilt on `@pg/ui` with provider docs, credentials/personas, accounts/clearing, scenarios, webhooks, statements, diagnostics, help and EN/AR + theme controls; it has `bun run test:unit` (11 catalogue/helper tests), mocked-API Playwright specs (`exhaustive-fake-rails-portal.spec.ts` plus the login-geometry surface spec) and a local live-backend browser smoke (loopback `fake-rails-rs` + built portal) that verified login, dashboard (20 providers), providers list/detail docs, accounts, transactions, diagnostics (8/8 checks), scenarios, statements, webhooks and help with no page errors; it found and fixed the stale local `dc` copy (now re-exporting the shared `@pg/ui` factory, guarded by `tests/unit/sandbox-provider-ui.test.ts`). No automated live-stack portal journey is recorded yet.
  - Provider-docs assets are baked into `dist` at build time from `docs/providers`/`provider-contracts`; the backend `/control/providers/...` and `/portal-api/providers/...` OpenAPI/AsyncAPI/docs views are descriptor-derived and can lag the generated files.
  - The SSE hub has no replay cursor/resume and no multi-instance fan-out; a reconnect loses events while disconnected.
  - The webhook dispatcher does not consult a transaction's pinned `WEBHOOK` failure fate (webhook anomalies are controlled separately).
  - Statement generation remains download-only; no automated server-side delivery into core reconciliation.
  - Multi-instance concurrent behavior is unverified; the store is one embedded SQLite file (HTTP idempotency is now persisted and covered by backend tests).
---

# Fake Rails Chaos Engine and Tester Portal

## 1. Purpose and scope

This part covers the deterministic/probabilistic failure engine, outbound webhook anomalies,
settlement statements, the tester portal API and the `fake-rails-front` SPA. It does not cover the
backend process/auth/credentials (`fake-rails.backend`), the provider protocol/manifests
(`fake-rails.protocol`) or core seeding/deployment (`fake-rails.integration`).

## 2. As-built architecture

### 2.1 Scenario model and chaos engine

`chaos.rs` keeps the deterministic mulberry32 + FNV-1a PRNG (`tests/golden_prng.rs` pins the
stream) and the `Scenario` model (`enabled`, `overall_failure_chance_percent`, phase breakdown,
failure-mode weights, latency range, `auto_approve_async_after_sec`, webhook behavior). Ten
failure modes and five fail phases (`INITIATE`, `SUBMIT`, `VERIFY`, `WEBHOOK`, `REFUND`) are
preserved; magic OTPs/phones (`0000`/`000000`, `999999`, `500500`, `408408`, suffixes
`9901/9902/9905/9906/9907`) still force outcomes. Scenarios are now seeded and looked up per
execution plane (`get_scenario_in_plane`, `list_scenarios_in_plane`, `save_scenario_in_plane`,
`reset_all_scenarios_in_plane`), so a Sandbox reset cannot wipe testing-server Live scenarios.

The idle auto-approval loop retains the earlier CPU fix: it returns without touching
`fake_transactions` when no rail configures an async approval delay, scans only unseeded pending
rows via the partial index, and uses a status-guarded `PAID` update. It still emits no metric/log
line for approvals/failures.

### 2.2 Portal/control API changes

`portal.rs` resolves an execution plane for every request (`resolve_http_plane`, query/header/body
or configured default) and scopes all transaction/account/scenario/statement/webhook queries to
it. New surfaces:

- `GET /control/credentials?provider=` (plane-scoped list; never returns secret hashes) and
  `POST /control/credentials`, `POST /control/credentials/:id/rotate`, `POST
  /control/credentials/:id/revoke` (see `provider_auth.rs`; plaintext returned only on issue/
  rotate).
- `GET /control/providers` (descriptor list plus `providerAuthRequired`/credential state).
- Plane-scoped portal audit and statement lists; `GET /portal-api/accounts` etc. filter by plane.
- Hosted action tokens are now single-use: `jti` is recorded and consumed with an expiry check
  (`consume_hosted_action_token`), so replaying a hosted action token returns an error.
- Stored request/response bodies are field-aware redacted on read (`redact.rs`) and headers remain
  redacted; secrets do not leak through the portal transcript.

The control plane still requires `x-fake-rails-control-token` (or signature) when configured, and
production requires it; the tester portal keeps its JWT.

### 2.3 Webhooks and statements

Outbound webhook delivery keeps retry/backoff, duplicates, delay, out-of-order and corrupt-
signature behavior, with plane-scoped rows and allow-listed targets validated at creation and
send time (no redirects). Statement generation/CSV now filter by plane, include
`PARTIALLY_REFUNDED`, escape RFC 4180 fields and neutralise spreadsheet formula prefixes;
statement rows still default to LYD. Replay/send-now are exposed on the portal `/transactions` and `/webhooks` pages and through the portal API.

### 2.4 Tester portal (`fake-rails-front`)

The SPA has been rebuilt on `@pg/ui` (Vapor/TSX) with EN/AR i18n (`src/constants/i18nCatalogue.ts`, RTL) and light/dark theme controls. Routes: `/dashboard` (readiness checks + live feed + pending actions), `/providers` and `/providers/:code` (generated provider contracts from `docs/providers`/`provider-contracts` including README/auth/endpoints/lifecycle/webhooks/errors/testing/reconciliation/examples/changelog, OpenAPI/AsyncAPI downloads and live provider descriptor/endpoints), `/merchants` (provider credentials issue/rotate/revoke and provider test personas loaded from manifests), `/transactions` (filters, detail/wire inspector, hosted session/helper preview, manual actions and webhook replay/send-now), `/accounts` (accounts/holds/movements/clearing pools and preset restore), `/scenarios` (per-rail scenario/preset editing and audit), `/webhooks` (delivery inspection, replay/tamper, send-now and composer), `/statements` (generate/download with anomalies), `/diagnostics` (health/readiness checks), `/help` (glossary and quick guide), plus hosted redirect/widget pages. Provider docs are bundled from the repository `docs/providers` and `provider-contracts` via a Vite virtual module/middleware. The tester JWT remains in localStorage (`fake-rails-token`). Residual: the rebuilt pages and EN/AR catalogue are covered by unit tests (`fake-rails-front/tests/*.test.ts`, 11 tests), mocked-API Playwright journeys (`tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts`) and a local live-backend browser smoke (all primary routes including providers/detail with 20 providers and 8/8 diagnostics), but no automated live-stack portal journey is recorded yet. The portal now imports the shared `@pg/ui` `dc` factory; its former local copy dropped router injection on `rerender: true` provider detail (`useRoute()` undefined) and was fixed.

## 3. Contracts and invariants

1. Scenarios, accounts, statements, transactions and webhook deliveries are plane-namespaced and
   never cross planes through a reset or query.
2. Failure fate is deterministic per reference; magic inputs override the pinned fate as before.
3. Hosted action tokens are single-use and transaction-bound; no hosted session returns
   `expected_otp` or `webhook_url` in the public projection.
4. Stored evidence is redacted before display; webhook targets are allow-listed.

## 4. Verification

Unit tests in `chaos.rs`, `portal.rs`, `provider_auth.rs`, `plane.rs`, `redact.rs`, `statements.rs`
and `webhook.rs`; HTTP tests in `tests/http.rs`; `fake-rails-front` unit tests in
`fake-rails-front/tests/{catalogue,helpers}.test.ts` (11 tests); mocked-API Playwright specs in
`tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts` (login geometry) and
`tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts` (dashboard, providers/docs,
accounts, scenarios, webhooks, statements, diagnostics/help and EN/AR); a local live-backend
browser smoke against loopback `fake-rails-rs` verified the built portal's primary routes with
zero page errors after the `dc` fix.

- 2026-12-17: plane-scoped scenarios/portal, provider credential/provider portal/doc endpoints,
  single-use hosted action token, statement CSV/formula hardening, body redaction and persisted
  idempotency; `fake-rails-front` rebuilt with provider docs/credentials/accounts/scenarios/
  webhooks/diagnostics/help routes, @pg/ui shell and EN/AR/theme controls; `fake-rails-front` unit tests and mocked-API Playwright specs added.
- 2026-12-17 (follow-up): local live-backend browser smoke passed all primary portal routes and
  exposed the stale local `dc` copy; `fake-rails-front/src/utils/dc.ts` re-exports `@pg/ui` and
  `tests/unit/sandbox-provider-ui.test.ts` guards every portal's shared factory import.
- 2026-12-05: idle auto-approval CPU burn fix.
- 2026-11-13/14: accounts/holds/clearing/statements and Sandbox Studio controls.
