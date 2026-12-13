//! Admin finance writes: adjustments, cash-outs, disputes, reconciliation and brand assets (P7-T04).
//!
//! Port of the write handlers of `core-back/api/internal/admin.ts`, the cash-out executor of
//! `core-back/engine/governance/GovernanceExecution.ts` and the statement parsing subset of
//! `core-back/engine/reconciliation/StatementIngestor.ts`:
//!
//! | Route | Authority | Body | TS origin |
//! | :--- | :--- | :--- | :--- |
//! | `POST /internal/admin/adjustments` | `finance:write` | JSON 1 MB | `admin.ts:18408` |
//! | `POST /internal/admin/cashouts/:id/process` | `cashout:review` | JSON 1 MB | `admin.ts:18698` |
//! | `POST /internal/admin/disputes` | `dispute:write` | JSON 1 MB | `admin.ts:18050` |
//! | `POST /internal/admin/disputes/:id/evidence` | `dispute:write` | JSON 1 MB | `admin.ts:17848` |
//! | `POST /internal/admin/disputes/:id/attachments` | `dispute:write` | raw 25 MB | `admin.ts:17937` |
//! | `DELETE /internal/admin/disputes/:id/attachments/:attachmentId` | `dispute:write` | none | `admin.ts:18028` |
//! | `POST /internal/admin/reconciliation/sources` | `reconciliation:write` | JSON 1 MB | `admin.ts:17092` |
//! | `PATCH /internal/admin/reconciliation/sources/:id` | `reconciliation:write` | JSON 1 MB | `admin.ts:17126` |
//! | `POST /internal/admin/reconciliation/upload` | `reconciliation:write` | raw 100 MB | `admin.ts:17530` |
//! | `POST /internal/admin/stats/export-audit` | `security:read` OR `security:write` | JSON 1 MB | `admin.ts:1521` |
//! | `POST /internal/admin/audit/client-export` | staff read/write union (see the port) | JSON 1 MB | `admin.ts:1583` |
//! | `POST /internal/admin/assets` | `gateway:write` | JSON 1 MB | `admin.ts:16857` |
//! | `POST /internal/admin/assets/upload` | `gateway:write` | raw 5 MB | `admin.ts:16901` |
//! | `DELETE /internal/admin/assets/:id` | `gateway:write` | none | `admin.ts:17011` |
//!
//! ## Transaction boundaries
//!
//! - **adjustment draft** — the `adjustments` row (`PENDING_REVIEW`), its `ADJUSTMENT` approval
//!   (STANDARD, 3 days) and the `ADJUSTMENT_DRAFTED` audit row commit together, exactly as the TS
//!   `$transaction`.
//! - **cash-out decision** — one transaction: the conditional state claim, the merchant-direct
//!   commission netting (AUTO-21/decision D8: the wallet advisory lock, the shard locks of the
//!   cash-out journal **and** every netting posting in one statement in the global `(account,
//!   shard)` order, the balance read, then `Dr MERCHANT_WALLET / Cr COMMISSION_RECEIVABLE` for
//!   `min(receivable, max(0, balance - open cash-outs))`), the PENDING_REVIEW adjustment, the
//!   `CASHOUT` posting (`Dr MERCHANT_WALLET / Cr TREASURY`, ref = the cash-out id), the terminal
//!   state, the `cashout.paid|failed` outbox row and the audit row. The flat
//!   `CASHOUT_PROCESS_CHECKLIST` audit row is written afterwards in its own transaction (TS
//!   `writeAudit(client, …)`). `COMMISSION_NETTING_AT_CASHOUT=false` skips the netting and
//!   `COMMISSION_NETTING_DRY_RUN=true` (the TS default) only audits what it would net.
//! - **dispute intake** — the request only queues an `ADJUSTMENT_EXECUTION`/`DISPUTE_INTAKE`
//!   background job and answers `202`; the job performs the dispute, reserve and chargeback work.
//! - **dispute evidence** — the status change and the audit row commit together.
//! - **attachment / asset uploads** — the bytes are staged OUTSIDE any transaction (STAGING row,
//!   then the encrypted blob), then one transaction creates the domain row and binds the lock; a
//!   failure discards the staged object (`PURGED`, blob to trash).
//! - **reconciliation upload** — staged file, then one transaction for run lookup/creation, the
//!   `RECON_RUN` bind and the `RECONCILIATION_RUN` job; `202` answers the run/job ids.
//!   `RECONCILIATION_UPLOAD_CHECKLIST` is audited afterwards.
//!
//! ## Object storage
//!
//! `RemoteMtlsBlobStore` (mTLS daemon) or `FsBlobStore` is selected by the shared
//! `routes::object_store::plan` (the same selection the read helpers use); the `pgos1` envelope and
//! keyring come from `pg_objstore` (no crypto is reimplemented here). A production or multi-node
//! core without `OBJECT_STORAGE_DAEMON_URL` is refused instead of staging evidence on local disk.
//! Bytes, storage keys, SHA-256 values and evidence filenames never enter a log line, an audit row
//! or an error message.
//!
//! ## Documented deferrals (reported as deviation candidates)
//!
//! - `DISPUTE_INTAKE` execution (dispute row, `DISPUTED` attempt status, reserve/ceiling check,
//!   drafted chargeback and its approval) belongs to the `background_jobs` handler of `pg-workers`;
//!   this route only enqueues the job with the exact TS payload.
//! - the SVG brand-asset sanitizer is a hand-written port of the TS regex list (no regex crate is
//!   pinned); it is stricter about `<use>` (any `href` with `//`/`http:` rejects the file).
//! - upload MIME detection is a local port of `sniff.ts` (the shared `pg_objstore::sniff` helper has
//!   no claimed-type/filename heuristics, which CSV statements need).
//! - `StatementIngestor` matching/posting is not ported here; `parse_statement_rows` provides the
//!   CSV/JSON parsing subset (XLSX answers `400 XLSX_PARSER_UNAVAILABLE`) for the worker that owns
//!   the job.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use chrono::{DateTime, Duration, Months, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_domain_ledger::AccountType;
use pg_gov_exec::finance::{net_commission_before_cashout, CashoutNettingInput};
use pg_gov_exec::templates::{build_ledger_template, LedgerScenario, TemplateInput};
use pg_http::limits::{
    MAX_JSON_BODY_BYTES_DEFAULT, RAW_ASSET_UPLOAD, RAW_DISPUTE_ATTACHMENT,
    RAW_RECONCILIATION_UPLOAD,
};
use pg_http::validation::Issue;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_ledger::{PostContext, PostOptions};
use pg_objstore::{
    build_storage_key, seal_pgos1, BlobStore, BucketTier, FsBlobStore, KekKeyring,
    RemoteMtlsBlobStore, StorageNamespace,
};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::routes::common::database_error;
use crate::routes::write_support::{
    create_approval_on, enqueue_outbox_on, write_audit_on, write_audit_with_approval_on, AuditActor,
};
use crate::routes::{common, CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

const JSON_LIMIT: u64 = MAX_JSON_BODY_BYTES_DEFAULT;
const DISPUTE_WRITE: &[&str] = &["dispute:write"];
const RECONCILIATION_WRITE: &[&str] = &["reconciliation:write"];
const GATEWAY_WRITE: &[&str] = &["gateway:write"];
const FINANCE_WRITE: &[&str] = &["finance:write"];
const CASHOUT_REVIEW: &[&str] = &["cashout:review"];
const STATS_EXPORT: &[&str] = &["security:read", "security:write"];

/// `CLIENT_EXPORT_SURFACES` (`admin.ts:1557`).
const CLIENT_EXPORT_SURFACES: [&str; 6] = [
    "USER_ACCESS_RECORD",
    "KYB_RECORD",
    "REPORT_EXECUTION_HISTORY",
    "REPORT_MIGRATION_QUEUE",
    "SANDBOX_SUMMARY",
    "SUMMARY_COPY",
];
/// `CLIENT_EXPORT_FORMATS` (`admin.ts:1566`).
const CLIENT_EXPORT_FORMATS: [&str; 5] = ["CSV", "XLSX", "PDF", "JSON", "COPY"];
/// `CLIENT_EXPORT_AUTHORITIES` (`admin.ts:1569`): every staff authority that can reach a page
/// with a client-side export/copy. `requireAuthorities` is OR, so this is the union of
/// `STAFF_READ_AUTHORITIES` and the surface-specific write/read authorities.
const CLIENT_EXPORT_AUTHORITIES: &[&str] = &[
    "merchant:read",
    "finance:read",
    "gateway:read",
    "case:read",
    "operator:read",
    "kyb:read",
    "compliance:read",
    "aml:read",
    "security:read",
    "reconciliation:read",
    "approval:read",
    "cashout:read",
    "dispute:read",
    "attempt:read",
    "user:read",
    "report:review",
    "report:approve",
    "report_engine:run",
    "report_engine:author",
    "security:write",
    "gateway:write",
    "system:storage:read",
    "system:storage:admin",
    "system:storage:legal-hold",
];

/// `DISPUTE_OPEN_STATUSES` (`admin.ts:17540`).
const DISPUTE_OPEN_STATUSES: [&str; 3] = ["OPENED", "EVIDENCE_REQUESTED", "EVIDENCE_SUBMITTED"];
/// `CASHOUT_OPEN_STATES` (`admin.ts:1516`).
const CASHOUT_OPEN_STATES: [&str; 2] = ["PENDING", "PROCESSING"];
/// An unresolved AML case blocks a payout (`executeCashout`).
const AML_OPEN_STATUSES: [&str; 5] = [
    "OPEN",
    "IN_REVIEW",
    "PENDING_CHECKER",
    "FROZEN",
    "ESCALATED_STR",
];

const EVIDENCE_CHECKLIST: [&str; 4] = [
    "EVIDENCE_REFERENCE_VERIFIED",
    "SUPPORTING_DOCUMENTS_ATTACHED",
    "EVIDENCE_WINDOW_VERIFIED",
    "SUMMARY_REVIEWED",
];
const CASHOUT_CHECKLIST: [&str; 4] = [
    "BANK_DETAILS_VERIFIED",
    "WALLET_BALANCE_VERIFIED",
    "MERCHANT_ACTIVE",
    "NO_AML_RESTRICTIONS",
];
const ADJUSTMENT_CHECKLIST: [&str; 4] = [
    "TARGET_ACCOUNT_VERIFIED",
    "AMOUNT_CURRENCY_VERIFIED",
    "REASON_DOCUMENTED",
    "SOURCE_LINKAGE_VERIFIED",
];
const PARSER_CHECKLIST: [&str; 4] = [
    "PARSER_CONFIG_REVIEWED",
    "SCHEDULE_LAG_VERIFIED",
    "DEDUPE_TEMPLATE_REVIEWED",
    "SOURCE_IMPACT_REVIEWED",
];
const STATS_CHECKLIST: [&str; 4] = [
    "PERIOD_VERIFIED",
    "METRICS_REVIEWED",
    "DISTRIBUTION_ACKNOWLEDGED",
    "EXPORT_SCOPE_CONFIRMED",
];
const ADJUSTMENT_TYPES: [&str; 6] = [
    "CHARGEBACK",
    "REFUND",
    "MANUAL_CREDIT",
    "MANUAL_DEBIT",
    "CORRECTION",
    "CASHOUT_SUBTRACTION",
];
const STATEMENT_SOURCE_TYPES: [&str; 3] = ["API", "SFTP", "UPLOAD"];
const DISPUTE_SOURCES: [&str; 3] = ["WEBHOOK", "STATEMENT", "MANUAL"];

/// The staging intent lives 30 minutes (`stageUploadInternal`; the run row is the upload's
/// idempotency key, so no extra key is needed).
const STAGING_TTL_MINUTES: i64 = 30;
/// `OBJECT_STORAGE_GC_GRACE_HOURS` default (`objectStorageSdk/index.ts:82`).
const GC_GRACE_HOURS_DEFAULT: i64 = 24;

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "POST",
            "/internal/admin/adjustments",
            FINANCE_WRITE,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:18408",
            create_adjustment_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/adjustments/:id/reverse",
            FINANCE_WRITE,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:18450",
            reverse_adjustment_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/cashouts/:id/process",
            CASHOUT_REVIEW,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:18698",
            process_cashout_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/disputes",
            DISPUTE_WRITE,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:18050",
            create_dispute_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/disputes/:id/evidence",
            DISPUTE_WRITE,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:17848",
            submit_dispute_evidence_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/disputes/:id/attachments",
            DISPUTE_WRITE,
            BodyRule::Raw {
                limit: RAW_DISPUTE_ATTACHMENT,
            },
            "core-back/api/internal/admin.ts:17937",
            upload_dispute_attachment_handler,
        ),
        mounted(
            "DELETE",
            "/internal/admin/disputes/:id/attachments/:attachmentId",
            DISPUTE_WRITE,
            BodyRule::None,
            "core-back/api/internal/admin.ts:18028",
            delete_dispute_attachment_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/reconciliation/sources",
            RECONCILIATION_WRITE,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:17092",
            create_statement_source_handler,
        ),
        mounted(
            "PATCH",
            "/internal/admin/reconciliation/sources/:id",
            RECONCILIATION_WRITE,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:17126",
            patch_statement_source_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/reconciliation/upload",
            RECONCILIATION_WRITE,
            BodyRule::Raw {
                limit: RAW_RECONCILIATION_UPLOAD,
            },
            "core-back/api/internal/admin.ts:17530",
            upload_statement_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/stats/export-audit",
            STATS_EXPORT,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:1521",
            stats_export_audit_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/audit/client-export",
            CLIENT_EXPORT_AUTHORITIES,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:1583",
            client_export_audit_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/assets",
            GATEWAY_WRITE,
            BodyRule::Json { limit: JSON_LIMIT },
            "core-back/api/internal/admin.ts:16857",
            create_asset_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/assets/upload",
            GATEWAY_WRITE,
            BodyRule::Raw {
                limit: RAW_ASSET_UPLOAD,
            },
            "core-back/api/internal/admin.ts:16901",
            upload_asset_handler,
        ),
        mounted(
            "DELETE",
            "/internal/admin/assets/:id",
            GATEWAY_WRITE,
            BodyRule::None,
            "core-back/api/internal/admin.ts:17011",
            delete_asset_handler,
        ),
    ]
}

fn mounted(
    method: &str,
    path: &str,
    authorities: &[&str],
    body: BodyRule,
    origin: &str,
    handler: CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, origin)
            .authorities(authorities)
            .body(body),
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
                        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
                        common::json_response(status, &value)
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

/// A minimal zod-shaped body builder; see `admin_ledger/writes.rs` for the same shape.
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

    fn finish(self) -> Result<Map<String, Value>, ApiError> {
        if self.issues.is_empty() {
            return Ok(self.map);
        }
        Err(ApiError::invalid_body(
            serde_json::to_value(&self.issues).unwrap_or_else(|_| json!([])),
        ))
    }

    fn raw(&self, key: &str) -> Option<&Value> {
        self.map.get(key)
    }

    fn present(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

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

    /// `z.string().max(max)` without trimming (the filename/label fields keep their spaces).
    fn raw_text(&mut self, key: &str, max: usize, required: bool) -> Option<String> {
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
        if raw.chars().count() > max {
            self.issues.push(Issue::too_big(
                vec![key.to_owned()],
                i64::try_from(max).unwrap_or(i64::MAX),
                true,
            ));
            return None;
        }
        Some(raw.to_owned())
    }

    fn enum_text(&mut self, key: &str, allowed: &[&str], required: bool) -> Option<String> {
        let value = self.text(key, 1, usize::MAX, required)?;
        if !allowed.contains(&value.as_str()) {
            self.issues.push(Issue::invalid_value(
                vec![key.to_owned()],
                allowed.iter().map(|entry| (*entry).to_owned()).collect(),
            ));
            return None;
        }
        Some(value)
    }

    fn pattern(
        &mut self,
        key: &str,
        min: usize,
        max: usize,
        valid: bool,
        message: &str,
    ) -> Option<String> {
        let raw = self.text(key, min, max, true)?;
        if !valid {
            self.issues
                .push(Issue::custom(vec![key.to_owned()], message));
            return None;
        }
        Some(raw)
    }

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

    fn boolean_or(&mut self, key: &str, default: bool) -> bool {
        match self.map.get(key) {
            None => default,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                self.issues
                    .push(Issue::invalid_type(vec![key.to_owned()], "boolean"));
                default
            }
        }
    }

    /// `z.array(z.enum([...])).max(10).optional()`.
    fn enum_list(&mut self, key: &str, allowed: &[&str]) -> Vec<String> {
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
            if !allowed.contains(&text) {
                self.issues.push(Issue::invalid_value(
                    vec![key.to_owned(), index.to_string()],
                    allowed.iter().map(|entry| (*entry).to_owned()).collect(),
                ));
                return Vec::new();
            }
            out.push(text.to_owned());
        }
        out
    }

    /// `z.enum([...])` without `.trim()` (unlike [`Self::enum_text`]): the client-export schema
    /// enumerates the surface and format exactly.
    fn enum_exact(&mut self, key: &str, allowed: &[&str], required: bool) -> Option<String> {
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
        if !allowed.contains(&raw) {
            self.issues.push(Issue::invalid_value(
                vec![key.to_owned()],
                allowed.iter().map(|entry| (*entry).to_owned()).collect(),
            ));
            return None;
        }
        Some(raw.to_owned())
    }

    /// `z.array(z.string().trim().min(1).max(max)).max(10).optional()`: an arbitrary,
    /// non-enumerated checklist (`client-export`). Items are trimmed like zod's `.trim()`.
    fn trimmed_string_list(&mut self, key: &str, min: usize, max: usize) -> Vec<String> {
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
            let Some(raw) = item.as_str() else {
                self.issues.push(Issue::invalid_type(
                    vec![key.to_owned(), index.to_string()],
                    "string",
                ));
                return Vec::new();
            };
            let text = raw.trim();
            if text.chars().count() < min {
                self.issues.push(Issue::too_small(
                    vec![key.to_owned(), index.to_string()],
                    i64::try_from(min).unwrap_or(i64::MAX),
                    true,
                ));
                return Vec::new();
            }
            if text.chars().count() > max {
                self.issues.push(Issue::too_big(
                    vec![key.to_owned(), index.to_string()],
                    i64::try_from(max).unwrap_or(i64::MAX),
                    true,
                ));
                return Vec::new();
            }
            out.push(text.to_owned());
        }
        out
    }

    /// `z.record(z.string().max(64), z.unknown())`.
    fn record(&mut self, key: &str) -> Map<String, Value> {
        let Some(value) = self.map.get(key) else {
            self.issues
                .push(Issue::invalid_type(vec![key.to_owned()], "record"));
            return Map::new();
        };
        let Some(map) = value.as_object() else {
            self.issues
                .push(Issue::invalid_type(vec![key.to_owned()], "record"));
            return Map::new();
        };
        if let Some(bad) = map.keys().find(|entry| entry.chars().count() > 64) {
            self.issues
                .push(Issue::too_big(vec![key.to_owned(), bad.clone()], 64, true));
            return Map::new();
        }
        map.clone()
    }
}

fn path_segments(request: &HttpRequest) -> Vec<&str> {
    request
        .path()
        .trim_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect()
}

/// The segment `before` trailing segments (`before = 0` is the last segment).
fn param_before(request: &HttpRequest, before: usize) -> Option<String> {
    let segments = path_segments(request);
    segments
        .len()
        .checked_sub(before + 1)
        .and_then(|index| segments.get(index))
        .map(|value| (*value).to_owned())
}

fn uuid_or(raw: &str, code: &'static str, message: &'static str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw.trim()).map_err(|_| ApiError::new(404, code, message))
}

fn id_param(
    request: &HttpRequest,
    code: &'static str,
    message: &'static str,
) -> Result<Uuid, ApiError> {
    match param_before(request, 0) {
        Some(raw) => uuid_or(&raw, code, message),
        None => Err(ApiError::new(404, code, message)),
    }
}

fn header_text(request: &HttpRequest, name: &str) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// `decodeURIComponent` for a filename header; invalid escapes stay literal (like the read helper).
fn decode_uri_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                output.push(((high as u8) << 4) | (low as u8));
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

/// decode base64url (the `x-upload-metadata` header). Returns `None` on an invalid alphabet.
#[must_use]
pub fn decode_base64url(raw: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some(u32::from(byte - b'A')),
            b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
            b'-' | b'+' => Some(62),
            b'_' | b'/' => Some(63),
            _ => None,
        }
    }
    let trimmed = raw.trim_end_matches('=');
    let mut output = Vec::with_capacity(trimmed.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in trimmed.bytes() {
        let part = value(byte)?;
        buffer = (buffer << 6) | part;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(output)
}

/// `readMetadata`: an invalid header is `{}` for the reconciliation upload and a 400 elsewhere.
fn upload_metadata(
    request: &HttpRequest,
    invalid_is_error: bool,
) -> Result<Map<String, Value>, ApiError> {
    let Some(raw) = header_text(request, "x-upload-metadata") else {
        return Ok(Map::new());
    };
    if raw.is_empty() {
        return Ok(Map::new());
    }
    let parsed = decode_base64url(&raw)
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.as_object().cloned());
    match parsed {
        Some(map) => Ok(map),
        None if invalid_is_error => Err(ApiError::new(
            400,
            "UPLOAD_METADATA_INVALID",
            "The upload metadata is not valid JSON",
        )),
        None => Ok(Map::new()),
    }
}

/// `String(value ?? fallback)` for the metadata name/label fields.
fn js_string(value: Option<&Value>) -> Option<String> {
    match value {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(flag)) => Some(flag.to_string()),
        Some(other) => Some(other.to_string()),
    }
}

fn now_naive() -> NaiveDateTime {
    Utc::now().naive_utc()
}

/// `Date#toISOString()` (three fraction digits, `Z`).
fn iso_utc(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn iso_now() -> String {
    iso_utc(Utc::now())
}

// ---------------------------------------------------------------------------------------------
// Pure helpers: money, upload MIME detection, SVG validation
// ---------------------------------------------------------------------------------------------

/// `^\d{1,14}(\.\d{1,4})?$` (chapter 2 §12).
#[must_use]
pub fn is_money_input(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes.len() > 19 {
        return false;
    }
    let mut digits = 0_usize;
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        digits += 1;
        index += 1;
    }
    if digits == 0 || digits > 14 || index >= bytes.len() {
        return digits > 0 && digits <= 14 && index == bytes.len();
    }
    if bytes[index] != b'.' {
        return false;
    }
    index += 1;
    let mut fraction = 0_usize;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            return false;
        }
        fraction += 1;
        index += 1;
    }
    (1..=4).contains(&fraction)
}

fn money_value(raw: &str) -> Option<Decimal> {
    if !is_money_input(raw) {
        return None;
    }
    Decimal::from_str(raw).ok()
}

/// The upload MIME detected from magic bytes, claimed type and filename (`objectStorageSdk/sniff.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedUploadMime {
    Mime(&'static str),
    Executable,
}

const TEXT_SAMPLE_BYTES: usize = 2048;
const BINARY_SAMPLE_BYTES: usize = 512;

/// Port of `detectMimeTypeFromMagicBytes` (`sniff.ts:34-260`).
#[must_use]
pub fn detect_upload_mime(
    data: &[u8],
    claimed: Option<&str>,
    filename: Option<&str>,
) -> DetectedUploadMime {
    if data.is_empty() {
        return DetectedUploadMime::Mime("application/octet-stream");
    }
    if data.starts_with(b"%PDF-") {
        return DetectedUploadMime::Mime("application/pdf");
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return DetectedUploadMime::Mime("image/png");
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return DetectedUploadMime::Mime("image/jpeg");
    }
    if data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        return DetectedUploadMime::Mime("image/webp");
    }
    if data.starts_with(&[0x1F, 0x8B]) {
        return DetectedUploadMime::Mime("application/gzip");
    }
    if data.len() >= 4
        && data[0] == b'P'
        && data[1] == b'K'
        && matches!(
            (data[2], data[3]),
            (0x03, 0x04) | (0x05, 0x06) | (0x07, 0x08)
        )
    {
        return DetectedUploadMime::Mime("application/zip");
    }
    if data.len() >= 4 && data.starts_with(b"wOF") && matches!(data[3], b'2' | b'F') {
        return DetectedUploadMime::Mime(if data[3] == b'2' {
            "font/woff2"
        } else {
            "font/woff"
        });
    }
    if data.len() >= 4 && data.starts_with(&[0x00, 0x01, 0x00, 0x00]) {
        return DetectedUploadMime::Mime("font/ttf");
    }
    if pg_objstore::is_executable(data) {
        return DetectedUploadMime::Executable;
    }

    let sample_len = data.len().min(TEXT_SAMPLE_BYTES);
    let sample = String::from_utf8_lossy(&data[..sample_len]);
    let trimmed = sample.trim_start();
    if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg")) {
        return DetectedUploadMime::Mime("image/svg+xml");
    }
    if trimmed.starts_with("<?xml")
        || trimmed.starts_with("<Document")
        || trimmed.starts_with("<BkToCstmrStmt")
    {
        return DetectedUploadMime::Mime("application/xml");
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return DetectedUploadMime::Mime("application/json");
    }
    let binary = data
        .iter()
        .take(BINARY_SAMPLE_BYTES)
        .any(|byte| *byte == 0x00);
    if !binary {
        let lower_name = filename.unwrap_or_default().to_ascii_lowercase();
        if claimed == Some("text/csv") || lower_name.ends_with(".csv") || sample.contains(',') {
            return DetectedUploadMime::Mime("text/csv");
        }
        return DetectedUploadMime::Mime("text/plain");
    }
    DetectedUploadMime::Mime("application/octet-stream")
}

/// Port of `sanitizeAndValidateSvg` (`sniff.ts:20-32`): a required `<svg` container and no active
/// content. The TS implementation is a regex list; this is the same list without a regex engine.
fn validate_svg(data: &[u8]) -> Result<(), (u16, &'static str, String)> {
    let text = String::from_utf8_lossy(data);
    let lowered = text.to_ascii_lowercase();
    if !contains_svg_container(&lowered) {
        return Err((
            415,
            "STORAGE_MIME_FORBIDDEN",
            "Invalid SVG container".to_owned(),
        ));
    }
    let forbidden = [
        ("<script", "forbidden active content"),
        ("<foreignobject", "forbidden active content"),
        ("<iframe", "forbidden active content"),
        ("<embed", "forbidden active content"),
        ("<object", "forbidden active content"),
        ("javascript:", "forbidden active content"),
        ("data:text/html", "forbidden active content"),
    ];
    for (needle, reason) in forbidden {
        if lowered.contains(needle) {
            return Err((
                415,
                "STORAGE_SVG_UNSAFE",
                format!("SVG rejected due to {reason} matching {needle}"),
            ));
        }
    }
    if has_event_handler(&lowered) {
        return Err((
            415,
            "STORAGE_SVG_UNSAFE",
            "SVG rejected due to forbidden active content matching event handler".to_owned(),
        ));
    }
    for element in lowered.match_indices("<use") {
        let rest = &lowered[element.0..];
        let tag_end = rest.find('>').unwrap_or(rest.len());
        let tag = &rest[..tag_end];
        if tag.contains("href") && (tag.contains("//") || tag.contains("http:")) {
            return Err((
                415,
                "STORAGE_SVG_UNSAFE",
                "SVG rejected due to forbidden active content matching external <use>".to_owned(),
            ));
        }
    }
    Ok(())
}

fn contains_svg_container(lowered: &str) -> bool {
    let mut start = 0;
    while let Some(index) = lowered[start..].find("<svg") {
        let absolute = start + index;
        let after = lowered.as_bytes().get(absolute + 4).copied();
        if matches!(
            after,
            Some(b' ') | Some(b'>') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            return true;
        }
        start = absolute + 4;
    }
    false
}

/// `\bon[a-z]+\s*=` without a regex engine: `on` at a word boundary, letters, optional spaces, `=`.
fn has_event_handler(lowered: &str) -> bool {
    let bytes = lowered.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if &bytes[index..index + 2] == b"on"
            && (index == 0 || !is_word_byte(bytes[index - 1]))
            && bytes[index + 2].is_ascii_alphabetic()
        {
            let mut cursor = index + 2;
            while cursor < bytes.len() && bytes[cursor].is_ascii_alphabetic() {
                cursor += 1;
            }
            let mut tail = cursor;
            while tail < bytes.len() && bytes[tail].is_ascii_whitespace() {
                tail += 1;
            }
            if tail < bytes.len() && bytes[tail] == b'=' {
                return true;
            }
        }
        index += 1;
    }
    false
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

// ---------------------------------------------------------------------------------------------
// Pure helpers: statement parsing subset (`StatementIngestor.ts`)
// ---------------------------------------------------------------------------------------------

/// `parseCsvRows` (`StatementIngestor.ts:112-160`), quoted fields and CRLF included.
#[must_use]
pub fn parse_statement_csv(input: &str, delimiter: char) -> Vec<Vec<String>> {
    let chars: Vec<char> = input.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut index = 0;
    while index < chars.len() {
        let character = chars[index];
        if in_quotes {
            if character == '"' {
                if chars.get(index + 1) == Some(&'"') {
                    field.push('"');
                    index += field.len();
                    continue;
                }
                in_quotes = false;
                index += 1;
                continue;
            }
            field.push(character);
            index += 1;
            continue;
        }
        if character == '"' {
            in_quotes = true;
            index += 1;
            continue;
        }
        if character == delimiter {
            current.push(std::mem::take(&mut field));
            index += 1;
            continue;
        }
        if character == '\r' {
            index += 1;
            continue;
        }
        if character == '\n' {
            current.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut current));
            index += 1;
            continue;
        }
        field.push(character);
        index += 1;
    }
    if !field.is_empty() || !current.is_empty() {
        current.push(field);
        rows.push(current);
    }
    rows.into_iter()
        .filter(|row| row.iter().any(|cell| !cell.trim().is_empty()))
        .collect()
}

/// `moneyFromString` (`engine/db/money.ts:15-42`): `^-?\d{1,18}(\.\d{1,18})?$`, rounded HALF_UP to
/// four decimals.
#[must_use]
pub fn parse_statement_money(raw: &str) -> Option<Decimal> {
    let trimmed = raw.trim();
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let mut parts = unsigned.splitn(2, '.');
    let integer = parts.next().unwrap_or_default();
    let fraction = parts.next().unwrap_or_default();
    if integer.is_empty()
        || integer.len() > 18
        || !integer.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 18
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let text = if fraction.is_empty() {
        format!("{integer}.0")
    } else {
        format!("{integer}.{fraction}")
    };
    let value = Decimal::from_str(&text)
        .ok()?
        .round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
        .normalize();
    Some(if negative { -value } else { value })
}

/// `detectRowType` (`StatementIngestor.ts:196-214`).
#[must_use]
pub fn detect_statement_row_type(raw: Option<&str>) -> &'static str {
    let value = raw.unwrap_or_default().trim().to_ascii_uppercase();
    if value.contains("CHARGEBACK") || value.contains("CHARGE_BACK") || value.contains("DEBIT") {
        return "CHARGEBACK";
    }
    if value.contains("REVERSAL") || value.contains("REFUND") {
        return "REVERSAL";
    }
    if value.contains("FEE") {
        return "FEE";
    }
    if value.contains("SETTLE") || value.contains("PAYMENT") || value.contains("CREDIT") {
        return "SETTLEMENT";
    }
    "UNKNOWN"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementFormat {
    Csv,
    Json,
    Mt940,
    Camt053,
    Xlsx,
}

#[derive(Debug, Clone, Default)]
pub struct StatementColumnMap {
    pub our_reference: Option<String>,
    pub provider_reference: Option<String>,
    pub batch_reference: Option<String>,
    pub amount: Option<String>,
    pub fee: Option<String>,
    pub currency: Option<String>,
    pub occurred_at: Option<String>,
    pub row_type: Option<String>,
}

impl StatementColumnMap {
    /// `Object.keys(columnsMap)` in `COLUMN_MAP_KEYS` order, used by the header-less CSV branch
    /// (the row cells map to the LOGICAL keys by position, exactly like the TypeScript).
    fn present_keys(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        for (logical, value) in [
            ("ourReference", &self.our_reference),
            ("providerReference", &self.provider_reference),
            ("batchReference", &self.batch_reference),
            ("amount", &self.amount),
            ("fee", &self.fee),
            ("currency", &self.currency),
            ("occurredAt", &self.occurred_at),
            ("type", &self.row_type),
        ] {
            if value.is_some() {
                out.push(logical);
            }
        }
        out
    }

    fn mapped(&self, logical: &str) -> Option<&str> {
        match logical {
            "ourReference" => self.our_reference.as_deref(),
            "providerReference" => self.provider_reference.as_deref(),
            "batchReference" => self.batch_reference.as_deref(),
            "amount" => self.amount.as_deref(),
            "fee" => self.fee.as_deref(),
            "currency" => self.currency.as_deref(),
            "occurredAt" => self.occurred_at.as_deref(),
            "type" => self.row_type.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StatementParserConfig {
    pub format: StatementFormat,
    pub delimiter: char,
    pub header_row: bool,
    pub columns: StatementColumnMap,
    pub date_format: Option<String>,
    pub currency: Option<String>,
}

impl Default for StatementParserConfig {
    fn default() -> Self {
        Self {
            format: StatementFormat::Csv,
            delimiter: ',',
            header_row: true,
            columns: StatementColumnMap::default(),
            date_format: None,
            currency: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedStatementRow {
    pub our_reference: Option<String>,
    pub provider_reference: Option<String>,
    pub batch_reference: Option<String>,
    pub amount: Decimal,
    pub fee: Decimal,
    pub currency: Option<String>,
    pub occurred_at: Option<NaiveDateTime>,
    pub row_type: &'static str,
    pub raw: Map<String, Value>,
}

/// `parseStatementDate` (`StatementIngestor.ts:162-194`): an explicit mask (`YYYY`, `MM`, `DD`,
/// `HH`, `mm`, `ss`) in UTC, with JS `Date.UTC` roll-over.
#[must_use]
pub fn parse_statement_date(value: &str, mask: Option<&str>) -> Option<NaiveDateTime> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Some(mask) = mask.filter(|mask| !mask.is_empty()) else {
        return parse_js_datetime(trimmed);
    };
    let tokens = lex_date_mask(mask);
    let mut index = 0;
    let mut captures: BTreeMap<&'static str, i64> = BTreeMap::new();
    if !match_mask(trimmed.as_bytes(), &tokens, 0, &mut index, &mut captures) {
        return None;
    }
    if index != trimmed.len() {
        return None;
    }
    let year = captures.get("YYYY").copied().unwrap_or(1970);
    let month = captures.get("MM").copied().unwrap_or(1);
    let day = captures.get("DD").copied().unwrap_or(1);
    let hour = captures.get("HH").copied().unwrap_or(0);
    let minute = captures.get("mm").copied().unwrap_or(0);
    let second = captures.get("ss").copied().unwrap_or(0);
    let base = NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, 1, 1)?;
    let date = shift_months(base, month - 1)?
        .checked_add_days(chrono::Days::new(u64::try_from(day - 1).ok()?))?;
    let midnight = date.and_hms_opt(0, 0, 0)?;
    Some(midnight + Duration::hours(hour) + Duration::minutes(minute) + Duration::seconds(second))
}

enum MaskToken {
    Literal(char),
    Field(&'static str),
}

fn lex_date_mask(mask: &str) -> Vec<MaskToken> {
    let chars: Vec<char> = mask.chars().collect();
    let mut tokens = Vec::with_capacity(chars.len());
    let mut index = 0;
    while index < chars.len() {
        let rest: String = chars[index..].iter().collect();
        let mut matched = None;
        for field in ["YYYY", "MM", "DD", "HH", "mm", "ss"] {
            if rest.starts_with(field) {
                matched = Some(field);
                break;
            }
        }
        if let Some(field) = matched {
            tokens.push(MaskToken::Field(field));
            index += field.len();
        } else {
            tokens.push(MaskToken::Literal(chars[index]));
            index += 1;
        }
    }
    tokens
}

/// Greedy `\d{2,4}` with backtracking, exactly like the TS regex.
fn match_mask(
    input: &[u8],
    tokens: &[MaskToken],
    token_index: usize,
    input_index: &mut usize,
    captures: &mut BTreeMap<&'static str, i64>,
) -> bool {
    if token_index == tokens.len() {
        return true;
    }
    match &tokens[token_index] {
        MaskToken::Literal(expected) => {
            let Some(byte) = input.get(*input_index) else {
                return false;
            };
            if *byte != *expected as u8 {
                return false;
            }
            *input_index += 1;
            if match_mask(input, tokens, token_index + 1, input_index, captures) {
                return true;
            }
            *input_index -= 1;
            false
        }
        MaskToken::Field(field) => {
            for length in (2..=4).rev() {
                let start = *input_index;
                if start + length > input.len() {
                    continue;
                }
                let slice = &input[start..start + length];
                if !slice.iter().all(u8::is_ascii_digit) {
                    continue;
                }
                let text = String::from_utf8_lossy(slice);
                let Ok(parsed) = text.parse::<i64>() else {
                    continue;
                };
                let previous = captures.insert(field, parsed);
                *input_index = start + length;
                if match_mask(input, tokens, token_index + 1, input_index, captures) {
                    return true;
                }
                *input_index = start;
                match previous {
                    Some(value) => {
                        captures.insert(field, value);
                    }
                    None => {
                        captures.remove(field);
                    }
                }
            }
            false
        }
    }
}

fn shift_months(base: NaiveDate, months: i64) -> Option<NaiveDate> {
    if months >= 0 {
        base.checked_add_months(Months::new(u32::try_from(months).ok()?))
    } else {
        base.checked_sub_months(Months::new(u32::try_from(-months).ok()?))
    }
}

/// `new Date(value)` for a statement column (`Africa/Tripoli` default is only used for display).
#[must_use]
pub fn parse_js_datetime(value: &str) -> Option<NaiveDateTime> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.naive_utc());
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(trimmed, format) {
            return Some(parsed);
        }
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
}

fn cell(record: &Map<String, Value>, key: Option<&str>) -> String {
    let Some(key) = key else {
        return String::new();
    };
    match record.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(other) => other.to_string().trim().to_owned(),
    }
}

fn record_rows(
    config: &StatementParserConfig,
    content: &[u8],
) -> Result<Vec<Map<String, Value>>, ApiError> {
    match config.format {
        StatementFormat::Xlsx => Err(ApiError::new(
            400,
            "XLSX_PARSER_UNAVAILABLE",
            "XLSX statement parsing requires a registered XLSX parser adapter",
        )),
        StatementFormat::Csv => {
            let text = String::from_utf8_lossy(content);
            let rows = parse_statement_csv(&text, config.delimiter);
            if rows.is_empty() {
                return Ok(Vec::new());
            }
            if !config.header_row {
                let headers = config.columns.present_keys();
                return Ok(rows
                    .into_iter()
                    .map(|row| {
                        let mut record = Map::new();
                        for (index, logical) in headers.iter().enumerate() {
                            record.insert(
                                (*logical).to_owned(),
                                Value::String(row.get(index).cloned().unwrap_or_default()),
                            );
                        }
                        record
                    })
                    .collect());
            }
            let header = rows[0].clone();
            Ok(rows
                .into_iter()
                .skip(1)
                .map(|row| {
                    let mut record = Map::new();
                    for (index, column) in header.iter().enumerate() {
                        record.insert(
                            column.clone(),
                            Value::String(row.get(index).cloned().unwrap_or_default()),
                        );
                    }
                    record
                })
                .collect())
        }
        StatementFormat::Mt940 => {
            let text = String::from_utf8_lossy(content);
            let stmt = pg_domain_recon::parse_mt940(&text).map_err(|error| {
                ApiError::new(
                    400,
                    "STATEMENT_PARSE_FAILED",
                    "MT940 statement could not be parsed",
                )
                .with_details(json!({ "reason": error.to_string() }))
            })?;
            Ok(statement_lines_to_maps(&stmt.lines))
        }
        StatementFormat::Camt053 => {
            let text = String::from_utf8_lossy(content);
            let lines = pg_domain_recon::parse_camt053(&text).map_err(|error| {
                ApiError::new(
                    400,
                    "STATEMENT_PARSE_FAILED",
                    "ISO 20022 camt.053 XML statement could not be parsed",
                )
                .with_details(json!({ "reason": error.to_string() }))
            })?;
            Ok(statement_lines_to_maps(&lines))
        }
        StatementFormat::Json => {
            let text = String::from_utf8_lossy(content);
            let parsed: Value = serde_json::from_str(&text).map_err(|error| {
                ApiError::new(
                    400,
                    "STATEMENT_PARSE_FAILED",
                    "Statement file is not valid JSON",
                )
                .with_details(json!({ "reason": error.to_string() }))
            })?;
            let list = match &parsed {
                Value::Array(items) => items.clone(),
                Value::Object(map) => map
                    .get("records")
                    .or_else(|| map.get("rows"))
                    .and_then(Value::as_array)
                    .cloned()
                    .ok_or_else(|| {
                        ApiError::new(
                            400,
                            "STATEMENT_PARSE_FAILED",
                            "JSON statement must contain a records or rows array",
                        )
                    })?,
                _ => {
                    return Err(ApiError::new(
                        400,
                        "STATEMENT_PARSE_FAILED",
                        "JSON statement must contain a records or rows array",
                    ))
                }
            };
            Ok(list
                .into_iter()
                .filter_map(|row| row.as_object().cloned())
                .collect())
        }
    }
}

fn statement_lines_to_maps(lines: &[pg_domain_recon::StatementLine]) -> Vec<Map<String, Value>> {
    lines
        .iter()
        .map(|line| {
            let mut map = Map::new();
            if let Some(our_ref) = &line.our_reference {
                map.insert("ourReference".to_owned(), Value::String(our_ref.clone()));
            }
            if let Some(prov_ref) = &line.provider_reference {
                map.insert(
                    "providerReference".to_owned(),
                    Value::String(prov_ref.clone()),
                );
            }
            if let Some(batch_ref) = &line.batch_reference {
                map.insert(
                    "batchReference".to_owned(),
                    Value::String(batch_ref.clone()),
                );
            }
            map.insert("amount".to_owned(), Value::String(line.amount.to_string()));
            map.insert("fee".to_owned(), Value::String(line.fee.to_string()));
            if let Some(ccy) = &line.currency {
                map.insert("currency".to_owned(), Value::String(ccy.clone()));
            }
            if let Some(dt) = line.occurred_on {
                map.insert("occurredAt".to_owned(), Value::String(dt.to_string()));
            }
            map.insert(
                "type".to_owned(),
                Value::String(line.row_type.as_str().to_owned()),
            );
            map
        })
        .collect()
}

/// `logicalValue`: the mapped column when present, else the logical name.
fn logical_cell(raw: &Map<String, Value>, config: &StatementParserConfig, name: &str) -> String {
    match config.columns.mapped(name) {
        Some(mapped) if raw.contains_key(mapped) => cell(raw, Some(mapped)),
        _ => cell(raw, Some(name)),
    }
}

fn normalize_statement_row(
    raw: Map<String, Value>,
    config: &StatementParserConfig,
) -> ParsedStatementRow {
    let amount = {
        let text = logical_cell(&raw, config, "amount");
        if text.is_empty() {
            Decimal::ZERO
        } else {
            parse_statement_money(&text).unwrap_or_default()
        }
    };
    let fee = {
        let text = logical_cell(&raw, config, "fee");
        if text.is_empty() {
            Decimal::ZERO
        } else {
            parse_statement_money(&text).unwrap_or_default()
        }
    };
    let occurred = logical_cell(&raw, config, "occurredAt");
    let currency = {
        let own = logical_cell(&raw, config, "currency").to_uppercase();
        if own.is_empty() {
            config.currency.clone()
        } else {
            Some(own)
        }
    };
    let our_reference = logical_cell(&raw, config, "ourReference");
    let provider_reference = logical_cell(&raw, config, "providerReference");
    let batch_reference = logical_cell(&raw, config, "batchReference");
    let row_type = detect_statement_row_type(Some(&logical_cell(&raw, config, "type")));
    let reference = |value: String| if value.is_empty() { None } else { Some(value) };
    ParsedStatementRow {
        our_reference: reference(our_reference),
        provider_reference: reference(provider_reference),
        batch_reference: reference(batch_reference),
        amount,
        fee,
        currency,
        occurred_at: if occurred.is_empty() {
            None
        } else {
            parse_statement_date(&occurred, config.date_format.as_deref())
        },
        row_type,
        raw,
    }
}

/// The `StatementIngestor` parsing subset: CSV/JSON rows normalised; XLSX is `XLSX_PARSER_UNAVAILABLE`.
pub fn parse_statement_rows(
    config: &StatementParserConfig,
    content: &[u8],
) -> Result<Vec<ParsedStatementRow>, ApiError> {
    let rows = record_rows(config, content)?;
    Ok(rows
        .into_iter()
        .map(|row| normalize_statement_row(row, config))
        .collect())
}

// ---------------------------------------------------------------------------------------------
// Object storage: staging, bind/promote/release, discard
// ---------------------------------------------------------------------------------------------

enum BlobAccess {
    Remote(RemoteMtlsBlobStore),
    Fs(FsBlobStore),
}

impl BlobAccess {
    /// Opens the store the shared selector chose (`routes::object_store::plan`): the mTLS daemon,
    /// a development-only local vault, or a refusal on a production/multi-node core without one.
    async fn open() -> Result<Self, String> {
        match crate::routes::object_store::open_configured().await {
            Ok(crate::routes::object_store::ConfiguredStore::Remote(store)) => {
                Ok(Self::Remote(store))
            }
            Ok(crate::routes::object_store::ConfiguredStore::Local(store)) => {
                store
                    .ensure_layout()
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(Self::Fs(store))
            }
            Err(error) => Err(error.to_string()),
        }
    }

    async fn put(&self, bucket: BucketTier, key: &str, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::Remote(store) => store
                .put(bucket, key, bytes)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string()),
            Self::Fs(store) => store
                .put(bucket, key, bytes)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string()),
        }
    }

    async fn trash(&self, bucket: BucketTier, key: &str) -> Result<(), String> {
        match self {
            Self::Remote(store) => store
                .move_to_trash(bucket, key, None)
                .await
                .map_err(|error| error.to_string()),
            Self::Fs(store) => store
                .move_to_trash(bucket, key, None)
                .await
                .map_err(|error| error.to_string()),
        }
    }
}

fn object_keyring() -> Result<KekKeyring, ApiError> {
    let spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING").map_err(|_| {
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })?;
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    KekKeyring::parse(&spec, active).map_err(|error| {
        tracing::error!(error = %error, "object-storage keyring is invalid");
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })
}

fn storage_unavailable() -> ApiError {
    ApiError::new(
        503,
        "STORAGE_OBJECT_UNAVAILABLE",
        "The storage vault is unavailable",
    )
}

fn confidentiality_label(tier: pg_objstore::ConfidentialityTier) -> &'static str {
    match tier {
        pg_objstore::ConfidentialityTier::PublicBrand => "PUBLIC_BRAND",
        pg_objstore::ConfidentialityTier::Internal => "INTERNAL",
        pg_objstore::ConfidentialityTier::Confidential => "CONFIDENTIAL",
        pg_objstore::ConfidentialityTier::RestrictedPii => "RESTRICTED_PII",
    }
}

fn namespace_by_name(raw: &str) -> Option<StorageNamespace> {
    StorageNamespace::all()
        .into_iter()
        .find(|namespace| namespace.as_str() == raw)
}

/// A staged object (`StagedObjectHandle`): everything the caller needs after `stageUpload`.
#[derive(Debug, Clone)]
struct StagedObject {
    object_id: Uuid,
    storage_key: String,
    sha256_hex: String,
    byte_size: i64,
    detected_mime: String,
}

/// `stageUploadInternal`: validate, encrypt (`pgos1`), insert the STAGING intent, then write the blob.
#[allow(clippy::too_many_arguments)]
async fn stage_upload(
    state: &AppState,
    namespace: StorageNamespace,
    data: &[u8],
    original_filename: Option<&str>,
    claimed_mime: Option<&str>,
    owner_merchant_id: Option<Uuid>,
    actor_id: &str,
    metadata: Value,
) -> Result<StagedObject, ApiError> {
    let policy = namespace.policy();
    if data.is_empty() {
        return Err(ApiError::new(
            400,
            "STORAGE_EMPTY_PAYLOAD",
            "Cannot stage an empty 0-byte file",
        ));
    }
    if u64::try_from(data.len()).unwrap_or(u64::MAX) > policy.max_byte_size {
        return Err(ApiError::new(
            413,
            "STORAGE_SIZE_EXCEEDED",
            format!(
                "Payload size {} exceeds max allowed {} for namespace {}",
                data.len(),
                policy.max_byte_size,
                namespace.as_str()
            ),
        ));
    }
    let detected = detect_upload_mime(data, claimed_mime, original_filename);
    let detected_mime = match detected {
        DetectedUploadMime::Executable => {
            return Err(ApiError::new(
                415,
                "STORAGE_MIME_FORBIDDEN",
                "Executable binary uploads are strictly forbidden",
            ))
        }
        DetectedUploadMime::Mime(mime) => mime,
    };
    if !policy.allowed_mime_types.contains(&detected_mime) {
        return Err(ApiError::new(
            415,
            "STORAGE_MIME_FORBIDDEN",
            format!(
                "Detected MIME type \"{detected_mime}\" is not permitted in namespace {}",
                namespace.as_str()
            ),
        ));
    }
    if detected_mime == "image/svg+xml" {
        if let Err((status, code, message)) = validate_svg(data) {
            return Err(ApiError::new(status, code, message));
        }
    }

    let keyring = object_keyring()?;
    let object_id = Uuid::new_v4();
    let now = Utc::now();
    let storage_key = build_storage_key(namespace, owner_merchant_id, object_id, now);
    let (ciphertext, crypto) = seal_pgos1(object_id, data, &keyring, None).map_err(|error| {
        tracing::error!(error = %error, "pgos1 sealing failed");
        storage_unavailable()
    })?;
    let requires_av = policy.requires_async_av_scan;
    let staging_expires_at = now + Duration::minutes(STAGING_TTL_MINUTES);
    let original_filename: Option<String> = original_filename
        .map(|name| name.chars().take(255).collect::<String>())
        .filter(|name| !name.is_empty());

    sqlx::query(
        "INSERT INTO storage_objects
            (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, chunk_size_bytes,
             chunk_count, detected_mime_type, original_filename, kek_key_version, wrapped_dek,
             dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type,
             uploaded_by_actor_id, required_authority, confidentiality_tier, av_scan_status,
             metadata, staging_expires_at, created_at, updated_at)
         VALUES ($1, $2::\"StorageBucketTier\", $3::\"StorageNamespace\", $4,
                 'STAGING'::\"StorageObjectStatus\", $5, $6, $7, $8, $9, $10, $11,
                 decode($12, 'base64'), decode($13, 'base64'), decode($14, 'base64'), $15::uuid,
                 'ADMIN', $16, $17, $18, $19::\"StorageAvScanStatus\", $20::jsonb, $21, $21, $21)",
    )
    .bind(object_id)
    .bind(policy.default_bucket.as_str())
    .bind(namespace.as_str())
    .bind(storage_key.as_str())
    .bind(crypto.plaintext_sha256.as_str())
    .bind(i64::try_from(crypto.plaintext_size).unwrap_or(i64::MAX))
    .bind(i32::try_from(crypto.chunk_size).unwrap_or_default())
    .bind(i32::try_from(crypto.chunk_count).unwrap_or_default())
    .bind(detected_mime)
    .bind(original_filename.as_deref())
    .bind(i32::try_from(crypto.kek_version).unwrap_or(1))
    .bind(crypto.wrapped_dek.as_str())
    .bind(crypto.dek_nonce.as_str())
    .bind(crypto.stream_prefix.as_str())
    .bind(owner_merchant_id)
    .bind(actor_id)
    .bind(policy.required_authority)
    .bind(confidentiality_label(policy.confidentiality_tier))
    .bind(if requires_av {
        "PENDING"
    } else {
        "NOT_REQUIRED"
    })
    .bind(metadata)
    .bind(staging_expires_at)
    .execute(&state.pools.main)
    .await
    .map_err(database_error)?;

    let store = BlobAccess::open().await.map_err(|error| {
        tracing::error!(error = %error, "object-storage store could not be opened");
        storage_unavailable()
    })?;
    store
        .put(policy.default_bucket, &storage_key, &ciphertext)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage write failed");
            storage_unavailable()
        })?;

    Ok(StagedObject {
        object_id,
        storage_key,
        sha256_hex: crypto.plaintext_sha256,
        byte_size: i64::try_from(crypto.plaintext_size).unwrap_or(i64::MAX),
        detected_mime: detected_mime.to_owned(),
    })
}

/// `bindInTx` + `promoteInTx`: lock the object row, upsert the holder lock, promote when no async AV
/// scan is required, otherwise move a STAGING object to `QUARANTINE_PENDING_AV`.
#[allow(clippy::too_many_arguments)]
async fn bind_object(
    conn: &mut PgConnection,
    object_id: Uuid,
    holder_type: &str,
    holder_id: &str,
    actor_id: &str,
    reason: &str,
    auto_promote: bool,
) -> Result<(), ApiError> {
    let row = sqlx::query(
        "SELECT namespace::text AS namespace, status::text AS status,
                av_scan_status::text AS av_scan_status, gc_claim_token, activated_at,
                retain_until, gc_eligible_at
         FROM storage_objects WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(object_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "STORAGE_OBJECT_NOT_FOUND",
            format!("Object {object_id} not found"),
        )
    })?;
    let namespace_raw: String = row.try_get("namespace").map_err(database_error)?;
    let status: String = row.try_get("status").map_err(database_error)?;
    let av_scan_status: String = row.try_get("av_scan_status").map_err(database_error)?;
    let gc_claim: Option<Uuid> = row.try_get("gc_claim_token").map_err(database_error)?;
    let gc_eligible_at: Option<DateTime<Utc>> =
        row.try_get("gc_eligible_at").map_err(database_error)?;
    let activated_at: Option<DateTime<Utc>> =
        row.try_get("activated_at").map_err(database_error)?;
    let retain_until: Option<DateTime<Utc>> =
        row.try_get("retain_until").map_err(database_error)?;
    let namespace = namespace_by_name(&namespace_raw).ok_or_else(|| {
        ApiError::new(
            500,
            "STORAGE_NAMESPACE_UNKNOWN",
            "The storage object has an unknown namespace",
        )
    })?;
    if status == "PURGED" || status == "QUARANTINE_REJECTED" {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_PURGED",
            format!("Cannot bind lock to {status} object {object_id}"),
        ));
    }
    if gc_claim.is_some() {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            format!("Cannot bind lock to object {object_id} while it is being collected"),
        ));
    }
    sqlx::query(
        "INSERT INTO storage_object_locks
            (object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason)
         VALUES ($1::uuid, $2, $3, $4, $5)
         ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET
            released_at = NULL, released_by_actor_id = NULL, release_reason = NULL,
            acquired_by_actor_id = EXCLUDED.acquired_by_actor_id,
            acquired_reason = EXCLUDED.acquired_reason, acquired_at = now()",
    )
    .bind(object_id)
    .bind(holder_type)
    .bind(holder_id)
    .bind(actor_id)
    .bind(reason)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;

    let policy = namespace.policy();
    let should_promote = auto_promote
        && (!policy.requires_async_av_scan
            || av_scan_status == "CLEAN"
            || av_scan_status == "NOT_REQUIRED");
    if should_promote {
        // The row above is already read under `FOR UPDATE` in this transaction, so promotion
        // reuses that state instead of re-reading the object.
        let state = PromotionState {
            namespace: namespace_raw.clone(),
            status: status.clone(),
            gc_claim,
            activated_at,
            retain_until,
        };
        promote_loaded(conn, object_id, &state).await?;
    } else if status == "STAGING" {
        sqlx::query(
            "UPDATE storage_objects SET status = 'QUARANTINE_PENDING_AV', gc_eligible_at = NULL,
                    updated_at = now()
             WHERE id = $1::uuid",
        )
        .bind(object_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    } else if gc_eligible_at.is_some() {
        sqlx::query("UPDATE storage_objects SET gc_eligible_at = NULL WHERE id = $1::uuid")
            .bind(object_id)
            .execute(&mut *conn)
            .await
            .map_err(database_error)?;
    }
    Ok(())
}

/// `promoteInTx`: ACTIVE, the first activation stamped once, retention = max(policy, lock floors).
/// The object state promotion decides on, so a caller that already read (and locked) the row can
/// promote without a second read.
struct PromotionState {
    namespace: String,
    status: String,
    gc_claim: Option<Uuid>,
    activated_at: Option<DateTime<Utc>>,
    retain_until: Option<DateTime<Utc>>,
}

/// `promote_object` from state the caller already read under the row lock (`bind_object`).
async fn promote_loaded(
    conn: &mut PgConnection,
    object_id: Uuid,
    state: &PromotionState,
) -> Result<(), ApiError> {
    let namespace_raw = state.namespace.clone();
    let status = state.status.clone();
    let gc_claim = state.gc_claim;
    let activated_at = state.activated_at;
    let retain_until = state.retain_until;
    if status == "PURGED" {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_PURGED",
            format!("StorageObject {object_id} is purged"),
        ));
    }
    if status == "QUARANTINE_REJECTED" {
        return Err(ApiError::new(
            423,
            "STORAGE_OBJECT_QUARANTINED",
            format!("Object {object_id} was rejected by malware scanning"),
        ));
    }
    if gc_claim.is_some() {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            format!("Object {object_id} is being collected"),
        ));
    }
    let namespace = namespace_by_name(&namespace_raw).ok_or_else(|| {
        ApiError::new(
            500,
            "STORAGE_NAMESPACE_UNKNOWN",
            "The storage object has an unknown namespace",
        )
    })?;
    let now = Utc::now();
    let default_retain_until = if activated_at.is_some() {
        retain_until
    } else {
        Some(now + Duration::days(namespace.policy().default_retention_days))
    };
    // One statement promotes the object and computes the retention floor from the active locks:
    // `GREATEST` ignores NULLs, so `max(retain_until, default, max(floor))` is the same choice
    // the Rust loop made, and the `EXISTS` guard turns "no active lock" into zero rows affected
    // (the caller maps that to the holder-required 409).
    let promoted = sqlx::query(
        "UPDATE storage_objects o
            SET status = 'ACTIVE', activated_at = COALESCE(o.activated_at, $2),
                retain_until = GREATEST(o.retain_until, $3,
                    (SELECT max(l.retention_floor_until) FROM storage_object_locks l
                      WHERE l.object_id = o.id AND l.released_at IS NULL)),
                gc_eligible_at = NULL, updated_at = now()
          WHERE o.id = $1::uuid
            AND EXISTS (SELECT 1 FROM storage_object_locks l
                         WHERE l.object_id = o.id AND l.released_at IS NULL)",
    )
    .bind(object_id)
    .bind(now)
    .bind(default_retain_until)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?
    .rows_affected();
    if promoted == 0 {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_HOLDER_REQUIRED",
            format!("Object {object_id} cannot be activated without a domain-record lock"),
        ));
    }
    Ok(())
}

/// `releaseInTx`: mark the holder lock released; with no active locks left stamp the GC grace.
pub(crate) async fn release_object(
    conn: &mut PgConnection,
    object_id: Uuid,
    holder_type: &str,
    holder_id: &str,
    actor_id: &str,
    reason: &str,
) -> Result<i64, ApiError> {
    sqlx::query(
        "UPDATE storage_object_locks
         SET released_at = now(), released_by_actor_id = $4, release_reason = $5
         WHERE object_id = $1::uuid AND holder_type = $2 AND holder_id = $3 AND released_at IS NULL",
    )
    .bind(object_id)
    .bind(holder_type)
    .bind(holder_id)
    .bind(actor_id)
    .bind(reason)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    // One statement for the remaining lock count and the eligible-time stamp: the stamp is a
    // data-modifying CTE over the not-purged object, gated on "no unreleased lock left", so the
    // previous count-then-update pair is one round trip. `GREATEST(COALESCE(retain_until, grace),
    // grace)` is the same choice the Rust code made (`retain > grace ? retain : grace`).
    let grace_hours = std::env::var("OBJECT_STORAGE_GC_GRACE_HOURS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(GC_GRACE_HOURS_DEFAULT);
    let grace = Utc::now() + Duration::hours(grace_hours);
    let state = sqlx::query(
        "WITH locks AS (
            SELECT count(*)::bigint AS remaining
              FROM storage_object_locks
             WHERE object_id = $1::uuid AND released_at IS NULL
         ),
         stamped AS (
            UPDATE storage_objects o
               SET gc_eligible_at = GREATEST(COALESCE(o.retain_until, $2), $2)
             WHERE o.id = $1::uuid AND o.status <> 'PURGED'
               AND (SELECT remaining FROM locks) = 0
            RETURNING 1
         )
         SELECT (SELECT remaining FROM locks) AS remaining,
                (SELECT count(*)::bigint FROM stamped) AS stamped",
    )
    .bind(object_id)
    .bind(grace)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    let remaining: i64 = state.try_get("remaining").map_err(database_error)?;
    Ok(remaining)
}

/// `discardStaged`: claim, move the blob to trash and mark the object PURGED.
async fn discard_staged(state: &AppState, object_id: Uuid) {
    let result = async {
        let row = sqlx::query(
            "SELECT bucket::text AS bucket, storage_key, status::text AS status, legal_hold,
                    gc_claim_token,
                    (SELECT count(*)::bigint FROM storage_object_locks l
                      WHERE l.object_id = storage_objects.id AND l.released_at IS NULL) AS locks
             FROM storage_objects WHERE id = $1::uuid",
        )
        .bind(object_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
        let Some(row) = row else {
            return Ok::<(), ApiError>(());
        };
        let bucket_raw: String = row.try_get("bucket").map_err(database_error)?;
        let storage_key: String = row.try_get("storage_key").map_err(database_error)?;
        let status: String = row.try_get("status").map_err(database_error)?;
        let legal_hold: bool = row.try_get("legal_hold").map_err(database_error)?;
        let gc_claim: Option<Uuid> = row.try_get("gc_claim_token").map_err(database_error)?;
        let locks: i64 = row.try_get("locks").map_err(database_error)?;
        if locks > 0 || status == "ACTIVE" || status == "PURGED" || legal_hold || gc_claim.is_some() {
            return Ok(());
        }
        let claim = Uuid::new_v4();
        let claimed = sqlx::query(
            "UPDATE storage_objects SET gc_claim_token = $2, gc_claimed_at = now()
             WHERE id = $1::uuid AND status::text = $3 AND gc_claim_token IS NULL AND legal_hold = false",
        )
        .bind(object_id)
        .bind(claim)
        .bind(status.as_str())
        .execute(&state.pools.main)
        .await
        .map_err(database_error)?;
        if claimed.rows_affected() != 1 {
            return Ok(());
        }
        let bucket = BucketTier::parse(&bucket_raw);
        let trashed = match bucket {
            Some(bucket) => match BlobAccess::open().await {
                Ok(store) => store.trash(bucket, &storage_key).await.is_ok(),
                Err(_) => false,
            },
            None => false,
        };
        if !trashed {
            // The blob could not be moved: release the claim and leave the object for the GC worker
            // (`discardStaged` does the same).
            sqlx::query(
                "UPDATE storage_objects SET gc_claim_token = NULL, gc_claimed_at = NULL
                 WHERE id = $1::uuid AND gc_claim_token = $2",
            )
            .bind(object_id)
            .bind(claim)
            .execute(&state.pools.main)
            .await
            .map_err(database_error)?;
            return Ok(());
        }
        sqlx::query(
            "UPDATE storage_objects SET status = 'PURGED', purged_at = now(), updated_at = now()
             WHERE id = $1::uuid",
        )
        .bind(object_id)
        .execute(&state.pools.main)
        .await
        .map_err(database_error)?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::warn!(code = %error.code, "discarding a staged object failed");
    }
}

// ---------------------------------------------------------------------------------------------
// Adjustments
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct AdjustmentInput {
    adjustment_type: String,
    target_gl_account_id: Uuid,
    source_attempt_id: Option<Uuid>,
    dispute_id: Option<Uuid>,
    amount: Decimal,
    amount_text: String,
    reverse_commission: bool,
    reason: String,
    external_dispute_ref: Option<String>,
    checklist: Vec<String>,
}

fn parse_adjustment_body(value: Value) -> Result<AdjustmentInput, ApiError> {
    let mut body = Body::new(
        value,
        &[
            "type",
            "targetGlAccountId",
            "sourceAttemptId",
            "disputeId",
            "amount",
            "reverseCommission",
            "reason",
            "externalDisputeRef",
            "checklist",
        ],
    )?;
    let adjustment_type = body
        .enum_text("type", &ADJUSTMENT_TYPES, true)
        .unwrap_or_default();
    let target = body.text("targetGlAccountId", 1, 64, true);
    let source = body.text("sourceAttemptId", 1, 64, false);
    let dispute = body.text("disputeId", 1, 64, false);
    let amount_text = {
        let valid = body
            .raw("amount")
            .and_then(Value::as_str)
            .is_some_and(is_money_input);
        body.pattern(
            "amount",
            1,
            19,
            valid,
            "Invalid string: must match /^\\d{1,14}(\\.\\d{1,4})?$/",
        )
        .unwrap_or_default()
    };
    let reverse_commission = body.boolean_or("reverseCommission", false);
    let reason = body.text("reason", 2, 1000, true).unwrap_or_default();
    let external = body.text("externalDisputeRef", 1, 120, false);
    let checklist = body.enum_list("checklist", &ADJUSTMENT_CHECKLIST);
    body.finish()?;
    let target_gl_account_id = Uuid::parse_str(
        target
            .as_deref()
            .ok_or_else(|| invalid_uuid("targetGlAccountId"))?,
    )
    .map_err(|_| invalid_uuid("targetGlAccountId"))?;
    let source_attempt_id = match source {
        Some(raw) => Some(Uuid::parse_str(&raw).map_err(|_| invalid_uuid("sourceAttemptId"))?),
        None => None,
    };
    let dispute_id = match dispute {
        Some(raw) => Some(Uuid::parse_str(&raw).map_err(|_| invalid_uuid("disputeId"))?),
        None => None,
    };
    let amount = money_value(&amount_text).ok_or_else(|| invalid_uuid("amount"))?;
    Ok(AdjustmentInput {
        adjustment_type,
        target_gl_account_id,
        source_attempt_id,
        dispute_id,
        amount,
        amount_text,
        reverse_commission,
        reason,
        external_dispute_ref: external,
        checklist,
    })
}

fn invalid_uuid(field: &str) -> ApiError {
    ApiError::invalid_body(json!([Issue::custom(
        vec![field.to_owned()],
        "Invalid UUID"
    )]))
}

#[allow(clippy::too_many_arguments)]
async fn insert_adjustment(
    conn: &mut PgConnection,
    adjustment_type: &str,
    target_gl_account_id: Uuid,
    source_attempt_id: Option<Uuid>,
    dispute_id: Option<Uuid>,
    amount: Decimal,
    reverse_commission: bool,
    reason: &str,
    external_dispute_ref: Option<&str>,
    drafted_by_system: bool,
    state: &str,
) -> Result<Uuid, ApiError> {
    let id = pg_types::new_v7();
    let now = now_naive();
    sqlx::query(
        "INSERT INTO adjustments
            (id, created_at, updated_at, type, target_gl_account_id, source_attempt_id, dispute_id,
             drafted_by_system, amount, reverse_commission, reason, external_dispute_ref, state)
         VALUES ($1::uuid, $2, $2, $3::\"AdjustmentType\", $4::uuid, $5::uuid, $6::uuid,
                 $7, $8, $9, $10, $11, $12::\"AdjustmentState\")",
    )
    .bind(id)
    .bind(now)
    .bind(adjustment_type)
    .bind(target_gl_account_id)
    .bind(source_attempt_id)
    .bind(dispute_id)
    .bind(drafted_by_system)
    .bind(amount)
    .bind(reverse_commission)
    .bind(reason)
    .bind(external_dispute_ref)
    .bind(state)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(id)
}

async fn create_adjustment(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let input = parse_adjustment_body(read_body_or_empty(request, payload).await?)?;
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let adjustment_id = insert_adjustment(
        &mut tx,
        &input.adjustment_type,
        input.target_gl_account_id,
        input.source_attempt_id,
        input.dispute_id,
        input.amount,
        input.reverse_commission,
        &input.reason,
        input.external_dispute_ref.as_deref(),
        false,
        "PENDING_REVIEW",
    )
    .await?;
    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        "ADJUSTMENT",
        &adjustment_id.to_string(),
        json!({
            "type": input.adjustment_type,
            "amount": input.amount_text,
            "reason": input.reason,
        }),
        None,
        "STANDARD",
        None,
        Some(Utc::now() + Duration::days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "ADJUSTMENT_DRAFTED",
        "ADJUSTMENT",
        &adjustment_id.to_string(),
        json!({}),
        json!({
            "type": input.adjustment_type,
            "state": "PENDING_REVIEW",
            "amount": input.amount_text,
            "approvalRequestId": approval_id,
            "checklist": input.checklist,
        }),
        Some(approval_id),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((
        201,
        json!({
            "id": adjustment_id,
            "state": "PENDING_REVIEW",
            "approvalRequestId": approval_id,
        }),
    ))
}

async fn reverse_adjustment(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let adjustment_id = match param_before(request, 1) {
        Some(raw) => uuid_or(
            &raw,
            "ADJUSTMENT_NOT_FOUND",
            "The adjustment does not exist",
        )?,
        None => {
            return Err(ApiError::new(
                404,
                "ADJUSTMENT_NOT_FOUND",
                "The adjustment does not exist",
            ))
        }
    };
    let mut body = Body::new(
        read_body_or_empty(request, payload).await?,
        &["reason", "checklist"],
    )?;
    let reason = body.text("reason", 2, 1000, true).unwrap_or_default();
    let body_map = body.finish()?;
    let checklist =
        crate::routes::write_support::checklist_from_body(&Value::Object(body_map), "checklist");

    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let original = sqlx::query(
        "SELECT a.id, a.type::text AS type_name, a.state::text AS state, a.target_gl_account_id,
                a.source_attempt_id, a.amount, a.reverse_commission, a.external_dispute_ref,
                g.account_type::text AS account_type
           FROM adjustments a
           JOIN gl_accounts g ON g.id = a.target_gl_account_id
          WHERE a.id = $1::uuid
          FOR UPDATE",
    )
    .bind(adjustment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database_error)?
    .ok_or_else(|| ApiError::new(404, "ADJUSTMENT_NOT_FOUND", "The adjustment does not exist"))?;

    let orig_state: String = original.try_get("state").map_err(database_error)?;
    if orig_state != "EXECUTED" {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_NOT_EXECUTED",
            "Only executed adjustments can be reversed",
        ));
    }
    let orig_type: String = original.try_get("type_name").map_err(database_error)?;
    let account_type: String = original.try_get("account_type").map_err(database_error)?;
    let reversal_type = match orig_type.as_str() {
        "MANUAL_CREDIT" => "MANUAL_DEBIT",
        "MANUAL_DEBIT" | "CASHOUT_SUBTRACTION" | "CHARGEBACK" | "REFUND" => "MANUAL_CREDIT",
        "CORRECTION" if account_type == "MERCHANT_WALLET" => "MANUAL_DEBIT",
        _ => {
            return Err(ApiError::new(
                409,
                "ADJUSTMENT_REVERSAL_UNSUPPORTED",
                "This adjustment type cannot be reversed automatically",
            ))
        }
    };

    let marker_prefix = format!("Reversal of adjustment {adjustment_id}:%");
    let already_pending: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM adjustments WHERE reason LIKE $1 AND state::text IN ('DRAFT', 'PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED') LIMIT 1",
    )
    .bind(&marker_prefix)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database_error)?;
    if already_pending.is_some() {
        return Err(ApiError::new(
            409,
            "ADJUSTMENT_REVERSAL_EXISTS",
            "A reversal for this adjustment already exists or is pending review",
        ));
    }

    let target_gl_account_id: Uuid = original
        .try_get("target_gl_account_id")
        .map_err(database_error)?;
    let source_attempt_id: Option<Uuid> = original
        .try_get("source_attempt_id")
        .map_err(database_error)?;
    let amount: Decimal = original.try_get("amount").map_err(database_error)?;
    let reverse_commission: bool = original
        .try_get("reverse_commission")
        .map_err(database_error)?;
    let external_dispute_ref: Option<String> = original
        .try_get("external_dispute_ref")
        .map_err(database_error)?;
    let full_reason = format!("Reversal of adjustment {adjustment_id}: {reason}");
    let reversal_id = insert_adjustment(
        &mut tx,
        reversal_type,
        target_gl_account_id,
        source_attempt_id,
        None,
        amount,
        reverse_commission,
        &full_reason,
        external_dispute_ref.as_deref(),
        false,
        "PENDING_REVIEW",
    )
    .await?;
    let amount_text = money4(amount);
    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        "ADJUSTMENT",
        &reversal_id.to_string(),
        json!({
            "reversalOf": adjustment_id,
            "originalType": orig_type,
            "type": reversal_type,
            "amount": amount_text,
            "reason": reason,
        }),
        Some(&reason),
        "STANDARD",
        None,
        Some(Utc::now() + Duration::days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "ADJUSTMENT_REVERSAL_PROPOSED",
        "ADJUSTMENT",
        &reversal_id.to_string(),
        json!({ "reversedAdjustmentId": adjustment_id, "originalType": orig_type }),
        json!({
            "type": reversal_type,
            "state": "PENDING_REVIEW",
            "amount": amount_text,
            "approvalRequestId": approval_id,
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((
        201,
        json!({
            "id": reversal_id,
            "reversedAdjustmentId": adjustment_id,
            "type": reversal_type,
            "state": "PENDING_REVIEW",
            "approvalRequestId": approval_id,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Cash-out decision (`executeCashout`)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CashoutRow {
    id: Uuid,
    merchant_id: Uuid,
    wallet_id: Uuid,
    amount: Decimal,
    state: String,
    wallet_gl_account_id: Uuid,
    wallet_currency: String,
    wallet_status: String,
}

async fn load_cashout(conn: &mut PgConnection, id: Uuid) -> Result<CashoutRow, ApiError> {
    let row = sqlx::query(
        "SELECT c.id, c.merchant_id, w.id AS wallet_id, c.amount::text AS amount,
                c.state::text AS state, w.gl_account_id, w.currency::text AS currency,
                w.status::text AS wallet_status
         FROM cashout_requests c INNER JOIN wallets w ON w.id = c.wallet_id
         WHERE c.id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "CASHOUT_NOT_FOUND",
            "The cash-out request does not exist",
        )
    })?;
    let amount_text: String = row.try_get("amount").map_err(database_error)?;
    Ok(CashoutRow {
        id: row.try_get("id").map_err(database_error)?,
        merchant_id: row.try_get("merchant_id").map_err(database_error)?,
        wallet_id: row.try_get("wallet_id").map_err(database_error)?,
        amount: Decimal::from_str(&amount_text).unwrap_or_default(),
        state: row.try_get("state").map_err(database_error)?,
        wallet_gl_account_id: row.try_get("gl_account_id").map_err(database_error)?,
        wallet_currency: row.try_get("currency").map_err(database_error)?,
        wallet_status: row.try_get("wallet_status").map_err(database_error)?,
    })
}

#[derive(Debug, Clone)]
struct CashoutOutcome {
    status: &'static str,
    idempotent: bool,
    journal_entry_id: Option<Uuid>,
}

fn cashout_conflict(cashout: &CashoutRow, decision: &str) -> ApiError {
    ApiError::new(
        409,
        "CASHOUT_STATE_INVALID",
        format!(
            "The cash-out is '{}' and cannot be {}",
            cashout.state,
            if decision == "APPROVE" {
                "approved"
            } else {
                "rejected"
            }
        ),
    )
    .with_details(json!({
        "cashoutId": cashout.id,
        "state": cashout.state,
        "decision": decision,
    }))
}

/// `executeCashout` (`GovernanceExecution.ts:3233-3490`), including the merchant-direct commission
/// netting the TypeScript runs between the `PROCESSING` claim and the payout (AUTO-21, decision
/// D8). The caller owns the transaction.
async fn execute_cashout(
    state: &AppState,
    conn: &mut PgConnection,
    cashout: CashoutRow,
    decision: &str,
    reason: Option<&str>,
    actor: &AuditActor,
) -> Result<CashoutOutcome, ApiError> {
    if cashout.amount <= Decimal::ZERO {
        return Err(ApiError::new(
            400,
            "CASHOUT_AMOUNT_INVALID",
            "The cash-out amount must be greater than zero",
        ));
    }
    let open_states: Vec<String> = CASHOUT_OPEN_STATES
        .iter()
        .map(|value| (*value).to_owned())
        .collect();

    if decision == "REJECT" {
        if cashout.state == "REJECTED" {
            return Ok(CashoutOutcome {
                status: "SKIPPED",
                idempotent: true,
                journal_entry_id: None,
            });
        }
        if !CASHOUT_OPEN_STATES.contains(&cashout.state.as_str()) {
            return Err(cashout_conflict(&cashout, decision));
        }
        let claimed = sqlx::query(
            "UPDATE cashout_requests SET state = 'REJECTED'::\"CashoutState\", updated_at = now()
             WHERE id = $1::uuid AND state::text = ANY($2::text[])",
        )
        .bind(cashout.id)
        .bind(open_states)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
        if claimed.rows_affected() != 1 {
            return Err(cashout_conflict(&cashout, decision));
        }
        let reason_text = reason
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("No reason supplied");
        let adjustment_reason = format!(
            "Cash-out rejected for request {}: {reason_text}",
            cashout.id
        );
        let adjustment_reason: String = adjustment_reason.chars().take(1000).collect();
        let adjustment_id = insert_adjustment(
            conn,
            "CASHOUT_SUBTRACTION",
            cashout.wallet_gl_account_id,
            None,
            None,
            cashout.amount,
            false,
            &adjustment_reason,
            None,
            false,
            "REJECTED",
        )
        .await?;
        sqlx::query(
            "UPDATE cashout_requests SET adjustment_id = $2::uuid, updated_at = now()
             WHERE id = $1::uuid",
        )
        .bind(cashout.id)
        .bind(adjustment_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
        enqueue_outbox_on(
            conn,
            "cashout.failed",
            "CASHOUT_REQUEST",
            &cashout.id.to_string(),
            Some(cashout.merchant_id),
            json!({
                "cashoutId": cashout.id,
                "amount": money4(cashout.amount),
                "currency": cashout.wallet_currency.trim(),
                "occurredAt": iso_now(),
            }),
        )
        .await?;
        write_audit_on(
            conn,
            actor,
            audit_enabled(state),
            "CASHOUT_REJECTED",
            "CASHOUT_REQUEST",
            &cashout.id.to_string(),
            json!({ "state": cashout.state }),
            json!({
                "state": "REJECTED",
                "reason": reason_text,
                "releasedAmount": money4(cashout.amount),
                "adjustmentId": adjustment_id,
            }),
        )
        .await?;
        return Ok(CashoutOutcome {
            status: "EXECUTED",
            idempotent: false,
            journal_entry_id: None,
        });
    }

    if cashout.state == "COMPLETE" || cashout.state == "SUBTRACTED" {
        return Ok(CashoutOutcome {
            status: "SKIPPED",
            idempotent: true,
            journal_entry_id: None,
        });
    }
    if !CASHOUT_OPEN_STATES.contains(&cashout.state.as_str()) {
        return Err(cashout_conflict(&cashout, decision));
    }
    if cashout.wallet_status != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "WALLET_NOT_ACTIVE",
            "Cash-outs can only be paid from an active wallet",
        )
        .with_details(json!({ "walletStatus": cashout.wallet_status })));
    }
    let merchant_status: Option<String> =
        sqlx::query_scalar("SELECT status::text FROM merchants WHERE id = $1::uuid")
            .bind(cashout.merchant_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    if merchant_status.as_deref() != Some("ACTIVE") {
        return Err(ApiError::new(
            409,
            "MERCHANT_NOT_ACTIVE",
            "Cash-outs can only be paid to an active merchant",
        ));
    }
    let aml_statuses: Vec<String> = AML_OPEN_STATUSES
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    let open_aml_case: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM aml_cases
         WHERE subject_type::text = 'MERCHANT' AND subject_id = $1
           AND status::text = ANY($2::text[])
         LIMIT 1",
    )
    .bind(cashout.merchant_id.to_string())
    .bind(aml_statuses)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    if let Some(aml_case_id) = open_aml_case {
        return Err(ApiError::new(
            409,
            "CASHOUT_AML_HOLD",
            "Cash-outs are blocked while an AML case is open",
        )
        .with_details(json!({ "cashoutId": cashout.id, "amlCaseId": aml_case_id })));
    }
    let claimed = sqlx::query(
        "UPDATE cashout_requests SET state = 'PROCESSING'::\"CashoutState\", updated_at = now()
         WHERE id = $1::uuid AND state::text = ANY($2::text[])",
    )
    .bind(cashout.id)
    .bind(open_states)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    if claimed.rows_affected() != 1 {
        return Err(cashout_conflict(&cashout, decision));
    }

    let currency = cashout.wallet_currency.trim().to_owned();
    // `buildLedgerTemplate("CASHOUT", { amount })`; the reference is the cash-out id, a stable
    // idempotency key, so the ledger itself refuses a second payout of the same request.
    let mut template = build_ledger_template(
        LedgerScenario::Cashout,
        &TemplateInput::amount(cashout.amount),
        &currency,
    )
    .map_err(gov_exec_http)?;
    template.ref_id = cashout.id.to_string();
    let mut accounts = HashMap::new();
    accounts.insert(AccountType::MerchantWallet, cashout.wallet_gl_account_id);
    let context = PostContext {
        accounts,
        merchant_id: Some(cashout.merchant_id.to_string()),
        gateway_id: None,
        credential_set_id: None,
        env: None,
        currency: Some(currency.clone()),
    };
    // Lock order (TS `lockWalletLedgerBalance` with `lockShardsForMany`): wallet advisory lock, the
    // shard rows of the cash-out posting AND every commission-netting posting in the global
    // (account, shard) order in ONE statement, then read the balance. A confirmation locks the same
    // rows in the same order, so a cash-out can never form a cycle with it.
    //
    // Merchant-direct commission netting (AUTO-21, decision D8): this cash-out is already
    // PROCESSING, so `apply` counts it among the open cash-outs and can never take its amount.
    let netting = net_commission_before_cashout(
        conn,
        (&template, &context),
        &CashoutNettingInput {
            merchant_id: cashout.merchant_id,
            wallet_id: cashout.wallet_id,
            wallet_gl_account_id: cashout.wallet_gl_account_id,
            currency: currency.clone(),
            cashout_id: cashout.id,
        },
        netting_at_cashout_enabled(),
        netting_dry_run(),
        audit_enabled(state),
    )
    .await
    .map_err(gov_exec_http)?;
    let balance = netting.wallet_balance;
    if balance < cashout.amount {
        return Err(ApiError::new(
            409,
            "CASHOUT_INSUFFICIENT_BALANCE",
            "The wallet balance does not cover this cash-out",
        )
        .with_details(json!({
            "cashoutId": cashout.id,
            "balance": money4(balance),
            "amount": money4(cashout.amount),
        })));
    }
    // Netting leaves at least the open cash-outs (this one included) in the wallet; refuse if that
    // ever stops holding, exactly like `executeCashout` after `netting.apply`.
    if netting.available_after_netting() < cashout.amount {
        return Err(ApiError::new(
            409,
            "CASHOUT_INSUFFICIENT_BALANCE",
            "The wallet balance does not cover this cash-out after commission netting",
        )
        .with_details(json!({
            "cashoutId": cashout.id,
            "balance": money4(netting.available_after_netting()),
            "amount": money4(cashout.amount),
        })));
    }
    let adjustment_reason: String = format!("Cash-out execution for request {}", cashout.id)
        .chars()
        .take(1000)
        .collect();
    let adjustment_id = insert_adjustment(
        conn,
        "CASHOUT_SUBTRACTION",
        cashout.wallet_gl_account_id,
        None,
        None,
        cashout.amount,
        false,
        &adjustment_reason,
        None,
        false,
        "PENDING_REVIEW",
    )
    .await?;
    let posted = {
        let options = PostOptions::new(context);
        pg_ledger::post_entry(conn, &template, &options)
            .await
            .map_err(ledger_http)?
    };
    sqlx::query(
        "UPDATE adjustments SET state = 'EXECUTED'::\"AdjustmentState\", journal_entry_id = $2::uuid,
                updated_at = now()
         WHERE id = $1::uuid",
    )
    .bind(adjustment_id)
    .bind(posted.entry.id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "UPDATE cashout_requests SET state = 'COMPLETE'::\"CashoutState\", adjustment_id = $2::uuid,
                updated_at = now()
         WHERE id = $1::uuid",
    )
    .bind(cashout.id)
    .bind(adjustment_id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    enqueue_outbox_on(
        conn,
        "cashout.paid",
        "CASHOUT_REQUEST",
        &cashout.id.to_string(),
        Some(cashout.merchant_id),
        json!({
            "cashoutId": cashout.id,
            "amount": money4(cashout.amount),
            "currency": currency,
            "occurredAt": iso_now(),
        }),
    )
    .await?;
    write_audit_on(
        conn,
        actor,
        audit_enabled(state),
        "CASHOUT_EXECUTED",
        "CASHOUT_REQUEST",
        &cashout.id.to_string(),
        json!({ "state": cashout.state }),
        json!({
            "state": "COMPLETE",
            "amount": money4(cashout.amount),
            "adjustmentId": adjustment_id,
            "journalEntryId": posted.entry.id,
        }),
    )
    .await?;
    Ok(CashoutOutcome {
        status: "EXECUTED",
        idempotent: posted.idempotent,
        journal_entry_id: Some(posted.entry.id),
    })
}

fn ledger_http(error: pg_ledger::LedgerError) -> ApiError {
    tracing::error!(code = error.code(), error = %error, "cash-out ledger operation failed");
    ApiError::server_error()
}

/// Map a netting/governance failure onto the API envelope (`GovExecError` carries the TS status,
/// code, message and details).
///
/// A 5xx keeps the TS shape: the generic `SERVER_ERROR` body, with the raw SQL/ledger text logged
/// only (a database error message never reaches the client).
fn gov_exec_http(error: pg_gov_exec::GovExecError) -> ApiError {
    if error.status >= 500 {
        tracing::error!(
            code = %error.code,
            error = %error.message,
            "cash-out commission-netting operation failed"
        );
        return ApiError::server_error();
    }
    let mut mapped = ApiError::new(error.status, error.code, error.message);
    if let Some(details) = error.details {
        mapped = mapped.with_details(details);
    }
    mapped
}

/// A boolean environment flag with the TS `booleanFromEnvironment` spellings (`true/1/yes`,
/// `false/0/no`; anything else takes the default, like the zod coercion).
fn env_flag(name: &str, default: bool) -> bool {
    env_flag_value(std::env::var(name).ok().as_deref(), default)
}

/// The pure half of [`env_flag`] (testable without touching the process environment).
fn env_flag_value(value: Option<&str>, default: bool) -> bool {
    match value {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => default,
        },
        None => default,
    }
}

/// `COMMISSION_NETTING_AT_CASHOUT` (TS default `true`).
fn netting_at_cashout_enabled() -> bool {
    env_flag("COMMISSION_NETTING_AT_CASHOUT", true)
}

/// `COMMISSION_NETTING_DRY_RUN` (TS default `true`: the staged rollout only audits the proposal; an
/// operator turns it off to collect).
fn netting_dry_run() -> bool {
    env_flag("COMMISSION_NETTING_DRY_RUN", true)
}

fn parse_cashout_body(value: Value) -> Result<(String, Option<String>, Vec<String>), ApiError> {
    let mut body = Body::new(value, &["decision", "reason", "checklist"])?;
    let decision = body
        .enum_text("decision", &["APPROVE", "REJECT"], true)
        .unwrap_or_default();
    let reason = body.raw_text("reason", 1000, false);
    let checklist = body.enum_list("checklist", &CASHOUT_CHECKLIST);
    body.finish()?;
    Ok((decision, reason, checklist))
}

async fn process_cashout(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let id = id_param(
        request,
        "CASHOUT_NOT_FOUND",
        "The cash-out request does not exist",
    )?;
    let (decision, reason, checklist) =
        parse_cashout_body(read_body_or_empty(request, payload).await?)?;
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let cashout = load_cashout(&mut tx, id).await?;
    let outcome = execute_cashout(
        state,
        &mut tx,
        cashout,
        &decision,
        reason.as_deref(),
        &actor,
    )
    .await?;
    tx.commit().await.map_err(database_error)?;

    let row = sqlx::query(
        "SELECT state::text AS state, adjustment_id FROM cashout_requests WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let (state_text, adjustment_id) = match row {
        Some(row) => (
            Some(row.try_get::<String, _>("state").map_err(database_error)?),
            row.try_get::<Option<Uuid>, _>("adjustment_id")
                .map_err(database_error)?,
        ),
        None => (None, None),
    };
    if !outcome.idempotent {
        let mut audit = state.pools.main.begin().await.map_err(database_error)?;
        write_audit_on(
            &mut audit,
            &actor,
            audit_enabled(state),
            "CASHOUT_PROCESS_CHECKLIST",
            "CASHOUT_REQUEST",
            &id.to_string(),
            json!({}),
            json!({
                "decision": decision,
                "checklist": checklist,
                "checklistComplete": checklist.len() >= 4,
            }),
        )
        .await?;
        audit.commit().await.map_err(database_error)?;
    }
    Ok((
        200,
        json!({
            "id": id,
            "state": state_text,
            "adjustmentId": adjustment_id,
            "journalEntryId": outcome.journal_entry_id,
            "status": outcome.status,
            "idempotent": outcome.idempotent,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Disputes
// ---------------------------------------------------------------------------------------------

fn parse_dispute_body(value: Value) -> Result<Value, ApiError> {
    let mut body = Body::new(
        value,
        &[
            "attemptId",
            "gatewayId",
            "railId",
            "externalDisputeRef",
            "source",
            "reasonCode",
            "amount",
            "currency",
        ],
    )?;
    let attempt_id = body.text("attemptId", 1, 64, true).unwrap_or_default();
    let gateway_id = body.text("gatewayId", 1, 64, true).unwrap_or_default();
    let rail_id = body.text("railId", 1, 64, true).unwrap_or_default();
    let external_reference = body
        .text("externalDisputeRef", 2, 120, true)
        .unwrap_or_default();
    let source = body
        .enum_text("source", &DISPUTE_SOURCES, true)
        .unwrap_or_default();
    let reason_code = body.text("reasonCode", 1, 80, false);
    let amount_text = {
        let valid = body
            .raw("amount")
            .and_then(Value::as_str)
            .is_some_and(is_money_input);
        body.pattern(
            "amount",
            1,
            19,
            valid,
            "Invalid string: must match /^\\d{1,14}(\\.\\d{1,4})?$/",
        )
        .unwrap_or_default()
    };
    let currency_valid = body
        .raw("currency")
        .and_then(Value::as_str)
        .is_some_and(|value| value.chars().count() == 3);
    let currency = body
        .pattern(
            "currency",
            3,
            3,
            currency_valid,
            "Currency must be a three-letter ISO code",
        )
        .unwrap_or_default();
    body.finish()?;
    for (field, raw) in [
        ("attemptId", &attempt_id),
        ("gatewayId", &gateway_id),
        ("railId", &rail_id),
    ] {
        Uuid::parse_str(raw).map_err(|_| invalid_uuid(field))?;
    }
    Ok(json!({
        "attemptId": attempt_id,
        "gatewayId": gateway_id,
        "railId": rail_id,
        "externalDisputeRef": external_reference,
        "source": source,
        "reasonCode": reason_code,
        "amount": amount_text,
        "currency": currency,
    }))
}

async fn create_dispute(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let body = parse_dispute_body(read_body_or_empty(request, payload).await?)?;
    let external_reference = body["externalDisputeRef"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let gateway_id = body["gatewayId"].as_str().unwrap_or_default().to_owned();
    let reference_id = format!("{gateway_id}:{external_reference}");
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let job_id = pg_types::new_v7();
    let now = now_naive();
    sqlx::query(
        "INSERT INTO background_jobs
            (id, created_at, updated_at, job_type, reference_type, reference_id, payload_json,
             state, attempts, max_attempts, available_at)
         VALUES ($1::uuid, $2, $2, 'ADJUSTMENT_EXECUTION'::\"BackgroundJobType\", 'DISPUTE_INTAKE',
                 $3, $4::jsonb, 'QUEUED'::\"BackgroundJobState\", 0, 5, $2)",
    )
    .bind(job_id)
    .bind(now)
    .bind(reference_id.as_str())
    .bind(json!({
        "kind": "DISPUTE_INTAKE",
        "attemptId": body["attemptId"],
        "gatewayId": body["gatewayId"],
        "railId": body["railId"],
        "externalDisputeRef": external_reference,
        "source": body["source"],
        "reasonCode": body["reasonCode"],
        "amount": body["amount"],
        "currency": body["currency"],
        "actorUserId": actor.id,
        "actorRole": actor.role,
    }))
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    tx.commit().await.map_err(database_error)?;
    Ok((
        202,
        json!({
            "jobId": job_id,
            "status": "QUEUED",
            "externalDisputeRef": external_reference,
        }),
    ))
}

#[allow(clippy::type_complexity)]
fn parse_evidence_body(
    value: Value,
) -> Result<(Map<String, Value>, Option<String>, Vec<String>), ApiError> {
    let mut body = Body::new(value, &["evidence", "notes", "checklist"])?;
    let evidence = body.record("evidence");
    let notes = body.text("notes", 1, 2000, false);
    let checklist = body.enum_list("checklist", &EVIDENCE_CHECKLIST);
    body.finish()?;
    Ok((evidence, notes, checklist))
}

async fn submit_dispute_evidence(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let id = id_param(request, "DISPUTE_NOT_FOUND", "The dispute does not exist")?;
    let (evidence, notes, checklist) =
        parse_evidence_body(read_body_or_empty(request, payload).await?)?;
    let row = sqlx::query(
        "SELECT status::text AS status, evidence_due_at, evidence_json
         FROM disputes WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?
    .ok_or_else(|| ApiError::new(404, "DISPUTE_NOT_FOUND", "The dispute does not exist"))?;
    let status: String = row.try_get("status").map_err(database_error)?;
    let evidence_due_at: Option<NaiveDateTime> =
        row.try_get("evidence_due_at").map_err(database_error)?;
    let existing: Option<Value> = row.try_get("evidence_json").map_err(database_error)?;
    if !DISPUTE_OPEN_STATUSES.contains(&status.as_str()) || status == "EVIDENCE_SUBMITTED" {
        return Err(ApiError::new(
            409,
            "DISPUTE_NOT_OPEN_FOR_EVIDENCE",
            "The dispute is not open for evidence submission",
        ));
    }
    if evidence_due_at.is_some_and(|due| due < now_naive()) {
        return Err(ApiError::new(
            409,
            "DISPUTE_EVIDENCE_WINDOW_CLOSED",
            "The dispute evidence window has closed",
        ));
    }
    let mut merged: Map<String, Value> = existing
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let submitted_keys: Vec<String> = evidence.keys().cloned().collect();
    for (key, value) in evidence {
        merged.insert(key, value);
    }
    if let Some(notes) = &notes {
        merged.insert("notes".to_owned(), json!(notes));
    }
    let submitted_at = iso_now();
    merged.insert("submittedAt".to_owned(), json!(submitted_at));
    let before_submitted = existing
        .as_ref()
        .and_then(|value| value.get("submittedAt"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    sqlx::query(
        "UPDATE disputes SET status = 'EVIDENCE_SUBMITTED'::\"DisputeStatus\", evidence_json = $2::jsonb,
                updated_at = now()
         WHERE id = $1::uuid",
    )
    .bind(id)
    .bind(Value::Object(merged.clone()))
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "DISPUTE_EVIDENCE_SUBMITTED",
        "DISPUTE",
        &id.to_string(),
        json!({ "status": status, "evidenceSubmittedAt": before_submitted }),
        json!({
            "status": "EVIDENCE_SUBMITTED",
            "submittedAt": submitted_at,
            "keys": submitted_keys,
            "checklist": checklist,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((
        200,
        json!({
            "id": id,
            "status": "EVIDENCE_SUBMITTED",
            "evidenceSubmittedAt": submitted_at,
            "evidenceJson": Value::Object(merged),
        }),
    ))
}

#[derive(Debug, Clone)]
struct DisputeAttachmentRow {
    id: Uuid,
    dispute_id: Uuid,
    merchant_id: Uuid,
    label: String,
    uploaded_by_id: String,
    created_at: DateTime<Utc>,
    file_name: Option<String>,
    mime_type: Option<String>,
    byte_size: Option<i64>,
    sha256: Option<String>,
    status: Option<String>,
    av_scan_status: Option<String>,
}

fn attachment_json(row: &DisputeAttachmentRow) -> Value {
    json!({
        "id": row.id,
        "disputeId": row.dispute_id,
        "merchantId": row.merchant_id,
        "label": row.label,
        "uploadedById": row.uploaded_by_id,
        "createdAt": iso_utc(row.created_at),
        "fileName": row.file_name,
        "mimeType": row.mime_type,
        "byteSize": row.byte_size.map(|value| value.to_string()),
        "sha256": row.sha256,
        "status": row.status,
        "avScanStatus": row.av_scan_status,
    })
}

async fn load_attachment(
    conn: &mut PgConnection,
    dispute_id: Uuid,
    attachment_id: Uuid,
) -> Result<(DisputeAttachmentRow, Uuid), ApiError> {
    let row = sqlx::query(
        "SELECT da.id, da.dispute_id, da.merchant_id, da.label, da.uploaded_by_id,
                da.created_at, da.storage_object_id,
                so.original_filename, so.detected_mime_type, so.byte_size, so.sha256_hex,
                so.status::text AS status, so.av_scan_status::text AS av_scan_status
         FROM dispute_attachments da
         INNER JOIN storage_objects so ON so.id = da.storage_object_id
         WHERE da.id = $1::uuid AND da.dispute_id = $2::uuid",
    )
    .bind(attachment_id)
    .bind(dispute_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "DISPUTE_ATTACHMENT_NOT_FOUND",
            "The dispute attachment does not exist",
        )
    })?;
    let storage_object_id: Uuid = row.try_get("storage_object_id").map_err(database_error)?;
    Ok((
        DisputeAttachmentRow {
            id: row.try_get("id").map_err(database_error)?,
            dispute_id: row.try_get("dispute_id").map_err(database_error)?,
            merchant_id: row.try_get("merchant_id").map_err(database_error)?,
            label: row.try_get("label").map_err(database_error)?,
            uploaded_by_id: row.try_get("uploaded_by_id").map_err(database_error)?,
            created_at: row.try_get("created_at").map_err(database_error)?,
            file_name: row.try_get("original_filename").map_err(database_error)?,
            mime_type: row.try_get("detected_mime_type").map_err(database_error)?,
            byte_size: row.try_get("byte_size").map_err(database_error)?,
            sha256: row.try_get("sha256_hex").map_err(database_error)?,
            status: row.try_get("status").map_err(database_error)?,
            av_scan_status: row.try_get("av_scan_status").map_err(database_error)?,
        },
        storage_object_id,
    ))
}

async fn upload_dispute_attachment(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let dispute_id = param_before(request, 1)
        .map(|raw| uuid_or(&raw, "DISPUTE_NOT_FOUND", "The dispute does not exist"))
        .transpose()?
        .ok_or_else(|| ApiError::new(404, "DISPUTE_NOT_FOUND", "The dispute does not exist"))?;
    let row = sqlx::query(
        "SELECT pa.merchant_id FROM disputes d INNER JOIN payment_attempts pa ON pa.id = d.attempt_id
         WHERE d.id = $1::uuid",
    )
    .bind(dispute_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?
    .ok_or_else(|| {
        ApiError::new(404, "DISPUTE_NOT_FOUND", "The dispute does not exist")
    })?;
    let merchant_id: Uuid = row.try_get("merchant_id").map_err(database_error)?;
    let raw = crate::http::read_payload(payload, RAW_DISPUTE_ATTACHMENT).await?;
    if raw.is_empty() {
        return Err(ApiError::new(
            400,
            "UPLOAD_REQUIRED",
            "An evidence file is required",
        ));
    }
    let metadata = upload_metadata(request, true)?;
    let file_name = header_text(request, "x-upload-filename")
        .map(|value| decode_uri_component(&value))
        .unwrap_or_else(|| "evidence".to_owned());
    let label = js_string(metadata.get("label")).unwrap_or_else(|| file_name.clone());
    let label: String = label.chars().take(255).collect();
    let claimed_mime = header_text(request, "x-upload-content-type");
    let staged = stage_upload(
        state,
        StorageNamespace::DisputeEvidence,
        raw.as_ref(),
        Some(&file_name),
        claimed_mime.as_deref(),
        Some(merchant_id),
        &actor.id.to_string(),
        json!({ "disputeId": dispute_id, "label": label }),
    )
    .await?;

    let result = async {
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let attachment_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO dispute_attachments
                (id, dispute_id, merchant_id, storage_object_id, label, uploaded_by_id)
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4::uuid, $5, $6)",
        )
        .bind(attachment_id)
        .bind(dispute_id)
        .bind(merchant_id)
        .bind(staged.object_id)
        .bind(label.as_str())
        .bind(actor.id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        bind_object(
            &mut tx,
            staged.object_id,
            "DISPUTE_ATTACHMENT",
            &attachment_id.to_string(),
            &actor.id.to_string(),
            "DISPUTE_EVIDENCE_UPLOAD",
            false,
        )
        .await?;
        let (attachment, _) = load_attachment(&mut tx, dispute_id, attachment_id).await?;
        tx.commit().await.map_err(database_error)?;
        Ok::<(DisputeAttachmentRow, u16), ApiError>((attachment, 201))
    }
    .await;
    match result {
        Ok((attachment, status)) => Ok((
            status,
            json!({ "attachment": attachment_json(&attachment) }),
        )),
        Err(error) => {
            discard_staged(state, staged.object_id).await;
            Err(error)
        }
    }
}

async fn delete_dispute_attachment(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let attachment_id = id_param(
        request,
        "DISPUTE_ATTACHMENT_NOT_FOUND",
        "The dispute attachment does not exist",
    )?;
    let dispute_id = param_before(request, 2)
        .map(|raw| uuid_or(&raw, "DISPUTE_NOT_FOUND", "The dispute does not exist"))
        .transpose()?
        .ok_or_else(|| ApiError::new(404, "DISPUTE_NOT_FOUND", "The dispute does not exist"))?;
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let (attachment, storage_object_id) =
        load_attachment(&mut tx, dispute_id, attachment_id).await?;
    sqlx::query("DELETE FROM dispute_attachments WHERE id = $1::uuid")
        .bind(attachment.id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
    release_object(
        &mut tx,
        storage_object_id,
        "DISPUTE_ATTACHMENT",
        &attachment.id.to_string(),
        &actor.id.to_string(),
        "DISPUTE_ATTACHMENT_DELETED",
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((200, json!({ "id": attachment.id, "deleted": true })))
}

// ---------------------------------------------------------------------------------------------
// Reconciliation sources and upload
// ---------------------------------------------------------------------------------------------

async fn create_statement_source(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let value = read_body_or_empty(request, payload).await?;
    let mut body = Body::new(
        value,
        &[
            "gatewayId",
            "type",
            "scheduleCron",
            "parserConfig",
            "settlementLagDays",
            "dedupeKeyTemplate",
            "currency",
            "env",
            "credentialSetId",
            "name",
            "code",
            "active",
            "checklist",
        ],
    )?;
    let gateway_id = body.text("gatewayId", 1, 64, true).unwrap_or_default();
    let source_type = body
        .enum_text("type", &STATEMENT_SOURCE_TYPES, true)
        .unwrap_or_default();
    let schedule_cron = body.text("scheduleCron", 1, 120, false);
    let mut parser_config = body.record("parserConfig");
    let name = body.text("name", 2, 160, false);
    let code = body.text("code", 2, 64, false);
    if let Some(code) = &code {
        if !code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Err(ApiError::invalid_body(json!([Issue::custom(
                vec!["code".to_owned()],
                "Code must be 2-64 letters, digits, underscores or hyphens"
            )])));
        }
    }
    let active = match body.raw("active") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => {
            return Err(ApiError::invalid_body(json!([Issue::invalid_type(
                vec!["active".to_owned()],
                "boolean"
            )])))
        }
    };
    let checklist = body.enum_list("checklist", &PARSER_CHECKLIST);
    let settlement_lag_days = if body.present("settlementLagDays") {
        body.integer("settlementLagDays", 0, 365)
            .unwrap_or_default()
    } else {
        0
    };
    let dedupe = body.text("dedupeKeyTemplate", 1, 200, false);
    let currency_valid = body
        .raw("currency")
        .and_then(Value::as_str)
        .is_some_and(is_currency);
    let currency = body.pattern(
        "currency",
        3,
        3,
        currency_valid,
        "Currency must be a three-letter ISO code",
    );
    let env = body.text("env", 1, 16, false);
    let credential_set = body.text("credentialSetId", 1, 64, false);
    body.finish()?;
    let gateway_uuid = Uuid::parse_str(&gateway_id).map_err(|_| invalid_uuid("gatewayId"))?;
    let credential_uuid = match credential_set {
        Some(raw) => Some(Uuid::parse_str(&raw).map_err(|_| invalid_uuid("credentialSetId"))?),
        None => None,
    };
    // `statement_sources` has no name/code/active/format columns: persist the metadata in
    // `parser_config`, the same place `PATCH` merges it, and keep `format`/`fileType` aligned.
    if let Some(value) = &name {
        parser_config.insert("name".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = &code {
        parser_config.insert("code".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = active {
        parser_config.insert("active".to_owned(), Value::Bool(value));
    }
    let format = parser_config
        .get("format")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            parser_config
                .get("fileType")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    if let Some(format) = &format {
        parser_config.insert("format".to_owned(), Value::String(format.clone()));
        parser_config.insert("fileType".to_owned(), Value::String(format.clone()));
    }
    let actor = AuditActor::from_request(principal, request)?;
    let id = pg_types::new_v7();
    let now = now_naive();
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    sqlx::query(
        "INSERT INTO statement_sources
            (id, created_at, updated_at, gateway_id, type, schedule_cron, parser_config,
             settlement_lag_days, dedupe_key_template, currency, env, credential_set_id)
         VALUES ($1::uuid, $2, $2, $3::uuid, $4::\"StatementSourceType\", $5, $6::jsonb, $7, $8,
                 $9, $10, $11::uuid)",
    )
    .bind(id)
    .bind(now)
    .bind(gateway_uuid)
    .bind(source_type.as_str())
    .bind(schedule_cron.as_deref())
    .bind(Value::Object(parser_config.clone()))
    .bind(i32::try_from(settlement_lag_days).unwrap_or_default())
    .bind(dedupe.as_deref())
    .bind(currency.as_deref())
    .bind(env.as_deref())
    .bind(credential_uuid)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "RECONCILIATION_SOURCE_CREATED",
        "STATEMENT_SOURCE",
        &id.to_string(),
        json!({}),
        json!({
            "gatewayId": gateway_uuid.to_string(),
            "type": source_type.clone(),
            "name": name,
            "code": code,
            "active": active,
            "format": format,
            "checklist": checklist,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((201, json!({ "id": id, "type": source_type })))
}

/// A `PATCH` field that can be absent, explicit `null`, or a value.
enum Patch<T> {
    Missing,
    Null,
    Value(T),
}

impl<T> Patch<T> {
    fn is_present(&self) -> bool {
        !matches!(self, Self::Missing)
    }

    fn as_option(&self) -> Option<&T> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }
}

fn patch_string(
    map: &Map<String, Value>,
    key: &str,
    max: usize,
) -> Result<Patch<String>, ApiError> {
    match map.get(key) {
        None => Ok(Patch::Missing),
        Some(Value::Null) => Ok(Patch::Null),
        Some(Value::String(text)) => {
            if text.chars().count() > max {
                Err(ApiError::invalid_body(json!([Issue::too_big(
                    vec![key.to_owned()],
                    i64::try_from(max).unwrap_or(i64::MAX),
                    true
                )])))
            } else {
                Ok(Patch::Value(text.clone()))
            }
        }
        Some(_) => Err(ApiError::invalid_body(json!([Issue::invalid_type(
            vec![key.to_owned()],
            "string"
        )]))),
    }
}

async fn patch_statement_source(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let id = id_param(
        request,
        "STATEMENT_SOURCE_NOT_FOUND",
        "The statement source does not exist",
    )?;
    let value = read_body_or_empty(request, payload).await?;
    let map = match &value {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    let mut body = Body::new(
        value,
        &[
            "scheduleCron",
            "settlementLagDays",
            "dedupeKeyTemplate",
            "parserConfig",
            "active",
            "currency",
            "env",
            "credentialSetId",
            "checklist",
        ],
    )?;
    let schedule_cron = patch_string(&map, "scheduleCron", 120)?;
    let settlement_lag = match map.get("settlementLagDays") {
        None => Patch::Missing,
        Some(value) => {
            let Some(number) = value.as_i64() else {
                return Err(ApiError::invalid_body(json!([Issue::invalid_type(
                    vec!["settlementLagDays".to_owned()],
                    "int"
                )])));
            };
            if !(0..=365).contains(&number) {
                return Err(ApiError::invalid_body(json!([if number < 0 {
                    Issue::too_small(vec!["settlementLagDays".to_owned()], 0, true)
                } else {
                    Issue::too_big(vec!["settlementLagDays".to_owned()], 365, true)
                }])));
            }
            Patch::Value(i32::try_from(number).unwrap_or_default())
        }
    };
    let dedupe = patch_string(&map, "dedupeKeyTemplate", 200)?;
    let currency = patch_string(&map, "currency", 3)?;
    if currency
        .as_option()
        .is_some_and(|value| !is_currency(value))
    {
        return Err(ApiError::invalid_body(json!([Issue::custom(
            vec!["currency".to_owned()],
            "Currency must be a three-letter ISO code"
        )])));
    }
    let env = patch_string(&map, "env", 16)?;
    let credential_set = patch_string(&map, "credentialSetId", 64)?;
    if let Some(value) = credential_set.as_option() {
        Uuid::parse_str(value).map_err(|_| invalid_uuid("credentialSetId"))?;
    }
    let active = match map.get("active") {
        None => Patch::Missing,
        Some(Value::Null) => Patch::Null,
        Some(Value::Bool(value)) => Patch::Value(*value),
        Some(_) => {
            return Err(ApiError::invalid_body(json!([Issue::invalid_type(
                vec!["active".to_owned()],
                "boolean"
            )])))
        }
    };
    let parser_patch = match map.get("parserConfig") {
        None => Patch::Missing,
        Some(Value::Null) => Patch::Null,
        Some(Value::Object(entries)) => Patch::Value(entries.clone()),
        Some(_) => {
            return Err(ApiError::invalid_body(json!([Issue::invalid_type(
                vec!["parserConfig".to_owned()],
                "record"
            )])))
        }
    };
    let checklist = body.enum_list("checklist", &PARSER_CHECKLIST);
    body.finish()?;
    if !schedule_cron.is_present()
        && !settlement_lag.is_present()
        && !dedupe.is_present()
        && !parser_patch.is_present()
        && !active.is_present()
        && !currency.is_present()
        && !env.is_present()
        && !credential_set.is_present()
    {
        return Err(ApiError::invalid_body(json!([Issue::custom(
            Vec::new(),
            "At least one field is required"
        )])));
    }

    let source = sqlx::query(
        "SELECT id, schedule_cron, settlement_lag_days, dedupe_key_template, parser_config,
                currency::text AS currency, env, credential_set_id
         FROM statement_sources WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "STATEMENT_SOURCE_NOT_FOUND",
            "The statement source does not exist",
        )
    })?;
    let current_parser: Map<String, Value> = source
        .try_get::<Option<Value>, _>("parser_config")
        .map_err(database_error)?
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut next_parser = current_parser.clone();
    if let Patch::Value(entries) = &parser_patch {
        for (key, value) in entries {
            next_parser.insert(key.clone(), value.clone());
        }
    }
    if let Patch::Value(active) = &active {
        next_parser.insert("active".to_owned(), Value::Bool(*active));
    }
    let before_active = current_parser
        .get("active")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let after_active = next_parser
        .get("active")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let updated = sqlx::query(
        "UPDATE statement_sources SET
            schedule_cron = CASE WHEN $2 THEN $3 ELSE schedule_cron END,
            settlement_lag_days = CASE WHEN $4 THEN $5 ELSE settlement_lag_days END,
            dedupe_key_template = CASE WHEN $6 THEN $7 ELSE dedupe_key_template END,
            currency = CASE WHEN $8 THEN $9 ELSE currency END,
            env = CASE WHEN $10 THEN $11 ELSE env END,
            credential_set_id = CASE WHEN $12 THEN $13::uuid ELSE credential_set_id END,
            parser_config = $14::jsonb,
            updated_at = now()
         WHERE id = $1::uuid
         RETURNING id, schedule_cron, settlement_lag_days, dedupe_key_template, parser_config",
    )
    .bind(id)
    .bind(schedule_cron.is_present())
    .bind(schedule_cron.as_option().map(String::as_str))
    .bind(settlement_lag.is_present())
    .bind(*settlement_lag.as_option().unwrap_or(&0))
    .bind(dedupe.is_present())
    .bind(dedupe.as_option().map(String::as_str))
    .bind(currency.is_present())
    .bind(currency.as_option().map(String::as_str))
    .bind(env.is_present())
    .bind(env.as_option().map(String::as_str))
    .bind(credential_set.is_present())
    .bind(credential_set.as_option().map(String::as_str))
    .bind(Value::Object(next_parser))
    .fetch_one(&mut *tx)
    .await
    .map_err(database_error)?;
    let schedule_after: Option<String> =
        updated.try_get("schedule_cron").map_err(database_error)?;
    let lag_after: i32 = updated
        .try_get("settlement_lag_days")
        .map_err(database_error)?;
    let parser_after: Option<Value> = updated.try_get("parser_config").map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "RECONCILIATION_SOURCE_UPDATED",
        "STATEMENT_SOURCE",
        &id.to_string(),
        json!({
            "scheduleCron": source.try_get::<Option<String>, _>("schedule_cron").map_err(database_error)?,
            "settlementLagDays": source.try_get::<i32, _>("settlement_lag_days").map_err(database_error)?,
            "dedupeKeyTemplate": source.try_get::<Option<String>, _>("dedupe_key_template").map_err(database_error)?,
            "active": before_active,
        }),
        json!({
            "scheduleCron": schedule_after,
            "settlementLagDays": lag_after,
            "dedupeKeyTemplate": updated.try_get::<Option<String>, _>("dedupe_key_template").map_err(database_error)?,
            "active": after_active,
            "checklist": checklist,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((
        200,
        json!({
            "id": id,
            "active": parser_after
                .as_ref()
                .and_then(Value::as_object)
                .and_then(|parser| parser.get("active"))
                .and_then(Value::as_bool)
                .unwrap_or(true),
            "settlementLagDays": lag_after,
            "scheduleCron": schedule_after,
        }),
    ))
}

fn is_currency(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn parse_window(
    metadata: &Map<String, Value>,
    now: DateTime<Utc>,
) -> (NaiveDateTime, NaiveDateTime) {
    let start = metadata
        .get("periodStart")
        .and_then(Value::as_str)
        .and_then(parse_js_datetime)
        .unwrap_or_else(|| (now - Duration::days(31)).naive_utc());
    let end = metadata
        .get("periodEnd")
        .and_then(Value::as_str)
        .and_then(parse_js_datetime)
        .unwrap_or_else(|| now.naive_utc());
    (start, end)
}

async fn upload_statement(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let raw = crate::http::read_payload(payload, RAW_RECONCILIATION_UPLOAD).await?;
    if raw.is_empty() {
        return Err(ApiError::new(
            400,
            "STATEMENT_FILE_REQUIRED",
            "A statement file payload is required",
        ));
    }
    let source_raw = header_text(request, "x-statement-source-id").unwrap_or_default();
    if source_raw.is_empty() {
        return Err(ApiError::new(
            400,
            "STATEMENT_SOURCE_REQUIRED",
            "The statement source identifier header is required",
        ));
    }
    let source_id = Uuid::parse_str(source_raw.trim()).map_err(|_| {
        ApiError::new(
            404,
            "STATEMENT_SOURCE_NOT_FOUND",
            "Statement source not found",
        )
    })?;
    let metadata = upload_metadata(request, false)?;
    let now = Utc::now();
    let (window_start, window_end) = parse_window(&metadata, now);
    let currency = metadata
        .get("currency")
        .and_then(Value::as_str)
        .map(|value| value.trim().to_ascii_uppercase())
        .filter(|value| !value.is_empty());
    if currency.as_deref().is_some_and(|value| !is_currency(value)) {
        return Err(ApiError::new(
            400,
            "STATEMENT_CURRENCY_INVALID",
            "The statement currency must be a three-letter ISO code",
        ));
    }
    let auto_post = metadata.get("autoPost").and_then(Value::as_bool);
    let file_name =
        header_text(request, "x-upload-filename").map(|value| decode_uri_component(&value));
    let file_hash = pg_crypto::sha256_hex(raw.as_ref());
    let claimed_mime = header_text(request, "x-upload-content-type");
    let staged = stage_upload(
        state,
        StorageNamespace::ReconStatements,
        raw.as_ref(),
        file_name.as_deref(),
        claimed_mime.as_deref(),
        None,
        &actor.id.to_string(),
        json!({ "statementSourceId": source_id }),
    )
    .await?;

    let result = async {
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let source_exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM statement_sources WHERE id = $1::uuid")
                .bind(source_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if source_exists.is_none() {
            return Err(ApiError::new(
                404,
                "STATEMENT_SOURCE_NOT_FOUND",
                "Statement source not found",
            ));
        }
        let existing: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT id, statement_source_id FROM reconciliation_runs
             WHERE statement_source_id = $1::uuid AND file_hash = $2",
        )
        .bind(source_id)
        .bind(file_hash.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        if existing.is_some_and(|(_, run_source)| run_source != source_id) {
            return Err(ApiError::new(
                409,
                "STATEMENT_FILE_HASH_CONFLICT",
                "This statement file was already uploaded for a different statement source",
            ));
        }
        let idempotent = existing.is_some();
        let run_id = match existing {
            Some((run_id, _)) => run_id,
            None => {
                let run_id = pg_types::new_v7();
                let now_naive = now.naive_utc();
                sqlx::query(
                    "INSERT INTO reconciliation_runs
                        (id, created_at, updated_at, statement_source_id, window_start, window_end,
                         file_hash, stats_json, file_name, storage_object_id, currency, auto_post)
                     VALUES ($1::uuid, $2, $2, $3::uuid, $4, $5, $6, '{}'::jsonb, $7, $8::uuid,
                             $9, $10)",
                )
                .bind(run_id)
                .bind(now_naive)
                .bind(source_id)
                .bind(window_start)
                .bind(window_end)
                .bind(file_hash.as_str())
                .bind(file_name.as_deref())
                .bind(staged.object_id)
                .bind(currency.as_deref())
                .bind(auto_post)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
                bind_object(
                    &mut tx,
                    staged.object_id,
                    "RECON_RUN",
                    &run_id.to_string(),
                    &actor.id.to_string(),
                    "RECON_STATEMENT_INGEST",
                    true,
                )
                .await?;
                run_id
            }
        };
        let live_job: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM background_jobs
             WHERE job_type::text = 'RECONCILIATION_RUN' AND reference_type = 'RECONCILIATION_RUN'
               AND reference_id = $1 AND state::text = ANY($2::text[])
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(run_id.to_string())
        .bind(vec!["QUEUED".to_owned(), "RUNNING".to_owned()])
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let job_id = match live_job {
            Some(job_id) => job_id,
            None => {
                let job_id = pg_types::new_v7();
                let now_naive = now.naive_utc();
                sqlx::query(
                    "INSERT INTO background_jobs
                        (id, created_at, updated_at, job_type, reference_type, reference_id,
                         payload_json, state, attempts, max_attempts, available_at)
                     VALUES ($1::uuid, $2, $2, 'RECONCILIATION_RUN'::\"BackgroundJobType\",
                             'RECONCILIATION_RUN', $3, $4::jsonb, 'QUEUED'::\"BackgroundJobState\",
                             0, 5, $2)",
                )
                .bind(job_id)
                .bind(now_naive)
                .bind(run_id.to_string())
                .bind(json!({
                    "runId": run_id,
                    "statementSourceId": source_id,
                }))
                .execute(&mut *tx)
                .await
                .map_err(database_error)?;
                job_id
            }
        };
        tx.commit().await.map_err(database_error)?;
        Ok::<(Uuid, Uuid, bool), ApiError>((run_id, job_id, idempotent))
    }
    .await;
    let (run_id, job_id, idempotent) = match result {
        Ok(resolved) => resolved,
        Err(error) => {
            discard_staged(state, staged.object_id).await;
            return Err(error);
        }
    };
    if idempotent {
        // The canonical run already holds its own blob; the staged copy is unused.
        discard_staged(state, staged.object_id).await;
    }
    let checklist: Vec<String> = metadata
        .get("checklist")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .take(10)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut audit = state.pools.main.begin().await.map_err(database_error)?;
    write_audit_on(
        &mut audit,
        &actor,
        audit_enabled(state),
        "RECONCILIATION_UPLOAD_CHECKLIST",
        "RECONCILIATION_RUN",
        &run_id.to_string(),
        json!({}),
        json!({
            "checklist": checklist,
            "idempotent": idempotent,
            "currency": currency,
            "autoPost": auto_post,
        }),
    )
    .await?;
    audit.commit().await.map_err(database_error)?;
    Ok((
        202,
        json!({
            "runId": run_id,
            "jobId": job_id,
            "fileHash": file_hash,
            "state": "QUEUED",
            "idempotent": idempotent,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Dashboard snapshot audit
// ---------------------------------------------------------------------------------------------

async fn stats_export_audit(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let mut body = Body::new(
        read_body_or_empty(request, payload).await?,
        &["period", "checklist"],
    )?;
    let period = body.text("period", 1, 32, true).unwrap_or_default();
    let checklist = body.enum_list("checklist", &STATS_CHECKLIST);
    body.finish()?;
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let audit_id = write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "DASHBOARD_SNAPSHOT_EXPORTED",
        "DASHBOARD",
        "snapshot",
        json!({}),
        json!({ "period": period, "checklist": checklist }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((201, json!({ "id": audit_id })))
}

// ---------------------------------------------------------------------------------------------
// Client-side export/copy audit (S-SEC-13, GAP-073)
// ---------------------------------------------------------------------------------------------

/// The validated `POST /internal/admin/audit/client-export` body (`admin.ts:1588-1596`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClientExportBody {
    surface: String,
    entity_type: Option<String>,
    entity_id: Option<String>,
    format: String,
    record_count: i64,
    checklist: Vec<String>,
}

/// `clientExportSchema` (`admin.ts:1587-1596`). The payload is metadata only: the browser has
/// already produced the file/clipboard content, so nothing is stored or returned but the audit id.
fn parse_client_export_body(value: Value) -> Result<ClientExportBody, ApiError> {
    let mut body = Body::new(
        value,
        &[
            "surface",
            "entityType",
            "entityId",
            "format",
            "recordCount",
            "checklist",
        ],
    )?;
    let surface = body
        .enum_exact("surface", &CLIENT_EXPORT_SURFACES, true)
        .unwrap_or_default();
    let entity_type = body.text("entityType", 1, 64, false);
    let entity_id = body.text("entityId", 1, 64, false);
    let format = body
        .enum_exact("format", &CLIENT_EXPORT_FORMATS, false)
        .unwrap_or_else(|| "COPY".to_owned());
    let record_count = if body.present("recordCount") {
        body.integer("recordCount", 0, 10_000_000)
            .unwrap_or_default()
    } else {
        0
    };
    let checklist = body.trimmed_string_list("checklist", 1, 64);
    body.finish()?;
    Ok(ClientExportBody {
        surface,
        entity_type,
        entity_id,
        format,
        record_count,
        checklist,
    })
}

async fn client_export_audit(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    // `auditActor(request)`: the actor, role, client IP and user agent of the staff session.
    let actor = AuditActor::from_request(principal, request)?;
    let raw = read_body_or_empty(request, payload).await?;
    let body = parse_client_export_body(raw)?;
    let entity_id = body
        .entity_id
        .clone()
        .unwrap_or_else(|| body.surface.clone());
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let audit_id = write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "CLIENT_EXPORT_AUDITED",
        "CLIENT_EXPORT",
        &entity_id,
        json!({}),
        json!({
            "surface": body.surface,
            "entityType": body.entity_type,
            "entityId": body.entity_id,
            "format": body.format,
            "recordCount": body.record_count,
            "checklist": body.checklist,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((201, json!({ "id": audit_id })))
}

// ---------------------------------------------------------------------------------------------
// Brand assets
// ---------------------------------------------------------------------------------------------

fn parse_asset_body(value: Value) -> Result<Value, ApiError> {
    let mut body = Body::new(
        value,
        &["name", "mime", "sizeBytes", "storageKey", "sha256"],
    )?;
    let name = body.raw_text("name", 120, true).unwrap_or_default();
    if name.is_empty() {
        body.issues
            .push(Issue::too_small(vec!["name".to_owned()], 1, true));
    }
    let mime = body
        .enum_text("mime", &["image/png", "image/svg+xml"], true)
        .unwrap_or_default();
    let size = body.integer("sizeBytes", 1, 2_000_000).unwrap_or_default();
    let storage_key = body.text("storageKey", 1, 300, true).unwrap_or_default();
    let sha256_valid = body
        .raw("sha256")
        .and_then(Value::as_str)
        .is_some_and(is_sha256_hex);
    let sha256 = body
        .pattern(
            "sha256",
            64,
            64,
            sha256_valid,
            "Invalid string: must match /^[a-f0-9]{64}$/",
        )
        .unwrap_or_default();
    body.finish()?;
    Ok(json!({
        "name": name,
        "mime": if mime == "image/png" { "IMAGE_PNG" } else { "IMAGE_SVG_XML" },
        "sizeBytes": size,
        "storageKey": storage_key,
        "sha256": sha256,
    }))
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

async fn create_asset(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let body = parse_asset_body(read_body_or_empty(request, payload).await?)?;
    let id = pg_types::new_v7();
    let now = now_naive();
    sqlx::query(
        "INSERT INTO assets
            (id, created_at, updated_at, name, mime, size_bytes, storage_key, sha256)
         VALUES ($1::uuid, $2, $2, $3, $4::\"AssetMime\", $5, $6, $7)",
    )
    .bind(id)
    .bind(now)
    .bind(body["name"].as_str())
    .bind(body["mime"].as_str())
    .bind(i32::try_from(body["sizeBytes"].as_i64().unwrap_or_default()).unwrap_or_default())
    .bind(body["storageKey"].as_str())
    .bind(body["sha256"].as_str())
    .execute(&state.pools.main)
    .await
    .map_err(database_error)?;
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "ASSET_REGISTERED",
        "ASSET",
        &id.to_string(),
        json!({}),
        json!({
            "name": body["name"],
            "mime": body["mime"],
            "sizeBytes": body["sizeBytes"],
            "sha256": body["sha256"],
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((201, json!({ "id": id, "name": body["name"].clone() })))
}

async fn upload_asset(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let raw = crate::http::read_payload(payload, RAW_ASSET_UPLOAD).await?;
    if raw.is_empty() {
        return Err(ApiError::new(
            400,
            "UPLOAD_REQUIRED",
            "An asset payload is required",
        ));
    }
    if u64::try_from(raw.len()).unwrap_or(u64::MAX) > RAW_ASSET_UPLOAD {
        return Err(ApiError::new(
            413,
            "UPLOAD_TOO_LARGE",
            "Brand assets must be 5 MiB or smaller",
        ));
    }
    let metadata = upload_metadata(request, true)?;
    let file_name = header_text(request, "x-upload-filename")
        .map(|value| decode_uri_component(&value))
        .unwrap_or_default();
    let claimed_mime = header_text(request, "x-upload-content-type");
    let staged = stage_upload(
        state,
        StorageNamespace::SystemBrandAssets,
        raw.as_ref(),
        if file_name.is_empty() {
            None
        } else {
            Some(&file_name)
        },
        claimed_mime.as_deref(),
        None,
        &actor.id.to_string(),
        json!({ "name": js_string(metadata.get("name")) }),
    )
    .await?;
    if staged.detected_mime != "image/png" && staged.detected_mime != "image/svg+xml" {
        discard_staged(state, staged.object_id).await;
        return Err(ApiError::new(
            415,
            "ASSET_TYPE_UNSUPPORTED",
            "Brand assets must be a PNG or SVG image",
        ));
    }
    let fallback = format!("asset-{}", &staged.object_id.to_string()[..8]);
    let name = js_string(metadata.get("name"))
        .or_else(|| Some(file_name).filter(|value| !value.is_empty()))
        .unwrap_or(fallback);
    let name: String = name.chars().take(120).collect();
    let mime = if staged.detected_mime == "image/svg+xml" {
        "IMAGE_SVG_XML"
    } else {
        "IMAGE_PNG"
    };

    let result = async {
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let asset_id = pg_types::new_v7();
        let now = now_naive();
        sqlx::query(
            "INSERT INTO assets
                (id, created_at, updated_at, name, mime, size_bytes, storage_key, storage_object_id,
                 sha256)
             VALUES ($1::uuid, $2, $2, $3, $4::\"AssetMime\", $5, $6, $7::uuid, $8)",
        )
        .bind(asset_id)
        .bind(now)
        .bind(name.as_str())
        .bind(mime)
        .bind(i32::try_from(staged.byte_size).unwrap_or_default())
        .bind(staged.storage_key.as_str())
        .bind(staged.object_id)
        .bind(staged.sha256_hex.as_str())
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        bind_object(
            &mut tx,
            staged.object_id,
            "CATALOG_ASSET",
            &asset_id.to_string(),
            &actor.id.to_string(),
            "CATALOG_ASSET_UPLOADED",
            true,
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok::<Uuid, ApiError>(asset_id)
    }
    .await;
    let asset_id = match result {
        Ok(asset_id) => asset_id,
        Err(error) => {
            discard_staged(state, staged.object_id).await;
            return Err(error);
        }
    };
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "ASSET_REGISTERED",
        "ASSET",
        &asset_id.to_string(),
        json!({}),
        json!({
            "name": name,
            "mime": mime,
            "sizeBytes": staged.byte_size,
            "sha256": staged.sha256_hex,
            "storageObjectId": staged.object_id,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((
        201,
        json!({
            "id": asset_id,
            "name": name,
            "mime": mime,
            "sizeBytes": staged.byte_size,
            "sha256": staged.sha256_hex,
        }),
    ))
}

async fn delete_asset(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<(u16, Value), ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let id = id_param(request, "ASSET_NOT_FOUND", "The asset does not exist")?;
    let row = sqlx::query(
        "SELECT id, name, mime::text AS mime, storage_object_id FROM assets WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?
    .ok_or_else(|| ApiError::new(404, "ASSET_NOT_FOUND", "The asset does not exist"))?;
    let name: String = row.try_get("name").map_err(database_error)?;
    let mime: String = row.try_get("mime").map_err(database_error)?;
    let storage_object_id: Option<Uuid> =
        row.try_get("storage_object_id").map_err(database_error)?;

    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    if let Some(object_id) = storage_object_id {
        let rail_lock: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM storage_object_locks
             WHERE object_id = $1::uuid AND holder_type = 'RAIL_LOGO' AND released_at IS NULL
             LIMIT 1",
        )
        .bind(object_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        if rail_lock.is_some() {
            return Err(ApiError::new(
                409,
                "ASSET_IN_USE",
                "The asset is still assigned to a payment rail",
            ));
        }
    }
    sqlx::query("DELETE FROM assets WHERE id = $1::uuid")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
    if let Some(object_id) = storage_object_id {
        release_object(
            &mut tx,
            object_id,
            "CATALOG_ASSET",
            &id.to_string(),
            &actor.id.to_string(),
            "CATALOG_ASSET_DELETED",
        )
        .await?;
    }
    // The delete and its audit row commit together (one transaction, one commit), so the trail
    // can never describe a delete that did not happen or miss one that did.
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "ASSET_DELETED",
        "ASSET",
        &id.to_string(),
        json!({ "name": name, "mime": mime, "storageObjectId": storage_object_id }),
        json!({}),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok((200, json!({ "id": id, "deleted": true })))
}

// ---------------------------------------------------------------------------------------------
// Formatting helpers
// ---------------------------------------------------------------------------------------------

fn money4(value: Decimal) -> String {
    pg_types::Money4(value).to_string()
}

json_handler!(create_adjustment_handler, create_adjustment);
json_handler!(reverse_adjustment_handler, reverse_adjustment);
json_handler!(process_cashout_handler, process_cashout);
json_handler!(create_dispute_handler, create_dispute);
json_handler!(submit_dispute_evidence_handler, submit_dispute_evidence);
json_handler!(upload_dispute_attachment_handler, upload_dispute_attachment);
json_handler!(delete_dispute_attachment_handler, delete_dispute_attachment);
json_handler!(create_statement_source_handler, create_statement_source);
json_handler!(patch_statement_source_handler, patch_statement_source);
json_handler!(upload_statement_handler, upload_statement);
json_handler!(stats_export_audit_handler, stats_export_audit);
json_handler!(client_export_audit_handler, client_export_audit);
json_handler!(create_asset_handler, create_asset);
json_handler!(upload_asset_handler, upload_asset);
json_handler!(delete_asset_handler, delete_asset);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_are_admin_session_writes_with_the_typescript_policies() {
        let routes = routes();
        assert_eq!(routes.len(), 15, "14 TS writes + F1 adjustment reversal");
        for route in &routes {
            assert_eq!(route.policy.channel, Channel::Admin);
            assert_eq!(route.policy.authn, Authn::Session);
            assert_eq!(route.guard, PrincipalGuard::Staff);
            assert!(!route.policy.authorities.is_empty());
            assert!(!route.policy.ts_origin.trim().is_empty());
            assert!(matches!(route.handler, Handler::Custom(_)));
        }
        let cashout = routes
            .iter()
            .find(|route| route.policy.path == "/internal/admin/cashouts/:id/process")
            .expect("cash-out route");
        assert_eq!(
            cashout.policy.authorities,
            vec!["cashout:review".to_owned()]
        );
        let upload = routes
            .iter()
            .find(|route| route.policy.path == "/internal/admin/reconciliation/upload")
            .expect("upload route");
        assert_eq!(
            upload.policy.body,
            BodyRule::Raw {
                limit: RAW_RECONCILIATION_UPLOAD
            }
        );
        let asset_upload = routes
            .iter()
            .find(|route| route.policy.path == "/internal/admin/assets/upload")
            .expect("asset upload route");
        assert_eq!(
            asset_upload.policy.body,
            BodyRule::Raw {
                limit: RAW_ASSET_UPLOAD
            }
        );
    }

    #[test]
    fn adjustment_money_validation_matches_the_zod_regex() {
        assert!(is_money_input("1"));
        assert!(is_money_input("12345678901234"));
        assert!(is_money_input("1.0000"));
        assert!(is_money_input("0.0001"));
        assert!(!is_money_input(""));
        assert!(!is_money_input("1."));
        assert!(!is_money_input("1.00000"));
        assert!(!is_money_input("123456789012345"));
        assert!(!is_money_input("-1"));
        assert!(!is_money_input("1e5"));
        assert_eq!(
            money_value("1.5"),
            Some(Decimal::from_str("1.5").expect("decimal"))
        );
        assert_eq!(money_value("1.00001"), None);
    }

    #[test]
    fn base64url_metadata_round_trips() {
        assert_eq!(decode_base64url("e30"), Some(b"{}".to_vec()));
        assert_eq!(decode_base64url("e30="), Some(b"{}".to_vec()));
        assert_eq!(decode_base64url("eyJhIjoxfQ"), Some(br#"{"a":1}"#.to_vec()));
        assert_eq!(decode_base64url("!!!"), None);
    }

    #[test]
    fn uri_component_decoding_keeps_invalid_escapes() {
        assert_eq!(decode_uri_component("statement%202.csv"), "statement 2.csv");
        assert_eq!(decode_uri_component("a%ZZb"), "a%ZZb");
        assert_eq!(decode_uri_component("plain.csv"), "plain.csv");
    }

    #[test]
    fn upload_mime_detection_follows_the_typescript_order() {
        assert_eq!(
            detect_upload_mime(b"%PDF-1.7", Some("text/csv"), Some("x.csv")),
            DetectedUploadMime::Mime("application/pdf")
        );
        assert_eq!(
            detect_upload_mime(b"\x89PNG\r\n\x1a\nrest", None, None),
            DetectedUploadMime::Mime("image/png")
        );
        assert_eq!(
            detect_upload_mime(b"a,b\n1,2\n", None, None),
            DetectedUploadMime::Mime("text/csv")
        );
        assert_eq!(
            detect_upload_mime(b"a;b\n1;2\n", Some("text/csv"), None),
            DetectedUploadMime::Mime("text/csv")
        );
        assert_eq!(
            detect_upload_mime(b"a;b\n1;2\n", None, Some("statement.CSV")),
            DetectedUploadMime::Mime("text/csv")
        );
        assert_eq!(
            detect_upload_mime(b"plain text", None, None),
            DetectedUploadMime::Mime("text/plain")
        );
        assert_eq!(
            detect_upload_mime(br#"{"records":[]}"#, None, None),
            DetectedUploadMime::Mime("application/json")
        );
        assert_eq!(
            detect_upload_mime(b"<?xml version=\"1.0\"?><Document/>", None, None),
            DetectedUploadMime::Mime("application/xml")
        );
        assert_eq!(
            detect_upload_mime(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", None, None),
            DetectedUploadMime::Mime("image/svg+xml")
        );
        assert_eq!(
            detect_upload_mime(b"MZ\x90\x00", None, None),
            DetectedUploadMime::Executable
        );
        assert_eq!(
            detect_upload_mime(&[0_u8, 1, 2, 3], None, None),
            DetectedUploadMime::Mime("application/octet-stream")
        );
    }

    #[test]
    fn svg_validation_rejects_active_content() {
        assert!(validate_svg(br#"<svg xmlns="x"><rect/></svg>"#).is_ok());
        assert!(validate_svg(br#"<svg><script>alert(1)</script></svg>"#).is_err());
        assert!(validate_svg(br#"<svg onload="alert(1)"/>"#).is_err());
        assert!(validate_svg(br#"<svg><use href="//evil"/></svg>"#).is_err());
        assert!(validate_svg(b"<html/>").is_err());
        assert!(validate_svg(br#"<svg><a href="javascript:x"/></svg>"#).is_err());
        assert!(validate_svg(br##"<svg><use href="#local"/></svg>"##).is_ok());
    }

    #[test]
    fn csv_rows_follow_the_typescript_parser() {
        let rows = parse_statement_csv("a,b\n1,2\n", ',');
        assert_eq!(rows, vec![vec!["a", "b"], vec!["1", "2"]]);
        let quoted = parse_statement_csv("a,\"b,c\"\n\"x\"\"y\",z\n", ',');
        assert_eq!(quoted, vec![vec!["a", "b,c"], vec!["x\"y", "z"]]);
        let crlf = parse_statement_csv("a;b\r\n1;2\r\n", ';');
        assert_eq!(crlf, vec![vec!["a", "b"], vec!["1", "2"]]);
        let blank = parse_statement_csv("  \n\n", ',');
        assert!(blank.is_empty());
    }

    #[test]
    fn statement_money_rounds_half_up_to_four_decimals() {
        let value = parse_statement_money("10.00005").expect("money");
        assert_eq!(value.to_string(), "10.0001");
        let negative = parse_statement_money("-2.5").expect("money");
        assert_eq!(negative.to_string(), "-2.5");
        let long = parse_statement_money("1.123456").expect("money");
        assert_eq!(long.to_string(), "1.1235");
        assert!(parse_statement_money("abc").is_none());
        assert!(parse_statement_money("1,5").is_none());
        assert!(parse_statement_money("-").is_none());
    }

    #[test]
    fn statement_date_masks_parse_and_roll_over_like_date_utc() {
        let value = parse_statement_date("2026-01-31", Some("YYYY-MM-DD")).expect("date");
        assert_eq!(value.to_string(), "2026-01-31 00:00:00");
        let with_time = parse_statement_date("2026-01-31 23:59:58", Some("YYYY-MM-DD HH:mm:ss"))
            .expect("datetime");
        assert_eq!(with_time.to_string(), "2026-01-31 23:59:58");
        let compact = parse_statement_date("20260131", Some("YYYYMMDD")).expect("compact");
        assert_eq!(compact.to_string(), "2026-01-31 00:00:00");
        // `Date.UTC` rolls a month 13 into the next year.
        let rolled = parse_statement_date("2026-13-01", Some("YYYY-MM-DD")).expect("rollover");
        assert_eq!(rolled.to_string(), "2027-01-01 00:00:00");
        assert_eq!(parse_statement_date("2026/01/31", Some("YYYY-MM-DD")), None);
        let iso = parse_statement_date("2026-01-31T10:00:00Z", None).expect("iso");
        assert_eq!(iso.to_string(), "2026-01-31 10:00:00");
        let bare = parse_statement_date("2026-01-31", None).expect("bare date");
        assert_eq!(bare.to_string(), "2026-01-31 00:00:00");
    }

    #[test]
    fn statement_rows_normalise_columns_and_types() {
        let config = StatementParserConfig {
            format: StatementFormat::Csv,
            delimiter: ',',
            header_row: true,
            columns: StatementColumnMap {
                our_reference: Some("our_reference".to_owned()),
                amount: Some("gross".to_owned()),
                fee: Some("fee".to_owned()),
                occurred_at: Some("date".to_owned()),
                ..StatementColumnMap::default()
            },
            date_format: Some("DD/MM/YYYY".to_owned()),
            currency: Some("LYD".to_owned()),
        };
        let rows = parse_statement_rows(
            &config,
            b"our_reference,gross,fee,date,type\nPA-1,10.5000,0.25,31/01/2026,PAYMENT SETTLED\n",
        )
        .expect("rows");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.our_reference.as_deref(), Some("PA-1"));
        assert_eq!(row.amount.to_string(), "10.5");
        assert_eq!(row.fee.to_string(), "0.25");
        assert_eq!(row.currency.as_deref(), Some("LYD"));
        assert_eq!(row.row_type, "SETTLEMENT");
        assert_eq!(
            row.occurred_at.map(|value| value.to_string()),
            Some("2026-01-31 00:00:00".to_owned())
        );

        let json_rows = parse_statement_rows(
            &StatementParserConfig {
                format: StatementFormat::Json,
                ..StatementParserConfig::default()
            },
            br#"{"records":[{"ourReference":"PA-2","amount":"5","fee":"0"}]}"#,
        )
        .expect("json rows");
        assert_eq!(json_rows.len(), 1);
        assert_eq!(json_rows[0].our_reference.as_deref(), Some("PA-2"));
        assert_eq!(json_rows[0].amount, Decimal::from(5));
    }

    #[test]
    fn xlsx_statements_answer_the_typescript_error() {
        let error = parse_statement_rows(
            &StatementParserConfig {
                format: StatementFormat::Xlsx,
                ..StatementParserConfig::default()
            },
            b"PK\x03\x04",
        )
        .expect_err("xlsx unavailable");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "XLSX_PARSER_UNAVAILABLE");
    }

    #[test]
    fn invalid_json_statements_answer_statement_parse_failed() {
        let error = parse_statement_rows(
            &StatementParserConfig {
                format: StatementFormat::Json,
                ..StatementParserConfig::default()
            },
            b"{not json",
        )
        .expect_err("invalid json");
        assert_eq!(error.code, "STATEMENT_PARSE_FAILED");
        let error = parse_statement_rows(
            &StatementParserConfig {
                format: StatementFormat::Json,
                ..StatementParserConfig::default()
            },
            br#"{"other":[]}"#,
        )
        .expect_err("missing list");
        assert_eq!(error.code, "STATEMENT_PARSE_FAILED");
    }

    #[test]
    fn headerless_csv_maps_cells_to_logical_keys() {
        let config = StatementParserConfig {
            header_row: false,
            columns: StatementColumnMap {
                our_reference: Some("ref".to_owned()),
                amount: Some("amt".to_owned()),
                ..StatementColumnMap::default()
            },
            ..StatementParserConfig::default()
        };
        let rows = parse_statement_rows(&config, b"PA-9,7.25\n").expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].our_reference.as_deref(), Some("PA-9"));
        assert_eq!(rows[0].amount, Decimal::from_str("7.25").expect("decimal"));
    }

    #[test]
    fn client_export_route_carries_the_broad_staff_authority_union() {
        let routes = routes();
        let route = routes
            .iter()
            .find(|route| route.policy.path == "/internal/admin/audit/client-export")
            .expect("client-export route");
        assert_eq!(route.policy.method, "POST");
        assert_eq!(route.policy.channel, Channel::Admin);
        assert_eq!(route.policy.authn, Authn::Session);
        assert_eq!(route.policy.body, BodyRule::Json { limit: JSON_LIMIT });
        assert_eq!(
            route.policy.ts_origin,
            "core-back/api/internal/admin.ts:1583"
        );
        assert_eq!(
            route.policy.authorities,
            CLIENT_EXPORT_AUTHORITIES
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect::<Vec<_>>()
        );
        // The union is wider than the audit page itself (security:read only) and includes the
        // surface-specific write authorisations the TS list adds.
        for authority in [
            "merchant:read",
            "user:read",
            "report:review",
            "report_engine:author",
            "security:write",
            "gateway:write",
            "system:storage:legal-hold",
        ] {
            assert!(
                route
                    .policy
                    .authorities
                    .iter()
                    .any(|entry| entry.as_str() == authority),
                "missing {authority}"
            );
        }
    }

    #[test]
    fn client_export_body_matches_the_strict_zod_schema() {
        let parsed = parse_client_export_body(json!({
            "surface": "USER_ACCESS_RECORD",
            "entityType": "USER",
            "entityId": "usr_1",
            "format": "XLSX",
            "recordCount": 1,
            "checklist": [" USER_SCOPE_VERIFIED ", "ACCESS_HISTORY_REVIEWED"]
        }))
        .expect("valid body");
        assert_eq!(parsed.surface, "USER_ACCESS_RECORD");
        assert_eq!(parsed.entity_type.as_deref(), Some("USER"));
        assert_eq!(parsed.entity_id.as_deref(), Some("usr_1"));
        assert_eq!(parsed.format, "XLSX");
        assert_eq!(parsed.record_count, 1);
        assert_eq!(
            parsed.checklist,
            vec!["USER_SCOPE_VERIFIED", "ACCESS_HISTORY_REVIEWED"]
        );

        // Defaults: COPY / 0 / [] exactly like `body.format ?? "COPY"` and friends.
        let minimal =
            parse_client_export_body(json!({ "surface": "SUMMARY_COPY" })).expect("minimal body");
        assert_eq!(minimal.format, "COPY");
        assert_eq!(minimal.record_count, 0);
        assert!(minimal.checklist.is_empty());

        let error = parse_client_export_body(json!({ "surface": "EVERYTHING" }))
            .expect_err("unknown surface");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        // Strict object: unknown keys are refused, not ignored.
        assert!(parse_client_export_body(json!({ "surface": "SUMMARY_COPY", "nope": 1 })).is_err());
        for invalid in [
            // `z.enum` does not trim: the surface/format must be exactly one of the values.
            json!({ "surface": " SUMMARY_COPY " }),
            json!({ "surface": "SUMMARY_COPY", "format": " PDF " }),
            json!({ "surface": "SUMMARY_COPY", "format": "PDF/" }),
            json!({ "surface": "SUMMARY_COPY", "recordCount": -1 }),
            json!({ "surface": "SUMMARY_COPY", "recordCount": 1.5 }),
            json!({ "surface": "SUMMARY_COPY", "recordCount": 10_000_001 }),
            json!({ "surface": "SUMMARY_COPY", "checklist": [" "] }),
        ] {
            assert!(
                parse_client_export_body(invalid.clone()).is_err(),
                "accepted {invalid}"
            );
        }
        let too_many: Vec<Value> = (0..11)
            .map(|index| json!(format!("ITEM_{index}")))
            .collect();
        assert!(parse_client_export_body(
            json!({ "surface": "SUMMARY_COPY", "checklist": too_many })
        )
        .is_err());
    }

    #[test]
    fn path_parameters_come_from_the_end_of_the_path() {
        use ntex::web::test;
        let request = test::TestRequest::default()
            .uri("/internal/admin/disputes/018f0b4e-7a7b-7000-8000-000000000000/attachments/018f0b4e-7a7b-7000-8000-000000000001")
            .to_http_request();
        assert_eq!(
            param_before(&request, 2).as_deref(),
            Some("018f0b4e-7a7b-7000-8000-000000000000")
        );
        assert_eq!(
            id_param(
                &request,
                "DISPUTE_ATTACHMENT_NOT_FOUND",
                "The dispute attachment does not exist"
            )
            .expect("attachment id")
            .to_string(),
            "018f0b4e-7a7b-7000-8000-000000000001"
        );
        let request = test::TestRequest::default()
            .uri("/internal/admin/cashouts/018f0b4e-7a7b-7000-8000-000000000000/process")
            .to_http_request();
        assert_eq!(
            param_before(&request, 1).as_deref(),
            Some("018f0b4e-7a7b-7000-8000-000000000000")
        );
    }

    #[test]
    fn netting_switches_follow_the_typescript_env_spellings() {
        // `booleanFromEnvironment`: true/1/yes and false/0/no, case and surrounding spaces ignored.
        for raw in ["true", "TRUE", "1", "yes", " yes "] {
            assert!(env_flag_value(Some(raw), false), "accepted {raw}");
        }
        for raw in ["false", "FALSE", "0", "no", " no "] {
            assert!(!env_flag_value(Some(raw), true), "accepted {raw}");
        }
        // An unrecognised or absent value takes the caller's default.
        assert!(env_flag_value(Some("maybe"), true));
        assert!(!env_flag_value(Some("maybe"), false));
        assert!(env_flag_value(None, true));
        assert!(!env_flag_value(None, false));
    }

    async fn pool_or_skip() -> Option<sqlx::PgPool> {
        let url = std::env::var("DATABASE_URL").ok()?;
        sqlx::PgPool::connect(&url).await.ok()
    }

    struct LockFixture {
        lock: Uuid,
        object: Uuid,
        holder_type: String,
        holder_id: String,
        released_at: Option<DateTime<Utc>>,
        released_by_actor_id: Option<String>,
        release_reason: Option<String>,
        gc_eligible_at: Option<DateTime<Utc>>,
    }

    async fn lock_fixture(pool: &sqlx::PgPool, multi: bool) -> Option<LockFixture> {
        let comparison = if multi { ">=" } else { "=" };
        let status_filter = if multi {
            ""
        } else {
            " AND o.status <> 'PURGED'"
        };
        let sql = format!(
            "SELECT l.id, l.object_id, l.holder_type, l.holder_id, l.released_at,
                    l.released_by_actor_id, l.release_reason, o.gc_eligible_at
               FROM storage_object_locks l
               JOIN storage_objects o ON o.id = l.object_id
              WHERE l.released_at IS NULL{status_filter}
                AND (SELECT count(*) FROM storage_object_locks x
                      WHERE x.object_id = l.object_id AND x.released_at IS NULL) {comparison} {n}
              LIMIT 1",
            n = if multi { 2 } else { 1 }
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()?;
        Some(LockFixture {
            lock: row.try_get("id").ok()?,
            object: row.try_get("object_id").ok()?,
            holder_type: row.try_get("holder_type").ok()?,
            holder_id: row.try_get("holder_id").ok()?,
            released_at: row.try_get("released_at").ok()?,
            released_by_actor_id: row.try_get("released_by_actor_id").ok()?,
            release_reason: row.try_get("release_reason").ok()?,
            gc_eligible_at: row.try_get("gc_eligible_at").ok()?,
        })
    }

    async fn restore(pool: &sqlx::PgPool, fixture: &LockFixture) {
        sqlx::query(
            "UPDATE storage_object_locks
                SET released_at = $2, released_by_actor_id = $3, release_reason = $4
              WHERE id = $1",
        )
        .bind(fixture.lock)
        .bind(fixture.released_at)
        .bind(fixture.released_by_actor_id.as_deref())
        .bind(fixture.release_reason.as_deref())
        .execute(pool)
        .await
        .expect("restore lock");
        sqlx::query("UPDATE storage_objects SET gc_eligible_at = $2 WHERE id = $1")
            .bind(fixture.object)
            .bind(fixture.gc_eligible_at)
            .execute(pool)
            .await
            .expect("restore gc eligible");
    }

    #[tokio::test]
    async fn release_object_counts_locks_and_stamps_gc_grace() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        // A shared object: releasing one lock leaves the count positive and must not stamp GC.
        let Some(multi) = lock_fixture(&pool, true).await else {
            return;
        };
        let mut conn = pool.acquire().await.expect("connection");
        let remaining = release_object(
            &mut conn,
            multi.object,
            &multi.holder_type,
            &multi.holder_id,
            "00000000-0000-4000-8000-000000000000",
            "TEST_RELEASE",
        )
        .await
        .expect("release shared lock");
        drop(conn);
        let after_gc: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT gc_eligible_at FROM storage_objects WHERE id = $1")
                .bind(multi.object)
                .fetch_one(&pool)
                .await
                .expect("shared gc eligible");
        restore(&pool, &multi).await;
        assert!(remaining >= 1, "a shared object keeps its remaining locks");
        assert_eq!(after_gc, multi.gc_eligible_at);

        // The last lock: remaining 0 and `gc_eligible_at = max(retain_until, now + grace)`.
        let Some(single) = lock_fixture(&pool, false).await else {
            return;
        };
        let retain_until: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT retain_until FROM storage_objects WHERE id = $1")
                .bind(single.object)
                .fetch_one(&pool)
                .await
                .expect("retain until");
        let mut conn = pool.acquire().await.expect("connection");
        let remaining = release_object(
            &mut conn,
            single.object,
            &single.holder_type,
            &single.holder_id,
            "00000000-0000-4000-8000-000000000000",
            "TEST_RELEASE",
        )
        .await
        .expect("release last lock");
        drop(conn);
        let stamped: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT gc_eligible_at FROM storage_objects WHERE id = $1")
                .bind(single.object)
                .fetch_one(&pool)
                .await
                .expect("single gc eligible");
        restore(&pool, &single).await;
        assert_eq!(remaining, 0);
        let grace_hours = std::env::var("OBJECT_STORAGE_GC_GRACE_HOURS")
            .ok()
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(GC_GRACE_HOURS_DEFAULT);
        let grace = Utc::now() + Duration::hours(grace_hours);
        let expected = match retain_until {
            Some(retain) if retain > grace => retain,
            _ => grace,
        };
        let stamped = stamped.expect("gc stamped");
        // Compare to the second (the stamp is computed inside the call, moments earlier).
        assert!(
            (stamped - expected).num_seconds().abs() <= 120,
            "gc_eligible_at {stamped} vs expected {expected}"
        );
    }

    async fn promote_state(pool: &sqlx::PgPool, object_id: Uuid) -> PromotionState {
        let row = sqlx::query(
            "SELECT namespace::text AS namespace, status::text AS status, gc_claim_token,
                    activated_at, retain_until
               FROM storage_objects WHERE id = $1",
        )
        .bind(object_id)
        .fetch_one(pool)
        .await
        .expect("promotion state");
        PromotionState {
            namespace: row.try_get("namespace").expect("namespace"),
            status: row.try_get("status").expect("status"),
            gc_claim: row.try_get("gc_claim_token").expect("claim"),
            activated_at: row.try_get("activated_at").expect("activated"),
            retain_until: row.try_get("retain_until").expect("retain"),
        }
    }

    struct ObjectFixture {
        id: Uuid,
        status: String,
        activated_at: Option<DateTime<Utc>>,
        retain_until: Option<DateTime<Utc>>,
        gc_eligible_at: Option<DateTime<Utc>>,
        updated_at: chrono::NaiveDateTime,
    }

    async fn promoted_fixture(pool: &sqlx::PgPool) -> Option<ObjectFixture> {
        let row = sqlx::query(
            "SELECT o.id, o.status::text AS status, o.activated_at, o.retain_until,
                    o.gc_eligible_at, o.updated_at
               FROM storage_objects o
              WHERE o.status NOT IN ('PURGED','QUARANTINE_REJECTED')
                AND o.gc_claim_token IS NULL
                AND o.activated_at IS NOT NULL
                AND o.retain_until IS NOT NULL
                AND EXISTS(SELECT 1 FROM storage_object_locks l
                            WHERE l.object_id = o.id AND l.released_at IS NULL)
              LIMIT 1",
        )
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()?;
        Some(ObjectFixture {
            id: row.try_get("id").ok()?,
            status: row.try_get("status").ok()?,
            activated_at: row.try_get("activated_at").ok()?,
            retain_until: row.try_get("retain_until").ok()?,
            gc_eligible_at: row.try_get("gc_eligible_at").ok()?,
            updated_at: row.try_get("updated_at").ok()?,
        })
    }

    async fn restore_object(pool: &sqlx::PgPool, fixture: &ObjectFixture) {
        sqlx::query(
            "UPDATE storage_objects
                SET status = $2::\"StorageObjectStatus\", activated_at = $3,
                    retain_until = $4, gc_eligible_at = $5, updated_at = $6
              WHERE id = $1",
        )
        .bind(fixture.id)
        .bind(fixture.status.as_str())
        .bind(fixture.activated_at)
        .bind(fixture.retain_until)
        .bind(fixture.gc_eligible_at)
        .bind(fixture.updated_at)
        .execute(pool)
        .await
        .expect("restore object");
    }

    #[tokio::test]
    async fn bind_object_promotes_from_the_locked_read() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        let row = sqlx::query(
            "SELECT id, status::text AS status, activated_at, retain_until, gc_eligible_at
               FROM storage_objects
              WHERE gc_claim_token IS NULL AND legal_hold = false
                AND status NOT IN ('PURGED','QUARANTINE_REJECTED')
                AND av_scan_status IN ('CLEAN','NOT_REQUIRED')
              ORDER BY created_at LIMIT 1",
        )
        .fetch_optional(&pool)
        .await
        .expect("object");
        let Some(row) = row else {
            return;
        };
        let id: Uuid = row.try_get("id").expect("id");
        let status: String = row.try_get("status").expect("status");
        let activated_at: Option<DateTime<Utc>> = row.try_get("activated_at").expect("activated");
        let retain_until: Option<DateTime<Utc>> = row.try_get("retain_until").expect("retain");
        let gc_eligible_at: Option<DateTime<Utc>> =
            row.try_get("gc_eligible_at").expect("gc eligible");
        let holder = format!("TEST_BIND_{}", Uuid::new_v4().simple());
        let mut conn = pool.acquire().await.expect("connection");
        bind_object(
            &mut conn,
            id,
            "TEST_BIND",
            &holder,
            "00000000-0000-4000-8000-000000000000",
            "TEST_BIND",
            true,
        )
        .await
        .expect("bind object");
        drop(conn);
        let (locked, bound_status, bound_retain): (bool, String, Option<DateTime<Utc>>) =
            sqlx::query_as(
                "SELECT EXISTS(SELECT 1 FROM storage_object_locks
                                WHERE object_id = $1 AND holder_id = $2 AND released_at IS NULL),
                        status::text, retain_until
                   FROM storage_objects WHERE id = $1",
            )
            .bind(id)
            .bind(&holder)
            .fetch_one(&pool)
            .await
            .expect("bound object");
        // Clean up before asserting so a failed assertion cannot leave the fixture behind.
        sqlx::query(
            "UPDATE storage_object_locks SET released_at = now(), release_reason = 'TEST_CLEANUP'
              WHERE object_id = $1 AND holder_id = $2",
        )
        .bind(id)
        .bind(&holder)
        .execute(&pool)
        .await
        .expect("release binding");
        let _ =
            sqlx::query("DELETE FROM storage_object_locks WHERE object_id = $1 AND holder_id = $2")
                .bind(id)
                .bind(&holder)
                .execute(&pool)
                .await;
        sqlx::query(
            "UPDATE storage_objects SET status = $2::\"StorageObjectStatus\", activated_at = $3,
                    retain_until = $4, gc_eligible_at = $5
              WHERE id = $1",
        )
        .bind(id)
        .bind(&status)
        .bind(activated_at)
        .bind(retain_until)
        .bind(gc_eligible_at)
        .execute(&pool)
        .await
        .expect("restore object");
        assert!(locked, "binding writes the domain-record lock");
        assert_eq!(bound_status, "ACTIVE", "a clean object is promoted on bind");
        assert!(
            bound_retain >= retain_until,
            "promotion never shortens the retention floor"
        );
    }

    #[tokio::test]
    async fn promote_object_counts_locks_and_keeps_the_highest_retention() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        let Some(fixture) = promoted_fixture(&pool).await else {
            return;
        };
        let expected: DateTime<Utc> = sqlx::query_scalar(
            "SELECT GREATEST(o.retain_until,
                             COALESCE(max(l.retention_floor_until), o.retain_until))
               FROM storage_objects o
               JOIN storage_object_locks l
                 ON l.object_id = o.id AND l.released_at IS NULL
              WHERE o.id = $1
              GROUP BY o.retain_until",
        )
        .bind(fixture.id)
        .fetch_one(&pool)
        .await
        .expect("expected retention");
        let state = promote_state(&pool, fixture.id).await;
        let mut conn = pool.acquire().await.expect("connection");
        promote_loaded(&mut conn, fixture.id, &state)
            .await
            .expect("promote object");
        drop(conn);
        let promoted: (String, bool, Option<DateTime<Utc>>, Option<DateTime<Utc>>) =
            sqlx::query_as(
                "SELECT status::text, activated_at IS NOT NULL, retain_until, gc_eligible_at
                   FROM storage_objects WHERE id = $1",
            )
            .bind(fixture.id)
            .fetch_one(&pool)
            .await
            .expect("promoted object");
        restore_object(&pool, &fixture).await;
        assert_eq!(promoted.0, "ACTIVE");
        assert!(promoted.1, "promotion stamps activated_at");
        assert_eq!(promoted.2, Some(expected));
        assert!(promoted.3.is_none(), "promotion clears the GC eligibility");
    }

    #[tokio::test]
    async fn promote_object_requires_an_active_holder_lock() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        let row = sqlx::query(
            "SELECT l.id, l.object_id, l.released_at, l.released_by_actor_id, l.release_reason
               FROM storage_object_locks l
               JOIN storage_objects o ON o.id = l.object_id
              WHERE l.released_at IS NULL
                AND o.status NOT IN ('PURGED','QUARANTINE_REJECTED')
                AND o.gc_claim_token IS NULL
                AND (SELECT count(*) FROM storage_object_locks x
                      WHERE x.object_id = l.object_id AND x.released_at IS NULL) = 1
              LIMIT 1",
        )
        .fetch_optional(&pool)
        .await
        .ok()
        .flatten();
        let Some(row) = row else {
            return;
        };
        let lock: Uuid = row.try_get("id").expect("lock id");
        let object: Uuid = row.try_get("object_id").expect("object id");
        let released_at: Option<DateTime<Utc>> = row.try_get("released_at").expect("released at");
        let released_by: Option<String> = row.try_get("released_by_actor_id").expect("released by");
        let reason: Option<String> = row.try_get("release_reason").expect("reason");
        sqlx::query(
            "UPDATE storage_object_locks
                SET released_at = now(), release_reason = 'TEST_PROMOTE_HOLDER'
              WHERE id = $1",
        )
        .bind(lock)
        .execute(&pool)
        .await
        .expect("release the only lock");
        let state = promote_state(&pool, object).await;
        let mut conn = pool.acquire().await.expect("connection");
        let error = promote_loaded(&mut conn, object, &state)
            .await
            .expect_err("an object without holders cannot be promoted");
        drop(conn);
        sqlx::query(
            "UPDATE storage_object_locks
                SET released_at = $2, released_by_actor_id = $3, release_reason = $4
              WHERE id = $1",
        )
        .bind(lock)
        .bind(released_at)
        .bind(released_by.as_deref())
        .bind(reason.as_deref())
        .execute(&pool)
        .await
        .expect("restore the lock");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "STORAGE_OBJECT_HOLDER_REQUIRED");
    }
}
