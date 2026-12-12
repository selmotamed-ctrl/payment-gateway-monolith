# V5 — Fix the bottleneck, prove the gain, move on

**Active backend plan · 2026-12-12.** Replaces v3.3 and the v4 amendment for new work. Start here. No prior campaign, round directory, host qualification, ceiling study or benchmark framework is a prerequisite.

**Deliverable:** a small, reviewable Rust/SQL diff, regression tests for real defects, and one table showing what got faster and what was protected. A benchmark run alone delivers nothing.

## 1. Start with code

1. Check `git status --short`, repository instructions and the relevant design part. The input is the **actual working tree**, including uncommitted work. Preserve it. Save only the files you will edit and the runnable baseline outside the checkout. Record the starting revision plus a digest of relevant dirty inputs. Never reset, stash, stage, commit or deploy automatically.
2. Spend **at most five minutes** locating a repeated cost in one request or worker path. Use an existing trace, a query plan, a test fixture or a call count. Read its caller, transaction boundary, failure path and tests. Pick by **frequency × avoidable cost**, then risk. Aim for a first test or product edit within ten minutes. Start a needed baseline build in parallel with the audit.
3. Before editing, write one line in scratch: `path | cost/defect | proposed change | primary metric | guards | fixture/load | rollback`. Freeze the measurement recipe here. If the first path has no credible waste, move on immediately.
4. Implement one independently reversible change. Fix related correctness defects as you find them, with a failing-before/passing-after test. Keep unrelated fixes separable. Do not spend a session cataloguing issues. A newly found risk of data loss, incorrect money movement or broken isolation takes priority over throughput.

### First places to look, in order of available evidence

| Signal | Inspect | Cheap proof → required companion check |
|---|---|---|
| Slow list, search or approval queue | `bins/core-rs/src/routes/{search,admin_operations,admin_commerce}`, `crates/pg-db/src/list_query.rs` | SQL calls/page, buffers and time on common, rare and empty results → identical IDs, ordering, totals, permissions and deep pages |
| Busy idle worker or growing queue | `crates/pg-workers/src`, `bins/core-rs/src/worker_runtime.rs` | SQL/idle second and CPU → enqueue-to-completion p99, drain rate, retries, lease recovery and concurrent claims |
| Expensive checkout | `crates/{pg-guard,pg-flow-engine}/src`, `bins/core-rs/src/routes/checkout` | Repeated reads, allocations or CPU/success → real initiate+confirm, failure, duplicate replay and single-use contention |
| Ledger contention or write amplification | `crates/pg-ledger/src`, `db/migrations` | Lock time, WAL/post and posts/s → same-wallet and distributed load, balance, sequence, replay and rollback |
| Large transfers or slow recovery | `crates/pg-objstore/src`, `bins/{object-storage-daemon-rs,backup-daemon-rs,wal-fetch}` | Peak RSS and bytes/s → byte equality, interruption, corruption rejection and actual restore through the reader |

These are leads, not assigned rounds. Prefer deleting redundant work over new caches, indexes, dependencies or infrastructure. Verify the cost still exists. For example, if a page performs one lookup per row, compare 1 and 50 rows, batch by authorized IDs, then assert query count stays bounded **and** hidden rows stay hidden.

## 2. Short feedback loop

Run from `backend-rs/`. Use existing tools. Keep build caches warm, build only changed targets and summarize failures rather than dumping logs.

```sh
cargo test -p <crate> <test-filter>
cargo build --profile fast-deploy -p <affected-binary>
cargo clippy -p <crate> --all-targets -- -D warnings
```

- **Inner loop:** use the narrowest meaningful test and deterministic cost counter first. For SQL, inspect `EXPLAIN (ANALYZE, BUFFERS)` on disposable PostgreSQL 18 data. For pure Rust use a representative fixture in an optimized build. One short A/B smoke can eliminate a loser; it cannot accept a winner. Never compare different profiles.
- **Timebox:** after two unsuccessful variants or 20 minutes without a useful signal, drop that optimization and try the next independent path. Do not restart the campaign. If tooling is missing, spend at most five minutes finding an existing substitute, then mark that measurement blocked. Continue testable maintenance work. These limits bound exploration, not required verification.
- **Batch:** group up to three compatible, individually screened changes behind one release comparison. Separate risky schema, concurrency or durability changes. Never let a win in one path hide a loss in another. Keep the current accepted binary; rebuild only affected release binaries with `cargo build --release -p <binary>`. Pay the workspace verification cost once at handoff.

## 3. Acceptance gate: no measured slowdown

**A** = last passing build (initially the starting tree). **B** = candidate. Retain the original **S** for the final cumulative check. Reuse A as S when identical. Use the same harness, optimized release flags, machine, resources, configuration, dataset, request sequence, concurrency and warm-up. Reset mutable fixtures between runs. No concurrent builds or competing loads during timing. Use a disposable local environment with normal durability and protections. Never point `pg-bench` at production or a shared deployment.

**Scope before timing.** Test the changed operation and its nearest user-visible consumer. For shared code include each materially affected workload; for an index include writes, for a cache include misses, invalidation and memory, for a faster producer include downstream backlog. Use normal and busy load for concurrent paths. Compare latency at equal offered load and successful throughput at equal concurrency. Use `bins/pg-bench/README.md` for supported scenarios and `scripts/run-benchmarks.sh` from the repository root for storage. Use the same external driver for A and B. Do not relax validation, rate limits, velocity, TLS, logging or persistence to manufacture a gain.

**Measure once per batch.** Warm both builds. Run three adjacent pairs, alternating order `AB BA AB` (reverse the starting order next batch). Start with 10–20 seconds per side for hot paths. Require enough completed operations for the reported percentiles (at least 10,000 per side per window for p99); use fixed work for slow jobs and test their full lifecycle. A short sample cannot certify a long-lived resource, recovery or scheduling change. Run the relevant longer check only when exposed.

| Decision | Rule for every affected workload and load point |
|---|---|
| Correctness | Same expected responses and durable effects, including negative cases, except the explicitly tested bug fix. Zero unexpected errors, losses, duplicates, panics or invariant violations. Count timeouts, cutoffs, rejected work and backlog; never drop them from the comparison. |
| Guards | Record successful throughput, p50/p95/p99 latency, CPU/success and peak RSS where applicable, plus the specific resource at risk above. For each pair compute `B/A` for higher-is-better and `A/B` for lower-is-better. **Every guarded median ratio must be ≥ 1.000 using unrounded values.** Compare zero-valued counters directly. No offsetting metrics, averaging across loads or percentage regression allowance. |
| Gain | At least one preselected primary improves: strictly less deterministic work for identical results, or a timed median gain ≥ 2% with all three pairs favorable and larger than observed baseline variation (range divided by median). Report the actual user-visible result even when only resource use improved. A maintenance-only fix needs the reproducer and guards, not a fabricated speedup. |
| Uncertain | Missing guard, changed fixture, insufficient samples, unstable baseline, isolated severe tail spike or contradictory evidence: **HOLD**. Allow one longer, counterbalanced two-pair extension for sampling noise, retaining all valid pairs; require at least four of five favorable for a timed win. Never rerun a confirmed loss into a pass. Unresolved means unaccepted. |

This is a strict **observed** gate, not proof for arbitrary hardware or unseen traffic. A neutral noisy metric may block a good change. Reduce measurement variance or choose a smaller change; never widen the threshold after seeing results.

**Failure handling:** isolate the offending edit, remove only your own failed optimization using the saved inputs, and verify the surviving diff. Never undo concurrent user edits. Keep an essential safety fix separate and explicitly release-blocked if its guards fail or cannot run. Never restore unsafe behavior just to claim a win. A failed batch does not block independent work. Promote B to A only after it passes.

## 4. Safety is part of the audit

- Preserve `Decimal`/`NUMERIC(18,4)`, currency boundaries, idempotency, balanced append-only journals, shard sequence and atomic ledger/outbox/audit. Exercise duplicate and failure paths, not just success.
- Preserve core authorization, maker ≠ checker, tenant RLS and explicit scoping, Live/Sandbox separation, secret handling and authenticated transport. Test denied access and pooled connection reuse when relevant.
- Preserve timeouts, cancellation, bounded queues, retry semantics, crash recovery and backup readability. Never trade foreground speed for deferred loss or unbounded memory. Derive tuning from target capacity.
- Use forward migrations and the repository schema gates. Follow the report-engine checklist where applicable. No edits to applied migrations, released transcripts or golden expectations to hide a failure.

## 5. Finish and stop

Compare the final release with S on the union of changed paths under the same gate. Reuse the last comparison if it already covers this exact pair. Run the required `AGENTS.md` gates, update affected design parts and tracker together, regenerate documentation and check `git diff --check`. Report unavailable DB/Redis, skipped suites and unresolved risks explicitly. No release-ready claim with missing required checks.

**Artifact budget:** zero new tracked benchmark files by default. Put raw output in a private, per-run directory under `/tmp/opencode/`, outside Git. Keep only what is needed to reproduce a failure locally; clean up your fixtures and transient files. Preserve previous work. Put one compact table in the final response and summarize accepted changes in the existing tracker. No round folders, generated report trees, progress diaries or repeated baseline dumps.

`Path | fix + test | build IDs / fixture / load | primary before → after | worst guard + ratio | verdict`

Stop after a verified batch and handoff unless a broader scope was requested. If blocked, state the exact missing evidence and next action. Never claim a performance ceiling.

**Start prompt:** “Execute V5 in `backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V5.md`. Choose the highest-value evidenced path, implement and test the fix, enforce the no-regression gate, and return the compact result. Preserve my working tree. No commit or deploy.”
