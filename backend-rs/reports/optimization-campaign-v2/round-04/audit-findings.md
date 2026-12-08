# Round 4 — Audit Findings (`payment_attempts`, guard and link surgery)

**Baseline:** R0 W5 `payment_attempts` INSERT 90.4 s + three UPDATEs 302 s PG time over 145k
payments; 27 indexes, HOT 0.00%; three full-row `LOAD_ATTEMPT_SQL` reads per payment; the W8
single-use race returned 36 × HTTP 500 in R0 / 23 in R1.

## [R4-01] P0 — finite-link slot race: stale snapshot after `FOR UPDATE` → `23514` → HTTP 500
- **Location:** `crates/pg-guard/src/pipeline.rs::lock_link_by_key` (stage 1) and the Stage 10/11 slot path.
- **Evidence (reproduced on the R1 binary):** `lock_link_by_key` first runs a lock-free
  `SELECT … FROM payment_links … WHERE key=$1`, then (for finite links) runs
  `SELECT 1 … FOR UPDATE`. The `LinkRow` used by the 18 guard stages keeps the **pre-lock**
  snapshot. 64 concurrent initiates on a `use_count=1` link all read `active_locked_count=0`,
  queue on the row lock, then each runs the atomic slot increment; the losers violate
  `payment_links_slot_reservation_invariant` (SQLSTATE 23514) and the core maps that to
  `500 SERVER_ERROR`. Reproduction: 64-way race → `{409: 24, 201: 1, 500: 39}` and the core log
  shows `constraint=payment_links_slot_reservation_invariant` on every 500.
  (The R0 artifact quoted `payment_attempts_link_id_idempotency_key_key`; the live log shows the
  slot constraint. Both were symptoms of concurrent finite-link handling.)
- **Fix:** after acquiring the `FOR UPDATE` lock, **re-read the link row under the lock** and use
  that snapshot for the rest of the guard. Infinite-use links keep the lock-free path.
- **Verification (R2/R4 binary):** 64-way single-use race → `{409: 63, 201: 1}`, **0 × 500**, no
  core errors; slot invariant holds (1 attempt, 63 blocked, one slot).
- **Invariants:** one attempt and one slot per single-use link; losers now get
  `409 PAYMENT_IN_PROGRESS`/`BLOCKED`; no ledger/money change.

## [R4-X01] Index pruning: unused timezone-expression index (dropped) and the 255 MB trigram GIN
- **Dropped:** `payment_attempts_created_at_tz_idx` (11 MB) is maintained by a trigger on every
  insert but no query references `created_at_tz` (`rg` finds only the generated model field; R0 W5
  idx_scan=0). Migration `20261207125000_v2_r4_drop_unused_tz_index` drops it concurrently; the
  column and its sync trigger remain (wire/model compatibility). Scale DB after apply: 30 indexes,
  943 MB total (was 31 / 958 MB). Cuts one btree write from every payment insert.
- **Kept and made usable: `payment_attempts_trgm_search_idx` (255 MB).** The planner never chose it
  for the search OR under `ORDER BY created_at DESC LIMIT 20`: a rare reference search did an
  index-only walk of the covering recency index (521,406 rows filtered, **697 ms**). With the GIN
  forced it answers the same query in **2.75 ms**. R4 therefore keeps the index but restructures
  the attempt fallback (`payment_attempts_gin_branch`): a `MATERIALIZED` id CTE (no ORDER BY inside,
  so the GIN drives it) joined back for projection and ordered for the newest-`take` result. The
  recency window probe now runs for every non-UUID term (common terms still early-stop through the
  covering index; rare terms pay ~10 ms for the probe then ~3 ms for the GIN). This turns the
  255 MB index from pure insert cost into the exact-reference fast path.
- **Not dropped:** the covering recency index (list + common search window), merchant keyset/AML
  covers (live filters), reference/ledger-entry/idempotency uniques, active expiry/poll partials,
  route-health and wallet indexes (all have live callers). X-01's "27-index" target is addressed by
  removing the verified-unused tz index now and by R5/R10's post-workload `idx_scan` review; HOT
  cannot be restored for terminal updates without dropping status-bearing indexes that filters
  require.
- **HOT note:** the finalize UPDATE changes `status`/`terminal_at`, which are indexed by design;
  the measured 0.00% HOT is inherent, not an index-count bug. R4 reduces insert amplification only.

## [R4-X02] Three full-row `LOAD_ATTEMPT_SQL` reads per payment
- First read (after `insert_attempt`), second (confirm pre-claim) and third (finalize `FOR UPDATE`).
- **Disposition:** the finalize read is the mandatory lock. Removing the first via `RETURNING` and
  merging the confirm read with the claim is planned for R6 (CPU/allocation) where the response
  struct and golden tests are already in scope; R4 keeps the money path untouched.

## [R4-X03] Link lock + slot reserve remain two statements
- The `FOR UPDATE` re-read plus the atomic `GREATEST` slot UPDATE are now correct and serialized;
  collapsing them into one statement would save one round trip per initiate but risks the exact
  semantics (`active_locked_count`, slot check, blocked-attempt insert). Deferred to R6 with the
  `RETURNING` consolidation.

## R4 batch plan
1. Fix the finite-link TOCTOU (done; W8 64-way single-use 0 × 500).
2. Drop the unused tz index (migration 125000).
3. Re-run W8, the guard/checkout DB tests and the full worker suite; record W1 (unchanged path).
4. Keep RETURNING/confirm-claim/link-statement consolidation for R6 with the CPU work.

## [R4-02] P1 — global search rare-term tail: trigram index never chosen + generic-plan cliff (697 ms / 293 ms)
- **Attempt branch:** with `ORDER BY created_at DESC LIMIT 20` PostgreSQL preferred an index-only
  walk of the covering recency index and filtered 521,406 rows (**697 ms**) instead of the 255 MB
  trigram GIN (2.75 ms when forced). Fixed with a `MATERIALIZED` id CTE and the recency-window probe
  applied to every non-UUID term (`payment_attempts_gin_branch`).
- **Merchant-name branch:** after five executions PostgreSQL switched to a generic plan for the
  parameterised `ILIKE` and walked all 521,406 recency entries per request (**293 ms**) for a term
  matching zero merchants. A merchants-first materialized CTE kept the right join order but still
  materialised every attempt of matching merchants (59 ms for a merchant that has scope). Fixed
  with a per-merchant covering-index `LATERAL … ORDER BY created_at DESC LIMIT take` (bounded:
  each matching merchant contributes only its newest `take` attempts), then rank the union.
  Measured after six executions (generic plan): **0.33 ms** rare, **0.47 ms** matching term.
- **HTTP search:** `PL` 92-97 ms, `PA-` ~122 ms (recency window), rare reference/uuid become the
  exact GIN path instead of the 700 ms recency walk; the remaining providers (adjustments 49 ms,
  audit 27 ms, approvals 22 ms, cases 18 ms on the scale DB) dominate the full-search tail and are
  R6/R8 candidates.
