# Round 8 — Adversarial Diff Review

One read-only reviewer attacked the four R8 hunks.

## Confirmed sound

- **Drill prealloc cap**: capacity-only; the exact-size + SHA-256 validation still rejects corrupt
  rows, and a legitimate >8 MiB object just reallocates/grows. Matches the pgos1 reader cap.
- **`FsBlobStore::stat`**: the only two production callers are the WORM publisher (fail-closed:
  any stat error → `WormPublishError::Unavailable`, P1 case, no publish) and the daemon HEAD
  (5xx instead of a false 404). `NotFound` still returns `(false, 0)`; no other caller relied on
  EACCES/EIO being "absent".
- **Retry drain cap**: checked before `extend` with a strict `>` (exactly the cap allowed); the
  status/headers are captured before the drain, and the checkout ≥400 path rebuilds a fresh
  envelope, so a truncated diagnostic body cannot break framing. Core 5xx envelopes are far below
  the cap.
- **Statement CSV macro**: hygienic `$row` argument, `try_get` owned values, error path is the
  standard `500 SERVER_ERROR` envelope; valid rows keep the exact fields/order/format.

## Notes (non-blocking, P2)

- The new EACCES/EIO `stat` branch, the `Live` retry drain and the statement export have no
  dedicated regression test yet (the existing tests exercise the existing-file/buffered paths).
  Recorded for the R10 coverage pass; the R9 soak/chaos and R10 battery exercise them end to end.
- Pre-existing, not introduced: the WORM no-overwrite rule is still check-then-act inside
  `put_with_sha256`, and the DB anchor commits before the WORM publish (a failed publication is
  not retried for that segment). The `stat` fix removes the most common silent-overwrite path; the
  race/retry design remains a stated gap.

**Verdict: BLOCK R10: no.**
