# Round 6 — Audit Findings (`core-rs` CPU/allocation surgery, X-04..X-05)

Two read-only auditors scanned the checkout/guard/flow/ledger hot path, the edges, the 500k-row
list/export paths and the report engine. Findings are ordered by expected win on the R5 baseline
(W1 `fat` peak TBD; `core-rs` was ~318% CPU at 1,300+ j/s in Campaign 1).

## P1 findings (implemented this round where safe)

### [R6-01] P1 — Flow/step specs are deep-cloned on every phase/step (`Arc` cache defeated)
- `crates/pg-flow-engine/src/adapters/provider.rs:108-115` (`load_steps` → `Arc::unwrap_or_clone`);
  the cache keeps one reference at `:34,:99`, so `unwrap_or_clone` always deep-clones the whole
  `Vec<FlowStep>` (URL templates, parameters, status rules, `Value` constants).
- Callers: `engine.rs:531`, `:682`, `:1496`, `:1534`; `cancel_at_gateway`/`resend_otp` load twice.
- **Fix:** keep `Arc<Vec<FlowStep>>` from the cache through `run_phase`/`advance_step`; remove the
  double `get_steps` pre-checks.

### [R6-02] P1 — Guard velocity runs one aggregate query per matching rule per initiate
- `crates/pg-guard/src/pipeline.rs:2029-2073`; 4-7 `COUNT/SUM` scans of `payment_attempts` per
  initiate inside the guard transaction (the production wiring has no `VelocityCounter`).
- **Fix:** one `QueryBuilder` with a `UNION ALL` branch per rule (same predicates/binds), evaluated
  against borrowed rules; exact count/total semantics preserved.

### [R6-03] P1 — Template rendering clones the whole context roots per placeholder
- `crates/pg-flow-engine/src/selector.rs:282-300` (`Value::Object(roots.clone())` per lookup);
  roots built with ~11 map clones in `step.rs:115-155`; called on every idempotency template.
- **Fix:** build one root `Value` per render, short-circuit the direct-root lookup, and only build
  `template_roots` when the template contains `{{`.

### [R6-04] P1 — `run_phase` rebuilds a full `StepContext` per step
- `engine.rs:713-733`: two state clones, `context_fields` clone, `context_map()` (~20 formatted
  strings), credentials and PAN-name vectors cloned per step.
- **Fix (partial, low risk):** derive the context once per phase where state is immutable across a
  step, and pass slices for PAN names. Full in-place state mutation is deferred to R8 with the
  sealed-cursor semantics review.

### [R6-05] P1 — Checkout catalog deep-clones every rail/route/credential/profile per pay page
- `routes/checkout/visible_rails.rs:330-352`, call sites `pay.rs:143`, `initiate_writes.rs:252`;
  `resolve` clones matched rows again at `:857-871`.
- **Fix:** hold the metadata behind `Arc` and borrow it; for initiate resolve only the requested
  rail. (Behavior unchanged; daily-cap computation still reads the same map.)

## P2 findings (implemented if cheap, else tracked)

- **[R6-06] AML window stats clone** — `pipeline.rs:989` clones up to 1,000 `Decimal` amounts per
  initiate from an `Arc`. Fix: borrow/`Arc` the stats.
- **[R6-07] Screening full normalization/hash even with an empty watch list** — `pipeline.rs:1920`;
  `screening.rs:845-948`. Fix: clear fast-path + lazy input hash on the guard path only.
- **[R6-08] Full-row name-based decoding** — `AttemptRow` (~40 fields) / `LinkRow` / `MerchantRow`
  decode by column name on every attempt read. Fix: positional `try_get_unchecked` (deferred: wide,
  error-prone; the R6 win is small next to the clones).
- **[R6-09] Core route lookup allocates method+path strings per request** — `routes/mod.rs:244-269`.
  Fix: `HashMap` keyed by `&str`-compatible keys / `Borrow<str>`.
- **[R6-10] Credential maps rebuilt/cloned per phase and per step** — `egress.rs:445-460`,
  `engine.rs:724`. Fix: `Arc` credential maps.
- **[R6-11] Ledger template validated twice + Value/String only for a hash** — `poster.rs:190-208`,
  `:340-352`. Fix: validate once; hash via `serde_json::to_writer` into SHA-256 (byte-identical).
- **[R6-12] Step executor repeats URL compile and allowlist normalization** — `step.rs:954/1002`,
  `:1025-1063`. Fix: precompute normalized host sets; render once.
- **[R6-13] Gateway response/log clones per step** — `engine.rs:648,667,670,753`; `step.rs:596+`.
  Fix: `Arc<Value>`/`mem::take` (deferred: logging redaction order must stay exact).
- **[R6-14] Initiate/confirm tail round trips** — details upsert awaited, LSN query separate
  (`initiate_writes.rs:1795-1915`, `confirm_writes.rs:1225-1438`). Fix: `tokio::join!`/best-effort.
- **[R6-15] Edge copies** — checkout clones `HeaderMap`/path/query per request; admin decodes JWT
  claims 3-4× and `body.to_vec()` per response. Fix: extract only needed headers, parse claims once,
  pass `Bytes`.

## Report / 500k list findings (from the scale auditor)

- Search performs one uncached `feature_flags` query **per provider** (21 per search) and runs the
  21 providers strictly sequentially (`search.rs:356-404`). Fix: read the Arabic flag once per
  request; bounded `buffered(4)` fan-out after that (order/partial/tookMs preserved).
- Report datasets execute sequentially although the executor was designed for 4-way
  (`report_host.rs:800-804` vs `executor.rs:744-759`), `finish()` deep-copies every row twice and
  re-resolves PII columns per row, transforms clone the whole dataset map even with none, and
  `verification_hash` materialises 2-3 full copies. Fixes: `prepare` + `buffered(4)` + `finish`;
  consume owned results; precompute PII columns; take datasets by value; stream the hash.
- Report `RESULT_CACHE` is bounded by 500 entries, not bytes; a max bundle exists ~3× in memory.
  Fix: `Arc<Value>`/byte budget.
- Search `MATERIALIZED` GIN branch and merchant LATERAL (R4) are exact and bounded (re-reviewed).

## Hot-path safety flags

- No `unwrap`/`expect`/`panic!` in production paths of the audited crates; lock poisoning handled.
- `serde_json::to_string(...).unwrap_or_else(|_| "{}")` on sealed state (engine/step) silently
  degrades on a serialization error — track for R8 (should log/return, not send `{}`).
- Unbounded/weak caches: guard `SETTINGS_CACHE` (key-space bounded), AML-window shard retains only
  expired entries when over cap, `live_route_sandbox_cache().pinned_to_sandbox` never evicts, flow
  provider clears wholesale at 2,048 (stampede cliff). Track for R8.
- Step-log channel `try_send` drops records on a full queue (`store.rs:1420-1429`) with an
  `eprintln!`; add a dropped-records metric/backpressure in R8.
- `ROW.get(...)` decode panics in the merchant statement export (`wallets.rs:711-717`) are caught by
  the global panic guard as 500; convert to `try_get` opportunistically.
