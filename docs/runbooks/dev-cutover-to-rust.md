# Development stack: Rust/ntex (`pgctl local`)

The TypeScript backend services (`core-back`, `admin-back`, `merchant-back`, `checkout-back`,
`fake-rails-back`, and `deploy/`) have been retired and removed from the repository under tags
`ts-deploy-final` and `ts-backend-final`. All development and release runtime paths run natively on
`backend-rs/` (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`,
`backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`, `wal-fetch`). There is no second stack to
cut over from and no PM2 process to stop.

See `design/14-rust-port/10_retiring_typescript_backend.md` for the retirement record and
`backend-rs/pgctl.dev.toml.example` for the local desired-state document.

`scripts/dev-cutover-to-rust.sh` is kept under its historical name but is **inspect-only**: it
validates the checkout and prints the command to run; it never starts, stops or tags a process.

## Prerequisites

- PostgreSQL 18 is running (`./scripts/prepare-databases.sh` creates the roles and databases and
  applies schema **v48** with `core-rs migrate deploy`).
- Rust binaries are built: `cd backend-rs && cargo build --release --workspace`.
- `pgctl.toml` exists (if it is absent the script prints the `cp backend-rs/pgctl.dev.toml.example …`
  command; it never writes the file itself) and the database URL is in a mode-0600 secret store
  (`PGCTL_SECRETS_FILE`, default `.local/pgctl-local/secrets.env`).
- mTLS PKI (`pgctl pki dev`, default `.local/certs`).

## Inspect

```bash
./scripts/dev-cutover-to-rust.sh preflight      # binaries, config, PKI, database reachability
./scripts/dev-cutover-to-rust.sh status         # loopback listeners (read-only)
./scripts/dev-cutover-to-rust.sh certs          # PKI presence and the inventory command
./scripts/dev-cutover-to-rust.sh verify         # pgctl local smoke against a running stack
```

## Start the stack

The script prints the exact command; run it yourself:

```bash
./scripts/dev-cutover-to-rust.sh start
#   PGCTL_LOCAL_STATE_DIR=.local/pgctl-local PGCTL_SECRETS_FILE=.local/pgctl-local/secrets.env \
#     backend-rs/target/release/pgctl --config .local/pgctl-local/pgctl.toml local up --profile full
```

`pgctl local up` supervises the Rust services recorded in `.local/pgctl-local/run.json`. Use
`PGCTL_LOCAL_PROFILE=core` (or `merchant-demo`) to start fewer services, and
`PGCTL_LOCAL_CONFIG=/path/to/pgctl.toml` to use another document.

The portals are separate Vite previews served by `./scripts/codespaces-start.sh` (or
`./scripts/deploy-localhost.sh`); `pgctl local` starts the backend listeners only.

## Verify and inspect

`./scripts/dev-cutover-to-rust.sh verify` runs `pgctl local smoke`, which probes every loopback
listener and exits non-zero when one is down. A real payment journey is in
`scripts/codespaces-smoke.ts` (the launcher runs it as `./scripts/codespaces-start.sh smoke`).

## Stop

```bash
./scripts/dev-cutover-to-rust.sh stop
#   PGCTL_LOCAL_STATE_DIR=.local/pgctl-local pgctl --config .local/pgctl-local/pgctl.toml local down
```

## Migrations and the schema

- Apply migrations with `cd backend-rs && cargo run -p core-rs -- migrate deploy`; the current
  schema is **v53** (`backend-rs/db/migrations`, 82 migrations). `migrate lint` validates the SQL, `migrate status`
  prints applied/pending and the schema version.
- The API surface gate is `cargo run -p core-rs -- routes check` (672 core routes plus the edge
  inventories).

## Historical compatibility aliases

`switch`/`up` print the start command and `rollback`/`down` print the stop command, so older
operator notes keep working. Neither touches a TypeScript or PM2 process, because none ships.

## What this skips

- Progressive/shadow rollout, canary, 7-day all-Rust soak and 30-day cold standby.
- Production benchmark certification (`S1–S8`) and multi-host `pgctl` labs.
- Data migration/backfill — the retired and current stacks already use the same schema and database.

The frozen golden vectors, seed snapshots and report transcripts under `backend-rs/tests/` and
`backend-rs/bins/core-rs/src/seed/data/` are preserved.
