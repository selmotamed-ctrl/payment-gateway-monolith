# Round 5 — Midpoint Audit (`fat`-LTO, fresh install, adversarial milestone)

**Goal:** rebuild every workspace binary with `fat` LTO + `codegen-units=1`, prove a clean
fresh-install (`W9`) still works after the R1–R4 migrations/code, and re-run W1–W6/W8 to compare
against R0 and R1–R4. This round is the campaign midpoint gate: no new optimization is allowed to
regress a baseline.

## Invariant audit (I1–I9)

| Invariant | Check | Result |
| :--- | :--- | :--- |
| I1 exact money | `rg 'f32|f64'` on money/ledger code; search/amount decoders use `rust_decimal::Decimal`; no float introduced in R1–R4 | clean (no new float paths) |
| I2 durability | `SHOW synchronous_commit; SHOW fsync;` on the benchmark cluster | `on` / `on` |
| I3 D1–D5 | W4 ledger posters with duplicate replays; D1–D5 assertions | rerun in this round |
| I4 authorities/maker-checker | no route/policy change in R1–R4 except the documented `INVALID_FILTER` tightening; `routes check` 653; policy doc untouched | clean |
| I5 zero panics | core/edge/Fake Rails/daemon logs scanned after each battery | rerun in this round |
| I6 golden vectors | `sha256sum -c tests/golden-vectors/MANIFEST.sha256` | rerun |
| I7 strict SQL objects | `schema check-sql-objects --strict` (526 fingerprinted) | rerun |
| I8 SQLite `pgctl` dev parity | `pgctl local up` with the SQLite Fake Rails emulator; no Postgres-specific Fake Rails dependency | W9 |
| I9 fresh install | fresh database + `migrate deploy` (73) + seeds + portals + one payment | W9 |

## Milestone findings

### [R5-01] `fat` + `CGU=1` build of all ten binaries
- `cargo build --release --workspace` with `CARGO_PROFILE_RELEASE_LTO=fat`,
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1`, `-C target-cpu=native`. All ten binaries must be
  rebuilt from the R1–R4 source; the earlier R1–R4 numbers came from thin builds and are only
  comparable to R0 through the same host/harness.
- Binary inventory/timestamps verified (core, three edges, Fake Rails, backup, object storage,
  pgctl, wal-fetch, pg-bench).

### [R5-02] Fresh-install parity after the new migrations
- A brand-new database must apply 73 migrations, seed base + Fake Rails + dev users, start every
  service through `pgctl local up`, and settle a real checkout through the SQLite Fake Rails
  emulator (W9), with no manual steps. The R4 `created_at_tz` drop and the R2 grace-expiry index
  are both applied from scratch.
- Fresh-install attempts/journal/users/gateway counts are recorded and compared with R0.

### [R5-03] Fat-vs-thin comparison
- The R5 W1 peak is expected to be at or slightly above R0's 1,284.55 j/s (fat LTO, same host),
  while carrying the R1–R4 query/index work. Any regression beyond run noise in W1/W2/W4 is a
  blocker; W3/W6 should show the R1 gains.

### [R5-04] Residual risks carried to R6+
- Full search still runs 21 providers sequentially; the payment-attempt group is now fast but the
  full-search tail for rare terms is dominated by adjustments/audit/approvals/cases scans
  (~175 ms total). R6/R8 candidate.
- HOT remains 0.00% (terminal updates touch indexed columns); R4 removed the one unused index and
  the remaining set has live callers.
- `LOAD_ATTEMPT` `RETURNING`, confirm-claim merge and the link lock+slot one-statement form are
  R6 work (money-path response/golden scope).

## Evidence required
- `w9-fresh-dev-parity.txt` (fresh install + pg-bench smoke).
- `w1-w3.txt`, `w2-w4.txt`, `w6-idle-and-scale.txt`, `w8-adversarial.txt`.
- `sql-profile.txt` (W9 counts + W1/W2/W4/W6 summary + index/HOT state).
- Adversarial review record (the final R4 search branch review is reused; any R5-only diff is
  reviewed before the build).
