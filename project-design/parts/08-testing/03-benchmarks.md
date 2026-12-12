---
id: testing.benchmarks
title: Benchmarks and Performance Gates
status: partial
confidence: high
last_verified: 2026-12-12
verified_against: optimization-campaign-v3-r1b
code:
  - scripts/run-benchmarks.sh
  - backend-rs/BENCHMARKS.md
  - backend-rs/bins/pg-bench/**
  - backend-rs/tools/allocator-bench
  - backend-rs/tools/benchmark-snapshot.sh
  - backend-rs/tools/benchmark-pairs.py
  - backend-rs/reports/optimization-campaign-v3
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/pgctl/src/stress
design_sources:
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#7-testing-and-benchmarks
  - design/14-rust-port/08_verification_benchmarks_and_cutover.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/bins/pg-bench
  - backend-rs/tools/allocator-bench
  - backend-rs/tools/benchmark-snapshot.sh
  - backend-rs/tools/benchmark-pairs.py
  - backend-rs/reports/optimization-campaign-v3
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/backup-daemon-rs/tests
gaps:
  - The R0 campaign measured the Rust ledger (7,789.6 postings/s @ C=16, 0.0926 CPU-ms/posting); S1/S2 are now measured on the 2.5 GHz fixed-frequency host, but not yet at the 25k-45k P9 target.
  - The campaign v3 gate is single-host/single-source; a distributed generator fleet, a 30-minute R9 soak and multi-host topologies remain unmeasured.
  - `scripts/run-benchmarks.sh` runs correctness integration suites, not timed benchmarks; it has no stored baseline and no regression comparison.
  - `pg-bench` measures closed-loop stages from one source IP against one co-located host; a distributed agent fleet, a sustained (30-60 min) soak and a multi-host topology are not measured.
  - The `stress`/`capacity` profiles require explicit, reversible fixture overrides (velocity rules disabled, edge limiter raised); the measured saturation point therefore describes server capacity, not the shipped per-IP rate policy.
  - BL-4/5/6/7/9 (edge overhead, hot reads, memory, SSE, deploy outage) remain unmeasured on Rust; `pgctl stress` exercises deploy convergence, not request throughput.
  - No live replica failover, LSN-lag, deep-search or restore-duration benchmark exists.
  - Performance tests that remain in the tree have no absolute thresholds, so a 5-10x regression can pass.
---

# Benchmarks and Performance Gates

## 1. Purpose and scope

This part documents the performance evidence that actually exists after the Rust port: the storage/ledger integration suites run by `scripts/run-benchmarks.sh`, the allocator micro-benchmark, the deploy stress harness, and the gap against the design's capacity targets.

It does not cover correctness suites (`testing.suites`), fixtures (`testing.fixtures`) or the multi-machine lab (`testing.multi-machine-matrix`).

## 2. Design intent

`design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` targets:

- 50 million to 500 million+ financial records.
- 1,000+ sustained transactions per second.
- Sub-5 ms read latency.
- Horizontal scaling from one to N nodes per tier.
- LSN-aware replica reads with primary fallback.
- Multi-shard GL locking without hot-row deadlocks.
- A SHA-256 audit chain and a non-blocking log sink.
- Backup/restore drills that verify zero drift, shard parity and audit-chain integrity.

`design/14-rust-port/08_verification_benchmarks_and_cutover.md` adds the Rust acceptance targets:

| ID | Target |
| :--- | :--- |
| S1 | >= 4,500 ledger postings/s on one core node (then DB-bound) |
| S2 | <= 1.0 ms application CPU per posting |

## 3. As-built architecture

### 3.1 Runner

`scripts/run-benchmarks.sh`:

- Requires `DATABASE_URL`, `POSTGRES_TEST_DATABASE_URL` or `STORAGE_TEST_DATABASE_URL`; exits 2 otherwise. The Rust live suites themselves prefer `PG_TEST_DATABASE_URL` and fall back to `DATABASE_URL`.
- Defaults `REQUIRE_DB_TESTS=1`.
- Optionally honours `BENCHMARK_FILTER`.
- Runs, with `cargo test --release`:
  - `pg-db --test live_pg` (pools, migrations, list/query, replica routing, leader election, schema gate);
  - `pg-ledger --test live_pg` (posting, shard sequences, locks, checkpoint/parity, repair);
  - `core-rs --test migrate_pg --test seed_base_db --test admin_ledger`.
- Does not run the backup daemon, object storage, seeder volumes, search or the frontends.
- Does not store a baseline, compare runs or fail on a timing regression.

The name is historical: after the TypeScript retirement it is a release-mode integration run, not a benchmark. The timed harnesses in the tree are the live journey generator `pg-bench` (§3.6), the allocator project (§3.4) and the deploy stress harness (§3.5), which measures outage windows.

### 3.2 Ledger/storage correctness under release mode

The three suites above are the closest thing to a performance gate. They verify the properties that must survive optimisation:

- Balanced double-entry postings, gapless per-shard sequences, idempotent replay and shard parity.
- Wallet shard-0 locking, cash-out advisory locks and bounded reads.
- Checkpoint capture, gap/parity detection, CAS repair and the system equation.
- Migrations, SQL-only objects and the seed baseline.

They do not measure latency or throughput. The 2026-12-02 full run (5,301 Rust tests) is the correctness evidence.

### 3.3 Historical TypeScript baseline

`backend-rs/BENCHMARKS.md` records the pre-retirement load harness (`test/load/ledger-load.ts`, no longer in the tree) on the reference WSL2 host:

| Posters | Median posts/s | p50 | p95 | p99 | Errors | Invariants |
| ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 1 | 363 | 2.5 ms | 4.6 ms | 6.4 ms | 0 | D1-D5 PASS |
| 8 | 1,030 | 6.1 ms | 18.1 ms | 28.2 ms | 0 | D1-D5 PASS |
| 16 | 1,067 | 10.5 ms | 41.9 ms | 71.7 ms | 0 | D1-D5 PASS |
| 32 | 632 | 27.0 ms | 170.2 ms | 310.8 ms | 0 | D1-D5 PASS |
| 64 | 745 | 34.3 ms | 326.6 ms | 608.5 ms | 0 | D1-D5 PASS |
| 128 | 581 | 83.2 ms | 796.7 ms | 1,524.8 ms | 1 per run | D1-D5 PASS |

The measured CPU cost was about 4.0 ms per posting across the process tree. These numbers are a reference point only; no Rust equivalent (`pgctl bench ledger` was planned in the Rust design) exists, so S1/S2 remain unclaimed.

### 3.4 Allocator micro-benchmark

`backend-rs/tools/allocator-bench` is a standalone Cargo project (not a workspace member) that compares the system allocator, mimalloc and jemalloc on the allocation shapes the port performs: `serde_json` parse/serialise, typed round trips, short-lived strings/vectors and 4 KiB buffer churn, plus peak RSS for a retained set.

Results recorded in `BENCHMARKS.md`:

- mimalloc is 1.02-1.65x faster on the JSON/serde path in both the standalone and criterion harnesses (largest gains on parse and value round trip).
- Peak RSS for 20,000 retained events: ~34.4 MiB system vs ~28.4 MiB mimalloc (about 17% lower).
- jemalloc could not be built on the host (`make` absent) and remains an open comparison.

Decision: mimalloc is the allocator for the Rust port. The library crates stay allocator-agnostic.

### 3.5 Deploy stress and lab intensity

- `pgctl stress` runs deploy convergence scenarios under DB load, portal traffic, faults and configuration tampering. It measures outage windows and service identity, not request TPS.
- `pgctl lab` resolves an intensity preset (`smoke`, `standard`, `stress`, `chaos`) with `target_tps`, `concurrency`, `durationSec`, `readSamples`, `backupTimeoutSec` and SLO thresholds, but its current gates are health/pgbouncer/redis/migrations/ledger/object-storage/TLS/backup-restore. No checkout/open-loop TPS gate is implemented.
- Both are manual and credential-gated; no live run is recorded in this tree.

### 3.6 Live checkout journey harness (`pg-bench`)

`backend-rs/bins/pg-bench` is the env-driven journey harness. It reads the same deployment `.env` contract as `pgctl` through `pg-deploy-config`, resolves the target URLs/services with `pg-deploy-plan`, and has five commands:

| Command | What it does |
| :--- | :--- |
| `plan` | Prints the resolved hosts, services, ports, public/edge URLs, limits and the parsed connection targets without contacting the target. |
| `preflight` | Proves core/edge/Fake Rails health, merchant login, the API token, a visible checkout, the database read path and the optional SSH/psql transport. It also measures the payer origin's pooled `/health` RTT (the network floor used in the report). |
| `fixtures` | Creates a namespaced merchant API token and an external payment-link pool, optionally writes an expiring route-health override, relaxes velocity rules, loads a clean Fake Rails scenario and raises the two edge limiters. |
| `run` | Executes the selected stages, samples the host/DB at 1 Hz over SSH, and writes the report. |
| `cleanup` | Revokes the run token, cancels its still-pending links and restores every fixture mutation from `fixtures.json`; `run` calls it automatically on success or failure. |

Scenarios are `checkout-page`, `checkout-initiate`, `checkout-confirm`, `checkout-e2e` (page → initiate → confirm), merchant `link-create` and `mixed`. The journey uses the seeded Edfali OTP rail; the OTP is derived from the gateway reference and confirmation only reaches `SUCCEEDED` after the guard pipeline (velocity, AML, screening, form), slot reservation, the double-entry posting and the Fake Rails response all succeed.

Two runner modes:

- **Open loop** (`--stages 1,2,4…`): a fixed offered rate per second. It is a latency/rate curve; requests still running at the stage deadline are aborted and counted as `dropped`.
- **Closed loop** (`--closed-loop`): `--stages` are concurrency levels; each worker sends a journey back-to-back and the completed journeys per second are the measured throughput. This is the mode for **resource stress**: it shows the throughput plateau and the resource that saturates, without the open-loop queue hiding the limit. Requests in flight at the deadline are reported as `cutoff` (one per worker), not as errors.

Every fixture mutation is explicit and reversible:

| Flag | Effect | Cleanup |
| :--- | :--- | :--- |
| `--route-health=override` | Writes an expiring `HEALTHY` `rail_routes` override so an open breaker does not hide the capacity signal. | Deletes the override / restores the recorded previous row. |
| `--velocity=relaxed` | Snapshots every `velocity_rules.active` and disables the active rules, because the seeded `END_CLIENT_IP` rule correctly blocks the 13th attempt from one IP in 15 minutes. | Restores each rule to its recorded state. |
| `--fake-rails=clean` | Saves the Edfali scenario JSON and loads the clean preset (no faults/latency). | Restores the previous scenario JSON. |
| `--raise-limits` (automatic in `--profile capacity` and `--profile stress`) | Backs up `/etc/pg/pg-checkout-back/config.env` and `/etc/pg/pg-merchant-back/config.env`, raises the pay/API/external limits and restarts the two stateless edges. | Restores both files byte-for-byte and restarts; a missing backup fails closed. |
| always | The API token and links are namespaced to the run id and `fixtures.json` records the token id, links and overrides. | `pg-bench cleanup --run <dir>` revokes the token, cancels its still-pending links and restores the overrides; the state is marked `cleaned` so it cannot be reused. |

`--profile as-deployed` measures the stack exactly as shipped. `--profile capacity` / `--profile stress` raise the limits; `stress` is the profile used with `--closed-loop`. The report does **not** use absolute latency as the capacity knee: every journey includes one network RTT per HTTP request. Latency is kept as a secondary payer view, with a measured network floor and a server-side estimate.

The report contains:

- **Results**: target/concurrency, completed rate, success/failure/cutoff, p50/p95/p99.
- **Stress result**: max throughput, the first saturated stage, the limiting resource (CPU/memory/DB connections/lock waits/I/O/errors/plateau), per-tier CPU shares, the hottest tier, network floor versus raw and server-side p50, and remaining headroom.
- **Scaling projection**: 2×/4× CPU, DB connections, lock contention, memory and split-tier scenarios, each with a basis and confidence, labelled as model-based projections.
- **Resource use per stage**: CPU average/peak, load per core, memory used, DB connection usage, waiting locks average/peak, commits/s, WAL MB/s and the hottest tier.
- **Latency (secondary)**: the 2,500 ms payer SLO view, clearly separated from capacity.
- `stages.csv`, `resources.csv`, `samples.jsonl` and `fixtures.json` beside the Markdown/JSON report.

The sampler reads host `/proc/stat`, `/proc/net/dev` and memory data, and PostgreSQL statistics. It attributes service CPU by matching `/proc/<pid>/stat` process names (falling back to the command basename) even when several tiers share one systemd unit. CPU deltas track PID and process start time, so a recycled PID or a process exit cannot subtract earlier CPU time. CPU used by processes between observations can be missed, and summed per-process RSS can count shared pages more than once. Host-wide CPU busy/iowait remain independent readings.

The v3 campaign's W5 instrumentation adds PostgreSQL 18 checks for WAL full-page images and buffer exhaustion, timed and requested checkpoints, per-cache SLRU hits/reads/flushes, and per-table update/HOT update counts. `summary.json` records stage deltas, HOT percentages and their first-to-last database sample interval; `server.jsonl` retains raw counters. Remote measurements require synchronized database and generator clocks. Missing or detectably reset counters do not report zero deltas, and tables with no updates in a stage have no HOT percentage. For W1 low-concurrency latency, run closed-loop stages `1,4` alongside the saturation stages.

`bash backend-rs/tools/benchmark-snapshot.sh <new-archive.tar>` saves current backend build inputs and their SHA-256 to scratch storage outside the checkout. Extract each benchmark arm into a separate build directory; snapshot creation does not use Git staging, commits, or tags.

Measured **2026-12-06** on the single-host test deployment (`102.203.203.96`, 2 vCPU, 3.9 GB). The final run used a 256-link pool, direct core→PostgreSQL, the Live plane only (Sandbox/backup/object vault stopped), `--profile stress --closed-loop`, 15 s stages and a 3 s warm-up; the generator's RTT was ≈114 ms.

| Concurrency | Achieved/s | Success | Failure | p50 | p95 | p99 | CPU avg/max | load/core | locks avg/max | Hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 16 | 6.40 | 96 | 0 | 2,232 ms | 3,762 ms | 3,966 ms | 93% / 98% | 1.23 | 0.0 / 0 | postgresql 79% |
| 32 | 6.87 | 103 | 0 | 3,926 ms | 4,516 ms | 4,632 ms | 96% / 100% | 1.82 | 0.2 / 1 | postgresql 84% |
| 48 | 7.07 | 95 | 11 | 6,066 ms | 7,876 ms | 8,212 ms | 94% / 99% | 3.06 | 0.8 / 6 | postgresql 84% |

- **Clean peak: 6.87 journeys/s at concurrency 32**, up from **4.80/s** in the pre-optimization run (+43%); at concurrency 48 the box reaches 7.07/s but returns 11/106 errors, so that is past the safe operating point.
- **The full co-located service set** (Sandbox core, backup daemon, object vault restarted) gives 5.60/s at concurrency 16 and 6.53/s at 32. The extra services cost about 5–8% on this 2-core box.
- **CPU is the hard limit** in every final run (96–100% host CPU). PostgreSQL is the hottest tier (79–84% of one core), then core (~30–35%), Fake Rails (~30%) and the edges (~5%).
- **Network floor:** ~114 ms RTT × 3 requests = 343 ms. At concurrency 16 the raw p50 is 2,232 ms (server-side estimate ~1,889 ms; network ~15%); at 32 the raw p50 is 3,926 ms (server-side ~3,583 ms; network ~9%). For a single-request page the network share is much higher (~72% in the 0.2/s probe); the three-request checkout journey is dominated by server processing and queueing.
- **What made the difference:** direct core→PostgreSQL on the co-located host (PgBouncer was 27% of one core and the connection hop was removed), sharded daily-balance projection, 1 s visibility/AML caches, enum-typed AML status predicates with covering indexes, a `merchant_events` dedupe index, correct 1 GiB/3 GiB PostgreSQL sizing on the 4 GiB host, and measuring Live-only.
- **Scaling projections:** 2× CPU ≈ 12.8 journeys/s at the saturation point; 4× CPU ≈ 25.6/s (upper bound; PostgreSQL WAL/locks will bite first); moving PostgreSQL to its own host removes co-located CPU/disk contention. These are projections, not measurements on larger hardware.
- **Link-create validation:** 24/24 creates at p99 198 ms; cleanup revoked the token and cancelled all pending run links.

The full evidence and change list are in `docs/reports/2026-12-06-checkout-path-optimization.md`.

The as-deployed policy is a separate number: the checkout edge allows 120 pay requests per 60 s per source IP, and Nginx/Fake Rails add their own limits. A single source IP cannot reach the stress knee without `--profile stress`; both numbers must be stated together. The result is also a single-host, single-generator lower bound: distributed clients, a sustained soak and a multi-node database remain unmeasured (GAP-093).

### 3.7 What is not measured

- **Rust ledger throughput/CPU per posting.** S1/S2 unmeasured.
- **Distributed/sustained checkout capacity.** `pg-bench` measures closed-loop stages from one source IP against one co-located host; no agent fleet, multi-hour soak, inbound-callback/list-read mix, oversell assertion or multi-host topology has run.
- **Edge proxy overhead and hot reads.** `pg-bench` goes through the public edge but does not isolate edge-only overhead, and no `oha`-style hot-read client exists.
- **Memory growth during load.** The sampler reports available host memory, not process RSS/PSS.
- **SSE streams at 1k/5k.** No stream load test.
- **Merchant webhook delivery throughput.** No receiver/load test.
- **Deep search latency/relevance.** No trigram/index benchmark.
- **Live replica failover, LSN wait and lag percentiles.**
- **Restore duration, WAL replay and backup throughput.**
- **Synthetic seeder volume/runtime.**
- **Frontend bundle/first-render/search-index budgets.**

### 3.8 Strategy to add the missing benchmarks

1. **Ledger load harness.** Port the historical `ledger-load` to a Rust binary (or `pgctl bench ledger`) that drives the production posting path at 1/8/32/128 posters, proves D1-D5 after every level, prints p50/p95/p99 and CPU/posting, and stores a JSON report with the host fingerprint. Acceptance: S1/S2 measured on the reference host and a documented hardware baseline.
2. **Checkout/edge open loop.** Started: `pg-bench` (§3.6) now drives page/initiate/confirm and merchant link-create with reversible fixtures and a scaling report. Next: a distributed agent mode, a 30-60 minute soak, inbound-callback and list-read mixes, oversell/conflict assertions, and a CI run against a disposable lab so every release has a knee.
3. **Volume dataset.** Seed at least 10 million attempts/journal lines and measure the hot list, dashboard, search and reconciliation queries at 10M and 100M rows.
4. **Replica benchmark.** Real streaming replica: lag, `atLeastLsn` wait, fallback rate and failover duration under write load.
5. **Restore drill timing.** Time a scratch restore from each backup target, including WAL replay, then run invariant, shard parity and audit-chain checks.
6. **Search and seeder.** Measure index build/size and Arabic/English query latency; measure seeder generation/sync per profile.
7. **Frontend budgets.** Bundle-size, first-contentful-paint, search-index build and large-table render budgets enforced in CI.

Every benchmark should emit a machine-readable JSON report and store it as a CI artifact. A missing database or Redis must fail a release-candidate gate, not silently pass.

## 4. Contracts and invariants

1. **A benchmark requires a real database.** The runner refuses to start without a database URL.
2. **Redis performance is optional.** Redis suites skip when absent; the skip is printed.
3. **Thresholds are regression guards, not capacity claims.** The tree currently has no thresholds.
4. **Reported values must be compared across runs on the same hardware.** No baseline file exists.
5. **Benchmarks must clean up.** Live tests use disposable databases or their own schemas.
6. **A skipped benchmark is not a passing benchmark.** CI must report it.

## 5. Data / API / config / deployment surface

| Item | Value |
| :--- | :--- |
| Runner | `scripts/run-benchmarks.sh` |
| Journey load generator | `backend-rs/bins/pg-bench` (`plan`, `preflight`, `fixtures`, `run`, `cleanup`) |
| Journey env input | the deployment `.env` parsed by `pg-deploy-config`; SSH/psql for fixtures and the host/DB sampler |
| Journey scenarios | `checkout-page`, `checkout-initiate`, `checkout-confirm`, `checkout-e2e`, `link-create`, `mixed` |
| Journey report | `reports/bench/<run-id>/{report.md,summary.json,stages.csv,resources.csv,samples.jsonl,fixtures.json}` |
| Database URL inputs | `DATABASE_URL`, `POSTGRES_TEST_DATABASE_URL`, `STORAGE_TEST_DATABASE_URL` |
| Redis URL input | `STORAGE_TEST_REDIS_URL` |
| Filter | `BENCHMARK_FILTER` |
| Release test suites | `pg-db --test live_pg`, `pg-ledger --test live_pg`, `core-rs --test migrate_pg --test seed_base_db --test admin_ledger` |
| Allocator project | `backend-rs/tools/allocator-bench` |
| Deploy stress | `backend-rs/bins/pgctl/src/stress` |
| Lab intensity | `backend-rs/bins/pgctl/src/lab/plan.rs` |
| Historical baseline | `backend-rs/BENCHMARKS.md` |

The expected local services are PostgreSQL 18 on `55432` and Redis on `56379`.

## 6. Operational usage

```bash
# Required database
export DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test
export STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379

# Release-mode storage/ledger integration suites
./scripts/run-benchmarks.sh

# Filter one suite
BENCHMARK_FILTER=shard ./scripts/run-benchmarks.sh

# Allocator micro-benchmark
cd backend-rs/tools/allocator-bench
cargo run --release -- smoke
cargo bench --no-default-features --features mimalloc -- --warm-up-time 1 --measurement-time 5 --sample-size 50

# Deploy stress (manual, real host)
cd backend-rs && cargo run -p pgctl -- stress list

# Resource stress: closed-loop concurrency levels, the capacity answer
cd backend-rs
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env plan
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env preflight
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env run \
  --run-id bench-stress-001 --profile stress --scenario checkout-e2e --closed-loop \
  --stages 4,8,16,32 --duration 15s --warmup 3s --links 6 --velocity relaxed

# Open-loop rate/latency curve (secondary; not the capacity knee)
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env run \
  --run-id bench-rate-001 --profile capacity --scenario checkout-e2e \
  --stages 1,2,4,6,8 --duration 10s --warmup 2s --links 6 --velocity relaxed

# As-deployed policy, no capacity overrides
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env run \
  --run-id bench-asdeployed-001 --profile as-deployed --scenario checkout-e2e \
  --stages 0.5 --duration 60s --warmup 5s --links 3

# Restore every fixture mutation if a run was killed before its cleanup
cargo run --release -p pg-bench -- --env ../deploy/pg-dev/deploy.env \
  cleanup --run reports/bench/bench-001
```

`pg-bench` refuses to reuse a `fixtures.json` already marked `cleaned`. `--profile capacity`/`--profile stress` disable velocity rules and raise the checkout/merchant edge limits; `cleanup` restores the exact previous rule states and env files. Run on an idle machine, record the printed values and compare with the previous run on the same hardware. Do not run benchmarks concurrently with DB test suites.

## 7. Status and deviations

### Implemented

- Release-mode storage/ledger/seed/admin integration suites with `REQUIRE_DB_TESTS=1`.
- `pg-bench`: env-driven checkout journey generator with preflight, reversible fixtures (token/links, route override, velocity rules, Fake Rails scenario, edge limits), open-loop rate stages and closed-loop concurrency stages, 1 Hz host/DB/cgroup sampling, resource-saturation analysis (CPU, iowait, memory, DB connections, waiting locks, throughput plateau), per-tier CPU shares, network-adjusted latency and scale projections. Measured 2026-12-06 on the live single-host test deployment: 6.40/6.87/7.07 journeys/s at concurrency 16/32/48 (7.07 with 11 failures at 48); clean peak 6.87/s, up from 4.80/s before the optimized run. CPU is the hard limit; PostgreSQL is the hottest tier.
- Fresh 2026-12-08 test-server smoke (single host, 2 vCPU/4 GiB, schema 48, 73 migrations, direct PostgreSQL, 1 GiB/3 GiB/8 MB/150): preflight ready; clean closed-loop concurrency 8 gave **8.73 journeys/s, 131/131 successes**, p50/p99 886/1,274 ms, CPU 74–81%, PostgreSQL the hottest tier at 66%. With only six links, concurrency 16 produced 78 failures (50 `ATTEMPT_NOT_CONFIRMABLE` slot collisions and 28 `PAYMENT_UNKNOWN` egress timeouts) and concurrency 32 hit nginx's 50 r/s per-IP limit (2,477 `429`s). This is a **smoke**, not a capacity claim; the clean point is above the previous 6.87/s live peak. Cleanup restored 7/7 velocity rules, `PAY_RATE_LIMIT_MAX=120`, revoked the run token, cancelled all six links and cleared the route override.
- Allocator micro-benchmark and the mimalloc decision.
- Deploy stress scenarios (unit-tested harness; manual live run).
- Lab intensity presets with TPS/SLO fields.

### Partial

- The "benchmark" runner is a correctness suite.
- `pg-bench` covers one source IP against one co-located host; distributed agents, a sustained soak and multi-host topologies are not built.
- Lab intensity exists but the TPS gates are not implemented.
- The historical TypeScript baseline is the only ledger throughput evidence.

### Missing / deferred

- Rust ledger throughput/CPU harness (S1/S2).
- Distributed checkout/edge capacity, memory/RSS, SSE and webhook throughput.
- Replica, deep-search, restore-duration, seeder-volume and frontend budgets.

### Known bugs / risks

- **False capacity claim:** 1,000+ TPS and sub-5 ms reads are not measured on Rust.
- **As-deployed vs stress capacity:** the shipped velocity rules and edge limits cap a single source IP far below the measured saturation point; a report must state which overrides it used, and `stress`/`capacity` numbers must never be presented as the shipped per-IP policy.
- **False green:** the runner exits successfully even when Redis tests skip.
- **Regression blindness:** no stored baselines or statistical comparison.
- **Misleading name:** `scripts/run-benchmarks.sh` no longer runs timed benchmarks.

## 8. Verification and tests

The 2026-12-06 evidence is the live closed-loop stress run in §3.6 (`pg-bench --profile stress --scenario checkout-e2e --closed-loop --stages 16,32,48`, 256-link pool, direct core→PostgreSQL, Live only): 6.40/6.87/7.07 journeys/s, clean peak 6.87/s at concurrency 32, 0 failures through 32 and 11 at 48, CPU 96–100%, PostgreSQL the hottest tier. The full co-located pass gives 5.60/6.53/s. Cleanup restored 7/7 velocity rules, `PAY_RATE_LIMIT_MAX=120`, revoked the run token and cancelled all pending run links. The open-loop 1/2/4/6/8 curve is retained as the secondary latency view. `cargo test -p pg-bench` (17 tests) and `cargo clippy -p pg-bench --all-targets -- -D warnings` pass.

The 2026-12-02 release-mode suite and the allocator project were not re-run by this documentation task. A run must state whether PostgreSQL and Redis were available; without both, the result is a partial benchmark, not a capacity statement.

## 9. Source references

### Design sections

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 7.
- `design/14-rust-port/08_verification_benchmarks_and_cutover.md` (BL-1..BL-9, S1/S2).
- `design/15-system-finalization/00_full_system_finalization_plan.md`.

### Code paths

- `scripts/run-benchmarks.sh`
- `backend-rs/BENCHMARKS.md`
- `backend-rs/bins/pg-bench/**` (`main`, `config`, `ssh`, `preflight`, `fixtures`, `load`, `sampler`, `report`)
- `backend-rs/tools/allocator-bench/**`
- `backend-rs/crates/pg-db/tests/live_pg.rs`
- `backend-rs/crates/pg-ledger/tests/live_pg.rs`
- `backend-rs/bins/core-rs/tests/{migrate_pg,seed_base_db,admin_ledger}.rs`
- `backend-rs/bins/pgctl/src/stress/**`

### Generated appendices

- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-03: initial canonical part with the TypeScript storage benchmark matrix.
- 2026-12-02: rewritten for the Rust tree; the release-mode integration runner, allocator decision, historical baseline and unmeasured Rust targets are now explicit.
- 2026-12-06: added `pg-bench`: the env-driven checkout journey harness with reversible fixtures, 1 Hz host/DB sampling and a scaling report; recorded the live single-host knee (6 journeys/s stable, first breach at 8/s, 210/210 journeys successful) and documented the as-deployed per-IP limits.
- 2026-12-06: optimized the checkout path after the first stress result: direct core→PostgreSQL (PgBouncer removed on the co-located host), sharded daily-balance projection, 1 s visibility/AML caches, enum-typed AML predicates with covering indexes, a `merchant_events` dedupe index, and 1 GiB/3 GiB PostgreSQL sizing. Final clean peak 6.87 journeys/s (+43% over the 4.80/s baseline); 7.07/s at concurrency 48 with 11 failures. See `docs/reports/2026-12-06-checkout-path-optimization.md`.
- 2026-12-06: made resource saturation the primary stress result. Added closed-loop concurrency stages, cumulative CPU/iowait/net and cgroup-v2 per-service CPU sampling, DB connection/lock/WAL/commit deltas, deadline cutoff accounting, per-tier CPU shares, a measured network floor with a server-side latency estimate, and resource-based scale projections (`resources.csv`). Live closed-loop run: 6.40/6.87/7.07 journeys/s at concurrency 16/32/48, clean peak 6.87/s at 32, CPU saturation at 16 (93%), PostgreSQL the hottest tier, and a confirmed throughput plateau. The full co-located pass gives 5.60/6.53/s.
- 2026-12-08: fresh test-server smoke after the redeploy: 8.73 journeys/s at concurrency 8 with 131/131 successes (p99 1.27 s), then slot/egress failures at 16 with a six-link pool and nginx `429`s at 32. Reported as a smoke, not capacity; the clean point is above the previous 6.87/s live peak.

## Campaign v2 final numbers (2026-12-08)

- W1 checkout-e2e 1,352.70 j/s @ C=32 (0 err, p50/p99 23.0/33.2 ms); W2 co-located 1,388.65;
  W3 mixed 2,136.93; W4 ledger 11,404.3 @16 / 11,842.1 @32 (D1-D5); W6 idle 48.45/51.52 SQL/s,
  transactions 12.61 ms, search 90.45 ms, merchant payments 2.60 ms; W8 0x500, 0 panics; W9
  393.13 j/s with 73 migrations. See `backend-rs/reports/optimization-campaign-v2/round-10/`.

## Active backend optimization workflow — V5 (2026-12-12)

`backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V5.md` supersedes the v3.3 and v4 procedures below for new work. Start from the current working tree, screen small changes with focused tests and cost counters, then compare affected release workloads against the last passing build and cumulatively against the start. Every guarded median must be at least as good; missing or inconclusive evidence blocks acceptance. Maintenance fixes need a reproducer and the same guards. Raw runs stay outside Git. This is an execution policy, not a new performance result or an automated CI gate.

## Historical campaign v3 measurement doctrine (2026-12-11)

`ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V3.md` (v3.3) makes the performance gate non-waivable.
R0 freezes the harness and measures the noise floor; every later round is compared with its
immediate accepted predecessor using **3 interleaved paired trials** (counterbalanced `A/B`,
`B/A`, `A/B`, one discarded warm-up pair) and escalates to 5 only when a guarded metric dips below
`ε` or the primary improvement is not sign-consistent (hard cap 5, no rerolls).

- Build each side Fat LTO from its own scratch source snapshot (`backend-rs/tools/benchmark-snapshot.sh`
  captures the build inputs and SHA-256 outside the checkout). Each side runs its own binaries,
  migrations and PostgreSQL config on a fresh clone of the same deterministic seed template.
- Lock the CPU governor to `performance`, record temperatures/frequencies, and let only the
  disposable scratch stack run. `perf record -F 999 -g --call-graph dwarf` captures `core-rs` and
  `postgres` at W1 `C=32`; `perf_event_paranoid=2` limits it to user-space frames.
- W1 includes `C=1,4` beside `8,16,32` so per-request RTT savings are separated from closed-loop
  saturation. `resources.csv` carries `wal_fpi`, `wal_buffers_full`, checkpoint `timed/requested`,
  SLRU reads/flushes, `xact_per_success`, `attempts_hot_pct` and `outbox_hot_pct`, alongside the
  per-tier CPU percentages.
- The gate is `Q` (paired-trial median ratio, `>1` better) with the A/A-measured `ε`. A round is
  accepted only with zero guarded-metric regression beyond `ε`, a sign-consistent primary
  improvement of at least `max(ε, 1%)`, at least one headline improvement beyond `ε`, and the
  cumulative-vs-R0 check. A rejected round leaves its changes in the tree and blocks the next round.
- Fixture overrides used by every benchmark arm (never by W9 dev-parity): active-gateway `LIVE`
  endpoint redirected to Fake Rails with the original flow, deterministic funded
  `091%06d0` Fake Rails accounts, `FAKE_RAILS_FAST_TEST=true`, raised edge limits and
  `--velocity relaxed`. No core money, ledger, guard, outbox or schema code is changed.

R0 raw evidence and verdicts live in `backend-rs/reports/optimization-campaign-v3/round-00/`.


## Campaign v3.3 R0 sealed baseline (2026-12-11)

The v3.3 rig qualified after A/A attempt 14: W1 ε **0.907%**, W3 ε **0.500%**, W4 ε **1.169%**
(limit 2%); frozen per-metric floor in `backend-rs/reports/optimization-campaign-v3/round-00/epsilon.json`.
The baseline is 5 B-arm trials of the sealed Fat-LTO snapshot
`c1b42b44…` at fixed 2.5 GHz P / 1.8 GHz E (turbo off), services on CPUs 4–15, generator 2–3,
desktop 0–1, `RUST_LOG=warn`, post-clone `sync`, 10 s cool-down and pre-stage checkpoint phase-lock.
W1 **670.1 j/s @ C=32** (p50 C1/C4/C32 8.44/10.85/46.00 ms; xact/j 11.54), W2 **647.8**, W3
**17,808 req/s**, W4 **7,789.6 post/s**, W6 idle **12.18 SQL/s** and 500k reads
17.78/491.64/1.73 ms, W8 PASS, W9 fresh install 76 migrations/schema 49 with SQLite Fake Rails,
W10 PASS. Ceiling A (23 non-core indexes dropped) **825.1 j/s, HOT 61.8%, +23.1%**; Ceiling B
(8 FKs dropped) **657.7 j/s, −1.8%**, so P6 has no positive throughput case from R0.

The gate is non-waivable: R1–R9 must show `Q ≥ 1−ε` on every guarded metric and a sign-consistent
primary improvement `≥ max(ε, 1%)` against the immediate predecessor, plus the R0 cumulative check;
R10 is verification-only and must show no regression vs R9 and improvement vs R0 on every
pre-registered primary metric. The raw trial CSVs and six round artifacts are under
`backend-rs/reports/optimization-campaign-v3/round-00/`.

## Campaign v4 adaptive doctrine (2026-12-11 amendment)

The v3.3 **execution strategy** (rigid R0–R10 ordering, mandatory P1–P14, fixed 3–5 trial caps,
stop-after-three-failures) is superseded by
`backend-rs/reports/optimization-campaign-v3/AMENDMENT_V4.md`. The measurement discipline and the
safety invariants are retained and strengthened:

- **Loop.** PROFILE → RESEARCH → PRIORITIZE → EXPERIMENT (one high-risk architectural hypothesis per
  experiment) → CHALLENGE (independent read-only review) → VALIDATE → ACCEPT/REJECT → REPROFILE.
  P1–P14 are hypotheses, not obligations; architectural refactoring is permitted.
- **Acceptance.** Improvement must be demonstrated against **both** the last accepted state and R0,
  with no material regression in any guarded metric. Sampling is pre-registered and statistically
  bounded (3 counterbalanced pairs, escalation to 5, or a declared CI rule) instead of an
  arbitrary cap; inconclusive results remain unaccepted. W1–W10 remain, extended with mixed,
  open-loop, burst, saturation and sustained-load scenarios where the harness can express them.
- **Durability.** `EXPERIMENTS.md` (append-only hypothesis/verdict ledger), `ACCEPTED_STATE.json`
  (accepted snapshot, ε, harness) and `CHECKPOINT.md` (resumable state) live beside the round
  reports. Existing reports are preserved; every failed hypothesis stays as research evidence.
- **Ceiling.** Completion may only be reported as VERIFIED CEILING, BLOCKED or IN PROGRESS, and a
  ceiling claim needs saturation/service-demand models, bounds, quantified headroom with
  uncertainty, competing-architecture ablations, independent adversarial review and cumulative
  performance/reliability verification. Otherwise it is UNPROVEN.

The original R1 acceptance was revoked; R1b was accepted on 2026-12-12 (see the E-001b tracker entry).
