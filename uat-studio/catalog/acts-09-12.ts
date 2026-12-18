import type { StoryAct } from "./types";

export const ACTS_09_12: StoryAct[] = [
  // ===========================================================================
  // ACT 9 — Balancing the Books
  // ===========================================================================
  {
    id: "act-09",
    number: 9,
    title: "Balancing the Books",
    subtitle: "Pricing, Double-Entry Ledger, 16-Way Account Sharding & Statement Reconciliation",
    chapterTag: "CHAPTER 09 · FINANCE & LEDGER",
    storyPrologue:
      "Al-Noor Tech's Tripoli storefront and API checkout are now taking live Libyan Dinar (LYD) and US Dollar (USD) payments across Sadaad, Tadawul, MobiCash, and Card rails. Before a single dirham leaves the platform as a merchant bank payout, Finance Director Salma and Treasury Analyst Omar must prove four financial guarantees: every fee rule is approved by two people, every dirham balances across all 11 General Ledger account categories, high-traffic sharded accounts handle heavy load with zero balance drift, and partner clearing statements match the ledger down to the third decimal place.",
    storyEpilogue:
      "Every fee tier is versioned under four-eyes approval, PostgreSQL database triggers reject any attempt to edit or delete posted ledger rows, all 16-way sharded hot accounts reconcile at 0.0000 drift across currencies, and partner clearing statements match the books with automatic settlement sweeps and capped exception queues. The books are sealed and ready for merchant payouts.",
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
          "Al-Noor Tech negotiates a tiered commission schedule for its high-volume Tripoli web checkout while Finance installs per-merchant and per-rail spending limits (velocity rules) to stop runaway card testing. You will draft both a tiered commission schedule and a velocity rule, inspect their version histories, verify that expiring or deactivating a live rule requires a second admin to approve, and check how Redis rate counters behave if Redis briefly goes offline.",
        portal: "admin-front",
        routePath: "/finance/pricing",
        persona: "Finance Director (Maker) + Independent Finance Checker",
        requiredAuthorities: [
          "commission.propose",
          "velocity.propose",
          "profit.read",
          "liquidity.read",
        ],
        estimatedMinutes: 25,
        beforeYouStart: [
          "Confirm your target environment's URLs and hosts are configured in UAT Studio's Run Settings and that the deployed Admin Portal (`{{adminFront}}`) is reachable.",
          "Sign in to the Admin Portal at `{{adminFront}}` using a Finance Maker admin account provisioned for your target environment. Check your email or test mail inbox (`{{maildev}}`) if MFA or one-time login codes are delivered there.",
          "Open a second private/incognito browser window signed in to `{{adminFront}}` using an independent Finance Checker admin account provisioned for your environment so you can approve four-eyes requests without logging out.",
          "If no merchants or sample pricing rows exist yet, run the Sandbox Demo Merchant Seed (`sbx-seed-demo`) or Compact Synthetic Seeder (`cli-seed-synthetic-compact`) from the Data Lab first.",
        ],
        glossary: [
          {
            term: "Commission Profile",
            meaning:
              "A versioned fee rule defining how much the gateway charges on each payment (flat fee, percentage, or volume tiers), plus minimum/maximum caps and who pays the fee (merchant, customer surcharge, or split).",
          },
          {
            term: "Velocity Rule",
            meaning:
              "A fraud and exposure limit that caps how many payments or how much total money can pass through a merchant or payment rail within a rolling time window.",
          },
          {
            term: "Maker-Checker (Four-Eyes Approval)",
            meaning:
              "A dual-control rule where one staff member (the Maker) proposes a sensitive change and a different authorized staff member (the Checker) must review and approve it before it takes effect.",
          },
          {
            term: "LYD & Dirhams",
            meaning:
              "Libyan Dinar (LYD) uses 3 decimal places because 1.000 LYD equals 1,000 dirhams. The database stores 4 decimal places using exact decimal math — never floating-point numbers.",
          },
          {
            term: "Redis Velocity Failure Policy",
            meaning:
              "The setting that decides what checkout does if Redis is unreachable: `local-fallback` (default, counts in local process memory), `fail-open` (lets payments continue without velocity checks), or `fail-closed` (blocks payments until Redis returns).",
          },
        ],
        learning: {
          whyItExists:
            "Pricing profiles directly control platform revenue and customer surcharges, while velocity rules cap financial damage if a stolen card or leaked API key is abused. Because loosening either control creates immediate revenue or fraud risk, both are stored as immutable versioned records protected by four-eyes approval.",
          underTheHood:
            "Commission profiles support flat, percentage, and tiered bracket formulas with minimum/maximum caps, fee-bearer options (merchant, payer, or split), rounding rules, and merchant or application scoping. Expiring an active commission profile or deactivating a live velocity rule never edits the live database row directly: the backend returns HTTP 202 with a pending approval request. During checkout, the payment guard pipeline tracks rolling velocity windows in Redis; if Redis is unavailable, `REDIS_VELOCITY_FAILURE_POLICY` defaults to in-memory per-node fallback so a brief cache blip does not halt live payments unless operators explicitly choose fail-closed.",
          keyInvariants: [
            "All fee math uses exact decimal arithmetic — never floating-point — and honors 3-decimal LYD dirham rounding.",
            "Expiring a live commission profile or deactivating a live velocity rule always returns HTTP 202 Pending Approval and enforces maker ≠ checker.",
            "Velocity counting is a risk control, not a ledger invariant: `local-fallback` keeps payments moving during a short Redis outage unless operators intentionally select `fail-closed`.",
          ],
          guideRefs: ["b08-05", "b03-13", "b04-03"],
          academyRefs: ["m6", "l-m6-1", "l-m6-2"],
          watchOutFor: [
            "Tiered fee brackets must be contiguous with no gaps, overlapping ranges, or negative numbers.",
            "Under `local-fallback`, per-node in-memory counters reset if the backend restarts and are not shared across multiple server replicas.",
          ],
        },
        checks: [
          {
            id: "act09-s01-c01",
            kind: "ROUTE",
            label: "Open the Pricing page and confirm Commission Profiles & Velocity Rules load",
            detail:
              "Verify that both pricing tabs render cleanly with seeded records, status filters, and merchant/rail scope badges.",
            howTo: [
              "In the Admin Portal (`{{adminFront}}`), open the left sidebar under Finance and click Pricing (or visit `{{adminFront}}/finance/pricing`).",
              "Inspect the Commission Profiles tab and toggle the status filter between Active and Expired.",
              "Click the Velocity Rules tab and confirm seeded velocity limits appear with currency, window, and scope badges.",
              "Open your browser DevTools Console and Network tab to confirm there are no 4xx/5xx errors.",
            ],
            expectedOutcome:
              "Both `GET /v1/admin/commission-profiles` and `GET /v1/admin/velocity-rules` return HTTP 200 and display existing records with zero console errors.",
          },
          {
            id: "act09-s01-c02",
            kind: "DIALOG",
            label: "Draft flat, percentage, and tiered commission schedules",
            detail:
              "Test the New Commission Profile dialog across all three pricing modes and submit a tiered schedule for approval.",
            howTo: [
              "On the Commission Profiles tab, click New Commission Profile.",
              "Switch the calculation mode through Flat, Percentage, and Tiered to verify the form fields adapt for each mode.",
              "In Tiered mode, deliberately enter an overlapping bracket (for example `0–100` and `50–500`) and confirm the form blocks it with a validation error.",
              "Fix the brackets to contiguous LYD ranges (for example `0.000–1000.000` at 2.0%, `1000.001+` at 1.5%), set a minimum/maximum fee, choose Fee Bearer (Merchant, Payer, or Split), scope it to your demo merchant, and click Submit.",
            ],
            expectedOutcome:
              "Overlapping or invalid decimal brackets are rejected in the form; submitting valid tiers calls `POST /v1/admin/commission-profiles` and returns HTTP 202 with a pending Commission Profile approval request.",
          },
          {
            id: "act09-s01-c03",
            kind: "UI_BUTTON",
            label: "Inspect commission version history and request profile expiration",
            detail:
              "Confirm prior pricing versions are preserved in history and that expiring an active profile queues four-eyes approval.",
            howTo: [
              "Locate an active commission profile in the table and click History.",
              "Review the chronological list of effective windows, creator details, and approver timestamps, then close the modal.",
              "Click Expire Profile on the active row, enter a clear business justification (for example: 'Replacing with Q4 tiered schedule'), and confirm.",
              "Refresh the table and check whether the profile is still active while awaiting approval.",
            ],
            expectedOutcome:
              "The History modal shows immutable version history; Expire Profile returns HTTP 202 Pending Approval and keeps the current profile active until the Checker approves.",
          },
          {
            id: "act09-s01-c04",
            kind: "DIALOG",
            label: "Create a scoped velocity rule for LYD payments",
            detail:
              "Configure a rolling count and cumulative amount ceiling for a merchant or payment rail.",
            howTo: [
              "Switch to the Velocity Rules tab on `/finance/pricing` and click New Velocity Rule.",
              "Select currency `LYD`, set a short window (for example 10 minutes), enter a max transaction count (for example `3`) and a max cumulative amount (for example `5000.000`), and scope it to your demo merchant or Sadaad rail.",
              "Try submitting a negative count or non-numeric amount first to confirm validation rejects it, then submit the valid rule.",
            ],
            expectedOutcome:
              "`POST /v1/admin/velocity-rules` validates integer counts and decimal amounts cleanly and either creates or queues approval for the new velocity rule.",
          },
          {
            id: "act09-s01-c05",
            kind: "UI_BUTTON",
            label: "Inspect velocity rule history and request rule deactivation",
            detail:
              "Confirm that turning off an active fraud velocity limit requires a written reason and independent approval.",
            howTo: [
              "Click History on an active velocity rule and confirm prior versions and effective dates are shown.",
              "Click Deactivate Rule on the active row, provide a mandatory reason (for example: 'Raising ceiling after merchant volume review'), and confirm.",
              "Confirm the rule remains listed as active until a second admin approves the deactivation.",
            ],
            expectedOutcome:
              "Deactivating a live velocity rule returns HTTP 202 with a pending Velocity Rule approval request, and the rule continues enforcing limits until approved.",
          },
          {
            id: "act09-s01-c06",
            kind: "INVARIANT",
            label: "Verify Redis velocity counters and failure-policy behavior",
            detail:
              "Prove that rolling velocity limits count accurately in Redis and obey the configured failure policy if Redis becomes unreachable.",
            howTo: [
              "From your operator workstation / repo checkout, run the backend velocity unit/integration tests below to verify Redis window counting alongside `local-fallback`, `fail-open`, and `fail-closed` policies.",
              "Check the test output to confirm that exceeding the rolling count/amount blocks new attempts, `local-fallback` continues counting in memory when Redis is down, `fail-open` allows attempts, and `fail-closed` rejects with a velocity-unavailable error.",
            ],
            command: "cd backend-rs && cargo test --workspace velocity",
            expectedOutcome:
              "All velocity tests pass: Redis accurately tracks rolling windows, and each failure policy (`local-fallback`, `fail-open`, `fail-closed`) behaves exactly as documented.",
          },
          {
            id: "act09-s01-c07",
            kind: "PARITY",
            label: "Approve pending commission and velocity requests as a second admin",
            detail:
              "Complete the four-eyes cycle in the Checker window and verify both rules transition state cleanly with audit records.",
            howTo: [
              "Switch to your private browser window signed in as the independent Finance Checker and open `{{adminFront}}/approvals`.",
              "Open the pending Commission Profile approval, review the before/after diff, complete the confirmation checklist, and click Approve.",
              "Repeat for the pending Velocity Rule approval.",
              "Return to `{{adminFront}}/finance/pricing` and verify both changes are now active/expired as approved.",
            ],
            expectedOutcome:
              "Both approvals execute natively on `core-rs`, update the pricing/velocity tables atomically, and record immutable audit entries.",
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
        dataActionIds: ["sbx-seed-demo", "cli-seed-synthetic-compact", "cli-live-shadow-smoke"],
        rustParity: {
          status: "EXACT",
          note: "Commission profile routes, velocity rule routes, Redis velocity failure policies, and four-eyes approval execution run natively on `core-rs`.",
        },
      },
      {
        id: "act09-s02",
        actId: "act-09",
        sceneTitle: "Scene 9.2 · The Append-Only Double-Entry Ledger",
        title: "Double-Entry Journal Entries & Append-Only Ledger Proofs",
        narrative:
          "Treasury Analyst Omar opens the Journal Entries screen to audit how payments, surcharges, AML holds, refunds, and merchant payouts are booked across the chart of accounts. You will inspect side-by-side T-accounts, drill into an individual General Ledger account, prove directly in PostgreSQL 18 that tampering with posted journal rows is blocked by database triggers, and check monthly partition health.",
        portal: "admin-front",
        routePath: "/finance/journal-entries",
        persona: "Treasury Analyst (FINANCE) + Database Auditor (SECURITY_ADMIN)",
        requiredAuthorities: ["profit.read", "liquidity.read"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and at least one payment or synthetic dataset is populated (run `cli-seed-synthetic-compact` or `sbx-seed-history` from Data Lab if the ledger is empty).",
          "Sign in to the Admin Portal at `{{adminFront}}` using a Finance / Treasury Analyst admin account provisioned for your environment.",
          "Have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) with `sudo` privileges so you can run the rolled-back PostgreSQL append-only proof and the dry-run partition check against the deployed `core-rs` service.",
        ],
        glossary: [
          {
            term: "Double-Entry Ledger",
            meaning:
              "An accounting system where every financial event posts at least two lines whose total debits exactly equal total credits per currency, making silent money creation or loss impossible.",
          },
          {
            term: "General Ledger (GL) Account",
            meaning:
              "A categorized bucket tracking balances for a specific role — such as Treasury cash, Gateway Clearing, Merchant Wallet, Platform Income, Fee Expense, AML Hold escrow, Chargeback Reserve, or Suspense.",
          },
          {
            term: "T-Account",
            meaning:
              "A visual side-by-side layout of a journal entry showing Debit lines on one side and Credit lines on the other so an auditor can immediately confirm they sum to the exact same amount.",
          },
          {
            term: "Append-Only Trigger",
            meaning:
              "A PostgreSQL database trigger that permanently blocks any `UPDATE`, `DELETE`, or `TRUNCATE` on posted financial tables — mistakes can only be fixed by posting a new offsetting entry.",
          },
          {
            term: "Monthly Partitioning",
            meaning:
              "Splitting the `journal_lines` table into one PostgreSQL child partition per month (`journal_lines_YYYY_MM`) so queries and archives stay fast as millions of lines accumulate.",
          },
        ],
        learning: {
          whyItExists:
            "Every Libyan dinar (1.000 LYD = 1,000 dirhams) that enters or leaves the payment gateway must be backed by a balanced, immutable double-entry record. If a software bug or insider could silently edit a past line or lose a decimal place, merchant balances and bank settlement accounts would drift apart undetected.",
          underTheHood:
            "The ledger organizes balances across 11 GL account categories (Treasury, Gateway Clearing, Merchant Wallet, Platform Income, Provider Fee Expense, Gateway Fee Expense, Gateway Fee Accrual, Commission Receivable, AML Hold, Chargeback Reserve, and Suspense) and 17+ accounting scenarios (such as split-surcharge confirmation and suspense settlement). Amounts are stored as 4-decimal exact numeric columns (LYD displays 3 decimals for dirhams). PostgreSQL BEFORE UPDATE/DELETE/TRUNCATE triggers protect both `journal_entries` and `journal_lines`. Every 6 hours, `JournalPartitionWorker` pre-creates upcoming monthly partitions and raises a P1 operator case if rows ever fall into the default overflow partition. The backend strictly enforces the raw-SQL posting path with currency-scoped account lookups.",
          keyInvariants: [
            "Every posted journal entry has at least 2 lines and total debits equal total credits per currency; 0-line entries are flagged as unbalanced defects.",
            "PostgreSQL triggers abort any `UPDATE`, `DELETE`, or `TRUNCATE` on `journal_entries` or `journal_lines`.",
            "LYD amounts maintain exact 3-decimal dirham precision (4 decimals in storage) with zero floating-point math.",
            "Zero rows should ever remain stranded in the default overflow partition (`journal_lines_default`); monthly partitions are pre-created automatically.",
          ],
          guideRefs: ["b08-05", "b08-11", "b03-13"],
          academyRefs: ["m6", "l-m6-1", "l-m6-3", "lab-ledger-balancing"],
          watchOutFor: [
            "Always run the deployed `core-rs` binary's `ledger repair-default-partition` command in dry-run mode first (without `--apply`), because `--apply` takes an exclusive lock on the default partition.",
            "Raw-SQL ledger posting is mandatory (`DEV-063`): setting `LEDGER_RAW_SQL=false` is intentionally rejected at boot so no slower or non-currency-scoped posting path can run.",
          ],
        },
        checks: [
          {
            id: "act09-s02-c01",
            kind: "ROUTE",
            label: "Browse Journal Entries across all 11 GL account types and accounting scenarios",
            detail:
              "Confirm the ledger screen lists balanced postings across currencies and GL categories with exact dirham formatting.",
            howTo: [
              "In the Admin Portal, open Finance → Journal Entries (`{{adminFront}}/finance/journal-entries`).",
              "Use the currency filter to toggle between `LYD` and `USD`, and filter by reference type and GL account type.",
              "Sample entries across Merchant Wallet, Gateway Clearing, Platform Income, Fee Expense, Treasury, AML Hold, Chargeback Reserve, and Suspense.",
              "Check that LYD amounts display clean 3-decimal dirham precision with no rounding artifacts like `.000000001`.",
            ],
            expectedOutcome:
              "All seeded GL account categories and ledger scenarios render cleanly with exact decimal formatting.",
          },
          {
            id: "act09-s02-c02",
            kind: "DIALOG",
            label: "Open a journal entry detail drawer and verify the balanced T-account view",
            detail:
              "Inspect a multi-line payment or fee accrual entry to confirm debits and credits balance to the dirham.",
            howTo: [
              "Click any multi-line payment confirmation entry in the Journal Entries table (for example a split-surcharge or fee-accrual posting).",
              "In the slide-over detail drawer, inspect the Debit and Credit columns side by side.",
              "Verify the scenario name, external reference ID, posting timestamp, and the green Balanced indicator at the bottom.",
            ],
            expectedOutcome:
              "The detail drawer displays every debit and credit line, matching totals down to the dirham (0.001 LYD), and a green Balanced badge.",
          },
          {
            id: "act09-s02-c03",
            kind: "LINK",
            label: "Drill from a journal line into its General Ledger account drawer",
            detail:
              "Follow a clickable GL account link inside a journal entry to inspect that account's live and checkpoint balances.",
            howTo: [
              "While the journal entry detail drawer is open, click the Merchant Wallet or Gateway Clearing account link on one of the lines.",
              "Inspect the account drawer that opens: review the account category, currency, live sharded balance, checkpoint balance, and recent ledger postings.",
            ],
            expectedOutcome:
              "Clicking the GL account link opens the account detail drawer directly for that account without leaving the page or losing context.",
          },
          {
            id: "act09-s02-c04",
            kind: "UI_BUTTON",
            label: "Verify the unbalanced-entry detector (including 0-line entries) and XLSX export",
            detail:
              "Check the top summary card for zero unbalanced entries and export the ledger view through the shared Excel pipeline.",
            howTo: [
              "Close the drawer and examine the summary card at the top of `{{adminFront}}/finance/journal-entries`.",
              "Confirm Debit Total equals Credit Total per currency and that the Unbalanced Entries counter reads `0` (this check counts both mismatched totals and 0-line entries as unbalanced).",
              "Click Export XLSX, save the downloaded `.xlsx` file, and open it (or inspect it with a spreadsheet viewer) to verify columns and totals match the table.",
            ],
            expectedOutcome:
              "The summary card reports 0 unbalanced entries and downloads a valid `.xlsx` workbook via the shared spreadsheet pipeline.",
          },
          {
            id: "act09-s02-c05",
            kind: "INVARIANT",
            label: "Prove PostgreSQL 18 triggers block UPDATE and DELETE on the ledger",
            detail:
              "Attempt direct SQL edits against `journal_entries` and `journal_lines` inside rolled-back transactions to confirm database-level immutability.",
            howTo: [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the command block below. It auto-discovers `DATABASE_URL` (and TLS credentials if configured) from the running `pg-core-back*` systemd unit and executes inside `BEGIN ... ROLLBACK` so nothing can change even if a trigger were missing.",
              "Verify PostgreSQL rejects both the `UPDATE` on `journal_entries` and the `DELETE` on `journal_lines` with an append-only error message.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; UPDATE journal_entries SET description = 'tamper-test' WHERE id = (SELECT id FROM journal_entries LIMIT 1); ROLLBACK;\"\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; DELETE FROM journal_lines WHERE id = (SELECT id FROM journal_lines LIMIT 1); ROLLBACK;\"",
            expectedOutcome:
              "PostgreSQL aborts both commands with an append-only trigger exception; zero rows are modified or deleted.",
          },
          {
            id: "act09-s02-c06",
            kind: "WORKER",
            label: "Verify automatic monthly journal partitions and run the default-partition dry-run check",
            detail:
              "Confirm `JournalPartitionWorker` pre-created upcoming monthly tables and zero rows are stranded in the overflow partition.",
            howTo: [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the read-only dry-run partition command below using the deployed `core-rs` binary (do NOT add `--apply`).",
              "Confirm the output shows upcoming `journal_lines_YYYY_MM` monthly partitions exist and `0` rows are stranded in `journal_lines_default`.",
              "Optionally check `{{adminFront}}/cases` in the Admin Portal to confirm no P1 `ledger.partition.default_rows` incident case is open.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env DATABASE_URL=\"$DB_URL\" ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} \"$CORE_BIN\" ledger repair-default-partition",
            expectedOutcome:
              "Future monthly partitions exist, `journal_lines_default` contains 0 stranded rows, and the dry-run command exits with code 0.",
          },
          {
            id: "act09-s02-c07",
            kind: "PARITY",
            label: "Verify raw-SQL ledger posting enforcement and currency-scoped accounts",
            detail:
              "Confirm the backend refuses to start with `LEDGER_RAW_SQL=false` (documented behavior DEV-063) and always scopes account lookups by currency.",
            howTo: [
              "From your operator workstation / repo checkout, run the ledger test suite command below to verify the `LEDGER_RAW_SQL=false` startup rejection (`LEDGER_RAW_SQL_REQUIRES_RAW_PATH`) and currency-scoped posting templates.",
              "Check the test output for green results across balanced posting scenarios and raw-SQL enforcement.",
            ],
            command: "cd backend-rs && cargo test -p pg-ledger",
            expectedOutcome:
              "Tests pass, confirming `LEDGER_RAW_SQL=false` is refused and every ledger posting uses the raw-SQL path with currency-scoped GL accounts.",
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
        dataActionIds: ["cli-seed-synthetic-compact", "sbx-seed-history", "cli-live-shadow-smoke"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Documented behavior (DEV-063): the ledger strictly requires raw-SQL posting (refusing `LEDGER_RAW_SQL=false`), always scopes GL accounts by currency, generates UUIDv7 IDs in-process, and uses compare-and-set locks for shard repairs while preserving exact decimal accounting semantics.",
          deviationIds: ["DEV-063"],
        },
      },
      {
        id: "act09-s03",
        actId: "act-09",
        sceneTitle: "Scene 9.3 · Zero-Drift Invariant, 16-Way Shards & Treasury Views",
        title: "Ledger Invariant, 16-Way Shards, Checkpoint Rollup, Scaling & Shard Repair",
        narrative:
          "During a Ramadan flash sale, Al-Noor Tech's wallet and the Sadaad clearing account take hundreds of concurrent postings per second. You will verify the platform-wide zero-drift invariant, inspect how a hot GL account splits its balance across 16 shards to prevent database lock contention, trigger an incremental checkpoint rollup, scale shard count within 1..256, test the shard repair modal, and audit the Profitability and Liquidity dashboards.",
        portal: "admin-front",
        routePath: "/finance/invariant",
        persona: "Finance Director (Maker) + Independent Finance Checker",
        requiredAuthorities: ["profit.read", "liquidity.read"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and ledger data is populated (`cli-seed-synthetic-compact` in Data Lab if needed).",
          "Sign in to the Admin Portal at `{{adminFront}}` as a provisioned Finance Maker admin account.",
          "Keep your second private browser window signed in to `{{adminFront}}` as an independent Finance Checker admin account in case you test a four-eyes shard rebaseline approval.",
        ],
        glossary: [
          {
            term: "Zero-Drift Invariant",
            meaning:
              "The mathematical proof that for every currency, total debits equal total credits AND the sum of all fast-lookup account shard balances equals the sum of all immutable journal lines (drift = 0.0000).",
          },
          {
            term: "16-Way Account Sharding",
            meaning:
              "Splitting one busy ledger account into 16 (scalable up to 256) balance sub-rows so concurrent payments update different rows in parallel instead of waiting on one database row lock.",
          },
          {
            term: "O(delta) Checkpoint Rollup",
            meaning:
              "Saving a verified balance snapshot up to the latest sequence number by reading only new lines posted since the last checkpoint, rather than rescanning the entire history of the gateway.",
          },
          {
            term: "Recompute vs. Rebaseline Repair",
            meaning:
              "If a shard's sequence of journal lines is intact, Recompute fixes its cached balance immediately. If a sequence gap is detected, Rebaseline is required and must pass four-eyes Finance approval.",
          },
          {
            term: "Commission Netting",
            meaning:
              "Automatically settling accumulated commission receivable balances for direct-settlement merchants against their payable balances.",
          },
        ],
        learning: {
          whyItExists:
            "Storing a hot account's balance in a single database row forces every simultaneous checkout to queue behind one row lock. Sharding hot accounts across 16 to 256 rows unlocks high payment throughput, while incremental checkpoints, automated drift checks, and governed shard repair keep fast balances provably equal to the immutable journal.",
          underTheHood:
            "`LedgerInvariantWorker` continuously checks that total debits equal total credits and that shard sums match journal line sums for every currency, opening a P1 case on any non-zero drift. `LedgerCheckpointWorker` advances per-shard checkpoints incrementally from the last sequence number. `LedgerShardScalerWorker` scales shard widths (1..256) under load, and Finance operators can also trigger checkpoints or scaling manually from the account drawer. The shard repair modal fetches a diagnostic repair plan: intact sequences run an immediate Recompute, whereas broken sequences classify as Rebaseline and queue a 202 approval for a second Finance checker. `CommissionNettingWorker` nets merchant-direct commission receivables.",
          keyInvariants: [
            "Ledger drift MUST be `0.0000` across every active currency (LYD, USD, EUR); any drift opens a P1 incident.",
            "Shard count must stay within `1..256`; scaling up adds zero-balance shards without changing the account's total balance.",
            "Intact shard sequences allow immediate Recompute; broken sequences require four-eyes approval (`GL_SHARD_REPAIR`) before Rebaseline runs.",
            "The `gl_shard_repairs` history table is protected by an append-only database trigger.",
          ],
          guideRefs: ["b08-05", "b08-11", "b10-05", "b03-09"],
          academyRefs: ["m6", "l-m6-2", "l-m6-4", "lab-ledger-balancing"],
          watchOutFor: [
            "Shard repair applies updates using compare-and-set on `(current_balance, line_seq)` (documented behavior DEV-063) so concurrent traffic is never overwritten.",
            "After running large clearing settlements, refresh `/finance/liquidity` to confirm clearing ageing buckets drop cleanly.",
          ],
        },
        checks: [
          {
            id: "act09-s03-c01",
            kind: "ROUTE",
            label: "Verify zero ledger drift across every currency on the Invariant dashboard",
            detail:
              "Confirm total debits, total credits, shard sums, and journal sums match with `0.0000` drift.",
            howTo: [
              "In the Admin Portal, open Finance → Ledger Invariant (`{{adminFront}}/finance/invariant`).",
              "Review each currency summary card (`LYD`, `USD`, and any other active currency).",
              "Verify that Total Debits equals Total Credits, Shard Balance Sum equals Journal Line Sum, Drift reads `0.0000`, and a recent worker check timestamp is displayed.",
            ],
            expectedOutcome:
              "Every currency card shows a green healthy status and `0.0000` drift with no P1 drift alerts.",
          },
          {
            id: "act09-s03-c02",
            kind: "DIALOG",
            label: "Inspect the 16-way shard breakdown inside a General Ledger account drawer",
            detail:
              "Open a hot Merchant Wallet or Gateway Clearing account and confirm all 16 shards sum cleanly to the account total.",
            howTo: [
              "From `/finance/invariant` (or by clicking an account in `/finance/journal-entries`), open the account drawer for a busy `MERCHANT_WALLET` or `GATEWAY_CLEARING` account.",
              "Expand the Shards table inside the drawer.",
              "Inspect shard indices `0` through `15`, noting each shard's current balance, checkpoint balance, checkpoint sequence, and latest line sequence.",
            ],
            expectedOutcome:
              "All 16 shards display cleanly and the sum of all shard balances equals the account's headline balance to the exact dirham.",
          },
          {
            id: "act09-s03-c03",
            kind: "UI_BUTTON",
            label: "Trigger a manual incremental checkpoint rollup",
            detail:
              "Advance shard checkpoints on demand and confirm live balances stay untouched.",
            howTo: [
              "Inside the open GL account drawer, note the current headline balance and `checkpoint_seq` values.",
              "Click Run Checkpoint Rollup (calling `POST /v1/admin/finance/gl-accounts/:id/checkpoint`).",
              "Wait for the success banner and verify `checkpoint_seq` catches up to `line_seq` while the account's total balance remains unchanged.",
            ],
            expectedOutcome:
              "The endpoint returns HTTP 200, checkpoint sequences advance to the latest line sequence, and live balances do not change.",
          },
          {
            id: "act09-s03-c04",
            kind: "UI_BUTTON",
            label: "Test shard-count bounds validation and scale a hot account within 1..256",
            detail:
              "Verify out-of-range shard counts are rejected and valid scaling adds new zero-balance shards without balance drift.",
            howTo: [
              "Inside the GL account drawer, click Set Shard Count (or Scale Shards).",
              "First try invalid counts `0` and `257` and confirm the form/API rejects them with a 400 validation error.",
              "Now enter `32` (scaling from 16 → 32) and confirm.",
              "Verify the shards table now lists 32 rows (new shards at `0.0000`) and the account's total balance is identical to before.",
            ],
            expectedOutcome:
              "Counts outside `1..256` fail with HTTP 400; scaling to 32 succeeds with HTTP 200 and preserves the exact total balance.",
          },
          {
            id: "act09-s03-c05",
            kind: "DIALOG",
            label: "Inspect the Shard Repair modal for Recompute vs. four-eyes Rebaseline flows",
            detail:
              "Fetch a shard's repair plan and verify intact sequences allow immediate Recompute while broken sequences require four-eyes approval.",
            howTo: [
              "In the shards table inside the GL account drawer, click Repair on any shard row to open the Shard Repair modal.",
              "Observe the diagnostic repair plan fetched from `GET /v1/admin/finance/gl-accounts/:id/shards/:shardId/repair-plan`.",
              "Confirm that for an intact sequence, the modal offers immediate Recompute; run Recompute and verify a new repair audit entry is recorded.",
              "Note in the UI/documentation (and backend unit test) that if a sequence gap is ever detected, the plan switches to Rebaseline and returns HTTP 202 requiring a second Finance checker to approve (`GL_SHARD_REPAIR`).",
            ],
            expectedOutcome:
              "The repair plan accurately reports sequence integrity, Recompute succeeds immediately with an append-only repair log row, and Rebaseline is gated behind four-eyes approval.",
          },
          {
            id: "act09-s03-c06",
            kind: "ROUTE",
            label: "Audit the Profitability dashboard and export its Excel report",
            detail:
              "Confirm platform income vs. provider/gateway fee expense charts reconcile with ledger accounts and export cleanly.",
            howTo: [
              "Navigate to Finance → Profitability (`{{adminFront}}/finance/profitability`).",
              "Switch the date range and currency filter (`LYD` vs `USD`) and verify gross margin, platform income, and fee expense charts update cleanly.",
              "Click Export XLSX and open the downloaded file to confirm numbers match the on-screen charts.",
            ],
            expectedOutcome:
              "Profitability totals reconcile with Platform Income minus Fee Expense accounts and download cleanly as an `.xlsx` workbook.",
          },
          {
            id: "act09-s03-c07",
            kind: "ROUTE",
            label: "Audit the Liquidity dashboard, clearing ageing buckets, and route caps",
            detail:
              "Verify treasury cash coverage, clearing settlement ageing, merchant liabilities, and per-route capacity utilization.",
            howTo: [
              "Navigate to Finance → Liquidity (`{{adminFront}}/finance/liquidity`).",
              "Inspect Treasury cash vs. Gateway Clearing ageing buckets and total merchant wallet liabilities.",
              "Scroll to the Route Capacity Utilization panel (backed by `GET /v1/admin/finance/route-caps`) and verify daily/monthly cap percentages show real numeric figures with no `NaN` or blank cards.",
            ],
            expectedOutcome:
              "Clearing ageing, cash cover ratio, merchant liabilities, and per-route capacity caps render accurately.",
          },
          {
            id: "act09-s03-c08",
            kind: "WORKER",
            label: "Verify all four ledger maintenance workers tick cleanly without errors",
            detail:
              "Check core backend logs (or `/system/jobs-outbox`) to confirm the invariant, checkpoint, scaler, and commission-netting workers are healthy.",
            howTo: [
              "Open System → Jobs & Outbox (`{{adminFront}}/system/jobs-outbox`) in the Admin Portal and check the Worker Telemetry panel for `LedgerInvariantWorker`, `LedgerCheckpointWorker`, `LedgerShardScalerWorker`, and `CommissionNettingWorker`.",
              "Optionally SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the journald log filter command below to confirm clean worker ticks and zero fatal errors.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -E \"LedgerInvariant|LedgerCheckpoint|LedgerShardScaler|CommissionNetting\" | tail -n 30",
            expectedOutcome:
              "All four workers show healthy recent heartbeats/ticks, zero fatal errors, and balanced commission-netting entries when receivables exist.",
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
        dataActionIds: ["cli-seed-synthetic-compact", "fr-settle-clearing", "cli-live-shadow-smoke"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Documented behavior (DEV-063): shard repairs apply via compare-and-set on `(current_balance, line_seq)` rather than locking the entire tail; four-eyes shard rebaseline approval and all four ledger maintenance workers run natively on `core-rs`.",
          deviationIds: ["DEV-063"],
        },
      },
      {
        id: "act09-s04",
        actId: "act-09",
        sceneTitle: "Scene 9.4 · Partner Statements & Reconciliation Pipeline",
        title: "Statement Reconciliation Pipeline & Schedule Monitoring",
        narrative:
          "At the end of the Tripoli business day, Fake Rails produces a clearing statement for settled Sadaad and Card transactions — including a deliberate fee variance and an exception row. You will configure a Statement Source with column-mapping and tolerance rules, upload the raw statement file after completing the reconciliation safeguard checklist, prove duplicate uploads are blocked by SHA-256 fingerprinting, watch background settlement sweeps run, and verify missing-statement deadline alarms.",
        portal: "admin-front",
        routePath: "/reconciliation",
        persona: "Treasury Analyst (FINANCE) + Senior Operations Lead (OPERATOR)",
        requiredAuthorities: ["reconciliation.run", "reconciliation.resolve"],
        estimatedMinutes: 25,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings, including the Admin Portal (`{{adminFront}}`) and Fake Rails (`{{fakeRailsFront}}`, signed in with your environment's provisioned Fake Rails admin account).",
          "In UAT Studio's Data Lab (or inside the Fake Rails portal at `{{fakeRailsFront}}`), run Settle Pending Fake Rails Clearing Batch (`fr-settle-clearing`) and Generate Fake Rails Clearing Statement (`fr-generate-statement`) so you have a fresh CSV/XLSX clearing file to upload.",
          "Sign in to the Admin Portal at `{{adminFront}}` using a provisioned Finance / Operations admin account.",
        ],
        glossary: [
          {
            term: "Statement Reconciliation",
            meaning:
              "Comparing the external clearing file sent by a payment partner (bank or rail) against the gateway's internal transaction records to catch missing payments, fee differences, or chargebacks.",
          },
          {
            term: "Settlement Sweep",
            meaning:
              "The automated accounting entry that moves money from Gateway Clearing (promised by the partner) into Treasury (actually settled into our bank account) once a payment matches on a clearing statement.",
          },
          {
            term: "Fee Variance True-Up",
            meaning:
              "An automatic adjustment entry booked when the partner's actual settlement fee differs slightly from the fee estimated at checkout time.",
          },
          {
            term: "SHA-256 Deduplication",
            meaning:
              "Computing a cryptographic fingerprint of every uploaded statement file per source so accidentally uploading the same file twice is refused and can never double-book settlement sweeps.",
          },
          {
            term: "Overflow Case Cap (500)",
            meaning:
              "A safety limit that creates individual operator cases for up to 500 mismatched rows per run, plus one summary overflow case if a bad file has thousands of mismatches, preventing alert storms.",
          },
        ],
        learning: {
          whyItExists:
            "Real-time webhooks can drop, arrive late, or report slightly different acquirer fees than quoted. End-of-day partner clearing statements are the external financial truth that confirms money arrived in Treasury, books fee true-ups, opens chargeback disputes, and raises operator cases for every discrepancy.",
          underTheHood:
            "The `/reconciliation` screen has three tabs: (1) Reconciliation Runs (with a Detail Drawer, two-way links to Operator Cases, encrypted statement download, and XLSX export); (2) Statement Sources (with a visual parser configuration form for column mappings/formats, a mismatch tolerance form, and a cron schedule); and (3) Upload & Preview (streaming raw files up to 100 MiB with per-source SHA-256 deduplication and the `sg-run-reconciliation` safeguard checklist). Uploading queues an asynchronous `RECONCILIATION_RUN` job processed by `BackgroundJobWorker`, which posts settlement sweeps and fee true-ups and opens keyed exception cases (capped at 500 plus one overflow summary case). `StatementScheduleWorker` checks expected arrival schedules every 5 minutes in `Africa/Tripoli` time and opens a P2 missing-statement case if a file is more than 120 minutes overdue.",
          keyInvariants: [
            "Re-uploading the exact same statement file for the same source is rejected by `(sourceId, sha256)` deduplication so settlement sweeps never double-book.",
            "If a partner statement confirms a payment that is still `UNKNOWN` locally, the system attaches statement evidence to the existing operator case instead of silently moving money without human review.",
            "Exception cases are capped at 500 per run plus exactly one `recon.overflow:<runId>` summary case.",
            "Original partner statement files are stored untouched in encrypted object storage — operators resolve variances via cases or adjustments, never by editing the bank's file.",
          ],
          guideRefs: ["b08-06", "b08-10", "b10-05"],
          academyRefs: ["m6", "l-m6-5", "lab-reconciliation-desk"],
          watchOutFor: [
            "Schedule evaluation supports any IANA timezone (defaulting to `Africa/Tripoli`) via standard 5-field cron expressions (documented behavior DEV-078).",
            "Upload & Preview streams the raw file body (up to 100 MiB) — make sure the chosen file format (CSV vs. XLSX) matches the Statement Source's parser setting.",
          ],
        },
        checks: [
          {
            id: "act09-s04-c01",
            kind: "DIALOG",
            label: "Configure a Statement Source with parser columns, tolerances, and Tripoli schedule (Tab 2)",
            detail:
              "Create or edit a Fake Rails statement source defining how columns are parsed, how variances are tolerated, and when files are due.",
            howTo: [
              "In the Admin Portal, open Finance → Reconciliation (`{{adminFront}}/reconciliation`) and click the Statement Sources tab.",
              "Click New Statement Source (or edit an existing Fake Rails source).",
              "In the parser setup section, map the reference, amount, fee, currency, and settlement-date columns and select CSV or XLSX.",
              "In the mismatch policy section, set fee/amount variance tolerances, enter a daily cron schedule (for example `0 23 * * *` in `Africa/Tripoli`), and save.",
            ],
            expectedOutcome:
              "The statement source saves cleanly and appears in the Statement Sources list with its validated parser badges, tolerance settings, and cron schedule.",
          },
          {
            id: "act09-s04-c02",
            kind: "UI_BUTTON",
            label: "Preview a clearing statement, complete the safeguard checklist, and upload (Tab 3)",
            detail:
              "Drop a Fake Rails clearing statement into Upload & Preview, complete the reconciliation checklist, and queue the run.",
            howTo: [
              "Ensure you have a clearing statement file generated from Fake Rails (`fr-generate-statement` in Data Lab, or download from `{{fakeRailsFront}}`).",
              "Switch to the Upload & Preview tab on `{{adminFront}}/reconciliation`, select your Statement Source, and drop/select the statement file.",
              "Verify the preview table displays parsed rows and amounts cleanly.",
              "Click Run Reconciliation, tick every box in the Reconciliation Safeguard Checklist (`sg-run-reconciliation`), and confirm.",
            ],
            expectedOutcome:
              "`POST /v1/admin/reconciliation/upload` accepts the raw file, stages it in encrypted object storage, and returns HTTP 202 with a queued `RECONCILIATION_RUN` job ID.",
          },
          {
            id: "act09-s04-c03",
            kind: "INVARIANT",
            label: "Prove duplicate statement uploads are blocked by SHA-256 deduplication",
            detail:
              "Re-upload the exact same file against the same Statement Source to verify double-booking is prevented.",
            howTo: [
              "Stay on Tab 3 (Upload & Preview), select the exact same Statement Source, and select the exact same statement file you just uploaded.",
              "Click Run Reconciliation and confirm.",
              "Observe the error banner and the Network response status.",
            ],
            expectedOutcome:
              "The backend rejects the duplicate upload based on `(sourceId, sha256)` and does NOT queue a second reconciliation run or duplicate settlement sweeps.",
          },
          {
            id: "act09-s04-c04",
            kind: "WORKER",
            label: "Verify background settlement sweeps, fee variance true-ups, and exception case creation",
            detail:
              "Confirm `BackgroundJobWorker` completes the run, posts balanced sweep/variance entries, and opens keyed operator cases (capped at 500).",
            howTo: [
              "Open System → Jobs & Outbox (`{{adminFront}}/system/jobs-outbox`) or refresh Tab 1 of `/reconciliation` until the `RECONCILIATION_RUN` job reaches `COMPLETED`.",
              "Open Finance → Journal Entries (`{{adminFront}}/finance/journal-entries`) and filter for `SETTLEMENT_SWEEP` and `FEE_VARIANCE_TRUE_UP` entries created by the run.",
              "Open Operations → Cases (`{{adminFront}}/cases`) and verify any unmatched or variance rows opened keyed `recon.item:<itemId>` cases.",
              "Optionally, from your operator workstation / repo checkout, run the command below to verify the 500-case overflow cap (`recon.overflow:<runId>`) in the automated reconciliation test suite.",
            ],
            command: "cd backend-rs && cargo test --workspace reconciliation",
            expectedOutcome:
              "Matched items post balanced Gateway Clearing → Treasury sweeps, fee deltas post true-ups, statement chargebacks queue dispute intake, and exception cases honor the 500-case overflow cap.",
          },
          {
            id: "act09-s04-c05",
            kind: "DIALOG",
            label: "Inspect the Reconciliation Run drawer, linked cases, statement download & XLSX export (Tab 1)",
            detail:
              "Verify full traceability from a finished run to its operator cases, original encrypted file, and Excel export.",
            howTo: [
              "Return to Tab 1 (Reconciliation Runs) on `{{adminFront}}/reconciliation` and click your completed run to open its Detail Drawer.",
              "Inspect matched, variance, and missing row counts.",
              "Click a linked Operator Case badge to confirm it navigates directly to that case's detail page (and back).",
              "Return to the drawer, click Download Statement to confirm the original file downloads cleanly from encrypted storage, then click Export Run to download the XLSX report.",
            ],
            expectedOutcome:
              "Bi-directional case links work cleanly, Download Statement streams the decrypted original file matching the upload, and Export Run downloads a valid XLSX workbook.",
          },
          {
            id: "act09-s04-c06",
            kind: "WORKER",
            label: "Verify missing-statement schedule monitoring opens a P2 overdue case",
            detail:
              "Confirm `StatementScheduleWorker` raises a P2 case when a scheduled partner statement is more than 120 minutes past due and auto-resolves it once uploaded.",
            howTo: [
              "In Tab 2 (Statement Sources), verify or create a source with a cron schedule whose most recent slot is more than 120 minutes in the past with no uploaded file for that slot (or check worker tests).",
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and check `StatementScheduleWorker` logs using the journald command below, then inspect `{{adminFront}}/cases` for a P2 `statement.missing:<source>:<slot>` case.",
              "Upload a statement covering that slot and confirm the overdue case resolves automatically.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -i \"StatementSchedule\" | tail -n 20",
            expectedOutcome:
              "`StatementScheduleWorker` opens one keyed P2 `statement.missing:<source>:<slot>` case after the 120-minute grace window and auto-resolves it when the statement arrives.",
          },
          {
            id: "act09-s04-c07",
            kind: "PARITY",
            label: "Verify timezone-aware schedule evaluation and end-to-end reconciliation contract",
            detail:
              "Confirm `core-rs` evaluates cron schedules in any IANA timezone (`Africa/Tripoli` default, documented behavior DEV-078) and executes sweeps and follow-up cases reliably.",
            howTo: [
              "Inspect the schedule configuration on a Statement Source and verify `Africa/Tripoli` is accepted as the default IANA timezone.",
              "From your operator workstation / repo checkout, run the backend schedule worker tests below to confirm timezone-aware cron evaluation and overdue-case creation pass cleanly.",
            ],
            command: "cd backend-rs && cargo test --workspace statement_schedule",
            expectedOutcome:
              "Statement ingestion, settlement sweeps, overflow caps, and IANA timezone-aware schedule alerts all pass on `core-rs`.",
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
          note: "Documented behavior (DEV-078): `StatementScheduleWorker` evaluates 5-field cron schedules using full IANA timezones (`Africa/Tripoli` by default) and encrypts notice addresses via the configured address cipher. Ingestion, settlement sweeps, and 500-case overflow caps conform to the documented contract.",
          deviationIds: ["DEV-078"],
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 10 — Post-Payment Money Movement
  // ===========================================================================
  {
    id: "act-10",
    number: 10,
    title: "Post-Payment Money Movement",
    subtitle: "Merchant Statements, Bank Cash-Outs, Maker-Checker Refunds & Encrypted Dispute Evidence",
    chapterTag: "CHAPTER 10 · PAYOUTS, REFUNDS & DISPUTES",
    storyPrologue:
      "With Al-Noor Tech's clearing balances reconciled, merchant founder Tariq logs into the Merchant Portal to download his cryptographically sealed monthly statement and request his first LYD bank payout. Almost at the same time, a Tripoli buyer returns a Sadaad order for a refund and a cardholder opens a chargeback dispute — putting every post-payment money-movement safeguard, Libyan business-hours SLA, refund inquiry worker, and encrypted evidence vault to the test.",
    storyEpilogue:
      "Tariq's monthly statement hashes verify cleanly, his cash-out clears within the Sunday–Thursday Libyan banking-week SLA, the buyer's refund completes through four-eyes Finance approval with single-owner booking, and the chargeback carries antivirus-scanned encrypted vault evidence with automated T-72h/24h deadlines.",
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
          "Merchant founder Tariq signs in to the Merchant Portal to verify his monthly closing balance and request a 5,000.000 LYD payout to Al-Noor Tech's KYB-approved bank account. You will regression-check two previously fixed frontend wiring issues (BUG-07 on `/portal/statements` access and BUG-01 on `/portal/cashouts` wallet dropdown loading), verify the monthly statement SHA-256 snapshot hash, and prove that server-side MFA step-up, available-balance checks, KYB bank binding, and idempotency keys cannot be bypassed.",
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
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that the deployed Merchant Portal (`{{merchantFront}}`) and Merchant API (`{{merchantApi}}`) are reachable.",
          "Sign in to the Merchant Portal at `{{merchantFront}}` using a Merchant Admin account provisioned for your target environment.",
          "Open your test mail inbox (`{{maildev}}` in non-production environments, or the merchant's configured MFA inbox/authenticator) in a separate tab so you can read MFA one-time codes needed for cash-out step-up verification.",
          "If your merchant wallet has a `0.000 LYD` balance, run Sandbox Demo Merchant Seed (`sbx-seed-demo`) or Sandbox History Seed (`sbx-seed-history`) from the Data Lab first.",
        ],
        glossary: [
          {
            term: "Monthly Statement Snapshot Hash",
            meaning:
              "A deterministic SHA-256 fingerprint covering a month's opening balance, every posted transaction, and closing balance so merchants and auditors can prove a statement was never altered.",
          },
          {
            term: "Cash-Out (Merchant Payout)",
            meaning:
              "A merchant's request to withdraw settled wallet funds into their KYB-approved bank account via bank transfer.",
          },
          {
            term: "KYB Payout Bank Hash",
            meaning:
              "A cryptographic snapshot of the merchant's verified bank IBAN/account details copied onto each cash-out at request time so later profile edits cannot hijack an in-flight bank wire.",
          },
          {
            term: "Idempotency Key",
            meaning:
              "A unique client-generated token sent with a payout request; if the request is retried after a network timeout, the server returns the original cash-out instead of paying the merchant twice.",
          },
          {
            term: "Step-Up MFA",
            meaning:
              "Requiring a fresh 6-digit one-time verification code right before a high-risk action (like withdrawing money), even when the user is already signed in.",
          },
        ],
        learning: {
          whyItExists:
            "Merchants depend on tamper-evident monthly statements for accounting and tax audits, and on MFA-gated, idempotent cash-outs bound to their KYB-approved bank account so a stolen browser session or double-clicked button can never overdraw a wallet or divert a wire.",
          underTheHood:
            "Monthly statements are fetched from `GET /v1/merchant/wallets/:id/statements` and exported via the shared XLSX pipeline with a SHA-256 `snapshotHash` sealing opening balance, postings, and closing balance. Cash-outs require fresh MFA verification, an `idempotencyKey` (HTTP header or JSON body), and a KYB-approved payout bank account; inside a locked database transaction, `core-rs` checks `availableBalance = liveWalletBalance − sum(openCashouts)` before creating a `PENDING` cash-out. This scene also regression-tests two historical frontend defects that are now resolved: BUG-07 (direct navigation to `/portal/statements` previously failed the frontend route guard) and BUG-01 (`/portal/cashouts` wallet selector previously hit an unmounted `/options/wallets` endpoint).",
          keyInvariants: [
            "Every monthly statement carries a deterministic SHA-256 `snapshotHash`, and one month's closing balance always equals the next month's opening balance.",
            "Cash-out requests MUST pass step-up MFA, snapshot the merchant's KYB-approved `payoutAccountHash`, and enforce `amount <= walletBalance − sum(openCashouts)`.",
            "Replaying `POST /v1/merchant/cashouts` with the same `Idempotency-Key` returns the original cash-out ID and never reserves funds twice.",
            "Frontend route guards are advisory only — `core-rs` independently enforces every merchant authority on the server.",
          ],
          guideRefs: ["b08-07", "b03-09", "b05-06"],
          academyRefs: ["m6", "l-m6-6", "lab-cashout-adjustments"],
          watchOutFor: [
            "BUG-07 (historical, resolved): If direct navigation to `{{merchantFront}}/portal/statements` redirects or shows Access Denied, log a regression against BUG-07.",
            "BUG-01 (historical, resolved): Watch the DevTools Network tab on `/portal/cashouts`; if `GET /v1/merchant/options/wallets` returns 404, log a regression against BUG-01.",
          ],
        },
        checks: [
          {
            id: "act10-s01-c01",
            kind: "ROUTE",
            label: "Open Merchant Statements (/portal/statements) and verify BUG-07 regression fix",
            detail:
              "Confirm a merchant admin can navigate directly to Statements and load monthly statement rows with SHA-256 hashes.",
            howTo: [
              "In the Merchant Portal (`{{merchantFront}}`), click Statements in the sidebar AND test typing `{{merchantFront}}/portal/statements` directly into the browser address bar.",
              "Verify the page renders without redirecting to an Access Denied or 404 screen (verifying BUG-07 stays fixed).",
              "Confirm monthly rows load from `GET /v1/merchant/wallets/:id/statements` with opening balance, closing balance, and a SHA-256 `snapshotHash`.",
            ],
            expectedOutcome:
              "Direct navigation to `/portal/statements` succeeds (BUG-07 remains resolved) and `GET /v1/merchant/wallets/:id/statements` returns HTTP 200 with monthly statements and `snapshotHash` values.",
          },
          {
            id: "act10-s01-c02",
            kind: "API",
            label: "Download a monthly statement XLSX export and verify balance math",
            detail:
              "Confirm the exported Excel statement matches the opening balance, posted movements, closing balance, and snapshot hash.",
            howTo: [
              "On `/portal/statements`, pick a month with posted transactions and click Export XLSX (calling `GET /v1/merchant/wallets/:id/statements/:month/export`).",
              "Open the downloaded `.xlsx` file and confirm the opening balance plus net ledger movements equals the closing balance down to the third decimal place (LYD dirhams).",
              "Confirm the displayed `snapshotHash` matches the value shown in the UI.",
            ],
            expectedOutcome:
              "A valid `.xlsx` workbook downloads cleanly, closing balance equals opening balance plus net postings, and the `snapshotHash` is present and deterministic.",
          },
          {
            id: "act10-s01-c03",
            kind: "ROUTE",
            label: "Open Merchant Cash-Outs (/portal/cashouts) and verify wallet dropdown (BUG-01 regression fix)",
            detail:
              "Verify the Cash-Outs page and Request Cash-Out wallet selector load cleanly with no 404 on `/options/wallets`.",
            howTo: [
              "Open browser DevTools → Network tab, then navigate to `{{merchantFront}}/portal/cashouts`.",
              "Click Request Cash-Out to open the payout request modal.",
              "Inspect the Wallet dropdown and check the Network tab for `GET /v1/merchant/options/wallets`.",
            ],
            expectedOutcome:
              "The wallet selector populates with Al-Noor Tech's active wallets and `GET /v1/merchant/options/wallets` returns HTTP 200 (BUG-01 remains resolved; if 404 appears, record a BUG-01 regression).",
          },
          {
            id: "act10-s01-c04",
            kind: "API",
            label: "Prove cash-out creation fails without valid step-up MFA verification",
            detail:
              "Verify `core-rs` rejects a cash-out request when no valid MFA code or step-up token is supplied.",
            howTo: [
              "In the Request Cash-Out dialog, try submitting with a wrong 6-digit MFA code (for example `000000`), OR call `POST /v1/merchant/cashouts` directly via curl without an MFA verification code using your merchant bearer token.",
              "Inspect the response status and confirm no new cash-out appears in the table.",
            ],
            command:
              "curl -ki -X POST \"{{merchantApi}}/api/v1/merchant/cashouts\" -H \"Authorization: Bearer $MERCHANT_TOKEN\" -H \"Content-Type: application/json\" -H \"Idempotency-Key: uat-no-mfa-1\" -d '{\"walletId\":\"'$WALLET_ID'\",\"amount\":\"100.000\"}'",
            expectedOutcome:
              "The backend refuses the request with HTTP 401/403 (MFA required/invalid) and creates zero cash-out rows.",
          },
          {
            id: "act10-s01-c05",
            kind: "INVARIANT",
            label: "Verify available-balance overdraft protection and KYB bank account binding",
            detail:
              "Prove you cannot withdraw more than `(wallet balance − open cash-outs)` and that a valid payout snapshots the KYB-approved bank hash.",
            howTo: [
              "Note your wallet's available balance in `/portal/cashouts`.",
              "Attempt to request a cash-out larger than your available balance (for example `999999999.000` LYD) with a valid MFA code from your mail inbox (`{{maildev}}` or configured authenticator).",
              "Confirm the request is rejected with `409 INSUFFICIENT_AVAILABLE_BALANCE`.",
              "Now submit a valid cash-out within your available balance (for example `50.000` LYD) and inspect the created `PENDING` cash-out details to confirm the KYB-verified bank destination is snapshotted.",
            ],
            expectedOutcome:
              "Overdraft attempts fail with HTTP 409 `INSUFFICIENT_AVAILABLE_BALANCE`; valid requests create a `PENDING` cash-out bound to the merchant's KYB `payoutAccountHash`.",
          },
          {
            id: "act10-s01-c06",
            kind: "INVARIANT",
            label: "Verify Idempotency-Key replay protection prevents duplicate payouts",
            detail:
              "Send the exact same `POST /v1/merchant/cashouts` call twice with the same `Idempotency-Key` and verify only one payout is created.",
            howTo: [
              "Run the curl command below twice in a row with the same `Idempotency-Key` value (after filling in `$MERCHANT_TOKEN`, `$WALLET_ID`, and a valid MFA token/step-up header if required by your session).",
              "Compare the returned cash-out `id` from both calls and check `/portal/cashouts` to confirm only one row exists and available balance was only reserved once.",
            ],
            command:
              "KEY=\"uat-cashout-idem-$(date +%s)\"; for i in 1 2; do curl -ks -X POST \"{{merchantApi}}/api/v1/merchant/cashouts\" -H \"Authorization: Bearer $MERCHANT_TOKEN\" -H \"Content-Type: application/json\" -H \"Idempotency-Key: $KEY\" -d '{\"walletId\":\"'$WALLET_ID'\",\"amount\":\"10.000\",\"idempotencyKey\":\"'$KEY'\"}'; echo; done",
            expectedOutcome:
              "Both calls return the exact same cash-out ID; no duplicate payout row is created and available balance is not double-reserved.",
          },
          {
            id: "act10-s01-c07",
            kind: "PARITY",
            label: "Verify merchant statement & cash-out contract on core-rs",
            detail:
              "Confirm statement generation, XLSX export, MFA gating, overdraft checks, and idempotency work end-to-end on the Rust backend.",
            howTo: [
              "From your operator workstation / repo checkout, run the backend cash-out and statement test suite using the command below.",
              "Confirm every statement snapshot-hash and cash-out invariant test passes cleanly.",
            ],
            command: "cd backend-rs && cargo test --workspace cashout",
            expectedOutcome:
              "All merchant cash-out and statement tests pass on `core-rs`, verifying MFA, KYB bank binding, available-balance locking, and idempotency.",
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
          note: "Merchant monthly statement generation, SHA-256 snapshot hashing, XLSX export, and idempotent MFA-gated cash-out creation run natively on `core-rs`. Historical frontend issues BUG-01 and BUG-07 are resolved and regression-verified in this scene.",
        },
        knownBugIds: ["BUG-01", "BUG-07"],
      },
      {
        id: "act10-s02",
        actId: "act-10",
        sceneTitle: "Scene 10.2 · Admin Cash-Out Processing & Libyan SLA",
        title: "Admin Cash-Out Processing & Libyan Business-Hours SLA",
        narrative:
          "Finance Director Salma opens the Admin Cash-Outs queue to settle Al-Noor Tech's pending LYD payout. You will inspect per-currency summary totals, review the merchant's snapshotted IBAN and AML clearance in the Detail Drawer, process one cash-out (tracing the posted accounting entry), reject a second test cash-out (verifying reserved balance is released), and confirm that payout SLA deadlines count only Libyan Sunday–Thursday business hours.",
        portal: "admin-front",
        routePath: "/cashouts",
        persona: "Finance Director (FINANCE)",
        requiredAuthorities: ["cashout.process"],
        estimatedMinutes: 25,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and at least two `PENDING` cash-out requests exist (create them in Scene 10.1 or seed via Data Lab).",
          "Sign in to the Admin Portal at `{{adminFront}}` using a Finance Director / Finance admin account provisioned for your target environment.",
          "Open your environment's mail inbox (`{{maildev}}` in non-production environments) so you can verify merchant payout completion and rejection emails.",
        ],
        glossary: [
          {
            term: "Cash-Out SLA",
            meaning:
              "The service-level time target for Finance to process a merchant's withdrawal: reminder at 75% elapsed, P2 operator case at 100%, and P1 escalation at 200%.",
          },
          {
            term: "Libyan Business Week",
            meaning:
              "Sunday through Thursday in `Africa/Tripoli` time. Friday and Saturday are the weekend in Libya, so payout SLA clocks pause over Friday and Saturday.",
          },
          {
            term: "Safeguard Checklist",
            meaning:
              "A mandatory confirmation dialog (`sg-process-cashout` / `sg-reject-cashout`) that forces the operator to verify bank details and risk checks before executing an irreversible payout action.",
          },
          {
            term: "Single-Actor Audited Execution",
            meaning:
              "Processing a cash-out executes immediately under the Finance operator's authority (without a second approval queue), so completing the safeguard checklist and checking the bank reference is essential.",
          },
          {
            term: "Reserved Available Balance",
            meaning:
              "Funds set aside when a merchant submits a cash-out so they cannot request the same balance twice; rejecting the cash-out frees the reservation immediately.",
          },
        ],
        learning: {
          whyItExists:
            "Payouts turn digital wallet balances into irreversible bank transfers. Finance staff need immediate visibility into wallet liquidity, snapshotted bank accounts, and AML clearance — backed by Libyan Sunday–Thursday banking-week SLA tracking so merchants never wait silently for their money.",
          underTheHood:
            "The `/cashouts` desk offers Open, History, and All tabs plus a currency-aware summary and XLSX export card (never summing LYD and USD together). Processing a cash-out is a safeguarded, single-actor Finance action (`sg-process-cashout`): in one atomic transaction, `core-rs` updates the cash-out to `COMPLETED`, posts a balanced `CASHOUT` journal entry (debiting Merchant Wallet, crediting Treasury), writes a merchant notification to the outbox, and appends an audit event. Rejecting (`sg-reject-cashout`) records a mandatory reason and frees the merchant's reserved balance. `DeadlineWorker` measures elapsed time strictly across Libyan Sunday–Thursday business hours (`Africa/Tripoli`), firing a reminder at 75%, a P2 case (`cashout.sla:<id>:1`) at 100%, and a P1 escalation (`cashout.sla:<id>:2`) at 200%.",
          keyInvariants: [
            "Processing a cash-out atomically updates status, posts the balanced Merchant Wallet → Treasury journal entry, queues the merchant email, and logs an immutable audit event.",
            "Rejecting a cash-out immediately restores the merchant's available withdrawal balance and records the written rejection reason.",
            "Cash-out SLA timers count ONLY Libyan Sunday–Thursday business hours (`Africa/Tripoli`), excluding Friday and Saturday.",
            "A frozen wallet or a wallet with a blocking AML hold cannot complete cash-out processing.",
          ],
          guideRefs: ["b08-07", "b08-13"],
          academyRefs: ["m6", "l-m6-6", "lab-cashout-adjustments"],
          watchOutFor: [
            "Because cash-out processing executes immediately once confirmed, always double-check the snapshotted IBAN and bank transfer reference in the safeguard checklist.",
            "Never add LYD and USD totals together — verify the summary card displays a separate total per currency.",
          ],
        },
        checks: [
          {
            id: "act10-s02-c01",
            kind: "ROUTE",
            label: "Switch across Open, History, and All cash-out tabs and verify per-currency exports",
            detail:
              "Confirm tabs partition pending vs. settled payouts cleanly, summary totals separate currencies, and XLSX exports download cleanly.",
            howTo: [
              "In the Admin Portal, open Finance → Cash-Outs (`{{adminFront}}/cashouts`).",
              "Click through the Open, History, and All tabs and confirm pending items appear under Open while completed/rejected items appear under History.",
              "Check the summary card at the top to confirm LYD and USD totals are shown separately.",
              "Click Export XLSX (list and/or summary) and verify a valid `.xlsx` file downloads without errors.",
            ],
            expectedOutcome:
              "All three tabs filter accurately, currency totals are never blended, and XLSX exports download cleanly.",
          },
          {
            id: "act10-s02-c02",
            kind: "DIALOG",
            label: "Inspect a pending cash-out's Detail Drawer for bank snapshot and AML status",
            detail:
              "Verify the operator sees the live wallet balance, snapshotted bank account details, and freeze/AML clearance before wiring funds.",
            howTo: [
              "On the Open tab, click Al-Noor Tech's pending cash-out row to open the Detail Drawer.",
              "Verify the drawer displays the merchant's live wallet balance, the snapshotted bank IBAN / `payoutAccountHash` captured at request time, and clear AML/freeze status badges.",
            ],
            expectedOutcome:
              "The Detail Drawer shows the exact bank snapshot from request time, current wallet balance, and clear AML/wallet eligibility indicators.",
          },
          {
            id: "act10-s02-c03",
            kind: "UI_BUTTON",
            label: "Process a pending cash-out after completing the payout safeguard checklist",
            detail:
              "Execute a bank payout with a bank transfer reference and verify wallet deduction and merchant notification.",
            howTo: [
              "In the Detail Drawer of your pending cash-out, click Process.",
              "Read and check every box in the Process Cash-Out Safeguard Checklist (`sg-process-cashout`).",
              "Enter a bank transfer reference (for example `JUMH-WIRE-2026-001`) and click Confirm.",
              "Check your environment's mail inbox (`{{maildev}}` or the merchant's email) for the merchant's payout-completed email.",
            ],
            expectedOutcome:
              "`POST /v1/admin/cashouts/:id/process` returns HTTP 200, status becomes `COMPLETED`, the merchant wallet balance decreases by the payout amount, and a payout notice arrives in the merchant's mail inbox (`{{maildev}}`).",
          },
          {
            id: "act10-s02-c04",
            kind: "LINK",
            label: "Open the posted CASHOUT journal entry directly from the Cash-Out drawer",
            detail:
              "Trace the completed payout directly into the double-entry ledger to confirm balanced Merchant Wallet → Treasury lines.",
            howTo: [
              "In the completed cash-out's Detail Drawer, click the linked Journal Entry ID.",
              "Inspect the journal entry detail drawer that opens.",
            ],
            expectedOutcome:
              "The journal entry drawer opens showing balanced `DEBIT MERCHANT_WALLET` and `CREDIT TREASURY` lines matching the exact payout amount to 3 decimal places.",
          },
          {
            id: "act10-s02-c05",
            kind: "UI_BUTTON",
            label: "Reject a second pending cash-out and verify reserved balance is freed",
            detail:
              "Confirm rejecting a withdrawal requires a safeguard checklist and written reason, and immediately restores merchant capacity.",
            howTo: [
              "Select a second pending cash-out on `/cashouts` (create a small `10.000 LYD` test cash-out in the Merchant Portal if needed) and click Reject.",
              "Complete the Reject Cash-Out Safeguard Checklist (`sg-reject-cashout`), enter a clear written reason (for example: 'Bank IBAN mismatch — please verify details'), and submit.",
              "Check the Merchant Portal (`{{merchantFront}}/portal/cashouts`) to confirm the rejected payout's amount is immediately available again.",
            ],
            expectedOutcome:
              "`POST /v1/admin/cashouts/:id/reject` marks the cash-out `REJECTED`, releases the reserved available balance immediately, and writes the rejection reason to the audit log.",
          },
          {
            id: "act10-s02-c06",
            kind: "WORKER",
            label: "Verify Libyan Sunday–Thursday business-hours cash-out SLA escalations",
            detail:
              "Confirm `DeadlineWorker` pauses SLA clocks on Friday/Saturday and fires 75% reminder, 100% P2 case, and 200% P1 escalation.",
            howTo: [
              "From your operator workstation / repo checkout, run the deadline worker tests below to verify Sunday–Thursday Libyan business-hours math and the 75% / 100% / 200% SLA thresholds.",
              "Optionally check Operations → Cases (`{{adminFront}}/cases`) after running Backfill Operator Cases (`cli-seed-case-showcase`) to see seeded `cashout.sla:<id>:{1,2}` cases.",
            ],
            command: "cd backend-rs && cargo test --workspace cashout_deadline",
            expectedOutcome:
              "Tests confirm Friday/Saturday hours do not advance the SLA clock, 75% queues a reminder, 100% opens P2 `cashout.sla:<id>:1`, and 200% escalates to P1 `cashout.sla:<id>:2`.",
          },
          {
            id: "act10-s02-c07",
            kind: "PARITY",
            label: "Verify admin cash-out processing, ledger posting, and SLA alerts on core-rs",
            detail:
              "Confirm process/reject endpoints, audit trail, journal entries, and SLA case keys match the documented contract.",
            howTo: [
              "Check `/audit-logs` in the Admin Portal (`{{adminFront}}/audit-logs`) for the Process and Reject audit events you just created.",
              "Verify each event includes the actor, cash-out ID, bank reference or rejection reason, and zero leaked secrets.",
            ],
            expectedOutcome:
              "Process/reject actions, `CASHOUT` ledger postings, audit records, and SLA escalation keys all match the documented contract on `core-rs`.",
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
          note: "Admin cash-out listing, currency-separated summary and XLSX exports, safeguarded process/reject execution, and Libyan business-hours SLA monitoring run natively on `core-rs`.",
        },
      },
      {
        id: "act10-s03",
        actId: "act-10",
        sceneTitle: "Scene 10.3 · Maker-Checker Adjustments & Refund Inquiry",
        title: "Adjustments, Maker-Checker Refunds & Refund Inquiry Worker",
        narrative:
          "A customer returns a Sadaad order from Al-Noor Tech. You will launch the Adjustments desk prefilled from a transaction link, inspect all 5 adjustment types (Refund, Manual Credit, Manual Debit, Correction, Chargeback), prove that ONLY a different Finance user can approve an adjustment, watch the background execution job book the refund exactly once, and test what happens when an upstream payment rail times out (`UNKNOWN`) during a refund.",
        portal: "admin-front",
        routePath: "/adjustments",
        persona: "Treasury Analyst (Maker) + Finance Director (Independent Checker)",
        requiredAuthorities: ["adjustments.propose", "approvals.approve"],
        estimatedMinutes: 25,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and at least one settled Sadaad/Fake Rails payment exists (find an attempt ID and merchant ID on `{{adminFront}}/transactions`).",
          "Sign in to the Admin Portal at `{{adminFront}}` as a provisioned Finance Maker account in Window A and as an independent Finance Checker account in Window B (private/incognito).",
          "Keep Fake Rails Tester UI open at `{{fakeRailsFront}}` (signed in with your environment's provisioned Fake Rails account) or use Data Lab's Chaos Preset (`fr-chaos-preset`) for the `UNKNOWN` refund inquiry test.",
        ],
        glossary: [
          {
            term: "Ledger Adjustment",
            meaning:
              "A governed financial correction (Refund, Manual Credit, Manual Debit, Correction, or Chargeback) that moves funds via a brand-new journal entry because past entries are immutable.",
          },
          {
            term: "Four-Eyes Finance Approval",
            meaning:
              "Every adjustment requires two different authorized people — and for adjustments, only a user holding the Finance checker role is allowed to approve (Compliance or Security admins are refused).",
          },
          {
            term: "Single Booking Owner",
            meaning:
              "An architectural rule ensuring only one dedicated finalization function posts refund journal entries, so background retries or inquiry polls can never refund a merchant twice.",
          },
          {
            term: "Refund Inquiry Dry-Run",
            meaning:
              "The safe default (`REFUND_INQUIRY_DRY_RUN=true`) when a payment rail returns `UNKNOWN` on a refund: the worker polls the rail for a clear answer, logs the result, and hands off to an operator case rather than auto-posting money blindly.",
          },
          {
            term: "Idempotent Refund Rail",
            meaning:
              "A payment rail whose API guarantees that retrying a refund with the same reference will never credit the customer twice. Non-idempotent rails skip auto-polling and open an operator case immediately.",
          },
        ],
        learning: {
          whyItExists:
            "Manual adjustments and refunds directly alter merchant balances and platform revenue. Enforcing Finance-only four-eyes approval plus single-owner ledger booking prevents both unauthorized wallet manipulation and double-booked refunds when an upstream bank times out.",
          underTheHood:
            "The `/adjustments` desk supports Open, Executed, and All tabs and accepts `?attemptId=&merchantId=` URL query parameters when launched from a transaction row. Proposing any adjustment (Refund, Manual Credit, Manual Debit, Correction, or Chargeback) requires completing the `sg-propose-adjustment` safeguard checklist and returns HTTP 202 with a pending `ADJUSTMENT` approval request. Only an independent Finance checker may approve it. Approval returns HTTP 202 `QUEUED` and schedules an `ADJUSTMENT_EXECUTION` background job: for gateway refunds, one single booking owner posts the `FULL_REFUND` ledger entry. If the upstream rail returns `UNKNOWN`, the inquiry scheduler polls idempotent rails with 60s–1h backoff over 24 hours; under `REFUND_INQUIRY_DRY_RUN=true`, a definitive answer logs an audit event and opens operator case `refund.inquiry:<adjustmentId>` for human sign-off.",
          keyInvariants: [
            "Only a different user with the Finance role may approve an `ADJUSTMENT` request — self-approval and non-Finance roles are blocked server-side.",
            "Executed adjustments are immutable; mistakes are fixed only by creating a new offsetting adjustment.",
            "Refund ledger postings go through a single booking owner so job retries can never double-book a refund.",
            "Under `REFUND_INQUIRY_DRY_RUN=true`, automated refund inquiries never silently move money; they audit the finding and open `refund.inquiry:<adjustmentId>`.",
          ],
          guideRefs: ["b08-08", "b08-13", "b04-05"],
          academyRefs: ["m6", "l-m6-6", "lab-cashout-adjustments"],
          watchOutFor: [
            "Approving an adjustment returns HTTP 202 `QUEUED`, not instant completion — wait for `BackgroundJobWorker` to finish `ADJUSTMENT_EXECUTION` and verify the final status is `EXECUTED`.",
            "Rails without idempotent-refund support never auto-replay; they open a `refund.inquiry:<adjustmentId>` case right away to avoid double-refunding a buyer.",
          ],
        },
        checks: [
          {
            id: "act10-s03-c01",
            kind: "ROUTE",
            label: "Open Adjustments with transaction query prefill and inspect status tabs",
            detail:
              "Confirm navigating from a transaction pre-populates the Propose Adjustment form and all three status tabs load cleanly.",
            howTo: [
              "Open `{{adminFront}}/transactions`, pick a settled payment attempt, and copy its Attempt ID and Merchant ID (or click its Refund/Adjust action link).",
              "Visit `{{adminFront}}/adjustments?attemptId=<ATTEMPT_ID>&merchantId=<MERCHANT_ID>`.",
              "Verify the Propose Adjustment dialog automatically prefills the attempt and merchant fields.",
              "Close the modal briefly and click through the Open, Executed, and All tabs to confirm each tab loads cleanly.",
            ],
            expectedOutcome:
              "Query parameters prefill the adjustment form automatically and the Open, Executed, and All tabs load without errors.",
          },
          {
            id: "act10-s03-c02",
            kind: "DIALOG",
            label: "Inspect all 5 adjustment types and propose a Refund with safeguard confirmation",
            detail:
              "Verify dynamic validation for Refund, Manual Credit, Manual Debit, Correction, and Chargeback, then submit a Refund proposal.",
            howTo: [
              "Click Propose Adjustment on `{{adminFront}}/adjustments`.",
              "Switch the Adjustment Type selector through all 5 options: `REFUND`, `MANUAL_CREDIT`, `MANUAL_DEBIT`, `CORRECTION`, and `CHARGEBACK`, observing how required fields adapt for each type.",
              "Select `REFUND` for your settled payment attempt, enter a clear reason, complete the Propose Adjustment Safeguard Checklist (`sg-propose-adjustment`), and click Submit.",
            ],
            expectedOutcome:
              "`POST /v1/admin/adjustments` validates type-specific fields, enforces the safeguard checklist, and returns HTTP 202 with a pending `ADJUSTMENT` approval request.",
          },
          {
            id: "act10-s03-c03",
            kind: "INVARIANT",
            label: "Prove Finance is the sole allowed checker role for adjustments",
            detail:
              "Verify non-Finance staff (or the original maker) cannot approve an adjustment, while a second Finance checker queues execution.",
            howTo: [
              "First, in Window A (as the Maker), open `{{adminFront}}/approvals` and confirm you cannot self-approve your own adjustment.",
              "If you have a Compliance-only or Security-only test user (or via automated role test), verify attempting `POST /v1/admin/approvals/:id/approve` returns HTTP 403 `DOMAIN_CHECKER_REQUIRED`.",
              "Now switch to Window B signed in as the independent Finance Checker, open `{{adminFront}}/approvals`, review the adjustment diff, and click Approve.",
            ],
            expectedOutcome:
              "Self-approval and non-Finance roles are blocked; the independent Finance checker receives HTTP 202 `QUEUED` and enqueues an `ADJUSTMENT_EXECUTION` background job.",
          },
          {
            id: "act10-s03-c04",
            kind: "WORKER",
            label: "Verify background adjustment execution books the refund exactly once",
            detail:
              "Track the queued `ADJUSTMENT_EXECUTION` job to completion and confirm a single balanced `FULL_REFUND` journal entry is posted.",
            howTo: [
              "Open System → Jobs & Outbox (`{{adminFront}}/system/jobs-outbox`) and watch the `ADJUSTMENT_EXECUTION` job complete.",
              "Return to `{{adminFront}}/adjustments` (Executed tab) and confirm your refund transitioned `PENDING → EXECUTING → EXECUTED`.",
              "Open `{{adminFront}}/finance/journal-entries` and verify exactly one balanced `FULL_REFUND` entry exists for that adjustment.",
            ],
            expectedOutcome:
              "The refund completes as `EXECUTED` with one balanced `FULL_REFUND` journal entry; re-running the job is idempotent and cannot double-book.",
          },
          {
            id: "act10-s03-c05",
            kind: "WORKER",
            label: "Verify Refund Inquiry dry-run handling when an upstream rail returns UNKNOWN",
            detail:
              "Trigger a simulated `UNKNOWN` refund response in Fake Rails and confirm the inquiry worker polls safely without silently moving money.",
            howTo: [
              "In UAT Studio's Data Lab (or Fake Rails at `{{fakeRailsFront}}`), apply the `unknown-drift` or `timeout` chaos preset (`fr-chaos-preset`) to your test rail.",
              "Propose and approve a second test refund against a settled payment on that rail (or run the refund inquiry test command below from your operator workstation / repo checkout).",
              "Observe the adjustment stays `EXECUTING`, `BackgroundJobWorker` schedules `REFUND_INQUIRY` retries with backoff, and once the rail gives a definitive answer (after resetting chaos to `healthy`), `REFUND_INQUIRY_DRY_RUN=true` audits the result and opens operator case `refund.inquiry:<adjustmentId>` on `{{adminFront}}/cases`.",
              "Remember to reset Fake Rails chaos back to `healthy` when finished.",
            ],
            command: "cd backend-rs && cargo test --workspace refund_inquiry",
            expectedOutcome:
              "Under `REFUND_INQUIRY_DRY_RUN=true`, the worker never auto-books a reconciled refund; it logs `REFUND_INQUIRY_DRY_RUN` and hands off to operator case `refund.inquiry:<adjustmentId>`.",
          },
          {
            id: "act10-s03-c06",
            kind: "PARITY",
            label: "Confirm adjustment approval execution and refund inquiry contract on core-rs",
            detail:
              "Verify Finance checker enforcement, asynchronous 202 queueing, and refund ledger entries conform end-to-end.",
            howTo: [
              "From your operator workstation / repo checkout, run the backend adjustment governance test command below.",
              "Inspect the test output to confirm Finance checker enforcement, asynchronous 202 queueing, idempotent job execution, and single-owner refund booking all pass.",
            ],
            command: "cd backend-rs && cargo test --workspace adjustment",
            expectedOutcome:
              "All adjustment governance, job execution, and refund inquiry tests pass cleanly on `core-rs`.",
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
          note: "Adjustment proposals, Finance-only four-eyes approval dispatch, asynchronous `ADJUSTMENT_EXECUTION`, single-owner refund booking, and `REFUND_INQUIRY` dry-run handling all execute natively on `core-rs`.",
        },
      },
      {
        id: "act10-s04",
        actId: "act-10",
        sceneTitle: "Scene 10.4 · Chargebacks, Encrypted Evidence & Dispute Deadlines",
        title: "Disputes & Chargebacks — Merchant & Admin Encrypted Vault Evidence",
        narrative:
          "A cardholder disputes a 1,250.000 LYD purchase at Al-Noor Tech. The dispute immediately sets aside funds in the Chargeback Reserve GL account. You will open a dispute, sign in as the merchant to upload signed delivery proof into the encrypted object-storage vault, prove antivirus quarantine blocks downloads until a file is scanned clean (`ACTIVE`), review and submit the evidence in the Admin Portal, and verify automated T-72h/24h reminders and auto-expiry deadlines.",
        portal: "admin-front",
        routePath: "/disputes",
        persona: "Merchant Admin (MERCHANT_ADMIN) + Finance/Ops Dispute Handler (FINANCE)",
        requiredAuthorities: ["dispute:read", "payments.read"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings, including the object storage service (`{{objectStorage}}`).",
          "Sign in to the Admin Portal (`{{adminFront}}`) using a provisioned Finance/Operations admin account in Window A and the Merchant Portal (`{{merchantFront}}`) using a provisioned Merchant Admin account in Window B.",
          "Create a tiny test PDF or PNG file on your machine (for example `printf '%%PDF-1.4\n%% UAT delivery receipt\n' > /tmp/uat-receipt.pdf`) to upload as dispute evidence.",
        ],
        glossary: [
          {
            term: "Chargeback Dispute",
            meaning:
              "A formal challenge filed by a cardholder through their bank claiming a payment was unauthorized or goods were not delivered; merchants have a strict deadline to submit proof.",
          },
          {
            term: "Chargeback Reserve",
            meaning:
              "A dedicated General Ledger escrow account where disputed funds are held immediately upon dispute intake so the merchant cannot withdraw the disputed money before the bank rules.",
          },
          {
            term: "Encrypted Evidence Vault",
            meaning:
              "Shared object storage that encrypts every uploaded document with a unique per-file data key wrapped by a master key-encryption key, protected by retention locks.",
          },
          {
            term: "Antivirus Quarantine Gate",
            meaning:
              "A security rule that blocks downloading any uploaded file while its antivirus status is `PENDING` or `QUARANTINED`; only clean `ACTIVE` files can be downloaded.",
          },
          {
            term: "Representment",
            meaning:
              "The formal evidence package (invoice, delivery receipt, customer communication) submitted back to the card network to contest a chargeback.",
          },
        ],
        learning: {
          whyItExists:
            "Chargebacks carry strict card-network deadlines and sensitive customer documents (invoices, IDs, delivery receipts). Encrypting attachments in the plane-scoped vault with mandatory antivirus gating stops malware from reaching staff or banks, while automatic Chargeback Reserve postings protect the gateway if a merchant drains their wallet mid-dispute.",
          underTheHood:
            "Disputes arrive either automatically via a `DISPUTE_INTAKE` background job (triggered by a webhook or a `CHARGEBACK` row in a partner statement, deduplicated by gateway + external reference) or manually via `POST /v1/admin/disputes`. Intake sets an `evidence_due_at` deadline and books `CHARGEBACK_RESERVE` entries. Merchants reply on `/portal/disputes` and upload attachments encrypted at rest in plane-scoped object storage with a storage retention lock; files cannot be downloaded until antivirus scanning marks them `ACTIVE`. On `/disputes`, admin staff inspect clean evidence, click Submit Evidence, and later record the ruling (`CHARGEBACK_WON` / `CHARGEBACK_RESERVE_AND_LOST`). `DeadlineWorker` sends T-72h and T-24h reminders, automatically expires unanswered disputes past `evidence_due_at` to `EXPIRED` (emitting a `dispute.closed` outbox event), and monitors the 30-day card-network ruling SLA.",
          keyInvariants: [
            "Dispute attachments are encrypted at rest and CANNOT be downloaded while antivirus status is `PENDING` or `QUARANTINED` — only `ACTIVE` files stream.",
            "Dispute intake immediately reserves disputed funds in `CHARGEBACK_RESERVE`.",
            "Unanswered disputes past `evidence_due_at` automatically transition to `EXPIRED` and emit `dispute.closed` on the outbox.",
            "Retention and deletion honor object-storage legal/retention locks and remove child `dispute_attachments` cleanly before expired parent disputes.",
          ],
          guideRefs: ["b08-09", "b08-08", "b12-12"],
          academyRefs: ["m6", "l-m6-7"],
          watchOutFor: [
            "If ClamAV is running in your environment, you can also test uploading the standard harmless EICAR antivirus test string to see quarantine blocking in action.",
            "Verify that in the Merchant Portal (`/portal/disputes`), Al-Noor Tech sees ONLY its own disputes (strict tenant isolation).",
          ],
        },
        checks: [
          {
            id: "act10-s04-c01",
            kind: "API",
            label: "Open disputes via automated intake and manual admin creation",
            detail:
              "Confirm disputes deduplicate on gateway + external reference, set an evidence deadline, and reserve funds in Chargeback Reserve.",
            howTo: [
              "In the Admin Portal (`{{adminFront}}/disputes`), click New Dispute (or trigger a chargeback via statement/webhook intake).",
              "Select a settled payment attempt belonging to your demo merchant, enter an external dispute reference (for example `CB-UAT-001`), set an evidence due date 5 days from today, and submit.",
              "Try submitting the exact same gateway + external reference a second time to verify deduplication prevents duplicate disputes.",
              "Check `/finance/journal-entries` to confirm `CHARGEBACK_RESERVE` postings or drafts were created.",
            ],
            expectedOutcome:
              "The dispute is created with `evidence_due_at` set, duplicate intake for the same `(gateway, externalRef)` is ignored/deduplicated, and `CHARGEBACK_RESERVE` ledger entries appear.",
          },
          {
            id: "act10-s04-c02",
            kind: "ROUTE",
            label: "Respond as the merchant and upload an encrypted evidence file on /portal/disputes",
            detail:
              "Submit a merchant representment note and attach a PDF receipt stored encrypted in the plane-scoped object vault.",
            howTo: [
              "Switch to Window B signed in to the Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant Admin account and open Disputes (`{{merchantFront}}/portal/disputes`).",
              "Confirm ONLY your merchant's disputes are visible, then open the dispute you created in the previous check.",
              "Enter a representment explanation (for example: 'Signed delivery receipt from Tripoli courier attached') and upload `/tmp/uat-receipt.pdf`.",
            ],
            command:
              "printf '%%PDF-1.4\n%% UAT delivery receipt for Al-Noor Tech\n' > /tmp/uat-receipt.pdf",
            expectedOutcome:
              "`POST /v1/merchant/disputes/:id/attachments` stores the file encrypted in plane-scoped object storage with a retention lock and displays its antivirus scan status.",
          },
          {
            id: "act10-s04-c03",
            kind: "INVARIANT",
            label: "Verify antivirus quarantine blocks unscanned/infected downloads until ACTIVE",
            detail:
              "Confirm unscanned or quarantined files are refused, clean `ACTIVE` files download decrypted, and draft attachments can be deleted.",
            howTo: [
              "Confirm via the UI (or via the automated storage tests below from your operator workstation / repo checkout) that downloading an attachment in `PENDING` or `QUARANTINED` state is refused with HTTP 403/409.",
              "Wait for the clean receipt PDF to reach `ACTIVE` status, then click Download and verify the file opens cleanly with identical contents.",
              "Upload a second draft test file and click Delete to confirm an unsubmitted draft attachment detaches cleanly.",
            ],
            command: "cd backend-rs && cargo test --workspace dispute_attachment",
            expectedOutcome:
              "Quarantined or pending files cannot be downloaded; `ACTIVE` files stream decrypted with verified integrity; draft deletions succeed cleanly.",
          },
          {
            id: "act10-s04-c04",
            kind: "DIALOG",
            label: "Inspect evidence in the Admin Disputes drawer, submit representment & trace reserve",
            detail:
              "Download the merchant's clean evidence in the Admin Portal, submit it to the scheme, and check the Chargeback Reserve ledger entry.",
            howTo: [
              "Switch back to Window A (Admin Portal at `{{adminFront}}/disputes`) and click the dispute to open its Detail Drawer.",
              "Download the merchant's `ACTIVE` receipt PDF to confirm staff can view the decrypted file.",
              "Click Submit Evidence and confirm the dispute status advances to `EVIDENCE_SUBMITTED`.",
              "Inspect the linked Chargeback Reserve journal entry to verify debits and credits balance to the dirham.",
            ],
            expectedOutcome:
              "Dispute status transitions to `EVIDENCE_SUBMITTED`, an audit log entry records the submission, and `CHARGEBACK_RESERVE` ledger entries balance cleanly.",
          },
          {
            id: "act10-s04-c05",
            kind: "WORKER",
            label: "Verify dispute deadline reminders (T-72h/24h), auto-expiry & 30-day ruling SLA",
            detail:
              "Confirm `DeadlineWorker` sends timely reminders, auto-expires missed evidence deadlines with a `dispute.closed` event, and monitors the 30-day ruling SLA.",
            howTo: [
              "From your operator workstation / repo checkout, run the dispute deadline worker tests below to verify T-72h and T-24h reminders, automatic transition to `EXPIRED` when `evidence_due_at` passes, `dispute.closed` outbox emission, and 30-day ruling SLA alerts.",
              "Optionally check `/system/jobs-outbox` for `dispute.closed` outbox records if a lapsed dispute exists.",
            ],
            command: "cd backend-rs && cargo test --workspace dispute_deadline",
            expectedOutcome:
              "Reminders fire at T-72h and T-24h, unanswered overdue disputes auto-expire to `EXPIRED` with a `dispute.closed` outbox event, and overdue rulings trigger the 30-day SLA alert.",
          },
          {
            id: "act10-s04-c06",
            kind: "PARITY",
            label: "Confirm end-to-end dispute intake, encrypted vault storage & deadlines on core-rs",
            detail:
              "Verify encrypted vault locks, antivirus gating, Chargeback Reserve postings, and deadline transitions all pass cleanly.",
            howTo: [
              "From your operator workstation / repo checkout, run the full dispute test suite command below.",
              "Verify every intake, encrypted vault attachment, antivirus quarantine, Chargeback Reserve, and deadline test reports `ok`.",
            ],
            command: "cd backend-rs && cargo test --workspace dispute",
            expectedOutcome:
              "All dispute lifecycle, encrypted vault attachment, antivirus quarantine, and deadline tests pass on `core-rs`.",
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
          note: "Dispute intake, encrypted shared object-storage attachments with antivirus quarantine gating, Chargeback Reserve postings, and dispute deadline tracking run natively on `core-rs`.",
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 11 — Four-Eyes Governance
  // ===========================================================================
  {
    id: "act-11",
    number: 11,
    title: "Four-Eyes Governance",
    subtitle: "Approvals Queue, Full Governance Matrix, Emergency Asymmetry & Hash-Chained Audit",
    chapterTag: "CHAPTER 11 · GOVERNANCE & IMMUTABLE AUDIT",
    storyPrologue:
      "Inspectors from the Central Bank of Libya arrive to audit the payment gateway's internal controls. They demand hard proof of four security promises: no single employee (not even a super-admin or system automation account) can approve their own sensitive change, every approval subject executes natively rather than silently stubbing success, emergency brakes automatically lift if nobody ratifies them within 48 hours, and the dedicated hash-chained audit database catches even a single tampered byte.",
    storyEpilogue:
      "All three independent maker ≠ checker defenses (UI, API, and PostgreSQL constraint) hold firm, every approval subject executes cleanly on `core-rs`, an emergency suspension demonstrates both extension and automatic +48h lift, and the dedicated SHA-256 hash-chained audit log with daily Vault-signed anchors passes forensic verification without ever purging financial, AML, or KYB history.",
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
        title: "Approvals Queue, Diff Review & Three-Layer Maker ≠ Checker Proof",
        narrative:
          "With Central Bank auditors watching over your shoulder, you will explore the Approvals queue across its 9 filters and 27 subject types, inspect a human-readable before/after diff, and prove that self-approval is blocked at three separate layers — the browser UI, the backend API, and PostgreSQL itself — before completing an independent approval, a rejection, and a Bulk Reject.",
        portal: "admin-front",
        routePath: "/approvals",
        persona: "Security Admin (Maker) + Compliance Officer (Independent Checker)",
        requiredAuthorities: ["approvals.approve", "approvals.reject"],
        estimatedMinutes: 25,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that the deployed Admin Portal (`{{adminFront}}`) and Admin API (`{{adminApi}}`) are reachable.",
          "Open two separate browser windows (normal + private/incognito) to `{{adminFront}}`: sign in as a provisioned Maker admin account in Window A and as an independent Checker admin account in Window B.",
          "Have at least 3–4 pending approval requests in the queue (create them via pricing/velocity edits in Act 9 or seed synthetic/showcase data from Data Lab).",
          "Have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) with `sudo` privileges for the Layer-3 PostgreSQL database constraint proof.",
        ],
        glossary: [
          {
            term: "Maker-Checker (Four-Eyes Governance)",
            meaning:
              "Requiring two distinct staff members for sensitive changes: the Maker proposes the edit and a different Checker approves or rejects it.",
          },
          {
            term: "RFC-6902 JSON Patch Diff",
            meaning:
              "A standardized list of exact field additions, replacements, and removals rendered as a clear side-by-side before/after comparison so reviewers see exactly what will change.",
          },
          {
            term: "Domain Checker Role",
            meaning:
              "A server-side rule limiting who may approve each kind of request — for example, only Finance checkers can approve ledger adjustments, and only MLRO/Compliance can approve AML changes.",
          },
          {
            term: "System Automation Account",
            meaning:
              "The internal system actor (`system-drafter@payment-gateway.internal`) allowed to draft automated proposals (such as chargeback drafts) but strictly forbidden from ever approving anything.",
          },
          {
            term: "Optimistic Concurrency (base_version)",
            meaning:
              "A version check on the target record so if someone else modified the record while an approval was waiting, execution refuses cleanly instead of overwriting newer data.",
          },
        ],
        learning: {
          whyItExists:
            "Hiding an Approve button in the browser is never real security — anyone can replay an HTTP request with curl. True institutional governance enforces maker ≠ checker simultaneously in the UI, the API handler, and PostgreSQL itself, while verifying that the reviewer holds the right domain role.",
          underTheHood:
            "The `/approvals` screen offers Pending, History, and All tabs, summary counters (total pending, expiring soon, emergency due, oldest age), 9 filter controls across 27 subject types, and Bulk Reject (`POST /v1/admin/approvals/bulk-reject`). Clicking a row opens the Review Drawer showing a humanized before/after JSON Patch diff, maker rationale, and eligibility flags (`canCheck`, `canApprove`, `checkBlockedReason`). Approve and Reject require safeguard checklists (`sg-approve-request`, `sg-reject-request`). Server-side, self-approval returns `409 APPROVAL_MAKER_EQUALS_CHECKER`, the system automation actor receives `403 AUTOMATION_CANNOT_ACT_AS_CHECKER`, wrong roles receive `403 DOMAIN_CHECKER_REQUIRED`, and PostgreSQL CHECK/trigger guards reject `checker_user_id = maker_user_id` even on raw SQL.",
          keyInvariants: [
            "Maker ≠ Checker is enforced at 3 independent layers: UI (disabled button + reason), API (`409 APPROVAL_MAKER_EQUALS_CHECKER`), and PostgreSQL constraint/trigger.",
            "System automation can draft proposals but can NEVER approve them (`403 AUTOMATION_CANNOT_ACT_AS_CHECKER`).",
            "Domain-restricted subjects reject unauthorized checker roles with `403 DOMAIN_CHECKER_REQUIRED`.",
            "Stale `base_version` conflicts abort cleanly rather than silently clobbering concurrent edits.",
          ],
          guideRefs: ["b04-01", "b04-03", "b04-05", "b04-06"],
          academyRefs: ["m3", "l-m3-1", "l-m3-2", "l-m3-3", "lab-approval-desk"],
          watchOutFor: [
            "Bulk Reject requires a written justification and confirmation — never bulk-reject an Emergency Ratification request without reviewing the underlying suspension.",
            "Standard pending requests expire after 7 days (3 days for join requests, AML, operator cases, adjustments, and regulatory subjects) and become final `EXPIRED`.",
          ],
        },
        checks: [
          {
            id: "act11-s01-c01",
            kind: "ROUTE",
            label: "Navigate the Approvals tabs, summary badges, and all 9 filters across 27 subject types",
            detail:
              "Confirm the queue summary counters and every filter (domain, subject type, state, maker, checker, search, date range, emergency/expiring) work cleanly.",
            howTo: [
              "In Window A (`{{adminFront}}/approvals`), inspect the top summary counters (Total Pending, Expiring Soon, Emergency Due, Oldest Age).",
              "Switch across the Pending, History, and All tabs.",
              "Open the Subject Type dropdown and confirm all 27 governance subject types are selectable, then test combining domain, state, search, and date filters.",
            ],
            expectedOutcome:
              "`GET /v1/admin/approvals` and `/summary` return HTTP 200 with accurate counts and filter cleanly across all 27 subject types.",
          },
          {
            id: "act11-s01-c02",
            kind: "DIALOG",
            label: "Review a humanized before/after diff inside the Approval Review Drawer",
            detail:
              "Inspect a pending proposal's RFC-6902 diff, maker rationale, and target context without exposing secret fields.",
            howTo: [
              "Click any pending merchant, wallet, or pricing approval row to open the Review Drawer.",
              "Inspect the human-readable before/after diff viewer showing changed fields, the maker's written rationale, `base_version` metadata, and target context.",
              "Confirm that no raw passwords, API secrets, or encryption keys appear anywhere in the diff.",
            ],
            expectedOutcome:
              "The diff viewer renders clear before/after field changes and context with zero leaked secrets.",
          },
          {
            id: "act11-s01-c03",
            kind: "INVARIANT",
            label: "Prove Layer 1 (UI) and Layer 2 (API) both block self-approval",
            detail:
              "Verify the Maker's Approve button is disabled in the UI AND bypassing the UI with a direct API call fails with HTTP 409.",
            howTo: [
              "In Window A (signed in as the Maker admin account), open an approval request that YOU created and confirm the Approve button is disabled with a clear explanation.",
              "Copy that approval's ID and run the curl command below using the Maker's session cookie/bearer token to bypass the UI completely.",
            ],
            command:
              "curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/approve\" -H \"Authorization: Bearer $MAKER_TOKEN\" -H \"x-pg-csrf: 1\" -H \"Content-Type: application/json\" -d '{\"note\":\"self-approve-test\"}'",
            expectedOutcome:
              "Layer 1 disables the Approve button in the UI; Layer 2 rejects the direct API call with HTTP 409 `APPROVAL_MAKER_EQUALS_CHECKER`.",
          },
          {
            id: "act11-s01-c04",
            kind: "INVARIANT",
            label: "Prove Layer 3 (PostgreSQL constraint) blocks self-approval directly in the database",
            detail:
              "Attempt a rolled-back SQL UPDATE setting `checker_user_id = maker_user_id` to prove even direct database access cannot self-approve.",
            howTo: [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the safe rolled-back `psql` block below. It auto-discovers `DATABASE_URL` (and TLS credentials if configured) from the running `pg-core-back*` systemd unit.",
              "Verify PostgreSQL rejects the `UPDATE` with a CHECK constraint or trigger error.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; UPDATE approval_requests SET checker_user_id = maker_user_id, state = 'APPROVED' WHERE id = (SELECT id FROM approval_requests WHERE maker_user_id IS NOT NULL LIMIT 1); ROLLBACK;\"",
            expectedOutcome:
              "PostgreSQL aborts the `UPDATE` via its constraint/trigger; self-approval is impossible even outside the application layer.",
          },
          {
            id: "act11-s01-c05",
            kind: "INVARIANT",
            label: "Verify Domain Checker Roles and the System Automation checker ban",
            detail:
              "Confirm unauthorized roles get `403 DOMAIN_CHECKER_REQUIRED` and the system automation actor can never approve requests.",
            howTo: [
              "From your operator workstation / repo checkout, run the governance authorization test suite command below to verify both `DOMAIN_CHECKER_REQUIRED` (ineligible role rejected) and `AUTOMATION_CANNOT_ACT_AS_CHECKER` (system drafter blocked from approving).",
              "Check the output to confirm both negative assertions pass.",
            ],
            command: "cd backend-rs && cargo test --workspace maker_checker",
            expectedOutcome:
              "Wrong-domain roles receive HTTP 403 `DOMAIN_CHECKER_REQUIRED` listing allowed roles, and the system automation actor receives HTTP 403 `AUTOMATION_CANNOT_ACT_AS_CHECKER`.",
          },
          {
            id: "act11-s01-c06",
            kind: "UI_BUTTON",
            label: "Approve, Reject, and Bulk Reject pending requests as an independent Checker",
            detail:
              "Complete the safeguard checklists to approve one item, reject another, and bulk-reject multiple stale test requests.",
            howTo: [
              "Switch to Window B signed in as the independent Checker admin account and open `{{adminFront}}/approvals`.",
              "Open one eligible pending request, click Approve, complete the Approve Safeguard Checklist (`sg-approve-request`), and confirm.",
              "Open a second pending request, click Reject, complete the Reject Safeguard Checklist (`sg-reject-request`), type a written reason, and confirm.",
              "Select two or more remaining test pending requests using row checkboxes, click Bulk Reject, enter a shared reason, and confirm.",
            ],
            expectedOutcome:
              "The approved request transitions to `EXECUTED` (or `202 QUEUED` for adjustments), the rejected item saves its reason, and Bulk Reject cleanly rejects every selected eligible row.",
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
          note: "Queue listing, summary counters, bulk reject, three-layer maker ≠ checker enforcement, system-automation ban, and domain checker roles run natively on `core-rs`.",
        },
      },
      {
        id: "act11-s02",
        actId: "act-11",
        sceneTitle: "Scene 11.2 · Complete Governance Execution Matrix",
        title: "Governance Execution Verification Across All Approval Subjects",
        narrative:
          "Before signing off for production, Security Admin Karim verifies every single approval subject family in the governance engine — commerce, finance, compliance, storage, gateway, and platform evolution. You will run the automated governance verification suites and CLI gates to prove every subject executes real atomic database changes and that unknown subjects fail closed with HTTP 409 instead of pretending they succeeded.",
        portal: "cli-backend",
        routePath: "/approvals",
        persona: "Security Admin (SECURITY_ADMIN) + Release Verification Engineer",
        requiredAuthorities: ["approvals.approve", "security:read"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) to run deployed `core-rs` CLI verification gates.",
          "Have an operator workstation / repo checkout with PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}` or local test DB) and Redis (`{{redisHost}}:{{redisPort}}` or local test Redis) available to run the Rust governance executor test suites.",
          "Have provisioned Maker and Checker Admin credentials ready if running optional manual HTTP approval checks against `{{adminApi}}`.",
        ],
        glossary: [
          {
            term: "Approval Subject Type",
            meaning:
              "The exact kind of platform entity being governed by an approval request — such as Merchant, Wallet, Adjustment, AML Rule, Legal Hold, Gateway Version, or Feature Flag.",
          },
          {
            term: "Fail-Closed Dispatcher",
            meaning:
              "A safety rule where any unrecognized or unsupported approval subject type returns HTTP 409 (`NO_EXECUTABLE_SUBJECT`) and leaves the approval untouched instead of marking it done.",
          },
          {
            term: "Native Governance Executor",
            meaning:
              "The backend execution module that validates maker ≠ checker, checks role eligibility, applies the real entity change inside a transaction, and writes an immutable audit row.",
          },
          {
            term: "Route Inventory Gate",
            meaning:
              "A CLI check (`core-rs routes check`) that verifies every mounted HTTP endpoint is listed in the route-policy manifest with explicit auth and authority rules.",
          },
          {
            term: "Golden Vector Check",
            meaning:
              "A SHA-256 verification across frozen cryptographic, decimal-money, and framing test fixtures to confirm zero unintended changes to security-critical math.",
          },
        ],
        learning: {
          whyItExists:
            "The worst possible governance bug is a stubbed handler that marks an approval `EXECUTED` without actually applying the underlying database change. Testing every subject family and proving unknown subjects fail closed guarantees that every approved decision truly takes effect.",
          underTheHood:
            "When `POST /v1/admin/approvals/:id/approve` runs, the governance dispatcher routes each subject to its dedicated transactional handler across six modules: commerce (Merchant, Wallet, Application, POS Terminal, User, Join Request, Beneficial Owner, Commission Profile, Velocity Rule), finance/ops (Adjustment, AML Case, Operator Case, GL Shard Repair, Route Health Override), compliance (AML Rule, Reporting Rule, Schema Binding, Regulatory Report, Regulatory Schema, Filing Adapter), storage (Storage Legal Hold), gateway (Gateway Version), and platform evolution (Worker Control, Feature Flag, Config Override, Platform Setting, Cash-Out Request). Any unknown subject returns HTTP 409 `NO_EXECUTABLE_SUBJECT`.",
          keyInvariants: [
            "Every supported approval subject executes atomically with matching entity mutations, audit rows, and HTTP responses.",
            "Maker ≠ checker, the system-automation ban, and domain checker roles run BEFORE any subject handler executes.",
            "Unknown non-executable subjects fail closed with HTTP 409 `NO_EXECUTABLE_SUBJECT` and never mutate state.",
          ],
          guideRefs: ["b04-03", "b04-05"],
          academyRefs: ["m3", "l-m3-4"],
          watchOutFor: [
            "Every approval subject executes natively in `core-rs`; there are no deferred 501 approval handlers left.",
            "If PostgreSQL is unreachable, DB-backed tests may report skipped — verify PostgreSQL 18 is running so the tests actually execute.",
          ],
        },
        checks: [
          {
            id: "act11-s02-c01",
            kind: "PARITY",
            label: "Verify all 9 commerce approval subjects execute cleanly",
            detail:
              "Confirm Merchant, Wallet, Application, POS Terminal, User, Join Request, Beneficial Owner, Commission Profile, and Velocity Rule approvals apply real changes.",
            howTo: [
              "From your operator workstation / repo checkout, run the commerce governance test suite command below.",
              "Verify all 9 commerce subject handlers pass with entity updates and audit entries recorded.",
            ],
            command: "cd backend-rs && cargo test -p pg-gov-exec commerce",
            expectedOutcome:
              "All 9 commerce approval subjects execute cleanly with matching state changes and audit events.",
          },
          {
            id: "act11-s02-c02",
            kind: "PARITY",
            label: "Verify all 5 finance & operations approval subjects execute cleanly",
            detail:
              "Confirm Adjustment, AML Case, Operator Case, GL Shard Repair, and Route Health Override handlers execute atomically.",
            howTo: [
              "From your operator workstation / repo checkout, run the finance governance test suite command below.",
              "Confirm ledger postings, background job queueing, and idempotent re-execution checks all pass.",
            ],
            command: "cd backend-rs && cargo test -p pg-gov-exec finance",
            expectedOutcome:
              "All 5 finance and operations subjects execute as documented with balanced ledger postings and clean job enqueueing.",
          },
          {
            id: "act11-s02-c03",
            kind: "PARITY",
            label: "Verify all 6 compliance & regulatory approval subjects execute cleanly",
            detail:
              "Confirm Regulatory Report, Filing Adapter, Rule-Schema Binding, Reporting Rule, Regulatory Schema, and AML Rule approvals run natively.",
            howTo: [
              "From your operator workstation / repo checkout, run the compliance governance test suite command below.",
              "Verify every compliance subject transitions status cleanly and writes its audit trail.",
            ],
            command: "cd backend-rs && cargo test -p pg-gov-exec compliance",
            expectedOutcome:
              "All 6 compliance subjects execute natively with the documented state transitions and audit entries.",
          },
          {
            id: "act11-s02-c04",
            kind: "PARITY",
            label: "Verify storage, gateway, and platform evolution approval subjects",
            detail:
              "Confirm Storage Legal Hold, Gateway Version, Worker Control, Feature Flag, Config Override, Platform Setting, and Cash-Out Request execute atomically.",
            howTo: [
              "From your operator workstation / repo checkout, run the full governance executor test suite command below to cover storage, gateway, and evolution subjects.",
              "Confirm zero test failures and zero partial state mutations.",
            ],
            command: "cd backend-rs && cargo test -p pg-gov-exec",
            expectedOutcome:
              "Storage, gateway, and platform evolution approval handlers execute atomically with full test pass.",
          },
          {
            id: "act11-s02-c05",
            kind: "INVARIANT",
            label: "Prove unknown approval subjects fail closed with HTTP 409",
            detail:
              "Confirm an unrecognized subject type returns `409 NO_EXECUTABLE_SUBJECT` and leaves the approval untouched.",
            howTo: [
              "From your operator workstation / repo checkout, run the unknown-subject fail-closed test command below.",
              "Verify the dispatcher returns `409 NO_EXECUTABLE_SUBJECT`, leaves the approval in `PENDING_REVIEW`, and modifies zero target tables.",
            ],
            command:
              "cd backend-rs && cargo test -p pg-gov-exec no_executable_subject",
            expectedOutcome:
              "`core-rs` returns HTTP 409 `NO_EXECUTABLE_SUBJECT`, preserves `PENDING_REVIEW`, and applies zero partial mutations.",
          },
          {
            id: "act11-s02-c06",
            kind: "API",
            label: "Run CLI route-policy, golden-vector, and live-shadow smoke gates",
            detail:
              "Execute the three release verification commands to confirm routes, cryptographic golden fixtures, and live edge-to-core mTLS paths all pass.",
            howTo: [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the deployed `core-rs` binary's `routes check` command below to verify zero undocumented route drift.",
              "From your operator workstation / repo checkout (or using Data Lab's `cli-verify-golden` and `cli-live-shadow-smoke` actions), verify `MANIFEST.sha256` golden checksums and run the live smoke checks against your deployed endpoints.",
            ],
            command:
              "# 1. On the deployed server (ssh <user>@{{serverHost}}):\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nsudo \"$CORE_BIN\" routes check\n\n# 2. From your operator workstation / repo checkout:\ncd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256",
            expectedOutcome:
              "All three verification gates exit 0 with zero undocumented route drift, 100% matching golden checksums, and green live smoke checks.",
          },
        ],
        apis: ["POST /v1/admin/approvals/:id/approve"],
        workers: [],
        transcripts: [],
        safeguardCards: ["sg-approve-request"],
        dataActionIds: [
          "cli-live-shadow-smoke",
          "cli-verify-route-inventory",
          "cli-verify-golden",
          "cli-seed-synthetic-compact",
        ],
        rustParity: {
          status: "EXACT",
          note: "Every approval subject family (commerce, finance, compliance, storage, gateway, and evolution) dispatches to a native governance handler on `core-rs`; unknown subjects fail closed with `409 NO_EXECUTABLE_SUBJECT`.",
        },
      },
      {
        id: "act11-s03",
        actId: "act-11",
        sceneTitle: "Scene 11.3 · Emergency Asymmetry & +48h Auto-Lift",
        title: "Emergency Asymmetry, Ratification Extension & Auto-Lift Safeguard",
        narrative:
          "Fraud monitoring spots suspicious burst traffic against a sandbox merchant at 2:00 AM. Operations pulls the emergency brake: suspending the merchant immediately while automatically opening a mandatory 48-hour Emergency Ratification approval. You will trigger an emergency suspension, verify that only an independent Compliance/MLRO user can extend the deadline by 1–7 days, and verify the automated +48h auto-lift safeguard that restores the merchant if nobody ratifies the emergency action.",
        portal: "admin-front",
        routePath: "/approvals",
        persona: "Senior Operations Lead (OPERATOR) + Independent Compliance/MLRO",
        requiredAuthorities: ["merchants.read", "approvals.approve", "approvals.reject"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and seed a disposable sandbox merchant (`sbx-seed-demo` in Data Lab) so you can safely suspend and restore it.",
          "Open Window A to `{{adminFront}}` signed in as a provisioned Operations/Maker admin account and Window B (private/incognito) signed in as an independent Compliance/MLRO Checker account.",
          "Open your environment's mail inbox (`{{maildev}}` in non-production environments) so you can verify merchant suspension and auto-lift emails.",
        ],
        glossary: [
          {
            term: "Emergency Asymmetry",
            meaning:
              "A design rule where defensive tightening (like suspending a compromised merchant at 2:00 AM) takes effect immediately, while loosening or ratifying it permanently always requires a second independent reviewer.",
          },
          {
            term: "Emergency Ratification Window",
            meaning:
              "The mandatory 48-hour deadline created alongside every emergency suspension during which a second admin must either ratify or lift the action.",
          },
          {
            term: "Ratification Extension",
            meaning:
              "A 1-to-7-day deadline extension that ONLY an independent Compliance or MLRO user (never the original emergency actor) can grant when an investigation needs more time.",
          },
          {
            term: "+48h Auto-Lift Safeguard",
            meaning:
              "An automatic safety net: if an emergency suspension goes unratified for 48 hours past its breach deadline, `DeadlineWorker` lifts the suspension automatically so a merchant is never trapped indefinitely.",
          },
          {
            term: "Escalation Case",
            meaning:
              "A P1 operator case (`emergency.unratified:<id>`) opened when a ratification deadline is missed, escalating again 4 hours later if still unhandled.",
          },
        ],
        learning: {
          whyItExists:
            "Stopping a live fraud attack at 2:00 AM cannot wait hours for a second person to wake up, so emergency tightening is instant. Conversely, to prevent unilateral abuse or forgotten freezes, every emergency action automatically carries a countdown that alerts leadership and reverses itself if left unratified.",
          underTheHood:
            "Calling `POST /v1/admin/merchants/:id/suspend` with `mode: 'EMERGENCY'` suspends the merchant immediately inside the same transaction and creates an `EMERGENCY_RATIFICATION` approval with a 48-hour deadline. Standard expiry housekeeping (`ExpiryHousekeepingWorker`) deliberately skips emergency ratifications so `DeadlineWorker` owns their entire timeline: reminders at T-4h and T-1h, a P1 case (`emergency.unratified:<id>`) at breach, escalation 4 hours after breach, and automatic suspension reversal at +48h past breach (logging `EMERGENCY_ACTION_LIFTED` and emailing `MERCHANT_SUSPENSION_ENDED`). An independent Compliance or MLRO user may extend the window by 1–7 days via `POST /v1/admin/approvals/:id/extend-emergency`.",
          keyInvariants: [
            "Emergency tightening takes effect immediately, but ratifying or loosening ALWAYS requires a second independent reviewer.",
            "Only an independent Compliance or MLRO user (never the original emergency actor) may call `extend-emergency`, strictly bounded to 1–7 days.",
            "`ExpiryHousekeepingWorker` never expires emergency ratifications — `DeadlineWorker` owns their full lifecycle including +48h auto-lift.",
            "Auto-lift restores the merchant to `ACTIVE`, writes `EMERGENCY_ACTION_LIFTED` to the audit log, and queues `MERCHANT_SUSPENSION_ENDED` to the merchant.",
          ],
          guideRefs: ["b04-04", "b05-08", "b04-03"],
          academyRefs: ["m3", "l-m3-3", "l-m3-4"],
          watchOutFor: [
            "Emergency ratifications increment the highlighted `Emergency Due` badge on `/approvals` — always inspect that badge first during shift handover.",
            "Do not confuse standard 7-day approval expiration with emergency ratification deadlines.",
          ],
        },
        checks: [
          {
            id: "act11-s03-c01",
            kind: "UI_BUTTON",
            label: "Trigger an Emergency Merchant Suspension and verify instant freeze + 48h ratification",
            detail:
              "Suspend a test merchant in `EMERGENCY` mode and verify checkout blocks immediately while a 48-hour ratification approval appears.",
            howTo: [
              "In Window A (`{{adminFront}}/merchants`), open your sandbox test merchant's detail page.",
              "Click Suspend, complete the Suspend Merchant Safeguard Checklist (`sg-suspend-merchant`), choose Emergency Mode (`mode=EMERGENCY`), enter an incident reason (for example: 'Suspicious 2 AM card-testing burst'), and confirm.",
              "Verify the merchant status immediately switches to `SUSPENDED`.",
              "Open `{{adminFront}}/approvals` and confirm a new `EMERGENCY_RATIFICATION` approval with a 48-hour deadline appears and increments the `Emergency Due` badge.",
            ],
            expectedOutcome:
              "The merchant becomes `SUSPENDED` immediately and a 48-hour `EMERGENCY_RATIFICATION` approval appears in `/approvals`.",
          },
          {
            id: "act11-s03-c02",
            kind: "INVARIANT",
            label: "Prove extend-emergency rejects self-extension, wrong roles, and out-of-range days",
            detail:
              "Verify the maker cannot extend their own emergency freeze and that `days=0` or `days=8` are rejected.",
            howTo: [
              "Copy the `EMERGENCY_RATIFICATION` approval ID from `/approvals`.",
              "Run the command below using the Maker's token (`$MAKER_TOKEN`) to prove self-extension is blocked, and using the Checker's token (`$CHECKER_TOKEN`) with `days: 0` and `days: 8` to prove range validation.",
              "Verify all three invalid requests fail and the deadline remains unchanged.",
            ],
            command:
              "curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/extend-emergency\" -H \"Authorization: Bearer $MAKER_TOKEN\" -H \"x-pg-csrf: 1\" -H \"Content-Type: application/json\" -d '{\"days\":3,\"reason\":\"self-extend-test\"}' && curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/extend-emergency\" -H \"Authorization: Bearer $CHECKER_TOKEN\" -H \"x-pg-csrf: 1\" -H \"Content-Type: application/json\" -d '{\"days\":8,\"reason\":\"over-limit-test\"}'",
            expectedOutcome:
              "Self-extension, non-Compliance/MLRO roles, and day counts outside `1..7` all fail with HTTP 400/403/409 without modifying the deadline.",
          },
          {
            id: "act11-s03-c03",
            kind: "API",
            label: "Extend the emergency ratification window by 3 days as an independent Compliance/MLRO user",
            detail:
              "Confirm a valid 1–7 day extension updates the deadline and writes an audit record.",
            howTo: [
              "Using Window B (independent Checker with Compliance/MLRO authority) or the curl command below with `$CHECKER_TOKEN`, extend the ratification window by `3` days with a documented reason.",
              "Refresh `/approvals` and verify the deadline moved forward by 3 days, then check `/audit-logs` for the extension audit record.",
            ],
            command:
              "curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/extend-emergency\" -H \"Authorization: Bearer $CHECKER_TOKEN\" -H \"x-pg-csrf: 1\" -H \"Content-Type: application/json\" -d '{\"days\":3,\"reason\":\"Awaiting acquirer fraud confirmation\"}'",
            expectedOutcome:
              "The endpoint returns HTTP 200, extends the deadline by 3 days, and records the extension in the audit log.",
          },
          {
            id: "act11-s03-c04",
            kind: "WORKER",
            label: "Verify emergency deadline reminders (T-4h/T-1h), P1 breach case & 4h escalation",
            detail:
              "Confirm `DeadlineWorker` alerts staff before breach, opens P1 `emergency.unratified:<id>` at breach, and escalates 4 hours later.",
            howTo: [
              "From your operator workstation / repo checkout, run the emergency-deadline worker tests below to verify the full T-4h reminder, T-1h reminder, breach P1 case, and +4h escalation sequence.",
              "Optionally inspect `{{adminFront}}/cases` if showcase cases (`cli-seed-case-showcase`) are seeded.",
            ],
            command: "cd backend-rs && cargo test --workspace emergency_deadline",
            expectedOutcome:
              "T-4h and T-1h queue reminders, deadline breach opens keyed P1 case `emergency.unratified:<id>`, and +4h past breach triggers escalation.",
          },
          {
            id: "act11-s03-c05",
            kind: "WORKER",
            label: "Verify the +48h auto-lift safeguard restores an unratified merchant automatically",
            detail:
              "Confirm that 48 hours past breach, `DeadlineWorker` lifts the suspension, audits `EMERGENCY_ACTION_LIFTED`, and notifies the merchant.",
            howTo: [
              "From your operator workstation / repo checkout, run the auto-lift test command below to verify an unratified emergency suspension past +48h automatically restores the merchant to `ACTIVE`.",
              "Check the test assertions confirming `EMERGENCY_ACTION_LIFTED` is written to the audit log and `MERCHANT_SUSPENSION_ENDED` is queued to the merchant outbox.",
            ],
            command: "cd backend-rs && cargo test --workspace auto_lift",
            expectedOutcome:
              "The merchant returns to `ACTIVE`, `EMERGENCY_ACTION_LIFTED` is recorded in the audit log, and `MERCHANT_SUSPENSION_ENDED` is queued for merchant delivery.",
          },
          {
            id: "act11-s03-c06",
            kind: "PARITY",
            label: "Confirm emergency suspension, extension guards, and auto-lift contract on core-rs",
            detail:
              "Ratify or clean up your test emergency suspension in Window B and confirm all audit and notification records match the contract.",
            howTo: [
              "In Window B (`{{adminFront}}/approvals`), ratify (Approve) or reject your test emergency suspension so the sandbox merchant is left in a clean state.",
              "Check `/audit-logs` and your environment's mail inbox (`{{maildev}}`) to confirm every step of the emergency lifecycle was recorded cleanly.",
            ],
            expectedOutcome:
              "Emergency asymmetry, 1–7 day extension bounds, audit events, and merchant notifications all work cleanly end-to-end on `core-rs`.",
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
          note: "Emergency suspension, 1–7 day extension guards, and `DeadlineWorker` emergency reminders, P1 breach cases, escalation, and +48h auto-lift run natively on `core-rs`.",
        },
      },
      {
        id: "act11-s04",
        actId: "act-11",
        sceneTitle: "Scene 11.4 · Hash-Chained Audit DB, Vault Anchors & Retention",
        title: "Immutable Audit Log, Hash-Chained Audit DB, Anchors & Retention",
        narrative:
          "To complete the governance inspection, the Central Bank auditor examines the tamper-evident Audit Log. You will test all 4 Audit Log filters, inspect inline field-change chips and the before/after diff modal, export events to Excel, prove PostgreSQL blocks tampering with `audit_log`, verify 500ms shipping into the hash-chained audit database and daily Vault-signed chain anchors, and confirm automated retention purges only transient operational rows while never touching ledger, AML, or KYB records.",
        portal: "admin-front",
        routePath: "/audit-logs",
        persona: "Security Admin (SECURITY_ADMIN)",
        requiredAuthorities: ["security:read"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and sign in to the Admin Portal at `{{adminFront}}` using a provisioned Security Admin account.",
          "Have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) with `sudo` privileges so you can verify the audit hash chain, append-only PostgreSQL triggers, and worker journald logs.",
        ],
        glossary: [
          {
            term: "Hash-Chained Audit Log",
            meaning:
              "An append-only audit table where every new row's SHA-256 `row_hash` is computed from its own contents plus the previous row's `prev_hash`, so editing or deleting any past row breaks every hash after it.",
          },
          {
            term: "Audit Outbox Shipper",
            meaning:
              "A background worker (`AuditShipperWorker`) running every 500ms that copies committed audit events from the primary database into the dedicated audit database.",
          },
          {
            term: "Daily Cryptographic Anchor",
            meaning:
              "A signed daily checkpoint written by `AuditChainAnchorWorker` every 24 hours using a Vault HMAC signing key; if anyone rewrites history, the stored signature fails verification and triggers a P1 alert.",
          },
          {
            term: "Selective Data Retention (OD-4)",
            meaning:
              "An automated cleanup policy (`RetentionWorker`) that prunes old transient operational noise (expired sessions, old webhook logs) while strictly preserving financial ledger, AML, and KYB records forever.",
          },
          {
            term: "Secret Redaction",
            meaning:
              "The invariant that passwords, API tokens, ciphertext, AML-confidential narratives, and master keys must NEVER appear in audit logs or application logs.",
          },
        ],
        learning: {
          whyItExists:
            "If an attacker or rogue administrator alters audit history inside the primary database, forensic investigation breaks down. Shipping audit rows to a dedicated hash-chained database and signing daily chain heads with a Vault key makes historical tampering mathematically detectable — while selective retention keeps database size healthy without erasing regulated records.",
          underTheHood:
            "The `/audit-logs` screen offers 4 filters (action, entity type, actor, and date range), compact inline change chips summarizing modified fields, a Detail modal with before/after diff + Copy Event JSON, and XLSX export. Under the hood, critical mutations write to `audit_outbox` inside the same database transaction; `AuditShipperWorker` ships rows every 500ms (running as an advisory-locked cluster singleton, documented behavior DEV-092) into `AUDIT_DATABASE_URL`, where a PostgreSQL BEFORE INSERT trigger calculates `prev_hash` and `row_hash` sequentially under an advisory transaction lock (`994001`). Every 24 hours, `AuditChainAnchorWorker` verifies new segments, signs the chain tip with Vault, and appends to the append-only `audit_chain_anchors` table — raising a non-auto-closing P1 case (`audit.chain_broken`, `audit.chain_rewritten`, or `audit.anchor_invalid`) if any tamper is detected. `RetentionWorker` purges transient operational rows in bounded batches (removing child dispute attachments before expired parent disputes, documented behavior DEV-078) while never touching ledger, AML, or KYB tables.",
          keyInvariants: [
            "`prev_hash` and `row_hash` are computed strictly by the audit database's BEFORE INSERT trigger under an advisory lock — never trusted from application memory.",
            "`audit_log` and `audit_chain_anchors` are append-only: PostgreSQL triggers reject `UPDATE`, `DELETE`, and `TRUNCATE`.",
            "Any broken link, rewritten row, or invalid anchor signature immediately raises a P1 case (`audit.chain_broken` / `audit.chain_rewritten` / `audit.anchor_invalid`).",
            "`RetentionWorker` NEVER deletes `journal_entries`, `journal_lines`, AML tables, or KYB records — and secrets or master keys never appear in logs.",
          ],
          guideRefs: ["b03-07", "b12-10", "b12-11"],
          academyRefs: ["m10", "l-m10-2", "l-m10-4", "lab-security-desk"],
          watchOutFor: [
            "Cluster-singleton audit shipping (DEV-092): `AuditShipperWorker` holds one PostgreSQL advisory lock across the cluster rather than per-node lease competition; the resulting hash chain is identical.",
            "Foreign-key safe retention (DEV-078): `RetentionWorker` explicitly deletes `dispute_attachments` before expired `disputes` and takes explicit config rather than reading env vars implicitly.",
          ],
        },
        checks: [
          {
            id: "act11-s04-c01",
            kind: "ROUTE",
            label: "Exercise all 4 Audit Log filters and verify inline change chips & secret redaction",
            detail:
              "Filter audit events by action, entity type, actor, and date range and confirm no secrets or raw keys appear.",
            howTo: [
              "In the Admin Portal, open Security → Audit Logs (`{{adminFront}}/audit-logs`).",
              "Test all 4 filters individually and together: Action, Entity Type, Actor (email/user), and Date Range.",
              "Inspect the inline change chips on updated rows and verify they summarize modified fields cleanly without displaying passwords, tokens, ciphertext, or master keys.",
            ],
            expectedOutcome:
              "`GET /v1/admin/audit-logs` returns matching paginated events with concise change chips and zero leaked secrets.",
          },
          {
            id: "act11-s04-c02",
            kind: "DIALOG",
            label: "Inspect the Audit Detail diff modal, Copy Event JSON, and export XLSX",
            detail:
              "Open an event's full before/after diff, copy its structured JSON payload, and download the Audit Log Excel workbook.",
            howTo: [
              "Click any update event row on `{{adminFront}}/audit-logs` to open the Detail modal.",
              "Inspect the before/after diff viewer, then click Copy Event JSON and paste it into a scratch editor to confirm it is valid JSON.",
              "Close the modal, click Export XLSX, and verify a valid `.xlsx` workbook downloads cleanly.",
            ],
            expectedOutcome:
              "The diff modal shows exact field changes, Copy Event JSON puts valid JSON on the clipboard, and Export XLSX produces a complete workbook.",
          },
          {
            id: "act11-s04-c03",
            kind: "WORKER",
            label: "Verify 500ms audit shipping, SHA-256 hash chain, and append-only DB protection",
            detail:
              "Confirm new events ship quickly with unbroken `prev_hash`/`row_hash` links and that PostgreSQL rejects `UPDATE`/`DELETE` on `audit_log`.",
            howTo: [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the safe rolled-back `psql` block below. It auto-discovers `DATABASE_URL` and `AUDIT_DATABASE_URL` (plus TLS credentials if configured) from the running `pg-core-back*` systemd unit to prove PostgreSQL blocks direct `UPDATE` on `audit_log` AND to inspect the latest hash-chained rows.",
              "Confirm `audit_log` rejects tampering via its append-only trigger and that shipped rows have sequential sequence numbers with non-null SHA-256 hashes.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nAUDIT_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=AUDIT_DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nAUDIT_URL=$([ -n \"$AUDIT_CRED\" ] && sudo cat \"$AUDIT_CRED\" || sudo grep -h '^AUDIT_DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nAUDIT_URL=\"${AUDIT_URL:-$DB_URL}\"\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; UPDATE audit_log SET action = 'TAMPERED' WHERE id = (SELECT id FROM audit_log LIMIT 1); ROLLBACK;\"\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$AUDIT_URL\" -v ON_ERROR_STOP=1 -c \"SELECT id, action, created_at FROM audit_log ORDER BY created_at DESC LIMIT 5;\"",
            expectedOutcome:
              "PostgreSQL aborts the `UPDATE` via its append-only trigger; `AuditShipperWorker` ships new events within ~500ms into the unbroken SHA-256 hash chain.",
          },
          {
            id: "act11-s04-c04",
            kind: "WORKER",
            label: "Verify daily Vault-signed chain anchors and tamper detection (P1 audit.chain_broken)",
            detail:
              "Confirm `AuditChainAnchorWorker` verifies chain segments, writes signed anchors, and raises P1 `audit.chain_broken` on any tampered row.",
            howTo: [
              "From your operator workstation / repo checkout, run the audit chain anchor test suite command below.",
              "Verify the output confirms incremental chain verification, Vault HMAC anchor signing, append-only protection on `audit_chain_anchors`, and P1 `audit.chain_broken` detection on simulated tamper.",
            ],
            command: "cd backend-rs && cargo test --workspace audit_chain",
            expectedOutcome:
              "Healthy chains persist signed anchor rows (`AUDIT_CHAIN_ANCHORED`); simulated tampering immediately opens P1 `audit.chain_broken` and halts anchor advancement.",
          },
          {
            id: "act11-s04-c05",
            kind: "WORKER",
            label: "Verify RetentionWorker dry-run policy never touches ledger, AML, or KYB tables",
            detail:
              "Confirm selective OD-4 retention purges only transient operational tables and strictly protects regulated financial and compliance records.",
            howTo: [
              "From your operator workstation / repo checkout, run the retention worker test suite below (which exercises `RETENTION_DRY_RUN=true` and bounded batch purges).",
              "Verify the protected-table assertions confirm `journal_entries`, `journal_lines`, AML tables, and KYB records are never purged.",
            ],
            command: "cd backend-rs && cargo test --workspace retention",
            expectedOutcome:
              "Only transient operational records are eligible for cleanup; ledger, AML, and KYB tables remain 100% untouched.",
          },
          {
            id: "act11-s04-c06",
            kind: "PARITY",
            label: "Verify cluster-singleton audit shipping (DEV-092) and FK-safe retention (DEV-078)",
            detail:
              "Confirm the audit shipper singleton lock and dispute-attachment retention order pass cleanly on `core-rs`.",
            howTo: [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the journald log filter command below to inspect `AuditShipperWorker`, `AuditChainAnchorWorker`, and `RetentionWorker` activity in `core-rs`.",
              "Confirm all three workers are running cleanly with zero lock or foreign-key errors, and open `{{adminFront}}/system/jobs-outbox` to verify their healthy telemetry badges.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -E \"AuditShipper|AuditChainAnchor|Retention\" | tail -n 25",
            expectedOutcome:
              "All three audit/retention workers operate cleanly on `core-rs` with advisory-locked singleton shipping (DEV-092) and foreign-key-safe attachment pruning (DEV-078).",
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
          note: "Documented behaviors: `AuditShipperWorker` runs as a cluster singleton using a PostgreSQL advisory lock (DEV-092), and `RetentionWorker` explicitly deletes `dispute_attachments` before expired `disputes` to satisfy foreign-key constraints (DEV-078).",
          deviationIds: ["DEV-078", "DEV-092"],
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 12 — The Confidential AML Zone, Incidents & CBL Regulatory Filings
  // ===========================================================================
  {
    id: "act-12",
    number: 12,
    title: "The Confidential AML Zone, Incidents & CBL Regulatory Filings",
    subtitle: "Anti-Tipping-Off, AML Hold Escrow, 7 CBL Baseline Schemas, Filing Adapters & Incident Command",
    chapterTag: "CHAPTER 12 · AML, INCIDENTS & CBL REPORTING",
    storyPrologue:
      "Our final chapter enters the highest-security perimeter of Libya's National Payment Gateway: the Confidential Anti-Money Laundering (AML) Zone. Overnight watchlist screening flags a beneficial owner of a partner sub-merchant, while a 65,000.000 LYD single transfer triggers an AML Hold escrow and drafts a Large Transaction Report (LTR). Compliance Analyst Noura and MLRO Dr. Fathi prove that Operations and Support are locked out with hard HTTP 403s (zero tipping-off), manage encrypted investigation dossiers, inspect all 7 Central Bank of Libya (CBL) baseline schemas, configure SSRF-pinned Filing Adapters, and run a security incident through mandatory postmortem.",
    storyEpilogue:
      "Every confidential boundary holds with zero leakage to non-AML staff, AML Hold escrows stay segregated from merchant wallets until MLRO four-eyes release, all 7 CBL baseline schemas (goAML XML, CBL XLSX, Incident DOCX) compile and simulate natively, and automated regulatory reporting enforces Central Bank filing deadlines down to the Libyan business day.",
    personas: [
      "Compliance Analyst (COMPLIANCE)",
      "MLRO (MLRO)",
      "Senior Operations Lead (OPERATOR — negative 403 check)",
      "Support Agent (SUPPORT — negative 403 check)",
    ],
    estimatedMinutes: 120,
    steps: [
      {
        id: "act12-s01",
        actId: "act-12",
        sceneTitle: "Scene 12.1 · Anti-Tipping-Off Boundary & AML Screenings",
        title: "Confidentiality Boundary, Anti-Tipping-Off & AML Screenings",
        narrative:
          "Before touching a single sanctions hit, you must prove the confidentiality wall works: Operations and Support staff must receive hard HTTP 403 Forbidden errors on every `/aml/*` and `/incidents` endpoint so they never learn an investigation exists (Libyan anti-tipping-off law). Then, signed in with Compliance authority, you will clear a false-positive hit, confirm a true sanctions match (watching it automatically suspend the merchant and open a confidential AML case without tipping off the merchant), and verify all 3 re-screening triggers.",
        portal: "admin-front",
        routePath: "/aml/screenings",
        persona: "Compliance Analyst (COMPLIANCE) + Operator/Support (403 Negative Check)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 25,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that the deployed Admin Portal (`{{adminFront}}`) and Admin API (`{{adminApi}}`) are reachable.",
          "Sign in to the Admin Portal (`{{adminFront}}`) using a provisioned Compliance/AML account, and have a second non-AML staff account (Operator or Support role, created in `/users` if needed) to verify HTTP 403 blocking.",
          "Open your environment's mail inbox (`{{maildev}}` in non-production environments) so you can verify that a merchant suspension notice uses neutral wording and never mentions AML or sanctions.",
          "If `/aml/screenings` is empty, run Compact Synthetic Seeder (`cli-seed-synthetic-compact`) or Backfill Operator Cases (`cli-seed-case-showcase`) from Data Lab.",
        ],
        glossary: [
          {
            term: "Anti-Tipping-Off Law",
            meaning:
              "A strict AML/CFT legal rule making it a criminal offense to reveal to a customer, merchant, or unauthorized staff member that an AML investigation or Suspicious Transaction Report (STR) exists.",
          },
          {
            term: "AML Screening",
            meaning:
              "Automated name and identity matching of merchants and their beneficial owners against international and local sanctions and PEP (Politically Exposed Person) watchlists.",
          },
          {
            term: "False Positive vs. True Match",
            meaning:
              "A False Positive is an innocent name similarity cleared with a written reason; a True Match confirms a real sanctions hit, immediately suspending the merchant and opening a confidential AML case.",
          },
          {
            term: "Watchlist Fingerprint",
            meaning:
              "A hash of the active sanctions dataset; whenever the list updates and the fingerprint changes, `PeriodicScreeningWorker` automatically sweeps all active merchants.",
          },
          {
            term: "Beneficial Owner (UBO)",
            meaning:
              "Any real human individual who ultimately owns or controls a merchant company; editing a UBO immediately triggers a fresh `OWNER_CHANGE` screening.",
          },
        ],
        learning: {
          whyItExists:
            "Tipping off a subject about a sanctions hit or FIU filing is a serious criminal offense. The backend therefore enforces a hard server-side confidentiality wall sealing `/aml/*` and `/incidents/*` away from Operations and Support staff, while automating scheduled, list-update, and ownership-change re-screening.",
          underTheHood:
            "Every `/v1/admin/aml/*` and `/v1/admin/incidents/*` endpoint checks confidential AML/Compliance authorities in `core-rs` (never relying merely on hiding sidebar items). On `/aml/screenings`, disposing of any hit requires completing the AML Disposition Safeguard Checklist (`sg-aml-disposition`) and entering a written rationale: `FALSE_POSITIVE` closes the hit and leaves the merchant active, while `TRUE_MATCH` atomically suspends the merchant (`AML_CONFIRMED_MATCH`), opens a confidential AML case, and sends only generic compliance-review wording to the merchant. `PeriodicScreeningWorker` runs on 3 triggers: 24-hour `PERIODIC` sweeps, `LIST_UPDATE` sweeps when the watchlist fingerprint changes, and immediate `OWNER_CHANGE` screening when beneficial ownership is edited.",
          keyInvariants: [
            "Operations (`OPERATOR`) and Support (`SUPPORT`) staff MUST receive HTTP 403 Forbidden on every `/v1/admin/aml/*` and `/v1/admin/incidents/*` endpoint — in both the UI and direct API calls.",
            "AML-confidential narratives, screening rationales, and STR existence MUST NEVER leak into merchant emails, Support screens, or general application logs.",
            "Marking a hit `TRUE_MATCH` atomically suspends the merchant (`AML_CONFIRMED_MATCH`) and creates a confidential AML case.",
            "`PeriodicScreeningWorker` handles all 3 triggers (`PERIODIC`, `LIST_UPDATE`, `OWNER_CHANGE`) without duplicate screenings on unchanged fingerprints.",
          ],
          guideRefs: ["b09-03", "b05-05", "b09-08"],
          academyRefs: ["m7", "l-m7-1", "l-m7-2", "l-m7-5", "lab-compliance-desk"],
          watchOutFor: [
            "Always check the merchant email (in `{{maildev}}` or the merchant's inbox) after a `TRUE_MATCH` suspension to confirm the wording says 'compliance review' and NEVER mentions AML, sanctions, or FIU.",
          ],
        },
        checks: [
          {
            id: "act12-s01-c01",
            kind: "INVARIANT",
            label: "Prove Operations and Support roles get HTTP 403 on all AML & Incident endpoints",
            detail:
              "Verify non-AML staff cannot view AML/Incident menus in the UI AND receive hard HTTP 403 responses on direct API requests.",
            howTo: [
              "Sign in as an `OPERATOR` or `SUPPORT` staff user in a private window and verify AML and Incidents entries are hidden from the sidebar, and typing `{{adminFront}}/aml/screenings` is refused.",
              "Run the curl loop below using that Operator/Support user's bearer token (`$NON_AML_TOKEN`) to prove `core-rs` returns HTTP 403 on every confidential endpoint.",
            ],
            command:
              "for p in aml/screenings aml/cases aml/rules aml/reports aml/reporting-schemas incidents; do printf '%s -> ' \"$p\"; curl -ks -o /dev/null -w '%{http_code}\\n' \"{{adminApi}}/api/v1/admin/$p\" -H \"Authorization: Bearer $NON_AML_TOKEN\"; done",
            expectedOutcome:
              "Every single endpoint prints `403` from `core-rs`, and the Admin Portal hides and blocks all AML/Incidents routes for Operator and Support users.",
          },
          {
            id: "act12-s01-c02",
            kind: "ROUTE",
            label: "Open AML Screenings as Compliance and inspect match scores & trigger types",
            detail:
              "Confirm screening hits load with candidate details, watchlist names, match scores, and trigger badges.",
            howTo: [
              "Signed in with your provisioned Compliance account, open Compliance → AML Screenings (`{{adminFront}}/aml/screenings`).",
              "Filter by Status and Match Score and open a hit to compare the merchant/owner details against the matched watchlist entry.",
              "Check the Trigger badge (`PERIODIC`, `LIST_UPDATE`, or `OWNER_CHANGE`).",
            ],
            expectedOutcome:
              "`GET /v1/admin/aml/screenings` returns HTTP 200 and renders screening hits with watchlist names, similarity scores, and trigger types.",
          },
          {
            id: "act12-s01-c03",
            kind: "UI_BUTTON",
            label: "Clear a false-positive hit using the AML Disposition safeguard checklist",
            detail:
              "Mark a benign name-similarity hit as `FALSE_POSITIVE` with a written rationale and verify the merchant stays active.",
            howTo: [
              "Select a pending low-confidence screening hit on `{{adminFront}}/aml/screenings`.",
              "Click Dispose, select `FALSE_POSITIVE`, enter a specific distinguishing rationale (for example: 'Different date of birth and national ID number'), complete the AML Disposition Safeguard Checklist (`sg-aml-disposition`), and submit.",
              "Verify the hit moves to `FALSE_POSITIVE` and the merchant remains `ACTIVE`.",
            ],
            expectedOutcome:
              "`POST /v1/admin/aml/screenings/:id/disposition` updates the hit to `FALSE_POSITIVE`, keeps the merchant `ACTIVE`, and logs an immutable audit entry.",
          },
          {
            id: "act12-s01-c04",
            kind: "UI_BUTTON",
            label: "Confirm a TRUE_MATCH and verify atomic suspension, AML case & zero tipping-off",
            detail:
              "Confirm a sanctions match on a test merchant and verify instant suspension, confidential case creation, and neutral merchant notice wording.",
            howTo: [
              "Select a pending screening hit on a disposable test merchant, click Dispose, choose `TRUE_MATCH`, write the verification rationale, complete `sg-aml-disposition`, and confirm.",
              "Verify the merchant is immediately `SUSPENDED` with internal reason `AML_CONFIRMED_MATCH`.",
              "Open `{{adminFront}}/aml/cases` and confirm a confidential AML case was opened automatically.",
              "Check your environment's mail inbox (`{{maildev}}`) and confirm the email sent to the merchant uses generic account-review wording with zero mention of AML, sanctions, or screening.",
            ],
            expectedOutcome:
              "The merchant suspends atomically, a confidential AML case opens immediately, and zero tipping-off text appears in merchant communications.",
          },
          {
            id: "act12-s01-c05",
            kind: "WORKER",
            label: "Verify PeriodicScreeningWorker covers 24h PERIODIC, LIST_UPDATE & OWNER_CHANGE triggers",
            detail:
              "Confirm automated re-screening fires for scheduled cadence, watchlist updates, and beneficial-owner edits without redundant runs.",
            howTo: [
              "From your operator workstation / repo checkout, run the periodic screening worker test command below.",
              "Verify the test output confirms all 3 triggers (`PERIODIC`, `LIST_UPDATE`, and `OWNER_CHANGE`) create screening records with the exact trigger enum and skip redundant sweeps when the watchlist fingerprint has not changed.",
            ],
            command: "cd backend-rs && cargo test --workspace periodic_screening",
            expectedOutcome:
              "All three trigger paths create screening rows with the exact trigger type and skip redundant runs when the watchlist fingerprint has not changed.",
          },
          {
            id: "act12-s01-c06",
            kind: "PARITY",
            label: "Verify AML 403 confidentiality boundary & screening contract on core-rs",
            detail:
              "Confirm the complete AML screening test suite passes end-to-end on the Rust backend.",
            howTo: [
              "From your operator workstation / repo checkout, run the AML screening test suite command below.",
              "Confirm every HTTP 403 confidentiality check, `AML_CONFIRMED_MATCH` auto-suspension assertion, and re-screening test passes cleanly.",
            ],
            command: "cd backend-rs && cargo test --workspace aml_screening",
            expectedOutcome:
              "All 403 confidentiality checks, `AML_CONFIRMED_MATCH` auto-suspension flows, and re-screening triggers pass cleanly on `core-rs`.",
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
          note: "AML confidentiality 403 enforcement, screening dispositions, automatic `AML_CONFIRMED_MATCH` suspension, and three-trigger periodic re-screening run natively on `core-rs`.",
        },
      },
      {
        id: "act12-s02",
        actId: "act-12",
        sceneTitle: "Scene 12.2 · AML Cases, AML_HOLD Escrow & AML Rules",
        title: "AML Cases, AML_HOLD Escrow, Encrypted Evidence & AML Rules",
        narrative:
          "A 65,000.000 LYD payment triggers a high-value AML rule and routes its funds into the segregated `AML_HOLD` escrow GL account instead of the merchant's spendable wallet. You will open the confidential case (proving even viewing a case writes an `AML_CASE_VIEWED` audit event), attach encrypted investigation evidence, propose a release resolution for the MLRO to approve under four-eyes governance, and configure AML monitoring rules and provisional reporting rules on `/aml/rules`.",
        portal: "admin-front",
        routePath: "/aml/cases",
        persona: "Compliance Analyst (Maker) + MLRO (Independent Checker)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and synthetic/showcase AML cases exist (`cli-seed-synthetic-compact` or `cli-seed-case-showcase` in Data Lab).",
          "Open Window A to `{{adminFront}}` signed in as a provisioned Compliance Maker account and Window B (private/incognito) signed in as an independent MLRO Checker account.",
          "Have a small test PDF ready on disk (for example `printf '%%PDF-1.4\n%% Confidential AML dossier\n' > /tmp/uat-aml-dossier.pdf`) to upload as encrypted case evidence.",
        ],
        glossary: [
          {
            term: "AML Hold Escrow",
            meaning:
              "A segregated General Ledger account (`AML_HOLD`) that holds funds from a flagged payment so the merchant cannot spend or withdraw them until the MLRO explicitly approves a Release.",
          },
          {
            term: "MLRO (Money Laundering Reporting Officer)",
            meaning:
              "The senior compliance executive legally responsible for approving AML case resolutions, AML rule changes, and regulatory filings to the Financial Intelligence Unit.",
          },
          {
            term: "Confidential Read Audit (AML_CASE_VIEWED)",
            meaning:
              "An automatic audit event recorded every single time any staff member opens an AML case, proving who viewed confidential investigation records and when.",
          },
          {
            term: "AML Monitoring Rule",
            meaning:
              "An automated rule (covering single amount, cumulative window, structuring, risk tier, country, rail, or direct-settlement amount) that flags or holds suspicious payments.",
          },
          {
            term: "Provisional vs. Confirmed Reporting Rule",
            meaning:
              "A provisional reporting rule can generate internal draft reports for review, but cannot submit live regulatory filings until promoted to Confirmed under four-eyes MLRO approval.",
          },
        ],
        learning: {
          whyItExists:
            "When a captured payment triggers an AML hold, the money must stay quarantined away from the merchant wallet and never be released by one analyst acting alone. Even opening a confidential case must leave an immutable read-audit trail, and any change to AML detection thresholds requires four-eyes MLRO approval.",
          underTheHood:
            "Opening `GET /v1/admin/aml/cases/:id` writes an `AML_CASE_VIEWED` audit row without leaking case text into general logs. Evidence uploaded via `POST /v1/admin/aml/cases/:id/evidence` is encrypted in plane-scoped object storage with an AML retention lock. Held captures credit `AML_HOLD` instead of `MERCHANT_WALLET`; an analyst proposes a resolution (`HOLD`, `RELEASE`, `REJECT`, or `ESCALATE`) with `sg-aml-propose-resolution` (returning HTTP 202 `AML_CASE`), and only after an independent MLRO approves does the ledger move funds (`AML_HOLD → MERCHANT_WALLET` on Release, or void on Reject). On `/aml/rules`, the parameter editor supports all 7 rule types (`SINGLE_AMOUNT`, `CUMULATIVE_WINDOW`, `STRUCTURING`, `RISK_TIER`, `COUNTERPARTY_COUNTRY`, `RAIL`, `MERCHANT_DIRECT_AMOUNT`) gated by `sg-aml-rule-change` (202 `AML_RULE`), and the Reporting Rules tab lets Compliance propose promoting provisional rules via 202 `REPORTING_RULE`.",
          keyInvariants: [
            "Every read of `GET /v1/admin/aml/cases/:id` MUST record an `AML_CASE_VIEWED` audit event.",
            "AML-held funds remain strictly in `AML_HOLD` escrow and NEVER credit `MERCHANT_WALLET` until an independent MLRO approves `RELEASE`.",
            "`AML_CASE`, `AML_RULE`, and `REPORTING_RULE` approvals all execute natively with maker ≠ checker and MLRO role enforcement.",
            "A `PROVISIONAL` reporting rule can draft reports for review but CANNOT file live regulatory submissions until promoted to `CONFIRMED`.",
          ],
          guideRefs: ["b09-05", "b09-06", "b09-04", "b09-08"],
          academyRefs: ["m7", "l-m7-3", "l-m7-4", "lab-compliance-desk"],
          watchOutFor: [
            "AML rule parameter inputs enforce exact 4-decimal money strings, integer counts, and uppercase ISO country/rail codes.",
            "Remember that an analyst cannot approve their own AML case resolution or rule change — switch to your independent Checker/MLRO window to approve.",
          ],
        },
        checks: [
          {
            id: "act12-s02-c01",
            kind: "API",
            label: "Open an AML case and prove an AML_CASE_VIEWED audit event is recorded",
            detail:
              "Confirm every confidential case read leaves an immutable audit trail without leaking case narrative into plain logs.",
            howTo: [
              "In Window A (`{{adminFront}}/aml/cases`), click any open AML case to view its details (triggering `GET /v1/admin/aml/cases/:id`).",
              "Note the case ID, then open `{{adminFront}}/audit-logs` and filter by Action = `AML_CASE_VIEWED`.",
              "Verify a fresh `AML_CASE_VIEWED` row appears with your actor email and the exact case ID, and zero confidential investigation text is dumped into plain application logs.",
            ],
            expectedOutcome:
              "Opening the case succeeds for Compliance/MLRO and immediately records an `AML_CASE_VIEWED` audit event.",
          },
          {
            id: "act12-s02-c02",
            kind: "UI_BUTTON",
            label: "Upload and download encrypted AML case evidence from the plane-scoped vault",
            detail:
              "Attach a PDF dossier to the AML case, wait for antivirus `ACTIVE` status, and confirm authorized AML roles can download it decrypted.",
            howTo: [
              "Create a small test dossier PDF using the command below if you do not have one yet.",
              "Inside the AML case detail view on `{{adminFront}}/aml/cases`, upload `/tmp/uat-aml-dossier.pdf` in the Evidence section.",
              "Wait for antivirus status to reach `ACTIVE`, then click Download and verify the downloaded PDF matches your uploaded file.",
            ],
            command:
              "printf '%%PDF-1.4\n%% Confidential AML investigation dossier\n' > /tmp/uat-aml-dossier.pdf",
            expectedOutcome:
              "The dossier is encrypted at rest with an AML retention lock and downloads decrypted cleanly for authorized AML staff.",
          },
          {
            id: "act12-s02-c03",
            kind: "INVARIANT",
            label: "Verify AML_HOLD escrow keeps funds out of Merchant Wallet until MLRO approves RELEASE",
            detail:
              "Confirm held payment funds sit strictly in `AML_HOLD`, propose a resolution, and verify `MERCHANT_WALLET` is credited only after MLRO approval.",
            howTo: [
              "Open an AML case tied to a held payment and inspect its linked journal entry in `/finance/journal-entries` to confirm funds credited `AML_HOLD` (0.000 LYD credited to `MERCHANT_WALLET`).",
              "In Window A (Maker), click Propose Resolution, verify all four options (`HOLD`, `RELEASE`, `REJECT`, `ESCALATE`) are present, select `RELEASE` with a written rationale, complete `sg-aml-propose-resolution`, and submit (HTTP 202 `AML_CASE`).",
              "Confirm `MERCHANT_WALLET` STILL has not received the funds yet.",
              "Switch to Window B (independent Checker/MLRO), open `{{adminFront}}/approvals`, approve the `AML_CASE` request, and then confirm a balanced release entry moves the funds from `AML_HOLD` to `MERCHANT_WALLET`.",
            ],
            expectedOutcome:
              "Merchant Wallet receives 0.000 LYD while the hold is open; after MLRO four-eyes approval of `RELEASE`, balanced ledger lines move the exact amount from `AML_HOLD` into `MERCHANT_WALLET`.",
          },
          {
            id: "act12-s02-c04",
            kind: "DIALOG",
            label: "Exercise all 7 AML rule types on /aml/rules and propose a rule change",
            detail:
              "Verify parameter validation across all 7 AML monitoring rule types and submit a governed rule proposal.",
            howTo: [
              "Navigate to Compliance → AML Rules (`{{adminFront}}/aml/rules`) and click New Rule (or Edit Rule).",
              "Cycle the Rule Type selector through all 7 types: `SINGLE_AMOUNT`, `CUMULATIVE_WINDOW`, `STRUCTURING`, `RISK_TIER`, `COUNTERPARTY_COUNTRY`, `RAIL`, and `MERCHANT_DIRECT_AMOUNT`, confirming tailored validated inputs appear for each.",
              "Configure a valid `SINGLE_AMOUNT` rule (for example threshold `50000.000 LYD`), complete the AML Rule Change Safeguard Checklist (`sg-aml-rule-change`), and submit.",
            ],
            expectedOutcome:
              "All 7 rule types validate decimal/integer/code inputs cleanly, and submitting returns HTTP 202 with a pending `AML_RULE` approval request.",
          },
          {
            id: "act12-s02-c05",
            kind: "UI_BUTTON",
            label: "Propose promoting a provisional reporting rule to Confirmed",
            detail:
              "Switch to the Reporting Rules tab and confirm promoting a provisional rule queues four-eyes MLRO approval.",
            howTo: [
              "On `{{adminFront}}/aml/rules`, click the Reporting Rules tab.",
              "Find a reporting rule marked `PROVISIONAL` and click Promote to Confirmed.",
              "Confirm the action creates a pending `REPORTING_RULE` approval rather than immediately activating live filing.",
            ],
            expectedOutcome:
              "`POST /v1/admin/aml/reporting-rules/:id/promote` returns HTTP 202 with a pending `REPORTING_RULE` approval for the MLRO.",
          },
          {
            id: "act12-s02-c06",
            kind: "PARITY",
            label: "Approve AML_CASE, AML_RULE, and REPORTING_RULE natively on core-rs",
            detail:
              "Approve your pending AML rule and reporting-rule proposals as the independent Checker/MLRO and verify atomic activation.",
            howTo: [
              "Switch to Window B (independent Checker/MLRO) and open `{{adminFront}}/approvals`.",
              "Approve the pending `AML_RULE` and `REPORTING_RULE` requests you just created.",
              "Return to `{{adminFront}}/aml/rules` and confirm both rules are now active/confirmed with audit entries in `/audit-logs`.",
            ],
            expectedOutcome:
              "`AML_CASE`, `AML_RULE`, and `REPORTING_RULE` all execute atomically on `core-rs` with full audit records and zero partial state.",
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
          status: "EXACT",
          note: "AML cases, `AML_CASE_VIEWED` read auditing, encrypted evidence storage, `AML_HOLD` escrow accounting, and native `AML_CASE`, `AML_RULE`, and `REPORTING_RULE` approvals all run on `core-rs`.",
        },
      },
      {
        id: "act12-s03",
        actId: "act-12",
        sceneTitle: "Scene 12.3 · CBL Regulatory Reporting Studio (All 7 Baselines)",
        title: "CBL Regulatory Reporting Studio — All 7 Baseline Schemas (XML/XLSX/DOCX)",
        narrative:
          "MLRO Dr. Fathi opens the Regulatory Reporting Studio to inspect all 7 provisional Central Bank of Libya (CBL) and Libyan Financial Intelligence Unit (goAML) baseline schemas: STR XML, LTR XML, LTR XLSX, Monthly PSP XLSX, Quarterly AML XLSX, Annual AML XLSX, and Incident Narrative DOCX. You will walk through all 5 Studio Drawer tabs, compile and validate an XSD schema, analyze an XLSX template workbook, simulate a DOCX incident report, and test four-eyes schema promotion and rule bindings.",
        portal: "admin-front",
        routePath: "/aml/reporting-studio",
        persona: "MLRO (MLRO) + Compliance Analyst (COMPLIANCE)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that baseline regulatory schemas were installed during deployment (if the 7 baseline schemas are missing, an operator can run the deployed `core-rs` binary's `seed base` subcommand on `{{serverHost}}`).",
          "Sign in to the Admin Portal (`{{adminFront}}`) as a provisioned Compliance/MLRO Maker account in Window A and an independent MLRO Checker account in Window B.",
        ],
        glossary: [
          {
            term: "Central Bank of Libya (CBL)",
            meaning:
              "Libya's national banking regulator overseeing payment service providers (PSPs), periodic operational returns (PSP-M, AML-Q, AML-A), and major incident notifications.",
          },
          {
            term: "goAML (Libyan FIU)",
            meaning:
              "The UNODC-standard XML/XLSX reporting platform used by Financial Intelligence Units to receive Suspicious Transaction Reports (STR) and Large Transaction Reports (LTR).",
          },
          {
            term: "Provisional Schema",
            meaning:
              "A seeded starter regulatory contract marked `PROVISIONAL`; it can be edited, cloned, and simulated safely, but live filing is blocked until the organization verifies it against official regulator specs and promotes it to `CONFIRMED`.",
          },
          {
            term: "XSD Compilation",
            meaning:
              "Parsing an XML Schema Definition (`.xsd`) into a structured tree so the studio can map gateway fields to exact regulator XML tags and reject invalid XML before submission.",
          },
          {
            term: "Code-List Translation",
            meaning:
              "Mapping internal gateway values (such as rail codes or merchant categories) into the exact regulator-mandated codes required inside XML or Excel columns.",
          },
        ],
        learning: {
          whyItExists:
            "Regulators periodically update their goAML XSD definitions and Excel return templates. Managing versioned XML, XLSX, and DOCX schemas inside Reporting Studio — with simulation, code-list mapping, and four-eyes promotion — lets Compliance adapt to regulator changes without waiting for a code deploy while making accidental filing of draft templates impossible.",
          underTheHood:
            "Base seeding installs 7 `PROVISIONAL` baseline schemas: `cbl-goaml-str-v1` (XML), `cbl-goaml-ltr-v1` (XML), `cbl-goaml-ltr-xlsx-v1` (XLSX), `cbl-psp-m-v1` (XLSX), `cbl-aml-q-v1` (XLSX), `cbl-aml-a-v1` (XLSX), and `cbl-incident-docx-v1` (DOCX). Each schema's Studio Drawer exposes 5 tabs: Overview (status, clone-as-new-version, promote via 202 `REGULATORY_REPORT_SCHEMA`), Definition (XSD/XLSX/DOCX editor and upload/download), Structure (compiled AST, XML element mapper, code-list translator, XLSX column mapper), Simulate (sample context and dry-run output preview), and Bindings (default and per-rule schema bindings via 202 `REPORTING_RULE_SCHEMA_BINDING`). All schema compilation, template analysis, simulation, and DOCX authoring run natively in `core-rs`.",
          keyInvariants: [
            "All 7 seeded baseline schemas start as `PROVISIONAL` and CANNOT be used for live filing (`REPORT_SCHEMA_NOT_CONFIRMED`) until promoted under four-eyes approval.",
            "Draft edits enforce optimistic revision locking (HTTP 409 on stale revision); promoted versions are immutable and must be cloned to create a new version.",
            "Malformed XSD or template definitions fail cleanly with a typed 4xx validation error without corrupting saved schema state.",
          ],
          guideRefs: ["b09-07", "b09-08"],
          academyRefs: ["m7", "l-m7-4"],
          watchOutFor: [
            "Because no official external FIU XSD or CBL Excel template is committed in this repository, the 7 baselines intentionally start as `PROVISIONAL`.",
            "Promoted schemas cannot be edited in place — always click Clone as New Version to make changes.",
          ],
        },
        checks: [
          {
            id: "act12-s03-c01",
            kind: "ROUTE",
            label: "Confirm all 7 CBL & goAML baseline schemas load in Reporting Studio",
            detail:
              "Verify every seeded XML, XLSX, and DOCX baseline contract appears with its format badge and `PROVISIONAL` status.",
            howTo: [
              "In the Admin Portal, open Compliance → Reporting Studio (`{{adminFront}}/aml/reporting-studio`).",
              "Verify all 7 baseline schemas are listed: `cbl-goaml-str-v1` (XML), `cbl-goaml-ltr-v1` (XML), `cbl-goaml-ltr-xlsx-v1` (XLSX), `cbl-psp-m-v1` (XLSX), `cbl-aml-q-v1` (XLSX), `cbl-aml-a-v1` (XLSX), and `cbl-incident-docx-v1` (DOCX).",
              "Confirm each displays a format badge (`XML`, `XLSX`, or `DOCX`), version number, and `PROVISIONAL` badge.",
            ],
            expectedOutcome:
              "All 7 CBL/goAML baseline schemas render cleanly with accurate format, version, and `PROVISIONAL` status badges.",
          },
          {
            id: "act12-s03-c02",
            kind: "DIALOG",
            label: "Walk through all 5 Studio Drawer tabs on cbl-goaml-str-v1",
            detail:
              "Inspect Overview, Definition, Structure, Simulate, and Bindings to verify the full schema authoring workspace loads without errors.",
            howTo: [
              "Click `cbl-goaml-str-v1` to open the Studio Drawer.",
              "Click through each of the 5 tabs in order: Overview (lifecycle metadata), Definition (XSD source), Structure (XML element mapper and code-list translator), Simulate (sample context & preview), and Bindings (default & per-rule bindings).",
              "Verify browser DevTools shows zero console errors across all 5 tabs.",
            ],
            expectedOutcome:
              "All 5 tabs render cleanly, showing the compiled XML structure, code lists, sample simulation context, and active bindings.",
          },
          {
            id: "act12-s03-c03",
            kind: "API",
            label: "Clone an XML schema draft and run native XSD compile & validation",
            detail:
              "Test compiling a valid XSD draft into a structured tree and verify malformed XML/XSD fails cleanly with a typed 4xx error.",
            howTo: [
              "In the Overview tab of `cbl-goaml-str-v1`, click Clone as New Version to create an editable draft.",
              "Switch to the Definition tab and click Compile / Validate to verify the valid XSD compiles into a clean element tree.",
              "Temporarily introduce a syntax typo (for example an unclosed XML tag), click Validate, and confirm `core-rs` returns a clear 4xx validation error without corrupting the saved schema; revert the typo afterward.",
            ],
            expectedOutcome:
              "Valid XSD compiles cleanly into the element AST; malformed definitions fail with a descriptive 4xx error and leave stored data intact.",
          },
          {
            id: "act12-s03-c04",
            kind: "DIALOG",
            label: "Analyze an XLSX workbook template and verify column mappings",
            detail:
              "Inspect an Excel baseline schema (`cbl-psp-m-v1` or `cbl-goaml-ltr-xlsx-v1`), analyze a template workbook, and preview mapped columns.",
            howTo: [
              "Open `cbl-psp-m-v1` (or `cbl-goaml-ltr-xlsx-v1`) in the Studio Drawer.",
              "Clone it as a draft if needed, then on the Definition/Structure tabs upload or re-analyze the XLSX template workbook.",
              "Inspect the Structure tab to verify sheet names and column mappings, then run Simulate to preview the generated workbook summary.",
            ],
            expectedOutcome:
              "`core-rs` analyzes the XLSX template natively, displays detected sheets and column mappings, and previews output cleanly.",
          },
          {
            id: "act12-s03-c05",
            kind: "TRANSCRIPT",
            label: "Verify the cbl-incident-docx-v1 Word narrative schema structure & simulation",
            detail:
              "Inspect the CBL Incident DOCX baseline's required narrative sections and run a sample simulation preview.",
            howTo: [
              "Open `cbl-incident-docx-v1` on `{{adminFront}}/aml/reporting-studio`.",
              "In the Structure tab, inspect the required incident narrative sections and tables.",
              "Switch to the Simulate tab, load the derived sample context, and run Simulate to verify the preview renders cleanly.",
            ],
            expectedOutcome:
              "The native DOCX authoring and sample-context simulation endpoints return the expected narrative sections and preview without errors.",
          },
          {
            id: "act12-s03-c06",
            kind: "UI_BUTTON",
            label: "Verify four-eyes governance on rule-to-schema bindings and schema promotion",
            detail:
              "Propose a rule binding and a schema promotion with safeguard confirmation, then approve them as an independent Checker.",
            howTo: [
              "In Window A (Maker), open the Bindings tab on a schema and propose a rule-to-schema binding (returns HTTP 202 `REPORTING_RULE_SCHEMA_BINDING`).",
              "On the Overview tab of a draft/provisional schema, click Promote to Confirmed, complete the Regulatory Report Safeguard Checklist (`sg-aml-report`), and submit (returns HTTP 202 `REGULATORY_REPORT_SCHEMA`).",
              "Switch to Window B (independent Checker) at `{{adminFront}}/approvals` and approve both requests to confirm they execute cleanly.",
            ],
            expectedOutcome:
              "Both binding updates and schema promotions queue HTTP 202 approvals instead of mutating live schemas directly, and execute cleanly when approved by a second admin.",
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
          status: "EXACT",
          note: "Baseline schema registry, XSD compile/validate/simulate, XLSX template analysis, sample-context derivation, DOCX authoring, and schema/binding approvals all run natively on `core-rs`.",
        },
      },
      {
        id: "act12-s04",
        actId: "act-12",
        sceneTitle: "Scene 12.4 · Regulatory Filing, Adapters & Incident Command",
        title: "Regulatory Reports Filing, External Adapters & Incident Command",
        narrative:
          "To close out the entire UAT story, you will take a regulatory report from narrative editing through on-demand encrypted XML/XLSX/DOCX generation, prove stale-output and provisional-schema safety blocks, configure an SSRF-pinned HTTPS Filing Adapter with a write-only encrypted secret, submit and acknowledge an approved filing, run a High-severity security incident through all 6 Incident Command tabs (including mandatory Postmortem before close), and verify automated LTR (>= 50,000.000 LYD) and periodic CBL report drafting.",
        portal: "admin-front",
        routePath: "/aml/reports",
        persona: "Compliance Analyst (COMPLIANCE) + MLRO (MLRO)",
        requiredAuthorities: ["aml.read_confidential", "aml:read", "aml:write"],
        estimatedMinutes: 35,
        beforeYouStart: [
          "Confirm your target environment is configured in UAT Studio's Run Settings and synthetic/showcase data is seeded (`cli-seed-synthetic-compact` / `cli-seed-case-showcase`) so draft reports and incidents exist.",
          "Open Window A to `{{adminFront}}` signed in as a provisioned Compliance Maker account and Window B (private/incognito) signed in as an independent MLRO Checker account.",
          "If you promoted a schema to `CONFIRMED` in Scene 12.3, keep its name handy so you can verify both provisional-schema refusal and confirmed-schema filing.",
        ],
        glossary: [
          {
            term: "STR & LTR",
            meaning:
              "Suspicious Transaction Report (filed when activity looks suspicious) and Large Transaction Report (automatically drafted when a single payment reaches or exceeds 50,000.000 LYD).",
          },
          {
            term: "Stale Output Invalidation",
            meaning:
              "A safeguard that automatically marks a previously generated XML/XLSX/DOCX file as `STALE` whenever someone edits the report narrative, forcing fresh regeneration before filing.",
          },
          {
            term: "SSRF IP Pinning",
            meaning:
              "Server-Side Request Forgery protection that resolves an external Filing Adapter's URL and blocks loopback (`127.0.0.1`), private network (`10.x`, `192.168.x`), and cloud metadata (`169.254.169.254`) addresses.",
          },
          {
            term: "Write-Only Encrypted Secret",
            meaning:
              "An adapter API key or auth token that is encrypted immediately upon save and NEVER returned in any subsequent `GET` API response or screen.",
          },
          {
            term: "Mandatory Incident Postmortem",
            meaning:
              "A rule enforced by the backend preventing any HIGH, CRITICAL, or security-flagged incident from being closed until its Postmortem tab is completed.",
          },
        ],
        learning: {
          whyItExists:
            "Catching suspicious activity or a major payment outage is legally unfinished until a hash-verified report is approved by the MLRO, delivered over a safe authenticated channel (or recorded manual portal submission), logged with a regulator receipt, and — for severe security incidents — closed with a full root-cause postmortem.",
          underTheHood:
            "On `/aml/reports`, editing a draft's narrative recomputes its payload SHA-256 and marks any prior generated file `STALE`. Calling `POST /v1/admin/aml/reports/:id/generate-output` renders XML, XLSX, or DOCX encrypted at rest on `core-rs`, and downloads verify the SHA-256 integrity hash. Filing refuses missing, stale, invalid, or `PROVISIONAL`-schema outputs. `/filing-adapters` manages `MANUAL` (default) and SSRF-pinned `HTTPS` adapters whose auth secrets are write-only encrypted and whose changes require 202 `FILING_ADAPTER` approval. `/incidents` provides 6 drawer tabs (Overview, Timeline, Responders, Actions, Communications, and mandatory Postmortem for High/Critical/security incidents) plus `POST /v1/admin/incidents/:id/report` to draft a CBL incident report. `RegulatoryReportWorker` automatically drafts monthly PSP-M, quarterly AML-Q, annual AML-A, and `>= 50,000.000 LYD` LTR reports, while `DeadlineWorker` enforces AML case SLAs and the 3-business-day regulatory filing SLA.",
          keyInvariants: [
            "Editing a report narrative after generating output marks the output `STALE`; filing refuses stale, missing, invalid, or `PROVISIONAL`-schema outputs.",
            "HTTPS Filing Adapters enforce SSRF IP pinning (blocking loopback/private/metadata IPs) and store auth secrets write-only encrypted (never echoed back).",
            "High-severity, Critical, and security incidents CANNOT close without a completed Postmortem.",
            "`RegulatoryReportWorker` auto-drafts LTRs at `>= 50,000.000 LYD` plus scheduled PSP-M, AML-Q, and AML-A reports without duplicating periods.",
          ],
          guideRefs: ["b09-07", "b09-08"],
          academyRefs: ["m7", "l-m7-4", "l-m7-5", "m9", "l-m9-1", "lab-runbook-drill"],
          watchOutFor: [
            "Always test SSRF rejection against both `http://127.0.0.1` and `http://169.254.169.254` on `/filing-adapters`.",
            "Even though schema and report approvals execute natively, a `PROVISIONAL` schema will still be blocked from live filing until promoted to `CONFIRMED`.",
          ],
        },
        checks: [
          {
            id: "act12-s04-c01",
            kind: "DIALOG",
            label: "Edit a draft regulatory report narrative and generate encrypted output on demand",
            detail:
              "Confirm editing narrative text marks prior outputs `STALE` and clicking Generate Output produces a fresh SHA-256-sealed XML/XLSX/DOCX file.",
            howTo: [
              "In Window A (`{{adminFront}}/aml/reports`), open a draft STR, LTR, or PSP-M report.",
              "Edit the narrative summary and save — if an older generated output existed, verify its status flips to `STALE`.",
              "Click Generate Output (calling `POST /v1/admin/aml/reports/:id/generate-output`) and wait for the fresh encrypted output with its new SHA-256 fingerprint to appear.",
            ],
            expectedOutcome:
              "`core-rs` invalidates stale outputs on narrative edits and generates a fresh encrypted XML/XLSX/DOCX output with a new SHA-256 checksum.",
          },
          {
            id: "act12-s04-c02",
            kind: "UI_BUTTON",
            label: "Download hash-verified output, verify PROVISIONAL refusal & request MLRO approval",
            detail:
              "Download the generated file, prove a `PROVISIONAL`-schema report cannot be filed, and queue approval for a `CONFIRMED`-schema report.",
            howTo: [
              "Click Download on the newly generated output and confirm the XML, XLSX, or DOCX file opens cleanly.",
              "On a report linked to a `PROVISIONAL` schema, attempt to request filing/submit and verify the backend refuses with `REPORT_SCHEMA_NOT_CONFIRMED`.",
              "On a report linked to a `CONFIRMED` schema (promoted in Scene 12.3), click Request Approval, complete the Regulatory Report Safeguard Checklist (`sg-aml-report`), and submit (HTTP 202 `REGULATORY_REPORT`).",
              "Switch to Window B (independent Checker/MLRO) at `{{adminFront}}/approvals` and approve the `REGULATORY_REPORT` request.",
            ],
            expectedOutcome:
              "Download streams decrypted output verified against its SHA-256; provisional schemas fail with `REPORT_SCHEMA_NOT_CONFIRMED`; confirmed reports queue 202 approval and transition to `APPROVED` once checked.",
          },
          {
            id: "act12-s04-c03",
            kind: "ROUTE",
            label: "Configure Filing Adapters and prove SSRF blocking & write-only secret storage",
            detail:
              "Inspect the default Manual adapter, prove private/metadata URLs are blocked by SSRF pinning, and verify auth secrets are never echoed on GET.",
            howTo: [
              "Navigate to Compliance → Filing Adapters (`{{adminFront}}/filing-adapters`) and confirm the default `MANUAL` adapter is present.",
              "Click New Adapter, choose HTTPS, and first try saving `https://127.0.0.1:8443/submit` and `http://169.254.169.254/latest/meta-data/` — confirm both are blocked by SSRF validation.",
              "Now enter a valid public HTTPS endpoint (for example `https://fiu-sandbox.example.ly/api/v1/filings`) and an auth secret (for example `uat-secret-token-999`), and submit (queues 202 `FILING_ADAPTER` approval).",
              "Inspect the `GET /v1/admin/filing-adapters` response in DevTools Network tab to confirm `uat-secret-token-999` is NEVER returned.",
            ],
            expectedOutcome:
              "Loopback/private/link-local URLs are rejected by SSRF pinning, secrets are stored write-only encrypted (masked/omitted on read), and adapter activation queues HTTP 202 `FILING_ADAPTER` approval.",
          },
          {
            id: "act12-s04-c04",
            kind: "UI_BUTTON",
            label: "Submit an approved report and record regulator acknowledgement",
            detail:
              "Take an `APPROVED` report through Submit and Acknowledge with safeguard confirmation and receipt reference tracking.",
            howTo: [
              "Return to `{{adminFront}}/aml/reports` and open your `APPROVED` report.",
              "Complete `sg-aml-report`, select the `MANUAL` adapter (or an approved adapter), and click Submit.",
              "Confirm status transitions to `SUBMITTED`, then click Record Acknowledgement and enter a regulator receipt reference (for example `CBL-FIU-ACK-2026-0042`).",
              "Verify status advances to `ACKNOWLEDGED` and check `/audit-logs` for the immutable filing trail.",
            ],
            expectedOutcome:
              "The report transitions cleanly `APPROVED → SUBMITTED → ACKNOWLEDGED` with receipt metadata and full audit history.",
          },
          {
            id: "act12-s04-c05",
            kind: "DIALOG",
            label: "Run a High/Security Incident through all 6 tabs, mandatory Postmortem & CBL report draft",
            detail:
              "Verify Incident Command blocks closing a High/Security incident without a Postmortem and drafts a CBL Incident report linked to `cbl-incident-docx-v1`.",
            howTo: [
              "Navigate to Compliance/Security → Incidents (`{{adminFront}}/incidents`) and open (or create) a `HIGH` severity security incident.",
              "Try closing the incident BEFORE filling out the Postmortem tab and confirm the backend blocks closure.",
              "Fill in all 6 drawer tabs: Overview, Timeline, Responders, Actions, Communications, and Postmortem (root cause, impact, remediation).",
              "Click Generate Regulatory Report (calling `POST /v1/admin/incidents/:id/report`), then confirm a new CBL `INC` draft linked to `cbl-incident-docx-v1` appears on `/aml/reports`, and verify closing the incident now succeeds.",
            ],
            expectedOutcome:
              "All 6 tabs persist cleanly, High/Security incidents require a completed Postmortem before closing, and Generate Regulatory Report creates a CBL `INC` draft linked to `cbl-incident-docx-v1`.",
          },
          {
            id: "act12-s04-c06",
            kind: "WORKER",
            label: "Verify automated PSP-M/AML-Q/AML-A/LTR (>= 50k LYD) drafting & 3-day filing SLAs",
            detail:
              "Confirm `RegulatoryReportWorker` drafts periodic and high-value LTR reports without duplicates and `DeadlineWorker` enforces 3-business-day filing deadlines.",
            howTo: [
              "From your operator workstation / repo checkout, run the regulatory worker test suite command below to verify automatic drafting of PSP-M, AML-Q, AML-A, and `>= 50,000.000 LYD` LTR reports plus `DeadlineWorker` AML case and 3-business-day filing SLAs.",
              "Optionally check `/aml/reports` for auto-drafted periodic or LTR rows from seeded synthetic data.",
            ],
            command:
              "cd backend-rs && cargo test --workspace regulatory_report",
            expectedOutcome:
              "`RegulatoryReportWorker` auto-drafts all four report types without duplicates, and `DeadlineWorker` enforces AML case SLAs and 3-business-day filing reminders/escalations across Libyan business days.",
          },
          {
            id: "act12-s04-c07",
            kind: "PARITY",
            label: "Verify complete native regulatory filing, incident & adapter contract on core-rs",
            detail:
              "Confirm on-demand output generation, worker baseline rendering, Incident Command, and filing approvals all pass end-to-end.",
            howTo: [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the deployed `core-rs` binary's `routes check` command below to verify route-policy compliance.",
              "From your operator workstation / repo checkout, run `cd backend-rs && cargo test -p pg-compliance` and verify all tests pass for on-demand output generation, worker baseline rendering, Incident Command, Filing Adapters, and approvals.",
            ],
            command:
              "# 1. On the deployed server (ssh <user>@{{serverHost}}):\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nsudo \"$CORE_BIN\" routes check\n\n# 2. From your operator workstation / repo checkout:\ncd backend-rs && cargo test -p pg-compliance",
            expectedOutcome:
              "Route policy checks and all `pg-compliance` tests pass on `core-rs` with hash-verified outputs, native approvals, and zero corrupt state.",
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
          status: "EXACT",
          note: "Incident Command, Filing Adapter SSRF IP pinning and write-only secret storage, AML/regulatory deadlines, on-demand encrypted output generation, scheduled baseline rendering, and `REGULATORY_REPORT` / `FILING_ADAPTER` approvals all run natively on `core-rs`.",
        },
      },
    ],
  },
];
