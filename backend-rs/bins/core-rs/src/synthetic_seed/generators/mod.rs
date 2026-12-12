//! The synthetic generators (ports of `core-back/prisma/syntheticSeeder/generators/**`).
//!
//! | Module | TypeScript | Output |
//! | :--- | :--- | :--- |
//! | [`g01_admin`] | `01_adminAndStaffGenerator.ts` | 13 staff seats, the disabled system drafter, 7 velocity rules, 5 AML rules |
//! | [`g02_merchants`] | `02_merchantCohortGenerator.ts` | merchants, join-request chains, KYB document chains, owners, wallets + GL, applications, tokens, POS, merchant credentials, commission profiles, historical default |
//! | [`g03_gateway`] | `03_gatewayLifecycleGenerator.ts` | later gateway versions/environments/auth/settings/evidence, webhook channels, statement sources, route health |
//! | [`g04_links_attempts`] | `04_linksAndAttemptsGenerator.ts` | payment links, attempt groups, attempts with engine-valid paths, step logs, inbound events, live tail, SUSPENSE late success |
//! | [`g05_ledger`] | `05_ledgerAndCheckpoints.ts` | engine-template confirmation/hold/release/void/SUSPENSE postings, AML cases, gapless per-shard sequencing, shard rows, month-end checkpoints |
//! | [`g06_recon`] | `06_reconAndStatements.ts` | T+N statement runs/items, exception budget, `SETTLEMENT_SWEEP` postings |
//! | [`g07_disputes_cashouts`] | `07_disputesCashoutsAdjustments.ts` | refunds, chargebacks, cash-outs and manual adjustments with the engine's journal templates |
//! | [`g08_aml_governance`] | `08_amlAndGovernanceQueues.ts` | screenings/matches, screening AML cases, STR reports, maker-checker approvals, notices, audit rows, change logs |
//! | [`g09_operator_cases`] | `09_operatorCasesGenerator.ts` | the operator-case queue with approvals and audit rows |
//!
//! The runner order is the TypeScript order (`index.ts:79-92`); `g05_ledger::generate_checkpoints`
//! runs after every posting, so it is the last step.

pub mod g01_admin;
pub mod g02_merchants;
pub mod g03_gateway;
pub mod g04_links_attempts;
pub mod g05_ledger;
pub mod g06_recon;
pub mod g07_disputes_cashouts;
pub mod g08_aml_governance;
pub mod g09_operator_cases;
