<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# fake-rails-rs blueprint

Generated from: `fake-rails.backend`, `fake-rails.protocol`, `fake-rails.chaos`, `fake-rails.integration`.

## Fake Rails Backend Architecture

> Status: `partial` · Last verified: 2026-12-17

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

## Fake Rails Protocol Matrix

> Status: `partial` · Last verified: 2026-12-17

## 1. Purpose and scope

This part defines the provider contracts and the wire protocol the emulator actually speaks: the
20 descriptor families, their aliases and collection modes, the manifest structure, generated
provider documentation/OpenAPI/AsyncAPI, request handling, amount handling, lifecycle/status maps
and remaining divergences from the blueprints.

It does not repeat the backend process/auth architecture (`fake-rails.backend`), the chaos/tester
portal (`fake-rails.chaos`) or the seeding/deployment integration (`fake-rails.integration`).

## 2. Provider contract manifests (2026-12-17)

`provider-contracts/` is the machine-readable source of truth for 20 provider families:

```text
provider-contracts/
  README.md
  schema/provider-manifest.schema.json
  <provider>/v1/manifest.json
```

Each family directory is named after its canonical gateway code and holds one released contract
version (`v1`; breaking changes add `v2/` and are not rewritten in place). Coverage:
`edfali`, `sadad`, `mobicash`, `moamalat`, `cbl_lypay`, `onepay`, `tlync`, `mypay`, `dpay`,
`plutu`, `yussor`, `sahara`, `masrefy`, `hawelli`, `gpay_libya`, `numo_pay`, `libyana`, `mpgs`,
`evo_pay`, `neompay`. Every descriptor in `chaos.rs::RAIL_DESCRIPTORS` and every gateway in
`core-rs seed/data/blueprints.json` maps to a manifest, validated by
`tests/unit/provider-contracts.test.ts`.

Manifest contents: provider identity (`code`, `family`, `gatewayCodes`, `railCode`, `aliases`,
EN/AR display name, operator/country/kind, blueprint keys, base paths, default OTP/length,
collection modes), capabilities (collection mode details, 12 required operation flags and
features), operations (`credential_check`, `pre_initiate`, `initiate`, `submit`, `verify`,
`cancel`, `void`, `capture`, `refund_full`, `refund_partial`, `reversal`, `settlement`), auth
profiles (API key, permanent bearer, OAuth token endpoint, request signature, Basic, mutual TLS),
endpoints (method, canonical path, legacy compatibility paths, phase/operation/sub-mode, content
types, auth profile, idempotency contract, request/response fields, examples, status/error maps),
amount/currency profile and reference format, lifecycle FSM/states/transitions/holds/refunds,
webhooks (envelope/signing/canonicalisation/correlation/dedupe/events/retry/ack), hosted modes
(redirect/embedded/QR/deep-link/push/pay-code/SDK), testing personas/scenarios/magic inputs/chaos
modes, examples, reconciliation/statement contract, error catalogue and changelog.

### 2.1 Generated provider documentation

`bun scripts/provider-contracts/build.ts` validates manifests and generates deterministic output
under `docs/providers/<code>/v1/`: `README.md`, `authentication.md`, `endpoints.md`,
`lifecycle.md`, `webhooks.md`, `errors.md`, `testing.md`, `reconciliation.md`, `examples.md`,
`changelog.md`, `openapi.json` (OpenAPI 3.1.0), `asyncapi.json` (AsyncAPI 3.0.0), plus
`docs/providers/INDEX.md`. `--check` fails on malformed/internal-inconsistent manifests, missing
runtime-descriptor or blueprint coverage, or missing/stale/unexpected generated files. Those
generated files are never hand-edited.

### 2.2 Runtime status

The runtime `RAIL_DESCRIPTORS`/route table is still hand-maintained (not generated from the
manifests), and the manifests are not loaded at startup. The generator verifies identity/alias/
collection-mode/OTP agreement with the descriptors and blueprint key/rail/kind/operator/mode
agreement with `blueprints.json`, which catches drift in the catalogue metadata but not yet in
HTTP request/response shapes. `/providers/{provider}/v1/*` is mounted as an alias of the rail
handlers, and `/control/providers` plus `/control/providers/:code[/openapi.json|asyncapi.json|docs]`
expose descriptor-derived views (OpenAPI 3.1 and an AsyncAPI 2.6 skeleton distinct from the
generated AsyncAPI 3.0/OpenAPI files under `docs/providers/`). A black-box conformance suite
(`backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs`) now loads all 20 manifests,
resolves every endpoint to a mounted handler (including canonical endpoint aliases and generic
`/credential/check`, `/pre-initiate`, `/reversal[/:ref]` operations), and calls every endpoint
through `/providers/{provider}/v1/*` plus all runtime gateway/alias health probes, asserting no
unknown-route/gateway and no 5xx. It validates routing/availability, not full per-provider
happy-path business outcomes or currency/amount scales.

## 3. As-built wire protocol

### 3.1 Descriptor catalogue

| Rail code | Gateway code | Name | Collection modes | OTP length |
| :--- | :--- | :--- | :--- | ---: |
| `edfali` | `edfali` | Edfali | `OTP_PULL` | 4 |
| `sadad` | `sadad` | Sadad | `OTP_PULL` | 6 |
| `mobicash` | `mobicash` | MobiCash | `OTP_PULL`, `QR_DISPLAY` | 6 |
| `moamalat` | `moamalat` | Moamalat NPG | `EMBEDDED`, `REDIRECT` | 6 |
| `ly_pay` | `cbl_lypay` | CBL LYPay | `QR_DISPLAY`, `PUSH_APPROVAL` | 6 |
| `onepay` | `onepay` | OnePay | `QR_DISPLAY`, `PAY_CODE`, `OTP_PULL` | 6 |
| `tlync` | `tlync` | Tadawul T-LYNC | `REDIRECT` | 6 |
| `mypay` | `mypay` | MyPay | `REDIRECT` | 6 |
| `dpay` | `dpay` | DPay | `REDIRECT`, `OTP_PULL`, `EMBEDDED` | 6 |
| `plutu` | `plutu` | Plutu | `OTP_PULL`, `REDIRECT` | 6 |
| `yussor_pay` | `yussor` | Yussor Pay | `HYBRID`, `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE` | 6 |
| `sahara_pay` | `sahara` | Sahara Pay | `HYBRID`, `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE` | 6 |
| `masrefy_pay` | `masrefy` | Masrefy Pay | `HYBRID`, `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE` | 6 |
| `hawelli` | `hawelli` | Hawelli | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | 6 |
| `gpay_libya` | `gpay_libya` | GPay Libya | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | 6 |
| `numo_pay` | `numo_pay` | Numo Pay | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | 6 |
| `libyana` | `libyana` | Libyana | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | 6 |
| `mpgs` | `mpgs` | MPGS (Visa/Mastercard) | `EMBEDDED`, `REDIRECT` | 6 |
| `evopay` | `evo_pay` | Evo Pay | `QR_DISPLAY`, `PUSH_APPROVAL` | 6 |
| `neompay` | `neompay` | NeomPay | `HYBRID` | 6 |

`resolve_rail(code)` matches rail code, gateway code and aliases case-insensitively. Manifests
record both canonical blueprint paths and `legacyPaths` for emulator compatibility (for example
MobiCash canonical `POST /payment` plus legacy `POST /open` / `POST /qr`).

### 3.2 Request handling and lifecycle

- `/rails/{gateway}/...` resolves the descriptor, resolves the execution-plane namespace, and
  authenticates provider credentials when required. A gateway base-URL `GET /rails/<gateway>`
  returns a 200 health/descriptor payload used by core route-health probes.
- Route matching uses the method/path table (aliases, optional trailing slash, generic route
  fallback); unknown paths return `404 UNKNOWN_RAIL_ENDPOINT`; unknown gateways return
  `404 UNKNOWN_GATEWAY`. Canonical manifest paths that differ from legacy handlers are mounted as
  additive aliases (for example `mobicash` `POST /payment`, `moamalat` `POST /sessions` and
  `GET /GetTransactionStatus`, `mpgs` `POST /checkout/sessions`, `mypay` `POST /oauth/token`);
  handler-only generic operations `GET /credential/check`, `POST /pre-initiate` and
  `POST /reversal[/:ref]` answer without creating a transaction.
- Requests resolve/create a `fake_transactions` row by reference/id/`Idempotency-Key`/request id;
  amounts are normalised per gateway (Moamalat integer dirhams; three-decimal for `ly_pay`/
  `neompay`; default two-decimal wire), the customer is masked, a step event is recorded, SSE
  broadcasts, and deterministic chaos is applied.
- `POST`/`PATCH`/`PUT`/`DELETE` requests carrying `Idempotency-Key` on `/rails/*`, `/providers/*`, `/portal-api/*` and `/control/*` go through the persisted idempotency wrapper (`src/idempotency.rs`): duplicate matching requests replay the stored response, a different body with the same key returns `409 IDEMPOTENCY_KEY_CONFLICT`, and a concurrent in-flight duplicate returns `409 IDEMPOTENCY_IN_PROGRESS` (default 24 h TTL; expired keys are discarded; failed/aborted responses release the key).
- The lifecycle guard (`src/lifecycle.rs`) validates state transitions before mutations;
  `capture`, `void`, `refund` (full/partial status calculation), `cancel`, `confirm` and inquiry
  handlers exist. Hold capture requires a `HELD` hold and updates account/clearing balances in
  one transaction. Statements support CSV/JSON/XLSX with plane filtering and RFC 4180/injection-
  safe CSV.
- Inbound webhook verification uses channel profiles; outbound webhook signing profiles cover
  `dpay`, `mypay`, `ly_pay`, `plutu`, `moamalat`, `mpgs` and the default `X-Fake-Rails-Signature`;
  manifest webhook signing/correlation fields are documented but not yet consumed by the runtime.

### 3.3 Known protocol limitations

See the frontmatter gaps: runtime routers/validators are still hand-maintained (not manifest-generated), `/providers/{provider}/v1/*` is an alias surface, per-provider operation/currency/amount-scale conformance is incomplete, and the runtime does not load the manifest files (its `/control/providers/...` OpenAPI/AsyncAPI/docs endpoints are descriptor-derived and can differ from the generated `docs/providers` 3.1/3.0 documents). The black-box conformance suite covers endpoint resolution and availability for every manifest endpoint, not full per-provider happy-path amounts/currencies.

## 4. Verification and change history

- `bun scripts/provider-contracts/build.ts --check`; `tests/unit/provider-contracts.test.ts`
  (manifest schema, internal references, 20-descriptor coverage, blueprint coverage, generated
  docs/OpenAPI/AsyncAPI drift).
- `backend-rs/bins/fake-rails-rs/tests/http.rs`, `tests/provider_conformance.rs`,
  `tests/golden_prng.rs` and inline module tests cover rail routing, all-20-manifest endpoint
  resolution/HTTP availability, accounts/holds/refunds/clearing, statements, provider
  auth/lifecycle and redaction where present. A full workspace run was not performed for this
  documentation pass.

- 2026-12-17: 20 provider contract manifests, schema, generator, generated docs/OpenAPI 3.1/
  AsyncAPI 3.0; provider auth/plane namespace/lifecycle guard/capture-void paths/statements
  hardening and field-aware body redaction.
- 2026-12-17 (follow-up): canonical manifest endpoint aliases, handler-only generic operations and
  all-20-manifest black-box HTTP conformance (`tests/provider_conformance.rs`); runtime generation
  from manifests, per-provider validators/currency/amount-scale enforcement and full business
  outcomes remain open.
- 2026-11-13/14: stateful accounts/holds/clearing/clearing statements and Sandbox Studio support.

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
