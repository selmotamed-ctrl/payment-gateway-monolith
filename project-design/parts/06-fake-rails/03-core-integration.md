---
id: fake-rails.integration
title: Core Integration and Deployment
status: partial
confidence: high
last_verified: 2026-12-19
verified_against: round4-remediation-2026-12-19
code:
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/core-rs/src/seed/data/emulator/**
  - backend-rs/crates/pg-egress/src/**
  - backend-rs/crates/pg-flow-engine/src/**
  - backend-rs/crates/pg-flow-engine/src/policy.rs
  - backend-rs/crates/pg-guard/src/**
  - backend-rs/crates/pg-domain-flow/src/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/bins/core-rs/src/routes/checkout/**
  - backend-rs/bins/core-rs/src/routes/admin_gateways.rs
  - backend-rs/bins/core-rs/src/config.rs
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/bins/admin-edge/src/dispatch.rs
  - backend-rs/bins/merchant-edge/src/**
  - checkout-front/src/utils/sandboxCapability.ts
  - scripts/deploy-localhost.sh
  - scripts/codespaces-start.sh
  - scripts/codespaces-smoke.ts
design_sources:
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#2-deployment-engine-integration-production-guardrails
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#7-core-back-pre-seeded-fake-gateway-blueprints-seedfakerails-ts
tests:
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/bins/core-rs/tests/seed_base_db.rs
  - backend-rs/bins/core-rs/tests/seed_sandbox_providers_db.rs
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
  - backend-rs/bins/core-rs/tests/shell.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
  - backend-rs/bins/core-rs/src/config.rs
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
  - tests/e2e/checkout/pay.spec.ts
  - backend-rs/crates/pg-flow-engine/tests/**
  - backend-rs/crates/pg-guard/tests/resolver_parity.rs
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - docs/providers/**
  - scripts/codespaces-smoke.ts
gaps:
  - The Sandbox database stage in `pgctl up` and both local launchers run `seed sandbox-providers` (20 emulator families, Sandbox-only locked transaction, independent credentials issued via the Fake Rails control API and sealed in the Vault); `seed base` no longer seeds blueprints or provider credential sets. Deploy also provisions a dedicated Fake Rails PostgreSQL 18 database/role/store (`FAKE_RAILS_STORE=postgres` required in production) with provider auth/SSL config and runs strict verification of Live/Sandbox/Fake Rails `/ready`, control auth, DB plane flags and seed presence. Residual: a live multi-host/fresh deploy of this full stage is not recorded.
  - Official provider sandbox integrations and testing-server Live emulator integration are wired through policy/API/flow and deploy flags; config attestation (signed/tampered/missing/fingerprint/key-id/production refusal, rotation overlap) and HTTP gateway-policy tests pass, but live external certification against real official sandbox endpoints or an attested testing host is `BLOCKED_EXTERNAL`.
  - Provider contract runtime tables are generated from the 20 manifests into embedded Rust and conformance exercises every manifest endpoint over HTTP; provider docs include Arabic overview/getting-started/authentication/errors for all 20 (full manuals remain English), and optional XLSX statement parsing remains unavailable by decision.
  - The synthetic seeder remains co-located/test-server gated (`TESTING_SERVER`) and refuses production; its Fake Rails bulk sync speaks the plane header over HTTP and has no dedicated multi-host soak evidence.
  - `pgctl sandbox sync` is a semantic merge that excludes immutable `gateways` classification (returns a stable rejection code instead of a silent warning) and fails closed on invalid input; external database policy convergence runs `core-rs migrate plane-policy` through the owner connection and fails closed when that owner DSN is missing.
  - Statement channels exist and manifest statement generation/filtering works, but no automated scheduled `SETTLEMENT_FETCH` flow or server-side delivery into core reconciliation is recorded; reconciliation remains an uploaded statement.
  - Inbound async v2 is gated by the evaluated `async_inbound_v2` feature flag (the `x-pg-ack-mode: async` header cannot override a disabled flag); embedded widget loading policy/CSP is unchanged from the earlier port (loopback HTTP exempt in development).
---

# Core Integration and Deployment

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
  attempts, wire logs and routes via schema-51 triggers (schema 52 adds object-storage plane
  isolation, schema 53 adds crypto-profile tolerance; route inventory 672).
- The checkout/flow executor (`pg-flow-engine/src/policy.rs`) resolves every outbound step's
  destination through `pg_provider_policy::evaluate_outbound_target` using the attempt's pinned
  provider snapshot and execution plane; the old URL-substring/host heuristics and injected
  `x-pg-*` headers were removed and a missing/unknown attempt identity fails closed. In the
  Sandbox plane:
  - `EMULATED_FAKE_RAILS` integrations are pinned to scoped Fake Rails hosts
    (`ALLOW_FAKE_RAILS_HOSTS` ∩ `FAKE_RAILS_ALLOWED_HOSTS` ∩ gateway `allowed_hosts`) and receive
    the Fake Rails private-address/plain-HTTP relaxation in non-production testing setups;
  - `OFFICIAL_PROVIDER`/`SANDBOX` integrations use the normal HTTPS/public-address host allowlist
    and egress policy and are refused if they target Fake Rails (`PROVIDER_POLICY_VIOLATION`);
    they require `provider_environment=SANDBOX` on the Sandbox plane.
  - Official production providers cannot exist on the Sandbox plane (DB/API/flow policy).
- On the Live plane, `EMULATED_FAKE_RAILS` and `OFFICIAL_PROVIDER`/`SANDBOX` are accepted only
  with a verified non-production testing-server attestation bound to deployment
  name/environment/config fingerprint/key id/expiry (official sandbox additionally with
  `ALLOW_OFFICIAL_SANDBOX_ON_LIVE=true`); runtime health/auth rechecks expiry. The deployed Live
  core receives no Fake Rails flags/credentials/control URL or client certificate; emulated
  integration on an attested testing server uses the normal per-integration provider
  configuration and credentials.
- Inbound callbacks verify the channel's `execution_plane` against the core plane and `:env`
  segment (`INBOUND_PLANE_MISMATCH`), scope reference correlation to the channel
  gateway/version/route/provider snapshot, verify the attempt's pinned credential set belongs to
  the channel gateway/environment, and evaluate IPv4+IPv6 allowlists.
- Gateway response contracts: canonical manifest status mapping (e.g. Moamalat `ActionCode 09`
  is `VERIFYING`), unmatched 2xx on a `MOVES_MONEY` step becomes `UNKNOWN`, required
  output/path values that resolve to null are rejected, and refunds send the pinned amount,
  `adjustmentId` and state-derived idempotency key (`pg-guard` resolver parity tests pin
  visible-route policy). The admin AI importer (`pg-spec-importer`) requires explicit provider
  classification/plane filtering and maps policy failures to stable 400 envelopes; the offline
  simulator reports `INITIATE → AWAITING_CUSTOMER`.

## 3. Seeding and provisioning

- `core-rs seed base` no longer seeds production blueprints or provider credential sets
  (`blueprints: false` default); it seeds reference/template data only and is safe for both planes.
- `core-rs seed sandbox-providers` (historical alias `seed fake-rails`) checks
  `system_execution_plane.plane = 'SANDBOX'` and optional `SANDBOX_DB_NAME` database equality,
  then provisions **all 20 emulator provider families** from the generated emulator fixture
  catalogue (`seed/data/emulator/providers.json`: 20 families, 100 flows, 60 channels, 80 status
  rules per gateway (1,600 total), emulator RSA/mTLS fixtures) in one advisory-lock transaction:
  - creates/updates emulated gateway integrations (`EMULATED_FAKE_RAILS`/`EMULATOR`, provenance
    `EMULATOR_FIXTURE`), flows, routes and confirmation channels (`WEBHOOK` tokens);
  - rewrites emulated gateway base URLs to `${FAKE_RAILS_PUBLIC_BASE_URL}/rails/<gateway>` and
    unions allowed hosts (`FAKE_RAILS_ALLOWED_HOSTS`, loopback); widgets point at the browser-facing
    Fake Rails base;
  - reuses an unchanged fixture revision/hash without churn, preserves operator-edited rows and
    official integrations, and skips/reports collisions where an official provider owns the code;
  - issues independent provider credentials through the Fake Rails control API, verifies them
    against the credential-check contract, seals them in the Vault (`credential-set` key) and
    stores them as `VERIFIED` credential sets. No credential or config is derived from or rewritten
    by `FAKE_RAILS_SEEDER_TOKEN`.
  The command refuses a Live database and uses the seeder token read from the core process
  environment (not CLI flags).
- On a normal Live database, `seed base` seeds no provider rows; operators create official
  production integrations (and, on an attested testing server, emulated Live integrations through
  the normal admin integration flow) with their own base URLs, credentials and routes. On a
  Sandbox database, official sandbox integrations are configured the same normal way; they are
  never seeded from Live.
- **Deploy wiring:** the Sandbox database stage in `orchestrate.rs` runs
  `migrate deploy`, `seed base` and `seed sandbox-providers`; the Live bootstrap no longer seeds
  Fake Rails. Both launchers create/migrate the dedicated Fake Rails PostgreSQL database, export
  KMS/attestation/Fake Rails provider credentials and run the same Sandbox-only seed. A live
  multi-host fresh-deploy run of this stage remains unrecorded.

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
  owns the Ed25519 signing key and issues/delivers the attestation (with rotation-overlap public
  keys/key ids and config fingerprint) only on a non-production testing server, and converges
  DB plane flags (`system_execution_plane`) for managed databases through strict verification.
- planning always includes the Fake Rails service/vhost/control proxy and Sandbox core (including
  a dedicated Sandbox host without the `core` role); firewall/Nginx/PKI/storage plans include both
  core planes. `verify.rs` refuses a plan missing a mandatory service prefix; production mTLS
  verification refuses listener-only fallback. Strict verify checks Live/Sandbox/Fake Rails
  `/ready`, Fake Rails control auth, DB plane flags and seed presence.
- deploy validation rejects SQLite for Fake Rails in production and provisions a dedicated
  Fake Rails PostgreSQL 18 database/role/store/provider credentials/SSL; `service_env`/
  `commands_local` use one `core_provider_policy` renderer: Sandbox core gets Fake Rails
  flags/URLs/allowlists/seeder/control credentials (and remote internal-TLS client leaf when
  remote); Live core gets none. `pgctl sandbox sync` performs a semantic merge that excludes
  immutable `gateways` classification and returns a stable rejection code on invalid input.
- D-27 deploy wiring supplies distinct per-plane vault KEK keyrings (`OBJECT_STORAGE_LIVE_KEK_KEYRING`/
  `OBJECT_STORAGE_SANDBOX_KEK_KEYRING`, fail-closed in production), per-plane Live/Sandbox
  client certificate leaves (`object-storage-live-client`/`object-storage-sandbox-client` mapped
  one-to-one; operator/backup `object-storage-client` remains cross-plane privileged material),
  `OBJECT_STORAGE_PLANES`/`CLIENT_PLANES`, per-plane backup config, Sandbox Live introspection
  URL and a persistent per-deployment Fake Rails webhook RSA key (`FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY`
  delivered via `LoadCredential` as `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH`).

## 5. Provider contracts and documentation

`provider-contracts/<provider>/v1/manifest.json` documents 20 families; generated provider
manuals, OpenAPI 3.1 and AsyncAPI 3.0 live under `docs/providers/**` (see
`06-fake-rails/01-protocol-matrix.md`). `bun scripts/provider-contracts/build.ts --check` is the
drift gate (20 manifests, 321 generated files, including Arabic overview/getting-started/authentication/errors for every provider). `scripts/provider-contracts/runtime.ts` emits the
embedded Rust runtime contract tables (`contracts.rs`/`contracts_data.rs`) used by Fake Rails for
endpoint/alias resolution, auth profiles, validation/errors, canonical responses, transitions,
statements and webhook signing; `fake-rails-front` bundles the docs for the tester console.
`fake-rails-rs/tests/provider_conformance.rs` (12 pass) loads all 20 manifests and exercises every
endpoint over HTTP through `/providers/{provider}/v1/*`; `tests/postgres.rs` (13 pass) and
`tests/portal_postgres.rs` (1 pass) prove the dedicated PostgreSQL store and revocable portal sessions. Provider docs include Arabic overview/getting-started/authentication/errors for all 20 providers; endpoint/lifecycle/reconciliation manuals remain English. Optional XLSX statement parsing is unavailable (UI/API reject it), and external official-provider certification is `BLOCKED_EXTERNAL`.

## 6. Edge and portal integration

- `admin-edge`/`merchant-edge` Sandbox Live Mirror resolves mirrored paths through the normal
  route tables (schemas/params/query validation, mappers, authorities) and forwards with an
  explicit `Plane::Sandbox`; raw `/internal/*` passthrough is gone. Merchant mirror token
  creation, bulk users, attachments, POS and signed downloads use the normal guards; Studio
  control paths still map through the sandbox path helpers. `GET /internal/admin/provider-policy`
  is proxied for the read-only admin policy state; provider fields on
  gateway/route/credential/attempt/sandbox responses pass through the normal DTOs. The Sandbox
  session mirror resolves authoritative Live mTLS introspection/shared-Redis context and fails
  closed, copying status/role/authorities/MFA/maker-checker.
- `@pg/ui` owns `PgProviderBadge`, `PgProviderSummaryCard`, `PgExecutionPlaneBanner` and the
  provider-identity glossary; admin/merchant forms require explicit/immutable classification,
  use real credential verification and lossless per-plane saves, and Arabic entries. Checkout
  loads `/runtime-config.js`, reads `executionPlane`/`provider`/`testMode`/`sandboxInspectorEnabled`
  and per-rail provider fields from the pay summary, renders provider badges/test-mode notice and
  server-gates the Sandbox inspector (hidden for official providers or explicit denial).

## 7. Verification

Relevant tests: core seed/migration DB tests (`seed_base_db`, `seed_sandbox_providers_db` 20-family
idempotence/credential/rejection/operator preservation, `migrate_pg`), `core-rs` config
attestation tests (14) and HTTP gateway-policy test (`shell.rs`), checkout/service/inbound
correlation and credential/IP-binding tests, `pg-flow-engine` `egress_policy` (11),
`gateway_contract` (12) and step tests, `pg-guard::resolver_parity`, `core-rs`/`pg-workers`
`worker_remediation`, `pg-deploy-config` 121, `pg-deploy-plan` 289 + 3, `pg-provider-policy` 7,
`pgctl` 546 + 4, `fake-rails-rs` lib 168 / `tests/postgres.rs` 13 real-PG / `tests/portal_postgres.rs` 1 / `provider_conformance` 12 /
`http` 47, `tests/unit/provider-contracts.test.ts`, `tests/unit/sandbox-provider-ui.test.ts`,
`tests/unit/sandbox-provider-seed-wiring.test.ts`, `tests/unit/ci-content-playwright-gates.test.ts`,
`tests/e2e/checkout/pay.spec.ts`, `admin-front` provider identity tests and
`packages/ui/test/provider-identity.test.tsx`. Integrated audit-closure verification (2026-12-17):
workspace `cargo test` green on fresh PostgreSQL 18 schema 53 / 82 migrations + Redis,
fmt/clippy clean, migrate lint 82/0, routes 672, schema gates 544/0/0, golden manifest OK, UI audit
0 (467/302), root Vitest 62 files / 681 tests, mocked Playwright admin+merchant+checkout 176
passed / 11 live skips. No live multi-host deploy, live attested testing-server run or real
official-provider sandbox journey is recorded (`BLOCKED_EXTERNAL`).

- 2026-12-17: provider classification/policy, Sandbox-only `seed sandbox-providers`, base seed
  without blueprints, mandatory Fake Rails/Sandbox deploy policy/planning, testing-server
  attestation, provider-aware flow/edges/UI and provider contract tooling.
- 2026-12-17 (follow-up): provider-contract HTTP conformance, config attestation and HTTP gateway
  policy negative tests, Sandbox seed wiring tests, checkout help drawer provider/test-mode copy,
  and Fake Rails portal live-backend smoke with shared `@pg/ui` `dc` fix.
- 2026-12-18 (round-3 remediation): provider contracts/docs/runtime alignment (capabilities/lifecycle/hosted/testing/examples tables, partial reversal/dispute behavior, partial capture amount/OTP semantics, rotation `/control/credentials*`, mTLS pinned self-signed cert truth, dpay no-SDK truth, Arabic provider manuals); external PostgreSQL policy convergence via `core-rs migrate plane-policy`; runtime attestation recheck; schema 54 durable Sandbox refund operations; shared edge Redis limiters/cookie CSRF.
- 2026-12-17 (audit closure): 20-family Sandbox provider seed with independent control-API-issued
  Vault-sealed credentials and emulator fixture catalogue; Fake Rails PG store/verify/credential
  deploy wiring and launchers; `evaluate_outbound_target` flow policy (heuristics/header injection
  removed), fail-closed attempt identity, canonical status/required-output/refund contract fixes,
  inbound correlation/credential/IPv4-IPv6 binding, semantic `pgctl sandbox sync` excluding
  immutable gateways, strict verify; residual external certification `BLOCKED_EXTERNAL`, live
  multi-host fresh deploy unrecorded, optional XLSX parsing and deferred `payment.authorized`/
  `payment.captured` producers; sandbox clearing/refunds and per-plane vault cert/KEK isolation
  were closed in the final integration pass with schema 53/82 migrations.
- 2026-12-06: scoped Fake Rails recognition without a version host list (`allowed_hosts: None`).
- 2026-11-13/14: Sandbox plane/Fake Rails v2 accounts/clearing and Studio integration.

- 2026-12-19 (round-4 follow-up): Sandbox provider seeding merges manifest profile `secretEncoding`/`outputEncoding` and signature metadata into stored fixture auth (`gateway_auth.refresh_config_json`) so HEX/encoded credentials such as Moamalat request signing verify end-to-end; `core-rs` installs the rustls ring crypto provider at process start and adds `MTLS_CA_CERT_PATH` to emulator trust roots (fixing Sandbox core startup and HTTPS egress to the Fake Rails TLS vhost), and Fake Rails Nginx serves `/providers/` over the internal PKI leaf.
- 2026-12-19 (round-4 remediation): Nginx forwards `$ssl_client_escaped_cert` to Fake Rails and strips spoofed certificate headers; service env enables `FAKE_RAILS_TRUST_PROXY_CLIENT_CERT` only for deployed trusted proxies; provider webhook egress resolves and pins public addresses; core recovery/chargeback outbox integration emits `payment.reversed` and maps chargeback transitions without a spurious merchant refund.
