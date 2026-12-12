//! Golden vectors for the attempt state machine (`flow-transitions.json`).
//!
//! Generated from `core-back/engine/flow/DynamicRailEngine.ts:295-314` (`ALLOWED_TRANSITIONS`,
//! `finalizeGuardFor`), the governance edges of `finalizeAmlAttempt`
//! (`core-back/engine/governance/GovernanceExecution.ts:1827-1915`) and the exported mirror
//! `core-back/prisma/syntheticSeeder/lifecycle.ts:15-44`.
//!
//! Every ordered pair is checked against `effective_status_transition`, and the state sets and
//! ordered target lists are checked against `PaymentStatus`/`ALLOWED_TRANSITIONS`/
//! `GOVERNANCE_TRANSITIONS`, so a change on either side fails with the offending pair named.

use std::collections::{BTreeMap, BTreeSet};

use pg_domain_flow::status::PaymentStatus;
use pg_domain_flow::transition::{
    effective_status_transition, finalize_guard, is_allowed, FinalizeGuard, Transition,
    ALLOWED_TRANSITIONS, GOVERNANCE_TRANSITIONS,
};
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/flow-transitions.json"
));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    statuses: Vec<String>,
    states: Vec<State>,
    governance_transitions: BTreeMap<String, Vec<String>>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    name: String,
    initial: bool,
    in_flight: bool,
    terminal: bool,
    settled: bool,
    slot_releasing: bool,
    finalize_guard: String,
    targets: Vec<String>,
    governance_targets: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    from: String,
    to: String,
    engine_allowed: bool,
    governance_allowed: bool,
    effective: String,
    error_code: Option<String>,
    finalize_guard: String,
    module: String,
}

fn parse_status(raw: &str, case: &str) -> PaymentStatus {
    PaymentStatus::parse(raw).unwrap_or_else(|| panic!("{case}: {raw:?} is not a PaymentStatus"))
}

fn guard_name(guard: FinalizeGuard) -> &'static str {
    match guard {
        FinalizeGuard::Allow => "ALLOW",
        FinalizeGuard::Idempotent => "IDEMPOTENT",
        FinalizeGuard::Refuse => "REFUSE",
    }
}

fn is_initial(status: PaymentStatus) -> bool {
    matches!(status, PaymentStatus::Created | PaymentStatus::Blocked)
}

fn target_names(targets: &[PaymentStatus]) -> Vec<String> {
    targets
        .iter()
        .map(|target| target.as_str().to_owned())
        .collect()
}

fn governance_targets(status: PaymentStatus) -> Vec<String> {
    GOVERNANCE_TRANSITIONS
        .iter()
        .find(|(entry, _)| *entry == status)
        .map(|(_, targets)| target_names(targets))
        .unwrap_or_default()
}

fn expected_module(
    from: PaymentStatus,
    to: PaymentStatus,
    engine_allowed: bool,
    governance_allowed: bool,
) -> &'static str {
    if from == to {
        "idempotent"
    } else if engine_allowed {
        "engine"
    } else if governance_allowed {
        "governance"
    } else if from.is_terminal() {
        "terminal-refused"
    } else {
        "invalid"
    }
}

#[test]
fn state_sets_and_ordered_targets_match_the_typescript_table() {
    let file: File = serde_json::from_str(VECTOR).expect("flow transitions vectors");
    assert_eq!(
        file.statuses,
        PaymentStatus::ALL
            .iter()
            .map(|status| status.as_str().to_owned())
            .collect::<Vec<_>>(),
        "the vector statuses must be the 14 PaymentStatus values in Prisma order"
    );
    assert_eq!(
        file.states.len(),
        PaymentStatus::ALL.len(),
        "every status needs exactly one states[] row"
    );
    assert_eq!(
        ALLOWED_TRANSITIONS.len(),
        PaymentStatus::ALL.len(),
        "ALLOWED_TRANSITIONS must cover every status"
    );

    for (index, expected) in file.states.iter().enumerate() {
        let status = PaymentStatus::ALL[index];
        let label = format!("states[{index}] ({})", expected.name);
        assert_eq!(expected.name, status.as_str(), "{label}: status order");
        assert_eq!(expected.initial, is_initial(status), "{label}: initial");
        assert_eq!(
            expected.in_flight,
            status.is_in_flight(),
            "{label}: inFlight"
        );
        assert_eq!(expected.terminal, status.is_terminal(), "{label}: terminal");
        assert_eq!(expected.settled, status.holds_money(), "{label}: settled");
        assert_eq!(
            expected.slot_releasing,
            status.releases_slot(),
            "{label}: slotReleasing"
        );
        assert_eq!(
            expected.finalize_guard,
            guard_name(finalize_guard(status)),
            "{label}: finalizeGuard"
        );
        let allowed = ALLOWED_TRANSITIONS
            .iter()
            .find(|(entry, _)| *entry == status)
            .map(|(_, targets)| *targets)
            .unwrap_or_else(|| panic!("{label}: no ALLOWED_TRANSITIONS row"));
        assert_eq!(
            expected.targets,
            target_names(allowed),
            "{label}: ordered ALLOWED_TRANSITIONS targets"
        );
        assert_eq!(
            expected.governance_targets,
            governance_targets(status),
            "{label}: ordered GOVERNANCE_TRANSITIONS targets"
        );
    }
}

#[test]
fn governance_edges_are_exactly_the_typescript_map() {
    let file: File = serde_json::from_str(VECTOR).expect("flow transitions vectors");
    let expected: BTreeMap<String, Vec<String>> = GOVERNANCE_TRANSITIONS
        .iter()
        .map(|(status, targets)| (status.as_str().to_owned(), target_names(targets)))
        .collect();
    assert_eq!(
        file.governance_transitions, expected,
        "GOVERNANCE_TRANSITIONS drifted from the TypeScript map"
    );
    let created: Vec<String> = vec!["SUCCEEDED".to_owned(), "FAILED".to_owned()];
    assert_eq!(
        expected.get("CREATED"),
        Some(&created),
        "the only governance edges are the held-attempt release and void"
    );
}

#[test]
fn every_ordered_pair_matches_the_transition_decision() {
    let file: File = serde_json::from_str(VECTOR).expect("flow transitions vectors");
    let status_count = PaymentStatus::ALL.len();
    assert_eq!(
        file.cases.len(),
        status_count * status_count,
        "the vector must contain every ordered (from, to) pair exactly once"
    );

    let mut seen: BTreeSet<(PaymentStatus, PaymentStatus)> = BTreeSet::new();
    for case in &file.cases {
        let from = parse_status(&case.from, &case.id);
        let to = parse_status(&case.to, &case.id);
        assert!(
            seen.insert((from, to)),
            "{}: duplicate pair {} -> {}",
            case.id,
            case.from,
            case.to
        );

        let engine_allowed = is_allowed(from, to);
        assert_eq!(
            case.engine_allowed, engine_allowed,
            "{}: engineAllowed for {} -> {} (ALLOWED_TRANSITIONS)",
            case.id, case.from, case.to
        );
        let governance_allowed = GOVERNANCE_TRANSITIONS
            .iter()
            .find(|(entry, _)| *entry == from)
            .is_some_and(|(_, targets)| (*targets).contains(&to));
        assert_eq!(
            case.governance_allowed, governance_allowed,
            "{}: governanceAllowed for {} -> {} (GOVERNANCE_TRANSITIONS)",
            case.id, case.from, case.to
        );

        let (effective, error_code) = match effective_status_transition(from, to) {
            Ok(Transition::Idempotent) => ("IDEMPOTENT", None),
            Ok(Transition::Allowed) => ("ALLOWED", None),
            Err(error) if error.code == "ATTEMPT_TERMINAL" => {
                ("ATTEMPT_TERMINAL", Some("ATTEMPT_TERMINAL"))
            }
            Err(error) if error.code == "INVALID_ATTEMPT_TRANSITION" => (
                "INVALID_ATTEMPT_TRANSITION",
                Some("INVALID_ATTEMPT_TRANSITION"),
            ),
            Err(error) => panic!(
                "{}: {} -> {} produced unexpected error {} {:?}",
                case.id, case.from, case.to, error.code, error.message
            ),
        };
        assert_eq!(
            case.effective, effective,
            "{}: effective decision for {} -> {}",
            case.id, case.from, case.to
        );
        assert_eq!(
            case.error_code.as_deref(),
            error_code,
            "{}: errorCode for {} -> {}",
            case.id,
            case.from,
            case.to
        );
        assert_eq!(
            case.finalize_guard,
            guard_name(finalize_guard(from)),
            "{}: finalizeGuard for {} -> {}",
            case.id,
            case.from,
            case.to
        );
        assert_eq!(
            case.module,
            expected_module(from, to, engine_allowed, governance_allowed),
            "{}: module for {} -> {}",
            case.id,
            case.from,
            case.to
        );
    }

    for from in PaymentStatus::ALL {
        for to in PaymentStatus::ALL {
            assert!(
                seen.contains(&(from, to)),
                "the vector is missing the pair {from} -> {to}"
            );
        }
    }
}
