import type { StepContent } from "../types.ts";

export const CHAPTER7_CONTENT: Record<string, StepContent> = {
  "act09-s01": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["payment-attempt", "attempt-reference", "inquiry", "outbox"],
    optionalDataLab: [],
    behindTheScenes: [
      "InboundInboxWorker processes provider callbacks idempotently so duplicate webhooks never double-post ledger entries.",
      "Manual inquiries require checklist confirmation when ADMIN_SHOW_CHECKLISTS is enabled.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms the Admin portal is reachable before auditing cross-merchant transactions.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "attempts-tab", label: "I inspected the Attempts tab and opened one payment attempt detail." },
      { id: "inbound-drawer", label: "I opened Inbound Events and inspected a callback inside InboundEventDrawer." },
    ],
    failureHints: [
      { symptom: "Inquiry action is disabled on a row.", fix: "Only inquirable non-terminal statuses expose manual gateway inquiry." },
    ],
    engineeringReference: {
      title: "Transactions & Inbound Events",
      lines: [
        "admin-front /transactions — Transactions",
        "admin-front InboundEventDrawer",
        "Worker: InboundInboxWorker",
      ],
    },
  },
  "act09-s03": {
    shape: "Investigation",
    estimatedMinutes: 25,
    termIds: ["operator-case", "inquiry", "audit-log"],
    optionalDataLab: [
      { actionId: "dl-cli-seed-case-showcase", label: "Backfill operator cases / showcase fixtures" },
    ],
    behindTheScenes: [
      "operator_case_events is append-only; core-rs cases backfill skips existing OPENED events so it stays idempotent.",
      "Each case type maps to an OperatorCaseKind that determines which evidence and actions appear in the detail view.",
    ],
    checks: [{
      id: "area-a11-operator-cases", kind: "system", verifierId: "area-a11-operator-cases",
      label: "Verify operator cases workbench responds",
      description: "Confirms the Operator Cases queue and summary API are healthy.",
      expected: "Operator cases summary and list endpoints respond cleanly.",
    }],
    confirmations: [
      { id: "queue-checked", label: "I reviewed the Operator Cases summary counts, filters, and bulk action dialogs." },
      { id: "detail-checked", label: "I opened one Operator Case detail and verified its append-only event timeline." },
      { id: "inquiries-checked", label: "I opened Gateway Inquiry Schedule and inspected the Schedule gateway inquiry dialog." },
    ],
    failureHints: [
      { symptom: "Operator Cases queue is empty on a fresh test server.", fix: "Use the optional Data Lab action dl-cli-seed-case-showcase to run the idempotent backfill." },
    ],
    engineeringReference: {
      title: "Operator Cases workbench",
      lines: [
        "admin-front /operator-cases — Operator Cases",
        "admin-front /operator-cases/inquiries — Gateway Inquiry Schedule",
        "admin-front /operator-cases/:id — Operator Case {caseRef}",
        "CLI: core-rs cases (append-only backfill)",
      ],
    },
  },
  "act09-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["expiry-sweeper", "expiry-housekeeping", "deadline-worker", "operator-case"],
    optionalDataLab: [],
    behindTheScenes: [
      "Five scheduled workers handle expiry sweeps, reminder notices, housekeeping, auto-approvals, and aged holds automatically.",
      "Late success and amount mismatches never silently overwrite ledger truth; they route through typed operator cases.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable to inspect worker heartbeats.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "workers-checked", label: "I verified heartbeats for ExpirySweeperWorker, ExpiryNoticeWorker, ExpiryHousekeepingWorker, AutoApprovalScheduler, and holdSweeper." },
      { id: "edge-cases-understood", label: "I confirmed late-success and amount-mismatch outcomes route to operator review." },
    ],
    failureHints: [
      { symptom: "A worker heartbeat looks stale.", fix: "Check Runtime Workers under /system/jobs-outbox to confirm the worker is not paused." },
    ],
    engineeringReference: {
      title: "Lifecycle & housekeeping workers",
      lines: [
        "ExpirySweeperWorker, ExpiryNoticeWorker, ExpiryHousekeepingWorker",
        "AutoApprovalScheduler, holdSweeper",
      ],
    },
  },
  "act07-s09": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["fake-rails", "webhook", "webhook-signature", "retry-policy"],
    optionalDataLab: [
      { actionId: "dl-pg-reset-webhooks-notifs", label: "Scoped reset webhook deliveries & notification outbox" },
    ],
    behindTheScenes: [
      "pg-egress enforces outbound policy, timeouts, and safe headers for every external webhook call.",
      "WebhookDispatcher tracks each attempt so failures retry with backoff and eventually park rather than looping forever.",
    ],
    checks: [{
      id: "area-a12-fake-rails", kind: "system", verifierId: "area-a12-fake-rails",
      label: "Verify Fake Rails Sandbox is healthy",
      description: "Confirms Fake Rails is running in SANDBOX plane with scenarios available.",
      expected: "Fake Rails reports plane SANDBOX and ready true.",
    }],
    confirmations: [
      { id: "fault-injected", label: "I tested a temporary Fake Rails fault and restored the Healthy baseline preset." },
      { id: "webhook-replayed", label: "I replayed a webhook via WebhookDialog and verified idempotent handling." },
    ],
    failureHints: [
      { symptom: "Subsequent payments keep timing out.", fix: "Restore the Healthy baseline preset in Fake Rails immediately." },
    ],
    engineeringReference: {
      title: "Fault injection & webhooks",
      lines: [
        "fake-rails-front WebhookDialog",
        "pg-egress",
        "WebhookDispatcher",
        "Optional Data Lab: dl-pg-reset-webhooks-notifs",
      ],
    },
  },
  "act02-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["service-worker", "outbox", "outbox-relay", "audit-log"],
    optionalDataLab: [
      { actionId: "dl-pg-reset-jobs-inquiries", label: "Scoped reset background jobs & inquiry schedules" },
    ],
    behindTheScenes: [
      "OutboxRelayWorker, OutboxNotificationWorker, and BackgroundJobWorker run inside the shared pg-workers crate.",
      "Audit Outbox drains independently of notifications so traffic spikes never block compliance auditing.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for System Jobs & Outbox inspection.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "tabs-reviewed", label: "I inspected Outbox, Audit Outbox, Jobs, Notifications, and Runtime Workers tabs." },
      { id: "checklist-seen", label: "I confirmed requeue/retry actions require ReasonModal and checklists." },
    ],
    failureHints: [
      { symptom: "Requeue button is disabled.", fix: "Only failed/parked rows can be requeued by a user holding security write authority." },
    ],
    engineeringReference: {
      title: "System Jobs & Outbox",
      lines: [
        "admin-front /system/jobs-outbox — System Jobs & Outbox",
        "pg-workers: OutboxRelayWorker, OutboxNotificationWorker, BackgroundJobWorker",
        "Optional Data Lab: dl-pg-reset-jobs-inquiries",
      ],
    },
  },
  "act16-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["service-worker", "platform-monitor"],
    optionalDataLab: [],
    behindTheScenes: [
      "EVO-WORKERS-OPS exposes pause/resume toggles and tick metrics per worker without restarting core-rs.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Runtime Workers inspection.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "ops-tab", label: "I inspected the Runtime Workers tab and verified every critical worker is RUNNING." },
    ],
    failureHints: [
      { symptom: "Pause or Resume is hidden.", fix: "Confirm your account holds worker-operations write authority." },
    ],
    engineeringReference: {
      title: "Runtime workers ops",
      lines: [
        "EVO-WORKERS-OPS",
        "admin-front/src/pages/system/jobs-outbox/components/RuntimeWorkersOpsTab.tsx",
      ],
    },
  },
};
