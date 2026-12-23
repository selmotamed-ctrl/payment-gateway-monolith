//! Dispatcher, checker roles and shared helpers for executable governance.
//!
//! Port of `core-back/engine/governance/GovernanceExecution.ts:4154-4630` (the dispatcher and the
//! domain checker table) plus the small helpers every subject handler shares.
//!
//! One call executes one approved subject inside the checker's transaction. The route layer owns
//! the HTTP envelope; this crate returns [`GovExecResult`] and a typed [`GovExecError`] that the
//! adapter maps to the TS `ApiError` status/code/message.
//!
//! Deliberate differences from the TypeScript (see historical compatibility notes):
//!
//! - a subject type with no dispatcher branch answers `409 NO_EXECUTABLE_SUBJECT` exactly like the
//!   TypeScript (`PLATFORM_SETTING`, which had no executor in the TypeScript, is now executed by
//!   [`crate::evolution`]: a new immutable `platform_settings` version plus its audit row);
//! - `BENEFICIAL_OWNER` is an additive handler (the TypeScript never proposes it as an approval);
//! - one clock (`ExecutionInput::now`) and one audit context (`ExecutionInput::audit`) are supplied
//!   by the caller instead of `new Date()` and the request metadata the TS reads from the platform
//!   runtime.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use thiserror::Error;
use uuid::Uuid;

/// The canonical disabled system drafter (`lib/systemAutomationUser.ts`).
pub const SYSTEM_AUTOMATION_EMAIL: &str = "system-drafter@payment-gateway.internal";
/// The literal id the TS sends for the drafting principal.
pub const SYSTEM_AUTOMATION_ID: &str = "SYSTEM_AUTOMATION";

/// `GovernanceExecutionStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GovernanceOutcome {
    Executed,
    Held,
    Skipped,
}

impl GovernanceOutcome {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Executed => "EXECUTED",
            Self::Held => "HELD",
            Self::Skipped => "SKIPPED",
        }
    }
}

/// `GovernanceExecutionResult`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GovExecResult {
    pub status: Option<GovernanceOutcome>,
    pub reason: Option<String>,
    pub entity_id: Option<String>,
    pub template: Option<String>,
    pub journal_entry_id: Option<String>,
    pub operator_case_id: Option<String>,
    pub idempotent: Option<bool>,
}

impl GovExecResult {
    #[must_use]
    pub fn executed(entity_id: impl Into<String>) -> Self {
        Self {
            status: Some(GovernanceOutcome::Executed),
            entity_id: Some(entity_id.into()),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn skipped(reason: impl Into<String>) -> Self {
        Self {
            status: Some(GovernanceOutcome::Skipped),
            reason: Some(reason.into()),
            ..Self::default()
        }
    }

    /// `{ status: "EXECUTED", entityId, idempotent: true }` (the TS shape of an already-applied
    /// subject).
    #[must_use]
    pub fn executed_idempotent(entity_id: impl Into<String>) -> Self {
        Self {
            status: Some(GovernanceOutcome::Executed),
            entity_id: Some(entity_id.into()),
            idempotent: Some(true),
            ..Self::default()
        }
    }

    /// `{ status: "SKIPPED", reason, entityId, idempotent: true }`: a subject that was already in the
    /// state the approval asks for.
    #[must_use]
    pub fn skipped_idempotent(entity_id: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            status: Some(GovernanceOutcome::Skipped),
            reason: Some(reason.into()),
            entity_id: Some(entity_id.into()),
            idempotent: Some(true),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn with_template(mut self, template: impl Into<String>) -> Self {
        self.template = Some(template.into());
        self
    }

    #[must_use]
    pub fn with_journal_entry(mut self, journal_entry_id: Option<Uuid>) -> Self {
        self.journal_entry_id = journal_entry_id.map(|value| value.to_string());
        self
    }

    #[must_use]
    pub fn with_operator_case(mut self, operator_case_id: Option<Uuid>) -> Self {
        self.operator_case_id = operator_case_id.map(|value| value.to_string());
        self
    }

    #[must_use]
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    #[must_use]
    pub fn with_idempotent(mut self, idempotent: bool) -> Self {
        self.idempotent = Some(idempotent);
        self
    }

    /// The `execution` object of the approve response (`status` is never null in TS).
    #[must_use]
    pub fn response_json(&self) -> Value {
        let status = self.status.unwrap_or(GovernanceOutcome::Executed);
        serde_json::json!({
            "status": status.as_str(),
            "reason": self.reason,
            "template": self.template,
            "journalEntryId": self.journal_entry_id,
            "operatorCaseId": self.operator_case_id,
        })
    }
}

/// The subset of `approval_requests` the dispatcher reads (`ApprovalSubjectLike`).
#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalSubjectLike {
    pub id: Uuid,
    pub subject_type: String,
    pub subject_id: String,
    pub maker_user_id: String,
    pub payload_diff_json: Value,
}

/// The request metadata the audit and notification rows carry.
///
/// The TypeScript reads these from the platform runtime (`AsyncLocalStorage` telemetry context);
/// the adapter builds them from the request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AuditContext {
    /// A dedicated audit database exists, so the same row is written to `audit_outbox`.
    pub audit_outbox_enabled: bool,
    /// `audit_outbox.merchant_id` (the merchant scope of the actor).
    pub merchant_id: Option<Uuid>,
    pub email: Option<String>,
    pub request_id: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
}

/// One dispatcher call.
#[derive(Debug, Clone)]
pub struct ExecutionInput<'a> {
    pub approval: &'a ApprovalSubjectLike,
    pub checker_user_id: &'a str,
    pub checker_role: &'a str,
    pub notes: Option<&'a str>,
    /// `WON`/`LOST` for a chargeback decision.
    pub outcome: Option<&'a str>,
    /// The audit/notification metadata and the audit-outbox switch.
    pub audit: AuditContext,
    /// One clock for every `new Date()` of the TypeScript execution.
    pub now: DateTime<Utc>,
}

impl<'a> ExecutionInput<'a> {
    /// An input with the process clock and no request metadata.
    #[must_use]
    pub fn new(
        approval: &'a ApprovalSubjectLike,
        checker_user_id: &'a str,
        checker_role: &'a str,
    ) -> Self {
        Self {
            approval,
            checker_user_id,
            checker_role,
            notes: None,
            outcome: None,
            audit: AuditContext::default(),
            now: Utc::now(),
        }
    }

    #[must_use]
    pub fn with_notes(mut self, notes: Option<&'a str>) -> Self {
        self.notes = notes;
        self
    }

    #[must_use]
    pub fn with_outcome(mut self, outcome: Option<&'a str>) -> Self {
        self.outcome = outcome;
        self
    }

    #[must_use]
    pub fn with_audit(mut self, audit: AuditContext) -> Self {
        self.audit = audit;
        self
    }

    #[must_use]
    pub fn with_now(mut self, now: DateTime<Utc>) -> Self {
        self.now = now;
        self
    }

    /// The checker as a UUID, or the TS `APPROVAL_CHECKER_MISSING` refusal.
    pub fn checker_uuid(&self) -> Result<Uuid, GovExecError> {
        Uuid::parse_str(self.checker_user_id).map_err(|_| {
            GovExecError::new(
                400,
                "APPROVAL_CHECKER_MISSING",
                "A checker is required before execution",
            )
        })
    }

    /// The approval id (every audit row of an execution is bound to it).
    #[must_use]
    pub fn approval_id(&self) -> Uuid {
        self.approval.id
    }
}

/// A typed governance failure carrying the TS HTTP status and code.
#[derive(Debug, Clone, Error, Serialize, Deserialize)]
#[error("{message}")]
pub struct GovExecError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
}

impl GovExecError {
    #[must_use]
    pub fn new(status: u16, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            details: None,
        }
    }

    #[must_use]
    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    /// `404` with the resource code (`*_NOT_FOUND`).
    ///
    /// The message is `Into<String>` like [`Self::new`], so a handler can append the identifier it
    /// looked up (`format!("Schema '{id}' does not exist")`).
    #[must_use]
    pub fn not_found(code: &str, message: impl Into<String>) -> Self {
        Self::new(404, code, message)
    }

    /// `409` (a state guard refused the execution).
    #[must_use]
    pub fn conflict(code: &str, message: impl Into<String>) -> Self {
        Self::new(409, code, message)
    }

    /// `400` (a malformed approval payload).
    #[must_use]
    pub fn invalid(code: &str, message: impl Into<String>) -> Self {
        Self::new(400, code, message)
    }
}

impl From<sqlx::Error> for GovExecError {
    fn from(error: sqlx::Error) -> Self {
        Self::new(500, "SERVER_ERROR", error.to_string())
    }
}

impl From<pg_ledger::LedgerError> for GovExecError {
    /// Maps the ledger's TS code onto the HTTP status the TS error would carry.
    fn from(error: pg_ledger::LedgerError) -> Self {
        let status = match &error {
            pg_ledger::LedgerError::Template(_)
            | pg_ledger::LedgerError::RawSqlDisabled
            | pg_ledger::LedgerError::MissingCurrency
            | pg_ledger::LedgerError::TemplateLineMismatch
            | pg_ledger::LedgerError::ShardRouting(_) => 400,
            pg_ledger::LedgerError::AccountNotFound { .. }
            | pg_ledger::LedgerError::EntryConflict
            | pg_ledger::LedgerError::ShardNotFound { .. }
            | pg_ledger::LedgerError::RepairPlanChanged
            | pg_ledger::LedgerError::RepairNeedsApproval => 409,
            _ => 500,
        };
        Self::new(status, error.code(), error.to_string())
    }
}

/// `DOMAIN_CHECKER_ROLES` (`GovernanceExecution.ts:4154-4179`).
///
/// The table lives in [`pg_domain_gov::ApprovalSubjectType::domain_checker_roles`] so the pure
/// decision crate and this dispatcher can never drift; an unknown subject has no domain rule.
#[must_use]
pub fn domain_checker_roles(subject_type: &str) -> Option<&'static [pg_domain_gov::Role]> {
    pg_domain_gov::ApprovalSubjectType::from_wire(subject_type)
        .and_then(pg_domain_gov::ApprovalSubjectType::domain_checker_roles)
}

/// `assertDomainChecker`: no table entry means the subject has no domain restriction.
pub fn assert_domain_checker(subject_type: &str, checker_role: &str) -> Result<(), GovExecError> {
    let Some(allowed) = domain_checker_roles(subject_type) else {
        return Ok(());
    };
    if allowed.iter().any(|role| role.as_str() == checker_role) {
        return Ok(());
    }
    let allowed_roles: Vec<&str> = allowed.iter().map(|role| role.as_str()).collect();
    Err(GovExecError::new(
        403,
        "DOMAIN_CHECKER_REQUIRED",
        format!(
            "A {subject_type} approval requires one of: {}",
            allowed_roles.join(", ")
        ),
    )
    .with_details(serde_json::json!({
        "subjectType": subject_type,
        "checkerRole": checker_role,
        "allowedRoles": allowed_roles,
    })))
}

/// Execute one approved subject in the caller's transaction.
///
/// The dispatcher refuses a system-automation checker, a maker equal to the checker, and a
/// checker role outside [`domain_checker_roles`] before any subject handler runs. The caller has
/// already validated the approval state/expiry and owns commit/rollback.
pub async fn execute_approval_subject(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    if input.checker_user_id.is_empty() {
        return Err(GovExecError::new(
            400,
            "APPROVAL_CHECKER_MISSING",
            "A checker is required before execution",
        ));
    }
    if input.checker_user_id == SYSTEM_AUTOMATION_ID {
        return Err(GovExecError::new(
            403,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER",
            "System automation can never act as a checker",
        ));
    }
    let checker_uuid = input.checker_uuid()?;
    let system_checker: Option<String> =
        sqlx::query_scalar("SELECT id::text FROM users WHERE id = $1::uuid AND email = $2")
            .bind(checker_uuid)
            .bind(SYSTEM_AUTOMATION_EMAIL)
            .fetch_optional(&mut *connection)
            .await?;
    if system_checker.is_some() {
        return Err(GovExecError::new(
            403,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER",
            "System automation can never act as a checker",
        ));
    }
    if input.approval.maker_user_id == input.checker_user_id {
        return Err(GovExecError::new(
            409,
            "APPROVAL_MAKER_EQUALS_CHECKER",
            "The maker and the checker must be different users",
        ));
    }
    let normalized = pg_domain_gov::normalize_approval_subject_type(&input.approval.subject_type);
    assert_domain_checker(&normalized, input.checker_role)?;

    match normalized.as_str() {
        "MERCHANT" | "WALLET" | "APPLICATION" | "POS_TERMINAL" | "USER" | "JOIN_REQUEST"
        | "BENEFICIAL_OWNER" | "COMMISSION_PROFILE" | "VELOCITY_RULE" => {
            crate::commerce::execute(connection, input, &normalized).await
        }
        "ACCESS_ROLE" => crate::access_roles::execute(connection, input, &normalized).await,
        "ADJUSTMENT"
        | "AML_CASE"
        | "OPERATOR_CASE"
        | "GL_SHARD_REPAIR"
        | "ROUTE_HEALTH_OVERRIDE" => crate::finance::execute(connection, input, &normalized).await,
        "AML_RULE"
        | "REPORTING_RULE"
        | "REPORTING_RULE_SCHEMA_BINDING"
        | "REGULATORY_REPORT"
        | "REGULATORY_REPORT_SCHEMA"
        | "FILING_ADAPTER" => crate::compliance::execute(connection, input, &normalized).await,
        "STORAGE_LEGAL_HOLD" => crate::storage::execute(connection, input, &normalized).await,
        "GATEWAY_VERSION" | "GATEWAY" => {
            crate::gateway::execute(connection, input, &normalized).await
        }
        "WORKER_CONTROL"
        | "FEATURE_FLAG"
        | "CONFIG_DEFINITION_OVERRIDE"
        | "PLATFORM_SETTING"
        | "CASHOUT_REQUEST" => crate::evolution::execute(connection, input, &normalized).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )
        .with_details(
            serde_json::json!({ "subjectType": other, "subjectId": input.approval.subject_id }),
        )),
    }
}

/// Read a JSON object field as a string (TS `String(payload.x)`), `None` when null/missing.
#[must_use]
pub fn payload_string(payload: &Value, key: &str) -> Option<String> {
    match payload.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(other) => Some(other.to_string()),
    }
}

/// Read a JSON object field as a bool (`payload.x === true`).
#[must_use]
pub fn payload_bool(payload: &Value, key: &str) -> Option<bool> {
    payload.get(key).and_then(Value::as_bool)
}

/// Read a JSON object field as an integer (`Number(payload.x)`), `None` when not a safe integer.
#[must_use]
pub fn payload_i64(payload: &Value, key: &str) -> Option<i64> {
    match payload.get(key)? {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// The JSON object form of a payload (`asRecord`: an object, never an array or a scalar).
#[must_use]
pub fn as_record(value: &Value) -> &serde_json::Map<String, Value> {
    static EMPTY: std::sync::OnceLock<serde_json::Map<String, Value>> = std::sync::OnceLock::new();
    match value {
        Value::Object(map) => map,
        _ => EMPTY.get_or_init(serde_json::Map::new),
    }
}

/// `moneyToString`: a `numeric(18,4)` as a stable decimal string without an exponent.
#[must_use]
pub fn money_string(value: rust_decimal::Decimal) -> String {
    let mut value = value;
    value.rescale(4);
    value.normalize().to_string()
}

/// `toFixed(4)`: the value the TS writes into audit rows and outbox payloads.
#[must_use]
pub fn money_fixed_4(value: rust_decimal::Decimal) -> String {
    use rust_decimal::RoundingStrategy;
    let rounded = value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero);
    let mut fixed = if rounded.is_zero() {
        rust_decimal::Decimal::ZERO
    } else {
        rounded
    };
    fixed.rescale(4);
    fixed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn domain_checker_table_matches_the_typescript() {
        // `DOMAIN_CHECKER_ROLES`: only ADJUSTMENT/WALLET/GL_SHARD_REPAIR are FINANCE-only.
        assert_eq!(
            domain_checker_roles("ADJUSTMENT")
                .map(|roles| roles.iter().map(|role| role.as_str()).collect::<Vec<_>>()),
            Some(vec!["FINANCE"])
        );
        assert_eq!(
            domain_checker_roles("AML_CASE")
                .map(|roles| roles.iter().map(|role| role.as_str()).collect::<Vec<_>>()),
            Some(vec!["MLRO"])
        );
        assert_eq!(
            domain_checker_roles("OPERATOR_CASE")
                .map(|roles| roles.iter().map(|role| role.as_str()).collect::<Vec<_>>()),
            Some(vec!["FINANCE", "OPERATOR", "COMPLIANCE", "SECURITY_ADMIN"])
        );
        assert_eq!(domain_checker_roles("GATEWAY"), None);
    }

    #[test]
    fn the_reporting_and_storage_subjects_keep_their_domain_checkers() {
        // `DOMAIN_CHECKER_ROLES` for the subjects this crate now executes.
        for (subject, allowed) in [
            ("AML_RULE", &["MLRO"][..]),
            ("REGULATORY_REPORT", &["MLRO"][..]),
            ("FILING_ADAPTER", &["MLRO"][..]),
            ("REPORTING_RULE", &["MLRO", "COMPLIANCE"][..]),
            ("REPORTING_RULE_SCHEMA_BINDING", &["MLRO", "COMPLIANCE"][..]),
            ("REGULATORY_REPORT_SCHEMA", &["MLRO", "COMPLIANCE"][..]),
            ("STORAGE_LEGAL_HOLD", &["SECURITY_ADMIN", "COMPLIANCE"][..]),
            ("GATEWAY_VERSION", &["SECURITY_ADMIN"][..]),
            ("BACKUP_POLICY", &["SECURITY_ADMIN", "FINANCE"][..]),
            (
                "PLATFORM_SETTING",
                &["MLRO", "SECURITY_ADMIN", "COMPLIANCE"][..],
            ),
        ] {
            for role in allowed.iter().copied() {
                assert!(
                    assert_domain_checker(subject, role).is_ok(),
                    "{subject} should accept {role}"
                );
            }
            assert_eq!(
                assert_domain_checker(subject, "SUPPORT")
                    .expect_err("refused")
                    .code,
                "DOMAIN_CHECKER_REQUIRED",
                "{subject} should refuse SUPPORT"
            );
        }
    }

    #[test]
    fn domain_checker_accepts_only_a_listed_role() {
        assert!(assert_domain_checker("ADJUSTMENT", "FINANCE").is_ok());
        let refusal = assert_domain_checker("ADJUSTMENT", "COMPLIANCE").expect_err("refused");
        assert_eq!(refusal.status, 403);
        assert_eq!(refusal.code, "DOMAIN_CHECKER_REQUIRED");
        // A subject with no domain rule is governed by the generic approval authority.
        assert!(assert_domain_checker("GATEWAY", "SUPPORT").is_ok());
        assert!(assert_domain_checker("GATEWAY", "").is_ok());
    }

    #[test]
    fn response_json_has_the_typescript_shape() {
        let result = GovExecResult::executed("entity-1")
            .with_template("CASHOUT")
            .with_journal_entry(None);
        let value = result.response_json();
        assert_eq!(value["status"], "EXECUTED");
        assert_eq!(value["template"], "CASHOUT");
        assert!(value["journalEntryId"].is_null());
        assert!(value["operatorCaseId"].is_null());
    }

    #[test]
    fn payload_helpers_follow_javascript_coercion() {
        let payload = serde_json::json!({
            "text": "value",
            "number": 7,
            "truth": true,
            "none": null,
        });
        assert_eq!(payload_string(&payload, "text"), Some("value".to_owned()));
        assert_eq!(payload_string(&payload, "number"), Some("7".to_owned()));
        assert_eq!(payload_string(&payload, "none"), None);
        assert_eq!(payload_string(&payload, "missing"), None);
        assert_eq!(payload_bool(&payload, "truth"), Some(true));
        assert_eq!(payload_bool(&payload, "text"), None);
        assert_eq!(payload_i64(&payload, "number"), Some(7));
        assert_eq!(payload_i64(&serde_json::json!({"n": "12"}), "n"), Some(12));
    }

    #[test]
    fn money_strings_are_normalised() {
        let value = rust_decimal::Decimal::from_str("100.0000").expect("decimal");
        assert_eq!(money_string(value), "100");
        assert_eq!(money_fixed_4(value), "100.0000");
        assert_eq!(
            money_fixed_4(rust_decimal::Decimal::from_str("1.00005").expect("decimal")),
            "1.0001"
        );
    }
}
