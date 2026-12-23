//! Typed errors of the guard pipeline.
//!
//! Port of the `ApiError` refusals thrown by `core-back/engine/guards/AttemptGuardPipeline.ts`,
//! `ScreeningProvider.ts`, `MerchantScreeningService.ts` and `validateRailFields`
//! (`core-back/api/internal/checkout.ts:613-759`), plus the SQLSTATE translation of
//! `core-back/prisma` error codes (chapter 2 §18: `23505` = `P2002`, `23514` = a CHECK violation).
//!
//! The HTTP adapter maps [`GuardError::status`] and [`GuardError::code`] to the TS error envelope;
//! `message` is the customer-safe text the route may return and `details` is the `details` object of
//! the envelope (`{field, reason}` for a rail-field violation).

#![forbid(unsafe_code)]

use thiserror::Error;

/// A guard-stage refusal or infrastructure failure.
#[derive(Debug, Clone, Error)]
#[error("{message}")]
pub struct GuardError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub details: Option<serde_json::Value>,
    /// PostgreSQL SQLSTATE when the error came from the database (the checkout route uses
    /// `23505` to serve the idempotent replay of the concurrent winner).
    pub sqlstate: Option<String>,
}

impl GuardError {
    #[must_use]
    pub fn new(status: u16, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            details: None,
            sqlstate: None,
        }
    }

    /// True when the database refused a duplicate `(link, idempotency_key)` attempt.
    #[must_use]
    pub fn is_unique_violation(&self) -> bool {
        self.sqlstate.as_deref() == Some("23505")
    }

    #[must_use]
    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    /// `404 PAYMENT_LINK_NOT_FOUND` (`AttemptGuardPipeline.ts:395`).
    #[must_use]
    pub fn payment_link_not_found() -> Self {
        Self::new(404, "PAYMENT_LINK_NOT_FOUND", "Payment link not found")
    }

    /// `409 PAYMENT_LINK_NOT_AVAILABLE` (`:398`).
    #[must_use]
    pub fn payment_link_not_available() -> Self {
        Self::new(
            409,
            "PAYMENT_LINK_NOT_AVAILABLE",
            "Payment link is not available",
        )
    }

    /// `409 PAYMENT_LINK_EXPIRED` (`:401`).
    #[must_use]
    pub fn payment_link_expired() -> Self {
        Self::new(409, "PAYMENT_LINK_EXPIRED", "Payment link has expired")
    }

    /// `404 MERCHANT_NOT_FOUND` (`:416`).
    #[must_use]
    pub fn merchant_not_found() -> Self {
        Self::new(404, "MERCHANT_NOT_FOUND", "Payment link merchant not found")
    }

    /// `404 RAIL_NOT_FOUND` (`:906`).
    #[must_use]
    pub fn rail_not_found() -> Self {
        Self::new(404, "RAIL_NOT_FOUND", "Payment rail not found")
    }

    /// `409 NO_ELIGIBLE_ROUTE` (`:943`).
    #[must_use]
    pub fn no_eligible_route() -> Self {
        Self::new(
            409,
            "NO_ELIGIBLE_ROUTE",
            "No verified route is available for this rail",
        )
    }

    /// `409 APPLICATION_NOT_ACTIVE` (`commerceStatus.ts:50`).
    #[must_use]
    pub fn application_not_active(status: Option<&str>) -> Self {
        Self::new(
            409,
            "APPLICATION_NOT_ACTIVE",
            "The application is not active and can not accept payments",
        )
        .with_details(serde_json::json!({ "applicationStatus": status }))
    }

    /// `409 WALLET_NOT_ACTIVE` (`commerceStatus.ts:58`).
    #[must_use]
    pub fn wallet_not_active(status: Option<&str>) -> Self {
        Self::new(
            409,
            "WALLET_NOT_ACTIVE",
            "The settlement wallet is not active and can not accept payments",
        )
        .with_details(serde_json::json!({ "walletStatus": status }))
    }

    /// `409 MERCHANT_NOT_ACTIVE` (`commerceStatus.ts:42`), used by the posture stage.
    #[must_use]
    pub fn merchant_not_active(status: Option<&str>) -> Self {
        Self::new(
            409,
            "MERCHANT_NOT_ACTIVE",
            "The merchant is not active and can not take payments",
        )
        .with_details(serde_json::json!({ "merchantStatus": status }))
    }

    /// `400 RAIL_FIELD_INVALID` with the `{field, reason}` details (`checkout.ts:613`).
    #[must_use]
    pub fn rail_field_invalid(field: &str, reason: &str, message: impl Into<String>) -> Self {
        Self::new(400, "RAIL_FIELD_INVALID", message)
            .with_details(serde_json::json!({ "field": field, "reason": reason }))
    }

    /// `500 RAIL_FIELD_CONFIGURATION_INVALID` (`checkout.ts:718`): the configured pattern does not
    /// compile, so the field cannot be validated. Never silently accepted.
    #[must_use]
    pub fn rail_field_configuration_invalid(field: &str) -> Self {
        Self::new(
            500,
            "RAIL_FIELD_CONFIGURATION_INVALID",
            format!("The validation rule of the field '{field}' is invalid"),
        )
    }

    /// `409 ATTEMPT_GROUP_ALREADY_SUCCEEDED` (historical compatibility note): the group's single success is taken.
    #[must_use]
    pub fn attempt_group_already_succeeded() -> Self {
        Self::new(
            409,
            "ATTEMPT_GROUP_ALREADY_SUCCEEDED",
            "The customer has already completed a successful payment on this link",
        )
    }

    /// `400 INVALID_AMOUNT` of the TS money parser (`money.ts:13-14`).
    #[must_use]
    pub fn invalid_amount(raw: &str) -> Self {
        Self::new(
            400,
            "INVALID_AMOUNT",
            format!("Invalid monetary amount: {raw}"),
        )
        .with_details(serde_json::json!({ "value": raw }))
    }

    /// The `(link, idempotency_key)` replay of a concurrent request.
    ///
    /// The TS guard returns an `ALLOW` decision carrying the existing attempt (`:359-391`); this
    /// crate joins the caller's transaction instead, so it answers a server-side error and the
    /// caller serves the existing attempt from its own replay lookup (the checkout route does
    /// exactly that for the `P2002` race as well). The observable HTTP answer is the same `201`
    /// replay body.
    #[must_use]
    pub fn idempotent_replay() -> Self {
        Self::new(
            500,
            "IDEMPOTENT_REPLAY",
            "The payment attempt already exists for this idempotency key",
        )
    }
}

impl From<sqlx::Error> for GuardError {
    fn from(error: sqlx::Error) -> Self {
        let sqlstate = sqlstate_of(&error);
        let constraint = constraint_of(&error);
        // A violated `attempt_groups_single_success` CHECK is the "this customer already paid"
        // refusal (historical compatibility note); every other SQLSTATE surfaces as the generic server error, exactly as
        // the TS generic handler does for an unmapped Prisma error.
        let attempt_group_conflict = sqlstate.as_deref() == Some("23514")
            && constraint
                .as_deref()
                .is_some_and(|name| name.contains("attempt_groups"));
        if attempt_group_conflict {
            return Self::attempt_group_already_succeeded();
        }
        tracing::error!(
            sqlstate = ?sqlstate,
            constraint = ?constraint,
            error = %error,
            "guard database error"
        );
        let mut mapped = Self::new(500, "SERVER_ERROR", "Internal server error");
        mapped.sqlstate = sqlstate;
        mapped
    }
}

/// The SQLSTATE of a `sqlx::Error`, when it is a database error.
#[must_use]
pub fn sqlstate_of(error: &sqlx::Error) -> Option<String> {
    match error {
        sqlx::Error::Database(database) => database.code().map(|code| code.to_string()),
        _ => None,
    }
}

fn constraint_of(error: &sqlx::Error) -> Option<String> {
    match error {
        sqlx::Error::Database(database) => database.constraint().map(str::to_owned),
        _ => None,
    }
}

/// `ApiError`-shaped alias used by the route adapters.
pub type GuardResult<T> = Result<T, GuardError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_keep_the_ts_status_and_code() {
        assert_eq!(GuardError::payment_link_not_found().status, 404);
        assert_eq!(
            GuardError::payment_link_not_available().code,
            "PAYMENT_LINK_NOT_AVAILABLE"
        );
        assert_eq!(GuardError::payment_link_expired().status, 409);
        assert_eq!(GuardError::merchant_not_found().status, 404);
        assert_eq!(GuardError::no_eligible_route().status, 409);
        assert_eq!(
            GuardError::application_not_active(Some("SUSPENDED"))
                .details
                .expect("details")["applicationStatus"],
            "SUSPENDED"
        );
    }

    #[test]
    fn rail_field_error_carries_field_and_reason() {
        let error =
            GuardError::rail_field_invalid("phone", "REQUIRED", "The field 'phone' is required");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "RAIL_FIELD_INVALID");
        let details = error.details.expect("details");
        assert_eq!(details["field"], "phone");
        assert_eq!(details["reason"], "REQUIRED");
    }

    #[test]
    fn amount_and_replay_errors_keep_the_ts_shape() {
        let amount = GuardError::invalid_amount("1e5");
        assert_eq!(amount.status, 400);
        assert_eq!(amount.code, "INVALID_AMOUNT");
        assert_eq!(amount.details.expect("details")["value"], "1e5");
        let replay = GuardError::idempotent_replay();
        assert!(replay.status >= 500);
        assert_eq!(replay.code, "IDEMPOTENT_REPLAY");
        assert_eq!(
            GuardError::attempt_group_already_succeeded().code,
            "ATTEMPT_GROUP_ALREADY_SUCCEEDED"
        );
    }
}
