---
id: testing.fixtures
title: Fixtures, Mock API and Live Stack
status: partial
confidence: high
last_verified: 2026-12-19
verified_against: round4-remediation-2026-12-19
code:
  - tests/e2e/fixtures.ts
  - tests/playwright.config.ts
  - tests/playwright.exhaustive.config.ts
  - tests/playwright.live.config.ts
  - tests/e2e-live/live.spec.ts
  - tests/e2e-live/round4-live.spec.ts
  - tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts
  - scripts/deploy-localhost.sh
  - scripts/codespaces-start.sh
  - scripts/codespaces-smoke.ts
  - backend-rs/tools/live
  - backend-rs/crates/pg-db/tests
design_sources:
  - design/05-testing/master_exhaustive_test_plan_for_opencode.md#10-2-environment
  - design/05-testing/master_exhaustive_test_plan_for_opencode.md#12-suite-11-full-cross-service-end-to-end-journeys-synthetic-seeder-deploy-engine-verification-1200-tests
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - tests/e2e/fixtures.ts
  - tests/e2e-live/live.spec.ts
  - tests/e2e-live/round4-live.spec.ts
  - tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts
  - scripts/codespaces-smoke.ts
  - backend-rs/tools/live
  - backend-rs/crates/pg-db/tests
gaps:
  - The launchers create/migrate the dedicated Fake Rails PostgreSQL 18 database and seed the Sandbox database with the 20-family `seed sandbox-providers` (independent Vault-sealed credentials); Round 4 (`tests/e2e-live/round4-live.spec.ts`) passed 5/5 against the real three-guest lab for admin maker/checker, merchant, fake-rails tester portal and checkout payer surface login/EN-AR/light-dark/mobile-desktop/no-overflow. Live fixtures still lack official-provider sandbox, attested-testing-server Live scenarios (`BLOCKED_EXTERNAL`) and full merchant-onboarding-to-cash-out browser journeys.
  - `tests/e2e-live/live.spec.ts` still contains committed default hosts, internal e-mail addresses and a password; treat them as compromised test credentials and always override them.
  - The live stack has no automated provisioning for that external host and creates records (gateway) without cleanup.
  - The cross-service journey suite is health/link probes and the Round 4 live spec is a login/theme/direction/overflow matrix; neither is a full merchant-onboarding-to-cash-out browser journey.
  - Most UI fixtures intercept every API and do not exercise real permissions, validation or persistence.
  - `scripts/codespaces-smoke.ts` needs a running launcher stack and is only exercised by the CI `codespaces` job for the `core` profile; the Sandbox-payment smoke is not in CI.
---

# Fixtures, Mock API and Live Stack

## 1. Purpose and scope

This part documents the environments and fixtures used by the tests:

- The PostgreSQL/Redis test environment and variable precedence for the Rust suites.
- The Playwright fixture that fakes admin/merchant sessions and API responses.
- The exhaustive UI fixture that mocks every API.
- The local all-in-one Rust stack (`scripts/deploy-localhost.sh`) and the Codespaces launcher.
- The external live-stack spec in `tests/e2e-live/live.spec.ts` and its committed defaults.
- The opt-in cross-service journey and the live-shadow runner.

It does not catalogue the suites (`testing.suites`) or the benchmarks (`testing.benchmarks`).

## 2. Design intent

The design requires two environments:

1. **CI/local correctness environment.** A dedicated PostgreSQL 18 test database, an optional streaming replica, Redis for velocity/cache tests, and skip-with-reason behaviour when a dependency is absent.
2. **Live deployed environment.** The full Rust stack on one or more nodes: `core-rs` over mTLS, three edge BFFs, four portals, Fake Rails and PostgreSQL. Cross-service journeys should exercise merchant onboarding, checkout, Fake Rails approval, ledger posting, reconciliation and cash-out.

The live environment is expected to be provisioned by the deploy engine (`pgctl`), not by the test suite. The suite should discover URLs and credentials from the environment.

## 3. As-built architecture

### 3.1 Database and Redis environment (Rust)

| Variable | Default / precedence | Consumer |
| :--- | :--- | :--- |
| `PG_TEST_DATABASE_URL` | preferred by `pg-db`, `pg-ledger`, `pg-workers`, `pg-flow-engine` live suites | Rust DB integration |
| `DATABASE_URL` | fallback for those suites; also the migration/CI variable | `core-rs` live tests, `REQUIRE_DB_TESTS` guard |
| `AUDIT_DATABASE_URL` | optional dedicated append-only audit cluster | Audit shipping/migration tests |
| `LOG_DATABASE_URL` | optional dedicated step/access log cluster | Log sink tests |
| `STORAGE_TEST_REDIS_URL` | `redis://127.0.0.1:56379` | Redis/cache/velocity suites |
| `REDIS_URL` | runtime Redis | Workers/live services |
| `REQUIRE_DB_TESTS` | off locally; `1` in CI | Fails instead of skipping when PostgreSQL/Redis is missing |
| `SCHEMA_GATE_DB_TESTS` | off locally; `1` in CI | Schema boot-gate test |
| `KMS_MASTER_KEY` | test value | Vault/crypto tests |
| `MTLS_CA_CERT_PATH`, `MTLS_SERVER_CERT_PATH`, `MTLS_SERVER_KEY_PATH` | `.local/certs/*` from `pgctl pki dev` | mTLS tests |

The expected local services are PostgreSQL 18 on `55432` and Redis on `56379`. The test database must already be migrated:

```bash
createdb -h 127.0.0.1 -p 55432 payment_gateway_monolith_test
cd backend-rs
cargo run -p core-rs -- migrate deploy
```

`pg-db/tests/require_live_services.rs` is the CI guard: with `REQUIRE_DB_TESTS=1` it connects to `DATABASE_URL`, asserts a migrated `schema_versions` row, and `PING`s Redis. Without the flag it prints a skip, so local work does not need services.

### 3.2 Skip gates

- Each live suite prints `SKIP: ...` and returns when the pool cannot connect within its timeout.
- `REQUIRE_DB_TESTS=1` turns the storage/workers/HTTP live skips into a failure; it does not change pure tests.
- `SCHEMA_GATE_DB_TESTS=1` enables the schema boot-gate test.
- Playwright exhaustive/live journeys check `E2E_LIVE === "1"` at module load; the link journey also checks `E2E_LINK_KEY`.
- `tests/e2e-live/live.spec.ts` has no skip guard; it fails if the host is unreachable.

### 3.3 Playwright mock fixture

`tests/e2e/fixtures.ts` exports:

- `ADMIN_KEY` (`PAYMENT_GATEWAY:ADMIN:USER`) and `MERCHANT_KEY` (`PAYMENT_GATEWAY:MERCHANT:USER`).
- `adminSession` with token `test-admin-token`, role `GATEWAY_ADMIN`, maker flags and the UI authority map.
- `merchantSession` with token `test-merchant-token`, role `MERCHANT_ADMIN`, merchant id/trade name and merchant UI authorities.
- `seedSession(page, key, session)` injects the locale (`en`) and session into `localStorage` via `addInitScript`.
- `mockApi(page, overrides)` intercepts `**/api/v1/**`, returns a realistic `/stats/overview` payload, a matching override, or `{}`.
- `geometry(page)` reads the app bar, drawer and page boxes; `noHorizontalOverflow(page)` compares scroll widths.

The fixture does not sign a JWT, contact a backend or enforce authorities. It only makes the SPA render.

### 3.4 Playwright configs

| Config | Test directory | Projects | Web servers |
| :--- | :--- | :--- | :--- |
| `playwright.config.ts` | `./e2e` | admin 5101, merchant 5102, checkout 5103 | Three Vite preview servers |
| `playwright.exhaustive.config.ts` | `./e2e/exhaustive` | admin, merchant, checkout, fake-rails 5104, live | Four preview servers |
| `playwright.live.config.ts` | `./e2e-live` | none | None; URLs come from env/defaults |

All configs run headless, one worker, `ignoreHTTPSErrors: true`, `--no-sandbox`, trace off and screenshot only on failure. `PLAYWRIGHT_CHROME_PATH` can override the browser executable, and `reuseExistingServer: true` means a stale preview can serve old assets. `tests/run-playwright.sh` prepends the local library path and calls `bunx playwright test`.

### 3.5 Local all-in-one Rust stack

`scripts/deploy-localhost.sh` is the supported local stack:

1. Reads `.local/secrets.env` (created 0600) or generates random `KMS_MASTER_KEY`, `OBJECT_STORAGE_KEK_KEYRING`, `DEV_PASSWORD`, Fake Rails JWT/seeder/control/provider credentials and attestation material.
2. Builds the release binaries (`core-rs`, three edges, `fake-rails-rs`, `object-storage-daemon-rs`, `pgctl`).
3. Generates dev mTLS certificates with `pgctl pki dev --dir .local/certs`.
4. Creates/migrates the Live and Sandbox databases and the dedicated Fake Rails PostgreSQL database, runs `core-rs seed base` on both, `core-rs admin dev-users`, and the 20-family `seed sandbox-providers` against the Sandbox database only.
5. Builds the four portals (installing `node_modules` if absent) and starts four `vite preview` servers on `5101`-`5104`.
6. Creates `.local/pgctl.localhost.toml` from `backend-rs/pgctl.dev.toml.example` and starts the Rust backends with `pgctl local up --profile full`.

The launcher refuses `NODE_ENV=production` unless `LOCAL_TARGET=1`; it no longer ships default secrets. Status/down go through `pgctl local status|down`.

### 3.6 Codespaces launcher

`.devcontainer/` and `scripts/codespaces-start.sh` provide a one-command environment:

- Profiles `core`, `merchant-demo`, `full`.
- Commands `start`, `stop`, `status`, `urls`, `credentials`, `smoke`, `logs`, `reset-db`.
- Generated secrets and certificates stay in git-ignored `.local/codespaces/` and `.local/certs/`.
- `scripts/codespaces-smoke.ts` performs real HTTP checks: health, mTLS refusal without a client certificate, unauthenticated refusal, a full Edfali OTP payment on the Sandbox plane and a wrong-OTP negative control.
- The CI `codespaces` job boots only the `core` profile, validates the shell/devcontainer/compose files, proves the mTLS refusal, and checks that a second start is idempotent.

### 3.7 Cross-service journey fixture

`tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts` defines:

- Portals `5101`-`5104`; backends `4101`-`4104`.
- Overrides `E2E_ADMIN_URL`, `E2E_MERCHANT_URL`, `E2E_CHECKOUT_URL`, `E2E_FAKE_RAILS_URL`, `E2E_ADMIN_BACK_URL`, `E2E_MERCHANT_BACK_URL`, `E2E_CHECKOUT_BACK_URL`, `E2E_FAKE_RAILS_BACK_URL`.

The tests check that every portal is served, every backend health endpoint answers 200, the Fake Rails scenario catalog is published/guarded, and an optional checkout link resolves when `E2E_LINK_KEY` is supplied. `E2E_LIVE=1` is required for the whole describe. This is not a full onboarding-to-cash-out journey.

### 3.8 External live-stack spec

`tests/e2e-live/live.spec.ts` targets a deployed host with hard-coded defaults:

| Setting | Default |
| :--- | :--- |
| Admin URL | `https://10.84.183.205:8443` |
| Merchant URL | `https://10.84.183.205:8081` |
| Checkout URL | `https://10.84.183.205:8082` |
| Admin e-mail | `gateway-admin@payment-gateway.internal` |
| Merchant e-mail | `merchant@pgtest.lan` |
| Password | `DeployTest!2026` |
| Finance e-mail | `finance@payment-gateway.internal` |

All are overridable by `PG_ADMIN_URL`, `PG_MERCHANT_URL`, `PG_CHECKOUT_URL`, `PG_ADMIN_EMAIL`, `PG_MERCHANT_EMAIL`, `PG_PASSWORD`, `PG_FINANCE_EMAIL`. The spec probes http/https, logs in, asserts the shell below the app bar, opens Disputes as finance, creates a gateway through the UI, opens the mobile drawer and renders the checkout missing-link surface. There is no provisioning, certificate bootstrap or cleanup.

### 3.9 Live-shadow runner

`backend-rs/tools/live/run.ts` is the first backend-real HTTP fixture: it creates scratch `pgw_shadow*` databases, applies the Rust migrators, seeds the minimal fixture, generates an internal CA and service/client certificates with `openssl`, starts the five release binaries and drives a request matrix through internal mTLS and the edge listeners. It writes `report.json`/`report.md` and always stops the children. The 2026-12-01 run served 32/32 requests.

### 3.10 Test data and cleanup

- Rust tests create unique IDs/references and clean their own rows; DB-heavy families are serialised by nextest.
- The backup daemon uses disposable PostgreSQL clusters under `/tmp` for the live PITR tests and drops them.
- Fake Rails uses a temporary SQLite file in unit tests (with `-wal`/`-shm` siblings removed); `tests/postgres.rs` covers the dedicated PostgreSQL 18 store.
- Playwright tests mostly persist nothing because the APIs are mocked.
- The live-stack spec creates a gateway and does not delete it.
- `tests/test-results/` is generated output and is covered by the root ignore rules.

## 4. Contracts and invariants

1. **The test database is separate from the application database.** Use the `_test` database name.
2. **DB-backed suites skip only with a named reason.** CI sets `REQUIRE_DB_TESTS=1`.
3. **Mock APIs are fixtures, not integration evidence.** A mocked UI suite proves render/layout only.
4. **Live URLs and credentials must come from the environment.** The committed defaults in `tests/e2e-live/live.spec.ts` are a known violation.
5. **The local stack must be reproducible from a clean checkout.** `scripts/deploy-localhost.sh` and the Codespaces launcher are the references.
6. **Fake Rails data is disposable.** Deleting its SQLite store (or resetting/re-seeding the dedicated PostgreSQL database) resets the tester catalogue and history.
7. **Playwright is single-worker in every checked-in config.** Parallel UI runs are not supported.

## 5. Data / API / config / deployment surface

### 5.1 Mocked API paths

`mockApi()` intercepts `**/api/v1/**`, covering admin, merchant and checkout calls with one handler. Overrides match a path suffix; the default stats payload includes `attemptsByState`, `unknownBacklog`, `unknownOldestAgeSeconds`, `openCircuitBreakers`, `webhookInboxLagSeconds`, `reconciliationMatchRate`, `approvalQueueAgeing`, `joinRequestSlaBreaches`, `amlSlaBreaches`, `merchantsActive` and `merchantsPending`.

### 5.2 Local stack ports

| Service | Port |
| :--- | ---: |
| `core-rs` (mTLS) | 4000 |
| sandbox `core-rs` (mTLS) | 4005 |
| object-storage daemon | 4095 |
| backup daemon | 4090 |
| `admin-edge` | 4101 |
| `merchant-edge` | 4102 |
| `checkout-edge` | 4103 |
| `fake-rails-rs` | 4104 |
| `admin-front` preview | 5101 |
| `merchant-front` preview | 5102 |
| `checkout-front` preview | 5103 |
| `fake-rails-front` preview | 5104 |

PostgreSQL defaults to `5432` for the local stack and `55432` for the test harness; they are separate configurations.

### 5.3 Environment variables

`PG_TEST_DATABASE_URL`, `DATABASE_URL`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `STORAGE_TEST_REDIS_URL`, `REDIS_URL`, `REQUIRE_DB_TESTS`, `SCHEMA_GATE_DB_TESTS`, `EXECUTION_PLANE`, `E2E_LIVE`, `E2E_LINK_KEY`, the `E2E_*_URL` family, the `PG_*` family, `PLAYWRIGHT_CHROME_PATH`, `BENCHMARK_FILTER`, `FAKE_RAILS_*`, `LAB_*` and `PGCTL_STRESS_*`.

## 6. Operational usage

```bash
# Local database and Redis
createdb -h 127.0.0.1 -p 55432 payment_gateway_monolith_test
redis-server --port 56379 --daemonize yes

# Migrate and run the Rust suites
cd backend-rs
PG_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379 \
REQUIRE_DB_TESTS=1 cargo nextest run --workspace

# Mocked UI
(cd tests && bun run test)

# Local Rust stack
./scripts/deploy-localhost.sh
(cd backend-rs && cargo run -p pgctl -- local status)

# Journeys against the local stack
E2E_LIVE=1 E2E_LINK_KEY=<seeded-link-key> ./scripts/run-exhaustive-suite.sh

# External live smoke
(cd tests && PG_ADMIN_URL=... PG_MERCHANT_URL=... PG_CHECKOUT_URL=... \
  PG_ADMIN_EMAIL=... PG_MERCHANT_EMAIL=... PG_PASSWORD=... bun run test:live)
```

## 7. Status and deviations

### Implemented

- Dedicated test database defaults and a CI skip guard.
- Named Rust skips and a schema boot gate.
- Admin/merchant session fixture and wildcard API mock.
- Three Playwright configs and a local wrapper.
- Local all-in-one Rust stack with generated secrets and `pgctl local`.
- Codespaces launcher and its smoke script.
- Opt-in cross-service health probes.
- Live-shadow runner against release binaries.
- External live smoke spec.

### Partial

- The live stack uses HTTP for Fake Rails and preview servers while production uses TLS.
- The cross-service journeys are health/link probes, not the full onboarding-to-cash-out journey.
- UI fixtures mock too much to qualify as behaviour tests.

### Missing / deferred

- Automated provisioning of the external live host and cleanup of created records.
- Environment-only credential enforcement (committed defaults remain).
- A seeded-link fixture generator for `E2E_LINK_KEY`.
- Real backend data fixtures for browser journeys.

### Known bugs / risks

- **Security risk:** `tests/e2e-live/live.spec.ts` commits a default password, host IP and internal e-mail addresses. Treat them as compromised test credentials.
- **False-green risk:** `E2E_LIVE` defaults off and `E2E_LINK_KEY` is optional, so the journey suite can be reported as passing with only skipped tests.
- **Environment drift:** the local stack uses PostgreSQL 5432 while the Rust test harness defaults to 55432.
- **Data risk:** the launcher can reuse a deployed Fake Rails data directory when one exists.

## 8. Verification and tests

- `tests/e2e/fixtures.ts` defines the mock session/API fixture.
- `tests/playwright*.config.ts` define the projects and web servers.
- `backend-rs/crates/pg-db/tests/require_live_services.rs` defines the CI guard.
- `scripts/deploy-localhost.sh` and `scripts/codespaces-start.sh` were read for this part; the launcher was exercised on 2026-11-28 and the Codespaces smoke on 2026-11-26.
- `scripts/codespaces-smoke.ts` performed 18 real HTTP checks on the `merchant-demo` profile, including a simulated Edfali payment and a wrong-OTP negative control.
- `backend-rs/tools/live/run.ts` produced 32/32 served requests on the release binaries on 2026-12-01.

No test in this part verifies the fixture itself; the fixture is exercised indirectly by every mocked Playwright suite.

## 9. Source references

### Design sections

- `design/05-testing/master_exhaustive_test_plan_for_opencode.md` section 10.2 and section 12 (historical).
- Historical Rust port design documents were removed in the 2026-12-23 R8 cleanup; the current verification surface is documented in `parts/08-testing/01-suite-catalog.md`.
- `design/15-system-finalization/00_full_system_finalization_plan.md`.

### Code paths

- `tests/e2e/fixtures.ts`
- `tests/playwright.config.ts`, `playwright.exhaustive.config.ts`, `playwright.live.config.ts`
- `tests/run-playwright.sh`
- `tests/e2e-live/live.spec.ts`
- `tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts`
- `scripts/deploy-localhost.sh`, `scripts/codespaces-start.sh`, `scripts/codespaces-smoke.ts`
- `backend-rs/tools/live/run.ts`
- `backend-rs/crates/pg-db/tests/require_live_services.rs`

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust stack; removed the retired backend test variables and deploy-era paths; documented `pgctl local`, the Codespaces launcher, live-shadow and the current Playwright fixtures.

- 2026-12-17 — Provider redesign documentation audit; local fixtures/launcher seed steps remain to be updated and live provider-source scenarios are unrecorded.
- 2026-12-17 (audit closure) — Launchers create/migrate the dedicated Fake Rails PostgreSQL 18 database, configure KMS/attestation/provider credentials and seed all 20 emulator families on Sandbox only; live external official-provider/attested testing-server scenarios remain `BLOCKED_EXTERNAL`, and no automated live-stack browser run is recorded.

- 2026-12-19 (round-4 remediation) — Added real-backend `tests/e2e-live/round4-live.spec.ts` four-portal live Playwright matrix (5/5 pass) against the isolated three-guest lab; recorded remaining official-provider/attested-testing-server and full write-flow gaps.
