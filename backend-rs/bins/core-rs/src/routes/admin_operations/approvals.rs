//! Admin approval-queue reads.
//!
//! Sources: `core-back/api/internal/admin.ts` (`/approvals`, `/approvals/:id`, the summaries and
//! exports) and `core-back/lib/approvalQueue.ts`.
//!
//! The domain filter, subject-type aliases (including the PascalCase/lowercase variants written by
//! older services), `expired` switch, list row shape and 24-hour/emergency summary counters follow
//! the TypeScript code. `subjectContext` covers the merchant/onboarding/finance/operations/security
//! subjects the console renders; an unmapped subject keeps the generic payload-diff view, exactly
//! like the TS `default` branch.

#![forbid(unsafe_code)]

use chrono::{Duration, Utc};
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_db::{ColumnKind, ColumnMap, DateFilter, ListSpec, SortDirection};
use pg_domain_auth::Principal;
use serde_json::{json, Map, Value};
use sqlx::Row;
use std::collections::HashMap;
use uuid::Uuid;

use pg_http::ApiError;

use crate::routes::common::json_ok;
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

use super::support::{
    age_hours, build_list, count_list, export_envelope, fetch_list, int_json, jsonb, list_envelope,
    query_string, require_confidential_aml, require_uuid_param, text, text_value, timestamp,
    ts_json, uuid_json,
};
use pg_http::{Authn, BodyRule, Channel, Policy};

const PENDING_STATES: &[&str] = &["DRAFT", "PENDING_REVIEW"];
const STATES: &[&str] = &[
    "DRAFT",
    "PENDING_REVIEW",
    "APPROVED",
    "EXECUTED",
    "REJECTED",
    "EXPIRED",
];
const MODES: &[&str] = &["STANDARD", "EMERGENCY_RATIFICATION"];

/// `APPROVAL_DOMAIN_SUBJECT_TYPES`, in the same order.
const DOMAIN_SUBJECTS: &[(&str, &[&str])] = &[
    ("ONBOARDING", &["JOIN_REQUEST", "KYB_DOCUMENT"]),
    (
        "MERCHANT",
        &["MERCHANT", "APPLICATION", "WALLET", "POS_TERMINAL"],
    ),
    (
        "FINANCE",
        &[
            "ADJUSTMENT",
            "CASHOUT_REQUEST",
            "COMMISSION_PROFILE",
            "VELOCITY_RULE",
            "GL_SHARD_REPAIR",
        ],
    ),
    (
        "COMPLIANCE",
        &[
            "AML_CASE",
            "AML_RULE",
            "REPORTING_RULE",
            "REPORTING_RULE_SCHEMA_BINDING",
            "REGULATORY_REPORT",
            "REGULATORY_REPORT_SCHEMA",
            "FILING_ADAPTER",
        ],
    ),
    ("OPERATIONS", &["OPERATOR_CASE", "WORKER_CONTROL"]),
    (
        "GATEWAY",
        &[
            "GATEWAY_VERSION",
            "GATEWAY",
            "CREDENTIAL_SET",
            "ROUTE_HEALTH_OVERRIDE",
        ],
    ),
    (
        "SECURITY",
        &["USER", "ACCESS_ROLE", "BACKUP_POLICY", "STORAGE_LEGAL_HOLD"],
    ),
    (
        "SETTINGS",
        &[
            "PLATFORM_SETTING",
            "FEATURE_FLAG",
            "CONFIG_DEFINITION_OVERRIDE",
        ],
    ),
];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        route(
            "/internal/admin/approvals",
            "core-back/api/internal/admin.ts:6892",
            &["approval:read"],
            list_handler,
        ),
        route(
            "/internal/admin/approvals/export",
            "core-back/api/internal/admin.ts:6951",
            &["approval:read"],
            export_handler,
        ),
        route(
            "/internal/admin/approvals/summary",
            "core-back/api/internal/admin.ts:7070",
            &["approval:read"],
            summary_handler,
        ),
        route(
            "/internal/admin/approvals/summary/export",
            "core-back/api/internal/admin.ts:7075",
            &["approval:read"],
            summary_export_handler,
        ),
        route(
            "/internal/admin/approvals/:id",
            "core-back/api/internal/admin.ts:7110",
            &["approval:read"],
            detail_handler,
        ),
    ]
}

fn route(
    path: &str,
    origin: &str,
    authorities: &[&str],
    handler: crate::routes::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("GET", path, Channel::Admin, Authn::Session, origin)
            .authorities(authorities)
            .body(BodyRule::None),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

// ---------------------------------------------------------------- aliases

/// `normalizeApprovalSubjectType` with the alias table from `approvalQueue.ts`.
#[must_use]
pub fn normalize_subject_type(value: &str) -> String {
    let normalized: String = value
        .trim()
        .chars()
        .map(|character| match character {
            ' ' | '-' => '_',
            other => other.to_ascii_uppercase(),
        })
        .collect();
    let flat = normalized.replace('_', "");
    let alias = match flat.as_str() {
        "JOINREQUEST" => Some("JOIN_REQUEST"),
        "KYBDOCUMENT" => Some("KYB_DOCUMENT"),
        "OPERATORCASE" => Some("OPERATOR_CASE"),
        "WORKERCONTROL" => Some("WORKER_CONTROL"),
        "FEATUREFLAG" => Some("FEATURE_FLAG"),
        "CONFIGDEFINITIONOVERRIDE" => Some("CONFIG_DEFINITION_OVERRIDE"),
        "GATEWAYVERSION" => Some("GATEWAY_VERSION"),
        "AMLCASE" => Some("AML_CASE"),
        "AMLRULE" => Some("AML_RULE"),
        "REPORTINGRULE" => Some("REPORTING_RULE"),
        "REGULATORYREPORT" => Some("REGULATORY_REPORT"),
        "REGULATORYREPORTSCHEMA" => Some("REGULATORY_REPORT_SCHEMA"),
        "REPORTINGRULESCHEMABINDING" => Some("REPORTING_RULE_SCHEMA_BINDING"),
        "FILINGADAPTER" => Some("FILING_ADAPTER"),
        "PLATFORMSETTING" => Some("PLATFORM_SETTING"),
        "COMMISSIONPROFILE" => Some("COMMISSION_PROFILE"),
        "VELOCITYRULE" => Some("VELOCITY_RULE"),
        "CASHOUTREQUEST" => Some("CASHOUT_REQUEST"),
        "CREDENTIALSET" => Some("CREDENTIAL_SET"),
        "ACCESSROLE" => Some("ACCESS_ROLE"),
        "POSTERMINAL" => Some("POS_TERMINAL"),
        _ => None,
    };
    alias.unwrap_or(&normalized).to_owned()
}

fn pascal_case(normalized: &str) -> String {
    normalized
        .to_lowercase()
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// `approvalSubjectTypeVariants`.
#[must_use]
pub fn subject_type_variants(value: &str) -> Vec<String> {
    let normalized = normalize_subject_type(value);
    if normalized.is_empty() {
        return Vec::new();
    }
    vec![
        normalized.clone(),
        pascal_case(&normalized),
        normalized.to_lowercase(),
    ]
}

/// `approvalDomain`.
#[must_use]
pub fn domain_of(subject_type: &str) -> String {
    let normalized = normalize_subject_type(subject_type);
    for (domain, subjects) in DOMAIN_SUBJECTS {
        if subjects.contains(&normalized.as_str()) {
            return (*domain).to_owned();
        }
    }
    "OTHER".to_owned()
}

/// `approvalChangeKind`.
fn change_kind(subject_type: &str, payload: &Value) -> String {
    match payload {
        Value::Array(_) => return "FIELD_EDIT".to_owned(),
        Value::Object(record) => {
            for key in ["kind", "type", "action", "decision"] {
                if let Some(Value::String(value)) = record.get(key) {
                    return value.to_ascii_uppercase();
                }
            }
            if record.get("patch").is_some_and(Value::is_array)
                || (record.get("field").is_some()
                    && (record.get("from").is_some() || record.get("to").is_some()))
            {
                return "FIELD_EDIT".to_owned();
            }
        }
        _ => {}
    }
    if normalize_subject_type(subject_type) == "MERCHANT" {
        "EDIT".to_owned()
    } else {
        "CHANGE".to_owned()
    }
}

fn expires_in_hours(value: Option<chrono::NaiveDateTime>, now: chrono::DateTime<Utc>) -> Value {
    value.map_or(Value::Null, |value| {
        let millis = (value - now.naive_utc()).num_milliseconds();
        let hours = (millis as f64 / 3_600_000.0).ceil();
        Value::from(hours as i64)
    })
}

// ---------------------------------------------------------------- list

fn columns() -> ColumnMap {
    ColumnMap::new()
        .with("id", "ar.id", ColumnKind::Uuid)
        .with("createdAt", "ar.created_at", ColumnKind::Timestamp)
        .with("updatedAt", "ar.updated_at", ColumnKind::Timestamp)
        .with("expiresAt", "ar.expires_at", ColumnKind::Timestamp)
        .with("state", "ar.state::text", ColumnKind::Text)
        .with(
            "stateFilter",
            "ar.state",
            ColumnKind::Enum {
                cast: "\"ApprovalState\"",
                allowed: STATES,
            },
        )
        .with("mode", "ar.mode::text", ColumnKind::Text)
        .with(
            "modeFilter",
            "ar.mode",
            ColumnKind::Enum {
                cast: "\"ApprovalMode\"",
                allowed: MODES,
            },
        )
        .with("subjectType", "ar.subject_type", ColumnKind::Text)
        .with("subjectId", "ar.subject_id", ColumnKind::Text)
        .with("subjectTypeFilter", "ar.subject_type", ColumnKind::Text)
        .with("makerUserId", "ar.maker_user_id", ColumnKind::Uuid)
        .with("checkerUserId", "ar.checker_user_id", ColumnKind::Uuid)
        .with("makerEmail", "maker.email", ColumnKind::Text)
        .with("checkerEmail", "checker.email", ColumnKind::Text)
}

fn spec() -> ListSpec {
    ListSpec::default()
        .with_search(&["subjectId", "subjectType", "makerEmail", "checkerEmail"])
        .with_in("state", "stateFilter")
        .with_in("mode", "modeFilter")
        .with_equals("subjectId", "subjectId")
        .with_equals("makerUserId", "makerUserId")
        .with_equals("checkerUserId", "checkerUserId")
        .with_date(DateFilter::new("createdAt", "createdAt"))
        .with_date(DateFilter::new("expiresAt", "expiresAt").with_keys("expiresFrom", "expiresTo"))
        .with_sortable("subjectType", "subjectType")
        .with_sortable("subjectId", "subjectId")
        .with_sortable("state", "state")
        .with_sortable("mode", "mode")
        .with_sortable("createdAt", "createdAt")
        .with_sortable("expiresAt", "expiresAt")
        .with_default_sort("createdAt", SortDirection::Desc)
        .with_default_page_size(20.0)
}

const FROM: &str = "approval_requests ar
    LEFT JOIN users maker ON maker.id = ar.maker_user_id
    LEFT JOIN users checker ON checker.id = ar.checker_user_id";

const PROJECTION: &str = "ar.id, ar.created_at, ar.updated_at, ar.subject_type, ar.subject_id,
    ar.state::text AS state, ar.mode::text AS mode, ar.base_version, ar.payload_diff_json,
    ar.maker_user_id, ar.checker_user_id, ar.maker_reason, ar.rejection_reason,
    ar.risk_acceptance_note, ar.expires_at, ar.ratify_due_at,
    maker.email AS maker_email, checker.email AS checker_email";

fn validate_filters(request: &HttpRequest) -> Result<(), ApiError> {
    for (key, allowed) in [("state", STATES), ("mode", MODES)] {
        if let Some(raw) = query_string(request, key) {
            let invalid = raw
                .split(',')
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .find(|entry| !allowed.contains(entry));
            if let Some(invalid) = invalid {
                return Err(ApiError::new(
                    400,
                    "INVALID_FILTER",
                    format!("The '{key}' filter value '{invalid}' is invalid"),
                )
                .with_details(json!({ "allowed": allowed })));
            }
        }
    }
    Ok(())
}

fn approval_extra(
    request: &HttpRequest,
    built: &pg_db::BuiltListQuery,
) -> Result<super::support::ExtraFilter, ApiError> {
    use super::support::{ExtraBind, ExtraFilter};
    let mut conditions: Vec<String> = Vec::new();
    let mut binds: Vec<ExtraBind> = Vec::new();
    let mut start = built.binds.len() + 1;
    if let Some(raw) = query_string(request, "subjectType") {
        let values: Vec<String> = raw
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .flat_map(subject_type_variants)
            .collect();
        if !values.is_empty() {
            conditions.push(format!("ar.subject_type::text = ANY(${start}::text[])"));
            binds.push(ExtraBind::Texts(values));
            start += 1;
        }
    }
    if let Some(domain) = query_string(request, "domain") {
        let domain = domain.to_ascii_uppercase();
        if let Some((_, subjects)) = DOMAIN_SUBJECTS.iter().find(|(name, _)| *name == domain) {
            let values: Vec<String> = subjects
                .iter()
                .flat_map(|value| subject_type_variants(value))
                .collect();
            conditions.push(format!("ar.subject_type::text = ANY(${start}::text[])"));
            binds.push(ExtraBind::Texts(values));
            start += 1;
        }
    }
    match query_string(request, "expired").as_deref() {
        Some("true") => conditions.push("ar.expires_at < now()".to_owned()),
        Some("false") => {
            conditions.push("(ar.expires_at IS NULL OR ar.expires_at >= now())".to_owned())
        }
        _ => {}
    }
    let _ = start;
    Ok(ExtraFilter {
        sql: conditions.join(" AND "),
        binds,
    })
}

fn row(approval: &sqlx::postgres::PgRow) -> Value {
    let now = Utc::now();
    let subject_type = normalize_subject_type(&text(approval, "subject_type"));
    let payload = jsonb(approval, "payload_diff_json");
    let expires_at = timestamp(approval, "expires_at");
    json!({
        "id": uuid_json(approval, "id"),
        "subjectType": subject_type,
        "subjectId": text(approval, "subject_id"),
        "domain": domain_of(&text(approval, "subject_type")),
        "kind": change_kind(&subject_type, &payload),
        "state": text(approval, "state"),
        "mode": text(approval, "mode"),
        "baseVersion": super::support::int_json(approval, "base_version"),
        "makerUserId": uuid_json(approval, "maker_user_id"),
        "makerName": super::support::opt_text(approval, "maker_email").unwrap_or_default(),
        "checkerName": super::support::opt_text(approval, "checker_email").unwrap_or_default(),
        "makerReason": super::support::text_value(approval, "maker_reason"),
        "rejectionReason": super::support::text_value(approval, "rejection_reason"),
        "riskAcceptanceNote": super::support::text_value(approval, "risk_acceptance_note"),
        "payloadDiff": payload,
        "createdAt": ts_json(approval, "created_at"),
        "updatedAt": ts_json(approval, "updated_at"),
        "expiresAt": ts_json(approval, "expires_at"),
        "ratifyDueAt": ts_json(approval, "ratify_due_at"),
        "expired": expires_at.is_some_and(|value| value < now.naive_utc()),
        "ageHours": age_hours(timestamp(approval, "created_at"), now),
        "expiresInHours": expires_in_hours(expires_at, now),
    })
}

/// Attach the human-readable subject context to list rows.
///
/// UUID-keyed subjects are resolved in one batched query per subject type for the whole page
/// (`id = ANY($n)`) instead of one query per row. The projection is the same one the detail route
/// uses, so list and detail carry identical `subjectContext` values. String-keyed subjects
/// (worker controls, feature flags, platform settings, backup policies, shard repair) keep the
/// per-row projection with bounded concurrency because they are rare and keyed by text. AML case
/// context keeps the confidential-access gate used by the detail route.
async fn hydrate_subject_contexts(
    state: &AppState,
    items: Vec<Value>,
    principal: Option<&Principal>,
) -> Result<Vec<Value>, ApiError> {
    // Batch the UUID-keyed subject contexts: one query per subject type for the whole page
    // instead of one query per row. The context SQL is the same projection the detail uses, so
    // the list and detail carry byte-identical `subjectContext` values.
    let mut contexts: Vec<Option<Value>> = (0..items.len()).map(|_| None).collect();
    let mut groups: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    let mut fallbacks: Vec<(usize, String, String, Value)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let subject_type = item
            .get("subjectType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let subject_id = item
            .get("subjectId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let payload = item.get("payloadDiff").cloned().unwrap_or(Value::Null);
        let normalized = normalize_subject_type(&subject_type);
        if normalized == "AML_CASE" && require_confidential_aml(principal).is_err() {
            contexts[index] = Some(json!({
                "contextType": "AML_CASE",
                "confidential": true,
            }));
            continue;
        }
        // Canonicalise the UUID before grouping: the context query returns canonical lowercase
        // ids, so an uppercase (or otherwise non-canonical) stored subject id would otherwise
        // miss in `by_id` even though the detail route resolves it after parsing.
        let canonical_id = Uuid::parse_str(&subject_id).ok().map(|id| id.to_string());
        if uuid_context_sql(&normalized).is_some() {
            if let Some(canonical_id) = canonical_id {
                groups
                    .entry(normalized)
                    .or_default()
                    .push((index, canonical_id));
                continue;
            }
        }
        fallbacks.push((index, subject_type, subject_id, payload));
    }
    for (subject, entries) in groups {
        let Some(template) = uuid_context_sql(&subject) else {
            continue;
        };
        // Every UUID context query compares its primary key once (`= $1`); widen it to the page's
        // id set and reuse the identical projection.
        let sql = template.replace(" = $1", " = ANY($1)");
        let ids: Vec<Uuid> = entries
            .iter()
            .filter_map(|(_, id)| Uuid::parse_str(id).ok())
            .collect();
        if ids.is_empty() {
            continue;
        }
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&ids)
            .fetch_all(&state.pools.main)
            .await
            .map_err(super::support::database_error)?;
        let mut by_id: HashMap<String, Value> = HashMap::with_capacity(rows.len());
        for row in rows {
            let data: Value = row
                .try_get("data")
                .map_err(super::support::database_error)?;
            if let Some(id) = data.get("id").and_then(Value::as_str) {
                by_id.insert(id.to_owned(), data);
            }
        }
        for (index, id) in entries {
            // Several approvals can reference the same subject (for example a retained executed
            // role change beside a new one); keep the context for every occurrence.
            contexts[index] = Some(by_id.get(&id).cloned().unwrap_or(Value::Null));
        }
    }
    if !fallbacks.is_empty() {
        use futures_util::StreamExt;
        let calls =
            fallbacks
                .into_iter()
                .map(|(index, subject_type, subject_id, payload)| async move {
                    let context =
                        subject_context(state, &subject_type, &subject_id, &payload).await?;
                    Ok::<(usize, Value), ApiError>((index, context))
                });
        let mut stream = futures_util::stream::iter(calls).buffer_unordered(8);
        while let Some(result) = stream.next().await {
            let (index, context) = result?;
            contexts[index] = Some(context);
        }
        drop(stream);
    }
    let mut hydrated = Vec::with_capacity(items.len());
    for (index, mut item) in items.into_iter().enumerate() {
        let context = contexts[index].take().unwrap_or(Value::Null);
        if let Some(object) = item.as_object_mut() {
            object.insert("subjectContext".to_owned(), context);
        }
        hydrated.push(item);
    }
    Ok(hydrated)
}

async fn list(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    validate_filters(request)?;
    let built = build_list(request, &spec(), &columns())?;
    let extra = approval_extra(request, &built)?;
    let rows = fetch_list(&state.pools.main, &built, PROJECTION, FROM, Some(&extra)).await?;
    let total = count_list(&state.pools.main, &built, FROM, Some(&extra)).await?;
    let items = hydrate_subject_contexts(state, rows.iter().map(row).collect(), principal).await?;
    let response = list_envelope("approvals", Value::Array(items), total, &built);
    Ok(super::support::with_cursor(
        response,
        &built,
        &rows,
        "created_at",
    ))
}

async fn export(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    validate_filters(request)?;
    let built = build_list(request, &spec(), &columns())?;
    let extra = approval_extra(request, &built)?;
    let mut where_sql = built.where_sql.clone();
    if !extra.sql.trim().is_empty() {
        where_sql = if where_sql.is_empty() {
            format!("WHERE {}", extra.sql)
        } else {
            format!("{where_sql} AND {}", extra.sql)
        };
    }
    let sql = format!(
        "SELECT {PROJECTION} FROM {FROM} {where_sql} ORDER BY {} LIMIT 5000",
        built.order_by_sql
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in &built.binds {
        query = match bind {
            pg_db::SqlBind::Text(value) => query.bind(value.as_str()),
            pg_db::SqlBind::Bool(value) => query.bind(*value),
        };
    }
    for bind in &extra.binds {
        query = match bind {
            super::support::ExtraBind::Text(value) => query.bind(value.as_str()),
            super::support::ExtraBind::Texts(values) => query.bind(values.clone()),
        };
    }
    let rows = query
        .fetch_all(&state.pools.main)
        .await
        .map_err(super::support::database_error)?;
    let total = count_list(&state.pools.main, &built, FROM, Some(&extra))
        .await?
        .unwrap_or(0);
    let items: Vec<Value> = rows.iter().map(row).collect();
    Ok(export_envelope(
        "approvals",
        Value::Array(items),
        total,
        rows.len(),
    ))
}

// ---------------------------------------------------------------- summary

async fn summary_value(state: &AppState) -> Result<Value, ApiError> {
    let clock = Utc::now();
    let now = clock.naive_utc();
    let soon = now + Duration::hours(24);
    // One grouped aggregate for the queue instead of transferring every pending row and
    // aggregating it in Rust. The groups are (subject type, state, mode) so the row count is at
    // most a few dozen regardless of how large the queue grows; the per-group oldest timestamp,
    // expiry buckets and ratification bucket aggregate exactly the same values.
    let rows = sqlx::query(
        "SELECT subject_type, state::text AS state, mode::text AS mode,
                count(*)::bigint AS count,
                min(created_at) AS oldest_created_at,
                count(*) FILTER (WHERE expires_at < $2)::bigint AS expired,
                count(*) FILTER (WHERE expires_at >= $2 AND expires_at <= $3)::bigint AS expiring_soon,
                count(*) FILTER (WHERE mode::text = 'EMERGENCY_RATIFICATION'
                                   AND ratify_due_at <= $2)::bigint AS emergency_due
           FROM approval_requests
          WHERE state::text = ANY($1::text[])
          GROUP BY subject_type, state::text, mode::text",
    )
    .bind(PENDING_STATES)
    .bind(now)
    .bind(soon)
    .fetch_all(&state.pools.main)
    .await
    .map_err(super::support::database_error)?;
    let mut by_state: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    let mut by_subject: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    let mut by_domain: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    let mut total = 0i64;
    let mut expired = 0i64;
    let mut expiring_soon = 0i64;
    let mut emergency_due = 0i64;
    let mut oldest_age = 0i64;
    for row in &rows {
        let count: i64 = row
            .try_get("count")
            .map_err(super::support::database_error)?;
        let state = text(row, "state");
        total += count;
        *by_state.entry(state).or_insert(0) += count;
        let subject = normalize_subject_type(&text(row, "subject_type"));
        *by_subject.entry(subject.clone()).or_insert(0) += count;
        *by_domain.entry(domain_of(&subject)).or_insert(0) += count;
        oldest_age = oldest_age.max(age_hours(timestamp(row, "oldest_created_at"), clock));
        expired += row
            .try_get::<i64, _>("expired")
            .map_err(super::support::database_error)?;
        expiring_soon += row
            .try_get::<i64, _>("expiring_soon")
            .map_err(super::support::database_error)?;
        emergency_due += row
            .try_get::<i64, _>("emergency_due")
            .map_err(super::support::database_error)?;
    }
    let by_state: Map<String, Value> = by_state
        .into_iter()
        .map(|(key, value)| (key, Value::from(value)))
        .collect();
    let mut subjects: Vec<(String, i64)> = by_subject.into_iter().collect();
    subjects.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let mut domains: Vec<(String, i64)> = by_domain.into_iter().collect();
    domains.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    Ok(json!({
        "totalPending": total,
        "byState": by_state,
        "bySubjectType": subjects.into_iter().map(|(subject_type, count)| json!({"subjectType": subject_type, "count": count})).collect::<Vec<_>>(),
        "byDomain": domains.into_iter().map(|(domain, count)| json!({"domain": domain, "count": count})).collect::<Vec<_>>(),
        "expired": expired,
        "expiringSoon": expiring_soon,
        "emergencyDue": emergency_due,
        "oldestAgeHours": oldest_age,
    }))
}

// ---------------------------------------------------------------- detail

fn check_blocked_reason(
    approval: &sqlx::postgres::PgRow,
    principal: Option<&Principal>,
    join_request_admin_maker: bool,
) -> Option<String> {
    let state = text(approval, "state");
    if !PENDING_STATES.contains(&state.as_str()) {
        return Some("APPROVAL_NOT_PENDING".to_owned());
    }
    let actor = principal
        .and_then(|principal| principal.user_id.clone())
        .unwrap_or_default();
    if text(approval, "maker_user_id") == actor {
        return Some("MAKER_CANNOT_CHECK".to_owned());
    }
    let subject = normalize_subject_type(&text(approval, "subject_type"));
    let role = principal
        .and_then(|principal| principal.role.clone())
        .unwrap_or_default();
    if subject == "JOIN_REQUEST" && join_request_admin_maker {
        return Some("ADMIN_ASSISTED_MAKER_CANNOT_CHECK".to_owned());
    }
    if matches!(subject.as_str(), "ROUTE_HEALTH_OVERRIDE" | "GATEWAY")
        && !principal.is_some_and(|principal| {
            principal
                .authorities
                .iter()
                .any(|authority| authority == "*" || authority == "gateway:write")
        })
    {
        return Some(
            if subject == "GATEWAY" {
                "GATEWAY_CHECKER_AUTHORITY_REQUIRED"
            } else {
                "ROUTE_HEALTH_CHECKER_AUTHORITY_REQUIRED"
            }
            .to_owned(),
        );
    }
    // Derive the advisory `canCheck` from the same domain-role table the dispatcher enforces, so
    // the console never offers a checker action the execution path will 403.
    if let Some(subject_type) = pg_domain_gov::ApprovalSubjectType::from_wire(&subject) {
        if let Some(roles) = subject_type.domain_checker_roles() {
            let role_upper = role.to_ascii_uppercase();
            if !roles
                .iter()
                .any(|allowed| allowed.as_str() == role_upper.as_str())
            {
                let code = match subject.as_str() {
                    "MERCHANT" => "MERCHANT_CHECKER_DOMAIN_FORBIDDEN",
                    "ADJUSTMENT" => "ADJUSTMENT_CHECKER_DOMAIN_FORBIDDEN",
                    other => return Some(format!("{other}_CHECKER_DOMAIN_FORBIDDEN")),
                };
                return Some(code.to_owned());
            }
        }
    }
    None
}

/// The UUID-keyed subject contexts (`subject_id` is a UUID).
fn uuid_context_sql(subject: &str) -> Option<&'static str> {
    match subject {
        "ACCESS_ROLE" => Some(
            "SELECT jsonb_build_object('contextType','ACCESS_ROLE','id',ar.id,'name',ar.name,
                    'slug',ar.slug,'status',ar.status,'isSystem',ar.is_system,
                    'governanceTrack',ar.governance_track::text,'version',ar.version,
                    'lockVersion',ar.version) AS data
             FROM access_roles ar WHERE ar.id = $1",
        ),
        "MERCHANT" => Some(
            "SELECT jsonb_build_object('contextType','MERCHANT','id',id,'legalName',legal_name,
                    'tradeName',trade_name,'displayName',display_name,'status',status::text,
                    'kybStatus',kyb_status::text,'riskTier',risk_tier::text) AS data
             FROM merchants WHERE id = $1",
        ),
        "JOIN_REQUEST" => Some(
            "SELECT jsonb_build_object('contextType','JOIN_REQUEST','id',jr.id,'status',jr.status::text,
                    'onboardingChannel',jr.onboarding_channel::text,'proposedRiskTier',jr.proposed_risk_tier::text,
                    'submittedAt',to_char(jr.submitted_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'slaDueAt',to_char(jr.sla_due_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'decision',jr.decision,
                    'merchant',jsonb_build_object('id',m.id,'tradeName',m.trade_name,'legalName',m.legal_name)) AS data
             FROM join_requests jr JOIN merchants m ON m.id = jr.merchant_id WHERE jr.id = $1",
        ),
        "ADJUSTMENT" => Some(
            "SELECT jsonb_build_object('kind','ADJUSTMENT','id',a.id,'type',a.type::text,
                    'amount',to_char(a.amount,'FM999999999999990.0000'),'state',a.state::text,
                    'reason',a.reason,'sourceAttemptId',a.source_attempt_id,'disputeId',a.dispute_id,
                    'targetGlAccount',jsonb_build_object('currency',ga.currency,'accountType',ga.account_type::text,
                        'ownerId',ga.owner_id)) AS data
             FROM adjustments a JOIN gl_accounts ga ON ga.id = a.target_gl_account_id WHERE a.id = $1",
        ),
        "OPERATOR_CASE" => Some(
            "SELECT jsonb_build_object('contextType','OPERATOR_CASE','id',oc.id,'kind',oc.kind::text,
                    'priority',oc.priority::text,'state',oc.state::text,
                    'slaDueAt',to_char(oc.sla_due_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'attemptId',oc.attempt_id,
                    'attempt',CASE WHEN pa.id IS NULL THEN NULL ELSE
                        jsonb_build_object('reference',pa.reference,'status',pa.status::text) END) AS data
             FROM operator_cases oc LEFT JOIN payment_attempts pa ON pa.id = oc.attempt_id WHERE oc.id = $1",
        ),
        "WALLET" => Some(
            "SELECT jsonb_build_object('contextType','WALLET','id',w.id,'merchantId',w.merchant_id,
                    'currency',w.currency,'status',w.status::text,'glAccountId',w.gl_account_id,'name',w.name,
                    'merchant',jsonb_build_object('id',m.id,'tradeName',m.trade_name,'legalName',m.legal_name,
                        'status',m.status::text)) AS data
             FROM wallets w JOIN merchants m ON m.id = w.merchant_id WHERE w.id = $1",
        ),
        "APPLICATION" => Some(
            "SELECT jsonb_build_object('contextType','APPLICATION','id',ap.id,'name',ap.name,
                    'merchantId',ap.merchant_id,'status',ap.status::text,'assignedWalletId',ap.assigned_wallet_id,
                    'expectedMonthlyVolume',ap.expected_monthly_volume,
                    'merchant',jsonb_build_object('id',m.id,'tradeName',m.trade_name,'legalName',m.legal_name,
                        'status',m.status::text)) AS data
             FROM applications ap JOIN merchants m ON m.id = ap.merchant_id WHERE ap.id = $1",
        ),
        "POS_TERMINAL" => Some(
            "SELECT jsonb_build_object('contextType','POS_TERMINAL','id',pt.id,'name',pt.name,
                    'location',pt.location,'status',pt.status::text,'applicationId',pt.application_id,
                    'application',jsonb_build_object('id',ap.id,'name',ap.name,'merchantId',ap.merchant_id,
                        'merchant',jsonb_build_object('id',m.id,'tradeName',m.trade_name,'legalName',m.legal_name))) AS data
             FROM pos_terminals pt JOIN applications ap ON ap.id = pt.application_id
             JOIN merchants m ON m.id = ap.merchant_id WHERE pt.id = $1",
        ),
        "KYB_DOCUMENT" => Some(
            "SELECT jsonb_build_object('contextType','KYB_DOCUMENT','id',d.id,
                    'docType',d.doc_type::text,'status',d.status::text,
                    'avStatus',d.av_status::text,'originalFileName',d.original_file_name,
                    'mime',d.mime,'sizeBytes',d.size_bytes,'joinRequestId',d.join_request_id,
                    'expiresOn',to_char(d.expires_on,'YYYY-MM-DD'),
                    'reviewedAt',to_char(d.reviewed_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'merchant',jsonb_build_object('id',m.id,'tradeName',m.trade_name,
                        'legalName',m.legal_name,'status',m.status::text)) AS data
             FROM kyb_documents d JOIN merchants m ON m.id = d.merchant_id WHERE d.id = $1",
        ),
        "GATEWAY_VERSION" => Some(
            "SELECT jsonb_build_object('contextType','GATEWAY_VERSION','id',gv.id,'versionNumber',gv.version_number,
                    'state',gv.state::text,'gatewayId',gv.gateway_id,
                    'providerFamily',g.provider_family,
                    'providerSource',g.provider_source::text,
                    'providerEnvironment',g.provider_environment::text,
                    'provenance',g.provenance,
                    'contractVersion',g.contract_version,
                    'contractHash',g.contract_hash,
                    'gateway',jsonb_build_object('code',g.code,'name',g.name,
                        'providerFamily',g.provider_family,
                        'providerSource',g.provider_source::text,
                        'providerEnvironment',g.provider_environment::text,
                        'provenance',g.provenance)) AS data
             FROM gateway_versions gv JOIN gateways g ON g.id = gv.gateway_id WHERE gv.id = $1",
        ),
        "GATEWAY" => Some(
            "SELECT jsonb_build_object('contextType','GATEWAY','id',g.id,'code',g.code,
                    'name',g.name,'status',g.status::text,'kind',g.kind::text,
                    'operator',g.operator,'country',g.country,
                    'verificationState',g.verification_state::text,
                    'riskClass',g.risk_class::text,
                    'providerFamily',g.provider_family,
                    'providerSource',g.provider_source::text,
                    'providerEnvironment',g.provider_environment::text,
                    'provenance',g.provenance,
                    'contractVersion',g.contract_version,
                    'contractHash',g.contract_hash) AS data
             FROM gateways g WHERE g.id = $1",
        ),
        "COMMISSION_PROFILE" => Some(
            "SELECT jsonb_build_object('contextType','COMMISSION_PROFILE','id',cp.id,'railCode',cp.rail_code,
                    'calcType',cp.calc_type::text,'flatFee',to_char(cp.flat_fee,'FM999999999999990.0000'),
                    'percentageRate',to_char(cp.percentage_rate,'FM999999999999990.000000'),
                    'feeBearerDefault',cp.fee_bearer_default::text,
                    'merchantId',cp.merchant_id,'applicationId',cp.application_id,'version',cp.version) AS data
             FROM commission_profiles cp WHERE cp.id = $1",
        ),
        "VELOCITY_RULE" => Some(
            "SELECT jsonb_build_object('contextType','VELOCITY_RULE','id',v.id,'scopeType',v.scope_type::text,
                    'scopeValue',v.scope_value,'windowSeconds',v.window_seconds,'maxCount',v.max_count,
                    'maxAmount',to_char(v.max_amount,'FM999999999999990.0000'),'action',v.action::text,
                    'active',v.active,'version',v.version) AS data
             FROM velocity_rules v WHERE v.id = $1",
        ),
        "USER" => Some(
            "SELECT jsonb_build_object('contextType','USER','id',u.id,'email',u.email,'role',u.role::text,
                    'status',u.status::text,'isMaker',u.is_maker,'isChecker',u.is_checker,
                    'mfaRequired',u.mfa_required,
                    'phoneMasked',CASE WHEN u.phone IS NULL THEN NULL
                        ELSE '*******' || right(u.phone, 4) END,
                    'passwordSet',(u.password_hash IS NOT NULL),
                    'invitationAccepted',(u.password_hash IS NOT NULL AND u.invitation_token_hash IS NULL),
                    'invitationExpiresAt',to_char(u.invitation_expires_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'invitedById',u.invited_by,'invitedByEmail',inviter.email,
                    'authoritiesMap',u.authorities_map,
                    'directAuthorities',u.direct_authorities,
                    'deniedAuthorities',u.denied_authorities,
                    'assignedRoles',COALESCE((
                        SELECT jsonb_agg(
                            jsonb_build_object('id',ar.id,'name',ar.name,'slug',ar.slug,'status',ar.status,'isSystem',ar.is_system)
                            ORDER BY ar.is_system DESC, lower(ar.name)
                        )
                        FROM user_access_roles uar
                        JOIN access_roles ar ON ar.id = uar.role_id
                        WHERE uar.user_id = u.id
                    ), '[]'::jsonb),
                    'createdAt',to_char(u.created_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'updatedAt',to_char(u.updated_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')) AS data
             FROM users u LEFT JOIN users inviter ON inviter.id = u.invited_by
             WHERE u.id = $1",
        ),
        "ROUTE_HEALTH_OVERRIDE" => Some(
            "SELECT jsonb_build_object('contextType','ROUTE_HEALTH_OVERRIDE','id',rr.id,
                    'healthState',rr.health_state::text,'healthComputedState',rr.health_computed_state::text,
                    'healthComputedReason',rr.health_computed_reason,
                    'healthOverrideState',rr.health_override_state::text,
                    'healthOverrideReason',rr.health_override_reason,
                    'healthOverrideExpiresAt',to_char(rr.health_override_expires_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'rail',jsonb_build_object('code',r.code,'nameEn',r.name_en),
                    'gateway',jsonb_build_object('code',g.code,'name',g.name)) AS data
             FROM rail_routes rr JOIN rails r ON r.id = rr.rail_id JOIN gateways g ON g.id = rr.gateway_id
             WHERE rr.id = $1",
        ),
        "AML_CASE" => Some(
            "SELECT jsonb_build_object('contextType','AML_CASE','id',ac.id,'status',ac.status::text,
                    'severity',ac.severity::text,'triggerReason',ac.trigger_reason,
                    'slaDueAt',to_char(ac.sla_due_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'subjectType',ac.subject_type::text,'subjectId',ac.subject_id) AS data
             FROM aml_cases ac WHERE ac.id = $1",
        ),
        "AML_RULE" => Some(
            "SELECT jsonb_build_object('contextType','AML_RULE','id',r.id,'code',r.code,'name',r.name,
                    'ruleType',r.rule_type::text,'action',r.action::text,
                    'severity',r.base_severity::text,'active',r.active,'version',r.version,
                    'effectiveFrom',to_char(r.effective_from,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'effectiveTo',to_char(r.effective_to,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')) AS data
             FROM aml_rules r WHERE r.id = $1",
        ),
        "REPORTING_RULE" => Some(
            "SELECT jsonb_build_object('contextType','REPORTING_RULE','id',r.id,
                    'authority',r.authority,'reportType',r.report_type::text,
                    'thresholdAmount',to_char(r.threshold_amount,'FM999999999999990.0000'),
                    'currency',r.currency,'status',r.status::text,
                    'effectiveFrom',to_char(r.effective_from,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                    'effectiveTo',to_char(r.effective_to,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')) AS data
             FROM reporting_rules r WHERE r.id = $1",
        ),
        "REPORTING_RULE_SCHEMA_BINDING" => Some(
            "SELECT jsonb_build_object('contextType','REPORTING_RULE_SCHEMA_BINDING','id',r.id,
                    'authority',r.authority,'reportType',r.report_type::text,
                    'reportCode',r.source_reference,'status',r.status::text,
                    'bindings',COALESCE((
                        SELECT jsonb_agg(jsonb_build_object(
                            'format',b.format::text,'schemaCode',sc.schema_code,'version',sc.version)
                            ORDER BY b.format::text)
                          FROM regulatory_rule_schema_bindings b
                          JOIN regulatory_report_schemas sc ON sc.id = b.schema_id
                         WHERE b.rule_id = r.id), '[]'::jsonb)) AS data
             FROM reporting_rules r WHERE r.id = $1",
        ),
        "REGULATORY_REPORT_SCHEMA" => Some(
            "SELECT jsonb_build_object('contextType','REGULATORY_REPORT_SCHEMA','id',sc.id,
                    'authority',sc.authority,'reportType',sc.report_type::text,
                    'reportCode',sc.report_code,'format',sc.format::text,
                    'schemaCode',sc.schema_code,'name',sc.name,'version',sc.version,
                    'revision',sc.revision,'status',sc.status::text) AS data
             FROM regulatory_report_schemas sc WHERE sc.id = $1",
        ),
        "REGULATORY_REPORT" => Some(
            "SELECT jsonb_build_object('contextType','REGULATORY_REPORT','id',r.id,
                    'reportType',r.report_type::text,'authority',r.authority,
                    'status',r.status::text,'reportCode',r.report_code,
                    'periodKey',r.period_key,'confidential',r.confidential,
                    'subjectType',r.subject_type,'subjectId',r.subject_id,
                    'dueAt',to_char(r.due_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')) AS data
             FROM regulatory_reports r WHERE r.id = $1",
        ),
        "FILING_ADAPTER" => Some(
            "SELECT jsonb_build_object('contextType','FILING_ADAPTER','id',a.id,
                    'name',a.name,'authority',a.authority,'kind',a.kind::text,
                    'status',a.status::text,'lastUsedAt',
                        to_char(a.last_used_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')) AS data
             FROM external_filing_adapters a WHERE a.id = $1",
        ),
        "CREDENTIAL_SET" => Some(
            "SELECT jsonb_build_object('contextType','CREDENTIAL_SET','id',c.id,
                    'gatewayCode',g.code,'gatewayName',g.name,
                    'providerFamily',g.provider_family,
                    'providerSource',g.provider_source::text,
                    'providerEnvironment',g.provider_environment::text,
                    'env',c.env::text,'ownerType',c.owner_type::text,
                    'ownerMerchantId',c.owner_merchant_id,
                    'externalMerchantId',c.external_merchant_id,'status',c.status::text,
                    'settlementTarget',c.settlement_target::text,
                    'expiresAt',to_char(c.expires_at,'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')) AS data
             FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id WHERE c.id = $1",
        ),
        "STORAGE_LEGAL_HOLD" => Some(
            "SELECT jsonb_build_object('contextType','STORAGE_LEGAL_HOLD','id',o.id,
                    'namespace',o.namespace::text,'status',o.status::text,
                    'originalFilename',o.original_filename,'byteSize',o.byte_size,
                    'legalHold',o.legal_hold,'legalHoldReason',o.legal_hold_reason,
                    'confidentialityTier',o.confidentiality_tier) AS data
             FROM storage_objects o WHERE o.id = $1",
        ),
        "GL_SHARD_REPAIR" => Some(
            "SELECT jsonb_build_object('contextType','GL_SHARD_REPAIR','id',h.id,
                    'glAccountId',h.gl_account_id,'shardId',h.shard_id,'kind',h.kind,
                    'mode',h.mode,'planHash',h.plan_hash,'beforeBalance',to_char(h.before_balance,'FM999999999999990.0000'),
                    'afterBalance',to_char(h.after_balance,'FM999999999999990.0000'),
                    'delta',to_char(h.delta,'FM999999999999990.0000'),'reason',h.reason) AS data
             FROM gl_shard_repairs h WHERE h.id = $1",
        ),
        "CASHOUT_REQUEST" => Some(
            "SELECT jsonb_build_object('contextType','CASHOUT_REQUEST','id',c.id,
                    'merchantId',c.merchant_id,'walletId',c.wallet_id,
                    'amount',to_char(c.amount,'FM999999999999990.0000'),'state',c.state::text,
                    'currency',w.currency,
                    'merchant',jsonb_build_object('id',m.id,'tradeName',m.trade_name,'legalName',m.legal_name,
                        'status',m.status::text)) AS data
             FROM cashout_requests c
             JOIN wallets w ON w.id = c.wallet_id
             JOIN merchants m ON m.id = c.merchant_id
             WHERE c.id = $1",
        ),
        _ => None,
    }
}

/// The `PLATFORM_SETTING` / `CONFIG_DEFINITION_OVERRIDE` context: the proposal plus the latest
/// stored row (when the payload carries the key/scope).
async fn setting_context(
    state: &AppState,
    context_type: &str,
    subject_id: &str,
    payload: &Value,
) -> Result<Value, ApiError> {
    let record = payload.as_object();
    let field = |key: &str| {
        record
            .and_then(|map| map.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let key = field("key").or_else(|| {
        if subject_id.contains(':') {
            None
        } else {
            Some(subject_id.trim().to_owned()).filter(|value| !value.is_empty())
        }
    });
    let (subject_scope, subject_scope_id) = match subject_id.split_once(':') {
        Some((scope, id)) => (
            Some(scope.trim().to_owned()).filter(|value| !value.is_empty()),
            Some(id.trim().to_owned()).filter(|value| !value.is_empty()),
        ),
        None => (None, None),
    };
    let scope_type = field("scopeType").or(subject_scope);
    let scope_id = field("scopeId").or(subject_scope_id);
    let mut context = json!({
        "contextType": context_type,
        "subjectId": subject_id,
        "key": key.clone(),
        "scopeType": scope_type.clone(),
        "scopeId": scope_id.clone(),
        "proposedValue": payload.get("value").cloned().unwrap_or(Value::Null),
    });
    let Some(key) = key else {
        return Ok(context);
    };
    let row = sqlx::query(
        "SELECT key, scope, scope_type, scope_id, value_json, version, effective_from, effective_to, source
           FROM platform_settings
          WHERE key = $1
            AND ($2::text IS NULL OR scope_type = $2)
            AND ($3::text IS NULL OR scope_id = $3)
          ORDER BY version DESC LIMIT 1",
    )
    .bind(key.as_str())
    .bind(scope_type.as_deref())
    .bind(scope_id.as_deref())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(super::support::database_error)?;
    if let Some(row) = row {
        if let Some(object) = context.as_object_mut() {
            object.insert("currentValue".to_owned(), jsonb(&row, "value_json"));
            object.insert("version".to_owned(), int_json(&row, "version"));
            object.insert("scope".to_owned(), text_value(&row, "scope"));
            object.insert("source".to_owned(), text_value(&row, "source"));
            object.insert("effectiveFrom".to_owned(), ts_json(&row, "effective_from"));
        }
    }
    Ok(context)
}

async fn subject_context(
    state: &AppState,
    subject_type: &str,
    subject_id: &str,
    payload: &Value,
) -> Result<Value, ApiError> {
    let subject = normalize_subject_type(subject_type);
    if subject == "GL_SHARD_REPAIR" {
        // The approval subject is `glAccountId:shardId`; the repair row does not exist yet.
        let Some(account_id) = payload.get("glAccountId").and_then(Value::as_str) else {
            return Ok(Value::Null);
        };
        let Ok(account_id) = uuid::Uuid::parse_str(account_id) else {
            return Ok(Value::Null);
        };
        let shard_id = payload
            .get("shardId")
            .and_then(Value::as_i64)
            .and_then(|value| i16::try_from(value).ok())
            .unwrap_or(0);
        let row = sqlx::query(
            "SELECT jsonb_build_object(
                    'contextType','GL_SHARD_REPAIR','glAccountId',ga.id,
                    'accountType',ga.account_type::text,'ownerId',ga.owner_id,
                    'gatewayId',ga.gateway_id,'currency',trim(ga.currency),
                    'shardId',s.shard_id,
                    'currentBalance',to_char(s.current_balance,'FM999999999999990.0000'),
                    'lineSeq',s.line_seq) AS data
               FROM gl_accounts ga
               LEFT JOIN gl_account_shards s
                 ON s.gl_account_id = ga.id AND s.shard_id = $2
              WHERE ga.id = $1",
        )
        .bind(account_id)
        .bind(shard_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(super::support::database_error)?;
        return Ok(row.map_or(Value::Null, |row| jsonb(&row, "data")));
    }
    if let Some(sql) = uuid_context_sql(&subject) {
        let Ok(id) = uuid::Uuid::parse_str(subject_id.trim()) else {
            return Ok(Value::Null);
        };
        let row = sqlx::query(sql)
            .bind(id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(super::support::database_error)?;
        return Ok(row.map_or(Value::Null, |row| jsonb(&row, "data")));
    }
    match subject.as_str() {
        "WORKER_CONTROL" => {
            let row = sqlx::query(
                "SELECT jsonb_build_object(
                        'contextType','WORKER_CONTROL','name',name,'enabled',enabled,
                        'intervalMs',interval_ms,'batchSize',batch_size,'concurrency',concurrency,
                        'dryRun',dry_run,
                        'pausedUntil',to_char(paused_until AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),
                        'version',version) AS data
                   FROM worker_controls WHERE name = $1",
            )
            .bind(subject_id.trim())
            .fetch_optional(&state.pools.main)
            .await
            .map_err(super::support::database_error)?;
            Ok(row.map_or(Value::Null, |row| jsonb(&row, "data")))
        }
        "FEATURE_FLAG" => {
            let row = sqlx::query(
                "SELECT jsonb_build_object(
                        'contextType','FEATURE_FLAG','key',key,'description',description,
                        'enabled',enabled,'rules',rules_json,'version',version) AS data
                   FROM feature_flags WHERE key = $1",
            )
            .bind(subject_id.trim())
            .fetch_optional(&state.pools.main)
            .await
            .map_err(super::support::database_error)?;
            Ok(row.map_or(Value::Null, |row| jsonb(&row, "data")))
        }
        "PLATFORM_SETTING" | "CONFIG_DEFINITION_OVERRIDE" => {
            setting_context(state, &subject, subject_id, payload).await
        }
        "BACKUP_POLICY" => Ok(json!({
            "contextType": "BACKUP_POLICY",
            "subjectId": subject_id,
            "policy": payload,
        })),
        _ => Ok(Value::Null),
    }
}

pub(super) async fn detail(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let id = require_uuid_param(
        super::support::last_path_segment(request).as_deref(),
        "APPROVAL_REQUEST_NOT_FOUND",
        "The approval request does not exist",
    )?;
    let Some(approval) = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {PROJECTION} FROM {FROM} WHERE ar.id = $1"
    )))
    .bind(super::support::uuid_bind(&id))
    .fetch_optional(&state.pools.main)
    .await
    .map_err(super::support::database_error)?
    else {
        return Err(ApiError::new(
            404,
            "APPROVAL_REQUEST_NOT_FOUND",
            "The approval request does not exist",
        ));
    };
    let subject_type = text(&approval, "subject_type");
    if normalize_subject_type(&subject_type) == "AML_CASE" {
        require_confidential_aml(principal)?;
    }
    let subject_id = text(&approval, "subject_id");
    let payload = jsonb(&approval, "payload_diff_json");
    let context = subject_context(state, &subject_type, &subject_id, &payload).await?;
    let join_request_admin_maker = if normalize_subject_type(&subject_type) == "JOIN_REQUEST" {
        sqlx::query(
            "SELECT onboarding_channel::text AS channel, submitted_by_user_id
             FROM join_requests WHERE id = $1",
        )
        .bind(super::support::uuid_bind(&subject_id))
        .fetch_optional(&state.pools.main)
        .await
        .map_err(super::support::database_error)?
        .is_some_and(|join| {
            text(&join, "channel") == "ADMIN_ASSISTED"
                && principal
                    .and_then(|principal| principal.user_id.as_deref())
                    .is_some_and(|user| uuid_json(&join, "submitted_by_user_id") == user)
        })
    } else {
        false
    };
    let blocked = check_blocked_reason(&approval, principal, join_request_admin_maker);
    let expired =
        timestamp(&approval, "expires_at").is_some_and(|value| value < Utc::now().naive_utc());
    let mut object = row(&approval);
    if let Some(map) = object.as_object_mut() {
        map.insert(
            "payloadDiff".to_owned(),
            jsonb(&approval, "payload_diff_json"),
        );
        map.insert(
            "makerReason".to_owned(),
            super::support::text_value(&approval, "maker_reason"),
        );
        map.insert(
            "rejectionReason".to_owned(),
            super::support::text_value(&approval, "rejection_reason"),
        );
        map.insert(
            "riskAcceptanceNote".to_owned(),
            super::support::text_value(&approval, "risk_acceptance_note"),
        );
        map.insert("subjectContext".to_owned(), context);
        map.insert("canCheck".to_owned(), Value::Bool(blocked.is_none()));
        map.insert(
            "checkBlockedReason".to_owned(),
            blocked.clone().map_or(Value::Null, Value::String),
        );
        map.insert(
            "canApprove".to_owned(),
            Value::Bool(blocked.is_none() && !expired),
        );
    }
    Ok(json!({ "approval": object }))
}

// ---------------------------------------------------------------- exports/summary handlers

fn list_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { result_response(request, list(state, request, principal).await) })
}

fn export_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { result_response(request, export(state, request, principal).await) })
}

fn summary_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { result_response(request, summary_value(state).await) })
}

fn summary_export_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = summary_value(state).await.map(|mut value| {
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "exportedAt".to_owned(),
                    super::support::iso_required(Utc::now()),
                );
            }
            value
        });
        result_response(request, result)
    })
}

fn detail_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { result_response(request, detail(state, request, principal).await) })
}

fn result_response(request: &HttpRequest, result: Result<Value, ApiError>) -> HttpResponse {
    match result {
        Ok(value) => json_ok(&value),
        Err(error) => crate::http::error_response(request, error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_uuid_subject_has_a_context_query_including_cashouts() {
        for subject in [
            "MERCHANT",
            "JOIN_REQUEST",
            "ADJUSTMENT",
            "OPERATOR_CASE",
            "WALLET",
            "APPLICATION",
            "POS_TERMINAL",
            "GATEWAY",
            "GATEWAY_VERSION",
            "COMMISSION_PROFILE",
            "VELOCITY_RULE",
            "USER",
            "ACCESS_ROLE",
            "ROUTE_HEALTH_OVERRIDE",
            "AML_CASE",
            "CASHOUT_REQUEST",
        ] {
            assert!(
                uuid_context_sql(subject).is_some(),
                "{subject} has no subject context query"
            );
        }
        assert!(uuid_context_sql("WORKER_CONTROL").is_none());
        assert!(uuid_context_sql("FEATURE_FLAG").is_none());
        assert!(uuid_context_sql("PLATFORM_SETTING").is_none());
        assert!(uuid_context_sql("CONFIG_DEFINITION_OVERRIDE").is_none());
        assert!(uuid_context_sql("BACKUP_POLICY").is_none());
    }

    #[test]
    fn subject_aliases_normalize_for_the_new_contexts() {
        for (wire, expected) in [
            ("cashout-request", "CASHOUT_REQUEST"),
            ("worker control", "WORKER_CONTROL"),
            ("featureFlag", "FEATURE_FLAG"),
            ("config-definition-override", "CONFIG_DEFINITION_OVERRIDE"),
            ("platform_setting", "PLATFORM_SETTING"),
            ("backup_policy", "BACKUP_POLICY"),
        ] {
            assert_eq!(normalize_subject_type(wire), expected);
        }
    }
}
