# Round 7 — Adversarial Diff Review

One read-only reviewer attacked the three R7 hunks before measurements.

## Confirmed sound

- **`SealOptions.threads`**: every construction goes through `SealOptions::new` (all call sites
  checked: WAL, logical dump, pg_native, catalog, crypto-envelope tests), so the new field cannot be
  missed. `zstd_compress` has one caller (updated). Level 3/`-T1` change only the pre-encryption
  payload bytes; the envelope layout, HKDF AAD `target:id`, GCM tag and `open_to_buffer` (always
  `zstd -d`) are unchanged. Full tars keep level 6/`-T0`.
- **WAL mirror temp**: removed on success and on a failed download; store errors are handled inline
  so the removal is always reached. The `return Err` leaves the key in `pending` (retried next
  tick) and resets `running`. No use-after-remove: every `put_file` completes before returning, and
  a primary local artifact path is never deleted (`temporary` only for the downloaded copy).
- **Multipart clamp**: the guard sits after the framing-CRLF strip and before both slices; it only
  fires for a malformed part whose delimiter immediately follows the header terminator. Legally
  empty content (`\r\n\r\n\r\n--boundary`) still yields `content_end == content_start` and is
  accepted; a `\r\n` content survives. The error code/status match every other parse failure, and
  the merchant-edge parser already rejected this input without panicking.

## Notes (non-blocking)

- The `temporary` mirror path (S3/SSH primary) has no unit test; the local-primary test covers the
  loop. A dropped/cancelled drain future can still leak the staging file (pre-existing cancellation
  window). Tracked for R8 with the staging sweep.
- `threads: &'static str` is binary-internal; no serialized config is affected.

**Verdict: BLOCK MEASUREMENTS: no.**
