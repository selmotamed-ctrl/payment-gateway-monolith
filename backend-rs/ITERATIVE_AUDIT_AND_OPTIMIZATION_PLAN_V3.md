> **Historical — 2026-12-12.** For new work use [V5](ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V5.md) instead of this plan or its v4 amendment.

> **AMENDED 2026-12-11 — v4 Adaptive Optimization Doctrine.** The execution strategy of this
> document (rigid R0–R10 ordering, mandatory P1–P14, fixed trial caps, stop-after-three-failures) is
> superseded by `reports/optimization-campaign-v3/AMENDMENT_V4.md`. The safety invariants I1–I10,
> correctness contracts, durability requirements, guarded workloads and measurement discipline
> remain in force and are strengthened. P1–P14 are hypotheses, not obligations. R0 remains the only
> accepted state until the R1 gate completes.

# Payment Gateway Rust Backend — Deep Audit & Optimization Plan v3.3 (Peer-Reviewed, Hardened & Zero-Regression Gated)

> **File Path Note:** Save this file directly over `backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V3.md` (replacing any earlier draft) before running the `/goal` prompt in Section 9 so the executing agent loads v3.3.
> **Target codebase:** `payment-gateway-monolith` (`backend-rs/` — 40-member Rust `1.97` / `ntex 4.11.1` / `sqlx 0.9.1` / `tokio 1.54.1` workspace, 320k+ LOC across 30 crates and 10 binaries, PostgreSQL `18.6`, Valkey `9.1.2`)
> **Local Benchmark Host:** Garuda Linux (Kernel `7.2.11-zen1-1-zen`), Intel Core i5-14400F (6P/12T + 4E = 10C/16T), 31 GiB RAM
> **Production Target Posture:** All tuning in `pg-deploy-plan/src/resources.rs` MUST be **topology-derived** (adapting cleanly to 16 GiB / 8-core Ubuntu servers as well as the 31 GiB dev box — never hardcoded dev-box constants).
> **Development Posture:** Pre-production, **zero live deployment and zero production data**. Drastic schema, table, runtime, and transport refactors are permitted — **strictly governed by (1) Safety & Correctness first, (2) Performance second.**
>
> **Performance Gate Posture (v3.3 — HARD RULE, see §0):** No round may regress any performance metric, and every optimization round must prove a measurable improvement. Each round is benchmarked against its **predecessor** with 3–5 interleaved paired trials — **R1 vs R0 (base code), R2 vs R1, R3 vs R2 … R10 vs R9** — and a round that fails its gate blocks the next round. This gate overrides every expected-gain figure and every earlier tolerance in this plan (the former flat `>3%` regression allowance is withdrawn).
>
> **Git workflow:** Leave round changes uncommitted in the working tree, including at campaign completion. Do not automatically stage, commit, tag, stash, reset, or revert the working tree. Use scratch source snapshots for benchmark comparisons (§0.3); make Git commits only when the user explicitly asks.
>
> **Architecture Boundary Note (SQLite Dev-Parity):** `core-rs` is **PostgreSQL 18 only** (Invariant I1); **only `fake-rails-rs`** (the external rail emulator) uses SQLite (`rusqlite`). Therefore PostgreSQL 18 features (`RETURNING OLD/NEW`, `COPY BINARY`, RLS GUCs, immutability triggers) in `core-rs` have **zero SQLite parity conflict**. "Dev-parity" in I9 strictly means `pgctl local up` keeps `fake-rails-rs` SQLite-backed by default without benchmark-only in-memory flags.

## 0. Performance Gate Doctrine — Zero Regression, Proven Improvement (HARD RULE)

> **This section overrides every other statement in this plan.** No round may be accepted if it regresses performance, and no round may be accepted unless a **measured, repeatable improvement** is demonstrated against its immediate predecessor. Safety (I1–I10) still outranks performance — but safety work is never an excuse for a regression: it must be engineered to pass this gate. The executing agent has **no authority to waive, relax, or explain away** this gate; if a round cannot pass, it stops and reports (§0.7).
>
> The expected-gain figures in §4 and §5 (e.g. `+35–65%`, `-40–65% WAL`) remain **hypotheses** — a round is *not* required to reach them. What is a hard gate is the **sign and measurability** of the improvement and the **absence of any regression**.

### 0.1 Definitions

| Term | Meaning |
| :--- | :--- |
| **Round** | One optimization step R0–R10 from §5. |
| **Predecessor** | The last **accepted** round's frozen source snapshot and build (the sealed baseline for R1). **R1 is compared with R0 (the base code), R2 with R1, R3 with R2 … R10 with R9.** A rejected attempt is never a predecessor. |
| **Trial** | One complete execution of the per-trial workload set (§0.3 step 9) against one build on a freshly provisioned stack. |
| **Paired trial *k*** | Predecessor trial `A_k` and candidate trial `B_k`, run back-to-back in the same session. Wherever this plan says "3-run median", it means the **paired-trial median** defined here. |
| **Ratio `q_k`** | Per metric and per pair, oriented so that **`q > 1` is always an improvement**: `q = B/A` for higher-is-better metrics (throughput, HOT%), `q = A/B` for lower-is-better metrics (latency, CPU, WAL, RSS, calls). **`Q` = median of the `q_k`.** |
| **Noise floor `ε`** | Per-metric run-to-run noise of the *identical* build, measured once by R0's A/A control (§0.6) and then frozen: the largest `abs(q_k − 1)` over 5 A/A pairs, floored at `0.5%`. |
| **Headline metrics** | W1/W2/W3/W4 throughput, W1 `C=1` / `C=4` p50, and total + per-tier CPU-seconds per 1,000 journeys. |

### 0.2 The Three Gate Rules (all three must hold for a round to be accepted)

1. **ZERO REGRESSION.** For **every** guarded metric (§0.4): `Q ≥ 1 − ε`. A guarded metric with `Q < 1 − ε` after escalation to 5 trials is a **REGRESSION** and the round is **REJECTED** — however large the gains elsewhere (a +20% throughput win does not buy a p99.9, RSS, WAL, or CPU-per-journey regression).
2. **PROVEN IMPROVEMENT.** Each round R1–R9 pre-registers ≥ 1 primary metric (§0.8). The round passes only if **(a)** `Q_primary ≥ 1 + max(ε, 1%)`, **(b)** the improvement is **sign-consistent** (3 of 3 trials, or ≥ 4 of 5 after escalation), and **(c)** at least one **headline metric** also improves by more than `ε`. A change smaller than `ε` is *not* a measurable improvement: it is reported as "no measurable change" and the round is rejected.
3. **NO CUMULATIVE CREEP.** Dips inside the noise band are disclosed (`NOISE-DIP`), never labelled "neutral" or "improved". To stop them compounding across rounds, every round is **also measured directly against R0**: every guarded metric must satisfy `Q_cum ≥ 1 − ε`, and **every primary-metric gain banked by earlier accepted rounds must still read `Q_cum ≥ 1 + ε`** vs R0. Total drift is therefore bounded by `ε`, not by `n × ε`.

### 0.3 Benchmark Protocol (applies to every comparison)

1. **Trials (3 → 5):** run **3 paired trials** (plus 1 discarded warm-up pair). If *any* guarded metric shows `Q < 1 − ε`, or the primary improvement is not sign-consistent, run trials 4 and 5 and evaluate on all 5. **Hard cap: 5 trials.** No 6th trial and no re-rolling until green. R0 (baseline seal), R5 (midpoint), R9 and R10 always run all 5.
2. **Counterbalanced order:** `A/B, B/A, A/B, B/A, A/B` to cancel thermal drift and warm-state bias.
3. **Like-for-like builds:** build each side from its own frozen source snapshot with the same toolchain and the **same build profile — Fat LTO for every gate measurement** (Thin LTO is for developer iteration only, never for a verdict). Capture R0 and each candidate attempt in a separate scratch snapshot before benchmarking. Include all build inputs, including modified and new source files, migrations, and configuration templates; exclude secrets and build output. Record each snapshot's round/attempt ID (e.g. `R7-a2`), location, and content checksum. Retain the snapshots for later comparisons and build in separate scratch directories so the snapshots and working tree stay intact. PGO/BOLT enters only as the item under test in R9. Each side runs **its own** binaries, migrations, and topology-derived PG config (P3/P5/P6 change them) — never an old binary on a new schema.
4. **Identical inputs:** fresh PostgreSQL/Valkey data directory per trial restored from the same deterministic seed snapshot (same row counts, same bloat state); same load-generator RNG seeds; same concurrency ladder (including `C=1`, `C=4`, and saturation); `pg_stat_*` reset before the measured window, never during it (including single-table resets); identical warm-up and window lengths. When the database and generator are on different hosts, verify clock synchronization. Use the recorded database sample window when interpreting sampled counter deltas.
5. **Controlled host:** `performance` governor, no other workloads, frequency/temperature logged per trial, fixed cool-down between trials. A trial is voided and re-run **only** when the harness *automatically* flags an environmental fault (thermal throttling, foreign process > 5% CPU, OOM). Voided trials are logged with the reason; voiding is never discretionary.
6. **Frozen harness:** `pg-bench` workload definitions, sampler, and report code are frozen at the R0 seal. Any harness change invalidates all comparisons — re-seal the baseline with the new harness before the next gate.
7. **Live predecessor:** the predecessor is **re-measured in the same session** as the candidate. Numbers stored in `SCORECARD.md` are informational and are never the comparison basis.
8. **R0 canary (cumulative check):** every trial of the headline workloads (W1, W3, W4) also runs the sealed R0 build as a third arm. At R5, R9, and R10 the canary runs **all** per-trial workloads.
9. **Per-trial workload set:** W1 (`C=1`, `C=4`, saturation sweep up to `C=32`), W2, W3, W4, W5 counters, W6 (60 s idle + 500k reads). **Once per round, after the paired trials pass:** W7 soak, W8 adversarial, W9 fresh-install, W10 safety gate (pass/fail, not paired).

### 0.4 Guarded Metrics (every one is reported per trial; any one can fail the round)

| Class | Metrics (per tier where applicable, at every tested concurrency) | Better |
| :--- | :--- | :---: |
| **Throughput** | W1 peak j/s, W2 j/s, W3 req/s, W4 post/s | ↑ |
| **Latency** | W1 p50 / p99 / p99.9 at `C=1`, `C=4`, `C=32`; W3 p50 / p99; W6 500k `tx.p1` / `search` / `merch` | ↓ |
| **Efficiency (per 1,000 journeys)** | CPU-seconds for `core-rs`, each edge, `postgres`, `valkey-server`, `fake-rails-rs` and host total; `xact_commit`; SQL statements; WAL bytes; FPIs | ↓ |
| **Memory** | Steady/peak RSS per tier (W1 trials; soak RSS slope where run) | ↓ |
| **DB health** | `FOR KEY SHARE` calls, idle SQL/s, dead tuples on hot tables per 1,000 journeys, HOT% | ↓ / ↓ / ↓ / ↑ |
| **Absolute-budget ceilings** (fixed limits, not relative) | SIGKILL crash-recovery WAL-redo time, first-webhook-after-idle latency (`≤ 1.1 s`), daemon RSS (`< 64 MiB`) | ↓ |

- **Why efficiency metrics are guarded:** when PostgreSQL is the bottleneck, Rust-side wins (R7, R8) may not move saturated throughput at all — CPU-seconds per journey is the sensitive indicator. They also stop a throughput gain from hiding a cost shift (e.g. the P5 projector's CPU).
- **Recovery time is a deliberate exception to "relative":** P3 raises `max_wal_size`, which lengthens crash redo by design. Redo time is therefore held to an **absolute ceiling declared in `round-01/batch-plan.md` before any P3 change and never raised afterwards**.
- Metrics with `ε > 10%` (typically p99.9) keep that wider `ε`, are flagged `LOW-RESOLUTION`, and must always be backed by the lower-noise p99 and mean latency at the same concurrency.

### 0.5 Verdicts

| Verdict | Condition | Action |
| :--- | :--- | :--- |
| **ACCEPT** | Gate Rules 1–3 all hold | Record the accepted snapshot in the Gate Verdict Ledger; it becomes the next round's predecessor |
| **REJECT — REGRESSION** | Any guarded metric `Q < 1 − ε` after ≤ 5 trials | Preserve the changes and block the next round (§0.7) |
| **REJECT — NO MEASURABLE GAIN** | No primary metric reaches `1 + max(ε, 1%)`, or the sign is not consistent | Preserve the changes and block the next round (§0.7) |
| **REJECT — CUMULATIVE** | R0 canary shows `Q_cum < 1 − ε` on any guarded metric, or a banked gain has eroded below `1 + ε` | Preserve the changes and block the next round (§0.7) |
| **INVALID** | Rig unqualified, harness fault, or environmental fault | Fix the rig and re-run; does **not** count as an attempt |

### 0.6 Special Cases

- **R0 (baseline seal + rig qualification):** no improvement is required. R0 runs the **A/A control** — 5 interleaved pairs of the *identical* R0 build — to measure `ε` for every guarded metric. **The rig is qualified only if `ε ≤ 2%` for W1, W3, and W4 headline throughput**; otherwise fix host noise (core isolation, background services, governor, thermals) and repeat. R1 may not start until the rig is qualified. `ε`, the harness, and the workload set are then frozen with the immutable 5-trial R0 baseline. (The `0.5%` floor, `2%` qualification limit, and `10%` low-resolution limit are defaults — tune them once at R0, then freeze.)
- **Multi-item rounds (R1: P2+P3, R7: P4+P11, R9: P13+P12):** the round gate applies to the combination, **and** every optional or evidence-gated item (`commit_delay`, `CPUAffinity`, `aws-lc-rs`, `sonic-rs`, HTTP/2 ALPN, UDS, `compio`, `LedgerBatcher`, BOLT) must **additionally** pass Gate Rules 1–2 on its own against the same build without it. An item that does not is **removed from the round** (code deleted, not merely feature-flagged off).
- **Mandatory safety items (P2 streaming / sealed-state / GAP-092 RLS, P6 triggers, P5/P10 correctness machinery): no exemption.** Implement them cost-neutral (e.g. fold the RLS `SET LOCAL` into an existing statement or round trip instead of adding one) or pair them with a demonstrated compensating gain on the *same* metric in the same round. If neither is achievable → STOP (§0.7).
- **R10 (verification-only):** no new optimization code lands. Gate: R10 vs R9 non-regression on every guarded metric (Rule 1) + cumulative check vs R0 (Rule 3) + the **campaign-level proof that R10 vs R0 reads `Q ≥ 1 + ε` on every primary metric pre-registered in R1–R9**. The R10 vs R5 vs R0 executive report remains.
- **PGO/BOLT (R9):** training on W1+W3+W4+W6 inflates gains on exactly those workloads, so the verdict must also be non-regressive on the held-out W2 and the W8 adversarial mix.

### 0.7 On Failure

1. Record the rejected snapshot ID, verdict, and raw data in `perf-gate.md`. Leave the candidate changes uncommitted in the working tree. Keep the last accepted snapshot as the benchmark predecessor and do not start the next round.
2. Diagnose against the predecessor (flamegraph diff, `pg_stat_statements` / `pg_stat_*` diff), fix the candidate in place, and re-run as a **new attempt with a new snapshot and a full fresh trial set**; the pre-registered metrics and thresholds are unchanged. **After 3 failed attempts → STOP**, leave the changes in place, and report to the human.
3. A failed multi-item round may be split into separately gated sub-rounds (e.g. R7a, R7b) in scratch copies, each compared against the last accepted snapshot.
4. **Forbidden:** carrying a regression forward ("a later round will fix it"); lowering the 1% minimum, `ε`, or the trial discipline; dropping or redefining guarded metrics; changing the harness or workload to move a number; running more than 5 trials; cherry-picking trials; re-declaring the primary metric after seeing data.
5. If a mandatory safety item cannot pass the gate → **STOP**, write a blocker report, and wait for the human. The agent never grants itself an exception.

### 0.8 Pre-Registration (anti-metric-shopping)

Before the round's first benchmark, write and retain `round-NN/batch-plan.md` containing: the exact predecessor and initial candidate snapshot IDs; the **primary metric(s)** and expected direction; the minimum improvement (`≥ max(ε, 1%)`); any round-specific extra guarded metrics; the trial plan; and the A/B arms for any optional items (and, in round 1, the absolute ceilings of §0.4). Record the file's SHA-256 in `perf-gate.md` before the first trial. Record retry snapshot IDs in `perf-gate.md` without editing the pre-registration. **Only pre-registered primary metrics can be used to claim an improvement.**

### 0.9 Required Evidence — `round-NN/perf-gate.md` (non-empty, every round) + raw `bench-raw/*.csv`

(1) Pre-registration file SHA-256; (2) host snapshot (kernel, governor, temperatures, frequencies); (3) per-trial raw values for predecessor, candidate and R0 canary; (4) per-metric `Q`, `ε`, sign counts, and verdict; (5) primary-metric proof; (6) every `NOISE-DIP` and `LOW-RESOLUTION` flag; (7) cumulative table vs R0 including banked gains; (8) voided-trial log; (9) final verdict and source snapshot IDs, locations, and checksums.

## 1. Current State, v1/v2 Audit & Exact Commit Accounting

### 1.1 Measured Baseline Trajectory (Campaign 1 R0 → Campaign 2 R10 `fat`-LTO)

| Metric | v1 R0 Baseline | v1 R10 (`fat`) | v2 R10 (`fat`) | Observed Limiting Wall |
| :--- | ---: | ---: | ---: | :--- |
| **W1 `checkout-e2e` Peak** | 173.58 j/s (7 errs) | 1,334.20 j/s @ C=32 | **1,352.70 j/s @ C=32** (0 err) | Host CPU 88–90%: PG ~740–780% + `core-rs` ~318% |
| **W1 p50 / p99 / p99.9** | 356.7 / 566.1 / — ms | 23.5 / 33.1 / — ms | **23.0 / 33.2 / 151.7 ms** | Write amplification + ~7.7 read RTTs + hybrid CPU jitter |
| **W2 Co-Located Full Stack** | — | — | **1,388.65 j/s @ C=32** | Co-located stack saturates host CPU |
| **W3 `checkout-page` Read** | 5,189/s (errs) | 37,736/s @ C=32 | **33,767/s @ C=16** (0 err) | Limiter-bound @ C=32; metrics false sharing |
| **W4 Direct Ledger (`S1`)** | unmeasured | 11,272 post/s @ 16 | **11,842 post/s @ 32** | 5 SQL RTTs/posting + sync `rm_ledger_daily_balances` |
| **W5 `payment_attempts` HOT%** | 0.00% | 0.00% (31 idx) | **0.00% (29–30 idx)** | 306.7s PG CPU (48% of total); 116 idx writes/tx |
| **W5 `FOR KEY SHARE` Locks** | unmeasured | unmeasured | **4,768,823 calls (51.3s)** | 11 FKs on `payment_attempts` → MultiXact SLRU |
| **W5 `xact_commit`/s & WAL** | — | — | **15,920/s & 83.1 MB/s** | 1.79M FPIs (`36.58 GB` WAL); `wal_compression=off` |
| **W6 500k `tx.p1` / `search` / `merch`** | — | — | **12.6 / 90.5 / 2.6 ms** | Rare-term search tail ~175ms on non-attempt tables |
| **W6 60s Idle Worker Tax** | — | — | **51.52 SQL/s** (0.50% CPU) | Polling workers without tiered adaptive backoff |
| **W8 Adversarial + R9 Soak** | — | 90s soak PASS | **15m soak PASS, 0×500, 0 panics** | Flat RSS (`core` 72→128 MB); SIGKILL D1–D5 OK |

### 1.2 What v1 & v2 Implemented vs. What Was Skipped / Deferred (and Why)

| Area | Implemented in v1 & v2 | Skipped / Deferred (with Exact v2 Rationale) | v3.2 Action |
| :--- | :--- | :--- | :--- |
| **`payment_attempts` Indexes & HOT%** | `fillfactor=80`, autovacuum, dropped 3 unused/duplicate indexes, `gin_pending_list_limit=16384`, 6→4 writes/tx (`start_initiating`, `finalize_success_with_patch`). | **29 indexes remain; `HOT%` = `0.00%`** (v2 R4: *"remaining 30 indexes have live callers"*). 148 MB GIN + 341 MB covering indexes sit on the hot OLTP table. | Run R0 1-hour ceiling test first; then vertical split + CQRS sidecar (**P5**). |
| **Foreign Keys & Triggers** | Partition-pruned `pgw_check_journal_entry_balanced` (37× faster), deduped per-entry balance check, plane-fence trigger fast-path on unchanged `env`. | **11 FKs on `payment_attempts`** untouched (`4.77M FOR KEY SHARE` on `merchants` = `51.3s`). | R0 ceiling test → PG 18 SLRU tuning (**P3**) + selective FK removal with `BEFORE DELETE/UPDATE/TRUNCATE` guards, orphan scan & backup/restore drill (**P6**). Keep plane-fence trigger as-is (~0.18% CPU; avoids per-env DDL drift). |
| **Checkout DB Round-Trips** | Dropped duplicate replay pre-check (`skip_replay_precheck`), folded `seal_trusted_success`, merged link-create `LEFT JOIN`, cached metadata/widgets/redirects. | **`LOAD_ATTEMPT_SQL` still runs 3×/tx (`38.9s`)**; `load_created_attempt` (`RETURNING`), confirm pre-check+claim merge, and link lock+slot merge deferred in v2 R4→R6. | Merge read RTTs via PostgreSQL 18 `RETURNING OLD/NEW` + replica-gated LSN; measure RTT drop at `C=1..4` (**P7**). |
| **Logs & Outbox** | Async `UNNEST` batching for `attempt_step_logs` & `gateway_wire_logs`; `OutboxRelayWorker` skip-`EXISTS` + partial index + `UNNEST` `merchant_events`. | Diagnostic logs still write to the **primary financial DB** (`42.1s`); `outbox_events` still does non-HOT `UPDATE processed_at` (`36k` dead tuples); idle poll `51.5 SQL/s`. | Route logs to `PoolKind::Log` (`COPY BINARY`); outbox `DELETE ... RETURNING` + **tiered adaptive backoff** (`<=1s` outbox, `5–30s` housekeeping; NO `LISTEN/NOTIFY`!) (**P8**). |
| **Ledger (`pg-ledger`)** | Widened shards (`64/128`) + fixed fresh-install defaults, folded `rm_ledger_daily_balances` in Rust, dropped `to_regclass`, cached fallback `gl_accounts`. | Still 4–5 sequential SQL RTTs/posting, sync `rm_ledger_daily_balances` (`22.6s`), `serde_json::Value` tree in `canonical_template_hash`, 3 `HashMap`s/posting. Peaked at `11.8k` vs `15k` target. | Single-RTT `pgw_post_journal_entry`, zero-alloc hash & `SmallVec`, audited async daily RM, opt-in `LedgerBatcher` (**P9**). |
| **Rust Core, Auth & Edges** | O(1)/radix route dispatch, async stdout logger, `Arc<Vec<FlowStep>>`, velocity `UNION ALL`, template borrow, `Arc` AML stats, Vault HKDF/AES cache, MFA cache. | **Deferred in v2 R3/R6/R7/R8:** positional `FromRow`, single JWT-header parse + pre-decoded Ed25519 keys, compiled flow IR, typed `Serialize`, edge body copies, shared edge limiter, GAP-092 RLS, sealed-state `unwrap_or("{}")`. | Close safety items first (**P2**), then zero-risk Rust wins (**P4**), compiled flow IR (**P10**), flamegraph-gated crypto/JSON (**P11**), PGO/BOLT (**P12**). |
| **Backup & Object Daemons** | WAL `zstd -3 -T1`, mirror temp cleanup, drill prealloc cap, `stat` fail-closed. | **Deferred in v2 R7/R8:** multi-GB streaming for backup envelope & object-daemon, failed-backup staging sweep, torn-catalog recovery, WAL duplicate-hash cache. | Close all streaming & crash-recovery hazards first (**P2**). |

### 1.3 Exact Commit-by-Commit Accounting (`11.77` `xact_commit`s per W1 Journey)

In PostgreSQL, `pg_stat_database.xact_commit` counts **both** explicit write transactions (which acquire an XID and trigger a WAL `fsync` under `synchronous_commit = on`) **and** standalone autocommit `SELECT` statements (which do **not** flush WAL, but still consume a full network RTT and transaction snapshot). Counting directly from `round-10/w5-profile.txt` (`153,884` journeys) and `initiate_writes.rs` / `confirm_writes.rs`:

| # | Transaction / Statement in W1 Journey | Type | WAL `fsync`? | Calls in W1 | Reducible? & Which Item Eliminates It |
| :--- | :--- | :--- | :---: | ---: | :--- |
| **W1** | `run_guard_transaction` (`attempt_groups` + `payment_links` slot + `INSERT payment_attempts` + `INSERT outbox_events`) | Write Tx | **YES** | 153,884 | **Irreducible** (must commit before calling external rail HTTP `initiate`) |
| **W2** | `initiate` persist (`UPDATE payment_attempts` + `INSERT payment_attempt_details`) | Write Tx | **YES** | 153,884 | **Irreducible** (commits rail `initiate` response before returning `201` to payer) |
| **W3** | `confirm` claim (`UPDATE payment_attempts SET status='AUTHORIZING', point_of_no_return=...`) | Write Tx | **YES** | 153,701 | **Irreducible** (must durably record `point_of_no_return` before calling external rail HTTP `confirm`) |
| **W4** | `confirm` finalize (`UPDATE payment_attempts SUCCEEDED` + `pg-ledger` + `UPDATE payment_links` + `INSERT outbox_events`) | Write Tx | **YES** | 153,701 | **Irreducible** (atomic money movement + attempt finalization) |
| **W5** | Amortized async batch writes (`attempt_step_logs`, `gateway_wire_logs`, `OutboxRelayWorker` → `merchant_events`) | Write Tx (batched) | **YES** (amortized) | ~5,181 (~0.03/j) | **Offloaded to `_log` DB** (**P8**) |
| **R1** | `load_initiate_link` (`SELECT pl.* FROM payment_links`) | Autocommit Read | No | 153,884 | Cached for `infinite_use=true` / merged into guard read for finite links (**P7**) |
| **R2** | `find_attempt_by_idempotency` (`SELECT pa.* LEFT JOIN payment_attempt_details`) | Autocommit Read | No | 153,884 | Kept (fast unique-index miss on new key, `0.02 ms`) or folded into guard |
| **R3** | `flushed_lsn` after initiate (`SELECT pg_current_wal_flush_lsn()`) | Autocommit Read | No | 153,884 | **Eliminated** when `has_replicas() == false`, or returned inline in `RETURNING` (**P7**) |
| **R4** | `load_created_attempt` (`LOAD_ATTEMPT_SQL` #1) | Autocommit Read | No | 154,294 | **Eliminated** via `insert_attempt ... RETURNING` (**P7**) |
| **R5** | `load_attempt_with_link_commerce` (`LOAD_ATTEMPT_SQL` #2) | Autocommit Read | No | 153,701 | **Eliminated** by merging into `confirm` claim `UPDATE ... RETURNING OLD/NEW` (**P7**) |
| **R6** | `FlowStore::load_attempt` inside engine (`LOAD_ATTEMPT_SQL` #3) | Autocommit Read | No | 153,701 | **Eliminated** by passing the claimed `Attempt` from **R5/W3** directly (**P7**) |
| **R7** | `flushed_lsn` after confirm (`SELECT pg_current_wal_flush_lsn()`) | Autocommit Read | No | 153,701 | **Eliminated** when `has_replicas() == false`, or returned inline in `RETURNING` (**P7**) |
| **R8** | Misc (`checkout-page` / `visible_rails` / background) | Autocommit Read | No | ~120k (~0.8/j) | Already cached in memory |

**Summary:** Each payment has **4 irreducible WAL-flushing write commits** (separated by the two external rail HTTP calls) plus **~7.74 autocommit read transactions** (`11.77` total `xact_commit`/journey). **P7** eliminates ~5–6 of the 7.74 read RTTs, while **P3** (`max_wal_size`, `wal_compression=lz4`) and **P5** (HOT updates) shrink the WAL/FPI cost of the 4 write commits.

## 2. Deep Rust Backend Anatomy (Code-Verified Findings)

1. **Concurrency Model & False Sharing:**
   - `ntex 4.11.1` runs a thread-per-core single-threaded Tokio executor per worker (`bins/core-rs/src/main.rs:505`), enabling zero-lock `thread_local!` scratch buffers inside request handlers.
   - **`crates/pg-http/src/metrics.rs:178-265`:** Global `AtomicU64` counters (`requests_total`, `responses_2xx..5xx`, `sum_us`, `buckets`) share adjacent 64-byte cache lines, causing MESI cache-line ping-pong across 16 threads under `W3`.
   - **`bins/core-rs/src/routes/checkout/initiate_writes.rs:1095-1195`:** Route metadata caches use unsharded `std::sync::RwLock<HashMap<...>>`, causing shared reader-counter contention across cores.
   - **`crates/pg-http/src/rate_limit.rs:34`:** `DashMap<String, Window>` uses default SipHash (and requires strict discipline never to hold shard guards across `.await`).
2. **Memory & Allocation Churn:**
   - Global allocator **`mimalloc 0.1.52`** is already proven optimal in `tools/allocator-bench` (keep it).
   - **`bins/checkout-edge/src/core.rs:610-655`:** `ReqwestTransport::read_body` allocates `Vec::new()` (no `with_capacity`), copies chunks out of `bytes_stream()`, and `send_raw` parses + `.clone()`s a `HeaderMap` even on non-retried requests.
   - **`crates/pg-ledger/src/poster.rs:146-167, 258-265`:** `canonical_template_hash` builds a full `serde_json::Value` tree + `String` per posting; `post_entry` allocates 3 `HashMap`s per 5-line entry.
   - **`crates/pg-flow-engine/src/{step,selector,transform}.rs`:** Re-parses JSON templates, selectors, and regexes at runtime per payment step.
3. **Database Access (`pg-db` / `sqlx 0.9.1`):**
   - `DEFAULT_STATEMENT_CACHE = 256` (`crates/pg-db/src/pool.rs:35`) is undersized for 653 routes + 29 workers, causing silent prepared-statement evictions.
   - Hot decoders (`AttemptRow`, `LinkRow`, `MerchantRow`, 54 sites in `pg-guard`) use string-keyed `row.try_get("col_name")`.
4. **Crypto & Serialization:**
   - `RustCrypto` (`aes-gcm 0.11`, `sha2 0.11`) **already uses runtime `cpuid` detection for AES-NI, PCLMULQDQ, and SHA-NI on x86_64** — therefore switching to `aws-lc-rs` MUST be gated on R0 `perf` flamegraphs proving crypto exceeds 3–5% of `core-rs` CPU.
   - `serde_json/preserve_order` is enabled workspace-wide (`Cargo.toml:75`); removing it globally risks key-order drift in re-serialized webhooks/canonical JSON (I8), so any removal must be audited per crate first.
5. **Build & Observability:**
   - `core-rs` is a `74.3 MB` release binary built with `lto = "fat"`, `codegen-units = 1`, **without PGO or BOLT**.
   - `bins/pg-bench/src/sampler.rs` / `report.rs` reports `0.000` for `core_cpu_pct`, `edges_cpu_pct`, and `fake_rails_cpu_pct` in local runs (`round-10/w1/resources.csv`).

## 3. Non-Negotiable Safety Constitution (Invariants I1–I10)

| # | Invariant | Mandatory Verification Gate |
| :--- | :--- | :--- |
| **I1** | **PostgreSQL 18 only (`core-rs`):** Single checksummed forward-clean migration set (`db/migrations.sha256`), identical DDL across Live & Sandbox, strict SQL-object fingerprinting. | `core-rs migrate lint`, `core-rs schema check-sql-objects --strict`, `cargo test -p core-rs --test migrate_pg` |
| **I2** | **Exact money arithmetic:** `rust_decimal::Decimal` / `NUMERIC(18,4)` only; zero `f32`/`f64` in money, fee, ledger, or settlement paths. | `cargo clippy --workspace --all-targets -- -D warnings`, golden vectors (`money-decimal`) |
| **I3** | **Double-entry ledger & shard invariants (D1–D5):** Balanced `Σdebit = Σcredit`, gapless per-shard sequences, idempotent replay + payload-hash check, shard parity, atomic ledger + finalize + outbox, canonical lock order. | `cargo test -p pg-ledger`, `pg-bench ledger` D1–D5, W8 64-way double-confirm & `SIGKILL` drill |
| **I4** | **Honest financial durability:** Main OLTP/ledger DB MUST keep `synchronous_commit = on`, `fsync = on`, and `full_page_writes = on` at all times. Async commit is strictly forbidden on `pools.main` and permitted ONLY on the isolated diagnostic `_log` DB (`pools.log`). | `SHOW synchronous_commit; SHOW fsync; SHOW full_page_writes;` recorded in every `round-report.md` |
| **I5** | **Referential, security & tenant boundaries:** Dropping any hot-path dimension FK requires: (a) `BEFORE DELETE`, `BEFORE UPDATE OF id`, AND `BEFORE TRUNCATE` triggers on the parent, (b) explicit insert-time existence validation in all writers/backfills, (c) automated W10 orphan-FK scan (`0` orphans), and (d) passing the live backup/restore drill. Authorities, maker ≠ checker, mTLS CN/SAN, and RLS stay server-side in `core-rs`. | `core-rs routes check`, W10 negative `DELETE`/`UPDATE`/`TRUNCATE` & orphan-FK scan, backup/restore drill, W8 cross-tenant probe |
| **I6** | **No secrets/PII/PAN leaks:** `400 PAN_NOT_ACCEPTED`; zero secrets/ciphertext/AML-confidential data in logs or caches. | Redaction & golden vector tests |
| **I7** | **Zero panics & `#![forbid(unsafe_code)]`:** Zero `unwrap()`/`expect()`/`panic!()` in runtime paths; `#![forbid(unsafe_code)]` preserved in all workspace crates. | `cargo clippy --workspace --all-targets -- -D warnings`, zero `panicked` lines in service logs |
| **I8** | **Wire & golden-vector compatibility:** Error envelopes, Vault v1/v2, `pgos1`, PGBKv2, webhooks, sessions, and released report transcripts stay byte-compatible. | `sha256sum -c tests/golden-vectors/MANIFEST.sha256` |
| **I9** | **Canonical docs, cache contract & Fake Rails SQLite dev-parity:** `project-design` stays in sync; default `pgctl local up` keeps `fake-rails-rs` SQLite-backed; every cache enforces `MAX_ENTRIES`, TTL/invalidation, poison recovery, and single-use bypass. | `bun scripts/project-design/build.ts --check`, `git diff --check`, W9 fresh-install + dev-parity |
| **I10** | **CQRS projection freshness & crash-recovery contract:** Every sidecar/async read model (`payment_attempts_read`, `rm_ledger_daily_balances`) MUST be 100% rebuildable from authoritative OLTP tables, survive `SIGKILL` with zero lost rows, and pass deterministic parity checks (plus duplicate-`ledger_entry_id` scan if that index is dropped). | W10 post-`SIGKILL` catch-up & full-rebuild parity gate |

## 4. Prioritized Optimization Plan (Safe Wins First → Structural → Gated / Unconventional)

> **Important Note on Stacked Estimates:** P5, P6, and P7 all relieve CPU on `payment_attempts`; their individual PG CPU savings **overlap** and do not sum linearly. The *magnitudes* of gains in the roadmap are **hypotheses** (never required targets), whereas the *sign and measurability* of each round's improvement, and the absence of any regression, are **hard exit gates** (§0). **R0's 1-hour scratch-DB ceiling experiments** establish the real upper bound before multi-day implementation begins.

### Tier 1 — Immediate Zero-Risk Safety, Measurement & Low-Effort Wins

#### P1 — Fix `pg-bench` Per-Tier CPU Attribution, Flamegraphs & R0 Ceiling Experiments
- **Expected Gain:** Accurate attribution + empirical upper-bound proof before multi-day refactors + a qualified, noise-characterised A/B gate harness | **Risk:** None | **Effort:** Low–Medium (1–1.5 days)
- **Location:** `bins/pg-bench/src/{sampler.rs,report.rs}`
- **Implementation Steps:**
  1. Fix `/proc/<pid>/comm` + `cmdline` matching in `sampler.rs`/`report.rs` so `core-rs`, `*-edge`, `postgres`, `valkey-server`, and `fake-rails-rs` report accurate per-tier CPU% and RSS.
  2. Extend W5 to capture `pg_stat_slru`, `pg_stat_wal`, `pg_stat_checkpointer` (`num_timed` vs `num_requested`), and `HOT%` across all hot tables. Add a low-concurrency `C=1,4` RTT probe to W1 so per-request RTT savings are measured separately from closed-loop saturation.
  3. Capture 15-second `perf record -F 999 -g --call-graph dwarf` (or `samply`) flamegraphs of `core-rs` and `postgres` during W1 `C=32` at R0, R5, and R10.
  4. **Run 2 Cheap 1-Hour Ceiling Experiments on a Scratch DB (Disposed After R0):**
     - *Ceiling A (Index/HOT ceiling):* Drop the 23 non-core indexes on `payment_attempts` on a scratch DB and run 3× W1 median → measures the exact upper bound of **P5** before writing any CQRS code.
     - *Ceiling B (FK/MultiXact ceiling):* Drop the 8 dimension FKs on `payment_attempts` on a scratch DB and run 3× W1 median → measures the exact upper bound of **P6**.
   5. **Build the paired A/B gate harness & qualify the rig (§0):** add `pg-bench compare --predecessor <snapshot-path> --candidate <snapshot-path> --trials 3..5` (or an equivalent script around `pg-bench`) that provisions each side from its own snapshot (own binaries, own migrations, own PG config, fresh data dir from the same deterministic seed), runs counterbalanced ABBA trials with a discarded warm-up, optionally adds the R0 canary arm, and emits `perf-gate.md` + `bench-raw/*.csv` (per-trial raw values, paired ratios `Q`, noise floor `ε`, verdicts). Run the **A/A control** (5 interleaved pairs of the identical R0 build) to measure `ε` per metric and prove the rig can resolve a `<= 2%` difference on W1/W3/W4 headline throughput.
- **Validation:** `resources.csv` tier CPUs sum to host busy CPU; Ceiling A & B medians recorded in `round-00/round-report.md`; **the A/A control qualifies the rig (`ε <= 2%` on W1/W3/W4 headline throughput) and the per-metric `ε` values are frozen in `round-00/perf-gate.md`.**

#### P2 — Close Remaining v2 Safety & Memory-Bound Hazards (Streaming Daemons, Sealed-State, GAP-092 RLS)
- **Expected Gain:** Eliminates multi-GB OOM & crash-window hazards; adds DB-enforced tenant RLS | **Risk:** Low | **Effort:** Medium (2–3 days)
- **Location:** `bins/backup-daemon-rs/src/**`, `bins/object-storage-daemon-rs/src/**`, `crates/pg-flow-engine/src/engine.rs`, `crates/pg-db/src/rls.rs`
- **Implementation Steps:**
  1. Stream `pgos1` chunk crypto and PGBKv2 backup envelopes through fixed 64 KiB–1 MiB buffers; add bounded WAL duplicate-hash cache, failed-backup staging sweep, and torn-catalog recovery.
  2. Replace `serde_json::to_string(...).unwrap_or_else(|_| "{}")` on sealed flow state with a typed `StoreError` + unit test.
  3. Wire request-scoped `SET LOCAL app.current_merchant_id = ...` (`pg-db/src/rls.rs`) for merchant-channel transactions (`GAP-092`) as defense-in-depth alongside handler filters.
- **Validation:** Multi-GB streaming test asserting daemon RSS `< 64 MiB`; live backup/restore drill (`pgbkv2` + `pgos1` golden parity); W8 cross-tenant probe with RLS active.

#### P3 — Topology-Derived PostgreSQL 18.6 Tuning (`max_wal_size`, WAL LZ4, SLRU Buffers, Optional Pinning A/B)
- **Expected Gain:** **-40–65% WAL volume & FPIs**, **+8–15% insert throughput** | **Risk:** Very Low | **Effort:** Low (0.5–1 day)
- **Location:** `crates/pg-deploy-plan/src/resources.rs`, `bins/pgctl/src/commands_local.rs`
- **Implementation Steps:**
  1. **Checkpoint & `max_wal_size` FPI Reduction (`full_page_writes = on`):** Under sustained `83 MB/s` load, a `16 GB` `max_wal_size` fills in ~3 minutes (longer with `lz4`), so **`max_wal_size`** — not `checkpoint_timeout` — is the primary knob that prevents size-triggered checkpoints and cuts FPIs ([PostgreSQL WAL Configuration Docs](https://www.postgresql.org/docs/current/runtime-config-wal.html)). Scale `max_wal_size` dynamically with disk/RAM (e.g., `8GB` on 16 GiB servers, `16GB` on 31 GiB hosts), set `checkpoint_timeout = '15min'` (or `'30min'`), and keep `checkpoint_completion_target = 0.9`. Monitor `num_requested` vs `num_timed` in `pg_stat_checkpointer` and **record crash-recovery WAL redo time during the R9 `SIGKILL` drill** (larger `max_wal_size` lengthens redo time).
  2. **`wal_compression = 'lz4'`:** Losslessly compresses remaining FPIs in WAL ([PostgreSQL WAL Configuration Docs](https://www.postgresql.org/docs/current/runtime-config-wal.html)).
  3. **Topology-Derived PG 18 SLRU & Memory Sizing:** Compute `shared_buffers`, `work_mem`, `huge_pages = try`, `multixact_offset_buffers` (`128–256`), and `multixact_member_buffers` (`512–1024`) from detected RAM/CPU in `resources.rs` rather than hardcoding dev-box constants ([Percona PG 18 SLRU & HugePages](https://www.percona.com/blog/pre-calculating-hugepages-for-postgresql/)). Auto-select `io_method = 'io_uring'` on bare-metal Linux kernels (`worker` fallback in restricted sandboxes).
  4. **A/B Test `commit_delay` (`10–30 µs`, `commit_siblings = 5`) & `CPUAffinity`:** Inspect `lscpu -e` first so `postgres` is NEVER accidentally pinned to only 4 physical cores (8 SMT siblings) when it currently consumes 7.4–7.8 logical CPUs. Keep pinning and `commit_delay` **only** if each independently passes the §0 Performance Gate against the same build without it (W1 throughput and p99/p99.9 improve, zero guarded-metric regression).
- **Validation:** 3-run median W1/W4/W5 comparing `wal_fpi`, `WAL MB/s`, `pg_stat_checkpointer` (`num_requested` vs `num_timed`), `pg_stat_slru`, `p99`/`p99.9`, and `SHOW synchronous_commit; SHOW fsync; SHOW full_page_writes;`.

#### P4 — Zero-Risk Rust Micro-Architecture Wins (`CachePadded` Metrics, `ArcSwap`, Statement Cache 1024, Edge Zero-Copy, Ed25519 Cache)
- **Expected Gain:** **-10–15% `core-rs` & edge CPU**, **+15–25% `W3 checkout-page`** | **Risk:** Very Low | **Effort:** Low–Medium (1–2 days)
- **Location:** `crates/pg-http/src/{metrics.rs,rate_limit.rs}`, `bins/core-rs/src/routes/checkout/initiate_writes.rs`, `crates/pg-db/src/pool.rs`, `bins/*-edge/src/{core,client,upstream}.rs`, `crates/pg-domain-auth/src/**`
- **Implementation Steps:**
  1. Wrap hot `AtomicU64` counters in `pg-http/src/metrics.rs` with `crossbeam_utils::CachePadded` (or per-ntex-worker thread-local counters summed on `/metrics` scrape).
  2. Replace unsharded `std::sync::RwLock<HashMap>` in `initiate_writes.rs:1095-1195` with `arc_swap::ArcSwap` ([arc_swap docs](https://docs.rs/arc-swap/latest/arc_swap/docs/performance/index.html)).
  3. Raise `DEFAULT_STATEMENT_CACHE` from `256` → `1024` in `pg-db/src/pool.rs:35` (direct-PG mode; keep `0` for PgBouncer transaction pooling).
  4. Fix `checkout-edge/src/core.rs:610-655`: pre-size `Vec::with_capacity(content_length)` (or zero-copy `response.bytes().await` fast path), stop cloning `HeaderMap` on first non-retry send, and use `ahash` in `pg-http/src/rate_limit.rs`.
  5. Land v2 R3 deferred **single JWT-header parse + pre-decoded Ed25519 `VerifyingKey`s** and positional `row.try_get(idx)` on hot decoders with compile-time column-order unit tests.
- **Validation:** Full workspace tests + 3-run median W1/W3 comparing `core-rs` & `edges` CPU% in `resources.csv`.

---

### Tier 2 — High-Impact Structural & Database Breakthroughs (One High-Risk Item Per Round!)

#### P5 — `payment_attempts` Vertical Hot/Cold Split + `payment_attempt_live` + CQRS Search Sidecar
- **Expected Gain:** **Hypothesis: +35–65% net W1** (verified by R0 Ceiling A minus projector cost), `HOT%` **`0.00% → ~66.7%`** (2 of 3 updates; or `~95%+` only if `payment_attempts_ledger_entry_id_key` is explicitly dropped) | **Risk:** Medium | **Effort:** High (4–5 days)
- **Location:** `backend-rs/db/migrations/**`, `crates/pg-guard/src/pipeline.rs`, `crates/pg-flow-engine/src/adapters/store.rs`, `crates/pg-workers/src/{poll,expiry}.rs`, `crates/pg-search/src/**`, `bins/core-rs/src/routes/{admin*,merchant}/**`
- **Explicit Invariant Accounting (v3.2 Correction):**
  - **HOT% & `ledger_entry_id` Bijection:** Out of 3 `UPDATE`s on `payment_attempts`, `initiate` persist and `confirm` claim touch 0 indexed columns (**HOT**, ~66.7%). `finalize` mutates `ledger_entry_id` (`NULL → UUID`). Note that `journal_entries UNIQUE (ref_type, ref_id)` guarantees *at most one entry per attempt*, whereas `payment_attempts_ledger_entry_id_key` guarantees the inverse (*no two attempts share one entry*). **Default recommendation:** keep `payment_attempts_ledger_entry_id_key` (~66.7% HOT, zero invariant trade-off). Only drop it as an explicit decision paired with `SELECT ledger_entry_id FROM payment_attempts WHERE ledger_entry_id IS NOT NULL GROUP BY 1 HAVING count(*) > 1` in `W10` and `consistency_audit`.
  - **Net Projector Cost:** The CQRS projector still maintains the GIN and covering indexes on `payment_attempts_read` on the same PG host; net savings come from coalescing 4 lifecycle writes into **1 batched `UPSERT`** (~75% fewer GIN/covering writes) off the synchronous checkout critical path.
- **Trade-Off (Explicit & Justified):** Admin/Merchant list & global search reads become eventually consistent by `50–100 ms` (or union `payment_attempt_live` for zero-lag active views), while **all money, checkout, idempotency, guard, and webhook paths remain 100% strictly ACID on `payment_attempts`**.
- **Implementation Steps:**
  1. Prune `payment_attempts` to ≤6 immutable/unique OLTP indexes (`pkey`, `(link_id, idempotency_key)`, `reference`, `ledger_entry_id WHERE ledger_entry_id IS NOT NULL`, `BRIN(created_at)`).
  2. Create tiny active-only `payment_attempt_live` (`fillfactor=70`), inserted in `run_guard` and `DELETE`d atomically in terminal finalize; point poll/expiry workers to it.
  3. Create `payment_attempts_read` owning the GIN trigram and Admin/Merchant/AML covering indexes, fed every `50–100 ms` by a watermarked micro-batch projector (`INSERT ... ON CONFLICT DO UPDATE`), plus `core-rs projections rebuild-attempts` CLI.
- **Validation:** W5 `HOT% >= 65%`; W6 500k `admin.tx.p1 <= 15 ms` & `search <= 90 ms`; **W10 post-`SIGKILL` catch-up + rebuild parity (`0` missing/drifted rows, `0` duplicate `ledger_entry_id`)**.

#### P6 — Selective Dimension-FK Pruning with Full Immutability, Orphan Scan & Backup/Restore Verification
- **Expected Gain:** **Verified by R0 Ceiling B** (hypothesis: +5–10% W1, `-35–45 s` PG CPU) | **Risk:** Medium | **Effort:** Medium (1–2 days)
- **Location:** `backend-rs/db/migrations/**`, `crates/pg-guard/src/pipeline.rs`, `backend-rs/db/sql-only-objects.allowlist.json`
- **Hardened Safety Design:**
  1. **Only drop FKs proven hot** by `pg_stat_statements` + R0 Ceiling B (e.g., `payment_attempts → merchants`, `applications`, `rails`, `rail_routes`, `gateway_versions`, `commission_profiles`, `credential_sets`). Keep FKs on low-contention/lifecycle parents (`payment_links`, `journal_entries`, `attempt_groups`).
  2. **Three-Way Parent Protection:** Add `BEFORE DELETE`, `BEFORE UPDATE OF id`, **AND `BEFORE TRUNCATE FOR EACH STATEMENT`** triggers on every protected dimension table.
  3. **Insert-Time Integrity:** Enforce explicit existence validation inside `run_guard` AND add a shared `validate_attempt_dimensions()` guard called by any admin/backfill/seeder insert path.
  4. **Continuous W10 Orphan-FK Scan + Backup/Restore Drill:** Run an automated orphan-FK scan across all pruned FKs in `W10` and `consistency_audit` (`0` orphans), AND **run the live backup/restore drill right after P6** to verify `pg_restore` / seeders using `TRUNCATE` or `session_replication_role = replica` succeed cleanly with `0` orphans.
- **Validation:** W5 `FOR KEY SHARE` calls drop `>90%`; W10 negative `DELETE`/`UPDATE id`/`TRUNCATE` tests fail with `P0001`; orphan scan returns `0`; live backup/restore drill passes.

#### P7 — Eliminate ~5–6 Autocommit Read RTTs via PostgreSQL 18 `RETURNING OLD/NEW`
- **Expected Gain:** **+6–10% saturated W1 throughput** (consistent with `-40–50 s` out of `~640 s` PG CPU under Little's Law `p50 ≈ C/X`) AND **measurable per-request RTT drop at low fixed concurrency (`C=1..4`)**; cuts `xact_commit`/journey from `11.8 → ~5–6` | **Risk:** Low–Medium | **Effort:** Medium (2–3 days)
- **Location:** `crates/pg-guard/src/pipeline.rs`, `bins/core-rs/src/routes/checkout/{initiate_writes,confirm_writes}.rs`, `crates/pg-flow-engine/src/adapters/store.rs`
- **Scope Note (v3.2 Correction):** The `system_execution_plane` row trigger (`1.13 s`, ~0.18% of PG CPU) is **kept as-is** — replacing it with per-environment `CHECK (env = 'LIVE'/'SANDBOX')` DDL would diverge Live vs Sandbox schemas and fight the single checksummed migration set (`I1`) for negligible gain.
- **Implementation Steps:**
  1. Return created attempt fields via `insert_attempt ... RETURNING` (eliminates `load_created_attempt`, `-9.3 s`).
  2. Use **PostgreSQL 18 `RETURNING OLD.status, OLD.customer_fields_masked, NEW.*`** ([PostgreSQL 18.0 Release Notes](https://www.postgresql.org/docs/release/18.0/)) to merge `load_attempt_with_link_commerce` + `claim_authorizing` into **1 single atomic `UPDATE`**, and pass the returned `Attempt` directly into the engine (eliminates `LOAD_ATTEMPT_SQL` #2 & #3, `-29.6 s`).
  3. Skip `SELECT ... FOR UPDATE` on `payment_links` when `infinite_use = true`; for finite links, collapse lock + slot increment into a single conditional `UPDATE ... RETURNING OLD.*, NEW.*`.
  4. Skip standalone `SELECT pg_current_wal_flush_lsn()` when `state.pools.has_replicas() == false` (or return `pg_current_wal_lsn()::text` inline inside `RETURNING`).
- **Validation:** W1 low-concurrency (`C=1,4`) per-request p50 drops measurably; W1 `xact_commit`/journey drops from `11.8 → ~5–6`; W8 64-way single-use race stays `{201: 1, 409: 63}`, `0×500`.

#### P8 — Offload Diagnostic Logs to `PoolKind::Log` (`COPY BINARY`) + Zero-Bloat Outbox & Tiered Adaptive Backoff
- **Expected Gain:** **-42 s primary PG CPU**, near-zero outbox dead tuples, **idle SQL `51.5 → < 10/s`** with **<= 1 s webhook wake latency** and **zero hot-path lock risk** | **Risk:** Low | **Effort:** Medium (2 days)
- **Location:** `crates/pg-flow-engine/src/adapters/store.rs`, `crates/pg-workers/src/outbox.rs`, `bins/core-rs/src/worker_runtime.rs`
- **Hardened Design (v3.2 Correction):**
  - **NO `LISTEN/NOTIFY` on hot commits:** Issuing `NOTIFY` takes PostgreSQL's database-wide global commit lock and serializes concurrent writers ([Recall.ai postmortem](https://www.recall.ai/blog/postgres-listen-notify-does-not-scale), [DBOS scalability analysis](https://www.dbos.dev/blog/postgres-listen-notify-scalability)).
  - **Tiered Per-Worker Idle Backoff Caps:** Cap latency-sensitive `OutboxRelayWorker` / webhook delivery at **`<= 1 s`** (`50 ms` busy → `200 ms` → `500 ms` → `1 s` idle = `1 SQL/s`, avoiding 5-second first-webhook delays), and cap the remaining 28 housekeeping/compliance/monitor workers at **`5–30 s`** idle (`~2–4 SQL/s` combined), keeping total idle load cleanly `< 10 SQL/s`!
- **Trade-Off (Explicit & Justified):** `SET LOCAL synchronous_commit = off` is used **exclusively inside `pools.log`** for non-financial diagnostic wire/step logs (`pools.main` remains strictly `synchronous_commit = on`).
- **Implementation Steps:**
  1. Route `FlowStore`'s async step/wire log flusher to `pools.log` via **`sqlx::PgConnection::copy_in_raw` (`COPY ... FROM STDIN (FORMAT binary)`)** ([SQLx `PgCopyIn` docs](https://docs.rs/sqlx/latest/sqlx/postgres/struct.PgCopyIn.html)) with `250–500 ms` / `1,000`-row batching and graceful `SIGTERM` drain.
  2. Switch `OutboxRelayWorker` from `UPDATE outbox_events SET processed_at = now()` to **`DELETE FROM outbox_events WHERE id = ANY($1)`** inside the relay tx (after durably writing `merchant_events`/webhook deliveries) + tiered adaptive exponential backoff.
- **Validation:** W10 `_log` isolation check (`0` step/wire log writes on `pools.main`); W6 idle SQL `< 10/s`; first-event-after-idle webhook latency `<= 1.1 s`; outbox `n_dead_tup` flat across 30m soak.

#### P9 — Ledger `25,000–45,000+` TPS Breakthrough (`GAP-065`)
- **Expected Gain:** **~2× checkout-embedded ledger speed (`143.8s → ~65s`)**; **W4 `11.8k → 25k–45k+ post/s`** | **Risk:** Medium (money path) | **Effort:** High (3–4 days)
- **Location:** `crates/pg-ledger/src/{poster,projection,accounts}.rs`, `backend-rs/db/migrations/**`
- **Verified Reader Audit:** A full workspace `grep` of `rm_ledger_daily_balances` confirms **zero** settlement, reconciliation, or live balance-check callers read it — it is written solely by `pg-ledger/src/projection.rs` and rebuilt by `cli/ledger.rs` / `synthetic_seed/runner.rs` as an `E-DB-13` reporting read model. Moving it to a `50–100 ms` watermarked async rollup (with `sync_daily_projection: true` opt-in for projection tests) breaks **zero** read-after-write assumptions.
- **Implementation Steps:**
  1. Rewrite `canonical_template_hash` to stream canonical JSON directly into a `Sha256` `io::Write` sink (`0` heap allocs, bit-identical digest) and replace the 3 `HashMap`s in `poster.rs` with `SmallVec<[_; 8]>` linear scans.
  2. Consolidate `INSERT journal_entries`, `UPDATE gl_account_shards`, and `INSERT journal_lines` into **1 single-RTT SQL function `pgw_post_journal_entry(...)`**, cutting shard lock hold time by ~65%.
  3. Move `rm_ledger_daily_balances` to a `50–100 ms` watermarked rollup worker (`-22.6 s` PG CPU + removes hot daily row locks).
  4. Add opt-in Rust micro-batch group-commit `LedgerBatcher` (coalesces up to 32 concurrent postings arriving within `250 µs` into 1 PG tx with pre-folded shard deltas and 1 synchronous `fsync`, falling back cleanly to per-entry isolation on any invalid/conflicting entry).
- **Validation:** `cargo test -p pg-ledger`, W4 D1–D5 at 1..64 posters, W8 64-way double-confirm & `SIGKILL`, W10 daily-balance rebuild parity.

---

### Tier 3 — Deep Rust Engine, Compiler & Flamegraph-Gated / Unconventional Ideas

#### P10 — Compiled Flow Engine IR (`CompiledFlowProgram`)
- **Expected Gain:** **-25–35% `pg-flow-engine` CPU** | **Risk:** Medium | **Effort:** High (3–4 days)
- **Location:** `crates/pg-flow-engine/src/{adapters/provider,engine,step,selector,transform}.rs`
- **Implementation Steps:** Compile each `gateway_version_id` once on cache load into an immutable `Arc<CompiledFlowProgram>`: pre-parsed `Vec<TemplateSegment>`, typed `CompiledPath` enums, pre-compiled `Regex`es, and integer-indexed state slots.
- **Validation:** Byte-for-byte equivalence test against reference interpreter across `tests/golden_transforms.rs` and all 13 seeded Fake Rails flows.

#### P11 — Flamegraph-Gated Typed JSON & Crypto Surgery (Strictly Evidence-Gated!)
- **Expected Gain:** **-10–20% `core-rs` JSON CPU**; crypto gain **only if R0 flamegraph shows crypto > 3–5%** | **Risk:** Low (typed structs) / Medium (`sonic-rs` unsafe, `preserve_order` drift) | **Effort:** Medium (2 days)
- **Location:** `bins/core-rs/src/routes/checkout/**`, `backend-rs/Cargo.toml`, `crates/pg-crypto/src/**`
- **Implementation Steps:**
  1. **Always do:** Replace hot `serde_json::json!({})` response builders in `checkout/{pay,initiate_writes,confirm_writes}.rs` with concrete `#[derive(Serialize)]` structs + thread-local `BytesMut` buffers (100% safe, zero key-order change).
  2. **Gate on R0 flamegraph:** Because RustCrypto `aes-gcm`/`sha2` already use runtime AES-NI/PCLMUL/SHA-NI via `cpuid`, benchmark `aws-lc-rs` ([AWS Open Source](https://aws.amazon.com/blogs/opensource/introducing-aws-libcrypto-for-rust-an-open-source-cryptographic-library-for-rust/)) **only if** crypto exceeds 3–5% of `core-rs` CPU. Keep `sonic-rs` disabled unless JSON parsing itself exceeds 10% CPU (avoids adding an unsafe-heavy crate to the payments path). Do **not** remove `serde_json/preserve_order` globally without auditing every webhook/canonical serializer against I8.
- **Validation:** Golden vectors `MANIFEST.sha256` 100% pass; `criterion` microbenchmarks + W1 flamegraph delta.

#### P12 — Compiler-Level Free Speed: PGO (`cargo-pgo`) + `llvm-bolt` + Build Hygiene
- **Expected Gain:** **+10–20% Rust CPU reduction** (zero logic risk!) | **Risk:** Very Low | **Effort:** Low (1 day)
- **Location:** `backend-rs/Cargo.toml`, `bins/pgctl/src/build.rs`, `docs/developer/rust-release.md`
- **Implementation Steps:** Instrument `core-rs` and edges with `cargo-pgo` ([Kobzol/cargo-pgo](https://github.com/kobzol/cargo-pgo)), train on balanced `W1 + W3 + W4 + W6` traffic, rebuild with `cargo pgo optimize` (+ optional `llvm-bolt`), and trim `tokio` from `"full"` to exact used features.
- **Validation:** Full workspace tests + golden vectors + 3-run median W1/W3/W4/W6 comparison vs plain `fat`-LTO.

#### P13 — Inter-Service Transport & Runtime A/B (HTTP/2 ALPN `h2`, Co-Located UDS, `ntex` + `compio`)
- **Expected Gain:** **-20–40% Edge ↔ Core hop latency** | **Risk:** Low–Medium (evidence-gated A/B) | **Effort:** Medium (2 days)
- **Location:** `crates/pg-mtls/src/**`, `bins/*-edge/src/**`, `bins/core-rs/src/main.rs`
- **Implementation Steps:** Enable ALPN `h2` + HTTP/2 multiplexing on internal mTLS clients/servers; benchmark optional co-located Unix Domain Sockets (`SO_PEERCRED`) and `ntex` `compio` (`io_uring`) on bare metal; keep only clean 3-run median winners.
- **Validation:** 3-run median W1/W2/W3 A/B; mTLS CN/SAN negative tests; graceful reload test.

#### P14 — Deferred / Unconventional & Multi-Host Ideas (Track Post-R5)

| Idea | Expected Gain | Risk | Effort | Explicit Verdict / Trigger |
| :--- | :--- | :--- | :--- | :--- |
| **U1 — `tokio-postgres` Hot Pool Pipelining** | 2–3× lower multi-query latency over datacenter RTT; small on loopback | Medium (cannot share tx with `sqlx`) | High | **Defer until multi-host deployment** (or strictly read-only non-tx paths). |
| **U2 — ParadeDB `pg_search` (BM25/Tantivy) on `payment_attempts_read`** | 5–10× faster 500k+ search (`90ms → <15ms`) | Medium (external PG extension) | Medium | Evaluate only on the CQRS sidecar; verify Arabic/infix parity ([ParadeDB BM25](https://www.paradedb.com/learn/search-in-postgresql/bm25)). |
| **U3 — Unified Single-Host Binary Mode (`--mode unified`)** | Eliminates 100% of loopback edge↔core TCP/TLS/copy overhead (~15–20% host CPU) | Low–Medium (preserve `Channel`/`Policy` boundaries in Rust types) | Medium | High payoff for single-host deployments; keep separate mTLS binaries for multi-host. |
| **U4 — LMAX/TigerBeetle In-Memory Ledger Pre-Sequencer** | 50k–100k+ post/s on single primary PG | High (leader fencing / failover complexity) | High | Only needed if P9's `25k–45k post/s` is ever outgrown. |

## 5. Step-by-Step 11-Round Execution Roadmap (One High-Risk Item Per Round!)

Capture a scratch source snapshot for each benchmark attempt and record the accepted snapshot before starting the next round. Accepted changes accumulate uncommitted in the working tree. **Every round is benchmarked against its predecessor under the §0 Performance Gate — R1 vs R0 (base code), R2 vs R1, R3 vs R2 … R10 vs R9 — with 3–5 interleaved paired trials, zero tolerated regression, and a proven measurable improvement for optimization rounds. A round that fails its gate blocks the next round and leaves the candidate changes in place (§0.7).**

| Round | Theme (Single High-Risk Focus) | Items Executed | Dev Build | Primary Hypothesis / Exit Gate | Gate Comparison (§0) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **R0** | **Observability, Flamegraphs & 1-Hour Ceiling Tests** | **P1** (`pg-bench` tier CPU fix, `pg_stat_slru`, `pg_stat_checkpointer`, HOT%, `C=1,4` probe, `perf` flamegraphs, **Ceiling A & B** on scratch DB) + immutable W1–W10 baseline | **Fat LTO** | Exact per-tier CPU, top-20 symbols, empirical P5 & P6 ceilings | **A/A control** (base vs base, 5 pairs) → rig qualification + `ε`; seal immutable 5-trial baseline |
| **R1** | **Safety Hardening + Topology-Derived PG 18 Tuning** | **P2** (streaming daemons, sealed-state error, GAP-092 RLS) + **P3** (`max_wal_size`, `checkpoint_timeout`, `wal_compression=lz4`, SLRU buffers, pinning/`commit_delay` A/B) | Thin LTO | Daemon RSS `<64 MiB`, WAL/FPI `-50%`, `num_requested` minimized, RLS green | **R1 vs R0** (base code); 3→5 trials |
| **R2** | **Selective MultiXact FK Pruning + Restore Drill** | **P6** (only FKs proven by Ceiling B; `DELETE/UPDATE/TRUNCATE` triggers + insert-time guard + W10 orphan scan + live backup/restore drill) | Thin LTO | `FOR KEY SHARE` `-90%`, W10 negative/orphan & restore drill PASS | **R2 vs R1** + R0 canary; 3→5 trials |
| **R3** | **`payment_attempts` Vertical Split + CQRS Sidecar** | **P5** (`payment_attempt_live` + `payment_attempts_read` projector + prune to ≤6 indexes + `rebuild-attempts` CLI) | Thin LTO | `HOT% >= 65%`, W10 `SIGKILL` & duplicate-`ledger_entry_id` parity PASS | **R3 vs R2** + R0 canary; 3→5 trials |
| **R4** | **Log Offload (`COPY BINARY`) + Zero-Bloat Outbox** | **P8** (`PoolKind::Log` `COPY BINARY` + outbox `DELETE ... RETURNING` + tiered adaptive backoff `<=1s` outbox / `5–30s` housekeeping) | Thin LTO | `0` log writes on `pools.main`, idle SQL `<10/s`, webhook wake `<=1.1s` | **R4 vs R3** + R0 canary; 3→5 trials |
| **R5** | **PG 18 `RETURNING OLD/NEW` Read-RTT Collapse** | **P7** (`insert_attempt RETURNING`, single-RTT `confirm` via `RETURNING OLD/NEW`, lock-free infinite-link, replica-gated LSN; plane-fence trigger kept) | **Fat LTO** | **Midpoint Milestone:** `xact_commit`/j `11.8 → ~5–6`, `C=1,4` p50 drop, W9 fresh-install + fresh flamegraph | **R5 vs R4** + full R0 canary (midpoint milestone); 5 trials |
| **R6** | **Ledger `25k–45k` TPS Breakthrough** | **P9** (zero-alloc hash, `SmallVec`, `pgw_post_journal_entry`, audited async daily RM, opt-in `LedgerBatcher`) | Thin LTO | W4 `>= 25,000 post/s` (D1–D5 OK), W10 daily-RM parity PASS | **R6 vs R5** + R0 canary; 3→5 trials |
| **R7** | **Zero-Risk Rust Wins + Flamegraph-Gated Typed JSON** | **P4** (`CachePadded`, `ArcSwap`, stmt cache `1024`, edge zero-copy, Ed25519 cache, positional `try_get`) + **P11** (typed `Serialize`; `aws-lc-rs`/`sonic-rs` only if flamegraph justifies) | Thin LTO | Measurable `core-rs` & `edges` CPU drop, golden vectors 100% pass | **R7 vs R6** + R0 canary; 3→5 trials |
| **R8** | **Compiled Flow Engine IR** | **P10** (`CompiledFlowProgram` cached per `gateway_version_id`) | Thin LTO | Byte-identical equivalence test PASS, lower `pg-flow-engine` CPU | **R8 vs R7** + R0 canary; 3→5 trials |
| **R9** | **Transport A/B + PGO/BOLT + 30-Min Chaos Gauntlet** | **P13** (HTTP/2 ALPN `h2`, optional UDS/`compio` A/B) + **P12** (`cargo-pgo` + `llvm-bolt`) + **30-min soak** (`C=24`) + W8/`SIGKILL` (record WAL redo recovery time!) + W10 parity | **Fat LTO + PGO/BOLT** | Flat RSS, 0 panics, 0×500, bounded WAL redo time, 100% D1–D5 & CQRS recovery | **R9 vs R8** + full R0 canary + held-out W2/W8 mix; 5 trials |
| **R10** | **Final Shipping Verification & Executive v3.3 Report** | Full **Fat-LTO + PGO/BOLT** build of all 10 binaries, complete CI/workspace test suite, W1–W10 final 5-trial paired medians, `project-design` sync, **R10 vs R5 vs R0** report | **Fat LTO + PGO/BOLT** | Shipping-ready v3.2 release + complete proof dossier | **R10 vs R9** (verification-only, zero regression) + **R10 vs R0** campaign proof + R10 vs R5 vs R0 report; 5 trials |

> **Gate builds vs. dev builds:** The *Dev Build* column is the profile used for day-to-day compile/test iteration. **Every §0 gate measurement — both sides of every comparison — is built Fat LTO** (R9/R10: Fat LTO + PGO/BOLT only as the item under test), because comparing a Thin-LTO candidate against a Fat-LTO predecessor would report a build-profile regression that is not a code regression.

## 6. Measurement, Statistical Rigor & Safety Validation Protocol

Carry forward all 8 v2 operational rules (staggered 3×3 audit waves, mandatory Phase 3.5 Adversarial Diff Reviewer before every build, `NotificationTimeoutSeconds`, self-contained `with_stack.sh` with `trap` cleanup and `/tmp` log purging, fresh-install gate, SQLite `fake-rails-rs` dev-parity isolation, cache safety contract, and all non-empty artifacts per round — the 5 v2 artifacts **plus `perf-gate.md`** and raw `bench-raw/*.csv` — under `reports/optimization-campaign-v3/round-NN/`), upgraded with v3.3 rigor (**the §0 Performance Gate Doctrine governs every benchmark in this section**):

- **Statistical Rigor (Defeating Hybrid-CPU Noise):** Superseded by the **§0 Performance Gate Doctrine**, the single source of truth. Lock Linux CPU governor to `performance` before benchmarking (`cpupower frequency-set -g performance`), run **3–5 counterbalanced paired trials** per round against the predecessor, and compare **paired medians** (never single-run peaks). Reject on any invariant failure, any `5xx`/panic, any confirmed performance regression beyond the measured noise floor `ε`, or any optimization round that fails to show a measurable improvement. Follow §0.7 without reverting the working tree. The former flat `>3%` regression allowance is **withdrawn**.
- **Fixed Workloads (`W1–W9`):** Identical to v2 for apples-to-apples comparison (adding `C=1,4` low-concurrency RTT probe to W1 and upgrading R9 `W7` soak to **30 full minutes**, recording `SIGKILL` WAL redo recovery time).
- **New Architectural Safety Gate (`W10`):** Run every round R1–R10: (1) negative `DELETE`, `UPDATE id`, AND `TRUNCATE` tests on all protected dimension tables + **orphan-FK scan (`0` orphans)**; (2) post-`SIGKILL` catch-up + `core-rs projections rebuild-attempts` & `rm_ledger_daily_balances` parity (`0` missing/drifted rows) + `GROUP BY ledger_entry_id HAVING count(*) > 1` check (`0` duplicates); (3) `CompiledFlowProgram` vs reference interpreter byte-parity; (4) `_log` DB isolation (`0` step/wire log writes on `pools.main`).

## 7. Master Campaign 3.3 Scorecard Template

Maintain `backend-rs/reports/optimization-campaign-v3/SCORECARD.md` with **two tables** — the scorecard and the Gate Verdict Ledger (§0.9):

| Round | Source Snapshot / Build | W1 Paired-Median Peak (3–5 trials, j/s @ C) | W1 C=1 / C=32 p50 / p99 / p99.9 (ms) | `xact_commit`/j & WAL MB/s | W4 Ledger Median (post/s) | `attempts` HOT% (Idx#) | `FOR KEY SHARE` | W6 Idle SQL/s | W6 500k `tx`/`srch`/`mrch` | W8 + W10 | Verdict |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- | :--- |
| **v2 R10 Ref** | `fat`-LTO | 1,352.7 @ 32 | — / 23.0 / 33.2 / 151.7 | 11.8 / 83.1 | 11,842 @ 32 | 0.00% (29) | 4,768,823 | 51.52 | 12.6 / 90.5 / 2.6 ms | W8 OK / — | REF |
| **R0 Baseline** | Sealed R0 snapshot (`fat`) | ... | ... | ... | ... | ... | ... | ... | ... | PASS | BASELINE |

**Gate Verdict Ledger (§0)** — one row per attempt; include its candidate snapshot ID in the Round column. A round is `ACCEPTED` only when its §0 gate passes. `Q` = paired-trial median ratio (`> 1` is better); `ε` = A/A noise floor frozen at R0.

| Round | Compared Against (Predecessor) | Trials (3–5) | Primary Metric (Pre-Registered) | Primary `Q` (Δ%) | Worst Guarded-Metric `Q` (Δ%) & Name | `Q_cum` vs R0 (W1 / W3 / W4) | Banked Gains Intact? | Verdict |
| :--- | :--- | ---: | :--- | ---: | :--- | ---: | :---: | :--- |
| **R0** | R0 vs R0 (A/A control) | 5 | — (noise floor `ε` + rig qualification) | — | `ε` per metric: ... | — | — | SEALED |
| **R1** | R0 | ... | ... | ... | ... | ... | n/a | ... |
| **R2** | R1 | ... | ... | ... | ... | ... | ... | ... |
| **R3** | R2 | ... | ... | ... | ... | ... | ... | ... |
| **R4** | R3 | ... | ... | ... | ... | ... | ... | ... |
| **R5** | R4 | 5 | ... | ... | ... | ... | ... | ... |
| **R6** | R5 | ... | ... | ... | ... | ... | ... | ... |
| **R7** | R6 | ... | ... | ... | ... | ... | ... | ... |
| **R8** | R7 | ... | ... | ... | ... | ... | ... | ... |
| **R9** | R8 | 5 | ... | ... | ... | ... | ... | ... |
| **R10** | R9 (verification-only) + R10 vs R0 campaign proof | 5 | every primary metric from R1–R9 (vs R0) | ... | ... | ... | ... | ... |

## 8. Web Research Sources

> *Note: External benchmark figures cited below are directional references from official documentation and upstream engineering reports and are not independently reproduced on this host; all v3.3 decisions are gated by local paired-trial measurements under the §0 Performance Gate.*

| Technical Topic | Verified Direct Source |
| :--- | :--- |
| PostgreSQL 18 `RETURNING OLD/NEW`, B-tree Skip Scan, AIO (`io_uring`), `uuidv7()` | [PostgreSQL 18.0 Release Notes](https://www.postgresql.org/docs/release/18.0/) |
| PostgreSQL WAL compression (`lz4`/`zstd`), `max_wal_size`, `checkpoint_timeout`, `full_page_writes`, synchronous `commit_delay` | [PostgreSQL Write Ahead Log Configuration Docs](https://www.postgresql.org/docs/current/runtime-config-wal.html), [PostgreSQL Asynchronous & Group Commit Docs](https://www.postgresql.org/docs/current/wal-async-commit.html) |
| PostgreSQL `NOTIFY` global commit lock & write serialization | [Recall.ai Engineering: Postgres LISTEN/NOTIFY Does Not Scale](https://www.recall.ai/blog/postgres-listen-notify-does-not-scale), [DBOS Engineering: Postgres LISTEN/NOTIFY Scalability](https://www.dbos.dev/blog/postgres-listen-notify-scalability) |
| Foreign Key `FOR KEY SHARE` MultiXact IDs & SLRU LWLock contention + PG 18 SLRU sizing | [pganalyze: MultiXact IDs & Foreign Keys](https://pganalyze.com/blog/5mins-postgres-multixact-ids-foreign-keys-performance), [Microsoft Azure PG: MultiXact SLRU Wait Events](https://techcommunity.microsoft.com/blog/adforpostgresql/demystifying-lwlock-multixact-slru-wait-events-in-azure-database-for-postgresql/4518504), [Percona: PG 18 SLRU & HugePages](https://www.percona.com/blog/pre-calculating-hugepages-for-postgresql/) |
| `sqlx` `PgCopyIn` (`copy_in_raw`) vs `UNNEST` & `tokio-postgres` pipelining | [SQLx `PgCopyIn` Official Docs](https://docs.rs/sqlx/latest/sqlx/postgres/struct.PgCopyIn.html), [SQLx Bulk Inserts Guide](https://sqlx.dev/bulk/), [sqlx Issue #2436](https://github.com/transact-rs/sqlx/issues/2436) |
| `arc_swap` lock-free snapshot reads vs `RwLock` | [arc_swap Official Performance Docs](https://docs.rs/arc-swap/latest/arc_swap/docs/performance/index.html) |
| `aws-lc-rs` FIPS BoringSSL bindings (flamegraph-gated) | [AWS Open Source Blog: aws-lc-rs](https://aws.amazon.com/blogs/opensource/introducing-aws-libcrypto-for-rust-an-open-source-cryptographic-library-for-rust/) |
| Rust PGO + BOLT (`cargo-pgo`) | [Kobzol/cargo-pgo Official Repository](https://github.com/kobzol/cargo-pgo) |
| ParadeDB `pg_search` BM25/Tantivy | [ParadeDB: BM25 in PostgreSQL](https://www.paradedb.com/learn/search-in-postgresql/bm25) |

## 9. Ready-to-Use `/goal` Execution Prompt (Copy & Run)

```text
/goal Execute the 11-round safety-first architectural audit and optimization campaign defined in:
`backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V3.md` (verify file header says v3.3 Peer-Reviewed, Hardened & Zero-Regression Gated before starting!)

Priorities in strict order: (1) safety and correctness, (2) performance — and ALL performance work is governed by the Performance Gate Doctrine (§0 of the plan): NO round may regress any guarded metric versus its predecessor, and EVERY round R1–R9 must show a measured, repeatable improvement versus its predecessor before it is accepted. Because this project is in development with zero production data, execute P1–P13 cleanly — strictly ONE high-risk architectural item per round, benchmarked with interleaved paired trials (3, escalating to at most 5) under locked `performance` CPU governor.

Leave code and report changes uncommitted after every round and at campaign completion. Do not automatically stage, commit, tag, stash, reset, or revert the working tree. Use scratch source snapshots for benchmark builds. Commit only when explicitly instructed by the user.

Start with Round 0 (implement P1 `pg-bench` tier CPU fix, `pg_stat_slru`, `pg_stat_checkpointer`, HOT%, `C=1,4` low-concurrency RTT probe, the paired A/B gate harness, `perf` flamegraphs; run the A/A noise-floor control that qualifies the rig; run the two 1-hour scratch-DB ceiling experiments Ceiling A & Ceiling B to empirically measure P5 & P6 upper bounds; and record the immutable 5-trial median fat-LTO R0 Baseline across W1–W10), then execute Rounds 1 through 10 in strict order. NEVER start a round until the previous round has passed its gate and its accepted snapshot is recorded in the Gate Verdict Ledger.

Strict operating rules on every round:
1. PERFORMANCE GATE (§0 — HARD RULE, you have NO authority to waive it): Before the first benchmark, write the round's pre-registration in `batch-plan.md` (primary metric(s), minimum improvement, extra guarded metrics, predecessor/candidate snapshot IDs), and record its SHA-256 in `perf-gate.md`. After correctness tests pass, run the interleaved paired trials (§0.3) of predecessor vs candidate — R1 vs R0 (base code), R2 vs R1, R3 vs R2 … R10 vs R9 — each side built from its own scratch source snapshot with the same Fat-LTO profile, with its own migrations/config, on a fresh DB from the same seed, and with the predecessor RE-MEASURED live in the same session (plus the R0 canary arm for W1/W3/W4). If any guarded metric dips below the R0-measured noise floor, or the primary improvement is not sign-consistent, escalate to 5 trials — hard cap, never a 6th, never re-roll until green. ACCEPT optimization rounds only if (a) ZERO guarded metric regresses beyond ε, (b) the primary metric improves by >= max(ε, 1%) with a consistent sign and at least one headline metric improves beyond ε, and (c) the cumulative check vs R0 holds. Otherwise record the rejected snapshot and preserve the working-tree changes. Diagnose and fix in place, then retry against the last accepted snapshot (max 3 attempts, then STOP and report to the human with changes left in place). NEVER advance with a rejected round; NEVER relax thresholds, metrics, ε, harness or workloads to get green; NEVER accept a regression for a safety item — engineer it cost-neutral or STOP and escalate.
2. Read `AGENTS.md`, `project-design/INDEX.md`, `backend-rs/reports/optimization-campaign-v2/round-10/w5-profile.txt`, and `backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V3.md` (v3.3, especially §0) first.
3. Staggered Waves (Anti-429): Run read-only audit subagents in waves of AT MOST 2–3 concurrently. Subagents NEVER run `cargo`, `pgctl`, `pg-bench`, or touch live DBs/services.
4. Mandatory Adversarial Diff Review (Phase 3.5): Before every compile/deploy, spawn 1 read-only Adversarial Diff Reviewer (`Model: "inherit"`) to attack `git diff` for races, lock-order inversions, CQRS projection drift, FK/TRUNCATE/orphan gaps, `DashMap`/lock-across-await deadlocks, Decimal bugs, dev-parity leaks, or hidden performance costs (extra round trips, allocations, locks, or write amplification on hot paths). Fix every P0/P1 finding before building.
5. Coordinator Exclusivity & Anti-Stall: YOU exclusively own shared files (`Cargo.toml`, migrations, `migrations.sha256`, `sql-only-objects.allowlist.json`, `routes/mod.rs`, `routes-policy.json`, `project-design/**`), all builds/tests, local deploys, benchmarks, and reports. Always set `NotificationTimeoutSeconds` on long commands and wrap stack runs in a self-contained `with_stack.sh` with `trap` cleanup and `/tmp` log purging.
6. Non-Negotiable Safety (I1–I10): Main OLTP DB MUST keep `synchronous_commit = on`, `fsync = on`, and `full_page_writes = on`; NEVER add `LISTEN/NOTIFY` to hot payment commits (use tiered adaptive backoff: `<=1s` outbox, `5–30s` housekeeping); keep `system_execution_plane` trigger (no per-env DDL drift); exact `Decimal` money; D1–D5 ledger invariants; `BEFORE DELETE/UPDATE OF id/TRUNCATE` triggers + insert-time validation + W10 orphan scan + live backup/restore drill for P6; deterministic rebuild, `SIGKILL` parity (recording WAL redo recovery time), and duplicate-`ledger_entry_id` scan (`W10`); zero runtime panics; `#![forbid(unsafe_code)]`; golden vectors 100% green; SQLite-backed `fake-rails-rs` dev parity intact.
7. Statistical & Flamegraph Discipline: Lock CPU governor (`performance`), record each attempt's source snapshot and checksum, compare paired medians only (never single-run peaks), and gate optional items (`aws-lc-rs`, `sonic-rs`, `CPUAffinity`, `commit_delay`, `compio`, UDS) strictly on empirical flamegraph/A-B wins that each pass the §0 gate on their own — otherwise remove them from the round.
8. Complete Artifacts: Write all 6 non-empty files (`audit-findings.md`, `batch-plan.md`, `adversarial-review.md`, `sql-profile.txt`, `round-report.md`, `perf-gate.md`) plus raw `bench-raw/*.csv` under `reports/optimization-campaign-v3/round-NN/`, update BOTH tables in `reports/optimization-campaign-v3/SCORECARD.md` (scorecard + Gate Verdict Ledger) and `project-design/TRACKER.md`, and pass `bun scripts/project-design/build.ts --check` and `git diff --check` every round.
9. Output `<!-- GOAL_COMPLETE -->` ONLY after Round 10's full Fat-LTO+PGO/BOLT build, complete CI/workspace test suite, W1–W10 verification gates, and executive report pass with zero errors and zero panics — AND the Gate Verdict Ledger shows R1–R9 ACCEPTED, R10 vs R9 with zero regression, and R10 vs R0 improved on every pre-registered primary metric.
```
