//! Ports the `core-rs` binary injects into the `pg_workers` compliance and lifecycle families.
//!
//! The worker crate never reads `std::env` for these collaborators: the binary owns the
//! environment and builds the concrete adapters here (object vault, Vault cipher/signer, XLSX/XML
//! renderer). Each module documents the TypeScript contract it reproduces.
//!
//! | Module | TypeScript source |
//! | :--- | :--- |
//! | [`kyb`] | `lib/objectStorageSdk/index.ts` `readForScan`/`applyScanVerdict` + `KybScanWorker.ts` |
//! | [`reporting`] | `ReportGenerationService.ts` + `CanonicalReportContext.ts` + `XsdXmlGenerator.ts` |
//! | [`reporting_evaluator`] | `ReportingRuleEvaluator.ts` + `DynamicRailEngine.ts` `evaluateReporting` |
//! | [`anchor`] | `AuditChainAnchorWorker.ts` (`Vault.sign`) |
//! | [`refunds`] | `RefundInquiry.ts` `createGovernanceRefundResolution` + the reconciled refund entry points |
//! | [`refund_execution`] | `executeRefundAdjustment` (claim → gateway → finalize) |
//! | [`refund_scheduler`] | `RefundInquiry.ts` `createRefundInquiryScheduler` |

#![forbid(unsafe_code)]

pub mod anchor;
pub mod credentials;
pub mod inbound;
pub mod kyb;
pub mod monitoring;
pub mod production;
pub mod refund_execution;
pub mod refund_scheduler;
pub mod refunds;
pub mod reporting;
pub mod reporting_evaluator;
pub mod sandbox_refund_recovery;
pub mod scenario_poster;
