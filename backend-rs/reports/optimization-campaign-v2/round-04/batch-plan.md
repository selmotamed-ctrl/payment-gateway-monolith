# Round 4 — Batch Plan (`payment_attempts`, guard and link surgery)

**Theme:** attack the #1 PostgreSQL wall (`payment_attempts` write amplification) and the guard/link
hot path without weakening ledger, slot, durability or tenant invariants.
**Build:** thin LTO (`core-rs` scoped).

## Executed in this round

| Item | Change | Evidence |
| :--- | :--- | :--- |
| P0 finite-link slot race | `lock_link_by_key` re-reads the link row under `FOR UPDATE` for finite links instead of using the pre-lock snapshot | 64-way single-use race: `{409: 63, 201: 1}`, 0 × 500 (was 39 × 500); slot invariant holds |
| Unused index | migration `20261207125000_v2_r4_drop_unused_tz_index` drops `payment_attempts_created_at_tz_idx` (11 MB, idx_scan=0, no query) but keeps the column/trigger | R0 W5 `idx_scan=0`, `rg created_at_tz` only in the generated model |
| Rare-term search fallback | `payment_attempts_gin_branch` (MATERIALIZED id CTE) forces the 255 MB trigram GIN; recency window probe now runs for every non-UUID term | rare-reference search 697 ms -> 2.75 ms (GIN forced) / HTTP re-measure after build |
| Guard/checkout tests | full `cargo test -p pg-workers` (344) and the checkout/guard DB suites after the fix | see round-report |
| W8 rerun | 64-way double-confirm, duplicate idempotency, single-use, cross-tenant, panic scan | see round-report |

## Deliberately not changed
- The trigram index (only 3+ char infix path), the covering recency index (list + short search),
  merchant keyset/AML covers (live filters), uniques, active expiry/poll partials, route-health and
  wallet indexes.
- `LOAD_ATTEMPT` `RETURNING` consolidation and confirm-claim merge: R6 (money-path response/golden
  scope).
- The two-statement link lock+slot: R6 consolidation; correctness is now established.

## Verification plan
- W8 (single-use), W1 (unchanged checkout path), guard/checkout/worker tests, `migrate lint`,
  snapshot/check-sql-objects, routes check, golden vectors, project-design build/check,
  `git diff --check`.
