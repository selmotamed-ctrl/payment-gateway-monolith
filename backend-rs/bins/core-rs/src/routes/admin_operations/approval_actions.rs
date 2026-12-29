//! Approve, reject and extend an approval request (P7-T01).
//!
//! Port of `core-back/api/internal/admin.ts`:
//!
//! | Route | TypeScript |
//! | :--- | :--- |
//! | `POST /internal/admin/approvals/:id/approve` | `:7166-7366` |
//! | `POST /internal/admin/approvals/:id/reject` | `:7368-7612` |
//! | `POST /internal/admin/approvals/:id/extend-emergency` | `:7620-7680` |
//!
//! The guard order is the route's, not the executor's: route policy (`approval:check` OR
//! `approval:write`), then `assertCheckerAuthority` (`approval:check` specifically), then the
//! principal/role checks, then the approval lookup, the route-health authority, maker ≠ checker,
//! the join-request/merchant/adjustment domain checks, the pending state and the expiry. The subject
//! executes through `pg_gov_exec::execute_approval_subject` inside the same transaction as the
//! approval state change.
//!
//! `BACKUP_POLICY` and `ADJUSTMENT` are the two special branches, exactly as in the TypeScript:
//!
//! - `BACKUP_POLICY` is executed by [`execute_backup_policy_approval`], which claims the request,
//!   calls the backup daemon and only then marks it `EXECUTED` (releasing the claim on failure);
//! - an `ADJUSTMENT` approval is not executed inline: it records the checker, moves to `APPROVED`
//!   and queues an `ADJUSTMENT_EXECUTION` background job (202 QUEUED), because the refund phase
//!   calls the gateway with no transaction open.
//!
//! Deviations (see historical compatibility notes):
//!
//! - a path id that is not a UUID is `404 APPROVAL_REQUEST_NOT_FOUND` instead of a Prisma 500;
//! - the gateway-version cache invalidation bus is not wired in this build, so an approved
//!   `GATEWAY_VERSION` executes without the post-commit broadcast;
//! - the backup policy client is a local copy of `admin_extras/backup_client.rs` (the Rust core has
//!   no shared backup control client yet).

#![forbid(unsafe_code)]

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};

use crate::http::error_response;
use crate::routes::common::json_response;
use crate::routes::write_support::{write_audit_with_approval_on, AuditActor};
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

const JSON_LIMIT: u64 = 1_048_576;
const PENDING_STATES: &[&str] = &["DRAFT", "PENDING_REVIEW"];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        route(
            "/internal/admin/approvals/:id/approve",
            "core-back/api/internal/admin.ts:7166",
            approve_handler,
        ),
        route(
            "/internal/admin/approvals/:id/reject",
            "core-back/api/internal/admin.ts:7368",
            reject_handler,
        ),
        route(
            "/internal/admin/approvals/:id/extend-emergency",
            "core-back/api/internal/admin.ts:7620",
            extend_emergency_handler,
        ),
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/admin/approvals/:id/withdraw",
                Channel::Admin,
                Authn::Session,
                "core-back/api/internal/admin.ts:7615",
            )
            .authorities(&["approval:write", "approval:check"])
            .body(BodyRule::Json { limit: JSON_LIMIT }),
            handler: Handler::Custom(withdraw_handler),
            guard: PrincipalGuard::Staff,
        },
    ]
}

fn route(path: &str, origin: &str, handler: crate::routes::CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("POST", path, Channel::Admin, Authn::Session, origin)
            .authorities(&["approval:check", "approval:write"])
            .body(BodyRule::Json { limit: JSON_LIMIT }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

// ---------------------------------------------------------------- handlers

fn approve_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match approve(state, request, principal, payload).await {
            Ok((status, body)) => json_response(status, &body),
            Err(error) => error_response(request, error),
        }
    })
}

fn reject_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match reject(state, request, principal, payload).await {
            Ok((status, body)) => json_response(status, &body),
            Err(error) => error_response(request, error),
        }
    })
}

fn extend_emergency_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match extend_emergency(state, request, principal, payload).await {
            Ok((status, body)) => json_response(status, &body),
            Err(error) => error_response(request, error),
        }
    })
}

fn withdraw_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match withdraw(state, request, principal, payload).await {
            Ok((status, body)) => json_response(status, &body),
            Err(error) => error_response(request, error),
        }
    })
}

// ---------------------------------------------------------------- approve

async fn approve(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(ntex::http::StatusCode, Value), ApiError> {
    use ntex::http::StatusCode;
    let approval_id = approval_id_from_path(request)?;
    let body = read_body(payload).await?;
    let body = ApproveBody::parse(&body)?;
    let actor = actor_context(principal, request)?;
    require_checker_authority(principal)?;
    let approval = load_approval(state, approval_id).await?;
    assert_checker_matches(body.checker_user_id.as_deref(), &actor)?;
    assert_approval_base_version(&approval, body.base_version)?;
    let subject_type = pg_domain_gov::normalize_approval_subject_type(&approval.subject_type);
    if matches!(subject_type.as_str(), "ROUTE_HEALTH_OVERRIDE" | "GATEWAY")
        && !has_authority(principal, "gateway:write")
    {
        return Err(ApiError::new(
            403,
            if subject_type == "GATEWAY" {
                "GATEWAY_CHECKER_AUTHORITY_REQUIRED"
            } else {
                "ROUTE_HEALTH_CHECKER_AUTHORITY_REQUIRED"
            },
            if subject_type == "GATEWAY" {
                "The checker needs gateway:write authority for a gateway lifecycle or breaker approval"
            } else {
                "The checker needs gateway:write authority for a route-health override"
            },
        ));
    }
    assert_checker_is_not_maker(&approval.maker_user_id, &actor.id.to_string())?;
    ensure_pending(&approval)?;
    if approval_is_expired(approval.expires_at, Utc::now()) {
        return Err(ApiError::new(
            409,
            "APPROVAL_EXPIRED",
            "The approval request has expired",
        ));
    }
    assert_join_request_maker(state, &approval, actor.id, &subject_type).await?;
    assert_merchant_checker(&subject_type, &actor.role, &approval.payload_diff_json)?;
    assert_adjustment_checker(&subject_type, &actor.role, false)?;

    if subject_type == "BACKUP_POLICY" {
        let executed = execute_backup_policy_approval(
            state,
            &actor,
            approval_id,
            &approval.payload_diff_json,
            body.risk_acceptance_note.as_deref(),
        )
        .await?;
        return Ok((
            StatusCode::OK,
            json!({
                "id": approval_id.to_string(),
                "state": executed.state,
                "checkerUserId": actor.id.to_string(),
                "policy": executed.policy,
                "status": "EXECUTED",
            }),
        ));
    }

    if subject_type == "ADJUSTMENT" {
        // The money path is a background job: the request records the checker and queues it.
        let mut tx = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        claim_pending_approval(&mut tx, approval_id, actor.id).await?;
        sqlx::query(
            "UPDATE approval_requests
                SET checker_user_id = $2::uuid, state = 'APPROVED',
                    risk_acceptance_note = COALESCE($3, risk_acceptance_note), updated_at = $4
              WHERE id = $1::uuid",
        )
        .bind(approval_id)
        .bind(actor.id)
        .bind(body.risk_acceptance_note.as_deref())
        .bind(Utc::now().naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
        let job_id = pg_types::new_v7();
        let now = Utc::now();
        sqlx::query(
            "INSERT INTO background_jobs (id, created_at, updated_at, job_type, reference_type,
                                          reference_id, payload_json, state, attempts,
                                          max_attempts, available_at)
             VALUES ($1::uuid, $2, $3, 'ADJUSTMENT_EXECUTION', 'APPROVAL_REQUEST', $4,
                     $5::jsonb, 'QUEUED', 0, 5, $2)",
        )
        .bind(job_id)
        .bind(now.naive_utc())
        .bind(now.naive_utc())
        .bind(approval_id.to_string())
        .bind(json!({
            "kind": "ADJUSTMENT_EXECUTION",
            "approvalRequestId": approval_id.to_string(),
            "outcome": body.outcome,
            "notes": body.notes,
            "checkerRole": actor.role,
        }))
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
        tx.commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        return Ok((
            StatusCode::ACCEPTED,
            json!({
                "id": approval_id.to_string(),
                "state": "APPROVED",
                "checkerUserId": actor.id.to_string(),
                "jobId": job_id.to_string(),
                "status": "QUEUED",
            }),
        ));
    }

    let now = Utc::now();
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    claim_pending_approval(&mut tx, approval_id, actor.id).await?;
    let checker_id = actor.id.to_string();
    let approval_subject = pg_gov_exec::common::ApprovalSubjectLike {
        id: approval_id,
        subject_type: subject_type.clone(),
        subject_id: approval.subject_id.clone(),
        maker_user_id: approval.maker_user_id.to_string(),
        payload_diff_json: approval.payload_diff_json.clone(),
    };
    let execution_input = pg_gov_exec::common::ExecutionInput {
        approval: &approval_subject,
        checker_user_id: &checker_id,
        checker_role: &actor.role,
        notes: body.notes.as_deref(),
        outcome: body.outcome.as_deref(),
        audit: pg_gov_exec::common::AuditContext {
            audit_outbox_enabled: state.pools.audit.is_some(),
            merchant_id: actor.merchant_id,
            email: actor.email.clone(),
            request_id: actor.request_id.clone(),
            client_ip: actor.client_ip.clone(),
            user_agent: actor.user_agent.clone(),
        },
        now,
    };
    let execution = pg_gov_exec::execute_approval_subject(&mut tx, &execution_input)
        .await
        .map_err(gov_error)?;
    let state_name = if execution.status == Some(pg_gov_exec::GovernanceOutcome::Held) {
        "PENDING_REVIEW"
    } else {
        "EXECUTED"
    };
    sqlx::query(
        "UPDATE approval_requests
            SET checker_user_id = $2::uuid, state = $3::\"ApprovalState\",
                risk_acceptance_note = COALESCE($4, risk_acceptance_note), updated_at = $5
          WHERE id = $1::uuid",
    )
    .bind(approval_id)
    .bind(actor.id)
    .bind(state_name)
    .bind(body.risk_acceptance_note.as_deref())
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    // A staff account has exactly one open approval. Once one request executes, every other open
    // request for the same account is stale (its `baseVersion` no longer matches); close it as
    // expired instead of leaving duplicate activation rows in the checker queue.
    if subject_type == "USER" && state_name == "EXECUTED" {
        sqlx::query(
            "UPDATE approval_requests
                SET state = 'EXPIRED'::\"ApprovalState\",
                    rejection_reason = COALESCE(rejection_reason,
                        'Superseded by approval ' || $2::text),
                    updated_at = $3
              WHERE subject_type = 'USER' AND subject_id = $4
                AND state IN ('PENDING_REVIEW', 'DRAFT')
                AND id <> $1::uuid",
        )
        .bind(approval_id)
        .bind(approval_id.to_string())
        .bind(now.naive_utc())
        .bind(&approval.subject_id)
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    if matches!(
        subject_type.as_str(),
        "GATEWAY" | "GATEWAY_VERSION" | "ROUTE_HEALTH_OVERRIDE"
    ) {
        crate::routes::checkout::visible_rails::invalidate_metadata_cache();
    }
    if state_name == "EXECUTED" {
        // Access/MFA/maker-checker approval executions change the user row: drop stale MFA cache
        // entries in this process and refresh the plane-neutral auth-context snapshot so the
        // Sandbox mirror sees the new state immediately.
        crate::security::mfa::reset_mfa_required_cache();
        if subject_type == "USER" {
            if let Ok(user_id) = Uuid::parse_str(&approval.subject_id) {
                state.auth.publish_user_context(user_id, now).await;
            }
        } else if subject_type == "MERCHANT" {
            // Suspension/closure/reinstatement changes merchant status and session cutoffs for
            // every merchant user; refresh their shared auth snapshots for the Sandbox mirror.
            if let Ok(merchant_id) = Uuid::parse_str(&approval.subject_id) {
                if let Ok(rows) = sqlx::query_scalar::<_, Uuid>(
                    "SELECT id FROM users WHERE merchant_id = $1::uuid",
                )
                .bind(merchant_id)
                .fetch_all(&state.pools.main)
                .await
                {
                    for user_id in rows {
                        state.auth.publish_user_context(user_id, now).await;
                    }
                }
            }
        } else if subject_type == "ACCESS_ROLE" {
            if let Ok(role_id) = Uuid::parse_str(&approval.subject_id) {
                if let Ok(rows) = sqlx::query_scalar::<_, Uuid>(
                    "SELECT user_id FROM user_access_roles WHERE role_id = $1::uuid",
                )
                .bind(role_id)
                .fetch_all(&state.pools.main)
                .await
                {
                    for user_id in rows {
                        state.auth.publish_user_context(user_id, now).await;
                    }
                }
            }
        }
    }

    write_checklist_audit(state, &actor, approval_id, "APPROVED", &body.checklist).await?;
    Ok((
        StatusCode::OK,
        json!({
            "id": approval_id.to_string(),
            "state": state_name,
            "checkerUserId": actor.id.to_string(),
            "execution": execution.response_json(),
        }),
    ))
}

// ---------------------------------------------------------------- reject

async fn reject(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(ntex::http::StatusCode, Value), ApiError> {
    use ntex::http::StatusCode;
    let approval_id = approval_id_from_path(request)?;
    let body = read_body(payload).await?;
    let body = RejectBody::parse(&body)?;
    let actor = actor_context(principal, request)?;
    require_checker_authority(principal)?;
    let approval = load_approval(state, approval_id).await?;
    assert_checker_matches(body.checker_user_id.as_deref(), &actor)?;
    assert_approval_base_version(&approval, body.base_version)?;
    let subject_type = pg_domain_gov::normalize_approval_subject_type(&approval.subject_type);
    if matches!(subject_type.as_str(), "ROUTE_HEALTH_OVERRIDE" | "GATEWAY")
        && !has_authority(principal, "gateway:write")
    {
        return Err(ApiError::new(
            403,
            if subject_type == "GATEWAY" {
                "GATEWAY_CHECKER_AUTHORITY_REQUIRED"
            } else {
                "ROUTE_HEALTH_CHECKER_AUTHORITY_REQUIRED"
            },
            if subject_type == "GATEWAY" {
                "The checker needs gateway:write authority for a gateway lifecycle or breaker approval"
            } else {
                "The checker needs gateway:write authority for a route-health override"
            },
        ));
    }
    assert_checker_is_not_maker(&approval.maker_user_id, &actor.id.to_string())?;
    assert_join_request_maker(state, &approval, actor.id, &subject_type).await?;
    assert_merchant_checker(&subject_type, &actor.role, &approval.payload_diff_json)?;
    if subject_type == "ADJUSTMENT" && actor.role != "FINANCE" {
        return Err(ApiError::new(
            403,
            "ADJUSTMENT_CHECKER_DOMAIN_FORBIDDEN",
            "Only a finance checker can reject a money adjustment",
        ));
    }
    ensure_pending(&approval)?;

    let now = Utc::now();
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    claim_pending_approval(&mut tx, approval_id, actor.id).await?;
    let rejection_reason = match body
        .comment
        .as_deref()
        .map(str::trim)
        .filter(|comment| !comment.is_empty() && *comment != body.reason.as_str())
    {
        Some(comment) => format!("{}\n{}", body.reason, comment),
        None => body.reason.clone(),
    };
    sqlx::query(
        "UPDATE approval_requests
            SET checker_user_id = $2::uuid, state = 'REJECTED', rejection_reason = $3,
                risk_acceptance_note = COALESCE($4, risk_acceptance_note), updated_at = $5
          WHERE id = $1::uuid",
    )
    .bind(approval_id)
    .bind(actor.id)
    .bind(&rejection_reason)
    .bind(body.risk_acceptance_note.as_deref())
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;

    match subject_type.as_str() {
        "OPERATOR_CASE" => {
            sqlx::query(
                "UPDATE operator_cases SET state = 'IN_PROGRESS', updated_at = $2
                  WHERE id = $1::text::uuid AND state = 'PENDING_CHECKER'",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            write_audit_with_approval_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "OPERATOR_CASE_RESOLUTION_REJECTED",
                "OPERATOR_CASE",
                &approval.subject_id,
                json!({ "state": "PENDING_CHECKER" }),
                json!({ "state": "IN_PROGRESS", "rejectionReason": body.reason }),
                Some(approval_id),
            )
            .await?;
        }
        "JOIN_REQUEST" => {
            sqlx::query(
                "UPDATE join_requests SET status = 'IN_REVIEW', approval_request_id = NULL,
                                          updated_at = $2
                  WHERE id = $1::text::uuid",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            write_audit_with_approval_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "JOIN_REQUEST_APPROVAL_REJECTED",
                "JOIN_REQUEST",
                &approval.subject_id,
                json!({ "state": "PENDING_CHECKER" }),
                json!({ "state": "IN_REVIEW", "rejectionReason": body.reason }),
                Some(approval_id),
            )
            .await?;
        }
        "REGULATORY_REPORT" => {
            sqlx::query(
                "UPDATE regulatory_reports
                    SET status = 'DRAFT', approval_request_id = NULL, updated_at = $2
                  WHERE id = $1::text::uuid AND status = 'PENDING_CHECKER'",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            write_audit_with_approval_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "REGULATORY_REPORT_APPROVAL_REJECTED",
                "REGULATORY_REPORT",
                &approval.subject_id,
                json!({ "status": "PENDING_CHECKER" }),
                json!({ "status": "DRAFT", "rejectionReason": body.reason }),
                Some(approval_id),
            )
            .await?;
        }
        "REPORTING_RULE" => {
            sqlx::query(
                "UPDATE reporting_rules
                    SET status = 'PROVISIONAL', approval_request_id = NULL, updated_at = $2
                  WHERE id = $1::text::uuid",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            write_audit_with_approval_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "REPORTING_RULE_APPROVAL_REJECTED",
                "REPORTING_RULE",
                &approval.subject_id,
                json!({ "status": "PROVISIONAL" }),
                json!({ "status": "PROVISIONAL", "rejectionReason": body.reason }),
                Some(approval_id),
            )
            .await?;
        }
        "REGULATORY_REPORT_SCHEMA" => {
            sqlx::query(
                "UPDATE regulatory_report_schemas
                    SET status = 'DRAFT', approval_request_id = NULL, updated_at = $2
                  WHERE id = $1::text::uuid AND status = 'PENDING_APPROVAL'",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            write_audit_with_approval_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "REGULATORY_REPORT_SCHEMA_APPROVAL_REJECTED",
                "REGULATORY_REPORT_SCHEMA",
                &approval.subject_id,
                json!({ "status": "PENDING_APPROVAL" }),
                json!({ "status": "DRAFT", "rejectionReason": body.reason }),
                Some(approval_id),
            )
            .await?;
        }
        "ADJUSTMENT" => {
            let checker_id = actor.id.to_string();
            let approval_subject = pg_gov_exec::common::ApprovalSubjectLike {
                id: approval_id,
                subject_type: subject_type.clone(),
                subject_id: approval.subject_id.clone(),
                maker_user_id: approval.maker_user_id.to_string(),
                payload_diff_json: approval.payload_diff_json.clone(),
            };
            let execution_input = pg_gov_exec::common::ExecutionInput {
                approval: &approval_subject,
                checker_user_id: &checker_id,
                checker_role: &actor.role,
                notes: None,
                outcome: None,
                audit: pg_gov_exec::common::AuditContext {
                    audit_outbox_enabled: state.pools.audit.is_some(),
                    merchant_id: actor.merchant_id,
                    email: actor.email.clone(),
                    request_id: actor.request_id.clone(),
                    client_ip: actor.client_ip.clone(),
                    user_agent: actor.user_agent.clone(),
                },
                now,
            };
            pg_gov_exec::finance::reject_adjustment_on(
                &mut tx,
                &execution_input,
                &approval.subject_id,
                &body.reason,
            )
            .await
            .map_err(gov_error)?;
        }
        "CASHOUT_REQUEST" => {
            // Delegate the rejection to the executor the money path already uses, so the cash-out
            // state, rejection adjustment, outbox event and `CASHOUT_REJECTED` audit stay in one
            // place. The approval payload is only used to select the executor branch; the decision
            // is forced to REJECTED here (the generic reject route owns the checker decision).
            let mut payload = approval.payload_diff_json.clone();
            if let Some(map) = payload.as_object_mut() {
                map.insert("decision".to_owned(), json!("REJECTED"));
                map.insert(
                    "rejectionReason".to_owned(),
                    json!(rejection_reason.clone()),
                );
            }
            let checker_id = actor.id.to_string();
            let approval_subject = pg_gov_exec::common::ApprovalSubjectLike {
                id: approval_id,
                subject_type: subject_type.clone(),
                subject_id: approval.subject_id.clone(),
                maker_user_id: approval.maker_user_id.to_string(),
                payload_diff_json: payload,
            };
            let execution_input = pg_gov_exec::common::ExecutionInput {
                approval: &approval_subject,
                checker_user_id: &checker_id,
                checker_role: &actor.role,
                notes: Some(rejection_reason.as_str()),
                outcome: body.outcome.as_deref(),
                audit: pg_gov_exec::common::AuditContext {
                    audit_outbox_enabled: state.pools.audit.is_some(),
                    merchant_id: actor.merchant_id,
                    email: actor.email.clone(),
                    request_id: actor.request_id.clone(),
                    client_ip: actor.client_ip.clone(),
                    user_agent: actor.user_agent.clone(),
                },
                now,
            };
            pg_gov_exec::execute_approval_subject(&mut tx, &execution_input)
                .await
                .map_err(gov_error)?;
        }
        "MERCHANT" => {
            let kind = merchant_approval_kind(&approval.payload_diff_json);
            write_audit_with_approval_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                if kind == "SUSPEND_EMERGENCY" {
                    "MERCHANT_EMERGENCY_SUSPENSION_NOT_RATIFIED"
                } else {
                    "MERCHANT_CHANGE_REJECTED"
                },
                "MERCHANT",
                &approval.subject_id,
                json!({ "state": "PENDING_REVIEW", "kind": kind }),
                json!({ "state": "REJECTED", "rejectionReason": body.reason }),
                Some(approval_id),
            )
            .await?;
        }
        _ => {}
    }
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    write_checklist_audit(state, &actor, approval_id, "REJECTED", &body.checklist).await?;
    Ok((
        StatusCode::OK,
        json!({ "id": approval_id.to_string(), "state": "REJECTED" }),
    ))
}

// ---------------------------------------------------------------- extend emergency

async fn extend_emergency(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(ntex::http::StatusCode, Value), ApiError> {
    use ntex::http::StatusCode;
    let approval_id = approval_id_from_path(request)?;
    let body = read_body(payload).await?;
    let body = ExtendBody::parse(&body)?;
    let actor = actor_context(principal, request)?;
    require_checker_authority(principal)?;
    let approval = load_approval(state, approval_id).await?;
    let subject_type = pg_domain_gov::normalize_approval_subject_type(&approval.subject_type);
    if approval.mode != "EMERGENCY_RATIFICATION" || subject_type != "MERCHANT" {
        return Err(ApiError::new(
            409,
            "EMERGENCY_EXTENSION_NOT_SUPPORTED",
            "Only an emergency merchant suspension can be extended",
        ));
    }
    assert_checker_is_not_maker(&approval.maker_user_id, &actor.id.to_string())?;
    assert_merchant_checker(&subject_type, &actor.role, &approval.payload_diff_json)?;
    if approval.state != "PENDING_REVIEW" || approval.checker_user_id.is_some() {
        return Err(ApiError::new(
            409,
            "APPROVAL_NOT_PENDING",
            "The emergency action is already ratified or closed",
        ));
    }
    let mut payload_object = approval
        .payload_diff_json
        .as_object()
        .cloned()
        .unwrap_or_default();
    if payload_object.contains_key("extension") {
        return Err(ApiError::new(
            409,
            "EMERGENCY_ALREADY_EXTENDED",
            "An emergency suspension can be extended only once",
        ));
    }
    let now = Utc::now();
    let previous_due_at = approval.ratify_due_at.unwrap_or_else(|| now.naive_utc());
    let base = previous_due_at.max(now.naive_utc());
    let ratify_due_at = base + Duration::days(body.days);
    let grace_hours = std::env::var("EMERGENCY_RATIFICATION_GRACE_HOURS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(48);
    let expires_at = ratify_due_at + Duration::hours(grace_hours);
    payload_object.insert(
        "extension".to_owned(),
        json!({
            "byUserId": actor.id.to_string(),
            "byRole": actor.role,
            "at": super::support::iso_required(now),
            "days": body.days,
            "reason": body.reason,
            "previousRatifyDueAt": super::support::iso(Some(previous_due_at)),
        }),
    );

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    // Optimistic: only the request that still sees the deadline it read wins.
    let changed = sqlx::query(
        "UPDATE approval_requests
            SET ratify_due_at = $2, expires_at = $3, payload_diff_json = $4::jsonb, updated_at = $5
          WHERE id = $1::uuid AND state = 'PENDING_REVIEW' AND checker_user_id IS NULL
            AND ratify_due_at IS NOT DISTINCT FROM $6",
    )
    .bind(approval_id)
    .bind(ratify_due_at)
    .bind(expires_at)
    .bind(Value::Object(payload_object))
    .bind(now.naive_utc())
    .bind(approval.ratify_due_at)
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if changed != 1 {
        return Err(ApiError::new(
            409,
            "EMERGENCY_EXTENSION_CONFLICT",
            "The emergency action changed while it was being extended",
        ));
    }
    sqlx::query(
        "DELETE FROM deadline_stages WHERE subject_type = 'EMERGENCY_APPROVAL' AND subject_id = $1",
    )
    .bind(approval_id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "EMERGENCY_ACTION_EXTENDED",
        "MERCHANT",
        &approval.subject_id,
        json!({ "ratifyDueAt": super::support::iso(Some(previous_due_at)) }),
        json!({
            "ratifyDueAt": super::support::iso(Some(ratify_due_at)),
            "days": body.days,
            "reason": body.reason,
        }),
        Some(approval_id),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((
        StatusCode::OK,
        json!({
            "id": approval_id.to_string(),
            "ratifyDueAt": super::support::iso(Some(ratify_due_at)),
            "expiresAt": super::support::iso(Some(expires_at)),
            "extended": true,
        }),
    ))
}

pub(super) async fn withdraw(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(ntex::http::StatusCode, Value), ApiError> {
    use ntex::http::StatusCode;
    let approval_id = approval_id_from_path(request)?;
    let body = read_body(payload).await?;
    let map = body_object(&body)?;
    reject_unknown_keys(map, &["reason"])?;
    let reason = map
        .get("reason")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(ref r) = reason {
        let len = r.chars().count();
        if !(2..=2000).contains(&len) {
            return Err(invalid_field(
                "reason",
                "reason must be between 2 and 2000 characters",
            ));
        }
    }
    let actor = actor_context(principal, request)?;
    let approval = load_approval(state, approval_id).await?;
    if approval.maker_user_id != actor.id {
        return Err(ApiError::new(
            403,
            "APPROVAL_WITHDRAW_FORBIDDEN",
            "Only the maker can withdraw this request",
        ));
    }
    ensure_pending(&approval)?;
    let withdrawal_reason = match &reason {
        Some(r) => format!("WITHDRAWN_BY_MAKER: {r}"),
        None => "WITHDRAWN_BY_MAKER".to_owned(),
    };
    let subject_type = pg_domain_gov::normalize_approval_subject_type(&approval.subject_type);
    let now = Utc::now();
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let claimed = sqlx::query(
        "UPDATE approval_requests
            SET state = 'REJECTED', rejection_reason = $2, updated_at = $3
          WHERE id = $1::uuid AND state::text IN ('DRAFT', 'PENDING_REVIEW')",
    )
    .bind(approval_id)
    .bind(&withdrawal_reason)
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if claimed != 1 {
        return Err(ApiError::new(
            409,
            "APPROVAL_NOT_PENDING",
            "The approval request is not pending review",
        ));
    }
    match subject_type.as_str() {
        "ADJUSTMENT" => {
            sqlx::query(
                "UPDATE adjustments SET state = 'REJECTED'::\"AdjustmentState\", updated_at = $2
                  WHERE id = $1::text::uuid AND state::text IN ('DRAFT', 'PENDING_REVIEW')",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
        "JOIN_REQUEST" => {
            sqlx::query(
                "UPDATE join_requests SET status = 'IN_REVIEW', approval_request_id = NULL, updated_at = $2
                  WHERE id = $1::text::uuid",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
        "REGULATORY_REPORT_SCHEMA" => {
            sqlx::query(
                "UPDATE regulatory_report_schemas SET status = 'DRAFT', approval_request_id = NULL, updated_at = $2
                  WHERE id = $1::text::uuid AND status = 'PENDING_APPROVAL'",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
        "REGULATORY_REPORT" => {
            sqlx::query(
                "UPDATE regulatory_reports SET status = 'DRAFT', approval_request_id = NULL, updated_at = $2
                  WHERE id = $1::text::uuid AND status = 'PENDING_CHECKER'",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
        "OPERATOR_CASE" => {
            sqlx::query(
                "UPDATE operator_cases SET state = 'IN_PROGRESS', updated_at = $2
                  WHERE id = $1::text::uuid AND state = 'PENDING_CHECKER'",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
        "CASHOUT_REQUEST" => {
            // A withdrawn payout request must not stay executable. Only a still-PENDING row is
            // cancelled; an in-flight PROCESSING/COMPLETE payout is refused (the maker cannot undo
            // a ledger post with a withdrawal).
            let changed = sqlx::query(
                "UPDATE cashout_requests
                    SET state = 'REJECTED'::\"CashoutState\", updated_at = $2
                  WHERE id = $1::text::uuid AND state = 'PENDING'",
            )
            .bind(&approval.subject_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?
            .rows_affected();
            if changed == 0 {
                let current: Option<String> = sqlx::query_scalar(
                    "SELECT state::text FROM cashout_requests WHERE id = $1::text::uuid",
                )
                .bind(&approval.subject_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(crate::routes::common::database_error)?;
                if current.as_deref() != Some("REJECTED") {
                    return Err(ApiError::new(
                        409,
                        "CASHOUT_REQUEST_NOT_WITHDRAWABLE",
                        "The cash-out is already processing or complete and cannot be withdrawn",
                    )
                    .with_details(json!({ "cashoutState": current })));
                }
            }
            write_audit_with_approval_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "CASHOUT_REQUEST_WITHDRAWN",
                "CASHOUT_REQUEST",
                &approval.subject_id,
                json!({ "state": "PENDING" }),
                json!({ "state": "REJECTED", "reason": withdrawal_reason.clone() }),
                Some(approval_id),
            )
            .await?;
        }
        _ => {}
    }
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "APPROVAL_WITHDRAWN",
        &subject_type,
        &approval.subject_id,
        json!({ "state": approval.state }),
        json!({ "state": "REJECTED", "rejectionReason": withdrawal_reason }),
        Some(approval_id),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((
        StatusCode::OK,
        json!({ "id": approval_id.to_string(), "state": "REJECTED", "withdrawn": true }),
    ))
}

// ---------------------------------------------------------------- BACKUP_POLICY

struct BackupPolicy {
    full_cron: String,
    delta_cron: String,
    drill_cron: String,
    full_retention_days: i64,
    wal_retention_days: i64,
    alert_lag_seconds: i64,
}

struct BackupPolicyExecution {
    state: &'static str,
    policy: Value,
}

/// `executeBackupPolicyApproval` (`api/internal/backups.ts:429-532`).
async fn execute_backup_policy_approval(
    state: &AppState,
    actor: &AuditActor,
    approval_id: Uuid,
    payload: &Value,
    risk_acceptance_note: Option<&str>,
) -> Result<BackupPolicyExecution, ApiError> {
    let checker_role = actor.role.to_ascii_uppercase();
    if !matches!(checker_role.as_str(), "SECURITY_ADMIN" | "FINANCE") {
        return Err(ApiError::new(
            403,
            "BACKUP_POLICY_CHECKER_ROLE_REQUIRED",
            "A backup policy must be checked by a Security Admin or Finance user",
        ));
    }
    if !backup_daemon_configured() {
        return Err(ApiError::new(
            503,
            "BACKUP_DAEMON_NOT_CONFIGURED",
            "The backup daemon is not configured for this deployment",
        ));
    }
    let policy = parse_backup_policy(payload)?;
    // Claim first: only one caller can move the request out of its pending state.
    let claimed = sqlx::query(
        "UPDATE approval_requests SET state = 'APPROVED', checker_user_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid AND state IN ('PENDING_REVIEW', 'DRAFT')",
    )
    .bind(approval_id)
    .bind(actor.id)
    .bind(Utc::now().naive_utc())
    .execute(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if claimed != 1 {
        return Err(ApiError::new(
            409,
            "APPROVAL_NOT_PENDING",
            "The approval request is not pending review",
        ));
    }
    let daemon_policy = match put_backup_policy(&policy, actor.id).await {
        Ok(policy) => policy,
        Err(error) => {
            // The daemon did not take the policy: give the request back so it can be retried.
            let _ = sqlx::query(
                "UPDATE approval_requests
                    SET state = 'PENDING_REVIEW', checker_user_id = NULL, updated_at = $3
                  WHERE id = $1::uuid AND state = 'APPROVED' AND checker_user_id = $2::uuid",
            )
            .bind(approval_id)
            .bind(actor.id)
            .bind(Utc::now().naive_utc())
            .execute(&state.pools.main)
            .await;
            return Err(error);
        }
    };
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE approval_requests
            SET state = 'EXECUTED', checker_user_id = $2::uuid,
                risk_acceptance_note = COALESCE($3, risk_acceptance_note),
                base_version = COALESCE(base_version, 0) + 1, updated_at = $4
          WHERE id = $1::uuid",
    )
    .bind(approval_id)
    .bind(actor.id)
    .bind(risk_acceptance_note)
    .bind(Utc::now().naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_audit_with_approval_on(
        &mut tx,
        actor,
        state.pools.audit.is_some(),
        "BACKUP_POLICY_UPDATED",
        "BACKUP_POLICY",
        &approval_id.to_string(),
        payload.clone(),
        json!({
            "policy": daemon_policy,
            "approvalRequestId": approval_id.to_string(),
            "checksum": pg_crypto::sha256_hex(daemon_policy.to_string().as_bytes()),
        }),
        Some(approval_id),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(BackupPolicyExecution {
        state: "EXECUTED",
        policy: daemon_policy,
    })
}

/// The `backupPolicySchema` fields the daemon update reads.
fn parse_backup_policy(payload: &Value) -> Result<BackupPolicy, ApiError> {
    let Some(record) = payload.as_object() else {
        return Err(ApiError::new(
            400,
            "INVALID_BODY",
            "The approval payload is not a backup policy",
        ));
    };
    let cron = |field: &str| -> Result<String, ApiError> {
        let text = record
            .get(field)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        if text.split_whitespace().count() != 5 {
            return Err(ApiError::new(
                400,
                "INVALID_BODY",
                format!("{field} must be a five-field cron expression"),
            ));
        }
        Ok(text.to_owned())
    };
    let integer = |field: &str, max: i64| -> Result<i64, ApiError> {
        let value = record
            .get(field)
            .and_then(|value| {
                value
                    .as_i64()
                    .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
            })
            .unwrap_or(0);
        if !(1..=max).contains(&value) {
            return Err(ApiError::new(
                400,
                "INVALID_BODY",
                format!("{field} must be between 1 and {max}"),
            ));
        }
        Ok(value)
    };
    Ok(BackupPolicy {
        full_cron: cron("fullCron")?,
        delta_cron: cron("deltaCron")?,
        drill_cron: cron("drillCron")?,
        full_retention_days: integer("fullRetentionDays", 3_650)?,
        wal_retention_days: integer("walRetentionDays", 3_650)?,
        alert_lag_seconds: integer("alertLagSeconds", 86_400)?,
    })
}

/// `isBackupDaemonConfigured`.
fn backup_daemon_configured() -> bool {
    std::env::var("BACKUP_DAEMON_URL")
        .ok()
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

/// `backupControlClient.updatePolicy` (`PUT /v1/policy`).
///
/// Local copy of the client in `admin_extras/backup_client.rs`: this build has no shared backup
/// control client, and the write half did not exist there.
async fn put_backup_policy(policy: &BackupPolicy, updated_by: Uuid) -> Result<Value, ApiError> {
    let base = std::env::var("BACKUP_DAEMON_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::new(
                503,
                "BACKUP_DAEMON_NOT_CONFIGURED",
                "The backup daemon is not configured for this deployment",
            )
        })?;
    let url = format!("{base}/v1/policy");
    let timeout_ms = std::env::var("BACKUP_DAEMON_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .map_or(15_000, |value| value.min(120_000));
    let client = build_backup_client(&url)?;
    let response = client
        .put(url.as_str())
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .header("accept", "application/json")
        .header("content-type", "application/json")
        .send_json(&json!({
            "fullCron": policy.full_cron.clone(),
            "deltaCron": policy.delta_cron.clone(),
            "drillCron": policy.drill_cron.clone(),
            "fullRetentionDays": policy.full_retention_days,
            "walRetentionDays": policy.wal_retention_days,
            "alertLagSeconds": policy.alert_lag_seconds,
            "updatedBy": updated_by.to_string(),
        }))
        .await
        .map_err(|_| {
            ApiError::new(
                502,
                "BACKUP_DAEMON_UNREACHABLE",
                "The backup daemon could not be reached",
            )
        })?;
    let status = response.status().as_u16();
    let bytes = response.body().limit(8 * 1024 * 1024).await.map_err(|_| {
        ApiError::new(
            502,
            "BACKUP_DAEMON_UNREACHABLE",
            "The backup daemon answer could not be read",
        )
    })?;
    let text = String::from_utf8_lossy(&bytes);
    let parsed: Value = serde_json::from_str(text.trim()).unwrap_or_else(|_| json!({}));
    if (200..300).contains(&status) {
        return Ok(parsed.get("policy").cloned().unwrap_or(parsed));
    }
    let message = parsed
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .map_or_else(
            || format!("Backup daemon returned HTTP {status}"),
            str::to_owned,
        );
    Err(ApiError::new(502, "BACKUP_DAEMON_ERROR", message))
}

fn build_backup_client(url: &str) -> Result<ntex::client::Client, ApiError> {
    let builder = ntex::client::Client::builder();
    let builder = if url.starts_with("https:") {
        let (ca, cert, key) = (
            std::env::var("BACKUP_DAEMON_CA_CERT_PATH").ok(),
            std::env::var("BACKUP_DAEMON_CLIENT_CERT_PATH").ok(),
            std::env::var("BACKUP_DAEMON_CLIENT_KEY_PATH").ok(),
        );
        match (ca, cert, key) {
            (Some(ca), Some(cert), Some(key)) => {
                let paths = pg_mtls::ClientTlsPaths {
                    ca_cert: ca.trim().into(),
                    client_cert: cert.trim().into(),
                    client_key: key.trim().into(),
                };
                let tls = pg_mtls::client_config(&paths).map_err(|error| {
                    ApiError::new(500, "BACKUP_CLIENT_TLS_INVALID", error.to_string())
                })?;
                builder.rustls((*tls.config).clone())
            }
            _ => builder,
        }
    } else {
        builder
    };
    Ok(builder.build(ntex::SharedCfg::default()))
}

// ---------------------------------------------------------------- guards and helpers

struct ApprovalRow {
    subject_type: String,
    subject_id: String,
    payload_diff_json: Value,
    maker_user_id: Uuid,
    checker_user_id: Option<Uuid>,
    state: String,
    mode: String,
    /// `USER` approvals carry the staff-user fingerprint here. `APPLICATION` has no numeric
    /// `version` column, so its producers keep optimistic state in the payload
    /// (`baseUpdatedAt`/`fromStatus`) and this column stays `NULL` for that subject.
    base_version: Option<i32>,
    expires_at: Option<NaiveDateTime>,
    ratify_due_at: Option<NaiveDateTime>,
}

async fn load_approval(state: &AppState, approval_id: Uuid) -> Result<ApprovalRow, ApiError> {
    let row = sqlx::query(
        "SELECT subject_type, subject_id, payload_diff_json, maker_user_id, checker_user_id,
                state::text AS state, mode::text AS mode, base_version, expires_at, ratify_due_at
           FROM approval_requests WHERE id = $1::uuid",
    )
    .bind(approval_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Err(ApiError::new(
            404,
            "APPROVAL_REQUEST_NOT_FOUND",
            "The approval request does not exist",
        ));
    };
    Ok(ApprovalRow {
        subject_type: row.get("subject_type"),
        subject_id: row.get("subject_id"),
        payload_diff_json: row.get("payload_diff_json"),
        maker_user_id: row.get("maker_user_id"),
        checker_user_id: row.get("checker_user_id"),
        state: row.get("state"),
        mode: row.get("mode"),
        base_version: row.get("base_version"),
        expires_at: row.get("expires_at"),
        ratify_due_at: row.get("ratify_due_at"),
    })
}

/// `checkerUserId` is advisory metadata: when a caller sends it, it must name the authenticated
/// checker (never a second identity).
fn assert_checker_matches(
    checker_user_id: Option<&str>,
    actor: &AuditActor,
) -> Result<(), ApiError> {
    let Some(expected) = checker_user_id else {
        return Ok(());
    };
    // Canonical UUID comparison: a valid UUID in upper-case, simple or braced form names the same
    // checker as the canonical lowercase hyphenated `actor.id` string. Malformed values mismatch.
    let matches = Uuid::parse_str(expected.trim())
        .map(|parsed| parsed == actor.id)
        .unwrap_or(false);
    if !matches {
        return Err(ApiError::new(
            403,
            "CHECKER_USER_MISMATCH",
            "checkerUserId must match the authenticated checker",
        ));
    }
    Ok(())
}

/// `baseVersion`: when both the request and the approval row carry one, they must agree.
fn assert_approval_base_version(
    approval: &ApprovalRow,
    base_version: Option<i32>,
) -> Result<(), ApiError> {
    let (Some(expected), Some(current)) = (base_version, approval.base_version) else {
        return Ok(());
    };
    if expected != current {
        return Err(ApiError::new(
            409,
            "APPROVAL_VERSION_CONFLICT",
            "The approval request changed after this form was opened",
        )
        .with_details(json!({ "baseVersion": expected, "currentVersion": current })));
    }
    Ok(())
}

/// `claimPendingApproval`.
async fn claim_pending_approval(
    tx: &mut PgConnection,
    approval_id: Uuid,
    checker_user_id: Uuid,
) -> Result<(), ApiError> {
    let claimed = sqlx::query(
        "UPDATE approval_requests SET checker_user_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid AND state IN ('PENDING_REVIEW', 'DRAFT')",
    )
    .bind(approval_id)
    .bind(checker_user_id)
    .bind(Utc::now().naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if claimed != 1 {
        return Err(ApiError::new(
            409,
            "APPROVAL_NOT_PENDING",
            "The approval request is not pending review",
        ));
    }
    Ok(())
}

/// `approvalIsExpired`.
#[must_use]
fn approval_is_expired(expires_at: Option<NaiveDateTime>, now: DateTime<Utc>) -> bool {
    expires_at.is_some_and(|expires| expires < now.naive_utc())
}

/// `ensure_pending`.
fn ensure_pending(approval: &ApprovalRow) -> Result<(), ApiError> {
    if PENDING_STATES.contains(&approval.state.as_str()) {
        return Ok(());
    }
    Err(ApiError::new(
        409,
        "APPROVAL_NOT_PENDING",
        "The approval request is not pending review",
    ))
}

/// `assertCheckerAuthority`: `approval:check` is necessary even though the policy also accepts
/// `approval:write`.
fn require_checker_authority(principal: Option<&Principal>) -> Result<(), ApiError> {
    if has_authority(principal, "approval:check") {
        return Ok(());
    }
    Err(ApiError::new(
        403,
        "APPROVAL_CHECKER_AUTHORITY_REQUIRED",
        "The principal is not authorised to check approvals",
    ))
}

#[must_use]
fn has_authority(principal: Option<&Principal>, authority: &str) -> bool {
    principal
        .map(|principal| {
            principal
                .authorities
                .iter()
                .any(|entry| entry == authority || entry == "*")
        })
        .unwrap_or(false)
}

/// `actorFromRequest`: a human staff principal that is not the automation identity.
fn actor_context(
    principal: Option<&Principal>,
    request: &HttpRequest,
) -> Result<AuditActor, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            403,
            "APPROVAL_PRINCIPAL_REQUIRED",
            "A human user principal is required for maker-checker operations",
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
    Ok(AuditActor {
        id,
        role,
        email: None,
        merchant_id: principal
            .merchant_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
        request_id: crate::http::request_id(request),
        client_ip: crate::routes::write_support::client_ip(request),
        user_agent: request
            .headers()
            .get("x-client-user-agent")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    })
}

/// `assertCheckerIsNotMaker`.
fn assert_checker_is_not_maker(maker: &Uuid, checker: &str) -> Result<(), ApiError> {
    if maker.to_string() == checker {
        return Err(ApiError::new(
            409,
            "APPROVAL_MAKER_EQUALS_CHECKER",
            "The maker and the checker must be different users",
        ));
    }
    Ok(())
}

/// `joinRequest?.onboardingChannel === "ADMIN_ASSISTED" && submittedByUserId === actor`.
async fn assert_join_request_maker(
    state: &AppState,
    approval: &ApprovalRow,
    actor_id: Uuid,
    subject_type: &str,
) -> Result<(), ApiError> {
    if subject_type != "JOIN_REQUEST" {
        return Ok(());
    }
    let row = sqlx::query(
        "SELECT onboarding_channel::text AS onboarding_channel, submitted_by_user_id
           FROM join_requests WHERE id = $1::text::uuid",
    )
    .bind(&approval.subject_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(row) = row {
        let channel: String = row.get("onboarding_channel");
        let submitted_by: Uuid = row.get("submitted_by_user_id");
        if channel == "ADMIN_ASSISTED" && submitted_by == actor_id {
            return Err(ApiError::new(
                403,
                "JOIN_REQUEST_MAKER_CANNOT_CHECK",
                "The operator who prepared an admin-assisted onboarding cannot check its approval",
            ));
        }
    }
    Ok(())
}

/// `merchantApprovalKind`: `EDIT` for a bare patch, otherwise the payload `kind`.
#[must_use]
pub fn merchant_approval_kind(payload: &Value) -> String {
    if payload.is_array() {
        return "EDIT".to_owned();
    }
    payload
        .get("kind")
        .and_then(Value::as_str)
        .map(|kind| kind.to_ascii_uppercase())
        .unwrap_or_else(|| "EDIT".to_owned())
}

/// `merchantApprovalCheckerAllowed` (`admin.ts:4894-4917`).
#[must_use]
pub fn merchant_checker_allowed(role: &str, payload: &Value) -> bool {
    let kind = merchant_approval_kind(payload);
    if matches!(
        kind.as_str(),
        "SUSPEND" | "SUSPEND_EMERGENCY" | "REINSTATE" | "CLOSE"
    ) {
        return matches!(role, "COMPLIANCE" | "MLRO");
    }
    if kind == "EDIT" {
        let Some(patch) = payload
            .as_array()
            .or_else(|| payload.get("patch").and_then(Value::as_array))
        else {
            return false;
        };
        let mut financial = false;
        let mut compliance = false;
        for entry in patch {
            let field = entry
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim_start_matches('/')
                .split('/')
                .next()
                .unwrap_or_default();
            match field {
                "commissionReceivableCeiling" | "negativeBalanceCeiling" => financial = true,
                "legalName"
                | "taxId"
                | "registrationNo"
                | "businessCategory"
                | "payoutBankDetailsJson"
                | "riskTier"
                | "kybStatus"
                | "contactEmail"
                | "contactPhone" => compliance = true,
                _ => {}
            }
        }
        if financial && !compliance {
            return matches!(role, "FINANCE" | "COMPLIANCE" | "MLRO");
        }
        if compliance {
            return matches!(role, "COMPLIANCE" | "MLRO");
        }
    }
    role != "SUPPORT"
}

fn assert_merchant_checker(
    subject_type: &str,
    role: &str,
    payload: &Value,
) -> Result<(), ApiError> {
    if subject_type == "MERCHANT" && !merchant_checker_allowed(role, payload) {
        return Err(ApiError::new(
            403,
            "MERCHANT_CHECKER_DOMAIN_FORBIDDEN",
            "The principal's role cannot check this merchant change",
        ));
    }
    Ok(())
}

/// `adjustmentApprovalCheckerAllowed`.
fn assert_adjustment_checker(
    subject_type: &str,
    role: &str,
    rejecting: bool,
) -> Result<(), ApiError> {
    if subject_type != "ADJUSTMENT" {
        return Ok(());
    }
    if rejecting {
        if role != "FINANCE" {
            return Err(ApiError::new(
                403,
                "ADJUSTMENT_CHECKER_DOMAIN_FORBIDDEN",
                "Only a finance checker can reject a money adjustment",
            ));
        }
        return Ok(());
    }
    if role != "FINANCE" {
        return Err(ApiError::new(
            403,
            "ADJUSTMENT_CHECKER_DOMAIN_FORBIDDEN",
            "An adjustment may only be checked by a finance user",
        ));
    }
    Ok(())
}

/// The approval id from the path (`/approvals/:id/{approve,reject,extend-emergency}`).
fn approval_id_from_path(request: &HttpRequest) -> Result<Uuid, ApiError> {
    let segments: Vec<&str> = request
        .path()
        .trim_end_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let raw = segments
        .len()
        .checked_sub(2)
        .and_then(|index| segments.get(index))
        .copied()
        .unwrap_or_default();
    if raw.is_empty()
        || raw.len() > 64
        || !raw.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
    {
        return Err(ApiError::new(
            400,
            "INVALID_BODY",
            "The approval id is invalid",
        ));
    }
    Uuid::parse_str(raw).map_err(|_| {
        ApiError::new(
            404,
            "APPROVAL_REQUEST_NOT_FOUND",
            "The approval request does not exist",
        )
    })
}

/// Finish the audit trail of a decision (`APPROVAL_DECISION_CHECKLIST`).
async fn write_checklist_audit(
    state: &AppState,
    actor: &AuditActor,
    approval_id: Uuid,
    decision: &str,
    checklist: &[String],
) -> Result<(), ApiError> {
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    write_audit_with_approval_on(
        &mut tx,
        actor,
        state.pools.audit.is_some(),
        "APPROVAL_DECISION_CHECKLIST",
        "APPROVAL_REQUEST",
        &approval_id.to_string(),
        json!({}),
        json!({ "decision": decision, "checklist": checklist }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(())
}

/// Map a governance failure onto the API envelope.
fn gov_error(error: pg_gov_exec::GovExecError) -> ApiError {
    let mut mapped = ApiError::new(error.status, error.code, error.message);
    if let Some(details) = error.details {
        mapped = mapped.with_details(details);
    }
    mapped
}

// ---------------------------------------------------------------- body parsing

async fn read_body(payload: Payload) -> Result<Value, ApiError> {
    let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
    if bytes.is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    crate::http::parse_json_body(&bytes)
}

fn body_object(body: &Value) -> Result<&Map<String, Value>, ApiError> {
    match body {
        Value::Null => Ok(static_empty()),
        Value::Object(map) => Ok(map),
        _ => Err(ApiError::new(
            400,
            "INVALID_BODY",
            "The request body must be a JSON object",
        )),
    }
}

fn static_empty() -> &'static Map<String, Value> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(Map::new)
}

fn invalid_field(path: &str, message: &str) -> ApiError {
    ApiError::new(400, "INVALID_BODY", message).with_details(json!([{
        "path": [path],
        "code": "custom",
        "message": message,
    }]))
}

fn reject_unknown_keys(map: &Map<String, Value>, allowed: &[&str]) -> Result<(), ApiError> {
    let unknown: Vec<&String> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    Err(ApiError::new(
        400,
        "INVALID_BODY",
        "The request body contains an unknown field",
    )
    .with_details(json!([{
        "path": [],
        "code": "unrecognized_keys",
        "keys": unknown,
    }])))
}

fn optional_string(
    map: &Map<String, Value>,
    key: &str,
    max: usize,
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            if value.chars().count() > max {
                return Err(invalid_field(key, &format!("{key} is too long")));
            }
            Ok(Some(value.clone()))
        }
        Some(_) => Err(invalid_field(key, &format!("{key} must be a string"))),
    }
}

fn optional_version(map: &Map<String, Value>) -> Result<Option<i32>, ApiError> {
    match map.get("baseVersion") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .filter(|value| *value >= 1)
            .map(Some)
            .ok_or_else(|| invalid_field("baseVersion", "baseVersion must be a positive integer")),
        Some(_) => Err(invalid_field(
            "baseVersion",
            "baseVersion must be a positive integer",
        )),
    }
}

fn optional_identifier(map: &Map<String, Value>, key: &str) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.trim().is_empty() && value.chars().count() <= 64 => {
            Ok(Some(value.trim().to_owned()))
        }
        Some(_) => Err(invalid_field(key, &format!("{key} is invalid"))),
    }
}

fn checklist_field(map: &Map<String, Value>) -> Result<Vec<String>, ApiError> {
    let Some(value) = map.get("checklist") else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(items) = value.as_array() else {
        return Err(invalid_field("checklist", "checklist must be an array"));
    };
    if items.len() > 10 {
        return Err(invalid_field("checklist", "checklist has too many entries"));
    }
    let allowed = [
        "DIFF_REVIEWED",
        "SUBJECT_CONTEXT_REVIEWED",
        "MAKER_CHECKER_SEPARATION_VERIFIED",
        "RISK_ASSESSED",
    ];
    let mut checklist = Vec::with_capacity(items.len());
    for item in items {
        let Some(entry) = item.as_str() else {
            return Err(invalid_field(
                "checklist",
                "checklist entries must be strings",
            ));
        };
        if !allowed.contains(&entry) {
            return Err(invalid_field(
                "checklist",
                "checklist entry is not supported",
            ));
        }
        checklist.push(entry.to_owned());
    }
    Ok(checklist)
}

struct ApproveBody {
    notes: Option<String>,
    risk_acceptance_note: Option<String>,
    outcome: Option<String>,
    checklist: Vec<String>,
    /// Optional optimistic check against `approval_requests.base_version`.
    base_version: Option<i32>,
    /// Optional checker assertion; when present it must match the authenticated principal.
    checker_user_id: Option<String>,
}

impl ApproveBody {
    fn parse(body: &Value) -> Result<Self, ApiError> {
        let map = body_object(body)?;
        reject_unknown_keys(
            map,
            &[
                "notes",
                "riskAcceptanceNote",
                "outcome",
                "checklist",
                "baseVersion",
                "checkerUserId",
            ],
        )?;
        let outcome = match map.get("outcome") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if matches!(value.as_str(), "WON" | "LOST") => {
                Some(value.clone())
            }
            Some(_) => return Err(invalid_field("outcome", "outcome must be WON or LOST")),
        };
        Ok(Self {
            notes: optional_string(map, "notes", 2000)?,
            risk_acceptance_note: optional_string(map, "riskAcceptanceNote", 2000)?,
            outcome,
            checklist: checklist_field(map)?,
            base_version: optional_version(map)?,
            checker_user_id: optional_identifier(map, "checkerUserId")?,
        })
    }
}

struct RejectBody {
    reason: String,
    comment: Option<String>,
    outcome: Option<String>,
    risk_acceptance_note: Option<String>,
    checklist: Vec<String>,
    base_version: Option<i32>,
    checker_user_id: Option<String>,
}

impl RejectBody {
    fn parse(body: &Value) -> Result<Self, ApiError> {
        let map = body_object(body)?;
        reject_unknown_keys(
            map,
            &[
                "reason",
                "comment",
                "outcome",
                "riskAcceptanceNote",
                "checklist",
                "baseVersion",
                "checkerUserId",
            ],
        )?;
        let reason = map
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| invalid_field("reason", "reason is required"))?;
        let length = reason.chars().count();
        if !(2..=2000).contains(&length) {
            return Err(invalid_field(
                "reason",
                "reason must be between 2 and 2000 characters",
            ));
        }
        let outcome = match map.get("outcome") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if matches!(value.as_str(), "WON" | "LOST") => {
                Some(value.clone())
            }
            Some(_) => return Err(invalid_field("outcome", "outcome must be WON or LOST")),
        };
        Ok(Self {
            reason,
            comment: optional_string(map, "comment", 2000)?,
            outcome,
            risk_acceptance_note: optional_string(map, "riskAcceptanceNote", 2000)?,
            checklist: checklist_field(map)?,
            base_version: optional_version(map)?,
            checker_user_id: optional_identifier(map, "checkerUserId")?,
        })
    }
}

struct ExtendBody {
    days: i64,
    reason: String,
}

impl ExtendBody {
    fn parse(body: &Value) -> Result<Self, ApiError> {
        let map = body_object(body)?;
        reject_unknown_keys(map, &["days", "reason"])?;
        let days = map
            .get("days")
            .and_then(|value| {
                value
                    .as_i64()
                    .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
            })
            .ok_or_else(|| invalid_field("days", "days is required"))?;
        if !(1..=7).contains(&days) {
            return Err(invalid_field("days", "days must be between 1 and 7"));
        }
        let reason = map
            .get("reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        let length = reason.chars().count();
        if !(10..=2000).contains(&length) {
            return Err(invalid_field(
                "reason",
                "reason must be between 10 and 2000 characters",
            ));
        }
        Ok(Self {
            days,
            reason: reason.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merchant_kind_and_checker_domain_match_the_typescript() {
        assert_eq!(merchant_approval_kind(&json!([])), "EDIT");
        assert_eq!(
            merchant_approval_kind(&json!({ "kind": "suspend_emergency" })),
            "SUSPEND_EMERGENCY"
        );
        assert!(merchant_checker_allowed(
            "COMPLIANCE",
            &json!({ "kind": "SUSPEND" })
        ));
        assert!(!merchant_checker_allowed(
            "FINANCE",
            &json!({ "kind": "CLOSE" })
        ));
        let financial = json!({
            "kind": "EDIT",
            "patch": [{ "op": "replace", "path": "/negativeBalanceCeiling", "value": "0" }]
        });
        assert!(merchant_checker_allowed("FINANCE", &financial));
        assert!(!merchant_checker_allowed("OPERATOR", &financial));
        let compliance = json!({
            "kind": "EDIT",
            "patch": [{ "op": "replace", "path": "/legalName", "value": "x" }]
        });
        assert!(!merchant_checker_allowed("FINANCE", &compliance));
        assert!(merchant_checker_allowed("MLRO", &compliance));
        assert!(merchant_checker_allowed(
            "OPERATOR",
            &json!({ "kind": "EDIT", "patch": [] })
        ));
        assert!(!merchant_checker_allowed(
            "SUPPORT",
            &json!({ "kind": "EDIT", "patch": [] })
        ));
        // Bare JSON Patch arrays must obey the same financial/compliance gates.
        let bare_financial =
            json!([{ "op": "replace", "path": "/negativeBalanceCeiling", "value": "0" }]);
        assert!(merchant_checker_allowed("FINANCE", &bare_financial));
        assert!(!merchant_checker_allowed("OPERATOR", &bare_financial));
        let bare_compliance =
            json!([{ "op": "replace", "path": "/payoutBankDetailsJson", "value": {} }]);
        assert!(!merchant_checker_allowed("FINANCE", &bare_compliance));
        assert!(!merchant_checker_allowed("OPERATOR", &bare_compliance));
        assert!(merchant_checker_allowed("COMPLIANCE", &bare_compliance));
        assert!(merchant_checker_allowed("MLRO", &bare_compliance));
        // Missing patch array on EDIT fails closed.
        assert!(!merchant_checker_allowed(
            "MLRO",
            &json!({ "kind": "EDIT" })
        ));
    }

    #[test]
    fn approve_body_is_strict() {
        let parsed = ApproveBody::parse(&json!({
            "notes": "checked",
            "outcome": "WON",
            "checklist": ["DIFF_REVIEWED"],
        }))
        .expect("valid");
        assert_eq!(parsed.outcome.as_deref(), Some("WON"));
        assert_eq!(parsed.checklist, vec!["DIFF_REVIEWED"]);
        let parsed = ApproveBody::parse(&json!({
            "baseVersion": 4,
            "checkerUserId": "11111111-1111-4111-8111-111111111111",
        }))
        .expect("versioned approval");
        assert_eq!(parsed.base_version, Some(4));
        assert_eq!(
            parsed.checker_user_id.as_deref(),
            Some("11111111-1111-4111-8111-111111111111")
        );
        assert!(ApproveBody::parse(&json!({ "baseVersion": 0 })).is_err());
        assert!(ApproveBody::parse(&json!({ "unexpected": true })).is_err());
        assert!(ApproveBody::parse(&json!({ "outcome": "DRAW" })).is_err());
        assert!(ApproveBody::parse(&json!([])).is_err());
        assert!(ApproveBody::parse(&Value::Null).is_ok());
    }

    #[test]
    fn reject_and_extend_bodies_keep_their_limits() {
        assert!(RejectBody::parse(&json!({ "reason": "no" })).is_ok());
        assert!(RejectBody::parse(&json!({ "reason": "x" })).is_err());
        assert!(RejectBody::parse(&json!({})).is_err());
        let parsed = RejectBody::parse(&json!({
            "reason": "missing evidence",
            "comment": "see attached statement",
            "outcome": "LOST",
            "riskAcceptanceNote": "accepted by risk",
            "baseVersion": 7,
            "checkerUserId": "11111111-1111-4111-8111-111111111111",
        }))
        .expect("valid reject");
        assert_eq!(parsed.base_version, Some(7));
        assert_eq!(parsed.comment.as_deref(), Some("see attached statement"));
        assert_eq!(parsed.outcome.as_deref(), Some("LOST"));
        assert_eq!(
            parsed.risk_acceptance_note.as_deref(),
            Some("accepted by risk")
        );
        assert!(RejectBody::parse(&json!({ "reason": "no", "comment": "x" })).is_ok());
        assert!(ExtendBody::parse(&json!({ "days": 3, "reason": "independent review" })).is_ok());
        assert!(ExtendBody::parse(&json!({ "days": 8, "reason": "independent review" })).is_err());
        assert!(ExtendBody::parse(&json!({ "days": 3, "reason": "short" })).is_err());
    }

    #[test]
    fn approval_base_version_and_checker_user_are_validated() {
        let actor = AuditActor {
            id: uuid::Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("uuid"),
            role: "FINANCE".to_owned(),
            email: None,
            merchant_id: None,
            request_id: None,
            client_ip: None,
            user_agent: None,
        };
        assert!(
            assert_checker_matches(Some("11111111-1111-4111-8111-111111111111"), &actor).is_ok()
        );
        // UUIDs compare canonically: upper-case, simple and braced forms name the same checker.
        assert!(assert_checker_matches(
            Some(
                "11111111-1111-4111-8111-111111111111"
                    .to_uppercase()
                    .as_str()
            ),
            &actor
        )
        .is_ok());
        assert!(assert_checker_matches(Some("11111111111141118111111111111111"), &actor).is_ok());
        assert!(
            assert_checker_matches(Some("22222222-2222-4222-8222-222222222222"), &actor).is_err()
        );
        assert!(assert_checker_matches(Some("not-a-uuid"), &actor).is_err());
        assert!(assert_checker_matches(None, &actor).is_ok());
        // Wildcard staff authority satisfies the checker authority check.
        let mut principal = Principal {
            kind: pg_domain_auth::PrincipalKind::Session,
            user_id: Some(actor.id.to_string()),
            role: Some("COMPLIANCE".to_owned()),
            merchant_id: None,
            application_id: None,
            authorities: vec!["*".to_owned()],
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(pg_domain_auth::Channel::Admin),
            app_scope_ids: Vec::new(),
        };
        assert!(require_checker_authority(Some(&principal)).is_ok());
        principal.authorities = vec!["approval:write".to_owned()];
        assert_eq!(
            require_checker_authority(Some(&principal))
                .expect_err("approval:write alone is not checker authority")
                .code,
            "APPROVAL_CHECKER_AUTHORITY_REQUIRED"
        );
        let approval = ApprovalRow {
            subject_type: "COMMISSION_PROFILE".to_owned(),
            subject_id: "x".to_owned(),
            payload_diff_json: json!({}),
            maker_user_id: uuid::Uuid::new_v4(),
            checker_user_id: None,
            state: "PENDING_REVIEW".to_owned(),
            mode: "STANDARD".to_owned(),
            base_version: Some(3),
            expires_at: None,
            ratify_due_at: None,
        };
        assert!(assert_approval_base_version(&approval, Some(3)).is_ok());
        assert!(assert_approval_base_version(&approval, None).is_ok());
        assert!(assert_approval_base_version(&approval, Some(2)).is_err());
    }

    #[test]
    fn backup_policy_requires_five_field_crons_and_bounded_retention() {
        let valid = json!({
            "fullCron": "0 2 * * 0",
            "deltaCron": "0 2 * * 1-6",
            "drillCron": "0 4 * * 0",
            "fullRetentionDays": 30,
            "walRetentionDays": 7,
            "alertLagSeconds": 900,
        });
        assert!(parse_backup_policy(&valid).is_ok());
        let mut invalid = valid.clone();
        invalid["fullCron"] = json!("0 2 * *");
        assert!(parse_backup_policy(&invalid).is_err());
        let mut invalid = valid.clone();
        invalid["walRetentionDays"] = json!(0);
        assert!(parse_backup_policy(&invalid).is_err());
        let mut invalid = valid;
        invalid["alertLagSeconds"] = json!(90_000);
        assert!(parse_backup_policy(&invalid).is_err());
    }

    #[test]
    fn expiry_and_pending_checks() {
        let now = Utc::now();
        assert!(!approval_is_expired(None, now));
        assert!(approval_is_expired(
            Some((now - Duration::minutes(1)).naive_utc()),
            now
        ));
        assert!(!approval_is_expired(
            Some((now + Duration::minutes(1)).naive_utc()),
            now
        ));
        let approval = ApprovalRow {
            subject_type: "MERCHANT".to_owned(),
            subject_id: "m".to_owned(),
            payload_diff_json: json!({}),
            maker_user_id: Uuid::nil(),
            checker_user_id: None,
            state: "PENDING_REVIEW".to_owned(),
            mode: "STANDARD".to_owned(),
            base_version: None,
            expires_at: None,
            ratify_due_at: None,
        };
        assert!(ensure_pending(&approval).is_ok());
        let mut executed = approval;
        executed.state = "EXECUTED".to_owned();
        assert_eq!(
            ensure_pending(&executed).expect_err("closed").code,
            "APPROVAL_NOT_PENDING"
        );
    }
}

/// Database-gated coverage of the executable governance subjects (ADJUSTMENT, AML RELEASE, WALLET,
/// MERCHANT).
///
/// They run against `PG_TEST_DATABASE_URL` (default
/// `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`, schema 46) and skip with a
/// message when that database is unreachable, so the suite is green on a machine without
/// PostgreSQL. The journal, audit and approval tables are append-only, so every test seeds inside
/// its own transaction, executes and **rolls back**; nothing it creates survives.
#[cfg(test)]
mod live_governance {
    use std::time::Duration;

    use chrono::Utc;
    use pg_gov_exec::common::{ApprovalSubjectLike, AuditContext, ExecutionInput, GovExecResult};
    use pg_gov_exec::templates::{
        post_entry, AccountSelector, AccountType, JournalTemplate, LedgerLineTemplate, PostContext,
        PostOptions,
    };
    use rust_decimal::Decimal;
    use serde_json::{json, Value};
    use sqlx::{PgConnection, PgPool, Row};
    use uuid::Uuid;

    const DEFAULT_TEST_DATABASE_URL: &str =
        "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
    const CURRENCY: &str = "LYD";

    async fn test_pool() -> Option<PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned());
        let attempt = async {
            PgPool::connect(&url)
                .await
                .map_err(|error| error.to_string())
        };
        let pool = match tokio::time::timeout(Duration::from_secs(3), attempt).await {
            Ok(Ok(pool)) => pool,
            _ => {
                eprintln!("skip: PostgreSQL not reachable at {url}");
                return None;
            }
        };
        if sqlx::query_scalar::<_, String>("SELECT current_setting('server_version')")
            .fetch_one(&pool)
            .await
            .is_err()
        {
            eprintln!("skip: PostgreSQL session failed at {url}");
            return None;
        }
        Some(pool)
    }

    fn dec(raw: &str) -> Decimal {
        use std::str::FromStr;
        Decimal::from_str(raw).expect("test decimal")
    }

    async fn seed_user(conn: &mut PgConnection, role: &str) -> Uuid {
        let id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        sqlx::query(
            "INSERT INTO users (id, created_at, updated_at, email, role, authorities_map,
                                app_scope_ids, is_maker, is_checker, mfa_required, status)
             VALUES ($1::uuid, $2, $3, $4, $5::\"UserRole\", '{\"*\": true}'::jsonb, '[]'::jsonb,
                     true, true, false, 'ACTIVE')",
        )
        .bind(id)
        .bind(now)
        .bind(now)
        .bind(format!("gov-test-{id}@pg.test"))
        .bind(role)
        .execute(&mut *conn)
        .await
        .expect("seed user");
        id
    }

    async fn seed_merchant(conn: &mut PgConnection, status: &str) -> Uuid {
        let id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        sqlx::query(
            "INSERT INTO merchants (id, version, created_at, updated_at, legal_name, trade_name,
                                    onboarding_channel, country, status, kyb_status,
                                    negative_balance_ceiling)
             VALUES ($1::uuid, 1, $2, $3, 'Governance Test LLC', 'Governance Test',
                     'SELF_SERVICE', 'LY', $4::\"MerchantStatus\", 'VERIFIED', 0)",
        )
        .bind(id)
        .bind(now)
        .bind(now)
        .bind(status)
        .execute(&mut *conn)
        .await
        .expect("seed merchant");
        id
    }

    async fn seed_account(
        conn: &mut PgConnection,
        account_type: &str,
        owner: Option<&str>,
    ) -> Uuid {
        let id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        if owner.is_none() {
            sqlx::query(
                "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency)
                 VALUES ($1::uuid, $2, $3, $4::\"GlAccountType\", NULL, $5)
                 ON CONFLICT (account_type, currency)
                 WHERE owner_id IS NULL AND gateway_id IS NULL AND credential_set_id IS NULL AND env IS NULL
                 DO NOTHING",
            )
            .bind(id)
            .bind(now)
            .bind(now)
            .bind(account_type)
            .bind(CURRENCY)
            .execute(&mut *conn)
            .await
            .expect("seed global gl account");
            return sqlx::query_scalar(
                "SELECT id FROM gl_accounts
                  WHERE account_type = $1::\"GlAccountType\" AND currency = $2
                    AND owner_id IS NULL AND gateway_id IS NULL AND credential_set_id IS NULL AND env IS NULL",
            )
            .bind(account_type)
            .bind(CURRENCY)
            .fetch_one(&mut *conn)
            .await
            .expect("fetch global gl account");
        }
        sqlx::query(
            "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency)
             VALUES ($1::uuid, $2, $3, $4::\"GlAccountType\", $5, $6)",
        )
        .bind(id)
        .bind(now)
        .bind(now)
        .bind(account_type)
        .bind(owner)
        .bind(CURRENCY)
        .execute(&mut *conn)
        .await
        .expect("seed gl account");
        id
    }

    async fn seed_wallet(
        conn: &mut PgConnection,
        merchant_id: Uuid,
        gl_account_id: Uuid,
        status: &str,
    ) -> Uuid {
        let id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        sqlx::query(
            "INSERT INTO wallets (id, created_at, updated_at, merchant_id, gl_account_id, currency,
                                  status)
             VALUES ($1::uuid, $2, $3, $4::uuid, $5::uuid, $6, $7::\"WalletStatus\")",
        )
        .bind(id)
        .bind(now)
        .bind(now)
        .bind(merchant_id)
        .bind(gl_account_id)
        .bind(CURRENCY)
        .bind(status)
        .execute(&mut *conn)
        .await
        .expect("seed wallet");
        id
    }

    async fn seed_approval(
        conn: &mut PgConnection,
        subject_type: &str,
        subject_id: &str,
        maker: Uuid,
        payload: Value,
    ) -> Uuid {
        let id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        sqlx::query(
            "INSERT INTO approval_requests (id, created_at, updated_at, subject_type, subject_id,
                                            payload_diff_json, maker_user_id, state, mode)
             VALUES ($1::uuid, $2, $3, $4, $5, $6::jsonb, $7::uuid, 'PENDING_REVIEW', 'STANDARD')",
        )
        .bind(id)
        .bind(now)
        .bind(now)
        .bind(subject_type)
        .bind(subject_id)
        .bind(payload)
        .bind(maker)
        .execute(&mut *conn)
        .await
        .expect("seed approval");
        id
    }

    fn execution<'a>(
        approval: &'a ApprovalSubjectLike,
        checker: &'a str,
        role: &'a str,
        notes: Option<&'a str>,
    ) -> ExecutionInput<'a> {
        ExecutionInput {
            approval,
            checker_user_id: checker,
            checker_role: role,
            notes,
            outcome: None,
            audit: AuditContext::default(),
            now: Utc::now(),
        }
    }

    async fn assert_audit(conn: &mut PgConnection, action: &str, entity_id: &str) {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_log WHERE action = $1 AND entity_id = $2",
        )
        .bind(action)
        .bind(entity_id)
        .fetch_one(&mut *conn)
        .await
        .expect("audit count");
        assert!(count >= 1, "missing audit row {action} for {entity_id}");
    }

    #[tokio::test]
    async fn wallet_approval_unfreezes_and_is_idempotent() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let mut tx = pool.begin().await.expect("begin");
        let checker = seed_user(&mut tx, "FINANCE").await;
        let merchant = seed_merchant(&mut tx, "ACTIVE").await;
        let gl = seed_account(&mut tx, "MERCHANT_WALLET", Some(&merchant.to_string())).await;
        let wallet = seed_wallet(&mut tx, merchant, gl, "FROZEN").await;
        let maker = seed_user(&mut tx, "OPERATOR").await;
        let payload = json!({ "toStatus": "ACTIVE", "reason": "reviewed" });
        let approval_id = seed_approval(
            &mut tx,
            "WALLET",
            &wallet.to_string(),
            maker,
            payload.clone(),
        )
        .await;
        let approval = ApprovalSubjectLike {
            id: approval_id,
            subject_type: "WALLET".to_owned(),
            subject_id: wallet.to_string(),
            maker_user_id: maker.to_string(),
            payload_diff_json: payload,
        };
        let checker_string = checker.to_string();
        let input = execution(&approval, &checker_string, "FINANCE", None);
        let result: GovExecResult = pg_gov_exec::execute_approval_subject(&mut tx, &input)
            .await
            .expect("wallet approval");
        assert_eq!(
            result.status,
            Some(pg_gov_exec::GovernanceOutcome::Executed)
        );
        let status: String =
            sqlx::query_scalar("SELECT status::text FROM wallets WHERE id = $1::uuid")
                .bind(wallet)
                .fetch_one(&mut *tx)
                .await
                .expect("wallet status");
        assert_eq!(status, "ACTIVE");
        assert_audit(&mut tx, "WALLET_UNFROZEN", &wallet.to_string()).await;

        // A second approval is an idempotent no-op: the state guard short-circuits before any write.
        let again = pg_gov_exec::execute_approval_subject(&mut tx, &input)
            .await
            .expect("idempotent wallet approval");
        assert_eq!(again.idempotent, Some(true));
        tx.rollback().await.expect("rollback");
    }

    #[tokio::test]
    async fn merchant_suspension_applies_the_lifecycle_and_logs_the_change() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let mut tx = pool.begin().await.expect("begin");
        let checker = seed_user(&mut tx, "COMPLIANCE").await;
        let merchant = seed_merchant(&mut tx, "ACTIVE").await;
        let maker = seed_user(&mut tx, "OPERATOR").await;
        let payload = json!({
            "kind": "SUSPEND",
            "reasonCode": "AML",
            "notes": "compliance review",
            "baseVersion": 1,
        });
        let approval_id = seed_approval(
            &mut tx,
            "MERCHANT",
            &merchant.to_string(),
            maker,
            payload.clone(),
        )
        .await;
        let approval = ApprovalSubjectLike {
            id: approval_id,
            subject_type: "MERCHANT".to_owned(),
            subject_id: merchant.to_string(),
            maker_user_id: maker.to_string(),
            payload_diff_json: payload,
        };
        let checker_string = checker.to_string();
        let input = execution(&approval, &checker_string, "COMPLIANCE", None);
        let result = pg_gov_exec::execute_approval_subject(&mut tx, &input)
            .await
            .expect("merchant suspension");
        assert_eq!(
            result.status,
            Some(pg_gov_exec::GovernanceOutcome::Executed)
        );
        // The approval route closes the request in the same transaction; a second request for the
        // same subject may only be opened after this one leaves DRAFT/PENDING_REVIEW.
        sqlx::query(
            "UPDATE approval_requests SET state = 'EXECUTED'::\"ApprovalState\",
                    checker_user_id = $2::uuid, updated_at = now()
              WHERE id = $1::uuid",
        )
        .bind(approval_id)
        .bind(checker)
        .execute(&mut *tx)
        .await
        .expect("close executed approval");
        let row = sqlx::query(
            "SELECT status::text AS status, version, suspension_reason_code
               FROM merchants WHERE id = $1::uuid",
        )
        .bind(merchant)
        .fetch_one(&mut *tx)
        .await
        .expect("merchant row");
        assert_eq!(row.get::<String, _>("status"), "SUSPENDED");
        assert_eq!(row.get::<i32, _>("version"), 2);
        assert_eq!(
            row.get::<Option<String>, _>("suspension_reason_code")
                .as_deref(),
            Some("AML")
        );
        let detail_logs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM detail_change_logs
              WHERE merchant_id = $1::uuid AND entity_type = 'MERCHANT' AND field_name = 'status'",
        )
        .bind(merchant)
        .fetch_one(&mut *tx)
        .await
        .expect("detail logs");
        assert_eq!(detail_logs, 1);
        assert_audit(&mut tx, "MERCHANT_SUSPENDED", &merchant.to_string()).await;

        // A stale base version is refused, never applied.
        let stale_payload = json!({ "kind": "REINSTATE", "baseVersion": 1 });
        let stale_id = seed_approval(
            &mut tx,
            "MERCHANT",
            &merchant.to_string(),
            maker,
            stale_payload.clone(),
        )
        .await;
        let stale = ApprovalSubjectLike {
            id: stale_id,
            subject_type: "MERCHANT".to_owned(),
            subject_id: merchant.to_string(),
            maker_user_id: maker.to_string(),
            payload_diff_json: stale_payload,
        };
        let checker_string = checker.to_string();
        let stale_input = execution(&stale, &checker_string, "COMPLIANCE", None);
        let error = pg_gov_exec::execute_approval_subject(&mut tx, &stale_input)
            .await
            .expect_err("stale version");
        assert_eq!(error.code, "MERCHANT_VERSION_CONFLICT");
        tx.rollback().await.expect("rollback");
    }

    #[tokio::test]
    async fn manual_credit_adjustment_posts_a_balanced_journal() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let mut tx = pool.begin().await.expect("begin");
        let checker = seed_user(&mut tx, "FINANCE").await;
        let merchant = seed_merchant(&mut tx, "ACTIVE").await;
        let wallet_gl = seed_account(&mut tx, "MERCHANT_WALLET", Some(&merchant.to_string())).await;
        seed_wallet(&mut tx, merchant, wallet_gl, "ACTIVE").await;
        seed_account(&mut tx, "TREASURY", None).await;
        seed_account(&mut tx, "PLATFORM_INCOME", None).await;
        let adjustment = Uuid::now_v7();
        let now = Utc::now().naive_utc();
        sqlx::query(
            "INSERT INTO adjustments (id, created_at, updated_at, type, target_gl_account_id, amount,
                                      reason, state, drafted_by_system, reverse_commission)
             VALUES ($1::uuid, $2, $3, 'MANUAL_CREDIT', $4::uuid, $5, 'manual credit', 'PENDING_REVIEW',
                     false, false)",
        )
        .bind(adjustment)
        .bind(now)
        .bind(now)
        .bind(wallet_gl)
        .bind(dec("100.0000"))
        .execute(&mut *tx)
        .await
        .expect("seed adjustment");
        let maker = seed_user(&mut tx, "OPERATOR").await;
        let approval_id = seed_approval(
            &mut tx,
            "ADJUSTMENT",
            &adjustment.to_string(),
            maker,
            json!({}),
        )
        .await;
        let approval = ApprovalSubjectLike {
            id: approval_id,
            subject_type: "ADJUSTMENT".to_owned(),
            subject_id: adjustment.to_string(),
            maker_user_id: maker.to_string(),
            payload_diff_json: json!({}),
        };
        let checker_string = checker.to_string();
        let input = execution(&approval, &checker_string, "FINANCE", None);
        let result = pg_gov_exec::execute_approval_subject(&mut tx, &input)
            .await
            .expect("adjustment execution");
        assert_eq!(
            result.status,
            Some(pg_gov_exec::GovernanceOutcome::Executed)
        );
        assert_eq!(result.template.as_deref(), Some("INTERNAL_CONFIRMATION"));
        let state: String =
            sqlx::query_scalar("SELECT state::text FROM adjustments WHERE id = $1::uuid")
                .bind(adjustment)
                .fetch_one(&mut *tx)
                .await
                .expect("adjustment state");
        assert_eq!(state, "EXECUTED");
        let entry_id = result.journal_entry_id.clone().expect("journal entry id");
        let (debits, credits): (Decimal, Decimal) = sqlx::query_as(
            "SELECT COALESCE(SUM(amount) FILTER (WHERE direction = 'DEBIT'), 0),
                    COALESCE(SUM(amount) FILTER (WHERE direction = 'CREDIT'), 0)
               FROM journal_lines WHERE entry_id = $1::uuid",
        )
        .bind(Uuid::parse_str(&entry_id).expect("entry uuid"))
        .fetch_one(&mut *tx)
        .await
        .expect("journal totals");
        assert_eq!(debits, credits);
        assert_eq!(debits, dec("100.0000"));
        assert_audit(&mut tx, "ADJUSTMENT_EXECUTED", &adjustment.to_string()).await;
        tx.rollback().await.expect("rollback");
    }

    #[tokio::test]
    async fn aml_release_pays_the_escrow_and_settles_the_attempt() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let mut tx = pool.begin().await.expect("begin");
        let checker = seed_user(&mut tx, "MLRO").await;
        let maker = seed_user(&mut tx, "OPERATOR").await;
        let merchant = seed_merchant(&mut tx, "ACTIVE").await;
        let wallet_gl = seed_account(&mut tx, "MERCHANT_WALLET", Some(&merchant.to_string())).await;
        let wallet = seed_wallet(&mut tx, merchant, wallet_gl, "ACTIVE").await;
        seed_account(&mut tx, "PLATFORM_INCOME", None).await;
        let clearing = seed_account(&mut tx, "GATEWAY_CLEARING", None).await;
        let aml_hold = seed_account(&mut tx, "AML_HOLD", None).await;
        let now = Utc::now().naive_utc();

        // Gateway, credential set, rail, route, commission profile, application, link, group.
        let gateway = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO gateways (id, created_at, updated_at, code, name, operator, aliases, kind,
                                   status)
             VALUES ($1::uuid, $2, $3, $4, 'Governance GW', 'Test', '[]'::jsonb, 'AGGREGATOR',
                     'LIVE')",
        )
        .bind(gateway)
        .bind(now)
        .bind(now)
        .bind(format!("gov-gw-{gateway}"))
        .execute(&mut *tx)
        .await
        .expect("seed gateway");
        let version = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO gateway_versions (id, created_at, updated_at, gateway_id, version_number,
                                           snapshot_ciphertext, content_hash, created_by)
             VALUES ($1::uuid, $2, $3, $4::uuid, 1, '', $5, $6::uuid)",
        )
        .bind(version)
        .bind(now)
        .bind(now)
        .bind(gateway)
        .bind("a".repeat(64))
        .bind(maker)
        .execute(&mut *tx)
        .await
        .expect("seed gateway version");
        let credential_set = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO credential_sets (id, created_at, updated_at, gateway_id, env, owner_type,
                                          settlement_target, entries_ciphertext)
             VALUES ($1::uuid, $2, $3, $4::uuid, 'LIVE', 'PLATFORM', 'PLATFORM_CLEARING', '[]'::jsonb)",
        )
        .bind(credential_set)
        .bind(now)
        .bind(now)
        .bind(gateway)
        .execute(&mut *tx)
        .await
        .expect("seed credential set");
        let rail = Uuid::now_v7();
        let rail_code = format!("gov-rail-{rail}");
        sqlx::query(
            "INSERT INTO rails (id, created_at, updated_at, code, name_ar, name_en, collection_mode,
                                capabilities)
             VALUES ($1::uuid, $2, $3, $4, 'اختبار', 'Governance rail', 'OTP_PULL',
                     '{\"refund\": true, \"partial_refund\": true}'::jsonb)",
        )
        .bind(rail)
        .bind(now)
        .bind(now)
        .bind(&rail_code)
        .execute(&mut *tx)
        .await
        .expect("seed rail");
        let route = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO rail_routes (id, created_at, updated_at, rail_id, gateway_id,
                                      credential_policy, cost_model, mismatch_policy, scope)
             VALUES ($1::uuid, $2, $3, $4::uuid, $5::uuid, 'PLATFORM', '{}'::jsonb, '{}'::jsonb,
                     '{}'::jsonb)",
        )
        .bind(route)
        .bind(now)
        .bind(now)
        .bind(rail)
        .bind(gateway)
        .execute(&mut *tx)
        .await
        .expect("seed route");
        let commission_profile = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO commission_profiles (id, created_at, updated_at, rail_code, calc_type,
                                              fee_bearer_default, rounding_mode, effective_from)
             VALUES ($1::uuid, $2, $3, $4, 'PERCENTAGE', 'MERCHANT_ABSORBS', 'HALF_UP', $2)",
        )
        .bind(commission_profile)
        .bind(now)
        .bind(now)
        .bind(&rail_code)
        .execute(&mut *tx)
        .await
        .expect("seed commission profile");
        let application = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO applications (id, created_at, updated_at, merchant_id, name,
                                       assigned_wallet_id)
             VALUES ($1::uuid, $2, $3, $4::uuid, 'Governance App', $5::uuid)",
        )
        .bind(application)
        .bind(now)
        .bind(now)
        .bind(merchant)
        .bind(wallet)
        .execute(&mut *tx)
        .await
        .expect("seed application");
        let link = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO payment_links (id, created_at, updated_at, key, application_id, wallet_id,
                                        amount, currency, fee_bearer, state)
             VALUES ($1::uuid, $2, $3, $4, $5::uuid, $6::uuid, 100, $7, 'MERCHANT_ABSORBS', 'PENDING')",
        )
        .bind(link)
        .bind(now)
        .bind(now)
        .bind(format!("gov-link-{link}"))
        .bind(application)
        .bind(wallet)
        .bind(CURRENCY)
        .execute(&mut *tx)
        .await
        .expect("seed link");
        sqlx::query("UPDATE payment_links SET active_locked_count = 1 WHERE id = $1::uuid")
            .bind(link)
            .execute(&mut *tx)
            .await
            .expect("reserve slot");
        let group = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO attempt_groups (id, created_at, updated_at, link_id, customer_fingerprint)
             VALUES ($1::uuid, $2, $3, $4::uuid, $5)",
        )
        .bind(group)
        .bind(now)
        .bind(now)
        .bind(link)
        .bind("b".repeat(64))
        .execute(&mut *tx)
        .await
        .expect("seed attempt group");
        let attempt = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO payment_attempts (id, created_at, updated_at, reference, link_id,
                                           attempt_group_id, application_id, merchant_id, rail_id,
                                           route_id, credential_set_id, gateway_version_id,
                                           commission_profile_id, env, mode, status, substatus,
                                           requested_amount, surcharge_amount, total_charged_amount,
                                           platform_commission_amount, net_merchant_amount,
                                           fee_bearer, settlement_target, currency,
                                           customer_fields_masked, context_ciphertext,
                                           point_of_no_return, otp_attempts, expires_at,
                                           grace_expires_at, wallet_id, wallet_gl_account_id)
             VALUES ($1::uuid, $2, $3, $4, $5::uuid, $6::uuid, $7::uuid, $8::uuid, $9::uuid,
                     $10::uuid, $11::uuid, $12::uuid, $13::uuid, 'LIVE', 'DIRECT', 'VERIFYING',
                     'AML_HOLD', 100, 0, 100, 3, 97, 'MERCHANT_ABSORBS', 'PLATFORM_CLEARING', $14,
                     '{}'::jsonb, '', false, 0, $15, $16, $17::uuid, $18::uuid)",
        )
        .bind(attempt)
        .bind(now)
        .bind(now)
        .bind(format!("GOV-{}", attempt.simple()))
        .bind(link)
        .bind(group)
        .bind(application)
        .bind(merchant)
        .bind(rail)
        .bind(route)
        .bind(credential_set)
        .bind(version)
        .bind(commission_profile)
        .bind(CURRENCY)
        .bind(now + chrono::Duration::hours(1))
        .bind(now + chrono::Duration::hours(2))
        .bind(wallet)
        .bind(wallet_gl)
        .execute(&mut *tx)
        .await
        .expect("seed attempt");

        // The verified gateway capture booked the escrow: Dr GATEWAY_CLEARING / Cr AML_HOLD.
        let mut hold_template = JournalTemplate::new(
            "PAYMENT_ATTEMPT",
            attempt.to_string(),
            "AML threshold hold",
            CURRENCY,
        );
        hold_template.lines.push(LedgerLineTemplate::debit(
            dec("100.0000"),
            AccountSelector::new(AccountType::GatewayClearing).with_account_id(clearing),
        ));
        hold_template.lines.push(LedgerLineTemplate::credit(
            dec("100.0000"),
            AccountSelector::new(AccountType::AmlHold).with_account_id(aml_hold),
        ));
        let hold_context = PostContext::new()
            .with_currency(CURRENCY)
            .with_merchant(merchant.to_string())
            .with_gateway(gateway)
            .with_credential_set(credential_set)
            .with_env("LIVE");
        let hold = post_entry(&mut tx, &hold_template, &PostOptions::new(hold_context))
            .await
            .expect("post hold escrow");
        let aml_case = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO aml_cases (id, created_at, updated_at, subject_type, subject_id,
                                    trigger_reason, severity, severity_inputs_json, status,
                                    hold_journal_entry_id)
             VALUES ($1::uuid, $2, $3, 'PAYMENT_ATTEMPT', $4, 'threshold', 'HIGH', '{}'::jsonb,
                     'OPEN', $5::uuid)",
        )
        .bind(aml_case)
        .bind(now)
        .bind(now)
        .bind(attempt.to_string())
        .bind(hold.entry.id)
        .execute(&mut *tx)
        .await
        .expect("seed aml case");

        let payload = json!({ "action": "RELEASE" });
        let approval_id = seed_approval(
            &mut tx,
            "AML_CASE",
            &aml_case.to_string(),
            maker,
            payload.clone(),
        )
        .await;
        let approval = ApprovalSubjectLike {
            id: approval_id,
            subject_type: "AML_CASE".to_owned(),
            subject_id: aml_case.to_string(),
            maker_user_id: maker.to_string(),
            payload_diff_json: payload,
        };
        let checker_string = checker.to_string();
        let input = execution(&approval, &checker_string, "MLRO", Some("cleared"));
        let result = pg_gov_exec::execute_approval_subject(&mut tx, &input)
            .await
            .expect("aml release");
        assert_eq!(
            result.status,
            Some(pg_gov_exec::GovernanceOutcome::Executed)
        );
        assert_eq!(result.template.as_deref(), Some("AML_HOLD_AND_RELEASE"));

        let case_status: String =
            sqlx::query_scalar("SELECT status::text FROM aml_cases WHERE id = $1::uuid")
                .bind(aml_case)
                .fetch_one(&mut *tx)
                .await
                .expect("case status");
        assert_eq!(case_status, "RELEASED");
        let attempt_row = sqlx::query(
            "SELECT status::text AS status, substatus, terminal_at, ledger_entry_id
               FROM payment_attempts WHERE id = $1::uuid",
        )
        .bind(attempt)
        .fetch_one(&mut *tx)
        .await
        .expect("attempt row");
        assert_eq!(attempt_row.get::<String, _>("status"), "SUCCEEDED");
        assert_eq!(
            attempt_row.get::<Option<String>, _>("substatus").as_deref(),
            Some("AML_RELEASED")
        );
        assert!(attempt_row
            .get::<Option<chrono::NaiveDateTime>, _>("terminal_at")
            .is_some());
        assert_eq!(
            attempt_row.get::<Option<Uuid>, _>("ledger_entry_id"),
            result
                .journal_entry_id
                .as_deref()
                .and_then(|value| Uuid::parse_str(value).ok())
        );
        let link_counts: (i32, i32) = sqlx::query_as(
            "SELECT confirmed_count, active_locked_count FROM payment_links WHERE id = $1::uuid",
        )
        .bind(link)
        .fetch_one(&mut *tx)
        .await
        .expect("link counters");
        assert_eq!(link_counts, (1, 0));
        let outbox: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM outbox_events
              WHERE topic = 'attempt.transitioned' AND aggregate_id = $1",
        )
        .bind(attempt.to_string())
        .fetch_one(&mut *tx)
        .await
        .expect("terminal outbox");
        assert_eq!(outbox, 1);
        assert_audit(&mut tx, "AML_CASE_RESOLVED", &aml_case.to_string()).await;
        tx.rollback().await.expect("rollback");
    }
}
