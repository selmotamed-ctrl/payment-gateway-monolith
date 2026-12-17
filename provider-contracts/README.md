# Provider contracts

Versioned, machine-readable provider manifests for every emulator provider/descriptor family supported by Fake Rails (`backend-rs/bins/fake-rails-rs`). Each manifest is the single source of truth for the provider's emulated API, core emulator fixtures, generated manuals and contract tests.

## Layout

```text
provider-contracts/
├── README.md
├── schema/provider-manifest.schema.json
├── edfali/v1/manifest.json
├── sadad/v1/manifest.json
├── ... (20 provider families)
└── neompay/v1/manifest.json
```

Each provider directory is named after its canonical gateway code (`provider.code`) and contains one immutable contract version (`v1`) for now. A breaking contract change adds `v2/` and a changelog entry in the new manifest; released `vN` files are not rewritten. The source manifests are JSON (no YAML parser dependency), validated by `scripts/provider-contracts/validate.ts` and documented by `provider-manifest.schema.json`.

## Versioned families covered

All 20 descriptor families in `backend-rs/bins/fake-rails-rs/src/chaos.rs` (`RAIL_DESCRIPTORS`, used by `rails.rs`) plus every gateway in `backend-rs/bins/core-rs/src/seed/data/blueprints.json` are covered:

`edfali`, `sadad`, `mobicash`, `moamalat`, `cbl_lypay`, `onepay`, `tlync`, `mypay`, `dpay`, `plutu`, `yussor`, `sahara`, `masrefy`, `hawelli`, `gpay_libya`, `numo_pay`, `libyana`, `mpgs`, `evo_pay`, `neompay`.

The mapping between a manifest directory code and its runtime descriptor is explicit in `provider.code`, `provider.gatewayCodes`, `provider.railCode` and `provider.aliases`. Where the Fake Rails route table and the production blueprints historically disagreed, the manifest keeps both surfaces: canonical provider paths follow the blueprints and `legacyPaths` lists the current emulator compatibility route (for example `mobicash` `POST /payment` with legacy `POST /open` and `POST /qr`).

## Manifest fields

| Field | Contents |
| :--- | :--- |
| `schemaVersion`, `contractVersion` | Manifest schema (`1.0`) and released contract version (`v1`). |
| `provider` | `code`, `family`, `gatewayCodes`, `railCode`, `aliases`, `displayName` (`en`/`ar`), `operator`, `country`, `kind`, `status`, `description`, blueprint links, base paths and runtime descriptor metadata (`defaultOtp`, `otpLength`, collection modes). |
| `capabilities` | `collectionModes`, human/customer mode details, the 12 required operation boolean flags and feature flags (partial refund, void, capture, webhooks, idempotency, hosted/QR/SDK etc.). |
| `operations` | One entry for every required operation (`credential_check`, `pre_initiate`, `initiate`, `submit`, `verify`, `cancel`, `void`, `capture`, `refund_full`, `refund_partial`, `reversal`, `settlement`) with phase, support flag, mode, description and mapped endpoints. |
| `auth` | Auth `profiles` (API key, permanent bearer token, OAuth token endpoint, request signature, Basic, mutual TLS), credential fields/headers/token endpoint/signature/mTLS details/rotation, plus inbound verification summary. |
| `endpoints` | Method, path, legacy paths, phase, operation, sub-mode, content types, auth profile, idempotency contract, request fields/schema example, response status/content type/fields/example, wire→canonical `statusMap` and `errorMap`. |
| `amount` | `currencyProfile` (default `LYD`, supported currencies, scale/precision/rounding/wire format, ledger decimal places, min/max, conversion examples, validation) and `referenceFormat`. |
| `lifecycle` | Canonical FSM `states`, `initialState`, `terminalStates`, `transitions`, `wireStatuses` map, provider `statusMappings`, `holds` and `refunds` semantics. |
| `webhooks` | Envelope, signing profile (algorithm, canonicalization, encodings, headers, tolerance, steps), correlation/dedupe, event catalogue, retry policy, acknowledgement and confirmation channels. |
| `hosted` | Hosted checkout, redirect, embedded, QR, deep link, push approval, pay code and SDK/script behavior. |
| `testing` | Five seeded test personas with identifiers/balances/limits/status/faults, account conventions, scenario presets, magic inputs and the ten chaos modes. |
| `examples` | Request/response examples for initiate, submit, verify, refund and a signed `payment.paid` webhook. |
| `reconciliation` | Statement endpoint/formats/columns/settled statuses/CSV contract/pagination/artifact metadata and clearing/settlement rules. |
| `errors` | Error envelope description and the stable error catalogue used by endpoint error maps. |
| `changelog` | Released version history with date, breaking flag and changes. |

## Generated outputs

Never edit `docs/providers/**` by hand. Generate from the manifests:

```bash
bun scripts/provider-contracts/build.ts          # validate + write docs/providers/**
bun scripts/provider-contracts/build.ts --check  # validate + fail on manifest or output drift
```

For every provider code, the generator emits to `docs/providers/<code>/v1/`:

- `README.md`, `authentication.md`, `endpoints.md`, `lifecycle.md`, `webhooks.md`, `errors.md`, `testing.md`, `reconciliation.md`, `examples.md`, `changelog.md`
- `openapi.json` (OpenAPI 3.1.0)
- `asyncapi.json` (AsyncAPI 3.0.0)

and writes the cross-provider index at `docs/providers/INDEX.md`. All output is deterministic (JSON plus sorted indexes, no timestamps or machine-specific paths).

## Coverage gates

`bun scripts/provider-contracts/build.ts --check` (also exercised by `tests/unit/provider-contracts.test.ts`) fails when:

1. a manifest is malformed or internally inconsistent (operation↔endpoint references, auth profile ids, examples, status maps, lifecycle states, statement endpoint, etc.);
2. a Fake Rails `RAIL_DESCRIPTORS` family lacks a manifest, or a manifest's rail code/aliases/collection modes/OTP metadata disagree with the descriptor;
3. a production blueprint gateway lacks a manifest, or its blueprint key, rail code, kind, operator or collection modes disagree with `blueprints.json`;
4. any generated doc/OpenAPI/AsyncAPI/INDEX file is missing, stale or unexpected.

## Runtime integration (for implementers)

- `fake-rails-rs` can load these manifests directly (`provider-contracts/<code>/v1/manifest.json`) to derive route tables, validators, auth checks, FSM transitions, status/error maps, webhook signing and statement contracts.
- `core-rs` sandbox-provider seeding can generate emulator fixtures/providers from the same manifests without reading live blueprint rows.
- Admin/AI integration tooling can consume `docs/providers/<code>/v1/openapi.json` and `asyncapi.json` as provider documentation; the docs are versioned and checked for drift in CI-style gates.
- Provider manifests describe the **provider API contract**; the Fake Rails control plane (`/control/v1/*`) and tester portal remain separate privileged surfaces and are not part of the public provider contract.
