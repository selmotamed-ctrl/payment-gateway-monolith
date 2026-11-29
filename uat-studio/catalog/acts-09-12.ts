import type { StoryAct } from "./types";

export const ACTS_09_12: StoryAct[] = [
  {
    id: "act-09",
    number: 9,
    title: "Balancing the Books",
    subtitle: "Pricing, Double-Entry Ledger, 16-Way Shards & Statement Reconciliation",
    chapterTag: "CHAPTER 09 · FINANCE & LEDGER",
    storyPrologue:
      "Al-Noor Tech's Tripoli storefront and API checkout are now humming with live LYD and USD volume across Sadaad, Tadawul, MobiCash, and Card rails. Before a single dirham leaves the platform as a merchant payout, Finance Director Salma and Treasury Analyst Omar must prove that every fee rule is governed, every dirham balances across all 11 GL account types, the 16-way sharded hot accounts absorb peak contention without drift, and partner settlement statements reconcile down to the third decimal place.",
    storyEpilogue:
      "Every fee tier is versioned under four-eyes governance, PostgreSQL triggers refuse any post-hoc edit to the ledger, all 16-way hot-account shards verify at zero drift across currencies, and Fake Rails clearing statements match the books with automatic settlement sweeps and overflow-bounded exception cases. The books are sealed and ready for payouts.",
    personas: [
      "Finance Director (FINANCE)",
      "Treasury Analyst (FINANCE)",
      "Senior Operations Lead (OPERATOR)",
      "Security Admin (SECURITY_ADMIN)",
    ],
    estimatedMinutes: 110,
    steps: [
      {
        id: "act09-s01",
        actId: "act-09",
        sceneTitle: "Scene 9.1 · Pricing & Velocity Controls",
        title: "Pricing Controls — Commission Profiles & Velocity Rules",
        narrative:
          "Al-Noor Tech negotiates a tiered commission schedule for its high-volume Tripoli web checkout while Finance installs per-merchant and per-rail velocity ceilings to stop runaway card testing. Salma drafts both a tiered commission profile and a velocity rule, inspects their immutable histories, tests expiration/deactivation maker-checker gates, and verifies how Redis velocity counters behave under REDIS_VELOCITY_FAILURE_POLICY.",
        portal: "admin-front",
        routePath: "/finance/pricing",
        persona: "Finance Director (FINANCE) + Second Finance Checker (FINANCE)",
        requiredAuthorities: [
          "commission.propose",
          "velocity.propose",
          "profit.read",
          "liquidity.read",
        ],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Pricing profiles directly control how much commission the platform earns and who pays it (merchant, payer surcharge, or split), while velocity rules cap exposure before a compromised token or stolen card drains clearing balances. Because loosening either control creates immediate revenue or fraud exposure, both are governed as immutable versioned rows with four-eyes approval.",
          underTheHood:
            "Commission profiles support FLAT, PERCENTAGE, and TIERED structures via CommissionTiersEditor, bounded by minFee/maxFee, feeBearer (MERCHANT, PAYER, SPLIT), roundingMode, and merchant/application scope. Expiring an active commission profile or deactivating a velocity rule does not mutate the live row directly: core-back returns 202 with an ApprovalRequest (COMMISSION_PROFILE or VELOCITY_RULE). At checkout time, AttemptGuardPipeline evaluates velocity windows through Redis (incrWindowCounter); if Redis is unavailable, REDIS_VELOCITY_FAILURE_POLICY chooses between local-fallback (default per-node memory), fail-open, or fail-closed (VelocityUnavailableError).",
          keyInvariants: [
            "Commission calculations use Decimal/decimal.js only — never IEEE-754 floating point — and respect LYD 3-decimal dirham rounding.",
            "Expiring a live commission profile or deactivating an active velocity rule returns 202 Pending Approval (COMMISSION_PROFILE / VELOCITY_RULE) and never skips maker ≠ checker.",
            "Velocity is a risk signal, not a ledger invariant: REDIS_VELOCITY_FAILURE_POLICY defaults to local-fallback so a Redis blip does not halt live payments unless operators explicitly select fail-closed.",
          ],
          guideRefs: ["b08-05", "b03-13", "b04-03"],
          academyRefs: ["m6", "l-m6-1", "l-m6-2"],
          watchOutFor: [
            "Tiered brackets in CommissionTiersEditor must be contiguous with no overlapping ranges or negative bounds.",
            "Under local-fallback, per-node memory counters reset on process restart and do not coordinate across multiple core-back replicas.",
          ],
        },
        checks: [
          {
            id: "act09-s01-c01",
            kind: "ROUTE",
            label: "Open /finance/pricing and verify Commission Profiles & Velocity Rules tabs",
            detail:
              "Navigate to /finance/pricing as a FINANCE user and confirm both the Commission Profiles and Velocity Rules tables load with active/expired filters and scope badges.",
            expectedOutcome:
              "GET /v1/admin/commission-profiles and GET /v1/admin/velocity-rules return 200 and render existing seeded profiles and rules without console errors.",
          },
          {
            id: "act09-s01-c02",
            kind: "DIALOG",
            label: "Draft FLAT, PERCENTAGE, and TIERED commission profiles with CommissionTiersEditor",
            detail:
              "Open the New Commission Profile modal, switch calculation mode across FLAT, PERCENTAGE, and TIERED, configure stepped brackets in CommissionTiersEditor, and set minFee, maxFee, feeBearer (MERCHANT / PAYER / SPLIT), roundingMode, and Al-Noor Tech merchant/application scope.",
            expectedOutcome:
              "CommissionTiersEditor validates contiguous tier boundaries, rejects malformed or floating-point-incompatible inputs, and submits POST /v1/admin/commission-profiles returning 202 with a COMMISSION_PROFILE approval request.",
          },
          {
            id: "act09-s01-c03",
            kind: "UI_BUTTON",
            label: "Inspect Commission Profile History modal & trigger Expire profile",
            detail:
              "Click History on an active commission profile to inspect version lineage, then click Expire profile with a written justification.",
            expectedOutcome:
              "History modal displays chronological effective windows and approver metadata; Expire profile returns 202 Pending Approval (subjectType COMMISSION_PROFILE) and leaves the live profile active until a second checker approves.",
          },
          {
            id: "act09-s01-c04",
            kind: "DIALOG",
            label: "Create a scoped Velocity Rule via POST /v1/admin/velocity-rules",
            detail:
              "Switch to the Velocity Rules tab, open New Velocity Rule, configure currency (LYD), window duration, max count, max cumulative amount, and merchant/rail scope, and submit.",
            expectedOutcome:
              "POST /v1/admin/velocity-rules persists or queues approval cleanly (strictly validated decimal bounds and integer counts) and renders the new rule in the table.",
          },
          {
            id: "act09-s01-c05",
            kind: "UI_BUTTON",
            label: "Open Velocity Rule History modal & trigger Deactivate rule",
            detail:
              "Open History on an active velocity rule to verify prior versions, then click Deactivate rule with a mandatory reason.",
            expectedOutcome:
              "Deactivating a live velocity rule returns 202 with a VELOCITY_RULE approval request; the rule continues enforcing limits until an independent checker approves.",
          },
          {
            id: "act09-s01-c06",
            kind: "INVARIANT",
            label: "Verify Redis velocity counters & REDIS_VELOCITY_FAILURE_POLICY modes",
            detail:
              "Trigger repeated checkout attempts for Al-Noor Tech to hit the velocity counter, then verify failure-policy behavior (local-fallback default, fail-open, fail-closed throwing VelocityUnavailableError) via the storage-engine velocity test or Redis pause drill.",
            expectedOutcome:
              "Redis tracks window counts accurately under normal operation; under simulated Redis failure, local-fallback continues per-node counting, fail-open permits without counting, and fail-closed rejects attempts with VelocityUnavailableError.",
          },
          {
            id: "act09-s01-c07",
            kind: "PARITY",
            label: "Confirm TS & Rust parity on commission/velocity approval execution",
            detail:
              "Approve both COMMISSION_PROFILE and VELOCITY_RULE requests on TS and Rust stacks via POST /v1/admin/approvals/:id/approve.",
            expectedOutcome:
              "Both COMMISSION_PROFILE and VELOCITY_RULE are among the 14 ported subjects in pg-gov-exec::commerce and produce identical state transitions and audit rows across TS and Rust.",
          },
        ],
        apis: [
          "GET /v1/admin/commission-profiles",
          "POST /v1/admin/commission-profiles",
          "POST /v1/admin/commission-profiles/:id/expire",
          "GET /v1/admin/velocity-rules",
          "POST /v1/admin/velocity-rules",
          "POST /v1/admin/velocity-rules/:id/deactivate",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["sbx-seed-demo", "cli-seed-synthetic-compact", "cli-parity-replay"],
        rustParity: {
          status: "EXACT",
          note: "Commission profile & velocity rule routes, Redis velocity failure policy, and pg-gov-exec commerce handlers for COMMISSION_PROFILE and VELOCITY_RULE match TS identically.",
        },
      },
      {
        id: "act09-s02",
        actId: "act-09",
        sceneTitle: "Scene 9.2 · The Append-Only Double-Entry Ledger",
        title: "Double-Entry Journal Entries & Append-Only Ledger Proofs",
        narrative:
          "Omar opens the Journal Entries ledger to audit how Al-Noor Tech's payments, surcharges, AML holds, refunds, cash-outs, and suspense recoveries post across the chart of accounts. He inspects T-accounts in JournalEntryDrawer, drills into GlAccountDrawer, proves that PostgreSQL append-only triggers reject UPDATE/DELETE tampering, verifies monthly partition health via JournalPartitionWorker, and confirms Rust's DEV-063 raw-SQL-only posting enforcement.",
        portal: "admin-front",
        routePath: "/finance/journal-entries",
        persona: "Treasury Analyst (FINANCE) + Database Auditor (SECURITY_ADMIN)",
        requiredAuthorities: ["profit.read", "liquidity.read"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "Every Libyan dinar (1 LYD = 1,000 dirhams) that enters or leaves the gateway must be accounted for by a balanced, immutable double-entry journal entry. If a bug or insider could silently edit a posted journal line or drop a decimal place, merchant balances and CBL settlement accounts would silently diverge.",
          underTheHood:
            "The ledger defines 11 GlAccountType values (TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, PLATFORM_INCOME, PROVIDER_FEE_EXPENSE, GATEWAY_FEE_EXPENSE, GATEWAY_FEE_ACCRUAL, COMMISSION_RECEIVABLE, AML_HOLD, CHARGEBACK_RESERVE, SUSPENSE) and 17+ LedgerScenario templates (including SPLIT_SURCHARGE_CONFIRMATION and SUSPENSE_SETTLEMENT). Amounts use 4-decimal DECIMAL columns (LYD is 3-decimal dirhams, 1000x minor units). journal_entries and partitioned journal_lines are protected by PostgreSQL BEFORE UPDATE/DELETE/TRUNCATE triggers (pgw_journal_entries_append_only and pgw_journal_lines_append_only). JournalPartitionWorker runs every 6 hours calling SECURITY DEFINER ensure_journal_line_partitions and opens a P1 case if rows ever land in journal_lines_default; repair-journal-default-partition moves stranded rows in one privileged transaction. In Rust (DEV-063), pg-ledger only implements the raw-SQL path and refuses LEDGER_RAW_SQL=false with LEDGER_RAW_SQL_REQUIRES_RAW_PATH.",
          keyInvariants: [
            "Every JournalEntry has >= 2 lines and Σ(DEBIT) === Σ(CREDIT) per currency; 0-line entries are flagged as unbalanced defects in SummaryExportCard.",
            "PostgreSQL triggers pgw_journal_entries_append_only and pgw_journal_lines_append_only raise an exception on any UPDATE, DELETE, or TRUNCATE by the application role.",
            "LYD uses 3 decimal places (1 LYD = 1,000 dirhams); all money calculations run through Decimal/decimal.js and never float.",
            "No journal_lines rows may remain stranded in journal_lines_default; JournalPartitionWorker pre-creates future monthly partitions every 6 hours.",
          ],
          guideRefs: ["b08-05", "b08-11", "b03-13"],
          academyRefs: ["m6", "l-m6-1", "l-m6-3", "lab-ledger-balancing"],
          watchOutFor: [
            "Never run repair-journal-default-partition --apply without first inspecting its dry-run output; it acquires ACCESS EXCLUSIVE on journal_lines_default with a 5s lock timeout.",
            "Rust DEV-063 refuses LEDGER_RAW_SQL=false (LEDGER_RAW_SQL_REQUIRES_RAW_PATH) and always scopes account lookup by currency.",
          ],
        },
        checks: [
          {
            id: "act09-s02-c01",
            kind: "ROUTE",
            label: "Browse /finance/journal-entries across all 11 GlAccountTypes and 17 LedgerScenarios",
            detail:
              "Filter journal entries by currency (LYD, USD), reference type, and GL account type to observe postings spanning TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, PLATFORM_INCOME, PROVIDER_FEE_EXPENSE, GATEWAY_FEE_EXPENSE, GATEWAY_FEE_ACCRUAL, COMMISSION_RECEIVABLE, AML_HOLD, CHARGEBACK_RESERVE, and SUSPENSE across all 17+ LedgerScenarios.",
            expectedOutcome:
              "All 11 GlAccountTypes appear with exact 3-decimal LYD dirham precision (4dp stored) and zero floating-point rounding artifacts.",
          },
          {
            id: "act09-s02-c02",
            kind: "DIALOG",
            label: "Open JournalEntryDrawer and verify T-account balanced check",
            detail:
              "Click a multi-line payment confirmation (e.g. SPLIT_SURCHARGE_CONFIRMATION or PLATFORM_HELD_FEE_ACCRUAL) to open JournalEntryDrawer.",
            expectedOutcome:
              "JournalEntryDrawer displays side-by-side DEBIT and CREDIT columns, exact totals matching to the dirham (1000x minor unit rule), scenario/ref metadata, and a green Balanced badge.",
          },
          {
            id: "act09-s02-c03",
            kind: "LINK",
            label: "Click a GL account inside JournalEntryDrawer to launch GlAccountDrawer",
            detail:
              "From within JournalEntryDrawer, click the MERCHANT_WALLET or GATEWAY_CLEARING account link.",
            expectedOutcome:
              "GlAccountDrawer opens directly on that account, showing its account type, currency, live sharded balance, checkpoint balance, and recent postings.",
          },
          {
            id: "act09-s02-c04",
            kind: "UI_BUTTON",
            label: "Verify SummaryExportCard unbalanced entry detector (including 0-line entries) & XLSX export",
            detail:
              "Inspect SummaryExportCard at the top of /finance/journal-entries for debit total, credit total, unbalanced count (which explicitly flags 0-line entries as unbalanced), and trigger XLSX export.",
            expectedOutcome:
              "SummaryExportCard shows 0 unbalanced entries (both debit!=credit and 0-line entries checked) and downloads a valid shared-pipeline XLSX workbook.",
          },
          {
            id: "act09-s02-c05",
            kind: "INVARIANT",
            label: "Prove PostgreSQL append-only triggers pgw_journal_entries_append_only & pgw_journal_lines_append_only",
            detail:
              "Attempt a direct SQL UPDATE and DELETE against journal_entries and journal_lines as the application role inside a rolled-back psql test.",
            expectedOutcome:
              "PostgreSQL aborts both mutations via pgw_journal_entries_append_only and pgw_journal_lines_append_only triggers; zero rows are modified.",
          },
          {
            id: "act09-s02-c06",
            kind: "WORKER",
            label: "Verify JournalPartitionWorker 6h monthly partitions & repair-journal-default-partition dry-run",
            detail:
              "Confirm JournalPartitionWorker created upcoming monthly journal_lines_YYYY_MM partitions and run `bun run repair-journal-default-partition` (dry-run mode) in core-back.",
            expectedOutcome:
              "Future monthly partitions exist, journal_lines_default has 0 stranded rows (no P1 ledger.partition.default_rows case), and the repair script exits cleanly in dry-run.",
          },
          {
            id: "act09-s02-c07",
            kind: "PARITY",
            label: "Verify Rust DEV-063 raw-SQL-only ledger enforcement",
            detail:
              "Check Rust core-rs ledger boot/config with LEDGER_RAW_SQL=false vs true and compare posted journal lines against TS.",
            expectedOutcome:
              "Rust refuses LEDGER_RAW_SQL=false with LEDGER_RAW_SQL_REQUIRES_RAW_PATH (DEV-063), posts via raw SQL with always-scoped currency, and produces identical balanced journal entries.",
          },
        ],
        apis: [
          "GET /v1/admin/finance/journal-entries",
          "GET /v1/admin/finance/journal-entries/summary",
          "GET /v1/admin/finance/journal-entries/export",
          "GET /v1/admin/finance/gl-accounts/:id",
        ],
        workers: ["JournalPartitionWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "sbx-seed-history", "cli-parity-replay"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "DEV-063: Rust pg-ledger enforces raw-SQL posting only (refuses LEDGER_RAW_SQL=false with LEDGER_RAW_SQL_REQUIRES_RAW_PATH), always scopes accounts by currency, generates UUIDv7 ids in Rust, and uses CAS repair locks. Money semantics are identical.",
          deviationIds: ["DEV-063"],
        },
      },
      {
        id: "act09-s03",
        actId: "act-09",
        sceneTitle: "Scene 9.3 · Zero-Drift Invariant, 16-Way Shards & Treasury Views",
        title: "Ledger Invariant, 16-Way Shards, Checkpoint Rollup, Scaling & Shard Repair",
        narrative:
          "During a Ramadan flash sale, Al-Noor Tech's wallet and Sadaad clearing account take hundreds of concurrent postings per second. Salma verifies the platform-wide zero-drift ledger invariant, inspects the 16-way shard table in GlAccountDrawer, runs a manual O(delta) checkpoint rollup, scales shard width within 1..256, rehearses ShardRepairModal's RECOMPUTE vs 202 REBASELINE flows, and reviews Profitability and Liquidity route caps.",
        portal: "admin-front",
        routePath: "/finance/invariant",
        persona: "Finance Director (FINANCE) + Second Finance Checker (FINANCE)",
        requiredAuthorities: ["profit.read", "liquidity.read"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "A single-row balance counter on a hot GL account (like GATEWAY_CLEARING or PLATFORM_INCOME) serializes all payment commits on one PostgreSQL row lock. Sharding each hot GL account into 16 (scalable up to 256) balance rows eliminates lock contention while O(delta) checkpoints and automated shard repair keep live balances provably identical to the immutable journal.",
          underTheHood:
            "LedgerInvariantWorker verifies Σ(DEBIT) === Σ(CREDIT) and Σ(shard balances) === Σ(journal lines) per currency and raises a P1 case on any drift. LedgerCheckpointWorker advances per-shard checkpoints incrementally (O(delta) from last_seq) and can auto-repair intact sequences. LedgerShardScalerWorker adjusts shard counts (1..256) under load; operators can also invoke POST /finance/gl-accounts/:id/checkpoint and POST /finance/gl-accounts/:id/shards/scale manually. ShardRepairModal fetches GET /finance/gl-accounts/:id/shards/:shardId/repair-plan: an intact sequence uses immediate RECOMPUTE, whereas a broken sequence requires REBASELINE, which returns 202 GL_SHARD_REPAIR approval for a second Finance checker. CommissionNettingWorker nets MERCHANT_DIRECT COMMISSION_RECEIVABLE balances.",
          keyInvariants: [
            "Global Ledger Invariant drift MUST equal 0.0000 across every active currency (LYD, USD, EUR); any non-zero drift is a P1 incident.",
            "Shard scaling is bounded to 1..256 shards and never drops or double-counts existing shard balances.",
            "RECOMPUTE repairs an intact shard sequence immediately; REBASELINE (broken sequence) MUST pass through four-eyes 202 GL_SHARD_REPAIR approval.",
            "gl_shard_repairs is protected by an append-only database trigger.",
          ],
          guideRefs: ["b08-05", "b08-11", "b10-05", "b03-09"],
          academyRefs: ["m6", "l-m6-2", "l-m6-4", "lab-ledger-balancing"],
          watchOutFor: [
            "Rust DEV-063 uses compare-and-set on (current_balance, line_seq) for shard repair instead of FOR UPDATE + frozen tail read, and leaves audit/case notes to the outer service layer.",
            "Check Liquidity route caps (/finance/liquidity) after large settlement sweeps to verify clearing ageing buckets reset cleanly.",
          ],
        },
        checks: [
          {
            id: "act09-s03-c01",
            kind: "ROUTE",
            label: "Verify zero-drift equation on /finance/invariant across all currencies",
            detail:
              "Open /finance/invariant and inspect the currency summary cards (LYD, USD) showing total debits, total credits, shard sum vs journal sum, and drift delta.",
            expectedOutcome:
              "Every currency reports 0.0000 drift with green invariant health and latest LedgerInvariantWorker check timestamp.",
          },
          {
            id: "act09-s03-c02",
            kind: "DIALOG",
            label: "Inspect the 16-way shard table inside GlAccountDrawer",
            detail:
              "Open GlAccountDrawer for Al-Noor Tech's MERCHANT_WALLET or Sadaad GATEWAY_CLEARING and expand the 16-way shard distribution table.",
            expectedOutcome:
              "All 16 shards (indices 0..15) display current_balance, checkpoint_balance, checkpoint_seq, line_seq, and sum identically to the account's total balance.",
          },
          {
            id: "act09-s03-c03",
            kind: "UI_BUTTON",
            label: "Run manual O(delta) checkpoint rollup (POST /finance/gl-accounts/:id/checkpoint)",
            detail:
              "Click Run checkpoint rollup inside GlAccountDrawer and observe the checkpoint_seq and checkpoint_balance refresh.",
            expectedOutcome:
              "POST /v1/admin/finance/gl-accounts/:id/checkpoint returns 200, advances checkpoint_seq to latest line_seq in O(delta) time, and updates the UI without changing live balances.",
          },
          {
            id: "act09-s03-c04",
            kind: "UI_BUTTON",
            label: "Scale shard width within 1..256 (POST /finance/gl-accounts/:id/shards/scale)",
            detail:
              "Use Set shard count in GlAccountDrawer to test out-of-range validation (0 or 257 rejected) and then scale a hot account (e.g., 16 → 32).",
            expectedOutcome:
              "Invalid counts outside 1..256 are rejected with 400; valid scaling creates new zero-balance shards, updates shard_count, and preserves the exact total account balance.",
          },
          {
            id: "act09-s03-c05",
            kind: "DIALOG",
            label: "Exercise ShardRepairModal: GET repair-plan, immediate RECOMPUTE vs 202 GL_SHARD_REPAIR REBASELINE",
            detail:
              "Open ShardRepairModal on a shard, inspect GET /v1/admin/finance/gl-accounts/:id/shards/:shardId/repair-plan, verify intact sequences offer immediate RECOMPUTE while broken sequences classify as REBASELINE requiring 202 GL_SHARD_REPAIR four-eyes approval.",
            expectedOutcome:
              "Repair plan accurately reports sequence integrity, RECOMPUTE executes immediately with a gl_shard_repairs row, and REBASELINE queues a 202 GL_SHARD_REPAIR approval (ported in both TS and Rust).",
          },
          {
            id: "act09-s03-c06",
            kind: "ROUTE",
            label: "Audit /finance/profitability charts & XLSX export",
            detail:
              "Navigate to /finance/profitability, toggle date ranges and currency filters, inspect gross margin / platform income vs provider/gateway fee expense charts, and click Export XLSX.",
            expectedOutcome:
              "Profitability figures match PLATFORM_INCOME minus FEE_EXPENSE ledger accounts and export cleanly through the shared XLSX pipeline.",
          },
          {
            id: "act09-s03-c07",
            kind: "ROUTE",
            label: "Audit /finance/liquidity clearing ageing & GET /finance/route-caps",
            detail:
              "Navigate to /finance/liquidity to inspect TREASURY vs GATEWAY_CLEARING ageing buckets, merchant liabilities, and route capacity utilization backed by GET /v1/admin/finance/route-caps.",
            expectedOutcome:
              "Clearing ageing buckets, cash cover ratio, and per-route daily/monthly cap utilization render accurately with no stale or NaN values.",
          },
          {
            id: "act09-s03-c08",
            kind: "WORKER",
            label: "Verify LedgerInvariantWorker, LedgerCheckpointWorker, LedgerShardScalerWorker & CommissionNettingWorker",
            detail:
              "Check worker health/logs and trigger a MERCHANT_DIRECT netting cycle to confirm CommissionNettingWorker clears COMMISSION_RECEIVABLE alongside the three ledger maintenance workers.",
            expectedOutcome:
              "All four workers tick cleanly, auto-repair/checkpoints advance without errors, and CommissionNettingWorker posts balanced COMMISSION_NETTING journal entries.",
          },
        ],
        apis: [
          "GET /v1/admin/finance/invariant",
          "GET /v1/admin/finance/gl-accounts/:id",
          "POST /v1/admin/finance/gl-accounts/:id/checkpoint",
          "POST /v1/admin/finance/gl-accounts/:id/shards/scale",
          "GET /v1/admin/finance/gl-accounts/:id/shards/:shardId/repair-plan",
          "POST /v1/admin/finance/gl-accounts/:id/shards/:shardId/repair",
          "GET /v1/admin/finance/profitability",
          "GET /v1/admin/finance/liquidity",
          "GET /v1/admin/finance/route-caps",
        ],
        workers: [
          "LedgerInvariantWorker",
          "LedgerCheckpointWorker",
          "LedgerShardScalerWorker",
          "CommissionNettingWorker",
        ],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "fr-settle-clearing", "cli-parity-replay"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "DEV-063: Shard repair apply uses CAS on (current_balance, line_seq) and GL_SHARD_REPAIR approval execution is ported in pg-gov-exec::finance. Invariant, checkpoint, scaler, and netting workers are ported.",
          deviationIds: ["DEV-063"],
        },
      },
      {
        id: "act09-s04",
        actId: "act-09",
        sceneTitle: "Scene 9.4 · Partner Statements & Reconciliation Pipeline",
        title: "Statement Reconciliation Pipeline & Schedule Monitoring",
        narrative:
          "At end-of-day in Tripoli, Fake Rails generates a clearing statement for Sadaad and Card transactions — including an intentional 1.500 LYD fee variance, a missing local row, and an unknown-attempt settlement proof. Omar configures a Statement Source with ParserConfigBuilder and MismatchPolicyBuilder, completes the sg-run-reconciliation checklist, uploads the raw file (testing SHA-256 deduplication), watches BackgroundJobWorker run settlement sweeps and fee variance true-ups, checks the 500-case overflow cap, and verifies StatementScheduleWorker's missed-statement alarm.",
        portal: "admin-front",
        routePath: "/reconciliation",
        persona: "Treasury Analyst (FINANCE) + Senior Operations Lead (OPERATOR)",
        requiredAuthorities: ["reconciliation.run", "reconciliation.resolve"],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Gateway webhooks and synchronous responses can lie, drop, or charge a slightly different acquirer fee than quoted. Statement reconciliation is the external ground truth that converts GATEWAY_CLEARING into TREASURY (settlement sweeps), books FEE_VARIANCE_TRUE_UP, triggers DISPUTE_INTAKE for statement chargebacks, and opens operator cases for every unexplained discrepancy.",
          underTheHood:
            "Reconciliation has three tabs: (1) Reconciliation Runs with Detail Drawer variances, two-way OperatorCaseDetail links, Download statement (from encrypted shared object storage), and Export run XLSX; (2) Statement Sources with ParserConfigBuilder (column mapping, delimiter, date/amount format) and MismatchPolicyBuilder (tolerance & severity thresholds); (3) Upload & Preview accepting raw-body uploads up to 100 MiB with per-source SHA-256 deduplication and sg-run-reconciliation safeguard gating. POST /reconciliation/upload queues a 202 RECONCILIATION_RUN job processed by BackgroundJobWorker: it posts SETTLEMENT_SWEEP & FEE_VARIANCE_TRUE_UP entries, then invokes ReconciliationFollowUp which opens keyed cases (recon.item:<itemId>) capped at 500 per run plus ONE summary case recon.overflow:<runId>. StatementScheduleWorker evaluates schedule_cron in Africa/Tripoli time every 5 min and opens P2 statement.missing:<source>:<slot> if a slot exceeds the 120-min grace window.",
          keyInvariants: [
            "Duplicate statement uploads for the same source with identical SHA-256 are rejected/deduplicated so settlement sweeps can never double-book.",
            "An UNKNOWN attempt confirmed on a partner statement appends [STATEMENT EVIDENCE run <id>] to attempt.unknown:<id> — it does NOT silently move money without human operator resolution.",
            "ReconciliationFollowUp caps per-run exception cases at 500 and emits exactly one recon.overflow:<runId> summary case to prevent alert storms.",
            "Never edit a partner's statement file to force a match; discrepancies must be resolved through cases or adjustments.",
          ],
          guideRefs: ["b08-06", "b08-10", "b10-05"],
          academyRefs: ["m6", "l-m6-5", "lab-reconciliation-desk"],
          watchOutFor: [
            "DEV-078: Rust StatementScheduleWorker evaluates 5-field cron using fixed UTC+2 (Africa/Tripoli) and rejects non-Tripoli/non-UTC timezones rather than silently mis-evaluating.",
            "Upload & Preview streams raw bytes (up to 100 MiB) — ensure Content-Type and sourceId query/header match the configured parser.",
          ],
        },
        checks: [
          {
            id: "act09-s04-c01",
            kind: "DIALOG",
            label: "Configure a Statement Source using ParserConfigBuilder & MismatchPolicyBuilder (Tab 2)",
            detail:
              "Switch to Tab 2 (Statement Sources), create or edit a Fake Rails statement source using ParserConfigBuilder (column mapping badges, CSV/XLSX parser settings) and MismatchPolicyBuilder (fee/amount variance tolerances) plus a Tripoli schedule_cron.",
            expectedOutcome:
              "Statement source saves with validated parser JSON, mismatch policy, and cron schedule visible in the sources list.",
          },
          {
            id: "act09-s04-c02",
            kind: "UI_BUTTON",
            label: "Preview statement, complete sg-run-reconciliation, and upload raw body (Tab 3)",
            detail:
              "Generate a Fake Rails clearing statement (fr-generate-statement), drop it into Tab 3 (Upload & Preview), inspect parsed preview rows, complete the sg-run-reconciliation checklist, and click Run Reconciliation.",
            expectedOutcome:
              "POST /v1/admin/reconciliation/upload accepts the raw body (up to 100 MiB limit), stages the file in shared object storage, and returns 202 with a queued RECONCILIATION_RUN job ID.",
          },
          {
            id: "act09-s04-c03",
            kind: "INVARIANT",
            label: "Verify per-source SHA-256 deduplication blocks re-uploading the same statement",
            detail:
              "Re-submit the exact same statement file against the same statement source.",
            expectedOutcome:
              "core-back rejects the duplicate upload based on (sourceId, sha256) so no second RECONCILIATION_RUN or duplicate settlement sweep is queued.",
          },
          {
            id: "act09-s04-c04",
            kind: "WORKER",
            label: "Verify BackgroundJobWorker settlement sweeps, fee variance true-ups & ReconciliationFollowUp",
            detail:
              "Wait for the RECONCILIATION_RUN job to finish and inspect resulting journal entries and operator cases.",
            expectedOutcome:
              "Matched settled items post SETTLEMENT_SWEEP (GATEWAY_CLEARING → TREASURY), fee deltas post FEE_VARIANCE_TRUE_UP, statement chargebacks queue DISPUTE_INTAKE, and exceptions open keyed recon.item:<itemId> cases (with 500-case cap + recon.overflow:<runId> verified by unit/synthetic test).",
          },
          {
            id: "act09-s04-c05",
            kind: "DIALOG",
            label: "Inspect Tab 1 Reconciliation Runs Detail Drawer, OperatorCaseDetail links, Download & Export XLSX",
            detail:
              "Open the completed run in Tab 1, review matched vs variance counts in Detail Drawer, click a linked Operator Case to navigate to OperatorCaseDetail, click Download statement, and click Export run.",
            expectedOutcome:
              "Detail Drawer shows bi-directional OperatorCaseDetail links, Download statement streams the vault-decrypted original file, and Export run produces a valid XLSX workbook.",
          },
          {
            id: "act09-s04-c06",
            kind: "WORKER",
            label: "Verify StatementScheduleWorker opens P2 statement.missing:<source>:<slot> on overdue schedules",
            detail:
              "Configure a statement source with a past-due cron slot beyond the 120-minute grace period and let StatementScheduleWorker tick.",
            expectedOutcome:
              "StatementScheduleWorker opens one keyed P2 case statement.missing:<source>:<slot> (kind UNMATCHED_STATEMENT, audited STATEMENT_MISSING) and auto-resolves it when the slot's statement is uploaded.",
          },
          {
            id: "act09-s04-c07",
            kind: "PARITY",
            label: "Verify TS & Rust parity on reconciliation ingestion and StatementScheduleWorker (DEV-078)",
            detail:
              "Confirm Rust executes RECONCILIATION_RUN, ReconciliationFollowUp, and StatementScheduleWorker with Africa/Tripoli UTC+2 cron evaluation.",
            expectedOutcome:
              "Reconciliation items, sweeps, follow-up cases, and statement.missing alerts match TS; non-Tripoli/non-UTC timezones fail closed per DEV-078.",
          },
        ],
        apis: [
          "GET /v1/admin/reconciliation/runs",
          "GET /v1/admin/reconciliation/runs/:id",
          "GET /v1/admin/reconciliation/runs/:id/statement",
          "GET /v1/admin/reconciliation/runs/:id/export",
          "GET /v1/admin/reconciliation/sources",
          "POST /v1/admin/reconciliation/sources",
          "POST /v1/admin/reconciliation/upload",
        ],
        workers: ["BackgroundJobWorker", "StatementScheduleWorker"],
        transcripts: [],
        safeguardCards: ["sg-run-reconciliation"],
        dataActionIds: [
          "fr-generate-statement",
          "fr-settle-clearing",
          "cli-seed-synthetic-compact",
        ],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "DEV-078: Rust StatementScheduleWorker uses a fixed UTC+2 Tripoli offset (accepting Africa/Tripoli and UTC only) and injected NoticeAddressCipher. Core reconciliation ingestion, sweeps, and follow-up case caps match TS.",
          deviationIds: ["DEV-078"],
        },
      },
    ],
  },
  {
    id: "act-10",
    number: 10,
    title: "Post-Payment Money Movement",
    subtitle: "Merchant Statements, Cash-Outs, Maker-Checker Refunds & Vault-Backed Disputes",
    chapterTag: "CHAPTER 10 · PAYOUTS, REFUNDS & DISPUTES",
    storyPrologue:
      "With Al-Noor Tech's clearing balances reconciled, founder Tariq logs into the Merchant Portal to download his cryptographically sealed monthly statement and request his first LYD bank payout. Almost simultaneously, a Tripoli buyer requests a full refund on a Sadaad order and a cardholder opens a chargeback dispute — testing every post-payment money-movement rail, business-hours SLA, refund inquiry dry-run, and encrypted evidence vault.",
    storyEpilogue:
      "Tariq's cash-out clears within the Libyan Sunday–Thursday business-hours SLA (while two real frontend wiring bugs — BUG-01 and BUG-07 — are explicitly surfaced and logged), the customer refund completes via four-eyes Finance approval and single-owner booking, and the chargeback dispute carries AV-scanned encrypted vault evidence with automated T-72h/24h deadlines.",
    personas: [
      "Al-Noor Tech Merchant Admin (MERCHANT_ADMIN)",
      "Finance Director (FINANCE)",
      "Treasury Analyst (FINANCE)",
      "Senior Operations Lead (OPERATOR)",
    ],
    estimatedMinutes: 105,
    steps: [
      {
        id: "act10-s01",
        actId: "act-10",
        sceneTitle: "Scene 10.1 · Merchant Statements & Cash-Out Requests",
        title: "Merchant Monthly Statements & Idempotent Cash-Out Requests",
        narrative:
          "Tariq opens the Merchant Portal to verify his monthly closing balance and wire 5,000.000 LYD to Al-Noor Tech's verified Jumhouria Bank IBAN. Along the way, UAT explicitly verifies two known frontend wiring defects (BUG-07 on /portal/statements route authority registration and BUG-01 on /portal/cashouts calling an unmounted /options/wallets endpoint) while proving that core-back's server-side MFA gate, SHA-256 snapshotHash, KYB payoutAccountHash binding, idempotencyKey, and available-balance minus open-cash-outs guards hold rock-solid.",
        portal: "merchant-front",
        routePath: "/portal/cashouts",
        persona: "Al-Noor Tech Merchant Admin (MERCHANT_ADMIN)",
        requiredAuthorities: [
          "statements.read",
          "statements.export",
          "cashout.read",
          "cashout.request",
          "wallets.read",
        ],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Merchants rely on hash-verified monthly statements for external accounting and tax audits, and on idempotent, MFA-gated cash-outs wired strictly to their KYB-approved payout bank account so a compromised session or double-clicked button can never divert funds or overdraw a wallet.",
          underTheHood:
            "Monthly statements are served by GET /v1/merchant/wallets/:id/statements and exported via .../statements/:month/export (shared XLSX pipeline) with a SHA-256 snapshotHash sealing opening balance, postings, and closing balance. Cash-outs require MFA verification, an idempotencyKey (header or body), and an approved KYB payoutAccountHash snapshot; core-back computes availableBalance = liveWalletBalance − sum(openCashouts) inside a locked transaction before creating the PENDING cash-out. Known UI bugs to reproduce and track: BUG-07 (merchant-front/src/layouts/sections.tsx omits Statements from routesAuthorities even though useSections renders it) and BUG-01 (merchant-front/src/pages/cashouts/index.tsx calls urlsMap.options('wallets') → /options/wallets which is not mounted on merchant-back/core-back).",
          keyInvariants: [
            "Every monthly statement carries a deterministic SHA-256 snapshotHash where closingBalance(M) === openingBalance(M+1).",
            "Cash-out requests MUST verify MFA, match the merchant's KYB-approved payoutAccountHash, and enforce amount <= walletBalance − sum(openCashouts).",
            "Replaying POST /v1/merchant/cashouts with the same idempotencyKey returns the original cash-out rather than creating a second payout.",
            "Edge/UI guards are advisory; core-back enforces authorities even when frontend route maps have bugs like BUG-07.",
          ],
          guideRefs: ["b08-07", "b03-09", "b05-06"],
          academyRefs: ["m6", "l-m6-6", "lab-cashout-adjustments"],
          watchOutFor: [
            "BUG-07: Navigating directly to /portal/statements fails or triggers default-deny in merchant-front router guard because Statements is missing from routesAuthorities in merchant-front/src/layouts/sections.tsx.",
            "BUG-01: Opening /portal/cashouts triggers a 404 on GET /v1/merchant/options/wallets when populating the wallet selector dropdown.",
          ],
        },
        checks: [
          {
            id: "act10-s01-c01",
            kind: "ROUTE",
            label: "Reproduce BUG-07 on /portal/statements & verify backend statement endpoint",
            detail:
              "Click Statements (/portal/statements) in merchant-front as MERCHANT_ADMIN and observe the router guard behavior against merchant-front/src/layouts/sections.tsx routesAuthorities, then verify GET /v1/merchant/wallets/:id/statements directly.",
            expectedOutcome:
              "BUG-07 is confirmed if the frontend guard blocks Statements due to missing routesAuthorities entry, while GET /v1/merchant/wallets/:id/statements returns 200 with monthly statement rows and snapshotHash.",
          },
          {
            id: "act10-s01-c02",
            kind: "API",
            label: "Verify monthly statement snapshotHash & XLSX export",
            detail:
              "Download a monthly statement via GET /v1/merchant/wallets/:id/statements/:month/export and verify opening balance, transactions, closing balance, and SHA-256 snapshotHash.",
            expectedOutcome:
              "Response delivers a valid XLSX workbook from the shared pipeline; closing balance equals opening balance plus net ledger movements and matches snapshotHash.",
          },
          {
            id: "act10-s01-c03",
            kind: "ROUTE",
            label: "Open /portal/cashouts & reproduce BUG-01 (/options/wallets 404)",
            detail:
              "Navigate to /portal/cashouts with browser DevTools Network tab open and click Request Cash-Out.",
            expectedOutcome:
              "Observe GET /v1/merchant/options/wallets returning 404 (BUG-01: unmounted options endpoint in merchant-front/src/pages/cashouts/index.tsx:76); document failure while proceeding to verify core API behavior.",
          },
          {
            id: "act10-s01-c04",
            kind: "API",
            label: "Verify MFA-gated cash-out refusal without valid step-up token",
            detail:
              "Submit POST /v1/merchant/cashouts without MFA step-up verification or with an expired OTP code.",
            expectedOutcome:
              "core-back refuses the cash-out request with 403/401 MFA required; no cash-out row is created.",
          },
          {
            id: "act10-s01-c05",
            kind: "INVARIANT",
            label: "Verify KYB payoutAccountHash binding & available balance minus open cash-outs guard",
            detail:
              "Attempt a cash-out exceeding (walletBalance − openCashouts), then attempt a valid cash-out after verifying the merchant's KYB payoutAccountHash is snapshotted onto the request.",
            expectedOutcome:
              "Overdraft attempt is rejected with 409 INSUFFICIENT_AVAILABLE_BALANCE; valid request snapshots the verified KYB payoutAccountHash so later bank edits cannot hijack an in-flight wire.",
          },
          {
            id: "act10-s01-c06",
            kind: "INVARIANT",
            label: "Verify idempotencyKey replay protection via header and body",
            detail:
              "Replay POST /v1/merchant/cashouts twice with the same Idempotency-Key header (and test body idempotencyKey).",
            expectedOutcome:
              "Second request returns the exact existing PENDING cash-out ID without creating a duplicate payout row or double-reserving available balance.",
          },
          {
            id: "act10-s01-c07",
            kind: "PARITY",
            label: "Confirm TS & Rust parity on merchant statements and cash-out creation",
            detail:
              "Compare GET /v1/merchant/wallets/:id/statements and POST /v1/merchant/cashouts responses, snapshotHash, and error codes across TS and Rust.",
            expectedOutcome:
              "Both stacks enforce identical MFA, payoutAccountHash, balance-minus-open-cashouts, and idempotency semantics (and both expose the frontend-only BUG-01/BUG-07 identically).",
          },
        ],
        apis: [
          "GET /v1/merchant/wallets/:id/statements",
          "GET /v1/merchant/wallets/:id/statements/:month/export",
          "GET /v1/merchant/options/wallets (BUG-01 unmounted)",
          "GET /v1/merchant/cashouts",
          "POST /v1/merchant/cashouts",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["sbx-seed-demo", "sbx-seed-history"],
        rustParity: {
          status: "EXACT",
          note: "Merchant statement generation, XLSX export, and idempotent MFA-gated cash-out creation match identically between TS and Rust. BUG-01 and BUG-07 are frontend/BFF wiring defects affecting both stacks.",
        },
        knownBugIds: ["BUG-01", "BUG-07"],
      },
      {
        id: "act10-s02",
        actId: "act-10",
        sceneTitle: "Scene 10.2 · Admin Cash-Out Processing & Libyan SLA",
        title: "Admin Cash-Out Processing & Libyan Business-Hours SLA",
        narrative:
          "Salma opens /cashouts in the Admin Portal to process Al-Noor Tech's 5,000.000 LYD payout. She checks the currency-aware SummaryExportCard, opens the Detail Drawer to verify the snapshotted bank destination and clean AML status, executes a direct single-actor Process (and tests Reject on a second test request) gated by sg-process-cashout and sg-reject-cashout, traces the posted CASHOUT journal entry, and verifies DeadlineWorker's Sunday–Thursday Libyan business-hours SLA escalation.",
        portal: "admin-front",
        routePath: "/cashouts",
        persona: "Finance Director (FINANCE)",
        requiredAuthorities: ["cashout.process"],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Payouts turn digital wallet balances into irreversible bank wires. Finance operators need instant visibility into wallet liquidity, snapshotted IBANs, and AML clearance — plus strict Libyan banking-week (Sunday–Thursday) SLA monitoring so merchants are never left waiting silently for their funds.",
          underTheHood:
            "/cashouts provides Open, History, and All tabs plus a currency-aware SummaryExportCard. Unlike adjustments, executeCashout is currently a direct single-actor audited Finance action gated by safeguard cards sg-process-cashout (Process) and sg-reject-cashout (Reject): processing posts the CASHOUT ledger scenario (debiting MERCHANT_WALLET, crediting TREASURY) and exposes a clickable JournalEntryDrawer link. DeadlineWorker's cashoutDeadlines evaluator measures elapsed time strictly within Libyan business hours (Sunday–Thursday, Africa/Tripoli): at 75% SLA it sends a reminder, at 100% it opens P2 operator case cashout.sla:<id>:1, and at 200% it escalates to P1 case cashout.sla:<id>:2.",
          keyInvariants: [
            "Processing a cash-out atomically updates status, posts the balanced CASHOUT journal entry (MERCHANT_WALLET → TREASURY), writes outbox notices, and logs an immutable audit event.",
            "Rejecting a cash-out frees the merchant's reserved available balance immediately and requires a written reason recorded in audit_log.",
            "Cash-out SLA clocks count only Libyan business hours (Sunday–Thursday, Africa/Tripoli), excluding Friday/Saturday weekends.",
            "A wallet with an active freeze or blocking AML hold cannot complete cash-out execution.",
          ],
          guideRefs: ["b08-07", "b08-13"],
          academyRefs: ["m6", "l-m6-6", "lab-cashout-adjustments"],
          watchOutFor: [
            "Cash-out processing is single-actor today (no second Finance approval queue) — completing the sg-process-cashout checklist and verifying the snapshotted IBAN is critical before confirming.",
            "SummaryExportCard aggregates totals per currency; never sum LYD and USD into a single blended total.",
          ],
        },
        checks: [
          {
            id: "act10-s02-c01",
            kind: "ROUTE",
            label: "Navigate /cashouts Open, History, and All tabs & verify currency-aware SummaryExportCard",
            detail:
              "Switch across Open, History, and All tabs on /cashouts, inspect per-currency totals in SummaryExportCard, and trigger Summary/List XLSX export.",
            expectedOutcome:
              "Tabs partition PENDING/PROCESSING vs COMPLETED/REJECTED accurately, SummaryExportCard separates LYD and USD totals cleanly, and XLSX exports download without error.",
          },
          {
            id: "act10-s02-c02",
            kind: "DIALOG",
            label: "Inspect Detail Drawer wallet balance, snapshotted destination & AML checks",
            detail:
              "Click Al-Noor Tech's pending cash-out row to open the Detail Drawer and inspect wallet live balance, KYB payoutAccountHash/bank details snapshot, and AML/freeze status indicators.",
            expectedOutcome:
              "Detail Drawer renders the exact bank snapshot captured at request time, live wallet balance, and clear AML/wallet eligibility indicators.",
          },
          {
            id: "act10-s02-c03",
            kind: "UI_BUTTON",
            label: "Process cash-out with sg-process-cashout & verify single-actor executeCashout",
            detail:
              "Click Process, complete every checkbox in the sg-process-cashout safeguard card, enter the bank transfer reference, and confirm.",
            expectedOutcome:
              "POST /v1/admin/cashouts/:id/process returns 200, executes single-actor executeCashout, transitions status to COMPLETED, decrements MERCHANT_WALLET, and emits a merchant payout notification.",
          },
          {
            id: "act10-s02-c04",
            kind: "LINK",
            label: "Open posted CASHOUT journal entry from Detail Drawer via JournalEntryDrawer",
            detail:
              "Click the linked Journal Entry ID on the completed cash-out in the Detail Drawer.",
            expectedOutcome:
              "JournalEntryDrawer opens showing balanced DEBIT MERCHANT_WALLET / CREDIT TREASURY lines for the exact LYD dirham amount.",
          },
          {
            id: "act10-s02-c05",
            kind: "UI_BUTTON",
            label: "Reject a second pending cash-out with sg-reject-cashout",
            detail:
              "Select a secondary test cash-out, click Reject, complete sg-reject-cashout, supply a written rejection reason, and submit.",
            expectedOutcome:
              "POST /v1/admin/cashouts/:id/reject transitions the cash-out to REJECTED, restores the merchant's available cash-out capacity, and audits the rejection reason.",
          },
          {
            id: "act10-s02-c06",
            kind: "WORKER",
            label: "Verify DeadlineWorker cashoutDeadlines (Sun–Thu Libyan business hours: 75%, 100% P2, 200% P1)",
            detail:
              "Verify DeadlineWorker's cashoutDeadlines rule against aged open cash-outs (or showcase seed) across Friday/Saturday non-working days vs Sunday–Thursday business hours.",
            expectedOutcome:
              "75% triggers a reminder notice, 100% opens keyed P2 case cashout.sla:<id>:1, and 200% escalates to P1 case cashout.sla:<id>:2; Friday/Saturday hours do not advance the clock.",
          },
          {
            id: "act10-s02-c07",
            kind: "PARITY",
            label: "Confirm TS & Rust parity on executeCashout and cashoutDeadlines",
            detail:
              "Compare Process/Reject responses, ledger journal entries, and DeadlineWorker SLA keys on TS vs Rust.",
            expectedOutcome:
              "Both stacks execute identical CASHOUT postings, audit events, and cashout.sla:<id>:{1,2} operator cases.",
          },
        ],
        apis: [
          "GET /v1/admin/cashouts",
          "GET /v1/admin/cashouts/summary",
          "GET /v1/admin/cashouts/export",
          "GET /v1/admin/cashouts/summary/export",
          "GET /v1/admin/cashouts/:id",
          "POST /v1/admin/cashouts/:id/process",
          "POST /v1/admin/cashouts/:id/reject",
        ],
        workers: ["DeadlineWorker"],
        transcripts: [],
        safeguardCards: ["sg-process-cashout", "sg-reject-cashout"],
        dataActionIds: ["sbx-seed-demo", "cli-seed-case-showcase"],
        rustParity: {
          status: "EXACT",
          note: "Admin cash-out listing, summary/XLSX export, executeCashout process/reject, and DeadlineWorker cashoutDeadlines match TS identically.",
        },
      },
      {
        id: "act10-s03",
        actId: "act-10",
        sceneTitle: "Scene 10.3 · Maker-Checker Adjustments & Refund Inquiry",
        title: "Adjustments, Maker-Checker Refunds & Refund Inquiry Worker",
        narrative:
          "A buyer returns an order paid through Al-Noor Tech's Sadaad link. Omar launches /adjustments prefilled from the transaction via ?attemptId=&merchantId=, completes sg-propose-adjustment to propose a REFUND (and tests MANUAL_CREDIT/MANUAL_DEBIT/CORRECTION/CHARGEBACK modals), watches the 202 ADJUSTMENT approval require a FINANCE-only checker, observes the queued ADJUSTMENT_EXECUTION job call finalizeRefundAdjustment as single booking owner, and verifies AUTO-20 REFUND_INQUIRY dry-run behavior when a rail returns UNKNOWN.",
        portal: "admin-front",
        routePath: "/adjustments",
        persona: "Treasury Analyst (FINANCE, Maker) + Finance Director (FINANCE, Checker)",
        requiredAuthorities: ["adjustments.propose", "approvals.approve"],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Manual adjustments and refunds directly alter merchant wallets and platform income. Enforcing four-eyes approval with FINANCE as the sole eligible checker — plus single-owner booking after gateway confirmation — prevents both unauthorized balance tampering and double-booked refunds when an upstream rail times out.",
          underTheHood:
            "/adjustments offers Open, Executed, and All tabs and supports ?attemptId=&merchantId= URL prefill from Transactions. Proposing any adjustment (REFUND, MANUAL_CREDIT, MANUAL_DEBIT, CORRECTION, CHARGEBACK) requires sg-propose-adjustment and returns 202 with an ADJUSTMENT approval request. Only a different FINANCE user may approve it (DOMAIN_CHECKER_ROLES). Approving queues an ADJUSTMENT_EXECUTION background job (202 QUEUED): for gateway refunds, finalizeRefundAdjustment is the sole ledger booking owner. If the rail answers UNKNOWN, createRefundInquiryScheduler chains REFUND_INQUIRY jobs (60s–1h backoff over 24h) on rails with capabilities.refund_idempotent; under REFUND_INQUIRY_DRY_RUN=true (default), a definitive answer audits REFUND_INQUIRY_DRY_RUN and hands off to operator case refund.inquiry:<adjustmentId>.",
          keyInvariants: [
            "ADJUSTMENT approvals accept FINANCE as the sole checker role and enforce maker ≠ checker.",
            "Executed adjustments are immutable — mistakes are corrected only by an offsetting adjustment, never edited in place.",
            "finalizeRefundAdjustment is the single booking owner for refund ledger postings so retries/inquiries can never double-book a refund.",
            "With REFUND_INQUIRY_DRY_RUN=true, AUTO-20 never silently books a reconciled refund; it audits REFUND_INQUIRY_DRY_RUN and opens refund.inquiry:<adjustmentId>.",
          ],
          guideRefs: ["b08-08", "b08-13", "b04-05"],
          academyRefs: ["m6", "l-m6-6", "lab-cashout-adjustments"],
          watchOutFor: [
            "Approving an ADJUSTMENT returns 202 QUEUED (not immediate completion) — always follow the queued ADJUSTMENT_EXECUTION job to verify final EXECUTED vs FAILED state.",
            "Rails lacking capabilities.refund_idempotent skip automatic replay and open refund.inquiry:<adjustmentId> immediately to avoid duplicate external refunds.",
          ],
        },
        checks: [
          {
            id: "act10-s03-c01",
            kind: "ROUTE",
            label: "Open /adjustments with ?attemptId=&merchantId= query prefill & check Open/Executed/All tabs",
            detail:
              "Navigate to /adjustments?attemptId=<id>&merchantId=<id> (as linked from Transactions) and inspect Open, Executed, and All tabs.",
            expectedOutcome:
              "Query parameters prefill the Propose modal's attempt and merchant fields automatically, and all three status tabs load cleanly.",
          },
          {
            id: "act10-s03-c02",
            kind: "DIALOG",
            label: "Verify Propose modal across REFUND, MANUAL_CREDIT, MANUAL_DEBIT, CORRECTION & CHARGEBACK",
            detail:
              "Open the Propose Adjustment modal, toggle through all 5 adjustment types (REFUND, MANUAL_CREDIT, MANUAL_DEBIT, CORRECTION, CHARGEBACK), confirm dynamic field validation, and complete sg-propose-adjustment for a REFUND.",
            expectedOutcome:
              "POST /v1/admin/adjustments validates type-specific fields, requires sg-propose-adjustment confirmation, and returns 202 with an ADJUSTMENT approval request.",
          },
          {
            id: "act10-s03-c03",
            kind: "INVARIANT",
            label: "Verify FINANCE is the sole allowed checker role for ADJUSTMENT approvals",
            detail:
              "Attempt to approve the ADJUSTMENT request as SECURITY_ADMIN or COMPLIANCE (non-FINANCE), then approve as a second independent FINANCE user.",
            expectedOutcome:
              "Non-FINANCE roles receive 403 DOMAIN_CHECKER_REQUIRED; the second FINANCE checker succeeds with 202 QUEUED, enqueueing an ADJUSTMENT_EXECUTION job.",
          },
          {
            id: "act10-s03-c04",
            kind: "WORKER",
            label: "Verify ADJUSTMENT_EXECUTION job & finalizeRefundAdjustment single booking owner",
            detail:
              "Monitor BackgroundJobWorker processing ADJUSTMENT_EXECUTION for the approved Sadaad refund and inspect the resulting FULL_REFUND journal entry.",
            expectedOutcome:
              "Adjustment transitions PENDING → EXECUTING → EXECUTED with exactly one balanced FULL_REFUND journal entry posted by finalizeRefundAdjustment; re-running the job is idempotent.",
          },
          {
            id: "act10-s03-c05",
            kind: "WORKER",
            label: "Verify BackgroundJobWorker REFUND_INQUIRY with REFUND_INQUIRY_DRY_RUN=true",
            detail:
              "Use Fake Rails chaos preset (fr-chaos-preset) to force an UNKNOWN refund response on an idempotent rail, then observe BackgroundJobWorker scheduling REFUND_INQUIRY under REFUND_INQUIRY_DRY_RUN=true.",
            expectedOutcome:
              "Adjustment remains EXECUTING, REFUND_INQUIRY polls with 60s–1h backoff, and upon a definitive gateway answer audits REFUND_INQUIRY_DRY_RUN and opens operator case refund.inquiry:<adjustmentId> without auto-booking.",
          },
          {
            id: "act10-s03-c06",
            kind: "PARITY",
            label: "Confirm TS & Rust parity on ADJUSTMENT approval execution & refund inquiry",
            detail:
              "Execute an ADJUSTMENT approval on both TS and Rust stacks via pg-gov-exec::finance.",
            expectedOutcome:
              "Both stacks enforce FINANCE sole-checker, queue ADJUSTMENT_EXECUTION with 202, and book identical FULL_REFUND ledger lines.",
          },
        ],
        apis: [
          "GET /v1/admin/adjustments",
          "POST /v1/admin/adjustments",
          "POST /v1/admin/approvals/:id/approve",
          "GET /v1/admin/jobs",
        ],
        workers: ["BackgroundJobWorker"],
        transcripts: [],
        safeguardCards: ["sg-propose-adjustment"],
        dataActionIds: ["sbx-seed-demo", "fr-chaos-preset", "cli-seed-case-showcase"],
        rustParity: {
          status: "EXACT",
          note: "ADJUSTMENT is one of the 14 ported subjects in pg-gov-exec::finance; ADJUSTMENT_EXECUTION and AUTO-20 REFUND_INQUIRY match TS.",
        },
      },
      {
        id: "act10-s04",
        actId: "act-10",
        sceneTitle: "Scene 10.4 · Chargebacks, Encrypted Evidence & Dispute Deadlines",
        title: "Disputes & Chargebacks — Merchant & Admin Encrypted Vault Evidence",
        narrative:
          "A cardholder challenges a 1,250.000 LYD purchase at Al-Noor Tech. The dispute enters via DISPUTE_INTAKE (and we also verify manual POST /disputes), immediately reserving funds into CHARGEBACK_RESERVE. Tariq uploads signed delivery proof through /portal/disputes into the encrypted shared object-storage vault — where AV scanning blocks downloads until status reaches ACTIVE — while Finance/Ops reviews the evidence in /disputes, submits the representment package, and verifies DeadlineWorker's T-72h/24h reminders, auto-expiry to EXPIRED, dispute.closed outbox event, and 30-day ruling SLA.",
        portal: "admin-front",
        routePath: "/disputes",
        persona: "Al-Noor Tech Merchant Admin (MERCHANT_ADMIN) + Finance/Ops Dispute Handler (FINANCE)",
        requiredAuthorities: ["dispute:read", "payments.read"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "Chargebacks carry rigid card-scheme response windows and sensitive customer PII (invoices, delivery receipts, ID copies). Storing dispute evidence in the encrypted shared object-storage vault with mandatory AV scanning prevents malware delivery to staff and card networks, while automated CHARGEBACK_RESERVE entries protect the platform if a merchant withdraws funds before a ruling.",
          underTheHood:
            "Disputes enter either asynchronously via a DISPUTE_INTAKE background job (from a gateway webhook or statement CHARGEBACK row, deduplicated on gateway + externalRef) or manually via POST /v1/admin/disputes, setting evidence_due_at and drafting/posting CHARGEBACK_RESERVE ledger movements. Merchants respond on /portal/disputes and attach files via POST /v1/merchant/disputes/:id/attachments: blobs are encrypted via the shared object-storage SDK (pgos1 + per-object DEK wrapped by KEK) and held in STAGING/QUARANTINE until ClamAV marks them ACTIVE (infected files stay quarantined and blocked from download). On /disputes, staff inspect attachments, submit evidence, and resolve outcomes (CHARGEBACK_WON / CHARGEBACK_RESERVE_AND_LOST). DeadlineWorker's disputeDeadlines checks T-72h and T-24h reminders, auto-expires unanswered disputes past evidence_due_at to EXPIRED (emitting dispute.closed on the outbox), and tracks the 30-day scheme ruling SLA.",
          keyInvariants: [
            "Dispute attachments are encrypted at rest in shared object storage and MUST NOT be downloadable while AV status is PENDING or QUARANTINED — only ACTIVE objects stream.",
            "Intake immediately protects platform liquidity via CHARGEBACK_RESERVE ledger postings (and drafts finance approval for chargeback settlement).",
            "Unanswered disputes past evidence_due_at auto-transition to EXPIRED and publish a dispute.closed outbox event without human intervention.",
            "Dispute deletion/retention respects storage_object_locks and legal holds (Rust DEV-078 also removes dispute_attachments before disputes due to ON DELETE RESTRICT).",
          ],
          guideRefs: ["b08-09", "b08-08", "b12-12"],
          academyRefs: ["m6", "l-m6-7"],
          watchOutFor: [
            "Test both a clean PDF/PNG upload (transitions to ACTIVE) and an EICAR test string if ClamAV is live to confirm quarantine enforcement.",
            "Verify merchant-front /portal/disputes only shows Al-Noor Tech's own disputes (strict tenant isolation).",
          ],
        },
        checks: [
          {
            id: "act10-s04-c01",
            kind: "API",
            label: "Create disputes via DISPUTE_INTAKE job & manual POST /v1/admin/disputes",
            detail:
              "Trigger a dispute via DISPUTE_INTAKE (from statement CHARGEBACK row or webhook) and also open one manually via POST /v1/admin/disputes with an evidence_due_at deadline.",
            expectedOutcome:
              "Dispute rows are created (deduplicated on gateway + externalRef), evidence_due_at is populated, and CHARGEBACK_RESERVE ledger postings/drafts appear immediately.",
          },
          {
            id: "act10-s04-c02",
            kind: "ROUTE",
            label: "Merchant Respond & encrypted attachment upload on /portal/disputes",
            detail:
              "Sign in to merchant-front as Tariq, open /portal/disputes, enter a representment response, and upload an invoice PDF via POST /v1/merchant/disputes/:id/attachments.",
            expectedOutcome:
              "Attachment is stored encrypted in shared object storage, linked to the dispute with a storage_object_lock, and initially shows AV scan pending until scanned.",
          },
          {
            id: "act10-s04-c03",
            kind: "INVARIANT",
            label: "Verify AV quarantine blocks download until ACTIVE, then verify Download & Delete",
            detail:
              "Attempt to download a QUARANTINED / not-yet-ACTIVE attachment (expect 403/409 block), verify clean attachment becomes ACTIVE and downloads cleanly, and test merchant Delete of an unsubmitted attachment.",
            expectedOutcome:
              "Quarantined/unscanned files are refused; ACTIVE files stream decrypted with verified integrity; deleted draft attachments detach cleanly.",
          },
          {
            id: "act10-s04-c04",
            kind: "DIALOG",
            label: "Admin /disputes Detail Drawer: inspect attachments, submit evidence & trace CHARGEBACK_RESERVE",
            detail:
              "Open the dispute in admin-front /disputes Detail Drawer, download the merchant's ACTIVE vault evidence, click Submit Evidence, and inspect the linked CHARGEBACK_RESERVE journal entries.",
            expectedOutcome:
              "Dispute advances to EVIDENCE_SUBMITTED, audit_log records the submission, and CHARGEBACK_RESERVE postings balance cleanly in the ledger.",
          },
          {
            id: "act10-s04-c05",
            kind: "WORKER",
            label: "Verify DeadlineWorker disputeDeadlines: T-72h/24h reminders, auto-EXPIRED, dispute.closed & 30d ruling SLA",
            detail:
              "Verify DeadlineWorker disputeDeadlines across an approaching deadline (T-72h and T-24h reminders), a lapsed evidence_due_at (auto-expire to EXPIRED + dispute.closed outbox row), and an open submitted dispute approaching the 30-day ruling SLA.",
            expectedOutcome:
              "Reminders queue at T-72h and T-24h, lapsed disputes transition automatically to EXPIRED emitting dispute.closed on the outbox, and overdue scheme rulings raise the 30d SLA alert.",
          },
          {
            id: "act10-s04-c06",
            kind: "PARITY",
            label: "Verify TS & Rust parity on dispute intake, vault attachments & disputeDeadlines",
            detail:
              "Check dispute attachment upload/download via pg_objstore and DeadlineWorker disputeDeadlines on Rust.",
            expectedOutcome:
              "Encrypted vault locks, AV quarantine gating, CHARGEBACK_RESERVE ledger entries, and EXPIRED transitions match TS identically.",
          },
        ],
        apis: [
          "GET /v1/admin/disputes",
          "POST /v1/admin/disputes",
          "POST /v1/admin/disputes/:id/submit-evidence",
          "GET /v1/merchant/disputes",
          "POST /v1/merchant/disputes/:id/respond",
          "POST /v1/merchant/disputes/:id/attachments",
          "GET /v1/merchant/disputes/:id/attachments/:attachmentId",
          "DELETE /v1/merchant/disputes/:id/attachments/:attachmentId",
        ],
        workers: ["BackgroundJobWorker", "DeadlineWorker", "ObjectStorageMaintenanceWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-case-showcase", "sbx-seed-demo"],
        rustParity: {
          status: "EXACT",
          note: "Dispute intake, encrypted pg_objstore attachments with AV quarantine gating, CHARGEBACK_RESERVE ledger postings, and DeadlineWorker disputeDeadlines are ported and parity-matched.",
        },
      },
    ],
  },
  {
    id: "act-11",
    number: 11,
    title: "Four-Eyes Governance",
    subtitle: "Approvals Queue, 22-Subject Rust Parity, Emergency Asymmetry & Hash-Chained Audit",
    chapterTag: "CHAPTER 11 · GOVERNANCE & IMMUTABLE AUDIT",
    storyPrologue:
      "Libya's Central Bank inspectors arrive to audit the gateway's internal controls. They want mathematical proof that no single employee — not even a super-admin or system automation account — can approve their own sensitive change, that emergency brakes auto-lift if left unratified after 48 hours, that Rust's governance executor fails closed on unported subjects rather than faking success, and that the dedicated hash-chained audit database detects even a single tampered byte.",
    storyEpilogue:
      "Three independent maker ≠ checker layers (UI, middleware, PostgreSQL trigger) hold firm, all 14 ported Rust approval subjects match TS while all 8 deferred subjects return explicit 501 APPROVAL_SUBJECT_NOT_PORTED, an emergency suspension on Al-Noor Tech proves both extension and +48h auto-lift, and the dedicated SHA-256 audit chain plus 24h Vault-signed anchors pass forensic verification with OD-4 retention never touching ledger, AML, or KYB records.",
    personas: [
      "Security Admin (SECURITY_ADMIN)",
      "Compliance Officer (COMPLIANCE)",
      "MLRO (MLRO)",
      "Finance Director (FINANCE)",
    ],
    estimatedMinutes: 115,
    steps: [
      {
        id: "act11-s01",
        actId: "act-11",
        sceneTitle: "Scene 11.1 · Approvals Queue & Three-Layer Maker ≠ Checker",
        title: "Approvals Queue, JsonDiffViewer & Three-Layer Maker ≠ Checker Proof",
        narrative:
          "The CBL auditor watches Security Admin Karim and Compliance Officer Huda work the /approvals queue across all 9 filters and 27 subject types. Karim attempts to self-approve his own pending change — testing UI button disablement, server middleware assertCheckerIsNotMaker, PostgreSQL CHECK/trigger guards, DOMAIN_CHECKER_ROLES, and SYSTEM_AUTOMATION rejection — before Huda reviews the humanized RFC-6902 JsonDiffViewer, completes sg-approve-request / sg-reject-request, and clears stale requests with Bulk Reject.",
        portal: "admin-front",
        routePath: "/approvals",
        persona: "Security Admin (SECURITY_ADMIN, Maker) + Compliance Officer (COMPLIANCE, Checker)",
        requiredAuthorities: ["approvals.approve", "approvals.reject"],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Four-eyes governance is the backbone of institutional trust. Relying solely on hiding a frontend button is theatre; true defense-in-depth enforces maker ≠ checker simultaneously in the UI, the API middleware/dispatcher, and the PostgreSQL schema/triggers, while restricting each subject family to qualified domain checkers.",
          underTheHood:
            "/approvals offers Pending, History, and All tabs, 9 filter controls (domain, subjectType across 27 subject types, state, maker, checker, search, date range, emergency/expiring flags), and Bulk Reject via POST /v1/admin/approvals/bulk-reject. Clicking any row opens the Review Drawer displaying a humanized RFC-6902 JSON Patch diff via @pg/ui JsonDiffViewer plus subjectContext, canCheck, canApprove, and checkBlockedReason. Actions are gated by sg-approve-request and sg-reject-request. Server-side, assertCheckerIsNotMaker returns 409 APPROVAL_MAKER_EQUALS_CHECKER, SYSTEM_AUTOMATION (system-drafter@payment-gateway.internal) is rejected with 403 AUTOMATION_CANNOT_ACT_AS_CHECKER, DOMAIN_CHECKER_ROLES returns 403 DOMAIN_CHECKER_REQUIRED for wrong roles, and PostgreSQL CHECK/triggers block self-approval even on raw SQL.",
          keyInvariants: [
            "Maker ≠ Checker is enforced at 3 independent layers: UI (canApprove=false + disabled button), API/dispatcher (409 APPROVAL_MAKER_EQUALS_CHECKER), and PostgreSQL constraint/trigger.",
            "SYSTEM_AUTOMATION can draft proposals (e.g. from automated intake) but can NEVER act as checker (403 AUTOMATION_CANNOT_ACT_AS_CHECKER).",
            "Every subject with a DOMAIN_CHECKER_ROLES entry refuses unauthorized roles with 403 DOMAIN_CHECKER_REQUIRED.",
            "Stale base_version conflicts refuse execution cleanly instead of silently overwriting concurrent changes.",
          ],
          guideRefs: ["b04-01", "b04-03", "b04-05", "b04-06"],
          academyRefs: ["m3", "l-m3-1", "l-m3-2", "l-m3-3", "lab-approval-desk"],
          watchOutFor: [
            "Bulk Reject requires a mandatory written reason and checklist confirmation; never bulk-reject emergency ratifications without reviewing the underlying suspension.",
            "Expired requests (7d standard, 3d for join/AML/operator-case/adjustment/regulatory subjects) become final EXPIRED and cannot be approved.",
          ],
        },
        checks: [
          {
            id: "act11-s01-c01",
            kind: "ROUTE",
            label: "Navigate /approvals Pending/History/All tabs, 9 filters & 27 subject types",
            detail:
              "Open /approvals, inspect summary badges (totalPending, expiringSoon, emergencyDue, oldestAgeHours), cycle Pending/History/All tabs, and exercise all 9 filters including the 27 subject-type selector.",
            expectedOutcome:
              "GET /v1/admin/approvals and /summary return accurate counts and filter cleanly across all 27 subject types.",
          },
          {
            id: "act11-s01-c02",
            kind: "DIALOG",
            label: "Inspect Review Drawer humanized RFC-6902 JsonDiffViewer",
            detail:
              "Open a pending merchant sensitive-field edit or wallet/pricing approval in the Review Drawer.",
            expectedOutcome:
              "JsonDiffViewer renders readable before/after RFC-6902 patch diffs, maker rationale, base_version metadata, and subjectContext without leaking secret fields.",
          },
          {
            id: "act11-s01-c03",
            kind: "INVARIANT",
            label: "Prove Layer 1 (UI) & Layer 2 (API assertCheckerIsNotMaker) block self-approval",
            detail:
              "As the maker, open your own pending approval in the UI (verify Approve is disabled with checkBlockedReason), then bypass the UI and send POST /v1/admin/approvals/:id/approve with the maker's session token.",
            expectedOutcome:
              "UI disables Approve explaining maker cannot approve own request; direct API call is rejected with 409 APPROVAL_MAKER_EQUALS_CHECKER.",
          },
          {
            id: "act11-s01-c04",
            kind: "INVARIANT",
            label: "Prove Layer 3 (PostgreSQL CHECK/trigger) blocks self-approval at DB level",
            detail:
              "Run a rolled-back SQL test attempting to set checker_user_id = maker_user_id on approval_requests.",
            expectedOutcome:
              "PostgreSQL rejects the UPDATE via CHECK constraint / trigger; self-approval is mathematically impossible even outside the application layer.",
          },
          {
            id: "act11-s01-c05",
            kind: "INVARIANT",
            label: "Verify DOMAIN_CHECKER_ROLES & SYSTEM_AUTOMATION checker prohibition",
            detail:
              "Attempt to approve a domain-restricted subject (e.g. ADJUSTMENT or AML_CASE) with an ineligible role, and verify SYSTEM_AUTOMATION cannot approve.",
            expectedOutcome:
              "Ineligible roles receive 403 DOMAIN_CHECKER_REQUIRED listing allowedRoles; SYSTEM_AUTOMATION receives 403 AUTOMATION_CANNOT_ACT_AS_CHECKER.",
          },
          {
            id: "act11-s01-c06",
            kind: "UI_BUTTON",
            label: "Approve & Reject with sg-approve-request / sg-reject-request and test Bulk Reject",
            detail:
              "As an independent authorized checker, approve one request using sg-approve-request, reject another using sg-reject-request, and select multiple pending test requests to execute Bulk Reject (POST /v1/admin/approvals/bulk-reject).",
            expectedOutcome:
              "Approved item transitions to EXECUTED (or 202 QUEUED for ADJUSTMENT), rejected items capture written reasons, and Bulk Reject cleanly rejects all selected eligible rows.",
          },
        ],
        apis: [
          "GET /v1/admin/approvals",
          "GET /v1/admin/approvals/summary",
          "GET /v1/admin/approvals/:id",
          "POST /v1/admin/approvals/:id/approve",
          "POST /v1/admin/approvals/:id/reject",
          "POST /v1/admin/approvals/bulk-reject",
        ],
        workers: ["ExpiryHousekeepingWorker"],
        transcripts: [],
        safeguardCards: ["sg-approve-request", "sg-reject-request"],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-case-showcase"],
        rustParity: {
          status: "EXACT",
          note: "Queue listing, summary, bulk-reject, three-layer maker ≠ checker, SYSTEM_AUTOMATION ban, and DOMAIN_CHECKER_ROLES match identically between TS and Rust.",
        },
      },
      {
        id: "act11-s02",
        actId: "act-11",
        sceneTitle: "Scene 11.2 · 22-Subject Rust Governance Parity Matrix",
        title: "Rust Parity Check Across All 22 Executable Approval Subjects",
        narrative:
          "Before cutting any traffic over to the Rust core-rs backend, Karim runs a systematic parity matrix across all 22 executable approval subjects defined in GovernanceExecution.ts. He verifies that all 14 ported commerce and finance subjects execute identically on TS and Rust — and confirms that the 8 deferred subjects fail closed on Rust with an explicit 501 APPROVAL_SUBJECT_NOT_PORTED rather than silently mutating state or pretending they ran.",
        portal: "cli-backend",
        routePath: "/approvals",
        persona: "Security Admin (SECURITY_ADMIN) + Rust Port Verification Engineer",
        requiredAuthorities: ["approvals.approve", "security:read"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "During an incremental TypeScript-to-Rust migration, the single most dangerous failure mode is a stubbed governance handler that marks an approval EXECUTED without applying the underlying change. Rust's pg-gov-exec crate solves this by splitting the 14 ported subjects into commerce.rs and finance.rs and failing closed with 501 APPROVAL_SUBJECT_NOT_PORTED for the remaining 8 deferred subjects (DEV-081).",
          underTheHood:
            "backend-rs/crates/pg-gov-exec/src/common.rs dispatches POST /v1/admin/approvals/:id/approve across: (a) 9 commerce subjects in commerce.rs — MERCHANT, WALLET, APPLICATION, POS_TERMINAL, USER, JOIN_REQUEST, BENEFICIAL_OWNER (additive), COMMISSION_PROFILE, VELOCITY_RULE; (b) 5 finance subjects in finance.rs — ADJUSTMENT, AML_CASE, OPERATOR_CASE, GL_SHARD_REPAIR, ROUTE_HEALTH_OVERRIDE; and (c) 8 NOT_PORTED_SUBJECTS — REGULATORY_REPORT, FILING_ADAPTER, REPORTING_RULE_SCHEMA_BINDING, REPORTING_RULE, REGULATORY_REPORT_SCHEMA, AML_RULE, STORAGE_LEGAL_HOLD, GATEWAY_VERSION — which return HTTP 501 { code: 'APPROVAL_SUBJECT_NOT_PORTED', details: { subjectType } } inside a rolled-back transaction so the approval remains PENDING_REVIEW.",
          keyInvariants: [
            "All 14 ported subjects produce identical database mutations, audit rows, and HTTP envelopes on both TS and Rust.",
            "All 8 deferred subjects MUST return HTTP 501 APPROVAL_SUBJECT_NOT_PORTED on Rust and roll back the transaction leaving the approval PENDING_REVIEW.",
            "Unknown non-executable subjects return 409 NO_EXECUTABLE_SUBJECT on both stacks.",
          ],
          guideRefs: ["b04-03", "b04-05"],
          academyRefs: ["m3", "l-m3-4"],
          watchOutFor: [
            "DEV-081: Do not mark a test FAILED when Rust returns 501 APPROVAL_SUBJECT_NOT_PORTED on one of the 8 deferred subjects — record verdict RUST_501_EXPECTED and verify the approval remained PENDING_REVIEW.",
            "BENEFICIAL_OWNER is an additive Rust handler in pg-gov-exec::commerce; TS does not propose it as an approval subject.",
          ],
        },
        checks: [
          {
            id: "act11-s02-c01",
            kind: "PARITY",
            label: "Verify 9 ported commerce subjects in pg-gov-exec::commerce on TS & Rust",
            detail:
              "Approve representative requests for MERCHANT, WALLET, APPLICATION, POS_TERMINAL, USER, JOIN_REQUEST, BENEFICIAL_OWNER, COMMISSION_PROFILE, and VELOCITY_RULE on both TS and Rust stacks.",
            expectedOutcome:
              "All 9 commerce subjects execute cleanly on both stacks (with BENEFICIAL_OWNER additive on Rust) producing matching entity states and audit events.",
          },
          {
            id: "act11-s02-c02",
            kind: "PARITY",
            label: "Verify 5 ported finance/ops subjects in pg-gov-exec::finance on TS & Rust",
            detail:
              "Approve representative requests for ADJUSTMENT, AML_CASE, OPERATOR_CASE, GL_SHARD_REPAIR, and ROUTE_HEALTH_OVERRIDE on both TS and Rust stacks.",
            expectedOutcome:
              "All 5 finance subjects execute identically across TS and Rust, including ledger postings, job enqueueing, and idempotent re-execution.",
          },
          {
            id: "act11-s02-c03",
            kind: "PARITY",
            label: "Verify 5 deferred Regulatory/Reporting subjects return 501 APPROVAL_SUBJECT_NOT_PORTED on Rust",
            detail:
              "Submit POST /v1/admin/approvals/:id/approve on Rust for REGULATORY_REPORT, FILING_ADAPTER, REPORTING_RULE_SCHEMA_BINDING, REPORTING_RULE, and REGULATORY_REPORT_SCHEMA (and verify TS executes all 5).",
            expectedOutcome:
              "TS executes all 5 cleanly; Rust returns HTTP 501 APPROVAL_SUBJECT_NOT_PORTED with { subjectType } and rolls back cleanly leaving each approval PENDING_REVIEW.",
          },
          {
            id: "act11-s02-c04",
            kind: "PARITY",
            label: "Verify AML_RULE, STORAGE_LEGAL_HOLD & GATEWAY_VERSION return 501 APPROVAL_SUBJECT_NOT_PORTED on Rust",
            detail:
              "Submit POST /v1/admin/approvals/:id/approve on Rust for AML_RULE, STORAGE_LEGAL_HOLD, and GATEWAY_VERSION (and verify TS executes all 3).",
            expectedOutcome:
              "TS executes all 3 cleanly; Rust returns HTTP 501 APPROVAL_SUBJECT_NOT_PORTED with zero partial state mutation.",
          },
          {
            id: "act11-s02-c05",
            kind: "INVARIANT",
            label: "Verify rollback safety: a 501 refusal never marks an approval APPROVED or EXECUTED",
            detail:
              "Inspect approval_requests and audit_log after a Rust 501 APPROVAL_SUBJECT_NOT_PORTED response.",
            expectedOutcome:
              "The approval row remains PENDING_REVIEW with checker_user_id still NULL so it can be cleanly approved on TS or after the Rust subject lands.",
          },
          {
            id: "act11-s02-c06",
            kind: "API",
            label: "Run CLI route-inventory, golden, and parity-replay verification gates",
            detail:
              "Execute cli-verify-route-inventory, cli-verify-golden, and cli-parity-replay to confirm contract alignment across governance routes.",
            expectedOutcome:
              "All three verification gates pass with zero undocumented drift.",
          },
        ],
        apis: ["POST /v1/admin/approvals/:id/approve"],
        workers: [],
        transcripts: [],
        safeguardCards: ["sg-approve-request"],
        dataActionIds: [
          "cli-parity-replay",
          "cli-verify-route-inventory",
          "cli-verify-golden",
          "cli-seed-synthetic-compact",
        ],
        rustParity: {
          status: "RUST_501_DEFERRED",
          note: "DEV-081: 14 of 22 executable approval subjects (9 commerce + 5 finance) are ported and exact; 8 subjects (REGULATORY_REPORT, FILING_ADAPTER, REPORTING_RULE_SCHEMA_BINDING, REPORTING_RULE, REGULATORY_REPORT_SCHEMA, AML_RULE, STORAGE_LEGAL_HOLD, GATEWAY_VERSION) deliberately return 501 APPROVAL_SUBJECT_NOT_PORTED.",
          deviationIds: ["DEV-081"],
        },
      },
      {
        id: "act11-s03",
        actId: "act-11",
        sceneTitle: "Scene 11.3 · Emergency Asymmetry & +48h Auto-Lift",
        title: "Emergency Asymmetry, Ratification Extension & Auto-Lift Safeguard",
        narrative:
          "Fraud monitoring spots suspicious burst traffic against a sandbox clone of Al-Noor Tech at 2:00 AM. Operations invokes emergency asymmetry: POST /merchants/:id/suspend with mode=EMERGENCY freezes the merchant immediately while creating a mandatory 48-hour EMERGENCY_RATIFICATION approval. Huda exercises an independent COMPLIANCE/MLRO 1–7 day extension (POST /approvals/:id/extend-emergency), and on a second unratified test case we prove DeadlineWorker's T-4h/T-1h reminders, P1 emergency.unratified:<id> breach, 4h escalation, and automatic +48h lift emitting EMERGENCY_ACTION_LIFTED and MERCHANT_SUSPENSION_ENDED.",
        portal: "admin-front",
        routePath: "/approvals",
        persona: "Senior Operations Lead (OPERATOR) + Compliance/MLRO (COMPLIANCE / MLRO)",
        requiredAuthorities: ["merchants.read", "approvals.approve", "approvals.reject"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "Tightening actions (stopping a bleeding merchant or freezing a compromised wallet) cannot wait hours for a second person at 2:00 AM — so the platform allows immediate emergency action. To prevent unilateral abuse or forgotten suspensions, every emergency action automatically opens a 48-hour EMERGENCY_RATIFICATION clock that reverses itself if unratified.",
          underTheHood:
            "POST /v1/admin/merchants/:id/suspend with mode='EMERGENCY' suspends the merchant immediately in the same transaction and creates an EMERGENCY_RATIFICATION ApprovalRequest with a 48-hour deadline (ExpiryHousekeepingWorker deliberately never touches EMERGENCY_RATIFICATION rows). An independent COMPLIANCE or MLRO user (maker ≠ extender) may extend the ratification window by 1–7 days via POST /v1/admin/approvals/:id/extend-emergency. DeadlineWorker's emergencyDeadlines evaluates: T-4h and T-1h reminders; at breach (T+0) it opens P1 case emergency.unratified:<id>; 4 hours past breach it escalates; and at +48h past breach (if still unratified) it auto-lifts the suspension, writes audit EMERGENCY_ACTION_LIFTED, and dispatches MERCHANT_SUSPENSION_ENDED notice to the merchant.",
          keyInvariants: [
            "Emergency tightening takes effect immediately, but loosening (or ratifying) ALWAYS requires a second independent checker.",
            "Only an independent COMPLIANCE or MLRO user (never the original emergency actor) can call extend-emergency (bounded strictly to 1–7 days).",
            "ExpiryHousekeepingWorker NEVER expires EMERGENCY_RATIFICATION approvals — DeadlineWorker's emergencyDeadlines owns their full lifecycle including +48h auto-lift.",
            "Auto-lift restores the merchant cleanly, audits EMERGENCY_ACTION_LIFTED, and notifies the merchant via MERCHANT_SUSPENSION_ENDED.",
          ],
          guideRefs: ["b04-04", "b05-08", "b04-03"],
          academyRefs: ["m3", "l-m3-3", "l-m3-4"],
          watchOutFor: [
            "Emergency ratification alerts appear prominently in /approvals summary badge `emergencyDue`.",
            "Never confuse standard 7-day approval expiry with emergency ratification deadlines.",
          ],
        },
        checks: [
          {
            id: "act11-s03-c01",
            kind: "UI_BUTTON",
            label: "Trigger Emergency Merchant Suspension (POST /merchants/:id/suspend mode=EMERGENCY)",
            detail:
              "Open a sandbox merchant detail page, click Suspend (with sg-suspend-merchant), select mode=EMERGENCY with a written incident rationale, and confirm.",
            expectedOutcome:
              "Merchant status switches to SUSPENDED immediately (checkout blocked), and an EMERGENCY_RATIFICATION approval with a 48h deadline appears in /approvals (incrementing emergencyDue).",
          },
          {
            id: "act11-s03-c02",
            kind: "INVARIANT",
            label: "Verify extend-emergency rejects self-extension, non-COMPLIANCE/MLRO roles & out-of-range days",
            detail:
              "Attempt POST /v1/admin/approvals/:id/extend-emergency as the original maker, as an OPERATOR, and with days=0 or days=8.",
            expectedOutcome:
              "All three invalid calls fail with 403/400/409; the deadline remains unchanged.",
          },
          {
            id: "act11-s03-c03",
            kind: "API",
            label: "Extend emergency ratification by 1–7 days as independent COMPLIANCE/MLRO",
            detail:
              "As an independent COMPLIANCE or MLRO user, call POST /v1/admin/approvals/:id/extend-emergency with days=3 and a documented investigation reason.",
            expectedOutcome:
              "Endpoint returns 200, extends the ratification deadline by 3 days, and records the extension in audit_log.",
          },
          {
            id: "act11-s03-c04",
            kind: "WORKER",
            label: "Verify DeadlineWorker emergencyDeadlines T-4h/T-1h reminders, breach P1 & 4h escalation",
            detail:
              "Verify DeadlineWorker emergencyDeadlines against a seeded near-expiry and breached emergency ratification.",
            expectedOutcome:
              "T-4h and T-1h send reminders, breach opens keyed P1 case emergency.unratified:<id>, and +4h post-breach triggers escalation.",
          },
          {
            id: "act11-s03-c05",
            kind: "WORKER",
            label: "Verify +48h auto-lift safeguard emits EMERGENCY_ACTION_LIFTED & MERCHANT_SUSPENSION_ENDED",
            detail:
              "Let DeadlineWorker process an unratified emergency ratification 48h past breach.",
            expectedOutcome:
              "Merchant suspension automatically lifts back to ACTIVE, audit_log records EMERGENCY_ACTION_LIFTED, and the merchant outbox queues a MERCHANT_SUSPENSION_ENDED notification.",
          },
          {
            id: "act11-s03-c06",
            kind: "PARITY",
            label: "Verify TS & Rust parity on emergency suspend, extend-emergency & emergencyDeadlines",
            detail:
              "Compare emergency suspension, extension guards, and auto-lift audit/notice output across TS and Rust.",
            expectedOutcome:
              "Both stacks enforce identical emergency asymmetry, 1–7d bounds, and +48h auto-lift behavior.",
          },
        ],
        apis: [
          "POST /v1/admin/merchants/:id/suspend",
          "POST /v1/admin/approvals/:id/extend-emergency",
          "POST /v1/admin/approvals/:id/approve",
          "GET /v1/admin/approvals/summary",
        ],
        workers: ["DeadlineWorker", "ExpiryHousekeepingWorker"],
        transcripts: [],
        safeguardCards: ["sg-suspend-merchant", "sg-approve-request"],
        dataActionIds: ["sbx-seed-demo", "cli-seed-case-showcase"],
        rustParity: {
          status: "EXACT",
          note: "Emergency suspension, extend-emergency, and DeadlineWorker emergencyDeadlines (reminders, P1 breach, escalation, +48h auto-lift) are fully ported in Rust.",
        },
      },
      {
        id: "act11-s04",
        actId: "act-11",
        sceneTitle: "Scene 11.4 · Hash-Chained Audit DB, Vault Anchors & Retention",
        title: "Immutable Audit Log, Hash-Chained Audit DB, Anchors & Retention",
        narrative:
          "Finally, the CBL inspector drills into /audit-logs to verify tamper-evident logging. Karim demonstrates the 4 filter dimensions, inline AuditChangeChips, Detail diff modal, Copy event JSON, and XLSX export — then proves under the hood how AuditShipperWorker ships outbox rows every 500ms into the dedicated AUDIT_DATABASE_URL where a BEFORE INSERT trigger computes the SHA-256 hash chain under pg_advisory_xact_lock(994001), how AuditChainAnchorWorker writes daily Vault-signed anchors to audit_chain_anchors (and fires P1 audit.chain_broken on tamper), and how RetentionWorker enforces OD-4/S-DB-02 while never purging ledger, AML, or KYB records.",
        portal: "admin-front",
        routePath: "/audit-logs",
        persona: "Security Admin (SECURITY_ADMIN)",
        requiredAuthorities: ["security:read"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "If an attacker or rogue DBA alters historical audit records in the primary database, forensic reconstruction fails. Shipping audit events to a separate hash-chained database and signing daily chain heads with a Vault HMAC key makes retrospective tampering mathematically detectable — while selective retention keeps operational tables bounded without ever erasing financial or regulatory evidence.",
          underTheHood:
            "/audit-logs provides 4 filters (action, entityType, actor, date range), inline AuditChangeChips summarizing before/after deltas, a Detail modal with @pg/ui JsonDiffViewer + Copy event JSON, and XLSX export. In the storage engine, critical mutations write to audit_outbox atomically in the primary DB; AuditShipperWorker runs every 500ms (registered as a cluster singleton in Rust per DEV-092) inserting rows into AUDIT_DATABASE_URL without hashes so the audit DB's BEFORE INSERT trigger computes prev_hash/row_hash under pg_advisory_xact_lock(994001). Every 24h, AuditChainAnchorWorker verifies new segments, signs the tip with Vault (AUDIT_ANCHOR_KEY_ID), and appends to audit_chain_anchors (protected by trg_audit_chain_anchors_append_only); any break opens P1 audit.chain_broken, audit.chain_rewritten, or audit.anchor_invalid. RetentionWorker enforces OD-4 / S-DB-02 batch purges of transient operational tables while strictly preserving ledger, AML, and KYB data.",
          keyInvariants: [
            "Audit DB prev_hash and row_hash are computed exclusively by the audit database BEFORE INSERT trigger under pg_advisory_xact_lock(994001) — never trusted from app code.",
            "audit_chain_anchors is append-only (UPDATE/DELETE/TRUNCATE rejected by triggers) and HMAC-signed by Vault.",
            "Any chain break, rewritten anchored row, or invalid anchor signature raises a non-auto-closing P1 operator case (audit.chain_broken / audit.chain_rewritten / audit.anchor_invalid).",
            "RetentionWorker NEVER purges journal_entries, journal_lines, AML cases/screenings/reports, or KYB documents — and secrets/ciphertext/AML-confidential payloads never appear in logs.",
          ],
          guideRefs: ["b03-07", "b12-10", "b12-11"],
          academyRefs: ["m10", "l-m10-2", "l-m10-4", "lab-security-desk"],
          watchOutFor: [
            "DEV-092: Rust runs AuditShipperWorker as a cluster singleton (advisory lock) rather than per-node lease competition; observable hash chain is identical.",
            "DEV-078: Rust RetentionWorker also purges dispute_attachments before expired disputes due to ON DELETE RESTRICT and takes explicit config rather than reading env vars directly.",
          ],
        },
        checks: [
          {
            id: "act11-s04-c01",
            kind: "ROUTE",
            label: "Exercise all 4 /audit-logs filters & inspect inline AuditChangeChips",
            detail:
              "Open /audit-logs and filter by action, entity type, actor, and date window; verify rows render concise AuditChangeChips summarizing changed fields.",
            expectedOutcome:
              "GET /v1/admin/audit-logs returns matching paginated events with AuditChangeChips and zero leaked secrets, ciphertext, or master keys.",
          },
          {
            id: "act11-s04-c02",
            kind: "DIALOG",
            label: "Open Detail diff modal (JsonDiffViewer), click Copy event JSON & run XLSX export",
            detail:
              "Click an audit row to inspect beforeJson vs afterJson in JsonDiffViewer, click Copy event JSON, and trigger the page's XLSX export.",
            expectedOutcome:
              "JsonDiffViewer displays clean field-level changes, Copy event JSON places valid JSON on clipboard, and XLSX export downloads a complete workbook.",
          },
          {
            id: "act11-s04-c03",
            kind: "WORKER",
            label: "Verify AuditShipperWorker 500ms shipping & AUDIT_DATABASE_URL pg_advisory_xact_lock(994001) hash chain",
            detail:
              "Perform a write action, wait ~1s, and verify the event is marked shipped in audit_outbox and appended in AUDIT_DATABASE_URL with sequential seq_no and valid SHA-256 prev_hash/row_hash.",
            expectedOutcome:
              "AuditShipperWorker ships within ~500ms, reading RETURNING prev_hash/row_hash computed under pg_advisory_xact_lock(994001) with zero chain gaps.",
          },
          {
            id: "act11-s04-c04",
            kind: "WORKER",
            label: "Verify AuditChainAnchorWorker 24h Vault-signed audit_chain_anchors & P1 audit.chain_broken",
            detail:
              "Run AuditChainAnchorWorker to verify incremental segment verification, Vault HMAC signature persistence in append-only audit_chain_anchors, and tamper detection test (unit/scratch DB) opening P1 audit.chain_broken.",
            expectedOutcome:
              "Healthy chain writes a signed anchor row (audited AUDIT_CHAIN_ANCHORED); tampered rows immediately open P1 audit.chain_broken and halt anchor advancement.",
          },
          {
            id: "act11-s04-c05",
            kind: "WORKER",
            label: "Verify RetentionWorker OD-4 policy & S-DB-02 retention safety (never touches ledger/AML/KYB)",
            detail:
              "Run RetentionWorker in dry-run (RETENTION_DRY_RUN=true) and inspect eligible purge tables vs protected tables.",
            expectedOutcome:
              "Only OD-4 transient operational records are eligible for bounded batch purge; journal_entries, journal_lines, AML tables, and KYB records are strictly untouched.",
          },
          {
            id: "act11-s04-c06",
            kind: "PARITY",
            label: "Verify Rust DEV-092 AuditShipperWorker singleton & DEV-078 RetentionWorker parity",
            detail:
              "Confirm Rust AuditShipperWorker, AuditChainAnchorWorker, and RetentionWorker interoperate cleanly against the same audit DB and anchor table.",
            expectedOutcome:
              "Rust ships identical hash-chained rows as cluster singleton (DEV-092), verifies/signs anchors identically, and respects dispute_attachments FK order during retention (DEV-078).",
          },
        ],
        apis: [
          "GET /v1/admin/audit-logs",
          "GET /v1/admin/audit-logs/export",
          "GET /v1/admin/jobs",
        ],
        workers: ["AuditShipperWorker", "AuditChainAnchorWorker", "RetentionWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-verify-golden"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "DEV-092: Rust AuditShipperWorker runs as a cluster singleton advisory lock (still lease-safe). DEV-078: Rust RetentionWorker also purges dispute_attachments before expired disputes.",
          deviationIds: ["DEV-078", "DEV-092"],
        },
      },
    ],
  },
  {
    id: "act-12",
    number: 12,
    title: "The Confidential AML Zone, Incidents & CBL Regulatory Filings",
    subtitle: "Anti-Tipping-Off, AML Holds, 7 CBL Baseline Schemas, Filing Adapters & Incident Command",
    chapterTag: "CHAPTER 12 · AML, INCIDENTS & CBL REPORTING",
    storyPrologue:
      "The final act enters the most sensitive perimeter of Libya's National Payment Gateway: the Confidential AML Zone. An overnight PeriodicScreeningWorker watchlist update flags a beneficial owner of a partner sub-merchant, while a 65,000.000 LYD single transfer trips an AML_HOLD escrow rule and triggers a Large Transaction Report (LTR). Compliance Analyst Noura and MLRO Dr. Fathi prove that Operations and Support are sealed out with hard 403s (zero tipping-off), manage encrypted case evidence, inspect all 7 provisional CBL baseline schemas in the Reporting Studio, test SSRF-pinned Filing Adapters, and run a full security incident postmortem.",
    storyEpilogue:
      "Every confidential boundary holds with zero leakage to non-AML staff, AML_HOLD escrows never touch merchant wallets without MLRO four-eyes release, all 7 CBL baseline schemas (goAML XML, CBL XLSX, Incident DOCX) and their Rust 501 boundaries are explicitly accounted for, and RegulatoryReportWorker + DeadlineWorker enforce Central Bank filing SLAs down to the business day.",
    personas: [
      "Compliance Analyst (COMPLIANCE)",
      "MLRO (MLRO)",
      "Senior Operations Lead (OPERATOR — negative 403 test)",
      "Support Agent (SUPPORT — negative 403 test)",
    ],
    estimatedMinutes: 120,
    steps: [
      {
        id: "act12-s01",
        actId: "act-12",
        sceneTitle: "Scene 12.1 · Anti-Tipping-Off Boundary & AML Screenings",
        title: "Confidentiality Boundary, Anti-Tipping-Off & AML Screenings",
        narrative:
          "Before touching a single screening hit, Noura verifies the confidentiality wall: OPERATOR and SUPPORT sessions must receive hard HTTP 403s on every /aml/* and /incidents endpoint and never learn an AML investigation exists (Libyan anti-tipping-off law). Then she reviews screening matches on /aml/screenings with sg-aml-disposition — clearing a benign FALSE_POSITIVE and confirming a TRUE_MATCH that automatically suspends the merchant (AML_CONFIRMED_MATCH) and opens a confidential AML case — and tests all 3 triggers of PeriodicScreeningWorker.",
        portal: "admin-front",
        routePath: "/aml/screenings",
        persona: "Compliance Analyst (COMPLIANCE) + OPERATOR/SUPPORT (403 Negative Check)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Tipping off a subject about an active sanctions match or STR filing is a criminal offense under AML/CFT law. Core-back therefore enforces a strict server-side confidentiality wall isolating /aml/* and /incidents from OPERATOR and SUPPORT roles, while automating periodic, watchlist-update, and beneficial-owner re-screening.",
          underTheHood:
            "All /v1/admin/aml/* and /v1/admin/incidents/* routes require confidential AML/Compliance authorities enforced in core-back (never merely hidden in admin-front). On /aml/screenings, every match disposition requires sg-aml-disposition and a written rationale: FALSE_POSITIVE closes the hit with an audit record; TRUE_MATCH immediately transitions the merchant to SUSPENDED (reason AML_CONFIRMED_MATCH) and creates a confidential AML case. PeriodicScreeningWorker drives three distinct screening triggers: (1) 24h PERIODIC re-screening of active merchants/owners, (2) LIST_UPDATE sweeps whenever the watchlist fingerprint changes, and (3) OWNER_CHANGE immediate screening whenever beneficial ownership changes.",
          keyInvariants: [
            "OPERATOR and SUPPORT users MUST receive HTTP 403 on all /v1/admin/aml/* and /v1/admin/incidents/* endpoints — both in UI and on direct API calls.",
            "AML-confidential data, screening rationales, and STR existence MUST NEVER appear in general logs, merchant notices, or Support screens (anti-tipping-off).",
            "A TRUE_MATCH disposition atomically suspends the merchant with AML_CONFIRMED_MATCH and opens a confidential AML case.",
            "PeriodicScreeningWorker covers all 3 triggers: 24h PERIODIC, watchlist fingerprint LIST_UPDATE, and OWNER_CHANGE.",
          ],
          guideRefs: ["b09-03", "b05-05", "b09-08"],
          academyRefs: ["m7", "l-m7-1", "l-m7-2", "l-m7-5", "lab-compliance-desk"],
          watchOutFor: [
            "Verify that merchant-facing suspension notices for AML_CONFIRMED_MATCH use generic compliance-review wording and never mention AML screening, sanctions hits, or FIU filings.",
          ],
        },
        checks: [
          {
            id: "act12-s01-c01",
            kind: "INVARIANT",
            label: "Prove OPERATOR and SUPPORT receive HTTP 403 on all /aml/* and /incidents endpoints",
            detail:
              "Authenticate as OPERATOR and SUPPORT and request GET /v1/admin/aml/screenings, /aml/cases, /aml/rules, /aml/reports, /aml/reporting-schemas, and /incidents (both via browser routes and direct API calls).",
            expectedOutcome:
              "Every single endpoint returns HTTP 403 Forbidden from core-back; admin-front hides all AML/Incidents navigation entries and refuses direct route navigation.",
          },
          {
            id: "act12-s01-c02",
            kind: "ROUTE",
            label: "Open /aml/screenings as COMPLIANCE and inspect match list & watchlist scores",
            detail:
              "Sign in as COMPLIANCE, navigate to /aml/screenings, filter by status and match score, and inspect candidate details against official/internal watchlists.",
            expectedOutcome:
              "GET /v1/admin/aml/screenings returns 200 with screening hits, matched watchlist names, scores, and trigger types (PERIODIC / LIST_UPDATE / OWNER_CHANGE).",
          },
          {
            id: "act12-s01-c03",
            kind: "UI_BUTTON",
            label: "Dispose a benign hit as FALSE_POSITIVE with sg-aml-disposition",
            detail:
              "Select a low-confidence false match, complete sg-aml-disposition, write a clear distinguishing rationale, and mark FALSE_POSITIVE.",
            expectedOutcome:
              "POST /v1/admin/aml/screenings/:id/disposition updates hit status to FALSE_POSITIVE, leaves the merchant ACTIVE, and writes an immutable audit entry.",
          },
          {
            id: "act12-s01-c04",
            kind: "UI_BUTTON",
            label: "Confirm a TRUE_MATCH with sg-aml-disposition & verify AML_CONFIRMED_MATCH suspension + AML case",
            detail:
              "Select a confirmed sanctions match on a test merchant, complete sg-aml-disposition, and submit TRUE_MATCH.",
            expectedOutcome:
              "Merchant is atomically suspended with reason AML_CONFIRMED_MATCH, a confidential AML case opens immediately, and no tipping-off text is sent to the merchant.",
          },
          {
            id: "act12-s01-c05",
            kind: "WORKER",
            label: "Verify PeriodicScreeningWorker all 3 triggers: 24h PERIODIC, LIST_UPDATE & OWNER_CHANGE",
            detail:
              "Verify PeriodicScreeningWorker triggers on (a) 24h periodic cadence, (b) updated watchlist fingerprint sweep (LIST_UPDATE), and (c) beneficial-owner edit (OWNER_CHANGE).",
            expectedOutcome:
              "All three trigger paths enqueue/create screening records with the exact trigger enum and avoid duplicate screenings for unchanged fingerprints.",
          },
          {
            id: "act12-s01-c06",
            kind: "PARITY",
            label: "Verify TS & Rust parity on AML 403 boundary, dispositions & PeriodicScreeningWorker",
            detail:
              "Run the 403 boundary checks, screening dispositions, and PeriodicScreeningWorker across TS and Rust.",
            expectedOutcome:
              "Both stacks enforce identical 403 confidentiality walls, AML_CONFIRMED_MATCH suspensions, and three-trigger re-screening.",
          },
        ],
        apis: [
          "GET /v1/admin/aml/screenings",
          "POST /v1/admin/aml/screenings/:id/disposition",
          "GET /v1/admin/aml/cases",
          "GET /v1/admin/incidents",
        ],
        workers: ["PeriodicScreeningWorker"],
        transcripts: [],
        safeguardCards: ["sg-aml-disposition"],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-case-showcase"],
        rustParity: {
          status: "EXACT",
          note: "AML confidentiality 403 checks, screening disposition flows, AML_CONFIRMED_MATCH auto-suspension, and PeriodicScreeningWorker are ported and parity-matched.",
        },
      },
      {
        id: "act12-s02",
        actId: "act-12",
        sceneTitle: "Scene 12.2 · AML Cases, AML_HOLD Escrow & AML Rules",
        title: "AML Cases, AML_HOLD Escrow, Encrypted Evidence & AML Rules",
        narrative:
          "A 65,000.000 LYD payment trips a high-value rule and lands in the AML_HOLD escrow GL account rather than the merchant's wallet. Noura opens the case on /aml/cases (verifying every read is audited as AML_CASE_VIEWED), uploads encrypted supporting documents to the shared vault, and proposes a resolution (testing HOLD/RELEASE/REJECT/ESCALATE via sg-aml-propose-resolution → 202 AML_CASE for MLRO Fathi). Then she visits /aml/rules to exercise AmlParamsBuilder across all 7 rule types, submits a rule change via sg-aml-rule-change (202 AML_RULE — noting Rust 501), and tests Reporting Rules 'Promote to confirmed'.",
        portal: "admin-front",
        routePath: "/aml/cases",
        persona: "Compliance Analyst (COMPLIANCE, Maker) + MLRO (MLRO, Checker)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "When a captured payment triggers an AML hold, the funds must sit in segregated AML_HOLD escrow — never spendable by the merchant and never silently released by one analyst. Even viewing a confidential AML case must leave an audit trail (AML_CASE_VIEWED), and every AML rule change requires MLRO four-eyes approval.",
          underTheHood:
            "Opening GET /v1/admin/aml/cases/:id writes an AML_CASE_VIEWED audit event. Evidence files uploaded via POST /v1/admin/aml/cases/:id/evidence are encrypted in shared object storage with AML retention locks. Captured payments under hold post to GL account AML_HOLD (AML_HOLD_AND_RELEASE stage HOLD); only after an analyst proposes a resolution (HOLD, RELEASE, REJECT, ESCALATE) with sg-aml-propose-resolution (202 AML_CASE) and the MLRO approves does money move (AML_HOLD → MERCHANT_WALLET on RELEASE, or AML_VOID on REJECT). On /aml/rules, AmlParamsBuilder configures all 7 AmlRuleTypes (SINGLE_AMOUNT, CUMULATIVE_WINDOW, STRUCTURING, RISK_TIER, COUNTERPARTY_COUNTRY, RAIL, MERCHANT_DIRECT_AMOUNT) and submits changes via sg-aml-rule-change → 202 AML_RULE (deferred 501 on Rust per DEV-081). The Reporting Rules tab lets MLRO promote provisional reporting rules via Promote to confirmed.",
          keyInvariants: [
            "Every read of GET /v1/admin/aml/cases/:id MUST write an AML_CASE_VIEWED audit record.",
            "Funds on an AML-held capture sit strictly in AML_HOLD escrow and NEVER credit MERCHANT_WALLET until MLRO approves RELEASE.",
            "AML_CASE approval is ported in Rust (pg-gov-exec::finance); AML_RULE and REPORTING_RULE approvals return 501 APPROVAL_SUBJECT_NOT_PORTED on Rust (DEV-081).",
            "A PROVISIONAL reporting rule can draft reports for review but can NEVER submit a live regulatory filing until promoted to CONFIRMED.",
          ],
          guideRefs: ["b09-05", "b09-06", "b09-04", "b09-08"],
          academyRefs: ["m7", "l-m7-3", "l-m7-4", "lab-compliance-desk"],
          watchOutFor: [
            "Rust DEV-081: Approving AML_RULE or REPORTING_RULE on Rust intentionally returns 501 APPROVAL_SUBJECT_NOT_PORTED — mark RUST_501_EXPECTED and execute on TS.",
            "AmlParamsBuilder validates 4-decimal money strings, integer counts, and uppercase ISO country/rail chips; scope is stored but current engine evaluates effective rules platform-wide.",
          ],
        },
        checks: [
          {
            id: "act12-s02-c01",
            kind: "API",
            label: "Open an AML case (GET /v1/admin/aml/cases/:id) & prove AML_CASE_VIEWED audit trail",
            detail:
              "Open a confidential AML case on /aml/cases as Noura, then verify in /audit-logs (as SECURITY_ADMIN) that an AML_CASE_VIEWED audit event was recorded for that exact actor and case ID.",
            expectedOutcome:
              "GET /v1/admin/aml/cases/:id succeeds for COMPLIANCE/MLRO and immediately emits an AML_CASE_VIEWED audit record without leaking case narrative into plain logs.",
          },
          {
            id: "act12-s02-c02",
            kind: "UI_BUTTON",
            label: "Upload & download encrypted AML case evidence (POST /v1/admin/aml/cases/:id/evidence)",
            detail:
              "Attach an investigation dossier PDF to the AML case, wait for AV status ACTIVE, and download it back.",
            expectedOutcome:
              "Evidence is stored encrypted in shared object storage with an AML lock and streams back decrypted only to authorized AML roles.",
          },
          {
            id: "act12-s02-c03",
            kind: "INVARIANT",
            label: "Verify AML_HOLD capture escrow invariant before & after MLRO resolution",
            detail:
              "Inspect the ledger journal entry for an AML-held captured payment, confirming credits went to AML_HOLD (not MERCHANT_WALLET), then propose RELEASE (and verify HOLD/REJECT/ESCALATE options) via sg-aml-propose-resolution → 202 AML_CASE, and approve as MLRO.",
            expectedOutcome:
              "Prior to MLRO approval, MERCHANT_WALLET has 0.000 LYD from the payment and AML_HOLD holds the full amount; upon MLRO approval of RELEASE, AML_HOLD_AND_RELEASE (stage RELEASE) moves funds cleanly into MERCHANT_WALLET.",
          },
          {
            id: "act12-s02-c04",
            kind: "DIALOG",
            label: "Exercise /aml/rules AmlParamsBuilder across all 7 rule types & sg-aml-rule-change",
            detail:
              "Navigate to /aml/rules, open New/Edit Rule, cycle AmlParamsBuilder across SINGLE_AMOUNT, CUMULATIVE_WINDOW, STRUCTURING, RISK_TIER, COUNTERPARTY_COUNTRY, RAIL, and MERCHANT_DIRECT_AMOUNT, complete sg-aml-rule-change, and submit.",
            expectedOutcome:
              "All 7 rule types render validated parameter inputs; submitting returns 202 with an AML_RULE approval request.",
          },
          {
            id: "act12-s02-c05",
            kind: "UI_BUTTON",
            label: "Verify Reporting Rules tab & Promote to confirmed four-eyes proposal",
            detail:
              "Switch to the Reporting Rules tab on /aml/rules and click Promote to confirmed on a provisional reporting rule.",
            expectedOutcome:
              "Queues a 202 REPORTING_RULE approval request requiring MLRO confirmation before live filing is allowed.",
          },
          {
            id: "act12-s02-c06",
            kind: "PARITY",
            label: "Verify Rust parity: AML_CASE ported vs AML_RULE / REPORTING_RULE 501 (DEV-081)",
            detail:
              "Approve AML_CASE on Rust (expect exact execution) and attempt AML_RULE & REPORTING_RULE approvals on Rust (expect 501 APPROVAL_SUBJECT_NOT_PORTED).",
            expectedOutcome:
              "AML_CASE executes identically on TS and Rust; AML_RULE and REPORTING_RULE return 501 APPROVAL_SUBJECT_NOT_PORTED on Rust with clean rollback.",
          },
        ],
        apis: [
          "GET /v1/admin/aml/cases",
          "GET /v1/admin/aml/cases/:id",
          "POST /v1/admin/aml/cases/:id/evidence",
          "POST /v1/admin/aml/cases/:id/propose-resolution",
          "GET /v1/admin/aml/rules",
          "POST /v1/admin/aml/rules",
          "POST /v1/admin/aml/reporting-rules/:id/promote",
        ],
        workers: ["DeadlineWorker"],
        transcripts: [],
        safeguardCards: ["sg-aml-propose-resolution", "sg-aml-rule-change"],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-case-showcase"],
        rustParity: {
          status: "RUST_501_DEFERRED",
          note: "AML cases, evidence vault, AML_HOLD escrow, and AML_CASE approval execution match TS identically. AML_RULE and REPORTING_RULE approval executors return 501 APPROVAL_SUBJECT_NOT_PORTED on Rust (DEV-081).",
          deviationIds: ["DEV-081"],
        },
      },
      {
        id: "act12-s03",
        actId: "act-12",
        sceneTitle: "Scene 12.3 · CBL Regulatory Reporting Studio (All 7 Baselines)",
        title: "CBL Regulatory Reporting Studio — All 7 Baseline Schemas (XML/XLSX/DOCX)",
        narrative:
          "Dr. Fathi opens /aml/reporting-studio to inspect the 7 provisional baseline regulatory contracts seeded for the Central Bank of Libya and the Libyan FIU (goAML): cbl-goaml-str-v1, cbl-goaml-ltr-v1, cbl-goaml-ltr-xlsx-v1, cbl-psp-m-v1, cbl-aml-q-v1, cbl-aml-a-v1, and cbl-incident-docx-v1. He walks through all 5 Studio Drawer tabs (Overview, Definition, Structure, Simulate, Bindings), exercises XSD compile/validate, XLSX template upload/analyze/mapping, sample context preview, and rule bindings — while logging exact Rust partial-501 boundaries (DEV-089, DEV-091, DEV-093).",
        portal: "admin-front",
        routePath: "/aml/reporting-studio",
        persona: "MLRO (MLRO) + Compliance Analyst (COMPLIANCE)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "Regulatory schemas change whenever the Central Bank of Libya or FIU updates its goAML XSD or quarterly XLSX workbook. Housing versioned XML, XLSX, and DOCX schemas in Reporting Studio — with simulation, code-list translation, and four-eyes promotion from PROVISIONAL to CONFIRMED — lets compliance adapt without code deployments while guaranteeing provisional templates can never be accidentally filed.",
          underTheHood:
            "ensureBaselineReportingSchemas lazily seeds 7 PROVISIONAL baseline schemas: cbl-goaml-str-v1 (XML), cbl-goaml-ltr-v1 (XML), cbl-goaml-ltr-xlsx-v1 (XLSX), cbl-psp-m-v1 (XLSX), cbl-aml-q-v1 (XLSX), cbl-aml-a-v1 (XLSX), and cbl-incident-docx-v1 (DOCX). The Studio Drawer exposes 5 tabs: Overview (lifecycle status, clone-as-new-version, promote via 202 REGULATORY_REPORT_SCHEMA), Definition (XSD/XLSX/DOCX source editor + upload/download), Structure (compiled AST, XML element mapper, code-list translator, XLSX workbook column mapping), Simulate (sample context + dry-run validation), and Bindings (default & per-rule schema bindings via 202 REPORTING_RULE_SCHEMA_BINDING). On Rust: read/registry endpoints work, pg_office::render_workbook uses rust_xlsxwriter (DEV-093), and worker baseline generation runs fixed writers (DEV-091), while XSD compile/authoring, stored-template legs, derived sample-context, and schema/binding approval executors return explicit 501s (DEV-089, DEV-081).",
          keyInvariants: [
            "All 7 seeded baseline schemas start as PROVISIONAL and CANNOT be used for live filing (REPORT_SCHEMA_NOT_CONFIRMED) until reviewed and promoted under four-eyes approval.",
            "Draft edits enforce optimistic revision locking (409 conflict on stale revision); promoted/confirmed versions are immutable and must be cloned as a new version.",
            "Rust never fakes authoring success: unported XSD compile, stored-template authoring, and derived sample-context endpoints return explicit 501 NOT_IMPLEMENTED_ROUTE (DEV-089).",
          ],
          guideRefs: ["b09-07", "b09-08"],
          academyRefs: ["m7", "l-m7-4"],
          watchOutFor: [
            "No official FIU XSD or CBL Excel workbook is committed in the repo, so the 7 baselines intentionally remain PROVISIONAL until an organization uploads its official regulator contract.",
            "On Rust stack, expect 501 on XSD compile/simulate, stored-template upload/analyze, derived sample-context, and REGULATORY_REPORT_SCHEMA / REPORTING_RULE_SCHEMA_BINDING approvals.",
          ],
        },
        checks: [
          {
            id: "act12-s03-c01",
            kind: "ROUTE",
            label: "Verify all 7 CBL baseline schemas load on /aml/reporting-studio",
            detail:
              "Open /aml/reporting-studio and confirm all 7 baseline schemas appear with PROVISIONAL status: cbl-goaml-str-v1 (XML), cbl-goaml-ltr-v1 (XML), cbl-goaml-ltr-xlsx-v1 (XLSX), cbl-psp-m-v1 (XLSX), cbl-aml-q-v1 (XLSX), cbl-aml-a-v1 (XLSX), and cbl-incident-docx-v1 (DOCX).",
            expectedOutcome:
              "All 7 schemas render with format badges (XML/XLSX/DOCX), version numbers, and PROVISIONAL badges.",
          },
          {
            id: "act12-s03-c02",
            kind: "DIALOG",
            label: "Walk all 5 Studio Drawer tabs: Overview, Definition, Structure, Simulate, Bindings",
            detail:
              "Open cbl-goaml-str-v1 in the Studio Drawer and inspect every tab: Overview (metadata/lifecycle), Definition (XSD source), Structure (XML element mapper & code lists), Simulate (sample context & preview), and Bindings (default & per-rule bindings).",
            expectedOutcome:
              "All 5 tabs render cleanly with no console errors, displaying compiled structure and active default bindings.",
          },
          {
            id: "act12-s03-c03",
            kind: "API",
            label: "Test XSD compile & validate on TS (and verify explicit 501 on Rust)",
            detail:
              "Clone cbl-goaml-str-v1 into a draft, run XSD compile and XML validation in the Studio Drawer on TS, and verify the same endpoint on Rust.",
            expectedOutcome:
              "TS compiles the XSD AST and validates XML mappings cleanly; Rust returns explicit 501 NOT_IMPLEMENTED_ROUTE with { artifact, dependency } (DEV-089) without corrupting state.",
          },
          {
            id: "act12-s03-c04",
            kind: "DIALOG",
            label: "Test XLSX template upload, analyze & column mapping (cbl-psp-m-v1 / cbl-goaml-ltr-xlsx-v1)",
            detail:
              "Open cbl-psp-m-v1 or cbl-goaml-ltr-xlsx-v1, upload/analyze an XLSX template workbook, verify sheet/column mapping in Structure, and preview workbook output.",
            expectedOutcome:
              "TS parses sheets/columns, maps decimal money fields cleanly, and previews the workbook; Rust stored-template authoring leg returns explicit 501 (DEV-089).",
          },
          {
            id: "act12-s03-c05",
            kind: "TRANSCRIPT",
            label: "Verify cbl-incident-docx-v1 DOCX narrative schema structure & sample context",
            detail:
              "Open cbl-incident-docx-v1, inspect required sections and table definitions in Structure, and run Simulate with sample context.",
            expectedOutcome:
              "TS validates DocxNarrativeSchema sections and simulates a valid OOXML DOCX narrative package; Rust derived sample-context/DOCX authoring returns explicit 501 (DEV-089/DEV-091).",
          },
          {
            id: "act12-s03-c06",
            kind: "UI_BUTTON",
            label: "Verify rule bindings & schema promotion four-eyes gate (sg-aml-report)",
            detail:
              "In the Bindings tab, propose a rule-to-schema binding (202 REPORTING_RULE_SCHEMA_BINDING) and attempt schema promotion (202 REGULATORY_REPORT_SCHEMA) with sg-aml-report.",
            expectedOutcome:
              "Both actions create 202 approval requests rather than mutating live bindings directly; TS approves them cleanly while Rust returns 501 APPROVAL_SUBJECT_NOT_PORTED (DEV-081).",
          },
        ],
        apis: [
          "GET /v1/admin/aml/reporting-schemas",
          "GET /v1/admin/aml/reporting-schemas/:id",
          "POST /v1/admin/aml/reporting-schemas/:id/clone",
          "POST /v1/admin/aml/reporting-schemas/:id/compile",
          "POST /v1/admin/aml/reporting-schemas/:id/validate",
          "POST /v1/admin/aml/reporting-schemas/:id/simulate",
          "POST /v1/admin/aml/reporting-schemas/:id/template",
          "GET /v1/admin/aml/reporting-schemas/context-catalog",
          "POST /v1/admin/aml/reporting-schemas/:id/promote",
        ],
        workers: [],
        transcripts: [
          "cbl-goaml-str-v1",
          "cbl-goaml-ltr-v1",
          "cbl-goaml-ltr-xlsx-v1",
          "cbl-psp-m-v1",
          "cbl-aml-q-v1",
          "cbl-aml-a-v1",
          "cbl-incident-docx-v1",
        ],
        safeguardCards: ["sg-aml-report"],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-verify-route-inventory"],
        rustParity: {
          status: "RUST_501_DEFERRED",
          note: "DEV-089 / DEV-091 / DEV-093: Schema registry reads and worker baseline XML/XLSX rendering (rust_xlsxwriter) are ported, while XSD compile/simulate, stored-template authoring, derived sample-context, DOCX authoring, and schema/binding approval execution return explicit 501s.",
          deviationIds: ["DEV-081", "DEV-089", "DEV-091", "DEV-093"],
        },
      },
      {
        id: "act12-s04",
        actId: "act-12",
        sceneTitle: "Scene 12.4 · Regulatory Filing, Adapters & Incident Command",
        title: "Regulatory Reports Filing, External Adapters & Incident Command",
        narrative:
          "To close the full story of Al-Noor Tech and Libya's National Payment Gateway, Noura and Dr. Fathi take a drafted regulatory report on /aml/reports from narrative edit through output generation (POST /aml/reports/:id/generate-output), SHA-256-verified XML/XLSX/DOCX download, request-approval, and filing via both Manual and SSRF-pinned HTTPS Filing Adapters (/filing-adapters with write-only encrypted auth secret and sg-aml-report). Then they run a live security incident through all 6 /incidents drawer tabs (Overview, Timeline, Responders, Actions, Communications, Postmortem), draft its CBL incident report via POST /incidents/:id/report, and verify RegulatoryReportWorker auto-drafting (PSP-M, AML-Q, AML-A, LTR ≥ 50,000 LYD) alongside DeadlineWorker's AML and 3-business-day report SLAs.",
        portal: "admin-front",
        routePath: "/aml/reports",
        persona: "Compliance Analyst (COMPLIANCE) + MLRO (MLRO)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 35,
        learning: {
          whyItExists:
            "Detecting suspicious activity or a major payment outage is legally incomplete until a hash-verified report is approved by the MLRO, transmitted over an authenticated SSRF-safe channel (or recorded manual portal submission), acknowledged with a regulator receipt, and — for high-severity/security incidents — closed with a mandatory postmortem.",
          underTheHood:
            "On /aml/reports, editing a draft's narrative updates the payload SHA-256 and marks any prior generated output stale. POST /v1/admin/aml/reports/:id/generate-output renders XML, XLSX, or DOCX encrypted at rest (on Rust, the on-demand route returns 501 per DEV-089 while RegulatoryReportWorker renders baseline XML/XLSX via pg_compliance::baseline + rust_xlsxwriter per DEV-091/DEV-093). Outputs are hash-verified on download, and filing refuses missing, stale, invalid, or PROVISIONAL-schema outputs. /filing-adapters manages MANUAL (default) and SSRF-pinned HTTPS adapters whose auth secret is write-only encrypted (never returned in GET responses); changes require 202 FILING_ADAPTER approval. /incidents provides 6 drawer tabs (Overview, Timeline, Responders, Actions, Communications, Postmortem — mandatory before closing HIGH/CRITICAL or security incidents) plus POST /v1/admin/incidents/:id/report. RegulatoryReportWorker auto-drafts periodic PSP-M, AML-Q, AML-A reports and LTR drafts for transactions >= 50,000 LYD. DeadlineWorker enforces AML case SLAs and 3-business-day regulatory report filing deadlines.",
          keyInvariants: [
            "Editing a report narrative after generating output marks the output STALE; filing refuses stale, missing, invalid, or PROVISIONAL-schema outputs.",
            "HTTP Filing Adapters enforce SSRF IP pinning (blocking loopback/private RFC1918 targets) and store auth secrets write-only encrypted (never echoed back).",
            "High-severity and security incidents CANNOT be closed without a completed Postmortem tab.",
            "RegulatoryReportWorker auto-drafts LTRs at the >= 50,000.000 LYD threshold plus scheduled PSP-M, AML-Q, and AML-A drafts.",
          ],
          guideRefs: ["b09-07", "b09-08"],
          academyRefs: ["m7", "l-m7-4", "l-m7-5", "m9", "l-m9-1", "lab-runbook-drill"],
          watchOutFor: [
            "Rust DEV-089/DEV-091: On-demand POST /aml/reports/:id/generate-output returns 501 on Rust, whereas RegulatoryReportWorker baseline XML/XLSX generation is wired.",
            "Rust DEV-081: REGULATORY_REPORT and FILING_ADAPTER approval executions return 501 APPROVAL_SUBJECT_NOT_PORTED on Rust.",
          ],
        },
        checks: [
          {
            id: "act12-s04-c01",
            kind: "DIALOG",
            label: "Draft report, edit narrative & run POST /aml/reports/:id/generate-output",
            detail:
              "Open a draft STR/LTR/PSP-M report on /aml/reports, edit the narrative text (observing stale-output invalidation if an output existed), and click Generate Output (POST /v1/admin/aml/reports/:id/generate-output).",
            expectedOutcome:
              "TS generates encrypted XML/XLSX/DOCX output bound to the payload SHA-256; Rust returns explicit 501 NOT_IMPLEMENTED_ROUTE on the on-demand route (DEV-089) while worker baseline generation remains wired (DEV-091).",
          },
          {
            id: "act12-s04-c02",
            kind: "UI_BUTTON",
            label: "Download hash-verified XML/XLSX/DOCX output & test PROVISIONAL filing refusal + request-approval",
            detail:
              "Download the generated output (verifying content-type and integrity), confirm filing refuses PROVISIONAL schemas, and trigger request-approval with sg-aml-report on a confirmed-schema report.",
            expectedOutcome:
              "Download streams decrypted output matching stored SHA-256; provisional schemas are refused with REPORT_SCHEMA_NOT_CONFIRMED; confirmed reports queue 202 REGULATORY_REPORT approval.",
          },
          {
            id: "act12-s04-c03",
            kind: "ROUTE",
            label: "Configure Manual & SSRF-pinned HTTPS Filing Adapter on /filing-adapters (write-only secret)",
            detail:
              "Navigate to /filing-adapters, inspect the default MANUAL adapter, create an HTTPS adapter with an auth secret (also testing SSRF rejection on 127.0.0.1 / 169.254.169.254), and verify GET responses never echo the secret.",
            expectedOutcome:
              "Private/link-local URLs are blocked by SSRF pinning, auth secret is stored write-only encrypted (masked/omitted on read), and adapter activation queues 202 FILING_ADAPTER approval.",
          },
          {
            id: "act12-s04-c04",
            kind: "UI_BUTTON",
            label: "Execute submit & acknowledge on an approved report with sg-aml-report",
            detail:
              "On an approved report in /aml/reports, complete sg-aml-report, click Submit via the configured adapter, and record regulator acknowledgement with external reference number.",
            expectedOutcome:
              "Report transitions APPROVED → SUBMITTED → ACKNOWLEDGED with immutable receipt metadata and audit_log trail.",
          },
          {
            id: "act12-s04-c05",
            kind: "DIALOG",
            label: "Work all 6 /incidents drawer tabs & generate incident report (POST /incidents/:id/report)",
            detail:
              "Navigate to /incidents, open a HIGH/security incident, populate all 6 drawer tabs (Overview, Timeline, Responders, Actions, Communications, Postmortem), verify close is blocked before Postmortem is filled, and click Generate Regulatory Report (POST /v1/admin/incidents/:id/report).",
            expectedOutcome:
              "All 6 tabs persist cleanly, high-severity/security close requires a completed Postmortem, and POST /incidents/:id/report drafts a CBL INC report linked to cbl-incident-docx-v1.",
          },
          {
            id: "act12-s04-c06",
            kind: "WORKER",
            label: "Verify RegulatoryReportWorker auto-drafting (PSP-M/AML-Q/AML-A/LTR ≥ 50k LYD) & DeadlineWorker SLAs",
            detail:
              "Verify RegulatoryReportWorker drafts periodic PSP-M, AML-Q, AML-A reports plus an LTR for a >= 50,000.000 LYD transaction, and verify DeadlineWorker's AML case SLAs and 3-business-day regulatory report filing SLA.",
            expectedOutcome:
              "RegulatoryReportWorker auto-drafts all four report types without duplicating existing periods/attempts, and DeadlineWorker raises timely SLA reminders/escalations across Libyan business days.",
          },
          {
            id: "act12-s04-c07",
            kind: "PARITY",
            label: "Record explicit Rust parity matrix for on-demand output (501), worker baseline (DEV-091) & approvals (DEV-081)",
            detail:
              "Verify Rust executes RegulatoryReportWorker baseline XML/XLSX generation (DEV-091/DEV-093), Incident Command CRUD, and DeadlineWorker SLAs while returning explicit 501s for on-demand generate-output and REGULATORY_REPORT/FILING_ADAPTER approvals.",
            expectedOutcome:
              "All ported legs match TS identically and all deferred legs fail closed with documented 501 codes and zero corrupt state.",
          },
        ],
        apis: [
          "GET /v1/admin/aml/reports",
          "PATCH /v1/admin/aml/reports/:id",
          "POST /v1/admin/aml/reports/:id/generate-output",
          "GET /v1/admin/aml/reports/:id/outputs/:outputId/download",
          "POST /v1/admin/aml/reports/:id/request-approval",
          "POST /v1/admin/aml/reports/:id/submit",
          "POST /v1/admin/aml/reports/:id/acknowledge",
          "GET /v1/admin/filing-adapters",
          "POST /v1/admin/filing-adapters",
          "GET /v1/admin/incidents",
          "POST /v1/admin/incidents/:id/report",
        ],
        workers: ["RegulatoryReportWorker", "DeadlineWorker"],
        transcripts: [
          "cbl-goaml-str-v1",
          "cbl-goaml-ltr-v1",
          "cbl-goaml-ltr-xlsx-v1",
          "cbl-psp-m-v1",
          "cbl-aml-q-v1",
          "cbl-aml-a-v1",
          "cbl-incident-docx-v1",
        ],
        safeguardCards: ["sg-aml-report"],
        dataActionIds: [
          "cli-seed-synthetic-compact",
          "cli-seed-case-showcase",
          "cli-verify-route-inventory",
        ],
        rustParity: {
          status: "RUST_501_DEFERRED",
          note: "DEV-081 / DEV-089 / DEV-091 / DEV-093: Incident Command, Filing Adapter SSRF/secret storage, DeadlineWorker SLAs, and RegulatoryReportWorker baseline XML/XLSX rendering (rust_xlsxwriter) are ported. On-demand generate-output and REGULATORY_REPORT / FILING_ADAPTER approval executors return explicit 501s.",
          deviationIds: ["DEV-081", "DEV-089", "DEV-091", "DEV-093"],
        },
      },
    ],
  },
];
