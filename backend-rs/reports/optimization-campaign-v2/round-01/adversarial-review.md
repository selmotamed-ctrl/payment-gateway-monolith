# Round 1 — Adversarial Diff Review

Two read-only reviewers attacked the working tree before the release build. The first (long-form)
reviewer was still running when the build gate closed; the second (fast) reviewer completed and its
findings were applied. The full A1/A2/A3/A4 audits also acted as adversarial input (they attacked the
SQL and semantics).

## Reviewer findings and dispositions

### [RADV2-01] Post-build filters were dropped from the COUNT — P1, BLOCKING — FIXED
- **Attack:** `base_where_sql`/`base_bind_count` were captured inside `build_list_query`, before the
  handlers append tenant scopes and extra filters (`scope_merchant`, `add_in`, AML search merge).
  `count_sql` used the base string, so `/merchants/:id/transactions|wallets|...` totals covered **all
  merchants**, and admin transaction totals ignored status/rail/gateway/merchant/application/currency/
  search.
- **Fix:** reverted the cursor-total change entirely. `count_sql`/`bind_count` again use the full
  `where_sql` + all binds, so every post-build filter is counted. The cursor-total contract change is
  deferred to a dedicated later change with a redesign that keeps post-build filters and bind
  numbering correct; it is recorded in the R1 audit findings (R1-A1-07) and R8 scope. Correct counts
  in every round take precedence over the P2 cursor-total nicety.
- **Regression:** all 17 `pg-db` list tests pass; the merchant/admin DB tests pass with scoped lists.

### [RADV2-02] `migrate_pg` Prisma-row test still asserted 68-era counts — P1, BLOCKING — FIXED
- The test pre-applies the first migration, so with 71 migrations it must assert
  70 pending / 70 applied / 71 final rows. Updated; the fresh-DB test already asserted 71.

### [RADV2-09] One doc line still said 70 migrations — P3 — FIXED
- `project-design/parts/00-platform/06-rust-ntex-port.md` updated to 71.

### [RADV2-03] Search branch merge — OK
- Strict `(created_at DESC, id DESC)` total order + unique ids ⇒ `top-take(A∪B) ⊆ top-take(A) ∪
  top-take(B)`; dedupe-before-truncate is exact; scoped merchant/status applied in both branches;
  UUID terms take the unbounded path.
- **Note:** the old query had no id tiebreak, so equal-millisecond ties may pick a different (now
  deterministic) row. Not a regression.

### [RADV2-04] Enum filters — OK (one dead-code nit)
- Allowlists match the enum catalogues; validation runs before the `$n::"Type"` bind; all sort keys
  still point at the textual columns. `admin_commerce/transactions.rs` is unmounted dead code whose
  handler still uses the old `add_in`; it is updated only for consistency (R8 deletion).

### [RADV2-05] UUID validation — OK
- Only Equals/In are validated; server scopes are canonical UUID strings; keyset values untouched;
  malformed values now 400 instead of 500.

### [RADV2-06] Count binding order — OK after the revert
- Keyset predicate and post-build predicates remain in `where_sql` with matching binds.
- Residual P3: `admin_operations/support.rs` and a few custom counts still shrink totals on cursor
  pages (pre-existing TS parity).

### [RADV2-07] Join-free count cardinality — OK after the revert
- All eliminated joins are INNER on NOT NULL FKs; only `gatewayId` reaches `rail_routes` and the
  count joins it exactly then. Merchant-360 scopes are counted again after the revert.

### [RADV2-08] Dashboard derived gross — OK
- Same count/sum/status/period/currency; `"0"` fallback preserved. P3 edge: the aggregate normalises
  a trimmed/empty currency to `UNKNOWN`, so a `currency=UNKNOWN` request could include rows the old
  exact comparison excluded. Not reachable from the UI's currency selector.

### [RADV2-09] Migrations — OK
- `-- pgw:no-transaction`, DROP+CREATE repairs INVALID indexes, all key columns immutable (HOT-safe),
  hashes consistent. `lock_timeout=5s` aborts a deploy on a locked table (fail-fast, intentional).
  The refreshed snapshot also carries pre-existing Campaign-1 drift (outbox index, AML index
  reordering, trigram fillfactor, removed merchant_id_created_at index); `schema snapshot --check`
  passes against the migrated DB.

### [RADV2-10] Panics/flags — OK
- No new `unwrap`/`expect`/`panic` outside tests; `usize::try_from(...).unwrap_or(MAX)` is
  non-panicking; no benchmark/dev-parity flags added.

## A-audit adversarial findings applied in this round
- A1 found the live `/transactions` handler is `admin_operations/attempts.rs`, not the unmounted
  `admin_commerce/transactions.rs`; the count fix was moved to the live handler with a concurrent
  page+count.
- A2 found the shipped `>=3`-char query still had the cross-table OR (the earlier 0.15 ms "PAY"
  figure was an attempt-only variant). The provider was split into attempt and merchant-name
  branches; the earlier artifact claim was corrected.
- A3 found client-supplied uuid filters would turn malformed values into 500; centralized
  validation added (and later enum allowlists).
- A2/A3/RADV2 agreed the `id DESC` tiebreak must be appended to every provider for deterministic
  truncation; applied to all 20 ORDER BY sites.

**Verdict: build approved after the two P1 fixes.**

## Long-form reviewer (R-ADV, completed after the build gate)

The first reviewer returned the following findings; all were triaged and the blocking/valuable
ones fixed before the R1 result was signed off:

- **RADV-01 (P1, blocking) — Arabic merchant-name parity in the bounded search window.** The
  hand-written merchant subquery omitted the `pgw_normalize_arabic` branch that `or_like` adds.
  **Fixed:** the subquery now calls `or_like` for `m2.trade_name`/`m2.legal_name`, so the bounded
  and unbounded paths share the exact predicate (including the normalised bind).
- **RADV-02 (P2) — cases.rs changes were Round 2 scope.** They were staged after the R1 build; the
  R1 numbers come from the binary before them. The R2 reviewer verifies them independently.
- **RADV-03 (P2) — a plain index was built then dropped by a later R1 migration.** **Fixed:** the
  R1 migrations were consolidated to three; `20261207120000` creates the single covering recency
  index and the redundant `20261207123000` migration was deleted (manifest/snapshot/counts updated).
- **RADV-04 (P2) — covering-index write cost unmeasured.** The W1/W2/W4 fresh results (1,247.85 /
  1,233.40 / 11,318.9) are within run noise of R0; W5 shows `payment_attempts` INSERT at 0.62 ms
  (identical to R0) and HOT unchanged at 0.00%. R5's fat build re-checks.
- **RADV-05 (P2) — generated project-design artifacts stale.** **Fixed:** ran
  `bun scripts/project-design/build.ts`; `--check` and `check.ts` pass with 72 migrations.
- **RADV-06 (P2) — doc drift (5,000 vs 20,000, cursor total, 60→72 counts).** **Fixed** in
  `01-api-surface.md` and the deploy/test parts; the cursor-total behaviour is documented as the
  legacy TS contract with a dedicated gap (the attempted change was rejected as a cross-tenant
  count bug and deferred to R8).
- **RADV-07 (P2, pre-existing) — fail-open application scope for non-UUID `app_scope_ids`.**
  Recorded for R8 (tenant hardening); not introduced by R1.
- **RADV-08 (P3) — `SET lock_timeout` leaked into later migrations.** **Fixed:** every R1/R2
  no-transaction migration ends with `RESET lock_timeout;`.
- **RADV-09 (P3) — DROP-before-CREATE index window.** The consolidated migration creates the
  covering index first and drops the plain one last; the repair `DROP … IF EXISTS` path remains.
- **RADV-10/11/12/13 (P3/OK)** — merchant360 count comment corrected, dead `statusFilter`
  duplicate removed, count/join-free verification confirmed, dashboard/UUID/enum/migration
  checks confirmed OK.
