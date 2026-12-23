# Test environment facts (Phase 0 mapper)

Captured: 2026-12-22 ~19:53–20:02 UTC (21:53–22:02 EET) on host `MoHANED` (WSL2, Linux 6.6.87.2-microsoft-standard-WSL2).
Deployed host == this workspace host: `DEPLOY_NAME=payment-gateway-local-test`, `DEPLOY_ENV=development`, `TESTING_SERVER=true`; all nodes in `deploy/deploy.local.env` are `127.0.0.1`. No production host was touched. No secrets are written in this file.

**Mutation warning:** other concurrent Phase 0 sessions are changing the live test databases while this map was taken. Observed during the mapping window: `uat.operator@pg.dev` was invited/accepted at 19:56:54–19:57:06Z; a Sandbox demo workspace was seeded at 19:58:19Z; Fake Rails accounts went 100 → 202; UAT action logs went 88 → 89. Counts below are point-in-time unless stated.

## 1. Git commit under test and deployed release identity

| Item | Evidence |
|---|---|
| Repo HEAD | `git rev-parse HEAD` → `135f15703eedee424b5fc6adb7af67c6869f80b0`; `git log -1` → `135f1570 2026-12-22 09:39:24 +0200 updates` |
| Deployed release | `/opt/pg/current -> /opt/pg/releases/v0.1.0-e16019f1`; `manifest.json`: `version: v0.1.0`, `commit: e16019f1`, `target: x86_64-linux`, `built_at_unix: 1797770811` (= 2026-12-20 14:46:51 EET) |
| Deployed commit | `e16019f17baac1cfbdc6123455d3dcdcbf1b7729` (`2026-12-20 10:07:31 +0200 updates`); `git merge-base --is-ancestor e16019f1 HEAD` → yes. **Deployed is older than repo HEAD by 1 commit** (69 files changed in `git diff --stat e16019f1..HEAD`). |
| Changes in repo after deployed commit | Includes backend code: `backend-rs/crates/pg-deploy-config/*`, `pg-deploy-plan/{firewall,nginx}.rs`, `pg-egress/src/executor.rs`, `pg-flow-engine/src/adapters/egress.rs`, `core-rs` seed/synthetic_seed + `seed/sandbox_providers.rs`, `fake-rails-rs/src/portal.rs`, `pgctl` build/orchestrate/release/verify/service_uat, plus docs/tests. **No `uat-studio/**` or portal source changes** in that diff. |
| UAT release | `/opt/pg-uat/current -> /opt/pg-uat/releases/v0.1.0-e16019f1`; contains 21 files: `uat-studio/{catalog,dist,server,package.json}` + `scripts/local-mail-sink.py`. `diff -rq` of deployed `catalog`, `server`, `dist` and `local-mail-sink.py` against repo HEAD printed no differences. UAT `package.json` version `1.0.0`. |
| Release binary set | `/opt/pg/releases/v0.1.0-e16019f1/bin`: `admin-edge`, `backup-daemon-rs`, `checkout-edge`, `core-rs`, `fake-rails-rs`, `merchant-edge`, `object-storage-daemon-rs`, `wal-fetch`. **`pgctl` is NOT shipped in the release**; repo has `backend-rs/target/release/pgctl` (v0.1.0, 2026-12-20 14:39). `core-rs` release binary SHA-256 equals repo `target/release/core-rs` (`1fecca89…`). |

### Service identity / health

| Service | Unit / binary | State / started | Health evidence |
|---|---|---|---|
| Core Live | `pg-core-back.service`, `User=pgcore`, `/opt/pg/current/bin/core-rs serve` (process path `/opt/pg/services/pg-core-back/current/bin/core-rs`, symlink → release e16019f1) | active; started 2026-12-20 14:53:28 EET | mTLS `127.0.0.1:4000/health` not directly verified (no valid client cert accessible); loopback readiness `http://127.0.0.1:24000/health` → 200 `{"status":"ok","release":"v0.1.0-e16019f1"}`. Admin BFF `/api/v1/admin/stats/overview` returns data through it. |
| Core Sandbox | `pg-core-sandbox.service`, `/opt/pg/services/pg-core-sandbox/current/bin/core-rs serve` | active; started 2026-12-20 14:53:35 EET | mTLS `127.0.0.1:4005/health` not directly verified; readiness `http://127.0.0.1:24005/health` → 200 release `v0.1.0-e16019f1`; admin `/api/v1/admin/sandbox/overview` → 200, `plane: SANDBOX`. |
| Admin edge | `pg-admin-back.service`, `/opt/pg/current/bin/admin-edge serve` | active; 14:53:19 EET | `http://127.0.0.1:4101/health` → 200 `{"status":"ok","service":"admin-back","release":"v0.1.0-e16019f1","commit":"unknown",...}`; readiness `24101/health` → release e16019f1. |
| Merchant edge | `pg-merchant-back.service`, `/opt/pg/current/bin/merchant-edge serve` | active; 14:53:40 EET | `http://127.0.0.1:4102/health` → 200 release e16019f1, `commit:"unknown"`; readiness `24102/health` → e16019f1. |
| Checkout edge | `pg-checkout-back.service`, `/opt/pg/current/bin/checkout-edge serve` | active; 14:53:23 EET | `http://127.0.0.1:4103/health` → 200 release e16019f1, `commit:"unknown"`; readiness `24103/health` → e16019f1. |
| Fake Rails | `pg-fake-rails-back.service`, `/opt/pg/current/bin/fake-rails-rs serve` | active; 14:53:41 EET | `4104/health` and `https://127.0.0.1:8447/health` → 200 `{"status":"ok","service":"fake-rails-back","release":"0.1.0","commit":"unknown","storeMode":"postgres","schemaVersion":5,"executionPlane":"SANDBOX","ready":true}`. |
| Object storage daemon | `pg-object-storage-daemon.service`, `/opt/pg/current/bin/object-storage-daemon-rs serve` | active; started **12:44:33 EET** | mTLS `https://127.0.0.1:4095/v1/health` not directly verified. Admin `/api/v1/admin/object-storage/summary` → 200, `health.ok=true`, `mode REMOTE_MTLS`, latency 3.79 ms, 608 ACTIVE objects. **Running process predates release binary mtime 14:46:51 EET; running binary hash NOT VERIFIED.** |
| Backup daemon | `pg-backup-daemon.service`, wrapper `/usr/local/libexec/pg-backup-daemon-start` → `/opt/pg/current/bin/backup-daemon-rs serve` | active; started **12:44:38 EET** | Admin `/api/v1/admin/system/backups/overview` → 200, `configured=true`, `daemonReachable=true`, `healthy=true`, engine `pg-native`, targets healthy. **Process also predates release binary mtime; running binary hash NOT VERIFIED.** |
| UAT Studio | `pg-uat-studio.service`, `User/Group=pguat`, `/usr/local/bin/bun run server/index.ts`, cwd `/opt/pg-uat/current/uat-studio` | active; 14:53:13 EET | `http://127.0.0.1:5299/api/health` → 200 `ok:true`, `version:1.0.0`, `dbPath:/var/lib/pg-uat/uat-studio.sqlite`, catalog 18 acts / 80 steps / 550 checks / 27 data actions / 145 routes. |
| Mail sink | `pg-mail-sink.service`, `DynamicUser=true`, `/usr/bin/python3 /opt/pg-uat/current/scripts/local-mail-sink.py --smtp-host 127.0.0.1 --smtp-port 1025 --http-host 127.0.0.1 --http-port 1080` | active; 14:53:14 EET | `http://127.0.0.1:1080/` → 200 HTML ("Local mail sink", in-memory); 18 messages at 20:00Z. SMTP `127.0.0.1:1025`. |

## 2. Services, ports, URLs, nginx roots, auth gates

`ss -ltn` confirmed listening sockets: `127.0.0.1:{4000,4005,4090,4095,4101,4102,4103,4104,5299,5432,6379,1025,1080,24000,24005,24101,24102,24103}` and `0.0.0.0`/`[::]` nginx `{8080,8082,8083,8085,8086,8447,8448}` (plus unrelated SSH `2222`). There are stray test clusters from earlier work not wired to the deployed env: PostgreSQL `127.0.0.1:55432` (pid 96588) and Redis `0.0.0.0:56379` (pid 96608).

| Service | Listener / URL | Exposure / gate | Root / notes |
|---|---|---|---|
| PostgreSQL 18.7 | `127.0.0.1:5432` | Loopback; password auth (owner creds in deploy env) | Databases: `payment_gateway_monolith` (owner `gw_core_user`, schema 54, 83 migrations), `payment_gateway_sandbox` (owner `gw_core_user`, schema 54), `payment_gateway_fake_rails` (owner `gw_fake_rails`, schema 5), `pg_audit_db` & `pg_logs_db` (owner `pgw_owner`; `gw_core_user` has no SELECT on their `schema_migrations`). `core-rs migrate status`: 83 applied, 0 pending, schema 54. |
| Redis | `127.0.0.1:6379` | Loopback; unauth PING → `NOAUTH Authentication required.` | Authenticated PING with the deploy-env `REDIS_PASSWORD` returned `WRONGPASS`; deployed core uses `LoadCredential=REDIS_URL` (root-only), so authenticated check is NOT VERIFIED from salem. UAT probe only TCP-checks 6379. |
| Core Live / Sandbox | mTLS `https://127.0.0.1:4000`, `https://127.0.0.1:4005` | Loopback only; not browser-reachable without client cert | Readiness HTTP `24000`, `24005` (loopback, `/health`, `/ready` 200). Edges talk to them as internal upstreams. |
| Admin BFF | `127.0.0.1:4101` | Loopback; Nginx front | readiness `24101`. |
| Merchant BFF | `127.0.0.1:4102` | Loopback; Nginx front | readiness `24102`. |
| Checkout BFF | `127.0.0.1:4103` | Loopback; Nginx front | readiness `24103`. |
| Fake Rails backend | `127.0.0.1:4104` | Loopback; also proxied via nginx 8447 | Health 200; `storeMode postgres`, schema 5. |
| Object storage | mTLS `https://127.0.0.1:4095` | Loopback only; mTLS | Health path `/v1/health`; indirect health via admin summary above. |
| Backup daemon | mTLS `https://127.0.0.1:4090` | Loopback only; mTLS | Health path `/health`; indirect health via admin overview above. |
| Admin portal | `http://127.0.0.1:8080/` (server_name `admin.pg.lan`) | Nginx HTTP; IP allowlist `127.0.0.1/32, 10/8, 172.16/12, 192.168/16, ::1/128`, deny all; no nginx basic auth; app login | root `/var/www/pg-admin/current/admin-front/dist` → release e16019f1. No TLS listener/443 in this deployment. |
| Merchant portal | `http://127.0.0.1:8082/` (public, `merchant.pg.lan`), `http://127.0.0.1:8085/` (LAN) | Both nginx HTTP, root same; 8085 has same LAN allowlist as admin; 8082 has no IP allowlist; no nginx auth; app login | root `/var/www/pg-merchant/current/merchant-front/dist` → release e16019f1. |
| Checkout portal | `http://127.0.0.1:8083/` (public, `checkout.pg.lan`), `http://127.0.0.1:8086/` (LAN) | Both nginx HTTP; 8086 LAN allowlist, 8083 no IP allowlist; public payer flow, no login | root `/var/www/pg-checkout/current/checkout-front/dist` → release e16019f1. |
| Fake Rails portal/API | `https://127.0.0.1:8447/` (`fakerails.internal`) | nginx **HTTPS** with internal-CA cert; IP allowlist only `127.0.0.1/32, ::1/128`; `ssl_verify_client optional_no_ca`; portal login | root `/var/www/pg-fake-rails/current/fake-rails-front/dist` → release e16019f1. Cert: CN `fakerails.internal`, issuer `Payment Gateway Internal Intermediate CA`, SAN `fakerails.internal, localhost, pg-pri, 127.0.0.1, ::1`, valid 2026-12-19 → 2029-03-24; not in system trust store (browser/Playwright needs `ignoreHTTPSErrors`). |
| UAT Studio | `http://127.0.0.1:5299/` (Bun direct), `http://127.0.0.1:8448/` (nginx) | 5299 loopback only, no auth. 8448 HTTP **basic auth** (`auth_basic "UAT Studio (non-production)"`, htpasswd `/etc/nginx/pg-uat.htpasswd` 0640 root:www-data), username `uat`; no IP allowlist. `/mail/` proxies to `127.0.0.1:1080`, also behind basic auth | 8448 `/` without creds → 401; with creds `/api/health` and `/mail/` → 200. UAT serves its own SPA from `/opt/pg-uat/current/uat-studio/dist`. |
| Mail sink | SMTP `127.0.0.1:1025`, HTTP `http://127.0.0.1:1080/` | Loopback only; no auth on 1080; reachable through UAT 8448 `/mail/` with basic auth | In-memory messages only; 18 present incl. back-office invitation to `uat.operator@pg.dev`. Core settings: `communication.email.enabled=true`, SMTP 127.0.0.1:1025 `SMTP_SECURITY=NONE`, `COMMUNICATION_SMS_ENABLED=false`. |

Not present / not exposed in this deployment: no 80/443/8443 nginx vhosts; no public DNS DuckDNS vhosts; no Playwright preview servers on 5101–5104 (those ports are closed). Core/object/backup are loopback mTLS only. UAT `/api` direct 5299 is unauthenticated from loopback; protect via 8448/basic auth or avoid sharing the host loopback.

## 3. Test accounts

Usable, active, MFA-off accounts (emails/names only; passwords live in deploy env and must be handed over privately):

| Account | Role / type | Status / MFA | Portal | Authority notes / evidence |
|---|---|---|---|---|
| `dev-admin@payment-gateway.local` | COMPLIANCE; maker+checker | ACTIVE; `mfa_required=f`, no MFA secret | Admin (`:8080`) | 54-entry authorities incl. `*` + `aml.read_confidential`; admin login 200. Created 2026-12-20 09:00:54Z by deploy `admin dev-users`. |
| `dev-checker@payment-gateway.local` | MLRO; maker+checker | ACTIVE; MFA off | Admin | Same wildcard+confidential 54 authorities; admin login 200. Created same seed time. |
| `super-admin-1@pg.dev` | GATEWAY_ADMIN; maker+checker | ACTIVE; MFA off | Admin | Same wildcard+confidential 54 authorities; admin login 200. From `DEV_EXTRA_ADMIN_EMAILS`. |
| `super-admin-2@pg.dev` | GATEWAY_ADMIN; maker+checker | ACTIVE; MFA off | Admin | Same wildcard+confidential 54 authorities; row exists (login not separately run). |
| `uat.operator@pg.dev` | OPERATOR; maker (not checker) | ACTIVE; MFA off; has password | Admin | 8 non-confidential authorities: `attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run`; **no `aml:*`, no `aml.read_confidential`**. Admin login 200 with env `DEV_PASSWORD`. Created 2026-12-22 19:56:54Z / accepted 19:57:06Z during this mapping window by a concurrent session (audit `INTERNAL_USER_INVITED` / `INTERNAL_USER_INVITATION_ACCEPTED`, inviter `dev-admin`). It did not exist at the start of mapping; if the DB is reset it must be recreated. |
| `dev-merchant@payment-gateway.local` | MERCHANT_ADMIN | ACTIVE; MFA off | Merchant (`:8082`/`:8085`) | Merchant `Development Test Merchant` (ACTIVE, KYB VERIFIED), application `Development Store` (ACTIVE, scoped via `app_scope_ids`), LYD wallet ACTIVE. Merchant login 200. |
| `tester_admin` | Fake Rails `FAKE_RAILS_TESTER` (portal account from `FAKE_RAILS_ADMIN_USER`, not in `users`) | portal login OK | Fake Rails (`:8447`) | `POST /portal-api/auth/login` → 200 with `token`, `csrfToken`, `user: tester_admin` and `Set-Cookie`; role `FAKE_RAILS_TESTER`. Password in `FAKE_RAILS_ADMIN_PASSWORD`. |
| UAT basic auth user `uat` | UAT Studio web gate | n/a | UAT (`:8448`, `/mail/`) | Basic auth 200 with env `UAT_STUDIO_BASIC_AUTH_PASSWORD`; username only recorded here. |

Other accounts in the database (not handed over / not usable for do-it tests):
- Baseline invited staff (`gateway-admin@`, `security-admin@`, `finance@`, `operator@`, `compliance@`, `mlro@`, `support@payment-gateway.internal`): status `INVITED`, `mfa_required=t`, no password.
- Synthetic-history staff (`*.10@synthv1.pg.internal` … etc.): ACTIVE but `mfa_required=t` and generated by the seeder; no handover credential. Total users at 20:01Z: 173 (66 merchant admins mostly MFA-required, merchant staff/cashiers, 1 system-drafter disabled, etc.).
- Synthetic merchant users (`*@synthv1.ly`, `merchant.*@synthv1.ly`): generated seed rows; no handover credential.

Where they come from:
- `dev-admin`, `dev-checker`, `dev-merchant`, `super-admin-1/2@pg.dev` were created by deploy Stage 12 `core-rs admin dev-users` (`ADMIN_CREATE_DEV_USERS=true`, `DEV_PASSWORD`, `DEV_EXTRA_ADMIN_EMAILS=super-admin-1@pg.dev,super-admin-2@pg.dev`); all created 2026-12-20 09:00:54Z.
- `uat.operator@pg.dev` came from the admin invitation flow during Phase 0 (another session; not this mapper).

Creating a non-confidential staff/admin account for AML tests without writing secrets:
- The desired account already exists: `uat.operator@pg.dev` (OPERATOR, MFA off, no AML authorities). For a fresh/reset DB, use the shipped CLI with the password supplied through the `ADMIN_PASSWORD` env var (never argv) and existing deploy secrets/DB URL loaded into the shell (values not printed):
  ```bash
  # load deployment env into shell without echoing it; run on the test server
  set -a; . deploy/deploy.local.env; set +a
  export PGPASSWORD="$PG_DB_PASSWORD"
  export DATABASE_URL="postgresql://$PG_DB_USER:<url-encoded PG_DB_PASSWORD>@127.0.0.1:5432/$PG_DB_NAME"
  # ADMIN_PASSWORD supplied interactively/env from the existing secret store
  ADMIN_EMAIL=uat.operator@pg.dev ADMIN_ROLE=OPERATOR ADMIN_PASSWORD="$DEV_PASSWORD" \
    /opt/pg/current/bin/core-rs admin create --no-mfa
  ```
  Evidence `--help`: `core-rs admin create [--email] [--phone] [--role] [--no-mfa]`; source `backend-rs/bins/core-rs/src/cli/admin.rs` reads password only from `ADMIN_PASSWORD`, hashes bcrypt(12), inserts ACTIVE user with role authorities and syncs `user_access_roles`. For `OPERATOR`, `role_authorities("OPERATOR")` has only attempt/case/merchant/KYB/report_engine:run — no confidential AML access. (Alternative: invite via Admin UI as `dev-admin` and accept/activate, as happened for `uat.operator`.)

Passwords were not printed; login checks were run silently and only HTTP status recorded.

## 4. Seed data counts (point-in-time, 2026-12-22 ~20:01Z)

### Live `payment_gateway_monolith` (schema 54, 83 migrations)

| Metric | Value / evidence |
|---|---|
| Synthetic seed marker | `platform_settings` key `synthetic.seed.completed:pg-local-compact-2026`: `{"profile":"COMPACT","seedKey":"pg-local-compact-2026","attempts":14915,"namespace":"synthv1","yearsSpan":3.5,"completedAt":"2026-12-20T12:53:10.744Z","ledgerDrift":"0.0000","journalLines":57796}` |
| Payments / attempts | `payment_attempts` 14,915; range `2023-10-31 11:27:24` → `2026-12-20 12:46:18.837` (~3.5 years). Status: SUCCEEDED 8,625; FAILED 2,906; EXPIRED 1,576; CANCELLED 643; BLOCKED 519; DISPUTED 203; UNKNOWN 163; REFUNDED 159; PARTIALLY_REFUNDED 114; CREATED 7. All `env=LIVE`, `provider_source=EMULATED_FAKE_RAILS`; modes EMBEDDED 1,393 / HYBRID 5,532 / OTP_PULL 5,286 / QR_DISPLAY 414 / REDIRECT 2,290. 0 Sandbox attempts in Live DB. |
| Merchants | 66 (`merchants`): ACTIVE 43, CLOSED 7, SUSPENDED 6, REJECTED 5, PENDING 5. |
| Catalog | `gateways` 20 (all `EMULATED_FAKE_RAILS` / `EMULATOR` / `VERIFIED`: cbl_lypay, dpay, edfali, evo_pay, gpay_libya, hawelli, libyana, masrefy, moamalat, mobicash, mpgs, mypay, neompay, numo_pay, onepay, plutu, sadad, sahara, tlync, yussor); `rails` 20; `rail_routes` 20; `credential_sets` 20; `confirmation_channels` 60; `gateway_environments` 56. |
| Links | `payment_links` 8,500: COMPLETED 4,728; EXPIRED 3,247; PENDING 372; CANCELLED 153. |
| Ledger | `journal_entries` 13,546; `journal_lines` 57,796 (monthly partitions 2023_01…2028_12 present); drift `0.0000` per seed marker. |
| Audit | `audit_log` 3,828 (growing during snapshot); `audit_chain_anchors` 4; `audit_outbox` 33. |
| Cases / approvals / ops | `operator_cases` 1,178 (top types: WORKER_STALE, CHECKPOINT_STALE, STATEMENT_MISSING, ATTEMPT_UNKNOWN, CASHOUT_SLA, ROUTE_HEALTH, AML_SLA_BREACH, …); `approval_requests` 1,000; `notifications` 4,470; `background_jobs` 0; `outbox_events` 0. Admin overview 30d: 2,431 attempts, 1,302 succeeded, 1,899 counted, success 68.56%, gross 680,992.6210 LYD; approvals pending 172, expired 121; route health 20 healthy / 0 degraded / 0 open breaker. |
| Reports / incidents | `regulatory_reports` 6 (AML-Q DRAFT 2, PSP-M DRAFT 2, blank-code SUBMITTED 2); `regulatory_report_outputs` 4; `report_chrome_specs` 2; `report_definition_specs` 0; `merchant_report_specs` 0; `report_execution_audit` 0; `incidents` 0; `reporting_rules` 5. |
| Storage | `storage_objects` 608, all `execution_plane=LIVE`, `status=ACTIVE`: KYB_DOCUMENTS 448, RECON_STATEMENTS 160. Admin object-storage summary: 608 ACTIVE, 608 active locks, legal holds 0, scrub errors 0, no quarantine pending. |
| Other | `users` 173; `kyb_documents` 448; `wallets` 96; `applications` 131; `disputes` 203; `cashout_requests` 160; `aml_cases` 133; `reconciliation_runs` 160; `reconciliation_items` 3,777; `gateway_health_samples` 1,843; `route_health_probes` 37; `inbound_events` 5,234; `merchant_events` 911; `access_roles` 7; `user_access_roles` 4 (incl. `uat.operator`→Operations Officer). |
| Live plane row | `system_execution_plane`: `plane=LIVE, allow_fake_rails=t, live_sync_revision=0, allow_official_sandbox_on_live=f`. |

### Fake Rails DB `payment_gateway_fake_rails` (owner `gw_fake_rails`, schema version table 5)

Counts at 20:01:53Z: `fake_transactions` 14,264 total (LIVE 14,263; SANDBOX 1); `fake_accounts` 202 (SANDBOX 202; was 100 at 19:54Z, concurrent seed added 102); `fake_step_events` 6,020; `fake_provider_credentials` 55 (LIVE 21, SANDBOX 34); `fake_rail_scenarios` 20; `fake_merchant_clearing_pools` 20; `fake_refunds` 0; `fake_statements` 0; `fake_webhook_deliveries` 0; `fake_portal_sessions` 1 (this mapper's login test); `fake_portal_audit` 54.

### Sandbox DB `payment_gateway_sandbox` (schema 54)

At 20:01:53Z: `merchants` 1 (`Sandbox Store & Employee Training`, created by concurrent session 19:58:19Z); `wallets` 1; `applications` 1; `payment_links` 3 (all PENDING LYD, keys `sbx_CFuka8UPQKuWJAiL` 1,500, `sbx_sQMff8QkScOPFhve` 25,000, `sbx_KG4YmKILT2qFVzCW` 125); `payment_attempts` 1; `users` 10 (8 baseline invited/system + 2 `sandbox+...@sandbox.local` ACTIVE MFA-off mirrored accounts); `gateways` 20 (`EMULATED_FAKE_RAILS`/`EMULATOR`), `gateway_environments` 20, `credential_sets` 20, `confirmation_channels` 60, `rail_routes` 20; `journal_entries` 0; `journal_lines` 0; `storage_objects` 0; `operator_cases` 153; `audit_log` 348. `system_execution_plane`: `plane=SANDBOX, allow_fake_rails=f, live_sync_revision=0, allow_official_sandbox_on_live=f`. Before the 19:58Z concurrent seed this DB had 0 merchants/wallets/apps/links/attempts. Admin sandbox overview now: merchants 1, wallets 1, applications 1, links 3, attempts 1, reference rails/gateways/routes 20 ready, fakeRails.ok true.

### UAT SQLite (cannot read file directly: `/var/lib/pg-uat` is 0750 pguat:pguat)

From API: `dbPath=/var/lib/pg-uat/uat-studio.sqlite`; 2 runs (`run-local-default` "Rust Stack — Local Full Story Walkthrough", `run-staging-default` "Rust Stack — Staging Release Candidate"); 89 action logs total (run-local-default 89, run-staging-default 0). Catalog served: 18 acts / 80 steps / 550 checks / 27 data actions / 33 workers / 26 transcripts / 27 safeguards / 145 routes / 9 known bugs / 10 Rust deviations. `UAT_STUDIO_TRACKS` is empty.

## 5. Reset / seed mechanisms and UAT Data Lab access

Host/repo presence:
- This host is both workspace and deployed host. Repo `/home/salem/payment-gateway-monolith` exists with `cargo 1.90.0` / `rustc 1.90.0` (note `backend-rs/rust-toolchain.toml` requests channel `1.100.1`), `bun 1.4.4`, `node v22.21.0`, `psql 18.7`, `redis-cli 8`. `sudo -n true` fails ("password is required") for `salem`.
- `deploy/deploy.sh` exists (0600 `deploy/deploy.local.env`; refuses non-0600 env). It requires `pgctl`: repo has `backend-rs/target/release/pgctl` 0.1.0 (built 14:39) but release `/opt/pg/releases/v0.1.0-e16019f1/bin` has no `pgctl`; `deploy.sh` bootstraps it if needed. Secret/state files: `deploy/.pgctl-state/payment-gateway-local-test/{compiled.pgctl.toml, secrets.env (0600), secrets.age, secrets.agekey, testing-server-attestation.key, ...}` — contents not read/printed. `deploy/deploy.local.env` nodes point at `127.0.0.1`; sshd listens on `0.0.0.0:2222` while env says SSH port 22 (deploy not executed here; read-only mapping only).
- `core-rs` release CLI (`/opt/pg/current/bin/core-rs --version` → 0.1.0) subcommands: `serve`, `config`, `schema`, `routes`, `migrate` (deploy/status/lint/reset/resolve/audit/log/plane-policy), `seed` (`base`, `sandbox-providers`, `testing-live-providers` alias `testing-live-emulators`, `fake-rails` historical alias, `synthetic` with `--profile`, `--seed-key`, `--reset-marker`, `--finalize-existing`, …), `admin` (`create`, `dev-users`), `ledger`, `comms`, `cases`, `audit`. Read-only checks run: `migrate status` → schema 54, 83 applied / 0 pending; `migrate lint` → 83 checked / 0 failing; `routes check` → 672 routes.
- `deploy/deploy.sh <env> --update` / `--fresh --force-fresh` (full redeploy/reset) were not run (mutating; requires privileged/sudo/SSH and missing-input gates). `scripts/prepare-databases.sh` exists in the repo but **not** in the deployed UAT bundle.
- Deployed UAT bundle tree `/opt/pg-uat/current`: only `uat-studio/{catalog/*.ts,dist/{index.html,app.js,app.css,app.js.map},package.json,server/*.ts}` and `scripts/local-mail-sink.py`. No `backend-rs`, `tests`, `node_modules`, `web`, or `scripts/prepare-databases.sh`.
- Systemd units live at `/etc/systemd/system/pg-*.service` (pgctl-managed); `pg-local-*-front.service`/`pg-local-stack.service` files exist in repo `scripts/local-deploy/systemd` but are not the active deployment; mail sink active unit is `/etc/systemd/system/pg-mail-sink.service` running the deployed copy of `scripts/local-mail-sink.py`. `/usr/local/libexec/pg-backup-daemon-start` exists.

UAT unit sandbox and reachability (evidence `/etc/systemd/system/pg-uat-studio.service` + API probe):
```ini
User=pguat; Group=pguat
WorkingDirectory=/opt/pg-uat/current/uat-studio
Environment=UAT_HOST=127.0.0.1 PORT=5299 UAT_PORT=5299
Environment=UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite NODE_ENV=development
ExecStart=/usr/local/bin/bun run server/index.ts
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=/var/lib/pg-uat
StateDirectory=pg-uat; StateDirectoryMode=0750
MemoryMax=512M
```
- No `EnvironmentFile`, no `DATABASE_URL`/`UAT_SANDBOX_DATABASE_URL`/tokens in the unit. `/proc/166731/environ` is not readable by salem; environment is as shown in the unit.
- **Loopback HTTP is reachable from the UAT process.** `POST /api/runs/run-local-default/probe` from UAT returned: 4/4 `HTTP_HEALTH` reachable (4101, 4102, 4103, 4104 health 200), 4/4 `TCP_MTLS` reachable (4000, 4005, 4095, 4090 TCP connect), 2/2 `TCP_INFRA` reachable (5432, 6379), maildev 1080 HTTP 200. The 4 front URLs `http://localhost:5101..5104` timed out (not listening) — only 11/15 probes reachable.
- **No credential/cert access for pguat:** `/etc/pg` is 0755, but `/etc/pg/credentials` is `drwx--x--- root:root` (0710), each `/etc/pg/pg-*` is `drwxr-x--- root:root` (0750; backup dir root:pgbackup), `/home/salem` is 0750 salem:salem plus `ProtectHome=true`, `/var/www/pg-fake-rails/shared/certs/fake-rails.key` is `0400 root:root`, `/etc/pg/pg-uat.htpasswd` is 0640 root:www-data; `pguat` is only uid 987 group pguat. No readable mTLS client cert/key, DB URL password, KEK, or control token. `/var/lib/pg-uat` is the only declared writable path.
- **Current UAT run URLs are stale.** Both runs store `adminFront=http://localhost:5101`, `merchantFront=http://localhost:5102`, `checkoutFront=http://localhost:5103`, `fakeRailsFront=http://localhost:5104`; APIs are correct loopback (`adminApi=http://127.0.0.1:4101`, `merchantApi=4102`, `checkoutApi=4103`, `fakeRailsApi=4104`, `coreLive=https://127.0.0.1:4000`, `coreSandbox=https://127.0.0.1:4005`, `objectStorage=https://127.0.0.1:4095`, `backupDaemon=https://127.0.0.1:4090`, `maildev=http://127.0.0.1:1080`, postgres/redis loopback 5432/6379). Actual portals are on nginx 8080 / 8082/8085 / 8083/8086 / 8447. Run Settings (`PATCH /api/runs/:id`) exists but was not changed (read-only mapping).

UAT Data Lab (27 actions: 6 CLI_SEEDER, 7 VERIFICATION_GATE, 4 SANDBOX_API, 4 FAKE_RAILS, 6 PG_SCOPED_RESET):
- Dry-run previews work for all action types (action logs show dry-run ok for each; e.g. 4× `pg-reset-onboarding` dry ok).
- **Live CLI/verification actions are broken on this deployment.** `uat-studio/server/dataControl.ts` (`ALLOWLISTED_CLI_RECIPES`, `runAllowlistedCli`) spawns `cargo run -p core-rs/pgctl`, `cargo test`, `bun …` with `cwd = path.resolve(repoRoot, cwdRelative)` where `repoRoot` is `/opt/pg-uat/current` (deployed UAT root has no `backend-rs`; `pguat` cannot reach `/home/salem`). Evidence logs: `cli-seed-sandbox-providers` live → `Action ... has no allowlisted CLI command binding`; `pg-reset-full-sandbox-db` live → `Exited with code 127: bash ./scripts/prepare-databases.sh` (script absent in bundle), and the action's "safe path" only returns commands and requires `runScript=true`.
- **Live PG scoped resets require a pasted DB URL.** `executePgScopedReset` reads `params.databaseUrl || process.env.UAT_SANDBOX_DATABASE_URL || process.env.DATABASE_URL`; none exist in the UAT unit. Logs: `Missing PostgreSQL connection string (databaseUrl / UAT_SANDBOX_DATABASE_URL)` for all 5 scoped resets tried live at 19:58:59Z.
- **Live HTTP actions require tokens pasted per request.** `SANDBOX_API` calls run-url `adminApi` and skips without `bearerToken` ("Paste an Admin Portal JWT"); with no token log `Authentication token required... Skipped (missing bearerToken)`. `FAKE_RAILS` calls run-url `fakeRailsApi` `/control/...`; without `fakeRailsToken` returns HTTP 401 `FAKE_RAILS_CONTROL_UNAUTHORIZED` (logged at 19:58:59Z for `fr-reset-accounts`, `fr-chaos-preset`, `fr-generate-statement`, `fr-settle-clearing`). UAT does not read `FAKE_RAILS_CONTROL_TOKEN` or admin passwords/tokens itself.
- Conclusion: Data Lab can perform local dry-run previews and can TCP/HTTP-reach unauthenticated loopback endpoints, but **cannot complete live seeding/reset/verification actions with current setup** without (a) UAT bundle containing repo/binaries and `cargo`/pgctl (or switching allowlist recipes to `/opt/pg/current/bin/core-rs` + `pgctl`), (b) a secure way to supply DB URL / admin JWT / Fake Rails control token (e.g. server-side credential injection or documented operator paste; currently absent), (c) deployed `prepare-databases.sh` or equivalent, and (d) corrected run front URLs. Logs were written by concurrent Phase 0 agents at 19:58:59Z, not by this mapper; code paths match.

## 6. Browser tooling and verified page loads

- `tests/node_modules/playwright` and `@playwright/test` version **1.64.1**.
- Chromium executable: `/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome` (301 MB, Dec 2); headless shell `/home/salem/.cache/ms-playwright/chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell`; no system `chromium`/`google-chrome` on PATH.
- `tests/playwright.config.ts` defaults projects `admin`/`merchant`/`checkout` to `http://127.0.0.1:5101/5102/5103` and launches `vite preview` webServers (not the deployed nginx portals). For deployed-stack checks use a standalone script from `tests/` with explicit URLs, `ignoreHTTPSErrors: true`, `--no-sandbox`, e.g.:
  ```bash
  cd tests && node --input-type=module -e "import {chromium} from 'playwright'; const b=await chromium.launch({headless:true, executablePath:'/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome', args:['--no-sandbox']}); ..."
  ```
  For UAT 8448 use a context with `httpCredentials: {username, password}` (values from env, not printed).
- Verified with the above Chromium (page `goto`, DOM text, console/page errors):
  - UAT `http://127.0.0.1:8448/` with basic auth → 200, title `UAT Studio — Payment Gateway Monolith`, body dashboard/Story/Data Lab nav, 0 page/console errors; direct `http://127.0.0.1:5299/` also 200 same app.
  - Admin `http://127.0.0.1:8080/` → 200, title `Payment Gateway · Admin`, login/landing text, 0 errors.
  - Merchant `http://127.0.0.1:8085/` and `http://127.0.0.1:8082/` → 200, title `Payment Gateway · Collect on any rail. Reconcile every dinar.`, 0 errors.
  - Checkout `http://127.0.0.1:8086/` and `:8083/` → 200 SPA title `Payment Gateway · Checkout`; root path shows SPA 404 "The page you are looking for does not exist" (expected, checkout needs `/pay/<linkKey>`). `http://127.0.0.1:8086/pay/PLSYNTHV0000519` (Live PENDING LYD 26.00) → 200 with payer summary/rail names (`عمر الورفي للإلكترونيات - بنغازي`, Emulated · Fake Rails Emulator, Live plane) and 0 errors; `http://127.0.0.1:8086/pay/sbx_CFuka8UPQKuWJAiL` (Sandbox PENDING LYD 1,500) → 200 with Sandbox banner, 0 errors.
  - Fake Rails `https://127.0.0.1:8447/` with `ignoreHTTPSErrors: true` → 200, title `Fake Payment Rails · Chaos Tester Portal`, sign-in page, 0 errors.
  - Mail sink `http://127.0.0.1:1080/` → 200, "Local mail sink", 18 messages listed; one console 404 (favicon-like resource) only.
- Certificates/transport: only Fake Rails 8447 is HTTPS (internal-CA cert not trusted by system); all portal/UAT/mail URLs are plain HTTP; core/object/backup are mTLS and not directly browser-openable. Playwright must use `ignoreHTTPSErrors: true` for 8447.

## 7. Handover constraints for do-it tests

- Do not write passwords/tokens/secrets into `round-3/**`, screenshots, prompts, or browser evidence. Hand over credentials privately to the reader; the truth pack lists **names/emails only**.
- Suggested handover set (all verified to exist; login verified where noted):
  - Admin portal: `uat.operator@pg.dev` (OPERATOR, non-confidential — use as the wrong-role/unprivileged staff account for AML hidden-data case), `dev-admin@payment-gateway.local` (COMPLIANCE maker), `dev-checker@payment-gateway.local` (MLRO maker/checker), and optionally `super-admin-1@pg.dev` / `super-admin-2@pg.dev` (GATEWAY_ADMIN wildcard admins). All MFA off; password is the deployment's `DEV_PASSWORD` (not in this file).
  - Merchant portal: `dev-merchant@payment-gateway.local` (merchant `Development Test Merchant`, app `Development Store`); same `DEV_PASSWORD`.
  - Fake Rails portal: username `tester_admin`; password `FAKE_RAILS_ADMIN_PASSWORD`. Portal login sets HttpOnly session cookie and returns CSRF token; use 8447 HTTPS.
  - UAT Studio basic auth: username `uat`; password `UAT_STUDIO_BASIC_AUTH_PASSWORD` (8448 and `/mail/`).
  - Checkout payer flow: no account; use a PENDING link key (e.g. Live `PLSYNTHV0000519` or Sandbox `sbx_CFuka8UPQKuWJAiL`; re-query at test time as keys expire/change).
- Accounts not handed over: baseline INVITED accounts, synthetic `@synthv1.*` users, system-drafter, synthetic merchant staff/cashiers (no known usable credentials; synthetic staff MFA-required). Do not use `dev-admin`/`dev-checker`/`super-admin-*` as the “unauthorized for AML confidential data” account — all four carry wildcard `*` and `aml.read_confidential`; use `uat.operator@pg.dev` for that role.
- Server-side credentials/tools not available to `salem` or `pguat`: `/etc/pg/credentials/*` (PKI, DB URLs, KMS, Fake Rails tokens, KEK keyrings) root-only; `/home/salem/pg-state-backups/pg-dev/pki` is an older state backup whose CA does not verify the current core server cert (`openssl verify` → error 20; client certs dated Dec 13 vs core cert notBefore Dec 19) — do not use it as current mTLS material. `DEPLOY_SUDO_PASSWORD`/`DEPLOY_SUDO_PASSWORD`-style privileged actions and `deploy/.pgctl-state/.../secrets*` require the operator secret store; none were printed or copied.

## Blockers / NOT VERIFIED (summary)

1. **Deployed release is behind repo HEAD** (`e16019f1` vs `135f1570`, 1 commit / 69 files incl. backend seed/egress/deploy/fake-rails changes). UAT/portal bundles match HEAD, but deployed Rust behavior may lag repo HEAD.
2. **Direct mTLS health checks for core Live/Sandbox, object-storage daemon, backup daemon are NOT VERIFIED from this unprivileged session** (no valid client cert; `/etc/pg/credentials` root-only; old backup PKI fails CA verification). Indirect evidence only: readiness `/health` 200 for cores/edges, admin API stats/sandbox/object-storage/backups summaries 200 healthy; UAT TCP probes see all 4 mTLS sockets.
3. **Object/backup daemons were started at 12:44 EET, ~2h before the installed release binaries' 14:46 mtime**; running binary hashes are NOT VERIFIED (could still be a prior build until restarted).
4. **Redis authenticated check failed** with the deploy env password (`WRONGPASS`); only `NOAUTH` and TCP reachability verified. Config secrets are root-only, so whether this is an ACL/password-source mismatch or stale env value is NOT VERIFIED.
5. **Scheduled backup delta is failing**: latest delta `2026-12-22T07:33:19Z` FAILED with `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`; last full backups and drills PASSED (2026-12-20 12:47Z). Backup daemon otherwise healthy; WAL streaming 0 MiB behind.
6. **UAT Data Lab is not functional for live actions in current deployment**: stale front URLs (`localhost:5101–5104`), CLI recipes depend on `cargo`/repo absent from `/opt/pg-uat/current` and blocked by `ProtectHome=true`, PG reset actions lack a DB URL/env, HTTP actions lack pasted admin JWT / Fake Rails control token (401 / skipped), full reset references absent `scripts/prepare-databases.sh`. Dry-run previews work. Details in section 5.
7. **Concurrent mutation during mapping** changed test data (new `uat.operator@pg.dev`, Sandbox demo workspace/links/attempts, Fake Rails accounts 100→202, extra activity logs). Treat all counts as point-in-time and re-check before using them in Phase 1; do not assume the DB is frozen.
8. `nginx -t` as non-root fails only because `/var/www/pg-fake-rails/shared/certs/fake-rails.key` is root-only (0400); nginx itself is running and vhosts answer. `sudo -n` is unavailable to `salem`.
9. No live screenshots were saved here; browser verification was DOM/console checks only. No product code/config/database was intentionally modified by this mapper (all DB access was read-only SELECTs; login/probe calls only).
