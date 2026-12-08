# Round 5 — Adversarial Diff Review

R5 adds **no code changes**: the fat build is compiled from exactly the R1–R4 source that passed
the R2/R3/R4 adversarial reviews (including the final merchant-branch LATERAL pass). The R4 review
records no open P0/P1; the only P3 notes carried forward are:

- Full-search tail for rare terms is dominated by other providers (~175 ms) — R6/R8.
- `MATERIALIZED` bound is workload-acceptable (~16 MB worst case) — revisit if a real term shows it.
- Secondary settings/template writers remain TTL-bounded for freshness (30 s/60 s) — not correctness.

## Pre-build verification of the R5 source state

- `cargo test -p pg-guard --lib` 74 passed; `core-rs --lib security::mfa` 8; `pg-workers --lib
  cases::` 10; `lifecycle_workers::notification` 15; `core-rs --lib routes::search` 11 — all green
  on the final source.
- No panics in the core/edge/Fake Rails/object-storage logs after the W8/repro/search runs.
- `cargo fmt --all` applied before the fat build; the build uses the committed release profile
  (`lto = "fat"`, `codegen-units = 1`) with `-C target-cpu=native`.

**Verdict: no P0/P1; the fat build is authorized.**
