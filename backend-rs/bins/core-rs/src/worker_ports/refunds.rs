//! The AUTO-20 refund resolution port: books or rejects an `EXECUTING` refund after the gateway
//! inquiry returned a definitive answer.
//!
//! Port of `core-back/engine/workers/RefundInquiry.ts` `createGovernanceRefundResolution` together
//! with `finalizeReconciledRefundAdjustment`/`failReconciledRefundAdjustment` in
//! `engine/governance/GovernanceExecution.ts`. The inquiry itself is
//! [`crate::worker_ports::production::EngineRefundInquiry`]; this adapter is the other half.
//!
//! One resolution runs in one transaction:
//!
//! 1. find-or-create the canonical disabled system principal by e-mail
//!    (`system-drafter@payment-gateway.internal`, `ensureSystemAutomationUser`). The database assigns
//!    the UUID; the literal `SYSTEM_AUTOMATION` is never written to a UUID column.
//! 2. take the adjustment row `FOR UPDATE` and decide from its current state (an already-booked or
//!    already-rejected refund is an idempotent no-op, not an error).
//! 3. on `SUCCEEDED`, post the ordinary refund journal and mark the adjustment `EXECUTED`; on
//!    `FAILED`, mark it `REJECTED` without posting anything.
//! 4. write the governance audit row as the system actor with `approval_request_id = NULL`.
//!
//! The audit-outbox mirror follows the process-wide audit-database switch, exactly like every other
//! worker audit row.

#![forbid(unsafe_code)]

use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use pg_config::Env;
use pg_gov_exec::common::{ApprovalSubjectLike, AuditContext, ExecutionInput, GovExecResult};
use pg_gov_exec::refund_inquiry::{
    fail_reconciled_refund_adjustment, finalize_reconciled_refund_adjustment,
};
use pg_workers::cases::ensure_system_actor_fresh;
use pg_workers::lifecycle_workers::{
    BackgroundJobHandler, RefundInquiryHandlerConfig, RefundInquiryJobHandler, RefundInquiryPort,
    RefundResolutionPort,
};
use pg_workers::runtime::WorkerError;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// `REFUND_INQUIRY_DRY_RUN` and `REFUND_INQUIRY_WINDOW_SECONDS`, read once at worker start.
///
/// The TypeScript defaults are `true` and 86,400 seconds (`lib/env/index.ts`). A malformed value is
/// a boot error, not a silent default: a typo must not turn a dry run into live money movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefundInquiryPolicy {
    pub dry_run: bool,
    pub window_seconds: i64,
}

impl Default for RefundInquiryPolicy {
    fn default() -> Self {
        Self {
            dry_run: true,
            window_seconds: 86_400,
        }
    }
}

impl RefundInquiryPolicy {
    pub fn from_env(env: &Env) -> Result<Self, String> {
        let dry_run = env
            .bool("REFUND_INQUIRY_DRY_RUN", true)
            .map_err(|error| format!("REFUND_INQUIRY_DRY_RUN: {}", error.message))?;
        let window_seconds = env
            .i64("REFUND_INQUIRY_WINDOW_SECONDS", 86_400)
            .map_err(|error| format!("REFUND_INQUIRY_WINDOW_SECONDS: {}", error.message))?;
        if window_seconds <= 0 {
            return Err("REFUND_INQUIRY_WINDOW_SECONDS: must be a positive integer".to_owned());
        }
        Ok(Self {
            dry_run,
            window_seconds,
        })
    }
}

/// What one resolution call does.
enum ResolutionAction<'a> {
    Finalize(Option<&'a str>),
    Fail(&'a str),
}

/// The production [`RefundResolutionPort`] (`createGovernanceRefundResolution`).
pub struct RefundResolution {
    pool: PgPool,
    audit_outbox_enabled: bool,
}

impl RefundResolution {
    #[must_use]
    pub fn new(pool: PgPool, audit_outbox_enabled: bool) -> Self {
        Self {
            pool,
            audit_outbox_enabled,
        }
    }

    async fn resolve(
        &self,
        adjustment_id: Uuid,
        action: ResolutionAction<'_>,
    ) -> Result<String, WorkerError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let actor = ensure_system_actor_fresh(&mut tx).await?;
        let actor_id = actor.to_string();
        // The approval is only the borrow `ExecutionInput` needs; the reconciled path has no
        // approval, and none of its audit rows carry one (`approvalRequestId: null` in TS).
        let approval = ApprovalSubjectLike {
            id: Uuid::nil(),
            subject_type: "ADJUSTMENT".to_owned(),
            subject_id: adjustment_id.to_string(),
            maker_user_id: actor_id.clone(),
            payload_diff_json: Value::Null,
        };
        let input = ExecutionInput {
            approval: &approval,
            checker_user_id: &actor_id,
            checker_role: "SYSTEM",
            notes: None,
            outcome: None,
            audit: AuditContext {
                audit_outbox_enabled: self.audit_outbox_enabled,
                ..AuditContext::default()
            },
            now: Utc::now(),
        };
        let result = match action {
            ResolutionAction::Finalize(ownership_mode) => {
                finalize_reconciled_refund_adjustment(
                    &mut tx,
                    &input,
                    adjustment_id,
                    ownership_mode,
                )
                .await
            }
            ResolutionAction::Fail(reason) => {
                fail_reconciled_refund_adjustment(&mut tx, &input, adjustment_id, reason).await
            }
        }
        .map_err(gov_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(result_status(&result))
    }
}

#[async_trait]
impl RefundResolutionPort for RefundResolution {
    async fn finalize(
        &self,
        adjustment_id: Uuid,
        ownership_mode: Option<&str>,
    ) -> Result<String, WorkerError> {
        self.resolve(adjustment_id, ResolutionAction::Finalize(ownership_mode))
            .await
    }

    async fn fail(&self, adjustment_id: Uuid, reason: &str) -> Result<String, WorkerError> {
        self.resolve(adjustment_id, ResolutionAction::Fail(reason))
            .await
    }
}

/// `result.status ?? "SKIPPED"`: the string the handler logs.
#[must_use]
pub fn result_status(result: &GovExecResult) -> String {
    result
        .status
        .map(|status| status.as_str().to_owned())
        .unwrap_or_else(|| "SKIPPED".to_owned())
}

/// Builds the `REFUND_INQUIRY` handler with the live resolution port.
///
/// The same configuration the TypeScript's `productionRuntime.ts:542-549` builds:
/// `backoffSeconds`/`caseSlaHours`/`jobMaxAttempts` keep the library defaults; only the dry-run
/// switch and the inquiry window come from the environment.
#[must_use]
pub fn refund_inquiry_handler(
    pool: PgPool,
    inquiry: Arc<dyn RefundInquiryPort>,
    audit_outbox_enabled: bool,
    policy: &RefundInquiryPolicy,
) -> Arc<dyn BackgroundJobHandler> {
    let mut config = RefundInquiryHandlerConfig::new(pool.clone());
    config.inquiry = Some(inquiry);
    config.window_seconds = policy.window_seconds.max(1);
    config.dry_run = policy.dry_run;
    config.resolution = Some(Arc::new(RefundResolution::new(pool, audit_outbox_enabled)));
    Arc::new(RefundInquiryJobHandler::new(config))
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("refund resolution: {error}"))
}

fn gov_error(error: pg_gov_exec::common::GovExecError) -> WorkerError {
    WorkerError::Failed(format!("{}: {}", error.code, error.message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_match_the_typescript_environment() {
        let policy = RefundInquiryPolicy::default();
        assert!(policy.dry_run);
        assert_eq!(policy.window_seconds, 86_400);
        assert_eq!(
            RefundInquiryPolicy::from_env(&Env::default()).expect("defaults"),
            policy
        );
    }

    #[test]
    fn the_dry_run_switch_is_read_from_the_environment() {
        let env = Env::default().with_value("REFUND_INQUIRY_DRY_RUN", "false");
        let policy = RefundInquiryPolicy::from_env(&env).expect("policy");
        assert!(!policy.dry_run);

        let env = Env::default().with_value("REFUND_INQUIRY_DRY_RUN", "true");
        assert!(RefundInquiryPolicy::from_env(&env).expect("policy").dry_run);
    }

    #[test]
    fn the_window_is_read_and_validated() {
        let env = Env::default().with_value("REFUND_INQUIRY_WINDOW_SECONDS", "3600");
        assert_eq!(
            RefundInquiryPolicy::from_env(&env)
                .expect("policy")
                .window_seconds,
            3_600
        );

        let env = Env::default().with_value("REFUND_INQUIRY_WINDOW_SECONDS", "0");
        assert!(RefundInquiryPolicy::from_env(&env).is_err());
        let env = Env::default().with_value("REFUND_INQUIRY_WINDOW_SECONDS", "-1");
        assert!(RefundInquiryPolicy::from_env(&env).is_err());
        let env = Env::default().with_value("REFUND_INQUIRY_WINDOW_SECONDS", "soon");
        assert!(RefundInquiryPolicy::from_env(&env).is_err());
    }

    #[test]
    fn a_malformed_dry_run_switch_is_an_error() {
        let env = Env::default().with_value("REFUND_INQUIRY_DRY_RUN", "maybe");
        assert!(RefundInquiryPolicy::from_env(&env).is_err());
    }

    #[test]
    fn the_status_is_the_typescript_string() {
        let executed = GovExecResult::executed("x");
        assert_eq!(result_status(&executed), "EXECUTED");
        let skipped = GovExecResult::skipped("ADJUSTMENT_NOT_EXECUTING:EXECUTED");
        assert_eq!(result_status(&skipped), "SKIPPED");
        assert_eq!(result_status(&GovExecResult::default()), "SKIPPED");
    }
}
