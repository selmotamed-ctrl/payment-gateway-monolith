---
id: deploy.backup
title: Backup Daemon
status: implemented
confidence: high
last_verified: 2026-12-19
verified_against: round4-remediation-2026-12-19
code:
  - backend-rs/bins/backup-daemon-rs/src/**
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/backup-daemon-rs/tests/object_storage_manifest_test.rs
  - backend-rs/crates/pg-deploy-plan/src/minio.rs
  - backend-rs/bins/pgctl/src/commands_provision.rs
  - backend-rs/bins/pgctl/src/credential_upload.rs
  - backend-rs/bins/pgctl/src/release/build.rs
  - backend-rs/bins/pgctl/src/pki/catalog.rs
  - backend-rs/bins/core-rs/src/routes/admin_system/system.rs
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/wal-fetch/src/**
  - backend-rs/tools/lab/**
design_sources:
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#5-segment-4--backup-management-orchestrator--admin-control-plane-pg-backup-daemon--core-back--admin-front
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#52-core-back--admin-front-backup-management-api-contract
  - design/02-storage-and-performance/backup_engine_reliability_architecture_and_test_plan.md
tests:
  - backend-rs/bins/backup-daemon-rs/tests/**
  - backend-rs/bins/backup-daemon-rs/src/**
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/pgctl/src/commands_provision.rs
gaps:
  - Per-plane object-storage backup is implemented: `OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX`, repository prefixes `object-blobs/<plane>/`, v2 manifests `object-storage/<plane>/active-manifest.json`, plane-separated KEK escrow, `restore-objects` CLI and per-plane restore drills that reject cross-plane metadata/envelopes (migration 81 plane columns/claim recovery); tests cover plane-scoped repositories/manifests/escrow/decrypt. Deploy now issues distinct Live/Sandbox client leaves and separate fail-closed per-plane KEK keyrings to matching cores while the backup daemon receives both distinct plane keyrings/credentials as privileged backup material; residual: pre-schema-52 shared-vault repository layouts are not read by the new per-plane drill and a live two-host vault/backup drill is unrecorded.
  - Backup/reset semantics for the mandatory Sandbox plane and Fake Rails: Sandbox PostgreSQL and the Fake Rails PostgreSQL store are not logical backup targets (deterministic rebuild/reset is assumed), while a physical cluster backup at the shared primary still includes `payment_gateway_sandbox` (must never be restored into Live). A per-plane Sandbox database backup target is not implemented; `BACKUP_SANDBOX_PG_*` guards scratch Sandbox drill access in production.
  - "The two-host laboratory was run for the pg-native engine on one LAN pair; WAL-G and Barman are retained as explicit options but have no live run, and a multi-node/replica/PgBouncer topology is unexercised."
  - "The Rust provisioners do not render database-side `archive_mode`/`archive_command`; pg-native relies on `pg_receivewal`, while the `PUT /v1/wal` route and the WAL-G/Barman modes need an operator/Patroni archive command."
  - "The labs are manual (`LAB_*`, `pgctl lab`), not part of CI."
  - "The single-instance lock protects one state directory on one host; two daemons on different hosts sharing one S3 bucket are not detected."
  - "Native restore supports the default tablespace layout only; a cluster with extra tablespaces is refused at backup time rather than restored."
  - "The log database is not a daemon target (ADR-0005); adding one changes the target enum, the core API and the admin UI together."
  - "Object-storage per-plane parity/manifest/escrow/drill tests pass with real/local repositories and a two-host lab remains manual; a live two-host per-plane vault drill is not recorded."
---

# Backup Daemon

## 1. Purpose and scope

`pg-backup-daemon` (Rust binary `backup-daemon-rs`) is the backup and point-in-time-recovery control plane for the storage tier. It takes full/delta/logical backups, archives WAL continuously, keeps an authenticated-encrypted multi-tier repository, owns the full/delta/drill schedule, keeps a signed catalog, exposes an mTLS HTTP API and runs scratch-cluster restore drills that check ledger and audit invariants.

It does not own the PostgreSQL cluster (the provisioner does), the approval workflow (core does) or the backup UI (`admin-front`). Database-side `archive_command` is currently an operator/Patroni step, not a rendered provisioner setting (see the gaps).

The TypeScript daemon (`deploy/backup-daemon`, Bun + `node:tls` bridge) is retired. The Rust daemon is `/opt/pg/current/bin/backup-daemon-rs serve`, rendered by `pg-deploy-plan::backup_daemon`.

## 2. Design intent (extracted and synthesized from ./design)

The design calls for a topology-agnostic backup control plane with:

- full and incremental physical backups, verified before they count;
- continuous WAL archiving, so a lost primary loses no committed transaction;
- an encrypted repository with a local tier, an S3 tier and an off-site copy;
- signed manifests and a catalog that survives a fresh backup host;
- a schedule and retention driven by the live maker-checker policy;
- restore drills that prove ledger and audit invariants, never touching production;
- per-role mTLS: the database hosts may push WAL and do nothing else.

`design/02-storage-and-performance/backup_engine_reliability_architecture_and_test_plan.md` added the root-cause audit; this part records where the implementation deviates.

## 3. As-built architecture

### 3.1 Process lifecycle

`main.rs` loads and validates the environment, builds the storage tiers, loads the catalog (recovering the encrypted mirror when local state is gone), builds the engine with the live policy, restores run history from manifests when no catalog exists, creates one shared job queue, the drill runner, the scheduler and the server, then starts the WAL workers and the scheduler. `SIGTERM`/`SIGINT` stops the scheduler and server, waits up to 15 s for in-flight work, stops the workers and flushes the catalog mirror.

A pid lock (`<catalog>/daemon.lock`) refuses a second daemon on the same state directory; a stale or recycled pid is taken over. A second daemon on another host sharing the same bucket is not detected.

### 3.2 Engines

`backup.engine` selects the engine:

| Engine | Where it runs | Needs |
| :--- | :--- | :--- |
| `pg-native` (default; `auto` resolves here) | same host or a dedicated backup host | PostgreSQL 18 client/server binaries, `zstd`, `tar`; S3 optional |
| `wal-g` | the primary's host (reads `PGDATA`, peer auth as `postgres`) | `wal-g`, S3 |
| `barman` | a dedicated backup host | `barman`, `barman-cloud-*`, S3 |

`audit_db` is a dedicated physical backup when the audit cluster is separate, and a logical dump plus a signed manifest when it shares the primary's cluster. `target=all` expands to `postgres_core`, `audit_db` (when configured) and `redis` (when `REDIS_URL` is set); a missing audit database is skipped for `all` and an error for an explicit request. The log database is deliberately excluded (ADR-0005). The Sandbox database and Fake Rails PostgreSQL store are not logical backup targets; a physical `pg_basebackup` of a shared primary cluster still captures the Sandbox database, so restore drills/restores must treat Sandbox data as rebuildable and never promote it into Live. Object storage is backed up independently per plane (`OBJECT_STORAGE_BACKUP_PLANES`).

**pg-native full backup.** `pg_basebackup --format=tar --wal-method=stream --checkpoint=fast --manifest-checksums=SHA256` — verified with `pg_verifybackup --format=tar --no-parse-wal` — then `tar -> zstd -> AES-256-GCM` into every configured tier. A cluster with non-default tablespaces is refused before any backup is produced; a backup containing anything beyond `base.tar`, `pg_wal.tar` and `backup_manifest` is refused. A logical `pg_dump --format=custom --compress=zstd:6` of the core and audit databases is stored with every full backup and checked with `pg_restore --list`. Redis is dumped with `redis-cli --rdb`.

**Delta.** `pg_basebackup --incremental=<parent backup_manifest>` (PostgreSQL 17+). It requires `summarize_wal = on`, a previous verified backup and the parent manifest; it never silently becomes a full. The parent manifest is kept under `<catalog>/manifests/` and recovered from the parent artifact when local state is gone.

**Continuous WAL.** Two de-duplicated paths:

1. `pg_receivewal --synchronous` (supervised, restart with backoff) against a persistent slot; finished segments are encrypted into the repository, the `.partial` segment stays for a restore.
2. The database's `archive_command` may upload with `PUT /v1/wal/:target/:file` over mTLS using the `wal-archive-client` certificate. The route is implemented and tested; the Rust provisioners do not render `archive_mode`/`archive_command` today, so this path is for an operator/Patroni-managed archive command, and pg-native's default continuous path is `pg_receivewal`.

Ingest is idempotent (same bytes acknowledged), refuses different bytes for an existing name with 409 (the archive is never overwritten) and acknowledges once the first tier is stored; other tiers are mirrored asynchronously with retry and periodic reconciliation. A conflicting streamed segment is quarantined under the spool `conflicts/`.

**Disaster recovery (“latest”).** `POST /v1/drills/run {"latest": true}` omits `recovery_target_*`, so PostgreSQL replays every archived segment and the streamed `.partial` one and promotes when WAL ends. All three engines support it. This is how a lost primary is rehearsed from the backup host alone.

**Restore.** Picks the newest verified backup at or before the target time, resolves its chain to a full backup, fetches each artifact from the first tier whose copy matches the signed SHA-256 (a damaged local copy falls through to the next tier), decrypts, extracts, runs `pg_combinebackup` for chains, extracts the newest `pg_wal.tar`, and returns a recovery fragment whose `restore_command` is `<program> wal-fetch <target> %f %p`. `recovery_target_time` uses a numeric UTC offset because PostgreSQL rejects an ISO `Z` suffix in its configuration.

**`WAL_FETCH_BIN`.** The default program is the daemon binary itself (`backup-daemon-rs wal-fetch <target> %f %p`), which decrypts the pg-native envelope. The standalone `wal-fetch` binary has a different argument list (`wal-fetch <archive> …`) and cannot decrypt the sealed repository; naming it in `WAL_FETCH_BIN` fails closed with an actionable error. The contract is deliberate: a restore never silently misses WAL because two similar helpers were confused.

**Retention.** Whole chains older than the live policy's full-retention window are removed with their artifacts and dumps; the newest full backup and its deltas are never removed; WAL older than the first segment of the oldest retained full and older than the WAL retention is removed; timeline history files are kept; a tampered manifest is ignored and never triggers deletes. WAL-G prunes from the same policy; Barman keeps server-side retention.

**Archive lag and stream lag.** Archive lag counts only while a completed segment is waiting or the archiver is failing, so an idle database does not alarm. `wal-stream-<target>` reads `pg_replication_slots.restart_lsn` and is unhealthy above `BACKUP_STREAM_ALERT_BYTES` (default 256 MiB), which catches a stream that is a gigabyte behind even while `pg_stat_archiver` looks fine.

**Health.** Reports every storage tier (local, S3, off-site), the primary (and dedicated audit) cluster, Redis, `wal-stream-<target>`, the WAL mirror backlog and WAL lag from `pg_stat_archiver`.

### 3.3 Repository and encryption

Three tiers behind one interface, addressed by relative keys (`backups/<target>/<id>.tar.zst.enc`, `wal/<target>/<segment>.zst.enc`, `logical/<db>/<id>.dump.enc`, `catalog/catalog.json.enc`): a local repository, S3/MinIO/R2 (SigV4) and an off-site vault (`rsync` + remote `sha256sum`, or `rclone`). The vault is append-only unless `backup.secondary_mirror_delete = true`. The local repository, and S3 when configured, are required for a write to succeed; the vault is best effort. S3 is optional for pg-native.

`crypto.rs` writes `PGBKv3 | version | salt(16) | noncePrefix(7)` followed by frames `final(1) | len(uint32be) | AES-256-GCM ciphertext | tag(16)` (R1 P2), with the per-object key `HKDF-SHA256(master, salt, "pg-backup-v2:payload:<target>:<id>")` and the header plus `<target>:<id>`, chunk index and final flag as additional data. Every frame is authenticated, so a modified or reordered blob fails closed and leaves no partial plaintext. Sealing streams the plaintext through a 1 MiB buffer (compression via the `zstd` CLI runs file-to-file) and opening decrypts frame by frame; the whole artifact is never buffered. `seal_buffer` keeps the historical `PGBKv2 | version | salt(16) | iv(12) | ciphertext | tag(16)` single-tag layout for the small catalog payload. `open_to_buffer` dispatches on the envelope magic and stream-decrypts either format, so `wal-fetch` (WAL PITR) and the WAL duplicate check work on v3 artifacts; `open_to_file` also reads pre-change `PGBKv2` artifacts. A live drill replayed WAL past the backup end LSN through `wal-fetch`, proving the restore path. Compression precedes encryption. Manifest times come from the primary's `clock_timestamp()` (falling back to the local clock); manifests record LSNs, WAL range, parent, sizes, plaintext/ciphertext SHA-256, encryption metadata, the `pg_verifybackup` result and tiers, and are HMAC-SHA256 signed. A manifest that does not verify is ignored; object-storage backup manifests are HMAC-SHA256 authenticated with a master-derived plane-separated key and restore/drill rejects unsigned, tampered, missing-manifest or cross-plane-identity objects.

**Rollback constraint.** PGBKv3 is forward-only. The reader in this release accepts both v3 and the pre-change v2, but an older daemon release only understands v2, so once this release has written v3 WAL or backups a binary rollback cannot restore them. After an upgrade, keep a v3-capable daemon available for restores (or complete restores before downgrading); do not treat the backup tier as freely rollback-compatible. A compressed v3 restore also stages the decrypted compressed payload in the system temp directory (`tempfile::tempdir()`) before decompressing to the destination, so `TMPDIR` must have room for the largest compressed restore.

**Startup and duplicate handling (R1 P2).** `startup::sweep_stale_staging` removes staging files and per-run working directories older than 24 h (bounded walk, files only unless a directory is empty), so a crashed multi-GB run cannot fill the disk. A bounded, 5-minute TTL cache of verified `(WAL key → plaintext SHA-256)` pairs keeps `archive_command` retries from downloading and decrypting the stored segment again; a cache hit is only trusted while the primary artifact still exists, so a retention delete is not acked as a duplicate. When the local catalog is corrupt, `CatalogStore::load` tries the signed encrypted mirror before falling back to an empty history (torn-catalog recovery); the recovered flag is exposed, and the daemon then merges the repository manifests by id so a recent run the mirror missed is not lost.

### 3.4 HTTP API, roles and job queue

Bodies other than WAL are capped at 256 KiB; responses are `no-store` with recursive credential redaction.

| Method | Path | Role | Purpose |
| :--- | :--- | :--- | :--- |
| GET | `/health` | control | liveness, engine mode, version |
| GET | `/v1/overview` | control | health, WAL, targets, policy, scheduler, jobs, WAL archive, recent runs/drills |
| POST | `/v1/backups/trigger` | control | `{ target, kind }` → 202 `{ backupJobId, queuePosition }` |
| POST | `/v1/drills/run` | control | `{ requestedBy?, targetTime?, latest? }` → 202 |
| PUT | `/v1/policy` | control | full policy object |
| GET | `/v1/runs`, `/v1/drills` | control | `limit` 1-500 |
| PUT | `/v1/wal/:target/:file` | wal | raw WAL body ≤ `BACKUP_WAL_PUSH_MAX_BYTES`; 200/409/413/400/501 |

**mTLS roles.** The listener verifies the client chain and classifies the leaf CN: `BACKUP_ALLOWED_CLIENT_CNS` (default `backup-client`) is `control` (everything except WAL upload); `BACKUP_WAL_CLIENT_CNS` (default `wal-archive-client`) is `wal` (only `PUT /v1/wal/...`); anything else is 403. A database host therefore can push WAL but cannot read the catalog, change the policy or trigger jobs. `BACKUP_ALLOW_INSECURE_HTTP=true` (development only) serves plain HTTP with role `open`.

The ntex server uses the ntex 4 wildcard route `/{tail}*`. The Actix-style `/{tail:.*}` matched
only one path segment: `/health` answered while every `/v1/...` route returned a bodyless 404.
The process entry point is `#[ntex::main(name = "backup-daemon-rs", signals = true)]`; a
`#[tokio::main]` entry builds the runtime without the ntex `System` and panics with
`System is not running` when the server starts.

**Job queue.** Every backup and drill, HTTP or scheduled, runs through one FIFO queue, one job at a time; a scheduled slot that finds the queue busy is skipped with a warning; the queue holds 25 waiting jobs, beyond which a request gets 429 and a FAILED run row. `Idempotency-Key` (1-128 chars of `[A-Za-z0-9._:-]`) returns 202 with the original job id and `deduplicated: true`; keys are scoped per route, expire after 24 h and the dedupe check + enqueue are atomic.

**Restart behaviour.** Keys persist to `<catalog>/idempotency-keys.json`. At boot, `QUEUED`/`RUNNING` runs from the previous process are marked `FAILED` (“interrupted…”), and keys are restored only for jobs that really finished, so an operator retry starts a fresh job instead of being handed a dead one.

### 3.5 Scheduler, catalog and mirror

The scheduler enqueues through the shared queue. The catalog keeps runs, drills and policy in one atomically written JSON file and, when a mirror is configured, uploads an encrypted HMAC-signed copy to every tier after each save (latest wins, never blocks a write). With no local catalog it recovers from the first tier whose copy decrypts and verifies; a tampered or wrong-key copy is ignored. `importRuns` merges history rebuilt from manifests.

### 3.6 Restore drill

`drill.rs` (target time defaults to now − 5 minutes, never in the future):

1. Stops and clears the scratch cluster; recovers the core cluster (and the audit cluster when dedicated).
2. Makes the data directory startable: a physical backup holds `PGDATA` only and Debian-style clusters keep `postgresql.conf`/`pg_hba.conf` outside it, so a minimal config sized from `pg_controldata` is generated.
3. Appends recovery settings and forces archiving off (`archive_mode=off`, `archive_command=''`, no slot/standby names, `ssl=off`). Without this a promoted scratch cluster pushed timeline-2 WAL into the production archive.
4. Starts on loopback, waits for recovery and promotion (up to `BACKUP_RECOVERY_TIMEOUT_MS`), and prints the server log tail on failure.
5. Runs three checks: double-entry zero drift, sharded balance parity and the audit hash chain. When object storage is configured it compares each plane's full restored ACTIVE object set with `object-storage/<plane>/active-manifest.json` (v2 manifest; missing/extra/changed or cross-plane metadata fail) and decrypts a bounded sample with that plane's escrowed keyring. Core queries run as the primary user; audit queries run as the audit user.
6. Signs the report with HMAC-SHA256 and destroys the scratch cluster.

The audit chain accepts the trigger's canonical JSON form or the application's stable JSON; `seq_no` must be gap-free so a deleted row is detected. In a shared cluster a missing audit database is restored from the newest logical dump into the same scratch cluster. Object blobs come from `OBJECT_STORAGE_ROOT_DIR/<plane>` when the vault is local, or over mTLS with the client certificate. The drill seals per-plane KEK keyrings (`object-storage/<plane>/kek-escrow*.enc`) and tries every tier and matching escrow for each sampled row; `backup-daemon-rs restore-objects --plane <PLANE> --target-dir <dir>` restores one plane's verified objects from the repository without touching the other plane. Pre-schema-52 shared-vault layouts are not read by this plane-scoped drill.

### 3.7 Deployment wiring

- `pgctl provision apply --target minio` installs/verifies a managed S3 store; `backup.access_key`/`secret_key` are delivered as the `backup-s3-access-key`/`backup-s3-secret-key` `LoadCredential` files (0400, root-owned) and the unit reads them from `$CREDENTIALS_DIRECTORY`.
- `pgctl provision apply --target backup-daemon` writes `backup.env`, the unit (`pgbackup`, or `postgres` for co-located WAL-G), the launcher/drop-in, the S3 credentials, the schedules and the target checks.
- The non-secret `config.env` carries `PG_PRIMARY_HOST/PORT/USER/DB_NAME`, the audit and replication endpoints, replica nodes, `PG_SSLMODE=verify-full` when PostgreSQL TLS is on, the object-storage URL/flags, and `SCHEDULER_ENABLED`/`SCHEDULER_TICK_MS`. On a backup host that also runs the primary/audit cluster the two PG hosts are `127.0.0.1` (the loopback HBA rule accepts the role leaf and the server certificate carries loopback SANs); the primary HBA also admits `gw_replicator` from loopback so the local WAL stream can start. Passwords, the owner/audit client leaves and the object-storage KEK arrive as `LoadCredential` files exported by the launcher (the launcher reads the hyphenated credential ids, not the source filenames); the unit also receives `PGSSLROOTCERT` from the CA credential, so physical `pg_basebackup` and logical dumps authenticate without a plaintext secret in the env file.
- `pgctl up` triggers a pre-migration full backup on updates, polls `/v1/runs` and aborts before migrations on a missing daemon, rejected trigger, `FAILED` run or 30-minute timeout. The trigger uses the daemon's private bind address and the `backup-client` leaf delivered beside the daemon credentials.
- Live verification (2026-12-05): after a fresh deploy, `/overview` reported `daemonReachable=true`, `healthy=true`, the primary reachable and WAL streaming with 0 MiB lag; a full backup `c8d1f1ee` PASSED in 43.8 s (43,616,507 bytes) with `local-repo` and `object-storage` targets. A latest-backup drill then PASSED in 10.6 s: 60,301 journal lines, 0.0000 double-entry drift, 0 sharded-balance mismatches, 725 audit rows verified, and 614/614 restored ACTIVE objects with 10/10 samples decrypted. The drill runner sets `PGOPTIONS=-c jit=off` for its `psql` proofs because the scratch cluster cannot materialize LLVM symbols under the unprivileged daemon account.
- `pgctl pki issue` mints `backup-daemon`, `backup-client`, `backup-admin`, `wal-archive-client` and `pg-client`. The WAL leaf is listed for `postgres archive_command`; the automatic `LoadCredential` upload only covers Rust service units, so a database-side archive command needs the leaf installed for the `postgres` user.
- The backup host's listener 4090 is opened by `pgctl firewall` to core/edge sources.
- Core forwards a well-formed `Idempotency-Key` and returns `deduplicated` without a new local row; `/overview` adds `walArchiveHealthy`. `admin-edge` relays the key and exposes `/system/backups/catalog`.
- WAL-G/Barman modes receive their env files and pinned versions, but the database-side archive settings they need are not rendered by the Rust provisioners yet (gap).
- Local `pgctl local up` redirects `BACKUP_WAL_SPOOL_DIR`/`BACKUP_STAGING_DIR` into the private state directory and sets `WAL_FETCH_BIN` to the absolute compiled `backup-daemon-rs`; the production unit uses `/opt/pg/current/bin/backup-daemon-rs`. Without the explicit binary path a restore drill’s scratch PostgreSQL answers `backup-daemon-rs: command not found`.
- A full local backup of the verified test deployment (`target=all`, `kind=full`) produced a 42.7 MB run with `local-repo`, `redis` and `object-storage` targets, and the following drill passed double-entry (0.0000), shard parity, audit-chain and object-storage checks (616/616 restored ACTIVE objects, 10/10 decrypted samples).

## 4. Contracts and invariants

- The daemon listens over mTLS by default; plain HTTP only with an explicit development switch.
- Control routes require a `backup-client` (or configured control) CN; WAL upload requires a `wal-archive-client` CN and nothing else; the lists are disjoint.
- Backups, drills and scheduled slots never overlap; trigger and drill return 202 and complete asynchronously; the catalog is the state store.
- A stored WAL file is never overwritten; a backup does not exist until its signed manifest does.
- Every artifact is authenticated-encrypted; a tampered manifest, ciphertext or catalog copy fails closed.
- A drill never writes into the production archive and always destroys its scratch cluster.
- Secrets are redacted from responses and error text; passwords travel only in child environments.
- Retention follows the live policy and never removes the newest full backup.
- `WAL_FETCH_BIN` must point at a program that can decrypt the pg-native envelope.

## 5. Data / API / config / deployment surface

### Configuration (`[backup]`)

`engine` (`pg-native`/`wal-g`/`barman`/`auto`), `local_repo`, `endpoint`/`bucket`/`access_key`/`secret_key`/`s3_mode`, `allow_insecure_http` (daemon protocol) and `s3_allow_insecure_http` (S3 endpoint), `allowed_client_cns`, `wal_client_cns`, `schedule.{full,incremental,drill}`, `retention.{full_count,wal_days}`, `compression`, `minio.*`, `core_s3_prefix`/`audit_s3_prefix`, `secondary_ssh_target`/`secondary_mirror_delete`, `alert_lag_seconds`, `scheduler_enabled`/`scheduler_tick_ms`, `daemon_bind_host`, `daemon_cert_dir`, `catalog_path`, `pgpassfile`, `scratch_dir`/`scratch_audit_dir`/`scratch_port`/`scratch_audit_port`, `command_timeout_ms`, `walg_*`, `barman_*`, `redis_cli_bin`, `encryption_key`, `ssh_user`/`ssh_port`.

Daemon-side keys not in the TOML (they come from the rendered env): `BACKUP_WAL_SPOOL_DIR`, `BACKUP_STAGING_DIR`, `BACKUP_WAL_PUSH_MAX_BYTES`, `BACKUP_WAL_STREAMING_ENABLED`, `BACKUP_RECOVERY_TIMEOUT_MS`, `BACKUP_STREAM_ALERT_BYTES`, `PG_AUDIT_HOST/_USER/_PASSWORD`, `PG_LOG_DB_NAME`, `PG_REPLICATION_USER/_PASSWORD`, `PG_REPLICATION_SLOT`, `PG_AUDIT_REPLICATION_SLOT`, `PG_SSLMODE`, `WAL_FETCH_BIN`, `OBJECT_STORAGE_*` for the parity/drill leg.

### Commands

```bash
pgctl provision plan --file pgctl.toml --target backup-daemon
PGCTL_SECRETS_FILE=secrets.env pgctl provision apply --file pgctl.toml --target backup-daemon
```

Runtime API as in section 3.4. The admin UI triggers backups and edits the policy through core (maker-checker for the policy); a manual drill may pass `targetTime` or `latest` directly.

## 6. Operational usage

```bash
sudo systemctl status pg-backup-daemon
sudo journalctl -u pg-backup-daemon --since '1 hour ago'

# Trigger a full backup and a latest-recovery drill over mTLS
curl --cacert ca.crt --cert backup-client.crt --key backup-client.key \
  -X POST https://<backup-host>:4090/v1/backups/trigger \
  -H 'content-type: application/json' -d '{"target":"all","kind":"full"}'
curl --cacert ca.crt --cert backup-client.crt --key backup-client.key \
  -X POST https://<backup-host>:4090/v1/drills/run \
  -H 'content-type: application/json' -d '{"latest":true}'
```

An immediate drill after a fresh backup may fall before the default “now − 5 min” target; pass `latest: true` or an explicit `targetTime` older than the backup. A failed drill names the check (drift, balance mismatch, audit chain, object set) in the report.

## 7. Status and deviations

### Implemented

- pg-native full/delta/logical backups, signed manifests, three-tier storage, chain restore and live-policy retention.
- Continuous WAL by `pg_receivewal` and mTLS upload, idempotent ingest, never-overwrite, quarantine.
- Per-role mTLS, job queue with idempotency, restart recovery and the single-instance lock.
- Catalog mirror and recovery; scheduler; archive/stream lag health.
- Restore drill with ledger/audit checks, per-plane object-storage active-set parity/v2 manifests, KEK escrow, `restore-objects` and decryption; per-plane Sandbox backup guard (`BACKUP_SANDBOX_PG_*`).
- S3 credentials as `LoadCredential`; managed MinIO provisioning.
- WAL-G/Barman modes retained with pinned versions and their config/env paths.

### Partial

- Only the pg-native engine has a real two-host run; WAL-G and Barman are unexercised live, and neither has a rendered database-side archive configuration yet.
- Per-plane object-storage parity/escrow/restore is unit/integration tested, not on a live two-host drill; deploy issues per-plane KEK keyrings/client certs (backup daemon receives both distinct plane secrets), and pre-schema-52 shared-vault repositories are not read by the plane-scoped drill.
- Sandbox/Fake Rails databases are rebuildable rather than logical backup targets; the shared physical primary still contains the Sandbox database.
- The lab harness is manual.

### Missing / deferred

- Log-database backup target.
- Verify-only restore mode; multi-tablespace restore (refused at backup time).
- Detection of a second daemon on another host sharing the bucket.

### Known risks

- A tampered or wrong-key catalog mirror is ignored, so the daemon may start from an older local catalog; the manifests still bound what can be restored.
- A backup host whose clock disagrees with the primary is compensated in manifests, but the drill's default target uses local time.
- S3 credentials delivered as `LoadCredential` are unreadable outside the unit; an operator `curl` must use the control certificate instead.
- A managed MinIO on HTTP plus a production daemon requires `s3_allow_insecure_http = true` while leaving `allow_insecure_http = false`; swapping them either breaks backups or opens the control plane.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p backup-daemon-rs
cargo test -p pg-deploy-plan backup_daemon
cargo test -p pgctl --lib provision
```

The daemon suite covers the HTTP contract and roles, queue/idempotency, restart recovery, catalog mirror, crypto envelope, WAL names/ingest, retention, pg-native build/verify/restore command construction including `WAL_FETCH_BIN`, the drill checks, S3 store and per-plane object-storage manifest/escrow/decrypt parity (`object_storage_manifest_test.rs` 5 pass (signed manifests and fail-closed restore/drill); lib suite 135 pass; config 16, drill 20). `live-pg18-pitr`-style live tests run against a throwaway PostgreSQL when the required binaries exist; the two-host lab is manual (`LAB_B_*`, `pgctl lab`). Integrated audit-closure verification (2026-12-17): `backup-daemon-rs` tests pass, `backup-daemon-rs` built in release workspace, `pg-objstore` 35+1 and `object-storage-daemon-rs` 18; workspace green on fresh PostgreSQL 18 + Redis.

## 9. Source references

### Design sections

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` sections 5.1-5.2.
- `design/02-storage-and-performance/backup_engine_reliability_architecture_and_test_plan.md`.
- The historical Rust port deploy plan documents were removed in the 2026-12-23 R8 cleanup; this part is current.

### Code paths

- `backend-rs/bins/backup-daemon-rs/src/{main.rs,server.rs,config.rs,job_queue.rs,engine.rs,engine/**,artifacts.rs,catalog.rs,crypto.rs,drill.rs,object_storage.rs,wal_streamer.rs,wal_archive.rs,wal_names.rs,scheduler.rs,startup.rs,instance_lock.rs}`.
- `backend-rs/crates/pg-deploy-plan/src/{backup_daemon.rs,minio.rs}`.
- `backend-rs/bins/pgctl/src/{commands_provision.rs,credential_upload.rs,release/build.rs}`.
- `backend-rs/bins/core-rs/src/routes/admin_system/system.rs`, `backend-rs/bins/admin-edge/src/routes.rs` (backup routes).

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/stale-claims-register.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust `backup-daemon-rs`; the Bun daemon, `node:tls` bridge and `walFetchCli.ts` are retired.
- 2026-12-03: fixed the ntex entry point and `/{tail}*` route (all `/v1/...` routes 404ed), redirected the local WAL spool/staging and set `WAL_FETCH_BIN`; verified a 42.7 MB full backup and a passing restore drill including object-storage parity.
- 2026-12-08: WAL segment sealing uses `zstd -3 -T1` (full-cluster tars keep level 6/`-T0`); the
  S3/SSH-primary WAL mirror deletes its download temp on success and failure; the drill decrypt
  preallocation is capped at 8 MiB. Envelope/AAD/tag bytes are unchanged.

- 2026-12-17 — Documentation clarified backup/reset semantics for mandatory Sandbox/Fake Rails; no daemon backup-target change.
- 2026-12-19 (round-4 remediation): the backup-daemon provisioner now installs the pinned PostgreSQL 18 server/client toolchain (`postgresql-common`, disables Debian's implicit `main` cluster, `postgresql-18` + `postgresql-client-18`) and verifies `psql`, `pg_basebackup`, `pg_receivewal`, `pg_dump`, `pg_restore`, `initdb`, `pg_ctl` and `pg_controldata` exist before starting the daemon. Previously a dedicated backup guest had no PostgreSQL binaries and pre-deploy Stage 6c backups/drills failed with missing `/usr/lib/postgresql/18/bin/psql`/`pg_receivewal`. Verified on the three-guest lab: pre-deploy full backup and scratch restore drill PASSED, WAL streaming active with 0 bytes lag, and backup/object-storage services recovered after isolated crashes.
- 2026-12-17 (audit closure) — D-27 per-plane object-storage backup: per-plane repository prefixes/blobs, v2 manifests (`object-storage/<plane>/active-manifest.json`, `executionPlane`), plane-separated escrow keys, `restore-objects` CLI and per-plane restore drills rejecting cross-plane metadata/envelopes; migration 81 plane columns/claim recovery applied; per-plane backup config/Sandbox guard wired. Residual: shared deploy vault client-certificate identity, pre-schema-52 repository layout not readable by plane-scoped drill, live two-host vault/backup drill unrecorded.
