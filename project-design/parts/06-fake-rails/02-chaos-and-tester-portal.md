---
id: fake-rails.chaos
title: Fake Rails Chaos Engine and Tester Portal
status: partial
confidence: high
last_verified: 2026-12-19
verified_against: round4-remediation-2026-12-19
code:
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/portal.rs
  - backend-rs/bins/fake-rails-rs/src/webhook.rs
  - backend-rs/bins/fake-rails-rs/src/provider_auth.rs
  - backend-rs/bins/fake-rails-rs/src/plane.rs
  - backend-rs/bins/fake-rails-rs/src/http.rs
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - fake-rails-front/src/**
  - fake-rails-front/src/utils/**
  - fake-rails-front/src/utils/deliveries.ts
  - fake-rails-front/src/utils/readiness.ts
  - fake-rails-front/src/utils/markdown.ts
  - fake-rails-front/src/utils/format.ts
  - fake-rails-front/src/utils/labels.ts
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
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - fake-rails-front/tests/**
  - tests/unit/sandbox-provider-ui.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
  - tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts
  - tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts
gaps:
  - `fake-rails-front` is rebuilt on `@pg/ui` with provider docs, credentials/personas, accounts/clearing, scenarios, webhooks, statements, diagnostics, help and EN/AR + theme controls; it has 26 unit tests (`fake-rails-front/tests`), mocked-API Playwright specs (`exhaustive-fake-rails-portal.spec.ts` 28 pass plus the login-geometry surface spec) and a local live-backend browser smoke (loopback `fake-rails-rs` + built portal) covering login, dashboard (20 providers), provider detail docs, accounts, transactions, diagnostics 8/8, statements, webhooks and help. The tester portal uses persistent revocable sessions, HttpOnly cookie support plus bearer compatibility, CSRF double-submit on cookie mutations, logout, durable DB-backed login lockout and optional multi-user admin/tester roles with plane/merchant-scope checks; residual: no automated live-stack portal journey, session pruning and full row-level merchant filtering remain open.
  - Provider-docs assets are bundled into `dist` at build time from `docs/providers`/`provider-contracts`; runtime `/control/providers/...` and `/portal-api/providers/...` OpenAPI/AsyncAPI 3.0/docs views are rendered from the generated descriptor data. Station scenarios reset from the default preset with audit rows; clearing settlement is scoped/accumulated with `byCurrency` totals.
  - The SSE hub has no persisted replay cursor/resume and no multi-instance fan-out; a reconnect can lose events while disconnected.
  - The webhook dispatcher does not consult a transaction's pinned `WEBHOOK` failure fate (webhook anomalies are controlled separately); outbound signing uses manifest profiles but delivery claims are process-local rather than a cross-instance lease.
  - Statement generation remains download-only (filtered server-side by merchant/currency/window/amount); no automated server-side delivery into core reconciliation.
  - Multi-instance PostgreSQL concurrency is covered by real-PG tests (bounded writer/read pools, row locks, atomic duplicate confirmation and clearing rollback), and Round 4 final benchmarks reach 666–675 journeys/s in paired C=64 trials (one 2,551 burst; max p99 150.72 ms) plus 2,452.94 journeys/s at p99 31.50 ms, 0 errors/deadlocks and 4,451,316 exact captures over a 31-min C=64 soak (peak RSS 302 MiB, threads 108–127); one process/database still serves both plane namespaces. Optional XLSX statement parsing remains unavailable by decision (UI/API reject it); provider docs now include Arabic overview/quick-start/authentication/errors for all 20 providers.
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
rows via the partial index, and uses a status-guarded conditional `PAID` update with hold
capture validated inside the transaction (a failed capture leaves the row pending). Webhook
dispatch is invoked only after the transition commits. It still emits no metric/log line for
approvals/failures, and a multi-instance auto-approval/webhook soak is not recorded.

### 2.2 Portal/control API changes

`portal.rs` resolves an execution plane for every request (`resolve_http_plane`, query/header/body
or configured default) and scopes all transaction/account/scenario/statement/webhook queries to
it. New surfaces:

- `GET /control/credentials?provider=` (plane-scoped list; never returns secret hashes) and
  `POST /control/credentials`, `POST /control/credentials/:id/rotate`, `POST
  /control/credentials/:id/revoke` (see `provider_auth.rs`; plaintext returned only on issue/
  rotate; expiry/status projected).
- `GET /control/providers` (descriptor list plus `providerAuthRequired`/credential state),
  descriptor-derived OpenAPI/AsyncAPI 3.0/docs views and `/portal-api/providers` equivalents.
- Plane-scoped portal audit and statement lists with server-side merchant/currency/window/amount
  filtering across JSON/CSV/XLSX and stored downloads; scenario presets reset from the default
  cookie/manifest with audit rows.
- Hosted action tokens: `?plane` is forwarded, the transaction/token is validated before consume,
  and hosted action tokens are single-use (`jti` recorded, expiry checked and consumed via
  `consume_hosted_action_token`), so replaying a hosted action token returns an error.
- Stored request/response bodies are field-aware redacted on read (`redact.rs`) and headers remain
  redacted; secrets do not leak through the portal transcript. Diagnostics use `/ready` (503 body
  handling) rather than only `/health`; the portal session uses persistent revocable cookie/CSRF sessions with optional multi-user roles and logout.

The control plane still requires `x-fake-rails-control-token` (or signature) when configured, and
production requires it.

### 2.3 Webhooks and statements

Outbound webhook delivery keeps retry/backoff, duplicates, delay, out-of-order and corrupt-
signature behavior, with plane-scoped rows and allow-listed targets validated at creation and
send time (no redirects). Signing profiles/algorithms/headers/RSA (`evo_pay`)/path tokens are
generated from the 20 provider manifests; claim-before-send and `sent_at` only on SENT apply, and
replay/send-now are exposed on the portal `/transactions` and `/webhooks` pages. Statement
generation/CSV filter by plane/merchant/currency/window/amount, include `PARTIALLY_REFUNDED`,
include `byCurrency` totals, escape RFC 4180 fields and neutralise spreadsheet formula prefixes;
XLSX output negotiation works while the reference XLSX statement parser remains unavailable.
Clearing settlement is scoped and accumulated with no mixed-currency overwrite; credential
rotation/expiry/HMAC projections and audit rows are exposed.

### 2.4 Tester portal (`fake-rails-front`)

The SPA is rebuilt on `@pg/ui` (Vapor/TSX) with EN/AR i18n (`src/constants/i18nCatalogue.ts`, RTL)
and light/dark theme controls. Routes: `/dashboard` (readiness checks + live feed + pending
actions with status/currency/plane), `/providers` and `/providers/:code` (generated provider
contracts from `docs/providers`/`provider-contracts` including README/auth/endpoints/lifecycle/
webhooks/errors/testing/reconciliation/examples/changelog, OpenAPI/AsyncAPI downloads and live
provider descriptor/endpoints), `/merchants` (provider credentials issue/rotate/revoke and provider
test personas loaded from manifests), `/transactions` (filters, detail/wire inspector, hosted
session/helper preview, manual actions, refund/void/capture controls with amount validation and
webhook replay/send-now), `/accounts` (accounts/holds/movements/clearing pools, currency totals
and preset restore), `/scenarios` (per-rail scenario/preset editing and audit), `/webhooks`
(delivery inspection, replay/tamper, send-now and composer), `/statements` (server-filtered
generate/download with anomalies), `/diagnostics` (health/readiness checks), `/help` (glossary and
quick guide), plus hosted redirect/widget pages. Widget origins come from runtime configuration,
never a hardcoded localhost build constant; provider docs are bundled from `docs/providers` via a
Vite virtual module/middleware. The portal imports the shared `@pg/ui` `dc` factory (its former
local copy dropped router injection on `rerender: true` provider detail and is guarded by
`tests/unit/sandbox-provider-ui.test.ts`). Verification: 26 unit tests, mocked-API Playwright
(`exhaustive-fake-rails-portal.spec.ts` 28 pass + surface geometry) and a local live-backend
browser smoke covering all primary routes (20 providers, docs, accounts, transactions,
diagnostics 8/8, scenarios, statements, webhooks, help) with zero page errors. Residual: the
tester session uses revocable cookie/CSRF persistence with legacy bearer compatibility; the Round 4 live four-portal Playwright matrix covers tester portal login and EN/AR light/dark mobile/desktop rendering.

## 3. Contracts and invariants

1. Scenarios, accounts, statements, transactions and webhook deliveries are plane-namespaced and
   never cross planes through a reset or query.
2. Failure fate is deterministic per reference; magic inputs override the pinned fate as before.
3. Hosted action tokens are single-use and transaction-bound; no hosted session returns
   `expected_otp` or `webhook_url` in the public projection.
4. Stored evidence is redacted before display; webhook targets are allow-listed.

## 4. Verification

Unit tests in `chaos.rs`, `portal.rs`, `provider_auth.rs`, `plane.rs`, `redact.rs`, `statements.rs`
and `webhook.rs`; HTTP tests in `tests/http.rs` (47 pass); `tests/provider_conformance.rs` (12
pass), `tests/postgres.rs` (13 real-PG pass) and `tests/portal_postgres.rs` (1 pass) in `fake-rails-rs`; `fake-rails-front` unit tests
in `fake-rails-front/tests` (26 pass across 3 files including `session-auth.test.ts`); mocked-API Playwright specs
in `tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts` (login geometry) and
`tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts` (28 pass: dashboard, providers/docs,
accounts, scenarios, webhooks, statements, diagnostics/help and EN/AR); a local live-backend
browser smoke against loopback `fake-rails-rs` verified the built portal's primary routes with
zero page errors after the `dc` fix. Integrated audit-closure workspace tests (2026-12-17):
`cargo test --workspace` green on fresh PostgreSQL 18 + Redis; fake-rails-front type-check and
build pass; root Vitest 62 files / 681 tests; mocked Playwright admin+merchant+checkout 176
passed / 11 live skips.

- 2026-12-17: plane-scoped scenarios/portal, provider credential/provider portal/doc endpoints,
  single-use hosted action token, statement CSV/formula hardening, body redaction and persisted
  idempotency; `fake-rails-front` rebuilt with provider docs/credentials/accounts/scenarios/
  webhooks/diagnostics/help routes, @pg/ui shell and EN/AR/theme controls; `fake-rails-front` unit tests and mocked-API Playwright specs added.
- 2026-12-17 (follow-up): local live-backend browser smoke passed all primary portal routes and
  exposed the stale local `dc` copy; `fake-rails-front/src/utils/dc.ts` re-exports `@pg/ui` and
  `tests/unit/sandbox-provider-ui.test.ts` guards every portal's shared factory import.
- 2026-12-17 (audit closure): portal statement merchant/currency/window/amount filtering and
  stored download parity, scenario default reset + audit rows, clearing settle scoping/
  accumulation/byCurrency, credential HMAC/expiry/audit projections, diagnostics `/ready`,
  webhook/live-feed and pending-action status/currency/plane fixes, `?plane` hosted forwarding
  and validate-before-consume, widget origin runtime config; 26 unit tests, mocked Playwright 28
  pass and local live-backend smoke clean; revocable cookie/CSRF session/durable lockout/multi-user roles added; residual live-stack browser
  journey pending.
- 2026-12-05: idle auto-approval CPU burn fix.
- 2026-11-13/14: accounts/holds/clearing/statements and Sandbox Studio controls.

- 2026-12-19 (round-4 remediation): tester portal streams are plane-scoped and merchant-scoped sessions cannot open global streams or tickets; session revoke is scoped to the caller plane (plane-scoped admins cannot revoke global/LIVE sessions); login failure counting is transactional/atomic across replicas and pruning uses `FAKE_RAILS_PORTAL_RATE_WINDOW_MS`; portal clearing grouping returns `byCurrency` while `rows`/`totals` honor the requested currency; transaction detail/actions, hosted actions and checkout simulation use row locks + status CAS; login accounts/currency endpoints reject cross-currency identifier conflicts.
