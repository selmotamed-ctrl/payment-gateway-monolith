//! Evolution Phase Admin routes (`E-F01`..`E-F05`, `E-F18`, `E-F19`):
//!
//! - `GET  /internal/admin/config/v1/definitions`
//! - `GET  /internal/admin/config/v1/values`
//! - `PUT  /internal/admin/config/v1/values`
//! - `GET  /internal/admin/config/v1/history`
//! - `POST /internal/admin/config/v1/rollback`
//! - `GET  /internal/admin/workers/v1`
//! - `PUT  /internal/admin/workers/v1/:name`
//! - `GET  /internal/admin/operations/metrics`
//! - `GET  /internal/admin/feature-flags`
//! - `PUT  /internal/admin/feature-flags/:key`
//! - `GET  /internal/admin/policies/v1`
//! - `POST /internal/admin/policies/v1/calendar`
//! - `PUT  /internal/admin/policies/v1/retry/:name`
//! - `GET  /internal/admin/sandbox/sync`
//! - `POST /internal/admin/sandbox/sync`

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, Utc};
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_config::{
    evaluate_flag, plan_sandbox_sync, ConfigRegistry, ConfigScope, FeatureFlag, FlagRules,
    ScopedSettingValue, WorkerControl, MONEY_CRITICAL_WORKERS, SANDBOX_SYNC_FORBIDDEN_TABLES,
    SANDBOX_SYNC_SAFE_TABLES,
};
use pg_domain_auth::Principal;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_workers::{CertExpiryWarning, OpsMetricsSummary, ReplicaLagStatus, WorkerState};
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::common::{database_error, json_body, json_ok, Query};
use super::write_support::{checklist_from_body, create_approval_on, write_audit_on, AuditActor};
use super::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::http::error_response;
use crate::state::AppState;

/// The default `worker_controls` row of every production worker, keyed by the **runtime**
/// `Worker::name()`.
///
/// The runtime matches `worker_controls.name` against `Worker::name()`/`leader_key()`; the first
/// Evolution seed used friendly slugs (`outbox-relay`) that never matched, so every hot-reload edit
/// was inert. These names are the real ones; [`LEGACY_WORKER_CONTROL_NAMES`] migrates the old rows.
const WORKER_DEFAULTS: &[(&str, i32, i32, i32)] = &[
    ("OutboxRelayWorker", 500, 100, 2),
    ("AuditShipperWorker", 500, 100, 1),
    ("ExpirySweeper", 5_000, 50, 1),
    ("Poll", 5_000, 50, 4),
    ("InboundInbox", 2_000, 50, 1),
    ("LedgerInvariant", 60_000, 32, 1),
    ("LedgerCheckpoint", 30_000, 50, 1),
    ("LedgerShardScaler", 30_000, 64, 1),
    ("JoinRequestExpiryWorker", 5_000, 50, 1),
    ("RetentionWorker", 3_600_000, 500, 1),
    ("JournalPartitionWorker", 21_600_000, 100, 1),
    ("ExpiryHousekeepingWorker", 900_000, 200, 1),
    ("StatementScheduleWorker", 300_000, 50, 1),
    ("ConsistencyAuditWorker", 3_600_000, 50, 1),
    ("ObjectStorageMaintenance", 60_000, 25, 1),
    ("GatewayHealth", 60_000, 100, 1),
    ("PlatformMonitor", 60_000, 100, 1),
    ("PeriodicScreeningWorker", 5_000, 200, 1),
    ("KybExpiryWorker", 21_600_000, 200, 1),
    ("KybScanWorker", 60_000, 20, 1),
    ("RegulatoryReportWorker", 3_600_000, 100, 1),
    ("AuditChainAnchorWorker", 86_400_000, 100, 1),
    ("CommissionNettingWorker", 60_000, 100, 1),
    ("AmlMonitoringWorker", 86_400_000, 200, 1),
    ("OutboxNotificationWorker", 5_000, 100, 1),
    ("BackgroundJobWorker", 2_000, 10, 1),
    ("ExpiryNoticeWorker", 3_600_000, 100, 1),
    ("DeadlineWorker", 300_000, 100, 1),
    ("MerchantWebhookWorker", 2_000, 50, 8),
];

/// The pre-rename `worker_controls` slugs and the runtime worker each one means.
///
/// A row is copied to the runtime name (keeping `enabled`, `interval_ms`, `batch_size`,
/// `concurrency`, `dry_run`, `paused_until` and `version`) and the slug row is removed, so an edit
/// an operator made before the rename survives and the runtime starts honouring it.
const LEGACY_WORKER_CONTROL_NAMES: &[(&str, &str)] = &[
    ("outbox-relay", "OutboxRelayWorker"),
    ("ledger-checkpoint", "LedgerCheckpoint"),
    ("ledger-invariants", "LedgerInvariant"),
    ("expiry-sweeper", "ExpirySweeper"),
    ("poll-worker", "Poll"),
    ("merchant-webhook", "MerchantWebhookWorker"),
    ("reconciliation-worker", "BackgroundJobWorker"),
    ("notification-worker", "OutboxNotificationWorker"),
    ("retention-worker", "RetentionWorker"),
];

/// The runtime name a control name means (legacy slug or runtime name).
fn canonical_worker_name(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if let Some((_, worker)) = LEGACY_WORKER_CONTROL_NAMES
        .iter()
        .find(|(slug, _)| slug.eq_ignore_ascii_case(name))
    {
        return Some(*worker);
    }
    WORKER_DEFAULTS
        .iter()
        .find(|(worker, _, _, _)| worker.eq_ignore_ascii_case(name))
        .map(|(worker, _, _, _)| *worker)
}

/// The runtime evaluation of one flag: the same `evaluate_flag` the admin list uses, over the
/// stored rules (`F2.3`).
///
/// A missing table (a database older than the Evolution migration) evaluates to `false`; any other
/// database error is returned so a broken deployment is visible.
pub async fn feature_flag_enabled(
    pool: &PgPool,
    key: &str,
    plane: &str,
    merchant_id: Option<&str>,
) -> Result<bool, ApiError> {
    let row = sqlx::query(
        "SELECT description, enabled, rules_json, version FROM feature_flags WHERE key = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await;
    let row = match row {
        Ok(row) => row,
        Err(error) if sqlstate_of(&error).as_deref() == Some("42P01") => return Ok(false),
        Err(error) => return Err(database_error(error)),
    };
    let Some(row) = row else {
        return Ok(false);
    };
    let rules: FlagRules =
        serde_json::from_value(row.get::<Value, _>("rules_json")).unwrap_or_default();
    let flag = FeatureFlag {
        key: key.to_owned(),
        description: row.get("description"),
        enabled: row.get("enabled"),
        rules,
        version: row.get("version"),
    };
    Ok(evaluate_flag(&flag, plane, merchant_id, Utc::now()).enabled)
}

/// The `Err` arm of [`feature_flag_enabled`] for a table that does not exist.
fn sqlstate_of(error: &sqlx::Error) -> Option<String> {
    match error {
        sqlx::Error::Database(database) => database.code().map(|code| code.into_owned()),
        _ => None,
    }
}

/// A pending approval of one subject, if any, so a repeated `proposeApproval` does not queue a
/// second identical request.
async fn pending_approval_id(
    pool: &PgPool,
    subject_type: &str,
    subject_id: &str,
) -> Result<Option<Uuid>, ApiError> {
    sqlx::query_scalar(
        "SELECT id FROM approval_requests
          WHERE subject_type = $1 AND subject_id = $2
            AND state = 'PENDING_REVIEW'::\"ApprovalState\"
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(subject_type)
    .bind(subject_id)
    .fetch_optional(pool)
    .await
    .map_err(database_error)
}

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        get(
            "/internal/admin/config/v1/definitions",
            &["settings:read", "system:read", "ops:read"],
            get_config_definitions,
        ),
        get(
            "/internal/admin/config/v1/values",
            &["settings:read", "system:read", "ops:read"],
            get_config_values,
        ),
        write_put(
            "/internal/admin/config/v1/values",
            &["settings:write"],
            put_config_value,
        ),
        get(
            "/internal/admin/config/v1/history",
            &["settings:read", "system:read", "ops:read"],
            get_config_history,
        ),
        write_post(
            "/internal/admin/config/v1/rollback",
            &["settings:write"],
            post_config_rollback,
        ),
        get(
            "/internal/admin/workers/v1",
            &["settings:read", "system:read", "ops:read", "security:read"],
            get_workers_v1,
        ),
        write_put(
            "/internal/admin/workers/v1/:name",
            &["settings:write", "system:write"],
            put_worker_v1,
        ),
        get(
            "/internal/admin/operations/metrics",
            &["settings:read", "system:read", "ops:read", "security:read"],
            get_operations_metrics,
        ),
        get(
            "/internal/admin/feature-flags",
            &["settings:read", "system:read", "ops:read"],
            get_feature_flags,
        ),
        write_put(
            "/internal/admin/feature-flags/:key",
            &["settings:write"],
            put_feature_flag,
        ),
        get(
            "/internal/admin/policies/v1",
            &["settings:read", "system:read", "ops:read"],
            get_policies_v1,
        ),
        write_post(
            "/internal/admin/policies/v1/calendar",
            &["settings:write"],
            post_calendar_override,
        ),
        write_put(
            "/internal/admin/policies/v1/retry/:name",
            &["settings:write"],
            put_retry_policy,
        ),
        get(
            "/internal/admin/sandbox/sync",
            &["settings:read", "system:read", "sandbox:read"],
            get_sandbox_sync,
        ),
        write_post(
            "/internal/admin/sandbox/sync",
            &["settings:write", "system:write", "sandbox:write"],
            post_sandbox_sync,
        ),
    ]
}

fn get(
    path: &'static str,
    authorities: &'static [&'static str],
    handler: super::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(
            "GET",
            path,
            Channel::Admin,
            Authn::Session,
            "evolution:admin",
        )
        .authorities(authorities)
        .body(BodyRule::None),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

fn write_put(
    path: &'static str,
    authorities: &'static [&'static str],
    handler: super::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(
            "PUT",
            path,
            Channel::Admin,
            Authn::Session,
            "evolution:admin",
        )
        .authorities(authorities)
        .body(BodyRule::Json {
            limit: MAX_JSON_BODY_BYTES_DEFAULT,
        }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

fn write_post(
    path: &'static str,
    authorities: &'static [&'static str],
    handler: super::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(
            "POST",
            path,
            Channel::Admin,
            Authn::Session,
            "evolution:admin",
        )
        .authorities(authorities)
        .body(BodyRule::Json {
            limit: MAX_JSON_BODY_BYTES_DEFAULT,
        }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

fn path_segment(template: &str, path: &str, name: &str) -> Option<String> {
    let mut t_iter = template.split('/');
    let mut p_iter = path.split('/');
    loop {
        match (t_iter.next(), p_iter.next()) {
            (Some(t), Some(p)) => {
                if let Some(key) = t.strip_prefix(':') {
                    if key == name {
                        return Some(p.to_owned());
                    }
                }
            }
            _ => return None,
        }
    }
}

fn require_staff_authorities<'a>(
    principal: Option<&'a Principal>,
    authorities: &[&str],
) -> Result<&'a Principal, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    principal.require_staff().map_err(crate::auth::api_error)?;
    principal
        .require_authorities(authorities)
        .map_err(crate::auth::api_error)?;
    Ok(principal)
}

async fn run_json<'a, F>(
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    authorities: &[&str],
    fut: F,
) -> HttpResponse
where
    F: std::future::Future<Output = Result<Value, ApiError>>,
{
    if let Err(error) = require_staff_authorities(principal, authorities) {
        return error_response(request, error);
    }
    match fut.await {
        Ok(value) => json_ok(&value),
        Err(error) => error_response(request, error),
    }
}

const FLAG_DEFAULTS: &[(&str, &str, bool)] = &[
    (
        "async_inbound_v2",
        "Queue inbound callbacks asynchronously with HTTP 202 acknowledgment",
        false,
    ),
    (
        "sse_ring_buffer_v2",
        "Enable 15-minute Last-Event-ID ring buffer replay on checkout SSE",
        true,
    ),
    (
        "api_tokens_v2_default",
        "Allow v2 HMAC API tokens with public_id lookup and event:read scope",
        true,
    ),
    (
        "arabic_fts_search",
        "Enable Arabic diacritic & alef normalization in global search",
        true,
    ),
];

/// Idempotently seed built-in `config_definitions`, `worker_controls`, and default Evolution
/// `feature_flags`, `retry_policies`, and `sla_policies` on demand.
async fn ensure_evolution_seeded(pool: &PgPool) -> Result<(), ApiError> {
    let registry = ConfigRegistry::builtin();
    // One statement for every registry definition (one upsert per definition before). The rows
    // are JSON, so a single `jsonb_to_recordset` binds them all and the conflict clause is
    // unchanged.
    let definitions: Vec<Value> = registry
        .definitions()
        .into_iter()
        .map(|def| {
            let scopes: Vec<String> = def.scopes.iter().map(|s| s.as_str().to_owned()).collect();
            let sensitivity = match def.sensitivity {
                pg_config::ConfigSensitivity::Public => "public",
                pg_config::ConfigSensitivity::Internal => "internal",
                pg_config::ConfigSensitivity::Secret => "secret",
            };
            let reload_mode = match def.reload_mode {
                pg_config::ConfigReloadMode::Live => "live",
                pg_config::ConfigReloadMode::Restart => "restart",
            };
            json!({
                "key": def.key.as_str(),
                "schema_json": def.schema_json,
                "scopes": scopes,
                "default_json": def.default_json,
                "sensitivity": sensitivity,
                "requires_approval": def.requires_approval.as_deref(),
                "reload_mode": reload_mode,
                "owner_team": def.owner_team.as_str(),
                "labels_json": { "en": def.label_en, "ar": def.label_ar },
                "definition_version": def.definition_version,
            })
        })
        .collect();
    if !definitions.is_empty() {
        sqlx::query(
            "INSERT INTO config_definitions (
                key, schema_json, scopes, default_json, sensitivity, requires_approval,
                reload_mode, owner_team, labels_json, definition_version
             )
             SELECT key, COALESCE(schema_json, 'null'::jsonb), scopes,
                    COALESCE(default_json, 'null'::jsonb), sensitivity, requires_approval,
                    reload_mode, owner_team, labels_json, definition_version
               FROM jsonb_to_recordset($1::jsonb) AS x(
                    key text, schema_json jsonb, scopes text[], default_json jsonb,
                    sensitivity text, requires_approval text, reload_mode text, owner_team text,
                    labels_json jsonb, definition_version integer)
              ORDER BY key
             ON CONFLICT (key) DO UPDATE SET
                schema_json = EXCLUDED.schema_json,
                scopes = EXCLUDED.scopes,
                default_json = EXCLUDED.default_json,
                sensitivity = EXCLUDED.sensitivity,
                requires_approval = EXCLUDED.requires_approval,
                reload_mode = EXCLUDED.reload_mode,
                owner_team = EXCLUDED.owner_team,
                labels_json = EXCLUDED.labels_json",
        )
        .bind(Value::Array(definitions))
        .execute(pool)
        .await
        .map_err(database_error)?;
    }

    // Migrate the pre-rename slug rows to the runtime names FIRST, so the defaults below do not
    // win over an operator's settings. The row is copied (keeping enabled/interval/batch/
    // concurrency/dry_run/paused_until/version) and the slug row is removed, so the runtime starts
    // honouring an edit made before the rename.
    for (slug, worker) in LEGACY_WORKER_CONTROL_NAMES {
        sqlx::query(
            "INSERT INTO worker_controls
                 (name, enabled, interval_ms, batch_size, concurrency, dry_run, paused_until,
                  version, updated_by, updated_at)
             SELECT $2, enabled, interval_ms, batch_size, concurrency, dry_run, paused_until,
                    version, updated_by, updated_at
               FROM worker_controls WHERE name = $1
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(*slug)
        .bind(*worker)
        .execute(pool)
        .await
        .map_err(database_error)?;
        sqlx::query("DELETE FROM worker_controls WHERE name = $1")
            .bind(*slug)
            .execute(pool)
            .await
            .map_err(database_error)?;
    }

    // One statement for the default worker rows (one upsert per worker before).
    if !WORKER_DEFAULTS.is_empty() {
        let workers: Vec<Value> = WORKER_DEFAULTS
            .iter()
            .map(|(name, interval_ms, batch_size, concurrency)| {
                json!({
                    "name": name,
                    "interval_ms": interval_ms,
                    "batch_size": batch_size,
                    "concurrency": concurrency,
                })
            })
            .collect();
        sqlx::query(
            "INSERT INTO worker_controls
                 (name, enabled, interval_ms, batch_size, concurrency, dry_run, version)
             SELECT name, true, interval_ms, batch_size, concurrency, false, 1
               FROM jsonb_to_recordset($1::jsonb) AS x(
                    name text, interval_ms integer, batch_size integer, concurrency integer)
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(Value::Array(workers))
        .execute(pool)
        .await
        .map_err(database_error)?;
    }

    // One statement for the default feature flags (one upsert per flag before).
    let defaults: Vec<Value> = FLAG_DEFAULTS
        .iter()
        .map(|(key, desc, enabled)| json!({ "key": key, "description": desc, "enabled": enabled }))
        .collect();
    if !defaults.is_empty() {
        sqlx::query(
            "INSERT INTO feature_flags (key, description, enabled, rules_json, version)
             SELECT key, description, enabled, '{}'::jsonb, 1
               FROM jsonb_to_recordset($1::jsonb) AS x(
                    key text, description text, enabled boolean)
             ON CONFLICT (key) DO NOTHING",
        )
        .bind(Value::Array(defaults))
        .execute(pool)
        .await
        .map_err(database_error)?;
    }

    sqlx::query(
        "INSERT INTO retry_policies (name, delays_ms, jitter_pct, max_attempts, version)
         VALUES
            ('merchant-webhook', ARRAY[5000, 30000, 120000, 600000, 3600000], 10, 5, 1),
            ('gateway-inquiry', ARRAY[15000, 60000, 300000, 900000], 10, 4, 1),
            ('outbox-relay', ARRAY[1000, 5000, 15000, 60000], 5, 4, 1)
         ON CONFLICT (name) DO NOTHING",
    )
    .execute(pool)
    .await
    .map_err(database_error)?;

    sqlx::query(
        "INSERT INTO sla_policies (domain, severity_or_priority, hours, business_hours)
         VALUES
            ('INCIDENT', 'CRITICAL', 4, false),
            ('INCIDENT', 'HIGH', 12, true),
            ('OPERATOR_CASE', 'HIGH', 8, true),
            ('OPERATOR_CASE', 'MEDIUM', 24, true),
            ('DISPUTE', 'URGENT', 24, true)
         ON CONFLICT (domain, severity_or_priority) DO NOTHING",
    )
    .execute(pool)
    .await
    .map_err(database_error)?;

    Ok(())
}

fn parse_scope(raw: &str) -> Result<ConfigScope, ApiError> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "APPLICATION" => Ok(ConfigScope::Application),
        "MERCHANT" => Ok(ConfigScope::Merchant),
        "RAIL" => Ok(ConfigScope::Rail),
        "GATEWAY" => Ok(ConfigScope::Gateway),
        "JURISDICTION" => Ok(ConfigScope::Jurisdiction),
        "PLATFORM" => Ok(ConfigScope::Platform),
        other => Err(ApiError::new(
            400,
            "CONFIG_SCOPE_INVALID",
            format!("Unsupported config scope '{other}'"),
        )),
    }
}

fn validate_config_against_schema(schema: &Value, candidate: &Value) -> Result<(), ApiError> {
    let Some(obj) = schema.as_object() else {
        return Ok(());
    };
    if let Some(required) = obj.get("required").and_then(Value::as_array) {
        let Some(val_map) = candidate.as_object() else {
            return Err(ApiError::new(
                400,
                "CONFIG_SCHEMA_VALIDATION_FAILED",
                "Config value must be a JSON object matching the schema",
            ));
        };
        for req in required {
            if let Some(field) = req.as_str() {
                if !val_map.contains_key(field) {
                    return Err(ApiError::new(
                        400,
                        "CONFIG_SCHEMA_VALIDATION_FAILED",
                        format!("Missing required property '{field}'"),
                    ));
                }
            }
        }
    }
    if let (Some(props), Some(val_map)) = (
        obj.get("properties").and_then(Value::as_object),
        candidate.as_object(),
    ) {
        for (k, prop_schema) in props {
            if let Some(val) = val_map.get(k) {
                if let Some(expected_type) = prop_schema.get("type").and_then(Value::as_str) {
                    let valid = match expected_type {
                        "string" => val.is_string(),
                        "boolean" => val.is_boolean(),
                        "integer" => val.as_i64().is_some() || val.as_u64().is_some(),
                        "number" => val.is_number(),
                        "array" => val.is_array(),
                        "object" => val.is_object(),
                        _ => true,
                    };
                    if !valid {
                        return Err(ApiError::new(
                            400,
                            "CONFIG_SCHEMA_VALIDATION_FAILED",
                            format!("Property '{k}' must have type {expected_type}"),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// E-F01 Configuration Registry v1
// -----------------------------------------------------------------------------

fn get_config_definitions<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "ops:read"],
        async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let rows = sqlx::query(
                "SELECT key, schema_json, scopes, default_json, sensitivity, requires_approval,
                        reload_mode, owner_team, labels_json, definition_version, updated_at
                   FROM config_definitions
                  ORDER BY key ASC",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let definitions: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "key": r.get::<String, _>("key"),
                        "schemaJson": r.get::<Value, _>("schema_json"),
                        "scopes": r.get::<Vec<String>, _>("scopes"),
                        "defaultJson": r.get::<Value, _>("default_json"),
                        "sensitivity": r.get::<String, _>("sensitivity"),
                        "requiresApproval": r.get::<Option<String>, _>("requires_approval"),
                        "reloadMode": r.get::<String, _>("reload_mode"),
                        "ownerTeam": r.get::<String, _>("owner_team"),
                        "labelsJson": r.get::<Value, _>("labels_json"),
                        "definitionVersion": r.get::<i32, _>("definition_version"),
                        "updatedAt": r.get::<DateTime<Utc>, _>("updated_at"),
                    })
                })
                .collect();

            Ok(json!({ "definitions": definitions }))
        },
    ))
}

fn get_config_values<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "ops:read"],
        async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let q = Query::parse(request.query_string());
            let key_filter = q.get("key").map(str::to_owned);
            let scope_type_filter = q.get("scopeType").map(|s| s.to_ascii_uppercase());
            let scope_id_filter = q.get("scopeId").unwrap_or("").to_owned();

            let rows = sqlx::query(
                "SELECT id, key, scope_type, scope_id, version, value_json, effective_from,
                        effective_to, updated_at
                   FROM platform_settings
                  WHERE ($1::text IS NULL OR key = $1)
                  ORDER BY key ASC, version DESC",
            )
            .bind(key_filter.as_deref())
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let mut values = Vec::with_capacity(rows.len());
            let mut candidates = Vec::with_capacity(rows.len());
            for row in &rows {
                let key: String = row.get("key");
                let scope_type: String = row.get("scope_type");
                let scope_id: String = row.get("scope_id");
                let version: i32 = row.get("version");
                let value_json: Value = row.get("value_json");
                let eff_from: chrono::NaiveDateTime = row.get("effective_from");
                let eff_to: Option<DateTime<Utc>> = row.get("effective_to");
                let scope = parse_scope(&scope_type).unwrap_or(ConfigScope::Platform);
                candidates.push(ScopedSettingValue {
                    key: key.clone(),
                    scope_type: scope,
                    scope_id: scope_id.clone(),
                    version,
                    value_json: value_json.clone(),
                    effective_from: Some(eff_from.and_utc()),
                    effective_to: eff_to,
                });
                values.push(json!({
                    "id": row.get::<Uuid, _>("id").to_string(),
                    "key": key,
                    "scopeType": scope_type,
                    "scopeId": scope_id,
                    "version": version,
                    "valueJson": value_json,
                    "effectiveFrom": eff_from.and_utc(),
                    "effectiveTo": eff_to,
                    "updatedAt": row.get::<chrono::NaiveDateTime, _>("updated_at").and_utc(),
                }));
            }

            let registry = ConfigRegistry::builtin();
            let now = Utc::now();
            let mut chain: Vec<(ConfigScope, String)> = Vec::new();
            if let Some(st) = scope_type_filter.as_deref() {
                if let Ok(sc) = parse_scope(st) {
                    chain.push((sc, scope_id_filter.clone()));
                }
            }
            if !chain.iter().any(|(s, _)| *s == ConfigScope::Platform) {
                chain.push((ConfigScope::Platform, String::new()));
            }
            let chain_refs: Vec<(ConfigScope, &str)> =
                chain.iter().map(|(s, id)| (*s, id.as_str())).collect();

            let mut resolved = Map::new();
            for def in registry.definitions() {
                if key_filter.as_deref().is_none_or(|f| f == def.key) {
                    if let Some(res) = registry.resolve(&def.key, &chain_refs, &candidates, now) {
                        resolved.insert(
                            def.key.clone(),
                            json!({
                                "value": res.value,
                                "sourceScope": res.source_scope.map(|s| s.as_str()),
                                "sourceScopeId": res.source_scope_id,
                                "version": res.version,
                            }),
                        );
                    }
                }
            }

            Ok(json!({
                "values": values,
                "resolved": Value::Object(resolved),
            }))
        },
    ))
}

fn put_config_value<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let actor = match AuditActor::from_request(principal, request) {
            Ok(a) => a,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = require_staff_authorities(principal, &["settings:write"]) {
            return error_response(request, e);
        }
        let result = async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
            let key = body
                .get("key")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ApiError::new(400, "CONFIG_KEY_REQUIRED", "Configuration key is required")
                })?
                .to_owned();
            let scope_type_raw = body
                .get("scopeType")
                .and_then(Value::as_str)
                .unwrap_or("PLATFORM");
            let scope = parse_scope(scope_type_raw)?;
            let scope_id = body
                .get("scopeId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            if scope != ConfigScope::Platform && scope_id.is_empty() {
                return Err(ApiError::new(
                    400,
                    "CONFIG_SCOPE_ID_REQUIRED",
                    "Non-PLATFORM config scopes require a non-empty scopeId",
                ));
            }
            let value_json = body.get("value").cloned().ok_or_else(|| {
                ApiError::new(400, "CONFIG_VALUE_REQUIRED", "JSON value is required")
            })?;
            // A malformed window must be refused, not silently replaced by `now()`: the writer
            // would otherwise store a setting at the wrong instant (and the approval payload would
            // disagree with the stored row).
            let effective_from = match body.get("effectiveFrom") {
                None | Some(Value::Null) => Utc::now(),
                Some(Value::String(raw)) => DateTime::parse_from_rfc3339(raw.trim())
                    .map(|dt| dt.with_timezone(&Utc))
                    .map_err(|_| {
                        ApiError::new(
                            400,
                            "VALIDATION_FAILED",
                            "effectiveFrom must be an RFC 3339 timestamp",
                        )
                        .with_details(json!([{
                            "path": ["effectiveFrom"],
                            "code": "invalid_string",
                            "message": "Invalid ISO 8601 datetime",
                        }]))
                    })?,
                Some(_) => {
                    return Err(ApiError::new(
                        400,
                        "VALIDATION_FAILED",
                        "effectiveFrom must be an RFC 3339 timestamp",
                    )
                    .with_details(json!([{
                        "path": ["effectiveFrom"],
                        "code": "invalid_type",
                        "message": "Expected string",
                    }])))
                }
            };
            let effective_to = match body.get("effectiveTo") {
                None | Some(Value::Null) => None,
                Some(Value::String(raw)) if raw.trim().is_empty() => None,
                Some(Value::String(raw)) => Some(
                    DateTime::parse_from_rfc3339(raw.trim())
                        .map(|dt| dt.with_timezone(&Utc))
                        .map_err(|_| {
                            ApiError::new(
                                400,
                                "VALIDATION_FAILED",
                                "effectiveTo must be an RFC 3339 timestamp",
                            )
                            .with_details(json!([{
                                "path": ["effectiveTo"],
                                "code": "invalid_string",
                                "message": "Invalid ISO 8601 datetime",
                            }]))
                        })?,
                ),
                Some(_) => {
                    return Err(ApiError::new(
                        400,
                        "VALIDATION_FAILED",
                        "effectiveTo must be an RFC 3339 timestamp or null",
                    )
                    .with_details(json!([{
                        "path": ["effectiveTo"],
                        "code": "invalid_type",
                        "message": "Expected string or null",
                    }])))
                }
            };
            if let Some(to) = effective_to {
                if to <= effective_from {
                    return Err(ApiError::new(
                        400,
                        "CONFIG_EFFECTIVE_WINDOW_INVALID",
                        "effectiveTo must be later than effectiveFrom",
                    ));
                }
            }

            let registry = ConfigRegistry::builtin();
            let def = registry.get(&key).ok_or_else(|| {
                ApiError::new(
                    404,
                    "CONFIG_DEFINITION_NOT_FOUND",
                    format!("Unknown configuration key '{key}'"),
                )
            })?;
            if !def.scopes.contains(&scope) {
                return Err(ApiError::new(
                    400,
                    "CONFIG_SCOPE_NOT_ALLOWED",
                    format!("Scope {} is not permitted for '{}'", scope.as_str(), key),
                ));
            }
            validate_config_against_schema(&def.schema_json, &value_json)?;

            let propose_approval = body
                .get("proposeApproval")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            // A definition that names an approver role (or a money-critical override) must not be
            // applied directly: the caller has to propose it.
            if !propose_approval {
                if let Some(role) = def.requires_approval.as_deref() {
                    return Err(ApiError::new(
                        409,
                        "CONFIG_APPROVAL_REQUIRED",
                        format!(
                            "'{key}' requires maker-checker approval (approver role {role}); set proposeApproval: true"
                        ),
                    )
                    .with_details(json!({ "key": key, "approverRole": role })));
                }
            }
            if propose_approval {
                let subject_id = if scope_id.is_empty() {
                    format!("{}:", scope.as_str())
                } else {
                    format!("{}:{}", scope.as_str(), scope_id)
                };
                // One pending request per subject: a repeated click must not queue two decisions.
                if let Some(existing) =
                    pending_approval_id(&state.pools.main, "CONFIG_DEFINITION_OVERRIDE", &subject_id)
                        .await?
                {
                    return Ok(json!({
                        "pendingApproval": true,
                        "approvalRequestId": existing.to_string(),
                        "idempotent": true,
                        "key": key,
                        "scopeType": scope.as_str(),
                        "scopeId": scope_id,
                    }));
                }
                let reason = body
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let mut tx = state.pools.main.begin().await.map_err(database_error)?;
                let approval_id = create_approval_on(
                    &mut tx,
                    actor.id,
                    "CONFIG_DEFINITION_OVERRIDE",
                    &subject_id,
                    json!({
                        "key": key,
                        "scopeType": scope.as_str(),
                        "scopeId": scope_id,
                        "value": value_json,
                        // The window is part of the decision: the checker must see exactly when the
                        // override starts and (optionally) ends.
                        "effectiveFrom": effective_from,
                        "effectiveTo": effective_to,
                        "definitionVersion": def.definition_version,
                        "approverRole": def.requires_approval,
                        "invalidationTopic": ConfigRegistry::invalidation_topic(&key),
                        "checklist": checklist_from_body(&body, "checklist"),
                    }),
                    reason,
                    "STANDARD",
                    def.definition_version.into(),
                    Some(Utc::now() + chrono::Duration::hours(72)),
                    "PENDING_REVIEW",
                )
                .await?;
                write_audit_on(
                    &mut tx,
                    &actor,
                    state.pools.audit.is_some(),
                    "CONFIG_OVERRIDE_APPROVAL_PROPOSED",
                    "ApprovalRequest",
                    &approval_id.to_string(),
                    json!({ "key": key, "scopeType": scope.as_str(), "scopeId": scope_id }),
                    json!({
                        "approvalRequestId": approval_id.to_string(),
                        "effectiveFrom": effective_from,
                        "effectiveTo": effective_to,
                    }),
                )
                .await?;
                tx.commit().await.map_err(database_error)?;
                return Ok(json!({
                    "pendingApproval": true,
                    "approvalRequestId": approval_id.to_string(),
                    "key": key,
                    "scopeType": scope.as_str(),
                    "scopeId": scope_id,
                    "effectiveFrom": effective_from,
                    "effectiveTo": effective_to,
                }));
            }

            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let prev = sqlx::query(
                "SELECT version, value_json
                   FROM platform_settings
                  WHERE key = $1 AND scope_type = $2 AND scope_id = $3
                  ORDER BY version DESC
                  LIMIT 1
                  FOR UPDATE",
            )
            .bind(key.as_str())
            .bind(scope.as_str())
            .bind(scope_id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;

            let (before_json, next_version) = match prev {
                Some(row) => {
                    let v: i32 = row.get("version");
                    let val: Value = row.get("value_json");
                    (json!({ "version": v, "value": val }), v.saturating_add(1))
                }
                None => (json!(null), 1),
            };

            let setting_id = pg_types::new_v7();
            let now_naive = Utc::now().naive_utc();
            let scope_col = if scope_id.is_empty() {
                scope.as_str().to_owned()
            } else {
                format!("{}:{}", scope.as_str(), scope_id)
            };
            sqlx::query(
                "INSERT INTO platform_settings (
                    id, created_at, updated_at, key, scope, scope_type, scope_id,
                    value_json, version, effective_from, effective_to
                 ) VALUES ($1::uuid, $2, $2, $3, $4, $5, $6, $7::jsonb, $8, $9, $10)",
            )
            .bind(setting_id)
            .bind(now_naive)
            .bind(key.as_str())
            .bind(scope_col)
            .bind(scope.as_str())
            .bind(scope_id.as_str())
            .bind(value_json.clone())
            .bind(next_version)
            .bind(effective_from.naive_utc())
            .bind(effective_to)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;

            write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "CONFIG_V1_UPDATED",
                "PlatformSetting",
                &setting_id.to_string(),
                before_json,
                json!({
                    "key": key,
                    "scopeType": scope.as_str(),
                    "scopeId": scope_id,
                    "version": next_version,
                    "value": value_json,
                    "invalidationTopic": ConfigRegistry::invalidation_topic(&key),
                }),
            )
            .await?;

            tx.commit().await.map_err(database_error)?;

            Ok(json!({
                "id": setting_id.to_string(),
                "key": key,
                "scopeType": scope.as_str(),
                "scopeId": scope_id,
                "version": next_version,
                "valueJson": value_json,
                "effectiveFrom": effective_from,
                "effectiveTo": effective_to,
                "invalidationTopic": ConfigRegistry::invalidation_topic(&key),
            }))
        }
        .await;
        match result {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

/// The keyset cursor of the config history: `v<version>|<rfc3339>|<uuid>`.
///
/// The history is ordered by `(version DESC, created_at DESC, id DESC)`, so the cursor must carry
/// the whole tuple: filtering on `created_at` alone (the previous cursor) skipped or repeated rows
/// whenever two versions shared a `created_at`.
fn parse_history_cursor(raw: &str) -> (Option<i32>, Option<chrono::NaiveDateTime>, Option<Uuid>) {
    let mut parts = raw.split('|');
    let first = parts.next().unwrap_or_default();
    match (
        first.strip_prefix('v'),
        parts.next(),
        parts.next(),
        parts.next(),
    ) {
        (Some(version), Some(created), Some(id), None) => (
            version.parse::<i32>().ok(),
            DateTime::parse_from_rfc3339(created)
                .ok()
                .map(|dt| dt.naive_utc()),
            Uuid::parse_str(id).ok(),
        ),
        // A pre-tuple cursor (a bare timestamp) keeps working for one page.
        _ => (
            None,
            DateTime::parse_from_rfc3339(raw)
                .ok()
                .map(|dt| dt.naive_utc()),
            None,
        ),
    }
}

/// The next cursor of one history page, or `None` when the page is the last one.
fn history_next_cursor(rows: &[sqlx::postgres::PgRow], limit: i64) -> Option<String> {
    if i64::try_from(rows.len()).unwrap_or(0) < limit {
        return None;
    }
    rows.last().map(|row| {
        format!(
            "v{}|{}|{}",
            row.get::<i32, _>("version"),
            row.get::<chrono::NaiveDateTime, _>("created_at")
                .and_utc()
                .to_rfc3339(),
            row.get::<Uuid, _>("id")
        )
    })
}

fn get_config_history<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "ops:read"],
        async {
            let q = Query::parse(request.query_string());
            let key = q.get("key").map(str::to_owned);
            let scope_type = q.get("scopeType").map(|s| s.to_ascii_uppercase());
            let scope_id = q.get("scopeId").map(str::to_owned);
            let limit = q
                .get("limit")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(100)
                .clamp(1, 500);
            let (cursor_version, cursor_ts, cursor_id) = q
                .get("cursor")
                .map(parse_history_cursor)
                .unwrap_or((None, None, None));

            let rows = sqlx::query(
                "SELECT id, key, scope_type, scope_id, version, value_json, effective_from,
                        effective_to, created_at, updated_at
                   FROM platform_settings
                  WHERE ($1::text IS NULL OR key = $1)
                    AND ($2::text IS NULL OR scope_type = $2)
                    AND ($3::text IS NULL OR scope_id = $3)
                    AND (
                      ($4::int IS NULL AND ($5::timestamp IS NULL OR created_at < $5))
                      OR ($4::int IS NOT NULL
                          AND (version, created_at, id) < ($4::int, $5::timestamp, $6::uuid))
                    )
                  ORDER BY version DESC, created_at DESC, id DESC
                  LIMIT $7",
            )
            .bind(key.as_deref())
            .bind(scope_type.as_deref())
            .bind(scope_id.as_deref())
            .bind(cursor_version)
            .bind(cursor_ts)
            .bind(cursor_id)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let next_cursor = history_next_cursor(&rows, limit);
            let history: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<Uuid, _>("id").to_string(),
                        "key": r.get::<String, _>("key"),
                        "scopeType": r.get::<String, _>("scope_type"),
                        "scopeId": r.get::<String, _>("scope_id"),
                        "version": r.get::<i32, _>("version"),
                        "valueJson": r.get::<Value, _>("value_json"),
                        "effectiveFrom": r.get::<chrono::NaiveDateTime, _>("effective_from").and_utc(),
                        "effectiveTo": r.get::<Option<DateTime<Utc>>, _>("effective_to"),
                        "createdAt": r.get::<chrono::NaiveDateTime, _>("created_at").and_utc(),
                    })
                })
                .collect();

            Ok(json!({ "history": history, "nextCursor": next_cursor }))
        },
    ))
}

fn post_config_rollback<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let actor = match AuditActor::from_request(principal, request) {
            Ok(a) => a,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = require_staff_authorities(principal, &["settings:write"]) {
            return error_response(request, e);
        }
        let result = async {
            let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
            let key = body
                .get("key")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ApiError::new(400, "CONFIG_KEY_REQUIRED", "Configuration key is required")
                })?;
            let scope_type = parse_scope(
                body.get("scopeType")
                    .and_then(Value::as_str)
                    .unwrap_or("PLATFORM"),
            )?;
            let scope_id = body
                .get("scopeId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let target_version = body
                .get("targetVersion")
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| {
                    ApiError::new(
                        400,
                        "TARGET_VERSION_REQUIRED",
                        "targetVersion integer is required",
                    )
                })?;

            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let target_row = sqlx::query(
                "SELECT value_json FROM platform_settings
                  WHERE key = $1 AND scope_type = $2 AND scope_id = $3 AND version = $4
                  LIMIT 1",
            )
            .bind(key)
            .bind(scope_type.as_str())
            .bind(scope_id)
            .bind(target_version)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?
            .ok_or_else(|| {
                ApiError::new(
                    404,
                    "CONFIG_VERSION_NOT_FOUND",
                    format!("Version {target_version} not found for key '{key}'"),
                )
            })?;
            let target_value: Value = target_row.get("value_json");

            let latest_version: i32 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(version), 0) FROM platform_settings
                  WHERE key = $1 AND scope_type = $2 AND scope_id = $3",
            )
            .bind(key)
            .bind(scope_type.as_str())
            .bind(scope_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(database_error)?;
            let next_version = latest_version.saturating_add(1);

            let setting_id = pg_types::new_v7();
            let now_naive = Utc::now().naive_utc();
            let scope_col = if scope_id.is_empty() {
                scope_type.as_str().to_owned()
            } else {
                format!("{}:{scope_id}", scope_type.as_str())
            };
            sqlx::query(
                "INSERT INTO platform_settings (
                    id, created_at, updated_at, key, scope, scope_type, scope_id,
                    value_json, version, effective_from
                 ) VALUES ($1::uuid, $2, $2, $3, $4, $5, $6, $7::jsonb, $8, $2)",
            )
            .bind(setting_id)
            .bind(now_naive)
            .bind(key)
            .bind(scope_col)
            .bind(scope_type.as_str())
            .bind(scope_id)
            .bind(target_value.clone())
            .bind(next_version)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;

            write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "CONFIG_V1_ROLLED_BACK",
                "PlatformSetting",
                &setting_id.to_string(),
                json!({ "fromVersion": latest_version, "targetVersion": target_version }),
                json!({ "key": key, "newVersion": next_version, "value": target_value }),
            )
            .await?;

            tx.commit().await.map_err(database_error)?;

            Ok(json!({
                "id": setting_id.to_string(),
                "key": key,
                "scopeType": scope_type.as_str(),
                "scopeId": scope_id,
                "rolledBackToVersion": target_version,
                "version": next_version,
                "valueJson": target_value,
            }))
        }
        .await;
        match result {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

// -----------------------------------------------------------------------------
// E-F02 Runtime Worker Controls & E-F18 Operations Health Metrics
// -----------------------------------------------------------------------------

fn get_workers_v1<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "ops:read", "security:read"],
        async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let live_views = state.workers.all();
            let rows = sqlx::query(
                "SELECT name, enabled, interval_ms, batch_size, concurrency, dry_run,
                        paused_until, version, updated_at
                   FROM worker_controls
                  ORDER BY name ASC",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let now = Utc::now();
            let workers: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let name: String = r.get("name");
                    // A row that still carries a pre-rename slug is reported with the runtime name
                    // it controls, so the admin UI and the runtime always agree.
                    let canonical = canonical_worker_name(&name).unwrap_or(name.as_str());
                    let ctrl = WorkerControl {
                        name: canonical.to_owned(),
                        enabled: r.get("enabled"),
                        interval_ms: r.get("interval_ms"),
                        batch_size: r.get("batch_size"),
                        concurrency: r.get("concurrency"),
                        dry_run: r.get("dry_run"),
                        paused_until: r.get("paused_until"),
                        version: r.get("version"),
                    };
                    let live = live_views
                        .iter()
                        .find(|v| v.name.eq_ignore_ascii_case(canonical));
                    json!({
                        "name": name,
                        "runtimeName": canonical,
                        "alias": (canonical != name).then_some(canonical),
                        "enabled": ctrl.enabled,
                        "paused": ctrl.is_paused_at(now),
                        "isMoneyCritical": ctrl.is_money_critical(),
                        "intervalMs": ctrl.interval_ms,
                        "batchSize": ctrl.batch_size,
                        "concurrency": ctrl.concurrency,
                        "dryRun": ctrl.dry_run,
                        "pausedUntil": ctrl.paused_until,
                        "version": ctrl.version,
                        "updatedAt": r.get::<DateTime<Utc>, _>("updated_at"),
                        "runtime": live.map(|v| v.to_json()),
                    })
                })
                .collect();

            Ok(json!({
                "workers": workers,
                "moneyCriticalWorkers": MONEY_CRITICAL_WORKERS,
            }))
        },
    ))
}

fn put_worker_v1<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let actor = match AuditActor::from_request(principal, request) {
            Ok(a) => a,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = require_staff_authorities(principal, &["settings:write", "system:write"]) {
            return error_response(request, e);
        }
        let result = async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let requested =
                path_segment("/internal/admin/workers/v1/:name", request.path(), "name")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        ApiError::new(400, "WORKER_NAME_REQUIRED", "Worker name missing")
                    })?;
            // A legacy slug keeps working: the row it names is the runtime worker's row.
            let worker_name = canonical_worker_name(&requested)
                .ok_or_else(|| {
                    ApiError::new(
                        404,
                        "WORKER_NOT_FOUND",
                        format!("Unknown worker control '{requested}'"),
                    )
                })?
                .to_owned();
            let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;

            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let row = sqlx::query(
                "SELECT name, enabled, interval_ms, batch_size, concurrency, dry_run,
                        paused_until, version
                   FROM worker_controls
                  WHERE name = $1
                  FOR UPDATE",
            )
            .bind(worker_name.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?
            .ok_or_else(|| {
                ApiError::new(
                    404,
                    "WORKER_NOT_FOUND",
                    format!("Unknown worker control '{worker_name}'"),
                )
            })?;

            let current = WorkerControl {
                name: row.get("name"),
                enabled: row.get("enabled"),
                interval_ms: row.get("interval_ms"),
                batch_size: row.get("batch_size"),
                concurrency: row.get("concurrency"),
                dry_run: row.get("dry_run"),
                paused_until: row.get("paused_until"),
                version: row.get("version"),
            };

            let next = WorkerControl {
                name: worker_name.clone(),
                enabled: body
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(current.enabled),
                interval_ms: body
                    .get("intervalMs")
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok())
                    .map(|v| v.max(100))
                    .unwrap_or(current.interval_ms),
                batch_size: body
                    .get("batchSize")
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok())
                    .map(|v| v.clamp(1, 5000))
                    .unwrap_or(current.batch_size),
                concurrency: body
                    .get("concurrency")
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok())
                    .map(|v| v.clamp(1, 64))
                    .unwrap_or(current.concurrency),
                dry_run: body
                    .get("dryRun")
                    .and_then(Value::as_bool)
                    .unwrap_or(current.dry_run),
                paused_until: match body.get("pausedUntil") {
                    Some(Value::Null) => None,
                    Some(Value::String(s)) if s.trim().is_empty() => None,
                    None => current.paused_until,
                    Some(Value::String(s)) => Some(
                        DateTime::parse_from_rfc3339(s.trim())
                            .map(|d| d.with_timezone(&Utc))
                            .map_err(|_| {
                                // Silently falling back to `current.paused_until` (or `None`) could
                                // resume a worker an operator paused; refuse the request instead.
                                ApiError::new(
                                    400,
                                    "VALIDATION_FAILED",
                                    "pausedUntil must be an RFC 3339 timestamp or null",
                                )
                                .with_details(json!([{
                                    "path": ["pausedUntil"],
                                    "code": "invalid_string",
                                    "message": "Invalid ISO 8601 datetime",
                                }]))
                            })?,
                    ),
                    Some(_) => {
                        return Err(ApiError::new(
                            400,
                            "VALIDATION_FAILED",
                            "pausedUntil must be an RFC 3339 timestamp or null",
                        )
                        .with_details(json!([{
                            "path": ["pausedUntil"],
                            "code": "invalid_type",
                            "message": "Expected string or null",
                        }])))
                    }
                },
                version: current.version.saturating_add(1),
            };

            let propose_approval = body
                .get("proposeApproval")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if current.requires_approval_for(&next) {
                if !propose_approval {
                    return Err(ApiError::new(
                        409,
                        "WORKER_APPROVAL_REQUIRED",
                        format!(
                            "Disabling, pausing, or setting dry-run on money-critical worker '{worker_name}' requires maker-checker approval (set proposeApproval: true)"
                        ),
                    ));
                }
                let expires_at = Utc::now() + chrono::Duration::hours(24);
                let approval_id = create_approval_on(
                    &mut tx,
                    actor.id,
                    "WORKER_CONTROL",
                    worker_name.as_str(),
                    json!({
                        "name": worker_name,
                        "enabled": next.enabled,
                        "intervalMs": next.interval_ms,
                        "batchSize": next.batch_size,
                        "concurrency": next.concurrency,
                        "dryRun": next.dry_run,
                        "pausedUntil": next.paused_until,
                    }),
                    None,
                    "STANDARD",
                    None,
                    Some(expires_at),
                    "PENDING_REVIEW",
                )
                .await?;

                write_audit_on(
                    &mut tx,
                    &actor,
                    state.pools.audit.is_some(),
                    "WORKER_CONTROL_APPROVAL_PROPOSED",
                    "ApprovalRequest",
                    &approval_id.to_string(),
                    json!({ "worker": worker_name }),
                    json!({ "approvalRequestId": approval_id.to_string() }),
                )
                .await?;
                tx.commit().await.map_err(database_error)?;
                return Ok(json!({
                    "pendingApproval": true,
                    "approvalRequestId": approval_id.to_string(),
                    "worker": worker_name,
                }));
            }

            sqlx::query(
                "UPDATE worker_controls
                    SET enabled = $2,
                        interval_ms = $3,
                        batch_size = $4,
                        concurrency = $5,
                        dry_run = $6,
                        paused_until = $7,
                        version = $8,
                        updated_by = $9::uuid
                  WHERE name = $1",
            )
            .bind(worker_name.as_str())
            .bind(next.enabled)
            .bind(next.interval_ms)
            .bind(next.batch_size)
            .bind(next.concurrency)
            .bind(next.dry_run)
            .bind(next.paused_until)
            .bind(next.version)
            .bind(actor.id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;

            write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "WORKER_CONTROL_UPDATED",
                "WorkerControl",
                &worker_name,
                serde_json::to_value(&current).unwrap_or(Value::Null),
                serde_json::to_value(&next).unwrap_or(Value::Null),
            )
            .await?;

            tx.commit().await.map_err(database_error)?;

            Ok(json!({
                "worker": next,
                "invalidationTopic": WorkerControl::invalidation_topic(&worker_name),
            }))
        }
        .await;
        match result {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

fn get_operations_metrics<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "ops:read", "security:read"],
        async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let outbox_pending: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM outbox_events WHERE processed_at IS NULL",
            )
            .fetch_one(&state.pools.main)
            .await
            .map_err(database_error)?;
            let jobs_queued: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM background_jobs WHERE state = 'QUEUED'",
            )
            .fetch_one(&state.pools.main)
            .await
            .map_err(database_error)?;
            let jobs_failed: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM background_jobs WHERE state = 'FAILED'",
            )
            .fetch_one(&state.pools.main)
            .await
            .map_err(database_error)?;
            let inbound_pending: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM inbound_events WHERE processed_at IS NULL",
            )
            .fetch_one(&state.pools.main)
            .await
            .map_err(database_error)?;
            let notif_failed: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM notifications WHERE status = 'FAILED'",
            )
            .fetch_one(&state.pools.main)
            .await
            .map_err(database_error)?;

            let repl_rows = sqlx::query(
                "SELECT COALESCE(application_name, 'replica') AS replica_name,
                        COALESCE(pg_wal_lsn_diff(pg_current_wal_lsn(), replay_lsn)::bigint, 0) AS lag_bytes,
                        COALESCE((EXTRACT(EPOCH FROM replay_lag) * 1000)::bigint, 0) AS lag_ms
                   FROM pg_stat_replication",
            )
            .fetch_all(&state.pools.main)
            .await
            .unwrap_or_default();
            let replica_lags: Vec<ReplicaLagStatus> = repl_rows
                .into_iter()
                .map(|r| {
                    let lag_ms = r.try_get::<i64, _>("lag_ms").unwrap_or(0).max(0) as u64;
                    let lag_bytes = r.try_get::<i64, _>("lag_bytes").unwrap_or(0).max(0) as u64;
                    ReplicaLagStatus {
                        replica_name: r.get("replica_name"),
                        lag_bytes,
                        lag_ms,
                        healthy: lag_ms < 5_000,
                    }
                })
                .collect();

            let key_rows = sqlx::query(
                "SELECT kid, expires_at FROM session_signing_keys
                  WHERE active = true AND expires_at IS NOT NULL",
            )
            .fetch_all(&state.pools.main)
            .await
            .unwrap_or_default();
            let now = Utc::now();
            let expiring_certs: Vec<CertExpiryWarning> = key_rows
                .into_iter()
                .filter_map(|r| {
                    let kid: String = r.get("kid");
                    let exp: Option<DateTime<Utc>> = r.get("expires_at");
                    exp.map(|dt| {
                        let days = (dt - now).num_days();
                        CertExpiryWarning {
                            cert_name: kid,
                            expires_in_days: days,
                            critical: days <= 14,
                        }
                    })
                    .filter(|w| w.expires_in_days <= 30)
                })
                .collect();

            let views = state.workers.all();
            let worker_states: Vec<WorkerState> = if views.is_empty() {
                let rows = sqlx::query("SELECT name, enabled, interval_ms FROM worker_controls")
                    .fetch_all(&state.pools.main)
                    .await
                    .unwrap_or_default();
                rows.into_iter()
                    .map(|r| {
                        let mut ws = WorkerState::new(&r.get::<String, _>("name"), false);
                        ws.running = r.get("enabled");
                        ws.interval_ms = r.get::<i32, _>("interval_ms").max(0) as u64;
                        ws
                    })
                    .collect()
            } else {
                views
                    .iter()
                    .map(|v| {
                        let mut ws = WorkerState::new(&v.name, v.singleton);
                        ws.running = v.running;
                        ws.leader = v.leader;
                        ws.ticks = v.ticks;
                        ws.failures = v.failures;
                        ws.interval_ms = v.interval_ms;
                        ws.backlog = v.backlog;
                        ws
                    })
                    .collect()
            };

            let summary = OpsMetricsSummary::build(&worker_states, replica_lags, expiring_certs);
            Ok(json!({
                "summary": summary,
                "queues": {
                    "outboxPending": outbox_pending,
                    "jobsQueued": jobs_queued,
                    "jobsFailed": jobs_failed,
                    "inboundPending": inbound_pending,
                    "failedNotifications": notif_failed,
                },
            }))
        },
    ))
}

// -----------------------------------------------------------------------------
// E-F03 Feature Flags
// -----------------------------------------------------------------------------

fn get_feature_flags<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "ops:read"],
        async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let q = Query::parse(request.query_string());
            let plane = q
                .get("plane")
                .unwrap_or(state.config.execution_plane.as_str());
            let merchant_id = q.get("merchantId");
            let now = Utc::now();

            let rows = sqlx::query(
                "SELECT key, description, enabled, rules_json, version, updated_at
                   FROM feature_flags
                  ORDER BY key ASC",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let flags: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let rules: FlagRules =
                        serde_json::from_value(r.get::<Value, _>("rules_json")).unwrap_or_default();
                    let ff = FeatureFlag {
                        key: r.get("key"),
                        description: r.get("description"),
                        enabled: r.get("enabled"),
                        rules: rules.clone(),
                        version: r.get("version"),
                    };
                    let eval = evaluate_flag(&ff, plane, merchant_id, now);
                    json!({
                        "key": ff.key,
                        "description": ff.description,
                        "enabled": ff.enabled,
                        "rules": ff.rules,
                        "version": ff.version,
                        "updatedAt": r.get::<DateTime<Utc>, _>("updated_at"),
                        "evaluation": {
                            "enabled": eval.enabled,
                            "reason": eval.reason,
                        },
                    })
                })
                .collect();

            Ok(json!({ "flags": flags }))
        },
    ))
}

fn put_feature_flag<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let actor = match AuditActor::from_request(principal, request) {
            Ok(a) => a,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = require_staff_authorities(principal, &["settings:write"]) {
            return error_response(request, e);
        }
        let result = async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let key = path_segment("/internal/admin/feature-flags/:key", request.path(), "key")
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::new(400, "FLAG_KEY_REQUIRED", "Feature flag key required"))?;
            let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;

            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let existing = sqlx::query(
                "SELECT description, enabled, rules_json, version
                   FROM feature_flags WHERE key = $1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;

            let (before_json, cur_desc, cur_enabled, cur_rules, cur_ver) = match existing {
                Some(row) => {
                    let desc: String = row.get("description");
                    let en: bool = row.get("enabled");
                    let rules: Value = row.get("rules_json");
                    let ver: i32 = row.get("version");
                    (
                        json!({ "description": desc, "enabled": en, "rules": rules, "version": ver }),
                        desc,
                        en,
                        rules,
                        ver,
                    )
                }
                None => (json!(null), key.clone(), false, json!({}), 0),
            };

            let description = body
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or(cur_desc);
            let enabled = body
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(cur_enabled);
            let rules_value = body.get("rules").cloned().unwrap_or(cur_rules);
            let parsed_rules: FlagRules = serde_json::from_value(rules_value.clone()).map_err(|_| {
                ApiError::new(
                    400,
                    "INVALID_FLAG_RULES",
                    "rules must conform to FlagRules shape",
                )
            })?;
            let normalized_rules = serde_json::to_value(&parsed_rules).unwrap_or(json!({}));
            if body
                .get("proposeApproval")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                // One pending request per flag: the rules (including `startsAt`/`endsAt` and the
                // rollout) travel in the payload, so the checker decides the exact change.
                if let Some(existing) =
                    pending_approval_id(&state.pools.main, "FEATURE_FLAG", key.as_str()).await?
                {
                    tx.rollback().await.ok();
                    return Ok(json!({
                        "pendingApproval": true,
                        "approvalRequestId": existing.to_string(),
                        "idempotent": true,
                        "key": key,
                    }));
                }
                let reason = body
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let approval_id = create_approval_on(
                    &mut tx,
                    actor.id,
                    "FEATURE_FLAG",
                    key.as_str(),
                    json!({
                        "key": key,
                        "description": description,
                        "enabled": enabled,
                        "rules": normalized_rules,
                        // The window is explicit in the payload as well as inside the rules.
                        "startsAt": parsed_rules.starts_at,
                        "endsAt": parsed_rules.ends_at,
                        "rolloutPercent": parsed_rules.rollout_percent,
                        "currentVersion": cur_ver,
                        "checklist": checklist_from_body(&body, "checklist"),
                    }),
                    reason,
                    "STANDARD",
                    Some(cur_ver),
                    Some(Utc::now() + chrono::Duration::hours(24)),
                    "PENDING_REVIEW",
                )
                .await?;
                write_audit_on(
                    &mut tx,
                    &actor,
                    state.pools.audit.is_some(),
                    "FEATURE_FLAG_APPROVAL_PROPOSED",
                    "ApprovalRequest",
                    &approval_id.to_string(),
                    before_json,
                    json!({
                        "approvalRequestId": approval_id.to_string(),
                        "key": key,
                        "startsAt": parsed_rules.starts_at,
                        "endsAt": parsed_rules.ends_at,
                    }),
                )
                .await?;
                tx.commit().await.map_err(database_error)?;
                return Ok(json!({
                    "pendingApproval": true,
                    "approvalRequestId": approval_id.to_string(),
                    "key": key,
                }));
            }
            let next_ver = cur_ver.saturating_add(1);

            sqlx::query(
                "INSERT INTO feature_flags (key, description, enabled, rules_json, version, updated_by)
                 VALUES ($1, $2, $3, $4::jsonb, $5, $6::uuid)
                 ON CONFLICT (key) DO UPDATE SET
                    description = EXCLUDED.description,
                    enabled = EXCLUDED.enabled,
                    rules_json = EXCLUDED.rules_json,
                    version = EXCLUDED.version,
                    updated_by = EXCLUDED.updated_by",
            )
            .bind(key.as_str())
            .bind(description.as_str())
            .bind(enabled)
            .bind(normalized_rules.clone())
            .bind(next_ver)
            .bind(actor.id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;

            write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "FEATURE_FLAG_UPDATED",
                "FeatureFlag",
                &key,
                before_json,
                json!({
                    "key": key,
                    "description": description,
                    "enabled": enabled,
                    "rules": normalized_rules,
                    "version": next_ver,
                }),
            )
            .await?;

            tx.commit().await.map_err(database_error)?;

            // The response carries the runtime evaluation of the stored flag, so the caller sees
            // whether the change is active right now (windows, plane, allow/deny lists).
            let stored = FeatureFlag {
                key: key.clone(),
                description: description.clone(),
                enabled,
                rules: parsed_rules.clone(),
                version: next_ver,
            };
            let evaluation = evaluate_flag(
                &stored,
                body.get("plane")
                    .and_then(Value::as_str)
                    .unwrap_or(state.config.execution_plane.as_str()),
                body.get("merchantId").and_then(Value::as_str),
                Utc::now(),
            );
            Ok(json!({
                "key": key,
                "description": description,
                "enabled": enabled,
                "rules": parsed_rules,
                "version": next_ver,
                "evaluation": {
                    "enabled": evaluation.enabled,
                    "reason": evaluation.reason,
                },
            }))
        }
        .await;
        match result {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

// -----------------------------------------------------------------------------
// E-F04 Policies & E-F05 Regionalisation Calendar
// -----------------------------------------------------------------------------

fn get_policies_v1<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "ops:read"],
        async {
            ensure_evolution_seeded(&state.pools.main).await?;
            let retries = sqlx::query(
                "SELECT name, delays_ms, jitter_pct, max_attempts, version, updated_at
                   FROM retry_policies ORDER BY name ASC",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let slas = sqlx::query(
                "SELECT domain, severity_or_priority, hours, business_hours, updated_at
                   FROM sla_policies ORDER BY domain ASC, severity_or_priority ASC",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let jurisdictions = sqlx::query(
                "SELECT code, name_json, timezone, business_weekdays, base_currency,
                        regulator_code, active, updated_at
                   FROM jurisdictions ORDER BY code ASC",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let calendar = sqlx::query(
                "SELECT jurisdiction, calendar_date, kind, label_json
                   FROM business_calendar ORDER BY calendar_date DESC LIMIT 200",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let regulators = sqlx::query(
                "SELECT code, name_json, status, report_types_json, updated_at
                   FROM regulator_profiles ORDER BY code ASC",
            )
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            Ok(json!({
                "retryPolicies": retries.into_iter().map(|r| json!({
                    "name": r.get::<String, _>("name"),
                    "delaysMs": r.get::<Vec<i32>, _>("delays_ms"),
                    "jitterPct": r.get::<i16, _>("jitter_pct"),
                    "maxAttempts": r.get::<i32, _>("max_attempts"),
                    "version": r.get::<i32, _>("version"),
                    "updatedAt": r.get::<DateTime<Utc>, _>("updated_at"),
                })).collect::<Vec<_>>(),
                "slaPolicies": slas.into_iter().map(|r| json!({
                    "domain": r.get::<String, _>("domain"),
                    "severityOrPriority": r.get::<String, _>("severity_or_priority"),
                    "hours": r.get::<i32, _>("hours"),
                    "businessHours": r.get::<bool, _>("business_hours"),
                    "updatedAt": r.get::<DateTime<Utc>, _>("updated_at"),
                })).collect::<Vec<_>>(),
                "jurisdictions": jurisdictions.into_iter().map(|r| json!({
                    "code": r.get::<String, _>("code"),
                    "nameJson": r.get::<Value, _>("name_json"),
                    "timezone": r.get::<String, _>("timezone"),
                    "businessWeekdays": r.get::<Vec<i16>, _>("business_weekdays"),
                    "baseCurrency": r.get::<String, _>("base_currency"),
                    "regulatorCode": r.get::<String, _>("regulator_code"),
                    "active": r.get::<bool, _>("active"),
                    "updatedAt": r.get::<DateTime<Utc>, _>("updated_at"),
                })).collect::<Vec<_>>(),
                "businessCalendar": calendar.into_iter().map(|r| json!({
                    "jurisdiction": r.get::<String, _>("jurisdiction"),
                    "calendarDate": r.get::<NaiveDate, _>("calendar_date").to_string(),
                    "kind": r.get::<String, _>("kind"),
                    "labelJson": r.get::<Value, _>("label_json"),
                })).collect::<Vec<_>>(),
                "regulatorProfiles": regulators.into_iter().map(|r| json!({
                    "code": r.get::<String, _>("code"),
                    "nameJson": r.get::<Value, _>("name_json"),
                    "status": r.get::<String, _>("status"),
                    "reportTypesJson": r.get::<Value, _>("report_types_json"),
                    "updatedAt": r.get::<DateTime<Utc>, _>("updated_at"),
                })).collect::<Vec<_>>(),
            }))
        },
    ))
}

fn post_calendar_override<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let actor = match AuditActor::from_request(principal, request) {
            Ok(a) => a,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = require_staff_authorities(principal, &["settings:write"]) {
            return error_response(request, e);
        }
        let result = async {
            let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
            let jurisdiction = body
                .get("jurisdiction")
                .and_then(Value::as_str)
                .unwrap_or("LY")
                .trim()
                .to_ascii_uppercase();
            let date_raw = body
                .get("calendarDate")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    ApiError::new(
                        400,
                        "CALENDAR_DATE_REQUIRED",
                        "calendarDate (YYYY-MM-DD) is required",
                    )
                })?;
            let date = NaiveDate::parse_from_str(date_raw.trim(), "%Y-%m-%d").map_err(|_| {
                ApiError::new(
                    400,
                    "CALENDAR_DATE_INVALID",
                    "calendarDate must use YYYY-MM-DD format",
                )
            })?;
            let kind = body
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("HOLIDAY")
                .trim()
                .to_ascii_uppercase();
            if !matches!(
                kind.as_str(),
                "HOLIDAY" | "HALF_DAY" | "WORKDAY_OVERRIDE"
            ) {
                return Err(ApiError::new(
                    400,
                    "CALENDAR_KIND_INVALID",
                    "kind must be HOLIDAY, HALF_DAY, or WORKDAY_OVERRIDE",
                ));
            }
            let label_json = body.get("labelJson").cloned().unwrap_or_else(|| {
                let en = body
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or(kind.as_str());
                json!({ "en": en, "ar": en })
            });

            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            sqlx::query(
                "INSERT INTO business_calendar (jurisdiction, calendar_date, kind, label_json)
                 VALUES ($1, $2, $3, $4::jsonb)
                 ON CONFLICT (jurisdiction, calendar_date) DO UPDATE SET
                    kind = EXCLUDED.kind,
                    label_json = EXCLUDED.label_json",
            )
            .bind(jurisdiction.as_str())
            .bind(date)
            .bind(kind.as_str())
            .bind(label_json.clone())
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;

            write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "BUSINESS_CALENDAR_UPDATED",
                "BusinessCalendar",
                &format!("{jurisdiction}:{date}"),
                json!(null),
                json!({ "jurisdiction": jurisdiction, "calendarDate": date.to_string(), "kind": kind, "labelJson": label_json }),
            )
            .await?;

            tx.commit().await.map_err(database_error)?;
            Ok(json!({
                "jurisdiction": jurisdiction,
                "calendarDate": date.to_string(),
                "kind": kind,
                "labelJson": label_json,
            }))
        }
        .await;
        match result {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

fn put_retry_policy<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let actor = match AuditActor::from_request(principal, request) {
            Ok(a) => a,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = require_staff_authorities(principal, &["settings:write"]) {
            return error_response(request, e);
        }
        let result = async {
            let name = path_segment(
                "/internal/admin/policies/v1/retry/:name",
                request.path(),
                "name",
            )
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ApiError::new(400, "POLICY_NAME_REQUIRED", "Policy name missing"))?;
            let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
            let delays: Vec<i32> = body
                .get("delaysMs")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ApiError::new(
                        400,
                        "DELAYS_MS_REQUIRED",
                        "delaysMs integer array is required",
                    )
                })?
                .iter()
                .filter_map(|v| v.as_i64().and_then(|n| i32::try_from(n.max(100)).ok()))
                .collect();
            if delays.is_empty() {
                return Err(ApiError::new(
                    400,
                    "DELAYS_MS_REQUIRED",
                    "delaysMs must include at least one positive millisecond delay",
                ));
            }
            let jitter_pct = body
                .get("jitterPct")
                .and_then(Value::as_i64)
                .and_then(|v| i16::try_from(v.clamp(0, 50)).ok())
                .unwrap_or(10);
            let max_attempts = body
                .get("maxAttempts")
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v.clamp(1, 20)).ok())
                .unwrap_or(i32::try_from(delays.len()).unwrap_or(1));

            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let next_ver: i32 = sqlx::query_scalar(
                "INSERT INTO retry_policies (name, delays_ms, jitter_pct, max_attempts, version)
                 VALUES ($1, $2, $3, $4, 1)
                 ON CONFLICT (name) DO UPDATE SET
                    delays_ms = EXCLUDED.delays_ms,
                    jitter_pct = EXCLUDED.jitter_pct,
                    max_attempts = EXCLUDED.max_attempts,
                    version = retry_policies.version + 1
                 RETURNING version",
            )
            .bind(name.as_str())
            .bind(&delays)
            .bind(jitter_pct)
            .bind(max_attempts)
            .fetch_one(&mut *tx)
            .await
            .map_err(database_error)?;

            write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "RETRY_POLICY_UPDATED",
                "RetryPolicy",
                &name,
                json!(null),
                json!({
                    "name": name,
                    "delaysMs": delays,
                    "jitterPct": jitter_pct,
                    "maxAttempts": max_attempts,
                    "version": next_ver,
                }),
            )
            .await?;
            tx.commit().await.map_err(database_error)?;

            Ok(json!({
                "name": name,
                "delaysMs": delays,
                "jitterPct": jitter_pct,
                "maxAttempts": max_attempts,
                "version": next_ver,
            }))
        }
        .await;
        match result {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

// -----------------------------------------------------------------------------
// E-F19 Sandbox Reference Sync
// -----------------------------------------------------------------------------

fn get_sandbox_sync<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(run_json(
        request,
        principal,
        &["settings:read", "system:read", "sandbox:read"],
        async {
            let q = Query::parse(request.query_string());
            let limit = q
                .get("limit")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(50)
                .clamp(1, 200);
            let cursor_ts = q
                .get("cursor")
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.naive_utc());

            let rows = sqlx::query(
                "SELECT id, sync_type, actor_id, actor_role, blueprint_revision, summary_json, created_at
                   FROM sandbox_sync_audits
                  WHERE ($1::timestamp IS NULL OR created_at < $1)
                  ORDER BY created_at DESC
                  LIMIT $2",
            )
            .bind(cursor_ts)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;

            let next_cursor = rows.last().map(|r| {
                r.get::<chrono::NaiveDateTime, _>("created_at")
                    .and_utc()
                    .to_rfc3339()
            });
            let audits: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<String, _>("id"),
                        "syncType": r.get::<String, _>("sync_type"),
                        "actorId": r.get::<Option<Uuid>, _>("actor_id").map(|u| u.to_string()),
                        "actorRole": r.get::<Option<String>, _>("actor_role"),
                        "blueprintRevision": r.get::<i32, _>("blueprint_revision"),
                        "summary": r.get::<Value, _>("summary_json"),
                        "createdAt": r.get::<chrono::NaiveDateTime, _>("created_at").and_utc(),
                    })
                })
                .collect();

            Ok(json!({
                "executionPlane": state.config.execution_plane.as_str(),
                "safeTables": SANDBOX_SYNC_SAFE_TABLES,
                "forbiddenTables": SANDBOX_SYNC_FORBIDDEN_TABLES,
                "audits": audits,
                "nextCursor": next_cursor,
            }))
        },
    ))
}

fn post_sandbox_sync<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let actor = match AuditActor::from_request(principal, request) {
            Ok(a) => a,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = require_staff_authorities(
            principal,
            &["settings:write", "system:write", "sandbox:write"],
        ) {
            return error_response(request, e);
        }
        let result = async {
            let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
            let dry_run = body.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
            let requested: Vec<String> = body
                .get("tables")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim().to_owned())
                        .collect()
                })
                .unwrap_or_default();
            if requested.iter().any(|table| table == "gateways") {
                return Err(ApiError::new(
                    400,
                    "SANDBOX_SYNC_SEMANTIC_EXCLUDED",
                    "gateways are immutable provider classification data and are never raw-copied from Live; Sandbox providers are provisioned by `core-rs seed sandbox-providers`",
                ));
            }
            let req_refs: Vec<&str> = requested
                .iter()
                .map(String::as_str)
                .filter(|table| *table != "gateways")
                .collect();
            let plan = plan_sandbox_sync(&req_refs, dry_run);

            if !plan.rejected_tables.is_empty() {
                return Err(ApiError::new(
                    400,
                    "SANDBOX_SYNC_FORBIDDEN_TABLE",
                    format!(
                        "Refused to sync protected/PII/ledger tables: {}",
                        plan.rejected_tables.join(", ")
                    ),
                )
                .with_details(json!({ "rejectedTables": plan.rejected_tables })));
            }

            ensure_evolution_seeded(&state.pools.main).await?;
            let mut synced_counts = Map::new();
            let allowed_set: BTreeSet<&str> =
                plan.allowed_tables.iter().map(String::as_str).collect();

            for table in SANDBOX_SYNC_SAFE_TABLES {
                if allowed_set.contains(table) {
                    let count: i64 = match table {
                        "currencies" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"currencies\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "config_definitions" => sqlx::query_scalar(
                            "SELECT count(*)::bigint FROM \"config_definitions\"",
                        )
                        .fetch_one(&state.pools.main)
                        .await
                        .unwrap_or(0),
                        "worker_controls" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"worker_controls\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "feature_flags" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"feature_flags\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "retry_policies" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"retry_policies\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "sla_policies" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"sla_policies\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "case_types" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"case_types\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "aml_policies" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"aml_policies\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "jurisdictions" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"jurisdictions\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "business_calendar" => {
                            sqlx::query_scalar("SELECT count(*)::bigint FROM \"business_calendar\"")
                                .fetch_one(&state.pools.main)
                                .await
                                .unwrap_or(0)
                        }
                        "regulator_profiles" => sqlx::query_scalar(
                            "SELECT count(*)::bigint FROM \"regulator_profiles\"",
                        )
                        .fetch_one(&state.pools.main)
                        .await
                        .unwrap_or(0),
                        _ => 0,
                    };
                    synced_counts.insert(table.to_owned(), Value::from(count));
                }
            }

            let audit_id = pg_types::new_v7().to_string();
            let summary = json!({
                "plan": plan,
                "rowCounts": Value::Object(synced_counts),
            });
            if !dry_run {
                let mut tx = state.pools.main.begin().await.map_err(database_error)?;
                sqlx::query(
                    "INSERT INTO sandbox_sync_audits (
                        id, sync_type, actor_id, actor_role, blueprint_revision, summary_json
                     ) VALUES ($1, 'REFERENCE_SYNC', $2::uuid, $3, 1, $4::jsonb)",
                )
                .bind(audit_id.as_str())
                .bind(actor.id)
                .bind(actor.role.as_str())
                .bind(summary.clone())
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;

                write_audit_on(
                    &mut tx,
                    &actor,
                    state.pools.audit.is_some(),
                    "SANDBOX_REFERENCE_SYNCED",
                    "SandboxSync",
                    &audit_id,
                    json!(null),
                    summary.clone(),
                )
                .await?;
                tx.commit().await.map_err(database_error)?;
            }

            Ok(json!({
                "auditId": if dry_run { Value::Null } else { Value::String(audit_id) },
                "dryRun": dry_run,
                "plan": plan,
                "rowCounts": summary["rowCounts"],
                "note": "provider gateways are excluded from raw sync (use `pgctl sandbox sync --execute` on the Sandbox database for audited semantic reference copies)",
            }))
        }
        .await;
        match result {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_seeded_worker_control_matches_a_runtime_worker_name() {
        // The seed must use the names the runtime matches; a friendly slug would make every
        // hot-reload edit inert (the original defect).
        let mut names: Vec<&str> = WORKER_DEFAULTS.iter().map(|(name, ..)| *name).collect();
        let seeded = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), seeded, "no worker is seeded twice");
        assert_eq!(seeded, 29, "17 base + 7 compliance + 5 lifecycle workers");
        for expected in [
            "OutboxRelayWorker",
            "LedgerCheckpoint",
            "LedgerInvariant",
            "ExpirySweeper",
            "Poll",
            "MerchantWebhookWorker",
            "AmlMonitoringWorker",
            "BackgroundJobWorker",
            "OutboxNotificationWorker",
        ] {
            assert!(
                WORKER_DEFAULTS.iter().any(|(name, ..)| *name == expected),
                "{expected} is not seeded"
            );
        }
        // No row is seeded under a legacy slug.
        for (slug, _) in LEGACY_WORKER_CONTROL_NAMES {
            assert!(
                !WORKER_DEFAULTS.iter().any(|(name, ..)| name == slug),
                "{slug} must be migrated, not seeded"
            );
        }
    }

    #[test]
    fn the_legacy_slugs_resolve_to_their_runtime_worker() {
        for (slug, worker) in LEGACY_WORKER_CONTROL_NAMES {
            assert_eq!(canonical_worker_name(slug), Some(*worker), "{slug}");
            assert_eq!(canonical_worker_name(worker), Some(*worker));
            assert!(
                WORKER_DEFAULTS.iter().any(|(name, ..)| name == worker),
                "{worker} is not seeded"
            );
        }
        assert_eq!(
            canonical_worker_name("outbox-relay"),
            Some("OutboxRelayWorker")
        );
        assert_eq!(
            canonical_worker_name("MerchantWebhookWorker"),
            Some("MerchantWebhookWorker")
        );
        assert_eq!(canonical_worker_name("not-a-worker"), None);
        // Every money-critical name is seeded and canonical.
        for worker in pg_config::MONEY_CRITICAL_WORKERS {
            assert_eq!(canonical_worker_name(worker), Some(worker));
        }
    }

    #[test]
    fn the_history_cursor_round_trips_the_whole_tuple() {
        let id = Uuid::nil();
        let cursor = format!("v7|2026-12-02T10:11:12+00:00|{id}");
        let (version, created, parsed_id) = parse_history_cursor(&cursor);
        assert_eq!(version, Some(7));
        assert_eq!(
            created,
            Some(
                DateTime::parse_from_rfc3339("2026-12-02T10:11:12+00:00")
                    .expect("instant")
                    .naive_utc()
            )
        );
        assert_eq!(parsed_id, Some(id));
    }

    #[test]
    fn a_legacy_timestamp_cursor_still_parses() {
        let (version, created, id) = parse_history_cursor("2026-12-02T10:11:12+00:00");
        assert_eq!(version, None, "a bare timestamp filters on created_at only");
        assert!(created.is_some());
        assert_eq!(id, None);
        // Garbage degrades to "no cursor" instead of an error page.
        assert_eq!(parse_history_cursor("nonsense"), (None, None, None));
    }

    #[test]
    fn the_next_cursor_is_only_emitted_for_a_full_page() {
        // A page shorter than the limit is the last page: no cursor is returned.
        assert_eq!(history_next_cursor(&[], 100), None);
    }
}
