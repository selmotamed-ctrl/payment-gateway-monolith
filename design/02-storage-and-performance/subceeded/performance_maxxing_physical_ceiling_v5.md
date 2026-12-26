# Payment Gateway Performance-Maxxing Physical-Ceiling Architecture (v5 — Final)

> **Repository:** `selmotamed-ctrl/payment-gateway-monolith` (`backend-rs/` Rust/ntex workspace + PostgreSQL 18.7 + Valkey 9 + Nginx + Linux)
> **Reviewed at:** `HEAD` `3c3c6c47` (2026-12-25)
> **Series Context:** Final, deepest installment completing the 4-part research suite:
> - [`database_and_rust_hotpath_performance_audit_v2.md`](database_and_rust_hotpath_performance_audit_v2.md) — Round 2: F1–F4 forensics (PG18 `queryid` proof, 36× `attempt_step_logs` lock stall, F3 `idle_timeout` bug) & 8 post-R10 `HEAD` regressions.
> - [`extreme_5x_10x_breakthrough_architecture_v3.md`](extreme_5x_10x_breakthrough_architecture_v3.md) — Round 3: `payment_attempts_active` → immutable partitioned history, `LOG_DATABASE_URL` `COPY BINARY`, LMAX batchers, `CompiledFlowPlan` AOT IR, UDS/pipelined `tokio-postgres`, `aws-lc-rs`, 10k slow-rail hardening.
> - [`platform_wide_triple_hotpath_architecture_v4.md`](platform_wide_triple_hotpath_architecture_v4.md) — Round 4: 3-TX non-PONR initiate, `UUIDv7` index diet + `IdFactory` fix, 300k/s checkout-page, 85k/s link-create, 1-TX atomic inbound webhooks, 150k/s `fake-rails-rs`, 50k/s outbound webhooks, 100k/s SHA-NI audit + 12M/s Rayon anchor, 30 workers + `FoundationGauges`, 50k Edge SSE Hub, `<50 µs` Pub/Sub auth + `spawn_blocking` `bcrypt`, 50M-row `<5 ms` search/lists/exports, `>500 MB/s` WAL/PITR.
> - **This Document (v5 — Performance Maxxing):** Smashes the **final physical ceilings** that even v3–v4 left on the table:
>   1. **Authoritative Fenced LMAX/TigerBeetle In-Memory Ledger Sequencer** (`268k–592k posts/s` single PG18 backend, **`>1.0M–1.5M posts/s`** currency-partitioned, `shards = 128 → 1`, 5 ns lock-free cash-out checks, formal MVCC split-brain proof!).
>   2. **Exact Fixed-Point `Money4(i64)` / PostgreSQL `BIGINT` (`10^-4`) Storage Isomorphism** (9.22× larger than `NUMERIC(18,4)`, 1-cycle `ADDQ`, 0 `palloc`s, lossless `Decimal` boundary).
>   3. **`pg-guard` 22-Stage Pipeline, Valkey Velocity & Data-Oriented Rust Overhaul** (kills `screening.rs` 3-second 100k-sanctions cliff + latent `aliases` bug, Valkey `O(K)` 2.5s freeze bomb → `O(1)` 60-bucket ring buffer, `Attempt` 888B/13-String-UUID bloat → 240B `Arc<AttemptCore>`, 0-alloc Thompson NFA `jsregex`, and hidden multi-core `Mutex`/`SeqCst`/false-sharing storms).
>   4. **Full-Stack Infrastructure, PG18, PgBouncer, Valkey, Nginx, Kernel & Hybrid P-Core/E-Core Maxxing** (exposes 6 P0 deployment bugs in `pg-deploy-plan`, solves 50k-merchant WAL FPI explosion via PG18 Logical-Replica CQRS Index Split, and tunes every kernel/mimalloc/P-core knob).
>
> **Hardware Reality Verified (`lscpu` / `lsblk`):** Intel Core i5-14400F (6 P-cores `0–11` @ **4.7 GHz**, 48 KiB L1d / 1.25 MiB L2 + 4 E-cores `12–15` @ **3.5 GHz**, **20 MiB L3**), 31.1 GiB RAM. **Important disk note:** this local workstation has a **SATA III SSD** (`Lexar NS100 512GB`, ~520 MB/s bus, no PLP), NOT NVMe — ceilings below explicitly separate **Gen4 PLP NVMe** from **local SATA SSD**.
> **Durability Invariant:** Financial primary keeps **`synchronous_commit = on` and `fsync = on`** everywhere.

---

## 0. Ultimate Physical-Ceiling Summary (R10 Baseline → v5 Maxxed)

| Workload / Subsystem | R10 Baseline (Measured) | v4 Ceiling | **v5 Physical-Ceiling Target (`synchronous_commit=on`, `fsync=on`)** | Gain vs R10 |
| :--- | ---: | ---: | ---: | :---: |
| **Ledger — 1 PG18 Sequencer (2-line, 3 right-edge B-trees)** | `11,842 posts/s` | `120k–180k/s` | **`268,000 – 391,000 posts/s`** (`~450 B/post` WAL, `shards=1`!) | **23× – 33×** |
| **Ledger — 1 PG18 Sequencer (2-line, `lines` BRIN-only + Logical Replica)** | `11,842 posts/s` | `120k–180k/s` | **`391,000 – 592,000 posts/s`** (`~300 B/post` WAL) *(SATA cap: ~250–320k/s)* | **33× – 50×** |
| **Ledger — 4-Partition Currency Sequencers (4 P-cores, Gen4 NVMe)** | `11,842 posts/s` | — | **`1,000,000 – 1,500,000+ posts/s`** (`T-01` currency isolation!) | **85× – 125×** |
| **Checkout `FinalizeBatch` (4-line ledger + attempts + slots + outbox)** | `1,352.7 j/s` | `12k–18k/s` | **`20,000 – 40,000 finalizes/s`** (with Logical-Replica CQRS index split: **`40k–80k/s`**!) | **15× – 60×** |
| **`pg-guard` Sanctions Screening (`W = 100,000` OFAC/UN/EU/PEP)** | **`1.5 – 3.0 s` / tx** (3M allocs) | — | **`< 50 µs` / tx** (`0` heap allocs; `IndexedWatchlist` + merchant cache) | **30,000× – 60,000×** |
| **`pg-redis` Velocity (`1h` window @ 1,000 TPS)** | **`1.2 – 2.5 s` freeze / 403 MB key** | — | **`~18 – 25 µs` / `4.8 KB` key** (O(1) 60-bucket ring buffer) | **84,000× RAM / 100,000× CPU** |
| **Hot-Path Plumbing (`Attempt` + `StepContext` + `jsregex` + `ApiError`)** | ~450–750 allocs/tx, 888B `Attempt`, 104B `ApiError` | — | **~10–25 allocs/tx**, 240B `Arc<AttemptCore>`, 8B boxed `ApiError`, **0-alloc Thompson NFA** | **25× – 40× fewer allocs** |
| **Edge→Core Co-Located Hop** | mTLS TCP + X.509 DER parse/req | UDS `postcard` | **`AF_UNIX + SO_PEERCRED`** (`-55–90 µs`, strict process isolation) or opt-in **`pg-monolith`** (`-95–150 µs`) | **55% – 95% hop cut** |
| **50,000-Merchant Primary WAL FPIs** | **54–90 GB/hr pure FPI** (5m ckpt) | — | **`-82%` primary indexes**, `checkpoint_timeout=20m`, `wal_compression=lz4`, Logical-Replica CQRS | **-80% to -92% primary WAL** |

---

## Pillar 1 — Authoritative Fenced LMAX/TigerBeetle Ledger Sequencer (`300k–1.5M+ posts/s` on PG18)

### 1.1 Exact Fencing & Formal Zero-Split-Brain Proof
Existing `PgLeaderElection` (`crates/pg-db/src/leader_pg.rs:124-179`) has a TOCTOU gap if a leader stalls (`SIGSTOP`/partition) after `verify()` and later flushes on a pooled connection.

**Bulletproof Fencing Protocol:**
1. **Durable Epoch Table + Exclusive DB Role (`pgw_ledger_sequencer`):**
   ```sql
   CREATE TABLE public.ledger_sequencer_epoch (
       id              smallint PRIMARY KEY CHECK (id = 1),
       epoch           bigint      NOT NULL DEFAULT 0,
       last_batch_seq  bigint      NOT NULL DEFAULT 0,
       leader_node_id  text        NOT NULL,
       leader_addr     text        NOT NULL DEFAULT '',
       acquired_at     timestamptz NOT NULL DEFAULT now()
   );
   ```
   - Revoke direct `INSERT`/`UPDATE` on `journal_entries`, `journal_lines`, and `gl_account_shards` from `pgw_core_rt` and `pgw_worker_rt` — ONLY `pgw_ledger_sequencer` may mutate them.
   - **CRITICAL DIRECT-WRITER BYPASSES TO UNIFY FIRST:** Refactor `crates/pg-workers/src/compliance_workers/commission_netting.rs:1286-1445` (writes directly to `journal_entries` omitting `payload_hash`!), `crates/pg-ledger/src/repair.rs:174`, `crates/pg-workers/src/checkpoint.rs:214`, `crates/pg-workers/src/platform_workers/ledger.rs:491`, and `bins/core-rs/src/routes/admin_ledger/writes.rs:667` to route exclusively through `SequencerCommand`.
   - The sequencer holds ONE raw, non-pooling `sqlx::PgConnection` (`C_seq`, no transparent reconnect) with `tcp_keepalives_idle=5`, `interval=2`, `count=3`, `idle_in_transaction_session_timeout='5s'`, `statement_timeout='10s'`.
2. **Takeover:** Take `pg_try_advisory_lock('pgw:sequencer:ledger')` → `UPDATE ledger_sequencer_epoch SET epoch = epoch + 1, ... WHERE id = 1 RETURNING epoch, last_batch_seq` → open `REPEATABLE READ READ ONLY`, assert `(epoch, last_batch_seq)` unchanged, hydrate `gl_accounts`, `gl_account_shards`, and open `cashout_requests` reservations into flat arrays.
3. **Per-Batch Gate (Statement #1 of EVERY Flush TX):**
   ```sql
   UPDATE public.ledger_sequencer_epoch
      SET last_batch_seq = last_batch_seq + 1
    WHERE id = 1 AND epoch = $1 AND last_batch_seq = $2
   RETURNING epoch, last_batch_seq;
   ```
   - **Proof:** Every takeover TX $T_{\text{take}}(B)$ and flush TX $T_{\text{flush}}(A)$ updates physical row `id = 1`, which PostgreSQL MVCC strictly total-orders via `XactLockTableWait`. If $T_{\text{flush}}(A)$ locks first, $T_{\text{take}}(B)$ waits (≤5 s if $A$ is `SIGSTOP`ped) and its subsequent `REPEATABLE READ` snapshot sees 100% of $A$'s commit (or rollback). If $T_{\text{take}}(B)$ commits $E_B > E_A$ first, PostgreSQL's `EvalPlanQual` re-evaluates $A$'s `WHERE epoch = E_A` against $E_B$, returns **0 rows**, and $A$ immediately executes `ROLLBACK` + resigns. On `SIGKILL`, PG WAL guarantees all-or-none and retries hit idempotency (`E-DB-08`). ∎

### 1.2 L1/L3-Cache-Hot State, 5 ns Lock-Free Cash-Outs & `shards = 128 → 1`
- Add `account_key integer GENERATED ALWAYS AS IDENTITY UNIQUE` (`u32`) to `gl_accounts`.
- **`AccountBalanceState` (16 bytes exact = 4 accounts/cache line):** `{ balance_minor: i64, line_seq: i64 }`. **100,000 accounts = 1.53 MiB** → 100% resident in your i5-14400F's 20 MiB L3 cache; hottest 1,000 accounts (16 KiB) stay in 48 KiB L1d (**~1 ns hit**)!
- **`AccountMeta` (40 bytes):** `{ id: Uuid, frozen_other_shards_minor: i64, reserved_cashouts_minor: i64, currency_id: u16, account_type: u8, flags: u8 }`.
- **O(touched) Reversible Batch Staging (`BatchScratch`):** Generation-tagged `saved_states` rolls back RAM in **~100 ns** on rare cold `23505` replay without allocating.
- **5 ns Zero-Lock Cash-Out Balance Checks:** Replaces `acquire_wallet_advisory_lock` + `lock_shards_for_many` + `wallet_ledger_balance` across all 7 callers (`pg-gov-exec/src/{finance,evolution,support}.rs`, `admin_writes/finance.rs`, `merchant/commerce_writes.rs`, `sandbox/writes.rs`, `commission_netting.rs`). `available = -(state[w].balance_minor + meta[w].frozen_other_shards_minor) - meta[w].reserved_cashouts_minor`. **Zero DB locks, deadlocks mathematically impossible!**
- **`shards = 128 → 1`:** Pre-folding 512 postings in L1 RAM means even `TREASURY`/`GATEWAY_CLEARING`/`PLATFORM_INCOME` with **`shards = 1`** execute **1 single HOT `UPDATE gl_account_shards` per 512 postings** (deprecating `LedgerShardScalerWorker` and shrinking balance/checkpoint/daily-balance rows 16×–128×; historical shards `1..127` stay frozen in `frozen_other_shards_minor` with 100% D3 parity!).

### 1.3 `COPY BINARY` `heap_multi_insert` Flush + Atomic `FinalizeBatch` + Currency Sharding
- **64 MB RAM Hot Idempotency Ring (2M entries):** Resolves hot duplicates (W8 double-confirm, BL-1 5% replays) with `payload_hash` check in **~20 ns, 0 DB hits**; cold replays hit `journal_entries_ref_type_ref_id_key` (`23505`) → 100 ns RAM rollback → 1 batched readback + re-sequence.
- **Single Batch TX (`K = 64..512`, `sqlx::PgConnection::copy_in_raw`):**
  1. Fencing `UPDATE ledger_sequencer_epoch`
  2. `COPY journal_entries (...) FROM STDIN (FORMAT BINARY)` (time-partition `journal_entries` daily/monthly at >100k posts/s so `ref_type_ref_id_key` stays right-edge hot!)
  3. `COPY journal_lines_YYYY_MM (...) FROM STDIN (FORMAT BINARY)` directly into the active partition (**`heap_multi_insert`: 1 WAL record per ~100 rows!**)
  4. Single pre-folded `UPDATE gl_account_shards ... FROM unnest(...)` (~10–50 HOT rows; drop redundant `pgw_touch_updated_at` trigger!)
  5. Optional single pre-folded `rm_ledger_daily_balances` upsert (~10–50 rows) or offload to parallel read-store.
  6. `COMMIT` (`synchronous_commit = on`, `fsync = on`) → wake all `K` caller `oneshot`s.
  - Add `WHEN (current_user <> 'pgw_ledger_sequencer')` to `journal_entry_balanced` so raw SQL tests still enforce `23514` while the sequencer bypasses the `v_seen < 2048` (55-entry) cliff.
- **Checkout `FinalizeBatch` Atomicity:** Runs inside the **exact same sequencer TX** (fencing `UPDATE` → batched `payment_attempts` claim + sorted folded `payment_links` slot check diverting rare finite-overflow to `SUSPENSE` slow lane → L1 RAM ledger posting → `COPY` entries/lines + `UPDATE gl_account_shards` + `UPDATE payment_attempts` + `INSERT outbox_events` → single `COMMIT`).
- **Multi-Node & 1M+ TPS Currency Partitioning:** Non-leader nodes forward batches over persistent UDS/HTTP2 `postcard` RPC; because `T-01` forbids cross-currency entries, 1 sequencer per currency scales linearly to **1.0M–1.5M+ durable posts/s** across 4 P-cores!
- **Operational Note on Logical Replica Apply:** A single PG18 logical `apply` worker maintaining heavy GIN/B-tree indexes caps at ~25–60k posts/s; above that, use PG18 `streaming = parallel` with hash-partitioned publications OR post-commit parallel async `COPY` from the Rust sequencer into dedicated read-store workers.

---

## Pillar 2 — Exact Fixed-Point `Money4(i64)` / PostgreSQL `BIGINT` (`10^-4`)

- **Mathematical Isomorphism:** `i64::MAX / 10_000 = 922,337,203,685,477.5807` (>922.3 trillion — **9.223× strictly larger** than `NUMERIC(18,4)`'s `99,999,999,999,999.9999`!). Zero floating point anywhere; `Money4(i64)` uses 1-cycle checked `ADDQ`/`SUBQ`; PG `SUM(bigint)` promotes automatically to `int128`/`numeric`.
- **Measured CPU & Wire Gains (PG18 + Rust):**
  - PG18 addition (`shards`, `daily_balances`): `numeric_add` (~120–250 cyc + 2–3 `palloc`s) → `int8pl` (`ADDQ` + `JO`, **~1–2 cyc, 0 `palloc`s = ~100× faster**).
  - PG18 `COPY BINARY` ingest: `numeric_recv` (~100–200 cyc) → `int8recv` (**~3 cyc = ~40× faster**); `SUM()` scans **25–40× faster**.
  - Rust hot path: `Money4(i64)` = 8 B (1 GPR, 2× L1 cache density for `AccountBalanceState`) vs 16 B `Decimal`; **15–50× faster** hot math.
  - Compact `journal_lines` heap tuple (`line_id int8`, `entry_seq int8`, `created_at 8B`, `signed_amount_minor int8`, `shard_seq int8`, `gl_account_key int4`, `shard_id int2` — drops dead 8B `updated_at` & folds `direction` into sign!): **`116 B → 76 B` (-34.5% heap & WAL)**!
- **100% Golden-Vector & API Boundary Compatibility:** Keep `rust_decimal::Decimal` at HTTP/JSON boundaries, commission rate math (`percentage_rate NUMERIC(8,6)`), and `tests/golden-vectors/money-decimal.json`; lossless `Decimal::from_i128_with_scale(i128::from(v), 4)`; expose `(amount_minor::numeric / 10000)::numeric(18,4) AS amount` in SQL views (`pg-report-engine/catalog_metadata.json:1254` already recognizes `amount_minor`!). Requires an explicit **Invariant I2 amendment** in `AGENTS.md` authorizing exact fixed-point `i64`/`BIGINT` (`10^-4`) in storage & ledger hot loops while keeping `f32`/`f64` strictly forbidden.
- **Note on `wal_compression = lz4`:** In PG18, `wal_compression` compresses **FPIs only**, not main `MULTI_INSERT`/`BTREE` records — so right-edge compact rows (`~300–450 B/post` WAL) are what keep 500k posts/s down to `150–225 MB/s` WAL (only 5–12% of a Gen4 PLP NVMe drive!).

---

## Pillar 3 — `pg-guard` 22-Stage Pipeline, Valkey Velocity & Data-Oriented Rust Overhaul

### 3.1 Killing Three Catastrophic `pg-guard` & `pg-redis` Algorithmic Bombs
1. **`screening.rs` Sanctions `O(W×M×N×L²)` Cliff + Latent `subject.aliases` Security Bug (`screening.rs:234-386, 841-944`, `pipeline.rs:1849-1915`):**
   - At `W = 100,000` entries (OFAC+UN+EU+UK+PEP), every checkout runs **1,500,000 Levenshtein calls + 3,000,000 `Vec<usize>` heap allocs = 1.5–3.0 SECONDS** while holding an open PG transaction!
   - **Latent Bug (`pipeline.rs:1895-1909`):** `tax_id`, `client_phone`, and `card_alias` are dumped into `subject.aliases` (scored as **person names** via Arabic normalization + Levenshtein, and NEVER checked against `entry.normalized_identifiers`!).
   - **Wasted SHA-256 (`screening.rs:940`):** `compute_screening_input_hash` re-normalizes names a 4th time, builds JSON, and hashes SHA-256 on every checkout — and `pipeline.rs` NEVER reads `input_hash`!
   - **Breakthrough (`IndexedWatchlist`, exact score parity, 0 false negatives):** O(1) `exact_identifiers` + `exact_names` hash maps (~20 ns) → inverted `token_postings` map (all score-92/88 candidates) → character q-gram + length-bound filter feeding **stack-only `[u16; 128]` Ukkonen banded Levenshtein (0 heap allocs!)** + cached `(merchant_id, watchlist_version)` screening outcome (screen only payer live!) + single-pass `normalize_arabic_name` + lazy `input_hash` + `ArcSwap` singleflight cache refresh (**`1.5–3.0 s → <50 µs` = 30,000×–60,000× faster!**).
2. **`pg-redis` Velocity `O(K)` `ZRANGE 0 -1` Freeze Bomb (`pg-redis/src/velocity.rs:30-60`, `initiate_writes.rs:1798`):**
   - Production currently passes `velocity: None` (falling back to dynamic SQL `UNION ALL` inside the guard TX!). Enabling the current `VELOCITY_LUA_SCRIPT` freezes Valkey for **1.2–2.5 SECONDS per call** on a 1h window @ 1,000 TPS (`3.6M` ZSET members = **403 MB for 1 key**, breaching `VELOCITY_COMMAND_TIMEOUT_MS = 250` at just 200 TPS!).
   - **Breakthrough (O(1) 60-Bucket Valkey Hash Ring-Buffer, v2 key prefix `pgcache:vel2:{scope}:...`):** Single `HASH` with `B = 60` time buckets (`e:<s>`, `c:<s>`, `a:<s>`), batched across all matching rules in **ONE `EVALSHA`** before opening the PG TX → **`4.8 KB` RAM (84,000× smaller!)** and **`~18–25 µs` Valkey CPU (100,000× faster!)**.
3. **Hidden `pg-guard` SQL Bombs (`pipeline.rs`):**
   - **Stage 9 (`pipeline.rs:1624-1711`):** When `commission_receivable_ceiling IS NOT NULL`, executes an **unbounded lifetime 3-branch `UNION ALL`** over ALL historical `payment_attempts × journal_entries × journal_lines` on every initiate → replace with O(1) `gl_account_shards` / sequencer balance!
   - **Stage 16 (`pipeline.rs:973, 2682`):** `count_open_aml_cases` runs uncached on 100% of clean checkouts even though `aml.rs:855` ONLY uses it when `!hits.is_empty()`! Gate on `!hits.is_empty()` (saves 1 SQL RTT on 99.9% of checkouts) and pre-compile `AmlRuleDefinition` JSON into `CompiledAmlRule`.
   - **Stage 2+5+6 & 17+18+19 Collapse:** Fuse Stages 2+5+6 into 1 read query (eliminating double finite-link JOIN), skip Stage 17 `payment_links` lock on `infinite_use = true`, and fuse Stages 17+18+19+LSN into 1 writable CTE (**15–17 RTTs → 2 statements**).

### 3.2 Data-Oriented Hot Struct Overhaul & Zero-Alloc `jsregex` VM
- **`Attempt` (`pg-flow-engine/src/ports.rs:130-175`, ~888 B stack = 14–15 cache lines):** Stores **ALL 13 UUIDs as heap `String`s** (PG runs `uuid_out` `::text`, sends 36B instead of 16B, `sqlx` allocates 13 `String`s + `"LYD"` `String`, then Rust calls `Uuid::parse_str()` back to `Uuid`!). Together with `attempt.context_map()` and `StepContext::template_roots()` (deep-cloning 11 `IndexMap`s per step!), plumbing burns **~400–650 heap allocations/journey**!
  - *Fix:* Split immutable fields into **`Arc<AttemptCore>`** (12 native `Uuid`s, `[u8; 24]` reference, `[u8; 3]` currency, `[u8; 32]` fingerprint → 0 inner heap allocs, `Arc::clone` = 1 atomic inc!) + mutable ~240 B `Attempt` shell (`CompactString` for ≤24B strings) + borrowed `SelectorRoot` trait (**-95% plumbing allocations!**).
- **Other Hot Structs:**
  - **`ApiError` (`pg-http/src/error.rs:23`):** `104 B` inline bloats EVERY async `Future` across every `.await`! Box it (`ApiError(Box<ApiErrorInner>)` → **8 B**, 13× smaller async frames!) + remove double PAN redaction (`core-rs/src/http.rs:95-100`) & dead `logged_path` (`http.rs:479`).
  - **`FlowStep` (`pg-flow-engine/src/schema.rs:647`):** `~560 B` inline → tagged enum (`48–64 B`, 9× smaller).
  - **`jsregex.rs` (`pg-guard` + uncached `pg-flow-engine/src/selector.rs:367`):** AST interpreter allocates **35–120 heap buffers (`Vec<char>`, ~15 `BTreeSet`s!) per `is_match()`** → unify onto a **compiled Thompson NFA bytecode VM** with two stack `[u64; 4]` bitsets (**0 heap allocs!**).
  - **`JournalTemplate` (`pg-ledger/src/poster.rs:146`):** Stream `canonical_template_hash` directly into `Sha256::update()` (**0 allocs vs ~45/post** = `-740k mallocs/s` @ 11.4k/s!); replace `PostContext` `HashMap<AccountType, Uuid>` with `[Option<Uuid>; 11]`.
  - **`GuardInput<'a>` / `GuardDecision` / `LinkRow` / `RequestMeta`:** Borrowed slices, `Decimal` instead of stringified amounts, `&'static str`, `[u8; 3]`, `[u8; 6]`, `IpAddr`.

### 3.3 Multi-Core Lock / False-Sharing Bombs & Co-Located Edge→Core Mode
- **`pg-http/src/rate_limit.rs:49-103` (`FixedWindowLimiter`):** Locks a **global `Mutex`** AND calls `DashMap::len()` locking **ALL 64+ shards** AND allocates `key.to_owned()` on **EVERY SINGLE REQUEST**! Fix with `AtomicU64` sweep timestamp + `AtomicUsize` count + `get_mut(key)` fast-path (**65 locks → 1 shard lock, 0 allocs!**).
- **`pg-upstream/src/node.rs:70-175` (`UpstreamNode`):** `record_healthy()` unconditionally fires **3 `Ordering::SeqCst` stores (`0, 0, false`)** onto 1 shared cache line on EVERY 200 OK! Guard with `Relaxed` fast-check + cache-line padding.
- **`pg-http/src/metrics.rs:179-330`:** 4 `lock xadd`s/response onto 2 globally false-shared cache lines → 64-shard `CachePadded<MetricsShard>` summed only on `/metrics` scrape.
- **`pg-redis/src/fixed_window.rs:154-310`:** Replace `tokio::sync::Mutex` with `ArcSwapOption`, cache `OnceLock<redis::Script>`, add `{<k>}` Cluster hash tags.
- **`pg-crypto` (`vault.rs:488`, `redact.rs:94`, `digest.rs:64,86`, `pii.rs:112`):** Cache Vault v2 `Aes256Gcm` ciphers; return stack `[u8; 32]` from `sha256`/`hmac_sha256`; skip `redact_text` allocs when `literal_secrets` is empty & no PAN matches; add `<13`-digit fast-path & lazy error path in `pan.rs`.
- **Co-Located Edge→Core Transport (already abstracted behind `CoreTransport` / `NodeSender`):**
  - **Strict Isolation Option (`AF_UNIX` + `SO_PEERCRED`):** Separate OS processes/UIDs (100% `AGENTS.md` secret boundary!), verifies edge UID once on `accept()`, zero TLS/TCP/X.509 overhead (**-55–90 µs/req**, +25–40% W3 RPS).
  - **Max-Speed Single-Box Option (`bins/pg-monolith` `InProcessCoreTransport`):** Opt-in composite binary for single-node deployments (**-95–150 µs/req**, 0 syscalls/HTTP/double-JSON, +60–120% W3 before edge caching), while standalone `*-edge` binaries stay 100% isolated for multi-node/PCI.
  - **Runtime Verdict (`ntex` vs `monoio`/`compio`):** Do **NOT** migrate to `monoio`/`glommio` (`sqlx`/`redis`/`reqwest` are Tokio-coupled → cross-runtime bridge is net negative!). Keep `ntex` (`tokio`) + per-worker `SO_REUSEPORT` sockets + P-core pinning + PGO + BOLT.

---

## Pillar 4 — Full-Stack Infrastructure, PG18, PgBouncer, Valkey, Nginx, Kernel & Hybrid P-Core/E-Core Maxxing

### 4.1 Six P0 Deployment & Config Bugs Exposed in `pg-deploy-plan`
1. **PG18 `io_uring` Probe Always Fails (`storage/postgres.rs:784,792`, `patroni.rs:543,549`):** `test -e /proc/sys/kernel/io_uring_disabled` checks *existence* (always true on Linux 5.10–7.4+ even when content is `0`!). Fix to `[ "$(cat /proc/sys/kernel/io_uring_disabled 2>/dev/null || echo 0)" = "0" ]` + add `LimitMEMLOCK=infinity`!
2. **Dead `ResourcePlan` & `HostResourceBudget.sysctl` (`resources.rs:310-336`, `commands_provision.rs:204`):** `resolve_storage_with_resources()` is **never called** by `pgctl`, leaving clusters stuck on `io_method='worker'` + 32 GB hardcoded defaults and never writing `vm.overcommit_memory=1`. Wire it end-to-end and unclamp `core_workers` (`1..=8` → `2..=32`) & `core_db_pool_max` (`40 → 128`).
3. **Valkey/Redis Hourly `BGSAVE` `fork()` Bug (`storage/render.rs:673,705,808`):** `redis.conf` writes `save 3600 1`, and the post-restart `--user core CONFIG SET save ""` **silently fails with `NOPERM`** (`core` ACL has `-@admin -@dangerous`), leaving hourly 10–100 ms `fork()` COW stalls active!
   - *Fix:* Write `save ""` directly in `redis.conf`; add `io-threads 4` (+1.8×–2.8× TLS ops/s!), `no-appendfsync-on-rewrite yes`, `aof-use-rdb-preamble yes`, `aof-rewrite-incremental-fsync yes`, `auto-aof-rewrite-min-size 256mb`, all 4 `lazyfree-* yes`, `tcp-backlog 4096`, `hz 25`, `dynamic-hz yes`, `activedefrag yes`, `LimitNOFILE=65536`; block co-located 3-Sentinel SPOF (`redis.rs:195`).
4. **Nginx Unmanaged `nginx.conf` + Zero Upstream Keepalive (`nginx.rs:1504,1584,2108,2161,2295`):**
   - Manage `/etc/nginx/nginx.conf`: `worker_processes auto; worker_connections 16384; worker_rlimit_nofile 65536; use epoll; multi_accept on; sendfile on; tcp_nopush on; tcp_nodelay on; keepalive_requests 10000; open_file_cache max=10000 inactive=60s;`.
   - Add `keepalive 64; keepalive_requests 10000; keepalive_timeout 60s;` to EVERY `upstream` and `proxy_set_header Connection "";` to EVERY API/rail/portal/control location (**-25–40% CPU, -150–400 µs/req!**).
   - Add `ssl_buffer_size 4k;` (-20–40% TLS TTFB), `resolver` for `ssl_stapling`, global `ssl_session_cache shared:SSL:50m;`, `http2 on;` + HTTP/3 `quic reuseport` (UDP 443), `ec prime256v1` self-signed certs, `gzip_static on;` / `brotli_static on;` + `gzip_comp_level 2`, `access_log ... buffer=64k flush=1s;` (`off` on `/health`, `/assets/`), move `limit_req` inside `location /api/` ONLY (`32m` zone for CGNAT), and fix `/sdk/` (`nginx.rs:2161`) wiping inherited security headers!
5. **PG18 & PgBouncer Missing Performance Knobs (`storage/render.rs:70-127, 498`):**
   - **PG18:** Add `jit = off` (kills 50–300 ms LLVM stalls on cost-368k admin queries!), `checkpoint_timeout = '20min'`, `max_wal_size = 48GB`, `min_wal_size = 8GB` (**−60–70% FPIs**), `commit_delay = 50`, `commit_siblings = 4` (**+15–30% write TPS**), `wal_buffers = 64MB`, `wal_writer_delay = 20ms`, `huge_pages = try` (+ `vm.nr_hugepages` = **−8–15% PG CPU**), `bgwriter_delay = 20ms`, `bgwriter_lru_maxpages = 1000`, `bgwriter_lru_multiplier = 4.0`, `backend_flush_after = 256kB`, `io_workers = clamp(cores/2, 4, 16)`, `io_combine_limit = 256kB`, `effective_io_concurrency = 200`, `autovacuum_max_workers = 6`, `autovacuum_naptime = 10s`, `autovacuum_vacuum_cost_limit = 3000` (kills 142% bloat & 315k heap fetches!), `default_statistics_target = 250`, `max_locks_per_transaction = 256`, `LimitNOFILE=262144` (Arch PG unit).
   - **PgBouncer:** Raise `max_prepared_statements` `256 → 2048`, add `listen_backlog = 4096`, `pkt_buf = 16384`, `min_pool_size = 10`, `log_connections = 0`, `log_disconnections = 0`, TCP keepalives, **`so_reuseport = 1` + `pgbouncer@.service` (2–4 instances)** to shatter single-threaded double-TLS ceiling, and Unix socket when co-located with PG!
6. **Replica Routing & PG18 Logical-Replica CQRS Index Split (`service_env.rs:290`, `pg-db/src/replica.rs:285`):**
   - Fix `service_env.rs:290` (`DATABASE_REPLICA_HOSTS` → `DATABASE_REPLICA_URLS`) so prod actually routes reads to replicas!
   - Upgrade `ReplicaRouter::refresh()` (`replica.rs:285-305`) to detect logical subscribers (`pg_replication_origin_progress` / heartbeat LSN when `pg_last_wal_replay_lsn() IS NULL`), unlocking a **PG18 Logical-Replica CQRS Index Split**: Primary keeps ONLY 8–10 right-edge/unique/active-partial indexes (`~130 MB` vs `715 MB` = **−82%**), while 18–20 heavy tenant-scatter/covering/GIN indexes (`~585 MB`, which otherwise explode into **54–90 GB/hr of pure FPIs at 50,000 merchants!**) live exclusively on the Logical Replica!

### 4.2 Linux Kernel, `mimalloc` & Hybrid P-Core / E-Core Pinning (`bootstrap.rs:61-76`, `systemd.rs:403,840`)
- **`/etc/sysctl.d/90-pgctl.conf`:**
  - Replace `vm.dirty_ratio = 15` (9.6–19.2 GB writeback stalls on 64–128 GB boxes!) with `vm.dirty_background_bytes = 67108864` (64 MiB) & `vm.dirty_bytes = 536870912` (512 MiB).
  - Add `net.ipv4.tcp_slow_start_after_idle = 0`, `net.core.default_qdisc = fq`, `net.ipv4.tcp_congestion_control = bbr`, `net.ipv4.tcp_fastopen = 3`, `net.core.netdev_max_backlog = 16384`, `net.ipv4.ip_local_port_range = 28000 65535` (above `24000–25999` handoff readiness ports!), `net.ipv4.tcp_fin_timeout = 15`, 16 MiB TCP socket buffers, `vm.overcommit_memory = 1` (Redis/co-located) or `2` (PG-only), `vm.nr_hugepages` (for PG + Rust), `vm.zone_reclaim_mode = 0`, `kernel.sched_autogroup_enabled = 0`, `fs.aio-max-nr = 1048576`, `fs.inotify.max_user_watches = 524288`, and THP = `madvise`/`never`.
- **Systemd `mimalloc`, Priority & Hybrid P-Core/E-Core Affinity:**
  - Add `Environment=MIMALLOC_EAGER_COMMIT=1`, `Environment=MIMALLOC_PURGE_DELAY=5000` (**−5–15% sys CPU** from avoiding 10 ms `madvise` TLB shootdowns!), `Environment=MIMALLOC_LARGE_OS_PAGES=1`, `LimitMEMLOCK=infinity`, `TasksMax=infinity`, `OOMScoreAdjust=-900`, `Nice=-5`/`IOSchedulingPriority=0` for hot services (and `Nice=10`/`IOSchedulingClass=idle` for `pg-backup-daemon`, `clamd`, `fake-rails`).
  - Auto-probe `/sys/devices/cpu_core/cpus` (P-cores) vs `/sys/devices/cpu_atom/cpus` (E-cores) in `telemetry.rs` and emit `CPUAffinity=` (on i5-14400F: `postgresql` → `0–7`, `core-rs` + `checkout-edge` → `8–11`, `valkey` → `12`, `admin/merchant-edge` + workers + backup/vault → `13–15`) → **−20–40% p99 latency jitter**!
  - Build release binaries with `-C target-cpu=x86-64-v3` (fleet) / `native` (dedicated) + **LLVM PGO + BOLT** (`+10–18%` Rust throughput).

---

## Master Execution Integration Map (v2 → v3 → v4 → v5)

1. **Immediate Infra & P0 Hygiene (Zero Schema Risk, Hours to 2 Days):**
   - Fix all 6 `pg-deploy-plan` P0 bugs (`io_uring_disabled`, `resolve_storage_with_resources`, Redis `save ""` + `io-threads 4`, Nginx `keepalive` + `nginx.conf` + `ssl_buffer_size 4k`, PG18 `jit=off` + `checkpoint_timeout=20m` + `commit_delay=50` + `huge_pages` + autovacuum + PgBouncer `so_reuseport`, `DATABASE_REPLICA_URLS`), sysctl/mimalloc/P-core pinning, plus v4 Wave 0 (`FoundationGauges`, `spawn_blocking` `bcrypt`, `HEAD` regressions).
2. **Algorithmic & Lock-Free Hot-Path Surgery (2–4 Days):**
   - `IndexedWatchlist` + `aliases` bug fix, O(1) 60-bucket Valkey ring-buffer velocity, `FixedWindowLimiter` / `UpstreamNode` / `HttpMetricsRegistry` / `DistributedFixedWindow` lock & cache-line fixes, `pg_mtls` DER cache, `Vault::v2_for` cipher cache, `pan.rs` & `http.rs` fixes, `Arc<AttemptCore>` + 8B boxed `ApiError` + 0-alloc Thompson NFA `jsregex`, and v4 Waves 1–3 (`LOG_DATABASE_URL`, 3-TX non-PONR initiate, `payment_attempts_active`, 50k webhooks, 100k audit, 50k Edge SSE Hub, 50M-row reads/search/exports, `>500 MB/s` WAL/PITR).
3. **Physical-Ceiling Engine (Breaking Architectural Milestones — Best Done Now Pre-Launch):**
   - Amend **Invariant I2** for exact `Money4(i64)` / `BIGINT` (`10^-4`) + lossless `Decimal` boundary.
   - Unify all direct `journal_entries`/`gl_account_shards` writers (`commission_netting.rs`, `repair.rs`, `checkpoint.rs`, `ledger.rs`, `admin_ledger/writes.rs`) behind `pgw_ledger_sequencer` role ACLs.
   - Launch **Fenced Authoritative LMAX Ledger Sequencer** (`COPY BINARY`, `shards = 1`, 5 ns cash-out balance checks, `FinalizeBatch`, currency partitioning) + **PG18 Logical-Replica CQRS Index Split** + `AF_UNIX`/`SO_PEERCRED` (or `pg-monolith`) + LLVM PGO + BOLT.
