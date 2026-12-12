//! The gateway protocol dispatcher and the twenty emulated rails.
//!
//! TS: `api/rails/**`. One router serves every switch: the wire shape and the endpoint are selected
//! by the gateway code in the URL; the transaction/chaos/webhook machinery is shared.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Map, Value};

use crate::accounts::{
    capture_hold_conn, ensure_merchant_presets, refund_transaction_conn, release_hold_conn,
    reserve_account_funds_conn, Reserve,
};
use crate::chaos::{
    assign_fate, evaluate, get_scenario_cached, latency_for, resolve_rail, FailPhase, FailureMode,
    RailDescriptor, Scenario,
};
use crate::crypto::derive_otp;
use crate::db::{
    find_transaction_by_reference_conn, insert_step_event_new_conn, insert_transaction_conn,
    now_iso, update_transaction_conn, uuid_v7, NewStepEvent, Transaction,
};
use crate::error::{ApiError, ApiResult};
use crate::money::{lyd, mask_customer, micros, normalize_amount};
use crate::state::AppState;
use crate::statements::gateway_statement;
use crate::webhook::{DispatchInput, WebhookBehavior};

#[derive(Debug, Clone)]
pub struct RailRequest {
    pub gateway_code: String,
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
    pub raw_body: String,
}

impl RailRequest {
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

#[derive(Debug, Clone)]
pub struct RailResponse {
    pub status: u16,
    pub body: Value,
    pub raw: Option<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub close_connection: bool,
    /// TS `SOCKET_RESET_MID_STREAM`: the transport must be terminated instead of writing a reply.
    pub abort: bool,
}

impl RailResponse {
    #[must_use]
    pub fn json(status: u16, body: Value) -> Self {
        Self {
            status,
            body,
            raw: None,
            headers: Vec::new(),
            close_connection: false,
            abort: false,
        }
    }

    #[must_use]
    pub fn raw(status: u16, content_type: &str, body: String) -> Self {
        Self {
            status,
            body: Value::String(body.clone()),
            raw: Some((content_type.to_owned(), body)),
            headers: Vec::new(),
            close_connection: false,
            abort: false,
        }
    }

    /// TS `response.socket?.destroy()`: the 499 status is recorded, but no HTTP response is sent.
    #[must_use]
    pub fn abort() -> Self {
        Self {
            status: 499,
            body: json!({}),
            raw: None,
            headers: Vec::new(),
            close_connection: true,
            abort: true,
        }
    }

    #[must_use]
    fn body_text(&self) -> String {
        self.raw
            .as_ref()
            .map_or_else(|| self.body.to_string(), |(_, body)| body.clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handler {
    OtpInitiate,
    OtpConfirm,
    AsyncInitiate,
    RedirectInitiate,
    Inquiry,
    Refund,
    Cancel,
    AsyncConfirm,
    Token,
    LedgerExport,
    Statement,
}

#[derive(Debug, Clone, Copy)]
struct RailRoute {
    gateway_codes: &'static [&'static str],
    method: &'static str,
    path: &'static str,
    phase: FailPhase,
    handler: Handler,
}

const HYBRID_CODES: [&str; 3] = ["yussor", "sahara", "masrefy"];
const PUSH_CODES: [&str; 4] = ["hawelli", "gpay_libya", "numo_pay", "libyana"];
const STATEMENT_GATEWAYS: [&str; 22] = [
    "edfali",
    "sadad",
    "mobicash",
    "moamalat",
    "ly_pay",
    "cbl_lypay",
    "onepay",
    "tlync",
    "mypay",
    "dpay",
    "plutu",
    "yussor",
    "sahara",
    "masrefy",
    "hawelli",
    "gpay_libya",
    "numo_pay",
    "libyana",
    "mpgs",
    "evopay",
    "evo_pay",
    "neompay",
];

static STATEMENT_CODE_SETS: [&[&str]; 22] = [
    &["edfali"],
    &["sadad"],
    &["mobicash"],
    &["moamalat"],
    &["ly_pay"],
    &["cbl_lypay"],
    &["onepay"],
    &["tlync"],
    &["mypay"],
    &["dpay"],
    &["plutu"],
    &["yussor"],
    &["sahara"],
    &["masrefy"],
    &["hawelli"],
    &["gpay_libya"],
    &["numo_pay"],
    &["libyana"],
    &["mpgs"],
    &["evopay"],
    &["evo_pay"],
    &["neompay"],
];

fn route_table() -> &'static [RailRoute] {
    static ROUTES: std::sync::OnceLock<Vec<RailRoute>> = std::sync::OnceLock::new();
    ROUTES.get_or_init(build_route_table).as_slice()
}

fn build_route_table() -> Vec<RailRoute> {
    let mut routes = vec![
        // Edfali / Sadad / MobiCash OTP pull
        RailRoute {
            gateway_codes: &["edfali"],
            method: "POST",
            path: "/verify",
            phase: FailPhase::Initiate,
            handler: Handler::OtpInitiate,
        },
        RailRoute {
            gateway_codes: &["edfali"],
            method: "POST",
            path: "/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["edfali"],
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["sadad"],
            method: "POST",
            path: "/verify",
            phase: FailPhase::Initiate,
            handler: Handler::OtpInitiate,
        },
        RailRoute {
            gateway_codes: &["sadad"],
            method: "POST",
            path: "/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["sadad"],
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["mobicash"],
            method: "POST",
            path: "/open",
            phase: FailPhase::Initiate,
            handler: Handler::OtpInitiate,
        },
        RailRoute {
            gateway_codes: &["mobicash"],
            method: "POST",
            path: "/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["mobicash"],
            method: "POST",
            path: "/qr",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["mobicash"],
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        // Moamalat / MPGS
        RailRoute {
            gateway_codes: &["moamalat"],
            method: "POST",
            path: "/FilterTransactions",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["moamalat"],
            method: "POST",
            path: "/refund",
            phase: FailPhase::Refund,
            handler: Handler::Refund,
        },
        RailRoute {
            gateway_codes: &["moamalat"],
            method: "POST",
            path: "/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        },
        RailRoute {
            gateway_codes: &["mpgs"],
            method: "POST",
            path: "/session",
            phase: FailPhase::Initiate,
            handler: Handler::RedirectInitiate,
        },
        RailRoute {
            gateway_codes: &["mpgs"],
            method: "GET",
            path: "/order/:id",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["mpgs"],
            method: "POST",
            path: "/order/:id/refund",
            phase: FailPhase::Refund,
            handler: Handler::Refund,
        },
        RailRoute {
            gateway_codes: &["mpgs"],
            method: "POST",
            path: "/order/:id/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        },
        // CBL LYPay
        RailRoute {
            gateway_codes: &["ly_pay", "cbl_lypay"],
            method: "POST",
            path: "/api/v1/auth/token",
            phase: FailPhase::Initiate,
            handler: Handler::Token,
        },
        RailRoute {
            gateway_codes: &["ly_pay", "cbl_lypay"],
            method: "POST",
            path: "/api/v1/payments/funds-transfers",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["ly_pay", "cbl_lypay"],
            method: "POST",
            path: "/api/v1/payments/funds-transfers/:uuid/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        },
        RailRoute {
            gateway_codes: &["ly_pay", "cbl_lypay"],
            method: "GET",
            path: "/api/v1/payments/funds-transfers/enquiry",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        // OnePay
        RailRoute {
            gateway_codes: &["onepay"],
            method: "POST",
            path: "/qr",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["onepay"],
            method: "POST",
            path: "/paycode",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["onepay"],
            method: "POST",
            path: "/verify",
            phase: FailPhase::Initiate,
            handler: Handler::OtpInitiate,
        },
        RailRoute {
            gateway_codes: &["onepay"],
            method: "POST",
            path: "/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["onepay"],
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        // Redirect rails
        RailRoute {
            gateway_codes: &["tlync"],
            method: "POST",
            path: "/payment/create",
            phase: FailPhase::Initiate,
            handler: Handler::RedirectInitiate,
        },
        RailRoute {
            gateway_codes: &["tlync"],
            method: "POST",
            path: "/receipt/transaction",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["tlync"],
            method: "POST",
            path: "/refund",
            phase: FailPhase::Refund,
            handler: Handler::Refund,
        },
        RailRoute {
            gateway_codes: &["mypay"],
            method: "POST",
            path: "/auth/token",
            phase: FailPhase::Initiate,
            handler: Handler::Token,
        },
        RailRoute {
            gateway_codes: &["mypay"],
            method: "POST",
            path: "/payment/create",
            phase: FailPhase::Initiate,
            handler: Handler::RedirectInitiate,
        },
        RailRoute {
            gateway_codes: &["dpay"],
            method: "POST",
            path: "/sessions/open",
            phase: FailPhase::Initiate,
            handler: Handler::RedirectInitiate,
        },
        RailRoute {
            gateway_codes: &["dpay"],
            method: "POST",
            path: "/sessions/:id/verify",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["dpay"],
            method: "GET",
            path: "/sessions/:id",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["dpay"],
            method: "POST",
            path: "/refund",
            phase: FailPhase::Refund,
            handler: Handler::Refund,
        },
        RailRoute {
            gateway_codes: &["plutu"],
            method: "POST",
            path: "/edfali/verify",
            phase: FailPhase::Initiate,
            handler: Handler::OtpInitiate,
        },
        RailRoute {
            gateway_codes: &["plutu"],
            method: "POST",
            path: "/edfali/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["plutu"],
            method: "POST",
            path: "/sadad/verify",
            phase: FailPhase::Initiate,
            handler: Handler::OtpInitiate,
        },
        RailRoute {
            gateway_codes: &["plutu"],
            method: "POST",
            path: "/sadad/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["plutu"],
            method: "POST",
            path: "/tlync/create",
            phase: FailPhase::Initiate,
            handler: Handler::RedirectInitiate,
        },
        // NeomPay
        RailRoute {
            gateway_codes: &["neompay"],
            method: "POST",
            path: "/payments/requests",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["neompay"],
            method: "POST",
            path: "/payments/:id/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        },
        RailRoute {
            gateway_codes: &["neompay"],
            method: "GET",
            path: "/payments/by-reference/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["neompay"],
            method: "POST",
            path: "/payments/:id/refund",
            phase: FailPhase::Refund,
            handler: Handler::Refund,
        },
        RailRoute {
            gateway_codes: &["neompay"],
            method: "GET",
            path: "/ledger-export",
            phase: FailPhase::Verify,
            handler: Handler::LedgerExport,
        },
        // EvoPay
        RailRoute {
            gateway_codes: &["evopay", "evo_pay"],
            method: "POST",
            path: "/Payment",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["evopay", "evo_pay"],
            method: "GET",
            path: "/Payment/:id",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
    ];
    for code in HYBRID_CODES {
        let codes: &'static [&'static str] = match code {
            "yussor" => &["yussor"],
            "sahara" => &["sahara"],
            _ => &["masrefy"],
        };
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "POST",
            path: "/initiate",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        });
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "POST",
            path: "/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        });
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        });
    }
    for code in PUSH_CODES {
        let codes: &'static [&'static str] = match code {
            "hawelli" => &["hawelli"],
            "gpay_libya" => &["gpay_libya"],
            "numo_pay" => &["numo_pay"],
            _ => &["libyana"],
        };
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "POST",
            path: "/request",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        });
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "POST",
            path: "/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        });
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "POST",
            path: "/cancel",
            phase: FailPhase::Initiate,
            handler: Handler::Cancel,
        });
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        });
    }
    for (code, codes) in STATEMENT_GATEWAYS.iter().zip(STATEMENT_CODE_SETS.iter()) {
        let _ = code;
        routes.push(RailRoute {
            gateway_codes: codes,
            method: "GET",
            path: "/statement",
            phase: FailPhase::Verify,
            handler: Handler::Statement,
        });
    }
    routes
}

/// Matches a route pattern (`/status/:ref`) against the request path, returning the path params.
fn match_path(pattern: &str, actual: &str) -> Option<BTreeMap<String, String>> {
    let pattern_parts: Vec<&str> = pattern.split('/').filter(|part| !part.is_empty()).collect();
    let actual_parts: Vec<&str> = actual.split('/').filter(|part| !part.is_empty()).collect();
    if pattern_parts.len() != actual_parts.len() {
        return None;
    }
    let mut params = BTreeMap::new();
    for (expected, received) in pattern_parts.iter().zip(actual_parts.iter()) {
        if let Some(name) = expected.strip_prefix(':') {
            params.insert(name.to_owned(), percent_decode(received));
        } else if expected != received {
            return None;
        }
    }
    Some(params)
}

#[must_use]
pub fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                output.push(byte);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

/// A `GET /rails/<gateway>` (or the equivalent empty path) is the reachability probe;
/// it must answer 200 before a payment endpoint is selected.
fn is_gateway_health_request(method: &str, path: &str) -> bool {
    method.eq_ignore_ascii_case("GET") && matches!(path, "" | "/")
}

fn match_route<'a>(
    routes: &'a [RailRoute],
    actual_codes: &[&str],
    method: &str,
    path: &str,
) -> Option<(&'a RailRoute, BTreeMap<String, String>)> {
    routes.iter().find_map(|route| {
        if route.method != method {
            return None;
        }
        if !route
            .gateway_codes
            .iter()
            .any(|code| actual_codes.contains(code))
        {
            return None;
        }
        match_path(route.path, path).map(|params| (route, params))
    })
}

const REFERENCE_KEYS: &[&str] = &[
    "our_reference",
    "reference",
    "merchant_reference",
    "MerchantReference",
    "merchantReference",
    "custom_ref",
    "order_id",
    "orderId",
    "merchant_order_id",
    "merchantTransInfo",
    "external_reference",
    "externalReference",
    "request_id",
    "requestId",
    "idempotency_key",
    "client_reference",
    "transaction_id",
    "transactionId",
    "uuid",
    "ref",
    "store_order_id",
    "invoice_no",
    "merchantRef",
];

const AMOUNT_KEYS: &[&str] = &[
    "amount",
    "Amount",
    "AmountTrxn",
    "total_amount",
    "totalAmount",
    "trans_amount",
    "transAmount",
    "funds_transfer_amount",
    "value",
    "payment_amount",
    "requested_amount",
    "amount_lyd",
    "price",
];

const CUSTOMER_KEYS: &[&str] = &[
    "customer_mobile",
    "phone",
    "mobile",
    "msisdn",
    "card_number",
    "cardNumber",
    "wallet_id",
    "walletId",
    "pan",
    "customer_phone",
    "payer_phone",
    "account",
    "customer_id",
    "mobile_number",
];

const OTP_KEYS: &[&str] = &[
    "otp",
    "OTP",
    "otp_code",
    "otpCode",
    "code",
    "pin",
    "verification_code",
    "confirm_code",
];

fn first_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn deep_find(value: &Value, keys: &[&str], depth: usize) -> Option<String> {
    if depth > 6 || value.is_null() {
        return None;
    }
    if let Value::Object(object) = value {
        for key in keys {
            if let Some(found) = object.get(*key).and_then(first_string) {
                return Some(found);
            }
        }
        for entry in object.values() {
            if let Some(found) = deep_find(entry, keys, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

#[must_use]
pub fn extract_reference(body: &Value, request: &RailRequest) -> String {
    deep_find(body, REFERENCE_KEYS, 0)
        .or_else(|| request.header("idempotency-key").map(str::to_owned))
        .or_else(|| request.header("x-request-id").map(str::to_owned))
        .unwrap_or_else(|| {
            format!(
                "FK-{}-{}",
                AppState::now_ms(),
                (uuid_v7().as_bytes()[0] as u32) % 100_000
            )
        })
}

#[must_use]
pub fn extract_amount(body: &Value) -> String {
    if let Some(nested) = body.get("transAmount") {
        if let Some(found) = deep_find(nested, AMOUNT_KEYS, 0) {
            return found;
        }
    }
    deep_find(body, AMOUNT_KEYS, 0).unwrap_or_else(|| "0.00".to_owned())
}

#[must_use]
pub fn extract_customer(body: &Value) -> Option<String> {
    deep_find(body, CUSTOMER_KEYS, 0)
}

#[must_use]
pub fn extract_otp(body: &Value) -> Option<String> {
    deep_find(body, OTP_KEYS, 0)
}

fn reference_from_path(path: &str) -> Option<String> {
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let markers = [
        "by-reference",
        "status",
        "order",
        "sessions",
        "payments",
        "Payment",
        "funds-transfers",
    ];
    for marker in markers {
        if let Some(index) = segments.iter().position(|segment| *segment == marker) {
            let candidate = segments.get(index + 1)?;
            if [
                "open",
                "enquiry",
                "create",
                "requests",
                "by-reference",
                "funds-transfers",
                "status",
                "order",
                "sessions",
            ]
            .contains(candidate)
            {
                continue;
            }
            return Some((*candidate).to_owned());
        }
    }
    None
}

struct RailContext<'a> {
    state: &'a AppState,
    request: &'a RailRequest,
    descriptor: &'static RailDescriptor,
    scenario: std::sync::Arc<Scenario>,
    transaction: Transaction,
    phase: FailPhase,
    body: Value,
    reference: String,
    mode: String,
    fault: Option<crate::chaos::ChaosDecision>,
    started_at: Instant,
}

impl RailContext<'_> {
    fn success_base(&self) -> Map<String, Value> {
        let mut base = Map::new();
        base.insert("reference".to_owned(), json!(self.reference));
        base.insert(
            "our_reference".to_owned(),
            json!(self.transaction.our_reference),
        );
        base.insert(
            "provider_reference".to_owned(),
            json!(self.transaction.provider_reference),
        );
        base.insert(
            "transaction_id".to_owned(),
            json!(self.transaction.provider_reference),
        );
        base.insert(
            "network_reference".to_owned(),
            json!(self.transaction.network_reference),
        );
        base.insert(
            "amount".to_owned(),
            json!(self.transaction.normalized_amount_lyd),
        );
        base.insert("currency".to_owned(), json!(self.transaction.currency));
        base.insert(
            "process_id".to_owned(),
            json!(self.transaction.provider_reference),
        );
        base.insert("env".to_owned(), json!(self.transaction.env));
        base.insert("environment".to_owned(), json!(self.transaction.env));
        base
    }

    fn prepare_success_webhook(
        &self,
        event: &str,
    ) -> ApiResult<Vec<crate::webhook::PreparedDelivery>> {
        let mut payload = self.success_base();
        payload.insert("event".to_owned(), json!(event));
        payload.insert("status".to_owned(), json!("PAID"));
        payload.insert(
            "amount".to_owned(),
            json!(self.transaction.normalized_amount_lyd),
        );
        let transaction = Transaction {
            status: "PAID".to_owned(),
            ..self.transaction.clone()
        };
        self.state.webhooks.prepare_dispatch(&DispatchInput {
            transaction: &transaction,
            event,
            payload: Value::Object(payload),
            url: None,
            behavior: WebhookBehavior {
                delay_seconds: self.scenario.webhook_behavior.delay_seconds,
                duplicate_count: self.scenario.webhook_behavior.duplicate_count,
                out_of_order_pending_after_paid: self
                    .scenario
                    .webhook_behavior
                    .out_of_order_pending_after_paid,
                corrupt_signature_chance_percent: self
                    .scenario
                    .webhook_behavior
                    .corrupt_signature_chance_percent,
            },
            headers: BTreeMap::new(),
        })
    }
}

struct RailAction {
    response: RailResponse,
    patch: Vec<(&'static str, Value)>,
    webhook_event: Option<&'static str>,
}

fn awaiting_body_values(context: &mut RailContext<'_>, extra: Map<String, Value>) -> RailResponse {
    context.transaction.status = "AWAITING_ACTION".to_owned();
    let mut body = Map::new();
    body.insert("reference".to_owned(), json!(context.reference));
    body.insert(
        "our_reference".to_owned(),
        json!(context.transaction.our_reference),
    );
    body.insert(
        "provider_reference".to_owned(),
        json!(context.transaction.provider_reference),
    );
    body.insert(
        "process_id".to_owned(),
        json!(context.transaction.provider_reference),
    );
    body.insert(
        "transaction_id".to_owned(),
        json!(context.transaction.provider_reference),
    );
    body.insert("status".to_owned(), json!("AWAITING_CUSTOMER"));
    body.insert(
        "amount".to_owned(),
        json!(context.transaction.normalized_amount_lyd),
    );
    body.insert("currency".to_owned(), json!(context.transaction.currency));
    body.insert("env".to_owned(), json!(context.transaction.env));
    body.insert("environment".to_owned(), json!(context.transaction.env));
    body.insert("otp".to_owned(), json!(context.transaction.expected_otp));
    body.insert(
        "expected_otp".to_owned(),
        json!(context.transaction.expected_otp),
    );
    body.insert("expires_in_seconds".to_owned(), json!(300));
    for (key, value) in extra {
        body.insert(key, value);
    }
    RailResponse::json(200, Value::Object(body))
}

fn success_response_action(
    context: &mut RailContext<'_>,
    status: &str,
    extra: Map<String, Value>,
    webhook_event: Option<&'static str>,
) -> RailAction {
    let settled = (status == "PAID").then(|| context.transaction.normalized_amount_lyd.clone());
    context.transaction.status = status.to_owned();
    context.transaction.settled_amount_lyd = settled.clone();
    let mut body = context.success_base();
    body.insert("status".to_owned(), json!(status));
    body.insert("success".to_owned(), json!(true));
    body.insert("ActionCode".to_owned(), json!("00"));
    for (key, value) in extra {
        body.insert(key, value);
    }
    RailAction {
        response: RailResponse::json(200, Value::Object(body)),
        patch: vec![
            ("status", json!(status)),
            ("settled_amount_lyd", json!(settled)),
        ],
        webhook_event,
    }
}

fn failure_body(context: &RailContext<'_>, code: &str, message: &str) -> Value {
    let mut body = context.success_base();
    body.insert("status".to_owned(), json!("FAILED"));
    body.insert("success".to_owned(), json!(false));
    body.insert("error".to_owned(), json!(code));
    body.insert("error_code".to_owned(), json!(code));
    body.insert("message".to_owned(), json!(message));
    body.insert(
        "ActionCode".to_owned(),
        json!(if code == "INSUFFICIENT_FUNDS" {
            "05"
        } else {
            "61"
        }),
    );
    Value::Object(body)
}

fn account_decline(context: &RailContext<'_>, code: &str, message: &str) -> RailResponse {
    let mut body = Map::new();
    body.insert("reference".to_owned(), json!(context.reference));
    body.insert(
        "our_reference".to_owned(),
        json!(context.transaction.our_reference),
    );
    body.insert(
        "provider_reference".to_owned(),
        json!(context.transaction.provider_reference),
    );
    body.insert(
        "transaction_id".to_owned(),
        json!(context.transaction.provider_reference),
    );
    body.insert(
        "amount".to_owned(),
        json!(context.transaction.normalized_amount_lyd),
    );
    body.insert("currency".to_owned(), json!(context.transaction.currency));
    body.insert("status".to_owned(), json!("FAILED"));
    body.insert("success".to_owned(), json!(false));
    body.insert("error".to_owned(), json!(code));
    body.insert("error_code".to_owned(), json!(code));
    body.insert("message".to_owned(), json!(message));
    let action_code = match code {
        "ACCOUNT_FROZEN" => "62",
        "ACCOUNT_EXPIRED" => "54",
        "ACCOUNT_BLOCKED" => "62",
        "INSUFFICIENT_FUNDS" => "51",
        "LIMIT_EXCEEDED" => "61",
        _ => "05",
    };
    body.insert("ActionCode".to_owned(), json!(action_code));
    RailResponse::json(200, Value::Object(body))
}

async fn record_rail_event_async(context: &RailContext<'_>, response: &RailResponse) {
    let duration_ms = context.started_at.elapsed().as_millis() as i64;
    if should_skip_step_events(context.state) {
        broadcast_rail_event(context, response, None, duration_ms);
        return;
    }
    let db = context.state.db.clone();
    let tx_id = context.transaction.id.clone();
    let gateway_code = context.descriptor.gateway_code;
    let phase = context.phase.as_str();
    let method = context.request.method.clone();
    let path = context.request.path.clone();
    // S-SEC-10: never persist bearer tokens, cookies or API keys from the inbound request.
    let headers = crate::redact::redact_headers(&context.request.headers);
    let headers_json = serde_json::to_string(&headers).unwrap_or_else(|_| "{}".to_owned());
    let request_body_raw: String = context.request.raw_body.chars().take(200_000).collect();
    let response_status = Some(i64::from(response.status));
    let response_body_raw: String = response.body_text().chars().take(200_000).collect();
    let injected_fault = context
        .fault
        .as_ref()
        .map(|fault| fault.failure_mode.as_str());
    let event_id = db
        .with_async(move |connection| {
            insert_step_event_new_conn(
                connection,
                &NewStepEvent {
                    transaction_id: Some(&tx_id),
                    gateway_code,
                    phase,
                    method: &method,
                    path: &path,
                    request_headers_json: &headers_json,
                    request_body_raw: &request_body_raw,
                    response_status,
                    response_body_raw: Some(&response_body_raw),
                    injected_fault,
                    duration_ms,
                },
            )
        })
        .await
        .ok();
    broadcast_rail_event(context, response, event_id, duration_ms);
}

fn skip_step_events() -> bool {
    static SKIP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SKIP.get_or_init(|| {
        std::env::var("FAKE_RAILS_SKIP_STEP_EVENTS")
            .ok()
            .is_some_and(|value| {
                let trimmed = value.trim();
                trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
            })
    })
}

fn should_skip_step_events(state: &AppState) -> bool {
    state.tx_store.is_some() || skip_step_events()
}

struct PrecomputedRequestAudit {
    headers_json: String,
    request_body_raw: String,
}

fn precompute_request_audit(request: &RailRequest, skip: bool) -> PrecomputedRequestAudit {
    if skip || skip_step_events() {
        return PrecomputedRequestAudit {
            headers_json: String::new(),
            request_body_raw: String::new(),
        };
    }
    // S-SEC-10: never persist bearer tokens, cookies or API keys from the inbound request.
    let headers = crate::redact::redact_headers(&request.headers);
    let headers_json = serde_json::to_string(&headers).unwrap_or_else(|_| "{}".to_owned());
    let request_body_raw: String = request.raw_body.chars().take(200_000).collect();
    PrecomputedRequestAudit {
        headers_json,
        request_body_raw,
    }
}

fn insert_step_event_for_context(
    connection: &rusqlite::Connection,
    context: &RailContext<'_>,
    audit: &PrecomputedRequestAudit,
    response: &RailResponse,
    duration_ms: i64,
) -> Option<String> {
    if skip_step_events() {
        return None;
    }
    let response_body_raw: String = response.body_text().chars().take(200_000).collect();
    insert_step_event_new_conn(
        connection,
        &NewStepEvent {
            transaction_id: Some(&context.transaction.id),
            gateway_code: context.descriptor.gateway_code,
            phase: context.phase.as_str(),
            method: &context.request.method,
            path: &context.request.path,
            request_headers_json: &audit.headers_json,
            request_body_raw: &audit.request_body_raw,
            response_status: Some(i64::from(response.status)),
            response_body_raw: Some(&response_body_raw),
            injected_fault: context
                .fault
                .as_ref()
                .map(|fault| fault.failure_mode.as_str()),
            duration_ms,
        },
    )
    .ok()
}

fn broadcast_rail_event(
    context: &RailContext<'_>,
    response: &RailResponse,
    event_id: Option<String>,
    duration_ms: i64,
) {
    context.state.hub.broadcast(
        "rail.request",
        json!({
            "eventId": event_id,
            "gatewayCode": context.descriptor.gateway_code,
            "railCode": context.descriptor.rail_code,
            "phase": context.phase.as_str(),
            "method": context.request.method,
            "path": context.request.path,
            "status": response.status,
            "transactionId": context.transaction.id,
            "ourReference": context.transaction.our_reference,
            "providerReference": context.transaction.provider_reference,
            "amount": context.transaction.normalized_amount_lyd,
            "expectedOtp": context.transaction.expected_otp,
            "fault": context.fault.as_ref().map(|fault| fault.failure_mode.as_str()),
            "durationMs": duration_ms,
        }),
    );
}

fn commit_action_conn(
    connection: &rusqlite::Connection,
    context: &RailContext<'_>,
    audit: &PrecomputedRequestAudit,
    action: RailAction,
    today: &str,
    duration_ms: i64,
) -> ApiResult<(
    RailResponse,
    Option<String>,
    Vec<crate::webhook::PreparedDelivery>,
)> {
    let RailAction {
        response,
        patch,
        webhook_event,
    } = action;
    let prepared_deliveries = match webhook_event {
        Some(event) => context.prepare_success_webhook(event)?,
        None => Vec::new(),
    };
    let outcome_status = response
        .body
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    if !patch.is_empty() {
        update_transaction_conn(connection, &context.transaction.id, &patch)?;
    }
    apply_account_outcome_conn(connection, today, &context.transaction.id, &outcome_status);
    if !prepared_deliveries.is_empty() {
        crate::webhook::WebhookService::insert_deliveries_conn(connection, &prepared_deliveries)?;
    }
    let event_id =
        insert_step_event_for_context(connection, context, audit, &response, duration_ms);
    Ok((response, event_id, prepared_deliveries))
}

async fn commit_rail_outcome(
    context: &RailContext<'_>,
    action: RailAction,
) -> ApiResult<RailResponse> {
    let RailAction {
        response,
        patch,
        webhook_event,
    } = action;
    let prepared_deliveries = match webhook_event {
        Some(event) => context.prepare_success_webhook(event)?,
        None => Vec::new(),
    };
    let duration_ms = context.started_at.elapsed().as_millis() as i64;
    let outcome_status = response
        .body
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    let today = context.state.db.business_date();

    if let Some(store) = &context.state.tx_store {
        if !patch.is_empty() {
            store.apply_patch(
                &context.transaction.gateway_code,
                &context.transaction.our_reference,
                &patch,
            )?;
        }
        store.apply_account_outcome(&today, &context.transaction.id, &outcome_status);
        if !prepared_deliveries.is_empty() {
            context
                .state
                .webhooks
                .finalize_dispatch_in_memory(prepared_deliveries);
        }
        broadcast_rail_event(context, &response, None, duration_ms);
        return Ok(response);
    }

    let skip_events = should_skip_step_events(context.state);
    let (headers_json, request_body_raw, response_body_raw) = if skip_events {
        (String::new(), String::new(), String::new())
    } else {
        let headers = crate::redact::redact_headers(&context.request.headers);
        let headers_json = serde_json::to_string(&headers).unwrap_or_else(|_| "{}".to_owned());
        let request_body_raw: String = context.request.raw_body.chars().take(200_000).collect();
        let response_body_raw: String = response.body_text().chars().take(200_000).collect();
        (headers_json, request_body_raw, response_body_raw)
    };
    let tx_id = context.transaction.id.clone();
    let gateway_code = context.descriptor.gateway_code;
    let phase = context.phase.as_str();
    let method = context.request.method.clone();
    let path = context.request.path.clone();
    let response_status = Some(i64::from(response.status));
    let injected_fault = context
        .fault
        .as_ref()
        .map(|fault| fault.failure_mode.as_str());
    let patch_owned: Vec<(&'static str, Value)> = patch;

    let (event_id, deliveries) = context
        .state
        .db
        .transaction_async(move |connection| {
            if !patch_owned.is_empty() {
                update_transaction_conn(connection, &tx_id, &patch_owned)?;
            }
            apply_account_outcome_conn(connection, &today, &tx_id, &outcome_status);
            if !prepared_deliveries.is_empty() {
                crate::webhook::WebhookService::insert_deliveries_conn(
                    connection,
                    &prepared_deliveries,
                )?;
            }
            let event_id = if skip_events {
                None
            } else {
                insert_step_event_new_conn(
                    connection,
                    &NewStepEvent {
                        transaction_id: Some(&tx_id),
                        gateway_code,
                        phase,
                        method: &method,
                        path: &path,
                        request_headers_json: &headers_json,
                        request_body_raw: &request_body_raw,
                        response_status,
                        response_body_raw: Some(&response_body_raw),
                        injected_fault,
                        duration_ms,
                    },
                )
                .ok()
            };
            Ok((event_id, prepared_deliveries))
        })
        .await?;

    if !deliveries.is_empty() {
        context.state.webhooks.finalize_dispatch(&deliveries);
    }
    broadcast_rail_event(context, &response, event_id, duration_ms);
    Ok(response)
}

fn build_new_transaction(
    config: &crate::config::Config,
    request: &RailRequest,
    descriptor: &'static RailDescriptor,
    reference: &str,
    scenario: &Scenario,
) -> ApiResult<Transaction> {
    let wire = extract_amount(&request.body);
    let (requested_wire, normalized_lyd, _scale) = normalize_amount(descriptor.gateway_code, &wire);
    let customer = extract_customer(&request.body);
    let seed = format!("{}:{}", descriptor.rail_code, reference);
    let fate = assign_fate(scenario, &seed);
    let otp = derive_otp(
        &config.seeder_token,
        descriptor.rail_code,
        reference,
        descriptor.otp_length,
    );
    let requested_webhook = deep_find(
        &request.body,
        &["webhook_url", "webhookUrl", "notification_url"],
        0,
    );
    if let Some(url) = &requested_webhook {
        if !crate::webhook::webhook_target_allowed(
            url,
            &crate::webhook::allowed_webhook_hosts(config),
        ) {
            return Err(ApiError::new(
                400,
                "WEBHOOK_URL_NOT_ALLOWED",
                "The webhook URL host is not on the allowed list",
            ));
        }
    }
    let environment = request
        .header("x-pg-environment")
        .map(str::to_owned)
        .or_else(|| deep_find(&request.body, &["env", "environment"], 0))
        .unwrap_or_else(|| "SANDBOX".to_owned())
        .to_ascii_uppercase();
    let env = if environment.contains("LIVE") {
        "LIVE"
    } else {
        "SANDBOX"
    };
    let currency = deep_find(&request.body, &["currency", "Currency"], 0)
        .unwrap_or_else(|| "LYD".to_owned())
        .to_ascii_uppercase()
        .chars()
        .take(3)
        .collect::<String>();
    let stamp = AppState::now_ms();
    let suffix = uuid_v7();
    let provider_reference = format!(
        "FK-{}-{stamp}-{:04}",
        descriptor
            .rail_code
            .to_ascii_uppercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>(),
        (suffix.as_bytes()[0] as u32) % 10_000
    );
    let network_reference =
        if ["moamalat", "ly_pay", "onepay", "mpgs"].contains(&descriptor.rail_code) {
            Some(format!(
                "NET-{}",
                suffix
                    .replace('-', "")
                    .chars()
                    .take(10)
                    .collect::<String>()
                    .to_ascii_uppercase()
            ))
        } else {
            None
        };
    let transaction = Transaction {
        id: uuid_v7(),
        gateway_code: descriptor.gateway_code.to_owned(),
        rail_code: descriptor.rail_code.to_owned(),
        env: env.to_owned(),
        our_reference: reference.to_owned(),
        provider_reference,
        network_reference,
        idempotency_key: request.header("idempotency-key").map(str::to_owned),
        requested_amount_wire: requested_wire,
        normalized_amount_lyd: normalized_lyd,
        settled_amount_lyd: None,
        gateway_fee_lyd: "0.0000".to_owned(),
        currency,
        collection_mode: descriptor
            .collection_modes
            .first()
            .copied()
            .unwrap_or("OTP_PULL")
            .to_owned(),
        customer_identifier_masked: mask_customer(descriptor.gateway_code, customer.as_deref()),
        expected_otp: Some(otp),
        merchant_id: request
            .header("x-pg-merchant-id")
            .or_else(|| request.header("x-merchant-id"))
            .map(str::to_owned),
        qr_payload: None,
        deep_link_url: None,
        redirect_url: None,
        account_id: None,
        held_amount_lyd: None,
        status: "INITIATED".to_owned(),
        assigned_fail_phase: fate
            .assigned_fail_phase
            .map(|phase| phase.as_str().to_owned()),
        assigned_failure_mode: fate
            .assigned_failure_mode
            .map(|mode| mode.as_str().to_owned()),
        inquiry_override_status: None,
        return_url: deep_find(
            &request.body,
            &["return_url", "returnUrl", "redirect_url", "callback_url"],
            0,
        ),
        cancel_url: deep_find(&request.body, &["cancel_url", "cancelUrl"], 0),
        webhook_url: requested_webhook,
        is_seeded_historical: 0,
        created_at: now_iso(),
        updated_at: now_iso(),
    };
    Ok(transaction)
}

fn apply_account_outcome_conn(
    connection: &rusqlite::Connection,
    today: &str,
    transaction_id: &str,
    status: &str,
) {
    match status {
        "PAID" | "SUCCEEDED" => {
            let _ = capture_hold_conn(connection, today, transaction_id, None);
        }
        "REFUNDED" => {
            let _ = refund_transaction_conn(
                connection,
                transaction_id,
                None,
                "Refund returned to the test customer account",
            );
        }
        "FAILED" | "CANCELLED" => {
            let _ = release_hold_conn(
                connection,
                transaction_id,
                &format!("Rail answered {status}"),
            );
        }
        _ => {}
    }
}

enum CoalescedStep {
    Done {
        transaction: Transaction,
        fault: Option<crate::chaos::ChaosDecision>,
        response: RailResponse,
        event_id: Option<String>,
        deliveries: Vec<crate::webhook::PreparedDelivery>,
        duration_ms: i64,
    },
    ContinueAsync {
        transaction: Transaction,
        fault: Option<crate::chaos::ChaosDecision>,
        delay: u64,
    },
}

#[allow(clippy::too_many_arguments)]
fn build_rail_context<'a>(
    state: &'a AppState,
    request: &'a RailRequest,
    descriptor: &'static RailDescriptor,
    scenario: std::sync::Arc<Scenario>,
    transaction: Transaction,
    phase: FailPhase,
    fault: Option<crate::chaos::ChaosDecision>,
    started_at: Instant,
) -> RailContext<'a> {
    let mut context = RailContext {
        state,
        request,
        descriptor,
        scenario,
        transaction,
        phase,
        body: request.body.clone(),
        reference: String::new(),
        mode: String::new(),
        fault,
        started_at,
    };
    context
        .reference
        .clone_from(&context.transaction.our_reference);
    context
        .mode
        .clone_from(&context.transaction.collection_mode);
    context
}

fn run_pure_handler(handler: Handler, context: &mut RailContext<'_>) -> Option<RailAction> {
    match handler {
        Handler::OtpInitiate => Some(RailAction {
            response: awaiting_body_values(context, Map::new()),
            patch: vec![("status", json!("AWAITING_ACTION"))],
            webhook_event: None,
        }),
        Handler::OtpConfirm => Some(otp_confirm(context)),
        Handler::AsyncInitiate => Some(async_initiate(context)),
        Handler::RedirectInitiate => Some(redirect_initiate(context)),
        Handler::Inquiry => Some(RailAction {
            response: inquiry(context),
            patch: Vec::new(),
            webhook_event: None,
        }),
        Handler::Refund => Some(refund(context)),
        Handler::Cancel => Some(cancel(context)),
        Handler::AsyncConfirm => Some(async_confirm(context)),
        Handler::Token => Some(RailAction {
            response: token_endpoint(context),
            patch: Vec::new(),
            webhook_event: None,
        }),
        Handler::LedgerExport | Handler::Statement => None,
    }
}

async fn handle_request(state: &AppState, request: &RailRequest) -> ApiResult<RailResponse> {
    let descriptor = resolve_rail(&request.gateway_code).ok_or_else(|| {
        ApiError::new(
            404,
            "UNKNOWN_GATEWAY",
            format!("No emulated gateway '{}'", request.gateway_code),
        )
    })?;
    // The gateway environment base URL (`<origin>/rails/<gateway>`) is what the
    // credential/route-health probe GETs. It is not a payment endpoint, but a 200 here
    // proves the emulated gateway is reachable; without it every route probe records a
    // 404 and the route breaker can never recover on a Fake Rails test server.
    if is_gateway_health_request(&request.method, &request.path) {
        return Ok(RailResponse::json(
            200,
            json!({
                "status": "ok",
                "gateway": descriptor.gateway_code,
                "railCode": descriptor.rail_code,
                "collectionModes": descriptor.collection_modes,
            }),
        ));
    }
    let table = route_table();
    // Gateway aliases (cbl_lypay -> ly_pay, evo_pay -> evopay) share the same code list.
    let codes: Vec<&str> = match descriptor.rail_code {
        "ly_pay" => vec!["ly_pay", "cbl_lypay"],
        "evopay" => vec!["evopay", "evo_pay"],
        _ => vec![descriptor.gateway_code],
    };
    let route = match_route(table, &codes, &request.method, &request.path).or_else(|| {
        match_route(
            table,
            &codes,
            &request.method,
            request.path.trim_end_matches('/'),
        )
    });
    let Some((route, params)) = route else {
        return Err(ApiError::new(
            404,
            "UNKNOWN_RAIL_ENDPOINT",
            format!(
                "No emulated endpoint {} {} for gateway '{}'",
                request.method, request.path, descriptor.gateway_code
            ),
        ));
    };
    let started_at = Instant::now();
    let scenario = if let Some(cached) = state.db.cached_scenario(descriptor.rail_code) {
        cached
    } else {
        let db = state.db.clone();
        let rail_code = descriptor.rail_code;
        tokio::task::spawn_blocking(move || get_scenario_cached(&db, rail_code))
            .await
            .map_err(|error| {
                ApiError::new(
                    500,
                    "DB_TASK_JOIN_FAILED",
                    format!("scenario lookup failed: {error}"),
                )
            })??
    };
    let path_reference = params
        .get("ref")
        .or_else(|| params.get("id"))
        .or_else(|| params.get("uuid"))
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .or_else(|| reference_from_path(&request.path));
    let reference = path_reference.unwrap_or_else(|| extract_reference(&request.body, request));
    let is_initiate = route.phase == FailPhase::Initiate;
    if is_initiate && state.tx_store.is_none() {
        if let Some(merchant_id) = request
            .header("x-pg-merchant-id")
            .or_else(|| request.header("x-merchant-id"))
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if !state.db.is_merchant_seeded(merchant_id) {
                let db = state.db.clone();
                let merchant_id = merchant_id.to_owned();
                tokio::task::spawn_blocking(move || ensure_merchant_presets(&db, &merchant_id))
                    .await
                    .map_err(|error| {
                        ApiError::new(
                            500,
                            "DB_TASK_JOIN_FAILED",
                            format!("merchant preset seed failed: {error}"),
                        )
                    })??;
            }
        }
    }

    let today = state.db.business_date();
    let route_phase = route.phase;
    let route_handler = route.handler;
    let skip_events = should_skip_step_events(state);
    let audit = precompute_request_audit(request, skip_events);

    // For non-initiate requests (OtpConfirm, AsyncConfirm, Inquiry, etc.), look up the
    // transaction on `tx_store` (when enabled) or `read_pool` first so fault evaluation,
    // handler logic, webhook HMAC signing/JSON serialization, and header redaction all run
    // outside the writer lock.
    let existing_tx = if !is_initiate {
        if let Some(store) = &state.tx_store {
            if let Some(tx) = store.get_by_reference(descriptor.gateway_code, &reference) {
                Some(tx)
            } else {
                let gateway_code = descriptor.gateway_code;
                let ref_lookup = reference.clone();
                state
                    .db
                    .read_async(move |connection| {
                        find_transaction_by_reference_conn(connection, gateway_code, &ref_lookup)
                    })
                    .await?
            }
        } else {
            let gateway_code = descriptor.gateway_code;
            let ref_lookup = reference.clone();
            state
                .db
                .read_async(move |connection| {
                    find_transaction_by_reference_conn(connection, gateway_code, &ref_lookup)
                })
                .await?
        }
    } else {
        None
    };

    let step = if let Some(tx) = existing_tx {
        let pinned = (
            tx.assigned_fail_phase.as_deref().and_then(FailPhase::parse),
            tx.assigned_failure_mode
                .as_deref()
                .and_then(FailureMode::parse),
        );
        let fault = evaluate(
            &request.body,
            &request.raw_body,
            &scenario,
            route_phase,
            Some(pinned),
        );
        let mut context = build_rail_context(
            state,
            request,
            descriptor,
            scenario.clone(),
            tx,
            route_phase,
            fault,
            started_at,
        );
        let delay = latency_for(
            &scenario,
            &format!("{}:{}", context.transaction.id, route_phase.as_str()),
        );
        let needs_timeout_hang = context
            .fault
            .as_ref()
            .is_some_and(|f| f.failure_mode == FailureMode::TimeoutHangAboveStepTtl);
        if delay > 0 || needs_timeout_hang {
            CoalescedStep::ContinueAsync {
                transaction: context.transaction,
                fault: context.fault,
                delay,
            }
        } else {
            let duration_ms = started_at.elapsed().as_millis() as i64;
            if let Some(decision) = apply_sync_hard_fault(&context) {
                let event_id = if decision.abort || skip_events {
                    None
                } else {
                    let db = state.db.clone();
                    let tx_id = context.transaction.id.clone();
                    let gateway_code = descriptor.gateway_code;
                    let phase = route_phase.as_str();
                    let method = request.method.clone();
                    let path = request.path.clone();
                    let headers_json = audit.headers_json;
                    let request_body_raw = audit.request_body_raw;
                    let response_status = Some(i64::from(decision.status));
                    let response_body_raw: String =
                        decision.body_text().chars().take(200_000).collect();
                    let injected_fault = context
                        .fault
                        .as_ref()
                        .map(|fault| fault.failure_mode.as_str());
                    db.with_async(move |connection| {
                        Ok(insert_step_event_new_conn(
                            connection,
                            &NewStepEvent {
                                transaction_id: Some(&tx_id),
                                gateway_code,
                                phase,
                                method: &method,
                                path: &path,
                                request_headers_json: &headers_json,
                                request_body_raw: &request_body_raw,
                                response_status,
                                response_body_raw: Some(&response_body_raw),
                                injected_fault,
                                duration_ms,
                            },
                        )
                        .ok())
                    })
                    .await?
                };
                CoalescedStep::Done {
                    transaction: context.transaction,
                    fault: context.fault,
                    response: decision,
                    event_id,
                    deliveries: Vec::new(),
                    duration_ms,
                }
            } else {
                let maybe_action = context
                    .fault
                    .clone()
                    .and_then(|decision| finalize_fault(&mut context, &decision))
                    .or_else(|| run_pure_handler(route_handler, &mut context));
                if let Some(action) = maybe_action {
                    let RailAction {
                        response,
                        patch,
                        webhook_event,
                    } = action;
                    let prepared_deliveries = match webhook_event {
                        Some(event) => context.prepare_success_webhook(event)?,
                        None => Vec::new(),
                    };
                    let outcome_status = response
                        .body
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_ascii_uppercase();
                    if let Some(store) = &state.tx_store {
                        if !patch.is_empty() {
                            store.apply_patch(
                                &context.transaction.gateway_code,
                                &context.transaction.our_reference,
                                &patch,
                            )?;
                        }
                        store.apply_account_outcome(
                            &today,
                            &context.transaction.id,
                            &outcome_status,
                        );
                        CoalescedStep::Done {
                            transaction: context.transaction,
                            fault: context.fault,
                            response,
                            event_id: None,
                            deliveries: prepared_deliveries,
                            duration_ms,
                        }
                    } else {
                        let response_status = Some(i64::from(response.status));
                        let response_body_raw: String = if skip_events {
                            String::new()
                        } else {
                            response.body_text().chars().take(200_000).collect()
                        };
                        let tx_id = context.transaction.id.clone();
                        let gateway_code = descriptor.gateway_code;
                        let phase = route_phase.as_str();
                        let method = request.method.clone();
                        let path = request.path.clone();
                        let headers_json = audit.headers_json;
                        let request_body_raw = audit.request_body_raw;
                        let injected_fault = context
                            .fault
                            .as_ref()
                            .map(|fault| fault.failure_mode.as_str());
                        let (event_id, deliveries) = state
                            .db
                            .transaction_async(move |connection| {
                                if !patch.is_empty() {
                                    update_transaction_conn(connection, &tx_id, &patch)?;
                                }
                                apply_account_outcome_conn(
                                    connection,
                                    &today,
                                    &tx_id,
                                    &outcome_status,
                                );
                                if !prepared_deliveries.is_empty() {
                                    crate::webhook::WebhookService::insert_deliveries_conn(
                                        connection,
                                        &prepared_deliveries,
                                    )?;
                                }
                                let event_id = if skip_events {
                                    None
                                } else {
                                    insert_step_event_new_conn(
                                        connection,
                                        &NewStepEvent {
                                            transaction_id: Some(&tx_id),
                                            gateway_code,
                                            phase,
                                            method: &method,
                                            path: &path,
                                            request_headers_json: &headers_json,
                                            request_body_raw: &request_body_raw,
                                            response_status,
                                            response_body_raw: Some(&response_body_raw),
                                            injected_fault,
                                            duration_ms,
                                        },
                                    )
                                    .ok()
                                };
                                Ok((event_id, prepared_deliveries))
                            })
                            .await?;
                        CoalescedStep::Done {
                            transaction: context.transaction,
                            fault: context.fault,
                            response,
                            event_id,
                            deliveries,
                            duration_ms,
                        }
                    }
                } else {
                    CoalescedStep::ContinueAsync {
                        transaction: context.transaction,
                        fault: context.fault,
                        delay: 0,
                    }
                }
            }
        }
    } else if let Some(store) = &state.tx_store {
        let mut tx = match store.get_by_reference(descriptor.gateway_code, &reference) {
            Some(existing) => existing,
            None => {
                build_new_transaction(&state.config, request, descriptor, &reference, &scenario)?
            }
        };
        let mut declined_hold = None;
        if is_initiate && tx.account_id.is_none() {
            let identifier =
                extract_customer(&request.body).or_else(|| tx.customer_identifier_masked.clone());
            let merchant_id = tx
                .merchant_id
                .clone()
                .or_else(|| request.header("x-pg-merchant-id").map(str::to_owned));
            let hold = store.reserve_account_funds(
                &today,
                &Reserve {
                    rail_code: descriptor.rail_code,
                    gateway_code: descriptor.gateway_code,
                    identifier: identifier.as_deref(),
                    transaction_id: &tx.id,
                    amount_lyd: &tx.normalized_amount_lyd,
                    merchant_id: merchant_id.as_deref(),
                },
            )?;
            if !hold.allowed {
                tx.status = "FAILED".to_owned();
                declined_hold = Some((
                    hold.decline_code.unwrap_or("INSUFFICIENT_FUNDS"),
                    hold.decline_message
                        .unwrap_or_else(|| "Declined by the test customer account".to_owned()),
                ));
            } else {
                if let Some(static_otp) = &hold.account.static_otp {
                    tx.expected_otp = Some(static_otp.clone());
                }
                tx.account_id = Some(hold.account.id);
                tx.held_amount_lyd = Some(tx.normalized_amount_lyd.clone());
            }
        }
        store.upsert(tx.clone());

        let pinned = (
            tx.assigned_fail_phase.as_deref().and_then(FailPhase::parse),
            tx.assigned_failure_mode
                .as_deref()
                .and_then(FailureMode::parse),
        );
        let fault = evaluate(
            &request.body,
            &request.raw_body,
            &scenario,
            route_phase,
            Some(pinned),
        );
        let mut context = build_rail_context(
            state,
            request,
            descriptor,
            scenario.clone(),
            tx,
            route_phase,
            fault,
            started_at,
        );

        if let Some((decline_code, decline_message)) = declined_hold {
            let declined = account_decline(&context, decline_code, &decline_message);
            let duration_ms = started_at.elapsed().as_millis() as i64;
            CoalescedStep::Done {
                transaction: context.transaction,
                fault: context.fault,
                response: declined,
                event_id: None,
                deliveries: Vec::new(),
                duration_ms,
            }
        } else {
            let delay = latency_for(
                &scenario,
                &format!("{}:{}", context.transaction.id, route_phase.as_str()),
            );
            let needs_timeout_hang = context
                .fault
                .as_ref()
                .is_some_and(|f| f.failure_mode == FailureMode::TimeoutHangAboveStepTtl);
            if delay > 0 || needs_timeout_hang {
                CoalescedStep::ContinueAsync {
                    transaction: context.transaction,
                    fault: context.fault,
                    delay,
                }
            } else {
                let duration_ms = started_at.elapsed().as_millis() as i64;
                if let Some(decision) = apply_sync_hard_fault(&context) {
                    CoalescedStep::Done {
                        transaction: context.transaction,
                        fault: context.fault,
                        response: decision,
                        event_id: None,
                        deliveries: Vec::new(),
                        duration_ms,
                    }
                } else {
                    let maybe_action = context
                        .fault
                        .clone()
                        .and_then(|decision| finalize_fault(&mut context, &decision))
                        .or_else(|| run_pure_handler(route_handler, &mut context));
                    if let Some(action) = maybe_action {
                        let RailAction {
                            response,
                            patch,
                            webhook_event,
                        } = action;
                        let prepared_deliveries = match webhook_event {
                            Some(event) => context.prepare_success_webhook(event)?,
                            None => Vec::new(),
                        };
                        let outcome_status = response
                            .body
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_ascii_uppercase();
                        if !patch.is_empty() {
                            store.apply_patch(
                                &context.transaction.gateway_code,
                                &context.transaction.our_reference,
                                &patch,
                            )?;
                        }
                        store.apply_account_outcome(
                            &today,
                            &context.transaction.id,
                            &outcome_status,
                        );
                        CoalescedStep::Done {
                            transaction: context.transaction,
                            fault: context.fault,
                            response,
                            event_id: None,
                            deliveries: prepared_deliveries,
                            duration_ms,
                        }
                    } else {
                        CoalescedStep::ContinueAsync {
                            transaction: context.transaction,
                            fault: context.fault,
                            delay: 0,
                        }
                    }
                }
            }
        }
    } else {
        let state_owned = state.clone();
        let request_owned = request.clone();
        let scenario_for_tx = scenario.clone();
        state
            .db
            .transaction_async(move |connection| {
                let mut tx = match find_transaction_by_reference_conn(
                    connection,
                    descriptor.gateway_code,
                    &reference,
                )? {
                    Some(existing) => existing,
                    None => {
                        let created = build_new_transaction(
                            &state_owned.config,
                            &request_owned,
                            descriptor,
                            &reference,
                            &scenario_for_tx,
                        )?;
                        insert_transaction_conn(connection, &created)?;
                        created
                    }
                };
                let mut declined_hold = None;
                if is_initiate && tx.account_id.is_none() {
                    let identifier = extract_customer(&request_owned.body)
                        .or_else(|| tx.customer_identifier_masked.clone());
                    let merchant_id = tx
                        .merchant_id
                        .clone()
                        .or_else(|| request_owned.header("x-pg-merchant-id").map(str::to_owned));
                    let hold = reserve_account_funds_conn(
                        connection,
                        &today,
                        &Reserve {
                            rail_code: descriptor.rail_code,
                            gateway_code: descriptor.gateway_code,
                            identifier: identifier.as_deref(),
                            transaction_id: &tx.id,
                            amount_lyd: &tx.normalized_amount_lyd,
                            merchant_id: merchant_id.as_deref(),
                        },
                    )?;
                    if !hold.allowed {
                        update_transaction_conn(
                            connection,
                            &tx.id,
                            &[("status", json!("FAILED"))],
                        )?;
                        tx.status = "FAILED".to_owned();
                        declined_hold = Some((
                            hold.decline_code.unwrap_or("INSUFFICIENT_FUNDS"),
                            hold.decline_message.unwrap_or_else(|| {
                                "Declined by the test customer account".to_owned()
                            }),
                        ));
                    } else {
                        if let Some(static_otp) = &hold.account.static_otp {
                            update_transaction_conn(
                                connection,
                                &tx.id,
                                &[("expected_otp", json!(static_otp))],
                            )?;
                            tx.expected_otp = Some(static_otp.clone());
                        }
                        tx.account_id = Some(hold.account.id);
                    }
                }

                let pinned = (
                    tx.assigned_fail_phase.as_deref().and_then(FailPhase::parse),
                    tx.assigned_failure_mode
                        .as_deref()
                        .and_then(FailureMode::parse),
                );
                let fault = evaluate(
                    &request_owned.body,
                    &request_owned.raw_body,
                    &scenario_for_tx,
                    route_phase,
                    Some(pinned),
                );
                let mut context = build_rail_context(
                    &state_owned,
                    &request_owned,
                    descriptor,
                    scenario_for_tx.clone(),
                    tx,
                    route_phase,
                    fault,
                    started_at,
                );

                if let Some((decline_code, decline_message)) = declined_hold {
                    let declined = account_decline(&context, decline_code, &decline_message);
                    let duration_ms = started_at.elapsed().as_millis() as i64;
                    let event_id = insert_step_event_for_context(
                        connection,
                        &context,
                        &audit,
                        &declined,
                        duration_ms,
                    );
                    return Ok(CoalescedStep::Done {
                        transaction: context.transaction,
                        fault: context.fault,
                        response: declined,
                        event_id,
                        deliveries: Vec::new(),
                        duration_ms,
                    });
                }

                let delay = latency_for(
                    &scenario_for_tx,
                    &format!("{}:{}", context.transaction.id, route_phase.as_str()),
                );
                let needs_timeout_hang = context
                    .fault
                    .as_ref()
                    .is_some_and(|f| f.failure_mode == FailureMode::TimeoutHangAboveStepTtl);
                if delay > 0 || needs_timeout_hang {
                    return Ok(CoalescedStep::ContinueAsync {
                        transaction: context.transaction,
                        fault: context.fault,
                        delay,
                    });
                }

                let duration_ms = started_at.elapsed().as_millis() as i64;
                if let Some(decision) = apply_sync_hard_fault(&context) {
                    let event_id = if decision.abort {
                        None
                    } else {
                        insert_step_event_for_context(
                            connection,
                            &context,
                            &audit,
                            &decision,
                            duration_ms,
                        )
                    };
                    return Ok(CoalescedStep::Done {
                        transaction: context.transaction,
                        fault: context.fault,
                        response: decision,
                        event_id,
                        deliveries: Vec::new(),
                        duration_ms,
                    });
                }

                if let Some(decision) = context.fault.clone() {
                    if let Some(action) = finalize_fault(&mut context, &decision) {
                        let (response, event_id, deliveries) = commit_action_conn(
                            connection,
                            &context,
                            &audit,
                            action,
                            &today,
                            duration_ms,
                        )?;
                        return Ok(CoalescedStep::Done {
                            transaction: context.transaction,
                            fault: context.fault,
                            response,
                            event_id,
                            deliveries,
                            duration_ms,
                        });
                    }
                }

                let Some(action) = run_pure_handler(route_handler, &mut context) else {
                    return Ok(CoalescedStep::ContinueAsync {
                        transaction: context.transaction,
                        fault: context.fault,
                        delay: 0,
                    });
                };
                let (response, event_id, deliveries) =
                    commit_action_conn(connection, &context, &audit, action, &today, duration_ms)?;
                Ok(CoalescedStep::Done {
                    transaction: context.transaction,
                    fault: context.fault,
                    response,
                    event_id,
                    deliveries,
                    duration_ms,
                })
            })
            .await?
    };

    match step {
        CoalescedStep::Done {
            transaction,
            fault,
            response,
            event_id,
            deliveries,
            duration_ms,
        } => {
            if !deliveries.is_empty() {
                if state.tx_store.is_some() {
                    state.webhooks.finalize_dispatch_in_memory(deliveries);
                } else {
                    state.webhooks.finalize_dispatch(&deliveries);
                }
            }
            if !response.abort {
                let context = build_rail_context(
                    state,
                    request,
                    descriptor,
                    scenario,
                    transaction,
                    route.phase,
                    fault,
                    started_at,
                );
                broadcast_rail_event(&context, &response, event_id, duration_ms);
            }
            Ok(response)
        }
        CoalescedStep::ContinueAsync {
            transaction,
            fault,
            delay,
        } => {
            let mut context = build_rail_context(
                state,
                request,
                descriptor,
                scenario,
                transaction,
                route.phase,
                fault,
                started_at,
            );
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }

            if let Some(decision) = apply_hard_fault(state, &context).await {
                // TS returns without recording a step event when the socket is destroyed (499).
                if !decision.abort {
                    record_rail_event_async(&context, &decision).await;
                }
                return Ok(decision);
            }
            if let Some(decision) = context.fault.clone() {
                if let Some(action) = finalize_fault(&mut context, &decision) {
                    return commit_rail_outcome(&context, action).await;
                }
            }

            let action = match run_pure_handler(route.handler, &mut context) {
                Some(action) => action,
                None => match route.handler {
                    Handler::LedgerExport => RailAction {
                        response: ledger_export(state, &context).await?,
                        patch: Vec::new(),
                        webhook_event: None,
                    },
                    Handler::Statement => RailAction {
                        response: statement(state, &context).await?,
                        patch: Vec::new(),
                        webhook_event: None,
                    },
                    _ => unreachable!("all other handlers are pure"),
                },
            };
            commit_rail_outcome(&context, action).await
        }
    }
}

fn apply_sync_hard_fault(context: &RailContext<'_>) -> Option<RailResponse> {
    let fault = context.fault.as_ref()?;
    match fault.failure_mode {
        FailureMode::SocketResetMidStream => {
            // TS destroys the socket before writing a response. The transport terminates the
            // accepted connection (the peer observes an RST, not a clean end of stream); the 499
            // status is kept for the in-process route tests and any caller inspecting the result.
            Some(RailResponse::abort())
        }
        FailureMode::Http500GatewayFault => Some(RailResponse::json(
            if fault.source == "OUTAGE" { 503 } else { 500 },
            json!({"error": "gateway_fault", "message": "Upstream switch internal error"}),
        )),
        FailureMode::RateLimitHttp429 => Some(RailResponse::json(
            429,
            json!({"error": "rate_limited", "message": "Too many requests"}),
        )),
        FailureMode::MalformedOrUnmapped200Body => Some(RailResponse::json(
            200,
            json!({"unexpected_schema": true, "data": null, "code": "??"}),
        )),
        _ => None,
    }
}

async fn apply_hard_fault(state: &AppState, context: &RailContext<'_>) -> Option<RailResponse> {
    let fault = context.fault.as_ref()?;
    match fault.failure_mode {
        FailureMode::TimeoutHangAboveStepTtl => {
            tokio::time::sleep(std::time::Duration::from_millis(
                state.config.timeout_hang_ms,
            ))
            .await;
            Some(RailResponse::json(
                504,
                json!({"error": "gateway_timeout", "message": "Upstream switch did not respond"}),
            ))
        }
        _ => apply_sync_hard_fault(context),
    }
}

fn finalize_fault(
    context: &mut RailContext<'_>,
    fault: &crate::chaos::ChaosDecision,
) -> Option<RailAction> {
    match fault.failure_mode {
        FailureMode::TerminalDeclineInsufficientFunds => {
            context.transaction.status = "FAILED".to_owned();
            Some(RailAction {
                response: RailResponse::json(
                    200,
                    failure_body(context, "INSUFFICIENT_FUNDS", "Insufficient funds"),
                ),
                patch: vec![("status", json!("FAILED"))],
                webhook_event: None,
            })
        }
        FailureMode::LimitExceededCustomerCeiling => {
            context.transaction.status = "FAILED".to_owned();
            Some(RailAction {
                response: RailResponse::json(
                    200,
                    failure_body(context, "LIMIT_EXCEEDED", "Customer limit exceeded"),
                ),
                patch: vec![("status", json!("FAILED"))],
                webhook_event: None,
            })
        }
        FailureMode::WrongOtpRetryable => {
            context.transaction.status = "AWAITING_ACTION".to_owned();
            let mut body = context.success_base();
            body.insert("status".to_owned(), json!("AWAITING_CUSTOMER"));
            body.insert("error".to_owned(), json!("WRONG_OTP"));
            body.insert("message".to_owned(), json!("The OTP is incorrect"));
            body.insert("retryable".to_owned(), json!(true));
            Some(RailAction {
                response: RailResponse::json(200, Value::Object(body)),
                patch: vec![("status", json!("AWAITING_ACTION"))],
                webhook_event: None,
            })
        }
        FailureMode::AmountRoundingMismatch => {
            let settled = lyd(micros(&context.transaction.normalized_amount_lyd) + 500);
            context.transaction.status = "PAID".to_owned();
            context.transaction.settled_amount_lyd = Some(settled.clone());
            let mut body = context.success_base();
            body.insert("status".to_owned(), json!("PAID"));
            body.insert("settled_amount".to_owned(), json!(settled));
            Some(RailAction {
                response: RailResponse::json(200, Value::Object(body)),
                patch: vec![
                    ("status", json!("PAID")),
                    ("settled_amount_lyd", json!(settled)),
                ],
                webhook_event: None,
            })
        }
        FailureMode::ConflictingWebhookVsInquiry => {
            context.transaction.status = "PAID".to_owned();
            context.transaction.inquiry_override_status = Some("FAILED".to_owned());
            let mut body = context.success_base();
            body.insert("status".to_owned(), json!("PAID"));
            Some(RailAction {
                response: RailResponse::json(200, Value::Object(body)),
                patch: vec![
                    ("status", json!("PAID")),
                    ("inquiry_override_status", json!("FAILED")),
                ],
                webhook_event: Some("payment.paid"),
            })
        }
        _ => None,
    }
}

fn otp_confirm(context: &mut RailContext<'_>) -> RailAction {
    let provided = extract_otp(&context.body);
    let matches = provided
        .as_deref()
        .is_none_or(|otp| Some(otp) == context.transaction.expected_otp.as_deref());
    if !matches {
        context.transaction.status = "AWAITING_ACTION".to_owned();
        return RailAction {
            response: RailResponse::json(
                200,
                json!({
                    "reference": context.reference,
                    "status": "AWAITING_CUSTOMER",
                    "success": false,
                    "error": "WRONG_OTP",
                    "message": "The OTP is incorrect",
                    "retryable": true,
                }),
            ),
            patch: vec![("status", json!("AWAITING_ACTION"))],
            webhook_event: None,
        };
    }
    let mut extra = Map::new();
    extra.insert(
        "bank_reference".to_owned(),
        json!(context.transaction.provider_reference),
    );
    extra.insert(
        "transaction_id".to_owned(),
        json!(context.transaction.provider_reference),
    );
    success_response_action(context, "PAID", extra, Some("payment.paid"))
}

fn async_initiate(context: &mut RailContext<'_>) -> RailAction {
    let base = context.state.config.public_origin();
    let qr_payload = format!(
        "EMVCO|{}|{}|{}|LYD",
        context.descriptor.rail_code,
        context.transaction.provider_reference,
        context.transaction.normalized_amount_lyd
    );
    let deep_link = format!("{base}/hosted/redirect/{}", context.transaction.id);
    context.transaction.qr_payload = Some(qr_payload.clone());
    context.transaction.deep_link_url = Some(deep_link.clone());
    let expires_at = (chrono::Utc::now() + chrono::Duration::minutes(15))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut extra = Map::new();
    extra.insert("qr_code".to_owned(), json!(qr_payload));
    extra.insert("qr_payload".to_owned(), json!(qr_payload));
    extra.insert("deep_link".to_owned(), json!(deep_link));
    extra.insert(
        "push_reference".to_owned(),
        json!(context.transaction.provider_reference),
    );
    extra.insert(
        "pay_code".to_owned(),
        json!(context.transaction.expected_otp),
    );
    extra.insert("expires_at".to_owned(), json!(expires_at));
    RailAction {
        response: awaiting_body_values(context, extra),
        patch: vec![
            ("qr_payload", json!(qr_payload)),
            ("deep_link_url", json!(deep_link)),
            ("status", json!("AWAITING_ACTION")),
        ],
        webhook_event: None,
    }
}

fn redirect_initiate(context: &mut RailContext<'_>) -> RailAction {
    let base = context.state.config.public_origin();
    let redirect_url = format!("{base}/hosted/redirect/{}", context.transaction.id);
    context.transaction.status = "AWAITING_ACTION".to_owned();
    context.transaction.redirect_url = Some(redirect_url.clone());
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "our_reference": context.transaction.our_reference,
                "provider_reference": context.transaction.provider_reference,
                "transaction_id": context.transaction.provider_reference,
                "status": "AWAITING_CUSTOMER",
                "env": context.transaction.env,
                "environment": context.transaction.env,
                "redirect_url": redirect_url,
                "return_url": context.transaction.return_url,
                "cancel_url": context.transaction.cancel_url,
                "expires_in_seconds": 900,
            }),
        ),
        patch: vec![
            ("status", json!("AWAITING_ACTION")),
            ("redirect_url", json!(redirect_url)),
        ],
        webhook_event: None,
    }
}

fn inquiry(context: &RailContext<'_>) -> RailResponse {
    let status = context
        .transaction
        .inquiry_override_status
        .clone()
        .unwrap_or_else(|| context.transaction.status.clone());
    let paid = status == "PAID" || status == "SUCCEEDED";
    let failed = status == "FAILED";
    RailResponse::json(
        200,
        json!({
            "reference": context.reference,
            "our_reference": context.transaction.our_reference,
            "provider_reference": context.transaction.provider_reference,
            "transaction_id": context.transaction.provider_reference,
            "network_reference": context.transaction.network_reference,
            "status": if paid { "PAID" } else if failed { "FAILED" } else { "PENDING" },
            "result": if paid { "SUCCESS" } else if failed { "FAILED" } else { "PENDING" },
            "payment": { "status": if paid { "Captured" } else if failed { "Declined" } else { "Pending" } },
            "amount": context.transaction.settled_amount_lyd.clone().unwrap_or_else(|| context.transaction.normalized_amount_lyd.clone()),
            "currency": context.transaction.currency,
            "env": context.transaction.env,
            "environment": context.transaction.env,
            "ActionCode": if paid { "00" } else if failed { "05" } else { "09" },
        }),
    )
}

fn refund(context: &mut RailContext<'_>) -> RailAction {
    if context.transaction.status != "PAID" && context.transaction.status != "SUCCEEDED" {
        return RailAction {
            response: RailResponse::json(
                200,
                json!({
                    "reference": context.reference,
                    "status": "FAILED",
                    "success": false,
                    "error": "NOT_REFUNDABLE",
                    "message": "The transaction is not in a refundable state",
                }),
            ),
            patch: Vec::new(),
            webhook_event: None,
        };
    }
    context.transaction.status = "REFUNDED".to_owned();
    context.transaction.settled_amount_lyd = Some("0.0000".to_owned());
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "provider_reference": context.transaction.provider_reference,
                "provider_refund_ref": format!("RF-{}", context.transaction.provider_reference),
                "status": "REFUNDED",
                "success": true,
                "amount": context.transaction.normalized_amount_lyd,
                "currency": context.transaction.currency,
            }),
        ),
        patch: vec![
            ("status", json!("REFUNDED")),
            ("settled_amount_lyd", json!("0.0000")),
        ],
        webhook_event: Some("payment.refunded"),
    }
}

fn cancel(context: &mut RailContext<'_>) -> RailAction {
    context.transaction.status = "CANCELLED".to_owned();
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "provider_reference": context.transaction.provider_reference,
                "status": "CANCELLED",
                "success": true,
            }),
        ),
        patch: vec![("status", json!("CANCELLED"))],
        webhook_event: None,
    }
}

fn async_confirm(context: &mut RailContext<'_>) -> RailAction {
    let mut extra = Map::new();
    extra.insert(
        "transaction_id".to_owned(),
        json!(context.transaction.provider_reference),
    );
    success_response_action(context, "PAID", extra, Some("payment.paid"))
}

fn token_endpoint(context: &RailContext<'_>) -> RailResponse {
    RailResponse::json(
        200,
        json!({
            "access_token": format!("fake-access-{}-{}", context.descriptor.gateway_code, AppState::now_ms()),
            "token_type": "Bearer",
            "expires_in": if context.descriptor.gateway_code == "mypay" { 600 } else { 3600 },
            "scope": "payments",
        }),
    )
}

async fn ledger_export(state: &AppState, context: &RailContext<'_>) -> ApiResult<RailResponse> {
    let rows = state
        .db
        .query_json_async(
            "SELECT provider_reference, our_reference, normalized_amount_lyd, settled_amount_lyd,
                    gateway_fee_lyd, status, created_at
             FROM fake_transactions WHERE gateway_code = 'neompay'
             ORDER BY created_at DESC LIMIT 5000"
                .to_owned(),
            vec![],
        )
        .await?;
    let entries: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "provider_reference": row.get("provider_reference").cloned().unwrap_or(Value::Null),
                "our_reference": row.get("our_reference").cloned().unwrap_or(Value::Null),
                "amount": row.get("normalized_amount_lyd").cloned().unwrap_or(Value::Null),
                "settled_amount": row.get("settled_amount_lyd").cloned().unwrap_or(Value::Null),
                "fee": row.get("gateway_fee_lyd").cloned().unwrap_or(Value::Null),
                "status": row.get("status").cloned().unwrap_or(Value::Null),
                "created_at": row.get("created_at").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    Ok(RailResponse::json(
        200,
        json!({
            "gateway": "neompay",
            "exported_at": now_iso(),
            "currency": "LYD",
            "entries": entries,
            "reference": context.reference,
        }),
    ))
}

async fn statement(state: &AppState, context: &RailContext<'_>) -> ApiResult<RailResponse> {
    let format = context
        .request
        .query
        .get("format")
        .map_or("csv", String::as_str)
        .to_ascii_lowercase();
    let from = context.request.query.get("from").cloned();
    let to = context.request.query.get("to").cloned();
    let db = state.db.clone();
    let gateway_code = context.descriptor.gateway_code;
    let (content_type, body) = tokio::task::spawn_blocking(move || {
        gateway_statement(&db, gateway_code, from.as_deref(), to.as_deref(), &format)
    })
    .await
    .map_err(|error| {
        ApiError::new(
            500,
            "DB_TASK_JOIN_FAILED",
            format!("statement export failed: {error}"),
        )
    })??;
    Ok(RailResponse::raw(200, &content_type, body))
}

/// Public entry point used by the HTTP dispatcher.
pub async fn handle_rails(state: &AppState, request: &RailRequest) -> ApiResult<RailResponse> {
    handle_request(state, request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_table_covers_every_rail_and_the_otp_families() {
        let routes = route_table();
        for rail in &crate::chaos::RAIL_DESCRIPTORS {
            assert!(
                routes
                    .iter()
                    .any(|route| route.gateway_codes.contains(&rail.gateway_code)),
                "{} has no route",
                rail.gateway_code
            );
        }
        let edfali: Vec<&RailRoute> = routes
            .iter()
            .filter(|route| route.gateway_codes.contains(&"edfali"))
            .collect();
        assert_eq!(edfali.len(), 4);
    }

    #[test]
    fn path_matching_captures_params() {
        let params = match_path("/status/:ref", "/status/REF-1").expect("match");
        assert_eq!(params.get("ref").map(String::as_str), Some("REF-1"));
        assert!(match_path("/status/:ref", "/status/REF-1/extra").is_none());
        assert!(match_path("/verify", "/confirm").is_none());
    }

    #[test]
    fn the_gateway_base_url_is_a_health_probe_not_a_payment_endpoint() {
        assert!(is_gateway_health_request("GET", "/"));
        assert!(is_gateway_health_request("get", ""));
        assert!(!is_gateway_health_request("POST", "/"));
        assert!(!is_gateway_health_request("GET", "/verify"));
    }

    #[test]
    fn reference_and_amount_extraction_prefers_the_seeded_field_names() {
        let body = json!({"invoice_no": "INV-1", "amount": "25.00", "mobile_number": "0910000001"});
        let request = RailRequest {
            gateway_code: "edfali".to_owned(),
            method: "POST".to_owned(),
            path: "/rails/edfali/verify".to_owned(),
            query: BTreeMap::new(),
            headers: BTreeMap::new(),
            body: body.clone(),
            raw_body: body.to_string(),
        };
        assert_eq!(extract_reference(&body, &request), "INV-1");
        assert_eq!(extract_amount(&body), "25.00");
        assert_eq!(extract_customer(&body).as_deref(), Some("0910000001"));
        assert_eq!(
            extract_otp(&json!({"otp": "1234"})).as_deref(),
            Some("1234")
        );
    }

    #[test]
    fn percent_decoding_handles_utf8_and_plus() {
        assert_eq!(percent_decode("A%2FB"), "A/B");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("plain"), "plain");
    }

    #[test]
    fn socket_reset_is_an_aborted_close_with_the_ts_status() {
        let response = RailResponse::abort();
        assert_eq!(response.status, 499);
        assert!(response.abort);
        assert!(response.close_connection);
        assert_eq!(response.body, json!({}));
        assert!(response.headers.is_empty());
    }
}
