---
id: testing.suites
title: Test Suite Catalog
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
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
  - backend-rs/bins/backup-daemon-rs/tests
  - backend-rs/bins/object-storage-daemon-rs/src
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
  - design/14-rust-port/08_verification_benchmarks_and_cutover.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/bins/core-rs/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-workers/tests
  - backend-rs/crates/pg-report-engine/tests
  - backend-rs/bins/merchant-edge/tests
  - backend-rs/bins/checkout-edge/tests
  - backend-rs/bins/backup-daemon-rs/tests
  - backend-rs/bins/pgctl/tests
  - tests/unit/system-finalization.test.ts
  - tests/unit
  - tests/e2e
  - packages/ui/test
  - uat-studio/test
  - companion-app/tests
gaps:
  - The 2026-12-17 provider redesign added provider policy/identity, attestation, seed and provider-contract suites (listed in §3.6); follow-up added the all-20-manifest Fake Rails HTTP conformance suite (`tests/provider_conformance.rs`), config attestation and HTTP gateway-policy negative tests, Sandbox seed wiring tests, checkout help drawer Playwright coverage and a local live-backend Fake Rails portal smoke.
  - Official-provider sandbox E2E, attested testing-server live runs and an automated live-stack Fake Rails portal journey remain unrecorded; the rebuilt portal has unit, mocked-API Playwright and local live-backend smoke coverage.
  - The historical eleven numbered suites and the 38,500-assertion target do not exist after the TypeScript retirement; this catalog maps their intent to the Rust and frontend layers that exist now.
  - Playwright suites mock every API through `tests/e2e/fixtures.ts`; they prove rendering and navigation, not backend behaviour.
  - Only `tests/e2e-live/live.spec.ts` and the opt-in cross-service journey use a real stack, and the former commits default credentials.
  - The multi-machine lab and deploy stress suites are unit-tested only; no live certification run is recorded.
  - The generated test inventory includes `node_modules` rows under `companion-app`; use the executed counts in §3.10.
---

# Test Suite Catalog

## 1. Purpose and scope

This part catalogues the suites that exist in the Rust-only tree, what they exercise, which need PostgreSQL/Redis/browsers/live hosts, and how they map to the historical exhaustive plan.

It does not define the strategy (`testing.strategy`), the fixtures (`testing.fixtures`) or the performance/lab harnesses (`testing.benchmarks`, `testing.multi-machine-matrix`, `testing.deploy-stress`).

## 2. Historical plan and current authority

The old design specified eleven suites: schema, ledger, transforms/crypto, rail engine, API matrix, concurrency, workflows, security/edge, storage/backup, UI surface and cross-service E2E, targeting 38,500 assertions. The plan was written for the retired TypeScript test tree, which no longer exists. Its intent survives in the Rust layers below; its counts and paths do not.

Current totals (2026-12-02):

| Layer | Executed evidence |
| :--- | ---: |
| Rust workspace (`cargo nextest --workspace`) | 5,301 passed / 3 skipped / 0 failed |
| Rust doc tests | pass |
| Root Vitest (`tests/unit`) | 60 files at 2026-12-17 (570 tests recorded at the 2026-12-02 gate) |
| `@pg/ui` | 29 test files (incl. `provider-identity.test.tsx`) |
| Companion (`companion-app/tests`) | 72 passed / 8 files |
| UAT Studio | 7 passed / 2 files |
| Playwright | 46 specs (mocked unless `E2E_LIVE=1`) |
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
| Reporting and compliance | `pg-report-engine`, `pg-compliance`, `pg-office` | Transcripts, spec hash parity, XSD compiler, XML/XLSX/DOCX generation, templates |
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
- `inventory_parity.rs` and `shell.rs` — route inventory parity and the CLI surface.

The crate's own module tests are the bulk of the route coverage: every mounted handler family has contract/HTTP tests in `bins/core-rs/src/routes/**` (admin commerce/ledger/operations/AML/system/report engine/academy, merchant, checkout, sandbox, search, health and the Evolution routes). The generated `routes-policy.json` is checked by `core-rs routes check` (653 routes).

### 3.3 Edges, Fake Rails and sandbox

| Component | Location | Evidence |
| :--- | :--- | :--- |
| `admin-edge` | `bins/admin-edge/src/**` | Contract translation, strict schemas, uploads/limiters/LAN guard, sandbox catch-all, mounted inventory parity |
| `merchant-edge` | `bins/merchant-edge/tests` + src | Forwarding, mTLS handshake, inventory, security/sandbox, token v1/v2 validation |
| `checkout-edge` | `bins/checkout-edge/tests` | Zero-trust matrix, mTLS, inbound decompression, SSE, certificate/return, sandbox inspector |
| Fake Rails | `bins/fake-rails-rs/tests` + src | 20 rails, OTP/redirect/widget/card flows, accounts/clearing/statements, chaos, portal auth/JWT/SSE, webhook signing, golden PRNG; `tests/provider_conformance.rs` loads all 20 manifests, resolves every endpoint to a mounted handler and calls every endpoint through `/providers/{provider}/v1/*` (no unknown-route/gateway, no 5xx) |
| Sandbox control | `core-rs` sandbox routes + edge proxies | Pool selection, plane fences, seed/reset, inspector, mirror routes |

### 3.4 Storage, backups and object storage

- `pg-db/tests/live_pg.rs` — migrations, pools, list query/cursors, replica routing, leader election and schema gates.
- `pg-ledger/tests/live_pg.rs` — balanced entries, gapless per-shard sequences, idempotent replay, wallet shard-0 routing, bounded reads, checkpoint/parity/GAP detection, system equation, CAS repair and outbox behaviour.
- `pg-workers/tests/{db_workers,remaining_workers}.rs` — checkpoint worker, outbox relay/parking/pruning, inbound claims, monitor cases, retention, statement schedules, webhooks, regulatory drafts and deadline stages.
- `bins/backup-daemon-rs/tests` — pg-native full/delta/WAL, S3 + SSH/rclone tiers, PGBKv2 envelope, queue/idempotency, catalog, mTLS roles, object-storage backup manifest, restore drills, plus live PostgreSQL 18 PITR tests (`live_pg18_pitr*.rs`) and the opt-in two-host lab.
- `bins/object-storage-daemon-rs` — six `/v1/*` routes and `fsck`; HTTP, traversal, trash/purge and checksum cases in the binary's tests.
- `wal-fetch` — WAL segment fetch and S3/SSH fallback.

### 3.5 Deploy, lab and stress tooling

- `pg-deploy-config` (86 tests) and `pg-deploy-plan` (230 tests): typed `deploy.env.example`, validation, host planning, storage/systemd/Nginx/MinIO/observability renderers, PKI/firewall, provisioner plans.
- `pgctl` (435 declarations): config import/validate, schema/plan/release/SSH/install, PKI, storage, provisioners, secrets, `local`, `sandbox sync`, `lab`, `stress` and `cutover` commands.
- `bins/pgctl/tests/ci_workflows.rs` and the in-file tests cover the CLI surface; the lab/stress assertion engines are exercised against scripted transports, not live hosts.

### 3.6 Golden and frozen vectors

`backend-rs/tests/golden-vectors/MANIFEST.sha256` freezes 55 files, including:

- 18 report/merchant/chrome transcript files and prompt fixtures.
- `routes.json`, `edge-routes.json`, `error-codes.json` and `env-schemas.json`.
- Money/decimal, FNV, vault, webhooks, canonicalisation, JS key order/dates, cursor, MFA, session JWT, bcrypt, audit hash, flow transitions, outbox payloads, screening, transforms, PGBKv2, pgos1 and academy exam vectors.

`sha256sum -c tests/golden-vectors/MANIFEST.sha256` is a CI step; the Rust golden tests open the TypeScript-produced payloads and compare byte-for-byte.

### 3.7 Live-shadow and parity fixtures

- `backend-rs/tools/live/run.ts` starts the release binaries against scratch PostgreSQL 18 + Redis, then drives `collection.ts` through internal mTLS and the edge listeners. The 2026-06-01 run served 32/32 requests; the generated `tools/parity/PARITY.md` records 1,154 `ported` routes and no live-rs rows until a deployment is proven.
- `backend-rs/tests/parity-fixtures` plus `tools/parity/run-ci.sh` replay reads/writes against two databases and compare semantic DB state; this is the dual-database parity gate for cutover.

### 3.8 Frontend and shared UI

| Suite | Evidence |
| :--- | :--- |
| `@pg/ui` | 29 test files (incl. provider-identity and recent governance/overlay tests): token contracts, Vapor components, table/filters/expansion, overlays and stack z-rank, inputs/autocomplete/date sheet, charts, governance audit UI-01..UI-11 |
| `tests/unit` | 61 files: authority maps, security allow-lists, i18n gates, guide/academy content, report SDK mirror/styles, UI polish CSS, provider contracts, sandbox-provider UI/seed-wiring and system-finalization contracts |
| `admin-front` | 12 unit/content files: content completeness, report SDK client, Vapor render reactivity, dashboard/disputes models, MonitorTable props, session token |
| `merchant-front` | 3 content/unit files: content completeness, landing content, session token |
| `checkout-front` | build/typecheck only |
| Playwright | 41 admin, 8 merchant, 4 checkout and 6 exhaustive specs (including `exhaustive-fake-rails-portal.spec.ts`); mocked APIs; four portal projects plus live |

### 3.9 Story UAT and Companion

- `uat-studio/test/catalog.test.ts` — 17 acts, 70 steps, 489 checks, coverage matrices and cross-references.
- `uat-studio/test/server.test.ts` — SPA serving, catalog/run/step/check/defect APIs, dry-run and confirmation guards, export/import.
- `companion-app/tests` — 72 tests across content integrity, markdown, offline search, lab scoring, signed updates, transform parity, crypto parity and the Evolution policy simulator.

### 3.10 Counts and inventory caveats

The generated `project-design/appendices/test-inventory.md` lists 964 files and 6,275 literal declarations, but 29 of those files are `companion-app/node_modules/**` (114 declarations). Excluding `node_modules`, the inventory is 935 files / 6,161 declarations across Rust and TypeScript. The executed Rust count is 5,301 because a declaration can expand into a matrix and some suites are ignored/skipped. Do not treat the inventory total as a pass count.

### 3.6 Provider redesign suites (2026-12-17)

| Suite | Path | Scope |
| :--- | :--- | :--- |
| Provider policy | `backend-rs/crates/pg-provider-policy/src/lib.rs` | exhaustive deployment environment × execution plane × provider source/environment matrix, legal pairs, destination policy, Ed25519 attestation sign/verify/decode |
| Core policy/fence/seed | `backend-rs/bins/core-rs/src/{security/plane_fence.rs,config.rs,auth/sandbox_mirror.rs,routes/admin_gateways/**,routes/admin_writes/catalog.rs,routes/checkout/**}`, `tests/{seed_base_db,migrate_pg,shell}.rs` | boot policy checks, signed/tampered/missing testing-server attestation and `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` matrix in config, HTTP gateway create/patch provider-policy refusals (`shell.rs` against scratch PostgreSQL 18 schema 51), provider-aware APIs/pay summary, Sandbox-only seed, base seed without blueprints, channel execution-plane check |
| Flow executor | `backend-rs/crates/pg-flow-engine/src/step.rs` tests, `tests/**` | emulated Fake Rails pin versus official sandbox HTTPS path and policy rejections |
| Fake Rails backend | `backend-rs/bins/fake-rails-rs/src/{provider_auth,idempotency,lifecycle,plane,migrations,redact,statements,config}.rs` inline tests, `tests/http.rs` (expanded readiness/provider-auth/credential/provider-paths/idempotency tests), `tests/provider_conformance.rs`, `tests/golden_prng.rs` | credentials hashing/rotation/revocation, persisted idempotency replay/conflict, `/providers/{provider}/v1/*` aliases, canonical manifest path aliases, generic `/credential/check`/`/pre-initiate`/`/reversal` operations, all-20-manifest black-box HTTP conformance and descriptor/alias health probes, provider docs endpoints, plane resolution, lifecycle transitions, schema migrations, body redaction, statement CSV, existing rail/chaos tests |
| Deploy | `backend-rs/crates/pg-deploy-config/src/{policy,validate}.rs`, `pg-deploy-plan/src/{plan,service_env,firewall,nginx,verify,portal}.rs`, `pgctl/src/{attestation,commands_local,orchestrate}.rs`, `tests/unit/sandbox-provider-seed-wiring.test.ts` | testing-server matrix/attestation, mandatory Fake Rails/Sandbox validation/planning, per-plane env rendering, firewall/Nginx/PKI/storage/verify changes, Sandbox-only `seed sandbox-providers` wiring in `pgctl up` and both local launchers |
| Provider contracts | `tests/unit/provider-contracts.test.ts`, `scripts/provider-contracts/**`, generated `docs/providers/**`, `backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs` | 20 manifest schema/reference validation, descriptor/blueprint coverage, generated docs/OpenAPI/AsyncAPI drift (`--check`), black-box HTTP conformance of every manifest endpoint against the Fake Rails runtime; `fake-rails-front` Vite plugin bundles docs/provider-contracts for the rebuilt portal |
| Frontend provider identity | `packages/ui/test/provider-identity.test.tsx`, `tests/unit/sandbox-provider-ui.test.ts`, `tests/e2e/checkout/pay.spec.ts`, `admin-front/src/pages/__tests__/providerIdentity.test.ts` | normalisation/glossary/EN-AR catalogues, badges/banners, checkout capability gating and Sandbox help drawer provider/test-mode copy, merchant server summary, mirror route aliases, shared `@pg/ui` `dc` factory guard for every portal; Guide/Academy/UAT content contract tests updated (`tests/unit/{guide-content,guide-academy-contracts}.test.ts`, `uat-studio/test/catalog.test.ts`) |
| Fake Rails tester portal | `fake-rails-front/tests/{catalogue,helpers}.test.ts`, `tests/e2e/exhaustive/exhaustive-fake-rails-{portal,surface}.spec.ts`, `tests/unit/sandbox-provider-ui.test.ts` | 11 unit tests (EN/AR catalogue completeness, markdown/security/format/error helpers), mocked-API Playwright journeys for dashboard, providers/docs, accounts/clearing, scenarios, webhooks, statements, diagnostics/help and login geometry, and a local live-backend browser smoke (loopback `fake-rails-rs` + built portal: login, 20 providers, provider detail docs, accounts, transactions, diagnostics 8/8, scenarios, statements, webhooks, help; no page errors after the shared `@pg/ui` `dc` fix); no automated live-stack portal journey recorded |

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

The mapping is thematic. There is no numbered directory parity, and the old suite names must not be cited as current paths.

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

- Rust domain, engine and HTTP suites with live PostgreSQL coverage.
- Three edge suites, Fake Rails and both daemons.
- Frozen golden/transcript/route vectors and the live-shadow matrix.
- Shared UI, root Vitest, Playwright surface walkers, UAT and Companion suites.

### Partial

- Playwright is geometry/navigation-heavy and API-mocked.
- The live journeys are opt-in.
- The lab and stress harnesses have unit coverage but no recorded live run.
- The generated inventory includes `node_modules` noise.

### Missing / deferred

- Browser journeys without mocks for the F1–F5 admin/merchant/checkout write flows.
- A CI restore drill and a fail-on-skip UI policy.
- A deep-search and throughput benchmark (see `testing.benchmarks`).

### Known bugs / risks

- **False confidence:** a green mocked Playwright run says nothing about the backend.
- **Documentation drift:** old suite names/counts still appear in historical design files; they are not current.
- **Inventory noise:** do not quote 6,275 as a pass count.

## 8. Verification and tests

Counts come from the 2026-12-02 finalization verification (`cargo nextest run --workspace --no-fail-fast`, root Vitest, `ui:test`, companion, UAT). The suite map is derived by inspecting the workspace. The commands in section 6 reproduce each layer.

## 9. Source references

### Design sections

- `design/05-testing/master_exhaustive_test_plan_for_opencode.md` sections 1–13 (historical).
- `design/14-rust-port/08_verification_benchmarks_and_cutover.md`.
- `design/15-system-finalization/00_full_system_finalization_plan.md`.

### Code paths

- `backend-rs/crates/**`, `backend-rs/bins/**`
- `backend-rs/tests/golden-vectors/**`
- `backend-rs/tools/live/**`, `backend-rs/tests/parity-fixtures/**`
- `tests/**`, `packages/ui/**`, `uat-studio/**`, `companion-app/**`

### Generated appendices

- `project-design/appendices/test-inventory.md`
- `project-design/appendices/api-route-matrix.md`

## 10. Change history

- 2026-11-03: initial catalog.
- 2026-12-02: rewritten for the Rust-only workspace; removed the retired TypeScript test paths; added F1–F5, golden/parity and UAT/Companion layers.

- 2026-12-17 — Provider policy/identity/attestation/contract/Fake Rails/UI suites added to the catalog; execution counts not re-baselined.
