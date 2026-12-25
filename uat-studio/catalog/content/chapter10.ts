import type { StepContent } from "../types.ts";

export const CHAPTER10_CONTENT: Record<string, StepContent> = {
  "act02-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["maker-checker"],
    optionalDataLab: [],
    behindTheScenes: [
      "Sensitive settings are masked in UI tables and never logged.",
      "Restore uses a two-phase preview so operators verify diffs before applying changes.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Platform Settings.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "settings-checked", label: "I inspected Platform Settings, typed editor drawers, and export/restore preview dialogs." },
    ],
    failureHints: [
      { symptom: "Setting appears read-only.", fix: "Platform setting updates require security write authority and checker approval." },
    ],
    engineeringReference: {
      title: "Platform Settings",
      lines: [
        "admin-front /settings/platform — Platform Settings",
        "Drawers: NewSettingDrawer, SettingDetailDrawer, PlatformSettingTypedEditor",
      ],
    },
  },
  "act02-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["checkout"],
    optionalDataLab: [],
    behindTheScenes: [
      "Checkout Help serves bilingual English/Arabic FAQs and contact info with versioned rollback.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin and Checkout portals respond HTTP 200",
      description: "Confirms both portals serve cleanly.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "help-checked", label: "I reviewed /settings/checkout-help and confirmed bilingual FAQs and rollback controls." },
    ],
    failureHints: [
      { symptom: "FAQ edit not visible in Checkout yet.", fix: "Confirm the new version was published, not left as a draft." },
    ],
    engineeringReference: {
      title: "Checkout Help settings",
      lines: [
        "admin-front /settings/checkout-help — Checkout Help",
        "Bilingual EN/AR FAQs and version rollback",
      ],
    },
  },
  "act16-s01": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["config-registry"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-config enforces typed validation and layered precedence: default < env < approved override.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for EVO-CONFIG-V1.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "config-v1", label: "I verified typed config definitions and scoped override governance." },
    ],
    failureHints: [
      { symptom: "Override rejected on save.", fix: "Check the value matches the setting's declared type and valid range." },
    ],
    engineeringReference: {
      title: "Scoped config registry",
      lines: [
        "pg-config",
        "EVO-CONFIG-V1",
      ],
    },
  },
  "act12-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["maker-checker", "approval-request"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-gov-exec enforces maker != checker server-side across all 33 ApprovalSubjectType entries in pg-domain-gov.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Approvals.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "subjects-reviewed", label: "I reviewed the 33 ApprovalSubjectType subjects and verified maker-checker enforcement." },
    ],
    failureHints: [
      { symptom: "Checker button disabled on my own request.", fix: "Expected server-side maker != checker separation." },
    ],
    engineeringReference: {
      title: "Governance execution engine",
      lines: [
        "pg-domain-gov",
        "pg-gov-exec (33 ApprovalSubjectType values)",
      ],
    },
  },
  "act12-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["emergency-ratification", "deadline-worker"],
    optionalDataLab: [
      { actionId: "dl-pg-backdate-emergency-ratification", label: "Backdate Sandbox emergency ratification deadline" },
    ],
    behindTheScenes: [
      "Emergency suspensions act immediately but DeadlineWorker auto-lifts them after +48h if unratified.",
      "dl-pg-backdate-emergency-ratification is strictly fenced to the SANDBOX database.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for deadline monitoring.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "deadline-reviewed", label: "I reviewed DeadlineWorker stages and the +48h emergency auto-lift safeguard." },
    ],
    failureHints: [
      { symptom: "Emergency action has not lifted yet after backdating.", fix: "Wait one DeadlineWorker tick (typically under a minute) and reload the approval." },
    ],
    engineeringReference: {
      title: "Emergency asymmetry & DeadlineWorker",
      lines: [
        "DeadlineWorker",
        "Data Lab: dl-pg-backdate-emergency-ratification (Sandbox only)",
      ],
    },
  },
  "act12-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["audit-log", "hash-chain", "retention"],
    optionalDataLab: [],
    behindTheScenes: [
      "AuditShipperWorker writes to DedicatedPostgresLogSink while AuditChainAnchorWorker anchors hash-chain checkpoints.",
      "RetentionWorker is default-off and cannot be enabled from the UI.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Audit Log inspection.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "audit-reviewed", label: "I inspected /audit-logs and recorded the RetentionWorker default-off boundary." },
    ],
    failureHints: [
      { symptom: "Cannot find a toggle to enable RetentionWorker.", fix: "Expected honest safety boundary: RetentionWorker cannot be enabled from the UI." },
    ],
    engineeringReference: {
      title: "Immutable audit & retention",
      lines: [
        "admin-front /audit-logs — Audit Log",
        "core-rs audit, AuditShipperWorker, AuditChainAnchorWorker, RetentionWorker, DedicatedPostgresLogSink",
      ],
    },
  },
};
