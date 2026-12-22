# Testing-Live Emulated Providers and Synthetic Seed Plan

**Status:** ACTIVE — approved implementation plan (2026-12-20)
**Implementation verification (2026-12-20):** P0–P4 implemented and tested; P5 verified on the
local single-host test stack via a non-destructive **update** deployment (`pgctl up --update`,
release `v0.1.0-e16019f1`): Stage 13b provisioned 20 Live emulated providers, Stage 13c seeded
the 3.5-year COMPACT history and fleet verification passed 16/16. The destructive
`--fresh --force-fresh` path was refused by the anti-bypass guard without explicit operator
approval and remains pending that approval. Evidence is recorded in `project-design/TRACKER.md`.
**Scope:** `core-rs seed`, `core-rs seed synthetic`, `pgctl up`, deploy verification, Fake Rails plane-aware seeding/sync, and related documentation/tests.
**Canonical destinations:** `project-design/parts/00-platform/05-sandbox-execution-plane.md`, `project-design/parts/01-core-back/10-synthetic-seeder.md`, `project-design/parts/06-fake-rails/03-core-integration.md`, `project-design/parts/07-deploy/04-pipeline.md`, `project-design/parts/08-testing/01-suite-catalog.md`, `project-design/TRACKER.md`.

## 1. Problem statement

After the 2026-12-17 provider identity redesign, a fresh deployment no longer seeds provider
blueprints into the Live database (`core-rs seed base` is reference data only). The emulator
bootstrap command `seed sandbox-providers` intentionally runs only against the Sandbox database.
At the same time the synthetic history seeder:

1. requires existing gateways, rails, routes and a platform credential set in the target
   database;
2. validates provider policy only from process environment values, not from the signed
   testing-server attestation or the database plane row;
3. only supports plain HTTP for the Fake Rails handshake/bulk sync, and does not send the target
   execution plane to Fake Rails. On a fresh HTTPS test-server deployment it either fails with
   `SyntheticSeedError::Unsupported` or, if Fake Rails uses its default plane, writes transaction
   rows into the wrong plane namespace;
4. is wired into the deploy before Nginx/Fake Rails provider bootstrap, so a remote Fake Rails
   host's provider/control endpoints do not exist yet.

On a fresh Live database, `RUN_SYNTHETIC_HISTORY_SEED=true` therefore fails layer 4/
`require_baseline` with `No seeded gateways/rails`. There is no supported way to provision the
20 emulated provider families into an attested testing-server Live database before synthetic
seeding, even though the provider policy explicitly permits emulated providers on a non-production
attested testing server's Live plane for testing/UAT.

## 2. Security and policy invariants (non-negotiable)

| Deployment / plane | Emulated Fake Rails provider | Synthetic seed | Provider baseline seeding |
| :--- | :--- | :--- | :--- |
| Production / Live | **Forbidden** (`OFFICIAL_PROVIDER`/`PRODUCTION` only) | **Forbidden** | **Forbidden** |
| Production / Sandbox | Allowed (emulated or official sandbox) | **Forbidden** (production deployment) | Sandbox bootstrap allowed only in non-production |
| Attested non-production testing server / Live | **Allowed** with valid signed Ed25519 testing-server attestation | **Allowed** only with valid attestation and emulated baseline | **Explicit opt-in only**: `SEED_TESTING_LIVE_EMULATORS=true` or `--with-testing-live-emulator` |
| Non-attested non-production / Live | **Forbidden** | **Forbidden** (requires testing server) | **Forbidden** |
| Non-production / Sandbox | Allowed | Allowed on testing server | Sandbox bootstrap unconditional |

Additional invariants:

- A verification code path must never trust `TESTING_SERVER=true` alone. The real command must
  verify the signed attestation through `CoreConfig` (`runtime_policy_context` re-verifies
  signature, binding, keyring, expiry) and read the database `system_execution_plane` row.
- The database triggers remain authoritative: Sandbox provider rows use `env=SANDBOX`,
  Live testing provider rows use `env=LIVE`/`execution_plane=LIVE`; both use
  `provider_source=EMULATED_FAKE_RAILS` and `provider_environment=EMULATOR`.
- Production validation refuses `seed.testing_live_emulators` and `seed.run_synthetic`.
- No emulator credential is derived from `FAKE_RAILS_SEEDER_TOKEN`. Provider credentials are
  issued by the Fake Rails control API for the target plane, checked through the provider
  `credential/check` contract in that plane, and sealed in the Vault.
- Fake Rails namespacing is explicit: every provider seeding and synthetic sync request carries
  the target `x-pg-plane` header (and request body plane where applicable); the seeder fails
  closed if the handshake reports a different plane.
- No silent fallback from Live to Sandbox or from HTTP to unverified TLS. An `https` sync
  requires the internal CA; missing CA material fails closed.
- No automatic Live emulated provider seeding in production or ordinary non-testing
  non-production deployments. The Live testing-server bootstrap is an explicit operator opt-in
  recorded in the deploy config/CLI and audited.

## 3. Target design

### 3.1 Plane-neutral emulated provider bootstrap

Refactor `backend-rs/bins/core-rs/src/seed/sandbox_providers.rs` into a plane-neutral core with
two thin entry points:

- `seed_sandbox_providers(pool, options)` — existing Sandbox behavior, unchanged CLI (`seed
  sandbox-providers`, alias `seed fake-rails`), backward-compatible public types remain exported.
- `seed_testing_live_providers(pool, options, verified_context)` — new command
  `core-rs seed testing-live-providers` (visible alias `seed testing-live-emulators`).

Shared internal function `seed_emulated_providers(pool, options, target_plane, policy_context)`
uses a `ProviderTargetPlane::{Sandbox, Live}` value for every plane-dependent behavior:

1. **Guards before writes**
   - Query `system_execution_plane`: row exists, `plane` equals target, and for Live also
     `allow_fake_rails = true`; Sandbox keeps existing `SANDBOX_DB_NAME` guard; Live accepts an
     optional expected database name (`TESTING_LIVE_DB_NAME`) and fails closed on mismatch.
   - Check `PolicyContext` allows `ProviderClass::EMULATED` for the target plane and deployment
     environment. Sandbox callers construct a Sandbox context; Live callers receive a context
     built from `CoreConfig::runtime_policy_context(now)` (signed attestation verified) after
     confirming non-production, `testing_server_attested`, and `execution_plane=Live`.
   - CLI command refuses production before any DB mutation, and refuses a non-attested testing
     server with stable error text.
2. **Classification and environment**
   - Gateways: `provider_source='EMULATED_FAKE_RAILS'`, `provider_environment='EMULATOR'`,
     provenance `EMULATOR_FIXTURE`.
   - `gateway_environments.env`, `gateway_auth.env`, `credential_sets.env` and
     `confirmation_channels.execution_plane` are bound to the target plane (`LIVE` or `SANDBOX`).
   - `resolved_environment` resolves the blueprint environment for the target plane (Live
     blueprint env for Live, Sandbox env for Sandbox), rewriting base URLs to
     `<FAKE_RAILS_PUBLIC_BASE_URL>/providers/<provider>/v1` and Fake Rails webhook/widget URLs as
     today.
   - `rail_routes.provider_source/provider_environment` remain `EMULATED_FAKE_RAILS/EMULATOR`.
3. **Fake Rails control interactions**
   - Credential issuance sends `executionPlane`/`plane` = target plane and `x-pg-plane` header.
   - Credential verification (`/credential/check`) sends `x-pg-plane: <plane>` and trusts the
     internal CA (`FAKE_RAILS_CONTROL_CA_PATH`) for HTTPS; plain HTTP is allowed only for a
     non-production testing/Sandbox target.
   - Idempotent encrypted credential entries store a plane-specific label
     (`emulator:<provider>:<plane lowercase>`), lookup by `(gateway_id, env, external_merchant_id)`,
     and reruns verify/reuse without churning ciphertext when the fixture revision matches.
4. **Idempotency, collisions and audit**
   - Preserve operator-tuned routes, rails, suspended/retired gateways, and official/operator
     provided gateways/rails; report collisions as today.
   - Audit action for Live: `TESTING_LIVE_EMULATOR_PROVIDERS_PROVISIONED`, entity
     `TESTING_LIVE_EMULATOR_PROVIDERS`, entity id/plane `LIVE`; Sandbox keeps
     `SANDBOX_PROVIDERS_PROVISIONED`/`SANDBOX_PROVIDERS`/`SANDBOX`.
   - Summary type is shared (existing `SandboxProviderSeedSummary` alias preserved), with summary
     line naming the target plane.

### 3.2 Synthetic seeder hardening

1. **Verified runtime context and DB plane check**
   - `core-rs` CLI `seed synthetic` uses the already-loaded `CoreConfig` to re-check the signed
     testing-server attestation at run time and to pass the verified policy context into the
     seeder options; raw `TESTING_SERVER=true` without valid attestation fails closed.
   - `safety` reads `system_execution_plane` from the target pool and requires its plane to match
     the process `EXECUTION_PLANE`; for Live it requires `allow_fake_rails=true` and an allowed
     `EMULATED` provider class. A mismatch returns a stable blocked message and writes nothing.
2. **Emulated baseline filter and actionable pre-flight**
   - `load_references` selects only `EMULATED_FAKE_RAILS/EMULATOR` gateway provider rows and their
     versions/environments/routes/statement sources/confirmation channels/state keys, plus platform
     credentials for the target plane. Official production or official sandbox gateways in a
     testing-server Live database are not used as synthetic baseline.
   - After loading, validate at least one emulated gateway/version, one active emulated route and
     one platform credential set for the target plane. Otherwise refuse with an actionable
     message naming `core-rs seed testing-live-providers` (attested testing server Live) or
     `core-rs seed sandbox-providers` (Sandbox).
   - `--dry-run` runs the same baseline/preflight checks without writing.
3. **Plane-aware HTTP/HTTPS Fake Rails client**
   - Replace the plain-HTTP-only `http_post_json` in `synthetic_seed/sync.rs` with a small
     transport supporting `http://` and `https://` via Tokio + rustls (`tokio-rustls` /
     `pg-mtls::client_config` already in core-rs).
   - HTTPS verification uses the internal CA from `FAKE_RAILS_CA_CERT_PATH` (fallback
     `FAKE_RAILS_CONTROL_CA_PATH`); missing/invalid CA fails closed. No insecure certificate
     bypass. DNS/hostname verification follows the URL host / SAN.
   - Every request sends `x-pg-plane: <execution plane>`. Seeder handshake and bulk-sync bodies
     include the plane where the endpoint accepts it.
   - Handshake validates `ok=true`, `ready=true` and `executionPlane == target plane` (missing or
     mismatch fails closed). `fake-rails-rs` handshake count is scoped to the resolved plane
     (`WHERE execution_plane = ?`) so the response proves the target namespace, not the whole
     store.
4. **Fake Rails sync remains the only side-effecting layer 5**; `--skip-fake-rails-sync` still
   requires layers 1–4, the DB plane check, and the emulated baseline.
5. **Post-seed audit/marker** unchanged; successful seed records the marker for idempotency.

### 3.3 Fake Rails plane-aware bulk seed and credential path

- Confirm/require provider credential issue and verification paths resolve the plane from the
  explicit header/body; add regression tests for `LIVE` credential issuance/list/verify and
  bulk-seed plane isolation.
- `seed/bulk-seed` stores transactions/events under the resolved `plane`; no cross-plane
  fallback.
- `seeder-handshake` counts transactions for that plane and returns `executionPlane`.

### 3.4 Deployment orchestration and configuration

1. **Config and CLI**
   - Add `[seed].testing_live_emulators: bool` (default `false`), imported from
     `SEED_TESTING_LIVE_EMULATORS` (`true|false|1|0|yes|no`).
   - Add `pgctl up --with-testing-live-emulator` (CLI override setting the same effective field).
   - Validation:
     - production + `testing_live_emulators=true` → error
       `TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN` (no bypass);
     - `testing_live_emulators=true` without `deployment.testing_server=true` → error
       `TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`;
     - `SEED_FAKE_RAILS_BLUEPRINTS` remains deprecated/ignored;
     - `seed.run_synthetic` keeps production refusal and testing-server requirement.
   - Include the effective flag/field in config fingerprint/checkpoints (`run_fingerprint`) so
     resume cannot skip the provider bootstrap after toggling it.
2. **Stage order**
   - Stage 12 (migrations + base seed + admin/dev user bootstrap): no synthetic seed.
   - Stage 13 (Nginx/public TLS) runs before provider bootstrap/synthetic so remote Fake Rails
     public/control endpoints exist.
   - Stage 13a: Sandbox `seed sandbox-providers` (existing behavior).
   - Stage 13b: if effective `testing_live_emulators` and non-production testing server, run
     `core-rs seed testing-live-providers` against the Live owner DB, with the same Fake Rails
     control/TLS/seeder/KMS/attestation env delivery as 13a plus `TESTING_LIVE_DB_NAME`.
   - Stage 13c: if `seed.run_synthetic` and non-production/testing server, run `core-rs seed
     synthetic` after provider bootstrap, using the configured Fake Rails URL (loopback HTTP when
     co-located; public HTTPS with CA when remote), `FAKE_RAILS_CA_CERT_PATH`/
     `FAKE_RAILS_CONTROL_CA_PATH`, `FAKE_RAILS_SEEDER_TOKEN`, attestation, KMS, live object
     storage KEK/client TLS paths, and object-storage env. Existing default runs stay unchanged
     except synthetic now runs after providers/Nginx.
   - Stage 13d: UAT Studio/mail sink (existing stage renumbered in log labels only).
   - Stage checkpoints: `seed-sandbox-providers`, `seed-testing-live-providers`,
     `seed-synthetic`, `uat`. `--only`/tier selection and `--fast --with-seed` respect these
     stages.
3. **Verification**
   - `pgctl verify` (`commands_verify.rs` Live/Sandbox DB check):
     - Sandbox provider seed presence remains required.
     - Production/non-testing Live still requires zero emulated gateways/routes/credential sets.
     - When effective `seed.testing_live_emulators=true` on an attested non-production testing
       server, Live must contain the 20 emulated gateways, their routes and LIVE credential sets;
       otherwise report missing testing-live provider seed. The existing DB plane flags check
       remains (`Live allow_fake_rails=true` only for testing server).
   - Fresh deployment with both flags produces 20 LIVE emulated gateways and the 3.5-year
     COMPACT synthetic history; `pgctl verify` passes; login/dashboard show seeded data.

### 3.5 Documentation and content

- Add this plan to `design/13-sandbox/`, `design/README.md`, `design-source-map.md`; update
  canonical parts:
  - `00-platform/05-sandbox-execution-plane.md` (policy/seeding/deploy/verification),
  - `01-core-back/10-synthetic-seeder.md` (verified safety, emulated baseline, HTTPS/plane sync,
    new command, deploy ordering/flags),
  - `06-fake-rails/03-core-integration.md` (provider bootstrap across planes, Fake Rails plane
    handshake/bulk seed, command names),
  - `07-deploy/00-topology-and-config.md`, `07-deploy/04-pipeline.md` (config, stages, flags),
  - `08-testing/01-suite-catalog.md` (new tests),
  - `09-future-and-unimplemented/03-deferred-features.md` D-12/D-29 status notes,
  - `README.md`, `DEPLOYMENT_GUIDE.md`, `docs/runbooks/testserver-deployment.md`,
    `backend-rs/README.md`, `design/README.md`.
- `project-design/TRACKER.md` dated entries for implementation + fresh deployment evidence.
- No guide/academy/UAT content claim changes needed except if commands are referenced; scan and
  update stale command wording where applicable.

## 4. Implementation phases

| Phase | Deliverables | Tests |
| :--- | :--- | :--- |
| P0 | This plan + design/part documentation skeleton | doc build/check |
| P1 | Refactor `seed/sandbox_providers.rs` to plane-neutral core + `seed_testing_live_providers` + new CLI subcommand + main attestation/production guards + `testing_live_providers_db` DB tests | core-rs unit + DB test for Sandbox parity and Live path/guards/idempotency/collision/credentials |
| P2 | Synthetic safety/config verified context + DB plane check + emulated baseline filter/pre-flight + HTTP/HTTPS plane-aware sync + Fake Rails handshake plane count | synthetic_seed unit tests, sync transport tests, `seed_sandbox_providers_db`/new DB tests, fake-rails tests |
| P3 | Deploy config field/CLI flag/validation/fingerprint + stage reorder/bootstrap helpers + verification expectation | pg-deploy-config tests, pgctl tests, commands_verify tests, unit wiring test |
| P4 | Canonical docs, README/deployment guide/runbook, source map, TRACKER | `project-design` build/check, clarity checks |
| P5 | Fresh local test deployment with `SEED_TESTING_LIVE_EMULATORS=true`, `RUN_SYNTHETIC_HISTORY_SEED=true`, profile COMPACT, years 3.5; verify 20 Live emulated providers, seeded counts/drift, verify 16/16 stack, admin login/dashboard | live deployment + SQL/API checks |

## 5. Acceptance criteria

- A fresh testing-server deployment with `SEED_TESTING_LIVE_EMULATORS=true` and
  `RUN_SYNTHETIC_HISTORY_SEED=true` (`COMPACT`, 3.5 years) succeeds end-to-end:
  - 20 emulated gateways/rails/routes/credential sets exist in Live with `LIVE` env rows and
    `EMULATED_FAKE_RAILS`/`EMULATOR` classification;
  - 20 emulated families remain seeded in Sandbox;
  - COMPACT seed writes ~15,000 payment attempts / ~3.5-year span with ledger drift `0.0000`,
    `unbalanced_entries=0`, and Fake Rails Live-plane transaction namespace populated;
  - Fake Rails Sandbox transactions remain isolated from Live seed;
  - `pgctl verify` passes, including provider checks and plane flags.
- Production validation refuses `SEED_TESTING_LIVE_EMULATORS=true` and `RUN_SYNTHETIC_HISTORY_SEED=true`;
  provider policy still refuses Live emulated creation without valid testing-server attestation;
  a non-attested Live database refuses `seed testing-live-providers`.
- Sandbox provider seed behavior, output, audit action and idempotency are byte-compatible with
  existing tests.
- Synthetic seed without an emulated provider baseline fails closed with an actionable error
  before writing any rows; `--skip-fake-rails-sync` still requires baseline and plane checks.
- `core-rs seed testing-live-providers` is idempotent, preserves operator/official rows, and
  records a single LIVE audit event only when rows change.

## 6. Risks and mitigations

- **Secret leakage**: reuse existing redacted summaries/Vault sealing; never log tokens,
  secrets, ciphertext or passphrases; tests assert summaries contain no secrets.
- **Wrong plane writes**: pin target plane in SQL binds, HTTP headers, and Fake Rails tests;
  every DB child trigger verifies `env=plane`.
- **Production safety**: config validation + CLI guards + signed attestation + DB plane flags;
  tests assert refusal at each layer; no bypass flags added.
- **Existing deployments**: default `testing_live_emulators=false` keeps fresh and update behavior
  unchanged; moving the synthetic stage after Nginx/provider seeding changes timing only, and
  existing completed checkpoints/markers remain honored.
- **Remote Fake Rails**: HTTPS transport with internal CA; moving synthetic after Stage 13
  guarantees Nginx `/portal-api`/`/providers` exists; tests cover missing CA/fail-closed.
