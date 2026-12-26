# Area A13 — Object storage, backup & disaster recovery (Seat Stencil)

*Opened from Home drawer 13 or by direct link `#area-a13`. Four back-room stencil cards hang above one shared paper record; only one card lies on the tray at a time.*

**How the frame works on this card.** This UAT *(user acceptance test — this guided walkthrough)* never acts for you. Every screen is one seat's **Seat Stencil** laid over the same record: **Seat strip** (who you are, which app, signed in as whom, where in the handover), **Through your holes** (the real screen values and the six-fact action block), **Solid plate** ("From this desk you cannot see ___ because ___") and **Hatch slip** (what crossed to the next desk, and the **Change desk** control). Two folds sit closed under the surface: **How it works** (mechanism and one worked number) and **Proof** (endpoint, response field, database row, source reference). No required step is inside a fold.

**How terms look.** A short gloss in *(italics in brackets)* right after a word is the meaning shown automatically the first time that word appears. This area can be opened cold, so every word needed here is glossed here or at its first use.

**How labels are handled.** The admin paths, API values, status names, error text and counts in this card are traced to the truth pack (Rust source or live admin responses on the test server at the 2026-12-22 snapshot). The truth pack did **not** capture the exact on-screen field labels of the `/system/object-storage` and `/system/backups` pages; this script therefore uses the direct routes and the visible values, never a guessed button label. Phase 3/4 must capture the real browser labels. Where a live count can change as the test server runs, read the current number; the snapshot number is shown for recognition only.

---

## The shared record on the tray

**Tray picture in words.** A wooden tray sits in a back room with four desks walled off from each other. On the tray lies one paper slip: the control record of one **KYB document** *(evidence uploaded to prove business identity)* — a **KYB** *(knowing the business before approving a merchant)* file. Behind the slip sits its **sealed blob** *(the encrypted file bytes kept in the vault)*. A hatch at the first desk is marked "Uploader"; a hatch at the last desk is marked "Restore drill report". Nothing else is on the tray.

**What the paper slip carries.** One **storage object** *(one encrypted file's control record)* — a live snapshot row from `storage_objects` on the **Live plane** *(real-product plane holding real test data)*:

- namespace `KYB_DOCUMENTS` *(a namespace is one labelled area for a kind of file)*; the vault defines nine: `KYB_DOCUMENTS`, `RECON_STATEMENTS` *(uploaded bank-statement files for reconciliation — comparing our records with a bank statement)*, `REGULATORY_REPORTS`, `REPORT_STUDIO_ASSETS`, `MERCHANT_STATEMENTS`, `DISPUTE_EVIDENCE`, `AML_CASE_ATTACHMENTS`, `SYSTEM_BRAND_ASSETS`, `BACKUP_ARTIFACTS`;
- status `ACTIVE` *(stored and valid)* — the five vault status names are `STAGING` *(not yet active)*, `QUARANTINE_PENDING_AV` *(waiting for the antivirus scan)*, `QUARANTINE_REJECTED` *(refused; never served as clean evidence)*, `ACTIVE`, `PURGED` *(removed)*;
- `execution_plane = LIVE`;
- one active row in `storage_object_locks` *(lock records that hold an object against removal)*;
- no **legal hold** *(order that keeps an object from deletion)*; no **quarantine** *(safe isolation of a suspicious file)*; retention fields *(how long an object must be kept)*;
- access entries in `storage_object_access_logs` *(the append-only access log — rows can be added, never edited or deleted)*.

**Live snapshot on the test server (2026-12-22 ~20:01Z).** The vault reports mode `REMOTE_MTLS` *(the vault is reached only over two-way TLS)*, `health.ok = true`, **KEK v1** *(KEK: encryption key that wraps file encryption keys; `v1` is its version)*, **608 ACTIVE objects**, **608 active locks**, **0 legal holds**, **0 scrub errors** *(errors reported by the vault's stored-object check)* and **no quarantine pending**. The 608 objects are all `execution_plane = LIVE` and all `ACTIVE`: **448 `KYB_DOCUMENTS`** and **160 `RECON_STATEMENTS`**. The Sandbox plane's separate database `payment_gateway_sandbox` has **0 storage objects** at snapshot.

**Back copy and restore proof on the tray (same snapshot).** One **backup** *(saved copy of database and files that can be restored)* desk reports engine `pg-native`, `configured = true`, `daemonReachable = true`, `healthy = true`, targets healthy, **WAL archive lag 0** and **WAL streaming 0 MiB behind** (WAL: write-ahead log of database changes; `wal-fetch` is the restore helper listed in the release binaries). Last full backups and **restore drills** *(practice restore that proves backup is usable)* are `PASSED` at **2026-12-20 12:47Z**. The latest scheduled delta backup failed at **2026-12-22T07:33:19Z** with `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")` (**summarize_wal**: PostgreSQL switch needed for fast delta backups).

**Strain on this tray: HIGH.** The vault keeper, backup daemon, backup monitor and restore drill are machine-to-machine back-room roles, not a shop counter. The desk is (a) the staff admin window that reads the control plane and (b) the machine's stated trust boundary. The solid plates therefore answer "who is trusted with this and who is not"; the only human handovers are the Uploader handing bytes to the vault and the drill report handed back to the operator. Details stay in folds; the required actions and checks stay on the surface.

**The four seats, one at a time:** **Vault keeper** (storage desk, Step 1) → **Plane boundary** (the same vault keeper's other-plane card, Step 2) → **Backup operator** (backup desk, Step 3) → **Backup monitor & Database operator** (the failed-delta desk, Step 4) → **Restore drill** (recovery proof desk, Step 5) → **Two-host & external DR desk** (honest limits card, Step 6). No desk sees another seat's stencil.

---

## Before you start — two ways to get ready

**You need nothing new.** No object, backup or fault has to be created for this walk: the shared Live record, the healthy vault/backup summaries, the last `PASSED` full backup and drill (2026-12-20 12:47Z), and the real failed scheduled delta (`summarize_wal` off, 2026-12-22T07:33:19Z) already exist on the test server *(non-production machine for all UAT actions)*.

**You need one account:** the **Admin portal** *(the staff web app for operating the gateway)* at `http://127.0.0.1:8080/`, signed in by hand as `dev-admin@payment-gateway.local` (the COMPLIANCE test account carrying wildcard admin authorities; MFA off on this test server). The password is handed over privately; never write it in a file, chat or screenshot. The vault daemon and backup daemon are mTLS *(two-way certificate proof between internal services)* services on loopback ports 4095 and 4090; a browser cannot open them, so every tester action uses the Admin portal pages or read-only server checks.

**Snapshot note.** Counts are point-in-time (2026-12-22 ~20:01Z); other test runs may add objects or change run history. The checks below read the live values from the server and display them.

### Way 1 — By hand (opens first)

**Action A13-P1 — Sign in by hand and confirm the shared record exists.**
- **Where:** Admin portal `http://127.0.0.1:8080/system/object-storage`, signed in by hand as `dev-admin@payment-gateway.local`; direct admin data path `http://127.0.0.1:8080/api/v1/admin/object-storage/summary` (checked live: HTTP 200 with `health.ok = true`, `mode REMOTE_MTLS`, latency 3.79 ms, 608 ACTIVE objects). The truth pack lists the UI route `/system/object-storage` but does not record the exact menu label — use the direct link.
- **Do:** sign in by hand; open the direct link; read the summary values and the objects list.
- **Enter:** nothing.
- **See:** summary: `mode REMOTE_MTLS`, `health.ok = true`, `KEK v1`, 608 ACTIVE objects, 608 active locks, 0 legal holds, 0 scrub errors, no quarantine pending (snapshot). Objects list: 448 `KYB_DOCUMENTS` and 160 `RECON_STATEMENTS`, all `execution_plane = LIVE` and `ACTIVE` (snapshot); the other seven namespaces are listed in the vault schema (the snapshot counts only these two). (Exact page labels and a live row id are not recorded in the truth pack; read the values the page shows.)
- **Meaning:** you are on the real test-server vault summary and the shared Live record exists; every later step re-masks this same record through another seat.
- **If not:** login redirect → sign in by hand with `dev-admin@payment-gateway.local`; 403/404 → missing storage/backup authority or wrong path — use the direct links above; empty objects list → clear filters or confirm you are reading the Live control plane; counts differ from the snapshot → display the current numbers (the server is live). A certificate error at `https://127.0.0.1:4095/v1/health` is expected: that is the mTLS vault on loopback, not a browser page — it is neither a pass nor a product failure.

### Way 2 — Data Lab (quick) — one click away; hidden while "By hand" is shown

**Not available for A13 — no Data Lab action is documented in the truth pack.** **Data Lab** *(quick preparation actions on the test server)* currently has 27 actions in categories (sandbox seeding, verification gates, sandbox API, Fake Rails faults, scoped PostgreSQL resets), and none is documented for object storage, backup, WAL, legal hold or restore drills; the deployed Data Lab's live actions also fail today (0/27 work with catalog defaults because the service has no server-side credentials or repo tooling — `_testenv.md` §5, `audit.md` §2.2). This script names no invented Data Lab action. Use **By hand**. (A read-only verification action could be added in Phase 4, but it is not documented and is NOT VERIFIED today.) The behaviour under study — vault reads, backup overview reads, drill proof — is always performed by you at the desks.

**If the failed delta is already cured when you test:** this walk needs no data preparation and no fault creation. If an operator has already set `summarize_wal = on` and a later delta passed, do not re-create the failure from the UAT or turn PostgreSQL off; record the live passing run plus any retained failed run and mark Step 4's fault card **NOT APPLICABLE (cured)**. The truth pack documents no by-hand product screen that creates this fault, and no Data Lab action does; do not invent one.

### Same "You are ready when" check (both ways)

Two read-only server checks, read from the Admin API summaries (never from a direct mTLS call; direct mTLS health is NOT VERIFIED — Step 6):

1. **The vault desk answers:** `GET /api/v1/admin/object-storage/summary` shows `health.ok = true`, `mode REMOTE_MTLS`, a KEK version (`KEK v1` in the snapshot), at least one `ACTIVE` object on `execution_plane = LIVE`, active locks > 0, legal holds 0, scrub errors 0, no quarantine pending. The objects surface shows `KYB_DOCUMENTS` rows (snapshot 448 of 608 total; 160 `RECON_STATEMENTS`).
2. **The backup desk answers:** `GET /api/v1/admin/system/backups/overview` shows `configured = true`, `daemonReachable = true`, `healthy = true`, engine `pg-native`, targets healthy, WAL archive lag 0, WAL streaming 0 MiB behind; and the runs/drill history includes at least one `PASSED` full backup and `PASSED` restore drill (snapshot 2026-12-20 12:47Z).

**Pass wording:** "You are ready: the vault is healthy at `REMOTE_MTLS`, KEK v1, with live locked objects; the backup desk is healthy on `pg-native` with WAL lag 0 and a passed restore drill." **Fail wording** names which half is missing and links to A13-P1 (or the missing credential fix). Running either way again is read-only and repeats cleanly; nothing has a unique name to reuse. If the database was reset and the seeded evidence is gone, neither UAT nor Data Lab recreates it from this truth pack — record **BLOCKED** and do not fake the counts.

---

## Walked route — six back-room handovers

Seat bar: `A13 · Step 1 · Vault keeper` → `Step 2 · Plane boundary` → `Step 3 · Backup operator` → `Step 4 · Backup monitor & Database operator` → `Step 5 · Restore drill` → `Step 6 · Two-host & external DR desk`.

---

### Step 1 — The vault keeper sees the record and its walls (Desk: Vault keeper)

**Seat strip.** You are the **Vault keeper** at the back-room storage desk (machine-to-machine role, strain HIGH — the desk is the staff admin storage page reading the control plane). You hold the **Admin portal** at `http://127.0.0.1:8080/system/object-storage`, signed in by hand as `dev-admin@payment-gateway.local`. The Uploader (shop or reviewer) handed bytes to the vault; your next handover is the Backup operator. You see the vault summary, the storage object control rows, locks, the access log, and legal-hold/maintenance views; you do **not** see raw blob bytes or KEK key material.

**Through your holes.**

**Action A13-1a — Read the vault summary and one shared storage object.**
- **Where:** Admin portal `http://127.0.0.1:8080/system/object-storage`, signed in by hand as `dev-admin@payment-gateway.local`; direct admin data path `http://127.0.0.1:8080/api/v1/admin/object-storage/summary` (checked live 200). The admin surfaces named in the truth pack are `/object-storage/{summary,objects,access-logs,legal-hold,maintenance}` (the truth pack counts 7 admin object-storage routes in total); UI route `/system/object-storage`.
- **Do:** open the direct link; read the summary values; open the objects list and pick one row in namespace `KYB_DOCUMENTS`.
- **Enter:** nothing.
- **See:** summary: `mode REMOTE_MTLS`, `health.ok = true`, `KEK v1`, 608 ACTIVE objects, 608 active locks, 0 legal holds, 0 scrub errors, no quarantine pending (snapshot 2026-12-22; live values may change). Objects list: 448 `KYB_DOCUMENTS` and 160 `RECON_STATEMENTS`, all `execution_plane = LIVE`, all `ACTIVE` at snapshot. Read your chosen row's namespace, status, plane, size/hash and retention fields; the truth pack does not record a live row UUID or exact on-page column labels — read what the page shows and do not invent a value.
- **Meaning:** one encrypted file's control record exists in the Live vault, locked and active; the storage desk can account for it without holding its key or its raw bytes.
- **If not:** login redirect → sign in by hand; 403/404 → missing storage read authority or wrong path — use `dev-admin@payment-gateway.local` and the direct links. Empty objects list → clear filters or you are looking at the wrong section; if the page shows a server error, record it instead of filling the gap. Exact labels differ from functional wording here → record the real label as a content finding (the truth pack did not capture them); do not guess a button name.

**Action A13-1b — Read the append-only access log and the legal-hold/quarantine state.**
- **Where:** same Admin portal `/system/object-storage`; documented admin surfaces `/object-storage/access-logs`, `/object-storage/legal-hold`, `/object-storage/maintenance` (core route policy lists these 7 routes; exact page section labels are NOT VERIFIED in the truth pack).
- **Do:** open the access-log view and read recorded entries; open the legal-hold view and read its count; read the maintenance/quarantine status. Do **not** press any maintenance, purge or hold control — this walk changes nothing here.
- **Enter:** nothing.
- **See:** access entries are rows of the append-only `storage_object_access_logs` table (rows can be added, never edited or deleted); legal-hold view shows 0 holds at snapshot; quarantine summary shows no quarantine pending and scrub errors 0; active locks 608 at snapshot (one per ACTIVE object). **Retention** *(how long an object must be kept)* and locks hold objects against removal; **GC** *(garbage collection: removing objects that are no longer kept)* must respect them; lifting a **legal hold** needs the proper authority and leaves an audit record (`terms.md`); the vault maintenance worker runs every 60 s; **AV** *(antivirus)* quarantine isolates a file whose scan found infection or failed so it is never served as clean evidence. Status names are listed in "The shared record on the tray".
- **Meaning:** the vault keeps a permanent access trail and protective locks/holds against deletion; nothing suspicious is silently served as clean and nothing protected is silently deleted.
- **If not:** 404 on one documented sub-path → page/section naming differs from the truth pack; use the documented admin path read-only and record the mismatch; do not press maintenance to make a value move. A blank access-log view → the section still must load; the truth pack records no live access-log row count (NOT VERIFIED count), so read what is shown and do not invent a number. A server error is a real failure to record.

**Server check (read-only):**
- **PASS** when `/api/v1/admin/object-storage/summary` returns `health.ok = true`, `mode REMOTE_MTLS`, a KEK version (`KEK v1` in snapshot), live ACTIVE objects > 0, active locks > 0, legal holds 0, scrub errors 0, no quarantine pending; and the objects surface lists rows for the Live plane (snapshot: 608 total, 448 `KYB_DOCUMENTS`, 160 `RECON_STATEMENTS`).
- **NOT YET:** only while the page/response is still loading; refresh once.
- **FAIL:** health is not ok, or the objects list is empty while the summary counts ACTIVE objects > 0, or quarantine pending / scrub errors are non-zero — record the observed numbers and the cause shown.
- **BLOCKED:** if the read-only check cannot get an admin session credential from the UAT service (the current deployed UAT unit has no credentials: `_testenv.md` §5), the card says **BLOCKED — missing read-only service credential** and names the Phase 4 fix; it never shows a fake pass. This check uses the admin summary; it does not claim direct mTLS `/v1/health` (see Step 6).

**Solid plate.** "From this desk you see the control record, its lock, its status and its access log — not the raw sealed blob and not the KEK material. **Why:** the vault daemon is mTLS loopback-only on port 4095, and KEK keyrings live in root-only operator credentials (`/etc/pg/credentials`), so a portal or browser session never touches file bytes or keys. A caller from the other plane cannot fetch this Live object either: blob routes are plane-scoped (`/v1/planes/{plane}/blobs/*`), each plane has its own KEK and plane ACL. Buyers and shops never see vault paths, keys or another merchant's objects at all; they hand bytes to their own app and get back only their own evidence."

**How it works fold.** The vault has two layers. The **object-storage daemon** (`object-storage-daemon-rs`, mTLS on 4095) stores blobs sealed in the `pgos1`/`pgos2` sealed-blob formats and exposes `/v1/health`, `/v1/blobs/*`, `/v1/planes/{plane}/blobs/*`, `/v1/trash/*`, `/v1/purge-trash`, `/v1/list/*`. The core **control plane** keeps `storage_objects`, `storage_object_locks` and the append-only `storage_object_access_logs`, with nine namespaces, the five statuses, AV quarantine state, retention and legal hold. The `ObjectStorageMaintenanceWorker` runs every 60 s for vault upkeep (quarantine/GC/scrub/trash per the source listed in the truth pack; the truth pack does not record every action of the worker). Why it exists: evidence files (KYB documents, reconciliation statements, dispute evidence, AML attachments, and the other namespaces) must stay private per owner and per plane, and deletion must not erase something under a legal hold or lock. One worked number: **608 ACTIVE objects and 608 active locks** at the snapshot — one lock for each object — with **0 legal holds**, **0 scrub errors**, and no quarantine pending.

**Proof fold.** `GET /api/v1/admin/object-storage/summary` → HTTP 200, `health.ok = true`, `mode REMOTE_MTLS`, latency 3.79 ms, KEK v1, 608 ACTIVE objects (`_testenv.md` §1; `areas.md` A13). Live control rows: `storage_objects` 608, all `execution_plane = LIVE`, all `status = ACTIVE`: `KYB_DOCUMENTS` 448, `RECON_STATEMENTS` 160; 608 active locks, 0 legal holds, 0 scrub errors, no quarantine pending (`_testenv.md` §4). Source: vault daemon routes `backend-rs/bins/object-storage-daemon-rs/src/main.rs:719-936`; sealing/plane code `backend-rs/crates/pg-objstore/src/{lib,plane,pgos1}.rs`; control plane and maintenance `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs`; status enums `backend-rs/crates/pg-types/src/generated/enums.rs:5447-5636`; admin paths `routes-policy` (`object-storage` 7 routes) and UI `admin-front/src/router/index.ts`. Direct `https://127.0.0.1:4095/v1/health` is mTLS loopback and was **NOT VERIFIED** from the Phase 0 unprivileged session (no client certificate; `_testenv.md` §2/§7, `audit.md` §4) — the healthy vault is proven here only through the admin summary.

**Hatch slip.** From the Uploader's desk: bytes become a sealed blob plus this control row; the Uploader never receives a vault path or key. To the next desk: only the vault's status and the object-storage manifest/escrow used by backup — no raw key material crosses. Next desk: **Plane boundary**, to try the other plane's stencil on the same record.

**Action A13-change-1 — Change desk: Vault keeper → Plane boundary.**
- **Where:** UAT A13 step bar, button **Change desk: Plane boundary**.
- **Do:** press it.
- **Enter:** nothing.
- **See:** the same paper record stays on the tray; the vault keeper card is replaced by the other-plane boundary card showing the Live/Sandbox wall; position moves to Step 2.
- **Meaning:** you leave the Live storage desk for the card that tests whether the other plane can see the same object.
- **If not:** press once; if it does not change, open `#area-a13/step-2` directly.

---

### Step 2 — The other plane tries the same record (Desk: Plane boundary, vault keeper's second card)

**Seat strip.** You are at the **Plane boundary** card of the **Vault keeper** (back-room machine seat, strain HIGH). One stencil is for the **Live plane**; the other is for the **Sandbox plane** *(separate copy of the gateway for safe practice)*. You hold the Live object-storage page and the UAT read-only check "The other plane"; you cannot open a Sandbox blob with Live keys or list Live objects through the Sandbox stencil.

**Through your holes.**

**Action A13-2 — Compare the two planes' vaults for this record.**
- **Where:** Admin portal `http://127.0.0.1:8080/system/object-storage` (Live rows) and the UAT read-only check **The other plane** on `#area-a13/step-2`; if you have read-only database access, the query in Proof is the by-hand equivalent.
- **Do:** on the Live objects list read one storage object's plane value; then read the UAT read-only check result for the Sandbox plane's separate database `payment_gateway_sandbox` and for the Live counts.
- **Enter:** nothing.
- **See:** the Live row shows `execution_plane = LIVE` and all snapshot rows are `LIVE` (608 ACTIVE: 448 `KYB_DOCUMENTS`, 160 `RECON_STATEMENTS`). The read-only check on the Sandbox database shows `storage_objects = 0` at the snapshot; Sandbox runs its own core process (port 4005), its own database `payment_gateway_sandbox`, its own vault plane paths and KEKs, and the plane fence value `system_execution_plane = SANDBOX`. The vault daemon's blob routes are plane-scoped (`/v1/planes/{plane}/blobs/*`), with a plane ACL and per-plane KEKs; the backup side handles the object-storage manifest/escrow and `restore-objects` with drill decryption (C-45). No separate Sandbox backup or restore-drill result is recorded in the truth pack — that detail is NOT VERIFIED.
- **Meaning:** the same paper record does not exist in the practice plane's vault. Live evidence and Sandbox files sit behind different databases, different vault paths and different keys, so practice can never read or be mistaken for Live evidence.
- **If not:** if the read-only check shows **BLOCKED — no read-only Sandbox credential delivered**, do **not** mark it passed; the Live plane field and the source design lines are still readable, and the Sandbox zero count is then **NOT VERIFIED** live (fix in Phase 4: deliver a read-only Sandbox database connection to the UAT service; today its unit has no database URL). If a Live-plane object appears in the Sandbox control table, that is a P1 plane-isolation defect — record the id/plane and stop. If Sandbox now holds its own objects from concurrent use, display the current counts; the check fails only on a Live row appearing on the Sandbox side (or a Live blob reachable with the other plane's key), never on legitimate Sandbox activity.

**Server check (read-only):**
- **PASS** when all Live object rows carry `execution_plane = LIVE` and the Sandbox plane's separate `payment_gateway_sandbox.storage_objects` contains no `LIVE`-plane rows (snapshot: 0 rows total); the check displays the current counts.
- **BLOCKED** with the missing-credential cause if the UAT service cannot reach the Sandbox database read-only; do not fake the zero.
- **FAIL** if a `LIVE`-plane object is found in the Sandbox vault control table, or the vault serves a blob across planes.
- The check reads control tables; it does not make a direct mTLS call to the vault (direct mTLS health is NOT VERIFIED — Step 6).

**Solid plate.** "The Sandbox plane cannot see this Live evidence record, and a Live screen cannot see Sandbox objects: each plane has its own core/database, its own vault path (`/v1/planes/{plane}/blobs/*`), its own KEK and a plane ACL; the vault and its keys are per plane, and the backup daemon's object-storage manifest/escrow and `restore-objects` restore objects with drill decryption (the truth pack records no separate per-plane backup run or Sandbox drill — NOT VERIFIED). **Why:** experiment files and real evidence must never mix, and the key that seals one plane must not decrypt the other. The Live vault snapshot shows 608 ACTIVE objects; the Sandbox side shows 0 at snapshot."

**How it works fold.** Sealing happens per plane: blobs are stored as `pgos1`/`pgos2` sealed blobs under a plane path and wrapped by a per-plane KEK; the vault checks the plane ACL on each plane-scoped route, and production selection fails closed (no silent local-disk fallback in production — `areas.md` A13/C-44 source notes). On the backup side, the daemon keeps the object-storage manifest (what the vault holds) and escrow, and exposes `restore-objects`; the restore drill exercises drill decryption on restored objects (C-45). Why each plane needs its own key: a shared key would let a Sandbox operator decrypt Live evidence, and a missing key would make one plane's restore silently overwrite the other. One worked number: **608** Live ACTIVE objects vs **0** Sandbox storage objects at the snapshot; the Sandbox vault has its own empty start and its own KEK path.

**Proof fold.** Live `storage_objects`: 608 rows, all `execution_plane = LIVE`, `status = ACTIVE`; Sandbox `payment_gateway_sandbox.storage_objects`: 0 at snapshot (`_testenv.md` §4). Source: plane sealing/KEK/ACL `backend-rs/crates/pg-objstore/src/{plane,pgos1}.rs`; vault plane routes `/v1/planes/{plane}/blobs/*` and other routes in `backend-rs/bins/object-storage-daemon-rs/src/main.rs:719-936`; plane fence `core-rs/src/security/plane_fence.rs`; backup manifest/escrow and `restore-objects` in `backend-rs/bins/backup-daemon-rs/src/object_storage.rs`; drill decryption in `backend-rs/bins/backup-daemon-rs/src/{drill,object_storage}.rs` (C-45). Read-only DB query for a tester with read-only DB access: on `payment_gateway_sandbox`, `SELECT count(*) FROM storage_objects;` → `0` at snapshot; on the Live database, `SELECT execution_plane, count(*) FROM storage_objects GROUP BY execution_plane;` → `LIVE | 608` at snapshot. Separate per-plane backup runs or a Sandbox restore-drill result are **NOT VERIFIED** (not recorded in the truth pack).

**Hatch slip.** Only the Live vault's manifest/escrow state crosses to the backup desk; the Sandbox vault stays its own separate thing. Next desk: **Backup operator**.

**Action A13-change-2 — Change desk: Plane boundary → Backup operator.**
- **Where:** UAT A13 step bar, button **Change desk: Backup operator**.
- **Do:** press it.
- **Enter:** nothing.
- **See:** the backup desk card: Admin portal `/system/backups`, signed-in reminder `dev-admin@payment-gateway.local`, position Step 3.
- **Meaning:** you move from who may store the record to who keeps restorable copies of it.
- **If not:** press once; or open `#area-a13/step-3` directly.

---

### Step 3 — The backup operator sees the copy and the log (Desk: Backup operator)

**Seat strip.** You are the **Backup operator** at the back-room backup desk (a staff window over machine services; strain MEDIUM–HIGH). You hold the **Admin portal** `http://127.0.0.1:8080/system/backups`, signed in by hand as `dev-admin@payment-gateway.local`. The Vault keeper handed over the vault record; your next handover is the failure desk and then the Restore drill. You see the backup overview, targets' health, WAL lag, catalog, policy area and run history; you do **not** see raw blob bytes, the KEK keyring, or the live books as editable data.

**Through your holes.**

**Action A13-3a — Read the backup overview, targets and WAL.**
- **Where:** Admin portal `http://127.0.0.1:8080/system/backups`, signed in by hand as `dev-admin@payment-gateway.local`; direct admin data path `http://127.0.0.1:8080/api/v1/admin/system/backups/overview` (checked live: HTTP 200, `configured = true`, `daemonReachable = true`, `healthy = true`, engine `pg-native`, targets healthy). UI route `/system/backups` is in the truth pack; exact on-page labels are not recorded — use the direct link and read the values.
- **Do:** open the direct link; read the overview values (engine, daemon reachability, health, targets, WAL archive lag, WAL streaming) and the recent backup/drill entries shown.
- **Enter:** nothing.
- **See:** `configured = true`, `daemonReachable = true`, `healthy = true`, engine `pg-native`, targets healthy, **WAL archive lag 0**, **WAL streaming 0 MiB behind** (snapshot). Run/drill history includes last **full backups** *(complete copies)* and **restore drills** `PASSED` at **2026-12-20 12:47Z**, plus the failed scheduled **delta backup** *(a change-only copy since the previous copy)* at **2026-12-22T07:33:19Z** (Step 4). Exact target names, run ids and page labels are not recorded in the truth pack — read the live values and do not invent names; the snapshot may move on as scheduled jobs run.
- **Meaning:** the backup desk shows a working copy pipeline — full copies exist, restore drills passed, and WAL shipping is keeping up with 0 lag — so recovery is possible, not merely that a file was copied.
- **If not:** login redirect or 403 → sign in by hand as `dev-admin@payment-gateway.local` or use an account with storage/backup read authority. If the overview says `daemonReachable = false` or `healthy = false`, read the cause shown and record a real failure; do not show a green card. Missing run/drill entries → use the documented admin surfaces `/system/backups/{catalog,drill}` and record the label/route difference.

**Action A13-3b — Read the backup catalog and policy.**
- **Where:** same Admin portal `/system/backups`, catalog and policy views (documented admin surfaces `/system/backups/{catalog,policy}`; backup daemon routes `/v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*}` on mTLS 4090 — loopback only, not browser-openable).
- **Do:** open the catalog and policy views; read one backup record and the policy summary. Do **not** press any trigger or policy-change control — the walk is read-only; a real operator would run those actions.
- **Enter:** nothing.
- **See:** catalog records for the `pg-native` engine covering full, delta and WAL archive copies; **PGBKv3** *(the current chunked encrypted backup envelope; older **PGBKv2** files remain readable)* and a **signed manifest** *(signed list describing the backup's contents)* per backup; a **catalog** *(the backup list/index)* and a **policy** *(saved rules for backups)* are present; drill history is linked from the backup area; `wal-fetch` appears in the shipped release binary set. (Exact catalog fields, counts and page labels are not recorded in truth pack — read live values; mechanisms are in `backup-daemon-rs/src/{main,crypto,server,catalog,wal_archive}.rs` and terms.)
- **Meaning:** every copy is sealed and listed with a signed manifest so it can be found, verified and restored later; the catalog describes copies without exposing their plaintext.
- **If not:** catalog empty while the overview is healthy → check filters or whether this is a fresh server; 404 on a sub-view → use the documented admin path read-only and record the gap; never press trigger/policy from the UAT to make content appear. A certificate error at `https://127.0.0.1:4090/health` is expected (mTLS loopback, not a browser page).

**Server check (read-only):**
- **PASS** when `/api/v1/admin/system/backups/overview` returns `configured = true`, `daemonReachable = true`, `healthy = true`, engine `pg-native`, targets healthy, WAL archive lag 0 and WAL streaming 0 MiB behind (live values shown; snapshot values listed above), and the history shows at least one `PASSED` full backup and one `PASSED` restore drill (snapshot 2026-12-20 12:47Z).
- **NOT YET:** only while loading.
- **FAIL:** any health field false, lag > 0, or no `PASSED` full backup/drill — display the observed state and the cause; never fake green.
- **BLOCKED:** missing read-only admin service credential in the UAT unit (`_testenv.md` §5); name the fix. This check uses the admin overview; direct mTLS `/health`/`/v1/overview` on 4090 is **NOT VERIFIED** from this session (Step 6).

**Solid plate.** "From the backup desk you see summaries, targets, runs, catalog, policy and WAL lag — not the raw vault blobs (the vault daemon is mTLS loopback-only on 4095, not browser-reachable) and not the KEK keyring material (root-only `/etc/pg/credentials`); you also cannot edit a run result. **Why:** backup control is not decryption authority — the desk that reads the catalog does not hold the key that opens the bytes, and history must stay as evidence."

**How it works fold.** The backup daemon (`backup-daemon-rs`, mTLS on 4090) implements the `pg-native` engine. Each backup is sealed in the PGBKv3 chunked encrypted envelope (PGBKv2 remains readable), recorded with a signed manifest and catalog entry, and governed by a policy. **WAL** *(write-ahead log of database changes)* is streamed continuously and archived as WAL segments so a restore can reach a chosen moment; `wal-fetch` fetches the WAL needed for a restore. The daemon also keeps the object-storage manifest/escrow and can restore vault objects with `restore-objects` (C-45). Why the lag matters: a full backup alone loses everything since it ran; the WAL stream closes that gap. One worked number: WAL streaming **0 MiB behind** and WAL archive lag **0** at the snapshot, with last full backups and drills `PASSED` (2026-12-20 12:47Z).

**Proof fold.** `GET /api/v1/admin/system/backups/overview` → HTTP 200 with `configured = true`, `daemonReachable = true`, `healthy = true`, engine `pg-native`, targets healthy (`_testenv.md` §1); WAL archive lag 0 and targets healthy (`areas.md` A13 live); WAL streaming 0 MiB behind and last full backups/drills PASSED 2026-12-20 12:47Z (`_testenv.md` blocker #5). Source: `backend-rs/bins/backup-daemon-rs/src/{main,crypto,server,catalog,wal_archive}.rs`; routes `/v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*}` (truth pack); release binary set includes `backup-daemon-rs` and `wal-fetch` (`_testenv.md` §1). Direct mTLS health on 4090 is **NOT VERIFIED** (no client cert; `_testenv.md` blocker #2, `audit.md` §4); daemon running binary hash is **NOT VERIFIED** (started 12:44:38 EET, before the installed release binary's 14:46:51 EET mtime — `_testenv.md` §1/blocker #3; Step 6).

**Hatch slip.** From the vault desk: the object-storage manifest/escrow state and sealed backups sit in the repository; raw keys and raw blobs do not cross to the backup operator's screen. Next desk: **Backup monitor & Database operator**, holding the real failed delta.

**Action A13-change-3 — Change desk: Backup operator → Backup monitor & Database operator.**
- **Where:** UAT A13 step bar, button **Change desk: Backup monitor & Database operator**.
- **Do:** press it.
- **Enter:** nothing.
- **See:** the failure desk card: the runs list and operator-case link; position Step 4.
- **Meaning:** you leave the healthy overview for the one real failure on this server, to read what failed, why, and where it was handed.
- **If not:** press once; or open `#area-a13/step-4` directly.

---

### Step 4 — The failed scheduled delta (Desk: Backup monitor & Database operator)

**Seat strip.** You are at the **Backup monitor & Database operator** desk (back-room role; strain HIGH — the monitor is a machine check and the fix is a PostgreSQL operator setting, not a portal button). You hold the **Admin portal** backup pages (`/system/backups`) and operator cases (`/operator-cases`), signed in by hand as `dev-admin@payment-gateway.local`, plus the UAT read-only check "backup monitor". You see the failed delta run, its message and any typed case the monitor raised; you cannot silently dismiss the failure or set PostgreSQL from this walk.

**Through your holes.**

**Action A13-4a — Find the failed scheduled delta and read its message.**
- **Where:** Admin portal `http://127.0.0.1:8080/system/backups`, signed in by hand as `dev-admin@payment-gateway.local`; open the runs/catalog view (documented admin surfaces `/system/backups/{overview,catalog}`; direct admin overview path `/api/v1/admin/system/backups/overview`). If the overview only shows counts, use the runs view documented in the truth pack (`/system/backups/catalog` or the daemon `/v1/runs` path, reached by an operator with mTLS client certificate; not browser-openable).
- **Do:** locate the latest scheduled delta run and read its status and message; read the nearby full-backup and drill entries. Do **not** press a trigger or policy control to "see it pass".
- **Enter:** nothing required; if the view has a text/date filter, `2026-12-22` or `summarize_wal` are search hints (no run id is recorded in the truth pack — do not invent one).
- **See:** a **failed scheduled delta** run at `2026-12-22T07:33:19Z` with the message `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`; the last full backups and restore drills still show `PASSED` at `2026-12-20 12:47Z`; the overview still shows `configured = true`, `daemonReachable = true`, `healthy = true`, engine `pg-native`, targets healthy, WAL streaming 0 MiB behind (snapshot). If an operator has since fixed the switch and a later delta passed, record that live state instead and do not pretend the old failure is current.
- **Meaning:** full copies can be valid while change-only scheduled copies are failing. The message names the missing PostgreSQL switch (`summarize_wal`) so the gap is visible instead of hidden behind a green "healthy" overview.
- **If not:** no failed run visible → either this page does not show run history (use the documented runs/catalog view) or the fault was already cured; in both cases record what the server actually shows. If the page has no readable run message, use the documented run view read-only; do not cite the failure from this script as if you saw it. If a run detail shows a different message, record that real message.

**Action A13-4b — Check whether the monitor handed the failure to an operator as a case.**
- **Where:** Admin portal → operator cases (`http://127.0.0.1:8080/operator-cases`), signed in as `dev-admin@payment-gateway.local`; plus the UAT read-only check **backup monitor** on `#area-a13/step-4`.
- **Do:** read the operator-case queue for a `BACKUP_FAILED` case connected to the failed delta; read the UAT read-only check result.
- **Enter:** optionally type `BACKUP_FAILED` in the case-list search/filter if one is shown (the truth pack does not record an exact filter label; if none is shown, scan the queue or use browser find-in-page).
- **See:** if the **platform monitor** *(background check system that opens typed cases)* has raised one since the failure, a typed **operator case** *(staff work ticket for an operational problem)* with case type `BACKUP_FAILED` and a case reference shaped `CASE-YYYY-#####` appears; the truth pack confirms the monitor's backup check and the `BACKUP_FAILED` case type exist in the catalog, and does **not** record an open live backup case at the snapshot — so the check reports exactly what is present now (present or absent), never assumes one. The failure card states the fix: an operator sets `summarize_wal = on` on PostgreSQL (it is not automatically provisioned); it is not a UAT or portal button in this walk.
- **Meaning:** an alarm that never reaches a person is only a log line; the backup monitor's 60-second check is meant to turn this failure into a typed ticket, and the fix is handed to the database operator.
- **If not:** no case visible while the failed delta is still the latest → record it plainly as **no open case observed at check time (NOT VERIFIED live)** — the truth pack did not record one at snapshot; check the monitor's 60 s cadence and whether the failed run is old. Do not open a case yourself from the UAT and do not mark case creation as passed. If the operator fixed `summarize_wal` and the case auto-cleared, record that instead.

**Server check (read-only) and blocked card:**
- **Delta check PASS:** the latest scheduled delta run is visible with status failed and its message contains `delta backup needs summarize_wal = on`; the last full backup and drill still show `PASSED`. **NOT APPLICABLE (cured):** a later scheduled delta shows `PASSED` after the operator fix; show that live run and keep the historical failed run if visible. Never show a passed delta while only the full backup/drill passed.
- **Delta check BLOCKED (known server condition — scheduled delta backup):** "**BLOCKED — the latest scheduled delta backup cannot pass on this test server yet.** Cause: PostgreSQL `summarize_wal` is off, so the delta of `2026-12-22T07:33:19Z` failed with `delta backup needs summarize_wal = on on the postgres_core cluster (it is \"off\")` (daemon pg-native engine; `audit.md` lead table and finding 18; `_testenv.md` blocker #5). What still works: the backup overview is reachable and healthy (`configured=true`, `daemonReachable=true`, `healthy=true`, engine `pg-native`, targets healthy), WAL streaming is 0 MiB behind, and last full backups and drills are `PASSED` (`2026-12-20 12:47Z`). Fix: an operator sets `summarize_wal = on` (not automatically provisioned). **Do not mark the delta backup passed.**"
- **Case check:** PASS when a `BACKUP_FAILED` operator case is present for this failure; if absent, show the observed absence as **NOT VERIFIED live** (snapshot recorded no open case; the monitor check and case type exist in source); BLOCKED if the UAT has no read-only credential to check.

**Solid plate.** "From this desk you see the failed scheduled delta, its exact message, and any typed `BACKUP_FAILED` case the monitor raised — but you cannot flip PostgreSQL `summarize_wal` from a portal field in this walk, and you cannot make the failed run read `PASSED` or erase it. **Why:** the switch is a PostgreSQL operator setting, not automatically provisioned, and hiding the failure would leave the backup desk looking healthy while change-only copies were missing. Only the database operator changes the database setting; the monitor turns the failure into work someone must see."

**How it works fold.** `pg-native` takes full copies and change-only delta copies; a delta needs PostgreSQL's `summarize_wal` switch on. When it is off, the engine refuses the delta with the explicit message instead of writing a silently incomplete copy (`delta backup needs summarize_wal = on ... (it is "off")`). The platform monitor's 60 s checks include a backup check (`pg-workers/src/backup_monitor`, `monitor_checks.rs`) that opens a keyed operator case of type `BACKUP_FAILED`; the backup monitor and case catalog carry that type (`terms.md` case type examples; C-61). Why this design: a failed delta must be loud — full backups passing does not make the missing change-only chain okay. One worked number: WAL streaming **0 MiB behind**, last full backup and drill `PASSED` at **2026-12-20 12:47Z**, while the scheduled delta at **2026-12-22T07:33:19Z** failed with `summarize_wal` `"off"`.

**Proof fold.** Exact failure: latest scheduled delta `2026-12-22T07:33:19Z` FAILED, message `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`; last full backups and drills `PASSED` `2026-12-20 12:47Z`; daemon otherwise healthy and WAL streaming 0 MiB behind (`_testenv.md` blocker #5; `audit.md` lead "Delta backups need PostgreSQL summarize_wal=on" and finding 18; `terms.md` `summarize_wal`). Source: `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs`; backup monitor `pg-workers/src/backup_monitor` and `monitor_checks.rs` (C-61 path in the truth pack); monitor checks every 60 s and includes backup (`areas.md` A11/A13). Case type `BACKUP_FAILED` is in the catalog (`terms.md` case type); no open live backup case was recorded at the Phase 0 snapshot (NOT VERIFIED live; read the queue and the read-only check for the current truth). The truth pack records no by-hand product screen or Data Lab action that creates a `summarize_wal=off` fault; do not invent one. Earlier `postgresql.auto.conf` persistence from a manual fix is mentioned in `audit.md` but the setting is reported `"off"` by the failing delta.

**Hatch slip.** The failure notice and its fix (operator sets `summarize_wal = on`) cross to the database operator's desk — not to a green backup card. The last `PASSED` full backup and drill stay on record for the Restore drill desk. Next desk: **Restore drill**.

**Action A13-change-4 — Change desk: Backup monitor & Database operator → Restore drill.**
- **Where:** UAT A13 step bar, button **Change desk: Restore drill**.
- **Do:** press it.
- **Enter:** nothing.
- **See:** the recovery proof card: latest restore drill report and its parity checks; position Step 5.
- **Meaning:** you move from the failed delta to what the system has actually proven about restoring a copy.
- **If not:** press once; or open `#area-a13/step-5` directly.

---

### Step 5 — The restore drill proves a backup in a scratch copy (Desk: Restore drill)

**Seat strip.** You are the **Restore drill** card at the recovery desk (machine-to-machine check reported to the operator; strain HIGH). You hold the Admin portal backup area (`/system/backups`) and the documented drill views (`/system/backups/drill`; daemon `/v1/drills`, `/v1/drills/run` on mTLS 4090), signed in by hand as `dev-admin@payment-gateway.local`. You see the drill report and its parity checks; you do not see or touch the Live archive or the live books.

**Through your holes.**

**Action A13-5 — Read the latest restore drill result and what it proves.**
- **Where:** Admin portal `http://127.0.0.1:8080/system/backups`, signed in as `dev-admin@payment-gateway.local`; open the restore-drill result/history (documented admin surface `/system/backups/drill`; daemon routes `/v1/drills` and `/v1/drills/run`). The truth pack does not record the exact on-page labels for the drill section; use the backup page's drill area and read the values.
- **Do:** open the latest restore-drill record; read its status and its parity checks. Do **not** press a run-drill button from the UAT; the report already exists, and running a new drill is an operator action with real time cost.
- **Enter:** nothing.
- **See:** the latest restore drill shows status **`PASSED`** — recorded in the truth pack as `2026-12-20 12:47Z` (your server may have a later one; read the date shown). The report covers a **scratch PostgreSQL restore** *(a restore into a temporary copy, not the live database)* of the latest backup with **ledger** *(double-entry ledger: bookkeeping where every line has an equal opposite line)*, **audit** *(the append-only audit log and chain)* and **object** parity checks: the restored vault objects are checked through the object-storage manifest/escrow and drill decryption (C-45/C-61). Detailed parity numbers, row counts and drill ids are not recorded in the truth pack — read them from the report; if a field is absent, record the real page content and mark the detail NOT VERIFIED rather than inventing a number.
- **Meaning:** a copy is only worth something if it restores. This desk shows the latest copy was brought back in a scratch database and the books, audit trail and vault objects came back usable — without writing to Live.
- **If not:** no `PASSED` drill visible → recovery is not proven on this server; record **FAIL/BLOCKED** with the message shown. If the latest drill failed, read its failure message instead of citing the older pass (`2026-12-20 12:47Z`). If the drill section only shows a timestamp with no parity fields, record **parity detail NOT VERIFIED** and check the documented drill route on the Admin portal/API; do not fill the gaps. If the page returns 404, the route/label differs from the truth pack — record it and use the documented admin path read-only.

**Server check (read-only):**
- **PASS** when the latest restore drill reports status `PASSED` and the report includes the ledger/audit/object parity sections (snapshot: last full backups and drills `PASSED` at `2026-12-20 12:47Z`).
- **FAIL** when the latest drill failed (show its message and time) or the report is missing a required parity section.
- **BLOCKED** when the drill result cannot be read from the admin surface/UAT credential (name the missing credential/route); direct mTLS `/v1/drills` on 4090 is **NOT VERIFIED** from this session and is not claimed as a pass (Step 6).

**Solid plate.** "The restore drill runs in a scratch PostgreSQL copy and never writes to the Live archive or the Live books; from this desk you see the `PASSED` report and parity results, not the live database, and you cannot force a pass. **Why:** a drill must prove recovery without endangering the system it proves — if it restored over Live, the proof would itself be an outage. The drill decrypts restored vault objects using the plane's manifest/escrow and KEK path; it does not hand those keys to this screen."

**How it works fold.** A restore drill takes the latest backup (encrypted PGBKv3 envelope, readable PGBKv2 if older), restores it into a **scratch** PostgreSQL instance (temporary ports/databases), and verifies that the restored data agrees with the promises: the double-entry ledger is balanced, the audit trail is intact, and vault objects restore and decrypt through the object-storage manifest/escrow and `restore-objects` (C-45/C-61; `wal-fetch` supplies WAL for point-in-time parts of restore). Only `PASSED` counts. Why it must be scratch: a drill that wrote into the Live archive would corrupt the thing being tested. One worked number: last full backups and drills `PASSED` at **2026-12-20 12:47Z**, while the scheduled delta of **2026-12-22T07:33:19Z** failed — so the `PASSED` drill proves the last full copy restored cleanly; it does **not** make the failing delta chain passed. Read the drill's own date and the failed delta together, never one alone.

**Proof fold.** Terms: restore drill = scratch PostgreSQL restore of the latest backup with ledger/audit/object parity checks, must pass (`PASSED`); backup = encrypted full/delta/WAL backup with signed manifest, catalog and drill verification (`pg-native`); WAL = write-ahead log; `wal-fetch` = restore helper in the release binary set (`_testenv.md` §1). Source: `backend-rs/bins/backup-daemon-rs/src/drill.rs`; object manifest/escrow and drill decryption `backend-rs/bins/backup-daemon-rs/src/object_storage.rs`; engine `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs` (C-61); backup daemon routes `/v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*}` and admin surface `/system/backups/drill` (truth pack areas A13). Live evidence: "last full backups and drills PASSED (2026-12-20 12:47Z)" (`_testenv.md` blocker #5). Drill row id and numeric parity results are not recorded in the truth pack (NOT VERIFIED detail; read from the live report).

**Hatch slip.** The `PASSED` drill report crosses back to the operator as recovery proof; the scratch copy is discarded and nothing in Live changes. Next desk: **Two-host & external DR desk**, for the boundary of what this single host has not proven.

**Action A13-change-5 — Change desk: Restore drill → Two-host & external DR desk.**
- **Where:** UAT A13 step bar, button **Change desk: Two-host & external DR desk**.
- **Do:** press it.
- **Enter:** nothing.
- **See:** the honest-limits card with the NOT VERIFIED list; position Step 6.
- **Meaning:** you leave what this host proved and stand at the edge where proof would need another machine or external storage.
- **If not:** press once; or open `#area-a13/step-6` directly.

---

### Step 6 — What one host cannot prove (Desk: Two-host & external DR — NOT VERIFIED)

**Seat strip.** You are the **Two-host & external DR desk** card (no person sits here on a single-host test server; strain HIGH). You hold the UAT limits panel for A13; there is no second host and no production to connect to. You see only the list of claims that were **not** verified in this pass and the evidence for why.

**Through your holes.**

**Action A13-6 — Read each NOT VERIFIED limit and why it cannot be green on this host.**
- **Where:** UAT area A13 "Limits of this test server — NOT VERIFIED" panel (`#area-a13/step-6`); the same facts are in the truth pack (`_testenv.md`, `audit.md` §4, `areas.md` A13).
- **Do:** read each line and compare it with what you saw at the vault and backup desks.
- **Enter:** nothing.
- **See:** these explicit limits, with their evidence:
  1. **Direct mTLS health checks were NOT VERIFIED from this session.** The vault's `https://127.0.0.1:4095/v1/health`, the backup daemon's `:4090/health` and the core mTLS ports are loopback-only mTLS; the Phase 0 session had no valid client certificate (`/etc/pg/credentials` is root-only, and the older state-backup PKI does not verify the current core server certificate). Only indirect evidence exists: admin summaries returned 200 healthy, and UAT TCP probes saw the four mTLS sockets reachable. The UAT must never claim it verified direct mTLS health; read-only checks may use the admin summaries or stay marked operational evidence / NOT VERIFIED. (`_testenv.md` blockers #2, §7; `audit.md` §4; `questions.md` #12.)
  2. **Running binary hashes for the object-storage and backup daemons are NOT VERIFIED.** Both services started at 12:44 EET (object 12:44:33, backup 12:44:38), before the installed release binaries' 14:46:51 EET last-modified time; the running binary may predate the release until restarted. (`_testenv.md` §1, blocker #3.)
  3. **Remote S3/Drive state backup is NOT VERIFIED.** **Deployment state backup** *(encrypted copy of deploy secrets, certificates and state)* exists in tooling as a passphrase-sealed `.tar.zst.age` bundle with optional Google Drive mirror (`terms.md`; `backend-rs/bins/pgctl/src/state_backup/**`), but no remote S3/Drive state backup was exercised in this pass (`areas.md` A13 unverified). The shipped release binary set in `/opt/pg/releases/v0.1.0-e16019f1/bin` contains eight deployable binaries and no `pgctl`; the repo has `backend-rs/target/release/pgctl` (`_testenv.md` §1).
  4. **Two-host restore drill and cross-host DR are NOT VERIFIED.** All roles run on `127.0.0.1` on this single host; no second host exists here, and no two-host restore drill or cross-host disaster-recovery (DR) / point-in-time restore (PITR) lab was run (`areas.md` A13 unverified; `audit.md` §4; `_testenv.md` §1).
  5. **A separate Sandbox-plane backup/restore-drill result is NOT VERIFIED.** Per-plane vault paths/KEKs and the object-storage manifest/escrow `restore-objects` route exist (C-45), and the Sandbox vault has 0 objects at snapshot; the truth pack records no separate Sandbox backup run or restore-drill result.
  6. **Exact on-screen labels on `/system/backups` and `/system/object-storage` are NOT VERIFIED in the truth pack.** The values in Steps 1–5 are traced to live admin API responses and Rust source routes; the browser labels/section names must be captured in Phase 3/4. No label in this script was invented. (This is a UAT/content limit, not a product defect.)
- **Meaning:** you finish with an honest boundary. This single host proved a healthy `REMOTE_MTLS` vault with 608 active locked Live objects and 0 quarantine/scrub errors, a healthy `pg-native` backup overview with WAL streaming 0 MiB behind, a `PASSED` full backup and restore drill (2026-12-20 12:47Z), and one real failed scheduled delta taught openly (`summarize_wal` off). Everything requiring a second machine, external destination, root key material or direct mTLS client certificate is **NOT VERIFIED**, not green.
- **If not:** if any item in this limits list is shown as `PASS` anywhere in the UAT, that is a false pass — report it immediately. The only correct status for these items is **NOT VERIFIED / BLOCKED** with its cause, until an operator supplies evidence (restart daemons on the release binary and record hashes; run a two-host lab with client certificates; run a state backup to Google Drive/S3; record a Sandbox backup/drill).

**Server check:** **NOT VERIFIED (explicit boundary)** — no automatic pass exists for this step. The card lists the evidence for each limit and what would prove it. If the operator later runs the missing lab/backup, update the evidence and re-evaluate; until then the card stays NOT VERIFIED. A check that cannot read directly (no client cert) must show NOT VERIFIED / BLOCKED, never PASS.

**Solid plate.** "This desk cannot see a second host, a remote backup destination, or root key/credential material, and a browser cannot present an mTLS client certificate; so it cannot prove that a whole machine can be lost and recovered elsewhere. **Why:** those proofs need a two-host lab, operator credentials and a restarted daemon on the release binary — a single-host admin summary is not evidence of another machine, and the UAT refuses to turn untested designs into green ticks."

**How it works fold.** Two different safety nets are easy to confuse. **Deployment state backup** saves the control host's deploy secrets, certificates and state encrypted with a passphrase (`.tar.zst.age`, optional Google Drive mirror) — it is `pgctl` tooling, not the running database backup daemon. **pg-native backup** saves the PostgreSQL cluster/audit data and the object vault's manifest/escrow with full/delta/WAL copies and restore drills. Both need operator-held material (passphrase, KEK, certificates) that a browser/UAT session does not have. A single-host test server can prove the running copy-and-drill path through the admin summaries; it cannot prove a second machine recovering the first. That is why Step 6 lists NOT VERIFIED instead of inventing a demo.

**Proof fold.** Evidence lines: `_testenv.md` blocker #2 (direct mTLS health NOT VERIFIED; indirect admin summaries), blocker #3 (daemon processes started 12:44:33/12:44:38 before release binary mtime 14:46:51; hashes NOT VERIFIED), §1 release binary list (eight binaries, no `pgctl`; repo `target/release/pgctl`), §4 (all roles on 127.0.0.1; Sandbox storage_objects 0); `audit.md` §4 (NOT VERIFIED: direct mTLS health for core/object/backup, object/backup running binary hash, external two-host DR/PITR lab); `areas.md` A13 (Unverified: remote S3/Drive state backup, two-host restore drill, cross-host DR); `terms.md` (deployment state backup = `.tar.zst.age` bundle with optional Google Drive mirror; `backend-rs/bins/pgctl/src/state_backup/**`); `questions.md` #12 (UAT must not pretend it verified direct mTLS health). Source reference for the daemons/paths already cited in Steps 1–5.

**Hatch slip.** Nothing crosses back as a fake green: the tray closes with a truthful boundary — what this host proved (Steps 1–5) and what remains NOT VERIFIED (Step 6). Pass/FAIL comes only from the server checks; nothing is self-ticked.

---

## Failure and blocked wording for A13 (same components everywhere)

- **NOT YET (server check):** "The server has not reached the expected state yet. It currently shows: [observed]. Wait a few seconds and press **Check again**; if it stays, see the likely cause below." Never shown as PASS.
- **FAIL (server check):** "FAIL — expected [expected]; server shows [observed]. Likely cause: [cause]. Fix: [exact action/link]. Press **Check again** after fixing." Used for a vault summary that is unhealthy, a non-zero quarantine/scrub error, an empty Live objects list with ACTIVE counts > 0, a Sandbox plane holding a LIVE-plane object, a backup overview with `healthy = false` / lag > 0 / no passed full backup or drill, or a latest restore drill that did not pass.
- **BLOCKED — scheduled delta backup (`summarize_wal` off):** "BLOCKED — the latest scheduled delta backup cannot pass on this test server yet. Cause: PostgreSQL `summarize_wal` is off, so the delta of `2026-12-22T07:33:19Z` failed with `delta backup needs summarize_wal = on on the postgres_core cluster (it is \"off\")` (`audit.md`; `_testenv.md` blocker #5). What still works: the backup overview is reachable and healthy (`configured=true`, `daemonReachable=true`, `healthy=true`, engine `pg-native`, targets healthy), WAL streaming is 0 MiB behind, and last full backups and drills are `PASSED` (`2026-12-20 12:47Z`). Fix: an operator sets `summarize_wal = on` (not automatically provisioned). **Do not mark the delta backup passed.** If a later delta passes after the fix, mark this fault card NOT APPLICABLE (cured) and show the live passing run."
- **BLOCKED — missing read-only credential in the UAT service:** "BLOCKED — this read-only check needs a credential delivered to the UAT service (read-only Sandbox database connection for Step 2, or an admin service session for the summary checks). The deployed UAT unit currently has no `EnvironmentFile`, database URL or tokens (`_testenv.md` §5). Do not mark passed. Fix: deliver the read-only credential(s) in Phase 4 (questions.md #7/#12)."
- **NOT VERIFIED — direct mTLS health / daemon binary hash / two-host:**
  - "NOT VERIFIED — direct mTLS health (`:4095 /v1/health`, `:4090 /health`, core mTLS ports) cannot be checked from this session: no valid client certificate is available; only the admin summaries returned 200 healthy. Do not treat the summary as a direct mTLS proof."
  - "NOT VERIFIED — the running object-storage/backup daemon binary hashes cannot be confirmed: both processes started before the installed release binary's last-modified time. Restarting them on the release binary and recording the hash would resolve it."
  - "NOT VERIFIED — remote S3/Drive state backup, two-host restore drill, cross-host DR and a separate Sandbox backup/drill result were not exercised in this pass. Do not show a green tick; the limits panel at Step 6 lists the evidence and what would prove each."
- **NOT APPLICABLE (fault already cured or limit not applicable):** "This condition is not present on the server right now — showing the live state instead. [observed]." Used when `summarize_wal` was already fixed and a later delta passed; never use this to hide a missing capability or to fake a pass for the NOT VERIFIED items.
- **Data Lab unavailable for A13:** "Not available for A13 — no Data Lab action is documented in the truth pack, and the deployed Data Lab's live actions currently fail (0/27; no server-side credentials or repo tooling). Use **By hand**; do not invent a Data Lab action."
- **Wrong host / certificate error on daemons:** "`https://127.0.0.1:4095/v1/health` and `https://127.0.0.1:4090/health` are mTLS loopback services; a browser certificate error there is expected and proves nothing either way. Use the Admin portal summaries (`/system/object-storage`, `/system/backups`). Never paste a certificate or key into this UAT."
- **Sign-in rate limited:** "The sign-in limiter answered 429. Wait for the cooldown, or reuse the already-issued code inside its 5-minute window. Never paste passwords into this UAT."
- **Labels not in truth pack:** "The truth pack did not capture the exact browser label for this page/section; use the direct route and match by the values. Record the real label as a content finding; do not guess a button name or press a control to make the page match the script."

---

## Coverage — A13 capabilities and required topics

| Capability ID / topic | Where covered in this script | How L3 teaches it (seat stencil · what is hidden · why) |
| :--- | :--- | :--- |
| **C-44** Object storage vault: mTLS, `pgos1`/`pgos2`, per-plane KEK, namespaces, locks/retention/legal hold/AV quarantine/GC, maintenance worker, admin routes, access logs | Step 1 (A13-1a, A13-1b), Step 2, shared-record block, Prep A13-P1 | Vault keeper sees control rows, summary, locks, access log and legal-hold/quarantine state through the Admin page; solid plate names the wall: no raw blob bytes or KEK material (vault mTLS loopback 4095; KEK keyrings root-only `/etc/pg/credentials`), and plane-scoped routes/per-plane KEK/plane ACL stop the other plane. Access log is append-only `storage_object_access_logs`; legal hold/GC/retention explained; exact live access-log row count and page labels marked NOT VERIFIED. |
| **C-45** Backup daemon `pg-native`: full/delta/WAL, PGBKv3 (PGBKv2 readable), catalog, policy, jobs, drills, object-storage manifest/escrow `restore-objects`, drill decryption | Step 3 (A13-3a, A13-3b), Step 5 (A13-5), Step 2 | Backup operator sees overview (`configured`, `daemonReachable`, `healthy`, engine `pg-native`, targets healthy), WAL lag 0 / streaming 0 MiB behind, catalog and policy; solid plate: summaries/catalog/drill results only, not raw vault blobs (mTLS 4095 not browser-reachable) or KEK keyrings (root-only), and cannot edit run history. Step 5 covers scratch restore + object manifest/escrow `restore-objects` + drill decryption; `wal-fetch` noted. |
| **C-61** Failure path: backup/drill failure raises case; restore drill checks ledger/audit/object parity | Step 4 (A13-4a, A13-4b), Step 5, failure wording | Backup monitor & Database operator sees the real failed scheduled delta (`2026-12-22T07:33:19Z`, `delta backup needs summarize_wal = on ... it is "off"`) and the `BACKUP_FAILED` case path; solid plate: cannot flip PostgreSQL `summarize_wal` from the portal or hide the failure; why the fix is an operator setting and the failure must stay visible. Step 5 teaches the `PASSED` drill parity (scratch PostgreSQL, ledger/audit/object) and why a passed drill does not make the failing delta passed. Live open case absence at snapshot recorded honestly as NOT VERIFIED live. |
| **C-63** Honest documented limits — A13 part: external DR / two-host labs not verified; remote state backup not verified; direct mTLS health not verified | Step 6 (A13-6), failure wording, "Before you start" | Two-host & external DR desk card with six NOT VERIFIED lines (direct mTLS health, daemon binary hashes, remote S3/Drive deployment state backup, two-host restore drill/cross-host DR, separate Sandbox backup/drill, exact page labels). Solid plate: no second host, remote destination or root key material visible; why a single host cannot prove another machine and no fake green. |
| **C-51** (A13 share) KEK / `pgos` sealed secrets | Step 1, Step 2, Step 3 solid plates; shared-record block | Summary reports `KEK v1`; vault seals in `pgos1`/`pgos2` with per-plane KEKs; KEK keyrings are root-only credentials; backup desk sees only the version, not key material. |
| **C-09** (cross-link) KYB documents stored in vault namespace `KYB_DOCUMENTS` | Shared-record block, Step 1 | The shared record is one of the 448 live `KYB_DOCUMENTS` objects; document scan/quarantine is taught in A03/A13; no upload UI label invented here. |
| **C-02** (cross-link) Deploy topology/state backup | Step 6, Prep | Remote S3/Drive **deployment state backup** (`.tar.zst.age` bundle with optional Google Drive mirror) exists in `pgctl` tooling but is NOT VERIFIED remotely; release binary set contains no `pgctl`. |

**Required topics check:** object vault/encryption/plane isolation (Steps 1–2); backup targets & runs (Step 3); WAL archive/stream (Steps 3–4); restore drills (Step 5); per-plane backup (Step 2; truth-recorded limits marked NOT VERIFIED); legal hold/retention/GC (Step 1); KEK/keyring (Steps 1–3); object-storage admin/access logs (Step 1); real two-host/external limits (Step 6); failure/blocked wording (Step 4 + failure section); both preparation ways (Before you start: By hand A13-P1 + Data Lab card explicitly unavailable because no action is documented in truth pack); no banned controls or pretend results (UAT only reads, opens links and shows read-only checks; all tester mutations are none in this area; no fake PASS; labels not invented).
