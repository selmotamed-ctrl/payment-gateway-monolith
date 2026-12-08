# Iterative Audit & Optimization Campaign Plan (Up to 10 Rounds)

> **Target codebase:** `payment-gateway` monorepo (`backend-rs/` Rust/ntex workspace + local deployment stack)
> **Target host:** Current local machine — Garuda Linux (Arch-based, Kernel `7.2.11-zen1-1-zen`), Intel Core i5-14400F (10C/16T, AVX2/AES-NI/SHA-NI/VAES), 31 GiB RAM (~22 GiB available), PostgreSQL 18.6, Redis, Nginx
> **Date:** 2026-12-06
> **Status:** Completed (Campaign 1, Rounds 0–10 finished 2026-12-07; see `reports/optimization-campaign/SCORECARD.md` and `round-10/round-report.md`). **For new `/goal` campaigns, use the upgraded battle-tested v2 plan:** [ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V2.md](file:///home/salem/payment-gateway/backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V2.md).

---

## 1. Campaign Mission & Operating Philosophy

Run an evidence-driven, multi-round audit, optimization, and hardening campaign (up to **10 rounds**) against the live payment-gateway stack deployed **on this local machine**.

### Core Principles

1. **Bold engineering, zero damage to safety or design.** Because the project is in active development with no production data at risk, you have full freedom to refactor, simplify, or rewrite hot paths, queries, schemas/migrations, worker loops, and deployment scripts — **provided every change strictly preserves system architecture, financial accuracy, security boundaries, and inter-service contracts.**
2. **Aggressive batching to defeat build/deploy cost.** Rebuilding and redeploying the full Rust workspace currently takes **20+ minutes**. Never rebuild or redeploy for 1–2 tweaks. Every round must batch **10–30+ cohesive, verified fixes and optimizations** into a single build + deploy + benchmark cycle.
3. **Fix the build/deploy bottleneck first.** Cut local iteration build time from ~20+ minutes to **~2–4 minutes** in Round 0/1 (via thin-LTO iteration profiles, native CPU flags, selective binary builds, and localhost benchmark execution), reserving full fat-LTO production builds for Baseline (R0), Midpoint (R5), and Final (R10) milestones.
4. **Strict single-owner build/deploy/test execution.**
   - **Subagents (up to 10 in parallel):** Perform read-only deep audits (Phase 1) and disjoint code/test edits (Phase 3). **Subagents must NEVER run `cargo build`, `cargo test`, `cargo clippy`, `pgctl`, `pg-bench`, or mutate live DBs/services.**
   - **Main agent (Coordinator) ONLY:** Owns triage, batch planning, file-ownership locking, shared-file edits, **all** compilation, testing, schema/route/golden-vector gates, local deployment, benchmarking, profiling, and cross-round handoffs.
5. **Evidence drives every round.** No blind micro-optimizations. Every round captures structured before/after metrics (`pg-bench`, `pg_stat_statements`, cgroup CPU/RAM per service, lock waits, WAL rate, tail latency, and ledger throughput) and feeds the exact top bottlenecks into the next round's parallel audit briefs.

---

## 2. Non-Negotiable Safety & Design Invariants

Every finding and optimization MUST pass this checklist before entering a round's batch plan. Reject or redesign any change that weakens any item below:

| # | Invariant | Verification Gate |
| :--- | :--- | :--- |
| **I1** | **PostgreSQL 18 only** (`sqlx` + `core-rs migrate`). Migrations remain checksummed and forward-clean. | `core-rs migrate lint`, `core-rs schema check-sql-objects --strict` |
| **I2** | **Exact money arithmetic:** `rust_decimal::Decimal` / `NUMERIC(18,4)` only; zero `f32`/`f64` in money, ledger, fee, commission, or settlement paths. | `cargo clippy`, golden vectors (`money-decimal`) |
| **I3** | **Double-entry ledger & shard invariants (D1–D5):** Balanced entries (`Σdebit = Σcredit`), gapless per-shard sequences, idempotent replay, shard parity, atomic ledger + outbox + audit writes, global `(account, shard)` lock ordering, wallet advisory locks before shard locks. | `pg-ledger --test live_pg`, `scripts/run-benchmarks.sh`, post-bench invariant check |
| **I4** | **Security & authority boundaries:** Authorities enforced server-side in `core-rs`; maker ≠ checker enforced server-side; edges (`admin-edge`, `merchant-edge`, `checkout-edge`) never receive `DATABASE_URL`, `KMS_MASTER_KEY`, or another host's key; mTLS CN/SAN rules intact. | `core-rs routes check`, edge/mTLS tests, `pgctl` wiring checks |
| **I5** | **No secrets/PII/PAN in logs or errors:** PAN/CVV rejected on JSON request path (`400 PAN_NOT_ACCEPTED`); secrets/ciphertext/AML-confidential data never logged. | Redaction & golden vector tests |
| **I6** | **No panics in runtime paths:** No `unwrap()` / `expect()` / `panic!()` / `todo!()` in request, worker, or CLI paths; `#![forbid(unsafe_code)]` preserved. | `cargo clippy --workspace --all-targets -- -D warnings` |
| **I7** | **Wire & golden-vector compatibility:** Error envelopes (`ApiError`), JSON canonicalisation, Vault v1/v2, `pgos1`, PGBKv2, webhooks, sessions, and report transcripts stay compatible (never overwrite released report transcript snapshots). | `sha256sum -c backend-rs/tests/golden-vectors/MANIFEST.sha256` |
| **I8** | **Canonical docs stay in sync:** Any contract, schema, env, deploy, route, or benchmark change updates `project-design/parts/**` and `project-design/TRACKER.md` (never hand-edit generated files). | `bun scripts/project-design/build.ts --check`, `git diff --check` |

---

## 3. Initial Small-Scope Audit Findings (Pre-Seeded Round 0/1 Backlog)

An initial code audit of `backend-rs/` uncovered **8 concrete, high-leverage bottlenecks and local-deploy friction points** verified directly against the current tree. Start Rounds 0–1 with these confirmed items (plus whatever Round 1's 10-agent audit discovers):

### F-01 — Build & Deploy Cycle Takes 20+ Minutes on This Machine (CRITICAL — Round 0/1)
- **Evidence:**
  - `backend-rs/Cargo.toml:179-186` sets `[profile.release]` to `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`.
  - `backend-rs/bins/pgctl/src/build.rs:118-141` (`adaptive_cargo_env`) and `scripts/adaptive-cargo-env.sh:41` only downgrade to `thin` LTO + `codegen-units=16` when `MemAvailable < 12 GiB`. Because this host has **~22 GiB available**, every build runs full fat LTO + CGU=1 across **all 9 release binaries** (`build.rs:161-183`), even when only `core-rs` or `fake-rails-rs` changed.
- **Safe fix:**
  1. For local iteration rounds (R1–R4, R6–R9), override via environment:
     ```bash
     export CARGO_PROFILE_RELEASE_LTO=thin
     export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
     export CARGO_PROFILE_RELEASE_DEBUG=0
     export CARGO_BUILD_JOBS=10
     export RUSTFLAGS="-C target-cpu=native"
     ```
     (`thin` LTO + CGU=16 preserves ~95–98% of fat-LTO runtime performance while cutting incremental rebuilds by **4–6×**; `target-cpu=native` unlocks hardware AVX2, AES-NI, SHA-NI, VAES, and VPCLMULQDQ on this i5-14400F.)
  2. In `bins/pgctl/src/build.rs`, support selective binary builds when `--only` scopes the deploy (don't rebuild `backup-daemon-rs`, `wal-fetch`, `object-storage-daemon-rs`, or unchanged portals when only `core`/`edges`/`fake-rails` changed).
  3. Optional tooling check (host has `clang` and `lld` in Android SDK, but `mold`, `sccache`, `cargo-nextest`, `perf` are currently missing): if installing system packages is allowed, `mold` + `sccache` + `cargo-nextest` + `perf` will further cut link/test time and enable CPU flamegraphs.
  4. **Rule:** Always run **fat LTO (`CARGO_PROFILE_RELEASE_LTO=fat`, `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1`)** for **R0 Baseline**, **R5 Midpoint**, and **R10 Final** so milestone numbers reflect true shipping binaries.

### F-02 — Core Route Dispatch Does O(N) Linear Scan + Deep Clone on Every Request (HIGH — Round 1)
- **Evidence:** `backend-rs/bins/core-rs/src/routes/mod.rs:222-235`
  - `routes::find(method, path)` linearly scans a `Vec<MountedRoute>` of **653 routes** twice on every dynamic path (exact-match pass, then `path_matches` pass) — and **every checkout path** (`/internal/checkout/pay/:linkKey`, `/initiate`, `/confirm`) is dynamic!
  - Line 234 calls `.cloned()`, deep-cloning `MountedRoute` and its `Policy` (heap `String`s and `Vec<String>` authorities) on **every single HTTP request**.
- **Safe fix:** Build an immutable `OnceLock<DispatchIndex>` containing:
  1. An exact-match `HashMap<(&'static str, &'static str), usize>` (or method-keyed map) for O(1) static lookups;
  2. A segment-count / prefix radix tree (preserving exact mount-order precedence for `:param` templates) for dynamic routes;
  3. Return `Option<&'static MountedRoute>` instead of `Option<MountedRoute>` (zero heap cloning per request).
  - Verify existing tests (`dynamic_routes_are_reachable_and_static_routes_win`, `path_templates_match_one_segment_per_parameter`) plus add a parity test comparing the old linear matcher against the new index across all 653 routes.

### F-03 — `rm_ledger_daily_balances` Runs Extra Catalog Query + 3-Table Join on Every Posting (HIGH — Round 1)
- **Evidence:** `backend-rs/crates/pg-ledger/src/projection.rs:75-100`
  - `apply_entry_to_daily_balances()` runs `SELECT to_regclass('public.rm_ledger_daily_balances')::text` on **every single ledger posting** (an unnecessary DB round-trip per transaction!).
  - Then `APPLY_ENTRY_SQL` re-reads `journal_lines`, joins `journal_entries`, and joins `gl_accounts` inside PostgreSQL — even though `pg-ledger/src/poster.rs` **already has** `entry.created_at.date()`, every line's `(gl_account_id, shard_id, direction, amount)`, and `currency` in memory!
- **Safe fix:**
  - Fold the daily balance deltas per `(gl_account_id, currency, shard_id)` in Rust inside `poster.rs` (sorted in canonical `(gl_account_id, currency, shard_id)` lock order) and execute a single `INSERT INTO rm_ledger_daily_balances ... SELECT ... FROM unnest(...) ON CONFLICT DO UPDATE` with **zero joins** and **zero `to_regclass` round-trips** (handle SQLSTATE `42P01` gracefully only if the table is absent in minimal test DBs, or cache existence per pool).
  - Keep `apply_entry_to_daily_balances(conn, entry_id)` for callers that don't have lines in memory (e.g., commission netting), or pass folded deltas there too.

### F-04 — `journal_entry_balanced` Constraint Trigger Fires N Times Per Entry (HIGH — Round 1)
- **Evidence:** `backend-rs/db/migrations/20261201090000_evolution_database_v2/migration.sql:85-126` & `docs/reports/2026-12-06-checkout-path-optimization.md:52,86-87`
  - `journal_entry_balanced` is `AFTER INSERT ON journal_lines DEFERRABLE INITIALLY DEFERRED FOR EACH ROW`.
  - For a 5-line journal entry, PostgreSQL runs the `SUM(debit) - SUM(credit)` aggregation **5 separate times** (~3.5–4.3 ms × 5 = **18–21 ms of DB time per posting**).
- **Safe fix:**
  - Add a forward migration updating `pgw_check_journal_entry_balanced()` to deduplicate already-validated `entry_id`s within the same transaction at deferred check time — e.g., track `pgw.last_balanced_entry` via `set_config('pgw.last_balanced_entry', NEW.entry_id::text, true)` (and verify whether interleaved multi-entry txns occur; if so, store a small comma-delimited set in transaction-local GUC or check whether a `FOR EACH STATEMENT` trigger with `REFERENCING NEW TABLE` passes all single- and multi-statement ledger tests).
  - Preserves 100% identical `23514 JOURNAL_ENTRY_UNBALANCED` semantics while cutting trigger DB cost by **~80%**.

### F-05 — Fake Rails SQLite Layer Burns ~30% CPU via Uncached `prepare()` & Sync Mutex (HIGH — Round 1)
- **Evidence:** `backend-rs/bins/fake-rails-rs/src/db.rs:80-150` & `docs/reports/2026-12-06-checkout-path-optimization.md:26,83-85`
  - Every `execute`, `query_json`, `query_one_json`, and `count` calls `connection.prepare(sql)` (re-parsing and recompiling SQLite bytecode on every query) instead of `connection.prepare_cached(sql)`.
  - `self.connection.lock()` holds a blocking `std::sync::Mutex<Connection>` directly on async `ntex`/Tokio worker threads.
  - `query_one_json` reads and JSON-materializes **all** matching rows before taking `.next()`.
  - Missing performance pragmas (`PRAGMA cache_size = -64000; PRAGMA temp_store = MEMORY; PRAGMA mmap_size = 268435456;`).
- **Safe fix:** Switch to `prepare_cached`, add SQLite memory/mmap pragmas, stop `query_one_json` at the first row, use typed row extraction on hot Edfali/rail paths instead of `serde_json::Map` churn, and consider offloading blocking SQLite calls or pooling read connections (WAL mode allows concurrent readers!).

### F-06 — Core Per-Request Terminal Logger Performs Syscall + Global Stdout Lock on Async Workers (MEDIUM-HIGH — Round 1)
- **Evidence:** `backend-rs/bins/core-rs/src/logging.rs:150-188`
  - On every single HTTP request, `emit_request_line()` calls `std::io::stdout().is_terminal()` (`isatty` syscall), formats ANSI strings, strips ANSI back out when non-TTY, and acquires `std::io::stdout().lock()` / `stderr().lock()` synchronously on the async executor thread.
- **Safe fix:** Cache `is_terminal()` once in a `OnceLock<bool>`, skip ANSI generation completely when non-TTY, avoid intermediate `format!` allocations, and make terminal access-line printing async-buffered (bounded channel with drop-on-full or env toggle `REQUEST_LOG_STDOUT=false` when `AccessLogSink` / journald is active) so hot worker threads never block on stdout/journald pipes.

### F-07 — Edge Upstream Pool Allocates 3 Heap `Vec`s Per Proxied Request (MEDIUM — Round 1)
- **Evidence:** `backend-rs/crates/pg-upstream/src/pool.rs:78-112`
  - `select_node()` allocates `half_open: Vec`, `healthy: Vec`, and `tied: Vec` on every edge→core call across `admin-edge`, `merchant-edge`, and `checkout-edge` — even in single-core-node deployments.
- **Safe fix:** Add a fast path for `nodes.len() == 1` and replace multi-node selection with zero-allocation two-pass iteration (or stack-allocated small array for ≤16 nodes).

### F-08 — `pg-bench` Requires SSH Even Against Localhost + Missing Direct Rust Ledger Benchmark (HIGH — Round 0/1)
- **Evidence:**
  - `backend-rs/bins/pg-bench/src/ssh.rs:48-122` and `sampler.rs:95-100` always spawn `ssh` and require an SSH private key file, with no loopback bypass (unlike `pgctl`'s `is_local_host`).
  - `project-design/parts/08-testing/03-benchmarks.md:29-31,207` notes that Rust ledger targets **S1 (≥ 4,500 postings/s)** and **S2 (≤ 1.0 ms app CPU/posting)** are still unmeasured because no Rust ledger throughput harness exists yet.
- **Safe fix:**
  1. Add local-execution support (`--local` or auto-detect `127.0.0.1`/`localhost`) to `pg-bench`'s transport & 1 Hz sampler so benchmarking on this machine incurs zero SSH/crypto overhead and reads `/proc`, cgroup v2, and `psql` directly.
  2. Add a `pg-bench ledger` subcommand driving `pg_ledger::post_entry` at concurrency 1/8/16/32/64/128 posters on a scratch DB/schema, measuring postings/s, p50/p95/p99, process CPU ms/posting (S1 & S2), and proving ledger invariants D1–D5 after every stage!

---

## 4. Local Machine Deployment & Optimization Strategy (Round 0)

Before running Round 1 audits, stand up a clean, reproducible, **locally optimized deployment** on this machine and establish **Round 0 Baseline** numbers.

### 4.1 Hardware-Matched Local Tuning (i5-14400F, 10C/16T, 31 GiB RAM, Kernel 7.2-zen, PG 18.6)
Inspect `pg-deploy-plan/src/resources.rs` and the local deploy env (`deploy/pg-local/deploy.env` or `pgctl.toml`) to ensure this host is properly sized — not throttled to 2-vCPU/4-GiB defaults:
- **PostgreSQL 18.6:**
  - `shared_buffers = 4GB` (or `6GB` if Live-only), `effective_cache_size = 16GB`, `work_mem = 16MB`, `maintenance_work_mem = 512MB`
  - `io_method = 'io_uring'` (verify Kernel 7.2-zen + PG 18.6 support!)
  - `max_connections = 250`, `wal_buffers = 64MB`, `max_wal_size = 4GB`, `checkpoint_completion_target = 0.9`, `random_page_cost = 1.1` (NVMe/SSD)
  - **Mandatory profiling extensions (safe, low overhead):**
    ```sql
    shared_preload_libraries = 'pg_stat_statements'
    pg_stat_statements.track = 'all'
    pg_stat_statements.max = 5000
    track_io_timing = on
    ```
  - **Direct core → PostgreSQL (`PGBOUNCER_ENABLED=false`)** for single-host co-located peak testing (keep PgBouncer tested separately in the multi-node/pooled verification cell so we never break pooled mode!).
  - **Keep `synchronous_commit = on` and `fsync = on`** — NEVER disable durability to fake benchmark numbers!
- **Redis:** Loopback/Unix-socket local instance with tuned `maxmemory` and persistence matching the design contract.
- **Rust Services (`core-rs`, edges, `fake-rails-rs`):**
  - Tune ntex worker threads & `sqlx` pool sizes for 10P+E/16T hardware (avoid over-subscribing all 16 threads in every co-located process simultaneously; e.g., `core-rs`: 6–8 workers / `PG_POOL_MAX=48–64`, edges: 2–4 workers each, `fake-rails-rs`: 2–4 workers, leaving cores for PostgreSQL 18).
  - Verify `mimalloc` feature is enabled in release builds (`Cargo.toml` / `bins/*/Cargo.toml`).
- **Nginx (if fronting edges locally):** Enable upstream `keepalive 64`, `keepalive_requests 10000`, `worker_processes auto`, `worker_connections 4096`, `tcp_nodelay on`, TLS session cache.
- **OS/Kernel (`sysctl`):** Verify `net.core.somaxconn >= 4096`, `net.ipv4.ip_local_port_range = 10240 65535`, `net.ipv4.tcp_tw_reuse = 1`, `ulimit -n >= 65536`.

### 4.2 Local Deployment Path Selection
Check which local deployment mode gives the highest fidelity on Garuda Linux without conflicting with host services:
1. **Preferred (Full Fidelity):** `pgctl` single-host loopback deployment (`127.0.0.1`) with systemd cgroup v2 units (gives exact per-service `cpu.stat` and `memory.current` in `pg-bench`'s 1 Hz sampler, plus real mTLS, Nginx, Redis, PostgreSQL 18).
2. **Fallback (If systemd/root provisioning conflicts with Arch/Garuda layout):** Dedicated local Postgres 18 cluster (`initdb` + `pg_ctl` on dedicated port e.g. `55432`) + local Redis (`56379`) + `pgctl local up` supervising release binaries with mTLS certs from `.local/certs`, and extend `pg-bench`'s sampler to read `/proc/<pid>/stat` + `/proc/<pid>/smaps_rollup` when systemd cgroups aren't used.
   - *Important:* If `pgctl`'s Arch/Garuda PostgreSQL provisioner has any Debian-path assumptions (e.g., `/etc/postgresql/18/main` vs Arch's `/var/lib/postgres/data`), document and fix that cleanly as part of the Deployment Engine audit!

---

## 5. Parallel Audit Architecture (Up to 10 Subagents per Round)

At the start of each round, the **Main Agent** spawns up to **10 read-only audit subagents in parallel**. Each agent receives:
1. The previous round's **Evidence Packet** (`round-report.md`, top-30 `pg_stat_statements`, per-tier CPU/RAM/lock table, slow endpoints, error logs).
2. A **strictly disjoint codebase slice** (below).
3. A **mandatory structured output schema** so the coordinator can deduplicate and batch findings rapidly.

### Default 10-Agent Audit Roster (Rounds 1–4)

| Slot | Role | Owned Audit Scope | Primary Focus |
| :--- | :--- | :--- | :--- |
| **A1** | Checkout & Flow Auditor | `bins/core-rs/src/routes/checkout/**`, `crates/pg-flow-engine/**`, `crates/pg-domain-flow/**` | Checkout initiate/confirm/page/inbound DB round-trips, lock hold time, engine transform allocations, redundant reads |
| **A2** | Guard, Velocity & AML Auditor | `crates/pg-guard/**`, `crates/pg-redis/**` | 22-stage guard transaction cost, AML/screening/velocity queries, cache contention (`Mutex` vs `DashMap`/`moka`), Redis round-trips |
| **A3** | Ledger & SQL Schema Auditor | `crates/pg-ledger/**`, `crates/pg-domain-ledger/**`, `backend-rs/db/migrations/**` | Posting SQL, shard locking, projection cost, triggers, missing covering/partial indexes, bloat/write amplification |
| **A4** | Core Runtime, Auth & DB Pool Auditor | `bins/core-rs/src/{app,http,logging,auth,state,routes/mod}.rs`, `crates/pg-db/**`, `crates/pg-http/**`, `crates/pg-crypto/**`, `crates/pg-domain-auth/**` | Routing, auth/JWT/token DB hits, logging/metrics overhead, `sqlx` pools, prepared statements, `list_query.rs` hot reads |
| **A5** | Edge BFF & mTLS Auditor | `bins/{admin,merchant,checkout}-edge/**`, `crates/pg-edge/**`, `crates/pg-upstream/**`, `crates/pg-mtls/**` | Proxy overhead, HTTP/TLS connection pooling, header/body copying, rate-limiter contention, SSE memory/CPU |
| **A6** | Workers, Outbox & Egress Auditor | `crates/pg-workers/**`, `crates/pg-egress/**`, `bins/core-rs/src/worker_runtime.rs` | 28 workers' idle polling load, `SKIP LOCKED` batching, outbox/audit shipping, webhook/egress connection & DNS caching |
| **A7** | Fake Rails & Benchmark Harness Auditor | `bins/fake-rails-rs/**`, `bins/pg-bench/**` | Eliminating test-double CPU/lock distortion (SQLite, JSON churn), local sampling accuracy, ledger/read/soak benchmark coverage |
| **A8** | Deploy Engine & Local Infra Auditor | `bins/pgctl/**`, `crates/pg-deploy-config/**`, `crates/pg-deploy-plan/**`, `scripts/adaptive-cargo-env.sh` | Build speed, Arch/Garuda + Debian parity, `--only`/`--nodes` scoping, `verify` release checks, PG/Redis/Nginx/sysctl tuning |
| **A9** | Governance, Reporting, Search & Vault Auditor | `crates/pg-gov-exec/**`, `crates/pg-report-engine/**`, `crates/pg-search/**`, `crates/pg-compliance/**`, `crates/pg-objstore/**`, `bins/{object-storage-daemon-rs,backup-daemon-rs}/**` | Hot queries, memory spikes, N+1 loops, report/search latency, object vault & backup overhead |
| **A10** | Safety, Wiring & Invariant Auditor | Cross-cutting: mTLS CNs, env/credential wiring, maker-checker, RLS/tenant scoping (GAP-092), `unwrap`/`expect` audit, `Decimal` audit, `project-design` drift | Bugs, broken wiring, silent fallbacks, security/invariant gaps, error-handling defects |

> **Adaptive Reallocation (Rounds 5–10):** Once a tier drops below 5% of bottleneck CPU/latency and has zero open P0/P1 bugs, reallocate its audit slot to double-team the remaining hottest tier (e.g., 3 agents on SQL/Postgres/Ledger + 3 agents on Guard/Checkout + 2 agents on Core/Edge concurrency + 2 agents on Correctness/Wiring/Soak).

### Mandatory Subagent Finding Format
Every audit subagent must return a concise Markdown table + details using this schema:
```markdown
### [SLOT-##] <Short Title>
- **Category:** Perf | Bug | Wiring | Safety | Build/Deploy
- **Severity:** P0 (blocker/bug) | P1 (major perf/safety) | P2 (moderate) | P3 (cleanup)
- **Location:** `path/to/file.rs:L10-L45`
- **Evidence:** Exact code behavior + link to benchmark/SQL telemetry if applicable
- **Proposed Fix:** Concrete, minimal or architectural change
- **Expected Impact:** e.g., "-18 ms DB time/posting", "removes 3 heap allocs/req", "fixes race condition"
- **Invariant Check:** Confirms I1–I8 preserved (or flags exact migration/test required)
- **Files Touched:** Exact file list (for coordinator ownership locking)
```

---

## 6. Per-Round Execution Protocol (Strict 6-Phase Loop)

Repeat this exact loop for Rounds **1 through 10** (after Round 0 establishes the baseline):

### Phase 1 — Parallel Audit (Up to 10 Read-Only Subagents)
- Coordinator launches up to 10 read-only audit subagents in parallel with the previous round's `round-report.md` and `sql-profile.txt`.
- Subagents inspect code only; **no edits, no shell builds, no DB commands**.

### Phase 2 — Coordinator Synthesis & Batch Plan (Main Agent ONLY)
- Deduplicate and rank all findings by `(Measured Impact × Confidence) / Risk`.
- Filter out anything that violates Invariants I1–I8 or lacks clear evidence.
- Assemble **one large, cohesive batch** (`reports/optimization-campaign/round-NN/batch-plan.md`) targeting **10–30+ items** per round.
- Build a **Disjoint File Ownership Matrix** assigning each write subagent a non-overlapping set of crates/files.
- Reserve all shared/central files exclusively for the Coordinator:
  - `backend-rs/Cargo.toml`, `Cargo.lock`
  - `backend-rs/db/migrations/**`, `migrations.sha256`, `schema-snapshot.sql`
  - `backend-rs/bins/core-rs/src/routes/mod.rs`, `routes-policy.json`
  - `project-design/parts/**`, `project-design/TRACKER.md`

### Phase 3 — Batched Parallel Implementation (Write Subagents + Coordinator)
- Launch write subagents (typically 4–8 in parallel, one per disjoint ownership slice) with exact instructions:
  - Implement assigned items cleanly with `#![forbid(unsafe_code)]`, zero `unwrap()`/`expect()` in runtime code, and unit tests.
  - **DO NOT run `cargo`, `pgctl`, `pg-bench`, or start/stop any service.**
  - Return a concise summary of exact files edited, new unit tests added, and any follow-ups needed in coordinator-owned files.
- Coordinator integrates shared-file edits (migrations, `routes-policy.json`, `Cargo.toml`, `project-design/**`).

### Phase 4 — Single-Owner Build & Verification Gate (Main Agent ONLY)
Run in strict fail-fast order (all in `backend-rs/` unless noted):
```bash
# 1. Fast static checks
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings

# 2. Contract, schema, route & golden-vector gates
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- routes check
cargo run -p core-rs -- schema check-sql-objects --strict
sha256sum -c tests/golden-vectors/MANIFEST.sha256

# 3. Unit & DB-backed integration tests (PG18 + Redis required)
REQUIRE_DB_TESTS=1 cargo test --workspace   # or cargo nextest run --workspace --no-fail-fast

# 4. Ledger & storage correctness suite in release mode
../scripts/run-benchmarks.sh

# 5. Single batched release build
#    - Mid-rounds (R1-R4, R6-R9): thin LTO + CGU=16 + debug=0 + target-cpu=native
#    - Milestone rounds (R0, R5, R10): fat LTO + CGU=1 (shipping profile)
cargo build --release --locked --bins   # or scoped --package set when unchanged

# 6. Docs & diff hygiene (from repo root)
bun scripts/project-design/build.ts --check
git diff --check
```
If any test or gate fails, fix and re-run **before** deploying. Never deploy a red build.

### Phase 5 — Local Deployment & Standardized Benchmark Battery (Main Agent ONLY)
1. **Deploy** the single batched release to the local machine (`pgctl up` / local service restart), applying any new migrations cleanly.
2. **Smoke & Wiring Verification:** Confirm every enabled service is healthy (`/health` on Live core, Sandbox core, all 3 edges, Fake Rails, object storage, backup daemon), verify mTLS handshakes, verify 0 startup errors in logs.
3. **Ensure Idle Host & Reset Stats:** Wait for idle CPU (<5%), run `SELECT pg_stat_statements_reset();` and `SELECT pg_stat_reset();` (optional), record system thermal/CPU governor state.
4. **Run Standardized Benchmark Battery:**
   - **W1 — Checkout E2E Stress (Live-only, closed-loop):**
     `pg-bench run --profile stress --scenario checkout-e2e --closed-loop --stages 16,32,64,96,128 --duration 20s --warmup 5s --links 256 --velocity relaxed --route-health override`
     *(Raise concurrency stages further as capacity grows!)*
   - **W2 — Checkout E2E Full Co-Located Stack:**
     Same closed-loop sweep at peak stages with Sandbox + Object Vault + Backup Daemon running, quantifying background service overhead.
   - **W3 — Hot Reads, Link Create & Mixed Workload:**
     `checkout-page` (read-heavy), `link-create` (merchant API), and `mixed` scenarios.
   - **W4 — Direct Rust Ledger Throughput & CPU (S1 / S2):**
     `pg-bench ledger --posters 1,8,16,32,64,128 --duration 15s` — measures postings/s, p50/p95/p99, app CPU ms/posting, and asserts **D1–D5 invariants** after every stage.
   - **W5 — Deep Profiling Snapshot:**
     Capture immediately after W1/W4:
     - Top 30 SQL by `total_exec_time` and top 20 by `mean_exec_time` from `pg_stat_statements` (with `calls`, `rows`, `shared_blks_hit`, `shared_blks_read`, `blk_read_time`, `blk_write_time`).
     - Table seq-scan vs index-scan & dead-tuple ratios (`pg_stat_user_tables`).
     - WAL generation MB/s & checkpoint/bgwriter stats (`pg_stat_wal`, `pg_stat_checkpointer`).
     - Per-service CPU share, peak RSS, DB connection high-water mark, and lock waits from `pg-bench` `resources.csv` / `samples.jsonl`.
     - *(If `perf` is available)* 15-second CPU flamegraph/top-symbols on `core-rs` and `postgres` at peak concurrency.
5. **Cleanup & Integrity Check:** Run `pg-bench cleanup`, verify all fixtures/rate-limits/velocity-rules restored, verify 0 ledger balance drift and 0 unexpected `5xx` errors.

### Phase 6 — Evidence Archival, Keep/Revert Gate & Next-Round Handoff (Main Agent ONLY)
Save immutable artifacts under `reports/optimization-campaign/round-NN/`:
- `audit-findings.md` — consolidated raw findings from all audit agents
- `batch-plan.md` — selected fixes, rationale, and file ownership table
- `bench/` — raw `pg-bench` reports (`report.md`, `summary.json`, `stages.csv`, `resources.csv`, `samples.jsonl`) and ledger benchmark JSON
- `sql-profile.txt` — `pg_stat_statements`, table scan stats, WAL stats
- `round-report.md` — structured summary + delta table vs R(N-1) and vs R0 Baseline + **Top 5 Bottlenecks for Round N+1**

Update `reports/optimization-campaign/SCORECARD.md` (single master table across all rounds) and append a dated verification entry to `project-design/TRACKER.md`.

#### Keep / Revert / Early-Stop Rules
- **Hard Revert Trigger:** Any invariant failure (I1–I8), unexplained error-rate increase (>0% at safe concurrency), memory leak, or >3% throughput regression without an explicit security/correctness justification → isolate and revert the offending change before Round N+1.
- **Early-Stop Criterion (before Round 10):** Stop cleanly and run the Final Fat-LTO Verification Round if **2 consecutive rounds** achieve `< 3%` peak throughput improvement AND `< 5%` p99 latency improvement AND zero open P0/P1 bugs/wiring issues AND telemetry proves saturation is at the physical hardware floor (CPU or NVMe WAL fsync limit).

---

## 7. 10-Round Strategic Roadmap

Use this roadmap as a disciplined arc — adjust round priorities whenever hard profiling evidence reveals a bigger bottleneck:

| Round | Theme | Primary Targets | Build Profile |
| :--- | :--- | :--- | :--- |
| **R0** | **Local Deploy, Fast-Build Setup & Baseline** | Deploy optimized stack on Garuda i5-14400F (PG 18.6 `io_uring`, `pg_stat_statements`, Redis, Nginx), fix local deploy friction, add `pg-bench` localhost transport, capture immutable **R0 Baseline** (W1–W5). | **Fat LTO** (Baseline truth) |
| **R1** | **Pre-Audited High-Impact Batch + S1/S2 Harness** | Land Findings **F-01..F-08** (O(1)/trie route dispatch, in-memory ledger projection fold + drop `to_regclass`, deduped `journal_entry_balanced` trigger, Fake Rails SQLite `prepare_cached`+pragmas+non-blocking, async/cached core logging, zero-alloc `pg-upstream`, selective local build, `pg-bench ledger` S1/S2) + R1 10-agent audit wins. | Thin LTO (fast) |
| **R2** | **Guard Pipeline & Checkout Transaction Surgery** | Deeply optimize `pg-guard/src/pipeline.rs` (22 stages): combine independent DB queries, cache read-mostly platform settings/watchlists/rules with clean invalidation, replace hot `std::sync::Mutex` with lock-free/sharded structures (`DashMap`/`arc-swap`/`moka`), minimize `FOR UPDATE` lock hold duration. | Thin LTO (fast) |
| **R3** | **PostgreSQL Hot Queries, Indexes & Write Amplification** | Attack top-30 `pg_stat_statements` from R2: add covering/partial indexes, eliminate seq scans on hot tables, tune `pg-db` statement cache & pool sizing, optimize `list_query.rs` hot reads, reduce unnecessary `UPDATE`s / write amplification on `payment_attempts`, `outbox_events`, `merchant_events`. | Thin LTO (fast) |
| **R4** | **Core Engine, Auth, Crypto & Serialization Hot Paths** | Optimize `pg-flow-engine`, `pg-domain-auth` (session/JWT/API-token lookup & caching), `pg-crypto` / `serde_json` cloning & buffer reuse, `pg-egress` HTTP/DNS connection pooling, eliminate redundant deserialization/re-serialization across core handlers. | Thin LTO (fast) |
| **R5** | **Edge BFFs, mTLS, Nginx & Midpoint Fat-LTO Milestone** | Optimize `admin-edge`, `merchant-edge`, `checkout-edge`, `pg-edge`, `pg-mtls`, Nginx keepalive/TLS buffers; run full **Midpoint Fat-LTO Benchmark** comparing **R5 vs R0** across W1–W5. | **Fat LTO** (Midpoint truth) |
| **R6** | **Background Workers, Outboxes, SSE & Co-Located Tax** | Optimize all 28 `pg-workers` (idle poll intervals, `SKIP LOCKED` batching, leader-election overhead, audit/outbox batch flushing), Redis pipelining, SSE fan-out, and reduce the co-located Sandbox/Vault/Backup CPU tax. | Thin LTO (fast) |
| **R7** | **Correctness, Wiring, Security & Deploy Engine Hardening** | Close open bugs & wiring gaps (`pgctl` `--only`/`--nodes` scoping, release-version checks in `verify`, TLS path lint, GAP-092 RLS/tenant scoping, `unwrap`/`expect` audit, maker-checker & governance paths, Arch/Debian deploy parity). | Thin LTO (fast) |
| **R8** | **Drastic Evidence-Gated Architectural Wins** | High-impact structural rewrites justified by R1–R7 telemetry (e.g., short-txn slot reservation design if proven safe, SQL pipelining/CTE merging in `pg-ledger` & checkout confirm, rolling AML summary buckets, zero-copy wire paths). | Thin LTO (fast) |
| **R9** | **Soak, Tail-Latency (p99/p99.9) & Chaos Resilience** | Run 15–30 min local soak test, hunt p99/p99.9 spikes (autovacuum, checkpoints, pool queuing, lock stalls), verify flat RSS (zero memory leaks), verify Fake Rails chaos & failover recovery under load. | Thin LTO (fast) |
| **R10** | **Final Fat-LTO Release Verification & Campaign Report** | Full **Fat-LTO** build, complete CI/verification gate (`fmt`, `clippy`, all DB+Redis tests, `run-benchmarks.sh`, golden vectors, `project-design` checks), final **R10 vs R5 vs R0** executive benchmark report, update `project-design/parts/**` and `TRACKER.md`. | **Fat LTO** (Final truth) |

---

## 8. Master Campaign Scorecard Template

Maintain `reports/optimization-campaign/SCORECARD.md` with one row appended per round:

```markdown
| Round | Build Profile | Build+Deploy Time | W1 Peak Checkout (j/s @ C) | W1 p50 / p95 / p99 (ms) | W2 Full-Stack (j/s) | W3 Hot Read (req/s) | W4 Ledger S1 (post/s) | W4 App CPU S2 (ms) | Hottest Tier (% CPU) | Top SQL Time | Errors | Invariants (I1-I8) | Verdict |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- | ---: | ---: | :--- | :--- |
| R0 | fat-LTO | ... | ... | ... | ... | ... | ... | ... | ... | ... | 0 | PASS | BASELINE |
| R1 | thin-LTO | ... | ... | ... | ... | ... | ... | ... | ... | ... | 0 | PASS | KEEP |
```

---

## 9. Ready-to-Use Prompt for the Executing Agent

Pass the prompt below directly to the executing agent when starting the campaign:

```text
Execute the iterative audit and optimization campaign defined in:
`backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN.md`

Start with Round 0 (local deployment on this machine, local hardware/PostgreSQL 18.6/Redis/Nginx tuning, build-speed acceleration, `pg-bench` localhost support, and capturing the immutable R0 Baseline across W1–W5), then proceed iteratively through Rounds 1–10 (stopping early only if the early-stop criterion in §6 is met).

Strict operating rules you MUST follow on every round:
1. Read `AGENTS.md`, `project-design/INDEX.md`, and `backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN.md` first.
2. Start every round (R1–R10) by spawning up to 10 read-only audit subagents in parallel across disjoint subsystems, seeded with the prior round's benchmark, cgroup CPU/RAM, and `pg_stat_statements` evidence.
3. Synthesize findings into ONE large, high-impact batch (10–30+ cohesive fixes/optimizations) before rebuilding or redeploying. Never waste a 20-minute build cycle on small edits.
4. Subagents may ONLY audit or edit files within their assigned disjoint ownership slice. Subagents MUST NEVER run `cargo build`, `cargo test`, `cargo clippy`, `pgctl`, `pg-bench`, or touch live services/databases.
5. YOU (the main coordinator agent) exclusively own: shared-file edits (`Cargo.toml`, migrations, `routes/mod.rs`, `routes-policy.json`, `project-design/**`), ALL compilation, testing, invariant gates, local deployment, benchmarking, profiling, evidence recording (`reports/optimization-campaign/round-NN/` + `SCORECARD.md`), and cross-round handoffs.
6. You have full freedom to make bold, drastic rewrites (this project is entirely in development with no production data), PROVIDED every single invariant I1–I8 in §2 holds with 0 regressions: exact `Decimal` money, double-entry ledger balance & shard parity, server-side authorities & maker-checker, mTLS & secret hygiene, no panics, golden vectors, and clean inter-service health.
7. Use thin-LTO local release overrides for fast mid-round iteration (R1–R4, R6–R9) and full fat-LTO shipping builds for R0 (Baseline), R5 (Midpoint), and R10 (Final).
8. After every round, update `reports/optimization-campaign/SCORECARD.md` and `project-design/TRACKER.md`, verify `bun scripts/project-design/build.ts --check` and `git diff --check`, and carry the structured evidence packet directly into the next round.
```

---

## 10. Deep Audit Addendum & Rounds 8–10 Sprint Plan (Post-R7 Review)

After Rounds 0–7 lifted `W1 checkout-e2e` from **173.58 j/s** (7 errors) to **880.30 j/s** (0 errors, 88% host CPU) and `W4 ledger S1` to **4,783.9 post/s** (`0.141 ms` app CPU), a cross-cutting senior review of the uncommitted R1–R7 diffs and `pg_stat_statements` uncovered major architectural bottlenecks and safety/dev-parity issues missed in earlier rounds:

### A. Architectural Bottlenecks Targeted in Round 8
1. **`journal_lines` 26-Partition Scan in `pgw_check_journal_entry_balanced()` (`35.8s`, #3 SQL):** `journal_lines` is RANGE-partitioned by `created_at` (~26 monthly partitions), yet the deferred balance trigger queried `WHERE entry_id = NEW.entry_id` without `created_at` bounds, probing all 26 partitions on every ledger posting. Bounding `created_at` to `[date_trunc('month', NEW.created_at), date_trunc('month', NEW.created_at) + interval '1 month')` enables single-partition pruning (lines of an entry share `transaction_timestamp()`).
2. **Double `payment_attempts` Write & Commit Consolidation (`67.4s` combined, #2 & #7 SQL):**
   - `initiate_writes` inserted `payment_attempts` as `CREATED` and immediately ran `UPDATE payment_attempts SET status = 'INITIATING'` (`30.8s` + 1 full PG commit + non-HOT update across 28 indexes). Allowing `pg-guard` (`start_initiating: true`) to create the attempt directly in `INITIATING` right after slot reservation eliminates 1 commit and 1 non-HOT write per payment.
   - `confirm_writes` ran `persist_phase_outputs` (`36.6s` + 1 full PG commit) microseconds before `PgFinalizeUnit::finalize_success` updated the same row to `SUCCEEDED` (`33.1s`). Folding the deferred phase patch into `PgFinalizeUnit::finalize_success_with_patch` (with an explicit fallback write on finalize `Err`) commits all phase outputs + `SUCCEEDED` atomically in one `UPDATE`, cutting `payment_attempts` writes from 6 to 4 per payment (-33% write amplification & WAL).
3. **Duplicate & Subsumed `payment_attempts` Indexes + GIN Pending-List Tuning:** Drop duplicate `payment_attempts_route_daily_cov_idx` (exact duplicate of `payment_attempts_succeeded_settled_at_idx`) and subsumed `payment_attempts_merchant_id_created_at_idx` (subsumed by `payment_attempts_merchant_keyset_cov_idx`), and tune `payment_attempts_trgm_search_idx` `gin_pending_list_limit = 16384` (preserving full trigram search and strict SQL-object compliance).
4. **Vault HKDF + AES-256-GCM Schedule Caching (`crates/pg-crypto/src/vault.rs`):** Cache derived `VaultKey` and `Arc<Aes256Gcm>` per `(key_id, version)` and pre-parse Vault v2 env settings once in `EnvironmentKeyResolver` instead of re-running HKDF-SHA256 and AES key expansion on every `seal()`/`open()`.
5. **Route Metadata Caching (`initiate_writes.rs`):** Cache read-mostly `load_widget` and `load_redirect` lookups by `route_id` (bounded short-TTL cache).

### B. R1–R7 Safety, Correctness & Telemetry Fixes (Mandatory in Round 8)
- **`pgctl` Dev-Parity (`bins/pgctl/src/commands_local.rs`):** Remove stray `core-rs` env vars (`CORE_WORKERS`, `SQLX_MAX_CONNECTIONS`, `WORKER_SQLX_MAX_CONNECTIONS`) from `fake_rails_env()` and stop unconditionally enabling benchmark-only in-memory Fake Rails flags (`FAKE_RAILS_IN_MEMORY_TX`, `FAKE_RAILS_SKIP_STEP_EVENTS`, `FAKE_RAILS_FAST_ACCOUNTS`, `FAKE_RAILS_NO_SYNC`) in default local deployments so the Fake Rails Portal UI remains SQLite-backed and intact; enable fast Fake Rails only via explicit benchmark config `[extra]`.
- **Bounded Trusted-Seal Cache (`crates/pg-flow-engine/src/engine.rs`):** Convert `sealed_trusted_attempts` from an unexpiring `HashSet<String>` to a TTL-pruned `HashMap<String, Instant>` (5-minute expiry, capped at 4096).
- **Single-Use Link Cache Correctness (`bins/core-rs/src/routes/checkout.rs`):** Restrict `load_link_cached` to `infinite_use == true` links so single-use links never serve stale `PENDING` state after confirmation/cancellation, and expose `invalidate_link_cache`.
- **Poison-Safe Locks (`bins/merchant-edge/src/upstream.rs`):** Replace remaining `.expect("lock")` calls with `.unwrap_or_else(PoisonError::into_inner)`.
- **Accurate `resources.csv` Tier Mapping (`bins/pg-bench/src/report.rs`):** Map local process names (`postgres`, `fake-rails-rs`, `core-rs`, `*-edge`) in `tier_for()` so `postgresql_cpu_pct` and `fake_rails_cpu_pct` report real CPU percentages instead of `0.000`.

### C. Remaining Sprint Execution
- **Round 8 (`thin`-LTO):** Land all items in §10A–§10B, verify full test & schema gates, deploy to fresh PG 18.6 local stack, benchmark W1–W5 + `EXPLAIN ANALYZE` on `journal_lines` trigger, archive `round-08/`.
- **Round 9 (`thin`-LTO):** 5-minute sustained soak + RSS leak check + Fake Rails chaos resilience verification + p99/p99.9 tail-latency audit and any targeted follow-up fixes, archive `round-09/`.
- **Round 10 (`fat`-LTO Final):** Full `fat`-LTO + `codegen-units=1` release build, complete verification gate (fmt, clippy, golden vectors, migrate lint, routes check, schema check-sql-objects --strict, full workspace unit + DB tests), final W1–W5 benchmark battery, executive **R10 vs R5 vs R0** report in `round-10/`, and `SCORECARD.md` finalization.
