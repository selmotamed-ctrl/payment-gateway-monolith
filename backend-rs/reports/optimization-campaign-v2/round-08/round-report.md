# Round 8 — Cross-System Hardening, Zero-`unwrap` & Wiring Closure (`thin`-LTO)

**Date:** 2026-12-08
**Base:** R7 source.
**Build:** thin LTO for `core-rs`, `checkout-edge`, `object-storage-daemon-rs`,
`backup-daemon-rs` (2m20s).

## 1. Changes

| Area | Change |
| :--- | :--- |
| Drill decrypt | preallocation from the restored `byte_size` capped at 8 MiB (was untrusted `Vec::with_capacity`) |
| Blob `stat` | only `NotFound` maps to absent; EACCES/EIO propagate (WORM anchor publisher can no longer overwrite an anchor on a transient vault error) |
| Checkout retry drain | a retryable 502-504 `Live` body stops at `max_response_bytes` instead of growing without bound |
| Merchant statement export | 7 panicking `row.get` → typed `try_get` macro + the standard `500 DATABASE_ERROR` envelope |
| Scan | 6,641 `unwrap`/`expect` matches inventoried (tests/CLI dominated); remaining hazards recorded |

## 2. Verification

- `cargo test -p backup-daemon-rs --lib` **121 passed**; `cargo test -p core-rs --lib
  routes::merchant::wallets` **5 passed**; `pg-objstore` and `checkout-edge` test targets compile and
  run (their meaningful suites are integration targets; see `sql-profile.txt`).
- `cargo clippy -p pg-objstore -p checkout-edge -p object-storage-daemon-rs -p backup-daemon-rs
  -p core-rs --all-targets -- -D warnings` clean; `cargo fmt --all --check`.
- Adversarial review: `adversarial-review.md` (no P0/P1; one P2 coverage note — the new EACCES and
  Live-drain branches have no dedicated regression test yet, recorded for R10).
- The R9 soak/gauntlet and R10 final battery exercise these paths end to end.

## 3. Remaining hazards recorded

Sealed-state `to_string(...).unwrap_or("{}")`; guard settings/AML/route-sandbox/flow-provider caches
(bounded/weak); list/search cursor values; pgctl local env/secret/fingerprint/supervisor semantics;
admin JWT decodes; checkout total deadline; merchant POS/attachment slots; SSE replay 16 frames;
shared edge limiter; response-body copies; backup envelope/object streaming, staging sweep, catalog
recovery, WAL duplicate-hash cache. None is reachable from anonymous input; the larger ones need
dedicated tests/design in R10 or a later campaign.

## 4. Invariants

Money/Decimal, ledger atomicity, durability, authorities, wire bytes and the pgos1/envelope formats
are unchanged; no new panic/unwrap; `stat` now fails closed.
