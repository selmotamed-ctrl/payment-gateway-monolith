//! Admin ledger checkpoint / shard scale / shard repair writes (P7-T04).
//!
//! Port of the write half of `core-back/api/internal/adminLedger.ts`:
//!
//! | Route | Authority | TS origin |
//! | :--- | :--- | :--- |
//! | `POST /internal/admin/finance/gl-accounts/:id/checkpoint` | `finance:write` | `adminLedger.ts:362` |
//! | `POST /internal/admin/finance/gl-accounts/:id/shards/:shardId/repair` | `finance:write` | `adminLedger.ts:491` |
//! | `POST /internal/admin/finance/gl-accounts/:id/shards/:shardId/repair/request` | `finance:write` | `adminLedger.ts:521` |
//! | `POST /internal/admin/finance/gl-accounts/:id/shards/scale` | `finance:write` | `adminLedger.ts:438` |
//!
//! All four are staff sessions with a 1 MiB JSON body.
//!
//! ## Where the work lives
//!
//! - **checkpoint** calls the same `pg_workers::CheckpointService::captureAccount` the automatic
//!   `LedgerCheckpointWorker` uses: one verified, O(delta), lock-free capture per shard. A shard whose
//!   lines do not add up is refused (409 naming that shard) while the shards that were fine have
//!   already moved, exactly like the TS handler.
//! - **repair** previews with `pg_ledger::plan_shard_repair` inside the repair transaction (before any
//!   shard lock) and applies with `pg_ledger::apply_shard_repair` under `lock_timeout 10s` /
//!   `statement_timeout 120s`. The apply re-plans and refuses (`SHARD_REPAIR_PLAN_CHANGED`) when the
//!   shard no longer hashes to the `planHash` the operator previewed. Only `RECOMPUTE` is allowed on
//!   this single-user path; a damaged sequence answers `SHARD_REPAIR_NEEDS_APPROVAL`.
//! - **repair/request** creates the `GL_SHARD_REPAIR` approval bound to the previewed plan hash
//!   (maker ≠ checker is enforced later by the approvals flow) and audits the request.
//! - **scale** is `applyShardWidth`: one transaction takes `FOR NO KEY UPDATE` on the account row
//!   (which does not conflict with the `KEY SHARE` every journal-line insert takes through its
//!   foreign key), updates `shard_count`/`shard_scaled_at`, eagerly creates the missing shard rows and
//!   writes the `GL_ACCOUNT_SHARDS_SCALED` audit row.
//!
//! The three shard routes answer the account snapshot plus their own fields, the same shape the read
//! routes return. `gl_account_snapshot` mirrors `journal.rs` (the read module's copy is private to
//! that module); consolidate the two when the aggregator is next edited.
//!
//! After a repair the open per-shard operator case stays OPEN for a person to review and resolve; the
//! shared `pg_workers` helper only extends its notes. Money is `rust_decimal::Decimal` (balances leave
//! as `Money4`), sequence numbers as strings.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_domain_ledger::ShardRepairKind;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::validation::Issue;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_workers::cases::{annotate_open_case, ledger_shard_subject_key, CaseKind};
use pg_workers::{CheckpointService, ShardCaptureStatus};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::routes::common::json_response;
use crate::routes::write_support::{
    create_approval_on, write_audit_on, write_audit_with_approval_on, AuditActor,
};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

use super::support::{
    gl_account_id, gl_account_shard, iso_utc, load_checkpoint_summary, load_live_balances, money4,
    money4_text, natural_balance, sqlx_error,
};

const FINANCE_WRITE: &[&str] = &["finance:write"];
const JSON_LIMIT: u64 = MAX_JSON_BODY_BYTES_DEFAULT;
const REPAIR_LOCK_TIMEOUT: &str = "10s";
const REPAIR_STATEMENT_TIMEOUT: &str = "120s";
/// `APPROVAL_PENDING_STATES` (`lib/approvalQueue.ts:12`).
const APPROVAL_PENDING_STATES: [&str; 2] = ["DRAFT", "PENDING_REVIEW"];
/// The three spellings `approvalSubjectTypeVariants("GL_SHARD_REPAIR")` produces.
const GL_SHARD_REPAIR_VARIANTS: [&str; 3] = ["GL_SHARD_REPAIR", "GlShardRepair", "gl_shard_repair"];

const CHECKPOINT_PATH: &str = "/internal/admin/finance/gl-accounts/:id/checkpoint";
const SCALE_PATH: &str = "/internal/admin/finance/gl-accounts/:id/shards/scale";
const REPAIR_PATH: &str = "/internal/admin/finance/gl-accounts/:id/shards/:shardId/repair";
const REPAIR_REQUEST_PATH: &str =
    "/internal/admin/finance/gl-accounts/:id/shards/:shardId/repair/request";

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            CHECKPOINT_PATH,
            "core-back/api/internal/adminLedger.ts:362",
            checkpoint_handler,
        ),
        mounted(
            SCALE_PATH,
            "core-back/api/internal/adminLedger.ts:438",
            scale_handler,
        ),
        mounted(
            REPAIR_PATH,
            "core-back/api/internal/adminLedger.ts:491",
            repair_handler,
        ),
        mounted(
            REPAIR_REQUEST_PATH,
            "core-back/api/internal/adminLedger.ts:521",
            repair_request_handler,
        ),
    ]
}

fn mounted(path: &str, origin: &str, handler: CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("POST", path, Channel::Admin, Authn::Session, origin)
            .authorities(FINANCE_WRITE)
            .body(BodyRule::Json { limit: JSON_LIMIT }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

macro_rules! json_handler {
    ($name:ident, $inner:path) => {
        fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal, payload).await {
                    Ok((status, value)) => {
                        let status = ntex::http::StatusCode::from_u16(status)
                            .unwrap_or(ntex::http::StatusCode::OK);
                        json_response(status, &value)
                    }
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

fn audit_enabled(state: &AppState) -> bool {
    state.pools.audit.is_some()
}

// ---------------------------------------------------------------------------------------------
// Request plumbing
// ---------------------------------------------------------------------------------------------

/// `request.body ?? {}` with the Express parser semantics the other admin writes use.
async fn read_body_or_empty(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(Value::Object(Map::new()));
    };
    if crate::http::is_json_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
        if bytes.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(b'{') | Some(b'[')) {
            return Err(ApiError::malformed_json());
        }
        return crate::http::parse_json_body(bytes.as_ref());
    }
    if crate::http::is_urlencoded_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return Ok(Value::Object(map));
    }
    Ok(Value::Object(Map::new()))
}

/// A minimal zod-shaped body builder. Every getter records issues instead of returning early, so one
/// response lists every problem of the body like `parseOrThrow`.
struct Body {
    map: Map<String, Value>,
    issues: Vec<Issue>,
}

impl Body {
    fn new(value: Value, allowed: &[&str]) -> Result<Self, ApiError> {
        let map = match value {
            Value::Null => Map::new(),
            Value::Object(map) => map,
            _ => {
                return Err(ApiError::invalid_body(json!([Issue::invalid_type(
                    Vec::new(),
                    "object"
                )])))
            }
        };
        let mut issues = Vec::new();
        let unknown: Vec<String> = map
            .keys()
            .filter(|key| !allowed.contains(&key.as_str()))
            .cloned()
            .collect();
        if !unknown.is_empty() {
            issues.push(Issue::unrecognized_keys(Vec::new(), unknown));
        }
        Ok(Self { map, issues })
    }

    fn finish(self) -> Result<(), ApiError> {
        if self.issues.is_empty() {
            return Ok(());
        }
        Err(ApiError::invalid_body(
            serde_json::to_value(&self.issues).unwrap_or_else(|_| json!([])),
        ))
    }

    fn raw(&self, key: &str) -> Option<&Value> {
        self.map.get(key)
    }

    /// `z.string().trim().min(min).max(max)`; a missing key is `invalid_type` when `required`.
    fn text(&mut self, key: &str, min: usize, max: usize, required: bool) -> Option<String> {
        let Some(value) = self.map.get(key) else {
            if required {
                self.issues
                    .push(Issue::invalid_type(vec![key.to_owned()], "string"));
            }
            return None;
        };
        let Some(raw) = value.as_str() else {
            self.issues
                .push(Issue::invalid_type(vec![key.to_owned()], "string"));
            return None;
        };
        let trimmed = raw.trim();
        if trimmed.chars().count() < min {
            self.issues.push(Issue::too_small(
                vec![key.to_owned()],
                i64::try_from(min).unwrap_or(i64::MAX),
                true,
            ));
            return None;
        }
        if trimmed.chars().count() > max {
            self.issues.push(Issue::too_big(
                vec![key.to_owned()],
                i64::try_from(max).unwrap_or(i64::MAX),
                true,
            ));
            return None;
        }
        Some(trimmed.to_owned())
    }

    /// A string that must also satisfy `valid`; the raw (untrimmed) value is returned.
    fn pattern(&mut self, key: &str, valid: bool, message: &str) -> Option<String> {
        let Some(raw) = self.map.get(key).and_then(Value::as_str) else {
            self.issues
                .push(Issue::invalid_type(vec![key.to_owned()], "string"));
            return None;
        };
        if !valid {
            self.issues
                .push(Issue::custom(vec![key.to_owned()], message));
            return None;
        }
        Some(raw.to_owned())
    }

    /// `z.number().int().min(min).max(max)`.
    fn integer(&mut self, key: &str, min: i64, max: i64) -> Option<i64> {
        let Some(value) = self.map.get(key) else {
            self.issues
                .push(Issue::invalid_type(vec![key.to_owned()], "int"));
            return None;
        };
        let Some(number) = value.as_i64() else {
            self.issues
                .push(Issue::invalid_type(vec![key.to_owned()], "int"));
            return None;
        };
        if number < min {
            self.issues
                .push(Issue::too_small(vec![key.to_owned()], min, true));
            return None;
        }
        if number > max {
            self.issues
                .push(Issue::too_big(vec![key.to_owned()], max, true));
            return None;
        }
        Some(number)
    }

    /// `z.array(z.string().max(64)).max(10).optional()`.
    fn string_list(&mut self, key: &str) -> Vec<String> {
        let Some(value) = self.map.get(key) else {
            return Vec::new();
        };
        let Some(items) = value.as_array() else {
            self.issues
                .push(Issue::invalid_type(vec![key.to_owned()], "array"));
            return Vec::new();
        };
        if items.len() > 10 {
            self.issues
                .push(Issue::too_big(vec![key.to_owned()], 10, true));
            return Vec::new();
        }
        let mut out = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let Some(text) = item.as_str() else {
                self.issues.push(Issue::invalid_type(
                    vec![key.to_owned(), index.to_string()],
                    "string",
                ));
                return Vec::new();
            };
            if text.chars().count() > 64 {
                self.issues.push(Issue::too_big(
                    vec![key.to_owned(), index.to_string()],
                    64,
                    true,
                ));
                return Vec::new();
            }
            out.push(text.to_owned());
        }
        out
    }
}

/// The `:id` and `:shardId` of a shard route.
fn account_shard(request: &HttpRequest) -> Result<(Uuid, i32), ApiError> {
    let (account, shard) = gl_account_shard(request)?;
    Ok((account, i32::try_from(shard).unwrap_or_default()))
}

#[derive(Debug, Clone)]
struct AccountFacts {
    account_type: String,
    currency: String,
}

async fn load_account(pool: &PgPool, id: Uuid) -> Result<AccountFacts, ApiError> {
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT account_type::text AS account_type, currency::text AS currency
         FROM gl_accounts WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(sqlx_error)?
    .ok_or_else(gl_account_missing)?;
    Ok(AccountFacts {
        account_type: row.try_get("account_type").map_err(sqlx_error)?,
        currency: row.try_get("currency").map_err(sqlx_error)?,
    })
}

fn gl_account_missing() -> ApiError {
    ApiError::new(404, "GL_ACCOUNT_NOT_FOUND", "The GL account does not exist")
}

fn shard_missing() -> ApiError {
    ApiError::new(404, "GL_SHARD_NOT_FOUND", "The shard does not exist")
}

fn ledger_error(error: pg_ledger::LedgerError) -> ApiError {
    use pg_ledger::LedgerError;
    match &error {
        LedgerError::ShardNotFound { .. } => shard_missing(),
        LedgerError::RepairPlanChanged => ApiError::new(
            409,
            "SHARD_REPAIR_PLAN_CHANGED",
            "The shard changed since the repair was previewed; preview it again",
        ),
        LedgerError::RepairNeedsApproval => ApiError::new(
            409,
            "SHARD_REPAIR_NEEDS_APPROVAL",
            "The shard's sequence is damaged: re-baselining it needs a second person's approval",
        ),
        _ => {
            tracing::error!(code = error.code(), error = %error, "admin ledger write failed");
            ApiError::server_error()
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The account snapshot (`journal.rs::gl_account_snapshot` is private to the read module)
// ---------------------------------------------------------------------------------------------

async fn gl_account_snapshot(state: &AppState, id: Uuid) -> Result<Value, ApiError> {
    use sqlx::Row;
    let pool = &state.pools.main;
    let account = sqlx::query(
        "SELECT id, account_type::text AS account_type, owner_id, currency::text AS currency,
                gateway_id, shard_count, shard_scaled_at
         FROM gl_accounts WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(sqlx_error)?
    .ok_or_else(gl_account_missing)?;

    let balances = load_live_balances(pool, Some(&[id])).await?;
    let live = balances.first();
    let summary = load_checkpoint_summary(pool, id).await?;

    let shards = sqlx::query(
        "SELECT s.shard_id, s.current_balance::text AS current_balance,
                s.line_seq::text AS line_seq, s.updated_at,
                COALESCE(c.checkpoint_balance, 0)::text AS checkpoint_balance,
                COALESCE(c.checkpoint_seq, 0)::text AS checkpoint_seq, c.checkpoint_at,
                COALESCE(c.status, 'OK') AS status, c.failure_kind,
                COALESCE(c.consecutive_failures, 0) AS consecutive_failures
         FROM gl_account_shards s
         LEFT JOIN gl_shard_checkpoints c
                ON c.gl_account_id = s.gl_account_id AND c.shard_id = s.shard_id
         WHERE s.gl_account_id = $1::uuid
         ORDER BY s.shard_id ASC",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(sqlx_error)?;

    let account_type: String = account.try_get("account_type").map_err(sqlx_error)?;
    let natural = live.map_or(Decimal::ZERO, |balance| balance.balance);
    let mut shards_json = Vec::with_capacity(shards.len());
    for shard in &shards {
        let line_seq = parse_i64(&shard.try_get::<String, _>("line_seq").map_err(sqlx_error)?);
        let checkpoint_seq = parse_i64(
            &shard
                .try_get::<String, _>("checkpoint_seq")
                .map_err(sqlx_error)?,
        );
        shards_json.push(json!({
            "shardId": shard.try_get::<i16, _>("shard_id").map_err(sqlx_error)?,
            "currentBalance": money4_text(Some(&shard.try_get::<String, _>("current_balance").map_err(sqlx_error)?)),
            "lineSeq": line_seq.to_string(),
            "checkpointBalance": money4_text(Some(&shard.try_get::<String, _>("checkpoint_balance").map_err(sqlx_error)?)),
            "checkpointSeq": checkpoint_seq.to_string(),
            "checkpointAt": shard.try_get::<Option<DateTime<Utc>>, _>("checkpoint_at").map_err(sqlx_error)?.map(iso_utc),
            "pendingLines": (line_seq - checkpoint_seq).to_string(),
            "status": shard.try_get::<String, _>("status").map_err(sqlx_error)?,
            "failureKind": shard.try_get::<Option<String>, _>("failure_kind").map_err(sqlx_error)?,
            "consecutiveFailures": shard.try_get::<i32, _>("consecutive_failures").map_err(sqlx_error)?,
            "updatedAt": iso_utc(shard.try_get::<DateTime<Utc>, _>("updated_at").map_err(sqlx_error)?),
        }));
    }

    let checkpoint = summary.unwrap_or_default();
    Ok(json!({
        "account": {
            "id": account.try_get::<Uuid, _>("id").map_err(sqlx_error)?,
            "accountType": account_type.clone(),
            "ownerId": account.try_get::<Option<String>, _>("owner_id").map_err(sqlx_error)?,
            "currency": account.try_get::<String, _>("currency").map_err(sqlx_error)?,
            "gatewayId": account.try_get::<Option<Uuid>, _>("gateway_id").map_err(sqlx_error)?,
            "checkpointBalance": money4(checkpoint.checkpoint_balance),
            "checkpointAt": checkpoint.checkpoint_at.map(iso_utc),
            "shardCount": account.try_get::<i16, _>("shard_count").map_err(sqlx_error)?,
            "shardScaledAt": account.try_get::<Option<DateTime<Utc>>, _>("shard_scaled_at").map_err(sqlx_error)?.map(iso_utc),
        },
        "liveBalance": money4(natural_balance(&account_type, natural)),
        "naturalBalance": money4(natural),
        "balanceSource": "shards",
        "checkpoint": {
            "status": checkpoint.status,
            "pendingLines": checkpoint.pending_lines,
            "shardsBehind": checkpoint.shards_behind,
        },
        "shards": shards_json,
    }))
}

fn parse_i64(value: &str) -> i64 {
    value.parse().unwrap_or_default()
}

/// The snapshot with `checkpoint.shardsAdvanced`/`checkpoint.linesCovered` added.
fn snapshot_with_coverage(snapshot: &Value, shards_advanced: usize, lines_covered: i64) -> Value {
    let mut snapshot = snapshot.clone();
    if let Value::Object(map) = &mut snapshot {
        let checkpoint = map.entry("checkpoint").or_insert_with(|| json!({}));
        if let Value::Object(checkpoint) = checkpoint {
            checkpoint.insert("shardsAdvanced".to_owned(), json!(shards_advanced));
            checkpoint.insert("linesCovered".to_owned(), json!(lines_covered.to_string()));
        }
    }
    snapshot
}

// ---------------------------------------------------------------------------------------------
// POST /finance/gl-accounts/:id/checkpoint
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct CheckpointBody {
    reason: String,
    checklist: Vec<String>,
}

fn parse_checkpoint_body(value: Value) -> Result<CheckpointBody, ApiError> {
    let mut body = Body::new(value, &["reason", "checklist"])?;
    let reason = body.text("reason", 10, 500, true).unwrap_or_default();
    let checklist = body.string_list("checklist");
    body.finish()?;
    Ok(CheckpointBody { reason, checklist })
}

async fn checkpoint(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let id = gl_account_id(request)?;
    let body = parse_checkpoint_body(read_body_or_empty(request, payload).await?)?;
    let account = load_account(&state.pools.main, id).await?;
    let before = load_checkpoint_summary(&state.pools.main, id)
        .await?
        .unwrap_or_default();
    let results = CheckpointService::new(state.pools.main.clone())
        .capture_account(id)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "checkpoint capture failed");
            ApiError::server_error()
        })?;
    let failed = results
        .iter()
        .find(|result| result.status.is_failure())
        .cloned();
    let advanced: Vec<_> = results
        .iter()
        .filter(|result| result.status == ShardCaptureStatus::Advanced)
        .cloned()
        .collect();
    let lines_covered: i64 = advanced.iter().map(|result| result.lines_covered).sum();
    let after = load_checkpoint_summary(&state.pools.main, id)
        .await?
        .unwrap_or_default();

    let mut tx = state.pools.main.begin().await.map_err(sqlx_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GL_ACCOUNT_CHECKPOINT_TRIGGERED",
        "GL_ACCOUNT",
        &id.to_string(),
        json!({
            "checkpointBalance": money4(before.checkpoint_balance),
            "checkpointAt": before.checkpoint_at.map(iso_utc),
            "pendingLines": before.pending_lines,
        }),
        json!({
            "checkpointBalance": money4(after.checkpoint_balance),
            "checkpointAt": after.checkpoint_at.map(iso_utc),
            "pendingLines": after.pending_lines,
            "shardsAdvanced": advanced.len(),
            "linesCovered": lines_covered.to_string(),
            "failedShard": failed.as_ref().map(|result| json!({
                "shardId": result.shard_id,
                "kind": result.status.as_str(),
                "drift": money4(result.drift),
            })),
            "accountType": account.account_type,
            "currency": account.currency,
            "reason": body.reason,
            "checklist": body.checklist,
        }),
    )
    .await?;
    tx.commit().await.map_err(sqlx_error)?;

    if let Some(failed) = failed {
        let message = if failed.status == ShardCaptureStatus::Gap {
            "A shard's journal lines are not gapless; its checkpoint was refused"
        } else {
            "The shard total differs from the journal total; its checkpoint was refused"
        };
        return Err(
            ApiError::new(409, "LEDGER_SHARD_PARITY_MISMATCH", message).with_details(json!({
                "glAccountId": id,
                "shardId": failed.shard_id,
                "kind": failed.status.as_str(),
                "shardTotal": money4(failed.balance),
                "journalTotal": money4(failed.balance - failed.drift),
                "drift": money4(failed.drift),
                "linesFound": failed.lines_found.to_string(),
                "linesExpected": (failed.line_seq - failed.previous_seq).to_string(),
            })),
        );
    }

    let snapshot = gl_account_snapshot(state, id).await?;
    Ok((
        200,
        snapshot_with_coverage(&snapshot, advanced.len(), lines_covered),
    ))
}

// ---------------------------------------------------------------------------------------------
// POST /finance/gl-accounts/:id/shards/scale
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ScaleBody {
    width: i64,
    reason: String,
}

fn parse_scale_body(value: Value) -> Result<ScaleBody, ApiError> {
    let mut body = Body::new(value, &["width", "reason"])?;
    let width = body.integer("width", 1, 256).unwrap_or_default();
    let reason = body.text("reason", 10, 500, true).unwrap_or_default();
    body.finish()?;
    Ok(ScaleBody { width, reason })
}

async fn apply_shard_width(
    state: &AppState,
    id: Uuid,
    account: &AccountFacts,
    body: &ScaleBody,
    actor: &AuditActor,
) -> Result<(i64, i64), ApiError> {
    use sqlx::Row;
    let new_width = body.width;
    let mut tx = state.pools.main.begin().await.map_err(sqlx_error)?;
    let row =
        sqlx::query("SELECT shard_count FROM gl_accounts WHERE id = $1::uuid FOR NO KEY UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(sqlx_error)?
            .ok_or_else(gl_account_missing)?;
    let old_width = i64::from(row.try_get::<i16, _>("shard_count").map_err(sqlx_error)?);
    if old_width == new_width {
        return Ok((old_width, old_width));
    }
    if new_width < old_width {
        return Err(ApiError::new(
            409,
            "SHARD_WIDTH_CANNOT_SHRINK",
            "Shard width is monotonically non-decreasing; narrowing an account would strand existing shard history",
        )
        .with_details(json!({
            "glAccountId": id,
            "oldWidth": old_width,
            "requestedWidth": new_width,
        })));
    }
    let now = Utc::now();
    sqlx::query(
        "UPDATE gl_accounts SET shard_count = $2::smallint, shard_scaled_at = $3, updated_at = $3
         WHERE id = $1::uuid",
    )
    .bind(id)
    .bind(i16::try_from(new_width).unwrap_or_default())
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(sqlx_error)?;
    if new_width > old_width {
        sqlx::query(
            "INSERT INTO gl_account_shards (gl_account_id, shard_id)
             SELECT $1::uuid, g.shard_id FROM generate_series($2::int, $3::int) AS g(shard_id)
             ON CONFLICT (gl_account_id, shard_id) DO NOTHING",
        )
        .bind(id)
        .bind(i32::try_from(old_width).unwrap_or_default())
        .bind(i32::try_from(new_width - 1).unwrap_or_default())
        .execute(&mut *tx)
        .await
        .map_err(sqlx_error)?;
    }
    write_audit_on(
        &mut tx,
        actor,
        audit_enabled(state),
        "GL_ACCOUNT_SHARDS_SCALED",
        "GL_ACCOUNT",
        &id.to_string(),
        json!({ "shardCount": old_width }),
        json!({
            "shardCount": new_width,
            "reason": body.reason,
            "automatic": false,
            "accountType": account.account_type,
            "currency": account.currency,
        }),
    )
    .await?;
    tx.commit().await.map_err(sqlx_error)?;
    Ok((old_width, new_width))
}

async fn scale(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let id = gl_account_id(request)?;
    let body = parse_scale_body(read_body_or_empty(request, payload).await?)?;
    let account = load_account(&state.pools.main, id).await?;
    let (old_width, new_width) = apply_shard_width(state, id, &account, &body, &actor).await?;
    if old_width == new_width {
        return Err(ApiError::new(
            409,
            "SHARD_WIDTH_UNCHANGED",
            "The account already routes over that many shards",
        )
        .with_details(json!({ "shardCount": old_width })));
    }
    let mut snapshot = gl_account_snapshot(state, id).await?;
    if let Value::Object(map) = &mut snapshot {
        map.insert(
            "scaled".to_owned(),
            json!({ "from": old_width, "to": new_width }),
        );
    }
    Ok((200, snapshot))
}

// ---------------------------------------------------------------------------------------------
// Shard repair
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct RepairBody {
    reason: String,
    plan_hash: String,
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn parse_repair_body(value: Value) -> Result<RepairBody, ApiError> {
    let mut body = Body::new(value, &["reason", "planHash"])?;
    let reason = body.text("reason", 10, 500, true).unwrap_or_default();
    let plan_hash = {
        let valid = body
            .raw("planHash")
            .and_then(Value::as_str)
            .is_some_and(is_sha256_hex);
        body.pattern(
            "planHash",
            valid,
            "Invalid string: must match /^[0-9a-f]{64}$/",
        )
        .unwrap_or_default()
    };
    body.finish()?;
    Ok(RepairBody { reason, plan_hash })
}

/// `serializeRepairPlan` (`ShardRepair.ts:618`): money as 4-decimal strings, sequences as strings.
fn serialize_repair_plan(plan: &pg_ledger::ShardRepairPlan) -> Value {
    json!({
        "glAccountId": plan.gl_account_id,
        "shardId": plan.shard_id,
        "needsRepair": plan.needs_repair,
        "kind": plan.kind.map(ShardRepairKind::as_str),
        "sequenceIntact": plan.sequence_intact,
        "status": plan.status,
        "consecutiveFailures": plan.consecutive_failures,
        "before": {
            "balance": money4(plan.before.balance),
            "lineSeq": plan.before.line_seq.to_string(),
            "checkpointBalance": money4(plan.before.checkpoint_balance),
            "checkpointSeq": plan.before.checkpoint_seq.to_string(),
            "baselineSeq": plan.before.baseline_seq.to_string(),
        },
        "journal": {
            "total": money4(plan.truth.total),
            "uptoCheckpoint": money4(plan.truth.upto_checkpoint),
            "linesAfterBaseline": plan.truth.lines_after_baseline.to_string(),
            "distinctAfterBaseline": plan.truth.distinct_after_baseline.to_string(),
            "highestSequence": plan.truth.max_seq.to_string(),
        },
        "after": {
            "balance": money4(plan.after.balance),
            "lineSeq": plan.after.line_seq.to_string(),
            "checkpointBalance": money4(plan.after.checkpoint_balance),
            "checkpointSeq": plan.after.checkpoint_seq.to_string(),
            "baselineSeq": plan.after.baseline_seq.to_string(),
        },
        "delta": money4(plan.delta),
        "planHash": plan.plan_hash,
    })
}

async fn repair(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let (id, shard_id) = account_shard(request)?;
    let body = parse_repair_body(read_body_or_empty(request, payload).await?)?;
    let mut tx = state.pools.main.begin().await.map_err(sqlx_error)?;
    // The TS apply bounds the lock and the statement; the deep read runs inside this transaction
    // but before any shard row is locked.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SET LOCAL lock_timeout = '{REPAIR_LOCK_TIMEOUT}'"
    )))
    .execute(&mut *tx)
    .await
    .map_err(sqlx_error)?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SET LOCAL statement_timeout = '{REPAIR_STATEMENT_TIMEOUT}'"
    )))
    .execute(&mut *tx)
    .await
    .map_err(sqlx_error)?;
    let input = pg_ledger::ApplyRepairInput {
        gl_account_id: id,
        shard_id,
        mode: pg_ledger::RepairMode::Manual,
        allowed_kinds: vec![ShardRepairKind::Recompute],
        expected_plan_hash: Some(body.plan_hash.clone()),
        reason: body.reason.clone(),
        actor_id: Some(actor.id),
        approval_request_id: None,
    };
    let result = pg_ledger::apply_shard_repair(&mut tx, &input)
        .await
        .map_err(ledger_error)?;
    if result.stale {
        return Err(ApiError::new(
            409,
            "SHARD_REPAIR_PLAN_CHANGED",
            "The shard changed while the repair was being applied; preview it again",
        )
        .with_details(json!({ "planHash": result.plan.plan_hash })));
    }
    if !result.repaired {
        return Err(ApiError::new(
            409,
            "SHARD_REPAIR_NOT_NEEDED",
            "The shard already matches its journal",
        )
        .with_details(json!({ "planHash": result.plan.plan_hash })));
    }
    let plan = &result.plan;
    let repair_id = result.repair_id;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GL_SHARD_REPAIRED",
        "GL_ACCOUNT",
        &id.to_string(),
        json!({
            "shardId": shard_id,
            "balance": money4(plan.before.balance),
            "lineSeq": plan.before.line_seq.to_string(),
            "checkpointSeq": plan.before.checkpoint_seq.to_string(),
            "status": plan.status,
        }),
        json!({
            "shardId": shard_id,
            "kind": plan.kind.map(ShardRepairKind::as_str),
            "mode": "MANUAL",
            "balance": money4(plan.after.balance),
            "delta": money4(plan.delta),
            "lineSeq": plan.after.line_seq.to_string(),
            "baselineSeq": plan.after.baseline_seq.to_string(),
            "planHash": plan.plan_hash,
            "repairId": repair_id,
            "reason": body.reason,
        }),
    )
    .await?;
    // The per-shard case stays OPEN for a person; only its notes are extended.
    let kind = plan
        .kind
        .map(ShardRepairKind::as_str)
        .unwrap_or("RECOMPUTE");
    let note = format!(
        "[MANUAL] {kind} applied: balance {} -> {} (delta {}). Review and resolve this case.",
        money4(plan.before.balance),
        money4(plan.after.balance),
        money4(plan.delta)
    );
    let subject_key = ledger_shard_subject_key(&id.to_string(), shard_id);
    annotate_open_case(
        &mut tx,
        CaseKind::Mismatch,
        &subject_key,
        &note,
        Utc::now().naive_utc(),
    )
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "operator case annotation failed");
        ApiError::server_error()
    })?;
    tx.commit().await.map_err(sqlx_error)?;

    let snapshot = gl_account_snapshot(state, id).await?;
    let mut response = json!({
        "repaired": true,
        "repairId": repair_id,
        "plan": serialize_repair_plan(plan),
    });
    if let (Value::Object(map), Value::Object(snapshot)) = (&mut response, snapshot) {
        for (key, value) in snapshot {
            map.insert(key, value);
        }
    }
    Ok((200, response))
}

async fn repair_request(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    use sqlx::Row;
    let actor = AuditActor::from_request(principal, request)?;
    let (id, shard_id) = account_shard(request)?;
    let body = parse_repair_body(read_body_or_empty(request, payload).await?)?;

    let mut connection = state.pools.main.acquire().await.map_err(sqlx_error)?;
    let plan = pg_ledger::plan_shard_repair(&mut connection, id, shard_id)
        .await
        .map_err(ledger_error)?;
    drop(connection);
    if !plan.needs_repair || plan.kind.is_none() {
        return Err(ApiError::new(
            409,
            "SHARD_REPAIR_NOT_NEEDED",
            "The shard already matches its journal",
        ));
    }
    if plan.plan_hash != body.plan_hash {
        return Err(ApiError::new(
            409,
            "SHARD_REPAIR_PLAN_CHANGED",
            "The shard changed since the repair was previewed; preview it again",
        )
        .with_details(json!({ "planHash": plan.plan_hash })));
    }

    let subject_id = format!("{id}:{shard_id}");
    let variants: Vec<String> = GL_SHARD_REPAIR_VARIANTS
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    let pending_states: Vec<String> = APPROVAL_PENDING_STATES
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    let pending = sqlx::query(
        "SELECT id FROM approval_requests
         WHERE subject_type::text = ANY($1::text[]) AND subject_id = $2
           AND state::text = ANY($3::text[])
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(variants)
    .bind(subject_id.as_str())
    .bind(pending_states)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(sqlx_error)?;
    if let Some(row) = pending {
        let approval_id: Uuid = row.try_get("id").map_err(sqlx_error)?;
        return Err(ApiError::new(
            409,
            "SHARD_REPAIR_APPROVAL_PENDING",
            "A repair of this shard is already awaiting a checker",
        )
        .with_details(json!({ "approvalRequestId": approval_id })));
    }

    let kind = plan.kind.map(ShardRepairKind::as_str).unwrap_or_default();
    let mut tx = state.pools.main.begin().await.map_err(sqlx_error)?;
    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        "GL_SHARD_REPAIR",
        &subject_id,
        json!({
            "action": "GL_SHARD_REPAIR",
            "glAccountId": id,
            "shardId": shard_id,
            "kind": kind,
            "planHash": plan.plan_hash,
            "fromBalance": money4(plan.before.balance),
            "toBalance": money4(plan.after.balance),
            "delta": money4(plan.delta),
            "reason": body.reason,
        }),
        Some(&body.reason),
        "STANDARD",
        None,
        Some(Utc::now() + chrono::Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GL_SHARD_REPAIR_REQUESTED",
        "GL_ACCOUNT",
        &id.to_string(),
        json!({ "shardId": shard_id, "balance": money4(plan.before.balance) }),
        json!({
            "shardId": shard_id,
            "kind": kind,
            "toBalance": money4(plan.after.balance),
            "delta": money4(plan.delta),
            "planHash": plan.plan_hash,
            "reason": body.reason,
        }),
        Some(approval_id),
    )
    .await?;
    tx.commit().await.map_err(sqlx_error)?;

    Ok((
        202,
        json!({
            "approvalRequestId": approval_id,
            "state": "PENDING_REVIEW",
            "plan": serialize_repair_plan(&plan),
        }),
    ))
}

json_handler!(checkpoint_handler, checkpoint);
json_handler!(scale_handler, scale);
json_handler!(repair_handler, repair);
json_handler!(repair_request_handler, repair_request);

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint_json(reason: &str) -> Value {
        json!({ "reason": reason })
    }

    #[test]
    fn routes_are_admin_session_posts_with_finance_write() {
        let routes = routes();
        assert_eq!(routes.len(), 4);
        for route in &routes {
            assert_eq!(route.policy.method, "POST");
            assert_eq!(route.policy.channel, Channel::Admin);
            assert_eq!(route.policy.authn, Authn::Session);
            assert_eq!(route.guard, PrincipalGuard::Staff);
            assert_eq!(route.policy.authorities, vec!["finance:write".to_owned()]);
            assert!(!route.policy.ts_origin.trim().is_empty());
            assert!(matches!(route.handler, Handler::Custom(_)));
            assert_eq!(route.policy.body, BodyRule::Json { limit: JSON_LIMIT });
        }
    }

    #[test]
    fn checkpoint_reason_is_trimmed_and_bounded() {
        let body = parse_checkpoint_body(checkpoint_json("  a valid reason  ")).expect("valid");
        assert_eq!(body.reason, "a valid reason");
        assert!(parse_checkpoint_body(checkpoint_json("short")).is_err());
        assert!(parse_checkpoint_body(checkpoint_json(&"x".repeat(501))).is_err());
    }

    #[test]
    fn checkpoint_rejects_unknown_keys_and_oversized_checklists() {
        let error = parse_checkpoint_body(json!({
            "reason": "a valid reason",
            "extra": true,
        }))
        .expect_err("unknown key");
        assert_eq!(error.code, "INVALID_BODY");
        let body = parse_checkpoint_body(json!({
            "reason": "a valid reason",
            "checklist": ["ANY_STEP"],
        }))
        .expect("free checklist");
        assert_eq!(body.checklist, vec!["ANY_STEP".to_owned()]);
        assert!(parse_checkpoint_body(json!({
            "reason": "a valid reason",
            "checklist": vec!["x"; 11],
        }))
        .is_err());
    }

    #[test]
    fn scale_body_requires_an_integer_width_in_range() {
        let body =
            parse_scale_body(json!({ "width": 32, "reason": "capacity review" })).expect("valid");
        assert_eq!(body.width, 32);
        assert!(parse_scale_body(json!({ "width": 0, "reason": "capacity review" })).is_err());
        assert!(parse_scale_body(json!({ "width": 257, "reason": "capacity review" })).is_err());
        assert!(parse_scale_body(json!({ "width": 1.5, "reason": "capacity review" })).is_err());
        assert!(parse_scale_body(json!({ "width": "32", "reason": "capacity review" })).is_err());
        assert!(parse_scale_body(json!({ "width": 8, "reason": "short" })).is_err());
    }

    #[test]
    fn repair_body_requires_a_lowercase_sha256_plan_hash() {
        let hash = "a".repeat(64);
        let body = parse_repair_body(json!({ "reason": "journal mismatch", "planHash": hash }))
            .expect("valid");
        assert_eq!(body.plan_hash.len(), 64);
        assert!(
            parse_repair_body(json!({ "reason": "journal mismatch", "planHash": "abc" })).is_err()
        );
        assert!(parse_repair_body(json!({
            "reason": "journal mismatch",
            "planHash": "A".repeat(64),
        }))
        .is_err());
        assert!(is_sha256_hex(&"0123456789abcdef".repeat(4)));
        assert!(!is_sha256_hex("0123456789ABCDEF"));
    }

    #[test]
    fn the_repair_plan_serialisation_uses_strings_for_money_and_sequences() {
        let plan = pg_ledger::ShardRepairPlan {
            gl_account_id: Uuid::nil(),
            shard_id: 2,
            needs_repair: true,
            kind: Some(ShardRepairKind::Recompute),
            sequence_intact: true,
            status: "PARITY".to_owned(),
            consecutive_failures: 3,
            before: pg_ledger::ShardRepairState {
                balance: Decimal::new(995, 3),
                line_seq: 7,
                checkpoint_balance: Decimal::new(995, 3),
                checkpoint_seq: 7,
                baseline_seq: 0,
            },
            truth: pg_ledger::ShardRepairTruth {
                total: Decimal::new(1000, 3),
                upto_checkpoint: Decimal::new(1000, 3),
                lines_after_baseline: 7,
                distinct_after_baseline: 7,
                max_seq: 7,
            },
            after: pg_ledger::ShardRepairState {
                balance: Decimal::new(1000, 3),
                line_seq: 7,
                checkpoint_balance: Decimal::new(1000, 3),
                checkpoint_seq: 7,
                baseline_seq: 0,
            },
            delta: Decimal::new(5, 3),
            plan_hash: "b".repeat(64),
        };
        let json = serialize_repair_plan(&plan);
        assert_eq!(json["before"]["balance"], "0.9950");
        assert_eq!(json["after"]["balance"], "1.0000");
        assert_eq!(json["delta"], "0.0050");
        assert_eq!(json["before"]["lineSeq"], "7");
        assert_eq!(json["journal"]["highestSequence"], "7");
        assert_eq!(json["kind"], "RECOMPUTE");
        assert_eq!(json["planHash"], "b".repeat(64));
    }

    #[test]
    fn segment_parsing_finds_the_account_and_shard() {
        use ntex::web::test;
        let request = test::TestRequest::default()
            .uri("/internal/admin/finance/gl-accounts/018f0b4e-7a7b-7000-8000-000000000000/shards/3/repair")
            .to_http_request();
        let (account, shard) = account_shard(&request).expect("shard route");
        assert_eq!(account.to_string(), "018f0b4e-7a7b-7000-8000-000000000000");
        assert_eq!(shard, 3);
        let request = test::TestRequest::default()
            .uri("/internal/admin/finance/gl-accounts/not-a-uuid/shards/3/repair")
            .to_http_request();
        assert_eq!(
            account_shard(&request).expect_err("bad id").code,
            "GL_ACCOUNT_NOT_FOUND"
        );
        let request = test::TestRequest::default()
            .uri("/internal/admin/finance/gl-accounts/018f0b4e-7a7b-7000-8000-000000000000/shards/300/repair")
            .to_http_request();
        assert_eq!(
            account_shard(&request).expect_err("bad shard").code,
            "GL_SHARD_NOT_FOUND"
        );
    }
}
