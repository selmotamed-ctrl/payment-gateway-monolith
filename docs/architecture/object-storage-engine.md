# Shared Object & Asset Storage Engine

## 1. What it is

Every uploaded or generated file (KYB documents, reconciliation statements,
regulatory report outputs and templates, Report Studio asset bundles, merchant
statements, dispute evidence, AML case attachments and rail logos) is stored in
an encrypted object vault served by `object-storage-daemon-rs` over mTLS.
PostgreSQL keeps only the small control plane; new bytes never live in a table
column and never on an individual core node's disk. Regulatory template/output
ciphertext columns remain nullable legacy fallbacks. The `BACKUP_ARTIFACTS`
namespace is reserved; the backup daemon keeps its own encrypted artifact
repository.

The engine has two levels:

1. **Network-shared across nodes with per-plane physical isolation.** A
   dedicated host runs `object-storage-daemon-rs`
   (`pg-object-storage-daemon`) on port 4095. Every `core-rs` node and the
   backup daemon talk to it over mTLS. When more than one core node exists, or
   the backup daemon is on another host, an `object-storage` host in
   `pgctl.toml` is mandatory and the deploy refuses to run without it
   (`MULTI_NODE_SHARED_STORAGE_REQUIRED`). The single daemon serves both
   execution planes while keeping two physically separate directories:
   `<vault-root>/live` for LIVE and `<vault-root>/sandbox` for SANDBOX. Every
   data request addresses `/v1/planes/{LIVE|SANDBOX}/...`; the daemon also
   exposes `OBJECT_STORAGE_PLANES` (`LIVE,SANDBOX`) and
   `OBJECT_STORAGE_CLIENT_PLANES` (mTLS CN/SAN -> allowed planes) and fails
   closed when a multi-plane daemon has no mapping. The deploy issues distinct
   per-plane leaves mapped one-to-one (`object-storage-live-client=LIVE`,
   `object-storage-sandbox-client=SANDBOX`) and delivers only the matching
   plane keyring and certificate to each core; the operator/backup
   `object-storage-client` / `backup-client` / `backup-daemon` identities remain
   privileged cross-plane identities (`OBJECT_STORAGE_CLIENT_PLANES` in
   `object-storage.env`).
2. **Record-shared inside the control plane.** One `storage_objects` row can be
   held by several business records through `storage_object_locks`
   (`UNIQUE (object_id, holder_type, holder_id)`). A rail logo, for example,
   can hold a `CATALOG_ASSET` lock and several `RAIL_LOGO` locks at once.

## 2. Control plane (current schema v53; object-storage plane isolation introduced in schema 52)

Migration `20261217120000_object_storage_plane_isolation` (schema 52,
migration 81) adds `execution_plane` to `storage_objects`,
`storage_object_locks` and `storage_object_access_logs`, backfills it from the
database's `system_execution_plane` row, and adds plane/status indexes and
immutable-plane triggers. The provider-identity columns are from schema 51; schema 53 adds
`crypto_profiles.tolerance_seconds` (unrelated to the storage plane columns).

| Table | Purpose |
| :--- | :--- |
| `storage_objects` | One row per upload: `execution_plane`, namespace, storage key, status, SHA-256, size/chunk geometry, wrapped DEK, DEK nonce, stream nonce prefix, owner merchant, uploading actor, required authority, confidentiality tier, retention, legal hold, GC eligibility, AV verdict, scrub state, staging/activation/purge timestamps. |
| `storage_object_locks` | Current lock rows, with `execution_plane`. `released_at IS NULL` is an active lock. Releasing and re-acquiring a holder reuses its row; the access log keeps the history. |
| `storage_object_access_logs` | Every allowed or denied read with `execution_plane`, actor, holder, IP, request id, bytes served and denial reason. |
| `report_asset_bundle_entries` | Per-file entries of a Report Studio bundle archive. |
| `dispute_attachments`, `aml_case_evidence` | Domain links that own dispute/AML evidence objects. |

Domain links: `kyb_documents.storage_object_id`,
`reconciliation_runs.storage_object_id`, `regulatory_report_schemas.template_object_id`,
`regulatory_report_outputs.storage_object_id`, `report_asset_bundles.storage_object_id`,
`merchant_report_asset_bundles.storage_object_id`, `assets.storage_object_id`.

### Guard triggers

`storage_objects_guard_trg` (BEFORE UPDATE OR DELETE):

- forbids `DELETE` (`STORAGE_OBJECT_DELETE_FORBIDDEN`, SQLSTATE 23503);
- forbids mutating the cryptographic identity (`id`, `namespace`, `storage_key`,
  `sha256_hex`, `byte_size`, `chunk_size_bytes`, `chunk_count`,
  `stream_nonce_prefix`) and `execution_plane`/authority/tenant context
  (`STORAGE_OBJECT_IMMUTABLE_FIELD`, 23514);
- forbids shortening `retain_until` (`STORAGE_OBJECT_RETENTION_SHORTEN_FORBIDDEN`, 23514);
- protects lifecycle edges (no resurrection out of `PURGED` or
  `QUARANTINE_REJECTED`);
- requires a matching `gc_claim_token` before `PURGED`, and refuses the claim
  while a legal hold, active lock or unexpired retention exists; the claim token
  may be cleared in the same `PURGED` transition so claims no longer stick;
- permits a SANDBOX reset/rebuild to purge unheld, non-legal-hold objects ahead
  of retention while LIVE keeps the existing retention boundary; refuses
  `QUARANTINE_REJECTED` while a legal hold or active lock exists.

Plane-fence triggers (`trg_storage_objects_plane_fence`,
`trg_storage_object_locks_plane_fence`, `trg_storage_access_logs_plane_fence`)
fill an omitted `execution_plane` from the database/object plane and reject any
cross-plane insert or plane mutation (`SANDBOX_FENCE_VIOLATION`).
`storage_object_access_logs` and `storage_object_locks` are append-only
(`STORAGE_*_IMMUTABLE_IDENTITY` prevents changing lock/access identity rows).

## 3. Data plane: `pgos2` (and legacy `pgos1` on LIVE only)

Each object is one file under its plane directory:
`<root>/<live|sandbox>/<HOT|cold|quarantine>/<namespace>/<tenant-or-shared>/<yyyy>/<mm>/<objectId>.v1.enc`.
The blob store rooted at `<root>/<plane>` makes listing, trash purge, orphan
sweep and GC see only that plane's subtree. Legacy `.v1.enc` files written as
`pgos1` remain readable only on the LIVE plane with the raw keyring; SANDBOX
rejects them.

New envelopes use `pgos2`:

```
"pgos2" (5 bytes) | planeTag (1 byte: 'L' LIVE, 'S' SANDBOX) | frame 0 | frame 1 | ... | final frame

frame = uint32be(plaintextLength) | AES-256-GCM ciphertext | 16-byte tag
```

- A fresh 32-byte Data Encryption Key (DEK) is generated per object; it is
  wrapped by a plane-derived Key Encryption Key (KEK) with
  `AAD = "pgw-object-storage:pgos2:{plane}:dek:{objectId}:v{keyVersion}"`.
- The KEK comes from `OBJECT_STORAGE_<PLANE>_KEK_KEYRING` (explicit
  `OBJECT_STORAGE_LIVE_KEK_KEYRING` / `OBJECT_STORAGE_SANDBOX_KEK_KEYRING` in
  production; distinct values are required and production fails closed if
  they are missing). A shared `OBJECT_STORAGE_KEK_KEYRING` is a non-production
  fallback only, still domain-separated per plane and version via HKDF-SHA256
  with domain `pgw-object-storage-plane-kek-v1` (`derive_plane_kek`).
- Each chunk uses
  `nonce = streamNoncePrefix(7) | uint32be(chunkIndex) | finalFlag(1)` and
  chunk AAD `pgw-object-storage:pgos2:<planeTag> | objectId(16 bytes) | uint32be(chunkIndex) | finalFlag`.
- The `pgos2` magic/plane tag and the plane in the AAD reject cross-plane blob
  swaps; truncation, reordering, cross-object swaps and bit flips all fail
  authentication. Decryption verifies chunk count, plaintext size and SHA-256.

Default chunk size is 64 KiB. The parser caps a frame at 16 MiB.

## 4. Lifecycle

1. **Stage (outside every caller transaction).** `stageUpload` inserts a
   `STAGING` row with the database execution plane, encrypts the bytes with the
   plane-bound `pgos2` stream and writes ciphertext under the plane's store.
   `retain_until` is NULL at this point, so a rolled-back or malicious upload
   never receives a compliance retention lock.
2. **Bind (pure SQL, inside the caller transaction).** `bind` upserts the lock
   (same plane), then promotes immediately when the namespace does not require
   AV, or moves the object to `QUARANTINE_PENDING_AV` and waits for the scanner.
   Promotion stamps `retain_until` once from the first activation, never shorter
   than an existing retention or a lock's `retention_floor_until`; re-binds and
   CLEAN re-scans do not extend it.
3. **Release.** Releasing the last active lock stamps
   `gc_eligible_at = GREATEST(retain_until, NOW() + GC grace)`.
4. **GC.** After `gc_eligible_at`, the object-storage maintenance worker
   atomically claims the row, moves the file to that plane's
   `.trash/YYYY-MM-DD/`, and only then marks it `PURGED`. A failed move clears
   the claim; a concurrent lock, legal hold or retention boundary cancels it.
   Trash is purged after `OBJECT_STORAGE_TRASH_RETENTION_DAYS` (default 7), per
   plane. The destructive orphan sweep (`OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED`,
   enabled by default and plane-scoped in the SDK) lists only the caller's
   plane, so it cannot trash the other plane's blobs.
5. **Legal hold** blocks purge regardless of locks and retention. A
   compliance/security admin places it immediately; a different authorized
   checker must approve a lift.
6. **KEK rotation.** Rotate each plane keyring (`OBJECT_STORAGE_LIVE_KEK_KEYRING`
   and `OBJECT_STORAGE_SANDBOX_KEK_KEYRING` in production; keep the old version
   in the ring), set `[object_storage] active_kek_version = 2` in `pgctl.toml`,
   redeploy the vault, core and backup daemon, and run **KEK Rewrap** per plane.
   Only the wrapped DEK in the database changes; `.enc` files are never
   rewritten. Keep old versions until every object using them is rewrapped.

## 5. Namespace policies

Each namespace fixes the bucket, allowed MIME types, maximum size, whether AV
is required, default retention, the authority required to read, and the
confidentiality tier. The authoritative table is
`backend-rs/crates/pg-objstore/src/lib.rs` (`NAMESPACE_POLICIES`). Highlights:

| Namespace | Max | AV | Retention |
| :--- | ---: | :--- | ---: |
| `KYB_DOCUMENTS` | 25 MiB | async | 7 years |
| `RECON_STATEMENTS` | 100 MiB | no | 7 years |
| `REGULATORY_REPORTS` | 100 MiB | no | 10 years |
| `REPORT_STUDIO_ASSETS` | 10 MiB | no | 5 years |
| `MERCHANT_STATEMENTS` | 50 MiB | no | 7 years |
| `DISPUTE_EVIDENCE` | 25 MiB | async | 7 years |
| `AML_CASE_ATTACHMENTS` | 50 MiB | async | 10 years |
| `SYSTEM_BRAND_ASSETS` | 5 MiB | no | 1 year |
| `BACKUP_ARTIFACTS` | 1 GiB | no | 90 days |

SVG uploads are rejected when they contain `<script>`, event handler
attributes, `<foreignObject>`, `javascript:`, HTML data URLs, embedded frames,
or external `href`/`xlink:href` references (`STORAGE_SVG_UNSAFE`).
Executable headers (ELF, PE/MZ, Mach-O) are refused at staging
(`STORAGE_MIME_FORBIDDEN`).

## 6. Upload/download call sites

Use only the SDK operations:

- **Upload and bind** (route): stage the blob via
  `pg_objstore::stage_upload`, run the PostgreSQL `sqlx` transaction, and bind
  the holder lock via `pg_objstore::bind_object` inside the transaction.
  Network/disk I/O happens before/outside the transaction by construction.
- **Share an object across records:** inside a transaction call
  `pg_objstore::bind_object` again with the second holder type/id. Each holder
  gets an independent lock.
- **Read (user/admin):** `pg_objstore::read_authorized` in `core-rs`.
  The crate enforces ACTIVE status, the holder lock when `holder_context` is
  supplied, the merchant tenant match, the object's plane and the namespace's
  accepted authority set. Domain routes always supply the holder context.
- **Read (background worker):** internal object-storage read via `pg-workers` /
  `pg-objstore`.
- **Delete/unlink:** delete the domain row, then release the holder lock inside
  the same transaction. Releasing the last lock starts the GC grace window.

### 4-step playbook for a new asset-backed feature

1. Add `storage_object_id` (`uuid REFERENCES storage_objects(id) ON DELETE RESTRICT`)
   in a `backend-rs/db/migrations/` SQL migration and regenerate the schema
   snapshot/codegen.
2. Register a holder type in `StorageHolderType`, and either use an existing
   namespace or add one with a policy in `pg-objstore`.
3. Add the holder existence query to the lock reconciler in `pg-workers` (the
   exhaustive match fails compilation without it). The lock reconciler runs on
   every maintenance tick and also checks that a `RAIL_LOGO` holder still points
   at the object.
4. Use only `pg-objstore` helpers above. Never add a `bytea` column, never
   write an authoritative file to local disk.

## 7. Backup and disaster recovery

The backup daemon backs up and drills each configured execution plane
independently (`OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX` in the deploy; the
default includes SANDBOX when sandbox database settings are present). For each
plane it:

- copies active `.v1.enc` blobs under `object-blobs/<plane>/{HOT|COLD}/{storageKey}`
  (immutable -> incremental) and refuses rows whose `execution_plane` differs;
- fails the run with `OBJECT_STORAGE_BACKUP_PARITY_ERROR` when any ACTIVE row
  for that plane has no blob in the repository;
- writes `object-storage/<plane>/active-manifest.json` with `executionPlane` and
  the plane's object set, and compares the full restored ACTIVE set for that
  plane during drills (missing/extra/changed rows or wrong-plane rows fail);
- escrows the keyring per plane/version under
  `object-storage/<plane>/kek-escrow.enc` and
  `object-storage/<plane>/kek-escrow-v<N>.enc`, encrypted with a plane-separated
  backup escrow key;
- decrypts a bounded sample with the plane's escrow during every restore drill
  (`OBJECT_STORAGE_DRILL_SAMPLE`) and verifies SHA-256 and plane-bound AAD.
- supports targeted vault restore with `backup-daemon-rs restore-objects
  --plane <LIVE|SANDBOX> --target-dir <root>`, which verifies manifest, escrow,
  plane and SHA-256 before writing `<root>/<live|sandbox>/<bucket>/...`.

The platform deploy delivers distinct fail-closed plane KEK keyrings to the
matching core (`OBJECT_STORAGE_LIVE_KEK_KEYRING` to Live, `…_SANDBOX_…` to
Sandbox) and both distinct plane keyrings/credentials to the privileged backup
daemon launcher. The dedicated Fake Rails PostgreSQL database is not a
registered backup target. The Platform Monitor check id is `object_storage`; case keys are
`platform.object_storage:health`, `:scrub-errors` and `:quarantine-stuck`.

## 8. Environment

The service environment is injected by `pgctl` from `[object_storage]` and
`[services.object_storage]` in `pgctl.toml`; these are the runtime keys the
daemons and core read.

| Key | Meaning |
| :--- | :--- |
| `OBJECT_STORAGE_DAEMON_URL` | `https://<object-node>:4095`. Required in production or multi-node mode; core refuses to boot without it. |
| `OBJECT_STORAGE_<PLANE>_DAEMON_URL` / `_ROOT_DIR` / `_TLS_*` / `_ALLOW_INSECURE_HTTP` | Optional per-plane overrides read by `core-rs` (`apply_plane_env_overrides`). |
| `OBJECT_STORAGE_TLS_CA_PATH` / `_CLIENT_CERT_PATH` / `_CLIENT_KEY_PATH` | mTLS material. |
| `OBJECT_STORAGE_PLANES` | Planes exposed by the daemon (`LIVE,SANDBOX` in the deploy). |
| `OBJECT_STORAGE_CLIENT_PLANES` | `identity=LIVE[,SANDBOX];...` mTLS CN/SAN to plane ACL; required for a multi-plane daemon. |
| `OBJECT_STORAGE_ALLOWED_CLIENT_CNS` | Allowed mTLS client identities (`object-storage-live-client,object-storage-sandbox-client,object-storage-client,backup-client,backup-daemon`). |
| `OBJECT_STORAGE_KEK_KEYRING` | Legacy raw `v1:<64 hex>[,v2:<64 hex>]` keyring; non-production fallback only (each plane still derives its own KEK via HKDF). Production requires explicit per-plane keyrings. |
| `OBJECT_STORAGE_<PLANE>_KEK_KEYRING` | Required in production; explicit per-plane raw keyring (must differ between LIVE and SANDBOX). |
| `OBJECT_STORAGE_ACTIVE_KEK_VERSION` | Version used for new DEK wraps. |
| `OBJECT_STORAGE_ROOT_DIR` | Vault root (`{live,sandbox}`, each with `{hot,cold,quarantine,tmp,.trash}`). |
| `OBJECT_STORAGE_TRASH_RETENTION_DAYS` | Soft-trash recovery window. |
| `OBJECT_STORAGE_GC_GRACE_HOURS` | Grace after the last lock release. |
| `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` | Plane-scoped destructive orphan sweep (enabled by default in the deploy; fails safe inside a multi-plane daemon without a client ACL). |
| `OBJECT_STORAGE_BACKUP_PLANES` | Backup/drill planes (`LIVE,SANDBOX`) for `backup-daemon-rs`. |
| `CLUSTER_CORE_NODE_COUNT` | Enforces the shared-storage guard. |
| `WORKER_OBJECT_STORAGE_*` | Maintenance worker enable/interval/batch. |

## 9. Hardening notes

- Production without `OBJECT_STORAGE_DAEMON_URL` boots but fails closed with
  `503 STORAGE_UNAVAILABLE`; it never falls back to local disk. Multi-node
  without a URL refuses to boot.
- Raw-body capture covers every storage upload route with per-route limits.
- mTLS requires all three files when HTTPS is used; missing CA/client material
  is a startup error, not an unverified connection.
- GC/discard claims the row before touching the blob. Backups repair every
  required tier and the drill tries every tier.
- Legal-hold lift is maker-checker through Approvals; the portal's object list,
  quarantine queue and access audit use server-side paging/filtering/sorting.
- Cross-plane decryption is rejected by `pgos2` plane tags + plane AAD + derived
  KEK. Cross-plane vault paths/trash/purge and listing are isolated by the
  `<root>/<plane>` store. Cross-plane database rows are rejected by the schema
  52 triggers. Backup manifests/escrows are plane-namespaced and reject
  mismatched planes.

## 10. Residuals

- Deploy issues distinct `object-storage-live-client` / `object-storage-sandbox-client`
  leaves mapped one-to-one per plane and delivers only matching credentials to
  each core; the operator/backup `object-storage-client` and `backup-client`
  identities remain privileged cross-plane material. A live two-host vault/backup
  drill is not recorded. Upgrading a pre-schema-52 on-disk vault requires the
  documented manual move/rebuild.
- The object-store backup restore command restores blobs to a target directory;
  restoring the matching `storage_objects` database state still comes from the
  PostgreSQL backup chain.
- Live and Sandbox backups are selected together by the deploy. Running a
  Live-only or Sandbox-only object backup requires changing
  `OBJECT_STORAGE_BACKUP_PLANES`.

## 11. Upgrading a pre-schema-52 shared vault

The pre-D-27 daemon stored blobs directly under `<root>/hot`, `<root>/cold`,
`<root>/quarantine` and `<root>/.trash` and wrote `pgos1` envelopes. Schema 52
expects `<root>/live/...` and `<root>/sandbox/...`, and new readers only open
legacy `pgos1` blobs on the LIVE plane. There is no automatic on-disk vault
rewrite in the migration or `pgctl`:

1. Stop core and the object-storage daemon and take a filesystem snapshot/copy
   of the vault.
2. For LIVE, move each object listed by `storage_objects.storage_key` (including
   soft-trash files still present) from `<root>/{hot,cold,quarantine,.trash}` to
   `<root>/live/{hot,cold,quarantine,.trash}`, preserving relative paths and
   `pgobjstore` ownership. LIVE keeps read compatibility with `pgos1`.
3. SANDBOX objects from the old shared layout are `pgos1` envelopes and are
   refused on the SANDBOX plane. Treat the Sandbox vault/control rows as
   rebuildable: reset the Sandbox database and re-upload/recreate Sandbox
   evidence via the normal flows (or restore only Live objects if reusing an old
   scratch vault).
4. Existing backup repositories written before schema 52 contain the old
   `object-storage/active-manifest.json` and shared blob prefix, not the
   per-plane `object-storage/<plane>/...` layout. Keep the previous release/docs
   for restoring those repositories; new backups create per-plane manifests and
   escrows.
5. Start the daemon with `OBJECT_STORAGE_PLANES=LIVE,SANDBOX`,
   `OBJECT_STORAGE_CLIENT_PLANES=...` and the plane store env, then verify
   `/v1/health`, a Live download, a fresh Sandbox upload and a restore drill.
