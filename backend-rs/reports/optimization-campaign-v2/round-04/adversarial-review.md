# Round 3 / Round 4 — Adversarial Diff Review

The R2 reviewer was reused for a focused pass over the R3 (MFA cache, cache invalidation) and R4
(finite-link lock re-read, tz index drop, GIN search fallback) changes. Verdict: **no P0/P1;
BLOCK BUILD: no.**

## Confirmed sound

- **Finite-link re-read (`lock_link_by_key`).** `format!("{sql} FOR UPDATE OF pl")` produces
  `... WHERE pl.key = $1 LIMIT 1 FOR UPDATE OF pl` (valid PostgreSQL), the SQL is static
  `LINK_COLUMNS` + fixed joins, `FOR UPDATE OF pl` locks exactly the base `payment_links` row with
  the same lock at the same stage as the old separate `SELECT 1 … FOR UPDATE` (no lock-order
  change vs wallets/ledger), and a concurrent delete between the two statements now yields the
  documented 404 instead of a stale row.
- **MFA cache.** Bounded `HashMap<Uuid, _>` (16,384), 5 s TTL, ≤30 s cap, poison-safe; errors are
  never cached; API tokens return before the cache; a stale `false` after an admin enables MFA is
  bounded by the TTL (documented).
- **GIN search branch.** SQL is valid (bind order matches push order, aliases match the decoder);
  the recency probe is the exact early path when the newest 20,000 rows hold `take` matches; the
  fallback is the exact newest-`take` of the union (per-branch LIMIT, merge, dedupe, truncate);
  scoped merchant/status predicates are ANDed before the OR in both paths.
- **tz index drop.** `-- pgw:no-transaction`, `DROP INDEX CONCURRENTLY IF EXISTS`, balanced
  `lock_timeout`; `created_at_tz` is used only by the column/trigger and the generated model; no
  query or test references the index; snapshot/manifest/count tests updated.
- **No new panics/unwraps, no Decimal/float change, no lock-order change, no dev-parity leak**
  (the new env knobs follow the existing raw-env pattern, defaults safe).

## Tracked P3 notes (not blocking)

- **MATERIALIZED cardinality.** A term that is common globally but absent from the newest 20,000
  rows could materialise a large id set (worst case ~500k UUIDs, ~16 MB) before the outer sort.
  This is still faster than the 697 ms recency walk it replaces; R6/R8 can add a cardinality guard
  if a real workload shows it.
- **Cache freshness for secondary writers.** `restore-apply` now busts the communication cache;
  merchant/onboarding template inserts and the evolution settings path remain TTL-bounded
  (30 s/60 s), stale version only, never wrong data.
- **MFA TTL** is read from the environment per request and expired entries are pruned with a
  `retain` on miss; cheap relative to the removed DB read, a boot-time constant is a possible R6
  micro-optimisation.

**Verdict: ship the R3/R4 build.**

## Second pass — final merchant-branch rewrite (LATERAL)

After the generic-plan cliff was found, the merchant-name branch was rewritten a second time
(per-merchant covering-index `LATERAL … LIMIT take` + union rank) and re-reviewed:

- **Exactness OK:** per-merchant top-`take` is a superset of the global top-`take`; the outer
  `ORDER BY a.created_at DESC, a.id DESC LIMIT take` trims to exactly the newest set; ties use the
  same order inside and outside; each attempt belongs to one merchant (`merchant_id NOT NULL`).
- **Binds/typing OK:** push order matches SQL occurrence order in all three branch functions,
  `::"AttemptStatus"` matches the quoted type, CTE/LATERAL parentheses balance, `top` is not
  reserved.
- **Recency probe OK:** any row outside the 20,000-row prefix is strictly older than every row
  inside it, so `rows.len() >= take` is exact; UUID terms skip the probe.
- **Bounded:** `mm` is merchant-table-sized; each lateral stops after `take` rows on
  `payment_attempts_merchant_keyset_cov_idx`; no unbounded allocation.
- **No panics/injection:** all terms are `push_bind`, only the internal window constant is
  formatted.
- **Minor:** a stale "1-2 character terms" comment was corrected to match the unconditional
  non-UUID probe.

**Verdict: no P0/P1; ship the R4 thin build and the R5 fat rebuild from this source.**
