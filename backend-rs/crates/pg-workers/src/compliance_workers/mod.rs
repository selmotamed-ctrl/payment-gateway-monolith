//! Compliance and money-automation workers (P6-T07), owned by the `workers-compliance` agent.
//!
//! Ports the six remaining compliance workers of `core-back/engine/workers`:
//!
//! | Module | TypeScript source |
//! | :--- | :--- |
//! | [`kyb_scan`] | `KybScanWorker.ts` + `lib/kybScanner.ts` (AUTO-06) |
//! | [`kyb_expiry`] | `KybExpiryWorker.ts` + `lib/kybReview.ts` + `lib/kybNotifications.ts` |
//! | [`periodic_screening`] | `PeriodicScreeningWorker.ts` + `engine/guards/MerchantScreeningService.ts` (AUTO-24) |
//! | [`regulatory_report`] | `RegulatoryReportWorker.ts` + `engine/workers/regulatory/**` (AUTO-16) |
//! | [`audit_chain_anchor`] | `AuditChainAnchorWorker.ts` (AUTO-27) |
//! | [`commission_netting`] | `CommissionNettingWorker.ts` + `engine/ledger/commissionNetting.ts` (AUTO-21) |
//!
//! [`create_compliance_workers`] returns the enabled workers in `productionRuntime` order:
//! PeriodicScreening, KybExpiry, KybScan, RegulatoryReport, AuditChainAnchor, CommissionNetting.
//! A `None` sub-configuration leaves that worker out, which is how the binary applies
//! `WORKER_*_ENABLED`.
//!
//! The workers take explicit configuration and injected ports; they never read environment
//! variables themselves (the core binary's config layer owns `WORKER_*`, `KYB_*`, `AUDIT_ANCHOR_*`
//! and `COMMISSION_*`). Money is `rust_decimal::Decimal`; no floating-point type appears in a
//! money path. Secrets, ciphertext and AML content are never logged.
//!
//! Deviations from the TypeScript contract (for `DEVIATIONS.md`, reported by this agent):
//! - the KYB object-storage read/verdict write is an injected [`KybContentSource`] because the
//!   object-storage control plane is not part of `pg-objstore` yet;
//! - the screening provider is an injected trait (the Rust `pg-guard` provider is a separate crate
//!   that `pg-workers` does not depend on);
//! - report payload encryption is an injected [`ReportPayloadCipher`] with a `pgos1` default and a
//!   `Vault` parity option;
//! - XML/XLSX output generation is an injected [`ReportOutputGenerator`]; the drafts themselves are
//!   complete and never filed;
//! - the commission netting ledger posting is a self-contained raw-SQL adapter (the crate does not
//!   depend on `pg-ledger`); it uses the same statements, routing and fold as `pg-ledger`.

#![forbid(unsafe_code)]

use std::sync::Arc;

use sqlx::PgPool;
use thiserror::Error;

use crate::notices::NoticeAddressCipher;
use crate::runtime::{Worker, WorkerError};

pub mod audit_chain_anchor;
pub mod commission_netting;
pub mod common;
pub mod kyb_expiry;
pub mod kyb_scan;
pub mod notify;
pub mod periodic_screening;
pub mod regulatory_payloads;
pub mod regulatory_report;

pub use audit_chain_anchor::{
    anchor_message, compute_audit_row_hash, validate_anchor_table, AnchorMessageInput, AnchorRow,
    AnchorSigner, AuditChainAnchorConfig, AuditChainAnchorWorker, AuditChainSource, AuditSegment,
    AuditSegmentVerification, PgAuditChainSource, VaultAnchorSigner, AUDIT_ANCHOR_NAMESPACE,
    DEFAULT_ANCHOR_KEY_ID, DEFAULT_ANCHOR_TABLE, DEFAULT_SEGMENT_ROWS, GENESIS_HASH,
};
pub use commission_netting::{
    commission_aged_case_key, compute_netting_amount, fixed4, netting_ref_id, netting_ref_prefix,
    parse_daily_cron, zoned_day_clock, CommissionNettingConfig, CommissionNettingSummary,
    CommissionNettingWorker, NetReceivableResult, NetReceivableStatus, NettingTrigger,
    ReceivableBucket, OPEN_CASHOUT_STATES,
};
pub use common::{
    days_until_expiry, fixed4 as money_fixed4, next_kyb_review_at, parse_kyb_refresh_policy,
    read_kyb_refresh_policy, read_required_documents, required_documents_from_setting,
    start_of_utc_day, InMemoryCursorStore, KybRefreshPolicy, PgWorkerCursorStore,
    WorkerCursorStore, DEFAULT_KYB_REFRESH_POLICY, DEFAULT_REQUIRED_KYB_DOCUMENTS,
    KYB_SUSPENSION_CURSOR,
};
pub use kyb_expiry::{KybExpiryConfig, KybExpirySummary, KybExpiryWorker};
pub use kyb_scan::{
    create_kyb_scanner, parse_clamd_endpoint, parse_clamd_reply, BuiltinKybScanner, ClamdEndpoint,
    ClamdScanner, KybContentSource, KybScanConfig, KybScanSummary, KybScanWorker, KybScanner,
    ScanObjectVerdict, ScanOutcome, ScanVerdict, ScannerError,
};
pub use notify::{
    commission_receivable_due_notice, kyb_doc_expiring_notice, kyb_document_quarantined_notice,
    kyb_expired_suspension_notice, kyb_revalidation_due_notice, queue_commission_notice,
    queue_kyb_notice, regulatory_report_drafted_notice,
};
pub use periodic_screening::{
    fingerprint_list_versions, merchant_screening_subjects, owner_screening_status,
    severity_for_lists, severity_sla_hours, strongest_screening_result, PeriodicScreeningConfig,
    PeriodicScreeningWorker, ScreeningListType, ScreeningMatch, ScreeningMerchant,
    ScreeningOutcome, ScreeningOwner, ScreeningProvider, ScreeningReport, ScreeningResult,
    ScreeningResultCode, ScreeningSubject, ScreeningSubjectKind, ScreeningSubjectSpec,
    ScreeningTrigger, AML_LIST_FINGERPRINT_KEY, AML_LIST_SWEEP_KEY, DEFAULT_RESCREEN_INTERVAL_MS,
    OPEN_AML_CASE_STATUSES,
};
pub use regulatory_payloads::{
    build_annual_aml_return, build_large_transaction_batch, build_monthly_payment_return,
    build_quarterly_aml_return, PeriodRange, ReportPayloadBody,
};
pub use regulatory_report::{
    Pgos1ReportPayloadCipher, RegulatoryReportConfig, RegulatoryReportSummary,
    RegulatoryReportWorker, ReportGenerationInput, ReportOutputGenerator, ReportPayloadCipher,
    VaultReportPayloadCipher, REPORT_DRAFT_ROLES,
};

/// The registration order of `productionRuntime.ts`.
pub const COMPLIANCE_WORKER_ORDER: [&str; 6] = [
    periodic_screening::WORKER_NAME,
    kyb_expiry::WORKER_NAME,
    kyb_scan::WORKER_NAME,
    regulatory_report::WORKER_NAME,
    audit_chain_anchor::WORKER_NAME,
    commission_netting::WORKER_NAME,
];

/// Every worker name this family can register.
#[must_use]
pub fn compliance_worker_names() -> &'static [&'static str; 6] {
    &COMPLIANCE_WORKER_ORDER
}

/// A typed error shared by the six workers.
#[derive(Debug, Error)]
pub enum ComplianceWorkerError {
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("worker dependency is not configured: {0}")]
    MissingDependency(&'static str),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Worker(#[from] WorkerError),
}

impl From<ComplianceWorkerError> for WorkerError {
    fn from(error: ComplianceWorkerError) -> Self {
        match error {
            ComplianceWorkerError::Worker(error) => error,
            other => WorkerError::Failed(other.to_string()),
        }
    }
}

/// Per-worker configuration. `None` disables that worker (`WORKER_*_ENABLED=false`).
#[derive(Clone, Default)]
pub struct ComplianceWorkersConfig {
    pub periodic_screening: Option<PeriodicScreeningConfig>,
    pub kyb_expiry: Option<KybExpiryConfig>,
    pub kyb_scan: Option<KybScanConfig>,
    pub regulatory_report: Option<RegulatoryReportConfig>,
    pub audit_chain_anchor: Option<AuditChainAnchorConfig>,
    pub commission_netting: Option<CommissionNettingConfig>,
}

impl std::fmt::Debug for ComplianceWorkersConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ComplianceWorkersConfig")
            .field("periodic_screening", &self.periodic_screening.is_some())
            .field("kyb_expiry", &self.kyb_expiry.is_some())
            .field("kyb_scan", &self.kyb_scan.is_some())
            .field("regulatory_report", &self.regulatory_report.is_some())
            .field("audit_chain_anchor", &self.audit_chain_anchor.is_some())
            .field("commission_netting", &self.commission_netting.is_some())
            .finish()
    }
}

/// Collaborators injected once by the core binary.
pub struct CompliancePorts {
    /// The core control-plane pool (`DATABASE_URL`).
    pub pool: PgPool,
    /// The dedicated audit-database pool. `None` on a deployment without a dedicated audit
    /// database: the anchor worker then stays idle (TypeScript does not register it at all).
    pub audit_pool: Option<PgPool>,
    /// Seals merchant/staff notice addresses (Vault `notification-address`). Without it only
    /// in-app notices are queued.
    pub notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
    /// Reads a KYB document's bytes from the shared vault and writes the object verdict back.
    pub kyb_content: Option<Arc<dyn KybContentSource>>,
    /// The configured malware scanner (`clamd`, `eicar` or none).
    pub kyb_scanner: Option<Arc<dyn KybScanner>>,
    /// The ongoing-screening provider (L2). Without it the periodic worker is idle.
    pub screening: Option<Arc<dyn ScreeningProvider>>,
    /// Encrypts a regulatory-report payload. The worker fails closed without one.
    pub report_payload_cipher: Option<Arc<dyn ReportPayloadCipher>>,
    /// Generates the required XML/XLSX outputs after a draft is written (optional).
    pub report_generation: Option<Arc<dyn ReportOutputGenerator>>,
    /// Signs audit-chain anchors (`Vault.sign`, `AUDIT_ANCHOR_KEY_ID`).
    pub anchor_signer: Option<Arc<dyn AnchorSigner>>,
    /// Persists the keyset cursors (`worker_cursors`). Defaults to the database table.
    pub cursor_store: Option<Arc<dyn WorkerCursorStore>>,
}

impl std::fmt::Debug for CompliancePorts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompliancePorts")
            .field("audit_pool", &self.audit_pool.is_some())
            .field("notice_cipher", &self.notice_cipher.is_some())
            .field("kyb_content", &self.kyb_content.is_some())
            .field("kyb_scanner", &self.kyb_scanner.is_some())
            .field("screening", &self.screening.is_some())
            .field(
                "report_payload_cipher",
                &self.report_payload_cipher.is_some(),
            )
            .field("report_generation", &self.report_generation.is_some())
            .field("anchor_signer", &self.anchor_signer.is_some())
            .field("cursor_store", &self.cursor_store.is_some())
            .finish()
    }
}

impl CompliancePorts {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            audit_pool: None,
            notice_cipher: None,
            kyb_content: None,
            kyb_scanner: None,
            screening: None,
            report_payload_cipher: None,
            report_generation: None,
            anchor_signer: None,
            cursor_store: None,
        }
    }

    fn cursor(&self) -> Arc<dyn WorkerCursorStore> {
        self.cursor_store
            .clone()
            .unwrap_or_else(|| Arc::new(PgWorkerCursorStore::new(self.pool.clone())))
    }
}

/// Builds the enabled workers in the `productionRuntime` registration order.
#[must_use]
pub fn create_compliance_workers(
    config: ComplianceWorkersConfig,
    ports: CompliancePorts,
) -> Vec<Arc<dyn Worker>> {
    let mut workers: Vec<Arc<dyn Worker>> = Vec::with_capacity(COMPLIANCE_WORKER_ORDER.len());
    if let Some(screening) = config.periodic_screening {
        workers.push(Arc::new(PeriodicScreeningWorker::new(
            ports.pool.clone(),
            screening,
            ports.screening.clone(),
            ports.cursor(),
        )));
    }
    if let Some(expiry) = config.kyb_expiry {
        workers.push(Arc::new(KybExpiryWorker::new(
            ports.pool.clone(),
            expiry,
            ports.cursor(),
            ports.notice_cipher.clone(),
        )));
    }
    if let Some(scan) = config.kyb_scan {
        workers.push(Arc::new(KybScanWorker::new(
            ports.pool.clone(),
            scan,
            ports.kyb_scanner.clone(),
            ports.kyb_content.clone(),
            ports.notice_cipher.clone(),
        )));
    }
    if let Some(report) = config.regulatory_report {
        workers.push(Arc::new(RegulatoryReportWorker::new(
            ports.pool.clone(),
            report,
            ports.report_payload_cipher.clone(),
            ports.report_generation.clone(),
            ports.notice_cipher.clone(),
        )));
    }
    if let Some(anchor) = config.audit_chain_anchor {
        workers.push(Arc::new(AuditChainAnchorWorker::new(
            ports.pool.clone(),
            ports.audit_pool.clone(),
            ports.anchor_signer.clone(),
            anchor,
        )));
    }
    if let Some(netting) = config.commission_netting {
        workers.push(Arc::new(CommissionNettingWorker::new(
            ports.pool.clone(),
            netting,
            ports.notice_cipher.clone(),
        )));
    }
    workers
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    fn lazy_pool() -> PgPool {
        PgPoolOptions::new()
            .connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable")
            .expect("lazy pool")
    }

    #[test]
    fn the_registration_order_is_the_production_order() {
        assert_eq!(
            COMPLIANCE_WORKER_ORDER,
            [
                "PeriodicScreeningWorker",
                "KybExpiryWorker",
                "KybScanWorker",
                "RegulatoryReportWorker",
                "AuditChainAnchorWorker",
                "CommissionNettingWorker"
            ]
        );
        assert_eq!(compliance_worker_names().len(), 6);
    }

    #[tokio::test]
    async fn disabled_sub_configurations_register_no_worker() {
        let workers = create_compliance_workers(
            ComplianceWorkersConfig::default(),
            CompliancePorts::new(lazy_pool()),
        );
        assert!(workers.is_empty());
    }

    #[tokio::test]
    async fn all_six_are_built_with_defaults_and_keep_the_order() {
        let workers = create_compliance_workers(
            ComplianceWorkersConfig {
                periodic_screening: Some(PeriodicScreeningConfig::default()),
                kyb_expiry: Some(KybExpiryConfig::default()),
                kyb_scan: Some(KybScanConfig::default()),
                regulatory_report: Some(RegulatoryReportConfig::default()),
                audit_chain_anchor: Some(AuditChainAnchorConfig::default()),
                commission_netting: Some(CommissionNettingConfig::default()),
            },
            CompliancePorts::new(lazy_pool()),
        );
        let names: Vec<&'static str> = workers.iter().map(|worker| worker.name()).collect();
        assert_eq!(names, COMPLIANCE_WORKER_ORDER);
        assert!(workers.iter().all(|worker| !worker.interval().is_zero()));
        // Every worker is a cluster singleton except the scan worker, which claims its own batch.
        let singletons: Vec<bool> = workers.iter().map(|worker| worker.singleton()).collect();
        assert_eq!(singletons, vec![true, true, false, true, true, true]);
    }

    #[test]
    fn config_debug_never_leaks_port_data() {
        let config = ComplianceWorkersConfig {
            kyb_scan: Some(KybScanConfig::default()),
            ..ComplianceWorkersConfig::default()
        };
        let debug = format!("{config:?}");
        assert!(debug.contains("kyb_scan: true"));
        assert!(!debug.contains("secret"));
    }
}
