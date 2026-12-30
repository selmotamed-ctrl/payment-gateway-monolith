---
id: core.ledger
title: Double-Entry Ledger
status: implemented
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs
  - backend-rs/crates/pg-domain-ledger/src/**
  - backend-rs/crates/pg-ledger/src/**
  - backend-rs/crates/pg-db/src/uow.rs
  - backend-rs/crates/pg-workers/src/platform_workers/ledger.rs
  - backend-rs/crates/pg-workers/src/checkpoint.rs
  - backend-rs/bins/core-rs/src/worker_ports/scenario_poster.rs
  - backend-rs/bins/core-rs/src/routes/admin_ledger/**
  - backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs
  - backend-rs/bins/core-rs/src/routes/checkout/service.rs
  - backend-rs/db/migrations/20261105090000_append_only_ledger_guards/migration.sql
  - backend-rs/db/migrations/20261107090000_shard_sequenced_checkpoints/migration.sql
  - backend-rs/db/migrations/20261107150000_shard_repairs/migration.sql
  - backend-rs/db/migrations/20261108090000_partition_truncate_guard/migration.sql
  - backend-rs/db/migrations/20261109210000_ledger_query_and_index_optimization/migration.sql
  - backend-rs/db/migrations/20261124120000_append_only_case_and_storage_guards/migration.sql
  - backend-rs/db/migrations/20261201090000_evolution_database_v2/migration.sql
design_sources:
  - design/10-fixes/financial-integrity-remediation-plan.md
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#11
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#9
  - design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md#10
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#31
tests:
  - backend-rs/crates/pg-ledger/tests/live_pg.rs
  - backend-rs/crates/pg-ledger/tests/financial_integrity_pg.rs
  - backend-rs/crates/pg-flow-engine/tests/wallet_pin_pg.rs
  - backend-rs/crates/pg-flow-engine/tests/rails.rs
  - backend-rs/bins/core-rs/tests/admin_ledger.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
  - backend-rs/crates/pg-workers/tests/worker_remediation.rs
  - backend-rs/crates/pg-workers/tests/db_workers.rs
  - backend-rs/crates/pg-workers/tests/remaining_workers.rs
gaps:
  - Automatic shard scale-down is deferred; the scaler only widens (live by default) and an admin can set any width manually.
  - Archived journal lines are not implemented; when they are, shard repair and the restore drill must use archive plus live by default (see `future.ledger-archive`).
  - An idempotent replay compares `payload_hash` and refuses a different template (`LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH`), but a caller that loses the original payload hash on a legacy row without one is treated as a plain replay.
  - `journal_entries` and `journal_lines` are never purged by retention; storage grows with history.
  - Reconciliation settlement sweeps and fee-variance true-ups now post through the real `LedgerScenarioPoster` in the worker's transaction (shard/currency-aware, stable per-attempt/batch/economic-event references, per-attempt/batch advisory locks and durable `worker_cursors` posting state with ledger-derived fallback, incremental revised-fee deltas, sweepable/accrued context filtering, idempotent overlapping statement runs, atomic journal+outbox+audit). Sandbox clearing imports use the shared reconciliation worker path and Sandbox refunds use the provider flow transactionally; no live two-host restore/vault drill is recorded and external accounting certification remains out of scope.
---

# Double-Entry Ledger

## 1. Purpose and scope

This part owns the chart of accounts, journal construction and posting, posting idempotency, per-shard projection and sequences, per-shard checkpoints, shard repair, the daily-balance projection and the system-wide double-entry invariant. It is the only code path allowed to write `journal_entries` and `journal_lines`.

It does not own commission calculation (the engine pins the commission onto the attempt), payment lifecycle transitions, approval workflows or retention. Callers must pass a resolved amount, commission, fee and ownership mode; the ledger rejects an invented fee or an unbalanced template rather than guessing.

Primary crates:

- `backend-rs/crates/pg-domain-ledger` — pure account types, templates, shard routing, fold/sequence arithmetic, repair planning, rounding.
- `backend-rs/crates/pg-ledger` — SQL poster, account resolution/cache, shard reads, checkpoints/invariant reads, projection and repair.
- `backend-rs/crates/pg-workers/src/{checkpoint,platform_workers/ledger}.rs` — checkpoint, invariant and scaler workers.
- `backend-rs/bins/core-rs/src/routes/{admin_ledger,admin_writes/finance}.rs` — finance/GL APIs.
- `backend-rs/crates/pg-gov-exec/src/{finance,evolution,templates}.rs` — adjustment, cash-out, chargeback and AML postings.

## 2. Design intent (extracted and synthesized from ./design)

The design requires an append-only, double-entry ledger with a fixed chart of accounts, `NUMERIC(18,4)` money and a continuously checked system invariant. It must support three fee-bearer modes and three ownership modes without letting the caller decide the money arbitrarily.

### Fee-bearer modes

| Mode | Payer pays | Merchant receives | Platform books |
| :--- | :--- | :--- | :--- |
| `MERCHANT_ABSORBS` | link amount | link amount − commission | commission gross |
| `PAYER_SURCHARGE` | link amount + surcharge | link amount | commission gross |
| `SPLIT` | link amount + payer share | link amount − merchant share | commission gross |

`buildPaymentConfirmationTemplate` selects the scenario from `feeBearer`, `feeAccrual` and `ownershipMode`. A platform-held confirmation without accrual deducts the provider fee at source; with accrual it books `GATEWAY_FEE_EXPENSE` and `GATEWAY_FEE_ACCRUAL`.

### Ownership modes

| Mode | Meaning | Confirmation |
| :--- | :--- | :--- |
| `PLATFORM_CLEARING` | the gateway owes the platform until settlement | debit `GATEWAY_CLEARING`, book fees, credit wallet and income |
| `INTERNAL` | first-party rail; no external clearing | `INTERNAL_CONFIRMATION`: debit `TREASURY`, credit wallet and income |
| `MERCHANT_DIRECT` | merchant owns the gateway account and receives the money directly | commission only: debit `COMMISSION_RECEIVABLE`, credit `PLATFORM_INCOME`; netting later moves wallet against receivable; a refund reverses only the commission |

`PROVIDER_HELD` is a valid `settlementTarget` in the schema and is projected as `PLATFORM_CLEARING`.

### System-wide invariant

```text
TREASURY + SUM(GATEWAY_CLEARING) + SUM(COMMISSION_RECEIVABLE)
==
SUM(MERCHANT_WALLET) + PLATFORM_INCOME
− PROVIDER_FEE_EXPENSE − GATEWAY_FEE_EXPENSE
+ GATEWAY_FEE_ACCRUAL + AML_HOLD + CHARGEBACK_RESERVE + SUSPENSE
```

The verifier applies the equation to natural balances (debit-positive as-is, credit-positive negated). The database now also enforces a balanced entry through a deferred constraint trigger (`journal_entry_balanced`), so drift must come from a projection or data fault, not an unbalanced application insert.

### Earnings and liquidity dashboards

All-time platform income uses the natural credit balance of PLATFORM_INCOME for the selected currency. Deduct the debit balances of GATEWAY_FEE_EXPENSE and PROVIDER_FEE_EXPENSE once. The accrual is a liability. Contribution additionally deducts the chargeback reserve. Liquidity uses the natural wallet and reserve balances directly. Sandbox compares income and both expenses with posted lines in one snapshot and flags differences without rewriting projections.

Period revenue uses successful attempts in the selected window, including the currency breakdown. Today begins at midnight UTC. Period contribution deducts executed chargebacks and the commission actually debited to income on linked refund journals. Refund principal is excluded.

## 3. As-built architecture

### 3.1 Chart of accounts and scoping

There are **11 `AccountType` values**:

| Account type | Scope | Natural side |
| :--- | :--- | :--- |
| `TREASURY` | global | debit |
| `GATEWAY_CLEARING` | gateway + env + credential set | debit |
| `MERCHANT_WALLET` | merchant + currency | credit |
| `PLATFORM_INCOME` | global | credit |
| `PROVIDER_FEE_EXPENSE` | global | debit |
| `GATEWAY_FEE_EXPENSE` | global | debit |
| `GATEWAY_FEE_ACCRUAL` | global | credit |
| `COMMISSION_RECEIVABLE` | global | debit |
| `AML_HOLD` | global | credit |
| `CHARGEBACK_RESERVE` | global | credit |
| `SUSPENSE` | global | credit |

`resolve_account_ids` (`pg-ledger/src/accounts.rs`) resolves each line:

1. explicit `selector.account_id`;
2. the caller's `context.accounts[accountType]` override;
3. a scoped lookup by type plus owner/gateway/credential set/env/currency where the type carries that dimension;
4. a platform-wide fallback with the same type and currency and null scope dimensions;
5. `GL_ACCOUNT_NOT_FOUND`.

The seed creates all 11 system account types per supported currency (`LYD`, `USD`, `EUR`) with a stable `seed_key`. A new currency needs seeded system accounts or an explicit mapping; production confirmation is strict and never falls back to a convenience default.

The resolved-account cache is bounded (`ACCOUNT_CACHE_MAX_ENTRIES`) and TTL'd; a cache miss is one batched query. Explicit/context/cache-resolved accounts are still checked against the journal template currency (`LEDGER_CURRENCY_MISMATCH`), so currency isolation cannot be bypassed by an override.

### 3.2 Posting pipeline

`pg_ledger::post_entry(conn, template, options)` runs on the caller's transaction and never begins/commits one:

1. `validate_template`: non-empty reference, at least two lines, every amount > 0, debit total == credit total; `require_currency` refuses an empty currency.
2. Compute `payload_hash = canonical_template_hash(template)` and insert the entry with `INSERT … ON CONFLICT (ref_type, ref_id) DO NOTHING RETURNING`.
3. On conflict, read the existing entry. If it has a `payload_hash` and it differs, return `LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH`; otherwise return the existing entry with `created: false`, `idempotent: true` and empty lines.
4. Resolve accounts (account cache + one scoped query) and validate that every resolved account currency matches the template currency (including explicit `selector.account_id`/context/cache overrides); a mismatch returns `LEDGER_CURRENCY_MISMATCH` before any shard mutation.
5. Route every line to a shard (`fnv1a(refId) % width`; balance-reducing `MERCHANT_WALLET` debits always to shard 0).
6. Fold per `(account, shard)`, sort, and run one `INSERT … SELECT FROM unnest(...) ON CONFLICT DO UPDATE` that adds the signed delta and line count to `current_balance`/`line_seq`, returning the new high-water marks.
7. Insert the lines in one `unnest` statement with `shard_seq = high_water − n + j` and UUIDv7 ids.
8. Apply the daily-balance projection in the same transaction (`rm_ledger_daily_balances`, sharded by `shard_id`).
9. Optionally enqueue `ledger.entry_posted` (`options.emit_outbox`, off by default because no consumer projects from it).

The shard row lock is held until commit, so the sequence of a shard is serialized and **commit order equals sequence order**. A rolled-back posting rolls back its sequence bump; an idempotent replay returns before any shard work.

`LEDGER_RAW_SQL=false` is a process-wide kill switch: the Rust poster refuses to post and does not silently fall back to a slower path.

### 3.3 Scenarios and worked entries

`pg-domain-ledger` defines **18 `LedgerScenario` values** (the original 15 plus `SPLIT_SURCHARGE_CONFIRMATION`, `SUSPENSE_SETTLEMENT` and `SUSPENSE_REFUND`); `MerchantDirectConfirmation`, `AmlHoldAndRelease` and `ChargebackReserveAndLost` have multiple stages. Examples with `amount = 100.0000`, `commission = 3.0000`, `providerFee = 1.0000`, `gatewayFee = 0.8000`, `merchantAmount = 97.0000`:

| Scenario | Stage / ref type | Entry |
| :--- | :--- | :--- |
| `PLATFORM_HELD_CONFIRMATION` | confirm, `PAYMENT_ATTEMPT` | `Dr TREASURY 99.0000`; `Dr PROVIDER_FEE_EXPENSE 1.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `PLATFORM_HELD_FEE_ACCRUAL` | confirm | `Dr GATEWAY_CLEARING 100.0000`; `Dr GATEWAY_FEE_EXPENSE 0.8000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000`; `Cr GATEWAY_FEE_ACCRUAL 0.8000` |
| `SETTLEMENT_SWEEP` | `SETTLEMENT_SWEEP` | `Dr TREASURY 99.2000`; `Dr GATEWAY_FEE_ACCRUAL 0.8000`; `Cr GATEWAY_CLEARING 100.0000` |
| `FEE_VARIANCE_TRUE_UP` | `FEE_VARIANCE` | `Dr GATEWAY_FEE_EXPENSE 0.1000`; `Cr GATEWAY_FEE_ACCRUAL 0.1000` |
| `PAYER_SURCHARGE_CONFIRMATION` | confirm | `Dr GATEWAY_CLEARING 103.0000`; `Dr GATEWAY_FEE_EXPENSE 0.8000`; `Cr MERCHANT_WALLET 100.0000`; `Cr PLATFORM_INCOME 3.0000`; `Cr GATEWAY_FEE_ACCRUAL 0.8000` |
| `SPLIT_SURCHARGE_CONFIRMATION` | confirm | `Dr GATEWAY_CLEARING 101.5000`; `Dr GATEWAY_FEE_EXPENSE 0.8000`; `Cr MERCHANT_WALLET 98.5000`; `Cr PLATFORM_INCOME 3.0000`; `Cr GATEWAY_FEE_ACCRUAL 0.8000` |
| `MERCHANT_DIRECT_CONFIRMATION` | confirm | `Dr COMMISSION_RECEIVABLE 3.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `MERCHANT_DIRECT_CONFIRMATION` | netting, `COMMISSION_NETTING` | `Dr MERCHANT_WALLET 3.0000`; `Cr COMMISSION_RECEIVABLE 3.0000` |
| `MERCHANT_DIRECT_CONFIRMATION` | refund, `ADJUSTMENT` | `Dr PLATFORM_INCOME 3.0000`; `Cr COMMISSION_RECEIVABLE 3.0000` |
| `AML_HOLD_AND_RELEASE` | hold | `Dr GATEWAY_CLEARING 100.0000`; `Cr AML_HOLD 100.0000` |
| `AML_HOLD_AND_RELEASE` | release, `AML_RELEASE` | `Dr AML_HOLD 100.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `CASHOUT` | `ADJUSTMENT` | `Dr MERCHANT_WALLET 100.0000`; `Cr TREASURY 100.0000` |
| `FULL_REFUND` | `ADJUSTMENT` | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr TREASURY 100.0000` |
| `CHARGEBACK_RESERVE_AND_LOST` | reserve | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr CHARGEBACK_RESERVE 100.0000` |
| `CHARGEBACK_RESERVE_AND_LOST` | lost | `Dr CHARGEBACK_RESERVE 100.0000`; `Cr TREASURY 100.0000` |
| `AML_VOID` | `AML_VOID` | `Dr AML_HOLD 100.0000`; `Cr TREASURY 100.0000` |
| `CHARGEBACK_WON` | `DISPUTE_OUTCOME` | `Dr CHARGEBACK_RESERVE 100.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `INTERNAL_CONFIRMATION` | confirm | `Dr TREASURY 100.0000`; `Cr MERCHANT_WALLET 97.0000`; `Cr PLATFORM_INCOME 3.0000` |
| `INTERNAL_REFUND` | refund | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr TREASURY 100.0000` |
| `CHARGEBACK_INSUFFICIENT` | outcome | `Dr MERCHANT_WALLET 97.0000`; `Dr PLATFORM_INCOME 3.0000`; `Cr CHARGEBACK_RESERVE 100.0000` |
| `SUSPENSE_SETTLEMENT` | settlement | `Dr TREASURY` for `INTERNAL`, else `Dr GATEWAY_CLEARING 100.0000`; `Cr SUSPENSE 100.0000` |
| `SUSPENSE_REFUND` | refund, `ADJUSTMENT` | `Dr SUSPENSE 100.0000`; `Cr TREASURY 100.0000` |

Refund selection is centralized in `refund_scenario_for(ownershipMode)` / the governance finalizer, so the engine, the seeder and the approval path cannot diverge. A merchant-direct refund with nothing to reverse posts no journal and the adjustment becomes `EXECUTED` with a null `journal_entry_id`. A refund of a suspense settlement uses `SUSPENSE_REFUND`, never the wallet template.

### 3.4 Shards, sequences and routing

Every account owns shard rows `0 .. shard_count−1`. `gl_accounts.shard_count` is 1..256 (default 16 system, 1 wallet); a database trigger creates the shard rows with the account. `gl_account_shards.line_seq` is the shard's gapless high-water and `current_balance` the signed sum of its lines.

- Width is cached for 3 s and loaded in one batched query on a miss. A stale width is harmless: a line stores its shard, and shard rows are never deleted.
- `routeLine` uses `fnv1a(ref_id) % width`; balance-reducing wallet debits are pinned to shard 0 so cash-out/chargeback ceiling checks read one row.
- The shard upsert locks touched rows in `(account, shard)` order, adds the delta and count, and returns the high-water mark. Lines get `high_water − n + j`; the CHECK `journal_lines_shard_seq_positive (shard_seq > 0) NOT VALID` rejects a line that forgot its sequence.
- The covering index `journal_lines_shard_seq_idx (gl_account_id, shard_id, shard_seq) INCLUDE (direction, amount)` serves range scans.
- Live balances are the shard sum (`live_balances`), converted to the account's natural sign. There is no journal fallback.

### 3.5 Per-shard checkpoints

A checkpoint is a verified `(balance, sequence)` pair in `gl_shard_checkpoints`; a shard without a row is `(0, 0)`. The boundary is the shard's own gapless sequence, never a timestamp.

`inspect_shard` / `capture_shard` read in one snapshot the shard `(B, S)`, the checkpoint `(Bc, Sc)` and `n = COUNT, delta = SUM` of lines with `shard_seq in (Sc, S]`, then prove:

- **gapless** `n = S − Sc`;
- **parity** `Bc + delta = B`.

Only then does a second monotonic upsert (`WHERE checkpoint_seq < EXCLUDED.checkpoint_seq`) move the checkpoint. A capture is O(lines since the last checkpoint), takes no lock on the shard/account and never blocks a posting; a racing capture reports `NOOP`. A GAP/PARITY failure does not move the checkpoint: it records status/failure kind/consecutive failures, opens a P1 `MISMATCH` case keyed `ledger.shard:<account>:<shard>` and audits `LEDGER_SHARD_CHECKPOINT_FAILED`.

`LedgerCheckpointWorker` runs it automatically; `POST /finance/gl-accounts/:id/checkpoint` ("Run checkpoint rollup") runs it for every shard of one account.

### 3.6 Shard repair

A shard is a projection of the immutable journal. A repair recomputes the projection from the journal; it never posts an adjusting entry to make a shard agree (that would change the journal and leave the shard as wrong, plus record a false economic event). A real money error is corrected through Adjustments.

`plan_shard_repair` reads the shard and all its lines and decides from sequence integrity above `baseline_seq`:

- **RECOMPUTE** (sequence intact; only the stored balance/checkpoint differs): `current_balance := sum(all shard lines)`, checkpoint := `(sum, line_seq)`. Safe to automate.
- **REBASELINE** (sequence damaged): `current_balance := journal sum`, `line_seq := max(line_seq, highest sequence found)`, checkpoint and `baseline_seq` := that point. A person decides; the damaged history is exempt from the gapless proof.

`apply_shard_repair` takes `FOR UPDATE` on the shard (every line insert needs it first), re-plans under the lock, refuses when the plan hash changed (`SHARD_REPAIR_PLAN_CHANGED`), applies the change, appends `gl_shard_repairs`, audits `GL_SHARD_REPAIRED` and annotates the open per-shard case. Timeouts: `lock_timeout 10s`, `statement_timeout 120s`.

### 3.6a Reconciliation ledger posting (2026-12-17)

`core-rs/src/worker_ports/scenario_poster.rs` (`LedgerScenarioPoster`) replaces the no-op scenario poster: background reconciliation (`SETTLEMENT_SWEEP` and `FEE_VARIANCE_TRUE_UP`) posts through `pg_gov_exec::templates::build_ledger_template` and `pg_ledger::post_entry` on the worker's own transaction with `Decimal` amounts rounded half-away-from-zero to `NUMERIC(18,4)`, a posting context carrying gateway/environment/credential set/currency (so `GATEWAY_CLEARING`/`GATEWAY_FEE_ACCRUAL` resolve in the right scope), stable idempotency references (`settlement:<batch>:<gateway>:<env>:<credential>:<currency>`, `fee-variance:<attempt>:<run>`) and atomic journal-line/shard/daily-projection/outbox/system-audit writes. A replay returns the existing entry and writes no second audit/outbox row. Account resolution also fixes `owned_account` global-account matching so global accounts are never constrained by merchant/gateway dimensions.

| | Automatic | Manual single user | Manual approved |
| :--- | :--- | :--- | :--- |
| PARITY, intact (RECOMPUTE) | yes, guarded | yes (`finance:write`, reason, preview hash) | yes |
| GAP / damaged (REBASELINE) | never | refused (`409 SHARD_REPAIR_NEEDS_APPROVAL`) | yes (`GL_SHARD_REPAIR`, maker ≠ checker, bound to the plan hash) |

Automatic repair runs only after `LEDGER_SHARD_AUTO_REPAIR_MIN_FAILURES` consecutive PARITY failures (default 3), with an intact sequence and a correction ≤ `LEDGER_SHARD_AUTO_REPAIR_MAX_ABS_DRIFT` (default 100); the guard is re-evaluated under the lock.

### 3.7 Invariant verifier

`pg_ledger::system_equation` reads each account's shard balance and shard checkpoint and computes the invariant in O(shards), independent of history. The chain from the journal is maintained by the checkpointer (it proves checkpoint + sequence range = shard balance) and by the restore drill (it re-derives balances, checkpoints and sequence counts from the whole journal).

`LedgerInvariantWorker` checks every 60 s and opens one `MISMATCH`/P1 case keyed `ledger.invariant` on non-zero drift; the admin finance/invariant endpoint computes the same snapshot on demand.

### 3.8 Balance reads and locks

Every live balance is the shard sum via `live_balances`. The cash-out and chargeback ceiling checks use `lock_wallet_ledger_balance`:

- a transaction-scoped advisory lock on the wallet is taken **first**, before any shard row;
- a caller that knows the posting (cash-out) then calls `lock_shards_for(template, context, tx)`, which locks every shard row the posting will update in one statement in the global `(account, shard)` order;
- only then does the final sum read the shards.

This makes wallet debits serialize with each other without holding a shard row while waiting, and prevents a confirmation/refund opposite-order cycle. Gateway-clearing aging buckets are net movement in bounded SQL, not checkpoint-dependent.

### 3.9 Daily balance projection

`rm_ledger_daily_balances` is updated **inline** in the posting transaction (`apply_entry_to_daily_balances`), keyed by `(balance_date, gl_account_id, currency, shard_id)`, the same routing shard as the journal line. There is deliberately no asynchronous projector, which would double-count. `rebuild_daily_balances` recomputes from `journal_lines` for a date window and is exposed as `core-rs ledger rebuild-daily-balances`; the commission-netting worker also updates it for netting entries. `rm_ledger_daily_balances_summary` sums the shards back to the original `(date, account, currency)` grain for reports/reconciliation.

### 3.10 Automation workers and scaling

- **`LedgerCheckpointWorker`** (leader-elected, default on): captures shards with the most pending lines above `LEDGER_CHECKPOINT_MIN_LINES`, or any pending shard older than `LEDGER_CHECKPOINT_MAX_AGE_MS`, one shard per call, bounded by `WORKER_LEDGER_CHECKPOINT_BATCH_SIZE`; failed shards retry every 10 minutes; one hourly `LEDGER_CHECKPOINT_SWEEP` audit row.
- **`LedgerShardScalerWorker`** (leader-elected, live by default): samples each shard's `line_seq`, converts the delta to lines/s per shard, and calls `decide_shard_width`. It widens when the EWMA stays above `LEDGER_SHARD_UP_LINES_PER_SEC` for two samples and the 10-minute cooldown (persisted as `gl_accounts.shard_scaled_at`) has passed. The target is half the threshold per shard, at most 4× per step, capped at `LEDGER_SHARD_MAX_WIDTH` (default 64, schema max 256). A debit-bound wallet whose shard 0 is the only hot shard is not widened. `LEDGER_SHARD_SCALER_DRY_RUN=true` only audits `GL_ACCOUNT_SHARDS_SCALE_PROPOSED`.
- **`apply_shard_width`** (worker and `POST /finance/gl-accounts/:id/shards/scale`, `finance:write`, reason): one transaction takes `FOR NO KEY UPDATE` on the account, updates width/timestamp, creates missing shard rows and audits `GL_ACCOUNT_SHARDS_SCALED`. Narrowing only changes where new lines go.

### 3.11 Query and index rules

1. **Bound `created_at` when reading `journal_lines` by `entry_id`**: the table is monthly range-partitioned by `created_at`; bound by the parent entry's timestamp ±5 minutes (never by an older business object).
2. **Never scan `journal_lines` for a live balance.** Use the shard sum. Full-history scans in checkpoints/repair/restore are deliberate proofs.
3. **Compute statement counts and sums in one covering `GROUP BY`** over the page predicate; do not add a separate count.
4. **Preserve the covering payloads and insert-autovacuum settings.** `journal_lines_entry_id_created_at_idx INCLUDE (gl_account_id, direction, amount, id)` and `journal_lines_account_id_cov_idx INCLUDE (direction, amount, entry_id, id)`; every monthly partition keeps `autovacuum_vacuum_insert_scale_factor = 0.01` and `autovacuum_vacuum_insert_threshold = 1000` so Index-Only Scans see the Visibility Map. `journal_entries_created_at_idx` (INCLUDE `id, ref_type, ref_id`) and the trigram search index serve admin lists/search.

### 3.12 Database guards and roles

- **Balanced entry:** `journal_entry_balanced` is a `DEFERRABLE INITIALLY DEFERRED` constraint trigger on `journal_lines`; it counts lines and sums debit−credit at the deferred point and raises `JOURNAL_ENTRY_UNBALANCED` (SQLSTATE 23514). `pgw.enforce_journal_balance=off` is an explicit test/maintenance bypass.
- **Append-only:** `BEFORE UPDATE OR DELETE` row triggers and `BEFORE TRUNCATE` statement triggers on `journal_entries`, `journal_lines` (parent and every partition) and `audit_log`. The ledger maintenance bypass requires the transaction setting `pgw.ledger_maintenance='on'` **and** a superuser or membership in `pgw_ledger_maintenance`; audit retention requires `pgw.audit_retention='on'` and only deletes `audit_log`.
- **Related histories:** `operator_case_events`, `gl_shard_repairs`, `storage_object_access_logs`, `audit_chain_anchors` and `storage_objects` have TRUNCATE guards; the first two also reject UPDATE/DELETE. The bypass needs both `pgw.append_only_maintenance='on'` and owner/maintenance membership.
- **Roles:** `pgw_core_rt` (BYPASSRLS), `pgw_merchant_rt` (NOBYPASSRLS), `pgw_worker_rt` (BYPASSRLS) and `pgw_report_ro` (SELECT-only) are created by the Evolution migration; `pgw_app`/`pgw_ledger_maintenance` by the append-only migration. Production connects as a runtime role, never the migration owner.

## 4. Contracts and invariants

1. Every journal entry has ≥1 debit and ≥1 credit, equal totals, and every line amount > 0 (`validate_template`, plus the deferred database trigger).
2. `(ref_type, ref_id)` is unique; a replay returns the existing entry with `created: false`, `idempotent: true`, empty lines; a different `payload_hash` is refused.
3. Money is `NUMERIC(18,4)` / `rust_decimal::Decimal`; no float in posting or validation.
4. Journal lines and entries are append-only; retention never purges them.
5. A zero optional leg is omitted, never booked as zero.
6. Account resolution never invents an account; a missing scoped account falls back only to same type/currency, then fails.
7. Shard balance and sequence are updated in the same transaction as the lines; a shard sequence is gapless.
8. A checkpoint is a verified `(balance, sequence)` pair; checkpointing takes no shard lock.
9. A shard repair recomputes from the journal; it never posts a journal.
10. The invariant is the authoritative system check; non-zero drift is a P1 incident.
11. Adjustment/refund/chargeback/cash-out/AML/suspense postings use the same ledger and idempotency contract.

## 5. Data / API / config / deployment surface

### Schema

- `gl_accounts`: type, owner, gateway, credential set, env, currency, `shard_count`, `shard_scaled_at`, `seed_key`. No account checkpoint columns.
- `gl_account_shards`: PK `(gl_account_id, shard_id)`, `current_balance`, `line_seq`, `updated_at`.
- `gl_shard_checkpoints`: `(gl_account_id, shard_id)`, `checkpoint_balance`, `checkpoint_seq`, `baseline_seq`, status/failure kind/consecutive failures.
- `gl_shard_repairs`: append-only repair history.
- `journal_entries`: unique `(ref_type, ref_id)`, `payload_hash`; ref types `PAYMENT_ATTEMPT`, `ADJUSTMENT`, `AML_RELEASE`, `AML_VOID`, `SETTLEMENT_SWEEP`, `FEE_VARIANCE`, `COMMISSION_NETTING`, `DISPUTE_OUTCOME`.
- `journal_lines`: PK `(id, created_at)`, `shard_id`, `shard_seq`, covering indexes, monthly partitions and a default partition.
- `rm_ledger_daily_balances`: `(balance_date, gl_account_id, currency, shard_id)` with debit/credit/net/line count; `rm_ledger_daily_balances_summary` is the summed view.

### Configuration

- `STORAGE_SHARD_COUNT` — initial system-account width (default 16, 1..256; deploy config `services.core.storage_shard_count`).
- `LEDGER_RAW_SQL` — kill switch (default on).
- `LEDGER_CHECKPOINT_*`, `LEDGER_SHARD_*` — checkpoint cadence, auto-repair thresholds, scaler threshold/cooldown/max width/dry run.
- `LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH` — refusal code for a reused reference with a different template.

### Read surfaces

- Merchant: `GET /internal/merchant/wallets/:id/balance`, statements.
- Admin: `GET /internal/admin/finance/{profitability,liquidity,route-caps,invariant-check}`, journal entries/lines, GL accounts/shards/checkpoint/repair, settlement sweeps, fee variances.
- Workers: invariant every 60 s, checkpoint/scaler as configured.
- No public ledger API exists; edges never receive database credentials.

## 6. Operational usage

### Post a payment confirmation

Use the finalize seam or `postPaymentConfirmation` with the pinned `ownershipMode`, `feeBearer`, `feeAccrual`, amount, surcharge, commission, merchant amount, gateway fee and provider fee. Do not rely on raw builder defaults.

Use `postScenario` for settlement sweeps, fee variance, suspense, AML and adjustments. Set a stable `refId`; the ledger dedupes on `(ref_type, ref_id)` and compares the payload hash.

### Add an account or currency

1. Seed `gl_accounts` for every currency-scoped type.
2. The `gl_accounts_create_shards` trigger creates shard rows; set `shard_count`.
3. Add the currency to validation before accepting payments.
4. Verify a posting resolves every type it uses.

### Investigate a balance

1. The GL drawer shows the live shard sum, each shard's line sequence, pending lines and checkpoint.
2. `PARITY` means balance ≠ checkpoint + journal lines; `GAP` means the sequence range is missing/duplicated. The checkpoint did not move and a P1 case is open.
3. Run the invariant verifier.
4. Use **Repair** to preview the correction. An intact sequence is recomputed immediately (or automatically after repeated failures); a damaged sequence is submitted to Approvals as a re-baseline. A real money error goes through Adjustments, never a shard edit.

## 7. Status and deviations

### Implemented

- 11 account types, currency-scoped system accounts.
- 18 scenario builders and a strict confirmation builder.
- Balanced-template validation, payload-hash idempotency, positive-line validation.
- Sequenced shard writer with wallet shard-0 rule and O(shards) reads.
- Per-shard verified checkpoints, automatic capture and manual rollup.
- RECOMPUTE/REBASELINE repair, automatic guarded repair and the `GL_SHARD_REPAIR` approval.
- O(shards) invariant worker and on-demand verifier.
- Inline daily-balance projection and rebuild command.
- Database balanced-entry trigger, append-only guards and runtime roles.
- Suspense, AML hold/release/void, adjustment, refund, chargeback, cash-out, settlement and fee-variance postings; reconciliation sweeps/fee variances use the real transactional `LedgerScenarioPoster`.
- Global-account (`owned_account`) resolution ignores merchant/gateway dimensions.

### Partial

- **Scaler calibration.** Defaults come from a local benchmark; tune `LEDGER_SHARD_UP_LINES_PER_SEC` on target hardware, or observe with the dry run.
- **Scenario coverage.** Some scenarios are exercised mainly by template/exhaustive tests, not by a live runtime path.
- **Repair automation.** Only persistent PARITY with an intact sequence and a bounded correction is automated; everything else is human.

### Missing / deferred

- Automatic scale-down of shard widths.
- Journal archiving and archive-aware repair (see `future.ledger-archive`).
- A checkpoint history table beyond the audit rows and checkpoint status columns.

### Known risks

- A reused `(ref_type, ref_id)` for a different economic event is refused by `payload_hash`; a legacy entry without a hash cannot detect the substitution.
- The daily-balance projection is not sharded; a hot account serializes on its daily row.
- A single hot shard is about 25–30% slower than the pre-sequence path; the scaler is the relief.

## 8. Verification and tests

- `crates/pg-ledger/tests/live_pg.rs` — posting, idempotency, shards, checkpoints, invariant and repair against PostgreSQL.
- `crates/pg-flow-engine/tests/rails.rs` — confirmation/finalize/suspense/AML scenarios.
- `bins/core-rs/tests/admin_ledger.rs` — finance/GL routes, checkpoints and repair endpoints.
- `crates/pg-workers/tests/{db_workers,remaining_workers,worker_remediation}.rs` — checkpoint/invariant/scaler workers, reconciliation scenario poster, retention guard and worker remediation.
- Golden/exhaustive template tests in `pg-domain-ledger` pin the 18 scenarios and the fee-bearer matrix.
- `bins/core-rs/tests/worker_remediation.rs` / `pg-workers/tests/worker_remediation.rs` (2026-12-17) cover real settlement/fee-variance posting, idempotency and atomic audit/outbox in the worker transaction against PostgreSQL.

Verified 2026-12-17 campaign closure: `pg-ledger` lib + live DB tests and `worker_remediation` suites pass (including overlapping/revised statement-run and concurrent-worker idempotency tests); final fresh-PG18 + Redis workspace suite results are recorded in `project-design/TRACKER.md`. Historical baseline 2026-12-02: schema 48 with `journal_entry_balanced`, payload hash and append-only guards; full workspace suite 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §11 — fee bearers, invariant, worked entries.
- `design/90-archive/superseded-architecture/{payment-gateway-refined-design-v4.1,Dynamic-Payment-Gateway-Management-Design-v2}.md` — ledger model and clearing rationale.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §3.1 — sharded sub-accounts.

### Code paths

- `backend-rs/crates/pg-domain-ledger/src/{template,shard,repair,fold,rounding}.rs`
- `backend-rs/crates/pg-ledger/src/{poster,accounts,projection,reads,repair,template}.rs`
- `backend-rs/crates/pg-workers/src/{checkpoint,platform_workers/ledger}.rs`
- `backend-rs/bins/core-rs/src/routes/{admin_ledger/**,admin_writes/finance.rs}`
- `backend-rs/crates/pg-gov-exec/src/{finance,evolution,templates}.rs`
- `backend-rs/db/migrations/20261105090000_append_only_ledger_guards`, `20261201090000_evolution_database_v2`

### Generated appendices

- `project-design/appendices/schema-catalog.md`
- `project-design/appendices/migration-catalog.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-09 — Ledger query/index optimisation.
- 2026-11-03 — Initial canonical extraction.
- 2026-12-02 — Rewritten for the Rust ledger: 18 scenarios, payload-hash idempotency, `journal_entry_balanced` deferred trigger, runtime roles, inline daily balances, per-shard checkpoint/repair workers and archive note. Resolved the stale "no database balance trigger" and "idempotent replay ignores the template" gaps.
- 2026-12-06 — sharded the inline daily-balance projection by `shard_id` (migration `20261206150000_ledger_projection_shards_and_hot_indexes`) and added the summing `rm_ledger_daily_balances_summary` view. A single hot account no longer serialises every posting on one projection row; the benchmark showed ~63 ms → ~11 ms per projection call.
- 2026-12-17 (audit remediation) — real transactional `LedgerScenarioPoster` wired for reconciliation settlement sweeps/fee variances (`worker_ports/scenario_poster.rs`), shard/currency posting context, stable idempotent references, atomic journal+outbox+audit; global/owned-account resolver fix. Schema 52 (81 migrations) adds object-storage plane isolation but does not alter ledger tables; residual settlement-worker scope in sandbox clearing import and archive/scale-down remain open.

- 2026-12-19 (round-4 remediation): `post_entry` shard updates now acquire explicit `SELECT ... FOR UPDATE` locks per shard in one defensively sorted `(gl_account_id, shard_id)` order before batching the `UPDATE gl_account_shards ... FROM unnest(...)`; the unordered join plan had produced 48 deadlocks at 32 posters in W4. Post-fix W4 (`--posters 1,8,16,32,64 --duration 15s`) has 0 failures at every stage, 11,060.7 postings/s at 16 posters (10,708.1 at 32), 0.15–0.29 application CPU ms/posting and D1–D5 invariants true at every stage.

## 2026-12-29 — Financial integrity remediation (strict account resolution & read-only audit)

- **Root cause fixed (P0):** `pg-flow-engine/src/adapters/ledger.rs` (`post_confirmation_on`) previously dropped `posting.wallet_gl_account_id`, causing `pg-ledger/src/accounts.rs` to fall back to `ORDER BY id ASC` on `(MERCHANT_WALLET, owner_id, currency)` and silently credit the oldest orphan merchant-owned GL account (reproduced on baseline `7c2476f4` with `wallet_pin_pg.rs` crediting orphan GL A `24.2500 LYD` instead of intended wallet C). Confirmation now pins `posting.wallet_gl_account_id` directly on `AccountType::MerchantWallet` lines, `adapters/slots.rs` reads the actual credited `SUSPENSE` line, and `adapters/store.rs` joins `wallets` to validate binding/owner/currency alongside `pg-guard/src/pipeline.rs`.
- **Strict centralized resolution (`pg-ledger/src/{accounts,error,template,poster,projection}.rs`):** Distinguishes explicitly pinned, uniquely scoped, legitimate global singleton (`gl_accounts_global_singleton_key`), historical reversal/correction (`WALLET_RECLASSIFICATION`) and unresolvable/ambiguous accounts. Eliminates silent `ORDER BY id ASC`, cross-merchant/global fallbacks and `DuplicateContextOverride` line collapse; rejects invalid pins, archived/closed `lifecycle_status`, mismatched owner/currency/plane and tampered idempotency replays (`LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH`).
- **Hot-path round-trip reduction (`pg-ledger/src/poster.rs`):** Folds `gl_accounts` currency, account type, owner, gateway, credential set, env, `lifecycle_status` and `shard_count` checks into a single set-based query and removes the redundant `SELECT id, shard_count` and `SELECT to_regclass` probes — cutting **2 client SQL round trips per posting** (9 → 7 incl. `BEGIN`/`COMMIT`) and cutting `gl_accounts` buffer reads from `4.0` to `1.0 blks/call`. Paired Round-4-style benchmarks (`pg-bench ledger`, 10 pairs, `p=16`) show **+4.00% throughput**, **-3.45% p95**, **-2.59% p99**, **-9.92% CPU/posting** (`PASS`).
- **Read-only reconciliation & verifier (`pg-ledger/src/integrity.rs`):** Classifies `PAYMENT_WALLET_ACCOUNT_MISMATCH`, `WALLET_ORPHAN_GL_ACCOUNT`, `HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED` (restricted to `AuditMode::Full` so `SCOPED` runs preserve unrelated `OPEN` findings), shard parity/gap defects and exposure per currency (`Money4` `{:.4}`). Exposed via `core-rs ledger audit` and `FinancialIntegrityWorker`.
- **Governance & reversals (`pg-gov-exec/src/finance.rs`):** Adds maker-checker `WALLET_RECLASSIFICATION` (`source_gl_account_id != target_gl_account_id`, linked `finding_id`, `original_journal_entry_id`, `reverses_adjustment_id`), advisory-lock balance ceiling on `MANUAL_DEBIT`/`CASHOUT_SUBTRACTION`, original-line pinning on refunds/`CHARGEBACK_WON`/AML release, and `SHARD_WIDTH_CANNOT_SHRINK` guard in `apply_shard_width`.
- **Regression tests:** `pg-flow-engine/tests/wallet_pin_pg.rs` (fails on baseline `7c2476f4`, passes on candidate), `pg-ledger/tests/financial_integrity_pg.rs` (5/5 pass), and updated `pg-ledger/tests/live_pg.rs` (17/17 pass, asserting fail-closed `AccountNotFound` instead of global fallback).

## 2026-12-30 — Blood optimizations audit and zero-regression hot-path hardening

- **Audit findings vs `design/02-storage-and-performance/blood/`:** Already present in `backend-rs/` — `mimalloc` global allocator across all 9 binaries, `lto = "fat"`, `codegen-units = 1`, `panic = "unwind"` (AD-10), `debug = "line-tables-only"`, single-RTT PostgreSQL `UNNEST` with sorted `(gl_account_id, shard_id)` locking, `cargo-nextest`, `zeroize`/`subtle`/`secrecy`, `DashMap`/`moka`/`parking_lot`, and `#![forbid(unsafe_code)]`. Deliberately skipped or deferred: `aws-lc-rs` (RustCrypto retained; no cmake/NASM in build image), `panic = "abort"` (violates AD-10 and `Drop` zeroization), unconditional `-C target-cpu=x86-64-v3` (breaks heterogeneous/ARM64 deployments), unseeded hashing on untrusted keys (HashDoS), Rust `1.101.0` `#[optimize]`/`trim-paths` (workspace pinned to `1.100.1`), and uninstalled external tools (`mold`/`wild`, `gungraun`, `kani`, `cargo-pgo`/`llvm-bolt`, `cargo-mutants`, `stateright`, `dhat`).
- **Implemented (`#![forbid(unsafe_code)]` preserved across all production crates):**
  - `pg-domain-ledger/src/minor_units.rs`: `#[repr(transparent)]` `MinorUnits4(i64)` covering exact `NUMERIC(18,4)` (`±99_999_999_999_999.9999`) with checked arithmetic, non-truncating `try_from_decimal`, `try_from_decimal_round_half_up`, and stack `write_fixed_4_ascii` (differential oracle vs `rust_decimal` over 10,000 samples).
  - `pg-domain-ledger/src/template.rs`: `validate_template` skips rounding when `scale <= 4` and accumulates exact `NUMERIC(18,4)` totals in `i64` checked arithmetic with seamless `Decimal` fallback on out-of-range lines or sum overflow.
  - `pg-domain-ledger/src/fold.rs`: added `fold_lines_into` (0 allocs when caller buffer is warm) and single-allocation sorted-insert `fold_lines` for `<= 32` lines with `BTreeMap` fallback for `> 32` lines to preserve `O(n log n)` scaling.
  - `pg-domain-ledger/src/shard.rs` & `pg-crypto/src/fnv.rs`: ASCII byte fast path for `fnv1a32_utf16` with differential oracle against `encode_utf16`.
  - `pg-ledger/src/{poster,projection,accounts}.rs`: streaming `canonical_resolved_hash` into `Sha256` using `SmallVec<[_; 8]>` and exact `serde_json` string-escaping/lexicographic-amount parity (15 allocs / 2,419 B → 1 alloc / 64 B); zero-`HashMap` shard-sequence lookup aligned to sorted `folds` (binary search above 16 folds, matching `RETURNING` rows by key); `SmallVec` unnest arrays with `&'static str` directions in `bump_shards`, `insert_lines`, and `projection::apply_entry_deltas_unchecked`; `SmallVec` daily balance fold with `BTreeMap` fallback above 32 rows; typed `EntryPostedPayload` outbox serialization with stack-encoded UUID; lazy `seen_keys` and `SmallVec` in `accounts::resolve_and_validate_accounts`.
  - `pg-crypto/src/digest.rs`: `timing_safe_string_equal` compares stack `Zeroizing<[u8; 32]>` SHA-256 digests (2 heap allocs → 0, wiped on drop).
  - `pg-http/src/rate_limit.rs`: `FixedWindowLimiter::check` hits existing entries via `get_mut` without cloning `key` or reading `SystemTime` until window rollover while retaining `DashMap` SipHash-1-3 HashDoS safety (1 alloc → 0, 641.50 ns → 56.05 ns).
- **Deterministic allocation-budget CI gates:** Test-only `tests/alloc_budget.rs` binaries in `pg-domain-ledger`, `pg-ledger`, `pg-crypto`, and `pg-http` (delegating `CountingAlloc` to `std::alloc::System`). Live PostgreSQL 18.7 verification: `financial_integrity_pg` 5/5 (seeded), `live_pg` 17/17 (clean), `pg-bench ledger` 25,493 postings across 1/8/16/32 posters with 0 failures and D1–D5 passing (see `testing.benchmarks`).
