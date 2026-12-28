//! `GET /internal/checkout/pay/:linkKey` — the payer summary.
//!
//! Port of `core-back/api/internal/checkout.ts:1158-1283` plus the helpers it uses:
//! `loadCatalog`/`VisibleRailsResolver` (`visible_rails.rs`), `buildBreakdown`,
//! `commissionForProfile`, `commissionTiers`, `splitRatio`, `fieldInputType`, `fieldOptions` and
//! `buildCheckoutSupportConfig`.
//!
//! Money rules copied from the TS code: the commission is computed once and rounded once to the
//! money scale with the profile's `roundingMode`; every other figure is exact subtraction, so
//! `commission + merchant == amount` (or `amount + surcharge == total`) with no residue.
//! `Decimal` throughout; no float.
//!
//! Deviation (review marker): the TS top-level `fee` uses `profiles[0]` of an unordered
//! `findMany(where id in …)`. This port uses the commission profile of the first visible rail,
//! which is deterministic. With one effective profile per rail (the seeded shape) the two agree.
//!
//! S-SEC-08: `redirectUrl` is `allowedRedirectUrl(link.redirectUrl, application.redirectDomainAllowlist)`
//! (`core-back/lib/redirectAllowlist.ts`); an off-list or unallowlisted stored link returns `null`.

#![forbid(unsafe_code)]

use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use super::visible_rails::{
    self, evaluate_daily_cap, rounding_mode, CheckoutMetadata, CommissionProfileRecord, VisibleRail,
};
use super::{assert_plane_matches, count_unknown_attempts, load_link_cached, path_param, PAY_PATH};
use crate::http;
use crate::routes::common::{json_ok, money4};
use crate::routes::merchant::commerce_writes::allowed_redirect_url;
use crate::routes::HandlerFuture;
use crate::state::AppState;
use pg_http::ApiError;

const MONEY_SCALE: u32 = 4;

/// One commission profile with the pricing columns `buildBreakdown` reads.
pub(super) struct ProfileFees {
    pub(super) calc_type: String,
    pub(super) flat_fee: Decimal,
    pub(super) percentage_rate: Decimal,
    pub(super) min_fee: Decimal,
    pub(super) max_fee: Option<Decimal>,
    pub(super) tiers_json: Option<Value>,
    pub(super) rounding_mode: Option<String>,
}

impl From<&CommissionProfileRecord> for ProfileFees {
    fn from(record: &CommissionProfileRecord) -> Self {
        Self {
            calc_type: record.calc_type.clone(),
            flat_fee: record.flat_fee,
            percentage_rate: record.percentage_rate,
            min_fee: record.min_fee,
            max_fee: record.max_fee,
            tiers_json: record.tiers_json.clone(),
            rounding_mode: record.rounding_mode.clone(),
        }
    }
}

/// `CommissionBreakdown`.
pub(super) struct Breakdown {
    commission: String,
    payer_surcharge: String,
    total_charged: String,
    merchant_credited: String,
    fee_bearer: String,
}

impl Breakdown {
    #[must_use]
    pub(super) fn api_json(&self) -> Value {
        self.json()
    }

    fn json(&self) -> Value {
        json!({
            "commission": self.commission,
            "payerSurcharge": self.payer_surcharge,
            "totalCharged": self.total_charged,
            "merchantCredited": self.merchant_credited,
            "feeBearer": self.fee_bearer,
        })
    }
}

/// `GET /internal/checkout/pay/:linkKey`.
pub(super) fn pay_link<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let link_key =
            match super::link_key_parameter(path_param(PAY_PATH, request.path(), "linkKey")) {
                Ok(link_key) => link_key,
                Err(error) => return http::error_response(request, error),
            };
        let link = match load_link_cached(&state.pools.main, &link_key).await {
            Ok(Some(link)) => link,
            Ok(None) => {
                return http::error_response(
                    request,
                    ApiError::new(
                        404,
                        "PAYMENT_LINK_NOT_FOUND",
                        "The payment link does not exist",
                    ),
                )
            }
            Err(error) => return http::error_response(request, error),
        };
        if let Err(error) = assert_plane_matches(state, &link) {
            return http::error_response(request, error);
        }
        let env = state.config.execution_plane.as_str();
        let now = chrono::Utc::now();
        let unknown_count = if !link.infinite_use
            && link.active_locked_count > 0
            && link.confirmed_count.max(0) + link.active_locked_count.max(0)
                >= link.use_count.max(0)
        {
            count_unknown_attempts(&state.pools.main, link.id)
                .await
                .unwrap_or(0)
        } else {
            0
        };
        let availability = evaluate_link_availability(&link, now.naive_utc(), unknown_count);
        let metadata = match visible_rails::load_metadata(&state.pools.main).await {
            Ok(metadata) => metadata,
            Err(error) => return http::error_response(request, error),
        };
        let (rails, visible_rails_raw, excluded_rails, default_fee, provider, has_emulated_rail) =
            if availability.can_pay {
                let processed = if metadata.any_route_has_daily_cap() {
                    match visible_rails::load_daily_processed(
                        &state.pools.main,
                        now,
                        &metadata.gateway_timezone,
                    )
                    .await
                    {
                        Ok(processed) => Some(processed),
                        Err(error) => return http::error_response(request, error),
                    }
                } else {
                    None
                };
                let catalog = visible_rails::catalog_from_metadata(&metadata, processed.as_deref());
                let input = visible_rails::VisibleInput {
                    application_id: link.application_id,
                    merchant_id: link.merchant_id,
                    risk_tier: &link.merchant_risk_tier,
                    application_rail_whitelist: link.application_rail_whitelist.as_ref(),
                    amount: link.amount,
                    currency: &link.currency,
                    link_rail_whitelist: link.rail_whitelist.as_ref(),
                    canary_key: &link.key,
                    environment: env,
                };
                let visible =
                    visible_rails::resolve(&input, &catalog, &metadata.routing_policy, now);
                let rail_ids: Vec<Uuid> = visible.rails.iter().map(|rail| rail.rail.id).collect();
                let rail_fields = rail_fields_for_visible(&metadata, &rail_ids);
                let profile_fees: std::collections::HashMap<Uuid, ProfileFees> = visible
                    .rails
                    .iter()
                    .map(|rail| {
                        (
                            rail.commission_profile.id,
                            ProfileFees::from(&rail.commission_profile),
                        )
                    })
                    .collect();
                let rails = visible
                    .rails
                    .iter()
                    .map(|rail| visible_rail_json(rail, &rail_fields, &profile_fees, &link))
                    .collect::<Vec<_>>();
                let default_fee = visible
                    .rails
                    .first()
                    .and_then(|rail| profile_fees.get(&rail.commission_profile.id))
                    .map_or_else(
                        || fallback_breakdown(&link),
                        |fees| build_breakdown(&link, fees),
                    );
                let provider = visible
                    .rails
                    .iter()
                    .flat_map(|rail| rail.routes.iter())
                    .next()
                    .map(|ranked| provider_identity_json(&ranked.route, env))
                    .unwrap_or(Value::Null);
                let has_emulated_rail = visible.rails.iter().any(|rail| {
                    rail.routes
                        .iter()
                        .any(|ranked| route_supports_sandbox_inspector(&ranked.route, env))
                });
                (
                    rails,
                    true,
                    visible.excluded.clone(),
                    default_fee,
                    provider,
                    has_emulated_rail,
                )
            } else {
                (
                    Vec::new(),
                    false,
                    Vec::new(),
                    fallback_breakdown(&link),
                    Value::Null,
                    false,
                )
            };
        let support_config = build_checkout_support_config(metadata.support_config.as_ref(), &link);

        let split_percent = if link.fee_bearer == "SPLIT" {
            let ratio = split_ratio(link.split_ratio_json.as_ref());
            Value::String(
                (ratio * Decimal::from(100))
                    .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
                    .to_string(),
            )
        } else {
            Value::Null
        };
        let allowlisted_hosts: Vec<String> = link
            .application_redirect_allowlist
            .as_ref()
            .and_then(Value::as_array)
            .map(|entries| entries.iter().map(json_string).collect())
            .unwrap_or_default();
        let expires_at = link
            .expires_at
            .map_or(Value::Null, |value| Value::String(super::iso_naive(value)));

        let mut body = Map::new();
        // Field order is the TS object literal (`checkout.ts:1253`).
        body.insert("supportConfig".to_owned(), support_config);
        body.insert("env".to_owned(), Value::String(env.to_owned()));
        body.insert("executionPlane".to_owned(), Value::String(env.to_owned()));
        body.insert("provider".to_owned(), provider);
        body.insert("testMode".to_owned(), Value::Bool(env == "SANDBOX"));
        if env == "SANDBOX" {
            // Structured localization key (never server-authored free prose): the payer portal
            // translates it through its catalogue and falls back to the same canonical key.
            body.insert(
                "testModeNotice".to_owned(),
                json!({ "key": "Test mode — no real money will be charged" }),
            );
        }
        body.insert("linkKey".to_owned(), Value::String(link.key.clone()));
        body.insert(
            "merchantTradeName".to_owned(),
            Value::String(link.merchant_trade_name.clone()),
        );
        body.insert("merchantLogoUrl".to_owned(), Value::Null);
        body.insert(
            "title".to_owned(),
            link.title.clone().map_or(Value::Null, Value::String),
        );
        body.insert(
            "description".to_owned(),
            link.description.clone().map_or(Value::Null, Value::String),
        );
        body.insert(
            "amount".to_owned(),
            Value::String(money4(Some(link.amount))),
        );
        body.insert("currency".to_owned(), Value::String(link.currency.clone()));
        body.insert(
            "feeBearerMode".to_owned(),
            Value::String(link.fee_bearer.clone()),
        );
        body.insert(
            "baseAmount".to_owned(),
            Value::String(money4(Some(link.amount))),
        );
        body.insert(
            "feeAmount".to_owned(),
            Value::String(default_fee.commission.clone()),
        );
        body.insert(
            "totalAmount".to_owned(),
            Value::String(default_fee.total_charged.clone()),
        );
        body.insert(
            "merchantAmount".to_owned(),
            Value::String(default_fee.merchant_credited.clone()),
        );
        body.insert("splitPercent".to_owned(), split_percent);
        body.insert("visibleRails".to_owned(), Value::Array(rails));
        body.insert("excludedRails".to_owned(), Value::Array(excluded_rails));
        body.insert("expiresAt".to_owned(), expires_at);
        body.insert("status".to_owned(), Value::String(link.state.clone()));
        body.insert("canPay".to_owned(), Value::Bool(availability.can_pay));
        body.insert(
            "unavailabilityReason".to_owned(),
            availability
                .reason
                .map_or(Value::Null, |code| Value::String(code.to_owned())),
        );
        body.insert(
            "entityStatus".to_owned(),
            availability
                .entity_status
                .map_or(Value::Null, |status| Value::String(status.to_owned())),
        );
        body.insert("infiniteUse".to_owned(), Value::Bool(link.infinite_use));
        body.insert("useCount".to_owned(), json!(link.use_count.max(0)));
        body.insert(
            "confirmedCount".to_owned(),
            json!(link.confirmed_count.max(0)),
        );
        body.insert(
            "activeLockedCount".to_owned(),
            json!(link.active_locked_count.max(0)),
        );
        body.insert("unknownCount".to_owned(), json!(unknown_count));
        body.insert(
            "availableSlots".to_owned(),
            availability
                .available_slots
                .map_or(Value::Null, |v| json!(v)),
        );
        // S-SEC-08: never hand the payer a redirect that is not on the application allowlist,
        // even if the link was stored before the creation-time check existed.
        body.insert(
            "redirectUrl".to_owned(),
            summary_redirect_url(
                link.redirect_url.as_deref(),
                link.application_redirect_allowlist.as_ref(),
            ),
        );
        body.insert(
            "allowlistedRedirectHosts".to_owned(),
            Value::Array(allowlisted_hosts.into_iter().map(Value::String).collect()),
        );
        // The Fake Rails inspector is only meaningful for an emulated provider route; an
        // official-sandbox-only link never receives the capability. Mixed links keep it per rail
        // and the frontend follows the selected rail's `sandboxInspectorEnabled`.
        let sandbox_capability = env == "SANDBOX" && visible_rails_raw && has_emulated_rail;
        body.insert(
            "sandboxInspectorEnabled".to_owned(),
            Value::Bool(sandbox_capability),
        );
        if sandbox_capability {
            let inspector = sandbox_inspector(&link).await;
            body.insert("sandboxInspector".to_owned(), inspector);
        }
        json_ok(&Value::Object(body))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LinkAvailability {
    can_pay: bool,
    reason: Option<&'static str>,
    entity_status: Option<String>,
    available_slots: Option<i32>,
}

/// Evaluates whether a payment link can accept a new attempt, using the exact same gate order as
/// `initiate_writes::ensure_link_usable` and `pg_guard`'s slot stage. Pure so unit tests cover
/// every merchant/application/wallet/link/slot combination without a database.
fn evaluate_link_availability(
    link: &super::LoadedLink,
    now: chrono::NaiveDateTime,
    unknown_count: i64,
) -> LinkAvailability {
    let available_slots = if link.infinite_use {
        None
    } else {
        Some(
            link.use_count
                .max(0)
                .saturating_sub(link.confirmed_count.max(0))
                .saturating_sub(link.active_locked_count.max(0)),
        )
    };
    let blocked = |reason: &'static str, entity_status: Option<String>| LinkAvailability {
        can_pay: false,
        reason: Some(reason),
        entity_status,
        available_slots,
    };

    let state = link.state.trim().to_ascii_uppercase();
    if state != "PENDING" {
        let reason = match state.as_str() {
            "COMPLETED" => "LINK_COMPLETED",
            "CANCELLED" => "LINK_CANCELLED",
            "EXPIRED" => "LINK_EXPIRED",
            _ => "PAYMENT_LINK_NOT_AVAILABLE",
        };
        return blocked(reason, Some(state));
    }
    if link.expires_at.is_some_and(|expires| expires <= now) {
        return blocked("LINK_EXPIRED", Some("EXPIRED".to_owned()));
    }

    // Pending merchants can still test on the separate Sandbox plane; SUSPENDED/REJECTED/CLOSED
    // merchants cannot accept payments on either plane.
    let merchant_status = link.merchant_status.trim().to_ascii_uppercase();
    let merchant_allowed =
        merchant_status == "ACTIVE" || (link.env != "LIVE" && merchant_status == "PENDING");
    if !merchant_allowed {
        let reason = match merchant_status.as_str() {
            "SUSPENDED" => "MERCHANT_SUSPENDED",
            "REJECTED" => "MERCHANT_BLOCKED",
            "CLOSED" => "MERCHANT_CLOSED",
            "PENDING" => "MERCHANT_PENDING",
            _ => "MERCHANT_NOT_ACTIVE",
        };
        return blocked(reason, Some(merchant_status));
    }

    let app_status = link.application_status.trim().to_ascii_uppercase();
    if app_status != "ACTIVE" {
        let reason = match app_status.as_str() {
            "SUSPENDED" => "APPLICATION_SUSPENDED",
            "CLOSED" => "APPLICATION_CLOSED",
            "PENDING" | "DRAFT" => "APPLICATION_PENDING",
            _ => "APPLICATION_NOT_ACTIVE",
        };
        return blocked(reason, Some(app_status));
    }

    let wallet_status = link.wallet_status.trim().to_ascii_uppercase();
    if wallet_status != "ACTIVE" {
        let reason = match wallet_status.as_str() {
            "FROZEN" => "WALLET_FROZEN",
            "CLOSED" => "WALLET_CLOSED",
            "PENDING" => "WALLET_PENDING",
            _ => "WALLET_NOT_ACTIVE",
        };
        return blocked(reason, Some(wallet_status));
    }

    if !link.infinite_use {
        let limit = link.use_count.max(0);
        let confirmed = link.confirmed_count.max(0);
        let locked = link.active_locked_count.max(0);
        if confirmed.saturating_add(locked) >= limit {
            let reason = if confirmed >= limit {
                "LINK_COMPLETED"
            } else if unknown_count > 0 {
                "UNKNOWN_IN_PROGRESS"
            } else if confirmed > 0 && locked > 0 {
                "LINK_SLOTS_IN_PROGRESS"
            } else {
                "PAYMENT_IN_PROGRESS"
            };
            return blocked(reason, None);
        }
    }

    LinkAvailability {
        can_pay: true,
        reason: None,
        entity_status: None,
        available_slots,
    }
}

/// `redirectUrl: allowedRedirectUrl(link.redirectUrl, link.applicationRedirectAllowlist)`
/// (`checkout.ts:1280`): a stored link that is off-list (or has no allowlist) shows no redirect.
fn summary_redirect_url(redirect_url: Option<&str>, allowlist: Option<&Value>) -> Value {
    allowed_redirect_url(redirect_url, allowlist).map_or(Value::Null, Value::String)
}

fn rail_fields_for_visible(metadata: &CheckoutMetadata, rail_ids: &[Uuid]) -> Vec<(Uuid, Value)> {
    let mut fields = Vec::new();
    for rail_id in rail_ids {
        let Some(entries) = metadata.rail_fields.get(rail_id) else {
            continue;
        };
        for entry in entries {
            if entry.field_type.eq_ignore_ascii_case("OTP") {
                continue;
            }
            let options = entry
                .options_json
                .as_ref()
                .and_then(Value::as_array)
                .map(|items| {
                    Value::Array(
                        items
                            .iter()
                            .map(|item| Value::String(json_string(item)))
                            .collect(),
                    )
                })
                .unwrap_or(Value::Null);
            let field = json!({
                "key": entry.key,
                "inputType": field_input_type(&entry.field_type),
                "labelAr": entry.label_ar,
                "labelEn": entry.label_en,
                "placeholderAr": entry.placeholder_ar,
                "placeholderEn": entry.placeholder_en,
                "regex": entry.regex,
                "minLength": entry.min_length,
                "maxLength": entry.max_length,
                "required": entry.required.unwrap_or(false),
                "options": options,
                "sensitivity": entry.sensitivity,
            });
            fields.push((*rail_id, field));
        }
    }
    fields
}

fn route_supports_sandbox_inspector(route: &visible_rails::RouteRecord, env: &str) -> bool {
    env == "SANDBOX"
        && route.provider_source == "EMULATED_FAKE_RAILS"
        && route.provider_environment == "EMULATOR"
}

fn provider_badge_key(source: &str, environment: &str) -> &'static str {
    match (source, environment) {
        ("EMULATED_FAKE_RAILS", "EMULATOR") => "emulated",
        ("OFFICIAL_PROVIDER", "SANDBOX") => "official-sandbox",
        ("OFFICIAL_PROVIDER", "PRODUCTION") => "official-live",
        _ => "unclassified",
    }
}

fn provider_identity_json(route: &visible_rails::RouteRecord, env: &str) -> Value {
    let family = route
        .gateway_provider_family
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| route.gateway_name.clone())
        .or_else(|| route.gateway_code.clone())
        .unwrap_or_default();
    json!({
        "family": family,
        "displayNameEn": family,
        "displayNameAr": family,
        "providerSource": route.provider_source,
        "providerEnvironment": route.provider_environment,
        "executionPlane": env,
        "badgeKey": provider_badge_key(&route.provider_source, &route.provider_environment),
        "gatewayCode": route.gateway_code,
        "gatewayName": route.gateway_name,
    })
}

fn visible_rail_json(
    rail: &VisibleRail,
    rail_fields: &[(Uuid, Value)],
    profile_fees: &std::collections::HashMap<Uuid, ProfileFees>,
    link: &super::LoadedLink,
) -> Value {
    let fee = profile_fees.get(&rail.commission_profile.id).map_or_else(
        || fallback_breakdown(link),
        |fees| build_breakdown(link, fees),
    );
    let fields: Vec<Value> = rail_fields
        .iter()
        .filter(|(rail_id, _)| *rail_id == rail.rail.id)
        .map(|(_, field)| field.clone())
        .collect();
    let env = link.env.as_str();
    let routes: Vec<Value> = rail
        .routes
        .iter()
        .map(|ranked| {
            let cap = evaluate_daily_cap(&ranked.route, link.amount);
            let identity = provider_identity_json(&ranked.route, env);
            json!({
                "routeId": ranked.route.id.to_string(),
                "rank": ranked.rank,
                "providerSource": ranked.route.provider_source,
                "providerEnvironment": ranked.route.provider_environment,
                "providerFamily": ranked.route.gateway_provider_family,
                "executionPlane": env,
                "badgeKey": provider_badge_key(&ranked.route.provider_source, &ranked.route.provider_environment),
                "provider": identity,
                "sandboxInspectorEnabled": route_supports_sandbox_inspector(&ranked.route, env),
                "dailyCapAmount": cap.cap.map_or(Value::Null, |value| Value::String(money4(Some(value)))),
                "dailyProcessedAmount": money4(Some(cap.processed)),
                "dailyCapRemaining": cap.remaining.map_or(Value::Null, |value| Value::String(money4(Some(value)))),
                "withinDailyCap": cap.within_cap,
            })
        })
        .collect();
    let rail_provider = rail
        .routes
        .first()
        .map(|ranked| provider_identity_json(&ranked.route, env))
        .unwrap_or(Value::Null);
    let rail_inspector = rail
        .routes
        .iter()
        .any(|ranked| route_supports_sandbox_inspector(&ranked.route, env));
    json!({
        "code": rail.rail.code,
        "displayNameAr": rail.rail.name_ar.clone().unwrap_or_else(|| rail.rail.code.clone()),
        "displayNameEn": rail.rail.name_en.clone().unwrap_or_else(|| rail.rail.code.clone()),
        "collectionMode": rail.rail.collection_mode.clone().unwrap_or_else(|| "HYBRID".to_owned()),
        "minAmount": null,
        "maxAmount": null,
        "currency": link.currency,
        "icon": null,
        "provider": rail_provider,
        "sandboxInspectorEnabled": rail_inspector,
        "fields": fields,
        "routes": routes,
        "fee": fee.json(),
        "helpGuide": rail
            .rail
            .help_guide
            .as_ref()
            .map(pg_types::js_object_order)
            .unwrap_or(Value::Null),
    })
}

fn fallback_breakdown(link: &super::LoadedLink) -> Breakdown {
    let amount = money4(Some(link.amount));
    Breakdown {
        commission: "0.0000".to_owned(),
        payer_surcharge: "0.0000".to_owned(),
        total_charged: amount.clone(),
        merchant_credited: amount,
        fee_bearer: link.fee_bearer.clone(),
    }
}

/// `buildBreakdown` (`checkout.ts:479`).
pub(super) fn build_breakdown(link: &super::LoadedLink, fees: &ProfileFees) -> Breakdown {
    let amount = link
        .amount
        .round_dp_with_strategy(MONEY_SCALE, RoundingStrategy::MidpointAwayFromZero);
    let mode = rounding_mode(fees.rounding_mode.as_deref());
    let commission =
        commission_for_profile(fees, link.amount).round_dp_with_strategy(MONEY_SCALE, mode);
    match link.fee_bearer.as_str() {
        "MERCHANT_ABSORBS" => Breakdown {
            commission: money4(Some(commission)),
            payer_surcharge: "0.0000".to_owned(),
            total_charged: money4(Some(amount)),
            merchant_credited: money4(Some(amount - commission)),
            fee_bearer: link.fee_bearer.clone(),
        },
        "PAYER_SURCHARGE" => Breakdown {
            commission: money4(Some(commission)),
            payer_surcharge: money4(Some(commission)),
            total_charged: money4(Some(amount + commission)),
            merchant_credited: money4(Some(amount)),
            fee_bearer: link.fee_bearer.clone(),
        },
        _ => {
            let platform_share = split_ratio(link.split_ratio_json.as_ref());
            let payer_share =
                (commission * platform_share).round_dp_with_strategy(MONEY_SCALE, mode);
            Breakdown {
                commission: money4(Some(commission)),
                payer_surcharge: money4(Some(payer_share)),
                total_charged: money4(Some(amount + payer_share)),
                merchant_credited: money4(Some(amount - (commission - payer_share))),
                fee_bearer: link.fee_bearer.clone(),
            }
        }
    }
}

/// `commissionForProfile` (`checkout.ts:409`).
fn commission_for_profile(profile: &ProfileFees, amount: Decimal) -> Decimal {
    let mut value = Decimal::ZERO;
    if matches!(profile.calc_type.as_str(), "FLAT" | "HYBRID") {
        value += profile.flat_fee;
    }
    if matches!(profile.calc_type.as_str(), "PERCENTAGE" | "HYBRID") {
        value += amount * profile.percentage_rate;
    }
    if profile.calc_type == "TIERED" {
        for tier in commission_tiers(profile.tiers_json.as_ref()) {
            let up_to = tier
                .get("up_to")
                .or_else(|| tier.get("upTo"))
                .and_then(visible_rails::json_decimal);
            if up_to.is_none_or(|limit| amount <= limit) {
                if let Some(flat) = tier.get("flat").and_then(visible_rails::json_decimal) {
                    value += flat;
                }
                if let Some(percent) = tier.get("percent").and_then(visible_rails::json_decimal) {
                    value += amount * percent;
                }
                break;
            }
        }
    }
    if value < profile.min_fee {
        value = profile.min_fee;
    }
    if let Some(max_fee) = profile.max_fee {
        if value > max_fee {
            value = max_fee;
        }
    }
    value
}

/// `commissionTiers`: array, or the legacy index-keyed object sorted numerically.
fn commission_tiers(tiers_json: Option<&Value>) -> Vec<Map<String, Value>> {
    match tiers_json {
        Some(Value::Array(entries)) => entries
            .iter()
            .filter_map(Value::as_object)
            .cloned()
            .collect(),
        Some(Value::Object(object)) => {
            let mut keyed: Vec<(u64, Map<String, Value>)> = object
                .iter()
                .filter_map(|(key, value)| {
                    let index = key.parse::<u64>().ok()?;
                    Some((index, value.as_object()?.clone()))
                })
                .collect();
            keyed.sort_by_key(|(index, _)| *index);
            keyed.into_iter().map(|(_, tier)| tier).collect()
        }
        _ => Vec::new(),
    }
}

/// `splitRatio` (`checkout.ts:457`): `platformShare`/`platform_share`/`share`, 0..1, 0.5 default.
fn split_ratio(value: Option<&Value>) -> Decimal {
    let fallback = Decimal::new(5, 1);
    let Some(object) = value.and_then(Value::as_object) else {
        return fallback;
    };
    let raw = object
        .get("platformShare")
        .or_else(|| object.get("platform_share"))
        .or_else(|| object.get("share"));
    let Some(parsed) = raw.and_then(visible_rails::json_decimal) else {
        return fallback;
    };
    if parsed < Decimal::ZERO || parsed > Decimal::ONE {
        return fallback;
    }
    parsed
}

/// `fieldInputType` (`checkout.ts:528`).
fn field_input_type(field_type: &str) -> &'static str {
    match field_type {
        "PHONE" => "phone",
        "NUMBER" | "CARD_NUMBER" | "PAN" => "numeric",
        "OTP" => "otp",
        "WALLET_ID" => "wallet_id",
        "FROM_LIST" => "select",
        _ => "text",
    }
}

/// `buildCheckoutSupportConfig` (`checkout.ts:1109`).
fn build_checkout_support_config(raw: Option<&Value>, link: &super::LoadedLink) -> Value {
    let Some(config) = raw.and_then(Value::as_object) else {
        return Value::Null;
    };
    if config.get("enabled").and_then(Value::as_bool) != Some(true) {
        return Value::Null;
    }
    let show_platform = config.get("show_platform_contact").and_then(Value::as_bool) != Some(false);
    let show_merchant = config.get("show_merchant_contact").and_then(Value::as_bool) != Some(false);
    let faq_items: Vec<Value> = config
        .get("faq_items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .map(|item| {
                    json!({
                        "q_ar": item.get("q_ar").cloned().unwrap_or(Value::Null),
                        "a_ar": item.get("a_ar").cloned().unwrap_or(Value::Null),
                        "q_en": item.get("q_en").cloned().unwrap_or(Value::Null),
                        "a_en": item.get("a_en").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let channels: Vec<String> = ["support_whatsapp", "support_phone", "support_email"]
        .iter()
        .filter_map(|key| config.get(*key))
        .filter(|value| json_truthy(value))
        .map(json_string)
        .collect();
    let mut object = Map::new();
    object.insert("enabled".to_owned(), Value::Bool(true));
    object.insert(
        "working_hours_ar".to_owned(),
        config
            .get("working_hours_ar")
            .cloned()
            .unwrap_or(Value::Null),
    );
    object.insert(
        "working_hours_en".to_owned(),
        config
            .get("working_hours_en")
            .cloned()
            .unwrap_or(Value::Null),
    );
    object.insert(
        "platform".to_owned(),
        if show_platform {
            json!({
                "phone": config.get("support_phone").cloned().unwrap_or(Value::Null),
                "whatsapp": config.get("support_whatsapp").cloned().unwrap_or(Value::Null),
                "email": config.get("support_email").cloned().unwrap_or(Value::Null),
            })
        } else {
            Value::Null
        },
    );
    object.insert(
        "merchant".to_owned(),
        if show_merchant {
            json!({
                "phone": link.merchant_contact_phone,
                "email": link.merchant_contact_email,
                "tradeName": link.merchant_trade_name,
            })
        } else {
            Value::Null
        },
    );
    object.insert("faq_items".to_owned(), Value::Array(faq_items));
    object.insert(
        "channels".to_owned(),
        Value::Array(channels.into_iter().map(Value::String).collect()),
    );
    Value::Object(object)
}

fn json_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn json_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// `loadSandboxInspector` (`checkout.ts:298`); only called on the Sandbox plane.
async fn sandbox_inspector(link: &super::LoadedLink) -> Value {
    let client = super::fake_rails::ControlClient::from_env();
    let (rail_accounts, unavailable) = match client
        .list_accounts(Some(&link.merchant_id.to_string()), None)
        .await
    {
        Ok(accounts) => (
            accounts
                .iter()
                .map(super::sandbox_account_payload)
                .collect::<Vec<_>>(),
            Value::Null,
        ),
        Err(error) => (Vec::new(), Value::String(error.message)),
    };
    json!({
        "enabled": true,
        "mode": "OPEN_IN_SANDBOX",
        "unlocked": true,
        "unavailable": unavailable,
        "railAccounts": rail_accounts,
        "activeAttemptSecrets": null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(fee_bearer: &str) -> super::super::LoadedLink {
        super::super::LoadedLink {
            id: Uuid::nil(),
            key: "pl_test".to_owned(),
            application_id: Uuid::nil(),
            merchant_id: Uuid::nil(),
            title: None,
            description: None,
            redirect_url: None,
            application_redirect_allowlist: None,
            amount: Decimal::from(100),
            currency: "LYD".to_owned(),
            fee_bearer: fee_bearer.to_owned(),
            split_ratio_json: None,
            state: "PENDING".to_owned(),
            infinite_use: false,
            use_count: 1,
            confirmed_count: 0,
            active_locked_count: 0,
            env: "LIVE".to_owned(),
            expires_at: None,
            rail_whitelist: None,
            application_rail_whitelist: None,
            merchant_trade_name: "Test".to_owned(),
            merchant_risk_tier: "STANDARD".to_owned(),
            merchant_status: "ACTIVE".to_owned(),
            application_status: "ACTIVE".to_owned(),
            wallet_status: "ACTIVE".to_owned(),
            merchant_contact_phone: None,
            merchant_contact_email: None,
        }
    }

    fn profile(calc_type: &str, flat: i64, rate: i64, min: i64, max: Option<i64>) -> ProfileFees {
        ProfileFees {
            calc_type: calc_type.to_owned(),
            flat_fee: Decimal::new(flat, 4),
            percentage_rate: Decimal::new(rate, 6),
            min_fee: Decimal::new(min, 4),
            max_fee: max.map(|value| Decimal::new(value, 4)),
            tiers_json: None,
            rounding_mode: None,
        }
    }

    #[test]
    fn summary_redirect_url_only_exposes_allowlisted_hosts() {
        let allowlist = serde_json::json!(["shop.example.com"]);
        assert_eq!(
            summary_redirect_url(Some("https://shop.example.com/return"), Some(&allowlist)),
            serde_json::json!("https://shop.example.com/return")
        );
        // A link stored before the creation-time check (or edited directly in the database) is
        // hidden from the payer instead of becoming a live open redirect.
        assert_eq!(
            summary_redirect_url(Some("https://evil.example/return"), Some(&allowlist)),
            Value::Null
        );
        assert_eq!(
            summary_redirect_url(Some("https://shop.example.com/return"), None),
            Value::Null
        );
        assert_eq!(
            summary_redirect_url(
                Some("https://shop.example.com/return"),
                Some(&serde_json::json!([]))
            ),
            Value::Null
        );
        assert_eq!(summary_redirect_url(None, Some(&allowlist)), Value::Null);
    }

    #[test]
    fn merchant_absorbs_keeps_the_journal_balanced() {
        let breakdown = build_breakdown(
            &link("MERCHANT_ABSORBS"),
            &profile("HYBRID", 50000, 25000, 0, None),
        );
        // 5.0000 flat + 100 * 0.025 = 7.5000.
        assert_eq!(breakdown.commission, "7.5000");
        assert_eq!(breakdown.total_charged, "100.0000");
        assert_eq!(breakdown.merchant_credited, "92.5000");
        assert_eq!(breakdown.payer_surcharge, "0.0000");
    }

    #[test]
    fn payer_surcharge_adds_the_commission() {
        let breakdown =
            build_breakdown(&link("PAYER_SURCHARGE"), &profile("FLAT", 500, 0, 0, None));
        assert_eq!(breakdown.payer_surcharge, "0.0500");
        assert_eq!(breakdown.total_charged, "100.0500");
        assert_eq!(breakdown.merchant_credited, "100.0000");
    }

    #[test]
    fn split_uses_the_platform_share_and_stays_balanced() {
        let mut link = link("SPLIT");
        link.split_ratio_json = Some(serde_json::json!({ "platformShare": "0.5" }));
        let breakdown = build_breakdown(&link, &profile("FLAT", 1000, 0, 0, None));
        assert_eq!(breakdown.payer_surcharge, "0.0500");
        assert_eq!(breakdown.total_charged, "100.0500");
        assert_eq!(breakdown.merchant_credited, "99.9500");
        // commission + merchant == total charged (the payer covers the surcharge).
        assert_eq!(
            Decimal::from_str_exact(&breakdown.commission).expect("commission")
                + Decimal::from_str_exact(&breakdown.merchant_credited).expect("merchant"),
            Decimal::from_str_exact(&breakdown.total_charged).expect("total")
        );
    }

    #[test]
    fn tiered_legacy_object_and_min_max_apply() {
        let mut fees = profile("TIERED", 0, 0, 100, Some(50_000));
        fees.tiers_json = Some(serde_json::json!({
            "0": { "up_to": "50", "flat": "1" },
            "1": { "up_to": "500", "flat": "3" }
        }));
        let breakdown = build_breakdown(&link("MERCHANT_ABSORBS"), &fees);
        assert_eq!(breakdown.commission, "3.0000");
    }

    #[test]
    fn visible_rail_fields_skip_otp_and_keep_phone() {
        let rail_id = Uuid::now_v7();
        let field = |key: &str, field_type: &str, label: &str| visible_rails::RailFieldRecord {
            key: key.to_owned(),
            field_type: field_type.to_owned(),
            label_ar: label.to_owned(),
            label_en: label.to_owned(),
            placeholder_ar: None,
            placeholder_en: None,
            checksum: None,
            regex: None,
            min_length: None,
            max_length: None,
            required: Some(true),
            options_json: None,
            sensitivity: "SENSITIVE".to_owned(),
            normalizer: None,
        };
        let metadata = CheckoutMetadata {
            rails: Vec::new(),
            routes: Vec::new(),
            credential_sets: Vec::new(),
            commission_profiles: Vec::new(),
            rail_fields: std::collections::HashMap::from([(
                rail_id,
                vec![
                    field("customer_mobile", "PHONE", "Mobile number"),
                    field("otp", "OTP", "Verification code"),
                ],
            )]),
            gateway_timezone: "Africa/Tripoli".to_owned(),
            routing_policy: visible_rails::RouteHealthRouting::default(),
            support_config: None,
            active_gateway_versions: std::collections::HashMap::new(),
            gateway_session_ttls: std::collections::HashMap::new(),
        };
        let fields = rail_fields_for_visible(&metadata, &[rail_id]);
        let profile_id = Uuid::now_v7();
        let rail = VisibleRail {
            rail: visible_rails::RailRecord {
                id: rail_id,
                code: "edfali".to_owned(),
                name_ar: Some("إدفالي".to_owned()),
                name_en: Some("Edfali".to_owned()),
                currency: "LYD".to_owned(),
                blocked: false,
                display_order: 1,
                collection_mode: Some("OTP_PULL".to_owned()),
                help_guide: None,
                instructions_ar: None,
                instructions_en: None,
            },
            commission_profile: CommissionProfileRecord {
                id: profile_id,
                merchant_id: None,
                application_id: None,
                rail_code: "edfali".to_owned(),
                effective_from: chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
                    .expect("date")
                    .and_hms_opt(0, 0, 0)
                    .expect("time"),
                effective_to: None,
                calc_type: "FLAT".to_owned(),
                flat_fee: Decimal::from(0),
                percentage_rate: Decimal::from(0),
                min_fee: Decimal::from(0),
                max_fee: None,
                tiers_json: None,
                rounding_mode: None,
            },
            routes: Vec::new(),
        };
        let value = visible_rail_json(
            &rail,
            &fields,
            &std::collections::HashMap::new(),
            &link("MERCHANT_ABSORBS"),
        );
        let visible_fields = value["fields"].as_array().expect("fields");
        assert_eq!(visible_fields.len(), 1);
        assert_eq!(visible_fields[0]["key"], json!("customer_mobile"));
        assert_eq!(visible_fields[0]["inputType"], json!("phone"));
        assert!(visible_fields
            .iter()
            .all(|field| field["key"] != json!("otp")));
    }

    #[test]
    fn support_config_hides_what_the_setting_hides() {
        let setting = serde_json::json!({
            "enabled": true,
            "support_phone": "0910000000",
            "support_whatsapp": "",
            "support_email": "help@example.com",
            "show_platform_contact": false,
            "show_merchant_contact": true,
            "faq_items": [{ "q_en": "Q", "a_en": "A" }]
        });
        let config = build_checkout_support_config(Some(&setting), &link("SPLIT"));
        assert!(config["platform"].is_null());
        assert_eq!(config["merchant"]["tradeName"], "Test");
        assert_eq!(
            config["channels"],
            serde_json::json!(["0910000000", "help@example.com"])
        );
        assert_eq!(config["faq_items"][0]["q_en"], "Q");
        assert!(build_checkout_support_config(
            Some(&serde_json::json!({ "enabled": false })),
            &link("SPLIT")
        )
        .is_null());
    }

    #[test]
    fn availability_blocks_inactive_entities_and_distinguishes_slot_states() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 27)
            .expect("date")
            .and_hms_opt(12, 0, 0)
            .expect("time");
        let base = link("MERCHANT_ABSORBS");
        assert_eq!(evaluate_link_availability(&base, now, 0).can_pay, true);
        assert_eq!(
            evaluate_link_availability(&base, now, 0).available_slots,
            Some(1)
        );

        let mut completed = base.clone();
        completed.state = "COMPLETED".to_owned();
        assert_eq!(
            evaluate_link_availability(&completed, now, 0).reason,
            Some("LINK_COMPLETED")
        );

        let mut full_paid = base.clone();
        full_paid.confirmed_count = 1;
        assert_eq!(
            evaluate_link_availability(&full_paid, now, 0).reason,
            Some("LINK_COMPLETED")
        );

        let mut in_progress = base.clone();
        in_progress.active_locked_count = 1;
        assert_eq!(
            evaluate_link_availability(&in_progress, now, 0).reason,
            Some("PAYMENT_IN_PROGRESS")
        );
        assert_eq!(
            evaluate_link_availability(&in_progress, now, 1).reason,
            Some("UNKNOWN_IN_PROGRESS")
        );

        let mut mixed = base.clone();
        mixed.use_count = 2;
        mixed.confirmed_count = 1;
        mixed.active_locked_count = 1;
        assert_eq!(
            evaluate_link_availability(&mixed, now, 0).reason,
            Some("LINK_SLOTS_IN_PROGRESS")
        );

        let mut frozen_wallet = base.clone();
        frozen_wallet.wallet_status = "FROZEN".to_owned();
        assert_eq!(
            evaluate_link_availability(&frozen_wallet, now, 0).reason,
            Some("WALLET_FROZEN")
        );

        let mut suspended_app = base.clone();
        suspended_app.application_status = "SUSPENDED".to_owned();
        assert_eq!(
            evaluate_link_availability(&suspended_app, now, 0).reason,
            Some("APPLICATION_SUSPENDED")
        );

        let mut sandbox_pending = base.clone();
        sandbox_pending.env = "SANDBOX".to_owned();
        sandbox_pending.merchant_status = "PENDING".to_owned();
        assert!(evaluate_link_availability(&sandbox_pending, now, 0).can_pay);

        let mut sandbox_suspended = sandbox_pending.clone();
        sandbox_suspended.merchant_status = "SUSPENDED".to_owned();
        assert_eq!(
            evaluate_link_availability(&sandbox_suspended, now, 0).reason,
            Some("MERCHANT_SUSPENDED")
        );
    }
}
