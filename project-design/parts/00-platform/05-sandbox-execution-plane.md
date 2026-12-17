---
id: platform.sandbox
title: Parallel Sandbox Execution Plane
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/db/migrations/20261217090000_provider_identity_and_plane_policy
  - backend-rs/bins/core-rs/src/state.rs
  - backend-rs/bins/core-rs/src/config.rs
  - backend-rs/bins/core-rs/src/security/plane_fence.rs
  - backend-rs/bins/core-rs/src/auth.rs
  - backend-rs/bins/core-rs/src/auth/sandbox_mirror.rs
  - backend-rs/bins/core-rs/src/routes/sandbox.rs
  - backend-rs/bins/core-rs/src/routes/sandbox/**
  - backend-rs/bins/core-rs/src/routes/checkout/**
  - backend-rs/bins/core-rs/src/routes/merchant/**
  - backend-rs/bins/core-rs/src/routes/admin_gateways/**
  - backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs
  - backend-rs/bins/core-rs/src/seed/base.rs
  - backend-rs/bins/core-rs/src/seed/blueprints.rs
  - backend-rs/bins/core-rs/src/seed/fake_rails.rs
  - backend-rs/crates/pg-flow-engine/src/step.rs
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - packages/ui/src/data/PgProviderIdentity.tsx
  - packages/ui/src/lib/providerIdentity.ts
  - admin-front/src/utils/providerIdentity.ts
  - admin-front/src/state/sandbox/index.ts
  - merchant-front/src/state/sandbox/index.ts
  - merchant-front/src/api/sandbox.ts
  - merchant-front/src/pages/sandbox/**
  - admin-front/src/pages/sandbox/**
  - checkout-front/src/utils/sandboxCapability.ts
  - checkout-front/src/features/sandbox/SandboxCheckoutInspector.tsx
design_sources:
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/13-sandbox/parallel_sandbox_and_fake_rails_emulation_engine_plan.md
  - design/14-rust-port/06_features_and_dynamic_configuration.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/auth/sandbox_mirror.rs
  - backend-rs/bins/core-rs/src/security/plane_fence.rs
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
  - backend-rs/bins/core-rs/tests/seed_base_db.rs
  - backend-rs/bins/core-rs/tests/evolution_e2e.rs
  - backend-rs/bins/core-rs/tests/shell.rs
  - backend-rs/bins/core-rs/src/config.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/e2e/checkout/pay.spec.ts
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/admin-edge/src/http_tests.rs
  - backend-rs/bins/checkout-edge/tests/sandbox_checkout_forward.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - packages/ui/test/provider-identity.test.tsx
  - tests/unit/sandbox-provider-ui.test.ts
gaps:
  - Fake Rails runtime still runs its embedded SQLite store; `FAKE_RAILS_STORE=postgres` is validated and a PostgreSQL schema artefact exists under `backend-rs/bins/fake-rails-rs/migrations/postgres/`, but the embedded build refuses `postgres` at startup (`FAKE_RAILS_STORE_UNAVAILABLE`). Production multi-instance PostgreSQL persistence is not implemented.
  - Fake Rails mutable state is plane-namespaced by `execution_plane` columns in one SQLite file, not a separate store per plane; a deployment still shares one emulator process/database between Live (testing-server only) and Sandbox.
  - The object vault is still shared between planes with separate `storage_objects` control-plane tables and a disabled orphan sweep; separate Sandbox KEK/prefix isolation and a dedicated backup/reset policy are not implemented.
  - Sandbox DB and Fake Rails SQLite are not logical backup targets; a physical cluster backup still includes the shared cluster's Sandbox database (it must not be restored into Live).
  - Deploy orchestration now runs `seed sandbox-providers` against the Sandbox database in the Sandbox migrate/base stage (and both local launchers create/migrate/seed the Sandbox plane); `tests/unit/sandbox-provider-seed-wiring.test.ts` pins this and the absence of the retired Live `seed fake-rails` path; a live fresh-deploy run of the new stage is still unrecorded.
  - A mirrored Sandbox user is not re-checked against the Live user row; a Live suspension reaches it through the session revocation flag and token expiry. The mirror now fails closed on MFA when the token lacks the MFA claim and preserves the existing maker flag.
  - A live two-database deployment has been recorded on a single host; multi-host Sandbox/Fake Rails deployment, official-provider sandbox E2E and a live attested testing-server run remain unrecorded. `backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs` now exercises every endpoint of all 20 provider manifests against the HTTP runtime through `/providers/{provider}/v1/*` and verifies descriptor/alias resolution. `core-rs` config tests cover signed/tampered/missing attestations and an HTTP test (`tests/shell.rs`) verifies Live gateway-create/patch policy refusals.
  - Guide, Academy, Companion, merchant guide and UAT Studio content have been updated for provider identity, mandatory Fake Rails/Sandbox, testing-server attestation and the two Sandbox provider sources; the checkout help drawer now renders provider identity and the localized test-mode notice (EN/AR) with Playwright coverage.
  - The Fake Rails tester portal (`fake-rails-front`) has been rebuilt with provider docs, credentials/personas, accounts/clearing, scenarios, webhooks, statements, diagnostics, help and EN/AR/theme controls; it has 11 unit tests, mocked-API Playwright specs (`exhaustive-fake-rails-portal.spec.ts` plus the login-geometry surface spec) and a local live-backend browser smoke (login, dashboard 20 providers, providers/detail docs, accounts, transactions, diagnostics 8/8, scenarios, statements, webhooks, help; no page errors after replacing the stale local `dc` copy with the shared `@pg/ui` factory), but no automated live-stack portal journey is recorded yet.
---

# Parallel Sandbox Execution Plane

## 1. Purpose and scope

The Sandbox is a mandatory, physically separate execution plane in every deployment environment, including production. It must not be confused with a **provider source** or a **provider environment**:

| Concept | Values | Owner |
| :--- | :--- | :--- |
| **Deployment environment** | `development`, `test`, `staging`, `production` (plus explicit non-production `testing_server`) | `pg-deploy-config` |
| **PG execution plane** | `LIVE` (`payment_gateway_prod`) or `SANDBOX` (`payment_gateway_sandbox`) | `system_execution_plane`, process `EXECUTION_PLANE` |
| **Provider source** | `EMULATED_FAKE_RAILS` or `OFFICIAL_PROVIDER` | `gateways.provider_source` |
| **Provider environment** | `EMULATOR`, `SANDBOX`, `PRODUCTION` | `gateways.provider_environment` |
| **Testing-server designation** | `deployment.testing_server` + signed Ed25519 attestation (non-production only) | `pg-deploy-config` / `pgctl` / core boot |

A single pure crate, `backend-rs/crates/pg-provider-policy`, is the authority for the legal
`(source, environment)` pairs, the deployment × plane policy matrix, outbound destination
classes and the signed testing-server attestation. Deploy validation, core boot/API checks, the
flow executor, inbound channel resolution and tests evaluate the same table.

This part owns the plane model, the fence and migrations, the Sandbox control API, edge routing,
the Sandbox Studio UI and the provider-identity presentation used across portals. Fake Rails
protocol/credentials/chaos behaviour remains in `parts/06-fake-rails/**`; deployment topology and
credential rendering remain in `parts/07-deploy/**`.

## 2. Policy matrix (authoritative)

| Deployment | Plane | `EMULATED_FAKE_RAILS`/`EMULATOR` | `OFFICIAL_PROVIDER`/`SANDBOX` | `OFFICIAL_PROVIDER`/`PRODUCTION` |
| :--- | :--- | :--- | :--- | :--- |
| Production (never a testing server) | Live | Forbidden | Forbidden | Allowed |
| Production | Sandbox | Allowed | Allowed | Forbidden |
| Non-production, non-testing | Live | Forbidden | Forbidden | Allowed |
| Non-production, non-testing | Sandbox | Allowed | Allowed | Forbidden |
| Attested testing server (non-production only) | Live | Allowed (normal integration path) | Allowed only with `ALLOW_OFFICIAL_SANDBOX_ON_LIVE=true` | Allowed |
| Attested testing server | Sandbox | Allowed | Allowed | Forbidden |

Any testing-server designation (`TESTING_SERVER=true` or legacy `IS_TEST_SERVER`) in a production
deployment is refused with `TESTING_SERVER_PRODUCTION_FORBIDDEN` before any attestation key is
generated or signed. `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` is refused in production and without an
attested testing server (`PROVIDER_POLICY_VIOLATION`). `EMULATED_FAKE_RAILS` always pairs with
`EMULATOR`; `OFFICIAL_PROVIDER` pairs with `SANDBOX` or `PRODUCTION`.

## 3. Schema and enforcement (schema 51)

Migration `20261217090000_provider_identity_and_plane_policy` (schema 51; 80 migrations,
158 models, 133 enums) adds:

- `system_execution_plane.allow_official_sandbox_on_live` alongside `plane` and `allow_fake_rails`.
- `gateways`: `provider_family`, `provider_source "ProviderSource"`, `provider_environment "ProviderEnvironment"`, `provenance`, `contract_version`, `contract_hash`, `gateways_provider_pair_check`, indexes on provider classification.
- `confirmation_channels.execution_plane "GatewayEnvironmentType"` (inherited/validated to the database plane).
- Provider classification snapshots: `payment_attempts.provider_source/provider_environment`, `gateway_wire_logs.provider_source/provider_environment`, `rail_routes.provider_source/provider_environment`.
- Triggers:
  - `enforce_provider_identity_gateways()` validates the legal pair, rejects classification mutation, and enforces the plane matrix against `system_execution_plane` (`PROVIDER_POLICY_VIOLATION`).
  - `enforce_provider_child_policy()` forces `gateway_environments.env`, `gateway_auth.env` and `credential_sets.env` to equal the database plane, forces confirmation channels to the plane, and copies/validates route classification from the gateway.
  - `populate_attempt_provider_identity()` snapshots the integration classification onto `payment_attempts` at insert and refuses later snapshot changes; `populate_wire_log_provider_identity()` fills wire-log classification.
  - `guard_system_execution_plane()` restricts INSERT/UPDATE/DELETE to the table owner; runtime roles (`pgw_app`, `pgw_app_login`, `pgw_worker_login`, `pgw_worker_rt`, `pgw_core_rt`, `pgw_merchant_rt`, `pgw_sandbox`, `pgw_sandbox_session`, `pgw_audit_user`, `pgw_logs_user`) receive SELECT only. The old `app.plane_fence_strict` session-GUC escape is removed; the env fence is unconditional.
- The migration backfills existing rows from the URL heuristics/plane, deletes non-plane gateway env/auth/credential rows, and fails with `PROVIDER_POLICY_VIOLATION` on a Live database containing legacy Fake Rails gateways without testing-server flags. Fresh provisioning/reseed (`pgctl up --fresh --force-fresh`) is the supported path for legacy development databases.

`core-rs` runs `security::plane_fence::assert_boot_fence_with_context` before listeners or workers in
every posture (`state.rs`): it verifies `system_execution_plane.plane` equals `EXECUTION_PLANE`,
verifies the stored `allow_fake_rails`/`allow_official_sandbox_on_live` flags against the policy
context (a valid non-production `TESTING_SERVER_ATTESTATION` verified against
`TESTING_SERVER_ATTESTATION_PUBKEY`), and verifies every stored gateway classification is allowed.
The same check runs for configured read replicas. The old mTLS-only postures and the
`PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE` escape hatch are gone.

## 4. Testing-server attestation and provider policy in core

- `CoreConfig` reads `DEPLOYMENT_ENV`/`DEPLOYMENT_ENVIRONMENT`/`ENVIRONMENT`, `DEPLOYMENT_NAME`, `TESTING_SERVER`, `TESTING_SERVER_ATTESTATION`, `TESTING_SERVER_ATTESTATION_PUBKEY` and `ALLOW_OFFICIAL_SANDBOX_ON_LIVE`/`PROVIDER_ALLOW_OFFICIAL_SANDBOX_ON_LIVE`. Production + `TESTING_SERVER` is a config error; a testing server without a valid signed attestation is refused at boot; `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` requires an attested non-production context.
- `pgctl` owns the control-host Ed25519 key (`testing-server-attestation.key`, 0600 under state; mirrored in the secret store), issues a signed attestation bound to deployment name/environment/config fingerprint/expiry (90-day default, reissued each deploy) and delivers token + public key to core via systemd `LoadCredential` (`TESTING_SERVER_ATTESTATION`, `TESTING_SERVER_ATTESTATION_PUBKEY`) or the local launcher environment. The key file is included in the control-host state backup bundle. Production validation refuses before key generation (`pgctl/src/attestation.rs`).
- Gateway create/update validates the requested classification with `pg_provider_policy::validate_provider_classification` (`400 PROVIDER_POLICY_VIOLATION`) before insert; the DB trigger is defense in depth. Gateway list/detail and credential list/detail expose `providerFamily`, `providerSource`, `providerEnvironment`, `provenance`, `contractVersion`, `contractHash` and accept provider filters. Attempts and route health expose route/attempt snapshots and filters; routes/credentials expose classification. `PUT` environment/auth and credential creation reject a plane mismatch (`PROVIDER_ENVIRONMENT_MISMATCH`, `CREDENTIAL_ENV_MISMATCH`).
- The flow executor (`pg-flow-engine/src/step.rs`) receives the attempt's provider snapshot. On the Sandbox plane an `OFFICIAL_PROVIDER`/`SANDBOX` integration uses the normal HTTPS/host allowlist and egress policy (never the Fake Rails relaxation) and is rejected if it targets Fake Rails; an `EMULATED_FAKE_RAILS` (or legacy unclassified) integration remains pinned to scoped Fake Rails hosts (`SANDBOX_TARGET_NOT_FAKE_RAILS`). An official sandbox integration on any plane cannot target Fake Rails (`PROVIDER_POLICY_VIOLATION`); an official integration requires the `SANDBOX` provider environment on Sandbox (`PROVIDER_ENVIRONMENT_MISMATCH`). Unknown sources are refused (`PROVIDER_SOURCE_FORBIDDEN`).
- Inbound callbacks verify `confirmation_channels.execution_plane` equals both the core plane and the `:env` segment (`409/403 INBOUND_PLANE_MISMATCH`) in addition to the existing environment and channel checks.
- Checkout pay summary includes explicit `executionPlane`, `provider` (`providerSource`/`providerEnvironment` from the selected route, or null), `testMode` and `sandboxInspectorEnabled`; visible rails include `providerSource`/`providerEnvironment`.

## 5. Seeds and provisioning

- `core-rs seed base` no longer seeds production blueprints (`SeedOptions::blueprints` defaults `false`). It seeds platform reference data only and is safe on both planes.
- `core-rs seed sandbox-providers` (historical alias `seed fake-rails`) refuses unless `system_execution_plane.plane = 'SANDBOX'` and (when `SANDBOX_DB_NAME` is set) the database name matches. It seeds blueprints with Sandbox classification (`EMULATED_FAKE_RAILS`/`EMULATOR`, provenance `EMULATOR_FIXTURE`) and then points only `EMULATED_FAKE_RAILS` gateways at Fake Rails (base URLs, widgets, webhook channels, demo credential manifest). `seed_blueprints` seeds only the current plane's environment/auth/credential rows; gateways and routes carry the plane's default classification (`EMULATED_FAKE_RAILS`/`EMULATOR` on Sandbox, `OFFICIAL_PROVIDER`/`PRODUCTION` on Live).
- Official provider sandbox and official production integrations are configured through the normal admin wizard/API (and AI importer where present), never by the emulator seed. On an attested testing server, emulated Live integration uses the normal admin configuration path against Fake Rails; there is no special blueprint copy.
- `provider-contracts/<provider>/v1/manifest.json` documents all 20 emulator families; generated provider docs are under `docs/providers/**` via `bun scripts/provider-contracts/build.ts` (`--check` gate). The Fake Rails runtime mounts `/providers/{provider}/v1/*` aliases, canonical manifest endpoint aliases, generic `/credential/check`/`/pre-initiate`/`/reversal[/:ref]` operations and descriptor-derived `/control/providers` OpenAPI/AsyncAPI/docs endpoints; `fake-rails-front` bundles the generated docs. `fake-rails-rs/tests/provider_conformance.rs` loads all 20 manifests and executes every endpoint through `/providers/{provider}/v1/*` plus descriptor/alias probes; runtime route tables/validators remain hand-maintained (not generated from manifests) and per-provider currency/amount-scale enforcement is incomplete (see gaps).

## 6. Sandbox control API and edges

`/internal/sandbox` is mounted on the Sandbox core only (67 routes: 37 GET + 30 writes), accepts
`merchant-back` or `admin-back` mTLS identities and applies the existing authority/control checks.

| Family | Behaviour |
| :--- | :--- |
| Merchant overview/wallet/payment (19 routes) | Creates the merchant sandbox envelope on first use; wallet top-up/credit/debit/set-exact posts a balanced `ADJUSTMENT`; payment detail, sandbox refund, dispute simulation/resolution; seeded history; merchant reset that deletes only that merchant's sandbox state while keeping the append-only journal. |
| Staff overview/merchants/audits (6 routes) | Sandbox overview, merchant portfolio/detail, scoped/global reset, sync audit history. |
| Fake Rails accounts/clearing (12 routes) | Merchant-scoped test accounts, shared presets cloned into merchant-owned copies, clearing pools/statement/settle, staff control center (chaos scenarios, transactions, webhook replay/fire, tester statements). A merchant-scoped `GET /internal/sandbox/merchant/fake-rails/accounts/summary` endpoint returns the server-side aggregate used by the merchant accounts page instead of walking 200-row pages in the browser. |
| Studio resources | `wallets`, `applications`, `links`, `payments`, `tokens` use the normal merchant router against the Sandbox database. Studio calls carry provider classification where returned by the shared DTOs. |

On the Sandbox plane a Live-minted session is mirrored into the sandbox database on first use
(`core-rs/src/auth/sandbox_mirror.rs`, port of `ensureSandboxMirrorUser`). It runs only on the
Sandbox core after signature/audience/expiry/revocation checks:

- **First use:** creates the user row from signed claims (`sandbox+<id>@sandbox.local`, `ACTIVE`, `is_maker = true`, `is_checker` for `SECURITY_ADMIN`/`FINANCE`/`MLRO`/`COMPLIANCE`, `mfa_required = !claims.mfa`); a merchant session also gets an `ACTIVE`/`VERIFIED` `SANDBOX` merchant envelope. Inserts use `ON CONFLICT DO NOTHING`.
- **Refresh:** only from a token issued after the row's `updated_at`, only while `ACTIVE`, and only when role, merchant, authorities, app scopes or the MFA requirement differ. A stale token cannot downgrade a newer mirror; a locally suspended mirror stays suspended. `is_maker` is not overwritten by refresh.
- **Not mirrored:** unknown roles, malformed ids or empty authorities.

Edges:

- **`merchant-edge`:** `/api/v1/merchant/sandbox/*` targets the Sandbox pool only. Control calls map to `/internal/sandbox/merchant|admin/*`; resource lists map to `/internal/merchant/*` on the Sandbox core. `/mirror/*` requests are now resolved through the normal merchant route table (`match_route`, schemas, params/query validation, mappers, authorities) and delivered with an explicit `Plane::Sandbox` (`forward::deliver_on_plane`); there is no raw `/internal/merchant/*` passthrough. External tokens accept `pg_live_*` and `pg_test_*` and select the pool from the prefix.
- **`admin-edge`:** `/api/v1/admin/sandbox/*` targets the Sandbox pool only. `/mirror/*` resolves through the normal admin route table and forwards with `Plane::Sandbox` (`sandbox_mirror_forward`); the reconciliation `summary[/export]` alias maps to the core's routes. The old raw-body mirror passthrough is removed. The legacy `sandbox::target_path` mapping remains for Studio control calls.
- **`checkout-edge`:** `sbx_*` links and `SANDBOX` inbound environments target the Sandbox core; `pl_*`/LIVE target Live. Inspector routes refuse a non-`sbx_` key or an official provider that has no emulator tools.
- **Portal 401 handling:** admin/merchant interceptors verify a Sandbox-plane 401 against Live `auth/me` before signing out; one shared check for concurrent failures.

## 7. Provider identity presentation

`@pg/ui` now owns the shared provider-identity primitives: `PgProviderBadge`, `PgProviderSummaryCard`
and `PgExecutionPlaneBanner`, plus `packages/ui/src/lib/providerIdentity.ts` (normalisation, EN/AR glossary,
`providerClassOptions`, badge tones, display names). Nothing infers source/environment from a name, URL
or legacy env; unknown values render explicitly unclassified. `admin-front` adds provider columns and
filters to gateways, routes, credential sets and attempts; the gateway create form/wizard selects a
legal provider class for the current plane and edits per-environment wizard auth/credentials (with a
required owning merchant for merchant-owned credential sets), validation messages, and provider summary
cards/badges with EN/AR catalogue entries. The admin Sandbox shell aliases and menus mirror Live routes
(`SandboxMirror*`) through shared navigation entries.

`merchant-front` shows provider badges on sandbox explore/resources, adds provider source/environment
filters to the Studio, displays both emulated and official-sandbox provider inventory on the overview,
uses the server-side accounts summary, and carries the new EN/AR strings. `checkout-front` loads
`/runtime-config.js`, renders a provider badge and test-mode notice from server fields, and renders
`SandboxCheckoutInspector` only when the server capability grants it (`sandboxInspectorEnabled` or an
enabled inspector payload) and the provider is not official; explicit server denials hide it even on
`sbx_` links. The checkout help drawer also shows the provider badge and localized test-mode notice
(same summary fields; EN/AR copy), covered by `tests/e2e/checkout/pay.spec.ts`. The Fake Rails tester
portal (`fake-rails-front`) has also been rebuilt on `@pg/ui` with provider docs,
credentials/personas, accounts/clearing, scenarios, webhooks, statements, diagnostics, help/glossary,
hosted pages and EN/AR/theme controls; it has 11 unit tests, mocked-API Playwright specs
(`tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts` plus the login-geometry surface spec)
and a local live-backend browser smoke (loopback `fake-rails-rs` + built portal) that also caught and
fixed the stale local `dc` copy (now re-exporting `@pg/ui`, guarded by
`tests/unit/sandbox-provider-ui.test.ts`), but no automated live-stack portal journey yet.

## 8. Deploy integration (as implemented)

The deploy core/planner now treats Fake Rails and the Sandbox plane as mandatory and validates
provider policy:

- `pg-deploy-config` rejects `SANDBOX_ENABLED=false` (`SANDBOX_MANDATORY`) and `FAKE_RAILS_ENABLED=false` (`FAKE_RAILS_MANDATORY`), accepts production Fake Rails with hardening instead of `allow_in_production` (deprecated/ignored with warning `FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED`), and validates production Fake Rails HTTPS `public_base_url`, TLS (`FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION`), narrow allowlist CIDRs (`FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION`), explicit secrets (`FAKE_RAILS_SECRET_REQUIRED`), and weak/placeholder secret values (`FAKE_RAILS_WEAK_SECRET` at config/secret validation). Non-production `.env` compilation auto-generates missing Fake Rails admin/JWT/seeder/control secrets; production does not.
- `testing_server`/`allow_official_sandbox_on_live` are typed deployment fields with `.env` import, legacy `IS_TEST_SERVER` alias (non-production only, warning `DEPRECATED_IS_TEST_SERVER`), and production refusal (`TESTING_SERVER_PRODUCTION_FORBIDDEN`). `pgctl` resolves the attestation signing key and signs/delivers the attestation.
- The shared `core_provider_policy` renders core environments: the Sandbox core receives Fake Rails flags/URLs/allowlists/seeder/control credentials (and remote internal-TLS client credentials when Fake Rails is on another host); the Live core receives none of those and only receives the testing-server flag/attestation when a non-production testing server. `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` is always false while the vault is shared.
- `plan()` plans Fake Rails before core services and always plans `pg-core-sandbox` (a `sandbox.host` may be a dedicated host without the `core` role); `core_plane_hosts()` includes that host for firewall, Nginx `/control` allowlist, PKI SANs and dependency resolution. Fake Rails replicas are resolved by `pg-fake-rails-back*` prefix. The Nginx planner always renders the Fake Rails vhost and internal-TLS `/control/` proxy when remote cores exist; the firewall emits the tester-portal rule from configured Fake Rails CIDRs (never silently the deployment LAN allowlist) and `/control` only from remote core-plane hosts. `verify.rs` exposes `MANDATORY_SERVICE_PREFIXES` (`pg-core-back`, `pg-core-sandbox`, `pg-fake-rails-back`) and `pgctl verify` refuses an incomplete plan (`MANDATORY_SERVICE_MISSING`); production mTLS verification refuses the listener-only fallback.
- `pgctl up` now runs `seed sandbox-providers` against the Sandbox database as part of the Sandbox migrate/base stage; the local launchers do the same. `tests/unit/sandbox-provider-seed-wiring.test.ts` pins the Sandbox-only `seed sandbox-providers` wiring (and absence of the retired Live `seed fake-rails` path) in `orchestrate.rs` and both launchers. A live fresh-deploy run of that stage has not yet been recorded.

## 9. Residual gaps and limitations

See the frontmatter. In summary, the provider-identity schema/policy/API/edge/UI layers and
deploy policy/planning are implemented; the following are not complete and must not be described
as done:

1. Fake Rails PostgreSQL persistence is not implemented (config/schema artifact only; runtime refuses `postgres`). One plane-namespaced SQLite store is still used.
2. Deploy and launcher seeding of emulated Sandbox providers is wired to `seed sandbox-providers` on the Sandbox database and covered by `tests/unit/sandbox-provider-seed-wiring.test.ts`; a live fresh-deploy run is still required.
3. Separate object-vault key/namespace per plane, a dedicated backup/reset policy for Sandbox and Fake Rails, and a verified rebuild drill are not implemented.
4. Fake Rails runtime is not yet generated from `provider-contracts` manifests (its route table is hand-maintained), though it mounts `/providers/{provider}/v1/*` aliases, canonical endpoint aliases, generic operations and descriptor-derived `/control/providers` docs, and `tests/provider_conformance.rs` now executes every manifest endpoint for all 20 providers over HTTP and checks descriptor/alias resolution. Per-provider validators/currency/amount-scale enforcement and full happy-path business outcomes remain incomplete.
5. Official provider sandbox execution is wired through the flow step executor and route creation policy but has no recorded live end-to-end run; config-level attestation verification (signed/tampered/missing/production refusal) and HTTP gateway-policy negative tests (`tests/shell.rs`) cover the refusal matrix without a live deploy.
6. Multi-host Sandbox/Fake Rails deployment verification, official sandbox E2E, attested testing-server live run and Fake Rails multi-instance soak are not recorded.
7. The checkout help drawer now renders provider identity and test-mode copy (EN/AR) with Playwright coverage; the rebuilt Fake Rails portal has 11 unit tests, mocked-API Playwright specs and a local live-backend browser smoke but no automated live-stack portal journey yet; Fake Rails PostgreSQL persistence and per-plane vault/backup isolation remain open.

## 10. Verification and change history

Documentation/state observed in the working tree on 2026-12-17; no live stack or full workspace
test suite was executed for this documentation pass. The relevant tests are the crate's own
exhaustive policy tests (`pg-provider-policy`), `core-rs` config/plane-fence/sandbox-mirror tests,
`core-rs` migration/seed DB tests, deploy config policy/validate/plan tests, `pgctl` attestation
and provider-policy tests, `packages/ui/test/provider-identity.test.tsx`,
`tests/unit/sandbox-provider-ui.test.ts`, and `admin-front/src/pages/__tests__/providerIdentity.test.ts`.

- 2026-12-17: provider identity and plane policy redesign (schema 51): explicit provider source/environment, immutable classification, owner-maintained plane metadata, unconditional fences, testing-server attestation, Sandbox-provider seeding split, provider-aware flow/API/edge/UI and mandatory deploy planning/policy.
- 2026-12-17 (follow-up): all-20-manifest Fake Rails HTTP conformance and canonical aliases/generic operations; config attestation and HTTP gateway-policy negative tests; Sandbox seed wiring tests; checkout help drawer provider/test-mode copy with Playwright; Fake Rails portal live-backend smoke and shared `@pg/ui` `dc` fix.
- 2026-11-16/23 & 2026-12-03: earlier Sandbox plane, Studio, mirror, checklists and MFA-preserving mirror.
- 2026-11-13: v38 parallel plane, fence, sandbox control API and edge routing.
