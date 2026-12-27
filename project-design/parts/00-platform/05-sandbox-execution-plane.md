---
id: platform.sandbox
title: Parallel Sandbox Execution Plane
status: implemented
confidence: high
last_verified: 2026-12-27
verified_against: sandbox-merchant-search-and-name-2026-12-27
code:
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/db/migrations/20261217090000_provider_identity_and_plane_policy
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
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
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/core-rs/src/seed/data/emulator/**
  - backend-rs/bins/core-rs/src/seed/blueprints.rs
  - backend-rs/bins/core-rs/src/seed/fake_rails.rs
  - backend-rs/crates/pg-flow-engine/src/step.rs
  - backend-rs/crates/pg-flow-engine/src/policy.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/object-storage-daemon-rs/src/main.rs
  - backend-rs/bins/backup-daemon-rs/src/object_storage.rs
  - backend-rs/crates/pg-domain-auth/src/session_v2.rs
  - backend-rs/crates/pg-redis/src/auth_state.rs
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - backend-rs/bins/fake-rails-rs/src/sql_compat.rs
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/pgctl/src/sandbox_sync.rs
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - backend-rs/crates/pg-deploy-plan/src/verify.rs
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
  - design/13-sandbox/testing_live_emulator_and_synthetic_seed_plan.md
  - design/13-sandbox/parallel_sandbox_and_fake_rails_emulation_engine_plan.md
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
  - backend-rs/bins/pgctl/src/sandbox_sync.rs
  - backend-rs/bins/object-storage-daemon-rs/src/main.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/core-rs/tests/seed_sandbox_providers_db.rs
  - backend-rs/bins/core-rs/src/synthetic_seed/db_tests.rs
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - backend-rs/bins/backup-daemon-rs/tests/object_storage_manifest_test.rs
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - packages/ui/test/provider-identity.test.tsx
  - tests/unit/sandbox-provider-ui.test.ts
gaps:
  - Official-provider sandbox execution (emulated or official) and attested testing-server Live emulator E2E are implemented through policy/API/flow and config/HTTP policy tests, but live external certification requires real official sandbox credentials/endpoints and an authorized testing host: BLOCKED_EXTERNAL. A local single-host attested testing-server update deploy with 20 Live emulated providers and 3.5-year COMPACT synthetic history is recorded (§10); a destructive fresh/`--force-fresh` run remains pending explicit operator approval, and no live multi-host deploy or official sandbox journey is recorded.
  - Sandbox and Live share the single object-storage daemon process (physically plane-scoped roots `<root>/live` and `<root>/sandbox`, `/v1/planes/{PLANE}` API, plane-bound `pgos2` AAD, per-plane HKDF KEKs, per-identity plane ACL and per-plane backup manifests/escrow), so blobs are cryptographically and namespace isolated; deploy delivers distinct per-plane Live/Sandbox client certificate leaves and fail-closed per-plane KEK keyrings (operator/backup `object-storage-client` remains cross-plane privileged material); pre-schema-52 vault on-disk layout migration is a documented rebuild/copy procedure and a live two-host vault/backup drill is not recorded.
  - Fake Rails now runs on a dedicated PostgreSQL 18 store in deploys/local launchers (production refuses SQLite; SQLite unit/dev only) with bounded writer/read pools, row locks, atomic auto-approval/webhook leases, per-credential webhook secrets and persistent deployment RSA key; a single-host three-guest fresh deploy of the 20-family `seed sandbox-providers` stage and 17/17 verification is recorded in Round 4 while a live multi-host fresh deploy remains unrecorded, and the emulator serves both planes with plane-namespaced rows from one PostgreSQL store.
  - The Sandbox mirror resolves sessions from authoritative Live mTLS introspection/shared Redis snapshots and fails closed without an authority, copying status/role/authorities/MFA/maker-checker. Admin/merchant edges now validate the session-bound `x-pg-csrf` token in cookie mode and use shared Redis fixed/sliding windows when configured (bounded local fallback); admin/merchant portals keep browser JWT sessions (the Fake Rails tester portal uses revocable cookie/CSRF sessions, logout and multi-user roles).
  - Fake Rails runtime contract tables are generated/embedded from the 20 provider manifests (auth families, validation, error catalog, canonical responses, atomic transitions, statements, webhook signing) and conformance tests pass, but the optional XLSX statement/format parser remains unavailable by documented decision and full per-family core-to-provider live journeys are not recorded.
  - The Fake Rails tester portal has 26 unit tests, 28 mocked-API Playwright pass and a local live-backend browser smoke, revocable persisted cookie/CSRF sessions, multi-user admin/tester roles with plane/merchant-scope checks, logout and durable login lockout; portal row scoping/session pruning is implemented and tested, and the Round 4 live four-portal Playwright matrix (including the Fake Rails tester portal) passed.
  - `crypto_profiles.tolerance_seconds` is persisted (schema 53, default 300 s); external PostgreSQL policy convergence is implemented by running `core-rs migrate plane-policy` through the owner connection on the core host (fail-closed when no owner DSN exists); deploy and launcher examples include the Fake Rails DB/provider/RSA and plane-isolation keys.
  - The rebuild/reset policy for Sandbox keeps the journal/GL history when resetting merchant data; a live Sandbox reset/rebuild drill on a real multi-host stack is unrecorded.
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

## 3. Schema and enforcement (schema 54)

Migrations `20261217090000_provider_identity_and_plane_policy` and `20261217091000_provider_identity_indexes` (schema 51) add:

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
- Migration `20261217120000_object_storage_plane_isolation` (schema 52; migration 82 adds `crypto_profiles.tolerance_seconds` to reach schema 53; migration 83 `20261218100000_sandbox_refund_operations` adds durable refund operation state to reach schema 54 / 83 migrations total) adds `execution_plane` to `storage_objects`, `storage_object_locks` and `storage_object_access_logs` with immutable/plane-default fence triggers, plane-aware indexes and a GC claim-recovery lease so maintenance cannot cross planes.

`core-rs` runs `security::plane_fence::assert_boot_fence_with_context` before listeners or workers in
every posture (`state.rs`): it verifies `system_execution_plane.plane` equals `EXECUTION_PLANE`,
verifies the stored `allow_fake_rails`/`allow_official_sandbox_on_live` flags against the policy
context (a valid non-production `TESTING_SERVER_ATTESTATION` verified against
`TESTING_SERVER_ATTESTATION_PUBKEY`), and verifies every stored gateway classification is allowed.
The same check runs for configured read replicas. The old mTLS-only postures and the
`PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE` escape hatch are gone.

## 4. Testing-server attestation and provider policy in core

- `CoreConfig` reads `DEPLOYMENT_ENV`/`DEPLOYMENT_ENVIRONMENT`/`ENVIRONMENT`, `DEPLOYMENT_NAME`, `TESTING_SERVER`, `TESTING_SERVER_ATTESTATION`, `TESTING_SERVER_ATTESTATION_PUBKEY`, rotation-overlap `TESTING_SERVER_ATTESTATION_PUBKEYS`/`TESTING_SERVER_ATTESTATION_KEY_IDS` and `ALLOW_OFFICIAL_SANDBOX_ON_LIVE`/`PROVIDER_ALLOW_OFFICIAL_SANDBOX_ON_LIVE`. Production + `TESTING_SERVER` is a config error; a testing server without a valid signed attestation bound to deployment name/environment/config fingerprint/key id is refused at boot, and runtime health/auth checks recheck expiry. `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` requires an attested non-production context.
- `pgctl` owns the control-host Ed25519 key (`testing-server-attestation.key`, 0600 under state; mirrored in the secret store), issues a signed attestation bound to deployment name/environment/config fingerprint/key id/expiry (90-day default, reissued each deploy) and delivers the attestation token, public key and rotation-overlap keyring to core via systemd `LoadCredential` (`TESTING_SERVER_ATTESTATION`, `TESTING_SERVER_ATTESTATION_PUBKEY`, `TESTING_SERVER_ATTESTATION_PUBKEYS`, `TESTING_SERVER_ATTESTATION_KEY_IDS`) or the local launcher environment. The key file is included in the control-host state backup bundle. Production validation refuses before key generation (`pgctl/src/attestation.rs`).
- Gateway create/update validates the requested classification with `pg_provider_policy::validate_provider_classification` (`400 PROVIDER_POLICY_VIOLATION`) before insert; the DB trigger is defense in depth. Gateway list/detail and credential list/detail expose `providerFamily`, `providerSource`, `providerEnvironment`, `provenance`, `contractVersion`, `contractHash` and accept provider filters. `GET /internal/admin/provider-policy` exposes the current deployment/plane allowed classes (`pg_provider_policy::allowed_provider_classes`); attempts and route health expose route/attempt snapshots and filters; routes/credentials expose classification. `PUT` environment/auth and credential creation reject a plane mismatch (`PROVIDER_ENVIRONMENT_MISMATCH`, `CREDENTIAL_ENV_MISMATCH`).
- The flow executor (`pg-flow-engine/src/step.rs` + `policy.rs`) receives the attempt's provider snapshot and calls `pg_provider_policy::evaluate_outbound_target` for every outbound destination; URL-substring and injected `x-pg-*` header heuristics are removed. An `OFFICIAL_PROVIDER`/`SANDBOX` integration on the Sandbox plane uses the normal HTTPS/host allowlist and egress policy (never the Fake Rails relaxation) and is rejected if it targets Fake Rails (`PROVIDER_POLICY_VIOLATION`); an `EMULATED_FAKE_RAILS` integration remains pinned to scoped Fake Rails hosts (`SANDBOX_TARGET_NOT_FAKE_RAILS`). An official integration requires `SANDBOX` on Sandbox (`PROVIDER_ENVIRONMENT_MISMATCH`); unknown sources are refused (`PROVIDER_SOURCE_FORBIDDEN`). A missing/unknown attempt provider identity fails closed.
- Inbound callbacks verify `confirmation_channels.execution_plane` equals both the core plane and the `:env` segment (`409/403 INBOUND_PLANE_MISMATCH`), scope reference correlation to the channel gateway/version/route/provider snapshot, validate the attempt's pinned credential set belongs to the channel gateway/environment, and evaluate IPv4+IPv6 client allowlists.
- Checkout pay summary includes explicit `executionPlane`, `provider` (`providerSource`/`providerEnvironment` from the selected route, or null), `testMode` and `sandboxInspectorEnabled`; visible rails include per-rail provider identity (`providerSource`/`providerEnvironment`/capability).

## 4a. Cross-plane auth and session bridge

- Live and Sandbox share a plane-neutral session revocation domain (`AUTH_REVOCATION_REDIS_URL`/Redis DB 0) plus durable `session_revocations` fallback; a read/write that neither authority confirms fails closed with `503 AUTH_STATE_UNAVAILABLE`. Tokens carry `pln` (plane), `fam` (refresh family), `iatms`, `mfar`, `mkr` and `chk` claims; Live rejects a token stamped `SANDBOX`, and a Sandbox process refuses a Sandbox-stamped token when resolving Live. Refresh-family reuse, logout, logout-all-sessions and password reset revoke access/refresh families; idle timeout and missing `jti` are enforced. API tokens are rejected on `Authn::Session` routes with channel-pinned audiences and the central token checks; merchant suspension/closure invalidates sessions.
- On first use or refresh a Live-minted session reaching the Sandbox core is resolved through authoritative Live mTLS `POST /internal/auth/introspect` (or a shared Redis snapshot where compatible) and fails closed in production/staging if neither authority is available; the mirror copies status/role/authorities/MFA/maker-checker/merchant state instead of synthesizing it. All Sandbox control/mirror routes still use normal core guards/schemas/mappers; per-route `sandbox:*` authorities gate reads/writes/secrets/global reset.

## 5. Seeds and provisioning

- `core-rs seed base` no longer seeds production blueprints or Fake Rails credential sets (`SeedOptions::blueprints` defaults `false`). It seeds platform reference data only and is safe on both planes.
- `core-rs seed sandbox-providers` (historical alias `seed fake-rails`) refuses unless `system_execution_plane.plane = 'SANDBOX'` and (when `SANDBOX_DB_NAME` is set) the database name matches. It provisions all **20 emulator provider families** from `seed/data/emulator/providers.json` (20 families, 100 flows, 60 channels, 80 status rules per gateway (1,600 total), emulator RSA/mTLS fixtures) in one advisory-lock transaction: creates/updates emulated gateway integration rows (`EMULATED_FAKE_RAILS`/`EMULATOR`, provenance `EMULATOR_FIXTURE`), flows, routes, channels and independent provider credentials; reuses an unchanged fixture revision/hash without churn; preserves operator-edited rows and official integrations; skips and reports a collision when an official provider owns the same code; and issues independent Fake Rails provider credentials through the control API (bound to the target plane via `executionPlane`/`plane`, `x-pg-plane` header and plane label), verifies them against the provider credential-check contract with `x-pg-plane` and the internal CA for HTTPS, and seals them in the Vault (`credential-set` key) as `VERIFIED` credential sets. No credential or config is derived from or rewritten by `FAKE_RAILS_SEEDER_TOKEN`.
- `core-rs seed testing-live-providers` (visible alias `seed testing-live-emulators`) applies the same 20-family bootstrap to the **LIVE** database of an attested non-production testing server only. Its guards independently require a non-production `CoreConfig::runtime_policy_context` with a valid signed testing-server attestation (signature/keyring/fingerprint/expiry re-verified), `EXECUTION_PLANE=LIVE`, `system_execution_plane.plane = 'LIVE'`, `allow_fake_rails = true`, an optional `TESTING_LIVE_DB_NAME` equality check, and an allowed `EMULATED_FAKE_RAILS/EMULATOR` provider class. Every child row binds the target plane (`gateway_environments.env`, `gateway_auth.env`, `credential_sets.env`, `confirmation_channels.execution_plane` = `LIVE`); it is idempotent per fixture revision, preserves operator/official rows and collisions, and writes audit action `TESTING_LIVE_EMULATOR_PROVIDERS_PROVISIONED` / entity `TESTING_LIVE_EMULATOR_PROVIDERS` only when rows change. Production refuses before any DB mutation (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`; CLI without attestation `TESTING_LIVE_EMULATOR_ATTESTATION_REQUIRED`).
- Official provider sandbox integrations, official production integrations and optional manual testing-server Live emulated integrations are configured through the normal admin wizard/API/AI importer, never by the emulator seed. The explicit opt-in deploy flag `SEED_TESTING_LIVE_EMULATORS=true` (`seed.testing_live_emulators`, or `pgctl up --with-testing-live-emulator`) is the only automatic Live emulator bootstrap; validation refuses production (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`) and requires a testing server (`TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`).
- `provider-contracts/<provider>/v1/manifest.json` documents all 20 emulator families; generated provider docs are under `docs/providers/**` via `bun scripts/provider-contracts/build.ts` (`--check` gate, 241 files). `scripts/provider-contracts/runtime.ts` generates embedded Rust manifest tables (`fake-rails-rs/src/contracts.rs` + `contracts_data.rs`) that drive runtime route/alias resolution, auth profiles, validation, error catalogue, canonical responses, transitions, statements and webhook signing. `fake-rails-rs/tests/provider_conformance.rs` loads all 20 manifests and executes every endpoint through `/providers/{provider}/v1/*` plus descriptor/alias probes.

## 6. Sandbox control API and edges

`/internal/sandbox` is mounted on the Sandbox core only (67 routes: 37 GET + 30 writes), accepts
`merchant-back` or `admin-back` mTLS identities and applies the existing authority/control checks.

| Family | Behaviour |
| :--- | :--- |
| Merchant overview/wallet/payment (19 routes) | Creates the merchant sandbox envelope on first use; wallet top-up/credit/debit/set-exact posts a balanced `ADJUSTMENT`; payment detail, sandbox refund, dispute simulation/resolution; seeded history; merchant reset that deletes only that merchant's sandbox state while keeping the append-only journal. |
| Staff overview/merchants/audits (6 routes) | Sandbox overview, merchant portfolio/detail, scoped/global reset, sync audit history. |
| Fake Rails accounts/clearing (12 routes) | Merchant-scoped test accounts, shared presets cloned into merchant-owned copies, clearing pools/statement/settle, staff control center (chaos scenarios, transactions, webhook replay/fire, tester statements). A merchant-scoped `GET /internal/sandbox/merchant/fake-rails/accounts/summary` endpoint returns the server-side aggregate used by the merchant accounts page instead of walking 200-row pages in the browser. |
| Studio resources | `wallets`, `applications`, `links`, `payments`, `tokens` use the normal merchant router against the Sandbox database. Studio calls carry provider classification where returned by the shared DTOs. |

On the Sandbox plane a Live-minted session is resolved authoritatively through Live mTLS introspection/shared Redis snapshots and mirrored/refreshed into the sandbox database on first use or change (`core-rs/src/auth/sandbox_mirror.rs`). It runs only on the Sandbox core after signature/audience/expiry/revocation checks and fails closed in production/staging without an authority:

- **First use / refresh:** creates or updates the user row from authoritative Live context (`sandbox+<id>@sandbox.local`, `ACTIVE`, real role/authorities, maker/checker flags, MFA requirement, merchant envelope for merchant sessions) only from a token issued after the row's `updated_at`; only while `ACTIVE`; and only when fields differ. Inserts use `ON CONFLICT DO NOTHING`.
- **Merchant name (2026-12-27)** Live introspection and shared auth snapshots include the merchant trade name with its status. Sandbox copies it when creating the merchant envelope. Existing generated names matching `Sandbox Merchant <first 8 UUID characters>` are repaired on the next authoritative merchant sync. Custom names are preserved. Older snapshots and claims-only development sessions can still use the generated fallback. User email stays synthetic.

- **Revocation/status:** Live logout/revocation reaches Sandbox through the shared plane-neutral revocation store (fail-closed); Live suspension/closure/password reset invalidates sessions/families, and the mirror refresh copies the authoritative status.
- **Never mirrored:** unknown roles, malformed ids or empty authorities.

Edges:

- **`merchant-edge`:** `/api/v1/merchant/sandbox/*` targets the Sandbox pool only. Control calls map to `/internal/sandbox/merchant|admin/*`; resource lists map to `/internal/merchant/*` on the Sandbox core. `/mirror/*` requests are now resolved through the normal merchant route table (`match_route`, schemas, params/query validation, mappers, authorities) and delivered with an explicit `Plane::Sandbox` (`forward::deliver_on_plane`); there is no raw `/internal/merchant/*` passthrough. External tokens accept `pg_live_*` and `pg_test_*` and select the pool from the prefix.
- **`admin-edge`:** `/api/v1/admin/sandbox/*` targets the Sandbox pool only. `/mirror/*` resolves through the normal admin route table and forwards with `Plane::Sandbox` (`sandbox_mirror_forward`); the reconciliation `summary[/export]` alias maps to the core's routes. The old raw-body mirror passthrough is removed. Admin-edge mirror handling supports Forward/Raw/Local/Upload paths through the normal router, and core `/internal/admin/provider-policy` (role-filtered config projection) is proxied for the policy state UI. The legacy `sandbox::target_path` mapping remains for Studio control calls.
- **`merchant-edge`:** `/mirror/*` resolves token creation, bulk users, attachments, POS and signed report downloads through the normal merchant route table rather than a raw-capability subset; the merchant/admin edges keep the same route/schema/authority guards as Live APIs.
- **`checkout-edge`:** `sbx_*` links and `SANDBOX` inbound environments target the Sandbox core; `pl_*`/LIVE target Live. The return handler falls back to the Sandbox pool for `sbx_`/Sandbox attempt references instead of answering 404 from a Live-only lookup. Inspector routes refuse a non-`sbx_` key or an official provider that has no emulator tools.
- **Portal 401 handling:** admin/merchant interceptors verify a Sandbox-plane 401 against Live `auth/me` before signing out; one shared check for concurrent failures.
- Admin/merchant/checkout edges use shared Redis fixed/sliding windows when configured (bounded process-local fallback), and admin/merchant cookie mode validates the session-bound `x-pg-csrf` token delivered in `pg_csrf`.

## 6a. Object vault, backup and reset isolation (D-27)

- `pg-objstore` and `object-storage-daemon-rs` resolve an `ExecutionPlane` (`LIVE`/`SANDBOX`): physical roots are `<root>/live` and `<root>/sandbox`; the daemon serves `/v1/planes/{PLANE}/...` and requires `OBJECT_STORAGE_PLANES`, while `OBJECT_STORAGE_CLIENT_PLANES` maps each mTLS identity to allowed planes (multiple planes over mTLS fail closed without it). Single-plane legacy `/v1/...` routes use the configured default plane. Trash/list/purge/fsck/GC are plane-scoped; BlobStore plane context keys caches/metadata.
- `pgos2` envelopes bind the plane in AAD and derive a plane-separated HKDF KEK from explicit `OBJECT_STORAGE_LIVE_KEK_KEYRING`/`OBJECT_STORAGE_SANDBOX_KEK_KEYRING`; production refuses the shared `OBJECT_STORAGE_KEK_KEYRING` fallback, and deploy delivers only the matching plane keyring/client certificate to each core. Legacy `pgos1` is accepted only for a matching plane on LIVE.
- Migration 81 adds `execution_plane` columns/defaults/immutable fence triggers to `storage_objects`, `storage_object_locks` and `storage_object_access_logs`; GC claims carry a recoverable lease. Core/worker object-storage routes, GC, quarantine, AV verdicts, access logs, legal holds and scrub are filtered to the process plane; Sandbox admin vault maintenance/backup routes answer 403; Sandbox merchant reset cleans its plane's storage rows/blobs inside the reset transaction; the object-storage worker is plane-scoped.
- Backup daemon: per-plane backups (`OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX`), repository prefixes `object-blobs/<plane>/`, manifests `object-storage/<plane>/active-manifest.json` (v2 with `executionPlane`), plane-separated escrow keys, `restore-objects` CLI and per-plane restore drills that reject cross-plane metadata/envelopes; Sandbox backup production guard and per-plane scratch DB (`BACKUP_SANDBOX_PG_*`). Deploy/PKI/firewall/env are wired for fail-closed per-plane vault KEK keyrings, distinct Live/Sandbox client certificate leaves (operator/backup identity privileged cross-plane), and per-plane backup paths. Pre-schema-52 vault on-disk layout requires the documented rebuild/copy procedure; a live two-host vault/backup drill is not recorded.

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
hosted pages and EN/AR/theme controls; it has 26 unit tests, 28 mocked Playwright pass and a local live-backend browser smoke
(`tests/e2e/exhaustive/exhaustive-fake-rails-portal.spec.ts` plus the login-geometry surface spec)
and a local live-backend browser smoke (loopback `fake-rails-rs` + built portal) that also caught and
fixed the stale local `dc` copy (now re-exporting `@pg/ui`, guarded by
`tests/unit/sandbox-provider-ui.test.ts`); the Round 4 real-backend Playwright matrix covers the live tester portal login and EN/AR light/dark mobile/desktop rendering.

## 8. Deploy integration (as implemented)

The deploy core/planner now treats Fake Rails and the Sandbox plane as mandatory and validates
provider policy:

- `pg-deploy-config` rejects `SANDBOX_ENABLED=false` (`SANDBOX_MANDATORY`) and `FAKE_RAILS_ENABLED=false` (`FAKE_RAILS_MANDATORY`), accepts production Fake Rails with hardening instead of `allow_in_production` (deprecated/ignored with warning `FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED`), and validates production Fake Rails HTTPS `public_base_url`, TLS (`FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION`), narrow allowlist CIDRs (`FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION`), explicit secrets (`FAKE_RAILS_SECRET_REQUIRED`), and weak/placeholder secret values (`FAKE_RAILS_WEAK_SECRET` at config/secret validation). Non-production `.env` compilation auto-generates missing Fake Rails admin/JWT/seeder/control secrets; production does not.
- `testing_server`/`allow_official_sandbox_on_live` are typed deployment fields with `.env` import, legacy `IS_TEST_SERVER` alias (non-production only, warning `DEPRECATED_IS_TEST_SERVER`), and production refusal (`TESTING_SERVER_PRODUCTION_FORBIDDEN`). `pgctl` resolves the attestation signing key and signs/delivers the attestation.
- The shared `core_provider_policy` renders core environments: the Sandbox core receives Fake Rails flags/URLs/allowlists/seeder/control credentials (and remote internal-TLS client credentials when Fake Rails is on another host); the Live core receives none of those and only receives the testing-server flag/attestation when a non-production testing server. `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` is always false while the vault is shared.
- `plan()` plans Fake Rails before core services and always plans `pg-core-sandbox` (a `sandbox.host` may be a dedicated host without the `core` role); `core_plane_hosts()` includes that host for firewall, Nginx `/control` allowlist, PKI SANs and dependency resolution. Fake Rails replicas are resolved by `pg-fake-rails-back*` prefix. The Nginx planner always renders the Fake Rails vhost and internal-TLS `/control/` proxy when remote cores exist; the firewall emits the tester-portal rule from configured Fake Rails CIDRs (never silently the deployment LAN allowlist) and `/control` only from remote core-plane hosts. `verify.rs` exposes `MANDATORY_SERVICE_PREFIXES` (`pg-core-back`, `pg-core-sandbox`, `pg-fake-rails-back`) and `pgctl verify` refuses an incomplete plan (`MANDATORY_SERVICE_MISSING`); production mTLS verification refuses the listener-only fallback.
- `pgctl up` runs `seed sandbox-providers` against the Sandbox database in Stage 13a after Nginx (20 families, Sandbox-only locked transaction); the local launchers create/migrate the dedicated Fake Rails PostgreSQL database, configure KMS/attestation/Fake Rails provider credentials and run the same Sandbox-only seed. Stage 13b runs `seed testing-live-providers` against the Live owner database when `seed.testing_live_emulators=true` on an attested non-production testing server, delivering Fake Rails control/public URL, provider/seeder/control tokens, internal CA/client material, KMS and signed attestation. Stage 13c runs `seed synthetic` after Stage 13/13a/13b so remote Fake Rails endpoints and the Live emulated baseline exist. `tests/unit/sandbox-provider-seed-wiring.test.ts` and `tests/unit/ci-content-playwright-gates.test.ts` pin the wiring.
- Deploy provisioning includes a dedicated Fake Rails PostgreSQL 18 database/role/password/pool/SSL config (`FAKE_RAILS_STORE=postgres` mandatory in production), and strict verification checks Live/Sandbox/Fake Rails `/ready`, Fake Rails control authentication, database plane flags (`system_execution_plane`) and seed presence. Sandbox must contain the 20 emulated families/routes/credentials; Live must contain zero emulated rows unless `seed.testing_live_emulators=true` on an attested non-production testing server, in which case verification requires 20 emulated gateways, routes and LIVE credential sets. A local single-host update deploy with Live/Sandbox provider seeds and synthetic history is recorded in §10; a destructive fresh/`--force-fresh` run remains pending explicit operator approval, and a multi-host deploy is not recorded. `pgctl sandbox sync` now performs a semantic merge that excludes immutable `gateways` classification and returns a rejection code instead of a silent warning on invalid input. External database plane-flag convergence is refused (managed databases only).

## 9. Residual gaps and limitations

See the frontmatter. Implemented: explicit provider identity/policy enforcement in schema/triggers/core/flow/egress/inbound/deploy; both Sandbox provider sources and attestation policy; mandatory Fake Rails/Sandbox provisioning/TLS/policy/health/verify; 20-family Sandbox provider provisioning with independent credentials; per-plane vault/KEK/AAD/backup isolation; plane-neutral fail-closed auth/revocation and authoritative Live introspection; pre-gated portal UI.

Truthful residuals that must not be described as completed:

1. Official-provider sandbox and attested testing-server Live external certification is BLOCKED_EXTERNAL (no external provider credentials/endpoints or authorized testing host); local config/HTTP/policy and controlled tests pass.
2. Pre-schema-52 vault on-disk layout migration requires the documented manual rebuild/copy procedure; a live two-host vault/backup drill is unrecorded (operator/backup `object-storage-client` remains a cross-plane privileged identity).
3. Live multi-host/fresh deploy of the Fake Rails PostgreSQL store + 20-family Sandbox seed + new verify checks is unrecorded; launchers and a scratch-PG seed test exist.
4. Admin/merchant/checkout edge limiters use shared Redis windows when configured (bounded fallback) and admin/merchant cookie mode validates the session-bound `x-pg-csrf` token delivered in `pg_csrf`. The Fake Rails tester portal has revocable persisted cookie/CSRF sessions, multi-user roles, logout and durable lockout; automated live-stack portal journeys and full row-level merchant scope/session pruning remain open.
5. Inbound async v2 is gated by the evaluated `async_inbound_v2` feature flag (the `x-pg-ack-mode` header cannot override it); the optional XLSX statement parser remains unavailable by documented decision; `payment.authorized`/`payment.captured` direct outbox producers remain deferred. Sandbox Studio refunds and clearing imports now use the shared provider/refund flow and reconciliation worker follow-up path; stale v2 evidence admin/retention visibility remains a cleanup item.
6. Automated live-stack Fake Rails portal/browser journeys are not recorded (unit, mocked Playwright, local live-backend smoke exist).

## 10. Verification and change history

Campaign verification (2026-12-17 closure): `pg-provider-policy` 7, `pg-deploy-config` 121, `pg-deploy-plan` 289 + 3, `pgctl` 546 + 4 pass; `core-rs` config/attestation 14 and HTTP gateway-policy tests pass; fresh PG18.7 schema 53 (82 migrations) applied to Live+Sandbox scratch; `seed_sandbox_providers_db` and `worker_remediation` DB tests pass; `fake-rails-rs` lib 167 + provider_conformance 11 + http 46 + `tests/postgres.rs` 12 + `portal_postgres` 1 pass; `pg-objstore`/object-storage-daemon 18 pass; backup-daemon object-storage manifest tests pass; UAT 10 tests/6,418 assertions; Fake Rails load harness 709 req/s/p99 85 ms and 60 s soak 563 req/s/p99 109 ms with 0 errors/invariant failures and 13 flat DB connections (Round 4 final: 31-min C=64 sustained 2,452.94 journeys/s, p99 31.50 ms, 0 errors/deadlocks, strict captures 4,451,316, plus mixed soak in `testing.benchmarks`; live four-portal Playwright passed); no live multi-host/attested deploy (external certification `BLOCKED_EXTERNAL`).

- 2026-12-18 (round-3 remediation): schema 54 adds durable Sandbox refund operation state (reserve/dispatch/confirm/finalize/reconcile, CAS-protected provider evidence); external PostgreSQL policy convergence is implemented through `core-rs migrate plane-policy`; runtime attestation state is re-checked on policy/checkout decisions; testing-server Live emulator may use plain HTTP to Fake Rails; provider docs include Arabic overview/quick-start/authentication/error guides; edge shared limiters/cookie CSRF, Fake Rails credential cache removal/idempotency scoping/session revocation, backup signed manifests, and core ledger currency-isolation/observability gauges are in place. Residuals: external certification `BLOCKED_EXTERNAL`, live multi-host/DR evidence unrecorded, per-plane Fake Rails separation and portal row-level scoping open.
- 2026-12-17: provider identity and plane policy redesign (schema 51): explicit provider source/environment, immutable classification, owner-maintained plane metadata, unconditional fences, testing-server attestation, Sandbox-provider seeding split, provider-aware flow/API/edge/UI and mandatory deploy planning/policy.
- 2026-12-20 (testing-live emulator & synthetic seed): schema-51/54 deployment support: plane-neutral provider bootstrap with explicit `seed testing-live-providers` (alias `testing-live-emulators`) for attested non-production testing server Live databases; `SEED_TESTING_LIVE_EMULATORS`/`--with-testing-live-emulator` validation (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`, `TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`); Fake Rails provider issue/verify/handshake/bulk-sync explicit plane headers and per-plane transaction counts; verified-policy synthetic seeder requiring DB plane/`allow_fake_rails` and an emulated baseline; deploy Stage 13a/13b/13c ordering and 20-row Live verification. Unit/DB tests pass: `pg-deploy-config` 123, `pg-deploy-plan` 269+, `pgctl` 553, `core-rs synthetic_seed` 116 + DB fixture, `seed_sandbox_providers_db` 2, `fake-rails-rs` handshake/bulk tests, `pg-egress` and `pg-flow-engine` emulated-plane header tests. Verification log records the local single-host update run; destructive fresh/`--force-fresh` verification remains pending explicit approval.
- 2026-12-17 (audit remediation closure): schema 52 migration 81 + per-plane object vault/KEK/backup isolation; 20-family Sandbox provider seed with independent vault-sealed credentials; Fake Rails dedicated PostgreSQL store and manifest-derived contracts; plane-neutral fail-closed auth/revocation + authoritative Live introspection mirror; semantic sandbox sync excluding gateways; dedicated Fake Rails DB deploy/launchers/verify checks; D-27 env/backup/PKI wiring. Residuals above.
- 2026-11-16/23 & 2026-12-03: earlier Sandbox plane, Studio, mirror, checklists and MFA-preserving mirror.
- 2026-11-13: v38 parallel plane, fence, sandbox control API and edge routing.
