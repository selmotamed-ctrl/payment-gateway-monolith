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
//! | [`anchor`] | `AuditChainAnchorWorker.ts` (`Vault.sign`) |

#![forbid(unsafe_code)]

pub mod anchor;
pub mod inbound;
pub mod kyb;
pub mod production;
pub mod reporting;
