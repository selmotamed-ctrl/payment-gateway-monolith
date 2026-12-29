import type { StepContent } from "../types.ts";

export const CHAPTER8_CONTENT: Record<string, StepContent> = {
  "act10-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["commission-profile", "velocity-rule", "commission", "gateway-fee"],
    optionalDataLab: [],
    behindTheScenes: [
      "Commission profiles resolve from APPLICATION -> MERCHANT -> GLOBAL default using exact Decimal NUMERIC(18,4) math.",
      "There is no in-place update or delete endpoint: creating a new profile or velocity rule applies immediately (audited), while expiring a profile or deactivating a rule always returns HTTP 202 PENDING_REVIEW for four-eyes approval.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms the Admin portal is reachable for Pricing & Limits inspection.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "commission-cards", label: "I inspected Commission profiles, History diffs, and the New commission profile / Expire profile modals without mutating Live." },
      { id: "velocity-cards", label: "I inspected Velocity rules and confirmed Deactivate rule routes through maker-checker approval." },
    ],
    failureHints: [
      { symptom: "New commission profile or Expire profile buttons are hidden.", fix: "Pricing mutations require commission:write or velocity:write authority; read-only accounts can still view cards and History." },
      { symptom: "Expire profile returns HTTP 409.", fix: "The profile is already expired (COMMISSION_PROFILE_ALREADY_EXPIRED) or already has an open checker request (COMMISSION_PROFILE_PENDING_CHECKER)." },
    ],
    engineeringReference: {
      title: "Pricing & Limits (Commission Profiles & Velocity Rules)",
      lines: [
        "admin-front /finance/pricing — Pricing & Limits (Commission profiles & Velocity rules tabs).",
        "Backend: routes/admin_writes/catalog.rs (direct audited create 201; expire/deactivate 202 PENDING_REVIEW).",
      ],
    },
  },
  "act10-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["double-entry-ledger", "journal-entry", "debit-credit"],
    optionalDataLab: [],
    behindTheScenes: [
      "Every journal entry verifies exact Σ Debits = Σ Credits inside the posting transaction and renders T-account indentation on the journal entry page.",
      "PostgreSQL append-only triggers (pgw_journal_entries_append_only, pgw_journal_lines_append_only, NO TRUNCATE) and revoked privileges on pgw_app block UPDATE, DELETE, and TRUNCATE on historical ledger rows.",
    ],
    checks: [
      {
        id: "v3-admin-dashboard", kind: "system", verifierId: "v3-admin-dashboard",
        label: "Verify Live dashboard and zero invariant drift",
        description: "Confirms the Live ledger invariant check reports ok with 0.0000 drift.",
        expected: "Invariant check reports ok true and drift 0.0000.",
      },
      {
        id: "area-a06-journal-entry", kind: "system", verifierId: "area-a06-journal-entry",
        label: "Verify Journal Entries endpoint responds cleanly",
        description: "Confirms balanced double-entry journal rows are readable from Admin.",
        expected: "Journal Entries API responds HTTP 200 with balanced entries.",
      },
    ],
    confirmations: [
      { id: "journal-health", label: "I confirmed Journal health reports 0 Unbalanced entries (Passed) on /finance/journal-entries." },
      { id: "t-account-drawer", label: "I opened a journal entry via Open journal entry, verified Σ Debits = Σ Credits, and drilled into a GL account." },
    ],
    failureHints: [
      { symptom: "My Sandbox practice payment does not appear on /finance/journal-entries.", fix: "Live /finance/journal-entries shows Live ledger rows; open Sandbox Live Mirror (/sandbox/mirror/finance/journal-entries) for Sandbox payments." },
    ],
    engineeringReference: {
      title: "Journal Entries & Append-Only Triggers",
      lines: [
        "admin-front /sandbox/mirror/finance/journal-entries/:id → admin-front /sandbox/mirror/finance/gl-accounts/:id",
        "admin-front /finance/journal-entries/:id → admin-front /finance/gl-accounts/:id",
        "admin-front /finance/journal-entries — Journal Entries.",
        "DB immutability: migration 20261105090000_append_only_ledger_guards (ERRCODE 55000 + REVOKE on pgw_app).",
      ],
    },
  },
  "act10-s03": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["invariant-drift", "double-entry-ledger", "operator-case"],
    optionalDataLab: [],
    behindTheScenes: [
      "Hot GL accounts spread writes across 16-way (up to 256-way) shards while LedgerInvariantWorker and LedgerCheckpointWorker continuously verify balance and sequence parity.",
      "ShardRepairModal fetches a preview plan first: intact sequences use Recompute from journal, while damaged sequences require Request approval (GL_SHARD_REPAIR four-eyes).",
      "core-rs ledger repair-default-partition runs dry-run by default and moves stranded default-partition rows only with --apply under pgw_ledger_maintenance.",
    ],
    checks: [{
      id: "v3-admin-dashboard", kind: "system", verifierId: "v3-admin-dashboard",
      label: "Verify Live ledger invariant is zero drift",
      description: "Confirms global debits equal credits with drift 0.0000.",
      expected: "Invariant check reports ok true and drift 0.0000.",
    }],
    confirmations: [
      { id: "invariant-balanced", label: "I verified /finance/invariant shows Drift 0.0000 and Treasury Cover / Ledger breakdowns." },
      { id: "shards-inspected", label: "I opened Inspect shards & lines in the GL account drawer and cancelled Set shard count / Run checkpoint rollup safely." },
      { id: "workers-and-runner", label: "I reviewed the 5 ledger workers, core-rs ledger dry-run CLI, and vr-ledger-shard-repair status on /signoff." },
    ],
    failureHints: [
      { symptom: "Repair button does not appear on any shard row.", fix: "Expected on a healthy ledger: the Repair button only renders on shards whose Status is not OK." },
      { symptom: "vr-ledger-shard-repair reports preflight failure on /signoff.", fix: "The packaged shard-repair integration binary is optional on test hosts; record the honest preflight status rather than faking DB corruption." },
    ],
    engineeringReference: {
      title: "Ledger Audit & Invariant, Shards, Workers & CLI",
      lines: [
        "admin-front /finance/invariant — Ledger Audit & Invariant; admin-front GlAccountDrawer; admin-front ShardRepairModal.",
        "CLI & crates: core-rs ledger (repair-default-partition, rebuild-daily-balances), pg-domain-ledger, pg-ledger.",
        "Workers: LedgerInvariantWorker, LedgerCheckpointWorker, LedgerShardScalerWorker, JournalPartitionWorker, CommissionNettingWorker.",
        "Case types: LEDGER_INVARIANT, LEDGER_SHARD, LEDGER_PARTITION, COMMISSION_RECEIVABLE_AGED, LINK_SLOT_DRIFT, OUTBOX_PARKED, REFUND_INQUIRY; runner: vr-ledger-shard-repair.",
      ],
    },
  },
  "act10-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["clearing", "settlement", "commission"],
    optionalDataLab: [],
    behindTheScenes: [
      "Liquidity projects current point-in-time GL balances (TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, holds/reserves) plus 90-day settlement ageing and route daily-cap utilization.",
      "Profitability separates Period P&L (succeeded attempts and executed refund/chargeback adjustments in the selected period) from Current ledger position (all-time GL balances).",
    ],
    checks: [{
      id: "v3-admin-dashboard", kind: "system", verifierId: "v3-admin-dashboard",
      label: "Verify Live overview and invariant drift",
      description: "Confirms dashboard totals and zero ledger drift.",
      expected: "Overview KPIs respond cleanly with drift 0.0000.",
    }],
    confirmations: [
      { id: "liquidity-checked", label: "I inspected /finance/liquidity (Treasury Cover, Cash-Out Queue, Holds And Reserves, Clearing by gateway, Settlement ageing, Route daily-cap utilisation)." },
      { id: "profitability-checked", label: "I switched across all 4 period windows on /finance/profitability and compared Period P&L against Current ledger position." },
    ],
    failureHints: [
      { symptom: "Period P&L shows zero under Today.", fix: "Switch to Last 30 days or Last 90 days; Period P&L only counts activity inside the selected window." },
      { symptom: "Liquidity displays a red Treasury cover is below 1 alert.", fix: "Investigate Clearing by gateway and Cash-Out Queue before approving further payouts." },
    ],
    engineeringReference: {
      title: "Treasury Liquidity & Platform Profitability",
      lines: [
        "admin-front /finance/liquidity — Liquidity (TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, clearing ageing, route caps).",
        "admin-front /finance/profitability — Profitability (Period P&L vs Current ledger position).",
      ],
    },
  },
  "act10-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["reconciliation", "statement", "statement-schedule"],
    optionalDataLab: [],
    behindTheScenes: [
      "Statement uploads are fingerprinted so re-uploading the same file is idempotent and never creates a duplicate reconciliation run.",
      "StatementScheduleWorker evaluates statement_sources.schedule_cron every 5 minutes with a fixed 120-minute grace window before opening STATEMENT_MISSING; ConsistencyAuditWorker audits payment_links.active_locked_count hourly (repair off by default).",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable to inspect Reconciliation.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "recon-tabs", label: "I inspected Reconciliation Runs, Statement Sources, and Upload & Preview on /reconciliation." },
      { id: "recon-workers", label: "I confirmed StatementScheduleWorker (120-minute fixed grace) and ConsistencyAuditWorker are Enabled under Workers & Ops Health." },
    ],
    failureHints: [
      { symptom: "Reconciliation Runs table is empty on a fresh server.", fix: "No bank statement has been uploaded yet; inspect Statement Sources and Upload & Preview, or rehearse with a Fake Rails CSV in Sandbox mirror." },
      { symptom: "No Resolve button appears inside the Reconciliation Run drawer.", fix: "Expected: discrepancies are resolved via their linked Operator Case so every finance variance stays audited." },
    ],
    engineeringReference: {
      title: "Statement Reconciliation & Schedules",
      lines: [
        "admin-front /reconciliation — Reconciliation; workers: StatementScheduleWorker, ConsistencyAuditWorker.",
        "Case types: RECON_AMOUNT_MISMATCH, RECON_MISSING_AT_GATEWAY, RECON_MISSING_LOCALLY, RECON_DUPLICATE, RECON_UNMATCHED_STATEMENT, RECON_ITEM_EXCEPTION, RECON_OVERFLOW, STATEMENT_MISSING, STATEMENT_SCHEDULE_INVALID.",
        "Honest boundary: StatementScheduleWorker grace is fixed at 120 minutes.",
      ],
    },
  },
  "act16-s06": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["reconciliation", "statement"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-domain-recon parses CSV, JSON, MT940 (:20:, :60F:, :61:, :86:) and ISO 20022 camt.053 (<Ntry>) using exact rust_decimal math.",
      "XLSX statement ingestion is intentionally unimplemented and fails closed with HTTP 400 XLSX_PARSER_UNAVAILABLE (while XLSX export works via the shared pipeline).",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for statement format preview checks.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "formats-dropdown", label: "I confirmed Create statement source offers CSV, JSON, MT940, and CAMT053 (and omits XLSX)." },
      { id: "preview-and-xlsx", label: "I previewed sample MT940 and camt.053 files on Upload & Preview and recorded the XLSX_PARSER_UNAVAILABLE boundary." },
    ],
    failureHints: [
      { symptom: "Uploading an .xlsx statement returns HTTP 400 XLSX_PARSER_UNAVAILABLE.", fix: "Expected honest boundary: convert bank statements to CSV, MT940, or ISO 20022 camt.053 XML before upload." },
    ],
    engineeringReference: {
      title: "MT940 & ISO 20022 camt.053 Reconciliation",
      lines: [
        "Crate & tag: pg-domain-recon, EVO-STATEMENT-FORMATS (mt940.rs, camt053.rs).",
        "Honest boundary: XLSX_PARSER_UNAVAILABLE for statement ingestion.",
      ],
    },
  },
};
