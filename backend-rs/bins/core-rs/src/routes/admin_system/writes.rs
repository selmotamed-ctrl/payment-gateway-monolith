//! Admin notification-template versioning and system queue retries (P7-T06).
//!
//! Port of `core-back/api/internal/adminSystem.ts`:
//!
//! | Route | TS | Notes |
//! | :--- | :--- | :--- |
//! | `PUT /internal/admin/settings/notification-templates/:id` | `adminSystem.ts:511` | row lock, active-only, placeholder allow-list, tipping-off guard, new immutable version |
//! | `POST /internal/admin/system/jobs/:id/requeue` | `adminSystem.ts:194` | conditional `FAILED -> QUEUED`, audited |
//! | `POST /internal/admin/system/notifications/:id/retry` | `adminSystem.ts:395` | conditional `FAILED -> QUEUED`, audited |
//! | `POST /internal/admin/system/notifications/retry-failed` | Rust-only (2026-12-13) | bounded mass retry of the oldest failed notifications, audited per notification |
//!
//! All three are `Channel::Admin`, `Authn::Session`, `PrincipalGuard::Staff` and require
//! `security:write` (the template route uses `settings:write`). The body limit is the inventory's
//! 1 MiB JSON.
//!
//! The item builders duplicate the read module's `job_item`/`template_item` because that module's
//! helpers are private to it; the field set and date formatting are identical. Nothing here logs a
//! notification address, a payload or a template body.

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDateTime, Utc};
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_domain_comms::{
    assert_no_tipping_off, extract_template_variables, ConfidentialityClass, TemplateView,
};
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use serde_json::{json, Value};
use sqlx::postgres::PgRow;
use sqlx::Row;
use uuid::Uuid;

use crate::http::error_response;
use crate::routes::admin_writes::settings::{
    audit_actor, body_object, js_len, required_string, write_audit_on, Issues,
};
use crate::routes::common::{database_error, json_body, json_ok};
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

const LAST_ERROR_LIMIT: usize = 1000;

/// The template checklist allow-list.
const TEMPLATE_CHECKLIST: &[&str] = &[
    "CONTENT_REVIEWED",
    "PLACEHOLDERS_VERIFIED",
    "CONFIDENTIALITY_CLASS_CONFIRMED",
];

/// `CONFIDENTIALITY_CLASSES`.
const CONFIDENTIALITY_CLASSES: &[&str] = &["PUBLIC", "MERCHANT", "INTERNAL"];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        MountedRoute {
            policy: Policy::new(
                "PUT",
                "/internal/admin/settings/notification-templates/:id",
                Channel::Admin,
                Authn::Session,
                "core-back/api/internal/adminSystem.ts:511",
            )
            .authorities(&["settings:write"])
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
            handler: Handler::Custom(put_notification_template),
            guard: PrincipalGuard::Staff,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/admin/system/jobs/:id/requeue",
                Channel::Admin,
                Authn::Session,
                "core-back/api/internal/adminSystem.ts:194",
            )
            .authorities(&["security:write"])
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
            handler: Handler::Custom(requeue_job),
            guard: PrincipalGuard::Staff,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/admin/system/notifications/:id/retry",
                Channel::Admin,
                Authn::Session,
                "core-back/api/internal/adminSystem.ts:395",
            )
            .authorities(&["security:write"])
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
            handler: Handler::Custom(retry_notification),
            guard: PrincipalGuard::Staff,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/admin/system/notifications/retry-failed",
                Channel::Admin,
                Authn::Session,
                "Rust-only: mass retry of failed notifications (2026-12-13)",
            )
            .authorities(&["security:write"])
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
            handler: Handler::Custom(retry_failed_notifications),
            guard: PrincipalGuard::Staff,
        },
    ]
}

fn respond<'a, F>(request: &'a HttpRequest, future: F) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<ntex::web::HttpResponse, ApiError>> + 'a,
{
    Box::pin(async move {
        match future.await {
            Ok(response) => response,
            Err(error) => error_response(request, error),
        }
    })
}

/// The `:id` segment of a `.../:id/<action>` route.
///
/// The first port read the last segment, which is the action name (`retry`/`requeue`), so every
/// retry was parsed as a 404 before the database lookup.
fn id_before_action(path: &str) -> &str {
    let mut segments = path.trim_end_matches('/').rsplit('/');
    let _action = segments.next();
    segments.next().unwrap_or_default()
}

fn iso(date: NaiveDateTime) -> String {
    pg_types::JsDate(DateTime::<Utc>::from_naive_utc_and_offset(date, Utc)).to_iso_string()
}

fn iso_or_null(date: Option<NaiveDateTime>) -> Value {
    date.map_or(Value::Null, |value| Value::String(iso(value)))
}

/* --------------------------------------------------------------------------- reason body schema */

/// The parsed `{reason, checklist}` body shared by both retry routes.
#[derive(Debug)]
struct ReasonBody {
    reason: String,
    checklist: Vec<String>,
}

/// `reasonBodySchema`: `reasonSchema` is `trim().min(10).max(500)`; `checklist` is `string(64)[]`
/// with at most ten entries and no enum, so the route filters it afterwards.
fn parse_reason_body(body: &Value, entity: &str) -> Result<ReasonBody, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let reason = match map.get("reason") {
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            let length = js_len(trimmed);
            if length < 10 {
                issues.at(
                    &["reason"],
                    "too_small",
                    "Too small: expected string to have >=10 characters",
                );
                None
            } else if length > 500 {
                issues.at(
                    &["reason"],
                    "too_big",
                    "Too big: expected string to have <=500 characters",
                );
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Some(other) => {
            let received = match other {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
                Value::String(_) => "string",
            };
            issues.at(
                &["reason"],
                "invalid_type",
                format!("Invalid input: expected string, received {received}"),
            );
            None
        }
        None => {
            issues.at(
                &["reason"],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
            None
        }
    };
    let mut checklist = Vec::new();
    match map.get("checklist") {
        None => {}
        Some(Value::Array(entries)) => {
            if entries.len() > 10 {
                issues.at(
                    &["checklist"],
                    "too_big",
                    "Too big: expected array to have <=10 items",
                );
            } else {
                for (index, entry) in entries.iter().enumerate() {
                    let index_text = index.to_string();
                    match entry {
                        Value::String(text) if js_len(text) <= 64 => checklist.push(text.clone()),
                        Value::String(_) => issues.at(
                            &["checklist", index_text.as_str()],
                            "too_big",
                            "Too big: expected string to have <=64 characters",
                        ),
                        _ => issues.at(
                            &["checklist", index_text.as_str()],
                            "invalid_type",
                            "Invalid input: expected string, received non-string",
                        ),
                    }
                }
            }
        }
        Some(_) => issues.at(
            &["checklist"],
            "invalid_type",
            "Invalid input: expected array, received non-array",
        ),
    }
    let _ = entity;
    issues.finish()?;
    Ok(ReasonBody {
        reason: reason.ok_or_else(ApiError::server_error)?,
        checklist,
    })
}

/// The batch size bound of the mass retry: `limit` defaults to 100 and never exceeds 200.
const BULK_RETRY_DEFAULT: i64 = 100;
const BULK_RETRY_MAX: i64 = 200;

/// The optional `limit` of the mass retry body. Mirrors `z.number().int().min(1).max(200)`
/// (the admin edge enforces the same bound before forwarding).
fn parse_bulk_limit(body: &Value) -> Result<i64, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let limit = match map.get("limit") {
        None | Some(Value::Null) => Some(BULK_RETRY_DEFAULT),
        Some(Value::Number(value)) => value
            .as_i64()
            .filter(|number| (1..=BULK_RETRY_MAX).contains(number)),
        Some(_) => None,
    };
    if limit.is_none() {
        issues.at(
            &["limit"],
            "invalid_value",
            format!("Invalid input: expected an integer between 1 and {BULK_RETRY_MAX}"),
        );
    }
    issues.finish()?;
    Ok(limit.ok_or_else(ApiError::server_error)?)
}

/* ------------------------------------------------------------------------------ item builders */

fn job_item(row: &PgRow) -> Result<Value, ApiError> {
    let id: Uuid = row.try_get("id").map_err(database_error)?;
    let created_at: NaiveDateTime = row.try_get("created_at").map_err(database_error)?;
    let updated_at: NaiveDateTime = row.try_get("updated_at").map_err(database_error)?;
    let job_type: String = row.try_get("job_type").map_err(database_error)?;
    let reference_type: String = row.try_get("reference_type").map_err(database_error)?;
    let reference_id: String = row.try_get("reference_id").map_err(database_error)?;
    let state: String = row.try_get("state").map_err(database_error)?;
    let attempts: i32 = row.try_get("attempts").map_err(database_error)?;
    let max_attempts: i32 = row.try_get("max_attempts").map_err(database_error)?;
    let available_at: NaiveDateTime = row.try_get("available_at").map_err(database_error)?;
    let locked_at: Option<NaiveDateTime> = row.try_get("locked_at").map_err(database_error)?;
    let last_error: Option<String> = row.try_get("last_error").map_err(database_error)?;
    let completed_at: Option<NaiveDateTime> =
        row.try_get("completed_at").map_err(database_error)?;
    Ok(json!({
        "id": id,
        "jobType": job_type,
        "referenceType": reference_type,
        "referenceId": reference_id,
        "state": state,
        "attempts": attempts,
        "maxAttempts": max_attempts,
        "availableAt": iso(available_at),
        "lockedAt": iso_or_null(locked_at),
        "lastError": last_error.map(|value| value.chars().take(LAST_ERROR_LIMIT).collect::<String>()),
        "completedAt": iso_or_null(completed_at),
        "createdAt": iso(created_at),
        "updatedAt": iso(updated_at),
    }))
}

fn notification_item(row: &PgRow) -> Result<Value, ApiError> {
    let id: Uuid = row.try_get("id").map_err(database_error)?;
    let created_at: NaiveDateTime = row.try_get("created_at").map_err(database_error)?;
    let updated_at: NaiveDateTime = row.try_get("updated_at").map_err(database_error)?;
    let event_id: String = row.try_get("event_id").map_err(database_error)?;
    let recipient_user_id: Option<Uuid> =
        row.try_get("recipient_user_id").map_err(database_error)?;
    let recipient_merchant_id: Option<Uuid> = row
        .try_get("recipient_merchant_id")
        .map_err(database_error)?;
    let address_masked: String = row.try_get("address_masked").map_err(database_error)?;
    let template_code: String = row.try_get("template_code").map_err(database_error)?;
    let channel: String = row.try_get("channel").map_err(database_error)?;
    let lang: String = row.try_get("lang").map_err(database_error)?;
    let status: String = row.try_get("status").map_err(database_error)?;
    let provider_message_id: Option<String> =
        row.try_get("provider_message_id").map_err(database_error)?;
    let attempts: i32 = row.try_get("attempts").map_err(database_error)?;
    let next_attempt_at: Option<NaiveDateTime> =
        row.try_get("next_attempt_at").map_err(database_error)?;
    Ok(json!({
        "id": id,
        "createdAt": iso(created_at),
        "updatedAt": iso(updated_at),
        "eventId": event_id,
        "recipientUserId": recipient_user_id,
        "recipientMerchantId": recipient_merchant_id,
        "addressMasked": address_masked,
        "templateCode": template_code,
        "channel": channel,
        "lang": lang,
        "status": status,
        "providerMessageId": provider_message_id,
        "attempts": attempts,
        "nextAttemptAt": iso_or_null(next_attempt_at),
    }))
}

fn template_variables(subject: Option<&str>, body: &str) -> Vec<String> {
    let mut names = Vec::new();
    for name in extract_template_variables(subject.unwrap_or(""))
        .into_iter()
        .chain(extract_template_variables(body))
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn template_item(row: &PgRow) -> Result<Value, ApiError> {
    let id: Uuid = row.try_get("id").map_err(database_error)?;
    let created_at: NaiveDateTime = row.try_get("created_at").map_err(database_error)?;
    let updated_at: NaiveDateTime = row.try_get("updated_at").map_err(database_error)?;
    let code: String = row.try_get("code").map_err(database_error)?;
    let channel: String = row.try_get("channel").map_err(database_error)?;
    let lang: String = row.try_get("lang").map_err(database_error)?;
    let subject: Option<String> = row.try_get("subject_template").map_err(database_error)?;
    let body: String = row.try_get("body_template").map_err(database_error)?;
    let confidentiality: String = row
        .try_get("confidentiality_class")
        .map_err(database_error)?;
    let version: i32 = row.try_get("version").map_err(database_error)?;
    let active: bool = row.try_get("active").map_err(database_error)?;
    let variables = template_variables(subject.as_deref(), &body);
    Ok(json!({
        "id": id,
        "code": code,
        "channel": channel,
        "lang": lang,
        "subjectTemplate": subject,
        "bodyTemplate": body,
        "confidentialityClass": confidentiality,
        "version": version,
        "active": active,
        "variables": variables,
        "createdAt": iso(created_at),
        "updatedAt": iso(updated_at),
    }))
}

/// Parse a stored `confidentiality_class` value (an unknown value is `PUBLIC`, like the TS
/// `parseConfidentiality` fallback).
fn confidentiality_of(value: &str) -> ConfidentialityClass {
    match value {
        "INTERNAL" => ConfidentialityClass::Internal,
        "MERCHANT" => ConfidentialityClass::Merchant,
        _ => ConfidentialityClass::Public,
    }
}

/// A unique violation becomes the route's 409; everything else the standard envelope.
fn unique_or(error: sqlx::Error, code: &'static str, message: &'static str) -> ApiError {
    let db = pg_db::DbError::from(error);
    if db.is_unique_violation() {
        ApiError::new(409, code, message)
    } else {
        crate::auth::db_error(db)
    }
}

/* ------------------------------------------------------- PUT /settings/notification-templates/:id */

/// The parsed `templateUpdateSchema`.
#[derive(Debug)]
struct TemplateUpdate {
    /// `None` = field absent; `Some(None)` = explicit `null`.
    subject: Option<Option<String>>,
    body: String,
    confidentiality: Option<String>,
    checklist: Vec<String>,
}

fn parse_template_update(body: &Value) -> Result<TemplateUpdate, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let subject = match map.get("subjectTemplate") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => {
            if js_len(value) > 2000 {
                issues.at(
                    &["subjectTemplate"],
                    "too_big",
                    "Too big: expected string to have <=2000 characters",
                );
                None
            } else {
                Some(Some(value.clone()))
            }
        }
        Some(_) => {
            issues.at(
                &["subjectTemplate"],
                "invalid_type",
                "Invalid input: expected string, received non-string",
            );
            None
        }
    };
    let body_template = required_string(&map, "bodyTemplate", &mut issues).and_then(|value| {
        let trimmed = value.trim();
        let length = js_len(trimmed);
        if length < 1 {
            issues.at(
                &["bodyTemplate"],
                "too_small",
                "Too small: expected string to have >=1 characters",
            );
            None
        } else if length > 10_000 {
            issues.at(
                &["bodyTemplate"],
                "too_big",
                "Too big: expected string to have <=10000 characters",
            );
            None
        } else {
            Some(trimmed.to_owned())
        }
    });
    let confidentiality = match map.get("confidentialityClass") {
        None => None,
        Some(Value::String(value)) if CONFIDENTIALITY_CLASSES.contains(&value.as_str()) => {
            Some(value.clone())
        }
        Some(_) => {
            issues.at(
                &["confidentialityClass"],
                "invalid_value",
                "Invalid option: expected one of \"PUBLIC\"|\"MERCHANT\"|\"INTERNAL\"",
            );
            None
        }
    };
    let mut checklist = Vec::new();
    match map.get("checklist") {
        None => {}
        Some(Value::Array(entries)) => {
            if entries.len() > 10 {
                issues.at(
                    &["checklist"],
                    "too_big",
                    "Too big: expected array to have <=10 items",
                );
            } else {
                for (index, entry) in entries.iter().enumerate() {
                    let index_text = index.to_string();
                    match entry {
                        Value::String(text) => {
                            if js_len(text) > 64 {
                                issues.at(
                                    &["checklist", index_text.as_str()],
                                    "too_big",
                                    "Too big: expected string to have <=64 characters",
                                );
                            } else if TEMPLATE_CHECKLIST.contains(&text.as_str()) {
                                checklist.push(text.clone());
                            }
                        }
                        _ => issues.at(
                            &["checklist", index_text.as_str()],
                            "invalid_type",
                            "Invalid input: expected string, received non-string",
                        ),
                    }
                }
            }
        }
        Some(_) => issues.at(
            &["checklist"],
            "invalid_type",
            "Invalid input: expected array, received non-array",
        ),
    }
    issues.finish()?;
    Ok(TemplateUpdate {
        subject,
        body: body_template.ok_or_else(ApiError::server_error)?,
        confidentiality,
        checklist,
    })
}

/// `PUT /internal/admin/settings/notification-templates/:id` (`adminSystem.ts:511`).
pub fn put_notification_template<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let raw_id = request.path().rsplit('/').next().unwrap_or_default();
        let Ok(id) = Uuid::parse_str(raw_id) else {
            return Err(ApiError::new(
                404,
                "NOTIFICATION_TEMPLATE_NOT_FOUND",
                "The notification template does not exist",
            ));
        };
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_template_update(&body)?;
        let actor = audit_actor(principal, request)?;
        let now = Utc::now().naive_utc();
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        // Serialise concurrent edits of the same template row (the TS `FOR UPDATE`).
        let _ = sqlx::query("SELECT id FROM notification_templates WHERE id = $1::uuid FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
        let current = sqlx::query(
            "SELECT id, created_at, updated_at, code, channel::text AS channel,
                    lang::text AS lang, subject_template, body_template,
                    confidentiality_class::text AS confidentiality_class, version, active
               FROM notification_templates WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(current) = current else {
            return Err(ApiError::new(
                404,
                "NOTIFICATION_TEMPLATE_NOT_FOUND",
                "The notification template does not exist",
            ));
        };
        let current_code: String = current.try_get("code").map_err(database_error)?;
        let current_channel: String = current.try_get("channel").map_err(database_error)?;
        let current_lang: String = current.try_get("lang").map_err(database_error)?;
        let current_subject: Option<String> = current
            .try_get("subject_template")
            .map_err(database_error)?;
        let current_body: String = current.try_get("body_template").map_err(database_error)?;
        let current_confidentiality: String = current
            .try_get("confidentiality_class")
            .map_err(database_error)?;
        let current_version: i32 = current.try_get("version").map_err(database_error)?;
        let current_active: bool = current.try_get("active").map_err(database_error)?;
        if !current_active {
            return Err(ApiError::new(
                409,
                "TEMPLATE_VERSION_NOT_ACTIVE",
                "Only the active version of a template can be edited",
            )
            .with_details(json!({ "version": current_version })));
        }
        let next_subject = match &parsed.subject {
            None => current_subject.clone(),
            Some(subject) => subject.clone(),
        };
        let next_confidentiality = parsed
            .confidentiality
            .clone()
            .unwrap_or_else(|| current_confidentiality.clone());
        if next_subject == current_subject
            && parsed.body == current_body
            && next_confidentiality == current_confidentiality
        {
            return Err(ApiError::new(
                409,
                "TEMPLATE_UNCHANGED",
                "The template content is identical to the active version",
            ));
        }
        let siblings = sqlx::query(
            "SELECT subject_template, body_template FROM notification_templates WHERE code = $1",
        )
        .bind(&current_code)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        let mut allowed: Vec<String> = Vec::new();
        for sibling in &siblings {
            let subject: Option<String> = sibling
                .try_get("subject_template")
                .map_err(database_error)?;
            let sibling_body: String = sibling.try_get("body_template").map_err(database_error)?;
            for name in extract_template_variables(subject.as_deref().unwrap_or(""))
                .into_iter()
                .chain(extract_template_variables(&sibling_body))
            {
                if !allowed.contains(&name) {
                    allowed.push(name);
                }
            }
        }
        let mut used: Vec<String> = Vec::new();
        for name in extract_template_variables(next_subject.as_deref().unwrap_or(""))
            .into_iter()
            .chain(extract_template_variables(&parsed.body))
        {
            if !used.contains(&name) {
                used.push(name);
            }
        }
        let mut unknown: Vec<String> = used
            .into_iter()
            .filter(|name| !allowed.contains(name))
            .collect();
        unknown.sort();
        if !unknown.is_empty() {
            let mut sorted_allowed = allowed.clone();
            sorted_allowed.sort();
            return Err(ApiError::new(
                422,
                "TEMPLATE_UNKNOWN_PLACEHOLDERS",
                "The template uses placeholders that are not known for this code",
            )
            .with_details(json!({ "unknown": unknown, "allowed": sorted_allowed })));
        }
        let confidentiality = confidentiality_of(&next_confidentiality);
        let mut template_view =
            TemplateView::new(&parsed.body, confidentiality).with_code(&current_code);
        if let Some(subject) = next_subject.as_deref() {
            template_view = template_view.with_subject(subject);
        }
        if let Err(refusal) = assert_no_tipping_off(&template_view) {
            return Err(
                ApiError::new(400, refusal.code(), refusal.message()).with_details(json!({
                    "code": current_code,
                    "confidentialityClass": next_confidentiality,
                })),
            );
        }
        let max_version: Option<i32> = sqlx::query_scalar(
            "SELECT MAX(version) FROM notification_templates
              WHERE code = $1 AND channel = $2::\"NotificationChannel\" AND lang = $3::\"NotificationLang\"",
        )
        .bind(&current_code)
        .bind(&current_channel)
        .bind(&current_lang)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        let next_version = max_version.unwrap_or(current_version) + 1;
        sqlx::query(
            "UPDATE notification_templates SET active = false, updated_at = $2 WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let created = sqlx::query(
            "INSERT INTO notification_templates
               (id, created_at, updated_at, code, channel, lang, subject_template, body_template,
                confidentiality_class, version, active)
             VALUES ($1::uuid, $2, $3, $4, $5::\"NotificationChannel\", $6::\"NotificationLang\", $7, $8,
                     $9::\"ConfidentialityClass\", $10, true)
             RETURNING id, created_at, updated_at, code, channel::text AS channel,
                       lang::text AS lang, subject_template, body_template,
                       confidentiality_class::text AS confidentiality_class, version, active",
        )
        .bind(Uuid::now_v7())
        .bind(now)
        .bind(now)
        .bind(&current_code)
        .bind(&current_channel)
        .bind(&current_lang)
        .bind(&next_subject)
        .bind(&parsed.body)
        .bind(&next_confidentiality)
        .bind(next_version)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| {
            unique_or(
                error,
                "TEMPLATE_VERSION_CONFLICT",
                "The template was edited concurrently; reload and retry",
            )
        })?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "NOTIFICATION_TEMPLATE_VERSIONED",
            "NOTIFICATION_TEMPLATE",
            &created
                .try_get::<Uuid, _>("id")
                .map_err(database_error)?
                .to_string(),
            json!({
                "id": id,
                "version": current_version,
                "subjectTemplate": current_subject,
                "bodyTemplate": current_body,
                "confidentialityClass": current_confidentiality,
            }),
            json!({
                "id": created.try_get::<Uuid, _>("id").map_err(database_error)?,
                "code": current_code,
                "channel": current_channel,
                "lang": current_lang,
                "version": next_version,
                "subjectTemplate": next_subject,
                "bodyTemplate": parsed.body,
                "confidentialityClass": next_confidentiality,
                "checklist": parsed.checklist,
            }),
        )
        .await?;
        let template = template_item(&created)?;
        let mut previous = template_item(&current)?;
        if let Some(object) = previous.as_object_mut() {
            object.insert("active".to_owned(), Value::Bool(false));
        }
        tx.commit().await.map_err(database_error)?;
        // A worker caches the resolved template for up to 60 s; burst it on publish/edit.
        pg_workers::lifecycle_workers::notification::reset_notification_template_cache();
        Ok(json_ok(
            &json!({ "template": template, "previous": previous }),
        ))
    })
}

/* ------------------------------------------------------------------ POST /system/jobs/:id/requeue */

const JOB_SELECT: &str = "id, created_at, updated_at, job_type::text AS job_type, reference_type,
    reference_id, state::text AS state, attempts, max_attempts, available_at, locked_at, last_error,
    completed_at";

/// `POST /internal/admin/system/jobs/:id/requeue` (`adminSystem.ts:194`).
pub fn requeue_job<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let raw_id = id_before_action(request.path());
        let Ok(id) = Uuid::parse_str(raw_id) else {
            return Err(ApiError::new(
                404,
                "BACKGROUND_JOB_NOT_FOUND",
                "The background job does not exist",
            ));
        };
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_reason_body(&body, "BACKGROUND_JOB")?;
        let actor = audit_actor(principal, request)?;
        let now = Utc::now().naive_utc();
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let current = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {JOB_SELECT} FROM background_jobs WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(current) = current else {
            return Err(ApiError::new(
                404,
                "BACKGROUND_JOB_NOT_FOUND",
                "The background job does not exist",
            ));
        };
        let current_state: String = current.try_get("state").map_err(database_error)?;
        let current_attempts: i32 = current.try_get("attempts").map_err(database_error)?;
        let current_error: Option<String> =
            current.try_get("last_error").map_err(database_error)?;
        let moved = sqlx::query(
            "UPDATE background_jobs
                SET state = 'QUEUED'::\"BackgroundJobState\", attempts = 0, available_at = $2,
                    locked_at = NULL, completed_at = NULL, updated_at = $2
              WHERE id = $1 AND state = 'FAILED'::\"BackgroundJobState\"",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected();
        if moved == 0 {
            return Err(ApiError::new(
                409,
                "JOB_NOT_FAILED",
                "Only a FAILED background job can be re-queued",
            )
            .with_details(json!({ "state": current_state })));
        }
        let updated = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {JOB_SELECT} FROM background_jobs WHERE id = $1"
        )))
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "BACKGROUND_JOB_REQUEUED",
            "BACKGROUND_JOB",
            &id.to_string(),
            json!({
                "state": current_state,
                "attempts": current_attempts,
                "lastError": current_error.map(|value| value.chars().take(LAST_ERROR_LIMIT).collect::<String>()),
            }),
            json!({
                "state": updated.try_get::<String, _>("state").map_err(database_error)?,
                "attempts": updated.try_get::<i32, _>("attempts").map_err(database_error)?,
                "jobType": updated.try_get::<String, _>("job_type").map_err(database_error)?,
                "reason": parsed.reason,
                "checklist": parsed.checklist,
            }),
        )
        .await?;
        let job = job_item(&updated)?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({ "job": job })))
    })
}

/* ---------------------------------------------------- POST /system/notifications/:id/retry */

const NOTIFICATION_SELECT: &str = "id, created_at, updated_at, event_id, recipient_user_id,
    recipient_merchant_id, address_masked, template_code, channel::text AS channel,
    lang::text AS lang, status::text AS status, provider_message_id, attempts, next_attempt_at";

/// `POST /internal/admin/system/notifications/:id/retry` (`adminSystem.ts:395`).
pub fn retry_notification<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let raw_id = id_before_action(request.path());
        let Ok(id) = Uuid::parse_str(raw_id) else {
            return Err(ApiError::new(
                404,
                "NOTIFICATION_NOT_FOUND",
                "The notification does not exist",
            ));
        };
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_reason_body(&body, "NOTIFICATION")?;
        let actor = audit_actor(principal, request)?;
        let now = Utc::now().naive_utc();
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let current = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {NOTIFICATION_SELECT} FROM notifications WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(current) = current else {
            return Err(ApiError::new(
                404,
                "NOTIFICATION_NOT_FOUND",
                "The notification does not exist",
            ));
        };
        let current_status: String = current.try_get("status").map_err(database_error)?;
        let current_attempts: i32 = current.try_get("attempts").map_err(database_error)?;
        let current_recipient_merchant: Option<Uuid> = current
            .try_get("recipient_merchant_id")
            .map_err(database_error)?;
        let current_template: String = current.try_get("template_code").map_err(database_error)?;
        let current_channel: String = current.try_get("channel").map_err(database_error)?;
        let moved = sqlx::query(
            "UPDATE notifications
                SET status = 'QUEUED'::\"NotificationStatus\", attempts = 0, next_attempt_at = $2,
                    updated_at = $2
              WHERE id = $1 AND status = 'FAILED'::\"NotificationStatus\"",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected();
        if moved == 0 {
            return Err(ApiError::new(
                409,
                "NOTIFICATION_NOT_FAILED",
                "Only a FAILED notification can be retried",
            )
            .with_details(json!({ "status": current_status })));
        }
        let updated = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {NOTIFICATION_SELECT} FROM notifications WHERE id = $1"
        )))
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "NOTIFICATION_RETRY_REQUESTED",
            "NOTIFICATION",
            &id.to_string(),
            json!({ "status": current_status, "attempts": current_attempts }),
            json!({
                "status": updated.try_get::<String, _>("status").map_err(database_error)?,
                "attempts": updated.try_get::<i32, _>("attempts").map_err(database_error)?,
                "templateCode": current_template,
                "channel": current_channel,
                "recipientMerchantId": current_recipient_merchant,
                "reason": parsed.reason,
                "checklist": parsed.checklist,
            }),
        )
        .await?;
        let notification = notification_item(&updated)?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({ "notification": notification })))
    })
}

/* ------------------------------------ POST /system/notifications/retry-failed */

/// `POST /internal/admin/system/notifications/retry-failed` (Rust-only, 2026-12-13).
///
/// Queues the oldest failed notifications again in one transaction (`FAILED -> QUEUED`,
/// `attempts = 0`, `next_attempt_at = now`). The batch is bounded by `limit` (default 100,
/// maximum 200); the operator repeats the call while `remaining` is above zero. Every retried
/// notification keeps its own `NOTIFICATION_RETRY_REQUESTED` audit row with `bulk: true`, so the
/// per-notification trail is identical to the single retry.
pub fn retry_failed_notifications<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_reason_body(&body, "NOTIFICATION")?;
        let limit = parse_bulk_limit(&body)?;
        let actor = audit_actor(principal, request)?;
        let now = Utc::now().naive_utc();
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let rows = sqlx::query(
            "SELECT id, attempts, template_code, channel::text AS channel, recipient_merchant_id
               FROM notifications
              WHERE status = 'FAILED'::\"NotificationStatus\"
              ORDER BY created_at ASC, id ASC
              LIMIT $1
              FOR UPDATE SKIP LOCKED",
        )
        .bind(limit)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        let mut ids: Vec<Uuid> = Vec::with_capacity(rows.len());
        for row in &rows {
            ids.push(row.try_get("id").map_err(database_error)?);
        }
        let retried: u64 = if ids.is_empty() {
            0
        } else {
            sqlx::query(
                "UPDATE notifications
                    SET status = 'QUEUED'::\"NotificationStatus\", attempts = 0,
                        next_attempt_at = $2, updated_at = $2
                  WHERE id = ANY($1::uuid[]) AND status = 'FAILED'::\"NotificationStatus\"",
            )
            .bind(&ids)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?
            .rows_affected()
        };
        for row in &rows {
            let id: Uuid = row.try_get("id").map_err(database_error)?;
            let attempts: i32 = row.try_get("attempts").map_err(database_error)?;
            let template: String = row.try_get("template_code").map_err(database_error)?;
            let channel: String = row.try_get("channel").map_err(database_error)?;
            let merchant: Option<Uuid> = row
                .try_get("recipient_merchant_id")
                .map_err(database_error)?;
            write_audit_on(
                &mut tx,
                state,
                &actor,
                "NOTIFICATION_RETRY_REQUESTED",
                "NOTIFICATION",
                &id.to_string(),
                json!({ "status": "FAILED", "attempts": attempts }),
                json!({
                    "status": "QUEUED",
                    "attempts": 0,
                    "templateCode": template,
                    "channel": channel,
                    "recipientMerchantId": merchant,
                    "reason": &parsed.reason,
                    "checklist": &parsed.checklist,
                    "bulk": true,
                }),
            )
            .await?;
        }
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM notifications
              WHERE status = 'FAILED'::\"NotificationStatus\"",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({
            "retried": retried,
            "remaining": remaining,
            "limit": limit,
        })))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_retry_limit_defaults_and_bounds_the_batch() {
        assert_eq!(parse_bulk_limit(&json!({})).expect("default"), 100);
        assert_eq!(
            parse_bulk_limit(&json!({ "limit": null })).expect("null"),
            100
        );
        assert_eq!(
            parse_bulk_limit(&json!({ "limit": 25 })).expect("limit"),
            25
        );
        assert_eq!(
            parse_bulk_limit(&json!({ "limit": 200 })).expect("max"),
            200
        );
        for body in [
            json!({ "limit": 0 }),
            json!({ "limit": 201 }),
            json!({ "limit": -5 }),
            json!({ "limit": 1.5 }),
            json!({ "limit": "50" }),
        ] {
            let error = parse_bulk_limit(&body).expect_err("invalid limit");
            assert_eq!(error.status, 400);
            assert_eq!(
                error.details.unwrap_or(Value::Null)[0]["path"],
                json!(["limit"])
            );
        }
    }

    #[test]
    fn action_routes_take_the_id_before_the_action_segment() {
        assert_eq!(
            id_before_action(
                "/internal/admin/system/notifications/10be6c18-d37b-747e-8889-0000000291ff/retry"
            ),
            "10be6c18-d37b-747e-8889-0000000291ff"
        );
        assert_eq!(
            id_before_action(
                "/internal/admin/system/jobs/01a26679-8a12-71c8-9c22-2b233fb9c075/requeue/"
            ),
            "01a26679-8a12-71c8-9c22-2b233fb9c075"
        );
        assert_eq!(id_before_action("retry/"), "");
    }

    #[test]
    fn reason_body_requires_ten_characters_and_filters_nothing_here() {
        let parsed = parse_reason_body(
            &json!({"reason": "  retry after review  ", "checklist": ["A", "B"]}),
            "BACKGROUND_JOB",
        )
        .expect("valid");
        assert_eq!(parsed.reason, "retry after review");
        assert_eq!(parsed.checklist, vec!["A".to_owned(), "B".to_owned()]);

        let short = parse_reason_body(&json!({"reason": "short"}), "BACKGROUND_JOB")
            .expect_err("too short");
        let details = short.details.unwrap_or(Value::Null);
        assert_eq!(details[0]["path"], json!(["reason"]));
        assert_eq!(details[0]["code"], "too_small");

        let missing = parse_reason_body(&json!({}), "BACKGROUND_JOB").expect_err("missing");
        assert_eq!(
            missing.details.unwrap_or(Value::Null)[0]["code"],
            "invalid_type"
        );
    }

    #[test]
    fn template_update_requires_a_body_and_a_known_class() {
        let parsed = parse_template_update(&json!({
            "subjectTemplate": null,
            "bodyTemplate": "  Hello {{name}}  ",
            "confidentialityClass": "INTERNAL",
            "checklist": ["CONTENT_REVIEWED", "UNKNOWN"]
        }))
        .expect("valid");
        assert_eq!(parsed.subject, Some(None));
        assert_eq!(parsed.body, "Hello {{name}}");
        assert_eq!(parsed.confidentiality.as_deref(), Some("INTERNAL"));
        assert_eq!(parsed.checklist, vec!["CONTENT_REVIEWED".to_owned()]);

        let bad_class = parse_template_update(&json!({
            "bodyTemplate": "Hello",
            "confidentialityClass": "SECRET"
        }))
        .expect_err("enum");
        assert_eq!(
            bad_class.details.unwrap_or(Value::Null)[0]["code"],
            "invalid_value"
        );

        let blank = parse_template_update(&json!({"bodyTemplate": "   "}))
            .expect_err("trimmed body is empty");
        assert_eq!(blank.details.unwrap_or(Value::Null)[0]["code"], "too_small");
    }

    #[test]
    fn placeholders_are_the_union_of_subject_and_body() {
        assert_eq!(
            template_variables(Some("Hi {{name}}"), "Ref {{ref}} {{name}}"),
            vec!["name".to_owned(), "ref".to_owned()]
        );
        assert!(template_variables(None, "no placeholders").is_empty());
    }

    #[test]
    fn tipping_off_guard_refuses_an_aml_placeholder_in_a_public_template() {
        let view = TemplateView::new("Case {{aml_case_id}}", ConfidentialityClass::Public)
            .with_code("LOGIN_MFA");
        let refusal = assert_no_tipping_off(&view).expect_err("aml variable");
        assert_eq!(refusal.code(), "TIPPING_OFF_TEMPLATE_REJECTED");
        let internal = TemplateView::new("Case {{aml_case_id}}", ConfidentialityClass::Internal);
        assert!(assert_no_tipping_off(&internal).is_ok());
    }
}
