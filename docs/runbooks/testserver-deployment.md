# Single-host test-server deployment (102.203.203.96)

Status: deployment runbook last verified on 2026-12-09 (`v0.1.0-831dcebc`, then schema 48 / 73 migrations); documentation updated 2026-12-17 for the provider redesign (current tree: schema 53 / 82 migrations, mandatory Fake Rails + Sandbox, explicit provider classification and testing-server attestation, and object-vault execution-plane isolation). This is a **test** environment and is not production-safe.

The stack is deployed by `pgctl up` from one `.env` document; the old PM2/`pg-local-stack`
layout is retired. The current host runs every tier, including the parallel Sandbox plane.

## Topology

| Tier | What runs | Where |
| :--- | :--- | :--- |
| Database | PostgreSQL 18.6, cluster `18/main`; Live, Sandbox, audit and log databases | `102.203.203.96:5432` (direct, no PgBouncer) |
| Cache | Redis 8 over TLS/ACL (`rediss://`) | `127.0.0.1:6379` |
| Core (Live) | `pg-core-back` (`core-rs`, mTLS) | `102.203.203.96:4000` |
| Core (Sandbox) | `pg-core-sandbox` (`core-rs`, mTLS, `EXECUTION_PLANE=SANDBOX`) | `102.203.203.96:4005` |
| Edges | `pg-admin-back`, `pg-merchant-back`, `pg-checkout-back` | `:4101`, `:4102`, `:4103` |
| Fake Rails | `pg-fake-rails-back` + tester portal (mandatory; dedicated PostgreSQL 18 database `payment_gateway_fake_rails`, role `gw_fake_rails`, provider auth/credentials, plane namespace) | `127.0.0.1:4104`, public `http://102.203.203.96:8444` (test-only HTTP; production requires HTTPS/TLS) |
| Backup | `pg-backup-daemon` (pg-native, mTLS) | `:4090` |
| Object vault | `pg-object-storage-daemon` (mTLS; one daemon with physically separate `live` and `sandbox` stores, `pgos2` plane-bound envelopes) | `:4095` |
| Portals | static SPA builds served by nginx | `https://admin-pg-dev.duckdns.org`, `https://merchant-pg-dev.duckdns.org`, `https://checkout-pg-dev.duckdns.org` |
| UAT Studio | Bun server + SQLite + mail sink | `127.0.0.1:5299`, public `https://uat-pg-dev.duckdns.org` |
| Mail sink | `scripts/local-mail-sink.py` | `127.0.0.1:1025` SMTP, `127.0.0.1:1080` inbox / UAT `/mail/` |

The Live and Sandbox cores share the Fake Rails emulator and the mTLS object-storage daemon, but each plane has a physically separate vault store (`<vault-root>/live` and `<vault-root>/sandbox`) addressed via `/v1/planes/{LIVE|SANDBOX}/...`. New blobs use `pgos2` with the plane bound in the AAD and a plane-derived KEK (HKDF-SHA256); backup manifests, escrows and restore drills are also per plane. Fake Rails keeps its own dedicated PostgreSQL 18 database and role (`payment_gateway_fake_rails` / `gw_fake_rails`, `FAKE_RAILS_STORE=postgres`) with provider authentication required, not an embedded SQLite file. The plane-scoped destructive orphan sweep is enabled on both cores (`OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED=true`), and the deploy renders `OBJECT_STORAGE_PLANES=LIVE,SANDBOX` and `OBJECT_STORAGE_CLIENT_PLANES` for the daemon; the backup daemon runs with `OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX`.

PostgreSQL is deliberately tuned for the 4 GiB host: `shared_buffers=1GB`,
`effective_cache_size=3GB`, `work_mem=8MB`, `maintenance_work_mem=256MB`,
`max_connections=150`. The deploy derives this from `PG_RAM_GB=4`; the values live in
`/etc/postgresql/18/main/postgresql.auto.conf`.

Application releases live in `/opt/pg/releases/<release>` with `/opt/pg/current` pointing at the
active one. Portal releases live in `/var/www/pg-{admin,merchant,checkout,fake-rails}/releases/<release>`
with the per-portal `current` symlink switched by nginx.

## Public URLs

| Portal | URL | Certificate |
| :--- | :--- | :--- |
| Admin | `https://admin-pg-dev.duckdns.org` | Let's Encrypt (admin vhost) |
| Merchant | `https://merchant-pg-dev.duckdns.org` | Let's Encrypt (SAN) |
| Checkout | `https://checkout-pg-dev.duckdns.org` | Let's Encrypt (SAN) |
| UAT Studio | `https://uat-pg-dev.duckdns.org` | Let's Encrypt (basic auth) |
| Fake Rails tester | `http://102.203.203.96:8444` | HTTP (test-only; production requires HTTPS/TLS + narrow allowlist + explicit secrets) |

The merchant certificate covers `merchant-pg-dev`, `checkout-pg-dev`, `admin-pg-dev` and
`uat-pg-dev`; the admin/checkout/uat certificates also exist individually. Renewal is the
pgctl-managed `pg-certbot-renew.timer` (03:00 and 15:00, reload hook validated with `nginx -t`).

## Source of truth

`deploy/deploy.testserver.env` (operator machine, mode 0600, git-ignored) is the single source of
truth. It includes the target host, SSH and sudo material, domains, TLS, PostgreSQL/Redis,
object vault, pg-native backups, Fake Rails, seeds, UAT/mail sink, and:

```dotenv
SANDBOX_ENABLED=true
SANDBOX_DB_NAME=payment_gateway_sandbox
PGBOUNCER_ENABLED=false
PG_RAM_GB=4
PG_MAX_CONNECTIONS=150
PG_WORK_MEM_MB=8
```

`deploy/.pgctl-state/pg-testserver/` holds the generated secrets (`secrets.env`, `secrets.age`),
the internal PKI, checkpoints and the compiled plan. Losing it invalidates the DB passwords,
the object-storage KEK and the internal CA. The Fake Rails store is configured with
`FAKE_RAILS_STORE=postgres` (default), `FAKE_RAILS_DB_NAME=payment_gateway_fake_rails`,
`FAKE_RAILS_DB_USER=gw_fake_rails`, its own database password secret, and
`FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true` plus provider API key/secret references; `pgctl` provisions
the database/role, constructs `FAKE_RAILS_DATABASE_URL`, and delivers the credentials to the
Fake Rails unit through systemd `LoadCredential`. Testing-server attestations bind the deployment
name, environment and `TESTING_SERVER_CONFIG_FINGERPRINT`; rotation may overlap public keys via
`TESTING_SERVER_ATTESTATION_PUBKEYS` and `TESTING_SERVER_ATTESTATION_KEY_IDS`, and core health
re-checks expiry continuously.

## Fresh deploy

```bash
# Local preflight and plan (no remote mutations)
backend-rs/target/release/pgctl config validate --env deploy/deploy.testserver.env
backend-rs/target/release/pgctl plan --env deploy/deploy.testserver.env

# Build the release locally, then run the 16-stage deploy
PGCTL_SKIP_BOOTSTRAP=1 ./deploy/deploy.sh deploy/deploy.testserver.env \
  --fresh --force-fresh --accept-new-host-keys --with-portals --with-uat --yes
```

The deploy provisions PostgreSQL/Redis/object storage/backups, applies Live and Sandbox
migrations, seeds base data, creates dev users, deploys the portals/UAT and runs
`pg-certbot-renew.timer` and the mail sink. **Provider seeding note:** since 2026-12-17 `core-rs seed base` no longer seeds provider blueprints and `seed sandbox-providers` (alias `seed fake-rails`) only runs against the SANDBOX database. On an attested non-production testing server, explicit `SEED_TESTING_LIVE_EMULATORS=true` (or `pgctl up --with-testing-live-emulator`) runs `seed testing-live-providers` against Live in Stage 13b; Stage 13a provides the 20-family Sandbox seed and Stage 13c runs the synthetic seed after Nginx/provider bootstrap. For a fresh local testing-server history set `TESTING_SERVER=true`, `SEED_TESTING_LIVE_EMULATORS=true`, `RUN_SYNTHETIC_HISTORY_SEED=true`, `SYNTHETIC_SEED_PROFILE=COMPACT` and `SYNTHETIC_YEARS_SPAN=3.5`; production refuses both Live emulator bootstrap and synthetic seeding. A fresh run refuses a host with existing data unless
`--force-fresh` is passed; the wipe takes a pre-clean dump under `/var/lib/pg-backup/pre-wipe-backups`.

## Redeploy after a code change

```bash
PGCTL_SKIP_BOOTSTRAP=1 ./deploy/deploy.sh deploy/deploy.testserver.env \
  --update --accept-new-host-keys --with-portals --with-uat --yes
```

Use `--skip-build` when the Rust binaries and portal `dist/` directories are already current.
`--only=admin,merchant,portals,nginx` deploys only the portals/edge vhosts.

### Fast redeploy (development only)

For rapid iteration on this test box, `--fast` compiles only the changed release binaries and
portals, skips unchanged infrastructure/storage/unit/migration stages, delta-uploads with
`zstd -1`, restarts the changed units directly and runs a filtered 10 s smoke check:

```bash
# Changed tiers only (git diff + working-tree scope), no pre-migration backup/watch
./deploy/deploy.sh deploy/deploy.testserver.env --fast --accept-new-host-keys --yes

# Force every enabled tier (still fast compilation/upload/activation, no archive/SBOM)
./deploy/deploy.sh deploy/deploy.testserver.env --fast --no-auto-scope --yes

# Also re-run the idempotent seeding
./deploy/deploy.sh deploy/deploy.testserver.env --fast --with-seed --yes

# Promotion back to production-optimized artifacts
./deploy/deploy.sh deploy/deploy.testserver.env --update --accept-new-host-keys --yes
```

Rules and expectations:

- The first `--fast` run after a regular deploy has no baseline and builds every enabled role once;
  it then records `.pgctl-state/pg-testserver/fast-deploy-state.json`.
- `--fast` is refused on production and with `--fresh`/`--force-fresh`/`--rotate-certs`; run a
  regular deploy for initial provisioning or PKI rotation.
- A host whose `/var/lib/pgctl/state.json` was never bootstrapped is refused.
- `pgctl status --env deploy/deploy.testserver.env` shows `[FAST-DEV]` while the target runs
  fast-deploy artifacts; the next regular deploy removes the badge.
- `--fast-include-infra` re-runs bootstrap/firewall/storage/aux/nginx even when the config hash is
  unchanged (for example after a host-package change).

## Sandbox plane

- `payment_gateway_sandbox` is owned by `gw_core_user` and stamped
  `system_execution_plane.plane = SANDBOX`; it carries the current migration history (82 migrations/schema 53 on the current tree; the live host was last deployed at schema 48/73) and the same reference catalog as Live, plus Sandbox provider classifications when `seed sandbox-providers` has run.
- `pg-core-sandbox` runs on `:4005` with the KMS/object-vault and scoped Fake Rails control/seeder credentials; the Live core receives no Fake Rails environment/credentials. Fake Rails and the Sandbox core are mandatory services in the deploy plan (`MANDATORY_SERVICE_MISSING` refusal otherwise); `testing_server`/`allow_official_sandbox_on_live` and the Ed25519 attestation are non-production controls (production refuses them).
- The admin, merchant and checkout edges receive
  `SANDBOX_CORE_BACK_URLS=https://102.203.203.96:4005`; the checkout edge routes `sbx_` links to
  the Sandbox core.
- Portals read `sandboxEnabled` from `/runtime-config.js`; because the Sandbox plane is mandatory the deploy renders it enabled for the current tree (the portal guard remains fail-closed defensively).
- Demo data: the dev merchant has `Sandbox Primary LYD Wallet` (3,000.00 LYD), one application,
  three `sbx_` links and 20 seeded payments. `POST /api/v1/merchant/sandbox/seed-demo` and
  `/seed-history` recreate/refresh it.

## UAT

UAT Studio 2.0.0 is **The Part Wall** (non-production only): loopback service on
`127.0.0.1:5299` behind Nginx basic auth (`UAT_STUDIO_BASIC_AUTH_USER`,
`UAT_STUDIO_BASIC_AUTH_PASSWORD` in the deploy env) on the public UAT vhost (`:8448`). It serves
**42 screens** (Home, Case A prep + 7 actions, Case B prep + B0–B4, Areas + A01–A18 including the
A13 vault page, Data Lab + 3 action pages, States, Help, Reset, Notes), **40 read-only verifiers**
(`PASSED`/`FAILED`/`BLOCKED`/`NOT_VERIFIED`) and **3 Data Lab actions**
(`prepare-case-a`, `reset-case-a`, `find-case-b`) with live preflight, exact confirmation phrases
for the two mutating actions and redacted logs. Arabic chrome (EN↔AR with RTL) covers header,
navigation, buttons, fold titles, state labels and progress/reset/jump/not-found copy; the
tutorial body stays English. SQLite state is `UAT_DB_PATH` (default
`/var/lib/pg-uat/uat-studio.sqlite`, schema v2: `uat_sessions`, `uat_progress`,
`uat_session_state`, `uat_verification_logs`, `uat_action_logs`). It is not a payment service and
never performs the behaviour under test.

| Field | Value |
| :--- | :--- |
| UAT Studio | `https://uat-pg-dev.duckdns.org` (Nginx basic auth; loopback `127.0.0.1:5299`) |
| Admin | `https://admin-pg-dev.duckdns.org` |
| Merchant | `https://merchant-pg-dev.duckdns.org` |
| Checkout | `https://checkout-pg-dev.duckdns.org` |
| Fake Rails | `http://102.203.203.96:8444` (`https://127.0.0.1:8447/ready` proxied JSON readiness) |
| Cores | `https://102.203.203.96:4000`, `https://102.203.203.96:4005` |
| Vault / backup | `https://102.203.203.96:4095`, `https://102.203.203.96:4090` |
| Mail | `https://uat-pg-dev.duckdns.org/mail/` |

Deployment env for the v2 UAT: `UAT_STUDIO_ENABLED=true`, `UAT_STUDIO_DOMAIN`, basic auth user and
password, `UAT_ALLOWED_HOSTS` (must include the public host when used), optional
`UAT_PUBLIC_ORIGIN`, optional `UAT_LAB_MERCHANT_ID`, the four identity emails
(`UAT_DATA_LAB_EMAIL`, `UAT_OPERATOR_EMAIL`, `UAT_VERIFIER_EMAIL`, `UAT_CASE_B_OWNER_EMAIL`) and the
four password secret refs `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`,
`UAT_VERIFIER_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD`. Each password resolves per key from its
explicit ref, else `DEV_PASSWORD` in non-production; a present explicit ref that cannot be resolved
is an error naming only the key/ref, and if neither source exists `pgctl` prints `[INPUT_REQUIRED]`
and stops. **A non-empty `UAT_STUDIO_TRACKS` is rejected by v2 validation** — remove
`UAT_STUDIO_TRACKS` from the operator deploy env; there is no `/api/runs` or track API any more and
the old per-tester runs are not recreated. `pgctl up` always runs Stage 13d `core-rs admin seed-uat`
(stdin-only password env, own `"seed-uat"` marker; seeds four fixture accounts: `uat.operator@pg.dev`,
`uat.datalab@pg.dev`, `uat.verifier@pg.dev`, `uat.caseb.owner@uat.local`), then Stage 13e uploads
the four root-owned `0400` credential files under `/etc/pg/credentials/pg-uat-studio/`, installs
`pg-uat-studio.service` with inline non-secret env (no `config.env`/`EnvironmentFile`), rebuilds the
bundle and restarts `pg-uat-studio` plus `pg-mail-sink`. The current UAT release identifier is the
one recorded in the latest deployment entry of `project-design/TRACKER.md`; the SQLite state file is
preserved across UAT releases.

The pre-checkout public origin (`CHECKOUT_FRONT_BASE_URL`) used by checkout return redirects is
derived by the shared rule: optional explicit `CHECKOUT_PUBLIC_BASE_URL` override → `checkout.public_host`
when TLS or staging/production → planned checkout listener (local development plain HTTP renders
`http://127.0.0.1:8083`; never `checkout.pg.lan`/`:5103`).

## Health and smoke

```bash
sudo systemctl status pg-core-back pg-core-sandbox pg-admin-back pg-merchant-back \
  pg-checkout-back pg-fake-rails-back pg-backup-daemon pg-object-storage-daemon \
  pg-uat-studio pg-mail-sink nginx postgresql@18-main redis-server --no-pager

# Public portals
for u in https://admin-pg-dev.duckdns.org https://merchant-pg-dev.duckdns.org \
         https://checkout-pg-dev.duckdns.org https://uat-pg-dev.duckdns.org; do
  curl -fsS -o /dev/null -w "$u %{http_code}\n" "$u"
done
curl -fsS -o /dev/null -w 'fake-rails %{http_code}\n' http://102.203.203.96:8444/health

# mTLS endpoints from the operator PKI (core, vault, backup)
PKI=deploy/.pgctl-state/pg-testserver/pki
curl -sS --cacert "$PKI/internal-ca.crt" --cert "$PKI/pg-client.crt" \
  --key "$PKI/pg-client.key" https://102.203.203.96:4000/health
curl -sS --cacert "$PKI/internal-ca.crt" --cert "$PKI/object-storage-client.crt" \
  --key "$PKI/object-storage-client.key" https://102.203.203.96:4095/v1/health
curl -sS --cacert "$PKI/internal-ca.crt" --cert "$PKI/backup-client.crt" \
  --key "$PKI/backup-client.key" https://102.203.203.96:4090/health

# UAT health (server-local loopback; expect version 2.0.0, schemaVersion 2,
# dbPath /var/lib/pg-uat/uat-studio.sqlite and summary 42/18/18/3/40)
curl -fsS http://127.0.0.1:5299/api/health
```

Last verified: full backup `a7047f30-4307-48b7-857d-65440a060e54` PASSED (50,570,716 bytes;
local repo, Redis and 614 object-vault blobs); latest restore drill
`b7e17396-c5b2-4da3-9267-1c4d13bc433c` PASSED (65,177 journal lines, `0.0000` drift, 0 shard
mismatches, 0 broken audit links, 614 restored objects, 10/10 decrypted samples).

## Test accounts

All use the password supplied in the deployment request. Admin accounts have `COMPLIANCE`/`MLRO`
roles, MFA off, maker + checker and the full admin authority set.

| Portal | Email |
| :--- | :--- |
| Admin | `alaa@pg.dev`, `ayoub@pg.dev`, `moatasem@pg.dev`, `salem@pg.dev` |
| Admin (security) | `security@pg.dev`, `security-2@pg.dev` (`SECURITY_ADMIN`, MFA off; created with `core-rs admin create --no-mfa`) |
| Admin (security checker) | `security-checker@pg.dev` (`SECURITY_ADMIN`, MFA off; the different checker for user activation and MFA-disabling approvals) |
| Admin (dev) | `dev-admin@payment-gateway.local`, `dev-checker@payment-gateway.local` |
| Merchant | `dev-merchant@payment-gateway.local` |
| Fake Rails tester | `tester_admin` (same dev password) |

Staff invitations keep the four-eyes rule: accepting an invitation stores the invitee's own
password and optional phone and clears the invitation token, but the account stays `INVITED`
until a **different** `SECURITY_ADMIN` approves activation. The Admin Users screen shows
`Invitation accepted`, `Password set` and `Activation pending`; use **Request activation** or set
the status to `ACTIVE` in the access form, then approve the resulting request as
`security-checker@pg.dev`. Resending the invitation is only offered before acceptance.

## Known test-environment caveats

- The admin portal is intentionally public at `https://admin-pg-dev.duckdns.org`; restore a
  private allowlist if the box ever holds real data. MFA is off for the seeded test accounts.
- PgBouncer is disabled on this co-located host (`PGBOUNCER_ENABLED=false`); production and
  multi-host deployments keep the pooler.
- `KYB_SCANNER_MODE=eicar`; a real ClamAV daemon is not installed on the 4 GiB test host.
- The Fresh deploy's admin/merchant login rate limiter is per address (10 attempts/15 minutes).
  Restart `pg-admin-back` to clear the in-memory bucket, or wait for the window.
- The Sandbox “sync from Live” UI is a reference-data synchronization path; the deploy keeps the
  sandbox catalog fresh, but operator-customised Live reference data is not automatically copied.

- 2026-12-17 — runbook updated for mandatory Fake Rails/Sandbox, provider classification/testing-server policy, schema 53/82 migrations, the dedicated Fake Rails PostgreSQL store (`FAKE_RAILS_STORE=postgres`, `FAKE_RAILS_DB_*`, provider auth), attestation fingerprint/rotation fields, object-vault plane isolation (`pgos2`, `/root/{live,sandbox}`, per-plane backup manifests/escrows and KEKs) and the wired Sandbox provider seed stage (`pgctl up` and local launchers run `seed sandbox-providers` on the Sandbox database after Fake Rails is ready).
- 2026-12-20 — testing-server Live emulator bootstrap (`core-rs seed testing-live-providers`, alias `testing-live-emulators`), explicit `SEED_TESTING_LIVE_EMULATORS=true`/`--with-testing-live-emulator` opt-in with production/testing-server validation, Stage 13a/13b/13c ordering, plane-scoped Fake Rails handshake/bulk seed, verified-attestation synthetic seeder with emulated baseline pre-flight and HTTP/internal-CA HTTPS sync; `pgctl verify` requires 20 Live emulated families/routes/LIVE credentials when enabled and zero otherwise.
- 2026-12-23 — UAT section updated for UAT Studio 2.0.0 The Part Wall (42 screens, 40 read-only verifiers, 3 Data Lab actions `prepare-case-a`/`reset-case-a`/`find-case-b`, loopback session/CSRF server, SQLite v2 `/var/lib/pg-uat/uat-studio.sqlite`, Stage 13d `seed-uat` + Stage 13e root-owned `0400` LoadCredential files/inline env, `UAT_STUDIO_TRACKS` rejected, no `/api/runs` probe) and the shared `CHECKOUT_FRONT_BASE_URL` derivation (`CHECKOUT_PUBLIC_BASE_URL` optional override, local `http://127.0.0.1:8083`).
