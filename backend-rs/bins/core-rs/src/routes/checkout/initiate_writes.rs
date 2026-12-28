//! `POST /internal/checkout/pay/:linkKey/initiate` — create (or replay) a payment attempt.
//!
//! Port of `core-back/api/internal/checkout.ts:1285-1529` plus every helper it calls:
//! `loadLink`, `ensureLinkUsable` (`assertPlaneMatchesLink` + `assertCommerceActive`),
//! `visibleRailsFor`, `validateRailFields`, `buildBreakdown`/`gatewayFeeForRoute`,
//! `fingerprint`, the customer extractors, `maskedCustomerFields`, `buildClientAction`,
//! `toClientActionPayload` and `PLATFORM_TTL_CEILINGS`.
//!
//! The handler order is the TS order, because the first failing check decides the status the
//! payer sees:
//!
//! 1. `:linkKey` (6..64, `[A-Za-z0-9_-]`) and the `.strict()` initiate body, both with zod's
//!    issue list (`{path, code, message}`, every issue at once, unknown keys last);
//! 2. `loadLink` → `404 PAYMENT_LINK_NOT_FOUND`;
//! 3. `ensureLinkUsable` → `PENDING`, not expired, same execution plane, commerce `ACTIVE`;
//! 4. an existing `(link, idempotencyKey)` attempt → `201` replay with `clientAction: null`;
//! 5. environment + rail catalog + visible rails → `404 RAIL_NOT_AVAILABLE` /
//!    `409 NO_ELIGIBLE_ROUTE`;
//! 6. gateway live version → `409 GATEWAY_VERSION_NOT_LIVE`, rail/profile →
//!    `409 RAIL_CONFIGURATION_INCOMPLETE`;
//! 7. the rail-field descriptors against `formData` **before** the guard or any gateway call;
//! 8. TTL = `min(platform ceiling by collectionMode, gateway sessionTtlSeconds)`, a 24 h grace
//!    and a 5 s next check;
//! 9. the customer facts, the masked fields and the SHA-256 fingerprint;
//! 10. `buildBreakdown` + the route cost-model gateway fee + the credential-set settlement target;
//! 11. the attempt-creation guard in one transaction (velocity/AML/watch-list, slot reservation
//!     and the `BLOCKED`/`HOLD` decision). A concurrent create that wins the
//!     `(link_id, idempotency_key)` unique constraint is served as the replay of the winner;
//! 12. `x-pg-min-lsn`/`x-pg-lsn` from the guard transaction's commit LSN;
//! 13. `BLOCK` → `403` (`409` for `PAYMENT_IN_PROGRESS`) with the customer message code only;
//!     `HOLD` continues (only the verified capture diverts to `AML_HOLD`);
//! 14. the engine `initiate` with `slotReserved` from the guard, then the TS `201` body
//!     `{attemptId, reference, status, hold?, clientAction}`.
//!
//! Policy: `Channel::Checkout`, `Authn::None` (the router-level `mtlsGuard` is the only TS
//! guard), `RateClass::Public` (the TS pay limiter lives on the checkout edge) and the
//! inventory's 1 MB JSON body.
//!
//! ## Parity notes
//!
//! - **Money:** `rust_decimal::Decimal` throughout; the commission is the shared
//!   `checkout::pay::build_breakdown` (computed once, rounded once) and the gateway fee is the
//!   route cost model rounded once half-up to 4 dp, exactly `gatewayFeeForRoute`.
//! - **Customer facts:** `fingerprint` filters null **and empty** parts and joins with `|`
//!   (`authDoubleCheck.ts:462`); the masked fields drop the PAN-class keys and keep the last four
//!   characters; the IP is `x-real-client-ip` when it parses as an IP (a malformed value falls back
//!   to the peer address, `edgeReportedClientIp`).
//! - **Block vs hold:** the payer only ever sees `decision.customerMessageCode`; the screening,
//!   velocity and AML reasons stay in the guard audit/case records (§20).
//! - **LSN:** both headers carry the guard transaction's commit position
//!   (`pg_current_wal_flush_lsn()` after commit, the in-transaction `pg_current_wal_lsn()` when
//!   the post-commit probe fails — `uowAdapter.ts` semantics). The TS transaction wrapper is
//!   replaced by an equivalent local transaction because the guard joins the caller's connection.
//! - **Rail-field validation:** delegated to `pg_guard::form::validate_rail_fields` (the guard
//!   crate owns the TS `validateRailFields`, including the Luhn checksum and the wallet-type
//!   allow-list). This module only loads the raw descriptors in `orderIndex` order.
//! - **`railCode`/`fee`:** part of the TS `buildClientAction` payload but read by no branch; they
//!   are not carried into the Rust fallback action.
//! - **Widget/redirect reads:** the TS handler passes `urlSourceOutput: ""` into the fallback
//!   action, so the redirect URL is always empty there and `form_fields` is always `{}`; both
//!   quirks are reproduced deliberately.
//! - **Request body:** JSON follows `express.json({ limit: "1mb" })` (strict object/array start,
//!   empty body `{}`). `express.urlencoded({ extended: true })` is read as flat `name=value`
//!   pairs, like the other core write routes; the `qs` bracket syntax (`a[b]=c`, `a[]=1`) is not
//!   expanded, and an oversize body answers the shared `413 PAYLOAD_TOO_LARGE` where TS would let
//!   body-parser's `entity.too.large` become a `500 SERVER_ERROR`.
//!
//! ## Integration points with the parallel guard crate
//!
//! `pg_guard::pipeline::run_guard(conn, &GuardInput)` is expected to join the caller's
//! transaction and to return a decision whose fields are `attempt_id` (a UUID-like value with
//! `to_string`), `reference: Option<String>`, `outcome` (a `Debug` value whose name is the TS
//! `ALLOW|FLAG|HOLD|CASE_ONLY|BLOCK` wire name), `customer_message_code: String` and
//! `slot_reserved: bool`. `pg_guard::form::RailField` is expected to carry
//! `key`, `field_type`, `checksum`, `regex`, `min_length`, `max_length`, `options_json` and
//! `required`. Any difference is a rename, not a behaviour change: fix it at the two construction
//! sites marked `INTEGRATION POINT` below.

#![forbid(unsafe_code)]

use chrono::{Duration, NaiveDateTime, Utc};
use ntex::http::header::CONTENT_TYPE;
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_domain_auth::Principal;
use pg_flow_engine::engine::InitiateOptions;
use pg_flow_engine::error::EngineError;
use pg_flow_engine::ports::Attempt;
use pg_guard::pipeline::{
    run_guard, GuardAmounts, GuardCustomer, GuardCustomerFields, GuardInput, PinnedRoute,
};
use pg_http::limits::json_limit_for;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, RateClass};
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::visible_rails::{self, VisibleInput};
use crate::http;
use crate::routes::common::database_error;
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// The TS path template (`checkoutInternalRouter.post`).
const INITIATE_PATH: &str = "/internal/checkout/pay/:linkKey/initiate";
/// The exact TS location so the parity harness can diff behaviour.
const INITIATE_TS_ORIGIN: &str = "core-back/api/internal/checkout.ts:1285";

/// `PLATFORM_TTL_CEILINGS` (`checkout.ts:28`).
const PLATFORM_TTL_CEILINGS: [(&str, i64); 9] = [
    ("OTP_PULL", 1_200),
    ("REDIRECT", 1_800),
    ("QR_DISPLAY", 900),
    ("PUSH_APPROVAL", 900),
    ("PAY_CODE", 900),
    ("DEEP_LINK", 900),
    ("EMBEDDED", 1_800),
    ("HYBRID", 1_200),
    ("MANUAL", 86_400),
];

/// `PLATFORM_TTL_CEILINGS[mode] ?? 1200`.
const DEFAULT_TTL_CEILING_SECONDS: i64 = 1_200;
/// `24 * 60 * 60 * 1000` — the capture grace window.
const GRACE_SECONDS: i64 = 24 * 60 * 60;
/// `Date.now() + 5000` — the first poll of a pending payment.
const NEXT_CHECK_SECONDS: i64 = 5;

/// `MONEY_SCALE` (`checkout.ts:520`).
const MONEY_SCALE: u32 = 4;

/// The PAN-class form keys that are never persisted (`checkout.ts:872`).
const SENSITIVE_FORM_FIELDS: [&str; 8] = [
    "pan",
    "card_number",
    "cardnumber",
    "cvv",
    "cvc",
    "expiry",
    "exp_month",
    "exp_year",
];

/// `^[A-Za-z0-9_-]+$` (`linkParamsSchema`, `railCode`, `subMode`).
const TOKEN_PATTERN: &str = "^[A-Za-z0-9_-]+$";
/// `^[A-Za-z0-9_.:-]+$` (`idempotencyKey`).
const IDEMPOTENCY_PATTERN: &str = "^[A-Za-z0-9_.:-]+$";

/// The customer alias lists of `customerPhoneOf`/`customerCardAliasOf`/`customerNameOf`/
/// `customerWalletOf`.
const CUSTOMER_PHONE_KEYS: [&str; 4] = ["phone", "customer_mobile", "mobile", "customer_phone"];
const CUSTOMER_CARD_ALIAS_KEYS: [&str; 4] = ["card_alias", "cardAlias", "card_bin", "bin"];
const CUSTOMER_NAME_KEYS: [&str; 3] = ["name", "customer_name", "full_name"];
const CUSTOMER_WALLET_KEYS: [&str; 2] = ["wallet_id", "walletId"];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![mounted(
        "POST",
        INITIATE_PATH,
        INITIATE_TS_ORIGIN,
        initiate_handler,
    )]
}

fn mounted(method: &str, path: &str, ts_origin: &str, handler: CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Checkout, Authn::None, ts_origin)
            .rate_class(RateClass::Public)
            .body(BodyRule::Json {
                limit: pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::None,
    }
}

// ---- handler -------------------------------------------------------------------------------

/// `POST /internal/checkout/pay/:linkKey/initiate`.
///
/// Port of `core-back/api/internal/checkout.ts:1285`.
fn initiate_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match initiate_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn initiate_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    // 1. Params and body.
    let link_key =
        super::link_key_parameter(super::path_param(INITIATE_PATH, request.path(), "linkKey"))?;
    let body = read_body(request, payload).await?;
    let mut parsed = parse_initiate_body(body.as_ref())?;

    // 2-3. `loadLink` and `ensureLinkUsable` (state, expiry, plane, commerce gates).
    let link = load_initiate_link(&state.pools.main, &link_key)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                404,
                "PAYMENT_LINK_NOT_FOUND",
                "The payment link does not exist",
            )
        })?;
    ensure_link_usable(state, &link)?;

    // 4. Replay of an existing `(link, idempotencyKey)` attempt.
    if let Some(existing) =
        find_attempt_by_idempotency(&state.pools.main, link.id, &parsed.idempotency_key).await?
    {
        return Ok(json_with_lsn(
            StatusCode::CREATED,
            &replay_body(&existing),
            None,
        ));
    }

    // `assertPlaneMatchesLink` runs a second time in TS (already covered by `ensureLinkUsable`).

    // 5. Execute environment, catalog and the visible rails of this link.
    let env = state.config.execution_plane.as_str();
    let now = Utc::now();
    let metadata = visible_rails::load_metadata(&state.pools.main).await?;
    let processed = if metadata.rail_has_daily_cap(&parsed.rail_code) {
        Some(
            visible_rails::load_daily_processed(&state.pools.main, now, &metadata.gateway_timezone)
                .await?,
        )
    } else {
        None
    };
    let catalog = visible_rails::catalog_from_metadata(&metadata, processed.as_deref());
    let visible = visible_rails::resolve(
        &VisibleInput {
            application_id: link.link.application_id,
            merchant_id: link.link.merchant_id,
            risk_tier: &link.link.merchant_risk_tier,
            application_rail_whitelist: link.link.application_rail_whitelist.as_ref(),
            amount: link.link.amount,
            currency: &link.link.currency,
            link_rail_whitelist: link.link.rail_whitelist.as_ref(),
            canary_key: &link.link.key,
            environment: env,
        },
        &catalog,
        &metadata.routing_policy,
        now,
    );
    let visible_rail = visible
        .rails
        .iter()
        .find(|entry| entry.rail.code == parsed.rail_code)
        .ok_or_else(|| {
            ApiError::new(
                404,
                "RAIL_NOT_AVAILABLE",
                "The requested rail is not available for this payment link",
            )
        })?;
    let ranked = visible_rail.routes.first().ok_or_else(|| {
        ApiError::new(
            409,
            "NO_ELIGIBLE_ROUTE",
            "No eligible route is configured for the requested rail",
        )
    })?;
    let route = &ranked.route;
    let credential_set = &ranked.credential_set;

    // 6. The pinned configuration must be complete before a slot is reserved.
    let gateway_version_id = metadata
        .active_gateway_versions
        .get(&route.gateway_id)
        .copied()
        .ok_or_else(|| {
            ApiError::new(
                409,
                "GATEWAY_VERSION_NOT_LIVE",
                "The selected gateway has no live configuration version",
            )
        })?;
    let gateway_ttl = metadata
        .gateway_session_ttls
        .get(&gateway_version_id)
        .copied();
    if env == "LIVE" {
        assert_live_route_not_pinned_to_sandbox(
            &state.pools.main,
            state.checkout.policy_context(),
            gateway_version_id,
        )
        .await?;
    }
    let collection_mode = visible_rail.rail.collection_mode.clone().ok_or_else(|| {
        ApiError::new(
            409,
            "RAIL_CONFIGURATION_INCOMPLETE",
            "The rail configuration is incomplete",
        )
    })?;
    let profile = super::pay::ProfileFees::from(&visible_rail.commission_profile);

    // 7. The customer form is validated against the rail's own descriptors before the guard
    //    runs or the gateway is contacted (design §7.3/§10, edge cases 131 and 138).
    validate_rail_form(&metadata, visible_rail.rail.id, &mut parsed.form_data)?;

    // 8. TTL and the two deadlines. TS reads the clock once per field.
    let mode = Some(collection_mode);
    let ttl_seconds = ttl_seconds(mode.as_deref(), gateway_ttl);
    let expires_at = Utc::now() + Duration::seconds(ttl_seconds);
    let grace_expires_at = Utc::now() + Duration::seconds(GRACE_SECONDS);
    let next_check_at = Utc::now() + Duration::seconds(NEXT_CHECK_SECONDS);

    // 9. Customer facts. `crate::http::client_ip` enforces the S-SEC-05 mTLS trust anchor.
    let client_ip = crate::http::client_ip(request);
    let user_agent = request
        .headers()
        .get("x-client-user-agent")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let link_id = link.id.to_string();
    let customer_fingerprint = fingerprint(&[
        client_ip.as_deref(),
        user_agent.as_deref(),
        Some(link_id.as_str()),
    ]);

    // 10. The pinned amounts and the settlement target.
    let breakdown = super::pay::build_breakdown(&link.link, &profile);
    let breakdown_json = breakdown.api_json();
    let total_charged = breakdown_json
        .get("totalCharged")
        .and_then(Value::as_str)
        .unwrap_or("0.0000")
        .to_owned();
    let gateway_fee = gateway_fee_for_route(
        &route.cost_model,
        Decimal::from_str_exact(&total_charged).unwrap_or_default(),
    );
    let settlement_target = credential_set.settlement_target.clone();

    // 11. The attempt-creation guard owns the transaction that reserves the slot
    //     (design §9.1 rule 2). INTEGRATION POINT: the guard joins our connection.
    //
    // `useless_conversion` is allowed for this literal: every `.into()` either converts an id or
    // an owned string to the guard crate's field type, or is the identity when the guard declared
    // exactly the type produced here (see the module's integration note).
    #[allow(clippy::useless_conversion)]
    let guard_input = GuardInput {
        link_key: link_key.clone().into(),
        rail_code: parsed.rail_code.clone().into(),
        application_id: link.link.application_id.into(),
        merchant_id: link.link.merchant_id.into(),
        env: env.to_owned().into(),
        channel: "WEB".to_owned().into(),
        mode: mode.clone(),
        sub_mode: parsed.sub_mode.clone(),
        customer: GuardCustomer {
            phone: customer_phone_of(&parsed.form_data),
            ip: client_ip.clone(),
            card_alias: customer_card_alias_of(&parsed.form_data),
            device_fingerprint: Some(customer_fingerprint.clone()),
            wallet_id: customer_wallet_of(&parsed.form_data),
            name: customer_name_of(&parsed.form_data),
        },
        idempotency_key: Some(parsed.idempotency_key.clone()),
        client_ip: client_ip.clone(),
        user_agent: user_agent.clone(),
        requested_by_user_id: None,
        pinned_route: Some(PinnedRoute {
            rail_id: visible_rail.rail.id.into(),
            route_id: route.id.into(),
            credential_set_id: credential_set.id.into(),
            gateway_version_id: gateway_version_id.into(),
            commission_profile_id: visible_rail.commission_profile.id.into(),
            settlement_target: settlement_target
                .clone()
                .unwrap_or_else(|| "PLATFORM_CLEARING".to_owned()),
            gateway_id: route.gateway_id.into(),
            mode: mode.clone(),
        }),
        amounts: Some(GuardAmounts {
            surcharge_amount: json_string_at(&breakdown_json, "payerSurcharge"),
            total_charged_amount: Some(total_charged.clone()),
            platform_commission_amount: json_string_at(&breakdown_json, "commission"),
            net_merchant_amount: json_string_at(&breakdown_json, "merchantCredited"),
            gateway_fee_amount: Some(gateway_fee.clone()),
        }),
        customer_fields: Some(GuardCustomerFields {
            fingerprint: customer_fingerprint.clone().into(),
            fields: masked_customer_fields(&parsed.form_data).into(),
        }),
        expires_at: expires_at.into(),
        grace_expires_at: grace_expires_at.into(),
        next_check_at: next_check_at.into(),
        start_initiating: true,
        skip_replay_precheck: true,
    };

    let (decision, commit_lsn) = match run_guard_with_replay(
        &state.pools.main,
        &guard_input,
        link.id,
        &parsed.idempotency_key,
    )
    .await?
    {
        GuardRun::Replayed(existing) => {
            return Ok(json_with_lsn(
                StatusCode::CREATED,
                &replay_body(&existing),
                flushed_lsn(&state.pools.main).await,
            ));
        }
        GuardRun::Decided(decision, lsn) => (decision, lsn),
    };

    // 12-13. The read-your-writes headers, then the BLOCK refusal. The payer sees the generic
    //        message code only: the AML / velocity / watch-list reasons stay in the guard audit
    //        and case records (design §20).
    if decision.blocked {
        if decision.customer_message_code == "PAYMENT_IN_PROGRESS" {
            let slot_state = sqlx::query(
                "SELECT state::text AS state, infinite_use, use_count, confirmed_count, active_locked_count
                   FROM payment_links WHERE id = $1",
            )
            .bind(link.id)
            .fetch_optional(&state.pools.main)
            .await
            .ok()
            .flatten();
            let (code, message, details) = if let Some(row) = slot_state {
                let state_text: String = row.try_get("state").unwrap_or_default();
                let infinite: bool = row.try_get("infinite_use").unwrap_or(false);
                let use_count: i32 = row.try_get("use_count").unwrap_or(1).max(0);
                let confirmed: i32 = row.try_get("confirmed_count").unwrap_or(0).max(0);
                let locked: i32 = row.try_get("active_locked_count").unwrap_or(0).max(0);
                let unknown_count = if locked > 0 {
                    super::count_unknown_attempts(&state.pools.main, link.id)
                        .await
                        .unwrap_or(0)
                } else {
                    0
                };
                if state_text == "COMPLETED" || (!infinite && confirmed >= use_count) {
                    (
                        "PAYMENT_LINK_COMPLETED",
                        "This payment link has already been paid",
                        json!({
                            "reason": "LINK_COMPLETED",
                            "useCount": use_count,
                            "confirmedCount": confirmed,
                            "activeLockedCount": locked,
                            "unknownCount": unknown_count,
                        }),
                    )
                } else {
                    let reason = if unknown_count > 0 {
                        "UNKNOWN_IN_PROGRESS"
                    } else if confirmed > 0 && locked > 0 {
                        "LINK_SLOTS_IN_PROGRESS"
                    } else {
                        "ACTIVE_IN_PROGRESS"
                    };
                    (
                        "PAYMENT_IN_PROGRESS",
                        "Another payment is currently in progress for this link",
                        json!({
                            "reason": reason,
                            "useCount": use_count,
                            "confirmedCount": confirmed,
                            "activeLockedCount": locked,
                            "unknownCount": unknown_count,
                        }),
                    )
                }
            } else {
                (
                    "PAYMENT_IN_PROGRESS",
                    "Another payment is currently in progress for this link",
                    json!({ "reason": "ACTIVE_IN_PROGRESS" }),
                )
            };
            let body = json!({
                "attemptId": decision.attempt_id,
                "reference": decision.reference,
                "status": "BLOCKED",
                "code": code,
                "message": message,
                "details": details,
                "clientAction": Value::Null,
            });
            return Ok(json_with_lsn(StatusCode::CONFLICT, &body, commit_lsn));
        }
        let message = if decision.customer_message_code == "PAYMENT_UNDER_REVIEW" {
            "This payment is under review and cannot be completed right now"
        } else {
            "This payment cannot be processed"
        };
        let body = json!({
            "attemptId": decision.attempt_id,
            "reference": decision.reference,
            "status": "BLOCKED",
            "code": decision.customer_message_code,
            "message": message,
            "clientAction": Value::Null,
        });
        return Ok(json_with_lsn(StatusCode::FORBIDDEN, &body, commit_lsn));
    }

    // A held payment is NOT stopped before the gateway: the hold decides where the captured
    // money goes (design §11.3 entry 7). Only a verified capture diverts to `AML_HOLD`.
    let aml_held = decision.held;

    let attempt_id = decision.attempt_id.ok_or_else(|| {
        ApiError::new(
            500,
            "ATTEMPT_NOT_CREATED",
            "The payment attempt was not created",
        )
    })?;

    // Three independent reads (attempt row, widget, redirect) in one round of latency.
    let (attempt, widget, redirect) = tokio::try_join!(
        load_created_attempt(state, &attempt_id),
        load_widget(&state.pools.main, route.id),
        load_redirect(&state.pools.main, route.id),
    )?;

    let fallback_action = build_client_action(
        mode.as_deref(),
        &FallbackAction {
            expires_at: &expires_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            attempt_id: &attempt.id,
            attempt_reference: &attempt.reference,
            merchant_id: &link.link.merchant_id.to_string(),
            amount: &attempt.total_charged_amount.to_string(),
            currency: &attempt.currency,
            masked_phone: &masked_phone(&parsed.form_data),
            widget,
            redirect,
            instructions_ar: visible_rail.rail.instructions_ar.as_deref(),
            instructions_en: visible_rail.rail.instructions_en.as_deref(),
        },
    );

    // 14. The universal rail engine runs the flow; the guard already reserved the slot, so the
    //     engine must not take a second reservation (design §9.1 rule 2).
    let engine = state.checkout.engine(&attempt).await?;
    let result = engine
        .initiate_with_attempt(
            attempt.clone(),
            &parsed.form_data,
            InitiateOptions {
                slot_reserved: decision.slot_reserved,
                visible_routes: None,
            },
        )
        .await
        .map_err(engine_api_error)?;

    let status = result.attempt.status.as_str().to_owned();
    let engine_action = result.client_action.as_ref().map(client_action_payload);
    let client_action = match engine_action {
        Some(action) if action_kind(&action) == "SHOW_OTP_FORM" => {
            merge_otp_action(&fallback_action, &action)
        }
        Some(action) => action,
        None => fallback_action,
    };

    if let Ok(attempt_uuid) = Uuid::parse_str(&attempt.id) {
        if let Err(error) = super::service::persist_attempt_details(
            &state.pools.main,
            attempt_uuid,
            &attempt,
            Some(&client_action),
            &result.outputs,
        )
        .await
        {
            tracing::warn!(%error, attempt = %attempt.id,
                "payment attempt details were not persisted");
        }
    }

    let mut body = Map::new();
    body.insert("attemptId".to_owned(), Value::String(attempt.id.clone()));
    body.insert(
        "reference".to_owned(),
        Value::String(attempt.reference.clone()),
    );
    body.insert("status".to_owned(), Value::String(status));
    body.insert(
        "canonicalError".to_owned(),
        super::payer_safe_error_code_json(result.canonical_error.as_deref()),
    );
    if aml_held {
        body.insert("hold".to_owned(), Value::Bool(true));
    }
    body.insert("clientAction".to_owned(), client_action);
    body.insert(
        "publicOutputs".to_owned(),
        Value::Object(result.outputs.clone()),
    );
    Ok(json_with_lsn(
        StatusCode::CREATED,
        &Value::Object(body),
        commit_lsn,
    ))
}

// ---- request body --------------------------------------------------------------------------

/// Read the body the way the Express parsers would leave it on `request.body`.
///
/// `core-back/index.ts` mounts `express.json({ limit: "1mb" })` and
/// `express.urlencoded({ extended: true, limit: "1mb" })`. `None` means neither parser matched the
/// content type, so `request.body` is `undefined` and zod reports `invalid_type` on the object
/// itself. A JSON body must start with `{` or `[` (body-parser `strict: true`); anything else is
/// the parser's `400 SERVER_ERROR`. An empty JSON body parses to `{}`. A urlencoded body is read as
/// flat `name=value` pairs (the `qs` bracket syntax is not expanded; see the parity notes).
async fn read_body(request: &HttpRequest, payload: Payload) -> Result<Option<Value>, ApiError> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(None);
    };
    if http::is_json_content_type(content_type) {
        let bytes = http::read_payload(payload, json_limit_for(request.path())).await?;
        if bytes.is_empty() {
            return Ok(Some(Value::Object(Map::new())));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(&b'{') | Some(&b'[')) {
            return Err(ApiError::malformed_json());
        }
        return http::parse_json_body_for_path(request.path(), bytes.as_ref()).map(Some);
    }
    if http::is_urlencoded_content_type(content_type) {
        let bytes = http::read_payload(payload, pg_http::limits::URLENCODED_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        let value = Value::Object(map);
        crate::security::pan::assert_no_pan_json(request.path(), &value)?;
        return Ok(Some(value));
    }
    Ok(None)
}

/// `initiateSchema` (`checkout.ts:88`), `.strict()`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct InitiateBody {
    pub(super) rail_code: String,
    pub(super) sub_mode: Option<String>,
    pub(super) form_data: Map<String, Value>,
    pub(super) idempotency_key: String,
}

fn parse_initiate_body(body: Option<&Value>) -> Result<InitiateBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };

    let rail_code = required_string_field(map, "railCode", &mut issues);
    if let Some(value) = rail_code.as_deref() {
        check_token(&mut issues, "railCode", value, 2, 64, TOKEN_PATTERN);
    }
    let sub_mode = string_field(map, "subMode", &mut issues);
    if let Some(value) = sub_mode.as_deref() {
        check_token(&mut issues, "subMode", value, 1, 64, TOKEN_PATTERN);
    }
    let form_data = record_field(map, "formData", &mut issues);
    let idempotency_key = required_string_field(map, "idempotencyKey", &mut issues);
    if let Some(value) = idempotency_key.as_deref() {
        check_token(
            &mut issues,
            "idempotencyKey",
            value,
            8,
            128,
            IDEMPOTENCY_PATTERN,
        );
    }
    reject_unknown(
        map,
        &["railCode", "subMode", "formData", "idempotencyKey"],
        &mut issues,
    );
    if issues.has_any() {
        return Err(issues.into_error());
    }
    let (Some(rail_code), Some(idempotency_key)) = (rail_code, idempotency_key) else {
        // Unreachable: a missing required field always records an issue above.
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(InitiateBody {
        rail_code,
        sub_mode,
        form_data,
        idempotency_key,
    })
}

// ---- zod-shaped validation ----------------------------------------------------------------

/// The zod issue list (`{path, code, message}`) of one body.
#[derive(Debug, Default)]
struct Issues {
    items: Vec<Value>,
}

impl Issues {
    fn at(&mut self, path: &[&str], code: &str, message: impl Into<String>) {
        self.items.push(json!({
            "path": path
                .iter()
                .map(|segment| Value::String((*segment).to_owned()))
                .collect::<Vec<_>>(),
            "code": code,
            "message": message.into(),
        }));
    }

    fn has_any(&self) -> bool {
        !self.items.is_empty()
    }

    fn into_error(self) -> ApiError {
        ApiError::new(400, "INVALID_BODY", "Invalid request data")
            .with_details(Value::Array(self.items))
    }
}

/// `String.prototype.length` (UTF-16 code units), which is what zod's `min`/`max` count.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn object_field<'a>(
    body: Option<&'a Value>,
    issues: &mut Issues,
) -> Option<&'a Map<String, Value>> {
    match body {
        Some(Value::Object(map)) => Some(map),
        Some(other) => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            None
        }
        None => {
            issues.at(
                &[],
                "invalid_type",
                "Invalid input: expected object, received undefined",
            );
            None
        }
    }
}

fn string_field(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Option<String> {
    match map.get(name) {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(other) => {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    }
}

fn required_string_field(
    map: &Map<String, Value>,
    name: &str,
    issues: &mut Issues,
) -> Option<String> {
    if !map.contains_key(name) {
        issues.at(
            &[name],
            "invalid_type",
            "Invalid input: expected string, received undefined",
        );
        return None;
    }
    string_field(map, name, issues)
}

/// `z.string().min(..).max(..).regex(..)`: zod reports the length failure and the pattern failure
/// independently (both appear for one value).
fn check_token(
    issues: &mut Issues,
    name: &str,
    value: &str,
    min: usize,
    max: usize,
    pattern: &str,
) {
    let length = js_len(value);
    if length < min {
        issues.at(
            &[name],
            "too_small",
            format!("Too small: expected string to have >={min} characters"),
        );
    }
    if length > max {
        issues.at(
            &[name],
            "too_big",
            format!("Too big: expected string to have <={max} characters"),
        );
    }
    if !matches_token(value, pattern) {
        issues.at(
            &[name],
            "invalid_format",
            format!("Invalid string: must match pattern /{pattern}/"),
        );
    }
}

fn matches_token(value: &str, pattern: &str) -> bool {
    match pattern {
        TOKEN_PATTERN => {
            !value.is_empty()
                && value.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
                })
        }
        IDEMPOTENCY_PATTERN => {
            !value.is_empty()
                && value.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | ':' | '-')
                })
        }
        _ => true,
    }
}

/// `z.record(z.string().max(64), z.unknown()).default({})`.
fn record_field(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Map<String, Value> {
    match map.get(name) {
        None => Map::new(),
        Some(Value::Object(entries)) => {
            for key in entries.keys() {
                if js_len(key) > 64 {
                    issues.at(
                        &[name, key.as_str()],
                        "invalid_key",
                        "Invalid key in record",
                    );
                }
            }
            entries.clone()
        }
        Some(other) => {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected record, received {}",
                    json_type(other)
                ),
            );
            Map::new()
        }
    }
}

fn reject_unknown(map: &Map<String, Value>, allowed: &[&str], issues: &mut Issues) {
    let unknown: Vec<&str> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(String::as_str)
        .collect();
    if unknown.is_empty() {
        return;
    }
    let listed = unknown
        .iter()
        .map(|key| format!("\"{key}\""))
        .collect::<Vec<_>>()
        .join(", ");
    if unknown.len() == 1 {
        issues.at(
            &[],
            "unrecognized_keys",
            format!("Unrecognized key: {listed}"),
        );
        return;
    }
    issues.at(
        &[],
        "unrecognized_keys",
        format!("Unrecognized keys: {listed}"),
    );
}

// ---- link ----------------------------------------------------------------------------------

/// `LoadedLink` plus the commerce statuses `ensureLinkUsable` reads.
struct InitiateLink {
    id: Uuid,
    link: super::LoadedLink,
    wallet_status: String,
    merchant_status: String,
    application_status: String,
}

/// `loadLink` (`checkout.ts:170`) with the wallet/application/merchant statuses.
async fn load_initiate_link(pool: &PgPool, key: &str) -> Result<Option<InitiateLink>, ApiError> {
    let row = sqlx::query(
        "SELECT pl.id, pl.key, pl.application_id, pl.title, pl.description, pl.redirect_url,
                pl.amount, pl.currency::text AS currency, pl.fee_bearer::text AS fee_bearer,
                pl.split_ratio_json, pl.state::text AS state, pl.infinite_use,
                pl.use_count, pl.confirmed_count, pl.active_locked_count,
                pl.env::text AS env, pl.expires_at, pl.rail_whitelist,
                a.merchant_id, a.rail_whitelist AS application_rail_whitelist,
                a.redirect_domain_allowlist, a.status::text AS application_status,
                m.trade_name, m.risk_tier::text AS risk_tier, m.contact_phone, m.contact_email,
                m.status::text AS merchant_status,
                w.status::text AS wallet_status
           FROM payment_links pl
           JOIN applications a ON a.id = pl.application_id
           JOIN merchants m ON m.id = a.merchant_id
           JOIN wallets w ON w.id = pl.wallet_id
          WHERE pl.key = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(InitiateLink {
        id: col_uuid(&row, "id")?,
        link: super::LoadedLink {
            id: col_uuid(&row, "id")?,
            key: col_string(&row, "key")?,
            application_id: col_uuid(&row, "application_id")?,
            merchant_id: col_uuid(&row, "merchant_id")?,
            title: col_opt_string(&row, "title")?,
            description: col_opt_string(&row, "description")?,
            redirect_url: col_opt_string(&row, "redirect_url")?,
            application_redirect_allowlist: col_opt_json(&row, "redirect_domain_allowlist")?,
            amount: col_decimal(&row, "amount")?,
            currency: col_string(&row, "currency")?,
            fee_bearer: col_string(&row, "fee_bearer")?,
            split_ratio_json: col_opt_json(&row, "split_ratio_json")?,
            state: col_string(&row, "state")?,
            infinite_use: row.try_get("infinite_use").map_err(database_error)?,
            use_count: row.try_get("use_count").map_err(database_error)?,
            confirmed_count: row.try_get("confirmed_count").map_err(database_error)?,
            active_locked_count: row.try_get("active_locked_count").map_err(database_error)?,
            env: col_string(&row, "env")?,
            expires_at: col_opt_naive(&row, "expires_at")?,
            rail_whitelist: col_opt_json(&row, "rail_whitelist")?,
            application_rail_whitelist: col_opt_json(&row, "application_rail_whitelist")?,
            merchant_trade_name: col_string(&row, "trade_name")?,
            merchant_risk_tier: col_string(&row, "risk_tier")?,
            merchant_status: col_string(&row, "merchant_status")?,
            application_status: col_string(&row, "application_status")?,
            wallet_status: col_string(&row, "wallet_status")?,
            merchant_contact_phone: col_opt_string(&row, "contact_phone")?,
            merchant_contact_email: col_opt_string(&row, "contact_email")?,
        },
        wallet_status: col_string(&row, "wallet_status")?,
        merchant_status: col_string(&row, "merchant_status")?,
        application_status: col_string(&row, "application_status")?,
    }))
}

/// `ensureLinkUsable` (`checkout.ts:932`).
fn ensure_link_usable(state: &AppState, link: &InitiateLink) -> Result<(), ApiError> {
    if link.link.state != "PENDING" {
        let (code, message) = match link.link.state.as_str() {
            "COMPLETED" => (
                "PAYMENT_LINK_COMPLETED",
                "This payment link has already been paid",
            ),
            "CANCELLED" => (
                "PAYMENT_LINK_CANCELLED",
                "This payment link has been cancelled",
            ),
            "EXPIRED" => ("PAYMENT_LINK_EXPIRED", "The payment link has expired"),
            _ => (
                "PAYMENT_LINK_NOT_AVAILABLE",
                "The payment link is no longer available",
            ),
        };
        return Err(ApiError::new(409, code, message));
    }
    if let Some(expires_at) = link.link.expires_at {
        if expires_at <= Utc::now().naive_utc() {
            return Err(ApiError::new(
                409,
                "PAYMENT_LINK_EXPIRED",
                "The payment link has expired",
            ));
        }
    }
    super::assert_plane_matches(state, &link.link)?;
    // A pending merchant trains on the separate Sandbox plane; SUSPENDED/REJECTED/CLOSED
    // merchants are blocked on both planes.
    let merchant_status =
        if link.link.env != "LIVE" && link.merchant_status.eq_ignore_ascii_case("PENDING") {
            "ACTIVE"
        } else {
            link.merchant_status.as_str()
        };
    assert_commerce_active(
        merchant_status,
        &link.application_status,
        &link.wallet_status,
    )
}

/// `assertCommerceActive` (`lib/commerceStatus.ts`), same order, codes and details.
fn assert_commerce_active(
    merchant_status: &str,
    application_status: &str,
    wallet_status: &str,
) -> Result<(), ApiError> {
    let merchant = normalized_status(merchant_status);
    if merchant != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "MERCHANT_NOT_ACTIVE",
            "The merchant is not active and can not take payments",
        )
        .with_details(json!({
            "merchantStatus": if merchant.is_empty() {
                Value::Null
            } else {
                Value::String(merchant)
            },
        })));
    }
    if normalized_status(application_status) != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "APPLICATION_NOT_ACTIVE",
            "The application is not active and can not accept payments",
        )
        .with_details(json!({ "applicationStatus": application_status })));
    }
    if normalized_status(wallet_status) != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "WALLET_NOT_ACTIVE",
            "The settlement wallet is not active and can not accept payments",
        )
        .with_details(json!({ "walletStatus": wallet_status })));
    }
    Ok(())
}

fn normalized_status(status: &str) -> String {
    status.trim().to_ascii_uppercase()
}

// ---- idempotency ---------------------------------------------------------------------------

/// The three columns the replay body needs.
struct ReplayAttempt {
    id: Uuid,
    reference: String,
    status: String,
    client_action: Option<Value>,
    public_outputs: Option<Value>,
}

/// `paymentAttempt.findFirst({ where: { idempotencyKey, linkId } })`.
async fn find_attempt_by_idempotency(
    pool: &PgPool,
    link_id: Uuid,
    idempotency_key: &str,
) -> Result<Option<ReplayAttempt>, ApiError> {
    let row = sqlx::query(
        "SELECT pa.id, pa.reference, pa.status::text AS status, pa.public_outputs,
                pad.client_action
           FROM payment_attempts pa
      LEFT JOIN payment_attempt_details pad ON pad.attempt_id = pa.id
          WHERE pa.link_id = $1 AND pa.idempotency_key = $2
          ORDER BY pa.created_at ASC, pa.id ASC
          LIMIT 1",
    )
    .bind(link_id)
    .bind(idempotency_key)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(ReplayAttempt {
        id: col_uuid(&row, "id")?,
        reference: col_string(&row, "reference")?,
        status: col_string(&row, "status")?,
        client_action: col_opt_json(&row, "client_action")?,
        public_outputs: col_opt_json(&row, "public_outputs")?,
    }))
}

/// The `201` body of an idempotent replay (`checkout.ts:1295`). The persisted hydration snapshot is
/// returned so a reload mid-`AWAITING_CUSTOMER` restores OTP/QR/Push/Redirect/Embedded state.
fn replay_body(existing: &ReplayAttempt) -> Value {
    json!({
        "attemptId": existing.id.to_string(),
        "reference": existing.reference,
        "status": existing.status,
        "clientAction": existing.client_action.clone().unwrap_or(Value::Null),
        "publicOutputs": existing.public_outputs.clone().unwrap_or_else(|| json!({})),
    })
}

// ---- pinned configuration reads -------------------------------------------------------------

/// The widget configuration of a route (`widgetDefinition.findUnique({ where: { routeId } })`).
#[derive(Clone)]
struct WidgetDefinition {
    script_urls: Value,
    script_sri_hashes: Value,
    config_template: Value,
    allowed_origins: Value,
    iframe_sandbox_attrs: Value,
    sdk_driver: Option<String>,
}

const ROUTE_META_CACHE_MAX_ENTRIES: usize = 1_024;

struct CachedRouteMeta<T> {
    fetched_at: std::time::Instant,
    value: Option<T>,
}

fn route_meta_cache_ttl() -> std::time::Duration {
    static TTL_MS: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let ms = *TTL_MS.get_or_init(|| {
        std::env::var("CHECKOUT_ROUTE_META_CACHE_MS")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(15_000)
    });
    std::time::Duration::from_millis(ms)
}

async fn load_widget(pool: &PgPool, route_id: Uuid) -> Result<Option<WidgetDefinition>, ApiError> {
    static CACHE: std::sync::OnceLock<
        std::sync::RwLock<std::collections::HashMap<Uuid, CachedRouteMeta<WidgetDefinition>>>,
    > = std::sync::OnceLock::new();
    let ttl = route_meta_cache_ttl();
    if !ttl.is_zero() {
        let cache = CACHE.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
        let guard = cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = guard.get(&route_id) {
            if entry.fetched_at.elapsed() < ttl {
                return Ok(entry.value.clone());
            }
        }
    }
    let row = sqlx::query(
        "SELECT script_urls, script_sri_hashes, config_template, allowed_origins,
                iframe_sandbox_attrs, sdk_driver
           FROM widget_definitions
          WHERE route_id = $1",
    )
    .bind(route_id)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    let result = match row {
        None => None,
        Some(row) => Some(WidgetDefinition {
            script_urls: col_json(&row, "script_urls")?,
            script_sri_hashes: col_json(&row, "script_sri_hashes")?,
            config_template: col_json(&row, "config_template")?,
            allowed_origins: col_json(&row, "allowed_origins")?,
            iframe_sandbox_attrs: col_json(&row, "iframe_sandbox_attrs")?,
            sdk_driver: col_opt_string(&row, "sdk_driver")?,
        }),
    };
    if !ttl.is_zero() {
        let cache = CACHE.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
        let mut guard = cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.len() >= ROUTE_META_CACHE_MAX_ENTRIES && !guard.contains_key(&route_id) {
            guard.retain(|_, entry| entry.fetched_at.elapsed() < ttl);
            if guard.len() >= ROUTE_META_CACHE_MAX_ENTRIES {
                guard.clear();
            }
        }
        guard.insert(
            route_id,
            CachedRouteMeta {
                fetched_at: std::time::Instant::now(),
                value: result.clone(),
            },
        );
    }
    Ok(result)
}

/// The redirect configuration of a route (`redirectDefinition.findUnique({ where: { routeId } })`).
#[derive(Clone)]
struct RedirectDefinition {
    method: String,
    target: String,
}

async fn load_redirect(
    pool: &PgPool,
    route_id: Uuid,
) -> Result<Option<RedirectDefinition>, ApiError> {
    static CACHE: std::sync::OnceLock<
        std::sync::RwLock<std::collections::HashMap<Uuid, CachedRouteMeta<RedirectDefinition>>>,
    > = std::sync::OnceLock::new();
    let ttl = route_meta_cache_ttl();
    if !ttl.is_zero() {
        let cache = CACHE.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
        let guard = cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = guard.get(&route_id) {
            if entry.fetched_at.elapsed() < ttl {
                return Ok(entry.value.clone());
            }
        }
    }
    let row = sqlx::query(
        "SELECT method::text AS method, target::text AS target
           FROM redirect_definitions
          WHERE route_id = $1",
    )
    .bind(route_id)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    let result = match row {
        None => None,
        Some(row) => Some(RedirectDefinition {
            method: col_string(&row, "method")?,
            target: col_string(&row, "target")?,
        }),
    };
    if !ttl.is_zero() {
        let cache = CACHE.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()));
        let mut guard = cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.len() >= ROUTE_META_CACHE_MAX_ENTRIES && !guard.contains_key(&route_id) {
            guard.retain(|_, entry| entry.fetched_at.elapsed() < ttl);
            if guard.len() >= ROUTE_META_CACHE_MAX_ENTRIES {
                guard.clear();
            }
        }
        guard.insert(
            route_id,
            CachedRouteMeta {
                fetched_at: std::time::Instant::now(),
                value: result.clone(),
            },
        );
    }
    Ok(result)
}

// ---- TTL, fingerprint and customer facts ----------------------------------------------------

/// `PLATFORM_TTL_CEILINGS[mode] ?? 1200`.
#[must_use]
fn platform_ttl_ceiling(mode: Option<&str>) -> i64 {
    mode.and_then(|mode| {
        PLATFORM_TTL_CEILINGS
            .iter()
            .find(|(name, _)| *name == mode)
            .map(|(_, seconds)| *seconds)
    })
    .unwrap_or(DEFAULT_TTL_CEILING_SECONDS)
}

/// `min(platformCeiling, gatewaySetting?.sessionTtlSeconds ?? platformCeiling)`.
#[must_use]
fn ttl_seconds(mode: Option<&str>, gateway_ttl: Option<i64>) -> i64 {
    let ceiling = platform_ttl_ceiling(mode);
    gateway_ttl.map_or(ceiling, |gateway| ceiling.min(gateway))
}

/// `fingerprint(parts)` (`authDoubleCheck.ts:462`): drop null **and empty** parts, join with `|`,
/// SHA-256 hex.
#[must_use]
fn fingerprint(parts: &[Option<&str>]) -> String {
    let joined = parts
        .iter()
        .filter_map(|part| part.as_deref().filter(|value| !value.is_empty()))
        .collect::<Vec<_>>()
        .join("|");
    pg_crypto::sha256_hex(joined.as_bytes())
}

/// `formValue`: the first alias with a non-empty (trimmed) string.
#[must_use]
fn form_value(form: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(Value::String(value)) = form.get(*key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// `customerPhoneOf`.
#[must_use]
fn customer_phone_of(form: &Map<String, Value>) -> Option<String> {
    form_value(form, &CUSTOMER_PHONE_KEYS)
}

/// `customerCardAliasOf`.
#[must_use]
fn customer_card_alias_of(form: &Map<String, Value>) -> Option<String> {
    form_value(form, &CUSTOMER_CARD_ALIAS_KEYS)
}

/// `customerNameOf`.
#[must_use]
fn customer_name_of(form: &Map<String, Value>) -> Option<String> {
    form_value(form, &CUSTOMER_NAME_KEYS)
}

/// `customerWalletOf`.
#[must_use]
fn customer_wallet_of(form: &Map<String, Value>) -> Option<String> {
    form_value(form, &CUSTOMER_WALLET_KEYS)
}

/// `maskedPhone`: the last four characters of `phone ?? customer_mobile ?? mobile`.
#[must_use]
fn masked_phone(form: &Map<String, Value>) -> String {
    let raw = ["phone", "customer_mobile", "mobile"]
        .iter()
        .find_map(|key| form.get(*key).filter(|value| !value.is_null()));
    let Some(Value::String(raw)) = raw else {
        return String::new();
    };
    if raw.is_empty() {
        return String::new();
    }
    let length = js_len(raw);
    format!(
        "{}{}",
        "*".repeat(length.saturating_sub(4)),
        last_chars(raw, 4)
    )
}

/// The last `count` characters (JS `slice(-count)`; identifiers are BMP in practice).
fn last_chars(value: &str, count: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    chars[chars.len().saturating_sub(count)..].iter().collect()
}

/// `maskIdentifier`: keep the last four characters, mask the rest.
#[must_use]
fn mask_identifier(value: &str) -> String {
    let trimmed = value.trim();
    let length = js_len(trimmed);
    if length <= 4 {
        return "*".repeat(length);
    }
    format!(
        "{}{}",
        "*".repeat(length.saturating_sub(4)),
        last_chars(trimmed, 4)
    )
}

/// `maskedCustomerFields`: PAN-class keys are dropped, every other string is masked.
#[must_use]
fn masked_customer_fields(form: &Map<String, Value>) -> Map<String, Value> {
    let mut masked = Map::new();
    for (key, value) in form {
        if SENSITIVE_FORM_FIELDS.contains(&key.to_ascii_lowercase().as_str()) {
            continue;
        }
        masked.insert(
            key.clone(),
            match value {
                Value::String(text) => Value::String(mask_identifier(text)),
                other => other.clone(),
            },
        );
    }
    masked
}

// ---- fees ----------------------------------------------------------------------------------

/// `gatewayFeeForRoute` (`checkout.ts:834`): the pinned route cost model, rounded once half-up.
#[must_use]
fn gateway_fee_for_route(cost_model: &Value, amount: Decimal) -> String {
    let Some(model) = cost_model.as_object() else {
        return fixed4(Decimal::ZERO);
    };
    let hundred = Decimal::from(100);
    let mut cost = Decimal::ZERO;
    if let Some(flat) = model.get("flat").and_then(visible_rails::json_decimal) {
        cost += flat;
    }
    if let Some(percent) = model.get("percent").and_then(visible_rails::json_decimal) {
        cost += amount * percent / hundred;
    }
    if matches!(
        model.get("calc_type").and_then(Value::as_str),
        Some("TIERED" | "HYBRID")
    ) {
        if let Some(Value::Array(tiers)) = model.get("tiers") {
            for tier in tiers {
                let Some(tier) = tier.as_object() else {
                    continue;
                };
                let up_to = tier.get("up_to").and_then(visible_rails::json_decimal);
                if up_to.is_none_or(|limit| amount <= limit) {
                    if let Some(flat) = tier.get("flat").and_then(visible_rails::json_decimal) {
                        cost += flat;
                    }
                    if let Some(percent) = tier.get("percent").and_then(visible_rails::json_decimal)
                    {
                        cost += amount * percent / hundred;
                    }
                    break;
                }
            }
        }
    }
    if let Some(min) = model.get("min").and_then(visible_rails::json_decimal) {
        cost = cost.max(min);
    }
    if let Some(max) = model.get("max").and_then(visible_rails::json_decimal) {
        cost = cost.min(max);
    }
    fixed4(cost.round_dp_with_strategy(MONEY_SCALE, RoundingStrategy::MidpointAwayFromZero))
}

/// `toFixed(4)` for an owned decimal (`common::money4` takes an `Option`).
fn fixed4(value: Decimal) -> String {
    pg_types::Money4(value).to_string()
}

/// The `payerSurcharge`/`commission`/`merchantCredited` string of a `CommissionBreakdown`.
///
/// `checkout::pay::Breakdown` keeps its fields private; `api_json()` is the shared accessor.
fn json_string_at(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

// ---- customer action -----------------------------------------------------------------------

/// `buildClientAction` payload (`checkout.ts:761`).
struct FallbackAction<'a> {
    expires_at: &'a str,
    attempt_id: &'a str,
    attempt_reference: &'a str,
    merchant_id: &'a str,
    amount: &'a str,
    currency: &'a str,
    masked_phone: &'a str,
    widget: Option<WidgetDefinition>,
    redirect: Option<RedirectDefinition>,
    instructions_ar: Option<&'a str>,
    instructions_en: Option<&'a str>,
}

/// Deterministic DOM id for the embedded widget mount (`pg-embedded-<sanitized reference>`).
#[must_use]
fn widget_container_id(attempt_reference: &str) -> String {
    let sanitized: String = attempt_reference
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect();
    format!("pg-embedded-{sanitized}")
}

/// The optional iframe URL of a widget definition (`iframeSrc` / `iframe_src` in the config
/// template). The seeded definitions ship an empty `scriptUrls` array and no iframe URL, so the
/// frontend mounts the SDK driver instead.
#[must_use]
fn widget_iframe_src(widget: &WidgetDefinition) -> Option<String> {
    widget
        .config_template
        .get("iframeSrc")
        .or_else(|| widget.config_template.get("iframe_src"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// The widget `config` the payer SDK receives: the route's template plus the authoritative runtime
/// values (server-side amount/currency/reference/attempt/merchant), which always override a value
/// the template happens to carry. `terminalId` and `secureHash` are credential-bound and are added
/// by the credential-aware widget binding (a cross-package follow-up); the checkout engine never
/// accepts them from the browser.
#[must_use]
fn widget_config(widget: &WidgetDefinition, payload: &FallbackAction<'_>) -> Value {
    let mut config = widget
        .config_template
        .as_object()
        .cloned()
        .unwrap_or_default();
    config.insert(
        "amount".to_owned(),
        Value::String(payload.amount.to_owned()),
    );
    config.insert(
        "currency".to_owned(),
        Value::String(payload.currency.to_owned()),
    );
    config.insert(
        "reference".to_owned(),
        Value::String(payload.attempt_reference.to_owned()),
    );
    config.insert(
        "merchantReference".to_owned(),
        Value::String(payload.attempt_reference.to_owned()),
    );
    config.insert(
        "trxDateTime".to_owned(),
        Value::String(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    );
    config.insert(
        "attemptId".to_owned(),
        Value::String(payload.attempt_id.to_owned()),
    );
    config.insert(
        "merchantId".to_owned(),
        Value::String(payload.merchant_id.to_owned()),
    );
    Value::Object(config)
}

/// `buildClientAction`: the hosted-checkout fallback action for the rail's collection mode.
#[must_use]
fn build_client_action(mode: Option<&str>, payload: &FallbackAction<'_>) -> Value {
    let mut action = Map::new();
    match mode {
        Some("OTP_PULL") => {
            action.insert("kind".to_owned(), Value::String("SHOW_OTP_FORM".to_owned()));
            action.insert("otp_length".to_owned(), json!(4));
            action.insert("max_attempts".to_owned(), json!(3));
            action.insert("resend_cooldown_seconds".to_owned(), json!(60));
            action.insert(
                "expires_at".to_owned(),
                Value::String(payload.expires_at.to_owned()),
            );
            action.insert(
                "masked_phone".to_owned(),
                Value::String(payload.masked_phone.to_owned()),
            );
        }
        Some("REDIRECT") => {
            action.insert("kind".to_owned(), Value::String("HTTP_REDIRECT".to_owned()));
            let method = match payload
                .redirect
                .as_ref()
                .map(|redirect| redirect.method.as_str())
            {
                Some("POST_FORM") => "POST_FORM",
                _ => "GET",
            };
            action.insert("method".to_owned(), Value::String(method.to_owned()));
            // TS passes `urlSourceOutput: ""` into the fallback action.
            action.insert("url".to_owned(), Value::String(String::new()));
            action.insert("form_fields".to_owned(), Value::Object(Map::new()));
            action.insert(
                "target".to_owned(),
                Value::String(payload.redirect.as_ref().map_or_else(
                    || "SAME_WINDOW".to_owned(),
                    |redirect| redirect.target.clone(),
                )),
            );
            action.insert(
                "return_token".to_owned(),
                Value::String(payload.attempt_reference.to_owned()),
            );
        }
        Some("EMBEDDED") => {
            action.insert(
                "kind".to_owned(),
                Value::String("RENDER_EMBEDDED".to_owned()),
            );
            let widget = payload.widget.as_ref();
            action.insert(
                "sdk_driver".to_owned(),
                Value::String(
                    widget
                        .and_then(|widget| widget.sdk_driver.clone())
                        .unwrap_or_default(),
                ),
            );
            action.insert(
                "script_urls".to_owned(),
                widget.map_or_else(
                    || Value::Array(Vec::new()),
                    |widget| widget.script_urls.clone(),
                ),
            );
            action.insert(
                "script_sri_hashes".to_owned(),
                widget.map_or_else(
                    || Value::Array(Vec::new()),
                    |widget| widget.script_sri_hashes.clone(),
                ),
            );
            action.insert(
                "config".to_owned(),
                widget.map_or_else(
                    || Value::Object(Map::new()),
                    |widget| widget_config(widget, payload),
                ),
            );
            action.insert(
                "allowed_origins".to_owned(),
                widget.map_or_else(
                    || Value::Array(Vec::new()),
                    |widget| widget.allowed_origins.clone(),
                ),
            );
            let sandbox_attrs = widget.map_or_else(
                || Value::Array(Vec::new()),
                |widget| widget.iframe_sandbox_attrs.clone(),
            );
            action.insert(
                "iframe_sandbox".to_owned(),
                Value::String(sandbox_attrs.to_string()),
            );
            // The embedded contract: a deterministic mount target plus the optional iframe URL.
            // The checkout frontend mounts the widget at `container_id`, then calls
            // `sdk_driver.configure(config)`; `iframe_src` is used only when the definition ships an
            // iframe URL (the seeded definitions leave `scriptUrls` empty).
            action.insert(
                "container_id".to_owned(),
                Value::String(widget_container_id(payload.attempt_reference)),
            );
            action.insert(
                "iframe_src".to_owned(),
                widget
                    .and_then(widget_iframe_src)
                    .map_or(Value::Null, Value::String),
            );
        }
        Some("QR_DISPLAY") => {
            action.insert(
                "kind".to_owned(),
                Value::String("SHOW_QR_OR_CODE".to_owned()),
            );
            action.insert("qr_payload".to_owned(), Value::String(String::new()));
            action.insert(
                "pay_code".to_owned(),
                Value::String(payload.attempt_reference.to_owned()),
            );
            action.insert(
                "instructions_ar".to_owned(),
                Value::String(payload.instructions_ar.unwrap_or_default().to_owned()),
            );
            action.insert(
                "instructions_en".to_owned(),
                Value::String(payload.instructions_en.unwrap_or_default().to_owned()),
            );
            action.insert(
                "expires_at".to_owned(),
                Value::String(payload.expires_at.to_owned()),
            );
            action.insert("deep_link_url".to_owned(), Value::Null);
        }
        _ => {
            action.insert(
                "kind".to_owned(),
                Value::String("SHOW_PUSH_OR_TRANSFER".to_owned()),
            );
            action.insert("wallet_hint".to_owned(), Value::String(String::new()));
            action.insert(
                "destination_account".to_owned(),
                Value::String(String::new()),
            );
            action.insert(
                "payment_reference".to_owned(),
                Value::String(payload.attempt_reference.to_owned()),
            );
            action.insert(
                "instructions_ar".to_owned(),
                Value::String(payload.instructions_ar.unwrap_or_default().to_owned()),
            );
            action.insert(
                "instructions_en".to_owned(),
                Value::String(payload.instructions_en.unwrap_or_default().to_owned()),
            );
            action.insert("proof_upload_allowed".to_owned(), Value::Bool(false));
            action.insert(
                "expires_at".to_owned(),
                Value::String(payload.expires_at.to_owned()),
            );
            action.insert("cancel_supported".to_owned(), Value::Bool(true));
        }
    }
    Value::Object(action)
}

/// `toClientActionPayload` (`checkout.ts:912`): flatten `{type, payload}` to `{kind, ...payload}`.
#[must_use]
fn client_action_payload(action: &Value) -> Value {
    let action_type = action
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("SHOW_OTP_FORM");
    let kind = match action_type {
        "HTTP_REDIRECT" | "RENDER_EMBEDDED" | "SHOW_QR_OR_CODE" | "SHOW_PUSH_OR_TRANSFER" => {
            action_type
        }
        _ => "SHOW_OTP_FORM",
    };
    let mut payload = Map::new();
    payload.insert("kind".to_owned(), Value::String(kind.to_owned()));
    if let Some(Value::Object(fields)) = action.get("payload") {
        for (key, value) in fields {
            payload.insert(key.clone(), value.clone());
        }
    }
    Value::Object(payload)
}

/// `action.kind` of a flattened client action.
fn action_kind(action: &Value) -> &str {
    action.get("kind").and_then(Value::as_str).unwrap_or("")
}

/// `{ ...fallbackAction, ...engineAction }`: overridden keys keep their original position and
/// engine-only keys are appended (JavaScript spread semantics).
#[must_use]
fn merge_otp_action(fallback: &Value, engine: &Value) -> Value {
    let mut merged = match fallback {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    if let Value::Object(map) = engine {
        for (key, value) in map {
            merged.insert(key.clone(), value.clone());
        }
    }
    Value::Object(merged)
}

// ---- guard ---------------------------------------------------------------------------------

/// The decision fields this route reads, independent of the guard crate's struct name.
struct GuardDecisionView {
    attempt_id: Option<String>,
    reference: Option<String>,
    blocked: bool,
    held: bool,
    customer_message_code: String,
    slot_reserved: bool,
}

/// One guard run: either a decision or the attempt a concurrent request created first.
enum GuardRun {
    Decided(GuardDecisionView, Option<String>),
    Replayed(ReplayAttempt),
}

/// The wire name of the guard outcome (`ALLOW|FLAG|HOLD|CASE_ONLY|BLOCK`).
///
/// The guard crate's outcome is an enum whose `Debug` form is the variant name; a string field
/// would carry the wire name already. Both are normalised to the TS name here so the route never
/// depends on the Rust enum identifier.
fn outcome_name<T: std::fmt::Debug>(outcome: &T) -> String {
    format!("{outcome:?}")
        .trim_matches('"')
        .to_ascii_uppercase()
}

fn guard_api_error(error: pg_guard::GuardError) -> ApiError {
    let unique = error.is_unique_violation();
    let pg_guard::GuardError {
        status,
        code,
        message,
        details,
        sqlstate,
    } = error;
    if status >= 500 {
        tracing::error!(
            status,
            code = %code,
            sqlstate = ?sqlstate,
            "checkout guard refused with a server error"
        );
    }
    let mut mapped = ApiError::new(status, code, message);
    if let Some(details) = details {
        mapped = mapped.with_details(details);
    }
    if unique {
        // The transaction is already aborted; the route serves the concurrent winner from the
        // `(link, idempotency_key)` lookup exactly like the TS second guard run.
        mapped = mapped.with_details(serde_json::json!({ "uniqueViolation": true }));
    }
    mapped
}

/// True when the guard error was the `(link, idempotency_key)` unique violation.
fn is_unique_guard_error(error: &ApiError) -> bool {
    error
        .details
        .as_ref()
        .and_then(|details| details.get("uniqueViolation"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// True when the guard refused because `(link, idempotency_key)` already names an attempt.
///
/// `pg_guard::run_guard` joins the caller's transaction, so it cannot answer the TS `ALLOW` replay
/// decision with the existing attempt; it answers `IDEMPOTENT_REPLAY` instead. The route serves the
/// winner from its own `(link, idempotency key)` lookup (the TS `P2002` retry does the same,
/// `checkout.ts:1421-1432`).
fn is_replay_guard_error(error: &ApiError) -> bool {
    error.code == "IDEMPOTENT_REPLAY"
}

/// Run the attempt-creation guard once, in one transaction, and read the commit LSN.
///
/// INTEGRATION POINT: `run_guard` joins the caller's connection (the TS `guard(request, tx)`),
/// and the decision's fields are those of the TS `GuardDecision`.
async fn run_guard_transaction(
    pool: &PgPool,
    input: &GuardInput,
) -> Result<(GuardDecisionView, Option<String>), ApiError> {
    let mut tx = pool.begin().await.map_err(database_error)?;
    // Prisma interactive transaction budget: `statement_timeout = max(1000, 5000 - 250)`.
    let statement_timeout = pg_db::uow::DEFAULT_TIMEOUT_MS
        .saturating_sub(250)
        .max(1_000);
    sqlx::query("SELECT set_config('statement_timeout', $1, true)")
        .bind(format!("{statement_timeout}ms"))
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;

    let decision = run_guard(&mut tx, input).await.map_err(guard_api_error)?;
    let view = GuardDecisionView {
        attempt_id: decision.attempt_id.map(|id| id.to_string()),
        reference: decision.reference,
        blocked: outcome_name(&decision.outcome) == "BLOCK",
        held: outcome_name(&decision.outcome) == "HOLD",
        customer_message_code: decision.customer_message_code,
        slot_reserved: decision.slot_reserved,
    };
    tx.commit().await.map_err(database_error)?;
    let commit_lsn = flushed_lsn(pool).await;
    Ok((view, commit_lsn))
}

/// The guard transaction, with the TS `P2002` retry.
///
/// A concurrent create with the same `(link, idempotencyKey)` either wins the unique constraint
/// (the loser's transaction rolls back with `23505`) or is refused by the guard's stage-1 replay
/// check (`IDEMPOTENT_REPLAY`). Both are replay signals: the row is served from the same
/// `(link, idempotencyKey)` lookup the guard performs, and the replay body only needs
/// `{attemptId, reference, status}`. TS re-runs the guard once and its `ALLOW` replay decision
/// carries the winner (`checkout.ts:1421-1432`); this route reaches the same `201`.
async fn run_guard_with_replay(
    pool: &PgPool,
    input: &GuardInput,
    link_id: Uuid,
    idempotency_key: &str,
) -> Result<GuardRun, ApiError> {
    let mut retried = false;
    loop {
        match run_guard_transaction(pool, input).await {
            Ok((decision, lsn)) => return Ok(GuardRun::Decided(decision, lsn)),
            Err(error) => {
                let replay = is_replay_guard_error(&error);
                if !is_unique_guard_error(&error) && !replay {
                    return Err(error);
                }
                // The `(link, idempotency_key)` unique index is the single-writer guard. A
                // concurrent create that committed first (or the guard's own stage-1 replay
                // check) is served as the replay of its winner.
                if let Some(winner) =
                    find_attempt_by_idempotency(pool, link_id, idempotency_key).await?
                {
                    return Ok(GuardRun::Replayed(winner));
                }
                // No winner to serve and nothing to retry: a replay refusal that cannot find its
                // attempt is a server fault, not a second attempt.
                if replay || retried {
                    return Err(error);
                }
                retried = true;
            }
        }
    }
}

// ---- engine --------------------------------------------------------------------------------

fn engine_api_error(error: EngineError) -> ApiError {
    let EngineError {
        status,
        code,
        message,
        details,
    } = error;
    let mapped = ApiError::new(status, code, message);
    match details {
        Some(details) => mapped.with_details(details),
        None => mapped,
    }
}

/// The attempt the guard just created.
///
/// TS re-reads the row and throws `500 ATTEMPT_NOT_CREATED` when it is missing (a lost row after a
/// committed guard is a server fault, not a payer 404).
async fn load_created_attempt(state: &AppState, attempt_id: &str) -> Result<Attempt, ApiError> {
    state
        .checkout
        .load_attempt(attempt_id)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                500,
                "ATTEMPT_NOT_CREATED",
                "The payment attempt was not created",
            )
        })
}

// ---- response ------------------------------------------------------------------------------

/// A JSON response with the `x-pg-min-lsn`/`x-pg-lsn` read-your-writes headers.
fn json_with_lsn(status: StatusCode, value: &Value, lsn: Option<String>) -> HttpResponse {
    let mut builder = HttpResponse::builder(status);
    builder.content_type("application/json; charset=utf-8");
    if let Some(lsn) = lsn.filter(|value| !value.is_empty()) {
        builder.header("x-pg-min-lsn", lsn.clone());
        builder.header("x-pg-lsn", lsn);
    }
    builder.body(value.to_string())
}

/// The flushed WAL position (`pg_current_wal_flush_lsn()`), a safe watermark after a commit.
async fn flushed_lsn(pool: &PgPool) -> Option<String> {
    sqlx::query_scalar::<_, String>("SELECT pg_current_wal_flush_lsn()::text")
        .fetch_one(pool)
        .await
        .ok()
}

// ---- rail fields ---------------------------------------------------------------------------

/// Enforces the provider policy matrix for a Live checkout route using the gateway's persisted
/// provider classification. Replaces the legacy URL-substring heuristic: an emulated or
/// official-sandbox classification on a non-testing Live deployment is refused before any attempt
/// or network call. Missing/invalid classification fails closed.
async fn assert_live_route_not_pinned_to_sandbox(
    pool: &PgPool,
    policy_context: pg_provider_policy::PolicyContext,
    gateway_version_id: Uuid,
) -> Result<(), ApiError> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT g.provider_source::text, g.provider_environment::text
           FROM gateway_versions gv
           JOIN gateways g ON g.id = gv.gateway_id
          WHERE gv.id = $1",
    )
    .bind(gateway_version_id)
    .fetch_optional(pool)
    .await
    .map_err(|_| ApiError::server_error())?;
    let Some((source_text, environment_text)) = row else {
        return Err(ApiError::new(
            409,
            "PROVIDER_POLICY_UNRESOLVED",
            "The Live checkout route has no gateway provider classification",
        ));
    };
    let source = pg_provider_policy::ProviderSource::parse(&source_text).ok_or_else(|| {
        ApiError::new(
            409,
            "PROVIDER_POLICY_UNRESOLVED",
            "The Live checkout route has an unknown provider source classification",
        )
    })?;
    let environment = pg_provider_policy::ProviderEnvironment::parse(&environment_text)
        .ok_or_else(|| {
            ApiError::new(
                409,
                "PROVIDER_POLICY_UNRESOLVED",
                "The Live checkout route has an unknown provider environment classification",
            )
        })?;
    pg_provider_policy::validate_provider_classification(&policy_context, source, environment)
        .map_err(|denial| ApiError::new(409, "SANDBOX_ROUTE_ON_LIVE_FORBIDDEN", denial.message))
}

/// `validateRailFields(railFields, body.formData)` — delegated to the guard crate using cached metadata.
fn validate_rail_form(
    metadata: &visible_rails::CheckoutMetadata,
    rail_id: Uuid,
    form_data: &mut Map<String, Value>,
) -> Result<(), ApiError> {
    let fields: Vec<pg_guard::form::RailField> = metadata
        .rail_fields
        .get(&rail_id)
        .map(|entries| {
            entries
                .iter()
                .filter(|entry| !entry.field_type.eq_ignore_ascii_case("OTP"))
                .map(|entry| pg_guard::form::RailField {
                    key: entry.key.clone(),
                    field_type: entry.field_type.clone(),
                    checksum: entry.checksum.clone(),
                    regex: entry.regex.clone(),
                    min_length: entry.min_length,
                    max_length: entry.max_length,
                    options_json: entry.options_json.clone(),
                    required: entry.required,
                    normalizer: entry.normalizer.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    pg_guard::form::normalize_rail_fields(&fields, form_data);
    pg_guard::form::validate_rail_fields(&fields, form_data).map_err(guard_api_error)
}

// ---- row helpers ---------------------------------------------------------------------------

fn decode_error(column: &str) -> ApiError {
    tracing::error!(column, "checkout initiate row could not be decoded");
    ApiError::server_error()
}

fn col_uuid(row: &sqlx::postgres::PgRow, column: &str) -> Result<Uuid, ApiError> {
    row.try_get::<Uuid, _>(column)
        .map_err(|_| decode_error(column))
}

fn col_string(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, ApiError> {
    row.try_get::<String, _>(column)
        .map_err(|_| decode_error(column))
}

fn col_opt_string(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, ApiError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| decode_error(column))
}

fn col_decimal(row: &sqlx::postgres::PgRow, column: &str) -> Result<Decimal, ApiError> {
    row.try_get::<Decimal, _>(column)
        .map_err(|_| decode_error(column))
}

fn col_opt_naive(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<NaiveDateTime>, ApiError> {
    row.try_get::<Option<NaiveDateTime>, _>(column)
        .map_err(|_| decode_error(column))
}

fn col_json(row: &sqlx::postgres::PgRow, column: &str) -> Result<Value, ApiError> {
    row.try_get::<Value, _>(column)
        .map_err(|_| decode_error(column))
}

fn col_opt_json(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<Value>, ApiError> {
    row.try_get::<Option<Value>, _>(column)
        .map_err(|_| decode_error(column))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(entries: &[(&str, Value)]) -> Map<String, Value> {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert((*key).to_owned(), value.clone());
        }
        map
    }

    #[test]
    fn otp_fields_are_not_required_on_initiate() {
        let rail_id = Uuid::now_v7();
        let field = |key: &str, field_type: &str, regex: &str, length: i32| {
            visible_rails::RailFieldRecord {
                key: key.to_owned(),
                field_type: field_type.to_owned(),
                label_ar: key.to_owned(),
                label_en: key.to_owned(),
                placeholder_ar: None,
                placeholder_en: None,
                checksum: None,
                regex: Some(regex.to_owned()),
                min_length: Some(length),
                max_length: Some(length),
                required: Some(true),
                options_json: None,
                sensitivity: "SENSITIVE".to_owned(),
                normalizer: None,
            }
        };
        let metadata = visible_rails::CheckoutMetadata {
            rails: Vec::new(),
            routes: Vec::new(),
            credential_sets: Vec::new(),
            commission_profiles: Vec::new(),
            rail_fields: std::collections::HashMap::from([(
                rail_id,
                vec![
                    field("customer_mobile", "PHONE", "^09[0-9]{8}$", 10),
                    field("otp", "OTP", "^[0-9]{4}$", 4),
                ],
            )]),
            gateway_timezone: "Africa/Tripoli".to_owned(),
            routing_policy: visible_rails::RouteHealthRouting::default(),
            support_config: None,
            active_gateway_versions: std::collections::HashMap::new(),
            gateway_session_ttls: std::collections::HashMap::new(),
        };

        let mut mobile_only = form(&[("customer_mobile", json!("0912345678"))]);
        validate_rail_form(&metadata, rail_id, &mut mobile_only)
            .expect("a mobile-only initiate form is accepted; OTP is not an initial field");

        // An OTP-typed field stored on rail_fields is not validated at initiate; the confirm
        // request body validates `otp` with ^\d{4,8}$.
        let mut with_invalid_otp = form(&[
            ("customer_mobile", json!("0912345678")),
            ("otp", json!("123")),
        ]);
        validate_rail_form(&metadata, rail_id, &mut with_invalid_otp)
            .expect("invalid OTP is ignored on initiate and checked on confirm");

        let error = super::super::confirm_writes::parse_confirm_body(Some(&json!({
            "otp": "123",
            "idempotencyKey": "abcdefgh",
        })))
        .expect_err("confirm still rejects a bad OTP");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        let details = error.details.expect("details");
        assert_eq!(details[0]["path"], json!(["otp"]));
        assert_eq!(details[0]["code"], json!("invalid_format"));
    }

    // ---- TTL ---------------------------------------------------------------------------

    #[test]
    fn route_is_registered_with_the_checkout_public_policy() {
        let routes = routes();
        assert_eq!(routes.len(), 1);
        let policy = &routes[0].policy;
        assert_eq!(policy.method, "POST");
        assert_eq!(policy.path, INITIATE_PATH);
        assert_eq!(policy.channel, Channel::Checkout);
        assert_eq!(policy.authn, Authn::None);
        assert_eq!(policy.rate_class, RateClass::Public);
        assert_eq!(policy.ts_origin, INITIATE_TS_ORIGIN);
        assert_eq!(
            policy.body,
            BodyRule::Json {
                limit: pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT,
            }
        );
        assert!(matches!(routes[0].handler, Handler::Custom(_)));
        assert!(matches!(routes[0].guard, PrincipalGuard::None));
    }

    #[test]
    fn ttl_uses_the_platform_ceiling_of_the_collection_mode() {
        assert_eq!(platform_ttl_ceiling(Some("OTP_PULL")), 1_200);
        assert_eq!(platform_ttl_ceiling(Some("REDIRECT")), 1_800);
        assert_eq!(platform_ttl_ceiling(Some("QR_DISPLAY")), 900);
        assert_eq!(platform_ttl_ceiling(Some("MANUAL")), 86_400);
        // `PLATFORM_TTL_CEILINGS[mode] ?? 1200`
        assert_eq!(platform_ttl_ceiling(Some("UNKNOWN_MODE")), 1_200);
        assert_eq!(platform_ttl_ceiling(None), 1_200);
    }

    #[test]
    fn ttl_is_the_smaller_of_the_ceiling_and_the_gateway_session() {
        assert_eq!(ttl_seconds(Some("REDIRECT"), None), 1_800);
        assert_eq!(ttl_seconds(Some("REDIRECT"), Some(600)), 600);
        // A gateway session longer than the platform ceiling is capped by the ceiling.
        assert_eq!(ttl_seconds(Some("OTP_PULL"), Some(7_200)), 1_200);
        assert_eq!(ttl_seconds(None, None), 1_200);
    }

    // ---- fingerprint -------------------------------------------------------------------

    #[test]
    fn fingerprint_drops_absent_and_empty_parts_and_joins_with_a_pipe() {
        // sha256("1.2.3.4|8f14e45f-ceea-467a-9e4a-0b0a1b2c3d4e")
        assert_eq!(
            fingerprint(&[
                Some("1.2.3.4"),
                None,
                Some("8f14e45f-ceea-467a-9e4a-0b0a1b2c3d4e"),
            ]),
            "199bd2d0fbaea945c2996b67cf95346a1be27ca75ac45e77a5c97809a61cdf66"
        );
        // `Boolean("")` is false, so an empty user agent is dropped, not joined as "".
        assert_eq!(
            fingerprint(&[
                Some("1.2.3.4"),
                Some(""),
                Some("8f14e45f-ceea-467a-9e4a-0b0a1b2c3d4e")
            ]),
            "199bd2d0fbaea945c2996b67cf95346a1be27ca75ac45e77a5c97809a61cdf66"
        );
        // sha256("1.2.3.4|Mozilla/5.0|8f14e45f-ceea-467a-9e4a-0b0a1b2c3d4e")
        assert_eq!(
            fingerprint(&[
                Some("1.2.3.4"),
                Some("Mozilla/5.0"),
                Some("8f14e45f-ceea-467a-9e4a-0b0a1b2c3d4e"),
            ]),
            "947da525089dee1244c8369173e6fe9e12db89b9069cb04972dc46a490f47596"
        );
        assert_eq!(
            fingerprint(&[None, None]),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    // ---- body --------------------------------------------------------------------------

    fn issue_paths(error: &ApiError) -> Vec<String> {
        error
            .details
            .as_ref()
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        item.get("path")
                            .and_then(Value::as_array)
                            .map(|path| {
                                path.iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(".")
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn issue_codes(error: &ApiError) -> Vec<String> {
        error
            .details
            .as_ref()
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        item.get("code")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn body_defaults_form_data_and_accepts_a_valid_request() {
        let body = json!({ "railCode": "edfali_otp", "idempotencyKey": "idem-12345678" });
        let parsed = parse_initiate_body(Some(&body)).expect("valid body");
        assert_eq!(parsed.rail_code, "edfali_otp");
        assert_eq!(parsed.idempotency_key, "idem-12345678");
        assert_eq!(parsed.sub_mode, None);
        assert!(parsed.form_data.is_empty());
    }

    #[test]
    fn body_reports_every_zod_issue_in_shape_order() {
        let body = json!({ "railCode": "a" });
        let error = parse_initiate_body(Some(&body)).expect_err("invalid body");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        assert_eq!(error.message, "Invalid request data");
        // railCode too short, idempotencyKey missing (in shape order).
        assert_eq!(issue_paths(&error), vec!["railCode", "idempotencyKey"]);
        assert_eq!(issue_codes(&error), vec!["too_small", "invalid_type"]);
        let details = error.details.expect("details");
        assert_eq!(
            details[0]["message"],
            json!("Too small: expected string to have >=2 characters")
        );
        assert_eq!(
            details[1]["message"],
            json!("Invalid input: expected string, received undefined")
        );
    }

    #[test]
    fn body_reports_length_and_pattern_independently() {
        let body = json!({ "railCode": "ab", "subMode": "", "idempotencyKey": "12345678" });
        let error = parse_initiate_body(Some(&body)).expect_err("invalid body");
        assert_eq!(
            issue_paths(&error),
            vec!["subMode", "subMode"],
            "zod records the length and the pattern failure of one value"
        );
        assert_eq!(issue_codes(&error), vec!["too_small", "invalid_format"]);
    }

    #[test]
    fn body_rejects_unknown_keys_last() {
        let body = json!({ "railCode": "ab", "idempotencyKey": "12345678", "b": 1, "a": 2 });
        let error = parse_initiate_body(Some(&body)).expect_err("unknown keys");
        assert_eq!(issue_paths(&error), vec![""]);
        assert_eq!(issue_codes(&error), vec!["unrecognized_keys"]);
        assert_eq!(
            error.details.expect("details")[0]["message"],
            json!("Unrecognized keys: \"b\", \"a\"")
        );
    }

    #[test]
    fn body_rejects_a_bad_idempotency_key_and_a_non_object_form() {
        let body = json!({ "railCode": "ab", "idempotencyKey": "bad key!!", "formData": [1] });
        let error = parse_initiate_body(Some(&body)).expect_err("invalid body");
        assert_eq!(issue_paths(&error), vec!["formData", "idempotencyKey"]);
        assert_eq!(issue_codes(&error), vec!["invalid_type", "invalid_format"]);
    }

    #[test]
    fn body_rejects_a_missing_or_non_object_body() {
        let error = parse_initiate_body(None).expect_err("no body");
        assert_eq!(issue_paths(&error), vec![""]);
        assert_eq!(issue_codes(&error), vec!["invalid_type"]);

        let error = parse_initiate_body(Some(&json!(["not", "an", "object"]))).expect_err("array");
        assert_eq!(
            error.details.expect("details")[0]["message"],
            json!("Invalid input: expected object, received array")
        );
    }

    #[test]
    fn body_rejects_a_form_key_longer_than_64_units() {
        let long = "a".repeat(65);
        let mut form_data = Map::new();
        form_data.insert(long.clone(), json!(1));
        let body = json!({
            "railCode": "ab",
            "idempotencyKey": "12345678",
            "formData": Value::Object(form_data),
        });
        let error = parse_initiate_body(Some(&body)).expect_err("long key");
        assert_eq!(issue_paths(&error), vec![format!("formData.{long}")]);
        assert_eq!(issue_codes(&error), vec!["invalid_key"]);
    }

    // ---- customer facts -----------------------------------------------------------------

    #[test]
    fn customer_aliases_are_read_in_order_and_trimmed() {
        let form = form(&[
            ("phone", json!("  0912345678 ")),
            ("mobile", json!("0911111111")),
            ("card_alias", json!("WALLET")),
            ("name", json!("  Ayman  ")),
        ]);
        assert_eq!(customer_phone_of(&form).as_deref(), Some("0912345678"));
        assert_eq!(customer_card_alias_of(&form).as_deref(), Some("WALLET"));
        assert_eq!(customer_name_of(&form).as_deref(), Some("Ayman"));
        assert_eq!(customer_wallet_of(&form), None);
    }

    #[test]
    fn masked_phone_keeps_the_last_four_characters() {
        assert_eq!(
            masked_phone(&form(&[("phone", json!("0912345678"))])),
            "******5678"
        );
        assert_eq!(
            masked_phone(&form(&[("customer_mobile", json!("1234"))])),
            "1234"
        );
        // A null `phone` falls through to `customer_mobile` (`??` is nullish, not missing).
        assert_eq!(
            masked_phone(&form(&[
                ("phone", Value::Null),
                ("customer_mobile", json!("0912345678")),
            ])),
            "******5678"
        );
        assert_eq!(masked_phone(&form(&[("phone", json!(123))])), "");
        assert_eq!(masked_phone(&Map::new()), "");
    }

    #[test]
    fn masked_fields_drop_pan_class_keys_and_keep_the_last_four() {
        let form = form(&[
            ("phone", json!("0912345678")),
            ("PAN", json!("4111111111111111")),
            ("cvv", json!("123")),
            ("note", json!("ab")),
            ("attempts", json!(3)),
        ]);
        let masked = masked_customer_fields(&form);
        assert_eq!(masked["phone"], json!("******5678"));
        assert_eq!(masked["note"], json!("**"));
        assert_eq!(masked["attempts"], json!(3));
        assert!(!masked.contains_key("PAN"));
        assert!(!masked.contains_key("cvv"));
        // The original map is not mutated.
        assert_eq!(form["PAN"], json!("4111111111111111"));
    }

    // ---- gateway fee --------------------------------------------------------------------

    #[test]
    fn gateway_fee_follows_the_route_cost_model() {
        let cost_model = json!({ "flat": "0.5000", "percent": "1.5" });
        assert_eq!(
            gateway_fee_for_route(&cost_model, Decimal::from(100)),
            "2.0000"
        );
        // No cost model books no gateway fee.
        assert_eq!(
            gateway_fee_for_route(&Value::Null, Decimal::from(100)),
            "0.0000"
        );
        // min/max clamp the result.
        let clamped = json!({ "flat": "0.1", "min": "1", "max": "2" });
        assert_eq!(
            gateway_fee_for_route(&clamped, Decimal::from(100)),
            "1.0000"
        );
        let capped = json!({ "flat": "9", "max": "2" });
        assert_eq!(gateway_fee_for_route(&capped, Decimal::from(100)), "2.0000");
    }

    #[test]
    fn gateway_fee_uses_the_matching_tier_of_a_hybrid_model() {
        let cost_model = json!({
            "calc_type": "HYBRID",
            "tiers": [
                { "up_to": "50", "flat": "1" },
                { "up_to": "500", "flat": "3", "percent": "1" }
            ]
        });
        // 100 <= 50? no → 100 <= 500 → 3 + 100 * 1 / 100 = 4.
        assert_eq!(
            gateway_fee_for_route(&cost_model, Decimal::from(100)),
            "4.0000"
        );
        assert_eq!(
            gateway_fee_for_route(&cost_model, Decimal::from(10)),
            "1.0000"
        );
    }

    // ---- client action ------------------------------------------------------------------

    fn fallback<'a>(mode_expires: &'a str, reference: &'a str) -> FallbackAction<'a> {
        FallbackAction {
            expires_at: mode_expires,
            attempt_id: "attempt-1",
            attempt_reference: reference,
            merchant_id: "merchant-1",
            amount: "100.0000",
            currency: "LYD",
            masked_phone: "******5678",
            widget: None,
            redirect: None,
            instructions_ar: Some("تعليمات"),
            instructions_en: Some("Instructions"),
        }
    }

    #[test]
    fn otp_pull_action_carries_the_fallback_limits() {
        let action = build_client_action(
            Some("OTP_PULL"),
            &fallback("2026-11-28T10:00:00.000Z", "ORD-1"),
        );
        assert_eq!(action["kind"], json!("SHOW_OTP_FORM"));
        assert_eq!(action["otp_length"], json!(4));
        assert_eq!(action["max_attempts"], json!(3));
        assert_eq!(action["resend_cooldown_seconds"], json!(60));
        assert_eq!(action["masked_phone"], json!("******5678"));
        assert_eq!(action["expires_at"], json!("2026-11-28T10:00:00.000Z"));
    }

    #[test]
    fn redirect_action_defaults_the_method_target_and_url() {
        let mut payload = fallback("2026-11-28T10:00:00.000Z", "ORD-1");
        payload.redirect = Some(RedirectDefinition {
            method: "GET".to_owned(),
            target: "NEW_WINDOW".to_owned(),
        });
        let action = build_client_action(Some("REDIRECT"), &payload);
        assert_eq!(action["kind"], json!("HTTP_REDIRECT"));
        assert_eq!(action["method"], json!("GET"));
        assert_eq!(action["url"], json!(""));
        assert_eq!(action["form_fields"], json!({}));
        assert_eq!(action["target"], json!("NEW_WINDOW"));
        assert_eq!(action["return_token"], json!("ORD-1"));

        payload.redirect = Some(RedirectDefinition {
            method: "POST_FORM".to_owned(),
            target: "SAME_WINDOW".to_owned(),
        });
        let action = build_client_action(Some("REDIRECT"), &payload);
        assert_eq!(action["method"], json!("POST_FORM"));

        // No redirect row: GET / SAME_WINDOW.
        let bare = fallback("2026-11-28T10:00:00.000Z", "ORD-1");
        let action = build_client_action(Some("REDIRECT"), &bare);
        assert_eq!(action["method"], json!("GET"));
        assert_eq!(action["target"], json!("SAME_WINDOW"));
    }

    #[test]
    fn embedded_action_serialises_the_iframe_sandbox() {
        let mut payload = fallback("2026-11-28T10:00:00.000Z", "ORD-1");
        payload.widget = Some(WidgetDefinition {
            script_urls: json!(["https://cdn.example/sdk.js"]),
            script_sri_hashes: json!(["sha384-x"]),
            config_template: json!({ "merchant": "M1" }),
            allowed_origins: json!(["https://gateway.example"]),
            iframe_sandbox_attrs: json!(["allow-scripts"]),
            sdk_driver: Some("CARD_WIDGET".to_owned()),
        });
        let action = build_client_action(Some("EMBEDDED"), &payload);
        assert_eq!(action["kind"], json!("RENDER_EMBEDDED"));
        assert_eq!(action["sdk_driver"], json!("CARD_WIDGET"));
        assert_eq!(action["iframe_sandbox"], json!("[\"allow-scripts\"]"));
        assert_eq!(action["config"]["merchant"], json!("M1"));
        assert_eq!(action["config"]["amount"], json!("100.0000"));
        assert_eq!(action["config"]["currency"], json!("LYD"));
        assert_eq!(action["config"]["reference"], json!("ORD-1"));
        assert_eq!(action["config"]["attemptId"], json!("attempt-1"));
        assert_eq!(action["config"]["merchantId"], json!("merchant-1"));
        assert_eq!(action["container_id"], json!("pg-embedded-ORD-1"));
        assert_eq!(action["iframe_src"], Value::Null);
    }

    #[test]
    fn embedded_action_supports_an_iframe_url_and_a_safe_container_id() {
        let mut payload = fallback("2026-11-28T10:00:00.000Z", "ORD/1 2");
        payload.widget = Some(WidgetDefinition {
            script_urls: json!([]),
            script_sri_hashes: json!([]),
            config_template: json!({ "iframeSrc": "https://widget.example/frame" }),
            allowed_origins: json!([]),
            iframe_sandbox_attrs: json!(["allow-scripts"]),
            sdk_driver: None,
        });
        let action = build_client_action(Some("EMBEDDED"), &payload);
        assert_eq!(action["container_id"], json!("pg-embedded-ORD-1-2"));
        assert_eq!(action["iframe_src"], json!("https://widget.example/frame"));
        assert_eq!(action["sdk_driver"], json!(""));
        assert_eq!(action["script_urls"], json!([]));
    }

    #[test]
    fn qr_and_push_actions_render_the_instructions() {
        let qr = build_client_action(
            Some("QR_DISPLAY"),
            &fallback("2026-11-28T10:00:00.000Z", "ORD-1"),
        );
        assert_eq!(qr["kind"], json!("SHOW_QR_OR_CODE"));
        assert_eq!(qr["pay_code"], json!("ORD-1"));
        assert_eq!(qr["instructions_en"], json!("Instructions"));
        assert_eq!(qr["deep_link_url"], Value::Null);

        let push = build_client_action(
            Some("PAY_CODE"),
            &fallback("2026-11-28T10:00:00.000Z", "ORD-1"),
        );
        assert_eq!(push["kind"], json!("SHOW_PUSH_OR_TRANSFER"));
        assert_eq!(push["payment_reference"], json!("ORD-1"));
        assert_eq!(push["cancel_supported"], json!(true));
        assert_eq!(push["proof_upload_allowed"], json!(false));

        // An absent collection mode falls into the TS `default` branch.
        let other = build_client_action(None, &fallback("2026-11-28T10:00:00.000Z", "ORD-1"));
        assert_eq!(other["kind"], json!("SHOW_PUSH_OR_TRANSFER"));
    }

    #[test]
    fn engine_otp_action_overrides_the_fallback_but_keeps_the_limits() {
        let fallback = build_client_action(
            Some("OTP_PULL"),
            &fallback("2026-11-28T10:00:00.000Z", "ORD-1"),
        );
        let engine = json!({ "kind": "SHOW_OTP_FORM", "otp_length": 6 });
        let merged = merge_otp_action(&fallback, &engine);
        assert_eq!(merged["otp_length"], json!(6));
        // The gateway-specific limits the engine did not supply survive.
        assert_eq!(merged["max_attempts"], json!(3));
        assert_eq!(merged["resend_cooldown_seconds"], json!(60));
        assert_eq!(merged["masked_phone"], json!("******5678"));
        // `kind` keeps its original position (JavaScript spread semantics).
        let keys: Vec<&str> = merged
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys.first(), Some(&"kind"));
    }

    #[test]
    fn engine_action_is_flattened_to_the_flat_kind_contract() {
        let action = client_action_payload(&json!({
            "type": "HTTP_REDIRECT",
            "payload": { "method": "GET", "url": "https://gateway.example/pay" },
        }));
        assert_eq!(action["kind"], json!("HTTP_REDIRECT"));
        assert_eq!(action["url"], json!("https://gateway.example/pay"));
        // An unknown/missing type falls back to the OTP kind.
        let unknown = client_action_payload(&json!({ "type": "SOMETHING_ELSE", "payload": {} }));
        assert_eq!(unknown["kind"], json!("SHOW_OTP_FORM"));
    }

    // ---- replay ------------------------------------------------------------------------

    #[test]
    fn replay_body_matches_the_ts_shape() {
        let existing = ReplayAttempt {
            id: Uuid::nil(),
            reference: "ORD-1".to_owned(),
            status: "AWAITING_CUSTOMER".to_owned(),
            client_action: Some(json!({"kind": "SHOW_OTP_FORM", "masked_phone": "****1234"})),
            public_outputs: Some(json!({"actionType": "SHOW_OTP_FORM"})),
        };
        assert_eq!(
            replay_body(&existing),
            json!({
                "attemptId": "00000000-0000-0000-0000-000000000000",
                "reference": "ORD-1",
                "status": "AWAITING_CUSTOMER",
                "clientAction": {"kind": "SHOW_OTP_FORM", "masked_phone": "****1234"},
                "publicOutputs": {"actionType": "SHOW_OTP_FORM"},
            })
        );
    }

    // ---- guard outcome ------------------------------------------------------------------

    #[derive(Debug)]
    #[allow(dead_code)]
    enum FakeOutcome {
        Allow,
        Block,
        Hold,
        CaseOnly,
    }

    #[test]
    fn guard_outcome_names_compare_with_the_ts_wire_names() {
        assert_eq!(outcome_name(&FakeOutcome::Block), "BLOCK");
        assert_eq!(outcome_name(&FakeOutcome::Hold), "HOLD");
        assert_eq!(outcome_name(&FakeOutcome::Allow), "ALLOW");
        // A string-valued outcome (Debug prints the quotes) normalises the same way.
        assert_eq!(outcome_name(&"BLOCK"), "BLOCK");
    }

    // ---- idempotent replay -------------------------------------------------------------

    #[test]
    fn a_guard_replay_error_is_served_from_the_winner_lookup() {
        // The guard joins the caller's transaction, so the TS `ALLOW` replay decision becomes this
        // error; the route must recognise it and serve the winner instead of a `500`.
        let error = guard_api_error(pg_guard::GuardError::idempotent_replay());
        assert_eq!(error.status, 500);
        assert_eq!(error.code, "IDEMPOTENT_REPLAY");
        assert!(is_replay_guard_error(&error));
        assert!(!is_unique_guard_error(&error));

        let unique = pg_guard::GuardError {
            sqlstate: Some("23505".to_owned()),
            ..pg_guard::GuardError::new(500, "SERVER_ERROR", "Internal server error")
        };
        let unique = guard_api_error(unique);
        assert!(is_unique_guard_error(&unique));
        assert!(!is_replay_guard_error(&unique));

        let blocked = guard_api_error(pg_guard::GuardError::payment_link_expired());
        assert!(!is_replay_guard_error(&blocked));
        assert!(!is_unique_guard_error(&blocked));
    }

    // ---- commerce gates -----------------------------------------------------------------

    #[test]
    fn commerce_gate_reports_the_first_inactive_status() {
        assert!(assert_commerce_active("ACTIVE", "ACTIVE", "ACTIVE").is_ok());
        assert!(assert_commerce_active("active", " ACTIVE ", "ACTIVE").is_ok());

        let merchant =
            assert_commerce_active("SUSPENDED", "ACTIVE", "ACTIVE").expect_err("merchant");
        assert_eq!(merchant.status, 409);
        assert_eq!(merchant.code, "MERCHANT_NOT_ACTIVE");
        assert_eq!(
            merchant.details.expect("details")["merchantStatus"],
            json!("SUSPENDED")
        );

        let application =
            assert_commerce_active("ACTIVE", "SUSPENDED", "ACTIVE").expect_err("application");
        assert_eq!(application.code, "APPLICATION_NOT_ACTIVE");

        let wallet = assert_commerce_active("ACTIVE", "ACTIVE", "FROZEN").expect_err("wallet");
        assert_eq!(wallet.code, "WALLET_NOT_ACTIVE");
    }

    // ---- body reader (pure part) --------------------------------------------------------

    #[test]
    fn empty_form_key_and_token_helpers_agree_with_js_lengths() {
        assert_eq!(js_len("abc"), 3);
        // An astral character is two UTF-16 code units.
        assert_eq!(js_len("🦀"), 2);
        assert!(matches_token("a_b-9", TOKEN_PATTERN));
        assert!(!matches_token("a.b", TOKEN_PATTERN));
        assert!(matches_token("a.b:c-d_9", IDEMPOTENCY_PATTERN));
        assert!(!matches_token("a b", IDEMPOTENCY_PATTERN));
        assert_eq!(mask_identifier("  abcd  "), "****");
        assert_eq!(mask_identifier("abc"), "***");
    }
}
