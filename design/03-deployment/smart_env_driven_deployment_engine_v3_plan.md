# Smart `.env`-First Automated Deployment Engine v3 (`pgctl` Redesign & Implementation Blueprint)

> **Status:** Approved Redesign Blueprint (Pre-Implementation — Green-Field Freedom; No Production Data Constraints)  
> **Date:** 2026-12-03  
> **Target Audience:** Implementing AI agents and platform engineers upgrading `pg-deploy-config`, `pg-deploy-plan`, `pgctl`, and companion runtime crates.  
> **Lineage:** Synthesizes and surpasses both the retired TypeScript orchestrator (`5c993cc9~1:deploy/`, `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md`) and the partial Rust `pgctl` v2 port (`design/14-rust-port/07_deploy_engine_v2.md`, `project-design/parts/07-deploy/**`).

---

## 0. Executive Summary & Architectural Vision

### The Problem (Why v2 Feels Like a Regression)
During the Rust/ntex port, individual `pgctl` subsystems were built to a high security standard (`rcgen` ECDSA P-256 PKI with CRLs, `russh` with host-key pinning, `age` secrets + systemd `LoadCredential=`, `nftables` with 60 s auto-revert, `SO_REUSEPORT` zero-downtime handoff, PostgreSQL 18 + Patroni + PgBouncer + Valkey/Redis + MinIO + Backup + Object Storage + Observability planners). However, **the end-to-end orchestrator was never unified**:

- Deploying a real environment today requires ~18 manual CLI commands (`config import`, `hosts enrol`, `pki init/issue`, per-target `provision apply` because `--target all` is plan-only, manual `core-rs migrate deploy` × 4 databases, manual `seed`, manual `admin create`, manual `install-units.sh`, manual Nginx/certbot, manual `firewall apply`, manual verification).
- `pgctl deploy` (`deploy_remote.rs`) only patches a pre-bootstrapped single-host `pg-local-stack` checkout with hardcoded `--chown=pgdeploy:pgdeploy` and a 64 MiB upload ceiling.
- `pgctl service install` does **not** render `/etc/pg/<service>/config.env` or create Unix accounts for most services; remote env rendering lives trapped inside `commands_local.rs`.
- `PgctlConfig` rejects `[storage.*]` sections, silently drops typed DB/Redis/ClamAV/Audit/Log fields when building storage plans, and Postgres defaults to a static 32 GiB RAM profile (OOM-crashing smaller machines) because `Probe` facts are collected and then discarded.
- There is no `DEPLOY_MODE=auto` per-host mode detection, no unified preflight, no cross-host `pgctl verify`, no live `/metrics` `watch` with automatic rollback, no release pruning (`keep_releases`), and no `runtime-config.js` portal deployment.

### The North-Star Operator Experience
Deployment must collapse back into **one `.env` file as the single source of truth** and **one command**:

```bash
# Minimal (defaults: deploy/deploy.env, DEPLOY_MODE=auto, build+generate+deploy+verify)
./deploy/deploy.sh

# Explicit env file, zero extra flags needed
./deploy/deploy.sh deploy/prod.env

# Or directly via pgctl (the bash wrapper just ensures pgctl is built and execs it)
pgctl up --env deploy/prod.env
```

Press **Enter once** and the engine:
1. Parses, validates, and compiles the `.env` file into a canonical desired-state IR and encrypted secret store (no manual `config import` or `secrets.env` juggling).
2. Auto-detects the host topology (`1` single-host box, `2`-host split, `3`-host production, or `N`-host HA distributed), deduplicates shared hosts, detects local vs remote targets, and audits placement anti-patterns.
3. Runs a **4-stage Preflight & Hardware Telemetry Probe** across all hosts (OS, arch, kernel/`io_uring`, CPU, RAM, swap, NVMe/SSD/HDD disk class, free space, clock skew, port ownership, existing clusters/services, private-network mesh reachability, and DNS/TLS checks).
4. Automatically resolves the **per-host and per-tier deployment mode** (`fresh`, `update`, `scale-out`, or `repair/resume`) when `DEPLOY_MODE=auto`.
5. Computes a **Co-Location-Aware Resource Allocation & Optimization Plan** per host (mathematically balancing PostgreSQL 18, PgBouncer pools, Redis `maxmemory`, `core-rs` workers/SQLx pools, edges, ClamAV, systemd cgroup v2 quotas, and kernel `sysctl` against each host's real hardware).
6. Builds Rust binaries (locally or remotely based on arch/strategy, content-cached) and enabled frontend SPAs + UAT Studio (in parallel, SHA-256 cached) **overlapped** with PKI issuance and storage convergence.
7. Generates and uploads **every** artifact deterministically from the `.env` file: ECDSA P-256 PKI + CRL, storage configs + TLS certs, per-service `/etc/pg/<service>/config.env`, root-owned `0400` `LoadCredential=` secrets, hardened systemd units + `@next` templates, portal `dist/` + `runtime-config.js`, Nginx vhosts + automated Certbot bootstrap/timers, observability stack, and `nftables` ruleset (with 60 s lockout auto-revert).
8. Executes migrations (`core-rs migrate deploy` across Live, Sandbox, Audit, Log with pre-migration encrypted backup), rolling `SO_REUSEPORT` zero-downtime service handoffs, idempotent seeding/admin/comms bootstrap, cross-host end-to-end verification (`pgctl verify`), live `/metrics` post-deploy watch with **real automatic rollback on SLO breach**, release pruning (`keep_releases`), and a crisp audit summary.

### Non-Negotiable Platform Invariants Preserved
- PostgreSQL 18 is the only runtime database; money remains `NUMERIC(18,4)` / `rust_decimal`.
- Edge hosts **never** receive `DATABASE_URL`, `KMS_MASTER_KEY`, or another tier's mTLS client key.
- Internal Root/Intermediate CA private keys **never** leave the control host.
- Secrets **never** appear in `pgctl.generated.toml`, `/etc/pg/<service>/config.env`, CLI `argv`, systemd `ExecStart`, or logs; they are delivered exclusively via systemd `LoadCredential=` (`0400` root-owned) or stdin-piped ephemeral `0600` files (`PGPASSFILE`).
- Migrations are forward-only; automatic rollback restores binaries, symlinks, and versioned configs—never database schema.
- Backup repositories are **never** wiped, even under `--force-fresh`.

---

## 1. Audit Baseline: Legacy Engine vs. Current `pgctl` vs. Target v3

| Capability | Retired TS Engine (`5c993cc9~1:deploy/`) | Current Rust `pgctl` v2 | Target v3 Blueprint |
| :--- | :--- | :--- | :--- |
| **Single source of truth** | `deploy.env` (282 keys, Zod 4) | Manual `config import` -> `pgctl.toml` + `secrets.env`/`secrets.age`; `[storage.*]` rejected by `load_toml_file` | **Single `.env` file** compiled in-memory to unified `PgctlConfig` + auto-managed `secrets.age`; `.toml` still supported for power users |
| **Entrypoint UX** | `./deploy/deploy.sh [--env ...]` (1 command) | ~18 manual `pgctl` + `core-rs` + `install-units.sh` commands | **`./deploy/deploy.sh [file.env] [opts]`** (`pgctl up`) — 1 command, zero required flags |
| **Host & topology auto-detection** | Deduplicates by `host:port`, single/split/distributed, IPv4 only | Deduplicates hosts, but `import_env.rs:693` rejects DNS/IPv6 and lines `2188-2191` misassign `CORE_SSH_USER` to edges | Deduplicates IPv4/IPv6/DNS, fixes SSH user bug, adds **`DEPLOY_TARGET_HOST` single-box shorthand**, anti-pattern auditor, ASCII topology map |
| **Fresh vs. update auto-detection** | `DEPLOY_MODE=auto` per-host tool probe (`hostProbe.ts`) | None (`ProvisionMode` only `fresh\|update`; `DeployMode::Auto` unused) | **Per-host + per-tier 4-state detector**: `fresh`, `update`, `scale-out` (mixed fleet!), `repair/resume` |
| **Preflight & telemetry** | Single-shot `HOST_SNAPSHOT_SCRIPT` (OS, tools, disk, RAM, clock, `ss` port ownership, `--stop-unmanaged`) | Local-only `cutover preflight`; remote checks only in manual `lab` | **4-stage Preflight**: Control-host (P0) + SSH/Key/Lock (P1) + Single-shot JSON `HostTelemetry` incl. NVMe/SSD/HDD & `io_uring` (P2) + Inter-host Private Mesh & DNS/ACME (P3) |
| **Hardware resource allocation** | Basic PG RAM sizing (`25%`/`75%`) + ClamAV `<2GB` warning | `probe-memory` stdout discarded (`provision_exec.rs:399`); static **32 GB PG profile OOMs small boxes**; `StorageSettings::from_config` drops typed config fields | **Co-location-aware `ResourceAllocator`**: balances PG18, PgBouncer (`S-DB-11`), Redis, `core-rs` workers/SQLx pools, edges, ClamAV, systemd cgroup v2 (`MemoryHigh`/`MemoryMax`/`CPUWeight`), and `sysctl` |
| **Build & packaging** | Parallel SHA-256 cached SPA builds; rsync source + remote `bun install` | `deploy_remote.rs` builds for `pg-local-stack` (`remote-build` bug at line `532`); `release/build.rs` omits portals & leaves `schema_min`/`schema_max` `None`; 64 MiB upload cap | Incremental cached Rust + parallel SHA-256 SPA + UAT builds; arch mismatch detection (`--build=auto\|local\|remote`); unified `/opt/pg/releases/<id>` + portals + `runtime-config.js`; **streaming upload (no 64 MiB cap)**; real `schema_min`/`schema_max` |
| **PKI & storage TLS** | OpenSSL RSA-4096/2048; self-signed PG; plaintext Redis | `rcgen` ECDSA P-256 + CRL + `verify-full` plans, **but storage targets never upload certs** (`commands_provision.rs:146`) | Auto-init/issue/renew/SAN-drift reissue + automatic least-privilege upload to **all** compute **and** storage hosts (`postgres`, `pgbouncer`, `redis`, `audit-log`, `wal-archive-client`) |
| **Remote `config.env` & users** | Full env rendering per role/node (`hostPlanner.ts`) | **Missing** for remote hosts (trapped in `commands_local.rs:1319-2150`); Unix user creation missing for 7/8 services | Pure `pg-deploy-plan::service_env` for remote (`LoadCredential` `%d/...`, zero secrets in env) + local; automatic Unix user/group creation for all 8 services |
| **Process supervision & rollout** | PM2 with ~0.4 s restart gap; rolling batches; no rollback | Local-only `SO_REUSEPORT` handoff (`handoff.rs`); `deploy_remote.rs` restarts `pg-local-stack`; `rollback` prints text only | Per-service hardened systemd units on `/opt/pg/services/<svc>/current`; **remote `SO_REUSEPORT` zero-downtime handoff** over SSH + rolling batches + real remote `rollback` + `keep_releases` pruning |
| **Storage provisioners** | PG18 + PgBouncer (`KillSignal=SIGINT`), Redis, ClamAV, Audit/Log, Object Storage, Backup/MinIO | Planners exist, but `--target all` is plan-only; `redis.rs:269` still runs `ufw allow` | Ordered `--target all` convergence with resumable checkpoints; PgBouncer `KillSignal=SIGINT` + 45 s login drain; Redis `CONFIG SET save ""` + Arch Valkey symlink handling; UFW remnant deleted |
| **Migrations, seeds, bootstrap** | `prisma migrate deploy` + `pg_dump` + `seed` + `fake-rails` + `synthetic` | `core-rs` CLIs exist, **never called by `pgctl`** | Native `core-rs migrate deploy` (Live/Sandbox/Audit/Log) with pre-migrate backup daemon trigger; idempotent `seed base`, `admin create`, `comms bootstrap`, `seed fake-rails`, `seed synthetic`, `sandbox sync` |
| **Nginx, Certbot & Firewall** | Nginx 6 sites + certbot timer + UFW | Nginx fails closed if cert missing; `firewall.rs` (`nftables` + 60 s auto-revert) disconnected & missing LAN/obs ports | Automated initial `certbot certonly` bootstrap + renewal timers; unified `nftables` (`table inet pgctl`) covering all roles, LAN ports, dynamic `http_port`, and observability |
| **Verification & watch** | Full cross-host `healthVerifier.ts` (mTLS, edge->core, storage, vhosts) | `verify.rs` is **dead code**; `watch` reads offline JSON file and never rolls back | Full **`pgctl verify`** (cross-host mTLS, edge->core channels, leader election, storage, backup, object vault, firewall drift, cert expiry, portal `runtime-config.js`) + live `/metrics` **`watch` with auto-rollback** |
| **Runtime prod readiness** | Single-role app/worker | `DEPLOYMENT_GUIDE.md` §19 blockers: `pgw_app_login BYPASSRLS` shortcut & `pg-redis` lacks `rediss://` TLS | Companion fixes: dedicated `pgw_worker_login` / `WORKER_DATABASE_URL` + `pg-redis` TLS (`rediss://` + client cert) |

---

## 2. Operator UX & Single-Entrypoint Contract

### 2.1 Zero-Friction Entrypoint (`deploy/deploy.sh`)
Create a thin, POSIX-clean Bash launcher at `deploy/deploy.sh` (`chmod +x`) that requires **zero manual compilation**:

```bash
# Behavior of deploy/deploy.sh:
# 1. Resolve repo root.
# 2. Check if backend-rs/target/release/pgctl is missing or older than pgctl/crate sources;
#    if so, build `cargo build --release -p pgctl` once (incremental, ~2-5s after first build).
# 3. If the first positional argument is an existing file (e.g. `./deploy/deploy.sh deploy/prod.env`),
#    translate it to `--env <file>`. Otherwise default to `deploy/deploy.env` if present.
# 4. `exec backend-rs/target/release/pgctl up "$@"`
```

### 2.2 Complete `pgctl` Orchestration Command Surface

```text
# Primary one-command lifecycle
pgctl up [--env <file.env> | --file <pgctl.toml>] [OPTIONS]

# Focused operational commands (all accept --env <file.env> directly!)
pgctl plan      --env <file> [--probe] [--json]       # Topology + Resource Budget + Action Diff (zero mutations)
pgctl preflight --env <file> [--stop-unmanaged] [--json]
pgctl verify    --env <file> [--only <roles>] [--json]
pgctl status    --env <file> [--json]                 # Live fleet releases, health, leaders, schema, certs, lag
pgctl rollback  --env <file> [--to <release>] [--only <roles>] [--dry-run]
pgctl logs      --env <file> <service> [--node <id>] [--since 1h] [-f]
pgctl destroy   --env <file> --confirm-destroy        # Guarded reset for dev/test environments ONLY (refused in prod)
pgctl env init  [--preset single-host|split-2|prod-3|ha-5] [--out deploy/deploy.env]  # Generates annotated .env + strong random secrets
```

### 2.3 `pgctl up` Options (Everything Optional — Sensible Defaults)

| Flag | Default | Semantics |
| :--- | :--- | :--- |
| `--env <path>` | `deploy/deploy.env` | Single-source-of-truth `.env` file (also accepts `.toml` via `--file`). |
| `--mode <auto\|fresh\|update>` | `DEPLOY_MODE` (`auto`) | `auto` probes each host & tier; `fresh` forces full bootstrap + emptiness check; `update` converges existing stack. |
| `--fresh` / `--update` | `false` | Shorthand aliases for `--mode fresh` / `--mode update`. |
| `--force-fresh` | `false` | Implies `--fresh`; wipes existing DBs/Redis/Vault/FakeRails after taking a safety encrypted backup of Live DB. **Never** wipes backup repos. Refused in `production` unless `--i-know-what-i-am-doing` + interactive confirmation. |
| `--build <auto\|local\|remote\|skip>` | `auto` | `auto` builds locally if host arch matches targets, otherwise cross-compiles or builds on target; `skip` reuses cached binaries/SPAs. |
| `--rebuild` | `false` | Ignores Rust & SPA SHA-256 build caches. |
| `--only <roles>` | all enabled | Restricts to subset: `storage`, `postgres`, `pgbouncer`, `redis`, `audit-log`, `clamav`, `object-storage`, `minio`, `backup`, `core`, `sandbox`, `fake-rails`, `admin`, `merchant`, `checkout`, `portals`, `nginx`, `observability`, `uat-studio`, `firewall`. |
| `--nodes <id1,id2>` | all nodes | Limits rollout to named node IDs. |
| `--rolling-batch <n>` | `ROLLING_BATCH_SIZE` (`1`) | Compute nodes upgraded concurrently per batch. |
| `--dry-run` | `false` | Runs validation, telemetry probe (if reachable), resource calculation, and prints the exact staged execution plan without changing any host. |
| `--preflight-only` | `false` | Runs P0–P3 preflight and exits `0` (pass) or `3` (blockers). |
| `--skip-preflight` | `false` | Emergency bypass (logs loud warning; never skips schema/config validation). |
| `--stop-unmanaged` | `false` | Safely terminates `unmanaged-same-repo` dev listeners during preflight if zero other blockers exist. |
| `--skip-verify` | `false` | Skips Stage 15 full fleet verification (never skips per-batch readiness gates). |
| `--watch` / `--no-watch` | `WATCH_ENABLED` (`true` in prod, `false` in dev/test) | Runs post-deploy live `/metrics` watch window with automatic rollback on SLO breach. |
| `--rotate-certs` | `false` | Rotates CA & re-issues all leaves (refused with `--only`/`--nodes`). |
| `--enforce-firewall` | `true` on `fresh`, `auto` on `update` | Forces `nftables` convergence & drift check. |
| `--accept-new-host-keys` | `false` (or `SSH_KNOWN_HOSTS_POLICY=tofu` in non-prod) | Auto-enrols unseen SSH host keys; **always rejects changed/mismatched keys** (MITM protection). |
| `--resume` | `true` | Automatically skips stages/steps already completed for the current plan fingerprint after an interrupted run (`--no-resume` forces re-evaluation). |
| `--parallel <n>` | `8` | Max concurrent SSH host operations during independent phases. |
| `--yes` | `false` | Non-interactive mode for CI/automation. |
| `--json` | `false` | Emits NDJSON structured stage events + final summary report. |

### 2.4 Exit Codes (Deterministic Automation Contract)
- `0` — Success (all stages + verification + watch passed).
- `1` — Execution failure during a mutating stage (checkpoint saved for `--resume`).
- `2` — Usage / CLI / `.env` validation error (failed before any SSH connection).
- `3` — Preflight blocker or post-deploy verification failure.
- `4` — Post-deploy watch window SLO breach -> **automatic rollback succeeded**.
- `5` — Post-deploy watch window SLO breach -> **automatic rollback failed** (operator intervention required).

---

## 3. Single Source of Truth: Unified `.env` Specification & Internal IR Compilation

### 3.1 Eliminating the `.env` vs. `pgctl.toml` vs. `[storage.*]` Split
Today the codebase has three competing config shapes (`deploy.env`, `PgctlConfig`, and `StorageOverrides`). Redesign cleanly:

1. **Unify `PgctlConfig` (`pg-deploy-config/src/model.rs`)**:
   - Embed `pub storage: StorageConfig` (PostgreSQL tuning/Patroni/HA, PgBouncer, Redis engine/ACL/Sentinel, Audit/Log, ClamAV) directly into `PgctlConfig`.
   - Embed `pub resources: ResourcePolicyConfig` (explicit override caps & profiles).
   - Embed `pub admin_bootstrap: AdminBootstrapConfig` (`email`, `password` secret ref, `full_name`, `create_dev_users`).
   - Embed `pub uat_studio: UatStudioConfig` (`enabled`, `node`, `port`, `nginx_port`, `domain`, `ssl`, `allowed_cidrs`).
   - Embed `pub mail_sink: MailSinkConfig` (`enabled`, `smtp_port`, `http_port` — refused in `production`).
   - Embed `pub certbot: CertbotConfig` (`email`, `staging`, `auto_issue`, `webroot_dir`).
   - Delete the hacky `parse_storage_document()` TOML-stripping workaround in `pg-deploy-plan/src/storage/mod.rs`. Every command uses one single loader.

2. **In-Memory `.env` Compiler (`pgctl::config_load::load_deploy_input`)**:
   - Accepts either `.env` (detected by extension or content) or `.toml`.
   - When given a `.env` file:
     1. Parses `.env` with strict quoting/escape rules and runs `pg_deploy_config::compile_env(&raw_env) -> CompiledDeployInput { config: PgctlConfig, secrets: BTreeMap<String, Zeroizing<String>>, problems: Vec<ConfigProblem> }`.
     2. Applies **Single-Host Shorthand Expansion** (Section 3.2) if `DEPLOY_TARGET_HOST` is set.
     3. Auto-generates missing non-external secrets ONLY when `AUTO_GENERATE_MISSING_SECRETS="true"` (default `false` in prod, `true` in `pgctl env init`) and persists them cleanly so re-runs are idempotent.
     4. Validates **everything** (`pg_deploy_config::validate(&config, &secrets)` — including weak-secret checks across **all** secrets incl. SMTP/SMS/Google/Admin, PAN/Luhn guard, production guards, port collisions, SAN coverage, cron syntax).
     5. Materializes deterministic state under `.pgctl-state/<DEPLOY_NAME>/` (mode `0700`, gitignored):
        - `pgctl.generated.toml` (mode `0600`, zero secret values — header `# GENERATED FROM <env-path>; DO NOT EDIT`)
        - `secrets.age` (encrypted with `.pgctl-state/<DEPLOY_NAME>/age.key` mode `0600`, or operator's `$PGCTL_AGE_KEY`)
        - `plan.json` & `resource-plan.json` (auditable artifacts)
     6. Feeds `(PgctlConfig, SecretStore)` directly into the orchestrator—the user never runs `config import`!

3. **Canonical Secret Naming Registry (`pg-deploy-config/src/secrets_registry.rs`)**:
   - Define **one** `enum SecretId` (or `pub const` table) shared by `import_env.rs`, `storage/settings.rs`, `storage/redis.rs`, `backup_daemon.rs`, `object_storage.rs`, and `credential_upload.rs`.
   - Fixes every current secret-name mismatch (`pg_db_password` vs `pgw_owner_password`, `redis_password` vs `redis_core_password`, `backup_primary_s3_access_key` vs `backup_s3_access_key`, `backup_encryption_key_hex` vs `backup_encryption_key`).

### 3.2 Deploy `.env` File Structure, Parameters & How to Generate/Build One

Because the `.env` file is the **single source of truth** for the entire v3 engine, both operators and tools should follow the exact parser grammar, topology expansion rules, and parameter taxonomy implemented in `pg-deploy-config/src/import_env.rs`.

#### A. File Syntax & Parsing Contract (`parse_env_source`)
- Standard `KEY=VALUE` pairs, one per line. Blank lines and `#` comment lines are ignored; lines without `=` are skipped.
- **Quotes & Inline Comments**: Double (`"..."`) or single (`'...'`) quoted values terminate at their matching closing quote (any trailing comment after the closing quote is ignored). Unquoted values trim surrounding whitespace and stop before ` #` (space followed by `#`).
- **Overrides**: If the same `KEY` appears multiple times, the last entry wins.
- **Strict Guards**:
  - Unknown keys are preserved in `config.extra` and surface an `[UNMAPPED]` warning so typos are caught early.
  - Cardholder PAN/CVV keys or Luhn-valid 13–19 digit values trigger `[PAN_RAIL_GUARD]` and abort immediately.
  - Weak secrets (short, repeated, or sequential values) trigger `[WEAK_SECRET]` errors.

#### B. How to Generate or Build a Deploy `.env` File

1. **Recommended — Generate a Starter with `pgctl env init`** (or copy `deploy/deploy.env.example`):
   ```bash
   # Single-box dev / staging / UAT
   pgctl env init --preset single-server --out deploy/deploy.env

   # Multi-host staging (separated core, edges, DB/Redis, backup, vault)
   pgctl env init --preset staging --out deploy/deploy.env

   # Production HA (multi-core, Patroni PG HA replicas, separate audit/log DBs, Redis, strict host keys)
   pgctl env init --preset production-ha --out deploy/deploy.env
   ```
   Pass `--force` to overwrite an existing file, and always set `chmod 600 deploy/deploy.env`.
2. **Choose Topology Shape (Shorthand vs. Distributed Nodes)**:
   - **Option 1 — Single-Host Shorthand** (1 machine running everything): set `DEPLOY_TARGET_HOST=<ip-or-dns>` (plus optional `DEPLOY_PRIVATE_IP`, `DEPLOY_PUBLIC_IP`, `DEPLOY_SSH_USER`, `DEPLOY_SSH_PORT`) and omit `*_NODES` arrays. The compiler automatically creates `node-1` with all enabled storage, compute, and auxiliary roles (`database.host` and `redis.host` default to `private_ip`, or `127.0.0.1` for loopback).
     ```ini
     DEPLOY_NAME=pg-staging-01
     DEPLOY_ENV=staging
     DEPLOY_MODE=auto
     DEPLOY_TARGET_HOST=203.0.113.10
     DEPLOY_SSH_USER=deploy
     DEPLOY_SSH_PORT=22
     DEPLOY_SSH_KEY_PATH=~/.ssh/id_ed25519
     AUTO_GENERATE_MISSING_SECRETS=true
     PG_MANAGE_VIA_SSH=true
     PGBOUNCER_ENABLED=true
     REDIS_ENABLED=true
     REDIS_TLS=true
     ADMIN_DOMAIN=admin.staging.example.com
     MERCHANT_DOMAIN=merchant.staging.example.com
     CHECKOUT_DOMAIN=pay.staging.example.com
     MERCHANT_SSL_MODE=certbot
     CHECKOUT_SSL_MODE=certbot
     CERTBOT_EMAIL=ops@example.com
     ```
   - **Option 2 — Multi-Host Distributed (`*_NODES`)**: omit `DEPLOY_TARGET_HOST` and assign each tier with `nodeId@sshHost:sshPort:privateIp:servicePort` (comma-separated for multiple nodes; wrap IPv6 literals in brackets `[2001:db8::1]`). Hosts sharing `(sshHost, sshPort)` are deduplicated cleanly, while per-tier `<TIER>_SSH_{USER,PORT,KEY_PATH}` / `<TIER>_SUDO_PASSWORD` override `DEPLOY_SSH_*` defaults only on hosts carrying that tier's role.
3. **Secrets & State Lifecycle**:
   - **Dev / Staging convenience**: set `AUTO_GENERATE_MISSING_SECRETS=true` and omit passwords/keys. `pgctl up` generates CSPRNG hex secrets on first run, encrypts them into `.pgctl-state/<DEPLOY_NAME>/secrets.age` (keyed by `secrets.agekey`), and reuses them on subsequent runs.
   - **Production strictness**: set `AUTO_GENERATE_MISSING_SECRETS=false` and supply high-entropy secrets directly in the `.env` file (or pre-seed `.pgctl-state/<DEPLOY_NAME>/secrets.age`).
4. **Validate Before Running**:
   ```bash
   pgctl --env deploy/deploy.env config validate
   pgctl --env deploy/deploy.env plan --probe
   ```

#### C. Complete `.env` Parameter Reference by Category

- **1. Identity, Execution & Rollout**:
  - `DEPLOY_NAME` (cluster identifier; keys `.pgctl-state/<name>/`), `DEPLOY_ENV` (`production` | `staging` | `development` | `test`), `DEPLOY_MODE` (`auto` | `fresh` | `update` | `rolling_update`)
  - `BUILD_STRATEGY` (`auto` | `local` | `remote` | `skip`), `DEPLOY_PARALLEL` (max concurrent SSH workers, default `8`), `ROLLING_BATCH_SIZE` (`1`), `KEEP_RELEASES` (`5`), `SSH_KNOWN_HOSTS_POLICY` (`strict` | `prompt` | `tofu`), `AUTO_GENERATE_MISSING_SECRETS` (`true` | `false`), `AGE_FILE`, `SYSTEMD_CREDENTIALS`, `BUN_VERSION`, `BUN_SHA256`
- **2. Fleet Topology & SSH Defaults**:
  - Global/Shorthand: `DEPLOY_TARGET_HOST` (`DEPLOY_TARGET_IP` alias), `DEPLOY_PRIVATE_IP`, `DEPLOY_PUBLIC_IP`, `DEPLOY_SSH_USER`, `DEPLOY_SSH_PORT`, `DEPLOY_SSH_KEY_PATH`, `DEPLOY_SUDO_PASSWORD`
  - Role Node Lists (`nodeId@sshHost:sshPort:privateIp:servicePort`): `CORE_NODES`, `ADMIN_NODES`, `MERCHANT_NODES`, `CHECKOUT_NODES`, `PG_PRIMARY_NODE`, `PG_REPLICA_NODES`, `REDIS_NODES`, `AUDIT_DB_NODE`, `LOG_DB_NODE`, `BACKUP_NODE`, `OBJECT_STORAGE_NODE`, `FAKE_RAILS_NODE`
  - Per-Tier SSH Overrides (`<TIER>` in `CORE`, `ADMIN`, `MERCHANT`, `CHECKOUT`, `DB`, `PG`, `REDIS`, `AUDIT_DB`, `LOG_DB`, `BACKUP`, `OBJECT_STORAGE`, `FAKE_RAILS`): `<TIER>_SSH_USER`, `<TIER>_SSH_PORT`, `<TIER>_SSH_KEY_PATH`, `<TIER>_SUDO_PASSWORD`
- **3. Resource Sizing & OS Tuning**:
  - `RESOURCE_PROFILE` (`auto` | `compact` | `balanced` | `performance`), `CORE_WORKERS`, `EDGE_WORKERS`, `CORE_DB_POOL_MAX`, `WORKER_DB_POOL_MAX`, `CGROUP_LIMITS`, `SYSCTL_TUNING`
- **4. Core Service, Sandbox & Crypto**:
  - `CORE_PORT` (`4000`), `CORE_REMOTE_DIR`, `BASE_CURRENCY` (`LYD`), `GATEWAY_TIMEZONE` (`Africa/Tripoli`), `STORAGE_SHARD_COUNT` (`16`), `READ_REPLICA_MAX_LAG_MS`, `IS_TEST_SERVER`
  - `KMS_MASTER_KEY`, `KMS_MASTER_KEY_HEX`, `KMS_MASTER_KEY_ID`, `KMS_KEYS_JSON`
  - `SESSION_SIGNING_V2_ENABLED`, `SESSION_SIGNING_KEY_ID`, `SESSION_SIGNING_ED25519_SEED`, `SESSION_REFRESH_TOKENS_ENABLED`, `SESSION_REFRESH_TTL_SECONDS`
  - `VAULT_V2_WRITE_ENABLED`, `VAULT_V2_ACTIVE_VERSIONS`, `VAULT_V2_BOUND_AAD_ENABLED`
  - `KYB_SCANNER_MODE` (`clamd` | `eicar`), `KYB_CLAMD_ADDRESS`, `KYB_RESCAN_DAYS`, `CLAMAV_MODE`, `CLAMAV_MAX_THREADS`, `CLAMAV_MIN_MEMORY_MB`
  - `SANDBOX_ENABLED`, `SANDBOX_CORE_PORT` (`4005`), `SANDBOX_DB_NAME`, `SANDBOX_NODE`, `SANDBOX_REMOTE_DIR`, `SANDBOX_AUTO_SYNC_ON_DEPLOY`
- **5. Edge Portals, Networking, Public TLS & Certbot**:
  - Domains & Network: `ADMIN_DOMAIN`, `MERCHANT_DOMAIN`, `CHECKOUT_DOMAIN`, `CORS_ORIGINS`, `LAN_ALLOWED_CIDRS`, `TRUSTED_PROXY_CIDRS`, `CORE_BACK_URLS`, `SANDBOX_CORE_BACK_URLS`
  - Ports & Edge UI Flags: `ADMIN_BACK_PORT` (`4101`), `ADMIN_NGINX_LAN_PORT` (`8443`), `ADMIN_SSL`, `ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_HELP_PANELS`, `ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST`; `MERCHANT_BACK_PORT` (`4102`), `MERCHANT_HTTP_PORT`, `MERCHANT_HTTPS_PORT`, `MERCHANT_LAN_PORT`, `MERCHANT_LAN_SSL`; `CHECKOUT_BACK_PORT` (`4103`), `CHECKOUT_HTTP_PORT`, `CHECKOUT_HTTPS_PORT`, `CHECKOUT_LAN_PORT`, `CHECKOUT_LAN_SSL`, `PAY_RATE_LIMIT_MAX`
  - TLS / PKI / Certbot: `MERCHANT_SSL_MODE` / `CHECKOUT_SSL_MODE` (`certbot` | `custom` | `self_signed`), `MERCHANT_SSL_CERT_PATH` / `MERCHANT_SSL_KEY_PATH`, `CHECKOUT_SSL_CERT_PATH` / `CHECKOUT_SSL_KEY_PATH`, `CERTBOT_AUTO_ISSUE`, `CERTBOT_EMAIL`, `CERTBOT_STAGING`, `CERTBOT_WEBROOT`, `TLS_PKI_DIR`, `ROTATE_MTLS_CERTS`, `MTLS_VALIDITY_DAYS`, `MTLS_RENEW_WITHIN_DAYS`
- **6. PostgreSQL 18, PgBouncer, Patroni, Audit & Log DBs**:
  - Core DB: `PG_MANAGE_VIA_SSH`, `PG_VERSION` (`18`), `DB_ENGINE`, `DB_NAME` / `PG_DB_NAME`, `DB_PORT`, `DB_USER` / `PG_DB_USER`, `PG_APP_USER`, `PG_WORKER_USER`, `PG_REPLICATION_USER`, `PG_DB_PASSWORD` / `DB_PASSWORD`, `PG_APP_PASSWORD`, `PG_WORKER_PASSWORD`, `PG_REPLICATION_PASSWORD`, `DATABASE_URL`, `LEADER_ELECTION_DATABASE_URL`, `PG_DATA_DIR`, `PG_RAM_GB`, `PG_IO_METHOD`, `PG_MAX_CONNECTIONS`, `PG_WORK_MEM_MB`, `PG_SYNCHRONOUS_COMMIT`, `PG_SYNC_STANDBYS`, `PG_REPLICA_REBUILD`, `PG_TLS_MODE`, `PG_CLIENT_CERT`
  - PgBouncer & Patroni: `PGBOUNCER_ENABLED`, `PGBOUNCER_PORT` (`6432`), `PGBOUNCER_DEFAULT_POOL_SIZE`, `PGBOUNCER_MAX_CLIENT_CONN`, `PGBOUNCER_MAX_PREPARED_STATEMENTS`, `PG_HA_MODE` (`none` | `patroni`), `PATRONI_SCOPE`, `PATRONI_NAMESPACE`, `PATRONI_RESTAPI_PORT`, `PATRONI_SUPERUSER`, `PATRONI_SUPERUSER_PASSWORD`, `PATRONI_RESTAPI_PASSWORD`
  - Audit & Log DBs: `AUDIT_DB_MANAGE_VIA_SSH`, `AUDIT_DB_NAME`, `AUDIT_DB_USER`, `AUDIT_DB_PASSWORD`, `PG_AUDIT_DATA_DIR`; `LOG_DB_MANAGE_VIA_SSH`, `LOG_DB_NAME`, `LOG_DB_USER`, `LOG_DB_PASSWORD`, `LOG_RETENTION_MONTHS`
- **7. Redis / Valkey**:
  - `REDIS_ENABLED`, `REDIS_MANAGE_VIA_SSH`, `REDIS_ENGINE` (`redis` | `valkey`), `REDIS_URL`, `REDIS_PORT` (`6379`), `REDIS_PASSWORD`, `REDIS_TLS`, `REDIS_ACL`, `REDIS_APPENDONLY`, `REDIS_MAXMEMORY`, `REDIS_HA_MODE` (`none` | `sentinel`), `REDIS_SENTINEL_PORT`, `REDIS_SENTINEL_QUORUM`, `REDIS_SENTINEL_HOSTS`
- **8. Object Vault & Backup Daemon**:
  - Object Storage: `OBJECT_STORAGE_ENABLED`, `OBJECT_STORAGE_MANAGE_VIA_SSH`, `OBJECT_STORAGE_DAEMON_PORT` (`4095`), `OBJECT_STORAGE_DAEMON_BIND_HOST`, `OBJECT_STORAGE_ROOT_DIR`, `OBJECT_STORAGE_KEK_KEYRING`, `OBJECT_STORAGE_ACTIVE_KEK_VERSION`, `OBJECT_STORAGE_ALLOW_INSECURE_HTTP`, `OBJECT_STORAGE_ALLOWED_CLIENT_CNS`, `OBJECT_STORAGE_TRASH_RETENTION_DAYS`, `OBJECT_STORAGE_GC_GRACE_HOURS`
  - Backup Daemon & S3/MinIO: `BACKUP_ENABLED`, `BACKUP_DAEMON_PORT` (`4090`), `BACKUP_ENGINE_MODE` (`pg-native` | `wal-g` | `barman`), `BACKUP_LOCAL_REPO_DIR`, `BACKUP_ENCRYPTION_KEY_HEX`, `BACKUP_COMPRESSION`, `BACKUP_ALLOW_INSECURE_HTTP`, `BACKUP_S3_MODE`, `BACKUP_PRIMARY_S3_ENDPOINT`, `BACKUP_PRIMARY_S3_BUCKET`, `BACKUP_PRIMARY_S3_ACCESS_KEY`, `BACKUP_PRIMARY_S3_SECRET_KEY`, `BACKUP_S3_ALLOW_INSECURE_HTTP`, `BACKUP_FULL_CRON`, `BACKUP_DELTA_CRON`, `BACKUP_DRILL_CRON`, `BACKUP_RETENTION_FULL_COUNT`, `BACKUP_RETENTION_WAL_DAYS`, `BACKUP_SCHEDULER_ENABLED`, `BACKUP_SECONDARY_SSH_TARGET`, `BACKUP_SCRATCH_PORT`, `BACKUP_SCRATCH_AUDIT_PORT`
- **9. Observability & Post-Deploy Watch**:
  - `OBSERVABILITY_ENABLED`, `OBSERVABILITY_HOST`, `PROMETHEUS_PORT` (`9090`), `ALERTMANAGER_PORT` (`9093`), `GRAFANA_PORT` (`3000`), `GRAFANA_ADMIN_USER`, `GRAFANA_ADMIN_PASSWORD`, `POSTGRES_EXPORTER_DATA_SOURCE`
  - `WATCH_ENABLED`, `WATCH_WINDOW_MINUTES`, `WATCH_MAX_ERROR_BPS`, `WATCH_MAX_P95_MS`, `WATCH_MAX_WORKER_ERRORS`, `WATCH_AUTO_ROLLBACK`
- **10. Bootstrap, Communication, Seeding & Non-Prod Dev Tiers**:
  - Admin & Communication: `ADMIN_BOOTSTRAP_EMAIL`, `ADMIN_BOOTSTRAP_PASSWORD`, `ADMIN_BOOTSTRAP_FULL_NAME`, `ADMIN_CREATE_DEV_USERS`, `COMMUNICATION_BOOTSTRAP_ENABLED`, `COMMUNICATION_EMAIL_ENABLED`, `SMTP_HOST`, `SMTP_PORT`, `SMTP_SECURITY`, `SMTP_USER`, `SMTP_PASSWORD`, `SMTP_FROM_EMAIL`, `SMTP_FROM_NAME`, `SMTP_ALLOW_INSECURE`, `COMMUNICATION_SMS_ENABLED`, `SMS_WEBHOOK_URL`, `SMS_WEBHOOK_SECRET`, `GOOGLE_AUTH_ENABLED`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `PLATFORM_ALERT_EMAIL`
  - Seeds & Non-Prod Tiers (refused in `production` without explicit opt-in where supported): `RUN_PRISMA_SEED`, `RUN_SYNTHETIC_HISTORY_SEED`, `SYNTHETIC_SEED_PROFILE`, `SYNTHETIC_SEED_KEY`, `SYNTHETIC_YEARS_SPAN`, `SEED_FAKE_RAILS_BLUEPRINTS`, `FAKE_RAILS_*`, `UAT_STUDIO_ENABLED`, `UAT_STUDIO_PORT`, `UAT_STUDIO_NGINX_PORT`, `UAT_STUDIO_DOMAIN`, `UAT_STUDIO_SSL`, `LOCAL_MAIL_SINK_ENABLED`, `LOCAL_MAIL_SINK_SMTP_PORT`, `LOCAL_MAIL_SINK_HTTP_PORT`

---

## 4. Smart Topology Discovery, Deduplication & Placement Auditor

### 4.1 Deduplication & Local Short-Circuit
1. Collect every role assignment from the compiled `PgctlConfig`:
   - Storage: `pg-primary`, `pg-replica`, `pgbouncer`, `redis`, `audit-db`, `log-db`, `clamav` (inferred automatically on every `core` host whenever `KYB_SCANNER_MODE="clamd"` and `KYB_CLAMD_ADDRESS=""`!), `object-storage`, `minio` (when `BACKUP_S3_MODE` resolves to managed), `backup`.
   - Compute: `core`, `core-sandbox`, `fake-rails`, `admin`, `merchant`, `checkout`.
   - Auxiliary: `observability`, `uat-studio`, `mail-sink`.
2. Group unique physical/virtual machines by canonical `(ssh_host, ssh_port)`.
   - Detect conflicting SSH users or keys on the same `(ssh_host, ssh_port)` and fail with `SSH_HOST_CREDENTIAL_CONFLICT`.
   - **Auto-Local Detection (`is_local_host`)**: Check if `ssh_host` is `127.0.0.1`, `::1`, `localhost`, or matches any local network interface IP via `getifaddrs` (unless `--force-ssh` is passed). Local targets execute via `LocalTransport` with zero SSH latency.
3. Classify topology automatically:
   - `1 host` -> `SingleHost`
   - `2 hosts` -> `SplitTwoHost` (e.g., Compute + Data)
   - `3 hosts` -> `ThreeTierProd` (e.g., Edge + Core + Data, or Compute + Data + Backup/Vault)
   - `>=4 hosts` -> `DistributedHa` (with replica/Patroni/Sentinel/multi-core flags)

### 4.2 Smart Placement & Anti-Pattern Auditor
Runs before preflight and emits structured `Blocking` (in `production`) or `Warning` (in `staging`/`test`) findings:

- **DB on Public Edge** (`PROD_DB_ON_PUBLIC_EDGE`): Blocks in `production` if `pg-primary` shares a host with `merchant` or `checkout` public vhosts.
- **Backup on Primary DB Disk** (`PROD_BACKUP_ON_PRIMARY_HOST`): Warns/blocks in `production` if `backup` is co-located on `pg-primary` without an off-site S3 or secondary SSH target.
- **Multi-Core Without Shared Vault** (`MULTI_NODE_SHARED_STORAGE_REQUIRED`): Blocks whenever `core_nodes > 1` or `backup` is on another host and `object-storage` is disabled.
- **Multi-Core Without PgBouncer** (`MULTI_CORE_PGBOUNCER_RECOMMENDED`): Warns when `core_nodes > 1` and `PGBOUNCER_ENABLED=false`.
- **Single-Host Loopback Binding Hygiene**: When all roles are on 1 host with `private_ip = 127.0.0.1`, automatically deduplicates `listen_addresses` (`127.0.0.1` instead of `127.0.0.1,127.0.0.1`), binds Redis once, and disables `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` on Live+Sandbox cores when sharing one vault.
- **Same-Cluster Audit/Log Detection (`shares_managed_primary`)**: Automatically detects when `audit-db` or `log-db` share `(host, port)` with `pg-primary` so their provisioners only create roles/DBs/schemas/triggers and **never** overwrite the primary's `postgresql.conf`, `pg_hba.conf`, or `archive_command`.

---

## 5. 4-Stage Preflight & Remote Hardware Telemetry Probe

Every run executes preflight before mutating a single remote byte (skippable only for P2/P3 with `--skip-preflight` + loud warning).

```mermaid
flowchart LR
    P0["P0: Control Host\n(.env, guards, tools, keys)"] --> P1["P1: SSH & Locks\n(host keys, sudo, flock)"]
    P1 --> P2["P2: Remote Telemetry\n(HW, OS, ports, data, clock)"]
    P2 --> P3["P3: Mesh & External\n(private L3, DNS, ACME, upstreams)"]
    P3 --> Alloc["ResourceAllocator\n& ModeResolver"]
```

### Stage P0 — Control-Host Validation (Zero Network)
- `.env` compile + full cross-field validation + PAN/weak-secret/production guards.
- Local tool availability based on `--build` (`cargo`, `bun`, `tar`, `zstd`, `strip`).
- Control-host free disk space (`>= 4 GiB` if compiling Rust locally, `>= 1 GiB` otherwise).
- SSH private key files exist and have permissions `<= 0600`.
- PKI directory permissions (`0700`) and certificate expiry audit if PKI already exists.

### Stage P1 — SSH Connectivity, Host-Key Enrollment & Fleet Locking (Parallel)
- Connects to all unique hosts concurrently (bounded by `--parallel`).
- **Host-Key Pinning (`KnownHosts`)**:
  - `strict` (default in `production`): requires host key already pinned; suggests `pgctl hosts enrol` or `--accept-new-host-keys`.
  - `prompt` (interactive non-prod): prints SHA-256 fingerprint and prompts `[y/N]` to pin.
  - `tofu` (or `--accept-new-host-keys`): pins *unseen* keys automatically, **always aborts hard on key mismatch**.
- Verifies `sudo` access (passwordless or stdin `sudo -S` using resolved sudo password—never argv).
- Acquires per-host exclusive lock `/var/lib/pgctl/lock` (`flock`) to prevent concurrent deployments from racing on the same machine.

### Stage P2 — Single-Shot Remote Telemetry Probe (`HostTelemetry`, Parallel)
Executes ONE compact POSIX/Bash probe script per host returning strict JSON (`HostTelemetry`):

```rust
pub struct HostTelemetry {
    pub host: String,
    pub os_id: String,               // "ubuntu", "debian", "arch", "garuda", ...
    pub os_version: String,
    pub pkg_manager: PkgManager,     // Apt | Pacman
    pub arch: CpuArch,               // X86_64 | Aarch64
    pub kernel_release: String,
    pub io_uring_supported: bool,    // kernel >= 5.6 && liburing or probe ok && not blocked by sysctl
    pub virtualization: String,      // "none", "kvm", "docker", "lxc", ...
    pub cpu_logical: u32,
    pub cpu_physical: u32,
    pub ram_total_mib: u64,
    pub ram_available_mib: u64,
    pub swap_total_mib: u64,
    pub disks: Vec<MountTelemetry>,  // mount, free_gib, total_gib, rotational (NVMe/SSD vs HDD)
    pub clock_unix_secs: i64,        // compared against control host for skew!
    pub ntp_synced: bool,
    pub sysctl: SysctlSnapshot,      // somaxconn, swappiness, file_max, nofile_hard
    pub tools: BTreeMap<String, bool>, // nft, ufw, nginx, psql, pg_createcluster, redis/valkey, certbot, tar, zstd, rsync, cargo, bun
    pub ports: Vec<PortBinding>,     // port, proto, pid, process, unit, cwd, classification
    pub systemd_units: BTreeMap<String, UnitState>, // active/inactive/failed/missing + ExecStart
    pub existing_data: ExistingDataProbe, // pg clusters + table counts, redis keys, vault files, fake-rails sqlite
    pub prev_deploy_state: Option<RemoteDeployState>, // /var/lib/pgctl/deploy-state.json
    pub nginx_config_ok: Option<bool>,
    pub public_certs: BTreeMap<String, CertProbe>, // domain -> exists, expires_in_days
}
```

**Port Ownership Classification** (ported & upgraded from legacy `preflight.ts`):
- `Free`: Port unbound.
- `PgctlManaged`: Bound by the expected `pg-*` / `postgresql` / `pgbouncer` / `redis` / `nginx` systemd unit.
- `UnmanagedSameRepo`: Bound by a manual dev process whose `/proc/<pid>/cwd` or cmdline belongs to this repo -> eligible for safe `SIGTERM` **only** when `--stop-unmanaged` is passed and zero other blockers exist.
- `ForeignConflict`: Bound by an unrelated process -> **hard preflight blocker** naming PID, command, and port.

**Hard Thresholds**:
- Disk free `< 2 GiB` on `/opt/pg` or data mounts -> **Blocker**; `< 10 GiB` -> Warning (higher thresholds when DB/Backup/Vault reside on host).
- Total RAM `< 1 GiB` (or `< 2 GiB` on DB/Core/ClamAV host) -> **Blocker**; `< 4 GiB` on combined DB+Core host -> Warning.
- Clock skew `> 300 s` on DB/Core/Backup/Vault host -> **Blocker**; `> 60 s` -> Warning.
- Architecture mismatch between local build host and remote target -> automatically switches `--build=auto` to `remote` (or warns/blocks if `--build=local` forced without cross-compiler).

### Stage P3 — Inter-Host Private Network Mesh & External Probes
- **Private Mesh Check** (multi-host only): Using lightweight TCP/ICMP probes from source hosts (e.g., edge -> core private IP, core -> DB/Redis/Vault/Backup private IP, replica -> primary), verifies L3 routing and detects cloud security-group drops before touching configs.
- **Public DNS & ACME Check**: When `SSL_MODE=certbot` and certificate is missing on the host, resolves the domain via DNS and verifies it points to the host's `public_ip` (warning/blocking before hitting Let's Encrypt rate limits).
- **Partial Deploy Dependency Check**: When `--only=admin` (or `merchant`/`checkout`), probes the live core pool to ensure upstreams are healthy before rolling edges.

---

## 6. Automatic Mode Detection Engine (`auto` / `fresh` / `update` / `scale-out` / `repair`)

Replace the binary global `fresh | update` flag with a **per-host and per-component mode resolver** (`pg-deploy-plan::mode::resolve_modes`):

### 6.1 Remote State Ledger (`/var/lib/pgctl/deploy-state.json`)
Each managed host stores a root-owned `0600` JSON ledger at `/var/lib/pgctl/deploy-state.json`:
```json
{
  "schema": 1,
  "deploy_name": "payment-gateway-prod",
  "last_plan_fingerprint": "sha256:...",
  "current_release": "20261203120000-113dabfd",
  "previous_release": "20261202180000-f755dce9",
  "bootstrapped_at_unix": 1764763200,
  "completed_stages": ["bootstrap", "storage:postgres", "storage:redis", "migrate", "services"],
  "in_progress_run_id": null,
  "service_releases": { "pg-core-back": "20261203120000-113dabfd" }
}
```

### 6.2 Auto-Detection Decision Matrix (`DEPLOY_MODE=auto`)

| Host / Component Observation (from `HostTelemetry`) | Resolved Mode | Behavior |
| :--- | :--- | :--- |
| No `deploy-state.json` AND required OS packages/users/units missing | **`Fresh`** | Full OS bootstrap, package install, user creation, sysctl, firewall, fresh storage init, migrations, base seed, service install & start. |
| `deploy-state.json` exists AND `in_progress_run_id != null` | **`Repair` (Resume)** | Resumes from the first incomplete/drifted stage safely using idempotent markers. |
| `deploy-state.json` exists, healthy services running, all targets initialized | **`Update`** | Skips OS bootstrap, converges changed configs only (reload vs restart), applies pending forward migrations, runs rolling `SO_REUSEPORT` handoffs, prunes old releases. |
| Fleet has existing `Update` hosts + 1 newly added host (e.g., new `core-3` or `pg-rep-2`) | **`ScaleOut` (Per-Host Hybrid)** | New host executes `Fresh` bootstrap (and `pg_basebackup -R` for new replica); existing hosts execute `Update` (refreshing SANs, `pg_hba.conf`, Nginx upstreams, firewall rules, and rolling configs). |
| Component newly enabled in `.env` on an already-bootstrapped host (e.g., enabling `OBSERVABILITY_ENABLED=true` or `SANDBOX_ENABLED=true`) | **Host=`Update`, Component=`Fresh`** | Host stays in `Update` mode; only the newly enabled component runs its `Fresh` initialization! |

### 6.3 Fresh-Storage Emptiness Guard & `--force-fresh`
Ported directly from legacy `deploy/lib/freshStorage.ts` and upgraded:
- Whenever `--fresh` is explicitly requested (or resolved for a storage tier) and `existing_data` shows non-empty Live/Sandbox/Audit/Log databases, Redis keys, Object Storage blobs, or Fake Rails SQLite:
  - **Without `--force-fresh`**: **Refuse and exit 3** with exact counts of what exists (preventing accidental data loss).
  - **With `--force-fresh`**:
    1. Refused in `DEPLOY_ENV=production` unless `--i-know-what-i-am-doing` is passed.
    2. Takes a mandatory encrypted safety backup of the Live database first (into `/var/lib/pgctl/pre-wipe-backups/` or via backup daemon).
    3. Cleanly drops & recreates Live/Sandbox/Audit/Log DBs (`DROP DATABASE ... WITH (FORCE)`), flushes Redis, wipes Object Storage vault directories and Fake Rails SQLite.
    4. **NEVER** deletes `/var/lib/pg-backup/repo` or any backup archive.

---

## 7. Hardware-Aware Resource Allocation & Optimization Engine

A flagship upgrade over both the old TS engine and v2 is a pure, deterministic **`ResourceAllocator`** (`pg-deploy-plan/src/resources.rs`) that turns live `HostTelemetry` + `Plan` into balanced per-host resource budgets so **every** topology—from a 4 GB single-box dev VPS to a 128 GB dedicated PostgreSQL 18 NVMe primary—runs fast and never OOMs.

### 7.1 Per-Host Co-Location Memory & CPU Partitioning

For each host `H` with `ram_total_mib` and `cpu_logical`:

1. **System Reserve**:
   - `os_reserve_mib = clamp((ram_total_mib * 15) / 100, 512, 4096)`
   - If managed `clamav` is placed on `H`: `clamav_mib = 1536` (hard warning if `ram_total_mib < 4096`).
   - `allocatable_ram_mib = ram_total_mib.saturating_sub(os_reserve_mib + clamav_mib)`.
   - `allocatable_cpus = max(1, cpu_logical)`.

2. **Role Weight Assignment** (only for roles actually present on host `H`):

   | Role on Host `H` | Memory Weight | CPU Weight (`systemd CPUWeight`) | Min Safe RAM |
   | :--- | ---: | ---: | ---: |
   | `pg-primary` / `pg-replica` | `45` | `300` | `512 MiB` |
   | `audit-db` / `log-db` (dedicated cluster only) | `12` each | `100` | `256 MiB` |
   | `core` (Live) | `22` | `250` | `384 MiB` |
   | `core-sandbox` | `10` | `100` | `256 MiB` |
   | `redis` | `14` | `120` | `128 MiB` |
   | `backup` | `8` | `80` | `256 MiB` |
   | `object-storage` | `8` | `100` | `192 MiB` |
   | `admin` / `merchant` / `checkout` edges | `5` each | `100` each | `128 MiB` each |
   | `pgbouncer` | `3` | `100` | `64 MiB` |
   | `nginx` | `4` | `120` | `64 MiB` |
   | `observability` (Prom/Grafana/AM) | `12` | `80` | `512 MiB` |
   | `fake-rails` / `uat-studio` | `4` each | `60` each | `128 MiB` each |

   Each role receives:
   $$\text{role\_ram\_mib} = \max\left(\text{min\_safe}, \left\lfloor \text{allocatable\_ram\_mib} \times \frac{w_{\text{role}}}{\sum_{r \in H} w_r} \right\rfloor\right)$$
   - On a **dedicated PostgreSQL host** (only `pg-primary` + `pgbouncer`), PostgreSQL automatically gets `45/48 ≈ 94%` of allocatable RAM (~80% of total machine RAM).
   - On a **single-host 8 GiB test server** carrying all roles, PostgreSQL gets ~2.2 GiB, Core Live ~1.1 GiB, Redis ~700 MiB, Sandbox ~500 MiB, Edges/Daemons ~250–400 MiB each—**zero OOMs**!
   - Any explicit `.env` override (`PG_RAM_GB`, `REDIS_MAXMEMORY`, `CORE_WORKERS`, etc.) takes precedence, while the validator warns/blocks if overrides exceed `105%` of detected host RAM!

### 7.2 Component-Specific Derived Optimizations

#### A. PostgreSQL 18 (`storage/postgres.rs` consuming `PostgresBudget`)
- `shared_buffers`: `clamp(pg_ram_mib * 25 / 100, 128 MiB, 16384 MiB)` (on dedicated DB hosts `>= 16 GiB`, capped cleanly at `16 GiB` unless overridden).
- `effective_cache_size`: `pg_ram_mib * 70 / 100`.
- `maintenance_work_mem`: `clamp(pg_ram_mib / 16, 64 MiB, 2048 MiB)`.
- `max_connections` (coordinated fleet-wide!):
  - Without PgBouncer: `max(120, total_core_sqlx_conns + sandbox_conns + 40)`.
  - With PgBouncer: `max(120, pgbouncer_total_server_pools + 40)` (reserving `20+` connections for superuser, replication, backup, and migrations).
- `work_mem`: `clamp((pg_ram_mib - shared_buffers_mib) / (max_connections * 3), 4 MiB, 64 MiB)`.
- **PG 18 Storage-Class I/O Tuning** (from `HostTelemetry.disks`):
  - **NVMe / SSD (`rotational == false`)**: `random_page_cost = 1.1`, `effective_io_concurrency = 200`, `io_method = "io_uring"` if `telemetry.io_uring_supported` else `"worker"`.
  - **HDD (`rotational == true`)**: `random_page_cost = 4.0`, `effective_io_concurrency = 4`, `io_method = "worker"`.
- **Parallelism**:
  - `max_worker_processes = clamp(pg_cpus * 2, 4, 32)`
  - `max_parallel_workers = clamp(pg_cpus, 2, 16)`
  - `max_parallel_workers_per_gather = clamp(pg_cpus / 2, 1, 4)`
- **WAL & Checkpoints**:
  - `wal_level = replica`, `wal_compression = zstd`, `checkpoint_completion_target = 0.9`
  - `max_wal_size`: `clamp(data_disk_free_gib / 10, 2 GiB, 32 GiB)`, `min_wal_size = max_wal_size / 4`
  - `max_slot_wal_keep_size`: `clamp(data_disk_free_gib / 3, 4 GiB, 128 GiB)` (prevents a dead replica from filling the primary disk!).

#### B. PgBouncer (`storage/pgbouncer.rs`, Enforcing Invariant `S-DB-11`)
- `pgw_session` pool size: `max(8, 2 * core_nodes + 4)`.
- `pgw_sandbox_session` pool size (if sandbox enabled): `max(4, 2 * sandbox_nodes + 2)`.
- `default_pool_size` (app transaction pool): computed so `default_pool_size + reserve_pool_size + session_pools + sandbox_pools <= pg_max_connections - 20` (mathematically impossible to exhaust PostgreSQL `max_connections`).
- `max_client_conn`: `max(200, default_pool_size * 20)` (capped by `LimitNOFILE`).
- Systemd drop-in: **`KillSignal=SIGINT`**, **`TimeoutStopSec=15s`** (eliminates the PgBouncer ≥1.23 90-second SIGTERM hang proven in legacy `converge.ts`).

#### C. Redis / Valkey (`storage/redis.rs`)
- `maxmemory`: `explicit REDIS_MAXMEMORY` if set and within host RAM, else `clamp(redis_ram_mib * 80 / 100, 128 MiB, 16384 MiB)`.
- `maxmemory-policy volatile-ttl` (never evicts non-TTL session revocation keys).
- `appendonly yes`, `appendfsync everysec`.
- `io-threads`: `clamp(redis_cpus / 2, 1, 4)` when `redis_cpus >= 4`.

#### D. Rust Application Services (`core-rs`, Edges, Daemons)
- **Worker Threads**:
  - `core-rs`: `NTEX_WORKERS = clamp(core_cpu_share, 2, 32)` (Sandbox core capped at `clamp(sandbox_cpu_share, 1, 4)`).
  - Edges (`admin-edge`, `merchant-edge`, `checkout-edge`): `NTEX_WORKERS = clamp(edge_cpu_share, 1, 8)`.
  - Daemons (`backup-daemon-rs`, `object-storage-daemon-rs`, `fake-rails-rs`): `NTEX_WORKERS = clamp(daemon_cpu_share, 1, 4)`.
- **SQLx Connection Pool Sizing**:
  - Live `core-rs` app pool `DATABASE_MAX_CONNECTIONS`: `clamp(pg_effective_budget / core_nodes, 8, 64)`.
  - Worker pool `WORKER_DATABASE_MAX_CONNECTIONS`: `clamp(core_cpu_share, 4, 16)`.
  - Sandbox `core-rs` pool: `clamp(8, 4, 16)`.
- **Systemd Cgroup v2 Isolation** (in `pg-deploy-plan/src/systemd.rs`):
  - Every service unit emits `MemoryHigh=<85% of role_ram_mib>M`, `MemoryMax=<115% of role_ram_mib>M`, `CPUWeight=<role_cpu_weight>`, `TasksMax=4096`, `LimitNOFILE=1048576`.
  - Prevents a heavy report export, synthetic seed, or backup compression burst from triggering the Linux OOM killer against PostgreSQL or Live Core.

#### E. OS Kernel Tuning (`/etc/sysctl.d/90-pgctl.conf`)
Converged idempotently during bootstrap/update (skipped gracefully inside unprivileged containers where `/proc/sys` is read-only):
- `net.core.somaxconn = 8192`
- `net.ipv4.tcp_max_syn_backlog = 8192`
- `net.ipv4.tcp_tw_reuse = 1`
- `net.ipv4.tcp_keepalive_time = 60`, `tcp_keepalive_intvl = 10`, `tcp_keepalive_probes = 6`
- `fs.file-max = 2097152`
- `vm.swappiness = 10` (or `1` on dedicated DB hosts)
- `vm.dirty_background_ratio = 5`, `vm.dirty_ratio = 15` (on DB hosts to smooth checkpoint I/O spikes)

### 7.3 Resource Plan Visibility
`pgctl plan --env deploy.env --probe` (and `pgctl up` before applying) prints a crisp summary table per host:
```text
Host: db-core-1 (10.10.0.10) — 8 vCPU · 16.0 GiB RAM · NVMe (180 GiB free) · Ubuntu 24.04 · io_uring=yes
Mode: FRESH (virgin host) · Topology: SingleHost
  PostgreSQL 18 : budget 5.2 GiB | shared_buffers=1331MB | effective_cache=3640MB | work_mem=8MB | max_conn=200 | io=io_uring
  PgBouncer     : budget 350 MiB | default_pool=40 | reserve=10 | pgw_session=8 | max_client=800
  Redis/Valkey  : budget 1.6 GiB | maxmemory=1280mb | policy=volatile-ttl | tls=on
  pg-core-back  : budget 2.5 GiB | workers=4 | sqlx_pool=24 | cgroup MemoryHigh=2176M MemoryMax=2944M
  pg-edges (x3) : budget 580 MiB ea | workers=2 ea
```

---

## 8. Unified Build, Packaging & Streaming Artifact Transfer

### 8.1 Smart Incremental Build Engine (`pgctl/src/build/`)
1. **Architecture & Build-Strategy Resolution (`--build=auto`)**:
   - Compares local control host `(os, arch)` against every target host's `HostTelemetry.arch`.
   - Same arch (the 99% case: Linux x86_64 -> Linux x86_64) -> `LocalBuild` (zero Rust/Bun toolchain required on production servers!).
   - Different arch (e.g., macOS arm64 laptop -> Linux x86_64 server):
     - If `cargo-zigbuild` or `cross` is installed and `BUILD_CROSS_TARGET` is set -> cross-compiles locally.
     - Otherwise automatically falls back to `RemoteBuild` on one designated build host (producing the exact same release tarball, then distributing to peers)—and fixes the broken `deploy_remote.rs:532` path permanently!
2. **Content-Addressed Rust Build Cache**:
   - Computes workspace source hash (`backend-rs/Cargo.lock`, `crates/`, `bins/`, `db/`). Skips `cargo build --release` when matching binaries already exist in `.pgctl-state/cache/rust-<hash>/` unless `--rebuild` is passed.
   - Builds **only** the binaries needed by the topology (always `core-rs`, `pgctl`, `wal-fetch`, plus enabled edges/daemons) and strips them (`--strip-all` or `CARGO_PROFILE_RELEASE_STRIP=symbols`).
3. **Parallel Content-Addressed Frontend & UAT Studio Builder** (ported from legacy `frontendBuild.ts`):
   - Runs `bun run build` in parallel across enabled portals (`admin-front`, `merchant-front`, `checkout-front`, optional `fake-rails-front`, optional `uat-studio`) **asynchronously in the background** while PKI and Storage Provisioning execute!
   - Computes SHA-256 fingerprint over portal source + `packages/ui` + `VITE_*` build env; skips rebuild on cache hit (`.pg-build-stamp`).
   - Awaits all SPA builds **before** running database migrations or touching live services so a frontend compilation error never leaves a half-upgraded stack.

### 8.2 Unified Release Archive & Schema Compatibility (`release/build.rs`)
Extend `pg-release-<id>.tar.zst` to be the single immutable artifact for **all** hosts:

```text
pg-release-<YYYYMMDDHHMMSS>-<gitsha>.tar.zst
├── bin/                         # stripped Rust binaries (0755)
│   ├── core-rs, admin-edge, merchant-edge, checkout-edge
│   ├── fake-rails-rs, backup-daemon-rs, object-storage-daemon-rs
│   ├── pgctl, wal-fetch
├── share/db/                    # Prisma-compatible SQL migrations + audit/log DDL + SQL allowlists
├── portals/                     # built SPA bundles (only enabled portals)
│   ├── admin/dist/
│   ├── merchant/dist/
│   ├── checkout/dist/
│   └── fake-rails/dist/
├── uat-studio/                  # optional (only when UAT_STUDIO_ENABLED=true)
├── rendered/
│   ├── plan.json
│   ├── resource-plan.json
│   ├── route-table.json
│   ├── workers.json
│   └── units/                   # systemd units + @next templates + drop-ins
├── sbom.json
└── manifest.json                # NOW POPULATES real schema_min & schema_max!
```

- **Real `schema_min` / `schema_max` population**: `release/build.rs` scans `backend-rs/db/migrations/` (and an optional `backend-rs/db/compat.json` override for breaking contract migrations) to compute the exact numeric `schema_max` (highest migration sequence number) and `schema_min` (N-1 compatible floor). This immediately activates the schema guard in `preflight` and `rollback`!
- **Portal `runtime-config.js` Renderer (`pg-deploy-plan/src/portal.rs`)**:
  - Generates `runtime-config.js` (`window.__PG_RUNTIME_CONFIG__ = Object.freeze({...});`) per portal directly from `PgctlConfig` (`showChecklists`, `showSnapshotExportChecklist`, `showHelpPanels`, `academyCertificateVerifyUrl`, `sandboxEnabled`, `fakeRailsBrowserBaseUrl`), written into each portal's `/var/www/pg-<portal>/releases/<id>/dist/runtime-config.js` on every deploy so flags update without rebuilding Vite!
  - Aligns portal deployment paths 100% with `nginx.rs` (`/var/www/pg-<portal>/current/<portal>-front/dist`).

### 8.3 Eliminating the 64 MiB SSH Upload Limit (`ssh/mod.rs` & `ssh/russh_client.rs`)
Replace the single-buffer 64 MiB upload cap (`ssh/mod.rs:346`) with **streamed chunked transfer + remote dedup**:
1. Compute local archive SHA-256.
2. Check if `/opt/pg/releases/<id>/.manifest.sha256` already matches on the target host -> **skip upload entirely** (instant idempotent re-run!).
3. Stream the archive in 1 MiB chunks directly over an SSH exec channel (`umask 077; cat > <tmp> && sha256sum <tmp>`) with progress reporting and post-transfer SHA-256 verification.
4. Supports archives of **any size** (binaries + 4 SPAs + UAT Studio = 80–150 MiB) with constant ~2 MiB memory footprint on `pgctl`!

---

## 9. The 16-Stage DAG Deployment Pipeline (`pgctl up`)

```mermaid
flowchart TD
    S1["1. Load & Compile .env\n(IR + Secrets + Validate)"] --> S2["2. Preflight & Telemetry\n(P0-P3 + Host Facts)"]
    S2 --> S3["3. Mode & Resource Plan\n(Auto Mode + HW Budgets)"]
    S3 --> S4["4a. Background Builds\n(Rust + Parallel SPAs + UAT)"]
    S3 --> S5["5. Internal PKI v2\n(Auto Init/Issue/Renew/CRL)"]
    S5 --> S6["6. Host Bootstrap & Sysctl\n(Fresh/ScaleOut OS + Users)"]
    S6 --> S7["7. Storage & Daemons Provision\n(PG18/Patroni, PgBouncer, Redis,\nAudit/Log, ClamAV, Vault, MinIO, Backup)"]
    S4 --> S8["8. Release Package & Upload\n(Tarball + Streaming Transfer)"]
    S7 --> S8
    S8 --> S9["9. Pre-Migrate Backup & Migrations\n(Live + Sandbox + Audit + Log)"]
    S9 --> S10["10. Service Config & Units\n(config.env + LoadCredential + Units)"]
    S10 --> S11["11. Rolling Compute Rollout\n(Core -> Sandbox -> FakeRails -> Edges\nvia Remote SO_REUSEPORT Handoff)"]
    S11 --> S12["12. Portals, Nginx & Auto-Certbot\n(dist + runtime-config.js + TLS)"]
    S12 --> S13["13. Bootstrap & Seeding\n(Base, Admin, Comms, FakeRails,\nSynthetic, Sandbox Sync)"]
    S13 --> S14["14. Observability & Firewall\n(Prom/Grafana + nftables 60s Guard)"]
    S14 --> S15["15. Cross-Host Verification\n(pgctl verify Full Matrix)"]
    S15 --> S16["16. Watch Window, Prune & Summary\n(Live /metrics + Auto-Rollback + GC)"]
```

### Detailed Stage Specifications

1. **Stage 1 — Compile `.env` & Validate**: Loads `.env`, runs shorthand expansion, validates all fields/guards, writes `.pgctl-state/<name>/{pgctl.generated.toml,secrets.age}`. Prints topology summary.
2. **Stage 2 — 4-Stage Preflight & `HostTelemetry`**: Runs P0–P3 across all unique hosts in parallel. If `--stop-unmanaged`, cleans repo-owned orphan listeners. Aborts cleanly on blockers.
3. **Stage 3 — Mode Resolution & Resource Allocation**: Computes per-host/per-tier `DeployMode` (`Fresh`/`Update`/`ScaleOut`/`Repair`) and `HostResourceBudget`. Prints the execution & resource plan; prompts confirmation in interactive mode if destructive (`--force-fresh` or `production` major change) unless `--yes`.
4. **Stage 4 — Background Parallel Builds**: Kicks off Rust build (if `LocalBuild`) and parallel SHA-256 cached SPA/UAT builds asynchronously while Stages 5–7 run!
5. **Stage 5 — Automated PKI v2 Lifecycle**:
   - Auto-initializes Root + Intermediate CA in `[tls].pki_dir` (default `.pgctl-state/<name>/pki`, mode `0700`) if missing.
   - Auto-issues all topology server & client leaves (`core-back` multi-SAN, `postgres-<host>`, `pgbouncer-<host>`, `redis-<host>`, `backup-daemon`, `object-storage-daemon`, `fake-rails`, edge clients, storage clients, `wal-archive-client`).
   - Auto-renews leaves inside `MTLS_RENEW_WITHIN_DAYS` and auto-reissues on SAN drift.
   - Runs `pki verify` fail-closed before leaving Stage 5.
6. **Stage 6 — Host OS Bootstrap, Service Users & Kernel Tuning** (Parallel per host):
   - Runs on `Fresh` / `ScaleOut` hosts (and `Update` if `--enforce-sysctl` or missing packages/users).
   - Installs distro-aware base packages (`apt` or `pacman`: `curl`, `tar`, `zstd`, `rsync`, `nftables`, `ca-certificates`, `nginx` on edge hosts, `certbot` if ACME enabled, `chrony`/`systemd-timesyncd`). Does **not** install Node/PM2/Bun on Rust-only servers (Bun only on hosts running `uat-studio`).
   - Creates **all** required dedicated unprivileged Unix accounts & directories (`/opt/pg/releases`, `/opt/pg/services`, `/etc/pg/<svc>`, `/etc/pg/credentials/<svc>`, `/var/lib/pg-<svc>`, `/var/lib/pgctl`): `pgcore`, `pgadmin`, `pgmerchant`, `pgcheckout`, `pgfakerails`, `pgbackup`, `pgobjstore`, `pguat`.
   - Converges `/etc/sysctl.d/90-pgctl.conf`.
7. **Stage 7 — Ordered Storage & Infrastructure Provisioning (`--target all` NOW EXECUTABLE!)**:
   - Enforces the fresh-storage emptiness guard (and `--force-fresh` pre-wipe safety backup + wipe if requested).
   - **Critical Fix**: Wires `credential_upload` directly into every storage target so PKI server/client leaves (`server.crt`, `server.key`, `ca-chain.crt`, `crl.pem`, `wal-archive-client.crt/.key`) are uploaded with proper ownership (`postgres:postgres`, `redis:redis`, etc., mode `0400`) **before** `verify-tls-material`!
   - Converges in strict dependency order, passing each host's computed `HostResourceBudget`:
     1. `postgres` (or `patroni` + `etcd` when `PG_HA_MODE=patroni`) — primary + streaming replicas (`pg_basebackup -R -S`) + owner/app/**worker**/replication roles + journal-partition cron + zero-disruption `pg_conf_load_time()` / `pending_restart` reload-vs-restart logic.
     2. `pgbouncer` — transaction + `pgw_session` + sandbox aliases + `KillSignal=SIGINT` drop-in + 45 s login verification loop.
     3. `redis` — Valkey/Redis TLS + ACL users (`core`, `worker`, `backup`) + `volatile-ttl` + AOF + optional Sentinel + Arch symlink detection + `CONFIG SET save ""` before restart (legacy `ufw allow` removed!).
     4. `audit-log` — dedicated or shared-cluster audit (append-only hash chain) + monthly-partitioned log DB + retention cron.
     5. `clamav` — auto-inferred on every `core` host when `KYB_SCANNER_MODE=clamd` and `KYB_CLAMD_ADDRESS=""`.
     6. `object-storage` — `pgobjstore` vault dirs (`hot/cold/quarantine/tmp/.trash`) + `LoadCredential` KEK & mTLS certs.
     7. `minio` — managed S3 store when `BACKUP_S3_MODE` resolves to managed + SigV4 bucket creation.
     8. `backup-daemon` — `pg-native` / `wal-g` / `barman` + `wal-archive-client` wiring + `WAL_FETCH_BIN=/opt/pg/current/bin/backup-daemon-rs`.
8. **Stage 8 — Await Builds, Package Immutable Release & Stream to Hosts**:
   - Awaits all Stage 4 background builds (failing fast before any DB migration if any build failed!).
   - Builds deterministic `pg-release-<id>.tar.zst` (including `schema_min`/`schema_max`, binaries, `share/db`, enabled portals, optional UAT Studio, rendered units, SBOM, `.sha256`, optional `.minisig`).
   - Streams archive to all compute/daemon hosts in parallel via chunked SSH transfer (deduped by SHA-256), unpacks atomically into `/opt/pg/releases/<id>/`, and records manifest checksum.
9. **Stage 9 — Pre-Migration Safety Backup & Native `core-rs` Migrations**:
   - Inspects live schema version vs release `schema_min`/`schema_max`.
   - If pending migrations exist on an `Update` deploy and `backup-daemon` is reachable: triggers an encrypted `pre-migration` backup (`POST /v1/backups/trigger` with `Idempotency-Key`) and waits for completion.
   - Runs `core-rs migrate deploy` on the first core host using **ephemeral `0600` owner credentials** (removed in `trap`) against the **session-safe owner URL** (`pgw_session` or direct primary):
     - Live database (`DATABASE_URL`)
     - Sandbox database (`SANDBOX_DATABASE_URL`, with plane stamp `SANDBOX` verified)
     - Audit database (`core-rs migrate audit deploy`, when enabled)
     - Log database (`core-rs migrate log deploy`, when enabled)
10. **Stage 10 — Per-Service `config.env`, `LoadCredential=` & Hardened Systemd Units**:
    - Calls the new pure **`pg-deploy-plan::service_env::render_service_env(&config, &plan, &budgets, &service, TargetMode::Remote)`** to render `/etc/pg/<service>/config.env` (`0600`, service-user-owned, **zero secrets** — only non-secret config, private IPs, `CLUSTER_CORE_NODE_COUNT`, `NTEX_WORKERS`, `DATABASE_MAX_CONNECTIONS`, `COMMUNICATION_*`, `OBJECT_STORAGE_DAEMON_URL`, `BACKUP_DAEMON_URL`, `SANDBOX_CORE_BACK_URLS`, `WAL_FETCH_BIN`, etc.).
    - Uploads all required secret & PKI credentials via `credential_upload` to `/etc/pg/credentials/<service>/` (`0400`, root-owned) mapped to systemd `LoadCredential=`.
    - Uploads hardened systemd units (including cgroup v2 `MemoryHigh`/`MemoryMax`/`CPUWeight`, `EnvironmentFile=/etc/pg/<service>/config.env`, `EnvironmentFile=-/etc/pg/<service>/current.env`, `@next` template + `SO_REUSEPORT` drop-in for stateless services) and runs `systemctl daemon-reload` only on change.
11. **Stage 11 — Dependency-Ordered Rolling Compute Rollout**:
    - Tier order: `object-storage-daemon` -> `backup-daemon` -> `core` (Live) -> `core-sandbox` -> `fake-rails` -> `admin` -> `merchant` -> `checkout` -> `uat-studio` / `mail-sink`.
    - Within each tier, groups nodes into rolling batches of `ROLLING_BATCH_SIZE`.
    - **Stateless services (`core`, `core-sandbox`, `admin`, `merchant`, `checkout`)**:
      - On `Fresh` (unit inactive): atomically points `/opt/pg/services/<svc>/current -> /opt/pg/releases/<id>`, writes `current.env` (`APP_RELEASE`, `APP_COMMIT`), starts unit, probes readiness & release identity.
      - On `Update` (unit active): executes **Remote `SO_REUSEPORT` Zero-Downtime Handoff** over `Transport` (Section 10.1) — zero dropped requests!
    - **Stateful services (`object-storage-daemon`, `backup-daemon`, `fake-rails`)**:
      - Atomically switches `current`, writes `current.env`, restarts cleanly, verifies two consecutive `is-active` checks 1 s apart + mTLS/HTTP health probe.
    - Stops immediately before the next batch if any node in the current batch fails health or release-identity verification.
12. **Stage 12 — Portals, `runtime-config.js`, Nginx & Automated Certbot**:
    - Extracts built portal bundles into `/var/www/pg-<portal>/releases/<id>/<portal>-front/dist`, writes rendered `runtime-config.js` into each `dist/`, atomically switches `/var/www/pg-<portal>/current`.
    - **Automated Certbot Bootstrap**: If `SSL_MODE=certbot`, `CERTBOT_AUTO_ISSUE=true`, and `/etc/letsencrypt/live/<domain>/fullchain.pem` does not exist yet:
      1. Installs a temporary ACME HTTP-01 webroot Nginx vhost on port 80, reloads Nginx.
      2. Runs `certbot certonly --webroot -w /var/www/certbot --non-interactive --agree-tos --email <CERTBOT_EMAIL> -d <domains>` (honoring `--staging` if `CERTBOT_STAGING=true`).
      3. Replaces with the full hardened TLS 1.2/1.3 Nginx vhost!
    - Renders all enabled Nginx vhosts (`admin-lan`, `merchant-public`, `merchant-lan`, `checkout-public`, `checkout-lan`, `fake-rails`, optional `uat-studio`), tests with `nginx -t`, reloads Nginx, and installs `pg-certbot-renew.{service,timer}`.
13. **Stage 13 — Idempotent Data Bootstrapping & Seeding**:
    - Runs on the first core host via ephemeral owner credentials:
      - `core-rs seed base` (always idempotent on `Fresh`, or when `RUN_BASE_SEED=true`).
      - `core-rs comms bootstrap` (when `COMMUNICATION_BOOTSTRAP_ENABLED=true`, first-run non-destructive).
      - `core-rs admin create` (idempotent when `ADMIN_BOOTSTRAP_EMAIL` + `ADMIN_BOOTSTRAP_PASSWORD` are configured and no admin with that email exists yet; optional `core-rs admin dev-users` in non-prod when `ADMIN_CREATE_DEV_USERS=true`).
      - `core-rs seed fake-rails` (when `FAKE_RAILS_ENABLED=true && SEED_FAKE_RAILS_BLUEPRINTS=true`).
      - `core-rs seed synthetic` (non-prod only, when `RUN_SYNTHETIC_HISTORY_SEED=true`).
      - `pgctl sandbox sync --execute` (when `SANDBOX_ENABLED=true && SANDBOX_AUTO_SYNC_ON_DEPLOY=true`).
14. **Stage 14 — Observability Stack & Zero-Trust `nftables` Firewall**:
    - If `OBSERVABILITY_ENABLED=true`: provisions Prometheus, Alertmanager, Grafana (with `LoadCredential` admin password), `node_exporter` on every host, `postgres_exporter` on primary, and `redis_exporter` if enabled.
    - Applies `table inet pgctl` nftables ruleset across all hosts using the **60 s `systemd-run` auto-revert lockout guard** (upgraded `firewall.rs` now includes observability ports, merchant/checkout LAN ports, dynamic `http_port`, and UAT/mail-sink ports in test mode), reconnects to confirm SSH, cancels revert timer, and runs `firewall verify`.
15. **Stage 15 — Full Cross-Host Verification (`pgctl verify`)**:
    - Executes the complete end-to-end fleet verification matrix (Section 10.2). Any failure exits `3` (or triggers rollback prompt/action).
16. **Stage 16 — Live Watch Window, Release Pruning & Audit Summary**:
    - If `--watch` enabled (default in production `Update` deploys): runs the live post-deploy watch loop (Section 10.3). If SLO breaches and `WATCH_AUTO_ROLLBACK=true`, **automatically executes remote rollback** of changed compute services!
    - Prunes old releases in `/opt/pg/releases/` and `/var/www/pg-*/releases/` keeping the most recent `KEEP_RELEASES` (never deleting `current` or `previous`).
    - Updates `/var/lib/pgctl/deploy-state.json` (clearing `in_progress_run_id`) and local `ReleaseState`.
    - Prints the **Deployment Audit Summary**: release ID, git SHA, topology, per-host mode & status, portal URLs, certificate expiry table, per-stage wall-clock timings, and top 5 slowest remote commands!

---

## 10. Remote Zero-Downtime Handoff, Verification, Watch & Auto-Rollback

### 10.1 Transport-Backed Remote `SO_REUSEPORT` Handoff (`release/handoff.rs`)
Currently `handoff.rs` only runs locally via `SystemRunner` + loopback `HttpProber`. Upgrade cleanly:
- Implement `RemoteTransportRunner<'a, T: Transport>` for the existing `handoff::Runner` trait.
- Implement `RemoteHttpProber<'a, T: Transport>` that probes `http://127.0.0.1:<port+40001>/health` (or mTLS readiness endpoint) **from inside the target host** over the existing SSH session, verifying HTTP 200 + `release == expected_release_id` + `status == "ok"`.
- Sequence per service on each remote host:
  1. Point `/opt/pg/services/<svc>/next -> /opt/pg/releases/<new_id>` and write `/etc/pg/<svc>/next.env`.
  2. `systemctl start <svc>@next.service` (binds same port via `SO_REUSEPORT`).
  3. Poll `@next` readiness probe (up to 30 s) and assert `release == new_id` & `msg == "OK"`. If it fails -> `systemctl stop <svc>@next.service` and **abort before switching `current`**!
  4. Atomically flip `/opt/pg/services/<svc>/current -> /opt/pg/releases/<new_id>` and write `/etc/pg/<svc>/current.env`.
  5. Reload/restart main unit while `@next` continues serving all traffic seamlessly; verify main unit readiness.
  6. Gracefully drain & stop `<svc>@next.service` (`SIGTERM`, `TimeoutStopSec=15`).
  7. Verify `systemctl is-active <svc>` and release identity.

### 10.2 Full Cross-Host Fleet Verifier (`pgctl verify`)
Wire the currently dead `pg-deploy-plan::verify::verification_checks(&plan)` into a real async cross-host executor (`pgctl/src/commands_verify.rs`) covering **every** check from legacy `healthVerifier.ts` plus Rust v2 checks:

1. **Core Live & Sandbox mTLS Health**: `GET https://<private_ip>:<port>/health` — asserts TLS 1.3, `status == "ok"` (rejects `DEGRADED`!), `release == expected`, `implementation == "rust"`, queue healthy, and non-null `leader` for multi-node deployments.
2. **Edge Backend Health**: `GET http://<private_ip>:<port>/health` on every admin/merchant/checkout node.
3. **Cross-Host Edge-to-Core mTLS Channel Handshake**: From **each edge host**, runs an mTLS probe using that edge's own `LoadCredential` client cert against every core's `/internal/{admin,merchant,checkout}/health` — proves real network routing, CA trust, SAN pinning, and CN-to-channel authorization!
4. **Public & LAN Nginx Vhosts + Portals**: Proves HTTPS/HTTP response, TLS cert validity & expiry (`> 14 days`), security headers, and `GET /runtime-config.js` returns `200` with expected flags.
5. **PostgreSQL 18 Primary & Replicas**: `pg_isready`, `SELECT 1`, `SHOW ssl` (`on`), `pg_stat_replication` streaming status & replica lag (`< threshold`), schema version inside `[schema_min, schema_max]`.
6. **PgBouncer**: Authenticated `SELECT 1` through **both** the transaction pool and `pgw_session` (and `pgw_sandbox`/`pgw_sandbox_session` when enabled).
7. **Redis / Valkey**: TLS `PING` using `core` ACL user & `redis-client` cert; verify `maxmemory-policy = volatile-ttl`.
8. **Audit & Log Databases**: Authenticated `SELECT 1` + verify `audit_records` immutability trigger exists + `log` current month partition exists.
9. **Object Storage Vault**: Systemd active + mTLS `GET /v1/health` from every core host and backup host.
10. **Backup Daemon**: Systemd active + mTLS `GET /health` + `GET /v1/overview` (WAL archive healthy, scheduler active).
11. **Fake Rails & UAT Studio** (when enabled): Backend `/health`, portal vhost, and UAT `/api/health`.
12. **Firewall & Systemd Hygiene**: `nft list table inet pgctl` matches rendered ruleset on every host; zero services in restart-loop (`NRestarts` delta == 0).

Writes a redacted JSON report to `.pgctl-state/<name>/verify-<timestamp>.json`.

### 10.3 Live Watch Window & Real Automatic Rollback (`watch.rs` + `commands_release.rs`)
- Upgrade `pgctl watch` to support **live mode** (`--live`, default during `pgctl up --watch`) alongside offline `--samples <json>`:
  - Polls every core & edge host's loopback `/metrics` endpoint (`METRICS_BIND`) every 15 s for `WATCH_WINDOW_MINUTES` (default 10 min).
  - Computes real rolling `error_bps` (5xx / total), `p95_ms`, and `worker_errors` delta.
  - Feeds samples into the existing pure `watch::evaluate()` state machine.
- **Real Remote `pgctl rollback`**:
  - Queries live PostgreSQL schema version automatically (no manual `--current-schema` needed!).
  - Verifies target release exists on disk on every host and `target.schema_max >= live_schema_version` (refuses with clear PITR restore instructions if incompatible).
  - Re-renders `/etc/pg/<svc>/config.env` and Nginx configs from `/opt/pg/releases/<target>/rendered/`, flips symlinks, executes remote `SO_REUSEPORT` zero-downtime handoffs in reverse tier order (edges -> core), runs `pgctl verify`, and updates remote & local release states.
  - Invoked automatically when `watch` returns `WatchDecision::Rollback` and `WATCH_AUTO_ROLLBACK=true`!

---

## 11. Runtime Companion Fixes (Closing Production Blockers)

`DEPLOYMENT_GUIDE.md` §19 documents two runtime gaps that currently force local-only shortcuts. Because there is no production data yet, include these clean fixes in the plan so production deployments deployed by `pgctl up` work 100% out of the box without manual hacks:

1. **Dedicated Worker Database Login (`pgw_worker_login`) — Removing `BYPASSRLS` on `pgw_app_login`**:
   - **Provisioner (`storage/postgres.rs`)**: Bootstrap `pgw_worker_login` (member of `pgw_worker_rt`, `BYPASSRLS` scoped strictly to background workers) alongside `pgw_app_login` (`NOBYPASSRLS`, member of `pgw_core_rt`/`pgw_merchant_rt`). Add `pgw_worker_login` to PgBouncer `userlist.txt`.
   - **Config & Env (`pg-deploy-config`, `service_env.rs`, `core-rs`)**: Render `WORKER_DATABASE_URL` (using `pgw_worker_login` credentials delivered via `LoadCredential=WORKER_DATABASE_URL`) separately from `DATABASE_URL` (`pgw_app_login`). Wire `core-rs` background workers to acquire connections from the worker pool instead of the request pool.
   - Eliminates the `ALTER ROLE pgw_app_login BYPASSRLS` test shortcut permanently!

2. **Native Redis/Valkey TLS (`rediss://`) Support in `pg-redis`**:
   - Enable `tls-rustls` + `tls-rustls-webpki-roots` (or `rustls` custom CA/client-cert connector via `pg-mtls`) in `backend-rs/crates/pg-redis/Cargo.toml` and `src/`.
   - Support `REDIS_TLS_CA_FILE`, `REDIS_TLS_CERT_FILE`, `REDIS_TLS_KEY_FILE` (reading from `$CREDENTIALS_DIRECTORY/tls-*` when launched via systemd `LoadCredential=`).
   - Allows `REDIS_TLS=true` in production with internal-CA mTLS (`tls-auth-clients yes`) end-to-end!

---

## 12. Target Crate & Module Architecture

### 12.1 `backend-rs/crates/pg-deploy-config` (Pure Config, `.env` Compiler & Validation)
| File | Action | Responsibility |
| :--- | :--- | :--- |
| `src/model.rs` | Modify | Embed `StorageConfig`, `ResourcePolicyConfig`, `AdminBootstrapConfig`, `UatStudioConfig`, `MailSinkConfig`, `CertbotConfig` directly into `PgctlConfig`. |
| `src/secrets_registry.rs` | **New** | Canonical `SecretId` registry shared across all crates (eliminates secret-name drift). |
| `src/import_env.rs` | Modify | Rename/expose `compile_env()`; fix edge SSH user bug (`lines 2188-2191`); relax node parser for IPv6/DNS (`lines 693-694`); add `DEPLOY_TARGET_HOST` shorthand expansion; map all new observability/watch/Patroni/Redis/admin/UAT/certbot/resource keys. |
| `src/validate.rs` | Modify | Add placement anti-pattern auditor (`audit_topology`), validate new config sections, validate all secrets (incl. SMTP/SMS/Google/Admin) for weak/placeholder values. |
| `src/ports.rs` | Modify | Add `UAT_STUDIO` (`5299`), `MAIL_SINK_SMTP` (`1025`), `MAIL_SINK_HTTP` (`1080`), observability ports. |

### 12.2 `backend-rs/crates/pg-deploy-plan` (Pure Deterministic Planners & Renderers)
| File | Action | Responsibility |
| :--- | :--- | :--- |
| `src/telemetry.rs` | **New** | Pure data types `HostTelemetry`, `MountTelemetry`, `PortBinding`, `PortClass`, `ExistingDataProbe`, `RemoteDeployState` + JSON parser for probe stdout. |
| `src/mode.rs` | **New** | Pure per-host & per-tier mode resolver (`Auto` -> `Fresh` / `Update` / `ScaleOut` / `Repair`). |
| `src/resources.rs` | **New** | Pure `ResourceAllocator`: co-location RAM/CPU budgeting, PG18 I/O & memory sizing, PgBouncer `S-DB-11` pool math, Redis `maxmemory`, Rust workers & SQLx pools, systemd cgroup v2 limits, `sysctl` plan. |
| `src/service_env.rs` | **New** | Extracted & generalized pure `/etc/pg/<service>/config.env` renderer supporting `TargetMode::Remote` (zero secrets, `%d/tls-*` `LoadCredential` paths, cluster counts, worker DB URL) and `TargetMode::Local`. |
| `src/portal.rs` | **New** | Pure `runtime-config.js` renderer + `/var/www/pg-<portal>/releases/<id>` static layout planner (aligned with `nginx.rs`). |
| `src/storage/mod.rs` | Modify | Delete `parse_storage_document()` split workaround; read `config.storage` directly. |
| `src/storage/settings.rs` | Modify | Wire **all** typed `PgctlConfig` fields + `HostResourceBudget` into `StorageSettings::from_config_and_budget()`. |
| `src/storage/postgres.rs` | Modify | Consume `PostgresBudget` (`io_method`, `random_page_cost`, `shared_buffers`, etc.); add `pgw_worker_login`; add `pg_conf_load_time()` / `pending_restart` convergence; add TLS cert upload bindings (`wal-archive-client` + server leaf). |
| `src/storage/pgbouncer.rs` | Modify | Consume `PgBouncerBudget`; emit `KillSignal=SIGINT` drop-in; add `pgw_worker_login` to `userlist.txt`; add 45 s login drain check. |
| `src/storage/redis.rs` | Modify | Delete legacy `ufw allow` (`line 269`); consume `RedisBudget`; add Arch `redis.service -> valkey.service` detection & `CONFIG SET save ""` pre-restart guard. |
| `src/storage/clamav.rs` | Modify | Auto-infer `Managed` when `kyb_scanner_mode == Clamd && kyb_clamd_address.is_empty()`. |
| `src/systemd.rs` | Modify | Add Unix service-account creation plan for **all** 8 services; inject cgroup v2 `MemoryHigh`/`MemoryMax`/`CPUWeight`/`TasksMax` from `HostResourceBudget`; unify `object-storage-daemon` under `/etc/pg/` + `/opt/pg/releases/`. |
| `src/nginx.rs` | Modify | Add temporary ACME HTTP-01 webroot vhost helper for automated initial Certbot issuance; add optional `uat-studio` vhost; ensure `with_ipv6_loopback()` on all LAN allowlists. |
| `src/firewall.rs` | Modify | Fix hardcoded port `80` -> configured `http_port`; add `merchant.lan_port` / `checkout.lan_port`, observability ports, and test-only UAT/mail-sink ports. |
| `src/verify.rs` | Modify | Extend `VerificationCheck` with edge-to-core mTLS channel probes, leader checks, schema range checks, firewall drift, and portal `runtime-config.js` checks. |

### 12.3 `backend-rs/bins/pgctl` (Imperative CLI, Transport, Probing & Orchestrator)
| File | Action | Responsibility |
| :--- | :--- | :--- |
| `src/config_load.rs` | **New** | Unified `.env` / `.toml` loader, in-memory compilation, `.pgctl-state/<name>/` materialization (`pgctl.generated.toml` + `secrets.age`). |
| `src/ssh/mod.rs` & `ssh/russh_client.rs` | Modify | Streaming chunked upload (removes 64 MiB cap!) + remote SHA-256 skip-if-present dedup + `is_local_host()` auto-detection via `getifaddrs` + `KnownHostsPolicy` (`strict`/`prompt`/`tofu`). |
| `src/preflight/` | **New** | `mod.rs`, `control.rs` (P0), `probe.rs` (P2 single-shot JSON `HostTelemetry` script), `mesh.rs` (P3 private L3 & DNS checks), `unmanaged.rs` (`--stop-unmanaged` safe stopper). |
| `src/build/` | **New** | `mod.rs`, `rust.rs` (content-cached local/cross/remote builder), `frontends.rs` (parallel SHA-256 cached SPA + UAT builder), `arch.rs` (target arch matcher). |
| `src/release/build.rs` | Modify | Populate real `schema_min`/`schema_max` from `share/db/migrations`; bundle built portals & optional UAT Studio; include `resource-plan.json`. |
| `src/release/handoff.rs` | Modify | Implement `RemoteTransportRunner` & `RemoteHttpProber` so `SO_REUSEPORT` zero-downtime handoff executes over SSH on any remote host. |
| `src/provision_exec.rs` & `commands_provision.rs` | Modify | Enable `--target all` ordered apply; bind storage PKI cert uploads (`postgres`, `pgbouncer`, `redis`, `audit-log`); pass `HostResourceBudget` + resolved per-host `Mode`; implement fresh-storage guard & `--force-fresh` pre-wipe backup. |
| `src/orchestrate/` | **New** | `mod.rs`, `pipeline.rs` (16-stage DAG orchestrator with resumable checkpoints), `migrate.rs` (pre-migrate backup trigger + `core-rs migrate` across 4 DBs), `bootstrap.rs` (`seed base`, `admin create`, `comms bootstrap`, `fake-rails`, `synthetic`, `sandbox sync`), `rollout.rs` (rolling batches + remote handoff + portal switch + certbot auto-issue), `prune.rs` (`keep_releases` GC), `report.rs` (audit summary + step timings). |
| `src/commands_verify.rs` | **New** | Live cross-host `pgctl verify` executor implementing the full 12-point verification matrix. |
| `src/commands_watch.rs` | **New** | Live `/metrics` scraper for `watch` window + automatic trigger of real remote `pgctl rollback`. |
| `src/commands_release.rs` | Modify | Wire real remote `pgctl rollback` (schema query, versioned config restore, reverse rolling handoff, verify). |
| `src/commands_up.rs` | **New** | CLI handler for `pgctl up`, `pgctl status`, `pgctl logs`, `pgctl destroy`, `pgctl env init`. |
| `src/deploy_remote.rs` | **Delete / Replace** | Retire the hardcoded `pg-local-stack` / `pgdeploy` workaround; `pgctl deploy` becomes a focused alias into `orchestrate` (build + ship + migrate + rollout + verify without storage provisioning). |
| `deploy/deploy.sh` | **New** | Ergonomic one-command wrapper (`./deploy/deploy.sh [env-file] [options]`). |
| `deploy/deploy.env.example` | **New** | Clean, thoroughly documented single-source-of-truth `.env` template (with both Single-Host Shorthand and Multi-Host Distributed examples). |

### 12.4 Runtime Companion Crates
| File | Action | Responsibility |
| :--- | :--- | :--- |
| `backend-rs/crates/pg-redis/` | Modify | Enable `rustls` TLS (`rediss://`) + internal CA & client certificate mTLS support. |
| `backend-rs/bins/core-rs/` | Modify | Add `WORKER_DATABASE_URL` pool wiring for background workers (`pgw_worker_login`) so `pgw_app_login` stays strictly `NOBYPASSRLS`. |

---

## 13. Phased Implementation Roadmap (For the Implementing Agent)

Execute phases **strictly in order**. Each phase compiles cleanly, passes `cargo clippy --workspace --all-targets -- -D warnings`, and adds focused unit/mock-transport tests before proceeding to the next phase.

### Phase V3-0 — Unified Config Schema, `.env` Compiler & Bug Fixes
- **Scope**:
  - Merge `StorageConfig` into `PgctlConfig` (`pg-deploy-config/src/model.rs`) and delete `parse_storage_document()` from `pg-deploy-plan/src/storage/mod.rs`.
  - Create `pg-deploy-config/src/secrets_registry.rs` and normalize all secret references across crates.
  - Fix `import_env.rs` edge SSH user assignment (`lines 2188-2191`) and IPv6/DNS node parsing (`lines 693-694`).
  - Add `DEPLOY_TARGET_HOST` shorthand expansion and map all missing keys (observability, watch, Patroni, Redis ACL/Sentinel, admin bootstrap, certbot, UAT Studio, mail sink, resource overrides).
  - Add `pgctl/src/config_load.rs` so **every** `pgctl` command accepts `--env <file.env>` directly and auto-materializes `.pgctl-state/<name>/{pgctl.generated.toml,secrets.age}`.
  - Add `pgctl env init --preset ...` generator.
- **Verification Gate**:
  - `cargo test -p pg-deploy-config -p pg-deploy-plan -p pgctl`
  - Test loading `deploy/deploy.env.testserver.local`, `tests/fixtures/deploy.env.example`, a 15-line `DEPLOY_TARGET_HOST` minimal `.env`, and a 6-host IPv6/DNS HA `.env` directly via `pgctl plan --env ...` with zero manual `config import`.

### Phase V3-1 — Transport Upgrades, Preflight & `HostTelemetry` Probe
- **Scope**:
  - Implement streaming chunked upload + remote SHA-256 skip-if-present in `ssh/mod.rs` / `russh_client.rs` (removing the 64 MiB cap).
  - Implement `is_local_host()` auto-detection and `KnownHostsPolicy` (`strict` / `prompt` / `tofu`).
  - Implement `pg-deploy-plan/src/telemetry.rs` + `pgctl/src/preflight/` (P0 control host, P1 SSH/lock, P2 single-shot JSON `HostTelemetry` script + `ss` port classifier + `--stop-unmanaged`, P3 private mesh & DNS checks).
  - Expose `pgctl preflight --env <file> [--stop-unmanaged] [--json]`.
- **Verification Gate**:
  - Unit tests parsing fixture telemetry JSON for Ubuntu 24.04 NVMe, Arch Linux HDD, and low-RAM VPS; mock-transport tests for port conflict vs `unmanaged-same-repo` vs `pgctl-managed`; upload test streaming a 75 MiB synthetic blob over `LocalTransport`.

### Phase V3-2 — Auto-Mode Resolver & Hardware-Aware `ResourceAllocator`
- **Scope**:
  - Implement `pg-deploy-plan/src/mode.rs` (`Auto` -> `Fresh` / `Update` / `ScaleOut` / `Repair` + `/var/lib/pgctl/deploy-state.json` schema).
  - Implement `pg-deploy-plan/src/resources.rs` (co-location weight solver, PostgreSQL 18 I/O & memory sizing, PgBouncer `S-DB-11` invariant math, Redis `maxmemory`, Rust workers/SQLx pools, systemd cgroup v2 limits, `sysctl` plan).
  - Wire `StorageSettings::from_config_and_budget()` (`storage/settings.rs`) so **every** typed `PgctlConfig` field and `HostResourceBudget` flows into `postgres.rs`, `pgbouncer.rs`, `redis.rs`, `audit_log.rs`, `clamav.rs`, and `systemd.rs`.
  - Render the Resource Allocation Table in `pgctl plan --env <file> [--probe]`.
- **Verification Gate**:
  - Golden unit tests verifying resource plans for: (a) 4 GiB / 2 vCPU single-host VPS (proving zero OOM over-allocation), (b) 16 GiB / 8 vCPU co-located staging box, (c) 64 GiB / 16 vCPU dedicated NVMe DB primary + 3 core nodes (proving `io_uring`, `random_page_cost=1.1`, and `sum(pgbouncer_pools) <= max_connections - 20`).

### Phase V3-3 — Pure Remote Service Env, Unix Users, Unified Systemd & Portal `runtime-config.js`
- **Scope**:
  - Extract `commands_local.rs:1319-2150` into pure `pg-deploy-plan/src/service_env.rs` supporting both `TargetMode::Remote` (no secrets in `config.env`, `%d/tls-*` `LoadCredential` paths, `WORKER_DATABASE_URL`, `NTEX_WORKERS`, `CLUSTER_CORE_NODE_COUNT`, Sandbox vault sweep guard) and `TargetMode::Local`.
  - Update `pg-deploy-plan/src/systemd.rs` to generate Unix account creation scripts for all 8 services, inject cgroup v2 quotas, and unify `object-storage-daemon`.
  - Create `pg-deploy-plan/src/portal.rs` to render `runtime-config.js` and `/var/www/pg-<portal>/releases/<id>` paths matching `nginx.rs`.
  - Update `commands_ops.rs` (`service install`) to create users, render/upload `/etc/pg/<service>/config.env`, and upload `LoadCredential`s.
- **Verification Gate**:
  - Unit tests asserting **zero secret values** appear in any rendered remote `config.env`, asserting `admin-edge`/`merchant-edge`/`checkout-edge` envs never contain `DATABASE_URL` or `KMS_MASTER_KEY`, and verifying `runtime-config.js` output for checklist/help-panel toggles.

### Phase V3-4 — Storage Provisioner Hardening, Storage TLS Upload & `--target all`
- **Scope**:
  - Enable `pgctl provision apply --target all` in strict dependency order with per-target checkpoints.
  - Bind PKI leaf/CA/CRL uploads directly into `postgres`, `pgbouncer`, `redis`, and `audit-log` execution (including `wal-archive-client` for `postgres` user).
  - Add PgBouncer `KillSignal=SIGINT` drop-in + 45 s login verification, PostgreSQL `pg_conf_load_time()`/`pending_restart` convergence, Redis Arch Valkey symlink detection + `CONFIG SET save ""` pre-restart guard, and delete the legacy `ufw allow` snippet from `storage/redis.rs`.
  - Implement fresh-storage emptiness probe + `--force-fresh` pre-wipe encrypted backup (never wiping backup repos).
  - Fix `firewall.rs` (dynamic `http_port`, LAN edge ports, observability ports, test-only UAT/mail-sink ports) and `nginx.rs` (automated initial Certbot HTTP-01 webroot bootstrap + IPv6 loopback allowlist).
- **Verification Gate**:
  - Unit + mock-actuator tests verifying `--target all` ordering, storage TLS cert upload before `verify-tls-material`, `--force-fresh` refusal vs pre-wipe backup, and firewall/nginx ruleset goldens.

### Phase V3-5 — Unified Incremental Build Engine, Packaging & Remote `SO_REUSEPORT` Handoff
- **Scope**:
  - Implement `pgctl/src/build/` (cached Rust builder, parallel SHA-256 cached SPA + UAT builder, arch-mismatch `auto` selector).
  - Upgrade `release/build.rs` to populate real `schema_min`/`schema_max` from `backend-rs/db/migrations/`, bundle portals & optional UAT Studio, and embed `resource-plan.json`.
  - Upgrade `release/handoff.rs` with `RemoteTransportRunner` and `RemoteHttpProber` for SSH-backed remote `SO_REUSEPORT` zero-downtime handoffs + stateful restart path + rolling batch execution.
  - Implement `keep_releases` release pruning across `/opt/pg/releases/` and `/var/www/pg-*/releases/`.
  - Retire the old `pg-local-stack` remote copy hack in `deploy_remote.rs`.
- **Verification Gate**:
  - Tests verifying `schema_min`/`schema_max` manifest extraction, deterministic archive checksums, mock-transport remote `SO_REUSEPORT` handoff (success + readiness-failure abort without flipping `current`), and `keep_releases` pruning safety (never deletes `current`/`previous`).

### Phase V3-6 — Runtime Companion Fixes (`pgw_worker_login` & `pg-redis` TLS)
- **Scope**:
  - Add `pgw_worker_login` bootstrap in `storage/postgres.rs` + `pgbouncer.rs` + `WORKER_DATABASE_URL` pool in `core-rs` so `pgw_app_login` stays strictly `NOBYPASSRLS` in production.
  - Add `rustls` TLS (`rediss://` + CA/client cert) support to `backend-rs/crates/pg-redis`.
- **Verification Gate**:
  - `cargo test -p pg-redis -p core-rs` including TLS config parsing tests and worker pool separation tests.

### Phase V3-7 — Cross-Host Verification (`pgctl verify`), Live Watch & Real Remote Rollback
- **Scope**:
  - Implement `pgctl/src/commands_verify.rs` executing the full 12-point cross-host verification matrix (mTLS core, edge-to-core channel handshakes, leader election, storage, backup, vault, portals/`runtime-config.js`, firewall drift, cert expiry).
  - Implement `pgctl/src/commands_watch.rs` live `/metrics` scraper feeding `watch::evaluate()`.
  - Implement real remote `pgctl rollback` (auto-queries live DB schema, validates `schema_max`, restores versioned configs, executes reverse rolling `SO_REUSEPORT` handoff, verifies) and wire it into `watch` auto-rollback.
- **Verification Gate**:
  - Mock-transport integration tests simulating an SLO breach during watch -> verifying automatic remote rollback executes and exits `4`, and simulating an incompatible schema -> verifying rollback refuses safely.

### Phase V3-8 — The 16-Stage `pgctl up` Orchestrator & `./deploy/deploy.sh`
- **Scope**:
  - Build `pgctl/src/orchestrate/` wiring all 16 stages (`.env` compile -> Preflight -> Mode & Resource Plan -> Parallel Background Builds -> PKI -> Host Bootstrap/Sysctl -> Storage Provision -> Release Upload -> Pre-Migrate Backup + `core-rs migrate` × 4 DBs -> Service Config/Units -> Rolling Rollout -> Portals/Nginx/Auto-Certbot -> Idempotent Seed/Admin/Comms/Sandbox Sync -> Observability + `nftables` Firewall -> `pgctl verify` -> Live Watch + Prune + Audit Summary).
  - Add resumable stage checkpointing (`/var/lib/pgctl/deploy-state.json`), `pgctl status`, `pgctl logs`, and guarded `pgctl destroy`.
  - Create `deploy/deploy.sh` and `deploy/deploy.env.example` (single-host shorthand + distributed HA examples).
- **Verification Gate**:
  - End-to-end dry-run & mock-fleet orchestration tests for: (a) 1-host fresh, (b) 1-host idempotent no-op re-run (verifying zero restarts!), (c) 3-host fresh, (d) 3-host -> 4-host `ScaleOut` (adding `core-2`), (e) interrupted run `--resume`, (f) `--only=merchant` partial rollout.

### Phase V3-9 — Live End-to-End Acceptance & Canonical Documentation Sync
- **Scope**:
  - Run a full live single-host fresh deployment from a single `.env` file via `./deploy/deploy.sh deploy/deploy.env.testserver.local` (or local VM/container), then immediately re-run `./deploy/deploy.sh` to prove automatic `update` detection and zero-disruption convergence, then verify `pgctl verify`, `pgctl status`, and `pgctl rollback`.
  - Update canonical `project-design/parts/07-deploy/*.md` (00, 01, 02, 03, 04, 05, 07, 08), `DEPLOYMENT_GUIDE.md`, and `project-design/TRACKER.md`.
  - Run the full repository verification gate:
    ```bash
    bun scripts/project-design/build.ts --check
    bun scripts/project-design/check.ts
    cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
    git diff --check
    ```

---

## 14. Quick Reference: Minimal Single-Command Deployment Examples

### Example A — Single-Host Staging / Test Server (25 lines, zero manual steps)
```ini
DEPLOY_NAME="pg-test-box"
DEPLOY_ENV="test"
DEPLOY_MODE="auto"
DEPLOY_TARGET_HOST="102.203.203.96"
DEPLOY_SSH_USER="pgdeploy"
DEPLOY_SSH_KEY_PATH="~/.ssh/id_ed25519"
DEPLOY_DOMAIN_BASE="pg-dev.duckdns.org"
CERTBOT_EMAIL="ops@example.com"
SANDBOX_ENABLED="true"
FAKE_RAILS_ENABLED="true"
BACKUP_ENABLED="true"
OBJECT_STORAGE_ENABLED="true"
UAT_STUDIO_ENABLED="true"
LOCAL_MAIL_SINK_ENABLED="true"
ADMIN_BOOTSTRAP_EMAIL="admin@pg.dev"
ADMIN_BOOTSTRAP_PASSWORD="StrongAdminPassword2026!"
RUN_SYNTHETIC_HISTORY_SEED="true"
SYNTHETIC_SEED_PROFILE="COMPACT"
AUTO_GENERATE_MISSING_SECRETS="true"
```
Run: **`./deploy/deploy.sh deploy/test-box.env`** -> builds Rust + 4 SPAs + UAT Studio, probes hardware, auto-sizes PG18/Redis/workers to the box's exact RAM/CPU/disk, issues PKI, installs PostgreSQL 18/Valkey/Nginx/Certbot, migrates 4 DBs, boots all hardened systemd services, seeds data + admin user, locks down `nftables`, verifies every endpoint, and prints the live URLs. Re-running the **exact same command** detects `Update` mode and performs a zero-downtime rolling update.

### Example B — 5-Host Production HA Fleet
Declare `PG_PRIMARY_NODE`, `PG_REPLICA_NODES`, `REDIS_NODES`, `BACKUP_NODE`, `OBJECT_STORAGE_NODE`, `CORE_NODES` (`core-1,core-2`), `ADMIN_NODES`, `MERCHANT_NODES`, `CHECKOUT_NODES`, `OBSERVABILITY_NODE`, plus explicit secrets (`AUTO_GENERATE_MISSING_SECRETS="false"`).  
Run: **`./deploy/deploy.sh deploy/prod.env`** -> runs 4-stage preflight (including private-network mesh checks), builds once locally, streams release to all 5 hosts, provisions HA storage with dedicated NVMe/RAM budgets, runs zero-downtime rolling batches (`--rolling-batch=1`), enforces strict `nftables`, runs 12-point cross-host verification, watches live `/metrics` for 10 minutes with automatic rollback protection, and prunes old releases.
