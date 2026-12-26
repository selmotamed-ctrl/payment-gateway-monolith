---
id: core.tests
title: Tests and Benchmarks
status: partial
confidence: high
last_verified: 2026-12-23
verified_against: uat-redesign-part-wall-2026-12-23
code:
  - backend-rs/crates/**
  - backend-rs/bins/**
  - backend-rs/tests/**
  - backend-rs/tools/live/**
  - backend-rs/tools/lab/**
  - backend-rs/tools/allocator-bench/**
  - backend-rs/.config/nextest.toml
  - packages/ui/**
  - tests/**
  - uat-studio/**
  - scripts/run-benchmarks.sh
  - scripts/run-exhaustive-suite.sh
  - design/16-uat-redesign/build/gates
tests:
  - backend-rs/crates/**
  - backend-rs/bins/**
  - tests/**
  - packages/ui/test/**
  - uat-studio/**
gaps:
  - Round 4 (2026-12-19) measured the W4 direct ledger benchmark via `pg-bench ledger` (S1/S2 and D1–D5 pass), Fake Rails paired/sustained/mixed benchmarks and the live four-portal Playwright matrix; W1–W3 core checkout benchmarks, W5 SQL profile, W6 500k-row scale, W7 core soak/chaos/SIGKILL, a full W8 SIGKILL drill and co-located Sandbox/Live interference thresholds remain unmeasured.
  - The TypeScript codegen/route-inventory/report-transcript generators were retired with the backend. Golden vectors are frozen and verified by SHA-256; regenerating one is a deliberate reference update, not a tool `--check`, and there is no generated per-route migration-comparison ledger any more.
  - Database and Redis suites skip or return early when the services are absent; only the CI job with `REQUIRE_DB_TESTS=1` fails instead of skipping.
  - The two-host object-storage/restore lab is manual; the automated drill uses an in-memory object repository for the object-storage leg.
  - Playwright suites use preview servers and mocked APIs; live cross-service journeys require the live config/staging profile.
  - No coverage reporting, mutation testing or test-to-design traceability gate.
---

# Tests and Benchmarks

## 1. Purpose and scope

This part documents the verification surface of the repository: what suites exist, what they actually exercise, which suites require PostgreSQL/Redis/browsers/live hosts, which suites skip silently, and which benchmark claims are not backed by executable tests.

It covers:

- the Rust workspace (`backend-rs`): 31 crates and 9 binaries;
- golden vectors, route inventory and the live-shadow/VM lab;
- the live-shadow runner, the VM lab and the allocator benchmark;
- `packages/ui` and the four portals;
- `tests/**` — Playwright E2E and Vitest unit suites;
- `uat-studio`;
- `scripts/run-benchmarks.sh` and `scripts/run-exhaustive-suite.sh`.

It does not define product behaviour. It records whether the behaviour described in the other parts has executable proof, and where that proof is weaker than the historical test plan.

## 2. Design intent (extracted and synthesized from ./design)

The historical master exhaustive test plan targets roughly 38,500 test cases/assertions across 11 suites:

1. schema, models, enums, FKs, triggers and indexes;
2. ledger templates, fee bearers, commission hierarchy and a 10,000-iteration money fuzzer;
3. transform pipeline, selectors, URL compiler and crypto lab;
4. 20 gateways × phases × 24 chaos scenarios;
5. API/RBAC/IDOR/schema/mTLS matrix;
6. concurrency, slot locks and multi-worker clusters;
7. onboarding, KYB, AML, disputes, reconciliation and go-live gates;
8. 140 edge cases, 24 STRIDE threats and 15 safeguards;
9. PostgreSQL storage engine, replicas, audit/log DBs, backups and restore drills;
10. full-surface Playwright UI, filter, dialog, RTL/LTR and geometry matrix;
11. cross-service E2E journeys, synthetic seeder and deploy engine.

The 2026-12-02 gate recorded **5,301 Rust tests** (plus 18 doc tests) on a fresh PostgreSQL 18 + Redis, 570 root Vitest tests, 437 `@pg/ui` package tests, 34 admin + 5 merchant + 3 checkout Playwright specs, 7 UAT Studio tests and the portal builds. The 2026-12-19 Round 4 serial run on fresh PostgreSQL 18.7 + Redis is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), **5,949 passed / 0 failed / 10 ignored**; includes Fake Rails PostgreSQL 13, provider conformance 11/12, egress/gateway-contract/worker-remediation/seed DB tests), with 682 root Vitest tests (62 files), 459 `@pg/ui` tests, 31 library crates including `pg-provider-policy`, `fake-rails-front` 26 unit tests, live four-portal Playwright 5/5, and Playwright mocked admin+merchant+checkout 176 passed / 11 live skips plus fake-rails exhaustive 28 pass (spec counts 41 admin / 8 merchant / 4 checkout / 6 exhaustive). The historical assertion target is not a meaningful comparison: the Rust suite is organised by crate and by binary route family, and a matrix loop can contain hundreds of assertions inside one `#[test]`.

The plan's `core-back/test/exhaustive/09-storage-backup/` directory no longer exists; storage and backup coverage lives in the real crates' `tests/` directories and the daemon suites.

## 3. As-built architecture

### 3.1 Workspace test inventory

`cargo test --workspace --no-fail-fast -- --test-threads=1` on fresh PostgreSQL 18.7 + Redis (Round 4, 2026-12-19) is green (**181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,949 passed / 0 failed / 10 ignored**; includes `fake-rails-rs` PostgreSQL 13 tests, provider conformance 11, worker/seed/egress/gateway-contract/resolver-contract tests and the deploy crates); the 2026-12-02 historical baseline was 5,301 passed / 3 skipped / 0 failed across 133 test binaries. Doc tests were run historically (18 doc tests); opt-in lab/PITR tests are `#[ignore]`d and require host PostgreSQL binaries or an explicit database.

| Area | Where | What it proves |
| :--- | :--- | :--- |
| Pure domain/adapter crates | `crates/pg-types`, `pg-crypto`, `pg-search`, `pg-domain-*`, `pg-ledger`, `pg-flow-engine`, `pg-guard`, `pg-gov-exec`, `pg-report-engine`, `pg-compliance`, `pg-office`, `pg-spec-importer`, `pg-objstore`, `pg-deploy-config` | parsers, money/decimal, crypto vectors, report AST/compiler/verifier, guard stages, governance dispatch, schema/deploy planning |
| Database and service crates | `crates/pg-db/tests/live_pg.rs`, `crates/pg-ledger/tests/live_pg.rs` | pool pinning, leader election, list/cursor queries, RLS, outbox/audit UoW, ledger balance/shard/idempotency/repair |
| Core binary | `bins/core-rs/src/**` (unit/integration modules) and `bins/core-rs/tests/*.rs` | route contracts, auth/authority matrices, checkout money path, report routes (including DB-backed SERVER_PDF 501 handlers), search providers, seeder, migration/seed/migrator, route-contract checks |
| Edges | `bins/admin-edge/src/http_tests.rs`, `bins/admin-edge/src/contract_tests.rs`, `bins/merchant-edge/tests/**`, `bins/checkout-edge/tests/**` | mTLS refusal, contract translation, limiters, SSE, sandbox mirror, upload guards, error/logger, zero-trust matrix |
| Fake Rails | `bins/fake-rails-rs/tests/**` | 20 rail protocols, chaos, portal/JWT/SSE, accounts/clearing, seeder, CIDR/webhook allowlists |
| Backup daemon | `bins/backup-daemon-rs/tests/**` | config/cron/catalog/queue/server/mTLS, pg-native full/delta/WAL, WAL-G/Barman builders, object-storage manifest/drill, live PostgreSQL 18 PITR |
| Object-storage daemon | `bins/object-storage-daemon-rs` | `/v1/*` routes, traversal refusal, mTLS CN/SAN gate, `fsck` |
| `pgctl` | `bins/pgctl/src/**` | config/plan/release/PKI/storage/provision/lab/stress and `sandbox sync` (dry-run, plan and execute) |
| Golden vectors | `backend-rs/tests/golden-vectors` | 27 top-level JSON files (+18 report-transcript snapshots) / 1,523 cases (FNV, vault, pgos1, PGBKv2, sessions, API tokens, MFA, audit hashes, decimals, JS key order/dates, flow transitions, report transforms, report transcripts, academy exam, screening, templates, webhooks, Redis messages) |
| Contract gates | `bins/core-rs` (`routes`, `schema`, `migrate`), `backend-rs/tests/golden-vectors` | route policy export/check, migration lint, SQL-only-object/snapshot/codegen checks, frozen golden manifest |
| Live shadow | `backend-rs/tools/live` | release binaries on a scratch stack: health, guards, admin/merchant/checkout and object-storage request matrix (32/32 on 2026-12-01) |
| VM lab | `backend-rs/tools/lab/vm` | three Debian guests (`store`, `core`, `backup`) on an isolated L2, snapshots and generated lab configs |
| Allocator bench | `backend-rs/tools/allocator-bench` | system vs mimalloc vs jemalloc (JSON path and peak RSS) |

`backend-rs/.config/nextest.toml` keeps the heavy database families (`remaining_workers`, `db_workers`, `audit_shipper`, `one_thousand_concurrent_confirms`) in a `serial-db` group with `max-threads = 1`; the rest of the workspace runs in parallel. A `REQUIRE_DB_TESTS=1` run fails instead of skipping when PostgreSQL or Redis is absent.

### 3.2 Frontend, portal and UAT suites

- `packages/ui` — 29 test files and a typecheck; includes the governance audit (forbidden raw controls, token usage, overlay ownership), provider-identity and Vapor reactivity regressions.
- `admin-front` — `type-check`, 3 content tests + 38 Vitest tests and a production build.
- `merchant-front` — `type-check`, 23 content tests and a build.
- `checkout-front` — typecheck and build (payer flow covered by Playwright); `fake-rails-front` — typecheck, build, 26 unit tests (`bun run test:unit`: catalogue/helper coverage, readiness/deliveries/security), mocked-API Playwright 28 portal pass + surface geometry and a local live-backend browser smoke.
- `tests/unit` — 62 files / 682 pass (client registries, i18n catalogue, guide/academy content, report SDK mirror, UI authority/route maps, provider contracts, sandbox-provider UI/seed-wiring, CI content/Playwright gates and system finalization static contracts).
- `tests/e2e` — 41 admin, 8 merchant, 4 checkout and 6 exhaustive Playwright specs (including `exhaustive-fake-rails-portal.spec.ts`); `tests/e2e-live/round4-live.spec.ts` exercises the real deployed four portals (5/5 pass in Round 4, login/EN-AR/light-dark/mobile-desktop/no-overflow matrix). `playwright.config.ts` starts the four portal preview servers and mocks the APIs; `playwright.exhaustive.config.ts` covers the admin/merchant/checkout/fake-rails surface matrix; `playwright.live.config.ts` targets a deployed stack.
- `uat-studio` — The Part Wall L5: **76 tests / 6 files / 5,784 expect() calls** (2026-12-23) across `l5-server.test.ts`, `l5-datalab.test.ts`, `l5-verifiers.test.ts`, `l5-catalog.test.ts`, `l5-i18n.test.ts` and `l5-no-parity.test.ts`; the contract is 42 routes, 18 wall actions, 18 areas, 3 Data Lab actions (`prepare-case-a`, `reset-case-a`, `find-case-b`), 40 read-only verifiers, 184 terms, 8 recipes and 47/47 EN/AR chrome keys. `tests/unit/guide-academy-contracts.test.ts` pins the same counts; `design/16-uat-redesign/build/gates/gate-01`..`gate-12` drive the live/content/browser/R8 gates (gate-10 is Phase 5 evidence only).
- R8 replacement tests (2026-12-23): `bins/core-rs/tests/route_contract.rs` (mounted routes match `routes-policy.json`), `crates/pg-deploy-plan/tests/planner_expected_plan.rs` + `tests/fixtures/expected_plan/{example.env,example.plan.json}`, `crates/pg-guard/tests/resolver_contract.rs`, `crates/pg-report-engine/tests/spec_hash_contract.rs`, `crates/pg-spec-importer/tests/{schema_issue_contract,transcript_golden}.rs`, `crates/pg-workers/tests/outbox_read_model_pg.rs` (strict `REQUIRE_DB_TESTS=1`; after its SQL assertions and rollback it prints the exact marker `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2`), the DB-backed `SERVER_PDF` 501 handler tests (`admin_server_pdf_render_mode_returns_501_server_pdf_not_configured`, `merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured`), and WP-17 named DB tests: `attempt_detail_projects_enum_columns_as_text`, `transaction_list_filters_by_link_id` (`core-rs`) and `slot_commit_increments_attempt_group_success_count_once` (`pg-flow-engine/tests/adapters_db.rs`).
- `companion-app` — content check, typecheck, 72 tests and a build.

### 3.3 Schema, migration and route gates

The deploy/CI gate runs:

- `core-rs migrate lint` (83 migrations, 0 failing);
- `core-rs routes check` (672 mounted routes against `routes-policy.json`);
- `core-rs schema check-sql-objects --strict` (544 fingerprinted SQL-only objects), `schema snapshot --check`, `schema codegen --check`;
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`;
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check`.

These gates are what prevents a document count (routes, tables, migrations) from drifting silently.

### 3.4 Performance suites and benchmarks

`scripts/run-benchmarks.sh` is the storage regression runner. It requires one of `DATABASE_URL`, `POSTGRES_TEST_DATABASE_URL` or `STORAGE_TEST_DATABASE_URL`, exits 2 otherwise, sets `REQUIRE_DB_TESTS=1`, and runs:

- `cargo test --release -p pg-db --test live_pg`;
- `cargo test --release -p pg-ledger --test live_pg`;
- `cargo test --release -p core-rs --test migrate_pg --test seed_base_db --test admin_ledger`.

`BENCHMARK_FILTER` narrows the test filter. The runner is a correctness/regression gate; it prints timings but does not archive them or compare against a baseline.

`backend-rs/BENCHMARKS.md` records the measured baselines:

- **BL-1 ledger posting** (TypeScript harness against the production write path): median 1,030 posts/s at 8 posters, 632 at 32, 581 at 128 on the shared host, with p95 18.1 / 170.2 / 796.7 ms and the D1–D5 invariants passing. The Rust harness is not written yet; the Rust acceptance target (S1 ≥ 4,500/s, S2 ≤ 1.0 ms CPU/posting) is unproven.
- **BL-2 storage engine** (TypeScript suite): outbox drain 34.1 ms/1,000, audit chain append+verify 262.1 ms/1,000, Redis Lua velocity 113.6 ms/1,000.
- **BL-3…BL-9** (checkout stress, edge overhead, hot reads, memory, SSE streams, workers, deploy): not measured. BL-8 is partial (the three worker numbers above).
- **Allocator**: mimalloc is 1.02–1.65× faster on the JSON/serde path and peaks 17% lower at load; it is the chosen global allocator.

The TypeScript load harness (`test/load/ledger-load.ts`) is retired with the TypeScript backend, so a Rust ledger load runner is a missing benchmark class.

## 4. Contracts and invariants

- A test that requires PostgreSQL 18 or Redis must skip explicitly when the service is absent. It must not silently pass a mock that claims to prove live behaviour.
- `REQUIRE_DB_TESTS=1` must turn a missing service into a failure, not a skip.
- A live suite must be opt-in and must not be counted as part of the default gate.
- Performance tests must assert a finite upper bound and print the measured value; they must not assert a machine-dependent lower bound.
- Benchmark scripts must fail when no database URL is configured rather than quietly running only pure tests.
- Backup/restore tests that use fake runners must be labelled as unit tests, not restore proofs.
- UI tests that mock APIs prove rendering/navigation behaviour, not backend integration.
- Golden vectors are frozen contracts: the TypeScript generators were retired, so a deliberate wire change must update the Rust reference consumer, the vector and `MANIFEST.sha256` in one change; never hand-edit only the hash or only the vector.
- The canonical verification gate is the repository gate in `AGENTS.md`: project-design build/check, Rust fmt/clippy/test, migrate/routes, golden manifest, `@pg/ui` gates, portal builds, companion and UAT. A green exhaustive runner is not a substitute.
- Skipped database/live suites must be reported explicitly when claiming completion.

## 5. Data / API / config / deployment surface

### Commands

```bash
# Rust workspace (DB suites skip without services)
cd backend-rs && cargo test --workspace
cd backend-rs && cargo nextest run --workspace --no-fail-fast
cd backend-rs && cargo test --workspace --doc

# CI-equivalent database run
DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
AUDIT_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_audit_test \
LOG_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_log_test \
STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379 \
SCHEMA_GATE_DB_TESTS=1 REQUIRE_DB_TESTS=1 EXECUTION_PLANE=LIVE \
cargo nextest run --workspace --no-fail-fast

# Quality and contract gates
cd backend-rs && cargo fmt --all --check
cd backend-rs && cargo clippy --workspace --all-targets -- -D warnings
cd backend-rs && cargo deny check
cd backend-rs && cargo run -p core-rs -- migrate lint
cd backend-rs && cargo run -p core-rs -- routes check
cd backend-rs && cargo run -p core-rs -- schema check-sql-objects --strict
cd backend-rs && cargo run -p core-rs -- schema snapshot --check
cd backend-rs && cargo run -p core-rs -- schema codegen --check
cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256
cd backend-rs && cargo run -p core-rs -- routes export --out bins/core-rs/routes-policy.json

# Storage regression
DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
  ./scripts/run-benchmarks.sh
BENCHMARK_FILTER=pg_ledger ./scripts/run-benchmarks.sh

# Live shadow (release binaries, scratch PostgreSQL + Redis)
bun backend-rs/tools/live/run.ts

# Sandbox reference sync (dry-run by default)
cargo run -p pgctl -- sandbox sync

# VM lab
cd backend-rs/tools/lab/vm && ./up.sh --smoke

# Allocator
cd backend-rs/tools/allocator-bench && cargo bench --no-default-features

# UI and portals
bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test
cd admin-front && bun run test:unit && bun run build
cd tests && bun run test:unit
cd tests && bunx playwright test -c playwright.config.ts
cd tests && bunx playwright test -c playwright.exhaustive.config.ts
cd tests && bunx playwright test -c playwright.live.config.ts
cd uat-studio && bun test
```

### Environment

| Key | Purpose |
| :--- | :--- |
| `DATABASE_URL` | Core test database; also the default for live suites |
| `POSTGRES_TEST_DATABASE_URL` / `STORAGE_TEST_DATABASE_URL` | Alternative test databases |
| `AUDIT_DATABASE_URL` / `LOG_DATABASE_URL` | Dedicated audit/log test databases |
| `STORAGE_TEST_REDIS_URL` | Live Redis suite URL |
| `REQUIRE_DB_TESTS` | Fails instead of skipping when services are absent |
| `SCHEMA_GATE_DB_TESTS` | Enables the schema-enforcement database tests |
| `EXECUTION_PLANE` | `LIVE`/`SANDBOX` for plane-aware tests |
| `SYNTHETIC_SEED_DB_TESTS` | Opts the live COMPACT seeder fixture in |
| `BENCHMARK_FILTER` | Filters the benchmark runner's test selection |
| `BENCHMARK_COLLECTION` / `LAB_*` | Live-shadow filesystem collection, lab credentials |
| `PLAYWRIGHT_CHROME_PATH` | Optional Chromium executable |
| `FAKE_RAILS_*` / `KMS_*` / `OBJECT_STORAGE_*` | Required by live Fake Rails, seeder and object-storage tests |

### Test assets

- `backend-rs/tests/golden-vectors/**` — frozen cross-language vectors and their manifest.
- `backend-rs/tools/live/**` — live-shadow runner and its fixture/collection.
- `backend-rs/tools/lab/**` — VM lab definitions and generated configs.
- `backend-rs/tools/allocator-bench/**` — standalone criterion project.
- `tests/e2e/fixtures.ts` — Playwright API mocking and shared page fixtures.
- `tests/playwright*.config.ts` — mocked, exhaustive and live configurations.

## 6. Operational usage

- Run the smallest relevant crate or route test first, then the workspace gate.
- For a core change, run the focused crate test and `cargo test -p core-rs <module>`; if the change touches the database, run the live test with a throwaway PostgreSQL 18 + Redis and `REQUIRE_DB_TESTS=1`.
- Always state whether PostgreSQL, Redis, Chrome or a live stack were available. A skipped suite is not a passing suite.
- Before claiming exhaustive coverage, run `scripts/run-exhaustive-suite.sh` with a real database and Redis, and report skipped groups.
- For benchmarks, use a dedicated test database and stable hardware. Compare printed values with `BENCHMARKS.md`; do not treat the regression ceilings as service-level objectives.
- For UI changes, run the relevant Playwright project. The default/exhaustive configs use mocked APIs; only the live config proves cross-service behaviour.
- For backup changes, run the daemon suite and, separately, the live pg-native PITR lab; do not describe a fake-runner test as a restore proof.
- Do not add a benchmark that asserts a minimum throughput on shared CI hardware without a recorded baseline and a tolerance policy.

## 7. Status and deviations

### Implemented

- The 2026-12-02 gate recorded a 5,301-test Rust workspace across 30 crates and 9 binaries; the 2026-12-19 Round 4 serial run recorded 5,949 passed / 0 failed / 10 ignored across 181 summaries (31 library crates including `pg-provider-policy`), with live PostgreSQL 18 and Redis coverage.
- Route, schema, migration, SQL-only-object, codegen and golden-vector gates in CI.
- Live-shadow release-binary smoke matrix (32/32 on 2026-12-01).
- Backup daemon unit, mTLS, PGBKv2 and live PostgreSQL 18 PITR tests.
- Object-storage daemon unit/routing/mTLS/`fsck` tests.
- Edge zero-trust, contract and limiter suites for all three BFFs and Fake Rails.
- Frozen golden vectors (27 top-level files + 18 report-transcript snapshots / 1,523 cases, originally cross-language) verified by SHA-256.
- `@pg/ui` governance audit and package tests; four portal builds.
- Root Vitest, Playwright (mocked/exhaustive/live) and UAT Studio suites.
- A storage regression runner and an allocator benchmark.

### Partial

- Database/Redis suites return early when services are absent; only `REQUIRE_DB_TESTS=1` turns that into a failure.
- The exhaustive runner's `--deploy` path and the live Playwright matrix need a real stack and are not part of the default gate.
- The backup restore drill is unit-tested with fake command runners; the pg-native live PITR test is real, but the two-host object-storage/restore drill is manual.
- The `tools/live` runner is a smoke matrix, not a dual-database replay or a sustained load test.
- W4 direct ledger (`pg-bench ledger`) measured S1/S2 and D1–D5 in Round 4; W1–W3 checkout/edge benchmarks, W5 profiler export and W6–W7 scale/soak targets remain unmeasured. Fake Rails paired/sustained/mixed results are in `testing.benchmarks`.

### Missing / deferred

- A Rust BL-1 ledger load harness and BL-3…BL-9 measurements.
- A production-scale (50M–500M record) query benchmark with realistic indexes and data.
- A deep-search benchmark across 21 providers with p95/p99 and partial-rate measurement.
- A live backup/restore benchmark with WAL-G/Barman, real S3, WAL replay and drill verification.
- A multi-node concurrency benchmark for workers, outbox relay, audit shipper and replica reads.
- An automated check that a required database-backed suite actually ran in every CI environment.
- Coverage reporting, mutation testing or a test-to-design traceability gate.
- A benchmark result archive for comparing runs over time.

### Known bugs / risks

- Silent skips can make a green local run misleading; the CI job sets `REQUIRE_DB_TESTS=1`, but a developer run without it does not.
- Golden vectors are frozen historical contracts whose generators no longer exist; a legitimate wire change needs a coordinated Rust reference + vector + manifest update, otherwise the SHA-256 gate blocks it.
- Performance thresholds in the historical TS suites are machine-dependent; the Rust suite has no equivalent latency gates yet.
- Playwright preview servers reuse an existing server, so a stale local preview can serve old assets.
- Fake Rails/backup daemon tests use fakes for some external systems, so protocol/credential mismatches can survive until a live deployment.

## 8. Verification and tests

The verification surface is the suites listed in section 3. The canonical gate is the repository gate in `AGENTS.md`. The final full run on 2026-12-02 reported:

- `cargo nextest run --workspace --no-fail-fast`: **5,301 passed / 3 skipped / 0 failed**;
- `cargo test --workspace --doc`: 18 passed;
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check`;
- `core-rs migrate lint` 59 / 0 failing; `core-rs routes check` 653;
- schema snapshot/codegen/SQL-only-object gates;
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`;
- `ui:audit` 0, `ui:icons:check`, `ui:typecheck`, `ui:test` 437;
- all four portal typechecks and builds; root Vitest (683 at 2026-12-23); companion 72; Part Wall UAT 76 tests / 6 files;
- project-design build/check and `git diff --check`.

Database-backed suites require PostgreSQL 18; Redis-backed suites require Redis. The live Playwright config requires a deployed stack and the live cross-service journey is opt-in. No benchmark was run for this documentation change.

## 9. Source references

### Old design sections

- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#executive-summary--testing-philosophy`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#1-master-test-volume--coverage-matrix-38500-assertions`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#10-suite-09-postgresql-18-storage-engine-replicas-auditlog-databases-backups--restore-drills-900-tests`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#11-suite-10-full-surface-playwright-ui-filter-dialog-rtlltr--geometry-matrix-across-all-4-portals-2300-tests`
- `design/05-testing/master_exhaustive_test_plan_for_opencode.md#12-suite-11-full-cross-service-end-to-end-journeys-synthetic-seeder--deploy-engine-verification-1200-tests`
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#7-step-by-step-opencode-execution-plan`
- `design/00-process/blueprint-management.md#5-documentation-corrections-backlog`

### Code paths

- `backend-rs/Cargo.toml`
- `backend-rs/.config/nextest.toml`
- `backend-rs/crates/*/src/**` (unit tests) and `backend-rs/crates/*/tests/**` (live/integration)
- `backend-rs/bins/*/src/**` (unit tests) and `backend-rs/bins/*/tests/**`
- `backend-rs/tests/golden-vectors/**` and `MANIFEST.sha256`
- `backend-rs/tools/live/**`
- `backend-rs/tools/lab/**`
- `backend-rs/tools/allocator-bench/**`
- `backend-rs/BENCHMARKS.md`
- `packages/ui/test/**`
- `tests/unit/**`, `tests/e2e/**`, `tests/e2e-live/live.spec.ts`
- `tests/playwright.config.ts`, `playwright.exhaustive.config.ts`, `playwright.live.config.ts`
- `uat-studio/**`
- `scripts/run-benchmarks.sh`, `scripts/run-exhaustive-suite.sh`
- `.github/workflows/ci.yml`

### Generated appendices

- `project-design/appendices/test-inventory.md` — authoritative generated test file inventory and skip conditions
- `project-design/appendices/env-and-config-matrix.md` — test/benchmark environment keys
- `project-design/appendices/api-route-matrix.md` — API surfaces exercised by the route matrices

## 10. Change history

- 2026-11-03 — Initial canonical extraction. Records the actual TS test inventory, database/Redis/browser/live skip behaviour, the missing exhaustive storage suite, the benchmark scripts and thresholds, and the absent 1,000+ TPS, scale, deep-search and restore benchmarks.
- 2026-11-05 — Security regression suites.
- 2026-11-06 — Admin UI completion suites.
- 2026-12-17 (audit closure) — Integrated fresh PG18.7 + Redis workspace run green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored; Fake Rails PostgreSQL 12, provider conformance 11, worker/seed/egress/gateway-contract/resolver-contract tests), deploy crates 121/289+3/7/546+4, root Vitest 62 files/681, `@pg/ui` 459, fake-rails 26 unit + 28 mocked Playwright, Playwright admin+merchant+checkout 176 passed/11 live skips, Companion 72, UAT 10 tests/6,418 assertions; external live certification `BLOCKED_EXTERNAL`.
- 2026-12-02 — Rewritten for the Rust workspace: 5,301 tests, nextest serial-db groups, golden vectors, live-shadow runner, VM lab, allocator benchmark, Playwright/Vitest/UAT counts and the missing Rust ledger load harness. Retired every `core-back/test/**` path.

- 2026-12-19 (round-4 remediation) — Serial PG18.7 + Redis workspace 5,949 passed / 0 failed / 10 ignored (181 summaries), Fake Rails PostgreSQL 13, root Vitest 682, live four-portal Playwright 5/5; W4 direct ledger benchmark measured; Fake Rails paired/sustained/mixed results tracked in `testing.benchmarks`; remaining W1–W3/W5–W7/DR gaps recorded.
- 2026-12-23 (UAT redesign / R8): removed migration-parity wording, renamed/replaced the removed parity tests with `route_contract.rs`, `planner_expected_plan.rs`, `resolver_contract.rs`, `spec_hash_contract.rs`, `schema_issue_contract.rs`, `transcript_golden.rs` and the strict live-PG `outbox_read_model_pg.rs` marker; added DB-backed SERVER_PDF 501 handler tests and WP-17 named DB tests; updated UAT Studio to The Part Wall L5 (76 tests / 6 files, 42 routes, 3 Data Lab actions, 40 verifiers) and the twelve `design/16-uat-redesign/build/gates` gates.
