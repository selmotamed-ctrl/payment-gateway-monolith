# Round 10 — Final `fat`-LTO Release Verification & Executive Campaign Report

**Date:** 2026-12-07
**Build Profile:** **`fat` LTO**, `codegen-units=1`, `target-cpu=native` (all 8 shipping binaries built in **540s / 9m 00s**)
**Host:** Garuda Linux, Kernel `7.2.11-zen1-1-zen`, Intel Core i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`, `fsync=on`, `io_method=worker`), Valkey 9.1.2
**Total Migrations:** 68 (60 baseline + 8 campaign migrations `20261207010000`..`20261207080000`)

---

## Executive Comparison: Round 10 (`fat`-LTO) vs Round 5 Midpoint (`fat`-LTO) vs Round 0 Baseline

| Benchmark Workload | R0 Baseline (`fat`) | R5 Midpoint (`fat`) | **R10 Final (`fat`-LTO)** | Gain vs R5 | **Gain vs R0** |
| :--- | ---: | ---: | ---: | ---: | ---: |
| **W1 `checkout-e2e` Peak** | 173.58/s @ C=64 (7 errs) | 317.30/s @ C=8 (0 errs) | **1,334.20/s @ C=32** (0 errs, 89,442 ok) | **4.20×** | **7.69×** |
| **W1 `checkout-e2e` @ C=8** | — | 317.30/s (`p50=23.7ms`, `p99=51.2ms`) | **937.53/s** (`p50=8.3ms`, `p99=12.2ms`) | **2.95×** (`p99` -76%) | — |
| **W1 Peak Latency (`p50` / `p95` / `p99`)** | 356.7 / 508.5 / 566.1 ms | 23.7 / 42.9 / 51.2 ms (C=8) | **23.5 / 28.7 / 33.1 ms** (C=32) | `p99` **-35%** @ 4.2× load | **`p50` 15.2× / `p99` 17.1× lower** |
| **W2 `mixed` (50/50) Peak** | — | 564.00/s @ C=8 (0 errs) | **2,047.67/s @ C=32** (0 errs, 111,216 ok, `p99=33.6ms`) | **3.63×** | — |
| **W3 `checkout-page` Hot Read** | 5,189.00/s (1–10 errs) | 38,368.33/s @ C=32 (0 errs) | **37,736.12/s @ C=32** (0 errs, 762,566 ok, `p50=0.8ms`) | Parity (0 errs) | **7.27×** |
| **W4 `pg-bench ledger` S1** | unmeasured | 4,783.9 post/s @ 16 | **11,272.2 post/s @ 16** (`p50=1.35ms`, `p99=2.21ms`, D1–D5 OK) | **2.36×** | **2.50× above S1 target** |
| **W4 App CPU S2 (`cpu_ms/op`)** | unmeasured | 0.159–0.205 ms | **0.088–0.170 ms** (`0.158ms` @ 11.27k/s) | **-21%** | **6.3× below 1.0ms cap** |
| **W1 Peak Locks Waiting** | — | — | **0.0 avg / 0 max** @ 1,334.2/s | Lock-free scaling | Zero lock waits |
| **Host CPU & Tier Split @ W1 Peak** | `core` 163% | `other` 330% / `core` 303% | **88% host (`PG` 738%, `core` 318%, `edges` 79%, `FR` 72%, `redis` 18%)** | Hardware CPU floor | Clean single-node saturation |

---

## Key Architectural Wins Across Rounds 1–10

1. **PostgreSQL 18 Ledger & Trigger Architecture:**
   - **Single-Partition Pruning (`20261207070000`):** Added monthly `created_at` bounds to `pgw_check_journal_entry_balanced()`, pruning 73+ partitions down to 1 (`35.8s -> 0.97s`, **37× faster**, lifting `W4 ledger S1` from `4.5k -> 11.3k–11.9k post/s`).
   - **Ledger Shard Widening (`20261207010000`, `20261207060000`, + fresh-install seed/wallet defaults):** Widened all 6 hot system GL accounts to **128 shards** and `MERCHANT_WALLET` to **64 shards** (debits remain pinned to shard 0 in `pg-ledger`), eliminating `gl_account_shards` row-lock contention (`0.0` avg waiting locks at `1,334.2/s`) on both upgraded and freshly deployed databases.
   - **In-Memory Projection Folding & AccountCache:** Folded ledger projections in Rust, dropped `to_regclass`, cached fallback GL account lookups (`AccountCache`), and deduplicated per-entry balance trigger invocations (`pgw.balanced_entries`).
2. **Checkout E2E Write & Commit Consolidation:**
   - Reduced `payment_attempts` writes from **6 writes -> 4 writes per payment (-33% write amplification & WAL)** by creating attempts directly in `INITIATING` (`GuardInput::start_initiating`) right after slot reservation and folding phase outputs (`RailResult::deferred_phase_patch`) atomically into `PgFinalizeUnit::finalize_success_with_patch` (with explicit fallback persistence on finalize error).
   - Eliminated duplicate idempotency pre-checks (`GuardInput::skip_replay_precheck`), redundant in-transaction `pg_current_wal_lsn()` round-trips, and uncached `load_widget` / `load_redirect` queries.
   - Dropped duplicate/subsumed `payment_attempts` indexes (`payment_attempts_route_daily_cov_idx`, `payment_attempts_merchant_id_created_at_idx`), added covering AML/reporting/outbox indexes, and tuned `fillfactor=80`, aggressive autovacuum on `payment_attempts` & `outbox_events`, and `gin_pending_list_limit=16384` on `payment_attempts_trgm_search_idx`.
3. **Core CPU, Crypto, Routing, Logging & Background Workers:**
   - O(1) radix/trie route dispatch in `core-rs`, zero-alloc `pg-upstream` forwarding, async batched `attempt_step_logs` & `gateway_wire_logs` (`-97%` SQL calls), cached Vault HKDF-SHA256 derived keys & `Arc<Aes256Gcm>` schedules in `pg-crypto`, plane-fence trigger fast-path (`20261207040000`), and `OutboxRelayWorker` hot-drain optimization (`39.5s -> 1.01s`, **39× faster**).
4. **Correctness, Safety, Dev-Parity & Telemetry Hardening:**
   - Restored SQLite-backed Fake Rails defaults in `pgctl local up` (isolating benchmark-only in-memory flags to `.local/pgctl/pgctl.toml` `[extra]`) and removed stray `core-rs` env vars from `fake_rails_env()`.
   - Bounded `RailEngine::sealed_trusted_attempts` with 5-minute TTL pruning (preventing unbounded memory growth on failed finalizes).
   - Restricted `checkout::load_link_cached` to `infinite_use == true` links (preventing stale `PENDING` reads on single-use links) and exposed `invalidate_link_cache`.
   - Replaced remaining `.expect("lock")` in `merchant-edge/src/upstream.rs` with poison-safe lock recovery.
   - Fixed `pg-bench` `resources.csv` `tier_for()` mapping for local process names so `postgresql_cpu_pct` and `fake_rails_cpu_pct` report exact measurements.

---

## Final Round 10 Verification Gate (ALL PASS)

- `git diff --check`: **PASS**
- `cargo fmt --all --check`: **PASS**
- `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: **PASS (all 53 golden vectors OK)**
- `core-rs migrate lint`: **PASS (`68 migrations checked, 0 failing`)**
- `core-rs routes check`: **PASS (`routes-policy OK (653 routes)`)**
- `core-rs schema check-sql-objects --strict`: **PASS (`526 checked, 0 missing, 0 drifted, 0 unfingerprinted`)**
- Test suites:
  - `pgctl --bin pgctl`: **480/480 PASS**
  - `fake-rails-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`: **ALL PASS**
  - `pg-crypto`, `pg-guard` (74/74), `pg-flow-engine` (111/111), `pg-ledger` (41 unit + 16 live_pg): **ALL PASS**
  - `pg-workers --lib`: **344/344 PASS** (including `audit_shipper` live DB test after applying all 3 `db/audit/migrations/`)
  - `core-rs --test migrate_pg` (6/6), `--test evolution_e2e` (3/3), `--test seed_base_db` (2/2), `--lib` (1,294 pass, 1 ignored): **ALL PASS**
- Soak & Chaos Resilience (Round 9): **102,601 consecutive E2E payments** (`1,140/s`, `0` errs, flat RSS across all production binaries), clean chaos resilience (`--fake-rails default`, `0` crashes/panics), instant clean recovery (`864/s`, `p99=12.7ms`).
- Durability & Financial Invariants (I1–I8): PostgreSQL 18 `synchronous_commit = on`, `fsync = on`, `Decimal`/`NUMERIC(18,4)` money, double-entry balance trigger enforced, **D1–D5 OK** across all shards, `#![forbid(unsafe_code)]`, zero panics across all service logs.
