# Round 1 — 500k-Row Admin, Merchant, Search & Report Surgery (`thin`-LTO)

**Date:** 2026-12-07
**Base:** Campaign 2 R0 baseline (`5202fa15`, `fat`-LTO).
**Build:** thin LTO, `codegen-units=16`, `target-cpu=native` (scope: `core-rs`; edges/Fake Rails/pg-bench/pgctl unchanged and still the R0 binaries).
**Host:** Garuda Linux, i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`, `fsync=on`, `shared_buffers=4GB`, `effective_cache_size=16GB`, `io_method=worker`, `pg_stat_statements`), Valkey 9.1.2.

## 1. Changes

| Area | Change |
| :--- | :--- |
| Migrations (3, concurrent, schema still 48) | `20261207120000` `payment_attempts_search_recency_cov_idx (created_at DESC, id DESC) INCLUDE (reference, provider_reference, network_reference, gateway_reference, idempotency_key, merchant_id)` (replaces the plain created/id index); `20261207121000` `payment_attempts (merchant_id, rail_id)` + `adjustments (source_attempt_id)`; `20261207122000` ordered-scan indexes for approvals/adjustments/operator cases/AML cases |
| Admin transactions | live handler (`admin_operations/attempts.rs`) counts on the bare table unless `gatewayId` is filtered and runs page+count concurrently; dead `admin_commerce/transactions.rs` updated in lockstep and documented |
| Merchant portal | `__merchant`/`__applications`/`__owner` and client uuid filters use `ColumnKind::Uuid` (no `::text`); malformed uuid → `400 INVALID_FILTER` |
| List contract | `ColumnKind::Enum { cast, allowed }` binds enum filters as `$n::"Type"` and validates the label; filter keys split from textual sort keys; cursor `total` excludes the keyset predicate (`base_where_sql`) |
| Global search | attempt vs merchant-name branches, merge/dedupe/truncate; 1-2 char terms read the newest 20,000 attempts index-only through the covering recency index with an exact unbounded fallback (including the Arabic-normalised merchant predicate); deterministic `id DESC` on every provider; status enum bind |
| Dashboard | `grossVolume`/`grossVolumeAttempts` derived from the existing per-status/currency aggregate (second period scan removed) |
| Merchant | `/merchant/options/rails` drives from `rails` via EXISTS; merchant360 transactions count join-free; AML merchant filter compares the enum |

## 2. Measured results (fresh DB, thin build)

| Metric | R0 baseline (`fat`) | R1 (`thin`) | Delta |
| :--- | ---: | ---: | ---: |
| W1 checkout-e2e peak | 1,284.55 j/s @ C=32 | **1,247.85 @ C=32** | -2.9% (thin vs fat, fresh DB; within run noise) |
| W1 p50 / p99 @ C=32 | 24.3 / 36.8 ms | 24.9 / 37.2 ms | +0.6 / +0.4 ms |
| W2 co-located C=32 | 1,234.20 j/s | **1,233.40 j/s** | -0.06% (p99 37.5 vs 49.2 ms) |
| W3 mixed / page / link | 1,991.3 / 32,881.7 / 7,445.6 | **1,984.9 / 36,398.3 / 7,762.4** | -0.3% / +10.7% / +4.3% |
| W4 ledger @16 | 11,174.1 posts/s | **11,318.9 posts/s** | +1.3%, D1-D5 OK, 0.157 CPU ms/op |
| W5 payment_attempts HOT | 3/437,696 (0.00%) | 7/799,613 (0.00%) | unchanged (terminal updates cannot be HOT) |
| W5 new index | — | covering recency idx 205 MB, 49 scans; grace-expiry partial index added in R2 | serves list + search |
| W6 first-window idle SQL/s | 182.25 | 168.00 | -7.8% (no R2 work yet) |
| W6 steady idle (90 s settle) | not measured | 96.63 | backlog partially drained |
| W6 admin.transactions p1 | 1,863 ms | **10.96 ms** | 170× |
| W6 admin.transactions p500 | 298 ms | **58.80 ms** | 5.1× |
| W6 transactions cursor p2 | — | 7.52 ms | |
| W6 search ("PL") | 473 ms | **87.35 ms** | 5.4× |
| W6 merchant.payments | 104 ms | **2.48 ms** | 42× |
| W6 dashboard | 40.6 ms | **29.73 ms** | 1.37× |
| W6 journal entries | 14.6 ms | 10.17 ms | 1.44× |
| W6 merchant.wallets | 23.2 ms | 22.79 ms | flat (R2/R8) |
| W6 audit export / merchants export | — | 29.48 / 11.15 ms | new probes |
| W6 merchant statement export | — | 13.15 ms (357 KB) | new probe |
| W6 report engine execute | 422 (fixture) | **12.24 ms HTTP 200** (22,926 B, measured separately after fixture fix) | new probe |
| W8 single-use 5xx | 36 × 500 | 23 × 500 + 40 × 409 | slot integrity holds; R4 owns the residual |
| W8 panics | 0 | 0 | |

## 3. Verification

- `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings` (no errors;
  only pre-existing cargo `unused_dependencies` notes on test-only crate links).
- DB-free/targeted suites: `pg-db --lib list_query` 17, merchant/admin_merchant360/
  admin_operations/search DB suites pass on the scale database; W6/W8 exercised the same code.
- `core-rs migrate lint` 72/0 failing (73 after the R4 tz-index migration), `schema snapshot
  --check`, `schema codegen --check`, `schema check-sql-objects --strict` 526/0/0, `routes check`
  653, golden-vector manifest OK, project-design build/`--check`/check pass.
- Adversarial diff review record: `adversarial-review.md` (RADV-01 fixed, no open P0/P1).

## 4. Invariants

I1-I9 preserved: index-only migrations (checksummed, forward-clean, snapshot/codegen regenerated, schema version 48); no money/Decimal change; no write-path/lock-order change; durability unchanged (`synchronous_commit=on`, `fsync=on`); authorities/mTLS untouched; no new logging of secrets/PII; no new `unwrap`/`expect`/`panic`; error envelopes unchanged except the documented uuid/enum `400 INVALID_FILTER` tightening; project-design parts + tracker updated.
