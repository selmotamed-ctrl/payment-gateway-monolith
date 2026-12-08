# Round 7 — Audit Findings (object storage, backup daemon, edges, pgctl)

Two read-only auditors scanned the storage/backup path and the three edges plus `pgctl local`.
Findings are ordered by impact; the selected fixes are in `batch-plan.md`.

## Object storage / backup daemon / wal-fetch

### [R7-01] P0 — Backup envelope crypto materialises whole multi-GB artifacts in RAM
- `bins/backup-daemon-rs/src/crypto.rs:198-399` (`seal_file` reads the full uncompressed tar,
  writes/reads the full compressed file, then `seal_bytes` copies again); callers
  `engine/pg_native.rs:590-599`, `logical_dump.rs:113-115`. Peak ≈ tar + 3× compressed; a 3.9 GB
  host cannot back up or drill a multi-GB database (OOM → FAILED run).
- Fix (deferred to R8/R10, needs a careful streaming rewrite): hash/compress/encrypt in place and
  stream `header|body|tag`; exact envelope/AAD/tag preserved; crypto-envelope tests + PITR lab.

### [R7-02] P0 — Object daemon buffers the full request/response (up to 1.2 GiB)
- `bins/object-storage-daemon-rs/src/main.rs:331-341,443-449,611-631`; `pg-objstore/src/blob_store.rs:254-267`;
  client `remote.rs:45-59,273-299`. `read_body` reserves `min(len, 1.2 GiB)` and materialises the
  body; GET `fs::read`s the whole blob; no payload read timeout (a stalled mTLS client pins both
  workers). Fix: stream PUT to a temp file, stream GET in ≤1 MiB chunks, generous body timeout.
  (Deferred: protocol-compatible streaming refactor, R8.)

### [R7-03] P1 — WAL mirror leaks one temp file per mirrored segment
- `wal_archive.rs:463-499`: an S3/SSH-primary mirror downloads each segment to
  `mirror-<pid>-<ts>.tmp` and never removes it on success or failure → silent disk fill.
- **Fixed in this round:** the source is tracked as `temporary`, removed after the mirror loop and
  on a failed `get_file`.

### [R7-04] P1 — Failed backup leaves the full tar and orphaned tier copies; no startup sweep
- `engine/pg_native.rs:590-606,728-737,1553-1560`; `artifacts.rs:636-654`. A `seal_file`/SIGTERM
  failure leaves the whole-cluster tar in staging; a later-tier put failure leaves unreferenced
  artifacts. Fix: stage inside the per-backup dir + outer guard + startup sweep. (Deferred: staging
  layout change and crash-window review, R8.)

### [R7-05] P1 — A torn local catalog overwrites the signed mirror with an empty catalog
- `catalog.rs:462-552,764-791`; local write is `fs::write`+rename without fsync. A parse failure
  falls back to defaults and the next save uploads the empty catalog, losing drill history/policy.
- Fix: try the mirror on parse failure; never mirror a defaults-only fallback; fsync the local
  write. (Deferred: catalog recovery semantics, R8.)

### [R7-06] P1/P2 — Object-storage backup copies blobs multiple times; per-tier /tmp spill
- `object_storage.rs:535-543,869`; `artifacts.rs:676-693` (`to_vec` + per-store clone);
  `s3_store.rs:508-522`, `ssh_vault.rs:386-399` (full temp copy per tier). Fix: stream to a staging
  file + `put_file`, borrow the bytes across tiers. (Deferred, pairs with R7-02.)

### [R7-07] P2 — Every duplicate WAL upload decrypts the archived segment to compare SHA-256
- `wal_archive.rs:249-260,327-367`; push + `pg_receivewal` are both on by default. Fix: bounded
  `name → plaintext sha` sidecar/memory cache. (Deferred; CPU-only, no correctness gap.)

### [R7-08] P2 — WAL mirror repair re-lists every tier and probes each key every 30 s
- `wal_archive.rs:376-510`, `pg_native.rs:1553-1557`. Thousands of pending segments → thousands of
  `exists` probes/SSH processes per tick; `pending` is unbounded. Fix: 5-minute repair sweep, batch
  existence against the list result, per-store backoff, cap pending. (Deferred.)

### [R7-09] P1 — WAL sealing runs `zstd -6 -T0` on every 16 MiB segment (co-located CPU tax)
- `crypto.rs:147-157` (`-T0` = all cores, level 6); `wal_archive.rs:274-278`.
- **Fixed in this round:** WAL segments use level 3 and `-T1`; full-cluster tars keep `-T0`.
  Plaintext bytes and the zstd frame remain decodable; only ratio/CPU change.

### [R7-10..12] P2/P3
- Drill `decrypt_object` preallocates from an untrusted stored size (`object_storage.rs:439-440`)
  — copy the 8 MiB cap used by pgos1. (Tracked.)
- `FsBlobStore::stat` maps EACCES/EIO to "not found" (`blob_store.rs:269-275`), letting the WORM
  anchor publisher overwrite an anchor on a transient vault error. (Tracked.)
- Core builds a new mTLS client and re-reads three cert files per object-storage operation
  (`routes/object_store.rs:311-337`); cache an `Arc<dyn BlobStore>` built once. (Tracked.)
- `wal-fetch` is clean (streaming, fsync+rename, bounded retries).

## Edges / SSE / pgctl

- **Admin JWT decoded 3–4× per request** (`admin-edge/src/dispatch.rs:351,568,631,722,732,743,1067`;
  `auth.rs:86-101`). Decode once into `AuthorityHints`.
- **Admin multipart parser panic on a crafted boundary** (`admin-edge/src/upload.rs:146-157` vs the
  merchant CRLF-prefixed scan). **Fixed in this round:** `content_end < content_start` is rejected
  with `400 UPLOAD_INVALID` instead of slicing/panicking.
- **Checkout retryable 502–504 drain uncapped** (`checkout-edge/src/core.rs:476-508`) — enforce
  `max_response_bytes` (tracked).
- **Checkout lacks a total call deadline across retries** (`core.rs:363-450`; admin/merchant already
  have one). Tracked.
- **Merchant attachments consume POS stream slots and the 15-minute POS timeout**
  (`merchant-edge/src/handlers.rs:901-910,955,988`). Tracked.
- **SSE replay truncated at 16 frames and duplicate initial status** (`core-rs/checkout/sse.rs:59,
  227-230,234,349-358`; `pg-edge/sse_v2.rs:16` keeps 256). Tracked.
- **`pgctl local` ignores `--env`/`PGCTL_ENV_FILE`** and resolves secrets differently from every
  other command (`commands_local.rs:3396,3907,583-599`); this is the root of the stale `:5432`
  state-dir behaviour seen during R5. Tracked (pgctl fingerprint/secret-chain fix).
- **`pgctl local up` never restarts a service whose rendered env changed** (`commands_local.rs:2774,
  3360,3564`), and **can start a second supervisor / race `local down`** (`:3244,3939-3978`).
  Tracked.
- **Checkout payer/inbound limiters are process-local** (`checkout-edge/src/service.rs:196-206`),
  multiplied by replicas. Tracked.
- **Admin/merchant/checkout response-body copies** (`dispatch.rs:1112-1124`, `handlers.rs:809,1145`,
  `server.rs:290`). Tracked.

## Top fixes selected for this round
1. R7-09 WAL zstd CPU (`-T1`, level 3) — near-zero risk, direct co-located tax.
2. R7-03 WAL mirror temp cleanup — one-file disk-leak fix.
3. Admin multipart clamp — authenticated DoS/panic fix.

Everything else is recorded for R8 (hardening) or the R10 final sweep with a clear reason
(streaming/catalog/pgctl refactors need their own tests and cannot be squeezed into the round).
