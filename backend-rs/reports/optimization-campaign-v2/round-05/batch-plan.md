# Round 5 — Batch Plan (`fat`-LTO midpoint milestone)

**Theme:** fat-LTO rebuild of every binary + fresh-install (W9) + full W1–W6/W8 battery at the
campaign midpoint. No new behavior is added in this round; the only code state is R1–R4 (already
reviewed and tested).

## Steps

1. **Fat build** — `CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
   CARGO_PROFILE_RELEASE_DEBUG=0 RUSTFLAGS="-C target-cpu=native" cargo build --release
   --workspace`; record start/end and the ten binary timestamps/sizes.
2. **W9 fresh install** — drop/create `payment_gateway_monolith_w9`, `core-rs migrate deploy`
   (73), `seed base`, `seed fake-rails`, `admin dev-users`, start the full `pgctl local` profile,
   then `pg-bench fixtures --links 20` + `run --profile as-deployed --closed-loop --stages 2`
   (15 s). Record schema version, seed counts and the smoke result; compare with R0.
3. **W1/W3** — checkout-e2e closed-loop 8..128, mixed, page, link-create (the R1 harness).
4. **W2** — co-located tax at C=32.
5. **W4** — direct `pg_ledger` posters 1..64 with D1–D5.
6. **W6** — 60 s idle (first + steady), 500k-row endpoint matrix, index/HOT state.
7. **W8** — double-confirm, duplicate idempotency, single-use, cross-tenant, panic scan.
8. **Invariant gate** — fmt, clippy (workspace, `-D warnings`), golden manifest, `migrate lint`
   (73), `schema snapshot --check`, `schema check-sql-objects --strict`, `routes check` (653),
   project-design build/`--check`, `git diff --check`.
9. **Comparison** — R5 vs R0 vs R1 table in `round-report.md` and `SCORECARD.md`.

## Pass criteria
- All ten fat binaries build from the current source.
- W9 fresh install reaches `SUCCEEDED` with 73 migrations and the seeded users.
- W1 ≥ R0 within noise; W2/W4 ≥ R0 within noise; W3/W6 ≥ R1; W8 single-use has 0 × 500 (fixed) and
  0 panics; every invariant gate passes.
