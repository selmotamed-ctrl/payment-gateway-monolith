# Round 0 — Batch Plan (baseline only)

No production code changes. The round exists to capture an immutable, honest baseline before any
optimization:

1. Drop and recreate the Live database; `core-rs migrate deploy` (68 migrations, schema 48);
   `seed base`, `seed fake-rails`, `admin dev-users`; verify GL shard widths and durability
   (`synchronous_commit=on`, `fsync=on`).
2. W9 dev-parity: `pgctl local up` with the SQLite Fake Rails and ZERO benchmark acceleration flags;
   `checkout-e2e @ C=2` smoke.
3. Build all 10 binaries under `fat` LTO (`CODEGEN_UNITS=1`, `target-cpu=native`).
4. W1-W4 (`pg-bench`), W5 (`pg_stat_statements`, indexes, HOT, WAL, EXPLAIN), W6 (500k-row scale
   database copy + 60 s idle window + endpoint matrix + Object Vault mTLS round-trip),
   W8 (double-confirm, duplicate idempotency, single-use, cross-tenant, panic scan).
5. Record every artifact; no benchmark-only switch may leak into `pgctl` defaults.

Outcomes and hand-offs are in `audit-findings.md`; the scorecard row is in
`../SCORECARD.md`.
