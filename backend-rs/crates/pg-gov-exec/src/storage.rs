//! Object-storage subject handler: STORAGE_LEGAL_HOLD.
//!
//! Port of the dispatcher branch `core-back/engine/governance/GovernanceExecution.ts:4536-4580`.
//!
//! Lifting a legal hold is the only storage action that needs a checker: placing one is a
//! restrictive change and is applied immediately by the object-storage API. The executor re-reads the
//! object so a hold that was already lifted (or an object that was purged in the meantime) is handled
//! by its current state, not by the state the maker saw.
//!
//! The TypeScript writes the access-log row and the audit row, but passes the approval id only inside
//! the audit JSON — the audit row itself has no `approval_request_id`. That quirk is reproduced here
//! so the two trails compare equal row for row.

#![forbid(unsafe_code)]

use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::common::{as_record, ExecutionInput, GovExecError, GovExecResult};
use crate::support::{truncate_chars, write_audit};

/// `LIFT` is the only action an approval may carry.
pub const STORAGE_LEGAL_HOLD_ACTIONS: &[&str] = &["LIFT"];

/// The `storage_objects` columns the lift reads.
#[derive(Debug, Clone, sqlx::FromRow)]
struct StorageObjectSnapshot {
    status: String,
    legal_hold: bool,
}

/// Execute an approved legal-hold lift.
pub async fn execute(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    subject_type: &str,
) -> Result<GovExecResult, GovExecError> {
    match subject_type {
        "STORAGE_LEGAL_HOLD" => execute_legal_hold_lift(connection, input).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )),
    }
}

async fn execute_legal_hold_lift(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let object_id = Uuid::parse_str(&input.approval.subject_id).map_err(|_| {
        GovExecError::not_found(
            "STORAGE_OBJECT_NOT_FOUND",
            "The storage object does not exist",
        )
    })?;
    let payload = as_record(&input.approval.payload_diff_json);
    let action = match payload.get("action") {
        Some(value) => js_upper_case(value),
        None => String::new(),
    };
    if action != "LIFT" {
        return Err(GovExecError::invalid(
            "STORAGE_LEGAL_HOLD_ACTION_INVALID",
            "Only a legal-hold lift can be approved",
        ));
    }
    let object = sqlx::query_as::<_, StorageObjectSnapshot>(
        "SELECT status::text AS status, legal_hold FROM storage_objects WHERE id = $1::uuid",
    )
    .bind(object_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(object) = object else {
        return Err(GovExecError::not_found(
            "STORAGE_OBJECT_NOT_FOUND",
            "The storage object does not exist",
        ));
    };
    if object.status == "PURGED" {
        return Err(GovExecError::conflict(
            "STORAGE_OBJECT_PURGED",
            "A purged object cannot have its legal hold lifted",
        ));
    }
    if !object.legal_hold {
        return Ok(GovExecResult::executed_idempotent(object_id.to_string()));
    }
    let fallback = input.notes.unwrap_or("approved legal hold lift");
    let reason = match payload.get("reason") {
        None | Some(Value::Null) => fallback.to_owned(),
        Some(value) => crate::compliance::js_string(value),
    };
    let reason = truncate_chars(&reason, 512);

    sqlx::query(
        "UPDATE storage_objects
            SET legal_hold = false, legal_hold_reason = $2, updated_at = $3
          WHERE id = $1::uuid",
    )
    .bind(object_id)
    .bind(&reason)
    .bind(input.now)
    .execute(&mut *connection)
    .await?;

    sqlx::query(
        "INSERT INTO storage_object_access_logs
             (object_id, actor_type, actor_id, action, allowed)
         VALUES ($1::uuid, 'ADMIN', $2, 'LIFT_LEGAL_HOLD', true)",
    )
    .bind(object_id)
    .bind(input.checker_user_id)
    .execute(&mut *connection)
    .await?;

    write_audit(
        connection,
        input,
        "STORAGE_LEGAL_HOLD_LIFTED",
        "STORAGE_OBJECT",
        &object_id.to_string(),
        json!({ "legalHold": true, "approvalRequestId": input.approval_id() }),
        json!({ "legalHold": false, "reason": reason, "approvalRequestId": input.approval_id() }),
        None,
    )
    .await?;

    Ok(GovExecResult::executed(object_id.to_string()).with_idempotent(false))
}

/// `String(value).toUpperCase()` for the action field.
fn js_upper_case(value: &Value) -> String {
    crate::compliance::js_string(value).to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lift_action_is_accepted() {
        assert_eq!(js_upper_case(&json!("lift")), "LIFT");
        assert_eq!(js_upper_case(&json!("LIFT")), "LIFT");
        assert_eq!(js_upper_case(&Value::Null), "NULL");
        assert_eq!(js_upper_case(&json!(7)), "7");
    }

    #[test]
    fn the_reason_is_truncated_to_512_characters() {
        let long = "م".repeat(600);
        assert_eq!(truncate_chars(&long, 512).chars().count(), 512);
        assert_eq!(truncate_chars("short", 512), "short");
    }

    #[test]
    fn the_action_whitelist_is_the_typescript_one() {
        assert_eq!(STORAGE_LEGAL_HOLD_ACTIONS, &["LIFT"]);
    }
}
