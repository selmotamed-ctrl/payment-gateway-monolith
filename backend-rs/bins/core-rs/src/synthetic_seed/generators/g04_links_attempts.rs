//! Generator 04 — payment links, attempt groups, attempts, step logs and inbound events.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/04_linksAndAttemptsGenerator.ts`.
//!
//! Every attempt is built from a LIFECYCLE PATH the engine can really take (`lifecycle.rs`), with
//! one monotonic timestamp per step, never after the simulation clock. Money fields come from the
//! same pricing functions the checkout uses (`money.rs`): commission profile hierarchy, fee-bearer
//! breakdown, route cost model and gateway wire rounding. The gateway state variables its flows
//! read are written into the encrypted attempt context, so a seeded in-flight attempt answers an
//! inquiry URL instead of failing with "URL parameter 'order_id' is missing" (the 2026-11-08 fix).

use std::collections::BTreeMap;

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use crate::synthetic_seed::builders::{add_minutes, add_seconds, between, sha256_like};
use crate::synthetic_seed::context::{
    AttemptKind, AttemptMeta, CommissionProfileRef, CredentialRef, GatewayRef, GatewayTruth,
    MerchantInfo, OwnershipMode, PendingSecret, PendingSecretMode, RailRef, RouteRef,
    SeederContext,
};
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::lifecycle::{is_in_flight, is_settled};
use crate::synthetic_seed::money::{
    build_breakdown, decimal_of, fee_accrual_of, gateway_fee_for_route, price_point, wire_amount,
};
use crate::synthetic_seed::timeline::{business_hour, iterate_days, tripoli_date_time};

/// The attempt intents of the generator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Succeeded,
    Failed,
    Expired,
    Cancelled,
    Blocked,
    Refunded,
    PartiallyRefunded,
    Disputed,
    LateSuccess,
    AmlReleased,
    AmlVoided,
    AmlHeld,
    Initiating,
    AwaitingCustomer,
    Authorizing,
    Verifying,
    Unknown,
    Conflict,
}

fn settled_kind_weights() -> [(Kind, f64); 11] {
    [
        (Kind::Succeeded, 6700.0),
        (Kind::Failed, 1100.0),
        (Kind::Expired, 650.0),
        (Kind::Cancelled, 330.0),
        (Kind::Blocked, 250.0),
        (Kind::Refunded, 150.0),
        (Kind::PartiallyRefunded, 100.0),
        (Kind::Disputed, 150.0),
        (Kind::LateSuccess, 80.0),
        (Kind::AmlReleased, 70.0),
        (Kind::AmlVoided, 30.0),
    ]
}

fn retry_kind_weights() -> [(Kind, f64); 4] {
    [
        (Kind::Failed, 55.0),
        (Kind::Expired, 25.0),
        (Kind::Cancelled, 12.0),
        (Kind::Blocked, 8.0),
    ]
}

fn live_kind_weights() -> [(Kind, f64); 7] {
    [
        (Kind::AmlHeld, 10.0),
        (Kind::Initiating, 40.0),
        (Kind::AwaitingCustomer, 120.0),
        (Kind::Authorizing, 30.0),
        (Kind::Verifying, 40.0),
        (Kind::Unknown, 60.0),
        (Kind::Conflict, 20.0),
    ]
}

/// `AML_HOLD_THRESHOLD`.
pub const AML_HOLD_THRESHOLD: Decimal = Decimal::from_parts(20_000, 0, 0, false, 0);
const LIVE_SHARE: f64 = 0.041;

fn rail_popularity(code: &str) -> f64 {
    match code {
        "edfali" => 14.0,
        "sadad" => 14.0,
        "moamalat" => 12.0,
        "ly_pay" => 8.0,
        "tlync" => 8.0,
        "onepay" => 6.0,
        "mpgs" => 5.0,
        "neompay" => 6.0,
        "mobicash" => 4.0,
        _ => 2.0,
    }
}

fn rail_pressure(code: &str) -> (f64, f64) {
    match code {
        "moamalat" => (1.3, 0.8),
        "mpgs" => (1.5, 0.8),
        "ly_pay" => (0.6, 0.6),
        "onepay" => (0.6, 0.6),
        "neompay" => (0.5, 0.5),
        "edfali" => (1.0, 1.2),
        "sadad" => (1.0, 1.2),
        _ => (1.0, 1.0),
    }
}

fn ttl_ceiling(mode: &str) -> i64 {
    match mode {
        "OTP_PULL" => 1_200,
        "REDIRECT" => 1_800,
        "QR_DISPLAY" => 900,
        "PUSH_APPROVAL" => 900,
        "PAY_CODE" => 900,
        "DEEP_LINK" => 900,
        "EMBEDDED" => 1_800,
        "HYBRID" => 1_200,
        "MANUAL" => 86_400,
        _ => 1_200,
    }
}

fn substatus_by_mode(mode: &str) -> &'static str {
    match mode {
        "OTP_PULL" => "OTP_REQUIRED",
        "REDIRECT" => "REDIRECT_PENDING",
        "EMBEDDED" => "WIDGET_OPEN",
        "QR_DISPLAY" => "QR_PENDING",
        "PUSH_APPROVAL" => "PUSH_PENDING",
        "PAY_CODE" => "CODE_PENDING",
        "DEEP_LINK" => "REDIRECT_PENDING",
        "MANUAL" => "TRANSFER_PENDING",
        "HYBRID" => "OTP_REQUIRED",
        _ => "OTP_REQUIRED",
    }
}

const USER_AGENTS: [&str; 3] = [
    "Mozilla/5.0 (Linux; Android 14; SM-A546B) AppleWebKit/537.36 Chrome/126.0 Mobile Safari/537.36",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 Version/17.5 Mobile Safari/604.1",
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/125.0 Safari/537.36",
];

fn gateway_state_for(
    ctx: &SeederContext,
    gateway_code: &str,
    attempt_id: &str,
    reference: &str,
    provider_reference: &str,
    wire_amount_text: &str,
) -> serde_json::Map<String, serde_json::Value> {
    let mut state = serde_json::Map::new();
    if let Some(keys) = ctx.refs.gateway_state_keys.get(gateway_code) {
        for key in keys {
            let lower = key.to_ascii_lowercase();
            let value = if lower == "merchantreference" {
                reference.to_string()
            } else if lower == "amounttrxn" {
                wire_amount_text.to_string()
            } else if lower.contains("hash") || lower.contains("signature") {
                sha256_like(ctx, &format!("hash:{attempt_id}"))
            } else {
                provider_reference.to_string()
            };
            state.insert(key.clone(), serde_json::Value::String(value));
        }
    }
    state
}

fn base36(value: usize) -> String {
    const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    if value == 0 {
        return "0".to_string();
    }
    let mut remaining = value;
    let mut out: Vec<u8> = Vec::new();
    while remaining > 0 {
        out.push(DIGITS.get(remaining % 36).copied().unwrap_or(b'0'));
        remaining /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn base36_upper(value: usize, width: usize) -> String {
    const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut out = vec![b'0'; width];
    let mut remaining = value;
    for index in (0..width).rev() {
        out[index] = DIGITS.get(remaining % 36).copied().unwrap_or(b'0');
        remaining /= 36;
    }
    String::from_utf8(out).unwrap_or_default()
}

#[derive(Clone)]
struct AppInfo {
    id: String,
    status: String,
    created_at: NaiveDateTime,
    assigned_wallet_id: String,
}

struct LinkPlan {
    id: String,
    row: Row,
    merchant: MerchantInfo,
    app_id: String,
    wallet_id: String,
    wallet_gl_account_id: String,
    infinite: bool,
    attempts: usize,
    window_start: NaiveDateTime,
    window_end: NaiveDateTime,
}

struct Catalog {
    apps_by_id: BTreeMap<String, AppInfo>,
    gateway_by_id: BTreeMap<String, GatewayRef>,
    rail_by_id: BTreeMap<String, RailRef>,
    platform_credentials: Vec<CredentialRef>,
    merchant_credentials: BTreeMap<String, Vec<CredentialRef>>,
    version_by_gateway: BTreeMap<String, String>,
    channel_by_version: BTreeMap<String, String>,
    profiles_by_merchant_rail: BTreeMap<String, Vec<CommissionProfileRef>>,
    platform_profiles: BTreeMap<String, Vec<CommissionProfileRef>>,
    routes_by_rail: BTreeMap<String, Vec<RouteRef>>,
    rail_ids: Vec<String>,
    rail_weights: Vec<f64>,
    merchant_cumulative: Vec<f64>,
    merchants_with_apps: Vec<MerchantInfo>,
    live_merchants: Vec<MerchantInfo>,
    hold_threshold: Decimal,
}

fn usable_apps<'a>(catalog: &'a Catalog, merchant: &MerchantInfo) -> Vec<&'a AppInfo> {
    merchant
        .application_ids
        .iter()
        .filter_map(|id| catalog.apps_by_id.get(id))
        .filter(|app| app.status != "DRAFT" && app.status != "PENDING")
        .collect()
}

fn resolve_profile(
    catalog: &Catalog,
    merchant_id: &str,
    rail_code: &str,
    at: NaiveDateTime,
) -> Option<CommissionProfileRef> {
    let effective = |list: Option<&Vec<CommissionProfileRef>>| {
        let mut profiles: Vec<&CommissionProfileRef> = list
            .map(|values| {
                values
                    .iter()
                    .filter(|profile| {
                        profile.effective_from <= at
                            && profile.effective_to.is_none_or(|end| end > at)
                    })
                    .collect()
            })
            .unwrap_or_default();
        profiles.sort_by_key(|profile| std::cmp::Reverse(profile.effective_from));
        profiles.first().map(|profile| (*profile).clone())
    };
    effective(
        catalog
            .profiles_by_merchant_rail
            .get(&format!("{merchant_id}:{rail_code}")),
    )
    .or_else(|| effective(catalog.platform_profiles.get(rail_code)))
    .or_else(|| effective(catalog.platform_profiles.get("default")))
}

fn pick_merchant(ctx: &mut SeederContext, catalog: &Catalog) -> Option<MerchantInfo> {
    if catalog.merchants_with_apps.is_empty() {
        return None;
    }
    let total = catalog.merchant_cumulative.last().copied().unwrap_or(0.0);
    let roll = ctx.rng.next() * total;
    let mut low = 0_usize;
    let mut high = catalog.merchants_with_apps.len().saturating_sub(1);
    while low < high {
        let mid = (low + high) >> 1;
        let value = catalog.merchant_cumulative.get(mid).copied().unwrap_or(0.0);
        if value < roll {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    catalog.merchants_with_apps.get(low).cloned()
}

fn pick_live_merchant(ctx: &mut SeederContext, catalog: &Catalog) -> Option<MerchantInfo> {
    if catalog.live_merchants.is_empty() {
        return pick_merchant(ctx, catalog);
    }
    let index = (ctx.rng.next() * catalog.live_merchants.len() as f64).floor() as usize;
    catalog
        .live_merchants
        .get(index.min(catalog.live_merchants.len() - 1))
        .cloned()
}

fn pick_high_ticket_merchant(ctx: &mut SeederContext, catalog: &Catalog) -> Option<MerchantInfo> {
    let pool: Vec<&MerchantInfo> = catalog
        .live_merchants
        .iter()
        .filter(|merchant| merchant.ticket_max >= 20_000.0)
        .collect();
    if pool.is_empty() {
        return pick_live_merchant(ctx, catalog);
    }
    let index = (ctx.rng.next() * pool.len() as f64).floor() as usize;
    pool.get(index.min(pool.len() - 1))
        .map(|merchant| (*merchant).clone())
}

struct Pick {
    route: RouteRef,
    credential: CredentialRef,
}

fn pick_route(
    ctx: &mut SeederContext,
    catalog: &Catalog,
    amount: &str,
    merchant_id: &str,
    platform_clearing_only: bool,
) -> Option<Pick> {
    let amount_value = decimal_of(amount).ok()?;
    let rail_total: f64 = catalog.rail_weights.iter().sum();
    for _ in 0..40 {
        let mut roll = ctx.rng.next() * rail_total;
        let mut rail_id = catalog.rail_ids.last().cloned()?;
        for (index, id) in catalog.rail_ids.iter().enumerate() {
            roll -= catalog.rail_weights.get(index).copied().unwrap_or(0.0);
            if roll <= 0.0 {
                rail_id = id.clone();
                break;
            }
        }
        let candidates: Vec<&RouteRef> = catalog
            .routes_by_rail
            .get(&rail_id)
            .map(|routes| {
                routes
                    .iter()
                    .filter(|route| {
                        let min = route.min_amount.unwrap_or(Decimal::ZERO);
                        let max = route.max_amount;
                        amount_value >= min && max.is_none_or(|limit| amount_value <= limit)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if candidates.is_empty() {
            continue;
        }
        let index = (ctx.rng.next() * candidates.len() as f64).floor() as usize;
        let Some(route) = candidates.get(index.min(candidates.len() - 1)).copied() else {
            continue;
        };
        let gateway = catalog.gateway_by_id.get(&route.gateway_id);
        if platform_clearing_only
            && (gateway.is_some_and(|value| value.kind == "INTERNAL")
                || route.credential_policy == "MERCHANT_REQUIRED")
        {
            continue;
        }
        let own = catalog
            .merchant_credentials
            .get(merchant_id)
            .and_then(|list| {
                list.iter()
                    .find(|credential| credential.gateway_id == route.gateway_id)
            })
            .cloned();
        if route.credential_policy == "MERCHANT_REQUIRED" && own.is_none() {
            continue;
        }
        if !platform_clearing_only
            && own.is_some()
            && route.credential_policy != "PLATFORM"
            && ctx.rng.chance(60.0)
        {
            if let Some(credential) = own {
                return Some(Pick {
                    route: route.clone(),
                    credential,
                });
            }
        }
        if route.credential_policy == "MERCHANT_REQUIRED" {
            continue;
        }
        // The database plane is single-valued; only credentials for the target plane were
        // loaded (`load_references` filters `credential_sets.env = plane`). Never fabricate a
        // cross-plane attempt/credential pair.
        let credential = catalog
            .platform_credentials
            .iter()
            .find(|credential| {
                credential.gateway_id == route.gateway_id && credential.env == ctx.execution_plane
            })
            .cloned();
        let Some(credential) = credential else {
            continue;
        };
        if !catalog.version_by_gateway.contains_key(&route.gateway_id) {
            continue;
        }
        if platform_clearing_only && credential.settlement_target == "MERCHANT_DIRECT" {
            continue;
        }
        return Some(Pick {
            route: route.clone(),
            credential,
        });
    }
    None
}

struct AttemptOutcome {
    terminal_at: NaiveDateTime,
}

struct LinkCounter {
    confirmed: i64,
    active: i64,
    last: NaiveDateTime,
    cancelled: bool,
}

struct GroupInfo {
    id: String,
    fingerprint: String,
    success_count: i64,
    dataset_index: usize,
}

#[allow(clippy::too_many_arguments, unused_assignments)]
fn build_attempt(
    ctx: &mut SeederContext,
    plan: &mut LinkPlan,
    kind: Kind,
    created_at: NaiveDateTime,
    previous_ids: &mut Vec<String>,
    catalog: &Catalog,
    attempt_sequence: &mut usize,
    link_counters: &mut BTreeMap<String, LinkCounter>,
    groups_by_link: &mut BTreeMap<String, Vec<GroupInfo>>,
) -> Result<Option<AttemptOutcome>, SyntheticSeedError> {
    let amount_text = plan.row.text_or("amount", "0.0000").to_string();
    let Some(pick) = pick_route(
        ctx,
        catalog,
        &amount_text,
        &plan.merchant.id,
        matches!(kind, Kind::AmlHeld | Kind::AmlReleased | Kind::AmlVoided),
    ) else {
        return Ok(None);
    };
    let route = pick.route;
    let credential = pick.credential;
    let Some(gateway) = catalog.gateway_by_id.get(&route.gateway_id).cloned() else {
        return Ok(None);
    };
    let Some(rail) = catalog.rail_by_id.get(&route.rail_id).cloned() else {
        return Ok(None);
    };
    let Some(version_id) = catalog.version_by_gateway.get(&route.gateway_id).cloned() else {
        return Ok(None);
    };
    let Some(profile) = resolve_profile(catalog, &plan.merchant.id, &rail.code, created_at) else {
        return Ok(None);
    };
    let ownership = if gateway.kind == "INTERNAL" {
        OwnershipMode::Internal
    } else if credential.settlement_target == "MERCHANT_DIRECT" {
        OwnershipMode::MerchantDirect
    } else {
        OwnershipMode::PlatformClearing
    };
    let fee_bearer = if ownership == OwnershipMode::PlatformClearing {
        plan.row
            .text_or("feeBearer", "MERCHANT_ABSORBS")
            .to_string()
    } else {
        "MERCHANT_ABSORBS".to_string()
    };
    let split_ratio = if fee_bearer == "SPLIT" {
        plan.row.json("splitRatioJson").cloned()
    } else {
        None
    };
    let breakdown = build_breakdown(
        decimal_of(&amount_text)?,
        &fee_bearer,
        split_ratio.as_ref(),
        &profile.as_like(),
    );
    let cost_model = route.cost_model.as_ref();
    let gateway_fee = if ownership == OwnershipMode::Internal {
        "0.0000".to_string()
    } else {
        gateway_fee_for_route(cost_model, decimal_of(&breakdown.total_charged)?)
    };
    let (wire, _) = wire_amount(&gateway.code, decimal_of(&breakdown.total_charged)?);
    let mode = rail.collection_mode.clone();
    let attempt_id = ctx.next_id("attempt")?;
    let index = *attempt_sequence;
    *attempt_sequence += 1;
    let reference = format!(
        "PA-{}-{}",
        base36(created_at.and_utc().timestamp_millis() as usize),
        sha256_like(ctx, &attempt_id)
            .get(0..10)
            .unwrap_or("0000000000")
            .to_ascii_uppercase()
    );
    let ttl = ttl_ceiling(&mode).min(1_200);
    let expires_at = add_seconds(created_at, ttl as f64);
    let grace_expires_at = add_seconds(created_at, 24.0 * 3_600.0);
    let env = credential.env.clone();
    let provider_reference = format!(
        "FK-{}-{}-{:04}",
        gateway
            .code
            .to_ascii_uppercase()
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .collect::<String>(),
        created_at.and_utc().timestamp_millis(),
        index % 10_000
    );
    let network_reference = if matches!(
        gateway.code.as_str(),
        "moamalat" | "ly_pay" | "onepay" | "mpgs"
    ) {
        Some(format!(
            "NET-{}",
            sha256_like(ctx, &format!("net:{attempt_id}"))
                .get(0..10)
                .unwrap_or("0000000000")
                .to_ascii_uppercase()
        ))
    } else {
        None
    };

    // ------------------------------------------------ the lifecycle path
    let mut status = "SUCCEEDED".to_string();
    let mut substatus: Option<String> = None;
    let mut path: Vec<String> = Vec::new();
    let mut times: Vec<NaiveDateTime> = Vec::new();
    let mut failure_code: Option<String> = None;
    let mut meta_kind = AttemptKind::Normal;
    let mut reached_gateway = true;
    let mut gateway_truth = Some(GatewayTruth::Paid);
    let mut otp_attempts = 0_i64;
    let (pressure_fail, pressure_expire) = rail_pressure(&rail.code);
    let mut kind = kind;
    if kind == Kind::Succeeded
        && ctx.rng.next() < 0.12 * (pressure_fail - 1.0) + 0.06 * (pressure_expire - 1.0)
    {
        kind = if ctx.rng.chance(60.0) {
            Kind::Failed
        } else {
            Kind::Expired
        };
    }
    let t = |offset: f64| add_seconds(created_at, offset);
    let started = [
        t(0.0),
        t(ctx.rng.next() * 2.0 + 0.2),
        t(ctx.rng.next() * 6.0 + 2.5),
    ];
    let payer_thinks = ctx.rng.next() * 270.0 + 25.0;
    let confirm = |ctx: &mut SeederContext, from: NaiveDateTime| {
        let verifying = add_seconds(from, ctx.rng.next() * 3.0 + 0.5);
        let done = add_seconds(verifying, ctx.rng.next() * 15.0 + 1.0);
        (verifying, done)
    };
    let submit_at = add_seconds(started[2], payer_thinks);
    match kind {
        Kind::Succeeded | Kind::Refunded | Kind::PartiallyRefunded | Kind::Disputed => {
            let (verifying, done) = confirm(ctx, submit_at);
            if ctx.rng.chance(20.0) {
                let authorizing = add_seconds(submit_at, 0.4);
                path = [
                    "CREATED",
                    "INITIATING",
                    "AWAITING_CUSTOMER",
                    "AUTHORIZING",
                    "VERIFYING",
                    "SUCCEEDED",
                ]
                .map(str::to_string)
                .to_vec();
                times = vec![
                    started[0],
                    started[1],
                    started[2],
                    authorizing,
                    add_seconds(authorizing, 1.0),
                    done,
                ];
            } else {
                path = [
                    "CREATED",
                    "INITIATING",
                    "AWAITING_CUSTOMER",
                    "VERIFYING",
                    "SUCCEEDED",
                ]
                .map(str::to_string)
                .to_vec();
                times = vec![started[0], started[1], started[2], verifying, done];
            }
            otp_attempts = if matches!(mode.as_str(), "OTP_PULL" | "HYBRID") && ctx.rng.chance(12.0)
            {
                1
            } else {
                0
            };
        }
        Kind::LateSuccess => {
            let expired = add_seconds(expires_at, ctx.rng.next() * 120.0);
            let webhook = add_seconds(expired, ctx.rng.int(60, 6 * 3_600) as f64);
            path = [
                "CREATED",
                "INITIATING",
                "AWAITING_CUSTOMER",
                "EXPIRED",
                "SUCCEEDED",
            ]
            .map(str::to_string)
            .to_vec();
            times = vec![started[0], started[1], started[2], expired, webhook];
            meta_kind = AttemptKind::LateSuccess;
        }
        Kind::Failed => {
            let code = ctx
                .rng
                .weighted(&[
                    ("INSUFFICIENT_FUNDS", 34.0),
                    ("WRONG_OTP", 22.0),
                    ("LIMIT_EXCEEDED", 10.0),
                    ("CARD_DECLINED", 12.0),
                    ("TIMEOUT", 8.0),
                    ("GATEWAY_FAULT", 8.0),
                    ("RATE_LIMITED", 3.0),
                    ("MALFORMED_RESPONSE", 3.0),
                ])
                .unwrap_or("INSUFFICIENT_FUNDS")
                .to_string();
            let wrong_otp = matches!(mode.as_str(), "OTP_PULL" | "HYBRID") && ctx.rng.chance(30.0);
            let code = if wrong_otp {
                "WRONG_OTP".to_string()
            } else if code == "WRONG_OTP" {
                "INSUFFICIENT_FUNDS".to_string()
            } else {
                code
            };
            failure_code = Some(code.clone());
            otp_attempts = if code == "WRONG_OTP" { 3 } else { 0 };
            let (verifying, done) = confirm(ctx, submit_at);
            let pre_ponr = code == "GATEWAY_FAULT" && ctx.rng.chance(40.0);
            if pre_ponr {
                path = ["CREATED", "INITIATING", "FAILED"]
                    .map(str::to_string)
                    .to_vec();
                times = vec![
                    started[0],
                    started[1],
                    add_seconds(started[1], ctx.rng.next() * 20.0 + 2.0),
                ];
            } else {
                path = [
                    "CREATED",
                    "INITIATING",
                    "AWAITING_CUSTOMER",
                    "VERIFYING",
                    "FAILED",
                ]
                .map(str::to_string)
                .to_vec();
                times = vec![started[0], started[1], started[2], verifying, done];
            }
            gateway_truth = Some(GatewayTruth::Failed);
        }
        Kind::Expired => {
            path = ["CREATED", "INITIATING", "AWAITING_CUSTOMER", "EXPIRED"]
                .map(str::to_string)
                .to_vec();
            times = vec![
                started[0],
                started[1],
                started[2],
                add_seconds(expires_at, ctx.rng.next() * 150.0),
            ];
            gateway_truth = Some(GatewayTruth::Pending);
        }
        Kind::Cancelled => {
            path = ["CREATED", "INITIATING", "AWAITING_CUSTOMER", "CANCELLED"]
                .map(str::to_string)
                .to_vec();
            times = vec![
                started[0],
                started[1],
                started[2],
                add_seconds(
                    started[2],
                    ctx.rng.next() * (ttl.saturating_sub(30)).max(10) as f64 + 8.0,
                ),
            ];
            gateway_truth = Some(GatewayTruth::Pending);
        }
        Kind::Blocked => {
            path = vec!["BLOCKED".to_string()];
            times = vec![t(0.0)];
            substatus = Some(
                ctx.rng
                    .weighted(&[
                        ("VELOCITY_END_CLIENT_IP", 30.0),
                        ("VELOCITY_END_CLIENT_PHONE", 30.0),
                        ("AML_WATCHLIST", 20.0),
                        ("AML_RULE", 15.0),
                        ("SELF_PAYMENT_NOT_ALLOWED", 5.0),
                    ])
                    .unwrap_or("AML_RULE")
                    .to_string(),
            );
            reached_gateway = false;
            gateway_truth = None;
        }
        Kind::AmlReleased | Kind::AmlVoided => {
            let reviewed = add_seconds(created_at, ctx.rng.int(3 * 3_600, 3 * 86_400) as f64);
            path = vec![
                "CREATED".to_string(),
                if kind == Kind::AmlReleased {
                    "SUCCEEDED"
                } else {
                    "FAILED"
                }
                .to_string(),
            ];
            times = vec![started[0], reviewed];
            substatus = None;
            meta_kind = if kind == Kind::AmlReleased {
                AttemptKind::AmlReleased
            } else {
                AttemptKind::AmlVoided
            };
            reached_gateway = false;
            gateway_truth = None;
        }
        Kind::AmlHeld => {
            path = vec!["CREATED".to_string()];
            times = vec![started[0]];
            substatus = Some("AML_HOLD".to_string());
            meta_kind = AttemptKind::AmlHeld;
            reached_gateway = false;
            gateway_truth = None;
        }
        Kind::Initiating => {
            path = ["CREATED", "INITIATING"].map(str::to_string).to_vec();
            times = vec![started[0], started[1]];
            gateway_truth = None;
        }
        Kind::AwaitingCustomer => {
            path = ["CREATED", "INITIATING", "AWAITING_CUSTOMER"]
                .map(str::to_string)
                .to_vec();
            times = started.to_vec();
            substatus = Some(substatus_by_mode(&mode).to_string());
            otp_attempts = if mode == "OTP_PULL" {
                ctx.rng.int(0, 2)
            } else {
                0
            };
            gateway_truth = Some(GatewayTruth::Pending);
        }
        Kind::Authorizing => {
            path = ["CREATED", "INITIATING", "AWAITING_CUSTOMER", "AUTHORIZING"]
                .map(str::to_string)
                .to_vec();
            times = vec![
                started[0],
                started[1],
                started[2],
                add_seconds(submit_at, 0.4),
            ];
            gateway_truth = Some(GatewayTruth::Pending);
        }
        Kind::Verifying => {
            path = ["CREATED", "INITIATING", "AWAITING_CUSTOMER", "VERIFYING"]
                .map(str::to_string)
                .to_vec();
            times = vec![
                started[0],
                started[1],
                started[2],
                add_seconds(submit_at, 1.0),
            ];
            gateway_truth = Some(GatewayTruth::Pending);
        }
        Kind::Unknown | Kind::Conflict => {
            path = [
                "CREATED",
                "INITIATING",
                "AWAITING_CUSTOMER",
                "VERIFYING",
                "UNKNOWN",
            ]
            .map(str::to_string)
            .to_vec();
            times = vec![
                started[0],
                started[1],
                started[2],
                add_seconds(submit_at, 1.0),
                add_seconds(submit_at, ctx.rng.int(15, 35) as f64),
            ];
            substatus = if kind == Kind::Conflict {
                Some("CONFLICTING_TRUSTED_SIGNALS".to_string())
            } else {
                None
            };
            meta_kind = if kind == Kind::Conflict {
                AttemptKind::Conflict
            } else {
                AttemptKind::StuckUnknown
            };
            gateway_truth = Some(if kind == Kind::Conflict {
                GatewayTruth::Failed
            } else if ctx.rng.chance(70.0) {
                GatewayTruth::Paid
            } else {
                GatewayTruth::Failed
            });
        }
    }
    status = path
        .last()
        .cloned()
        .unwrap_or_else(|| "CREATED".to_string());
    let Some(last_time) = times.last().copied() else {
        return Ok(None);
    };
    if last_time > ctx.timeline.end {
        return Ok(None);
    }
    let settled = is_settled(&status);
    let in_flight = is_in_flight(&status);
    let terminal_at = if in_flight { None } else { Some(last_time) };
    let live_window = |ctx: &mut SeederContext, offset_minutes: i64| {
        add_minutes(ctx.timeline.end, offset_minutes)
    };

    // ---- attempt group (customer retries share a group)
    let groups = groups_by_link.entry(plan.id.clone()).or_default();
    let mut group_index: Option<usize> =
        if !groups.is_empty() && !previous_ids.is_empty() && ctx.rng.chance(85.0) {
            groups.len().checked_sub(1)
        } else {
            None
        };
    if let Some(index) = group_index {
        if let Some(group) = groups.get(index) {
            if status == "SUCCEEDED" && group.success_count >= 1 {
                group_index = None;
            }
        }
    }
    let group_index = match group_index {
        Some(index) => index,
        None => {
            let fingerprint = sha256_like(
                ctx,
                &format!("fingerprint:{}:{}:{attempt_id}", plan.id, groups.len()),
            );
            let group_id = ctx.next_id("attempt-group")?;
            let dataset_index = ctx.dataset.attempt_groups.len();
            crate::push_row!(
                ctx.dataset.attempt_groups,
                Row::new()
                    .set("id", group_id.clone())
                    .set("createdAt", created_at)
                    .set("updatedAt", created_at)
                    .set("linkId", plan.id.clone())
                    .set("customerFingerprint", fingerprint.clone())
                    .set("successCount", 0_i64),
            );
            groups.push(GroupInfo {
                id: group_id,
                fingerprint,
                success_count: 0,
                dataset_index,
            });
            groups.len() - 1
        }
    };
    if let Some(group) = groups.get_mut(group_index) {
        if status == "SUCCEEDED" {
            group.success_count += 1;
        }
        if let Some(row) = ctx.dataset.attempt_groups.get_mut(group.dataset_index) {
            row.put("successCount", group.success_count);
            row.put("updatedAt", last_time);
        }
    }
    let (group_id, fingerprint) = groups
        .get(group_index)
        .map(|group| (group.id.clone(), group.fingerprint.clone()))
        .ok_or_else(|| SyntheticSeedError::generation("attempt group disappeared"))?;

    let phone = format!("09{}{:07}", ctx.rng.int(1, 5), ctx.rng.int(0, 9_999_999));
    let masked_phone = format!(
        "{}****{}",
        phone.get(0..3).unwrap_or("091"),
        phone.get(phone.len().saturating_sub(3)..).unwrap_or("000")
    );
    let ip = format!("203.0.113.{}", ctx.rng.int(1, 250));
    let blocked = status == "BLOCKED";
    let mut expires_row = if in_flight && status != "CREATED" {
        if expires_at > ctx.timeline.end {
            expires_at
        } else {
            let offset = ctx.rng.int(2, 15);
            live_window(ctx, offset)
        }
    } else {
        expires_at
    };
    if matches!(
        status.as_str(),
        "INITIATING" | "AWAITING_CUSTOMER" | "AUTHORIZING" | "VERIFYING"
    ) && expires_row <= ctx.timeline.end
    {
        let offset = ctx.rng.int(2, 15);
        expires_row = live_window(ctx, offset);
    }
    let grace_row = if in_flight && grace_expires_at <= ctx.timeline.end {
        live_window(ctx, 60 * 20)
    } else {
        grace_expires_at
    };
    let next_check_at = match status.as_str() {
        "AUTHORIZING" | "VERIFYING" => {
            let offset = ctx.rng.int(1, 5);
            Some(live_window(ctx, offset))
        }
        "UNKNOWN" => {
            let offset = ctx.rng.int(5, 30);
            Some(live_window(ctx, offset))
        }
        _ => None,
    };
    let customer_fields = if blocked {
        serde_json::json!({})
    } else {
        serde_json::json!({
            "phone": masked_phone,
            "ip": ip,
            "device_fingerprint": fingerprint.get(0..16).unwrap_or("0000000000000000"),
        })
    };
    let point_of_no_return = path
        .iter()
        .any(|step| step == "VERIFYING" || step == "AUTHORIZING")
        || (status == "SUCCEEDED" && reached_gateway);
    let last_otp_sent_at = if mode == "OTP_PULL" {
        path.iter()
            .position(|step| step == "AWAITING_CUSTOMER")
            .and_then(|index| times.get(index).copied())
    } else {
        None
    };
    let row = Row::new()
        .set("id", attempt_id.clone())
        .set("createdAt", created_at)
        .set("updatedAt", last_time)
        .set("reference", reference.clone())
        .set(
            "idempotencyKey",
            format!(
                "idem-{}",
                sha256_like(ctx, &format!("idem:{attempt_id}"))
                    .get(0..20)
                    .unwrap_or("00000000000000000000")
            ),
        )
        .set("linkId", plan.id.clone())
        .set("attemptGroupId", group_id)
        .set("applicationId", plan.app_id.clone())
        .set("merchantId", plan.merchant.id.clone())
        .set("railId", route.rail_id.clone())
        .set("routeId", route.id.clone())
        .set("credentialSetId", credential.id.clone())
        .set("gatewayVersionId", version_id.clone())
        .set("commissionProfileId", profile.id.clone())
        .set("env", env.clone())
        .set("mode", mode.clone())
        .set("subMode", Field::Null)
        .set("status", status.clone())
        .set(
            "substatus",
            substatus.clone().map(Field::from).unwrap_or(Field::Null),
        )
        .set(
            "gatewayReference",
            if reached_gateway && !blocked {
                Field::from(provider_reference.clone())
            } else {
                Field::Null
            },
        )
        .set(
            "providerReference",
            if reached_gateway && !blocked {
                Field::from(provider_reference.clone())
            } else {
                Field::Null
            },
        )
        .set(
            "networkReference",
            if reached_gateway && !blocked {
                network_reference
                    .clone()
                    .map(Field::from)
                    .unwrap_or(Field::Null)
            } else {
                Field::Null
            },
        )
        .set("requestedAmount", amount_text.clone())
        .set("surchargeAmount", breakdown.payer_surcharge.clone())
        .set("totalChargedAmount", breakdown.total_charged.clone())
        .set(
            "gatewayAmountWire",
            if blocked {
                Field::Null
            } else {
                Field::from(wire.clone())
            },
        )
        .set(
            "settledAmount",
            if settled {
                let (_, settled_amount) =
                    wire_amount(&gateway.code, decimal_of(&breakdown.total_charged)?);
                Field::from(settled_amount)
            } else {
                Field::Null
            },
        )
        .set(
            "gatewayFeeAmount",
            if blocked {
                Field::Null
            } else {
                Field::from(decimal_of(&gateway_fee)?)
            },
        )
        .set("platformCommissionAmount", breakdown.commission.clone())
        .set("netMerchantAmount", breakdown.merchant_credited.clone())
        .set("feeBearer", breakdown.fee_bearer.clone())
        .set("settlementTarget", credential.settlement_target.clone())
        .set("currency", "LYD")
        .set("customerFieldsMasked", customer_fields)
        .set(
            "publicOutputs",
            serde_json::json!({"reference": reference, "status": status}),
        )
        .set("contextCiphertext", "")
        .set("pointOfNoReturn", point_of_no_return)
        .set("otpAttempts", otp_attempts)
        .set(
            "lastOtpSentAt",
            last_otp_sent_at.map(Field::from).unwrap_or(Field::Null),
        )
        .set("clientIp", ip)
        .set("userAgent", USER_AGENTS[index % USER_AGENTS.len()])
        .set("expiresAt", expires_row)
        .set("graceExpiresAt", grace_row)
        .set(
            "nextCheckAt",
            next_check_at.map(Field::from).unwrap_or(Field::Null),
        )
        .set("ledgerEntryId", Field::Null)
        .set(
            "terminalAt",
            terminal_at.map(Field::from).unwrap_or(Field::Null),
        );
    crate::push_row!(ctx.dataset.payment_attempts, row);

    let context_value = if blocked {
        serde_json::json!({})
    } else {
        let mut map = serde_json::Map::new();
        map.insert(
            "process_id".to_string(),
            serde_json::Value::String(
                sha256_like(ctx, &format!("proc:{attempt_id}"))
                    .get(0..16)
                    .unwrap_or("0000000000000000")
                    .to_string(),
            ),
        );
        map.insert(
            "phase".to_string(),
            serde_json::Value::String(path.last().cloned().unwrap_or_default()),
        );
        if reached_gateway {
            for (key, value) in gateway_state_for(
                ctx,
                &gateway.code,
                &attempt_id,
                &reference,
                &provider_reference,
                &wire,
            ) {
                map.insert(key, value);
            }
        }
        serde_json::Value::Object(map)
    };
    ctx.meta.pending_secrets.push(PendingSecret {
        collection: "paymentAttempts",
        row_id: attempt_id.clone(),
        field: "contextCiphertext",
        plaintext: context_value.to_string(),
        key_id: "attempt-context".to_string(),
        mode: PendingSecretMode::Context,
    });
    ctx.meta.attempts.insert(
        attempt_id.clone(),
        AttemptMeta {
            path: path.clone(),
            times: times.clone(),
            kind: meta_kind,
            ownership_mode: ownership,
            fee_accrual: fee_accrual_of(cost_model) && ownership == OwnershipMode::PlatformClearing,
            gateway_id: route.gateway_id.clone(),
            gateway_code: gateway.code.clone(),
            wallet_gl_account_id: plan.wallet_gl_account_id.clone(),
            wallet_id: plan.wallet_id.clone(),
            rail_mode: mode.clone(),
            reached_gateway,
            gateway_truth,
            aml_case_status: None,
            aml_severity: None,
            hold_entry_id: None,
            refund: None,
            dispute_at: None,
            failure_code: failure_code.clone(),
            post_settlement: match kind {
                Kind::Refunded => Some("REFUNDED".to_string()),
                Kind::PartiallyRefunded => Some("PARTIALLY_REFUNDED".to_string()),
                Kind::Disputed => Some("DISPUTED".to_string()),
                _ => None,
            },
        },
    );

    // ---- step logs: one per remote call the path implies
    struct Call {
        phase: &'static str,
        at: NaiveDateTime,
        outcome: String,
        http: Option<i64>,
        response: String,
        duration: i64,
    }
    let mut calls: Vec<Call> = Vec::new();
    let has = |name: &str| path.iter().position(|step| step == name);
    if reached_gateway && !blocked {
        if let Some(position) = has("INITIATING") {
            if let Some(at) = times.get(position).copied() {
                calls.push(Call {
                    phase: "INITIATE",
                    at,
                    outcome: "AWAITING_CUSTOMER".to_string(),
                    http: Some(200),
                    response: serde_json::json!({"status": "PENDING", "provider_reference": provider_reference}).to_string(),
                    duration: ctx.rng.int(180, 1_800),
                });
            }
        }
        if let Some(position) = has("VERIFYING").or_else(|| has("AUTHORIZING")) {
            if let Some(at) = times.get(position).copied() {
                let terminal = path.last().cloned().unwrap_or_default();
                let failed = terminal == "FAILED";
                let unknown = terminal == "UNKNOWN";
                calls.push(Call {
                    phase: "SUBMIT",
                    at,
                    outcome: if failed {
                        failure_code.clone().unwrap_or_else(|| "TERMINAL_DECLINE".to_string())
                    } else if unknown {
                        "TIMEOUT".to_string()
                    } else {
                        "ACCEPTED".to_string()
                    },
                    http: if unknown {
                        if ctx.rng.chance(60.0) { Some(504) } else { None }
                    } else if failed && failure_code.as_deref() == Some("GATEWAY_FAULT") {
                        Some(502)
                    } else {
                        Some(200)
                    },
                    response: if unknown {
                        serde_json::json!({"error": "gateway did not return a definitive status"}).to_string()
                    } else {
                        serde_json::json!({
                            "status": if failed { "FAILED" } else { "PENDING" },
                            "code": if failed { failure_code.clone().unwrap_or_default() } else { "00".to_string() }
                        })
                        .to_string()
                    },
                    duration: if unknown { 15_000 } else { ctx.rng.int(250, 2_600) },
                });
                if settled || failed || kind == Kind::Conflict || kind == Kind::Unknown {
                    calls.push(Call {
                        phase: "VERIFY",
                        at: add_seconds(at, 1.5),
                        outcome: if kind == Kind::Conflict || failed {
                            "FAILED".to_string()
                        } else if settled {
                            "SUCCEEDED".to_string()
                        } else {
                            "UNKNOWN".to_string()
                        },
                        http: Some(200),
                        response: serde_json::json!({
                            "status": if kind == Kind::Conflict || failed { "FAILED" } else if settled { "PAID" } else { "PENDING" },
                            "amount": wire_amount(&gateway.code, decimal_of(&breakdown.total_charged)?).1
                        })
                        .to_string(),
                        duration: ctx.rng.int(120, 900),
                    });
                }
            }
        }
    }
    let hard_ceiling = last_time;
    for (order, call) in calls.iter().enumerate() {
        let at = call.at.min(hard_ceiling);
        crate::push_row!(
            ctx.dataset.attempt_step_logs,
            Row::new()
                .set("id", ctx.next_id("step-log")?)
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("attemptId", attempt_id.clone())
                .set("gatewayVersionId", version_id.clone())
                .set("phase", call.phase)
                .set("stepId", Field::Null)
                .set("stepOrder", order as i64)
                .set(
                    "redactedRequestJson",
                    serde_json::json!({
                        "reference": reference,
                        "amount": wire,
                        "currency": "LYD",
                        "customer": masked_phone,
                    }),
                )
                .set("redactedResponseText", call.response.clone())
                .set(
                    "httpStatus",
                    call.http.map(Field::from).unwrap_or(Field::Null),
                )
                .set("durationMs", call.duration)
                .set("outcome", call.outcome.clone()),
        );
    }

    // ---- inbound webhook evidence
    if let Some(channel_id) = catalog.channel_by_version.get(&version_id) {
        let push_inbound = |ctx: &mut SeederContext,
                            at: NaiveDateTime,
                            verified: bool,
                            processing_result: &str,
                            event_status: &str,
                            verification_error: Option<&str>|
         -> Result<(), SyntheticSeedError> {
            if at > ctx.timeline.end {
                return Ok(());
            }
            let event_id = ctx.next_id("inbound-event")?;
            let body = serde_json::json!({
                "event_id": event_id.clone(),
                "our_reference": reference.clone(),
                "provider_reference": provider_reference.clone(),
                "status": event_status,
                "amount": wire.clone(),
                "currency": "LYD",
                "environment": env.clone(),
                "timestamp": crate::synthetic_seed::registry::format_iso(at),
            });
            crate::push_row!(ctx.dataset.inbound_events,
                Row::new()
                    .set("id", event_id.clone())
                    .set("createdAt", at)
                    .set("updatedAt", at)
                    .set("channelId", channel_id.clone())
                    .set("gatewayId", route.gateway_id.clone())
                    .set("env", env.clone())
                    .set("rawBodyBytes", body.to_string().into_bytes())
                    .set(
                        "redactedHeadersJson",
                        serde_json::json!({"content-type": "application/json", "x-fake-rails-signature": "******"}),
                    )
                    .set("sourceIp", "127.0.0.1")
                    .set("verified", verified)
                    .set(
                        "verificationError",
                        verification_error.map(Field::from).unwrap_or(Field::Null),
                    )
                    .set("dedupeKey", sha256_like(ctx, &format!("inbound:{event_id}")))
                    .set("attemptId", attempt_id.clone())
                    .set("receivedAt", at)
                    .set("processedAt", add_seconds(at, ctx.rng.next() * 2.0))
                    .set("processingResult", processing_result.to_string()),
            );
            Ok(())
        };
        if kind == Kind::Conflict {
            push_inbound(
                ctx,
                add_seconds(last_time, 2.0),
                true,
                "CONFLICTING_TRUSTED_SIGNALS",
                "PAID",
                None,
            )?;
        } else if kind == Kind::LateSuccess {
            push_inbound(ctx, last_time, true, "LATE_SUCCESS", "PAID", None)?;
        } else if settled && status == "SUCCEEDED" && ctx.rng.chance(55.0) {
            let at = times
                .len()
                .checked_sub(2)
                .and_then(|index| times.get(index))
                .copied()
                .unwrap_or(last_time);
            push_inbound(ctx, add_seconds(at, 0.5), true, "PAID", "PAID", None)?;
        } else if kind == Kind::Failed && ctx.rng.chance(6.0) {
            push_inbound(
                ctx,
                add_seconds(last_time, 1.0),
                false,
                "REJECTED_UNVERIFIED",
                "PAID",
                Some("SIGNATURE_MISMATCH"),
            )?;
        }
    }

    // ---- link counters
    let counter = link_counters
        .entry(plan.id.clone())
        .or_insert_with(|| LinkCounter {
            confirmed: 0,
            active: 0,
            last: created_at,
            cancelled: false,
        });
    if settled {
        counter.confirmed += 1;
    }
    if in_flight {
        counter.active += 1;
    }
    if status == "CANCELLED" {
        counter.cancelled = true;
    }
    if last_time > counter.last {
        counter.last = last_time;
    }
    previous_ids.push(attempt_id);

    Ok(Some(AttemptOutcome {
        terminal_at: last_time,
    }))
}

/// Runs generator 04.
pub fn generate_links_and_attempts(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let volumes = ctx.config.volumes;
    let end = ctx.timeline.end;
    let days = iterate_days(&ctx.timeline);
    let mut cumulative: Vec<f64> = Vec::with_capacity(days.len());
    let mut running = 0.0;
    for day in &days {
        running += day.multiplier;
        cumulative.push(running);
    }
    let sample_day = |ctx: &mut SeederContext| -> Option<chrono::NaiveDate> {
        if days.is_empty() || running <= 0.0 {
            return days.first().map(|day| day.date);
        }
        let roll = ctx.rng.next() * running;
        let mut low = 0_usize;
        let mut high = days.len() - 1;
        while low < high {
            let mid = (low + high) >> 1;
            if cumulative.get(mid).copied().unwrap_or(0.0) < roll {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        days.get(low).map(|day| day.date)
    };

    let apps_by_id: BTreeMap<String, AppInfo> = ctx
        .dataset
        .applications
        .iter()
        .filter_map(|app| {
            Some((
                app.id()?.to_string(),
                AppInfo {
                    id: app.id()?.to_string(),
                    status: app.text_or("status", "DRAFT").to_string(),
                    created_at: app.time("createdAt")?,
                    assigned_wallet_id: app.text("assignedWalletId")?.to_string(),
                },
            ))
        })
        .collect();
    let merchants: Vec<MerchantInfo> = ctx.meta.merchants.values().cloned().collect();
    let operating: Vec<MerchantInfo> = merchants
        .into_iter()
        .filter(|merchant| {
            merchant.activated_at.is_some()
                && !merchant.application_ids.is_empty()
                && matches!(merchant.status.as_str(), "ACTIVE" | "SUSPENDED" | "CLOSED")
        })
        .collect();
    if operating.is_empty() {
        return Ok(());
    }
    let merchants_with_apps: Vec<MerchantInfo> = operating
        .into_iter()
        .filter(|merchant| {
            merchant.application_ids.iter().any(|id| {
                apps_by_id
                    .get(id)
                    .is_some_and(|app| app.status != "DRAFT" && app.status != "PENDING")
            })
        })
        .collect();
    if merchants_with_apps.is_empty() {
        return Ok(());
    }
    let mut merchant_weights: Vec<f64> = Vec::with_capacity(merchants_with_apps.len());
    for _ in &merchants_with_apps {
        let gauss = (-2.0 * (1.0 - ctx.rng.next()).max(f64::MIN_POSITIVE).ln()).sqrt()
            * (2.0 * std::f64::consts::PI * ctx.rng.next()).cos();
        merchant_weights.push((1.1 * gauss).exp());
    }
    let mut merchant_cumulative: Vec<f64> = Vec::with_capacity(merchant_weights.len());
    let mut total_weight = 0.0;
    for weight in &merchant_weights {
        total_weight += weight;
        merchant_cumulative.push(total_weight);
    }

    let rail_by_id: BTreeMap<String, RailRef> = ctx
        .refs
        .rails
        .iter()
        .map(|rail| (rail.id.clone(), rail.clone()))
        .collect();
    let gateway_by_id: BTreeMap<String, GatewayRef> = ctx
        .refs
        .gateways
        .iter()
        .map(|gateway| (gateway.id.clone(), gateway.clone()))
        .collect();
    let routes: Vec<RouteRef> = ctx
        .refs
        .routes
        .iter()
        .filter(|route| route.status == "ACTIVE")
        .cloned()
        .collect();
    let platform_credentials: Vec<CredentialRef> = ctx
        .refs
        .credentials
        .iter()
        .filter(|credential| credential.owner_type == "PLATFORM" && credential.status != "REVOKED")
        .cloned()
        .collect();
    let mut merchant_credentials: BTreeMap<String, Vec<CredentialRef>> = BTreeMap::new();
    for credential in &ctx.refs.credentials {
        if credential.owner_type == "MERCHANT" && credential.status == "VERIFIED" {
            if let Some(merchant_id) = &credential.owner_merchant_id {
                merchant_credentials
                    .entry(merchant_id.clone())
                    .or_default()
                    .push(credential.clone());
            }
        }
    }
    let mut version_by_gateway: BTreeMap<String, String> = BTreeMap::new();
    for gateway in &ctx.refs.gateways {
        if let Some(version) = ctx.live_version_of(&gateway.id) {
            version_by_gateway.insert(gateway.id.clone(), version);
        }
    }
    let mut channel_by_version: BTreeMap<String, String> = BTreeMap::new();
    for channel in &ctx.refs.confirmation_channels {
        if channel.channel_type == "WEBHOOK" {
            channel_by_version
                .entry(channel.gateway_version_id.clone())
                .or_insert_with(|| channel.id.clone());
        }
    }
    for channel in &ctx.dataset.confirmation_channels {
        if channel.text("type") == Some("WEBHOOK") {
            if let (Some(version), Some(id)) = (channel.text("gatewayVersionId"), channel.id()) {
                channel_by_version
                    .entry(version.to_string())
                    .or_insert_with(|| id.to_string());
            }
        }
    }
    let mut all_profiles: Vec<CommissionProfileRef> = ctx.refs.commission_profiles.clone();
    for row in &ctx.dataset.commission_profiles {
        if let (Some(id), Some(rail_code), Some(calc_type), Some(min_fee), Some(effective_from)) = (
            row.text("id"),
            row.text("railCode"),
            row.text("calcType"),
            row.decimal("minFee"),
            row.time("effectiveFrom"),
        ) {
            all_profiles.push(CommissionProfileRef {
                id: id.to_string(),
                merchant_id: row.text("merchantId").map(str::to_string),
                application_id: row.text("applicationId").map(str::to_string),
                rail_code: rail_code.to_string(),
                calc_type: calc_type.to_string(),
                flat_fee: row.decimal("flatFee").unwrap_or_default(),
                percentage_rate: row.decimal("percentageRate").unwrap_or_default(),
                tiers_json: row.json("tiersJson").cloned(),
                min_fee,
                max_fee: row.decimal("maxFee"),
                effective_from,
                effective_to: row.time("effectiveTo"),
            });
        }
    }
    let mut profiles_by_merchant_rail: BTreeMap<String, Vec<CommissionProfileRef>> =
        BTreeMap::new();
    let mut platform_profiles: BTreeMap<String, Vec<CommissionProfileRef>> = BTreeMap::new();
    for profile in all_profiles {
        if let Some(merchant_id) = &profile.merchant_id {
            profiles_by_merchant_rail
                .entry(format!("{merchant_id}:{}", profile.rail_code))
                .or_default()
                .push(profile);
        } else {
            platform_profiles
                .entry(profile.rail_code.clone())
                .or_default()
                .push(profile);
        }
    }
    let mut routes_by_rail: BTreeMap<String, Vec<RouteRef>> = BTreeMap::new();
    for route in &routes {
        routes_by_rail
            .entry(route.rail_id.clone())
            .or_default()
            .push(route.clone());
    }
    let rail_ids: Vec<String> = routes_by_rail.keys().cloned().collect();
    let rail_weights: Vec<f64> = rail_ids
        .iter()
        .map(|id| {
            rail_popularity(
                rail_by_id
                    .get(id)
                    .map(|rail| rail.code.as_str())
                    .unwrap_or(""),
            )
        })
        .collect();
    if routes.is_empty() || platform_credentials.is_empty() {
        return Ok(());
    }
    let live_merchants: Vec<MerchantInfo> = merchants_with_apps
        .iter()
        .filter(|merchant| merchant.status == "ACTIVE")
        .cloned()
        .collect();
    let catalog = Catalog {
        apps_by_id,
        gateway_by_id,
        rail_by_id,
        platform_credentials,
        merchant_credentials,
        version_by_gateway,
        channel_by_version,
        profiles_by_merchant_rail,
        platform_profiles,
        routes_by_rail,
        rail_ids,
        rail_weights,
        merchant_cumulative,
        merchants_with_apps: merchants_with_apps.clone(),
        live_merchants,
        hold_threshold: AML_HOLD_THRESHOLD,
    };

    // ----------------------------------------------------------- volumes
    let attempt_total = volumes.payment_attempts;
    let tail_count = attempt_total
        .min((attempt_total as f64 * LIVE_SHARE).round() as usize)
        .min(if attempt_total >= 50 {
            attempt_total
        } else {
            0
        });
    let tail_count = tail_count.max(if attempt_total >= 50 { 1 } else { 0 });
    let normal_attempts = attempt_total.saturating_sub(tail_count);
    let normal_links = volumes.payment_links.saturating_sub(tail_count).max(1);

    let make_link = |ctx: &mut SeederContext,
                     index: usize,
                     tail: bool,
                     force_high: bool|
     -> Result<Option<LinkPlan>, SyntheticSeedError> {
        for tries in 0..40 {
            let merchant = if tail {
                if force_high {
                    pick_high_ticket_merchant(ctx, &catalog)
                } else {
                    pick_live_merchant(ctx, &catalog)
                }
            } else {
                pick_merchant(ctx, &catalog)
            };
            let Some(merchant) = merchant else {
                return Ok(None);
            };
            let apps = usable_apps(&catalog, &merchant);
            if apps.is_empty() {
                continue;
            }
            let app_index = (ctx.rng.next() * apps.len() as f64).floor() as usize;
            let Some(app) = apps.get(app_index.min(apps.len() - 1)).copied() else {
                continue;
            };
            let mut created_at = if tail {
                end - chrono::Duration::minutes(ctx.rng.int(20, 36 * 60))
            } else {
                let Some(day) = sample_day(ctx) else {
                    return Ok(None);
                };
                let hour = business_hour(&mut ctx.rng, Some(day));
                tripoli_date_time(
                    day,
                    hour,
                    ctx.rng.int(0, 59) as u32,
                    ctx.rng.int(0, 59) as u32,
                )
                .unwrap_or(end)
            };
            let link_window = |merchant: &MerchantInfo, at: NaiveDateTime| {
                merchant
                    .activated_at
                    .is_some_and(|activated| at >= activated)
                    && merchant
                        .stopped_at
                        .is_none_or(|stopped| at < stopped - chrono::Duration::hours(3))
                    && at <= end - chrono::Duration::hours(4)
            };
            if !tail && !link_window(&merchant, created_at) {
                if tries < 30 {
                    continue;
                }
                let Some(activated) = merchant.activated_at else {
                    continue;
                };
                let hi = (merchant.stopped_at.unwrap_or(end) - chrono::Duration::hours(3))
                    .min(end - chrono::Duration::hours(4));
                if hi <= activated {
                    continue;
                }
                created_at = between(ctx, activated, hi);
            }
            if created_at < app.created_at {
                created_at = end
                    .checked_sub_signed(chrono::Duration::hours(4))
                    .unwrap_or(end)
                    .min(app.created_at + chrono::Duration::minutes(ctx.rng.int(1, 60)));
            }
            if !tail && !link_window(&merchant, created_at) {
                continue;
            }
            if tail && (merchant.status != "ACTIVE" || app.status != "ACTIVE") {
                continue;
            }
            let wallet = merchant
                .wallets
                .iter()
                .find(|wallet| wallet.id == app.assigned_wallet_id)
                .or_else(|| merchant.wallets.first());
            let Some(wallet) = wallet else {
                continue;
            };
            let infinite = !tail && ctx.rng.chance(9.0);
            let fee_bearer = ctx
                .rng
                .weighted(&[
                    ("MERCHANT_ABSORBS", 70.0),
                    ("PAYER_SURCHARGE", 20.0),
                    ("SPLIT", 10.0),
                ])
                .unwrap_or("MERCHANT_ABSORBS")
                .to_string();
            let link_id = ctx.next_id("link")?;
            let key = format!(
                "PL{}{}",
                ctx.config
                    .namespace
                    .chars()
                    .take(6)
                    .collect::<String>()
                    .to_ascii_uppercase(),
                base36_upper(index, 7)
            );
            let amount = if force_high {
                price_point(ctx.rng.next(), 15_000.0, merchant.ticket_max.max(15_500.0))
            } else {
                price_point(
                    ctx.rng.next(),
                    merchant.ticket_min,
                    if tail {
                        merchant.ticket_max.min(14_000.0)
                    } else {
                        merchant.ticket_max
                    },
                )
            };
            let use_count = if infinite || ctx.rng.chance(88.0) {
                1
            } else {
                ctx.rng.int(2, 5)
            };
            let row = Row::new()
                .set("id", link_id.clone())
                .set("createdAt", created_at)
                .set("updatedAt", created_at)
                .set("key", key)
                .set("applicationId", app.id.clone())
                .set("walletId", wallet.id.clone())
                .set("env", ctx.execution_plane.clone())
                .set("amount", amount)
                .set("currency", "LYD")
                .set("feeBearer", fee_bearer.clone())
                .set(
                    "splitRatioJson",
                    if fee_bearer == "SPLIT" {
                        serde_json::json!({"platformShare": "0.5"})
                    } else {
                        serde_json::Value::Null
                    },
                )
                .set("infiniteUse", infinite)
                .set("useCount", use_count)
                .set("confirmedCount", 0_i64)
                .set("activeLockedCount", 0_i64)
                .set(
                    "redirectUrl",
                    if ctx.rng.chance(50.0) {
                        Field::from(format!(
                            "https://{}.example.ly/thanks",
                            ctx.config.namespace
                        ))
                    } else {
                        Field::Null
                    },
                )
                .set("railWhitelist", Field::Null)
                .set("state", "PENDING")
                .set("expiresAt", Field::Null);
            let window_end = (end - chrono::Duration::hours(4))
                .min(merchant.stopped_at.unwrap_or(end) - chrono::Duration::hours(1))
                .min(created_at + chrono::Duration::days(180));
            let app_id = app.id.clone();
            let wallet_id = wallet.id.clone();
            let wallet_gl_account_id = wallet.gl_account_id.clone();
            return Ok(Some(LinkPlan {
                id: link_id,
                row,
                merchant,
                app_id,
                wallet_id,
                wallet_gl_account_id,
                infinite,
                attempts: 0,
                window_start: created_at,
                window_end,
            }));
        }
        Ok(None)
    };

    let mut plans: Vec<LinkPlan> = Vec::new();
    for index in 0..normal_links {
        if let Some(plan) = make_link(ctx, index, false, false)? {
            plans.push(plan);
        }
    }
    let main_links = plans.len();
    let tail_kinds: Vec<Kind> = (0..tail_count)
        .map(|_| {
            ctx.rng
                .weighted(&live_kind_weights())
                .unwrap_or(Kind::AwaitingCustomer)
        })
        .collect();
    for (index, kind) in tail_kinds.iter().enumerate() {
        if let Some(plan) = make_link(ctx, normal_links + index, true, *kind == Kind::AmlHeld)? {
            plans.push(plan);
        }
    }
    if main_links == 0 {
        return Ok(());
    }
    let reusable: Vec<usize> = (0..main_links)
        .filter(|index| plans.get(*index).is_some_and(|plan| plan.infinite))
        .collect();
    for index in 0..main_links.min(normal_attempts) {
        if let Some(plan) = plans.get_mut(index) {
            plan.attempts = 1;
        }
    }
    let mut extra = normal_attempts.saturating_sub(main_links);
    while extra > 0 {
        extra -= 1;
        if !reusable.is_empty() && ctx.rng.chance(65.0) {
            let choice = (ctx.rng.next() * reusable.len() as f64).floor() as usize;
            if let Some(index) = reusable.get(choice.min(reusable.len() - 1)) {
                if let Some(plan) = plans.get_mut(*index) {
                    plan.attempts += 1;
                }
            }
        } else {
            let choice = (ctx.rng.next() * main_links as f64).floor() as usize;
            if let Some(plan) = plans.get_mut(choice.min(main_links - 1)) {
                if plan.infinite || plan.attempts >= 4 {
                    let alt = (ctx.rng.next() * main_links as f64).floor() as usize;
                    if let Some(plan) = plans.get_mut(alt.min(main_links - 1)) {
                        plan.attempts += 1;
                    }
                } else {
                    plan.attempts += 1;
                }
            }
        }
    }
    for index in main_links..plans.len() {
        if let Some(plan) = plans.get_mut(index) {
            plan.attempts = 1;
        }
    }

    let mut link_counters: BTreeMap<String, LinkCounter> = BTreeMap::new();
    let mut groups_by_link: BTreeMap<String, Vec<GroupInfo>> = BTreeMap::new();
    let mut attempt_sequence = 0_usize;

    let hold_adjusted =
        |ctx: &mut SeederContext, amount: Decimal, kind: Kind, at: NaiveDateTime| {
            if amount < catalog.hold_threshold || kind == Kind::Blocked {
                return kind;
            }
            if at > end - chrono::Duration::days(5) {
                return Kind::AmlHeld;
            }
            if ctx.rng.chance(82.0) {
                Kind::AmlReleased
            } else {
                Kind::AmlVoided
            }
        };

    for index in 0..main_links {
        let Some((created, infinite, attempts, window_end, plan_amount)) =
            plans.get(index).map(|plan| {
                (
                    plan.window_start,
                    plan.infinite,
                    plan.attempts,
                    plan.window_end,
                    plan.row.amount("amount").unwrap_or_default(),
                )
            })
        else {
            continue;
        };
        let mut previous_ids: Vec<String> = Vec::new();
        if infinite {
            let mut business_times: Vec<NaiveDateTime> = Vec::with_capacity(attempts);
            for _ in 0..attempts {
                let mut chosen = None;
                for _ in 0..25 {
                    let Some(day) = sample_day(ctx) else {
                        break;
                    };
                    let hour = business_hour(&mut ctx.rng, Some(day));
                    if let Some(at) = tripoli_date_time(
                        day,
                        hour,
                        ctx.rng.int(0, 59) as u32,
                        ctx.rng.int(0, 59) as u32,
                    ) {
                        if at >= created && at <= window_end {
                            chosen = Some(at);
                            break;
                        }
                    }
                }
                business_times.push(chosen.unwrap_or_else(|| between(ctx, created, window_end)));
            }
            business_times.sort();
            for at in business_times {
                let kind = ctx
                    .rng
                    .weighted(&settled_kind_weights())
                    .unwrap_or(Kind::Succeeded);
                let kind = hold_adjusted(ctx, plan_amount, kind, at);
                let Some(plan) = plans.get_mut(index) else {
                    break;
                };
                build_attempt(
                    ctx,
                    plan,
                    kind,
                    at,
                    &mut previous_ids,
                    &catalog,
                    &mut attempt_sequence,
                    &mut link_counters,
                    &mut groups_by_link,
                )?;
            }
            continue;
        }
        let mut next = add_seconds(created, ctx.rng.int(5, 600) as f64);
        for attempt in 0..attempts {
            let last = attempt + 1 == attempts;
            let mut kind = if last {
                ctx.rng.weighted(&settled_kind_weights())
            } else {
                ctx.rng.weighted(&retry_kind_weights())
            }
            .unwrap_or(Kind::Succeeded);
            if kind == Kind::LateSuccess && next > end - chrono::Duration::hours(26) {
                kind = Kind::Expired;
            }
            if matches!(
                kind,
                Kind::Refunded | Kind::PartiallyRefunded | Kind::Disputed
            ) && next > end - chrono::Duration::days(3)
            {
                kind = Kind::Succeeded;
            }
            if matches!(kind, Kind::AmlHeld | Kind::AmlReleased | Kind::AmlVoided)
                && next > end - chrono::Duration::days(5)
                && kind != Kind::AmlHeld
            {
                kind = Kind::AmlHeld;
            }
            if next > window_end.min(end - chrono::Duration::hours(4)) {
                break;
            }
            kind = hold_adjusted(ctx, plan_amount, kind, next);
            let Some(plan) = plans.get_mut(index) else {
                break;
            };
            let Some(outcome) = build_attempt(
                ctx,
                plan,
                kind,
                next,
                &mut previous_ids,
                &catalog,
                &mut attempt_sequence,
                &mut link_counters,
                &mut groups_by_link,
            )?
            else {
                break;
            };
            next = add_seconds(outcome.terminal_at, ctx.rng.int(30, 20 * 60) as f64);
        }
    }

    for index in main_links..plans.len() {
        let Some(link_created) = plans.get(index).map(|plan| plan.window_start) else {
            continue;
        };
        let kind = tail_kinds
            .get(index - main_links)
            .copied()
            .unwrap_or(Kind::AwaitingCustomer);
        let age = match kind {
            Kind::AmlHeld => ctx.rng.int(20, 9 * 24 * 60),
            Kind::Unknown | Kind::Conflict => ctx.rng.int(20, 5 * 24 * 60),
            _ => ctx.rng.int(1, 8),
        };
        let created_at = end - chrono::Duration::minutes(age);
        let at = created_at.max(link_created + chrono::Duration::minutes(1));
        if at > end - chrono::Duration::minutes(2) {
            continue;
        }
        if let Some(plan) = plans.get_mut(index) {
            if plan.window_start > at - chrono::Duration::minutes(1) {
                let adjusted = at
                    - chrono::Duration::minutes(1)
                    - chrono::Duration::seconds(ctx.rng.int(0, 600));
                plan.window_start = adjusted;
                plan.row.put("createdAt", adjusted);
                plan.row.put("updatedAt", adjusted);
            }
        }
        let Some(plan) = plans.get_mut(index) else {
            continue;
        };
        let mut previous_ids: Vec<String> = Vec::new();
        build_attempt(
            ctx,
            plan,
            kind,
            at,
            &mut previous_ids,
            &catalog,
            &mut attempt_sequence,
            &mut link_counters,
            &mut groups_by_link,
        )?;
    }

    // The late-success-after-winner SUSPENSE case.
    let mut attempts_by_link: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, attempt) in ctx.dataset.payment_attempts.iter().enumerate() {
        if let Some(link_id) = attempt.text("linkId") {
            attempts_by_link
                .entry(link_id.to_string())
                .or_default()
                .push(index);
        }
    }
    for (link_id, mut indexes) in attempts_by_link {
        let Some(plan) = plans.iter().find(|plan| plan.id == link_id) else {
            continue;
        };
        if plan.infinite || indexes.len() < 2 || plan.row.int("useCount") != Some(1) {
            continue;
        }
        indexes.sort_by_key(|index| {
            ctx.dataset
                .payment_attempts
                .get(*index)
                .and_then(|row| row.time("createdAt"))
        });
        let winner = indexes.iter().copied().find(|index| {
            ctx.dataset.payment_attempts.get(*index).is_some_and(|row| {
                row.text("status") == Some("SUCCEEDED")
                    && row
                        .id()
                        .and_then(|id| ctx.meta.attempts.get(id))
                        .is_some_and(|meta| meta.kind == AttemptKind::Normal)
            })
        });
        let Some(loser_index) = indexes.first().copied() else {
            continue;
        };
        let Some(winner_index) = winner else {
            continue;
        };
        if winner_index == loser_index {
            continue;
        }
        let Some(loser) = ctx.dataset.payment_attempts.get(loser_index) else {
            continue;
        };
        if loser.text("status") != Some("EXPIRED") || !ctx.rng.chance(8.0) {
            continue;
        }
        let winner_terminal = ctx
            .dataset
            .payment_attempts
            .get(winner_index)
            .and_then(|row| row.time("terminalAt"));
        let loser_grace = loser.time("graceExpiresAt");
        let Some(winner_terminal) = winner_terminal else {
            continue;
        };
        let late_at = add_seconds(winner_terminal, ctx.rng.int(300, 2 * 3_600) as f64);
        if late_at > end || loser_grace.is_none_or(|grace| late_at > grace) {
            continue;
        }
        let Some(loser_id) = loser.id().map(str::to_string) else {
            continue;
        };
        let Some(info) = ctx.meta.attempts.get(&loser_id).cloned() else {
            continue;
        };
        let gateway_code = info.gateway_code.clone();
        let total = loser.amount("totalChargedAmount").unwrap_or_default();
        let settled_amount = wire_amount(&gateway_code, total).1;
        if let Some(meta) = ctx.meta.attempts.get_mut(&loser_id) {
            meta.kind = AttemptKind::Suspense;
            meta.path.push("SUCCEEDED".to_string());
            meta.times.push(late_at);
            meta.gateway_truth = Some(GatewayTruth::Paid);
        }
        if let Some(row) = ctx.dataset.payment_attempts.get_mut(loser_index) {
            row.put("status", "SUCCEEDED");
            row.put("substatus", "SUSPENSE_SETTLEMENT");
            row.put("updatedAt", late_at);
            row.put("terminalAt", late_at);
            row.put("settledAmount", settled_amount);
            row.put("pointOfNoReturn", true);
        }
        if let Some(counter) = link_counters.get_mut(&link_id) {
            if late_at > counter.last {
                counter.last = late_at;
            }
        }
        let version_id = ctx
            .dataset
            .payment_attempts
            .get(loser_index)
            .and_then(|row| row.text("gatewayVersionId"))
            .map(str::to_string);
        if let Some(channel_id) = version_id
            .as_ref()
            .and_then(|version| catalog.channel_by_version.get(version))
            .cloned()
        {
            let event_id = ctx.next_id("inbound-event")?;
            let body = serde_json::json!({
                "event_id": event_id.clone(),
                "our_reference": ctx.dataset.payment_attempts.get(loser_index).and_then(|row| row.text("reference")),
                "provider_reference": ctx.dataset.payment_attempts.get(loser_index).and_then(|row| row.text("providerReference")),
                "status": "PAID",
                "amount": ctx.dataset.payment_attempts.get(loser_index).and_then(|row| row.text("gatewayAmountWire")),
                "currency": "LYD",
                "timestamp": crate::synthetic_seed::registry::format_iso(late_at),
            });
            crate::push_row!(ctx.dataset.inbound_events,
                Row::new()
                    .set("id", event_id.clone())
                    .set("createdAt", late_at)
                    .set("updatedAt", late_at)
                    .set("channelId", channel_id)
                    .set("gatewayId", info.gateway_id)
                    .set("env", ctx.dataset.payment_attempts.get(loser_index).and_then(|row| row.text("env")).unwrap_or(&ctx.execution_plane))
                    .set("rawBodyBytes", body.to_string().into_bytes())
                    .set(
                        "redactedHeadersJson",
                        serde_json::json!({"content-type": "application/json", "x-fake-rails-signature": "******"}),
                    )
                    .set("sourceIp", "127.0.0.1")
                    .set("verified", true)
                    .set("verificationError", Field::Null)
                    .set("dedupeKey", sha256_like(ctx, &format!("inbound:{event_id}")))
                    .set("attemptId", loser_id)
                    .set("receivedAt", late_at)
                    .set("processedAt", add_seconds(late_at, 1.0))
                    .set("processingResult", "SUSPENSE_SETTLEMENT"),
            );
        }
    }

    // ------------------------------------------------------ link finalisation
    for index in 0..plans.len() {
        let plan_id = plans
            .get(index)
            .map(|plan| plan.id.clone())
            .unwrap_or_default();
        let counters = link_counters.get(&plan_id);
        let Some(plan) = plans.get_mut(index) else {
            continue;
        };
        if counters.is_none() {
            let expires_at = (plan.row.time("createdAt").unwrap_or(end)
                + chrono::Duration::hours(ctx.rng.int(2, 72)))
            .min(end);
            let state = if expires_at > end {
                "PENDING"
            } else if ctx.rng.chance(8.0) {
                "CANCELLED"
            } else {
                "EXPIRED"
            };
            plan.row.put("expiresAt", expires_at);
            plan.row.put("state", state);
            plan.row.put(
                "updatedAt",
                if state == "PENDING" {
                    plan.window_start
                } else {
                    expires_at
                },
            );
            crate::push_row!(ctx.dataset.payment_links, plan.row.clone());
            continue;
        }
        let (confirmed, still_active, cancelled, last_event) = (
            counters.map(|counter| counter.confirmed).unwrap_or(0),
            counters.map(|counter| counter.active).unwrap_or(0),
            counters.map(|counter| counter.cancelled).unwrap_or(false),
            counters
                .map(|counter| counter.last)
                .unwrap_or(plan.window_start),
        );
        let use_count = plan
            .row
            .int("useCount")
            .unwrap_or(1)
            .max(confirmed + still_active);
        plan.row.put("confirmedCount", confirmed);
        plan.row.put("activeLockedCount", still_active);
        plan.row.put("useCount", use_count);
        plan.row.put("updatedAt", last_event);
        if plan.infinite {
            let expires = if ctx.rng.chance(40.0) {
                None
            } else {
                Some(
                    (last_event + chrono::Duration::hours(1))
                        .max(plan.window_start + chrono::Duration::days(90)),
                )
            };
            plan.row
                .put("expiresAt", expires.map(Field::from).unwrap_or(Field::Null));
            plan.row.put(
                "state",
                if expires.is_some_and(|value| value <= end) {
                    "EXPIRED"
                } else {
                    "PENDING"
                },
            );
        } else {
            let lifetime = plan.window_start + chrono::Duration::hours(ctx.rng.int(1, 48));
            let mut expires_at = lifetime.max(last_event + chrono::Duration::minutes(15));
            let state = if confirmed >= use_count {
                "COMPLETED"
            } else if still_active == 0 && confirmed == 0 && cancelled && ctx.rng.chance(50.0) {
                "CANCELLED"
            } else if expires_at <= end && still_active == 0 {
                "EXPIRED"
            } else {
                "PENDING"
            };
            if still_active > 0 && expires_at <= end {
                expires_at = end + chrono::Duration::hours(24);
            }
            plan.row.put("expiresAt", expires_at);
            plan.row.put("state", state);
        }
        // The TypeScript generator pushes the no-attempt links twice (an id-unique violation
        // `skipDuplicates` would hide); the Rust port pushes every link exactly once and keeps the
        // post-seed audit's database/dataset equality strict.
        crate::push_row!(ctx.dataset.payment_links, plan.row.clone());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::SeedReferences;

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        let volumes = crate::synthetic_seed::config::scaled_volumes(PROFILES.compact, 6, 12);
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g04".to_string(),
                namespace: "synthv1".to_string(),
                volumes,
                now,
            },
            SeedReferences::default(),
        )
    }

    #[test]
    fn base36_matches_the_typescript_key_suffix() {
        assert_eq!(base36_upper(0, 7), "0000000");
        assert_eq!(base36_upper(35, 7), "000000Z");
        assert_eq!(base36_upper(36, 7), "0000010");
    }

    #[test]
    fn generator_returns_early_without_references() {
        let mut ctx = context();
        // No merchants/catalog -> nothing generated, no error.
        generate_links_and_attempts(&mut ctx).expect("generator");
        assert!(ctx.dataset.payment_links.is_empty());
        assert!(ctx.dataset.payment_attempts.is_empty());
    }

    #[test]
    fn gateway_state_uses_the_reference_variables() {
        let mut ctx = context();
        ctx.refs.gateway_state_keys.insert(
            "testgw".to_string(),
            vec![
                "order_id".to_string(),
                "MerchantReference".to_string(),
                "AmountTrxn".to_string(),
                "SecureHash".to_string(),
            ],
        );
        let state = gateway_state_for(&ctx, "testgw", "attempt", "PA-1", "FK-1", "12.34");
        assert_eq!(state.get("order_id").and_then(|v| v.as_str()), Some("FK-1"));
        assert_eq!(
            state.get("MerchantReference").and_then(|v| v.as_str()),
            Some("PA-1")
        );
        assert_eq!(
            state.get("AmountTrxn").and_then(|v| v.as_str()),
            Some("12.34")
        );
        assert_ne!(
            state.get("SecureHash").and_then(|v| v.as_str()),
            Some("FK-1")
        );
    }
}
