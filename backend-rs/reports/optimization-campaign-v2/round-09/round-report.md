# Round 9 — 15-Minute Sustained Soak, Chaos & Crash-Recovery Gauntlet (`thin`-LTO)

**Date:** 2026-12-08
**Base:** R8 source (thin binaries).
**Stack:** full `pgctl local` profile, PostgreSQL 18.6 (`synchronous_commit=on`, `fsync=on`),
Valkey, SQLite Fake Rails with the benchmark fast flags.

## 1. Changes

No product code changes. R9 is a verification gauntlet; the only edits are the benchmark harness
(`--raise-limits` removed because it tries to rewrite `/etc/pg/*/config.env`, which the local stack
does not have; a fresh `pgctl` state dir and explicit Fake Rails scenario reset to avoid stale
control state).

## 2. Sustained soak (authoritative gauntlet run)

- 900 s closed loop at C=2, `--velocity relaxed`: **340,486 successes, 0 failures, 378.32
  journeys/s**, p50 5.04 / p99 6.66 / p99.9 60.90 ms.
- RSS: core 72.2 → 128.5 MB (peak 205.2 MB then down; plateau, no monotonic leak), checkout
  34.4 → 35.0 MB, Fake Rails 54.6 → 692.2 MB (SQLite mmap/page cache), object 27.5 MB, backup
  26.8 → 31.6 MB.
- DB 31 MB → 6.07 GB; 342,304 attempts, 1,711,515 journal lines; dead tuples peak 75.8k then
  vacuumed; 0 waiting locks at every 15 s sample; 0 deadlocks; disk 46% → 90% (the tmpfs cap is
  reached only after the 15-minute window, not during it).
- A prior identical C=2 run (before the gauntlet rerun) reached 331,531/0 at 368.37/s with the same
  flat profile; it is kept as corroborating evidence.
- Stress probe (C=4, velocity rules active): 1,001.9 achieved/s, 524k successes / 377k clean 4xx,
  p99 8.4 ms, flat core RSS; the 16 GB tmpfs filled at the end (harness/disk limit, not a service
  failure).

## 3. W8, chaos and crash recovery (one gauntlet)

The gauntlet now runs the soak, the **W8 adversarial suite**, chaos and the SIGKILL recovery in one
script against the same campaign tree:

- **W8 adversarial suite (in-gauntlet):** double-confirm 64 × 2xx / SUCCEEDED / 1 journal entry;
  duplicate-idempotency 64-way → 1 attempt / 64 ok / 0 × 5xx; single-use 64-way
  `{ok:1, 4xx:63}`, **0 × 500**, one slot; cross-tenant link/wallet 404/404, 0 leaked payments;
  service log panics **0**.
- **Chaos:** Fake Rails `edfali` at 100% failure for 10 s produced clean failures with no
  ledger/journal side effects (5 success/9 failure at the tiny preflight-limited rate); after an
  explicit 0% scenario restore and route-health reset the recovery stage ran **3,546 successes /
  0 failures at 354.60/s** (p99 7.3 ms).
- **SIGKILL:** `kill -9` the LIVE core mid-flight (one process remained; the supervisor restarted
  it); after the stack restart a fresh stage ran **5,605 successes / 0 failures at 373.67/s**
  (p99 8.3 ms). Post-crash invariants on 391,142 attempts / 1,955,265 journal lines:
  **unbalanced_entries=0**, **empty_entries=0**, 0 panics.

## 4. Verification

- `round-09/gauntlet/soak.csv` (trend), `soak/summary.json`, `w8-adversarial.txt`,
  `chaos-console.txt`, `recover-console.txt`, `post-kill-console.txt`, `invariants.txt`.
- The earlier `round-09/clean/` run is kept as corroborating evidence for the same methodology.
- Invariants: I1/I2 unchanged; D1–D5 from the R5/R10 batteries; zero panics; exact balances after
  the kill.
- Adversarial review: no R9 product code; the R8 review covers the tree. The operational state
  issues (stale pids/scenario) are recorded in `audit-findings.md`.

## 5. Invariants

I1–I9 preserved. The only negative signal is the host tmpfs capacity under an aggressive C=4 soak;
the authoritative C=2 soak is clean with flat latency and bounded core RSS.
