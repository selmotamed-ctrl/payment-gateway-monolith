<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# fake-rails-front blueprint

Generated from: `fake-rails.chaos`, `fake-rails.integration`.

## Fake Rails Chaos Engine and Tester Portal

> Status: `partial` · Last verified: 2026-12-17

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

## Core Integration and Deployment

> Status: `partial` · Last verified: 2026-12-17

## 1. Purpose and scope

This part describes how `core-rs`, the edges and `pgctl` integrate with the mandatory Fake Rails
emulator: provider classification and policy, Sandbox provider seeding, egress and flow execution,
testing-server attestation, deploy planning/hardening and the checkout/portal surfaces.

It does not repeat emulator internals (`fake-rails.backend`), the rail protocol/manifests
(`fake-rails.protocol`) or chaos/portal behaviour (`fake-rails.chaos`).

## 2. Provider policy and flow integration

- Every gateway integration carries `provider_source` (`EMULATED_FAKE_RAILS`/`OFFICIAL_PROVIDER`)
  and `provider_environment` (`EMULATOR`/`SANDBOX`/`PRODUCTION`), immutable once created. The
  shared `pg-provider-policy` crate governs the legal pair and deployment × plane matrix (see
  `00-platform/05-sandbox-execution-plane.md` §2). `core-rs` validates gateway creation/updates
  with the same matrix (`400 PROVIDER_POLICY_VIOLATION`) and snapshots the classification onto
  attempts, wire logs and routes via schema 51 triggers.
- The checkout/flow executor receives the attempt's provider snapshot. In the Sandbox plane:
  - `EMULATED_FAKE_RAILS` (or legacy unclassified) integrations are pinned to scoped Fake Rails
    hosts (`ALLOW_FAKE_RAILS_HOSTS` ∩ `FAKE_RAILS_ALLOWED_HOSTS` ∩ gateway `allowed_hosts`) and
    receive the Fake Rails private-address/plain-HTTP relaxation in non-production testing setups;
  - `OFFICIAL_PROVIDER`/`SANDBOX` integrations use the normal HTTPS/public-address host allowlist
    and egress policy and are refused if they target Fake Rails (`PROVIDER_POLICY_VIOLATION`);
    they require `provider_environment=SANDBOX` on the Sandbox plane.
  - Official production providers cannot exist on the Sandbox plane (DB/API/flow policy).
- On the Live plane, `EMULATED_FAKE_RAILS` and `OFFICIAL_PROVIDER`/`SANDBOX` are accepted only
  with a verified non-production testing-server attestation (official sandbox additionally with
  `ALLOW_OFFICIAL_SANDBOX_ON_LIVE=true`). The deployed Live core receives no Fake Rails
  flags/credentials/control URL or client certificate; emulated integration on an attested
  testing server uses the normal per-integration provider configuration and credentials.
- Inbound callbacks verify the channel's `execution_plane` against the core plane and `:env`
  segment (`INBOUND_PLANE_MISMATCH`).

## 3. Seeding and provisioning

- `core-rs seed base` no longer seeds production blueprints (`blueprints: false` default); it seeds
  reference/template data only and is safe for both planes.
- `core-rs seed sandbox-providers` (historical alias `seed fake-rails`) checks
  `system_execution_plane.plane = 'SANDBOX'` and optional `SANDBOX_DB_NAME` database equality,
  then seeds blueprints with Sandbox classification (`EMULATED_FAKE_RAILS`/`EMULATOR`, provenance
  `EMULATOR_FIXTURE`) and points only emulated rows at Fake Rails:
  - `update_environments` rewrites emulated gateways' base URLs to
    `${FAKE_RAILS_PUBLIC_BASE_URL}/rails/<gateway>` and unions allowed hosts (`FAKE_RAILS_ALLOWED_HOSTS`,
    `127.0.0.1`, `localhost`);
  - `update_widgets` points Moamalat/MPGS widget scripts at the browser-facing Fake Rails base;
  - `update_webhook_channels` assigns `<gateway>-webhook` tokens to emulated `WEBHOOK` channels;
  - `update_credential_secrets` writes the emulator demo credential manifest derived from
    `FAKE_RAILS_SEEDER_TOKEN` (`hex(HMAC-SHA256(token, "fake-rails:<gateway>:<purpose>"))`) into
    PLATFORM credential sets, sealed in the Vault unless `SEED_PLAINTEXT_SECRETS=true`.
  The command refuses a Live database and uses the seeder token read from the core process
  environment (not CLI flags).
- On a normal Live database, `seed base` seeds no provider rows; operators create official
  production integrations (and, on an attested testing server, emulated Live integrations through
  the normal admin integration flow) with their own base URLs, credentials and routes. On a
  Sandbox database, official sandbox integrations are configured the same normal way; they are
  never seeded from Live.
- **Deploy wiring:** the Sandbox database stage in `orchestrate.rs` runs
  `migrate deploy`, `seed base` and `seed sandbox-providers`; the Live bootstrap no longer seeds
  Fake Rails. A live fresh-deploy run of that stage is still unrecorded.

## 4. Deploy integration

The deploy config and planner now treat Fake Rails and Sandbox as mandatory infrastructure (see
`00-platform/05-sandbox-execution-plane.md` §8 and `07-deploy/**`):

- validation refuses `SANDBOX_ENABLED=false` (`SANDBOX_MANDATORY`) and `FAKE_RAILS_ENABLED=false`
  (`FAKE_RAILS_MANDATORY`); production Fake Rails requires HTTPS public base URL, TLS, narrow
  tester CIDRs, explicit secret references and non-weak values; non-production `.env` compilation
  auto-generates missing Fake Rails secrets. `FAKE_RAILS_ALLOW_IN_PRODUCTION` is deprecated and
  ignored.
- testing-server fields `TESTING_SERVER`/`ALLOW_OFFICIAL_SANDBOX_ON_LIVE` (and legacy
  `IS_TEST_SERVER`) are modelled/imported/validated; production refuses the designation; `pgctl`
  owns the Ed25519 signing key and issues/delivers the attestation only on a non-production
  testing server.
- planning always includes the Fake Rails service/vhost/control proxy and Sandbox core (including
  a dedicated Sandbox host without the `core` role); firewall/Nginx/PKI/storage plans include both
  core planes. `verify.rs` refuses a plan missing a mandatory service prefix; production mTLS
  verification refuses listener-only fallback.
- `service_env`/`commands_local` use one `core_provider_policy` renderer: Sandbox core gets Fake
  Rails flags/URLs/allowlists/seeder/control credentials (and remote internal-TLS client leaf when
  remote); Live core gets none. `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED=false` while the vault is
  shared.

## 5. Provider contracts and documentation

`provider-contracts/<provider>/v1/manifest.json` documents 20 families; generated provider
manuals, OpenAPI 3.1 and AsyncAPI 3.0 live under `docs/providers/**` (see
`06-fake-rails/01-protocol-matrix.md`). `bun scripts/provider-contracts/build.ts --check` is the
drift gate. `fake-rails-front` bundles them for the tester console; the runtime exposes
`/providers/{provider}/v1/*` alias endpoints, canonical manifest path aliases, handler-only
generic operations and descriptor-derived docs endpoints, but does not load the manifest files or
generate fixtures from them yet. `fake-rails-rs/tests/provider_conformance.rs` loads all 20
manifests and exercises every endpoint over HTTP.

## 6. Edge and portal integration

- `admin-edge`/`merchant-edge` Sandbox Live Mirror now resolves mirrored paths through the normal
  route tables (schemas/params/query validation, mappers, authorities) and forwards with an
  explicit `Plane::Sandbox`; raw `/internal/*` passthrough is gone. Studio control paths still map
  through the sandbox path helpers. Provider fields on gateway/route/credential/attempt/sandbox
  responses pass through the normal DTOs.
- `@pg/ui` owns `PgProviderBadge`, `PgProviderSummaryCard`, `PgExecutionPlaneBanner` and the
  provider-identity glossary; admin/merchant forms use legal class options, provider columns/
  filters/wizard selections and Arabic entries. Checkout loads `/runtime-config.js`, reads
  `executionPlane`/`provider`/`testMode`/`sandboxInspectorEnabled` from the pay summary, renders
  provider badges/test-mode notice and server-gates the Sandbox inspector (hidden for official
  providers or explicit denial).

## 7. Verification

Relevant tests: core seed/migration DB tests (`seed_base_db`, `migrate_pg`), `pg-flow-engine`
step tests, `pg-deploy-config` policy/validation tests, `pg-deploy-plan` plan/service-env/verify
tests, `pgctl` attestation and local-env tests, `tests/unit/provider-contracts.test.ts`,
`tests/unit/sandbox-provider-ui.test.ts`, `tests/unit/sandbox-provider-seed-wiring.test.ts`,
`tests/e2e/checkout/pay.spec.ts`, `core-rs` config attestation tests and the HTTP gateway-policy
test in `backend-rs/bins/core-rs/tests/shell.rs` (scratch PostgreSQL 18, schema 51), `fake-rails-rs`
manifest conformance tests, `admin-front` provider identity tests and
`packages/ui/test/provider-identity.test.tsx`. No live deploy, live Sandbox provider seeding or
workspace test run was performed for this documentation pass.

- 2026-12-17: provider classification/policy, Sandbox-only `seed sandbox-providers`, base seed
  without blueprints, mandatory Fake Rails/Sandbox deploy policy/planning, testing-server
  attestation, provider-aware flow/edges/UI and provider contract tooling.
- 2026-12-17 (follow-up): provider-contract HTTP conformance, config attestation and HTTP gateway
  policy negative tests, Sandbox seed wiring tests, checkout help drawer provider/test-mode copy,
  and Fake Rails portal live-backend smoke with shared `@pg/ui` `dc` fix.
- 2026-12-06: scoped Fake Rails recognition without a version host list (`allowed_hosts: None`).
- 2026-11-13/14: Sandbox plane/Fake Rails v2 accounts/clearing and Studio integration.
