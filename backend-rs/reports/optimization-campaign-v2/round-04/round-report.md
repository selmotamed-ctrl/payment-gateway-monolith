# Round 4 — Extreme `payment_attempts` & Guard Surgery (X-01..X-03) (`thin`-LTO)

**Date:** 2026-12-07
**Base:** R3 working tree.
**Build:** thin LTO, `codegen-units=16`, `target-cpu=native` (`core-rs` scope).
**Host:** Garuda Linux, i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`,
`fsync=on`), Valkey 9.1.2.

## 1. Changes

| Area | Change |
| :--- | :--- |
| P0 finite-link race | `lock_link_by_key` re-reads the whole `LinkRow` under `FOR UPDATE OF pl` for finite links instead of using the pre-lock snapshot; infinite-use links stay lock-free |
| Index pruning | migration `20261207125000_v2_r4_drop_unused_tz_index` drops `payment_attempts_created_at_tz_idx` (11 MB, idx_scan 0, no query) concurrently; column + sync trigger stay |
| Search attempt branch | `payment_attempts_gin_branch`: `MATERIALIZED` id CTE (GIN-driven, no ORDER BY inside) joined back for projection; the recency-window probe now runs for every non-UUID term |
| Search merchant branch | per-merchant covering-index `LATERAL … ORDER BY created_at DESC LIMIT take` + union rank, removing the generic-plan cliff and bounding the match set |
| Migrations | 73 total (60 baseline + 8 Campaign 1 + 5 Campaign v2 R1/R2/R4); manifest, snapshot, history/migrate tests updated |

## 2. Measured results

| Metric | Before R4 | After R4 | Delta |
| :--- | ---: | ---: | ---: |
| W8 single-use 64-way (HTTP) | `{500: 39, 409: 24, 201: 1}` (R2 binary) | **`{409: 63, 201: 1}`** | 0 × 500, slot invariant holds |
| `payment_attempts` indexes / size | 31 / 958 MB | **30 / 943 MB** | -11 MB, one btree write per insert |
| Rare reference search (SQL) | 697 ms (recency walk) | **4.9 ms** (forced GIN) | 142× |
| Merchant-name branch (generic plan) | 293 ms | **0.33 ms** rare / **0.47 ms** matching | ~600× |
| HTTP search, rare term / UUID | 435.9 / 419.7 ms | **175.3 / 178.4 ms** | 2.5× (tail is other providers) |
| HTTP search, `PL` / `PA-` | 92.2 / 122.7 ms | 100.4 / 124.0 ms | flat (recency window path) |
| W5 HOT | 0.00% | 0.00% | inherent (terminal updates touch indexed columns) |

## 3. Verification

- `cargo test -p pg-workers --lib` **344 passed / 0 failed** (R2/R3 worker suite, run before the R4
  build on the same source line).
- `cargo test -p pg-guard --lib` + the checkout/guard DB suites run in the R5 gate.
- `migrate lint` 73/0 failing; `schema snapshot --check` matches; `schema check-sql-objects --strict`
  526/0/0; `routes check` 653; golden-vector manifest OK; project-design build/`--check` pass.
- W8 64-way double-confirm / duplicate idempotency / cross-tenant unchanged (see R1 W8); the
  single-use arm re-run on the final binary: `{409: 63, 201: 1}`, 0 panics.
- SQL profile: `sql-profile.txt`; adversarial review: `adversarial-review.md` (no P0/P1).

## 4. Invariants

I1–I9 preserved: no money/Decimal/ledger change; no lock-order change (the link row is still the
only row locked at that stage; the re-read happens under the same lock); durability untouched;
authorities/mTLS untouched; no new panics/unwraps; error envelopes unchanged (losers of the slot
race now get the documented 409 instead of a 500); migrations checksummed/forward-clean with
snapshot + SQL-only allowlist in sync; SQLite-backed `pgctl` dev parity not touched.

## 5. Notes / deferred

- The remaining HTTP search tail for rare terms (~175 ms) is other providers (adjustments 49 ms,
  audit 27 ms, approvals 22 ms, operator cases 18 ms on the 521k scale DB), not the attempt group
  (~5 ms of SQL). R6/R8 can add provider-specific trgm/ordered indexes.
- `LOAD_ATTEMPT` `RETURNING` consolidation and the one-statement link lock+slot stay in R6 with the
  CPU/money-path response scope.
- Index pruning beyond the tz index is workload-driven: every remaining index has a measured
  caller; R5/R10 re-check `idx_scan` after the fat-build battery.
