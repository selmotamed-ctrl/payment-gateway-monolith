# Parity tracker

Status legend: `live-rs` (route/worker served by Rust **in a deployed release**, none yet),
`ported` (mounted and covered by the Rust tests, not yet proven live), `partial` (port compiled and
tested, not all of the TS surface mounted or wired), `scaffold` (binary or crate exists, route
returns 501), `todo`. Track P requires `live-rs` before cutover; a route may only leave `scaffold`
with golden vectors or replay parity (chapter 8).

## Servers

| Component | Rust binary | Status | Notes |
| :--- | :--- | :--- | :--- |
| core | `core-rs` | **partial / ported read surface** | 611/611 unique core inventory routes mounted (all GETs, all 223 POST / 28 PATCH / 24 PUT / 12 DELETE); checkout money path, governance approvals, merchant/admin/sandbox writes and report studio writes (verify/preview/save/publish/chrome/execute) wired. The generated per-route ledger `tools/parity/PARITY.md` reports 1,154 `ported`, 0 `deferred`, 0 `todo` and 0 `live-rs` until a Rust deployment proves the route live (the 2026-12-01 live-shadow run served 32/32 requests on the release binaries, but the ledger keeps `ported` until a cutover); the only report-engine 501 is the TS-parity `SERVER_PDF_NOT_CONFIGURED` request mode. `routes-policy.json` is the mounted contract. |
| admin edge | `admin-edge` | **ported** | 419/419 inventory routes + sandbox catch-all, contract translation, limiters/uploads/LAN guard; 102 tests |
| merchant edge | `merchant-edge` | **ported** | 106/106 routes, contract translation, sandbox mirror, uploads/limits; 153 tests |
| checkout edge | `checkout-edge` | **ported** | 19/19 routes, mTLS pool, raw inbound gzip/deflate/zstd/br, SSE, sandbox inspector; 179 tests |
| fake rails | `fake-rails-rs` | **ported** | SQLite + WAL, 20 rails, chaos, portal/JWT/SSE, accounts/clearing/statements, SDK/hosted, seeder, control, CIDR/webhook allowlists, HTTPS webhooks, RSA-SHA256 signing, numeric XLSX amounts; 86 tests |
| object storage daemon | `object-storage-daemon-rs` | **ported** | all six `/v1/*` routes, `fsck`; P1-T03; real internal-CA mTLS verified; `pgctl provision --target object-storage` ships it through the D5 executor |
| backup daemon | `backup-daemon-rs` | **ported** | mTLS control/WAL planes, queue/idempotency/scheduler/catalog/PGBKv2, pg-native full/delta/WAL, S3 + SSH/rclone repositories, continuous `pg_receivewal`, object-storage backup/KEK escrow/drill decryption, restore drills; 275 tests + live PG18 PITR lab |
| deploy engine | `pgctl` | partial | D0-D6 tooling: config/plan/release/SSH/install/route table/workers push/rollback/watch, PKI, storage provisioners, provisioner execution, nftables, secrets store/rotation, per-role TLS/HBA, `local status|smoke`, `lab`, `stress` and `cutover plan|preflight|status|apply|rollback`; a live cutover and the multi-host lab run remain |

## Libraries

| TS source | Rust crate | Status |
| :--- | :--- | :--- |
| `lib/env/index.ts`, daemon configs | `pg-config` | live |
| Prisma Decimal / JSON dates / ids | `pg-types` | live |
| `engine/crypto/Vault.ts`, `CryptoEngine.ts`, webhooks | `pg-crypto` | live |
| `lib/error`, request id, security headers, limits, policies, limiter | `pg-http` | live |
| `core-back/index.ts` mTLS, `mtlsGuard.ts` | `pg-mtls` | live |
| `lib/storageEngine` URL/leader/SQLSTATE, migrator | `pg-db` | live (DB calls P3.2+) |
| `lib/storageEngine/blobStore`, object-storage SDK | `pg-objstore` | live (FS + remote + pgos1) |
| `engine/workers/*` runtime + 28 workers | `pg-workers` | live (28/28: 17 base, 6 compliance and 5 lifecycle; credential verifier, credential-aware route probe and the backup/object-storage/communication/certificate/KYB-backlog monitor adapters are wired) |
| `engine/ledger/LedgerPoster.ts`, shard writer, repair | `pg-ledger` | live (posting/locks/sequences/reads/repair; 36 unit + 15 live tests) |
| `engine/flow/**`, transforms, runtime | `pg-flow-engine` | live (pure engine + DB/egress/ledger adapters; 157 tests) |
| `engine/apiConsumer/**`, webhook egress | `pg-egress` | live (102 tests, pinned DNS/mTLS/token cache/multipart) |
| `engine/guards/**` | `pg-guard` | live (22-stage guard transaction, screening/AML/velocity/form, 69 tests) |
| `engine/governance/**` | `pg-gov-exec` | live (commerce, finance, AML rule/case/screening, reporting, filing, storage-hold and gateway subject families execute; `PLATFORM_SETTING` is intentionally non-executable like TS) |
| auth / flow / ledger / gov / comms / recon / academy domain rules | `pg-domain-*` | live |
| report engine / compliance / office / search | `pg-report-engine`, `pg-compliance`, `pg-office`, `pg-search` | live libraries; report read-only executor + compiler + transforms live; all 21 global-search providers implemented |
| deploy config / plan | `pg-deploy-config`, `pg-deploy-plan` | live libraries (provisioner plans + D5 execution; all `deploy.env.example` keys typed) |

## Core route coverage

| Area | Mounted | Notes |
| :--- | ---: | :--- |
| Merchant (GET + writes) | 98 | auth, onboarding, wallets, links, cash-outs, disputes, tokens, users, credential sets, POS + SSE, webhooks, report studio |
| Checkout (GET + writes) | 18 | pay summary/logs/status, return GET/POST, initiate/confirm/resend/cancel/client-event, inbound callbacks, sandbox inspector/writes |
| Admin read surface | 323 | commerce, ledger, operations, AML, system, gateways, merchant 360, extras, report engine, academy, search |
| Admin write surface | 171 | commerce/finance/AML/catalog/ops/settings/system/backups/object-storage/academy + approvals |
| Sandbox | 67 | 37 GETs + 30 writes |

## Deferred authoring legs (explicit 501s, never faked)

The generated per-route ledger (`tools/parity/PARITY.md`) is the source of truth. The only
mounted route mode that answers `501` today is:

- `SERVER_PDF` is a request mode, not a route: report execution answers the TS-parity
  `501 SERVER_PDF_NOT_CONFIGURED`; the report/Studio routes themselves are ported and execute with
  `CLIENT_PAGED_VECTOR`.

The report engine now includes the host chrome resolver, asset ZIP bundles, the admin/merchant
transcripts, mock preview, migration prompts, the read-only executor, execution audit, the gateway
AI transcript/spec verify/import routes and the derived `PAYMENT_ATTEMPT`/`AML_CASE`/
`REGULATORY_REPORT` report-context samples (the obsolete `REPORT_CONTEXT_BUILDER_NOT_PORTED`
answer was removed). Regulatory XSD/XLSX/DOCX authoring and output routes are mounted and marked
`ported` in the generated ledger; their remaining parity work is tracked in `DEVIATIONS.md`, not as
an unported 501.

## Byte-level vectors

| Area | Vector file | Status |
| :--- | :--- | :--- |
| FNV-1a UTF-16 / shards | `tests/golden-vectors/fnv-shares.json` | 20 cases pass (`crates/pg-crypto/tests/golden_fnv.rs`) |
| Vault seal/open/sign | `tests/golden-vectors/vault.json` | 15 cases pass, TS payloads opened by Rust (`golden_vault.rs`) |
| Standard Webhooks | `tests/golden-vectors/webhooks.json` | 6 cases pass (`golden_webhooks.rs`) |
| CryptoEngine canonicalisation | `tests/golden-vectors/canonical.json` | 17 cases pass incl. JS integer-key order (`golden_canonical.rs`) |
| decimal.js / Money4 / rounding | `tests/golden-vectors/money-decimal.json` | 62 cases pass (`crates/pg-types/tests/golden_money.rs`) |
| JS object key order | `tests/golden-vectors/js-key-order.json` | 10 cases pass (`golden_json_order.rs`) |
| `toISOString()` dates | `tests/golden-vectors/js-dates.json` | 13 cases (JS max date is outside chrono) (`golden_dates.rs`) |
| pgos1 | `tests/golden-vectors/pgos1.json` | 5 TS streams decrypted by Rust, framing verified (`crates/pg-objstore/tests/golden_pgos1.rs`) |
| Route / error / env inventory | `tests/golden-vectors/route-inventory/*.json` | 611 core + 544 edge routes, 605 error groups, 8 env schemas; `--check` gate; `bins/core-rs/tests/inventory_parity.rs` proves no mounted route is invented |

Additional cross-implementation vectors generated by `tools/golden/` (27 files, 1,523 cases in
total; the original eight are byte-identical to their previous contents):

| Vector | Cases | Rust consumer |
| :--- | ---: | :--- |
| `session-jwt.json` | 10 | `pg-domain-auth/tests/golden_session_jwt.rs` |
| `api-token.json` | 33 | `pg-domain-auth/tests/golden_api_token.rs` |
| `mfa.json` | 20 | `pg-domain-auth/tests/golden_mfa.rs` |
| `bcrypt.json` | 14 | binary-only (`core-rs`); vector is the reference |
| `audit-hash.json` | 19 | `pg-workers/tests/golden_audit_hash.rs` |
| `transforms.json` | 46 | `pg-flow-engine/tests/golden_transforms.rs` |
| `report-transforms.json` | 11 | `pg-report-engine/tests/golden_report_transforms.rs` |
| `cursor.json` | 15 | `pg-db/tests/golden_cursor.rs` |
| `screening.json` | 860 | `pg-guard/tests/golden_screening.rs` |
| `templates.json` | 23 | `pg-domain-comms/tests/golden_templates.rs` |
| `spec-importer-schema.json` | 1 | `pg-spec-importer/tests/golden_spec_schema.rs` |
| `pgbkv2.json` | 4 | `pg-crypto/tests/golden_pgbkv2.rs` |
| `redis-messages.json` | 9 | `pg-redis/tests/golden_redis_messages.rs` |
| `content-disposition.json` | 20 | `pg-office/tests/golden_content_disposition.rs` (generated table) |
| `fake-rails-prng.json` | 8 | `fake-rails-rs/tests/golden_prng.rs` |
| `zod-transforms.json` | 60 | reference only: the phone validator lives in `merchant-edge`; `zNationalId`/`zPassportNumber` have no Rust production caller yet |
| `academy-exam.json` | 10 | `pg-domain-academy/tests/golden_academy_exam.rs` (selector mirror + production grader) |
| `flow-transitions.json` | 196 | `pg-domain-flow/tests/golden_flow_transitions.rs` |
| `outbox-payloads.json` | 16 | `pg-workers/tests/golden_outbox_payloads.rs` |

The three newly consumed vectors pass; `tools/golden/check.ts` gates the consumer bindings and
the P0-T11 smoke fixture. `zod-transforms` remains reference-only because the phone transform is
binary-local to `merchant-edge` and the national-id/passport validators have no production caller
in either stack. `flow-transitions` and `outbox-payloads` are generated from the TS code and their
Rust consumers pass.
