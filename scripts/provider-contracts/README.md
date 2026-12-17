# Provider contract tooling

`provider-contracts/<provider>/v1/manifest.json` is the source of truth for every emulated provider family. This folder validates those manifests, proves coverage against the Fake Rails runtime descriptors and production blueprints, and generates:

- `docs/providers/INDEX.md`
- `docs/providers/<provider>/v1/{README,authentication,endpoints,lifecycle,webhooks,errors,testing,reconciliation,examples,changelog}.md`
- `docs/providers/<provider>/v1/{openapi,asyncapi}.json`

## Commands

```bash
# Validate manifests, regenerate all docs (write mode)
bun scripts/provider-contracts/build.ts

# Validate manifests and fail on any drift or missing/stale generated file
bun scripts/provider-contracts/build.ts --check
```

No npm dependencies are required beyond Bun. The script also runs as part of `tests/unit/provider-contracts.test.ts` (the Vitest unit suite).

## What validation checks

- JSON manifest schema (`scripts/provider-contracts/validate.ts`, mirrored by `provider-contracts/schema/provider-manifest.schema.json`)
- Internal reference integrity: operation ↔ endpoint IDs, endpoint auth profile IDs, example → endpoint/status/method, statement endpoint, lifecycle states/transitions/wire map
- Required operation coverage: `credential_check`, `pre_initiate`, `initiate`, `submit`, `verify`, `cancel`, `void`, `capture`, `refund_full`, `refund_partial`, `reversal`, `settlement`
- Runtime descriptor coverage: every `RAIL_DESCRIPTORS` entry in `backend-rs/bins/fake-rails-rs/src/chaos.rs` maps to exactly one manifest (gateway code, rail code, aliases, collection modes, OTP metadata)
- Production blueprint coverage: every gateway in `backend-rs/bins/core-rs/src/seed/data/blueprints.json` maps to a manifest with matching blueprint key, rail code, kind, operator and collection modes
- Generated output drift under `docs/providers/**` (missing, stale or unexpected files)

## Manifest layout

```text
provider-contracts/
  README.md
  schema/provider-manifest.schema.json
  <provider>/v1/manifest.json   # e.g. edfali, sadab, cbl_lypay, ..., neompay
```

Manifests describe: provider identity (code/family/gateway/rail/aliases/EN+AR display names), capabilities and collection modes, the 12 required operations, auth profiles (API key, bearer/permanent token, token endpoint, request signature, mutual TLS, Basic), endpoints with request/response fields/examples/status maps/error maps/legacy compatibility routes, amount/currency/reference profile, lifecycle FSM and wire status mapping, webhook envelope/signing/correlation/events/retry/ack, hosted/redirect/embedded/QR/deep-link/push/pay-code/SDK behavior, test accounts/personas, scenario presets, magic inputs, chaos modes, examples, reconciliation/statement contract, error catalogue and changelog.

## Editing rules

1. Edit manifests (or the shared generator code), never hand-edit files under `docs/providers/` or `docs/providers/INDEX.md`.
2. Released contract files are immutable snapshots for a version: a breaking change requires a new `provider-contracts/<provider>/vN/manifest.json` directory, and a new changelog entry. Existing `v1` files and generated docs must stay reproducible from their manifests.
3. Whenever a runtime descriptor or production blueprint changes, run `bun scripts/provider-contracts/build.ts --check`; coverage failures are intentional and must be resolved by updating the manifest(s) and regenerating docs.
4. Keep manifest JSON deterministic and dependency-free (no timestamps, random ids, or machine-specific paths).
