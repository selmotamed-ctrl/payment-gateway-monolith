//! Attempt-creation guard pipeline (P5-T05).
//!
//! Port of `core-back/engine/guards/**` and the guard transaction of
//! `core-back/api/internal/checkout.ts` (`POST /pay/:linkKey/initiate`):
//!
//! | Module | TypeScript source |
//! | :--- | :--- |
//! | [`form`] | `checkout.ts:563-906` (`validateRailFields`, the customer extractors, masking, fingerprint) |
//! | [`screening`] | `ScreeningProvider.ts`, the pure helpers of `MerchantScreeningService.ts` |
//! | [`merchant_screening`] | `MerchantScreeningService.ts` (screening/match/case persistence, onboarding) |
//! | [`aml`] | `AmlRuleEngine.ts:1-453` (ordered rules, thresholds, actions, match records) |
//! | [`velocity`] | `AttemptGuardPipeline.ts:214-292,1163-1338` (scopes, window keys, exceeded predicate) |
//! | [`jsregex`] | the `RegExp` subset `rail_fields.regex` needs (shared with `pg-flow-engine`) |
//! | [`money`] | `engine/db/money.ts` (exact money helpers) |
//! | [`pipeline`] | `AttemptGuardPipeline.ts:351-1491` — the 22 stages, run on the caller's transaction (`GuardDecision`) |
//!
//! The crate owns SQL because the guard is one transaction: the link lock, the slot counter, the
//! attempt, the AML case, the hold substatus and the audit row commit (or roll back) together.
//! [`run_guard`] joins the connection the checkout initiate route already opened, so the caller
//! owns the begin/commit and the read-your-writes LSN. Pure rules live in the same module tree so
//! they can be unit-tested without a database.
//!
//! ## Safety rules encoded here
//!
//! - an unavailable screening is never a clean result (`screening.fail_closed`, default `true`);
//! - a confirmed sanctions match is a terminal `BLOCKED` attempt;
//! - the payer only ever sees a customer message code — the reason (AML rule, velocity rule, watch
//!   list) stays on the attempt's `substatus` and in the case/audit records;
//! - a held attempt gets `substatus = AML_HOLD` and no escrow before the gateway capture;
//! - money is [`rust_decimal::Decimal`] end to end, never a float.

// The guard refuses with the full TS `ApiError` shape (status/code/message/details); boxing the
// details would change the public error type the route adapters map, so the size lint is off.
#![allow(clippy::result_large_err)]
#![forbid(unsafe_code)]

pub mod aml;
pub mod error;
pub mod form;
pub mod jsregex;
pub mod merchant_screening;
pub mod money;
pub mod pipeline;
pub mod screening;
pub mod velocity;

pub use error::{GuardError, GuardResult};
pub use pipeline::{
    clear_config_caches, resolve_route_for_rail, resolve_route_for_rail_with, run_guard,
    run_guard_with, GuardAmounts, GuardContext, GuardCustomer, GuardCustomerFields, GuardDecision,
    GuardInput, GuardOutcome, PinnedRoute, RouteResolutionRequest, SelfPaymentPolicy,
    DEFAULT_SCREENING_FAIL_CLOSED, DEFAULT_SELF_PAYMENT_POLICY, SCREENING_FAIL_CLOSED_SETTING_KEY,
    SELF_PAYMENT_POLICY_SETTING_KEY, WATCHLIST_SETTING_KEY,
};
pub use screening::{
    CompiledWatchlist, InternalWatchlistProvider, MockScreeningProvider, ScreeningListType,
    ScreeningMatch, ScreeningProbe, ScreeningResult, ScreeningResultCode, ScreeningSubject,
    ScreeningSubjectType, ScreeningTrigger, WatchlistEntry,
};
