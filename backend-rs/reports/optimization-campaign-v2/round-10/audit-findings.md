# Round 10 — Final Audit & Shipping Verification (`fat`-LTO, CGU=1)

**Goal:** rebuild every workspace binary with `lto = "fat"`, `codegen-units = 1`, run the complete
fresh-install + battery + verification gate, and publish the executive R10-vs-R5-vs-R0 comparison.

## Shipping invariants (final audit)

| Invariant | Method | Result |
| :--- | :--- | :--- |
| I1 exact money | Decimal/NUMERIC(18,4) only; no float in money/ledger; `rg` + tests | pending final gate |
| I2 durability | `SHOW synchronous_commit; SHOW fsync;` on the benchmark cluster | on / on |
| I3 D1–D5 | W4 direct ledger posters with duplicate replays | pending |
| I4 authorities/maker-checker | `routes check` 653; no route/policy change in R1–R9 except the documented filter tightening | pending |
| I5 zero panics | service/daemon logs + the R9 gauntlet (soak + W8 + chaos + SIGKILL) | 0 in R5–R10 |
| I6 golden vectors | `sha256sum -c tests/golden-vectors/MANIFEST.sha256` | pending |
| I7 strict SQL objects | `schema check-sql-objects --strict` (526) + snapshot/codegen | pending |
| I8 SQLite dev parity | full `pgctl local` profile + SQLite Fake Rails (W9 soak/battery) | pending |
| I9 fresh install | W9: empty DB → 73 migrations → seeds → payment | pending |

## Binary inventory (fat build)
Ten binaries from the R1–R9 source: `core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`,
`fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`, `wal-fetch`, `pg-bench`.

## Final residuals (known, not regressions)
- Full-search rare-term tail is other providers (~175 ms on 521k rows); payment-attempt group ~5 ms.
- HOT 0.00% (terminal updates touch indexed columns); one unused index dropped, all others have
  live callers.
- Backup envelope/object-storage streaming, failed-backup staging sweep, catalog recovery, WAL
  duplicate-hash cache, pgctl local supervisor/secret semantics, admin JWT hints, checkout total
  deadline, merchant POS/attachment split, SSE replay 16 frames, shared edge limiter, response-body
  copies: audited with owners; not reachable from anonymous input or requiring dedicated
  design/live-drill work.
- The host `pg-local-stack.service` (user stack, DB `payme` :5432) is a benchmark-environment
  condition; the benchmark stack runs on dedicated ports/state.

## Evidence
`w9-fresh-dev-parity.txt`, `w1-w3*`, `w2-console`, `w4-console`, `w6/w6-idle-and-scale.txt`,
`w8-adversarial.txt`, the verification gate log, and the executive report.
