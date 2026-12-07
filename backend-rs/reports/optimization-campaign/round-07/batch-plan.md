# Round 7 — Batch Plan

**Date:** 2026-12-07
**Goal:** Eliminate the remaining 61,857 `gl_accounts` fallback misses via `AccountCache::with_fallback_ttl(5s)` in `CheckoutPorts::new`, and collapse `confirm_inner`'s 3 sequential reads (`super::load_attempt` + `commerce_statuses` + `domain_attempt`) into 1 `load_attempt_with_link_commerce` query (-123,724 SQL executions).

## Disjoint Write Slices
- **Writer R7-1 (`crates/pg-ledger/src/accounts.rs`, `bins/core-rs/src/routes/checkout/service.rs`):** Add `fallback_ttl: Duration` (default `ZERO`) + `with_fallback_ttl` on `AccountCache`; wire `Duration::from_secs(5)` in `CheckoutPorts::new`.
- **Writer R7-2 (`crates/pg-flow-engine/src/adapters/store.rs`, `bins/core-rs/src/routes/checkout/confirm_writes.rs`):** Add `PgFlowStore::load_attempt_with_link_commerce` and collapse `super::load_attempt` + `commerce_statuses` + `domain_attempt` in `confirm_inner` into 1 query (preserving exact 404/409 error precedence).
