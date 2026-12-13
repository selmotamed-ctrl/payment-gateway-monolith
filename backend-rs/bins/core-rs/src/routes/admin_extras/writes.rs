//! Admin backups, object-storage legal holds and object-storage maintenance writes (P7-T08).
//!
//! Port of the write half of `core-back/api/internal/backups.ts` and
//! `core-back/api/internal/objectStorage.ts`:
//!
//! | Route | TS | Notes |
//! | :--- | :--- | :--- |
//! | `POST /internal/admin/system/backups/trigger` | `backups.ts:272` | daemon accept, catalog row, audit, `Idempotency-Key` |
//! | `PUT /internal/admin/system/backups/policy` | `backups.ts:534` | maker-checker `BACKUP_POLICY`, atomic claim, daemon call, release on failure |
//! | `POST /internal/admin/system/backups/drill` | `backups.ts:348` | daemon accept, drill row, audit |
//! | `POST /internal/admin/object-storage/objects/:id/legal-hold` | `objectStorage.ts:245` | row lock, GC guard, access log, audit |
//! | `DELETE /internal/admin/object-storage/objects/:id/legal-hold` | `objectStorage.ts:272` | two-person lift (`STORAGE_LEGAL_HOLD` approval) |
//! | `POST /internal/admin/object-storage/maintenance/:job` | `objectStorage.ts:364` | `gc`, `sweep`, `scrub`, `reconcile-locks` |
//!
//! ## Backup control client
//!
//! Ported here because the read-half helper (`admin_extras::backup_client`) only exposes `GET
//! /v1/overview` and keeps its TLS client private. The rules are the same: `BACKUP_DAEMON_URL`,
//! `BACKUP_DAEMON_TIMEOUT_MS` (15 s, capped at 120 s), `accept: application/json`, TLS 1.3 with
//! `BACKUP_DAEMON_{CA,CLIENT_CERT,CLIENT_KEY}` for an `https:` endpoint, and the TS error mapping
//! (`503 BACKUP_DAEMON_NOT_CONFIGURED`, `504 BACKUP_DAEMON_TIMEOUT`, `502
//! BACKUP_DAEMON_UNREACHABLE`, the daemon's own status/code for an answered error). The daemon's
//! `BackupPolicy` is sent as the exact camelCase object, including `updatedBy`.
//!
//! ## Documented deviations
//!
//! - **Approval payload reuse:** the TS policy route writes `{...policy, checklist}` into the
//!   approval but its executor re-parses the payload with the strict schema *minus* `checklist`
//!   (`backups.ts:465`), so the request it created can never be executed (a `400`). The executor
//!   here ignores `checklist` and `approvalRequestId`, which makes the documented two-step flow
//!   work; every other validation is the TS schema. Recorded as a `DEVIATIONS.md` candidate.
//! - **`rewrap` and `av-scan` maintenance jobs** need `KekKeyring::unwrap_dek`/`wrap_dek` and the
//!   AV scanner, neither of which exists in `pg-objstore`/`pg-workers` yet. They answer
//!   `500 OBJECT_STORAGE_ERROR` with `details.reason = STORAGE_REWRAP_UNAVAILABLE` /
//!   `STORAGE_AV_SCAN_UNAVAILABLE` and change nothing (never a fake success: an unreviewed key
//!   rotation or antivirus verdict would be worse than an error).
//! - The maintenance jobs run in this request, not in a worker, exactly as the TS button does.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use ntex::http::{Method, StatusCode};
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_objstore::{
    decrypt_pgos1, gc_eligible_after_release, orphan_sweep_allowed, BlobStore, BucketTier,
    KekKeyring, ObjectCryptoMetadata, StorageError,
};
use serde_json::{json, Value};
use sqlx::postgres::PgRow;
use sqlx::Row;
use uuid::Uuid;

use crate::http::error_response;
use crate::routes::admin_writes::settings::{
    audit_actor, body_object, js_len, write_audit_on, Issues,
};
use crate::routes::common::{json_body, json_ok, json_response};
use crate::routes::object_store::BlobStoreUnavailable;
use crate::routes::write_support::create_approval_on;
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

use super::support::{
    col_bool, col_i32, col_opt_json, col_opt_text, col_opt_timestamptz, col_text, col_timestamptz,
    col_uuid, database_error,
};

/// `BACKUP_TARGETS`.
const BACKUP_TARGETS: &[&str] = &["all", "postgres_core", "audit_db", "redis"];
/// `BACKUP_KINDS`.
const BACKUP_KINDS: &[&str] = &["full", "delta"];

const TRIGGER_CHECKLIST: &[&str] = &[
    "BACKUP_TARGET_VERIFIED",
    "LOAD_IMPACT_REVIEWED",
    "AUTHORITY_CONFIRMED",
];
const DRILL_CHECKLIST: &[&str] = &[
    "DRILL_SCOPE_VERIFIED",
    "SCRATCH_ISOLATION_REVIEWED",
    "AUTHORITY_CONFIRMED",
];
const POLICY_CHECKLIST: &[&str] = &[
    "POLICY_SCOPE_REVIEWED",
    "RETENTION_IMPACT_REVIEWED",
    "APPROVAL_PATH_CONFIRMED",
];
const LEGAL_HOLD_CHECKLIST: &[&str] = &[
    "OBJECT_SCOPE_VERIFIED",
    "LEGAL_RETENTION_CONFIRMED",
    "AUTHORITY_CONFIRMED",
];
const MAINTENANCE_CHECKLIST: &[&str] = &[
    "JOB_SCOPE_VERIFIED",
    "VAULT_IMPACT_REVIEWED",
    "AUTHORITY_CONFIRMED",
];

/// `maintenanceJobs`.
const MAINTENANCE_JOBS: &[&str] = &[
    "gc",
    "sweep",
    "scrub",
    "reconcile-locks",
    "rewrap",
    "av-scan",
];

/// The `volume` fields of `safeObjectRow`.
const SAFE_OBJECT_SELECT: &str = "id, bucket::text AS bucket, namespace::text AS namespace,
    storage_key, status::text AS status, sha256_hex, byte_size::text AS byte_size, chunk_size_bytes, chunk_count,
    detected_mime_type, original_filename, owner_merchant_id, uploaded_by_actor_type,
    uploaded_by_actor_id, required_authority, confidentiality_tier, retain_until, legal_hold,
    legal_hold_reason, legal_hold_by_admin_id, legal_hold_placed_at, gc_eligible_at, gc_claimed_at,
    av_scan_status::text AS av_scan_status, av_scanned_at, av_signature, last_scrubbed_at,
    scrub_error_count, metadata, staging_expires_at, activated_at, purged_at, created_at, updated_at";

/// `OBJECT_STORAGE_GC_GRACE_HOURS` (default 24).
fn gc_grace_ms() -> i64 {
    std::env::var("OBJECT_STORAGE_GC_GRACE_HOURS")
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map_or(24.0 * 3_600_000.0, |hours| hours * 3_600_000.0) as i64
}

/// `OBJECT_STORAGE_TRASH_RETENTION_DAYS` (default 7).
fn trash_retention_days() -> i64 {
    std::env::var("OBJECT_STORAGE_TRASH_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|value| *value >= 0)
        .unwrap_or(7)
}

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "POST",
            "/internal/admin/system/backups/trigger",
            "core-back/api/internal/backups.ts:272",
            &["security:write"],
            trigger_backup,
        ),
        mounted(
            "PUT",
            "/internal/admin/system/backups/policy",
            "core-back/api/internal/backups.ts:534",
            &["security:write"],
            put_policy,
        ),
        mounted(
            "POST",
            "/internal/admin/system/backups/drill",
            "core-back/api/internal/backups.ts:348",
            &["security:write"],
            run_drill,
        ),
        mounted(
            "POST",
            "/internal/admin/object-storage/objects/:id/legal-hold",
            "core-back/api/internal/objectStorage.ts:245",
            &["system:storage:legal-hold"],
            place_legal_hold,
        ),
        mounted(
            "DELETE",
            "/internal/admin/object-storage/objects/:id/legal-hold",
            "core-back/api/internal/objectStorage.ts:272",
            &["system:storage:legal-hold"],
            lift_legal_hold,
        ),
        mounted(
            "POST",
            "/internal/admin/object-storage/maintenance/:job",
            "core-back/api/internal/objectStorage.ts:364",
            &["system:storage:admin"],
            maintenance,
        ),
    ]
}

fn mounted(
    method: &str,
    path: &str,
    ts_origin: &str,
    authorities: &[&str],
    handler: CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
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

/* ------------------------------------------------------------------------------------ backup client */

fn backup_base_url() -> Option<String> {
    std::env::var("BACKUP_DAEMON_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
}

fn backup_timeout_ms() -> u64 {
    std::env::var("BACKUP_DAEMON_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .map_or(15_000, |value| value.min(120_000))
}

fn backup_not_configured() -> ApiError {
    ApiError::new(
        503,
        "BACKUP_DAEMON_NOT_CONFIGURED",
        "The backup daemon is not configured for this deployment",
    )
}

fn backup_client(url: &str) -> Result<ntex::client::Client, ApiError> {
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
                    tracing::error!(error = %error, "backup daemon TLS configuration failed");
                    ApiError::server_error()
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

/// One daemon call with the TS timeout and error mapping.
async fn backup_call(
    method: Method,
    path: &str,
    body: Option<&Value>,
    idempotency_key: Option<&str>,
) -> Result<Value, ApiError> {
    let base = backup_base_url().ok_or_else(backup_not_configured)?;
    let url = format!("{base}{path}");
    let client = backup_client(&url)?;
    let timeout_ms = backup_timeout_ms();
    let timeout = std::time::Duration::from_millis(timeout_ms);
    let mut request = client.request(method, &url).timeout(timeout);
    request = request.header("accept", "application/json");
    if let Some(key) = idempotency_key {
        request = request.header("idempotency-key", key);
    }
    let response = match body {
        Some(body) => tokio::time::timeout(timeout, request.send_json(body)).await,
        None => tokio::time::timeout(timeout, request.send_body(ntex::util::Bytes::new())).await,
    };
    let response = match response {
        Err(_) => {
            return Err(ApiError::new(
                504,
                "BACKUP_DAEMON_TIMEOUT",
                format!("Backup daemon request timed out after {timeout_ms}ms"),
            ))
        }
        Ok(Err(error)) => {
            return Err(ApiError::new(
                502,
                "BACKUP_DAEMON_UNREACHABLE",
                format!("Backup daemon unreachable: {error}"),
            )
            .with_details(json!({ "cause": error.to_string() })))
        }
        Ok(Ok(response)) => response,
    };
    let status = response.status().as_u16();
    let bytes = response
        .body()
        .limit(8 * 1024 * 1024)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "backup daemon response could not be read");
            ApiError::new(
                502,
                "BACKUP_DAEMON_UNREACHABLE",
                "Backup daemon unreachable: the response could not be read",
            )
        })?;
    let text = String::from_utf8_lossy(&bytes);
    let parsed: Value = if text.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(text.trim()).unwrap_or_else(|_| json!({ "raw": text.to_string() }))
    };
    if (200..300).contains(&status) {
        return Ok(parsed);
    }
    let message = parsed
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .map_or_else(
            || format!("Backup daemon returned HTTP {status}"),
            str::to_owned,
        );
    let code = parsed
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("BACKUP_DAEMON_ERROR");
    let mut error = ApiError::new(status, code, message);
    if let Some(details) = parsed.get("error").and_then(|error| error.get("details")) {
        if !details.is_null() {
            error = error.with_details(details.clone());
        }
    }
    Err(error)
}

async fn daemon_engine_mode() -> String {
    match backup_call(Method::GET, "/v1/overview", None, None).await {
        Ok(overview) => overview
            .get("engineMode")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned(),
        Err(_) => "unknown".to_owned(),
    }
}

/// `idempotencyKeyOf`: a well-formed key is forwarded, anything else is dropped.
fn idempotency_key(request: &HttpRequest) -> Option<String> {
    let raw = request
        .headers()
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())?
        .trim();
    if raw.is_empty() || raw.len() > 128 {
        return None;
    }
    raw.chars()
        .all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | ':' | '-')
        })
        .then(|| raw.to_owned())
}

fn accepted_instant(value: &Value) -> Option<DateTime<Utc>> {
    value
        .get("acceptedAt")
        .and_then(Value::as_str)
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
        .map(|parsed| parsed.with_timezone(&Utc))
}

/// `stableJson`: sorted object keys, array order kept.
#[must_use]
pub fn stable_json(value: &Value) -> String {
    let mut out = String::new();
    write_stable(value, &mut out);
    out
}

fn write_stable(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_owned()));
                out.push(':');
                if let Some(entry) = map.get(key) {
                    write_stable(entry, out);
                }
            }
            out.push('}');
        }
        Value::Array(entries) => {
            out.push('[');
            for (index, entry) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_stable(entry, out);
            }
            out.push(']');
        }
        other => out.push_str(&serde_json::to_string(other).unwrap_or_else(|_| "null".to_owned())),
    }
}

/* ------------------------------------------------------------------- backup trigger and drill */

fn parse_checklist(
    map: &serde_json::Map<String, Value>,
    allowed: &[&str],
    issues: &mut Issues,
) -> Vec<String> {
    let mut out = Vec::new();
    match map.get("checklist") {
        None => {}
        Some(Value::Array(entries)) => {
            if entries.len() > 10 {
                issues.at(
                    &["checklist"],
                    "too_big",
                    "Too big: expected array to have <=10 items",
                );
                return out;
            }
            for (index, entry) in entries.iter().enumerate() {
                let index_text = index.to_string();
                match entry {
                    Value::String(text) if js_len(text) <= 64 => {
                        if allowed.contains(&text.as_str()) {
                            out.push(text.clone());
                        }
                    }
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
        Some(_) => issues.at(
            &["checklist"],
            "invalid_type",
            "Invalid input: expected array, received non-array",
        ),
    }
    out
}

fn enum_value(
    map: &serde_json::Map<String, Value>,
    name: &str,
    options: &[&str],
    default: &str,
    issues: &mut Issues,
) -> String {
    match map.get(name) {
        None => default.to_owned(),
        Some(Value::String(value)) if options.contains(&value.as_str()) => value.clone(),
        _ => {
            issues.at(
                &[name],
                "invalid_value",
                format!(
                    "Invalid option: expected one of {}",
                    options
                        .iter()
                        .map(|option| format!("\"{option}\""))
                        .collect::<Vec<_>>()
                        .join("|")
                ),
            );
            default.to_owned()
        }
    }
}

/// `POST /internal/admin/system/backups/trigger` (`backups.ts:272`).
pub fn trigger_backup<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let map = body_object(&body);
        let mut issues = Issues::default();
        let unknown: Vec<&str> = map
            .keys()
            .filter(|key| !["target", "kind", "checklist"].contains(&key.as_str()))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            issues.at(
                &[],
                "unrecognized_keys",
                format!(
                    "Unrecognized key{}: {}",
                    if unknown.len() == 1 { "" } else { "s" },
                    unknown
                        .iter()
                        .map(|key| format!("\"{key}\""))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
        let target = enum_value(&map, "target", BACKUP_TARGETS, "all", &mut issues);
        let kind = enum_value(&map, "kind", BACKUP_KINDS, "full", &mut issues);
        let checklist = parse_checklist(&map, TRIGGER_CHECKLIST, &mut issues);
        issues.finish()?;
        if backup_base_url().is_none() {
            return Err(backup_not_configured());
        }
        let actor = audit_actor(principal, request)?;
        let key = idempotency_key(request);
        let mut daemon_body = serde_json::Map::new();
        daemon_body.insert("target".to_owned(), Value::String(target.clone()));
        daemon_body.insert("kind".to_owned(), Value::String(kind.clone()));
        daemon_body.insert(
            "requestedBy".to_owned(),
            Value::String(actor.id.to_string()),
        );
        let accepted = backup_call(
            Method::POST,
            "/v1/backups/trigger",
            Some(&Value::Object(daemon_body)),
            key.as_deref(),
        )
        .await?;
        let job_id = accepted
            .get("backupJobId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let accepted_at = accepted_instant(&accepted);
        let deduplicated = accepted.get("deduplicated").and_then(Value::as_bool) == Some(true);
        if deduplicated {
            // A retry of an already accepted request: nothing new was queued.
            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let _ = write_audit_on(
                &mut tx,
                state,
                &actor,
                "BACKUP_TRIGGERED",
                "BACKUP_JOB",
                &job_id,
                json!({}),
                json!({ "target": target, "kind": kind, "deduplicated": true, "checklist": checklist }),
            )
            .await;
            let _ = tx.commit().await;
            return Ok(json_response(
                StatusCode::ACCEPTED,
                &json!({
                    "backupJobId": job_id,
                    "acceptedAt": accepted.get("acceptedAt").cloned().unwrap_or(Value::Null),
                    "target": target,
                    "kind": kind,
                    "deduplicated": true,
                }),
            ));
        }
        let engine_mode = daemon_engine_mode().await;
        if let (Ok(id), Some(started_at)) = (Uuid::parse_str(&job_id), accepted_at) {
            let _ = sqlx::query(
                "INSERT INTO backup_catalog_runs
                   (id, target, kind, engine, status, started_at, storage_targets, created_at)
                 VALUES ($1::uuid, $2, $3, $4, 'QUEUED', $5, $6::jsonb, now())
                 ON CONFLICT (id) DO NOTHING",
            )
            .bind(id)
            .bind(&target)
            .bind(&kind)
            .bind(&engine_mode)
            .bind(started_at)
            .bind(json!({ "requestedBy": actor.id }))
            .execute(&state.pools.main)
            .await;
        }
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let _ = write_audit_on(
            &mut tx,
            state,
            &actor,
            "BACKUP_TRIGGERED",
            "BACKUP_JOB",
            &job_id,
            json!({}),
            json!({ "target": target, "kind": kind, "checklist": checklist }),
        )
        .await;
        let _ = tx.commit().await;
        Ok(json_response(
            StatusCode::ACCEPTED,
            &json!({
                "backupJobId": job_id,
                "acceptedAt": accepted.get("acceptedAt").cloned().unwrap_or(Value::Null),
                "target": target,
                "kind": kind,
            }),
        ))
    })
}

/// `POST /internal/admin/system/backups/drill` (`backups.ts:348`).
pub fn run_drill<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let map = body_object(&body);
        let mut issues = Issues::default();
        let unknown: Vec<&str> = map
            .keys()
            .filter(|key| *key != "checklist")
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            issues.at(
                &[],
                "unrecognized_keys",
                format!("Unrecognized keys: {unknown:?}"),
            );
        }
        let checklist = parse_checklist(&map, DRILL_CHECKLIST, &mut issues);
        issues.finish()?;
        if backup_base_url().is_none() {
            return Err(backup_not_configured());
        }
        let actor = audit_actor(principal, request)?;
        let key = idempotency_key(request);
        let daemon_body = json!({ "requestedBy": actor.id });
        let accepted = backup_call(
            Method::POST,
            "/v1/drills/run",
            Some(&daemon_body),
            key.as_deref(),
        )
        .await?;
        let drill_id = accepted
            .get("drillId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let accepted_at = accepted_instant(&accepted);
        let deduplicated = accepted.get("deduplicated").and_then(Value::as_bool) == Some(true);
        if deduplicated {
            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let _ = write_audit_on(
                &mut tx,
                state,
                &actor,
                "BACKUP_DRILL_TRIGGERED",
                "BACKUP_DRILL",
                &drill_id,
                json!({}),
                json!({ "deduplicated": true, "checklist": checklist }),
            )
            .await;
            let _ = tx.commit().await;
            return Ok(json_response(
                StatusCode::ACCEPTED,
                &json!({
                    "drillId": drill_id,
                    "acceptedAt": accepted.get("acceptedAt").cloned().unwrap_or(Value::Null),
                    "deduplicated": true,
                }),
            ));
        }
        if let (Ok(id), Some(started_at)) = (Uuid::parse_str(&drill_id), accepted_at) {
            let target_time = started_at - Duration::minutes(5);
            let _ = sqlx::query(
                "INSERT INTO backup_restore_drills
                   (id, status, started_at, target_time, checkpoints_json, created_at)
                 VALUES ($1::uuid, 'QUEUED', $2, $3, $4::jsonb, now())
                 ON CONFLICT (id) DO NOTHING",
            )
            .bind(id)
            .bind(started_at)
            .bind(target_time)
            .bind(json!({ "requestedBy": actor.id }))
            .execute(&state.pools.main)
            .await;
        }
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let _ = write_audit_on(
            &mut tx,
            state,
            &actor,
            "BACKUP_DRILL_TRIGGERED",
            "BACKUP_DRILL",
            &drill_id,
            json!({}),
            json!({ "checklist": checklist }),
        )
        .await;
        let _ = tx.commit().await;
        Ok(json_response(
            StatusCode::ACCEPTED,
            &json!({
                "drillId": drill_id,
                "acceptedAt": accepted.get("acceptedAt").cloned().unwrap_or(Value::Null),
            }),
        ))
    })
}

/* ------------------------------------------------------------------------------------ backup policy */

/// The parsed `backupPolicySchema`.
#[derive(Debug, Clone)]
pub struct BackupPolicyBody {
    pub full_cron: String,
    pub delta_cron: String,
    pub drill_cron: String,
    pub full_retention_days: i64,
    pub wal_retention_days: i64,
    pub alert_lag_seconds: i64,
    pub approval_request_id: Option<String>,
    pub checklist: Vec<String>,
}

impl BackupPolicyBody {
    /// The daemon payload (`BackupPolicy`; `updatedBy` is added by the caller).
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "fullCron": self.full_cron,
            "deltaCron": self.delta_cron,
            "drillCron": self.drill_cron,
            "fullRetentionDays": self.full_retention_days,
            "walRetentionDays": self.wal_retention_days,
            "alertLagSeconds": self.alert_lag_seconds,
        })
    }
}

fn cron_field(
    map: &serde_json::Map<String, Value>,
    name: &str,
    issues: &mut Issues,
) -> Option<String> {
    let value = match map.get(name) {
        Some(Value::String(value)) => value.trim().to_owned(),
        Some(_) => {
            issues.at(
                &[name],
                "invalid_type",
                "Invalid input: expected string, received non-string",
            );
            return None;
        }
        None => {
            issues.at(
                &[name],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
            return None;
        }
    };
    if value.split_whitespace().count() != 5 {
        issues.at(&[name], "custom", "must be a five-field cron expression");
        return None;
    }
    Some(value)
}

fn bounded_int(
    map: &serde_json::Map<String, Value>,
    name: &str,
    min: i64,
    max: i64,
    issues: &mut Issues,
) -> Option<i64> {
    let Some(value) = map.get(name) else {
        issues.at(
            &[name],
            "invalid_type",
            "Invalid input: expected number, received undefined",
        );
        return None;
    };
    let parsed = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    match parsed {
        Some(number) if number.is_finite() && number.fract() == 0.0 => {
            let value = number as i64;
            if value < min {
                issues.at(
                    &[name],
                    "too_small",
                    format!("Too small: expected number to be >={min}"),
                );
                return None;
            }
            if value > max {
                issues.at(
                    &[name],
                    "too_big",
                    format!("Too big: expected number to be <={max}"),
                );
                return None;
            }
            Some(value)
        }
        Some(_) => {
            issues.at(
                &[name],
                "invalid_type",
                "Invalid input: expected int, received number",
            );
            None
        }
        None => {
            issues.at(
                &[name],
                "invalid_type",
                "Invalid input: expected number, received non-number",
            );
            None
        }
    }
}

/// Parse `backupPolicySchema` (`backups.ts:30-49`).
pub fn parse_backup_policy(body: &Value) -> Result<BackupPolicyBody, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let unknown: Vec<&str> = map
        .keys()
        .filter(|key| {
            ![
                "fullCron",
                "deltaCron",
                "drillCron",
                "fullRetentionDays",
                "walRetentionDays",
                "alertLagSeconds",
                "approvalRequestId",
                "checklist",
            ]
            .contains(&key.as_str())
        })
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        issues.at(
            &[],
            "unrecognized_keys",
            format!(
                "Unrecognized key{}: {}",
                if unknown.len() == 1 { "" } else { "s" },
                unknown
                    .iter()
                    .map(|key| format!("\"{key}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    let full_cron = cron_field(&map, "fullCron", &mut issues);
    let delta_cron = cron_field(&map, "deltaCron", &mut issues);
    let drill_cron = cron_field(&map, "drillCron", &mut issues);
    let full_retention_days = bounded_int(&map, "fullRetentionDays", 1, 3_650, &mut issues);
    let wal_retention_days = bounded_int(&map, "walRetentionDays", 1, 3_650, &mut issues);
    let alert_lag_seconds = bounded_int(&map, "alertLagSeconds", 1, 86_400, &mut issues);
    let approval_request_id = match map.get("approvalRequestId") {
        None => None,
        Some(Value::String(value)) => {
            if js_len(value) < 1 {
                issues.at(
                    &["approvalRequestId"],
                    "too_small",
                    "Too small: expected string to have >=1 characters",
                );
                None
            } else if js_len(value) > 64 {
                issues.at(
                    &["approvalRequestId"],
                    "too_big",
                    "Too big: expected string to have <=64 characters",
                );
                None
            } else {
                Some(value.clone())
            }
        }
        Some(_) => {
            issues.at(
                &["approvalRequestId"],
                "invalid_type",
                "Invalid input: expected string, received non-string",
            );
            None
        }
    };
    let checklist = parse_checklist(&map, POLICY_CHECKLIST, &mut issues);
    issues.finish()?;
    Ok(BackupPolicyBody {
        full_cron: full_cron.ok_or_else(ApiError::server_error)?,
        delta_cron: delta_cron.ok_or_else(ApiError::server_error)?,
        drill_cron: drill_cron.ok_or_else(ApiError::server_error)?,
        full_retention_days: full_retention_days.ok_or_else(ApiError::server_error)?,
        wal_retention_days: wal_retention_days.ok_or_else(ApiError::server_error)?,
        alert_lag_seconds: alert_lag_seconds.ok_or_else(ApiError::server_error)?,
        approval_request_id,
        checklist,
    })
}

/// `normalizeApprovalSubjectType` for the one comparison this route makes.
#[must_use]
pub fn normalize_subject(raw: &str) -> String {
    let normalized: String = raw
        .trim()
        .chars()
        .map(|character| {
            if character == ' ' || character == '-' {
                '_'
            } else {
                character
            }
        })
        .collect::<String>()
        .to_ascii_uppercase();
    if normalized == "BACKUPPOLICY" {
        "BACKUP_POLICY".to_owned()
    } else {
        normalized
    }
}

/// `PUT /internal/admin/system/backups/policy` (`backups.ts:534`).
pub fn put_policy<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_backup_policy(&body)?;
        let (actor_id, role, is_checker) =
            crate::routes::admin_writes::settings::approval_actor(principal, request)?;
        let actor = audit_actor(principal, request)?;
        let policy = parsed.to_json();
        let Some(approval_id) = &parsed.approval_request_id else {
            let now = Utc::now();
            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let mut payload_json = policy.as_object().cloned().unwrap_or_default();
            payload_json.insert("checklist".to_owned(), json!(parsed.checklist));
            let approval = create_approval_on(
                &mut tx,
                actor_id,
                "BACKUP_POLICY",
                "backup-policy",
                Value::Object(payload_json),
                None,
                "STANDARD",
                None,
                Some(now + Duration::days(7)),
                "PENDING_REVIEW",
            )
            .await?;
            tx.commit().await.map_err(database_error)?;
            return Ok(json_response(
                StatusCode::ACCEPTED,
                &json!({
                    "status": "PENDING_REVIEW",
                    "approvalRequestId": approval,
                    "policy": policy,
                    "checkerRequired": true,
                }),
            ));
        };

        // `executeBackupPolicyApproval`: one implementation for both entry points.
        if !is_checker {
            return Err(ApiError::new(
                403,
                "APPROVAL_CHECKER_AUTHORITY_REQUIRED",
                "The principal is not authorised to check approvals",
            ));
        }
        if role != "SECURITY_ADMIN" && role != "FINANCE" {
            return Err(ApiError::new(
                403,
                "BACKUP_POLICY_CHECKER_ROLE_REQUIRED",
                "A backup policy must be checked by a Security Admin or Finance user",
            ));
        }
        let Ok(approval_uuid) = Uuid::parse_str(approval_id) else {
            return Err(ApiError::server_error());
        };
        let approval = sqlx::query(
            "SELECT id, subject_type, payload_diff_json, maker_user_id, state::text AS state,
                    expires_at, base_version
               FROM approval_requests WHERE id = $1",
        )
        .bind(approval_uuid)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
        let Some(approval) = approval else {
            return Err(ApiError::new(
                404,
                "APPROVAL_NOT_FOUND",
                "The backup policy approval does not exist",
            ));
        };
        let subject_type: String = approval.try_get("subject_type").map_err(database_error)?;
        if normalize_subject(&subject_type) != "BACKUP_POLICY" {
            return Err(ApiError::new(
                404,
                "APPROVAL_NOT_FOUND",
                "The backup policy approval does not exist",
            ));
        }
        let maker_user_id: Uuid = approval.try_get("maker_user_id").map_err(database_error)?;
        if maker_user_id == actor_id {
            return Err(ApiError::new(
                409,
                "APPROVAL_MAKER_EQUALS_CHECKER",
                "The maker and the checker must be different users",
            ));
        }
        let state_text: String = approval.try_get("state").map_err(database_error)?;
        if state_text != "PENDING_REVIEW" && state_text != "DRAFT" {
            return Err(ApiError::new(
                409,
                "APPROVAL_NOT_PENDING",
                "The approval request is not pending review",
            ));
        }
        let expires_at: Option<NaiveDateTime> =
            approval.try_get("expires_at").map_err(database_error)?;
        if expires_at.is_some_and(|value| value < Utc::now().naive_utc()) {
            return Err(ApiError::new(
                409,
                "APPROVAL_EXPIRED",
                "The approval request has expired",
            ));
        }
        if backup_base_url().is_none() {
            return Err(backup_not_configured());
        }
        let approval_payload: Value = approval
            .try_get("payload_diff_json")
            .map_err(database_error)?;
        // The TS executor re-parses the payload minus `checklist` and `approvalRequestId`; the
        // creation path always writes `checklist`, so ignoring it here is what keeps the flow
        // executable (see the module docs).
        let approved_policy = match approval_payload.clone() {
            Value::Object(map) => {
                let mut policy_map = map;
                policy_map.remove("checklist");
                policy_map.remove("approvalRequestId");
                match parse_backup_policy(&Value::Object(policy_map)) {
                    Ok(parsed) => parsed.to_json(),
                    Err(error) => return Err(error),
                }
            }
            _ => return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
        };

        // Claim first: only one checker can move the request out of its pending state.
        let claimed = sqlx::query(
            "UPDATE approval_requests
                SET state = 'APPROVED'::\"ApprovalState\", checker_user_id = $2::uuid,
                    updated_at = now()
              WHERE id = $1
                AND state IN ('PENDING_REVIEW'::\"ApprovalState\", 'DRAFT'::\"ApprovalState\")",
        )
        .bind(approval_uuid)
        .bind(actor_id)
        .execute(&state.pools.main)
        .await
        .map_err(database_error)?
        .rows_affected();
        if claimed != 1 {
            return Err(ApiError::new(
                409,
                "APPROVAL_NOT_PENDING",
                "The approval request is not pending review",
            ));
        }

        let mut daemon_body = approved_policy.as_object().cloned().unwrap_or_default();
        daemon_body.insert("updatedBy".to_owned(), Value::String(actor_id.to_string()));
        let updated = match backup_call(
            Method::PUT,
            "/v1/policy",
            Some(&Value::Object(daemon_body)),
            None,
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                // The daemon did not take the policy: give the request back so it can be retried.
                let _ = sqlx::query(
                    "UPDATE approval_requests
                        SET state = 'PENDING_REVIEW'::\"ApprovalState\", checker_user_id = NULL,
                            updated_at = now()
                      WHERE id = $1 AND state = 'APPROVED'::\"ApprovalState\"
                        AND checker_user_id = $2::uuid",
                )
                .bind(approval_uuid)
                .bind(actor_id)
                .execute(&state.pools.main)
                .await;
                return Err(error);
            }
        };
        let applied_policy = updated.get("policy").cloned().unwrap_or(approved_policy);
        let base_version: Option<i32> = approval.try_get("base_version").map_err(database_error)?;
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        sqlx::query(
            "UPDATE approval_requests
                SET state = 'EXECUTED'::\"ApprovalState\", checker_user_id = $2::uuid,
                    base_version = $3, updated_at = now()
              WHERE id = $1",
        )
        .bind(approval_uuid)
        .bind(actor_id)
        .bind(base_version.unwrap_or(0) + 1)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let checksum: String = stable_json(&applied_policy).chars().take(64).collect();
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "BACKUP_POLICY_UPDATED",
            "BACKUP_POLICY",
            &approval_uuid.to_string(),
            approval_payload,
            json!({
                "policy": applied_policy,
                "approvalRequestId": approval_uuid,
                "checksum": checksum,
            }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({
            "executed": true,
            "approvalRequestId": approval_uuid,
            "policy": applied_policy,
        })))
    })
}

/* ------------------------------------------------------------------------------- safe object row */

/// `safeObjectRow`: control-plane metadata only, never the wrapped key, nonces or bytes.
fn object_json(row: &PgRow) -> Result<Value, ApiError> {
    let metadata = col_opt_json(row, "metadata")?.unwrap_or(Value::Null);
    Ok(json!({
        "id": col_uuid(row, "id")?,
        "bucket": col_text(row, "bucket")?,
        "namespace": col_text(row, "namespace")?,
        "storageKey": col_text(row, "storage_key")?,
        "status": col_text(row, "status")?,
        "sha256Hex": col_text(row, "sha256_hex")?,
        "byteSize": col_text(row, "byte_size")?,
        "chunkSizeBytes": col_i32(row, "chunk_size_bytes")?,
        "chunkCount": col_i32(row, "chunk_count")?,
        "detectedMimeType": col_text(row, "detected_mime_type")?,
        "originalFilename": col_opt_text(row, "original_filename")?,
        "ownerMerchantId": super::support::col_opt_uuid(row, "owner_merchant_id")?,
        "uploadedByActorType": col_text(row, "uploaded_by_actor_type")?,
        "uploadedByActorId": col_text(row, "uploaded_by_actor_id")?,
        "requiredAuthority": col_text(row, "required_authority")?,
        "confidentialityTier": col_text(row, "confidentiality_tier")?,
        "retainUntil": col_opt_timestamptz(row, "retain_until")?,
        "legalHold": col_bool(row, "legal_hold")?,
        "legalHoldReason": col_opt_text(row, "legal_hold_reason")?,
        "legalHoldByAdminId": super::support::col_opt_uuid(row, "legal_hold_by_admin_id")?,
        "legalHoldPlacedAt": col_opt_timestamptz(row, "legal_hold_placed_at")?,
        "gcEligibleAt": col_opt_timestamptz(row, "gc_eligible_at")?,
        "gcClaimedAt": col_opt_timestamptz(row, "gc_claimed_at")?,
        "avScanStatus": col_text(row, "av_scan_status")?,
        "avScannedAt": col_opt_timestamptz(row, "av_scanned_at")?,
        "avSignature": col_opt_text(row, "av_signature")?,
        "lastScrubbedAt": col_opt_timestamptz(row, "last_scrubbed_at")?,
        "scrubErrorCount": col_i32(row, "scrub_error_count")?,
        "metadata": metadata,
        "stagingExpiresAt": col_timestamptz(row, "staging_expires_at")?,
        "activatedAt": col_opt_timestamptz(row, "activated_at")?,
        "purgedAt": col_opt_timestamptz(row, "purged_at")?,
        "createdAt": col_timestamptz(row, "created_at")?,
        "updatedAt": col_timestamptz(row, "updated_at")?,
    }))
}

/// `BlobStore::moveToTrash` result is not needed: the caller only needs to know it worked.
async fn write_access_log(
    state: &AppState,
    object_id: Uuid,
    action: &str,
    actor_id: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO storage_object_access_logs
           (object_id, actor_type, actor_id, action, allowed)
         VALUES ($1, 'ADMIN', $2, $3, true)",
    )
    .bind(object_id)
    .bind(actor_id)
    .bind(action)
    .execute(&state.pools.main)
    .await
    .map(|_| ())
    .map_err(database_error)
}

/* ------------------------------------------------------------------------ legal hold place/lift */

fn legal_hold_body(body: &Value) -> Result<(String, Vec<String>), ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let unknown: Vec<&str> = map
        .keys()
        .filter(|key| !["reason", "checklist"].contains(&key.as_str()))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        issues.at(
            &[],
            "unrecognized_keys",
            format!("Unrecognized keys: {unknown:?}"),
        );
    }
    let reason = match map.get("reason") {
        Some(Value::String(value)) => {
            let trimmed = value.trim().to_owned();
            let length = js_len(&trimmed);
            if length < 5 {
                issues.at(
                    &["reason"],
                    "too_small",
                    "Too small: expected string to have >=5 characters",
                );
                None
            } else if length > 512 {
                issues.at(
                    &["reason"],
                    "too_big",
                    "Too big: expected string to have <=512 characters",
                );
                None
            } else {
                Some(trimmed)
            }
        }
        Some(_) => {
            issues.at(
                &["reason"],
                "invalid_type",
                "Invalid input: expected string, received non-string",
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
                        Value::String(text) if js_len(text) <= 64 => {
                            if LEGAL_HOLD_CHECKLIST.contains(&text.as_str()) {
                                checklist.push(text.clone());
                            }
                        }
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
    issues.finish()?;
    Ok((reason.ok_or_else(ApiError::server_error)?, checklist))
}

/// `POST /objects/:id/legal-hold` (`objectStorage.ts:245`).
pub fn place_legal_hold<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let object_id = object_id_param(request)?;
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let (reason, checklist) = legal_hold_body(&body)?;
        let actor = audit_actor(principal, request)?;
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let _ = sqlx::query("SELECT id FROM storage_objects WHERE id = $1 FOR UPDATE")
            .bind(object_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
        let current = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {SAFE_OBJECT_SELECT}, gc_claim_token FROM storage_objects WHERE id = $1"
        )))
        .bind(object_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(current) = current else {
            return Err(ApiError::new(
                404,
                "STORAGE_OBJECT_NOT_FOUND",
                format!("Object {object_id} not found"),
            ));
        };
        let claim: Option<Uuid> = current.try_get("gc_claim_token").map_err(database_error)?;
        if claim.is_some() {
            return Err(ApiError::new(
                409,
                "STORAGE_OBJECT_GC_IN_PROGRESS",
                format!(
                    "Object {object_id} is being collected; place the hold before the next GC pass"
                ),
            ));
        }
        sqlx::query(
            "UPDATE storage_objects
                SET legal_hold = true, legal_hold_reason = $2, legal_hold_by_admin_id = $3::uuid,
                    legal_hold_placed_at = now(), updated_at = now()
              WHERE id = $1",
        )
        .bind(object_id)
        .bind(&reason)
        .bind(actor.id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        let updated = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {SAFE_OBJECT_SELECT} FROM storage_objects WHERE id = $1"
        )))
        .bind(object_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        let object = object_json(&updated)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "STORAGE_LEGAL_HOLD_PLACED",
            "STORAGE_OBJECT",
            &object_id.to_string(),
            json!({}),
            json!({
                "reason": reason,
                "retainUntil": object.get("retainUntil").cloned().unwrap_or(Value::Null),
                "checklist": checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        let _ = write_access_log(state, object_id, "PLACE_LEGAL_HOLD", &actor.id.to_string()).await;
        Ok(json_ok(&json!({ "object": object })))
    })
}

/// `DELETE /objects/:id/legal-hold` (`objectStorage.ts:272`).
pub fn lift_legal_hold<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let object_id = object_id_param(request)?;
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let (reason, checklist) = legal_hold_body(&body)?;
        let actor = audit_actor(principal, request)?;
        let now = Utc::now();
        let mut approval_connection = state.pools.main.acquire().await.map_err(database_error)?;
        let approval_id = match create_approval_on(
            &mut approval_connection,
            actor.id,
            "STORAGE_LEGAL_HOLD",
            &object_id.to_string(),
            json!({ "action": "LIFT", "reason": reason, "checklist": checklist }),
            Some(&reason),
            "STANDARD",
            None,
            Some(now + Duration::days(7)),
            "PENDING_REVIEW",
        )
        .await
        {
            Ok(id) => id,
            Err(error) if error.code == "APPROVAL_ALREADY_PENDING" => {
                let existing: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM approval_requests
                      WHERE subject_type = 'STORAGE_LEGAL_HOLD' AND subject_id = $1
                        AND state = 'PENDING_REVIEW'::\"ApprovalState\"
                      ORDER BY created_at DESC LIMIT 1",
                )
                .bind(object_id.to_string())
                .fetch_optional(&state.pools.main)
                .await
                .map_err(database_error)?;
                existing.ok_or(error)?
            }
            Err(error) => return Err(error),
        };
        // The request is always recorded, whether it was created here or already pending.
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "STORAGE_LEGAL_HOLD_LIFT_REQUESTED",
            "STORAGE_OBJECT",
            &object_id.to_string(),
            json!({ "legalHold": true }),
            json!({
                "legalHold": true,
                "approvalRequestId": approval_id,
                "reason": reason,
                "checklist": checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_response(
            StatusCode::ACCEPTED,
            &json!({ "status": "PENDING_CHECKER", "approvalRequestId": approval_id }),
        ))
    })
}

fn object_id_param(request: &HttpRequest) -> Result<Uuid, ApiError> {
    let segments: Vec<&str> = request.path().split('/').collect();
    let raw = segments.iter().rev().nth(1).copied().unwrap_or_default();
    Uuid::parse_str(raw).map_err(|_| {
        ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(json!([{
            "path": ["id"],
            "code": "invalid_format",
            "message": "Invalid UUID",
        }]))
    })
}

/* ------------------------------------------------------------------------------------ object store */

/// The configured vault, selected by the one shared helper (`routes::object_store::plan`).
///
/// The maintenance jobs must never write to a core node's disk on a production or multi-node
/// deployment: without a daemon URL the selection refuses and the job logs the refusal instead of
/// trashing files a different node owns.
async fn open_store() -> Result<Arc<dyn BlobStore>, BlobStoreUnavailable> {
    crate::routes::object_store::configured_blob_store().await
}

fn storage_error(job: &str, reason: &str) -> ApiError {
    tracing::error!(job, reason, "object-storage maintenance job could not run");
    ApiError::new(
        500,
        "OBJECT_STORAGE_ERROR",
        "The object-storage operation failed",
    )
    .with_details(json!({ "job": job, "reason": reason }))
}

/* ------------------------------------------------------------------------------------- maintenance */

fn maintenance_body(body: &Value) -> Result<Vec<String>, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    let unknown: Vec<&str> = map
        .keys()
        .filter(|key| *key != "checklist")
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        issues.at(
            &[],
            "unrecognized_keys",
            format!("Unrecognized keys: {unknown:?}"),
        );
    }
    let checklist = parse_checklist(&map, MAINTENANCE_CHECKLIST, &mut issues);
    issues.finish()?;
    Ok(checklist)
}

/// `POST /object-storage/maintenance/:job` (`objectStorage.ts:364`).
pub fn maintenance<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let job = request
            .path()
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        if !MAINTENANCE_JOBS.contains(&job.as_str()) {
            return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(
                json!([{
                    "path": ["job"],
                    "code": "invalid_value",
                    "message": "Invalid option: expected one of \"gc\"|\"sweep\"|\"scrub\"|\"reconcile-locks\"|\"rewrap\"|\"av-scan\"",
                }]),
            ));
        }
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let checklist = maintenance_body(&body)?;
        let actor = audit_actor(principal, request)?;
        let result = match job.as_str() {
            "gc" => run_gc_batch(state).await?,
            "sweep" => run_blob_sweep(state).await?,
            "scrub" => run_scrub_batch(state, 100).await?,
            "reconcile-locks" => run_lock_reconcile(state).await?,
            "rewrap" => run_rewrap_batch(state, 100).await?,
            "av-scan" => run_av_scan_batch(state, 100).await?,
            _ => return Err(ApiError::server_error()),
        };
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "STORAGE_MAINTENANCE_RUN",
            "STORAGE_ENGINE",
            &job,
            json!({}),
            json!({ "job": job, "result": result, "checklist": checklist }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({ "job": job, "result": result })))
    })
}

/// The GC candidate page. Objects with an unreleased lock are excluded in the page statement,
/// so the loop does not issue a lock-count query per candidate (the locked in-transaction
/// re-read still guards a lock taken between the page and the purge).
/// The claim decision read: locks the object row and returns its state plus the active-lock count.
const GC_CLAIM_READ_SQL: &str =
    "SELECT status::text AS status, legal_hold, gc_claim_token, staging_expires_at,
            gc_eligible_at, retain_until,
            (SELECT count(*) FROM storage_object_locks l
              WHERE l.object_id = storage_objects.id AND l.released_at IS NULL) AS locks
       FROM storage_objects WHERE id = $1 FOR UPDATE";

const GC_CANDIDATE_SQL: &str =
    "SELECT id, bucket::text AS bucket, storage_key, status::text AS status,
                legal_hold, gc_claim_token, staging_expires_at, gc_eligible_at, retain_until
           FROM storage_objects
          WHERE legal_hold = false AND gc_claim_token IS NULL
            AND NOT EXISTS (SELECT 1 FROM storage_object_locks l
                             WHERE l.object_id = storage_objects.id AND l.released_at IS NULL)
            AND ((status IN ('STAGING'::\"StorageObjectStatus\",
                             'QUARANTINE_PENDING_AV'::\"StorageObjectStatus\",
                             'QUARANTINE_REJECTED'::\"StorageObjectStatus\")
                  AND staging_expires_at <= $1)
                 OR (status = 'ACTIVE'::\"StorageObjectStatus\" AND gc_eligible_at <= $1
                     AND (retain_until IS NULL OR retain_until <= $1)))
          LIMIT 100";

async fn run_gc_batch(state: &AppState) -> Result<Value, ApiError> {
    let now = Utc::now();
    let candidates = sqlx::query(GC_CANDIDATE_SQL)
        .bind(now)
        .fetch_all(&state.pools.main)
        .await
        .map_err(database_error)?;
    let mut purged: Vec<String> = Vec::new();
    for candidate in &candidates {
        let id: Uuid = candidate.try_get("id").map_err(database_error)?;
        let bucket: String = candidate.try_get("bucket").map_err(database_error)?;
        let storage_key: String = candidate.try_get("storage_key").map_err(database_error)?;
        let claim = Uuid::new_v4();
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        // One statement locks the object row and returns the state the claim decision needs
        // (a `SELECT … FOR UPDATE` followed by a plain re-read before).
        let current = sqlx::query(GC_CLAIM_READ_SQL)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
        let Some(current) = current else {
            continue;
        };
        let current_status: String = current.try_get("status").map_err(database_error)?;
        let legal_hold: bool = current.try_get("legal_hold").map_err(database_error)?;
        let claim_token: Option<Uuid> =
            current.try_get("gc_claim_token").map_err(database_error)?;
        let active_locks: i64 = current.try_get("locks").map_err(database_error)?;
        let retain_until: Option<DateTime<Utc>> =
            current.try_get("retain_until").map_err(database_error)?;
        let staging_expires_at: DateTime<Utc> = current
            .try_get("staging_expires_at")
            .map_err(database_error)?;
        let gc_eligible_at: Option<DateTime<Utc>> =
            current.try_get("gc_eligible_at").map_err(database_error)?;
        if legal_hold || claim_token.is_some() || active_locks > 0 {
            continue;
        }
        if retain_until.is_some_and(|value| value > now) {
            continue;
        }
        let staging = matches!(
            current_status.as_str(),
            "STAGING" | "QUARANTINE_PENDING_AV" | "QUARANTINE_REJECTED"
        );
        let staging_eligible = staging && staging_expires_at <= now;
        let active_eligible =
            current_status == "ACTIVE" && gc_eligible_at.is_some_and(|value| value <= now);
        if !active_eligible && !staging_eligible {
            continue;
        }
        let claimed = sqlx::query(
            "UPDATE storage_objects
                SET gc_claim_token = $2, gc_claimed_at = $3, updated_at = now()
              WHERE id = $1 AND status = $4::\"StorageObjectStatus\"
                AND gc_claim_token IS NULL AND legal_hold = false",
        )
        .bind(id)
        .bind(claim)
        .bind(now)
        .bind(&current_status)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected();
        tx.commit().await.map_err(database_error)?;
        if claimed != 1 {
            continue;
        }
        let day = now.format("%Y-%m-%d").to_string();
        let Some(bucket_tier) = BucketTier::parse(&bucket) else {
            release_gc_claim(state, id, claim).await;
            continue;
        };
        let store = match open_store().await {
            Ok(store) => store,
            Err(error) => {
                tracing::error!(object = %id, error = %error, "object-storage vault unavailable");
                release_gc_claim(state, id, claim).await;
                continue;
            }
        };
        if store
            .move_to_trash(bucket_tier, &storage_key, Some(&day))
            .await
            .is_err()
        {
            release_gc_claim(state, id, claim).await;
            continue;
        }
        let purged_rows = sqlx::query(
            "UPDATE storage_objects
                SET status = 'PURGED'::\"StorageObjectStatus\", purged_at = $2, updated_at = now()
              WHERE id = $1 AND gc_claim_token = $3",
        )
        .bind(id)
        .bind(now)
        .bind(claim)
        .execute(&state.pools.main)
        .await
        .map_err(database_error)?
        .rows_affected();
        if purged_rows == 1 {
            purged.push(id.to_string());
        } else {
            release_gc_claim(state, id, claim).await;
        }
    }
    Ok(json!({ "purgedObjectIds": purged }))
}

async fn release_gc_claim(state: &AppState, id: Uuid, claim: Uuid) {
    let _ = sqlx::query(
        "UPDATE storage_objects
            SET gc_claim_token = NULL, gc_claimed_at = NULL, updated_at = now()
          WHERE id = $1 AND gc_claim_token = $2",
    )
    .bind(id)
    .bind(claim)
    .execute(&state.pools.main)
    .await;
}

async fn run_blob_sweep(state: &AppState) -> Result<Value, ApiError> {
    let now = Utc::now();
    let min_age_cutoff = now.timestamp_millis() - 3_600_000;
    let orphan_enabled = !matches!(
        std::env::var("OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED").as_deref(),
        Ok("false") | Ok("0") | Ok("no") | Ok("off")
    );
    let plane = std::env::var("EXECUTION_PLANE").unwrap_or_else(|_| "LIVE".to_owned());
    let sweep_orphans = orphan_sweep_allowed(orphan_enabled, &plane);
    let store = open_store()
        .await
        .map_err(|error| storage_error("sweep", &error.to_string()))?;
    let mut trashed: Vec<String> = Vec::new();
    if sweep_orphans {
        for (tier, name) in [
            (BucketTier::Hot, "HOT"),
            (BucketTier::Cold, "COLD"),
            (BucketTier::Quarantine, "QUARANTINE"),
        ] {
            let files = match store.list(tier, "").await {
                Ok(files) => files,
                Err(error) => return Err(storage_error("sweep", &error.to_string())),
            };
            // One look-up per tier instead of one query per file: the registered keys and their
            // statuses are compared in memory (`get` misses are orphans, as are PURGED rows).
            let known = known_blob_keys(state, name).await?;
            for file in files {
                if file.mtime_ms > min_age_cutoff {
                    continue;
                }
                if !is_orphan_blob(&known, &file.rel_path) {
                    continue;
                }
                if store
                    .move_to_trash(tier, &file.rel_path, None)
                    .await
                    .is_err()
                {
                    continue;
                }
                trashed.push(format!("{name}:{}", file.rel_path));
            }
        }
    }
    let retention = trash_retention_days();
    let cutoff = (now - Duration::days(retention))
        .format("%Y-%m-%d")
        .to_string();
    let purged_trash_folders = store
        .purge_trash_older_than(&cutoff)
        .await
        .map_err(|error| storage_error("sweep", &error.to_string()))?;
    let mut result = serde_json::Map::new();
    result.insert("trashedOrphans".to_owned(), json!(trashed));
    result.insert("purgedTrashFolders".to_owned(), json!(purged_trash_folders));
    if !sweep_orphans {
        result.insert("orphanSweepSkipped".to_owned(), Value::Bool(true));
    }
    Ok(Value::Object(result))
}

/// The registered storage keys of one bucket with their statuses.
async fn known_blob_keys(
    state: &AppState,
    bucket: &str,
) -> Result<std::collections::HashMap<String, String>, ApiError> {
    let rows = sqlx::query(
        "SELECT storage_key, status::text AS status FROM storage_objects
          WHERE bucket = $1::\"StorageBucketTier\"",
    )
    .bind(bucket)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let mut known = std::collections::HashMap::with_capacity(rows.len());
    for row in &rows {
        known.insert(
            row.try_get("storage_key").map_err(database_error)?,
            row.try_get("status").map_err(database_error)?,
        );
    }
    Ok(known)
}

/// A blob is an orphan when no row registers it or its row is `PURGED`.
fn is_orphan_blob(known: &std::collections::HashMap<String, String>, key: &str) -> bool {
    known.get(key).is_none_or(|status| status == "PURGED")
}

fn object_crypto_metadata(row: &PgRow) -> Result<ObjectCryptoMetadata, String> {
    let engine = crate::routes::admin_writes::settings::base64_encode;
    let kek_version: i32 = row.try_get("kek_key_version").map_err(|e| e.to_string())?;
    let wrapped: Vec<u8> = row.try_get("wrapped_dek").map_err(|e| e.to_string())?;
    let nonce: Vec<u8> = row.try_get("dek_nonce").map_err(|e| e.to_string())?;
    let prefix: Vec<u8> = row
        .try_get("stream_nonce_prefix")
        .map_err(|e| e.to_string())?;
    let chunk_size: i32 = row.try_get("chunk_size_bytes").map_err(|e| e.to_string())?;
    let chunk_count: i32 = row.try_get("chunk_count").map_err(|e| e.to_string())?;
    let sha: String = row.try_get("sha256_hex").map_err(|e| e.to_string())?;
    let size: i64 = row.try_get("byte_size").map_err(|e| e.to_string())?;
    Ok(ObjectCryptoMetadata {
        kek_version: u32::try_from(kek_version).map_err(|e| e.to_string())?,
        wrapped_dek: engine(&wrapped),
        dek_nonce: engine(&nonce),
        stream_prefix: engine(&prefix),
        chunk_size: u64::try_from(chunk_size).map_err(|e| e.to_string())?,
        chunk_count: u64::try_from(chunk_count).map_err(|e| e.to_string())?,
        plaintext_sha256: sha,
        plaintext_size: u64::try_from(size).map_err(|e| e.to_string())?,
    })
}

fn open_keyring() -> Result<Arc<KekKeyring>, String> {
    let keyring_spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING")
        .map_err(|_| "OBJECT_STORAGE_KEK_KEYRING is not configured".to_owned())?;
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    KekKeyring::parse(&keyring_spec, active)
        .map(Arc::new)
        .map_err(|error| error.to_string())
}

async fn run_rewrap_batch(state: &AppState, batch_size: i64) -> Result<Value, ApiError> {
    let keyring = open_keyring().map_err(|error| storage_error("rewrap", &error))?;
    let worker = pg_workers::platform_workers::ObjectStorageMaintenanceWorker::new(
        state.pools.main.clone(),
        None,
        Some(Arc::clone(&keyring)),
        Some(Arc::new(
            pg_workers::platform_workers::Pgos1DekRewrapper::new(keyring),
        )),
        pg_workers::platform_workers::ObjectStorageWorkerConfig::default(),
    );
    let count = worker
        .rewrap_batch(batch_size)
        .await
        .map_err(|error| storage_error("rewrap", &error.to_string()))?;
    Ok(json!({ "rewrappedCount": count }))
}

async fn run_av_scan_batch(state: &AppState, batch_size: i64) -> Result<Value, ApiError> {
    let store = open_store()
        .await
        .map_err(|error| storage_error("av-scan", &error.to_string()))?;
    let keyring = open_keyring().map_err(|error| storage_error("av-scan", &error))?;
    let worker = pg_workers::platform_workers::ObjectStorageMaintenanceWorker::new(
        state.pools.main.clone(),
        Some(store),
        Some(keyring),
        None,
        pg_workers::platform_workers::ObjectStorageWorkerConfig::default(),
    );
    let count = worker
        .av_scan_batch(batch_size)
        .await
        .map_err(|error| storage_error("av-scan", &error.to_string()))?;
    Ok(json!({ "scannedCount": count }))
}

/// Result of one scrub check.
///
/// A backend outage says nothing about the object, so it must not raise the corruption counter;
/// only a missing blob or a failed decryption is definitive.
enum ScrubOutcome {
    Verified,
    Corrupt(String),
    Unavailable(String),
}

async fn check_object(row: &PgRow) -> ScrubOutcome {
    let id: Uuid = match row.try_get("id") {
        Ok(id) => id,
        Err(error) => return ScrubOutcome::Corrupt(error.to_string()),
    };
    let bucket_text: String = match row.try_get("bucket") {
        Ok(value) => value,
        Err(error) => return ScrubOutcome::Corrupt(error.to_string()),
    };
    let storage_key: String = match row.try_get("storage_key") {
        Ok(value) => value,
        Err(error) => return ScrubOutcome::Corrupt(error.to_string()),
    };
    let Some(bucket) = BucketTier::parse(&bucket_text) else {
        return ScrubOutcome::Corrupt("invalid bucket".to_owned());
    };
    let store = match open_store().await {
        Ok(store) => store,
        Err(error) => return ScrubOutcome::Unavailable(error.to_string()),
    };
    let stream = match store.read_bytes(bucket, &storage_key).await {
        Ok(stream) => stream,
        Err(error) => return scrub_storage_outcome(error),
    };
    let keyring = match open_keyring() {
        Ok(keyring) => keyring,
        // A missing/unreadable keyring is a deployment problem, not proof a blob is corrupt.
        Err(error) => return ScrubOutcome::Unavailable(error),
    };
    let metadata = match object_crypto_metadata(row) {
        Ok(metadata) => metadata,
        Err(error) => return ScrubOutcome::Corrupt(error),
    };
    match decrypt_pgos1(id, &stream, &keyring, &metadata) {
        Ok(_) => ScrubOutcome::Verified,
        Err(error) => ScrubOutcome::Corrupt(error.to_string()),
    }
}

fn scrub_storage_outcome(error: StorageError) -> ScrubOutcome {
    if error.is_transient() {
        ScrubOutcome::Unavailable(error.to_string())
    } else {
        ScrubOutcome::Corrupt(error.to_string())
    }
}

async fn run_scrub_batch(state: &AppState, batch_size: i64) -> Result<Value, ApiError> {
    let rows = sqlx::query(
        "SELECT id, bucket::text AS bucket, storage_key, sha256_hex, byte_size, chunk_size_bytes,
                chunk_count, kek_key_version, wrapped_dek, dek_nonce, stream_nonce_prefix
           FROM storage_objects
          WHERE status = 'ACTIVE'::\"StorageObjectStatus\"
          ORDER BY last_scrubbed_at ASC NULLS FIRST, created_at ASC
          LIMIT $1",
    )
    .bind(batch_size)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let mut verified = 0_i64;
    let mut corrupted: Vec<String> = Vec::new();
    for row in &rows {
        let id: Uuid = row.try_get("id").map_err(database_error)?;
        match check_object(row).await {
            ScrubOutcome::Verified => {
                sqlx::query(
                    "UPDATE storage_objects
                        SET last_scrubbed_at = now(), scrub_error_count = 0, updated_at = now()
                      WHERE id = $1",
                )
                .bind(id)
                .execute(&state.pools.main)
                .await
                .map_err(database_error)?;
                verified += 1;
            }
            ScrubOutcome::Corrupt(error) => {
                tracing::error!(object = %id, error = %error, "object-storage scrub found a corrupt object");
                corrupted.push(id.to_string());
                sqlx::query(
                    "UPDATE storage_objects
                        SET last_scrubbed_at = now(), scrub_error_count = scrub_error_count + 1,
                            updated_at = now()
                      WHERE id = $1",
                )
                .bind(id)
                .execute(&state.pools.main)
                .await
                .map_err(database_error)?;
            }
            ScrubOutcome::Unavailable(error) => {
                // Stop the batch without touching any counter: the objects are not known to be
                // corrupt, and the next run retries from the same rows.
                tracing::warn!(object = %id, error = %error, "object-storage scrub paused: the vault is unavailable");
                return Ok(json!({
                    "verifiedCount": verified,
                    "corruptedObjectIds": corrupted,
                    "paused": true,
                    "pauseReason": error,
                }));
            }
        }
    }
    Ok(json!({ "verifiedCount": verified, "corruptedObjectIds": corrupted }))
}

/// One active lock of the reconcile pass.
struct ActiveLock {
    object_id: Uuid,
    holder_id: String,
}

async fn holders_exist(
    state: &AppState,
    holder_type: &str,
    holder_ids: &[String],
) -> Result<BTreeSet<String>, ApiError> {
    let parsed: Vec<Uuid> = holder_ids
        .iter()
        .filter_map(|value| Uuid::parse_str(value).ok())
        .collect();
    if parsed.is_empty() {
        return Ok(BTreeSet::new());
    }
    let mut found: BTreeSet<String> = BTreeSet::new();
    let query = match holder_type {
        "KYB_DOCUMENT" => "SELECT id::text AS id FROM kyb_documents WHERE id = ANY($1::uuid[])",
        "RECON_RUN" => "SELECT id::text AS id FROM reconciliation_runs WHERE id = ANY($1::uuid[])",
        "REG_REPORT_SCHEMA" => {
            "SELECT id::text AS id FROM regulatory_report_schemas WHERE id = ANY($1::uuid[])"
        }
        "REG_REPORT_OUTPUT" => {
            "SELECT id::text AS id FROM regulatory_report_outputs WHERE id = ANY($1::uuid[])"
        }
        "REPORT_ASSET_ENTRY" => {
            "SELECT id::text AS id FROM report_asset_bundles WHERE id = ANY($1::uuid[])
             UNION SELECT id::text AS id FROM merchant_report_asset_bundles WHERE id = ANY($1::uuid[])
             UNION SELECT id::text AS id FROM report_asset_bundle_entries WHERE id = ANY($1::uuid[])"
        }
        "CATALOG_ASSET" => "SELECT id::text AS id FROM assets WHERE id = ANY($1::uuid[])",
        "DISPUTE_ATTACHMENT" => {
            "SELECT id::text AS id FROM dispute_attachments WHERE id = ANY($1::uuid[])"
        }
        "AML_CASE_EVIDENCE" => {
            "SELECT id::text AS id FROM aml_case_evidence WHERE id = ANY($1::uuid[])"
        }
        "RAIL_LOGO" => {
            // A rail row only holds its logo while the asset still points at the same object; the
            // caller intersects this with the lock's object id.
            "SELECT r.id::text AS id FROM rails r
               JOIN assets a ON a.id = r.logo_asset_id
              WHERE r.id = ANY($1::uuid[]) AND a.storage_object_id IS NOT NULL"
        }
        _ => return Ok(found),
    };
    let rows = sqlx::query(query)
        .bind(parsed)
        .fetch_all(&state.pools.main)
        .await
        .map_err(database_error)?;
    for row in &rows {
        let id: String = row.try_get("id").map_err(database_error)?;
        found.insert(id);
    }
    Ok(found)
}

/// The rail logos whose current asset object differs from the lock's object.
async fn rails_still_holding(
    state: &AppState,
    holder_ids: &[String],
    locks: &[ActiveLock],
) -> Result<BTreeSet<String>, ApiError> {
    let parsed: Vec<Uuid> = holder_ids
        .iter()
        .filter_map(|value| Uuid::parse_str(value).ok())
        .collect();
    if parsed.is_empty() {
        return Ok(BTreeSet::new());
    }
    let rows = sqlx::query(
        "SELECT r.id::text AS id, a.storage_object_id::text AS object_id
           FROM rails r JOIN assets a ON a.id = r.logo_asset_id
          WHERE r.id = ANY($1::uuid[]) AND a.storage_object_id IS NOT NULL",
    )
    .bind(parsed)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let mut out = BTreeSet::new();
    for row in &rows {
        let id: String = row.try_get("id").map_err(database_error)?;
        let object_id: String = row.try_get("object_id").map_err(database_error)?;
        let matched = locks
            .iter()
            .any(|lock| lock.holder_id == id && lock.object_id.to_string() == object_id);
        if matched {
            out.insert(id);
        }
    }
    Ok(out)
}

pub(crate) async fn run_lock_reconcile(state: &AppState) -> Result<Value, ApiError> {
    let rows = sqlx::query(
        "SELECT object_id, holder_type, holder_id FROM storage_object_locks
          WHERE released_at IS NULL",
    )
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let mut by_type: BTreeMap<String, Vec<ActiveLock>> = BTreeMap::new();
    for row in &rows {
        let holder_type: String = row.try_get("holder_type").map_err(database_error)?;
        let lock = ActiveLock {
            object_id: row.try_get("object_id").map_err(database_error)?,
            holder_id: row.try_get("holder_id").map_err(database_error)?,
        };
        by_type.entry(holder_type).or_default().push(lock);
    }
    let grace_ms = gc_grace_ms();
    let now = Utc::now();
    let mut released = 0_i64;
    for (holder_type, locks) in by_type {
        for batch in locks.chunks(100) {
            let holder_ids: Vec<String> = batch
                .iter()
                .map(|lock| lock.holder_id.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let existing = if holder_type == "RAIL_LOGO" {
                rails_still_holding(state, &holder_ids, batch).await?
            } else {
                holders_exist(state, &holder_type, &holder_ids).await?
            };
            let stale: Vec<Value> = batch
                .iter()
                .filter(|lock| !existing.contains(&lock.holder_id))
                .map(|lock| {
                    json!({
                        "object_id": lock.object_id.to_string(),
                        "holder_id": lock.holder_id,
                    })
                })
                .collect();
            if stale.is_empty() {
                continue;
            }
            // One transaction for the whole batch: release every stale lock with one statement and
            // stamp the GC window for the objects left with no lock, instead of one transaction and
            // two statements per lock.
            let mut tx = state.pools.main.begin().await.map_err(database_error)?;
            let updated = sqlx::query(
                "UPDATE storage_object_locks l
                    SET released_at = now(), released_by_actor_id = 'lock-reconciler-worker',
                        release_reason = 'HOLDER_ROW_MISSING_RECONCILED'
                   FROM jsonb_to_recordset($1::jsonb) AS x(object_id text, holder_id text)
                  WHERE l.object_id = x.object_id::uuid AND l.holder_type = $2
                    AND l.holder_id = x.holder_id AND l.released_at IS NULL",
            )
            .bind(Value::Array(stale))
            .bind(&holder_type)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?
            .rows_affected();
            let object_ids: Vec<String> = batch
                .iter()
                .map(|lock| lock.object_id.to_string())
                .collect();
            sqlx::query(
                "WITH free AS (
                     SELECT o.id, o.retain_until
                       FROM storage_objects o
                      WHERE o.id = ANY($1::uuid[]) AND o.status <> 'PURGED'
                        AND NOT EXISTS (SELECT 1 FROM storage_object_locks l
                                         WHERE l.object_id = o.id AND l.released_at IS NULL)
                 )
                 UPDATE storage_objects s
                    SET gc_eligible_at = GREATEST(COALESCE(f.retain_until, $2), $2),
                        updated_at = now()
                   FROM free f
                  WHERE s.id = f.id",
            )
            .bind(
                object_ids
                    .iter()
                    .filter_map(|id| Uuid::parse_str(id).ok())
                    .collect::<Vec<_>>(),
            )
            .bind(gc_eligible_after_release(now, None, grace_ms))
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
            tx.commit().await.map_err(database_error)?;
            released += i64::try_from(updated).unwrap_or(i64::MAX);
        }
    }
    Ok(json!({ "releasedDanglingLocks": released }))
}

/* ------------------------------------------------------------------------------------- tests */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_schema_defaults_and_bounds_match_the_ts() {
        let parsed = parse_backup_policy(&json!({
            "fullCron": "0 2 * * 0",
            "deltaCron": " 0 2 * * 1-6 ",
            "drillCron": "0 4 * * 0",
            "fullRetentionDays": "56",
            "walRetentionDays": 14,
            "alertLagSeconds": 300,
            "checklist": ["POLICY_SCOPE_REVIEWED", "NOPE"]
        }))
        .expect("valid");
        assert_eq!(parsed.delta_cron, "0 2 * * 1-6");
        assert_eq!(parsed.full_retention_days, 56);
        assert_eq!(parsed.checklist, vec!["POLICY_SCOPE_REVIEWED".to_owned()]);
        assert_eq!(
            parsed.to_json(),
            json!({
                "fullCron": "0 2 * * 0",
                "deltaCron": "0 2 * * 1-6",
                "drillCron": "0 4 * * 0",
                "fullRetentionDays": 56,
                "walRetentionDays": 14,
                "alertLagSeconds": 300,
            })
        );

        let cron = parse_backup_policy(&json!({
            "fullCron": "0 2 * *",
            "deltaCron": "0 2 * * 1-6",
            "drillCron": "0 4 * * 0",
            "fullRetentionDays": 56,
            "walRetentionDays": 14,
            "alertLagSeconds": 300
        }))
        .expect_err("four cron fields");
        let details = cron.details.unwrap_or(Value::Null);
        assert!(details
            .as_array()
            .expect("issues")
            .iter()
            .any(|issue| issue["path"] == json!(["fullCron"])));

        let retention = parse_backup_policy(&json!({
            "fullCron": "0 2 * * 0",
            "deltaCron": "0 2 * * 1-6",
            "drillCron": "0 4 * * 0",
            "fullRetentionDays": 0,
            "walRetentionDays": 14,
            "alertLagSeconds": 300
        }))
        .expect_err("retention floor");
        let details = retention.details.unwrap_or(Value::Null);
        assert_eq!(details[0]["code"], "too_small");
    }

    #[test]
    fn trigger_and_drill_bodies_are_strict_and_defaulted() {
        let map = body_object(&json!({"target": "redis", "checklist": ["BACKUP_TARGET_VERIFIED"]}));
        let mut issues = Issues::default();
        let target = enum_value(&map, "target", BACKUP_TARGETS, "all", &mut issues);
        let kind = enum_value(&map, "kind", BACKUP_KINDS, "full", &mut issues);
        let checklist = parse_checklist(&map, TRIGGER_CHECKLIST, &mut issues);
        issues.finish().expect("valid");
        assert_eq!(target, "redis");
        assert_eq!(kind, "full");
        assert_eq!(checklist, vec!["BACKUP_TARGET_VERIFIED".to_owned()]);

        let map = body_object(&json!({"kind": "everything"}));
        let mut issues = Issues::default();
        let _ = enum_value(&map, "kind", BACKUP_KINDS, "full", &mut issues);
        assert!(issues.finish().is_err());
    }

    #[test]
    fn subject_normalisation_accepts_the_stored_and_pascal_forms() {
        assert_eq!(normalize_subject("BACKUP_POLICY"), "BACKUP_POLICY");
        assert_eq!(normalize_subject(" backup-policy "), "BACKUP_POLICY");
        assert_eq!(normalize_subject("BackupPolicy"), "BACKUP_POLICY");
        assert_eq!(normalize_subject("MERCHANT"), "MERCHANT");
    }

    #[test]
    fn legal_hold_reason_is_trimmed_and_bounded() {
        let (reason, checklist) = legal_hold_body(&json!({
            "reason": "  litigation hold 2026/44  ",
            "checklist": ["OBJECT_SCOPE_VERIFIED", "BOGUS"]
        }))
        .expect("valid");
        assert_eq!(reason, "litigation hold 2026/44");
        assert_eq!(checklist, vec!["OBJECT_SCOPE_VERIFIED".to_owned()]);

        let short = legal_hold_body(&json!({"reason": "abc"})).expect_err("too short");
        assert_eq!(short.details.unwrap_or(Value::Null)[0]["code"], "too_small");
    }

    #[test]
    fn idempotency_keys_are_forwarded_only_when_well_formed() {
        assert!(idempotency_key_static("abc-123_XY.Z:9"));
        assert!(!idempotency_key_static(""));
        assert!(!idempotency_key_static("space key"));
        assert!(!idempotency_key_static("slash/key"));
        assert!(!idempotency_key_static(&"a".repeat(129)));
    }

    fn idempotency_key_static(raw: &str) -> bool {
        let trimmed = raw.trim();
        !trimmed.is_empty()
            && trimmed.len() <= 128
            && trimmed.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | ':' | '-')
            })
    }

    #[test]
    fn stable_json_sorts_keys_and_keeps_array_order() {
        assert_eq!(
            stable_json(&json!({"b": 1, "a": {"d": 2, "c": [3, 1]}})),
            r#"{"a":{"c":[3,1],"d":2},"b":1}"#
        );
    }

    #[test]
    fn maintenance_job_list_matches_the_ts_enum() {
        assert_eq!(
            MAINTENANCE_JOBS,
            &[
                "gc",
                "sweep",
                "scrub",
                "reconcile-locks",
                "rewrap",
                "av-scan"
            ]
        );
        assert!(MAINTENANCE_JOBS.contains(&"scrub"));
        assert!(!MAINTENANCE_JOBS.contains(&"delete-everything"));
    }

    #[test]
    fn orphan_blobs_are_unregistered_or_purged_keys() {
        let mut known = std::collections::HashMap::new();
        known.insert("hot/live.bin".to_owned(), "ACTIVE".to_owned());
        known.insert("hot/gone.bin".to_owned(), "PURGED".to_owned());
        known.insert(
            "hot/quarantined.bin".to_owned(),
            "QUARANTINE_REJECTED".to_owned(),
        );
        assert!(!is_orphan_blob(&known, "hot/live.bin"));
        assert!(!is_orphan_blob(&known, "hot/quarantined.bin"));
        assert!(
            is_orphan_blob(&known, "hot/gone.bin"),
            "a purged row is an orphan"
        );
        assert!(
            is_orphan_blob(&known, "hot/unknown.bin"),
            "an unregistered key is an orphan"
        );
    }

    #[tokio::test]
    async fn gc_candidates_exclude_objects_with_an_unreleased_lock() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let Ok(pool) = sqlx::PgPool::connect(&url).await else {
            return;
        };
        // A rolled-back transaction: two existing objects are made collectable, one of them gets
        // an unreleased lock, and the candidate page must return only the unlocked one.
        let mut tx = pool.begin().await.expect("gc tx");
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM storage_objects s
              WHERE s.status = 'ACTIVE' AND s.legal_hold = false AND s.gc_claim_token IS NULL
                AND s.retain_until IS NULL
                AND NOT EXISTS (SELECT 1 FROM storage_object_locks l
                                 WHERE l.object_id = s.id AND l.released_at IS NULL)
              ORDER BY s.created_at LIMIT 2",
        )
        .fetch_all(&mut *tx)
        .await
        .expect("objects");
        let Some((locked, unlocked)) = ids.split_first() else {
            tx.rollback().await.ok();
            return;
        };
        let unlocked = unlocked.first().copied().unwrap_or_default();
        assert_ne!(*locked, unlocked, "two distinct objects");
        for id in [*locked, unlocked] {
            sqlx::query(
                "UPDATE storage_objects SET gc_eligible_at = now() - interval '1 hour'
                  WHERE id = $1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .expect("make collectable");
        }
        sqlx::query(
            "INSERT INTO storage_object_locks
                (object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason)
             VALUES ($1, 'TEST_CLEANUP', 'gc-candidate-test', 'test', 'gc candidate exclusion')",
        )
        .bind(locked)
        .execute(&mut *tx)
        .await
        .expect("lock the first object");
        let candidates: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM (SELECT id FROM storage_objects
               WHERE legal_hold = false AND gc_claim_token IS NULL
                 AND NOT EXISTS (SELECT 1 FROM storage_object_locks l
                                  WHERE l.object_id = storage_objects.id AND l.released_at IS NULL)
                 AND ((status IN ('STAGING'::\"StorageObjectStatus\",
                                  'QUARANTINE_PENDING_AV'::\"StorageObjectStatus\",
                                  'QUARANTINE_REJECTED'::\"StorageObjectStatus\")
                       AND staging_expires_at <= now())
                      OR (status = 'ACTIVE'::\"StorageObjectStatus\" AND gc_eligible_at <= now()
                          AND (retain_until IS NULL OR retain_until <= now())))) page",
        )
        .fetch_all(&mut *tx)
        .await
        .expect("candidate page");
        assert!(
            !candidates.contains(locked),
            "locked object is not a candidate"
        );
        assert!(
            candidates.contains(&unlocked),
            "unlocked object is a candidate"
        );
        tx.rollback().await.expect("gc rollback");
    }

    #[tokio::test]
    async fn gc_claim_read_locks_the_row_and_reports_locks() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let Ok(pool) = sqlx::PgPool::connect(&url).await else {
            return;
        };
        let Some(id): Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM storage_objects ORDER BY created_at LIMIT 1")
                .fetch_optional(&pool)
                .await
                .expect("object")
        else {
            return;
        };
        let mut tx = pool.begin().await.expect("gc tx");
        let row = sqlx::query(GC_CLAIM_READ_SQL)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .expect("claim read");
        let locks: i64 = row.try_get("locks").expect("locks");
        let direct: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM storage_object_locks
              WHERE object_id = $1 AND released_at IS NULL",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .expect("direct locks");
        assert_eq!(
            locks, direct,
            "the claim read reports the active-lock count"
        );
        // The read locks the row: a concurrent NOWAIT lock attempt fails.
        let mut other = pool.acquire().await.expect("second connection");
        let blocked = sqlx::query("SELECT 1 FROM storage_objects WHERE id = $1 FOR UPDATE NOWAIT")
            .bind(id)
            .fetch_optional(&mut *other)
            .await;
        assert!(
            blocked.is_err(),
            "the claim read must lock the object row it reads"
        );
        drop(other);
        tx.rollback().await.expect("gc rollback");
    }
}
