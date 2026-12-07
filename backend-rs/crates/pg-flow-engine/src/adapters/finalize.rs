//! The finalize seam on PostgreSQL: the caller's transaction, or one pool-owned transaction.
//!
//! [`PgFinalizeTransaction`] joins a `&mut PgConnection` the caller already owns (the checkout
//! confirm route's `pg-db` transaction), so `claimFinalize`, `commitSlot`, the confirmation posting
//! and the `SUCCEEDED` write commit or roll back together — exactly the TypeScript
//! `transactionRunner(finalize)`.
//!
//! [`PgFinalizeUnit`] is the convenience form for a caller that does not own a transaction yet: it
//! opens one, runs the same [`crate::finalize::finalize_success_with`] sequence and commits, or
//! rolls back and returns the error. Both paths share one implementation, so the order cannot
//! drift.

#![forbid(unsafe_code)]

use std::sync::Arc;

use async_trait::async_trait;
use pg_domain_flow::PaymentStatus;
use sqlx::{PgConnection, PgPool};

use crate::adapters::ledger::PgLedgerAdapter;
use crate::adapters::slots::PgSlotStore;
use crate::adapters::store::PgFlowStore;
use crate::error::{codes, EngineError};
use crate::finalize::{finalize_success_with_patch, FinalizeOutcome, FinalizeUnit};
use crate::ports::{
    Attempt, AttemptPatch, ConfirmationPosting, PostedEntry, ScenarioPosting, SlotCommit,
    StoreError,
};

/// The finalize write-set on the caller's transaction.
pub struct PgFinalizeTransaction<'a> {
    conn: &'a mut PgConnection,
    store: &'a PgFlowStore,
    slots: &'a PgSlotStore,
    ledger: Option<&'a PgLedgerAdapter>,
    locked_clean_authorizing: Option<String>,
}

impl<'a> PgFinalizeTransaction<'a> {
    /// Binds the seam to one connection and the three production adapters.
    ///
    /// The caller owns the transaction: on `Err` it must roll back, which is what releases the
    /// `FINALIZING` claim.
    #[must_use]
    pub fn new(
        conn: &'a mut PgConnection,
        store: &'a PgFlowStore,
        slots: &'a PgSlotStore,
        ledger: Option<&'a PgLedgerAdapter>,
    ) -> Self {
        Self {
            conn,
            store,
            slots,
            ledger,
            locked_clean_authorizing: None,
        }
    }
}

#[async_trait]
impl FinalizeUnit for PgFinalizeTransaction<'_> {
    async fn load_attempt(&mut self, attempt_id: &str) -> Result<Option<Attempt>, StoreError> {
        let attempt = self
            .store
            .load_attempt_for_update_on(&mut *self.conn, attempt_id)
            .await?;
        self.locked_clean_authorizing = attempt.as_ref().and_then(|row| {
            if row.status == PaymentStatus::Authorizing
                && row.terminal_at.is_none()
                && row.substatus.as_deref() != Some(crate::adapters::store::FINALIZING_SUBSTATUS)
            {
                Some(row.id.clone())
            } else {
                None
            }
        });
        Ok(attempt)
    }

    async fn claim_finalize(
        &mut self,
        attempt_id: &str,
        expected_status: PaymentStatus,
    ) -> Result<bool, StoreError> {
        if expected_status == PaymentStatus::Authorizing
            && self.locked_clean_authorizing.as_deref() == Some(attempt_id)
        {
            return Ok(true);
        }
        self.store
            .claim_finalize_on(&mut *self.conn, attempt_id, expected_status)
            .await
    }

    async fn commit_slot(&mut self, attempt: &Attempt) -> Result<SlotCommit, StoreError> {
        self.slots.commit_on(&mut *self.conn, attempt).await
    }

    async fn update_attempt(
        &mut self,
        attempt_id: &str,
        patch: AttemptPatch,
    ) -> Result<Attempt, StoreError> {
        self.store
            .update_attempt_on(&mut *self.conn, attempt_id, patch)
            .await
    }

    async fn update_attempt_in_place(
        &mut self,
        attempt: &mut Attempt,
        patch: AttemptPatch,
    ) -> Result<(), StoreError> {
        self.store
            .apply_patch_on(&mut *self.conn, attempt, patch)
            .await
    }

    async fn post_confirmation(
        &mut self,
        posting: ConfirmationPosting,
    ) -> Result<Option<PostedEntry>, EngineError> {
        let Some(ledger) = self.ledger else {
            return Ok(None);
        };
        match ledger.post_confirmation_on(&mut *self.conn, &posting).await {
            Ok(entry) => Ok(Some(entry)),
            // TS `postPaymentConfirmation` returns `null` for the no-journal merchant-direct
            // confirmation; the attempt still settles.
            Err(error) if error.code == codes::MERCHANT_DIRECT_ZERO_COMMISSION => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn post_scenario(
        &mut self,
        posting: ScenarioPosting,
    ) -> Result<PostedEntry, EngineError> {
        let ledger = self.ledger.ok_or_else(|| {
            EngineError::new(
                500,
                codes::AML_HOLD_ESCROW_UNSUPPORTED,
                "The ledger poster cannot book the AML hold escrow",
            )
        })?;
        ledger.post_scenario_on(&mut *self.conn, &posting).await
    }

    fn has_ledger(&self) -> bool {
        self.ledger.is_some()
    }
}

/// One finalize transaction over the pool: claim → slot commit → posting → status write.
pub struct PgFinalizeUnit {
    pool: PgPool,
    store: Arc<PgFlowStore>,
    slots: Arc<PgSlotStore>,
    ledger: Option<Arc<PgLedgerAdapter>>,
}

impl std::fmt::Debug for PgFinalizeUnit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PgFinalizeUnit")
            .field("ledger", &self.ledger.is_some())
            .finish_non_exhaustive()
    }
}

impl PgFinalizeUnit {
    /// The production constructor: the same store, slot store and ledger the engine already uses.
    #[must_use]
    pub fn new(
        pool: PgPool,
        store: Arc<PgFlowStore>,
        slots: Arc<PgSlotStore>,
        ledger: Option<Arc<PgLedgerAdapter>>,
    ) -> Self {
        Self {
            pool,
            store,
            slots,
            ledger,
        }
    }

    /// Finalizes one attempt inside a single transaction.
    ///
    /// The claim, the slot decision (including the SUSPENSE journal/draft/case), the confirmation
    /// posting and the status write either all commit or all roll back. A duplicate verified
    /// callback answers `409 ATTEMPT_FINALIZE_CONFLICT` (another finalize is in flight) or the
    /// already-settled outcome, never a second commit.
    pub async fn finalize_success(&self, attempt_id: &str) -> Result<FinalizeOutcome, EngineError> {
        self.finalize_success_with_patch(attempt_id, None).await
    }

    /// Finalizes one attempt inside a single transaction, optionally folding a deferred
    /// phase-output patch into the single terminal/escrow `UPDATE payment_attempts`.
    pub async fn finalize_success_with_patch(
        &self,
        attempt_id: &str,
        phase_patch: Option<AttemptPatch>,
    ) -> Result<FinalizeOutcome, EngineError> {
        let mut tx = self.pool.begin().await.map_err(database_error)?;
        let outcome = {
            let mut unit = PgFinalizeTransaction::new(
                &mut tx,
                self.store.as_ref(),
                self.slots.as_ref(),
                self.ledger.as_deref(),
            );
            finalize_success_with_patch(&mut unit, attempt_id, phase_patch).await
        };
        match outcome {
            Ok(outcome) => {
                tx.commit().await.map_err(database_error)?;
                Ok(outcome)
            }
            Err(error) => {
                let _ = tx.rollback().await;
                Err(error)
            }
        }
    }
}

fn database_error(error: sqlx::Error) -> EngineError {
    EngineError::with_code(500, "DATABASE_ERROR", format!("database error: {error}"))
}
