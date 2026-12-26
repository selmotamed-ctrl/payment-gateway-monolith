import type { StepContent } from "../types.ts";

export const CHAPTER10_CONTENT: Record<string, StepContent> = {
  "act02-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["maker-checker"],
    optionalDataLab: [],
    behindTheScenes: [
      "Every save on /settings/platform inserts a brand-new numbered version rather than mutating the prior row; the effective version is the highest version whose effective timestamp has passed.",
      "Secret fields (such as smtpPassword, webhookSecret, and clientSecret) are encrypted at rest, rendered as masked •••• placeholders, and never echoed in API responses or logs.",
      "Restore preview runs a read-only dry-run first and blocks Apply restore whenever any entry is invalid.",
    ],
    checks: [{
      id: "area-a14-platform-settings", kind: "system", verifierId: "area-a14-platform-settings",
      label: "Verify Platform Settings API and masking",
      description: "Confirms the Platform Settings endpoint responds cleanly without leaking stored secrets.",
      expected: "Platform Settings API responds HTTP 200 with valid versioned keys.",
    }],
    confirmations: [
      { id: "catalog-and-masking", label: "I inspected the typed editor, History diff, and confirmed stored secrets display as masked ••••." },
      { id: "backup-and-preview", label: "I tested Export summary, Export backup, and Phase 1 of Restore preview, then cancelled without applying on Live." },
      { id: "cleanup-exports", label: "I deleted the temporary exported JSON and Excel files from my local machine." },
    ],
    failureHints: [
      { symptom: "New setting or Save new version is hidden.", fix: "Platform setting writes require settings:write authority; read-only roles can still inspect Overview, Value, and History." },
      { symptom: "Apply restore stays disabled in Restore preview.", fix: "Check that Invalid is 0, Restore reason has at least 3 characters, all 4 Restore checklist items are ticked, and the immediate-version checkbox is checked." },
      { symptom: "A secret field shows a plaintext password instead of ••••.", fix: "Stop immediately and log a high-severity defect without pasting the secret into UAT Studio." },
    ],
    engineeringReference: {
      title: "Platform Settings workbench",
      lines: [
        "admin-front /settings/platform — Platform Settings (Platform settings, Flags & Policies, Communication, Notification templates, and scoped definitions tab).",
        "admin-front NewSettingDrawer, admin-front SettingDetailDrawer, admin-front PlatformSettingTypedEditor.",
        "admin-front inline dialog Export settings backup, admin-front inline dialog Export settings summary, admin-front inline dialog Restore preview.",
      ],
    },
  },
  "act02-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["checkout"],
    optionalDataLab: [],
    behindTheScenes: [
      "Checkout Help writes a new immutable version immediately on Save; there is no separate Draft vs Publish toggle.",
      "Checkout's Help & Support drawer reads summary.supportConfig directly so toggling Enable contact support off removes Contact Us from every checkout page immediately.",
    ],
    checks: [{
      id: "area-a14-platform-settings", kind: "system", verifierId: "area-a14-platform-settings",
      label: "Verify settings API responds cleanly",
      description: "Confirms Admin settings endpoints are healthy for Checkout Help inspection.",
      expected: "Settings API responds HTTP 200.",
    }],
    confirmations: [
      { id: "preview-matched", label: "I compared Checkout support settings and bilingual EN/AR FAQs against the Live preview card." },
      { id: "validation-discard", label: "I verified phone validation and Edit checklist gating, then discarded temporary edits." },
      { id: "checkout-drawer", label: "I opened Help & Support on a Sandbox checkout link and confirmed the same contacts and FAQs appeared." },
    ],
    failureHints: [
      { symptom: "Save stays disabled after editing an FAQ.", fix: "Check phone/WhatsApp fields (6–15 digits), valid email format, and tick all 4 Edit checklist boxes when checklists are enabled." },
      { symptom: "Contact Us disappeared on Checkout.", fix: "Check Enable contact support on /settings/checkout-help; re-enable it or load the previous version from Configuration version history." },
    ],
    engineeringReference: {
      title: "Checkout Help configuration",
      lines: [
        "admin-front /settings/checkout-help — Checkout Help (PUT checkoutSupport, Configuration version history).",
        "Payer surface: checkout-front CheckoutHelpDrawer (Help & Support).",
      ],
    },
  },
  "act16-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["config-registry"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-config resolves overrides strictly from narrowest to broadest scope: APPLICATION -> MERCHANT -> RAIL -> GATEWAY -> JURISDICTION -> PLATFORM -> code default.",
      "Editing a governed key returns HTTP 202 (pendingApproval: true) and routes through a CONFIG_DEFINITION_OVERRIDE maker-checker request checked by MLRO, SECURITY_ADMIN, or COMPLIANCE.",
    ],
    checks: [{
      id: "area-a14-platform-settings", kind: "system", verifierId: "area-a14-platform-settings",
      label: "Verify configuration endpoints respond",
      description: "Confirms Admin settings and configuration registry endpoints respond HTTP 200.",
      expected: "Settings API responds HTTP 200.",
    }],
    confirmations: [
      { id: "precedence-checked", label: "I tested Scope preview across PLATFORM and a narrower scope and verified deterministic fallback." },
      { id: "governance-checked", label: "I confirmed governed keys lock Propose for checker approval on and show UTC effective windows and History rollback." },
    ],
    failureHints: [
      { symptom: "Dynamic Configuration tab is missing.", fix: "Verify you opened /settings/platform and your account has settings read authority." },
      { symptom: "Edit modal rejects a custom JSON payload.", fix: "Switch off Edit raw JSON to inspect the typed schema constraints for that key." },
    ],
    engineeringReference: {
      title: "Scoped Config Registry v1",
      lines: [
        "admin-front /settings/platform?tab=config-v1 (EvolutionConfigTab).",
        "Crate & tag: pg-config, EVO-CONFIG-V1 (11 builtin keys, CONFIG_DEFINITION_OVERRIDE executed by pg-gov-exec::evolution).",
      ],
    },
  },
  "act12-s02": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["maker-checker", "approval-request"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-gov-exec executes approved changes inside a single database transaction owned by approval_actions.rs, enforcing approval:check, domain checker role, maker != checker, and system-actor refusal.",
      "There is intentionally no bulk-approve button in the UI; every approval must be reviewed individually, while bulk rejection requires a reason and checklist.",
    ],
    checks: [{
      id: "area-a08-approvals", kind: "system", verifierId: "area-a08-approvals",
      label: "Verify Approvals queue API responds",
      description: "Confirms the Approvals queue and summary endpoints respond cleanly.",
      expected: "Approvals summary and queue return HTTP 200.",
    }],
    confirmations: [
      { id: "queue-and-filters", label: "I inspected Queue health, Pending/History/All tabs, and Domain/Subject filters on /approvals." },
      { id: "diff-and-guards", label: "I opened a request drawer, compared What will change against Technical payload and identifiers, and confirmed no bulk-approve exists." },
    ],
    failureHints: [
      { symptom: "AML_CASE approvals do not appear in the list.", fix: "AML_CASE requests require confidential AML authority (COMPLIANCE, MLRO, or aml:read)." },
      { symptom: "Approve is disabled on my own request.", fix: "Expected server-side maker != checker enforcement; have an independent domain checker review it." },
    ],
    engineeringReference: {
      title: "Governance Execution Engine (33 subjects)",
      lines: [
        "Crates: pg-domain-gov (subject.rs), pg-gov-exec (lib.rs, atomic execution).",
        "Onboarding: ApprovalSubjectType JOIN_REQUEST, ApprovalSubjectType KYB_DOCUMENT.",
        "Merchant: ApprovalSubjectType MERCHANT, ApprovalSubjectType APPLICATION, ApprovalSubjectType WALLET, ApprovalSubjectType POS_TERMINAL.",
        "Finance: ApprovalSubjectType ADJUSTMENT, ApprovalSubjectType CASHOUT_REQUEST, ApprovalSubjectType COMMISSION_PROFILE, ApprovalSubjectType VELOCITY_RULE, ApprovalSubjectType GL_SHARD_REPAIR.",
        "Compliance: ApprovalSubjectType AML_CASE, ApprovalSubjectType AML_RULE, ApprovalSubjectType REPORTING_RULE, ApprovalSubjectType REPORTING_RULE_SCHEMA_BINDING, ApprovalSubjectType REGULATORY_REPORT, ApprovalSubjectType REGULATORY_REPORT_SCHEMA, ApprovalSubjectType FILING_ADAPTER.",
        "Operations & Gateway: ApprovalSubjectType OPERATOR_CASE, ApprovalSubjectType WORKER_CONTROL, ApprovalSubjectType GATEWAY_VERSION, ApprovalSubjectType GATEWAY, ApprovalSubjectType CREDENTIAL_SET, ApprovalSubjectType ROUTE_HEALTH_OVERRIDE.",
        "Security, Settings & Extra: ApprovalSubjectType USER, ApprovalSubjectType ACCESS_ROLE, ApprovalSubjectType BACKUP_POLICY, ApprovalSubjectType STORAGE_LEGAL_HOLD, ApprovalSubjectType PLATFORM_SETTING, ApprovalSubjectType FEATURE_FLAG, ApprovalSubjectType CONFIG_DEFINITION_OVERRIDE, ApprovalSubjectType REPORT_AML_BYPASS, ApprovalSubjectType BENEFICIAL_OWNER.",
      ],
    },
  },
  "act12-s03": {
    shape: "Form Walkthrough",
    estimatedMinutes: 20,
    termIds: ["emergency-ratification", "deadline-worker"],
    optionalDataLab: [
      {
        actionId: "dl-pg-backdate-emergency-ratification",
        label: "Backdate Sandbox emergency ratification deadline",
        note: "Optional Sandbox-only time shift that moves approval_requests.ratify_due_at 49 hours into the past so DeadlineWorker runs the overdue and +48h auto-lift transitions without waiting.",
      },
    ],
    behindTheScenes: [
      "Emergency suspension suspends a Sandbox merchant immediately and opens an EMERGENCY_RATIFICATION approval with a ratify_due_at timestamp.",
      "DeadlineWorker opens P1 EMERGENCY_UNRATIFIED when ratify_due_at passes, and after an additional 48-hour grace period expires the approval, restores the merchant, and opens P1 EMERGENCY_LIFTED.",
      "DeadlineWorker also tracks REPORT_OVERDUE, AML_SLA_BREACH, DISPUTE_EXPIRED, DISPUTE_RULING_OVERDUE, and Libyan business-hours CASHOUT_SLA.",
    ],
    checks: [{
      id: "area-a08-approvals", kind: "system", verifierId: "area-a08-approvals",
      label: "Verify Approvals queue API responds",
      description: "Confirms the Approvals API responds cleanly for emergency ratification monitoring.",
      expected: "Approvals summary and queue return HTTP 200.",
    }],
    confirmations: [
      { id: "emergency-created", label: "I triggered an emergency suspension in Sandbox Live Mirror and saw the merchant become SUSPENDED immediately." },
      { id: "approval-verified", label: "I found the pending EMERGENCY_RATIFICATION approval in Sandbox Approvals." },
      { id: "autolift-verified", label: "I verified the +48h auto-lift safeguard (via Sandbox backdate or clean Sandbox reinstatement) and exited back to Live." },
    ],
    failureHints: [
      { symptom: "Merchant did not lift immediately after running dl-pg-backdate-emergency-ratification.", fix: "DeadlineWorker polls periodically (up to 5 minutes). Check Runtime Workers under /system/jobs-outbox to confirm DeadlineWorker is running and not paused." },
      { symptom: "Data Lab backdate preflight reports no matching approval.", fix: "Confirm you created the emergency suspension inside Sandbox Live Mirror (/sandbox/mirror/merchants), not Live, and left it PENDING_REVIEW." },
    ],
    engineeringReference: {
      title: "Emergency ratification & DeadlineWorker",
      lines: [
        "Worker: DeadlineWorker (pg-workers/src/lifecycle_workers/deadline.rs).",
        "Case types: EMERGENCY_UNRATIFIED, EMERGENCY_LIFTED, REPORT_OVERDUE, AML_SLA_BREACH, DISPUTE_EXPIRED, DISPUTE_RULING_OVERDUE, CASHOUT_SLA.",
        "Optional Sandbox helper: dl-pg-backdate-emergency-ratification (updates approval_requests.ratify_due_at).",
      ],
    },
  },
  "act12-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["audit-log", "hash-chain", "retention"],
    optionalDataLab: [],
    behindTheScenes: [
      "AuditShipperWorker claims audit_outbox rows every 500 ms and inserts them into AUDIT_DATABASE_URL where a BEFORE INSERT trigger hash-chains every row under an advisory lock.",
      "AuditChainAnchorWorker verifies the HMAC anchor and chain daily; tampering opens P1 AUDIT_ANCHOR_INVALID, AUDIT_CHAIN_REWRITTEN, or AUDIT_CHAIN_BROKEN cases that never auto-resolve.",
      "RetentionWorker is off by default (WORKER_RETENTION_ENABLED=false), is not registered at boot unless enabled in server config, and cannot be toggled from the Admin UI.",
    ],
    checks: [{
      id: "area-a01-jobs-outbox", kind: "system", verifierId: "area-a01-jobs-outbox",
      label: "Verify Jobs, Audit Outbox, and worker telemetry",
      description: "Confirms the Audit Outbox and worker monitoring endpoints respond cleanly.",
      expected: "Jobs & Outbox health summary returns HTTP 200.",
    }],
    confirmations: [
      { id: "audit-readonly", label: "I inspected /audit-logs and the JSON diff modal and confirmed there are no edit or delete controls." },
      { id: "retention-off", label: "I confirmed RetentionWorker is default-off and cannot be enabled from the Admin UI." },
      { id: "no-tamper-cases", label: "I checked Operator Cases and confirmed zero open audit-chain tampering or report-scope violation cases." },
    ],
    failureHints: [
      { symptom: "RetentionWorker does not appear in Runtime Workers.", fix: "Expected honest boundary: WORKER_RETENTION_ENABLED defaults to false so the worker is not registered at boot." },
      { symptom: "Audit export button stays disabled.", fix: "Tick all 3 Export checklist boxes in the Export audit events dialog." },
    ],
    engineeringReference: {
      title: "Immutable audit log, hash chain & retention",
      lines: [
        "admin-front /audit-logs — Audit Log; CLI: core-rs audit (legacy-evidence, currency-mismatch, spec-hashes, scrub-legacy-notifications).",
        "Workers & sink: AuditShipperWorker, AuditChainAnchorWorker, RetentionWorker, DedicatedPostgresLogSink.",
        "Security P1 cases: AUDIT_ANCHOR_INVALID, AUDIT_CHAIN_REWRITTEN, AUDIT_CHAIN_BROKEN, REPORT_SCOPE_VIOLATION.",
        "Honest boundaries: RetentionWorker default-off; RetentionWorker cannot be enabled from the UI.",
      ],
    },
  },
};
