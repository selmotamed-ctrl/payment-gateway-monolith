import type { ActionBlock, Facts, Prediction } from "./types.ts";

// Transcribed verbatim from screens/06-a13.md (actions/folds/obstacles) and data/areas.md summary.
export const A13_PREDICTION: Prediction = {
  "question": "Evidence files exist and the database dies. What must stand under the floor?",
  "options": [
    "A — One shared folder on the same disk, protected by the admin password, copied nightly; everyone assumes the copy works.",
    "B — A sealed vault that encrypts every file per execution plane with locks, legal hold, quarantine and an add-only access log — plus a time machine that writes encrypted full, delta and WAL copies and proves them with a restore drill.",
    "C — Delete old evidence weekly so there is nothing to leak."
  ],
  "answer": "B. Each execution plane gets its own key; files are sealed blobs with control records, locks and an add-only access log; and a backup only earns trust after a practice restore on a throwaway database copy has checked the double-entry books, the audit log and the vault's objects.",
  "note": "Prediction only; nothing is recorded as a product result."
};

export const A13_ACTIONS: ActionBlock[] = [
  {
    "id": "a13-1",
    "title": "Action 1 · Read the vault summary",
    "plate": "Fireproof vault",
    "facts": {
      "where": "Admin portal http://127.0.0.1:8080/, signed in as dev-admin@payment-gateway.local; menu Operations → Object & Asset Storage; direct link http://127.0.0.1:8080/system/object-storage.",
      "do": "open the page and read the header, summary strip and object totals. Do not press any control that changes a lock, starts maintenance, purges or deletes.",
      "enter": "nothing.",
      "see": "page header Object & Asset Storage with subtitle Shared encrypted vault, quarantine, record locks, retention and legal holds across every core node. The header badges show object count (608 Objects), 0 Quarantine & AV queue and 0 Legal holds in the snapshot. The summary shows Storage mode with value Shared mTLS daemon and badge Healthy (the API summary's health.mode is REMOTE_MTLS; see Proof fold), health ok, KEK version 1, about 608 ACTIVE objects, 608 active locks, 0 legal holds, 0 quarantine and 0 scrub errors. In the snapshot all objects are on the Live plane: 448 in namespace KYB_DOCUMENTS and 160 in RECON_STATEMENTS; the other seven namespaces are vault drawers with no rows. The Storage objects list shows each storage object with its namespace, status and plane. Numbers move if other sessions add evidence; record what you see.",
      "meaning": "evidence is not loose on a disk: every file is a sealed blob with a control record, a plane and a lock, held in a vault reached only inside the machine over mTLS.",
      "ifNot": "page blank/error → the read-only check below calls GET /api/v1/admin/object-storage/summary with the verifier session; if that also fails, the object-storage daemon or admin edge is blocked — report it, do not read it as “no files”. Health not ok or zero objects on a fresh database → record the live JSON; an empty fresh database is not the seeded 608-object snapshot. Counts differ → expected as evidence changes; record the live number and time."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the vault daemon (object-storage-daemon-rs) never stores plaintext files: the core seals each file with the pgos1/pgos2 envelope before the blob leaves the core, and the daemon only writes or streams ciphertext. A per-plane KEK (wrapped by the KMS master key) protects per-file encryption keys, and each execution plane has its own storage prefix and ACL. The control plane keeps one storage_objects row per file (namespace, status, hash, size, plane, retention, legal hold), active lock rows and an add-only access log. Maintenance runs every 60 seconds over garbage collection, quarantine, scrub, trash and orphan checks."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/object-storage/summary returns HTTP 200 with health.ok: true, health.mode: \"REMOTE_MTLS\", activeKekVersion 1, totalObjects equal to countsByStatus.ACTIVE (snapshot 608), activeLocksCount 608, legalHoldCount 0, quarantinePendingCount 0 and scrubErrorsCount 0; GET /api/v1/admin/object-storage/objects lists the rows with namespaces KYB_DOCUMENTS and RECON_STATEMENTS; GET /api/v1/admin/object-storage/access-logs lists access rows. Sources: backend-rs/bins/object-storage-daemon-rs/src/main.rs:719-936; backend-rs/crates/pg-objstore/src/{lib,plane,pgos1}.rs; backend-rs/bins/core-rs/src/routes/admin_system/storage.rs; backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs."
      }
    ],
    "obstacles": [
      "The two Admin pages' snapshot values were not clicked during the initial source check. The summary and overview endpoints and static admin routes were verified, and the page headers/cards above were verified in the admin-front source; if a section label differs on the rendered page, record the exact wording and do not invent a label or row.",
      "Data Lab has no A13 action and A13 needs no data created. Use By hand only; do not invent a button.",
      "Counts and times are point-in-time. The 608/448/160 objects, active locks, run rows and timestamps move as other sessions add evidence or workers run. Read what your screen shows and record the live number and time."
    ],
    "verifierIds": [
      "a13-vault-summary"
    ]
  },
  {
    "id": "a13-2",
    "title": "Action 2 · Read the access log, legal hold and maintenance areas",
    "plate": "Vault ledger, hold strap & maintenance hatch",
    "facts": {
      "where": "the same Object & Asset Storage page http://127.0.0.1:8080/system/object-storage.",
      "do": "read the object list, the access-log area, the legal-hold state and the maintenance area. These are read-only views; do not place or lift a hold, do not run maintenance, do not purge.",
      "enter": "nothing.",
      "see": "the page's Access audit trail shows add-only access rows (an empty list on a quiet database is possible). The summary strip shows 0 Legal holds. The Maintenance jobs card describes the maintenance jobs (GC, quarantine, scrub, trash/rewrap) run by the 60-second maintenance worker; it offers buttons — do not press them. The page's Storage objects list remains at about 608 objects.",
      "meaning": "three guards sit around the cabinet: an add-only log proves who touched a file, a legal hold stops deletion even when GC or retention would remove it, and maintenance sweeps expired, quarantined and trashed objects under its rules.",
      "ifNot": "a section is missing or errors → record the section and HTTP response; the verifier below reads /api/v1/admin/object-storage/{objects,access-logs} with the verifier session and reports status. Zero access-log rows on a quiet database is possible; do not conclude the log does not exist. A control offers to change a hold → do not press it; note it and continue reading."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the vault is a separate object-storage-daemon-rs service on loopback https://127.0.0.1:4095; its routes are /v1/health, /v1/blobs/*, /v1/planes/{plane}/blobs/*, /v1/trash/*, /v1/purge-trash, /v1/list/*. Blobs use the pgos1/pgos2 sealed envelope; a KEK per execution plane wraps file encryption keys; plane ACLs limit each plane to its own keys and paths; production storage selection fails closed (no local-disk fallback). Control tables: storage_objects (one row per file: namespace, status, hash, size, plane, retention, legal hold), storage_object_locks (active locks), storage_object_access_logs (add-only). Object statuses: STAGING, QUARANTINE_PENDING_AV, QUARANTINE_REJECTED, ACTIVE, PURGED; AV scan states PENDING, CLEAN, INFECTED. A maintenance worker runs every 60 seconds over GC, quarantine, scrub, trash and orphan checks. Worked number from the snapshot: 608 ACTIVE = 448 KYB_DOCUMENTS + 160 RECON_STATEMENTS; 608 active locks; 0 legal holds; 0 quarantine; 0 scrub errors; KEK version 1. All numbers are point-in-time."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "- GET /api/v1/admin/object-storage/summary → HTTP 200, health.ok=true, mode:\"REMOTE_MTLS\", latency about 3.79 ms, 608 ACTIVE objects, 608 active locks, legal holds 0, scrub errors 0, no quarantine pending, KEK version 1. - Live database: storage_objects has 608 rows, all execution_plane=LIVE, all status=ACTIVE (KYB_DOCUMENTS 448, RECON_STATEMENTS 160); Live system_execution_plane.plane = LIVE; Sandbox database plane = SANDBOX and its storage_objects count 0. - Sources: backend-rs/bins/object-storage-daemon-rs/src/main.rs:719-936 (mTLS vault routes); backend-rs/crates/pg-objstore/src/{lib,plane,pgos1}.rs; backend-rs/crates/pg-types/src/generated/enums.rs:5447-5636 (namespaces, statuses, AV states); backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs (maintenance worker); routes-policy.json lists 7 object-storage admin routes; portal route /system/object-storage. - NOT VERIFIED: direct mTLS call to https://127.0.0.1:4095/v1/health from an unprivileged seat (the client certificate is root-only under /etc/pg/credentials); the running object-storage binary hash (the daemon started before the installed release binary's timestamp). The Admin summary is the verified window."
      }
    ],
    "obstacles": [],
    "verifierIds": [
      "a13-vault-controls"
    ]
  },
  {
    "id": "a13-3",
    "title": "Action 3 · Read the backup overview and the runs list",
    "plate": "Time machine (pg-native)",
    "facts": {
      "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Operations → Backups; direct link http://127.0.0.1:8080/system/backups.",
      "do": "open the page; read the overview cards, then in the Scheduled backups table type delta in the search box so older scheduled delta runs are shown (the default page lists only the ten newest full runs). Read the newest runs/drills rows. Do not press trigger, policy, drill or restore controls.",
      "enter": "nothing.",
      "see": "page header Backup management with subtitle Monitor WAL archiving, storage target health, backups, and restore drills. and badge Disaster recovery. Cards: WAL archive lag (0), Daemon status (engine pg-native, healthy), Storage targets (local-repo, postgres-primary healthy), Backup schedule, Latest restore drill (PASSED), Scheduled backups list: with the default empty search it shows the newest full backups PASSED (ten per page); typing delta in its search box shows the scheduled delta rows, including a newest scheduled delta FAILED. In the snapshot the last passing full backups and drills were at 2026-12-20 12:47Z; the failing scheduled delta at 2026-12-22T07:33:19Z; WAL streaming 0 MiB behind. Read your live rows; times move.",
      "meaning": "the time machine is configured, reachable and healthy for full copies and tested restores, and it shows the failing scheduled fast copy plainly instead of hiding it.",
      "ifNot": "page fails → verifier calls GET /api/v1/admin/system/backups/overview with the verifier session; expect HTTP 200 with configured=true, daemonReachable=true, healthy=true, engine \"pg-native\", targets healthy. If healthy or daemonReachable is false, record the JSON and stop: the backup daemon or admin edge is blocked. No runs at all → an empty history is not a pass; report “no backup runs recorded”. Newest drill FAILED → P1 finding: record its id and stop; do not trigger anything."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the backup daemon is a separate mTLS service on loopback https://127.0.0.1:4090 running pg-native. A scheduled full copies the complete cluster, a delta copies changes since a previous copy (a fast path that needs PostgreSQL summarize_wal = on), and WAL is the continuous encrypted stream replayed by wal-fetch for point-in-time restore. Each copy is a chunked encrypted PGBKv3 container with a signed manifest; the daemon keeps a catalog of runs, drills and targets, and the overview reads those records with the exact error text of a failed run."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/system/backups/overview returns HTTP 200 with configured: true, daemonReachable: true, healthy: true, engineMode: \"pg-native\", targets[] each healthy: true, wal.archiveLagSeconds: 0, wal.lagBytes: 0, walArchiveHealthy: true, backups[] rows carrying kind, status, startedAt and errorMessage, and latestDrill/drills[]; GET /api/v1/admin/system/backups/catalog returns the local catalog runs[] and drills[]. Sources: backend-rs/bins/backup-daemon-rs/src/{server,catalog,wal_archive,object_storage}.rs; backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs."
      }
    ],
    "obstacles": [],
    "verifierIds": [
      "a13-backup-overview"
    ]
  },
  {
    "id": "a13-4",
    "title": "Action 4 · Read the FAILED delta and say what still passes",
    "plate": "Delta failure",
    "facts": {
      "where": "the same Backup management page and its Scheduled backups list (read-only).",
      "do": "in the Scheduled backups table on Backup management, type delta in the search box to show the scheduled delta rows and open/read the newest FAILED delta row and its failure message; re-read the overview's WAL lag and targets; clear the search to confirm the newest full backup and drill rows still read PASSED. Do not edit PostgreSQL or any configuration.",
      "enter": "nothing.",
      "see": "the failure message reads delta backup needs summarize_wal = on on the postgres_core cluster (it is \"off\") (snapshot, 2026-12-22T07:33:19Z). The newest full backups and restore drills still read PASSED (2026-12-20 12:47Z); WAL streaming is 0 MiB behind; the overview still reports the daemon healthy for the full/WAL path.",
      "meaning": "summarize_wal is off on that database cluster, so a delta is refused. The fix is an operator turning that PostgreSQL switch on — not a tester click, and not reading the failure as “no backups exist”. Full copies and tested restores still work.",
      "ifNot": "the failure text names something else (disk, connection, permission, missing repository) → record the exact text and treat it as a different cause; do not apply the summarize_wal explanation. The scheduled delta now reads PASSED → the operator turned the switch on; record the new row and say so. The newest full backup or drill also reads FAILED → P1; record ids and stop. You must not change the database setting yourself; write the finding for the operator."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the backup daemon is a separate mTLS service on loopback https://127.0.0.1:4090 running pg-native. A backup comes in three shapes: full (complete copy), delta (only changes since a previous copy; needs PostgreSQL summarize_wal = on to find changed data quickly) and WAL (continuous change stream for point-in-time restore). Each copy is a PGBKv3 chunked encrypted container (older PGBKv2 archives remain readable) with a signed manifest; the daemon keeps a catalog, live policy, job queue and targets. wal-fetch replays encrypted WAL for point-in-time restore. The daemon also owns the vault's object-storage manifest and escrow path (restore-objects). The daemon route groups are /v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*}; the Admin portal proxy is your window. Why the delta fails now: summarize_wal keeps summaries that let a delta locate changed data fast; with it off the scheduled delta is refused with the exact message above. What goes wrong without this: a database dies with only untested copies, or a silent failed job leaves a gap nobody sees."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "- GET /api/v1/admin/system/backups/overview → HTTP 200, configured=true, daemonReachable=true, healthy=true, engine pg-native, targets healthy, WAL archive lag 0. - Live run history (snapshot): newest scheduled delta at 2026-12-22T07:33:19Z FAILED with delta backup needs summarize_wal = on on the postgres_core cluster (it is \"off\"); last full backups and drills PASSED at 2026-12-20 12:47Z; WAL streaming 0 MiB behind. - Routes/surfaces: backup daemon routes /v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*} on mTLS :4090; admin surfaces /system/backups/{overview,catalog,trigger,policy,drill}; portal route /system/backups. Engine sources: backend-rs/bins/backup-daemon-rs/src/{main,crypto,server,object_storage}.rs; restore helper backend-rs/bins/wal-fetch/src/*. - Per-plane vault backup: the vault is split by plane with separate paths and a per-plane KEK; the Live snapshot holds 608 LIVE objects, the Sandbox snapshot 0; backup-daemon-rs/src/object_storage.rs carries the object manifest/escrow and restore-objects. A separate Sandbox-plane backup/restore drill is NOT VERIFIED. - NOT VERIFIED: direct mTLS call to https://127.0.0.1:4090 (no client certificate; loopback only); the running backup-daemon binary hash (started before the installed release binary's timestamp); a deploy control-host state backup receipt exposed through a product API (the deploy env configures DEPLOY_STATE_BACKUP_ENABLED and Google Drive mirror keys); two-host restore drill; cross-host recovery."
      }
    ],
    "obstacles": [
      "Scheduled delta fails with summarize_wal off. On page 1 with an empty search only full rows appear; type delta in the Scheduled backups search box. Live row 2026-12-22T07:33:19Z reads FAILED with delta backup needs summarize_wal = on on the postgres_core cluster (it is \"off\"). Last full backups and drills still PASSED (2026-12-20 12:47Z), WAL streaming 0 MiB behind. Operator fix: turn summarize_wal on for that PostgreSQL cluster; do not read the row as “no backups exist” and do not change the database yourself."
    ],
    "verifierIds": [
      "a13-delta-status"
    ]
  },
  {
    "id": "a13-5",
    "title": "Action 5 · Find the newest PASSED restore drill and say what it proves",
    "plate": "Restore drill card & three-check strip",
    "facts": {
      "where": "the same Backup management page (http://127.0.0.1:8080/system/backups), signed in as dev-admin@payment-gateway.local; the Latest restore drill card and the runs/drills list are backed by /api/v1/admin/system/backups/{overview,catalog}.",
      "do": "find the newest restore-drill row/card and read its status, time and any detail it shows. Do not press a drill or run control.",
      "enter": "nothing.",
      "see": "the newest restore drill reads PASSED (snapshot 2026-12-20 12:47Z). A PASSED drill means the daemon restored the latest backup into a scratch PostgreSQL (a throwaway copy) and checked three things together: ledger parity (the double-entry books still balance), audit continuity (the add-only audit_log still links without a gap), and object parity (the vault's ACTIVE object manifest matches the expected set and samples are decrypted). Read the status and any counters shown; the server verifier reports the observed values and their exact API field names.",
      "meaning": "a backup is only trusted after a practice restore proves the books, the audit chain and the evidence files all come back consistent together. configured=true and healthy=true alone do not prove restorability.",
      "ifNot": "no restore-drill row → do not accept a healthy overview as proof of restorability; report “no drill recorded”. Newest drill FAILED or anything other than PASSED → P1 finding; record the drill/run id and stop. Drill/catalog area errors → read the overview JSON via the verifier; do not press trigger or drill yourself. Seeing PASSED without extra detail does not mean checks were skipped: the checks live in the daemon (fold below)."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a restore drill is not “is the backup file there?”. The daemon restores the latest backup into a scratch PostgreSQL copy and runs independent checks: ledger parity (journal entries and lines still balance, the same double-entry property as live books), audit continuity (the audit chain continues without a gap), and object parity (the restored vault's ACTIVE set is compared with the manifest and a sample of objects is decrypted to prove keys and files work). The backup's object-storage manifest/escrow (restore-objects) and wal-fetch bring the database and vault back together after a disaster. If any check fails the run is not PASSED, and the alarm board's backup check makes a person see the failure. Sources: backend-rs/bins/backup-daemon-rs/src/drill.rs; backend-rs/bins/backup-daemon-rs/src/object_storage.rs."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/system/backups/overview and the catalog return the newest drill with status: \"PASSED\", balanceMismatches: 0, auditBrokenLinks: 0, doubleEntryDrift equal to zero decimal, and checks.doubleEntry.ok: true, checks.balanceParity.ok: true, checks.auditChain.ok: true; object-storage manifest parity (restore-objects) adds the object sample evidence when present. A missing drill or any status other than PASSED is a real failure to record; never trigger a drill just to make the card green. Sources: backend-rs/bins/backup-daemon-rs/src/{drill,object_storage}.rs; backend-rs/bins/backup-daemon-rs/src/main.rs; backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs."
      }
    ],
    "obstacles": [],
    "verifierIds": [
      "a13-restore-drill"
    ]
  },
  {
    "id": "a13-6",
    "title": "Action 6 · Mark what this single host cannot prove",
    "plate": "Limits",
    "facts": {
      "where": "the same two Admin pages (Object & Asset Storage and Backup management, read-only) and this wall page.",
      "do": "compare the backup targets and vault summary with the limits below. Do not start a backup, restore, remote copy or anything else.",
      "enter": "nothing.",
      "see": "every address in this deployment is one host (127.0.0.1); Backups lists healthy targets (local-repo, postgres-primary, wal-stream-postgres_core in this snapshot), and this single-host snapshot records no second-host or remote run; Object Storage shows only the Live plane's 608 objects (Sandbox storage_objects = 0). The limits are: deploy control-host state backup receipt via any product API = NOT VERIFIED (the deploy env configures DEPLOY_STATE_BACKUP_ENABLED and Google Drive mirror keys, but no product API returns its receipt); two-host restore drill = NOT VERIFIED; cross-host disaster recovery = NOT VERIFIED; a separate Sandbox-plane backup/restore drill = NOT VERIFIED; direct mTLS health from the tester seat = NOT VERIFIED. The vault's per-plane separation itself is live: each plane has its own paths and KEK, plane ACLs apply, and the Live object set is separate from the Sandbox database.",
      "meaning": "you have proven the single-host vault and single-host restore drill. You have not proven that a lost host can be rebuilt on a second machine or that a remote copy comes back; writing that limit on the wall is part of the proof.",
      "ifNot": "a remote target or second-host run appears on the page → record its name and status; do not call it proved unless its own status is PASSED and you read its checks — this single-host snapshot does not verify one. No access to a second host → expected on this one test server."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a restore drill restores the backup into a scratch PostgreSQL copy on the same machine; it proves the backup files, keys and manifests work for that local copy. It cannot prove a second machine's disk, network, DNS or operator credentials, and it cannot prove that a control-host state bundle reached an external store; those need a second host or an external receipt that this single test server does not provide. Such items are recorded as NOT VERIFIED, never as a pass."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/object-storage/summary reports the Live plane only (the Sandbox database holds 0 storage_objects); GET /api/v1/admin/system/backups/overview lists targets on this single host (snapshot local-repo, postgres-primary, wal-stream-postgres_core); the deploy env configures DEPLOY_STATE_BACKUP_ENABLED and Google Drive mirror keys, but no product API returns a state-backup receipt. a13-limits calls no product endpoint and returns NOT_VERIFIED with the exact single-host reason. Sources: backend-rs/bins/pgctl/src/state_backup/{bundle,gdrive,drill}.rs; backend-rs/crates/pg-deploy-config/src/{model,import_env}.rs; backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs."
      }
    ],
    "obstacles": [
      "Direct mTLS health is not reachable from the tester's seat. The vault (https://127.0.0.1:4095/v1/health) and backup daemon (https://127.0.0.1:4090) are loopback mTLS services; the client certificate is root-only under /etc/pg/credentials. Direct mTLS health from an unprivileged seat is NOT VERIFIED; the Admin portal summaries are the verified window (summary and overview returned 200). An open network port is not a health check.",
      "The daemons' running binaries predate the installed release files. Both started about 12:44 EET; installed release binaries are timestamped 14:46 EET. Running binary hashes are NOT VERIFIED; record a note, not a claim.",
      "Per-plane vault isolation is proven; a per-plane Sandbox backup/drill is not. Live holds 608 LIVE objects; the Sandbox database holds 0 storage_objects and its own plane row; separate paths, per-plane KEKs and plane ACLs are in the vault. A separate Sandbox-plane backup/restore drill is NOT VERIFIED.",
      "Two-host and remote recovery are not available on one test server. The deploy control-host state backup receipt is not exposed by any product API (though DEPLOY_STATE_BACKUP_ENABLED and Google Drive mirror keys are configured in the deploy env); a two-host restore drill and cross-host DR are NOT VERIFIED; the snapshot verified only this single-host deployment. Do not claim disaster recovery from a second host."
    ],
    "verifierIds": [
      "a13-limits"
    ]
  }
];

export const A13_PAGE = {
  "wallCaption": "under the floor — Fireproof vault & time machine",
  "h1": "A13 — Fireproof vault & time machine",
  "redTag": "Evidence files are lost or leak — or the database dies with no way back.",
  "lead": "On this single test host, read the real vault and backup records without changing anything, see the failed scheduled delta and what still passes, and state honestly what one host cannot prove.",
  "surface": "The vault is a live encrypted service on the internal network with per-plane keys: about 608 active Live-plane objects (448 KYB_DOCUMENTS + 160 RECON_STATEMENTS), 608 active locks, 0 legal holds, 0 quarantine, 0 scrub errors, KEK version 1. The backup daemon is reachable and healthy on pg-native with healthy targets, WAL archive lag 0, passing full backups and a passing restore drill — and a scheduled delta visibly FAILED because PostgreSQL summarize_wal is off. You state what a single host cannot prove: the deploy control-host state backup receipt through any product API, two-host drill, cross-host recovery and a separate Sandbox-plane backup/drill are NOT VERIFIED. You change nothing. Counts and timestamps on this page are point-in-time snapshot illustrations; live values drift and are reported by the verifier.",
  "predictionHeading": "Name the missing part before you act",
  "getReadyHeading": "A13.1 Get ready",
  "youWillNeed": "one Admin portal session signed in as dev-admin@payment-gateway.local at http://127.0.0.1:8080/ (role COMPLIANCE, wildcard authority *, MFA off). Password handed privately. No database client or client certificate is needed; every required check is visible through the Admin portal.",
  "byHandHeading": "By hand (opens first)",
  "byHandFacts": {
    "where": "Admin portal http://127.0.0.1:8080/, signed out. Sign-in fields Email or phone, Password, button Login.",
    "do": "enter dev-admin@payment-gateway.local and the handed password; press Login.",
    "enter": "email and password.",
    "see": "lands on /dashboard, header role COMPLIANCE, user dev-admin. Left-nav groups include Operations (with Backups and Object & Asset Storage). Note: the group names render uppercase through styling.",
    "meaning": "you hold the read-only staff window into the vault and backup daemons; direct mTLS calls stay loopback-only.",
    "ifNot": "sign-in refused → check the email exactly and the handed password, and that the address is http://127.0.0.1:8080/ (plain HTTP; no https). Portal page does not load → record the HTTP status and stop."
  },
  "dataLabNote": "Not available. There is no Data Lab action for A13 and nothing here needs preparing; the vault and backup records already exist. Use By hand only. The Data Lab page lists only Case A preparation, Case A reset and the Case B lookup; do not expect or invent an A13 button. This is a static note, not a switch or button: A13 renders no By hand or Data Lab (quick) controls.",
  "readyWhen": "signed in at http://127.0.0.1:8080/, and opening both direct links http://127.0.0.1:8080/system/object-storage and http://127.0.0.1:8080/system/backups loads each page rather than redirecting to sign-in.",
  "goalHeadings": [
    "Goal 1 — Open the vault door and its evidence drawers",
    "Goal 2 — Read the time machine and the real failed delta",
    "Goal 3 — Check the proof and mark the limits"
  ],
  "walkHeading": "A13.2 The walk — three goals, six actions",
  "provedHeading": "A13.3 What you proved — and what would be a real failure",
  "provedBullets": [
    "The vault is a live encrypted service with 608 ACTIVE Live-plane objects (448 KYB_DOCUMENTS, 160 RECON_STATEMENTS), 608 active locks, 0 legal holds, 0 quarantine, 0 scrub errors and KEK version 1; it has a control record per file, an add-only access log, legal-hold and maintenance controls, and per-plane keys/paths that keep Live and Sandbox apart.",
    "The backup daemon is configured, reachable and healthy on pg-native with healthy targets and WAL archive lag 0; the newest full backups and restore drill read PASSED; a drill checks ledger parity, audit continuity and the vault's ACTIVE manifest with decrypted samples; the newest scheduled delta reads FAILED with the exact reason delta backup needs summarize_wal = on on the postgres_core cluster (it is \"off\") while full copies, drills and WAL streaming still hold; the fix is an operator PostgreSQL setting, not a tester action.",
    "The limits on this single host: the deploy control-host state backup receipt is not exposed by any product API (although DEPLOY_STATE_BACKUP_ENABLED and Google Drive mirror keys are configured in the deploy env); two-host restore drill, cross-host disaster recovery and a separate Sandbox-plane backup/drill are NOT VERIFIED."
  ],
  "realFailure": "a drill that is not PASSED (or no drill row at all) while the overview claims healthy; a vault summary hiding quarantine or scrub errors; a held or active object deleted by a hold or maintenance action; two objects from different execution planes opening under one KEK; a backup catalog reporting success while the newest full backup or drill reads FAILED; or any claim of two-host recovery that was never run. Record ids, endpoint responses and times, and stop — do not “fix” it by pressing a backup, drill or hold control yourself.",
  "endNote": "Back to [Home — the bare rail](#home) or open any outline on the wall strip."
};
