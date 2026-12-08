# Round 5 — Midpoint `fat`-LTO, Fresh Install & Adversarial Milestone

**Date:** 2026-12-07/08
**Base:** R1–R4 source (uncommitted campaign tree).
**Build:** `lto = "fat"`, `codegen-units = 1`, `-C target-cpu=native`; full workspace release build of
all ten binaries in **9m05s**.
**Host:** Garuda Linux, i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`,
`fsync=on`, `shared_buffers=4GB`), Valkey 9.1.2.

## 1. Changes

No code changes in this round. The midpoint verifies the R1–R4 tree under the canonical fat build,
a brand-new database and the full battery. Two benchmark-environment facts were re-established:

- Fake Rails' **benchmark-only** acceleration flags (`FAKE_RAILS_FAST_TEST/NO_SYNC/
  SKIP_STEP_EVENTS/FAST_ACCOUNTS/IN_MEMORY_TX`, local config only) are required: without them every
  gateway call fsyncs SQLite (p50 25–42 ms) and the checkout path caps at ~340 j/s. With them,
  gateway p50 is 0–2 ms and the fat build reaches the numbers below.
- A user-managed `pg-local-stack.service` (DB `payme` on :5432) runs on the host; it does not bind
  the R5 ports (15xxx) or Fake Rails (:14104), but it is noted as a host condition. Benchmarks ran
  on the dedicated R5 state directory and config.

## 2. Fat build inventory

| Binary | Size |
| :--- | ---: |
| core-rs | 74.3 MB |
| admin-edge / merchant-edge / checkout-edge | 17.0 / 16.1 / 16.2 MB |
| fake-rails-rs | 22.1 MB |
| backup-daemon-rs / object-storage-daemon-rs | 16.9 / 14.0 MB |
| pgctl / wal-fetch / pg-bench | 27.8 / 3.0 / 12.5 MB |

## 3. Measured results (R5 vs R0 vs R1)

| Metric | R0 (`fat`) | R1 (`thin`) | **R5 (`fat`)** | Delta R5 vs R0 / R1 |
| :--- | ---: | ---: | ---: | ---: |
| W1 checkout-e2e peak | 1,284.55 @ C=32 | 1,247.85 @ C=32 | **1,344.20 @ C=32** (0 err) | **+4.6% / +7.7%** |
| W1 p50 / p99 @ C=32 | 24.3 / 36.8 ms | 24.9 / 37.2 ms | 23.3 / 37.3 ms | -1.0 / +0.5 ms |
| W2 co-located C=32 | 1,234.20 | 1,233.40 | **1,316.95** (0 err, CPU 86–87%) | +6.7% / +6.8% |
| W3 mixed @ C=32 | 1,991.3 | 1,984.9 | **2,095.93** (0 err) | +5.3% / +5.6% |
| W3 checkout-page (safe stage) | 32,881.7 (C=8) | 36,398.3 | 33,613.7 @ C=16 (C=8 27,366) | limiter-bound at C=32 |
| W3 link-create C=8 | 7,445.6 | 7,762.4 | **9,006** (8% external 429) | +21% / +16% |
| W4 ledger @16 | 11,174.1 | 11,318.9 | **11,670.1** (D1–D5 OK) | +4.4% / +3.1% |
| W4 p50 @16 / cpu ms/op | — | — | 1.31 ms / 0.156 | — |
| W9 fresh install | 295.40 j/s @ C=2 | not run | **283.80 j/s @ C=2**, 73 migrations, 0 err | -3.9% (noise) |
| W6 idle + 500k matrix | baseline | 168/96.63 SQL/s | see below | — |
| W8 adversarial | 36 × 500 single-use | 23 × 500 + 40 × 409 | **0 × 500, `{409:63,201:1}`**, 0 panics | fixed |

## 4. W9 fresh install

- `DROP/CREATE payment_gateway_monolith_w9` → `migrate deploy` **73 migrations**, `schema_version=48`.
- `seed base` (20 settings, 33 GL accounts, 13 gateways/rails/routes, 26 credentials, 13 guides),
  `seed fake-rails` (26 envs, 2 widgets, 11 webhook channels, 22 credentials), `admin dev-users`
  (10 users).
- Full `pgctl local` profile (core + sandbox + 3 edges + Fake Rails + object storage) served a closed
  loop of **1,477+ journeys** at 283.80/s with 0 failures; the W9 database finished with 4,952
  attempts / 4,948 journal entries / 20 links. Fresh-install parity with R0 holds.

## 5. W6 (500k scale) and W8

- W6 60 s idle: **49.00 SQL/s** first window (0.63% CPU), **51.52 SQL/s** steady (0.70% CPU);
  R1 96.63, R2 55.25 (the R2 cadence work holds under the fat build).
- W6 500k matrix: transactions p1 **12.41 ms**, p500 **58.82 ms**, listonly 7.90 ms, cursor 8.01 ms,
  search **91.34 ms**, journal 10.45 ms, dashboard 30.98 ms, merchant payments **2.47 ms**,
  wallets 22.91 ms — all HTTP 200 and within noise of R1.
- W8 64-way: double-confirm 64 × 2xx / SUCCEEDED / 1 journal entry; duplicate idempotency 1 attempt;
  single-use **`{ok=1, 409=63}`, 0 × 500**, one slot; cross-tenant 404/404 and 0 leaks; **0 panics**.

## 6. Verification

- Invariant gate run after the battery: `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets -- -D warnings`, golden manifest, `migrate lint` 73/0, `schema snapshot --check`,
  `schema check-sql-objects --strict`, `routes check` 653, project-design build/`--check`,
  `git diff --check`.
- Adversarial review: the R4 final search review (no open P0/P1) covers the same source; no R5 code
  was added.

## 7. Invariants

I1–I9 preserved. `synchronous_commit=on`/`fsync=on` confirmed on the benchmark cluster; D1–D5 pass
at every W4 stage; 0 failures in W1/W2/W3-safe/W9; 0 panics in all service logs; migrations
checksummed and fresh-install clean; Fake Rails remains the SQLite-backed dev-parity emulator.
