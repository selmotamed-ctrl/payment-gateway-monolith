import type { Term } from "./types.ts";

// Transcribed verbatim from design/16-uat-redesign/build/data/terms.md (199 rows).
export const TERMS: Term[] = [
  {
    "term": "Payment gateway",
    "short": "Platform that safely moves money between buyer, shop, bank",
    "full": "The product: takes a payer's request from a shop, routes it through a chosen provider, records the outcome, keeps double-entry books and enforces money and security rules.",
    "ref": "backend-rs/bins/core-rs/src/main.rs; backend-rs/crates/pg-guard/src/pipeline.rs"
  },
  {
    "term": "Buyer (payer)",
    "short": "Person paying for something at checkout",
    "full": "The customer on the checkout page; sees the shop's name, amount, rails and status, never internal secrets.",
    "ref": "backend-rs/bins/core-rs/src/routes/checkout/service.rs; checkout-front/src/pages/pay/[linkKey]/index.tsx"
  },
  {
    "term": "Merchant (shop)",
    "short": "Business that receives the buyer's money",
    "full": "A merchant account with wallet, application, users and onboarding/KYB status.",
    "ref": "backend-rs/db/schema-snapshot.sql (merchants); backend-rs/crates/pg-types/src/generated/enums.rs (MerchantStatus)"
  },
  {
    "term": "Provider (bank / rail)",
    "short": "External service that actually moves the money",
    "full": "A payment provider family (for example Edfali) that receives requests and returns outcomes; locally played by Fake Rails.",
    "ref": "provider-contracts/*/v1/manifest.json; backend-rs/crates/pg-flow-engine/src/step.rs"
  },
  {
    "term": "Rail",
    "short": "One payment method a buyer can choose",
    "full": "A configured payment channel (for example Edfali or Sadad) linked to a gateway and shown at checkout.",
    "ref": "backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs"
  },
  {
    "term": "Gateway",
    "short": "Configured connection to one provider family",
    "full": "A gateway record with versions, environments, credentials, flows and health; one provider family can have versions.",
    "ref": "backend-rs/db/schema-snapshot.sql (gateways); enums.rs (GatewayStatus)"
  },
  {
    "term": "Route",
    "short": "Active path from one rail to one gateway",
    "full": "A rail_routes row deciding whether a rail is offered, ranked, capped and healthy for a scope.",
    "ref": "backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs; crates/pg-flow-engine/src/selector.rs"
  },
  {
    "term": "Provider policy",
    "short": "Rules deciding which provider type may run where",
    "full": "Four checks (deployment environment, execution plane, provider source, provider environment) that block emulated or official-sandbox providers in the wrong place.",
    "ref": "backend-rs/crates/pg-provider-policy/src/lib.rs:228-268,377-427"
  },
  {
    "term": "Emulated provider",
    "short": "Fake provider that never touches real money",
    "full": "A provider family implemented by Fake Rails, marked EMULATED_FAKE_RAILS / EMULATOR.",
    "ref": "backend-rs/crates/pg-provider-policy/src/lib.rs; bins/core-rs/src/seed/sandbox_providers.rs"
  },
  {
    "term": "Official provider",
    "short": "Real external bank or wallet provider",
    "full": "A real provider connection; local deployment uses none. Official sandbox/testing-server support is policy-gated.",
    "ref": "backend-rs/crates/pg-provider-policy/src/lib.rs"
  },
  {
    "term": "Fake Rails",
    "short": "Local pretend bank used for safe testing",
    "full": "The Rust emulator (fake-rails-rs) with 20 provider contracts, accounts, holds, clearing, statements, webhooks and failure injection.",
    "ref": "backend-rs/bins/fake-rails-rs/src/*"
  },
  {
    "term": "Sandbox plane",
    "short": "Separate copy of the gateway for safe practice",
    "full": "Second core on port 4005 with its own database payment_gateway_sandbox; links begin sbx_; never shares Live rows.",
    "ref": "backend-rs/bins/core-rs/src/security/plane_fence.rs; migration 20261113120000_v38_sandbox_execution_plane"
  },
  {
    "term": "Live plane",
    "short": "Real-product plane holding real test data",
    "full": "Main core on port 4000 and database payment_gateway_monolith; UAT uses test data here and never real money.",
    "ref": "backend-rs/bins/core-rs/src/security/plane_fence.rs"
  },
  {
    "term": "Testing server",
    "short": "Non-production host allowed to use emulators on Live",
    "full": "A deployment marker plus signed attestation allowing emulated providers on the Live plane for testing only; banned in production.",
    "ref": "backend-rs/bins/core-rs/src/config.rs:240-308; crates/pg-provider-policy/src/lib.rs"
  },
  {
    "term": "Test server",
    "short": "Non-production machine for all UAT actions",
    "full": "This local single-host deployment (127.0.0.1 roles); never production, never real cards or money.",
    "ref": "deploy/deploy.local.env"
  },
  {
    "term": "Admin portal",
    "short": "Staff web app for operating the gateway",
    "full": "Vue 3 admin SPA at http://127.0.0.1:8080/, backed by admin-edge /api/v1/admin/*.",
    "ref": "admin-front/src/router/index.ts; backend-rs/bins/admin-edge/src/routes.rs"
  },
  {
    "term": "Merchant portal",
    "short": "Shop owner's web app for links and money",
    "full": "Merchant SPA at http://127.0.0.1:8085/ (public alias :8082), backed by merchant-edge /api/v1/merchant/*.",
    "ref": "merchant-front/src/router/index.ts"
  },
  {
    "term": "Checkout portal",
    "short": "Public page where a buyer pays",
    "full": "Payer SPA at http://127.0.0.1:8083/pay/<linkKey> and /pay/status (LAN alias :8086), backed by checkout-edge.",
    "ref": "checkout-front/src/router/index.ts"
  },
  {
    "term": "Fake Rails portal",
    "short": "Tester web app for the pretend bank",
    "full": "SPA at https://127.0.0.1:8447/ for viewing providers, transactions, accounts, scenarios and webhooks.",
    "ref": "fake-rails-front/src/router/index.ts; fake-rails-rs/src/portal.rs"
  },
  {
    "term": "UAT Studio",
    "short": "Guided test walkthrough and preparation helper",
    "full": "Standalone Bun app on port 5299 (nginx 8448 basic auth) with this Part Wall UAT and Data Lab.",
    "ref": "uat-studio/server/index.ts (to be rebuilt)"
  },
  {
    "term": "Data Lab",
    "short": "Quick preparation actions on the test server",
    "full": "Server-side preparation actions that create/reset test data or set a bank fault; replaces preparation only, never the behaviour under test.",
    "ref": "uat-studio/server/datalab/* (Phase 4)"
  },
  {
    "term": "Server credential",
    "short": "Secret file read by UAT server at runtime",
    "full": "A systemd LoadCredential file (uppercase id, lowercase filename) the UAT server reads without exposing it to the browser.",
    "ref": "uat-studio/server/credentials.ts (Phase 4); pg-deploy-plan/src/systemd.rs"
  },
  {
    "term": "Maildev / mail sink",
    "short": "Local inbox that catches test emails",
    "full": "Loopback SMTP sink on 1025 with web inbox on 1080; captures sign-in codes and notices in memory.",
    "ref": "scripts/local-mail-sink.py; pg-workers/src/lifecycle_workers/notification.rs"
  },
  {
    "term": "Admin edge",
    "short": "Server layer that checks staff requests first",
    "full": "BFF validating /api/v1/admin/* and forwarding allowed requests to core with a staff session.",
    "ref": "backend-rs/bins/admin-edge/src/routes.rs; dispatch.rs"
  },
  {
    "term": "Merchant edge",
    "short": "Server layer that checks merchant requests first",
    "full": "BFF for /api/v1/merchant/* and token-only /api/v1/merchant/external/*.",
    "ref": "backend-rs/bins/merchant-edge/src/routes.rs"
  },
  {
    "term": "Checkout edge",
    "short": "Public server layer for payers",
    "full": "BFF for /api/v1/pay/*, /api/v1/return/* and inbound callbacks.",
    "ref": "backend-rs/bins/checkout-edge/src/routes.rs"
  },
  {
    "term": "Core service",
    "short": "Main Rust server that enforces all rules",
    "full": "core-rs on mTLS 4000/4005; owns database rules, routes, ledger, workers and money paths.",
    "ref": "backend-rs/bins/core-rs/src/main.rs"
  },
  {
    "term": "Payment link",
    "short": "Reusable request for a fixed amount of money",
    "full": "A payment_links row with public key, amount, currency, wallet/application and state; opens the checkout page.",
    "ref": "schema-snapshot.sql (payment_links); core-rs/src/routes/merchant/commerce.rs"
  },
  {
    "term": "Link key",
    "short": "Public identifier printed on a payment link",
    "full": "payment_links.key used in /pay/<key>; sbx_ prefix means Sandbox.",
    "ref": "core-rs/src/routes/checkout/initiate_writes.rs:877-929"
  },
  {
    "term": "Application",
    "short": "Shop's named software integration for API access",
    "full": "Application owned by a merchant, linked to a wallet, with status and optional restrictions.",
    "ref": "schema-snapshot.sql (applications); enums.rs (ApplicationStatus)"
  },
  {
    "term": "Wallet",
    "short": "Shop's money account inside the gateway",
    "full": "Merchant wallet tied to a MERCHANT_WALLET GL account and one currency.",
    "ref": "schema-snapshot.sql (wallets); enums.rs (WalletStatus)"
  },
  {
    "term": "Payment attempt",
    "short": "One try by a buyer to pay a link",
    "full": "A payment_attempts row with UUID, reference and status; every retry or second buyer creates another attempt.",
    "ref": "schema-snapshot.sql (payment_attempts); checkout/confirm_writes.rs"
  },
  {
    "term": "Attempt reference",
    "short": "Human-readable name of one payment try",
    "full": "The PA-... reference used in messages, return links and search; unique per attempt.",
    "ref": "core-rs/src/routes/checkout/confirm_writes.rs"
  },
  {
    "term": "Attempt token",
    "short": "Capability value naming an attempt on return",
    "full": "The reference used in /return/<attemptToken> and the status page to look up an attempt.",
    "ref": "checkout/confirm_writes.rs:1978-2030; checkout-edge/src/service.rs"
  },
  {
    "term": "Idempotency key",
    "short": "Caller's unique name for one request",
    "full": "A string that lets a repeated initiate/confirm return the original result instead of charging twice.",
    "ref": "checkout/initiate_writes.rs:593-643; confirm_writes.rs:576-629"
  },
  {
    "term": "Attempt group",
    "short": "Container that allows only one winning try",
    "full": "Groups attempts for one payment intent; a unique constraint allows one succeeded attempt per group.",
    "ref": "schema-snapshot.sql (attempt_groups_single_success)"
  },
  {
    "term": "CREATED",
    "short": "Attempt exists but nothing sent yet",
    "full": "Initial attempt status after guards pass; held attempts may carry AML_HOLD.",
    "ref": "crates/pg-domain-flow/src/status.rs:20-35"
  },
  {
    "term": "AWAITING_CUSTOMER",
    "short": "Waiting for the buyer to enter OTP or approve",
    "full": "Attempt status while the payer must act (for example enter OTP).",
    "ref": "pg-domain-flow/src/status.rs; pg-flow-engine/src/step.rs"
  },
  {
    "term": "VERIFYING",
    "short": "Asking the bank whether the payment settled",
    "full": "Attempt status while a status inquiry or verification is running.",
    "ref": "pg-domain-flow/src/status.rs; transition.rs:34-130"
  },
  {
    "term": "UNKNOWN",
    "short": "We do not know if money moved yet",
    "full": "Attempt status after a money step times out or returns an ambiguous answer; never retried automatically, resolved by inquiry or operator.",
    "ref": "pg-flow-engine/src/step.rs:9-12; pg-workers/src/poll.rs:8-10,46-47"
  },
  {
    "term": "SUCCEEDED",
    "short": "Money was captured and booked exactly once",
    "full": "Terminal success status after finalization; creates one balanced journal entry and marks the link slot used.",
    "ref": "pg-flow-engine/src/finalize.rs:1-25; status.rs:102-113"
  },
  {
    "term": "FAILED",
    "short": "Provider refused or payment could not complete",
    "full": "Terminal failure status; late success can still be booked through late-success handling.",
    "ref": "pg-domain-flow/src/transition.rs:34-130; pg-flow-engine/src/finalize.rs"
  },
  {
    "term": "EXPIRED",
    "short": "Payment session ran out before completion",
    "full": "Terminal/expirable status set by expiry rules; may still become SUCCEEDED via late success.",
    "ref": "pg-workers/src/remaining_workers/expiry.rs"
  },
  {
    "term": "CANCELLED",
    "short": "Buyer or merchant stopped the attempt",
    "full": "Terminal status with no allowed outgoing transitions.",
    "ref": "pg-domain-flow/src/transition.rs:34-130"
  },
  {
    "term": "PARTIALLY_REFUNDED",
    "short": "Some, not all, of the captured money returned",
    "full": "Status after a partial refund; can move to REFUNDED or DISPUTED.",
    "ref": "pg-domain-flow/src/status.rs; schema-snapshot.sql"
  },
  {
    "term": "REFUNDED",
    "short": "All captured money was returned",
    "full": "Terminal status after a full refund.",
    "ref": "pg-domain-flow/src/status.rs"
  },
  {
    "term": "DISPUTED",
    "short": "Buyer's bank opened a chargeback case",
    "full": "Status while a dispute/chargeback is open with evidence deadlines and reserve rules.",
    "ref": "schema-snapshot.sql (disputes); pg-gov-exec/src/finance.rs"
  },
  {
    "term": "Substatus",
    "short": "Extra label explaining a status in more detail",
    "full": "A finer label on an attempt such as AML_HOLD, AML_VOID, SUSPENSE_SETTLEMENT, FINALIZING, OPERATOR_RESOLVED_SUCCEEDED, OPERATOR_RESOLVED_FAILED.",
    "ref": "pg-domain-flow/src/status.rs:293-345"
  },
  {
    "term": "FINALIZING",
    "short": "Temporary mark that one booking is in progress",
    "full": "The single-writer substatus set while finalization claims the attempt; blocks a second booking.",
    "ref": "pg-flow-engine/src/finalize.rs; status.rs"
  },
  {
    "term": "Finalize",
    "short": "Book the payment once as succeeded and mark slot used",
    "full": "The single-writer transaction that claims the attempt, commits the link slot, posts the balanced journal and writes SUCCEEDED exactly once.",
    "ref": "pg-flow-engine/src/finalize.rs:1-25,112-175"
  },
  {
    "term": "AML_HOLD",
    "short": "Compliance has paused this payment for review",
    "full": "Attempt substatus keeping the slot while a confidential AML case is investigated; blocks finalize until release/void.",
    "ref": "pg-guard/src/pipeline.rs:33-45,1130; status.rs:293-345"
  },
  {
    "term": "AML_VOID",
    "short": "Compliance rejected the payment and voided it",
    "full": "Substatus after an AML hold is rejected/voided through governance.",
    "ref": "pg-gov-exec/src/finance.rs:2406-2490,2567-2778"
  },
  {
    "term": "SUSPENSE_SETTLEMENT",
    "short": "Money arrived after the slot was already used",
    "full": "Substatus for a late success that cannot be credited normally and needs a refund draft and P1 case.",
    "ref": "pg-flow-engine/src/finalize.rs; status.rs"
  },
  {
    "term": "Guard pipeline",
    "short": "Ordered safety checks before a payment starts",
    "full": "The 22-stage transaction checking link, statuses, screening, AML, velocity, limits and reserving the slot before creating an attempt.",
    "ref": "pg-guard/src/pipeline.rs:1-45"
  },
  {
    "term": "Flow",
    "short": "Bank conversation script for one gateway",
    "full": "A versioned set of phases and steps (HTTP, compute, render, wait, assert, branch) describing how to talk to a provider.",
    "ref": "pg-flow-engine/src/lib.rs:1-60; schema-snapshot.sql (flows, flow_steps)"
  },
  {
    "term": "Flow phase",
    "short": "Named section of the bank conversation",
    "full": "One of CREDENTIAL_CHECK, PRE_INITIATE, INITIATE, SUBMIT, VERIFY, CANCEL, REFUND, VOID, CAPTURE, SETTLEMENT_FETCH.",
    "ref": "pg-types/src/generated/enums.rs:2083-2152"
  },
  {
    "term": "VERIFY phase",
    "short": "Flow phase that asks the bank for the payment result",
    "full": "The inquiry phase sent later to the provider; a verified provider answer is required before finalize.",
    "ref": "pg-flow-engine/src/engine.rs (run_inquire); enums.rs"
  },
  {
    "term": "Step timeout",
    "short": "Maximum wait before a bank step is unknown",
    "full": "Per-step duration limit; money steps never retry and become UNKNOWN on timeout/5xx/missing output.",
    "ref": "pg-flow-engine/src/step.rs:9-12,1058,1623-1637"
  },
  {
    "term": "TTL",
    "short": "Time to live: how long a value or wait stays valid",
    "full": "Maximum age or lifetime of a token, scenario fault, cache entry or step wait; after it expires the value stops applying.",
    "ref": "pg-flow-engine/src/step.rs; fake-rails-rs/src/chaos.rs"
  },
  {
    "term": "Canonical status",
    "short": "Gateway's single normalized provider answer",
    "full": "The gateway's own result (AWAITING_CUSTOMER, VERIFYING, SUCCEEDED, FAILED, UNKNOWN) mapped from a provider response.",
    "ref": "pg-types/src/generated/enums.rs:2563-2607; status.rs"
  },
  {
    "term": "canonicalError",
    "short": "Machine-readable reason stored on an unresolved attempt",
    "full": "The canonical error string on the attempt (for example MISSING_REQUIRED_OUTPUT: status, provider_reference); shown as canonical_error in the database.",
    "ref": "pg-flow-engine/src/step.rs:630-662; checkout/confirm_writes.rs"
  },
  {
    "term": "Provider reference",
    "short": "Bank's own identifier for the transaction",
    "full": "The identifier the provider returns for one payment (for example FK-EDFALI-...), stored on the attempt and Fake Rails transaction.",
    "ref": "pg-flow-engine/src/step.rs; fake-rails-rs/src/portal.rs"
  },
  {
    "term": "Double-entry ledger",
    "short": "Bookkeeping where every line has an equal opposite line",
    "full": "Journal entries contain balanced debit/credit lines in NUMERIC(18,4); the system equation must net to zero.",
    "ref": "pg-ledger/src/poster.rs:1-18,107-128; pg-ledger/src/lib.rs:1-40"
  },
  {
    "term": "Journal entry",
    "short": "One balanced money event in the books",
    "full": "A journal_entries row pointing to a business reference (attempt, refund or cash-out) plus its journal lines.",
    "ref": "schema-snapshot.sql (journal_entries); pg-domain-ledger/src/lib.rs"
  },
  {
    "term": "Journal line",
    "short": "One debit or credit inside a journal entry",
    "full": "A journal_lines row with account, direction and 4-decimal amount; append-only.",
    "ref": "schema-snapshot.sql (journal_lines); migration 20261105090000_append_only_ledger_guards"
  },
  {
    "term": "GL account",
    "short": "Named bucket where the books keep money",
    "full": "A general-ledger account of one of 11 types (treasury, merchant wallet, suspense or income).",
    "ref": "pg-types/src/generated/enums.rs:438-603; schema-snapshot.sql (gl_accounts)"
  },
  {
    "term": "Shard",
    "short": "Parallel slice of one ledger account",
    "full": "A gl_account_shards row holding sequence and balance for a slice; wallet debits use shard 0.",
    "ref": "core-rs/src/routes/admin_ledger.rs; pg-ledger/src/poster.rs"
  },
  {
    "term": "Checkpoint",
    "short": "Proof of a shard's balance at one sequence",
    "full": "Per-shard snapshot row proving gapless sequence parity; checked by workers and the invariant gate.",
    "ref": "pg-workers/src/platform_workers/checkpoint.rs"
  },
  {
    "term": "Invariant check",
    "short": "Server test that books still balance",
    "full": "Read-only check that journal lines balance, shard sums match journal and no gaps exist.",
    "ref": "core-rs/src/routes/admin_ledger.rs; pg-workers/src/platform_workers/ledger.rs"
  },
  {
    "term": "Append-only",
    "short": "Rows can be added but never edited or deleted",
    "full": "Database triggers block UPDATE/DELETE/TRUNCATE on ledger and audit rows; maintenance has a named bypass only for migrations and retention.",
    "ref": "migration 20261105090000_append_only_ledger_guards"
  },
  {
    "term": "Commission",
    "short": "Gateway's fee for processing a payment",
    "full": "Platform fee from a commission profile (flat/percentage/tiered), posted as income with fee-bearing rules.",
    "ref": "pg-types/src/generated/enums.rs; pg-gov-exec/src/commerce.rs"
  },
  {
    "term": "Fee bearer",
    "short": "Who pays the service fee",
    "full": "Choice of merchant absorbing fee or buyer paying surcharge; stored on link/attempt.",
    "ref": "enums.rs (FeeBearer); checkout/service.rs"
  },
  {
    "term": "Surcharge",
    "short": "Extra amount added for the payer",
    "full": "Buyer-paid fee added to total charged when fee bearer is buyer.",
    "ref": "schema-snapshot.sql (payment_attempts.surcharge_amount)"
  },
  {
    "term": "Settlement",
    "short": "Moving cleared money into the merchant's wallet",
    "full": "Final accounting leg after capture (clearing to merchant wallet and fees), with projections and reconciliation.",
    "ref": "pg-flow-engine/src/finalize.rs; core-rs/src/routes/admin_ledger.rs"
  },
  {
    "term": "Reconciliation",
    "short": "Comparing our records with a bank statement",
    "full": "Uploading/parsing a statement and matching each line to local attempts, flagging mismatches and missing items.",
    "ref": "pg-domain-recon/src/lib.rs; core-rs/src/routes/admin_reconciliation.rs"
  },
  {
    "term": "Statement source",
    "short": "Configured place to fetch statements from",
    "full": "A reconciliation source (API/SFTP/UPLOAD) with optional cron schedule and format.",
    "ref": "core-rs/src/routes/admin_reconciliation.rs"
  },
  {
    "term": "Statement run",
    "short": "One import attempt of a statement file",
    "full": "A reconciliation_runs row holding file metadata, totals and item results.",
    "ref": "schema-snapshot.sql (reconciliation_runs, reconciliation_items)"
  },
  {
    "term": "Refund",
    "short": "Returning captured money to the buyer",
    "full": "Governance-executed adjustment or gateway refund reversing the payment entry proportionally or fully.",
    "ref": "pg-gov-exec/src/finance.rs; checkout/confirm_writes.rs"
  },
  {
    "term": "Cash-out",
    "short": "Merchant asks to withdraw wallet money",
    "full": "A payout request passing maker-checker/review and posting treasury legs in wallet currency.",
    "ref": "core-rs/src/routes/admin_cashouts.rs; pg-gov-exec/src/finance.rs"
  },
  {
    "term": "Adjustment",
    "short": "Manual ledger correction or chargeback posting",
    "full": "An administered debit/credit (chargeback/refund/correction/cashout subtraction) with state machine and approval.",
    "ref": "schema-snapshot.sql (adjustments); pg-gov-exec/src/finance.rs"
  },
  {
    "term": "Dispute / chargeback",
    "short": "Buyer's bank challenges a payment",
    "full": "Case with evidence deadlines, attachments, reserve postings and WON/LOST outcomes.",
    "ref": "schema-snapshot.sql (disputes); pg-gov-exec/src/finance.rs"
  },
  {
    "term": "Operator case",
    "short": "Staff work ticket for an operational problem",
    "full": "Typed, referenced case (CASE-YYYY-#####) with priority, SLA, timeline, links and resolution code.",
    "ref": "admin_operations/operator_cases.rs; pg-workers/src/cases.rs"
  },
  {
    "term": "Case type",
    "short": "Catalog name of an operator problem",
    "full": "Code-owned type (for example ATTEMPT_UNKNOWN, BACKUP_FAILED, ROUTE_HEALTH) with confidentiality and allowed actions.",
    "ref": "admin_operations/operator_cases.rs:5-11,100-180"
  },
  {
    "term": "SLA",
    "short": "Agreed time to respond or finish",
    "full": "Deadline attached to a case/approval/join request, measured in Libya business time by DeadlineWorker.",
    "ref": "pg-workers/src/lifecycle_workers/deadline.rs:1-12"
  },
  {
    "term": "Approval",
    "short": "Permission slip that a second person must check",
    "full": "Maker-checker request for a governed subject; one open request per subject, checker matches domain role and differs from maker.",
    "ref": "pg-domain-gov/src/approval.rs:224-330; subject.rs:119-162"
  },
  {
    "term": "Maker",
    "short": "Person who proposes a change",
    "full": "First actor who creates an approval request; cannot approve their own request.",
    "ref": "pg-domain-gov/src/approval.rs:224-330"
  },
  {
    "term": "Checker",
    "short": "Different person who approves the change",
    "full": "User with the allowed role/checker flag who executes an approval; maker ≠ checker enforced server-side.",
    "ref": "pg-domain-gov/src/approval.rs"
  },
  {
    "term": "Four-eyes",
    "short": "Rule that two different people must agree",
    "full": "Maker-checker principle; one person cannot both propose and approve.",
    "ref": "pg-domain-gov/src/approval.rs:224-330"
  },
  {
    "term": "Audit log",
    "short": "Permanent record of who did what",
    "full": "Append-only audit_log rows shipped to the audit database and anchored in a hash chain.",
    "ref": "migration 20261105090000_append_only_ledger_guards; pg-workers/src/lifecycle_workers/audit_shipper.rs"
  },
  {
    "term": "Audit anchor",
    "short": "Daily signed proof of the audit chain",
    "full": "HMAC-signed checkpoint stored in append-only audit_chain_anchors after verifying the chain segment.",
    "ref": "migration 20261109180000_audit_chain_anchors; compliance_workers/audit_chain_anchor.rs"
  },
  {
    "term": "AML",
    "short": "Anti-money-laundering checks and controls that stop dirty money",
    "full": "Rules, screening, confidential cases and reporting that detect and stop suspicious money movement.",
    "ref": "pg-guard/src/aml.rs:1-10,83-111; core-rs/src/routes/admin_aml.rs"
  },
  {
    "term": "Screening",
    "short": "Checking a person or merchant against lists",
    "full": "Comparing subject names against sanctions/PEP/adverse-media/watchlists and recording a disposition.",
    "ref": "core-rs/src/routes/admin_aml.rs; enums.rs:3802-4051"
  },
  {
    "term": "Confidential AML data",
    "short": "Sensitive AML case data limited to compliance roles",
    "full": "AML cases/reports/evidence visible only with COMPLIANCE/MLRO/aml:read/aml:write; hidden from other staff and merchants and never tipped off.",
    "ref": "core-rs/src/routes/admin_aml.rs:1-15,334-363; pg-domain-comms/src/tipping_off.rs:66-84,146-205"
  },
  {
    "term": "Tipping-off guard",
    "short": "Rule stopping us telling a suspect they are reported",
    "full": "Blocks AML confidentiality markers and notices from reaching merchants and customers.",
    "ref": "pg-domain-comms/src/tipping_off.rs:66-84,146-205"
  },
  {
    "term": "AML case",
    "short": "Confidential compliance investigation for one subject",
    "full": "An aml_cases row tied to an attempt/screening/rule with states OPEN/IN_REVIEW/PENDING_CHECKER/RELEASED/REJECTED_VOID/ESCALATED_STR.",
    "ref": "enums.rs:808-862; schema-snapshot.sql (aml_cases)"
  },
  {
    "term": "MLRO",
    "short": "Most senior compliance officer role",
    "full": "Role MLRO with AML write/release/report approve authorities; checker.",
    "ref": "core-rs/src/cli/admin.rs:65-188"
  },
  {
    "term": "COMPLIANCE",
    "short": "Staff role that reviews compliance and AML",
    "full": "Role COMPLIANCE with compliance/AML/KYB/report review authorities; checker.",
    "ref": "core-rs/src/cli/admin.rs:65-188"
  },
  {
    "term": "OPERATOR",
    "short": "Staff role for routine payment operations",
    "full": "Role OPERATOR handles attempts/cases/KYB reads but has no AML confidential authority; maker only.",
    "ref": "core-rs/src/cli/admin.rs:65-188"
  },
  {
    "term": "GATEWAY_ADMIN",
    "short": "Staff role managing gateways and settings",
    "full": "Role with gateway/credential/settings/sandbox/read-report authorities; maker.",
    "ref": "core-rs/src/cli/admin.rs:65-188"
  },
  {
    "term": "SECURITY_ADMIN",
    "short": "Staff role for users, roles and security",
    "full": "Role managing security/credentials/settings/storage/roles; maker and checker.",
    "ref": "core-rs/src/cli/admin.rs:65-188"
  },
  {
    "term": "FINANCE",
    "short": "Staff role for money operations",
    "full": "Role with finance/cashout/reconciliation/commission/velocity authorities; checker.",
    "ref": "core-rs/src/cli/admin.rs:65-188"
  },
  {
    "term": "SUPPORT",
    "short": "Read-mostly staff role that helps merchants",
    "full": "Role with merchant/attempt/case read and report run; neither maker nor checker.",
    "ref": "core-rs/src/cli/admin.rs:65-188"
  },
  {
    "term": "Authority",
    "short": "Named permission a role or user carries",
    "full": "A key such as merchant:write or aml.read_confidential checked by core; edge checks are advisory.",
    "ref": "pg-domain-auth/src/admin_authorities.rs:66-147; authorities.rs:28-150"
  },
  {
    "term": "Wildcard authority *",
    "short": "All permissions marker used by bootstrap admins",
    "full": "Allows every authority check; dev/bootstrap admin accounts carry it. Never use as the unprivileged test account.",
    "ref": "core-rs/src/cli/admin.rs:180-188"
  },
  {
    "term": "sandbox:write",
    "short": "Authority allowing Sandbox test-data changes",
    "full": "Staff authority required for non-read Sandbox control writes such as seeding; sandbox:read covers reads, sandbox:secrets covers Fake Rails accounts/clearing, sandbox:global_reset covers resets.",
    "ref": "core-rs/src/routes/sandbox/support.rs:161-187"
  },
  {
    "term": "Session",
    "short": "Signed proof that a user is signed in",
    "full": "Bearer token (or cookie in cookie mode) with subject, role, authorities, merchant/plane and expiry; revocable.",
    "ref": "pg-domain-auth/src/session_v2.rs:1-7,38-92; core-rs/src/auth.rs"
  },
  {
    "term": "Session audience",
    "short": "Which portal a session token is valid for",
    "full": "The token channel (payment-gateway-admin, -merchant, -checkout) enforced by the edge; an admin call with a merchant token answers 401 AUTH_INVALID.",
    "ref": "pg-domain-auth/src/session_v2.rs; core-rs/src/routes/checkout/initiate_writes.rs"
  },
  {
    "term": "MFA",
    "short": "Extra sign-in code sent to email or phone",
    "full": "Multi-factor authentication challenge required for MFA-required users and sensitive routes; local staff dev accounts have it off.",
    "ref": "core-rs/src/security/mfa.rs:61-193"
  },
  {
    "term": "CSRF token",
    "short": "Secret proving a cookie request came from our page",
    "full": "Session-bound x-pg-csrf value required on unsafe cookie-session requests; static markers are rejected.",
    "ref": "pg-domain-auth/src/cookie.rs:11-29,139-172"
  },
  {
    "term": "API token",
    "short": "Password-like key for server-to-server calls",
    "full": "Token (pg_live_.../pg_test_..., v2 pg_<plane>_...) accepted only on /internal/merchant/external/*, with scopes/IP allowlist.",
    "ref": "pg-domain-auth/src/api_token.rs:8,27,269-384"
  },
  {
    "term": "mTLS",
    "short": "Two-way certificate proof between internal services",
    "full": "Internal services present client and server certificates signed by the internal CA; core and daemons are loopback/mTLS only.",
    "ref": "pg-mtls/src/*; core-rs/src/main.rs"
  },
  {
    "term": "Loopback",
    "short": "The same machine address (127.0.0.1)",
    "full": "Local-only network interface; services bound to loopback cannot be reached from another host.",
    "ref": "core-rs/src/config.rs; deploy/deploy.local.env"
  },
  {
    "term": "Ed25519",
    "short": "Modern signing algorithm used for session tokens",
    "full": "EdDSA v2 session signing key with dual-accept during rotation; public keys published at JWKS.",
    "ref": "pg-domain-auth/src/session_v2.rs:1-7,38-92"
  },
  {
    "term": "KeK",
    "short": "Encryption key that wraps file encryption keys",
    "full": "Key-encryption-key per execution plane; required to decrypt vault objects and backups.",
    "ref": "pg-objstore/src/plane.rs; pg-crypto/src/*"
  },
  {
    "term": "Keyring",
    "short": "Named set of versioned encryption keys",
    "full": "The stored set of KEK versions (for example KEK version 1) that lets old blobs stay readable while new ones use a new version.",
    "ref": "pg-objstore/src/plane.rs; pg-crypto/src/*"
  },
  {
    "term": "KYB",
    "short": "Knowing the business before approving a merchant",
    "full": "Know-Your-Business onboarding: join request, documents, beneficial owners, ownership checks and approval.",
    "ref": "enums.rs (KybDocument*, BeneficialOwner*); core-rs/src/routes/admin_writes/join_requests.rs"
  },
  {
    "term": "Join request",
    "short": "Merchant's application to join the platform",
    "full": "Onboarding request with states DRAFT/SUBMITTED/IN_REVIEW/INFO_REQUESTED/PENDING_CHECKER/APPROVED/REJECTED/WITHDRAWN/EXPIRED.",
    "ref": "enums.rs:3457-3551; schema-snapshot.sql (join_requests)"
  },
  {
    "term": "Beneficial owner",
    "short": "Real person who owns or controls a merchant",
    "full": "Person with role OWNER/DIRECTOR/SIGNATORY/CONTROLLER, screened alongside the merchant.",
    "ref": "enums.rs:3582-3781; core-rs/src/routes/admin_writes/merchants.rs"
  },
  {
    "term": "KYB document",
    "short": "Evidence uploaded to prove business identity",
    "full": "Stored/scanned document (COMMERCIAL_REGISTRY/TAX_CERTIFICATE/...); quarantine rejects infected files.",
    "ref": "pg-workers/src/compliance_workers/kyb_scan.rs:1-8; schema-snapshot.sql (kyb_documents)"
  },
  {
    "term": "Object storage (vault)",
    "short": "Encrypted shared store for files and evidence",
    "full": "The object-storage-daemon-rs mTLS vault with pgos1/pgos2 sealed blobs, per-plane KEKs, locks, retention and legal hold.",
    "ref": "object-storage-daemon-rs/src/main.rs:719-936; pg-objstore/src/{lib,plane,pgos1}.rs"
  },
  {
    "term": "Namespace",
    "short": "Labelled category of evidence in the vault",
    "full": "One of nine drawers: KYB_DOCUMENTS, RECON_STATEMENTS, REGULATORY_REPORTS, REPORT_STUDIO_ASSETS, MERCHANT_STATEMENTS, DISPUTE_EVIDENCE, AML_CASE_ATTACHMENTS, SYSTEM_BRAND_ASSETS, BACKUP_ARTIFACTS.",
    "ref": "pg-types/src/generated/enums.rs:5447-5636"
  },
  {
    "term": "Storage object",
    "short": "One encrypted file's control record",
    "full": "A storage_objects row with namespace, status, hash, size, plane, confidentiality and retention; blob lives in the vault.",
    "ref": "schema-snapshot.sql (storage_objects); core-rs/src/routes/admin_writes/finance.rs"
  },
  {
    "term": "Legal hold",
    "short": "Order that keeps an object from deletion",
    "full": "A lock/record preventing GC/purge of a storage object; lifting needs authority and audit.",
    "ref": "core-rs/src/routes/admin_extras/writes.rs; schema-snapshot.sql (storage_object_locks)"
  },
  {
    "term": "Quarantine",
    "short": "Safe isolation of a suspicious file",
    "full": "Status for a storage object whose AV scan found infection or failed; never served as clean evidence.",
    "ref": "pg-workers/src/platform_workers/object_storage.rs; enums.rs:5447-5636"
  },
  {
    "term": "pg-native",
    "short": "The backup engine used here",
    "full": "The built-in Rust backup engine producing full, delta and WAL copies in the PGBKv3 encrypted container; older PGBKv2 archives remain readable.",
    "ref": "backup-daemon-rs/src/{main,crypto,server}.rs; src/catalog.rs"
  },
  {
    "term": "Backup",
    "short": "Saved copy of database/files that can be restored",
    "full": "Encrypted full/delta/WAL backup stored in a repository with signed manifest, catalog and drill verification.",
    "ref": "backup-daemon-rs/src/{main,crypto,server}.rs"
  },
  {
    "term": "Restore drill",
    "short": "Practice restore that proves backup is usable",
    "full": "Scratch PostgreSQL restore of latest backup with ledger, audit and object parity checks; must pass.",
    "ref": "backup-daemon-rs/src/drill.rs; src/object_storage.rs"
  },
  {
    "term": "WAL",
    "short": "Write-ahead log of database changes",
    "full": "PostgreSQL stream of changes archived by the backup daemon and needed for point-in-time restore.",
    "ref": "backup-daemon-rs/src/wal_archive.rs; wal-fetch/src/*"
  },
  {
    "term": "summarize_wal",
    "short": "PostgreSQL switch needed for fast delta backups",
    "full": "When off, scheduled delta backups fail with an explicit message; set on for pg-native delta support.",
    "ref": "live backup run error; pg-deploy-plan/src/storage/postgres.rs"
  },
  {
    "term": "Evolution (v2)",
    "short": "Runtime controls for config, flags, workers, policies",
    "full": "Dynamic configuration layer (config/v1, feature flags, worker controls, policies, SSE/events) editable with approvals.",
    "ref": "core-rs/src/routes/admin_evolution.rs:1-15,210-245,402-439"
  },
  {
    "term": "Config definition",
    "short": "Schema describing one runtime configuration key",
    "full": "A config_definitions row with type/default/scope; values and history are versioned and rollbackable.",
    "ref": "core-rs/src/routes/admin_evolution.rs; pg-config/src/*"
  },
  {
    "term": "Feature flag",
    "short": "Runtime switch with optional targeting rules",
    "full": "A feature_flags row evaluated by role/merchant/percentage rules; changes can require approval (FEATURE_FLAG).",
    "ref": "core-rs/src/routes/admin_evolution.rs:210-245; pg-gov-exec/src/evolution.rs"
  },
  {
    "term": "Worker control",
    "short": "Runtime switch for a background worker",
    "full": "A worker_controls row controlling enabled/interval/batch/concurrency/dry-run/pause for one worker.",
    "ref": "core-rs/src/routes/admin_evolution.rs"
  },
  {
    "term": "Outbox event",
    "short": "Database row that triggers a later side effect",
    "full": "A transactional outbox_events row written with the business change; relay/webhook workers deliver it.",
    "ref": "pg-workers/src/outbox.rs:1-8; schema-snapshot.sql (outbox_events)"
  },
  {
    "term": "Background worker",
    "short": "Loop that retries/finishes work outside requests",
    "full": "One of the Rust workers (outbox, poll, ledger, KYB, notification and monitor workers) started with core.",
    "ref": "core-rs/src/worker_runtime.rs:281,685-930"
  },
  {
    "term": "Notification",
    "short": "Message queued to a user or merchant",
    "full": "A notifications row delivered by email/SMS/in-app from a template, with status/attempts and redaction.",
    "ref": "pg-workers/src/lifecycle_workers/notification.rs:18-20; schema-snapshot.sql (notifications)"
  },
  {
    "term": "Template",
    "short": "Bilingual message text with placeholders",
    "full": "Reusable notification template (code/channel/lang/class) rendered for the recipient; no secrets in logs.",
    "ref": "pg-domain-comms/src/template.rs"
  },
  {
    "term": "SMTP",
    "short": "The mail-sending protocol used for email",
    "full": "Simple Mail Transfer Protocol; here the core sends email to the local Maildev sink at 127.0.0.1:1025, and the configured mail server in production.",
    "ref": "core-rs/src/config.rs (SMTP_*); pg-workers/src/lifecycle_workers/notification.rs"
  },
  {
    "term": "Checklist",
    "short": "Required confirmations before a sensitive action",
    "full": "The list of acknowledgements a person must tick (for example the three-item Seed checklist) before the server accepts a sensitive write; forwarded to core and audited.",
    "ref": "core-rs/src/routes/write_support.rs; admin-front/src/components/builders/model/FormChecklist"
  },
  {
    "term": "Standard Webhooks",
    "short": "Signed webhook format used for merchant callbacks",
    "full": "Outbound webhook protocol (id/timestamp/signature headers, retries, pinning, no redirects) for merchant endpoints.",
    "ref": "pg-workers/src/webhook_fanout.rs; schema-snapshot.sql (merchant_webhook_*)"
  },
  {
    "term": "Report engine SDK",
    "short": "Safe builder for dynamic reports",
    "full": "Rust pg-report-engine library compiling JSON report specs into read-only SQL, verifying layers, applying transforms and rendering with chrome.",
    "ref": "pg-report-engine/src/lib.rs; core-rs/src/routes/admin_report_engine.rs"
  },
  {
    "term": "Report spec",
    "short": "JSON definition of a report",
    "full": "Versioned spec (datasets, transforms, sections, inputs) authored in Studio or via API, verified before publish.",
    "ref": "pg-report-engine/src/*; schema-snapshot.sql (report_definition_specs)"
  },
  {
    "term": "Report transcript",
    "short": "Complete instructions for AI-assisted report authoring",
    "full": "Deterministic text (catalog + DSL + examples + limits) used to write a valid report spec; stored and transcript-tested.",
    "ref": "pg-report-engine/src/transcript/; backend-rs/tests/report_transcripts.rs"
  },
  {
    "term": "Chrome",
    "short": "Report header and footer design",
    "full": "Configurable page chrome (title, logo, bands, footer, page numbers) rendered around report pages.",
    "ref": "pg-report-engine/src/*; admin-front/src/pages/reports/chrome/index.tsx"
  },
  {
    "term": "Regulatory report",
    "short": "Official return or suspicious report sent to the regulator",
    "full": "A regulatory_reports row drafted from rules/schemas (STR/LTR/PSP-M/AML-Q/AML-A/INC) and filed only after approvals.",
    "ref": "pg-compliance/src/{baseline_schemas,gate,generator}.rs"
  },
  {
    "term": "Provisional schema",
    "short": "Regulatory schema not yet confirmed for filing",
    "full": "Baseline schema state PROVISIONAL; filings are refused (409 REPORT_SCHEMA_NOT_CONFIRMED) until a person confirms it.",
    "ref": "pg-compliance/src/gate.rs:1-13,160-260"
  },
  {
    "term": "Filing adapter",
    "short": "Configured channel that sends a report out",
    "full": "A manual/HTTP adapter (filing_adapters) with sealed secrets, maker-checker and submission records.",
    "ref": "pg-compliance/src/*; schema-snapshot.sql (external_filing_adapters, external_submissions)"
  },
  {
    "term": "XML",
    "short": "Structured text format used by regulatory reports",
    "full": "Extensible Markup Language; the regulatory report output for STR/LTR is an XML document validated against a compiled schema.",
    "ref": "pg-compliance/src/xml.rs"
  },
  {
    "term": "XLSX",
    "short": "Microsoft Excel workbook file format",
    "full": "Spreadsheet workbook format; used for regulatory XLSX outputs and statements (statement parser for XLSX is unavailable).",
    "ref": "pg-office/src/lib.rs; pg-compliance/src/generator.rs"
  },
  {
    "term": "DOCX",
    "short": "Microsoft Word document file format",
    "full": "Word processing document format; used for the incident regulatory report narrative.",
    "ref": "pg-office/src/lib.rs; pg-compliance/src/generator.rs"
  },
  {
    "term": "CSV",
    "short": "Comma-separated values text table file format",
    "full": "Plain-text table format accepted by reconciliation statement upload alongside MT940 and CAMT.053.",
    "ref": "pg-domain-recon/src/lib.rs"
  },
  {
    "term": "MT940",
    "short": "SWIFT bank statement text format",
    "full": "A tagged bank-statement text format parsed by reconciliation.",
    "ref": "pg-domain-recon/src/lib.rs"
  },
  {
    "term": "CAMT.053",
    "short": "ISO 20022 bank statement XML format",
    "full": "A standard XML bank-statement format parsed by reconciliation.",
    "ref": "pg-domain-recon/src/lib.rs"
  },
  {
    "term": "STR / LTR",
    "short": "Suspicious and large transaction regulatory return types",
    "full": "STR reports suspected money laundering; LTR reports large transactions above a threshold; both are provisional XML schemas.",
    "ref": "pg-compliance/src/baseline_schemas.rs"
  },
  {
    "term": "PSP-M / AML-Q / AML-A",
    "short": "Periodic regulatory return codes for monthly and quarterly filings",
    "full": "Monthly payment-service-provider return, quarterly AML return and annual AML return; provisional XLSX schemas.",
    "ref": "pg-compliance/src/baseline_schemas.rs"
  },
  {
    "term": "INC DOCX",
    "short": "Incident regulatory report format using a Word document",
    "full": "Incident report output generated as a Word DOCX document on a provisional schema.",
    "ref": "pg-compliance/src/baseline_schemas.rs; pg-office/src/lib.rs"
  },
  {
    "term": "Paged.js",
    "short": "In-browser pagination library for report printing",
    "full": "JavaScript library that paginates report HTML into A4 pages inside a sandboxed preview frame; printing runs in the browser.",
    "ref": "admin-front/src/lib/reportEngineSdk/print/; merchant-front/src/lib/reportEngineSdk/"
  },
  {
    "term": "SERVER_PDF 501",
    "short": "Known boundary: no server-side PDF renderer",
    "full": "The API returns 501 SERVER_PDF_NOT_CONFIGURED; report PDFs are produced in the browser via Paged.js print.",
    "ref": "core-rs/src/routes/admin_report_engine/writes.rs:30-33,2724-2729; merchant/report_writes.rs:4917-4922"
  },
  {
    "term": "Provider family",
    "short": "Named group of provider contracts",
    "full": "One of 20 providers (cbl_lypay, dpay, edfali, evo_pay, gpay_libya, hawelli, libyana, masrefy, moamalat, mobicash, mpgs, mypay, neompay, numo_pay, onepay, plutu, sadad, sahara, tlync, yussor).",
    "ref": "provider-contracts/*/v1/manifest.json; fake-rails-rs/src/rails.rs"
  },
  {
    "term": "Chaos preset",
    "short": "Named fault setting for one Fake Rails rail",
    "full": "Presets healthy, clean, flaky, timeout_on_confirm, outage that set failure chance, phase and failure-mode weights.",
    "ref": "fake-rails-rs/src/chaos.rs:1232-1297"
  },
  {
    "term": "Failure mode",
    "short": "Specific way a bank call can fail",
    "full": "One of 10 (insufficient funds, limit exceeded, wrong OTP, HTTP 500, timeout hang, socket reset, malformed 200, HTTP 429, rounding mismatch, conflicting webhook).",
    "ref": "fake-rails-rs/src/chaos.rs:17-38"
  },
  {
    "term": "Health state",
    "short": "Whether a route/gateway may be used now",
    "full": "HEALTHY, DEGRADED or OPEN_BREAKER; the breaker excludes routes from checkout and raises cases; overrides are maker-checked.",
    "ref": "pg-workers/src/platform_workers/gateway_health.rs:16,475-500; checkout/visible_rails.rs:1092-1104"
  },
  {
    "term": "OPEN_BREAKER",
    "short": "Route health state that removes a route from checkout",
    "full": "The circuit breaker is open: the route is not offered to buyers until a recovery probe or an approved override restores it.",
    "ref": "pg-workers/src/platform_workers/gateway_health.rs; checkout/visible_rails.rs"
  },
  {
    "term": "Circuit breaker",
    "short": "Automatic pause for a failing payment path",
    "full": "Route health mechanism that degrades/open-breaks a route after failures, samples canary traffic and probes recovery.",
    "ref": "pg-workers/src/platform_workers/gateway_health.rs:1-20"
  },
  {
    "term": "Sandbox inspector",
    "short": "Checkout-side helper for sandbox testing",
    "full": "The embedded test assistant on sandbox pay pages for OTPs, balances, simulated actions and webhooks; sandbox only.",
    "ref": "checkout-front/src/components/sandbox/SandboxCheckoutInspector.tsx; sandbox/writes.rs"
  },
  {
    "term": "Sandbox Live Mirror",
    "short": "Admin pages that show Sandbox data in Live-style screens",
    "full": "The separate left-nav group SANDBOX LIVE MIRROR whose pages call the Sandbox core through /api/v1/admin/sandbox/mirror/*; rows never mix with Live.",
    "ref": "admin-front/src/layouts/sections.tsx; admin-edge/src/dispatch.rs"
  },
  {
    "term": "Seed data",
    "short": "Pre-made test history on the test server",
    "full": "Synthetic 3.5-year history (66 merchants, 14,915 attempts, links, ledger, cases, approvals) plus 20 emulated providers.",
    "ref": "core-rs/src/synthetic_seed/; live synthetic.seed.completed:pg-local-compact-2026"
  },
  {
    "term": "Synthetic seeder",
    "short": "Generator that creates realistic test history",
    "full": "Rust CLI core-rs seed synthetic creating deterministic merchants/links/attempts/ledger/outbox in one plane.",
    "ref": "core-rs/src/synthetic_seed/"
  },
  {
    "term": "Guide",
    "short": "Searchable handbook inside Admin portal",
    "full": "Admin Guide with books/articles/terms/safeguard cards/context help; EN and AR.",
    "ref": "admin-front/src/content/guide/; admin-front/src/pages/guide/"
  },
  {
    "term": "Academy",
    "short": "Employee learning with exams and certificates",
    "full": "Training with lessons, checks, labs, exams and opaque certificate verification.",
    "ref": "admin-front/src/pages/academy/; core-rs/src/engine/academy/*"
  },
  {
    "term": "Companion app",
    "short": "Offline Android copy of Guide and Academy",
    "full": "Android app with canonical content snapshot, offline search, labs, simulator and practice exams.",
    "ref": "companion-app/; companion-app/public/content/manifest.json"
  },
  {
    "term": "Deploy engine (pgctl)",
    "short": "Tool that builds, provisions and verifies the deployment",
    "full": "Rust CLI pgctl orchestrating .env deploy, PKI, storage, migrations, services, nginx, verification, state backup and rollback.",
    "ref": "pgctl/src/orchestrate.rs; deploy/deploy.sh"
  },
  {
    "term": "Firewall plan",
    "short": "Host rules controlling which ports are reachable",
    "full": "Generated nftables rules limiting SSH, DB, Redis, Fake Rails and control ports to allowed hosts/CIDRs.",
    "ref": "pg-deploy-plan/src/firewall.rs; pgctl/src/commands_firewall.rs"
  },
  {
    "term": "Deployment state backup",
    "short": "Encrypted copy of deploy secrets/PKI/state",
    "full": "Passphrase-sealed .tar.zst.age bundle of control-host state with optional Google Drive mirror and restore drill.",
    "ref": "pgctl/src/state_backup/"
  },
  {
    "term": "QA gate / verification",
    "short": "Automated checks that prove the stack is healthy",
    "full": "pgctl verify plus route health, migration lint, schema gates, golden manifest and UI/companion checks.",
    "ref": "pgctl/src/commands_verify.rs"
  },
  {
    "term": "UAT run",
    "short": "One tester's recorded progress across the UAT screens",
    "full": "A SQLite session/progress row holding visited screens and last screen for one browser; never a product pass verdict.",
    "ref": "uat-studio/server/store.ts (Phase 4)"
  },
  {
    "term": "Step",
    "short": "One small, self-contained UAT task",
    "full": "A screen/action in the Part Wall walkthrough with what/why/do/see/meaning/if-not, folds and by-hand/Data Lab switch.",
    "ref": "uat-studio/catalog/l5/ (Phase 4)"
  },
  {
    "term": "Fold",
    "short": "Collapsible engineering detail hidden under a closed summary",
    "full": "A closed expansion holding \"How it works\" or \"Proof\"; never holds a required step.",
    "ref": "build/plan.md §4"
  },
  {
    "term": "Action block",
    "short": "The six facts needed to perform one action",
    "full": "Where, Do, Enter, See, Meaning, If not — every tester action provides all six.",
    "ref": "build/plan.md §4"
  },
  {
    "term": "Recipe",
    "short": "Reusable written procedure showing how to build one step",
    "full": "Named by-hand procedure written once and shown inline wherever needed (data/recipes.md).",
    "ref": "build/data/recipes.md"
  },
  {
    "term": "Verification result",
    "short": "Server verdict from real state for one check",
    "full": "PASSED, FAILED, BLOCKED or NOT_VERIFIED computed read-only by the UAT server; never stored as a manual tick.",
    "ref": "uat-studio/server/verifiers/* (Phase 4)"
  },
  {
    "term": "NOT VERIFIED",
    "short": "The check could not be run or is outside this host",
    "full": "Honest label when a required server-side check is unavailable (for example direct mTLS health from the tester seat, two-host restore); never a pass and never hidden.",
    "ref": "build/screens/09-states.md"
  },
  {
    "term": "Blocked",
    "short": "Attempt status or check result that stopped early",
    "full": "Terminal attempt status when the guard refuses before reaching a provider, or a verifier result when a required credential, service or plane is missing and the tester cannot fix it from the screen.",
    "ref": "pg-guard/src/pipeline.rs; uat-studio/catalog/l5/types.ts (Phase 4)"
  },
  {
    "term": "Do-it test",
    "short": "Fresh reader performs steps without help",
    "full": "Independent weaker-model reader completes both ways with zero guesses, then answers teach-back questions.",
    "ref": "build/plan.md §6"
  },
  {
    "term": "OTP_PULL",
    "short": "Rail mode where buyer enters an OTP code",
    "full": "Collection mode where the provider sends a one-time code to the buyer; the confirm request carries the OTP to the bank.",
    "ref": "backend-rs/crates/pg-types/src/generated/enums.rs (CollectionMode); backend-rs/bins/fake-rails-rs/src/rails.rs"
  },
  {
    "term": "TIMEOUT_HANG_ABOVE_STEP_TTL",
    "short": "Failure where bank never answers before step timeout",
    "full": "Fake Rails failure mode that holds the response longer than the step timeout so a money-moving step becomes UNKNOWN and is never retried automatically.",
    "ref": "backend-rs/bins/fake-rails-rs/src/chaos.rs:17-38; backend-rs/crates/pg-flow-engine/src/step.rs:9-12"
  },
  {
    "term": "INITIATE phase",
    "short": "Phase starting payment or requesting customer OTP",
    "full": "First flow phase that starts an attempt with the provider or asks the buyer to complete an OTP or redirect step.",
    "ref": "backend-rs/crates/pg-flow-engine/src/step.rs; backend-rs/crates/pg-types/src/generated/enums.rs (FlowPhase)"
  },
  {
    "term": "SUBMIT phase",
    "short": "Phase sending the money-moving bank confirm request",
    "full": "Flow phase that moves money or confirms the payment at the provider; timeout, 5xx or missing required output becomes UNKNOWN and is never retried by the machine.",
    "ref": "backend-rs/crates/pg-flow-engine/src/step.rs; backend-rs/crates/pg-types/src/generated/enums.rs (FlowPhase)"
  },
  {
    "term": "WEBHOOK phase",
    "short": "Phase handling provider callback notifications asynchronously",
    "full": "Flow phase for provider callbacks that arrive later than the synchronous payment response; inbound callbacks are verified and deduplicated before effect.",
    "ref": "backend-rs/bins/fake-rails-rs/src/chaos.rs; backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs"
  },
  {
    "term": "REFUND phase",
    "short": "Phase returning captured money back to the buyer",
    "full": "Flow phase or governance action that reverses captured money to the buyer, proportionally or fully, with matching ledger entries.",
    "ref": "backend-rs/crates/pg-flow-engine/src/step.rs; backend-rs/crates/pg-gov-exec/src/finance.rs"
  },
  {
    "term": "GATEWAY_CLEARING",
    "short": "Money held at gateway clearing awaiting settlement",
    "full": "GL account type holding money collected from the buyer at the gateway until settlement to the merchant and fee accounts.",
    "ref": "backend-rs/db/schema-snapshot.sql (gl_accounts); backend-rs/crates/pg-types/src/generated/enums.rs (GlAccountType)"
  },
  {
    "term": "GATEWAY_FEE_EXPENSE",
    "short": "Expense booked for the gateway processing fee",
    "full": "GL account type recording the gateway fee cost incurred when a payment is confirmed, equal to the fee accrual credit.",
    "ref": "backend-rs/db/schema-snapshot.sql (gl_accounts); backend-rs/crates/pg-types/src/generated/enums.rs (GlAccountType)"
  },
  {
    "term": "GATEWAY_FEE_ACCRUAL",
    "short": "Liability owed for the gateway processing fee",
    "full": "GL account type recording the gateway fee amount accrued as a liability until it is settled with the provider.",
    "ref": "backend-rs/db/schema-snapshot.sql (gl_accounts); backend-rs/crates/pg-types/src/generated/enums.rs (GlAccountType)"
  },
  {
    "term": "MERCHANT_WALLET",
    "short": "Ledger account holding the shop's available money",
    "full": "GL account type for a merchant wallet; credits increase the shop's available balance and debits reduce it for refunds or payouts.",
    "ref": "backend-rs/db/schema-snapshot.sql (gl_accounts); backend-rs/crates/pg-types/src/generated/enums.rs (GlAccountType)"
  },
  {
    "term": "PLATFORM_INCOME",
    "short": "Ledger account for the platform's earned commission",
    "full": "GL account type where the platform posts its commission income when a payment is confirmed.",
    "ref": "backend-rs/db/schema-snapshot.sql (gl_accounts); backend-rs/crates/pg-types/src/generated/enums.rs (GlAccountType)"
  },
  {
    "term": "Bare rail",
    "short": "Plain shop-to-bank line before parts are added",
    "full": "The Part Wall's starting picture: shop to payment gateway to bank with no pressure lamps, vault, detectors or offices added yet.",
    "ref": "design/16-uat-redesign/build/screens/01-home.md; design/16-uat-redesign/build/screens/10-reset-help-notes.md"
  },
  {
    "term": "Red room",
    "short": "Confidential AML workspace behind a badge-checked door",
    "full": "Wall metaphor for the restricted anti-money-laundering workspace reachable only by compliance and MLRO roles with the named authorities.",
    "ref": "design/16-uat-redesign/build/screens/04-case-b-prep.md; design/16-uat-redesign/build/screens/06-a13.md"
  },
  {
    "term": "One-way mirror",
    "short": "Shop sees its payment; compliance sees the case",
    "full": "Wall metaphor for strict data scoping: the owning merchant sees only its own ordinary payment row, never the confidential case or reviewer fields.",
    "ref": "design/16-uat-redesign/build/screens/05-case-b-walk.md; backend-rs/crates/pg-domain-comms/src/tipping_off.rs"
  },
  {
    "term": "Time machine",
    "short": "Backup and restore machinery under the floor",
    "full": "Wall metaphor for the backup daemon's encrypted full, delta and WAL copies plus the restore drill that proves the books, audit and vault return together.",
    "ref": "design/16-uat-redesign/build/screens/06-a13.md; backend-rs/bins/backup-daemon-rs/src/main.rs"
  }
];
