---
id: fake-rails.integration
title: Core Integration and Deployment
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/crates/pg-egress/src/**
  - backend-rs/crates/pg-flow-engine/src/**
  - backend-rs/crates/pg-domain-flow/src/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/bins/core-rs/src/routes/checkout/**
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/bins/admin-edge/src/dispatch.rs
  - backend-rs/bins/merchant-edge/src/**
  - checkout-front/src/utils/sandboxCapability.ts
  - scripts/deploy-localhost.sh
  - scripts/codespaces-smoke.ts
design_sources:
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#2-deployment-engine-integration-production-guardrails
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#7-core-back-pre-seeded-fake-gateway-blueprints-seedfakerails-ts
tests:
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/bins/core-rs/tests/seed_base_db.rs
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
  - backend-rs/bins/core-rs/tests/shell.rs
  - backend-rs/bins/core-rs/src/config.rs
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/e2e/checkout/pay.spec.ts
  - backend-rs/crates/pg-flow-engine/tests/**
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - backend-rs/bins/pgctl/src/attestation.rs
  - docs/providers/**
  - scripts/codespaces-smoke.ts
gaps:
  - Fresh deploys provision emulated Sandbox providers through `seed sandbox-providers` in the Sandbox database stage of `pgctl up`; both local launchers do the same; `tests/unit/sandbox-provider-seed-wiring.test.ts` pins the Sandbox-only seed and the absence of the retired Live `seed fake-rails` path. A live fresh-deploy run of that stage is not yet recorded.
  - Only 13 of the 20 emulator families have production blueprint gateways; a Sandbox seed provisions those blueprints via `seed_blueprints` and points emulated rows at Fake Rails; the remaining families exist as manifests/runtime descriptors/legacy routes but are not all provisioned into the core gateway catalog by the blueprint seed.
  - Provider-contract manifests are not consumed by the Fake Rails runtime or the core seed; generated emulator fixtures are not generated from manifests. The runtime exposes `/providers/{provider}/v1/*` aliases and descriptor-derived `/control/providers` doc endpoints, and `fake-rails-front` serves the generated `docs/providers` manuals.
  - The deprecated `seed fake-rails` alias is a compatibility name; docs/examples must use `seed sandbox-providers`.
  - Official provider sandbox integrations and testing-server Live emulator integration are wired through policy/API/flow; config-level attestation verification (signed/tampered/missing/production refusal, `ALLOW_OFFICIAL_SANDBOX_ON_LIVE`) and an HTTP gateway policy test (`tests/shell.rs`: forbidden emulated/official-sandbox/illegal-pair create and classification-mutation PATCH return `PROVIDER_POLICY_VIOLATION`, Live default is official-production) pass, but no live end-to-end test is recorded.
  - The synthetic seeder remains co-located/test-server gated (`TESTING_SERVER`) and refuses production; its Fake Rails bulk sync speaks the plane header to the emulator.
  - Statement channels exist but no seeded flow performs `SETTLEMENT_FETCH` against the Fake Rails statement route; reconciliation remains an uploaded file.
  - Embedded widget loading policy/CSP is unchanged from the earlier port; only loopback HTTP is allowed by the renderer policy in development.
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
