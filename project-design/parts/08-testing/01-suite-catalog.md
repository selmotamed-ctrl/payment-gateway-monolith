---
id: testing.suites
title: Test Suite Catalog
status: partial
confidence: high
last_verified: 2026-12-28
verified_against: admin-detail-pages-remediation-2026-12-28
code:
  - backend-rs/crates/pg-db
  - backend-rs/crates/pg-ledger
  - backend-rs/crates/pg-crypto
  - backend-rs/crates/pg-flow-engine
  - backend-rs/crates/pg-guard
  - backend-rs/crates/pg-gov-exec
  - backend-rs/crates/pg-workers
  - backend-rs/crates/pg-report-engine
  - backend-rs/crates/pg-compliance
  - backend-rs/crates/pg-office
  - backend-rs/crates/pg-search
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/core-rs/src
  - backend-rs/bins/admin-edge/src
  - backend-rs/bins/merchant-edge/tests
  - backend-rs/bins/checkout-edge/tests
  - backend-rs/bins/fake-rails-rs/tests
  - backend-rs/bins/fake-rails-rs/migrations/postgres/0001_init.sql
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - backend-rs/bins/backup-daemon-rs/tests
  - backend-rs/bins/backup-daemon-rs/src/object_storage.rs
  - backend-rs/bins/object-storage-daemon-rs/src
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/crates/pg-flow-engine/src/policy.rs
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/pgctl/src
  - backend-rs/crates/pg-deploy-config
  - backend-rs/crates/pg-deploy-plan/tests
  - backend-rs/tests/golden-vectors
  - tests/unit
  - tests/e2e
  - packages/ui/test
  - uat-studio/test
  - companion-app/tests
design_sources:
  - design/05-testing/master_exhaustive_test_plan_for_opencode.md#1-master-test-volume-coverage-matrix-38500-assertions
  - design/15-system-finalization/00_full_system_finalization_plan.md
  - design/13-sandbox/testing_live_emulator_and_synthetic_seed_plan.md
  - design/16-uat-redesign/build/plan.md
tests:
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/core-rs/tests/seed_sandbox_providers_db.rs
  - backend-rs/bins/core-rs/src/synthetic_seed/db_tests.rs
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-workers/tests
  - backend-rs/crates/pg-workers/tests/worker_remediation.rs
  - backend-rs/crates/pg-report-engine/tests
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - backend-rs/crates/pg-flow-engine/tests/egress_policy.rs
  - backend-rs/crates/pg-flow-engine/tests/gateway_contract.rs
  - backend-rs/crates/pg-guard/tests/resolver_contract.rs
  - backend-rs/bins/merchant-edge/tests
  - backend-rs/bins/checkout-edge/tests
  - backend-rs/bins/backup-daemon-rs/tests
  - backend-rs/bins/pgctl/tests
  - tests/unit/system-finalization.test.ts
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
  - tests/unit
  - tests/e2e
  - packages/ui/test
  - uat-studio/test
  - companion-app/tests
gaps:
  - The 2026-12-17 audit closure added Fake Rails PostgreSQL store tests (`tests/postgres.rs` 13 real-PG + `tests/portal_postgres.rs` 1), manifest-conformance (`tests/provider_conformance.rs` 12, all 20 manifests), automatic approval/webhook-lease/webhook-signing tests, core seed/worker/refund/clearing/auth remediation, flow egress/gateway contract and pg-guard resolver contract tests, object-storage plane/backup manifest tests, portal/i18n contract gates, CI content/Playwright gates (`ci-content-playwright-gates.test.ts`) and the `fake-rails-load` benchmark harness. Verification: `cargo fmt --all --check`, workspace clippy `-D warnings`, fresh PG18 schema 53 / 82 migrations + Redis `cargo test --workspace --no-fail-fast -- --test-threads=1`, deploy crates (121/289/7/546), UI audit 0 (467/302), ui:test 459, portals, root Vitest, companion 72, UAT 10 tests/6,418 assertions, mocked Playwright admin+merchant+checkout 176 passed/11 live skips and fake-rails exhaustive 28 pass; Fake Rails load 709 req/s/p99 85 ms and 60 s soak 563 req/s/p99 109 ms with 0 errors. Round 4 (2026-12-19) serial workspace: 5,949 passed / 0 failed / 10 ignored (181 summaries), `fake-rails-rs` PostgreSQL 13 tests, root Vitest 62 files / 682 tests, and live four-portal `tests/e2e-live/round4-live.spec.ts` 5/5 pass.
  - Official-provider sandbox and attested testing-server live certification remain `BLOCKED_EXTERNAL` (no external credentials/hosts); no live multi-host deploy, two-host vault/backup drill, replica failover or full per-family core-to-provider live journeys are recorded. A live four-portal browser matrix is recorded (`tests/e2e-live/round4-live.spec.ts`); the legacy `tests/e2e-live/live.spec.ts` remains stale/credentials-bearing. Provider docs include Arabic overview/quick-start/authentication/errors for all 20 (full manuals remain English); XLSX parsing remains unavailable.
  - The historical eleven numbered suites and the 38,500-assertion target do not exist after the TypeScript retirement; this catalog maps their intent to the Rust and frontend layers that exist now.
  - Playwright suites mock every API through `tests/e2e/fixtures.ts`; they prove rendering and navigation, not backend behaviour.
  - `tests/e2e-live/round4-live.spec.ts` uses the real deployed ports (login/theme/direction/overflow matrix on four portals); the legacy `tests/e2e-live/live.spec.ts` commits default credentials and is stale; mocked suites remain the CI default.
  - The single-host three-guest lab received a Round 4 live campaign; multi-host, two-host DR and `pgctl stress` live certification are unrecorded.
  - The generated test inventory includes `node_modules` rows under `companion-app`; use the executed counts above.
---

# Test Suite Catalog

## 1. Purpose and scope

This part catalogues the suites that exist in the Rust-only tree, what they exercise, which need PostgreSQL/Redis/browsers/live hosts, and how they map to the historical exhaustive plan.

It does not define the strategy (`testing.strategy`), the fixtures (`testing.fixtures`) or the performance/lab harnesses (`testing.benchmarks`, `testing.multi-machine-matrix`, `testing.deploy-stress`).

## 2. Historical plan and current authority

The old design specified eleven suites: schema, ledger, transforms/crypto, rail engine, API matrix, concurrency, workflows, security/edge, storage/backup, UI surface and cross-service E2E, targeting 38,500 assertions. The plan was written for the retired TypeScript test tree, which no longer exists. Its intent survives in the Rust layers below; its counts and paths do not.

Current totals (Round 4, 2026-12-19; prior audit closure in parentheses):

| Layer | Executed evidence |
| :--- | ---: |
| Rust workspace (`cargo test --workspace --no-fail-fast -- --test-threads=1` on fresh PG18.7 + Redis) | Round 4: 181 test-result summaries (145 test binaries + 36 doc-test blocks), **5,949 passed / 0 failed / 10 ignored** (prior 2026-12-17: 5,908; historical 2026-12-02: 5,301 passed / 3 skipped) |
| Rust doc tests | pass |
| Root Vitest (`tests/unit`) | 62 files / **682 tests** |
| `@pg/ui` | 29 test files / 459 tests (incl. `provider-identity.test.tsx`) |
| Companion (`companion-app/tests`) | 72 passed / 8 files |
| UAT Studio | 76 passed / 6 files (5,784 expect() calls; The Part Wall L5, 2026-12-23) |
| Playwright | 46 mocked specs (admin+merchant+checkout 176 passed / 11 live skips + fake-rails exhaustive 28 pass) plus Round 4 real-backend `round4-live.spec.ts` 5/5 pass |
| Frozen artefacts | 55 manifest entries |

## 3. As-built suites

### 3.1 Domain and engine libraries

| Area | Representative crates | Evidence |
| :--- | :--- | :--- |
| Types, money, JS-compatible decoding | `pg-types` | Golden money/decimal (62 cases), JS key order, JS dates, Decimal/JSON parity |
| Crypto, vault, canonicalisation, webhooks, PII | `pg-crypto` | FNV, vault seal/open/sign, canonical JSON, Standard Webhooks, RSA signing, PII blind indexes, key provider |
| Authentication and sessions | `pg-domain-auth` | Password/MFA, Ed25519 session v2, refresh-family rotation, API token v2, Google OAuth |
| Ledger domain and posting | `pg-domain-ledger`, `pg-ledger` | Template building, balanced posting, shard routing, idempotency, cash-out locks, repair plans |
| Flow engine and guards | `pg-domain-flow`, `pg-flow-engine`, `pg-guard` | 22-stage guard transaction, transforms, visible rails, capture/settlement/cancel executors, 1,000-concurrent confirm |
| Governance | `pg-domain-gov`, `pg-gov-exec` | Approval subjects, checker/domain roles, commerce/finance/AML/reporting/filing/storage executors |
| Workers | `pg-workers` | Base, compliance and lifecycle workers against live PostgreSQL; retention, outbox, webhooks, reporting, anchors |
| Reporting and compliance | `pg-report-engine`, `pg-compliance`, `pg-office` | Transcripts, spec-hash contract checks, XSD compiler, XML/XLSX/DOCX generation, templates |
| Search | `pg-search` | All 21 providers, Arabic normalisation, grouped result contracts |

### 3.2 `core-rs` HTTP and live suites

`backend-rs/bins/core-rs/tests` contains:

- `evolution_e2e.rs` — JWKS/config v1 scope+rollback, worker controls, money-critical approvals, flags, policies, sandbox sync, v2 merchant tokens and the external event feed, against PostgreSQL. Also covers duplicate staff activation (`409 APPROVAL_ALREADY_PENDING`), `pendingApproval` and human `subjectContext` on the approval list/detail, execution/expiry of superseded requests, and the one-open-per-record unique index.
- `admin-front/src/pages/approvals/__tests__/approvalPresentation.test.ts` — human descriptors for staff activation, merchant suspension, cash-out, adjustment and platform settings, plus the generic fallback (no raw UUID as a title or subject label).
- `tests/e2e/admin/approvals-subjects.spec.ts` — the table shows **Activate staff user** + `o@pg.dev` + `INVITED → ACTIVE` with no raw UUID, the 1000 px drawer stacks one card per row at 20 px body padding, the technical payload is collapsed, and the subject deep links still open the right tab.
- `tests/unit/drawer-single-column.test.ts` — source guard that the eight converted side inspectors and the approvals drawer cannot regress to a two-column card grid.
- `tests/e2e/admin/users.spec.ts` — a user with an open activation request shows **Activation already requested** and **Open approval**, never a second **Request activation** button.
- `migrate_pg.rs` — migrations, schema gates and SQL-only objects.
- `seed_base_db.rs` — base seed and reference catalog.
- `admin_ledger.rs` — GL/admin ledger reads and writes through the mounted routers.
- `report_transcripts.rs` — frozen report/chrome transcript bytes.
- `route_contract.rs` and `shell.rs` — mounted route contract (method/path/channel/authn agree with `routes-policy.json`) and the CLI surface.
- `pg-workers/tests/outbox_read_model_pg.rs` — strict `REQUIRE_DB_TESTS=1` live-PG outbox read-model test; after SQL assertions and rollback it prints the exact structured marker `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2` (builder-authored, procedural evidence per C-62).
- `pg-deploy-plan/tests/planner_expected_plan.rs` (+ `tests/fixtures/expected_plan/{example.env,example.plan.json}`) — executable planner projection fixture (compute services/ports/SSH hosts, database identity, backup daemon).
- `pg-guard/tests/resolver_contract.rs`, `pg-report-engine/tests/spec_hash_contract.rs`, `pg-spec-importer/tests/{schema_issue_contract,transcript_golden}.rs` — Rust-owned contract replacements for the removed migration-comparison tests.
- DB-backed `SERVER_PDF` 501 handler tests: `core-rs` `routes/admin_report_engine/tests.rs` (`admin_server_pdf_render_mode_returns_501_server_pdf_not_configured`) and `routes/merchant/report_writes.rs` (`merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured`), real handlers against scratch PostgreSQL.
- WP-17 named DB tests: `admin_operations::tests::attempt_detail_projects_enum_columns_as_text`, `admin_operations::tests::transaction_list_filters_by_link_id` (`core-rs`) and `pg-flow-engine/tests/adapters_db.rs::slot_commit_increments_attempt_group_success_count_once` (409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` on the second success).

The crate's own module tests are the bulk of the route coverage: every mounted handler family has contract/HTTP tests in `bins/core-rs/src/routes/**` (admin commerce/ledger/operations/AML/system/report engine/academy, merchant, checkout, sandbox, search, health and the Evolution routes). The generated `routes-policy.json` is checked by `core-rs routes check` (672 routes).

### 3.3 Edges, Fake Rails and sandbox

| Component | Location | Evidence |
| :--- | :--- | :--- |
| `admin-edge` | `bins/admin-edge/src/**` | Contract translation, strict schemas, uploads/limiters/LAN guard, sandbox catch-all, mounted route-contract checks |
| `merchant-edge` | `bins/merchant-edge/tests` + src | Forwarding, mTLS handshake, inventory, security/sandbox, token v1/v2 validation |
| `checkout-edge` | `bins/checkout-edge/tests` | Zero-trust matrix, mTLS, inbound decompression, SSE, certificate/return, sandbox inspector |
| Fake Rails | `bins/fake-rails-rs/tests` + src | 20 rails, OTP/redirect/widget/card flows, accounts/clearing/statements, chaos, portal auth/JWT/SSE, webhook signing, golden PRNG; generated manifest runtime contract tables; `tests/postgres.rs` 13 real-PG store tests + 1 portal/session PG test (migration, lifecycle/refunds/statements, idempotency/concurrency, restart/plane isolation, credentials, rollback); `tests/provider_conformance.rs` 12 pass executing every endpoint of all 20 manifests through `/providers/{provider}/v1/*`; `tests/http.rs` 47 pass; lib 168 pass |
| Sandbox control | `core-rs` sandbox routes + edge proxies | Pool selection, plane fences, seed/reset, inspector, mirror routes |

### 3.4 Storage, backups and object storage

- `pg-db/tests/live_pg.rs` — migrations, pools, list query/cursors, replica routing, leader election and schema gates.
- `pg-ledger/tests/live_pg.rs` — balanced entries, gapless per-shard sequences, idempotent replay, wallet shard-0 routing, bounded reads, checkpoint/parity/GAP detection, system equation, CAS repair and outbox behaviour.
- `pg-workers/tests/{db_workers,remaining_workers}.rs` — checkpoint worker, outbox relay/parking/pruning, inbound claims, monitor cases, retention, statement schedules, webhooks, regulatory drafts and deadline stages.
- `bins/backup-daemon-rs/tests` — pg-native full/delta/WAL, S3 + SSH/rclone tiers, PGBKv2 envelope, queue/idempotency, catalog, mTLS roles, per-plane object-storage backup manifest/escrow/restore-objects (`object_storage_manifest_test.rs` 5), restore drills, plus live PostgreSQL 18 PITR tests (`live_pg18_pitr*.rs`) and the opt-in two-host lab.
- `bins/object-storage-daemon-rs` — plane-prefixed `/v1/planes/{PLANE}/*` routes, legacy default plane, `fsck`, ACL/plane isolation; 18 tests cover HTTP, traversal, trash/purge, checksum and multi-plane mTLS.
- `pg-objstore` — 35 unit + 1 golden: `pgos2` plane-bound AAD/HKDF KEK isolation, legacy `pgos1` matching-plane read, GC/retention, sniff, remote client.
- `wal-fetch` — WAL segment fetch and S3/SSH fallback.

### 3.5 Deploy, lab and stress tooling

- `pg-deploy-config` (118 tests) and `pg-deploy-plan` (284 tests): typed `deploy.env.example`, validation, host planning, storage/systemd/Nginx/MinIO/observability renderers, PKI/firewall, provider policy/attestation, per-plane object-storage/backup, Fake Rails PG store, provisioner plans.
- `pg-provider-policy` (7 tests): deployment × plane × provider class matrix, outbound destination evaluation, testing-server Ed25519 attestation sign/verify/rotation.
- `pgctl` tests: config import/validate, schema/plan/release/SSH/install, PKI, storage, provisioners, secrets, `local`, semantic `sandbox sync`, `lab` and `stress` commands (the former TypeScript handover CLI was removed in the R8 cleanup).
- `bins/pgctl/tests/ci_workflows.rs` and the in-file tests cover the CLI surface; the lab/stress assertion engines are exercised against scripted transports, not live hosts.

### 3.6 Golden and frozen vectors

`backend-rs/tests/golden-vectors/MANIFEST.sha256` freezes 55 files, including:

- 18 report/merchant/chrome transcript files and prompt fixtures.
- `routes.json`, `edge-routes.json`, `error-codes.json` and `env-schemas.json`.
- Money/decimal, FNV, vault, webhooks, canonicalisation, JS key order/dates, cursor, MFA, session JWT, bcrypt, audit hash, flow transitions, outbox payloads, screening, transforms, PGBKv2, pgos1 and academy exam vectors.

`sha256sum -c tests/golden-vectors/MANIFEST.sha256` is a CI step; the Rust golden tests open the TypeScript-produced payloads and compare byte-for-byte.

### 3.7 Live-shadow runner (former migration-comparison fixtures removed)

- `backend-rs/tools/live/run.ts` starts the release binaries against scratch PostgreSQL 18 + Redis, then drives `collection.ts` through internal mTLS and the edge listeners. The 2026-06-01 run served 32/32 requests. The former dual-database migration-comparison fixtures and ledger were removed in the 2026-12-23 R8 cleanup; real money/backup/storage parity checks remain.

### 3.8 Frontend and shared UI

| Suite | Evidence |
| :--- | :--- |
| `@pg/ui` | 29 test files (incl. provider-identity and recent governance/overlay tests): token contracts, Vapor components, table/filters/expansion, overlays and stack z-rank, inputs/autocomplete/date sheet, charts, governance audit UI-01..UI-11; `ui:test` 459 pass |
| `tests/unit` | 62 files at 2026-12-17 (680 pass): authority maps, security allow-lists, i18n gates, guide/academy content, report SDK mirror/styles, UI polish CSS, provider contracts, sandbox-provider UI/seed-wiring, CI content/Playwright gates and system-finalization contracts |
| `admin-front` | 12 unit/content files (71 unit + 3 content tests): content completeness, report SDK client, Vapor render reactivity, dashboard/disputes models, MonitorTable props, session token, provider identity |
| `merchant-front` | 3 content/unit files (23 tests): content completeness, landing content, session token |
| `checkout-front` | type-check/build only; Playwright covers checkout project |
| `fake-rails-front` | 3 files, 26 unit tests; mocked Playwright 28 portal + surface pass |
| Playwright | 41 admin, 8 merchant, 4 checkout and 6 exhaustive specs (including `exhaustive-fake-rails-portal.spec.ts`); mocked APIs; audit-closure run: admin+merchant+checkout 176 passed / 11 live skips, fake-rails exhaustive 28 pass |

### 3.9 Part Wall UAT and Companion

- `uat-studio/test/l5-server.test.ts` — server contract, loopback/host guard, `uat_sid` session + `x-pg-uat-csrf` CSRF, headers/limits, redaction matrix, SQLite v2 schema and no old runs routes.
- `uat-studio/test/l5-datalab.test.ts` — 3 Data Lab actions (`prepare-case-a`, `reset-case-a`, `find-case-b`) with live per-session preflight, confirmation phrases, request order/body, canonical lookup, redaction and SQLite logs.
- `uat-studio/test/l5-verifiers.test.ts` — 40 verifier ids, status vocabulary (`PASSED`/`FAILED`/`BLOCKED`/`NOT_VERIFIED`), `VERIFIER_NOT_FOUND`/`INVALID_PARAMS`/`NOT_VERIFIED`, read-only ProductClient and param validation.
- `uat-studio/test/l5-catalog.test.ts` — 42 routes, exact authored content vs `design/16-uat-redesign/build/screens/**` and `data/**`, link map, terms, recipes, predictions, states/notes/help and bilingual chrome.
- `uat-studio/test/l5-i18n.test.ts` — EN/AR locale toggle/persistence, RTL chrome, LTR body, 47/47 chrome label completeness.
- `uat-studio/test/l5-no-parity.test.ts` — banned old parity/18-act strings absent from active UAT source/README/package.json and old catalogue/server/view/test files absent.
- `tests/unit/guide-academy-contracts.test.ts` — L5 Part Wall contract (`{screens:42, steps:18, areas:18, actions:3, verifiers:40}`, 18 areas, 3 Data Lab actions, ≥184 terms, banned old strings absent).
- Gate scripts under `design/16-uat-redesign/build/gates/`: `gate-01` server contract, `gate-02` security/redaction, `gate-03` live Data Lab, `gate-04` live verifiers, `gate-05` product fixes, `gate-06` R8 boundary, `gate-07` UAT build/tests, `gate-08` content conformance, `gate-09` Chromium browser, `gate-10` Phase 5 evidence (not Phase 4), `gate-11` verifier contract, `gate-12` R8 replacement tests. Total current UAT unit suite: **76 tests / 6 files / 5,784 expect() calls** (2026-12-23).
- `companion-app/tests` — 72 tests across content integrity, markdown, offline search, lab scoring, signed updates, transform parity, crypto parity and the Evolution policy simulator.

### 3.10 Counts and inventory caveats

The generated `project-design/appendices/test-inventory.md` lists 964 files and 6,275 literal declarations, but 29 of those files are `companion-app/node_modules/**` (114 declarations). Excluding `node_modules`, the inventory is 935 files / 6,161 declarations across Rust and TypeScript. The executed Rust count is 5,301 because a declaration can expand into a matrix and some suites are ignored/skipped. Do not treat the inventory total as a pass count.

### 3.6 Provider redesign and audit-closure suites (2026-12-17)

| Suite | Path | Scope |
| :--- | :--- | :--- |
| Provider policy | `backend-rs/crates/pg-provider-policy/src/lib.rs` | exhaustive deployment environment × execution plane × provider source/environment matrix, legal pairs, destination policy, Ed25519 attestation sign/verify/decode/rotation overlap |
| Core policy/fence/seed/workers | `backend-rs/bins/core-rs/src/{security/plane_fence.rs,config.rs,auth.rs,routes/admin_gateways/**,routes/admin_writes/catalog.rs,routes/checkout/**,routes/sandbox/**,routes/merchant/object_storage.rs,worker_ports/**}`, `tests/{seed_base_db,seed_sandbox_providers_db,migrate_pg,shell,worker_remediation}.rs`, `src/synthetic_seed/**` | boot policy/attestation fingerprint/key-id/expiry checks, HTTP gateway create/patch refusal matrix, provenance and provider identity across APIs/search/pay/inbound, 20-family Sandbox AND attested testing-server Live provider seed (`seed testing-live-providers`) with independent plane-bound control-API/Vault credentials/operator preservation/production+unattested refusal/idempotency, verified-policy synthetic seeder (DB plane/allow_fake_rails, emulated baseline pre-flight, plane-aware generators, HTTP/internal-CA HTTPS sync), refund/settlement/worker remediation, per-plane object storage, sandbox mirror/maker-checker/session invalidation |
| Flow executor/guard/importer | `backend-rs/crates/pg-flow-engine/src/{policy,step}.rs`, `tests/{egress_policy,gateway_contract,step_executor}.rs`, `pg-guard/tests/resolver_contract.rs`, `pg-spec-importer/tests/**` | `evaluate_outbound_target` egress policy (heuristics removed), canonical provider statuses/required outputs/refund contract/idempotency, inbound correlation/credential/IP binding, route-resolver contract checks, explicit importer classification/plane filtering/stable 400s and simulator INITIATE mapping |
| Fake Rails backend | `backend-rs/bins/fake-rails-rs/src/{provider_auth,idempotency,lifecycle,plane,migrations,sql_compat,contracts,redact,statements,config,portal,webhook,automation}.rs` inline tests, `src/bin/fake-rails-load.rs`, `tests/http.rs` (47), `tests/postgres.rs` (13 real-PG), `tests/portal_postgres.rs` (1), `tests/provider_conformance.rs` (12), `tests/golden_prng.rs` | dedicated PostgreSQL store (bounded writer/read pools, row locks, migrations/readiness/restart/plane/credentials/rollback), generated manifest contract runtime tables (auth families/validation/transitions/OTP/hold/reversal/dispute/idempotency/statements/webhook signing with per-credential secret/RSA public key), atomic auto-approval/webhook claim lease, all-20-manifest HTTP conformance, plane-scoped handshake transaction counts/`executionPlane` and bulk-seed storage, revocable portal sessions/cookie/CSRF/multi-user roles, redaction, exact-money statements and load/soak harness |
| Workers/reconciliation | `backend-rs/crates/pg-workers/tests/worker_remediation.rs`, `bins/core-rs/tests/worker_remediation.rs`, `pg-workers/src/{inbox,expiry,poll,platform_workers/**}`, `pg-domain-recon/src/{mt940,camt053}.rs` | real `LedgerScenarioPoster` settlement/fee-variance posting, inbound v2 leases/dynamic flag drain/dedupe, background-job lease fencing/attempt recovery, atomic expiry/poll terminal transitions, scoped statement matching/ambiguous/chargeback lock, strict statement/MT940/CAMT.053 parsing, effective-dated settings, lifecycle/compliance gates |
| Object storage/backup D-27 | `backend-rs/crates/pg-objstore/src/{plane,pgos1}.rs`, `bins/object-storage-daemon-rs/src/main.rs`, `bins/backup-daemon-rs/tests/object_storage_manifest_test.rs`, `bins/core-rs/src/routes/{admin_extras/**,merchant/object_storage.rs,sandbox/writes.rs}` | per-plane physical roots/API/plane ACL, `pgos2` plane AAD/HKDF KEK, plane-scoped GC/trash/fsck/GC claim recovery, sandbox maintenance refusal/reset cleanup, per-plane backup repositories/v2 manifests/escrow/`restore-objects`/drills, migration 81 (schema 52; migration 82 adds schema 53 tolerance) triggers |
| Deploy/launchers/CI | `backend-rs/crates/pg-deploy-config/src/{policy,validate,model,problem,import_env}.rs`, `pg-deploy-plan/src/{plan,service_env,firewall,nginx,verify,object_storage,backup_daemon}.rs`, `pgctl/src/{attestation,cli,commands_local,orchestrate,sandbox_sync,commands_verify}.rs`, `tests/unit/{sandbox-provider-seed-wiring,ci-content-playwright-gates}.test.ts` | testing-server policy/attestation/rotation/fingerprint, mandatory Fake Rails/Sandbox planning, dedicated Fake Rails PostgreSQL store/SSL/provider credentials, Stage 13a Sandbox seed + Stage 13b opt-in Live testing emulator seed + Stage 13c synthetic ordering in `pgctl up`/launchers, strict verify (20 Live emulated families/routes/LIVE credentials when enabled, zero otherwise), semantic sync excluding gateways, per-plane vault/backup env, provider-contract/content/Playwright CI gates, Stage 13d always-run `admin seed-uat` + Stage 13e UAT credential/unit deployment (root-owned 0400 LoadCredential files, inline env, no tracks) |
| Provider contracts | `tests/unit/provider-contracts.test.ts`, `scripts/provider-contracts/{build,runtime}.ts`, generated `docs/providers/**`, `provider-contracts/**` | 20 manifest schema/reference validation, descriptor/blueprint coverage, 321 generated files drift `--check` (including Arabic provider manuals), embedded Rust runtime contract generation and conformance; Arabic overview/getting-started/authentication/errors plus Arabic portal/glossary |
| Frontend/portal | `packages/ui/test/provider-identity.test.tsx`, `tests/unit/sandbox-provider-ui.test.ts`, `tests/e2e/checkout/pay.spec.ts`, `tests/e2e/exhaustive/exhaustive-fake-rails-{portal,surface}.spec.ts`, `fake-rails-front/tests/{catalogue,helpers,session-auth}.test.ts` (26), `admin-front/src/pages/__tests__/providerIdentity.test.ts`, `merchant-front` content tests | provider normalisation/badges/banners, explicit immutable classification/wizard/importer/credential verification/lossless saves, checkout per-rail provider badge/test-mode notice/server-gated inspector, merchant mirror/plural health/accounts summary, Fake Rails tester portal rebuilt (26 unit tests, 28 mocked Playwright pass, local live-backend smoke), shared `@pg/ui` `dc` factory guard, Guide/Academy/UAT/Companion content contracts |

## 4. Mapping the historical suites

| Historical suite | Current evidence |
| :--- | :--- |
| 01 Schema | `pg-db/tests/live_pg.rs`, `core-rs migrate_pg`, `schema check-sql-objects/snapshot/codegen`, schema boot gate |
| 02 Ledger | `pg-domain-ledger`, `pg-ledger` unit + live suites, `admin_ledger`, invariant/shard/repair cases |
| 03 Transforms/crypto | `pg-crypto` golden tests, `pg-flow-engine` transform matrices, `pg-domain-auth` crypto |
| 04 Rail engine | `pg-flow-engine`, `pg-guard`, Fake Rails rails/flows, checkout edge/routers |
| 05 API matrix | Core route module tests, three edge inventory/contract/HTTP tests, `routes check` |
| 06 Concurrency | `pg-ledger` shard locks, `pg-workers` serial DB group, 1,000-concurrent confirm, checkout zero-trust |
| 07 Workflows | `pg-gov-exec`, `pg-workers`, `pg-domain-recon/comms/academy`, compliance/report suites |
| 08 Security/edge | Edge security tests, `pg-egress` (SSRF/redirect/DNS pinning), `pg-http` headers/limits, `pg-mtls` |
| 09 Storage/backup | `pg-db`, `pg-ledger`, `pg-workers`, backup-daemon live PITR, object-storage daemon |
| 10 UI surface | `@pg/ui`, root Vitest, Playwright exhaustive surface and page specs |
| 11 E2E/seeder/deploy | `core-rs synthetic_seed`, `pgctl` lab/stress, live-shadow, opt-in Playwright journeys |

The mapping is thematic. There is no numbered directory mapping to reproduce, and the old suite names must not be cited as current paths.

## 5. Contracts and invariants

1. **Rust is the backend authority.** Backend behaviour is proven by Rust unit, HTTP and live-database tests, not by mocked UI.
2. **A file name is not a count.** Matrix tests expand inside one declaration; report the executed count.
3. **Skipped is not passed.** DB and live suites must name their skip reason; CI uses `REQUIRE_DB_TESTS=1`.
4. **Mocked UI tests prove rendering, not behaviour.** They must not be cited as payment-flow evidence.
5. **Frozen vectors are immutable.** Update them only with a deliberate contract change and a regenerated manifest.
6. **The generated inventory is advisory.** It currently includes `node_modules`; the executed counts are authoritative.

## 6. Operational usage

```bash
# One Rust crate
cd backend-rs && cargo test -p pg-ledger

# One core HTTP/live suite
cd backend-rs && PG_TEST_DATABASE_URL=... cargo test -p core-rs --test evolution_e2e

# One edge
cd backend-rs && cargo test -p checkout-edge

# Golden vectors
cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256

# Frontend layers
(cd packages/ui && bun run test)
(cd tests && bun run test:unit && bunx playwright test)

# Live-shadow
bun backend-rs/tools/live/run.ts

# Story UAT and Companion
(cd uat-studio && bun test && bun run build)
(cd companion-app && bun run content:check && bun run typecheck && bun test)
```

## 7. Status and deviations

### Implemented

- Rust domain, engine and HTTP suites with live PostgreSQL coverage; integrated audit-closure `cargo test --workspace` green on fresh PostgreSQL 18 + Redis (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored).
- Three edge suites, Fake Rails (incl. 12 real-PG store tests + 1 portal/session PG test and all-20-manifest conformance), per-plane object-storage/backup daemon tests.
- Frozen golden/transcript/route vectors and the live-shadow matrix.
- Shared UI, root Vitest 62 files/681 tests, Playwright scope walkers/portal 176+28 pass, UAT and Companion suites; CI content/Playwright gates.

### Partial

- Playwright is geometry/navigation-heavy and API-mocked.
- The live journeys are opt-in; external official-provider/attested testing-server live certification is `BLOCKED_EXTERNAL`.
- The lab and stress harnesses have unit coverage but no recorded live run.
- The generated inventory includes `node_modules` noise.
- Provider docs include Arabic overview/getting-started/authentication/errors for all 20 (full manuals remain English); optional XLSX statement parsing is unavailable by documented decision (UI/API reject it); no live multi-host deploy or automated live-stack browser journey is recorded.

### Missing / deferred

- Browser journeys without mocks for the F1–F5 admin/merchant/checkout write flows.
- A CI restore drill and a fail-on-skip UI policy.
- A deep-search and throughput benchmark (see `testing.benchmarks`).

### Known bugs / risks

- **False confidence:** a green mocked Playwright run says nothing about the backend.
- **Documentation drift:** old suite names/counts still appear in historical design files; they are not current.
- **Inventory noise:** do not quote 6,275 as a pass count.

## 8. Verification and tests

UAT Studio is now The Part Wall L5 (2026-12-23): 76 tests across 6 files / 5,784 expect() calls; gate scripts `gate-01`..`gate-12` under `design/16-uat-redesign/build/gates/`; root L5 contract in `tests/unit/guide-academy-contracts.test.ts`; R8 replacement tests `route_contract.rs`, `planner_expected_plan.rs` (+ fixture), `resolver_contract.rs`, `spec_hash_contract.rs`, `schema_issue_contract.rs`, `transcript_golden.rs`, `outbox_read_model_pg.rs` and the DB-backed SERVER_PDF 501 handler tests. Historical counts from the 2026-12-17 audit-closure integrated verification: `cargo fmt --all --check`, workspace clippy `-D warnings`, fresh PostgreSQL 18.7 + Redis `cargo test --workspace --no-fail-fast -- --test-threads=1` exit 0 (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored; includes `fake-rails-rs` PostgreSQL 12 and provider conformance 12), deploy crates (121/289+3/7/546+4), `core-rs migrate lint` 82/0 failing, `routes check` 672, schema gates 544/0/0, golden manifest OK, provider contracts `build --check`, UI audit 0 (467/302), `ui:test` 459, four portal builds/type-checks, admin 71+3 unit, merchant 23 content, fake-rails 26 unit, root Vitest 62 files/681 tests, mocked Playwright 176 passed/11 live skips + fake-rails 28 pass, UAT 10 tests/6,418 assertions, Companion 72 tests. Historical 2026-12-02 counts (5,301 Rust tests / 437 `@pg/ui`, etc.) are superseded by these. The commands in section 6 reproduce each layer.

## 9. Source references

### Design sections

- `design/05-testing/master_exhaustive_test_plan_for_opencode.md` sections 1–13 (historical).
- Historical Rust port design documents were removed in the 2026-12-23 R8 cleanup; the UAT redesign gates live under `design/16-uat-redesign/build/gates/`.
- `design/15-system-finalization/00_full_system_finalization_plan.md`.

### Code paths

- `backend-rs/crates/**`, `backend-rs/bins/**`
- `backend-rs/tests/golden-vectors/**`
- `backend-rs/tools/live/**`
- `tests/**`, `packages/ui/**`, `uat-studio/**`, `companion-app/**`

### Generated appendices

- `project-design/appendices/test-inventory.md`
- `project-design/appendices/api-route-matrix.md`

## 10. Change history

- 2026-11-03: initial catalog.
- 2026-12-02: rewritten for the Rust-only workspace; removed the retired TypeScript test paths; added F1–F5, golden/contract and UAT/Companion layers.

- 2026-12-17 — Provider policy/identity/attestation/contract/Fake Rails/UI suites added to the catalog; execution counts not re-baselined.
- 2026-12-17 (audit closure) — Catalog updated for fresh-PG workspace green run (181 test-result summaries / 5,908 passed / 0 failed / 10 ignored), Fake Rails PostgreSQL 12 tests, all-20-manifest conformance 11, egress/gateway-contract/resolver-contract/worker-remediation/seed DB tests, D-27 plane/backup tests, deploy 121/289+3/7/546+4, root Vitest 62/681, fake-rails 26 unit/28 Playwright, admin+merchant+checkout 176 passed/11 live skips, UAT 10 tests/6,418 assertions, Companion 72; external official-provider/attested testing-server certification remains BLOCKED_EXTERNAL and live-stack browser journeys unrecorded.

- 2026-12-19 (round-4 remediation) — Catalog updated for serial workspace 5,949/0/10, Fake Rails PostgreSQL 13, root Vitest 682, live four-portal Playwright 5/5, and remaining unrun/external gaps.

- 2026-12-20 — Added testing-live emulator/bootstrap/synthetic-seed coverage: `core-rs` synthetic_seed 116 unit + DB COMPACT fixture; `seed_sandbox_providers_db` 2 tests (Sandbox parity + Live testing-server seeding/idempotency/guards/audit); `fake-rails-rs` handshake plane resolution/counting and bulk-seed plane isolation; `pg-egress` context extra-header token/gateway propagation and `pg-flow-engine` emulated-plane selection; `pg-deploy-config` 123; `pgctl` 553 (config validation, stage wiring, verification 20-row expectations); root Vitest `sandbox-provider-seed-wiring` 3 pass. Local single-host update deployment verification recorded in `TRACKER.md`; destructive fresh/`--force-fresh` verification remains pending explicit approval.

- 2026-12-23 — UAT redesign (WP-15): replaced 18-act/10-test UAT counts with The Part Wall L5 (42 routes, 18 wall actions, 18 areas, 3 Data Lab actions, 40 verifiers; 76 tests / 6 files / 5,784 expect calls); renamed the migration-comparison tests to `route_contract.rs`, `resolver_contract.rs`, `spec_hash_contract.rs`, `schema_issue_contract.rs`, `transcript_golden.rs`; added `planner_expected_plan.rs` + fixture, `outbox_read_model_pg.rs` (exact structured marker), DB-backed SERVER_PDF 501 handler tests and WP-17 named DB tests; removed deleted parity-fixture/live-runner ledger references; added the `design/16-uat-redesign/build/gates/` gate scripts and root L5 contract test.

## 2026-12-28 — Admin detail pages remediation

Updated existing suites for the new standalone detail routes and tables: `tests/e2e/admin/adjustment-reversal.spec.ts` (detail page instead of drawer), `tests/e2e/admin/approvals-subjects.spec.ts` (cash-out `?open=` redirect to detail page), `tests/e2e/admin/transactions-inspect.spec.ts` (dedicated link-detail mock, "Open payment attempt" action), `tests/unit/wallet-details.test.ts` (eight wallet tabs + legacy `links` bookmark), `tests/unit/ledger-ops-ledger.test.ts` (`AdjustmentDetail` link target), `tests/unit/drawer-single-column.test.ts` (removed list drawers), `tests/unit/evolution-contracts.test.ts` (675 core routes), `tests/unit/frontend-security-admin.test.ts` (`finance:read` alias), `tests/unit/guide-content.test.ts` (new detail routes in the Guide context map) and `tests/unit/i18n-catalogue.test.ts` (246 new Arabic detail-page keys). Backend tests updated in `core-rs` (`admin_commerce::tests::every_route_is_an_admin_staff_session_with_no_body`, 18 routes; application summary/payment-link detail/GL shard pagination assertions).
