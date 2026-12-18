//! Persisted request idempotency for provider/control/portal mutations.
//!
//! A key is scoped by `(scope, endpoint, idempotency_key, execution_plane)`. The first request
//! records an `IN_PROGRESS` claim; once the handler finishes successfully (<500) the stored
//! response is replayed byte-for-byte for duplicate requests with the same body fingerprint.
//! Reusing the same key with a different request returns `409 IDEMPOTENCY_CONFLICT`; a
//! concurrent in-flight request returns `409 IDEMPOTENCY_IN_PROGRESS`; expired records are
//! discarded and replaced.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::sql_compat::types::Value as SqlValue;
use crate::sql_compat::OptionalExtension;
use base64::Engine as _;
use serde_json::{json, Value};

use crate::db::{int, now_iso, text, uuid_v7, Db};
use crate::error::{ApiError, ApiResult};

pub const HEADER: &str = "idempotency-key";
pub const STATE_IN_PROGRESS: &str = "IN_PROGRESS";
pub const STATE_COMPLETED: &str = "COMPLETED";

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub status: u16,
    pub content_type: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
pub enum BeginOutcome {
    Claimed(String),
    Replay(Snapshot),
}

#[must_use]
pub fn request_fingerprint(
    method: &str,
    path: &str,
    query: &BTreeMap<String, String>,
    body: &[u8],
) -> String {
    request_fingerprint_with_content_type(method, path, query, None, body)
}

/// Fingerprint including the request Content-Type (media type only, parameters such as charset
/// lowercased). Keeps the historical four-argument helper above as a wrapper for tests.
#[must_use]
pub fn request_fingerprint_with_content_type(
    method: &str,
    path: &str,
    query: &BTreeMap<String, String>,
    content_type: Option<&str>,
    body: &[u8],
) -> String {
    let mut material = Vec::with_capacity(96 + body.len());
    material.extend_from_slice(method.as_bytes());
    material.push(b'\n');
    material.extend_from_slice(path.as_bytes());
    material.push(b'\n');
    if let Ok(query_json) = serde_json::to_string(query) {
        material.extend_from_slice(query_json.as_bytes());
    }
    material.push(b'\n');
    let media_type = content_type
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    material.extend_from_slice(media_type.as_bytes());
    material.push(b'\n');
    material.extend_from_slice(body);
    crate::crypto::sha256_hex(&material)
}

fn expires_in(ttl_seconds: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(ttl_seconds.max(1)))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn encode_snapshot(snapshot: &Snapshot) -> (String, String, String) {
    let headers = Value::Array(
        snapshot
            .headers
            .iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect(),
    );
    (
        headers.to_string(),
        base64::engine::general_purpose::STANDARD.encode(&snapshot.body),
        snapshot.content_type.clone().unwrap_or_default(),
    )
}

fn decode_snapshot(row: &Value) -> ApiResult<Snapshot> {
    let text_field = |name: &str| row.get(name).and_then(Value::as_str).map(str::to_owned);
    let status_u = row
        .get("response_status")
        .and_then(Value::as_i64)
        .ok_or_else(|| {
            ApiError::new(500, "IDEMPOTENCY_CORRUPT", "stored response status missing")
        })?;
    let content_type = text_field("response_content_type").filter(|value| !value.is_empty());
    let body_b64 = text_field("response_body_base64").unwrap_or_default();
    let body = base64::engine::general_purpose::STANDARD
        .decode(body_b64.as_bytes())
        .map_err(|_| {
            ApiError::new(
                500,
                "IDEMPOTENCY_CORRUPT",
                "stored response body is corrupt",
            )
        })?;
    let mut headers = Vec::new();
    if let Some(raw) = text_field("response_headers_json") {
        if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) {
            for item in items {
                if let (Some(name), Some(value)) = (
                    item.get("name").and_then(Value::as_str),
                    item.get("value").and_then(Value::as_str),
                ) {
                    headers.push((name.to_owned(), value.to_owned()));
                }
            }
        }
    }
    Ok(Snapshot {
        status: status_u.clamp(100, 599) as u16,
        content_type,
        headers,
        body,
    })
}

/// Looks up and claims an idempotency key atomically.
pub fn begin_claim(
    db: &Db,
    scope: &str,
    endpoint: &str,
    execution_plane: &str,
    idempotency_key: &str,
    request_hash: &str,
    ttl_seconds: i64,
) -> ApiResult<BeginOutcome> {
    let key = idempotency_key.trim();
    if key.is_empty() || key.len() > 255 {
        return Err(ApiError::new(
            400,
            "INVALID_IDEMPOTENCY_KEY",
            "Idempotency-Key must be 1-255 characters",
        ));
    }
    db.transaction(|connection| {
        let now = now_iso();
        let existing: Option<Value> = connection
            .query_row(
                "SELECT * FROM fake_idempotency_keys
                 WHERE scope = ? AND endpoint = ? AND idempotency_key = ? AND execution_plane = ?",
                crate::params![scope, endpoint, key, execution_plane],
                |row| {
                    let mut map = serde_json::Map::new();
                    let names = row.column_names();
                    for (index, name) in names.enumerate() {
                        let value: SqlValue = row.get(index)?;
                        map.insert(name.to_owned(), crate::db::sql_to_json(value));
                    }
                    Ok(Value::Object(map))
                },
            )
            .optional()?;
        if let Some(row) = existing {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let expires_at = row
                .get("expires_at")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if expires_at <= now.as_str() {
                connection.execute(
                    "DELETE FROM fake_idempotency_keys WHERE id = ?",
                    crate::params![id],
                )?;
            } else {
                let stored_hash = row
                    .get("request_hash")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if stored_hash != request_hash {
                    return Err(ApiError::new(
                        409,
                        "IDEMPOTENCY_CONFLICT",
                        "Idempotency-Key was already used with a different request",
                    ));
                }
                let state = row.get("state").and_then(Value::as_str).unwrap_or_default();
                if state == STATE_IN_PROGRESS {
                    let updated_at_value = row
                        .get("updated_at")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let stale = chrono::DateTime::parse_from_rfc3339(updated_at_value)
                        .map(|instant| {
                            chrono::Utc::now() - instant.with_timezone(&chrono::Utc)
                                > chrono::Duration::seconds(120)
                        })
                        .unwrap_or(false);
                    if !stale {
                        return Err(ApiError::new(
                            409,
                            "IDEMPOTENCY_IN_PROGRESS",
                            "A request with this Idempotency-Key is still in progress",
                        ));
                    }
                    // Recover a claim abandoned by a crashed/restarted worker after its lease.
                    connection.execute(
                        "DELETE FROM fake_idempotency_keys WHERE id = ?",
                        crate::params![id],
                    )?;
                } else {
                    return Ok(BeginOutcome::Replay(decode_snapshot(&row)?));
                }
            }
        }
        let id = uuid_v7();
        let provider = scope.strip_prefix("provider:").unwrap_or(scope);
        connection.execute(
            "INSERT INTO fake_idempotency_keys
               (id, scope, provider, endpoint, gateway_code, execution_plane, idempotency_key,
                request_hash, state, response_status, response_content_type,
                response_headers_json, response_body_base64, created_at, updated_at, expires_at)
             VALUES (?,?,?,?,NULL,?,?,?,?,NULL,NULL,NULL,NULL,?,?,?)",
            crate::params![
                id,
                scope,
                provider,
                endpoint,
                execution_plane,
                key,
                request_hash,
                STATE_IN_PROGRESS,
                now,
                now_iso(),
                expires_in(ttl_seconds),
            ],
        )?;
        Ok(BeginOutcome::Claimed(id))
    })
}

/// Stores the completed response for a claimed key.
pub fn complete_claim(db: &Db, claim_id: &str, snapshot: &Snapshot) -> ApiResult<()> {
    let (headers_json, body_b64, content_type) = encode_snapshot(snapshot);
    db.execute(
        "UPDATE fake_idempotency_keys
            SET state = ?, response_status = ?, response_content_type = ?,
                response_headers_json = ?, response_body_base64 = ?, updated_at = ?
          WHERE id = ?",
        vec![
            text(STATE_COMPLETED),
            int(i64::from(snapshot.status)),
            text(content_type),
            text(headers_json),
            text(body_b64),
            text(now_iso()),
            text(claim_id),
        ],
    )?;
    Ok(())
}

/// Releases an incomplete claim so a retry can execute (errors, 5xx, socket aborts).
pub fn abort_claim(db: &Db, claim_id: &str) -> ApiResult<()> {
    db.execute(
        "DELETE FROM fake_idempotency_keys WHERE id = ? AND state = ?",
        vec![text(claim_id), text(STATE_IN_PROGRESS)],
    )?;
    Ok(())
}

/// Purges expired idempotency records (called opportunistically by background loops).
pub fn purge_expired(db: &Db) -> ApiResult<i64> {
    let now = now_iso();
    let statement = db.with(|connection| {
        Ok(connection.execute(
            "DELETE FROM fake_idempotency_keys WHERE expires_at <= ?",
            crate::params![now],
        )?)
    })?;
    Ok(statement as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_changes_with_body_method_path_and_query() {
        let query = BTreeMap::new();
        let base = request_fingerprint("POST", "/rails/edfali/verify", &query, b"{\"a\":1}");
        let other_body = request_fingerprint("POST", "/rails/edfali/verify", &query, b"{\"a\":2}");
        let mut other_query = query.clone();
        other_query.insert("x".to_owned(), "1".to_owned());
        let with_query =
            request_fingerprint("POST", "/rails/edfali/verify", &other_query, b"{\"a\":1}");
        assert_ne!(base, other_body);
        assert_ne!(base, with_query);
        assert_eq!(
            base,
            request_fingerprint("POST", "/rails/edfali/verify", &query, b"{\"a\":1}")
        );
    }

    #[test]
    fn replay_conflict_inflight_expiry_and_completion() {
        let db = Db::memory().expect("db");
        let hash = request_fingerprint("POST", "/x", &BTreeMap::new(), b"{}");
        let BeginOutcome::Claimed(claim) = begin_claim(
            &db,
            "provider:edfali",
            "POST /x",
            "SANDBOX",
            "key-1",
            &hash,
            3600,
        )
        .expect("claim") else {
            panic!("expected claim");
        };
        // In-flight duplicate returns 409.
        let err = begin_claim(
            &db,
            "provider:edfali",
            "POST /x",
            "SANDBOX",
            "key-1",
            &hash,
            3600,
        )
        .expect_err("inflight");
        assert_eq!(err.status, 409);
        assert_eq!(err.code, "IDEMPOTENCY_IN_PROGRESS");
        // Different body with same key returns 409 conflict.
        let other_hash = request_fingerprint("POST", "/x", &BTreeMap::new(), b"{\"b\":2}");
        let err = begin_claim(
            &db,
            "provider:edfali",
            "POST /x",
            "SANDBOX",
            "key-1",
            &other_hash,
            3600,
        )
        .expect_err("conflict");
        assert_eq!(err.status, 409);
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        // Complete and replay.
        let snapshot = Snapshot {
            status: 201,
            content_type: Some("application/json".to_owned()),
            headers: vec![("x-test".to_owned(), "yes".to_owned())],
            body: b"{\"ok\":true}".to_vec(),
        };
        complete_claim(&db, &claim, &snapshot).expect("complete");
        let replay = begin_claim(
            &db,
            "provider:edfali",
            "POST /x",
            "SANDBOX",
            "key-1",
            &hash,
            3600,
        )
        .expect("replay");
        match replay {
            BeginOutcome::Replay(stored) => {
                assert_eq!(stored.status, 201);
                assert_eq!(stored.body, snapshot.body);
                assert_eq!(stored.headers, snapshot.headers);
                assert_eq!(stored.content_type.as_deref(), Some("application/json"));
            }
            _ => panic!("expected replay"),
        }
        // Different plane is an independent key.
        let other_plane = begin_claim(
            &db,
            "provider:edfali",
            "POST /x",
            "LIVE",
            "key-1",
            &hash,
            3600,
        )
        .expect("other plane");
        assert!(matches!(other_plane, BeginOutcome::Claimed(_)));
        // Expired claim is discarded and replaced.
        let expired = begin_claim(
            &db,
            "provider:edfali",
            "POST /y",
            "SANDBOX",
            "key-exp",
            &hash,
            3600,
        )
        .expect("claim");
        let BeginOutcome::Claimed(expired_id) = expired else {
            panic!();
        };
        db.execute(
            "UPDATE fake_idempotency_keys SET expires_at = '2000-01-01T00:00:00.000Z' WHERE id = ?",
            vec![text(expired_id)],
        )
        .expect("expire");
        let replaced = begin_claim(
            &db,
            "provider:edfali",
            "POST /y",
            "SANDBOX",
            "key-exp",
            &other_hash,
            3600,
        )
        .expect("replace");
        assert!(matches!(replaced, BeginOutcome::Claimed(_)));
        // Abort removes an in-progress claim so a retry executes again.
        let BeginOutcome::Claimed(abort_id) = begin_claim(
            &db,
            "control",
            "POST /z",
            "SANDBOX",
            "key-abort",
            &hash,
            3600,
        )
        .expect("claim") else {
            panic!();
        };
        abort_claim(&db, &abort_id).expect("abort");
        assert!(matches!(
            begin_claim(
                &db,
                "control",
                "POST /z",
                "SANDBOX",
                "key-abort",
                &hash,
                3600
            )
            .expect("retry"),
            BeginOutcome::Claimed(_)
        ));
        let provider: Option<String> = db
            .query_one_json(
                "SELECT provider FROM fake_idempotency_keys WHERE scope = 'provider:edfali' LIMIT 1",
                vec![],
            )
            .expect("query")
            .and_then(|row| row.get("provider").and_then(Value::as_str).map(str::to_owned));
        assert_eq!(provider.as_deref(), Some("edfali"));
        assert_eq!(purge_expired(&db).expect("purge"), 0);
    }
}
