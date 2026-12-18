//! Background recovery for durable Sandbox refund operations.
//!
//! The Sandbox refund route reserves capacity and persists the intent in a short transaction,
//! dispatches the provider call outside any transaction, persists provider evidence, and only
//! then finalizes the ledger in a second short transaction. A process crash or transient local
//! failure at any boundary leaves a durable `adjustments` row that this worker reconciles:
//!
//! - `PROVIDER_CONFIRMED` — local finalization failed after the provider confirmed; retry the
//!   accounting transaction without calling the provider again.
//! - `DISPATCHING`/`AMBIGUOUS` — re-dispatch only through the same immutable `adjustmentId`
//!   provider idempotency key when the provider contract declares idempotency support; otherwise
//!   park as `RECONCILIATION_REQUIRED` for operator inquiry (never blind-retry).

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use pg_workers::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

use crate::state::AppState;

pub struct SandboxRefundRecoveryWorker {
    state: Arc<AppState>,
}

impl SandboxRefundRecoveryWorker {
    #[must_use]
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }
}

#[async_trait]
impl Worker for SandboxRefundRecoveryWorker {
    fn name(&self) -> &'static str {
        "SandboxRefundRecoveryWorker"
    }

    fn interval(&self) -> Duration {
        Duration::from_secs(10)
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        match crate::routes::sandbox::writes::recover_sandbox_refunds(&self.state).await {
            Ok(0) => Ok(WorkerOutcome::Skipped),
            Ok(count) => Ok(WorkerOutcome::Processed(count)),
            Err(error) => Err(WorkerError::Failed(format!(
                "sandbox refund recovery: {}: {}",
                error.code, error.message
            ))),
        }
    }
}
