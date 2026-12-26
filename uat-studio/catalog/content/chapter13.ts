import type { StepContent } from "../types.ts";

export const CHAPTER13_CONTENT: Record<string, StepContent> = {
  "act15-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["backup", "wal", "pitr"],
    optionalDataLab: [],
    behindTheScenes: [
      "backup-daemon-rs runs scratch PITR restore drills with SCRATCH_SAFETY_CONF (archive_mode=off, primary_conninfo='') and signs an HMAC report proving 4 invariants: double-entry zero drift, sharded balance parity, SHA-256 audit hash chain, and object storage parity.",
      "pg-native delta backups check SHOW summarize_wal; and fail explicitly when summarize_wal is off or no prior full backup exists.",
    ],
    checks: [
      {
        id: "a13-backup-overview", kind: "system", verifierId: "a13-backup-overview",
        label: "Verify backup daemon and WAL archiving health",
        description: "Confirms backup management is configured, daemonReachable is true, overall health is ok, and WAL archiving is healthy.",
        expected: "Backup overview reports configured, daemon reachable, healthy, and WAL archive healthy.",
      },
      {
        id: "a13-delta-status", kind: "system", verifierId: "a13-delta-status",
        label: "Verify delta backup status and summarize_wal reporting",
        description: "Reads the honest delta-backup readiness state from the backup daemon.",
        expected: "Delta status reports clearly without hiding a missing summarize_wal prerequisite.",
      },
      {
        id: "a13-restore-drill", kind: "system", verifierId: "a13-restore-drill",
        label: "Verify latest scratch PITR restore drill report",
        description: "Reads the most recent signed scratch restore drill result and invariant checks.",
        expected: "Latest restore drill invariants are reported accurately.",
      },
    ],
    confirmations: [
      { id: "backups-kpis", label: "I verified WAL archive lag, Daemon status, Storage targets, Backup schedule, and Latest restore drill invariants on /system/backups." },
      { id: "dialogs-and-wal", label: "I inspected Run backup now, Run restore drill, and four-eyes Edit backup policy, and recorded the summarize_wal delta boundary." },
    ],
    failureHints: [
      { symptom: "Delta backup fails with summarize_wal error.", fix: "Expected honest boundary when PostgreSQL summarize_wal is off; full backups continue normally until summarize_wal = on is enabled." },
      { symptom: "Run backup now / Run restore drill buttons are disabled.", fix: "Check Daemon status is Reachable and your account holds security:write authority." },
    ],
    engineeringReference: {
      title: "Backup Management & Scratch PITR Drills",
      lines: [
        "admin-front /system/backups — Backup management; daemon: backup-daemon-rs.",
        "Dialogs: admin-front inline dialog Run backup now, admin-front inline dialog Run restore drill, admin-front inline dialog Edit backup policy.",
        "Honest boundary: Delta backup fails when PostgreSQL summarize_wal is off.",
      ],
    },
  },
  "act15-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["wal", "pitr"],
    optionalDataLab: [],
    behindTheScenes: [
      "Standalone wal-fetch retrieves plaintext WAL from local or S3 targets atomically (temp file + fsync + rename), while backup-daemon-rs wal-fetch decrypts pg-native encrypted WAL.",
      "pgctl state drill runs an 8-point encrypted bundle verification in a 0700 scratch directory; pgctl db switchover/failover default to dry-run and require explicit --execute.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack and WAL archiving health",
      description: "Confirms live services and WAL archiving are healthy.",
      expected: "Stack and WAL archive health checks report ok.",
    }],
    confirmations: [
      { id: "walfetch-contract", label: "I verified wal-fetch safety behavior (atomic fetch, unsafe name/scheme refusal) and the encrypted pg-native distinction." },
      { id: "state-and-db", label: "I reviewed pgctl state list/drill (8-point verification) and confirmed pgctl db switchover/failover default to dry-run." },
    ],
    failureHints: [
      { symptom: "pgctl state drill asks for DEPLOY_STATE_BACKUP_PASSPHRASE.", fix: "Supply the passphrase in your terminal environment; never bypass state backup verification or invent a placeholder." },
    ],
    engineeringReference: {
      title: "wal-fetch, pgctl state & pgctl db",
      lines: [
        "Binary: wal-fetch (backend-rs/bins/wal-fetch); encrypted replay: backup-daemon-rs wal-fetch.",
        "Commands: pgctl state (gdrive-auth|backup|drill|list|restore), pgctl db (switchover|failover).",
      ],
    },
  },
  "act15-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["object-storage", "legal-hold"],
    optionalDataLab: [],
    behindTheScenes: [
      "object-storage-daemon-rs isolates Live and Sandbox blobs into separate roots with per-plane mTLS client CN ACLs (OBJECT_STORAGE_CLIENT_PLANES) and pgos2 framed AES-256-GCM encryption.",
      "Placing a legal hold prevents purge immediately; lifting a legal hold requires four-eyes STORAGE_LEGAL_HOLD approval (HTTP 202) and ObjectStorageMaintenanceWorker runs maintenance every 60 seconds.",
    ],
    checks: [
      {
        id: "a13-vault-summary", kind: "system", verifierId: "a13-vault-summary",
        label: "Verify Object & Asset Storage vault summary and health",
        description: "Confirms object-storage-daemon-rs is reachable over mTLS and reports healthy summary counters.",
        expected: "Vault summary returns HTTP 200 with health.ok true.",
      },
      {
        id: "a13-vault-controls", kind: "system", verifierId: "a13-vault-controls",
        label: "Verify vault maintenance and legal-hold endpoints",
        description: "Confirms object explorer, quarantine queue, and access audit endpoints respond cleanly.",
        expected: "Vault inspection endpoints respond HTTP 200 without leaking ciphertext or keys.",
      },
      {
        id: "a13-limits", kind: "system", verifierId: "a13-limits",
        label: "Verify vault limits and namespace configuration",
        description: "Confirms storage limits and KEK metadata are configured cleanly.",
        expected: "Vault limits and active KEK version are reported.",
      },
    ],
    confirmations: [
      { id: "vault-tabs", label: "I inspected all 4 tabs on /system/object-storage (Cluster & daemon health, Object explorer, Quarantine & AV queue, Access audit trail)." },
      { id: "hold-and-mtls", label: "I verified zero plaintext secrets in the Storage object drawer and inspected the four-eyes Legal-hold lift gate." },
    ],
    failureHints: [
      { symptom: "Object storage probe fails with TLS handshake error.", fix: "object-storage-daemon-rs requires a plane-authorized mTLS client certificate; verify credentials under /etc/pg/credentials." },
    ],
    engineeringReference: {
      title: "Object & Asset Storage Vault (pgos2 + mTLS)",
      lines: [
        "admin-front /system/object-storage — Object & Asset Storage; daemon: object-storage-daemon-rs.",
        "Crates & worker: pg-crypto, pg-objstore, ObjectStorageMaintenanceWorker.",
      ],
    },
  },
  "act15-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["platform-monitor", "operator-case"],
    optionalDataLab: [],
    behindTheScenes: [
      "PlatformMonitorWorker evaluates up to 14 checks every 60 seconds (15 s timeout per check), deduplicates open cases by platform.<check>[:<key>], appends [CLEARED] on recovery, and rehydrates state from operator_cases across restarts.",
      "Six checks (audit_outbox_age, kyb_scan_backlog, cert_expiry, redis_unreachable, stale_unknown, backup) register only when their optional dependency is configured.",
    ],
    checks: [{
      id: "area-a11-operator-cases", kind: "system", verifierId: "area-a11-operator-cases",
      label: "Verify Operator Cases workbench responds",
      description: "Confirms monitor-raised operator cases can be queried cleanly.",
      expected: "Operator cases summary and queue respond HTTP 200.",
    }],
    confirmations: [
      { id: "monitor-running", label: "I confirmed PlatformMonitorWorker is Enabled under Workers & Ops Health." },
      { id: "monitor-14-and-boundary", label: "I reviewed all 14 checks, verified platform.<check> case categories in /operator-cases, and recorded the 6 conditional checks." },
    ],
    failureHints: [
      { symptom: "One of the six conditional checks does not report.", fix: "Six PlatformMonitor checks register only when their optional dependency is configured; verify whether that dependency is enabled on this host." },
    ],
    engineeringReference: {
      title: "PlatformMonitorWorker — 14 Checks & 23 Case Types",
      lines: [
        "Worker: PlatformMonitorWorker; boundary: Six PlatformMonitor checks register only when dependencies are configured.",
        "Checks: PlatformMonitor check worker_stale, PlatformMonitor check checkpoint_stale, PlatformMonitor check outbox_age, PlatformMonitor check audit_outbox_age, PlatformMonitor check background_job_age, PlatformMonitor check kyb_scan_backlog, PlatformMonitor check journal_default_rows, PlatformMonitor check cert_expiry, PlatformMonitor check redis_unreachable, PlatformMonitor check stale_unknown, PlatformMonitor check refund_unscheduled, PlatformMonitor check backup, PlatformMonitor check communication, PlatformMonitor check object_storage.",
        "Case types: BACKUP_FAILED, BACKUP_DAEMON, BACKUP_UNHEALTHY, BACKUP_WAL_LAG, BACKUP_STALE, BACKUP_DRILL_FAILED, BACKUP_DRILL_STALE, BACKUP_ALERT, WORKER_STALE, CHECKPOINT_STALE, OUTBOX_AGE, AUDIT_OUTBOX_AGE, BACKGROUND_JOB_AGE, KYB_SCAN_BACKLOG, JOURNAL_DEFAULT_ROWS, CERT_EXPIRY, REDIS_UNREACHABLE, STALE_UNKNOWN_BACKLOG, REFUND_UNSCHEDULED, OBJECT_STORAGE, MONITOR_CHECK_FAILED, PLATFORM_ALERT, COMMUNICATION_UNCONFIGURED.",
      ],
    },
  },
  "act15-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["synthetic-seed"],
    optionalDataLab: [
      { actionId: "dl-cli-db-seed", label: "Core base seed" },
      { actionId: "dl-cli-seed-synthetic-compact", label: "Multi-year synthetic seeder COMPACT" },
    ],
    behindTheScenes: [
      "core-rs seed synthetic enforces 5 independent safety layers (non-production + TESTING_SERVER, pg-provider-policy EMULATED, Fake Rails enabled, DB plane + host allowlist, and live Fake Rails seeder handshake) before inserting a single row.",
      "Completion markers make re-running the same --seed-key an idempotent no-op.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health on Sandbox test server",
      description: "Confirms Sandbox plane is active and healthy.",
      expected: "Sandbox plane reports SANDBOX and ready true.",
    }],
    confirmations: [
      { id: "seeders-previewed", label: "I ran Preflight and Preview on dl-cli-db-seed and dl-cli-seed-synthetic-compact and confirmed their Sandbox plane fence." },
      { id: "five-layer-gate", label: "I reviewed all 5 core-rs seed subcommands and verified the 5-layer production refusal gate." },
    ],
    failureHints: [
      { symptom: "Synthetic seeder skips inserting rows when re-run.", fix: "Expected: its completion marker prevents duplicate data for the same seedKey." },
      { symptom: "CLI returns SEEDER_BLOCKED_PRODUCTION.", fix: "Expected Layer 1 safety refusal whenever ENVIRONMENT=production." },
    ],
    engineeringReference: {
      title: "core-rs seed & 5-Layer Production Safety Gate",
      lines: [
        "CLI: core-rs seed (base|sandbox-providers|testing-live-providers (alias testing-live-emulators)|fake-rails|synthetic).",
        "Optional Sandbox Data Lab actions: dl-cli-db-seed, dl-cli-seed-synthetic-compact.",
      ],
    },
  },
  "act16-s07": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["mtls", "jwks"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-mtls enforces exact channel CN allow-lists on every /internal/* route and fails closed on unlisted paths.",
      "GET /internal/auth/jwks.json serves public Ed25519 OKP keys over mTLS while private seeds stay locked in systemd LoadCredential with plane-separated Sandbox derivation.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify edge-to-core mTLS health",
      description: "Confirms all three edges reach core-rs over mTLS cleanly.",
      expected: "All three edge /health probes return ok.",
    }],
    confirmations: [
      { id: "mtls-probes", label: "I verified edge-to-core and vault mTLS health on /glossary and via Check Now." },
      { id: "jwks-public-only", label: "I verified the pg-mtls channel CN allow-list and confirmed /internal/auth/jwks.json requires mTLS and exposes only public Ed25519 keys." },
    ],
    failureHints: [
      { symptom: "Calling /internal/auth/jwks.json without a client certificate fails TLS handshake.", fix: "Expected mTLS enforcement: only allowlisted channel certificates may read internal JWKS." },
    ],
    engineeringReference: {
      title: "Internal Ed25519 JWKS Over mTLS",
      lines: [
        "Crate & tag: pg-mtls (allowed_channel_cns), EVO-JWKS (GET /internal/auth/jwks.json, SESSION_SIGNING_V2_ENABLED).",
        "Session signing: pg-domain-auth/src/session_v2.rs (EdDSA + dual_accept rolling cutover).",
      ],
    },
  },
  "act18-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["verification-runner", "mtls"],
    optionalDataLab: [],
    behindTheScenes: [
      "ReplicaRouter (PostgresReplicaReadStore parity) monitors replay lag every 150 ms, marks a replica unhealthy after 2 consecutive failures, supports AtLeastLsn read-after-write, and falls back transparently to primary.",
      "vr-live-shadow-smoke launches 5 release binaries against scratch PostgreSQL, scratch Redis, and a temporary internal CA to prove all 32 health, mTLS/auth guard, admin, merchant, checkout, and vault checks without touching Live.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health",
      description: "Confirms deployed core, edges, and supporting daemons are healthy.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "replica-and-handover", label: "I reviewed PostgresReplicaReadStore fallback, pg-upstream path confinement, and pgctl workers handover." },
      { id: "live-shadow-32", label: "I ran or inspected vr-live-shadow-smoke (32/32 matrix) on /signoff." },
    ],
    failureHints: [
      { symptom: "vr-live-shadow-smoke preflight fails on /signoff.", fix: "Verify UAT_LIVE_SHADOW_ADMIN_URL, UAT_LIVE_SHADOW_REDIS_URL, and packaged release binaries are configured on this host." },
    ],
    engineeringReference: {
      title: "Replica Read Store, pg-upstream & Live-Shadow Smoke",
      lines: [
        "Crates & store: pg-db (replica.rs / PostgresReplicaReadStore), pg-upstream (UpstreamPool, AttemptLoop, assert_core_path).",
        "CLI & runner: pgctl workers handover, vr-live-shadow-smoke (32/32 matrix in backend-rs/tools/live/run.ts).",
      ],
    },
  },
};
