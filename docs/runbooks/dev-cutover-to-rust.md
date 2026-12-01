# Dev cutover: TypeScript backends → Rust

This is the **development-only** cutover. It is a runtime handover on the same PostgreSQL database
(no data migration, no progressive rollout, no 30-day cold standby). The TypeScript stack is tagged
and can be restarted at any time until you deliberately delete it.

Use the full R0–R9 plan in `design/14-rust-port/10_retiring_typescript_backend.md` only when there
is production traffic or data to protect.

## Preconditions

- PostgreSQL 18 is running and the dev database (and its sandbox database) is already
  migrated/seeded by the TypeScript launcher.
- The TypeScript stack has been started once, so `.local/codespaces/secrets.env` and
  `core-back/certs/` exist.
- Rust release binaries are built: `cd backend-rs && cargo build --release --workspace`.

If PostgreSQL needs a password, export a complete `DATABASE_URL` before running the script.

## Cut over

```bash
./scripts/dev-cutover-to-rust.sh preflight
./scripts/dev-cutover-to-rust.sh switch --execute
```

`switch --execute` does four things:

1. tags the current commit `ts-dev-final-<UTC timestamp>`;
2. stops only the TS **backends** (the Vite portal previews stay up);
3. starts `core-rs`, the three edges, `fake-rails-rs` and the object-storage daemon through
   `pgctl local up --profile full`, reusing the TS database, certificates and Fake Rails/vault state;
4. waits for every listener and runs the real payer smoke test. A failed verification restores the
   TypeScript backends automatically.

If the portals were stopped, start them in another terminal:

```bash
./scripts/codespaces-start.sh start full
```

## Verify and inspect

```bash
./scripts/dev-cutover-to-rust.sh verify
./scripts/dev-cutover-to-rust.sh status
```

`status` uses `pgctl local status`; the `nginx` rows are expected in this dev profile because the
cutover uses the Vite portal previews, not nginx.

## Roll back

```bash
./scripts/dev-cutover-to-rust.sh rollback
```

This stops the Rust supervisor and restarts the TS stack. The database is untouched.

## Delete TypeScript (only after the gate)

Deleting is irreversible, so the script prints it instead of running it. First complete the
decoupling work in R4–R6 of the retirement plan (tests, UAT Studio, scripts, CI, docs). Then:

```bash
git tag ts-backend-final
git rm -r core-back admin-back merchant-back checkout-back fake-rails-back deploy
```

The frozen golden vectors, seed snapshots and report transcripts under `backend-rs/tests/` and
`backend-rs/bins/core-rs/src/seed/data/` must be kept.

## What this skips

- Progressive/shadow rollout, canary, 7-day all-Rust soak and 30-day cold standby.
- Production benchmark certification (`S1–S8`) and multi-host `pgctl` labs.
- Data migration/backfill — both stacks already use the same schema and database.
