---
id: testing.benchmarks
title: Benchmarks and Performance Gates
status: partial
confidence: high
last_verified: 2026-12-02
verified_against: f1-f5-finalization
code:
  - scripts/run-benchmarks.sh
  - backend-rs/BENCHMARKS.md
  - backend-rs/tools/allocator-bench
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/pgctl/src/stress
design_sources:
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#7-testing-and-benchmarks
  - design/14-rust-port/08_verification_benchmarks_and_cutover.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/tools/allocator-bench
  - backend-rs/crates/pg-db/tests
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/core-rs/tests
  - backend-rs/bins/backup-daemon-rs/tests
gaps:
  - No throughput benchmark for the Rust ledger; the only ledger numbers in `BENCHMARKS.md` are the TypeScript baseline (about 1,030 postings/s at 8 posters on the reference host).
  - The Rust targets S1 (>= 4,500 postings/s on one core node) and S2 (<= 1.0 ms application CPU per posting) are not measured.
  - `scripts/run-benchmarks.sh` runs correctness integration suites, not timed benchmarks; it has no stored baseline and no regression comparison.
  - BL-3 (checkout initiate/confirm), BL-4/5 (edge/hot reads), BL-6 (memory), BL-7 (SSE) and BL-9 (deploy outage) are not measured on Rust; `pgctl stress` exercises deploy convergence, not request throughput.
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

The name is historical: after the TypeScript retirement it is a release-mode integration run, not a benchmark. The only timed harness in the tree is the allocator project (§3.4); the deploy stress harness (§3.5) measures outage windows.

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

### 3.6 What is not measured

- **Rust ledger throughput/CPU per posting.** S1/S2 unmeasured.
- **Checkout initiate/confirm open-loop TPS, conflicts and oversell.** No gate.
- **Edge proxy overhead and hot reads.** No `oha`-style client or load generator.
- **Memory growth during load.** No RSS/PSS sampling.
- **SSE streams at 1k/5k.** No stream load test.
- **Merchant webhook delivery throughput.** No receiver/load test.
- **Deep search latency/relevance.** No trigram/index benchmark.
- **Live replica failover, LSN wait and lag percentiles.**
- **Restore duration, WAL replay and backup throughput.**
- **Synthetic seeder volume/runtime.**
- **Frontend bundle/first-render/search-index budgets.**

### 3.7 Strategy to add the missing benchmarks

1. **Ledger load harness.** Port the historical `ledger-load` to a Rust binary (or `pgctl bench ledger`) that drives the production posting path at 1/8/32/128 posters, proves D1-D5 after every level, prints p50/p95/p99 and CPU/posting, and stores a JSON report with the host fingerprint. Acceptance: S1/S2 measured on the reference host and a documented hardware baseline.
2. **Checkout/edge open loop.** A lab gate that mixes checkout initiate/confirm, inbound callbacks and list reads for 10-30 minutes at increasing concurrency; record achieved TPS, error rate, oversell checks, connection-pool saturation and PostgreSQL WAL/CPU.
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
```

Run on an idle machine, record the printed values and compare with the previous run on the same hardware. Do not run benchmarks concurrently with DB test suites.

## 7. Status and deviations

### Implemented

- Release-mode storage/ledger/seed/admin integration suites with `REQUIRE_DB_TESTS=1`.
- Allocator micro-benchmark and the mimalloc decision.
- Deploy stress scenarios (unit-tested harness; manual live run).
- Lab intensity presets with TPS/SLO fields.

### Partial

- The "benchmark" runner is a correctness suite.
- Lab intensity exists but the TPS gates are not implemented.
- The historical TypeScript baseline is the only ledger throughput evidence.

### Missing / deferred

- Rust ledger throughput/CPU harness (S1/S2).
- Checkout/edge open-loop TPS, memory, SSE and webhook throughput.
- Replica, deep-search, restore-duration, seeder-volume and frontend budgets.

### Known bugs / risks

- **False capacity claim:** 1,000+ TPS and sub-5 ms reads are not measured on Rust.
- **False green:** the runner exits successfully even when Redis tests skip.
- **Regression blindness:** no stored baselines or statistical comparison.
- **Misleading name:** `scripts/run-benchmarks.sh` no longer runs timed benchmarks.

## 8. Verification and tests

The verification is the 2026-12-02 release-mode suite plus the allocator project. They were not re-run by this documentation task. A run must state whether PostgreSQL and Redis were available; without both, the result is a partial benchmark, not a capacity statement.

## 9. Source references

### Design sections

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 7.
- `design/14-rust-port/08_verification_benchmarks_and_cutover.md` (BL-1..BL-9, S1/S2).
- `design/15-system-finalization/00_full_system_finalization_plan.md`.

### Code paths

- `scripts/run-benchmarks.sh`
- `backend-rs/BENCHMARKS.md`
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
