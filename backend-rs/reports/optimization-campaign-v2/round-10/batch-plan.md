# Round 10 — Batch Plan (final fat build, fresh install, full gate, executive report)

**No product code changes are planned.** R10 builds the R1–R9 tree with the shipping profile and
repeats the full verification, then writes the executive comparison.

## Steps
1. **Fat build**: `CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
   CARGO_PROFILE_RELEASE_DEBUG=0 RUSTFLAGS="-C target-cpu=native" cargo build --release
   --workspace`; record duration and the ten binary sizes/timestamps.
2. **W9 fresh install**: empty `payment_gateway_monolith_w9` → 73 migrations → base/Fake Rails/dev
   users → full `pgctl local` profile → closed-loop C=2 smoke (benchmark fast flags).
3. **W1/W3** on a fresh main DB: checkout-e2e 8..128, mixed, page, link-create.
4. **W2** co-located C=32; **W4** ledger posters 1..64 (D1–D5); **W6** 60 s idle first/steady +
   500k matrix; **W8** double-confirm/idempotency/single-use/cross-tenant/panics.
5. **Verification gate**: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --
   -D warnings`; golden manifest; `core-rs migrate lint`; `routes check`; `schema snapshot --check`;
   `schema check-sql-objects --strict`; `schema codegen --check`; full `cargo test --workspace`
   (DB-backed with the test DB + audit/log where available); project-design build/`--check`;
   `git diff --check`.
6. **Executive report**: R10 vs R5 vs R0 per W1–W9, invariants I1–I9, residual risks, and the
   artifact index; update `SCORECARD.md` and `TRACKER.md`.

## Pass criteria
All ten fat binaries build; W9 reaches SUCCEEDED with 73 migrations; W1 ≥ R5 within noise; W2/W4 ≥
R5 within noise; W3/W6 ≥ R1; W8 0 × 500/0 panics; every gate command passes (or the environment
limitation is stated); the executive report has R0/R5/R10 columns.
