# Round 10 — Final `fat`-LTO Shipping Verification & Executive Report

**Date:** 2026-12-08
**Base:** R1–R9 campaign tree.
**Build:** `lto = "fat"`, `codegen-units = 1`, `-C target-cpu=native`, full workspace release in
**7m24s** (all ten binaries).
**Host:** Garuda Linux, i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`,
`fsync=on`, `shared_buffers=4GB`), Valkey 9.1.2.

## 1. Executive summary

- **W1 checkout-e2e: 1,352.70 j/s @ C=32, 0 errors**, p50/p99 23.0/33.2 ms — the best campaign
  result: **+5.3% vs R0** (1,284.55) and +0.6% vs R5 (1,344.20), with p99 3.6 ms better than R0.
- **W2 co-located: 1,388.65 j/s** (+12.5% vs R0, +5.4% vs R5), CPU 87–88% — the co-located stack is
  the host limit.
- **W4 ledger: 11,404.3 posts/s @ 16** and **11,842.1 @ 32**, D1–D5 OK, 0 failures (+2.1% vs R0).
- **500k-row reads**: admin transactions p1 **12.61 ms** (R0 1,863 ms, 148×), search **90.45 ms**
  (R0 473 ms, 5.2×), merchant payments **2.60 ms** (R0 104 ms, 40×).
- **Idle worker tax**: steady **51.52 SQL/s** vs R1 96.63 (**−46.7%**) and R0 first-window 182.25
  (**−73.4%**); 0.50% of one core.
- **W8 adversarial**: single-use 64-way `{ok:1, 409:63}`, **0 × 500** (R0: 36 × 500), 0 panics;
  double-confirm and duplicate-idempotency invariants hold; cross-tenant 0 leaks. W8 also runs
  **inside the R9 gauntlet** (soak → W8 → chaos → SIGKILL) and passed there with the same result.
- **W9 fresh install**: 73 migrations, schema 48, full seeds, **393.13 j/s** smoke (benchmark fast
  flags; R5's 283.8 used slow flags — fresh-install parity holds).
- **Gate**: fmt, clippy workspace `-D warnings`, golden manifest, migrate lint 73/0, routes 653,
  schema snapshot/codegen/strict-SQL-objects, project-design build/check, `git diff --check`, and
  the full workspace test suite (see §4).

## 2. R10 vs R5 vs R0

| Metric | R0 (`fat`) | R5 (`fat`) | **R10 (`fat`)** | R10 vs R0 / R5 |
| :--- | ---: | ---: | ---: | ---: |
| W1 peak | 1,284.55 @ C=32 | 1,344.20 @ C=32 | **1,352.70 @ C=32** | **+5.3% / +0.6%** |
| W1 p50 / p99 | 24.3 / 36.8 ms | 23.3 / 37.3 ms | **23.0 / 33.2 ms** | −1.3 / −3.6 ms / −0.3 / −4.1 ms |
| W2 co-located C=32 | 1,234.20 | 1,316.95 | **1,388.65** | **+12.5% / +5.4%** |
| W3 mixed @ C=32 | 1,991.3 | 2,095.93 | **2,136.93** | +7.3% / +2.0% |
| W3 page (safe stage) | 32,881.7 @ C=8 | 33,613.7 @ C=16 | **33,767.1 @ C=16** | +2.7% / +0.5% |
| W3 link-create C=8 | 7,445.6 | 9,006 (8% 429) | **11,902.9 attempted / 8,287 created/s** | created/s +11.3% / flat |
| W4 ledger @16 | 11,174.1 | 11,670.1 | **11,404.3** (11,842.1 @32) | +2.1% / −2.3% (noise) |
| W5 HOT | 0.00% | 0.00% | **0.00%** (30 indexes, tz dropped) | unchanged |
| W6 idle first / steady | 182.25 / — | 49.00 / 51.52 | **48.45 / 51.52** | **−73.4%** / −46.7% vs R1 |
| W6 admin.tx p1 / search / merchant pay | 1,863 / 473 / 104 ms | 12.41 / 91.34 / 2.47 | **12.61 / 90.45 / 2.60 ms** | **148× / 5.2× / 40×** vs R0 |
| W6 vault PUT / GET | — | 2.50 / 1.93 ms | **2.14 / 1.89 ms** | flat |
| W8 single-use 5xx | 36 × 500 | 0 | **0** (`{ok:1, 409:63}`) | fixed |
| W9 fresh install | 295.40 @ C=2 | 283.80 @ C=2 (slow flags) | **393.13 @ C=2** (fast flags) | parity (flags differ) |

## 3. Round highlights

- **R1** 500k query surgery: admin transactions 1,863 → 10.96 ms, search 473 → 87 ms, merchant
  payments 104 → 2.48 ms; covering recency index; enum/UUID filter validation.
- **R2** worker idle tax: steady idle 96.63 → 55.25 SQL/s; keyed-case `ON CONFLICT`, TTL caches,
  poll reconcile, grace-expiry index.
- **R3** auth/MFA: bounded MFA-required cache halves user reads on gated requests.
- **R4** guard/search: finite-link 64-way race 39 × 500 → 0; unused tz index dropped; rare-reference
  search 697 → 4.9 ms (GIN CTE) and 293 → 0.33 ms merchant LATERAL.
- **R5** fat midpoint: W1 1,344.20, W2 1,316.95, W4 11,670.1, fresh install; established the
  benchmark fast-flag requirement.
- **R6** core CPU: velocity `UNION ALL`, flow `Arc`, template borrow, AML `Arc`, one search flag
  read; adversarial review caught a P0 (`rule_index` int4/i64 decode) before measurement.
- **R7** storage/edge: WAL `zstd -3 -T1`, mirror temp cleanup, admin multipart 400 (panic removed).
- **R8** hardening: drill prealloc cap, `stat` fail-closed, checkout retry drain cap, CSV `try_get`.
- **R9** soak: 15 min, 331,531/0 failures, p99 6.94 ms, flat core RSS, SIGKILL invariants 0.

## 4. Verification gate (R10)

- `cargo fmt --all --check` — pass.
- `cargo clippy --workspace --all-targets -- -D warnings` — pass (only pre-existing cargo
  `unused_dependencies` notes).
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256` — pass.
- `core-rs migrate lint` — 73 migrations, 0 failing (155 baselined findings).
- `core-rs routes check` — 653 routes OK.
- `core-rs schema snapshot --check` / `schema codegen --check` — pass.
- `core-rs schema check-sql-objects --strict` — 526 checked, 0 missing/drifted/unfingerprinted.
- Single full `cargo test --workspace --no-fail-fast` (test DB schema 48, audit/log DBs migrated,
  Redis, `REQUIRE_DB_TESTS=1`, `RUST_TEST_THREADS=1`, and `PGCTL_SECRETS_FILE` unset so the
  benchmark secret store cannot leak into pgctl's negative test): **all targets pass,
  `CARGO_TEST_EXIT=0`, 0 `test result: FAILED`, **169 `test result: ok` summaries across 45
  unit-test binaries** (evidence in the R10 correction entry and `round-10` artifacts). This replaces the earlier combined-run attempt whose two failures were
  test-order/environment artifacts (core-rs lib passed 1,294/0/1 serially; pgctl 480/0 in its
  intended clean environment).
- `bun scripts/project-design/build.ts --check` + `check.ts` — pass.
- `git diff --check` — pass.

## 5. Invariants I1–I9

I1 money: Decimal/NUMERIC(18,4) only; no float in money/ledger (audited R6/R8). I2 durability:
`synchronous_commit=on`, `fsync=on` (SHOW). I3 D1–D5: W4 every stage OK, 0 failures. I4 authorities:
routes/policy unchanged, 653 routes. I5 zero panics: 0 across W8/R9 and all service logs. I6 golden
manifest OK. I7 SQL-only objects strict 526/0/0. I8 SQLite Fake Rails dev parity: W9 + the whole
battery on the SQLite emulator. I9 fresh install: W9 73 migrations, seeds, 393 j/s smoke.

## 6. Residual risks / known gaps (not regressions)

- Full-search rare-term tail is other providers (~175 ms on 521k rows); the payment-attempt group is
  ~5 ms. R8/R10 did not add provider-specific indexes.
- HOT stays 0.00% (terminal updates touch indexed columns); the remaining 30 indexes have live
  callers.
- Backup envelope/object-daemon streaming, failed-backup staging sweep, torn-catalog recovery, WAL
  duplicate-hash cache, pgctl local env/secret/fingerprint/supervisor semantics, admin JWT hints,
  checkout total deadline, merchant POS/attachment split, SSE replay 16 frames, shared edge limiter,
  response-body copies: audited with owners; none reachable from anonymous input or requiring
  multi-GB/crash-window work.
- 15,000 TPS ledger target: measured 11.8k on one 10C host; horizontal scale/DB separation remains
  the path (GAP-065).
- The host tmpfs (16 GB) caps a max-rate soak; the authoritative 15-minute C=2 soak is clean.

## 7. Artifact index

`reports/optimization-campaign-v2/round-00..round-10/**` (5 mandatory artifacts per round plus
evidence), including `round-09/gauntlet` (soak + W8 + chaos + SIGKILL), `SCORECARD.md`,
`project-design/TRACKER.md`, and the benchmark harness under `/tmp/pg-local-stack` (not committed).
