# Round 8 — Report

**Date:** 2026-12-07
**Build Profile:** `thin` LTO, `codegen-units=16`, `debug=0`, `target-cpu=native` (clean build **2m 42s**)
**Migration Added:** `20261207070000_r8_partition_prune_and_dedup_indexes` (monthly partition bounds in `pgw_check_journal_entry_balanced()`, dropped duplicate `payment_attempts_route_daily_cov_idx` & subsumed `payment_attempts_merchant_id_created_at_idx`, tuned `payment_attempts_trgm_search_idx` `gin_pending_list_limit = 16384`)

## Changes Shipped in Round 8
1. **`journal_lines` Single-Partition Pruning (`20261207070000`):** Bounded `pgw_check_journal_entry_balanced()` to `[date_trunc('month', NEW.created_at), date_trunc('month', NEW.created_at) + interval '1 month')`, pruning 73+ monthly partitions down to 1. Trigger SQL time collapsed **37×** (`35.8s -> 0.97s` on 65k postings; `0.58ms -> 0.01–0.03ms/call`).
2. **E2E Write & Commit Consolidation (`pg-guard`, `pg-flow-engine`, `core-rs`):**
   - Added `GuardInput::start_initiating` so `initiate_writes` inserts `payment_attempts` directly in `INITIATING` right after Stage 18 slot reservation, eliminating the redundant `CREATED -> INITIATING` `UPDATE` (`-30.8s`, `-1` commit/payment).
   - Added `finalize_success_with_patch` / `RailResult::deferred_phase_patch` (with fallback write on finalize `Err`) so `confirm_writes` folds `context_ciphertext`, `public_outputs`, `settled_amount`, and provider/network references into the single atomic `SUCCEEDED`/escrow `UPDATE`, eliminating the separate `persist_phase_outputs` `UPDATE` (`-36.6s`, `-1` commit/payment).
   - `payment_attempts` writes dropped from **6 -> 4 writes/payment** (`-33%` write amplification & WAL).
3. **Production Fresh-Install GL Shard Default Bugfix (`seed/base.rs`, `cli/admin.rs`, `commerce_writes.rs`, `auth_writes.rs`, `admin_writes/ops.rs`, `sandbox/writes.rs`):** Freshly provisioned `MERCHANT_WALLET` GL accounts previously defaulted to `shard_count = 1` and fee system accounts to `16` (causing `24.5ms` lock contention on fresh deployments after R6 migration ran on an empty DB). All production creation paths now provision `64` shards for `MERCHANT_WALLET` and `128` shards for all 6 hot system GL accounts.
4. **Vault HKDF + AES-256-GCM Caching (`crates/pg-crypto/src/vault.rs`):** Cached derived v1/v2 `VaultKey`s and `Arc<Aes256Gcm>` cipher schedules (keyed by `VaultKey`) and pre-parsed Vault v2 env settings in `EnvironmentKeyResolver`.
5. **Route Metadata Caching (`initiate_writes.rs`):** Added bounded 15s TTL cache (`CHECKOUT_ROUTE_META_CACHE_MS`) for read-mostly `load_widget` / `load_redirect`.
6. **Safety, Dev-Parity & Telemetry Fixes:**
   - `bins/pgctl/src/commands_local.rs`: Removed stray `core-rs` env vars and unconditional fast-bench Fake Rails flags from `fake_rails_env()` so normal `pgctl local up` preserves the SQLite Fake Rails Portal UI; fast bench flags moved to `.local/pgctl/pgctl.toml` `[extra]` only.
   - `crates/pg-flow-engine/src/engine.rs`: Replaced unbounded `sealed_trusted_attempts: Mutex<HashSet<String>>` with TTL-pruned `HashMap<String, Instant>` (5-min expiry, cap 4096).
   - `bins/core-rs/src/routes/checkout.rs`: Restricted `load_link_cached` to `infinite_use == true` links and added `invalidate_link_cache`.
   - `bins/merchant-edge/src/upstream.rs`: Replaced `.expect("lock")` with `.unwrap_or_else(PoisonError::into_inner)`.
   - `bins/pg-bench/src/report.rs`: Fixed `tier_for()` to recognize local process names (`postgres`, `fake-rails-rs`, `core-rs`, `*-edge`) so `resources.csv` reports accurate `postgresql_cpu_pct` and `fake_rails_cpu_pct`.

## Benchmark Delta vs R6 & R0 Baseline

| Metric | R0 Baseline | R5 Midpoint (`fat`) | R6 (`thin`) | **R8 (`thin`)** | Delta vs R6 / R0 |
| :--- | ---: | ---: | ---: | ---: | :--- |
| **W1 `checkout-e2e` peak** | 173.58/s @ C=64 (7 errs) | 317.30/s @ C=8 | 880.30/s @ C=32 | **1,244.50/s @ C=32** (0 errs, 56,048 ok) | **+41.4% vs R6 / 7.17× vs R0** |
| **W1 C=8 latency (p50 / p99)** | 356.7 / 566.1 ms (C=64) | 23.7 / 51.2 ms | 13.3 / 18.7 ms | **8.3 / 16.5 ms** (`917.10/s`) | **-37.6% p50 vs R6** |
| **W1 C=32 latency (p50 / p99)** | — | — | 35.1 / 80.8 ms | **25.1 / 37.4 ms** | **-53.7% p99 vs R6** |
| **W2 `mixed` (50/50)** | — | 564.00/s @ C=8 | 1,467.00/s @ C=32 | **1,920.10/s @ C=64** (`1,903/s` @ C=32, 0 errs) | **+30.9% vs R6 / 3.40× vs R5** |
| **W3 `checkout-page`** | 5,189/s (errs) | 38,368/s @ C=32 | 33,247/s @ C=32 | **34,205/s @ C=32** (`p50=0.9ms`, `p99=2.0ms`, 0 errs) | Clean, 0 errors |
| **W4 `pg-bench ledger` S1** | unmeasured | 4,783.9/s @ 16 | 4,481.4/s @ 32 | **11,876.4/s @ 16** (`p50=1.27ms`, `p99=2.13ms`, D1–D5 OK) | **2.65× vs R6 / 2.48× vs R5!** |
| **W4 App CPU S2 (ms/op)** | unmeasured | 0.159–0.205 ms | 0.141–0.188 ms | **0.051–0.140 ms** (`0.130 ms` @ peak 11.88k/s) | **-22% CPU/op** |
| **Per-Tier CPU @ W1 peak** | `core` 163% | `other` 330% | `PG` 789% / `core` 299% | **`PG` 776% / `core` 326% / `edges` 82% / `FR` 64% / `redis` 18%** | 89% host CPU saturated |

## Verification Gate
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS**
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: **PASS**
- `core-rs migrate lint` (67 migrations), `routes check` (653 routes), `schema check-sql-objects --strict` (526 objects, 0 drifted): **PASS**
- Tests: `pgctl --bin pgctl` (480), `pg-crypto`, `pg-guard`, `pg-flow-engine`, `pg-ledger` (41 + 16 live_pg), `core-rs` (`migrate_pg` 6, `evolution_e2e` 3, `seed_base_db` 2, `core-rs --lib` 1,294): **PASS**

## Top Bottlenecks Handed Off to Round 9
1. **`OutboxRelayWorker` `outbox_events` scans (`39.5s` combined, #8 & #11 SQL in R8!):** `SELECT id, ... FROM outbox_events` (`9.80 ms/call`, `23.1s`) and `SELECT EXISTS(SELECT 1 FROM outbox_events WHERE processed_at IS NULL AND parked_at IS NULL ...)` (`6.93 ms/call`, `16.4s`) consume ~10% of total PostgreSQL time while relaying outbox rows! Inspect `outbox_events` indexes and `OutboxRelayWorker` query predicates!
2. **Duplicate idempotency pre-check on `initiate` (`10.7s`, 193k calls):** Both `initiate_writes` and `pg-guard` query `payment_attempts` by `(link_id, idempotency_key)` before inserting.
3. **Soak, Tail-Latency (`p99.9 = 206ms`) & Chaos Resilience Verification:** Run sustained soak test (verify flat RSS, zero memory leaks, clean recovery under Fake Rails chaos profile `--fake-rails default`) and eliminate p99.9 spikes.
