//! Central payment lifecycle state-machine guard shared by rail endpoints, portal actions and
//! hosted pages. It prevents duplicate confirmation/capture, cancelling a paid payment, refunding
//! a released/cancelled payment, and reopening terminal rows.

#![forbid(unsafe_code)]

use crate::error::{ApiError, ApiResult};

/// The operation being attempted on an existing Fake Rails transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Initiate,
    Confirm,
    Cancel,
    Void,
    Capture,
    Refund,
    Reversal,
    Inquiry,
}

impl Operation {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initiate => "initiate",
            Self::Confirm => "confirm",
            Self::Cancel => "cancel",
            Self::Void => "void",
            Self::Capture => "capture",
            Self::Refund => "refund",
            Self::Reversal => "reversal",
            Self::Inquiry => "inquiry",
        }
    }
}

pub const INITIATED: &str = "INITIATED";
pub const AWAITING_ACTION: &str = "AWAITING_ACTION";
pub const AUTHORIZED: &str = "AUTHORIZED";
pub const PAID: &str = "PAID";
pub const SUCCEEDED: &str = "SUCCEEDED";
pub const CAPTURED: &str = "CAPTURED";
pub const PARTIALLY_REFUNDED: &str = "PARTIALLY_REFUNDED";
pub const REFUNDED: &str = "REFUNDED";
pub const FAILED: &str = "FAILED";
pub const CANCELLED: &str = "CANCELLED";
pub const VOIDED: &str = "VOIDED";
pub const EXPIRED: &str = "EXPIRED";
pub const DISPUTED: &str = "DISPUTED";
pub const CHARGEBACK_REVERSED: &str = "CHARGEBACK_REVERSED";

#[must_use]
pub fn is_open_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_uppercase().as_str(),
        INITIATED | AWAITING_ACTION | AUTHORIZED
    )
}

#[must_use]
pub fn is_refundable_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_uppercase().as_str(),
        PAID | SUCCEEDED | CAPTURED | PARTIALLY_REFUNDED
    )
}

/// A captured payment may be reversed, and an open dispute may be resolved by a reversal.
#[must_use]
pub fn is_reversible_status(status: &str) -> bool {
    let normalized = status.trim().to_ascii_uppercase();
    is_refundable_status(&normalized) || normalized == DISPUTED
}

#[must_use]
pub fn is_disputed_status(status: &str) -> bool {
    status.trim().eq_ignore_ascii_case(DISPUTED)
}

#[must_use]
pub fn is_captured_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_uppercase().as_str(),
        PAID | SUCCEEDED | CAPTURED | PARTIALLY_REFUNDED | REFUNDED
    )
}

/// Guard before any payment-state mutation. Unknown/terminal transitions return `409 INVALID_STATE`.
pub fn validate_operation(current: &str, operation: Operation) -> ApiResult<()> {
    let normalized = current.trim().to_ascii_uppercase();
    let allowed = match operation {
        Operation::Inquiry => true,
        Operation::Initiate => is_open_status(&normalized),
        Operation::Confirm | Operation::Capture => is_open_status(&normalized),
        Operation::Cancel | Operation::Void => is_open_status(&normalized),
        Operation::Refund => is_refundable_status(&normalized),
        Operation::Reversal => is_reversible_status(&normalized),
    };
    if allowed {
        Ok(())
    } else {
        Err(ApiError::new(
            409,
            "INVALID_STATE",
            format!(
                "Cannot {} a transaction in status {normalized}",
                operation.as_str()
            ),
        ))
    }
}

/// Next state after a successful full refund vs partial refund. The caller supplies the amount
/// left after the refund.
#[must_use]
pub fn refund_result_status(remaining_after: i64) -> &'static str {
    if remaining_after <= 0 {
        REFUNDED
    } else {
        PARTIALLY_REFUNDED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_operations_are_allowed_and_terminal_transitions_are_409() {
        for state in ["INITIATED", "AWAITING_ACTION", "AUTHORIZED", "authorized"] {
            assert!(validate_operation(state, Operation::Confirm).is_ok());
            assert!(validate_operation(state, Operation::Capture).is_ok());
            assert!(validate_operation(state, Operation::Cancel).is_ok());
            assert!(validate_operation(state, Operation::Void).is_ok());
            assert!(validate_operation(state, Operation::Inquiry).is_ok());
            assert!(validate_operation(state, Operation::Refund).is_err());
        }
    }

    #[test]
    fn double_confirm_cancel_after_paid_and_refund_after_release_are_rejected() {
        for operation in [
            Operation::Confirm,
            Operation::Capture,
            Operation::Cancel,
            Operation::Void,
        ] {
            for state in [
                "PAID",
                "SUCCEEDED",
                "REFUNDED",
                "CANCELLED",
                "FAILED",
                "VOIDED",
                "EXPIRED",
            ] {
                let error = validate_operation(state, operation).expect_err("terminal");
                assert_eq!(error.status, 409);
                assert_eq!(error.code, "INVALID_STATE");
            }
        }
        assert!(validate_operation("PAID", Operation::Refund).is_ok());
        assert!(validate_operation("PARTIALLY_REFUNDED", Operation::Refund).is_ok());
        for state in [
            "REFUNDED",
            "CANCELLED",
            "FAILED",
            "VOIDED",
            "EXPIRED",
            "INITIATED",
            "AWAITING_ACTION",
        ] {
            let error = validate_operation(state, Operation::Refund).expect_err("not refundable");
            assert_eq!(error.status, 409);
            assert_eq!(error.code, "INVALID_STATE");
        }
        // Inquiry remains readable in every state.
        assert!(validate_operation("CANCELLED", Operation::Inquiry).is_ok());
        assert!(validate_operation("PAID", Operation::Reversal).is_ok());
        assert!(validate_operation("DISPUTED", Operation::Reversal).is_ok());
        assert!(validate_operation("PARTIALLY_REFUNDED", Operation::Reversal).is_ok());
        assert!(validate_operation("CHARGEBACK_REVERSED", Operation::Reversal).is_err());
        assert!(validate_operation("DISPUTED", Operation::Refund).is_err());
    }

    #[test]
    fn refund_status_reflects_remaining_captured_amount() {
        assert_eq!(refund_result_status(0), "REFUNDED");
        assert_eq!(refund_result_status(500), "PARTIALLY_REFUNDED");
    }
}
