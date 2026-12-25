import type { StepContent } from "../types.ts";

export const CHAPTER8_CONTENT: Record<string, StepContent> = {
  "act10-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["commission-profile", "velocity-rule", "commission", "gateway-fee"],
    optionalDataLab: [],
    behindTheScenes: [
      "Commission profiles resolve from merchant/application override down to rail/currency and then platform default.",
      "All fee rates and amounts use exact Decimal / NUMERIC(18,4) arithmetic.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms the Admin portal is reachable for Pricing & Limits inspection.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "hierarchy-seen", label: "I reviewed the commission profile hierarchy and velocity rules on /finance/pricing." },
    ],
    failureHints: [
      { symptom: "Edit controls are hidden.", fix: "Pricing changes require finance write authority and maker-checker governance." },
    ],
    engineeringReference: {
      title: "Pricing & Limits",
      lines: [
        "admin-front /finance/pricing — Pricing & Limits",
        "All amounts use NUMERIC(18,4) / Decimal.",
      ],
    },
  },
  "act10-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["double-entry-ledger", "journal-entry", "debit-credit"],
    optionalDataLab: [],
    behindTheScenes: [
      "Journal entries are append-only; adjustments post reversing entries instead of mutating historical rows.",
      "Every entry enforces exact debit = credit equality inside the posting transaction.",
    ],
    checks: [{
      id: "v3-admin-dashboard", kind: "system", verifierId: "v3-admin-dashboard",
      label: "Verify Live dashboard and zero invariant drift",
      description: "Confirms the Live ledger invariant check reports ok with 0.0000 drift.",
      expected: "Invariant check reports ok true and drift 0.0000.",
    }],
    confirmations: [
      { id: "drawer-checked", label: "I opened a journal entry in JournalEntryDrawer and verified debits equal credits." },
    ],
    failureHints: [
      { symptom: "No journal entries match the search.", fix: "Confirm you are searching in the right plane (Live vs Sandbox mirror)." },
    ],
    engineeringReference: {
      title: "Journal Entries",
      lines: [
        "admin-front /finance/journal-entries — Journal Entries",
        "admin-front JournalEntryDrawer",
      ],
    },
  },
  "act10-s03": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["invariant-drift", "double-entry-ledger", "operator-case"],
    optionalDataLab: [],
    behindTheScenes: [
      "16-way sharding spreads hot GL account contention while LedgerInvariantWorker continuously proves global balance.",
      "ShardRepairModal is high-privilege and never needed on a healthy ledger.",
    ],
    checks: [{
      id: "v3-admin-dashboard", kind: "system", verifierId: "v3-admin-dashboard",
      label: "Verify Live ledger invariant is zero drift",
      description: "Confirms global debits equal credits with drift 0.0000.",
      expected: "Invariant check reports ok true and drift 0.0000.",
    }],
    confirmations: [
      { id: "invariant-ok", label: "I checked /finance/invariant, opened GlAccountDrawer, and cancelled ShardRepairModal safely." },
    ],
    failureHints: [
      { symptom: "vr-ledger-shard-repair reports preflight failure.", fix: "The packaged shard-repair binary may not be installed on this test server; record it honestly." },
    ],
    engineeringReference: {
      title: "Ledger invariant, shards & repair",
      lines: [
        "admin-front /finance/invariant — Ledger Audit & Invariant",
        "Crates/CLI: core-rs ledger, pg-domain-ledger, pg-ledger",
        "Workers: LedgerInvariantWorker, LedgerCheckpointWorker, LedgerShardScalerWorker, JournalPartitionWorker, CommissionNettingWorker",
      ],
    },
  },
  "act10-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["clearing", "settlement", "commission"],
    optionalDataLab: [],
    behindTheScenes: [
      "Liquidity and Profitability are read-only ledger projections; neither screen mutates balances.",
    ],
    checks: [{
      id: "v3-admin-dashboard", kind: "system", verifierId: "v3-admin-dashboard",
      label: "Verify Live overview and invariant drift",
      description: "Confirms dashboard totals and zero ledger drift.",
      expected: "Overview KPIs respond cleanly with drift 0.0000.",
    }],
    confirmations: [
      { id: "dashboards-checked", label: "I inspected both /finance/liquidity and /finance/profitability." },
    ],
    failureHints: [
      { symptom: "A metric card shows zero unexpectedly.", fix: "Check the active currency and date range filter at the top of the page." },
    ],
    engineeringReference: {
      title: "Liquidity & Profitability",
      lines: [
        "admin-front /finance/liquidity — Liquidity",
        "admin-front /finance/profitability — Profitability",
      ],
    },
  },
  "act10-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["reconciliation", "statement", "statement-schedule"],
    optionalDataLab: [],
    behindTheScenes: [
      "StatementScheduleWorker grace is fixed at 120 minutes; overdue statements open STATEMENT_MISSING exceptions.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable to inspect Reconciliation.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "recon-reviewed", label: "I reviewed /reconciliation, the RECON_* codes, and the 120-minute grace boundary." },
    ],
    failureHints: [
      { symptom: "No statements listed yet.", fix: "Fresh environments start without uploaded bank statements; inspect schedules and exception definitions." },
    ],
    engineeringReference: {
      title: "Statement reconciliation",
      lines: [
        "admin-front /reconciliation — Reconciliation",
        "Workers: StatementScheduleWorker, ConsistencyAuditWorker",
      ],
    },
  },
  "act16-s06": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["reconciliation", "statement"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-domain-recon parses CSV, MT940, and ISO 20022 camt.053 statements.",
      "XLSX statement ingestion is honestly refused with XLSX_PARSER_UNAVAILABLE.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable to inspect statement format support.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "formats-checked", label: "I confirmed MT940 and camt.053 support and recorded the XLSX ingestion boundary." },
    ],
    failureHints: [
      { symptom: "XLSX upload returns XLSX_PARSER_UNAVAILABLE.", fix: "Expected honest boundary: convert the statement to CSV, MT940, or camt.053." },
    ],
    engineeringReference: {
      title: "Statement formats",
      lines: [
        "pg-domain-recon — EVO-STATEMENT-FORMATS",
        "Boundary: XLSX_PARSER_UNAVAILABLE for statement ingestion",
      ],
    },
  },
};
