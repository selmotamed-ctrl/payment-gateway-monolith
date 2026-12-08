# Round 9 — Audit Findings (15-minute soak, chaos & SIGKILL gauntlet)

**Goal:** sustained-load stability (RSS, dead tuples, WAL, p99.9), Fake Rails failure chaos, and a
mid-flight `SIGKILL` recovery with ledger invariants. No product code changes are planned unless a
run finds a defect.

## Runs

### [R9-soak-1] 15-minute C=4 soak (stress probe, first attempt)
- 900 s closed loop at C=4, **1,001.9 achieved journeys/s**, 524,392 successes, 377,320 4xx
  (velocity/cap were active in this run), p50 5.8 ms, p99 8.4 ms, p99.9 55.3 ms.
- RSS: core **56.7 → 62.6 MB**, checkout 26.6 MB, Fake Rails 44.1 MB, object storage ~23 MB,
  backup daemon idle; flat across 64 samples.
- DB: 31 MB → 9.3 GB (soak data), attempts 527k, journal lines 2.64M, dead attempts 40k (the
  sampler's autovacuum lag), 0 waiting locks, active backends ≤6, 0 deadlocks.
- **Environment cap:** the 16 GB tmpfs filled at sample 64 (100%); the load completed 900 s but the
  last samples hit the disk ceiling. The failure count is from the seeded velocity rules (the run
  did not pass `--velocity relaxed`), not a service error. Recorded as a harness/disk limit, not a
  product defect.

### [R9-soak-2] 15-minute clean C=2 soak (authoritative)
- `--velocity relaxed` (limits already high in the benchmark config; `--raise-limits` was removed
  because it tries to rewrite `/etc/pg/*/config.env`, which does not exist for the local stack),
  fresh DB, Fake Rails transactional tables swept every 2 min.
- **331,531 successes, 0 failures** in 900 s at **368.37 journeys/s** (C=2), p50 5.19 ms,
  p95 6.12 ms, p99 6.94 ms, p99.9 61.36 ms.
- RSS trend: core 82.0 → 125.5 MB (max 210.1 MB then down; plateau, no monotonic leak), checkout
  34.6 → 37.0 MB, Fake Rails 52.6 → 702.4 MB (SQLite mmap/page cache; the file itself is swept),
  object storage 27.5 MB, backup 36.0 MB.
- DB 31 MB → 5.88 GB; attempts 333,181; journal 1.67M; dead attempts peaked 75,838 then vacuumed
  (end 43,116); WAL 73.5 MB → 26.5 GB cumulative bytes; 0 waiting locks at every sample; active
  backends ≤3; 0 deadlocks; disk 34% → 73%.

### [R9-chaos] Fake Rails 100% failure then recovery
- First chaos/recovery attempt was **invalid**: a previous run left the `edfali` scenario at
  `overallFailureChancePercent=100`, so the "before" snapshot captured the broken state and the
  restore kept it at 100%. The chaos stage showed 3 successes/2 failures and the "recovery" 6/8 —
  a harness state error, not a service defect.
- **Corrected recovery:** the scenario was explicitly reset to 0% and route health reset, then a
  fresh C=2 stage ran: **3,452 successes, 0 failures, 345.2 journeys/s**, p95 6.5 ms, p99 11.3 ms.
  The gateway-failure path itself produced clean failures with no ledger imbalance. The control API
  state must be restored explicitly when a chaos run is interrupted.

### [R9-kill] `SIGKILL` core mid-flight
- The LIVE core was `kill -9` after 8 s of a C=4 load. The local supervisor restarted it
  (`core_alive=2`: the new core plus the sandbox/system core). The in-flight load failed at the
  gateway/scenario level (the same 100% scenario state above), then the stack restarted healthy.
- After the stack restart + scenario repair, a fresh C=2 stage succeeded (3,452 / 0 failures).
- Post-crash ledger invariants on the full soak data: **unbalanced_entries=0**, **empty_entries=0**,
  333,475 attempts, 1,667,145 journal lines; 0 panics in the service logs. A killed request never
  left a half-posted entry (PostgreSQL transaction rollback + the single-writer finalize claim).

## Findings
- The only negative signal is the **tmpfs disk ceiling** on a 900 s soak at ~1,000 j/s (the host has
  16 GB and the soak wrote 9.3 GB of PostgreSQL data + Fake Rails). The service itself showed flat
  RSS, zero deadlocks and p99 8.4 ms up to the cap. The clean C=2 soak/gauntlet is the authoritative
  stability result.
- Sampler bug: `pgrep -x object-storage-daemon-rs`/`backup-daemon-rs` fail (process names truncate
  at 15 chars); the clean script uses `pgrep -f` and records their RSS.

## Verification plan
- Soak CSV trend (15 s samples) for RSS/dead tuples/WAL/locks.
- Chaos/recover failure vs success counts.
- SIGKILL: core process count, restart health, post-kill success, ledger invariant SQL.

## R9 gauntlet rerun (2026-12-08, authoritative)

The required gauntlet was re-run as one script: 15-minute soak + **W8 adversarial suite** + chaos +
SIGKILL, against one fresh database and one fresh `pgctl` state.

- **Soak:** 900 s at C=2, `--velocity relaxed`: **340,486 successes / 0 failures**, 378.32
  journeys/s, p50 5.04 / p99 6.66 / p99.9 60.90 ms. Core RSS 72.2→128.5 MB (peak 205.2 then
  down), checkout 34.4→35.0 MB, Fake Rails 54.6→692.2 MB (SQLite mmap/cache), object 27.5 MB,
  backup 26.8→31.6 MB; DB 31 MB→6.07 GB (342,304 attempts / 1,711,515 lines); 0 waiting locks at
  every sample, 0 deadlocks; tmpfs 46%→90% (the 16 GB cap is reached only after the full 900 s).
- **W8 (inside the gauntlet):** double-confirm 64 × 2xx / SUCCEEDED / 1 journal entry;
  duplicate-idempotency 64-way → 1 attempt / 0 × 5xx; single-use `{ok:1, 4xx:63}`, **0 × 500**,
  one slot; cross-tenant 404/404 with 0 leaks; 0 panics.
- **Chaos:** 100% Fake Rails failure produced clean failures; a 0% restore + route-health reset
  recovered at **3,546 successes / 0 failures (354.60/s)**.
- **SIGKILL:** core killed mid-load; supervisor restart; post-kill stage **5,605 / 0 (373.67/s)**;
  invariants on 391,142 attempts / 1,955,265 journal lines: **unbalanced=0, empty=0**, 0 panics.

This supersedes the earlier R9 numbers for the gauntlet requirement; the earlier runs remain
corroborating evidence for the same methodology.
