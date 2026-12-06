# Single-host test-server deployment (102.203.203.96)

Status: deployed and verified on 2026-12-03.
Stack: Rust/ntex (`backend-rs/`), PostgreSQL 18, Redis/Valkey, nginx + Let's Encrypt.
This is a **test** environment. It is not production-safe.

## Topology

| Tier | What runs | Where |
| :--- | :--- | :--- |
| Database | PostgreSQL 18 (`postgresql@18-main`), Live/Sandbox/Audit/Log databases | `127.0.0.1:5432` |
| Cache | Redis/Valkey (`redis-server`) | `127.0.0.1:6379` |
| Core | Live + Sandbox `core-rs` (mTLS) | `127.0.0.1:4000`, `127.0.0.1:4005` |
| Edges | `admin-edge`, `merchant-edge`, `checkout-edge` | `127.0.0.1:4101-4103` |
| Fake Rails | `fake-rails-rs` + tester portal | `127.0.0.1:4104`, public `http://102.203.203.96:8444` |
| Backup | `backup-daemon-rs` (pg-native) | `127.0.0.1:4090` (mTLS) |
| Object vault | `object-storage-daemon-rs` | `127.0.0.1:4095` (mTLS) |
| Portals | static SPA builds served by nginx | `443` |
| UAT Studio | Bun server + SPA | `127.0.0.1:5299`, public `https://uat-pg-dev.duckdns.org` |
| Mail sink | `scripts/local-mail-sink.py` (SMTP + inbox) | `127.0.0.1:1025`, `127.0.0.1:1080` |

Application directory: `/opt/pg/app` (user `pgdeploy`).
Supervisor: `pg-local-stack.service` runs `pgctl local up --profile full`.
Portals/UAT/mail: `pg-local-uat-studio.service`, `pg-local-mail-sink.service`; the SPA
portals are served directly by nginx from `*/dist`.

## Public URLs

| Portal | URL | Certificate |
| :--- | :--- | :--- |
| Admin | `https://admin-pg-dev.duckdns.org` | Let's Encrypt SAN |
| Merchant | `https://merchant-pg-dev.duckdns.org` | Let's Encrypt SAN |
| Checkout | `https://checkout-pg-dev.duckdns.org` | Let's Encrypt SAN |
| UAT Studio | `https://uat-pg-dev.duckdns.org` | Let's Encrypt SAN |
| Fake Rails tester | `http://102.203.203.96:8444` | HTTP (by agreement) |

The SAN certificate is `/etc/letsencrypt/live/merchant-pg-dev.duckdns.org/` and covers all four
names. Renewal is certbot's systemd timer; the deploy hook runs `nginx -t` before reloading.

## First-run order (already executed)

1. Wipe the old PostgreSQL cluster, Redis data and the old `/var/www/pg-*`, `/opt/pg-*`,
   PM2/systemd units and nginx `pg-*` vhosts.
2. Install packages, configure PostgreSQL/Redis, create roles/databases.
3. `pgctl pki dev` (local PKI) and copy `.local/certs` to the host.
4. `pgctl config import` → `pgctl.toml` + `secrets.env`, then validate/plan.
5. `pgctl deploy --strategy local-build --no-build --no-restart --with-portals --with-uat`
   (builds locally and copies the stripped binaries, `share/db`, portals and UAT).
6. `core-rs migrate deploy` for Live and Sandbox, `migrate audit deploy`, `migrate log deploy`.
7. Grant `pgw_app`/`pgw_worker_rt` to `pgw_app_login` and `BYPASSRLS` (local test shortcut).
8. Start `pg-local-stack`, then `seed base`, `seed fake-rails`, and
   `seed synthetic --profile COMPACT`.
9. Create the dev/admin users.
10. Start the mail sink and UAT, install nginx vhosts and the SAN certificate.

## Redeploy after a code change

The deployment engine's default strategy builds locally and copies the artifacts. The server
does not need a Rust toolchain:

```bash
cd /home/salem/payment-gateway-monolith
PGCTL_SUDO_PASSWORD='<sudo password>' \
  backend-rs/target/release/pgctl deploy \
    --file .local/pgctl-test/pgctl.toml \
    --known-hosts .local/pgctl-test/known_hosts \
    --with-portals --with-uat --execute
```

`--no-restart` copies without starting the stack (use it for a first migration/seed run).
`--strategy remote-build` uploads `backend-rs/` and compiles on the host instead.

## Health and smoke

```bash
sudo systemctl status pg-local-stack pg-local-uat-studio pg-local-mail-sink --no-pager
sudo journalctl -u pg-local-stack -n 100 --no-pager
tail -f /opt/pg/app/.local/pgctl-local/logs/pg-core-back.log

# loops are loopback; use the client certificates for core/backup/vault
C=/opt/pg/app/.local/certs
curl -s --cacert $C/internal-ca.crt --cert $C/pg-client.crt --key $C/pg-client.key \
  https://127.0.0.1:4000/health
curl -s --cacert $C/internal-ca.crt --cert $C/object-storage-client.crt \
  --key $C/object-storage-client.key https://127.0.0.1:4095/v1/health
curl -s --cacert $C/internal-ca.crt --cert $C/backup-client.crt \
  --key $C/backup-client.key https://127.0.0.1:4090/health

# UAT probe: 15/15 expected
curl -sS -X POST http://127.0.0.1:5299/api/runs/run-local-default/probe \
  -H 'content-type: application/json' -d '{}'
```

Backups: full weekly / delta daily, restore drill weekly, repository under
`/opt/pg/app/.local/pgctl-local/backup/repo`, encrypted with `BACKUP_ENCRYPTION_KEY_HEX`.

## Files to back up (persist the deployment)

Treat these as the deployment's state. Losing the CA, KEK/keyring, or DB passwords makes
existing encrypted data unrecoverable.

| Path | Why |
| :--- | :--- |
| `deploy/deploy.env.testserver.local` (operator machine, mode 600) | all inputs and generated secrets (git-ignored) |
| `.local/pgctl-test/pgctl.toml`, `.local/pgctl-test/secrets.env`, `.local/pgctl-test/known_hosts` | local generated state used by redeploys |
| `/opt/pg/app/.local/pgctl-local/pgctl.toml` | desired state on the server |
| `/opt/pg/app/.local/pgctl-local/secrets.env` | all secret values resolved by services |
| `/opt/pg/app/.local/pgctl-local/migrate.env` | owner/audit/log URLs and seed/object-storage environment |
| `/opt/pg/app/.local/pgctl-local/uat.env` | UAT database URLs |
| `/opt/pg/app/.local/pgctl-local/release.json` | deployed release id |
| `/opt/pg/app/.local/certs/` | internal CA, intermediate, all client/server keys |
| `/opt/pg/app/.local/pgctl-local/backup/` | encrypted pg-native repository, catalog, WAL spool |
| `/opt/pg/app/.local/pgctl-local/object-storage/` | encrypted shared object vault (KYB, reconciliation, reports) |
| `/opt/pg/app/.local/pgctl-local/uat-studio.sqlite` | UAT progress (optional, regenerable) |
| `/etc/letsencrypt/` | public Let's Encrypt certificate and renewal configuration |
| `/etc/nginx/sites-available/pg-test.conf` | public and loopback vhosts |
| `/etc/systemd/system/pg-local-{stack,mail-sink,uat-studio}.service` | supervisors |
| PostgreSQL dumps of Live/Sandbox/Audit/Log | data backup outside the encrypted repository |

Critical secret values inside `secrets.env`/`deploy.env.testserver.local`:
`KMS_MASTER_KEY`, `PG_DB_PASSWORD`, `PG_APP_PASSWORD`, `PG_REPLICATION_PASSWORD`,
`AUDIT_DB_PASSWORD`, `LOG_DB_PASSWORD`, `REDIS_PASSWORD`, `BACKUP_ENCRYPTION_KEY_HEX`,
`OBJECT_STORAGE_KEK_KEYRING`, `FAKE_RAILS_ADMIN_PASSWORD`, `FAKE_RAILS_JWT_SECRET`,
`FAKE_RAILS_SEEDER_TOKEN`, `FAKE_RAILS_CONTROL_TOKEN`.
The `pgctl pki dev` CA and the object/backup keys are **not** in the database dump; back them
up separately.

## GitHub Actions deploys and PKI

The fresh workflow runs on an ephemeral runner. The internal CA is long-lived state, so the
workflow restores it from the repository secret `DEPLOY_PKI_TAR` and fails closed at preflight if
the target already has a different CA. Do not generate a new CA per run: that invalidates every
existing client certificate and the next deploy with the old local PKI fails with
`invalid peer certificate: BadSignature`.

Create or refresh the secret from the operator PKI:

```bash
./scripts/pki-export-secret.sh deploy/pki --out /tmp/pki.b64
# GitHub -> Settings -> Secrets and variables -> Actions -> DEPLOY_PKI_TAR
# paste the single line, then remove /tmp/pki.b64
```

`rotate_certs=true` on the workflow is the only intentional way to replace the CA; it reissues
every leaf and should be used only for recovery. The workflow also forces
`AUTO_GENERATE_MISSING_SECRETS=false`, so KMS/KEK/backup/database keys must be present in
`DEPLOY_ENV`; otherwise the run stops before mutation instead of creating keys that die with the
runner.

`deploy/deploy.env.testserver.local` is operator-local: it is untracked and mode 0600. If an older
copy was ever committed, treat every secret in it as exposed and rotate it.

## Test accounts

All use the password supplied in the deployment request. Admin accounts have `COMPLIANCE`/`MLRO`
roles, MFA off, maker + checker and the full admin authority set.

| Portal | Email |
| :--- | :--- |
| Admin | `alaa@pg.dev`, `ayoub@pg.dev`, `moatasem@pg.dev`, `salem@pg.dev` |
| Admin (dev) | `dev-admin@payment-gateway.local`, `dev-checker@payment-gateway.local` |
| Merchant | `dev-merchant@payment-gateway.local` |
| Fake Rails tester | `tester_admin` (password in `secrets.env`) |

## Known follow-ups

- The admin portal is intentionally public at `https://admin-pg-dev.duckdns.org`; the admin
  edge `LAN_ALLOWED_CIDRS` was opened to `0.0.0.0/0,::/0` for this test deployment. Restore a
  private allowlist if the box ever holds real data.
- `pgw_audit_writer`/`pgw_log_writer` were not created (owner roles write the audit/log
  databases). The migration logs this as a notice, not a failure.
- A `COMMUNICATION_UNCONFIGURED` P2 case can be raised when a seeded merchant notification has
  no encrypted recipient address. The email channel and Mail sink are configured (merchant
  sign-in and verification work); the case is seed-data noise and can be acknowledged.
- The UAT DNS record was corrected to `102.203.203.96` on 2026-12-03; local resolvers may cache
  the old address until the 60 s TTL expires.
- ClamAV was not installed; `KYB_SCANNER_MODE=eicar` is the test scanner.
- The deployment uses `PGBOUNCER_ENABLED=false`; add PgBouncer and the `pgw_session` alias before
  any production use.
