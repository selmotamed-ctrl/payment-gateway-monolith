---
id: core.object-storage
title: Shared Object & Asset Storage Engine
status: implemented
confidence: high
last_verified: 2026-12-18
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - backend-rs/crates/pg-objstore/src/**
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/crates/pg-objstore/src/pgos1.rs
  - backend-rs/bins/object-storage-daemon-rs/src/main.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/storage.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/content.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs
  - backend-rs/bins/core-rs/src/routes/merchant/object_storage.rs
  - backend-rs/bins/core-rs/src/routes/report_host/assets.rs
  - backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs
  - backend-rs/crates/pg-workers/src/monitor_checks.rs
  - backend-rs/bins/core-rs/src/worker_runtime.rs
  - backend-rs/bins/backup-daemon-rs/src/object_storage.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/bins/pgctl/src/**
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
  - admin-front/src/pages/system/object-storage/index.tsx
tests:
  - backend-rs/crates/pg-objstore/**
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/object-storage-daemon-rs/src/main.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/tests.rs
  - backend-rs/bins/core-rs/src/routes/merchant/object_storage.rs
  - backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs
  - backend-rs/bins/backup-daemon-rs/tests/object_storage_manifest_test.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
design_sources:
  - design/02-storage-and-performance/enterprise_object_and_asset_storage_engine_plan_v6.md
gaps:
  - The full-vault per-plane backup parity and restore drill against a live two-host deployment is a manual lab; automated tests cover plane-scoped repositories/manifests/escrow/decrypt with in-memory/local repositories and a real-PG migration/trigger check.
  - Deploy issues distinct `object-storage-live-client` and `object-storage-sandbox-client` leaves mapped one-to-one per plane (plus operator/backup `object-storage-client` cross-plane privileged material) and delivers only the matching per-plane fail-closed KEK keyring/certificate to each core in production.
  - Pre-schema-52 vaults on disk are not automatically repartitioned into `<root>/live` and `<root>/sandbox`; the documented rebuild/copy procedure must be followed (legacy rows lack plane metadata).
  - `BACKUP_ARTIFACTS` is a policy namespace but the backup daemon keeps its own encrypted artifact repository; the namespace is reserved for future core-managed artifacts.
  - Large uploads are buffered in memory (route-capped); a true streaming blob store is future work.
  - `SERVER_PDF` rendering remains client-side (Paged.js/Chrome); report assets are stored and served, not rendered server-side.
  - Pre-v36 report asset bundles in a local directory are not readable by the Rust host; the shared vault is required.
  - The vault daemon is one process serving both plane-scoped stores (path/AAD/KEK/ACL separated); a separately hosted Sandbox vault/daemon topology is not exercised in CI. Live official-provider/attested certification is BLOCKED_EXTERNAL.
---

# Shared Object & Asset Storage Engine

## 1. Purpose and scope

The engine is the single encrypted storage plane for every uploaded or generated file in the platform. It replaces asset `bytea`/base64 columns and local-disk writes with:

- a shared, network-accessible vault (`object-storage-daemon-rs`) used by every `core-rs` node and the backup daemon;
- a PostgreSQL control plane (`storage_objects`, `storage_object_locks`, `storage_object_access_logs`) with append-only/guard triggers;
- a host-agnostic SDK (`crates/pg-objstore`) used by all domain call sites.

The engine does not own PostgreSQL backups (see `core.backup`) or the API authority model (`core.api`); it enforces the authority recorded on each object as defence in depth.

## 2. Database control plane (inside schema 54)

Migration `20261112000000_v36_enterprise_object_storage_engine` adds the v36 control plane; `20261113090000_storage_engine_hardening` adds GC claims, access-log append-only, authorization immutability and indexes; `20261217120000_object_storage_plane_isolation` (schema 53) adds `execution_plane` (`LIVE`/`SANDBOX`) with defaults, immutable/plane fence triggers, plane-aware indexes and GC claim recovery so every object, lock and access-log row belongs to one execution plane. These are inside the current schema 54 (83 migrations). They provide:

| Table | Notes |
| :--- | :--- |
| `storage_objects` | One row per upload, plane-scoped (`execution_plane` immutable, plane bound to database plane). `byte_size > 0`, `chunk_size_bytes >= 4096`, `chunk_count >= 1`; unique `(bucket, storage_key)`; `gc_claim_token`/`gc_claimed_at` make collection safe. |
| `storage_object_locks` | Append-only lock ledger with unique `(object_id, holder_type, holder_id)` and plane fence. |
| `storage_object_access_logs` | Allowed and denied read attempts; append-only (UPDATE/DELETE refused). |
| `report_asset_bundle_entries` | Per-file entries of Report Studio bundle archives. |
| `dispute_attachments`, `aml_case_evidence` | Evidence links (FKs to disputes/merchants/AML cases). |

Domain links: `kyb_documents.storage_object_id`, `reconciliation_runs.storage_object_id` (replaces `file_content`), `regulatory_report_schemas.template_object_id`, `regulatory_report_outputs.storage_object_id`, `report_asset_bundles.storage_object_id`, `merchant_report_asset_bundles.storage_object_id`, `assets.storage_object_id`.

All new FKs are `ON DELETE RESTRICT ON UPDATE CASCADE`; timestamps are `TIMESTAMPTZ(3)`.

### Guard triggers (no GUC backdoors)

`storage_objects_guard_trg` forbids `DELETE` (`STORAGE_OBJECT_DELETE_FORBIDDEN`, 23503), mutating cryptographic identity (`STORAGE_OBJECT_IMMUTABLE_FIELD`, 23514), shortening `retain_until` (`STORAGE_OBJECT_RETENTION_SHORTEN_FORBIDDEN`, 23514), and `PURGED`/`QUARANTINE_REJECTED` while a legal hold is active, an active lock exists, or (for `PURGED`) `retain_until` is in the future (`STORAGE_OBJECT_LEGAL_HOLD_ACTIVE`, `STORAGE_OBJECT_LOCKED`, `STORAGE_OBJECT_RETENTION_ACTIVE`).

`storage_object_locks_guard_trg` forbids `DELETE` and mutation of `id/object_id/holder_type/holder_id`; lock release is an `UPDATE` of `released_at`. Together with the legal-hold transition this gives WORM-style row behaviour: the only legal mutations are lifecycle status, retention extension, locks and audit logs.

## 3. Data plane: `pgos2` (plane-bound) and legacy `pgos1`

`pg-objstore::plane` resolves an `ExecutionPlane` (`LIVE`/`SANDBOX`). Physical stores are plane-isolated under `<root>/live` and `<root>/sandbox`; remote calls carry the plane in the path (`/v1/planes/{PLANE}/...`), and the daemon requires `OBJECT_STORAGE_PLANES`, a default `OBJECT_STORAGE_PLANE`, and a per-identity `OBJECT_STORAGE_CLIENT_PLANES` ACL when both planes are served over mTLS. Single-plane legacy `/v1/...` paths use the configured default plane.

`pgos2` binds the execution plane into the envelope AAD (`pgos2 | plane | ...`) and derives a plane-separated HKDF KEK (`HKDF-SHA256(raw, "pgw-object-storage-plane-kek-v1", plane/version)`) from explicit `OBJECT_STORAGE_LIVE_KEK_KEYRING`/`OBJECT_STORAGE_SANDBOX_KEK_KEYRING` (production requires distinct per-plane keyrings and fails closed when either is missing; the shared `OBJECT_STORAGE_KEK_KEYRING` is a non-production fallback only). A LIVE blob cannot be decrypted/read as SANDBOX (and vice versa) even with the shared development keyring; legacy `pgos1` envelopes are accepted only for a matching plane. Each object is still one immutable encrypted file (`{namespace}/{tenant-or-shared}/{yyyy}/{mm}/{objectId}.v{1,2}.enc`) with per-object random DEK wrapped by the plane KEK, chunked AES-256-GCM frames, size/count/SHA-256 checks and fail-closed corruption handling (`STORAGE_INTEGRITY_CORRUPTED`).

The per-plane `OBJECT_STORAGE_LIVE_KEK_KEYRING`/`OBJECT_STORAGE_SANDBOX_KEK_KEYRING` supplies raw key material with `OBJECT_STORAGE_ACTIVE_KEK_VERSION` selecting the active version; old versions stay readable for rewrap. Production requires explicit, distinct per-plane keyrings; the shared `OBJECT_STORAGE_KEK_KEYRING` (`v1:<64hex>,v2:<64hex>,...`) is a non-production fallback only. The keyring is independent of Vault v1/v2 column secrets; the backup daemon escrows each plane's keyring separately, and a deploy delivers only the matching plane `LoadCredential` file (`object_storage_live_kek_keyring` / `object_storage_sandbox_kek_keyring` hydrating the `_PATH` variables) to each core and both distinct plane keyrings to the privileged backup daemon. A single-plane legacy `pgos1` read is accepted only when its stored plane metadata matches the process plane.

The daemon filesystem store (`FsBlobStore`, `pg-objstore::blob_store`) is byte-compatible with the historical TypeScript store under each plane root: HOT/COLD/QUARANTINE directories, a `tmp/<uuid>.part` write with fsync then rename, mode 0640 and the same `.trash/YYYY-MM-DD/` layout. The core and backup daemon use `RemoteMtlsBlobStore` over the daemon's plane-prefixed mTLS API.

**Bounded memory (R1 P2).** `seal_pgos1_stream` / `decrypt_pgos1_stream` (and the plane-bound `pgos2` equivalent) read and write one chunk at a time, and `FsBlobStore::put_file_with_sha256` hashes while copying a source file through a 64 KiB buffer. The daemon spools a PUT body to a random `create_new` file in the vault's disk-backed `tmp/` (8 GiB cap; never the system temp dir), hashing it during the stream, then publishes it with `publish_spooled_file`: the spool is renamed into the vault instead of copied, so a PUT writes the payload once and does not re-read it for a second digest. GET streams from disk with `ReaderStream` (64 KiB chunks), removing any spool on error; neither direction materialises the object.

Independent 64 MiB disk-backed run (remote 16-core host, three paired trials): PUT **282.0 → 276.9 ms**, GET **119.7 → 89.4 ms**, filesystem writes **64.2 MiB both**, peak RSS **158.1 → 31.0 MiB**. The earlier copy-based spool was 281.5 ms PUT with 128 MiB written; the rename removes that write amplification. At 4 KiB the PUT was 9.9 → 6.1 ms, and at 1 MiB 11.9 → 12.6 ms (within run noise). The R1 report records 30.5 MiB RSS for a 1 GiB mTLS PUT + GET; the independent 64 MiB run is consistent with it.



## 4. Lifecycle and policies

`NAMESPACE_POLICIES` in `pg-objstore::sdk` defines nine namespaces:

| Namespace | Bucket | Max size | Retention (days) | Authority | AV |
| :--- | :--- | ---: | ---: | :--- | :--- |
| `KYB_DOCUMENTS` | HOT | 25 MiB | 2,555 | `kyb:read` | yes |
| `RECON_STATEMENTS` | HOT | 100 MiB | 2,555 | `reconciliation:read` | no |
| `REGULATORY_REPORTS` | HOT | 100 MiB | 3,650 | `compliance:reports:read` | no |
| `REPORT_STUDIO_ASSETS` | HOT | 10 MiB | 1,825 | `reports.studio.read` | no |
| `MERCHANT_STATEMENTS` | HOT | 50 MiB | 2,555 | `reports:read` | no |
| `DISPUTE_EVIDENCE` | HOT | 25 MiB | 2,555 | `disputes:read` | yes |
| `AML_CASE_ATTACHMENTS` | HOT | 50 MiB | 3,650 | `compliance:aml:read` | yes |
| `SYSTEM_BRAND_ASSETS` | HOT | 5 MiB | 365 | `system:assets:read` | no |
| `BACKUP_ARTIFACTS` | COLD | 1 GiB | 90 | `system:storage:admin` | no |

Each policy also declares the MIME allow-list, confidentiality tier and accepted authority set (some namespaces accept more than one read authority, e.g. `kyb:read` or `compliance:read`).

`stage_upload` (no DB transaction) inserts `STAGING`, encrypts and writes to the `BlobStore`. `bind` (inside a caller transaction) upserts the lock and either promotes immediately or moves to `QUARANTINE_PENDING_AV`. Promotion stamps `retain_until` as the maximum of the policy retention, the existing retention and every lock's `retention_floor_until`. Releasing the last lock stamps `gc_eligible_at = GREATEST(retain_until, NOW() + grace)`. `run_gc_batch` moves eligible blobs to `.trash/YYYY-MM-DD/` and marks them `PURGED`; trash is purged after `OBJECT_STORAGE_TRASH_RETENTION_DAYS` (default 7).

SVG uploads are sanitised (script/event handlers/foreignObject/javascript/data HTML/iframes/embedded objects/external hrefs → `STORAGE_SVG_UNSAFE`). Executable headers are refused at sniff time.

## 5. SDK and call sites

`pg-objstore` files: `lib.rs`, `sdk.rs`, `plane.rs`, `pgos1.rs`, `blob_store.rs`, `remote.rs`, `sniff.rs`. Route-level orchestration is in `core-rs` (`admin_extras/storage.rs`, `content.rs`, `writes.rs`, `merchant/object_storage.rs`, `report_host/assets.rs`); every row, lock, access log, GC query, worker sweep and admin maintenance action is filtered by the process execution plane.

The SDK exposes lifecycle/decision helpers:

- `ExecutionPlane` parsing/normalisation, physical root/plane API path helpers, `derive_plane_kek` and plane-bound `pgos2` seal/open/chunk crypto (legacy matching-plane `pgos1` compatibility);
- `build_storage_key`, `validate_stage`, `retention_until`, `gc_eligible_after_release`, `gc_decision`, `orphan_sweep_allowed`;
- `detect_mime`/sniff and SVG/executable rejection;
- `RemoteMtlsBlobStore` with TLS 1.3, CA/client certificate, plane prefix and a bounded response.

`read_authorized` checks ACTIVE status, the holder lock (when a holder context is supplied), the merchant tenant and the namespace's accepted authority set, and writes a `storage_object_access_logs` row for every outcome when the database is reachable. A namespace can accept more than one real role authority; the stored `requiredAuthority` remains the canonical audit value. `create_blob_store` never falls back to local disk in production or when `CLUSTER_CORE_NODE_COUNT > 1`; without a daemon it returns `UnavailableBlobStore` and every storage operation fails closed with `503 STORAGE_UNAVAILABLE`.

## 6. Domain call sites

- KYB upload/download and the join-request flow use `KYB_DOCUMENTS`; the KYB scan worker applies the scanner verdict to both the document and the storage object.
- Reconciliation upload stages `RECON_STATEMENTS` before the DB transaction and binds `RECON_RUN`; the parse worker reads the vault object.
- Regulatory templates/outputs use `REGULATORY_REPORTS`; output generation stages and binds `REG_REPORT_OUTPUT`, replacing/superseding rows releases the old lock.
- Report Studio bundles become one `application/zip` `REPORT_STUDIO_ASSETS` object; rendering extracts files in memory. A merchant developer download mints an HMAC-signed asset URL scoped to the owned bundle.
- Catalog assets upload to `SYSTEM_BRAND_ASSETS` with a `CATALOG_ASSET` lock; assigning a rail logo adds a `RAIL_LOGO` lock (shared multi-record lock).
- Dispute and AML evidence use `DISPUTE_EVIDENCE`/`AML_CASE_ATTACHMENTS` and wait for AV (`QUARANTINE_PENDING_AV`).
- The synthetic seeder stages KYB preview PDFs and reconciliation statements and binds them.
- Dispute and AML evidence have raw-body upload routes, list/content/delete routes and admin/merchant portal sections. Reconciliation runs expose the original statement for download. Brand assets have an authenticated preview, a 5 MiB upload limit and a guarded delete/archive path.

## 7. Workers and monitoring

`ObjectStorageMaintenanceWorker` (`pg-workers::platform_workers::object_storage`, enabled by `WORKER_OBJECT_STORAGE_ENABLED`, interval/batch env) is a cluster singleton. It runs the generic AV fallback (EICAR + active content, not KYB), staging/expired/abandoned GC, integrity scrub, lock reconcile, periodic blob sweep and KEK rewrap. A single leader avoids two nodes scanning the same quarantine row and avoids every node walking the vault. Like every worker it is subject to `worker_controls` (enabled/interval/batch/concurrency/dry-run), so an operator can pause or batch it without a restart.

**Plane-scoped orphan sweep and GC.** The vault is physically partitioned per execution plane (`<root>/live`/`<root>/sandbox`, API `/v1/planes/{PLANE}/...`), so a plane's orphan sweep, GC, trash list and purge list only the caller's plane; `orphan_sweep_allowed()` still honours the explicit `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` flag, which the deploy now enables for both planes because the store is plane-scoped. Per-row GC, integrity scrub (resets `scrub_error_count` on success), lock reconcile, KEK rewrap and trash retention stay enabled; every control-plane route, worker query and admin maintenance action filters by the process plane, GC claims carry a recoverable lease, and the Sandbox mirror is refused admin vault maintenance/backup routes (403).

`ObjectStorageCheck` (`pg-workers::monitor_checks`, id `object_storage`) raises keyed findings for an unreachable vault (P1), scrub errors (P1) and quarantine uploads older than 30 minutes (P2). These become type-aware `PLATFORM_MONITOR` operator cases.

## 8. Backup integration

The backup daemon (`backup-daemon-rs::object_storage`) backs up each execution plane independently (`OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX`): blobs go under `object-blobs/<plane>/{bucket}/{storageKey}`, the manifest under `object-storage/<plane>/active-manifest.json` (v2, with `executionPlane` and per-object rows), and the KEK escrow under `object-storage/<plane>/kek-escrow*.enc` encrypted with a plane-separated escrow key. It verifies every ACTIVE row has its blob (`OBJECT_STORAGE_BACKUP_PARITY_ERROR`), `restore-objects` restores plane-filtered objects, and the restore drill compares only that plane's restored ACTIVE set with its manifest (missing/extra/changed or cross-plane metadata/envelopes fail), then samples up to `OBJECT_STORAGE_DRILL_SAMPLE` rows and decrypts them with the escrowed plane keyring to compare SHA-256. The Sandbox DB backup path is guarded for production (`BACKUP_SANDBOX_PG_*`), and a plane-scoped blob or manifest never leaks into the other plane.

The backup engine's `ArtifactRepository` is tiered (local → S3 → SSH) and the object blobs ride the same repository. The `BACKUP_ARTIFACTS` core namespace remains reserved; backup artifacts are not registered in the core control plane. Prior shared-vault repositories (pre-D-27 layout) are not read by the plane-scoped drill; a fresh backup per plane is required.

## 9. Deploy and operations

- `OBJECT_STORAGE_NODE` is mandatory for >1 core node or a backup host on another host; validation fails with `MULTI_NODE_SHARED_STORAGE_REQUIRED`.
- `pg-deploy-plan::object_storage` renders the `pgobjstore` user, `/var/lib/pg-object-storage/` vault directories, the environment file and the `pg-object-storage-daemon` unit; `pgctl` uploads the binary, credentials, PKI leaves and firewall rules. The KEK keyring travels as a `LoadCredential` and is never written to the daemon host config.
- PKI mints `object-storage-daemon.crt` (SANs: storage private IP, 127.0.0.1, `object-storage-daemon.internal`) and `object-storage-client.crt`.
- `hostPlanner`/`service_env` render the object-storage plane env and the per-plane vault settings; the daemon runs with `OBJECT_STORAGE_PLANES=LIVE,SANDBOX` (single vault process, physically plane-scoped stores) and `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED=true` (safe because the sweep is plane-scoped). Deploy issues distinct `object-storage-live-client`/`object-storage-sandbox-client` leaves mapped one-to-one (`object-storage-live-client=LIVE;object-storage-sandbox-client=SANDBOX`) and delivers only the matching plane certificate/key and keyring to each core; the operator/backup `object-storage-client`/`backup-client` identities remain privileged cross-plane material.
- The PKI/firewall/backup wiring sends the plane keyring env names and per-plane backup settings (`OBJECT_STORAGE_BACKUP_PLANES`, `BACKUP_SANDBOX_PG_*`) and the launcher exports the plane KEK variables; a pre-schema-52 on-disk vault must be rebuilt/copied into the live/sandbox roots.
- Firewall opens 4095 only to core and backup private IPs.
- Health probes run `systemctl is-active` on the storage host and `/v1/health` over mTLS from every core host and the backup host.
- The daemon terminates mTLS in ntex/rustls, validates the client certificate against the CA and its CN **or DNS SAN** against `OBJECT_STORAGE_ALLOWED_CLIENT_CNS`, enforces the `OBJECT_STORAGE_CLIENT_PLANES` ACL (`403` cross-plane), and only then bridges the decrypted stream to the inner HTTP listener. A rejected certificate receives a raw 403 before any HTTP parsing.
- The daemon CLI has an `fsck` mode that reads every object and reports count/bytes/unreadable.
- Admin API (7 routes): `GET /object-storage/summary`, filtered/sorted/paginated objects, detail, filtered access logs (all under `system:storage:read|admin|legal-hold`), `POST/DELETE /object-storage/objects/:id/legal-hold` (`system:storage:legal-hold`) and `POST /object-storage/maintenance/:job` (`system:storage:admin`). The admin portal route `/system/object-storage` (Operations navigation) renders health, object explorer, quarantine and access audit tabs, a detail drawer, the legal-hold approval flow and maintenance/result views.

## 10. Tests

- `crates/pg-objstore/**` — `pgos2` plane AAD/HKDF KEK isolation, legacy `pgos1` matching-plane read, chunk tamper/truncation/reorder, cross-object/plane swap, keyring parsing/rewrap, namespace policy, GC/retention decisions, sniff/SVG/executable rejection, remote mTLS/plane client behaviour.
- `bins/object-storage-daemon-rs/src/main.rs` (18 pass) — every `/v1/*` and `/v1/planes/{PLANE}/*` route (health, blobs, trash, purge-trash, list), traversal refusal, CN/SAN gate, multi-plane ACL, `fsck`.
- `bins/core-rs/src/routes/admin_extras/tests.rs` (19 object-storage tests), `routes/merchant/object_storage.rs` (2), `routes/sandbox/writes.rs` (16 incl. DB-gated reset cleanup) — route contracts, raw-body limits, authority/tenant/plane denial, access-log writes, Sandbox vault-maintenance refusal.
- `crates/pg-workers/src/platform_workers/object_storage.rs` (11 targeted) — AV, plane-scoped GC claim/lease recovery, scrub, lock reconcile, rewrap, orphan sweep.
- `bins/backup-daemon-rs/tests/object_storage_manifest_test.rs` (5) — per-plane blob sync, parity failure, v2 manifest, plane escrow, restore-objects and drill decryption.
- `crates/pg-deploy-plan/src/object_storage.rs` — plan, credential/PKI/firewall/env rendering, multi-node refusal, per-plane env/Kek warnings and backup wiring.
- Fresh PG18.7 schema 53 (migrations 81–82) applied to Live+Sandbox scratch; SQL trigger checks for plane immutability/fences and GC claim recovery; `migrations-contracts` pass; `schema check-sql-objects --strict` 544/0/0; `migrate lint` 82/0 failing; migration 81 backfill handles populated access-log tables by scoping trigger disable/re-enable inside a fail-safe DO block. Live two-host object-storage backup/drill remains manual/unrecorded.

## 11. Status and deviations

Implemented end to end, including D-27 per-plane vault/backup/reset isolation (2026-12-17). Deviations/residuals:

- Regulatory schema templates and outputs keep their nullable legacy encrypted text columns as a fallback for rows created before v36; new writes use the shared vault and all readers prefer `storageObjectId`/`templateObjectId`.
- Report Studio bundles are stored as one encrypted ZIP object rather than one row per file; `report_asset_bundle_entries` and the `REPORT_ASSET_ENTRY` holder type are available for future per-file extraction.
- Backup artifacts are not uploaded through the core SDK; the backup daemon keeps its own encrypted artifact repository.
- Pre-v36 local-directory report assets are not readable; the vault is required.
- Deploy issues distinct per-plane Live/Sandbox client certificate leaves and fail-closed per-plane KEK keyrings (production refuses absent per-plane keyring); pre-schema-52 vaults require the documented on-disk rebuild/copy; a live two-host vault/backup drill and a separately hosted Sandbox vault/daemon are not recorded.

## 12. Hardening and accuracy notes

- Production core without `OBJECT_STORAGE_DAEMON_URL` stays bootable with an `UnavailableBlobStore`; every storage operation fails closed with `503 STORAGE_UNAVAILABLE` and no local-disk fallback.
- Raw-body capture covers every binary storage route: assets (5 MiB), admin/merchant dispute attachments (25 MiB), AML evidence (50 MiB), reconciliation (100 MiB), KYB (25 MiB). Each route has a route-level budget.
- Deploy certificate placement is per consumer: a co-located core/backup host never receives the object-storage server key, and a backup host receives `object-storage-client` in its certificate directory.
- Fresh storage hosts install pinned Bun, create `pgobjstore`, then hand only the storage certificate files to it; storage paths are restricted to `/var/lib/pg-object-storage/`.
- mTLS fails closed on partial TLS configuration and unreadable/missing CA, client certificate or key; production HTTP requires the explicit insecure opt-in.
- `run_gc_batch` re-reads the candidate under a `SELECT ... FOR UPDATE` row lock, checks active locks, legal hold, retention and staging/GC eligibility again, and only then writes `gc_claim_token`. `bind` also locks the object row before checking the claim, so a lock cannot be inserted after the GC re-check and before the blob moves. `place_legal_hold` refuses `409 STORAGE_OBJECT_GC_IN_PROGRESS` when a claim is active. The blob moves to `.trash` before the row becomes `PURGED`; the trash sweep keeps it for seven days, so the row status and the physical trash window are separate concepts.
- All rows now carry `execution_plane` with DB triggers enforcing plane immutability/consistency (schema 52 migration 81); the vault is physically partitioned under `<root>/live` and `<root>/sandbox` with a plane-prefixed API and per-plane KEK/AAD.

## 13. Change history

- 2026-12-14 — v3opt 05: `bind_object` passes its already-locked row to `promote_object`, which no longer re-reads the object or runs separate lock-count/floor queries. One UPDATE promotes the object, computes `retain_until = GREATEST(existing, default, max(active floor))` and requires an active lock through `EXISTS`; zero rows maps to the existing `409 STORAGE_OBJECT_HOLDER_REQUIRED`. Purged/quarantined/claimed pre-checks and the auto-promote (AV) condition are unchanged, and all three callers already pass their transaction connection.
- 2026-12-13 — v3opt 04: the AV CLEAN update now closes the rejected/purged state race and requires an unreleased holder lock in the same statement (`AV_CLEAN_SQL` guard), so the pre-read status/claim/lock query is gone. The infected branch keeps its claim/status re-read, lock release and quarantine update; promotion still runs in the same transaction, so a promotion error rolls the CLEAN verdict back and the object stays PENDING for retry. The holder `EXISTS` is a statement snapshot, not a row lock (it does not serialize an independent holder change).
- 2026-12-13 — v3opt 03: `run_gc_batch` now excludes objects with an unreleased holder lock in the candidate query (before the `LIMIT 100`), so a page of held objects cannot starve an eligible object; the per-candidate lock count was removed. The transaction still re-locks the object row and re-reads status, legal hold, retention, staging/GC eligibility and the live lock count before writing `gc_claim_token`, so a holder added while GC waits still prevents the claim.
- 2026-11-12 — v36 object and asset storage engine.
- 2026-11-13 — Hardening pass: GC claims, access-log append-only, fail-closed storage, raw-body budgets, per-consumer certificates.
- 2026-11-25 — GC lock/claim/legal-hold accuracy remediation.
- 2026-11-16 — Shared-vault orphan sweep fixed after it trashed the other plane's blobs.
- 2026-12-02 — Rewritten for the Rust implementation: `pg-objstore`, `object-storage-daemon-rs`, `pg-deploy-plan`, KEK keyring, worker controls, 7 admin routes and the backup manifest/escrow/drill. Retired the `core-back/lib/objectStorageSdk` and `deploy/object-storage-daemon` paths.
- 2026-12-17 (D-27 audit remediation) — per-plane object storage: `ExecutionPlane` physical roots `<root>/live|sandbox` and `/v1/planes/{PLANE}` API, plane-bound `pgos2` AAD + per-plane HKDF KEKs with overrides, daemon multi-plane ACL, plane-scoped trash/list/purge/fsck/GC, migration 81 plane columns/triggers/claim recovery, plane-scoped worker/core routes, Sandbox reset storage cleanup and admin vault-maintenance 403, per-plane backup blobs/manifests v2/escrow/`restore-objects`/drills. Residuals: pre-schema-52 on-disk vault migration is manual and a live two-host vault/backup drill is not recorded (per-plane client certificate leaves and fail-closed KEK keyrings are implemented and deploy-tested).

## Campaign v2 (2026-12-08)

- `FsBlobStore::stat` now returns `Err` for EACCES/EIO (only `NotFound` maps to absent), so the WORM
  audit-anchor publisher fails closed instead of overwriting an anchor on a transient vault error.
- The restore-drill decrypt preallocation is capped at 8 MiB for an untrusted stored `byte_size`;
  the exact-size and SHA-256 checks are unchanged.
