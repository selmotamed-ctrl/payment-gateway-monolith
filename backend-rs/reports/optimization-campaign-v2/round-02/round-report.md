# Round 2 — 29 Workers Idle Tax, Queue Hygiene & Egress (`thin`-LTO)

**Date:** 2026-12-07
**Base:** R1 working tree (uncommitted; R1 thin build).
**Build:** thin LTO, `codegen-units=16`, `target-cpu=native` (`core-rs` scope).
**Host:** Garuda Linux, i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`,
`fsync=on`, `shared_buffers=4GB`, `pg_stat_statements`), Valkey 9.1.2.

## 1. Changes

| Area | Change |
| :--- | :--- |
| Keyed cases | `raise_keyed_case` inserts with `ON CONFLICT (kind, subject_key) WHERE subject_key IS NOT NULL AND state <> 'RESOLVED' DO NOTHING RETURNING id`; the OPENED event/audit is emitted only for inserted rows; unkeyed cases keep their existing insert; a conflict re-selects the open case id |
| System actor | one-slot process cache of the canonical `system-drafter` row; `write_system_audit` retries once on `23503` (stale actor after a DB reset); FK-bearing callers (`checkpoint` shard repair, refund checker) use `ensure_system_actor_fresh` |
| Communication | 30 s cached communication snapshot (`WORKER_COMMUNICATION_CONFIG_TTL_MS`, clamp 300 s, 0 disables) and 60 s / 256-entry template cache (`WORKER_NOTIFICATION_TEMPLATE_TTL_MS`); TTL clamps; secrets load fail-closed (a transient secrets-table error is never cached as "unconfigured"); admin settings/template writes reset both caches in-process |
| Poll worker | inquiry reconcile every `WORKER_POLL_RECONCILE_EVERY_TICKS` (12 ≈ 60 s with jitter) instead of every tick; `next_check_at IS DISTINCT FROM $2` skips exact no-op writes |
| Expiry | grace expiry claims on `grace_expires_at` (NOT NULL) with a partial `(grace_expires_at, status) INCLUDE (id, substatus) WHERE terminal_at IS NULL` index (migration `20261207124000_v2_r2_grace_expiry_index`) |
| Periodic screening | default interval 5 s → 60 s (watch-list fingerprint refresh documented) |
| Outbox notification | `WORKER_OUTBOX_NOTIFICATION_INTERVAL_MS` / `_BATCH_SIZE` env keys |
| MFA guard (R3, included in this build) | bounded `HashMap` (16,384, 5 s, ≤30 s cap) cache of `users.mfa_required` (`AUTH_MFA_CACHE_TTL_MS`) so the staff/merchant guard does not re-read the user row the session resolver just loaded |

## 2. Measured results

| Metric | R1 (`thin`) | R2 (`thin`) | Delta |
| :--- | ---: | ---: | ---: |
| W6 idle, first 60 s | 168.00 SQL/s | **138.93 SQL/s** (0.42% CPU) | -17.3% |
| W6 idle, steady 60 s (300 s settle) | 96.63 SQL/s | **55.25 SQL/s** (0.40% CPU) | **-42.8%** |
| W6 idle pg exec time, steady | — | 107.31 ms / 60 s | negligible |
| W6 admin.transactions p1 / p500 | 10.96 / 58.80 ms | 12.65 / 58.45 ms | flat (noise) |
| W6 admin.search | 87.35 ms | 92.56 ms | flat (noise) |
| W6 merchant.payments | 2.48 ms | 2.57 ms | flat |
| W6 dashboard | 29.73 ms | 31.67 ms | flat |
| W6 journal entries | 10.17 ms | 10.24 ms | flat |
| W6 audit export / merchants export | 29.48 / 11.15 ms | 28.82 / 11.70 ms | flat |
| W6 merchant statement export | 13.15 ms | 12.57 ms | flat |
| W6 report execute | 12.24 ms | 3.01 ms (HTTP 200) | faster (small project winner) |
| W6 vault mTLS PUT/GET 4k | — | 2.50 / 1.93 ms | new probe |
| W8 single-use 500s | 23 × 500 + 40 × 409 | fixed in R4 (below) | see R4 |

## 3. Verification

- `cargo test -p pg-workers --lib -- --test-threads=1` → **344 passed / 0 failed** (includes
  cases/case-catalog, expiry predicate, poll cadence, notification template/config cache,
  compliance workers and webhook fan-out).
- R2 migration applied to the Live, test and sandbox databases; `migrate lint` 72/0 failing at the
  time (73 after the R4 migration), `schema snapshot --check` matches, `check-sql-objects --strict`
  526/0/0, `routes check` 653, golden-vector manifest OK.
- Adversarial review: `adversarial-review.md` (no P0/P1 open; two P2s fixed: fresh actor for FK
  callers, admin-write cache invalidation; secrets fail-closed; TTL clamps; MFA cache HashMap).

## 4. Invariants

I1–I9 preserved: no money/Decimal change, no durability change, no authority/mTLS change, zero new
panics/`unwrap`/`expect`, no secret logging (decrypted comm secrets live only inside the 30 s
snapshot), SQLite-backed `pgctl` dev parity untouched, ledger/outbox writes unchanged.

## 5. Notes

- The first-window idle figure still includes a one-time case-backlog drain (558 case INSERTs) from
  the 500k scale dataset; the steady figure is the honest cadence cost.
- 0.40% of one core for all 29 workers is well below the R0 baseline; the remaining queries are the
  documented poll/notification/leader cadence. R6 targets per-request CPU instead.
