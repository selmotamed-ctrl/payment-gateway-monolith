import type { StepContent } from "../types.ts";

export const CHAPTER7_CONTENT: Record<string, StepContent> = {
  "act09-s01": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["payment-attempt", "attempt-reference", "inquiry", "outbox"],
    optionalDataLab: [],
    behindTheScenes: [
      "InboundInboxWorker claims inbound webhook rows every 5 seconds with a 120-second lease, deduplicates callbacks atomically, and retries up to 5 times before escalating to a P1 operator case.",
      "Attempt Step logs redact secrets and authorization headers while preserving phase, HTTP status, outcome, and latency for operations triage.",
    ],
    checks: [{
      id: "area-a05-transactions", kind: "system", verifierId: "area-a05-transactions",
      label: "Verify Admin Transactions API responds cleanly",
      description: "Confirms the cross-merchant Transactions endpoint and summary respond HTTP 200.",
      expected: "Transactions list and summary return HTTP 200.",
    }],
    confirmations: [
      { id: "attempts-and-steps", label: "I filtered Payment attempts on /transactions and inspected Overview and Gateway step logs under Diagnostics." },
      { id: "inbound-drawer", label: "I inspected a callback on Inbound webhooks and traced a matched event to its payment attempt." },
      { id: "inquiry-checklist", label: "I verified that Schedule gateway inquiry requires the 3-item checklist before dispatching." },
    ],
    failureHints: [
      { symptom: "Schedule inquiry is disabled on an attempt row.", fix: "Only inquirable non-terminal attempt statuses expose manual gateway inquiry." },
      { symptom: "Inbound webhooks page is empty on Live.", fix: "Switch to Sandbox Live Mirror (/sandbox/mirror/inbound-webhooks) where your Fake Rails Sandbox payments sent callbacks." },
    ],
    engineeringReference: {
      title: "Transactions & Inbound Events",
      lines: [
        "admin-front /sandbox/mirror/payment-links",
        "admin-front /sandbox/mirror/payment-links/:id → admin-front /sandbox/mirror/transactions/:id",
        "admin-front /sandbox/mirror/inbound-webhooks → admin-front /sandbox/mirror/inbound-webhooks/:id",
        "admin-front /payment-links → admin-front /payment-links/:id",
        "admin-front /payment-links/:id → admin-front /transactions/:id",
        "admin-front /inbound-webhooks → admin-front /inbound-webhooks/:id",
        "admin-front /transactions — Payment attempts.",
        "Callback worker: InboundInboxWorker (pg-workers/src/inbox.rs).",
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
      "operator_case_events is append-only; core-rs cases backfill updates legacy taxonomy metadata and skips existing OPENED rows so it stays idempotent.",
      "Resolving an operator case through Propose resolution routes through four-eyes checker approval before modifying attempt status or posting ledger corrections.",
    ],
    checks: [{
      id: "area-a11-operator-cases", kind: "system", verifierId: "area-a11-operator-cases",
      label: "Verify Operator Cases workbench responds",
      description: "Confirms the Operator Cases queue and summary API respond HTTP 200.",
      expected: "Operator cases summary and list endpoints respond cleanly.",
    }],
    confirmations: [
      { id: "queue-and-bulk", label: "I reviewed Operator queue health, filters, and all bulk dialogs on /operator-cases without mutating Live cases." },
      { id: "detail-and-timeline", label: "I opened one Operator Case detail and verified its Workflow bar, Propose resolution modal, and Recorded timeline." },
      { id: "inquiries-page", label: "I opened /operator-cases/inquiries and reviewed Inquiry queue health and row action checklists." },
    ],
    failureHints: [
      { symptom: "Operator Cases queue is empty on a fresh Sandbox server.", fix: "Use optional Data Lab action dl-cli-seed-case-showcase to run the idempotent backfill, or inspect Live synthetic cases." },
      { symptom: "Inquire selected reports rows will be skipped.", fix: "Expected: only attempt cases in an inquirable state are eligible for bulk gateway inquiry." },
    ],
    engineeringReference: {
      title: "Operator Cases workbench & taxonomy",
      lines: [
        "admin-front /operator-cases — Operator Cases; admin-front /operator-cases/inquiries — Gateway Inquiry Schedule; admin-front /operator-cases/:id — Operator Case {caseRef}.",
        "Bulk & inquiry dialogs: admin-front inline dialog Export operator cases, admin-front inline dialog Inquire about selected cases, admin-front inline dialog Assign selected cases, admin-front inline dialog Set state for selected cases, admin-front inline dialog Bulk inquiry result, admin-front inline dialog Schedule gateway inquiry.",
        "CLI & Data Lab: core-rs cases (backfill), dl-cli-seed-case-showcase.",
        "Attempt types & kinds: ATTEMPT_UNKNOWN, ATTEMPT_CONFLICT, ATTEMPT_LATE_SUCCESS, ATTEMPT_HELD, ATTEMPT_MANUAL_REVIEW, ATTEMPT_INBOUND_FAILURE, ATTEMPT_SUSPENSE, LEGACY_UNCLASSIFIED; OperatorCaseKind UNKNOWN, OperatorCaseKind HELD, OperatorCaseKind CONFLICT, OperatorCaseKind MISMATCH, OperatorCaseKind LATE_SUCCESS, OperatorCaseKind MANUAL_REVIEW, OperatorCaseKind UNMATCHED_STATEMENT.",
      ],
    },
  },
  "act09-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["expiry-sweeper", "expiry-housekeeping", "deadline-worker", "operator-case"],
    optionalDataLab: [],
    behindTheScenes: [
      "ExpirySweeperWorker refuses to expire attempts past point_of_no_return in AUTHORIZING/VERIFYING, moving them to UNKNOWN instead so money is never double-charged.",
      "ExpiryNoticeWorker marks expired credentials FAILING so checkout hides broken routes, and ExpiryHousekeepingWorker scrubs sealed OTPs from sent notifications after 60 minutes.",
      "Late bank confirmations route to SUSPENSE_SETTLEMENT with an automatic refund draft and P1 ATTEMPT_LATE_SUCCESS case rather than silently crediting a merchant wallet.",
    ],
    checks: [{
      id: "area-a01-jobs-outbox", kind: "system", verifierId: "area-a01-jobs-outbox",
      label: "Verify Jobs, Outbox, and worker telemetry",
      description: "Confirms the worker and outbox monitoring endpoints respond cleanly.",
      expected: "Jobs & Outbox monitoring summary returns HTTP 200.",
    }],
    confirmations: [
      { id: "workers-enabled", label: "I verified ExpirySweeperWorker, ExpiryNoticeWorker, ExpiryHousekeepingWorker, and DeadlineWorker are Enabled under Workers & Ops Health." },
      { id: "edge-cases-traced", label: "I verified how late success and amount mismatch route to operator cases and inspected Fake Rails Auto-approve async settings." },
    ],
    failureHints: [
      { symptom: "A worker shows Paused on Workers & Ops Health.", fix: "Check its Paused until timestamp and ask the test-server operator before resuming." },
    ],
    engineeringReference: {
      title: "Lifecycle, housekeeping & Fake Rails automation workers",
      lines: [
        "Core workers: ExpirySweeperWorker (5s), ExpiryNoticeWorker (1h), ExpiryHousekeepingWorker (15m), DeadlineWorker.",
        "Fake Rails loops: AutoApprovalScheduler (1s), holdSweeper (60s).",
      ],
    },
  },
  "act07-s09": {
    shape: "Form Walkthrough",
    estimatedMinutes: 25,
    termIds: ["fake-rails", "webhook", "webhook-signature", "retry-policy"],
    optionalDataLab: [
      { actionId: "dl-pg-reset-webhooks-notifs", label: "Scoped reset webhook deliveries & notification outbox" },
    ],
    behindTheScenes: [
      "WebhookDispatcher validates targets via pg-egress (no redirects, pinned DNS, host allowlist) and supports both clean Replay and Replay tampered (forged-signature-0000).",
      "Core inbound handling rejects tampered signatures without touching attempt state and handles valid duplicate payment.paid replays idempotently with zero duplicate ledger postings.",
    ],
    checks: [{
      id: "area-a12-fake-rails", kind: "system", verifierId: "area-a12-fake-rails",
      label: "Verify Fake Rails Sandbox is healthy",
      description: "Confirms Fake Rails is running in SANDBOX plane with healthy scenarios.",
      expected: "Fake Rails reports plane SANDBOX and ready true.",
    }],
    confirmations: [
      { id: "fault-restored", label: "I injected a temporary HTTP_500_GATEWAY_FAULT on Edfali, observed clean refusal, and restored Healthy baseline." },
      { id: "webhook-replayed", label: "I ran Replay (idempotent, no duplicate journal) and Replay tampered (rejected as Signature not verified) by hand in Fake Rails." },
      { id: "lypay-async", label: "I ran an asynchronous cbl_lypay payment and verified settlement via Fake Rails approval/webhook." },
    ],
    failureHints: [
      { symptom: "Subsequent Sandbox payments keep failing with HTTP 500.", fix: "Open Fake Rails /scenarios and click Reset all (or restore Healthy baseline on Edfali) immediately." },
      { symptom: "Replayed webhook does not appear in Admin Inbound webhooks.", fix: "Confirm you are viewing Sandbox Live Mirror (/sandbox/mirror/inbound-webhooks), not Live /inbound-webhooks." },
    ],
    engineeringReference: {
      title: "Fault injection, manual webhook replay & async LYPay",
      lines: [
        "Dialog: fake-rails-front WebhookDialog (Compose webhook); crate: pg-egress; dispatcher: WebhookDispatcher.",
        "Optional Sandbox helper: dl-pg-reset-webhooks-notifs.",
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
      "OutboxRelayWorker (250 ms–2 s), OutboxNotificationWorker (5 s, up to 8 attempts), and BackgroundJobWorker (2 s, up to 5 attempts) run inside pg-workers with FOR UPDATE SKIP LOCKED.",
      "Audit outbox drains separately from notifications so notification backlogs cannot stall compliance audit shipping.",
    ],
    checks: [{
      id: "area-a01-jobs-outbox", kind: "system", verifierId: "area-a01-jobs-outbox",
      label: "Verify System Jobs & Outbox API responds",
      description: "Confirms outbox, audit outbox, background jobs, and notifications telemetry return HTTP 200.",
      expected: "Jobs & Outbox summary responds HTTP 200.",
    }],
    confirmations: [
      { id: "kpis-and-outboxes", label: "I checked all KPI tiles and confirmed Transactional outbox and Audit outbox are read-only self-draining monitors." },
      { id: "retry-guards", label: "I inspected Background jobs and Notifications and verified Re-queue/Retry require a reason and 4-item Retry checklist." },
    ],
    failureHints: [
      { symptom: "Re-queue or Retry button is hidden.", fix: "Only FAILED rows show retry actions, and only for staff holding security:write authority." },
    ],
    engineeringReference: {
      title: "System Jobs & Outbox Monitor",
      lines: [
        "admin-front /system/jobs-outbox — System Jobs & Outbox; crate: pg-workers.",
        "Workers: OutboxRelayWorker, OutboxNotificationWorker, BackgroundJobWorker.",
        "Optional Sandbox helper: dl-pg-reset-jobs-inquiries.",
      ],
    },
  },
  "act16-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["service-worker", "platform-monitor"],
    optionalDataLab: [],
    behindTheScenes: [
      "Runtime worker controls allow tuning interval, batch size, concurrency, dry-run, and UTC pause deadlines for all 29 workers without restarting core-rs.",
      "Disabling, pausing, or setting dry-run on a Money critical worker without proposeApproval returns HTTP 409 WORKER_APPROVAL_REQUIRED and enforces a 24-hour WORKER_CONTROL maker-checker request.",
    ],
    checks: [{
      id: "area-a01-jobs-outbox", kind: "system", verifierId: "area-a01-jobs-outbox",
      label: "Verify Jobs & Runtime Workers endpoints respond",
      description: "Confirms operations health metrics and worker controls respond cleanly.",
      expected: "Jobs & Outbox and worker health endpoints return HTTP 200.",
    }],
    confirmations: [
      { id: "ops-health-read", label: "I reviewed the Operations KPI strip and all 29 workers under Workers & Ops Health." },
      { id: "money-critical-guard", label: "I opened Configure on a Money critical worker and confirmed the maker-checker checkbox and Pause until (UTC) controls." },
    ],
    failureHints: [
      { symptom: "Configure button is missing.", fix: "Worker control edits require settings:write or system:write authority." },
      { symptom: "Saving a pause on a Money critical worker returns HTTP 409 WORKER_APPROVAL_REQUIRED.", fix: "Expected safeguard: tick Submit as maker-checker approval when disabling or pausing so an independent checker approves it." },
    ],
    engineeringReference: {
      title: "Runtime Workers & Ops Health",
      lines: [
        "Evolution tag: EVO-WORKERS-OPS (admin-front/src/pages/system/jobs-outbox/components/RuntimeWorkersOpsTab.tsx).",
        "Endpoints: GET /v1/admin/operations/metrics, GET/PUT /internal/admin/workers/v1/:name.",
      ],
    },
  },
};
