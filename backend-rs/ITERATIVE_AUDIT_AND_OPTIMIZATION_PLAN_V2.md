# Iterative Audit, Hardening & Extreme Optimization Plan — v2

> **Target codebase:** `payment-gateway` monorepo (`backend-rs/` Rust/ntex workspace + local deployment stack)
> **Target host:** Garuda Linux (Arch-based, Kernel `7.2.11-zen1-1-zen`), Intel Core i5-14400F (10C/16T, AVX2/AES-NI/SHA-NI/VAES), 31 GiB RAM, PostgreSQL 18.6, Valkey/Redis 9.1.2
> **Predecessor Baseline (Campaign 1, R0 -> R10 `fat`-LTO):**
> - `W1 checkout-e2e`: `173.58` -> **`1,334.20 j/s @ C=32`** (`7.69×`, `p50=23.5ms`, `p99=33.1ms`, `0` errs, `0.0` waiting locks)
> - `W2 mixed` (50/50): **`2,047.67 j/s @ C=32`** (`p99=33.6ms`, `0` errs)
> - `W3 checkout-page`: `5,189` -> **`37,736 req/s @ C=32`** (`7.27×`, `p50=0.8ms`)
> - `W4 pg-bench ledger` S1/S2: **`11,272 post/s @ 16`** (`cpu_ms/op=0.088–0.170ms`, D1–D5 OK)
>
> **Mission of v2 (Extreme Edition):** Go far beyond single-path checkout tuning. Push **every** subsystem of the monorepo (`core-rs`, all 3 edges, all 29 workers, `pg-ledger`, `pg-guard`, `pg-flow-engine`, `pg-search`, `pg-report-engine`, `pg-gov-exec`, `object-storage-daemon-rs`, `backup-daemon-rs`, `pgctl`) to production-grade architectural excellence: **2× further reduction in write amplification & Rust CPU/op, zero empty-table illusions (500k+ row scale testing), adversarial concurrency/race/security/crash testing, mandatory 15-minute soak, and an adversarial diff-reviewer gate on every single round.**

---

## 1. Hard-Won Rules from Campaign 1 (Non-Negotiable Operational Discipline)

Every rule below prevents a real failure mode observed during Campaign 1:

1. **Staggered Wave Auditing (Anti-429 Rule):** Never spawn >3 heavy subagents simultaneously (6+ parallel heavy subagents hit `429 RESOURCE_EXHAUSTED`). Run audits in **3 staggered waves × 3 subagents** (9 auditors total). Use `Model: "flash"` for mechanical scans (`unwrap()`, `Decimal`, index/column-name audits, dead code) and `Model: "inherit"` for deep architectural, SQL, and concurrency audits.
2. **Mandatory Adversarial Diff Review Gate (Phase 3.5):** After write subagents finish edits and **before** building, spawn **1 read-only Adversarial Diff Reviewer (`Model: "inherit"`)** whose ONLY job is to try to break `git diff` — hunting for race conditions, lock-order inversions, stale caches, missing invalidations, `Decimal` rounding bugs, error-code drift, or dev-vs-bench config leaks. Fix every P0/P1 finding before compiling.
3. **Zero Silent Hangs (Anti-Stall Rule):** Every `cargo`, DB test, soak, and `pg-bench` call MUST set `NotificationTimeoutSeconds` (180–600s for builds/tests, 1200s for 15-min soak). Never poll in a loop.
4. **Sandbox PID-Namespace Discipline (`with_stack.sh` Rule):** Each `run_command` runs in its own PID namespace; background daemons die when the command exits. Wrap every DB/stack/bench command in a self-contained `/tmp/pg-local-stack/with_stack.sh` that:
   - starts PG 18.6 (`io_method = 'worker'`, NOT `io_uring` which returns `ENOSYS` inside sandbox) + Valkey with readiness loops (`pg_isready` + `valkey-cli ping`),
   - purges `/tmp/pg-local-stack/pgctl-state/logs/*` before every run (prevents filling 16 GiB `/tmp` `tmpfs`),
   - traps `EXIT` to run `pgctl local down`, `valkey-cli shutdown nosave`, and `pg_ctl -m fast stop` cleanly.
5. **Fresh-Install End-to-End Gate (R0, R5, R10 & Schema Rounds):** Never trust an in-place migrated DB alone. At every milestone and whenever modifying migrations/seed/defaults, run `DROP DATABASE -> migrate deploy -> seed base -> seed fake-rails -> admin dev-users -> verify -> benchmark`. *(This caught Campaign 1's fresh-install `shard_count=1` merchant wallet bug!)*
6. **Strict Dev-Parity Isolation:** Never hardcode benchmark-only test-double accelerations (`FAKE_RAILS_IN_MEMORY_TX`, `FAKE_RAILS_NO_SYNC`, `FAKE_RAILS_SKIP_STEP_EVENTS`, `FAKE_RAILS_FAST_ACCOUNTS`) into `pgctl` default code. Default `pgctl local up` MUST remain 100% SQLite-backed so Fake Rails Portal UI works normally; put benchmark flags exclusively in `.local/pgctl/pgctl.toml` `[extra]`.
7. **Cache Safety Contract:** Every in-memory cache added MUST document and enforce: (a) hard `MAX_ENTRIES` bound + eviction, (b) TTL **and/or** write-path invalidation, (c) poison-safe lock recovery (`.unwrap_or_else(PoisonError::into_inner)`), and (d) bypass for mutable single-use entities (e.g. single-use payment links).
8. **Anti-Shortcut Artifact Gate (No Rushing Late Rounds):**
   - Every round (R1–R10) MUST write **all 5 non-empty files** under `reports/optimization-campaign-v2/round-NN/`:
     `audit-findings.md`, `batch-plan.md`, `adversarial-review.md`, `sql-profile.txt`, `round-report.md` (zero `0`-byte files, zero skipped rounds).
   - Round 9 soak MUST run for **15 full minutes** (not 90s) with 60s RSS, `n_dead_tup`, WAL, and p99.9 samples.
   - Never rename or substitute workloads (`W1`–`W9` keep fixed definitions across all rounds).

---

## 2. Non-Negotiable Safety & Design Invariants (I1–I9)

Reject or redesign any change that weakens any invariant below:

| # | Invariant | Mandatory Verification Gate |
| :--- | :--- | :--- |
| **I1** | **PostgreSQL 18 only** (`sqlx` + `core-rs migrate`). Migrations checksummed (`db/migrations.sha256`), forward-clean, `history.rs` & `migrate_pg.rs` updated. | `core-rs migrate lint`, `core-rs schema check-sql-objects --strict`, `cargo test -p core-rs --test migrate_pg` |
| **I2** | **Exact money arithmetic:** `rust_decimal::Decimal` / `NUMERIC(18,4)` only; zero `f32`/`f64` in money, fee, ledger, commission, or settlement paths. | `cargo clippy --workspace --all-targets -- -D warnings`, golden vectors (`money-decimal`) |
| **I3** | **Double-entry ledger & shard invariants (D1–D5):** Balanced entries (`Σdebit = Σcredit`), gapless per-shard sequences, idempotent replay, shard parity, atomic ledger + outbox + audit writes, global lock ordering. | `cargo test -p pg-ledger`, `pg-bench ledger` D1–D5 assertions, W8 double-spend hammer |
| **I4** | **Honest durability:** `synchronous_commit = on` and `fsync = on` at all times. Never weaken durability or bypass mTLS/auth/maker-checker to inflate numbers. | `psql -c "SHOW synchronous_commit; SHOW fsync;"` recorded in every `round-report.md` |
| **I5** | **Security & authority boundaries:** Authorities & maker ≠ checker enforced server-side in `core-rs`; edges never receive `DATABASE_URL` or `KMS_MASTER_KEY`; mTLS CN/SAN & tenant/RLS isolation intact. | `core-rs routes check`, edge/mTLS/auth/scope tests, W8 cross-tenant probe |
| **I6** | **No secrets/PII/PAN in logs or errors:** PAN/CVV rejected (`400 PAN_NOT_ACCEPTED`); secrets, ciphertext, AML-confidential data never logged. | Redaction tests, golden vectors |
| **I7** | **Zero panics in runtime code:** No `unwrap()` / `expect()` / `panic!()` / `todo!()` in request, worker, or CLI paths; `#![forbid(unsafe_code)]` preserved. | `cargo clippy`, `grep -i panicked` across all service logs after every run |
| **I8** | **Wire & golden-vector compatibility:** Error envelopes, Vault v1/v2, `pgos1`, PGBKv2, sessions, webhooks, report transcripts intact (never overwrite released transcript snapshots). | `sha256sum -c tests/golden-vectors/MANIFEST.sha256` |
| **I9** | **Canonical docs stay in sync:** Update affected `project-design/parts/**` and `project-design/TRACKER.md` in the same change. | `bun scripts/project-design/build.ts --check` (from repo root), `git diff --check` |

---

## 3. Extreme Pre-Seeded Architectural Backlog (X-01..X-08)

These are high-leverage structural breakthroughs already evidenced by Campaign 1's R10 `sql-profile.txt` and `payment-attempts-indexes.txt`. Validate with telemetry and attack boldly:

### X-01 — `payment_attempts` 27-Index Write Amplification & 124 MB Trigram GIN Monster (`305s` = ~45% of ALL PG CPU!)
- **Evidence (R10):** `payment_attempts` still consumes `92.9s` (`INSERT`) + `76.3s` + `71.6s` + `64.5s` (3 `UPDATE`s) = **305.3s** across 152k payments, maintaining **27 indexes** — including `payment_attempts_trgm_search_idx` (**124 MB** for just 96k rows — larger than all other 26 indexes combined, with **0** hot-path scans) and 10+ indexes on `status`/`next_check_at`/`terminal_at` that break PostgreSQL HOT (Heap-Only Tuple) updates on EVERY state transition.
- **Extreme Architectural Attack:**
  1. Audit every single one of the 27 indexes against actual codebase SQL queries (`pg_stat_user_indexes` + workspace `rg`). Drop every verified-redundant or strictly-subsumed non-allowlisted index, and convert active-only operational indexes (`status`, `next_check_at`, `expires_at`) to tight partial indexes (`WHERE terminal_at IS NULL`) so settled rows leave them completely!
  2. Evaluate moving `payment_attempts` trigram search (`payment_attempts_trgm_search_idx`) to an asynchronously/trigger-maintained search side-table OR replacing 5-column full-table GIN with a narrow search strategy (only if 100% compatible with `pg-search` tests, `schema check-sql-objects --strict`, and `project-design`). Even without removing the GIN index, eliminating non-HOT indexed columns on `UPDATE` stops PostgreSQL from re-indexing all 5 trigram columns 3 extra times per payment!

### X-02 — Eliminate 2 of 3 `LOAD_ATTEMPT_SQL` Full-Row Reads Per Payment (`36.9s` in R10!)
- **Evidence (R10):** `SELECT pa.id::text AS id, ...` runs **3× per payment** (`8.9s` + `14.2s` + `13.8s`):
  1. `initiate_writes::load_created_attempt` right after `pg-guard::insert_attempt` ALREADY inserted the row!
  2. `confirm_writes::load_attempt` right before `claim_authorizing`!
  3. `PgFinalizeTransaction::load_attempt_for_update_on`!
- **Extreme Fix:**
  - Have `pg-guard::insert_attempt` return the created attempt fields needed by `initiate_writes` (`RETURNING`), eliminating `load_created_attempt` (`-8.9s` + `-1` DB round-trip/initiate).
  - On `confirm_writes`, evaluate folding the pre-claim read + `claim_authorizing` (`UPDATE ... WHERE ... RETURNING`) into one round-trip while preserving exact 404/409/idempotent semantics!

### X-03 — Single-Statement `payment_links` Lock + Slot Reserve (`46.2s` in R10!)
- **Evidence (R10):** `pg-guard` runs `SELECT ... FROM payment_links FOR UPDATE`, validates state/slot, then runs `UPDATE payment_links SET active_locked_count = GREATEST(0, active_locked_count + 1) WHERE id = $1` (`32.6s`), and later confirm runs `UPDATE payment_links SET state = CASE ... confirmed_count + 1 ...` (`13.6s`).
- **Extreme Fix:** Investigate combining `lock_link_by_key` + `reserve_slot` where safe (or minimizing guard tx statements so the `FOR UPDATE` row lock hold time drops by >50%), and check `INSERT INTO attempt_groups ON CONFLICT` (`12.6s`) for fast-path deduplication.

### X-04 — Rust Hot-Path Allocation & Decode Surgery (`core-rs` = `318%` CPU @ 1,334 j/s!)
- **Evidence:** Across `core-rs`, `pg-guard`, `pg-flow-engine`, and `pg-ledger`:
  1. Hot SQL decoders call `row.try_get("column_name")` (string-keyed lookup × 20–35 columns × 100k+ rows/min) instead of positional `row.try_get(0)` / `sqlx::FromRow` / tuple decoding.
  2. Hot JSON paths build intermediate `serde_json::Value` / `Map<String, Value>` trees and clone strings repeatedly before serializing HTTP responses, instead of direct `#[derive(Serialize)]` structs / `serde_json::to_vec` (or `sonic_rs`, already in `Cargo.lock`!).
  3. `pg-flow-engine` step execution clones `Map<String, Value>` contexts and runs JSONPath/selector parsing per step instead of pre-compiling step templates/selectors once per `gateway_version_id`!
- **Extreme Fix:** Profile `core-rs` CPU symbols (via `perf record`/`perf report` or flamegraph/criterion microbenchmarks), pre-compile flow step templates/selectors in `PgFlowProvider`'s cache, switch hot row decoders to positional indices, and replace `json!({})` hot response builders with zero-copy `Serialize` structs!

### X-05 — `attempt_step_logs` (`33.7s`) & `gateway_wire_logs` (`4.4s`) Bulk Write Optimization
- **Evidence (R10):** Even after async batching (`2,207` batches for `455k` rows), `INSERT INTO attempt_step_logs` is `#8 SQL` at `15.3 ms/batch`.
- **Extreme Fix:** Audit indexes on `attempt_step_logs` & `gateway_wire_logs`, evaluate `sqlx` `COPY ... FROM STDIN` (binary/text) for bulk async log flushing, increase batch coalescing window (`250–500ms` / `500–1000` rows), and ensure graceful flush on `SIGTERM` shutdown!

### X-06 — 500k-Row Production-Cardinality Scale Testing (Defeating the Empty-Table Illusion!)
- **Why this matters:** Freshly seeded DBs have <100 merchants and <10k rows, hiding seq scans, missing keyset pagination, slow `COUNT(*)`, and planner flips in Admin, Merchant, Search, Reporting, and Worker queries!
- **Extreme Protocol:** Pre-fill a dedicated scale test snapshot (`500,000+ payment_attempts`, `2,500,000+ journal_lines`, `100,000+ payment_links`, `500,000+ outbox_events`, `10,000+ operator_cases`, `100+ merchants`) and benchmark **W6** (Admin dashboard, Merchant360, Transactions list page 1 & deep keyset page, Audit log, Ledger journal, Global `pg-search`, Report Engine query, XLSX export) against **realistic cardinality**!

### X-07 — Adversarial Concurrency, Crash & Security Fuzzing Suite (`W8`)
- **Double-Spend & Idempotency Hammer:** 64 concurrent `POST /confirm` on the same attempt + 64 concurrent `POST /initiate` on the same `(link, idempotency_key)` + 64 concurrent `POST /initiate` on a **single-use** (`use_count = 1`) link -> assert **exactly 1** ledger posting, **0** balance drift, **0** slot over-commit, **0** 5xx!
- **Mid-Flight Crash Recovery Drill:** Kill `core-rs` with `SIGKILL` during active `C=32` checkout load, restart, run reconciliation/expiry workers -> assert **0** unbalanced entries, **0** permanently wedged `FINALIZING` rows, **100%** ledger D1–D5 parity!
- **Cross-Tenant Isolation Probe:** Automated matrix verifying Merchant A's API token and session cannot read or mutate Merchant B's links, attempts, wallets, statements, webhooks, reports, or KYB objects (all 403/404, zero data leak).
- **Slow-Rail / Pool-Starvation Chaos:** Configure Fake Rails with 2s latency + 25% 5xx failures under `C=32` load -> assert `/health`, admin endpoints, and unrelated healthy rails stay responsive (`p99 < 100ms`, zero connection-pool deadlock).

### X-08 — Background Idle Tax & Co-Located Daemon Audit (29 Workers + Object Vault + Backup Daemon)
- Measure **60-second idle DB queries/s & CPU%** with all 29 workers + Sandbox Core + Object Storage Daemon + Backup Daemon running and 0 user traffic.
- Target: **< 2% idle host CPU** and **< 50 idle SQL queries/s** across all 29 workers combined; eliminate any tight polling loops, unindexed worker scans, or unnecessary leader-lock churn.

---

## 4. Exact Local Stack Runbook (Zero-Friction Setup)

- **PostgreSQL 18.6 (`127.0.0.1:55432`):**
  `shared_buffers=4GB`, `effective_cache_size=16GB`, `work_mem=16MB`, `maintenance_work_mem=512MB`, `max_connections=250`, `wal_buffers=64MB`, `max_wal_size=4GB`, `min_wal_size=1GB`, `checkpoint_completion_target=0.9`, `random_page_cost=1.1`, `io_method='worker'`, `synchronous_commit=on`, `fsync=on`, `shared_preload_libraries='pg_stat_statements'`, `pg_stat_statements.track='all'`, `pg_stat_statements.max=5000`, `track_io_timing=on`.
- **Fresh DB bootstrap order:** Create 5 empty DBs (`payment_gateway_monolith`, `_sandbox`, `_audit`, `_log`, `_test`) -> run `core-rs migrate deploy` on main/sandbox/test -> **then** `CREATE EXTENSION IF NOT EXISTS pg_stat_statements;` -> apply all 3 `db/audit/migrations/*/migration.sql` onto `_audit`.
- **Secrets:** Single-quote `KMS_KEYS_JSON='{"default":"...","attempt-context":"..."}'` in `secrets.env`; generate `FAKE_RAILS_ADMIN_PASSWORD` without words `admin` or `password`; export `PG_BENCH_MERCHANT_PASSWORD="$DEV_PASSWORD"`.
- **Stack launch:** `PGCTL_LOCAL_BIN_DIR="$PWD/target/release" PGCTL_LOCAL_STATE_DIR=/tmp/pg-local-stack/pgctl-state ./target/release/pgctl local up --profile full --config .local/pgctl/pgctl.toml >/tmp/pg-local-stack/pgctl-up.log 2>&1 &`; poll `http://127.0.0.1:{14101,14102,14103,14104}/health` for `HTTP 200`.
- **Test quirks:** Run `cargo test -p pgctl --bin pgctl` outside `PGCTL_SECRETS_FILE`; stop `pgctl local down` before `cargo test -p core-rs --lib`; run `routes::admin_merchant360::db_tests` with `-- --test-threads=1`.
- **Build profiles:**
  - **R1–R4, R6–R9:** `CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_DEBUG=0 RUSTFLAGS="-C target-cpu=native"` (scope `-p <changed-bins>` for ~2 min rebuilds).
  - **R0, R5, R10:** `CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 RUSTFLAGS="-C target-cpu=native"` (~9 min for all binaries).

---

## 5. Standardized Benchmark & Verification Battery (W1–W9 — Fixed IDs)

| ID | Workload | Specification |
| :--- | :--- | :--- |
| **W1** | **Checkout E2E Stress** | `pg-bench run --edge --local --scenario checkout-e2e --closed-loop --stages 8,16,32,64,96,128 --duration 20s --warmup 5s --links 200 --link-sleep-ms 0 --route-health override --fake-rails clean` |
| **W2** | **Co-Located Full-Stack Tax** | Same `C=32` (20s) stage with **Live Core + Sandbox Core + Object Storage + Backup Daemon + All 3 Edges + Fake Rails** all active simultaneously |
| **W3** | **Mixed, Hot Read & Link Create** | `mixed` (`8,16,32,64`, 15s) + `checkout-page` (`8,16,32`, 10s) + `link-create` (`8,16,32`, 10s) |
| **W4** | **Direct Rust Ledger (S1/S2)** | `pg-bench ledger --posters 1,8,16,32,64 --duration 15s` (app stack stopped) + D1–D5 invariants |
| **W5** | **Deep SQL, Bloat & CPU Profile** | Top-30 `pg_stat_statements` (by `total_exec_time` AND top-15 by `mean_exec_time`), `pg_stat_user_tables` (`seq_scan`, `n_dead_tup`, `last_autovacuum`), `pg_stat_user_indexes` (`idx_scan`, size), `pg_stat_wal`, `EXPLAIN (ANALYZE, BUFFERS)` on changed hot queries + `perf` top CPU symbols (if available) |
| **W6** | **500k-Row Scale Matrix & Idle Tax** | On a 500k+ `payment_attempts` / 2.5M+ `journal_lines` DB: p50/p99 of Admin dashboard, Merchant360, Transactions keyset list, Audit log, Ledger journal, Global `pg-search`, Report Engine run, XLSX export, Object Vault PUT/GET + **60s idle CPU & SQL/s** across all 29 workers |
| **W7** | **15-Minute Soak & Chaos (R9)** | **15-minute sustained soak** (`checkout-e2e` @ `C=24`, 60s RSS + PG bloat + WAL + p99.9 samples) + Fake Rails chaos (`--fake-rails default`, 30s) + slow-rail pool-starvation check + clean recovery probe + zero panics in all logs |
| **W8** | **Adversarial Race, Crash & Tenant Suite** | 64-way double-confirm / duplicate-idempotency / single-use-link hammer + `SIGKILL` mid-flight recovery drill + cross-tenant isolation probe |
| **W9** | **Fresh-Install & Dev-Parity Check** | Clean `DROP DATABASE -> migrate deploy -> seed base -> seed fake-rails -> admin dev-users`, verify GL shard widths (64/128), verify SQLite-backed default `pgctl local up` Fake Rails UI/API works with zero bench flags |

---

## 6. Staggered 9-Agent Audit Architecture (3 Waves × 3 Agents) + Adversarial Diff Reviewer

Run at most **2–3 subagents concurrently per wave**:

- **Wave 1 (`Model: "inherit"`):**
  - **A1** Checkout, Flow & Guard (`routes/checkout/**`, `pg-flow-engine`, `pg-guard`)
  - **A2** Ledger, SQL Schema, Indexes & Bloat (`pg-ledger`, `pg-db`, `db/migrations/**`, `sql-profile.txt`)
  - **A3** Admin, Merchant & Sandbox APIs (`routes/{admin*,merchant,sandbox}/**`, `list_query.rs`, XLSX)
- **Wave 2 (`Model: "inherit"` / `"flash"`):**
  - **A4** All 29 Workers, Outbox & Egress (`pg-workers`, `pg-egress`, `worker_runtime.rs`)
  - **A5** Auth, Crypto, Report Engine, Search & Governance (`pg-domain-auth`, `pg-crypto`, `pg-report-engine`, `pg-search`, `pg-gov-exec`, `pg-compliance`)
  - **A6** Edges, mTLS, Object Storage & Backup (`*-edge`, `pg-edge`, `pg-upstream`, `pg-mtls`, `object-storage-daemon-rs`, `backup-daemon-rs`, `wal-fetch`)
- **Wave 3 (`Model: "flash"` for scans, `"inherit"` for wiring):**
  - **A7** Deploy Engine, Bench & Fake Rails (`pgctl`, `pg-deploy-config`, `pg-deploy-plan`, `pg-bench`, `fake-rails-rs`)
  - **A8** Security, Tenant Isolation, Concurrency & Memory-Leak Scanner (maker-checker, GAP-092 RLS, unbounded caches/maps, `unwrap`/`expect`/`panic!`, `Decimal`)
  - **A9** End-to-End Wiring & Contract Auditor (`service_env.rs` vs `commands_local.rs`, mTLS CNs, `routes-policy.json`, `sql-only-objects.allowlist.json`, `project-design` drift)
- **Phase 3.5 Mandatory Gate (`Model: "inherit"`):**
  - **R-ADV (Adversarial Diff Reviewer):** Reviews the round's full `git diff` *before* build/deploy with an explicit mandate to find bugs, races, cache staleness, lock inversions, or invariant breaks.

### Mandatory Finding Schema
```markdown
### [SLOT-##] <Short Title>
- **Category:** Perf | Bug | Race | Security | Wiring | Memory/Bloat | Build/Deploy
- **Severity:** P0 (bug/security/crash) | P1 (major perf/wiring) | P2 | P3
- **Location:** `path/to/file.rs:L10-L45`
- **Evidence:** Exact code path + SQL/EXPLAIN/RSS/scale telemetry
- **Proposed Fix:** Concrete surgical or architectural change
- **Expected Impact:** Quantified metric target
- **Invariant & Cache Check:** Confirms I1–I9 + bounded/invalidated cache contract
- **Files Touched:** Exact file list (for disjoint ownership locking)
```

---

## 7. Campaign 2 10-Round Strategic Roadmap (Extreme Full-System Arc)

| Round | Theme | Primary Targets | Build |
| :--- | :--- | :--- | :--- |
| **R0** | **Clean Fresh-Install & 500k-Row Scale Baseline** | Fresh stack deploy, W9 fresh-install check, capture immutable **W1–W6** (including 500k-row W6 matrix & 60s idle worker tax) + **W8** baseline adversarial checks. | **Fat LTO** |
| **R1** | **500k-Row Admin, Merchant, Search & Report Surgery** | Crush every slow query & N+1 exposed by 500k-row W6: `list_query.rs`, `admin_merchant360`, dashboard aggregates, ledger journal/account reads, `pg-search`, `pg-report-engine`, streaming XLSX exports. | Thin LTO |
| **R2** | **29 Workers Idle Tax, Queue Hygiene & Egress** | Crush 60s idle CPU/queries across all 29 `pg-workers`, optimize `SKIP LOCKED`, leader locks, webhook fan-out, audit shipper, reconciliation, `pg-egress` connection/DNS caching. | Thin LTO |
| **R3** | **Auth, Sessions, RBAC, RLS & Crypto Hot Paths** | Harden & speed up `pg-domain-auth`, JWT/JWKS/API-token lookup, MFA, session revocation, GAP-092 cross-tenant RLS/scoping, Vault v2 / bound-AAD hot paths, secret hygiene. | Thin LTO |
| **R4** | **Extreme `payment_attempts` & Guard Surgery (X-01..X-03)** | Attack the #1 PG wall: prune/partialize 27 `payment_attempts` indexes to restore HOT updates, eliminate `load_created_attempt` (`RETURNING`), streamline `confirm_writes` + `payment_links` lock/slot path, evaluate `COPY` for `attempt_step_logs`. | Thin LTO |
| **R5** | **Midpoint `fat`-LTO + Fresh-Install + W8 Adversarial Milestone** | Full **Fat-LTO** build, W9 fresh-install gate, full **W1–W6** + **W8** double-spend/tenant/crash verification comparing **R5 vs R0**. | **Fat LTO** |
| **R6** | **Rust Core CPU & Allocation Surgery (X-04..X-05)** | Attack `core-rs`'s 318% CPU: pre-compile `pg-flow-engine` step templates/selectors, positional `sqlx` column decoding on hot queries, typed `Serialize` structs / zero-copy JSON (`sonic_rs` / buffer reuse), async `attempt_step_logs` bulk COPY. | Thin LTO |
| **R7** | **Object Storage, Backup Daemon, Co-Located Tax & `pgctl`** | Audit & optimize `object-storage-daemon-rs` (`pgos1`), `backup-daemon-rs` (`pgbkv2`/WAL/drills), `wal-fetch`, W2 co-located stack tax, `pgctl` Arch/Debian parity & rolling handoff, edge BFFs & SSE caps. | Thin LTO |
| **R8** | **Cross-System Hardening, Zero-`unwrap` & Wiring Closure** | Close every remaining P0/P1 bug, wiring mismatch, `unwrap`/`expect`, unbounded map/cache, error-code drift, and `W8` adversarial edge case across the entire workspace. | Thin LTO |
| **R9** | **15-Minute Sustained Soak, Chaos & Crash-Recovery Gauntlet (W7+W8)** | Full **15-minute sustained soak** (60s RSS, dead-tuple, WAL, p99.9 trendlines) + Fake Rails chaos + slow-rail pool-starvation + `SIGKILL` mid-flight recovery drill + fix every tail-latency cliff or leak discovered. | Thin LTO |
| **R10** | **Final `fat`-LTO Shipping Verification & Executive Report** | Full **Fat-LTO (`CGU=1`)** build of ALL workspace binaries, complete CI/verification gate (fmt, clippy, golden vectors, migrate lint, routes check, strict SQL objects, all unit + DB + audit-DB tests, W9 fresh-install + dev-parity), final **W1–W6 + W8** comparing **R10 vs R5 vs R0**, update `project-design/parts/**` and `TRACKER.md`. | **Fat LTO** |

---

## 8. Ready-to-Use `/goal` Prompt (Copy & Run)

```text
/goal Execute the extreme 10-round audit, hardening, and optimization campaign defined in:
`backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V2.md`

Start with Round 0 (clean fresh-install PostgreSQL 18.6 + Valkey stack, W9 fresh-install check, full fat-LTO W1–W6 baseline including the 500k-row scale matrix and 60s idle worker tax, plus W8 adversarial baseline), then execute Rounds 1 through 10 with zero shortcuts, ending with Round 9's full 15-minute soak + chaos + SIGKILL recovery gauntlet and Round 10's full fat-LTO shipping verification & executive report.

Strict operating rules you MUST enforce on every round:
1. Read `AGENTS.md`, `project-design/INDEX.md`, and `backend-rs/ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V2.md` first.
2. Staggered waves (Anti-429): Run read-only audit subagents in waves of AT MOST 2–3 in parallel (3 waves × 3 agents = 9 auditors; `Model: "flash"` for mechanical scans, `"inherit"` for architectural/concurrency/SQL audits). Subagents NEVER run `cargo`, `pgctl`, `pg-bench`, or touch live DBs/services.
3. Mandatory Adversarial Diff Review (Phase 3.5): Before every build, spawn 1 read-only Adversarial Diff Reviewer (`Model: "inherit"`) to attack your `git diff` for races, lock-order inversions, stale/unbounded caches, Decimal bugs, or dev-parity leaks. Fix all P0/P1 findings before compiling.
4. Coordinator exclusivity & anti-stall: YOU exclusively own shared files (`Cargo.toml`, migrations, `migrations.sha256`, `sql-only-objects.allowlist.json`, `routes/mod.rs`, `routes-policy.json`, `project-design/**`), all builds/tests, local deploys, benchmarks, and reports. Always set `NotificationTimeoutSeconds` on long commands and always use a self-contained `with_stack.sh` with `trap` cleanup and `/tmp` log purging.
5. Bold architectural wins, zero safety shortcuts: Attack X-01..X-08 aggressively (HOT-update recovery / 27-index pruning, RETURNING consolidation, pre-compiled flow selectors, positional SQL decoding, 500k-row Admin/Merchant/Search/Report tuning, 29-worker idle tax, Object Vault & Backup Daemon tuning), while strictly preserving Invariants I1–I9 (exact Decimal, honest `synchronous_commit=on` + `fsync=on`, D1–D5, server-side authorities & maker-checker, zero runtime panics, golden vectors, strict SQL objects, SQLite-backed `pgctl` dev parity, fresh-install parity at R0/R5/R10).
6. No skipped artifacts & no shortened soaks: Every round writes all 5 non-empty files (`audit-findings.md`, `batch-plan.md`, `adversarial-review.md`, `sql-profile.txt`, `round-report.md`) under `reports/optimization-campaign-v2/round-NN/`, updates `reports/optimization-campaign-v2/SCORECARD.md` and `project-design/TRACKER.md`, and Round 9 runs the full 15-minute soak + W8 double-spend/SIGKILL/cross-tenant gauntlet.
7. Output `<!-- GOAL_COMPLETE -->` ONLY after Round 10's full fat-LTO build, complete verification gate, and executive R10-vs-R5-vs-R0 report pass with zero errors and zero panics.
```
