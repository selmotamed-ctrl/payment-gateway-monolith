# Round 7 — Batch Plan (object storage, backup daemon, edges, pgctl)

**Theme:** the co-located storage/backup tax and the edge safety path. Build: thin LTO for
`admin-edge` and `backup-daemon-rs` (core/other edges unchanged).

## Executed in this round

| Item | Change | Why |
| :--- | :--- | :--- |
| R7-09 WAL zstd | WAL segment sealing uses `zstd` level 3 with `-T1`; full-cluster tars keep level 6/`-T0` | every 16 MiB WAL segment spawned an all-core zstd job beside core |
| R7-03 WAL mirror temp | mirror download temp file is removed after use and on a failed download | S3-only primary leaked one temp file per mirrored segment |
| R7-multipart | admin-edge multipart rejects `content_end < content_start` with `400 UPLOAD_INVALID` | crafted boundary could slice/panic an authenticated upload |

## Deferred with reason (R8 / R10)

- Backup envelope streaming (R7-01), object-daemon request/response streaming (R7-02), object
  backup copies (R7-06): multi-GB streaming rewrites must preserve the exact pgos1/envelope bytes
  and need the live drill; not safe to squeeze into this round.
- Failed-backup staging sweep (R7-04), catalog recovery (R7-05), WAL duplicate-hash cache (R7-07),
  mirror repair cadence/cap (R7-08): disk/catalog lifecycle work with crash-window tests.
- Drill size cap, `stat` error mapping, core object-store client cache: small but touch
  storage/WORM semantics; R8.
- Admin JWT hints, checkout retry drain/deadline, merchant POS/attachment split, SSE replay cap,
  pgctl env/fingerprint/supervisor fixes, shared edge limiter, response-body copies: R8 (edge/
  wiring hardening) with their own tests.

## Verification plan

- `cargo test -p backup-daemon-rs --lib` (crypto/wal/job/catalog), `cargo test -p admin-edge`
  (upload/multipart), clippy on both crates, fmt.
- W2 co-located (backup daemon + object storage + sandbox) with the new binaries; W6 vault
  PUT/GET latency; no panics in daemon logs.
- W1 spot check (core unchanged) to confirm the co-located changes do not affect the money path.
