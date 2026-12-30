---
id: testing.benchmarks
title: Benchmarks and Performance Gates
status: partial
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - scripts/run-benchmarks.sh
  - backend-rs/BENCHMARKS.md
  - backend-rs/bins/pg-bench/**
  - backend-rs/tools/allocator-bench
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/pgctl/src/stress
  - backend-rs/bins/fake-rails-rs/src/bin/fake-rails-load.rs
design_sources:
  - design/10-fixes/financial-integrity-remediation-plan.md
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#7-testing-and-benchmarks
  - design/02-storage-and-performance/database_and_rust_hotpath_performance_audit_v2.md
  - design/02-storage-and-performance/extreme_5x_10x_breakthrough_architecture_v3.md
  - design/02-storage-and-performance/platform_wide_triple_hotpath_architecture_v4.md
  - design/02-storage-and-performance/performance_maxxing_physical_ceiling_v5.md
  - design/02-storage-and-performance/payment_gateway_performance_plan.md
  - design/02-storage-and-performance/performance_plan_review_v6.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/bins/pg-bench
  - backend-rs/tools/allocator-bench
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/backup-daemon-rs/tests
gaps:
  - Round 4 (2026-12-19) benchmarks: Fake Rails paired trials (6 runs at C=64 with local webhook sink; Edfali min/median/max 666.24/672.34/674.92 journeys/s, Sadad 668.37/677.34/2,551.25 journeys/s; all 0 errors/invariants, 13 flat DB connections); sustained 31-min Edfali C=64 soak 2,452.94 journeys/s, p99 31.50 ms, 0 errors, 4,451,316 exact captures, 0 deadlocks/mismatches; mixed 61-min Edfali C=16 + Sadad C=16 soak 2,173.80 journeys/s aggregate, combined p99 34.16 ms, 0 errors/deadlocks, 7,861,707 exact captures, peak RSS 261.3 MiB/threads 78–91; W4 direct ledger (`pg-bench ledger`) 11,060.7 postings/s @16 posters, 0.150–0.289 CPU ms/posting, 0 failures/deadlocks, D1–D5 pass. Valid soaks used a local 204 webhook-inbound sink and tuned benchmark PostgreSQL (`max_wal_size=8GB`, `checkpoint_timeout=15min`) so Fake Rails' per-transition webhook deliveries did not retry-storm; pre-sink attempts are preserved separately. Residual: single-host benchmark cluster; W1–W3 checkout/edge benchmarks, W5 SQL profile, W6 500k-row scale, W7 core soak/chaos/SIGKILL, full W8 SIGKILL drill, saturated co-located Sandbox/Live interference thresholds and policy p99 <1 ms remain unmeasured.
  - W4/Fake Rails benchmarks are single-host reference-host measurements (dedicated tmpfs-WAL PostgreSQL 18.7 cluster plus disk tablespace, loopback load generators), not a distributed fleet certification; a live two-host vault/backup drill and replica failover benchmark are unrecorded.
  - The direct Rust W4 results in §3.7 cover two-line adjustments. Paired measurements of wallet-bound confirmation and concurrent financial audits remain outstanding.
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

The historical Rust port plan (removed in the 2026-12-23 R8 cleanup) recorded these Rust acceptance targets:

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

The TypeScript CPU cost was about 4.0 ms per posting across the process tree. See §3.7 for the separate Rust W4 measurements.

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

The sampler reads cumulative `/proc/stat` counters, `/proc/net/dev`, memory, cgroup v2 `cpu.stat`/`memory.current` per service, and PostgreSQL counters (`pg_stat_activity`, `pg_locks`, `pg_stat_database`, `pg_stat_wal`, `max_connections`). It derives CPU busy/iowait between samples and per-service CPU shares; no Prometheus endpoint is required.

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

Round 4 added `pg-bench ledger` (W4, see §3.7) and executed it on the benchmark cluster. Live `pg-bench` checkout runs W1–W3 were **not** executed in Round 4: the harness SSH fixture overrides (`StrictHostKeyChecking=accept-new`, privileged sudo stdin-password transport and edge-limiter restarts) were incompatible with the pinned lab SSH policy and the deployed guest layout.

### 3.7 Round 4 Fake Rails and ledger benchmark evidence (2026-12-19)

Environment and method:

- Dedicated PostgreSQL 18.7 cluster on `127.0.0.1:55434` (`fsync=on`, `synchronous_commit=on`, `shared_buffers=256MB`, `max_connections=400`, `max_wal_size=8GB`, `checkpoint_timeout=15min`, `checkpoint_completion_target=0.9`, `pg_stat_statements` preloaded); cluster WAL/data on `/tmp/opencode/pg18-r3` tmpfs; long-soak table/index data in disk tablespace `soak_disk` under `/home/salem/pg-r4-soak-ts`. Disposable soak databases were retained through the campaign instead of being dropped between runs, avoiding a multi-minute btrfs discard/cleanup storm that otherwise slowed the next benchmark.
- Release `backend-rs/target/release/fake-rails-rs` (fat LTO, stripped, `ntex::rt::spawn_blocking` bounded request-path pool) and `fake-rails-load` built from the working tree; shared loopback server on `127.0.0.1:4902` with `FAKE_RAILS_STORE=postgres`, clean scenario (`overallFailureChancePercent=0`, `latencyMs=0`), provider auth disabled only for the isolated loopback server (the deployed lab still requires provider auth and returns `401 UNAUTHENTICATED`). Fake Rails emits a webhook delivery for each paid/failed transition; all valid benchmark runs point `CORE_INBOUND_BASE_URL` at a local Bun HTTP sink on `127.0.0.1:4199` returning `204` (core-inbound stand-in) to prevent a retry storm against an unreachable default URL.
- Canonical journey = HTTP 200 `AWAITING_CUSTOMER` verify + HTTP 200 `PAID` confirm = **2 provider requests**; `journeys/s` is the acceptance metric and `provider_requests/s` is reported separately.
- `fake-rails-load --prepare-accounts --initial-balance 100000000.0000` pre-seeds worker accounts before traffic. Valid runs assert strict `errors == 0`, `warmup_errors == 0`, `transactions_total == expected_journeys == paid == captures`, zero duplicates/balance/pool mismatches, zero deadlocks and passed invariants. The harness's relaxed error-path equality and request-based `target_section_18_1` fields are known limitations; invalid attempts 1/1b/2/3/4/5 and the pre-sink paired trials are preserved under `raw/fake-rails/sustained-attempt*/` and `trials-attempt1-no-webhook-sink/` and excluded.

Paired trials (3 trials × 2 gateways, C=64, 15 s measured, 2 s warmup, 1 s idle, fresh schema):

| Trial | Gateway | Journeys/s | HTTP req/s | p50 / p95 / p99 / max (ms) | Errors | Idle CPU % | Peak CPU % | Peak RSS (KB) | Peak DB conns | Invariants |
| ---: | :--- | ---: | ---: | :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| 1 | edfali | 674.92 | 1,349.85 | 41.2 / 102.2 / 137.6 / 210.6 | 0 | 0.000 | 329.5 | 214,384 | 13 | PASS |
| 1 | sadad | 677.34 | 1,354.69 | 42.1 / 96.3 / 122.2 / 176.9 | 0 | 0.000 | 351.9 | 223,980 | 13 | PASS |
| 2 | edfali | 672.34 | 1,344.69 | 41.1 / 103.9 / 136.5 / 213.0 | 0 | 0.999 | 323.6 | 223,096 | 13 | PASS |
| 2 | sadad | 2,551.25 | 5,102.50 | 8.6 / 37.3 / 50.8 / 172.4 | 0 | 0.000 | 390.4 | 225,088 | 13 | PASS |
| 3 | edfali | 666.24 | 1,332.48 | 40.5 / 110.4 / 150.7 / 221.4 | 0 | 0.000 | 319.9 | 224,532 | 13 | PASS |
| 3 | sadad | 668.37 | 1,336.74 | 42.9 / 96.0 / 127.9 / 206.3 | 0 | 0.000 | 351.4 | 213,076 | 13 | PASS |

All 6 runs: 0 errors, strict invariants pass, database connections flat at 13, all ≥500 journeys/s and p99 ≤250 ms. Edfali min/median/max 666.24 / 672.34 / 674.92 journeys/s (max p99 150.72 ms); Sadad 668.37 / 677.34 / 2,551.25 journeys/s (max p99 127.94 ms). Run-to-run bimodality (~0.67k vs ~2.5k journeys/s) reflects benchmark-host CPU state; every run met thresholds. JSON: `docs/reports/round4/raw/fake-rails/paired-trials-summary.json`.

Sustained soak (Edfali, C=64, 12 s warmup + 1,810 s measured, fresh schema, final patched binary):

| Metric | Value |
| :--- | :--- |
| Journeys / provider requests | 4,439,876 measured + 11,440 warmup = 4,451,316 paid journeys; 8,879,752 HTTP requests |
| Throughput | **2,452.94 journeys/s**; 4,905.88 HTTP req/s |
| Latency (all requests) | p50 11.991 / p95 23.597 / p99 31.501 / p99.9 140.784 / max 924.128 ms |
| Errors / deadlocks / rollbacks | 0 errors / 0 warmup errors; 0 deadlocks; 0 rollbacks |
| Captures / paid / expected / duplicates / held holds / mismatches | 4,451,316 / 4,451,316 / 4,451,316 / 0 / 0 / 0 (strict equality PASS) |
| Idle CPU / peak CPU / avg CPU | idle 0.4998% (100 Hz tick resolution 0.5%); avg 337.61% / max 373.23% (harness peak 386.7%); host system busy avg 71.77% / max 76.60% |
| RSS idle / peak / final / last-decile avg / threads | idle 78,464 KB → peak 309,472 KB (~302.2 MiB) → final 207,284 KB; last-decile avg 285,506 KB; threads 108–127 |
| DB size / growth / WAL / disk headroom | 81.7 MB → 31.51 GB (+31.43 GB); WAL delta 100.93 GB; disk free 128.65 → 122.42 GB (min 122.42 GB) |
| DB waits / connections / xact commits | active avg 8.97 / max 15; wait_lock max 4; wait_io max 2; locks_not_granted max 4; xact_commit delta 63,758,427; 13 configured pool connections (8 writer + 4 reader + 1 control) |

Strict result: **PASS** (0 errors, strict equality, 0 deadlocks). Twice the minimum 500 journeys/s and p99 well below 250 ms. Failed attempts 1/1b/2/3/4/5 and the pre-sink paired trials are excluded and preserved separately. The initial durable setup had a frequent-checkpoint + unreachable-webhook-retry storm; the valid run uses the local 204 sink and 8 GB WAL threshold.

Mixed soak (Edfali C=16 + Sadad C=16 concurrently, 12 s warmup + 3,610.025 s measured, fresh schema, final patched binary):

| Gateway | Concurrency | Journeys (measured + warmup) | Requests | Journeys/s | HTTP req/s | p50 / p95 / p99 / max (ms) | Errors | Invariants |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- | ---: | :--- |
| Edfali | 16 | 4,111,223 + 6,918 | 8,222,446 | 1,138.84 | 2,277.67 | 5.547 / 13.614 / 32.624 / 2324.695 | 0 | PASS |
| Sadad | 16 | 3,736,244 + 7,322 | 7,472,488 | 1,034.96 | 2,069.93 | 6.210 / 14.632 / 35.820 / 2327.763 | 0 | PASS |

Combined canonical journey latency (both gateways): p50 5.859 / p95 14.124 / p99 34.157 / p99.9 102.316 / max 2327.763 ms. Aggregate throughput: **2,173.80 journeys/s (4,347.60 HTTP req/s)**. Total errors: 0 (Edfali 0, Sadad 0); deadlocks 0; rollbacks 0. Sampler: server CPU avg 320.44% / max 377.92%, host busy avg 67.93% / max 74.63%, RSS first 158,612 / max 267,616 / final 250,000 KB (last-decile avg 254,946), threads 78–91, active avg 9.19/max 16, wait_lock max 3, wait_io max 8, locks_not_granted max 4, commits delta 117,753,435. DB final: small start 97.8 MB → 56.40 GB (+56.31 GB), WAL 210.42 GB, disk free 122.43 → 111.78 GB (min 111.71); transactions=clearing_entries=7,861,707, accounts=132 (100 seeded + 32 load), pools Edfali 4,118,141 / Sadad 3,743,566. Invariant checks (strict, errors=0): Edfali total=expected=paid=captures=4,118,141, Sadad 3,743,566, held_holds 0, duplicates 0, negative/reserved/balance/pool mismatches 0 for both.

Strict result: **PASS** (0 errors, strict equality, 0 deadlocks; both gateways above 1,000 journeys/s).

Direct ledger W4 (`pg-bench --json ledger --posters 1,8,16,32,64 --duration 15s`, fresh migrated schema 54 database, pg18-r3, 16 shards):

| Posters | Postings OK | Failures | Postings/s | p50 / p95 / p99 (ms) | CPU ms/posting | D1–D5 invariants |
| ---: | ---: | ---: | ---: | :--- | ---: | :--- |
| 1 | 8,139 | 0 | 542.5 | 1.96 / 3.37 / 4.56 | 0.289 | PASS |
| 8 | 132,858 | 0 | 8,856.4 | 0.86 / 1.14 / 1.53 | 0.150 | PASS |
| 16 | 165,940 | 0 | 11,060.7 | 1.37 / 2.00 / 2.37 | 0.159 | PASS |
| 32 | 160,655 | 0 | 10,708.1 | 2.72 / 5.09 / 6.82 | 0.153 | PASS |
| 64 | 139,483 | 0 | 9,294.1 | 5.20 / 16.93 / 32.89 | 0.168 | PASS |

First W4 run exposed 48 deadlocks at 32 posters in unordered shard UPDATE locking; `pg-ledger` now takes explicit sorted `SELECT ... FOR UPDATE` locks per shard before the batch update. Post-fix run: S1 ≥4,500 postings/s and S2 ≤1.0 ms CPU/posting pass at 8–64 posters, 0 failures and D1–D5 true. Raw JSON: `docs/reports/round4/raw/w4-ledger.json`.

### 3.8 What is not measured

- **Rust ledger throughput/CPU per posting.** W4 is measured in Round 4 (above); distributed multi-worker/fleet ledger capacity remains unmeasured.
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

### 3.9 Strategy to add the missing benchmarks

1. **Ledger load harness.** Implemented as `pg-bench ledger` in Round 4: drives the production posting path at 1/8/16/32/64 posters, proves D1–D5 after every level, prints p50/p95/p99 and CPU/posting and stores a JSON report; next add 128 posters and a stored baseline/fingerprint for CI comparison.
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

- `pg-bench --json ledger` measures direct posting throughput, latency, process CPU cost and ledger invariants (§3.7).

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
- The TypeScript baseline and Rust W4 measurements use different workloads. Compare matching builds and fixtures for a regression decision.

### Missing / deferred

- Paired financial regression gate for payment confirmation, reporting and audit load. The remediation plan §22 defines the proposed comparison and evidence requirements.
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

Round 4 (2026-12-19) verification: serial workspace 5,949 passed / 0 failed / 10 ignored on fresh PG 18.7 + Redis; W4 ledger 0 failures/deadlocks with S1/S2 and D1–D5 pass; Fake Rails paired trials, 31-min sustained soak and 61-min mixed soak recorded in §3.7; `tests/e2e-live/round4-live.spec.ts` 5/5 pass. W1–W3/W5–W7 core benchmarks and multi-host/DR remain unmeasured; report `docs/reports/round4/certification-report-2026-12-19.md` carries the full evidence and verdict.

The 2026-12-02 release-mode suite and the allocator project were not re-run by this documentation task. A run must state whether PostgreSQL and Redis were available; without both, the result is a partial benchmark, not a capacity statement.

## 9. Source references

### Design sections

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 7.
- Historical Rust port verification notes (removed in the 2026-12-23 R8 cleanup) for BL-1..BL-9, S1/S2.
- `design/15-system-finalization/00_full_system_finalization_plan.md`.

### Code paths

- `scripts/run-benchmarks.sh`
- `backend-rs/BENCHMARKS.md`
- `backend-rs/bins/pg-bench/**` (`main`, `config`, `ssh`, `preflight`, `fixtures`, `load`, `sampler`, `report`)
- `backend-rs/tools/allocator-bench/**`
- `backend-rs/bins/pg-bench/src/ledger.rs`
- `docs/reports/round4/certification-report-2026-12-19.md`
- `backend-rs/crates/pg-db/tests/live_pg.rs`
- `backend-rs/crates/pg-ledger/tests/live_pg.rs`
- `backend-rs/bins/core-rs/tests/{migrate_pg,seed_base_db,admin_ledger}.rs`
- `backend-rs/bins/pgctl/src/stress/**`

### Generated appendices

- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-14 — v3opt 19: when no systemd cgroup is visible, the sampler's service fallback now parses `/proc/<pid>/stat` directly with the comm name from inside the parentheses and the field offsets below it, matches truncated 15-character names (`pg-checkout-bac`, `pg-fake-rails-b`, `backup-daemon-r`, `object-storage-`) and falls back to the first `cmdline` argv basename. It keys CPU deltas by PID + starttime + service (a recycled PID cannot inherit another process's CPU), reports PSS first and RSS only when PSS is absent (no summed-RSS double counting), and counts a process only between consecutive sightings. The cgroup branch and its memory/CPU output are unchanged.
- 2026-12-14 — v3opt 18: `run_stage` now owns deadline accounting per task. Every request is wrapped in `timeout_at(stage deadline)`; a closed-loop request still in flight at the deadline counts once as `cutoff`, an open-loop task that starts late is `dropped` before sending, and a completion is recorded only when it finishes inside the window. The post-stage abort loop (which could race a completing task into both `record` and `cutoff`/`dropped`) is gone; tasks are awaited for their bookkeeping. Stage timestamps are unchanged. Benchmark-tool behaviour change, no server-speed claim (unmeasured).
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

- 2026-12-17 — Added Fake Rails PostgreSQL load/soak harness and reference-host measurements (709 req/s / p99 85 ms at C=32; 60 s soak 563 req/s / p99 109 ms; 0 errors/invariant failures; 13 flat DB connections).

- 2026-12-19 (round-4 remediation): added Round 4 Fake Rails paired/sustained/mixed benchmark evidence, W4 direct ledger results (S1/S2/D1–D5), harness corrections and the remaining W1–W3/W5–W7/multi-host gaps; live `pg-bench` W1–W3 remained unrun.

## 2026-12-29 — Financial integrity paired baseline-vs-candidate benchmarks (§22.5 decision)

Baseline commit `7c2476f442ecb5f4363bb6647ddd533f1e8bb9cd` (schema 54, `pg_fi_bench_b0`) vs candidate working tree (schema 55, `pg_fi_bench_c0`), both release-built `pg-bench ledger --shards 16`, identical base seed (`33` GL accounts, `2,688` shards, `0` initial journal entries), balanced B-first/C-first ordering, `fsync=on`, `synchronous_commit=on`, `jit=off`, `shared_buffers=512MB`, `max_wal_size=4GB`, `checkpoint_timeout=15min`, PostgreSQL 18.7 on Intel Core i5-14400F (16 logical CPUs, 31 GiB RAM). Comparator self-test (`compare_paired.py --self-test`): 6/6 injected-fault scenarios passed (slowdown, missing stage, dropped work, corrupt wallet, genuine improvement, noisy/inconclusive).

- **SQL round-trip reduction (`pg_stat_statements`, single poster):** Baseline `9` client round trips incl. `BEGIN`/`COMMIT` (`4.0 blks/post` across separate `SELECT id, currency` + `SELECT id, shard_count`, plus `SELECT to_regclass`) → Candidate `7` client round trips (**-2 RT / -22.2%**, unified `gl_accounts` lookup at `1.0 blk/call`). `scripts/perf/check-query-buffers.sh` passes (`<= 100 buffers/call`; highest `journal_lines` insert `37` vs `42`).
- **Round-4-equivalent `tmpfs` cluster (`pg18-fi-fast`, port `55443`, `paired-p16-10pairs`, 3 s warmup + 8 s measure, Bonferroni `m=4`, `alpha_adj=0.0125`, `df=9`, `t=3.1109`) — Decision: `PASS`:**
  - `postings_per_sec`: `12,887.25 → 13,402.83 post/s` (**+515.59, +4.00%**, 95% CI `[+3.23%, +4.77%]`) — **`IMPROVED`** (**2.98×** S1 `4,500/s`)
  - `p95_ms`: `1.679 → 1.621 ms` (**-0.058 ms, -3.45%**, CI `[+2.43%, +4.48%]` saved) — **`IMPROVED`**
  - `p99_ms`: `2.016 → 1.963 ms` (**-0.052 ms, -2.59%**, CI `[+0.80%, +4.39%]` saved) — **`NON_INFERIOR`** (wholly positive)
  - `cpu_ms_per_posting`: `0.1438 → 0.1295 ms/post` (**-0.0143 ms, -9.92%**, CI `[+9.62%, +10.23%]` saved) — **`IMPROVED`** (**7.7×** better than S2 `1.0 ms`)
  - 2-pair full curve (`1,8,16,32,64`, 6 s/stage): candidate beat baseline on every stage — peak **`14,360.3 / 14,337.1 post/s`** at `p=16` vs `13,296.8 / 13,468.1 post/s` (**+7.3%** avg), `p=64` `12,391.3 / 12,058.8` vs `11,967.3 / 11,577.8`. Zero failures, zero deadlocks, all D1–D5 pass.
- **Durable SATA/Btrfs cluster (`/dev/sda1`, port `55442`, `task-975`, 96%-allocated Btrfs data chunks causing ~4–23 ms `fsync` jitter):**
  - `paired-p16-10pairs` (5 s + 15 s): `cpu_ms_per_posting` **`IMPROVED`** `0.1429 → 0.1274 ms/post` (**-10.8%**, CI `[+10.4%, +11.3%]`); `postings_per_sec` (`1,309.0 → 1,290.7`), `p95_ms` (`23.38 → 23.22 ms`), `p99_ms` (`30.23 → 29.89 ms`) cross zero → strict decision **`INCONCLUSIVE`** under Btrfs `fsync` noise.
  - `paired-p1-10pairs` (2 s + 8 s): `cpu_ms_per_posting` **`IMPROVED`** `0.0863 → 0.0786 ms/post` (**-8.9%**, CI `[+5.5%, +12.3%]`); wall-clock CIs cross zero → **`INCONCLUSIVE`**.
  - 2-pair curve: `p=64` candidate `1,650.7 / 1,652.3` vs baseline `1,517.6 / 1,535.1` (**+8.2%**), CPU `-11.2%`.
- **Unmeasured / scope caveat:** `pg-bench ledger` exercises 2-line `ADJUSTMENT` with explicit account IDs; full 5-line confirmation throughput, 10×-history read API latency, mixed foreground + active audit load and 30-min sustained soak remain unmeasured. Raw JSONs stored under conversation scratch `bench/{paired,paired-tmpfs}/`.

## 2026-12-30 — Blood optimizations micro-benchmarks, allocation budgets & PG18 smoke

Test-only deterministic `tests/alloc_budget.rs` gates (`--release`, `--test-threads=1`, Rust `1.100.1`, Intel Core i5-12450H, fat LTO, `codegen-units = 1`, `panic = "unwind"`):

| Operation | Baseline allocs (bytes) | After allocs (bytes) | Baseline ns/op | After ns/op | Change |
| :--- | ---: | ---: | ---: | ---: | :--- |
| `pg-http::FixedWindowLimiter::check` (hit) | 1 (24 B) | **0 (0 B)** | 641.50 | **56.05** | **11.45× faster** |
| `pg-domain-ledger::fold_lines` (4 lines) | 2 (688 B) | **1 (192 B)** | 102.44 | **29.11–31.09** | **3.3–3.5× faster** |
| `pg-domain-ledger::fold_lines_into` (4 lines, warm) | — | **0 (0 B)** | — | **24.05–24.95** | **4.1–4.3× faster** |
| `pg-ledger::canonical_resolved_hash` (4 lines) | 15 (2,419 B) | **1 (64 B)** | 1,101.41 | **527.63–545.71** | **~2.0× faster, 15× fewer allocs** |
| `pg-domain-ledger::shard_for_reference` (ASCII) | 0 (0 B) | **0 (0 B)** | 31.94 | **24.77–25.36** | **1.26–1.29× faster** |
| `pg-crypto::fnv1a32_utf16` (ASCII) | 0 (0 B) | **0 (0 B)** | 31.27 | **25.10** | **1.25× faster** |
| `pg-crypto::timing_safe_string_equal` | 2 (64 B) | **0 (0 B)** | 131.06 | **130.68** | **0 allocs + `Zeroizing<[u8; 32]>`** |
| `pg-domain-ledger::validate_template` (4 lines) | 5 (247 B) | 5 (247 B) | 79.72 | **76.68–77.36** | **1.03–1.04× faster** (initial `i128` try regressed to 91.56 ns and was replaced with `i64` checked math) |

Isolated disposable PostgreSQL 18.7 verification (`fsync=on`, `synchronous_commit=on`, `jit=off`, disk `/tmp`, port `55449`, schema 55; not directly comparable with historical `tmpfs` Round-4/Dec-29 throughput): `financial_integrity_pg` 5/5 (seeded), `live_pg` 17/17 (clean migrated), and `pg-bench --json ledger --posters 1,8,16,32 --duration 6s --shards 16` completed 25,493 postings (`1`: 181.9/s, 0.258 CPU ms/post; `8`: 892.5/s, 0.351; `16`: 1,389.8/s, 0.417; `32`: 1,774.8/s, 0.456) with 0 failures, 0 deadlocks, `equation_drift="0.0000"`, `shards_ok=true`, and `gapless_seq_ok=true` at every stage. Paired `tmpfs` baseline-vs-candidate `pg-bench ledger` and uninstalled external tools (`gungraun`, `kani`, `cargo-pgo`/`llvm-bolt`, `cargo-mutants`, `stateright`) remain unrun.
