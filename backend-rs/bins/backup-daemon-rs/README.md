# `backup-daemon-rs` — backup control plane and restore drills (P9-T02)

Rust/ntex port of `deploy/backup-daemon/src/**`. The daemon owns the backup schedule, the
`pg-native` engine, the `wal-g` and `barman` adapters, the encrypted artifact repository, WAL ingest
and the scratch-cluster restore drill.

- `src/lib.rs` — modules; integration tests can call the router and every helper directly.
- `src/main.rs` — `serve`, `trigger`, `drill`, `catalog`, `wal-fetch` subcommands.
- `tests/**` — the ported TypeScript suite (see [Tests](#tests)).

## Build and run

```bash
cd backend-rs
cargo build -p backup-daemon-rs --release
target/release/backup-daemon-rs serve
target/release/backup-daemon-rs trigger --target all --kind full
target/release/backup-daemon-rs drill --latest
```

The daemon reads the environment (and `DOTENV_PATH`/`.env`) exactly like the TypeScript service.
`BACKUP_ALLOW_INSECURE_HTTP=true` is the only way to serve plain HTTP; otherwise
`BACKUP_DAEMON_CA_CERT_PATH`, `BACKUP_DAEMON_CERT_PATH` and `BACKUP_DAEMON_KEY_PATH` are required.

## HTTP contract (mTLS, default port 4090)

The peer certificate is classified before any routing: `BACKUP_ALLOWED_CLIENT_CNS` (default
`backup-client`) reaches the control plane; `BACKUP_WAL_CLIENT_CNS` (default `wal-archive-client`)
reaches **only** `PUT /v1/wal/...`. An identity in neither list gets the raw
`{"error":{"code":"forbidden","message":"client certificate is not authorized"}}` body with 403.

| Route | Role | Behaviour |
| :--- | :--- | :--- |
| `GET /health` | control | `{status, engineMode, version}` |
| `GET /v1/overview` | control | health, WAL lag, storage targets, schedule/policy, scheduler state, last 30 runs, last 10 drills, queue, `walArchive` |
| `POST /v1/backups/trigger` | control | 202 `{backupJobId, acceptedAt, queuePosition}`; `Idempotency-Key` returns `deduplicated: true`; 400 validation; 429 `queue_full` |
| `PUT /v1/policy` | control | validates five-field crons and the retention ranges; returns `{policy}` |
| `GET /v1/runs?limit=` | control | newest first, `limit` 1..500 (default 30) |
| `POST /v1/drills/run` | control | 202 `{drillId, acceptedAt, queuePosition}`; `{latest:true}` XOR `targetTime` (ISO-8601, not future) |
| `GET /v1/drills?limit=` | control | newest first |
| `PUT /v1/wal/:target/:file` | WAL | streams a WAL segment into the archive; idempotent for identical bytes; **409 `wal_conflict`** for different bytes under an existing name |

Error envelope: `{"error":{"code","message","requestId"}}`; every response carries
`x-request-id` (echoing a valid incoming value) and `cache-control: no-store`. Secrets are redacted
from every response and error (`password=...`, configured key values, credential-shaped JSON keys).

## Metrics (optional)

`METRICS_BIND=127.0.0.1:9102` starts an independent Prometheus listener on the shared
`pg-http::metrics` loopback server (same one core and the edges use). It is **disabled unless set**,
a non-loopback address is refused, and an invalid or already-bound address fails at boot (explicit
settings are validated like every other config key). Every HTTP answer on the mTLS listener is
counted (`pg_backup_daemon_http_*`); the page also renders `pg_backup_last_success_age_seconds{target}`,
`pg_wal_archive_lag_seconds`, `pg_backup_wal_streamers_running|restarts|swept` and uptime, refreshed
from the live catalog and engine state without disk/subprocess calls.

## Engines

| `BACKUP_ENGINE_MODE` | Status |
| :--- | :--- |
| `pg-native` (the TS `auto` default) | **Implemented** — see below |
| `wal-g` | **Implemented** — `backup-push [--delta]`, `backup-list --json`, `st ls`, `delete retain`, `backup-fetch`, generated `wal-fetch` `restore_command` |
| `barman` | **Implemented** — `barman check/backup [--incremental]/list-backup/recover`, `barman-cloud-backup` to S3 |

All three modes are selected by `create_backup_engine`. `wal-g`/`barman` fail **at boot** with a
configuration error naming `WALG_BIN` / `BARMAN_BIN` / `BARMAN_CLOUD_BIN` when the tool cannot be
resolved, and with the missing S3 keys when the endpoint/bucket is absent; the daemon never starts
in a mode it cannot drive. An unknown mode is also a configuration error (the TS factory silently
fell back to Barman).

The alternate engines share the same result types, catalog, scheduler, queue and drill runner as
`pg-native`:

* `wal-g` — per-target S3 prefix (`core`/`audit_db`), `PGDATA` from `PG_DATA_DIR` /
  `PG_AUDIT_DATA_DIR`, `--delta` keeps its "requires a base backup" hint, `st ls` proves the bucket
  after every push, the off-site mirror is best effort, retention is
  `delete retain FULL <ceil(days/7)> --confirm` from the live maker-checker policy (never below 1),
  and a shared-cluster audit database is a logical dump instead of a physical target.
* `barman` — `check` before every backup, full/incremental backup, then `barman-cloud-backup` to the
  configured S3 endpoint; audit uses `BARMAN_AUDIT_SERVER` (default `PG_AUDIT_DB_NAME`) and gets its
  own health target only on a dedicated cluster. S3 health is proven by the daemon's own SigV4
  client, never by `wal-g` (a Barman-only host has no `wal-g`). Barman owns retention, so `prune`
  is deliberately a no-op.
* Both — Redis `BGSAVE` + `--rdb` + `rclone copyto` upload, the optional `rclone`/`rsync` vault and
  the same shared-cluster audit logical dump as the TS engines.

`pg-native` implements:

* full `pg_basebackup` (`--format=tar --checkpoint=fast --manifest-checksums=SHA256
  --wal-method=stream --label=... --no-password`);
* incremental `pg_basebackup --incremental=<previous backup_manifest>` with the `summarize_wal = on`
  and previous-full preconditions, and a hard refusal of non-default tablespaces **before** a backup
  is produced;
* `pg_verifybackup --format=tar --no-parse-wal`;
* a logical `pg_dump --format=custom --compress=zstd:6` companion dump for every full backup
  (`pg_restore --list` validates the archive header before it is stored);
* signed manifest written **last** (until it exists the backup does not exist), plus `walSegmentStart`
  / `walSegmentEnd` / parent chain;
* chain restore: newest verified manifest at/before the target time, walk parents to the full,
  verify each ciphertext against the signed SHA-256, decrypt + extract, `pg_combinebackup` for
  chains, extract `pg_wal.tar`, and emit `recovery_target_time` with a numeric UTC offset (the `Z`
  suffix is rejected by PostgreSQL while it reads its configuration);
* policy-driven pruning of whole backup chains plus WAL older than the oldest retained backup,
  respecting the WAL age window on the local tier;
* WAL ingest, asynchronous mirroring to non-primary tiers and reconcile-on-start.

## Storage tiers

* **Local repository** (`BACKUP_LOCAL_REPO_DIR`, default `/var/lib/pg-backup/repo` in `pg-native`) —
  implemented: atomic temp+rename writes, path confinement, `.trash`-free listing, per-tier health.
* **S3/MinIO** — path-style requests with AWS Signature Version 4, computed in-process
  (HMAC-SHA256/HKDF) and executed through the `curl` CLI because the pinned workspace has no AWS
  SDK. `BACKUP_PRIMARY_S3_REGION` defaults to `us-east-1` (MinIO ignores it). The secret key never
  appears on argv or in a log line. A required-tier failure fails the backup write.
* **Off-site SSH/rclone vault** — append-only by default (`BACKUP_SECONDARY_MIRROR_DELETE=false`):
  `user@host:/path` via `ssh`+`rsync` with a remote `sha256sum` proof, or `rclone:remote:path` /
  `s3://...` via `rclone`. The vault is best-effort (like TS), so a flaky link cannot turn a good
  local+S3 backup into a failed run.

The catalog is mirrored to every tier as an encrypted (`PGBKv2`) and HMAC-signed copy
(`catalog/catalog.json.enc`), so a replacement host recovers runs, drills and the approved policy.

## Envelope `PGBKv2`

```
"PGBKv2" (6) | 0x02 (1) | salt (16) | iv (12) | AES-256-GCM ciphertext | tag (16)
payload key  = HKDF-SHA256(master, salt, "pg-backup-v2:payload:<target>:<id>", 32)
manifest key = HKDF-SHA256(master, "pg-backup-v2-catalog", "manifest-hmac-sha256", 32)
AAD          = header || "|<target>:<id>"
```

`BACKUP_ENCRYPTION_KEY_HEX` is the 64-hex master. Compression (`zstd`, level 6) happens **before**
encryption; `pg_dump` artifacts are not compressed twice. Drill reports are HMAC-SHA256 over stable
JSON with the raw master bytes. WAL files are stored as `wal/<target>/<file>.zst.enc`; catalog
mirror as `catalog/catalog.json.enc`; backups as `backups/<target>/<id>.tar.zst.enc` with
`backups/<target>/<id>.manifest.json`.

## Queue, idempotency, lock and scheduler

* One FIFO queue for backups **and** drills, strictly one job at a time, 25 waiting jobs by default.
* `Idempotency-Key` (1–128 chars of `[A-Za-z0-9._:-]`) scoped per route; 24 h TTL, 1000 entries,
  persisted to `<catalog dir>/idempotency-keys.json`. A restarted daemon drops keys for interrupted
  jobs so a retry runs fresh, and keeps keys for jobs that really finished.
* One daemon per state directory (`<catalog dir>/daemon.lock`, atomic `hard_link`, PID + start time,
  stale/recycled-PID takeover). A shared S3 bucket across hosts is not detected (unchanged TS gap).
* Scheduler with its own five-field cron (UTC): `fullCron`/`deltaCron`/`drillCron`, policy edits are
  picked up without a restart, and a due slot is skipped (with a warning) while any job runs.

## Restore drill

`POST /v1/drills/run` starts a scratch cluster (recovering the newest accepted backup or replaying
all WAL with `latest`), waits for promotion, then proves:

* double-entry drift: `SUM(DEBIT) - SUM(CREDIT) = 0`;
* per-shard ledger parity: balance vs all journal lines, checkpoint vs lines up to its sequence,
  gapless `shard_seq` above `baseline_seq`;
* audit hash chain: trigger canonical form (`before_json::text`/`after_json::text`) **or** the
  parsed canonical form, prev-hash link and gap-free `seq_no` (a deleted row is caught);
* object-storage manifest parity (restored ACTIVE rows vs `object-storage/active-manifest.json`)
  when a manifest was recorded, and a bounded sample (`OBJECT_STORAGE_DRILL_SAMPLE`, default 10)
  of ACTIVE rows decrypted from the **backup repository** with the escrowed KEK (`pgos1`), proving
  the blob copy and the escrow after the production environment is gone.

Every scratch cluster is forced to `archive_mode = off`, `archive_command = ''`, empty
`primary_conninfo`/`primary_slot_name`/`synchronous_standby_names`, `summarize_wal = off` and
`ssl = off` **before** it starts, so a promoted drill can never write into the production archive.
A missing `PG_VERSION` after a restore refuses `initdb`; only an engine that explicitly reports an
initialised empty directory may be initialised. `restore_command` calls
`backup-daemon-rs wal-fetch <target> %f %p`, which decrypts the segment from the local repository.

## Configuration (selected)

| Key | Default | Notes |
| :--- | :--- | :--- |
| `BACKUP_ENGINE_MODE` | required | `pg-native`, `wal-g` or `barman`; unknown/`auto` is refused |
| `BACKUP_ENCRYPTION_KEY_HEX` | required | ≥16 bytes, even hex |
| `BACKUP_COMPRESSION` | `zstd` | accepted for parity; the envelope always zstd's with the CLI |
| `BACKUP_PRIMARY_S3_ENDPOINT` / `_BUCKET` / `_ACCESS_KEY` / `_SECRET_KEY` / `_REGION` | — / — / — / — / `us-east-1` | path-style SigV4 tier; required for `wal-g`/`barman` too |
| `BACKUP_LOCAL_REPO_DIR` | `/var/lib/pg-backup/repo` (`pg-native`) | tier 1 |
| `BACKUP_STAGING_DIR` / `BACKUP_WAL_SPOOL_DIR` | `/var/lib/pg-backup/{staging,wal_spool}` | scratch space |
| `BACKUP_CATALOG_PATH` | `/var/lib/pg-backup/catalog.json` | state directory owner |
| `BACKUP_FULL_CRON` / `_DELTA_CRON` / `_DRILL_CRON` | `0 2 * * 0` / `0 2 * * 1-6` / `0 4 * * 0` | UTC |
| `BACKUP_RETENTION_DAYS` equivalents | full count 8 (×7 days), WAL 14 days, alert lag 300 s | policy overrides at runtime |
| `BACKUP_DAEMON_PORT` / `_BIND_HOST` | 4090 / 127.0.0.1 | |
| `METRICS_BIND` | unset (disabled) | loopback-only Prometheus `/metrics` on an independent listener, e.g. `127.0.0.1:9102` |
| `BACKUP_ALLOWED_CLIENT_CNS` / `_WAL_CLIENT_CNS` | `backup-client` / `wal-archive-client` | CN or DNS SAN |
| `BACKUP_WAL_PUSH_MAX_BYTES` / `_STREAM_ALERT_BYTES` | 64 MiB / 256 MiB | |
| `BACKUP_COMMAND_TIMEOUT_MS` / `_RECOVERY_TIMEOUT_MS` | 30 min / 10 min | every subprocess has a timeout |
| `SCHEDULER_ENABLED` / `_TICK_MS` | true / 30 s | |
| `PG_PRIMARY_HOST/PORT/USER/PASSWORD/DB_NAME` | 127.0.0.1 / 5432 / postgres / — / payment_gateway_prod | |
| `PG_AUDIT_DB_NAME` / `_HOST` / `_PORT` / `_USER` / `_PASSWORD` / `_DATA_DIR` | pg_audit_db / — / 5434 / — / — / — | data dir or different host ⇒ dedicated cluster |
| `PG_REPLICATION_USER/PASSWORD/SLOT`, `PG_AUDIT_REPLICATION_SLOT` | falls back to primary | |
| `PG_REPLAY_SLOT` naming, `PG_SSLMODE` | `pg_backup_core`/`pg_backup_audit`, `prefer` | |
| `PG_DATA_DIR`, `PG_AUDIT_DATA_DIR` | `/var/lib/postgresql/18/main`, — | |
| `PG_BIN_DIR` | `/usr/lib/postgresql/18/bin` | |
| `BACKUP_SCRATCH_DIR` / `_PORT` / `_AUDIT_DIR` / `_AUDIT_PORT` | `/var/lib/pg-backup/scratch`, 55432, `<scratch>/audit`, 55433 | |
| `REDIS_URL` / `REDIS_CLI_BIN` | — / redis-cli | when set, `all` includes a Redis RDB backup |
| `OBJECT_STORAGE_DAEMON_URL` / `_KEK_KEYRING` / `_ROOT_DIR` | — | enables object blob copy, ACTIVE-row parity, KEK escrow and the drill decryption sample |
| `WAL_FETCH_BIN` | `backup-daemon-rs` | binary named in `restore_command` |

Secrets (`BACKUP_ENCRYPTION_KEY_HEX`, S3 access/secret, all PG passwords, the object-storage KEK
keyring) are never logged, never echoed in responses and redacted from errors.

## Implemented / remaining

Implemented: mTLS control/WAL planes, all eight routes, FIFO queue + persisted idempotency, instance
lock, five-field cron scheduler, JSON catalog + encrypted signed mirror, `PGBKv2` (seal/open,
manifest HMAC, drill HMAC), `pg-native` full/incremental backups, `wal-g` and `barman` engines,
logical dumps, `pg_verifybackup`, chain restore with `pg_combinebackup`, policy pruning, WAL
ingest/mirror/reconcile, the supervised continuous `pg_receivewal` path (one per cluster, spool
sweeper, restart/backoff, `conflicts/` quarantine), the S3/MinIO SigV4 tier, the SSH/rclone vault,
object-storage blob copy + KEK escrow + `pgos1` drill decryption sample, scratch drill with
double-entry/shard/audit-chain proofs, `latest` and `targetTime`, CLI, and the optional loopback
`METRICS_BIND` Prometheus listener.

Remaining (documented gaps, fail closed rather than pretend):

1. **Live `wal-g` / `barman` host run** — the adapters, argument sets, error mapping, retention and
   restore recipes are covered by database-free tests, but neither tool has been executed against a
   real PostgreSQL/S3/Barman host in this port. Treat the first production WAL-G/Barman deployment
   as a lab run (backup, `backup-fetch`, drill, prune) before relying on it.
2. **Streaming compression/encryption** — the TS pipeline streams; this build buffers the
   plaintext/compressed artifact because the workspace has no `zstd` crate and the `zstd` CLI works
   through files. Wire format and output bytes are identical; memory use is not. Large-database
   backups need a streaming AES-GCM implementation before they can be considered production-sized.
3. **SIGTERM/`sd_notify` unit wiring** — ntex graceful shutdown is wired; the systemd `sd_notify`
   call and the deploy provisioner remain in the TS daemon task.
4. **Standalone `wal-fetch` S3 target** — the `backup-daemon-rs wal-fetch` subcommand (the default
   `restore_command`) restores from every configured tier including S3 and the vault; the separate
   `wal-fetch` binary remains local-directory-only and reports `S3_NOT_CONFIGURED`.

## Deviations from the TypeScript daemon

* `wal-g`/`barman` fail closed at boot when the tool or its S3 configuration is missing; the TS
  factory silently fell back to Barman for an unknown mode and only failed on the first backup.
* WAL-G/Barman `AWS_REGION` follows `BACKUP_PRIMARY_S3_REGION` (default `us-east-1`) instead of
  being hardcoded, so an AWS/R2 bucket in another region works.
* `barman list-backup` sizes keep their unit (`Size: 1.5 GiB` → 1.5 GiB); the TS parser read only
  the number (it stored 2 bytes).
* A `rclone:` off-site target is passed to `rclone` without the scheme prefix (`rclone:offsite:pg`
  → `offsite:pg`); the TS mirror passed the whole string, which is not an rclone remote.
* The Redis userinfo password is percent-decoded for `REDISCLI_AUTH` (like `url.password`); a
  malformed escape is sent as written instead of dropping the Redis target.
* Alternate-engine storage target lists are sorted for a deterministic catalog; the TS code kept
  `Set` insertion order. The LSN WAL-G prints on a push is recorded as `startLsn` (the TS engine
  built it and then dropped it).
* `startup.ts` is a module (`startup::restore_job_state`) and used by `main`, not inlined in `index.ts`.
* Catalog mirroring is synchronous in `save()` (latest-wins) instead of scheduled; it still never
  fails a catalog write and `when_mirrored()` exists for parity.
* `JobQueue::enqueue` marks the first accepted job active before returning (same observable
  semantics as the synchronous TS drain); job bodies run in their own Tokio task so a panic cannot
  kill the queue.
* Filesystem health reports writability but not free space (`statvfs` would need another dependency).
* The instance lock uses `/proc/<pid>` for liveness/command line; `EPERM` cannot be distinguished
  without `kill(2)` (no `nix` dependency in this crate).
* `open_to_file`/`seal_file` are fully buffered (see gap 6).
* Error codes are unchanged; the WAL ingest error keeps its own code (`wal_conflict`, …).
* The object-storage drill compares the exact restored ACTIVE set and then decrypts a bounded
  sample from the backup repository with the escrowed KEK; a corrupt or missing copy fails the
  drill.
* A client that disappears mid-WAL-upload is surfaced by ntex as a transport error (logged, no
  response) rather than the TS daemon's explicit `499`; there is no peer left to answer.
* The in-flight WAL-key map and the per-idempotency-key mutex map are bounded/evicted; the WAL
  in-flight set could previously grow with every distinct segment name.

## Tests

Ported from `deploy/backup-daemon/test/**`; they use `tempfile` directories and in-memory storage
catalogs. Every normal test is database-free; the ignored lab test below is the only one that
starts a real PostgreSQL cluster:

| Rust file | TypeScript source |
| :--- | :--- |
| `tests/cron_test.rs` | `cron.test.ts` |
| `tests/config_test.rs` | `config.test.ts` |
| `tests/crypto_envelope_test.rs` | `cryptoEnvelope.test.ts` |
| `tests/command_runner_test.rs` | `commandRunner.test.ts` |
| `tests/catalog_test.rs` | `catalogStore.test.ts` + `catalogMirror.test.ts` |
| `tests/job_queue_test.rs` | `jobQueue.test.ts` |
| `tests/instance_lock_test.rs` | `instanceLock.test.ts` |
| `tests/artifacts_test.rs` | `storage.test.ts` + `repository.ts` builders |
| `tests/wal_test.rs` | `wal.test.ts` (+ `walNames`) |
| `tests/pg_native_engine_test.rs` | `pgNativeEngine.test.ts` + `backupEngine.test.ts` |
| `tests/restore_drill_test.rs` | `restoreDrillRunner.test.ts` |
| `tests/server_test.rs` | `server.test.ts` |
| `tests/scheduler_test.rs` | `scheduler.test.ts` |
| `tests/startup_test.rs` | `startup.test.ts` |
| `tests/mtls_roles_test.rs` | `mtlsAuthorization.test.ts` + role half of `mtlsRoles.test.ts` |
| `tests/object_storage_manifest_test.rs` | `objectStorageManifest.test.ts` |
| `src/engine/{alternate,wal_g,barman}.rs` (in-file) | `backupEngine.test.ts` command builders, parsers, error mapping, retention, restore chains and factory |
| `src/metrics.rs` (in-file) | S-OPS-02 listeners/registry (no TS counterpart) |
| `tests/live_pg18_pitr_test.rs` | `live-pg18-pitr.test.ts` scratch-cluster smoke (ignored; opt-in) |
| `tests/live_pg18_pitr_full_test.rs` + `tests/lab/live_pg18_pitr.rs` | real full backup + archived WAL + latest/PITR restore lab (ignored; opt-in) |

```bash
cd backend-rs
cargo test -p backup-daemon-rs
cargo clippy -p backup-daemon-rs --all-targets -- -D warnings
cargo fmt -p backup-daemon-rs -- --check
```

The full lab creates a real `initdb` cluster on a free port under a temp directory, runs a full
`pg_basebackup` through the engine, archives WAL with `pg_switch_wal()`, ingests it into the
encrypted repository, stops the primary, and performs **two** restores: latest (all 300 rows) and
`targetTime` before the last batch (200 rows). It never touches `127.0.0.1:55432` and skips as root:

```bash
PG_BIN_DIR=/usr/lib/postgresql/18/bin \
  cargo test -p backup-daemon-rs --test live_pg18_pitr_full_test -- --ignored --nocapture
```

The original scratch-cluster smoke remains available separately:

```bash
BACKUP_LIVE_PG_TEST=1 cargo test -p backup-daemon-rs --test live_pg18_pitr_test -- --ignored
```
