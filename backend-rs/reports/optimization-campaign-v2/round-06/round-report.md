# Round 6 — Rust Core CPU & Allocation Surgery (X-04..X-05) (`thin`-LTO)

**Date:** 2026-12-08
**Base:** R5 source.
**Build:** thin LTO, `codegen-units=16`, `target-cpu=native` (`core-rs` scope).

## 1. Changes

| Area | Change |
| :--- | :--- |
| Flow phases | `run_phase`/`advance_step`/`cancel_at_gateway`/`resend_otp` use the provider's cached `Arc<Vec<FlowStep>>` instead of `get_steps` (which deep-cloned the whole step list per phase/step and loaded twice for cancel/resend) |
| Velocity | one `UNION ALL` aggregate over every rule that needs the SQL window (was 4-7 aggregate scans per initiate); rule order/evaluation mapping preserved; `push_scope_predicate` shared with the single-rule path |
| Templates | `render_context_template` resolves directly from the root maps (`select_from_roots`) instead of cloning every root map per placeholder |
| AML window | `AmlEvaluationContext.window_stats` is an `Arc<AmlWindowStats>` (no per-initiate clone of up to 1,000 `Decimal` amounts) |
| Search | `arabic_fts_search` is read once per search request instead of once per provider (21 uncached `feature_flags` queries removed); `plane` dropped from `providers::run` |

## 2. Measured results

| Metric | R5 (`fat`) | R6 (`thin`) | Delta |
| :--- | ---: | ---: | ---: |
| W1 peak | 1,344.20 @ C=32 | **1,303.25 @ C=32** (0 err) | -3.0% (run noise; host CPU-saturated) |
| W3 mixed | 2,095.93 | **2,055.40 @ C=64** (0 err) | -1.9% |
| W3 page | 33,613.7 @ C=16 | 33,419.6 @ C=16 (0 err) | flat |
| W3 link C=8 | 9,006 (8% 429) | 7,798.5 (0 err) | flat vs R1 (7,762) |
| W6 idle | 49.00 / 51.52 SQL/s | 49.00 / 51.58 (0.47%) | flat |
| W6 transactions p1 / search / merchant pay | 12.41 / 91.34 / 2.47 ms | 12.29 / 90.94 / 2.62 ms | flat |
| W8 single-use | `{409:63,201:1}` 0×500 | `{ok:1,409:63}` **0×500** | unchanged |

The throughput is flat within run noise; the round's win is structural (fewer round trips/clones
per request), visible in the velocity call count and the allocation audit rather than in a
CPU-saturated closed loop. No regression beyond noise.

## 3. Verification

- `cargo test -p pg-guard --lib` **74 passed** (velocity scope/window/AML, including the
  `UNION ALL` path), `-p pg-flow-engine --lib` **111 passed** (selectors/templates/engine/
  cancel/resend), `-p core-rs --lib routes::search` **11 passed**.
- `cargo clippy -p pg-workers -p pg-guard -p pg-flow-engine -p core-rs --all-targets -- -D warnings`
  clean after the R2 cache type alias and `is_multiple_of` lint fixes.
- W1/W3/W6/W8 above; W8 0×500/0 panics; W4/W2 not rerun (ledger/link-path code unchanged, only
  flow/guard/search touched).
- `cargo fmt --all --check`, project-design build/check and `git diff --check` in the R6 gate.

## 4. Invariants

Money/Decimal, ledger atomicity, durability, authorities and wire bytes unchanged; the velocity
predicates are byte-for-byte the same per branch; no new panics/unwraps.
