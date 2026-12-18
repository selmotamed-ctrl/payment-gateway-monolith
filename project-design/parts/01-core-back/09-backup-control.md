---
id: core.backup
title: Backup Control
status: implemented
confidence: high
last_verified: 2026-12-02
verified_against: final-audit-2026-12-02
code:
  - backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/backup_client.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs
  - backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs
  - backend-rs/bins/backup-daemon-rs/src/**
  - backend-rs/bins/wal-fetch/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/bins/admin-edge/src/dispatch.rs
  - admin-front/src/pages/system/backups/index.tsx
tests:
  - backend-rs/bins/backup-daemon-rs/tests/**
  - backend-rs/bins/core-rs/src/routes/admin_extras/tests.rs
  - backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs
  - tests/e2e/admin/backups.spec.ts
gaps:
  - WAL-G and Barman have unit-level command builders and no live restore proof in this tree; pg-native has live PostgreSQL 18 PITR tests and a live single-host drill, but the WAL-G/Barman engines remain unexercised.
  - The two-host object-storage parity and host-loss drill is a manual lab; the automated drill test uses an in-memory repository for the object-storage leg.
  - Redis has no dedicated schedule; it is captured only when `target=all` runs, and a delta still takes a full Redis snapshot.
  - Cron schedules are evaluated in UTC, not Tripoli local time.
  - Trigger and drill are not maker-checker protected; only policy updates are.
  - `BACKUP_ARTIFACTS` is a reserved namespace; the daemon keeps its own encrypted artifact repository rather than uploading through the core SDK.
---

# Backup Control

## 1. Purpose and scope

Backup control is the administrator-facing plane for PostgreSQL point-in-time recovery, the dedicated audit database, the log database and optional Redis snapshots. It spans three layers:

- `core-rs` internal read/write routes and the backup control client;
- the standalone `backup-daemon-rs` binary, which owns the engines, repository tiers, schedule, catalog and restore drill;
- the admin edge and the admin portal backup page.

It owns:

- the backup daemon contract (`/health`, `/v1/overview`, `/v1/backups/trigger`, `/v1/policy`, `/v1/runs`, `/v1/drills/run`, `/v1/drills`, `PUT /v1/wal/:target/:file`);
- target selection (`all`, `postgres_core`, `audit_db`, `redis`);
- full, delta, logical and WAL-archive backup execution;
- the in-process full/delta/drill scheduler and UTC cron parser;
- the JSON catalog of runs, drills and policy;
- the maker-checker policy update workflow;
- the scratch-restore and invariant drill;
- catalog synchronization into `backup_catalog_runs` and `backup_restore_drills`;
- the admin UI overview, trigger, drill and policy forms.

It does not own the core database schema, the ledger itself, or the deployment certificate PKI. Those are documented in `core.data`, `core.ledger` and `07-deploy`.

## 2. Design intent (extracted and synthesized from ./design)

The historical storage blueprint defines an admin-managed backup orchestrator:

- a dedicated daemon wraps WAL-G and Barman, so operators do not run ad-hoc commands;
- the daemon is reached over mTLS from core, and core is the only service allowed to call it;
- administrators can trigger full/delta backups, run restore drills and change the schedule/retention policy;
- policy changes require maker-checker approval;
- backups cover the core database, the dedicated audit database, the log database and Redis;
- the daemon writes to a primary S3/MinIO/R2 bucket and optionally mirrors to a secondary SSH vault;
- a restore drill restores the latest base backup plus WAL to a scratch PostgreSQL instance, then verifies double-entry zero drift, sharded balance parity and audit hash-chain integrity;
- the drill report is signed and stored;
- the scheduler runs weekly full, weekday delta and weekly drill jobs.

The implementation goes beyond or corrects the design:

- the deployment default engine is `pg-native` (`pg_basebackup` + `pg_receivewal` + `pg_combinebackup`), a 3-2-1 artifact repository (local → S3 → SSH) and signed manifests; WAL-G and Barman remain explicit options selected by `BACKUP_ENGINE_MODE`;
- `pg-native` streams WAL to `PUT /v1/wal/:target/:file` and restores with its own `wal-fetch` subcommand;
- the scheduler evaluates five-field cron expressions in UTC, not Tripoli local time;
- Redis has no hourly BGSAVE schedule;
- the drill also proves object-storage parity when the shared vault is backed up.

## 3. As-built architecture

### 3.1 Core internal API

Reads live in `routes/admin_extras/backups.rs`; writes in `routes/admin_extras/writes.rs`. All routes require an internal mTLS principal and authorities:

| Route | Authorities | Behavior |
| :--- | :--- | :--- |
| `GET /internal/admin/system/backups/overview` | `security:read` and `gateway:read` | Reads local catalog runs/drills, optionally fetches the daemon overview, syncs the daemon catalog into local tables, returns a merged payload with `walArchiveHealthy` |
| `GET /internal/admin/system/backups/catalog` | `security:read` and `gateway:read` | Returns only the local `backup_catalog_runs` and `backup_restore_drills`; never calls the daemon |
| `POST /internal/admin/system/backups/trigger` | `security:write` | Validates `{ target, kind }`, requires a configured daemon, calls the daemon, inserts a local `QUEUED` run, audits and forwards a well-formed `Idempotency-Key` |
| `POST /internal/admin/system/backups/drill` | `security:write` | Requires a configured daemon, calls the daemon, inserts a local `QUEUED` drill, forwards a well-formed `Idempotency-Key` |
| `PUT /internal/admin/system/backups/policy` | `security:write` | Creates or executes a maker-checker approval, then updates the daemon policy |

The policy schema is strict: three five-field cron expressions, `fullRetentionDays`, `walRetentionDays`, `alertLagSeconds` and an optional `approvalRequestId`. Defaults exposed when the daemon is absent are:

- full: `0 2 * * 0`;
- delta: `0 2 * * 1-6`;
- drill: `0 4 * * 0`;
- full retention: 56 days;
- WAL retention: 14 days;
- alert lag: 60 seconds.

The trigger schema defaults `target` to `all` and `kind` to `full`.

### 3.2 Core policy maker-checker

`PUT /policy` without `approvalRequestId` creates an `ApprovalRequest`:

- `subjectType = "BACKUP_POLICY"`;
- `subjectId = "backup-policy"`;
- `payloadDiffJson` = the validated policy;
- `mode = "STANDARD"`;
- `makerUserId` = the current actor;
- `state = "PENDING_REVIEW"`;
- expiry 7 days.

It returns HTTP 202 with `checkerRequired: true` and the approval id.

With `approvalRequestId`, the route delegates to `execute_backup_policy_approval` in `routes/admin_operations/approval_actions.rs`. The same function backs `POST /approvals/:id/approve` for a `BACKUP_POLICY` approval, so the two entry points cannot differ:

1. the caller must hold the domain checker role (`BACKUP_POLICY_CHECKER_ROLE_REQUIRED`); `security:write` alone is refused;
2. it loads the approval and requires `subjectType = "BACKUP_POLICY"` (`404 APPROVAL_NOT_FOUND` otherwise);
3. it rejects `makerUserId === actor.userId` with `409 APPROVAL_MAKER_EQUALS_CHECKER`;
4. it requires state `PENDING_REVIEW` or `DRAFT` (`409 APPROVAL_NOT_PENDING`) and an unexpired request (`409 APPROVAL_EXPIRED`);
5. it requires the daemon to be configured (`503`);
6. it CLAIMS the approval with a conditional update (pending → `APPROVED`, `checkerUserId` set) BEFORE calling the daemon, so two checkers racing apply the policy exactly once;
7. it applies `approval.payloadDiffJson` (not the current request body) to the daemon; if the daemon call fails the claim is released so the request can be retried;
8. in one transaction it marks the approval `EXECUTED`, records `checkerUserId`, increments `baseVersion` and writes a `BACKUP_POLICY_UPDATED` audit row with before/after JSON and a stable-JSON checksum prefix.

Residual: if the process dies after the daemon accepted the policy but before step 8, the approval stays `APPROVED` with the checker recorded and the policy is already live; the daemon call is idempotent, but there is no automatic resume of that state.

There is no maker-checker on `POST /trigger` or `POST /drill`; both are direct `security:write` actions.

### 3.3 Catalog synchronization

`GET /overview` adds `walArchiveHealthy` (daemon healthy AND `wal.archiveLagSeconds` within the policy `alertLagSeconds`; false when the daemon is unconfigured or unreachable), which certification gate 10 reads. It reads local runs and drills first, then:

- if `BACKUP_DAEMON_URL` is set, calls `GET /v1/overview`;
- on success, upserts every daemon backup run into `backup_catalog_runs` by id and every drill into `backup_restore_drills`;
- converts `sizeBytes` to bigint and stores `storageTargets`/checks as JSON;
- swallows per-row write errors so a partial sync does not fail the overview;
- returns the daemon view plus `localCatalog: { backups, drills }`.

If the daemon is unreachable the response returns local rows with `daemonReachable: false` and `daemonError`. `GET /catalog` never calls the daemon.

### 3.4 Backup control client

`routes/admin_extras/backup_client.rs`:

- reads `BACKUP_DAEMON_URL` and `BACKUP_DAEMON_TIMEOUT_MS` (default 15 s, capped at 120 s);
- uses TLS 1.3 with `BACKUP_DAEMON_CA_CERT_PATH` / `BACKUP_DAEMON_CLIENT_CERT_PATH` / `BACKUP_DAEMON_CLIENT_KEY_PATH` for an `https:` endpoint;
- accepts `application/json`, caps the response body at 8 MiB;
- maps daemon error envelopes to the typed error message and an unreachable/timeout error to the overview's `daemonError`.

The read client has no retries, backoff or circuit breaker. The write half (trigger/drill/policy) is implemented locally in `admin_extras/writes.rs` and `approval_actions.rs`.

### 3.5 Daemon HTTP API

`backup-daemon-rs` serves an mTLS HTTP API (plain HTTP only with `BACKUP_ALLOW_INSECURE_HTTP=true`):

| Method | Path | Behavior |
| :--- | :--- | :--- |
| `GET` | `/health` | `{ status: "ok", engineMode, version }` |
| `GET` | `/v1/overview` | Engine health, WAL health, storage targets, schedule, policy, recent runs, latest/recent drills |
| `POST` | `/v1/backups/trigger` | Validates target/kind, allocates an id, queues a background run, returns 202 |
| `PUT` | `/v1/policy` | Validates and persists cron/retention/alert policy, returns the updated policy |
| `GET` | `/v1/runs?limit=` | Recent catalog runs |
| `POST` | `/v1/drills/run` | Queues a restore drill, returns 202 |
| `GET` | `/v1/drills?limit=` | Recent drill reports |
| `PUT` | `/v1/wal/:target/:file` | WAL segment ingest from the primary's `archive_command` |

The server:

- caps request bodies (256 KiB control, WAL push cap `BACKUP_WAL_PUSH_MAX_BYTES`, default 64 MiB);
- validates with typed schemas and returns structured `{ error: { code, message, details } }` envelopes;
- adds a request id and `cache-control: no-store`;
- redacts configured secret values and credential-shaped keys from responses and logs;
- tracks background tasks for graceful shutdown;
- assigns unique ids and refuses conflicts with existing catalog ids;
- authorizes WAL clients separately: the `wal-archive-client` certificate CN may only use `PUT /v1/wal/...`.

### 3.6 Engines and repository tiers

`engine.rs` defines `BACKUP_TARGETS = ["all", "postgres_core", "audit_db", "redis"]`, `BACKUP_KINDS = ["full", "delta"]`, `RECOVERY_TARGETS = ["postgres_core", "audit_db"]` and `ENGINE_MODES = ["pg-native", "wal-g", "barman"]`.

**pg-native** (default):

- full: `pg_basebackup` with `--wal-method=stream`, manifest and tablespace check;
- delta: `pg_basebackup --incremental` against the previous manifest, combined on restore with `pg_combinebackup`;
- continuous WAL: `pg_receivewal` to a spool, pushed to `PUT /v1/wal/:target/:file`; the `archive_command` uses the daemon or `wal-fetch`;
- logical dumps (`pg_dump --format=custom`) give a cluster-free restore path and are the only audit backup when audit shares the primary cluster;
- verify: `pg_verifybackup --no-parse-wal`;
- manifests are signed, encrypted with `BACKUP_ENCRYPTION_KEY_HEX`, and every artifact is mirrored to the configured tiers.

**WAL-G**:

- `wal-g backup-push [--delta]`, `wal-g st ls`, `wal-g backup-list --json`, `wal-g delete retain FULL <count> --confirm`, `wal-g backup-fetch` + generated `recovery_target_time`/promote config;
- off-site mirror with `rclone copy|sync` or `rsync -a` (delete only with `BACKUP_SECONDARY_MIRROR_DELETE=true`);
- Redis: `redis-cli BGSAVE`, `redis-cli --rdb`, then upload.

**Barman**:

- `barman check/backup/backup --incremental`, `barman-cloud-backup` to the primary S3 target, `barman list-backup`, `barman recover --target-time`;
- no daemon-side prune; Barman applies its own `retention_policy`;
- no secondary mirror (only WAL-G mirrors).

`backupDataDir`/the engine refuse the audit target when `PG_AUDIT_DATA_DIR` is absent, so `target=all` fails rather than silently backing up the core data directory under the audit prefix. Redis writes only to the core prefix.

### 3.7 3-2-1 artifact repository

`artifacts.rs` addresses every artifact by a relative forward-slash key (`backups/postgres_core/<id>.tar.zst.enc`, `wal/postgres_core/<segment>.zst.enc`, `logical/<db>/<id>.dump.enc`):

- tier 1 — local content repository under `BACKUP_LOCAL_REPO_DIR` (default in pg-native mode);
- tier 2 — S3/MinIO `s3_store.rs` with SigV4, credentials read from systemd `LoadCredential` files and exported by the launcher;
- tier 3 — off-site SSH/rclone vault `ssh_vault.rs`.

Restores try tiers in order; a bit-rotted local copy does not stop a restore a good copy could serve. The S3 bucket may embed a path prefix.

### 3.8 WAL archive and restore contract

For pg-native, the deploy plan sets:

- `archive_command` to the daemon/WAL ingest path, authenticated by the dedicated `wal-archive-client` certificate;
- `restore_command = '<program> wal-fetch <postgres_core|audit_db> %f %p'`, where `<program>` is the daemon binary by default.

The daemon `wal-fetch` subcommand decrypts `wal/<target>/<file>.zst.enc` into `%p` and prints the SHA-256. The standalone `wal-fetch` binary is a different tool: it reads plaintext WAL from a directory or an `s3://` prefix (`wal-fetch <target> <file> <dest>`), used when `WAL_FETCH_TARGET` names a plaintext/S3 archive. The argument lists are not interchangeable.

WAL ingest is idempotent per segment name, and health counts lag only while a completed segment waits or the archiver is failing, so an idle database does not raise a false alert. `BACKUP_STREAM_ALERT_BYTES` (default 256 MiB) alerts when the receive stream falls behind.

### 3.9 Scheduler

`scheduler.rs` implements an in-process scheduler:

- `SCHEDULED_JOBS = ["full", "delta", "drill"]`;
- policy changes are re-read every tick, so `PUT /v1/policy` takes effect without restart;
- `nextCronRun` is computed in UTC (`cron.rs` uses `DateTime<Utc>`; no timezone or DST configuration);
- a tick skips a due job if another backup/drill is still running and logs a warning;
- full/delta run `triggerBackup("all", kind)`;
- after a successful full run the scheduler prunes full backups (WAL-G; pg-native uses the live policy);
- after a successful backup it syncs the shared object-storage vault;
- drill runs the restore drill and adds the report to the catalog;
- a failed job produces a `FAILED` catalog entry; a failed drill gets a signed failed report.

Defaults: full Sunday 02:00, delta Monday–Saturday 02:00, drill Sunday 04:00, tick every 30 seconds.

When `SCHEDULER_ENABLED=false`, the deploy plan writes a `/etc/cron.d/pg-backup` file with the same three jobs. Host cron uses the host time zone, so it is not equivalent to the UTC scheduler.

### 3.10 Catalog

`catalog.rs` is a JSON catalog at `BACKUP_CATALOG_PATH`:

- `BackupCatalog = { runs, drills, policy }`;
- atomic write-through temp file plus rename;
- load-time validation with a warning and fallback when the file is corrupt;
- in-memory operation continues when persistence fails, with `isPersistent()`/`getPersistenceError()`;
- default policy `fullRetentionDays: 56`, `walRetentionDays: 14`, `alertLagSeconds: 300`;
- in-memory cap of 500 runs and 100 drills, independent of the policy retention fields.

The catalog is daemon-local. Core synchronizes it into PostgreSQL only when `/overview` is fetched successfully. There is no reverse synchronization from core to the daemon.

### 3.11 Restore drill

`drill.rs`:

1. computes `targetTime` (explicit `targetTime` or now − 5 minutes);
2. stops and removes both scratch directories (`BACKUP_SCRATCH_DIR`, `BACKUP_SCRATCH_AUDIT_DIR`);
3. recovers the core and audit clusters through `engine.recover` (pg-native chain/`pg_combinebackup`, WAL-G fetch, or Barman), falling back to the newest logical dump;
4. runs `initdb` when the restore produced no `PG_VERSION`;
5. appends recovery settings, forces `archive_mode = off`/`archive_command = ''` and creates `recovery.signal`;
6. starts both scratch clusters on loopback at their configured ports;
7. verifies double-entry drift is zero;
8. counts journal lines;
9. verifies per-shard parity (sequence gapless, balance, checkpoint prefix) against `gl_accounts`/`gl_account_shards`/`gl_shard_checkpoints`;
10. verifies the audit hash chain;
11. when object storage is backed up, compares the restored ACTIVE set with `object-storage/active-manifest.json` (missing/extra/changed fail) and decrypts up to `OBJECT_STORAGE_DRILL_SAMPLE` blobs with the escrowed KEK keyring;
12. stops and removes the scratch directories in `finally`;
13. returns a report with checks, counts, drift, replayed LSN, error and an HMAC-SHA256 signature over stable JSON using `BACKUP_ENCRYPTION_KEY_HEX`.

The scratch clusters use `--auth=trust` and listen only on loopback; the forced safety settings prevent a promoted scratch cluster from writing timeline-2 WAL into the production archive. The drill does not restore Redis.

### 3.12 Admin edge and UI

`admin-edge` proxies overview/catalog/trigger/drill/policy under `/api/v1/admin/system/backups` with the same authority split as core, forwards a well-formed `Idempotency-Key`, and applies a backup-job rate limiter.

`admin-front/src/pages/system/backups/index.tsx`:

- loads the overview on mount and polls it;
- shows daemon reachability, engine mode, WAL health, target health, schedule, policy, recent backups and latest drill;
- displays double-entry, parity, audit-chain and object-storage checks from the drill report;
- opens a trigger dialog with target and kind;
- runs a drill with a confirmation dialog;
- opens a policy dialog and submits `PUT /policy`; because the first call returns `PENDING_REVIEW`, the page surfaces the approval id rather than pretending the policy changed;
- disables actions when the daemon is not configured or unreachable.

## 4. Contracts and invariants

- Only core may call the control API in a deployment; the listener is private and requires mTLS by default.
- The daemon must be configured before trigger/drill/policy; without `BACKUP_DAEMON_URL` the result is 503, never a silent no-op.
- `target` is one of `all`, `postgres_core`, `audit_db`, `redis`; `kind` is `full` or `delta`.
- `target=all` includes core, audit and Redis when configured. If the audit target needs a data directory and it is missing, the whole trigger fails; the core data directory is never used for the audit prefix.
- Policy changes require a different maker and checker and a domain checker role; the approved payload, not the current request body, is applied.
- The in-process scheduler uses five-field cron expressions evaluated in UTC. The fallback `/etc/cron.d` file is interpreted by host cron in its local time zone.
- A full scheduled backup prunes in WAL-G mode; delta does not prune. pg-native prunes by the live policy.
- Restore drills target an explicit time or now − five minutes, are destructive only to scratch directories, run loopback-only and are cleaned up before the report returns.
- Drill reports are signed and stored; core copies the signature when it syncs.
- Catalog writes are atomic at the file level; a failed write is surfaced but does not stop the daemon.
- The daemon must never return or log encryption keys, S3 credentials, database passwords or private key material.

## 5. Data / API / config / deployment surface

### Core models and routes

- `BackupCatalogRun` — id, target, kind, engine, status, timestamps, duration, size, start/end LSN, storage targets JSON, error.
- `BackupRestoreDrill` — id, status, timestamps, target time, replayed LSN, double-entry drift, balance mismatches, audit broken links, journal line count, checks JSON, signature, error.
- `ApprovalRequest` — backs the policy maker-checker workflow with `subjectType = "BACKUP_POLICY"`.

### Daemon environment (selected)

| Key | Purpose | Default |
| :--- | :--- | :--- |
| `BACKUP_ENGINE_MODE` / `BACKUP_COMPRESSION` / `BACKUP_ENCRYPTION_KEY_HEX` | Engine, compression, encryption/signing key | mode required, `zstd`, key required |
| `BACKUP_PRIMARY_S3_*` / `BACKUP_CORE_S3_PREFIX` / `BACKUP_AUDIT_S3_PREFIX` | Primary bucket and per-database prefixes | endpoint/bucket required; prefixes are WAL-G/Barman only |
| `BACKUP_SECONDARY_SSH_TARGET` | Optional secondary vault | empty |
| `BACKUP_FULL_CRON` / `BACKUP_DELTA_CRON` / `BACKUP_DRILL_CRON` | UTC schedules | `0 2 * * 0`, `0 2 * * 1-6`, `0 4 * * 0` |
| `BACKUP_RETENTION_FULL_COUNT` / `BACKUP_RETENTION_WAL_DAYS` | WAL-G full count / Barman window and displayed policy | `8` / `14` |
| `BACKUP_ALERT_LAG_SECONDS` / `SCHEDULER_ENABLED` / `SCHEDULER_TICK_MS` | Alert threshold and scheduler | `300`, `true`, `30000` |
| `BACKUP_DAEMON_PORT` / `BACKUP_DAEMON_BIND_HOST` / `BACKUP_DAEMON_CERT_PATH` / `BACKUP_DAEMON_KEY_PATH` / `BACKUP_DAEMON_CA_CERT_PATH` / `BACKUP_ALLOW_INSECURE_HTTP` | Listener and mTLS | `4090`, `127.0.0.1`, unset, `false` |
| `METRICS_BIND` | Optional loopback Prometheus listener | empty |
| `PG_PRIMARY_*` / `PG_AUDIT_DB_NAME` / `PG_AUDIT_DATA_DIR` / `PG_LOG_DB_NAME` / `PG_REPLICA_NODES` | Database connections, audit/log targets, replica nodes for lag | local defaults, unset |
| `PG_DATA_DIR` / `PG_BIN_DIR` / `WALG_BIN` / `BARMAN_BIN` / `BARMAN_CLOUD_BIN` | Data and binaries | PostgreSQL 18 defaults, standard names |
| `BARMAN_SERVER` / `BARMAN_AUDIT_SERVER` / `BACKUP_CATALOG_PATH` | Barman names and catalog | core DB name / audit DB name, `/var/lib/pg-backup/catalog.json` |
| `BACKUP_SCRATCH_DIR` / `BACKUP_SCRATCH_PORT` / `BACKUP_SCRATCH_AUDIT_DIR` / `BACKUP_SCRATCH_AUDIT_PORT` / `BACKUP_COMMAND_TIMEOUT_MS` | Drill scratch and command ceiling | `/var/lib/pg-backup/scratch`, 55432/55433, 30 minutes |
| `BACKUP_WAL_PUSH_MAX_BYTES` / `BACKUP_STREAM_ALERT_BYTES` / `BACKUP_WAL_CLIENT_CNS` | WAL push size, stream lag alert, allowed CNs | 64 MiB / 256 MiB / `wal-archive-client` |
| `BACKUP_LOCAL_REPO_DIR` / `BACKUP_SECONDARY_MIRROR_DELETE` | Tier 1 repository and mirror delete opt-in | pg-native default / `false` |
| `REDIS_URL` / `REDIS_CLI_BIN` | Optional Redis snapshot | unset / `redis-cli` |

### Deploy surface

`pg-deploy-plan::backup_daemon` renders `/etc/pg-backup/backup.env`, the WAL-G/Barman environment, the `pgbackup` unit (with `LoadCredential` for S3 keys and the master key), the launcher that exports the S3 pair from `$CREDENTIALS_DIRECTORY`, `archive_command`/`restore_command`, `/etc/cron.d/pg-backup`, and the trigger/restore-drill scripts. It also emits `METRICS_BIND` when set.

`pgctl` uploads the daemon binary, the credentials, the CA/client certificates and the certificate owner; `hostPlanner` injects `BACKUP_DAEMON_URL`, client cert paths and `BACKUP_DAEMON_TIMEOUT_MS` into core whenever `BACKUP_ENABLED`, independent of the storage configuration. When the daemon runs on another host, `OBJECT_STORAGE_NODE`/shared storage validation applies.

## 6. Operational usage

- Set `BACKUP_DAEMON_URL` and client CA/cert/key paths in core. Use HTTPS in production; plain HTTP is local only.
- Ensure the daemon has a repository and an encryption key. A typo fails at boot, not during a restore.
- For a manual backup, call the admin page or `POST /trigger`; poll `/overview` or `/runs` for completion.
- For `target=all`, the audit database is backed up logically when it shares the primary cluster, or physically when `PG_AUDIT_DATA_DIR`/`PG_AUDIT_HOST` mark a dedicated cluster; confirm it is reachable.
- For a policy change, submit without an approval id, then have a different authorised checker submit with the returned id.
- Watch `archiveLagSeconds` against `BACKUP_ALERT_LAG_SECONDS`. A non-zero lag with a healthy bucket usually means `archive_command`, credentials or the archive process is failing.
- Inspect `backup_catalog_runs` and `backup_restore_drills` for the local copy and the daemon catalog for the in-process view. A failed drill's checks identify double-entry, parity, audit-chain or object-storage failure.
- After a real restore, verify the current schema version (53), the ledger invariant, shard parity and the audit chain.
- Do not rely on policy `fullRetentionDays` for WAL-G pruning; WAL-G uses `BACKUP_RETENTION_FULL_COUNT` and Barman uses its server-side policy.

## 7. Status and deviations

### Implemented

- Core backup internal routes and authority checks.
- mTLS backup control client with typed errors and timeouts.
- Daemon `/health`, overview, trigger, policy, runs, drills and WAL ingest.
- pg-native full/incremental/logical/WAL pipeline with signed manifests and a 3-2-1 repository.
- WAL-G base/delta/verify/list/mirror/prune/recover builders and Barman check/backup/list/recover paths.
- Redis BGSAVE/RDB/upload when configured.
- In-process UTC cron scheduler with policy hot-reload and skip-on-overlap.
- JSON catalog with atomic writes, validation, in-memory fallback and caps.
- Policy maker-checker through `ApprovalRequest`, with maker ≠ checker and a domain checker role.
- Restore drill with double-entry, per-shard parity, audit-chain and object-storage checks, signed reports and scratch cleanup.
- Catalog synchronization from daemon overview into core tables.
- Admin edge proxy and admin backup page with trigger/drill/policy flows.
- Unit and live-PostgreSQL PITR tests for pg-native; live single-host drill evidence.

### Partial

- Target-aware backups: `all` works, but Redis is coupled to `all` and has no independent schedule.
- Secondary vault: WAL-G core/audit backups mirror; pg-native mirrors every artifact; Barman and Redis do not.
- Retention: the policy is stored and displayed; effective WAL-G/Barman behaviour is driven by other settings.
- Health: WAL health uses SQL archive/replay queries and can be degraded by an empty archive; Barman health uses `barman check` and the daemon's own S3 client (never WAL-G).
- Drill: core and audit are unit-tested with fake command runners; pg-native has live PITR tests, but no live WAL-G/Barman restore.
- Object storage: the drill comparison is covered by an automated test with an in-memory repository; a live two-host parity drill is manual.
- Policy: only policy updates are maker-checker protected; trigger and drill are single-actor actions.

### Missing / deferred

- Live WAL-G/Barman restore proofs and live two-host object-storage parity.
- Redis schedule: no `redis` cron; a `delta` Redis run still performs a full snapshot.
- UTC cron: the in-process scheduler has no timezone field; the system-cron fallback uses host local time.
- Destructive-action controls: trigger/drill are not maker-checker protected.
- `BACKUP_ARTIFACTS` remains a reserved namespace; the daemon does not upload its artifacts through the core object-storage SDK.

### Known bugs / risks

- None specific to the backup control plane beyond the open gaps above.

## 10. Change history

- 2026-11-03 — Initial canonical extraction.
- 2026-11-06 — Backup engine reliability implementation: `walArchiveHealthy`, `Idempotency-Key` forwarding, `/catalog` edge route.
- 2026-12-02 — Rewritten for `backup-daemon-rs`: pg-native default, 3-2-1 artifact repository with S3 credentials via `LoadCredential`, WAL ingest and `wal-fetch` contract, per-shard and object-storage drill checks, admin routes moved to `admin_extras`/`admin_operations`. Retired the `deploy/backup-daemon` TypeScript paths.
