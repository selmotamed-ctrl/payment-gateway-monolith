//! Gateway subject handler: GATEWAY_VERSION go-live.
//!
//! Port of `core-back/engine/governance/GovernanceExecution.ts:1518-1647`
//! (`gatewayGoLiveEvidenceOf`, `assertGatewayVersionGoLive`, `activateGatewayVersionInTransaction`)
//! and the twelve gates of `core-back/engine/flow/GoLiveGateValidator.ts`.
//!
//! The gate decision and the state change commit in the checker's transaction: a version can only
//! become `LIVE` when its persisted evidence passes every gate, and the previous `LIVE` version of the
//! gateway is `SUPERSEDED` in the same write.
//!
//! The gate evaluation is duplicated from `bins/core-rs/src/routes/admin_writes/catalog.rs`
//! (`validate_go_live`), which owns the gateway route. The route crate is a binary and cannot be
//! depended on, so both copies must be kept equal until the validator moves to a shared crate. The
//! tests below pin the twelve gate ids and the failure reasons.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::common::{ExecutionInput, GovExecError, GovExecResult};
use crate::support::write_audit;

/// `MOCK_SCENARIOS` (`core-back/engine/mockGateway/MockGatewayServer.ts:13-52`): gate 2 requires
/// every one of them to have passed.
pub const MOCK_SCENARIOS: [&str; 15] = [
    "HAPPY_PATH",
    "WRONG_OTP_RETRY_SUCCESS",
    "EXPIRED_OTP",
    "INSUFFICIENT_FUNDS",
    "CUSTOMER_LIMIT_HIT",
    "CANCEL",
    "CONFIRM_5XX",
    "CONFIRM_TIMEOUT",
    "MALFORMED_RESPONSE",
    "DUPLICATE_WEBHOOK",
    "OUT_OF_ORDER_WEBHOOK",
    "LATE_WEBHOOK_AFTER_EXPIRY",
    "AMOUNT_MISMATCH",
    "THREE_DECIMAL_ROUNDING",
    "CROSS_ENVIRONMENT_WEBHOOK",
];

/// The twelve go-live gate ids, in order.
pub const GO_LIVE_GATE_IDS: [&str; 12] = [
    "MAKER_CHECKER_APPROVAL",
    "SANDBOX_SCENARIO_SUITE",
    "AMOUNT_PIPELINE_CONTRACT",
    "REFERENCE_FORMAT_CONTRACT",
    "CRYPTO_SIGNATURE_CONTRACT",
    "CHANNEL_VERIFICATION_STRENGTH",
    "ROLLBACK_VERSION",
    "ROUTE_LIMITS_AND_PREVIEWS",
    "EVIDENCE_LEVEL",
    "PCI_SCOPE_REVIEW",
    "CANARY_TRAFFIC_PLAN",
    "ALERTS_AND_RUNBOOKS",
];

/// One `scenarioResults` entry.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ScenarioResult {
    #[serde(default)]
    scenario: String,
    #[serde(default)]
    passed: bool,
}

/// One `channels` entry (`type` is the wire name).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ChannelEvidence {
    #[serde(rename = "type", default)]
    channel_type: String,
    #[serde(default)]
    verification_method: String,
    #[serde(default)]
    must_inquire: bool,
}

/// `GatewayGoLiveEvidenceRecord` as `gateway_version_evidence.evidence_json` stores it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct GoLiveEvidence {
    #[serde(default)]
    scenario_results: Vec<ScenarioResult>,
    #[serde(default)]
    amount_pipeline_contract_passed: bool,
    #[serde(default)]
    reference_format_contract_passed: bool,
    #[serde(default)]
    cryptographic_signature_contract_passed: bool,
    #[serde(default)]
    channels: Vec<ChannelEvidence>,
    #[serde(default)]
    rollback_version_id: Option<String>,
    #[serde(default)]
    route_limits_previewed: bool,
    #[serde(default)]
    commission_profile_previewed: bool,
    #[serde(default)]
    statement_parser_previewed: bool,
    #[serde(default)]
    evidence_level: String,
    #[serde(default)]
    internal_contract_suite_passed: bool,
    #[serde(default)]
    high_risk_executive_acceptance_signed: bool,
    #[serde(default)]
    pan_field_count: i64,
    #[serde(default)]
    pci_scope_review_passed: bool,
    #[serde(default)]
    canary_traffic_plan_configured: bool,
    #[serde(default)]
    route_alerts_configured: bool,
    #[serde(default)]
    runbooks_configured: bool,
}

/// One evaluated gate.
#[derive(Debug, Clone, Serialize)]
pub struct GateResult {
    pub id: String,
    pub number: u8,
    pub passed: bool,
    pub reasons: Vec<String>,
}

/// `GoLiveValidationResult`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateReport {
    pub passed: bool,
    pub gates: Vec<GateResult>,
    pub failed_gate_ids: Vec<String>,
}

fn gate(number: u8, id: &str, reasons: Vec<String>) -> GateResult {
    GateResult {
        id: id.to_owned(),
        number,
        passed: reasons.is_empty(),
        reasons,
    }
}

/// `GoLiveGateValidator.validate`: the same twelve gates, in the same order.
#[must_use]
pub fn validate_go_live(
    evidence: &Value,
    maker_user_id: &str,
    checker_user_id: &str,
    version_rollback: Option<Uuid>,
) -> GateReport {
    let evidence: GoLiveEvidence = serde_json::from_value(evidence.clone()).unwrap_or_default();
    let mut gates = Vec::with_capacity(12);

    // 1. MAKER_CHECKER_APPROVAL
    let mut reasons = Vec::new();
    if maker_user_id.is_empty() || checker_user_id.is_empty() {
        reasons.push("Maker and checker are required".to_owned());
    }
    if maker_user_id == checker_user_id {
        reasons.push("Checker must differ from maker".to_owned());
    }
    if checker_user_id == crate::common::SYSTEM_AUTOMATION_ID {
        reasons.push("SYSTEM_AUTOMATION cannot be a checker".to_owned());
    }
    gates.push(gate(1, GO_LIVE_GATE_IDS[0], reasons));

    // 2. SANDBOX_SCENARIO_SUITE
    let passed_scenarios: std::collections::BTreeSet<&str> = evidence
        .scenario_results
        .iter()
        .filter(|result| result.passed)
        .map(|result| result.scenario.as_str())
        .collect();
    let reasons: Vec<String> = MOCK_SCENARIOS
        .iter()
        .filter(|scenario| !passed_scenarios.contains(**scenario))
        .map(|scenario| format!("Scenario '{scenario}' has not passed"))
        .collect();
    gates.push(gate(2, GO_LIVE_GATE_IDS[1], reasons));

    // 3-5. The three contract flags.
    gates.push(gate(
        3,
        GO_LIVE_GATE_IDS[2],
        if evidence.amount_pipeline_contract_passed {
            Vec::new()
        } else {
            vec!["Amount pipeline contract test is not green".to_owned()]
        },
    ));
    gates.push(gate(
        4,
        GO_LIVE_GATE_IDS[3],
        if evidence.reference_format_contract_passed {
            Vec::new()
        } else {
            vec!["Reference format contract test is not green".to_owned()]
        },
    ));
    gates.push(gate(
        5,
        GO_LIVE_GATE_IDS[4],
        if evidence.cryptographic_signature_contract_passed {
            Vec::new()
        } else {
            vec!["Cryptographic signature contract test is not green".to_owned()]
        },
    ));

    // 6. CHANNEL_VERIFICATION_STRENGTH
    let mut reasons: Vec<String> = evidence
        .channels
        .iter()
        .filter(|channel| {
            ["SHARED_TOKEN", "IP_ONLY"].contains(&channel.verification_method.as_str())
                && !channel.must_inquire
        })
        .map(|channel| format!("Channel '{}' must require inquiry", channel.channel_type))
        .collect();
    if evidence.channels.is_empty() {
        reasons.push("At least one confirmation channel is required".to_owned());
    }
    gates.push(gate(6, GO_LIVE_GATE_IDS[5], reasons));

    // 7. ROLLBACK_VERSION
    //
    // `gatewayGoLiveEvidenceOf` substitutes `record.rollbackVersionId ?? version.rollbackVersionId`
    // before the gate runs, and the gate then tests truthiness: an empty string in the record is a
    // failure even when the version row names a rollback.
    let rollback = match evidence.rollback_version_id.as_deref() {
        Some(value) => Some(value.to_owned()),
        None => version_rollback.map(|id| id.to_string()),
    };
    gates.push(gate(
        7,
        GO_LIVE_GATE_IDS[6],
        if rollback.as_deref().is_some_and(|value| !value.is_empty()) {
            Vec::new()
        } else {
            vec!["Named rollback version is not configured".to_owned()]
        },
    ));

    // 8. ROUTE_LIMITS_AND_PREVIEWS
    let mut reasons = Vec::new();
    if !evidence.route_limits_previewed {
        reasons.push("Route limits have not been previewed".to_owned());
    }
    if !evidence.commission_profile_previewed {
        reasons.push("Commission profile has not been previewed".to_owned());
    }
    if !evidence.statement_parser_previewed {
        reasons.push("Statement parser has not been previewed".to_owned());
    }
    gates.push(gate(8, GO_LIVE_GATE_IDS[7], reasons));

    // 9. EVIDENCE_LEVEL
    let reasons = match evidence.evidence_level.as_str() {
        "VERIFIED" => Vec::new(),
        "INTERNAL" => {
            if evidence.internal_contract_suite_passed {
                Vec::new()
            } else {
                vec!["Internal rail contract suite is not green".to_owned()]
            }
        }
        "HIGH_RISK" => {
            if evidence.high_risk_executive_acceptance_signed {
                Vec::new()
            } else {
                vec!["High-risk executive acceptance is not signed".to_owned()]
            }
        }
        level => vec![format!(
            "Evidence level '{level}' is insufficient for go-live"
        )],
    };
    gates.push(gate(9, GO_LIVE_GATE_IDS[8], reasons));

    // 10. PCI_SCOPE_REVIEW
    gates.push(gate(
        10,
        GO_LIVE_GATE_IDS[9],
        if evidence.pan_field_count == 0 || evidence.pci_scope_review_passed {
            Vec::new()
        } else {
            vec!["PCI scope review is required for PAN fields".to_owned()]
        },
    ));

    // 11. CANARY_TRAFFIC_PLAN
    gates.push(gate(
        11,
        GO_LIVE_GATE_IDS[10],
        if evidence.canary_traffic_plan_configured {
            Vec::new()
        } else {
            vec!["Canary traffic plan is not configured".to_owned()]
        },
    ));

    // 12. ALERTS_AND_RUNBOOKS
    let mut reasons = Vec::new();
    if !evidence.route_alerts_configured {
        reasons.push("Route alerts are not configured".to_owned());
    }
    if !evidence.runbooks_configured {
        reasons.push("Operational runbooks are not wired".to_owned());
    }
    gates.push(gate(12, GO_LIVE_GATE_IDS[11], reasons));

    let failed_gate_ids: Vec<String> = gates
        .iter()
        .filter(|gate| !gate.passed)
        .map(|gate| gate.id.clone())
        .collect();
    GateReport {
        passed: failed_gate_ids.is_empty(),
        gates,
        failed_gate_ids,
    }
}

/// Dispatch one gateway subject.
pub async fn execute(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    subject_type: &str,
) -> Result<GovExecResult, GovExecError> {
    match subject_type {
        "GATEWAY_VERSION" => execute_gateway_version(connection, input).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )),
    }
}

async fn execute_gateway_version(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let version_id = Uuid::parse_str(&input.approval.subject_id).map_err(|_| {
        GovExecError::not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        )
    })?;
    let version = sqlx::query(
        "SELECT id, gateway_id, created_by, rollback_version_id
           FROM gateway_versions WHERE id = $1::uuid",
    )
    .bind(version_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(version) = version else {
        return Err(GovExecError::not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        ));
    };
    let gateway_id: Uuid = version.try_get("gateway_id")?;
    let created_by: Uuid = version.try_get("created_by")?;
    let rollback_version_id: Option<Uuid> = version.try_get("rollback_version_id")?;

    let evidence_row = sqlx::query(
        "SELECT evidence_json FROM gateway_version_evidence WHERE gateway_version_id = $1::uuid",
    )
    .bind(version_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(evidence_row) = evidence_row else {
        return Err(GovExecError::conflict(
            "GO_LIVE_EVIDENCE_MISSING",
            "The go-live evidence of the gateway version was never collected",
        )
        .with_details(json!({ "failedGateIds": ["SANDBOX_SCENARIO_SUITE"] })));
    };
    let evidence: Value = evidence_row.try_get("evidence_json")?;
    let report = validate_go_live(
        &evidence,
        &created_by.to_string(),
        input.checker_user_id,
        rollback_version_id,
    );
    if !report.passed {
        return Err(GovExecError::conflict(
            "GO_LIVE_GATES_FAILED",
            format!(
                "The gateway version does not pass the go-live gates: {}",
                report.failed_gate_ids.join(", ")
            ),
        )
        .with_details(json!({
            "failedGateIds": report.failed_gate_ids,
            "gates": report.gates,
        })));
    }

    // The previous live version of the gateway is superseded, then this one goes live.
    sqlx::query(
        "UPDATE gateway_versions SET state = 'SUPERSEDED', updated_at = $3
          WHERE gateway_id = $1::uuid AND state = 'LIVE' AND id <> $2::uuid",
    )
    .bind(gateway_id)
    .bind(version_id)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;
    sqlx::query("UPDATE gateway_versions SET state = 'LIVE', updated_at = $2 WHERE id = $1::uuid")
        .bind(version_id)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
    sqlx::query(
        "UPDATE gateways SET active_version_id = $2::uuid, status = 'LIVE', updated_at = $3
          WHERE id = $1::uuid",
    )
    .bind(gateway_id)
    .bind(version_id)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;

    write_audit(
        connection,
        input,
        "GATEWAY_VERSION_ACTIVATED",
        "GATEWAY_VERSION",
        &version_id.to_string(),
        json!({}),
        json!({ "state": "LIVE", "gatewayId": gateway_id.to_string() }),
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult::executed(version_id.to_string())
        .with_template("GATEWAY_VERSION_LIVE")
        .with_idempotent(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence() -> Value {
        let scenarios: Vec<Value> = MOCK_SCENARIOS
            .iter()
            .map(|scenario| json!({ "scenario": scenario, "passed": true }))
            .collect();
        json!({
            "scenarioResults": scenarios,
            "amountPipelineContractPassed": true,
            "referenceFormatContractPassed": true,
            "cryptographicSignatureContractPassed": true,
            "channels": [
                { "type": "WEBHOOK", "verificationMethod": "HMAC_BODY", "mustInquire": true }
            ],
            "rollbackVersionId": null,
            "routeLimitsPreviewed": true,
            "commissionProfilePreviewed": true,
            "statementParserPreviewed": true,
            "evidenceLevel": "VERIFIED",
            "internalContractSuitePassed": false,
            "highRiskExecutiveAcceptanceSigned": false,
            "panFieldCount": 0,
            "pciScopeReviewPassed": false,
            "canaryTrafficPlanConfigured": true,
            "routeAlertsConfigured": true,
            "runbooksConfigured": true,
        })
    }

    #[test]
    fn a_complete_evidence_set_passes_all_twelve_gates() {
        let report = validate_go_live(&evidence(), "maker", "checker", Some(Uuid::nil()));
        assert!(report.passed, "{:?}", report.failed_gate_ids);
        assert_eq!(report.gates.len(), 12);
        let ids: Vec<&str> = report.gates.iter().map(|gate| gate.id.as_str()).collect();
        assert_eq!(ids, GO_LIVE_GATE_IDS);
    }

    #[test]
    fn an_empty_evidence_object_fails_every_boolean_gate() {
        let report = validate_go_live(&json!({}), "maker", "checker", None);
        assert!(!report.passed);
        assert!(report
            .failed_gate_ids
            .contains(&"SANDBOX_SCENARIO_SUITE".to_owned()));
        assert!(report
            .failed_gate_ids
            .contains(&"ROLLBACK_VERSION".to_owned()));
        assert!(!report
            .failed_gate_ids
            .contains(&"MAKER_CHECKER_APPROVAL".to_owned()));
    }

    #[test]
    fn gate_one_refuses_the_same_user_and_system_automation() {
        let same = validate_go_live(&evidence(), "maker", "maker", Some(Uuid::nil()));
        assert!(same
            .failed_gate_ids
            .contains(&"MAKER_CHECKER_APPROVAL".to_owned()));
        let automation = validate_go_live(
            &evidence(),
            "maker",
            crate::common::SYSTEM_AUTOMATION_ID,
            Some(Uuid::nil()),
        );
        assert!(automation
            .failed_gate_ids
            .contains(&"MAKER_CHECKER_APPROVAL".to_owned()));
    }

    #[test]
    fn the_evidence_rollback_wins_over_the_version_column() {
        let mut record = evidence();
        // `record.rollbackVersionId ?? version.rollbackVersionId`: an absent value falls back,
        // an empty string does not (the gate then fails on truthiness).
        record["rollbackVersionId"] = Value::Null;
        assert!(validate_go_live(&record, "maker", "checker", Some(Uuid::nil())).passed);
        assert!(!validate_go_live(&record, "maker", "checker", None).passed);
        record["rollbackVersionId"] = json!("");
        assert!(!validate_go_live(&record, "maker", "checker", Some(Uuid::nil())).passed);
        record["rollbackVersionId"] = json!("11111111-1111-4111-8111-111111111111");
        assert!(validate_go_live(&record, "maker", "checker", None).passed);
    }

    #[test]
    fn weak_channels_and_a_partial_evidence_level_fail_their_gates() {
        let mut record = evidence();
        record["channels"] = json!([
            { "type": "SMS", "verificationMethod": "SHARED_TOKEN", "mustInquire": false }
        ]);
        assert!(
            validate_go_live(&record, "maker", "checker", Some(Uuid::nil()))
                .failed_gate_ids
                .contains(&"CHANNEL_VERIFICATION_STRENGTH".to_owned())
        );

        record = evidence();
        record["channels"] = json!([]);
        assert!(
            validate_go_live(&record, "maker", "checker", Some(Uuid::nil()))
                .failed_gate_ids
                .contains(&"CHANNEL_VERIFICATION_STRENGTH".to_owned())
        );

        record = evidence();
        record["evidenceLevel"] = json!("PARTIAL");
        assert!(
            validate_go_live(&record, "maker", "checker", Some(Uuid::nil()))
                .failed_gate_ids
                .contains(&"EVIDENCE_LEVEL".to_owned())
        );

        record["evidenceLevel"] = json!("INTERNAL");
        record["internalContractSuitePassed"] = json!(true);
        assert!(validate_go_live(&record, "maker", "checker", Some(Uuid::nil())).passed);

        record["evidenceLevel"] = json!("HIGH_RISK");
        record["highRiskExecutiveAcceptanceSigned"] = json!(true);
        assert!(validate_go_live(&record, "maker", "checker", Some(Uuid::nil())).passed);
    }

    #[test]
    fn a_pan_field_requires_the_pci_review() {
        let mut record = evidence();
        record["panFieldCount"] = json!(2);
        let report = validate_go_live(&record, "maker", "checker", Some(Uuid::nil()));
        assert!(report
            .failed_gate_ids
            .contains(&"PCI_SCOPE_REVIEW".to_owned()));
        record["pciScopeReviewPassed"] = json!(true);
        assert!(validate_go_live(&record, "maker", "checker", Some(Uuid::nil())).passed);
    }
}
