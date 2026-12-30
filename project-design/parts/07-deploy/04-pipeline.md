---
id: deploy.pipeline
title: Deployment Pipeline
status: implemented
confidence: high
last_verified: 2026-12-30
verified_against: ssh-handshake-timeout-2026-12-30
code:
  - backend-rs/Cargo.toml
  - backend-rs/bins/pgctl/src/service_uat.rs
  - backend-rs/bins/pgctl/src/db_urls.rs
  - backend-rs/bins/pgctl/src/cli.rs
  - backend-rs/bins/pgctl/src/agent_guard.rs
  - backend-rs/bins/pgctl/src/commands_state.rs
  - backend-rs/bins/pgctl/src/state_backup/**
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/bins/pgctl/src/preflight.rs
  - backend-rs/bins/pgctl/src/build.rs
  - backend-rs/bins/pgctl/src/fast_deploy.rs
  - backend-rs/bins/pgctl/src/fast_scope.rs
  - backend-rs/bins/pgctl/src/ssh/russh_client.rs
  - backend-rs/bins/pgctl/src/ssh/pool.rs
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
  - backend-rs/crates/pg-deploy-plan/src/nginx.rs
  - backend-rs/crates/pg-deploy-plan/src/mode.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/render.rs
  - backend-rs/crates/pg-deploy-plan/src/resources.rs
  - backend-rs/crates/pg-deploy-plan/src/telemetry.rs
  - backend-rs/crates/pg-deploy-plan/src/diff.rs
  - backend-rs/bins/core-rs/src/migrate/**
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/bins/core-rs/src/cli/admin.rs
  - backend-rs/bins/core-rs/src/cli/cases.rs
  - deploy/deploy.sh
  - scripts/deploy-localhost.sh
  - scripts/adaptive-cargo-env.sh
  - admin-front/package.json
  - merchant-front/package.json
  - checkout-front/package.json
  - fake-rails-front/package.json
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - backend-rs/crates/pg-deploy-plan/src/verify.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/bins/core-rs/src/seed/fake_rails.rs
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/core-rs/src/seed/data/emulator/**
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/pgctl/src/sandbox_sync.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/bins/fake-rails-rs/migrations/postgres/0001_init.sql
  - .github/workflows/fresh.yml
design_sources:
  - design/03-deployment/smart_env_driven_deployment_engine_v3_plan.md
  - design/13-sandbox/testing_live_emulator_and_synthetic_seed_plan.md
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#6-ordered-14-step-multi-host-deployment-pipeline
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#2-complete-deploy-directory-structure
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#61-upgraded-deploydeployenvexample-horizontal-node-arrays--individual-storage-solutions
tests:
  - backend-rs/crates/pg-deploy-plan/src/portal.rs
  - backend-rs/bins/pgctl/src/release/**
  - backend-rs/bins/pgctl/src/deploy_remote.rs
  - backend-rs/bins/pgctl/src/commands_release.rs
  - backend-rs/bins/pgctl/src/commands_ops.rs
  - backend-rs/bins/pgctl/src/fast_deploy.rs
  - backend-rs/bins/pgctl/src/fast_scope.rs
  - backend-rs/bins/pgctl/src/ssh/russh_client.rs
  - backend-rs/bins/pgctl/src/ssh/pool.rs
  - backend-rs/bins/pgctl/src/build.rs
  - backend-rs/bins/pgctl/src/lab/**
  - backend-rs/bins/pgctl/src/stress/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - tests/unit/fresh-deploy-workflow.test.ts
  - tests/unit/deploy-launcher.test.ts
  - tests/unit/adaptive-cargo-env.test.ts
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
gaps:
  - Stage 13a runs `seed sandbox-providers` (20 emulator families with independent plane-bound control-API/Vault credentials) against the Sandbox database; Stage 13b runs `seed testing-live-providers` against Live only when `seed.testing_live_emulators=true` (`SEED_TESTING_LIVE_EMULATORS`/`--with-testing-live-emulator`) on an attested non-production testing server; Stage 13c runs `seed synthetic` after Nginx/provider bootstrap; Stage 13d runs UAT Studio. `seed base` still seeds no provider blueprints. Deploy provisions/migrates the dedicated Fake Rails PostgreSQL 18 database/role/store/provider/SSL config; both local launchers create/migrate the Fake Rails database, configure KMS/attestation/provider credentials and run the Sandbox-only seed. `tests/unit/sandbox-provider-seed-wiring.test.ts` and `tests/unit/ci-content-playwright-gates.test.ts` pin this wiring; a local single-host update deploy is recorded in `TRACKER.md` (destructive fresh/`--force-fresh` verification remains pending explicit approval), a multi-host run is not.
  - Testing-server attestation preparation/credential delivery is wired in `pgctl` (config fingerprint, key id, rotation-overlap keys, runtime expiry recheck) and strict verification checks Live/Sandbox/Fake Rails `/ready`, control auth, DB plane flags and seed presence; no live attested testing-server deploy/forged-attestation run is recorded (`BLOCKED_EXTERNAL`).
  - `pgctl sandbox sync` performs a semantic merge that excludes immutable `gateways` classification and returns a stable rejection code instead of a silent warning; external PostgreSQL policy convergence runs `core-rs migrate plane-policy` through the owner connection and fails closed without it.
  - Local launchers create/migrate the dedicated Fake Rails PostgreSQL store and run the Sandbox provider seed; this is covered by unit wiring tests and a local smoke, not an automated live multi-host deploy.
  - "Canary traffic weighted splits across multiple nodes remain future work; rolling restarts/handoffs apply across nodes sequentially or via HA groups."
  - "Migrations remain forward-only; database point-in-time recovery is owned by `backup-daemon-rs`."
---

# Deployment Pipeline

The SSH transport bounds each connection handshake to 30 seconds. Before receiving a host key it retries only timeouts and connection resets, waiting 30, 90 and 180 seconds. Once a key is seen the connection must pass normal pin verification. These retries never repeat authentication or remote commands.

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
| 10 | Seed | `core-rs seed base` (no blueprints) on Live/Sandbox; Stage 13a `seed sandbox-providers`, Stage 13b opt-in `seed testing-live-providers` (attested non-production testing server Live), Stage 13c `seed synthetic` (testing server only), Stage 13d always-run `admin seed-uat`, Stage 13e UAT Studio + mail sink | core host |
| 11 | Release | `pgctl release build --out <dir> --bin-dir target/release --file pgctl.toml`; `pgctl release sign` | build host |
| 12 | Distribute | `pgctl deploy --strategy local-build` (default) builds locally and copies; `--strategy remote-build` builds on the host; `--archive` keeps the staged-release path | build host / each host |
| 13 | Install | `pgctl service install <service> --file pgctl.toml --execute` (dependency order) | each host |
| 14 | Release switch | `pgctl deploy --file pgctl.toml --execute` (build + copy + restart) or `pgctl deploy --archive <archive> --file pgctl.toml --execute` (staged handoff) | each host |
| 15 | Firewall | `pgctl firewall apply --execute`, then `pgctl firewall verify` | each host |
| 16 | Verify | `pgctl plan --json` verification list, `pgctl local smoke`, service probes (see `deploy.health`) | control host |
| 17 | Watch | `pgctl watch --file pgctl.toml --samples samples.json` | control host |
| 18 | Rollback | `pgctl rollback [--to <release>] [--current-schema N]` | each host |

`pgctl provision plan --target all` prints every storage and service plan in one document; it is plan-only because each target keeps its own apply path (secret resolution, credential uploads, health probes), so converging them from one command would hide which target failed after a partial run.

The `pgctl up` orchestrator wraps these commands in 16 stages and prepares the testing-server attestation before services; **Fake Rails and the Sandbox plane are mandatory** (validation refuses disabled). Production Fake Rails hardening is validated and non-production secrets auto-generate. The step summary records data bootstrap after Nginx/Fake Rails: Stage 13a `seed sandbox-providers` on Sandbox, Stage 13b `seed testing-live-providers` on Live only with explicit `SEED_TESTING_LIVE_EMULATORS=true` on an attested non-production testing server, Stage 13c `seed synthetic` on a testing server, Stage 13d always-run `core-rs admin seed-uat` (idempotent, own `"seed-uat"` completion marker, remote env only on stdin, four UAT fixture accounts) and Stage 13e UAT Studio + test mail sink (non-production only; no tracks API; the four UAT passwords uploaded as root-owned `0400` `LoadCredential` files under `/etc/pg/credentials/pg-uat-studio/`, inline non-secret unit env, no `config.env`/`EnvironmentFile`). Portals are built and rolled out automatically for every enabled edge/fake-rails role (no `--with-portals` required). A `fresh`/`--force-fresh` run refuses an `--only` selection that omits both the storage and migration tiers, writes a mandatory custom-format `pg_dump` for every existing database (Live, Sandbox, audit, log and the dedicated Fake Rails PostgreSQL database) plus a tar snapshot of the shared object vault to `/var/lib/pgctl/pre-wipe-backups/`, aborts if any dump or snapshot cannot be written, and removes only the data-bearing provisioning markers (PostgreSQL role/database creation and the audit/log DDL/partition/verify steps) for every configured host id while keeping package, TLS and service-configuration markers converged. The pre-wipe marker glob is host-name agnostic; a hardcoded `node-*` previously missed deployments whose hosts are named `core-live`/`admin-edge`, leaving a stopped object-storage daemon skipped as "unchanged". The final report includes per-stage timings. An update run triggers a full backup through the daemon and polls the catalog until it passes before applying migrations (see `deploy.backup`).

### 3.1a Read-only preflight

`pgctl preflight --file pgctl.toml [--offline] [--secrets <path>] [--known-hosts <path>] [--stop-unmanaged]` probes every selected host before a deploy (`pgctl up --preflight-only` exits after the same checks). It is read-only except for the explicit non-production `--stop-unmanaged` port remediation and reports structured P0–P3 findings: P0 SSH/sudo/systemd reachability, P1 hardware (RAM/CPU/disk), clock drift, cgroup v2 and distro/arch, P2 unmanaged port ownership, and P3 secret completeness plus TLS/Certbot readiness. `--offline` validates config and secrets without SSH telemetry probes. Exit code `3` means a blocking finding.

The port-era migration-comparison preflight and its route-table/worker-handover commands were removed in the 2026-12-23 R8 cleanup; there is no parity ledger to check. Rust-to-Rust releases use `pgctl deploy` and `pgctl rollback`.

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

### 3.1c Fast development deploy (`pgctl up --fast`)

`pgctl up --fast` (or `./deploy/deploy.sh <env> --fast --yes`) is the development/test speed-first
path. It is baked into the same engine, never weakens safety, and is **hard-refused** on
`environment = "production"` (exit 3, no `--i-know-what-i-am-doing` bypass) and when combined with
`--fresh`, `--force-fresh`, `--rotate-certs` or `--mode fresh` (exit 2). It also refuses a host whose
remote `/var/lib/pgctl/state.json` was never bootstrapped: initial provisioning always needs a
regular deploy.

What changes versus the regular 16-stage run:

| Area | Regular | `--fast` |
| :--- | :--- | :--- |
| Launcher | rebuilds `pgctl --release` every run | skips the rebuild when `target/release/pgctl` is newer than every control-plane source (`PGCTL_REBUILD_CLI=1` forces it) |
| Preflight | full P0–P3 SSH telemetry/port scan | cached telemetry (24 h) plus one pooled SSH probe per host covering connectivity, remote state and the CA fingerprint; the CA identity guard always runs |
| Rust build | all enabled release binaries | changed binaries only (`git diff <last-fast-sha>..HEAD` + `git status --porcelain -uall`, reverse workspace dependencies via `cargo metadata`), `[profile.fast-deploy]` under `target/fast-deploy/`, incremental, no LTO/strip |
| Portals | sequential minified `bun run build` (`vue-tsc`) | changed portals only in parallel `bun run build:fast` (unminified Vite); mode-keyed build cache (`<dir>.fast.sha256` vs `<dir>.release.sha256`); uploaded to `<remote_dir>/releases/<release>/<portal>-front/dist` with the `current` symlink exactly like the regular pipeline; optional overlap with the Rust build when `PGCTL_BUILD_CONCURRENT=1` and memory allows |
| PKI | `pki init`/`pki issue` check | skipped when the CA and every inventory leaf are valid for more than 7 days |
| Release package | all binaries + SBOM in one `zstd -19` archive | bypassed; hard-link unchanged binaries with `cp -aln` and stream only changed `zstd -1 -T0` files through the chunked, SHA-256-verified uploader |
| Infra/storage/firewall/nginx | always converged | skipped when the serialized config + deployment-source hash matches `.pgctl-state/<name>/infra.sha256` (force with `--fast-include-infra` or an explicit `--only`) |
| Services | `service install` for every unit | per-service fingerprint (rendered unit + `config.env` + credential ids and bytes digest + account + quota) compared with the remote unit/config hashes and active state; unchanged units are skipped together with their handshakes and `daemon-reload`s |
| Migrations | full pre-migration backup + migrate + seed | entire stage skipped when all shipped `migrations.sha256` manifests match the deployed release; when they differ the synced `share/db` tree is used, the pre-migration backup is skipped (non-production only) and seeding runs only with `--with-seed` |
| Activation | sequential `SO_REUSEPORT` `@next` double-start, readiness and drain | per-service plus (when the selection owns it) `/opt/pg/current` symlink flip, one `systemctl restart` for the changed units per host (including `pg-core-sandbox` when `core-rs` changes), `.fast-deploy.json` marker written |
| Verify/watch | full cross-host mTLS matrix (45 s) + multi-minute watch | health checks filtered to restarted services with a 10 s timeout, no metrics probe, watch window skipped |

Fast deploys keep the same release layout (`/opt/pg/releases/fast-<commit>-<unix>-<pid>/`),
preserve `previous_release` for `pgctl rollback`, keep `.fast-deploy.json` inside the release,
and `pgctl status` shows a `[FAST-DEV]` badge / `"fast_deploy": true`. A subsequent regular
deploy restores the production-optimized release binaries.

Auto-scope details:

- an unreadable `cargo metadata` or an unknown crate change falls back to **every** release binary;
- `backend-rs/Cargo.toml`, `Cargo.lock` and `rust-toolchain.toml` rebuild everything;
- `backend-rs/db/**` marks migrations dirty and selects `core-rs`;
- `backend-rs/crates/pg-deploy-plan`, `pg-deploy-config` and `backend-rs/bins/pgctl/**` re-converge infrastructure (units/nginx/storage) and refresh every enabled portal because they render deploy-time artifacts;
- `packages/ui/**` or a root `bun.lock`/`package.json` rebuilds every enabled portal;
- fast auto-scope records portal **directory** names (`admin-front`, ...); `pgctl` normalizes them to the upload keys (`admin`, `merchant`, `checkout`, `fake-rails`) before packaging and uploading. The fast unpack writes `<remote_dir>/releases/<release>/<portal>-front/dist`, flips `current` to the release directory and prunes via a quoted releases path with the wildcard outside the quotes. Before this fix the name mismatch silently skipped the upload and the path mismatch served nothing (404) after a manual static root was removed (fixed 2026-12-14);
- `uat-studio/**` rebuilds UAT only when UAT is enabled;
- `deploy/**`, `pgctl.toml` or a root `.env` marks the infrastructure hash dirty;
- an explicit `--only` disables auto-scoping; `--no-auto-scope` forces every enabled role.

The first fast deploy after a regular deploy has no baseline and therefore builds every enabled
role once; it records `fast-deploy-state.json` for the next run. `--with-seed` re-runs the
idempotent base/admin/dev/Fake Rails/sandbox seeding, and a build plus portal-only fast deploy
performs no migration, backup or watch work.

The local workflow equivalents are `./scripts/deploy-localhost.sh --fast` (backend
`target/fast-deploy`, portals `build:fast`, `PGCTL_LOCAL_BIN_DIR` pointed at the fast binaries,
seed marker `.local/.seeded`, `--reseed` to force seeding) and the `/quick` OpenCode mode, which
uses the fast path for development deployments after asking fast vs regular.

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

The `local-build` archive is one file. Uploads are chunked and content-verified, with no hard
64 MiB ceiling. The default `--strip` keeps the eight deployable binaries well below the old cap;
the control-plane `pgctl` binary is not part of the service release. `--with-portals` builds and
copies the four SPA bundles, `--with-uat` copies the UAT Studio source and `dist/`, and
`--keep-archive` keeps the generated `pg-release-*.tar.zst` under `.local/pgctl/releases/`. The
remote directory must already contain the generated `pgctl.toml`, `secrets.env`, certificates and
systemd unit; the strategy ships artifacts, not first-run configuration.

Stage 10 of `pgctl up` is content-addressed. It first reuses a remote archive or extracted tree
whose manifest matches. If the archive is absent but every file in the local manifest already
exists with the same SHA-256 on the host, it adopts the tree and uploads only `manifest.json` and
`sbom.json`; otherwise it falls back to the signed archive. Portal `dist/` bundles use the same
per-release SHA marker. This keeps a control-CLI or single-binary change from re-uploading the
whole release on a slow link, while every adopted file is still hash-verified.

### 3.3b UAT Studio deployment and shared checkout base URL

- **UAT credentials and unit (`service_uat::deploy`).** `pg-uat-studio.service` runs as `pguat` with `WorkingDirectory=/opt/pg-uat/current/uat-studio`, `StateDirectory=pg-uat`, inline non-secret `Environment=` values (`UAT_HOST=127.0.0.1`, `PORT`/`UAT_PORT`, `UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite`, API/portal/Fake Rails URLs, `UAT_LAB_MERCHANT_ID`, `UAT_ALLOWED_HOSTS`, optional `UAT_PUBLIC_ORIGIN`, the four identity emails) and four `LoadCredential=` entries: `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD` and `UAT_CASE_B_OWNER_PASSWORD` from root-owned `0400` files `uat_data_lab_password`, `uat_operator_password`, `uat_verifier_password`, `uat_case_b_owner_password` in `/etc/pg/credentials/pg-uat-studio/`. There is no UAT `config.env` or `EnvironmentFile`. A non-empty `UAT_STUDIO_TRACKS`/`[uat_studio].tracks` is rejected by validation (`UAT_STUDIO_TRACKS is not supported by the UAT v2 server`); there are no `/api/runs` or track API calls. The four passwords resolve per key from an explicit `UAT_*_PASSWORD` reference, else `DEV_PASSWORD` in non-production; a present explicit reference missing from the store is an error naming only key/ref. Stage 13d runs `core-rs admin seed-uat` (own marker; passwords and any required attestation values only on stdin; no argv/disk secrets) on every deploy after Stage 13c and before Stage 13e packages/uploads UAT. WP-02 extends the UAT unit with runner `LoadCredential`s (`UAT_SANDBOX_DATABASE_URL`, `UAT_LIVE_READONLY_DATABASE_URL`, `UAT_LIVE_SHADOW_ADMIN_URL` uploaded `0400`; Sandbox core KMS/Fake Rails/attestation/object-storage credential paths), non-secret `UAT_RUNNER_*`/`UAT_CORE_BIN`/`UAT_PGCTL_BIN`/`UAT_LIVE_SHADOW_*` env, and root-owned lab roles (`pgw_uat_lab`, `pgw_uat_live_ro`, `pgw_uat_shadow`) provisioned over the local PostgreSQL socket with `INHERIT FALSE, SET FALSE` owner membership for the sync revision and role-admin options for scratch migrations. `package_bundle` now includes read-only golden/transcript/companion/`tools/live` assets and optional release `core-rs`, `pgctl`, `pg-bench` binaries; the memory cap is 1024M. `admin_bootstrap.dev_merchant_unscoped` (`DEV_MERCHANT_UNSCOPED`) is passed to non-production `admin dev-users`.
- The release renderer and portal packaging both populate the merchant runtime field `checkoutBaseUrl` from the same plan and resolver used by the Checkout edge. It contains the public frontend URL, including any configured port and path prefix.
- **Shared checkout front base URL.** `CHECKOUT_PUBLIC_BASE_URL` is an optional override mapped to `services.edges.checkout.public_base_url`. `service_env::checkout_front_base_url(config, plan)` (shared with `commands_local`) derives `CHECKOUT_FRONT_BASE_URL` in this order: explicit override (trimmed, trailing `/` stripped) → `checkout.public_host` when `checkout.ssl=true` or environment is staging/production (standard port omitted, non-standard appended) → planned checkout edge listener with its public port. Local development (`deploy/deploy.local.env`: `DEPLOY_ENV=development`, `CHECKOUT_DOMAIN=checkout.pg.lan`, `CHECKOUT_SSL=false`, `CHECKOUT_HTTP_PORT=8083`) therefore renders `http://127.0.0.1:8083` (never `checkout.pg.lan` or `:5103`). The checkout edge's built-in fallback when unset is `http://localhost:5103`.
- **Fake Rails `/ready` proxy.** The generated Fake Rails Nginx vhost proxies `location = /ready` to `http://pg_fake_rails_backend/ready` (alongside `/health`) so the public readiness URL returns the Fake Rails JSON (`status`, `ready`, `storeMode`, `schemaVersion`, `latestSchemaVersion`) rather than the tester SPA HTML (`pg-deploy-plan::nginx.rs`, unit test `fake_rails_vhost_proxies_ready_and_health`).

### 3.4 Zero-downtime handoff

`pgctl deploy --archive <archive> [--execute]`:

1. Loads and validates the manifest and the archive checksum.
2. Loads the desired plan (`deploy-plan.json` next to the manifest, else `--file`/the global `--config`; with neither, handoff planning is skipped and the release is only recorded).
3. Compares the new plan and binary hashes with the previous release's sidecar (`plan_diff_with_artifacts`) and selects changed services.
4. Prints the switch steps and, when `--execute` is given (or `PGCTL_DEPLOY_EXECUTE=1`), runs the local handoff for every changed service that supports it.

The handoff (`release/handoff.rs`, `pg-deploy-plan::systemd`):

1. Refuses a remote host, a missing systemd, a second `@next`, or a release already current.
2. Installs the `@next` template and drop-in, writes `next.env`, points the per-service `next` link at the new release.
3. Starts `pg-<service>@next.service`; the unit has `ExecStartPost` probing `http://127.0.0.1:<port+21000>/health` and `pgctl` compares the reported release with the requested one. The current instance uses `port+20000`; both ranges are below the Linux ephemeral range and never overlap (the old `+40000/+40001` pair made admin `@next` collide with merchant current on a co-located host).
4. Switches the per-service `current` link atomically, writes `current.env`, then starts/refreshes the main unit from the new link.
5. Drains the old instance with `SIGTERM` (bounded by `TimeoutStopSec=15`), then stops `@next` and verifies `systemctl is-active` and the link.

`SO_REUSEPORT` lets both processes bind the same port, so there is no window without a listener. Stateful services (Fake Rails, backup, object storage) and provisioner-managed services are restarted instead; the plan lists them under "not handoff-eligible". The state file (`$XDG_STATE_HOME/pgctl/state.json`, else `~/.local/state/pgctl/state.json`) records history and the current release; `--dry-run` prints the plan without recording or executing.

### 3.5 Migrations and schema

Migrations are part of the release tree and are applied by the Rust runtime, not by `pgctl`:

- `core-rs migrate deploy` applies the Prisma-compatible migrations under `share/db/migrations` (schema 54, 83 migrations at the time of writing) through the session-safe owner URL (PgBouncer `pgw_session` alias or a direct primary), never the transaction pool. The Sandbox database is migrated/seeded in its stage; the dedicated Fake Rails database runs `fake-rails-rs db migrate` (schema v1).
- `core-rs migrate lint` checks the migration set; `core-rs migrate status` reports applied/pending; `core-rs migrate resolve`/`reset` handle a failed or reset database.
- `core-rs schema snapshot --check`, `schema codegen --check` and `schema check-sql-objects --strict` keep the SQL-only objects and the report catalog in sync with the migrations.

Migrations are forward-only. The release manifest defines `schema_min`/`schema_max` so an old release cannot run against a newer schema, and `pgctl rollback --current-schema N` refuses a target whose `schema_max` is below the live schema. The Rust manifests do not populate those fields yet (see gaps), so today the guard is inert; an operator must check compatibility before rolling back.

The update path is backed by the daemon, not a second logical dump: it POSTs `/v1/backups/trigger` over mTLS with a `pre-migrate-<epoch>` idempotency key, polls `/v1/runs` and aborts before migrations when the daemon is missing, rejects the trigger, reports `FAILED`/`CANCELLED` or exceeds the 30-minute poll window. A maintenance run that deliberately has no backup must disable `services.backup` in the deployment document.

### 3.6 Seeding and bootstrap CLIs

`core-rs` provides the data commands the old `bun run db-seed`/`seed-*` scripts used:

| Command | Effect |
| :--- | :--- |
| `core-rs seed base` | Platform reference data: settings, accounts, templates, guides/chrome, Evolution seeds; **no provider blueprints** since 2026-12-17. |
| `core-rs seed sandbox-providers` (alias `seed fake-rails`) | Sandbox DB only: provisions all 20 emulator provider families from `seed/data/emulator/providers.json` with explicit classification, pointing emulated gateways at Fake Rails (base URLs, widgets, webhook channels) and issuing independent plane-scoped provider credentials via the Fake Rails control API sealed in the Vault; idempotent revision reuse, preserves operator/official integrations, reports collisions, refuses non-SANDBOX planes. |
| `core-rs seed testing-live-providers` (alias `seed testing-live-emulators`) | Attested non-production testing server LIVE DB only (valid signed attestation, `EXECUTION_PLANE=LIVE`, DB plane LIVE + `allow_fake_rails=true`, optional `TESTING_LIVE_DB_NAME`): same 20-family bootstrap with `env='LIVE'` child rows and audit `TESTING_LIVE_EMULATOR_PROVIDERS_PROVISIONED`; production/attestation/flag guards fail closed. |
| `core-rs seed synthetic --profile compact\|standard\|stress` | Multi-year synthetic history (test server only) after an emulated provider baseline exists; requires verified testing-server attestation, DB plane check and emulated baseline pre-flight; plane-aware HTTP/internal-CA HTTPS Fake Rails sync. |
| `core-rs admin create` | First administrator (password/phone rules apply; MFA aware). |
| `core-rs admin dev-users` | Development users with the documented authorities. |
| `core-rs cases backfill` | Operator-case metadata and append-only timeline backfill. |
| `core-rs comms bootstrap` | Copy the deployment communication settings into Platform Settings on first run. |
| `core-rs audit legacy-evidence` / `currency-mismatch` / `spec-hashes` / `scrub-legacy-notifications` | Read-only audits and the one-off notification payload scrub. |

Seeding is idempotent per command and refuses production for the synthetic profile and the testing-live emulator bootstrap. `SEED_PRODUCTION_GUARD` and `TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`/`TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER` are validated before `pgctl plan`, and the CLI rejects `--with-testing-live-emulator` in production or without a testing server. `SYNTHETIC_SEED_FINALIZE_EXISTING=true` (or `core-rs seed synthetic --finalize-existing`) verifies a graph written by an interrupted seed, removes orphan attempt groups and records the completed-run marker instead of layering a second history; see `core.seeder` §3.7/§3.11. Stage 13b/13c deliver the Fake Rails control/public URL, seeder/control/provider tokens, internal CA/client TLS material, KMS, signed attestation keys and the Live object-storage KEK/mTLS client paths explicitly (the service env map deliberately drops `%d/` paths); a requested seed that fails fails the deploy. `pgctl verify` requires 20 emulated gateways/routes/LIVE credential sets when Live emulator bootstrap is enabled and zero Live emulated rows otherwise.

### 3.7 Sandbox sync

After a Live release (or a reference-data change), `pgctl sandbox sync [--execute]` copies the allowlisted reference tables into the Sandbox database with a plane-fenced upsert merge and an audit row (`deploy.topology` section 3.9). Immutable provider classification tables (`gateways`) are excluded from the semantic sync and rejected with a stable code rather than copied; the sync assist path is not a provider provisioning replacement. It is deliberately a separate command: a Live deploy never writes Sandbox data implicitly.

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

Samples carry `at_unix`, `requests`, `errors`, `p95_ms` and `worker_errors`. The decision is `healthy`, `continue` or `rollback`; a breached threshold without `auto_rollback` exits non-zero (alert), and `rollback` exits with the precondition code and prints the recommended release. The engine does not call `pgctl rollback` itself. `WATCH_ENABLED=false` now skips the window entirely; `--watch` can force it for a single run.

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
| `--fast` | Fast development deploy (`[profile.fast-deploy]`, changed-target auto-scope, delta upload, parallel restart, smoke verify). Refused on production and with `--fresh`/`--force-fresh`/`--rotate-certs`/`--mode fresh`; requires a bootstrapped host. |
| `--no-auto-scope` | With `--fast`: build/deploy all enabled tiers instead of the changed-target scope. |
| `--fast-include-infra` | With `--fast`: still run bootstrap/firewall/storage/aux/nginx convergence. |
| `--skip-firewall` | Skip the nftables stage (host kernel without `nf_conntrack_netlink`, or an externally managed firewall). `FIREWALL_ENABLED=false` in the document selects the same behaviour without a CLI flag; production still requires `--i-know-what-i-am-doing`. |
| `--with-seed` | With `--fast`: run the idempotent base/admin/dev/Fake Rails/sandbox seeding. |
| `--fast-build` / `PGCTL_BUILD_FAST=1` | Legacy thin-LTO release build (unchanged; distinct from `--fast`). |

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

# Fast development iteration (non-production, already bootstrapped host)
pgctl up --env deploy.env --fast --yes                  # changed tiers only
pgctl up --env deploy.env --fast --no-auto-scope --yes  # every enabled tier
pgctl up --env deploy.env --fast --with-seed --yes      # also re-run idempotent seeds
pgctl status --env deploy.env                           # [FAST-DEV] badge after a fast run

# 15-17. Firewall, verify, watch
pgctl firewall apply --file pgctl.toml --execute && pgctl firewall verify --file pgctl.toml
pgctl local smoke --file pgctl.toml
pgctl watch --file pgctl.toml --samples samples.json

# 18. Roll back the binaries
pgctl rollback --to <version-commit> --dry-run
```

### Manual GitHub Actions fresh deploy

`.github/workflows/fresh.yml` (`Fresh deploy`) is a manual `workflow_dispatch` job for the dev/test server. It requires two repository secrets:

- `DEPLOY_ENV` — the complete deployment `.env`; the workflow writes it to `deploy/deploy.env` (0600).
- `SSH_KEY` — the target's passphrase-less private key; the workflow writes it to `~/.ssh/deploy_key` (0600) and appends `DEPLOY_SSH_KEY_PATH=~/.ssh/deploy_key` after the secret content, so it overrides a global key path in the secret (per-role `*_SSH_KEY_PATH` values still win). The key is validated with `ssh-keygen -y` before the deploy so an encrypted or malformed key fails immediately.

The job installs Rust 1.100.1 (the workspace toolchain), Bun and `zstd`, installs the frozen lockfiles for `packages/ui`, the four portals and `uat-studio` in parallel, then pre-builds the nine release binaries and all four portals/UAT. The Rust release build and the portal builds run concurrently; `portal_build_parallel` bounds the portal builds (default 2), and the `runner` input selects a larger runner. The deploy reuses the artifacts with `PGCTL_SKIP_BOOTSTRAP=1` and `--skip-build`, so `pgctl` does not rebuild them sequentially:

```bash
PGCTL_SKIP_BOOTSTRAP=1 ./deploy/deploy.sh deploy/deploy.env --fresh --force-fresh --accept-new-host-keys --yes --skip-build
```

`--accept-new-host-keys` is required on an ephemeral hosted runner (empty `known_hosts`; changed keys are still rejected) and now also applies to preflight; `--yes` keeps the run non-interactive. A fresh run skips the watch window unless `--watch` is explicit because no previous release exists on the runner to roll back to. Optional dispatch inputs `skip_preflight` and `skip_watch` add `--skip-preflight` / `--skip-watch`; `verbose` adds `--verbose`, which streams each orchestration log line and the firewall/storage/service/nginx/verify/watch subcommand reports to stderr live (connection URLs are masked), while the final report stays compact. Bun installs are cached by lockfile, Bun is pinned to 1.4.5, and the build uses `--locked` plus an atomic strip. A `fresh-deploy` concurrency group serialises runs because `--force-fresh` drops and recreates the databases after the engine's mandatory pre-wipe dump. The production guard is unchanged: a `DEPLOY_ENV=production` file still needs `--i-know-what-i-am-doing`. The job has `contents: read` and never prints secret values (only the env key names).

Stage 7/16 is host bootstrap plus the nftables firewall. SSH rules use `SSH_ALLOWED_CIDRS` when set and fall back to `LAN_ALLOWED_CIDRS` for historical documents; the admin/merchant/checkout LAN vhosts and `ADMIN_LAN_CIDRS` keep using `LAN_ALLOWED_CIDRS`. A loopback-only or private list locks out a hosted runner, so the workflow verifies the runner's public IPv4 `/32` is already covered; it does **not** widen the durable allowlist. A dedicated `ssh_allowlist` dispatch input (or the legacy `lan_allowlist`) can override the value for one run when it includes the runner. The runner IP is ephemeral; operators who need direct SSH access between runs must keep their own admin IP in `DEPLOY_ENV` or use a self-hosted runner. A stage-7 failure names the failing step (`bootstrap packages`, `host dirs/sysctl`, `pre-wipe reset`, or the firewall's `nft`/`auto-revert`/`verify` step).

## 7. Status and deviations

### Implemented

- One-command `.env`-first `pgctl up` / `./deploy/deploy.sh` orchestrator with parallel host execution (`--parallel`), `--only` tier filtering, `--nodes` host selection, `--rolling-batch`, `--preflight-only` / `--skip-preflight`, `--skip-verify`, `--mode auto|fresh|update` / `--fresh` / `--update`, `--force-fresh` (with `--i-know-what-i-am-doing` production guard and pre-wipe dump in `/var/lib/pgctl/pre-wipe-backups/`), `--rebuild`, `--rotate-certs`, `--accept-new-host-keys`, and `--no-resume` checkpoints.
- Encrypted control-host secret store (`.pgctl-state/<name>/secrets.age`) via `AgeStore`, materialized alongside `plan.json` and `resource-plan.json`.
- Remote per-host OS bootstrap (missing `apt`/`pacman` packages, `/etc/sysctl.d/90-pgctl.conf`), `/var/lib/pgctl/deploy-state.json` state ledger, fresh-storage emptiness probe, and optional non-production `pg-uat-studio.service` unit.
- Deterministic, signed release archive with binaries, migrations (`schema_min`/`schema_max`), rendered plan/routes/workers/units, SBOM, and portal `dist/` `.tar.zst` streaming + atomic `/var/www/pg-<portal>/current` activation.
- Pre-migration backup trigger (`POST /v1/backups/trigger`), multi-DB `core-rs migrate` (live, audit, log, sandbox), dedicated Fake Rails PostgreSQL store provisioning/migration, and idempotent data bootstrapping (`seed base`, `comms bootstrap`, `admin create`, `admin dev-users`, Sandbox 20-family `seed sandbox-providers`, `seed synthetic`, optional semantic `sandbox sync`).
- Strict verification of Live/Sandbox/Fake Rails `/ready`, Fake Rails control authentication, database plane flags (`system_execution_plane`), seed presence and testing-server attestation fingerprint/key-id/rotation overlap.
- Zero-downtime `SO_REUSEPORT` handoff for stateless Rust services (local and remote), with readiness and release identity, plus `keep_releases` pruning.
- Provisioning stages with convergence, remote `config.env` + `LoadCredential` upload, Nginx + ACME HTTP-01 Certbot bootstrap, and firewall apply/verify.
- Post-deploy watch (`pgctl watch --live` + `--samples`) with automated remote `pgctl rollback --execute` and distinct exit codes (`4` = auto-rollback succeeded, `5` = auto-rollback failed).
- Fast development deploy (`pgctl up --fast`) with a dedicated Cargo profile, changed-target auto-scoping, port/mode-isolated portal builds, cached telemetry + pooled SSH sessions, hard-linked release trees, chunked `zstd -1` delta uploads, hash-skipped service installs, migration-hash skipping, direct parallel activation, a 10 s filtered smoke probe, a `.fast-deploy.json` marker and a production hard refusal. `./deploy/deploy.sh` skips a needless `pgctl` rebuild, and `./scripts/deploy-localhost.sh --fast` runs the local stack on fast-deploy binaries.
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
cargo test -p pgctl --bin pgctl fast_
cargo test -p pg-deploy-plan
cargo test -p core-rs --lib migrate
cd ../tests
bunx vitest run unit/fresh-deploy-workflow.test.ts unit/deploy-launcher.test.ts
```

Covered: release build determinism, manifest/checksum validation, sidecar loading and release mismatch, handoff planning (changed services, restart classification, refusal cases), local handoff execution with fake runners, rollback selection and the schema guard, watch policy evaluation, unit rendering and credential lists, and the manual GitHub Actions fresh-deploy contract (manual-only trigger, secrets, flags and lockfile installs). Not covered: a real multi-host install, a remote archive upload (only the lab harness), or a migration against a live database in CI.

## 9. Source references

### Design sections

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` sections 2 and 6.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 6.1.
- The historical Rust port deploy plan documents were removed in the 2026-12-23 R8 cleanup; this part is current.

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
- 2026-12-03 (remote single-server hardening): stage 12 streams the owner-role environment (`db_urls::migration_env`: owner DSN to the local cluster with `verify-full` and the role leaf, audit/log DSNs, KMS key, dev-user inputs) to the remote shell over stdin — never argv or disk — and runs `migrate deploy`, `migrate audit/log deploy`, the SANDBOX migrate + base seed, then `seed base`, `comms bootstrap`, `admin create`, `admin dev-users` (incl. `dev_extra_admins`), `seed fake-rails` and `seed synthetic --profile/--seed-key/--years-span` from `[seed]`; required steps fail the deploy and optional ones are reported instead of being swallowed. Core services receive `DATABASE_URL`, `LEADER_ELECTION_DATABASE_URL`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL` and `REDIS_URL` as composed `LoadCredential` files plus `db-ca`/`db-client-cert`/`db-client-key` exported as `PGSSLROOTCERT`/`PGSSLCERT`/`PGSSLKEY` (`bins/pgctl/src/db_urls.rs`). New stage 13b (`service_uat.rs`) ships UAT Studio + the mail sink (pinned Bun install, hardened units, ACME certificate, basic auth, `/mail/` inbox) and creates the configured tracks idempotently.
- 2026-12-04 (deploy-engine hardening): `deploy/deploy.sh` removes a stray token and rebuilds `pgctl` when `cargo` is present (unless `PGCTL_SKIP_BOOTSTRAP=1`); `build::build_rust_release` includes `wal-fetch` and strips binaries via sibling temp files (`ETXTBSY`-safe); Stage 6 reads git short commit via `git rev-parse --short=8 HEAD` when `GIT_COMMIT` is unset; Stage 10 renders `runtime-config.js` into `portal-{short}.tar.zst`, deploys to `{remote_dir}/releases/{rel_id}/{short}-front/dist` and links `{remote_dir}/current` (or `current-{slug}`) matching `nginx::static_root_for`; Stage 12 avoids sourcing stale `/etc/pg/*/config.env`, passes `--allow-production` to `admin dev-users` outside production, exports Fake Rails env for `seed fake-rails`, and moves `seed synthetic` to Stage 12b after Stage 11 starts `pg-fake-rails-back`; Stage 14 passes full `UnitOptions` (`credentials_for_config`, `service_account`, `metrics_bind`, cgroup quotas`) into `HandoffPlan::new_with_options`, clears `METRICS_BIND=` on `@next`, retries `ExecStartPost=curl`, and restarts non-handoff non-provisioner services (`pg-fake-rails-back`).
- 2026-12-04 (first real `.env` fresh run fixes): portals build/deploy automatically for enabled edge roles; the pre-wipe safety dump is root-owned and mandatory (the old SQL literal was triple-quoted, silently skipping it); Fake Rails data is reset on force-fresh and its state directory is service-owned; admin/Fake Rails bind addresses match their Nginx upstreams; transient `sudo: timed out`/transport resets retry in provisioning; `WATCH_ENABLED=false` skips the window; `seed synthetic` receives `KMS_MASTER_KEY`, `OBJECT_STORAGE_KEK_KEYRING` and the core object-storage mTLS client paths and is fatal when requested. Handoff readiness moved to `port+20000`/`port+21000` (old adjacent offsets collided with the next service's current port), and Stage 10 restarts/clears a stale `@next` first.
- 2026-12-04 (slow-link and redeploy optimization, verified 1134s): release archive ships eight deployable binaries and no longer includes the control-plane `pgctl`, so deploy-engine changes do not alter the archive; Stage 10 verifies an existing remote release tree against the local manifest and, when every deployed file matches, uploads only `manifest.json`/`sbom.json`; portal bundles and archives are content-addressed; uploads use 1 MiB chunks with restart-on-failure retries; force-fresh keeps package/TLS/config markers and invalidates only data-bearing PostgreSQL/audit plus the PgBouncer/Redis/object-storage/backup start/verify markers; Stage 15 uses 45 s checks and one reconnect/whole-host retry on transport failure; the final summary prints per-stage timings. Verified on the single-host test server: 19 min total, 17/17 checks, 14,880 attempts seeded.
- 2026-12-14: **force-fresh host-name marker cleanup and launcher firewall hand-off.** The pre-wipe reset now invalidates the PgBouncer/Redis/object-storage/backup start/verify markers under every host directory (`$markers/<target>/*/...`, e.g. `core-live`) instead of a hardcoded `node-*` glob; with the old glob a `fresh --force-fresh` run stopped `pg-object-storage-daemon` but skipped its `apply-daemon` step as unchanged and failed the mTLS health probe. `deploy/deploy.sh` no longer translates `FIREWALL_ENABLED=false` into `--skip-firewall`; `pgctl up` already reads `[network].firewall_enabled` from the compiled `.env`, and the translated flag tripped the AI-agent bypass guard even though the file explicitly disabled the stage.
- 2026-12-05: **public admin edge allowlist.** `pg-deploy-plan::service_env` now renders `ADMIN_LAN_CIDRS` for `pg-admin-back` from `LAN_ALLOWED_CIDRS`; when `ADMIN_EXPOSE_PUBLIC=true` and `ADMIN_ACKNOWLEDGE_PUBLIC_RISK=true` it renders `0.0.0.0/0,::/0` so the public Nginx vhost (which has no CIDR allowlist) and the edge LAN guard agree. Before this, a verified public admin login still received `403 ADMIN_LAN_ONLY` from the edge default (loopback + RFC1918). An admin-only `--update` deployed the new config and a public login returned 200.
- 2026-12-05: **core runtime secrets and sandbox proxy wiring.** `credentials_for_config` gives every core service the object-storage KEK (`object_storage_kek_keyring`) and, when Fake Rails is enabled, the control token (`FAKE_RAILS_CONTROL_TOKEN`). `systemd::credential_environment_lines` exports `OBJECT_STORAGE_KEK_KEYRING_PATH=%d/object_storage_kek_keyring` and `FAKE_RAILS_CONTROL_TOKEN_PATH=%d/FAKE_RAILS_CONTROL_TOKEN` (credential ids are uppercase, matching `LoadCredential`), and `core-rs` hydrates both from their `_PATH` values at startup before connecting the database or starting workers. `pg-deploy-plan::service_env` also renders `SANDBOX_CORE_BACK_URL(S)` on `pg-admin-back` from the planned sandbox service. Together these close live KYB content `503 STORAGE_OBJECT_UNAVAILABLE`, sandbox `503 SANDBOX_NODE_UNAVAILABLE` and sandbox Fake Rails `401 FAKE_RAILS_CONTROL_UNAUTHORIZED` after a normal deploy. Verified with `--update --only=core,sandbox,admin` (17/17 checks; KYB content 200; sandbox summaries 200, 100 Fake Rails accounts).
- 2026-12-05: **Fake Rails control loopback.** `service_env` used the host peer address for `FAKE_RAILS_CONTROL_URL`, but Fake Rails binds `127.0.0.1` on its own host for the Nginx loopback upstream. A co-located core therefore got `ECONNREFUSED` on the public/private address. The renderer now uses `127.0.0.1` when the core and Fake Rails share a host and the peer address only for a remote Fake Rails. A unit test covers the co-located case.
- 2026-12-06: **remote Fake Rails `/control` vhost (DC-07).** `plan_fake_rails_sites` renders an additional `fake-rails-control` Nginx site on every Fake Rails host when a core on another host needs the control API. It listens on `nginx_port + 1` (8445 by default) with the internal `fake-rails` server leaf, `ssl_client_certificate internal-ca.crt`, `ssl_verify_client on`, a source allowlist of the remote core IPs plus loopback, and proxies only `/control/` to the loopback emulator; `/` answers 404. `pgctl provision --target nginx` resolves `fake-rails.crt/key`, `internal-ca.crt` and `fake-rails-client.crt/key` from `[tls].pki_dir`, uploads them to `/etc/pg/fake-rails-control/` as a credential binding, and verifies `/health` with the client certificate. The firewall plan opens the control port only to the core hosts (and never to any source); a co-located-only deployment renders no extra site, rule or material.
- 2026-12-05: **PKI persistence and preflight guard.** A fresh GitHub runner has no PKI; each run previously generated a new CA, invalidating existing client certificates (`invalid peer certificate: BadSignature` on the next local deploy). `pgctl preflight` (and the `--skip-preflight` PKI-stage gate) now compares the control-host `internal-ca.crt` with the CA installed for a service on each target; a missing/mismatched CA is a precondition error unless `--rotate-certs` is explicit. The workflow restores `DEPLOY_PKI_TAR` into `deploy/pki`, exposes a `rotate_certs` input (default false), rewrites every `*_SSH_KEY_PATH` to the runner key, forces `AUTO_GENERATE_MISSING_SECRETS=false`, validates a `lan_allowlist` override and verifies the runner is already covered instead of widening the durable allowlist, and uses a job-local known-hosts file. `scripts/pki-export-secret.sh` creates the secret. `deploy.sh` follows symlinked env files with `stat -L` and bootstraps `pgctl` with `--locked`.
- 2026-12-05: **second deployment-engine audit batch.** The primary HBA now admits shared audit/log writer roles for remote core/backup sources (the owner remains loopback-only); the backup daemon renders `BACKUP_ALLOW_INSECURE_HTTP` and the pre-migration trigger derives its scheme, bind host and planned port from the same config; `PG_REPLICA_NODES` renders `host:port` with bracketed IPv6 and the daemon parser accepts it; the local mail sink keeps `SMTP_SECURITY=NONE`; SMTP/SMS/Google secrets are delivered as `LoadCredential`s and hydrated; `python3` is in the base packages for the trigger; the destructive fresh `--only` guard runs before build/PKI; the drill uses the audit endpoint's user and password; and a remote Fake Rails host is refused by validation because the control API binds loopback (superseded 2026-12-06 by the internal-TLS `/control` proxy, DC-07). Live update: 17/17, pre-migration backup PASSED, HBA shows `gw_audit_user`/`gw_logs_user`, mail sink `SMTP_SECURITY=NONE`, sandbox 200.
- 2026-12-06: **remaining-gaps phase 1.** `UpCheckpoints` carries a fingerprint of the effective config, source, `--only`/`--nodes` and PKI rotation; a mismatch or a pre-fingerprint file resets completed stages, and fresh/force-fresh always reset. `--allow-migration-without-backup` logs the failure instead of blocking, with a production guard. `SSH_ALLOWED_CIDRS` is a first-class SSH-only allowlist (fallback `LAN_ALLOWED_CIDRS`); firewall and validation use it, while LAN vhosts keep the LAN list. The workflow restores `DEPLOY_KNOWN_HOSTS` into a 0600 job-local store and only uses `--accept-new-host-keys` when the store is absent.
- 2026-12-05: **manual GitHub Actions fresh deploy.** Added `.github/workflows/fresh.yml` (`Fresh deploy`, `workflow_dispatch` only): it writes `deploy/deploy.env` from the `DEPLOY_ENV` secret and `~/.ssh/deploy_key` from the `SSH_KEY` secret (both 0600, CRLF/BOM stripped, key validated with `ssh-keygen -y`), installs Rust 1.100.1, Bun 1.4.5 and `zstd`, caches Bun installs, installs the frozen lockfiles for `packages/ui`, the four portals and `uat-studio`, and runs `./deploy/deploy.sh deploy/deploy.env --fresh --force-fresh --accept-new-host-keys --yes --skip-build` with prebuilt binaries. Optional `skip_preflight` / `skip_watch` inputs map to the corresponding `pgctl up` flags; a `fresh-deploy` concurrency group serialises destructive runs; an `if: always()` step removes the SSH key, env file, state store and host pins; secrets are never echoed. The production `--i-know-what-i-am-doing` guard is unchanged.
- 2026-12-05: **first fully successful hosted fresh run.** Run `47543618338` on `76f03d58` finished 14/14 in 1671 s. The stack had 14,885 synthetic attempts, all Live/Sandbox cores/edges/Fake Rails healthy, public admin/merchant/checkout 200, admin login 200, and the backup overview healthy with a full 43.6 MB backup PASSED (local repository + shared object vault). The run exposed and fixed four generated-config defects: PgBouncer needs plaintext credentials for the PostgreSQL SCRAM handshake; the pooled owner rule must be `verify-ca` like the app rule; the Redis ACL verification must read the ACL file instead of `ACL LIST`; and the co-located backup daemon needs loopback PostgreSQL plus `pg_hba` replication lines for its local WAL stream.
- 2026-12-17: Mandatory Fake Rails/Sandbox deploy policy/planning, testing-server attestation preparation and credential delivery, production hardening validation, provider-policy rendering and provider-aware seeds (`seed base` without blueprints, Sandbox-only `seed sandbox-providers`); the Sandbox database stage and local launchers now run `seed sandbox-providers`.
- 2026-12-17 (follow-up): `tests/unit/sandbox-provider-seed-wiring.test.ts` pins Sandbox-only `seed sandbox-providers` in `pgctl up` and both local launchers and the absence of the retired Live `seed fake-rails` path.
- 2026-12-18 (round-3 remediation): schema 54 / 83 migrations; Fake Rails latest PG schema v4 verification; external PostgreSQL owner-side `migrate plane-policy` convergence; edge Redis credentials and firewall access; signed object-storage backup manifests fail closed on restore/drill.
- 2026-12-17 (audit closure): Dedicated Fake Rails PostgreSQL store provisioning/migration/provider auth/SSL and launcher wiring; all-20-family Sandbox seed with independent Vault-sealed credentials; strict verify checks `/ready`/control auth/DB plane flags/seed presence; attestation fingerprint/key-id/rotation-overlap delivery; semantic `sandbox sync` excludes immutable gateways; schema 53/82 migrations; deploy/plan/pgctl crates and workspace green; live multi-host deploy and external certification remain `BLOCKED_EXTERNAL`/unrecorded.
- 2026-12-10: **role/authority release deployment hardening.** Verified `v0.1.0-21ce9a0e-dirty` to the single-host test server with `--update --rotate-certs` after preserving the generated DB/KMS/Redis/KEK/backup secrets from the target and rotating the explicit app credentials plus the internal CA/leaves. Fixed two generated-script defects exposed by the run: `redis_apply_script` now restarts Redis before the TLS `CONFIG SET` and wraps every `redis-cli` probe in `timeout` (the old order hung against the previous leaf during `--rotate-certs`), and `release::build` makes the staging tree traversable (`0755` directories, world-readable files) before creating the archive (extracted releases were `0754`, causing `203/EXEC` for `pg-object-storage-daemon` and other service users). Result: 16/16 fleet verify, all four portals 200, admin/UAT/Fake Rails old passwords 401 and new passwords 200, catalog 54 authorities/10 groups, 7 system roles, reverse lookup 200.
- 2026-12-06: **Fake Rails egress and route recovery.** `service_env` now renders `FAKE_RAILS_ALLOWED_HOSTS` on every core service from `fake_rails.allowed_hosts` (falling back to the public base URL host) and, when that base URL is plain HTTP and the core is a test server / the deployment is non-production / `allow_in_production` is set, `FAKE_RAILS_ALLOW_IN_SECURE_HTTP=true` -> `FAKE_RAILS_ALLOW_INSECURE_HTTP=true`.
- 2026-12-14 (portal transfer compression): the generated admin-LAN, merchant-public, checkout-public, LAN-portal and Fake Rails vhosts now render `gzip on`, `gzip_vary`, `gzip_proxied any`, level 5 and explicit JS/JSON/SVG/CSS/WASM/XML types. `text/event-stream` is deliberately absent so SSE stays unbuffered and uncompressed. Before this the merchant landing transferred 1.94 MB of JS and 510 KB of CSS uncompressed; the initial merchant set now transfers roughly 345 KB gzip JS/CSS plus 100 KB WOFF2 (~463 KB total) (cold slow-4G + 4× CPU LCP 3.34 s). `nginx::tests::content_vhosts_compress_assets_and_never_compress_sse` covers all content vhosts.
- 2026-12-14 (`D-22` mandatory control-host state backup, Google Drive mirror, pre-deploy restore drills & agent anti-bypass lock): added `pgctl/src/state_backup/` (`bundle.rs` deterministic `.tar.zst` + `age::scrypt`, `gdrive.rs` dual Service Account RS256 / OAuth 2.0 Drive API v3 client, `gdrive_auth.rs` PKCE loopback auth, `drill.rs` 8-point scratch restore drill, `server_drill.rs` live `backup-daemon-rs` pre-deploy drill), `pgctl state {gdrive-auth,backup,drill,list,restore}`, Stage 6b (control-host bundle upload + Drive download + 8-point drill; `--fast` reuses `<24h` verified receipt on unchanged fingerprint) and Stage 6c (pre-deploy `backup-daemon-rs` full backup + scratch drill on `update`), hard production refusals for `--skip-state-backup`, `DEPLOY_STATE_BACKUP_ENABLED=false`, `--skip-pre-deploy-drill`, and `AUTO_GENERATE_MISSING_SECRETS=true`, plus `[INPUT_REQUIRED]` + `AGENT_BYPASS_FORBIDDEN` in `agent_guard.rs` and `.github/workflows/fresh.yml` `restore_state_from_gdrive`.
- 2026-12-19 (round-4 remediation): `plan_fake_rails_sites` now binds the Fake Rails Nginx vhost to the local PKI leaf (`fake-rails.crt`/`fake-rails.key`) uploaded by `pgctl provision --target nginx` as a `fake-rails-tls` credential binding (custom cert paths are honored), proxies `/providers/` in addition to `/rails/`, `/portal-api/` and `/sdk/`, and health checks in `commands_verify` read the root-only Fake Rails control-token credential with privileged access. `plan_backup_daemon` adds the PostgreSQL 18 toolchain install/verify steps for backup hosts. Populated lab update after these changes passed 17/17 verify checks and the Stage 6b/6c state + server backup/restore drills.

- 2026-12-20 — `pgctl up` stages reordered after Nginx: Stage 13a Sandbox provider seed, Stage 13b testing-server Live provider seed behind explicit `SEED_TESTING_LIVE_EMULATORS=true`/`--with-testing-live-emulator`, Stage 13c synthetic seed (verified attestation, DB plane check, emulated baseline pre-flight, plane-aware HTTP/internal-CA HTTPS sync) and Stage 13d UAT. `pgctl verify` validates 20 Live emulated gateways/routes/LIVE credential sets when enabled and zero otherwise. Verified `pgctl` 553 tests and local single-host update deployment evidence in `TRACKER.md`; destructive fresh/`--force-fresh` verification remains pending explicit approval and multi-host deploy remains unrecorded.
- 2026-12-23 (UAT redesign / R8): replaced the retired migration-comparison preflight text with `pgctl preflight`, documented Stage 13a–13e (always-run 13d `seed-uat`, stdin-only env, root-owned `0400` UAT `LoadCredential` files, inline unit env, no tracks), the shared `checkout_front_base_url`/optional `CHECKOUT_PUBLIC_BASE_URL` derivation and the Fake Rails `/ready` Nginx proxy.
