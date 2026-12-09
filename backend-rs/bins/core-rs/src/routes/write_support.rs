//! Shared write-path helpers: the compatibility audit row, the transactional audit outbox copy,
//! approval creation and request metadata.
//!
//! Port of `core-back/lib/audit/writeAudit.ts` and the maker-checker inserts of the TS route
//! handlers. Every helper takes an open connection so the write joins the caller's transaction; the
//! caller owns commit/rollback. This mirrors the TS `writeAudit(tx, …)` behaviour.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use pg_http::ApiError;

/// The authenticated writer plus the request metadata the audit/outbox rows carry.
#[derive(Debug, Clone)]
pub struct AuditActor {
    pub id: Uuid,
    pub role: String,
    pub email: Option<String>,
    pub merchant_id: Option<Uuid>,
    pub request_id: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
}

impl AuditActor {
    /// Build the actor from a staff/merchant session principal and the request metadata.
    pub fn from_request(
        principal: Option<&Principal>,
        request: &HttpRequest,
    ) -> Result<Self, ApiError> {
        let principal = principal.ok_or_else(|| {
            ApiError::new(
                401,
                "AUTH_REQUIRED",
                "A bearer token is required for this endpoint",
            )
        })?;
        let id = principal
            .user_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok())
            .ok_or_else(|| {
                ApiError::new(
                    403,
                    "APPROVAL_PRINCIPAL_REQUIRED",
                    "A human user principal is required for maker-checker operations",
                )
            })?;
        let role = principal
            .role
            .clone()
            .unwrap_or_else(|| "SUPPORT".to_owned());
        if role == "SYSTEM_AUTOMATION" {
            return Err(ApiError::new(
                403,
                "AUTOMATION_CANNOT_ACT_AS_CHECKER",
                "System automation can never act as a checker",
            ));
        }
        Ok(Self {
            id,
            role,
            email: None,
            merchant_id: principal
                .merchant_id
                .as_deref()
                .and_then(|value| Uuid::parse_str(value).ok()),
            request_id: crate::http::request_id(request),
            client_ip: crate::http::client_ip(request),
            user_agent: request
                .headers()
                .get("x-client-user-agent")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned),
        })
    }
}

/// The edge-reported client IP (`x-real-client-ip`) when the mTLS trust anchor allows it,
/// falling back to the peer address (`S-SEC-05`).
#[must_use]
pub fn client_ip(request: &HttpRequest) -> Option<String> {
    crate::http::client_ip(request)
}

/// Insert the compatibility `audit_log` row and, when the deployment has a dedicated audit
/// database, the same row into `audit_outbox` (one transaction, as `writeAudit` does).
#[allow(clippy::too_many_arguments)]
pub async fn write_audit_on(
    connection: &mut PgConnection,
    actor: &AuditActor,
    audit_outbox_enabled: bool,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
) -> Result<Uuid, ApiError> {
    write_audit_with_approval_on(
        connection,
        actor,
        audit_outbox_enabled,
        action,
        entity_type,
        entity_id,
        before_json,
        after_json,
        None,
    )
    .await
}

/// The audit row bound to an approval request.
#[allow(clippy::too_many_arguments)]
pub async fn write_audit_with_approval_on(
    connection: &mut PgConnection,
    actor: &AuditActor,
    audit_outbox_enabled: bool,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
    approval_request_id: Option<Uuid>,
) -> Result<Uuid, ApiError> {
    let id = pg_types::new_v7();
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO audit_log (id, created_at, updated_at, actor_id, role, action, entity_type,
                                entity_id, before_json, after_json, approval_request_id)
         VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9::jsonb, $10::jsonb, $11::uuid)",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(actor.id)
    .bind(actor.role.as_str())
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(before_json.clone())
    .bind(after_json.clone())
    .bind(approval_request_id)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    if audit_outbox_enabled {
        sqlx::query(
            "INSERT INTO audit_outbox (id, actor_id, actor_email, role, action, entity_type,
                                       entity_id, merchant_id, approval_request_id, request_id,
                                       client_ip, user_agent, before_json, after_json, created_at)
             VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8::uuid, $9::uuid, $10, $11, $12,
                     $13::jsonb, $14::jsonb, $15)",
        )
        .bind(id)
        .bind(actor.id)
        .bind(actor.email.as_deref())
        .bind(actor.role.as_str())
        .bind(action)
        .bind(entity_type)
        .bind(entity_id)
        .bind(actor.merchant_id)
        .bind(approval_request_id)
        .bind(actor.request_id.as_deref())
        .bind(actor.client_ip.as_deref())
        .bind(actor.user_agent.as_deref())
        .bind(before_json)
        .bind(after_json)
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    Ok(id)
}

/// Enqueue one outbox event (the relay's `topic` contract).
pub async fn enqueue_outbox_on(
    connection: &mut PgConnection,
    topic: &str,
    aggregate_type: &str,
    aggregate_id: &str,
    merchant_id: Option<Uuid>,
    payload_json: Value,
) -> Result<i64, ApiError> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO outbox_events (topic, aggregate_type, aggregate_id, merchant_id, payload_json)
         VALUES ($1, $2, $3, $4::uuid, $5::jsonb)
         RETURNING id",
    )
    .bind(topic)
    .bind(aggregate_type)
    .bind(aggregate_id)
    .bind(merchant_id)
    .bind(payload_json)
    .fetch_one(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(id)
}

/// The open (`DRAFT`/`PENDING_REVIEW`) approval for one record, compared case-insensitively so
/// legacy `backup-policy`-style subject types and their enum spellings cannot create a second row.
pub async fn pending_approval_on(
    connection: &mut PgConnection,
    subject_type: &str,
    subject_id: &str,
) -> Result<Option<Uuid>, ApiError> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM approval_requests
          WHERE upper(subject_type) = upper($1) AND subject_id = $2
            AND state IN ('PENDING_REVIEW', 'DRAFT', 'APPROVED')
          ORDER BY created_at DESC, id DESC
          LIMIT 1",
    )
    .bind(subject_type)
    .bind(subject_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)
}

/// One open approval per record. Re-proposing a change that is already waiting for a checker is a
/// conflict, not a second queue row: the first row already carries the decision the checker needs.
/// The partial unique index `approval_requests_one_open_subject_idx` closes the concurrent race;
/// this check provides the existing approval id for a clean `409` in the normal case.
fn approval_already_pending(existing: Uuid) -> ApiError {
    ApiError::new(
        409,
        "APPROVAL_ALREADY_PENDING",
        "This record already has a pending approval request",
    )
    .with_details(json!({ "approvalRequestId": existing }))
}

/// Insert a `DRAFT`/`PENDING_REVIEW` approval request (`approval_requests`).
#[allow(clippy::too_many_arguments)]
pub async fn create_approval_on(
    connection: &mut PgConnection,
    maker_user_id: Uuid,
    subject_type: &str,
    subject_id: &str,
    payload_diff_json: Value,
    maker_reason: Option<&str>,
    mode: &str,
    base_version: Option<i32>,
    expires_at: Option<DateTime<Utc>>,
    state: &str,
) -> Result<Uuid, ApiError> {
    if matches!(state, "DRAFT" | "PENDING_REVIEW" | "APPROVED") {
        if let Some(existing) =
            pending_approval_on(&mut *connection, subject_type, subject_id).await?
        {
            return Err(approval_already_pending(existing));
        }
    }
    let id = pg_types::new_v7();
    let now = Utc::now();
    let insert = sqlx::query(
        r#"INSERT INTO approval_requests (id, created_at, updated_at, subject_type, subject_id,
                                       payload_diff_json, maker_reason, mode, base_version,
                                       expires_at, maker_user_id, state)
         VALUES ($1::uuid, $2, $3, $4, $5, $6::jsonb, $7, $8::"ApprovalMode", $9, $10, $11::uuid,
                 $12::"ApprovalState")"#,
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(subject_type)
    .bind(subject_id)
    .bind(payload_diff_json)
    .bind(maker_reason)
    .bind(mode)
    .bind(base_version)
    .bind(expires_at.map(|value| value.naive_utc()))
    .bind(maker_user_id)
    .bind(state)
    .execute(&mut *connection)
    .await;
    match insert {
        Ok(_) => Ok(id),
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {
            // A concurrent maker won the partial unique index. A transaction that has already
            // failed cannot be queried for the winner's id; return the stable conflict envelope
            // and let the caller roll back.
            let existing = pending_approval_on(&mut *connection, subject_type, subject_id)
                .await
                .ok()
                .flatten();
            match existing {
                Some(existing) => Err(approval_already_pending(existing)),
                None => Err(ApiError::new(
                    409,
                    "APPROVAL_ALREADY_PENDING",
                    "This record already has a pending approval request",
                )),
            }
        }
        Err(error) => Err(crate::routes::common::database_error(error)),
    }
}

/// The checklist evidence a route accepts in its body (`z.array(z.enum([...])).optional()`).
#[must_use]
pub fn checklist_from_body(body: &Value, key: &str) -> Vec<String> {
    body.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// A bounded JSON body used for an audit `afterJson` (never an unbounded request echo).
#[must_use]
pub fn audit_value(value: &Value) -> Value {
    let encoded = value.to_string();
    if encoded.len() > 16_384 {
        json!({ "truncated": true, "sha256": pg_crypto::sha256_hex(encoded.as_bytes()) })
    } else {
        value.clone()
    }
}
