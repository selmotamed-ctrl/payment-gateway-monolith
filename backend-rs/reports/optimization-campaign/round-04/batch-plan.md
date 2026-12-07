# Round 4 — Batch Plan

**Date:** 2026-12-07
**Goal:** Break the `fake-rails-rs` `W1` 138.5/s plateau (writer actor + pooled `reqwest` webhooks + `read_pool` lookups), eliminate `PgEgressAdapter::credentials_for` uncached DB+Vault decrypts, fold `seal_trusted_success` into `run_confirm` (-8,367 `UPDATE`s + -16.7k Vault ops), collapse `insert_link` 3-query lookup into 1 `LEFT JOIN` (-113k queries), short-circuit `enforce_execution_plane_env_fence()` on unchanged `env` (-125k+ trigger queries), and batch `merchant_events` in `pg-workers`.

## Disjoint Write Slices
- **Coordinator:** `db/migrations/20261207040000_r4_plane_fence_trigger_fastpath/migration.sql`, `db/migrations.sha256`, `bins/core-rs/src/migrate/history.rs` & `tests/migrate_pg.rs` (`63 -> 64`).
- **Writer R4-1 (`bins/fake-rails-rs/src/**`):** Dedicated single-writer thread (`mpsc` + group-commit batching) replacing `spawn_blocking` + `Mutex<Connection>` convoy; move `find_transaction_by_reference` & JSON/HMAC prep outside writer lock; pooled `reqwest::Client` in `WebhookService::http_post` & drop unused `get_async`.
- **Writer R4-2 (`crates/pg-flow-engine/src/**`, `crates/pg-egress/src/executor.rs`):** Fold `TRUSTED_SUCCESS_OBSERVED` into `run_confirm`/`run_inquire` and skip `seal_trusted_success` in `after_finalize`; read `self.credentials.cache` first in `PgEgressAdapter::credentials_for`; raise `EgressClient` `pool_max_idle_per_host(64)`.
- **Writer R4-3 (`bins/core-rs/src/routes/merchant/commerce_writes.rs`, `crates/pg-workers/src/{outbox,webhook_fanout}.rs`):** Combine `applications + wallets + merchants` into 1 `LEFT JOIN` in `insert_link`; add `EXISTS` pre-check in `outbox::drain_in_transaction`; batch `INSERT INTO merchant_events` via `UNNEST` in `webhook_fanout.rs`.
