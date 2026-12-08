# Round 9 — Adversarial Diff Review

R9 ships **no product code**. The only changes are the benchmark harness:
`--raise-limits` removed (it rewrites `/etc/pg/*/config.env`, absent on the local stack), a fresh
`pgctl` state dir for a deterministic start, and explicit Fake Rails scenario restoration after an
interrupted chaos run.

The R8 adversarial review covers the product tree (no open P0/P1). R9's gauntlet did not reveal a
service defect: flat 15-minute p99 (<7 ms), zero failures, zero deadlocks/lock waits, bounded core
RSS, clean gateway-failure handling, supervisor restart after `SIGKILL`, and zero unbalanced/empty
ledger entries.

**Verdict: no product change to review; R10 may build from the R8 tree.**

## Gauntlet rerun

The corrected R9 gauntlet now includes the W8 suite in the same run (soak → W8 → chaos → SIGKILL).
No product code changed; the R8 review still covers the tree. Evidence:
`round-09/gauntlet/{soak,w8-adversarial.txt,chaos-console.txt,post-kill-console.txt,invariants.txt}`.
