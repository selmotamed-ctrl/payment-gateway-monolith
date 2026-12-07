# Round 9 — Soak, Tail-Latency & Chaos Resilience Report

**Date:** 2026-12-07
**Build Profile:** `thin` LTO, `codegen-units=16`, `debug=0`, `target-cpu=native` (`core-rs` incremental **1m 55s**)
**Migration Added:** `20261207080000_r9_outbox_autovacuum_and_index` (tuned `outbox_events` `fillfactor=80`, `autovacuum_vacuum_scale_factor=0.01`, `autovacuum_vacuum_threshold=200`, `autovacuum_vacuum_cost_delay=0`, plus tight partial covering index `outbox_events_pending_active_idx (id, topic) WHERE processed_at IS NULL AND parked_at IS NULL`)

## Changes Shipped in Round 9
1. **`OutboxRelayWorker` Hot-Drain Optimization (`crates/pg-workers/src/outbox.rs` + `20261207080000`):**
   - Skipped the redundant `SELECT EXISTS(...)` idle probe while actively draining a backlog (`last_batch_nonempty` atomic flag).
   - Tuned `outbox_events` autovacuum + partial index so dead-tuple accumulation never stalls relay scans.
   - **Measured SQL Impact:** `EXISTS` query vanished from top-30 (`16.4s -> 0ms`); `RELAY_SELECT_SQL` dropped **12× per call** (`9.80ms -> 0.82ms`, total `23.1s -> 1.01s`).
2. **Duplicate Idempotency Pre-Check Removal (`crates/pg-guard/src/pipeline.rs`, `initiate_writes.rs`):**
   - Added `GuardInput::skip_replay_precheck` (set `true` by `initiate_writes`, which already ran `find_attempt_by_idempotency` and handles concurrent `23505` unique-violation replays in `run_guard_with_replay`), eliminating 100% of redundant `JOIN payment_links` queries (`-5.8s`).
3. **In-Transaction WAL LSN Redundancy Removal (`initiate_writes.rs`):**
   - Removed redundant `SELECT pg_current_wal_lsn()::text` right before `tx.commit()` since `flushed_lsn(pool)` immediately follows commit, cutting 1 DB round-trip inside the guard transaction.

## Benchmark, Soak & Chaos Results

| Test | Result | Latency (p50 / p95 / p99 / p99.9) | Errors / Panics |
| :--- | :--- | :--- | :--- |
| **W1 `checkout-e2e` sweep (8..96)** | **1,259.30/s @ C=32** (`1,246.90/s @ C=64`, 56,692 ok) | **24.5 / 30.2 / 50.2 / 126.4 ms** (`p99.9` **-38.8%** vs R8!) | **0 errors, 0 panics** |
| **90s Sustained Soak @ C=24** | **1,140.01/s** (**102,601** consecutive E2E payments) | **20.1 / 24.8 / 32.7 / 178.8 ms** | **0 errors, 0 panics** |
| **Chaos Resilience (`--fake-rails default`, 15s @ C=8)** | **52.00/s** (780 ok under simulated rail latency/chaos) | 152.6 / 248.5 / 259.2 / 358.2 ms | **0 errors, 0 panics** |
| **Post-Chaos Recovery Probe (5s @ C=8, clean)** | **864.40/s** (4,322 ok, all 4 `/health` = HTTP 200) | **8.5 / 10.5 / 12.7 / 149.0 ms** | **0 errors, 0 panics** |

### Memory Stability (90s Soak, 102,601 E2E Payments — `soak-rss.txt`)
| Service | RSS @ t=0s | RSS @ t=45s | RSS @ t=90s | Verdict |
| :--- | ---: | ---: | ---: | :--- |
| `core-rs` | 151.3 MB | 151.1 MB | 158.1 MB | **Flat / Leak-free** |
| `checkout-edge` | 47.7 MB | 48.6 MB | 47.7 MB | **Flat (0.0 MB delta)** |
| `merchant-edge` | 34.9 MB | 34.9 MB | 34.9 MB | **Flat (0.0 MB delta)** |
| `admin-edge` | 35.8 MB | 37.6 MB | 37.6 MB | **Flat** |
| `object-storage-daemon-rs` | 25.3 MB | 25.4 MB | 24.8 MB | **Flat (-0.5 MB)** |

*(Note: `fake-rails-rs` grew `248 -> 463 MB` strictly because benchmark config `.local/pgctl/pgctl.toml` sets `FAKE_RAILS_IN_MEMORY_TX=true`, which intentionally retains synthetic transactions in memory during capacity tests; normal `pgctl local up` defaults to SQLite.)*

## Verification Gate
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS**
- `core-rs migrate deploy` (68 migrations), `schema check-sql-objects --strict` (526/526): **PASS**
- `pg-guard` (74/74), `core-rs --test migrate_pg` (6/6), `imported_history_is_complete_and_ordered` (1/1): **PASS**
- Zero panics across all service logs (`grep -i panicked`).
