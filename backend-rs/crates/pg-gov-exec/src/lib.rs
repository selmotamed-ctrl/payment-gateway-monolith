//! Executable governance: the database side of `core-back/engine/governance/GovernanceExecution.ts`.
//!
//! One approved subject is executed in the checker's transaction: the subject mutation, the ledger
//! posting where money moves, the audit row and the approval state change commit together. The
//! dispatcher enforces `assertDomainChecker`, maker ≠ checker and the system-automation refusal
//! before any subject handler runs.
//!
//! Split by subject family so the port can grow without one 4,600-line module:
//!
//! - [`commerce`] — MERCHANT, WALLET, APPLICATION, POS_TERMINAL, USER, JOIN_REQUEST,
//!   BENEFICIAL_OWNER, COMMISSION_PROFILE, VELOCITY_RULE.
//! - [`catalog_create`] — the `CREATE` branch of COMMISSION_PROFILE and VELOCITY_RULE approvals.
//! - [`evolution`] — WORKER_CONTROL, FEATURE_FLAG, CONFIG_DEFINITION_OVERRIDE, PLATFORM_SETTING
//!   and CASHOUT_REQUEST.
//! - [`finance`] — ADJUSTMENT (and the three-phase refund API), AML_CASE, OPERATOR_CASE,
//!   GL_SHARD_REPAIR, ROUTE_HEALTH_OVERRIDE.
//! - [`compliance`] — AML_RULE, REPORTING_RULE, REPORTING_RULE_SCHEMA_BINDING, REGULATORY_REPORT,
//!   REGULATORY_REPORT_SCHEMA, FILING_ADAPTER.
//! - [`storage`] — STORAGE_LEGAL_HOLD.
//! - [`gateway`] — GATEWAY_VERSION go-live with the twelve gates.
//! - [`templates`] — the journal line shapes the governance path posts.
//! - [`json_patch`] — RFC 6902 patch application for an approved merchant edit.
//! - [`support`] — audit rows, operator cases, wallet resolution, outbox rows, notifications.
//! - [`refund_inquiry`] — the AUTO-20 reconciled refund booking/rejection (no approval).
//! - [`mod@self`] — dispatcher, checker roles and shared helpers.
//!
//! The route adapter lives in `bins/core-rs/src/routes/admin_operations/approval_actions.rs`
//! (approve/reject/extend-emergency). It owns the HTTP envelope and the approval state machine; this
//! crate never commits a transaction.

#![forbid(unsafe_code)]
// `GovExecError` carries the TS `details` payload next to the status/code/message and is created at
// most once per executed approval, so it stays a plain value rather than a boxed error (boxing would
// change the public API the route adapter matches on).
#![allow(clippy::result_large_err)]

pub mod access_roles;
pub mod catalog_create;
pub mod commerce;
pub mod common;
pub mod compliance;
pub mod evolution;
pub mod finance;
pub mod gateway;
pub mod json_patch;
pub mod refund_inquiry;
pub mod storage;
pub mod support;
pub mod templates;

pub use common::{
    assert_domain_checker, execute_approval_subject, ApprovalSubjectLike, AuditContext,
    ExecutionInput, GovExecError, GovExecResult, GovernanceOutcome,
};
pub use refund_inquiry::{
    fail_reconciled_refund_adjustment, failure_is_claimable, finalize_reconciled_refund_adjustment,
    reconciliation_currency, reconciliation_finalize_decision, RefundResolutionDecision,
};
