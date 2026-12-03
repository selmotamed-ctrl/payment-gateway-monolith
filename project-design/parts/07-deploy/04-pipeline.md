---
id: deploy.pipeline
title: Deployment Pipeline
status: implemented
confidence: high
last_verified: 2026-12-03
verified_against: rust-deploy-engine-pgctl-v3+working-tree
code:
  - backend-rs/bins/pgctl/src/cli.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/bins/pgctl/src/preflight.rs
  - backend-rs/bins/pgctl/src/build.rs
  - backend-rs/bins/pgctl/src/config_load.rs
  - backend-rs/bins/pgctl/src/commands_release.rs
  - backend-rs/bins/pgctl/src/deploy_remote.rs
  - backend-rs/bins/pgctl/src/commands_provision.rs
  - backend-rs/bins/pgctl/src/commands_ops.rs
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/bins/pgctl/src/release/mod.rs
  - backend-rs/bins/pgctl/src/release/build.rs
  - backend-rs/bins/pgctl/src/release/handoff.rs
  - backend-rs/bins/pgctl/src/release/manifest.rs
  - backend-rs/bins/pgctl/src/release/sign.rs
  - backend-rs/bins/pgctl/src/state.rs
  - backend-rs/bins/pgctl/src/watch.rs
  - backend-rs/crates/pg-deploy-plan/src/bootstrap.rs
  - backend-rs/crates/pg-deploy-plan/src/systemd.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - backend-rs/crates/pg-deploy-plan/src/portal.rs
  - backend-rs/crates/pg-deploy-plan/src/mode.rs
  - backend-rs/crates/pg-deploy-plan/src/resources.rs
  - backend-rs/crates/pg-deploy-plan/src/telemetry.rs
  - backend-rs/crates/pg-deploy-plan/src/diff.rs
  - backend-rs/bins/core-rs/src/migrate/**
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/bins/core-rs/src/cli/admin.rs
  - backend-rs/bins/core-rs/src/cli/cases.rs
  - deploy/deploy.sh
design_sources:
  - design/03-deployment/smart_env_driven_deployment_engine_v3_plan.md
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#6-ordered-14-step-multi-host-deployment-pipeline
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#2-complete-deploy-directory-structure
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#61-upgraded-deploydeployenvexample-horizontal-node-arrays--individual-storage-solutions
  - design/14-rust-port/07_deploy_engine_v2.md
tests:
  - backend-rs/bins/pgctl/src/release/**
  - backend-rs/bins/pgctl/src/deploy_remote.rs
  - backend-rs/bins/pgctl/src/commands_release.rs
  - backend-rs/bins/pgctl/src/commands_ops.rs
  - backend-rs/bins/pgctl/src/lab/**
  - backend-rs/bins/pgctl/src/stress/**
  - backend-rs/crates/pg-deploy-plan/tests/**
gaps:
  - "Canary traffic weighted splits across multiple nodes remain future work; rolling restarts/handoffs apply across nodes sequentially or via HA groups."
  - "Migrations remain forward-only; database point-in-time recovery is owned by `backup-daemon-rs`."
---

# Deployment Pipeline

## 1. Purpose and scope

This part documents the actual deployment pipeline of the Rust engine: the order in which the `pgctl` and `core-rs` commands are run, what each stage reads and writes, the release layout, the systemd handoff, migrations and seeding, the post-deploy watch and rollback.

The TypeScript pipeline (`deploy/deploy.ts`, 14 numbered steps, PM2, rsync, `deploy/templates/**`, the pre-migration `pg_dump`) is removed. Storage provisioning has its own part (`deploy.storage`), certificates `deploy.pki`, firewall `deploy.firewall`, health `deploy.health` and the backup daemon `deploy.backup`.

## 2. Design intent (extracted and synthesized from ./design)

The design requires a strictly ordered deployment so storage and migrations are live before edge traffic switches:

1. validate and plan;
2. ensure PKI;
3. provision the storage tiers and the object vault;
4. migrate and seed the database;
5. install and start core;
6. Fake Rails, admin, merchant, checkout;
7. firewall;
8. verify;
9. watch and roll back if the release misbehaves.

It also requires atomic releases, a versioned archive, least-privilege credentials, zero-downtime handoff for stateless services and an explicit, reversible release pointer.

## 3. As-built architecture

### 3.1 Stages

A deployment is composed of these commands. Each prints what it will do and only changes a host with `--execute` (provision/service/firewall/deploy) or a non-dry-run flag.

| # | Stage | Command | Where it runs |
| :--- | :--- | :--- | :--- |
| 1 | Validate | `pgctl config validate --file pgctl.toml` | control host |
| 2 | Plan | `pgctl plan --file pgctl.toml [--json]` | control host |
| 3 | PKI | `pgctl pki init` / `pki issue --file pgctl.toml` / `pki verify` | control host |
| 4 | Storage | `pgctl provision apply --file pgctl.toml --target postgres\|pgbouncer\|redis\|audit-log\|clamav` | target hosts |
| 5 | Vault | `pgctl provision apply --target object-storage` | vault host |
| 6 | Backup | `pgctl provision apply --target minio` (managed S3) then `--target backup-daemon` | backup host |
| 7 | Nginx | `pgctl provision apply --target nginx` | edge hosts |
| 8 | Monitoring | `pgctl provision apply --target observability` | monitor host |
| 9 | Migrate | `core-rs migrate deploy` (owner/session URL) | core host |
| 10 | Seed | `core-rs seed base`, `seed fake-rails`, `seed synthetic` | core host |
| 11 | Release | `pgctl release build --out <dir> --bin-dir target/release --file pgctl.toml`; `pgctl release sign` | build host |
| 12 | Distribute | `pgctl deploy --strategy local-build` (default) builds locally and copies; `--strategy remote-build` builds on the host; `--archive` keeps the staged-release path | build host / each host |
| 13 | Install | `pgctl service install <service> --file pgctl.toml --execute` (dependency order) | each host |
| 14 | Release switch | `pgctl deploy --file pgctl.toml --execute` (build + copy + restart) or `pgctl deploy --archive <archive> --file pgctl.toml --execute` (staged handoff) | each host |
| 15 | Firewall | `pgctl firewall apply --execute`, then `pgctl firewall verify` | each host |
| 16 | Verify | `pgctl plan --json` verification list, `pgctl local smoke`, service probes (see `deploy.health`) | control host |
| 17 | Watch | `pgctl watch --file pgctl.toml --samples samples.json` | control host |
| 18 | Rollback | `pgctl rollback [--to <release>] [--current-schema N]` | each host |

`pgctl provision plan --target all` prints every storage and service plan in one document; it is plan-only because each target keeps its own apply path (secret resolution, credential uploads, health probes), so converging them from one command would hide which target failed after a partial run.

### 3.1a Read-only preflight

`pgctl cutover preflight --file pgctl.toml [--release <archive|dir|manifest>] [--bin-dir target/release] [--probe-timeout-ms N]` is the only preflight command today. Since the TypeScript retirement a missing parity ledger is a warning, not a blocker (there is no TypeScript backend left to compare against); a ledger passed with `--parity-ledger` is still enforced. It reads the operator filesystem and, with a non-zero probe timeout, the configured endpoints, and reports named checks:

- the release archive exists and matches its `.sha256`; the manifest parses and its identity matches;
- the Rust binaries exist (staged `bin/` or archive);
- the database schema is inside the release's `schema_min`/`schema_max` when known;
- PostgreSQL, PgBouncer, Redis, backup and object storage are reachable when configured;
- the `LoadCredential` material the units need exists, and private keys are not world-readable;
- the parity ledger has no `todo`/`scaffold` routes (when a ledger is present);
- disk (2 GiB hard, 5 GiB warning) and memory (256 MiB hard, 1 GiB warning) leave headroom.

The report is a blocker list; `--probe-timeout-ms 0` skips the network probes. `pgctl cutover apply` and `rollback` are retired: the TypeScript (PM2) stack they hand over from no longer ships, so only `plan`, `preflight` and `status` remain, and a mutating call is refused unless `PGCTL_ALLOW_RETIRED_CUTOVER=1` is set for a historical replay. Rust-to-Rust releases use `pgctl deploy` and `pgctl rollback`.

### 3.1b Local test stack (verified 2026-12-03)

The local test deployment uses the same document and the `pgctl local` supervisor instead of the
18-stage remote pipeline. The operator input is `deploy/deploy.env.local-test`; the generated
state is `.local/pgctl-local/pgctl.toml` plus `.local/pgctl-local/secrets.env`:

```bash
pgctl config import --env-file deploy/deploy.env.local-test \
  --out .local/pgctl-local/pgctl.toml --secrets-out .local/pgctl-local/secrets.env
pgctl config validate --file .local/pgctl-local/pgctl.toml
PGCTL_SECRETS_FILE=.local/pgctl-local/secrets.env \
PGCTL_LOCAL_STATE_DIR=.local/pgctl-local \
  pgctl --config .local/pgctl-local/pgctl.toml local up --profile full
```

`local up` renders one private `config.env` per service under `<state>/env`, starts the eight
Rust services in dependency order (Live/Sandbox core, three edges, Fake Rails, vault, backup),
waits for each listener, supervises them and records the pids in `run.json`. `local down` stops
only the processes it started and verifies the command line so a recycled pid is not signalled.

Local-only wiring that the renderer now owns:

- backup `BACKUP_WAL_SPOOL_DIR`/`BACKUP_STAGING_DIR` are redirected inside the state directory
  (the production `/var/lib/pg-backup/...` paths are service-owned);
- `WAL_FETCH_BIN` points at the absolute `target/release/backup-daemon-rs` so a restore drill’s
  scratch PostgreSQL can decrypt WAL;
- the `[communication]` table is rendered as `COMMUNICATION_*`, `SMTP_*`, `SMS_*` and `GOOGLE_*`
  variables for the core (without them merchant sign-in refuses email unconfigured);
- the object vault, Fake Rails and backup client certificates/KEK are rendered into the core and
  backup environments.

The local stack is installed as systemd units from `scripts/local-deploy/systemd` by
`scripts/local-deploy/install-units.sh`: `pg-local-stack` (the supervisor), `pg-local-mail-sink`, the four
Vite portal previews and `pg-local-uat-studio`. `DEPLOYMENT_GUIDE.md` documents the full
single-host procedure, the verification matrix, the compact seed and the backup/drill acceptance.

### 3.2 Release build

`pgctl release build` produces:

```text
<out>/
├── pg-release-<version>-<commit>.tar.zst
├── pg-release-<version>-<commit>.tar.zst.sha256
├── pg-release-<version>-<commit>.tar.zst.minisig   # pgctl release sign
├── manifest.json
└── deploy-plan.json                                # sidecar for the handoff diff
```

The archive contains:

- `bin/`: `core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`, `wal-fetch` (mode 0755);
- `share/db/`: the Prisma-compatible migrations and the SQL allowlist assets, so `core-rs migrate deploy` works from the release tree;
- `rendered/plan.json`: the full `Plan`;
- `rendered/route-table.json`: the edge route table (`pgctl route-table`);
- `rendered/workers.json`: the worker ownership document (`pgctl workers handover`);
- `rendered/units/**`: one systemd unit per Rust service, plus the `@next` template and drop-ins for handoff-capable services;
- `sbom.json`, `manifest.json`.

The archive is deterministic (fixed timestamp from `SOURCE_DATE_EPOCH`/`--epoch`, no host names). `pgctl release verify` checks the minisign signature; `pgctl deploy` also verifies the `<archive>.sha256` sidecar when it exists. `--workers ts|rs` only exists to replay a historical archive; the default is `rs`.

### 3.3 Release layout and units

```text
/opt/pg/
├── releases/<release-id>/              # immutable tree unpacked from the archive
└── services/<service>/
    ├── current -> /opt/pg/releases/<release-id>
    └── next    -> /opt/pg/releases/<release-id>    # only during a handoff

/etc/pg/<service>/
├── config.env                          # service environment, 0600 (see gaps)
├── current.env                         # APP_RELEASE/PGCTL_INSTANCE/readiness, written by deploy
└── next.env                            # staged instance, only during a handoff

/etc/pg/credentials/<service>/          # LoadCredential files, 0400, root-owned
```

The base unit runs the binary from `/opt/pg/current` with `EnvironmentFile=/etc/pg/<service>/config.env` and `EnvironmentFile=-/etc/pg/<service>/current.env`, a hardened profile (`NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`, `PrivateTmp`, a service account, `ReadWritePaths`, `SystemCallFilter=@system-service`) and `LoadCredential=` entries from `pg-deploy-plan::systemd::credentials_for`. A handoff-capable service's drop-in replaces `ExecStart` with its per-service `/opt/pg/services/<service>/current` link.

A slow Redis/PostgreSQL restart is not part of this step: provisioner-managed units are rendered and converged by `pgctl provision`, and the release archive never contains their binaries.

### 3.3a Build strategies (`pgctl deploy`)

`pgctl deploy` has three strategies:

| Strategy | Default | What it does |
| :--- | :--- | :--- |
| `local-build` | yes | Runs `cargo build --release --workspace` on the operator machine (unless `--no-build`), strips the binaries, packages `bin/`, `share/db/`, optional `portals/` and `uat/`, uploads one zstd archive over SSH, installs it under `<remote-dir>/backend-rs/target/release` and `share/db`, and restarts `--stack-unit` (default `pg-local-stack`). The deployment host needs no Rust or Node toolchain. |
| `remote-build` | no | Uploads `backend-rs/` (excluding `target/`) and runs `cargo build --release --workspace` on the target, then installs the binaries and `share/db` and restarts the unit. The target needs the Rust toolchain. |
| `archive` | when `--archive` is passed without a strategy | The historical staged-release path: verify the archive and manifest, record the release and, with `--execute`, run the local `SO_REUSEPORT` handoff. |

The `local-build` archive is one file and is capped at 64 MiB by the SSH uploader; the default
`--strip` keeps the nine binaries well below that. `--with-portals` builds and copies the four
SPA bundles, `--with-uat` copies the UAT Studio source and `dist/`, and `--keep-archive` keeps
the generated `pg-release-*.tar.zst` under `.local/pgctl/releases/`. The remote directory must
already contain the generated `pgctl.toml`, `secrets.env`, certificates and systemd unit; the
strategy ships artifacts, not first-run configuration.

### 3.4 Zero-downtime handoff

`pgctl deploy --archive <archive> [--execute]`:

1. Loads and validates the manifest and the archive checksum.
2. Loads the desired plan (`deploy-plan.json` next to the manifest, else `--file`/the global `--config`; with neither, handoff planning is skipped and the release is only recorded).
3. Compares the new plan and binary hashes with the previous release's sidecar (`plan_diff_with_artifacts`) and selects changed services.
4. Prints the switch steps and, when `--execute` is given (or `PGCTL_DEPLOY_EXECUTE=1`), runs the local handoff for every changed service that supports it.

The handoff (`release/handoff.rs`, `pg-deploy-plan::systemd`):

1. Refuses a remote host, a missing systemd, a second `@next`, or a release already current.
2. Installs the `@next` template and drop-in, writes `next.env`, points the per-service `next` link at the new release.
3. Starts `pg-<service>@next.service`; the unit has `ExecStartPost` probing `http://127.0.0.1:<port+40001>/health` and `pgctl` compares the reported release with the requested one.
4. Switches the per-service `current` link atomically, writes `current.env`, then starts/refreshes the main unit from the new link.
5. Drains the old instance with `SIGTERM` (bounded by `TimeoutStopSec=15`), then stops `@next` and verifies `systemctl is-active` and the link.

`SO_REUSEPORT` lets both processes bind the same port, so there is no window without a listener. Stateful services (Fake Rails SQLite, backup, object storage) and provisioner-managed services are restarted instead; the plan lists them under "not handoff-eligible". The state file (`$XDG_STATE_HOME/pgctl/state.json`, else `~/.local/state/pgctl/state.json`) records history and the current release; `--dry-run` prints the plan without recording or executing.

### 3.5 Migrations and schema

Migrations are part of the release tree and are applied by the Rust runtime, not by `pgctl`:

- `core-rs migrate deploy` applies the Prisma-compatible migrations under `share/db/migrations` (schema 48, 59 migrations at the time of writing) through the session-safe owner URL (PgBouncer `pgw_session` alias or a direct primary), never the transaction pool.
- `core-rs migrate lint` checks the migration set; `core-rs migrate status` reports applied/pending; `core-rs migrate resolve`/`reset` handle a failed or reset database.
- `core-rs schema snapshot --check`, `schema codegen --check` and `schema check-sql-objects --strict` keep the SQL-only objects and the report catalog in sync with the migrations.

Migrations are forward-only. The release manifest defines `schema_min`/`schema_max` so an old release cannot run against a newer schema, and `pgctl rollback --current-schema N` refuses a target whose `schema_max` is below the live schema. The Rust manifests do not populate those fields yet (see gaps), so today the guard is inert; an operator must check compatibility before rolling back.

There is no pre-migration `pg_dump`: the backup daemon is the PITR mechanism (`deploy.backup`). A backup before a risky migration is an operator step, not an engine step.

### 3.6 Seeding and bootstrap CLIs

`core-rs` provides the data commands the old `bun run db-seed`/`seed-*` scripts used:

| Command | Effect |
| :--- | :--- |
| `core-rs seed base` | Platform reference data: settings, gateways/rails/routes, templates, blueprints. |
| `core-rs seed fake-rails` | Fake Rails bridge and demo catalog. |
| `core-rs seed synthetic --profile compact\|standard\|stress` | Multi-year synthetic history (test server only). |
| `core-rs admin create` | First administrator (password/phone rules apply; MFA aware). |
| `core-rs admin dev-users` | Development users with the documented authorities. |
| `core-rs cases backfill` | Operator-case metadata and append-only timeline backfill. |
| `core-rs comms bootstrap` | Copy the deployment communication settings into Platform Settings on first run. |
| `core-rs audit legacy-evidence` / `currency-mismatch` / `spec-hashes` / `scrub-legacy-notifications` | Read-only audits and the one-off notification payload scrub. |

Seeding is idempotent per command and refuses production for the synthetic profile. `SEED_PRODUCTION_GUARD` is validated before `pgctl plan`, so a production document cannot request it.

### 3.7 Sandbox sync

After a Live release (or a reference-data change), `pgctl sandbox sync [--execute]` copies the allowlisted reference tables into the Sandbox database with a plane-fenced upsert merge and an audit row (`deploy.topology` section 3.9). It is deliberately a separate command: a Live deploy never writes Sandbox data implicitly.

### 3.8 Provisioning order

Within `pgctl provision`, targets are independent, but the dependency order is fixed:

1. `postgres`, then `pgbouncer`;
2. `redis`;
3. `audit-log` (audit and log clusters);
4. `clamav` (beside core, only in `clamd` mode);
5. `object-storage`;
6. `minio` when the backup store is managed;
7. `backup-daemon`;
8. `nginx`;
9. `observability`.

Each target plans, resolves secrets on the control host, uploads credentials with mode 0400, writes only changed files, restarts/reloads only when a restart-only setting changed or the unit was down, and verifies its own listener.

### 3.9 Watch and rollback

`pgctl watch --file pgctl.toml --samples samples.json` evaluates the post-deploy window configured in `[deployment.watch]`:

| Setting | Default |
| :--- | ---: |
| `enabled` | `true` |
| `window_minutes` | 10 |
| `max_error_bps` | 500 (5%) |
| `max_p95_ms` | 1500 |
| `max_worker_errors` | 50 |
| `auto_rollback` | `true` |

Samples carry `at_unix`, `requests`, `errors`, `p95_ms` and `worker_errors`. The decision is `healthy`, `continue` or `rollback`; a breached threshold without `auto_rollback` exits non-zero (alert), and `rollback` exits with the precondition code and prints the recommended release. The engine does not call `pgctl rollback` itself.

`pgctl rollback [--to <version-commit>] [--current-schema N] [--dry-run]`:

- picks the requested release or the previous one from the state file;
- refuses when `--current-schema` is supplied and the target's `schema_max` is lower (migrations are not rolled back);
- prints the same switch steps as `deploy` and updates the state when not `--dry-run`;
- does not move database data. Recovery from a bad migration is a restore drill (`deploy.backup`), not a rollback.

### 3.10 Lab and stress harness

- `pgctl lab validate|plan|bootstrap|run|teardown` drives a multi-machine laboratory from a lab document: it provisions machines, storage, the object vault, installs a release archive (`/opt/pg/releases/<id>`) and the units, runs the gates and produces a report. `LAB_*` environment variables gate the manual run.
- `pgctl stress run --scenario <name> [--destructive] [--intensity N]` exercises the real commands (provision/deploy/service/firewall) against the local stack and writes a redacted report. Scenarios include no-op redeploy, PgBouncer restart under load, rolling deploy, chaos recovery and fresh-database seeding.

Both are manual; CI runs the unit and plan tests, not the machines.

## 4. Contracts and invariants

- Validate and plan before touching a host; every apply/provision/service/firewall/deploy command is a dry run without `--execute`.
- Storage and migrations are live before core starts; core before the edges.
- A release is immutable; only the per-service `current` link (and legacy `/opt/pg/current`) is mutable.
- A handoff never has a window without a listener; a stateful service is restarted instead.
- Credentials are uploaded 0400 and referenced through `LoadCredential`; no secret is in argv, a rendered file or a log.
- Migrations are forward-only; no automatic schema rollback.
- A failed step stops the sequence; no later stage runs on a half-updated fleet.
- Rollback restores binaries and the release pointer, not the database.
- `pgctl deploy --strategy local-build|remote-build` restarts the supervised `pg-local-stack` unit; it is a binary/portal copy, not a per-service systemd install.
- The `archive` strategy still performs the local handoff only; run it on the target host.

## 5. Data / API / config / deployment surface

### CLI flags that matter to the pipeline

| Flag | Effect |
| :--- | :--- |
| `--file <toml>` / global `--config` | The desired state. |
| `--execute` | Actually connect/apply (provision, service, firewall, deploy). |
| `--dry-run` (deploy) | Print the handoff and switch steps; no state change. |
| `--json` | Machine-readable output on every command that supports it. |
| `--out <path>` (release) | Output directory for archive, manifest, checksum and sidecar. |
| `--bin-dir <path>` | Compiled binaries (`target/release`). |
| `--epoch`, `--version`, `--commit` | Deterministic release identity. |
| `--samples <json>` / `--now` (watch) | Watch input and evaluation instant. |
| `--to`, `--current-schema` (rollback) | Target release and schema guard. |
| `--secrets`, `--known-hosts`, `--state-dir`, `--sudo-password-env` | Connection and resolution inputs (provision/service/firewall). |

### Files

- `<out>/manifest.json`, `deploy-plan.json`, `pg-release-*.tar.zst`, `*.sha256`, `*.minisig`.
- `$XDG_STATE_HOME/pgctl/state.json` (release history).
- `/opt/pg/releases/<id>/` and `/opt/pg/services/<service>/{current,next}` on hosts.
- `/etc/pg/<service>/{config.env,current.env,next.env}` and `/etc/pg/credentials/<service>/`.

## 6. Operational usage

```bash
# 1-3. Validate, plan, PKI
pgctl config validate --file pgctl.toml
pgctl plan --file pgctl.toml --json > plan.json
pgctl pki issue --file pgctl.toml && pgctl pki verify --file pgctl.toml

# 4-8. Provision storage, vault, backup, Nginx, monitoring
PGCTL_SECRETS_FILE=secrets.env pgctl provision apply --file pgctl.toml --target postgres
PGCTL_SECRETS_FILE=secrets.env pgctl provision apply --file pgctl.toml --target object-storage
PGCTL_SECRETS_FILE=secrets.env pgctl provision apply --file pgctl.toml --target backup-daemon
PGCTL_SECRETS_FILE=secrets.env pgctl provision apply --file pgctl.toml --target nginx

# 9-10. Migrate and seed
core-rs migrate deploy
core-rs seed base

# 11. Build and sign
pgctl release build --out /tmp/release --bin-dir target/release --file pgctl.toml
pgctl release sign --file /tmp/release/pg-release-*.tar.zst

# 12-14. Distribute, install, switch (on the target host)
pgctl service install pg-core-back --file pgctl.toml --execute --secrets secrets.env
pgctl deploy --archive /opt/pg/releases/<id>/pg-release-*.tar.zst --file pgctl.toml --execute

# 15-17. Firewall, verify, watch
pgctl firewall apply --file pgctl.toml --execute && pgctl firewall verify --file pgctl.toml
pgctl local smoke --file pgctl.toml
pgctl watch --file pgctl.toml --samples samples.json

# 18. Roll back the binaries
pgctl rollback --to <version-commit> --dry-run
```

## 7. Status and deviations

### Implemented

- One-command `.env`-first `pgctl up` / `./deploy/deploy.sh` orchestrator with parallel host execution (`--parallel`), `--only` tier filtering, `--nodes` host selection, `--rolling-batch`, `--preflight-only` / `--skip-preflight`, `--skip-verify`, `--mode auto|fresh|update` / `--fresh` / `--update`, `--force-fresh` (with `--i-know-what-i-am-doing` production guard and pre-wipe dump in `/var/lib/pgctl/pre-wipe-backups/`), `--rebuild`, `--rotate-certs`, `--accept-new-host-keys`, and `--no-resume` checkpoints.
- Encrypted control-host secret store (`.pgctl-state/<name>/secrets.age`) via `AgeStore`, materialized alongside `plan.json` and `resource-plan.json`.
- Remote per-host OS bootstrap (missing `apt`/`pacman` packages, `/etc/sysctl.d/90-pgctl.conf`), `/var/lib/pgctl/deploy-state.json` state ledger, fresh-storage emptiness probe, and optional non-production `pg-uat-studio.service` unit.
- Deterministic, signed release archive with binaries, migrations (`schema_min`/`schema_max`), rendered plan/routes/workers/units, SBOM, and portal `dist/` `.tar.zst` streaming + atomic `/var/www/pg-<portal>/current` activation.
- Pre-migration backup trigger (`POST /v1/backups/trigger`), multi-DB `core-rs migrate` (live, audit, log, sandbox), and idempotent data bootstrapping (`seed base`, `comms bootstrap`, `admin create`, `admin dev-users`, `seed fake-rails`, `seed synthetic`, optional `sandbox sync`).
- Zero-downtime `SO_REUSEPORT` handoff for stateless Rust services (local and remote), with readiness and release identity, plus `keep_releases` pruning.
- Provisioning stages with convergence, remote `config.env` + `LoadCredential` upload, Nginx + ACME HTTP-01 Certbot bootstrap, and firewall apply/verify.
- Post-deploy watch (`pgctl watch --live` + `--samples`) with automated remote `pgctl rollback --execute` and distinct exit codes (`4` = auto-rollback succeeded, `5` = auto-rollback failed).
- Lab and stress harnesses.

### Partial

- Multi-host end-to-end execution is verified per stage with unit tests, temporary fixture harnesses, and single-host/local checks; multi-machine CI hardware labs remain manually triggered (`LAB_*`).

### Missing / deferred

- Canary traffic weighted splits across multiple nodes (sequential HA/SO_REUSEPORT handoff is used today).
- Migration down paths (`backup-daemon-rs` owns PITR).

### Known risks

- A migration applied while an old release is still running can make the old release fail; `schema_min`/`schema_max` blocks incompatible rollbacks when the schema advances.
- A handoff-capable service that was not started with `SO_REUSEPORT` falls back to standard unit start on initial install.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p pgctl --lib release
cargo test -p pgctl --lib deploy
cargo test -p pg-deploy-plan
cargo test -p core-rs --lib migrate
```

Covered: release build determinism, manifest/checksum validation, sidecar loading and release mismatch, handoff planning (changed services, restart classification, refusal cases), local handoff execution with fake runners, rollback selection and the schema guard, watch policy evaluation, unit rendering and credential lists. Not covered: a real multi-host install, a remote archive upload (only the lab harness), or a migration against a live database in CI.

## 9. Source references

### Design sections

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` sections 2 and 6.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 6.1.
- `design/14-rust-port/07_deploy_engine_v2.md` (release, diff, handoff, watch).

### Code paths

- `backend-rs/bins/pgctl/src/release/{build.rs,manifest.rs,handoff.rs,sign.rs}`.
- `backend-rs/bins/pgctl/src/commands_release.rs`, `commands_ops.rs`, `state.rs`, `watch.rs`.
- `backend-rs/crates/pg-deploy-plan/src/{systemd.rs,diff.rs}`.
- `backend-rs/bins/core-rs/src/migrate/**`, `bins/core-rs/src/seed/**`, `bins/core-rs/src/cli/**`.

### Generated appendices

- `project-design/appendices/stale-claims-register.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust release/handoff/pgctl pipeline; PM2, rsync, `deploy/templates/**` and the 14-step TypeScript script are retired.
- 2026-12-03: added the verified single-host `pgctl local` test pipeline (config import, generated env, backup spool/staging and `WAL_FETCH_BIN`, communication env, systemd unit templates, portals/UAT); documented in `DEPLOYMENT_GUIDE.md`.
- 2026-12-03: implemented the 16-stage `.env`-first `pgctl up` orchestrator (`deploy/deploy.sh`), streaming chunked uploads (`upload_file_streamed`), `pgctl preflight`, `pgctl plan --probe` (auto mode + hardware resource allocation), remote `SO_REUSEPORT` handoff & release pruning (`prune_old_releases_script`), `pgctl service install` remote `config.env` + `systemctl` + `LoadCredential`, and `schema_min`/`schema_max` manifest tracking.
- 2026-12-03: closed remaining v3 gaps in `pgctl up`: added full CLI flags (`--only`, `--nodes`, `--rolling-batch`, `--preflight-only`, `--skip-preflight`, `--skip-verify`, `--mode`, `--fresh`, `--update`, `--i-know-what-i-am-doing`, `--rebuild`, `--rotate-certs`, `--accept-new-host-keys`, `--no-resume`, `--watch`, `--no-watch`, `--parallel`, `--yes`), `secrets.age` state encryption (`AgeStore`), `pg-deploy-plan::bootstrap` (OS package install, `/etc/sysctl.d/90-pgctl.conf`, `/var/lib/pgctl/deploy-state.json`, fresh emptiness probe & `--force-fresh` pre-wipe dump, `pg-uat-studio.service`), portal `.tar.zst` atomic rollout, multi-DB migrations (live/audit/log/sandbox) + full seed/bootstrap hooks, and `EXIT_ROLLBACK_OK` (`4`) / `EXIT_ROLLBACK_FAILED` (`5`).
