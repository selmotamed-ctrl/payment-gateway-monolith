---
id: deploy.topology
title: Deploy Topology and Configuration
status: implemented
confidence: high
last_verified: 2026-12-30
verified_against: pgctl-hosts-reset-and-hints-2026-12-30
code:
  - backend-rs/crates/pg-deploy-config/src/model.rs
  - backend-rs/crates/pg-deploy-config/src/storage_model.rs
  - backend-rs/crates/pg-deploy-config/src/secrets_registry.rs
  - backend-rs/crates/pg-deploy-config/src/validate.rs
  - backend-rs/crates/pg-deploy-config/src/problem.rs
  - backend-rs/crates/pg-deploy-config/src/import_env.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/crates/pg-deploy-config/src/schema.rs
  - backend-rs/crates/pg-deploy-config/src/ports.rs
  - backend-rs/bins/pgctl/src/cli.rs
  - backend-rs/bins/pgctl/src/commands.rs
  - backend-rs/bins/pgctl/src/config_load.rs
  - backend-rs/bins/pgctl/src/commands_provision.rs
  - backend-rs/bins/pgctl/src/provision_exec.rs
  - backend-rs/bins/pgctl/src/credential_upload.rs
  - backend-rs/bins/pgctl/src/sandbox_sync.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - backend-rs/crates/pg-deploy-plan/src/verify.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/crates/pg-deploy-plan/src/fake_rails.rs
  - backend-rs/pgctl.dev.toml.example
  - deploy/deploy.env.example
design_sources:
  - design/03-deployment/smart_env_driven_deployment_engine_v3_plan.md
  - design/13-sandbox/testing_live_emulator_and_synthetic_seed_plan.md
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#1-flexible-1n-compute--storage-topology-model-same-server-vs-fully-distributed
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#3-multi-host-configuration-architecture-deployenv--zod-4-validator
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#6-segment-5--horizontal-node-scaling--multi-host-storage-orchestration-in-deploydeployenv--deploydeployts
tests:
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - backend-rs/bins/pgctl/src/**
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
gaps:
  - Fake Rails and the Sandbox plane are mandatory in every environment; deploy seeding of emulated Sandbox providers is wired into Stage 13a of `pgctl up` (20 families, independent control-API credentials sealed in the Vault) and both local launchers. An explicit `SEED_TESTING_LIVE_EMULATORS=true`/`--with-testing-live-emulator` opt-in on an attested non-production testing server runs Stage 13b `seed testing-live-providers` against Live; validation refuses production (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`) and requires a testing server (`TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`). A local single-host update deploy is recorded; destructive fresh/`--force-fresh` verification remains pending explicit approval and a live multi-host deploy remains unrecorded.
  - Fake Rails production hardening is validated (HTTPS/TLS/allowlist/secrets) and the deploy model carries the dedicated Fake Rails PostgreSQL 18 database/role/store/provider-credential/SSL settings (`FAKE_RAILS_STORE=postgres` required in production); SQLite is refused outside local/unit builds. A live multi-host deploy of this store mode is unrecorded.
  - Testing-server attestation keys/signing/fingerprint/key-id/rotation-overlap delivery are implemented in pgctl and config/runtime checks pass; a live attested testing-server deploy and forged-attestation negative run are not recorded (`BLOCKED_EXTERNAL`).
  - Object storage is physically/cryptographically plane-scoped (per-plane `<root>/live|sandbox`, `pgos2` AAD, per-plane KEK keyring, daemon plane ACL); deploy issues distinct Live/Sandbox client certificate leaves mapped one-to-one and delivers only the matching fail-closed KEK keyring/client cert to each core in production (operator/backup `object-storage-client` remains cross-plane privileged material). Pre-schema-52 vaults need the documented rebuild/copy procedure.
  - "`pgctl config import` keeps legacy `deploy.env` keys without a TOML field under `[extra]`; they round-trip but do not drive a plan until mapped."
  - "Multi-host provisioning is covered by unit and plan tests; live multi-host SSH execution is exercised outside CI when target nodes are available."
  - "SSH credentials are per host, not per role: one `[[hosts]]` entry cannot carry two keys or two sudo passwords."
  - "`remote_dir` fields are validated and imported but the Rust release layout is fixed under `/opt/pg` (see `deploy.pipeline`)."
---

# Deploy Topology and Configuration

## 1. Purpose and scope

This part owns the deployment input contract of the Rust deploy engine: the declarative `pgctl.toml` document (`version = 1`), its model, defaults, secret references, cross-field validation, the one-off importer from the retired `deploy/deploy.env`, and the translation from logical roles to concrete hosts.

The old TypeScript `deploy/deploy.ts` + `deploy/lib/configSchema.ts` + `deploy.env` path is removed. The implementation is `pg-deploy-config` (model/schema/validate/import) consumed by `pgctl` (plan, provision, release, deploy, pki, firewall).

It does not own the host plan itself (`deploy.planner`), certificate issuance (`deploy.pki`), firewall application (`deploy.firewall`), the release pipeline (`deploy.pipeline`) or storage provisioning (`deploy.storage`).

## 2. Design intent (extracted and synthesized from ./design)

The design requires a flexible 1..N topology:

- compute tiers for core (Live and Sandbox), the three edges and Fake Rails;
- one PostgreSQL 18 primary, optional replicas and PgBouncer, optional dedicated audit/log databases;
- optional Redis, backup daemon, shared object-storage vault and an optional observability stack;
- any role may share a host, but listeners must remain distinct and a storage listener may not collide with a compute listener;
- one private address per host drives certificate SANs, firewall sources and peer URLs;
- validation fails on the operator's workstation, before the first SSH connection;
- secrets are references, never values in the document.

## 3. As-built architecture

### 3.1 Document shape and loading

`pgctl.toml` is a single TOML document with these tables:

| Table | Purpose |
| :--- | :--- |
| `[deployment]` | Name, environment (`production` default), mode, pinned release, `keep_releases`, `rolling_batch_size`, Bun pin, `testing_server`, `allow_official_sandbox_on_live`, `[deployment.watch]`. |
| `[[hosts]]` | One row per machine: `name`, `address`, `ssh_port`, `ssh_user`, `roles`, `private_ip`, `public_ip`, `service_port`, `ssh_key`, `sudo_password`. |
| `[services.core]` | Listener, replicas, remote dir, KMS references, session signing, Vault v2, shard width, KYB scanner, currency/timezone; deprecated `is_test_server` alias. |
| `[services.edges]` | Edge switch, replicas, `[services.edges.admin]`, `[services.edges.merchant]`, `[services.edges.checkout]`. |
| `[services.fake-rails]` | Mandatory emulator switch (`enabled` must be true), ports, TLS/public host/base URL, allowlist CIDRs/hosts, tester credentials, JWT/seeder/control secrets, provider auth key/secret and rotation overlap, dedicated store (`postgres`, pool, database/role/host/port/password, SSL certificate/key), deprecated/ignored `allow_in_production`. |
| `[services.backup]` / `[services.object-storage]` | Daemon switches, listeners, replicas. |
| `[database]` | Mode (`managed`/`external`), host/port/name, owner/app/replication roles and secret refs, PgBouncer, TLS, leader-election URL, PostgreSQL version/data dirs/IO/RAM. |
| `[audit_database]` / `[log_database]` | Dedicated audit and operational-log clusters. |
| `[redis]` | Cache/velocity tier. |
| `[communication]` | SMTP, SMS and Google sign-in bootstrap. |
| `[object_storage]` / `[backup]` | Vault KEK/retention and backup engine/S3/schedule/retention. |
| `[secrets]` / `[network]` / `[tls]` | Secret store, proxy/CORS/LAN policy, PKI and ACME domains. |
| `[sandbox]` / `[seed]` / `[observability]` | Mandatory parallel plane (`enabled` must be true; optional dedicated host without the core role), seeding, optional monitoring stack. |
| `[storage.*]` | Optional fine-grained provisioner overrides (`postgres`, `pgbouncer`, `patroni`, `redis`, `audit`, `log`, `clamav`); `pgctl provision` reads them, `pgctl plan`/`config validate` do not. |

Every table sets `deny_unknown_fields`, so a typo such as `prot = 4000` fails while parsing, before validation or SSH. `PgctlConfig::default()` fills every optional field; `version` must equal `CONFIG_VERSION` (1). `[extra]` is an importer-only escape hatch and is skipped by the JSON Schema.

`pgctl config validate --file pgctl.toml` prints every finding with a stable code (section 3.7). `pgctl config schema` prints the JSON Schema generated by `schemars`. `pgctl plan --file pgctl.toml [--json]` renders the desired state (see `deploy.planner`).

Because the TypeScript services are retired, the importer always writes `impl = "rs"` for core, edges, Fake Rails, backup and object storage. `impl = "ts"`/`"both"` remain parseable only so historical documents load. The Redis node list keeps the **first** node's host/port (the runtime treats it as the primary) and does not overwrite an explicit `REDIS_URL`; co-located hosts are merged by address, so the host row's first `service_port` (usually 5432) must not be used for the cache endpoint.

### 3.2 Hosts, roles and addresses

`[[hosts]]` is the only machine list. Roles are a closed enum: `db`, `core`, `admin`, `merchant`, `checkout`, `fake-rails`, `pg-primary`, `pg-replica`, `pgbouncer`, `redis`, `audit-db`, `log-db`, `backup`, `object-storage`. A host may carry several roles; the planner groups by host, not by role.

- `address` is the SSH endpoint; IPv4, IPv6 and DNS names are accepted (broader than the old IPv4-only grammar).
- `private_ip` is advertised to peers and written into TLS SANs and firewall rules. Empty falls back to `address` (`Host::peer_address`).
- `public_ip` is used for public vhost verification and included in the host's certificate SANs.
- `service_port` overrides the host's primary listener (for example a core on 4010) only on a single-service host. On a host that carries several service roles (a co-located test box or a combined compute/storage node) one number cannot describe every listener, so each service keeps its configured/default port; the accessory `pgbouncer` role the importer adds to PostgreSQL hosts is not counted (`pg-deploy-plan/src/plan.rs` `port_for`).
- `ssh_key` and `sudo_password` are the only credential fields: the key is a path expanded on the control host, the sudo password is a `secret:<name>` reference written to the SSH channel's stdin, never argv.
- `sudo_password` is optional when the account is NOPASSWD.

A host that terminates public vhosts should set `public_ip`; the verification plan uses it for `https-health` and falls back to `private_ip` when it is empty. Every `public_host` must appear in `tls.certbot_domains` in `certbot` mode (`CERT_SAN_MISMATCH` otherwise).

### 3.3 Services

**Core** (`[services.core]`). `port` 4000 and `sandbox_port` 4005 (a Rust coexistence listener used only by historical `impl = "both"` documents is 4010/4015). `impl` defaults to `rs`; `ts`/`both` are parsed only so historical documents load. The KMS master key, the optional 64-hex key material, the optional explicit `kms_keys_json` key ring, the Ed25519 session seed and the refresh/Vault v2 switches are all `secret:` references. `kms_keys_json` and `session_signing_ed25519_seed` are delivered as systemd `LoadCredential` files (`KMS_KEYS_JSON`, `SESSION_SIGNING_ED25519_SEED`) beside `KMS_MASTER_KEY`; the core reads `$CREDENTIALS_DIRECTORY/<id>` first. `storage_shard_count` is the initial GL shard width (1..256, default 16). `kyb_scanner_mode` is `eicar` (default), `disabled` or `clamd`. In `clamd` mode, `kyb_clamd_address` must point at a reachable daemon; the storage provisioner does not infer a managed ClamAV from this field, so a loopback scanner is planned explicitly with `[storage.clamav] mode = "managed"`.

**Edges** (`[services.edges]`). Admin is LAN-only by default: backend 4101 and Nginx 8443 with `ssl = true`. A deployment may publish the admin portal with `expose_public = true` and a `public_host` (`ADMIN_EXPOSE_PUBLIC`, `ADMIN_PUBLIC_HOST`): the vhost then drops the LAN allowlist, adds the HTTP→HTTPS redirect + ACME listener on 80, listens dual-stack on `nginx_port` (443 to share the public listener) and the firewall opens it to any source. Outside `development`/`test` this also requires `acknowledge_public_risk = true` (`ADMIN_ACKNOWLEDGE_PUBLIC_RISK`, error `ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED`); every exposure is reported as the warning `ADMIN_PUBLIC_EXPOSURE`, and `expose_public` without a `public_host` is `ADMIN_PUBLIC_HOST_REQUIRED`. The importer adds `ADMIN_PUBLIC_HOST` to `tls.certbot_domains` when exposure is on. Merchant and checkout default to backends 4102/4103, public HTTP 80 and HTTPS 443, LAN 8081/8082. `public_host` is a TLS identity and must be in `certbot_domains`; `domain` is the Nginx `server_name` (admin LAN only). `show_checklists` is the master UI flag and falls back to `show_snapshot_export_checklist`; `show_help_panels` is independent. Checkout carries `pay_rate_limit_max` (default 120).

**Fake Rails**. Mandatory (`enabled` defaults true; validation refuses false with `FAKE_RAILS_MANDATORY`). Production is accepted without an opt-in flag: `allow_in_production` is deprecated and ignored (`FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED` warning). Production requires HTTPS `public_base_url` (`FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS`), `ssl = true` (`FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION`), narrow `allowed_cidrs` at most `/24` IPv4 or `/64` IPv6 (`FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION`), explicit `secret:` references for admin password, JWT secret, seeder token, control token and provider API key/secret (`FAKE_RAILS_SECRET_REQUIRED`, plus weak-value checks `FAKE_RAILS_WEAK_SECRET`), and a dedicated PostgreSQL store (production refuses SQLite with `FAKE_RAILS_STORE_INVALID`). Non-production `.env` compilation auto-generates missing Fake Rails secrets when `auto_generate_missing_secrets` is enabled. `public_host`/`ssl` configure the tester vhost; `allowed_hosts` are enforced by the application and egress allowlist. The feature stream also includes `fake_rails_client` TLS material for remote `/control` and database config fields for the Fake Rails store.

**Backup and object storage** are daemon services; their settings live in `[backup]` and `[object_storage]` (section 3.5).

### 3.4 Database, Redis and the audit/log clusters

`[database].mode` is `managed` (pgctl installs PostgreSQL 18, roles, HBA and certificates) or `external` (the operator owns the server and supplies `url`). The model carries:

- `name`, `host`, `port` (5432);
- `owner_role` (`gw_core_user`, runs migrations and seeds), `app_role` (`pgw_app_login`, runtime), `replication_role` (`gw_replicator`), each with a password reference. A `pg_`-prefixed role name is rejected because PostgreSQL reserves it;
- `url` for an external database (a secret reference, it carries a password);
- `pgbouncer` and its port/pool limits. The transaction pool serves application traffic and the session alias `pgw_session` serves leader election and migrations;
- `leader_election_url`, an explicit session-safe endpoint for an external pooler;
- `tls` (a managed cluster is `hostssl`-only, so it must be true), `pg_version` (18), `pg_data_dir`, `pg_audit_data_dir`, `pg_io_method`, `pg_ram_gb`, `pg_replica_rebuild`. `.env` `PG_RAM_GB` sets both the resource-plan RAM hint and `storage.postgres.ram_gb`, so it sizes the generated `postgresql.conf` (on a 4 GiB single box use `PG_RAM_GB=4`, `PG_MAX_CONNECTIONS=150`, `PG_WORK_MEM_MB=8`).

`[audit_database]` and `[log_database]` each carry `manage_via_ssh`, `name`, `user`, `password` and SSH defaults; the log database also carries `retention_months`. `[redis]` carries `enabled`, `host`, `port`, `db`, `tls`, `password`, `manage_via_ssh`, `maxmemory` and SSH defaults. A production Redis link must use TLS (`REDIS_TLS_REQUIRED_IN_PRODUCTION`).

Schema 54 (83 migrations) is applied by `core-rs migrate deploy`; the deploy engine never edits the schema. The RLS policy `pgw_tenant_isolation` and the tenant tables come from that migration. The four NOLOGIN runtime groups (`pgw_core_rt`, `pgw_merchant_rt`, `pgw_worker_rt`, `pgw_report_ro`) are created and converged by the PostgreSQL bootstrap SQL, not by the migration. A separate Fake Rails database/role uses Fake Rails's own schema v1 (`fake-rails-rs db migrate`), never the core schema.

### 3.5 Object storage, backup, communication, observability, sandbox and seed

**Object storage** (`[object_storage]`). Per-plane KEK keyrings are required secret references in production (`OBJECT_STORAGE_LIVE_KEK_KEYRING`, `OBJECT_STORAGE_SANDBOX_KEK_KEYRING`; shared raw fallback disabled), and allowed client CNs include `object-storage-live-client`, `object-storage-sandbox-client`, `object-storage-client`, `backup-client`/`backup-daemon`; `active_kek_version`, `allowed_client_cns`, `trash_retention_days`, `gc_grace_hours` and `daemon_cert_dir` are validated. The vault root must stay under `/var/lib/pg-object-storage/`; runtime stores are plane-scoped under `<root>/live` and `<root>/sandbox`, the daemon receives `OBJECT_STORAGE_PLANES`/`OBJECT_STORAGE_CLIENT_PLANES`, and each core receives only its matching per-plane keyring and certificate (`object_storage_live_kek_keyring`/`object_storage_live_client.*` on Live, `object_storage_sandbox_kek_keyring`/`object_storage_sandbox_client.*` on Sandbox; production fails closed if the per-plane keyring is missing; the shared ring fallback is non-production only) plus `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` (safe to enable because the sweep is plane-scoped; kept true when a vault is planned). With more than one core host or a backup host on another machine, the object-storage service or role is mandatory (`MULTI_NODE_SHARED_STORAGE_REQUIRED`). Deploy issues distinct `object-storage-live-client`/`object-storage-sandbox-client` leaves mapped one-to-one and delivers both privileged plane credentials only to the backup daemon (operator/backup `object-storage-client` remains cross-plane material).

**Backup** (`[backup]`). `engine` is `pg-native` (default; `auto` resolves to it), `wal-g` or `barman`; `local_repo`, optional S3 `endpoint`/`bucket`/`access_key`/`secret_key`, `s3_mode`, the two independent insecure-HTTP switches (daemon protocol vs S3), `allowed_client_cns`/`wal_client_cns`, `schedule`, `retention`, `compression`, MinIO settings, per-target S3 prefixes and per-plane object-storage backup settings (`OBJECT_STORAGE_BACKUP_PLANES`, `BACKUP_SANDBOX_PG_*`). S3 credentials are delivered as `backup-s3-access-key`/`backup-s3-secret-key` `LoadCredential` files; a managed MinIO is HTTP-only and needs `s3_allow_insecure_http = true` while the daemon mTLS switch stays false.

**Communication** (`[communication]`). Values bootstrap Platform Settings on first run and never override an administrator's saved settings. Production refuses `SMTP_SECURITY=NONE` and `SMTP_ALLOW_INSECURE=true`.

**Observability** (`[observability]`). Disabled by default. When enabled it requires `host` and plans Prometheus, Alertmanager, Grafana, `node_exporter` on every host, `postgres_exporter` beside the primary and an optional operator-provided `redis_exporter` scrape target. Alert rules are validated (name, single-line PromQL, unique names, severity).

**Sandbox** (`[sandbox]`). Mandatory (`enabled` defaults true; validation refuses false with `SANDBOX_MANDATORY`). `db_name` must differ from `[database].name` (`SANDBOX_DB_NAME_CONFLICT`); `host` may name a dedicated Sandbox host that does not carry the `core` role (matched by name/address/private IP, defaults to the first core host); `remote_dir` must differ from the core's. Fake Rails is also mandatory (`FAKE_RAILS_MANDATORY`); legacy `SANDBOX_REQUIRES_FAKE_RAILS` remains in the code table for compatibility.

**Admin bootstrap and seeded users** (`[admin_bootstrap]`). `email`/`password`/`full_name` create the initial administrator; `create_dev_users` (refused in production) runs `core-rs admin dev-users` with `dev_password` (a required `secret:` reference, `DEV_PASSWORD`), optional `dev_admin_email`/`dev_checker_email`/`dev_merchant_email` (`DEV_*_EMAIL`) and `dev_extra_admins` (`DEV_EXTRA_ADMIN_EMAILS`, comma list): additional named superuser admins (GATEWAY_ADMIN, all authorities, maker + checker, MFA off) for a test team.

**UAT Studio and mail sink** (`[uat_studio]`, `[mail_sink]`, non-production only). `enabled`, `host` (default first core host), `port` (5299, loopback), `nginx_port` (443), `domain`, `ssl`, `allowed_cidrs`, `basic_auth_user` + `basic_auth_password` (`secret:` reference; required when `domain` is a public FQDN because UAT Studio has no login), `lab_merchant_id`, `allowed_hosts`, `public_origin`, the four identity email keys and the four password secret references (`data_lab_password`, `operator_password`, `verifier_password`, `case_b_owner_password`, mapping to `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD`). `UAT_STUDIO_TRACKS`/`tracks` is legacy: v2 validation rejects a non-empty value (`UAT_STUDIO_TRACKS is not supported by the UAT v2 server; remove it from the env file`); UAT v2 has no tracked runs API. Each password resolves per key from its explicit reference, else `DEV_PASSWORD` (`admin_bootstrap.dev_password`) in non-production; a present explicit reference that does not resolve is an error naming only the key/reference, and absent both sources prints `[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit UAT_*_PASSWORD) in deploy/deploy.local.env; the operator must add it.`. Deploy uploads the four values as root-owned `0400` `LoadCredential` files (`UAT_DATA_LAB_PASSWORD` etc. from `/etc/pg/credentials/pg-uat-studio/uat_*_password`) and renders inline non-secret env in `pg-uat-studio.service` (no config.env/EnvironmentFile); `UAT_DB_PATH` defaults to `/var/lib/pg-uat/uat-studio.sqlite`. `LOCAL_MAIL_SINK_ENABLED` runs the loopback SMTP sink whose inbox is published under `/mail/` of the UAT vhost. Other relevant env keys: `UAT_ALLOWED_HOSTS`, `UAT_PUBLIC_ORIGIN`, `UAT_LAB_MERCHANT_ID`, `UAT_DATA_LAB_EMAIL`, `UAT_OPERATOR_EMAIL`, `UAT_VERIFIER_EMAIL`, `UAT_CASE_B_OWNER_EMAIL`, `UAT_ADMIN_API`/`UAT_MERCHANT_API`/`UAT_CHECKOUT_API`, `UAT_PUBLIC_CHECKOUT_URL`, the four portal URL keys, `UAT_HOST`, `UAT_PORT`, `UAT_DB_PATH`. UAT v3.2 WP-02 adds root-owned `0400` runner credential files (`uat_sandbox_database_url`, `uat_live_readonly_database_url`, `uat_shadow_admin_url`) plus linked Sandbox core LoadCredential files and inline `UAT_RUNNER_*`/`UAT_CORE_BIN`/`UAT_PGCTL_BIN`/`UAT_LIVE_SHADOW_*` values; the bundle also carries read-only runner assets and optional release `core-rs`/`pgctl`/`pg-bench` binaries. The unit also loads the Live object-storage client leaf (`obj-live-client-cert`/`obj-live-client-key` from `/etc/pg/credentials/pg-core-back/object-storage-live-client.{crt,key}`) so the environment diagnostics probe can read `/v1/health` over mTLS on the Live plane. `[admin_bootstrap].dev_merchant_unscoped` (`DEV_MERCHANT_UNSCOPED`, default false) sets the practice merchant's unscoped app list for non-production `core-rs admin dev-users`; on the test server it is the approved fallback for custom Sandbox 25.000 LYD links. `CHECKOUT_PUBLIC_BASE_URL` is optional (`services.edges.checkout.public_base_url`); when absent the shared `checkout_front_base_url` rule derives `CHECKOUT_FRONT_BASE_URL` from `checkout.public_host` only in TLS/staging/production, otherwise from the planned checkout listener (local `http://127.0.0.1:8083`).

**Seed** (`[seed]`). `profile` (`compact`/`standard`/`stress`), `run_base`, `run_synthetic`, `testing_live_emulators` (`SEED_TESTING_LIVE_EMULATORS`, default false), `fake_rails_blueprints` (deprecated/ignored), `key`, `years_span`. Synthetic seeding is refused in production (`SEED_PRODUCTION_GUARD`) and requires a non-production testing server. `testing_live_emulators` is refused in production (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`) and without `deployment.testing_server=true` (`TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`); `pgctl up --with-testing-live-emulator` sets the same effective field after the same guards.

### 3.6 Secrets

A secret is a reference of the form `secret:<name>`; a literal value in a secret field is rejected (`SECRET_REFERENCE_INVALID`). `SECRET_FIELDS` lists every secret-bearing field: database owner/app/replication passwords and URL, audit/log passwords, Redis password, SMTP/SMS/Google secrets, `kms_master_key`, `kms_master_key_hex`, `kms_keys_json`, `session_signing_ed25519_seed`, the object-storage KEK, the backup access/secret/encryption keys and the Fake Rails admin/JWT/seeder/control secrets.

The values live in a 0600 store resolved by `pgctl secrets` (`$PGCTL_SECRETS_FILE`, default `~/.config/pgctl/secrets.env`); `pgctl secrets encrypt` writes the age-encrypted form, and `pgctl secrets check` rejects weak or badly permissioned values (`WEAK_SECRET`). `pgctl provision apply --secrets <path>` and `pgctl service install --secrets <path>` resolve every reference on the control host before the first SSH connection; the plan itself never contains a value. Services receive secrets through systemd `LoadCredential=` files under `/etc/pg/credentials/<service>/` (mode 0400, root-owned), not through a checked-in env file.

`pgctl config import --env-file deploy.env --out pgctl.toml [--secrets-out secrets.env]` converts the retired file once: mapped keys land in their field, node lists become `[[hosts]]`, secrets are reported by name and only written with the explicit `--secrets-out` opt-in, and every other key is kept under `[extra]` with an `UNMAPPED` warning. Every imported service is planned as the Rust implementation (`impl = "rs"`); `impl = "ts"` stays parseable for historical documents but is never produced. `REDIS_NODES` sets the cache endpoint from its **first** node (the primary) unless an explicit `REDIS_URL` was given, so a co-located Redis keeps its own port instead of the shared host row's.

### 3.7 Validation

Validation runs on the parsed document (`validate(&config)`) and returns `ConfigProblem { code, path, message, severity }`. The codes group as:

- structure: `INVALID_VERSION`, `NO_HOSTS`, `DUPLICATE_HOST`, `INVALID_HOST_ADDRESS`, `INVALID_SSH_USER`, `INVALID_IP`, `NO_ROLES`, `NO_HOST_FOR_ROLE`, `RESERVED_ROLE_NAME`;
- database: `INVALID_DATABASE_NAME`, `DATABASE_ENGINE_UNSUPPORTED`, `DATABASE_HOST_REQUIRED`, `STORAGE_TLS_REQUIRED`, `APP_ROLE_INVALID`;
- ports and paths: `INVALID_SERVICE_PORT`, `PORT_COLLISION`, `PATH_INVALID`, `CRON_INVALID`;
- production guards: `PRODUCTION_REQUIRES_TLS`, `FAKE_RAILS_PRODUCTION_GUARD_BLOCKED`, `SEED_PRODUCTION_GUARD`, `OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN`, `BACKUP_INSECURE_HTTP_FORBIDDEN`, `BACKUP_S3_INSECURE_HTTP_FORBIDDEN`, `REDIS_TLS_REQUIRED_IN_PRODUCTION`;
- storage: `OBJECT_STORAGE_HOST_REQUIRED`, `OBJECT_STORAGE_HOST_DUPLICATE`, `OBJECT_STORAGE_ROOT_UNSAFE`, `OBJECT_STORAGE_KEK_REQUIRED`, `OBJECT_STORAGE_KEK_MUST_BE_REFERENCE`, `OBJECT_STORAGE_CLIENT_CN_REQUIRED`, `MULTI_NODE_SHARED_STORAGE_REQUIRED`;
- TLS/network: `INVALID_DOMAIN`, `CERT_SAN_MISMATCH`, `INVALID_CIDR`, `INVALID_CORS_ORIGIN`, `CORE_BACK_URL_INVALID`;
- sandbox: `SANDBOX_MANDATORY`, `FAKE_RAILS_MANDATORY`, `SANDBOX_DB_NAME_CONFLICT`, `SANDBOX_REQUIRES_FAKE_RAILS` (legacy), `FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED`, `FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS`, `FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION`, `FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION`, `FAKE_RAILS_SECRET_REQUIRED`, `FAKE_RAILS_WEAK_SECRET`, `TESTING_SERVER_PRODUCTION_FORBIDDEN`, `DEPRECATED_IS_TEST_SERVER`, `PROVIDER_POLICY_VIOLATION`;
- backup/observability: `BACKUP_S3_INCOMPLETE`, `BACKUP_RETENTION_INVALID`, `BACKUP_SETTING_INVALID`, `OBSERVABILITY_*`;
- admin exposure: `ADMIN_PUBLIC_EXPOSURE` (warning), `ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED`, `ADMIN_PUBLIC_HOST_REQUIRED`;
- values/secrets: `PAN_RAIL_GUARD`, `SECRET_REFERENCE_INVALID`, `WEAK_SECRET`, `SECRET_EXTRACTED`, `INVALID_NODE_LIST`, `UNMAPPED`, `INVALID_ENV_VALUE`, `IGNORED_ENV_KEY`, `WATCH_INVALID`.

Notable cross-field rules:

- port collisions are checked across every enabled backend listener; merchant and checkout may share 80/443 because they are told apart by `server_name`;
- the same host may not expose two compute roles on one port, and a storage listener may not collide with a compute listener;
- `database.mode = "managed"` requires `host`, and `tls = true` because the generated `pg_hba.conf` is `hostssl`-only with `clientcert=verify-full`;
- `pgbouncer` on an external database needs an explicit `url`/`leader_election_url` that already provides the session route; a managed pooler without TLS produces a warning (production requires encrypted database traffic);
- production accepts Fake Rails with hardening (no `allow_in_production` opt-in) and refuses `testing_server=true` (`TESTING_SERVER_PRODUCTION_FORBIDDEN`), `allow_official_sandbox_on_live=true` (`PROVIDER_POLICY_VIOLATION`), weak/broad production Fake Rails settings, the synthetic seed in production (`SEED_PRODUCTION_GUARD`), and `seed.testing_live_emulators=true` (`TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`); the synthetic seed and testing-live emulator bootstrap require a non-production attested `testing_server` (`TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`);
- the `PAN_RAIL_GUARD` rejects a key naming a PAN/CVV/card rail and a Luhn-valid 13-19 digit value anywhere in the document;
- `object_storage` and `backup` certificate directories must differ and neither may be nested under the other.

### 3.8 Topology and derived values

`pgctl plan` groups hosts by `[[hosts]]` order, assigns services per role, and derives:

- peer URLs `https://<private_ip>:<port>` unless `[network].core_back_urls`/`sandbox_core_back_urls` list them explicitly (`CORE_BACK_URL_INVALID` when not `https`);
- firewall sources from the same private addresses (`deploy.firewall`);
- certificate SANs from `private_ip`/`public_ip`/host name (`deploy.pki`);
- the topology label (`single-host`, `split`, `distributed`) from the number of hosts.

The model no longer has separate legacy single-host fields: `hosts[]` is authoritative. The importer maps `CORE_*`/`ADMIN_*`/`MERCHANT_*`/`CHECKOUT_*`/`PG_*`/`REDIS_*`/`AUDIT_DB_*`/`LOG_DB_*`/`BACKUP_*` legacy keys onto hosts and service tables.

## 4. Contracts and invariants

- PostgreSQL 18 is the only runtime database; the document and the provisioners reject another engine.
- Money is never a floating-point field in the document; amounts and retention are integers or text.
- A secret value never appears in `pgctl.toml`, a plan, a rendered file or a log; only `secret:<name>` references do.
- Validation and secret resolution happen before the first SSH connection.
- A database is `managed` only when pgctl owns the cluster; `external` never gets provisioned.
- Production refuses `testing_server`/`allow_official_sandbox_on_live`, synthetic seeding, `seed.testing_live_emulators`, insecure HTTP, weak/broad Fake Rails exposure or secrets at validation time; Fake Rails itself is mandatory with hardening.
- The private address set drives SANs, firewall sources and peer URLs from one place.
- `[extra]` never carries a secret value.

## 5. Data / API / config / deployment surface

### CLI

| Command | Effect |
| :--- | :--- |
| `pgctl version` | Version and supported configuration schema. |
| `pgctl config validate --file <toml>` | Print every finding (exit 1 on errors); alias `check`. |
| `pgctl config schema` | JSON Schema for editors and CI. |
| `pgctl config import --env-file <env> --out <toml> [--secrets-out <file>]` | One-off conversion of the retired `deploy.env`. |
| `pgctl plan --file <toml> [--json]` | Desired-state plan (`deploy.planner`). |
| `pgctl provision plan\|apply --file <toml> --target <t> [--mode fresh\|update] [--execute] [--out <json>]` | Storage/service provisioning (`deploy.storage`). |
| `pgctl release build\|sign\|verify` | Release archive (`deploy.pipeline`). |
| `pgctl deploy --archive <archive> [--file <toml>] [--execute]` | Record/hand off a release. |
| `pgctl pki …`, `pgctl firewall …`, `pgctl secrets …` | PKI, firewall and secret store. |
| `pgctl sandbox sync [--execute]` | LIVE→SANDBOX reference sync (section 3.9). |
| `pgctl local up\|status\|smoke\|down` | Local stack (`deploy.codespaces`). |

The global `--config <path>` is the fallback for every command that takes `--file`.

### Files

- `pgctl.toml`: operator document, mode 0600 (it references secrets even without carrying them).
- `pgctl.dev.toml.example`: local development example with loopback roles and `secret:` references.
- `secrets.env` / `secrets.age`: the secret store (`PGCTL_SECRETS_FILE`).
- `[tls].pki_dir`: CA, leaves, CRL and inventory (`deploy.pki`).
- `/etc/pg/credentials/<service>/`: `LoadCredential` files on target hosts.

### Ports

Core 4000 (Sandbox 4005), admin 4101, merchant 4102, checkout 4103, Fake Rails 4104, Fake Rails Nginx 8444, admin Nginx 8443, merchant LAN 8081, checkout LAN 8082, PostgreSQL 5432, PgBouncer 6432, Redis 6379, backup daemon 4090, object storage 4095, restore-drill scratch 55432/55433, MinIO console 9001. The full table is `ports::VERIFIED_PORTS`.

### 3.9 Sandbox reference sync

`pgctl sandbox sync` copies only the compiled-in `SANDBOX_SYNC_SAFE_TABLES` allowlist from LIVE into SANDBOX. It refuses PII/credential/token/ledger/merchant-balance tables and immutable classification tables (`gateways` is excluded from the semantic merge, returning a stable rejection code rather than copying rows; provider classification is never synchronized from Live), requires the source to be stamped `LIVE` and the target `SANDBOX` (`system_execution_plane`), refuses two URLs that resolve to the same database, streams rows through `COPY` into a staging schema and merges with `INSERT … ON CONFLICT DO UPDATE` (never `TRUNCATE`). The merge, the `sandbox_sync_audits` row and the `system_execution_plane.live_sync_revision` bump commit together; tables missing on either side, columns that drift or tables without a primary key are skipped and reported. The default is a dry-run plan; `--execute` requires `--live-url`/`--sandbox-url` (or `LIVE_DATABASE_URL`/`SANDBOX_DATABASE_URL`).

## 6. Operational usage

```bash
# Validate and inspect without touching a host
pgctl config validate --file pgctl.toml
pgctl plan --file pgctl.toml
pgctl plan --file pgctl.toml --json > plan.json

# Provision one target, printing the plan first
pgctl provision plan --file pgctl.toml --target postgres
PGCTL_SECRETS_FILE=secrets.env pgctl provision apply --file pgctl.toml --target postgres --mode update

# Resolve every secret reference before connecting
pgctl secrets status --store secrets.env
```

Start with `pgctl plan` and `pgctl provision plan`; `pgctl provision apply --execute` prints every step, uploads credentials with mode 0400 and fails closed on the first error. `pgctl hosts enrol` must pin every host key before an execute run, and `pgctl hosts reset` replaces (or with `--remove-only`, removes) a pinned host key after out-of-band fingerprint confirmation (`--fingerprint <SHA256:...>` or `--yes`). Both `enrol` and `reset` inspect the server key during the SSH handshake without requiring SSH public-key auth (`RusshTransport::probe_server_key`), so freshly reinstalled hosts can be re-pinned before re-authorizing the deploy key. When `--known-hosts` is omitted, `hosts reset` also updates or removes any matching stale entry in `.pgctl-state/<name>/known_hosts`. Preflight (regular and `--fast`) and `pgctl up` emit the full copy-pasteable `hosts enrol` / `hosts reset` command as a `  hint: ...` line on `HostKeyUnknown` and `HostKeyMismatch`.

## 7. Status and deviations

### Implemented

- Declarative model with unknown-key rejection and secret references.
- Schema generation and stable validation codes.
- Lossless one-off import of the retired `deploy.env` (secrets reported, never copied).
- Standalone/co-located/multi-host topology, including mandatory Sandbox/Fake Rails and observability; dedicated Sandbox host without the core role; testing-server designation/attestation policy (fingerprint/key id/rotation overlap) and managed-DB plane-flag convergence; strict verification.
- KMS key ring and Ed25519 session seed delivery through `LoadCredential`.
- Fake Rails dedicated PostgreSQL store/provider-auth/env validation; Stage 13a Sandbox provider seed wiring in `pgctl up`/launchers and opt-in Stage 13b testing-server Live provider seed (`SEED_TESTING_LIVE_EMULATORS`, config fingerprint participation).
- Sandbox LIVE→SANDBOX semantic sync with plane fencing, immutable `gateways` exclusion, upsert merge and audit.
- Per-plane object-storage env (`OBJECT_STORAGE_PLANES`/`CLIENT_PLANES`, fail-closed per-plane KEK keyrings, distinct Live/Sandbox client leaves, per-plane backup config, Sandbox Live auth introspection URL) and persistent Fake Rails webhook RSA key delivery; pre-schema-52 vault layout and a live two-host vault drill remain recorded residuals.

### Partial

- The importer leaves unmapped keys in `[extra]`; they are preserved but inactive.
- Lab/stress execution against real machines is manual (`pgctl lab`, `pgctl stress`), not CI; a live multi-host fresh deploy with the Fake Rails PG store, all-20 Sandbox seed and opt-in Live testing-server emulator seed is unrecorded.
- External official-provider sandbox/attested testing-server certification is `BLOCKED_EXTERNAL`.

### Missing / deferred

- A managed Redis provider and a managed S3 provider beyond MinIO.
- Per-role SSH keys on one host.

### Known risks

- `[extra]` values are untyped; a typo there never reaches a plan.
- `remote_dir` is validated but unused by the release layout, which is fixed under `/opt/pg`.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p pg-deploy-config
cargo test -p pg-deploy-plan
cargo test -p pgctl
cargo run -p pgctl -- config validate --file pgctl.dev.toml.example
```

The config crate covers parsing, every validation rule, the JSON Schema, port constants and the legacy importer (a 493-line fixture at `crates/pg-deploy-config/tests/fixtures/deploy.env.example`). The plan crate covers planning, the storage plans, firewall, PKI catalogue, backup, object storage, Nginx and observability. `pgctl` covers the CLI tree, provisioning/secret resolution, sandbox sync and release/deploy/rollback.

## 9. Source references

### Design sections

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` sections 1-3.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 6.
- The historical Rust port deploy/database plan documents were removed in the 2026-12-23 R8 cleanup; this part and `04-pipeline.md` are current.

### Code paths

- `backend-rs/crates/pg-deploy-config/src/model.rs`: the document.
- `backend-rs/crates/pg-deploy-config/src/validate.rs`: every rule and the PAN guard.
- `backend-rs/crates/pg-deploy-config/src/import_env.rs`: legacy importer.
- `backend-rs/crates/pg-deploy-config/src/ports.rs`: the port table.
- `backend-rs/bins/pgctl/src/{cli.rs,commands.rs,commands_provision.rs,provision_exec.rs,credential_upload.rs}`.

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/stale-claims-register.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust `pgctl.toml` deploy engine; the TypeScript `deploy.env`/Zod engine is removed and only the one-off importer remains.
- 2026-12-03: importer plans `impl = "rs"` and keeps the first Redis node endpoint without overriding `REDIS_URL`; `port_for` ignores `hosts[].service_port` on multi-role hosts (excluding the accessory `pgbouncer` role). Verified by the one-host local test deployment (`deploy/deploy.env.local-test`).
- 2026-12-03 (v3): unified schema and `.env`-first workflow (`pgctl --env <PATH>`, `pgctl env init`, `storage_model`, `secrets_registry`, IPv6/DNS `parse_node_list`, unified `pgctl.toml` `[storage.*]` validation, and remote `/etc/pg/<service>/config.env` rendering via `pg_deploy_plan::service_env`).
- 2026-12-03 (remote single-server hardening): optional public admin exposure (`expose_public` + `acknowledge_public_risk`, dev/test exempt from the acknowledgement), dev-user/extra-admin seeding fields, UAT Studio basic auth, new validation codes and importer keys. Verified by the 102.203.203.96 test-server deployment (`deploy/pg-dev/`).
- 2026-12-04 (deploy-engine hardening): `config_load::load_from_env` resolves default PKI directories without explicit `TLS_PKI_DIR` across sibling `<env_dir>/pki`, writable existing `/etc/pg/pki`, or `<state_root>/pki`; `config_load::resolve_sudo_password` resolves secret-backed `host.sudo_password` consistently across `orchestrate`, `commands_verify`, `commands_ops`, `commands_firewall`, and `deploy_remote`; `core-rs admin dev-users` binds `DEV_USERS_ALLOW_PRODUCTION`.
- 2026-12-14 (`D-22` control-host state backup & production secret ban): added `[state_backup]` / `[state_backup.gdrive]` (`DEPLOY_STATE_BACKUP_*`, `DEPLOY_STATE_GDRIVE_*`, default `enabled = true` in all environments including development), `SecretId` entries for `DeployStateBackupPassphrase` and Google Drive Service Account / OAuth 2.0 secrets, passphrase entropy and `AIza...` public API key rejection, and hard ban on `AUTO_GENERATE_MISSING_SECRETS=true` (and `.pgctl-state/<name>/generated-secrets.env`) in production (`PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS`, `PRODUCTION_DATA_KEY_REQUIRED`).

- 2026-12-17 — Mandatory Fake Rails/Sandbox config defaults/validation (no opt-in in production, hardening checks, placeholder secret rejection, auto-generation in non-production), `testing_server`/`allow_official_sandbox_on_live` fields and import (`TESTING_SERVER`/`ALLOW_OFFICIAL_SANDBOX_ON_LIVE`, legacy `IS_TEST_SERVER` alias), provider policy validation export and shared `core_provider_policy`.
- 2026-12-18 (round-3 remediation) — edge Redis URL/client material and Redis firewall access for edges (shared rate limiting); external PostgreSQL policy convergence runs `core-rs migrate plane-policy`; Fake Rails latest PostgreSQL schema verification; schema 54 / 83 migrations; provider docs Arabic coverage.
- 2026-12-17 (audit closure) — Fake Rails dedicated PG store/provider-auth/SSL fields and production SQLite refusal; per-plane vault KEK/plane-list config and per-plane backup settings; semantic sandbox sync excludes immutable `gateways`; testing-server attestation fingerprint/key-id/rotation-overlap delivery; schema 53 / 82 migrations; deploy crates tests (`pg-deploy-config` 121, `pg-deploy-plan` 289 + 3, `pg-provider-policy` 7, `pgctl` 546 + 4) and workspace green; live multi-host deploy, two-host vault drill and manual pre-schema-52 vault upgrade remain residuals (distinct per-plane client leaves and fail-closed KEK keyrings are implemented).

- 2026-12-20 — Added `seed.testing_live_emulators` (`SEED_TESTING_LIVE_EMULATORS`) and `pgctl up --with-testing-live-emulator`, validation codes `TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN`/`TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER`, and `run_fingerprint` participation; supports the explicit attested testing-server Live emulated provider bootstrap without changing production refusal. Verified `pg-deploy-config` 123 tests and `pgctl` 553 tests.
- 2026-12-23 (UAT redesign): UAT Studio config now carries the four fixture password/email keys, `lab_merchant_id`, `allowed_hosts`, `public_origin` and the `DEV_PASSWORD` fallback rule; `UAT_STUDIO_TRACKS` is rejected for the v2 server; optional `CHECKOUT_PUBLIC_BASE_URL` and the shared `checkout_front_base_url` derivation are documented.
