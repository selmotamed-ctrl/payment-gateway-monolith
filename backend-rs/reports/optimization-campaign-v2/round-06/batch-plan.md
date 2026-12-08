# Round 6 — Batch Plan (`core-rs` CPU/allocation surgery, X-04..X-05)

**Theme:** remove per-payment CPU/allocation without touching money semantics, ledger atomicity,
error envelopes or wire bytes. Build: thin LTO (`core-rs` scope).

## Executed in this round

| Item | Change | Why |
| :--- | :--- | :--- |
| R6-01 flow steps | hold the cached `Arc<Vec<FlowStep>>` through `run_phase`/`advance_step`; remove `Arc::unwrap_or_clone` and double `get_steps` calls | deep clone of the whole step list per phase/step |
| R6-02 velocity | one `UNION ALL` aggregate query for all matching velocity rules instead of 4-7 scans; borrow rules | largest remaining DB block on initiate |
| R6-03 templates | one root `Value` per `render_context_template`, direct-root short-circuit, roots only when `{{` present | full roots clone per placeholder |
| R6-04 phase context | build the attempt map / PAN name slices once per phase where state is immutable; pass slices | two state clones + ~20 formatted strings per step |
| R6-05 AML stats | borrow/`Arc` `AmlWindowStats` instead of cloning the amount vector | up to 1,000 `Decimal` copies per initiate |
| R6-06 search flag | read `arabic_fts_search` once per search request (`set_arabic_fts_enabled`); `plane` removed from `providers::run` | 21 extra round trips per full search |
| R6-07 route lookup | avoid method/path `String` allocations in the static/dynamic route lookup | every core request |
| R6-08 report fast paths | deferred to R7 (report/object storage round): asset preload/transform/`finish` copies need a larger refactor than the round allows | report runs on the 500k DB |

## Deliberately deferred (with reason)

- **Positional `FromRow` decoding** (`AttemptRow`, `LinkRow`, `MerchantRow`): ~40 fields × several
  reads; wide, error-prone change for a small win next to the clones. R8 (zero-unwrap/decoding
  hardening) with a full column-order test.
- **`run_phase` fully in-place state mutation**: interacts with the sealed flow cursor and audit
  snapshots; only the safe subset above ships now. R8 design pass.
- **Report `finish()` owned-row consumption / byte-budget cache / `verification_hash` streaming**:
  report-only, large refactor; R7 (report/object-storage round) or R8.
- **Edge header/JWT copies**: R7 (edge BFF/SSE round).
- **Step-log drop metric / `to_string(...).unwrap_or("{}")` sealed-state fallback**: R8.

## Verification plan

- `cargo test -p pg-flow-engine --lib`, `-p pg-guard --lib`, `-p pg-db`, the core checkout/guard
  DB suites, search tests, golden vectors, `routes check`.
- W1/W2/W3/W4/W6/W8 rerun (thin) against the R5 baselines; focus on `core-rs` CPU per journey and
  p99 at the stable concurrency, not only peak.
- Adversarial review of the diff before the build (velocity SQL, Arc lifetimes, borrow/aliasing,
  no Decimal/money change); 0 panics in the logs.
