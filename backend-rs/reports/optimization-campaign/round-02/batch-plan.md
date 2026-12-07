# Round 2 — Batch Plan

**Date:** 2026-12-07
**Goal:** Eliminate Round 1's #1 throughput bottleneck (Fake Rails SQLite serialization), cut `payment_attempts` DB round-trips per payment by ~50%, eliminate the top 2 SQL hotspots (`load_daily_processed` 9.38 ms/call, `collect_aml_window_stats` 20.64 ms/call), and wire `CORE_WORKERS` / `EDGE_WORKERS` / `SQLX_MAX_CONNECTIONS` / `REQUEST_LOG_STDOUT` in `pgctl local`.

## Disjoint Write Slices

### Coordinator (Main Agent)
- `db/migrations/20261207020000_r2_route_daily_cov_idx/migration.sql`: Drop and recreate `payment_attempts_route_daily_cov_idx` as a partial expression covering index `ON public."payment_attempts" ((COALESCE("terminal_at", "created_at")), "route_id") INCLUDE ("total_charged_amount") WHERE "status" = 'SUCCEEDED' AND "route_id" IS NOT NULL`.
- Update `db/migrations.sha256` and any hardcoded migration counts (`61 -> 62`).

### Writer R2-1: Fake Rails & `pg-bench` (`bins/fake-rails-rs/src/**`, `bins/pg-bench/src/**`)
1. `bins/fake-rails-rs/src/accounts.rs`: Remove unconditional `ensure_default_accounts` (120 `INSERT OR IGNORE` statements) from `find_or_auto_create_account`; gate seeding to startup (`AppState::new`) and explicit reset/admin seeding.
2. `bins/fake-rails-rs/src/db.rs` + callers: Offload SQLite operations off `ntex` worker threads via `tokio::task::spawn_blocking` (and/or WAL read-pool + writer serialization) so async I/O and webhooks never stall on blocking mutexes; coalesce per-request writes in `/verify` and `/confirm` into single transactions where safe.
3. `bins/pg-bench/src/ledger.rs`: Sum `/proc/self/task/*/schedstat` across all threads (with `/proc/self/stat` fallback) to fix `cpu_ms/op = 0.000`.
4. `bins/pg-bench/src/{config,ssh}.rs`: Load `DATABASE_URL` into `BenchConfig` -> `SshTarget` and pass it via `command.env("DATABASE_URL", ...)` in `run_local_script`.
5. `bins/pg-bench/src/fixtures.rs`: Capture & clear `daily_cap_amount = NULL` in `apply_route_override` and restore it in `cleanup` so `W3` never trips `DAILY_CAP_EXCEEDED`.

### Writer R2-2: Guard & AML Pipeline (`crates/pg-guard/src/**`)
1. `crates/pg-guard/src/pipeline.rs`:
   - Merge `find_link_id_by_key` + `attempt_exists_for_idempotency_key` into `idempotent_replay_exists`.
   - Join `applications.status` + `wallets.status` into `lock_link_by_key`.
   - Cache `platform_settings`, `velocity_rules`, and `aml_rules` in `OnceLock<RwLock<...>>` with 5s TTL + `clear_config_caches()`.
   - Pass `substatus` (`AML_HOLD`) and `next_check_at` directly to `insert_attempt`, removing Stage 21 `UPDATE`.
   - Collapse `resolve_route_for_rail` into a single `LATERAL` query.
   - `AML_WINDOW_CACHE`: drop `since.timestamp()` from cache key, store `Arc<AmlWindowStats>`, shard across 64 `RwLock`s + per-key `tokio::sync::Notify` singleflight, gate `retain` on `len > 256`.
   - Rewrite `collect_aml_window_stats` `OR` into disjoint `UNION ALL` branches for pure Index-Only Scans.
2. `crates/pg-guard/src/screening.rs`: Add `CompiledWatchlist` with pre-normalized Arabic names/tokens/identifiers and cache it in `pipeline.rs`.
3. `crates/pg-guard/src/{jsregex,form}.rs`: Add bounded (`512`) regex compilation cache (`compile_cached`).

### Writer R2-3: Flow Engine & Checkout Routes (`crates/pg-flow-engine/src/**`, `bins/core-rs/src/routes/checkout/{initiate_writes,confirm_writes,visible_rails}.rs`)
1. `crates/pg-flow-engine/src/adapters/store.rs`: Replace post-UPDATE `load_attempt_on` with CTE `WITH updated AS (UPDATE ... RETURNING *) SELECT ...`, and add `update_attempt_in_place` (`UPDATE ... RETURNING terminal_at` + in-memory patch).
2. `crates/pg-flow-engine/src/ports.rs`: Add `set_last_otp_sent_at_if_null: bool` to `AttemptPatch`; fix `canonical_error` -> `substatus` parity in `apply_patch`.
3. `crates/pg-flow-engine/src/engine.rs`:
   - Execute `run_phase` steps in memory (decrypt context once, seal once at phase end, drop `worker_cursors` churn, fold accumulated outputs into phase-end `transition` patch, fix `run_confirm` stale `current`).
   - Set `set_last_otp_sent_at_if_null = true` in `initiate_after_reservation`.
   - Add `confirm_with_attempt` to skip duplicate `get_attempt`.
4. `crates/pg-flow-engine/src/adapters/finalize.rs`: Remove redundant `load_attempt` in `escrow_held_capture_with`.
5. `bins/core-rs/src/routes/checkout/initiate_writes.rs`: Remove separate `last_otp_sent_at` `UPDATE`; cache `allow_fake_rails` & `gateway_environments.base_urls` (5s TTL).
6. `bins/core-rs/src/routes/checkout/confirm_writes.rs`: Combine `load_link` + `commerce_statuses`, use `confirm_with_attempt`, remove redundant `current_status()` queries.
7. `bins/core-rs/src/routes/checkout/visible_rails.rs`: Append `AT TIME ZONE 'UTC'` to `load_daily_processed` bounds to match `COALESCE(terminal_at, created_at)` (`timestamp without time zone`) for pure Index-Only Scan.

### Writer R2-4: Core/Edge Worker & Pool Sizing (`bins/core-rs/src/{main,config}.rs`, `bins/*-edge/src/**`, `bins/pgctl/src/commands_local.rs`)
1. `bins/core-rs/src/main.rs` & `config.rs`: Wire `CORE_WORKERS` (clamped >= 1) and `SQLX_MAX_CONNECTIONS` (parsed `u32` >= 1).
2. `bins/{admin,merchant,checkout}-edge/src/**`: Wire `EDGE_WORKERS` (clamped >= 1) into `.workers(...)`.
3. `bins/pgctl/src/commands_local.rs`: Emit `CORE_WORKERS`, `EDGE_WORKERS`, `SQLX_MAX_CONNECTIONS`, `WORKER_SQLX_MAX_CONNECTIONS`, and `REQUEST_LOG_STDOUT=false` (unless overridden in `extra`) in local service envs.
