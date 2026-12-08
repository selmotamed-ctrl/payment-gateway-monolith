# Round 8 — Batch Plan (cross-system hardening, zero-unwrap, wiring closure)

**Theme:** close the small P1/P2 items from the R6/R7 audits, convert the remaining panic-prone
data path, and record the larger wiring/streaming work with explicit owners. Build: thin LTO for
`core-rs`, `checkout-edge`, `object-storage-daemon-rs` and `backup-daemon-rs`.

## Executed in this round

| Item | Change | Verification |
| :--- | :--- | :--- |
| R8-01 drill prealloc | cap the drill decrypt reservation at 8 MiB (untrusted stored size) | backup-daemon lib tests; exact-size check still runs |
| R8-02 `stat` errors | non-NotFound IO errors propagate instead of "absent" | pg-objstore tests; WORM publisher fails closed |
| R8-03 retry drain cap | checkout 502-504 diagnostic body stops at `max_response_bytes` | checkout-edge tests |
| R8-04 statement export | merchant CSV uses typed `try_get` + the normal 500 envelope | core wallet tests |
| R8-05 scan | mechanical `unwrap`/`expect` inventory (6,641 hits, tests/CLI dominated) and remaining hazards recorded | `round-08/audit-findings.md` |

## Deferred (owner R10 unless stated)

- Sealed-state `serde_json::to_string(...).unwrap_or_else(|_| "{}")`: make it log/return a typed
  error; unreachable for `Value` today, needs a test.
- pgctl local env/secret/fingerprint/supervisor semantics (R7 audit #7-9/#12): dev-parity only,
  changes supervisor behavior.
- Admin JWT hints, checkout total deadline, merchant POS/attachment slot split, SSE replay cap,
  shared edge limiter, response-body copies: performance/streaming, tracked.
- Backup envelope/object-daemon streaming, failed-backup staging sweep, torn-catalog recovery, WAL
  duplicate-hash cache: multi-GB/crash-window work verified by the live drill.

## Verification

`cargo test -p pg-objstore --tests`, `-p checkout-edge --tests`, `-p backup-daemon-rs --lib`,
`-p core-rs --lib routes::merchant::wallets`; clippy `-D warnings` on the five crates; W1/W8 spot
(R10 full battery); fmt, golden vectors, project-design gates.
