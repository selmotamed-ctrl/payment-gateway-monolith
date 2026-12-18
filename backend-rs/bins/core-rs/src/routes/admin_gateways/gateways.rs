//! Gateway collections, gateway detail, gateway summaries and the version list.
//!
//! Ports `admin.ts:13006-13344` (`GET /gateways`, `/gateways/summary`, `/gateways/:id`,
//! `/gateways/:id/versions`). The gateway list re-uses the `listQuery` contract and mirrors the
//! Prisma include projection: the page first loads the gateways, then their version summaries and
//! the per-gateway route-health buckets, exactly the three reads of the TS handler.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ntex::web::HttpRequest;
use pg_db::{ColumnKind, ColumnMap, DateFilter, ListSpec, SortDirection};
use pg_http::ApiError;
use serde_json::{Map, Value};
use sqlx::Row;
use uuid::Uuid;

use super::super::common;
use super::{
    build_page, col_char, col_date, col_i32, col_i64, col_json, col_opt_date, col_opt_json,
    col_opt_text, col_opt_uuid, col_text, col_uuid, get_json, list_body, not_found, object,
    uuid_param,
};
use crate::state::AppState;

const GATEWAY_LIST_COLUMNS: &[&str] = &[
    "g.id",
    "g.created_at",
    "g.updated_at",
    "g.code",
    "g.name",
    "g.operator",
    "g.country::text AS country",
    "g.aliases",
    "g.kind::text AS kind",
    "g.status::text AS status",
    "g.active_version_id",
    "g.verification_state::text AS verification_state",
    "g.risk_class::text AS risk_class",
    "g.metadata",
    "g.provider_family",
    "g.provider_source::text AS provider_source",
    "g.provider_environment::text AS provider_environment",
    "g.provenance",
    "g.contract_version",
    "g.contract_hash",
    "g.health_state::text AS health_state",
    "g.health_computed_state::text AS health_computed_state",
    "g.health_computed_reason",
    "g.health_computed_at",
    "g.health_override_state::text AS health_override_state",
    "g.health_override_reason",
    "g.health_override_set_at",
    "g.health_override_set_by",
    "g.health_override_expires_at",
    "g.health_override_approval_id",
    "g.health_reason",
    "g.health_changed_at",
    "av.version_number AS active_version_number",
    "av.state::text AS active_version_state",
    "(SELECT count(*) FROM credential_sets c WHERE c.gateway_id = g.id) AS credential_set_count",
    "(SELECT count(*) FROM rail_routes r WHERE r.gateway_id = g.id) AS route_count",
    "(SELECT count(*) FROM statement_sources s WHERE s.gateway_id = g.id) AS statement_source_count",
];

const GATEWAY_FROM: &str =
    "gateways g LEFT JOIN gateway_versions av ON av.id = g.active_version_id";

fn gateway_columns() -> ColumnMap {
    ColumnMap::new()
        .with("id", "g.id", ColumnKind::Uuid)
        .with("code", "g.code", ColumnKind::Text)
        .with("name", "g.name", ColumnKind::Text)
        .with("operator", "g.operator", ColumnKind::Text)
        .with("status", "g.status::text", ColumnKind::Text)
        .with("kind", "g.kind::text", ColumnKind::Text)
        .with(
            "verificationState",
            "g.verification_state::text",
            ColumnKind::Text,
        )
        .with("riskClass", "g.risk_class::text", ColumnKind::Text)
        .with("country", "g.country::text", ColumnKind::Text)
        .with("providerFamily", "g.provider_family", ColumnKind::Text)
        .with(
            "providerSource",
            "g.provider_source::text",
            ColumnKind::Text,
        )
        .with(
            "providerEnvironment",
            "g.provider_environment::text",
            ColumnKind::Text,
        )
        .with("provenance", "g.provenance", ColumnKind::Text)
        .with("activeVersionId", "g.active_version_id", ColumnKind::Uuid)
        .with("createdAt", "g.created_at", ColumnKind::Timestamp)
        .with("updatedAt", "g.updated_at", ColumnKind::Timestamp)
}

fn gateway_spec() -> ListSpec {
    ListSpec::default()
        .with_search(&["code", "name", "operator"])
        .with_in("status", "status")
        .with_equals("kind", "kind")
        .with_equals("verificationState", "verificationState")
        .with_equals("riskClass", "riskClass")
        .with_equals("country", "country")
        .with_equals("providerFamily", "providerFamily")
        .with_equals("providerSource", "providerSource")
        .with_equals("providerEnvironment", "providerEnvironment")
        .with_equals("provenance", "provenance")
        .with_date(DateFilter::new("createdAt", "createdAt"))
        .with_sortable("code", "code")
        .with_sortable("name", "name")
        .with_sortable("operator", "operator")
        .with_sortable("status", "status")
        .with_sortable("kind", "kind")
        .with_sortable("createdAt", "createdAt")
        .with_default_sort("code", SortDirection::Asc)
}

pub(super) fn gateway_scalars(row: &sqlx::postgres::PgRow) -> Result<Map<String, Value>, ApiError> {
    let mut map = Map::new();
    map.insert("id".to_owned(), Value::String(col_uuid(row, "id")?));
    map.insert(
        "createdAt".to_owned(),
        Value::String(col_date(row, "created_at")?),
    );
    map.insert(
        "updatedAt".to_owned(),
        Value::String(col_date(row, "updated_at")?),
    );
    map.insert("code".to_owned(), Value::String(col_text(row, "code")?));
    map.insert("name".to_owned(), Value::String(col_text(row, "name")?));
    map.insert(
        "operator".to_owned(),
        Value::String(col_text(row, "operator")?),
    );
    map.insert(
        "country".to_owned(),
        Value::String(col_char(row, "country")?),
    );
    map.insert("aliases".to_owned(), col_json(row, "aliases")?);
    map.insert("kind".to_owned(), Value::String(col_text(row, "kind")?));
    map.insert("status".to_owned(), Value::String(col_text(row, "status")?));
    map.insert(
        "activeVersionId".to_owned(),
        col_opt_uuid(row, "active_version_id")?.map_or(Value::Null, Value::String),
    );
    map.insert(
        "verificationState".to_owned(),
        Value::String(col_text(row, "verification_state")?),
    );
    map.insert(
        "riskClass".to_owned(),
        Value::String(col_text(row, "risk_class")?),
    );
    map.insert(
        "metadata".to_owned(),
        col_opt_json(row, "metadata")?.unwrap_or(Value::Null),
    );
    map.insert(
        "providerFamily".to_owned(),
        Value::String(col_text(row, "provider_family")?),
    );
    map.insert(
        "providerSource".to_owned(),
        Value::String(col_text(row, "provider_source")?),
    );
    map.insert(
        "providerEnvironment".to_owned(),
        Value::String(col_text(row, "provider_environment")?),
    );
    map.insert(
        "provenance".to_owned(),
        Value::String(col_text(row, "provenance")?),
    );
    map.insert(
        "contractVersion".to_owned(),
        col_opt_text(row, "contract_version")?.map_or(Value::Null, Value::String),
    );
    map.insert(
        "contractHash".to_owned(),
        col_opt_text(row, "contract_hash")?.map_or(Value::Null, Value::String),
    );
    map.insert(
        "health".to_owned(),
        object(vec![
            (
                "effectiveState",
                Value::String(col_text(row, "health_state")?),
            ),
            (
                "computedState",
                Value::String(col_text(row, "health_computed_state")?),
            ),
            (
                "computedReason",
                col_opt_text(row, "health_computed_reason")?.map_or(Value::Null, Value::String),
            ),
            (
                "computedAt",
                col_opt_date(row, "health_computed_at")?.map_or(Value::Null, Value::String),
            ),
            (
                "overrideState",
                col_opt_text(row, "health_override_state")?.map_or(Value::Null, Value::String),
            ),
            (
                "overrideReason",
                col_opt_text(row, "health_override_reason")?.map_or(Value::Null, Value::String),
            ),
            (
                "overrideSetAt",
                col_opt_date(row, "health_override_set_at")?.map_or(Value::Null, Value::String),
            ),
            (
                "overrideSetBy",
                col_opt_uuid(row, "health_override_set_by")?.map_or(Value::Null, Value::String),
            ),
            (
                "overrideExpiresAt",
                col_opt_date(row, "health_override_expires_at")?.map_or(Value::Null, Value::String),
            ),
            (
                "overrideApprovalId",
                col_opt_uuid(row, "health_override_approval_id")?
                    .map_or(Value::Null, Value::String),
            ),
            (
                "reason",
                col_opt_text(row, "health_reason")?.map_or(Value::Null, Value::String),
            ),
            (
                "changedAt",
                col_opt_date(row, "health_changed_at")?.map_or(Value::Null, Value::String),
            ),
        ]),
    );
    Ok(map)
}

fn version_brief(row: &sqlx::postgres::PgRow) -> Result<Value, ApiError> {
    Ok(object(vec![
        ("id", Value::String(col_uuid(row, "id")?)),
        (
            "versionNumber",
            Value::from(col_i32(row, "version_number")?),
        ),
        ("state", Value::String(col_text(row, "state")?)),
        ("createdAt", Value::String(col_date(row, "created_at")?)),
    ]))
}

async fn versions_for(
    state: &AppState,
    ids: &[Uuid],
) -> Result<BTreeMap<String, Vec<Value>>, ApiError> {
    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if ids.is_empty() {
        return Ok(grouped);
    }
    let rows = sqlx::query(
        "SELECT id, gateway_id, version_number, state::text AS state, created_at
           FROM gateway_versions
          WHERE gateway_id = ANY($1)
          ORDER BY gateway_id, version_number DESC, id DESC",
    )
    .bind(ids)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    for row in rows {
        let gateway_id = col_uuid(&row, "gateway_id")?;
        grouped
            .entry(gateway_id)
            .or_default()
            .push(version_brief(&row)?);
    }
    Ok(grouped)
}

async fn route_health_for(
    state: &AppState,
    ids: &[Uuid],
) -> Result<BTreeMap<String, (i64, i64, i64)>, ApiError> {
    let mut grouped: BTreeMap<String, (i64, i64, i64)> = BTreeMap::new();
    if ids.is_empty() {
        return Ok(grouped);
    }
    let rows = sqlx::query(
        "SELECT gateway_id, health_state::text AS health_state, count(*) AS count
           FROM rail_routes
          WHERE gateway_id = ANY($1)
          GROUP BY gateway_id, health_state",
    )
    .bind(ids)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    for row in rows {
        let gateway_id = col_uuid(&row, "gateway_id")?;
        let state = col_text(&row, "health_state")?;
        let count = col_i64(&row, "count")?;
        let entry = grouped.entry(gateway_id).or_insert((0, 0, 0));
        match state.as_str() {
            "HEALTHY" => entry.0 += count,
            "DEGRADED" => entry.1 += count,
            "OPEN_BREAKER" => entry.2 += count,
            _ => {}
        }
    }
    Ok(grouped)
}

fn provider_credential_state(statuses: &[String]) -> Value {
    if statuses
        .iter()
        .any(|status| matches!(status.as_str(), "FAILING" | "REVOKED" | "EXPIRED"))
    {
        return Value::String("FAILING".to_owned());
    }
    if statuses.iter().any(|status| status == "VERIFIED") {
        return Value::String("VERIFIED".to_owned());
    }
    if !statuses.is_empty() {
        return Value::String("UNTESTED".to_owned());
    }
    Value::Null
}

async fn credential_states_for(
    state: &AppState,
    ids: &[Uuid],
) -> Result<BTreeMap<String, Vec<String>>, ApiError> {
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if ids.is_empty() {
        return Ok(grouped);
    }
    let rows = sqlx::query(
        "SELECT gateway_id, status::text AS status FROM credential_sets WHERE gateway_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    for row in &rows {
        let gateway_id = col_uuid(row, "gateway_id")?;
        let status = col_text(row, "status")?;
        grouped.entry(gateway_id).or_default().push(status);
    }
    Ok(grouped)
}

fn provider_runtime_fields(
    map: &mut Map<String, Value>,
    plane: &str,
    credential_state: Value,
    readiness: &str,
) {
    map.insert("executionPlane".to_owned(), Value::String(plane.to_owned()));
    map.insert("credentialState".to_owned(), credential_state);
    map.insert("readiness".to_owned(), Value::String(readiness.to_owned()));
    if !map.contains_key("provenanceDetail") {
        let detail = map.get("contractVersion").cloned().unwrap_or(Value::Null);
        map.insert("provenanceDetail".to_owned(), detail);
    }
}

get_json!(list, gateway_list);
async fn gateway_list(state: &AppState, request: &HttpRequest) -> Result<Value, ApiError> {
    let built = build_page(request, &gateway_spec(), &gateway_columns())?;
    let sql = built.select_sql(GATEWAY_FROM, GATEWAY_LIST_COLUMNS);
    let rows = built
        .bind_rows(&sql)
        .fetch_all(&state.pools.main)
        .await
        .map_err(common::database_error)?;
    let total: i64 = built
        .bind_count(&built.count_sql("gateways g"))
        .fetch_one(&state.pools.main)
        .await
        .map(|row| row.get::<i64, _>(0))
        .map_err(common::database_error)?;

    let ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();
    let mut versions = versions_for(state, &ids).await?;
    let health = route_health_for(state, &ids).await?;
    let credential_states = credential_states_for(state, &ids).await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let id = col_uuid(row, "id")?;
        let mut map = gateway_scalars(row)?;
        let gateway_versions = versions.remove(&id).unwrap_or_default();
        let active = match col_opt_uuid(row, "active_version_id")? {
            Some(active_id) => object(vec![
                ("id", Value::String(active_id)),
                (
                    "versionNumber",
                    Value::from(col_i32(row, "active_version_number")?),
                ),
                (
                    "state",
                    Value::String(col_text(row, "active_version_state")?),
                ),
            ]),
            None => Value::Null,
        };
        let pending = gateway_versions
            .iter()
            .find(|version| {
                version.get("state").and_then(Value::as_str) == Some("PENDING_APPROVAL")
            })
            .cloned()
            .unwrap_or(Value::Null);
        let credential_set_count = col_i64(row, "credential_set_count")?;
        let route_count = col_i64(row, "route_count")?;
        let statement_source_count = col_i64(row, "statement_source_count")?;
        let (healthy, degraded, open_breaker) = health.get(&id).copied().unwrap_or((0, 0, 0));

        map.insert(
            "versions".to_owned(),
            Value::Array(gateway_versions.clone()),
        );
        map.insert("activeVersion".to_owned(), active.clone());
        map.insert(
            "_count".to_owned(),
            object(vec![
                ("credentialSets", Value::from(credential_set_count)),
                ("railRoutes", Value::from(route_count)),
                ("statementSources", Value::from(statement_source_count)),
            ]),
        );
        map.insert(
            "versionCount".to_owned(),
            Value::from(gateway_versions.len() as i64),
        );
        map.insert("activeVersion".to_owned(), active);
        map.insert("pendingVersion".to_owned(), pending);
        map.insert("routeCount".to_owned(), Value::from(route_count));
        map.insert(
            "credentialSetCount".to_owned(),
            Value::from(credential_set_count),
        );
        map.insert(
            "statementSourceCount".to_owned(),
            Value::from(statement_source_count),
        );
        map.insert(
            "routeHealth".to_owned(),
            object(vec![
                ("healthy", Value::from(healthy)),
                ("degraded", Value::from(degraded)),
                ("openBreaker", Value::from(open_breaker)),
            ]),
        );
        let statuses = credential_states.get(&id).cloned().unwrap_or_default();
        let credential_state = provider_credential_state(&statuses);
        let gateway_status = map
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("DRAFT")
            .to_owned();
        let gateway_health = map
            .get("health")
            .and_then(|health| health.get("effectiveState"))
            .and_then(Value::as_str)
            .unwrap_or("HEALTHY");
        let readiness = if gateway_status == "LIVE"
            && gateway_health != "OPEN_BREAKER"
            && credential_state.as_str() != Some("FAILING")
        {
            "READY"
        } else {
            "NOT_READY"
        };
        provider_runtime_fields(
            &mut map,
            state.config.execution_plane.as_str(),
            credential_state,
            readiness,
        );
        items.push(Value::Object(map));
    }
    Ok(list_body("gateways", items, total, &built))
}

get_json!(summary, gateway_summary);
async fn gateway_summary(state: &AppState, _request: &HttpRequest) -> Result<Value, ApiError> {
    let (status_rows, kind_rows, verification_rows, risk_rows, health_rows, pending_versions) = tokio::try_join!(
        group_counts(state, "SELECT status::text AS key, count(*) AS count FROM gateways GROUP BY status"),
        group_counts(state, "SELECT kind::text AS key, count(*) AS count FROM gateways GROUP BY kind"),
        group_counts(
            state,
            "SELECT verification_state::text AS key, count(*) AS count FROM gateways GROUP BY verification_state"
        ),
        group_counts(
            state,
            "SELECT risk_class::text AS key, count(*) AS count FROM gateways GROUP BY risk_class"
        ),
        group_counts(
            state,
            "SELECT health_state::text AS key, count(*) AS count FROM rail_routes GROUP BY health_state"
        ),
        pending_version_count(state),
    )?;

    let total: i64 = status_rows.values().sum();
    let by_status = number_map(&status_rows);
    let by_kind = number_map(&kind_rows);
    let by_verification = number_map(&verification_rows);
    let by_risk = number_map(&risk_rows);
    let routes = object(vec![
        (
            "healthy",
            Value::from(health_rows.get("HEALTHY").copied().unwrap_or(0)),
        ),
        (
            "degraded",
            Value::from(health_rows.get("DEGRADED").copied().unwrap_or(0)),
        ),
        (
            "openBreaker",
            Value::from(health_rows.get("OPEN_BREAKER").copied().unwrap_or(0)),
        ),
    ]);
    Ok(object(vec![
        ("total", Value::from(total)),
        ("byStatus", by_status),
        ("byKind", by_kind),
        ("byVerification", by_verification),
        ("byRisk", by_risk),
        ("pendingVersions", Value::from(pending_versions)),
        ("routes", routes),
    ]))
}

async fn pending_version_count(state: &AppState) -> Result<i64, ApiError> {
    sqlx::query("SELECT count(*) FROM gateway_versions WHERE state = 'PENDING_APPROVAL'")
        .fetch_one(&state.pools.main)
        .await
        .map(|row| row.get::<i64, _>(0))
        .map_err(common::database_error)
}

async fn group_counts(
    state: &AppState,
    sql: &'static str,
) -> Result<BTreeMap<String, i64>, ApiError> {
    let rows = sqlx::query(sql)
        .fetch_all(&state.pools.main)
        .await
        .map_err(common::database_error)?;
    let mut counts = BTreeMap::new();
    for row in rows {
        counts.insert(col_text(&row, "key")?, col_i64(&row, "count")?);
    }
    Ok(counts)
}

fn number_map(counts: &BTreeMap<String, i64>) -> Value {
    let mut map = Map::new();
    for (key, value) in counts {
        map.insert(key.clone(), Value::from(*value));
    }
    Value::Object(map)
}

get_json!(detail, gateway_detail);
async fn gateway_detail(state: &AppState, request: &HttpRequest) -> Result<Value, ApiError> {
    let id = uuid_param(request, "id", 0)?;
    let row = sqlx::query(
        "SELECT id, created_at, updated_at, code, name, operator, country::text AS country,
                aliases, kind::text AS kind, status::text AS status, active_version_id,
                verification_state::text AS verification_state, risk_class::text AS risk_class,
                metadata, provider_family, provider_source::text AS provider_source,
                provider_environment::text AS provider_environment, provenance,
                contract_version, contract_hash,
                health_state::text AS health_state,
                health_computed_state::text AS health_computed_state,
                health_computed_reason, health_computed_at,
                health_override_state::text AS health_override_state,
                health_override_reason, health_override_set_at, health_override_set_by,
                health_override_expires_at, health_override_approval_id,
                health_reason, health_changed_at
           FROM gateways
          WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(common::database_error)?
    .ok_or_else(|| not_found("GATEWAY_NOT_FOUND", "The gateway does not exist"))?;

    // The snapshot ciphertext and the credential ciphertext are secrets; the explicit select
    // keeps them out of this response (admin.ts:13227).
    let versions = sqlx::query(
        "SELECT id, created_at, updated_at, gateway_id, version_number, content_hash,
                state::text AS state, created_by, approval_request_id, change_note,
                rollback_version_id
           FROM gateway_versions
          WHERE gateway_id = $1
          ORDER BY version_number ASC, id ASC",
    )
    .bind(id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    let credential_rows = sqlx::query(
        "SELECT c.id, c.env::text AS env, c.owner_type::text AS owner_type,
                c.owner_merchant_id, c.external_merchant_id, c.settlement_target::text AS settlement_target,
                c.status::text AS status, c.last_verified_at, c.expires_at, g.code AS gateway_code,
                g.provider_source::text AS provider_source,
                g.provider_environment::text AS provider_environment,
                g.contract_version
           FROM credential_sets c
           JOIN gateways g ON g.id = c.gateway_id
          WHERE c.gateway_id = $1
          ORDER BY c.created_at ASC, c.id ASC",
    )
    .bind(id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;

    let mut version_items = Vec::with_capacity(versions.len());
    for version in &versions {
        version_items.push(object(vec![
            ("id", Value::String(col_uuid(version, "id")?)),
            ("createdAt", Value::String(col_date(version, "created_at")?)),
            ("updatedAt", Value::String(col_date(version, "updated_at")?)),
            ("gatewayId", Value::String(col_uuid(version, "gateway_id")?)),
            (
                "versionNumber",
                Value::from(col_i32(version, "version_number")?),
            ),
            (
                "contentHash",
                Value::String(col_text(version, "content_hash")?),
            ),
            ("state", Value::String(col_text(version, "state")?)),
            (
                "createdById",
                Value::String(col_uuid(version, "created_by")?),
            ),
            (
                "approvalRequestId",
                col_opt_uuid(version, "approval_request_id")?.map_or(Value::Null, Value::String),
            ),
            (
                "changeNote",
                col_opt_text(version, "change_note")?.map_or(Value::Null, Value::String),
            ),
            (
                "rollbackVersionId",
                col_opt_uuid(version, "rollback_version_id")?.map_or(Value::Null, Value::String),
            ),
        ]));
    }

    let mut credential_items = Vec::with_capacity(credential_rows.len());
    for credential in &credential_rows {
        let mut view = super::credentials::credential_set_view(
            credential,
            Some(&col_text(credential, "gateway_code")?),
        )?;
        if let Some(map) = view.as_object_mut() {
            map.insert(
                "executionPlane".to_owned(),
                Value::String(state.config.execution_plane.as_str().to_owned()),
            );
        }
        credential_items.push(view);
    }

    let status_events_rows = sqlx::query(
        "SELECT e.id, e.created_at, e.from_status::text AS from_status, e.to_status::text AS to_status,
                e.action, e.reason_code, e.reason, e.actor_user_id, u.email AS actor_email,
                e.approval_request_id
           FROM gateway_status_events e
           LEFT JOIN users u ON u.id = e.actor_user_id
          WHERE e.gateway_id = $1
          ORDER BY e.created_at DESC, e.id DESC
          LIMIT 20",
    )
    .bind(id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    let mut status_events = Vec::with_capacity(status_events_rows.len());
    for event in &status_events_rows {
        status_events.push(object(vec![
            ("id", Value::String(col_uuid(event, "id")?)),
            ("createdAt", Value::String(col_date(event, "created_at")?)),
            (
                "fromStatus",
                col_opt_text(event, "from_status")?.map_or(Value::Null, Value::String),
            ),
            ("toStatus", Value::String(col_text(event, "to_status")?)),
            ("action", Value::String(col_text(event, "action")?)),
            (
                "reasonCode",
                col_opt_text(event, "reason_code")?.map_or(Value::Null, Value::String),
            ),
            (
                "reason",
                col_opt_text(event, "reason")?.map_or(Value::Null, Value::String),
            ),
            (
                "actorUserId",
                col_opt_uuid(event, "actor_user_id")?.map_or(Value::Null, Value::String),
            ),
            (
                "actorEmail",
                col_opt_text(event, "actor_email")?.map_or(Value::Null, Value::String),
            ),
            (
                "approvalRequestId",
                col_opt_uuid(event, "approval_request_id")?.map_or(Value::Null, Value::String),
            ),
        ]));
    }
    let health_events_rows = sqlx::query(
        "SELECT id, created_at, from_state::text AS from_state, to_state::text AS to_state,
                source::text AS source, reason, evidence_json, actor_user_id, approval_request_id
           FROM gateway_health_events
          WHERE gateway_id = $1
          ORDER BY created_at DESC, id DESC
          LIMIT 20",
    )
    .bind(id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    let mut health_events = Vec::with_capacity(health_events_rows.len());
    for event in &health_events_rows {
        health_events.push(object(vec![
            ("id", Value::String(col_uuid(event, "id")?)),
            ("createdAt", Value::String(col_date(event, "created_at")?)),
            (
                "fromState",
                col_opt_text(event, "from_state")?.map_or(Value::Null, Value::String),
            ),
            ("toState", Value::String(col_text(event, "to_state")?)),
            ("source", Value::String(col_text(event, "source")?)),
            (
                "reason",
                col_opt_text(event, "reason")?.map_or(Value::Null, Value::String),
            ),
            (
                "evidenceJson",
                col_opt_json(event, "evidence_json")?.unwrap_or(Value::Null),
            ),
            (
                "actorUserId",
                col_opt_uuid(event, "actor_user_id")?.map_or(Value::Null, Value::String),
            ),
            (
                "approvalRequestId",
                col_opt_uuid(event, "approval_request_id")?.map_or(Value::Null, Value::String),
            ),
        ]));
    }
    let counts = sqlx::query(
        "SELECT
           (SELECT count(*)::bigint FROM rail_routes WHERE gateway_id = $1) AS routes,
           (SELECT count(DISTINCT rail_id)::bigint FROM rail_routes WHERE gateway_id = $1) AS rails,
           (SELECT count(*)::bigint FROM credential_sets WHERE gateway_id = $1) AS credentials,
           (SELECT count(*)::bigint FROM statement_sources WHERE gateway_id = $1) AS sources,
           (SELECT count(*)::bigint FROM gateway_inquiry_schedules s
              JOIN payment_attempts a ON a.id = s.attempt_id
              JOIN rail_routes rr ON rr.id = a.route_id
             WHERE rr.gateway_id = $1) AS inquiries",
    )
    .bind(id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    let mut gateway = gateway_scalars(&row)?;
    let statuses: Vec<String> = credential_rows
        .iter()
        .filter_map(|credential| credential.try_get::<String, _>("status").ok())
        .collect();
    let credential_state = provider_credential_state(&statuses);
    let gateway_status = gateway
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("DRAFT")
        .to_owned();
    let readiness = if gateway_status == "LIVE" && credential_state.as_str() != Some("FAILING") {
        "READY"
    } else {
        "NOT_READY"
    };
    provider_runtime_fields(
        &mut gateway,
        state.config.execution_plane.as_str(),
        credential_state,
        readiness,
    );
    gateway.insert("versions".to_owned(), Value::Array(version_items));
    gateway.insert("credentialSets".to_owned(), Value::Array(credential_items));
    gateway.insert("statusEvents".to_owned(), Value::Array(status_events));
    gateway.insert("healthEvents".to_owned(), Value::Array(health_events));
    gateway.insert(
        "counts".to_owned(),
        object(vec![
            ("routes", Value::from(col_i64(&counts, "routes")?)),
            ("rails", Value::from(col_i64(&counts, "rails")?)),
            (
                "credentialSets",
                Value::from(col_i64(&counts, "credentials")?),
            ),
            (
                "statementSources",
                Value::from(col_i64(&counts, "sources")?),
            ),
            ("inquiries", Value::from(col_i64(&counts, "inquiries")?)),
        ]),
    );
    Ok(object(vec![("gateway", Value::Object(gateway))]))
}

get_json!(versions, gateway_versions);
async fn gateway_versions(state: &AppState, request: &HttpRequest) -> Result<Value, ApiError> {
    let id = uuid_param(request, "id", 1)?;
    // The TS route does not verify that the gateway exists; an unknown id answers an empty list.
    let rows = sqlx::query(
        "SELECT id, created_at, updated_at, gateway_id, version_number, snapshot_ciphertext,
                content_hash, state::text AS state, created_by, approval_request_id, change_note,
                rollback_version_id
           FROM gateway_versions
          WHERE gateway_id = $1
          ORDER BY version_number DESC, id DESC",
    )
    .bind(id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    let mut versions = Vec::with_capacity(rows.len());
    for row in &rows {
        versions.push(object(vec![
            ("id", Value::String(col_uuid(row, "id")?)),
            ("createdAt", Value::String(col_date(row, "created_at")?)),
            ("updatedAt", Value::String(col_date(row, "updated_at")?)),
            ("gatewayId", Value::String(col_uuid(row, "gateway_id")?)),
            (
                "versionNumber",
                Value::from(col_i32(row, "version_number")?),
            ),
            (
                "snapshotCiphertext",
                Value::String(col_text(row, "snapshot_ciphertext")?),
            ),
            ("contentHash", Value::String(col_text(row, "content_hash")?)),
            ("state", Value::String(col_text(row, "state")?)),
            ("createdById", Value::String(col_uuid(row, "created_by")?)),
            (
                "approvalRequestId",
                col_opt_uuid(row, "approval_request_id")?.map_or(Value::Null, Value::String),
            ),
            (
                "changeNote",
                col_opt_text(row, "change_note")?.map_or(Value::Null, Value::String),
            ),
            (
                "rollbackVersionId",
                col_opt_uuid(row, "rollback_version_id")?.map_or(Value::Null, Value::String),
            ),
        ]));
    }
    Ok(object(vec![("versions", Value::Array(versions))]))
}

get_json!(wire_logs, gateway_wire_logs);
async fn gateway_wire_logs(state: &AppState, request: &HttpRequest) -> Result<Value, ApiError> {
    let id = uuid_param(request, "id", 1)?;
    let q = super::super::admin_commerce::common::parse_query(request.query_string());
    let limit = q
        .get("limit")
        .and_then(Value::as_str)
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(50)
        .clamp(1, 200);
    let cursor_ts = q
        .get("cursor")
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
    let rows = sqlx::query(
        "SELECT id, attempt_id, gateway_id, route_id, phase, method, url,
                provider_source::text AS provider_source,
                provider_environment::text AS provider_environment,
                request_headers_json, request_body_redacted, response_status,
                response_headers_json, response_body_redacted, latency_ms, error_code,
                created_at
           FROM gateway_wire_logs
          WHERE gateway_id = $1
            AND ($2::timestamptz IS NULL OR created_at < $2)
          ORDER BY created_at DESC
          LIMIT $3",
    )
    .bind(id)
    .bind(cursor_ts)
    .bind(limit)
    .fetch_all(&state.pools.main)
    .await
    .map_err(common::database_error)?;
    let next_cursor = (rows.len() as i64 == limit)
        .then(|| {
            rows.last().map(|r| {
                r.get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .to_rfc3339()
            })
        })
        .flatten();
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let created: chrono::DateTime<chrono::Utc> = row.get("created_at");
        items.push(object(vec![
            ("id", Value::String(col_uuid(row, "id")?)),
            (
                "attemptId",
                col_opt_uuid(row, "attempt_id")?.map_or(Value::Null, Value::String),
            ),
            (
                "gatewayId",
                col_opt_uuid(row, "gateway_id")?.map_or(Value::Null, Value::String),
            ),
            (
                "routeId",
                col_opt_uuid(row, "route_id")?.map_or(Value::Null, Value::String),
            ),
            ("phase", Value::String(col_text(row, "phase")?)),
            ("method", Value::String(col_text(row, "method")?)),
            ("url", Value::String(col_text(row, "url")?)),
            (
                "providerSource",
                col_opt_text(row, "provider_source")?.map_or(Value::Null, Value::String),
            ),
            (
                "providerEnvironment",
                col_opt_text(row, "provider_environment")?.map_or(Value::Null, Value::String),
            ),
            (
                "requestHeadersJson",
                row.get::<Value, _>("request_headers_json"),
            ),
            (
                "requestBodyRedacted",
                col_opt_text(row, "request_body_redacted")?.map_or(Value::Null, Value::String),
            ),
            (
                "responseStatus",
                row.get::<Option<i32>, _>("response_status")
                    .map_or(Value::Null, Value::from),
            ),
            (
                "responseHeadersJson",
                row.try_get::<Option<Value>, _>("response_headers_json")
                    .map_err(|_| ApiError::server_error())?
                    .unwrap_or(Value::Null),
            ),
            (
                "responseBodyRedacted",
                col_opt_text(row, "response_body_redacted")?.map_or(Value::Null, Value::String),
            ),
            (
                "latencyMs",
                row.get::<Option<i32>, _>("latency_ms")
                    .map_or(Value::Null, Value::from),
            ),
            (
                "errorCode",
                col_opt_text(row, "error_code")?.map_or(Value::Null, Value::String),
            ),
            ("createdAt", Value::String(created.to_rfc3339())),
        ]));
    }
    Ok(object(vec![
        ("items", Value::Array(items)),
        ("nextCursor", next_cursor.map_or(Value::Null, Value::String)),
    ]))
}
