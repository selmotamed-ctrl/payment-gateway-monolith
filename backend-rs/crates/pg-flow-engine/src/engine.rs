//! The rail engine loop: initiate, advance, confirm, inquire, callback, cancel, refund, finalize.
//!
//! Port of `core-back/engine/flow/DynamicRailEngine.ts` (1,534 lines) over the ports of
//! [`crate::ports`]. The state machine, the transition table and `finalizeGuardFor` come from
//! [`pg_domain_flow`]; the ledger scenarios come from [`pg_domain_ledger`] (the DB poster is a
//! separate crate and implements [`LedgerPort`]).
//!
//! Preserved behaviours:
//!
//! - every status write is a compare-and-set against the status the flow observed; a lost race is
//!   `409 ATTEMPT_STATE_CONFLICT` and the public entry points return the persisted state;
//! - `finalizeGuardFor`: settled attempts are idempotent, `CANCELLED`/`BLOCKED` are refused, and
//!   `FAILED`/`EXPIRED` stay recoverable (a late success opens a P2 case);
//! - a confirmed success is verified from the gateway answer only (status, reference, amount within
//!   tolerance, currency, environment); payer input is limited to `otp`;
//! - slots: reserve before `INITIATING`, release on a terminal non-success, commit on success, and
//!   route an excess settlement to `SUSPENSE` (never a clean merchant credit);
//! - an AML-held capture is escrowed, not settled: the case release is the only settlement;
//! - `confirm` with the atomic claim lets exactly one caller run `SUBMIT`, even on a double click;
//! - `UNKNOWN`/`VERIFYING` past the point of no return can never be resubmitted.
//!
//! Recorded deviations (see `README.md`):
//!
//! - there is no transaction object. The adapter must run the slot commit, the ledger posting and
//!   the status write in one transaction (chapter 2 §17); the claim keeps double-finalize out;
//! - per-step persistence: the cursor, the sealed context and the public outputs are written after
//!   every step (the TS writes them after the phase) so a crash resumes at the next step. The
//!   returned result is identical;
//! - form normalisation/validation (`FormNormalizer`/`FormValidator`) stays with the guard pipeline;
//!   this engine merges the supplied form fields into the customer fields;
//! - the step cursor's `previous_response` must be encrypted at rest by the adapter.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use chrono::Duration;
use pg_domain_flow::{
    canary_selected, finalize_guard, is_allowed, resolve_visible_routes, FinalizeGuard,
    PaymentStatus, RailCandidate, VisibleRailsPolicy, VisibleRoute, VisibleRoutes,
};
use rust_decimal::Decimal;
use serde_json::{Map, Value};

use crate::error::{codes, EngineError};
use crate::finalize::{build_confirmation_posting, held_escrow_posting, FinalizeOutcome};
use crate::ports::{
    Attempt, AttemptPatch, AttemptTransitionEvent, CallbackInbox, CallbackVerifier, CasePriority,
    CaseSink, Clock, CredentialResolver, FlowProvider, FlowStore, LedgerPort, OperatorCaseInput,
    OwnershipMode, PostedEntry, ReconciliationScheduler, ReportingEvaluator, SlotCommit,
    SlotOutcome, SlotStore, TransitionSink, VaultPort,
};
use crate::schema::{CanonicalStepStatus, ClientAction, FlowPhase, FlowStep};
use crate::selector::stringify_value;
use crate::step::{
    BranchOutcome, StepContext, StepExecutionResult, StepExecutor, StepLog, StepOutputs,
};

/// The substatus of an AML-held capture (`AML_HOLD_SUBSTATUS`).
pub const AML_HOLD_SUBSTATUS: &str = "AML_HOLD";
/// The substatus of an attempt voided by its AML case (`AML_VOID_SUBSTATUS`).
pub const AML_VOID_SUBSTATUS: &str = "AML_VOID";
/// The substatus of an excess settlement routed to SUSPENSE (`SUSPENSE_SETTLEMENT`).
pub const SUSPENSE_SETTLEMENT_SUBSTATUS: &str = "SUSPENSE_SETTLEMENT";
/// The context flag written after a trusted success (`trustedSuccessObserved`).
pub const TRUSTED_SUCCESS_OBSERVED: &str = "trustedSuccessObserved";
/// The context key of a named base URL map.
pub const CONTEXT_URLS: &str = "urls";
/// The context key of the stored customer fields (`AttemptGuardPipeline`).
pub const CONTEXT_FIELDS: &str = "fields";

/// The confirm idempotency allowlist (`CONFIRM_CUSTOMER_INPUT_ALLOWLIST`).
pub const CONFIRM_CUSTOMER_INPUT_ALLOWLIST: [&str; 1] = ["otp"];

/// How the money of a successful settlement was routed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    Normal,
    Suspense,
}

/// `DynamicRailResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct RailResult {
    pub attempt: Attempt,
    pub status: PaymentStatus,
    pub substatus: Option<String>,
    pub canonical_error: Option<String>,
    pub client_action: Option<Value>,
    pub settlement: Option<Settlement>,
    pub outputs: Map<String, Value>,
    /// Deferred phase-output patch returned when `ConfirmOptions::without_finalize()` is used so
    /// the caller can fold it into `PgFinalizeUnit::finalize_success_with_patch` in one UPDATE.
    /// Present (even if empty) only for the request that verified SUBMIT. Observing a concurrent
    /// AUTHORIZING claim does not authorize the caller to finalize it.
    pub deferred_phase_patch: Option<AttemptPatch>,
}

impl RailResult {
    /// The persisted state a lost race or a duplicate signal returns.
    #[must_use]
    pub fn persisted(attempt: Attempt) -> Self {
        let status = attempt.status;
        let substatus = attempt.substatus.clone();
        let outputs = attempt.public_outputs.clone();
        Self {
            attempt,
            status,
            substatus,
            canonical_error: None,
            client_action: None,
            settlement: None,
            outputs,
            deferred_phase_patch: None,
        }
    }
}

/// The outcome of one `advance_step` call.
#[derive(Debug, Clone, PartialEq)]
pub struct StepAdvance {
    pub attempt_id: String,
    pub phase: FlowPhase,
    /// The step that ran, or `None` when the phase was already complete.
    pub step_id: Option<String>,
    pub step_index: Option<usize>,
    pub canonical_status: Option<CanonicalStepStatus>,
    pub substatus: Option<String>,
    pub canonical_error: Option<String>,
    pub output: StepOutputs,
    pub response: Option<Value>,
    pub client_action: Option<Value>,
    pub branch: Option<BranchOutcome>,
    pub logs: Vec<StepLog>,
    /// The provisional/final phase status when the phase is finished.
    pub phase_status: PaymentStatus,
    /// True when no further step will run in this phase.
    pub finished: bool,
}

/// `ConfirmOptions`.
#[derive(Debug, Clone)]
pub struct ConfirmOptions {
    /// Performs the atomic AUTHORIZING claim before `SUBMIT`. The checkout API always sets it.
    pub claim: bool,
    /// The sha256 of the caller's idempotency key; the store compares it with the stored hash.
    pub idempotency_key_hash: Option<String>,
    /// Run the finalize step (claim + slot + posting + status).
    ///
    /// The checkout route turns it off and runs
    /// [`crate::adapters::PgFinalizeUnit::finalize_success`] itself, so the whole finalize is one
    /// transaction of the route's own, then calls [`RailEngine::after_finalize`].
    pub finalize: bool,
}

impl Default for ConfirmOptions {
    fn default() -> Self {
        Self {
            claim: false,
            idempotency_key_hash: None,
            finalize: true,
        }
    }
}

impl ConfirmOptions {
    #[must_use]
    pub fn claimed(idempotency_key_hash: Option<String>) -> Self {
        Self {
            claim: true,
            idempotency_key_hash,
            finalize: true,
        }
    }

    /// The caller owns the finalize transaction (see [`Self::finalize`]).
    #[must_use]
    pub fn without_finalize(mut self) -> Self {
        self.finalize = false;
        self
    }
}

/// `initiate` options.
#[derive(Debug, Clone, Default)]
pub struct InitiateOptions {
    /// The attempt-creation guard already reserved the slot (design §9.1 rule 2).
    pub slot_reserved: bool,
    /// The resolved visible routes of this rail; when present the attempt's route must be in it.
    pub visible_routes: Option<VisibleRoutes>,
}

/// The result of an atomic cancel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelResult {
    pub attempt_id: String,
    pub status: PaymentStatus,
    pub released: bool,
}

/// `TrustedSuccessFacts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedSuccessFacts {
    pub status: bool,
    pub reference: bool,
    pub amount: bool,
    pub currency: bool,
    pub environment: bool,
}

/// `TrustedSuccessResult`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedSuccessResult {
    pub trusted: bool,
    pub facts: TrustedSuccessFacts,
}

/// The engine ports.
pub struct RailEngineOptions {
    pub store: Arc<dyn FlowStore>,
    pub slots: Arc<dyn SlotStore>,
    pub flow: Arc<dyn FlowProvider>,
    pub executor: Arc<StepExecutor>,
    pub clock: Arc<dyn Clock>,
    pub vault: Option<Arc<dyn VaultPort>>,
    pub ledger: Option<Arc<dyn LedgerPort>>,
    pub credentials: Option<Arc<dyn CredentialResolver>>,
    pub transition_sink: Option<Arc<dyn TransitionSink>>,
    pub callback_verifier: Option<Arc<dyn CallbackVerifier>>,
    pub callback_inbox: Option<Arc<dyn CallbackInbox>>,
    pub reconciliation: Option<Arc<dyn ReconciliationScheduler>>,
    pub cases: Option<Arc<dyn CaseSink>>,
    pub reporting: Option<Arc<dyn ReportingEvaluator>>,
    pub pan_field_names: Vec<String>,
}

/// The rail engine.
pub struct RailEngine {
    store: Arc<dyn FlowStore>,
    slots: Arc<dyn SlotStore>,
    flow: Arc<dyn FlowProvider>,
    executor: Arc<StepExecutor>,
    clock: Arc<dyn Clock>,
    vault: Option<Arc<dyn VaultPort>>,
    ledger: Option<Arc<dyn LedgerPort>>,
    credentials: Option<Arc<dyn CredentialResolver>>,
    transition_sink: Option<Arc<dyn TransitionSink>>,
    callback_verifier: Option<Arc<dyn CallbackVerifier>>,
    callback_inbox: Option<Arc<dyn CallbackInbox>>,
    reconciliation: Option<Arc<dyn ReconciliationScheduler>>,
    cases: Option<Arc<dyn CaseSink>>,
    reporting: Option<Arc<dyn ReportingEvaluator>>,
    pan_field_names: Vec<String>,
    sealed_trusted_attempts: Mutex<HashMap<String, Instant>>,
}

impl RailEngine {
    #[must_use]
    pub fn new(options: RailEngineOptions) -> Self {
        Self {
            store: options.store,
            slots: options.slots,
            flow: options.flow,
            executor: options.executor,
            clock: options.clock,
            vault: options.vault,
            ledger: options.ledger,
            credentials: options.credentials,
            transition_sink: options.transition_sink,
            callback_verifier: options.callback_verifier,
            callback_inbox: options.callback_inbox,
            reconciliation: options.reconciliation,
            cases: options.cases,
            reporting: options.reporting,
            pan_field_names: options.pan_field_names,
            sealed_trusted_attempts: Mutex::new(HashMap::new()),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Rail selection
    // -----------------------------------------------------------------------------------------

    /// Selects the first visible route of a rail (`resolve_visible_routes`).
    pub fn select_visible_route(
        candidates: &[RailCandidate],
        policy: VisibleRailsPolicy,
    ) -> Result<VisibleRoute, EngineError> {
        let visible = resolve_visible_routes(candidates, policy);
        visible.routes.first().cloned().ok_or_else(|| {
            EngineError::new(
                409,
                codes::NO_VISIBLE_ROUTE,
                "No payment route is visible for this payment",
            )
        })
    }

    /// Resolves the visible set, keeping the exclusions for the caller's diagnostics.
    #[must_use]
    pub fn visible_routes(
        candidates: &[RailCandidate],
        policy: VisibleRailsPolicy,
    ) -> VisibleRoutes {
        resolve_visible_routes(candidates, policy)
    }

    /// Resolves the visible routes and initiates on the first one.
    pub async fn initiate_with_candidates(
        &self,
        attempt_id: &str,
        candidates: &[RailCandidate],
        policy: VisibleRailsPolicy,
        form_data: &Map<String, Value>,
        options: InitiateOptions,
    ) -> Result<RailResult, EngineError> {
        let route = Self::select_visible_route(candidates, policy)?;
        let attempt = self.get_attempt(attempt_id).await?;
        if attempt.route_id.as_deref() != Some(route.route_id.as_str()) {
            self.store
                .update_attempt(
                    attempt_id,
                    AttemptPatch {
                        route_id: Some(route.route_id),
                        ..AttemptPatch::default()
                    },
                )
                .await?;
        }
        self.initiate(attempt_id, form_data, options).await
    }

    // -----------------------------------------------------------------------------------------
    // initiate
    // -----------------------------------------------------------------------------------------

    pub async fn initiate(
        &self,
        attempt_id: &str,
        form_data: &Map<String, Value>,
        options: InitiateOptions,
    ) -> Result<RailResult, EngineError> {
        let attempt = self.get_attempt(attempt_id).await?;
        self.initiate_with_attempt(attempt, form_data, options)
            .await
    }

    pub async fn initiate_with_attempt(
        &self,
        attempt: Attempt,
        form_data: &Map<String, Value>,
        options: InitiateOptions,
    ) -> Result<RailResult, EngineError> {
        let attempt_id = attempt.id.clone();
        let result = self.run_initiate(attempt, form_data, options).await;
        self.on_state_conflict(&attempt_id, result).await
    }

    async fn run_initiate(
        &self,
        mut attempt: Attempt,
        form_data: &Map<String, Value>,
        options: InitiateOptions,
    ) -> Result<RailResult, EngineError> {
        if let Some(visible) = &options.visible_routes {
            if !visible.is_visible() {
                return Err(EngineError::new(
                    409,
                    codes::NO_VISIBLE_ROUTE,
                    "No payment route is visible for this payment",
                ));
            }
            if let Some(route_id) = attempt.route_id.as_deref() {
                if !visible.route_ids().contains(&route_id) {
                    return Err(EngineError::new(
                        409,
                        codes::ROUTE_NOT_VISIBLE,
                        format!("Route '{route_id}' is not visible for this payment"),
                    ));
                }
            }
        }

        let pre_execution = self
            .run_phase(FlowPhase::PreInitiate, &mut attempt, form_data)
            .await?;
        if pre_execution.step_count > 0
            && matches!(
                pre_execution.status,
                PaymentStatus::Failed | PaymentStatus::Blocked
            )
        {
            self.transition(
                &mut attempt,
                pre_execution.status,
                with_phase_outputs(execution_error_patch(&pre_execution), &pre_execution),
            )
            .await?;
            if options.slot_reserved {
                self.release_slot(&attempt, pre_execution.status.as_str())
                    .await?;
            }
            return Ok(self.to_result(&attempt, &pre_execution));
        }
        if pre_execution.step_count > 0 {
            self.persist_phase_outputs(&mut attempt, &pre_execution)
                .await?;
        }

        let mut reserved = options.slot_reserved;
        if !reserved {
            let reservation = self
                .slots
                .reserve(&attempt)
                .await
                .map_err(|error| EngineError::reservation_failed(error.to_string()))?;
            if attempt.link_id.is_none() {
                if let Some(link_id) = reservation.link_id {
                    attempt = self
                        .store
                        .update_attempt(
                            &attempt.id,
                            AttemptPatch {
                                link_id: Some(link_id),
                                ..AttemptPatch::default()
                            },
                        )
                        .await?;
                }
            }
            reserved = true;
        }

        let result = self
            .initiate_after_reservation(&mut attempt, form_data)
            .await;
        if result.is_err() && reserved {
            let _ = self.release_slot(&attempt, "INITIATE_FAILED").await;
        }
        result
    }

    async fn initiate_after_reservation(
        &self,
        attempt: &mut Attempt,
        form_data: &Map<String, Value>,
    ) -> Result<RailResult, EngineError> {
        if attempt.status == PaymentStatus::Initiating {
            self.publish(attempt, attempt.substatus.as_deref());
        } else {
            self.transition(attempt, PaymentStatus::Initiating, AttemptPatch::default())
                .await?;
        }
        let execution = self
            .run_phase(FlowPhase::Initiate, attempt, form_data)
            .await?;
        match execution.status {
            PaymentStatus::Unknown => {
                self.transition(
                    attempt,
                    PaymentStatus::Unknown,
                    with_phase_outputs(execution_error_patch(&execution), &execution),
                )
                .await?;
            }
            PaymentStatus::Failed | PaymentStatus::Blocked => {
                self.transition(
                    attempt,
                    execution.status,
                    with_phase_outputs(execution_error_patch(&execution), &execution),
                )
                .await?;
                self.release_slot(attempt, execution.status.as_str())
                    .await?;
            }
            _ => {
                let mut patch = with_phase_outputs(AttemptPatch::default(), &execution);
                if patch.public_outputs.is_none() {
                    patch.public_outputs = Some(execution.outputs.public.clone());
                }
                if let Some(error) = &execution.canonical_error {
                    patch.canonical_error = Some(error.clone());
                }
                if is_otp_challenge_action(execution.client_action.as_ref()) {
                    patch.set_last_otp_sent_at_if_null = true;
                }
                self.transition(attempt, PaymentStatus::AwaitingCustomer, patch)
                    .await?;
            }
        }
        // INITIATE can succeed at sending a challenge without the payment succeeding.
        // Expose the transition we actually persisted, keeping the phase's action and outputs.
        let mut result = self.to_result(attempt, &execution);
        result.status = attempt.status;
        Ok(result)
    }

    // -----------------------------------------------------------------------------------------
    // advance step / phase
    // -----------------------------------------------------------------------------------------

    /// Executes the next step of a phase `(attempt, phase)`, persisting the cursor and outputs.
    pub async fn advance_step(
        &self,
        attempt_id: &str,
        phase: FlowPhase,
    ) -> Result<StepAdvance, EngineError> {
        self.advance_step_inner(attempt_id, phase, &Map::new(), None)
            .await
    }

    /// [`Self::advance_step`] with the customer input of the phase (the OTP of a SUBMIT).
    pub async fn advance_step_with_input(
        &self,
        attempt_id: &str,
        phase: FlowPhase,
        form_data: &Map<String, Value>,
    ) -> Result<StepAdvance, EngineError> {
        self.advance_step_inner(attempt_id, phase, form_data, None)
            .await
    }

    async fn advance_step_inner(
        &self,
        attempt_id: &str,
        phase: FlowPhase,
        form_data: &Map<String, Value>,
        steps: Option<&[FlowStep]>,
    ) -> Result<StepAdvance, EngineError> {
        let mut attempt = self.get_attempt(attempt_id).await?;
        let owned_steps;
        let steps = match steps {
            Some(steps) => steps,
            None => {
                owned_steps = self.flow.get_steps_arc(phase, &attempt).await?;
                owned_steps.as_slice()
            }
        };
        let mut cursor = self
            .store
            .load_cursor(attempt_id, phase)
            .await?
            .unwrap_or_else(|| crate::ports::StepCursor::start(attempt_id, phase));
        if cursor.completed || cursor.next_index >= steps.len() {
            if !cursor.completed {
                cursor.completed = true;
                cursor.updated_at = Some(self.clock.now());
                self.store.save_cursor(&cursor).await?;
            }
            return Ok(StepAdvance {
                attempt_id: attempt_id.to_owned(),
                phase,
                step_id: None,
                step_index: None,
                canonical_status: None,
                substatus: None,
                canonical_error: None,
                output: StepOutputs::default(),
                response: None,
                client_action: None,
                branch: None,
                logs: Vec::new(),
                phase_status: phase_status(phase, !steps.is_empty()),
                finished: true,
            });
        }

        let index = cursor.next_index;
        let step = &steps[index];
        let state = self.read_context(&attempt).await?;
        let mut customer_fields = context_fields(&state);
        for (key, value) in form_data {
            customer_fields.insert(key.clone(), value.clone());
        }
        let credentials = self
            .credentials
            .as_ref()
            .map(|resolver| resolver.credentials(&attempt))
            .unwrap_or_default();
        let urls = object_field(&state, CONTEXT_URLS);
        let mut attempt_map = attempt.context_map();
        attempt_map.insert("context".to_owned(), Value::Object(state.clone()));
        let mut context = StepContext {
            phase: Some(phase),
            credentials,
            attempt: attempt_map,
            customer_fields: customer_fields.clone(),
            state: state.clone(),
            previous_response: cursor.previous_response.clone(),
            urls,
            template_values: customer_fields,
            pan_field_names: self.pan_field_names.clone(),
            ..StepContext::default()
        };
        let result = self.executor.execute(step, &mut context).await?;

        // Merge and persist the step outputs.
        let mut next_state = state;
        for (key, value) in &result.output.state {
            next_state.insert(key.clone(), value.clone());
        }
        let mut public_outputs = attempt.public_outputs.clone();
        for (key, value) in &result.output.public {
            public_outputs.insert(key.clone(), value.clone());
        }
        self.persist_outputs(
            &mut attempt,
            &next_state,
            &public_outputs,
            result.output.settled_amount,
            result.output.provider_reference.as_deref(),
            result.output.network_reference.as_deref(),
        )
        .await?;
        let mut logs = Vec::new();
        self.collect_logs(&attempt, phase, index, &result, &mut logs);
        self.store.record_steps(&logs).await?;

        let stopped = result.status != CanonicalStepStatus::Succeeded;
        let mut finished = stopped;
        let mut next_index = index + 1;
        if let Some(branch) = result.branch {
            let target = match branch {
                BranchOutcome::Then => step
                    .branch
                    .as_ref()
                    .and_then(|branch| branch.then_step_id.as_deref()),
                BranchOutcome::Else => step
                    .branch
                    .as_ref()
                    .and_then(|branch| branch.else_step_id.as_deref()),
            };
            match target.and_then(|target| {
                steps
                    .iter()
                    .enumerate()
                    .skip(index + 1)
                    .find(|(_, candidate)| candidate.id == target)
                    .map(|(position, _)| position)
            }) {
                Some(target_index) => {
                    next_index = target_index + 1;
                    finished = false;
                }
                None => finished = true,
            }
        }
        if next_index >= steps.len() {
            finished = true;
        }
        cursor.next_index = next_index;
        cursor.previous_response = result.response.clone();
        cursor.completed = finished;
        cursor.updated_at = Some(self.clock.now());
        self.store.save_cursor(&cursor).await?;

        let phase_status = if stopped {
            result.status.payment_status()
        } else {
            phase_status(phase, true)
        };
        Ok(StepAdvance {
            attempt_id: attempt_id.to_owned(),
            phase,
            step_id: Some(result.step_id.clone()),
            step_index: Some(index),
            canonical_status: Some(result.status),
            substatus: result.substatus.clone(),
            canonical_error: result.canonical_error.clone(),
            output: result.output.clone(),
            response: result.response.clone(),
            client_action: client_action_from(&result),
            branch: result.branch,
            logs: result.logs.clone(),
            phase_status,
            finished,
        })
    }

    async fn run_phase(
        &self,
        phase: FlowPhase,
        attempt: &mut Attempt,
        form_data: &Map<String, Value>,
    ) -> Result<PhaseExecution, EngineError> {
        // Shared `Arc` from the provider cache: no deep clone of the step list per phase.
        let steps = self.flow.get_steps_arc(phase, attempt).await?;
        if steps.is_empty() {
            return Ok(PhaseExecution {
                status: phase_status(phase, false),
                substatus: None,
                canonical_error: None,
                response: None,
                step_count: 0,
                outputs: StepOutputs::default(),
                client_action: None,
                context_ciphertext: None,
                merged_public_outputs: None,
                state: None,
            });
        }

        let mut state = self.read_context(attempt).await?;
        // Refund/Void inputs (`amount`, `adjustmentId`) become part of the phase state so
        // blueprints can read `STATE.amount` / `STATE.adjustmentId` (and templates
        // `{{state.amount}}` / `{{state.adjustmentId}}`), instead of only being merged into
        // customer fields. Other phases keep customer input out of the sealed state.
        if matches!(phase, FlowPhase::Refund | FlowPhase::Void) {
            for (key, value) in form_data {
                state.insert(key.clone(), value.clone());
            }
        }
        let mut public_outputs = attempt.public_outputs.clone();
        let credentials = self
            .credentials
            .as_ref()
            .map(|resolver| resolver.credentials(attempt))
            .unwrap_or_default();

        let mut previous_response: Option<Value> = None;
        let mut outputs = StepOutputs::default();
        let mut response = None;
        let mut client_action = None;
        let mut pending_logs = Vec::new();
        let mut index = 0usize;

        let (status, substatus, canonical_error) = loop {
            let step = &steps[index];
            let mut customer_fields = context_fields(&state);
            for (key, value) in form_data {
                customer_fields.insert(key.clone(), value.clone());
            }
            let urls = object_field(&state, CONTEXT_URLS);
            let mut attempt_map = attempt.context_map();
            attempt_map.insert("context".to_owned(), Value::Object(state.clone()));
            let mut context = StepContext {
                phase: Some(phase),
                credentials: credentials.clone(),
                attempt: attempt_map,
                customer_fields: customer_fields.clone(),
                state: state.clone(),
                previous_response: previous_response.clone(),
                urls,
                template_values: customer_fields,
                pan_field_names: self.pan_field_names.clone(),
                ..StepContext::default()
            };
            let result = match self.executor.execute(step, &mut context).await {
                Ok(result) => result,
                Err(error) => {
                    if !pending_logs.is_empty() {
                        let _ = self.store.record_steps(&pending_logs).await;
                    }
                    return Err(error);
                }
            };

            for (key, value) in &result.output.state {
                state.insert(key.clone(), value.clone());
            }
            for (key, value) in &result.output.public {
                public_outputs.insert(key.clone(), value.clone());
            }
            merge_outputs(&mut outputs, &result.output);
            self.collect_logs(attempt, phase, index, &result, &mut pending_logs);

            previous_response = result.response.clone();
            if result.response.is_some() {
                response = result.response.clone();
            }
            if let Some(action) = client_action_from(&result) {
                client_action = Some(action);
            }

            let stopped = result.status != CanonicalStepStatus::Succeeded;
            let mut finished = stopped;
            let mut next_index = index + 1;
            if let Some(branch) = result.branch {
                let target = match branch {
                    BranchOutcome::Then => step
                        .branch
                        .as_ref()
                        .and_then(|branch| branch.then_step_id.as_deref()),
                    BranchOutcome::Else => step
                        .branch
                        .as_ref()
                        .and_then(|branch| branch.else_step_id.as_deref()),
                };
                match target.and_then(|target| {
                    steps
                        .iter()
                        .enumerate()
                        .skip(index + 1)
                        .find(|(_, candidate)| candidate.id == target)
                        .map(|(position, _)| position)
                }) {
                    Some(target_index) => {
                        next_index = target_index + 1;
                        finished = false;
                    }
                    None => finished = true,
                }
            }
            if next_index >= steps.len() {
                finished = true;
            }
            if finished {
                let status = if stopped {
                    result.status.payment_status()
                } else {
                    phase_status(phase, true)
                };
                break (status, result.substatus, result.canonical_error);
            }
            index = next_index;
        };

        if !pending_logs.is_empty() {
            self.store.record_steps(&pending_logs).await?;
        }

        let defer_seal = matches!(phase, FlowPhase::Submit | FlowPhase::Verify)
            && !matches!(
                status,
                PaymentStatus::Unknown
                    | PaymentStatus::Failed
                    | PaymentStatus::Verifying
                    | PaymentStatus::AwaitingCustomer
            );

        let (context_ciphertext, merged_public_outputs, deferred_state) =
            if phase == FlowPhase::SettlementFetch {
                (None, None, None)
            } else if defer_seal {
                attempt.public_outputs = public_outputs.clone();
                if let Some(amount) = outputs.settled_amount {
                    attempt.settled_amount = Some(amount);
                }
                if let Some(reference) = &outputs.provider_reference {
                    attempt.provider_reference = Some(reference.clone());
                }
                if let Some(reference) = &outputs.network_reference {
                    attempt.network_reference = Some(reference.clone());
                }
                (None, Some(public_outputs), Some(state))
            } else {
                let ciphertext = if let Some(vault) = &self.vault {
                    let plaintext = serde_json::to_string(&state).map_err(|error| {
                        EngineError::with_code(500, "CONTEXT_SEAL_FAILED", error.to_string())
                    })?;
                    Some(vault.seal(&plaintext, "attempt-context").map_err(|error| {
                        EngineError::with_code(500, "CONTEXT_SEAL_FAILED", error)
                    })?)
                } else {
                    None
                };
                if let Some(ciphertext) = &ciphertext {
                    attempt.context_ciphertext = Some(ciphertext.clone());
                    attempt.context = Map::new();
                } else {
                    attempt.context = state;
                }
                attempt.public_outputs = public_outputs.clone();
                if let Some(amount) = outputs.settled_amount {
                    attempt.settled_amount = Some(amount);
                }
                if let Some(reference) = &outputs.provider_reference {
                    attempt.provider_reference = Some(reference.clone());
                }
                if let Some(reference) = &outputs.network_reference {
                    attempt.network_reference = Some(reference.clone());
                }
                (ciphertext, Some(public_outputs), None)
            };

        Ok(PhaseExecution {
            status,
            substatus,
            canonical_error,
            response,
            step_count: steps.len(),
            outputs,
            client_action,
            context_ciphertext,
            merged_public_outputs,
            state: deferred_state,
        })
    }

    // -----------------------------------------------------------------------------------------
    // confirm
    // -----------------------------------------------------------------------------------------

    pub async fn confirm(
        &self,
        attempt_id: &str,
        evidence: &Map<String, Value>,
        options: ConfirmOptions,
    ) -> Result<RailResult, EngineError> {
        let current = self.get_attempt(attempt_id).await?;
        self.confirm_with_attempt(current, evidence, options).await
    }

    pub async fn confirm_with_attempt(
        &self,
        attempt: Attempt,
        evidence: &Map<String, Value>,
        options: ConfirmOptions,
    ) -> Result<RailResult, EngineError> {
        let attempt_id = attempt.id.clone();
        let result = self.run_confirm(attempt, evidence, options).await;
        self.on_state_conflict(&attempt_id, result).await
    }

    async fn run_confirm(
        &self,
        mut current: Attempt,
        evidence: &Map<String, Value>,
        options: ConfirmOptions,
    ) -> Result<RailResult, EngineError> {
        if current.status == PaymentStatus::Succeeded {
            return Ok(RailResult {
                substatus: None,
                canonical_error: None,
                client_action: None,
                settlement: None,
                status: PaymentStatus::Succeeded,
                outputs: current.public_outputs.clone(),
                attempt: current,
                deferred_phase_patch: None,
            });
        }
        if options.claim {
            let claimed = self
                .store
                .claim_authorizing(&current.id, options.idempotency_key_hash.as_deref())
                .await?;
            if !claimed {
                let latest = self.get_attempt(&current.id).await?;
                return Ok(RailResult::persisted(latest));
            }
            current.status = PaymentStatus::Authorizing;
            current.point_of_no_return = true;
            self.publish(&current, None);
        } else {
            if current.status == PaymentStatus::Unknown && current.point_of_no_return {
                return Err(EngineError::new(
                    409,
                    codes::POINT_OF_NO_RETURN,
                    "A money-moving attempt in UNKNOWN cannot be resubmitted",
                ));
            }
            self.transition(
                &mut current,
                PaymentStatus::Authorizing,
                AttemptPatch {
                    point_of_no_return: Some(true),
                    ..AttemptPatch::default()
                },
            )
            .await?;
        }

        let input = allow_listed_customer_input(evidence);
        let mut execution = self
            .run_phase(FlowPhase::Submit, &mut current, &input)
            .await?;
        match execution.status {
            PaymentStatus::Unknown => {
                let patch = with_phase_outputs(execution_error_patch(&execution), &execution);
                match self
                    .transition(&mut current, PaymentStatus::Unknown, patch.clone())
                    .await
                {
                    Ok(()) => {}
                    Err(error) if error.code == codes::ATTEMPT_STATE_CONFLICT => {
                        let mut fresh = self.get_attempt(&current.id).await?;
                        match fresh.status {
                            PaymentStatus::Unknown
                            | PaymentStatus::Succeeded
                            | PaymentStatus::Failed
                            | PaymentStatus::Expired
                            | PaymentStatus::Cancelled
                            | PaymentStatus::Blocked => {
                                // Another writer already recorded an unresolved or terminal outcome.
                                return Ok(RailResult::persisted(fresh));
                            }
                            PaymentStatus::Verifying | PaymentStatus::Authorizing => {
                                // A poll inquiry moved the attempt while SUBMIT timed out. The ambiguous
                                // SUBMIT still owns the outcome: record UNKNOWN with canonical_error.
                                match self
                                    .transition(&mut fresh, PaymentStatus::Unknown, patch)
                                    .await
                                {
                                    Ok(()) => return Ok(self.to_result(&fresh, &execution)),
                                    Err(error) if error.code == codes::ATTEMPT_STATE_CONFLICT => {
                                        let latest = self.get_attempt(&current.id).await?;
                                        return Ok(RailResult::persisted(latest));
                                    }
                                    Err(error) => return Err(error),
                                }
                            }
                            _ => return Ok(RailResult::persisted(fresh)),
                        }
                    }
                    Err(error) => return Err(error),
                }
                return Ok(self.to_result(&current, &execution));
            }
            // Seeded gateway rules report RETRYABLE_OTP as a substatus, while other
            // providers put it in canonical_error. Neither is a settlement candidate.
            PaymentStatus::AwaitingCustomer
                if is_retryable_otp(execution.canonical_error.as_deref())
                    || execution.substatus.as_deref() == Some("RETRYABLE_OTP") =>
            {
                return self.handle_retryable_otp(&mut current, &execution).await;
            }
            PaymentStatus::Failed => {
                self.transition(
                    &mut current,
                    PaymentStatus::Failed,
                    with_phase_outputs(execution_error_patch(&execution), &execution),
                )
                .await?;
                self.release_slot(&current, "FAILED").await?;
                return Ok(self.to_result(&current, &execution));
            }
            PaymentStatus::Verifying => {
                self.transition(
                    &mut current,
                    PaymentStatus::Verifying,
                    with_phase_outputs(AttemptPatch::default(), &execution),
                )
                .await?;
                return Ok(self.to_result(&current, &execution));
            }
            _ => {}
        }
        if execution.step_count == 0 {
            // A rail without a SUBMIT stack (redirect / webhook / inquiry-confirmed) cannot settle
            // from the confirm call itself: the outcome is established by a verified inquiry, which
            // also finalizes the attempt (`DynamicRailEngine.ts:549-554`). `without_finalize` only
            // moves the *finalize* transaction to the caller, so the inquiry owns the write on both
            // paths; answering an error here would make a step-less rail unconfirmable.
            return self.run_inquire(&current.id).await;
        }
        let combined = execution
            .response
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let trusted = verify_trusted_success_facts(&combined, &current);
        if !trusted.trusted {
            self.seal_execution_context(&mut current, &mut execution, false)?;
            self.transition(
                &mut current,
                PaymentStatus::Unknown,
                with_phase_outputs(
                    AttemptPatch {
                        canonical_error: Some(codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned()),
                        ..AttemptPatch::default()
                    },
                    &execution,
                ),
            )
            .await?;
            return Ok(RailResult {
                status: PaymentStatus::Unknown,
                substatus: None,
                canonical_error: Some(codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned()),
                client_action: None,
                settlement: None,
                outputs: execution.outputs.public.clone(),
                attempt: current,
                deferred_phase_patch: None,
            });
        }
        let sealed_trusted = self.seal_execution_context(&mut current, &mut execution, true)?;
        if !options.finalize {
            // The caller owns the finalize transaction (`PgFinalizeUnit::finalize_success_with_patch`),
            // so defer the phase-output patch to be folded into the single terminal/escrow UPDATE.
            let patch = with_phase_outputs(AttemptPatch::default(), &execution);
            if patch != AttemptPatch::default() {
                patch.clone().apply(&mut current, self.clock.now());
            }
            if sealed_trusted && execution.step_count > 0 {
                self.mark_trusted_sealed(&current.id);
            }
            return Ok(RailResult {
                status: current.status,
                substatus: current.substatus.clone(),
                canonical_error: None,
                client_action: execution.client_action.clone(),
                settlement: None,
                outputs: execution.outputs.public.clone(),
                attempt: current,
                deferred_phase_patch: Some(patch),
            });
        }
        self.persist_phase_outputs(&mut current, &execution).await?;
        if sealed_trusted && execution.step_count > 0 {
            self.mark_trusted_sealed(&current.id);
        }
        let finalized = self.finalize_success(&current).await?;
        Ok(self.success_result(current, execution.outputs.public.clone(), finalized))
    }

    async fn handle_retryable_otp(
        &self,
        attempt: &mut Attempt,
        execution: &PhaseExecution,
    ) -> Result<RailResult, EngineError> {
        let counts_toward_lockout = self
            .store
            .otp_counts_toward_lockout(
                attempt.gateway_version_id.as_deref(),
                execution.canonical_error.as_deref(),
                execution.substatus.as_deref(),
            )
            .await?;
        let next_attempts = if counts_toward_lockout {
            attempt.otp_attempts.saturating_add(1)
        } else {
            attempt.otp_attempts
        };
        let maximum = attempt.max_otp_attempts.unwrap_or(3);
        if counts_toward_lockout && next_attempts >= maximum {
            let mut patch = with_phase_outputs(execution_error_patch(execution), execution);
            patch.otp_attempts = Some(next_attempts);
            self.transition(attempt, PaymentStatus::Failed, patch)
                .await?;
            self.release_slot(attempt, "FAILED").await?;
            return Ok(RailResult {
                status: PaymentStatus::Failed,
                substatus: execution.substatus.clone(),
                canonical_error: Some("RETRYABLE_OTP".to_owned()),
                client_action: None,
                settlement: None,
                outputs: execution.outputs.public.clone(),
                attempt: attempt.clone(),
                deferred_phase_patch: None,
            });
        }
        let patch = with_phase_outputs(
            AttemptPatch {
                otp_attempts: Some(next_attempts),
                canonical_error: Some("RETRYABLE_OTP".to_owned()),
                // Definitive OTP rejection returned to the form with no money moved; clear the
                // submit claim flag so explicit cancel and window-abandonment cancellation work.
                point_of_no_return: Some(false),
                ..AttemptPatch::default()
            },
            execution,
        );
        self.transition(attempt, PaymentStatus::AwaitingCustomer, patch)
            .await?;
        Ok(RailResult {
            status: PaymentStatus::AwaitingCustomer,
            substatus: execution.substatus.clone(),
            canonical_error: Some("RETRYABLE_OTP".to_owned()),
            client_action: None,
            settlement: None,
            outputs: execution.outputs.public.clone(),
            attempt: attempt.clone(),
            deferred_phase_patch: None,
        })
    }

    // -----------------------------------------------------------------------------------------
    // inquiry
    // -----------------------------------------------------------------------------------------

    pub async fn inquire(&self, attempt_id: &str) -> Result<RailResult, EngineError> {
        let result = self.run_inquire(attempt_id).await;
        self.on_state_conflict(attempt_id, result).await
    }

    async fn run_inquire(&self, attempt_id: &str) -> Result<RailResult, EngineError> {
        let mut current = self.get_attempt(attempt_id).await?;
        if current.status == PaymentStatus::Succeeded {
            return Ok(RailResult {
                status: PaymentStatus::Succeeded,
                substatus: None,
                canonical_error: None,
                client_action: None,
                settlement: None,
                outputs: current.public_outputs.clone(),
                attempt: current,
                deferred_phase_patch: None,
            });
        }
        let late_success_candidate = matches!(
            current.status,
            PaymentStatus::Failed | PaymentStatus::Expired
        );
        if !late_success_candidate
            && current.status != PaymentStatus::Unknown
            && current.status != PaymentStatus::Verifying
        {
            self.transition(
                &mut current,
                PaymentStatus::Verifying,
                AttemptPatch::default(),
            )
            .await?;
        }
        let empty = Map::new();
        let mut execution = self
            .run_phase(FlowPhase::Verify, &mut current, &empty)
            .await?;
        match execution.status {
            PaymentStatus::Unknown => {
                self.transition(
                    &mut current,
                    PaymentStatus::Unknown,
                    with_phase_outputs(execution_error_patch(&execution), &execution),
                )
                .await?;
                return Ok(self.to_result(&current, &execution));
            }
            PaymentStatus::Failed => {
                let context = self.read_context(&current).await?;
                if context
                    .get(TRUSTED_SUCCESS_OBSERVED)
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    self.transition(
                        &mut current,
                        PaymentStatus::Unknown,
                        with_phase_outputs(
                            AttemptPatch {
                                canonical_error: Some(
                                    codes::CONFLICTING_TRUSTED_SIGNALS.to_owned(),
                                ),
                                ..AttemptPatch::default()
                            },
                            &execution,
                        ),
                    )
                    .await?;
                    self.open_case(
                        "CONFLICT",
                        CasePriority::P1,
                        &current.id,
                        "Conflicting trusted signals",
                        format!(
                            "Attempt {} received a failure signal from the gateway while a trusted success had already been observed. The attempt is frozen in UNKNOWN for operator review.",
                            current.id
                        ),
                        4,
                    );
                    return Ok(RailResult {
                        status: PaymentStatus::Unknown,
                        substatus: None,
                        canonical_error: Some(codes::CONFLICTING_TRUSTED_SIGNALS.to_owned()),
                        client_action: None,
                        settlement: None,
                        outputs: execution.outputs.public.clone(),
                        attempt: current,
                        deferred_phase_patch: None,
                    });
                }
                self.transition(
                    &mut current,
                    PaymentStatus::Failed,
                    with_phase_outputs(execution_error_patch(&execution), &execution),
                )
                .await?;
                self.release_slot(&current, "INQUIRY_FAILED").await?;
                return Ok(self.to_result(&current, &execution));
            }
            PaymentStatus::Verifying | PaymentStatus::AwaitingCustomer => {
                self.transition(
                    &mut current,
                    execution.status,
                    with_phase_outputs(AttemptPatch::default(), &execution),
                )
                .await?;
                return Ok(self.to_result(&current, &execution));
            }
            _ => {}
        }
        let response = execution
            .response
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let trusted = verify_trusted_success_facts(&response, &current);
        if !trusted.trusted {
            self.seal_execution_context(&mut current, &mut execution, false)?;
            self.transition(
                &mut current,
                PaymentStatus::Unknown,
                with_phase_outputs(
                    AttemptPatch {
                        canonical_error: Some(codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned()),
                        ..AttemptPatch::default()
                    },
                    &execution,
                ),
            )
            .await?;
            return Ok(RailResult {
                status: PaymentStatus::Unknown,
                substatus: None,
                canonical_error: Some(codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned()),
                client_action: None,
                settlement: None,
                outputs: execution.outputs.public.clone(),
                attempt: current,
                deferred_phase_patch: None,
            });
        }
        let sealed_trusted = self.seal_execution_context(&mut current, &mut execution, true)?;
        self.persist_phase_outputs(&mut current, &execution).await?;
        if sealed_trusted && execution.step_count > 0 {
            self.mark_trusted_sealed(&current.id);
        }
        let finalized = self.finalize_success(&current).await?;
        Ok(self.success_result(current, execution.outputs.public.clone(), finalized))
    }

    // -----------------------------------------------------------------------------------------
    // callbacks
    // -----------------------------------------------------------------------------------------

    pub async fn verify_callback(
        &self,
        channel: &str,
        raw_request: &Value,
    ) -> Result<RailResult, EngineError> {
        let verifier = self.callback_verifier.as_ref().ok_or_else(|| {
            EngineError::with_code(
                501,
                codes::CALLBACK_VERIFIER_MISSING,
                "Callback verifier is not configured",
            )
        })?;
        let verification = verifier.verify(channel, raw_request).await?;
        let Some(attempt_id) = verification
            .attempt_id
            .clone()
            .filter(|_| verification.verified)
        else {
            return Err(EngineError::with_code(
                401,
                codes::CALLBACK_VERIFICATION_FAILED,
                verification
                    .reason
                    .clone()
                    .unwrap_or_else(|| "Callback verification failed".to_owned()),
            ));
        };
        let mut current = self.get_attempt(&attempt_id).await?;
        let dedupe_key = callback_dedupe_key(channel, raw_request, &attempt_id);
        if let Some(inbox) = &self.callback_inbox {
            if !inbox.accept(channel, &dedupe_key, &attempt_id) {
                return Ok(RailResult::persisted(current));
            }
        }
        match finalize_guard(current.status) {
            FinalizeGuard::Idempotent if !verification.must_inquire => {
                if verify_trusted_success_facts(&verification.evidence, &current).trusted {
                    return Ok(RailResult::persisted(current));
                }
                return Err(EngineError::terminal_contradicting_callback(
                    current.status.as_str(),
                ));
            }
            FinalizeGuard::Refuse => {
                return Err(EngineError::terminal_cannot_finalize(
                    current.status.as_str(),
                ));
            }
            _ => {}
        }
        let environment = verification
            .evidence
            .get("environment")
            .or_else(|| verification.evidence.get("env"));
        if let Some(environment) = environment {
            if stringify_value(environment) != current.env.as_str() {
                return Err(EngineError::new(
                    409,
                    codes::CALLBACK_ENVIRONMENT_MISMATCH,
                    "Callback environment does not match the attempt",
                ));
            }
        }
        if verification.must_inquire {
            return self.run_inquire(&attempt_id).await;
        }
        if !verify_trusted_success_facts(&verification.evidence, &current).trusted {
            return self
                .on_state_conflict(
                    &attempt_id,
                    async {
                        self.transition(
                            &mut current,
                            PaymentStatus::Unknown,
                            AttemptPatch {
                                canonical_error: Some(
                                    codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned(),
                                ),
                                ..AttemptPatch::default()
                            },
                        )
                        .await?;
                        Ok(RailResult {
                            status: PaymentStatus::Unknown,
                            substatus: None,
                            canonical_error: Some(codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned()),
                            client_action: None,
                            settlement: None,
                            outputs: current.public_outputs.clone(),
                            attempt: current.clone(),
                            deferred_phase_patch: None,
                        })
                    }
                    .await,
                )
                .await;
        }
        let finalized = self.finalize_success(&current).await?;
        Ok(self.success_result(current.clone(), current.public_outputs.clone(), finalized))
    }

    // -----------------------------------------------------------------------------------------
    // refund / cancel
    // -----------------------------------------------------------------------------------------

    /// The gateway-side refund (`VOID` before a settlement, `REFUND` after it).
    ///
    /// The journal is not posted here: the governance finalizer posts the approved adjustment in the
    /// same transaction that marks it EXECUTED (`finalizeRefundAdjustment`).
    pub async fn refund(
        &self,
        attempt_id: &str,
        amount: Decimal,
        adjustment_id: &str,
    ) -> Result<RailResult, EngineError> {
        let mut current = self.get_attempt(attempt_id).await?;
        if amount <= Decimal::ZERO {
            return Err(EngineError::new(
                400,
                codes::INVALID_REFUND_AMOUNT,
                "Refund amount must be greater than zero",
            ));
        }
        if !current.status.holds_money()
            || current.status == PaymentStatus::Refunded
            || current.is_aml_held()
        {
            return Err(EngineError::new(
                409,
                codes::ATTEMPT_TERMINAL,
                format!(
                    "A refund needs a settled payment; the attempt is {}{}",
                    current.status.as_str(),
                    if current.is_aml_held() {
                        " (AML hold)"
                    } else {
                        ""
                    }
                ),
            ));
        }
        let refundable_cap = current
            .settled_amount
            .unwrap_or(current.total_charged_amount);
        if amount > refundable_cap {
            return Err(EngineError::new(
                400,
                codes::REFUND_AMOUNT_EXCEEDED,
                "Refund amount exceeds the settled amount",
            ));
        }
        let prior_refunded = self
            .store
            .refunded_amount(&current.id, Some(adjustment_id))
            .await?;
        let cumulative_refunded = prior_refunded.checked_add(amount).ok_or_else(|| {
            EngineError::new(
                400,
                codes::REFUND_AMOUNT_EXCEEDED,
                "Refund amount exceeds the remaining refundable amount",
            )
        })?;
        if cumulative_refunded > refundable_cap {
            return Err(EngineError::new(
                400,
                codes::REFUND_AMOUNT_EXCEEDED,
                "Refund amount exceeds the remaining refundable amount",
            ));
        }
        let phase = if current.settled_amount.is_none() {
            FlowPhase::Void
        } else {
            FlowPhase::Refund
        };
        let mut input = Map::new();
        input.insert("amount".to_owned(), Value::String(format!("{amount:.4}")));
        input.insert(
            "adjustmentId".to_owned(),
            Value::String(adjustment_id.to_owned()),
        );
        let execution = self.run_phase(phase, &mut current, &input).await?;
        if execution.status == PaymentStatus::Unknown {
            self.persist_phase_outputs(&mut current, &execution).await?;
            if let Some(scheduler) = &self.reconciliation {
                scheduler.schedule(&current.id, Some(adjustment_id));
            }
            return Ok(RailResult {
                status: PaymentStatus::Unknown,
                substatus: execution.substatus.clone(),
                canonical_error: execution.canonical_error.clone(),
                client_action: None,
                settlement: None,
                outputs: execution.outputs.public.clone(),
                attempt: current,
                deferred_phase_patch: None,
            });
        }
        if execution.status == PaymentStatus::Failed {
            self.persist_phase_outputs(&mut current, &execution).await?;
            if let Some(scheduler) = &self.reconciliation {
                scheduler.schedule(&current.id, Some(adjustment_id));
            }
            return Ok(self.to_result(&current, &execution));
        }
        let fully_refunded = cumulative_refunded == refundable_cap;
        let next = if fully_refunded {
            PaymentStatus::Refunded
        } else {
            PaymentStatus::PartiallyRefunded
        };
        self.transition(
            &mut current,
            next,
            with_phase_outputs(AttemptPatch::default(), &execution),
        )
        .await?;
        Ok(RailResult {
            status: next,
            substatus: None,
            canonical_error: None,
            client_action: None,
            settlement: None,
            outputs: execution.outputs.public.clone(),
            attempt: current,
            deferred_phase_patch: None,
        })
    }

    /// `cancelAttemptAtomically` plus the slot release.
    pub async fn cancel(&self, attempt_id: &str) -> Result<CancelResult, EngineError> {
        // Port of `cancelAttemptAtomically` (`api/internal/checkout.ts:1064`): the status write and
        // the link-counter decrement are one transaction; no substatus and no transition event.
        let outcome = self.store.cancel_attempt(attempt_id).await?;
        if !outcome.released && outcome.status != PaymentStatus::Cancelled {
            return Err(EngineError::new(
                409,
                codes::ATTEMPT_NOT_CANCELLABLE,
                "The attempt can no longer be cancelled",
            ));
        }
        Ok(CancelResult {
            attempt_id: attempt_id.to_owned(),
            status: outcome.status,
            released: outcome.released,
        })
    }

    /// Execute the `CANCEL` flow phase (when defined on the gateway version) before cancelling
    /// the local attempt atomically (`E-F07`).
    pub async fn cancel_at_gateway(&self, attempt_id: &str) -> Result<CancelResult, EngineError> {
        let mut current = self.get_attempt(attempt_id).await?;
        let cancellable = current.terminal_at.is_none()
            && !current.point_of_no_return
            && !current.is_aml_held()
            && !matches!(
                current.status,
                PaymentStatus::Succeeded
                    | PaymentStatus::Authorizing
                    | PaymentStatus::Refunded
                    | PaymentStatus::PartiallyRefunded
                    | PaymentStatus::Failed
                    | PaymentStatus::Expired
                    | PaymentStatus::Cancelled
                    | PaymentStatus::Blocked
                    | PaymentStatus::Disputed
            );
        if !cancellable {
            if current.status == PaymentStatus::Cancelled {
                return Ok(CancelResult {
                    attempt_id: attempt_id.to_owned(),
                    status: current.status,
                    released: false,
                });
            }
            return Err(EngineError::new(
                409,
                codes::ATTEMPT_NOT_CANCELLABLE,
                "The attempt can no longer be cancelled",
            ));
        }
        let cancel_steps = self.flow.get_steps_arc(FlowPhase::Cancel, &current).await?;
        if !cancel_steps.is_empty() {
            let execution = self
                .run_phase(FlowPhase::Cancel, &mut current, &Map::new())
                .await?;
            if execution.status == PaymentStatus::Failed {
                self.persist_phase_outputs(&mut current, &execution).await?;
                return Err(EngineError::with_code(
                    502,
                    execution
                        .canonical_error
                        .unwrap_or_else(|| "GATEWAY_CANCEL_FAILED".to_owned()),
                    "Gateway cancel phase rejected the cancellation",
                ));
            }
            if execution.status == PaymentStatus::Unknown {
                if current.status == PaymentStatus::Unknown
                    || is_allowed(current.status, PaymentStatus::Unknown)
                {
                    self.transition(
                        &mut current,
                        PaymentStatus::Unknown,
                        with_phase_outputs(execution_error_patch(&execution), &execution),
                    )
                    .await?;
                } else {
                    self.persist_phase_outputs(&mut current, &execution).await?;
                }
                if let Some(scheduler) = &self.reconciliation {
                    scheduler.schedule(&current.id, None);
                }
                return Err(EngineError::with_code(
                    502,
                    execution
                        .canonical_error
                        .unwrap_or_else(|| "GATEWAY_CANCEL_UNKNOWN".to_owned()),
                    "Gateway cancel outcome is unknown; cancellation deferred for reconciliation",
                ));
            }
            self.persist_phase_outputs(&mut current, &execution).await?;
        }
        self.cancel(attempt_id).await
    }

    /// Execute the `CAPTURE` phase for two-phase authorize-then-capture flows (`E-F07`).
    pub async fn capture(&self, attempt_id: &str) -> Result<RailResult, EngineError> {
        let mut current = self.get_attempt(attempt_id).await?;
        match finalize_guard(current.status) {
            FinalizeGuard::Idempotent => {
                return Ok(RailResult::persisted(current));
            }
            FinalizeGuard::Refuse => {
                return Err(EngineError::terminal_cannot_finalize(
                    current.status.as_str(),
                ));
            }
            FinalizeGuard::Allow => {}
        }
        if current.status == PaymentStatus::Failed
            && current.substatus.as_deref() == Some(AML_VOID_SUBSTATUS)
        {
            return Err(EngineError::terminal_aml_void());
        }
        if current.is_aml_held() {
            return Err(EngineError::new(
                409,
                codes::ATTEMPT_TERMINAL,
                "The attempt is under AML hold and cannot be captured",
            ));
        }
        if !matches!(
            current.status,
            PaymentStatus::Authorizing | PaymentStatus::Unknown | PaymentStatus::Verifying
        ) {
            return Err(EngineError::new(
                409,
                codes::ATTEMPT_TERMINAL,
                format!(
                    "The attempt is {} and is not awaiting capture",
                    current.status.as_str()
                ),
            ));
        }
        let mut execution = self
            .run_phase(FlowPhase::Capture, &mut current, &Map::new())
            .await?;
        if execution.status == PaymentStatus::Succeeded {
            let response = execution
                .response
                .as_ref()
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let trusted = verify_trusted_success_facts(&response, &current);
            if !trusted.trusted {
                self.seal_execution_context(&mut current, &mut execution, false)?;
                self.transition(
                    &mut current,
                    PaymentStatus::Unknown,
                    with_phase_outputs(
                        AttemptPatch {
                            canonical_error: Some(codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned()),
                            ..AttemptPatch::default()
                        },
                        &execution,
                    ),
                )
                .await?;
                return Ok(RailResult {
                    status: PaymentStatus::Unknown,
                    substatus: None,
                    canonical_error: Some(codes::TRUSTED_SUCCESS_FACTS_FAILED.to_owned()),
                    client_action: None,
                    settlement: None,
                    outputs: execution.outputs.public.clone(),
                    attempt: current,
                    deferred_phase_patch: None,
                });
            }
            let sealed_trusted = self.seal_execution_context(&mut current, &mut execution, true)?;
            self.persist_phase_outputs(&mut current, &execution).await?;
            if sealed_trusted && execution.step_count > 0 {
                self.mark_trusted_sealed(&current.id);
            }
            let slot = self.finalize_success(&current).await?;
            let refreshed = self.get_attempt(&current.id).await?;
            return Ok(self.success_result(refreshed, execution.outputs.public, slot));
        }
        self.persist_phase_outputs(&mut current, &execution).await?;
        Ok(self.to_result(&current, &execution))
    }

    /// Re-run the `INITIATE` phase with `{ "resend": true }` to dispatch a fresh OTP challenge
    /// without creating a new attempt or re-reserving a slot.
    pub async fn resend_otp(&self, attempt_id: &str) -> Result<RailResult, EngineError> {
        let mut current = self.get_attempt(attempt_id).await?;
        let steps = self
            .flow
            .get_steps_arc(FlowPhase::Initiate, &current)
            .await?;
        if steps.is_empty() {
            return Ok(RailResult::persisted(current));
        }
        let mut input = Map::new();
        input.insert("resend".to_owned(), Value::Bool(true));
        let execution = self
            .run_phase(FlowPhase::Initiate, &mut current, &input)
            .await?;
        let _ = self.persist_phase_outputs(&mut current, &execution).await;
        let mut result = self.to_result(&current, &execution);
        if result.status == PaymentStatus::Succeeded {
            result.status = current.status;
        }
        Ok(result)
    }

    /// Execute the read-only `SETTLEMENT_FETCH` phase to retrieve gateway settlement statements
    /// or batch reports (`E-F07`).
    pub async fn fetch_settlement(
        &self,
        attempt_id: &str,
        extra_input: &Map<String, Value>,
    ) -> Result<Map<String, Value>, EngineError> {
        let mut current = self.get_attempt(attempt_id).await?;
        let execution = self
            .run_phase(FlowPhase::SettlementFetch, &mut current, extra_input)
            .await?;
        Ok(execution.outputs.public)
    }

    // -----------------------------------------------------------------------------------------
    // finalize
    // -----------------------------------------------------------------------------------------

    async fn finalize_success(&self, attempt: &Attempt) -> Result<SlotCommit, EngineError> {
        let fresh = self.get_attempt(&attempt.id).await?;
        match finalize_guard(fresh.status) {
            FinalizeGuard::Idempotent => {
                return Ok(idempotent_commit(&fresh));
            }
            FinalizeGuard::Refuse => {
                return Err(EngineError::terminal_cannot_finalize(fresh.status.as_str()));
            }
            FinalizeGuard::Allow => {}
        }
        if fresh.status == PaymentStatus::Failed
            && fresh.substatus.as_deref() == Some(AML_VOID_SUBSTATUS)
        {
            return Err(EngineError::terminal_aml_void());
        }
        if fresh.is_aml_held() {
            return self.escrow_held_capture(&fresh).await;
        }
        let previous_status = fresh.status;
        let claimed = self.store.claim_finalize(&fresh.id, fresh.status).await?;
        if !claimed {
            let latest = self.get_attempt(&fresh.id).await?;
            if latest.status != PaymentStatus::Succeeded {
                return Err(EngineError::new(
                    409,
                    codes::ATTEMPT_FINALIZE_CONFLICT,
                    format!(
                        "The attempt is already being finalized (status {})",
                        latest.status
                    ),
                ));
            }
            return Ok(idempotent_commit(&latest));
        }
        // The slot commit is the point of no return of the claimed region. Its own transaction
        // either settles the counters (and, on SUSPENSE, the journal, the refund draft and the
        // case) or rolls back entirely, so a failure here leaves nothing behind and the claim is
        // released for a retry. Once the commit succeeded the claim is deliberately kept: releasing
        // it would let a retry commit a second slot for the same payment, which routes a settled
        // payment to SUSPENSE (or double-counts an open link).
        let commit = match self.slots.commit(&fresh).await {
            Ok(commit) => commit,
            Err(error) => {
                self.release_finalize_claim(&fresh).await;
                return Err(error.into());
            }
        };
        self.complete_finalize(&fresh, commit, previous_status)
            .await
    }

    /// Clears an interrupted finalize claim **only** when the slot commit itself failed.
    ///
    /// Best effort: the caller is already failing, and a claim that survives keeps the money
    /// fail-closed (a retry answers `409 ATTEMPT_FINALIZE_CONFLICT` instead of settling twice).
    async fn release_finalize_claim(&self, attempt: &Attempt) {
        let _ = self
            .store
            .update_attempt(
                &attempt.id,
                AttemptPatch {
                    clear_substatus: true,
                    expected_status: Some(attempt.status),
                    ..AttemptPatch::default()
                },
            )
            .await;
    }

    /// The post-commit half of `finalize_success`: the SUSPENSE route, or the confirmation posting
    /// plus the `SUCCEEDED` write.
    async fn complete_finalize(
        &self,
        fresh: &Attempt,
        commit: SlotCommit,
        previous_status: PaymentStatus,
    ) -> Result<SlotCommit, EngineError> {
        if commit.outcome == SlotOutcome::Suspense {
            let _ = self
                .store
                .update_attempt(
                    &fresh.id,
                    AttemptPatch {
                        status: Some(PaymentStatus::Succeeded),
                        substatus: Some(SUSPENSE_SETTLEMENT_SUBSTATUS.to_owned()),
                        clear_canonical_error: true,
                        ledger_entry_id: commit.journal_entry_id.clone(),
                        expected_status: Some(fresh.status),
                        ..AttemptPatch::default()
                    },
                )
                .await?;
            let mut settled = fresh.clone();
            settled.status = PaymentStatus::Succeeded;
            settled.substatus = Some(SUSPENSE_SETTLEMENT_SUBSTATUS.to_owned());
            if let Some(entry) = &commit.journal_entry_id {
                settled.ledger_entry_id = Some(entry.clone());
            }
            let outcome = FinalizeOutcome {
                commit,
                attempt: settled,
                previous_status,
                idempotent: false,
            };
            self.after_finalize(&outcome).await?;
            return Ok(outcome.commit);
        }
        let posted = match self.post_confirmation(fresh).await {
            Ok(posted) => posted,
            // TS `postPaymentConfirmation` returns `null` when the template has no line (a
            // merchant-direct confirmation with a zero commission): there is no journal to post
            // and the attempt still finalizes.
            Err(error) if error.code == codes::MERCHANT_DIRECT_ZERO_COMMISSION => None,
            Err(error) => return Err(error),
        };
        let mut patch = AttemptPatch {
            status: Some(PaymentStatus::Succeeded),
            clear_substatus: true,
            clear_canonical_error: true,
            expected_status: Some(fresh.status),
            ..AttemptPatch::default()
        };
        if let Some(entry) = &posted {
            patch.ledger_entry_id = Some(entry.entry_id.clone());
        }
        let mut updated = self.store.update_attempt(&fresh.id, patch).await?;
        updated.status = PaymentStatus::Succeeded;
        let outcome = FinalizeOutcome {
            commit: SlotCommit {
                outcome: SlotOutcome::Committed,
                journal_entry_id: posted.map(|entry| entry.entry_id),
                adjustment_id: None,
                operator_case_id: None,
                reason: None,
            },
            attempt: updated,
            previous_status,
            idempotent: false,
        };
        self.after_finalize(&outcome).await?;
        Ok(outcome.commit)
    }

    /// `GAP-015`: the gateway capture of an AML-held attempt is verified, so the money is escrowed.
    async fn escrow_held_capture(&self, attempt: &Attempt) -> Result<SlotCommit, EngineError> {
        let mut journal_entry_id = attempt.ledger_entry_id.clone();
        let mut updated = if let Some(ledger) = &self.ledger {
            if attempt.ownership_mode != OwnershipMode::MerchantDirect && journal_entry_id.is_none()
            {
                let posted = ledger.post_scenario(held_escrow_posting(attempt)).await?;
                journal_entry_id = Some(posted.entry_id.clone());
                self.store
                    .update_attempt(
                        &attempt.id,
                        AttemptPatch {
                            substatus: Some(AML_HOLD_SUBSTATUS.to_owned()),
                            ledger_entry_id: Some(posted.entry_id),
                            ..AttemptPatch::default()
                        },
                    )
                    .await?
            } else {
                attempt.clone()
            }
        } else {
            attempt.clone()
        };
        updated.substatus = Some(AML_HOLD_SUBSTATUS.to_owned());
        if let Some(entry) = &journal_entry_id {
            updated.ledger_entry_id = Some(entry.clone());
        }
        let reason = if journal_entry_id.is_some() {
            "AML_HOLD_ESCROWED"
        } else {
            "AML_HOLD_NO_ESCROW"
        };
        let outcome = FinalizeOutcome {
            commit: SlotCommit {
                outcome: SlotOutcome::Held,
                journal_entry_id,
                adjustment_id: None,
                operator_case_id: None,
                reason: Some(reason.to_owned()),
            },
            attempt: updated,
            previous_status: attempt.status,
            idempotent: false,
        };
        self.after_finalize(&outcome).await?;
        Ok(outcome.commit)
    }

    /// Everything the TypeScript engine runs **after** the finalize transaction.
    ///
    /// The checkout route calls this right after its single-transaction
    /// [`crate::adapters::PgFinalizeUnit::finalize_success`], so the port path and the transactional
    /// path share one tail (transition event, sealed `trustedSuccessObserved`, P2 late-success case,
    /// reporting evaluation).
    pub async fn after_finalize(&self, outcome: &FinalizeOutcome) -> Result<(), EngineError> {
        let already_sealed = self.take_trusted_sealed(&outcome.attempt.id);
        match outcome.commit.outcome {
            SlotOutcome::Held => {
                self.publish(&outcome.attempt, Some(AML_HOLD_SUBSTATUS));
                if already_sealed {
                    Ok(())
                } else {
                    // A held capture is not settled: a context seal failure must not fail the confirm.
                    self.seal_trusted_success(&outcome.attempt, false).await
                }
            }
            SlotOutcome::Suspense => {
                self.publish(&outcome.attempt, Some(SUSPENSE_SETTLEMENT_SUBSTATUS));
                Ok(())
            }
            SlotOutcome::Committed => {
                self.publish(&outcome.attempt, None);
                if !already_sealed {
                    self.seal_trusted_success(&outcome.attempt, true).await?;
                }
                if matches!(
                    outcome.previous_status,
                    PaymentStatus::Failed | PaymentStatus::Expired
                ) {
                    self.open_case(
                        "LATE_SUCCESS",
                        CasePriority::P2,
                        &outcome.attempt.id,
                        "Late success recovered",
                        format!(
                            "Attempt {} succeeded after it had reached {}. Verify the customer notification and the merchant credit.",
                            outcome.attempt.id, outcome.previous_status
                        ),
                        24,
                    );
                }
                if let Some(reporting) = &self.reporting {
                    let amount = outcome
                        .attempt
                        .settled_amount
                        .unwrap_or_else(|| outcome.attempt.charged_amount());
                    reporting.evaluate(
                        &outcome.attempt.id,
                        outcome.attempt.merchant_id.as_deref(),
                        amount,
                        &outcome.attempt.currency,
                    );
                }
                Ok(())
            }
        }
    }

    /// Remembers that a trusted success was observed, so a later contradicting failure freezes the
    /// attempt instead of failing it.
    async fn seal_trusted_success(
        &self,
        attempt: &Attempt,
        strict: bool,
    ) -> Result<(), EngineError> {
        let mut context = self.read_context(attempt).await?;
        context.insert(TRUSTED_SUCCESS_OBSERVED.to_owned(), Value::Bool(true));
        let Some(vault) = &self.vault else {
            return Ok(());
        };
        let sealed = match vault.seal(
            &serde_json::to_string(&context).unwrap_or_else(|_| "{}".to_owned()),
            "attempt-context",
        ) {
            Ok(sealed) => sealed,
            Err(error) => {
                return if strict {
                    Err(EngineError::with_code(500, "CONTEXT_SEAL_FAILED", error))
                } else {
                    Ok(())
                };
            }
        };
        let mut updated = attempt.clone();
        let written = self
            .store
            .update_attempt_in_place(
                &mut updated,
                AttemptPatch {
                    context_ciphertext: Some(sealed),
                    ..AttemptPatch::default()
                },
            )
            .await;
        if strict {
            written?;
        }
        Ok(())
    }

    async fn post_confirmation(
        &self,
        attempt: &Attempt,
    ) -> Result<Option<PostedEntry>, EngineError> {
        let Some(ledger) = &self.ledger else {
            return Ok(None);
        };
        // The template is built by `crate::finalize` so the port path and the transactional
        // `PgFinalizeTransaction` seam cannot drift.
        let posting = build_confirmation_posting(attempt)?;
        Ok(Some(ledger.post_confirmation(posting).await?))
    }

    // -----------------------------------------------------------------------------------------
    // trusted success
    // -----------------------------------------------------------------------------------------

    #[must_use]
    pub fn verify_trusted_success_facts(
        evidence: &Map<String, Value>,
        attempt: &Attempt,
    ) -> TrustedSuccessResult {
        verify_trusted_success_facts(evidence, attempt)
    }

    // -----------------------------------------------------------------------------------------
    // internal helpers
    // -----------------------------------------------------------------------------------------

    async fn get_attempt(&self, attempt_id: &str) -> Result<Attempt, EngineError> {
        self.store
            .load_attempt(attempt_id)
            .await?
            .ok_or_else(|| EngineError::attempt_not_found(attempt_id))
    }

    async fn on_state_conflict(
        &self,
        attempt_id: &str,
        result: Result<RailResult, EngineError>,
    ) -> Result<RailResult, EngineError> {
        match result {
            Err(error) if error.code == codes::ATTEMPT_STATE_CONFLICT => {
                let latest = self.get_attempt(attempt_id).await?;
                Ok(RailResult::persisted(latest))
            }
            other => other,
        }
    }

    async fn transition(
        &self,
        attempt: &mut Attempt,
        next: PaymentStatus,
        mut patch: AttemptPatch,
    ) -> Result<(), EngineError> {
        if attempt.status != next && !is_allowed(attempt.status, next) {
            return Err(EngineError::invalid_transition(
                attempt.status.as_str(),
                next.as_str(),
            ));
        }
        patch.status = Some(next);
        patch.expected_status = Some(attempt.status);
        let substatus = patch.substatus.clone();
        self.store.update_attempt_in_place(attempt, patch).await?;
        self.publish(attempt, substatus.as_deref());
        Ok(())
    }

    fn seal_execution_context(
        &self,
        attempt: &mut Attempt,
        execution: &mut PhaseExecution,
        mark_trusted_success: bool,
    ) -> Result<bool, EngineError> {
        let Some(mut state) = execution.state.take() else {
            return Ok(false);
        };
        if mark_trusted_success {
            state.insert(TRUSTED_SUCCESS_OBSERVED.to_owned(), Value::Bool(true));
        }
        let ciphertext = if let Some(vault) = &self.vault {
            let plaintext = serde_json::to_string(&state).map_err(|error| {
                EngineError::with_code(500, "CONTEXT_SEAL_FAILED", error.to_string())
            })?;
            Some(
                vault
                    .seal(&plaintext, "attempt-context")
                    .map_err(|error| EngineError::with_code(500, "CONTEXT_SEAL_FAILED", error))?,
            )
        } else {
            None
        };
        if let Some(ciphertext) = &ciphertext {
            attempt.context_ciphertext = Some(ciphertext.clone());
            attempt.context = Map::new();
            execution.context_ciphertext = Some(ciphertext.clone());
            Ok(mark_trusted_success)
        } else {
            attempt.context = state;
            Ok(false)
        }
    }

    fn mark_trusted_sealed(&self, attempt_id: &str) {
        const SEALED_TTL: StdDuration = StdDuration::from_secs(300);
        const MAX_ENTRIES: usize = 4_096;
        let now = Instant::now();
        let mut map = self
            .sealed_trusted_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if map.len() > 256 {
            map.retain(|_, inserted_at| now.saturating_duration_since(*inserted_at) < SEALED_TTL);
            if map.len() >= MAX_ENTRIES {
                map.clear();
            }
        }
        map.insert(attempt_id.to_owned(), now);
    }

    fn take_trusted_sealed(&self, attempt_id: &str) -> bool {
        self.sealed_trusted_attempts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(attempt_id)
            .is_some()
    }

    async fn persist_phase_outputs(
        &self,
        attempt: &mut Attempt,
        execution: &PhaseExecution,
    ) -> Result<(), EngineError> {
        if execution.step_count == 0 {
            return Ok(());
        }
        let patch = with_phase_outputs(AttemptPatch::default(), execution);
        if patch == AttemptPatch::default() {
            return Ok(());
        }
        self.store.update_attempt_in_place(attempt, patch).await?;
        Ok(())
    }

    fn publish(&self, attempt: &Attempt, substatus: Option<&str>) {
        if let Some(sink) = &self.transition_sink {
            sink.publish(AttemptTransitionEvent {
                attempt_id: attempt.id.clone(),
                status: attempt.status,
                substatus: substatus.map(str::to_owned),
                merchant_id: attempt.merchant_id.clone(),
            });
        }
    }

    async fn release_slot(&self, attempt: &Attempt, reason: &str) -> Result<(), EngineError> {
        if attempt.status.releases_slot() {
            self.slots.release(attempt, reason).await?;
        }
        Ok(())
    }

    async fn read_context(&self, attempt: &Attempt) -> Result<Map<String, Value>, EngineError> {
        if let Some(vault) = &self.vault {
            if let Some(ciphertext) = attempt
                .context_ciphertext
                .as_deref()
                .filter(|value| !value.is_empty())
            {
                let plaintext = vault
                    .open(ciphertext, "attempt-context")
                    .map_err(|error| EngineError::with_code(500, "CONTEXT_OPEN_FAILED", error))?;
                return Ok(serde_json::from_str::<Value>(&plaintext)
                    .ok()
                    .and_then(|value| value.as_object().cloned())
                    .unwrap_or_default());
            }
        }
        Ok(attempt.context.clone())
    }

    async fn persist_outputs(
        &self,
        attempt: &mut Attempt,
        state: &Map<String, Value>,
        public: &Map<String, Value>,
        settled_amount: Option<Decimal>,
        provider_reference: Option<&str>,
        network_reference: Option<&str>,
    ) -> Result<(), EngineError> {
        let ciphertext = if let Some(vault) = &self.vault {
            let plaintext = serde_json::to_string(state).map_err(|error| {
                EngineError::with_code(500, "CONTEXT_SEAL_FAILED", error.to_string())
            })?;
            Some(
                vault
                    .seal(&plaintext, "attempt-context")
                    .map_err(|error| EngineError::with_code(500, "CONTEXT_SEAL_FAILED", error))?,
            )
        } else {
            None
        };
        let patch = AttemptPatch {
            context_ciphertext: ciphertext.clone(),
            public_outputs: Some(public.clone()),
            provider_reference: provider_reference.map(str::to_owned),
            network_reference: network_reference.map(str::to_owned),
            settled_amount,
            ..AttemptPatch::default()
        };
        let updated = self.store.update_attempt(&attempt.id, patch).await?;
        *attempt = updated;
        if ciphertext.is_none() {
            attempt.context = state.clone();
        }
        attempt.public_outputs = public.clone();
        Ok(())
    }

    fn collect_logs(
        &self,
        attempt: &Attempt,
        phase: FlowPhase,
        index: usize,
        result: &StepExecutionResult,
        out: &mut Vec<crate::ports::StepLogRecord>,
    ) {
        for (log_index, log) in result.logs.iter().enumerate() {
            let response_text = match &log.response {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Null) | None => String::new(),
                Some(value) => serde_json::to_string(value).unwrap_or_default(),
            };
            out.push(crate::ports::StepLogRecord {
                attempt_id: attempt.id.clone(),
                gateway_version_id: attempt.gateway_version_id.clone(),
                phase,
                step_id: log.step_id.clone(),
                step_order: u32::try_from(index * 100 + log_index).unwrap_or(u32::MAX),
                redacted_request: log.request.clone().unwrap_or(Value::Null),
                redacted_response_text: response_text,
                http_status: log.http_status,
                duration_ms: log.duration_ms,
                outcome: log.outcome.clone(),
                created_at: self.clock.now(),
            });
        }
    }

    fn to_result(&self, attempt: &Attempt, execution: &PhaseExecution) -> RailResult {
        RailResult {
            attempt: attempt.clone(),
            status: execution.status,
            substatus: execution.substatus.clone(),
            canonical_error: execution.canonical_error.clone(),
            client_action: execution.client_action.clone(),
            settlement: None,
            outputs: execution.outputs.public.clone(),
            deferred_phase_patch: None,
        }
    }

    fn success_result(
        &self,
        attempt: Attempt,
        outputs: Map<String, Value>,
        finalized: SlotCommit,
    ) -> RailResult {
        match finalized.outcome {
            SlotOutcome::Held => RailResult {
                status: attempt.status,
                substatus: Some(AML_HOLD_SUBSTATUS.to_owned()),
                canonical_error: None,
                client_action: None,
                settlement: None,
                outputs,
                attempt,
                deferred_phase_patch: None,
            },
            SlotOutcome::Suspense => RailResult {
                status: PaymentStatus::Succeeded,
                substatus: Some(SUSPENSE_SETTLEMENT_SUBSTATUS.to_owned()),
                canonical_error: Some(codes::SLOT_ALREADY_SETTLED_SUSPENSE.to_owned()),
                client_action: None,
                settlement: Some(Settlement::Suspense),
                outputs,
                attempt,
                deferred_phase_patch: None,
            },
            SlotOutcome::Committed => RailResult {
                status: PaymentStatus::Succeeded,
                substatus: None,
                canonical_error: None,
                client_action: None,
                settlement: Some(Settlement::Normal),
                outputs,
                attempt,
                deferred_phase_patch: None,
            },
        }
    }

    fn open_case(
        &self,
        kind: &str,
        priority: CasePriority,
        attempt_id: &str,
        title: &str,
        detail: String,
        sla_hours: i64,
    ) {
        if let Some(sink) = &self.cases {
            sink.open(OperatorCaseInput {
                kind: kind.to_owned(),
                priority,
                attempt_id: attempt_id.to_owned(),
                title: title.to_owned(),
                detail,
                sla_due_at: self.clock.now() + Duration::hours(sla_hours),
            });
        }
    }
}

/// The phase execution accumulated over its steps.
struct PhaseExecution {
    status: PaymentStatus,
    substatus: Option<String>,
    canonical_error: Option<String>,
    response: Option<Value>,
    step_count: usize,
    outputs: StepOutputs,
    client_action: Option<Value>,
    context_ciphertext: Option<String>,
    merged_public_outputs: Option<Map<String, Value>>,
    state: Option<Map<String, Value>>,
}

fn with_phase_outputs(mut patch: AttemptPatch, execution: &PhaseExecution) -> AttemptPatch {
    if let Some(ciphertext) = &execution.context_ciphertext {
        patch.context_ciphertext = Some(ciphertext.clone());
    }
    if let Some(public) = &execution.merged_public_outputs {
        patch.public_outputs = Some(public.clone());
    }
    if let Some(amount) = execution.outputs.settled_amount {
        patch.settled_amount = Some(amount);
    }
    if let Some(reference) = &execution.outputs.provider_reference {
        patch.provider_reference = Some(reference.clone());
    }
    if let Some(reference) = &execution.outputs.network_reference {
        patch.network_reference = Some(reference.clone());
    }
    patch
}

fn is_otp_challenge_action(client_action: Option<&Value>) -> bool {
    let Some(action) = client_action else {
        return true;
    };
    let kind = action
        .get("type")
        .or_else(|| action.get("kind"))
        .and_then(Value::as_str);
    !matches!(
        kind,
        Some("REDIRECT_URL" | "EMBEDDED_URL" | "QR_CODE" | "PUSH_APPROVAL")
    )
}

fn merge_outputs(target: &mut StepOutputs, source: &StepOutputs) {
    for (key, value) in &source.state {
        target.state.insert(key.clone(), value.clone());
    }
    for (key, value) in &source.public {
        target.public.insert(key.clone(), value.clone());
    }
    if source.settled_amount.is_some() {
        target.settled_amount = source.settled_amount;
    }
    if source.provider_fee.is_some() {
        target.provider_fee = source.provider_fee;
    }
    if source.provider_reference.is_some() {
        target.provider_reference = source.provider_reference.clone();
    }
    if source.network_reference.is_some() {
        target.network_reference = source.network_reference.clone();
    }
}

fn execution_error_patch(execution: &PhaseExecution) -> AttemptPatch {
    AttemptPatch {
        substatus: execution.substatus.clone(),
        canonical_error: execution.canonical_error.clone(),
        ..AttemptPatch::default()
    }
}

/// The customer inputs a confirm may pass into `SUBMIT`: `otp` only.
#[must_use]
pub fn allow_listed_customer_input(evidence: &Map<String, Value>) -> Map<String, Value> {
    let mut result = Map::new();
    for key in CONFIRM_CUSTOMER_INPUT_ALLOWLIST {
        if let Some(value) = evidence.get(key) {
            result.insert(key.to_owned(), value.clone());
        }
    }
    result
}

/// `isRetryableOtp`.
#[must_use]
pub fn is_retryable_otp(error: Option<&str>) -> bool {
    error.is_some_and(|error| error.to_ascii_uppercase().contains("RETRYABLE_OTP"))
}

/// `phaseStatus`.
#[must_use]
pub fn phase_status(phase: FlowPhase, has_steps: bool) -> PaymentStatus {
    if !has_steps {
        return if phase == FlowPhase::Submit {
            PaymentStatus::Succeeded
        } else {
            PaymentStatus::AwaitingCustomer
        };
    }
    PaymentStatus::Succeeded
}

/// The context fields stored on the attempt (`AttemptGuardPipeline`).
#[must_use]
pub fn context_fields(state: &Map<String, Value>) -> Map<String, Value> {
    state
        .get(CONTEXT_FIELDS)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn object_field(state: &Map<String, Value>, key: &str) -> Map<String, Value> {
    state
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// `successStatus`.
#[must_use]
pub fn is_success_status(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(pg_domain_flow::is_success_status)
}

/// `verifyTrustedSuccessFacts`.
#[must_use]
pub fn verify_trusted_success_facts(
    evidence: &Map<String, Value>,
    attempt: &Attempt,
) -> TrustedSuccessResult {
    let status = evidence
        .get("status")
        .or_else(|| evidence.get("payment_status"))
        .or_else(|| evidence.get("result"))
        .is_some_and(is_success_status);
    let expected_reference = attempt.expected_reference();
    let evidence_reference = evidence
        .get("reference")
        .or_else(|| evidence.get("provider_reference"))
        .or_else(|| evidence.get("transaction_id"))
        .or_else(|| evidence.get("gateway_reference"));
    let reference = evidence_reference.is_some_and(|value| !stringify_value(value).is_empty())
        && expected_reference.is_none_or(|expected| {
            evidence_reference.is_some_and(|value| stringify_value(value) == expected)
        });
    let evidence_amount = evidence
        .get("amount")
        .or_else(|| evidence.get("settled_amount"))
        .or_else(|| evidence.get("total_charged_amount"));
    let amount = evidence_amount.is_some_and(|value| amount_within_tolerance(value, attempt));
    let currency = evidence.get("currency").is_some_and(|value| {
        let text = stringify_value(value);
        !text.is_empty() && text.eq_ignore_ascii_case(&attempt.currency)
    });
    let environment = evidence
        .get("environment")
        .or_else(|| evidence.get("env"))
        .is_some_and(|value| {
            let text = stringify_value(value);
            !text.is_empty() && text == attempt.env.as_str()
        });
    let facts = TrustedSuccessFacts {
        status,
        reference,
        amount,
        currency,
        environment,
    };
    TrustedSuccessResult {
        trusted: status && reference && amount && currency && environment,
        facts,
    }
}

fn amount_within_tolerance(value: &Value, attempt: &Attempt) -> bool {
    let charged = attempt.total_charged_amount;
    let Some(settled) = decimal_from_value(value) else {
        return false;
    };
    if settled == charged {
        return true;
    }
    let Some(tolerance) = attempt.mismatch_tolerance else {
        return false;
    };
    if tolerance <= Decimal::ZERO {
        return false;
    }
    (settled - charged).abs() <= tolerance
}

fn decimal_from_value(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(text) => text.trim().parse::<Decimal>().ok(),
        Value::Number(number) => number.to_string().parse::<Decimal>().ok(),
        _ => None,
    }
}

fn idempotent_commit(attempt: &Attempt) -> SlotCommit {
    crate::finalize::idempotent_commit(attempt)
}

fn write_canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_unstable();
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                if let Ok(encoded) = serde_json::to_string(*key) {
                    out.push_str(&encoded);
                }
                out.push(':');
                if let Some(child) = map.get(*key) {
                    write_canonical_json(child, out);
                }
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        other => {
            if let Ok(encoded) = serde_json::to_string(other) {
                out.push_str(&encoded);
            }
        }
    }
}

fn callback_dedupe_key(channel: &str, raw_request: &Value, attempt_id: &str) -> String {
    if let Some(map) = raw_request.as_object() {
        if let Some(explicit) = map.get("dedupeKey").or_else(|| map.get("dedupe_key")) {
            let value = stringify_value(explicit);
            if !value.trim().is_empty() {
                return format!("{channel}:{value}");
            }
        }
    }
    let mut canonical = String::new();
    write_canonical_json(raw_request, &mut canonical);
    let digest = pg_crypto::sha256_hex(canonical.as_bytes());
    format!("{channel}:{attempt_id}:{digest}")
}

/// `clientActionFrom`.
#[must_use]
pub fn client_action_from(result: &StepExecutionResult) -> Option<Value> {
    let public = Value::Object(result.output.public.clone());
    if let Some(Value::Object(action)) = public.get("clientAction") {
        if action.contains_key("type") && action.contains_key("payload") {
            return Some(Value::Object(action.clone()));
        }
    }
    let action_type = public
        .get("actionType")
        .or_else(|| public.get("type"))
        .and_then(Value::as_str)?;
    ClientAction::parse(action_type)?;
    let mut payload = result.output.public.clone();
    payload.remove("actionType");
    payload.remove("type");
    Some(serde_json::json!({
        "type": action_type,
        "payload": Value::Object(payload),
    }))
}

/// `canarySelected` is re-exported for callers that build [`RailCandidate`]s.
#[must_use]
pub fn route_in_canary(route_id: &str, canary_key: Option<&str>, percent: u8) -> bool {
    canary_selected(route_id, canary_key, percent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::str::FromStr;

    fn attempt() -> Attempt {
        let mut attempt = Attempt::new(
            "a1",
            "ORD-1",
            Decimal::from_str("100.0000").expect("decimal"),
            "LYD",
        );
        attempt.total_charged_amount = Decimal::from_str("100.0000").expect("decimal");
        attempt.env = crate::ports::Environment::Live;
        attempt
    }

    #[test]
    fn trusted_facts_require_all_five_facts() {
        let attempt = attempt();
        let mut evidence = Map::new();
        evidence.insert("status".to_owned(), json!("SUCCESS"));
        evidence.insert("reference".to_owned(), json!("ORD-1"));
        evidence.insert("amount".to_owned(), json!("100"));
        evidence.insert("currency".to_owned(), json!("LYD"));
        evidence.insert("environment".to_owned(), json!("LIVE"));
        let result = verify_trusted_success_facts(&evidence, &attempt);
        assert!(result.trusted);
        assert!(result.facts.amount);

        for key in ["status", "reference", "amount", "currency", "environment"] {
            let mut missing = evidence.clone();
            missing.remove(key);
            let result = verify_trusted_success_facts(&missing, &attempt);
            assert!(!result.trusted, "{key} must be required");
        }
        evidence.insert("status".to_owned(), json!("DECLINED"));
        assert!(!verify_trusted_success_facts(&evidence, &attempt).trusted);
    }

    #[test]
    fn amount_tolerance_is_exact_or_within_the_route_limit() {
        let mut attempt = attempt();
        let evidence = |amount: &str| {
            let mut map = Map::new();
            map.insert("amount".to_owned(), json!(amount));
            map
        };
        attempt.mismatch_tolerance = Some(Decimal::from_str("0.0500").expect("decimal"));
        assert!(amount_within_tolerance(&json!("100.0000"), &attempt));
        assert!(amount_within_tolerance(&json!("100.04"), &attempt));
        assert!(!amount_within_tolerance(&json!("100.06"), &attempt));
        attempt.mismatch_tolerance = None;
        assert!(!amount_within_tolerance(&json!("100.01"), &attempt));
        assert!(!amount_within_tolerance(&json!("abc"), &attempt));
        let _ = evidence;
    }

    #[test]
    fn confirm_input_allowlist_drops_everything_but_otp() {
        let mut evidence = Map::new();
        evidence.insert("otp".to_owned(), json!("123456"));
        evidence.insert("status".to_owned(), json!("SUCCESS"));
        evidence.insert("amount".to_owned(), json!("100"));
        let input = allow_listed_customer_input(&evidence);
        assert_eq!(input.len(), 1);
        assert_eq!(input.get("otp"), Some(&json!("123456")));
    }

    #[test]
    fn retryable_otp_detection_is_case_insensitive() {
        assert!(is_retryable_otp(Some("RETRYABLE_OTP")));
        assert!(is_retryable_otp(Some("gateway_retryable_otp")));
        assert!(!is_retryable_otp(Some("TERMINAL_DECLINE")));
        assert!(!is_retryable_otp(None));
    }

    #[test]
    fn phase_status_matches_the_engine_defaults() {
        assert_eq!(
            phase_status(FlowPhase::Submit, false),
            PaymentStatus::Succeeded
        );
        assert_eq!(
            phase_status(FlowPhase::Initiate, false),
            PaymentStatus::AwaitingCustomer
        );
        assert_eq!(
            phase_status(FlowPhase::Initiate, true),
            PaymentStatus::Succeeded
        );
    }

    #[test]
    fn dedupe_key_prefers_the_explicit_value() {
        assert_eq!(
            callback_dedupe_key("webhook", &json!({"dedupeKey": "x"}), "a1"),
            "webhook:x"
        );
        let processing = callback_dedupe_key("webhook", &json!({"status": "PROCESSING"}), "a1");
        let succeeded = callback_dedupe_key("webhook", &json!({"status": "SUCCEEDED"}), "a1");
        assert!(processing.starts_with("webhook:a1:"));
        assert!(succeeded.starts_with("webhook:a1:"));
        assert_ne!(processing, succeeded);
        assert_eq!(
            callback_dedupe_key("webhook", &json!({"a": 1, "b": 2}), "a1"),
            callback_dedupe_key("webhook", &json!({"b": 2, "a": 1}), "a1")
        );
    }

    #[test]
    fn client_action_is_built_from_action_type() {
        let mut output = StepOutputs::default();
        output
            .public
            .insert("actionType".to_owned(), json!("SHOW_OTP_FORM"));
        output.public.insert("phone".to_owned(), json!("09"));
        let result = StepExecutionResult {
            step_id: "s".to_owned(),
            status: CanonicalStepStatus::Succeeded,
            substatus: None,
            canonical_error: None,
            output,
            response: None,
            raw_text: None,
            branch: None,
            logs: Vec::new(),
        };
        let action = client_action_from(&result).expect("action");
        assert_eq!(action["type"], "SHOW_OTP_FORM");
        assert_eq!(action["payload"]["phone"], "09");
        assert!(action["payload"].get("actionType").is_none());
    }

    // ---- capture / cancel-at-gateway over the in-memory ports -------------------------------

    use std::sync::Mutex;

    use crate::ports::{
        EgressError, EgressPort, EgressRequest, EgressResponse, StepCursor, StepLogRecord,
        StoreError,
    };
    use crate::schema::{FlowPhase, HttpMethod, OutputStore, RetryPolicy, SideEffect, StepOutput};
    use chrono::Utc;

    struct TestStore {
        attempt: Mutex<Attempt>,
        refunded: Mutex<Decimal>,
    }

    impl TestStore {
        fn new(status: PaymentStatus) -> Arc<Self> {
            let mut attempt = attempt();
            attempt.status = status;
            Arc::new(Self {
                attempt: Mutex::new(attempt),
                refunded: Mutex::new(Decimal::ZERO),
            })
        }
    }

    #[async_trait::async_trait]
    impl FlowStore for TestStore {
        async fn load_attempt(&self, _attempt_id: &str) -> Result<Option<Attempt>, StoreError> {
            Ok(Some(self.attempt.lock().expect("store lock").clone()))
        }

        async fn refunded_amount(
            &self,
            _attempt_id: &str,
            _exclude_adjustment_id: Option<&str>,
        ) -> Result<Decimal, StoreError> {
            Ok(*self.refunded.lock().expect("store lock"))
        }

        async fn update_attempt(
            &self,
            _attempt_id: &str,
            patch: AttemptPatch,
        ) -> Result<Attempt, StoreError> {
            let mut attempt = self.attempt.lock().expect("store lock");
            if let Some(expected) = patch.expected_status {
                if attempt.status != expected {
                    return Err(StoreError::StateConflict {
                        expected: expected.as_str().to_owned(),
                        observed: attempt.status.as_str().to_owned(),
                    });
                }
            }
            patch.apply(&mut attempt, Utc::now());
            Ok(attempt.clone())
        }

        async fn claim_authorizing(
            &self,
            _attempt_id: &str,
            _idempotency_key_hash: Option<&str>,
        ) -> Result<bool, StoreError> {
            Ok(true)
        }

        async fn load_cursor(
            &self,
            _attempt_id: &str,
            _phase: FlowPhase,
        ) -> Result<Option<StepCursor>, StoreError> {
            Ok(None)
        }

        async fn save_cursor(&self, _cursor: &StepCursor) -> Result<(), StoreError> {
            Ok(())
        }

        async fn record_step(&self, _record: StepLogRecord) -> Result<(), StoreError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct TestSlots {
        commits: Mutex<usize>,
    }

    #[async_trait::async_trait]
    impl SlotStore for TestSlots {
        async fn reserve(
            &self,
            _attempt: &Attempt,
        ) -> Result<crate::ports::SlotReservation, StoreError> {
            Ok(crate::ports::SlotReservation {
                reservation_id: "reservation-1".to_owned(),
                link_id: None,
            })
        }

        async fn release(&self, _attempt: &Attempt, _reason: &str) -> Result<(), StoreError> {
            Ok(())
        }

        async fn commit(&self, _attempt: &Attempt) -> Result<SlotCommit, StoreError> {
            *self.commits.lock().expect("slots lock") += 1;
            Ok(SlotCommit::committed())
        }
    }

    struct TestFlow {
        capture: bool,
        cancel: bool,
        settlement: bool,
    }

    #[async_trait::async_trait]
    impl FlowProvider for TestFlow {
        async fn get_steps(
            &self,
            phase: FlowPhase,
            _attempt: &Attempt,
        ) -> Result<Vec<FlowStep>, EngineError> {
            let step = match phase {
                FlowPhase::Capture if self.capture => Some(
                    FlowStep::json("capture", HttpMethod::Post, "https://api.example/capture")
                        .side_effect(SideEffect::MovesMoney),
                ),
                FlowPhase::Cancel if self.cancel => Some(FlowStep::json(
                    "cancel",
                    HttpMethod::Post,
                    "https://api.example/cancel",
                )),
                FlowPhase::SettlementFetch if self.settlement => Some(FlowStep::json(
                    "statement",
                    HttpMethod::Get,
                    "https://api.example/settlement",
                )),
                _ => None,
            };
            Ok(step.into_iter().collect())
        }
    }

    #[derive(Default)]
    struct TestEgress {
        requests: Mutex<Vec<EgressRequest>>,
        response_override: Mutex<Option<Value>>,
    }

    #[async_trait::async_trait]
    impl EgressPort for TestEgress {
        async fn send(&self, request: EgressRequest) -> Result<EgressResponse, EgressError> {
            self.requests
                .lock()
                .expect("egress lock")
                .push(request.clone());
            let data = self
                .response_override
                .lock()
                .expect("egress lock")
                .clone()
                .unwrap_or_else(|| {
                    json!({
                        "status": "PAID",
                        "reference": "ORD-1",
                        "amount": "100.0000",
                        "currency": "LYD",
                        "environment": "LIVE"
                    })
                });
            Ok(EgressResponse {
                status: 200,
                headers: std::collections::BTreeMap::new(),
                raw_text: data.to_string(),
                data,
                url: request.url,
            })
        }
    }

    struct TestCredentials;

    impl CredentialResolver for TestCredentials {
        fn credentials(&self, _attempt: &Attempt) -> Map<String, Value> {
            Map::new()
        }
    }

    fn test_engine(
        store: Arc<TestStore>,
        slots: Arc<TestSlots>,
        flow: TestFlow,
        egress: Arc<TestEgress>,
    ) -> RailEngine {
        let executor = StepExecutor::new(
            egress,
            Arc::new(crate::clock::SystemClock),
            Arc::new(crate::clock::OsRng),
        )
        .with_options(crate::step::StepExecutorOptions {
            allowed_hosts: None,
            allow_any_host: true,
            ..crate::step::StepExecutorOptions::default()
        });
        RailEngine::new(RailEngineOptions {
            store,
            slots,
            flow: Arc::new(flow),
            executor: Arc::new(executor),
            clock: Arc::new(crate::clock::SystemClock),
            vault: None,
            ledger: None,
            credentials: Some(Arc::new(TestCredentials)),
            transition_sink: None,
            callback_verifier: None,
            callback_inbox: None,
            reconciliation: None,
            cases: None,
            reporting: None,
            pan_field_names: Vec::new(),
        })
    }

    #[tokio::test]
    async fn capture_rejects_mismatched_facts_and_non_capturable_states() {
        let store = TestStore::new(PaymentStatus::Authorizing);
        let slots = Arc::new(TestSlots::default());
        let egress = Arc::new(TestEgress::default());
        *egress.response_override.lock().expect("egress lock") = Some(json!({
            "status": "PAID",
            "reference": "ORD-1",
            "amount": "99.0000",
            "currency": "LYD",
            "environment": "LIVE"
        }));
        let engine = test_engine(
            store.clone(),
            slots.clone(),
            TestFlow {
                capture: true,
                cancel: false,
                settlement: false,
            },
            egress.clone(),
        );

        let result = engine.capture("a1").await.expect("capture");
        assert_eq!(result.status, PaymentStatus::Unknown);
        assert_eq!(
            result.canonical_error.as_deref(),
            Some(codes::TRUSTED_SUCCESS_FACTS_FAILED)
        );
        assert_eq!(*slots.commits.lock().expect("slots lock"), 0);

        let blocked = TestStore::new(PaymentStatus::Blocked);
        let blocked_egress = Arc::new(TestEgress::default());
        let blocked_engine = test_engine(
            blocked,
            Arc::new(TestSlots::default()),
            TestFlow {
                capture: true,
                cancel: false,
                settlement: false,
            },
            blocked_egress.clone(),
        );
        let err = blocked_engine.capture("a1").await.expect_err("blocked");
        assert_eq!(err.code, codes::ATTEMPT_TERMINAL);
        assert!(blocked_egress
            .requests
            .lock()
            .expect("egress lock")
            .is_empty());
    }

    #[tokio::test]
    async fn cancel_at_gateway_refuses_non_cancellable_before_calling_gateway() {
        let store = TestStore::new(PaymentStatus::Succeeded);
        let egress = Arc::new(TestEgress::default());
        let engine = test_engine(
            store,
            Arc::new(TestSlots::default()),
            TestFlow {
                capture: false,
                cancel: true,
                settlement: false,
            },
            egress.clone(),
        );

        let err = engine
            .cancel_at_gateway("a1")
            .await
            .expect_err("not cancellable");
        assert_eq!(err.code, codes::ATTEMPT_NOT_CANCELLABLE);
        assert!(egress.requests.lock().expect("egress lock").is_empty());
    }

    #[tokio::test]
    async fn refund_enforces_status_and_cumulative_cap_before_gateway() {
        struct RefundFlow;
        #[async_trait::async_trait]
        impl FlowProvider for RefundFlow {
            async fn get_steps(
                &self,
                phase: FlowPhase,
                _attempt: &Attempt,
            ) -> Result<Vec<FlowStep>, EngineError> {
                let step = match phase {
                    FlowPhase::Refund | FlowPhase::Void => Some(
                        FlowStep::json("refund", HttpMethod::Post, "https://api.example/refund")
                            .side_effect(SideEffect::MovesMoney),
                    ),
                    _ => None,
                };
                Ok(step.into_iter().collect())
            }
        }

        let failed_store = TestStore::new(PaymentStatus::Failed);
        let failed_egress = Arc::new(TestEgress::default());
        let make_engine = |store: Arc<TestStore>, egress: Arc<TestEgress>| {
            let executor = StepExecutor::new(
                egress,
                Arc::new(crate::clock::SystemClock),
                Arc::new(crate::clock::OsRng),
            )
            .with_options(crate::step::StepExecutorOptions {
                allowed_hosts: None,
                allow_any_host: true,
                ..crate::step::StepExecutorOptions::default()
            });
            RailEngine::new(RailEngineOptions {
                store,
                slots: Arc::new(TestSlots::default()),
                flow: Arc::new(RefundFlow),
                executor: Arc::new(executor),
                clock: Arc::new(crate::clock::SystemClock),
                vault: None,
                ledger: None,
                credentials: Some(Arc::new(TestCredentials)),
                transition_sink: None,
                callback_verifier: None,
                callback_inbox: None,
                reconciliation: None,
                cases: None,
                reporting: None,
                pan_field_names: Vec::new(),
            })
        };

        let failed_engine = make_engine(failed_store, failed_egress.clone());
        let err = failed_engine
            .refund("a1", Decimal::from(10), "adj-1")
            .await
            .expect_err("failed attempt");
        assert_eq!(err.code, codes::ATTEMPT_TERMINAL);
        assert!(failed_egress
            .requests
            .lock()
            .expect("egress lock")
            .is_empty());

        let settled_store = TestStore::new(PaymentStatus::PartiallyRefunded);
        settled_store
            .attempt
            .lock()
            .expect("store lock")
            .settled_amount = Some(Decimal::from(100));
        *settled_store.refunded.lock().expect("store lock") = Decimal::from(40);
        let settled_egress = Arc::new(TestEgress::default());
        let settled_engine = make_engine(settled_store, settled_egress.clone());

        let over = settled_engine
            .refund("a1", Decimal::from(61), "adj-2")
            .await
            .expect_err("cumulative over-refund");
        assert_eq!(over.code, codes::REFUND_AMOUNT_EXCEEDED);
        assert!(settled_egress
            .requests
            .lock()
            .expect("egress lock")
            .is_empty());

        let final_refund = settled_engine
            .refund("a1", Decimal::from(60), "adj-3")
            .await
            .expect("completing refund");
        assert_eq!(final_refund.status, PaymentStatus::Refunded);
    }

    #[tokio::test]
    async fn capture_runs_the_capture_phase_and_finalizes() {
        let store = TestStore::new(PaymentStatus::Authorizing);
        let slots = Arc::new(TestSlots::default());
        let egress = Arc::new(TestEgress::default());
        let engine = test_engine(
            store.clone(),
            slots.clone(),
            TestFlow {
                capture: true,
                cancel: false,
                settlement: false,
            },
            egress.clone(),
        );

        let result = engine.capture("a1").await.expect("capture");
        assert_eq!(result.status, PaymentStatus::Succeeded);
        assert_eq!(result.settlement, Some(Settlement::Normal));
        let requests = egress.requests.lock().expect("egress lock");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, HttpMethod::Post);
        assert_eq!(requests[0].url, "https://api.example/capture");
        assert_eq!(*slots.commits.lock().expect("slots lock"), 1);
        assert_eq!(
            store.attempt.lock().expect("store lock").status,
            PaymentStatus::Succeeded
        );
    }

    #[tokio::test]
    async fn cancel_at_gateway_runs_the_cancel_phase_before_the_local_cancel() {
        let store = TestStore::new(PaymentStatus::AwaitingCustomer);
        let slots = Arc::new(TestSlots::default());
        let egress = Arc::new(TestEgress::default());
        let engine = test_engine(
            store.clone(),
            slots,
            TestFlow {
                capture: false,
                cancel: true,
                settlement: false,
            },
            egress.clone(),
        );

        let result = engine.cancel_at_gateway("a1").await.expect("cancel");
        assert_eq!(result.status, PaymentStatus::Cancelled);
        assert!(result.released);
        let requests = egress.requests.lock().expect("egress lock");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url, "https://api.example/cancel");
        assert_eq!(
            store.attempt.lock().expect("store lock").status,
            PaymentStatus::Cancelled
        );
    }

    #[tokio::test]
    async fn cancel_at_gateway_falls_back_to_the_local_cancel_without_a_cancel_phase() {
        let store = TestStore::new(PaymentStatus::AwaitingCustomer);
        let slots = Arc::new(TestSlots::default());
        let egress = Arc::new(TestEgress::default());
        let engine = test_engine(
            store.clone(),
            slots,
            TestFlow {
                capture: false,
                cancel: false,
                settlement: false,
            },
            egress.clone(),
        );

        let result = engine.cancel_at_gateway("a1").await.expect("cancel");
        assert_eq!(result.status, PaymentStatus::Cancelled);
        assert!(egress.requests.lock().expect("egress lock").is_empty());
    }

    #[tokio::test]
    async fn settlement_fetch_runs_the_read_only_phase() {
        let store = TestStore::new(PaymentStatus::Succeeded);
        let slots = Arc::new(TestSlots::default());
        let egress = Arc::new(TestEgress::default());
        let engine = test_engine(
            store,
            slots,
            TestFlow {
                capture: false,
                cancel: false,
                settlement: true,
            },
            egress.clone(),
        );

        let outputs = engine
            .fetch_settlement("a1", &Map::new())
            .await
            .expect("settlement");
        assert!(outputs.is_empty());
        let requests = egress.requests.lock().expect("egress lock");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, HttpMethod::Get);
        assert_eq!(requests[0].url, "https://api.example/settlement");
    }

    #[derive(Default)]
    struct TestVault {
        seals: Mutex<Vec<String>>,
        opens: Mutex<usize>,
    }

    impl VaultPort for TestVault {
        fn seal(&self, plaintext: &str, _key_id: &str) -> Result<String, String> {
            self.seals
                .lock()
                .expect("seals lock")
                .push(plaintext.to_owned());
            Ok(format!("sealed:{plaintext}"))
        }

        fn open(&self, sealed: &str, _key_id: &str) -> Result<String, String> {
            *self.opens.lock().expect("opens lock") += 1;
            sealed
                .strip_prefix("sealed:")
                .map(str::to_owned)
                .ok_or_else(|| "invalid ciphertext".to_owned())
        }
    }

    struct SubmitFlow;

    #[async_trait::async_trait]
    impl FlowProvider for SubmitFlow {
        async fn get_steps(
            &self,
            phase: FlowPhase,
            _attempt: &Attempt,
        ) -> Result<Vec<FlowStep>, EngineError> {
            let step = match phase {
                FlowPhase::Submit => Some(
                    FlowStep::json("submit", HttpMethod::Post, "https://api.example/submit")
                        .side_effect(SideEffect::MovesMoney),
                ),
                _ => None,
            };
            Ok(step.into_iter().collect())
        }
    }

    struct SubmitEgress;

    #[async_trait::async_trait]
    impl EgressPort for SubmitEgress {
        async fn send(&self, request: EgressRequest) -> Result<EgressResponse, EgressError> {
            let payload = json!({
                "status": "SUCCESS",
                "reference": "ORD-1",
                "amount": "100",
                "currency": "LYD",
                "environment": "LIVE",
            });
            Ok(EgressResponse {
                status: 200,
                headers: std::collections::BTreeMap::new(),
                raw_text: payload.to_string(),
                data: payload,
                url: request.url,
            })
        }
    }

    #[tokio::test]
    async fn confirm_seals_trusted_success_once_and_skips_after_finalize_seal() {
        let store = TestStore::new(PaymentStatus::AwaitingCustomer);
        let slots = Arc::new(TestSlots::default());
        let vault = Arc::new(TestVault::default());
        let executor = StepExecutor::new(
            Arc::new(SubmitEgress),
            Arc::new(crate::clock::SystemClock),
            Arc::new(crate::clock::OsRng),
        )
        .with_options(crate::step::StepExecutorOptions {
            allowed_hosts: None,
            allow_any_host: true,
            ..crate::step::StepExecutorOptions::default()
        });
        let engine = RailEngine::new(RailEngineOptions {
            store: store.clone(),
            slots,
            flow: Arc::new(SubmitFlow),
            executor: Arc::new(executor),
            clock: Arc::new(crate::clock::SystemClock),
            vault: Some(vault.clone()),
            ledger: None,
            credentials: Some(Arc::new(TestCredentials)),
            transition_sink: None,
            callback_verifier: None,
            callback_inbox: None,
            reconciliation: None,
            cases: None,
            reporting: None,
            pan_field_names: Vec::new(),
        });

        let result = engine
            .confirm("a1", &Map::new(), ConfirmOptions::claimed(None))
            .await
            .expect("confirm");
        assert_eq!(result.status, PaymentStatus::Succeeded);
        assert_eq!(vault.seals.lock().expect("seals lock").len(), 1);
        assert_eq!(*vault.opens.lock().expect("opens lock"), 0);
        let sealed_payload: Value =
            serde_json::from_str(&vault.seals.lock().expect("seals lock")[0]).expect("json");
        assert_eq!(sealed_payload[TRUSTED_SUCCESS_OBSERVED], json!(true));
        let persisted = store.attempt.lock().expect("store lock").clone();
        assert!(persisted
            .context_ciphertext
            .as_deref()
            .is_some_and(|c| c.contains(TRUSTED_SUCCESS_OBSERVED)));
        assert!(!engine.take_trusted_sealed("a1"));
    }

    struct SubmitTimeoutFlow;

    #[async_trait::async_trait]
    impl FlowProvider for SubmitTimeoutFlow {
        async fn get_steps(
            &self,
            phase: FlowPhase,
            _attempt: &Attempt,
        ) -> Result<Vec<FlowStep>, EngineError> {
            let step = match phase {
                FlowPhase::Submit => Some(
                    FlowStep::json("submit", HttpMethod::Post, "https://api.example/submit")
                        .side_effect(SideEffect::MovesMoney)
                        .retry_policy(RetryPolicy::Never)
                        .outputs(vec![
                            StepOutput::new("status", Some("status"), OutputStore::State, true),
                            StepOutput::new(
                                "provider_reference",
                                Some("provider_reference"),
                                OutputStore::ProviderRef,
                                true,
                            ),
                        ]),
                ),
                _ => None,
            };
            Ok(step.into_iter().collect())
        }
    }

    #[derive(Default)]
    struct TimeoutSubmitEgress {
        requests: Mutex<usize>,
    }

    #[async_trait::async_trait]
    impl EgressPort for TimeoutSubmitEgress {
        async fn send(&self, request: EgressRequest) -> Result<EgressResponse, EgressError> {
            *self.requests.lock().expect("egress lock") += 1;
            let body =
                "{\"error\":\"gateway_timeout\",\"message\":\"Upstream switch did not respond\"}";
            Ok(EgressResponse {
                status: 504,
                headers: std::collections::BTreeMap::new(),
                raw_text: body.to_owned(),
                data: json!({
                    "error": "gateway_timeout",
                    "message": "Upstream switch did not respond"
                }),
                url: request.url,
            })
        }
    }

    struct PollRaceStore {
        attempt: Mutex<Attempt>,
        race_pending: Mutex<bool>,
        unknown_transition_attempts: Mutex<usize>,
    }

    impl PollRaceStore {
        fn new() -> Arc<Self> {
            let mut attempt = Attempt::new(
                "a1",
                "REF-1",
                Decimal::from_str("125.0000").expect("decimal"),
                "LYD",
            );
            attempt.status = PaymentStatus::AwaitingCustomer;
            Arc::new(Self {
                attempt: Mutex::new(attempt),
                race_pending: Mutex::new(true),
                unknown_transition_attempts: Mutex::new(0),
            })
        }
    }

    #[async_trait::async_trait]
    impl FlowStore for PollRaceStore {
        async fn load_attempt(&self, _attempt_id: &str) -> Result<Option<Attempt>, StoreError> {
            Ok(Some(self.attempt.lock().expect("store lock").clone()))
        }

        async fn update_attempt(
            &self,
            _attempt_id: &str,
            patch: AttemptPatch,
        ) -> Result<Attempt, StoreError> {
            let mut attempt = self.attempt.lock().expect("store lock");
            if patch.status == Some(PaymentStatus::Unknown) {
                *self.unknown_transition_attempts.lock().expect("count lock") += 1;
                let mut race_pending = self.race_pending.lock().expect("race lock");
                if *race_pending {
                    *race_pending = false;
                    attempt.status = PaymentStatus::Verifying;
                    attempt.canonical_error = None;
                    attempt.substatus = None;
                    return Err(StoreError::StateConflict {
                        expected: patch
                            .expected_status
                            .map(|status| status.as_str().to_owned())
                            .unwrap_or_default(),
                        observed: "VERIFYING".to_owned(),
                    });
                }
            }
            if let Some(expected) = patch.expected_status {
                if attempt.status != expected {
                    return Err(StoreError::StateConflict {
                        expected: expected.as_str().to_owned(),
                        observed: attempt.status.as_str().to_owned(),
                    });
                }
            }
            patch.apply(&mut attempt, Utc::now());
            Ok(attempt.clone())
        }

        async fn claim_authorizing(
            &self,
            _attempt_id: &str,
            _idempotency_key_hash: Option<&str>,
        ) -> Result<bool, StoreError> {
            Ok(true)
        }

        async fn load_cursor(
            &self,
            _attempt_id: &str,
            _phase: FlowPhase,
        ) -> Result<Option<StepCursor>, StoreError> {
            Ok(None)
        }

        async fn save_cursor(&self, _cursor: &StepCursor) -> Result<(), StoreError> {
            Ok(())
        }

        async fn record_step(&self, _record: StepLogRecord) -> Result<(), StoreError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying() {
        let store = PollRaceStore::new();
        let slots = Arc::new(TestSlots::default());
        let egress = Arc::new(TimeoutSubmitEgress::default());
        let executor = StepExecutor::new(
            egress.clone(),
            Arc::new(crate::clock::SystemClock),
            Arc::new(crate::clock::OsRng),
        )
        .with_options(crate::step::StepExecutorOptions {
            allowed_hosts: None,
            allow_any_host: true,
            ..crate::step::StepExecutorOptions::default()
        });
        let engine = RailEngine::new(RailEngineOptions {
            store: store.clone(),
            slots,
            flow: Arc::new(SubmitTimeoutFlow),
            executor: Arc::new(executor),
            clock: Arc::new(crate::clock::SystemClock),
            vault: None,
            ledger: None,
            credentials: Some(Arc::new(TestCredentials)),
            transition_sink: None,
            callback_verifier: None,
            callback_inbox: None,
            reconciliation: None,
            cases: None,
            reporting: None,
            pan_field_names: Vec::new(),
        });

        let result = engine
            .confirm("a1", &Map::new(), ConfirmOptions::default())
            .await
            .expect("confirm");
        assert_eq!(result.status, PaymentStatus::Unknown);
        assert_eq!(
            result.canonical_error.as_deref(),
            Some("MISSING_REQUIRED_OUTPUT: status, provider_reference")
        );
        let fresh = engine.get_attempt("a1").await.expect("fresh attempt");
        assert_eq!(fresh.status, PaymentStatus::Unknown);
        assert_eq!(
            fresh.canonical_error.as_deref(),
            Some("MISSING_REQUIRED_OUTPUT: status, provider_reference")
        );
        assert_eq!(
            *store
                .unknown_transition_attempts
                .lock()
                .expect("count lock"),
            2
        );
        assert!(!*store.race_pending.lock().expect("race lock"));
        assert_eq!(*egress.requests.lock().expect("egress lock"), 1);
    }
}
