//! Evolution Phase approval executors (`E-F06`): `WORKER_CONTROL`, `FEATURE_FLAG`,
//! `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING` and `CASHOUT_REQUEST`.
//!
//! Executed strictly inside the checker's transaction after maker != checker and domain checker
//! verification (`pg_gov_exec::execute_approval_subject`).
//!
//! Cash-out executions write the same audit actions and rejection reason as the admin
//! `POST /internal/admin/cashouts/:id/process` route (`CASHOUT_EXECUTED` / `CASHOUT_REJECTED`,
//! entity type `CASHOUT_REQUEST`), so audit filters and reports see one vocabulary.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use pg_domain_ledger::{AccountType, LedgerScenario};
use pg_ledger::{PostContext, PostOptions};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::common::{
    money_fixed_4, payload_bool, payload_i64, payload_string, ExecutionInput, GovExecError,
    GovExecResult,
};
use crate::finance::{net_commission_before_cashout, CashoutNettingInput};
use crate::support::{enqueue_outbox, write_audit};
use crate::templates::{build_ledger_template, TemplateInput};

/// The unresolved AML case statuses that block a cash-out payout.
///
/// Kept local (identical to `AML_OPEN_STATUSES` in
/// `bins/core-rs/src/routes/admin_writes/finance.rs`) so this crate does not depend on a binary
/// route module. `IN_REVIEW`, `FROZEN` and `ESCALATED_STR` all block a payout: the previous
/// executor checked `UNDER_REVIEW`, which is not an `AmlCaseStatus` value, and therefore paid out
/// while a case was under review, frozen or escalated.
pub const AML_OPEN_STATUSES: [&str; 5] = [
    "OPEN",
    "IN_REVIEW",
    "PENDING_CHECKER",
    "FROZEN",
    "ESCALATED_STR",
];

/// Dispatch one Evolution approval subject inside the checker's transaction.
pub async fn execute(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    subject_type: &str,
) -> Result<GovExecResult, GovExecError> {
    match subject_type {
        "WORKER_CONTROL" => execute_worker_control(connection, input).await,
        "FEATURE_FLAG" => execute_feature_flag(connection, input).await,
        "CONFIG_DEFINITION_OVERRIDE" => execute_config_override(connection, input).await,
        "PLATFORM_SETTING" => execute_platform_setting(connection, input).await,
        "CASHOUT_REQUEST" => execute_cashout_request(connection, input).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )),
    }
}

/// One `worker_controls` row state: the fields a `WORKER_CONTROL` approval can change.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WorkerControlState {
    enabled: bool,
    interval_ms: i32,
    batch_size: i32,
    concurrency: i32,
    dry_run: bool,
    paused_until: Option<DateTime<Utc>>,
}

impl WorkerControlState {
    const DEFAULTS: Self = Self {
        enabled: true,
        interval_ms: 5000,
        batch_size: 100,
        concurrency: 1,
        dry_run: false,
        paused_until: None,
    };

    fn to_json(self, name: &str, version: i32) -> Value {
        json!({
            "name": name,
            "enabled": self.enabled,
            "intervalMs": self.interval_ms,
            "batchSize": self.batch_size,
            "concurrency": self.concurrency,
            "dryRun": self.dry_run,
            "pausedUntil": self.paused_until,
            "version": version,
        })
    }
}

/// Merge a worker-control approval payload over the current row.
///
/// `pausedUntil: null` clears the pause; an empty string also clears it; an invalid non-empty
/// timestamp preserves the current pause rather than silently un-pausing a worker.
fn desired_worker_control(payload: &Value, current: &WorkerControlState) -> WorkerControlState {
    let paused_until = match payload.get("pausedUntil") {
        Some(Value::Null) => None,
        Some(Value::String(raw)) if raw.trim().is_empty() => None,
        Some(Value::String(raw)) => DateTime::parse_from_rfc3339(raw.trim())
            .map(|value| value.with_timezone(&Utc))
            .ok()
            .or(current.paused_until),
        _ => current.paused_until,
    };
    WorkerControlState {
        enabled: payload_bool(payload, "enabled").unwrap_or(current.enabled),
        interval_ms: payload_i64(payload, "intervalMs")
            .and_then(|value| i32::try_from(value).ok())
            .map(|value| value.max(100))
            .unwrap_or(current.interval_ms),
        batch_size: payload_i64(payload, "batchSize")
            .and_then(|value| i32::try_from(value).ok())
            .map(|value| value.clamp(1, 5000))
            .unwrap_or(current.batch_size),
        concurrency: payload_i64(payload, "concurrency")
            .and_then(|value| i32::try_from(value).ok())
            .map(|value| value.clamp(1, 64))
            .unwrap_or(current.concurrency),
        dry_run: payload_bool(payload, "dryRun").unwrap_or(current.dry_run),
        paused_until,
    }
}

/// Whether a row already stamped with `current_approval` was written by this approval (a replay).
fn is_approval_replay(current_approval: Option<Uuid>, approval_id: Uuid) -> bool {
    current_approval == Some(approval_id)
}

/// Apply an approved `WORKER_CONTROL` change.
///
/// The row name is applied **verbatim** from the payload (falling back to the approval subject id):
/// the executor never rewrites it to a kebab/camel spelling, so whichever name the runtime reads is
/// the name that must be proposed. A replay of the same approval (the row already carries its id)
/// is an idempotent no-op.
async fn execute_worker_control(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let payload = &input.approval.payload_diff_json;
    let worker_name =
        payload_string(payload, "name").unwrap_or_else(|| input.approval.subject_id.clone());
    if worker_name.trim().is_empty() {
        return Err(GovExecError::new(
            400,
            "WORKER_NAME_REQUIRED",
            "Worker control approval requires a worker name",
        ));
    }

    let existing = sqlx::query(
        "SELECT name, enabled, interval_ms, batch_size, concurrency, dry_run, paused_until,
                version, approval_request_id
           FROM worker_controls
          WHERE name = $1
          FOR UPDATE",
    )
    .bind(worker_name.as_str())
    .fetch_optional(&mut *connection)
    .await?;

    let (before_json, current, cur_version, cur_approval) = match existing {
        Some(row) => {
            let state = WorkerControlState {
                enabled: row.try_get("enabled")?,
                interval_ms: row.try_get("interval_ms")?,
                batch_size: row.try_get("batch_size")?,
                concurrency: row.try_get("concurrency")?,
                dry_run: row.try_get("dry_run")?,
                paused_until: row.try_get("paused_until")?,
            };
            let version: i32 = row.try_get("version")?;
            (
                state.to_json(&worker_name, version),
                state,
                version,
                row.try_get::<Option<Uuid>, _>("approval_request_id")?,
            )
        }
        None => (json!(null), WorkerControlState::DEFAULTS, 0, None),
    };

    // Replaying this approval must not bump the version again (the approval route claims the
    // request before executing, but imported/backfilled approvals can be replayed).
    if is_approval_replay(cur_approval, input.approval.id) {
        return Ok(GovExecResult::executed_idempotent(worker_name));
    }

    let desired = desired_worker_control(payload, &current);
    let next_version = cur_version.saturating_add(1);
    let checker_uuid = input.checker_uuid()?;

    sqlx::query(
        "INSERT INTO worker_controls (
            name, enabled, interval_ms, batch_size, concurrency, dry_run, paused_until,
            version, updated_by, approval_request_id, updated_at
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::uuid, $10::uuid, $11)
        ON CONFLICT (name) DO UPDATE SET
            enabled = EXCLUDED.enabled,
            interval_ms = EXCLUDED.interval_ms,
            batch_size = EXCLUDED.batch_size,
            concurrency = EXCLUDED.concurrency,
            dry_run = EXCLUDED.dry_run,
            paused_until = EXCLUDED.paused_until,
            version = EXCLUDED.version,
            updated_by = EXCLUDED.updated_by,
            approval_request_id = EXCLUDED.approval_request_id,
            updated_at = EXCLUDED.updated_at",
    )
    .bind(worker_name.as_str())
    .bind(desired.enabled)
    .bind(desired.interval_ms)
    .bind(desired.batch_size)
    .bind(desired.concurrency)
    .bind(desired.dry_run)
    .bind(desired.paused_until)
    .bind(next_version)
    .bind(checker_uuid)
    .bind(input.approval.id)
    .bind(input.now)
    .execute(&mut *connection)
    .await?;

    let after_json = desired.to_json(&worker_name, next_version);

    write_audit(
        connection,
        input,
        "WORKER_CONTROL_UPDATED",
        "WorkerControl",
        &worker_name,
        before_json,
        after_json,
        Some(input.approval.id),
    )
    .await?;

    Ok(GovExecResult::executed(worker_name))
}

/// One `feature_flags` row state.
#[derive(Debug, Clone, PartialEq)]
struct FeatureFlagState {
    description: String,
    enabled: bool,
    rules_json: Value,
}

/// Merge a `FEATURE_FLAG` approval payload over the current row.
fn desired_feature_flag(payload: &Value, current: &FeatureFlagState) -> FeatureFlagState {
    let description =
        payload_string(payload, "description").unwrap_or_else(|| current.description.clone());
    FeatureFlagState {
        description,
        enabled: payload_bool(payload, "enabled").unwrap_or(current.enabled),
        rules_json: payload
            .get("rules")
            .or_else(|| payload.get("rulesJson"))
            .cloned()
            .unwrap_or_else(|| current.rules_json.clone()),
    }
}

/// Apply an approved `FEATURE_FLAG` change.
///
/// `feature_flags` has no `approval_request_id` column, so idempotency is value-based: when the
/// approval asks for the state the row already holds (a replay or a no-op proposal), the executor
/// returns an idempotent success without bumping the version or writing a second audit row.
async fn execute_feature_flag(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let payload = &input.approval.payload_diff_json;
    let key = payload_string(payload, "key").unwrap_or_else(|| input.approval.subject_id.clone());
    if key.trim().is_empty() {
        return Err(GovExecError::new(
            400,
            "FEATURE_FLAG_KEY_REQUIRED",
            "Feature flag approval requires a flag key",
        ));
    }

    let existing = sqlx::query(
        "SELECT description, enabled, rules_json, version
           FROM feature_flags
          WHERE key = $1
          FOR UPDATE",
    )
    .bind(key.as_str())
    .fetch_optional(&mut *connection)
    .await?;

    let (before_json, current, cur_version, row_exists) = match existing {
        Some(row) => {
            let state = FeatureFlagState {
                description: row.try_get("description")?,
                enabled: row.try_get("enabled")?,
                rules_json: row.try_get("rules_json")?,
            };
            let version: i32 = row.try_get("version")?;
            (
                json!({
                    "key": key,
                    "description": state.description,
                    "enabled": state.enabled,
                    "rules": state.rules_json,
                    "version": version,
                }),
                state,
                version,
                true,
            )
        }
        None => (
            json!(null),
            FeatureFlagState {
                description: key.clone(),
                enabled: false,
                rules_json: json!({}),
            },
            0,
            false,
        ),
    };

    let desired = desired_feature_flag(payload, &current);
    if row_exists && desired == current {
        return Ok(GovExecResult::executed_idempotent(key));
    }

    let next_version = cur_version.saturating_add(1);
    let checker_uuid = input.checker_uuid()?;

    sqlx::query(
        "INSERT INTO feature_flags (
            key, description, enabled, rules_json, version, updated_by, updated_at
        ) VALUES ($1, $2, $3, $4::jsonb, $5, $6::uuid, $7)
        ON CONFLICT (key) DO UPDATE SET
            description = EXCLUDED.description,
            enabled = EXCLUDED.enabled,
            rules_json = EXCLUDED.rules_json,
            version = EXCLUDED.version,
            updated_by = EXCLUDED.updated_by,
            updated_at = EXCLUDED.updated_at",
    )
    .bind(key.as_str())
    .bind(desired.description.as_str())
    .bind(desired.enabled)
    .bind(desired.rules_json.clone())
    .bind(next_version)
    .bind(checker_uuid)
    .bind(input.now)
    .execute(&mut *connection)
    .await?;

    let after_json = json!({
        "key": key,
        "description": desired.description,
        "enabled": desired.enabled,
        "rules": desired.rules_json,
        "version": next_version,
    });

    write_audit(
        connection,
        input,
        "FEATURE_FLAG_UPDATED",
        "FeatureFlag",
        &key,
        before_json,
        after_json,
        Some(input.approval.id),
    )
    .await?;

    Ok(GovExecResult::executed(key))
}

/// The parsed `CONFIG_DEFINITION_OVERRIDE` approval payload.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigOverrideChange {
    pub key: String,
    pub scope_type: String,
    pub scope_id: String,
    pub value: Value,
    pub effective_from: Option<DateTime<Utc>>,
    pub effective_to: Option<DateTime<Utc>>,
}

impl ConfigOverrideChange {
    /// The legacy `scope` column (`PLATFORM`, or `TYPE:id` for a scoped row), matching
    /// `PUT /internal/admin/config/:key`.
    #[must_use]
    pub fn scope_column(&self) -> String {
        if self.scope_id.is_empty() {
            self.scope_type.clone()
        } else {
            format!("{}:{}", self.scope_type, self.scope_id)
        }
    }
}

/// Parse an optional ISO-8601 instant: RFC 3339, a naive timestamp, or a date-only value.
fn parse_optional_instant(
    payload: &Value,
    key: &str,
) -> Result<Option<DateTime<Utc>>, GovExecError> {
    let raw = match payload.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(raw)) => raw.trim(),
        Some(_) => {
            return Err(GovExecError::invalid(
                "CONFIG_EFFECTIVE_DATE_INVALID",
                format!("{key} must be an ISO-8601 timestamp"),
            ))
        }
    };
    if raw.is_empty() {
        return Ok(None);
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Ok(Some(parsed.with_timezone(&Utc)));
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(raw, format) {
            return Ok(Some(parsed.and_utc()));
        }
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Ok(date.and_hms_opt(0, 0, 0).map(|value| value.and_utc()));
    }
    Err(GovExecError::invalid(
        "CONFIG_EFFECTIVE_DATE_INVALID",
        format!("{key} must be an ISO-8601 timestamp"),
    ))
}

/// Parse a `CONFIG_DEFINITION_OVERRIDE` approval:
/// `{key?, scopeType?, scopeId?, value, effectiveFrom?, effectiveTo?}`.
///
/// The subject id may be `key` or `TYPE:id`; `key` defaults to the subject when it is not a
/// composite scope.
pub fn parse_config_override_change(
    subject_id: &str,
    payload: &Value,
) -> Result<ConfigOverrideChange, GovExecError> {
    let (subject_scope_type, subject_scope_id) = subject_id
        .split_once(':')
        .map(|(scope_type, scope_id)| {
            let scope_type = scope_type.trim().to_ascii_uppercase();
            let scope_id = scope_id.trim().to_owned();
            (Some(scope_type), Some(scope_id))
        })
        .unwrap_or((None, None));
    let key = payload_string(payload, "key")
        .unwrap_or_else(|| {
            if subject_id.contains(':') {
                String::new()
            } else {
                subject_id.to_owned()
            }
        })
        .trim()
        .to_owned();
    if key.is_empty() {
        return Err(GovExecError::invalid(
            "CONFIG_KEY_REQUIRED",
            "Configuration override approval requires a key",
        ));
    }
    let scope_type = payload_string(payload, "scopeType")
        .or(subject_scope_type)
        .unwrap_or_else(|| "PLATFORM".to_owned())
        .trim()
        .to_ascii_uppercase();
    let scope_id = payload_string(payload, "scopeId")
        .or(subject_scope_id)
        .unwrap_or_default()
        .trim()
        .to_owned();
    if scope_type.is_empty() || (scope_type != "PLATFORM" && scope_id.is_empty()) {
        return Err(GovExecError::invalid(
            "CONFIG_SCOPE_ID_REQUIRED",
            "A scoped configuration override requires both scopeType and scopeId",
        ));
    }
    let Some(value) = payload.get("value").cloned() else {
        return Err(GovExecError::invalid(
            "CONFIG_VALUE_REQUIRED",
            "Configuration override approval requires a JSON value",
        ));
    };
    Ok(ConfigOverrideChange {
        key,
        scope_type,
        scope_id,
        value,
        effective_from: parse_optional_instant(payload, "effectiveFrom")?,
        effective_to: parse_optional_instant(payload, "effectiveTo")?,
    })
}

/// Apply an approved configuration override.
///
/// A `ConfigDefinition` whose `requires_approval` is set can only reach this executor through an
/// approved proposal (the direct `PUT /internal/admin/config/:key` route is the unguarded path; the
/// route-side enforcement is owned by `core-rs`). The accepted payload carries the optional
/// `effectiveFrom`/`effectiveTo` window (a scheduled or temporary override), so an approval no
/// longer loses its dates when it executes. Concurrent version allocation is serialised with an
/// advisory lock; a version taken by a writer that does not take the lock is retried, and the insert
/// itself is `ON CONFLICT DO NOTHING`. A replay of the same approval (its `approval_request_id`
/// already recorded in `platform_settings`) is an idempotent success.
async fn execute_config_override(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let change = parse_config_override_change(
        &input.approval.subject_id,
        &input.approval.payload_diff_json,
    )?;

    let already: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM platform_settings WHERE approval_request_id = $1::uuid LIMIT 1",
    )
    .bind(input.approval.id)
    .fetch_optional(&mut *connection)
    .await?;
    if let Some(existing) = already {
        return Ok(GovExecResult::executed_idempotent(existing.to_string()));
    }

    // Serialise concurrent writers of the same key/scope for the version allocation.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "config_override:{}:{}:{}",
            change.key, change.scope_type, change.scope_id
        ))
        .execute(&mut *connection)
        .await?;

    let scope_col = change.scope_column();
    let now_naive = input.now.naive_utc();
    let effective_from = change
        .effective_from
        .map_or(now_naive, |value| value.naive_utc());
    let setting_id = pg_types::new_v7();
    let mut applied: Option<(Value, i32)> = None;
    for _attempt in 0..3 {
        let current = sqlx::query(
            "SELECT version, value_json
               FROM platform_settings
              WHERE key = $1 AND scope_type = $2 AND scope_id = $3
              ORDER BY version DESC
              LIMIT 1
              FOR UPDATE",
        )
        .bind(change.key.as_str())
        .bind(change.scope_type.as_str())
        .bind(change.scope_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let (before_json, next_version) = match current {
            Some(row) => {
                let version: i32 = row.try_get("version")?;
                let value: Value = row.try_get("value_json")?;
                (
                    json!({ "version": version, "value": value }),
                    version.saturating_add(1),
                )
            }
            None => (Value::Null, 1),
        };
        let result = sqlx::query(
            "INSERT INTO platform_settings (
                id, created_at, updated_at, key, scope, scope_type, scope_id,
                value_json, version, effective_from, effective_to, approval_request_id
            ) VALUES ($1::uuid, $2, $2, $3, $4, $5, $6, $7::jsonb, $8, $9, $10, $11::uuid)
            ON CONFLICT DO NOTHING",
        )
        .bind(setting_id)
        .bind(now_naive)
        .bind(change.key.as_str())
        .bind(scope_col.as_str())
        .bind(change.scope_type.as_str())
        .bind(change.scope_id.as_str())
        .bind(change.value.clone())
        .bind(next_version)
        .bind(effective_from)
        .bind(change.effective_to)
        .bind(input.approval.id)
        .execute(&mut *connection)
        .await?;
        if result.rows_affected() == 1 {
            applied = Some((before_json, next_version));
            break;
        }
        // A writer that did not take the advisory lock won this version; re-read and retry.
    }
    let Some((before_json, next_version)) = applied else {
        return Err(GovExecError::conflict(
            "CONFIG_VERSION_CONFLICT",
            "A concurrent configuration write kept the version allocation busy; retry the approval",
        ));
    };

    write_audit(
        connection,
        input,
        "CONFIG_VALUE_OVERRIDE_APPLIED",
        "PlatformSetting",
        &setting_id.to_string(),
        before_json,
        json!({
            "key": change.key,
            "scope": scope_col,
            "scopeType": change.scope_type,
            "scopeId": change.scope_id,
            "version": next_version,
            "value": change.value,
            "effectiveFrom": effective_from,
            "effectiveTo": change.effective_to,
        }),
        Some(input.approval.id),
    )
    .await?;

    Ok(GovExecResult::executed(setting_id.to_string()))
}

/// Fields of a Platform Setting value that hold a secret. These are sealed in the Vault by the
/// direct `PUT /internal/admin/settings` route and must never ride in an approval payload
/// (`payload_diff_json` is readable by every approver), so an approval carrying one is refused.
const PLATFORM_SETTING_SECRET_FIELDS: &[(&str, &[&str])] = &[
    ("communication.email", &["smtpPassword"]),
    ("communication.sms", &["webhookSecret"]),
    ("auth.google", &["clientSecret"]),
];

/// The parsed `PLATFORM_SETTING` approval payload.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformSettingChange {
    pub key: String,
    pub scope_type: String,
    pub scope_id: String,
    pub value: serde_json::Map<String, Value>,
    pub effective_from: Option<DateTime<Utc>>,
    pub effective_to: Option<DateTime<Utc>>,
}

impl PlatformSettingChange {
    /// The legacy `scope` column (`PLATFORM`, or `TYPE:id` for a scoped row).
    #[must_use]
    pub fn scope_column(&self) -> String {
        if self.scope_id.is_empty() {
            self.scope_type.clone()
        } else {
            format!("{}:{}", self.scope_type, self.scope_id)
        }
    }
}

/// Parse a `PLATFORM_SETTING` approval:
/// `{key?, scopeType?, scopeId?, value|valueJson, effectiveFrom?, effectiveTo?}` with the key
/// defaulting to the approval `subject_id`.
pub fn parse_platform_setting_change(
    subject_id: &str,
    payload: &Value,
) -> Result<PlatformSettingChange, GovExecError> {
    let key = payload_string(payload, "key")
        .unwrap_or_else(|| subject_id.to_owned())
        .trim()
        .to_owned();
    let key_ok = (2..=120).contains(&key.len())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'));
    if !key_ok {
        return Err(GovExecError::invalid(
            "PLATFORM_SETTING_KEY_INVALID",
            "The platform setting approval requires a valid key",
        ));
    }
    let value = match payload.get("value").or_else(|| payload.get("valueJson")) {
        Some(Value::Object(map)) => map.clone(),
        _ => {
            return Err(GovExecError::invalid(
                "PLATFORM_SETTING_VALUE_REQUIRED",
                "The platform setting approval requires a JSON object value",
            ))
        }
    };
    if let Some((_, fields)) = PLATFORM_SETTING_SECRET_FIELDS
        .iter()
        .find(|(secret_key, _)| *secret_key == key)
    {
        if fields.iter().any(|field| value.contains_key(*field)) {
            return Err(GovExecError::conflict(
                "PLATFORM_SETTING_SECRET_NOT_APPROVABLE",
                "Secret-bearing setting fields cannot be changed through an approval payload",
            ));
        }
    }
    let scope_type = payload_string(payload, "scopeType")
        .unwrap_or_else(|| "PLATFORM".to_owned())
        .trim()
        .to_ascii_uppercase();
    let scope_id = payload_string(payload, "scopeId")
        .unwrap_or_default()
        .trim()
        .to_owned();
    if scope_type.is_empty() || (scope_type != "PLATFORM" && scope_id.is_empty()) {
        return Err(GovExecError::invalid(
            "PLATFORM_SETTING_SCOPE_INVALID",
            "A scoped platform setting requires both scopeType and scopeId",
        ));
    }
    let effective_from = match payload.get("effectiveFrom") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(
            DateTime::parse_from_rfc3339(raw.trim())
                .map(|value| value.with_timezone(&Utc))
                .map_err(|_| {
                    GovExecError::invalid(
                        "PLATFORM_SETTING_EFFECTIVE_FROM_INVALID",
                        "effectiveFrom must be an ISO-8601 timestamp",
                    )
                })?,
        ),
        Some(_) => {
            return Err(GovExecError::invalid(
                "PLATFORM_SETTING_EFFECTIVE_FROM_INVALID",
                "effectiveFrom must be an ISO-8601 timestamp",
            ))
        }
    };
    let effective_to = match payload.get("effectiveTo") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(
            DateTime::parse_from_rfc3339(raw.trim())
                .map(|value| value.with_timezone(&Utc))
                .map_err(|_| {
                    GovExecError::invalid(
                        "PLATFORM_SETTING_EFFECTIVE_TO_INVALID",
                        "effectiveTo must be an ISO-8601 timestamp",
                    )
                })?,
        ),
        Some(_) => {
            return Err(GovExecError::invalid(
                "PLATFORM_SETTING_EFFECTIVE_TO_INVALID",
                "effectiveTo must be an ISO-8601 timestamp",
            ))
        }
    };
    Ok(PlatformSettingChange {
        key,
        scope_type,
        scope_id,
        value,
        effective_from,
        effective_to,
    })
}

/// `PLATFORM_SETTING`: append the next immutable version of the setting (same shape as
/// `PUT /internal/admin/settings`: `source = 'ADMIN'`, `version = latest + 1` for the key/scope)
/// stamped with the approval id, and the audit row, in the checker's transaction. Earlier versions
/// are never updated (the read side picks the latest effective version).
async fn execute_platform_setting(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let change = parse_platform_setting_change(
        &input.approval.subject_id,
        &input.approval.payload_diff_json,
    )?;
    let already: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM platform_settings WHERE approval_request_id = $1::uuid LIMIT 1",
    )
    .bind(input.approval.id)
    .fetch_optional(&mut *connection)
    .await?;
    if let Some(existing) = already {
        return Ok(GovExecResult::executed_idempotent(existing.to_string()));
    }
    // Serialise concurrent writers of the same key/scope for the version allocation.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "platform_settings:{}:{}:{}",
            change.key, change.scope_type, change.scope_id
        ))
        .execute(&mut *connection)
        .await?;
    let current = sqlx::query(
        "SELECT version, value_json FROM platform_settings
          WHERE key = $1 AND scope_type = $2 AND scope_id = $3
          ORDER BY version DESC
          LIMIT 1",
    )
    .bind(change.key.as_str())
    .bind(change.scope_type.as_str())
    .bind(change.scope_id.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    let (before_json, next_version) = match current {
        Some(row) => {
            let version: i32 = row.try_get("version")?;
            let value: Value = row.try_get("value_json")?;
            (
                json!({ "version": version, "value": value }),
                version.saturating_add(1),
            )
        }
        None => (Value::Null, 1),
    };
    let setting_id = pg_types::new_v7();
    let now_naive = input.now.naive_utc();
    let effective_from = change
        .effective_from
        .map_or(now_naive, |value| value.naive_utc());
    let scope_column = change.scope_column();
    sqlx::query(
        "INSERT INTO platform_settings (
            id, created_at, updated_at, key, scope, scope_type, scope_id,
            value_json, version, effective_from, effective_to, approval_request_id, source
        ) VALUES ($1::uuid, $2, $2, $3, $4, $5, $6, $7::jsonb, $8, $9, $10, $11::uuid, 'ADMIN')",
    )
    .bind(setting_id)
    .bind(now_naive)
    .bind(change.key.as_str())
    .bind(scope_column.as_str())
    .bind(change.scope_type.as_str())
    .bind(change.scope_id.as_str())
    .bind(Value::Object(change.value.clone()))
    .bind(next_version)
    .bind(effective_from)
    .bind(change.effective_to)
    .bind(input.approval.id)
    .execute(&mut *connection)
    .await?;
    write_audit(
        connection,
        input,
        "PLATFORM_SETTING_APPROVED_CHANGE_APPLIED",
        "PLATFORM_SETTING",
        &change.key,
        before_json,
        json!({
            "settingId": setting_id,
            "key": change.key,
            "scope": scope_column,
            "scopeType": change.scope_type,
            "scopeId": change.scope_id,
            "version": next_version,
            "value": Value::Object(change.value),
            "effectiveFrom": effective_from,
            "effectiveTo": change.effective_to,
        }),
        Some(input.approval.id),
    )
    .await?;
    Ok(GovExecResult::executed(setting_id.to_string()))
}

/// The executable decisions of a `CASHOUT_REQUEST` approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashoutApprovalDecision {
    /// Pay the cash-out out (`COMPLETE`).
    Complete,
    /// Reject the cash-out (`REJECTED`, legacy alias `REJECT`).
    Rejected,
}

/// Parse the `decision` / `nextState` / `nextStatus` of a cash-out approval.
///
/// Only `COMPLETE` (pay out) and `REJECTED` (legacy alias `REJECT`) are executable, compared
/// case-insensitively. A missing field means `COMPLETE` (the approval itself is the payment
/// decision). `PROCESSING` — the previous executor's default — and every unknown value are
/// refused with `409 CASHOUT_DECISION_UNSUPPORTED`, so an old, imported or seeded approval can
/// never be paid out by falling through.
pub fn parse_cashout_decision(payload: &Value) -> Result<CashoutApprovalDecision, GovExecError> {
    let mut raw = None;
    for key in ["decision", "nextState", "nextStatus"] {
        match payload.get(key) {
            None | Some(Value::Null) => continue,
            Some(Value::String(value)) => {
                raw = Some(value.trim().to_ascii_uppercase());
                break;
            }
            Some(_) => {
                return Err(GovExecError::conflict(
                    "CASHOUT_DECISION_UNSUPPORTED",
                    format!("The cash-out approval field '{key}' must be a string decision"),
                )
                .with_details(json!({ "field": key })))
            }
        }
    }
    match raw.as_deref() {
        None | Some("COMPLETE") => Ok(CashoutApprovalDecision::Complete),
        Some("REJECTED" | "REJECT") => Ok(CashoutApprovalDecision::Rejected),
        Some(other) => Err(GovExecError::conflict(
            "CASHOUT_DECISION_UNSUPPORTED",
            format!(
                "The cash-out approval decision '{other}' is not executable; only COMPLETE or REJECTED can be applied"
            ),
        )
        .with_details(json!({ "decision": other }))),
    }
}

/// The rejection reason written to the adjustment and the audit row.
///
/// Precedence: the approval payload's `rejectionReason`/`reason`, then the checker's approve note,
/// then the admin route's `No reason supplied` fallback.
fn cashout_rejection_reason(payload: &Value, notes: Option<&str>) -> String {
    ["rejectionReason", "reason"]
        .iter()
        .find_map(|key| payload.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| notes.map(str::trim).filter(|value| !value.is_empty()))
        .unwrap_or("No reason supplied")
        .to_owned()
}

/// `CASHOUT_REQUEST` executor.
///
/// **Producer note:** no request-time route creates a `CASHOUT_REQUEST` approval today. A merchant
/// cash-out (`POST /internal/merchant/cashouts`) only writes the `PENDING` row and its
/// `CASHOUT_REQUESTED` audit; the production decision path is the admin
/// `POST /internal/admin/cashouts/:id/process` route (`cashout:review`), where the staff reviewer is
/// by construction a different user from the merchant requester. This executor (and the
/// `CASHOUT_REQUEST` branch of the approval reject route) handles a `CASHOUT_REQUEST` approval when
/// one exists (seeded, imported or created by a future producer). A payout of an already
/// `COMPLETE`/`SUBTRACTED` cash-out is skipped as idempotent, and so is a rejection of an already
/// `REJECTED` one; any other terminal state is a conflict.
async fn execute_cashout_request(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let cashout_id = Uuid::parse_str(input.approval.subject_id.trim()).map_err(|_| {
        GovExecError::new(
            404,
            "CASHOUT_NOT_FOUND",
            "The cashout request identifier is invalid",
        )
    })?;
    let row = sqlx::query(
        "SELECT c.id, c.state::text AS state, c.merchant_id, c.wallet_id,
                c.amount::text AS amount, w.gl_account_id,
                w.currency::text AS currency, w.status::text AS wallet_status
           FROM cashout_requests c
           INNER JOIN wallets w ON w.id = c.wallet_id
          WHERE c.id = $1::uuid
          FOR UPDATE OF c",
    )
    .bind(cashout_id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| GovExecError::new(404, "CASHOUT_NOT_FOUND", "Cashout request not found"))?;

    let state: String = row.try_get("state")?;
    let merchant_id: Uuid = row.try_get("merchant_id")?;
    let wallet_id: Uuid = row.try_get("wallet_id")?;
    let wallet_gl_account_id: Uuid = row.try_get("gl_account_id")?;
    let currency: String = row.try_get::<String, _>("currency")?.trim().to_owned();
    let wallet_status: String = row.try_get("wallet_status")?;
    let amount_text: String = row.try_get("amount")?;
    let amount = Decimal::from_str(&amount_text).unwrap_or_default();
    if amount <= Decimal::ZERO {
        return Err(GovExecError::invalid(
            "CASHOUT_AMOUNT_INVALID",
            "The cash-out amount must be greater than zero",
        ));
    }

    let decision = parse_cashout_decision(&input.approval.payload_diff_json)?;

    if decision == CashoutApprovalDecision::Rejected {
        if state == "REJECTED" {
            return Ok(GovExecResult::skipped_idempotent(
                cashout_id.to_string(),
                "CASHOUT_ALREADY_REJECTED",
            ));
        }
        if state != "PENDING" && state != "PROCESSING" {
            return Err(GovExecError::conflict(
                "CASHOUT_STATE_INVALID",
                format!("Cashout request cannot transition from {state}"),
            ));
        }
        let now_naive = input.now.naive_utc();
        sqlx::query(
            "UPDATE cashout_requests
                SET state = 'REJECTED'::\"CashoutState\", updated_at = $2
              WHERE id = $1::uuid",
        )
        .bind(cashout_id)
        .bind(now_naive)
        .execute(&mut *connection)
        .await?;

        let reason_text = cashout_rejection_reason(&input.approval.payload_diff_json, input.notes);
        let adjustment_id = pg_types::new_v7();
        let reason: String = format!("Cash-out rejected for request {cashout_id}: {reason_text}")
            .chars()
            .take(1000)
            .collect();
        sqlx::query(
            "INSERT INTO adjustments
                (id, created_at, updated_at, type, target_gl_account_id, drafted_by_system,
                 amount, reverse_commission, reason, state)
             VALUES ($1::uuid, $2, $2, 'CASHOUT_SUBTRACTION'::\"AdjustmentType\", $3::uuid,
                     false, $4, false, $5, 'REJECTED'::\"AdjustmentState\")",
        )
        .bind(adjustment_id)
        .bind(now_naive)
        .bind(wallet_gl_account_id)
        .bind(amount)
        .bind(&reason)
        .execute(&mut *connection)
        .await?;

        sqlx::query(
            "UPDATE cashout_requests SET adjustment_id = $2::uuid, updated_at = $3
              WHERE id = $1::uuid",
        )
        .bind(cashout_id)
        .bind(adjustment_id)
        .bind(now_naive)
        .execute(&mut *connection)
        .await?;

        let event_payload = json!({
            "cashoutId": cashout_id,
            "walletId": wallet_id,
            "amount": money_fixed_4(amount),
            "currency": currency,
            "state": "REJECTED",
            "occurredAt": input.now.to_rfc3339(),
        });
        enqueue_outbox(
            connection,
            "cashout.failed",
            "CASHOUT_REQUEST",
            &cashout_id.to_string(),
            Some(merchant_id),
            event_payload,
        )
        .await?;
        // `merchant_events` is written by the outbox webhook fan-out (pg-workers
        // `webhook_fanout`) from the outbox row above: it is the single source of the pullable
        // cashout event, so no second (and tx-poisoning) insert happens here.
        write_audit(
            connection,
            input,
            "CASHOUT_REJECTED",
            "CASHOUT_REQUEST",
            &cashout_id.to_string(),
            json!({ "state": state }),
            json!({
                "state": "REJECTED",
                "reason": reason_text,
                "releasedAmount": money_fixed_4(amount),
                "adjustmentId": adjustment_id,
            }),
            Some(input.approval.id),
        )
        .await?;
        return Ok(GovExecResult::executed(cashout_id.to_string()));
    }

    if state == "COMPLETE" || state == "SUBTRACTED" {
        return Ok(GovExecResult::skipped_idempotent(
            cashout_id.to_string(),
            format!("CASHOUT_ALREADY_{state}"),
        ));
    }
    if state != "PENDING" && state != "PROCESSING" {
        return Err(GovExecError::conflict(
            "CASHOUT_STATE_INVALID",
            format!("Cashout request cannot transition from {state}"),
        ));
    }
    if wallet_status != "ACTIVE" {
        return Err(GovExecError::conflict(
            "WALLET_NOT_ACTIVE",
            "Cash-outs can only be paid from an active wallet",
        )
        .with_details(json!({ "walletStatus": wallet_status })));
    }
    let merchant_status: Option<String> =
        sqlx::query_scalar("SELECT status::text FROM merchants WHERE id = $1::uuid")
            .bind(merchant_id)
            .fetch_optional(&mut *connection)
            .await?;
    if merchant_status.as_deref() != Some("ACTIVE") {
        return Err(GovExecError::conflict(
            "MERCHANT_NOT_ACTIVE",
            "Cash-outs can only be paid for an active merchant",
        ));
    }
    let aml_statuses: Vec<String> = AML_OPEN_STATUSES
        .iter()
        .map(|status| (*status).to_owned())
        .collect();
    let open_aml_case: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM aml_cases
          WHERE subject_type::text = 'MERCHANT' AND subject_id = $1
            AND status::text = ANY($2::text[])
          LIMIT 1",
    )
    .bind(merchant_id.to_string())
    .bind(aml_statuses)
    .fetch_optional(&mut *connection)
    .await?;
    if let Some(aml_case_id) = open_aml_case {
        return Err(GovExecError::conflict(
            "CASHOUT_AML_HOLD",
            "Cash-outs are blocked while an AML case is open",
        )
        .with_details(json!({ "cashoutId": cashout_id, "amlCaseId": aml_case_id })));
    }

    let now_naive = input.now.naive_utc();
    sqlx::query(
        "UPDATE cashout_requests SET state = 'PROCESSING'::\"CashoutState\", updated_at = $2
          WHERE id = $1::uuid",
    )
    .bind(cashout_id)
    .bind(now_naive)
    .execute(&mut *connection)
    .await?;

    let mut template = build_ledger_template(
        LedgerScenario::Cashout,
        &TemplateInput::amount(amount),
        &currency,
    )?;
    template.ref_id = cashout_id.to_string();
    let mut accounts = HashMap::new();
    accounts.insert(AccountType::MerchantWallet, wallet_gl_account_id);
    let context = PostContext {
        accounts,
        merchant_id: Some(merchant_id.to_string()),
        gateway_id: None,
        credential_set_id: None,
        env: None,
        currency: Some(currency.clone()),
    };

    let netting_enabled = !matches!(
        std::env::var("COMMISSION_NETTING_AT_CASHOUT")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("false" | "0" | "no")
    );
    let netting_dry = !matches!(
        std::env::var("COMMISSION_NETTING_DRY_RUN")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("false" | "0" | "no")
    );
    let netting = net_commission_before_cashout(
        connection,
        (&template, &context),
        &CashoutNettingInput {
            merchant_id,
            wallet_id,
            wallet_gl_account_id,
            currency: currency.clone(),
            cashout_id,
        },
        netting_enabled,
        netting_dry,
        input.audit.audit_outbox_enabled,
    )
    .await?;
    if netting.wallet_balance < amount || netting.available_after_netting() < amount {
        return Err(GovExecError::conflict(
            "CASHOUT_INSUFFICIENT_BALANCE",
            "The wallet balance does not cover this cash-out",
        )
        .with_details(json!({
            "cashoutId": cashout_id,
            "balance": money_fixed_4(netting.available_after_netting()),
            "amount": money_fixed_4(amount),
        })));
    }

    let adjustment_id = pg_types::new_v7();
    let adjustment_reason: String = format!("Cash-out execution for request {cashout_id}")
        .chars()
        .take(1000)
        .collect();
    sqlx::query(
        "INSERT INTO adjustments
            (id, created_at, updated_at, type, target_gl_account_id, drafted_by_system,
             amount, reverse_commission, reason, state)
         VALUES ($1::uuid, $2, $2, 'CASHOUT_SUBTRACTION'::\"AdjustmentType\", $3::uuid,
                 false, $4, false, $5, 'PENDING_REVIEW'::\"AdjustmentState\")",
    )
    .bind(adjustment_id)
    .bind(now_naive)
    .bind(wallet_gl_account_id)
    .bind(amount)
    .bind(&adjustment_reason)
    .execute(&mut *connection)
    .await?;

    let posted =
        pg_ledger::post_entry(connection, &template, &PostOptions::from_env(context)?).await?;

    sqlx::query(
        "UPDATE adjustments
            SET state = 'EXECUTED'::\"AdjustmentState\", journal_entry_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid",
    )
    .bind(adjustment_id)
    .bind(posted.entry.id)
    .bind(now_naive)
    .execute(&mut *connection)
    .await?;

    sqlx::query(
        "UPDATE cashout_requests
            SET state = 'COMPLETE'::\"CashoutState\", adjustment_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid",
    )
    .bind(cashout_id)
    .bind(adjustment_id)
    .bind(now_naive)
    .execute(&mut *connection)
    .await?;

    let event_payload = json!({
        "cashoutId": cashout_id,
        "walletId": wallet_id,
        "amount": money_fixed_4(amount),
        "currency": currency,
        "journalEntryId": posted.entry.id,
        "occurredAt": input.now.to_rfc3339(),
    });
    enqueue_outbox(
        connection,
        "cashout.paid",
        "CASHOUT_REQUEST",
        &cashout_id.to_string(),
        Some(merchant_id),
        event_payload,
    )
    .await?;
    // `merchant_events` is written by the outbox webhook fan-out (pg-workers
    // `webhook_fanout`) from the outbox row above: it is the single source of the pullable
    // cashout event, so no second (and tx-poisoning) insert happens here.

    write_audit(
        connection,
        input,
        "CASHOUT_EXECUTED",
        "CASHOUT_REQUEST",
        &cashout_id.to_string(),
        json!({ "state": state }),
        json!({
            "state": "COMPLETE",
            "amount": money_fixed_4(amount),
            "adjustmentId": adjustment_id,
            "journalEntryId": posted.entry.id,
        }),
        Some(input.approval.id),
    )
    .await?;

    Ok(GovExecResult::executed(cashout_id.to_string())
        .with_template("CASHOUT")
        .with_journal_entry(Some(posted.entry.id))
        .with_idempotent(posted.idempotent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_setting_payload_defaults_to_the_subject_key_and_platform_scope() {
        let change = parse_platform_setting_change(
            "calendar.holidays",
            &json!({ "value": { "dates": ["2026-12-24"] } }),
        )
        .expect("valid");
        assert_eq!(change.key, "calendar.holidays");
        assert_eq!(change.scope_type, "PLATFORM");
        assert_eq!(change.scope_column(), "PLATFORM");
        assert!(change.effective_from.is_none());
    }

    #[test]
    fn platform_setting_payload_supports_scopes_and_effective_dates() {
        let change = parse_platform_setting_change(
            "ignored",
            &json!({
                "key": "limits.daily",
                "scopeType": "merchant",
                "scopeId": "m-1",
                "valueJson": { "max": "1000.0000" },
                "effectiveFrom": "2027-01-01T00:00:00Z",
                "effectiveTo": "2027-02-01T00:00:00Z",
            }),
        )
        .expect("valid");
        assert_eq!(change.key, "limits.daily");
        assert_eq!(change.scope_column(), "MERCHANT:m-1");
        assert!(change.effective_from.is_some());
        assert!(change.effective_to.is_some());
    }

    #[test]
    fn platform_setting_payload_refusals() {
        let code = |payload: Value| {
            parse_platform_setting_change("k.ok", &payload)
                .expect_err("refused")
                .code
        };
        assert_eq!(code(json!({})), "PLATFORM_SETTING_VALUE_REQUIRED");
        assert_eq!(
            code(json!({ "value": 5 })),
            "PLATFORM_SETTING_VALUE_REQUIRED"
        );
        assert_eq!(
            code(json!({ "key": "bad key!", "value": {} })),
            "PLATFORM_SETTING_KEY_INVALID"
        );
        assert_eq!(
            code(json!({ "scopeType": "MERCHANT", "value": {} })),
            "PLATFORM_SETTING_SCOPE_INVALID"
        );
        assert_eq!(
            code(json!({ "value": {}, "effectiveFrom": "tomorrow" })),
            "PLATFORM_SETTING_EFFECTIVE_FROM_INVALID"
        );
        assert_eq!(
            code(json!({ "key": "communication.email", "value": { "smtpPassword": "x" } })),
            "PLATFORM_SETTING_SECRET_NOT_APPROVABLE"
        );
    }

    #[test]
    fn aml_open_statuses_include_in_review_frozen_and_escalated() {
        // Regression: `IN_REVIEW`, `FROZEN` and `ESCALATED_STR` must block a cash-out. The old
        // executor checked `UNDER_REVIEW`, which is not an `AmlCaseStatus` value.
        for status in [
            "OPEN",
            "IN_REVIEW",
            "PENDING_CHECKER",
            "FROZEN",
            "ESCALATED_STR",
        ] {
            assert!(
                AML_OPEN_STATUSES.contains(&status),
                "{status} must block a cash-out payout"
            );
        }
        assert_eq!(AML_OPEN_STATUSES.len(), 5);
        assert!(!AML_OPEN_STATUSES.contains(&"UNDER_REVIEW"));
        for closed in ["RELEASED", "REJECTED_VOID", "CLOSED"] {
            assert!(
                !AML_OPEN_STATUSES.contains(&closed),
                "{closed} must not block a cash-out payout"
            );
        }
    }

    #[test]
    fn cashout_decision_accepts_only_complete_and_rejected() {
        assert_eq!(
            parse_cashout_decision(&json!({})).expect("default"),
            CashoutApprovalDecision::Complete
        );
        assert_eq!(
            parse_cashout_decision(&json!({ "decision": "complete" })).expect("complete"),
            CashoutApprovalDecision::Complete
        );
        assert_eq!(
            parse_cashout_decision(&json!({ "nextState": "REJECTED" })).expect("rejected"),
            CashoutApprovalDecision::Rejected
        );
        assert_eq!(
            parse_cashout_decision(&json!({ "nextStatus": " reject " })).expect("legacy alias"),
            CashoutApprovalDecision::Rejected
        );
        // `PROCESSING` was the previous executor's default: it must never pay out.
        for payload in [
            json!({ "decision": "PROCESSING" }),
            json!({ "nextStatus": "PROCESSING" }),
            json!({ "decision": "UNKNOWN" }),
            json!({ "nextState": "" }),
            json!({ "decision": 7 }),
        ] {
            let error = parse_cashout_decision(&payload).expect_err("refused");
            assert_eq!(error.status, 409, "{payload}");
            assert_eq!(error.code, "CASHOUT_DECISION_UNSUPPORTED", "{payload}");
        }
    }

    #[test]
    fn cashout_rejection_reason_prefers_the_approval_then_the_checker_note() {
        assert_eq!(
            cashout_rejection_reason(
                &json!({ "reason": "AML hold", "rejectionReason": "Fraud review" }),
                Some("checker note")
            ),
            "Fraud review"
        );
        assert_eq!(
            cashout_rejection_reason(&json!({}), Some("  checker note  ")),
            "checker note"
        );
        assert_eq!(
            cashout_rejection_reason(&json!({ "reason": "   " }), None),
            "No reason supplied"
        );
    }

    #[test]
    fn config_override_payload_applies_scope_and_effective_window() {
        let change = parse_config_override_change(
            "limits.daily",
            &json!({
                "value": { "max": "1000.0000" },
                "scopeType": "merchant",
                "scopeId": "m-1",
                "effectiveFrom": "2027-01-01T00:00:00Z",
                "effectiveTo": "2027-02-01",
            }),
        )
        .expect("valid");
        assert_eq!(change.key, "limits.daily");
        assert_eq!(change.scope_column(), "MERCHANT:m-1");
        assert_eq!(
            change
                .effective_from
                .expect("from")
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "2027-01-01T00:00:00Z"
        );
        assert_eq!(
            change
                .effective_to
                .expect("to")
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "2027-02-01T00:00:00Z"
        );
    }

    #[test]
    fn config_override_payload_reads_the_scope_from_a_composite_subject() {
        let change = parse_config_override_change(
            "MERCHANT:abc",
            &json!({ "key": "limits.daily", "value": { "max": 1 } }),
        )
        .expect("valid");
        assert_eq!(change.key, "limits.daily");
        assert_eq!(change.scope_type, "MERCHANT");
        assert_eq!(change.scope_id, "abc");
        assert_eq!(change.scope_column(), "MERCHANT:abc");
        assert!(change.effective_from.is_none());
        assert!(change.effective_to.is_none());
    }

    #[test]
    fn config_override_payload_refusals() {
        let code = |subject: &str, payload: Value| {
            parse_config_override_change(subject, &payload)
                .expect_err("refused")
                .code
        };
        assert_eq!(
            code("MERCHANT:abc", json!({ "value": 1 })),
            "CONFIG_KEY_REQUIRED"
        );
        assert_eq!(
            code("k.ok", json!({ "scopeType": "MERCHANT", "value": 1 })),
            "CONFIG_SCOPE_ID_REQUIRED"
        );
        assert_eq!(code("k.ok", json!({})), "CONFIG_VALUE_REQUIRED");
        assert_eq!(
            code("k.ok", json!({ "value": 1, "effectiveFrom": "tomorrow" })),
            "CONFIG_EFFECTIVE_DATE_INVALID"
        );
        assert_eq!(
            code("k.ok", json!({ "value": 1, "effectiveTo": 42 })),
            "CONFIG_EFFECTIVE_DATE_INVALID"
        );
    }

    #[test]
    fn approval_replay_is_bound_to_the_same_approval_only() {
        let approval = Uuid::nil();
        let other = Uuid::from_u128(9);
        assert!(is_approval_replay(Some(approval), approval));
        assert!(!is_approval_replay(Some(other), approval));
        assert!(!is_approval_replay(None, approval));
    }

    #[test]
    fn worker_control_payload_merges_clamps_and_preserves_pause() {
        let current = WorkerControlState {
            enabled: true,
            interval_ms: 5000,
            batch_size: 100,
            concurrency: 1,
            dry_run: false,
            paused_until: None,
        };
        let desired = desired_worker_control(
            &json!({
                "enabled": false,
                "intervalMs": 5,
                "batchSize": 0,
                "concurrency": 999,
                "dryRun": true,
                "pausedUntil": "2027-01-01T00:00:00Z",
            }),
            &current,
        );
        assert!(!desired.enabled);
        assert_eq!(desired.interval_ms, 100);
        assert_eq!(desired.batch_size, 1);
        assert_eq!(desired.concurrency, 64);
        assert!(desired.dry_run);
        assert!(desired.paused_until.is_some());

        // An explicit null or an empty string clears the pause.
        assert!(
            desired_worker_control(&json!({ "pausedUntil": null }), &desired)
                .paused_until
                .is_none()
        );
        assert!(
            desired_worker_control(&json!({ "pausedUntil": "  " }), &desired)
                .paused_until
                .is_none()
        );
        // An unparseable timestamp keeps the current pause instead of silently un-pausing.
        assert_eq!(
            desired_worker_control(&json!({ "pausedUntil": "not a date" }), &desired),
            desired
        );
        // Missing fields keep the current values.
        assert_eq!(desired_worker_control(&json!({}), &current), current);
    }

    #[test]
    fn feature_flag_payload_merges_and_detects_a_noop() {
        let current = FeatureFlagState {
            description: "Arabic search".to_owned(),
            enabled: false,
            rules_json: json!({ "rules": [] }),
        };
        let desired = desired_feature_flag(&json!({ "enabled": true }), &current);
        assert!(desired.enabled);
        assert_eq!(desired.description, "Arabic search");
        assert_eq!(desired.rules_json, json!({ "rules": [] }));
        assert_ne!(desired, current);
        let noop = desired_feature_flag(
            &json!({
                "enabled": false,
                "description": "Arabic search",
                "rulesJson": { "rules": [] },
            }),
            &current,
        );
        assert_eq!(noop, current);
    }
}
