import type { StepContent } from "../types.ts";

export const CHAPTER13_CONTENT: Record<string, StepContent> = {
  "act15-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["backup", "wal", "pitr"],
    optionalDataLab: [],
    behindTheScenes: [
      "backup-daemon-rs coordinates physical backups, WAL archiving, and 4-invariant scratch PITR restore drills.",
      "Delta backups require PostgreSQL summarize_wal to be enabled.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack and backup health flags",
      description: "Confirms backup configured, daemonReachable, healthy, and walArchiveHealthy are true.",
      expected: "Backup health flags all report true.",
    }],
    confirmations: [
      { id: "backups-checked", label: "I reviewed /system/backups, its three dialogs, and recorded the summarize_wal boundary." },
    ],
    failureHints: [
      { symptom: "Delta backup fails.", fix: "Check whether PostgreSQL summarize_wal is off; full backups continue normally." },
    ],
    engineeringReference: {
      title: "Backups & PITR",
      lines: [
        "admin-front /system/backups — Backup management",
        "Daemon: backup-daemon-rs",
      ],
    },
  },
  "act15-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["wal", "pitr"],
    optionalDataLab: [],
    behindTheScenes: [
      "wal-fetch retrieves archived WAL segments safely during PITR recovery.",
      "pgctl state restore recovers deploy.hydrated.env, pki/, and known_hosts with strict 0600/0700 permissions.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health before recovery audit",
      description: "Confirms live services and WAL archiving are healthy.",
      expected: "WAL archive healthy reports true.",
    }],
    confirmations: [
      { id: "walfetch-checked", label: "I verified wal-fetch availability and reviewed pgctl state/db safety rules." },
    ],
    failureHints: [
      { symptom: "State restore asks for passphrase.", fix: "Provide DEPLOY_STATE_BACKUP_PASSPHRASE; never bypass backup verification." },
    ],
    engineeringReference: {
      title: "wal-fetch & pgctl state/db",
      lines: [
        "Binary: wal-fetch",
        "Commands: pgctl state list/restore, pgctl db switchover/failover",
      ],
    },
  },
  "act15-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["object-storage", "legal-hold"],
    optionalDataLab: [],
    behindTheScenes: [
      "object-storage-daemon-rs serves encrypted objects over mTLS using pg-crypto and pg-objstore.",
      "ObjectStorageMaintenanceWorker enforces legal holds so held objects cannot be deleted.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify object-storage health",
      description: "Confirms object storage summary health.ok is true.",
      expected: "Object storage health reports ok.",
    }],
    confirmations: [
      { id: "vault-checked", label: "I inspected /system/object-storage and confirmed zero plaintext secrets appear." },
    ],
    failureHints: [
      { symptom: "Object storage health fails.", fix: "Verify object-storage-daemon-rs and its mTLS client certificate." },
    ],
    engineeringReference: {
      title: "Object & Asset Storage Vault",
      lines: [
        "admin-front /system/object-storage — Object & Asset Storage",
        "Daemon/crates: object-storage-daemon-rs, pg-crypto, pg-objstore, ObjectStorageMaintenanceWorker",
      ],
    },
  },
  "act15-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["platform-monitor", "operator-case"],
    optionalDataLab: [],
    behindTheScenes: [
      "PlatformMonitorWorker executes up to 14 autonomous checks; 6 register only when their optional dependency is configured.",
    ],
    checks: [{
      id: "area-a11-operator-cases", kind: "system", verifierId: "area-a11-operator-cases",
      label: "Verify operator cases workbench responds",
      description: "Confirms monitor-raised operator cases can be queried cleanly.",
      expected: "Operator cases summary responds HTTP 200.",
    }],
    confirmations: [
      { id: "monitor-14", label: "I reviewed all 14 PlatformMonitor checks and confirmed conditional dependency registration." },
    ],
    failureHints: [
      { symptom: "A conditional check is absent.", fix: "Six checks register only when their optional dependency is configured." },
    ],
    engineeringReference: {
      title: "PlatformMonitorWorker",
      lines: [
        "Worker: PlatformMonitorWorker (14 checks)",
        "Boundary: Six PlatformMonitor checks register only when dependencies are configured",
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
      "core-rs seed refuses to run in production via a 5-layer safety gate.",
      "Synthetic history is durable Sandbox-only data protected by a completion marker.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health on Sandbox test server",
      description: "Confirms Sandbox plane is active and healthy.",
      expected: "Sandbox plane reports SANDBOX and ready true.",
    }],
    confirmations: [
      { id: "seed-gates", label: "I reviewed all 5 core-rs seed modes and the 5-layer production safety gate." },
    ],
    failureHints: [
      { symptom: "Synthetic seeder skips re-running.", fix: "Expected: its completion marker prevents duplicate runs for the same seedKey." },
    ],
    engineeringReference: {
      title: "Synthetic Seeder",
      lines: [
        "CLI: core-rs seed (base|sandbox-providers|testing-live-providers|fake-rails|synthetic)",
        "Data Lab: dl-cli-db-seed, dl-cli-seed-synthetic-compact",
      ],
    },
  },
  "act16-s07": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["mtls", "jwks"],
    optionalDataLab: [],
    behindTheScenes: [
      "Internal Ed25519 JWKS keys are served exclusively over mTLS; edge services never receive DATABASE_URL or KMS_MASTER_KEY.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify edge-to-core mTLS health",
      description: "Confirms all three edges reach core-rs over mTLS.",
      expected: "All three edge /health probes return ok.",
    }],
    confirmations: [
      { id: "jwks-ok", label: "I verified mTLS connectivity and Ed25519 JWKS key isolation." },
    ],
    failureHints: [
      { symptom: "mTLS handshake error.", fix: "Verify certificate validity and CN matching via pgctl pki verify." },
    ],
    engineeringReference: {
      title: "Internal Ed25519 JWKS over mTLS",
      lines: [
        "pg-mtls",
        "EVO-JWKS",
      ],
    },
  },
  "act18-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["verification-runner", "mtls"],
    optionalDataLab: [],
    behindTheScenes: [
      "vr-live-shadow-smoke validates release candidates against scratch databases and Redis without touching Live.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health",
      description: "Confirms core, edges, and supporting daemons are healthy.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "shadow-checked", label: "I reviewed PostgresReplicaReadStore, pg-upstream, and vr-live-shadow-smoke." },
    ],
    failureHints: [
      { symptom: "vr-live-shadow-smoke preflight fails.", fix: "Check UAT_LIVE_SHADOW_* configuration on the test server." },
    ],
    engineeringReference: {
      title: "Replica read store & live-shadow smoke",
      lines: [
        "pg-db, pg-upstream, PostgresReplicaReadStore",
        "Runner: vr-live-shadow-smoke",
      ],
    },
  },
};
