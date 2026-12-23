# Payment Gateway — Deployment Guide

Everything in this deployment engine is driven by **one `.env` file** and **one command** (`./deploy/deploy.sh <file.env>`). `pgctl` compiles your `.env`, probes target hardware, auto-tunes PostgreSQL/PgBouncer/Redis/workers/cgroups, issues mTLS PKI, provisions storage, runs migrations, rolls out binaries and portals with zero downtime, applies firewall rules, and verifies health.

---

## 1. Choose Your Topology First

Pick the layout that matches your environment before creating `.env`. **Co-location is automatic**: if multiple roles share the same host/IP, `pgctl` deduplicates SSH connections and configures safe non-colliding ports.

| Environment | Hosts | Recommended Layout | Notes |
| :--- | :--- | :--- | :--- |
| **Dev / Test / UAT** | **1 host** | All roles on `127.0.0.1` or one VM (`DEPLOY_TARGET_HOST`) | Sandbox + Fake Rails mandatory; supports Mail Sink/UAT Studio and testing-server attestation; auto-generates non-production secrets |
| **Small Production** | **3+ hosts** | **Edge** (`admin`+`merchant`+`checkout`) / **Compute+Data** (`core`+`pg`+`redis`) / **Backup+Vault** | Minimum safe split: keeps DB & backups isolated from public Edge & PGDATA disk |
| **Production HA** | **6+ hosts** | 2 Edge nodes / 2+ Core nodes / PG Primary + Replica (`patroni`) / Redis Sentinel / Dedicated Audit+Log / Backup+Vault | Multi-node zero-downtime rolling handoffs; S3/off-site backup mirror required |

### Non-Negotiable Production Rules (Enforced by `pgctl`)
1. **Never place PostgreSQL on a public edge host** in `DEPLOY_ENV=production` (`PROD_DB_ON_PUBLIC_EDGE` blocks it).
2. **Keep backups and Object Storage off the primary DB host** (and configure S3 or off-site SSH mirroring).
3. **Keep `admin` LAN-only by default**: bind `ADMIN_DOMAIN` only on private DNS/VPN and restrict `LAN_ALLOWED_CIDRS`. Publishing it is an explicit opt-in: `ADMIN_EXPOSE_PUBLIC=true` + `ADMIN_PUBLIC_HOST=<fqdn>` (and `ADMIN_NGINX_LAN_PORT=443` to share the public listener). Outside `DEPLOY_ENV=development|test` it is refused unless `ADMIN_ACKNOWLEDGE_PUBLIC_RISK=true` (`ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED`); every exposure is reported as `ADMIN_PUBLIC_EXPOSURE`. The vhost then has no LAN allowlist, so MFA, strong passwords and server-side maker-checker are the only barriers.
4. **Never enable non-production tooling in production**: `UAT_STUDIO_ENABLED`, `LOCAL_MAIL_SINK_ENABLED`, `ADMIN_CREATE_DEV_USERS`, `TESTING_SERVER`, `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` and `self_signed` public TLS are blocked in production. **Fake Rails and the Sandbox plane are mandatory in production too** — Fake Rails uses its dedicated PostgreSQL 18 database (`FAKE_RAILS_STORE=postgres`, `FAKE_RAILS_DB_NAME`, `FAKE_RAILS_DB_USER`, explicit database password or `FAKE_RAILS_DATABASE_URL` secret) and provider authentication (`FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true`, explicit provider API key/secret), with HTTPS `FAKE_RAILS_PUBLIC_BASE_URL`, `FAKE_RAILS_SSL=true`, narrow `FAKE_RAILS_ALLOWED_CIDRS` and explicit strong `secret:` references for admin password/JWT/seeder/control token. It is never reachable or usable by the production Live plane.
5. **Provider classification is explicit.** Every gateway is `EMULATED_FAKE_RAILS`/`EMULATOR` or `OFFICIAL_PROVIDER`/`SANDBOX|PRODUCTION`; production Live accepts only official production providers. An explicit non-production testing server (`TESTING_SERVER=true`) gets a deploy-signed Ed25519 attestation bound to the deployment name, environment, `TESTING_SERVER_CONFIG_FINGERPRINT` and expiry (optional rotation keyring `TESTING_SERVER_ATTESTATION_PUBKEYS` and key-id allowlist `TESTING_SERVER_ATTESTATION_KEY_IDS`; core health re-checks validity) and may integrate emulators through the normal admin integration path. `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` is off by default and refused outside an attested non-production testing server. `FAKE_RAILS_ALLOW_IN_PRODUCTION` is deprecated and ignored; `IS_TEST_SERVER` is a deprecated non-production alias of `TESTING_SERVER`.

---

## 2. Build the Best `.env` File

### Option A — Generate a Tailored Starter (Recommended)

`pgctl` generates clean, annotated templates matching your scale:

```bash
# Single-server testbed / demo / staging box
pgctl env init --preset single-server --out deploy/deploy.env

# Multi-node staging cluster
pgctl env init --preset staging --out deploy/deploy.env

# Multi-node HA production cluster
pgctl env init --preset production-ha --out deploy/deploy.env

chmod 600 deploy/deploy.env
```

Or copy the repository template: `cp deploy/deploy.env.example deploy/deploy.env`.

---

### Option B — Craft Your `.env` from Proven Recipes

You **do not** need to set memory/pool/worker tuning manually unless overriding defaults—omitting them lets `pgctl` probe RAM/CPU/NVMe telemetry and compute optimal values automatically.

#### Recipe 1: Single-Server Staging / Dev (`DEPLOY_TARGET_HOST` Shorthand)

Best when deploying everything onto **one server** (or `127.0.0.1`). Just set `DEPLOY_TARGET_HOST` and domains—`pgctl` automatically expands all core, edge, database, cache, and storage roles cleanly onto that single machine:

```ini
# --- Identity & Automation ---
DEPLOY_NAME=pg-staging-01
DEPLOY_ENV=staging                      # production | staging | development | test
DEPLOY_MODE=auto                        # auto detects fresh vs update vs scale-out
AUTO_GENERATE_MISSING_SECRETS=true      # auto-creates CSPRNG secrets in .pgctl-state/<name>/secrets.age (forbidden in production)
SSH_KNOWN_HOSTS_POLICY=tofu             # tofu pins first key; strict recommended in production
RESOURCE_PROFILE=auto                   # auto | compact | balanced | performance

# --- Target Machine (Shorthand expands all tiers onto this host) ---
DEPLOY_TARGET_HOST=203.0.113.10         # Or 127.0.0.1 for local server
DEPLOY_SSH_USER=deploy
DEPLOY_SSH_PORT=22
DEPLOY_SSH_KEY_PATH=~/.ssh/id_ed25519

# --- Domains & Public TLS ---
ADMIN_DOMAIN=admin.staging.example.com
MERCHANT_DOMAIN=merchant.staging.example.com
CHECKOUT_DOMAIN=pay.staging.example.com
CORS_ORIGINS=https://merchant.staging.example.com,https://checkout.staging.example.com
LAN_ALLOWED_CIDRS=10.0.0.0/8,192.168.0.0/16
MERCHANT_SSL_MODE=certbot               # Use self_signed if no public DNS yet
CHECKOUT_SSL_MODE=certbot
CERTBOT_AUTO_ISSUE=true
CERTBOT_EMAIL=ops@example.com
CERTBOT_STAGING=false                   # Set true while testing ACME issuance

# --- Storage & Mandatory Sandbox / Fake Rails ---
PG_MANAGE_VIA_SSH=true
DB_NAME=payment_gateway_staging
PGBOUNCER_ENABLED=true
PG_TLS_MODE=verify-full
REDIS_ENABLED=true
REDIS_TLS=true
# Mandatory in every environment (validation refuses false).
SANDBOX_ENABLED=true
FAKE_RAILS_ENABLED=true
FAKE_RAILS_SSL=true
FAKE_RAILS_PUBLIC_BASE_URL=https://fakerails.staging.example.com:8444
FAKE_RAILS_ALLOWED_CIDRS=10.10.0.0/24
FAKE_RAILS_ALLOW_IN_PRODUCTION=false   # deprecated/ignored; production uses hardening + explicit secrets
FAKE_RAILS_STORE=postgres              # dedicated PostgreSQL store (mandatory in production)
FAKE_RAILS_DB_NAME=payment_gateway_fake_rails
FAKE_RAILS_DB_USER=gw_fake_rails
FAKE_RAILS_DB_PASSWORD=                # explicit secret ref in production
FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true  # mandatory
FAKE_RAILS_PROVIDER_API_KEY=           # explicit secret ref in production
FAKE_RAILS_PROVIDER_API_SECRET=        # explicit secret ref in production
# Testing-server designation (non-production only; production refuses it).
TESTING_SERVER=true                     # enables a deploy-signed Ed25519 attestation for Live emulator integrations
ALLOW_OFFICIAL_SANDBOX_ON_LIVE=false    # official sandbox APIs on Live, only on an attested testing server
BACKUP_ENABLED=true
OBJECT_STORAGE_ENABLED=true

# --- Initial Admin Bootstrap ---
ADMIN_BOOTSTRAP_EMAIL=admin@example.com
COMMUNICATION_BOOTSTRAP_ENABLED=true

# --- Post-Deploy Safety ---
WATCH_ENABLED=true
WATCH_WINDOW_MINUTES=5
WATCH_AUTO_ROLLBACK=true
```

#### Recipe 1b: Shared Test Server (seeded users, UAT Studio, public admin)

A complete worked example lives in `deploy/pg-dev/` (gitignored: it holds secrets). On top of Recipe 1:

```ini
DEPLOY_ENV=staging
ADMIN_PUBLIC_HOST=admin.test.example.com
ADMIN_EXPOSE_PUBLIC=true
ADMIN_ACKNOWLEDGE_PUBLIC_RISK=true       # required outside development/test
ADMIN_NGINX_LAN_PORT=443
ADMIN_CREATE_DEV_USERS=true
DEV_PASSWORD=...                          # shared test password (secret)
DEV_EXTRA_ADMIN_EMAILS=alice@test.dev,bob@test.dev
UAT_STUDIO_ENABLED=true
UAT_STUDIO_DOMAIN=uat.test.example.com
UAT_STUDIO_BASIC_AUTH_USER=uat
UAT_STUDIO_BASIC_AUTH_PASSWORD=...        # secret; UAT Studio has no login of its own
# UAT fixture accounts: each key resolves from an explicit UAT_*_PASSWORD secret ref when present,
# otherwise DEV_PASSWORD above in non-production (a present unresolved ref is an error; no fallback).
# UAT_DATA_LAB_PASSWORD=secret:uat_data_lab_password    # optional explicit refs
# UAT_OPERATOR_PASSWORD=secret:uat_operator_password
# UAT_VERIFIER_PASSWORD=secret:uat_verifier_password
# UAT_CASE_B_OWNER_PASSWORD=secret:uat_case_b_owner_password
UAT_ALLOWED_HOSTS=127.0.0.1,localhost,[::1],uat.test.example.com
# UAT_PUBLIC_ORIGIN=https://uat.test.example.com
# UAT_LAB_MERCHANT_ID=0192f6a0-1111-7111-8111-111111111111  # canonical Case B lab merchant
LOCAL_MAIL_SINK_ENABLED=true              # OTP/notification inbox at https://<uat-domain>/mail/
# Optional explicit checkout payer origin (else derived from CHECKOUT_DOMAIN/SSL/env):
# CHECKOUT_PUBLIC_BASE_URL=https://checkout.test.example.com
```

`pgctl up` then seeds the dev maker/checker/merchant plus the extra admins and runs the UAT stages: Stage 13d `core-rs admin seed-uat` always runs (idempotent, own marker, four fixture accounts seeded from the four passwords passed only on stdin), then Stage 13e uploads the four `0400` credential files to `/etc/pg/credentials/pg-uat-studio/` (`uat_data_lab_password`, `uat_operator_password`, `uat_verifier_password`, `uat_case_b_owner_password`), installs `pg-uat-studio.service` with inline non-secret env and uppercase `LoadCredential` ids (`UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD`), and deploys UAT Studio behind basic auth with its own ACME certificate. There is no `config.env`/`EnvironmentFile` for UAT; `UAT_DB_PATH` defaults to `/var/lib/pg-uat/uat-studio.sqlite`. A non-empty `UAT_STUDIO_TRACKS` is rejected by the v2 server validation (`UAT_STUDIO_TRACKS is not supported by the UAT v2 server; remove it from the env file`); the v2 Part Wall has no runs/tracks API. UAT Studio 2.0.0 serves 42 screens, 40 read-only verifiers and the three Data Lab actions (`prepare-case-a`, `reset-case-a`, `find-case-b`); Arabic switches the chrome/navigation/buttons/status labels to RTL while the tutorial body stays English. If neither an explicit `UAT_*_PASSWORD` nor `DEV_PASSWORD` exists, deploy prints `[INPUT_REQUIRED]` and stops; never invent or bypass a secret.

#### Recipe 2: Multi-Node Production HA (`*_NODES` Topology)

Best for real customer traffic. Define nodes using `nodeId@sshHost:sshPort:privateIp:servicePort` (comma-separated for multiple nodes; wrap IPv6 in `[...]`, e.g. `[2001:db8::1]`):

```ini
# --- Identity & Strict Production Posture ---
DEPLOY_NAME=pg-prod
DEPLOY_ENV=production
DEPLOY_MODE=auto
TESTING_SERVER=false                    # refused in production
ALLOW_OFFICIAL_SANDBOX_ON_LIVE=false   # refused in production
SANDBOX_ENABLED=true                    # mandatory
FAKE_RAILS_ENABLED=true                 # mandatory
FAKE_RAILS_STORE=postgres              # dedicated PostgreSQL store (SQLite refused in production)
FAKE_RAILS_DB_NAME=payment_gateway_fake_rails
FAKE_RAILS_DB_USER=gw_fake_rails
FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true  # mandatory
FAKE_RAILS_SSL=true
FAKE_RAILS_PUBLIC_BASE_URL=https://fakerails.example.com:8444
FAKE_RAILS_ALLOWED_CIDRS=10.10.0.0/24   # /24 IPv4 or /64 IPv6 at most in production
DEPLOY_PARALLEL=8
ROLLING_BATCH_SIZE=1
KEEP_RELEASES=5
SSH_KNOWN_HOSTS_POLICY=strict
AUTO_GENERATE_MISSING_SECRETS=false     # Supply explicit high-entropy secrets below
RESOURCE_PROFILE=performance

# --- Global SSH Defaults (override per tier with e.g. PG_SSH_USER / PG_SSH_KEY_PATH) ---
DEPLOY_SSH_USER=pgdeploy
DEPLOY_SSH_PORT=22
DEPLOY_SSH_KEY_PATH=~/.ssh/pg_prod_ed25519

# --- Distributed Topology ---
CORE_NODES=core-1@10.10.1.11:22:10.10.1.11:4000,core-2@10.10.1.12:22:10.10.1.12:4000
ADMIN_NODES=admin-1@10.10.1.30:22:10.10.1.30:4101
MERCHANT_NODES=edge-1@10.10.2.40:22:10.10.2.40:4102,edge-2@10.10.2.41:22:10.10.2.41:4102
CHECKOUT_NODES=edge-1@10.10.2.40:22:10.10.2.40:4103,edge-2@10.10.2.41:22:10.10.2.41:4103
PG_PRIMARY_NODE=pg-1@10.10.3.21:22:10.10.3.21:5432
PG_REPLICA_NODES=pg-2@10.10.3.22:22:10.10.3.22:5432
REDIS_NODES=redis-1@10.10.3.25:22:10.10.3.25:6379
AUDIT_DB_NODE=audit-1@10.10.3.23:22:10.10.3.23:5432
LOG_DB_NODE=log-1@10.10.3.24:22:10.10.3.24:5432
BACKUP_NODE=bak-1@10.10.4.50:22:10.10.4.50:4090
OBJECT_STORAGE_NODE=obj-1@10.10.4.51:22:10.10.4.51:4095
OBSERVABILITY_ENABLED=true
OBSERVABILITY_HOST=admin-1

# --- Domains, LAN & Public TLS ---
ADMIN_DOMAIN=admin.internal.example.com
MERCHANT_DOMAIN=merchant.example.com
CHECKOUT_DOMAIN=pay.example.com
CORS_ORIGINS=https://merchant.example.com,https://pay.example.com
LAN_ALLOWED_CIDRS=10.10.0.0/16
TRUSTED_PROXY_CIDRS=10.10.2.0/24
MERCHANT_SSL_MODE=certbot
CHECKOUT_SSL_MODE=certbot
CERTBOT_AUTO_ISSUE=true
CERTBOT_EMAIL=ops@example.com

# --- Database HA, Worker Isolation & Redis ---
PG_MANAGE_VIA_SSH=true
DB_NAME=payment_gateway_prod
PG_HA_MODE=patroni
PGBOUNCER_ENABLED=true
PG_TLS_MODE=verify-full
PG_CLIENT_CERT=verify-full
REDIS_ENABLED=true
REDIS_TLS=true
REDIS_ACL=true

# --- Object Vault & Off-Site Backup ---
OBJECT_STORAGE_ENABLED=true
BACKUP_ENABLED=true
BACKUP_ENGINE_MODE=pg-native
BACKUP_S3_MODE=external
BACKUP_PRIMARY_S3_ENDPOINT=https://s3.example.com
BACKUP_PRIMARY_S3_BUCKET=pg-prod-backups

# --- Watch & Admin Bootstrap ---
WATCH_ENABLED=true
WATCH_WINDOW_MINUTES=10
WATCH_AUTO_ROLLBACK=true
ADMIN_BOOTSTRAP_EMAIL=admin@example.com

# --- Production Secrets (generate high-entropy values, keep mode 0600, never commit) ---
KMS_MASTER_KEY=                               # 64-hex (32 bytes)
FAKE_RAILS_ADMIN_PASSWORD=                    # explicit strong secret (or FAKE_RAILS_ADMIN_PASSWORD secret ref)
FAKE_RAILS_JWT_SECRET=                        # explicit strong secret
FAKE_RAILS_DB_PASSWORD=                       # dedicated Fake Rails DB password secret
FAKE_RAILS_PROVIDER_API_KEY=                  # provider API auth key secret
FAKE_RAILS_PROVIDER_API_SECRET=               # provider API auth secret
FAKE_RAILS_SEEDER_TOKEN=                      # explicit strong secret
FAKE_RAILS_CONTROL_TOKEN=                     # explicit strong secret (required in production)
PG_DB_PASSWORD=                               # Strong owner password (migrations/seeds only)
PG_APP_PASSWORD=                              # Strong app password (pgw_app_login)
PG_WORKER_PASSWORD=                           # Strong worker password (pgw_worker_login)
PG_REPLICATION_PASSWORD=
AUDIT_DB_PASSWORD=
LOG_DB_PASSWORD=
REDIS_PASSWORD=
OBJECT_STORAGE_KEK_KEYRING=                   # Format: v1:<64-hex>
BACKUP_ENCRYPTION_KEY_HEX=                    # 64-hex
BACKUP_PRIMARY_S3_ACCESS_KEY=
BACKUP_PRIMARY_S3_SECRET_KEY=
GRAFANA_ADMIN_PASSWORD=
POSTGRES_EXPORTER_DATA_SOURCE=                # secret:pg_app_password or explicit DSN ref
```

---

### `.env` Syntax, Secrets & Smart Defaults to Know

- **Syntax**: `KEY=VALUE` per line (`"` or `'` quotes strip inline comments after the closing quote; unquoted values stop before ` #`). Duplicate keys use the last value. Card PAN/CVV keys or Luhn-valid numbers fail immediately.
- **Per-tier SSH overrides**: If database/backup hosts use a different user or key than edges, add `<TIER>_SSH_USER`, `<TIER>_SSH_PORT`, `<TIER>_SSH_KEY_PATH`, or `<TIER>_SUDO_PASSWORD` (e.g., `PG_SSH_USER=postgres`, `BACKUP_SSH_KEY_PATH=~/.ssh/bak_key`).
- **Sudo without prompts**: Export `PGCTL_SUDO_PASSWORD` in your shell or set `DEPLOY_SUDO_PASSWORD` in `.env` (delivered over stdin, never `argv`).
- **Auto-tuned parameters (leave unset unless tuning manually)**: `PG_RAM_GB`, `PG_IO_METHOD`, `PG_MAX_CONNECTIONS`, `PG_WORK_MEM_MB`, `CORE_WORKERS`, `EDGE_WORKERS`, `CORE_DB_POOL_MAX`, `WORKER_DB_POOL_MAX`.
- **Encrypted state directory**: Every run compiles `.env` into `.pgctl-state/<DEPLOY_NAME>/` (`pgctl.toml`, `plan.json`, `resource-plan.json`, `checkpoints/`, and `secrets.age` encrypted by `secrets.agekey`).
- **Checkout payer base URL**: `CHECKOUT_FRONT_BASE_URL` (used by checkout return redirects and the status page) is derived by `checkout_front_base_url` in this order: optional explicit `CHECKOUT_PUBLIC_BASE_URL` override (mapped to `checkout.public_base_url`, trimmed with trailing `/` removed) → `checkout.public_host` when `CHECKOUT_SSL=true` or the environment is `staging`/`production` (standard port omitted, other ports appended) → planned checkout service listener/public port. Local development plain HTTP renders `http://127.0.0.1:8083` (never `checkout.pg.lan`/`:5103`); set `CHECKOUT_PUBLIC_BASE_URL` only when you need an explicit override.

---

## 3. How to Run the Deployment

### Step 1 — Validate & Inspect Before Touching Hosts

```bash
# 1. Check .env syntax, domain/TLS rules, weak secrets, and placement anti-patterns (no network)
pgctl --env deploy/deploy.env config validate

# 2. SSH-probe hosts cleanly and inspect the exact hardware-tuned ResourcePlan + Fresh/Update modes
pgctl --env deploy/deploy.env plan --probe

# 3. Preview all 16 stages without modifying anything
pgctl up --env deploy/deploy.env --dry-run
```

> If connecting to brand-new servers in `staging`/`production` for the first time, either enroll SSH host keys with `pgctl hosts enrol` or pass `--accept-new-host-keys` on your first run (changed host keys are always rejected to block MITM).

### Step 2 — Run the Deployment

```bash
./deploy/deploy.sh deploy/deploy.env
```

`deploy/deploy.sh` builds the release `pgctl` binary if needed and runs `pgctl up --env deploy/deploy.env`.

#### What Happens Automatically
- **Auto Mode (`DEPLOY_MODE=auto`)**: Inspects `/var/lib/pgctl/deploy-state.json` and existing data on each machine to choose **`fresh`** (initial OS/PKI/DB/seed setup), **`update`** (pre-migrate backup trigger + forward migrations + config convergence + zero-downtime `SO_REUSEPORT` handoffs), **`scale-out`** (bootstrapping newly added nodes while updating peers), or **`repair`** (resuming interrupted stages).
- **Portals**: every enabled admin/merchant/checkout/Fake Rails role gets its built SPA automatically; no `--with-portals` flag is required.
- **Safe force-fresh**: A `fresh` deploy refuses to touch hosts that already contain data unless you pass `--force-fresh` (plus `--i-know-what-i-am-doing` in production). It then writes verified custom-format `pg_dump` files for every existing database (Live, Sandbox, audit, log and the dedicated Fake Rails PostgreSQL database) plus a tar snapshot of the shared object vault to `/var/lib/pgctl/pre-wipe-backups/` and aborts if any dump or snapshot cannot be written. It never deletes `/var/lib/pg-backup`. On a force-fresh, package/TLS/service-configuration convergence markers are preserved, so only data-bearing PostgreSQL/audit/log steps re-run.
- **Migration backup override**: an update refuses to migrate when the pre-migration backup cannot be verified. `--allow-migration-without-backup` logs the failure and continues; in production it also requires `--i-know-what-i-am-doing`.
- **Content-addressed rollout**: release archives and portal bundles are reused when the host already has them. If the archive is absent but every deployed file matches the local manifest, `pgctl` adopts the tree and uploads only the small manifest/SBOM; uploads are chunked, resumable and SHA-verified.
- **Live Watch & Auto-Rollback**: After verification passes, `pgctl up` monitors Prometheus `/metrics` when `WATCH_ENABLED=true`. If error rate, p95 latency, or worker errors breach SLOs and `WATCH_AUTO_ROLLBACK=true`, it automatically rolls back compute services to the previous release. `WATCH_ENABLED=false` skips the window (the deploy summary prints per-stage timings).

#### Common `pgctl up` Options

| Flag | When to use it |
| :--- | :--- |
| `--only core,edge,nginx,portals` | Re-deploy only specific tiers (`storage`, `postgres`, `pgbouncer`, `redis`, `build`, `core`, `edge`, `nginx`, `portals`, `migrate`, `observability`, `firewall`, `verify`, `watch`) |
| `--nodes core-2` | Deploy only to specific host names (e.g. a newly added replica or core node) |
| `--rebuild` | Bypass SHA-256 build caches and force full binary/frontend rebuilds |
| `--no-resume` | Re-run from stage 1 instead of resuming from `.pgctl-state/<name>/checkpoints/` |
| `--rotate-certs` | Rotate internal mTLS leaf certificates across the fleet (not combinable with `--only`/`--nodes`) |
| `--yes` | Non-interactive mode for CI pipelines |

#### Exit Codes
`0` Success | `1` Runtime/build/SSH error | `2` Config/CLI error | `3` Preflight/guard/verify failure | `4` Watch breached, **auto-rollback succeeded** | `5` Watch breached, **auto-rollback failed**

### Step 3 — GitHub Actions (Dev/Test Server)

`.github/workflows/fresh.yml` (`Fresh deploy`) is a manual `workflow_dispatch` job for a dev/test server:

1. Add four repository secrets: `DEPLOY_ENV` (the full `.env` contents), `SSH_KEY` (the target's passphrase-less private key), `DEPLOY_PKI_TAR` (the base64 PKI archive produced by `./scripts/pki-export-secret.sh deploy/pki --out /tmp/pki.b64`), and `DEPLOY_KNOWN_HOSTS` (the pinned `pgctl` known-hosts file: one `endpoint fingerprint` line per target).
2. Open **Actions → Fresh deploy → Run workflow**.

If `DEPLOY_KNOWN_HOSTS` is omitted, the workflow warns and uses `--accept-new-host-keys` (TOFU) for that run; a changed key still fails.

The job writes `deploy/deploy.env` and `~/.ssh/deploy_key` (both `0600`), installs Rust 1.100.1, Bun, `zstd` and the frozen frontend lockfiles. It then pre-builds the release binaries and all portals/UAT (the Rust build and portal builds run concurrently) and runs the deploy with `--skip-build`, so `pgctl` reuses those artifacts instead of rebuilding them sequentially. The optional `runner` input selects a larger runner (for example `ubuntu-latest-4-cores`); `portal_build_parallel` controls how many portal builds run at once (default 2).

The internal CA is long-lived state. The workflow restores `DEPLOY_PKI_TAR` into `deploy/pki`; if the secret is missing and the target already has a CA, preflight stops with `PKI_LOCAL_MISSING` / `PKI_TARGET_MISMATCH` instead of silently replacing every certificate. `rotate_certs=true` is the only intentional rotation path; it reissues all leaves and should be used only for recovery. The workflow also forces `AUTO_GENERATE_MISSING_SECRETS=false` (so KMS/KEK/backup/database keys must be in `DEPLOY_ENV`) and rewrites every `*_SSH_KEY_PATH` to the runner key, because a per-role path in `DEPLOY_ENV` would otherwise point at the operator's home and break SSH.

```bash
PGCTL_SKIP_BOOTSTRAP=1 ./deploy/deploy.sh deploy/deploy.env --fresh --force-fresh --accept-new-host-keys --yes --skip-build
```

`--accept-new-host-keys` is required on an ephemeral runner with an empty `known_hosts`; changed host keys are still rejected. The optional `skip_preflight` and `skip_watch` inputs map to `--skip-preflight` / `--skip-watch`. The optional `verbose` input streams each orchestration stage and the underlying `pgctl` subcommand reports (firewall, storage, service install, nginx, verify, watch) live; secrets remain redacted. Without it the workflow prints the stage list and the compact final report only. A `fresh-deploy` concurrency group serialises runs, the production `--i-know-what-i-am-doing` guard is unchanged, and no secret value is printed. Use a self-hosted runner if the target is not reachable from GitHub-hosted runners.

Stage 7/16 applies the nftables ruleset. SSH uses `SSH_ALLOWED_CIDRS` when set and falls back to `LAN_ALLOWED_CIDRS`; the admin/merchant/checkout LAN vhosts and `ADMIN_LAN_CIDRS` keep using `LAN_ALLOWED_CIDRS`. A loopback-only or private-LAN value will lock out a GitHub-hosted runner; the 60-second auto-revert restores the previous table, but the deploy still stops at stage 7. The workflow accepts only comma-separated IPv4/IPv6 CIDRs (no spaces, quotes or comments), writes an `ssh_allowlist`/`lan_allowlist` override when supplied, and otherwise verifies the runner's current public IPv4 `/32` is already covered. If it is not, the run stops with instructions instead of permanently widening the durable allowlist; add a stable runner/bastion IP to `DEPLOY_ENV`, pass an override such as `0.0.0.0/0,::/0` for a public test server, or use a self-hosted runner. The runner IP is ephemeral; do not rely on it between runs.

If stage 7 still fails, the error line from `pgctl` identifies the failing step: `bootstrap packages` / `host dirs/sysctl` / `pre-wipe reset` (bootstrap), or `nft is not installed` / `schedule the auto-revert timer` / `verify` (firewall).

---

## 4. Day-2 Operations & Recovery

```bash
# Fleet status, service logs, and full cross-host health/mTLS verification
pgctl --env deploy/deploy.env status
pgctl --env deploy/deploy.env logs pg-core-back --lines 200
pgctl --env deploy/deploy.env verify --probe-metrics

# Roll back binaries safely (enforces manifest schema_min/schema_max; never rolls back SQL)
pgctl rollback --file .pgctl-state/<name>/pgctl.toml --dry-run
pgctl rollback --file .pgctl-state/<name>/pgctl.toml --execute

# Sync allowlisted reference catalog LIVE -> SANDBOX
LIVE_DATABASE_URL=... SANDBOX_DATABASE_URL=... pgctl sandbox sync --execute

# Tear down a non-production testbed (always refused in production)
pgctl destroy --file deploy/deploy.env --confirm-destroy <deploy-name>
```

### Backups & Disaster Recovery

- `backup-daemon-rs` runs `pg-native` continuous WAL archiving + scheduled full/delta backups + scratch restore drills (`doubleEntry`, `balanceParity`, `auditChain`, `objectStorage` verification) over mTLS on port `4090`.
- **Trigger a manual backup or restore drill**:
  ```bash
  curl -fsS --cacert ca-chain.crt --cert backup-client.crt --key backup-client.key \
    -X POST -H 'Idempotency-Key: manual-1' -H 'content-type: application/json' \
    -d '{"target":"all","kind":"full"}' https://<backup-host>:4090/v1/backups/trigger

  curl -fsS --cacert ca-chain.crt --cert backup-client.crt --key backup-client.key \
    -X POST -H 'content-type: application/json' -d '{"latest":true}' \
    https://<backup-host>:4090/v1/drills/run
  ```
- **Recovering from a bad migration**: Migrations are strictly forward-only. Restore a clean point-in-time snapshot (`latest` or `targetTime`) to a fresh PostgreSQL 18 cluster via `backup-daemon-rs`, verify the drill checks pass, and repoint PgBouncer/endpoints.
- **Control-host state backup & disaster recovery (`pgctl state`)**:
  - `DEPLOY_STATE_BACKUP_ENABLED=true` is default-on across all environments and non-bypassable in production (`AUTO_GENERATE_MISSING_SECRETS=true` is also hard-forbidden in production).
  - Every `pgctl up` seals `deploy.hydrated.env`, `pki/`, `known_hosts`, and `.pgctl-state/` into an `age`-encrypted `.tar.zst.age` bundle (`DEPLOY_STATE_BACKUP_PASSPHRASE`), writes it locally (`0600`), mirrors it to Google Drive (OAuth 2.0 via `pgctl state gdrive-auth` or Service Account JSON), and runs an 8-point scratch restore drill (**Stage 6b**) plus a live `backup-daemon-rs` full backup + scratch drill on `update` runs (**Stage 6c**).
  - To recover a lost control host: `pgctl state restore --env deploy/deploy.env --from-gdrive --latest`.

---

## 5. Provider Identity, Seeds & Documentation

| Concept | Values / rule |
| :--- | :--- |
| Execution plane | `LIVE` or `SANDBOX`; both deployed in every environment; separate databases/processes (`payment_gateway_prod`, `payment_gateway_sandbox`) |
| Provider source | `EMULATED_FAKE_RAILS` (always paired with `EMULATOR`) or `OFFICIAL_PROVIDER` (`SANDBOX` or `PRODUCTION`) |
| Production Live | official production providers only; no emulator or official-sandbox integrations |
| Production/non-testing Sandbox | emulated Fake Rails or official provider sandbox APIs (`OFFICIAL_PROVIDER`/`SANDBOX`) |
| Attested testing server (non-production) | `TESTING_SERVER=true` + deploy-signed Ed25519 attestation lets Live use emulated providers via normal integration; official sandbox Live also needs `ALLOW_OFFICIAL_SANDBOX_ON_LIVE=true` |
| Seed commands | `core-rs seed base` seeds reference data only (no blueprints); `core-rs seed sandbox-providers` (alias `seed fake-rails`) runs only on the Sandbox DB; `core-rs seed testing-live-providers` (alias `testing-live-emulators`) runs only on an attested non-production testing-server LIVE DB with `allow_fake_rails=true`, provisioning 20 emulated families in the LIVE plane; configure official providers normally and opt in to Live emulators with `SEED_TESTING_LIVE_EMULATORS=true` or `pgctl up --with-testing-live-emulator` |

The deploy orchestrator runs `seed sandbox-providers` against the Sandbox `DATABASE_URL` in Stage 13a after Nginx/Fake Rails and, only with explicit `SEED_TESTING_LIVE_EMULATORS=true` (or `pgctl up --with-testing-live-emulator`) on an attested non-production testing server, `seed testing-live-providers` into Live in Stage 13b; Stage 13c then runs `seed synthetic` after provider bootstrap (`RUN_SYNTHETIC_HISTORY_SEED=true`, `SYNTHETIC_SEED_PROFILE=COMPACT`, `SYNTHETIC_YEARS_SPAN=3.5` for the compact multi-year fixture). Both local launchers create/migrate/seed only the Sandbox plane; production validation refuses the Live emulator bootstrap and synthetic seed.

**Provider contracts / manuals:** 20 manifests under `provider-contracts/<provider>/v1/manifest.json` generate `docs/providers/**` (manuals + OpenAPI 3.1 + AsyncAPI 3.0), which the rebuilt Fake Rails tester portal bundles for browsing/download. Run `bun scripts/provider-contracts/build.ts --check` to validate manifests and detect drift; never hand-edit generated docs.

**Known provider residuals:** Fake Rails uses its dedicated PostgreSQL 18 store in deployed/local stacks (`FAKE_RAILS_STORE=postgres`; production refuses SQLite and embedded SQLite is kept only for explicit single-process development/tests), enforces generated manifest runtime contracts/auth, stores a persistent per-deployment RSA webhook key, and serves generated contracts/manuals/OpenAPI/AsyncAPI under `docs/providers`. The shared object-storage daemon keeps physically separate `live` and `sandbox` vault stores with plane-bound `pgos2` envelopes, distinct per-plane KEK keyrings and client certificate leaves (`object-storage-live-client`/`object-storage-sandbox-client`; production fails closed if the matching per-plane keyring is absent) and per-plane backup manifests/escrows (`OBJECT_STORAGE_PLANES=LIVE,SANDBOX`, `OBJECT_STORAGE_CLIENT_PLANES`, `OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX`); legacy `pgos1` files are readable only on LIVE. The tracked `deploy/deploy.env.example` and local launcher examples include the Fake Rails database/provider/SSL, webhook RSA key, testing-server and plane-isolation keys. Remaining gaps: official-provider sandbox and attested testing-server Live external certification are `BLOCKED_EXTERNAL` (no external credentials/hosts); no live multi-host deployment, two-host vault restore drill or automated live-stack browser journey is recorded on the current tree; the dedicated Fake Rails database is not a registered backup target (treat Sandbox/Fake Rails as rebuildable emulator state); upgrading a pre-schema-52 single shared vault requires the documented maintenance move/rebuild (`docs/runbooks/object-storage-operations-and-dr.md` §9); Testing-server policy convergence requires managed PostgreSQL (external databases fail closed). The Sandbox provider seed runs after service install and Nginx convergence (or against a temporary local Fake Rails process in launchers) because credential issuance calls the Fake Rails control API.

## 6. Local Development & Port Reference

- **Local 1-machine stack** (includes Mail Sink HTTP `:1080` / SMTP `:1025` and UAT Studio `:5299`):
  ```bash
  pgctl env init --preset single-server --out .local/dev.env
  pgctl --env .local/dev.env local up --profile full
  pgctl --env .local/dev.env local smoke
  pgctl --env .local/dev.env local down
  ```
- **Default Service Ports** (used for firewall/LB planning):
  - Public Nginx HTTPS: `443` (`merchant` + `checkout`), LAN Nginx HTTPS: `8443` (`admin`)
  - Edge BFFs (behind Nginx): `pg-admin-back` `4101`, `pg-merchant-back` `4102`, `pg-checkout-back` `4103`
  - Core mTLS APIs: `pg-core-back` `4000`, `pg-core-sandbox` `4005`
  - Storage & Daemons (private mTLS/TLS): `postgres` `5432`, `pgbouncer` `6432`, `redis` `6379`, `pg-backup-daemon` `4090`, `pg-object-storage` `4095`, `clamd` `3310`
  - Observability (private): `prometheus` `9090`, `alertmanager` `9093`, `grafana` `3000`
- 2026-12-23 (UAT redesign): documented the v2 The Part Wall UAT stages (13d `seed-uat` on stdin, 13e four root-owned `0400` credential files + inline env, no tracks), per-key explicit `UAT_*_PASSWORD`/`DEV_PASSWORD` resolution and the shared `CHECKOUT_PUBLIC_BASE_URL`/`CHECKOUT_FRONT_BASE_URL` derivation.
