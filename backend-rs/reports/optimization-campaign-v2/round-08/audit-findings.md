# Round 8 — Audit Findings (cross-system hardening, zero-unwrap, wiring closure)

**Scope:** close the small but real P1/P2 items surfaced by the R6/R7 audits, run a mechanical
panic/unwrap scan over the workspace, and record the remaining wiring gaps with their owners.

## Fixed in this round

### [R8-01] P2 — Drill decrypt preallocated from an untrusted stored size
- `bins/backup-daemon-rs/src/object_storage.rs:439` did
  `Vec::with_capacity(byte_size.parse().unwrap_or_default())`; a corrupt restored
  `storage_objects.byte_size` could allocate terabytes and OOM the restore drill (the drill meant
  to prove recoverability).
- **Fix:** cap the reservation at the pgos1 reader's 8 MiB; the exact-size check after decrypt
  still validates. Covered by the backup-daemon lib tests.

### [R8-02] P2 — `FsBlobStore::stat` reported every IO error as "not found"
- `crates/pg-objstore/src/blob_store.rs:269-275` returned `(false, 0)` for EACCES/EIO as well as
  NotFound; the WORM audit-anchor publisher could then overwrite an existing anchor on a transient
  vault error.
- **Fix:** only `ErrorKind::NotFound` maps to absent; every other error propagates as
  `StorageError::Io` (daemon → 5xx, remote client error), so a write-once retries instead of
  overwriting.

### [R8-03] P2 — Checkout retryable-5xx drain had no size cap
- `bins/checkout-edge/src/core.rs:476-508`: a 502-504 `Live` stream was collected with no bound;
  a core node/upstream returning an endless chunked body could grow the edge without limit before
  the next node was tried.
- **Fix:** stop collecting once `max_response_bytes` would be exceeded (the body is diagnostic on
  a retryable attempt). Buffered and ≥400 paths already enforced the cap.

### [R8-04] P2 — Merchant statement export used panicking `row.get`
- `bins/core-rs/src/routes/merchant/wallets.rs:711-717`: seven `row.get(...)` calls panic on a
  decode/type failure (caught by the global panic guard as a 500). Converted to a typed `try_get`
  macro returning the normal `500 DATABASE_ERROR` envelope.

## Zero-unwrap / panic scan (mechanical)

- `rg "\.unwrap\(\)|\.expect\(" bins crates --type rust` → **6,641** matches across 605 files; the
  vast majority are inside `#[cfg(test)]` modules or in `pg-bench`/CLI test fixtures (e.g.
  `parse_posters(...).expect("posters")`, `latencies_us.lock().expect("latency map")`).
- Production money/report/flow/guard crates were audited separately in R6/R7: no `unwrap`/`expect`
  on data paths; lock poisoning uses `PoisonError::into_inner`; the only remaining data-path
  hazards found were the four above (fixed) plus:
  - `serde_json::to_string(&state).unwrap_or_else(|_| "{}")` on sealed flow state
    (`engine.rs:835,1829,1941,2049`, `step.rs:917,937`): a serialization failure silently stores
    `{}` instead of failing. **Tracked (R10 hardening decision):** make it log + return a typed
    error; it is unreachable for the current `Value` state (serialization of `Value` cannot fail),
    so no behavior change is shipped without a test.
  - `ListQuery`/search cursor values remain unvalidated (pre-existing contract parity); R8 records
    it, no wire change.
- **Unbounded/weak caches:** guard `SETTINGS_CACHE` is key-space bounded; AML-window shard only
  drops expired entries when over cap; `live_route_sandbox_cache().pinned_to_sandbox` never evicts;
  flow provider clears wholesale at 2,048 (stampede cliff); WalMirror `pending` is unbounded
  (tracked with R7-08). All are recorded for R10, none is reachable from anonymous input.

## Wiring gaps recorded (deferred with owner)

- pgctl `local up` ignores `--env`/`PGCTL_ENV_FILE`, resolves secrets differently from other
  commands, doesn't restart changed services and can start a second supervisor (R7 audit #7-9, #12).
  Dev-parity only; a fix changes supervisor semantics and needs its own tests.
- Admin JWT hints (3-4 decodes/request), checkout total deadline, merchant POS/attachment slot
  split, SSE replay cap, shared edge limiter, response-body copies (R7 edge audit). Performance/
  streaming work, not correctness P0s.
- Backup envelope/object-daemon streaming, failed-backup staging sweep, torn-catalog recovery,
  WAL duplicate-hash cache (R7-01/02/04/05/07/08). Multi-GB streaming and crash-window work that
  must be verified with the live drill.

## Verification plan

`cargo test -p pg-objstore`, `-p checkout-edge`, `-p backup-daemon-rs --lib`, `-p core-rs --lib`
merchant statement tests; clippy on the four crates; a W1/W8 spot check (checkout core unchanged
except the statement export path); fmt; golden vectors.
