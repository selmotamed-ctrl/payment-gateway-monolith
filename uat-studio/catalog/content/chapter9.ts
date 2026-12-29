import type { StepContent } from "../types.ts";

export const CHAPTER9_CONTENT: Record<string, StepContent> = {
  "act07-s10": {
    shape: "Form Walkthrough",
    estimatedMinutes: 20,
    termIds: ["refund", "clearing", "statement", "fake-rails"],
    optionalDataLab: [
      { actionId: "dl-fr-generate-statement", label: "Generate Fake Rails clearing statement" },
      { actionId: "dl-fr-settle-clearing", label: "Settle Fake Rails clearing batch" },
    ],
    behindTheScenes: [
      "reserve_sandbox_refund_in_conn enforces cumulative settled-amount caps atomically and returns HTTP 409 REFUND_EXCEEDS_SETTLED_AMOUNT before writing any journal entry.",
      "Fake Rails clearing statement generation and pool settlement operate strictly on the SANDBOX plane.",
    ],
    checks: [{
      id: "area-a12-fake-rails", kind: "system", verifierId: "area-a12-fake-rails",
      label: "Verify Fake Rails Sandbox is healthy",
      description: "Confirms Fake Rails is running in SANDBOX plane before refund and clearing tests.",
      expected: "Fake Rails reports plane SANDBOX and ready true.",
    }],
    confirmations: [
      { id: "refund-5", label: "I refunded 5.000 LYD on a 25.000 LYD Sandbox payment and confirmed Refundable dropped to 20.000 LYD." },
      { id: "over-refund-refused", label: "I tried refunding 25.000 LYD and confirmed the over-refund was refused with zero new ledger entry." },
      { id: "clearing-done", label: "I generated a Fake Rails clearing statement and settled the Sandbox clearing pool." },
    ],
    failureHints: [
      { symptom: "Refund button is disabled on /portal/sandbox/payments/:id.", fix: "Confirm the Sandbox payment status is SUCCEEDED and has remaining Refundable balance." },
      { symptom: "Clearing tab shows zero pending pool balance.", fix: "Make sure you completed a fresh Sandbox Edfali payment before running Settle pools." },
    ],
    engineeringReference: {
      title: "Sandbox refund & Fake Rails clearing",
      lines: [
        "Merchant: /portal/sandbox/payments/:id (Refund sandbox payment, 409 REFUND_EXCEEDS_SETTLED_AMOUNT).",
        "Fake Rails: /statements & Admin /sandbox/fake-rails (Clearing tab); optional Data Lab: dl-fr-generate-statement, dl-fr-settle-clearing.",
      ],
    },
  },
  "act16-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["feature-flag", "retry-policy", "libyan-business-calendar"],
    optionalDataLab: [],
    behindTheScenes: [
      "Flags & Policies on /settings/platform evaluates feature flags deterministically (deny list > allow list > rollout %), clamps retry jitter to 0..50%, and updates runtime behavior without restarting core-rs.",
      "Regional calendar overrides drive the Libyan business calendar (Sunday–Thursday workweek in Africa/Tripoli UTC+2), overriding weekday masks for holidays and special workdays.",
    ],
    checks: [{
      id: "area-a14-platform-settings", kind: "system", verifierId: "area-a14-platform-settings",
      label: "Verify Admin settings endpoints respond",
      description: "Confirms Admin settings and evolution policy endpoints are reachable.",
      expected: "Settings API responds HTTP 200.",
    }],
    confirmations: [
      { id: "flags-evaluated", label: "I ran Feature flag preview and inspected Configure rules (rollout %, planes, allow/deny lists, UTC windows)." },
      { id: "retry-and-calendar", label: "I inspected Retry policies and the Add holiday / override dialog for the Libyan business calendar." },
    ],
    failureHints: [
      { symptom: "Configure, Edit, or Add holiday / override buttons are hidden.", fix: "Mutating flags, retry policies, and calendar overrides requires settings:write authority." },
    ],
    engineeringReference: {
      title: "Feature Flags, Retry Policies & Regional Calendar",
      lines: [
        "admin-front /settings/platform?tab=flags-policies (EvolutionFlagsPoliciesTab).",
        "Evolution tags: EVO-FLAGS, EVO-POLICIES (routes/admin_evolution.rs).",
      ],
    },
  },
  "act11-s01": {
    shape: "Form Walkthrough",
    estimatedMinutes: 15,
    termIds: ["payout-cashout", "statement", "merchant-wallet"],
    optionalDataLab: [],
    behindTheScenes: [
      "The Request Cash-Out dialog generates one idempotencyKey (cashout-<uuid>) per dialog open and reuses it on retries so double-clicks or slow responses never create duplicate payouts.",
      "The backend hashes the submitted bank destination and requires it to match the merchant's KYB-verified payout account (403 CASHOUT_DESTINATION_NOT_VERIFIED otherwise).",
    ],
    checks: [{
      id: "area-a07-cashouts", kind: "system", verifierId: "area-a07-cashouts",
      label: "Verify Cash-Outs API responds cleanly",
      description: "Confirms the Cash-Outs service endpoints respond HTTP 200.",
      expected: "Cash-Outs endpoints return HTTP 200.",
    }],
    confirmations: [
      { id: "statements-exported", label: "I inspected /portal/statements, checked Opening/Closing balances, and verified Excel export." },
      { id: "cashout-validated", label: "I opened Request Cash-Out, tested invalid amount rejection, and verified KYB destination & idempotency protections." },
    ],
    failureHints: [
      { symptom: "Request Cash-Out button is missing.", fix: "Sign in as a MERCHANT_ADMIN or user holding cashout:request." },
      { symptom: "Cash-out submission returns HTTP 403 CASHOUT_PAYOUT_ACCOUNT_NOT_VERIFIED or CASHOUT_DESTINATION_NOT_VERIFIED.", fix: "Expected safeguard: payouts are only permitted to the merchant's KYB-verified bank destination." },
    ],
    engineeringReference: {
      title: "Merchant Statements & Cash-Outs",
      lines: [
        "merchant-front /portal/statements — Statements; merchant-front /portal/cashouts — Cash-Outs.",
        "Dialog: merchant-front inline dialog Request Cash-Out (Sandbox Mirror: /portal/sandbox/mirror/statements, /portal/sandbox/mirror/cashouts).",
      ],
    },
  },
  "act11-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["payout-cashout", "maker-checker", "libyan-business-calendar"],
    optionalDataLab: [],
    behindTheScenes: [
      "Approving a pending cash-out verifies active merchant/wallet and zero open AML cases (409 CASHOUT_AML_HOLD), nets merchant-direct commission under wallet lock, and posts Dr MERCHANT_WALLET / Cr TREASURY.",
      "Cash-out SLAs run on the 24-hour Libyan business calendar (Sunday–Thursday, Africa/Tripoli), sending reminders at 75% and opening CASHOUT_SLA cases at 100%/200%.",
    ],
    checks: [{
      id: "area-a07-cashouts", kind: "system", verifierId: "area-a07-cashouts",
      label: "Verify Admin Cash-Outs queue responds",
      description: "Confirms the Admin Cash-Outs queue and summary endpoints respond HTTP 200.",
      expected: "Admin Cash-Outs queue returns HTTP 200.",
    }],
    confirmations: [
      { id: "cashout-queue-read", label: "I inspected Cash-out health, Open/History/All tabs, and a cash-out detail page on /cashouts." },
      { id: "finance-decision-read", label: "I inspected the Finance decision modal (4-item Process checklist, Approve vs Reject) and Libyan business-hours SLA rules." },
    ],
    failureHints: [
      { symptom: "Process button is disabled or missing.", fix: "Only PENDING cash-outs can be processed, and only by finance staff holding cashout:review." },
      { symptom: "Approve cash-out returns HTTP 409 CASHOUT_AML_HOLD.", fix: "Expected safeguard: the merchant has an open confidential AML case blocking payout release." },
    ],
    engineeringReference: {
      title: "Admin Cash-Outs & Libyan Business-Hours SLA",
      lines: [
        "admin-front /sandbox/mirror/cashouts/:id and admin-front /cashouts/:id",
        "admin-front /cashouts — Cash-Outs (POST /internal/admin/cashouts/:id/process).",
        "SLA calendar: pg-workers/src/lifecycle_workers/calendar.rs (Sunday–Thursday, Africa/Tripoli, 24 business hours).",
      ],
    },
  },
  "act11-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["refund", "maker-checker", "journal-entry"],
    optionalDataLab: [],
    behindTheScenes: [
      "Every manual or system-generated adjustment creates a draft plus a PENDING_REVIEW approval; no ledger balance changes until an independent finance checker approves it.",
      "REFUND_INQUIRY background jobs default to REFUND_INQUIRY_DRY_RUN=true, querying the provider and escalating to a P1 REFUND_INQUIRY case without mutating money automatically.",
    ],
    checks: [{
      id: "area-a07-cashouts", kind: "system", verifierId: "area-a07-cashouts",
      label: "Verify finance operations endpoints respond",
      description: "Confirms Admin finance payout/adjustment APIs are healthy.",
      expected: "Finance queue endpoints return HTTP 200.",
    }],
    confirmations: [
      { id: "adjustments-modal", label: "I inspected /adjustments, Propose adjustment (6 types, Reverse commission, 4-item checklist), and Reverse executed adjustment." },
      { id: "refund-inquiry-safe", label: "I confirmed four-eyes approval gates every adjustment and recorded REFUND_INQUIRY dry-run behavior." },
    ],
    failureHints: [
      { symptom: "Cannot approve my own adjustment draft.", fix: "Expected server-side maker != checker enforcement; an independent finance checker must approve it in /approvals." },
    ],
    engineeringReference: {
      title: "Admin Adjustments & Refund Inquiry",
      lines: [
        "admin-front /sandbox/mirror/adjustments/:id and admin-front /adjustments/:id",
        "admin-front /adjustments — Adjustments (Propose adjustment, Reverse executed adjustment).",
        "Worker: BackgroundJobWorker REFUND_INQUIRY (worker_ports/refunds.rs, REFUND_INQUIRY_DRY_RUN=true default).",
      ],
    },
  },
  "act11-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["dispute", "object-storage"],
    optionalDataLab: [],
    behindTheScenes: [
      "Dispute attachments (up to 25 MiB) are encrypted in the DISPUTE_EVIDENCE vault namespace with per-plane KEKs, SHA-256 integrity, and AV scanning.",
      "Live dispute outcomes arrive from provider webhooks/statements and book money only via four-eyes CHARGEBACK adjustment approval; Sandbox supports Simulate dispute and Resolve dispute.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin and Merchant portals respond HTTP 200",
      description: "Confirms both portals serve cleanly for cross-portal dispute verification.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "merchant-disputes", label: "I inspected /portal/disputes and the Respond / encrypted evidence upload dialog." },
      { id: "admin-disputes", label: "I inspected /disputes, Dispute health, Vault attachments, Submit evidence checklist, and the Live vs Sandbox ruling boundary." },
    ],
    failureHints: [
      { symptom: "Submit evidence is disabled on an Admin dispute.", fix: "Check whether evidence was already submitted (EVIDENCE_ALREADY_SUBMITTED) or the Evidence due window has closed." },
      { symptom: "Evidence upload rejected.", fix: "Verify the file size is at most 25 MiB and the dispute is still open for evidence." },
    ],
    engineeringReference: {
      title: "Merchant & Admin Disputes + Encrypted Evidence Vault",
      lines: [
        "admin-front /sandbox/mirror/disputes/:id and admin-front /disputes/:id",
        "merchant-front /portal/disputes/:id and merchant-front /portal/sandbox/mirror/disputes/:id",
        "admin-front /disputes — Disputes; merchant-front /portal/disputes — Disputes.",
        "Vault namespace: DISPUTE_EVIDENCE (25 MiB cap, Cache-Control: no-store, private).",
      ],
    },
  },
};
