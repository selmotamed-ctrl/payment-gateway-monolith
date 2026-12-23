# Tests — Layers, Provisioning and Commands

This directory contains the cross-workspace Playwright and Vitest suites. Backend tests live in `backend-rs/crates/*/tests` and `backend-rs/bins/*/tests`.

The generated [`project-design/appendices/test-inventory.md`](../project-design/appendices/test-inventory.md) is authoritative for the file list, line counts and literal test declarations. The canonical strategy is [`project-design/parts/08-testing/00-strategy.md`](../project-design/parts/08-testing/00-strategy.md); the suite catalog, fixtures/live stack and benchmark parts are linked at the end.

## 1. Test layers

| Layer | Location | Runner | What it proves | Live dependencies |
| :--- | :--- | :--- | :--- | :--- |
| Rust unit & contract | `backend-rs/crates/**`, `backend-rs/bins/**` | `cargo test --workspace` | Domain engines, ledger math, transforms, crypto/golden vectors, edge forwarding, deploy planners. | None |
| Storage & DB integration | `backend-rs/crates/pg-db/tests`, `pg-ledger/tests`, `core-rs/tests` | `cargo test` (`REQUIRE_DB_TESTS=1`) | Migrations, seeded baseline, double-entry & shard writes, outbox/audit shipping, Redis velocity. | PostgreSQL 18; Redis |
| Mocked UI | `tests/e2e`, `tests/unit`, `packages/ui/test` | Playwright, Vitest | Portal rendering, shell geometry, direction/theme, auth body shapes, route surfaces, search palette and deep links. APIs are intercepted. | Node/Bun, Playwright Chromium; preview servers |
| Live E2E | `tests/e2e-live`, `backend-rs/tools/live/run.ts` | Playwright / Bun | Deployed-stack login/shell smoke and cross-service health/link probes. | A running local or external stack |
| Benchmarks | `scripts/run-benchmarks.sh` | `cargo test --release` | Storage write-path, UoW, outbox drain, shard reads, audit chain and Redis velocity suites. | PostgreSQL 18; Redis |

The mocked UI layer is not backend integration evidence. `tests/e2e/fixtures.ts` intercepts `**/api/v1/**` and returns fixture or empty JSON, so a green UI run proves rendering and navigation, not permissions, validation, persistence or payment state.

## 2. Layout and package scripts

| Path | Purpose |
| :--- | :--- |
| `tests/e2e/fixtures.ts` | Admin/merchant session injection, wildcard API mock, geometry helpers. |
| `tests/playwright.config.ts` | Admin, merchant and checkout projects; starts three Vite preview servers. |
| `tests/playwright.exhaustive.config.ts` | Four portal projects plus the live journey project; starts four preview servers. |
| `tests/playwright.live.config.ts` | Deployed-stack smoke; no web server. |
| `tests/playwright.uat.config.ts` | UAT Studio Part Wall browser spec against `UAT_URL` (default `http://127.0.0.1:5299`); no web server. |
| `tests/vitest.config.ts` | Unit tests with the `@` alias pointed at `admin-front/src`. |
| `tests/run-playwright.sh` | Wrapper that prepends the local Playwright library path and calls `bunx playwright test`. |

`tests/package.json` scripts:

```bash
bun run test        # playwright test (mocked admin/merchant/checkout)
bun run test:headed # headed Playwright
bun run test:unit   # vitest run
bun run test:e2e    # playwright test
bun run test:live   # playwright test -c playwright.live.config.ts
```

## 3. Prerequisites

- Bun on `PATH`; run commands from the workspace that owns the suite.
- Node.js `^20.19.0` or `>=22.12.0` for the Vue/Vite frontends.
- Rust toolchain (`backend-rs/rust-toolchain.toml`) for backend unit & integration suites.
- PostgreSQL 18 with permission to create databases, schemas and tables.
- Redis for the live cache/velocity suites and benchmarks. Runtime and most correctness suites work without it.
- OpenSSL and generated core certificates (`pgctl pki dev`) for mTLS tests:

  ```bash
  cd backend-rs
  cargo run -p pgctl -- pki dev
  ```

- Playwright Chromium for the UI suites:

  ```bash
  cd tests
  bun install
  bunx playwright install chromium
  ```

- `psql`, `createdb` and `redis-server` (or equivalent managed services).
- Free ports: test PostgreSQL `55432`, test Redis `56379`, and the portal/backend ports `4000`, `4101`-`4104`, `5101`-`5104` when a local stack is running.

The local all-in-one deployment defaults to PostgreSQL `5432`; the test harness defaults to `55432`. They are separate configurations. Do not assume the deployed database is the test database.

## 4. Provision PostgreSQL 18

Install and start PostgreSQL 18 with your distribution packages or a container image; confirm `psql --version` reports 18. None of the repository scripts start the server.

### Option A: repository helper

`scripts/prepare-databases.sh` creates the application role, the application, test and sandbox databases, and applies migrations via `core-rs migrate deploy`:

```bash
POSTGRES_HOST=127.0.0.1 \
POSTGRES_PORT=55432 \
POSTGRES_ADMIN_USER=postgres \
./scripts/prepare-databases.sh
```

Defaults: role `gateway`, password `gateway`, database `payment_gateway_monolith`, test database `payment_gateway_monolith_test`. Override with `POSTGRES_APP_USER`, `POSTGRES_APP_PASSWORD`, `POSTGRES_DATABASE` and `POSTGRES_TEST_DATABASE`. Set `POSTGRES_ADMIN_PASSWORD` when the admin role requires a password.

The script does not start PostgreSQL. If it is not running, start the service or your container first.

After it finishes, point the test suites at the test database:

```bash
export DATABASE_URL=postgresql://gateway:gateway@127.0.0.1:55432/payment_gateway_monolith_test
export POSTGRES_TEST_DATABASE_URL="$DATABASE_URL"
export STORAGE_TEST_DATABASE_URL="$DATABASE_URL"
export EXHAUSTIVE_DATABASE_URL="$DATABASE_URL"
```

### Option B: manual database

```bash
createdb -h 127.0.0.1 -p 55432 payment_gateway_monolith_test

cd backend-rs
DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
  cargo run -p core-rs -- migrate deploy
```

The test database must already be migrated. Missing tables or a partial migration history causes schema, ledger, storage, backup and exhaustive suites to fail at query time.

The storage suites create and drop their own schemas inside the configured database. Use a disposable test database, not the application database. Run Rust workspace DB suites with sequential test threads when sharing one database:

```bash
cd backend-rs
cargo test --workspace -- --test-threads=1
```

## 5. Provision Redis

The storage helpers default to `redis://127.0.0.1:56379`:

```bash
redis-server --port 56379 --daemonize yes
redis-cli -p 56379 ping
```

Export one or both variables before starting the test process:

```bash
export STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379
export REDIS_URL=redis://127.0.0.1:56379
```

`STORAGE_TEST_REDIS_URL` and `REDIS_URL` point the Rust storage/cache suites (`pg-storage`, `core-rs`) and `redis` tests to your Redis instance. Setting both avoids ambiguity. Live Redis velocity/cache suites skip when `PING` fails; in-memory tests still run.

## 6. Environment variables

| Key | Default / precedence | Used by |
| :--- | :--- | :--- |
| `DATABASE_URL` | `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test` | `core-rs`, `pg-db`, `pg-ledger`, `pg-workers`, migration & live tests |
| `PG_TEST_DATABASE_URL` | Preferred over `DATABASE_URL` where read | Rust workspace DB integration tests |
| `AUDIT_DATABASE_URL` | Optional dedicated append-only audit DB | `core-rs`, `backup-daemon-rs` |
| `LOG_DATABASE_URL` | Optional dedicated step/access log DB | `core-rs` |
| `STORAGE_TEST_REDIS_URL` | `redis://127.0.0.1:56379` | Storage cache/velocity and performance |
| `REDIS_URL` | Test fallback `redis://127.0.0.1:56379` | Core velocity & session stores |
| `KMS_MASTER_KEY` | Development/test master key | `core-rs` & `pg-crypto` tests |
| `MTLS_CA_CERT_PATH`, `MTLS_SERVER_CERT_PATH`, `MTLS_SERVER_KEY_PATH` | `.local/certs/*` from `pgctl pki dev` | mTLS/router tests |
| `E2E_LIVE` | Off unless `1` | Cross-service lifecycle journeys |
| `E2E_LINK_KEY` | Unset | Optional checkout link journey |
| `E2E_ADMIN_URL`, `E2E_MERCHANT_URL`, `E2E_CHECKOUT_URL`, `E2E_FAKE_RAILS_URL` | `127.0.0.1:5101`-`5104` | Cross-service journeys |
| `E2E_ADMIN_BACK_URL`, `E2E_MERCHANT_BACK_URL`, `E2E_CHECKOUT_BACK_URL`, `E2E_FAKE_RAILS_BACK_URL` | `127.0.0.1:4101`-`4104` | Cross-service journeys |
| `PG_ADMIN_URL`, `PG_MERCHANT_URL`, `PG_CHECKOUT_URL` | Hard-coded external defaults in `tests/e2e-live/live.spec.ts` | Deployed-stack smoke |
| `PG_ADMIN_EMAIL`, `PG_MERCHANT_EMAIL`, `PG_FINANCE_EMAIL`, `PG_PASSWORD` | Hard-coded test defaults in the live spec | Deployed-stack login |
| `PLAYWRIGHT_CHROME_PATH` | Playwright-managed Chromium | All Playwright configs |
| `BENCHMARK_FILTER` | Unset | Storage benchmark runner filter |
| `FAKE_RAILS_*` | Unset | Fake Rails, seeder and synthetic-history live flows |

The database and Redis reachability probes run when the suite initializes. Export variables before running `cargo test`, `bun test`, or Playwright.

## 7. Commands

### 7.1 Full gate

```bash
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
git diff --check

cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- routes check
sha256sum -c tests/golden-vectors/MANIFEST.sha256

bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test
(cd admin-front && bun run build)
(cd merchant-front && bun run build)
(cd checkout-front && bun run build)
(cd fake-rails-front && bun run test:unit && bun run build)
(cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build)
(cd uat-studio && bun run build && bun run typecheck && bun test)
```

### 7.2 Core service & libraries

```bash
cd backend-rs

cargo test -p core-rs
cargo test -p pg-ledger -p pg-guard -p pg-flow-engine -p pg-workers -p pg-gov-exec
cargo test -p pg-crypto -p pg-objstore -p pg-report-engine -p pg-domain-gov
```

### 7.3 Edge backends and Fake Rails

```bash
cd backend-rs
cargo test -p admin-edge -p merchant-edge -p checkout-edge -p fake-rails-rs
```

### 7.4 Deploy CLI (`pgctl`) and daemons

```bash
cd backend-rs
cargo test -p pg-deploy-config -p pg-deploy-plan -p pgctl -p backup-daemon-rs -p object-storage-daemon-rs -p wal-fetch
```

These are unit-level suites. The daemon tests use fake command runners and file systems; they do not run a real WAL-G/Barman backup, S3 upload or PostgreSQL restore. The deploy tests plan and render hosts; they do not deploy a multi-host cluster.

### 7.5 Frontend unit checks

```bash
(cd admin-front && bun run test:unit)
(cd merchant-front && bun run test:unit)
(cd checkout-front && bun run build)
```

`tests/unit` is separate from the frontend `src/content/__tests__` checks:

```bash
(cd tests && bun run test:unit)
```

### 7.6 Mocked UI

```bash
cd tests
bun install
bunx playwright install chromium

bun run test                                              # admin, merchant, checkout
bunx playwright test -c playwright.exhaustive.config.ts   # four portals + live project
bunx playwright test -c playwright.exhaustive.config.ts e2e/exhaustive/exhaustive-admin-surface.spec.ts
```

The default and exhaustive configs start Vite preview servers on `5101`-`5104`. They run one worker, headless, with `ignoreHTTPSErrors`, `--no-sandbox`, no trace and screenshots only on failure. `reuseExistingServer: true` means a stale preview server can serve old assets; stop old previews before a debugging run.

### 7.7 Exhaustive runner

```bash
./scripts/run-exhaustive-suite.sh
./scripts/run-exhaustive-suite.sh --deploy
E2E_LIVE=1 ./scripts/run-exhaustive-suite.sh
```

The runner:

- runs the Rust workspace (`cargo test --workspace`) and Playwright/Vitest frontend suites;
- runs the seeder/deploy verification;
- runs the cross-service journey only when `E2E_LIVE=1`;
- optionally runs `scripts/deploy-localhost.sh` with `--deploy`.

`--deploy` runs the local deployment after the suites. If you want the cross-service journeys against a freshly deployed stack, deploy first with `./scripts/deploy-localhost.sh`, then run `E2E_LIVE=1 ./scripts/run-exhaustive-suite.sh` or the targeted Playwright command.

The runner does not preflight PostgreSQL, Redis, browsers or a live stack. A green run means "nothing that ran failed"; it does not mean every suite executed. Check the reported skips.

### 7.8 Benchmarks

```bash
export DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test
export STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379
export REDIS_URL=redis://127.0.0.1:56379

./scripts/run-benchmarks.sh
BENCHMARK_FILTER=write-path ./scripts/run-benchmarks.sh

# Direct Rust storage benchmarks
cd backend-rs && cargo test -p pg-objstore -- --ignored
```

The runner exits with code 2 when no database URL is configured. It prints p50/p95 values; it does not store a baseline. Benchmarks are regression ceilings, not capacity proofs. Run them on an idle machine and compare with a previous run on the same hardware.

### 7.9 UAT Studio (The Part Wall)

`uat-studio` is the standalone read-only Part Wall UAT server and SPA (42 screens, 18 wall actions, 18 areas, 3 Data Lab preparation actions and 40 server verifiers). Build, typecheck and test it:

```bash
cd uat-studio && bun install --frozen-lockfile && bun run build && bun run typecheck && bun test
```

Root Vitest catalog contracts (`unit/uat-redesign-contracts.test.ts` and `unit/guide-academy-contracts.test.ts`):

```bash
cd tests && bunx vitest run unit/uat-redesign-contracts.test.ts unit/guide-academy-contracts.test.ts
```

The browser spec mirrors the Part Wall gate checks against a deployed local test server (`deploy/deploy.local.env`). CI does not run it without a stack:

```bash
cd tests && UAT_URL=http://127.0.0.1:5299 \
  PLAYWRIGHT_CHROMIUM_EXECUTABLE=/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome \
  npx playwright test -c playwright.uat.config.ts
```

`UAT_URL` defaults to `http://127.0.0.1:5299`; `CHECKOUT_PORTAL_BASE` (default `http://127.0.0.1:8083`) selects the checkout status page host used by the `/pay/status` check. `PLAYWRIGHT_CHROMIUM_EXECUTABLE` is optional and falls back to the Playwright-managed Chromium.

## 8. Skip behavior

Suites skip explicitly when a required service is absent:

- Rust DB-backed tests check `PG_TEST_DATABASE_URL` / `DATABASE_URL` (`live_pg` tests).
- Redis-backed tests probe `STORAGE_TEST_REDIS_URL` / `REDIS_URL`.
- `tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts` skips unless `E2E_LIVE=1`; the link journey also skips unless `E2E_LINK_KEY` is set.
- `tests/e2e-live/live.spec.ts` has no skip guard; it fails when the configured deployed host is unreachable.

Consequences:

- A green `bun test` can contain skipped schema, ledger, storage, backup-admin, postgres-payment or exhaustive database coverage.
- A green Playwright run can be entirely mocked.
- A green exhaustive run can contain skips because the runner has no fail-on-skip policy.
- Benchmark database and Redis tests can skip while the script still exits successfully after the runner's URL check.

Always report whether PostgreSQL and Redis were available. A skipped suite is not a passing suite.

## 9. Run the local live stack

`scripts/deploy-localhost.sh` provisions and starts the full local stack:

```bash
./scripts/deploy-localhost.sh
(cd backend-rs && cargo run -p pgctl -- local status)
```

It expects PostgreSQL 18 on `127.0.0.1:5432`, generates certificates if missing, applies SQL migrations (`core-rs migrate deploy`), seeds baseline & Fake Rails data, builds the four portals and starts the Rust services + Vite preview servers:

| Service | Port |
| :--- | ---: |
| `core-rs` | 4000 (mTLS) |
| `fake-rails-rs` | 4104 |
| `admin-edge` | 4101 |
| `merchant-edge` | 4102 |
| `checkout-edge` | 4103 |
| `pg-admin-front` | 5101 |
| `pg-merchant-front` | 5102 |
| `pg-checkout-front` | 5103 |
| `pg-fake-rails-front` | 5104 |

It reads the local launcher's `.local/secrets.env` (or `LOCAL_SECRETS_FILE`) when present, but explicit environment variables win. It no longer ships default secrets: random secrets go to a mode 0600 `.local/secrets.env`, `DB_PASSWORD` is required and `NODE_ENV=production` is refused unless `LOCAL_TARGET=1`.

After the stack is up:

```bash
# Cross-service lifecycle probes
(cd tests && E2E_LIVE=1 E2E_LINK_KEY=<seeded-link-key> \
  bunx playwright test -c playwright.exhaustive.config.ts -g "cross-service lifecycle")

# Or run the whole exhaustive gate against the running stack
E2E_LIVE=1 ./scripts/run-exhaustive-suite.sh
```

`E2E_LINK_KEY` must identify an existing seeded payment link. There is no fixture generator for it; the link journey skips without one. The cross-service suite checks portals and backend health, the Fake Rails scenario guard and an optional checkout link lookup. It is not a full merchant-onboarding-to-cash-out browser journey.

### 9.1 External deployed stack

`tests/e2e-live/live.spec.ts` targets a deployed host. Override its committed defaults with environment variables:

```bash
cd tests
PG_ADMIN_URL=https://admin.example.internal:8443 \
PG_MERCHANT_URL=https://merchant.example.internal \
PG_CHECKOUT_URL=https://pay.example.internal \
PG_ADMIN_EMAIL=admin@example.internal \
PG_MERCHANT_EMAIL=merchant@example.internal \
PG_FINANCE_EMAIL=finance@example.internal \
PG_PASSWORD='...' \
bun run test:live
```

The spec probes both schemes, logs in, asserts the shell below the app bar, checks for no scaling transform or horizontal overflow, opens Disputes as finance, creates a gateway through the UI and renders the missing-link checkout surface. It does not provision the host, install certificates or clean up created records.

The committed defaults include a host address, internal emails and a test password. Treat them as compromised test credentials and always override them for a real environment.

### 9.2 Health checks

```bash
# Edge health
curl -fsS http://127.0.0.1:4101/health
curl -fsS http://127.0.0.1:4102/health
curl -fsS http://127.0.0.1:4103/health
curl -fsS http://127.0.0.1:4104/health

# Core health over mTLS
curl --cert .local/certs/admin-back-client.crt \
     --key .local/certs/admin-back-client.key \
     --cacert .local/certs/internal-ca.crt \
     https://127.0.0.1:4000/health
```

Core `/health` always returns HTTP 200; read `status` and `queue.degraded` in the body. Edge `/health` does not check core reachability, so a healthy edge can still return 502s.

## 10. Test data and cleanup

- Core/storage tests generate unique IDs and clean their own rows. Storage and audit tests create dedicated schemas and drop them.
- Fake-rails tests use temporary SQLite files and remove `-wal`/`-shm` siblings.
- Playwright UI tests mostly mock APIs and persist nothing.
- `tests/.gitignore` ignores `node_modules`; `tests/test-results` contains run output and is covered by the root ignore rules.
- The test database is disposable. Never point the suites at the application or production database.

## 11. Troubleshooting

| Symptom | Likely cause | Action |
| :--- | :--- | :--- |
| Every database suite is skipped | PostgreSQL is unreachable, the URL is wrong, or the probe ran before the URL was exported. | Start PostgreSQL, export the URL first, run `bun test --parallel=1`, verify with `psql "$DATABASE_URL" -c 'SELECT 1'`. |
| `database ... does not exist` | The test database was never created. | `createdb`, then run `cargo run -p core-rs -- migrate deploy` with the test URL. |
| `relation ... does not exist` | Migrations were not applied to the test database. | Apply migrations to the exact URL the suite uses. |
| Schema-version or stale-schema failure | Partial migration history. | Apply all committed migrations via `core-rs migrate deploy`. |
| Redis suites are skipped | Redis is not on `56379`, or only one URL variable is set. | Start Redis, set `STORAGE_TEST_REDIS_URL` and `REDIS_URL` before running tests. |
| mTLS/router tests fail on missing files | Certificates were not generated. | `cd backend-rs && cargo run -p pgctl -- pki dev --dir ../.local/certs`. |
| Typecheck or tests fail after a schema change | Generated Rust/UI types or schema snapshot are stale. | `cd backend-rs && cargo run -p core-rs -- schema codegen && cargo run -p core-rs -- schema snapshot`. |
| Playwright complains the browser is missing | Chromium is not installed. | `cd tests && bunx playwright install chromium`, or set `PLAYWRIGHT_CHROME_PATH`. |
| UI tests serve stale assets | `reuseExistingServer: true` reused an old preview. | Stop the old preview processes, then rerun. |
| Cross-service journeys are skipped | `E2E_LIVE` is not `1`, or `E2E_LINK_KEY` is missing. | Deploy the stack, export both values, rerun the targeted Playwright command. |
| Live spec cannot reach the host | The deployed URLs or credentials are wrong. | Export the `PG_*` variables; verify the host and both schemes manually. |
| Exhaustive runner is green but coverage looks low | Database, Redis, browser or live suites skipped. | Read the output; the runner has no fail-on-skip mode. Report the skipped groups. |
| Benchmark exits with code 2 | No database URL was supplied. | Export `DATABASE_URL`, `POSTGRES_TEST_DATABASE_URL` or `STORAGE_TEST_DATABASE_URL`. |
| Benchmark prints skips | PostgreSQL is unreachable, or Redis is absent for the live velocity path. | Fix the service and rerun; treat the previous result as partial. |
| `EADDRINUSE` on preview/backend ports | Another process owns `4000`, `4101`-`4104` or `5101`-`5104`. | Stop old local services (`cargo run -p pgctl -- local down`). |
| `bun test` from the repository root finds nothing | There is no root package manifest; suites are per workspace. | Run the command in the workspace that owns the tests. |
| Storage suites interfere with each other | Database suites ran in parallel against one database. | Use `--test-threads=1` for DB suites when sharing one database. |

## 12. Design references

- [`../project-design/INDEX.md`](../project-design/INDEX.md) — canonical design entrypoint.
- [`../project-design/parts/08-testing/00-strategy.md`](../project-design/parts/08-testing/00-strategy.md) — testing philosophy, gates and skip policy.
- [`../project-design/parts/08-testing/01-suite-catalog.md`](../project-design/parts/08-testing/01-suite-catalog.md) — actual suites and the gap against the historical plan.
- [`../project-design/parts/08-testing/02-fixtures-and-live-stack.md`](../project-design/parts/08-testing/02-fixtures-and-live-stack.md) — database/Redis fixtures, mock API and live stack.
- [`../project-design/parts/08-testing/03-benchmarks.md`](../project-design/parts/08-testing/03-benchmarks.md) — benchmark thresholds and missing capacity benchmarks.
- [`../project-design/parts/01-core-back/11-tests-and-benchmarks.md`](../project-design/parts/01-core-back/11-tests-and-benchmarks.md) — core test and benchmark inventory.
- [`../project-design/appendices/test-inventory.md`](../project-design/appendices/test-inventory.md) — generated file inventory.
- [`../project-design/appendices/env-and-config-matrix.md`](../project-design/appendices/env-and-config-matrix.md) — generated environment matrix.
- [`../project-design/appendices/api-route-matrix.md`](../project-design/appendices/api-route-matrix.md) — route surfaces exercised by the API matrices.

Historical test plans live under [`../design/`](../design/). They are reference only. Current behavior and coverage are the parts plus the code.

## Security & UI unit suites

Run UI unit suites directly in `tests/` (`bun test unit/`), `admin-front/` (`bun test`), `merchant-front/` (`bun test`), and `packages/ui/` (`bun run ui:test`).
