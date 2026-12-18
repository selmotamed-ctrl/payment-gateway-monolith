---
id: fake-rails.protocol
title: Fake Rails Protocol Matrix
status: partial
confidence: high
last_verified: 2026-12-18
verified_against: round3-remediation-2026-12-18
code:
  - backend-rs/bins/fake-rails-rs/src/rails.rs
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/money.rs
  - backend-rs/bins/fake-rails-rs/src/webhook.rs
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - backend-rs/bins/fake-rails-rs/src/contracts_data.rs
  - backend-rs/bins/fake-rails-rs/src/sql_compat.rs
  - provider-contracts/**
  - scripts/provider-contracts/build.ts
  - scripts/provider-contracts/runtime.ts
  - docs/providers/**
design_sources:
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#4-comprehensive-multi-rail-protocol-emulation-all-20-gateways-9-modes
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#4-1-complete-endpoint-protocol-map-in-fake-rails-back
tests:
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - backend-rs/bins/fake-rails-rs/src/rails.rs
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - tests/unit/provider-contracts.test.ts
gaps:
  - Manifests are compiled into embedded Rust runtime tables by `scripts/provider-contracts/runtime.ts` (`contracts.rs`/`contracts_data.rs`) rather than read from files at startup; a manifest edit requires regenerating the runtime tables and rerunning `scripts/provider-contracts/build.ts --check`. Tests cover routing, auth families, request validation/error catalogue, canonical responses, expected-status atomic transitions, OTP/hold/partial capture/clearing/reversal/dispute states, idempotency, statements (csv/json/xlsx) and webhook signing profiles (incl. RSA `evo_pay`).
  - `tests/provider_conformance.rs` (12 pass) executes every endpoint of all 20 manifests through `/providers/{provider}/v1/*` plus gateway/alias health probes; runtime signing uses derived per-credential HMAC secrets and runtime RSA public/private keys (`webhookSecret`/`webhookPublicKey` in issue/rotate responses), null-field/UTF-16 canonicalization matches core, and the fixture revision is `2026-12-17.2`. It proves resolution/availability/handler mapping, while external official-provider certification is `BLOCKED_EXTERNAL` (no external credentials/hosts) and live-stack E2E/browser journeys are unrecorded.
  - The optional XLSX statement/format parser remains unavailable by documented decision; CSV/MT940/CAMT.053 parsing is strict and statement generation supports CSV/JSON/XLSX negotiation with cursor/totals/checksum headers.
  - Provider contract docs include generated Arabic overview, quick-start, authentication and errors for all 20 providers; endpoint/lifecycle/webhook/reconciliation/examples manuals remain English.
---

# Fake Rails Protocol Matrix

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
unknown-route/gateway and no 5xx. `tests/postgres.rs` (12 pass) and `tests/portal_postgres.rs` (1 pass) verify the dedicated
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
- `backend-rs/bins/fake-rails-rs/tests/http.rs` (47), `tests/postgres.rs` (12 real-PG), `tests/portal_postgres.rs` (1),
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
