# Round 5 — Midpoint Batch Plan (`fat`-LTO)

**Date:** 2026-12-07
**Goal:** Eliminate ~24 uncached SQLite parses/E2E in `fake-rails-rs/accounts.rs`, add `FAKE_RAILS_SKIP_STEP_EVENTS` & `FAKE_RAILS_FAST_ACCOUNTS`, fix `Scenario::Mixed` shared-counter parity in `pg-bench`, eliminate `FOR UPDATE OF pl` lock contention on `infinite_use` links in `pg-guard`, add singleflight + 10s TTL to `load_daily_processed`, and short-circuit `reporting_evaluator.rs` in memory before opening a DB tx / advisory lock / querying `regulatory_reports`.

## Disjoint Write Slices
- **Coordinator:** `db/migrations/20261207050000_r5_reporting_rules_subject_idx/migration.sql`, `db/migrations.sha256`, `bins/core-rs/src/migrate/history.rs` & `tests/migrate_pg.rs` (`64 -> 65`).
- **Writer R5-1 (`bins/fake-rails-rs/src/**`, `bins/pg-bench/src/load.rs`):** `prepare_cached` everywhere in `accounts.rs` + merge duplicate `fake_account_holds` query; support `FAKE_RAILS_SKIP_STEP_EVENTS` and `FAKE_RAILS_FAST_ACCOUNTS`; add dedicated `mixed_counter: AtomicU64` in `pg-bench/src/load.rs`.
- **Writer R5-2 (`crates/pg-guard/src/pipeline.rs`, `bins/core-rs/src/routes/checkout/visible_rails.rs`):** Only acquire `FOR UPDATE` on `payment_links` when `!link.infinite_use`; raise `ROUTE_DAILY_TOTAL_CACHE_MS` default to `10_000` and add `tokio::sync::Mutex` singleflight in `load_daily_processed`.
- **Writer R5-3 (`bins/core-rs/src/worker_ports/reporting_evaluator.rs`, `bins/pgctl/src/commands_local.rs`):** Cache `reporting_rules` (15s TTL) and match rules in memory BEFORE opening tx / `pg_advisory_xact_lock` / `fired_rule_ids`; emit `FAKE_RAILS_SKIP_STEP_EVENTS=true` and `FAKE_RAILS_FAST_ACCOUNTS=true` in `pgctl local` `fake_rails_env()`.
