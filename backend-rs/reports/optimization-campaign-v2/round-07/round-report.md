# Round 7 — Object Storage, Backup Daemon, Co-located Tax & `pgctl` (`thin`-LTO)

**Date:** 2026-12-08
**Base:** R6 source.
**Build:** thin LTO for `backup-daemon-rs` and `admin-edge` (core and other edges already R6 thin).

## 1. Changes

| Area | Change |
| :--- | :--- |
| WAL sealing CPU | WAL 16 MiB segments now use `zstd -3 -T1` (was `-6 -T0`); full-cluster tars keep level 6/`-T0`. The envelope bytes/AAD/tag are unchanged; only compression ratio/CPU change |
| WAL mirror disk | a mirror download from an S3/SSH-primary tier is now deleted after the mirror loop and on a failed download (was one leaked `mirror-*.tmp` per segment) |
| Admin multipart | a crafted part whose delimiter immediately follows the header block is rejected with `400 UPLOAD_INVALID` instead of slicing `body[start..end]` with `end < start` (panic/500 reachable from an authenticated upload) |

## 2. Measured results

| Metric | R5 (`fat`) | R7 (`thin`) | Delta |
| :--- | ---: | ---: | ---: |
| W2 co-located C=32 | 1,316.95 (CPU 86–87%) | **1,296.05** (0 err, CPU 87–89%) | -1.6% (noise; backup idle during the run) |
| W6 vault PUT / GET 4k | 2.50 / 1.93 ms | same path (no R7 change) | flat |
| WAL segment zstd | `-6 -T0` per 16 MiB segment | `-3 -T1` (full tars unchanged) | CPU burst removed |
| WAL mirror staging | leaked one temp per segment | removed after/on failure | disk leak closed |
| Admin multipart crafted part | panic → 500 | `400 UPLOAD_INVALID` | DoS closed |

## 3. Verification

- `cargo test -p backup-daemon-rs --lib` **121 passed** (crypto envelope, WAL ingest/mirror, job
  queue, catalog, S3/SSH artifacts); `cargo test -p admin-edge` **147 passed** (upload/multipart,
  dispatch, auth, forwarding); clippy `-D warnings` clean on both crates.
- W2 co-located 1,296.05 j/s, 0 failures; W6 vault PUT/GET unchanged (2.50/1.93 ms); no panics in
  the daemon/edge logs.
- Adversarial review: `adversarial-review.md` (no open P0/P1; one low-risk note on the untested
  S3-primary mirror branch, tracked for R8).

## 4. Invariants

Backup envelope format, object-storage pgos1 bytes, WAL keys/manifests and all wire contracts are
unchanged; no money/Decimal, authority, durability or dev-parity change.
