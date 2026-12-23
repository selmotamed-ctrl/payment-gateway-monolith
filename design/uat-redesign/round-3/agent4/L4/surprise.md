# A13 — "The slip that says healthy while its delta failed" (`#a13`)

*Area 13 of the L4 "What happened here?" walkthrough — direct link from the Evidence Index. English-only concept text; this is a text script, not HTML. Every record quoted here comes from the truth pack (live values captured 2026-12-22 ~20:01 UTC; counts and run lists move as testers act).*

> **What you will prove:** the backup overview is not lying when it says `healthy: true`: that flag is the backup daemon/engine, its targets and the continuous WAL stream; the scheduled delta run is a separate record with its own result word, and it failed (`FAILED`) for one named reason — PostgreSQL `summarize_wal` is off — while the last full backups and restore drills `PASSED` and the object vault is healthy with 608 `ACTIVE` sealed objects.
>
> **Where you are:** the Live plane records on the test server (the non-production machine used for all UAT actions). Every record this station needs already exists here. You create nothing, restore nothing and change nothing; every step is a read.
>
> **Where this station sits:** Leg 3 of the evidence tape (who guards it, watches it and keeps the proof), station 14 = A13. It holds the files other stations store (A03's KYB documents, A07's reconciliation statements, A10's report bundles), it copies the database and the vault, and its drills prove the restored ledger (A06), audit records (A08) and objects match. Its failures can be caught by A11's monitor as an operator case.

## The strange result (your Torn Slip for A13)

```
backup overview    engine pg-native · healthy true
                   configured true · daemonReachable true
wal archive lag    0 · targets healthy
scheduled delta    2026-12-22T07:33:19Z   FAILED
message            delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")
last full + drill  PASSED 2026-12-20 12:47Z
object storage     REMOTE_MTLS · health ok · KEK version 1
objects            608 ACTIVE · 608 locks · 0 quarantine · 0 scrub errors
…because ______
```

Below the strip, in plain text:

> This is one real page printed side by side from two real records on this test server: the backup summary and the object-vault summary. The backup overview says **healthy**, but a scheduled **delta backup** says **FAILED**. Which one is lying?
>
> You cannot decide from the torn strip alone. Before you are asked to choose, the **Reading Key** below explains every word on it and gives the exact doors and read-only queries where the rest of the records live. Then you will pull the real records and pick which story fits all of them.

Your live run timestamps and counts may differ (new backups and new vault objects appear as testers work); the fixed shapes are the words `healthy true`, `FAILED`, `summarize_wal` and the `pg-native` engine. Record the rows you actually open.

## Reading Key for A13 (before any question)

**Words on the slip** (short meaning shown beside the word at first use; full meaning opens on demand):

| Word | Short meaning |
|---|---|
| Backup overview | The backup service's own health summary |
| pg-native | Built-in backup engine (full/delta/WAL) |
| `healthy: true` | The engine and its checks report healthy |
| `configured` / `daemonReachable` | Backup is set up and the daemon answered |
| WAL | Write-ahead log of database changes |
| Archive lag · WAL streaming | How far behind the archived WAL is |
| Targets | Destinations a backup copies to and verifies |
| Delta backup | Backup of changes since the last full backup |
| FAILED / PASSED | Result word of one run: did not finish / succeeded |
| summarize_wal | PostgreSQL switch needed for fast delta backups |
| `postgres_core` cluster | Name of the PostgreSQL database cluster in the message |
| Restore drill | Practice restore that proves backup is usable |
| Object storage (vault) | Encrypted shared store for files and evidence |
| Storage object | One encrypted file's control record |
| REMOTE_MTLS | Vault mode: reached over two-way TLS certificates |
| KEK version 1 | Encryption key generation wrapping file keys |
| ACTIVE | Object status: usable, scanned, stored in vault |
| Locks | Protections currently held on vault objects |
| Quarantine | Safe isolation of a suspicious file |
| Scrub error | Failed integrity check of a sealed vault object |

**Words you meet while pulling the records:**

| Word | Short meaning |
|---|---|
| mTLS | Two-way certificate proof between internal services |
| Namespace | Named folder of vault objects |
| Legal hold | Order that keeps an object from deletion |
| Retention | Rule keeping an object until a set time |
| Antivirus (AV) scan | Checks uploaded file for malware |
| Garbage collection (GC) | Safe removal of expired objects |
| PGBKv3 | Chunked encrypted backup envelope (PGBKv2 readable) |
| Escrow | Separately sealed key copy stored with a backup |
| Append-only access log | Log that only grows; rows cannot be edited |
| Operator case | Staff work ticket for an operational problem |
| Data Lab | Quick preparation actions on the test server |
| Strain | Honest limit where a re-run is not possible |

**The exact doors and read-only records you need (all available before you act):**

- **Admin portal** `http://127.0.0.1:8080/` — the staff web app; sign in by hand as `dev-admin@payment-gateway.local` (COMPLIANCE, maker+checker, 54 authorities including wildcard `*`; MFA off; the private password is handed over privately and never written in notes or screenshots). This is the only browser door to these records.
- **Backup screen:** `http://127.0.0.1:8080/system/backups` (direct link). Backed by the admin routes `/system/backups/{overview,catalog,trigger,policy,drill}`; the live overview is `GET /api/v1/admin/system/backups/overview` (HTTP 200). The runs list comes from the catalog.
- **Object-storage screen:** `http://127.0.0.1:8080/system/object-storage` (direct link). Backed by the admin routes `/object-storage/{summary,objects,access-logs,legal-hold,maintenance}`; the live summary is `GET /api/v1/admin/object-storage/summary` (HTTP 200).
- **Daemon doors (not browser doors):** backup daemon mTLS `https://127.0.0.1:4090/` (health path `/health`); object-storage daemon mTLS `https://127.0.0.1:4095/` (health path `/v1/health`). Both listen on loopback only and need a client certificate you do not have (`/etc/pg/credentials` is root-only). Trying them in a browser is the refusal you reproduce in A13-7.
- **Optional operator-case check:** Admin portal `/operator-cases` — if the screen offers the documented case-type filter, look for `BACKUP_FAILED` (a catalogue case type). The truth pack does not record a live `BACKUP_FAILED` case for the `07:33:19Z` delta run; record what you find, do not expect one.
- **Read-only database records** (shown by the UAT's read-only check when available; a read-only query reads records and changes nothing):
  - `select status, count(*) from storage_objects group by status;` → `ACTIVE | 608` at check.
  - `select execution_plane, count(*) from storage_objects group by execution_plane;` → `LIVE | 608` at check; the separate Sandbox database `payment_gateway_sandbox` held `storage_objects` 0 rows at check.
  - Backup runs and WAL figures come from the `/system/backups` screen/API; the truth pack quotes `GET /api/v1/admin/system/backups/overview` fields, not a SQL table for runs.

**What the slip means in plain words:** the overview line is the backup service's own statement about its engine, its reachability, its continuous WAL stream and its targets. A backup **run** is a separate record with its own result (`PASSED` or `FAILED`) and its own message. The bottom lines are the object vault's own summary. You will pull all three sets of records and see how they can all be true together.

**Think first (no clicking needed):** If the shop asks "are we protected right now?", is the honest answer "the dashboard says healthy", "the last scheduled delta failed", or both with a reason? Keep your sentence in mind; the pull below lets you prove it.

## Preparation — what you need is already on the test server

You need one working staff sign-in and two Admin screens. There is no data to seed and no fault to create: the failed delta run, the passed full backups and drills, and the 608 vault objects are already real records on this test server. **By hand** opens first.

### Way 1 — By hand (opens first)

**A13-P1. Open the backup screen as the staff reviewer**

- **Where:** Admin portal `http://127.0.0.1:8080/system/backups` (direct link). If the sign-in page appears, sign in as `dev-admin@payment-gateway.local`.
- **Do:** Open the address; if asked to sign in, enter the email and the private password and press the sign-in control.
- **Enter:** email `dev-admin@payment-gateway.local`; private password (handed over privately; never written down or screenshotted).
- **See:** the Admin portal opens `/system/backups`; the overview shows engine `pg-native`, `healthy: true`, `configured: true`, `daemonReachable: true`, WAL archive lag `0`, `targets healthy`; the runs/catalog list contains the latest full backup/drill rows and the `2026-12-22T07:33:19Z` scheduled delta row (your live list may have newer rows).
- **Meaning:** confirms the only browser path to backup records works; the backup daemon itself is mTLS-only and is not a browser door.
- **If not:** sent back to sign-in = not signed in; enter the email/password by hand. Sent to Dashboard or shown 403 = wrong account; use `dev-admin@payment-gateway.local` (it carries wildcard `*`). Page blank/error while `GET /api/v1/admin/system/backups/overview` returns 200 with your session = record the UI mismatch; full browser click-through of every Admin route was not verified in Phase 0. `daemonReachable: false` = report a backend reachability problem; do not read further values as healthy.
- **Fold — Proof:** `GET /api/v1/admin/system/backups/overview` → HTTP 200, `configured=true`, `daemonReachable=true`, `healthy=true`, engine `pg-native`, `targets healthy`; WAL streaming 0 MiB behind (truth `_testenv.md` Blockers #5); unit `pg-backup-daemon.service` active, started 12:44:38 EET (`_testenv.md`); admin surfaces `/system/backups/{overview,catalog,trigger,policy,drill}` (`areas.md` A13); daemon routes `/v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*}` (`areas.md` A13; `backup-daemon-rs/src/server.rs`).

**A13-P2. Open the object-storage screen**

- **Where:** same browser session, direct link `http://127.0.0.1:8080/system/object-storage`.
- **Do:** Open the address and read the summary values.
- **Enter:** nothing.
- **See:** the object-storage summary shows health ok, mode `REMOTE_MTLS`, latency about 3.79 ms at check, 608 `ACTIVE` objects, 608 active locks, legal holds `0`, scrub errors `0`, no quarantine pending, and `KEK version 1`; the screen's links match the admin routes `/object-storage/{summary,objects,access-logs,legal-hold,maintenance}`.
- **Meaning:** proves the vault is up, sealed and holding real evidence — and gives you the indirect health you can actually see, because `:4095` itself is mTLS-only.
- **If not:** page error/blank = record it; if `GET /api/v1/admin/object-storage/summary` returns 200 with your session, the API is up. Sent to Dashboard/403 = wrong account; use `dev-admin@payment-gateway.local`. Counts may change if other testers upload evidence; record the numbers you actually see.
- **Fold — Proof:** `GET /api/v1/admin/object-storage/summary` → HTTP 200, `health.ok=true`, `mode=REMOTE_MTLS`, latency 3.79 ms, 608 ACTIVE objects (`_testenv.md`); summary also records 608 active locks, legal holds 0, scrub errors 0, no quarantine pending and KEK v1 (`_testenv.md` line 112; `areas.md` A13); unit `pg-object-storage-daemon.service` active, started 12:44:33 EET; daemon routes `/v1/health`, `/v1/blobs/*`, `/v1/planes/{plane}/blobs/*`, `/v1/trash/*`, `/v1/purge-trash`, `/v1/list/*`; admin surfaces `/object-storage/{summary,objects,access-logs,legal-hold,maintenance}`.

### Way 2 — Data Lab (quick)

**Status: there is no A13 Data Lab action in today's catalog, and none is documented in the truth pack.** You do not need one because this station prepares nothing.

- **Where:** this UAT Studio → Data Lab (quick) tab; look for an A13 object-storage/backup action.
- **Do:** none — the deployed catalog has 27 actions; the documented categories are seeding, verification gate, Sandbox API, Fake Rails helpers and scoped database resets. No object-storage or backup action is documented.
- **Enter:** nothing.
- **See:** no A13 action appears. If you look at the other live actions on this deployment, all 27 fail (the UAT bundle has no repo/cargo, no server-side credentials or environment, stale `localhost:5101–5104` front URLs, a missing `scripts/prepare-databases.sh`, and HTTP actions need pasted tokens); dry-run previews report success but live calls fail with errors such as `Missing PostgreSQL connection string` or `FAKE_RAILS_CONTROL_UNAUTHORIZED` (HTTP 401).
- **Meaning:** Data Lab is not a preparation path for A13 today; the failed delta record and the 608 vault objects are already on the test server, and the behaviour under test is read-only.
- **If not:** if a newer deployment shows an A13-labelled action, it must state what it changed and you still perform the read-only pull yourself; do not assume it ran or trust a dry run. Today use Way 1.

### You are ready (same check for both ways)

- `/system/backups` loads as `dev-admin@payment-gateway.local`, and the overview shows engine `pg-native`, `healthy: true`, WAL archive lag `0`, `targets healthy`.
- `/system/object-storage` loads, and the summary shows health ok, `REMOTE_MTLS`, 608 ACTIVE objects / 608 active locks / 0 quarantine pending / 0 scrub errors / legal holds 0 (point-in-time; concurrent testers may move the counts).
- If either line is false, do not continue; fix sign-in with A13-P1/P2.

**A second time:** every step on this station is a read; refresh or reopen the links. Counts can move (new KYB/reconciliation uploads add `storage_objects`; new backup runs appear as the scheduler ticks). Record the row and time you actually read. Do not try to "reset" the backup system — that is operator work (see Strain).

## The Pull — pull the records, choose the cause, re-read

### A13-1. Read the backup overview (the dashboard's own statement)

- **Where:** Admin portal `http://127.0.0.1:8080/system/backups` (signed in as `dev-admin@payment-gateway.local`), overview area; API equivalent `GET /api/v1/admin/system/backups/overview`.
- **Do:** Read every overview field: engine, healthy, configured, daemonReachable, WAL archive lag, targets.
- **Enter:** nothing.
- **See:** `engine: pg-native`, `healthy: true`, `configured: true`, `daemonReachable: true`, `WAL archive lag: 0`, `targets healthy`; WAL streaming was 0 MiB behind at check.
- **Meaning:** this is the backup service's health statement about its engine, the continuous WAL stream and its targets — it is not a statement that every scheduled job succeeded.
- **If not:** `daemonReachable: false` or a non-200 overview = report a reachability fault (the indirect health is gone); wrong screen/account = redo A13-P1. If your live values differ (for example WAL lag is no longer 0), record the real values; do not force this script's numbers.
- **Fold — How it works.** The overview is answered by the backup daemon (`:4090`) through the admin API with your staff session; a browser never talks to `:4090` directly. `pg-native` is the built-in backup engine: full backups, delta backups (changes since the last full backup) and WAL archiving (the write-ahead log of database changes) used for point-in-time restore. `targets` are the places a backup copies to and verifies; the overview aggregates their status. A backup **catalog** records the runs and policy is the schedule configuration.
- **Fold — Proof.** `GET /api/v1/admin/system/backups/overview` → 200 `configured=true daemonReachable=true healthy=true engine=pg-native targets healthy`; WAL streaming 0 MiB behind (`_testenv.md` Blockers #5); backup daemon routes `/v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*}`; admin surfaces `/system/backups/{overview,catalog,trigger,policy,drill}`; source `backup-daemon-rs/src/{main,crypto,server,catalog}.rs`, `wal_archive.rs`; daemon unit active since 12:44:38 EET. The policy route exists (`/system/backups/policy`); the truth pack does not quote its live contents — mark that `NOT VERIFIED` if you open it. Running binary hash of the daemon is `NOT VERIFIED` (started before the 14:46 EET installed release build).

### A13-2. Read the runs list and find the failed scheduled delta

- **Where:** Admin `/system/backups` runs/catalog list (same screen; backed by admin `/system/backups/catalog`).
- **Do:** Find the newest scheduled delta run and read its date, result and message; also find the newest full backup row and the newest restore drill row.
- **Enter:** nothing. (The truth snapshot's failed row is dated `2026-12-22T07:33:19Z`; if newer runs exist, read the newest delta row and note its timestamp.)
- **See:** scheduled delta `2026-12-22T07:33:19Z` **FAILED** with message `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`; the last full backups and drills **PASSED** on 2026-12-20 12:47Z.
- **Meaning:** the failing thing is one named scheduled job with its own explicit cause and message, not the whole engine.
- **If not:** no run rows on screen = record the UI state and use the documented admin `/system/backups/catalog` route if available; full browser click-through was not verified in Phase 0. The scheduler keeps producing runs, so the `07:33:19Z` row may be replaced by a newer delta row — read the newest delta row and its message. If the newest delta now says `PASSED`, record that change honestly (an operator may have changed `summarize_wal` since the truth snapshot); the judgment below applies to a current row that shows the `summarize_wal` failure.
- **Fold — How it works.** Each run carries its own result line. A delta run needs the PostgreSQL cluster setting `summarize_wal` (`on`) to summarize the write-ahead log since the last full backup; when the setting is `off`, the run fails with that exact sentence. Full backups and the WAL stream use their own paths, so they can keep succeeding while delta fails.
- **Fold — Proof.** Live truth (`audit.md`, `_testenv.md` Blockers #5): latest scheduled delta `2026-12-22T07:33:19Z` FAILED `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`; last full backups and drills PASSED 2026-12-20 12:47Z; `summarize_wal` source `backend-rs/crates/pg-deploy-plan/src/storage/postgres.rs`; catalog/runs listed in admin routes `/system/backups/{overview,catalog,...}` and daemon routes `/v1/{...runs...}`; the truth pack quotes the run facts, not the catalog's raw JSON.

### A13-3. Read the restore drills and the backup safety chain

- **Where:** Admin `/system/backups` drill/catalog area (same screen; admin surfaces `/system/backups/{overview,catalog,trigger,policy,drill}`).
- **Do:** Read the newest restore drill row and the full backup it belongs to. Do not use any control on this screen that triggers a backup, runs a drill or edits policy — those are operator-only on this shared server (see Strain).
- **Enter:** nothing.
- **See:** full backup and restore drill rows show **PASSED** on 2026-12-20 12:47Z. A restore drill is a scratch PostgreSQL restore of the latest backup with ledger/audit/object parity checks; the truth pack does not quote this drill's internal parity counts, so record anything the screen shows but do not invent numbers.
- **Meaning:** "can we restore?" was tested on the last full backup and passed; the backup is an encrypted full/delta/WAL repository with a signed manifest and catalog, and the drill also covers the object-storage manifest, escrow and `restore-objects` with drill decryption.
- **If not:** no drill row, or a drill shows FAILED, record its message. A backup or drill failure can raise a typed operator case (`BACKUP_FAILED` is a catalogue case type and the platform monitor includes a backup check); the truth pack does not record a live `BACKUP_FAILED` case for the `07:33:19Z` delta run — optionally open `/operator-cases` and record what you see. If the screen shows no drill history, record the UI gap and rely on the overview/catalog routes.
- **Fold — How it works.** A backup counts only if it can be restored. The drill restores the latest backup into a scratch PostgreSQL instance and checks the double-entry ledger, audit records and vault objects against the backup's manifest (including the object-storage manifest and escrow key material used to decrypt objects), then reports `PASSED`. PGBKv3 is the chunked encrypted backup envelope (older PGBKv2 remains readable). WAL is the database change stream the daemon archives; the release ships `wal-fetch`, the restore command that fetches WAL for point-in-time restore.
- **Fold — Proof.** Sources: `backup-daemon-rs/src/{drill,object_storage}.rs`, `backup-daemon-rs/src/{main,crypto,server,catalog}.rs`, `backup-daemon-rs/src/wal_archive.rs`; `backend-rs/bins/wal-fetch/src/*`; `pg-workers/src/backup_monitor` (monitor check for coverage C-61); coverage C-45 & C-61; terms Restore drill / Backup / WAL. Live: full + drill PASSED 2026-12-20 12:47Z; WAL streaming 0 MiB behind. Per-drill parity counters are `NOT VERIFIED` in the truth pack (not quoted).

### A13-4. Open the object vault and read its summary

- **Where:** Admin portal `http://127.0.0.1:8080/system/object-storage` (direct link, same session); API `GET /api/v1/admin/object-storage/summary`.
- **Do:** Open the page and read every summary value.
- **Enter:** nothing.
- **See:** health ok, mode `REMOTE_MTLS`, latency about 3.79 ms at check, 608 `ACTIVE` objects, 608 active locks, legal holds `0`, scrub errors `0`, no quarantine pending, `KEK version 1`.
- **Meaning:** the object vault is up, sealed and holding real evidence; it is neither empty nor reporting corruption. It is a separate service and record from the database backup run.
- **If not:** page fails while the summary API returns 200 = record the UI gap; summary non-200 = report it. Counts move as other testers add evidence or run Sandbox flows; record what you see. Direct `https://127.0.0.1:4095/v1/health` is mTLS-only and cannot be verified from your browser or an unprivileged shell (A13-7); the Admin summary is the reachable health record.
- **Fold — How it works.** The vault daemon (`object-storage-daemon-rs`, mTLS `:4095`) stores encrypted blobs in `pgos1`/`pgos2` sealed form. The control plane in the core database keeps one `storage_objects` row per file (namespace, status, hash, size, plane, confidentiality, retention), its locks (`storage_object_locks`) and an append-only access log (`storage_object_access_logs`). `ACTIVE` means a usable sealed object; active locks are protections currently held; a scrub error is a failed integrity check of a sealed object (0 here); quarantine states isolate suspicious files. The maintenance worker runs every 60 s.
- **Fold — Proof.** Live: `GET /api/v1/admin/object-storage/summary` → 200 `health.ok=true, mode=REMOTE_MTLS`, latency 3.79 ms, 608 ACTIVE (`_testenv.md`); DB `storage_objects` 608, all `execution_plane=LIVE, status=ACTIVE`: `KYB_DOCUMENTS` 448, `RECON_STATEMENTS` 160; summary: 608 active locks, legal holds 0, scrub errors 0, no quarantine pending (`_testenv.md` line 112); KEK v1 (`areas.md` A13); vault routes `/v1/health, /v1/blobs/*, /v1/planes/{plane}/blobs/*, /v1/trash/*, /v1/purge-trash, /v1/list/*`; source `backend-rs/bins/object-storage-daemon-rs/src/main.rs:719-936`, `backend-rs/crates/pg-objstore/src/{lib,plane,pgos1}.rs`, `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs`, `backend-rs/crates/pg-types/src/generated/enums.rs:5447-5636`; admin 7 routes include `/object-storage/{summary,objects,access-logs,legal-hold,maintenance}`.

### A13-5. Read the objects list — what the vault holds and on which plane

- **Where:** Admin `/system/object-storage` objects list (backed by `/object-storage/objects`), or the read-only SQL below when a read-only database check is available.
- **Do:** Open the objects list and read the totals; if the read-only check is available, run the two queries.
- **Enter:** nothing (or the read-only queries in the Proof fold).
- **See:** 608 objects, all status `ACTIVE`, all `execution_plane = LIVE`; 448 in namespace `KYB_DOCUMENTS` and 160 in `RECON_STATEMENTS`. In the separate Sandbox database `payment_gateway_sandbox`, `storage_objects` held 0 rows at check.
- **Meaning:** the vault holds business evidence (not only backups), and the control table records which execution plane each object belongs to: Live 608, Sandbox 0 at this check.
- **If not:** counts differ = concurrent testers added or reset data, or you are on the wrong database/screen; record the number and time. Never edit data to match numbers. If the objects list does not render, record the UI gap and use the read-only check.
- **Fold — How it works.** The vault has 9 namespaces: `KYB_DOCUMENTS`, `RECON_STATEMENTS`, `REGULATORY_REPORTS`, `REPORT_STUDIO_ASSETS`, `MERCHANT_STATEMENTS`, `DISPUTE_EVIDENCE`, `AML_CASE_ATTACHMENTS`, `SYSTEM_BRAND_ASSETS`, `BACKUP_ARTIFACTS`. Object statuses are `STAGING`, `QUARANTINE_PENDING_AV`, `QUARANTINE_REJECTED`, `ACTIVE`, `PURGED`. An upload starts sealed in staging, passes an antivirus (AV) scan, and becomes `ACTIVE` only when clean; infected files go to quarantine and are never served as clean evidence. Each blob lives under its plane path `/v1/planes/{plane}/blobs/*`, encrypted for that plane's KEK (key-encryption key), with plane ACLs keeping Live and Sandbox apart.
- **Fold — Proof.** Read-only SQL from the truth pack: `select status, count(*) from storage_objects group by status;` → `ACTIVE | 608`; `select execution_plane, count(*) from storage_objects group by execution_plane;` → `LIVE | 608`; namespaces live: `KYB_DOCUMENTS 448`, `RECON_STATEMENTS 160`; Sandbox DB `payment_gateway_sandbox.storage_objects` 0 at 20:01:53Z (`_testenv.md` line 122); source `areas.md` A13 control plane, `backend-rs/crates/pg-objstore/src/{lib,plane,pgos1}.rs`, `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs` (AV scan and 60 s maintenance worker), `backend-rs/crates/pg-workers/src/compliance_workers/kyb_scan.rs:1-8` (KYB document scanning).

### A13-6. Read legal holds, retention and GC state (read-only) — and what not to do

- **Where:** Admin `/system/object-storage` — summary, legal-hold, maintenance and access-log surfaces (`/object-storage/{summary,objects,access-logs,legal-hold,maintenance}`).
- **Do:** Read the legal-hold count, quarantine and scrub fields; open the access-log view if the screen shows it. Do not create or lift a hold, run maintenance/GC/purge, or upload a test file.
- **Enter:** nothing.
- **See:** legal holds `0`; no quarantine pending; scrub errors `0`; the maintenance worker runs every 60 s; the access-log surface lists vault access records from `storage_object_access_logs` (append-only — the truth pack does not pre-state a live row count, so record what the page shows). Legal hold, retention, quarantine and GC are real mechanisms, but at this check there are zero holds and zero quarantined objects to inspect.
- **Meaning:** the vault's protection machinery exists and its live counters are clean. You confirm the clean state and read the access log without manufacturing a hold, a quarantine event or a garbage-collection run.
- **If not:** if the access-log or legal-hold surface refuses or is empty, record the exact response/empty state — do not write anything to create rows. If the summary shows non-zero legal holds, quarantine or scrub errors, record them as new live state not in the truth snapshot.
- **Fold — How it works.** `storage_object_locks` holds the protections on an object, including legal hold (an order that keeps an object from deletion; lifting it needs authority and audit). Retention keeps an object until its keep time; garbage collection (GC) safely removes only expired, unlocked, unreleased objects, so a held or retained object is never collected. Quarantine is the safe isolation state for an infected or failed-scan file.
- **Fold — Proof.** Truth: legal hold `backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs` and `storage_object_locks` (`schema-snapshot.sql`); statuses/quarantine `enums.rs:5447-5636`; records `storage_objects` / `storage_object_locks` / append-only `storage_object_access_logs` (`areas.md` A13); maintenance worker `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs`; live summary: legal holds 0, no quarantine pending, scrub errors 0 (`_testenv.md` line 112); live access-log row count `NOT VERIFIED` in the truth pack. **Strain:** creating/lifting a hold, forcing GC/purge or uploading infected content is operator/database work and is not offered on this shared server.

### A13-7. Re-run the boundary — try the daemons directly from the browser

- **Where:** the browser address bar. Open `https://127.0.0.1:4095/v1/health` (object vault) and `https://127.0.0.1:4090/health` (backup daemon); no sign-in.
- **Do:** Open each address in a browser tab.
- **Enter:** nothing.
- **See:** no JSON health page: a TLS/connection failure or certificate prompt — you cannot complete mTLS because you hold no client certificate. (Both ports listen on loopback only; the UAT's TCP probe can open a TCP socket to them, but direct mTLS health is `NOT VERIFIED` from an unprivileged session; `/etc/pg/credentials` is root-only.)
- **Meaning:** reproduces the boundary: the vault and backup records you read come through the core/admin API with your staff session, not from a public daemon page; daemon health is shown indirectly by the Admin summary and overview.
- **If not:** if a browser somehow returns a JSON health answer, record it as new evidence (the truth pack does not verify one). If connection refused, that is the same boundary — confirm `/system/backups` and `/system/object-storage` still load (A13-P1/P2). Do not try to use the old state-backup PKI at `/home/salem/pg-state-backups/pg-dev/pki`: its CA does not verify the current core server cert (`openssl verify` → error 20; client certs dated Dec 13 vs core cert notBefore Dec 19), so it is not current mTLS material.
- **Fold — Proof.** `/etc/pg/credentials` is `0710 root:root`, `/etc/pg/pg-*` `0750`; no client cert/key, DB password, KEK or control token is readable by `salem` or `pguat` (`_testenv.md` §5/§7); `ss -ltn` shows `127.0.0.1:4090` and `127.0.0.1:4095` listening; UAT probe: 4/4 `TCP_MTLS` sockets reachable (4000, 4005, 4095, 4090), but direct mTLS health for core/object/backup is `NOT VERIFIED` (Blockers #2). Checked `NOT VERIFIED`: object/backup daemon running binary hashes — units started 12:44:33 EET (object) and 12:44:38 EET (backup), about two hours before the installed release binaries' 14:46:51 EET mtime.

### A13-8. Read plane isolation — and the per-plane backup strain

- **Where:** Admin `/system/object-storage` objects list (A13-5) plus, when a read-only database check is available, both databases (`payment_gateway_monolith` Live and `payment_gateway_sandbox` Sandbox); source facts in the Proof fold.
- **Do:** Compare the `execution_plane` totals from A13-5; read the vault plane facts below. Do not create boxes or objects in either plane.
- **Enter:** the read-only query on each database: `select execution_plane, count(*) from storage_objects group by execution_plane;` — Live gave `LIVE | 608`; Sandbox gave 0 rows at check (`storage_objects` 0).
- **See:** Live holds 608 objects tagged `LIVE`; Sandbox holds 0 at check; the vault daemon exposes `/v1/planes/{plane}/blobs/*`; `pgos1`/`pgos2` sealed blobs use a per-plane KEK and plane ACL (`pg-objstore/src/plane.rs`); the summary shows `KEK version 1`; KEK keyrings sit in root-only credential storage (`/etc/pg/credentials/*`) and are never shown to a tester or the UAT.
- **Meaning:** one vault daemon serves the deployment, but files are separated per execution plane by path, per-plane KEK and plane ACL, and each `storage_objects` row records its plane. This is the C-42 Live/Sandbox separation applied to files.
- **If not:** if Sandbox holds objects because another tester seeded Sandbox evidence, record the count — isolation is shown by the plane column plus the per-plane path/KEK source, not by a zero count. If a row shows a plane you did not expect, record its details; never edit.
- **Fold — How it works.** Each execution plane has its own vault path prefix (`/v1/planes/{plane}/blobs/*`) and its own KEK (key-encryption key) that wraps file encryption keys; the KEK is required to decrypt vault objects and backups. `pgos1`/`pgos2` are the sealed blob formats; "KEK version 1" is the active key generation. Escrow is a separately sealed key copy stored with a backup so restores/drills can decrypt. In production, vault selection is fail-closed: a missing vault or KEK blocks writes instead of falling back to local disk.
- **Fold — Proof and Strain.** Truth: `/v1/planes/{plane}/blobs/*`, per-plane KEK, plane ACL, fail-closed selection (`areas.md` A13; `backend-rs/crates/pg-objstore/src/{plane,pgos1}.rs`), KeK definition (`terms.md`; `pg-objstore/src/plane.rs`, `pg-crypto/src/*`), storage plane separation (`areas.md` A12: separate object vault plane paths and KEKs), `storage_objects` 608 all LIVE / Sandbox 0 (`_testenv.md` line 112, line 122); backend storage module `pg-gov-exec/src/storage.rs` covers storage approvals. **Strain / `NOT VERIFIED`:** a live per-plane vault backup-and-restore drill (for example backing up Sandbox vault objects under the Sandbox KEK and restoring/decrypting them) is not recorded in the truth pack, and a tester cannot safely create vault objects or run backups on this shared server. Treat per-plane backup as source-level isolation plus read-only plane totals here — not as an exercised drill. Also `NOT VERIFIED` on this deployment: any two-host/external DR restore, and remote S3/Google Drive deployment-state backup restore (the deployment state backup is a passphrase-sealed `.tar.zst.age` bundle with optional Google Drive mirror and restore drill, but it was not exercised in this pass).

## The verdict — Three Stories (choose before re-reading)

- **Where:** this UAT screen, right under A13-8; no sign-in.
- **Do:** Select the one story that fits every record you opened, then press **Show what the records say**.
- **Enter:** choose one of:
  - **A.** "All backups are failing — the backup system is broken."
  - **B.** "The backup daemon, the full/WAL path and the object vault are healthy; the scheduled delta failed for one named reason (PostgreSQL `summarize_wal` is off), and `healthy: true` describes the engine, targets and WAL stream, not the success of every scheduled job."
  - **C.** "The object vault is empty or broken, so backups have nothing to copy."
- **See:** after you choose, each story is compared with the records you opened:
  - A is contradicted by A13-2 and A13-3: full backups and restore drills show **PASSED** (2026-12-20 12:47Z), WAL archive lag is `0` and WAL streaming 0 MiB behind, targets are healthy; only the scheduled delta row failed.
  - **B fits every record:** overview `configured: true`, `daemonReachable: true`, `healthy: true`, engine `pg-native`, targets healthy, WAL lag 0; the delta row says **FAILED** with `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`; the vault summary is health ok, `REMOTE_MTLS`, 608 ACTIVE, 608 locks, 0 quarantine, 0 scrub errors, legal holds 0.
  - C is contradicted by A13-4 and A13-5: 608 `ACTIVE` objects with 608 active locks, 448 `KYB_DOCUMENTS` + 160 `RECON_STATEMENTS`, 0 scrub errors, 0 quarantine — and the delta failure message names a PostgreSQL setting (`summarize_wal`), not an empty or unreachable vault.
  Your choice is kept beside the slip so you can compare it after the re-run; the screen does not award points.
- **Meaning:** naming a cause turns "one of them is lying" into a claim the records can check. Both records are true; reading the job's own result line supplies the reason the health flag does not.
- **If not:** if none fits, re-open A13-1, A13-2 and A13-4; you have not yet read the overview, the delta row and the vault summary together.

## Re-run to prove it — and where the idea honestly strains

### Re-run (read-only, repeatable)

- **Where:** Admin portal `/system/backups` and `/system/object-storage` (signed in as `dev-admin@payment-gateway.local`), plus the two daemon addresses from A13-7 and the read-only queries from A13-5/A13-8.
- **Do:** Refresh or reopen both screens; read the newest delta run's result and message, the full/drill results, and the vault summary again; retry the direct daemon addresses if you want the refusal again.
- **Enter:** nothing.
- **See:** the failed delta row still shows **FAILED** with the exact `summarize_wal` message (unless an operator fixed the setting and a newer delta passed — record that change if you see it); full backups/drills still show **PASSED**; vault still shows 608 ACTIVE / 0 scrub errors / 0 legal holds / no quarantine pending (counts can move with testers); direct daemons still refuse a browser connection.
- **Meaning:** the records agree with the cause you chose. The "re-run" here is repeating the evidence reads, because the scheduled job itself is scheduler/operator work.
- **If not:** if the delta row disappeared from view, newer runs may have replaced it — read the newest delta row and its message. If one screen fails, record which and use the other screen plus the read-only queries.

### Strain — what you cannot safely reproduce on this test server (use the record, not a fake re-run)

- **Toggling PostgreSQL `summarize_wal`** (a superuser / `ALTER SYSTEM` setting) to make delta pass, or changing it back to see it fail: operator-only, not offered. The failed run message is the proof. Why the setting is off again after an earlier manual `postgresql.auto.conf` fix is `NOT VERIFIED` — `audit.md` records the question (persisted but lost/not active?); do not guess the cause.
- **Triggering a real backup, delta, drill or policy change:** admin `/system/backups/{trigger,policy,drill}` routes exist, but running them on this shared server is operator-only and not offered. Use the recorded full/drill rows and WAL fields.
- **Creating or lifting a legal hold, forcing GC/purge, or uploading infected content to watch quarantine:** operator/database actions, not offered. Use the clean summary counters (0 holds, 0 quarantine, 0 scrub errors) and the source proof.
- **Direct mTLS health of `:4090` and `:4095`:** no client certificate is reachable from an unprivileged session; the old backup PKI fails CA verification. Use the Admin overview/summary (200) plus TCP socket reachability; mark direct mTLS health `NOT VERIFIED`.
- **Two-host/external DR restore, remote S3/Google Drive state-backup restore, and a live per-plane vault backup/restore drill:** `NOT VERIFIED` on this deployment (C-63 limit); do not pretend to run them.
- **Running daemon binary hashes:** `NOT VERIFIED` — the object and backup daemon processes started at 12:44 EET, before the installed release binaries' 14:46 EET mtime; an operator restart and hash check is the real verification.
- **Full browser click-through of every Admin route:** `NOT VERIFIED` in Phase 0 (HTTP/API/DB checks and page loads only). If a screen is blank or errors while its API returns 200, record the UI gap; do not declare the daemon down from a UI error alone.

### A13 — what you proved

A strip at the bottom summarises the repaired sentence:

> `healthy: true` is true: the `pg-native` backup daemon, its targets and the WAL stream are healthy, and the last full backup and restore drill **PASSED** (2026-12-20 12:47Z). The scheduled delta separately **FAILED** (2026-12-22T07:33:19Z) with its own explicit cause: PostgreSQL `summarize_wal` is off on the `postgres_core` cluster, which delta backups require. The object vault is healthy on `REMOTE_MTLS`, `KEK version 1`, with 608 ACTIVE sealed objects (448 `KYB_DOCUMENTS`, 160 `RECON_STATEMENTS`; all LIVE, Sandbox 0 at check), 608 active locks, 0 quarantine, 0 legal holds and 0 scrub errors. Neither record is lying; the job's own result line gives the reason the dashboard's health flag does not.

## Blocked and failure wording for A13 (each with cause and fix)

- **Scheduled delta fails with `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`.** Cause: PostgreSQL `summarize_wal` is off; `pg-native` delta backups require it (`backend-rs/crates/pg-deploy-plan/src/storage/postgres.rs`); `audit.md` notes `postgresql.auto.conf` persisted from an earlier manual fix but the setting is off again/not active (the truth pack records the question, not the cause). Fix: an operator enables `summarize_wal` for the cluster (superuser / `ALTER SYSTEM`, not a tester action). Until fixed, scheduled delta runs fail; full backups and the WAL stream continue.
- **"Dashboard says healthy, but the delta failed" is not a contradiction.** The overview reports engine/daemon health, WAL streaming and targets, not each job's success. Do not restart or "repair" a healthy daemon; read the run's own message. If the screen hides the run list or disagrees with the overview API, record the UI gap — full browser click-through was not verified in Phase 0.
- **Direct mTLS health of the vault/backup daemons is `NOT VERIFIED`.** Unprivileged `salem`/`pguat` have no client certificate (`/etc/pg/credentials` is root-only), and the older backup PKI at `/home/salem/pg-state-backups/pg-dev/pki` fails CA verification (`openssl verify` error 20; client certs Dec 13 vs core cert notBefore Dec 19) — do not use it as mTLS material. Indirect evidence: Admin summary/overview return 200 healthy; the UAT TCP probe reaches sockets 4095 and 4090.
- **Object/backup daemon running binary hashes are `NOT VERIFIED`.** Both units started at 12:44 EET, about two hours before the installed release binaries' 14:46 EET mtime; the running process could be from an earlier build until an operator restarts it. Do not report a version confirmation from uptime alone.
- **No A13 Data Lab action exists today, and all 27 deployed old actions fail live.** Causes: the deployed UAT bundle has no repo/cargo and `ProtectHome=true`, no server-side DB URL/admin token/Fake Rails control token, stale front URLs `localhost:5101–5104`, missing `scripts/prepare-databases.sh`, and request shapes drifted; dry-run returns success without doing anything. Old logs also leaked a one-time test token, so redaction is required. Fix (Phase 4): server-side read-only actions; today the by-hand read-only path above is the working path.
- **Two-host/external DR restore, remote S3/Google Drive state-backup restore, and live per-plane vault backup/restore drills are `NOT VERIFIED`.** These are documented test-server limits (C-63); there is no safe tester re-run. Do not mark them as passed or failed from this screen.
- **Counts are point-in-time.** 608 LIVE objects (448 KYB + 160 reconciliation), 608 active locks, legal holds 0, Sandbox `storage_objects` 0 at the check; concurrent testers can add evidence or change counters, and the scheduler adds new backup runs. Record only what you opened and re-read before judging.
- **The `2026-12-22T07:33:19Z` delta row may scroll away** as newer runs appear. Always read the newest scheduled delta row and its message; if it has become `PASSED`, record the change rather than quoting the old snapshot.

## Coverage — A13 capability IDs (for the builder)

| Capability ID | Capability | Where this script covers it |
|---|---|---|
| **C-44** | Object storage vault: mTLS, pgos1/pgos2, per-plane KEK, namespaces, locks/retention/legal hold/AV quarantine/GC | Reading Key; A13-4 (vault summary, KEK v1, 608 ACTIVE), A13-5 (objects, namespaces, plane column), A13-6 (legal holds, retention, GC, quarantine, access logs), A13-7 (mTLS boundary), A13-8 (per-plane paths/KEKs/plane ACL); Proof folds cite `object-storage-daemon-rs/src/main.rs:719-936`, `pg-objstore/src/{lib,plane,pgos1}.rs`, `platform_workers/object_storage.rs`, `enums.rs:5447-5636` |
| **C-45** | Backup daemon pg-native: full/delta/WAL, PGBKv3, catalog, policy, drills, object-storage manifest/drill decryption | Reading Key; A13-1 (overview, engine, targets, WAL lag), A13-2 (catalog runs, failed delta message), A13-3 (full backup + restore drill PASSED, manifest/escrow/restore-objects/drill decryption, PGBKv3); Proof folds cite `backup-daemon-rs/src/{main,crypto,server,catalog,drill,wal_archive,object_storage}.rs`, `wal-fetch/src/*`; policy route noted and marked `NOT VERIFIED` live contents; two-host/external and per-plane drills marked Strain |
| **C-61** | Failure path: backup/drill failure (`summarize_wal=off` etc.) raises case; restore drill checks ledger/audit/object parity | A13-2 (failed delta message), A13-3 (drill parity, `BACKUP_FAILED` case type + monitor backup check, no live case assumed), Three Stories (A killed by passed full/drills), Blocked wording, Proof folds cite `backup-daemon-rs/src/{drill,engine/pg_native}.rs`, `pg-workers/src/backup_monitor`, `pg-workers/src/monitor.rs:1-8`, `monitor_checks.rs` |
| **C-63** (A13 part) | Honest documented limits: external official/2-host labs not verified | A13-8 Proof and Strain; Re-run Strain; Blocked wording (two-host/external DR, remote S3/Google Drive state-backup restore, direct mTLS health and daemon binary hashes `NOT VERIFIED`). Other C-63 limits (XLSX parser, server PDF 501, provisional regulatory schemas, Sandbox dispute notes-only) belong to A07/A10/A12 |

*Supporting cross-links (not primary A13 coverage):* C-51 (`pgos1`/KEK in Vault v2), C-09 (448 `KYB_DOCUMENTS`), C-27 (160 `RECON_STATEMENTS`), C-40 (platform monitor backup check), C-38 (operator case type `BACKUP_FAILED`), C-42 (Live/Sandbox plane separation reflected in vault paths/KEKs and `storage_objects.execution_plane`). *Data Lab:* no A13 action exists in today's 27-action catalog and none is documented/planned in the truth pack (Way 2); by-hand read-only preparation is the working path.
