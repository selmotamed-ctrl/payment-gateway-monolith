---
id: fake-rails.protocol
title: Fake Rails Protocol Matrix
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/bins/fake-rails-rs/src/rails.rs
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/money.rs
  - backend-rs/bins/fake-rails-rs/src/webhook.rs
  - provider-contracts/**
  - scripts/provider-contracts/build.ts
  - docs/providers/**
design_sources:
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#4-comprehensive-multi-rail-protocol-emulation-all-20-gateways-9-modes
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#4-1-complete-endpoint-protocol-map-in-fake-rails-back
tests:
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - backend-rs/bins/fake-rails-rs/src/rails.rs
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - tests/unit/provider-contracts.test.ts
gaps:
  - The runtime route table (`RAIL_DESCRIPTORS`/`RAIL_ROUTES` in `chaos.rs`/`rails.rs`) is still hand-maintained; it is checked for coverage/consistency by the provider-contract tooling and now by the black-box `tests/provider_conformance.rs` (all 20 manifests resolve to mounted routes and answer through `/providers/{provider}/v1/*` without unknown-route/gateway or 5xx), but routes/responses/validators are not generated from the manifests and per-provider business-outcome/currency/amount-scale conformance remains incomplete.
  - `/providers/{provider}/v1/*` is mounted as a provider-shaped alias of `/rails/{provider}` (same handlers/auth/plane); it is not a separately generated router.
  - The central lifecycle guard and capture/void handlers exist, but per-provider capabilities/operations are not verified end to end: void/partial refund/capture/settlement coverage varies by rail; the conformance suite proves endpoint routing/availability and handler mapping, not full business outcomes per provider.
  - Currency columns exist for accounts/statements, but defaults and statement output remain LYD-centric; multi-currency provider/account support and mixed-currency tests are incomplete.
  - Amount scales are still rule-driven in `money.rs`/`rails.rs` rather than driven by manifest `amount.currencyProfile`; invalid wire scales are not universally rejected.
  - Provider contracts are English-only generated docs; Arabic getting-started summaries are not generated.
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
