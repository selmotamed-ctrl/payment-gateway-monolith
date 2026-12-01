//! Evolution Phase approval executors (`E-F06`): `WORKER_CONTROL`, `FEATURE_FLAG`,
//! `CONFIG_DEFINITION_OVERRIDE`, and `CASHOUT_REQUEST`.
//!
//! Executed strictly inside the checker's transaction after maker != checker and domain checker
//! verification (`pg_gov_exec::execute_approval_subject`).

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::common::{
    payload_bool, payload_i64, payload_string, ExecutionInput, GovExecError, GovExecResult,
};
use crate::support::write_audit;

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
        "CASHOUT_REQUEST" => execute_cashout_request(connection, input).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )),
    }
}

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
        "SELECT name, enabled, interval_ms, batch_size, concurrency, dry_run, paused_until, version
           FROM worker_controls
          WHERE name = $1
          FOR UPDATE",
    )
    .bind(worker_name.as_str())
    .fetch_optional(&mut *connection)
    .await?;

    let (
        before_json,
        cur_enabled,
        cur_interval,
        cur_batch,
        cur_concurrency,
        cur_dry_run,
        cur_paused,
        cur_version,
    ) = match existing {
        Some(row) => {
            let enabled: bool = row.try_get("enabled")?;
            let interval_ms: i32 = row.try_get("interval_ms")?;
            let batch_size: i32 = row.try_get("batch_size")?;
            let concurrency: i32 = row.try_get("concurrency")?;
            let dry_run: bool = row.try_get("dry_run")?;
            let paused_until: Option<DateTime<Utc>> = row.try_get("paused_until")?;
            let version: i32 = row.try_get("version")?;
            (
                json!({
                    "name": worker_name,
                    "enabled": enabled,
                    "intervalMs": interval_ms,
                    "batchSize": batch_size,
                    "concurrency": concurrency,
                    "dryRun": dry_run,
                    "pausedUntil": paused_until,
                    "version": version,
                }),
                enabled,
                interval_ms,
                batch_size,
                concurrency,
                dry_run,
                paused_until,
                version,
            )
        }
        None => (json!(null), true, 5000, 100, 1, false, None, 0),
    };

    let enabled = payload_bool(payload, "enabled").unwrap_or(cur_enabled);
    let interval_ms = payload_i64(payload, "intervalMs")
        .and_then(|v| i32::try_from(v).ok())
        .map(|v| v.max(100))
        .unwrap_or(cur_interval);
    let batch_size = payload_i64(payload, "batchSize")
        .and_then(|v| i32::try_from(v).ok())
        .map(|v| v.clamp(1, 5000))
        .unwrap_or(cur_batch);
    let concurrency = payload_i64(payload, "concurrency")
        .and_then(|v| i32::try_from(v).ok())
        .map(|v| v.clamp(1, 64))
        .unwrap_or(cur_concurrency);
    let dry_run = payload_bool(payload, "dryRun").unwrap_or(cur_dry_run);
    let paused_until = match payload.get("pausedUntil") {
        Some(Value::Null) => None,
        Some(Value::String(s)) => DateTime::parse_from_rfc3339(s)
            .map(|dt| dt.with_timezone(&Utc))
            .ok(),
        _ => cur_paused,
    };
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
    .bind(enabled)
    .bind(interval_ms)
    .bind(batch_size)
    .bind(concurrency)
    .bind(dry_run)
    .bind(paused_until)
    .bind(next_version)
    .bind(checker_uuid)
    .bind(input.approval.id)
    .bind(input.now)
    .execute(&mut *connection)
    .await?;

    let after_json = json!({
        "name": worker_name,
        "enabled": enabled,
        "intervalMs": interval_ms,
        "batchSize": batch_size,
        "concurrency": concurrency,
        "dryRun": dry_run,
        "pausedUntil": paused_until,
        "version": next_version,
    });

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

    let (before_json, cur_desc, cur_enabled, cur_rules, cur_version) = match existing {
        Some(row) => {
            let desc: String = row.try_get("description")?;
            let enabled: bool = row.try_get("enabled")?;
            let rules: Value = row.try_get("rules_json")?;
            let version: i32 = row.try_get("version")?;
            (
                json!({
                    "key": key,
                    "description": desc,
                    "enabled": enabled,
                    "rules": rules,
                    "version": version,
                }),
                desc,
                enabled,
                rules,
                version,
            )
        }
        None => (json!(null), key.clone(), false, json!({}), 0),
    };

    let description = payload_string(payload, "description").unwrap_or(cur_desc);
    let enabled = payload_bool(payload, "enabled").unwrap_or(cur_enabled);
    let rules_json = payload
        .get("rules")
        .or_else(|| payload.get("rulesJson"))
        .cloned()
        .unwrap_or(cur_rules);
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
    .bind(description.as_str())
    .bind(enabled)
    .bind(rules_json.clone())
    .bind(next_version)
    .bind(checker_uuid)
    .bind(input.now)
    .execute(&mut *connection)
    .await?;

    let after_json = json!({
        "key": key,
        "description": description,
        "enabled": enabled,
        "rules": rules_json,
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

async fn execute_config_override(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let payload = &input.approval.payload_diff_json;
    let key = payload_string(payload, "key").unwrap_or_else(|| input.approval.subject_id.clone());
    let scope_type = payload_string(payload, "scopeType")
        .unwrap_or_else(|| "PLATFORM".to_owned())
        .to_ascii_uppercase();
    let scope_id = payload_string(payload, "scopeId").unwrap_or_default();
    let Some(value_json) = payload.get("value").cloned() else {
        return Err(GovExecError::new(
            400,
            "CONFIG_VALUE_REQUIRED",
            "Configuration override approval requires a JSON value",
        ));
    };

    let current_row = sqlx::query(
        "SELECT version, value_json
           FROM platform_settings
          WHERE key = $1 AND scope_type = $2 AND scope_id = $3
          ORDER BY version DESC
          LIMIT 1
          FOR UPDATE",
    )
    .bind(key.as_str())
    .bind(scope_type.as_str())
    .bind(scope_id.as_str())
    .fetch_optional(&mut *connection)
    .await?;

    let (before_json, next_version) = match current_row {
        Some(row) => {
            let ver: i32 = row.try_get("version")?;
            let val: Value = row.try_get("value_json")?;
            (
                json!({ "version": ver, "value": val }),
                ver.saturating_add(1),
            )
        }
        None => (json!(null), 1),
    };

    let setting_id = pg_types::new_v7();
    let now_naive = input.now.naive_utc();
    sqlx::query(
        "INSERT INTO platform_settings (
            id, created_at, updated_at, key, scope, scope_type, scope_id,
            value_json, version, effective_from, approval_request_id
        ) VALUES ($1::uuid, $2, $2, $3, $4, $4, $5, $6::jsonb, $7, $2, $8::uuid)",
    )
    .bind(setting_id)
    .bind(now_naive)
    .bind(key.as_str())
    .bind(scope_type.as_str())
    .bind(scope_id.as_str())
    .bind(value_json.clone())
    .bind(next_version)
    .bind(input.approval.id)
    .execute(&mut *connection)
    .await?;

    write_audit(
        connection,
        input,
        "CONFIG_VALUE_OVERRIDE_APPLIED",
        "PlatformSetting",
        &setting_id.to_string(),
        before_json,
        json!({
            "key": key,
            "scopeType": scope_type,
            "scopeId": scope_id,
            "version": next_version,
            "value": value_json,
        }),
        Some(input.approval.id),
    )
    .await?;

    Ok(GovExecResult::executed(setting_id.to_string()))
}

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
        "SELECT id, status::text AS status, merchant_id, wallet_id, amount, currency
           FROM cashout_requests
          WHERE id = $1::uuid
          FOR UPDATE",
    )
    .bind(cashout_id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| GovExecError::new(404, "CASHOUT_NOT_FOUND", "Cashout request not found"))?;

    let status: String = row.try_get("status")?;
    let decision = payload_string(&input.approval.payload_diff_json, "decision")
        .or_else(|| payload_string(&input.approval.payload_diff_json, "nextStatus"))
        .unwrap_or_else(|| "PROCESSING".to_owned());

    if status == decision {
        return Ok(GovExecResult::skipped_idempotent(
            cashout_id.to_string(),
            format!("CASHOUT_ALREADY_{status}"),
        ));
    }
    if status != "PENDING" && status != "PROCESSING" {
        return Err(GovExecError::new(
            409,
            "CASHOUT_STATE_INVALID",
            format!("Cashout request cannot transition from {status}"),
        ));
    }

    let next_status = match decision.as_str() {
        "PROCESSING" | "COMPLETE" | "REJECTED" => decision.as_str(),
        _ => "PROCESSING",
    };

    sqlx::query(
        "UPDATE cashout_requests
            SET status = $2::\"CashoutStatus\",
                updated_at = $3
          WHERE id = $1::uuid",
    )
    .bind(cashout_id)
    .bind(next_status)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;

    write_audit(
        connection,
        input,
        "CASHOUT_REQUEST_APPROVED",
        "CashoutRequest",
        &cashout_id.to_string(),
        json!({ "status": status }),
        json!({ "status": next_status }),
        Some(input.approval.id),
    )
    .await?;

    Ok(GovExecResult::executed(cashout_id.to_string()))
}
