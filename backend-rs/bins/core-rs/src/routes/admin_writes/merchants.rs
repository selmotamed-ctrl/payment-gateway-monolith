//! Admin merchant/application/wallet lifecycle writes (P7-T03).
//!
//! Port of the maker-checker lifecycle routes of `core-back/api/internal/admin.ts` and
//! `core-back/api/internal/adminCommerce.ts`, plus the helpers they share with
//! `core-back/lib/merchantOps.ts`.
//!
//! | Method | Path | TS origin | Authority (OR) |
//! | :--- | :--- | :--- | :--- |
//! | PATCH | `/internal/admin/merchants/:id/descriptive` | `admin.ts:6434` | `merchant:write` |
//! | POST | `/internal/admin/merchants/:id/propose-edit` | `admin.ts:6491` | `merchant:write` |
//! | POST | `/internal/admin/merchants/:id/suspend` | `admin.ts:6547` | `merchant:write` |
//! | POST | `/internal/admin/merchants/:id/reinstate` | `admin.ts:6681` | `merchant:write` |
//! | POST | `/internal/admin/merchants/:id/close` | `admin.ts:6725` | `merchant:write` |
//! | POST | `/internal/admin/merchants/:id/pending-changes/:approvalId/withdraw` | `admin.ts:6816` | `merchant:write` |
//! | POST | `/internal/admin/merchants/:id/beneficial-owners` | `adminCommerce.ts:1558` | `kyb:write`, `merchant:write` |
//! | PATCH | `/internal/admin/merchants/:id/beneficial-owners/:ownerId` | `adminCommerce.ts:1601` | `kyb:write`, `merchant:write` |
//! | DELETE | `/internal/admin/merchants/:id/beneficial-owners/:ownerId` | `adminCommerce.ts:1660` | `kyb:write`, `merchant:write` |
//! | POST | `/internal/admin/merchants/:id/revalidations` | `adminCommerce.ts:1705` | `kyb:write`, `merchant:write` |
//! | PATCH | `/internal/admin/applications/:id` | `adminCommerce.ts:887` | `merchant:write` |
//! | POST | `/internal/admin/applications/:id/tokens/:tokenId/revoke` | `adminCommerce.ts:1051` | `merchant:write` |
//! | POST | `/internal/admin/payment-links/:id/state` | `adminCommerce.ts:1271` | `merchant:write` |
//! | POST | `/internal/admin/pos-terminals/:id/status` | `adminCommerce.ts:1386` | `merchant:write` |
//! | POST | `/internal/admin/wallets/:id/status` | `adminCommerce.ts:535` | `merchant:write` |
//!
//! # Governance rule (kept exactly)
//!
//! A **more restrictive** state change is immediate, needs a trimmed `reason` of at least ten
//! characters and writes its `audit_log` row in the same transaction. A **less restrictive** state
//! change, or a change of what an entity may accept (settlement wallet, rail whitelist, redirect
//! allowlist), inserts a `PENDING_REVIEW` `ApprovalRequest` for `MERCHANT`, `APPLICATION`, `WALLET`
//! or `POS_TERMINAL`; a checker executes it through `GovernanceExecution`, never this module.
//! `propose-edit`, `suspend`, `reinstate`, `close` and `withdraw` mirror the TS handlers: the first
//! four only create the approval (no audit row), `withdraw` also writes
//! `MERCHANT_CHANGE_WITHDRAWN`.
//!
//! # Deliberate implementation notes
//!
//! - Approval rows are inserted by [`insert_approval`] instead of
//!   `write_support::create_approval_on`: that helper casts the enum placeholders as the unquoted
//!   types `approval_mode`/`approval_state`, which do not exist (the PostgreSQL types are
//!   `"ApprovalMode"`/`"ApprovalState"`, DEV-035). The contract is otherwise identical; switch to
//!   the shared helper once its casts are corrected.
//! - These handlers emit **no** outbox event in TS, so `write_support::enqueue_outbox_on` is not
//!   used here.
//! - `audit_log` has no merchant column; the merchant travels inside `afterJson` (`auditTx` in
//!   `adminCommerce.ts:170`), and the `audit_outbox` copy keeps its request/client/user-agent
//!   columns NULL because the TS handlers do not pass them.
//! - `detail_change_logs.request_id` is the **incoming** `x-request-id` header (or 16 random hex
//!   characters), not the pipeline request id, and `client_ip` is the socket address (`request.ip`
//!   with `TRUST_PROXY=false`), exactly like TS.
//! - Path ids are validated before the body, like `parseOrThrow(idSchema, request.params)` runs
//!   before `parseOrThrow(bodySchema, request.body)`; a malformed approval id answers
//!   `404 APPROVAL_REQUEST_NOT_FOUND` instead of Prisma's `500` (the DEV-076 rule for caller input).

#![forbid(unsafe_code)]

use std::str::FromStr;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::routes::write_support::{checklist_from_body, write_audit_with_approval_on, AuditActor};
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// The core JSON body limit (`express.json({ limit: "1mb" })`).
const JSON_BODY_LIMIT: u64 = 1_048_576;

/// `APPROVAL_TTL_MS` (`adminCommerce.ts:72`) in hours.
const APPROVAL_TTL_HOURS: i64 = 7 * 24;

/// `env.EMERGENCY_RATIFICATION_GRACE_HOURS` default (`lib/env/index.ts:389`).
const DEFAULT_EMERGENCY_GRACE_HOURS: u64 = 48;

/// `MERCHANT_DESCRIPTIVE_FIELDS` (`lib/merchantOps.ts:14`).
const MERCHANT_DESCRIPTIVE_FIELDS: [&str; 5] = [
    "tradeName",
    "displayName",
    "logoUrl",
    "supportEmail",
    "supportPhone",
];

/// `MERCHANT_SENSITIVE_FIELDS` (`lib/merchantOps.ts:24`).
const MERCHANT_SENSITIVE_FIELDS: [&str; 11] = [
    "legalName",
    "taxId",
    "registrationNo",
    "businessCategory",
    "payoutBankDetailsJson",
    "riskTier",
    "kybStatus",
    "commissionReceivableCeiling",
    "negativeBalanceCeiling",
    "contactEmail",
    "contactPhone",
];

/// `MERCHANT_SUSPENSION_REASON_CODES` (`lib/merchantOps.ts:48`).
const MERCHANT_SUSPENSION_REASON_CODES: [&str; 6] = [
    "AML",
    "FRAUD",
    "KYB_EXPIRED",
    "COMMISSION_CEILING",
    "MERCHANT_REQUEST",
    "OTHER",
];

/// `MERCHANT_CLOSE_REASON_CODES` (`lib/merchantOps.ts:57`).
const MERCHANT_CLOSE_REASON_CODES: [&str; 4] =
    ["MERCHANT_REQUEST", "COMPLIANCE", "BUSINESS_CLOSED", "OTHER"];

/// `ownerBase.role` (`adminCommerce.ts:1490`).
const BENEFICIAL_OWNER_ROLES: [&str; 4] = ["OWNER", "DIRECTOR", "SIGNATORY", "CONTROLLER"];

/// `KYB_DOC_TYPES` (`adminCommerce.ts:1685`).
const KYB_DOC_TYPES: [&str; 9] = [
    "COMMERCIAL_REGISTRY",
    "TAX_CERTIFICATE",
    "ARTICLES_OF_ASSOCIATION",
    "OWNER_ID",
    "SIGNATORY_ID",
    "PROOF_OF_ADDRESS",
    "BANK_LETTER",
    "SECTOR_LICENSE",
    "OTHER",
];

/// The wallet checklist vocabulary (`adminCommerce.ts:551`).
const WALLET_CHECKLIST: [&str; 4] = [
    "WALLET_SCOPE_VERIFIED",
    "BALANCE_AND_CASHOUT_REVIEWED",
    "REASON_CONFIRMED",
    "AUTHORITY_CONFIRMED",
];

/// The shared access checklist of applications, tokens, links and POS terminals.
const ACCESS_CHECKLIST: [&str; 4] = [
    "ENTITY_SCOPE_VERIFIED",
    "ACCESS_IMPACT_REVIEWED",
    "REASON_CONFIRMED",
    "AUTHORITY_CONFIRMED",
];

/// `admin.ts:6530` (`suspend`).
const SUSPEND_CHECKLIST: [&str; 4] = [
    "IMPACT_REVIEWED",
    "REASON_DOCUMENTED",
    "NOTIFICATION_PLANNED",
    "WALLET_DISPUTE_CHECKED",
];

/// `admin.ts:6695` (`reinstate`).
const REINSTATE_CHECKLIST: [&str; 4] = [
    "COMPLIANCE_CLEARANCE_VERIFIED",
    "OUTSTANDING_ITEMS_RESOLVED",
    "WALLET_DISPUTE_CHECKED",
    "REASON_DOCUMENTED",
];

/// `admin.ts:6744` (`close`).
const CLOSE_CHECKLIST: [&str; 4] = [
    "BALANCE_ZERO_VERIFIED",
    "OPEN_DISPUTES_CLEARED",
    "CASHOUTS_CLEARED",
    "IRREVERSIBLE_ACKNOWLEDGED",
];

/// `admin.ts:6506` (`propose-edit`).
const PROPOSE_EDIT_CHECKLIST: [&str; 4] = [
    "PATCH_REVIEWED",
    "SOURCE_DOCUMENT_VERIFIED",
    "MAKER_REASON_DOCUMENTED",
    "CHECKER_SCOPE_CONFIRMED",
];

/// The merchant columns of a full-model read (`serializeMerchantSummary` input).
const MERCHANT_COLUMNS: &[&str] = &[
    "id",
    "version",
    "created_at",
    "updated_at",
    "legal_name",
    "trade_name",
    "display_name",
    "logo_url",
    "support_email",
    "support_phone",
    "country::text AS country",
    "status::text AS status",
    "onboarding_channel",
    "contact_email",
    "contact_phone",
    "activated_at",
    "suspended_at",
    "closed_at",
    "suspension_reason_code",
    "closed_reason_code",
    "suspension_notes",
    "closed_notes",
    "tax_id",
    "registration_no",
    "business_category",
    "risk_tier::text AS risk_tier",
    "kyb_status::text AS kyb_status",
    "next_kyb_review_at",
    "payout_bank_details_json",
    "commission_receivable_ceiling",
    "negative_balance_ceiling",
];

/// Owner columns (`ownerSelect`, `adminCommerce.ts:1499`); the national id is never selected.
const OWNER_COLUMNS: &[&str] = &[
    "id",
    "full_name_ar",
    "full_name_en",
    "role::text AS role",
    "ownership_percent",
    "nationality::text AS nationality",
    "pep_declared",
    "screening_status::text AS screening_status",
    "active",
    "valid_from",
    "valid_to",
    "date_of_birth",
];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        route(
            "PATCH",
            "/internal/admin/merchants/:id/descriptive",
            &["merchant:write"],
            "core-back/api/internal/admin.ts:6434",
            handle_descriptive,
        ),
        route(
            "POST",
            "/internal/admin/merchants/:id/propose-edit",
            &["merchant:write"],
            "core-back/api/internal/admin.ts:6491",
            handle_propose_edit,
        ),
        route(
            "POST",
            "/internal/admin/merchants/:id/suspend",
            &["merchant:write"],
            "core-back/api/internal/admin.ts:6547",
            handle_suspend,
        ),
        route(
            "POST",
            "/internal/admin/merchants/:id/reinstate",
            &["merchant:write"],
            "core-back/api/internal/admin.ts:6681",
            handle_reinstate,
        ),
        route(
            "POST",
            "/internal/admin/merchants/:id/close",
            &["merchant:write"],
            "core-back/api/internal/admin.ts:6725",
            handle_close,
        ),
        route(
            "POST",
            "/internal/admin/merchants/:id/pending-changes/:approvalId/withdraw",
            &["merchant:write"],
            "core-back/api/internal/admin.ts:6816",
            handle_withdraw,
        ),
        route(
            "POST",
            "/internal/admin/merchants/:id/beneficial-owners",
            &["kyb:write", "merchant:write"],
            "core-back/api/internal/adminCommerce.ts:1558",
            handle_owner_create,
        ),
        route(
            "PATCH",
            "/internal/admin/merchants/:id/beneficial-owners/:ownerId",
            &["kyb:write", "merchant:write"],
            "core-back/api/internal/adminCommerce.ts:1601",
            handle_owner_update,
        ),
        route(
            "DELETE",
            "/internal/admin/merchants/:id/beneficial-owners/:ownerId",
            &["kyb:write", "merchant:write"],
            "core-back/api/internal/adminCommerce.ts:1660",
            handle_owner_delete,
        ),
        route(
            "POST",
            "/internal/admin/merchants/:id/revalidations",
            &["kyb:write", "merchant:write"],
            "core-back/api/internal/adminCommerce.ts:1705",
            handle_revalidation_create,
        ),
        route(
            "PATCH",
            "/internal/admin/applications/:id",
            &["merchant:write"],
            "core-back/api/internal/adminCommerce.ts:887",
            handle_application_patch,
        ),
        route(
            "POST",
            "/internal/admin/applications/:id/tokens/:tokenId/revoke",
            &["merchant:write"],
            "core-back/api/internal/adminCommerce.ts:1051",
            handle_token_revoke,
        ),
        route(
            "POST",
            "/internal/admin/payment-links/:id/state",
            &["merchant:write"],
            "core-back/api/internal/adminCommerce.ts:1271",
            handle_payment_link_state,
        ),
        route(
            "POST",
            "/internal/admin/pos-terminals/:id/status",
            &["merchant:write"],
            "core-back/api/internal/adminCommerce.ts:1386",
            handle_pos_status,
        ),
        route(
            "POST",
            "/internal/admin/wallets/:id/status",
            &["merchant:write"],
            "core-back/api/internal/adminCommerce.ts:535",
            handle_wallet_status,
        ),
    ]
}

fn route(
    method: &str,
    path: &str,
    authorities: &[&str],
    ts_origin: &str,
    handler: crate::routes::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::Json {
                limit: JSON_BODY_LIMIT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

/// What a handler returns: the status plus the JSON body.
type Outcome = Result<(StatusCode, Value), ApiError>;

macro_rules! write_handler {
    ($name:ident, $inner:path) => {
        fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal, payload).await {
                    Ok((status, value)) => crate::routes::common::json_response(status, &value),
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

// ---------------------------------------------------------------- request bodies

/// Read `request.body` the way the Express parsers leave it: `None` means no parser matched the
/// content type (TS `undefined`); an empty JSON body parses to `{}`.
async fn read_body(request: &HttpRequest, payload: Payload) -> Result<Option<Value>, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(None);
    };
    if crate::http::is_json_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, JSON_BODY_LIMIT).await?;
        if bytes.is_empty() {
            return Ok(Some(Value::Object(Map::new())));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(&b'{') | Some(&b'[')) {
            return Err(ApiError::malformed_json());
        }
        return crate::http::parse_json_body(bytes.as_ref()).map(Some);
    }
    if crate::http::is_urlencoded_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, JSON_BODY_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return Ok(Some(Value::Object(map)));
    }
    Ok(None)
}

/// The `:id`/`:ownerId`/`:tokenId`/`:approvalId` path segment of a mounted path.
fn segment(request: &HttpRequest, index: usize) -> String {
    request
        .path()
        .split('/')
        .nth(index)
        .unwrap_or_default()
        .to_owned()
}

// ---------------------------------------------------------------- zod-shaped validation

fn issue(path: &[&str], code: &str, message: &str) -> Value {
    json!({
        "path": path
            .iter()
            .map(|segment| Value::String((*segment).to_owned()))
            .collect::<Vec<_>>(),
        "code": code,
        "message": message,
    })
}

fn invalid_data(issues: Vec<Value>) -> ApiError {
    ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(Value::Array(issues))
}

/// The zod-shaped `400 INVALID_BODY` for a malformed UUID path segment.
fn uuid_param(raw: &str, field: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| {
        invalid_data(vec![json!({
            "path": [field],
            "code": "invalid_string",
            "message": "must be a UUID",
        })])
    })
}

/// `String.prototype.length` (UTF-16 code units), the unit zod's `min`/`max` count.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// A parsed, strictly-validated request body (zod `object(...).strict()` semantics).
#[derive(Debug, Default)]
struct Body {
    map: Map<String, Value>,
    issues: Vec<Value>,
}

impl Body {
    /// `parseOrThrow(z.object(allowed).strict(), request.body)`.
    fn parse(body: Option<Value>, allowed: &[&str]) -> Self {
        let mut parsed = Self::default();
        match body {
            Some(Value::Object(map)) => {
                let unknown: Vec<String> = map
                    .keys()
                    .filter(|key| !allowed.contains(&key.as_str()))
                    .cloned()
                    .collect();
                if !unknown.is_empty() {
                    let mut entry =
                        issue(&[], "unrecognized_keys", "Unrecognized key(s) in object");
                    entry["keys"] = Value::Array(unknown.into_iter().map(Value::String).collect());
                    parsed.issues.push(entry);
                }
                parsed.map = map;
            }
            _ => parsed
                .issues
                .push(issue(&[], "invalid_type", "Invalid input: expected object")),
        }
        parsed
    }

    fn has(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    fn missing(&mut self, key: &str) {
        self.issues.push(issue(
            &[key],
            "invalid_type",
            "Invalid input: expected string",
        ));
    }

    /// The raw value of `key`, cloned so a getter never holds a borrow of `self` while it records
    /// an issue (a borrow of `self.map` cannot coexist with a `self.issues` mutation).
    fn raw_owned(&self, key: &str) -> Option<Value> {
        self.map.get(key).cloned()
    }

    /// `z.string().min(min).max(max)` with an optional `.trim()` transform.
    fn text(
        &mut self,
        key: &str,
        min: Option<usize>,
        max: Option<usize>,
        trim: bool,
    ) -> Option<String> {
        let raw = self.raw_owned(key)?;
        let Some(value) = raw.as_str() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected string, received another type",
            ));
            return None;
        };
        let value = if trim {
            value.trim().to_owned()
        } else {
            value.to_owned()
        };
        let length = js_len(&value);
        if min.is_some_and(|min| length < min) {
            self.issues
                .push(issue(&[key], "too_small", "Input is too small"));
            return None;
        }
        if max.is_some_and(|max| length > max) {
            self.issues
                .push(issue(&[key], "too_big", "Input is too big"));
            return None;
        }
        Some(value)
    }

    /// `z.string().regex(...)` used by the owner identity fields.
    fn regex_text(
        &mut self,
        key: &str,
        pattern: fn(&str) -> bool,
        message: &str,
    ) -> Option<String> {
        let raw = self.raw_owned(key)?;
        let Some(value) = raw.as_str() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected string, received another type",
            ));
            return None;
        };
        if !pattern(value) {
            self.issues.push(issue(&[key], "invalid_string", message));
            return None;
        }
        Some(value.to_owned())
    }

    fn boolean(&mut self, key: &str) -> Option<bool> {
        let raw = self.raw_owned(key)?;
        let Some(value) = raw.as_bool() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected boolean, received another type",
            ));
            return None;
        };
        Some(value)
    }

    /// `z.number().int().min(min).max(max)`.
    fn integer(&mut self, key: &str, min: Option<i64>, max: Option<i64>) -> Option<i64> {
        let raw = self.raw_owned(key)?;
        let Some(value) = raw.as_i64() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected int, received another type",
            ));
            return None;
        };
        if min.is_some_and(|min| value < min) {
            self.issues
                .push(issue(&[key], "too_small", "Input is too small"));
            return None;
        }
        if max.is_some_and(|max| value > max) {
            self.issues
                .push(issue(&[key], "too_big", "Input is too big"));
            return None;
        }
        Some(value)
    }

    /// `z.enum([...])`.
    fn enum_value(&mut self, key: &str, allowed: &[&str]) -> Option<String> {
        let raw = self.raw_owned(key)?;
        let Some(value) = raw.as_str() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected string, received another type",
            ));
            return None;
        };
        if !allowed.contains(&value) {
            let mut entry = issue(&[key], "invalid_value", "Invalid option");
            entry["expected"] = Value::Array(
                allowed
                    .iter()
                    .map(|value| Value::String((*value).to_owned()))
                    .collect(),
            );
            self.issues.push(entry);
            return None;
        }
        Some(value.to_owned())
    }

    /// `z.array(z.string().trim().min(1).max(item_max)).max(max_items)`.
    fn text_array(&mut self, key: &str, item_max: usize, max_items: usize) -> Option<Vec<String>> {
        let raw = self.raw_owned(key)?;
        let Some(items) = raw.as_array() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected array, received another type",
            ));
            return None;
        };
        if items.len() > max_items {
            self.issues
                .push(issue(&[key], "too_big", "Input is too big"));
            return None;
        }
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            let Some(text) = item.as_str() else {
                self.issues.push(issue(
                    &[key],
                    "invalid_type",
                    "Invalid input: expected string, received another type",
                ));
                return None;
            };
            let text = text.trim();
            if text.is_empty() || js_len(text) > item_max {
                self.issues
                    .push(issue(&[key], "too_small", "Input is too small"));
                return None;
            }
            values.push(text.to_owned());
        }
        Some(values)
    }

    /// `z.array(z.string().trim().min(1).max(item_max)).max(max_items).nullable()`.
    fn nullable_text_array(
        &mut self,
        key: &str,
        item_max: usize,
        max_items: usize,
    ) -> Option<Option<Vec<String>>> {
        if self.raw_owned(key)?.is_null() {
            return Some(None);
        }
        self.text_array(key, item_max, max_items).map(Some)
    }

    /// `z.array(z.string().max(item_max)).max(max_items)` (no transform).
    fn string_array(
        &mut self,
        key: &str,
        item_max: usize,
        max_items: usize,
    ) -> Option<Vec<String>> {
        let raw = self.raw_owned(key)?;
        let Some(items) = raw.as_array() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected array, received another type",
            ));
            return None;
        };
        if items.len() > max_items {
            self.issues
                .push(issue(&[key], "too_big", "Input is too big"));
            return None;
        }
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            let Some(text) = item.as_str() else {
                self.issues.push(issue(
                    &[key],
                    "invalid_type",
                    "Invalid input: expected string, received another type",
                ));
                return None;
            };
            if js_len(text) > item_max {
                self.issues
                    .push(issue(&[key], "too_big", "Input is too big"));
                return None;
            }
            values.push(text.to_owned());
        }
        Some(values)
    }

    /// `z.array(z.enum([...])).max(max_items)`.
    fn enum_array(&mut self, key: &str, allowed: &[&str], max_items: usize) -> Option<Vec<String>> {
        let values = self.string_array(key, 4096, max_items)?;
        if values
            .iter()
            .any(|value| !allowed.contains(&value.as_str()))
        {
            let mut entry = issue(&[key], "invalid_value", "Invalid option");
            entry["expected"] = Value::Array(
                allowed
                    .iter()
                    .map(|value| Value::String((*value).to_owned()))
                    .collect(),
            );
            self.issues.push(entry);
            return None;
        }
        Some(values)
    }

    /// `z.array(z.record(z.string().max(64), z.unknown())).min(1).max(max_items)`.
    fn patch_array(&mut self, key: &str, max_items: usize) -> Option<Value> {
        let raw = self.raw_owned(key)?;
        let Some(items) = raw.as_array() else {
            self.issues.push(issue(
                &[key],
                "invalid_type",
                "Invalid input: expected array, received another type",
            ));
            return None;
        };
        if items.is_empty() {
            self.issues
                .push(issue(&[key], "too_small", "Input is too small"));
            return None;
        }
        if items.len() > max_items {
            self.issues
                .push(issue(&[key], "too_big", "Input is too big"));
            return None;
        }
        for item in items {
            let Some(entry) = item.as_object() else {
                self.issues.push(issue(
                    &[key],
                    "invalid_type",
                    "Invalid input: expected record, received another type",
                ));
                return None;
            };
            if entry.keys().any(|entry_key| js_len(entry_key) > 64) {
                self.issues
                    .push(issue(&[key], "too_big", "Input is too big"));
                return None;
            }
        }
        Some(raw)
    }

    fn finish(self) -> Result<Map<String, Value>, ApiError> {
        if self.issues.is_empty() {
            Ok(self.map)
        } else {
            Err(invalid_data(self.issues))
        }
    }
}

fn is_owner_date(value: &str) -> bool {
    value.len() == 10 && NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

fn is_owner_percent(value: &str) -> bool {
    let Some(dot) = value.find('.') else {
        return !value.is_empty()
            && value.len() <= 3
            && value.bytes().all(|byte| byte.is_ascii_digit());
    };
    let (whole, fraction) = value.split_at(dot);
    let fraction = &fraction[1..];
    !whole.is_empty()
        && whole.len() <= 3
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && (1..=2).contains(&fraction.len())
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_email(value: &str) -> bool {
    let Some(at) = value.rfind('@') else {
        return false;
    };
    let (local, domain) = value.split_at(at);
    let domain = &domain[1..];
    if local.is_empty() || local.starts_with('.') || local.ends_with('.') || value.contains("..") {
        return false;
    }
    if !local.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'+' | b'-' | b'.')
    }) {
        return false;
    }
    if local
        .chars()
        .last()
        .is_some_and(|last| !(last.is_ascii_alphanumeric() || matches!(last, '_' | '+' | '-')))
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let Some(tld) = labels.last() else {
        return false;
    };
    if tld.len() < 2 || !tld.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

fn is_url(value: &str) -> bool {
    url::Url::parse(value).is_ok()
}

/// The parsed `ownerBase` body (`adminCommerce.ts:1478`).
#[derive(Debug, Default)]
struct OwnerInput {
    full_name: Option<String>,
    full_name_en: Option<String>,
    identity_number: Option<String>,
    nationality: Option<String>,
    date_of_birth: Option<String>,
    ownership_percent: Option<String>,
    role: Option<String>,
    pep_declared: Option<bool>,
}

/// Validate `ownerBase` (`partial = false` for the create schema).
///
/// `identityType` and `position` are validated and then discarded, exactly like the TS handlers
/// (neither column is written).
fn owner_fields(body: &mut Body, partial: bool) -> OwnerInput {
    let input = OwnerInput {
        full_name: body.text("fullName", Some(2), Some(160), false),
        full_name_en: body.text("fullNameEn", Some(2), Some(160), false),
        identity_number: body.text("identityNumber", Some(4), Some(32), false),
        nationality: body.text("nationality", Some(2), Some(2), false),
        date_of_birth: body.regex_text(
            "dateOfBirth",
            is_owner_date,
            "Invalid string: must match YYYY-MM-DD",
        ),
        ownership_percent: body.regex_text(
            "ownershipPercent",
            is_owner_percent,
            "Invalid string: must be a percentage with at most two decimals",
        ),
        role: body.enum_value("role", &BENEFICIAL_OWNER_ROLES),
        pep_declared: body.boolean("pepDeclared"),
    };
    let _ = body.enum_value("identityType", &["NATIONAL_ID", "PASSPORT"]);
    let _ = body.text("position", Some(2), Some(80), false);
    if !partial {
        // The create schema requires these three; the update schema is `.partial()`.
        for key in ["fullName", "identityType", "identityNumber"] {
            if !body.has(key) {
                body.missing(key);
            }
        }
    }
    input
}

// ---------------------------------------------------------------- merchant helpers

/// `merchantVersion` (`lib/merchantOps.ts:149`): an integer above zero, else 1.
#[must_use]
pub fn merchant_version(version: Option<i32>) -> i32 {
    match version {
        Some(value) if value > 0 => value,
        _ => 1,
    }
}

/// `assertMerchantVersion` (`lib/merchantOps.ts:154`).
pub fn assert_merchant_version(current: i32, base_version: Option<i64>) -> Result<(), ApiError> {
    let Some(expected) = base_version else {
        return Ok(());
    };
    if expected < 1 {
        return Err(ApiError::new(
            400,
            "MERCHANT_BASE_VERSION_INVALID",
            "The base version is invalid",
        ));
    }
    if expected != i64::from(merchant_version(Some(current))) {
        return Err(ApiError::new(
            409,
            "MERCHANT_VERSION_CONFLICT",
            "The merchant changed after this form was opened",
        )
        .with_details(json!({ "expected": expected, "current": current })));
    }
    Ok(())
}

/// `assertMerchantSuspendable` (`lib/merchantOps.ts:171`).
pub fn assert_merchant_suspendable(status: &str) -> Result<(), ApiError> {
    if status != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "MERCHANT_NOT_SUSPENDABLE",
            "Only an active merchant can be suspended",
        ));
    }
    Ok(())
}

/// `assertMerchantReinstatable` (`lib/merchantOps.ts:177`).
pub fn assert_merchant_reinstatable(status: &str) -> Result<(), ApiError> {
    if status != "SUSPENDED" {
        return Err(ApiError::new(
            409,
            "MERCHANT_NOT_REINSTATABLE",
            "Only a suspended merchant can be reinstated",
        ));
    }
    Ok(())
}

/// `assertMerchantClosable` (`lib/merchantOps.ts:183`).
pub fn assert_merchant_closable(status: &str) -> Result<(), ApiError> {
    if !matches!(status, "ACTIVE" | "SUSPENDED") {
        return Err(ApiError::new(
            409,
            "MERCHANT_NOT_CLOSABLE",
            "Only an active or suspended merchant can be closed",
        ));
    }
    Ok(())
}

/// One JSON-Patch operation of `merchantPatchOperations`.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchOperation {
    pub op: String,
    pub path: String,
    pub value: Option<Value>,
    /// Kept from `merchantPatchOperations` for `move`/`copy` patches; the handlers read only
    /// `op`/`path`/`value`, exactly like the TS admin route.
    #[allow(dead_code)]
    pub from: Option<String>,
}

/// `topLevelMerchantField` (`lib/merchantOps.ts:79`): the first path segment, unescaped.
#[must_use]
pub fn top_level_merchant_field(path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?;
    let segment = rest.split('/').next().unwrap_or_default();
    if segment.is_empty() {
        return None;
    }
    Some(segment.replace("~1", "/").replace("~0", "~"))
}

/// `merchantPatchOperations` (`lib/merchantOps.ts:86`): `op` and `path` are mandatory strings.
pub fn merchant_patch_operations(payload: Option<&Value>) -> Result<Vec<PatchOperation>, ApiError> {
    let source = match payload {
        Some(Value::Array(items)) => items,
        Some(Value::Object(map)) => match map.get("patch") {
            Some(Value::Array(items)) => items,
            _ => {
                return Err(ApiError::new(
                    400,
                    "MERCHANT_PATCH_INVALID",
                    "The merchant patch must be an array",
                ))
            }
        },
        _ => {
            return Err(ApiError::new(
                400,
                "MERCHANT_PATCH_INVALID",
                "The merchant patch must be an array",
            ))
        }
    };
    let mut operations = Vec::with_capacity(source.len());
    for entry in source {
        let Value::Object(operation) = entry else {
            return Err(ApiError::new(
                400,
                "MERCHANT_PATCH_INVALID",
                "Every merchant patch operation needs op and path",
            ));
        };
        let (Some(op), Some(path)) = (
            operation.get("op").and_then(Value::as_str),
            operation.get("path").and_then(Value::as_str),
        ) else {
            return Err(ApiError::new(
                400,
                "MERCHANT_PATCH_INVALID",
                "Every merchant patch operation needs op and path",
            ));
        };
        operations.push(PatchOperation {
            op: op.to_owned(),
            path: path.to_owned(),
            value: operation.get("value").cloned(),
            from: operation.get("from").map(js_string_of),
        });
    }
    Ok(operations)
}

/// `String(value)` for JS values of a patch operation.
fn js_string_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

/// `assertMerchantPatchFields` (`lib/merchantOps.ts:107`).
pub fn assert_merchant_patch_fields(
    operations: &[PatchOperation],
    allowed: &[&str],
) -> Result<(), ApiError> {
    let mut invalid: Vec<String> = Vec::new();
    for operation in operations {
        if let Some(field) = top_level_merchant_field(&operation.path) {
            if !allowed.contains(&field.as_str()) && !invalid.contains(&field) {
                invalid.push(field);
            }
        }
    }
    if !invalid.is_empty() {
        return Err(ApiError::new(
            400,
            "MERCHANT_PATCH_FIELD_FORBIDDEN",
            "The patch contains a field that cannot be edited here",
        )
        .with_details(json!({ "fields": invalid })));
    }
    let nested: Vec<String> = operations
        .iter()
        .filter(|operation| operation.path.split('/').count() > 2)
        .map(|operation| operation.path.clone())
        .collect();
    if !nested.is_empty() {
        return Err(ApiError::new(
            400,
            "MERCHANT_PATCH_NESTED_PATH",
            "Merchant fields are edited at the top level only",
        )
        .with_details(json!({ "paths": nested })));
    }
    Ok(())
}

/// `stringifyChangeValue` for a text column: the string itself, `"null"` for a null column.
#[must_use]
pub fn stringify_text(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_owned(), str::to_owned)
}

/// `stringifyChangeValue` for a `Date`: `JSON.stringify(date)` is the quoted ISO string.
#[must_use]
pub fn stringify_date(value: Option<NaiveDateTime>) -> String {
    match value {
        Some(value) => format!(
            "\"{}\"",
            crate::routes::admin_commerce::common::iso_naive(value)
        ),
        None => "null".to_owned(),
    }
}

/// decimal.js `toFixed(2)` (HALF_UP), `-0` normalised.
#[must_use]
pub fn money2(value: Decimal) -> String {
    let rounded = value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    let rounded = if rounded.is_zero() {
        Decimal::ZERO
    } else {
        rounded
    };
    format!("{rounded:.2}")
}

fn normalize_identity(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .collect::<String>()
        .to_uppercase()
}

/// `nationalIdHash` (`lib/joinRequestOnboarding.ts:32`).
#[must_use]
pub fn national_id_hash(value: &str) -> String {
    pg_crypto::sha256_hex(format!("kyb-national-id:{}", normalize_identity(value)).as_bytes())
}

/// `HOSTNAME` (`adminCommerce.ts:871`): a bare DNS hostname or `localhost`.
fn is_hostname(value: &str) -> bool {
    if value == "localhost" {
        return true;
    }
    let length = js_len(value);
    if length == 0 || length > 253 {
        return false;
    }
    let labels: Vec<&str> = value.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let last_index = labels.len() - 1;
    for (index, label) in labels.iter().enumerate() {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if !label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return false;
        }
        let bytes = label.as_bytes();
        if bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-') {
            return false;
        }
        if index == last_index
            && (!(2..=63).contains(&label.len())
                || !label.bytes().all(|byte| byte.is_ascii_lowercase()))
        {
            return false;
        }
    }
    true
}

fn redirect_domain_error(raw: &str) -> ApiError {
    ApiError::new(
        400,
        "REDIRECT_DOMAIN_INVALID",
        "A redirect domain must be a hostname or an https origin",
    )
    .with_details(json!({ "value": raw }))
}

/// `normalizeRedirectDomain` (`adminCommerce.ts:873`).
pub fn normalize_redirect_domain(raw: &str) -> Result<String, ApiError> {
    let value = raw.trim().to_lowercase();
    if is_hostname(&value) {
        return Ok(value);
    }
    let Ok(parsed) = url::Url::parse(&value) else {
        return Err(redirect_domain_error(raw));
    };
    let path_ok = parsed.path() == "/" || parsed.path().is_empty();
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed
            .password()
            .is_some_and(|password| !password.is_empty())
        || !path_ok
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(redirect_domain_error(raw));
    }
    Ok(parsed.origin().ascii_serialization())
}

// ---------------------------------------------------------------- audit plumbing

/// `actorFromRequest` (`api/middleware/makerCheckerGuard.ts:12`).
///
/// The outbox request/client/user-agent columns are deliberately NULL: the `auditTx`/`writeAudit`
/// calls of these handlers pass only the actor id and the role.
fn actor_from_request(
    principal: Option<&Principal>,
    _request: &HttpRequest,
) -> Result<AuditActor, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let raw = principal.user_id.as_deref().ok_or_else(|| {
        ApiError::new(
            403,
            "APPROVAL_PRINCIPAL_REQUIRED",
            "A human user principal is required for maker-checker operations",
        )
    })?;
    let id = Uuid::parse_str(raw).map_err(|_| ApiError::server_error())?;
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
        merchant_id: None,
        request_id: None,
        client_ip: None,
        user_agent: None,
    })
}

/// `auditTx` (`adminCommerce.ts:170`): the merchant travels inside `afterJson`.
fn audit_after(mut after: Value, merchant_id: Option<&str>) -> Value {
    if let (Value::Object(map), Some(merchant_id)) = (&mut after, merchant_id) {
        map.insert(
            "merchantId".to_owned(),
            Value::String(merchant_id.to_owned()),
        );
    }
    after
}

/// One `writeAudit(tx, …)` call with the `auditTx` merchant merge.
#[allow(clippy::too_many_arguments)]
async fn audit_tx(
    connection: &mut PgConnection,
    state: &AppState,
    actor: &AuditActor,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    merchant_id: Option<&str>,
    before: Value,
    after: Value,
    approval_request_id: Option<Uuid>,
) -> Result<(), ApiError> {
    write_audit_with_approval_on(
        connection,
        actor,
        state.pools.audit.is_some(),
        action,
        entity_type,
        entity_id,
        before,
        audit_after(after, merchant_id),
        approval_request_id,
    )
    .await?;
    Ok(())
}

/// `request.headers["x-request-id"]?.toString() ?? randomBytes(8).toString("hex")`.
fn detail_request_id(request: &HttpRequest) -> String {
    if let Some(value) = crate::http::incoming_request_id(request) {
        return value;
    }
    pg_types::new_v7()
        .to_string()
        .replace('-', "")
        .chars()
        .take(16)
        .collect()
}

#[allow(clippy::too_many_arguments)]
async fn insert_detail_change(
    connection: &mut PgConnection,
    actor_id: Uuid,
    merchant_id: &str,
    entity_id: &str,
    field_name: &str,
    old_value: String,
    new_value: String,
    approval_request_id: Option<Uuid>,
    request_id: &str,
    client_ip: Option<&str>,
) -> Result<(), ApiError> {
    let id = pg_types::new_v7();
    let now = now_ms().naive_utc();
    sqlx::query(
        "INSERT INTO detail_change_logs (id, created_at, updated_at, actor_id, merchant_id, \
                                          entity_type, entity_id, field_name, old_value, new_value, \
                                          approval_request_id, source, request_id, client_ip) \
         VALUES ($1::uuid, $2, $2, $3::uuid, $4::uuid, 'MERCHANT', $5, $6, $7, $8, $9::uuid, \
                 'ADMIN', $10, $11)",
    )
    .bind(id)
    .bind(now)
    .bind(actor_id)
    .bind(merchant_id)
    .bind(entity_id)
    .bind(field_name)
    .bind(old_value)
    .bind(new_value)
    .bind(approval_request_id)
    .bind(request_id)
    .bind(client_ip)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(())
}

/// The `ApprovalRequest.create` of these handlers.
///
/// Same contract as `write_support::create_approval_on`; see the module note about its enum casts.
#[allow(clippy::too_many_arguments)]
async fn insert_approval(
    connection: &mut PgConnection,
    maker_user_id: Uuid,
    subject_type: &str,
    subject_id: &str,
    payload: Value,
    maker_reason: Option<&str>,
    mode: &str,
    base_version: Option<i32>,
    expires_at: Option<NaiveDateTime>,
    ratify_due_at: Option<NaiveDateTime>,
) -> Result<Uuid, ApiError> {
    if let Some(existing) = crate::routes::write_support::pending_approval_on(
        &mut *connection,
        subject_type,
        subject_id,
    )
    .await?
    {
        return Err(ApiError::new(
            409,
            "APPROVAL_ALREADY_PENDING",
            "This record already has a pending approval request",
        )
        .with_details(json!({ "approvalRequestId": existing })));
    }
    let id = pg_types::new_v7();
    let now = now_ms().naive_utc();
    let insert = sqlx::query(
        "INSERT INTO approval_requests (id, created_at, updated_at, subject_type, subject_id, \
                                         payload_diff_json, maker_reason, mode, base_version, \
                                         expires_at, maker_user_id, state, ratify_due_at) \
         VALUES ($1::uuid, $2, $2, $3, $4, $5::jsonb, $6, $7::\"ApprovalMode\", $8, $9, \
                 $10::uuid, 'PENDING_REVIEW', $11)",
    )
    .bind(id)
    .bind(now)
    .bind(subject_type)
    .bind(subject_id)
    .bind(payload)
    .bind(maker_reason)
    .bind(mode)
    .bind(base_version)
    .bind(expires_at)
    .bind(maker_user_id)
    .bind(ratify_due_at)
    .execute(&mut *connection)
    .await;
    match insert {
        Ok(_) => Ok(id),
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {
            Err(ApiError::new(
                409,
                "APPROVAL_ALREADY_PENDING",
                "This record already has a pending approval request",
            ))
        }
        Err(error) => Err(crate::routes::common::database_error(error)),
    }
}

async fn has_pending_approval(
    pool: &PgPool,
    subject_type: &str,
    subject_id: &str,
) -> Result<Option<String>, ApiError> {
    let variants = crate::routes::admin_commerce::common::subject_variants(subject_type);
    let row = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM approval_requests \
         WHERE subject_type = ANY($1::text[]) AND subject_id = $2 \
           AND state::text IN ('DRAFT', 'PENDING_REVIEW') \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(&variants)
    .bind(subject_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(row.map(|id| id.to_string()))
}

/// `proposeChange` (`adminCommerce.ts:140`): the approval plus its `_REQUESTED` audit row.
#[allow(clippy::too_many_arguments)]
async fn propose_change(
    state: &AppState,
    actor: &AuditActor,
    subject_type: &str,
    subject_id: &str,
    merchant_id: &str,
    action: &str,
    reason: &str,
    payload: Value,
) -> Result<(Uuid, String), ApiError> {
    let original = match payload {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    let mut with_action = original.clone();
    with_action.insert("action".to_owned(), Value::String(action.to_owned()));
    with_action.insert("reason".to_owned(), Value::String(reason.to_owned()));

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let expires = now_ms().naive_utc() + Duration::hours(APPROVAL_TTL_HOURS);
    let approval_id = insert_approval(
        &mut tx,
        actor.id,
        subject_type,
        subject_id,
        Value::Object(with_action),
        Some(reason),
        "STANDARD",
        None,
        Some(expires),
        None,
    )
    .await?;
    let mut after = original;
    after.insert("reason".to_owned(), Value::String(reason.to_owned()));
    audit_tx(
        &mut tx,
        state,
        actor,
        &format!("{action}_REQUESTED"),
        subject_type,
        subject_id,
        Some(merchant_id),
        json!({}),
        Value::Object(after),
        Some(approval_id),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((approval_id, "PENDING_REVIEW".to_owned()))
}

/// The `202 {approvalRequestId, state}` body.
fn approval_accepted(approval_id: Uuid, state: &str) -> (StatusCode, Value) {
    (
        StatusCode::ACCEPTED,
        json!({ "approvalRequestId": approval_id, "state": state }),
    )
}

// ---------------------------------------------------------------- merchant rows

/// The merchant columns of `MERCHANT_COLUMNS` (a full model read in TS).
struct MerchantRecord {
    id: String,
    version: i32,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
    legal_name: String,
    trade_name: String,
    display_name: Option<String>,
    logo_url: Option<String>,
    support_email: Option<String>,
    support_phone: Option<String>,
    country: String,
    status: String,
    onboarding_channel: String,
    contact_email: Option<String>,
    contact_phone: Option<String>,
    activated_at: Option<NaiveDateTime>,
    suspended_at: Option<NaiveDateTime>,
    closed_at: Option<NaiveDateTime>,
    suspension_reason_code: Option<String>,
    closed_reason_code: Option<String>,
    suspension_notes: Option<String>,
    closed_notes: Option<String>,
    tax_id: Option<String>,
    registration_no: Option<String>,
    business_category: Option<String>,
    risk_tier: String,
    kyb_status: String,
    next_kyb_review_at: Option<NaiveDateTime>,
    payout_bank_details_json: Option<Value>,
    commission_receivable_ceiling: Option<Decimal>,
    negative_balance_ceiling: Decimal,
}

impl MerchantRecord {
    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, ApiError> {
        use crate::routes::admin_commerce::common as commerce;
        Ok(Self {
            id: commerce::uuid_text(row, "id")?,
            version: commerce::i32_of(row, "version")?,
            created_at: commerce::naive(row, "created_at")?,
            updated_at: commerce::naive(row, "updated_at")?,
            legal_name: commerce::text(row, "legal_name")?,
            trade_name: commerce::text(row, "trade_name")?,
            display_name: commerce::opt_text(row, "display_name")?,
            logo_url: commerce::opt_text(row, "logo_url")?,
            support_email: commerce::opt_text(row, "support_email")?,
            support_phone: commerce::opt_text(row, "support_phone")?,
            country: commerce::text(row, "country")?,
            status: commerce::text(row, "status")?,
            onboarding_channel: commerce::text(row, "onboarding_channel")?,
            contact_email: commerce::opt_text(row, "contact_email")?,
            contact_phone: commerce::opt_text(row, "contact_phone")?,
            activated_at: commerce::opt_naive(row, "activated_at")?,
            suspended_at: commerce::opt_naive(row, "suspended_at")?,
            closed_at: commerce::opt_naive(row, "closed_at")?,
            suspension_reason_code: commerce::opt_text(row, "suspension_reason_code")?,
            closed_reason_code: commerce::opt_text(row, "closed_reason_code")?,
            suspension_notes: commerce::opt_text(row, "suspension_notes")?,
            closed_notes: commerce::opt_text(row, "closed_notes")?,
            tax_id: commerce::opt_text(row, "tax_id")?,
            registration_no: commerce::opt_text(row, "registration_no")?,
            business_category: commerce::opt_text(row, "business_category")?,
            risk_tier: commerce::text(row, "risk_tier")?,
            kyb_status: commerce::text(row, "kyb_status")?,
            next_kyb_review_at: commerce::opt_naive(row, "next_kyb_review_at")?,
            payout_bank_details_json: commerce::opt_json(row, "payout_bank_details_json")?,
            commission_receivable_ceiling: commerce::opt_decimal(
                row,
                "commission_receivable_ceiling",
            )?,
            negative_balance_ceiling: commerce::decimal(row, "negative_balance_ceiling")?,
        })
    }

    /// The raw value of one descriptive field (`undefined` in TS reads as `null` here).
    fn value(&self, field: &str) -> Value {
        match field {
            "tradeName" => Value::String(self.trade_name.clone()),
            "displayName" => self.display_name.clone().map_or(Value::Null, Value::String),
            "logoUrl" => self.logo_url.clone().map_or(Value::Null, Value::String),
            "supportEmail" => self
                .support_email
                .clone()
                .map_or(Value::Null, Value::String),
            _ => self
                .support_phone
                .clone()
                .map_or(Value::Null, Value::String),
        }
    }

    /// `serializeMerchantSummary(merchant, flags)` for a row read **without** includes: every
    /// relation count is zero and `latestJoinRequest` is `null` (`admin.ts:4756`).
    fn summary(&self, flags: &crate::routes::admin_commerce::common::Flags) -> Value {
        use crate::routes::admin_commerce::common as commerce;
        let reason_visible = self.suspension_reason_code.is_some()
            && flags.can_sensitive
            && (flags.can_aml || self.suspension_reason_code.as_deref() != Some("AML"));
        let mut out = Map::new();
        out.insert("id".to_owned(), Value::String(self.id.clone()));
        out.insert("version".to_owned(), Value::from(self.version));
        out.insert(
            "createdAt".to_owned(),
            Value::String(commerce::iso_naive(self.created_at)),
        );
        out.insert(
            "updatedAt".to_owned(),
            Value::String(commerce::iso_naive(self.updated_at)),
        );
        out.insert(
            "legalName".to_owned(),
            Value::String(self.legal_name.clone()),
        );
        out.insert(
            "tradeName".to_owned(),
            Value::String(self.trade_name.clone()),
        );
        out.insert(
            "displayName".to_owned(),
            Value::String(
                self.display_name
                    .clone()
                    .unwrap_or_else(|| self.trade_name.clone()),
            ),
        );
        out.insert(
            "logoUrl".to_owned(),
            self.logo_url.clone().map_or(Value::Null, Value::String),
        );
        out.insert(
            "supportEmail".to_owned(),
            self.support_email
                .clone()
                .map_or(Value::Null, Value::String),
        );
        out.insert(
            "supportPhone".to_owned(),
            self.support_phone
                .clone()
                .map_or(Value::Null, Value::String),
        );
        out.insert("country".to_owned(), Value::String(self.country.clone()));
        out.insert("status".to_owned(), Value::String(self.status.clone()));
        out.insert(
            "onboardingChannel".to_owned(),
            Value::String(self.onboarding_channel.clone()),
        );
        out.insert(
            "contactEmail".to_owned(),
            self.contact_email
                .clone()
                .map_or(Value::Null, Value::String),
        );
        out.insert(
            "contactPhone".to_owned(),
            self.contact_phone
                .clone()
                .map_or(Value::Null, Value::String),
        );
        out.insert(
            "activatedAt".to_owned(),
            commerce::iso_value(self.activated_at),
        );
        out.insert(
            "suspendedAt".to_owned(),
            commerce::iso_value(self.suspended_at),
        );
        out.insert("closedAt".to_owned(), commerce::iso_value(self.closed_at));
        out.insert(
            "suspensionReasonCode".to_owned(),
            if reason_visible {
                self.suspension_reason_code
                    .clone()
                    .map_or(Value::Null, Value::String)
            } else {
                Value::Null
            },
        );
        out.insert(
            "suspensionReasonRedacted".to_owned(),
            Value::Bool(self.suspension_reason_code.is_some() && !reason_visible),
        );
        out.insert(
            "closedReasonCode".to_owned(),
            if flags.can_sensitive {
                self.closed_reason_code
                    .clone()
                    .map_or(Value::Null, Value::String)
            } else {
                Value::Null
            },
        );

        let mut redacted: Vec<Value> = Vec::new();
        if flags.can_sensitive {
            out.insert(
                "taxId".to_owned(),
                self.tax_id.clone().map_or(Value::Null, Value::String),
            );
            out.insert(
                "registrationNo".to_owned(),
                self.registration_no
                    .clone()
                    .map_or(Value::Null, Value::String),
            );
            out.insert(
                "businessCategory".to_owned(),
                self.business_category
                    .clone()
                    .map_or(Value::Null, Value::String),
            );
            out.insert("riskTier".to_owned(), Value::String(self.risk_tier.clone()));
            out.insert(
                "kybStatus".to_owned(),
                Value::String(self.kyb_status.clone()),
            );
            out.insert(
                "nextKybReviewAt".to_owned(),
                commerce::iso_value(self.next_kyb_review_at),
            );
            out.insert(
                "suspensionNotes".to_owned(),
                self.suspension_notes
                    .clone()
                    .map_or(Value::Null, Value::String),
            );
            out.insert(
                "closedNotes".to_owned(),
                self.closed_notes.clone().map_or(Value::Null, Value::String),
            );
        } else {
            for field in [
                "taxId",
                "registrationNo",
                "businessCategory",
                "riskTier",
                "kybStatus",
                "nextKybReviewAt",
                "suspensionNotes",
                "closedReasonCode",
                "closedNotes",
            ] {
                redacted.push(Value::String(field.to_owned()));
            }
        }

        if flags.can_financial {
            out.insert(
                "payoutBankDetailsJson".to_owned(),
                self.payout_bank_details_json.clone().unwrap_or(Value::Null),
            );
            out.insert(
                "commissionReceivableCeiling".to_owned(),
                self.commission_receivable_ceiling
                    .map_or(Value::Null, commerce::decimal_js),
            );
            out.insert(
                "negativeBalanceCeiling".to_owned(),
                commerce::decimal_js(self.negative_balance_ceiling),
            );
        } else {
            for field in [
                "payoutBankDetailsJson",
                "commissionReceivableCeiling",
                "negativeBalanceCeiling",
            ] {
                redacted.push(Value::String(field.to_owned()));
            }
        }

        if self.suspension_reason_code.is_some() && !reason_visible {
            redacted.push(Value::String("suspensionReasonCode".to_owned()));
        }

        out.insert("walletCount".to_owned(), Value::from(0));
        out.insert("applicationCount".to_owned(), Value::from(0));
        out.insert("userCount".to_owned(), Value::from(0));
        out.insert("tokenCount".to_owned(), Value::from(0));
        out.insert("joinRequestCount".to_owned(), Value::from(0));
        out.insert("kybDocumentCount".to_owned(), Value::from(0));
        out.insert("latestJoinRequest".to_owned(), Value::Null);
        out.insert("pendingApprovalCount".to_owned(), Value::from(0));
        out.insert("redactedFields".to_owned(), Value::Array(redacted));
        Value::Object(out)
    }
}

fn merchant_not_found() -> ApiError {
    ApiError::new(404, "MERCHANT_NOT_FOUND", "The merchant does not exist")
}

async fn load_merchant(pool: &PgPool, id: Uuid) -> Result<MerchantRecord, ApiError> {
    let sql = format!(
        "SELECT {} FROM merchants WHERE id = $1::uuid",
        MERCHANT_COLUMNS.join(", ")
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?
        .ok_or_else(merchant_not_found)?;
    MerchantRecord::from_row(&row)
}

// ---------------------------------------------------------------- descriptive edit

const DESCRIPTIVE_ALLOWED: [&str; 7] = [
    "tradeName",
    "displayName",
    "logoUrl",
    "supportEmail",
    "supportPhone",
    "baseVersion",
    "reason",
];

async fn descriptive(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &DESCRIPTIVE_ALLOWED);
    let trade_name = parsed.text("tradeName", Some(2), Some(200), false);
    let display_name = parsed.text("displayName", None, Some(200), false);
    let logo_url = parsed.text("logoUrl", None, Some(500), false);
    let logo_url = match logo_url {
        Some(value) if !is_url(&value) => {
            parsed
                .issues
                .push(issue(&["logoUrl"], "invalid_string", "Invalid URL"));
            None
        }
        other => other,
    };
    let support_email = parsed.text("supportEmail", None, Some(160), false);
    let support_email = match support_email {
        Some(value) if !is_email(&value) => {
            parsed.issues.push(issue(
                &["supportEmail"],
                "invalid_string",
                "Invalid email address",
            ));
            None
        }
        other => other,
    };
    let support_phone = parsed.text("supportPhone", Some(6), Some(40), false);
    let base_version = parsed.integer("baseVersion", Some(1), None);
    let _ = parsed.text("reason", None, Some(2000), false);
    let _ = parsed.finish()?;

    let actor = actor_from_request(principal, request)?;
    let merchant = load_merchant(&state.pools.main, merchant_id).await?;
    assert_merchant_version(merchant.version, base_version)?;

    let values: [Option<String>; 5] = [
        trade_name,
        display_name,
        logo_url,
        support_email,
        support_phone,
    ];
    let selected: Vec<(&str, Option<String>)> = MERCHANT_DESCRIPTIVE_FIELDS
        .iter()
        .zip(values)
        .filter(|(_, value)| value.is_some())
        .map(|(field, value)| (*field, value))
        .collect();
    if selected.is_empty() {
        return Err(ApiError::new(
            400,
            "MERCHANT_EDIT_EMPTY",
            "At least one descriptive field is required",
        ));
    }

    let now = now_ms().naive_utc();
    let request_id = detail_request_id(request);
    let client_ip = crate::http::peer_ip(request);
    let next_version = merchant_version(Some(merchant.version)) + 1;

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let mut sets: Vec<String> = Vec::with_capacity(selected.len() + 2);
    let mut values: Vec<String> = Vec::with_capacity(selected.len());
    for (index, (field, value)) in selected.iter().enumerate() {
        let column = match *field {
            "tradeName" => "trade_name",
            "displayName" => "display_name",
            "logoUrl" => "logo_url",
            "supportEmail" => "support_email",
            _ => "support_phone",
        };
        sets.push(format!("{column} = ${}::text", index + 1));
        values.push(value.clone().unwrap_or_default());
    }
    let version_placeholder = selected.len() + 1;
    let updated_placeholder = selected.len() + 2;
    let id_placeholder = selected.len() + 3;
    sets.push(format!("version = ${version_placeholder}"));
    sets.push(format!("updated_at = ${updated_placeholder}"));
    let sql = format!(
        "UPDATE merchants SET {} WHERE id = ${id_placeholder}::uuid RETURNING {}",
        sets.join(", "),
        MERCHANT_COLUMNS.join(", ")
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for value in &values {
        query = query.bind(value.clone());
    }
    query = query.bind(next_version).bind(now).bind(merchant_id);
    let row = query
        .fetch_one(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    let updated = MerchantRecord::from_row(&row)?;

    for (field, value) in &selected {
        insert_detail_change(
            &mut tx,
            actor.id,
            &merchant.id,
            &merchant.id,
            &format!("/{field}"),
            js_string_of(&merchant.value(field)),
            js_string_of(&Value::String(value.clone().unwrap_or_default())),
            None,
            &request_id,
            client_ip.as_deref(),
        )
        .await?;
    }

    let before: Map<String, Value> = selected
        .iter()
        .map(|(field, _)| ((*field).to_owned(), merchant.value(field)))
        .collect();
    let after: Map<String, Value> = selected
        .iter()
        .map(|(field, value)| {
            (
                (*field).to_owned(),
                value.clone().map_or(Value::Null, Value::String),
            )
        })
        .collect();
    audit_tx(
        &mut tx,
        state,
        &actor,
        "MERCHANT_DESCRIPTIVE_UPDATED",
        "MERCHANT",
        &merchant.id,
        None,
        Value::Object(before),
        Value::Object(after),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    let flags = crate::routes::admin_commerce::common::flags(principal);
    Ok((
        StatusCode::OK,
        json!({ "merchant": updated.summary(&flags) }),
    ))
}

// ---------------------------------------------------------------- propose edit

const PROPOSE_EDIT_ALLOWED: [&str; 4] = ["reason", "baseVersion", "patch", "checklist"];

async fn propose_edit(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &PROPOSE_EDIT_ALLOWED);
    let reason = parsed.text("reason", Some(3), Some(2000), false);
    if reason.is_none() && !parsed.has("reason") {
        parsed.missing("reason");
    }
    let base_version = parsed.integer("baseVersion", Some(1), None);
    let patch = parsed.patch_array("patch", 200);
    if patch.is_none() && !parsed.has("patch") {
        parsed.missing("patch");
    }
    let checklist = parsed.enum_array("checklist", &PROPOSE_EDIT_CHECKLIST, 10);
    let _ = parsed.finish()?;

    let actor = actor_from_request(principal, request)?;
    let merchant = load_merchant(&state.pools.main, merchant_id).await?;
    let base = match base_version {
        Some(value) => value,
        None => i64::from(merchant_version(Some(merchant.version))),
    };
    assert_merchant_version(merchant.version, Some(base))?;

    let Some(patch) = patch else {
        return Err(ApiError::new(
            400,
            "MERCHANT_PATCH_INVALID",
            "The merchant patch must be an array",
        ));
    };
    let operations = merchant_patch_operations(Some(&patch))?;
    assert_merchant_patch_fields(&operations, &MERCHANT_SENSITIVE_FIELDS)?;
    for operation in &operations {
        if operation.path != "/payoutBankDetailsJson" {
            continue;
        }
        if operation.op == "remove" {
            return Err(ApiError::new(
                422,
                "PAYOUT_ACCOUNT_HASH_REQUIRED",
                "The payout account cannot be removed",
            ));
        }
        let valid = operation.value.as_ref().is_some_and(|value| {
            crate::routes::sandbox::support::payout_account_hash(value).is_some()
        });
        if !valid {
            return Err(ApiError::new(
                422,
                "PAYOUT_ACCOUNT_HASH_REQUIRED",
                "The payout account must include a bank and an account number or IBAN",
            ));
        }
    }

    let payload_json = json!({
        "kind": "EDIT",
        "patch": patch,
        "reason": &reason,
        "baseVersion": base,
        "checklist": checklist.unwrap_or_default(),
    });
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let expires = now_ms().naive_utc() + Duration::hours(APPROVAL_TTL_HOURS);
    let approval_id = insert_approval(
        &mut tx,
        actor.id,
        "MERCHANT",
        &merchant.id,
        payload_json,
        reason.as_deref(),
        "STANDARD",
        Some(base as i32),
        Some(expires),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((
        StatusCode::ACCEPTED,
        json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval_id,
            "baseVersion": base,
        }),
    ))
}

// ---------------------------------------------------------------- lifecycle

const SUSPEND_ALLOWED: [&str; 6] = [
    "reasonCode",
    "notes",
    "emergency",
    "ratifyWithinHours",
    "baseVersion",
    "checklist",
];

async fn suspend(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &SUSPEND_ALLOWED);
    let reason_code = parsed.enum_value("reasonCode", &MERCHANT_SUSPENSION_REASON_CODES);
    if reason_code.is_none() && !parsed.has("reasonCode") {
        parsed.missing("reasonCode");
    }
    let notes = parsed.text("notes", None, Some(2000), false);
    let emergency = parsed.boolean("emergency");
    let ratify_within_hours = parsed.integer("ratifyWithinHours", Some(1), Some(168));
    let base_version = parsed.integer("baseVersion", Some(1), None);
    let checklist = parsed.enum_array("checklist", &SUSPEND_CHECKLIST, 10);
    let _ = parsed.finish()?;
    let reason_code = reason_code.unwrap_or_default();

    let actor = actor_from_request(principal, request)?;
    let merchant = load_merchant(&state.pools.main, merchant_id).await?;
    assert_merchant_suspendable(&merchant.status)?;
    let base = match base_version {
        Some(value) => value,
        None => i64::from(merchant_version(Some(merchant.version))),
    };
    assert_merchant_version(merchant.version, Some(base))?;
    let checklist = checklist.unwrap_or_default();

    if emergency == Some(true) {
        let now = now_ms();
        let ratify_due = now + Duration::hours(ratify_within_hours.unwrap_or(24));
        let expires = ratify_due + Duration::hours(emergency_grace_hours());
        let request_id = detail_request_id(request);
        let client_ip = crate::http::peer_ip(request);
        let mut tx = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let next_version = merchant_version(Some(merchant.version)) + 1;
        let sql = format!(
            "UPDATE merchants SET status = 'SUSPENDED', suspended_at = $1, \
             suspension_reason_code = $2, suspension_notes = $3, version = $4, updated_at = $1 \
             WHERE id = $5::uuid RETURNING {}",
            MERCHANT_COLUMNS.join(", ")
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(now.naive_utc())
            .bind(&reason_code)
            .bind(&notes)
            .bind(next_version)
            .bind(merchant_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
        let updated = MerchantRecord::from_row(&row)?;

        let maker_reason = notes
            .clone()
            .unwrap_or_else(|| format!("Emergency suspension: {reason_code}"));
        let payload_json = json!({
            "kind": "SUSPEND_EMERGENCY",
            "reasonCode": &reason_code,
            "notes": notes,
            "baseVersion": base,
            "checklist": &checklist,
        });
        let approval_id = insert_approval(
            &mut tx,
            actor.id,
            "MERCHANT",
            &merchant.id,
            payload_json,
            Some(&maker_reason),
            "EMERGENCY_RATIFICATION",
            Some(base as i32),
            Some(expires.naive_utc()),
            Some(ratify_due.naive_utc()),
        )
        .await?;

        let fields = [
            (
                "status",
                stringify_text(Some(&merchant.status)),
                stringify_text(Some(&updated.status)),
            ),
            (
                "suspendedAt",
                stringify_date(merchant.suspended_at),
                stringify_date(updated.suspended_at),
            ),
            (
                "suspensionReasonCode",
                stringify_text(merchant.suspension_reason_code.as_deref()),
                stringify_text(updated.suspension_reason_code.as_deref()),
            ),
            (
                "suspensionNotes",
                stringify_text(merchant.suspension_notes.as_deref()),
                stringify_text(updated.suspension_notes.as_deref()),
            ),
        ];
        for (field, old_value, new_value) in fields {
            insert_detail_change(
                &mut tx,
                actor.id,
                &merchant.id,
                &merchant.id,
                &format!("/{field}"),
                old_value,
                new_value,
                Some(approval_id),
                &request_id,
                client_ip.as_deref(),
            )
            .await?;
        }
        audit_tx(
            &mut tx,
            state,
            &actor,
            "MERCHANT_EMERGENCY_SUSPENDED",
            "MERCHANT",
            &merchant.id,
            None,
            json!({ "status": &merchant.status }),
            json!({
                "status": "SUSPENDED",
                "reasonCode": &reason_code,
                "approvalRequestId": approval_id,
                "checklist": &checklist,
            }),
            Some(approval_id),
        )
        .await?;
        tx.commit()
            .await
            .map_err(crate::routes::common::database_error)?;

        queue_merchant_lifecycle_notification(
            &state.pools.main,
            &merchant.id,
            "MERCHANT_SUSPENDED",
            json!({ "merchantId": &merchant.id, "reasonCode": &reason_code }),
            &format!("approval:{approval_id}"),
        )
        .await;
        return Ok((
            StatusCode::ACCEPTED,
            json!({
                "status": "SUSPENDED",
                "merchantStatus": "SUSPENDED",
                "approvalRequestId": approval_id,
                "emergency": true,
                "ratifyDueAt": crate::routes::admin_commerce::common::iso_utc(ratify_due),
            }),
        ));
    }

    let maker_reason = notes
        .clone()
        .unwrap_or_else(|| format!("Suspend merchant: {reason_code}"));
    let payload_json = json!({
        "kind": "SUSPEND",
        "reasonCode": &reason_code,
        "notes": notes,
        "baseVersion": base,
        "checklist": checklist,
    });
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let expires = now_ms().naive_utc() + Duration::hours(APPROVAL_TTL_HOURS);
    let approval_id = insert_approval(
        &mut tx,
        actor.id,
        "MERCHANT",
        &merchant.id,
        payload_json,
        Some(&maker_reason),
        "STANDARD",
        Some(base as i32),
        Some(expires),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((
        StatusCode::ACCEPTED,
        json!({ "status": "PENDING_REVIEW", "approvalRequestId": approval_id }),
    ))
}

fn emergency_grace_hours() -> i64 {
    pg_config::Env::process()
        .u64(
            "EMERGENCY_RATIFICATION_GRACE_HOURS",
            DEFAULT_EMERGENCY_GRACE_HOURS,
        )
        .map(|value| value as i64)
        .unwrap_or(DEFAULT_EMERGENCY_GRACE_HOURS as i64)
}

const REINSTATE_ALLOWED: [&str; 3] = ["reason", "baseVersion", "checklist"];

async fn reinstate(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &REINSTATE_ALLOWED);
    let reason = parsed.text("reason", Some(3), Some(2000), false);
    if reason.is_none() && !parsed.has("reason") {
        parsed.missing("reason");
    }
    let base_version = parsed.integer("baseVersion", Some(1), None);
    let checklist = parsed.enum_array("checklist", &REINSTATE_CHECKLIST, 10);
    let _ = parsed.finish()?;

    let actor = actor_from_request(principal, request)?;
    let merchant = load_merchant(&state.pools.main, merchant_id).await?;
    assert_merchant_reinstatable(&merchant.status)?;
    let base = match base_version {
        Some(value) => value,
        None => i64::from(merchant_version(Some(merchant.version))),
    };
    assert_merchant_version(merchant.version, Some(base))?;
    let payload_json = json!({
        "kind": "REINSTATE",
        "reasonCode": "REINSTATEMENT",
        "notes": &reason,
        "baseVersion": base,
        "checklist": checklist.unwrap_or_default(),
    });
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let expires = now_ms().naive_utc() + Duration::hours(APPROVAL_TTL_HOURS);
    let approval_id = insert_approval(
        &mut tx,
        actor.id,
        "MERCHANT",
        &merchant.id,
        payload_json,
        reason.as_deref(),
        "STANDARD",
        Some(base as i32),
        Some(expires),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((
        StatusCode::ACCEPTED,
        json!({ "status": "PENDING_REVIEW", "approvalRequestId": approval_id }),
    ))
}

const CLOSE_ALLOWED: [&str; 4] = ["reasonCode", "notes", "baseVersion", "checklist"];

async fn close(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &CLOSE_ALLOWED);
    let reason_code = parsed.enum_value("reasonCode", &MERCHANT_CLOSE_REASON_CODES);
    if reason_code.is_none() && !parsed.has("reasonCode") {
        parsed.missing("reasonCode");
    }
    let notes = parsed.text("notes", None, Some(2000), false);
    let base_version = parsed.integer("baseVersion", Some(1), None);
    let checklist = parsed.enum_array("checklist", &CLOSE_CHECKLIST, 10);
    let _ = parsed.finish()?;
    let reason_code = reason_code.unwrap_or_default();

    let actor = actor_from_request(principal, request)?;
    let merchant = load_merchant(&state.pools.main, merchant_id).await?;
    assert_merchant_closable(&merchant.status)?;
    let base = match base_version {
        Some(value) => value,
        None => i64::from(merchant_version(Some(merchant.version))),
    };
    assert_merchant_version(merchant.version, Some(base))?;

    let balance = crate::routes::admin_commerce::wallets::merchant_wallet_balance(
        &state.pools.main,
        &merchant.id,
    )
    .await?;
    let non_zero = balance
        .get("byCurrency")
        .and_then(Value::as_array)
        .and_then(|entries| {
            entries.iter().find(|entry| {
                entry
                    .get("balance")
                    .and_then(Value::as_str)
                    .and_then(|value| Decimal::from_str(value).ok())
                    .is_some_and(|value| !value.is_zero())
            })
        });
    if let Some(entry) = non_zero {
        return Err(ApiError::new(
            409,
            "MERCHANT_BALANCE_NOT_ZERO",
            "Every merchant wallet must be zero before closing",
        )
        .with_details(json!({
            "balance": entry.get("balance").cloned().unwrap_or(Value::Null),
            "currency": entry.get("currency").cloned().unwrap_or(Value::Null),
        })));
    }

    let open_disputes: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM disputes d \
         JOIN payment_attempts a ON a.id = d.attempt_id \
         WHERE a.merchant_id = $1::uuid \
           AND d.status::text IN ('OPENED', 'EVIDENCE_REQUESTED', 'EVIDENCE_SUBMITTED')",
    )
    .bind(merchant_id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if open_disputes > 0 {
        return Err(ApiError::new(
            409,
            "MERCHANT_OPEN_DISPUTES",
            "The merchant has open disputes",
        )
        .with_details(json!({ "openDisputes": open_disputes })));
    }
    let open_cashouts: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM cashout_requests \
         WHERE merchant_id = $1::uuid AND state::text IN ('PENDING', 'PROCESSING')",
    )
    .bind(merchant_id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if open_cashouts > 0 {
        return Err(ApiError::new(
            409,
            "MERCHANT_OPEN_CASHOUTS",
            "The merchant has open cash-out requests",
        )
        .with_details(json!({ "openCashouts": open_cashouts })));
    }

    let maker_reason = notes
        .clone()
        .unwrap_or_else(|| format!("Close merchant: {reason_code}"));
    let payload_json = json!({
        "kind": "CLOSE",
        "reasonCode": &reason_code,
        "notes": notes,
        "baseVersion": base,
        "checklist": checklist.unwrap_or_default(),
    });
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let expires = now_ms().naive_utc() + Duration::hours(APPROVAL_TTL_HOURS);
    let approval_id = insert_approval(
        &mut tx,
        actor.id,
        "MERCHANT",
        &merchant.id,
        payload_json,
        Some(&maker_reason),
        "STANDARD",
        Some(base as i32),
        Some(expires),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((
        StatusCode::ACCEPTED,
        json!({ "status": "PENDING_REVIEW", "approvalRequestId": approval_id }),
    ))
}

async fn withdraw(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let approval_ref = segment(request, 6);
    if merchant_ref.is_empty() || js_len(&merchant_ref) > 64 {
        return Err(invalid_data(vec![issue(
            &["id"],
            "too_big",
            "Input is too big",
        )]));
    }
    if approval_ref.is_empty() || js_len(&approval_ref) > 64 {
        return Err(invalid_data(vec![issue(
            &["approvalId"],
            "too_big",
            "Input is too big",
        )]));
    }
    let body = read_body(request, payload)
        .await?
        .unwrap_or_else(|| Value::Object(Map::new()));
    let mut parsed = Body::parse(Some(body), &["reason"]);
    let reason = parsed.text("reason", Some(3), Some(2000), false);
    let _ = parsed.finish()?;

    let actor = actor_from_request(principal, request)?;
    let Some(approval_id) = Uuid::parse_str(&approval_ref).ok() else {
        return Err(ApiError::new(
            404,
            "APPROVAL_REQUEST_NOT_FOUND",
            "The pending merchant change does not exist",
        ));
    };
    let approval = sqlx::query(
        "SELECT id, state::text AS state, maker_user_id FROM approval_requests \
         WHERE id = $1::uuid AND subject_type = 'MERCHANT' AND subject_id = $2 \
           AND state::text IN ('DRAFT', 'PENDING_REVIEW')",
    )
    .bind(approval_id)
    .bind(&merchant_ref)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "APPROVAL_REQUEST_NOT_FOUND",
            "The pending merchant change does not exist",
        )
    })?;
    let maker_user_id =
        crate::routes::admin_commerce::common::uuid_text(&approval, "maker_user_id")?;
    if maker_user_id != actor.id.to_string() {
        return Err(ApiError::new(
            403,
            "APPROVAL_WITHDRAW_FORBIDDEN",
            "Only the maker can withdraw this change",
        ));
    }
    let previous_state = crate::routes::admin_commerce::common::text(&approval, "state")?;
    let rejection_reason = match &reason {
        Some(reason) => format!("WITHDRAWN_BY_MAKER: {reason}"),
        None => "WITHDRAWN_BY_MAKER".to_owned(),
    };

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let row = sqlx::query(
        "UPDATE approval_requests SET state = 'REJECTED', rejection_reason = $2, updated_at = $3 \
         WHERE id = $1::uuid RETURNING id, state::text AS state",
    )
    .bind(approval_id)
    .bind(&rejection_reason)
    .bind(now_ms().naive_utc())
    .fetch_one(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    // TS writes this audit row with the plain client after the update (its own transaction).
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    audit_tx(
        &mut connection,
        state,
        &actor,
        "MERCHANT_CHANGE_WITHDRAWN",
        "MERCHANT",
        &merchant_ref,
        None,
        json!({ "approvalRequestId": approval_id, "state": previous_state }),
        json!({
            "approvalRequestId": approval_id,
            "state": "REJECTED",
            "reason": reason,
        }),
        Some(approval_id),
    )
    .await?;
    drop(connection);

    Ok((
        StatusCode::OK,
        json!({
            "id": crate::routes::admin_commerce::common::uuid_text(&row, "id")?,
            "state": crate::routes::admin_commerce::common::text(&row, "state")?,
        }),
    ))
}

// ---------------------------------------------------------------- beneficial owners

const OWNER_CREATE_ALLOWED: [&str; 10] = [
    "fullName",
    "fullNameEn",
    "identityType",
    "identityNumber",
    "nationality",
    "dateOfBirth",
    "ownershipPercent",
    "role",
    "pepDeclared",
    "position",
];

/// `loadOpenMerchant` (`adminCommerce.ts:1515`).
async fn load_open_merchant(pool: &PgPool, merchant_id: Uuid) -> Result<String, ApiError> {
    let row = sqlx::query("SELECT id, status::text AS status FROM merchants WHERE id = $1::uuid")
        .bind(merchant_id)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?
        .ok_or_else(merchant_not_found)?;
    let status = crate::routes::admin_commerce::common::text(&row, "status")?;
    if status == "CLOSED" {
        return Err(ApiError::new(
            409,
            "MERCHANT_CLOSED",
            "A closed merchant can not be changed",
        ));
    }
    Ok(status)
}

/// `activeOwnershipTotal` (`adminCommerce.ts:1526`).
async fn active_ownership_total(
    pool: &PgPool,
    merchant_id: Uuid,
    exclude_owner_id: Option<Uuid>,
) -> Result<Decimal, ApiError> {
    let total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(sum(ownership_percent), 0) FROM beneficial_owners \
         WHERE merchant_id = $1::uuid AND active = TRUE \
           AND ($2::uuid IS NULL OR id <> $2::uuid)",
    )
    .bind(merchant_id)
    .bind(exclude_owner_id)
    .fetch_one(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(total)
}

/// `assertOwnershipWithinLimit` (`adminCommerce.ts:1536`).
fn assert_ownership_within_limit(
    others: Decimal,
    percent: Option<&Decimal>,
) -> Result<(), ApiError> {
    let Some(percent) = percent else {
        return Ok(());
    };
    if others + *percent > Decimal::from(100) {
        return Err(ApiError::new(
            409,
            "OWNERSHIP_PERCENT_EXCEEDED",
            "The active beneficial owners can not hold more than 100 percent",
        )
        .with_details(json!({
            "otherOwnersPercent": money2(others),
            "requestedPercent": money2(*percent),
        })));
    }
    Ok(())
}

fn owner_not_found() -> ApiError {
    ApiError::new(
        404,
        "BENEFICIAL_OWNER_NOT_FOUND",
        "The beneficial owner does not exist",
    )
}

fn owner_json(row: &sqlx::postgres::PgRow) -> Result<Value, ApiError> {
    use crate::routes::admin_commerce::common as commerce;
    Ok(json!({
        "id": commerce::uuid_text(row, "id")?,
        "fullNameAr": commerce::text(row, "full_name_ar")?,
        "fullNameEn": commerce::opt_text(row, "full_name_en")?,
        "role": commerce::text(row, "role")?,
        "ownershipPercent": commerce::opt_decimal(row, "ownership_percent")?
            .map_or(Value::Null, |value| Value::String(money2(value))),
        "nationality": commerce::text(row, "nationality")?,
        "pepDeclared": commerce::bool_of(row, "pep_declared")?,
        "screeningStatus": commerce::text(row, "screening_status")?,
        "active": commerce::bool_of(row, "active")?,
        "validFrom": commerce::iso_naive(commerce::naive(row, "valid_from")?),
        "validTo": commerce::iso_value(commerce::opt_naive(row, "valid_to")?),
        "dateOfBirth": commerce::iso_date_value(commerce::opt_date(row, "date_of_birth")?),
    }))
}

async fn owner_create(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &OWNER_CREATE_ALLOWED);
    let input = owner_fields(&mut parsed, false);
    let _ = parsed.finish()?;

    let actor = actor_from_request(principal, request)?;
    load_open_merchant(&state.pools.main, merchant_id).await?;
    let percent = input
        .ownership_percent
        .as_deref()
        .and_then(|value| Decimal::from_str(value).ok());
    let others = active_ownership_total(&state.pools.main, merchant_id, None).await?;
    assert_ownership_within_limit(others, percent.as_ref())?;

    let identity_number = input.identity_number.clone().unwrap_or_default();
    let ciphertext = encrypt_national_id(&identity_number)?;
    let date_of_birth = match &input.date_of_birth {
        Some(value) => {
            NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| ApiError::server_error())?
        }
        None => Utc::now().date_naive(),
    };
    let nationality = input
        .nationality
        .clone()
        .unwrap_or_else(|| "LY".to_owned())
        .to_uppercase();
    let role = input.role.clone().unwrap_or_else(|| "OWNER".to_owned());
    let pep_declared = input.pep_declared.unwrap_or(false);
    let now = now_ms().naive_utc();
    let id = pg_types::new_v7();

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let sql = format!(
        "INSERT INTO beneficial_owners (id, created_at, updated_at, merchant_id, full_name_ar, \
          full_name_en, national_id_ciphertext, national_id_hash, date_of_birth, nationality, \
          ownership_percent, role, pep_declared, screening_status, active, valid_from) \
         VALUES ($1::uuid, $2, $2, $3::uuid, $4, $5, $6, $7, $8, $9, $10, \
                 $11::\"BeneficialOwnerRole\", $12, 'NOT_SCREENED', TRUE, $2) \
         RETURNING {}",
        OWNER_COLUMNS.join(", ")
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(id)
        .bind(now)
        .bind(merchant_id)
        .bind(input.full_name.clone().unwrap_or_default())
        .bind(&input.full_name_en)
        .bind(&ciphertext)
        .bind(national_id_hash(&identity_number))
        .bind(date_of_birth)
        .bind(&nationality)
        .bind(percent)
        .bind(&role)
        .bind(pep_declared)
        .fetch_one(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    audit_tx(
        &mut tx,
        state,
        &actor,
        "BENEFICIAL_OWNER_ADDED",
        "BENEFICIAL_OWNER",
        &id.to_string(),
        Some(&merchant_ref),
        json!({}),
        json!({
            "role": role,
            "ownershipPercent": input.ownership_percent,
            "pepDeclared": pep_declared,
        }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    Ok((
        StatusCode::CREATED,
        json!({ "beneficialOwner": owner_json(&row)? }),
    ))
}

/// Append one `column = $n::cast` term to the dynamic owner update.
fn push_set(
    sets: &mut Vec<String>,
    binds: &mut Vec<Option<String>>,
    column: &str,
    cast: &str,
    value: Option<String>,
) {
    if let Some(value) = value {
        let index = binds.len() + 1;
        sets.push(format!("{column} = ${index}{cast}"));
        binds.push(Some(value));
    }
}

async fn owner_update(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let owner_ref = segment(request, 6);
    let owner_id = uuid_param(&owner_ref, "ownerId")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &OWNER_CREATE_ALLOWED);
    let changed_fields_order: Vec<String> = parsed.map.keys().cloned().collect();
    let input = owner_fields(&mut parsed, true);
    if parsed.issues.is_empty() && changed_fields_order.is_empty() {
        return Err(ApiError::new(
            400,
            "BENEFICIAL_OWNER_UPDATE_REQUIRED",
            "At least one beneficial owner field is required",
        ));
    }
    let _ = parsed.finish()?;

    let actor = actor_from_request(principal, request)?;
    load_open_merchant(&state.pools.main, merchant_id).await?;
    let sql = format!(
        "SELECT {} FROM beneficial_owners WHERE id = $1::uuid AND merchant_id = $2::uuid",
        OWNER_COLUMNS.join(", ")
    );
    let owner = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(owner_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?
        .ok_or_else(owner_not_found)?;
    let active = crate::routes::admin_commerce::common::bool_of(&owner, "active")?;
    if !active {
        return Err(ApiError::new(
            409,
            "BENEFICIAL_OWNER_INACTIVE",
            "A deactivated beneficial owner can not be edited",
        ));
    }
    let previous_role = crate::routes::admin_commerce::common::text(&owner, "role")?;
    let previous_screening =
        crate::routes::admin_commerce::common::text(&owner, "screening_status")?;
    let percent = input
        .ownership_percent
        .as_deref()
        .and_then(|value| Decimal::from_str(value).ok());
    if let Some(percent) = percent.as_ref() {
        let others = active_ownership_total(&state.pools.main, merchant_id, Some(owner_id)).await?;
        assert_ownership_within_limit(others, Some(percent))?;
    }

    let identity_changed = input.full_name.is_some()
        || input.identity_number.is_some()
        || input.nationality.is_some()
        || input.date_of_birth.is_some()
        || input.pep_declared.is_some();

    let ciphertext = match input.identity_number.as_deref() {
        Some(value) => Some(encrypt_national_id(value)?),
        None => None,
    };
    let date_of_birth = match input.date_of_birth.as_deref() {
        Some(value) => Some(
            NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| ApiError::server_error())?,
        ),
        None => None,
    };

    let mut sets: Vec<String> = Vec::new();
    let mut binds: Vec<Option<String>> = Vec::new();
    push_set(
        &mut sets,
        &mut binds,
        "full_name_ar",
        "::text",
        input.full_name.clone(),
    );
    push_set(
        &mut sets,
        &mut binds,
        "full_name_en",
        "::text",
        input.full_name_en.clone(),
    );
    if let Some(value) = &ciphertext {
        let hash = national_id_hash(input.identity_number.as_deref().unwrap_or_default());
        push_set(
            &mut sets,
            &mut binds,
            "national_id_ciphertext",
            "::text",
            Some(value.clone()),
        );
        push_set(
            &mut sets,
            &mut binds,
            "national_id_hash",
            "::text",
            Some(hash),
        );
    }
    push_set(
        &mut sets,
        &mut binds,
        "nationality",
        "::text",
        input.nationality.clone().map(|value| value.to_uppercase()),
    );
    if let Some(value) = date_of_birth {
        push_set(
            &mut sets,
            &mut binds,
            "date_of_birth",
            "::date",
            Some(value.format("%Y-%m-%d").to_string()),
        );
    }
    if let Some(value) = percent {
        push_set(
            &mut sets,
            &mut binds,
            "ownership_percent",
            "::numeric",
            Some(value.to_string()),
        );
    }
    if let Some(value) = input.role.clone() {
        push_set(
            &mut sets,
            &mut binds,
            "role",
            "::\"BeneficialOwnerRole\"",
            Some(value),
        );
    }
    if let Some(value) = input.pep_declared {
        push_set(
            &mut sets,
            &mut binds,
            "pep_declared",
            "::boolean",
            Some(value.to_string()),
        );
    }
    if identity_changed {
        sets.push("screening_status = 'NOT_SCREENED'".to_owned());
    }
    push_set(
        &mut sets,
        &mut binds,
        "updated_at",
        "::timestamp",
        Some(now_string()),
    );

    let where_owner = binds.len() + 1;
    let where_merchant = binds.len() + 2;
    let sql = format!(
        "UPDATE beneficial_owners SET {} WHERE id = ${where_owner}::uuid \
         AND merchant_id = ${where_merchant}::uuid RETURNING {}",
        sets.join(", "),
        OWNER_COLUMNS.join(", ")
    );
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for bind in &binds {
        query = query.bind(bind.clone());
    }
    let row = query
        .bind(owner_id)
        .bind(merchant_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;

    let changed_fields: Vec<String> = changed_fields_order
        .iter()
        .map(|key| {
            if key == "identityNumber" {
                "identity".to_owned()
            } else {
                key.clone()
            }
        })
        .collect();
    audit_tx(
        &mut tx,
        state,
        &actor,
        "BENEFICIAL_OWNER_UPDATED",
        "BENEFICIAL_OWNER",
        &owner_id.to_string(),
        Some(&merchant_ref),
        json!({ "role": previous_role, "screeningStatus": previous_screening }),
        json!({ "changedFields": changed_fields, "screeningReset": identity_changed }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    Ok((
        StatusCode::OK,
        json!({ "beneficialOwner": owner_json(&row)? }),
    ))
}

async fn owner_delete(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let owner_ref = segment(request, 6);
    let owner_id = uuid_param(&owner_ref, "ownerId")?;
    let actor = actor_from_request(principal, request)?;
    load_open_merchant(&state.pools.main, merchant_id).await?;
    let owner = sqlx::query(
        "SELECT id, role::text AS role FROM beneficial_owners \
         WHERE id = $1::uuid AND merchant_id = $2::uuid AND active = TRUE",
    )
    .bind(owner_id)
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(owner_not_found)?;
    let role = crate::routes::admin_commerce::common::text(&owner, "role")?;

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let changed = sqlx::query(
        "UPDATE beneficial_owners SET active = FALSE, valid_to = $2, updated_at = $2 \
         WHERE id = $1::uuid AND active = TRUE",
    )
    .bind(owner_id)
    .bind(now_ms().naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if changed != 1 {
        return Err(owner_not_found());
    }
    audit_tx(
        &mut tx,
        state,
        &actor,
        "BENEFICIAL_OWNER_DEACTIVATED",
        "BENEFICIAL_OWNER",
        &owner_id.to_string(),
        Some(&merchant_ref),
        json!({ "active": true, "role": role }),
        json!({ "active": false }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    Ok((StatusCode::OK, json!({ "id": owner_id, "active": false })))
}

/// `new Date()`: the clock truncated to whole milliseconds, exactly like a JavaScript `Date`
/// (PostgreSQL `timestamp(3)` rounds, so a nanosecond-precision instant would drift by up to 1 ms
/// between the echoed response and the stored row).
fn now_ms() -> DateTime<Utc> {
    pg_types::JsDate(Utc::now()).truncated().0
}

fn now_string() -> String {
    now_ms()
        .naive_utc()
        .format("%Y-%m-%d %H:%M:%S%.3f")
        .to_string()
}

/// `Vault.encryptSecret(value, "kyb-national-id")` with the process key resolver.
fn encrypt_national_id(value: &str) -> Result<String, ApiError> {
    pg_crypto::vault::Vault::new(pg_crypto::vault::EnvironmentKeyResolver::from_process_env())
        .encrypt_secret(value, "kyb-national-id")
        .map_err(|error| {
            tracing::error!(error = %error, "vault unavailable for a national id");
            ApiError::server_error()
        })
}

// ---------------------------------------------------------------- KYB re-validations

const REVALIDATION_ALLOWED: [&str; 4] = ["docType", "dueAt", "message", "reasonCode"];

async fn revalidation_create(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let merchant_ref = segment(request, 4);
    let merchant_id = uuid_param(&merchant_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &REVALIDATION_ALLOWED);
    let doc_type = parsed.enum_value("docType", &KYB_DOC_TYPES);
    if doc_type.is_none() && !parsed.has("docType") {
        parsed.missing("docType");
    }
    let due_at_raw = parsed.text("dueAt", Some(10), Some(64), false);
    let message = parsed.text("message", Some(3), Some(1000), true);
    if message.is_none() && !parsed.has("message") {
        parsed.missing("message");
    }
    let reason_code = parsed.text("reasonCode", Some(1), Some(64), true);
    let _ = parsed.finish()?;
    let doc_type = doc_type.unwrap_or_default();
    let message = message.unwrap_or_default();

    let actor = actor_from_request(principal, request)?;
    load_open_merchant(&state.pools.main, merchant_id).await?;
    let now = now_ms();
    let policy_due_days = kyb_revalidation_due_days(&state.pools.main).await?;
    let due_at = match &due_at_raw {
        Some(raw) => match parse_js_date(raw) {
            Some(value) => value,
            None => {
                return Err(ApiError::new(
                    400,
                    "INVALID_BODY",
                    "dueAt must be an ISO date or date-time",
                ))
            }
        },
        None => now + Duration::days(policy_due_days),
    };
    if due_at <= now {
        return Err(ApiError::new(
            400,
            "KYB_REVALIDATION_DUE_IN_PAST",
            "The due date must be in the future",
        ));
    }

    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM kyb_revalidation_requests \
         WHERE merchant_id = $1::uuid AND doc_type = $2::\"KybDocumentType\" AND status = 'OPEN' \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(&doc_type)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(existing) = existing {
        return Err(ApiError::new(
            409,
            "KYB_REVALIDATION_ALREADY_OPEN",
            "A revalidation request is already open for this document type",
        )
        .with_details(json!({ "revalidationRequestId": existing })));
    }
    let source: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM kyb_documents WHERE merchant_id = $1::uuid \
         AND doc_type = $2::\"KybDocumentType\" ORDER BY created_at DESC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(&doc_type)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;

    let reason_code = reason_code.unwrap_or_else(|| "MERCHANT_REVALIDATION".to_owned());
    let id = pg_types::new_v7();
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "INSERT INTO kyb_revalidation_requests (id, created_at, updated_at, merchant_id, \
          document_id, doc_type, reason_code, message, status, requested_by, requested_at, due_at) \
         VALUES ($1::uuid, $2, $2, $3::uuid, $4::uuid, $5::\"KybDocumentType\", $6, $7, 'OPEN', \
                 $8::uuid, $2, $9)",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(merchant_id)
    .bind(source)
    .bind(&doc_type)
    .bind(&reason_code)
    .bind(&message)
    .bind(actor.id)
    .bind(due_at.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    sqlx::query("UPDATE merchants SET kyb_status = 'PENDING', updated_at = $2 WHERE id = $1::uuid")
        .bind(merchant_id)
        .bind(now.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    audit_tx(
        &mut tx,
        state,
        &actor,
        "KYB_REVALIDATION_REQUESTED",
        "KYB_REVALIDATION_REQUEST",
        &id.to_string(),
        Some(&merchant_ref),
        json!({}),
        json!({
            "docType": &doc_type,
            "dueAt": crate::routes::admin_commerce::common::iso_utc(due_at),
            "reasonCode": &reason_code,
        }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    queue_kyb_notification(
        &state.pools.main,
        &merchant_ref,
        "KYB_REVALIDATION_DUE",
        json!({
            "documentType": &doc_type,
            "dueAt": crate::routes::admin_commerce::common::iso_utc(due_at),
            "message": &message,
        }),
        &format!("revalidation:{id}"),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        json!({
            "revalidation": {
                "id": id,
                "merchantId": merchant_id,
                "docType": doc_type,
                "reasonCode": reason_code,
                "message": message,
                "status": "OPEN",
                "dueAt": crate::routes::admin_commerce::common::iso_utc(due_at),
                "requestedAt": crate::routes::admin_commerce::common::iso_naive(now.naive_utc()),
            },
        }),
    ))
}

/// `readKybRefreshPolicy` (`lib/kybReview.ts:124`) → `revalidationDueDays` (default 30).
async fn kyb_revalidation_due_days(pool: &PgPool) -> Result<i64, ApiError> {
    let value: Option<Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings WHERE key = 'kyb.refresh_policy' \
         ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(Value::Object(map)) = value else {
        return Ok(30);
    };
    let Some(raw) = map
        .get("revalidationDueDays")
        .or_else(|| map.get("revalidation_due_days"))
    else {
        return Ok(30);
    };
    let days = match raw {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        _ => None,
    };
    match days {
        Some(days) if days.is_finite() && days > 0.0 => Ok(days as i64),
        _ => Ok(30),
    }
}

/// `new Date(value)`: an RFC 3339 date-time, a bare date-time, else a `YYYY-MM-DD` UTC midnight.
fn parse_js_date(value: &str) -> Option<DateTime<Utc>> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Some(parsed.with_timezone(&Utc));
    }
    if let Ok(parsed) = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(DateTime::from_naive_utc_and_offset(parsed, Utc));
    }
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|naive| DateTime::from_naive_utc_and_offset(naive, Utc))
}

// ---------------------------------------------------------------- applications

const APPLICATION_PATCH_ALLOWED: [&str; 6] = [
    "status",
    "assignedWalletId",
    "railWhitelist",
    "redirectDomainAllowlist",
    "reason",
    "checklist",
];

async fn application_patch(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let application_ref = segment(request, 4);
    let application_id = uuid_param(&application_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &APPLICATION_PATCH_ALLOWED);
    let status = parsed.enum_value("status", &["SUSPENDED", "ACTIVE"]);
    let assigned_wallet_id = parsed.text("assignedWalletId", None, Some(64), false);
    let assigned_wallet_id = match assigned_wallet_id {
        Some(raw) if Uuid::parse_str(&raw).is_ok() => Some(raw),
        Some(_) => {
            parsed.issues.push(issue(
                &["assignedWalletId"],
                "invalid_string",
                "must be a UUID",
            ));
            None
        }
        None => None,
    };
    let rail_whitelist = parsed.nullable_text_array("railWhitelist", 64, 200);
    let redirect_domains = parsed.text_array("redirectDomainAllowlist", 253, 100);
    let reason = parsed.text("reason", Some(10), Some(500), true);
    if reason.is_none() && !parsed.has("reason") {
        parsed.missing("reason");
    }
    let checklist = parsed.string_array("checklist", 64, 10);
    let _ = parsed.finish()?;
    let reason = reason.unwrap_or_default();
    let checklist: Vec<String> = checklist_from_body(
        &json!({ "checklist": checklist.unwrap_or_default() }),
        "checklist",
    )
    .into_iter()
    .filter(|entry| ACCESS_CHECKLIST.contains(&entry.as_str()))
    .collect();

    let actor = actor_from_request(principal, request)?;
    let application = sqlx::query(
        "SELECT a.id, a.merchant_id, a.name, a.status::text AS status, a.assigned_wallet_id, \
                a.rail_whitelist, a.redirect_domain_allowlist, a.updated_at, \
                (SELECT currency::text FROM wallets WHERE id = a.assigned_wallet_id) AS wallet_currency \
         FROM applications a WHERE a.id = $1::uuid",
    )
    .bind(application_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "APPLICATION_NOT_FOUND",
            "The application does not exist",
        )
    })?;
    let application_ref = crate::routes::admin_commerce::common::uuid_text(&application, "id")?;
    let merchant_id =
        crate::routes::admin_commerce::common::uuid_text(&application, "merchant_id")?;
    let name = crate::routes::admin_commerce::common::text(&application, "name")?;
    let current_status = crate::routes::admin_commerce::common::text(&application, "status")?;
    let current_wallet =
        crate::routes::admin_commerce::common::uuid_text(&application, "assigned_wallet_id")?;
    let current_rail_whitelist =
        crate::routes::admin_commerce::common::opt_json(&application, "rail_whitelist")?;
    let current_redirect =
        crate::routes::admin_commerce::common::opt_json(&application, "redirect_domain_allowlist")?;
    let updated_at: NaiveDateTime =
        crate::routes::admin_commerce::common::naive(&application, "updated_at")?;
    let wallet_currency =
        crate::routes::admin_commerce::common::opt_text(&application, "wallet_currency")?
            .unwrap_or_default();

    let edits_configuration =
        assigned_wallet_id.is_some() || rail_whitelist.is_some() || redirect_domains.is_some();
    if status.is_none() && !edits_configuration {
        return Err(ApiError::new(
            400,
            "APPLICATION_UPDATE_REQUIRED",
            "A status or a configuration change is required",
        ));
    }
    if current_status == "CLOSED" {
        return Err(ApiError::new(
            409,
            "APPLICATION_INVALID_TRANSITION",
            "A closed application can not be changed",
        )
        .with_details(json!({ "currentStatus": current_status })));
    }

    let mut status_change: Option<&'static str> = None;
    if let Some(target) = &status {
        if *target != current_status {
            if target == "SUSPENDED" && current_status == "ACTIVE" {
                status_change = Some("SUSPEND");
            } else if target == "ACTIVE" && current_status == "SUSPENDED" {
                status_change = Some("REACTIVATE");
            } else {
                return Err(ApiError::new(
                    409,
                    "APPLICATION_INVALID_TRANSITION",
                    "That status change is not allowed",
                )
                .with_details(json!({
                    "currentStatus": current_status,
                    "requested": target,
                })));
            }
        } else if !edits_configuration {
            return Err(ApiError::new(
                409,
                "APPLICATION_INVALID_TRANSITION",
                "The application already has that status",
            )
            .with_details(json!({
                "currentStatus": current_status,
                "requested": target,
            })));
        }
    }

    if status_change == Some("SUSPEND") {
        if edits_configuration {
            return Err(ApiError::new(
                400,
                "APPLICATION_SUSPEND_MUST_BE_ALONE",
                "A suspension is immediate and can not be combined with a configuration change",
            ));
        }
        let mut tx = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let changed = sqlx::query(
            "UPDATE applications SET status = 'SUSPENDED', updated_at = $2 \
             WHERE id = $1::uuid AND status = 'ACTIVE'",
        )
        .bind(application_id)
        .bind(now_ms().naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?
        .rows_affected();
        if changed != 1 {
            return Err(ApiError::new(
                409,
                "APPLICATION_INVALID_TRANSITION",
                "The application changed concurrently",
            )
            .with_details(json!({ "requested": "SUSPENDED" })));
        }
        audit_tx(
            &mut tx,
            state,
            &actor,
            "APPLICATION_SUSPENDED",
            "APPLICATION",
            &application_ref,
            Some(&merchant_id),
            json!({ "status": "ACTIVE" }),
            json!({ "status": "SUSPENDED", "reason": reason, "checklist": checklist }),
            None,
        )
        .await?;
        tx.commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        return Ok((
            StatusCode::OK,
            json!({
                "application": {
                    "id": application_ref,
                    "merchantId": merchant_id,
                    "name": name,
                    "status": "SUSPENDED",
                    "assignedWalletId": current_wallet,
                },
            }),
        ));
    }

    let mut changes = Map::new();
    if let Some(wallet) = &assigned_wallet_id {
        if *wallet != current_wallet {
            let wallet_id = uuid_param(wallet, "assignedWalletId")?;
            let row = sqlx::query(
                "SELECT id, merchant_id, currency::text AS currency, status::text AS status \
                 FROM wallets WHERE id = $1::uuid",
            )
            .bind(wallet_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            let Some(row) = row else {
                return Err(ApiError::new(
                    404,
                    "WALLET_NOT_FOUND",
                    "The wallet does not exist for this merchant",
                ));
            };
            let wallet_merchant =
                crate::routes::admin_commerce::common::uuid_text(&row, "merchant_id")?;
            if wallet_merchant != merchant_id {
                return Err(ApiError::new(
                    404,
                    "WALLET_NOT_FOUND",
                    "The wallet does not exist for this merchant",
                ));
            }
            let currency = crate::routes::admin_commerce::common::text(&row, "currency")?;
            if currency != wallet_currency {
                return Err(ApiError::new(
                    409,
                    "WALLET_CURRENCY_MISMATCH",
                    "The new wallet must use the same currency as the current one",
                )
                .with_details(json!({
                    "current": wallet_currency,
                    "requested": currency,
                })));
            }
            let wallet_status = crate::routes::admin_commerce::common::text(&row, "status")?;
            if wallet_status != "ACTIVE" {
                return Err(ApiError::new(
                    409,
                    "WALLET_NOT_ACTIVE",
                    "The application can only be assigned to an active wallet",
                )
                .with_details(json!({ "walletStatus": wallet_status })));
            }
            changes.insert("assignedWalletId".to_owned(), json!(wallet));
        }
    }
    if let Some(whitelist) = &rail_whitelist {
        let rails: Option<Vec<String>> = whitelist.as_ref().map(|entries| {
            let mut seen: Vec<String> = Vec::new();
            for entry in entries {
                if !seen.contains(entry) {
                    seen.push(entry.clone());
                }
            }
            seen
        });
        if let Some(rails) = rails.as_ref() {
            if !rails.is_empty() {
                let known: Vec<String> =
                    sqlx::query_scalar("SELECT code FROM rails WHERE code = ANY($1::text[])")
                        .bind(rails)
                        .fetch_all(&state.pools.main)
                        .await
                        .map_err(crate::routes::common::database_error)?;
                let unknown: Vec<&String> =
                    rails.iter().filter(|code| !known.contains(code)).collect();
                if !unknown.is_empty() {
                    return Err(ApiError::new(
                        422,
                        "RAIL_NOT_FOUND",
                        "The rail whitelist contains an unknown rail code",
                    )
                    .with_details(json!({ "unknown": unknown })));
                }
            }
        }
        let mut current = current_rail_whitelist
            .as_ref()
            .and_then(crate::routes::admin_commerce::common::string_list);
        if let Some(values) = &mut current {
            values.sort();
        }
        let mut next = rails.clone();
        if let Some(values) = &mut next {
            values.sort();
        }
        if current != next {
            changes.insert(
                "railWhitelist".to_owned(),
                rails.map_or(Value::Null, |rails| {
                    Value::Array(rails.into_iter().map(Value::String).collect())
                }),
            );
        }
    }
    if let Some(domains) = &redirect_domains {
        let mut normalized: Vec<String> = Vec::new();
        for domain in domains {
            let value = normalize_redirect_domain(domain)?;
            if !normalized.contains(&value) {
                normalized.push(value);
            }
        }
        let mut current: Vec<String> = current_redirect
            .as_ref()
            .and_then(crate::routes::admin_commerce::common::string_list)
            .unwrap_or_default();
        current.sort();
        let mut next = normalized.clone();
        next.sort();
        if current != next {
            changes.insert(
                "redirectDomainAllowlist".to_owned(),
                Value::Array(normalized.into_iter().map(Value::String).collect()),
            );
        }
    }
    if status_change == Some("REACTIVATE") {
        changes.insert("status".to_owned(), json!("ACTIVE"));
    }
    if changes.is_empty() {
        return Err(ApiError::new(
            409,
            "APPLICATION_NO_CHANGE",
            "The request does not change the application",
        ));
    }
    if let Some(pending) =
        has_pending_approval(&state.pools.main, "APPLICATION", &application_ref).await?
    {
        return Err(ApiError::new(
            409,
            "APPLICATION_APPROVAL_PENDING",
            "An application change is already awaiting a checker",
        )
        .with_details(json!({ "approvalRequestId": pending })));
    }

    let mut approval_payload = Map::new();
    approval_payload.insert("fromStatus".to_owned(), Value::String(current_status));
    approval_payload.insert(
        "baseUpdatedAt".to_owned(),
        Value::String(crate::routes::admin_commerce::common::iso_naive(updated_at)),
    );
    for (key, value) in changes {
        approval_payload.insert(key, value);
    }
    approval_payload.insert(
        "checklist".to_owned(),
        Value::Array(checklist.into_iter().map(Value::String).collect()),
    );
    let action = if status_change == Some("REACTIVATE") {
        "APPLICATION_REACTIVATE"
    } else {
        "APPLICATION_UPDATE"
    };
    let (approval_id, approval_state) = propose_change(
        state,
        &actor,
        "APPLICATION",
        &application_ref,
        &merchant_id,
        action,
        &reason,
        Value::Object(approval_payload),
    )
    .await?;
    Ok(approval_accepted(approval_id, &approval_state))
}

// ---------------------------------------------------------------- access tokens

const TOKEN_REVOKE_ALLOWED: [&str; 2] = ["reason", "checklist"];

async fn token_revoke(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let application_ref = segment(request, 4);
    let application_id = uuid_param(&application_ref, "id")?;
    let token_ref = segment(request, 6);
    let token_id = uuid_param(&token_ref, "tokenId")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &TOKEN_REVOKE_ALLOWED);
    let reason = parsed.text("reason", Some(10), Some(500), true);
    if reason.is_none() && !parsed.has("reason") {
        parsed.missing("reason");
    }
    let checklist = parsed.string_array("checklist", 64, 10);
    let _ = parsed.finish()?;
    let reason = reason.unwrap_or_default();
    let checklist: Vec<String> = checklist_from_body(
        &json!({ "checklist": checklist.unwrap_or_default() }),
        "checklist",
    )
    .into_iter()
    .filter(|entry| ACCESS_CHECKLIST.contains(&entry.as_str()))
    .collect();

    let actor = actor_from_request(principal, request)?;
    let token = sqlx::query(
        "SELECT id, merchant_id, application_id, name, last_four, revoked_at \
         FROM access_tokens WHERE id = $1::uuid AND application_id = $2::uuid",
    )
    .bind(token_id)
    .bind(application_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "ACCESS_TOKEN_NOT_FOUND",
            "The access token does not exist",
        )
    })?;
    let revoked_at = crate::routes::admin_commerce::common::opt_naive(&token, "revoked_at")?;
    if let Some(revoked_at) = revoked_at {
        return Err(ApiError::new(
            409,
            "TOKEN_ALREADY_REVOKED",
            "The access token is already revoked",
        )
        .with_details(json!({
            "revokedAt": crate::routes::admin_commerce::common::iso_naive(revoked_at),
        })));
    }
    let name = crate::routes::admin_commerce::common::text(&token, "name")?;
    let last_four = crate::routes::admin_commerce::common::text(&token, "last_four")?;
    let merchant_ref = crate::routes::admin_commerce::common::opt_uuid_text(&token, "merchant_id")?;
    let now = now_ms().naive_utc();

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let changed = sqlx::query(
        "UPDATE access_tokens SET revoked_at = $2, updated_at = $2 \
         WHERE id = $1::uuid AND revoked_at IS NULL",
    )
    .bind(token_id)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if changed != 1 {
        return Err(ApiError::new(
            409,
            "TOKEN_ALREADY_REVOKED",
            "The access token is already revoked",
        ));
    }
    audit_tx(
        &mut tx,
        state,
        &actor,
        "ACCESS_TOKEN_REVOKED",
        "ACCESS_TOKEN",
        &token_id.to_string(),
        merchant_ref.as_deref(),
        json!({ "revokedAt": Value::Null, "lastFour": &last_four }),
        json!({
            "revokedAt": crate::routes::admin_commerce::common::iso_naive(now),
            "applicationId": application_ref,
            "reason": reason,
            "checklist": checklist,
        }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    Ok((
        StatusCode::OK,
        json!({
            "token": {
                "id": token_id,
                "name": name,
                "lastFour": last_four,
                "revokedAt": crate::routes::admin_commerce::common::iso_naive(now),
                "status": "REVOKED",
            },
        }),
    ))
}

// ---------------------------------------------------------------- payment links

const LINK_STATE_ALLOWED: [&str; 3] = ["state", "reason", "checklist"];

async fn payment_link_state(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let link_ref = segment(request, 4);
    let link_id = uuid_param(&link_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &LINK_STATE_ALLOWED);
    let target = parsed.enum_value("state", &["CANCELLED"]);
    if target.is_none() && !parsed.has("state") {
        parsed.missing("state");
    }
    let reason = parsed.text("reason", Some(10), Some(500), true);
    if reason.is_none() && !parsed.has("reason") {
        parsed.missing("reason");
    }
    let checklist = parsed.string_array("checklist", 64, 10);
    let _ = parsed.finish()?;
    let reason = reason.unwrap_or_default();
    let checklist: Vec<String> = checklist_from_body(
        &json!({ "checklist": checklist.unwrap_or_default() }),
        "checklist",
    )
    .into_iter()
    .filter(|entry| ACCESS_CHECKLIST.contains(&entry.as_str()))
    .collect();

    let actor = actor_from_request(principal, request)?;
    let link = sqlx::query(
        "SELECT l.id, l.key, l.state::text AS state, a.merchant_id \
         FROM payment_links l JOIN applications a ON a.id = l.application_id \
         WHERE l.id = $1::uuid",
    )
    .bind(link_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "PAYMENT_LINK_NOT_FOUND",
            "The payment link does not exist",
        )
    })?;
    let state_name = crate::routes::admin_commerce::common::text(&link, "state")?;
    if state_name != "PENDING" {
        return Err(ApiError::new(
            409,
            "PAYMENT_LINK_INVALID_TRANSITION",
            "Only a pending payment link can be cancelled",
        )
        .with_details(json!({
            "currentState": state_name,
            "requested": "CANCELLED",
        })));
    }
    let key = crate::routes::admin_commerce::common::text(&link, "key")?;
    let merchant_id = crate::routes::admin_commerce::common::uuid_text(&link, "merchant_id")?;
    let now = now_ms().naive_utc();

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let changed = sqlx::query(
        "UPDATE payment_links SET state = 'CANCELLED', updated_at = $2 \
         WHERE id = $1::uuid AND state = 'PENDING'",
    )
    .bind(link_id)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if changed != 1 {
        return Err(ApiError::new(
            409,
            "PAYMENT_LINK_INVALID_TRANSITION",
            "The payment link changed concurrently",
        ));
    }
    audit_tx(
        &mut tx,
        state,
        &actor,
        "PAYMENT_LINK_CANCELLED",
        "PAYMENT_LINK",
        &link_id.to_string(),
        Some(&merchant_id),
        json!({ "state": "PENDING" }),
        json!({ "state": "CANCELLED", "key": key, "reason": reason, "checklist": checklist }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    let sql = format!(
        "SELECT {} FROM {} WHERE l.id = $1::uuid",
        crate::routes::admin_commerce::models::PAYMENT_LINK_COLUMNS.join(", "),
        crate::routes::admin_commerce::models::PAYMENT_LINK_FROM
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(link_id)
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
    let link = crate::routes::admin_commerce::models::PaymentLinkRow::from_row(&row)?;
    Ok((StatusCode::OK, json!({ "paymentLink": link.to_json() })))
}

// ---------------------------------------------------------------- POS terminals

const POS_STATUS_ALLOWED: [&str; 3] = ["status", "reason", "checklist"];

async fn pos_status(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let terminal_ref = segment(request, 4);
    let terminal_id = uuid_param(&terminal_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &POS_STATUS_ALLOWED);
    let target = parsed.enum_value("status", &["INACTIVE", "BLOCKED", "ACTIVE"]);
    if target.is_none() && !parsed.has("status") {
        parsed.missing("status");
    }
    let reason = parsed.text("reason", Some(10), Some(500), true);
    if reason.is_none() && !parsed.has("reason") {
        parsed.missing("reason");
    }
    let checklist = parsed.string_array("checklist", 64, 10);
    let _ = parsed.finish()?;
    let target = target.unwrap_or_default();
    let reason = reason.unwrap_or_default();
    let checklist: Vec<String> = checklist_from_body(
        &json!({ "checklist": checklist.unwrap_or_default() }),
        "checklist",
    )
    .into_iter()
    .filter(|entry| ACCESS_CHECKLIST.contains(&entry.as_str()))
    .collect();

    let actor = actor_from_request(principal, request)?;
    let terminal = sqlx::query(
        "SELECT p.id, p.status::text AS status, a.merchant_id \
         FROM pos_terminals p JOIN applications a ON a.id = p.application_id \
         WHERE p.id = $1::uuid",
    )
    .bind(terminal_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "POS_TERMINAL_NOT_FOUND",
            "The POS terminal does not exist",
        )
    })?;
    let current = crate::routes::admin_commerce::common::text(&terminal, "status")?;
    let merchant_id = crate::routes::admin_commerce::common::uuid_text(&terminal, "merchant_id")?;
    if current == target {
        return Err(ApiError::new(
            409,
            "POS_TERMINAL_INVALID_TRANSITION",
            "The POS terminal already has that status",
        )
        .with_details(json!({ "currentStatus": current })));
    }

    if target == "ACTIVE" {
        if let Some(pending) =
            has_pending_approval(&state.pools.main, "POS_TERMINAL", &terminal_id.to_string())
                .await?
        {
            return Err(ApiError::new(
                409,
                "POS_TERMINAL_APPROVAL_PENDING",
                "A POS terminal change is already awaiting a checker",
            )
            .with_details(json!({ "approvalRequestId": pending })));
        }
        let (approval_id, approval_state) = propose_change(
            state,
            &actor,
            "POS_TERMINAL",
            &terminal_id.to_string(),
            &merchant_id,
            "POS_TERMINAL_REACTIVATE",
            &reason,
            json!({ "fromStatus": &current, "toStatus": "ACTIVE", "checklist": checklist }),
        )
        .await?;
        return Ok(approval_accepted(approval_id, &approval_state));
    }

    if current == "BLOCKED" {
        return Err(ApiError::new(
            409,
            "POS_TERMINAL_INVALID_TRANSITION",
            "A blocked terminal can only be reactivated through an approval",
        )
        .with_details(json!({
            "currentStatus": &current,
            "requested": &target,
        })));
    }

    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let changed = sqlx::query(
        "UPDATE pos_terminals SET status = $2::\"PosStatus\", updated_at = $3 \
         WHERE id = $1::uuid AND status = $4::\"PosStatus\"",
    )
    .bind(terminal_id)
    .bind(&target)
    .bind(now_ms().naive_utc())
    .bind(&current)
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?
    .rows_affected();
    if changed != 1 {
        return Err(ApiError::new(
            409,
            "POS_TERMINAL_INVALID_TRANSITION",
            "The POS terminal changed concurrently",
        ));
    }
    audit_tx(
        &mut tx,
        state,
        &actor,
        "POS_TERMINAL_STATUS_CHANGED",
        "POS_TERMINAL",
        &terminal_id.to_string(),
        Some(&merchant_id),
        json!({ "status": &current }),
        json!({ "status": &target, "reason": reason, "checklist": checklist }),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    let sql = format!(
        "SELECT {} FROM {} WHERE p.id = $1::uuid",
        crate::routes::admin_commerce::models::POS_TERMINAL_COLUMNS.join(", "),
        crate::routes::admin_commerce::models::POS_TERMINAL_FROM
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(terminal_id)
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
    let terminal = crate::routes::admin_commerce::models::PosTerminalRow::from_row(&row)?;
    Ok((StatusCode::OK, json!({ "posTerminal": terminal.to_json() })))
}

// ---------------------------------------------------------------- wallets

const WALLET_STATUS_ALLOWED: [&str; 3] = ["status", "reason", "checklist"];

async fn wallet_status(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Outcome {
    let wallet_ref = segment(request, 4);
    let wallet_id = uuid_param(&wallet_ref, "id")?;
    let body = read_body(request, payload).await?;
    let mut parsed = Body::parse(body, &WALLET_STATUS_ALLOWED);
    let target = parsed.enum_value("status", &["FROZEN", "ACTIVE"]);
    if target.is_none() && !parsed.has("status") {
        parsed.missing("status");
    }
    let reason = parsed.text("reason", Some(10), Some(500), true);
    if reason.is_none() && !parsed.has("reason") {
        parsed.missing("reason");
    }
    let checklist = parsed.string_array("checklist", 64, 10);
    let _ = parsed.finish()?;
    let target = target.unwrap_or_default();
    let reason = reason.unwrap_or_default();
    let checklist: Vec<String> = checklist_from_body(
        &json!({ "checklist": checklist.unwrap_or_default() }),
        "checklist",
    )
    .into_iter()
    .filter(|entry| WALLET_CHECKLIST.contains(&entry.as_str()))
    .collect();

    let actor = actor_from_request(principal, request)?;
    let wallet = sqlx::query(
        "SELECT id, merchant_id, currency::text AS currency, status::text AS status, gl_account_id \
         FROM wallets WHERE id = $1::uuid",
    )
    .bind(wallet_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| ApiError::new(404, "WALLET_NOT_FOUND", "The wallet does not exist"))?;
    let current = crate::routes::admin_commerce::common::text(&wallet, "status")?;
    let merchant_id = crate::routes::admin_commerce::common::uuid_text(&wallet, "merchant_id")?;
    let currency = crate::routes::admin_commerce::common::text(&wallet, "currency")?;

    if target == "FROZEN" {
        if current != "ACTIVE" {
            return Err(ApiError::new(
                409,
                "WALLET_INVALID_TRANSITION",
                "Only an active wallet can be frozen",
            )
            .with_details(json!({
                "currentStatus": &current,
                "requested": &target,
            })));
        }
        let mut tx = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let changed = sqlx::query(
            "UPDATE wallets SET status = 'FROZEN', updated_at = $2 \
             WHERE id = $1::uuid AND status = 'ACTIVE'",
        )
        .bind(wallet_id)
        .bind(now_ms().naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?
        .rows_affected();
        if changed != 1 {
            return Err(ApiError::new(
                409,
                "WALLET_INVALID_TRANSITION",
                "The wallet changed concurrently",
            )
            .with_details(json!({ "requested": &target })));
        }
        audit_tx(
            &mut tx,
            state,
            &actor,
            "WALLET_FROZEN",
            "WALLET",
            &wallet_id.to_string(),
            Some(&merchant_id),
            json!({ "status": "ACTIVE" }),
            json!({ "status": "FROZEN", "reason": reason, "checklist": checklist }),
            None,
        )
        .await?;
        tx.commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        return Ok((
            StatusCode::OK,
            json!({
                "wallet": {
                    "id": wallet_id,
                    "merchantId": merchant_id,
                    "currency": currency,
                    "status": "FROZEN",
                },
            }),
        ));
    }

    if current != "FROZEN" {
        return Err(ApiError::new(
            409,
            "WALLET_INVALID_TRANSITION",
            "Only a frozen wallet can be reactivated",
        )
        .with_details(json!({
            "currentStatus": &current,
            "requested": &target,
        })));
    }
    if let Some(pending) =
        has_pending_approval(&state.pools.main, "WALLET", &wallet_id.to_string()).await?
    {
        return Err(ApiError::new(
            409,
            "WALLET_APPROVAL_PENDING",
            "A wallet change is already awaiting a checker",
        )
        .with_details(json!({ "approvalRequestId": pending })));
    }
    let (approval_id, approval_state) = propose_change(
        state,
        &actor,
        "WALLET",
        &wallet_id.to_string(),
        &merchant_id,
        "WALLET_UNFREEZE",
        &reason,
        json!({ "fromStatus": &current, "toStatus": "ACTIVE", "checklist": checklist }),
    )
    .await?;
    Ok(approval_accepted(approval_id, &approval_state))
}

// ---------------------------------------------------------------- notifications

fn has_real_email(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.contains('@')
        && !value.ends_with("@pending.payment-gateway.local")
        && !value.ends_with("@invited.payment-gateway.local")
    {
        return Some(value.to_owned());
    }
    None
}

/// `maskAddress` (`lib/merchantOps.ts` / `lib/kybNotifications.ts`).
fn mask_address(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "merchant-contact".to_owned();
    };
    if let Some((local, domain)) = value.split_once('@') {
        let prefix: String = local.chars().take(2).collect();
        return format!("{prefix}***@{domain}");
    }
    let tail: String = value
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<char>>()
        .into_iter()
        .rev()
        .collect();
    format!("*******{tail}")
}

/// The notification recipient of a merchant.
struct Recipient {
    user_id: Option<Uuid>,
    address: Option<String>,
    email: Option<String>,
}

/// The merchant contact and its first active `MERCHANT_ADMIN` user.
async fn merchant_recipient(
    pool: &PgPool,
    merchant_id: &str,
) -> Result<Option<(Uuid, Recipient)>, ApiError> {
    let id = uuid_param(merchant_id, "merchantId")?;
    let merchant =
        sqlx::query("SELECT id, contact_email, contact_phone FROM merchants WHERE id = $1::uuid")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(crate::routes::common::database_error)?;
    let Some(merchant) = merchant else {
        return Ok(None);
    };
    let contact_email =
        crate::routes::admin_commerce::common::opt_text(&merchant, "contact_email")?;
    let contact_phone =
        crate::routes::admin_commerce::common::opt_text(&merchant, "contact_phone")?;
    let user = sqlx::query(
        "SELECT id, email, phone FROM users WHERE merchant_id = $1::uuid \
         AND role = 'MERCHANT_ADMIN' AND status = 'ACTIVE' \
         ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let (user_id, user_email, user_phone) = match &user {
        Some(row) => (
            Some(crate::routes::admin_commerce::common::uuid_text(row, "id")?),
            Some(crate::routes::admin_commerce::common::text(row, "email")?),
            crate::routes::admin_commerce::common::opt_text(row, "phone")?,
        ),
        None => (None, None, None),
    };
    let address = user_email
        .clone()
        .or_else(|| user_phone.clone())
        .or_else(|| contact_email.clone())
        .or(contact_phone);
    let email =
        has_real_email(user_email.as_deref()).or_else(|| has_real_email(contact_email.as_deref()));
    Ok(Some((
        id,
        Recipient {
            user_id: user_id.and_then(|value| Uuid::parse_str(&value).ok()),
            address,
            email,
        },
    )))
}

#[allow(clippy::too_many_arguments)]
async fn insert_notification(
    connection: &mut PgConnection,
    event_id: &str,
    recipient_user_id: Option<Uuid>,
    merchant_id: Uuid,
    template_code: &str,
    channel: &str,
    payload: Value,
    address_masked: &str,
    address_ciphertext: &str,
) -> Result<(), ApiError> {
    let id = pg_types::new_v7();
    let now = now_ms().naive_utc();
    sqlx::query(
        "INSERT INTO notifications (id, created_at, updated_at, event_id, recipient_user_id, \
          recipient_merchant_id, template_code, channel, lang, payload_json, status, attempts, \
          address_masked, address_ciphertext) \
         VALUES ($1::uuid, $2, $2, $3, $4::uuid, $5::uuid, $6, $7::\"NotificationChannel\", 'EN', \
                 $8::jsonb, 'QUEUED', 0, $9, $10) \
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(id)
    .bind(now)
    .bind(event_id)
    .bind(recipient_user_id)
    .bind(merchant_id)
    .bind(template_code)
    .bind(channel)
    .bind(payload)
    .bind(address_masked)
    .bind(address_ciphertext)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(())
}

async fn ensure_templates(
    connection: &mut PgConnection,
    rows: &[(&str, &str, &str, Option<&str>, &str)],
) -> Result<(), ApiError> {
    // One statement for every row (an insert per row before): the rows travel as JSON through
    // `jsonb_to_recordset` and the conflict clause is unchanged.
    let now = now_ms().naive_utc();
    let payload: Vec<Value> = rows
        .iter()
        .map(|(code, channel, lang, subject, body)| {
            json!({
                "id": pg_types::new_v7().to_string(),
                "code": code,
                "channel": channel,
                "lang": lang,
                "subject": subject,
                "body": body,
            })
        })
        .collect();
    sqlx::query(
        "INSERT INTO notification_templates (id, created_at, updated_at, code, channel, lang, \
          subject_template, body_template, confidentiality_class, version, active) \
         SELECT r.id, $2, $2, r.code, r.channel::\"NotificationChannel\", \
                r.lang::\"NotificationLang\", r.subject, r.body, 'MERCHANT', 1, TRUE \
           FROM jsonb_to_recordset($1::jsonb) AS r( \
                id uuid, code text, channel text, lang text, subject text, body text) \
         ON CONFLICT (code, channel, lang, version) DO NOTHING",
    )
    .bind(Value::Array(payload))
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(())
}

/// `queueMerchantLifecycleNotification` (`lib/merchantOps.ts:218`).
async fn queue_merchant_lifecycle_notification(
    pool: &PgPool,
    merchant_id: &str,
    code: &str,
    payload: Value,
    event_key: &str,
) {
    const TEMPLATES: [(&str, &str, &str); 3] = [
        (
            "MERCHANT_SUSPENDED",
            "Merchant account suspended",
            "Your merchant account is suspended. Please contact support for the next steps.",
        ),
        (
            "MERCHANT_REINSTATED",
            "Merchant account reinstated",
            "Your merchant account has been reinstated and is active again.",
        ),
        (
            "MERCHANT_CLOSED",
            "Merchant account closed",
            "Your merchant account has been closed. Please contact support if you need assistance.",
        ),
    ];
    // A notification failure must never fail the request that already committed (TS swallows it).
    let Ok(Some((merchant_key, recipient))) = merchant_recipient(pool, merchant_id).await else {
        return;
    };
    let Ok(mut connection) = pool.acquire().await else {
        return;
    };
    let lifecycle_rows: Vec<(&str, &str, &str, Option<&str>, &str)> = TEMPLATES
        .iter()
        .flat_map(|(template, subject, body)| {
            [
                (*template, "IN_APP", "EN", None, *body),
                (*template, "EMAIL", "EN", Some(*subject), *body),
            ]
        })
        .collect();
    if ensure_templates(&mut connection, &lifecycle_rows)
        .await
        .is_err()
    {
        return;
    }
    for channel in ["IN_APP", "EMAIL"] {
        let ciphertext = if channel == "EMAIL" {
            match recipient
                .email
                .as_deref()
                .and_then(encrypt_notification_address)
            {
                Some(value) => value,
                None => continue,
            }
        } else {
            String::new()
        };
        let event_id = format!("merchant:{event_key}:{channel}");
        let _ = insert_notification(
            &mut connection,
            &event_id,
            recipient.user_id,
            merchant_key,
            code,
            channel,
            payload.clone(),
            &mask_address(recipient.address.as_deref()),
            &ciphertext,
        )
        .await;
    }
}

fn encrypt_notification_address(email: &str) -> Option<String> {
    pg_crypto::vault::Vault::new(pg_crypto::vault::EnvironmentKeyResolver::from_process_env())
        .encrypt_secret(email, "notification-address")
        .ok()
}

/// The KYB templates (`lib/kybNotifications.ts:19`): five codes × two channels × two languages.
const KYB_TEMPLATES: [(&str, &str, &str, Option<&str>, &str); 20] = [
    (
        "KYB_DOC_EXPIRING",
        "IN_APP",
        "EN",
        None,
        "KYB document {{documentType}} expires on {{expiresOn}}. Upload a replacement before the expiry date.",
    ),
    (
        "KYB_DOC_EXPIRING",
        "EMAIL",
        "EN",
        Some("KYB document expiring: {{documentType}}"),
        "Your KYB document {{documentType}} expires on {{expiresOn}}. Please upload a replacement before the expiry date.",
    ),
    (
        "KYB_DOC_EXPIRING",
        "IN_APP",
        "AR",
        None,
        "تنتهي صلاحية وثيقة KYB من نوع {{documentType}} في {{expiresOn}}. يرجى رفع بديل قبل تاريخ الانتهاء.",
    ),
    (
        "KYB_DOC_EXPIRING",
        "EMAIL",
        "AR",
        Some("قرب انتهاء وثيقة KYB: {{documentType}}"),
        "تنتهي صلاحية وثيقة KYB من نوع {{documentType}} في {{expiresOn}}. يرجى رفع بديل قبل تاريخ الانتهاء.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "IN_APP",
        "EN",
        None,
        "A replacement is required for KYB document {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "EMAIL",
        "EN",
        Some("KYB replacement required: {{documentType}}"),
        "A replacement is required for KYB document {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "IN_APP",
        "AR",
        None,
        "مطلوب بديل لوثيقة KYB من نوع {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "EMAIL",
        "AR",
        Some("مطلوب بديل لوثيقة KYB: {{documentType}}"),
        "مطلوب بديل لوثيقة KYB من نوع {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "IN_APP",
        "EN",
        None,
        "Your replacement for KYB document {{documentType}} was received and is waiting for review.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "EMAIL",
        "EN",
        Some("KYB replacement received: {{documentType}}"),
        "Your replacement for KYB document {{documentType}} was received and is waiting for review.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "IN_APP",
        "AR",
        None,
        "تم استلام بديل وثيقة KYB من نوع {{documentType}} وهو بانتظار المراجعة.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "EMAIL",
        "AR",
        Some("تم استلام بديل وثيقة KYB: {{documentType}}"),
        "تم استلام بديل وثيقة KYB من نوع {{documentType}} وهو بانتظار المراجعة.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "IN_APP",
        "EN",
        None,
        "Periodic KYB re-verification is due for {{documentType}}. Please upload a current document.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "EMAIL",
        "EN",
        Some("Periodic KYB re-verification due"),
        "Periodic KYB re-verification is due for {{documentType}}. Please upload a current document.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "IN_APP",
        "AR",
        None,
        "حان موعد إعادة التحقق الدوري من KYB لوثيقة {{documentType}}. يرجى رفع وثيقة حديثة.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "EMAIL",
        "AR",
        Some("موعد إعادة التحقق الدوري من KYB"),
        "حان موعد إعادة التحقق الدوري من KYB لوثيقة {{documentType}}. يرجى رفع وثيقة حديثة.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "IN_APP",
        "EN",
        None,
        "Your account is suspended because a required KYB document expired. Contact support to restore access.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "EMAIL",
        "EN",
        Some("Account suspended: KYB document expired"),
        "Your account is suspended because a required KYB document expired. Contact support to restore access.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "IN_APP",
        "AR",
        None,
        "تم تعليق حسابك لانتهاء صلاحية وثيقة KYB مطلوبة. يرجى التواصل مع الدعم لاستعادة الوصول.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "EMAIL",
        "AR",
        Some("تم تعليق الحساب: انتهت صلاحية وثيقة KYB"),
        "تم تعليق حسابك لانتهاء صلاحية وثيقة KYB مطلوبة. يرجى التواصل مع الدعم لاستعادة الوصول.",
    ),
];

/// `queueKybNotification` (`lib/kybNotifications.ts:184`) for the default IN_APP + EMAIL channels.
async fn queue_kyb_notification(
    pool: &PgPool,
    merchant_id: &str,
    code: &str,
    payload: Value,
    event_key: &str,
) {
    let Ok(Some((merchant_key, recipient))) = merchant_recipient(pool, merchant_id).await else {
        return;
    };
    let Ok(mut connection) = pool.acquire().await else {
        return;
    };
    if ensure_templates(&mut connection, &KYB_TEMPLATES)
        .await
        .is_err()
    {
        return;
    }
    for channel in ["IN_APP", "EMAIL"] {
        let ciphertext = if channel == "EMAIL" {
            match recipient
                .email
                .as_deref()
                .and_then(encrypt_notification_address)
            {
                Some(value) => value,
                None => continue,
            }
        } else {
            String::new()
        };
        let event_id: String = format!("kyb:{event_key}:{channel}")
            .chars()
            .take(191)
            .collect();
        let _ = insert_notification(
            &mut connection,
            &event_id,
            recipient.user_id,
            merchant_key,
            code,
            channel,
            payload.clone(),
            &mask_address(recipient.address.as_deref()),
            &ciphertext,
        )
        .await;
    }
}

write_handler!(handle_descriptive, descriptive);
write_handler!(handle_propose_edit, propose_edit);
write_handler!(handle_suspend, suspend);
write_handler!(handle_reinstate, reinstate);
write_handler!(handle_close, close);
write_handler!(handle_withdraw, withdraw);
write_handler!(handle_owner_create, owner_create);
write_handler!(handle_owner_update, owner_update);
write_handler!(handle_owner_delete, owner_delete);
write_handler!(handle_revalidation_create, revalidation_create);
write_handler!(handle_application_patch, application_patch);
write_handler!(handle_token_revoke, token_revoke);
write_handler!(handle_payment_link_state, payment_link_state);
write_handler!(handle_pos_status, pos_status);
write_handler!(handle_wallet_status, wallet_status);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    async fn pool_or_skip() -> Option<sqlx::PgPool> {
        let url = std::env::var("DATABASE_URL").ok()?;
        sqlx::PgPool::connect(&url).await.ok()
    }

    #[tokio::test]
    async fn kyb_templates_are_seeded_in_one_statement() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        // A rolled-back transaction proves the insert path without touching the shared rows.
        let mut tx = pool.begin().await.expect("template tx");
        let codes: Vec<String> = KYB_TEMPLATES
            .iter()
            .map(|row| (*row.0).to_owned())
            .collect();
        sqlx::query("DELETE FROM notification_templates WHERE code = ANY($1)")
            .bind(&codes)
            .execute(&mut *tx)
            .await
            .expect("clear kyb templates");
        ensure_templates(&mut tx, &KYB_TEMPLATES)
            .await
            .expect("seed kyb templates");
        // A second call must insert nothing (the conflict clause is unchanged).
        ensure_templates(&mut tx, &KYB_TEMPLATES)
            .await
            .expect("reseed kyb templates");
        for (code, channel, lang, subject, body) in KYB_TEMPLATES {
            let row: Option<(String, Option<String>, String, String, bool)> = sqlx::query_as(
                "SELECT lang::text, subject_template, body_template, confidentiality_class::text,
                        active
                   FROM notification_templates
                  WHERE code = $1 AND channel = $2::\"NotificationChannel\"
                    AND lang = $3::\"NotificationLang\" AND version = 1",
            )
            .bind(code)
            .bind(channel)
            .bind(lang)
            .fetch_optional(&mut *tx)
            .await
            .expect("template row");
            let (db_lang, db_subject, db_body, db_class, active) =
                row.unwrap_or_else(|| panic!("missing {code}/{channel}/{lang}"));
            assert_eq!(db_lang, lang, "{code}/{channel} lang");
            assert_eq!(db_subject.as_deref(), subject, "{code}/{channel} subject");
            assert_eq!(db_body, body, "{code}/{channel} body");
            assert_eq!(db_class, "MERCHANT", "{code}/{channel} class");
            assert!(active, "{code}/{channel} active");
        }
        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM notification_templates WHERE code = ANY($1)",
        )
        .bind(&codes)
        .fetch_one(&mut *tx)
        .await
        .expect("kyb template count");
        assert_eq!(seeded, 20, "five codes x two channels x two languages");
        tx.rollback().await.expect("template rollback");
    }

    #[test]
    fn every_route_is_an_admin_staff_session_with_a_json_body() {
        let routes = routes();
        assert_eq!(routes.len(), 15);
        let mut keys: Vec<String> = routes.iter().map(MountedRoute::key).collect();
        keys.sort();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count, "route keys must be unique");
        for route in &routes {
            assert_eq!(route.policy.channel, Channel::Admin);
            assert_eq!(route.policy.authn, Authn::Session);
            assert_eq!(
                route.policy.body,
                BodyRule::Json {
                    limit: JSON_BODY_LIMIT
                }
            );
            assert_eq!(route.guard, PrincipalGuard::Staff);
            assert!(!route.policy.authorities.is_empty());
            assert!(route
                .policy
                .ts_origin
                .starts_with("core-back/api/internal/admin"));
        }
    }

    #[test]
    fn owner_routes_accept_kyb_or_merchant_write() {
        let routes = routes();
        for path in [
            "/internal/admin/merchants/:id/beneficial-owners",
            "/internal/admin/merchants/:id/beneficial-owners/:ownerId",
            "/internal/admin/merchants/:id/revalidations",
        ] {
            let route = routes
                .iter()
                .find(|route| route.policy.path == path)
                .unwrap_or_else(|| panic!("{path} is not mounted"));
            assert_eq!(
                route.policy.authorities,
                vec!["kyb:write".to_owned(), "merchant:write".to_owned()]
            );
        }
        for path in [
            "/internal/admin/wallets/:id/status",
            "/internal/admin/pos-terminals/:id/status",
            "/internal/admin/payment-links/:id/state",
            "/internal/admin/applications/:id",
            "/internal/admin/applications/:id/tokens/:tokenId/revoke",
        ] {
            let route = routes
                .iter()
                .find(|route| route.policy.path == path)
                .unwrap_or_else(|| panic!("{path} is not mounted"));
            assert_eq!(route.policy.authorities, vec!["merchant:write".to_owned()]);
        }
    }

    #[test]
    fn merchant_versions_default_to_one_and_reject_conflicts() {
        assert_eq!(merchant_version(None), 1);
        assert_eq!(merchant_version(Some(0)), 1);
        assert_eq!(merchant_version(Some(4)), 4);
        assert!(assert_merchant_version(4, None).is_ok());
        assert!(assert_merchant_version(4, Some(4)).is_ok());
        let conflict = assert_merchant_version(4, Some(3)).expect_err("conflict");
        assert_eq!(conflict.status, 409);
        assert_eq!(conflict.code, "MERCHANT_VERSION_CONFLICT");
        assert_eq!(conflict.details.expect("details")["current"], json!(4));
        let invalid = assert_merchant_version(4, Some(0)).expect_err("invalid");
        assert_eq!(invalid.status, 400);
        assert_eq!(invalid.code, "MERCHANT_BASE_VERSION_INVALID");
    }

    #[test]
    fn lifecycle_reason_codes_are_closed_lists() {
        assert_eq!(MERCHANT_SUSPENSION_REASON_CODES.len(), 6);
        assert_eq!(MERCHANT_CLOSE_REASON_CODES.len(), 4);
        let mut body = Body::parse(
            Some(json!({ "reasonCode": "NOT_A_REASON" })),
            &["reasonCode"],
        );
        assert!(body
            .enum_value("reasonCode", &MERCHANT_SUSPENSION_REASON_CODES)
            .is_none());
        let error = body.finish().expect_err("invalid value");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        assert_eq!(
            error.details.expect("details")[0]["code"],
            json!("invalid_value")
        );

        assert!(assert_merchant_suspendable("ACTIVE").is_ok());
        assert_eq!(
            assert_merchant_suspendable("SUSPENDED")
                .expect_err("not suspendable")
                .code,
            "MERCHANT_NOT_SUSPENDABLE"
        );
        assert!(assert_merchant_reinstatable("SUSPENDED").is_ok());
        assert_eq!(
            assert_merchant_reinstatable("ACTIVE")
                .expect_err("not reinstatable")
                .code,
            "MERCHANT_NOT_REINSTATABLE"
        );
        assert!(assert_merchant_closable("ACTIVE").is_ok());
        assert!(assert_merchant_closable("SUSPENDED").is_ok());
        assert_eq!(
            assert_merchant_closable("PENDING")
                .expect_err("not closable")
                .code,
            "MERCHANT_NOT_CLOSABLE"
        );
    }

    #[test]
    fn patch_fields_use_the_top_level_segment_and_reject_nesting() {
        assert_eq!(
            top_level_merchant_field("/payoutBankDetailsJson").as_deref(),
            Some("payoutBankDetailsJson")
        );
        assert_eq!(
            top_level_merchant_field("/a~1b~0c").as_deref(),
            Some("a/b~c")
        );
        assert_eq!(top_level_merchant_field("legalName"), None);
        assert_eq!(top_level_merchant_field("/"), None);

        let operations = merchant_patch_operations(Some(&json!([
            { "op": "replace", "path": "/legalName", "value": "Acme" },
            { "op": "add", "path": "/taxId", "value": "T-1" }
        ])))
        .expect("operations");
        assert_eq!(operations.len(), 2);
        assert!(assert_merchant_patch_fields(&operations, &MERCHANT_SENSITIVE_FIELDS).is_ok());
        let forbidden =
            assert_merchant_patch_fields(&operations, &["tradeName"]).expect_err("forbidden");
        assert_eq!(forbidden.code, "MERCHANT_PATCH_FIELD_FORBIDDEN");
        assert_eq!(
            forbidden.details.expect("details")["fields"],
            json!(["legalName", "taxId"])
        );

        let nested = merchant_patch_operations(Some(&json!([
            { "op": "replace", "path": "/payoutBankDetailsJson/iban", "value": "LY00" }
        ])))
        .expect("operations");
        let error =
            assert_merchant_patch_fields(&nested, &MERCHANT_SENSITIVE_FIELDS).expect_err("nested");
        assert_eq!(error.code, "MERCHANT_PATCH_NESTED_PATH");

        let invalid = merchant_patch_operations(Some(&json!([{ "op": "replace" }])))
            .expect_err("invalid operation");
        assert_eq!(invalid.code, "MERCHANT_PATCH_INVALID");
        let not_array =
            merchant_patch_operations(Some(&json!({ "patch": 3 }))).expect_err("not an array");
        assert_eq!(not_array.code, "MERCHANT_PATCH_INVALID");
    }

    #[test]
    fn change_values_match_json_stringify() {
        assert_eq!(stringify_text(Some("Acme")), "Acme");
        assert_eq!(stringify_text(None), "null");
        let at = chrono::NaiveDate::from_ymd_opt(2026, 1, 2)
            .and_then(|date| date.and_hms_milli_opt(3, 4, 5, 600))
            .expect("date");
        assert_eq!(stringify_date(Some(at)), "\"2026-01-02T03:04:05.600Z\"");
        assert_eq!(stringify_date(None), "null");
    }

    #[test]
    fn redirect_domains_normalise_to_a_hostname_or_https_origin() {
        assert_eq!(
            normalize_redirect_domain(" Example.COM ").expect("hostname"),
            "example.com"
        );
        assert_eq!(
            normalize_redirect_domain("https://Checkout.Example.com:443/").expect("origin"),
            "https://checkout.example.com"
        );
        assert_eq!(
            normalize_redirect_domain("localhost").expect("localhost"),
            "localhost"
        );
        for invalid in [
            "http://example.com",
            "https://user@example.com",
            "https://example.com/path",
            "https://example.com?x=1",
            "https://example.com#f",
            "not a domain",
            "example",
        ] {
            let error = normalize_redirect_domain(invalid).expect_err(invalid);
            assert_eq!(error.status, 400, "{invalid}");
            assert_eq!(error.code, "REDIRECT_DOMAIN_INVALID", "{invalid}");
        }
    }

    #[test]
    fn ownership_limit_uses_two_decimals() {
        assert!(assert_ownership_within_limit(Decimal::from(100), None).is_ok());
        assert!(assert_ownership_within_limit(
            Decimal::new(6_000, 2),
            Some(&Decimal::new(4_000, 2))
        )
        .is_ok());
        let error =
            assert_ownership_within_limit(Decimal::new(6_000, 2), Some(&Decimal::new(5_000, 2)))
                .expect_err("over 100");
        assert_eq!(error.code, "OWNERSHIP_PERCENT_EXCEEDED");
        let details = error.details.expect("details");
        assert_eq!(details["otherOwnersPercent"], json!("60.00"));
        assert_eq!(details["requestedPercent"], json!("50.00"));
    }

    #[test]
    fn owner_patterns_match_the_ts_schemas() {
        assert!(is_owner_date("1990-02-28"));
        assert!(!is_owner_date("1990-2-28"));
        assert!(!is_owner_date("28/02/1990"));
        assert!(is_owner_percent("100"));
        assert!(is_owner_percent("12.5"));
        assert!(is_owner_percent("12.55"));
        assert!(!is_owner_percent("12.555"));
        assert!(!is_owner_percent("1234"));
        assert!(!is_owner_percent(".5"));
        assert!(is_email("ops@example.com"));
        assert!(!is_email("ops@example"));
        assert!(!is_email("no-at-sign"));
        assert!(!is_email(".dot@example.com"));
    }

    #[test]
    fn national_id_hash_normalises_before_hashing() {
        let expected = pg_crypto::sha256_hex(b"kyb-national-id:AB123456");
        assert_eq!(national_id_hash(" ab 123-456 "), expected);
    }

    #[test]
    fn strict_bodies_reject_unknown_keys_and_missing_objects() {
        let body = Body::parse(Some(json!({ "reason": "x", "extra": 1 })), &["reason"]);
        let error = body.finish().expect_err("unknown key");
        assert_eq!(error.code, "INVALID_BODY");
        let details = error.details.expect("details");
        assert_eq!(details[0]["code"], json!("unrecognized_keys"));
        assert_eq!(details[0]["keys"], json!(["extra"]));

        let body = Body::parse(None, &["reason"]);
        let error = body.finish().expect_err("missing body");
        assert_eq!(
            error.details.expect("details")[0]["code"],
            json!("invalid_type")
        );
    }

    #[test]
    fn reasons_are_trimmed_then_length_checked() {
        let mut body = Body::parse(Some(json!({ "reason": "  too short  " })), &["reason"]);
        assert!(body.text("reason", Some(10), Some(500), true).is_none());
        assert!(!body.issues.is_empty());

        let mut body = Body::parse(Some(json!({ "reason": "  0123456789  " })), &["reason"]);
        assert_eq!(
            body.text("reason", Some(10), Some(500), true).as_deref(),
            Some("0123456789")
        );
        assert!(body.finish().is_ok());
    }

    #[test]
    fn checklist_arrays_keep_the_ts_filtering() {
        let mut body = Body::parse(
            Some(json!({ "checklist": ["WALLET_SCOPE_VERIFIED", "SOMETHING_ELSE"] })),
            &["checklist"],
        );
        let items = body.string_array("checklist", 64, 10).expect("items");
        assert!(body.finish().is_ok());
        let filtered: Vec<String> =
            checklist_from_body(&json!({ "checklist": items }), "checklist")
                .into_iter()
                .filter(|entry| WALLET_CHECKLIST.contains(&entry.as_str()))
                .collect();
        assert_eq!(filtered, vec!["WALLET_SCOPE_VERIFIED".to_owned()]);
        assert!(WALLET_CHECKLIST.contains(&filtered[0].as_str()));
    }

    #[test]
    fn patch_arrays_require_objects_with_short_keys() {
        let mut body = Body::parse(
            Some(json!({ "patch": [{ "op": "replace", "path": "/legalName" }] })),
            &["patch"],
        );
        assert!(body.patch_array("patch", 200).is_some());
        assert!(body.finish().is_ok());

        let mut body = Body::parse(Some(json!({ "patch": [] })), &["patch"]);
        assert!(body.patch_array("patch", 200).is_none());
        assert!(!body.issues.is_empty());

        let mut body = Body::parse(Some(json!({ "patch": ["nope"] })), &["patch"]);
        assert!(body.patch_array("patch", 200).is_none());
        assert!(!body.issues.is_empty());
    }

    #[test]
    fn kyb_templates_cover_five_codes_in_both_channels_and_languages() {
        assert_eq!(KYB_TEMPLATES.len(), 20);
        let mut seen: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
        for (code, channel, lang, _, _) in KYB_TEMPLATES {
            assert!(seen.insert((code, channel, lang)));
        }
        assert_eq!(seen.len(), 20);
    }

    #[test]
    fn notification_addresses_are_masked_like_the_ts_helper() {
        assert_eq!(mask_address(Some("ops@example.com")), "op***@example.com");
        assert_eq!(mask_address(Some("0912345678")), "*******5678");
        assert_eq!(mask_address(None), "merchant-contact");
        assert_eq!(
            has_real_email(Some("ops@example.com")).as_deref(),
            Some("ops@example.com")
        );
        assert!(has_real_email(Some("dev@invited.payment-gateway.local")).is_none());
        assert!(has_real_email(Some("dev@pending.payment-gateway.local")).is_none());
        assert!(has_real_email(None).is_none());
    }

    #[test]
    fn money2_rounds_half_up_and_normalises_zero() {
        assert_eq!(money2(Decimal::new(6_000, 2)), "60.00");
        assert_eq!(money2(Decimal::ZERO), "0.00");
        assert_eq!(money2(Decimal::new(1_005, 3)), "1.01");
    }
}
