# Object & Asset Storage — Operations and Disaster Recovery Runbook

Audience: IT operations, security administration, compliance.

## 1. Provision the storage node

1. Pick a dedicated host (`obj-1`) and add it to `pgctl.toml` (import a legacy
   env file first with
   `pgctl config import --env-file deploy.env --out pgctl.toml` if needed):

   ```toml
   [[hosts]]
   name = "obj-1"
   address = "10.10.14.10"
   private_ip = "10.10.14.10"
   roles = ["object-storage"]

   [services.object_storage]
   enabled = true

   [object_storage]
   root = "/var/lib/pg-object-storage/vault"
   live_kek = "secret:OBJECT_STORAGE_LIVE_KEK_KEYRING"
   sandbox_kek = "secret:OBJECT_STORAGE_SANDBOX_KEK_KEYRING"
   active_kek_version = 1
   ```

   The `secret:` values live in the `pgctl secrets` store; generate two distinct
   `openssl rand -hex 32` keys and store each as `v1:<hex>`. Production requires
   explicit, distinct `OBJECT_STORAGE_LIVE_KEK_KEYRING` /
   `OBJECT_STORAGE_SANDBOX_KEK_KEYRING` (or `live_kek`/`sandbox_kek`); it fails
   closed if either is missing. The shared `kek = "secret:OBJECT_STORAGE_KEK_KEYRING"`
   fallback is non-production only.

2. On a fresh host converge the vault, the backup daemon and the release that
   renders the core environment (there is no `core` provision target: core is a
   release service, not a storage component):

   ```bash
   pgctl provision apply --file pgctl.toml --target object-storage --execute
   pgctl provision apply --file pgctl.toml --target backup-daemon --execute
   pgctl deploy --config pgctl.toml --archive pg-release-<release_id>.tar.zst --execute
   ```

   The engine:
   - creates the `pgobjstore` service user and the vault directories;
   - mints `object-storage-daemon` and `object-storage-client` certificates;
   - installs `/opt/pg-object-storage-daemon`, the environment file and the
     `pg-object-storage-daemon` unit;
   - opens 4095 only to core and backup private IPs;
   - injects the matching per-plane client certificate and keyring into each
     core (`object-storage-live-client` on Live, `object-storage-sandbox-client`
     on Sandbox) and both privileged plane credentials into the backup daemon;
   - writes `OBJECT_STORAGE_PLANES='LIVE,SANDBOX'` and
     `OBJECT_STORAGE_CLIENT_PLANES='object-storage-live-client=LIVE;object-storage-sandbox-client=SANDBOX;object-storage-client=LIVE,SANDBOX;backup-client=LIVE,SANDBOX;backup-daemon=LIVE,SANDBOX'`
     into `/etc/pg-object-storage/object-storage.env`;
   - writes `OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX`,
     `BACKUP_SANDBOX_PG_DB_NAME=payment_gateway_sandbox` and the sandbox DB
     endpoint into the backup daemon environment, and exports both distinct
     per-plane keyring credentials to its launcher;
   - enables the plane-scoped orphan sweep for both core planes.
3. Verify from a core host:

   ```bash
   curl -fsS --cacert /opt/pg/current/shared/certs/internal-ca.crt \
     --cert /opt/pg/current/shared/certs/object-storage-live-client.crt \
     --key /opt/pg/current/shared/certs/object-storage-live-client.key \
     https://10.10.14.10:4095/v1/health
   curl -fsS --cacert /opt/pg/current/shared/certs/internal-ca.crt \
     --cert /opt/pg/current/shared/certs/object-storage-live-client.crt \
     --key /opt/pg/current/shared/certs/object-storage-live-client.key \
     https://10.10.14.10:4095/v1/planes/LIVE/health
   ```

   Expect `{"ok":true,...}`; the daemon reports each exposed plane under
   `planes` in `/v1/health`. The deploy's health step also probes this from
   every core host and the backup host.

**Multi-node rule:** two or more hosts with the `core` role, or a `backup` host on another
machine, without an `object-storage` host fail validation with
`MULTI_NODE_SHARED_STORAGE_REQUIRED`. Never store files on a core node's disk.

**Plane isolation:** the single daemon stores LIVE blobs under
`<root>/live` and SANDBOX blobs under `<root>/sandbox`. Clients must call
`/v1/planes/{LIVE|SANDBOX}/...`; requests for a plane the mTLS identity is not
mapped to are refused (`403`). New blobs are `pgos2` with the plane tag and
plane AAD; legacy `pgos1` blobs are readable only on LIVE. Cross-plane blob
copies fail authentication in addition to the path/ACL/trigger checks.

## 2. Daily checks

- Admin portal → **Operations → Object & Asset Storage**.
- Health tab: vault mode, free space, exposed planes, active KEK version, scrub
  errors, active locks.
- Quarantine tab: uploads waiting for AV older than 30 minutes raise a P2 case
  (`quarantine-stuck`). Check `WORKER_KYB_SCAN_*` and the ClamAV daemon.
- Access audit tab: denied reads (`READ_DENIED_TENANT_MISMATCH`,
  `READ_DENIED_AUTHORITY`, `READ_DENIED_QUARANTINE`) show a misconfigured
  authority or a cross-tenant attempt.
- `/health` on the daemon must list both `LIVE` and `SANDBOX` as available and
  readable (`ok: true` per plane); `fsck` on the daemon scans both stores.

## 3. Legal hold

1. Find the object in **Object explorer** (search by storage key, file name or
   id) and open **Inspect**. Confirm the active locks and the holder records.
2. **Place legal hold**, with the case reference / court order / regulatory
   request id in the reason. A legal hold blocks GC and any transition to
   `PURGED` regardless of locks or retention.
3. To release, **Lift legal hold** with the closing reference. Normal retention
   and lock rules then apply again.

## 4. KEK rotation (zero downtime, no blob rewrite)

1. Generate a new key: `openssl rand -hex 32`.
2. Rotate the keyring in the secret store, keeping every version that still has objects, and bump
   the active version in `pgctl.toml`:

   ```bash
   printf '%s' "v1:<old>,v2:<new>" | pgctl secrets set OBJECT_STORAGE_LIVE_KEK_KEYRING
   printf '%s' "v1:<old-sandbox>,v2:<new-sandbox>" | pgctl secrets set OBJECT_STORAGE_SANDBOX_KEK_KEYRING
   ```

   ```toml
   [object_storage]
   active_kek_version = 2
   ```

3. Converge the vault and the services that read it:

   ```bash
   pgctl provision apply --file pgctl.toml --target object-storage --execute
   pgctl provision apply --file pgctl.toml --target backup-daemon --execute
   pgctl deploy --config pgctl.toml --archive pg-release-<release_id>.tar.zst --execute
   ```

   New uploads immediately use `v2`; existing objects still unwrap with `v1`,
   and the backup daemon escrows each plane's key versions before the next
   backup. Production uses separate LIVE and SANDBOX keyrings; rotate both (or
   the one you intend to change) and redeploy core + daemon + backup daemon.
4. In **Object & Asset Storage → Health**, run **KEK Rewrap** (or wait for the
   maintenance worker). It unwraps each DEK with its recorded version and
   rewraps it with `v2`; ciphertext files are unchanged.
5. Verify the summary shows `Active KEK version = 2` and run per plane's
   control database:

   ```sql
   SELECT execution_plane, kek_key_version, count(*)
     FROM storage_objects
    GROUP BY 1, 2;
   ```

   Only then may `v1` be removed from the keyring on a later deploy.
   Per-version, per-plane backup escrows keep older backups decryptable.

**Never remove a key version that still has objects.**

## 5. Restore a file from soft trash

The object-storage maintenance worker moves the claimed object's ciphertext to
that plane's `<root>/<live|sandbox>/.trash/YYYY-MM-DD/{bucket}/{storageKey}`.

1. Locate the file (the StorageObject detail page shows the storage key and
   plane; the purge date is the `.trash` folder).
2. Copy it back to the matching `<root>/<live|sandbox>/{hot|cold}/{storageKey}`
   path. Do not move a file between plane directories.
3. Restore the database row/status from a backup. The blob is useless without
   the matching `storage_objects` row (DEK envelope and SHA-256).
4. If the trash folder is older than `OBJECT_STORAGE_TRASH_RETENTION_DAYS`, it
   has already been hard-deleted: recover from the backup daemon instead.

## 6. Disaster recovery

1. Restore PostgreSQL with the backup daemon's normal procedure (full +
   WAL/point-in-time), including the Sandbox database if sandbox objects are
   part of the recovery.
2. Restore each plane's object store from the same backup run:
   - the repository contains `object-blobs/live/...` and
     `object-blobs/sandbox/...`, plus
     `object-storage/<plane>/active-manifest.json` and
     `object-storage/<plane>/kek-escrow*.enc`;
   - use the daemon's targeted restore to verify before writing:

     ```bash
     backup-daemon-rs restore-objects --plane LIVE --target-dir /var/lib/pg-object-storage/vault
     backup-daemon-rs restore-objects --plane SANDBOX --target-dir /var/lib/pg-object-storage/vault
     ```

     It writes `<target-dir>/<live|sandbox>/{hot|cold}/{storageKey}` and rejects
     missing blobs, wrong-plane manifests/objects or failed decryption;
   - the escrowed keyring decrypts the blobs when the production keyring is
     unavailable; treat it as a secret.
3. Run a restore drill; the report must include the `objectStorage` check with
   a result for each configured plane (`[LIVE] ...; [SANDBOX] ...`,
   `decrypted and verified N/N sampled object(s)`).
4. Start the daemon and probe `/v1/health` and the plane health from a core
   node.
5. If a shard/object is missing, the parity check
   (`OBJECT_STORAGE_BACKUP_PARITY_ERROR`) identifies the affected object ids;
   restore those blobs from the repository before reopening uploads.

## 7. Maintenance jobs

| Job | What it does | Safe on every node? |
| :--- | :--- | :--- |
| `gc` | Purges staging/expired/rejected objects, moves blobs to that plane's `.trash`. | Yes (row guards + plane prefix). |
| `sweep` | Moves orphan vault files in the caller's plane store to `.trash`, purges old trash. | Yes, plane-scoped. |
| `scrub` | Decrypts ACTIVE objects of the caller's plane, verifies SHA-256, increments scrub errors. | Yes. |
| `reconcile-locks` | Releases locks whose domain holder row no longer exists. | Yes. |
| `rewrap` | Rewraps DEKs to the active KEK version for the caller's plane. | Yes. |
| `av-scan` | Generic EICAR/active-content scan of non-KYB quarantine uploads. | Yes. |

Jobs are available to `system:storage:admin` in the portal and via
`POST /api/v1/admin/object-storage/maintenance/<job>`. They are cluster-singleton work; the portal asks for confirmation and shows the result. A legal-hold lift is a separate approval request.

## 8. Incident: vault unreachable

Symptoms: uploads/downloads fail; Platform Monitor opens `platform.object_storage:health` (P1); `/health` probing fails.

1. `systemctl status pg-object-storage-daemon` on the object host;
   `journalctl -u pg-object-storage-daemon -n 100`.
2. Check disk full (`df -h`, the health payload's `freeBytes` and per-plane
   readability).
3. Check the mTLS certificate expiry with `pgctl pki inventory` (or `pgctl pki verify` for a
   chain/SAN/revocation check) and review the client CN allow-list
   (`OBJECT_STORAGE_ALLOWED_CLIENT_CNS`) and plane ACL
   (`OBJECT_STORAGE_CLIENT_PLANES`). A missing plane mapping fails closed with
   `403` on multi-plane daemons.
4. Do not delete `.trash` or vault files to free space without a backup; run
   `sweep` (it only removes orphan files and old trash inside the caller's
   plane).
5. If the host is lost, follow section 6 and point the `object-storage` host (name/address/private
   IP in `pgctl.toml`) at the recovered machine, then redeploy so `OBJECT_STORAGE_DAEMON_URL` is
   re-rendered on every core and the backup daemon.
6. A `403`/`503` on one plane only may mean `OBJECT_STORAGE_PLANES` was not
   rendered with both planes or the backup daemon's
   `OBJECT_STORAGE_BACKUP_PLANES`/`BACKUP_SANDBOX_PG_DB_NAME` is missing. Check
   `/etc/pg-object-storage/object-storage.env` and the backup daemon
   `config.env`.

## 9. Upgrading from the pre-schema-52 shared vault layout

Before D-27, blobs lived directly under `<root>/{hot,cold,quarantine,.trash}`
and used `pgos1`. Current readers expect `<root>/live/...` and
`<root>/sandbox/...`; legacy `pgos1` blobs are readable only on LIVE.

1. Stop core services and the object-storage daemon; snapshot the vault.
2. Move every LIVE object (by `storage_objects.storage_key`, including trash
   files) into the matching `<root>/live/{hot,cold,quarantine,.trash}/...` path
   and keep ownership `pgobjstore`.
3. Old Sandbox objects are `pgos1` and cannot be opened on SANDBOX; reset the
   Sandbox database/vault and recreate Sandbox evidence through the normal
   flows (rebuildable test data).
4. Old backup repositories keep the old shared
   `object-storage/active-manifest.json` layout; restore them with the previous
   release. New backups create `object-storage/<plane>/...` manifests/escrows.
5. Start the daemon with `OBJECT_STORAGE_PLANES=LIVE,SANDBOX` and
   `OBJECT_STORAGE_CLIENT_PLANES`, then verify `/v1/health`, one Live download,
   one fresh Sandbox upload and a restore drill.

## 10. Residual limitations

- Deploy issues distinct `object-storage-live-client` and
  `object-storage-sandbox-client` leaves mapped one-to-one per plane and delivers
  only the matching leaf/keyring to each core; the operator/backup
  `object-storage-client` identity remains trusted for both planes. Protect
  backup/operator credentials as cross-plane privileged material.
- `restore-objects` restores encrypted blobs only; restore the matching
  `storage_objects`/lock rows from the PostgreSQL backup.
- The dedicated Fake Rails PostgreSQL database is not a registered backup
  target; treat it as rebuildable emulator state.
