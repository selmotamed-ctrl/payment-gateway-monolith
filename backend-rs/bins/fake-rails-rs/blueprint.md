<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# fake-rails-rs blueprint

Generated from: `fake-rails.backend`, `fake-rails.protocol`, `fake-rails.chaos`, `fake-rails.integration`.

## Fake Rails Backend Architecture

> Status: `partial` · Last verified: 2026-12-30

When creating a payment, Fake Rails records the nonnegative four-decimal `x-pg-gateway-fee` in transaction currency. Missing metadata defaults to zero for standalone callers. Malformed fees fail creation. Confirmation retains the original value for transaction detail, clearing and statements. Existing transactions are unchanged.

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
- **Persistence:** two supported modes behind one repository layer. `FAKE_RAILS_STORE=sqlite` (embedded rusqlite with WAL, versioned schema version 7 including portal sessions) is the unit/dev default; a store advertising a newer schema version refuses to open. `FAKE_RAILS_STORE=postgres` with `FAKE_RAILS_DATABASE_URL` opens the dedicated PostgreSQL 18 store through `src/sql_compat.rs` (bounded `sqlx` writer connections default 8 + 4 read connections, savepoint-isolated batch transactions, row/advisory locks and deferred clearing-pool upserts committed atomically, reconnect handling, `migrations/postgres/0001_init.sql` + `0002_portal_sessions.sql` schema version 2, readiness/schema reporting). Production refuses SQLite at `Config::validate` as well as deploy validation; local launchers create the dedicated Fake Rails database, migrate it and persist a 0600 RSA webhook key. Eleven real-PG tests in `tests/postgres.rs` cover migration idempotence, lifecycle/refunds/statements, idempotency/concurrent single-slot atomicity, multi-instance/restart persistence, plane isolation, credentials, rollback and deferred clearing atomicity, and `tests/portal_postgres.rs` covers session/logout/lockout persistence.
- **Execution-plane namespace:** every mutable table carries `execution_plane` (`SANDBOX` default or `LIVE`); `src/plane.rs` resolves the request plane from `x-pg-plane`/`x-pg-environment`/`x-execution-plane` headers, explicit portal/control query/body fields or the configured `FAKE_RAILS_EXECUTION_PLANE`/`FAKE_RAILS_PLANE_NAMESPACE`, rejecting unknown explicit values with `400 INVALID_EXECUTION_PLANE`. Accounts/scenarios/statements/transactions/webhooks are seeded and queried per plane. Residual: one emulator process and one store/database serve both plane namespaces (rows are plane-qualified and cross-plane inquiry fallback is removed).
- Optional TLS/mTLS listener (`FAKE_RAILS_TLS_CERT_PATH`/`KEY_PATH`/`CA_PATH`), loopback `METRICS_BIND`, and TLS/health endpoints as before; a `GET /rails/<gateway>` base-URL probe answers 200 with a descriptor/health payload (including the effective plane) for core route-health probes.

### 2.2 Configuration and production hardening

`src/config.rs` validates before listening:

- `FAKE_RAILS_ENABLED` must be true; `NODE_ENV=production` no longer requires an
  `FAKE_RAILS_ALLOW_IN_PRODUCTION` opt-in (deprecated/ignored). Production additionally requires
  `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true` and a strong `FAKE_RAILS_CONTROL_TOKEN`.
- Strong non-placeholder `FAKE_RAILS_ADMIN_USER`/`PASSWORD`, `FAKE_RAILS_JWT_SECRET` and
  `FAKE_RAILS_SEEDER_TOKEN` are required; weak/default/placeholder values and equal JWT/seeder
  tokens or username=password are rejected (`FAKE_RAILS_WEAK_CREDENTIALS`). Optional
  `FAKE_RAILS_PORTAL_USERS` JSON adds multi-user admin/tester accounts with optional plane/merchant scope; `Config` implements redacted `Debug`. Production refuses `FAKE_RAILS_STORE=sqlite` (`CONFIG_ERROR`).
- New keys: `FAKE_RAILS_EXECUTION_PLANE`/`FAKE_RAILS_PLANE_NAMESPACE`,
  `FAKE_RAILS_STORE`/`FAKE_RAILS_DATABASE_URL`, `FAKE_RAILS_DB_POOL_SIZE`,
  `FAKE_RAILS_PG_WRITER_CONNECTIONS`/`_PG_WRITER_BATCH_MAX`, `FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH`,
  `FAKE_RAILS_REQUIRE_PROVIDER_AUTH`, `FAKE_RAILS_PROVIDER_API_KEY`/`_SECRET`,
  `FAKE_RAILS_ROTATION_OVERLAP_SECONDS`, `FAKE_RAILS_IDEMPOTENCY_TTL_SECONDS`,
  `FAKE_RAILS_TIMEZONE`, `FAKE_RAILS_TLS_*`, `METRICS_BIND`, `FAKE_RAILS_IN_MEMORY_TX`
  (refused in production and when PostgreSQL is selected).
- Public base URL, expected inbound URL and timezone are validated; trusted-proxy, CIDR allowlist
  and portal lockout/rate settings are unchanged from the earlier port. Deploy validation requires
  a dedicated Fake Rails PostgreSQL database/role/pool plus provider credentials/SSL in production.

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
  requires it in production; the portal keeps its own JWT. `/providers/{provider}/v1/*` is mounted
  as a provider-shaped alias of `/rails/{provider}` (same handlers, provider auth and plane
  resolution), canonical manifest paths are mounted as additive aliases where they differ from
  legacy paths, and handler-only generic operations (`GET /credential/check`, `POST
  /pre-initiate`, `POST /reversal[/:ref]`) answer without creating a transaction. Generated
  embedded manifest tables (`src/contracts.rs`/`contracts_data.rs`, emitted by
  `scripts/provider-contracts/runtime.ts`) drive endpoint/alias resolution, auth families and
  payloads (API_KEY, BASIC, PERMANENT_TOKEN, TOKEN_ENDPOINT, REQUEST_SIGNATURE incl. mTLS
  fallback, rotation overlap and revocation), request validation/error catalogue, canonical
  response fields, expected-status guarded transitions, statements and webhook signing.
  `resolve_runtime_endpoint` and `tests/provider_conformance.rs` (12 pass) prove every endpoint of
  all 20 manifests resolves and answers through `/providers/{provider}/v1/*` without
  unknown-route/gateway or 5xx. `/control/providers` plus `/control/providers/:code`,
  `.../openapi.json`, `.../asyncapi.json` and `.../docs` expose descriptor-derived contract views;
  `docs/providers/**` is regenerated by the same manifest generator.

### 2.4 Lifecycle, holds and statements

- `src/lifecycle.rs` is a central state-machine guard (`validate_operation`, `is_open_status`,
  `is_refundable_status`, `is_captured_status`, `refund_result_status`) shared by rail handlers
  and portal actions: duplicate confirmation/capture, cancelling a paid transaction, refunding a
  released/cancelled/terminal state or reopening terminal rows return `409 INVALID_STATE`.
  `refund_result_status` distinguishes `REFUNDED` from `PARTIALLY_REFUNDED`; transitions are
  atomic/canonical, OTP attempts have an expiry/cap, refunds/voids/capture/release/cancel and
  reversal/dispute states are enforced, and a negative or malformed amount cannot change a
  balance.
- Accounts/holds enforce hold state before capture (`CAPTURE_HOLD_NOT_ACTIVE` / `HOLD_NOT_CAPTURABLE`),
  carry `execution_plane` and `currency` through accounts/holds/movements/clearing and are seeded
  per plane; `capture_hold_conn`/`release_hold_conn` run inside transactions and update
  account/clearing balances atomically. A capture without an active held hold is refused and
  leaves the transaction unchanged. Statements filter by plane, include `PARTIALLY_REFUNDED`,
  use manifest negotiation (csv/json/xlsx with cursor/totals/checksum headers); CSV is RFC 4180
  and formula-prefix neutralised. The optional XLSX statement/format parser remains unavailable
  by documented decision.
- **Residual:** external official-provider sandbox certification is `BLOCKED_EXTERNAL` and full
  per-family core-to-provider live journeys remain unrecorded; direct non-HTTP callers do not use
  the HTTP idempotency cache; the SSE hub has no replay cursor.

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
reconciliation/examples/changelog, OpenAPI 3.1 and AsyncAPI 3.0, plus `INDEX.md`) and the embedded
Rust runtime descriptors (`scripts/provider-contracts/runtime.ts` → `src/contracts.rs` /
`contracts_data.rs`). The generator's `--check` gate verifies schema/reference integrity, 20-family
coverage against `RAIL_DESCRIPTORS` and `blueprints.json`, and output drift. `tests/provider_conformance.rs`
provides black-box HTTP coverage of every manifest endpoint, and `tests/postgres.rs` verifies the
dedicated PostgreSQL store end to end. Provider docs include Arabic overview/getting-started/authentication/errors for all 20 with English
portal chrome/glossary/learning content.

## 4. Contracts and invariants

1. Never touch the PostgreSQL gateway database; state stays in the Fake Rails store.
2. Production requires strong distinct secrets, provider auth and the control token; no weak or
   default credential starts.
3. Provider credentials are plane/merchant scoped and stored hashed; plaintext only on issue/rotate.
4. Shared container/lifecycle rules refuse duplicate/terminal transitions; hold capture requires
   a held amount; only transactional, canonical expected-status transitions are allowed.
5. URLs and bodies are redacted; callback targets are allow-listed; no raw secret is logged.
6. Mutable state is plane-namespaced; unknown explicit planes are rejected; a cross-plane inquiry
   cannot read the other plane's transaction.
7. PostgreSQL production deploy requires strong secrets, provider auth, control token and a
   dedicated database; replies are sent only after commit.

## 5. Verification and change history

- 2026-12-19 (round-4 remediation): provider APIs enforce credential `merchant_id` scope on transaction operations, statements and ledger exports; mTLS proxy client-certificate forwarding is gated on trusted proxies and caller cert headers are stripped; portal/hosted/simulate actions lock rows and CAS status (release_hold rejects non-HELD states); accounts/reserve/refund are currency-isolated with `CURRENCY_MISMATCH` on conflicting identifiers, clearing refuses mixed currencies, summaries group by currency, and statement/ledger exports filter by merchant scope; credential overlap grace requires an active same-plane child and explicit revocation ends grace while bootstrap credentials never resurrect on restart; webhooks resolve/pin public targets and reject non-public addresses; scenario/preset/account-seed caches read authoritative state per request; SSE is plane-scoped and refuses merchant-scoped streams; SSE/hosted/portal session revoke is plane-scoped; login lockout uses a transaction + advisory lock and prune honors the configured rate window.

- 2026-12-19 (round-4 follow-up): PostgreSQL schema v5 (`migrations/postgres/0005_credential_schemes.sql`) widens `fake_provider_credentials_scheme_check` to all normalized provider auth schemes (`API_KEY`, `BEARER`, `HMAC`, `PERMANENT_TOKEN`, `BASIC`, `TOKEN_ENDPOINT`, `REQUEST_SIGNATURE`, `MUTUAL_TLS`); signed GET/DELETE canonical payloads sign decoded query fields only (no synthetic method/path) and the provider verification fallback returns the query map; request-signature auth supports provider `secret_key_encoding` (`UTF8`/`HEX`/`BASE64`) and `output_encoding` (`HEX_LOWER`/`HEX_UPPER`/`BASE64`); deferred clearing-pool aggregate updates flush in deterministic `(gateway_code, rail_code, execution_plane, currency)` lock order so group-commit batches spanning multiple provider families no longer deadlock at COMMIT (verified by new real-PG concurrency test and mixed-provider soak pilot); `fake-rails-load` accepts `--phone-prefix` so mixed-provider runs can exercise Edfali (`098`) and Sadad (`091`) contracts.
- 2026-12-19 (round-4 follow-up 2): request-path blocking database closures (`db::read_async`, scenario lookup, statement/ledger pages and portal dispatch) now use `ntex::rt::spawn_blocking` (the bounded per-arbiter ntex thread pool) instead of `tokio::task::spawn_blocking`. Under a C=64 sustained soak the Tokio current-thread blocking pools had expanded to the 8×512 ceiling (4,129 total threads, ~4.6 GiB RSS) during a thread-spawn burst and briefly filled the bounded 4,096-job PostgreSQL writer queue (994 `503 DB_WRITER_BUSY` responses; no invariant mismatch or duplicate captures). With the bounded pool, threads stayed in a 108–127 band and peak RSS was ~302 MiB in the final fast run; a first retest still saw 503 backpressure until the benchmark server was given a local `204` webhook-inbound sink and the PostgreSQL benchmark cluster was tuned (`max_wal_size=8GB`/`checkpoint_timeout=15min`), after which the 31-min C=64 soak recorded zero errors and zero deadlocks. `fake-rails-load --prepare-accounts --initial-balance` pre-seeds worker accounts before load so long soaks do not exhaust the default 2,500 LYD balance / 5,000 LYD daily limit or mutate accounts mid-flight.

Tests live beside the modules (`provider_auth.rs`, `idempotency.rs`, `lifecycle.rs`, `plane.rs`,
`migrations.rs`, `sql_compat.rs`, `contracts.rs`, `redact.rs`, `statements.rs`, `config.rs`) and
in `tests/http.rs` (47 pass), `tests/postgres.rs` (13 real-PG pass), `tests/portal_postgres.rs` (1
pass), `tests/provider_conformance.rs` (12 pass), `tests/golden_prng.rs` and the lib suite (168
pass). `fake-rails-front/tests` has 26 unit tests across 3 files; mocked-API Playwright specs
(`tests/e2e/exhaustive/exhaustive-fake-rails-{portal,surface}.spec.ts`, 28 portal pass) and a
local live-backend smoke cover the rebuilt portal (revocable cookie/CSRF sessions, multi-user
roles, logout, durable lockout). Integrated verification (2026-12-17): workspace `cargo test`
green on fresh PostgreSQL 18 + Redis, format/clippy clean; no live multi-host deploy or automated
live-stack browser journey is recorded.

- 2026-12-17: provider authentication/credentials, persisted idempotency, `/providers/{provider}/v1/*` alias surface and descriptor-derived provider docs endpoints, plane namespace, versioned SQLite migrations,
  lifecycle state guard, production hardening without `allow_in_production`, field-aware body
  redaction, plane-scoped statements with RFC 4180/injection-safe CSV, portal credential/plane
  endpoints, hosted token single-use, and provider contract manifests + generated docs.
- 2026-12-17 (follow-up): canonical provider-contract path aliases and handler-only generic
  operations, `resolve_runtime_endpoint`, all-20-manifest HTTP conformance suite; Fake Rails portal
  live-backend smoke and shared `@pg/ui` `dc` re-export fix.
- 2026-12-18 (round-3 remediation): PostgreSQL schema v4 (`0003_refunds_and_mtls.sql`, `0004_portal_security_lifecycle.sql`) with durable refund records, per-credential mTLS certificate pinning, bounded writer queue/pool sizing and fresh authoritative credential lookups; portal/control idempotency moved after auth with actor/merchant/hosted-token scope; session revoke route; mid-flight reversal/dispute lifecycle with partial amounts; provider descriptor/docs alignment (rotation paths `/control/credentials*`, mTLS CA wording, dpay no SDK script, statement schedule truth, Arabic overview/getting-started/authentication/errors for all 20, runtime contract tables include capabilities/lifecycle/hosted/testing/examples).
- 2026-12-17 (audit closure): dedicated PostgreSQL 18 store (`sql_compat`, `migrations/postgres/0001_init.sql`,
  bounded writer/read pools with row locks, readiness/schema, 12 real-PG store tests + 1 portal/session PG test), generated manifest runtime contract
  tables (auth/validation/atomic transitions/OTP/hold/statements/webhook signing/idempotency),
  cross-plane inquiry fallback removed, capture requires active hold, portal statement parity
  (window/amount/filter/download), Fake Rails portal 26 unit tests / 28 mocked Playwright pass;
  residuals: multi-instance HA claims/restart recovery, live multi-host deploy, XLSX parsing,
  portal row-level merchant-scope/session pruning, SSE replay and live browser certification (BLOCKED_EXTERNAL).
- 2026-12-05: idle auto-approval CPU fix (partial index, no full scan when no async delay).
- 2026-11-13/14: Fake Rails v2 accounts/holds/clearing/statements and Sandbox Studio controls.

## Fake Rails Protocol Matrix

> Status: `partial` · Last verified: 2026-12-18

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

`scripts/provider-contracts/runtime.ts` emits embedded Rust tables (`src/contracts.rs` +
`contracts_data.rs`) consumed by the Fake Rails HTTP runtime: descriptor/alias endpoint
resolution, auth profile selection and validation, request validation and error catalogue,
canonical response fields, expected-status guarded transitions, amount/currency profiles,
statement contracts and webhook signing/retry/correlation profiles. The tables are generated at
build time and fail closed on unknown provider/endpoint/auth descriptors. `/providers/{provider}/v1/*`
is mounted as a provider-shaped alias of the rail handlers; `/control/providers` plus
`/control/providers/:code[/openapi.json|asyncapi.json|docs]` expose descriptor-derived views (the
generated AsyncAPI 3.0/OpenAPI 3.1 files under `docs/providers/` remain the canonical published
specs). `tests/provider_conformance.rs` (12 pass) loads all 20 manifests, resolves every endpoint
to a mounted handler (including canonical endpoint aliases and generic `/credential/check`,
`/pre-initiate`, `/reversal[/:ref]` operations) and calls every endpoint through
`/providers/{provider}/v1/*` plus all runtime gateway/alias health probes, asserting no
unknown-route/gateway and no 5xx. `tests/postgres.rs` (13 pass) and `tests/portal_postgres.rs` (1 pass) verify the dedicated
PostgreSQL store, atomic/transactional lifecycle transitions and revocable portal sessions end to end.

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
  amounts are normalised from the manifest amount/currency profile (Moamalat integer dirhams;
  three-decimal for `ly_pay`/`neompay`; default two-decimal wire); negative/malformed/zero-scale
  violations are rejected, the customer is masked, a step event is recorded, SSE broadcasts, and
  deterministic chaos is applied.
- `POST`/`PATCH`/`PUT`/`DELETE` requests carrying `Idempotency-Key` on `/rails/*`, `/providers/*`, `/portal-api/*` and `/control/*` go through the persisted idempotency wrapper (`src/idempotency.rs`): canonical path/fingerprint/content-type matching, duplicate matching requests replay the stored 2xx response with `Idempotent-Replayed`, a different body with the same key returns `409 IDEMPOTENCY_KEY_CONFLICT`, and a concurrent in-flight duplicate returns `409 IDEMPOTENCY_IN_PROGRESS` (default 24 h TTL; expired keys are discarded; failed/aborted responses release the key/stale claim recovery).
- The lifecycle guard (`src/lifecycle.rs`) validates state transitions before mutations;
  `capture`, `void`, `refund` (full/partial status calculation), `cancel`, `confirm` and inquiry
  handlers exist. Capture requires an active `HELD` hold (`CAPTURE_HOLD_NOT_ACTIVE` otherwise) and
  updates account/clearing balances atomically in one transaction; OTP has attempt cap/expiry,
  partial capture/accumulated clearing, reversal/dispute states and expected-status guarded
  atomic transitions are implemented. Statements negotiate CSV/JSON/XLSX with cursor/totals/
  checksum headers, filter by plane/merchant/currency and use RFC 4180/injection-safe CSV;
  reference XLSX statement parsing remains unavailable.
- Inbound webhook verification uses manifest auth/channel profiles; outbound webhook signing
  uses the generated manifest profiles with derived per-credential HMAC secrets or the active runtime RSA key (persistent path in deployments) (`dpay`, `mypay`, `ly_pay`, `plutu`, `moamalat`, `mpgs`,
  RSA `evo_pay` and the default `X-Fake-Rails-Signature`), header/canonicalisation/timestamp
  profiles, claim-before-send, `sent_at` only on SENT, retries/backoff, events and path tokens.

### 3.3 Known protocol limitations

See the frontmatter gaps: runtime descriptors are generated into embedded Rust at build time
(regenerating the tables is required for manifest changes); external official-provider
certification is `BLOCKED_EXTERNAL`; live-stack E2E/browser journeys are unrecorded; optional
XLSX statement parsing is unavailable by decision (admin statement-source UI/API reject it). The
black-box conformance suite covers every manifest endpoint's routing/auth/availability and
controlled tests cover lifecycle/accounting/partial reversals/disputes, while live
official-provider endpoints cannot be exercised here.

## 4. Verification and change history

- `bun scripts/provider-contracts/build.ts --check` (20 manifests, 321 generated files including four Arabic manuals per provider);
  `tests/unit/provider-contracts.test.ts` (manifest schema, internal references, 20-descriptor
  coverage, blueprint coverage, generated docs/OpenAPI/AsyncAPI drift).
- `backend-rs/bins/fake-rails-rs/tests/http.rs` (47), `tests/postgres.rs` (13 real-PG), `tests/portal_postgres.rs` (1),
  `tests/provider_conformance.rs` (12), `tests/golden_prng.rs` and inline module tests cover rail
  routing, all-20-manifest endpoint resolution/HTTP availability, PostgreSQL persistence,
  accounts/holds/refunds/clearing/reversal/dispute, statements, provider auth/lifecycle,
  idempotency and redaction. Integrated audit-closure workspace verification (2026-12-17):
  `cargo test --workspace` green on fresh PostgreSQL 18 + Redis, fmt/clippy clean.

- 2026-12-17: 20 provider contract manifests, schema, generator, generated docs/OpenAPI 3.1/
  AsyncAPI 3.0; provider auth/plane namespace/lifecycle guard/capture-void paths/statements
  hardening and field-aware body redaction.
- 2026-12-17 (follow-up): canonical manifest endpoint aliases, handler-only generic operations and
  all-20-manifest black-box HTTP conformance (`tests/provider_conformance.rs`).
- 2026-12-17 (audit closure): manifest-driven embedded runtime contract tables
  (`contracts.rs`/`contracts_data.rs` via `runtime.ts`) driving auth families, validation/errors,
  canonical responses, atomic transitions, OTP/hold/reversal/clearing states, idempotency,
  statements and webhook signing (incl. RSA `evo_pay`); dedicated PostgreSQL store tests; portal
  statement parity; docs/fixture regeneration and provider conformance 11 pass. Residuals:
  XLSX parsing unavailable, external official-provider certification `BLOCKED_EXTERNAL`, no live
  browser/live-stack journey.
- 2026-11-13/14: stateful accounts/holds/clearing/clearing statements and Sandbox Studio support.

## Fake Rails Chaos Engine and Tester Portal

> Status: `partial` · Last verified: 2026-12-19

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

## Core Integration and Deployment

> Status: `partial` · Last verified: 2026-12-20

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
  `adjustmentId` and state-derived idempotency key (`pg-guard` resolver contract tests pin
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
  - rewrites emulated gateway base URLs to `${FAKE_RAILS_PUBLIC_BASE_URL}/providers/<gateway>/v1` (fixture placeholders are replaced) and
    unions allowed hosts (`FAKE_RAILS_ALLOWED_HOSTS`, loopback); widgets point at the browser-facing
    Fake Rails base;
  - reuses an unchanged fixture revision/hash without churn, preserves operator-edited rows and
    official integrations, and skips/reports collisions where an official provider owns the code;
  - issues independent provider credentials through the Fake Rails control API (body
    `executionPlane`/`plane` plus `x-pg-plane` header), verifies them against the credential-check
    contract with `x-pg-plane` and the internal CA for HTTPS, seals them in the Vault
    (`credential-set` key) and stores them as `VERIFIED` credential sets. No credential or config
    is derived from or rewritten by `FAKE_RAILS_SEEDER_TOKEN`.
  The command refuses a Live database and uses the seeder token read from the core process
  environment (not CLI flags).
- `core-rs seed testing-live-providers` (visible alias `seed testing-live-emulators`) runs the
  same 20-family bootstrap against the LIVE database of an attested non-production testing server
  only. It requires `CoreConfig::runtime_policy_context` with a valid signed testing-server
  attestation, `EXECUTION_PLANE=LIVE`, `system_execution_plane.plane='LIVE'` with
  `allow_fake_rails=true`, optional `TESTING_LIVE_DB_NAME` equality and an allowed emulated
  provider class; child rows use `env='LIVE'` / `execution_plane='LIVE'`, audit action
  `TESTING_LIVE_EMULATOR_PROVIDERS_PROVISIONED` (entity `TESTING_LIVE_EMULATOR_PROVIDERS`) and
  preserve idempotency/collision behavior. Production is refused before DB mutation
  (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`); missing/invalid attestation fails
  `TESTING_LIVE_EMULATOR_ATTESTATION_REQUIRED`. Deploy opt-in is explicit:
  `SEED_TESTING_LIVE_EMULATORS=true` (`seed.testing_live_emulators`) or
  `pgctl up --with-testing-live-emulator`; validation refuses production and requires a testing
  server (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`,
  `TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`).
- On a normal Live database, `seed base` seeds no provider rows; operators create official
  production integrations (and, on an attested testing server, optional emulated Live integrations
  through the explicit bootstrap or normal admin integration flow) with their own base URLs,
  credentials and routes. On a Sandbox database, official sandbox integrations are configured the
  same normal way; they are never seeded from Live.
- **Fake Rails control/seeder plane scoping:** credential issue/verify, `seeder-handshake` and
  `bulk-seed` resolve the explicit target plane (query/header/body; never a silent cross-plane
  fallback). The handshake returns `executionPlane` and counts `fake_transactions WHERE
  execution_plane = ?`; bulk seed stores transactions/events under the resolved plane.
- **Deploy wiring:** `pgctl up` Stage 12 migrates/bases; Stage 13 sets up Nginx/Fake Rails public
  and control endpoints; Stage 13a runs `seed sandbox-providers` on Sandbox; Stage 13b runs
  `seed testing-live-providers` on Live when enabled; Stage 13c runs `seed synthetic`; Stage 13d
  runs UAT Studio. Both local launchers create/migrate the Fake Rails PostgreSQL store and seed
  Sandbox; a live multi-host deploy remains unrecorded.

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
`gateway_contract` (12) and step tests, `pg-guard::resolver_contract`, `core-rs`/`pg-workers`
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

- 2026-12-20 (testing-live emulator & synthetic seed): added plane-neutral emulated provider bootstrap (`seed testing-live-providers` alias `testing-live-emulators`) for attested non-production testing-server Live databases, explicit deploy flag/CLI opt-in `SEED_TESTING_LIVE_EMULATORS`/`--with-testing-live-emulator`, plane-scoped Fake Rails credential issue/verify/handshake/bulk-seed (`x-pg-plane`, per-plane handshake count and `executionPlane`), HTTP/internal-CA HTTPS synthetic sync, and egress extra-header propagation to token endpoints/gateway requests for emulated providers. Verified `seed_sandbox_providers_db` (Live + Sandbox 20-family/idempotency/guards), `fake-rails-rs` handshake/bulk-seed plane tests, `pg-deploy-config` 123, `pgctl` 553, `core-rs synthetic_seed` 116 + DB fixture and `pg-egress`/`pg-flow-engine` emulated-plane tests.
