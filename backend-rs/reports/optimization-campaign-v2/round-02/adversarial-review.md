# Round 2 — Adversarial Diff Review

Three read-only reviewers attacked the R2 worker changes before sign-off: A7 (mechanical scan),
A8 (worker SQL/behaviour) and the fast adversarial reviewer. The long-form R-ADV was still running
when the measurement build closed; its findings will be appended if they add anything beyond the
three below.

## Blocking / P1 findings (all fixed before the measurement build)

### [A7/A8 P1] The expiry unit test still asserted the old COALESCE predicate
- `crates/pg-workers/src/expiry.rs` test asserted `COALESCE(grace_expires_at, expires_at) <= $1`
  while the SQL uses `grace_expires_at <= $1` (the column is NOT NULL). Fixed; the full
  `cargo test -p pg-workers` suite (344 tests) passes.

### [A8 P1] The R2 grace-expiry index was missing from the committed schema snapshot
- The snapshot was regenerated from the fresh migrated Live database after applying all 72
  migrations; `schema snapshot --check` now matches (719,839 bytes).

### [R2-ADV P2] Cached system actor used by FK-bearing callers without a retry
- `checkpoint.rs` (`gl_shard_repairs.actor_id`) and `worker_ports/refunds.rs` (`checker_user_id`
  in the governance audit) used the cached id with no 23503 recovery. Both now call
  `ensure_system_actor_fresh`; `write_system_audit` keeps its reset-and-retry path. A stale id after
  a database reset can no longer wedge those ticks.

### [R2-ADV P2] Communication/template caches were never invalidated on admin writes
- The worker caches (30 s config, 60 s/256 templates) are now reset by the same core process after
  `PUT /internal/admin/settings` commits and after a notification-template version is published
  (`admin_writes/settings.rs`, `admin_system/writes.rs`). A "send test" immediately after saving
  sees the new configuration.

### [A8 P3] A transient `platform_setting_secrets` failure was cached as “SMS unconfigured”
- The secrets query error now propagates; a failed snapshot load is never cached and the
  notification tick retries with backoff.

### [A8/A7 P3] Other items fixed
- TTL env values are clamped to 300 s (0 still disables).
- The one-slot system-actor cache is documented as immutable-single-value with an explicit reset;
  the MFA-required cache was moved from an O(n) Vec scan to a bounded `HashMap` (16,384, 5 s,
  ≤30 s cap) with a reset hook.
- The history test's count comment now matches 72 (60 baseline + 8 Campaign 1 + 4 v2).
- `poll` reconcile cadence is documented as ≈60 s because worker intervals carry ±10% jitter.
- `RESET lock_timeout` ends every R1/R2 no-transaction migration.

## Confirmed sound
- `ON CONFLICT (kind, subject_key) WHERE subject_key IS NOT NULL AND state <> 'RESOLVED'` exactly
  matches `operator_cases_open_subject_key_uniq`; the OPENED event is emitted only for inserted
  rows; the conflict path re-selects the existing id. Unkeyed (NULL) cases still insert.
  Residual: a REPEATABLE READ/SERIALIZABLE caller could miss the follow-up select; workers run at
  READ COMMITTED, so this is a note, not a defect.
- Poll counter increments once per tick; `next_check_at IS DISTINCT FROM` skips only exact no-ops
  and still writes a changed lease.
- Expiry predicate and ORDER BY match the partial index; dropping COALESCE is safe (NOT NULL).
- Periodic screening 60 s preserves the fingerprint sweep and rescreen semantics; no test still
  asserts 5 s.
- No new panics/`unwrap`/`expect` on data paths, no `f32`/`f64` in money code, no secret logging;
  the dedupe index keys are immutable and status updates already break HOT (0.00% remains).
- The MFA cache cannot weaken MFA beyond its explicit ≤5 s (max 30 s) TTL and never caches a failed
  lookup.

**Verdict: no P0/P1 open at the measurement build.**

## Long-form reviewer (R2-ADV, final report)

The long-form reviewer returned after the measurement build. Findings and dispositions:

- **R2-ADV-01 (P1) — unused `ensure_system_actor` import + unformatted import line in
  `checkpoint.rs`.** Fixed: the import was removed and `cargo fmt --all` applied; both mandatory
  gates pass again.
- **R2-ADV-02 (P2) — the 23503 retry ran inside an already-aborted caller transaction.** Fixed:
  `write_system_audit` now wraps the insert in a named `SAVEPOINT`, rolls back only that insert on
  a stale-actor FK, re-resolves the actor and retries; the caller's transaction stays usable.
- **R2-ADV-03 (P2) — periodic screening sweep capacity at 60 s.** Accepted for this deployment:
  the sweep still persists its cursor and fingerprints and processes 50 merchants/tick
  (~3,000/h at 60 s) against 1,200 active merchants; a fingerprint change restarts the pass. For a
  large fleet the scan budget must scale with the interval. Recorded for R8 (worker cadence
  calibration) rather than silently changing screening semantics.
- **R2-ADV-04 (P3) — poll reconcile drains the oldest 500 inquiry schedules 12× slower.**
  Accepted: terminal-schedule bookkeeping only (no money/ledger effect); R8 can make the reconcile
  query selective.
- **R2-ADV-05 (P3) — a failed `vault.open` on a secret row was cached as “unconfigured”.**
  Fixed: decryption failure now propagates and is never cached; `restore-apply` also busts the
  communication snapshot cache. Other in-process settings/template writers remain bounded by the
  30 s/60 s TTL (freshness, not correctness).
- **Confirmed sound:** the ON CONFLICT arbiter exactly matches the partial unique index and emits
  OPENED only for inserted rows; unkeyed cases still insert; expiry predicate/order match the
  partial index (NOT NULL); enum/UUID filter binding and allowlists are complete; the new worker
  env keys have sane units/defaults.

**Verdict: no open P0/P1 at the R2 measurement build.**
