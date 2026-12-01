# Dev cutover: TypeScript backends -> Rust (Completed)

The TypeScript backend services (`core-back`, `admin-back`, `merchant-back`, `checkout-back`, `fake-rails-back`, and `deploy/`) have been retired and removed from the repository under tags `ts-deploy-final` and `ts-backend-final`. All development and release runtime paths now run natively on `backend-rs/` (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`, `wal-fetch`).

See `design/14-rust-port/10_retiring_typescript_backend.md` for the full retirement specification.

## Prerequisites

- PostgreSQL 18 is running (`./scripts/prepare-databases.sh` creates roles and databases).
- Local dev mTLS PKI exists (`cargo run -p pgctl -- pki dev`, writing `.local/certs`).
- Rust binaries are built: `cd backend-rs && cargo build --release --workspace`.

## Start the local Rust stack + portals

```bash
./scripts/codespaces-start.sh start full
```

Or run `./scripts/deploy-localhost.sh`.

## Verify and inspect

```bash
./scripts/codespaces-start.sh status
./scripts/codespaces-start.sh smoke
```

Stop with `./scripts/codespaces-start.sh stop` (which delegates to `pgctl local down`).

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
