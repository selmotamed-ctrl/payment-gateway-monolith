
# MASTER PROMPT — P0 Financial Integrity Audit, Ledger Account Resolution and Complete Remediation

# MISSION

You are acting as a principal financial systems architect, senior Rust engineer,
PostgreSQL 18 specialist, payment gateway engineer, double-entry accounting
specialist, and financial integrity auditor.

Your assignment is to perform a comprehensive investigation, remediation,
implementation, testing, reconciliation and verification of the financial
integrity of this payment gateway monorepo.

A confirmed critical financial defect has been discovered in the Sandbox
payment confirmation workflow.

Treat this as a P0 financial correctness incident.

The objective is to find and fix the root cause, discover every similar defect
throughout the system, prevent recurrence, identify historical financial
inconsistencies, and implement permanent financial integrity controls.

Do not limit the investigation to the reported transaction, one Rust function,
one journal template, one account type, or the Sandbox environment.

Do not stop after writing an investigation report or implementation plan.

Implement the necessary code changes, database migrations where justified,
automated tests, reconciliation tools, administrative visibility, documentation,
and preventive controls.

Work autonomously until every technically achievable part of this assignment
is complete.

Use FULL mode throughout.

**Performance is a release condition.** Read §22 before implementation.
Capture the baseline during §4, verify each change against it and require
a passing comparison before §25. Report unmeasured outcomes explicitly.
A short run on a busy developer machine cannot establish a speedup.

You are explicitly authorized to use multiple coordinated subagents for
independent investigations and implementation workstreams.

The primary agent remains responsible for architectural consistency,
integration, financial correctness, verification and final delivery.

Do not commit or push unless explicitly instructed.

Follow all repository AGENTS.md requirements, deployment safety policies,
financial invariants, UI governance and documentation requirements.

Do not deploy to production.

A local development deployment is authorized after successful verification,
using the complete regular deployment pipeline with all safety gates enabled.

Never bypass missing deployment prerequisites.

---

# 1. CONFIRMED INCIDENT

The following incident has already been investigated against the actual
Sandbox database.

Independently reproduce and verify every fact before relying on it.

## Payment

Payment reference:
PA-MY8IUI9Y-6450233831

Payment attempt ID:
01a2c131-ca1c-7637-95f5-7dfff5787a04

Payment status:
SUCCEEDED

Environment:
SANDBOX

Currency:
LYD

Customer payment:
25.0000

Platform commission:
0.7500

Gateway processing fee:
0.3000

Merchant net amount:
24.2500

Platform net revenue:
0.4500

Settlement target:
PLATFORM_CLEARING

Merchant ID:
01a292ae-bb99-7724-b78d-facfd7e4f509

Application ID:
01a2c130-c566-7632-ad85-b211feb70af6

Intended merchant wallet ID:
01a2c130-c561-7469-80d6-7c7ea9e2e198

Intended wallet GL account ID:
01a2c130-c55b-77a9-bf1b-d8c58a0cd0cd

Actual credited GL account ID:
01a29f55-55ef-72f9-ade9-9e77c6fc6a2f

Journal entry ID:
01a2c131-e429-73a1-87f7-bf71b52cb628

Previous intended wallet balance:
500.0000 LYD

Expected intended wallet balance:
524.2500 LYD

Observed intended wallet balance:
500.0000 LYD

## Actual journal entry

DEBIT  GATEWAY_CLEARING       25.0000
DEBIT  GATEWAY_FEE_EXPENSE     0.3000
CREDIT MERCHANT_WALLET        24.2500
CREDIT PLATFORM_INCOME         0.7500
CREDIT GATEWAY_FEE_ACCRUAL     0.3000

Total debits:
25.3000

Total credits:
25.3000

The journal is mathematically balanced.

The MERCHANT_WALLET credit was posted to the wrong GL account.

The payment attempt contains the correct wallet_id and wallet_gl_account_id.

The actual credited account belongs to the same merchant and currency,
but was observed to have no corresponding current wallet.

The intended wallet contains its original Sandbox top-up of 500.0000 LYD
and does not contain the payment confirmation credit.

## Suspected implementation defect

Initial inspection indicates the following call path:

backend-rs/crates/pg-flow-engine/src/finalize.rs

The confirmation posting includes:

wallet_gl_account_id: attempt.wallet_gl_account_id.clone()

However:

backend-rs/crates/pg-flow-engine/src/adapters/ledger.rs

appears to construct its posting context using merchant identity, gateway,
credential set, environment and currency without applying the explicitly
selected wallet GL account.

The journal template subsequently creates a generic MERCHANT_WALLET selector.

The resolver in:

backend-rs/crates/pg-ledger/src/accounts.rs

can consequently resolve a matching account through merchant ownership and
currency rather than using the exact wallet recorded on the payment attempt.

The resolver supports explicit account IDs and context account overrides.
Investigate whether those paths adequately validate the actual account and
its financial ownership.

Do not assume that simply passing wallet_gl_account_id into context_of()
is a complete or safe fix.

Investigate the complete system and implement a durable solution.

---

# 2. ADDITIONAL CONFIRMED WARNING SIGNS

A previous Sandbox investigation found the following historical discrepancy.

Platform income according to journal lines:
279681.7104 LYD

Platform income according to stored GL shard balances:
279629.2104 LYD

Difference:
52.5000 LYD

Gateway fee expense according to journal lines:
81679.2162 LYD

Gateway fee expense according to stored GL shard balances:
81658.2162 LYD

Difference:
21.0000 LYD

Net revenue according to journal lines:
198002.4942 LYD

Net revenue according to stored GL shard balances:
197970.9942 LYD

Difference:
31.5000 LYD

These are historical observations from a previous investigation and may
have changed since then.

Recalculate all values from a consistent current database snapshot.

The earlier investigation also observed:

- Journal entries that are individually balanced.
- GL shard balances that differ from journal-derived balances.
- Historical journal lines whose shard sequence exceeds the corresponding
  current shard line_seq.
- Repeated combinations of GL account, shard ID and shard sequence.
- Historical merchant wallet GL accounts without current wallet records.
- Sandbox resets that retain immutable journal history.
- Synthetic history generation and wallet seeding routines.
- A large difference between the number of retained payment journals and
  the number of operational payment attempts currently present.

Investigate all of these observations.

Determine their underlying causes independently.

Do not assume that synthetic history, reset operations, wallet deletion,
account recreation, sequence reuse and the current posting defect share
the same cause.

Do not classify historical orphan records as corruption without first
examining the intended lifecycle and retention model.

The existing Sandbox profitability discrepancy warning must remain available
until the underlying inconsistency has been correctly resolved.

---

# 3. NON-NEGOTIABLE SAFETY REQUIREMENTS

## 3.1 Financial data preservation

Never:

- Delete existing financial journal entries.
- Delete existing financial journal lines.
- Rewrite posted journal lines.
- Change the original amount of a posted financial transaction.
- Rewrite historical financial evidence to make reconciliation pass.
- Directly update a wallet balance to the expected amount.
- Directly update GL shard balances as an ad hoc repair.
- Reset or truncate financial tables to conceal discrepancies.
- Disable append-only triggers or financial integrity guards.
- Disable maker-checker.
- Manufacture settlement evidence.
- Invent missing account ownership information.
- Silently discard financial discrepancies.
- Insert artificial balancing entries without a verified economic reason.
- Apply an automatic financial repair to an ambiguous transaction.
- Treat an unidentified account as a valid fallback.
- Introduce a catch-all suspense posting merely to avoid a posting failure.

Existing economic corrections must use approved, auditable,
idempotent compensating journal entries.

Projection corruption must be corrected through an authorized,
verified projection repair mechanism.

These are different categories of repair and must never be confused.

## 3.2 Environment isolation

Maintain strict isolation between:

- LIVE.
- SANDBOX.
- Testing environments.
- Development environments.
- Synthetic fixtures.
- Automated test databases.

Verify the actual execution plane and database identity before accessing
financial records.

Use read-only investigation by default against the existing deployed
Sandbox database.

Use dedicated isolated PostgreSQL 18 databases for destructive testing,
failure injection, migration testing, concurrency testing and repair rehearsal.

Do not use production credentials or production databases.

Do not assume that a local environment implies a Sandbox execution plane.

## 3.3 Authorization

All sensitive financial changes must be authorized server-side by core-rs.

Historical economic corrections require the existing maker-checker process.

Maker and checker must be different authorized identities.

Do not impersonate, fabricate or automatically approve a checker.

Do not circumvent approval by performing direct SQL writes.

Prepare the historical correction proposals automatically where sufficient
evidence exists.

Execute them only through the authorized workflow after the required
independent approval.

If approval remains pending, complete all other work and clearly identify
the exact approval-dependent actions.

## 3.4 Financial arithmetic

Use exclusively:

- rust_decimal::Decimal.
- PostgreSQL NUMERIC(18,4), or an existing approved higher-precision
  intermediate type.
- Money4 or the existing canonical financial value types.
- decimal.js or the existing approved frontend decimal utilities.

Never use floating-point arithmetic for:

- Money.
- Fees.
- Commission.
- Settlement amounts.
- Refund calculations.
- Wallet balances.
- Chargebacks.
- Revenue.
- Financial reconciliation.
- Financial correction amounts.

Follow the established rounding policies.

Do not silently convert missing or malformed financial values to zero.

All financial comparisons must distinguish zero, missing, unavailable,
restricted and invalid values.

---

# 4. FIRST PHASE — READ AND MAP THE SYSTEM

Read the repository instructions and canonical design before editing.

At minimum inspect:

- AGENTS.md
- project-design/INDEX.md
- project-design/TRACKER.md
- project-design/parts/00-platform/**
- project-design/parts/01-core-back/03-ledger.md
- The payment engine design.
- Data schema and migration design.
- Storage engine design.
- Governance and maker-checker design.
- Background worker design.
- Synthetic seeder design.
- Sandbox execution plane design.
- Admin financial and wallet design.
- Merchant wallet and settlement design.
- Checkout design.
- Fake Rails design.
- Reconciliation and settlement design.
- Report engine design, if report changes are necessary.

Inspect the actual implementations and tests.

Do not assume documentation is accurate when it contradicts executable code.

Identify and document any divergence before proceeding.

Use CodeGraph if the repository index and tool are available.

Otherwise perform a systematic repository-wide symbol, SQL, call-path,
schema and data-flow investigation.

Produce a complete financial posting inventory before declaring the
investigation complete.

For every financial posting path document:

1. Triggering business event.
2. Source entity.
3. Source entity ID.
4. Originating service or worker.
5. Transaction boundary.
6. Journal scenario.
7. Posting template.
8. Account selection strategy.
9. Required ownership dimensions.
10. Explicit account references.
11. Fallback behavior.
12. Cache behavior.
13. Currency source.
14. Environment source.
15. Idempotency reference.
16. Payload hash inputs.
17. Audit and outbox behavior.
18. Reversal behavior.
19. Existing test coverage.
20. Identified risk and required correction.

---

# 5. PARALLEL INVESTIGATION WORKSTREAMS

Use coordinated subagents where useful.

Allocate distinct workstreams with clearly defined ownership.

Suggested workstreams:

A. Payment confirmation and wallet account selection.

B. Universal ledger account resolver, account cache and account validation.

C. Refunds, reversals, cash-outs, disputes, chargebacks and adjustments.

D. Settlement, reconciliation, commission and provider fee accounting.

E. Sandbox resets, merchant lifecycle, synthetic seeding and orphan accounts.

F. Shard projection, sequences, checkpoints and repair integrity.

G. Historical data investigation and financial reconciliation.

H. Admin and merchant balance reporting, financial APIs and frontend.

I. Database constraints, transaction isolation and concurrency testing.

J. Independent adversarial review of the completed remediation.

K. Performance measurement and regression prevention. Assign one owner for
the baseline, representative workloads, profiling and repeatable comparison.
Other workstreams may prepare fixtures in parallel. Reserve the measurement
host exclusively for each timed run.

Subagents must not modify the same file concurrently without coordination.

The primary agent must reconcile architectural decisions before integration.

Do not allow each workstream to create its own incompatible ledger resolver,
financial validation mechanism or money calculation utilities.

---

# 6. ROOT-CAUSE INVESTIGATION — PAYMENT CONFIRMATION

Trace the complete lifecycle of a payment from:

Merchant wallet creation
→ Application wallet assignment
→ Payment link creation
→ Checkout initiation
→ Attempt creation
→ Credential resolution
→ Gateway selection
→ Commission snapshot
→ Provider confirmation
→ Finalization
→ Journal construction
→ Account resolution
→ Ledger posting
→ Shard projection
→ Wallet balance calculation
→ API response
→ Frontend display
→ Reconciliation
→ Settlement
→ Refund or reversal.

Pay particular attention to:

backend-rs/crates/pg-flow-engine/src/finalize.rs
backend-rs/crates/pg-flow-engine/src/ports.rs
backend-rs/crates/pg-flow-engine/src/adapters/ledger.rs
backend-rs/crates/pg-flow-engine/src/adapters/store.rs
backend-rs/crates/pg-flow-engine/src/adapters/slots.rs
backend-rs/crates/pg-ledger/src/accounts.rs
backend-rs/crates/pg-ledger/src/poster.rs
backend-rs/crates/pg-ledger/src/template.rs
backend-rs/crates/pg-ledger/src/projection.rs
backend-rs/crates/pg-domain-ledger/src/**
backend-rs/crates/pg-gov-exec/src/**
backend-rs/crates/pg-workers/src/**
backend-rs/bins/core-rs/src/routes/checkout/**
backend-rs/bins/core-rs/src/routes/admin_ledger/**
backend-rs/bins/core-rs/src/routes/admin_commerce/**
backend-rs/bins/core-rs/src/routes/admin_operations/**
backend-rs/bins/core-rs/src/routes/merchant/**
backend-rs/bins/core-rs/src/routes/sandbox/**
backend-rs/bins/core-rs/src/worker_ports/**
backend-rs/bins/core-rs/src/synthetic_seed/**

Search for every occurrence and propagation of:

wallet_id
wallet_gl_account_id
assigned_wallet_id
gl_account_id
merchant_id
owner_id
owner_type
AccountSelector
AccountType::MerchantWallet
PostContext
with_account_id
with_merchant
with_account
context_of
resolve_account_ids
account_predicates
LookupPlan::Direct
LookupPlan::Lookup
ConfirmationPosting
ScenarioPosting
LedgerScenario
post_template
post_journal
post_confirmation
post_scenario
post_scenario_in_tx

Identify every point at which a specific account identity becomes a generic
account type or broad ownership lookup.

Identify every parameter that is accepted by an API or data structure but
subsequently ignored during financial posting.

Inspect each execution path:

- Immediate successful provider response.
- Asynchronous webhook confirmation.
- Poll worker confirmation.
- Manual inquiry.
- Status inquiry recovery.
- UNKNOWN to SUCCEEDED transition.
- Expiry race.
- Late success.
- Retry groups.
- Duplicate provider callbacks.
- Recovery after process restart.
- Provider reconciliation confirmation.
- Sandbox-emulated payment confirmation.
- Manually initiated financial actions.
- Transaction slot execution.
- Deferred financial execution.
- Background job retries.

Every legitimate route that confirms the same payment must produce the same
economically correct journal.

---

# 7. IMPLEMENT EXACT ACCOUNT RESOLUTION

Design and implement a centralized, typed financial account-resolution policy.

The system must distinguish at least:

1. Explicitly pinned accounts.
2. Uniquely scoped accounts.
3. Legitimate global platform accounts.
4. Historical accounts used only for authorized reversals or corrections.
5. Unresolvable or ambiguous accounts.

## 7.1 Explicit merchant wallet binding

For any payment where the business model requires a merchant wallet posting,
the authoritative wallet must be the wallet specifically selected and
recorded for that financial event.

A merchant-level lookup is not sufficient.

For a payment with a pinned wallet:

payment_attempt.wallet_id
→ wallets.id
→ wallets.gl_account_id
→ payment_attempt.wallet_gl_account_id
→ gl_accounts.id
→ actual journal line gl_account_id

All references must agree.

Validate:

- Wallet exists when required.
- Wallet belongs to the expected merchant.
- Wallet belongs to the correct operational scope.
- Wallet GL account exists.
- Wallet GL account has the correct account type.
- Wallet GL account has the correct owner.
- Wallet currency matches transaction currency.
- GL currency matches transaction currency.
- Environment and execution plane are correct.
- Wallet is eligible for the requested business action.
- The stored wallet ID and stored wallet GL ID agree.
- The account is eligible for new postings.
- The account is not an unrelated historical orphan.
- The merchant and application relationships are valid.

Do not silently substitute:

- Another wallet of the same merchant.
- Another wallet of the same currency.
- The oldest matching account.
- The first matching account.
- The default merchant wallet.
- The application's current wallet when a historical wallet was pinned.
- A global account with null ownership.
- An inactive or deleted wallet.
- An arbitrary fallback account.
- A cached account resolved for another transaction.

When a wallet is required and the authoritative identity is missing,
invalid or ambiguous, fail safely.

Do not create an incorrect financial posting to keep the workflow moving.

## 7.2 Historical wallet assignment

Define and enforce the precise moment when wallet identity becomes immutable
for each financial event.

Preserve a durable snapshot sufficient to identify the intended account
during:

- Delayed confirmation.
- Webhook replay.
- Settlement.
- Reconciliation.
- Refund.
- Chargeback.
- Reversal.
- Operator adjustment.
- Historical investigation.

If an application changes its assigned wallet after a payment has been
initiated, do not redirect the existing payment to the newly assigned wallet
unless an explicit authorized business policy requires it.

Resolve this using authoritative business rules and clearly document the
result.

## 7.3 Explicit account IDs are not automatically trustworthy

Audit the direct-ID account resolution path.

An explicit account ID must not bypass validation.

A UUID being syntactically valid is insufficient.

The resolver must verify relevant properties including:

- Existence.
- Account type.
- Currency.
- Merchant ownership.
- Wallet association.
- Gateway ownership.
- Credential-set ownership.
- Execution plane.
- Environment.
- Eligibility for the requested financial operation.

Reject attempts to supply an explicit account belonging to a different
merchant, wallet, account type or currency.

Do not allow a client-controlled GL account ID to become an unrestricted
internal ledger authority.

## 7.4 Ambiguous scoped lookups

Search for financial account resolution that uses:

ORDER BY id ASC
LIMIT 1
first()
find()
fetch_optional()
fetch_one()
results[0]
arbitrary map iteration
fallback predicates
owner_id IS NULL
currency-only matching
merchant-only matching

Determine whether the lookup is guaranteed unique by an actual business
invariant or database constraint.

If a financial lookup requires uniqueness, detect ambiguous results.

Never resolve ambiguity by record ordering.

Where legitimately required, implement explicit deterministic economic
selection based on authoritative ownership and scope.

## 7.5 Multiple accounts of the same type

Audit whether a posting context keyed only by AccountType can safely
represent more than one account of the same type.

Support journals such as:

DEBIT  MERCHANT_WALLET account A
CREDIT MERCHANT_WALLET account B

The exact account identity must remain attached to each individual line.

A single context map entry for MERCHANT_WALLET must never cause both
lines to resolve to the same account.

Perform the same analysis for gateway clearing accounts, treasury accounts,
expense accounts and all other repeated account types.

## 7.6 Account cache correctness

Audit all financial account caches.

Check:

- Cache keys include every necessary ownership dimension.
- Different wallets cannot share a cached resolution accidentally.
- Different merchants cannot share a resolution accidentally.
- Different gateways cannot share scoped accounts accidentally.
- Credential rotations cannot cause stale account selection.
- Sandbox and Live cannot collide.
- Different currencies cannot collide.
- Mutable account eligibility is not trusted indefinitely.
- Reset, archive, closure and reassignment invalidate relevant caches.
- Cache warming order does not change journal results.
- Concurrent cache misses cannot select different accounts.
- Explicit account pins cannot be overridden by cached generic lookups.

Measure the cache against the same resolver with caching disabled on an
isolated fixture. Keep the cache only where it reduces cost without changing
results. Include memory per key, eviction churn and lock contention in §22.

Do not rely on cache invalidation alone for financial authorization.

Implement transactionally correct validation.

---

# 8. AUDIT ALL JOURNAL SCENARIOS

Build an exhaustive inventory of LedgerScenario variants and every other
path capable of producing journal entries.

For each scenario verify:

- Correct debit account.
- Correct credit account.
- Correct exact account identity.
- Correct owner.
- Correct currency.
- Correct execution plane.
- Correct source event.
- Correct amount.
- Correct commission.
- Correct provider fee.
- Correct sign.
- Correct reference.
- Correct idempotency handling.
- Correct reversal relationship.
- Correct financial consequences.

Include at minimum:

## Payment scenarios

- Platform-held confirmation.
- Platform-held fee accrual.
- Provider fee deducted at source.
- Merchant-direct confirmation.
- Internal confirmation.
- Provider-held settlement.
- Merchant-absorbed commission.
- Payer surcharge.
- Split commission.
- Zero commission.
- Zero provider fee.
- Fixed fees.
- Percentage fees.
- Tiered fees.
- Minimum and maximum fee caps.

## Refund and reversal scenarios

- Full refund.
- Partial refund.
- Multiple partial refunds.
- Final remainder refund.
- Commission reversal.
- Non-reversible commission.
- Provider fee refund.
- Non-refundable gateway fee.
- Partial fee reversal.
- Merchant-direct refund.
- Internal refund.
- Refund before settlement.
- Refund after settlement.
- Refund after wallet reassignment.
- Refund after wallet closure.
- Duplicate refund callbacks.
- Rejected refund.
- Refund recovery after an uncertain provider operation.

## Dispute scenarios

- Dispute creation.
- Dispute reserve.
- Dispute won.
- Dispute lost.
- Chargeback.
- Partial chargeback.
- Chargeback reversal.
- Insufficient merchant balance.
- Chargeback after refund.
- Chargeback after merchant withdrawal.

## Cash-out scenarios

- Cash-out request.
- Reservation.
- Approval.
- Execution.
- Completion.
- Rejection.
- Cancellation.
- Reversal.
- Failure after external transfer.
- Merchant-direct commission netting.
- Concurrent cash-out requests.

## Other financial scenarios

- Wallet opening.
- Wallet funding.
- Sandbox wallet top-up.
- Manual financial adjustment.
- Wallet-to-wallet transfer.
- Treasury transfer.
- Suspense.
- AML hold.
- AML release.
- AML void.
- Reconciliation settlement sweep.
- Fee variance true-up.
- Negative fee variance.
- Positive fee variance.
- Settlement adjustment.
- Synthetic financial posting.
- Historical correction.
- Any other implemented financial scenario.

Audit every real posting implementation.

Some financial scenarios may exist in multiple crates or adapters.

Find duplicated or divergent financial logic and consolidate it safely
where possible.

Do not leave production and Sandbox with different economic behavior
unless explicitly required by the design.

---

# 9. VERIFY ACCOUNT OWNERSHIP FOR EVERY GL TYPE

Inspect the complete GL account type enumeration and chart of accounts.

For every account type determine and document:

- Natural debit or credit sign.
- Permitted ownership dimensions.
- Mandatory ownership dimensions.
- Whether the account is global.
- Whether multiple instances are permitted.
- Whether the account is wallet-specific.
- Whether it is gateway-specific.
- Whether it is credential-specific.
- Whether it is environment-specific.
- Whether it is currency-specific.
- Which scenarios may debit it.
- Which scenarios may credit it.
- Whether it can go negative.
- Whether it requires an exact account pin.
- How it is reversed.
- How its balances are reconciled.

Include at minimum:

TREASURY
GATEWAY_CLEARING
MERCHANT_WALLET
PLATFORM_INCOME
GATEWAY_FEE_EXPENSE
PROVIDER_FEE_EXPENSE
GATEWAY_FEE_ACCRUAL
COMMISSION_RECEIVABLE
CHARGEBACK_RESERVE
AML_HOLD
SUSPENSE

Include every additional account type found in the implementation.

Do not assume that selecting one account of a particular type is correct.

For example, two different gateways must not accidentally settle through the
same gateway clearing account when the chart of accounts requires separate
clearing accounts.

Validate the exact scope defined by the business model.

---

# 10. FINANCIAL POSTING INVARIANTS

Implement centralized financial validation in the trusted backend.

Existing debit-equals-credit checks must remain.

Add missing semantic invariants.

## 10.1 Journal-level invariants

For every new journal:

- Total debits equal total credits.
- Every line has a valid direction.
- Every line has a valid amount.
- Every line references an existing eligible GL account.
- Every line respects account type and ownership.
- Every line respects currency and execution plane.
- No unintended same-account debit and credit cancellation.
- No duplicate economic posting.
- No incompatible account roles.
- No unapproved cross-merchant movement.
- No unapproved cross-wallet movement.
- No unapproved cross-environment movement.
- No unapproved cross-currency movement.
- Every required external reference is present.
- The posting matches the corresponding business event.

## 10.2 Payment confirmation invariants

For a normal platform-cleared merchant-absorbed confirmation:

customer charged amount
=
merchant net credit
+
platform gross commission

Platform net revenue
=
platform gross commission
-
recognized gateway processing expense

Where fee accrual applies:

gateway fee expense
=
gateway fee accrual at confirmation

The merchant wallet credit must equal the authorized merchant amount
and must be posted to the exact wallet GL account recorded for the attempt.

For the reported transaction:

25.0000 = 24.2500 + 0.7500

0.4500 = 0.7500 - 0.3000

500.0000 + 24.2500 = 524.2500

Do not apply these formulas blindly to different ownership modes or
surcharge models.

Define scenario-specific invariants for every supported payment model.

## 10.3 Wallet movement invariants

For every wallet movement:

Opening balance
+
Valid credits
-
Valid debits
=
Closing balance

For each posted payment:

Expected wallet movement
=
Actual wallet movement

Check both the amount and the exact GL account identity.

A correct aggregate merchant balance must never conceal a wrong individual
wallet balance.

## 10.4 Reversal invariants

A reversal must refer to the correct original economic event and accounts.

Where a reversal is required to undo an original posting, verify the original
posted account IDs.

Do not recompute the original financial destination from current merchant,
application or gateway configuration.

If the original journal itself is incorrect, route it through an explicit
correction workflow.

Prevent a refund from debiting the correct wallet when the original payment
was mistakenly credited to a different wallet.

## 10.5 Idempotency invariants

Audit all financial idempotency keys and payload hashes.

Ensure economically relevant fields participate in conflict detection,
including resolved account identities where required.

The following requests must not be treated as identical:

- Same payment reference and amount but different destination wallet.
- Same economic event but different currency.
- Same external reference but different merchant.
- Same refund ID but different amount.
- Same settlement reference but different clearing account.
- Same adjustment reference but different source or destination account.

Investigate compatibility with historical payload hashes.

Do not break legitimate retries after the fix.

Do not re-post a historical payment merely because the new account resolver
would now choose a different account.

Return a typed financial integrity conflict and require controlled
reconciliation when historical evidence conflicts with the intended posting.

---

# 11. TRANSACTIONAL INTEGRITY AND FAILURE HANDLING

Review the complete database transaction boundary.

For every financially successful payment ensure the following are atomic
where required:

- Payment status transition.
- Payment confirmation.
- Journal entry.
- Journal lines.
- Exact account resolution.
- GL shard update.
- Shard sequence allocation.
- Wallet projection update.
- Financial audit entry.
- Outbox event.
- Idempotency record.
- Settlement eligibility.
- Required business references.

Investigate every possible failure boundary.

Particularly important:

A payment provider may confirm that money has already been collected
while the local ledger cannot safely post the payment.

Do not:

- Mark the customer payment as definitively failed merely because local
  accounting failed.
- Retry a provider charge unnecessarily.
- Lose provider confirmation evidence.
- Mark an unposted payment as financially completed.
- Allow a merchant to withdraw an amount that was never credited.
- Create a duplicate customer charge during recovery.
- Acknowledge the financial workflow as complete without durable evidence.

Implement or reuse a durable financial-exception state and recovery workflow
that distinguishes:

- Provider payment success.
- Local financial posting success.
- Pending financial reconciliation.
- Financial posting failure.
- Unknown external result.
- Corrected financial posting.

Use existing state-machine conventions where possible.

Preserve provider evidence, expose the incident to authorized operators,
and guarantee idempotent recovery.

Do not introduce a second competing payment state machine without justification.

---

# 12. WALLET LIFECYCLE AND ORPHAN ACCOUNT AUDIT

Investigate:

- Wallet creation.
- GL account creation.
- Wallet assignment.
- Wallet replacement.
- Wallet closure.
- Wallet archival.
- Wallet deletion.
- Merchant deletion.
- Application deletion.
- Credential deletion.
- Sandbox reset.
- Merchant Sandbox reset.
- Global Sandbox reset.
- Repeated environment bootstrap.
- Synthetic seed reruns.
- Data retention.
- Historical journal references.

Determine why this merchant has multiple historical MERCHANT_WALLET GL
accounts with no corresponding current wallet.

Identify whether this is expected historical behavior, a lifecycle defect,
or both.

Implement a durable lifecycle that:

- Preserves historical financial identity.
- Prevents historical accounts from receiving unintended new postings.
- Distinguishes active accounts from archived accounts.
- Prevents reuse of stale account references.
- Supports authorized historical reversals.
- Protects balances during wallet closure and reassignment.
- Prevents removing a wallet that still has unresolved financial obligations
  without an approved lifecycle operation.
- Preserves auditability after merchant or Sandbox resets.

Consider a durable historical wallet-to-GL identity mapping where existing
records are insufficient.

Design migrations only after auditing existing data.

Do not infer historical ownership solely from the current merchant ID.

Do not enforce a database uniqueness constraint that incorrectly prevents
legitimate multiple wallets belonging to one merchant.

---

# 13. COMPLETE SHARD AND PROJECTION INTEGRITY INVESTIGATION

The earlier historical discrepancy requires a dedicated investigation.

Inspect:

- gl_accounts
- gl_account_shards
- journal_entries
- journal_lines
- gl_shard_checkpoints
- gl_shard_repairs
- Daily balance projections
- Any wallet balance projections
- Any materialized views
- Any cached financial totals
- Any archived financial storage
- Any synthetic seed projection writers
- Every reset and recovery implementation

For every applicable account and shard calculate:

journal-derived balance =
SUM(DEBIT amount) - SUM(CREDIT amount)

Compare this with:

gl_account_shards.current_balance

Account for approved opening balances, migration baselines and legitimate
historical boundaries.

Check:

- Missing shards.
- Incorrect shard balances.
- Missing GL account records.
- Orphan journal lines.
- Duplicate shard sequence numbers.
- Unexpected shard sequence gaps.
- Reused sequence numbers.
- Shard line_seq lower than stored journal sequences.
- Shard line_seq inconsistent with the posting history.
- Incorrect checkpoint balances.
- Checkpoint sequences ahead of their shard.
- Negative pending-line counts.
- Invalid shard IDs.
- Invalid shard counts.
- Incorrect shard routing after scaling.
- Incorrect projection rebuilding.
- Concurrent sequence allocation.
- Stale checkpoint baselines.
- Synthetic seeder overwriting existing balances.
- Synthetic seeder overwriting existing sequence counters.
- Account resets without corresponding financial history handling.
- Partial seed completion.
- Repeated seed execution.
- Historical data that is counted twice or omitted.
- Deployment routines that change active financial projections.

Investigate the synthetic writer's shard UPSERT implementation carefully.

Check whether the synthetic dataset replaces a complete shard balance and
line sequence even when that shard already contains non-synthetic postings.

Reproduce any such behavior in an isolated test database before concluding.

Synthetic data generation must never destroy, replace or invalidate existing
operational financial history.

Design a safe strategy for:

- Empty-database seeding.
- Non-empty Sandbox seeding.
- Repeated seed runs.
- Mixed synthetic and manually created Sandbox payments.
- Interrupted synthetic seed runs.
- Concurrent seed and payment activity.
- Reset and subsequent reseeding.
- Deployment following manual Sandbox payments.

If a safe merge is impossible, reject unsafe seeding against that database
with a clear diagnostic.

Do not merely suppress discrepancy warnings.

Do not modify immutable journal history to eliminate duplicate sequences.

If historical sequence repair requires a separate baseline, mapping,
generation or reconstruction mechanism, design it explicitly.

Preserve the integrity of checkpoints and audit evidence.

---

# 14. HISTORICAL FINANCIAL FORENSICS

Build a reusable, read-only financial reconciliation utility.

Prefer integration into the existing core-rs or pgctl administrative tooling
according to repository architecture.

The utility must safely audit a selected execution plane and database.

It must support:

- Dry-run by default.
- Environment verification.
- Read-only analysis.
- Consistent database snapshots.
- Currency filters.
- Merchant filters.
- Wallet filters.
- GL account filters.
- Payment attempt filters.
- Date range filters.
- Journal reference filters.
- Pagination or bounded batches.
- Machine-readable output.
- Human-readable summaries.
- Evidence-based findings.
- Repeatability.

Do not unnecessarily lock operational financial tables.

Do not perform an unrestricted full-history scan on every normal API request.

Use efficient SQL, appropriate indexes, keyset pagination and bounded
reconciliation jobs.

Classify findings using explicit stable diagnostic codes.

At minimum detect:

PAYMENT_WALLET_ACCOUNT_MISMATCH
PAYMENT_MISSING_WALLET_CREDIT
PAYMENT_DUPLICATE_WALLET_CREDIT
PAYMENT_WRONG_MERCHANT_CREDIT
PAYMENT_WRONG_CURRENCY_CREDIT
PAYMENT_WRONG_ENVIRONMENT_CREDIT
PAYMENT_INCORRECT_NET_AMOUNT
PAYMENT_MISSING_JOURNAL
PAYMENT_DUPLICATE_JOURNAL
PAYMENT_UNEXPECTED_JOURNAL
PAYMENT_JOURNAL_REFERENCE_MISMATCH
PAYMENT_ACCOUNT_SNAPSHOT_MISSING
WALLET_GL_MAPPING_MISMATCH
WALLET_ORPHAN_GL_ACCOUNT
WALLET_AMBIGUOUS_GL_ACCOUNT
WALLET_BALANCE_MISMATCH
WALLET_PROJECTION_MISMATCH
GL_ACCOUNT_TYPE_MISMATCH
GL_ACCOUNT_OWNER_MISMATCH
GL_SHARD_BALANCE_MISMATCH
GL_SHARD_SEQUENCE_DUPLICATE
GL_SHARD_SEQUENCE_GAP
GL_SHARD_SEQUENCE_REGRESSION
GL_CHECKPOINT_MISMATCH
REFUND_WRONG_WALLET
REFUND_EXCEEDS_ORIGINAL_CREDIT
REFUND_COMMISSION_MISMATCH
CHARGEBACK_WRONG_WALLET
CASHOUT_WRONG_WALLET
SETTLEMENT_WRONG_CLEARING_ACCOUNT
SETTLEMENT_DUPLICATE_SWEEP
SETTLEMENT_FEE_MISMATCH
PLATFORM_INCOME_MISMATCH
PROVIDER_FEE_MISMATCH
JOURNAL_UNBALANCED
JOURNAL_CURRENCY_MISMATCH
JOURNAL_MISSING_SOURCE_EVIDENCE
IDEMPOTENCY_ECONOMIC_CONFLICT
SYNTHETIC_PROJECTION_OVERWRITE
HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED

Names may follow existing repository naming conventions.

For each finding provide:

- Severity.
- Environment.
- Currency.
- Merchant ID where applicable.
- Wallet ID where applicable.
- Account ID.
- Source business entity.
- Source transaction reference.
- Journal ID.
- Expected amount.
- Actual amount.
- Difference.
- Expected account ID.
- Actual account ID.
- Evidence supporting the conclusion.
- Confidence.
- Recommended remediation category.
- Whether maker-checker is required.
- Whether automatic projection repair is safe.
- Whether historical economic correction is required.
- Whether investigation is blocked by insufficient evidence.

Do not expose secrets, customer PII, confidential AML details, ciphertext,
credentials or authentication material.

Run this tool against the existing local Sandbox database in read-only mode.

Produce a complete scoped findings report.

Specifically locate every successful payment where the actual merchant
wallet journal line differs from its pinned wallet_gl_account_id.

Also examine historical records where the payment attempt no longer exists.

Classify them as unresolved unless reliable historical evidence establishes
the expected wallet.

Never fabricate the missing association.

---

# 15. SAFE HISTORICAL CORRECTION

Implement or extend an existing controlled financial correction workflow.

Distinguish three cases.

## Case A — Economically incorrect journal

The journal is balanced but an amount was posted to the wrong account.

Correction requires an authorized compensating entry.

## Case B — Correct journal, incorrect projection

The immutable journal is economically correct but stored balances,
checkpoints or shard projections are incorrect.

Correction requires an authorized projection reconstruction.

Do not create a new economic journal merely to compensate for a projection
error.

## Case C — Incorrect journal and incorrect projection

First establish authoritative historical evidence.

Determine the correct order of reconstruction and economic correction.

Prevent double repair.

Reconcile the complete account state before and after the operation.

Every correction must:

- Have a stable correction ID.
- Reference the original journal.
- Reference the original business event.
- Reference the reconciliation finding.
- Record the expected and actual accounts.
- Record the verified amount.
- Record a meaningful reason.
- Record the maker.
- Record the checker.
- Prevent self-approval.
- Be idempotent.
- Reject stale correction evidence.
- Be atomic.
- Produce an audit event.
- Produce the required outbox event.
- Update projections through the normal ledger pipeline.
- Preserve the original journal.
- Be traceable from both source and destination accounts.
- Be verifiable after execution.
- Prevent replay and duplicate compensation.

Revalidate the financial state at execution time after approval.

Prevent a correction from being executed if another refund, reversal,
adjustment or correction has changed the underlying exposure unexpectedly.

Do not create corrections that would cause unauthorized negative balances,
invalid overdrafts or duplicate economic effects.

---

# 16. SPECIFIC CORRECTION FOR THE REPORTED PAYMENT

Investigate this payment again immediately before preparing a correction:

PA-MY8IUI9Y-6450233831

Original journal:

01a2c131-e429-73a1-87f7-bf71b52cb628

Incorrect credited account:

01a29f55-55ef-72f9-ade9-9e77c6fc6a2f

Correct intended account:

01a2c130-c55b-77a9-bf1b-d8c58a0cd0cd

Correct intended wallet:

01a2c130-c561-7469-80d6-7c7ea9e2e198

Expected economic correction, subject to fresh evidence and approval:

DEBIT  MERCHANT_WALLET
       01a29f55-55ef-72f9-ade9-9e77c6fc6a2f
       24.2500 LYD

CREDIT MERCHANT_WALLET
       01a2c130-c55b-77a9-bf1b-d8c58a0cd0cd
       24.2500 LYD

Before proposing this correction confirm:

- The original 24.2500 credit still exists.
- The source GL account was incorrectly selected.
- Both GL accounts belong to the expected merchant.
- The correct wallet remains eligible.
- The payment has not been refunded.
- The payment has not been reversed.
- A chargeback has not changed the exposure.
- No prior correction already exists.
- No other migration or repair has transferred the funds.
- Source and destination projection integrity is understood.
- The amount remains economically outstanding.
- The correction is consistent with historical merchant liabilities.

The correction must not re-post:

- Customer payment.
- Gateway clearing receivable.
- Platform commission.
- Gateway fee expense.
- Gateway fee accrual.
- Provider charge.

Only reclassify the merchant liability where that is the verified
economic requirement.

Expected results, assuming no intervening wallet movements:

Intended wallet balance before correction:
500.0000 LYD

Intended wallet balance after correction:
524.2500 LYD

Incorrect account balance movement:
-24.2500 LYD

Total merchant liabilities across both accounts:
Unchanged.

Platform income:
Unchanged.

Gateway expenses:
Unchanged.

Gateway clearing:
Unchanged.

Platform net revenue:
Unchanged.

Customer charged amount:
Unchanged.

Independently verify the corrected journal and balances.

If approval has not yet been provided, prepare the maker-checker proposal
and report its identifier, status and exact expected financial effects.

Never claim the wallet has been corrected before verifying the actual
result.

---

# 17. DATABASE CONSTRAINTS AND DEFENSE IN DEPTH

Inspect PostgreSQL 18 constraints, indexes, triggers and financial
relationships.

Identify financial relationships that currently rely entirely on
application code.

Evaluate appropriate use of:

- Foreign keys.
- Composite foreign keys.
- Check constraints.
- Unique constraints.
- Partial unique indexes.
- Transaction-safe validation.
- Deferred constraints where justified.
- Immutable financial snapshots.
- Durable historical account mappings.
- Explicit account lifecycle states.
- Unique economic event references.
- Shard sequence guarantees appropriate to partitioning.
- Approval and correction linkage constraints.

Avoid adding incorrect constraints that prohibit valid business workflows.

Do not add uniqueness on merchant_id plus currency if multiple merchant
wallets in the same currency are legitimate.

Design migrations safely for existing databases.

Include:

1. Pre-migration data investigation.
2. Detection of incompatible historical records.
3. Non-destructive migration strategy.
4. Safe backfill where evidence is sufficient.
5. Explicit unresolved-data handling.
6. Validation.
7. Rollback or forward-recovery strategy.
8. Performance and locking analysis.
9. PostgreSQL 18 compatibility.
10. Updated schema metadata and generated artifacts.

Never modify previously released migrations.

Never edit frozen financial evidence or transcript snapshots.

Do not introduce another database engine.

---

# 18. BALANCE, PROFITABILITY AND REPORTING CONSISTENCY

Audit every financial balance and earnings surface.

Include:

- Admin wallet list.
- Admin wallet detail.
- Merchant wallet list.
- Merchant wallet detail.
- Merchant dashboard.
- Application financial summary.
- Payment detail.
- Payment Financials tab.
- Financial journal detail.
- GL account detail.
- GL shard detail.
- Liquidity dashboard.
- Profitability dashboard.
- Settlement reports.
- Reconciliation dashboards.
- Wallet statements.
- Merchant financial exports.
- Finance exports.
- Dynamic report engine outputs.
- Sandbox mirror views.
- Synthetic and UAT reports.
- Any cached dashboard aggregates.

Verify:

- Natural account signs are applied exactly once.
- Debit-positive storage conventions are respected.
- Period movements are not mixed with all-time balances.
- A payment amount is not mistaken for platform income.
- Merchant net amount is not mistaken for actual wallet credit.
- Accrued provider costs are not counted twice.
- Full refund principal is not deducted as reversed commission.
- Refunded commission is correctly accounted for.
- Chargeback losses are distinguished from reserve balances.
- Current earnings include appropriate posted adjustments.
- Fee variance entries are attributed correctly.
- Missing amounts remain distinguishable from zero.
- Restricted users cannot infer hidden financial figures.
- Currency filtering is correct.
- Timezones and reporting windows are correct.
- The correct wallet is shown for each payment.
- The API and UI expose actual posted financial outcomes.

Review the recently added platform earnings implementation and ensure it
does not conceal misdirected wallet postings.

A payment can have correct platform revenue and an incorrect merchant
wallet credit.

These must be independently validated.

Review the existing historical Sandbox discrepancy query for performance.

Keep full-history work off interactive requests on both execution planes.
Use indexed reads and the incremental results described in §22.2. Show the
age and coverage of reconciliation separately from current wallet balances.
Keep the existing warning until a fresh check verifies the discrepancy is
resolved. A failed or incomplete check must never clear an earlier finding.

---

# 19. REQUIRED ADMIN UI IMPROVEMENTS

Implement missing financial integrity visibility using the shared @pg/ui
design system.

Follow the existing Vue 3.6 Vapor, TypeScript, accessibility, bilingual,
RTL, light/dark mode and UI governance rules.

Do not implement custom raw controls or duplicate shared components.

All user-facing strings must have English and Arabic translations.

## 19.1 Payment Financials tab

Add a dedicated wallet posting verification section.

Display:

- Intended merchant.
- Intended wallet name.
- Intended wallet ID.
- Intended wallet GL account.
- Actual credited wallet.
- Actual credited GL account.
- Expected merchant credit.
- Actual posted merchant credit.
- Difference.
- Currency.
- Confirmation journal reference.
- Financial posting status.
- Correction journal references.
- Reconciliation status.

Provide clear statuses such as:

VERIFIED
PENDING
MISSING_POSTING
ACCOUNT_MISMATCH
AMOUNT_MISMATCH
MULTIPLE_POSTINGS
CORRECTION_PENDING
CORRECTED
HISTORICAL_EVIDENCE_UNAVAILABLE
RESTRICTED

For the reported transaction before correction, the UI should explicitly
show:

Expected credit: 24.2500 LYD
Posted credit to intended wallet: 0.0000 LYD
Credit to different GL account: 24.2500 LYD
Difference: 24.2500 LYD
Status: ACCOUNT_MISMATCH

Display a prominent financial warning for authorized users.

Provide working links to relevant wallets, accounts, journal entries,
correction requests and reconciliation findings.

Do not expose unauthorized merchant or confidential data.

## 19.2 Wallet detail

Display independently:

- Current posted balance.
- Available balance.
- Reserved balance where applicable.
- Held balance where applicable.
- Pending financial movements.
- Last journal posting.
- Last verified checkpoint.
- Journal-derived balance where available.
- Projection balance.
- Reconciliation difference.
- Integrity status.
- Last reconciliation timestamp.
- Unresolved posting exceptions.
- Related corrective entries.

Only display financial metrics with valid authoritative sources.

Do not invent totals or expose misleading placeholders.

Provide an accessible wallet movement history that can explain each
balance change.

## 19.3 Journal entry detail

Display:

- Exact GL account ID per line.
- Account type.
- Account owner where authorized.
- Associated wallet where applicable.
- Gateway scope where applicable.
- Credential scope where authorized.
- Currency.
- Debit.
- Credit.
- Economic source reference.
- Account identity verification status.
- Original journal and reversal relationships.
- Correction relationships.

Show mathematical balance and semantic integrity separately.

A journal that has equal debit and credit totals but incorrect account
ownership must not be presented as fully healthy.

## 19.4 Financial integrity dashboard

Create or extend the appropriate Admin Finance page.

Provide:

- Total financial events checked.
- Verified postings.
- Wrong-wallet postings.
- Missing wallet credits.
- Duplicate credits.
- Incorrect account ownership.
- Projection mismatches.
- Invalid shard sequences.
- Checkpoint discrepancies.
- Orphan accounts.
- Historical unresolved records.
- Pending corrections.
- Corrected incidents.
- Unresolved financial exposure by currency.
- Last completed audit.
- Audit freshness.
- Audit coverage and execution plane.

Support filters by:

- Environment.
- Currency.
- Merchant.
- Application.
- Wallet.
- Account.
- Payment reference.
- Journal reference.
- Finding category.
- Severity.
- Date.
- Resolution status.

Provide:

- Authorized investigation workflow.
- Read-only reconciliation.
- Correction proposal through maker-checker.
- Correction evidence.
- Links to source transaction and actual journal.
- Shared XLSX export.
- Appropriate loading, empty, permission-denied and error states.

Never implement a direct unrestricted "Fix balance" button.

Do not allow a dashboard to claim everything is healthy when an audit
has not run or its coverage is incomplete.

## 19.5 Merchant UI

Ensure merchants can see an accurate breakdown of their wallet movements
and settlement status.

Do not expose another merchant's information.

Do not expose confidential internal financial diagnostics.

If a payment has succeeded externally but its merchant financial posting
requires reconciliation, display an appropriate customer-safe or
merchant-safe status.

Avoid falsely reporting that funds have reached the merchant wallet.

---

# 20. AUTOMATED FINANCIAL INTEGRITY MONITORING

Implement an efficient, durable financial integrity monitoring mechanism
using existing worker infrastructure where appropriate.

It must detect:

- Successful payments without required ledger postings.
- Payments credited to an incorrect wallet.
- Missing or duplicate payment credits.
- Invalid ownership.
- Cross-currency mistakes.
- Cross-environment mistakes.
- Orphan accounts receiving new financial postings.
- Shard balance drift.
- Sequence gaps or regressions.
- Checkpoint discrepancies.
- Unreconciled settlements.
- Unreversed fee accruals.
- Duplicate refunds.
- Incorrect reversal destinations.
- Unresolved posting exceptions.

Use:

- Durable cursors.
- Bounded batches.
- Idempotent findings.
- Deduplication.
- Safe concurrent execution.
- Minimal locking.
- Retry policies.
- Appropriate alerting.
- Clear severity levels.
- Operational metrics.
- Audit freshness indicators.

Avoid scanning the entire financial history continuously.

Support an explicit authorized full-history audit when needed.

Do not allow the monitoring worker to perform unauthorized economic
corrections.

Detect, classify, alert and prepare controlled remediation.

---

# 21. REQUIRED AUTOMATED TEST MATRIX

Write real, production-grade tests.

Do not rely exclusively on mocked ledger adapters.

Use isolated PostgreSQL 18 and Redis environments.

Include unit tests, integration tests, end-to-end tests, failure-injection
tests, property-based tests where appropriate, and concurrency tests.

## 21.1 Exact reproduction of the reported incident

Create a merchant with:

- Historical orphan MERCHANT_WALLET GL account A.
- An existing wallet B.
- An additional active wallet C.
- All denominated in LYD.
- The same merchant as owner.
- Account A ordered before accounts B and C.

Create an application linked to wallet C.

Start wallet C at 500.0000 LYD.

Confirm a payment of 25.0000 LYD.

Commission = 0.7500 LYD.
Gateway fee = 0.3000 LYD.
Merchant net = 24.2500 LYD.

Assert:

- Payment status is SUCCEEDED.
- Exactly one confirmation journal exists.
- Exactly one required wallet credit exists.
- The wallet credit GL account is exactly wallet C's GL account.
- Wallet A remains unchanged.
- Wallet B remains unchanged.
- Wallet C becomes 524.2500.
- Gateway clearing increases by 25.0000.
- Platform income increases by 0.7500.
- Gateway expense increases by 0.3000.
- Gateway fee accrual increases by 0.3000.
- Platform net revenue increases by 0.4500.
- Journal debits equal credits.
- Every affected shard is correct.
- The account resolver cache does not change the outcome.
- The audit event and outbox event exist once.

Demonstrate that the regression test fails on the original defective
implementation and passes after remediation.

## 21.2 Multiple wallet isolation

Test:

- One merchant with two wallets in the same currency.
- One merchant with ten wallets in the same currency.
- Two applications assigned to different wallets.
- Multiple links assigned to different wallets.
- Wallets with identical names.
- Different merchants using the same currency.
- Multiple currencies.
- Different wallet creation orders.
- Different UUID ordering.
- Historical orphan accounts.
- Inactive wallet accounts.
- Recreated wallets.
- Archived wallets.
- Wallet reassignment during payment processing.
- Stale cached account resolutions.

Run the same tests with both cold and warm caches.

## 21.3 Invalid account identity

Reject or safely quarantine:

- Missing wallet GL ID.
- Malformed wallet GL ID.
- Nonexistent GL account.
- Wrong account type.
- Wrong merchant.
- Wrong wallet.
- Wrong currency.
- Wrong environment.
- Wallet ID and GL ID disagreement.
- Ambiguous merchant-level lookup.
- Archived account selected for a new payment.
- Explicit account ID that fails ownership checks.
- Missing account after provider success.
- Account eligibility changes during execution.

Assert that every rejection preserves external payment evidence and
does not produce a partial financial posting.

## 21.4 Payment lifecycle tests

Test:

- Synchronous success.
- Webhook success.
- Poll success.
- Manual inquiry success.
- Duplicate callback.
- Concurrent duplicate callback.
- Timeout followed by success.
- UNKNOWN followed by success.
- Failed attempt followed by retry success.
- Success after application wallet reassignment.
- Success after service restart.
- Recovery after ledger failure.
- Reconciliation-confirmed payment.
- Every supported ownership and fee-bearer model.

## 21.5 Refund and chargeback tests

Test:

- Full refund.
- Partial refund.
- Three partial refunds including fractional rounding.
- Duplicate refund.
- Concurrent refund.
- Refund after wallet reassignment.
- Refund after provider credential rotation.
- Chargeback after partial refund.
- Chargeback after cash-out.
- Dispute reversed.
- Original misdirected payment followed by refund.
- Corrected payment followed by refund.
- Refund during pending correction.

Verify the exact account IDs and correct financial movements in every case.

## 21.6 Concurrency tests

At minimum test:

- 100 simultaneous payments to one wallet.
- 100 simultaneous payments distributed across multiple wallets.
- 1,000 concurrent confirmations using the existing stress-test framework.
- Simultaneous confirmation and wallet reassignment.
- Simultaneous confirmation and wallet closure.
- Concurrent confirmation and refund.
- Concurrent confirmation and cash-out.
- Concurrent duplicate webhooks.
- Concurrent correction requests.
- Concurrent settlement and reconciliation workers.
- Concurrent account cache misses.
- Multiple service instances.
- Shard scaling during active payment processing.

Assert:

- No money creation.
- No money loss.
- No incorrect account selection.
- No duplicate economic postings.
- No duplicate wallet credits.
- No unintended negative balance.
- No broken shard projections.
- No lost updates.
- No sequence reuse.
- No unexplained deadlocks.
- No partial transaction persistence.

## 21.7 Sandbox lifecycle tests

Test:

- Fresh Sandbox.
- Seeded Sandbox.
- Repeated seeding.
- Sandbox reset.
- Merchant reset.
- Wallet recreation.
- Synthetic history followed by real Sandbox payments.
- Real Sandbox payments followed by synthetic seeding.
- Local redeployment.
- Repeated local redeployment.
- Interrupted seeding.
- Historical financial retention.
- Financial audit after reset.
- Projection reconstruction after historical data changes.

Ensure Sandbox operational workflows preserve the financial accounting
contract.

## 21.8 Reconciliation and correction tests

Test:

- Correctly balanced journal posted to the wrong wallet.
- Correct journal with incorrect shard balance.
- Missing journal line.
- Duplicate economic posting.
- Orphan account with historical evidence.
- Orphan account without sufficient evidence.
- Duplicate shard sequence.
- Incorrect checkpoint.
- Correctable historical posting.
- Ambiguous historical posting.
- Replayed correction.
- Stale approval.
- Maker attempting to approve their own correction.
- Unauthorized correction.
- Failure halfway through correction.
- Corrected payment displayed in the UI.

The audit must detect all intentionally created defects.

A successful debit-equals-credit check alone must never satisfy these tests.

---

# 22. PERFORMANCE AND SCALABILITY REQUIREMENTS

## 22.1 Measure first and protect the payment path

Maximize **correct, durable payments per second** at the same resource budget.
Protect p95 and p99 latency at the same offered load. Require a demonstrated
gain and no measured regression under the decision rule in §22.5. Financial
safety, authorization, isolation and durability are independent release gates.

1. Before changing code, capture the starting commit and a reproducible copy
   of the actual source tree, including relevant uncommitted changes. Exclude
   credentials, customer data, generated binaries and runtime state. Never
   reset the user's checkout. Build the baseline and candidate separately.
2. Reproduce §21.1 on the baseline in an isolated fixture. Save expected and
   observed account IDs and deltas. Count a wrong credit as a failure, even
   when the request returned HTTP 200. Keep failed cases in the correctness
   report. Never use incorrect or skipped work as a speed reference.
3. For workloads the original fails, build a minimal correct reference with
   the required validations and identical financial outcomes. Compare the
   optimized version with that reference. For already correct paths, compare
   against the original too. Freeze references before tuning.
4. Profile the dominant costs by stage. Rank changes by measured saved time,
   contention and resource cost. Test one hypothesis at a time, retain the
   simplest verified winner, then rerun the integrated candidate. Preserve
   the correctness fix even when discarding a slower optimization.

## 22.2 Target the actual bottlenecks

Inspect the current code before applying these options. Record the SQL count,
round trips and lock order before and after each change.

| Path | First optimization to evaluate | Required proof |
| --- | --- | --- |
| Wallet pin and scoped accounts | In the flow adapter, carry the pinned GL ID on the individual wallet line. Keep the batched lookup in `pg-ledger/src/accounts.rs`. In `poster.rs`, evaluate enriching the existing currency check with type, owner, wallet binding, eligibility and shard width in a single set-based read over distinct IDs. | Direct, scoped, context and cache hits pass the same checks. No query per line, duplicate width lookup or extra round trip on the common successful path. Two lines of the same type retain their separate identities. |
| Concurrency and replay | Reuse the caller's transaction and the sorted, folded shard upsert. Coordinate changes to mutable bindings through compatible locks or version checks. Keep retries bounded and replay lookup indexed. | A concurrent closure, transfer, reassignment or scale-up cannot invalidate a checked posting. Independent wallets can progress concurrently. Opposite-direction transfers share a deterministic lock order. |
| Cache and allocations | Deduplicate metadata reads without collapsing journal lines. Benchmark bounded caches, typed keys and preallocated collections under skew. Cache only data whose validity can be established at posting time. | Warm, cold, stale and evicted entries produce identical account IDs. Cardinality, memory and contention remain bounded. No cached decision substitutes for current authority. |
| Payment details and wallet lists | Fetch linked journals and adjustments in bulk. Inspect legacy fee-variance reference predicates for index use. Aggregate at the intended grain before joining, and page parent rows first. | No fan-out double counting, per-row requests or growth with unrelated history. Include late adjustments and preserve redaction. |
| Profitability and integrity screens | Replace request-time full-history comparison in `admin_ledger/finance.rs` with a durable, versioned audit result from §20. Read current posted balances separately. | Compare both sides at the same cutoff. Show scope, timestamp, lag and incomplete or stale status. Preserve warnings and never present stale data as verified. |
| Audit, exports and repair | Use indexed keyset batches, bounded worker concurrency, a small separate connection budget and streaming output. Persist progress atomically with findings. | Restart, reordering, late commits and retries neither skip nor double-count evidence. A full audit can pause and resume without starving checkout or retaining a long primary transaction. |

For incremental checks, use a commit-safe cursor or durable work queue and
periodic independent reconciliation. A timestamp, largest UUID or sequence
allocated before commit alone can miss a late transaction. Prove coverage with
an out-of-order commit test. Use a consistent isolated snapshot for historical
parity when short batches cannot guarantee a common cutoff. Revalidate against
the authoritative database before correction.

Bound background work by measured spare capacity. Back off on rising pool
wait, lock waits, replication lag or checkout p99. Record the thresholds,
resume conditions and maximum permitted audit lag before the run. Measure
catch-up after a burst. Never achieve a speedup by letting queues grow,
suppressing findings or omitting required work.

Use PostgreSQL 18 plans and `pg_stat_statements` to identify excess buffers,
row multiplication, sequential scans, WAL, spills and lock waits. Test plans
at realistic cardinalities, including skewed merchants and old partitions.
Use `EXPLAIN (ANALYZE, BUFFERS, WAL, SETTINGS)` only in the isolated lab for
statements safe to execute there. Measure index write amplification and
migration lock time before retaining an index. Keep durability, synchronous
commit, ledger checks, audit and outbox semantics intact.

## 22.3 Benchmark tools and workloads

Use a disposable, migrated PostgreSQL 18 cluster with separate main, audit and
log databases, isolated Redis and emulated rails. Verify database identity and
execution plane before writing fixtures. Never benchmark against the affected
wallet, the user's operational Sandbox, Live or production. Build both variants
in release mode using matching toolchains and flags. Run timing trials alone,
without builds, tests, deployments or competing agents on the measurement host.

From the repository root, with the isolated test environment already configured,
use these commands as starting points. Run each timing stage from a reproducible
fixture. The ledger command writes scratch accounts and journals.

```bash
# Correctness and storage integration checks, outside the timed trials.
REQUIRE_DB_TESTS=1 ./scripts/run-benchmarks.sh

# Build once per variant, then run the timed harness.
(cd backend-rs && cargo build --locked --release -p pg-bench)
backend-rs/target/release/pg-bench --json ledger \
  --posters 1,8,16,32,64 --duration 60s --shards 16

# In a dedicated instrumented trial, capture counters before and after load.
./scripts/perf/check-query-buffers.sh --snapshot
# Run the representative workload here.
./scripts/perf/check-query-buffers.sh
```

Capture each JSON result separately. Validate all requested stages, positive
sample counts, zero unexpected failures and every invariant field. Inspect
`backend-rs/bins/pg-bench/src/ledger.rs` for the actual coverage. Its two-line
adjustment with explicit IDs measures the poster. It does not exercise the
full checkout resolver, five-line confirmation or wallet reassignment. Extend
the harness with real wallet fixtures if stricter binding requires them.
Never exempt a benchmark account from the production checks.

Use §3.7 of `project-design/parts/08-testing/03-benchmarks.md` to choose
contention cases. The historical W4 run peaked at 11,060.7 postings/s with
16 posters and fell to 9,294.1 with 64, while p99 rose from 2.37 to 32.89 ms.
Re-measure the curve on this host. Choose the highest sustainable throughput
inside the tail latency and resource limits. Increasing pool size, shard
width or concurrency requires a separate paired experiment.

Run the existing `pg-bench` checkout journey with the isolated lab configuration
and `--profile as-deployed`. Preserve shipped limits. Verify the offered rate,
completed rate, saturation point and reason for every rejection. Use a dedicated
in-process or isolated service harness where limits prevent a capacity test.
Report service capacity separately from end-to-end throughput.

| Workload | Required variants | Verify after every stage |
| --- | --- | --- |
| Ledger and confirmation | 1, 8, 16, 32 and 64 posters, hot wallet, many wallets, historical orphans, 2-line and 5-line entries, same-type transfers, cold and warm cache | Exact destinations, signed movements, one journal and required outbox/audit evidence per economic event, shard parity and sequences |
| Checkout and recovery | Fixed arrival rates at low, normal and near-saturation baseline load, a burst, duplicate callbacks and retries, concurrent inquiry, refund and settlement | Customer charges, outstanding exceptions, correct useful throughput, end-to-end latency including queueing and retry time |
| Reads and reporting | Wallet list/detail, attempt Financials, profitability, exports and integrity dashboard at current and 10× history with the same page sizes | Query count, rows and buffers, API and browser p95/p99, response bytes, exact totals, authorization and freshness |
| Mixed operations | Same foreground workload with audit idle, incremental audit active and full reconciliation active, followed by catch-up | Foreground performance, audit rows/s, queue depth and age, bounded lag, connection headroom, no missed or repeated findings |
| Sustained load | At least 30 minutes at a fixed sustainable rate, including cache churn, checkpoints and worker restarts | RSS trend, pool waits, WAL, retries, lock contention, steady throughput and drained backlog |

Keep the §21 stress cases, including 1,000 simultaneous confirmations, as
separate correctness and recovery tests. Do not use burst completion time as
sustained throughput. For paired comparisons hold the original offered rates
constant. For capacity, increase offered load separately until the same
latency, error and queue stability limits are reached. Include missed arrivals
and timeouts in the results so a slower server cannot look faster by accepting
less work.

## 22.4 Reproducible measurements

- Record machine, CPU quota, memory, storage, PostgreSQL settings, durability,
  schema, indexes, shard widths, pool sizes, worker counts, fixture seed,
  traffic mix, build identity and benchmark version. Keep resource budgets
  equal. Document any necessary schema differences.
- Run baseline against itself first to quantify variability. Freeze the
  workload, primary metrics, absolute service limits, sample size and
  statistical method before comparing candidates. Exclude a trial only for
  a predeclared infrastructure failure and retain its evidence.
- Use at least ten independent paired trials for each release-critical
  comparison, balanced between baseline-first and candidate-first order.
  Restore equivalent state between trials. Separate cold starts from warmed
  runs. Warm for at least 30 seconds before steady-state measurement and
  measure for at least 60 seconds. Extend runs for enough tail samples.
  Avoid timing fixture creation, compilation and teardown.
- Measure p50, p95 and p99 from latency histograms, including queue time.
  Keep per-trial distributions. Never average percentiles across stages.
  Record offered requests, successful unique economic events, duplicates,
  rejected requests, errors, timeouts, retries and time to durable completion.
- Record service and database CPU per successful event, process RSS, peak
  memory, SQL calls, network round trips, buffers, WAL bytes, commits, pool
  wait, lock wait, deadlocks, cache behavior, background throughput and lag.
  Validate instrumentation coverage. A missing CPU counter or statement below
  the query guard's minimum call count is missing evidence, not a zero cost.
- Retain sanitized raw samples, query plans, exact commands, trial ordering
  and a machine-readable comparison. Include a comparator test with injected
  slowdowns, missing stages, dropped work and incorrect wallet postings.

## 22.5 Release decision

The following are proposed gates for this remediation. Apply stricter
existing repository or service limits where they exist. Do not loosen a
threshold after seeing results.

| Gate | Pass condition |
| --- | --- |
| Financial integrity | All §21 assertions pass. Zero new unexplained differences, duplicate effects, lost events, unauthorized postings or unhandled failures. |
| Payment and ledger performance | At matched load, no regression in p95, p99 or CPU per correct event. At matched latency and error limits, no drop in sustained correct events/s. |
| Reads and workers | No regression in critical read p95/p99 or foreground performance under audit load. Workers meet freshness and recovery limits without a growing backlog. |
| Efficiency | No extra common-path SQL round trips, per-line queries, global locks, full-history request scans or expanded resource budgets. Investigate any increase in buffers, WAL, memory, waits or retries before release. |
| Improvement | At least one prespecified primary metric improves beyond measurement noise on a representative workload. A synthetic microbenchmark alone cannot satisfy this gate. |

For each primary metric and workload, compute paired differences with positive
values meaning improvement. Use candidate minus baseline for throughput and
baseline minus candidate for latency and CPU cost. Report absolute values,
relative changes where the baseline is nonzero, and simultaneous 95% confidence
intervals over paired trials using a documented multiple-comparison adjustment.
Use the whole paired trial as the sampling unit. Check deterministic limits
directly.

- **Pass** when all primary lower bounds are at least zero, all hard gates pass
  and at least one primary lower bound exceeds the predeclared noise floor.
- **Regressed** when a hard gate fails or an interval lies wholly below zero.
  Profile the cause, revise the implementation and repeat the comparison.
- **Inconclusive** when an interval crosses zero, coverage is incomplete or the
  improvement is indistinguishable from noise. Improve the experiment and
  repeat with a predeclared larger sample. Keep the rollout blocked if the
  evidence remains inconclusive.

Never average away a slower workload with a faster one. Do not trade financial
correctness for speed or reinstate a known wrong-wallet implementation to
recover throughput. If a safe fix still misses a target, keep the fix isolated,
document the remaining cost and continue optimizing before rollout.

---

# 23. DOCUMENTATION AND OPERATIONAL DELIVERABLES

Update the canonical project-design documentation.

Create or update appropriate documentation covering:

1. Root-cause analysis.
2. Financial posting architecture.
3. Exact account-resolution policy.
4. Wallet identity and lifecycle.
5. Account ownership matrix.
6. Financial scenario matrix.
7. Financial invariant catalogue.
8. Payment confirmation failure recovery.
9. Settlement and reversal identity.
10. Projection and checkpoint integrity.
11. Historical financial reconciliation.
12. Approved correction workflow.
13. Sandbox reset and seed safety.
14. Financial integrity monitoring.
15. Administrative investigation workflow.
16. Test coverage.
17. Remaining risks.
18. Deployment and rollback considerations.

Document all new APIs, response fields, database constraints, worker
configuration, commands, permissions and monitoring metrics.

Update project-design/TRACKER.md with dated entries.

Update generated project-design files using the official generator.

Never manually edit generated files.

If changing report-engine functionality, read and follow the mandatory
report-engine version, migration and transcript requirements.

Do not overwrite released report-engine transcript snapshots.

Provide a reusable operational runbook for:

- Running an integrity audit.
- Investigating an incorrect wallet balance.
- Tracing a payment to its financial postings.
- Identifying the exact destination GL account.
- Differentiating projection drift from economic posting errors.
- Preparing a correction proposal.
- Independent approval.
- Executing an approved repair.
- Verifying the corrected financial state.
- Handling unresolved historical evidence.
- Monitoring recurrence.

---

# 24. FULL VERIFICATION REQUIREMENTS

Run the smallest focused regression tests first.

Then run the complete repository verification gates from AGENTS.md.

At minimum:

bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts

cd backend-rs

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- routes check
sha256sum -c tests/golden-vectors/MANIFEST.sha256

Run applicable PostgreSQL schema checks, migration compatibility tests,
database-backed financial tests, projection tests, refund tests,
reconciliation tests and concurrency tests.

Run scripts/run-benchmarks.sh with an isolated approved test database.
This supplies correctness evidence. Run the separate timed workloads in
§22.3 and produce a machine-readable pass, regressed or inconclusive decision
under §22.5. Make the comparison fail closed on missing or incomplete data.
Run lightweight query-count, plan and semantic checks in ordinary CI and
reserve paired timing and soak tests for an isolated performance runner.

Provision isolated PostgreSQL 18, Redis and separate test audit/log
databases where required.

Use the application's actual migrations.

Do not allow essential database-backed tests to silently skip.

Use REQUIRE_DB_TESTS=1 where supported.

Run:

bun run ui:audit
bun run ui:icons:check
bun run ui:typecheck
bun run ui:test

Run all relevant frontend unit tests.

Build:

- admin-front
- merchant-front
- checkout-front
- fake-rails-front

Run companion-app and UAT Studio verification according to AGENTS.md.

Run Playwright tests for:

- Admin payment details.
- Admin wallet details.
- Merchant wallet details.
- Financial journal details.
- Sandbox mirror.
- Profitability.
- Reconciliation findings.
- Correction workflow.
- Restricted permissions.
- English and Arabic interfaces.

Run git diff --check.

Do not change tests merely to make failures disappear.

Every changed test expectation must be justified against an independently
verified business requirement.

Never weaken a regression assertion to conceal an implementation defect.

Investigate unrelated failures encountered during verification and classify
them honestly.

Fix genuine defects where they are within the authorized scope.

Report any remaining unrelated failures separately.

---

# 25. LOCAL DEPLOYMENT AND LIVE SANDBOX VERIFICATION

Before deploying, verify the §22.5 decision is Pass for the exact candidate
source and build configuration. Invalidate prior results when relevant code,
schema, configuration or workload changes. Do not deploy a regressed or
inconclusive candidate. Record the last verified safe release and a recovery
procedure that preserves posted events and pending corrections.

After completing and verifying the implementation:

Confirm deploy/deploy.local.env targets this machine and development.

Perform a regular full deployment:

./deploy/deploy.sh deploy/deploy.local.env --yes

Do not use --fast for this remediation deployment.

Do not skip:

- Preflight checks.
- State backup.
- Required server drill.
- PKI validation.
- Firewall checks.
- Migration safety checks.
- Service verification.
- Health verification.
- Watch window.

Follow every deployment safety rule from AGENTS.md.

Stop and request missing prerequisites if a required credential or
deployment safety gate fails.

Do not alter environment configuration to bypass deployment protections.

After deployment:

1. Verify all services.
2. Verify both core execution planes.
3. Verify the updated Admin and Merchant frontend bundles.
4. Verify the historical incident is accurately classified.
5. Verify the new financial integrity screens.
6. Verify the original payment still has exactly one original confirmation.
7. Verify the correction status through the authorized workflow.
8. Verify corrected balances if approval and execution were completed.
9. Create a separate authorized Sandbox test payment using an isolated
   test merchant and multiple wallets.
10. Independently verify the payment attempt, journal lines, shard balances,
    wallet API, merchant UI and Admin UI.
11. Verify a duplicate confirmation does not change balances again.
12. Verify a refund affects the intended wallet and accounts.
13. Re-run the integrity audit.
14. Confirm no new discrepancies were introduced.
15. Verify the next controlled redeployment cannot overwrite financial
    projections or wallet identity.
16. Compare post-deploy smoke latency, error rates, lock waits and worker lag
    against the verified reference at the same low load. Stop further rollout
    on regression, preserve evidence and use the documented safe recovery
    procedure. Keep heavy load tests in the disposable lab.

Do not perform real provider charges or move production money.

Do not use the user's original payment as a destructive test fixture.

Do not execute additional financial operations against the affected wallet
except through an approved corrective workflow.

---

# 26. IMPLEMENTATION TRACKING

Create a durable remediation tracker under the appropriate repository
documentation structure.

Maintain a table containing:

- Issue ID.
- Severity.
- Category.
- Description.
- Root cause.
- Affected environments.
- Affected financial workflows.
- Affected code paths.
- Historical exposure.
- Required remediation.
- Implementation status.
- Test status.
- Baseline and candidate identifiers, workload, observed delta and evidence.
- Performance decision and outstanding bottlenecks.
- Deployment status.
- Historical correction status.
- Remaining blockers.

Track the issue categories separately:

P0 — Wrong account or wrong merchant posting.
P0 — Duplicate or missing financial movement.
P0 — Unauthorized financial movement.
P0 — Financial projection corruption.
P0 — Cross-environment financial contamination.
P0 — Financial success without required durable posting.
P1 — Reconciliation or settlement inconsistency.
P1 — Incorrect refund or chargeback account.
P1 — Incorrect displayed financial balance.
P1 — Financial correction workflow deficiency.
P2 — Financial visibility, diagnostics and operability gaps.

Keep the tracker current as findings are discovered.

Do not mark an issue resolved because a code change was made.

Require evidence from the appropriate regression and integration tests.

Distinguish between:

- Root cause identified.
- Code fixed.
- Regression tested.
- Deployed.
- Historical exposure identified.
- Historical correction proposed.
- Historical correction approved.
- Historical correction executed.
- Financial state verified.

Do not merge these into a single ambiguous completion status.

---

# 27. FINAL ACCEPTANCE CRITERIA

The remediation is complete only when the following conditions are met
or an explicitly documented external approval dependency remains.

## Account correctness

- Every payment credits the exact intended wallet.
- Multiple wallets belonging to the same merchant remain isolated.
- No financial account is selected through arbitrary record ordering.
- Explicit account IDs are validated.
- Generic account resolution cannot override pinned financial identity.
- Historical orphan accounts cannot accidentally receive new payments.
- Account cache behavior cannot change economic results.
- Cross-merchant and cross-environment postings are prevented.

## Economic correctness

- All supported financial scenarios satisfy their economic invariants.
- Correct journals are posted exactly once.
- Refunds and reversals use verified original account relationships.
- Settlement reaches the correct clearing and treasury accounts.
- Platform earnings are correctly calculated.
- Accrued provider costs are not deducted twice.
- Merchant wallet credits match authorized merchant amounts.
- No financial success is falsely presented as completed.

## Projection correctness

- Every detected projection discrepancy is explained or classified.
- New postings update the correct account and shard.
- Checkpoint integrity is verified.
- Sequence allocation is safe.
- Seed and reset operations cannot corrupt existing projections.
- Historical reconstruction is auditable and repeatable.

## Historical remediation

- The reported incident is investigated using fresh evidence.
- Every similarly affected retained payment is identified.
- Historical unresolved records are explicitly identified.
- The correct compensating journal is prepared where justified.
- No unauthorized economic changes are made.
- Approved repairs are independently verified.
- No duplicate platform income or provider fee is created.

## User interface

- Admin payment details show expected versus actual wallet postings.
- Admin wallet details expose financial integrity status.
- Journal details expose exact account identities.
- Financial discrepancies are visible.
- Merchant balances are accurate.
- Restricted users cannot access unauthorized financial information.
- English and Arabic are supported.
- Existing shared UI governance passes.

## Performance

- The baseline reproduces the defect and the corrected workload passes §21.
- Every release-critical comparison in §22.5 passes, including mixed load.
- At least one primary improvement is demonstrated beyond measurement noise.
- Performance artifacts identify the exact tested build and resource budget.
- Post-deploy checks confirm healthy latency, errors and queue behavior.

## Verification

- Focused regression tests pass.
- Full Rust verification passes.
- PostgreSQL-backed suites pass.
- Relevant concurrency and failure tests pass.
- Frontend verification passes.
- Playwright verification passes.
- Documentation verification passes.
- Local full deployment succeeds.
- Post-deployment financial verification succeeds.

---

# 28. REQUIRED FINAL RESPONSE

Return a detailed executive and technical report containing:

## A. Executive summary

- Overall financial integrity status.
- Whether the confirmed root cause was reproduced.
- Whether new payments are now correctly posted.
- Whether the historical reported payment has been corrected.
- Whether historical discrepancies remain.
- Whether the system is financially safe for production consideration.

Do not declare production readiness without adequate evidence.

## B. Discovered defects

For every defect provide:

- Severity.
- Business impact.
- Exact root cause.
- Relevant file paths and symbols.
- Affected workflows.
- Financial exposure where measurable.
- Implemented fix.
- Regression test.

## C. Historical reconciliation

Provide a table by currency containing:

- Payments examined.
- Correct payments.
- Wrong-wallet credits.
- Missing credits.
- Duplicate credits.
- Wrong-owner postings.
- Incorrect amounts.
- Orphan accounts.
- Projection discrepancies.
- Total affected financial exposure.
- Safely correctable findings.
- Findings requiring independent approval.
- Unresolved findings.

Do not add amounts from different currencies together.

## D. Original incident

Provide evidence for:

- Original payment reference.
- Original journal.
- Intended wallet.
- Actual credited account.
- Correct account.
- Original wallet balance.
- Expected wallet balance.
- Correction journal or pending correction proposal.
- Actual verified final wallet balance.
- Platform income before and after.
- Gateway fees before and after.
- Integrity status.

## E. Changed files

Summarize changes by subsystem.

## F. Tests and benchmarks

Provide actual command results, test counts, failures, skips, retries,
ignored tests and performance measurements.

For each workload report baseline, candidate, units, sample size, paired
change, confidence interval, decision and artifact location. Call out the
worst affected scenario and the largest verified improvement. Separate
direct postings/s from completed payments/s. Report against the historical
single-node targets of 4,500 ledger postings/s and 1.0 ms application CPU
per posting from project-design/parts/08-testing/03-benchmarks.md. These
targets provide context. Use the measured baseline to detect regressions.

## G. Deployment

Provide:

- Release identifier.
- Deployment mode.
- Deployment target.
- Stage results.
- Health verification.
- Watch-window result.
- Browser verification.
- Post-deployment financial reconciliation results.

## H. Remaining risks and required decisions

Clearly identify any remaining:

- Approval dependencies.
- Historical data ambiguity.
- Unsupported scenarios.
- Incomplete reconciliation.
- Unresolved financial discrepancies.
- Required operator actions.

Do not claim that an incorrect historical wallet was repaired when only
the forward-looking code defect was fixed.

---

# 29. FINAL DIRECTIVE

Think like an auditor responsible for every unit of customer and merchant
money.

A journal is financially correct only when all relevant properties agree:

- Correct business event.
- Correct economic interpretation.
- Correct amount.
- Correct account.
- Correct wallet.
- Correct merchant.
- Correct currency.
- Correct environment.
- Correct ownership.
- Correct direction.
- Correct timing.
- Correct idempotency.
- Correct projection.
- Correct reversal behavior.
- Correct audit evidence.

A balanced journal is necessary but insufficient.

A successful API response is insufficient.

A successful deployment is insufficient.

A passing unit test is insufficient.

A matching total across all merchants is insufficient.

The system must demonstrate that every financial movement reaches its
exact authorized destination, exactly once, with independently verifiable
accounting evidence.

Begin with the read-only investigation and §22.1 baseline capture.

Do not stop at the first identified bug.

Complete the implementation, audit, remediation tooling, regression tests,
documentation, full local deployment and post-deployment verification.

Preserve historical financial evidence throughout.
