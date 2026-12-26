---
id: testing.strategy
title: Testing Strategy
status: partial
confidence: high
last_verified: 2026-12-23
verified_against: uat-redesign-part-wall-2026-12-23
code:
  - backend-rs/Cargo.toml
  - backend-rs/.config/nextest.toml
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/pgctl/src
  - backend-rs/tools/live
  - scripts/run-exhaustive-suite.sh
  - tests/e2e/fixtures.ts
  - packages/ui/src
  - uat-studio/server
  - companion-app/tests
design_sources:
  - design/05-testing/master_exhaustive_test_plan_for_opencode.md#executive-summary-testing-philosophy
  - design/05-testing/master_exhaustive_test_plan_for_opencode.md#1-master-test-volume-coverage-matrix-38500-assertions
  - design/15-system-finalization/00_full_system_finalization_plan.md
  - design/16-uat-redesign/build/plan.md
tests:
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - tests/unit
  - tests/e2e
  - packages/ui/test
  - uat-studio/test
  - companion-app/tests
gaps:
  - Round 4 (2026-12-19) serial workspace on fresh PostgreSQL 18.7 + Redis: `cargo fmt --all --check`, clippy `-D warnings`, `cargo test --workspace --no-fail-fast -- --test-threads=1` exit 0 (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,949 passed / 0 failed / 10 ignored), including Fake Rails PostgreSQL 13 tests, all-20-manifest conformance, egress/gateway-contract/worker-remediation/seed DB tests and deploy/provider-policy suites. `tests/e2e-live/round4-live.spec.ts` passed 5/5 against the real three-guest lab (admin maker/checker, merchant, fake-rails tester portal and checkout payer surface in EN/AR × light/dark × desktop/mobile). External official-provider sandbox and attested testing-server Live certification remain `BLOCKED_EXTERNAL`; W1–W3/W5–W7 benchmarks, replica failover, two-host DR and scale-out topologies remain unrun.
  - Fake Rails runtime has a dedicated PostgreSQL 18 store (schema v5, 13 real-PG + 1 portal/session PG tests), bounded writer/read pools/row locks/queue cap, bounded `ntex::rt::spawn_blocking` request-path pool, atomic auto-approval/webhook leases and generated manifest contract tables with all-20-manifest HTTP conformance (12); the rebuilt `fake-rails-front` has 26 unit tests across 3 files, 28 mocked Playwright pass and a live four-portal Playwright matrix. Round 4 Fake Rails paired trials, 30-min sustained and 60-min mixed soaks plus W4 ledger evidence are recorded in `testing.benchmarks`; full live core-to-provider money movements for all 20 families and multi-host/DR runs remain unrecorded.
  - The exhaustive runner (and CI) does not fail on skipped Playwright/live suites; only the Rust DB layers have an explicit `REQUIRE_DB_TESTS=1` guard.
  - Playwright suites still intercept every API with `tests/e2e/fixtures.ts`; they prove rendering, navigation and geometry, not permissions, persistence or payment state.
  - No Playwright journey covers the F1–F5 admin/merchant/checkout write flows end to end; the new coverage is Rust HTTP tests, live-shadow and UAT.
  - The multi-machine lab (`pgctl lab`) and the deploy stress harness (`pgctl stress`) remain manual and credential-gated; neither was executed live for this verification.
  - `tests/e2e-live/live.spec.ts` still carries committed default host names, addresses and a password for the deployed-stack smoke.
  - The generated test inventory counts `node_modules` files under the frontend/companion workspaces; use the executed counts (below) rather than the raw inventory total.
---

# Testing Strategy

## 1. Purpose and scope

This part defines how the repository is verified after the TypeScript retirement: the Rust test layers, the frontend/UI layers, the gate progression used by CI and `scripts/run-exhaustive-suite.sh`, the database and Redis expectations, the zero-tautology rule, and the suites that skip, mock or do not exist.

It does not catalogue every suite (`testing.suites`), the fixtures and live-stack wiring (`testing.fixtures`) or the benchmark and lab harnesses (`testing.benchmarks`, `testing.multi-machine-matrix`, `testing.deploy-stress`). Per-area evidence is repeated in the workspace parts.

## 2. Historical design intent

`design/05-testing/master_exhaustive_test_plan_for_opencode.md` described eleven numbered suites (schema, ledger, transforms/crypto, rail engine, API matrix, concurrency, workflows, security/edge, storage/backup, UI surface, cross-service E2E) and a target of roughly 38,500 assertions. That plan was written against the retired TypeScript backend and its numbered test directories. It remains lineage, not current authority.

The rules that still apply:

1. **Zero tautology.** A test must invoke the real production module, real router, real PostgreSQL constraint or rendered UI. Mock-against-mock assertions are not acceptance evidence.
2. **Combinatorial and property-based generation.** Matrices and seeded PRNGs make permutations reproducible.
3. **Continuous double-entry invariant.** Every database suite that writes money verifies the ledger invariant and requires zero drift.
4. **Fail loudly when the environment is absent.** A suite that needs PostgreSQL, Redis or a live host either skips with a named reason or fails; it must not silently pass against a stub.
5. **Measured inventory replaces the volume claim.** The current evidence is the executed test count and the per-layer catalog, not the historical assertion target.

## 3. As-built architecture

### 3.1 Test roots

| Root | Runner | Primary scope |
| :--- | :--- | :--- |
| `backend-rs/crates/**` | `cargo nextest` / `cargo test` | Domain rules, crypto, ledger, flow engine, guards, governance, workers, report engine, compliance, search, deploy config/plan |
| `backend-rs/bins/**` | `cargo nextest` / `cargo test` | `core-rs` HTTP routes and live suites, three edges, Fake Rails, backup daemon, object-storage daemon, `pgctl`, `wal-fetch` |
| `backend-rs/tests/golden-vectors` | `sha256sum -c MANIFEST.sha256` + Rust golden tests | Frozen byte-level vectors, report transcripts, route inventory, seed snapshots |
| `backend-rs/tools/live` | Bun | Live-shadow request matrix against release binaries |
| `backend-rs/tools/lab/vm`, `backend-rs/bins/pgctl/src/{lab,stress}` | Bun + `pgctl` | KVM multi-machine lab and deploy stress (manual) |
| `tests/e2e` | Playwright | Mocked portal rendering, navigation, auth body shapes, geometry, RTL/theme |
| `tests/e2e-live` | Playwright | Deployed-stack login/shell smoke |
| `tests/unit` | Vitest | Frontend utilities, authority maps, content gates, cross-file contract checks |
| `packages/ui/test` | Vitest | Shared Vapor design-system primitives and governance audit |
| `admin-front`, `merchant-front` | frontend scripts | Content/extractor checks and page-level unit helpers |
| `companion-app/tests` | Vitest | Offline Guide/Academy content, renderer, search, simulators, signed updates |
| `uat-studio/test` | Bun | Part Wall L5 catalog/content/i18n/no-parity, server session/CSRF/redaction, 3 Data Lab actions and 40 read-only verifiers |

### 3.2 Executed volume (audit-closure integrated run 2026-12-17)

| Layer | Executed evidence |
| :--- | :--- |
| Rust workspace | Fresh PostgreSQL 18.7 + Redis `cargo test --workspace --no-fail-fast -- --test-threads=1` exit 0 (**181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored**); `cargo fmt --all --check`, clippy `-D warnings`; includes Fake Rails PostgreSQL 12 tests, provider conformance 11, deploy crates 121/289+3/7/546+4 |
| Root Vitest (`tests/unit`) | **681 tests in 62 files** |
| `@pg/ui` | **459 tests** in 29 files |
| Companion | **72 passed** in 8 files |
| UAT Studio | **76 passed / 0 fail / 5,784 expect() calls across 6 files** (The Part Wall L5: 42 routes, 18 wall actions, 18 areas, 3 Data Lab actions, 40 read-only verifiers; 2026-12-23) |
| Portals | admin 71+3 unit, merchant 23 content, fake-rails 26 unit, checkout type-check/build |
| Playwright | Mocked admin+merchant+checkout 176 passed / 11 live skips; fake-rails exhaustive 28 pass; 46 specs across admin/merchant/checkout/exhaustive |
| Golden/frozen artefacts | 55 entries in `MANIFEST.sha256`, including 18 report-transcript files and the route/env/schema inventories |

**Round 4 extended verification (2026-12-19):** serial workspace on fresh PostgreSQL 18.7 + Redis: **181 test-result summaries, 5,949 passed / 0 failed / 10 ignored**; `@pg/ui` 459, root Vitest 62 files / 682, admin 71 + 3 content, merchant 23 content, fake-rails 26 unit, Companion 72, UAT 10 tests / 6,418 assertions (pre-redesign snapshot; current Part Wall suite is 76 tests / 6 files); four-portal live Playwright `tests/e2e-live/round4-live.spec.ts` 5/5 passed. W4 ledger and Fake Rails paired/sustained/mixed benchmark evidence is in `testing.benchmarks`.

The Rust suite includes the live-database families (`pg-db`, `pg-ledger`, `pg-workers`, `core-rs` migration/seed/worker/evolution tests, `fake-rails-rs` PostgreSQL tests) when the CI service containers are present. `backend-rs/.config/nextest.toml` serialises the heavy DB families (`remaining_workers`, `db_workers`, `audit_shipper`, the 1,000-concurrent-confirm test) so the suite is deterministic on one shared test database. Historical 2026-12-02 counts (5,301 Rust tests / 570 root Vitest / 437 `@pg/ui` / 7 UAT) are superseded by this run.

### 3.3 Gate progression

`scripts/run-exhaustive-suite.sh` is the local master runner. Its order is:

| Step | Command | Notes |
| :--- | :--- | :--- |
| 1 | `bun scripts/project-design/build.ts --check`; `check.ts` | Canonical docs and generated artifacts |
| 2 | `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo deny check`; `cargo test --workspace`; `sha256sum -c tests/golden-vectors/MANIFEST.sha256`; `core-rs migrate lint`; `core-rs routes check` | Rust correctness, policy, frozen vectors and contract inventory |
| 3 | `ui:audit`, `ui:icons:check`, `ui:typecheck`, `ui:test`; four portal builds; companion content/typecheck/test/build; UAT test/build | Shared design system and all portals |
| 4 (DB only) | `core-rs migrate status --check`, `schema check-sql-objects --strict`, `schema snapshot --check`, `schema codegen --check` | Runs when `DATABASE_URL` is set |
| 5 (`E2E_LIVE=1`) | `backend-rs/tools/live/run.ts`; exhaustive Playwright config | Live stack; opt-in |
| 6 (`--deploy`) | `scripts/deploy-localhost.sh` | Local Rust stack |

The GitHub `CI` workflow mirrors steps 1–3 and runs the Rust job with PostgreSQL 18 + Redis services, `REQUIRE_DB_TESTS=1`, `SCHEMA_GATE_DB_TESTS=1` and `EXECUTION_PLANE=LIVE`. The `uat-studio`, `tests-workspace` and `frontend` jobs cover the UAT, root Vitest and portal builds. CI does not currently run Playwright, the companion APK, the multi-machine lab or the deploy stress scenarios.

**UAT redesign gates (2026-12-23).** `design/16-uat-redesign/build/gates/` adds twelve phase gates: `gate-01` server contract, `gate-02` security/redaction, `gate-03` live Data Lab, `gate-04` live read-only verifiers, `gate-05` product fixes, `gate-06` R8 migration-comparison boundary, `gate-07` UAT build/typecheck/tests, `gate-08` content conformance, `gate-09` Chromium browser checks, `gate-10` Phase 5 fresh-reader evidence (not run in Phase 4), `gate-11` verifier contract and `gate-12` R8 replacement tests (DB-backed SERVER_PDF 501 handlers, strict `outbox_read_model_pg` marker, `route_contract`, `planner_expected_plan`, `resolver_contract`, `spec_hash_contract`, `schema_issue_contract`, `transcript_golden`). New/replaced Rust test roots: `bins/core-rs/tests/route_contract.rs`, `crates/pg-deploy-plan/tests/planner_expected_plan.rs`, `crates/pg-guard/tests/resolver_contract.rs`, `crates/pg-report-engine/tests/spec_hash_contract.rs`, `crates/pg-spec-importer/tests/{schema_issue_contract,transcript_golden}.rs`, `crates/pg-workers/tests/outbox_read_model_pg.rs`, plus the WP-17 named DB tests in `core-rs` and `pg-flow-engine/tests/adapters_db.rs`. UAT coverage is the six `l5-*` suites (76 tests) and the L5 contract test in `tests/unit/guide-academy-contracts.test.ts`.

### 3.4 Database and Redis provisioning

| Variable | Default / precedence | Consumer |
| :--- | :--- | :--- |
| `PG_TEST_DATABASE_URL` | preferred by `pg-db`, `pg-ledger`, `pg-workers` and `pg-flow-engine` live suites | Rust DB integration |
| `DATABASE_URL` | fallback for the live suites; also the runtime/CI variable | Migrations, `core-rs` live tests, `REQUIRE_DB_TESTS` guard |
| `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL` | optional dedicated clusters | Audit/log migration and shipping tests |
| `STORAGE_TEST_REDIS_URL` | `redis://127.0.0.1:56379` | Redis/cache/velocity suites |
| `REDIS_URL` | runtime Redis | Workers and live services |
| `REQUIRE_DB_TESTS` | off locally; `1` in CI | Turns a missing PostgreSQL/Redis into a failure (`pg-db/tests/require_live_services.rs`) |
| `SCHEMA_GATE_DB_TESTS` | off locally; `1` in CI | Runs the schema boot-gate test |
| `KMS_MASTER_KEY` | test value | Vault/crypto tests |

The expected local services remain PostgreSQL 18 on `55432` and Redis on `56379`, not the default service ports. The test database must already be migrated (`core-rs migrate deploy`). DB suites that share one database run with `--test-threads=1`; the nextest serial group is the CI equivalent.

### 3.5 Skip behaviour

- Rust live tests print `SKIP: ...` and return when the database or Redis is unreachable; `REQUIRE_DB_TESTS=1` converts that into a failure.
- `pg-db/tests/require_live_services.rs` is the explicit CI guard: it connects to PostgreSQL, asserts a migrated `schema_versions` row, and `PING`s Redis.
- Playwright exhaustive/live journeys skip unless `E2E_LIVE=1`; the checkout link journey also skips without `E2E_LINK_KEY`.
- `tests/e2e-live/live.spec.ts` has no skip guard; it fails if the configured deployed host is unreachable.
- The multi-machine lab (`pgctl lab`) and the stress harness (`pgctl stress`) are never started by CI; they require lab hosts, credentials and a disposable marker.

### 3.6 Mocked and live surfaces

| Surface | Approach | Consequence |
| :--- | :--- | :--- |
| Admin/merchant/checkout portals | `tests/e2e/fixtures.ts` intercepts `**/api/v1/**` | Rendering, navigation, layout and theme only |
| Exhaustive UI matrix | Preview servers + intercepted APIs | 3 viewports × 2 locales × 2 themes per route, no backend |
| Shared design system | Real Vapor components under jsdom | Component contracts, not page behaviour |
| UAT Studio | Real SPA/server over SQLite v2; live preflight/verifiers over HTTP/mTLS | Real Part Wall UI/catalog and 3-action Data Lab; live resets/verifiers need the running local stack (gates 03/04) |
| Live-shadow | Release binaries + scratch PostgreSQL/Redis | Real HTTP/mTLS/route evidence |
| Rust HTTP tests | Real `core-rs` routers and services on a live database | The primary backend behaviour evidence |

## 4. Contracts and invariants

1. **A test that asserts only on a stub is not acceptance evidence.** Behaviour claims need a real module or live service.
2. **A skipped DB suite is not a passing DB suite.** Reports must name the skip reason; CI sets `REQUIRE_DB_TESTS=1`.
3. **The test database is disposable.** Tests must not depend on rows left by another file; use unique references and clean up.
4. **Money invariants are checked after database writes.** Any suite that posts ledger entries verifies zero drift and shard parity.
5. **Seeded PRNGs must be fixed and named.** A failure must be reproducible from the printed seed.
6. **Live credentials belong in the environment, not in source.** `tests/e2e-live/live.spec.ts` still violates this with committed defaults.
7. **The runner must fail when a required gate fails.** It does so for command failures; it does not fail on UI/live skips.

## 5. Data / API / config / deployment surface

- Runner: `scripts/run-exhaustive-suite.sh`.
- Playwright wrapper and configs: `tests/run-playwright.sh`, `tests/playwright.config.ts`, `tests/playwright.exhaustive.config.ts`, `tests/playwright.live.config.ts`.
- Vitest config: `tests/vitest.config.ts`.
- Rust nextest groups: `backend-rs/.config/nextest.toml`.
- Live-shadow runner: `backend-rs/tools/live/run.ts`.
- Lab and stress: `backend-rs/tools/lab/vm`, `backend-rs/bins/pgctl/src/lab`, `backend-rs/bins/pgctl/src/stress`.
- E2E fixture: `tests/e2e/fixtures.ts`.
- Generated inventory: `project-design/appendices/test-inventory.md`.

## 6. Operational usage

```bash
# Rust workspace
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --no-fail-fast

# Rust DB layers (migrated test database required)
PG_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379 \
REQUIRE_DB_TESTS=1 cargo nextest run --workspace --no-fail-fast

# Root UI/unit layers
(cd tests && bun run test:unit)
bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test

# Mocked Playwright
(cd tests && bunx playwright test)

# Live stack
./scripts/deploy-localhost.sh
E2E_LIVE=1 ./scripts/run-exhaustive-suite.sh

# Everything
./scripts/run-exhaustive-suite.sh
```

Report skipped suites explicitly. A run without PostgreSQL 18 and Redis is not evidence for any database, ledger, worker or storage claim.

## 7. Status and deviations

### Implemented

- Rust workspace unit, contract and live PostgreSQL suites, including the 5,301-test full run and the golden vectors.
- Explicit CI skip guard (`REQUIRE_DB_TESTS=1`) and schema boot gate.
- Deterministic nextest serial groups for the heavy DB families.
- Backend HTTP and worker tests through real routers and services.
- Shared `@pg/ui` component and governance tests.
- Mocked Playwright surface walkers and a real-backend four-portal live smoke/matrix (`tests/e2e-live/round4-live.spec.ts`).
- Live-shadow runner and a KVM lab harness (manual).
- Part Wall UAT Studio suites (six `l5-*` test files, 76 tests) and Companion suites.

### Partial

- UI coverage remains geometry-heavy and API-mocked; it is not backend integration evidence.
- Live journeys are opt-in and require a seeded link.
- The KVM lab has a recorded Round 4 single-host three-guest campaign; `pgctl stress` still has no recorded live run in this tree.
- `tests/e2e-live/live.spec.ts` still commits default credentials.

### Missing / deferred

- Fail-on-skip policy for Playwright and live jobs.
- Full write-flow browser journeys through checkout, Fake Rails, admin and merchant without mocks beyond the Round 4 login/theme/direction/overflow matrix.
- A CI restore-drill job.
- A deep-search latency/relevance suite.
- A seeded-volume/throughput benchmark (see `testing.benchmarks`).

### Known bugs / risks

- **Documentation drift:** historical counts (38,500 assertions) and TypeScript test paths are obsolete; this part and `testing.suites` replace them.
- **False-green risk:** database and live suites can skip while a non-CI local run still reports success.
- **False confidence:** mocked UI suites can pass while every real API is broken.
- **Inventory noise:** the generated inventory currently includes `node_modules` rows for `companion-app`; the executed counts above are authoritative.

## 8. Verification and tests

This part is verified by inspecting the runner, CI workflow, configs and suite files; it has no tests of its own. The commands are in section 6. The 2026-12-17 audit-closure counts and Round 4 (2026-12-19) extended counts in section 3.2 come from the runs recorded in `project-design/TRACKER.md`. The Part Wall UAT counts and the 2026-12-23 R8 replacements/gates were verified in WP-15 (`bun scripts/project-design/build.ts --check`, `check.ts`, `cd uat-studio && bun run build && bun run typecheck && bun test`, root Vitest, `gate-06`).

## 9. Source references

### Design sections

- `design/05-testing/master_exhaustive_test_plan_for_opencode.md` executive summary, section 1 and section 13 (historical).
- Historical Rust port verification notes were removed in the 2026-12-23 R8 cleanup.
- `design/15-system-finalization/00_full_system_finalization_plan.md` (F1–F5 acceptance).

### Code paths

- `scripts/run-exhaustive-suite.sh`
- `.github/workflows/ci.yml`
- `backend-rs/.config/nextest.toml`
- `backend-rs/crates/pg-db/tests/require_live_services.rs`
- `backend-rs/tools/live/run.ts`
- `tests/playwright*.config.ts`
- `tests/vitest.config.ts`
- `tests/e2e/fixtures.ts`

### Generated appendices

- `project-design/appendices/test-inventory.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust-only tree; TypeScript test roots removed; executed counts and the current gate/CI sequence recorded.

- 2026-12-17 — Provider redesign test layers/gaps recorded; execution baseline remains the 2026-12-02 run until a new workspace/DB run is recorded.

- 2026-12-19 (round-4 remediation) — Fresh PG18.7 + Redis workspace 5,949 passed / 0 failed / 10 ignored (181 summaries), Fake Rails PostgreSQL 13, root Vitest 682, live four-portal Playwright 5/5; remaining unrun benchmarks/topologies and external blockers recorded above.
