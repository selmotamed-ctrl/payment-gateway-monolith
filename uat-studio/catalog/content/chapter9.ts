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
      "Over-refunds above the remaining settled balance are refused atomically before any journal entry is written.",
      "Fake Rails clearing statement generation and settlement run strictly in SANDBOX.",
    ],
    checks: [{
      id: "area-a12-fake-rails", kind: "system", verifierId: "area-a12-fake-rails",
      label: "Verify Fake Rails Sandbox is healthy",
      description: "Confirms Fake Rails is running in SANDBOX plane before clearing tests.",
      expected: "Fake Rails reports plane SANDBOX and ready true.",
    }],
    confirmations: [
      { id: "refund-5", label: "I refunded 5.000 LYD and confirmed an over-refund was refused." },
      { id: "clearing-done", label: "I generated a Sandbox clearing statement and settled the batch." },
    ],
    failureHints: [
      { symptom: "Refund button is unavailable.", fix: "Confirm the Sandbox payment status is SUCCEEDED and has remaining refundable balance." },
    ],
    engineeringReference: {
      title: "Refund & clearing helpers",
      lines: [
        "Data Lab: dl-fr-generate-statement",
        "Data Lab: dl-fr-settle-clearing",
      ],
    },
  },
  "act16-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["feature-flag", "retry-policy", "libyan-business-calendar"],
    optionalDataLab: [],
    behindTheScenes: [
      "Feature flags and retry policies are evaluated at runtime without restarting core-rs.",
      "The Libyan holiday calendar drives cash-out and SLA deadline calculations.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable to inspect flags and policies.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "flags-reviewed", label: "I reviewed feature flags, retry policies, and the Libyan holiday calendar." },
    ],
    failureHints: [
      { symptom: "Flag toggles appear read-only.", fix: "Changing flags requires platform write authority and maker-checker approval." },
    ],
    engineeringReference: {
      title: "Flags & policies",
      lines: [
        "EVO-FLAGS",
        "EVO-POLICIES",
      ],
    },
  },
  "act11-s01": {
    shape: "Form Walkthrough",
    estimatedMinutes: 15,
    termIds: ["payout-cashout", "statement", "merchant-wallet"],
    optionalDataLab: [],
    behindTheScenes: [
      "Cash-out requests carry idempotency keys so retries never create duplicate payouts.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal responds HTTP 200",
      description: "Confirms Merchant portal is reachable for statements and cash-outs.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "cashout-reviewed", label: "I inspected /portal/statements, /portal/cashouts, and the Request Cash-Out dialog." },
    ],
    failureHints: [
      { symptom: "Request Cash-Out is disabled.", fix: "Confirm the merchant has an active wallet with available LYD balance." },
    ],
    engineeringReference: {
      title: "Merchant statements & cash-outs",
      lines: [
        "merchant-front /portal/statements — Statements",
        "merchant-front /portal/cashouts — Cash-Outs",
        "merchant-front inline dialog Request Cash-Out",
      ],
    },
  },
  "act11-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["payout-cashout", "maker-checker", "libyan-business-calendar"],
    optionalDataLab: [],
    behindTheScenes: [
      "Cash-out SLAs skip weekends and holidays using the Libyan business calendar.",
      "Maker != checker is enforced server-side before payout execution.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Cash-Outs review.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "admin-cashouts", label: "I reviewed /cashouts and confirmed SLA and maker-checker safeguards." },
    ],
    failureHints: [
      { symptom: "Approve button refuses self-approval.", fix: "Expected server-side maker-checker enforcement." },
    ],
    engineeringReference: {
      title: "Admin cash-outs",
      lines: [
        "admin-front /cashouts — Cash-Outs",
        "SLA calendar: Libyan business hours",
      ],
    },
  },
  "act11-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["refund", "maker-checker", "journal-entry"],
    optionalDataLab: [],
    behindTheScenes: [
      "Approved manual adjustments post immutable balanced journal entries with reason and audit trail.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Adjustments review.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "adjustments-reviewed", label: "I reviewed /adjustments and confirmed maker-checker governs every adjustment." },
    ],
    failureHints: [
      { symptom: "Cannot approve my own adjustment.", fix: "Ask a second authorized operator to act as checker." },
    ],
    engineeringReference: {
      title: "Admin adjustments",
      lines: [
        "admin-front /adjustments — Adjustments",
        "Worker: refund inquiry tracking",
      ],
    },
  },
  "act11-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["dispute", "object-storage"],
    optionalDataLab: [],
    behindTheScenes: [
      "Dispute evidence uploads are stored encrypted in the object-storage vault and linked to the dispute record.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin and Merchant portals respond HTTP 200",
      description: "Confirms both portals serve cleanly for dispute verification.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "disputes-both", label: "I compared /portal/disputes in Merchant and /disputes in Admin." },
    ],
    failureHints: [
      { symptom: "Evidence upload rejected.", fix: "Check file type, size limit, and dispute response deadline." },
    ],
    engineeringReference: {
      title: "Disputes & evidence vault",
      lines: [
        "admin-front /disputes — Disputes",
        "merchant-front /portal/disputes — Disputes",
      ],
    },
  },
};
