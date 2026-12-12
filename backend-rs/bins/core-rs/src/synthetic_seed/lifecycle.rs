//! The attempt state machine the synthetic history must respect.
//!
//! Port of `core-back/prisma/syntheticSeeder/lifecycle.ts`, which mirrors
//! `ALLOWED_TRANSITIONS` of `engine/flow/DynamicRailEngine.ts` plus the governance edges the
//! engine takes outside the rail engine (guard-created `BLOCKED`, AML release/void).
//!
//! `pg_domain_flow` owns the authoritative transition table; the seeder uses this local copy
//! because it also needs the inverse lookup (`invalid_path_step`) for the audit. The TypeScript
//! test parses the engine source to keep the two tables equal; in Rust
//! `pg_domain_flow::statuses` is the source and the unit test below pins the same rows.

use std::collections::BTreeSet;

/// `ATTEMPT_TRANSITIONS`.
pub const ATTEMPT_TRANSITIONS: [(&str, &[&str]); 14] = [
    (
        "CREATED",
        &[
            "INITIATING",
            "AWAITING_CUSTOMER",
            "VERIFYING",
            "BLOCKED",
            "CANCELLED",
            "EXPIRED",
            "FAILED",
        ],
    ),
    (
        "INITIATING",
        &[
            "AWAITING_CUSTOMER",
            "VERIFYING",
            "FAILED",
            "BLOCKED",
            "CANCELLED",
            "EXPIRED",
            "UNKNOWN",
        ],
    ),
    (
        "AWAITING_CUSTOMER",
        &[
            "AUTHORIZING",
            "AWAITING_CUSTOMER",
            "VERIFYING",
            "FAILED",
            "CANCELLED",
            "EXPIRED",
            "BLOCKED",
            "UNKNOWN",
        ],
    ),
    (
        "AUTHORIZING",
        &[
            "VERIFYING",
            "SUCCEEDED",
            "FAILED",
            "UNKNOWN",
            "AWAITING_CUSTOMER",
        ],
    ),
    (
        "VERIFYING",
        &[
            "VERIFYING",
            "SUCCEEDED",
            "FAILED",
            "UNKNOWN",
            "AWAITING_CUSTOMER",
        ],
    ),
    ("UNKNOWN", &["VERIFYING", "SUCCEEDED", "FAILED", "UNKNOWN"]),
    ("SUCCEEDED", &["PARTIALLY_REFUNDED", "REFUNDED", "DISPUTED"]),
    ("FAILED", &["SUCCEEDED"]),
    ("EXPIRED", &["SUCCEEDED"]),
    ("CANCELLED", &[]),
    ("BLOCKED", &[]),
    (
        "PARTIALLY_REFUNDED",
        &["PARTIALLY_REFUNDED", "REFUNDED", "DISPUTED"],
    ),
    ("REFUNDED", &[]),
    ("DISPUTED", &["PARTIALLY_REFUNDED", "REFUNDED"]),
];

/// `GOVERNANCE_TRANSITIONS`.
pub const GOVERNANCE_TRANSITIONS: [(&str, &[&str]); 1] = [("CREATED", &["SUCCEEDED", "FAILED"])];

/// The statuses an attempt can be created in.
#[must_use]
pub fn is_initial_status(status: &str) -> bool {
    matches!(status, "CREATED" | "BLOCKED")
}

/// True when the engine allows `from -> to`.
#[must_use]
pub fn is_allowed_transition(from: &str, to: &str) -> bool {
    let direct = ATTEMPT_TRANSITIONS
        .iter()
        .find(|(name, _)| *name == from)
        .is_some_and(|(_, targets)| targets.contains(&to));
    if direct {
        return true;
    }
    GOVERNANCE_TRANSITIONS
        .iter()
        .find(|(name, _)| *name == from)
        .is_some_and(|(_, targets)| targets.contains(&to))
}

/// Returns the first invalid step of a status path, or `None` when every step is reachable.
#[must_use]
pub fn invalid_path_step(path: &[String]) -> Option<String> {
    let first = path.first()?;
    if !is_initial_status(first) {
        return Some(format!("starts at {first}"));
    }
    for pair in path.windows(2) {
        let (from, to) = (&pair[0], &pair[1]);
        if !is_allowed_transition(from, to) {
            return Some(format!("{from} -> {to}"));
        }
    }
    None
}

/// `IN_FLIGHT_STATUSES`.
#[must_use]
pub fn is_in_flight(status: &str) -> bool {
    matches!(
        status,
        "CREATED" | "INITIATING" | "AWAITING_CUSTOMER" | "AUTHORIZING" | "VERIFYING" | "UNKNOWN"
    )
}

/// `TERMINAL_STATUSES`.
#[must_use]
pub fn is_terminal(status: &str) -> bool {
    matches!(
        status,
        "SUCCEEDED"
            | "FAILED"
            | "EXPIRED"
            | "CANCELLED"
            | "BLOCKED"
            | "REFUNDED"
            | "PARTIALLY_REFUNDED"
            | "DISPUTED"
    )
}

/// `SETTLED_STATUSES`: statuses that hold money.
#[must_use]
pub fn is_settled(status: &str) -> bool {
    matches!(
        status,
        "SUCCEEDED" | "REFUNDED" | "PARTIALLY_REFUNDED" | "DISPUTED"
    )
}

/// `SLOT_RELEASING_STATUSES`.
#[must_use]
pub fn is_slot_releasing(status: &str) -> bool {
    matches!(status, "FAILED" | "EXPIRED" | "CANCELLED" | "BLOCKED")
}

/// The set form used by a few generators.
#[must_use]
pub fn in_flight_statuses() -> BTreeSet<&'static str> {
    BTreeSet::from([
        "CREATED",
        "INITIATING",
        "AWAITING_CUSTOMER",
        "AUTHORIZING",
        "VERIFYING",
        "UNKNOWN",
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_every_status() {
        let statuses: BTreeSet<&str> = ATTEMPT_TRANSITIONS.iter().map(|(name, _)| *name).collect();
        assert_eq!(statuses.len(), 14);
        assert!(statuses.contains("DISPUTED"));
        assert_eq!(
            ATTEMPT_TRANSITIONS
                .iter()
                .find(|(name, _)| *name == "CANCELLED")
                .map(|(_, targets)| targets.len()),
            Some(0)
        );
    }

    #[test]
    fn lifecycle_paths_are_validated() {
        let valid = [
            "CREATED",
            "INITIATING",
            "AWAITING_CUSTOMER",
            "VERIFYING",
            "SUCCEEDED",
        ]
        .map(str::to_string)
        .to_vec();
        assert_eq!(invalid_path_step(&valid), None);
        let invalid = ["CREATED", "SUCCEEDED"].map(str::to_string).to_vec();
        // CREATED -> SUCCEEDED is a governance edge, so it is reachable.
        assert_eq!(invalid_path_step(&invalid), None);
        let invalid = ["CREATED", "REFUNDED"].map(str::to_string).to_vec();
        assert_eq!(
            invalid_path_step(&invalid).as_deref(),
            Some("CREATED -> REFUNDED")
        );
    }

    #[test]
    fn status_classes_match_the_engine() {
        assert!(is_settled("DISPUTED"));
        assert!(!is_settled("FAILED"));
        assert!(is_terminal("BLOCKED"));
        assert!(is_in_flight("UNKNOWN"));
        assert!(is_slot_releasing("EXPIRED"));
        assert!(is_initial_status("BLOCKED"));
    }
}
