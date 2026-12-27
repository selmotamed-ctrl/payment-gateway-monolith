---
id: future.deferred
title: Deferred and Partial Features
status: deferred
confidence: medium
last_verified: 2026-12-23
verified_against: uat-redesign-part-wall-2026-12-23
code:
  - packages/ui/src
  - backend-rs/crates/pg-config/src
  - backend-rs/crates/pg-deploy-config/src
  - backend-rs/crates/pg-deploy-plan/src
  - backend-rs/bins/pgctl/src
  - backend-rs/crates/pg-ledger/src
  - backend-rs/crates/pg-egress/src
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/core-rs/src/routes/merchant
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/fake-rails-rs/src
  - backend-rs/bins/fake-rails-rs/migrations/postgres/0001_init.sql
  - backend-rs/bins/backup-daemon-rs/src
  - backend-rs/bins/backup-daemon-rs/src/object_storage.rs
  - backend-rs/bins/core-rs/src/synthetic_seed
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
design_sources:
  - design/00-process/blueprint-management.md#5-documentation-corrections-backlog
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md
  - design/03-deployment/deployment_env_backup_and_restore_drill_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md
  - design/06-ui/dark_first_portal_comfort_plan.md
  - design/06-ui/public_checkout_redesign_plan.md
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/13-sandbox/fake_rails_and_sandbox_implementation_closure.md
  - design/13-sandbox/testing_live_emulator_and_synthetic_seed_plan.md
  - design/16-uat-redesign/build/plan.md
tests:
  - tests/e2e/admin/table-and-padding-geometry.spec.ts
  - tests/e2e/admin/ui-polish.spec.ts
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/backup-daemon-rs/tests
  - backend-rs/crates/pg-db/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/core-rs/tests/seed_sandbox_providers_db.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - backend-rs/crates/pg-flow-engine/tests/egress_policy.rs
  - backend-rs/crates/pg-guard/tests/resolver_contract.rs
  - fake-rails-front/tests/helpers.test.ts
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
gaps:
  - Provider redesign residuals: external official-provider sandbox and attested testing-server Live certification are `BLOCKED_EXTERNAL`; no live multi-host deploy, two-host vault/backup drill or automated live-stack browser journey is recorded; pre-schema-52 vault on-disk layout requires the documented manual rebuild/copy; one Fake Rails process/database serves both plane namespaces and its live multi-host deploy is unrecorded; Fake Rails portal row-level merchant-scope/session pruning, XLSX statement parsing (UI/API reject it), and full provider manual Arabic translation (overview/getting-started/authentication/errors are Arabic for all 20) remain open; admin/merchant cookie-mode session-bound CSRF, shared Redis edge limiters, direct `payment.authorized`/`payment.captured` producers and external PostgreSQL `migrate plane-policy` convergence are implemented.
  - D-21 is a proposed dark-first redesign. Its concept images and target measurements are not implemented UI.
  - D-22 (`design/03-deployment/deployment_env_backup_and_restore_drill_plan.md`) is implemented: mandatory control-host `.tar.zst.age` local + Google Drive state backup, Stage 6b/6c pre-deploy restore drills, production ban on `AUTO_GENERATE_MISSING_SECRETS=true`, `pgctl state` CLI, and `[INPUT_REQUIRED]`/`AGENT_BYPASS_FORBIDDEN` agent guard.
  - This register is not a commitment or a schedule; it records current implementation gaps.
  - Some items are code gaps, some are documentation gaps, and some are intentional deferrals.
  - The voucher and smart-AI voucher halves have dedicated future parts and are only cross-referenced here; the admin guide v2 is implemented and lives under `03-admin-front/06-guide-v2.md`.
  - Voucher/Smart-AI voucher (D-01/D-03), replica read adoption (D-07), seeder breadth (D-15), browser coverage (D-19), portal row-level merchant-scope/session pruning and live external/hosted certification (D-11/D-18/D-23/D-25/D-27/D-29) remain open or unverified; hourly Redis and a production restore drill (D-09/D-10) are deferred.
---

# Deferred and Partial Features

## 1. Purpose and scope

This part is the catch-all register for missing or partial features that are not large enough for their own future part. It distinguishes:

- `missing`: designed or expected but absent.
- `partial`: present but narrow or incomplete.
- `deferred`: intentionally postponed with a recorded decision.
- `historical`: a gap that the architecture change retired rather than solved.

The voucher system and the voucher half of the Smart AI importer have dedicated parts in this directory. The admin guide v2 is implemented and is documented under `03-admin-front/06-guide-v2.md`.

## 2. Design intent

The historical backlog identified schema counts, attempt lifecycle, engine phases, ledger scenarios, transforms, CQRS, replica reads, pagination, audit outbox, backup scheduling, deploy prune, process-supervisor templates, storage mTLS, admin/merchant routes, fake rails, voucher, exhaustive tests and stale frontend notes. Most of those were resolved before or during the Rust port; the register below reflects the Rust-only tree.

## 3. Deferred feature register

| ID | Feature | Status | Current evidence | Acceptance criteria |
| :--- | :--- | :--- | :--- | :--- |
| D-01 | Voucher Provider Management System | `missing` | No voucher code, schema, API or UI | See `future.voucher`; all phases and tests delivered as a separate service |
| D-02 | Admin Guide v2 | `implemented` | 15 books, 148 articles (148 Arabic overlays), 173 terms, 27 safeguard cards (123 checks), 36 situations, 75 quick answers, 33 context screens, 8 routes with generated content and contextual help; article `b06-18` covers the provider redesign | Only a new accuracy pass or additional Arabic copy would reopen it |
| D-03 | Smart AI voucher importer half | `missing` | Gateway importer only (`pg-spec-importer`) | See `future.smart-ai-voucher`; voucher schema/validator/simulator/materializer/transcript/UI/tests |
| D-04 | Merchant Google OIDC login | `implemented` | `core-rs` merchant auth routes: `/auth/google/start`, `/auth/google`, `/auth/google/callback`, `/auth/google/exchange`; Google start/PKCE/ticket in `pg-domain-auth`; `auth.google` platform setting | Success/failure/cancel cases and a real provider smoke on staging |
| D-05 | Keyset pagination | `implemented (targeted)` | Opaque `cursor`/`nextCursor` on admin incidents, AML rules, object-storage objects/access logs, report-engine merchant specs, config history, sandbox sync, gateway wire logs and merchant payments | Expand to remaining high-volume admin tables only as needed |
| D-06 | CQRS ledger read models | `implemented` | `pg-ledger::post_entry` calls `apply_entry_to_daily_balances` in the same transaction; `rm_ledger_daily_balances` supports rebuild from `journal_lines` | Lag/consistency monitoring and dashboard adoption if more read models are added |
| D-07 | Replica read routing | `partial` | `pg-db` replica router with lag/LSN/fallback; admin journal/list/summary reads and several merchant lists use it | Document the routing matrix; add live replica lag/failover tests and `servedBy` telemetry per endpoint |
| D-08 | Storage mTLS/TLS | `implemented (deploy)` | `pg-deploy-plan` renders PostgreSQL TLS, Redis TLS in production, PgBouncer `server_tls`/`client_tls = verify-full`, and per-role runtime logins | A live multi-host handshake test and certificate rotation drill |
| D-09 | Hourly Redis / schedule breadth | `deferred` | Backup scheduler is UTC full/delta/drill; Redis is captured during a triggered backup (`BGSAVE` + RDB upload), not hourly | Add an hourly policy if still required, with retention, metrics and tests |
| D-10 | Production restore drill | `deferred` | Rust live PITR tests and the two-host lab exist; no production/staging drill is recorded | Run a scratch restore on staging, record duration/LSN/row counts/invariant/audit chain, sign the report |
| D-11 | Fake Rails protocol fidelity | `implemented_unverified` | `fake-rails-rs` implements 20 provider families with manifest-generated embedded runtime contract tables (`contracts.rs`/`contracts_data.rs` from `scripts/provider-contracts/runtime.ts`): endpoint/alias resolution, auth profiles (API key/basic/permanent/token-endpoint/request-signature/mTLS fallback/rotation overlap), request validation/error catalogue, canonical response fields, expected-status guarded atomic transitions, OTP caps, holds/partial capture/clearing/reversal/dispute states, idempotency canonicalization/replay/recovery, csv/json/xlsx statements and webhook signing profiles (incl. RSA `evo_pay` with runtime key/public key and per-credential derived HMAC secret); dedicated PostgreSQL 18 store with bounded writer/read pools, row locks and 12 real-PG store tests + 1 portal/session PG test; `tests/provider_conformance.rs` (12) executes every endpoint of all 20 manifests over HTTP; `tests/http.rs` 47 and lib 168 pass; atomic auto-approval/webhook claim leases, durable stored refunds/mTLS pinning, partial reversal/dispute lifecycle and 709 req/s / p99 85 ms load + 60 s soak evidence | External official-provider certification remains `BLOCKED_EXTERNAL`; live multi-host/stack E2E/browser journeys unrecorded; optional XLSX parsing unavailable by decision (UI/API reject it); full provider manuals English with Arabic overview/getting-started/authentication/errors for all 20 |
| D-12 | Fake Rails gateway seeding | `implemented_unverified` | `core-rs seed sandbox-providers` (alias `seed fake-rails`) provisions all 20 emulator families from `seed/data/emulator/providers.json` (fixture revision `2026-12-17.2`: 20 families, 100 flows, 60 channels, 80 status rules per gateway (1,600 total), emulator credential fixtures) in one Sandbox-only advisory-lock transaction: explicit classification, base URLs/widgets/webhook channels, independent plane-bound credentials issued via the Fake Rails control API with per-credential webhook secrets/RSA public keys and sealed in the Vault as VERIFIED credential sets, idempotent revision/hash reuse, operator/official preservation, collision reporting; `core-rs seed testing-live-providers` (alias `testing-live-emulators`) runs the same bootstrap against an attested non-production testing-server LIVE database behind explicit `SEED_TESTING_LIVE_EMULATORS=true`/`--with-testing-live-emulator` with DB plane/`allow_fake_rails`/attestation/policy guards and LIVE child rows; `seed base` seeds no blueprints/credential sets; `seed_sandbox_providers_db` DB tests (Sandbox + Live), seed/signing unit tests, deploy/verify tests and synthetic seed DB fixture pass; local single-host update deploy evidence recorded (destructive fresh/`--force-fresh` remains pending explicit approval) | Multi-host fresh deploy of the 20-family stage is unrecorded; external official-provider certification `BLOCKED_EXTERNAL` |
| D-13 | Fake Rails webhook callback | `implemented (targeted)` | Async dispatcher with retry/backoff, duplicate/out-of-order/corrupt modes, HMAC/RSA signing and an SSRF host allowlist | End-to-end webhook test for every rail shape |
| D-14 | Embedded fake widgets | `implemented (targeted)` | Checkout `RENDER_EMBEDDED` contract with deterministic mount id and sandboxed iframe; Fake Rails `/hosted/widget-frame` and SDK | Browser test of the widget + lightbox/3DS flow |
| D-15 | Synthetic seeder breadth | `partial` | 9 chronological generators, COMPACT/STANDARD/STRESS profiles, safety gates and post-seed audit (drift 0.0000) | Enforce profile volumes; cover remaining models or document the intentional subset |
| D-16 | Exhaustive suite 09 | `historical` | The numbered TypeScript suite no longer exists; storage/backup is covered by `pg-db`, `pg-ledger`, `pg-workers` and the backup daemon suites | None; keep the current map in `testing.suites` |
| D-17 | Claimed 38,500 assertion volume | `historical` | Executed evidence at audit closure (2026-12-17): Rust workspace green on fresh PG18 + Redis (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored; `cargo test --workspace`), 681 root Vitest, 459 `@pg/ui`, 72 Companion, 10 UAT tests at that snapshot (current Part Wall suite: 76 tests / 6 files) | None; the claim is replaced by measured counts |
| D-18 | Fake Rails production hardening | `implemented_unverified` | Mandatory service with production TLS/HTTPS/allowlist/secret validation, required provider auth/control token, strong-secret checks, plane namespace, field-aware body redaction, dedicated PostgreSQL 18 store (production refuses SQLite at deploy validation and service config), provider credentials/SSL provisioning, persistent per-deployment RSA webhook key delivery, per-plane vault KEK/client-cert isolation, revocable portal sessions/CSRF/multi-user roles, deploy/launcher wiring and strict verification | Live multi-host hardened deploy unrecorded; pre-schema-52 vault manual upgrade; external certification `BLOCKED_EXTERNAL` |
| D-19 | Merchant/checkout IDOR and schema fuzz | `partial` | Checkout zero-trust matrix, merchant security/sandbox forwarding, admin strict schemas and authority tests | Add explicit cross-tenant IDOR and Zod/JSON-schema fuzz matrices if new surfaces appear |
| D-20 | Backup/audit retention | `implemented (targeted)` | `RetentionWorker` (ledger excluded), audit shipper retention, object GC/trash retention and backup retention policies | Define a single retention matrix per data class and test purge dry-runs |
| D-21 | Dark-first portal comfort | `deferred` | At 1440 × 900 the first mocked Admin Users row starts at y=1173. The proposed view fits six full rows. | Follow `design/06-ui/dark_first_portal_comfort_plan.md` §6: verify first-viewport tasks, contrast, EN/AR, light/dark, guarded actions and sustained-use comfort. |
| D-22 | Mandatory control-host deployment state backup, Google Drive mirror & pre-deploy restore drill | `implemented` | `pg-deploy-config` + `pgctl state_backup` + `agent_guard` + `orchestrate` Stage 6b/6c + `AGENTS.md`/`.opencode/**` + `.github/workflows/fresh.yml` + Guide/UAT docs | Default-on `[state_backup]` (`age::scrypt` `.tar.zst.age` local + Google Drive API v3 Service Account/OAuth 2.0), Stage 6b round-trip Drive drill + Stage 6c `backup-daemon-rs` scratch drill, hard production ban on `AUTO_GENERATE_MISSING_SECRETS=true`, `[INPUT_REQUIRED]` + `AGENT_BYPASS_FORBIDDEN`, `--fast` 24h receipt reuse, and `pgctl state` CLI. |
| D-23 | Fake Rails PostgreSQL/HA persistence and per-plane store isolation | `implemented_unverified` | Runtime opens dedicated PostgreSQL 18 store via `sql_compat` + `migrations/postgres/0001_init.sql` through `0005_credential_schemes.sql` (schema v5; bounded writer/read pools and `FAKE_RAILS_PG_WRITER_QUEUE_MAX`, savepoint batch transactions, `FOR UPDATE` row locks, durable `fake_refunds` records and per-credential mTLS certificate pinning, deterministic-order deferred clearing-pool atomic upserts (multi-gateway batch deadlock fixed), reconnect/readiness/schema reporting, 13 real-PG store tests + 1 portal/session PG test covering migration idempotence, lifecycle/refunds/statements, idempotency/concurrent single-slot atomicity, restart/reconnect/plane isolation, credentials, rollback, clearing atomicity); deploy provisions/migrates the dedicated Fake Rails database/role/store and rejects SQLite in production; one process serves both planes with plane-namespaced rows; bounded ntex request-path blocking pool; final Round 4 paired trials, 31-min C=64 sustained soak (2,452.94 journeys/s, p99 31.50 ms, 0 errors/deadlocks, 4,451,316 exact captures, peak RSS 302 MiB, threads 108–127) and 61-min mixed Edfali+Sadad soak (2,173.80 journeys/s aggregate, combined p99 34.16 ms, 0 errors/deadlocks, 7,861,707 exact captures, peak RSS 261.3 MiB/threads 78–91) recorded in `testing.benchmarks`; local `204` webhook sink and tuned benchmark PostgreSQL used | Live multi-host deploy unrecorded; single process/store still serves both plane namespaces (plane-qualified rows); committed onepay/neompay mTLS emulator fixtures remain test credentials; external certification `BLOCKED_EXTERNAL` |
| D-24 | Provider-contract runtime generation and all-provider HTTP conformance | `implemented_unverified` | 20 manifests/schema/generator + 321 generated docs/OpenAPI 3.1/AsyncAPI 3.0 including Arabic overview/getting-started/authentication/errors + embedded Rust runtime contract tables (`contracts.rs`/`contracts_data.rs` from `scripts/provider-contracts/runtime.ts`) drive alias resolution, auth families with rotation/revocation, validation/error catalogue, canonical responses, expected-status atomic transitions, OTP/hold/partial capture/clearing/reversal/dispute states, idempotency canonicalization/replay/recovery, statements and webhook signing (incl. RSA `evo_pay` and per-credential webhook secret/public key); `tests/provider_conformance.rs` (12) executes every endpoint of all 20 manifests through `/providers/{provider}/v1/*`, `tests/postgres.rs` 12 pass, `tests/portal_postgres.rs` 1 pass, `tests/http.rs` 47 pass, capability/lifecycle/hosted/testing/examples runtime contract tables; portal statement parity fixed | Live full-stack/browser conformance and external official-provider certification remain `BLOCKED_EXTERNAL`/unrecorded; optional XLSX statement parsing unavailable by decision; Arabic overview/getting-started/authentication/errors generated for all 20 |
| D-25 | Fake Rails tester portal | `partial` | Rebuilt on `@pg/ui` with dashboard/providers+docs/merchants/transactions/accounts/scenarios/webhooks/statements/diagnostics/help and EN/AR + theme controls; provider docs bundled; runtime config widget origins; server-side statement merchant/currency/window/amount filters + stored exact-decimal anomalies/download; scenario default reset + audit rows; clearing settlement scoped/accumulated with `byCurrency`; credential HMAC/expiry/audit projections; `/ready` diagnostics; hosted `?plane`/validate-before-consume/widget errors; persistent revocable sessions (`fake_portal_sessions`), HttpOnly cookie + bearer compatibility, CSRF double-submit on cookie mutations, logout revocation, durable DB login lockout, optional multi-user admin/tester roles with plane/merchant-scope checks and redacted config Debug; 26 unit tests across 3 files (`fake-rails-front/tests`), mocked-API Playwright 28 portal pass + surface spec, local live-backend browser smoke (20 providers, docs, accounts, transactions, diagnostics 8/8, scenarios, statements, webhooks, help) with no page errors; shared `@pg/ui` `dc` factory guard | Automated live-stack portal journey not recorded; session pruning and full row-level merchant list/detail filtering remain open; local live smoke is not hosted/external certification |
| D-26 | Official-provider sandbox and attested testing-server live E2E | `BLOCKED_EXTERNAL` | Provider policy matrix, testing-server Ed25519 attestation (fingerprint/key-id/rotation-overlap/runtime expiry recheck), flow egress policy (`evaluate_outbound_target`), DB plane flags, strict verify and API/HTTP/DB tests pass (`shell.rs` rejects forbidden emulated/emulated-production/official-sandbox creates with `400 PROVIDER_POLICY_VIOLATION`, default official-production, classification mutation refused); controlled config/HTTP policy tests cover refusal matrix | Live external official sandbox provider and attested testing-server Live emulator journeys require external credentials/endpoints/hosts: certification `BLOCKED_EXTERNAL`; no live run recorded |
| D-27 | Per-plane object-vault KEK/prefix and backup/reset policy isolation | `partial` | `pg-objstore::plane` resolves LIVE/SANDBOX roots `<root>/live|sandbox` and `/v1/planes/{PLANE}` API; `pgos2` plane-bound AAD + per-plane HKDF KEKs with distinct `OBJECT_STORAGE_LIVE_KEK_KEYRING`/`OBJECT_STORAGE_SANDBOX_KEK_KEYRING` (production fails closed without explicit per-plane keyring); deploy issues distinct `object-storage-live-client`/`object-storage-sandbox-client` leaves mapped one-to-one and delivers only matching plane credentials to each core (operator/backup `object-storage-client` remains cross-plane privileged material); daemon multi-plane client ACL, plane-scoped trash/list/purge/fsck with GC claim recovery; migration 81 (schema 52; migration 82 = schema 53 tolerance) adds `execution_plane` columns/immutable fence triggers with fail-safe populated access-log backfill; core/workers/routes/GC filtered per plane; Sandbox admin vault-maintenance/backup 403 and post-commit cleanup on Sandbox reset; per-plane backup blobs/prefixes/v2 manifests/escrow separate keyrings/`restore-objects` CLI/per-plane drills; `pg-objstore` 35+1, daemon 18, backup manifest/drill tests pass | Pre-schema-52 on-disk vault layout requires documented manual rebuild/copy; live two-host vault/backup drill not recorded; `pgos1` old-layout backup repositories require previous release |
| D-28 | Guide/Academy/Companion/UAT and merchant-guide provider content | `implemented` | Guide 15 books/148 articles (148 Arabic overlays)/173 terms/33 screens including `b06-18`, Academy 12 modules/58 lessons/116 checks/242 questions/18 labs/104 tasks/8 exams/13 drills/7 pages, Companion bundle 72 tests, merchant guide/developer API and UAT Studio were updated and regenerated (2026-12-23: The Part Wall L5 — 42 routes, 18 wall actions, 18 areas, 3 Data Lab actions, 40 read-only verifiers, 76 tests / 6 files; the old 18-act/parity UAT was removed in the R8 cleanup); checkout/help drawer provider/test-mode copy covered by Playwright; provider docs include Arabic overview/getting-started/authentication/errors for all 20 with Arabic portal chrome/glossary/learning content; clarity/content gates pass | None; future content changes follow the Guide/Academy workflow |
| D-29 | Deploy and local-launcher Sandbox provider seeding | `partial` | `core-rs seed base` seeds reference data without blueprints; `seed sandbox-providers` seeds all 20 Sandbox families with independent plane-bound control-API/Vault credentials; Stage 13a runs it after Nginx on Sandbox; Stage 13b runs `seed testing-live-providers` on Live only with explicit `SEED_TESTING_LIVE_EMULATORS=true`/`--with-testing-live-emulator` on an attested non-production testing server; Stage 13c runs `seed synthetic` after provider bootstrap; `pgctl up` and both launchers create/migrate the dedicated Fake Rails PostgreSQL store, configure KMS/attestation/provider creds and persistent 0600 webhook RSA key; force-fresh dumps/drops the dedicated Fake Rails PostgreSQL database plus Live/Sandbox/audit/log and vault; strict verify checks `/ready`/control auth/DB flags/seed presence (20 Live emulated gateways/routes/LIVE credentials when enabled, zero otherwise)/per-plane credential material; semantic `sandbox sync` excludes immutable gateways; deploy renders Sandbox Live introspection and fail-closed per-plane KEK/cert credentials; deploy crates (123/289/7/553) and targeted tests pass; wiring pinned by `sandbox-provider-seed-wiring`/`ci-content-playwright-gates` tests | External PostgreSQL policy convergence runs `core-rs migrate plane-policy` through the owner connection (fail-closed without it); edge Redis shared limiters and cookie CSRF are implemented. Multi-host fresh/update deploy of the full stage and live official-sandbox external certification are `BLOCKED_EXTERNAL`/unrecorded; launchers' seed wiring tests are string/command assertions rather than full stack boots. |
| D-30 | Public checkout redesign | `partial` | [Live and sandbox plan](../../../design/06-ui/public_checkout_redesign_plan.md) implemented in the payer surface. Physical device evaluation, field interviews, full provider verification and performance targets remain open. |

## 4. Detail on the material gaps

### 4.1 Voucher system (D-01, D-03)

No voucher provider model, code, API or UI exists in the Rust tree. The Smart AI importer only handles gateway specs. Both remain future parts with their own acceptance criteria; do not describe them as current.

### 4.2 Replica reads (D-07)

`pg-db::replica` supports primary, replica and `{ atLeastLsn }` modes, lag thresholds, round-robin and primary fallback, with tests using fake replica handles. The mounted adoption is admin journal lists/summaries, application lists/summaries, merchant lists and selected reads. Most dashboards, exports and detail reads stay on the primary.

Acceptance: a documented routing matrix per endpoint; read-your-own-writes through `x-pg-min-lsn`; live replica lag/failure/fallback tests; dashboard/list/export parity; `servedBy` metrics.

### 4.3 Restore scheduling (D-09, D-10, D-20)

The backup daemon supports full, delta and drill runs, a policy, a catalog, object-storage parity and restore-drill verification. The design's "weekly drill at Tripoli 03:00" and "hourly Redis BGSAVE" are not current behaviour: the scheduler is UTC and Redis is captured during a triggered backup. Retention exists per data class but is not documented as one matrix.

### 4.4 Fake Rails fidelity and seeding (D-11, D-12, D-13, D-14, D-18)

The Rust emulator is broad: 20 provider families with generated runtime contract tables, accounts/holds/capture/release/refund/clearing, statements, chaos, revocable portal sessions/cookie+CSRF/SSE, per-credential/RSA signed webhooks and hosted widgets. It is mandatory infrastructure in every environment and hardened for production (PostgreSQL store required, SQLite dev/unit only), but production Live accepts only official production providers — the emulator is reachable from Sandbox and from an attested testing-server Live plane. Remaining risk: live per-provider business-outcome browser journeys and external official-provider certification are unrecorded.

### 4.5 Synthetic seeder breadth (D-15)

The seeder covers a documented subset with safety gates and a post-seed audit. Acceptance requires either full model coverage or an explicit, tested subset contract; enforcement of profile volumes; correct ledger reference coverage; and an audit that fails on any uncovered invariant.

### 4.6 Provider redesign residuals (D-23–D-29)

`D-23`–`D-29` after the 2026-12-17 audit closure and final remediation: Fake Rails runs on a dedicated PostgreSQL 18 store (schema v5, 13 real-PG store tests + 1 portal/session PG test; production refuses SQLite at deploy validation and service config) with bounded writer/read pools, row locks, bounded ntex request-path blocking pool, atomic auto-approval/webhook claim leases and Round 4 benchmarks (paired trials 666–675 journeys/s plus one 2,551 burst, max p99 150.72 ms; 31-min C=64 sustained 2,452.94 journeys/s, p99 31.50 ms, 0 errors/deadlocks, 4,451,316 exact captures, peak RSS 302 MiB/threads 108–127; mixed soak in `testing.benchmarks`); generated embedded manifest runtime contract tables pass all-20-manifest HTTP conformance (12) with per-credential webhook secrets/persistent RSA keys; all 20 emulator families are seeded into Sandbox with independent control-API-issued Vault-sealed credentials (`seed_sandbox_providers_db`, fixture revision `2026-12-17.2`); core egress/flow uses `pg-provider-policy::evaluate_outbound_target` (heuristics/header injection removed), inbound `CREDENTIAL.*`/timestamp-selector normalization, correlation/credential binding and IPv4+IPv6 allowlists, canonical gateway status/required-output/refund contracts and shared merchant credential policy; plane-neutral fail-closed revocation boot policy, authoritative Live introspection rendered for Sandbox, refresh-reuse snapshot publication, suspended-merchant family revocation and restricted claims fallback are implemented; workers post real settlement/fee-variance entries via `LedgerScenarioPoster` with per-attempt/batch locking, durable `worker_cursors` posting state, incremental revised-fee deltas and sweepable-context filtering, fence background leases, scope statement matching and parse CSV/MT940/CAMT.053 strictly; Sandbox Studio refunds execute the provider refund flow transactionally with proportional commission/cumulative idempotency and clearing imports use the shared reconciliation worker path; object storage is per-plane inside the vault (`pgos2` AAD, fail-closed per-plane KEK keyrings, distinct Live/Sandbox client leaves, plane API/ACL, migration 81/schema 52; migration 82 = schema 53 tolerance with safe populated backfill, per-plane backup manifests/escrow/`restore-objects`/drills) with vault-maintenance refusal/reset cleanup in Sandbox; deploy provisions the dedicated Fake Rails PostgreSQL database/provider auth/SSL/RSA key/pre-wipe coverage, runs strict verification and semantic `sandbox sync` excluding immutable `gateways`, wires the 20-family Sandbox seed in `pgctl up`/launchers, renders Sandbox Live introspection and delivers testing-server attestation fingerprint/key-id/rotation overlap; Fake Rails tester portal is rebuilt with revocable cookie/CSRF sessions/multi-user roles/durable lockout, 26 unit tests, 28 mocked Playwright pass and a local live-backend smoke; Guide/Academy/Companion/merchant-guide/UAT content is regenerated.

Truthful residuals: external official-provider sandbox and attested testing-server Live certification is `BLOCKED_EXTERNAL`; no live multi-host fresh/update deploy, two-host vault/backup drill or automated live-stack browser journey is recorded; pre-schema-52 vaults need the documented manual rebuild/copy; one Fake Rails process/database serves both plane namespaces; Fake Rails portal row-level merchant-scope/session pruning remains open; XLSX statement parsing is unavailable by decision (UI/API reject it); provider endpoint/lifecycle/reconciliation manuals remain English while overview/getting-started/authentication/errors are generated in Arabic for all 20. Cookie-mode session-bound CSRF, shared Redis edge limiters, direct `payment.authorized`/`payment.captured` lifecycle producers, signed object-storage backup manifests and owner-side `migrate plane-policy` external PostgreSQL convergence are implemented.

## 5. Data / API / config / deployment surface

| ID | Primary surface |
| :--- | :--- |
| D-04 | `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`, `backend-rs/crates/pg-domain-auth` |
| D-05 | `backend-rs/crates/pg-db/src/list_query.rs`, list handlers |
| D-06 | `backend-rs/crates/pg-ledger/src/projection.rs`, `rm_ledger_daily_balances` |
| D-07 | `backend-rs/crates/pg-db/src/replica.rs`, `bins/core-rs/src/routes/common.rs` |
| D-08 | `backend-rs/crates/pg-deploy-plan/src/storage/**`, PostgreSQL/Redis/PgBouncer configs |
| D-09/D-10/D-20 | `backend-rs/bins/backup-daemon-rs/src/**`, `pg-workers` retention |
| D-11–D-14/D-18 | `backend-rs/bins/fake-rails-rs/src/**`, `bins/core-rs` checkout embedded contract |
| D-15 | `backend-rs/bins/core-rs/src/synthetic_seed/**` |
| D-16/D-17/D-19 | `backend-rs/crates/**/tests`, `tests/**`, edge suites |
| D-21 | `packages/ui/src`, `admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front` |
| D-22 | `backend-rs/crates/pg-deploy-config/src/**`, `backend-rs/bins/pgctl/src/**`, `deploy/deploy.env.example`, `.github/workflows/fresh.yml` |
| D-30 | `checkout-front/src/**`, `packages/ui/src/**`, `tests/e2e/checkout/**` |

## 6. Operational usage

There is no runtime switch that enables these features. Track them as engineering work:

```bash
# Pagination/list behaviour
cd backend-rs && cargo test -p pg-db list_query

# Fake Rails
cargo test -p fake-rails-rs

# Backup daemon
cargo test -p backup-daemon-rs

# Ledger/read models
cargo test -p pg-ledger
```

## 7. Status and deviations

### Implemented (with targeted scope)

D-02, D-04, D-05, D-06, D-08, D-13, D-14, D-20, D-22.

### Partial / implemented-unverified

D-07, D-11, D-12, D-15, D-18, D-19, D-23, D-24, D-25, D-27, D-28, D-29, D-30.

### Blocked external

D-26 (official-provider sandbox and attested testing-server Live certification requires external credentials/endpoints/hosts).

### Missing / deferred

D-01, D-03, D-09, D-10, D-21.

### Historical

D-16, D-17 (retired with the TypeScript test tree).

### Known bugs / risks

- **Code gap:** voucher/Smart-AI voucher are absent; Google OIDC is now implemented.
- **Coverage gap:** all 20 manifests pass endpoint-level HTTP conformance (`tests/provider_conformance.rs`), but no automated live-stack/business-outcome journey per provider family is recorded; conformance covers auth/validation/lifecycle/idempotency/statements/webhooks at the contract layer.
- **Operational gap:** no production restore drill or hourly Redis policy.
- **Documentation risk:** the older register listed storage mTLS, CQRS and Google login as missing; they are implemented or deploy-provided now.

## 8. Verification and tests

Each item's acceptance criteria are the tests to add. Current partial evidence:

- `backend-rs/crates/pg-db/tests/live_pg.rs` for list cursors and replica routing primitives.
- `backend-rs/crates/pg-ledger/tests/live_pg.rs` for posting/projection/repair.
- `backend-rs/bins/backup-daemon-rs/tests` for pg-native, retention and restore drill logic.
- `backend-rs/bins/fake-rails-rs/tests` for rails, chaos, accounts and webhooks.
- `backend-rs/bins/core-rs/tests/evolution_e2e.rs` for config, flags, policies and sandbox sync.

No test currently verifies a production restore, an hourly Redis policy, every Fake Rails rail end to end or the voucher halves.

## 9. Source references

### Design sections

- `design/00-process/blueprint-management.md` section 5.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` sections 5–7.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` sections 2–7.
- `design/09-voucher-system-external/Voucher-Provider-Management-System-Technical-Design.md`.
- `design/08-ai-onboarding/smart_ai_rail_and_voucher_onboarding_plan.md`.

### Code paths

- `backend-rs/crates/pg-db/src/{list_query,replica}.rs`
- `backend-rs/crates/pg-ledger/src/projection.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/**`
- `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/**`
- `backend-rs/bins/fake-rails-rs/src/**`
- `backend-rs/bins/backup-daemon-rs/src/**`

### Generated appendices

- `project-design/appendices/stale-claims-register.md`
- `project-design/appendices/test-inventory.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial deferred/partial register.
- 2026-12-02: rewritten for the Rust tree; Google OIDC, keyset pagination, CQRS and storage TLS marked implemented; test-suite items marked historical; voucher and restore/scheduling gaps retained.
- 2026-12-14: added D-22 referencing `design/03-deployment/deployment_env_backup_and_restore_drill_plan.md` (mandatory local + Google Drive passphrase-encrypted control-host state bundle, dual OAuth 2.0 Drive client, two-leg pre-deploy restore drill, default-on in development and non-bypassable in production).

- 2026-12-17 — Added provider redesign residual register D-23..D-29 and updated D-11/D-12/D-18.
- 2026-12-17 — Follow-up closure: added 20-provider manifest HTTP conformance (`fake-rails-rs/tests/provider_conformance.rs`, canonical endpoint aliases, generic `/credential/check`, `/pre-initiate`, `/reversal` operations), deploy/launcher Sandbox seed wiring tests, config attestation and HTTP gateway provider-policy negative tests, checkout help drawer provider/test-mode copy (EN/AR) with Playwright coverage, Fake Rails portal live-backend smoke plus its shared `@pg/ui` `dc` fix; updated D-11, D-12, D-24, D-25, D-26, D-28 (now `implemented`) and D-29.
- 2026-12-17 (audit closure) — Updated D-11 (`implemented_unverified`), D-12 (`implemented_unverified`), D-18 (`implemented_unverified`), D-23 (`partial`: PG store + 7 real-PG tests + deploy provisioning; HA/restart recovery/live deploy unrecorded), D-24 (`implemented_unverified`: manifest-generated runtime contracts + conformance/lifecycle/idempotency/statements/webhooks), D-25 (`partial`: rebuilt portal 22 unit/28 Playwright/local smoke; localStorage JWT/live journey open), D-26 (`BLOCKED_EXTERNAL`), D-27 (`partial`: per-plane vault/KEK/AAD/ACL/backup isolation schema 52 migration 81; pre-schema-52 vault manual migration residual and live two-host drill unrecorded; per-plane client leaves and fail-closed KEK keyrings added in final remediation), D-28 (`implemented`, UAT 10 tests/6,418 assertions/145 routes/489 checks) and D-29 (`partial`: dedicated Fake Rails PG store/provisioning/20-family seed/strict verify/semantic sync wired; live multi-host deploy unrecorded). All `verified_against: fake-rails-sandbox-audit-closure-2026-12-17`.
- 2026-12-17 (final remediation) — Updated D-11/D-12/D-18/D-23/D-24/D-25/D-27/D-29 evidence and residuals after security/re-audit fixes: PostgreSQL bounded writer pools/row locks + load/soak target met, atomic auto-approval/webhook leases, per-credential/RSA webhook signing, revocable portal cookie/CSRF sessions + multi-user roles/durable lockout, per-plane KEK/client-cert deploy isolation (production fail-closed), transactional Sandbox refund/clearing parity, overlap-safe reconciliation sweeps (worker_cursors + delta true-ups), fail-closed revocation boot/claims fallback, persistent Deployment RSA webhook key, Fake Rails DB pre-wipe inclusion, tokenless synthetic-seeder TESTING_SERVER migration, tolerance persistence (migration 82/schema 53), and migration 81 populated backfill fix.
- 2026-12-19 (round-4 remediation) — Updated D-11/D-12/D-18/D-23/D-24/D-25/D-27/D-29 evidence after the live three-guest QEMU lab campaign: Fake Rails PostgreSQL schema v5 (`0005_credential_schemes.sql`) and 13 real-PG store tests; deterministic clearing-pool lock ordering fixes the multi-gateway writer-batch deadlock (mixed Edfali+Sadad pilot 0 errors/0 deadlocks); live regular fresh + populated updates seeded all 20 Sandbox families with independent credentials, verified 17/17 with state/server backup+restore drills, and exercised all four portals live EN/AR light/dark desktop/mobile; long Fake Rails sustained/mixed soaks and W4 ledger evidence recorded in `testing.benchmarks`. Residuals: no multi-physical-host deploy, no replica/primary promotion or two-host DR drill, one Fake Rails process serves both plane namespaces, same-account concurrent Fake Rails requests can still hit a PostgreSQL deadlock (HTTP 500, no invariant violation), official-provider sandbox and attested testing-server Live certification `BLOCKED_EXTERNAL`, full live 20-family core-to-provider journeys and W1–W3/W5–W7 core benchmarks unrun.

- 2026-12-20 — D-12/D-29 updated for the testing-server Live emulated provider bootstrap (`seed testing-live-providers`, explicit `SEED_TESTING_LIVE_EMULATORS`/`--with-testing-live-emulator`, Stage 13a/13b/13c ordering, plane-scoped Fake Rails handshake/bulk sync, verified-policy synthetic seeder); local single-host update deployment evidence recorded (destructive fresh/`--force-fresh` pending explicit approval); multi-host and external certification remain unrecorded/`BLOCKED_EXTERNAL`.
- 2026-12-23 (UAT redesign / R8) — Historical Rust port design documents were removed; migration-comparison UAT/docs/tests/scripts were removed (no migration-parity UI or tests remain; real money/backup/storage parity checks stay); UAT Studio was replaced by The Part Wall L5 (42 routes, 18 wall actions, 18 areas, 3 Data Lab actions, 40 read-only verifiers, 76 tests / 6 files) and D-28 updated; D-22 and the other open deferred items remain unchanged.
