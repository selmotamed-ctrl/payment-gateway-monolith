# Round 6 — Batch Plan

**Date:** 2026-12-07
**Goal:** Unshackle `fake-rails-rs` with a 64-shard in-memory fast-test store (`FAKE_RAILS_IN_MEMORY_TX=true`) to measure true `core-rs` + `PG18` `W1` ceiling, wire `AccountCache` + `with_async_step_log_batcher()` in `CheckoutPorts::new`, widen `MERCHANT_WALLET` (64) & `GATEWAY_FEE_*` (128) shards, switch `gl_account_shards` hot path to `UPDATE ... FROM unnest(...)`, and skip null-`client_action` `persist_attempt_details` on confirm.

## Disjoint Write Slices
- **Coordinator:** `db/migrations/20261207060000_r6_ledger_shard_widen_64_128/migration.sql`, `db/migrations.sha256`, `bins/core-rs/src/migrate/history.rs` & `tests/migrate_pg.rs` (`65 -> 66`), `crates/pg-domain-ledger/src/shard.rs`.
- **Writer R6-1 (`bins/fake-rails-rs/src/**`, `bins/pgctl/src/commands_local.rs`):** 64-shard `ShardedTxStore` + in-memory `AccountCache` + in-memory `WebhookService` dispatch gated by `FAKE_RAILS_IN_MEMORY_TX`/`FAKE_RAILS_FAST_TEST`, plus `FAKE_RAILS_IN_MEMORY_TX=true` in `pgctl local`.
- **Writer R6-2 (`crates/pg-ledger/src/{accounts,poster}.rs`):** Global account predicate dedup (`Dim::Null`) + `UPDATE gl_account_shards ... FROM unnest(...)` fast path with `SHARD_UPSERT` fallback.
- **Writer R6-3 (`crates/pg-flow-engine/src/adapters/store.rs`, `bins/core-rs/src/routes/checkout/{service,confirm_writes}.rs`):** Bounded async `step_log` batcher (`with_async_step_log_batcher`), wire `Arc<AccountCache>` in `CheckoutPorts::new`, skip `persist_attempt_details` on confirm when `client_action.is_null()`.
