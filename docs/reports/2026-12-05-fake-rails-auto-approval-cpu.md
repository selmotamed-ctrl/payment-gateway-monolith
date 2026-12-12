# Fake Rails idle CPU — investigation, bugs and fix plan

**Date:** 2026-12-05
**Host:** `102.203.203.96` (single-server test deployment, 2 vCPU)
**Service:** `pg-fake-rails-back` → `/opt/pg/current/bin/fake-rails-rs serve`
**Deployed release:** `v0.1.0-e74c3350` (manifest commit `e74c3350`, identical to the local `HEAD`)
**Reported symptom:** `fake-rails-rs` is persistently consuming CPU while the test stack is otherwise idle.

## 1. Executive summary

The CPU is not caused by a payment being simulated right now. The emulator runs a **1-second
auto-approval scheduler** (`FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS`, default `1000`). On every tick
it does a **full scan of `fake_transactions`** and then, for each of up to 200 pending rows, it
re-runs the default-scenario seed: `get_scenario()` calls `ensure_default_scenarios()`, which
executes 20 `INSERT OR IGNORE` statements before selecting one scenario.

The deployed database contains **509 pending transactions — all synthetic/seed history**
(`is_seeded_historical = 1`) — and **no rail has `autoApproveAsyncAfterSec` configured**. Therefore:

- nothing is ever approved,
- the same 509 historical rows are re-examined every second,
- the table is scanned in `created_at` order with a status filter that has no matching index,
- the per-row scenario seed performs roughly `200 × 20 = 4,000` SQL statements per second.

Measured on the live process: **~14.5 % CPU** continuously (`10.5 % user + 4 % system`),
**~18 MB/s of read syscalls** (the database is only 26 MB), and **65,609 `fcntl` +
24,724 `pread64` calls in 12 s**. The query alone takes **20–46 ms per tick**; the scenario
seed adds **~12 ms**. A partial index reduces the query to **1.2–3.1 ms**, and an early exit when
no auto-approval delay is configured removes the work entirely.

## 2. Evidence

### 2.1 Process

| Measurement | Value |
| :--- | :--- |
| PID | `41286`, user `pgfakerails` |
| Lifetime at first sample | 6 min 25 s |
| Lifetime average CPU | **15.8 %** |
| `pidstat` 6-sample average | **14.5 %** (`10.5 % usr`, `4.0 % sys`) |
| Thread CPU | all on main thread; HTTP worker threads ~0 % |
| RSS | 27,748 kB |
| Threads | 5 (1 runtime, 1 signal, 1 HTTP worker, 2 auxiliary) |

### 2.2 Database state (`/var/lib/pg-fake-rails/fake-rails.sqlite`, 26 MB)

| Query | Result |
| :--- | :--- |
| Total `fake_transactions` | **14,268** |
| `AWAITING_ACTION` | **451** |
| `INITIATED` | **58** |
| Pending with `is_seeded_historical = 1` | **509 / 509 (100 %)** |
| Pending rails | 13 (`edfali` 114, `sadad` 93, `tlync` 71, `onepay` 49, `mpgs` 46, `mobicash` 31, `neompay_wallet` 19, `evo_pay` 16, `mypay` 16, `sahara` 16, `yussor` 14, `moamalat_card` 13, `lypay` 11) |
| Pending creation range | `2026-12-04T07:10:22Z` → `2026-12-05T18:57:22Z` |
| `fake_step_events` | 37,427 |
| `fake_webhook_deliveries` | **0** |
| `fake_account_holds` | **0** |
| Scenarios with `autoApproveAsyncAfterSec` | **0 of 20** |

The pending rows come from the COMPACT synthetic seed. `core-rs` maps non-terminal attempt
statuses into Fake Rails (`CREATED`/`INITIATING` → `INITIATED`,
`AWAITING_CUSTOMER`/`AUTHORIZING`/`VERIFYING`/`UNKNOWN` → `AWAITING_ACTION`,
`backend-rs/bins/core-rs/src/synthetic_seed/sync.rs:343-359`) and marks every synced row
`is_seeded_historical = 1` (`sync.rs:483`). They mirror the seeded core history and are not
live tester traffic.

### 2.3 Query plan and timing

The tick query is:

```sql
SELECT * FROM fake_transactions
 WHERE status IN ('AWAITING_ACTION','INITIATED')
 ORDER BY created_at ASC
 LIMIT 200
```

`EXPLAIN QUERY PLAN` on the live database:

```
SCAN fake_transactions USING INDEX idx_fake_tx_created
```

There is an index on `(rail_code, status)` and one on `created_at`, but none keyed by `status`.
SQLite therefore walks the `created_at` index from oldest to newest, performs a table lookup for
every row, filters by status, and stops only after 200 matches. Because most of the 509 pending
rows are scattered across the timeline, a large fraction of the 26 MB table is read each tick.

Measured on a copy of the live database:

| Operation | Time |
| :--- | :--- |
| Tick query, first run | **46.1 ms** |
| Tick query, warm | **20.3–22.9 ms** |
| Tick body: 200 rows × 20 `INSERT OR IGNORE` + scenario select | **12.0 ms** |
| Total per tick (approx.) | **32–58 ms** → 3–6 % CPU |
| Partial index build | 5.9 ms |
| Tick query after partial index | **1.2–3.1 ms** |
| Tick body when defaults are ensured once | **0.8 ms** |

The measured 14.5 % CPU is higher than the copy timing because the live process also pays for
WAL/transaction bookkeeping and page-cache pressure from the continuous scan (`rchar`
+560 MB in 30 s, ~18 MB/s).

### 2.4 Syscall profile (`strace -c -p 41286`, 12 s)

| Syscall | Calls | Time |
| :--- | ---: | ---: |
| `epoll_wait` | 443 | 1.77 s (blocking) |
| `clock_nanosleep` | 127 | 1.76 s (blocking) |
| `fcntl` | **65,609** | 0.37 s |
| `pread64` | **24,724** | 0.22 s |
| `fstat` | 16,805 | 0.09 s |

`fcntl` and `pread64` at these rates are the signature of thousands of SQLite statements per
second, not of an idle emulator.

### 2.5 Code path

`backend-rs/bins/fake-rails-rs/src/automation.rs:136-159` starts two loops:

- auto-approval every `FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS` (default 1000 ms, min 250 ms),
- expired-hold sweep every 60 s.

The auto-approval tick (`automation.rs:19-93`):

1. selects up to 200 pending transactions (full scan as above),
2. calls `get_scenario()` **per row**,
3. `get_scenario()` (`chaos.rs:641-656`) calls `ensure_default_scenarios()` (`chaos.rs:610-626`)
   which runs **20 `INSERT OR IGNORE`** statements,
4. skips the row because no scenario has an auto-approval delay,
5. repeats every second.

`AppState::new` already seeds the default scenarios at startup (`state.rs:90`), so step 3 is
pure redundancy in the steady state.

## 3. Bugs and gaps

| ID | Severity | Status | Finding | Evidence |
| :--- | :--- | :--- | :--- | :--- |
| **FR-BUG-01** | P1 (performance) | **Fixed** | The 1 s tick full-scans `fake_transactions` even when no rail is configured for auto-approval, so an idle emulator continuously reads ~18 MB/s and burns ~14 % CPU. | Query plan `SCAN ... idx_fake_tx_created`; 20–46 ms/query; `rchar` +560 MB/30 s; 509 pending seeded rows; 0 auto-approval scenarios. |
| **FR-BUG-02** | P1 (performance) | **Fixed** | `get_scenario()` re-seeds 20 default scenarios on every call; the tick calls it per pending row (~4,000 statements/s). | `chaos.rs:641-642`; 65,609 `fcntl`/12 s; tick-body emulation 12 ms for 200 rows. |
| **FR-BUG-03** | P2 (data integrity) | **Fixed** | The tick includes `is_seeded_historical = 1` rows. If an operator later enables `autoApproveAsyncAfterSec`, up to 200 historical seeded transactions per second would be marked `PAID` and fire `payment.paid` webhooks for old seeded references, starving live tester traffic. A seeded row has no `fake_account_holds` row, so no account movement is recorded. | 509/509 pending rows are seeded historical; `sync.rs:483`; `automation.rs:21-22`; `fake_account_holds` = 0. |
| **FR-BUG-04** | P3 (data integrity) | **Fixed** | The tick ignores `capture_hold()` errors and marks the transaction `PAID` regardless. | `automation.rs:49-53` (`let _ = capture_hold(...)`). |
| **FR-BUG-05** | P3 (race) | **Fixed** | The tick updates by id without a status guard, so a concurrent portal cancel/approve between the select and the update can be overwritten. | `automation.rs:54-64`; `db.rs::update_transaction` has no status predicate. |
| **FR-GAP-06** | P3 (performance) | **Fixed** | The 60 s expired-hold sweep filters `state = 'HELD' AND expires_at <= ?` but the only hold index is `(account_id, state)`. Harmless today (0 holds), but it is a full scan when holds exist. | `accounts.rs:1586-1601`; `schema.sql:157`. |
| **FR-GAP-07** | P3 (observability) | Open | The tick emits no log line or metric, so an operator cannot see whether it is approving, skipping or failing. | `automation.rs` has no `tracing` call in the tick. |
| **FR-GAP-08** | P3 (deployability) | Open | `FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS` is not rendered by `pg-deploy-plan::service_env`, so the interval can only be tuned by editing the service unit/config by hand. | `service_env.rs` fake-rails block; live `config.env` has no such key. |
| **FR-GAP-09** | P3 (parity) | Open | Every portal/rail/hosted approve path also ignores `capture_hold()` errors (`portal.rs`, `rails.rs`). This is TypeScript parity; the tick is fixed, but the product decision for the other paths is still open. | `portal.rs:769,797,821,1558,1582,1758,1779`; `rails.rs:1247`. |

The 509 historical pending rows are not a bug by themselves: they deliberately mirror the
seeded core attempts so inquiries/polls return a realistic status. The bug was letting the
scheduler treat them as live work.

## 4. Fix plan

### 4.1 Code changes

1. **`schema.sql`** — add a partial index that exactly matches the tick predicate:
   ```sql
   CREATE INDEX IF NOT EXISTS idx_fake_tx_pending_created
     ON fake_transactions(created_at)
     WHERE status IN ('AWAITING_ACTION','INITIATED') AND is_seeded_historical = 0;
   ```
   and the hold-sweep index:
   ```sql
   CREATE INDEX IF NOT EXISTS idx_fake_holds_state_expires
     ON fake_account_holds(state, expires_at);
   ```
   Bump `fake_schema_version` to 3 (idempotent `CREATE INDEX IF NOT EXISTS` runs on open).

2. **`chaos.rs`** — add `auto_approval_delays(db)` that reads the scenario rows once and
   returns a `HashMap<canonical rail, delay>` without seeding. Remove the redundant
   `ensure_default_scenarios()` call from `get_scenario()` (startup, `list_scenarios`,
   `save_scenario` and `reset_all_scenarios` still seed).

3. **`automation.rs`** — rewrite `run_auto_approval_tick`:
   - load delays once; if none are configured, return `0` **without touching
     `fake_transactions`**;
   - select pending rows with `AND is_seeded_historical = 0`;
   - canonicalise the row's rail once and look the delay up in the map (no DB call per row);
   - require a hold-capture success; log and skip on error;
   - update with `WHERE id = ? AND status IN ('AWAITING_ACTION','INITIATED')` and dispatch the
     webhook only when the update changed a row.

4. **Tests** — seeded historical rows are not approved; an unconfigured tick is a no-op; the
   query plan uses the partial index; `get_scenario` does not write; delays are read correctly.

### 4.2 Expected result

| Metric | Before | After |
| :--- | :--- | :--- |
| Idle CPU | ~14.5 % | ~0 % (one 20-row scenario read per second) |
| Reads when no auto-approval configured | ~18 MB/s | ~0 |
| Tick query when auto-approval is configured | 20–46 ms | 1–3 ms |
| Tick body with auto-approval configured | 12 ms + 200 selects | <1 ms |
| Historical seeded rows approved | possible | never |

### 4.3 Verification

Completed locally against an exact copy of the live 26 MB database:

1. `cargo fmt --all`, `cargo clippy -p fake-rails-rs --all-targets -- -D warnings`,
   `cargo test -p fake-rails-rs` — **98 lib tests + 35 HTTP tests pass, clippy clean**.
2. Rebuilt release binary run against the copy for 20 s:
   - `utime` 3 → 3 ticks, `stime` 1 → 2 ticks → **~0.05 % CPU**;
   - `rchar` **4,169,062 → 4,169,062 bytes — zero reads** over 20 s;
   - `fake_schema_version = 3`; `idx_fake_tx_pending_created` and
     `idx_fake_holds_state_expires` exist;
   - query plan `SCAN fake_transactions USING INDEX idx_fake_tx_pending_created`.
3. Enabled `autoApproveAsyncAfterSec = 1.0` on `mobicash` in the copy and inserted one live
   pending row:
   - the live row moved to **`PAID`** with `settled_amount_lyd = 329.0000`;
   - all **509 seeded historical rows stayed pending**;
   - one `payment.paid` webhook was queued and **`SENT`**;
   - no warnings or errors.
4. Live deployment (`--only=fake-rails`, 147 s, 17/17 checks; service restarted 21:50:13 UTC):
   - final process `pid 54250`: **0.3 % CPU** and `rchar` **+4,096 bytes over 10 s** (essentially
     one page), versus 14.5 % and ~18 MB/s before;
   - live schema is **v3**; `idx_fake_tx_pending_created` and `idx_fake_holds_state_expires`
     exist, the tick query uses the partial index, and **509 seeded pending rows are unchanged**;
   - admin sandbox Fake Rails summary 200 (200 accounts), sandbox mirror 200, admin stats 200
     and Fake Rails `/health` 200.

Measured result:

| Metric | Before | After (measured) |
| :--- | :--- | :--- |
| Idle CPU | ~14.5 % | **~0.05 %** |
| Idle reads | ~18 MB/s | **0 bytes / 20 s** |
| Tick query when enabled | 20–46 ms | **1–3 ms** (partial index) |
| Seeded historical rows approved | possible | **0 (509 remained pending)** |
