# Round 9 — Batch Plan (15-minute soak, chaos & SIGKILL gauntlet)

## Steps
1. Fresh main DB + seeds; start the full R8 thin stack (Fake Rails fast benchmark flags).
2. **15-minute sustained soak** at a stable closed-loop concurrency with `--velocity relaxed
   --raise-limits`, sampling every 15 s: core/edge/Fake Rails/object/backup RSS, DB size, attempts,
   journal lines, dead tuples, WAL bytes, waiting locks, active backends. Sweep the Fake Rails
   transactional tables every 2 min to bound the emulator's own growth.
3. **W8 adversarial suite**: run the 64-way double-confirm, duplicate-idempotency, single-use and
   cross-tenant probes inside the same gauntlet (fresh stack, same campaign tree).
4. **Chaos**: set the `edfali` scenario to 100% failure for 10 s, confirm clean failures/no ledger
   side effects, restore, confirm success.
5. **SIGKILL**: kill -9 the LIVE core during a 60 s C=4 load, confirm the process died, restart the
   stack, run a fresh stage, and assert `unbalanced_entries=0`, `empty_entries=0`, successes > 0.
5. Record the CSV trend, summaries and logs; no product code change unless a defect appears.

## Pass criteria
- 15 min at the stable rate with flat RSS (within run noise), no deadlocks, p99 within the R5
  envelope, and 0 waiting locks at the samples.
- Chaos: failures are clean 4xx/5xx with canonical errors and no ledger/journal imbalance; recovery
  stage succeeds.
- SIGKILL: restart healthy, post-kill payments succeed, ledger invariants hold, 0 panics.

## Environment notes
- The host tmpfs is 16 GB. A C=4 soak at ~1,000 j/s writes ~9 GB in 15 min; the first attempt hit
  the cap at the end. The authoritative clean soak uses C=2 (~280-300 j/s) with periodic Fake Rails
  cleanup, and the C=4 run is kept as a stress probe with the disk-cap note.
