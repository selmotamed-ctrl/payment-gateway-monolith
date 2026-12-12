//! Compliance and reporting subject handlers: AML_RULE, REPORTING_RULE,
//! REPORTING_RULE_SCHEMA_BINDING, REGULATORY_REPORT, REGULATORY_REPORT_SCHEMA and FILING_ADAPTER.
//!
//! Port of `core-back/engine/governance/GovernanceExecution.ts`:
//!
//! | Handler | TypeScript |
//! | :--- | :--- |
//! | [`execute`] REGULATORY_REPORT | `executeRegulatoryReportApproval` `:3492-3540` |
//! | [`execute`] REPORTING_RULE | `executeReportingRuleApproval` `:3542-3587` |
//! | [`execute`] REGULATORY_REPORT_SCHEMA | `executeRegulatoryReportSchemaApproval` `:3589-3655` |
//! | [`execute`] REPORTING_RULE_SCHEMA_BINDING | `executeReportingRuleSchemaBindingApproval` `:3657-3696` |
//! | [`execute`] FILING_ADAPTER | `executeFilingAdapterApproval` `:3698-3742` |
//! | [`execute`] AML_RULE | the dispatcher branch `:4312-4372` |
//!
//! Every handler re-reads the subject inside the checker's transaction (the state at proposal time is
//! never trusted), then writes the subject change and one audit row bound to the approval. No money
//! moves here, so there is no ledger posting and no outbox event — the TypeScript writes none either.
//!
//! Two deliberate behaviour notes:
//!
//! - `FILING_ADAPTER` only changes the adapter row; the filing transport (`pg-compliance`) is used
//!   when a report is filed, not when the adapter is approved, so this crate never calls it.
//! - an id that is not a UUID is reported as the TypeScript `*_NOT_FOUND` code instead of letting the
//!   database raise `22P02` (the same choice `commerce::parse_subject_uuid` already makes).

#![forbid(unsafe_code)]
// A validated adapter timeout is an integer in 5..=120 before it is narrowed to `i32`.
#![allow(clippy::cast_possible_truncation)]

use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::commerce::{push_assignments, BoundValue};
use crate::common::{as_record, ExecutionInput, GovExecError, GovExecResult};
use crate::support::write_audit;

/// Dispatch one compliance subject.
pub async fn execute(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    subject_type: &str,
) -> Result<GovExecResult, GovExecError> {
    match subject_type {
        "AML_RULE" => execute_aml_rule(connection, input).await,
        "REPORTING_RULE" => execute_reporting_rule(connection, input).await,
        "REPORTING_RULE_SCHEMA_BINDING" => {
            execute_reporting_rule_schema_binding(connection, input).await
        }
        "REGULATORY_REPORT" => execute_regulatory_report(connection, input).await,
        "REGULATORY_REPORT_SCHEMA" => execute_regulatory_report_schema(connection, input).await,
        "FILING_ADAPTER" => execute_filing_adapter(connection, input).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// AML_RULE
// ---------------------------------------------------------------------------------------------

/// The `aml_rules` columns the activation reads.
#[derive(Debug, Clone, sqlx::FromRow)]
struct AmlRuleSnapshot {
    code: String,
    name: String,
    rule_type: String,
    scope: Value,
    params: Value,
    action: String,
    base_severity: String,
    active: bool,
    version: i32,
}

/// The values an approved `AML_RULE` write persists.
#[derive(Debug, Clone, PartialEq)]
struct AmlRuleUpdate {
    code: String,
    name: String,
    rule_type: String,
    scope: Value,
    params: Value,
    action: String,
    base_severity: String,
    effective_from: NaiveDateTime,
    version: i32,
}

/// `payload.code ?? rule.code` and the `=== undefined` fallbacks of the TypeScript branch.
fn aml_rule_update(
    payload: &Map<String, Value>,
    rule: &AmlRuleSnapshot,
    now: DateTime<Utc>,
) -> AmlRuleUpdate {
    let coalesce = |key: &str, current: &str| -> String {
        match payload.get(key) {
            None | Some(Value::Null) => current.to_owned(),
            Some(value) => js_string(value),
        }
    };
    let undefined_keeps = |key: &str, current: &str| -> String {
        match payload.get(key) {
            None => current.to_owned(),
            Some(value) => js_string(value),
        }
    };
    let scope = match payload.get("scope") {
        None | Some(Value::Null) => as_record(&rule.scope).clone(),
        Some(value) => as_record(value).clone(),
    };
    let params = match payload.get("params") {
        None | Some(Value::Null) => as_record(&rule.params).clone(),
        Some(value) => as_record(value).clone(),
    };
    AmlRuleUpdate {
        code: coalesce("code", &rule.code),
        name: coalesce("name", &rule.name),
        rule_type: undefined_keeps("ruleType", &rule.rule_type),
        scope: Value::Object(scope),
        params: Value::Object(params),
        action: undefined_keeps("action", &rule.action),
        base_severity: undefined_keeps("baseSeverity", &rule.base_severity),
        effective_from: effective_from(payload.get("effectiveFrom"), now),
        // `rule.active ? rule.version + 1 : rule.version`.
        version: if rule.active {
            rule.version.saturating_add(1)
        } else {
            rule.version
        },
    }
}

/// `effectiveFrom`: a non-empty string is parsed, anything else (or an invalid date) is `now`.
fn effective_from(value: Option<&Value>, now: DateTime<Utc>) -> NaiveDateTime {
    match value {
        Some(Value::String(text)) if !text.trim().is_empty() => {
            parse_instant(text).unwrap_or_else(|| now.naive_utc())
        }
        _ => now.naive_utc(),
    }
}

async fn execute_aml_rule(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let rule_id = subject_uuid(input, "AML_RULE_NOT_FOUND", "The AML rule does not exist")?;
    let rule = sqlx::query_as::<_, AmlRuleSnapshot>(
        "SELECT code, name, rule_type::text AS rule_type, scope, params,
                action::text AS action, base_severity::text AS base_severity, active, version
           FROM aml_rules WHERE id = $1::uuid",
    )
    .bind(rule_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(rule) = rule else {
        return Err(GovExecError::not_found(
            "AML_RULE_NOT_FOUND",
            "The AML rule does not exist",
        ));
    };
    let payload = as_record(&input.approval.payload_diff_json);
    let update = aml_rule_update(payload, &rule, input.now);

    sqlx::query(
        "UPDATE aml_rules
            SET code = $2, name = $3, rule_type = $4::\"AmlRuleType\", scope = $5::jsonb,
                params = $6::jsonb, action = $7::\"AmlRuleAction\",
                base_severity = $8::\"AmlBaseSeverity\", active = true, effective_from = $9,
                version = $10, approval_request_id = $11::uuid, updated_at = $12
          WHERE id = $1::uuid",
    )
    .bind(rule_id)
    .bind(&update.code)
    .bind(&update.name)
    .bind(&update.rule_type)
    .bind(&update.scope)
    .bind(&update.params)
    .bind(&update.action)
    .bind(&update.base_severity)
    .bind(update.effective_from)
    .bind(update.version)
    .bind(input.approval_id())
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;

    write_audit(
        connection,
        input,
        "AML_RULE_ACTIVATED",
        "AML_RULE",
        &rule_id.to_string(),
        json!({ "active": rule.active, "version": rule.version }),
        json!({
            "active": true,
            "version": update.version,
            "code": update.code,
            "ruleType": update.rule_type,
            "action": update.action,
            "baseSeverity": update.base_severity,
        }),
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult::executed(rule_id.to_string())
        .with_template("AML_RULE_ACTIVATED")
        .with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// REPORTING_RULE
// ---------------------------------------------------------------------------------------------

/// The `reporting_rules` columns the promotion reads.
#[derive(Debug, Clone, sqlx::FromRow)]
struct ReportingRuleSnapshot {
    status: String,
    report_type: String,
    authority: String,
}

async fn execute_reporting_rule(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let rule_id = subject_uuid(
        input,
        "REPORTING_RULE_NOT_FOUND",
        "The reporting rule does not exist",
    )?;
    let rule = sqlx::query_as::<_, ReportingRuleSnapshot>(
        "SELECT status::text AS status, report_type::text AS report_type, authority
           FROM reporting_rules WHERE id = $1::uuid",
    )
    .bind(rule_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(rule) = rule else {
        return Err(GovExecError::not_found(
            "REPORTING_RULE_NOT_FOUND",
            "The reporting rule does not exist",
        ));
    };
    if rule.status == "CONFIRMED" {
        return Ok(GovExecResult::skipped_idempotent(
            rule_id.to_string(),
            "REPORTING_RULE_ALREADY_CONFIRMED",
        ));
    }
    if rule.status != "PROVISIONAL" {
        return Err(GovExecError::conflict(
            "REPORTING_RULE_NOT_PROMOTABLE",
            format!(
                "The reporting rule is '{}' and cannot be promoted",
                rule.status
            ),
        )
        .with_details(json!({ "ruleId": rule_id.to_string(), "status": rule.status })));
    }
    sqlx::query(
        "UPDATE reporting_rules
            SET status = 'CONFIRMED', approval_request_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid",
    )
    .bind(rule_id)
    .bind(input.approval_id())
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;
    write_audit(
        connection,
        input,
        "REPORTING_RULE_CONFIRMED",
        "REPORTING_RULE",
        &rule_id.to_string(),
        json!({ "status": "PROVISIONAL" }),
        json!({
            "status": "CONFIRMED",
            "reportType": rule.report_type,
            "authority": rule.authority,
        }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(rule_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// REGULATORY_REPORT
// ---------------------------------------------------------------------------------------------

/// The `regulatory_reports` columns the approval reads.
#[derive(Debug, Clone, sqlx::FromRow)]
struct RegulatoryReportSnapshot {
    status: String,
    payload_sha256: String,
    report_type: String,
    authority: String,
}

async fn execute_regulatory_report(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let report_id = subject_uuid(
        input,
        "REGULATORY_REPORT_NOT_FOUND",
        "The regulatory report does not exist",
    )?;
    let report = sqlx::query_as::<_, RegulatoryReportSnapshot>(
        "SELECT status::text AS status, payload_sha256, report_type::text AS report_type,
                authority
           FROM regulatory_reports WHERE id = $1::uuid",
    )
    .bind(report_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(report) = report else {
        return Err(GovExecError::not_found(
            "REGULATORY_REPORT_NOT_FOUND",
            "The regulatory report does not exist",
        ));
    };
    let payload = as_record(&input.approval.payload_diff_json);
    // `typeof payload.payloadSha256 === "string" && payload.payloadSha256 !== report.payloadSha256`
    if string_is_stale(payload.get("payloadSha256"), &report.payload_sha256) {
        return Err(GovExecError::conflict(
            "REGULATORY_REPORT_PAYLOAD_STALE",
            "The report payload changed after the approval was requested",
        ));
    }
    if report.status == "APPROVED" {
        return Ok(GovExecResult::skipped_idempotent(
            report_id.to_string(),
            "REGULATORY_REPORT_ALREADY_APPROVED",
        ));
    }
    if report.status != "PENDING_CHECKER" && report.status != "DRAFT" {
        return Err(GovExecError::conflict(
            "REGULATORY_REPORT_NOT_PENDING_CHECKER",
            format!(
                "The regulatory report is '{}' and cannot be approved",
                report.status
            ),
        )
        .with_details(json!({ "reportId": report_id.to_string(), "status": report.status })));
    }
    sqlx::query(
        "UPDATE regulatory_reports
            SET status = 'APPROVED', approval_request_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid",
    )
    .bind(report_id)
    .bind(input.approval_id())
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;
    write_audit(
        connection,
        input,
        "REGULATORY_REPORT_APPROVED",
        "REGULATORY_REPORT",
        &report_id.to_string(),
        json!({ "status": report.status }),
        json!({
            "status": "APPROVED",
            "reportType": report.report_type,
            "authority": report.authority,
        }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(report_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// REGULATORY_REPORT_SCHEMA
// ---------------------------------------------------------------------------------------------

/// The `regulatory_report_schemas` columns the confirmation reads.
#[derive(Debug, Clone, sqlx::FromRow)]
struct RegulatorySchemaSnapshot {
    id: Uuid,
    status: String,
    authority: String,
    schema_code: String,
    report_type: String,
    report_code: String,
    format: String,
    version: i32,
    definition_sha256: Option<String>,
    mapping_sha256: Option<String>,
}

/// The default binding the approval writes when `setAsDefault` is not `false`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DefaultBinding {
    authority: String,
    report_type: String,
    report_code: String,
    format: String,
}

fn default_binding(
    payload: &Map<String, Value>,
    schema: &RegulatorySchemaSnapshot,
) -> DefaultBinding {
    let binding = as_record(payload.get("defaultBinding").unwrap_or(&Value::Null));
    DefaultBinding {
        authority: binding_text_or(binding, "authority", &schema.authority),
        report_type: binding_text_or(binding, "reportType", &schema.report_type),
        report_code: binding_text_or(binding, "reportCode", &schema.report_code),
        format: binding_text_or(binding, "format", &schema.format),
    }
}

/// A string field of the default-binding object (`typeof value === "string"`), or the fallback.
fn binding_text_or(binding: &Map<String, Value>, key: &str, fallback: &str) -> String {
    let value = binding.get(key).and_then(Value::as_str).unwrap_or(fallback);
    value.to_owned()
}

/// `typeof value === "string" && value !== current`: only a string hash can be stale.
fn string_is_stale(incoming: Option<&Value>, current: &str) -> bool {
    match incoming {
        Some(Value::String(value)) => value.as_str() != current,
        _ => false,
    }
}

/// `input.payload.definitionSha256 && input.payload.definitionSha256 !== schema.definitionSha256`.
fn hash_is_stale(incoming: Option<&Value>, current: Option<&str>) -> bool {
    match incoming {
        Some(value) if js_truthy(value) => match current {
            Some(current) => js_string(value) != current,
            None => true,
        },
        _ => false,
    }
}

async fn execute_regulatory_report_schema(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let schema_id = subject_uuid(
        input,
        "REPORT_SCHEMA_NOT_FOUND",
        "The reporting schema does not exist",
    )?;
    let schema = sqlx::query_as::<_, RegulatorySchemaSnapshot>(
        "SELECT id, status::text AS status, authority, schema_code,
                report_type::text AS report_type, report_code, format::text AS format, version,
                definition_sha256, mapping_sha256
           FROM regulatory_report_schemas WHERE id = $1::uuid",
    )
    .bind(schema_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(schema) = schema else {
        return Err(GovExecError::not_found(
            "REPORT_SCHEMA_NOT_FOUND",
            "The reporting schema does not exist",
        ));
    };
    let payload = as_record(&input.approval.payload_diff_json);
    let already_confirmed = schema.status == "CONFIRMED";
    if hash_is_stale(
        payload.get("definitionSha256"),
        schema.definition_sha256.as_deref(),
    ) {
        return Err(GovExecError::conflict(
            "REPORT_SCHEMA_STALE",
            "The schema definition changed after the approval was requested",
        ));
    }
    if hash_is_stale(
        payload.get("mappingSha256"),
        schema.mapping_sha256.as_deref(),
    ) {
        return Err(GovExecError::conflict(
            "REPORT_SCHEMA_STALE",
            "The schema mapping changed after the approval was requested",
        ));
    }
    if !already_confirmed
        && !matches!(
            schema.status.as_str(),
            "PENDING_APPROVAL" | "PROVISIONAL" | "DRAFT"
        )
    {
        return Err(GovExecError::conflict(
            "REPORT_SCHEMA_NOT_PROMOTABLE",
            format!(
                "The reporting schema is '{}' and cannot be confirmed",
                schema.status
            ),
        ));
    }
    if !already_confirmed {
        // A confirmed schema of the same authority/code is superseded, never deleted.
        sqlx::query(
            "UPDATE regulatory_report_schemas
                SET status = 'SUPERSEDED', updated_at = $4
              WHERE authority = $1 AND schema_code = $2 AND status = 'CONFIRMED'
                AND id <> $3::uuid",
        )
        .bind(&schema.authority)
        .bind(&schema.schema_code)
        .bind(schema.id)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
        sqlx::query(
            "UPDATE regulatory_report_schemas
                SET status = 'CONFIRMED', approved_by_user_id = $2::uuid, approved_at = $3,
                    approval_request_id = $4::uuid, updated_at = $3
              WHERE id = $1::uuid",
        )
        .bind(schema.id)
        .bind(input.checker_uuid()?)
        .bind(input.now.naive_utc())
        .bind(input.approval_id())
        .execute(&mut *connection)
        .await?;
    }

    // `input.payload.setAsDefault !== false`: absent or null still sets the default.
    let set_as_default = !matches!(payload.get("setAsDefault"), Some(Value::Bool(false)));
    if set_as_default {
        let binding = default_binding(payload, &schema);
        sqlx::query(
            "INSERT INTO regulatory_schema_default_bindings
                 (id, created_at, updated_at, authority, report_type, report_code, format,
                  schema_id, updated_by_user_id, approval_request_id)
             VALUES ($1::uuid, $2, $2, $3, $4::\"ReportingType\", $5, $6::\"ReportOutputFormat\",
                     $7::uuid, $8::uuid, $9::uuid)
             ON CONFLICT (authority, report_type, report_code, format)
             DO UPDATE SET schema_id = EXCLUDED.schema_id,
                           updated_by_user_id = EXCLUDED.updated_by_user_id,
                           approval_request_id = EXCLUDED.approval_request_id,
                           updated_at = EXCLUDED.updated_at",
        )
        .bind(pg_types::new_v7())
        .bind(input.now.naive_utc())
        .bind(&binding.authority)
        .bind(&binding.report_type)
        .bind(&binding.report_code)
        .bind(&binding.format)
        .bind(schema.id)
        .bind(input.checker_uuid()?)
        .bind(input.approval_id())
        .execute(&mut *connection)
        .await?;
    }

    write_audit(
        connection,
        input,
        if already_confirmed {
            "REGULATORY_REPORT_SCHEMA_DEFAULT_SET"
        } else {
            "REGULATORY_REPORT_SCHEMA_CONFIRMED"
        },
        "REGULATORY_REPORT_SCHEMA",
        &schema.id.to_string(),
        json!({ "status": schema.status }),
        json!({
            "status": "CONFIRMED",
            "schemaCode": schema.schema_code,
            "version": schema.version,
            "setAsDefault": set_as_default,
        }),
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult::executed(schema.id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// REPORTING_RULE_SCHEMA_BINDING
// ---------------------------------------------------------------------------------------------

/// One validated `(format, schema)` binding the approval replaces the rule's bindings with.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedBinding {
    format: String,
    schema_id: Uuid,
}

/// The `(format, schemaId)` pairs of the payload, in order.
///
/// `String(binding.format ?? "")` in the TypeScript: a missing or null field is the empty string,
/// which then fails the schema lookup instead of being skipped.
fn requested_bindings(payload: &Map<String, Value>) -> Vec<(String, String)> {
    let Some(Value::Array(bindings)) = payload.get("bindings") else {
        return Vec::new();
    };
    let field = |binding: &Map<String, Value>, key: &str| match binding.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(value) => js_string(value),
    };
    bindings
        .iter()
        .map(|binding| match binding {
            Value::Object(binding) => (field(binding, "format"), field(binding, "schemaId")),
            _ => (String::new(), String::new()),
        })
        .collect()
}

async fn execute_reporting_rule_schema_binding(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let rule_id = subject_uuid(
        input,
        "REPORTING_RULE_NOT_FOUND",
        "The reporting rule does not exist",
    )?;
    let rule = sqlx::query(
        "SELECT authority, report_type::text AS report_type FROM reporting_rules WHERE id = $1::uuid",
    )
    .bind(rule_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(rule) = rule else {
        return Err(GovExecError::not_found(
            "REPORTING_RULE_NOT_FOUND",
            "The reporting rule does not exist",
        ));
    };
    let rule_authority: String = rule.try_get("authority")?;
    let rule_report_type: String = rule.try_get("report_type")?;
    let payload = as_record(&input.approval.payload_diff_json);

    let mut prepared: Vec<PreparedBinding> = Vec::new();
    for (format, schema_text) in requested_bindings(payload) {
        let Some(schema_id) = Uuid::parse_str(&schema_text).ok() else {
            return Err(GovExecError::not_found(
                "REPORT_SCHEMA_NOT_FOUND",
                format!("Schema '{schema_text}' does not exist"),
            ));
        };
        let row = sqlx::query(
            "SELECT status::text AS status, format::text AS format, authority,
                    report_type::text AS report_type
               FROM regulatory_report_schemas WHERE id = $1::uuid",
        )
        .bind(schema_id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some(row) = row else {
            return Err(GovExecError::not_found(
                "REPORT_SCHEMA_NOT_FOUND",
                format!("Schema '{schema_text}' does not exist"),
            ));
        };
        let status: String = row.try_get("status")?;
        if status != "CONFIRMED" {
            return Err(GovExecError::conflict(
                "REPORT_SCHEMA_NOT_CONFIRMED",
                "Only a confirmed schema can be bound",
            ));
        }
        let schema_format: String = row.try_get("format")?;
        if schema_format != format {
            return Err(GovExecError::conflict(
                "REPORT_SCHEMA_BINDING_MISMATCH",
                "The schema format does not match the binding format",
            ));
        }
        let schema_authority: String = row.try_get("authority")?;
        let schema_report_type: String = row.try_get("report_type")?;
        if schema_authority != rule_authority || schema_report_type != rule_report_type {
            return Err(GovExecError::conflict(
                "REPORT_SCHEMA_BINDING_MISMATCH",
                "The schema authority/report type does not match the rule",
            ));
        }
        prepared.push(PreparedBinding { format, schema_id });
    }

    sqlx::query("DELETE FROM regulatory_rule_schema_bindings WHERE rule_id = $1::uuid")
        .bind(rule_id)
        .execute(&mut *connection)
        .await?;
    for binding in &prepared {
        sqlx::query(
            "INSERT INTO regulatory_rule_schema_bindings (id, rule_id, format, schema_id, created_at)
             VALUES ($1::uuid, $2::uuid, $3::\"ReportOutputFormat\", $4::uuid, $5)",
        )
        .bind(pg_types::new_v7())
        .bind(rule_id)
        .bind(&binding.format)
        .bind(binding.schema_id)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
    }

    let rendered: Vec<Value> = prepared
        .iter()
        .map(|binding| {
            json!({
                "format": binding.format,
                "schemaId": binding.schema_id.to_string(),
            })
        })
        .collect();
    write_audit(
        connection,
        input,
        "REPORTING_RULE_SCHEMA_BINDINGS_UPDATED",
        "REPORTING_RULE",
        &rule_id.to_string(),
        json!({}),
        json!({ "bindings": rendered }),
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult::executed(rule_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// FILING_ADAPTER
// ---------------------------------------------------------------------------------------------

/// The `external_filing_adapters` columns the approval reads before the update.
#[derive(Debug, Clone, sqlx::FromRow)]
struct FilingAdapterSnapshot {
    name: String,
    kind: String,
    status: String,
}

/// One value the adapter update binds.
#[derive(Debug, Clone, PartialEq)]
enum AdapterValue {
    Text(Option<String>),
    Kind(String),
    Status(String),
    Timeout(i32),
    /// `Prisma.JsonNull` is the JSON `null`, not SQL `NULL`.
    Json(Value),
}

/// The validated adapter update derived from the approval payload.
#[derive(Debug, Clone, PartialEq)]
struct FilingAdapterPatch {
    status: String,
    assignments: Vec<(&'static str, AdapterValue)>,
}

impl FilingAdapterPatch {
    /// `executeFilingAdapterApproval`: the status/kind/timeout validation of the TypeScript.
    fn from_payload(
        payload: &Map<String, Value>,
        adapter: &FilingAdapterSnapshot,
    ) -> Result<Self, GovExecError> {
        let changes = as_record(payload.get("changes").unwrap_or(&Value::Null));
        let status = if payload.get("operation").and_then(Value::as_str) == Some("DISABLE") {
            "DISABLED".to_owned()
        } else {
            match changes.get("status") {
                None => adapter.status.clone(),
                Some(value) => js_string(value),
            }
        };
        if status != "ACTIVE" && status != "DISABLED" {
            return Err(GovExecError::invalid(
                "FILING_ADAPTER_STATUS_INVALID",
                "The filing adapter status is not valid",
            ));
        }
        let mut assignments: Vec<(&'static str, AdapterValue)> =
            vec![("status", AdapterValue::Status(status.clone()))];
        for (key, column) in [
            ("name", "name"),
            ("authority", "authority"),
            ("endpointUrl", "endpoint_url"),
            ("authHeaderName", "auth_header_name"),
        ] {
            if let Some(value) = changes.get(key) {
                assignments.push((
                    column,
                    AdapterValue::Text(match value {
                        Value::Null => None,
                        other => Some(js_string(other)),
                    }),
                ));
            }
        }
        if let Some(value) = changes.get("kind") {
            let kind = js_string(value);
            if kind != "MANUAL" && kind != "HTTP" {
                return Err(GovExecError::invalid(
                    "FILING_ADAPTER_KIND_INVALID",
                    "The filing adapter kind is not valid",
                ));
            }
            assignments.push(("kind", AdapterValue::Kind(kind)));
        }
        if let Some(value) = changes.get("timeoutSeconds") {
            let timeout = js_number(value).filter(|number| number.fract() == 0.0);
            let Some(timeout) = timeout.filter(|number| (5.0..=120.0).contains(number)) else {
                return Err(GovExecError::invalid(
                    "FILING_ADAPTER_TIMEOUT_INVALID",
                    "The filing adapter timeout is not valid",
                ));
            };
            assignments.push(("timeout_seconds", AdapterValue::Timeout(timeout as i32)));
        }
        if let Some(value) = changes.get("authSecretCiphertext") {
            assignments.push((
                "auth_secret_ciphertext",
                AdapterValue::Text(match value {
                    Value::Null => None,
                    other => Some(js_string(other)),
                }),
            ));
        }
        if let Some(value) = changes.get("configJson") {
            assignments.push(("config_json", AdapterValue::Json(value.clone())));
        }
        Ok(Self {
            status,
            assignments,
        })
    }
}

async fn execute_filing_adapter(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let adapter_id = subject_uuid(
        input,
        "FILING_ADAPTER_NOT_FOUND",
        "The filing adapter does not exist",
    )?;
    let adapter = sqlx::query_as::<_, FilingAdapterSnapshot>(
        "SELECT name, kind::text AS kind, status::text AS status
           FROM external_filing_adapters WHERE id = $1::uuid",
    )
    .bind(adapter_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(adapter) = adapter else {
        return Err(GovExecError::not_found(
            "FILING_ADAPTER_NOT_FOUND",
            "The filing adapter does not exist",
        ));
    };
    let payload = as_record(&input.approval.payload_diff_json);
    let patch = FilingAdapterPatch::from_payload(payload, &adapter)?;

    let assignments: Vec<(&str, BoundValue)> = patch
        .assignments
        .iter()
        .map(|(column, value)| {
            let bound = match value {
                AdapterValue::Text(text) => BoundValue::Text(text.clone()),
                AdapterValue::Kind(kind) => {
                    BoundValue::Enum(Some(kind.clone()), "FilingAdapterKind")
                }
                AdapterValue::Status(status) => {
                    BoundValue::Enum(Some(status.clone()), "FilingAdapterStatus")
                }
                AdapterValue::Timeout(seconds) => BoundValue::Int(Some(*seconds)),
                AdapterValue::Json(json) => BoundValue::Json(Some(json.clone())),
            };
            (*column, bound)
        })
        .collect();
    let mut builder: QueryBuilder<Postgres> =
        QueryBuilder::new("UPDATE external_filing_adapters SET ");
    push_assignments(&mut builder, &assignments);
    builder.push(", updated_at = ");
    builder.push_bind(input.now.naive_utc());
    builder.push(" WHERE id = ");
    builder.push_bind(adapter_id);
    builder.build().execute(&mut *connection).await?;

    let updated = sqlx::query(
        "SELECT name, status::text AS status, kind::text AS kind, endpoint_url, auth_header_name
           FROM external_filing_adapters WHERE id = $1::uuid",
    )
    .bind(adapter_id)
    .fetch_one(&mut *connection)
    .await?;
    let name: String = updated.try_get("name")?;
    let status: String = updated.try_get("status")?;
    let kind: String = updated.try_get("kind")?;
    let endpoint_url: Option<String> = updated.try_get("endpoint_url")?;
    let auth_header_name: Option<String> = updated.try_get("auth_header_name")?;
    write_audit(
        connection,
        input,
        "FILING_ADAPTER_APPROVED",
        "EXTERNAL_FILING_ADAPTER",
        &adapter_id.to_string(),
        json!({
            "name": adapter.name,
            "status": adapter.status,
            "kind": adapter.kind,
        }),
        json!({
            "name": name,
            "status": status,
            "kind": kind,
            "endpointUrl": endpoint_url,
            "authHeaderName": auth_header_name,
        }),
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult::executed(adapter_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// shared helpers
// ---------------------------------------------------------------------------------------------

/// A UUID subject id, reported as the subject's `*_NOT_FOUND` code when it is malformed.
fn subject_uuid(
    input: &ExecutionInput<'_>,
    code: &str,
    message: &str,
) -> Result<Uuid, GovExecError> {
    Uuid::parse_str(&input.approval.subject_id).map_err(|_| GovExecError::not_found(code, message))
}

/// `String(value)` for the scalar cases an approval payload can carry.
#[must_use]
pub(crate) fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                integer.to_string()
            } else if let Some(integer) = number.as_u64() {
                integer.to_string()
            } else if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 && float.abs() < 1e21 {
                    format!("{float:.0}")
                } else {
                    float.to_string()
                }
            } else {
                number.to_string()
            }
        }
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// `Number(value)`, `None` for JavaScript `NaN`.
#[must_use]
fn js_number(value: &Value) -> Option<f64> {
    match value {
        Value::Null => Some(0.0),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        Value::Array(items) => match items.as_slice() {
            [] => Some(0.0),
            [single] => js_number(single),
            _ => None,
        },
        Value::Object(_) => None,
    }
}

/// JavaScript truthiness of a JSON value.
#[must_use]
fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|value| value != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Parse an ISO instant the way `new Date(string)` accepts one.
fn parse_instant(value: &str) -> Option<NaiveDateTime> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value.trim()) {
        return Some(parsed.with_timezone(&Utc).naive_utc());
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(value.trim(), format) {
            return Some(parsed);
        }
    }
    chrono::NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> AmlRuleSnapshot {
        AmlRuleSnapshot {
            code: "STRUCTURING".to_owned(),
            name: "Structuring".to_owned(),
            rule_type: "STRUCTURING".to_owned(),
            scope: json!({ "currency": "LYD" }),
            params: json!({ "threshold": 10000 }),
            action: "HOLD".to_owned(),
            base_severity: "HIGH".to_owned(),
            active: false,
            version: 3,
        }
    }

    #[test]
    fn aml_rule_update_keeps_undefined_fields_and_bumps_only_an_active_version() {
        let now = "2026-11-29T10:00:00Z"
            .parse::<DateTime<Utc>>()
            .expect("date");
        let inactive = aml_rule_update(&Map::new(), &rule(), now);
        assert_eq!(inactive.code, "STRUCTURING");
        assert_eq!(inactive.version, 3);
        assert_eq!(inactive.effective_from, now.naive_utc());

        let mut active = rule();
        active.active = true;
        let payload = json!({
            "code": "STRUCTURING_2",
            "name": "Structuring v2",
            "ruleType": "CUMULATIVE_WINDOW",
            "scope": { "currency": "USD" },
            "action": "BLOCK",
            "baseSeverity": "CRITICAL",
            "effectiveFrom": "2026-12-01T00:00:00.000Z",
        });
        let update = aml_rule_update(as_record(&payload), &active, now);
        assert_eq!(update.code, "STRUCTURING_2");
        assert_eq!(update.rule_type, "CUMULATIVE_WINDOW");
        assert_eq!(update.scope, json!({ "currency": "USD" }));
        assert_eq!(update.params, json!({ "threshold": 10000 }));
        assert_eq!(update.action, "BLOCK");
        assert_eq!(update.base_severity, "CRITICAL");
        assert_eq!(update.version, 4);
        assert_eq!(
            update.effective_from,
            "2026-12-01T00:00:00"
                .parse::<NaiveDateTime>()
                .expect("date")
        );
    }

    #[test]
    fn aml_rule_update_matches_the_typescript_null_fallbacks() {
        let now = "2026-11-29T10:00:00Z"
            .parse::<DateTime<Utc>>()
            .expect("date");
        let payload = json!({
            "code": null,
            "ruleType": null,
            "scope": null,
            "effectiveFrom": "not-a-date",
        });
        let update = aml_rule_update(as_record(&payload), &rule(), now);
        // `??` falls back on null; `=== undefined` turns a JSON null into "null".
        assert_eq!(update.code, "STRUCTURING");
        assert_eq!(update.rule_type, "null");
        assert_eq!(update.scope, rule().scope);
        assert_eq!(update.effective_from, now.naive_utc());
        // A non-string effectiveFrom is ignored (`typeof raw === "string"`).
        let numeric = aml_rule_update(as_record(&json!({ "effectiveFrom": 123 })), &rule(), now);
        assert_eq!(numeric.effective_from, now.naive_utc());
    }

    #[test]
    fn javascript_strings_and_truthiness() {
        assert_eq!(js_string(&Value::Null), "null");
        assert_eq!(js_string(&json!(true)), "true");
        assert_eq!(js_string(&json!(1.0)), "1");
        assert_eq!(js_string(&json!(12.5)), "12.5");
        assert_eq!(js_string(&json!([1, null, 3])), "1,,3");
        assert_eq!(js_string(&json!({ "a": 1 })), "[object Object]");
        assert!(!js_truthy(&json!("")));
        assert!(!js_truthy(&json!(0)));
        assert!(js_truthy(&json!([])));
        assert!(js_truthy(&json!({})));
    }

    #[test]
    fn the_report_payload_hash_must_be_a_matching_string() {
        assert!(!string_is_stale(None, "abc"));
        assert!(!string_is_stale(Some(&Value::Null), "abc"));
        assert!(!string_is_stale(Some(&json!(7)), "abc"));
        assert!(!string_is_stale(Some(&json!("abc")), "abc"));
        assert!(string_is_stale(Some(&json!("def")), "abc"));
    }

    #[test]
    fn stale_hashes_only_apply_to_a_truthy_payload_value() {
        assert!(!hash_is_stale(None, Some("abc")));
        assert!(!hash_is_stale(Some(&Value::Null), Some("abc")));
        assert!(!hash_is_stale(Some(&json!("")), Some("abc")));
        assert!(!hash_is_stale(Some(&json!("abc")), Some("abc")));
        assert!(hash_is_stale(Some(&json!("def")), Some("abc")));
        assert!(hash_is_stale(Some(&json!("def")), None));
    }

    #[test]
    fn default_binding_prefers_the_payload_and_falls_back_to_the_schema() {
        let schema = RegulatorySchemaSnapshot {
            id: Uuid::nil(),
            status: "PENDING_APPROVAL".to_owned(),
            authority: "CBL".to_owned(),
            schema_code: "PSP-M".to_owned(),
            report_type: "PSP_MONTHLY".to_owned(),
            report_code: "PSP-M".to_owned(),
            format: "XLSX".to_owned(),
            version: 2,
            definition_sha256: None,
            mapping_sha256: None,
        };
        let fallback = default_binding(&Map::new(), &schema);
        assert_eq!(
            fallback,
            DefaultBinding {
                authority: "CBL".to_owned(),
                report_type: "PSP_MONTHLY".to_owned(),
                report_code: "PSP-M".to_owned(),
                format: "XLSX".to_owned(),
            }
        );
        let payload = json!({
            "defaultBinding": { "authority": "CBL", "reportType": "AML_QUARTERLY", "format": "XML" }
        });
        let bound = default_binding(as_record(&payload), &schema);
        assert_eq!(bound.report_type, "AML_QUARTERLY");
        assert_eq!(bound.format, "XML");
        assert_eq!(bound.report_code, "PSP-M");
    }

    #[test]
    fn requested_bindings_reads_only_a_json_array() {
        let payload = json!({
            "bindings": [
                { "format": "XML", "schemaId": "11111111-1111-4111-8111-111111111111" },
                { "format": "XLSX" },
                "ignored",
            ]
        });
        let bindings = requested_bindings(as_record(&payload));
        assert_eq!(bindings.len(), 3);
        assert_eq!(bindings[0].0, "XML");
        assert_eq!(bindings[1].1, "");
        assert_eq!(bindings[2], (String::new(), String::new()));
        assert!(requested_bindings(as_record(&json!({ "bindings": "x" }))).is_empty());
    }

    fn adapter() -> FilingAdapterSnapshot {
        FilingAdapterSnapshot {
            name: "CBL portal".to_owned(),
            kind: "MANUAL".to_owned(),
            status: "ACTIVE".to_owned(),
        }
    }

    #[test]
    fn filing_adapter_patch_validates_status_kind_and_timeout() {
        let payload = json!({
            "changes": {
                "name": "CBL portal v2",
                "endpointUrl": null,
                "kind": "HTTP",
                "timeoutSeconds": "45",
                "configJson": null,
            }
        });
        let patch =
            FilingAdapterPatch::from_payload(as_record(&payload), &adapter()).expect("patch");
        assert_eq!(patch.status, "ACTIVE");
        assert!(patch
            .assignments
            .contains(&("status", AdapterValue::Status("ACTIVE".to_owned()))));
        assert!(patch
            .assignments
            .contains(&("timeout_seconds", AdapterValue::Timeout(45))));
        assert!(patch
            .assignments
            .contains(&("endpoint_url", AdapterValue::Text(None))));
        assert!(patch
            .assignments
            .contains(&("config_json", AdapterValue::Json(Value::Null))));

        let disabled = json!({ "operation": "DISABLE" });
        let patch =
            FilingAdapterPatch::from_payload(as_record(&disabled), &adapter()).expect("patch");
        assert_eq!(patch.status, "DISABLED");

        let bad_status = json!({ "changes": { "status": "PAUSED" } });
        assert_eq!(
            FilingAdapterPatch::from_payload(as_record(&bad_status), &adapter())
                .expect_err("status")
                .code,
            "FILING_ADAPTER_STATUS_INVALID"
        );
        let bad_kind = json!({ "changes": { "kind": "SFTP" } });
        assert_eq!(
            FilingAdapterPatch::from_payload(as_record(&bad_kind), &adapter())
                .expect_err("kind")
                .code,
            "FILING_ADAPTER_KIND_INVALID"
        );
        for timeout in [json!(4), json!(121), json!(5.5), json!("abc")] {
            let bad_timeout = json!({ "changes": { "timeoutSeconds": timeout } });
            assert_eq!(
                FilingAdapterPatch::from_payload(as_record(&bad_timeout), &adapter())
                    .expect_err("timeout")
                    .code,
                "FILING_ADAPTER_TIMEOUT_INVALID"
            );
        }
    }
}
