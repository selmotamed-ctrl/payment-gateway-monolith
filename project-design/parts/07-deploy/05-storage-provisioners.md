---
id: deploy.storage
title: Storage Provisioners
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - backend-rs/bins/pgctl/src/scram.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/mod.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/settings.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/postgres.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/patroni.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/pgbouncer.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/redis.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/audit_log.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/clamav.rs
  - backend-rs/crates/pg-deploy-plan/src/storage/render.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/crates/pg-deploy-plan/src/minio.rs
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/crates/pg-deploy-plan/src/nginx.rs
  - backend-rs/crates/pg-deploy-plan/src/observability.rs
  - backend-rs/crates/pg-deploy-plan/src/fake_rails.rs
  - backend-rs/bins/pgctl/src/commands_provision.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/bins/pgctl/src/db_urls.rs
  - backend-rs/bins/pgctl/src/provision_exec.rs
  - backend-rs/bins/pgctl/src/credential_upload.rs
  - backend-rs/bins/pgctl/src/pki/storage.rs
  - backend-rs/bins/fake-rails-rs/migrations/postgres/0001_init.sql
design_sources:
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#4-segment-3--postgresql-18-ddl-partialcoveringgin-indexes--dedicated-auditlog-schemas
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#63-individual-storage-solution-provisioners-in-deployprovisioners
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#6-ordered-14-step-multi-host-deployment-pipeline
  - design/14-rust-port/04_database_v2.md
  - design/14-rust-port/07_deploy_engine_v2.md
tests:
  - backend-rs/crates/pg-deploy-plan/src/storage/**
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/crates/pg-deploy-plan/src/minio.rs
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/crates/pg-deploy-plan/src/nginx.rs
  - backend-rs/crates/pg-deploy-plan/src/observability.rs
  - backend-rs/crates/pg-deploy-plan/tests/**
  - backend-rs/bins/pgctl/src/commands_provision.rs
  - backend-rs/bins/pgctl/src/db_urls.rs
  - backend-rs/bins/pgctl/src/provision_exec.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
gaps:
  - Sandbox is mandatory: `payment_gateway_sandbox`, `pgw_sandbox`/`pgw_sandbox_session` aliases and Sandbox database provisioning are always planned/provisioned. Fresh/force-fresh emptiness and pre-wipe scripts include the Sandbox database. Emulated provider rows are provisioned by the wired Sandbox 20-family `seed sandbox-providers` stage.
  - Fake Rails runs on its own dedicated PostgreSQL 18 database/role/store (separate from Live/Sandbox/audit/log schemas, PostgreSQL migrations v1/v2 via `fake-rails-rs db migrate`), with provider credentials, persistent webhook RSA key and SSL config rendered by deploy/launchers; SQLite is dev-only and refused by both production validation and the service config. A live multi-host provision of this database plus the all-20 seed is unrecorded.
  - Object-storage vault rows/roots/KEKs/backups are per-plane (`<root>/live|sandbox`, `/v1/planes/{PLANE}`, `pgos2` plane AAD, per-plane HKDF KEK and per-plane backup manifests/escrow); deploy renders fail-closed per-plane KEK keyrings/plane-list/backup env, issues distinct Live/Sandbox client certificate leaves mapped one-to-one (operator/backup `object-storage-client` remains cross-plane privileged), and delivers only the matching core credential set. Pre-schema-52 vault data requires the documented rebuild/copy procedure.
  - External official-provider sandbox / attested testing-server certification is `BLOCKED_EXTERNAL`; live multi-host vault/backup drill and live Patroni/Sentinel handshakes remain unrecorded.
  - "The Patroni/etcd plan is implemented and unit-tested but no live three-node cluster was exercised in CI."
  - "External (operator-managed) PostgreSQL/Redis/MinIO hosts are verified only; pgctl never installs or upgrades them."
  - "ClamAV managed mode needs a signature download on first install; an offline host keeps documents PENDING and only the monitor raises it."
  - "A managed MinIO is HTTP-only by design; `backup.s3_allow_insecure_http` must be true and the daemon mTLS switch must stay false."
  - "`ensure_journal_line_partitions`, the RLS policy and the schema-48 tenant tables come from `core-rs migrate deploy`; the provisioner only calls the function. The runtime roles are converged by the bootstrap SQL."
  - "ClamAV managed mode is not inferred from `services.core.kyb_scanner_mode`; the operator must set `[storage.clamav] mode = managed` (or point `kyb_clamd_address` at an external daemon)."
  - "Database-side `archive_mode`/`archive_command` are not rendered by the Rust provisioners: pg-native archiving relies on `pg_receivewal`, and the `PUT /v1/wal` route plus the WAL-G/Barman modes need an operator/Patroni archive command."
  - "`[storage.*]` overrides are understood only by `pgctl provision`: `pgctl config validate` and `pgctl plan` reject the document as an unknown root key."
  - "Each Sentinel host receives its own `redis-sentinel-<host>` server leaf with the Sentinel host SANs and the `redis-client` leaf for the apply/monitor probes; a live multi-host Sentinel handshake is still not exercised in CI."
---

# Storage Provisioners

## 1. Purpose and scope

This part documents the storage and service provisioners the Rust deploy engine drives through `pgctl provision plan|apply`:

- PostgreSQL 18 primary, replicas and optional Patroni/etcd HA;
- PgBouncer (transaction pooler plus the session alias);
- Redis/Valkey (TLS, ACL users, AOF, optional Sentinel);
- the dedicated audit and operational-log databases;
- ClamAV `clamd` for KYB scanning;
- the shared object-storage vault;
- managed MinIO and the backup daemon (runtime in `deploy.backup`);
- Nginx vhosts and certbot renewal;
- the optional Prometheus/Alertmanager/Grafana stack.

It does not own the host plan (`deploy.planner`), certificates (`deploy.pki`), firewall (`deploy.firewall`) or the pipeline order (`deploy.pipeline`).

## 2. Design intent (extracted and synthesized from ./design)

The storage plane is PostgreSQL 18 only. The design specifies:

- a tuned primary with streaming replicas initialized by `pg_basebackup -R` and physical slots;
- PgBouncer in transaction mode, with a session route for migrations and leader election;
- SCRAM authentication and TLS-only remote connections, with client certificates;
- Redis bound to the private LAN with TLS and a password;
- an append-only audit database with a SHA-256 hash chain;
- a monthly-partitioned log database with retention;
- storage certificates issued by the internal PKI, so every link can run `verify-full`;
- journal-line partition maintenance on a daily cron.

The Rust provisioners implement all of it. The TypeScript provisioners and the self-signed storage certificate are removed. One legacy remnant remains: the Redis plan still emits a best-effort `ufw allow` for its sources (`redis_firewall_script`) beside the authoritative `pgctl firewall` nftables rule.

## 3. As-built architecture

### 3.1 Provisioning model

`pgctl provision plan --file pgctl.toml --target <t> [--mode update|fresh]` renders a `ProvisionPlan`:

```json
{
  "schema": "pgctl.provision-plan/v1",
  "target": "postgres",
  "mode": "update",
  "fingerprint": "sha256:…",
  "hosts": [{ "name": "db-1", "address": "10.0.0.21", "steps": [] }],
  "findings": [],
  "notes": []
}
```

Each step is one of `WriteFile`, `RunScript`, `Sql`, `Packages`, `Verify` or `Systemd`, with a stable `id`, a `restart` policy (`none`/`reload`/`restart`) and an `idempotency_check` (`sha256:<content>:<path>`). The executor stores a convergence marker beside the managed file; identical content is skipped. A plan carries no secret: files use `{{secret:<name>}}` and SQL uses psql variables (`:'name'`), resolved by the executor from the 0600 store.

`pgctl provision apply` (or `plan --execute`) connects through pinned SSH keys, resolves every `secret:<name>` on the control host, uploads `LoadCredential` files with mode 0400, applies steps in order and stops on the first failure. `--target all` prints every plan but stays plan-only; each target keeps its own apply path so a partial run cannot be mistaken for a complete one.

`--mode fresh` installs/clones and is appropriate for a new host. `--mode update` assumes the component exists and converges it; the plan prints that assumption.

### 3.2 PostgreSQL 18

**Install and cluster layout.** Packages: `postgresql-18`, `postgresql-client-18`, `postgresql-contrib-18` (Arch: `postgresql`, `liburing`). `database.pg_version` must be 18. Cluster naming follows the old rule: 5432 is `main`; a replica gets `replica_<host>`; the audit and log tiers get `audit`/`log`; any other port gets its own named cluster with its own data directory, config directory, HBA and `postgresql@18-<cluster>` unit.

**Configuration.** `postgresql.conf` renders `max_connections`, `shared_buffers`, `effective_cache_size`, `work_mem`, `maintenance_work_mem` from `storage.postgres.ram_gb` (the plan prints the 32 GB reference profile when unset and the apply phase sizes from `/proc/meminfo`), `io_method` (`worker` default; `io_uring` opt-in, `auto` re-rendered at apply), `synchronous_commit`, `wal_level = replica`, `wal_compression`, `summarize_wal = on` (required by pg-native delta backups; also rendered in the Patroni `postgresql` parameters), `max_wal_senders`, `max_replication_slots`, `max_slot_wal_keep_size`, `max_wal_size = 16GB`, `min_wal_size = 2GB`, `checkpoint_completion_target`, `random_page_cost`, `track_io_timing`, `log_min_duration_statement`, `log_lock_waits`, `timezone = 'UTC'`, `log_timezone = 'UTC'`. `PG_RAM_GB` is propagated into the provisioner's `ram_gb` even when the plan also derives a co-location share: `PG_RAM_GB=4` renders the 1 GiB/3 GiB profile (25%/75%), while omitting it keeps the telemetry-derived share. The 2026-12-08 fix closed the previous fall-through to the 32 GB reference profile on small hosts.

**TLS and HBA.** `ssl = on`, `ssl_cert_file`/`ssl_key_file` under `<cluster>/tls/{server.crt,server.key}`, `ssl_ca_file = ca.crt`, `ssl_crl_file = crl.pem`, `ssl_min_protocol_version = 'TLSv1.2'`, `password_encryption = 'scram-sha-256'`. `pg_hba.conf` is `hostssl`-only (loopback and every allowed source) with `clientcert=verify-full` for the owner/app rules on direct deployments (default; `verify-ca`/`off` explicit) and `scram-sha-256`; when PgBouncer fronts PostgreSQL its single server certificate cannot match every pooled role (the owner included, because migrations use the session alias), so both rules degrade to `verify-ca` and the planner warns. Plain `host` lines do not exist. The leaf/key/CA/CRL must exist under the cluster TLS directory before the cluster starts; a missing file is a blocking finding.

**External TLS databases.** `database.tls_mode = "external"` supports an operator-managed PostgreSQL/PgBouncer TLS posture without the internal CA. `database.ca_cert`, `database.client_cert` and `database.client_key` are absolute paths on the connecting hosts (the operator installs them with the required ownership/mode), and `database.sslmode` selects the libpq mode. The default is `verify-full` when `ca_cert` is supplied and `require` otherwise; `verify-ca` requires `ca_cert`, and production refuses `require`/`prefer`/`disable` for external TLS. The migration environment, runtime URLs and the backup daemon/drill use only the configured paths; `ca-chain.crt` and the per-role leaves are rendered only for `tls_mode = "managed"`. `tls_mode = "off"` is plaintext/opportunistic and is reported as a production warning. The client mode is imported from `DATABASE_SSL_MODE`/`PG_SSL_MODE`; `PG_TLS_MODE` remains the server-side `storage.postgres.tls` switch.

**Roles and bootstrap.** The bootstrap SQL creates/updates:

- the owner (`gw_core_user` by default), which runs migrations and seeds;
- the application login (`pgw_app_login`), NOBYPASSRLS, granted `pgw_app` and the RLS-scoped `pgw_merchant_rt` group, with DML-only grants and no DDL/UPDATE/DELETE/TRUNCATE on ledger and audit tables;
- the replication role (`gw_replicator`, `REPLICATION LOGIN`);
- one physical slot per replica;
- the database owned by the owner;
- the journal-partition cron (`/etc/cron.d/pg-journal-partitions`, `30 1 * * *`, `ensure_journal_line_partitions(18)`).

The bootstrap also creates and converges the four NOLOGIN runtime roles `pgw_core_rt`, `pgw_merchant_rt`, `pgw_worker_rt` and `pgw_report_ro` (BYPASSRLS only for core/worker, never inherited through membership); the RLS policy `pgw_tenant_isolation` (15 tenant tables) and the schema-48 tables come from `core-rs migrate deploy`, not from this provisioner. The role must not be named `pg_*` (reserved), and the owner/app/replication names are validated.

**Replicas.** `pg_basebackup -h <primary> -p <port> -U <replication> -D <data> -Fp -Xs -P -R -S <slot>` with `PGPASSFILE` (never `PGPASSWORD`; the `.pgpass` is streamed over stdin at 0600), `primary_conninfo` with `sslmode=verify-full`, `sslrootcert` and the slot. `database.pg_replica_rebuild` opts in to wiping a standby; an existing standby is otherwise not rebuilt. `storage.postgres.sync_standbys` renders `synchronous_standby_names` when enabled; replication remains asynchronous by default and there is no automatic promotion outside Patroni.

**Journal partitions.** The core migration owns `ensure_journal_line_partitions`; the provisioner installs the cron that calls it. A missing function is a visible cron error, not a deploy failure.

**HA.** `storage.postgres.ha = "patroni"` switches to the Patroni plan: one etcd member per database node, one `patroni.yml` per node, etcd/Patroni systemd units, a one-shot `bootstrap.post_bootstrap` for roles/database, and internal-CA TLS. `pgctl db switchover|failover --candidate <host> [--execute]` wraps `patronictl`. The plain PostgreSQL plan is skipped in Patroni mode (Patroni owns `postgresql.conf`/`pg_hba.conf`).

### 3.3 PgBouncer

`database.pgbouncer = true` installs and converges PgBouncer on the `pgbouncer` role, or on the primary when no host carries it:

- `[pgbouncer]` with `listen_addr` (private address + loopback by default), `listen_port` (6432), `pool_mode = transaction`, `max_client_conn`, `default_pool_size`, `reserve_pool_size`, `server_lifetime`, `server_idle_timeout`, `max_prepared_statements`;
- `server_tls_sslmode = verify-full`, `server_tls_ca_file`/`server_tls_key_file`/`server_tls_cert_file` and the same for `client_tls_*` (verify-full by default);
- `auth_type = scram-sha-256`, `auth_file = /etc/pgbouncer/userlist.txt` (0600, login roles only; `NOLOGIN` group roles must not appear). The file holds the plaintext password because PgBouncer must authenticate *to PostgreSQL* as the same role; a SCRAM verifier contains only StoredKey/ServerKey and cannot produce a client proof. The file is the only plaintext copy (postgres-owned, 0600), never an env file, unit or log.
- a `[databases]` map: the application database in transaction mode and `pgw_session` in session mode (`pool_size = max(8, 2 × core_nodes + 4)`) plus the mandatory sandbox pair (`pgw_sandbox`, `pgw_sandbox_session`). The `sandbox_database` setting is always populated (no longer conditional on `[sandbox].enabled`).

The session alias carries the singleton-worker leader election and the migrations/seeders owner URL; the ordinary application URL stays transaction-pooled. After applying, the provisioner proves a login through both entries (up to 45 s, private `PGPASSFILE` and the client certificate), retrying once with a PgBouncer restart, so core never starts against a missing session route. The pooler is optional: with `database.pgbouncer = false` the runtime connects directly to PostgreSQL, which is still `hostssl`-only.

### 3.4 Redis and Valkey

`redis.enabled = true` installs `redis` (or `valkey` via `storage.redis.engine`) on the `redis` role, else beside core. The configuration is TLS-only (`port 0` + `tls-port <port>`, `tls-cert-file`, `tls-key-file`, `tls-ca-cert-file`, `tls-auth-clients yes`), `protected-mode yes`, an explicit bind of the private address plus loopback, `appendonly yes` (`everysec`), `maxmemory`/`maxmemory-policy volatile-ttl` (only keys with a TTL are evictable, so a session revocation is not lost), `dir /var/lib/pg-redis`, `supervised systemd`. ACL users `core`, `worker` and `backup` replace `requirepass`; passwords are `{{secret:<name>}}` and resolved at apply time. A systemd drop-in grants `ReadWritePaths=/var/lib/pg-redis`. Verification is `redis-cli --tls ... PING` with the client certificate. Optional Sentinel uses `storage.redis.ha = "sentinel"` and three members. The plan also contains a best-effort `ufw allow` step for the core/backup sources (legacy, only when `ufw` exists); the authoritative ruleset is the nftables plan of `pgctl firewall`.

**Sentinel hosts and TLS.** Sentinel instances are selected from `storage.redis.sentinel_hosts` (`host`, `host:port` or `[v6]:port`), matched to a `[[hosts]]` node by name, SSH address or private/public IP; with no list, three instances run beside the Redis data host. An entry that matches no node is reported as a `PROVISION_REDIS_SENTINEL` warning and cannot be converged by `provision apply` (the executor fails closed when it cannot resolve the host). `pgctl provision apply --target redis` resolves the storage TLS plan and uploads, to the data host **and to every Sentinel host**, `ca.crt` (the CA chain), `crl.pem`, `server.crt`/`server.key` (the listener leaf) and `client.crt`/`client.key` (the `redis-client` leaf), all under `/etc/pg-redis/tls`; the client key is 0600 and root-owned before any daemon changes ownership. The Sentinel `apply-sentinel` and `verify-monitor` probes pass `--cacert ca.crt --cert client.crt --key client.key`, because the Sentinel listener also runs `tls-auth-clients yes`; a certificate-less probe is rejected. Each `sentinel-<n>.conf` also sets `tls-client-cert-file client.crt`/`tls-client-key-file client.key`, so Sentinel's own TLS connections to the Redis instances present the `redis-client` leaf rather than the listener leaf. A missing local `redis-client` leaf stops the run before the first SSH connection (`pgctl pki issue` is named), and the remote `verify-tls-material` step fails closed if any file is absent. The Sentinel listener uses its own `redis-sentinel-<host>` leaf with the Sentinel host SANs.

### 3.5 Audit and log databases

`--target audit-log` installs PostgreSQL on the `audit-db`/`log-db` hosts (or provisions the databases on the primary's cluster when the same host and port are configured) and applies:

- audit: `pg_trgm`, `audit_records` (identity `seq_no`, UUID id, actor/action/entity, before/after JSON, `prev_hash`, `row_hash`), BRIN/trigram/entity indexes, `forbid_audit_mutation()` + trigger on UPDATE/DELETE/TRUNCATE, and `SELECT, INSERT` only for the writer role (`gw_audit_writer`);
- log: `attempt_step_logs` and `http_access_logs` partitioned by `RANGE (created_at)`, indexes, `ensure_log_partitions(partitions_ahead, retention_months)`, initial partitions ahead, `SELECT, INSERT` only for `gw_log_writer`, and `/etc/cron.d/pg-log-partitions` (`15 1 * * *`).

Both are `hostssl`-only with the same client-certificate posture as the primary. When the audit/log node is the primary's own cluster, the provisioner does not rewrite the primary's `postgresql.conf`/`pg_hba.conf`; it creates the roles/databases only. The log database is deliberately not a backup target (ADR-0005).

### 3.6 ClamAV

`storage.clamav.mode` is `disabled` (the default), `managed` or `external`. It is not inferred from `services.core.kyb_scanner_mode`: a managed loopback scanner must be requested explicitly (`[storage.clamav] mode = "managed"`), and an external one sets `address`. Managed mode installs `clamav-daemon` + `clamav-freshclam` (Arch: `clamav`) on every core host, writes a loopback-only `clamd.conf` (`StreamMaxLength`/`MaxFileSize` 32 MB, above the 25 MB KYB upload), downloads the first signature set, disables socket activation, starts `clamd` and waits for `zPING`. A host below 2 GB RAM or a failed first download is a warning: documents stay `PENDING` and the `kyb_scan_backlog` monitor check reports it.

### 3.7 Object storage vault

`--target object-storage` renders the vault plan: service account `pgobjstore`, `/var/lib/pg-object-storage` with plane-scoped `live/` and `sandbox/` roots (each containing `hot`, `cold`, `quarantine`, `tmp`, `.trash`), an `object-storage.env` with no secret (the KEK keyring/plane keyrings are `LoadCredential` files), `OBJECT_STORAGE_PLANES`/`CLIENT_PLANES`, GC/trash/retention settings and a `Type=notify` unit for `/opt/pg/current/bin/object-storage-daemon-rs serve`. mTLS material is delivered through `LoadCredential` and read from `/run/credentials/<unit>/`; the leaves never land inside the vault tree. The listener rule is owned by `pgctl firewall`; the object-storage plan refuses to apply when the 4095 rule is missing instead of writing a second ruleset. The root path must stay under `/var/lib/pg-object-storage/`, and a multi-core or separate-backup topology requires the tier. Deploy issues distinct `object-storage-live-client`/`object-storage-sandbox-client` leaves mapped one-to-one and delivers only matching per-plane KEK keyring/cert credentials to each core (operator/backup `object-storage-client` remains privileged cross-plane material); a pre-schema-52 vault requires rebuilding/copying blobs into the plane roots.

### 3.7a Fake Rails PostgreSQL store and Sandbox provisioning

Fake Rails is provisioned with a dedicated PostgreSQL 18 database/role/password (role names never `pg_*`) and `FAKE_RAILS_STORE=postgres` / `FAKE_RAILS_DATABASE_URL` plus provider auth/SSL credentials; SQLite is refused in production. The Sandbox stage runs `migrate deploy`, `seed base` and `seed sandbox-providers` for all 20 emulator families (independent credentials issued via the Fake Rails control API and sealed in the Vault); the local launchers create/migrate the same database and seed. Strict verification checks `/ready`, control auth, DB plane flags (`system_execution_plane`) and seed presence; `pgctl sandbox sync` is semantic and excludes immutable `gateways` classification.

### 3.8 MinIO and the backup daemon

`--target minio` installs a managed S3 store when `backup.s3_mode = "auto"` resolves to managed (endpoint on the backup host) or is explicitly `managed-minio`: a pinned MinIO release, `minio-user`, `backup.minio.data_dir`, `/etc/default/minio` (root user/secret from `backup.access_key`/`secret_key` credentials, not values), a unit, a health wait and the bucket (`SigV4 PUT`, 200/409). External S3 is verified, never touched. An HTTP endpoint needs `backup.s3_allow_insecure_http = true`; the daemon mTLS switch is independent and stays false in production.

`--target backup-daemon` renders the daemon environment, the hardened unit (`pgbackup`, or `postgres` for co-located WAL-G), the launcher/drop-in, the S3 access/secret `LoadCredential` files, the schedules and the target checks. The runtime behaviour is `deploy.backup`.

### 3.9 Nginx and certbot

`--target nginx` renders six vhosts:

| Site | Portal | Ports | Upload | SSE |
| :--- | :--- | :--- | ---: | :--- |
| `admin-lan` | admin | 8443 | 25m | — |
| `merchant-public` | merchant | 80 / 443 | 25m | `/api/v1/merchant/pos/screens/<id>/stream` |
| `merchant-lan` | merchant | 8081 | 25m | same |
| `checkout-public` | checkout | 80 / 443 | 10m | `/api/v1/pay/<t>/logs/<id>/status` |
| `checkout-lan` | checkout | 8082 | 10m | same |
| `fake-rails` | Fake Rails | 8444 | 25m | `/portal-api/transactions/stream` |

Every vhost sets modern TLS 1.2/1.3, HSTS, OCSP stapling on CA-signed certificates, `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `Permissions-Policy` and a per-portal `Content-Security-Policy`. The admin vhost stays LAN-only with an explicit CIDR allowlist and `deny all;`. `tls.mode = certbot` writes `pg-certbot-renew.service`/`.timer` with `systemctl reload nginx` on hosts that serve at least one ACME vhost; `custom` and `self-signed` skip certbot. A certificate the vhost references must exist; the plan fails closed otherwise.

### 3.10 Observability

`--target observability` (when `[observability].enabled`) installs Prometheus, Alertmanager, Grafana, `node_exporter` on every host, `postgres_exporter` beside the primary and an optional scrape target for an operator-provided `redis_exporter`. Prometheus scrapes the loopback `/metrics` listeners (`core-rs` on 9600, exporters on their ports) and loads the baseline money-path rules plus `[observability].alert_rules`; the stack is LAN-only and never public. Grafana's admin password is a `LoadCredential`.

### 3.11 Fresh and update semantics

- `--mode fresh` creates packages, user, directories, cluster/replica data, roles, databases and units. On a host with existing data it does not silently overwrite; a replica is rebuilt only with `database.pg_replica_rebuild`.
- `--mode update` converges: skip unchanged files, `reload` on a config change, `restart` only for restart-only settings, `pending_restart` or a down unit. The executor never restarts a healthy service for a byte-identical plan.
- A failed step stops the host; the marker of the failed step stays absent so the next run retries it.

## 4. Contracts and invariants

- PostgreSQL 18 is the only runtime database; no MySQL/MariaDB path exists.
- Every remote database rule is `hostssl` with SCRAM and a client certificate by default.
- The application role can DML but not DDL, `UPDATE`/`DELETE`/`TRUNCATE` on ledger/audit tables; the owner runs migrations/seeds only.
- The session alias `pgw_session` exists whenever PgBouncer is enabled, and core refuses to boot without it.
- The audit table is append-only at trigger and grant level; the log retention function drops only matching monthly partitions.
- Redis is TLS-only, password/ACL protected, bound to private/loopback and configured with AOF + volatile-ttl.
- The object-storage KEK is a credential, never an environment value; the vault path stays under `/var/lib/pg-object-storage/`.
- No provisioner writes a database or KMS secret to an edge host.
- Plans are pure, deterministic and secret-free; apply resolves secrets on the control host.
- A managed component is restarted only for a restart-only change; otherwise reload or no-op.

## 5. Data / API / config / deployment surface

### Targets

| `--target` | Components | Host role |
| :--- | :--- | :--- |
| `postgres` | PostgreSQL 18 primary/replicas, or Patroni + etcd | `pg-primary`, `pg-replica` |
| `pgbouncer` | PgBouncer transaction/session pooler | `pgbouncer` (or the primary) |
| `redis` | Redis/Valkey, optional Sentinel | `redis` (or core) |
| `audit-log` | Audit and operational-log databases | `audit-db`, `log-db` |
| `clamav` | Managed `clamd` beside core | core hosts |
| `object-storage` | Shared vault daemon | `object-storage` |
| `minio` | Managed S3 store | backup host |
| `backup-daemon` | Backup and PITR daemon | `backup` |
| `nginx` | Portal vhosts and certbot units | edge hosts |
| `observability` | Prometheus/Alertmanager/Grafana/exporters | `[observability].host` |
| `all` | Prints every plan (plan-only) | — |

### Commands

```bash
pgctl provision plan --file pgctl.toml --target postgres [--mode fresh|update] [--out plan.json]
pgctl provision apply --file pgctl.toml --target postgres --secrets secrets.env
pgctl provision plan --file pgctl.toml --target all --out all-plans.json
pgctl db switchover --file pgctl.toml --candidate db-2 [--execute]
pgctl db failover --file pgctl.toml --candidate db-3 [--execute]
```

`--target all` is plan-only; apply one target at a time. `--mode` defaults to `update`.

### Configuration

- `[database]` (mode, host, port, roles/passwords, PgBouncer, `tls`/`tls_mode`, `ca_cert`/`client_cert`/`client_key`/`sslmode`, `pg_*` tuning), `[redis]`, `[audit_database]`, `[log_database]`, `[object_storage]`, `[backup]`, `[services.*]`, `[tls]`, `[observability]`.
- `[storage.*]` overrides: `postgres` (`version`, `ram_gb`, `io_method`, `synchronous_commit`, `sync_standbys`, `max_connections`, `work_mem_mb`, `max_replication_slots`, `max_wal_senders`, `ha`, `tls`, `client_cert`, `replica_rebuild`, `roles`), `pgbouncer`, `patroni` (`scope`, `namespace`, ports), `redis` (`engine`, `acl`, `maxmemory`, `ha`, `sentinel_port`, `sentinel_quorum`, `sentinel_hosts`), `audit`, `log`, `clamav` (`mode`, `address`, `stream_max_size`).

### Generated files

- `/etc/postgresql/18/<cluster>/conf.d/zz-pg-switch.conf`, `pg_hba.conf`, `tls/{server.crt,server.key,ca.crt,ca-chain.crt,crl.pem}`
- `/etc/pgbouncer/pgbouncer.ini`, `/etc/pgbouncer/userlist.txt`, `/etc/systemd/system/pgbouncer.service.d/zz-pg-switch.conf`
- `/etc/pg-redis/redis.conf` and its drop-ins, `/etc/pg-redis/tls/*`, `/etc/pg-redis/sentinel-<n>.conf`, `pg-redis-sentinel-<n>.service`
- `/etc/clamav/clamd.conf`
- `/etc/pg-object-storage/object-storage.env`, `pg-object-storage-daemon.service`
- `/etc/pg/minio/*`, `/etc/default/minio`
- `/etc/pg-backup/backup.env`, `/etc/systemd/system/pg-backup-daemon.service`
- `/etc/nginx/conf.d/pg-*.conf`, `/etc/systemd/system/pg-certbot-renew.{service,timer}`
- `/etc/prometheus/**`, `/etc/alertmanager/**`, `/etc/grafana/**`, the exporter units
- `/etc/cron.d/pg-journal-partitions`, `/etc/cron.d/pg-log-partitions`

## 6. Operational usage

```bash
# PostgreSQL only, preview then converge
pgctl provision plan --file pgctl.toml --target postgres --out /tmp/pg-plan.json
PGCTL_SECRETS_FILE=secrets.env pgctl provision apply --file pgctl.toml --target postgres

# Inspect the cluster
ssh db-1 'sudo -u postgres psql -c "select * from pg_replication_slots"'
ssh db-1 'sudo -u postgres psql -c "select application_name,state,sync_state from pg_stat_replication"'
ssh db-1 'sudo systemctl status pgbouncer'
ssh db-1 'sudo -u postgres psql -h 127.0.0.1 -p 6432 -U <app> -d <db> -c "select 1"'

# Redis TLS
redis-cli --tls --cacert ca.crt --cert redis-client.crt --key redis-client.key -h <ip> -p 6379 PING

# Backup daemon
sudo systemctl status pg-backup-daemon
sudo journalctl -u pg-backup-daemon --since '1 hour ago'
```

A `--mode update` run that reports every step as skipped means the host already matches the plan. If PgBouncer was reloaded but the session alias is not yet served, the provisioner restarts it once and retries; a repeated failure points at the client certificate or the alias definition.

## 7. Status and deviations

### Implemented

- PostgreSQL 18 install, tuning, TLS, `hostssl`-only HBA, roles, slots, replicas, journal cron.
- PgBouncer transaction pool, session alias, TLS on both legs, login verification.
- Redis TLS-only listener, ACL users, AOF, volatile-ttl, optional Sentinel.
- Sentinel hosts receive the CA, their own `redis-sentinel-<host>` server leaf and the `redis-client` leaf; the apply/monitor probes present it and a missing leaf fails closed.
- Audit/log databases with append-only grants, monthly partitions, retention cron.
- Managed ClamAV, per-plane object-storage vault, managed MinIO and the backup daemon unit/env; dedicated Fake Rails PostgreSQL database/role/store provisioning.
- Nginx vhosts with security headers and certbot units; observability stack.
- Convergence markers, credential upload and fail-closed verification.

### Partial

- Patroni/etcd is plan- and unit-tested, no live three-node run.
- External databases/caches are verified, not managed.
- `[storage.*]` overrides are loaded only by `pgctl provision`; `pgctl config validate`/`plan` reject that document shape.
- Per-plane object-storage deploy issues distinct `object-storage-live-client`/`object-storage-sandbox-client` leaves mapped one-to-one and fail-closed per-plane KEK keyrings; pre-schema-52 manual vault migration and live two-host vault/backup drills remain pending.
- Fake Rails PG store/Sandbox seed provisioning is wired and covered by unit/scratch-PG tests; a live multi-host fresh provision is unrecorded.

### Missing / deferred

- Automatic failover outside Patroni.
- A managed Redis provider beyond Redis/Valkey + Sentinel.
- A managed S3 provider other than MinIO.
- Storage plan coverage of an operator-managed object store's lifecycle.

### Known risks

- A production PgBouncer with `client_tls_sslmode = verify-full` needs the client leaf installed before the first apply; a missing leaf makes login verification fail and stops the run.
- `listen_addresses` on the private address relies on the firewall and HBA; a misconfigured allowlist can expose 5432.
- A separate Sentinel host gets its own `redis-sentinel-<host>` server leaf; the live multi-host apply and Sentinel↔Redis handshake are not exercised in CI.
- The log retention function is destructive by design; a wrong `retention_months` drops recent partitions.
- `--mode fresh` on a host with an existing but unmanaged cluster does not adopt it; it plans a new cluster and may collide on the port.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p pg-deploy-plan
cargo test -p pgctl --lib provision
```

Covered: PostgreSQL tuning/HBA/TLS rendering, role and replica SQL, slot naming, transactional convergence, PgBouncer ini/userlist/session alias, Redis TLS/ACL/AOF, Sentinel host selection (names, addresses, `host:port`, `[v6]:port`) and the `redis-client` leaf on every Sentinel host, audit/log DDL and partition cron, ClamAV plan modes, per-plane object-storage plan/env/KEK, MinIO, backup-daemon, Fake Rails PostgreSQL store/Sandbox seed provisioning, Nginx and observability plans, credential resolution and upload, idempotency checks and executor failure handling. Audit-closure targeted/integrated verification (2026-12-17): `pg-deploy-config` 121, `pg-deploy-plan` 289 + 3, `pg-provider-policy` 7, `pgctl` 546 + 4, `pg-objstore` 35+1, `object-storage-daemon-rs` 18, `backup-daemon-rs` 135 lib + manifest/config/drill tests; workspace suite green on fresh PostgreSQL 18 + Redis; schema 52 migration 81 applied to Live+Sandbox scratch; admin `object-storage`/worker tests pass.

Not covered: a real PostgreSQL install/replica stream, a live Patroni/etcd cluster, real MinIO/S3, a live `clamd` signature download, a live multi-host two-plane vault backup/restore drill, or a multi-host apply in CI.

## 9. Source references

### Design sections

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` sections 4 and 6.3.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` sections 5-6 and 9.
- `design/14-rust-port/04_database_v2.md`, `07_deploy_engine_v2.md`.

### Code paths

- `backend-rs/crates/pg-deploy-plan/src/storage/**`: every storage target.
- `backend-rs/crates/pg-deploy-plan/src/{object_storage,minio,backup_daemon,nginx,observability}.rs`: service tiers.
- `backend-rs/bins/pgctl/src/{commands_provision.rs,db_urls.rs,provision_exec.rs,credential_upload.rs}`: plan/apply, URL composition, secret resolution, upload.
- `backend-rs/crates/pg-deploy-config/src/{model,validate,import_env}.rs`: the configuration fields and the TLS posture rules/import keys.

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/stale-claims-register.md`

## 10. Change history

- 2026-12-17 — Documentation updated for mandatory Sandbox/Fake Rails and per-plane object-storage config; Sandbox database/provisioning always planned; provider-aware seed stage wired.
- 2026-12-17 (audit closure) — Dedicated Fake Rails PostgreSQL 18 database/role/store/provisioning/provider-credential/SSL wiring; 20-family Sandbox provider seed with independent Vault-sealed credentials; per-plane object-storage roots/KEK env/ACLs/backup config (schema 52 migration 81; schema 53 migration 82 tolerance), distinct per-plane client leaves and fail-closed KEK keyrings; strict verification and semantic sandbox sync; workspace green on fresh PostgreSQL 18 + Redis; live multi-host deploy/drills and manual pre-schema-52 vault upgrade remain unrecorded.

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust provisioners (`pg-deploy-plan` + `pgctl provision apply`); the TypeScript provisioners and self-signed storage certificates are retired, the Redis `ufw` remnant is documented as legacy.
- 2026-12-03 (remote single-server hardening): fixes found deploying to Ubuntu 26.04 — `pg_controldata` resolved from `/usr/lib/postgresql/<major>/bin`; storage `ca.crt` installs the CA chain; login roles store a deterministic SCRAM-SHA-256 verifier (`{{scram:<name>}}` / `<name>_scram`, `bins/pgctl/src/scram.rs`); PgBouncer `LogsDirectory=`, TCP readiness probe and bounded login checks that run privileged with the uploaded role leaves (`/etc/pg/credentials/pg-client`). Executor: file markers include owner/group/mode; a daemon apply step's marker hashes its input steps' desired state so drift from an interrupted run is applied; TLS-material steps reload; secret-bearing scripts run from root-only files under `/run/pgctl` instead of `bash -c` argv. **2026-12-05 correction:** the PgBouncer userlist now carries the plaintext password, not a verifier; a verifier cannot complete PostgreSQL's SCRAM server handshake, which failed every owner login as `password authentication failed` even though `pg_authid` and the userlist verifier matched byte for byte.
- 2026-12-04 (deploy-engine hardening): `credentials_for_config` adds `obj-client-cert` (`object-storage-client.crt`) and `obj-client-key` (`object-storage-client.key`) to `pg-core*` when object storage mTLS is enabled; `systemd::credential_environment_lines` exports `OBJECT_STORAGE_TLS_*=%d/...` in the systemd unit while `service_env::RemoteSystemd` strips literal `%d/` `MTLS_*` and `OBJECT_STORAGE_TLS_*` values from `config.env` (`EnvironmentFile=` does not expand `%d/`).
- 2026-12-06 (DC-13, Patroni/etcd TLS): `pgctl pki` adds `patroni-<host>` and `etcd-<host>` server-client leaves for every database node when `storage.postgres.ha = "patroni"`; the storage TLS plan lists both `patroni.tls_dir()` and `etcd_tls_dir()`; `pgctl provision apply --target postgres` uploads `server.crt/key`, `ca.crt` and `crl.pem` to `/etc/patroni/tls` and `/etc/etcd/tls` and no longer rewrites a Patroni leaf into `/etc/postgresql/18/<cluster>/tls`. `verify-tls-material` fails closed until all four files exist; a live three-node Patroni/etcd cluster remains a lab item.
- 2026-12-06 (DC-06, Redis Sentinel TLS): Sentinel hosts are resolved from `storage.redis.sentinel_hosts` to `[[hosts]]` nodes and `pgctl provision apply --target redis` now uploads `ca.crt`, `server.crt/key` and `redis-client` `client.crt/key` (0600) to every Sentinel host under `/etc/pg-redis/tls` before `verify-tls-material`; the Sentinel apply/monitor probes present `redis-client` (`tls-auth-clients yes`) and `tls-client-cert-file`/`tls-client-key-file` make Sentinel's Redis connections use the same leaf. A missing local leaf is a precondition error before SSH; an unresolved Sentinel entry is a `PROVISION_REDIS_SENTINEL` warning and apply fails closed. Tests cover a multi-Sentinel topology on separate hosts and the missing-leaf failure. The Sentinel listener now uses its own per-Sentinel server leaf with the Sentinel host SANs; remaining: a live multi-host handshake is not exercised in CI.
- 2026-12-06 (DC-05 external TLS databases): added `database.tls_mode` (`managed`/`external`/`off`, default `managed` when the legacy `tls = true` is used), `database.ca_cert`/`client_cert`/`client_key` (absolute operator paths on the connecting hosts) and `database.sslmode`; importer keys `DATABASE_TLS_MODE`, `DATABASE_SSL_MODE`/`PG_SSL_MODE`, `DATABASE_CA_CERT`, `DATABASE_CLIENT_CERT`, `DATABASE_CLIENT_KEY`. Managed clusters keep the internal CA and `verify-full`; external TLS uses the configured material or the host root store, and production requires `verify-full`/`verify-ca` (with a CA for `verify-ca`). Migration URLs, runtime URLs and the backup daemon/launcher render the external material instead of `ca-chain.crt`/role leaves.

- 2026-12-17 — Mandatory Sandbox database/PgBouncer aliases, shared-vault orphan sweep disabled unconditionally while Sandbox is mandatory, provider-policy core env rendering for testing-server attestation/Sandbox Fake Rails credentials.
