//! The gateway protocol dispatcher and the twenty emulated rails.
//!
//! TS: `api/rails/**`. One router serves every switch: the wire shape and the endpoint are selected
//! by the gateway code in the URL; the transaction/chaos/webhook machinery is shared.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Map, Value};

use crate::accounts::{
    capture_hold_conn, ensure_merchant_presets_in_plane, refund_transaction_conn,
    release_hold_conn, reserve_account_funds_conn, Reserve,
};
use crate::chaos::{
    assign_fate, evaluate, get_scenario_cached_in_plane, latency_for, resolve_rail, FailPhase,
    FailureMode, RailDescriptor, Scenario,
};
use crate::contracts::{self, EndpointSpec, ProviderContract};
use crate::crypto::derive_otp;
use crate::db::{
    find_transaction_by_reference_in_plane_conn, insert_step_event_new_conn,
    insert_transaction_conn, now_iso, update_transaction_conn, uuid_v7, NewStepEvent, Transaction,
};
use crate::error::{ApiError, ApiResult};
use crate::money::{lyd, mask_customer, micros};
use crate::refunds::{RefundRequestIdentity, RefundScope, StoredRefund};
use crate::state::AppState;
use crate::webhook::DispatchInput;
use crate::webhook::WebhookBehavior;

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
    /// Binary artifact response (XLSX statements): content type + raw bytes.
    pub raw_bytes: Option<(String, Vec<u8>)>,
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
            raw_bytes: None,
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
            raw_bytes: None,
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
            raw_bytes: None,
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

    #[must_use]
    pub fn bytes(status: u16, content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            body: Value::Null,
            raw: None,
            raw_bytes: Some((content_type.to_owned(), body)),
            headers: Vec::new(),
            close_connection: false,
            abort: false,
        }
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
    Reversal,
    Cancel,
    AsyncConfirm,
    ReceiptSubmit,
    PushSubmit,
    QrSubmit,
    Void,
    Capture,
    Token,
    LedgerExport,
    Statement,
    CredentialCheck,
    PreInitiate,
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

static GENERIC_OPERATION_ROUTES: [RailRoute; 12] = [
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/void",
        phase: FailPhase::Refund,
        handler: Handler::Void,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/void/:ref",
        phase: FailPhase::Refund,
        handler: Handler::Void,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/cancel",
        phase: FailPhase::Submit,
        handler: Handler::Cancel,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/cancel/:ref",
        phase: FailPhase::Submit,
        handler: Handler::Cancel,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/capture",
        phase: FailPhase::Submit,
        handler: Handler::Capture,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/capture/:ref",
        phase: FailPhase::Submit,
        handler: Handler::Capture,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/refund",
        phase: FailPhase::Refund,
        handler: Handler::Refund,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/refund/:ref",
        phase: FailPhase::Refund,
        handler: Handler::Refund,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/reversal",
        phase: FailPhase::Refund,
        handler: Handler::Reversal,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/reversal/:ref",
        phase: FailPhase::Refund,
        handler: Handler::Reversal,
    },
    RailRoute {
        gateway_codes: &[],
        method: "GET",
        path: "/credential/check",
        phase: FailPhase::Verify,
        handler: Handler::CredentialCheck,
    },
    RailRoute {
        gateway_codes: &[],
        method: "POST",
        path: "/pre-initiate",
        phase: FailPhase::Initiate,
        handler: Handler::PreInitiate,
    },
];

fn match_generic_route(
    method: &str,
    path: &str,
) -> Option<(&'static RailRoute, BTreeMap<String, String>)> {
    let normalized = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    };
    GENERIC_OPERATION_ROUTES.iter().find_map(|route| {
        if route.method != method {
            return None;
        }
        match_path(route.path, normalized).map(|params| (route, params))
    })
}

fn handler_name(handler: Handler) -> &'static str {
    match handler {
        Handler::OtpInitiate => "otp_initiate",
        Handler::OtpConfirm => "otp_confirm",
        Handler::AsyncInitiate => "async_initiate",
        Handler::RedirectInitiate => "redirect_initiate",
        Handler::Inquiry => "inquiry",
        Handler::Refund => "refund",
        Handler::Reversal => "reversal",
        Handler::Cancel => "cancel",
        Handler::AsyncConfirm => "async_confirm",
        Handler::ReceiptSubmit => "receipt_submit",
        Handler::PushSubmit => "push_submit",
        Handler::QrSubmit => "qr_submit",
        Handler::Void => "void",
        Handler::Capture => "capture",
        Handler::Token => "token",
        Handler::LedgerExport => "ledger_export",
        Handler::Statement => "statement",
        Handler::CredentialCheck => "credential_check",
        Handler::PreInitiate => "pre_initiate",
    }
}

fn handler_operation(handler: Handler) -> Option<crate::lifecycle::Operation> {
    use crate::lifecycle::Operation;
    match handler {
        Handler::OtpInitiate | Handler::AsyncInitiate | Handler::RedirectInitiate => {
            Some(Operation::Initiate)
        }
        Handler::OtpConfirm
        | Handler::AsyncConfirm
        | Handler::ReceiptSubmit
        | Handler::PushSubmit
        | Handler::QrSubmit => Some(Operation::Confirm),
        Handler::Cancel => Some(Operation::Cancel),
        Handler::Void => Some(Operation::Void),
        Handler::Capture => Some(Operation::Capture),
        Handler::Refund => Some(Operation::Refund),
        Handler::Reversal => Some(Operation::Reversal),
        Handler::Inquiry => Some(Operation::Inquiry),
        Handler::Token
        | Handler::LedgerExport
        | Handler::Statement
        | Handler::CredentialCheck
        | Handler::PreInitiate => None,
    }
}

/// Machine-readable endpoint list for one provider (portals/docs use it).
#[must_use]
pub fn provider_endpoint_summary(gateway_code: &str) -> Vec<Value> {
    let Some(descriptor) = resolve_rail(gateway_code) else {
        return Vec::new();
    };
    let codes: Vec<&str> = match descriptor.rail_code {
        "ly_pay" => vec!["ly_pay", "cbl_lypay"],
        "evopay" => vec!["evopay", "evo_pay"],
        _ => vec![descriptor.gateway_code],
    };
    let mut endpoints = Vec::new();
    for route in route_table() {
        if route.gateway_codes.iter().any(|code| codes.contains(code)) {
            endpoints.push(json!({
                "method": route.method,
                "path": route.path,
                "phase": route.phase.as_str(),
                "operation": handler_name(route.handler),
                "authRequired": true,
            }));
        }
    }
    for route in &GENERIC_OPERATION_ROUTES {
        endpoints.push(json!({
            "method": route.method,
            "path": route.path,
            "phase": route.phase.as_str(),
            "operation": handler_name(route.handler),
            "generic": true,
            "authRequired": true,
        }));
    }
    endpoints
}

/// Resolve one concrete provider path to `(phase, handler)` without executing it.
///
/// Used by the contract conformance tests to prove every manifest endpoint is mounted under
/// `/providers/{provider}/v1/*` and `/rails/{gateway}`.
#[must_use]
pub fn resolve_runtime_endpoint(
    provider: &str,
    method: &str,
    path: &str,
) -> Option<(&'static str, &'static str)> {
    let descriptor = resolve_rail(provider)?;
    let codes: Vec<&str> = match descriptor.rail_code {
        "ly_pay" => vec!["ly_pay", "cbl_lypay"],
        "evopay" => vec!["evopay", "evo_pay"],
        _ => vec![descriptor.gateway_code],
    };
    let table = route_table();
    match_route(table, &codes, method, path)
        .or_else(|| match_generic_route(method, path))
        .map(|(route, _)| (route.phase.as_str(), handler_name(route.handler)))
}

fn provider_contract(descriptor: &RailDescriptor) -> &'static ProviderContract {
    contracts::provider(descriptor.gateway_code)
        .or_else(|| contracts::provider(descriptor.rail_code))
        .expect("every emulated rail has a provider contract manifest")
}

fn credential_check_response(
    descriptor: &RailDescriptor,
    execution_plane: &str,
    authenticated: Option<&crate::provider_auth::AuthenticatedProvider>,
) -> RailResponse {
    let contract = provider_contract(descriptor);
    let scopes: Vec<&str> = contract
        .auth
        .profiles
        .first()
        .map(|_| vec!["provider:pay", "provider:refund", "provider:status"])
        .unwrap_or_default();
    RailResponse::json(
        200,
        json!({
            "valid": true,
            "provider": contract.code,
            "environment": if execution_plane == "SANDBOX" { "EMULATOR" } else { "LIVE" },
            "credentialId": authenticated
                .map(|entry| entry.credential_id.clone())
                .unwrap_or_default(),
            "scopes": scopes,
            "status": "ok",
            "credentialStatus": "VALID",
            "gateway": descriptor.gateway_code,
            "railCode": descriptor.rail_code,
            "executionPlane": execution_plane,
        }),
    )
}

fn normalize_validation_body(
    request: &RailRequest,
    path_reference: Option<&str>,
) -> Result<Value, ApiError> {
    let mut object = match &request.body {
        Value::Object(map) => map.clone(),
        Value::Null => Map::new(),
        _ => {
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                "Request body must be a JSON object",
            ))
        }
    };
    let insert_string = |object: &mut Map<String, Value>, key: &str, value: Option<String>| {
        if !object.contains_key(key) {
            if let Some(value) = value {
                object.insert(key.to_owned(), Value::String(value));
            }
        }
    };
    if !object.contains_key("reference") {
        let reference = deep_find(&request.body, REFERENCE_KEYS, 0)
            .or_else(|| path_reference.map(str::to_owned))
            .or_else(|| {
                [
                    "reference",
                    "ref",
                    "id",
                    "uuid",
                    "our_reference",
                    "merchantRef",
                ]
                .iter()
                .find_map(|key| request.query.get(*key).cloned())
            });
        insert_string(&mut object, "reference", reference);
    }
    insert_string(&mut object, "reference", path_reference.map(str::to_owned));
    insert_string(
        &mut object,
        "amount",
        deep_find(&request.body, AMOUNT_KEYS, 0),
    );
    insert_string(
        &mut object,
        "currency",
        deep_find(&request.body, &["currency", "Currency"], 0),
    );
    insert_string(&mut object, "otp", deep_find(&request.body, OTP_KEYS, 0));
    insert_string(
        &mut object,
        "action",
        deep_find(&request.body, &["action", "Action"], 0),
    );
    insert_string(
        &mut object,
        "subMode",
        deep_find(
            &request.body,
            &[
                "subMode",
                "sub_mode",
                "collectionMode",
                "collection_mode",
                "mode",
            ],
            0,
        ),
    );
    insert_string(
        &mut object,
        "customer_mobile",
        deep_find(
            &request.body,
            &[
                "customer_mobile",
                "customerMobile",
                "mobile_number",
                "mobileNumber",
                "phone",
                "phone_number",
                "msisdn",
            ],
            0,
        ),
    );
    insert_string(
        &mut object,
        "customer_email",
        deep_find(&request.body, &["customer_email", "email"], 0),
    );
    for key in [
        "return_url",
        "cancel_url",
        "webhook_url",
        "wallet_id",
        "reason",
    ] {
        let aliases: &[&str] = match key {
            "return_url" => &["return_url", "returnUrl", "redirect_url", "callback_url"],
            "cancel_url" => &["cancel_url", "cancelUrl"],
            "webhook_url" => &["webhook_url", "webhookUrl", "notification_url"],
            "wallet_id" => &["wallet_id", "walletId"],
            "reason" => &["reason", "Reason"],
            _ => &[],
        };
        insert_string(&mut object, key, deep_find(&request.body, aliases, 0));
    }
    // Moamalat / wire-style PascalCase fields.
    insert_string(
        &mut object,
        "reference",
        deep_find(&request.body, &["MerchantReference"], 0),
    );
    insert_string(
        &mut object,
        "amount",
        deep_find(&request.body, &["Amount", "AmountTrxn"], 0),
    );
    Ok(Value::Object(object))
}

fn validate_provider_request(
    contract: &'static ProviderContract,
    endpoint: &'static EndpointSpec,
    request: &RailRequest,
    path_reference: Option<&str>,
    _reference: &str,
) -> ApiResult<()> {
    if matches!(
        request.method.as_str(),
        "GET" | "HEAD" | "OPTIONS" | "DELETE"
    ) {
        // Validate query enum declarations where provided (e.g. statement format).
        for param in endpoint.query_parameters {
            if let Some(value) = request.query.get(param.name) {
                if !param.enum_values.is_empty()
                    && !param
                        .enum_values
                        .iter()
                        .any(|allowed| allowed.eq_ignore_ascii_case(value))
                {
                    return Err(ApiError::new(
                        400,
                        "INVALID_REQUEST",
                        format!(
                            "Query parameter '{}' must be one of {}",
                            param.name,
                            param.enum_values.join(", ")
                        ),
                    ));
                }
            }
        }
        return Ok(());
    }
    let normalized = normalize_validation_body(request, path_reference)?;
    contracts::validate_endpoint_body(contract, endpoint, &normalized)?;
    Ok(())
}

fn collection_mode_allowed(contract: &'static ProviderContract, mode: &str) -> bool {
    contract
        .collection_modes
        .iter()
        .chain(contract.descriptor_collection_modes.iter())
        .any(|allowed| allowed.eq_ignore_ascii_case(mode))
}

fn resolve_collection_mode(
    contract: &'static ProviderContract,
    request: &RailRequest,
    path: &str,
) -> ApiResult<String> {
    if let Some(explicit) = deep_find(
        &request.body,
        &[
            "subMode",
            "sub_mode",
            "collectionMode",
            "collection_mode",
            "mode",
        ],
        0,
    ) {
        let upper = explicit.trim().to_ascii_uppercase();
        if !collection_mode_allowed(contract, &upper) {
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                format!(
                    "Collection mode '{}' is not supported by this provider",
                    explicit
                ),
            ));
        }
        return Ok(upper);
    }
    let lower_path = path.to_ascii_lowercase();
    let hint = if lower_path.ends_with("/qr") {
        Some("QR_DISPLAY")
    } else if lower_path.ends_with("/paycode") {
        Some("PAY_CODE")
    } else if lower_path.ends_with("/verify") && contract.code == "onepay" {
        Some("OTP_PULL")
    } else if lower_path.contains("/tlync/create")
        || lower_path.ends_with("/payment/create")
        || lower_path.ends_with("/sessions/open")
        || lower_path == "/sessions"
        || lower_path.ends_with("/checkout/sessions")
        || lower_path.ends_with("/session")
    {
        Some("REDIRECT")
    } else if contract.code == "neompay" && lower_path.ends_with("/payments/requests") {
        Some("OTP_PULL")
    } else if contract.code == "evo_pay" && lower_path.ends_with("/payment") {
        Some("QR_DISPLAY")
    } else {
        None
    };
    if let Some(hint) = hint {
        if collection_mode_allowed(contract, hint) {
            return Ok(hint.to_owned());
        }
    }
    if let Some(first) = contract
        .descriptor_collection_modes
        .iter()
        .find(|mode| **mode != "HYBRID")
    {
        return Ok((*first).to_owned());
    }
    if let Some(first) = contract
        .collection_modes
        .iter()
        .find(|mode| **mode != "HYBRID")
    {
        return Ok((*first).to_owned());
    }
    Ok(contract
        .descriptor_collection_modes
        .first()
        .or_else(|| contract.collection_modes.first())
        .copied()
        .unwrap_or("OTP_PULL")
        .to_owned())
}

fn pre_initiate_response(
    descriptor: &RailDescriptor,
    contract: &'static ProviderContract,
    request: &RailRequest,
    execution_plane: &str,
    params: &BTreeMap<String, String>,
) -> ApiResult<RailResponse> {
    let endpoint = contracts::endpoint(contract, "pre_initiate")
        .or_else(|| contracts::endpoint_for_path(contract, &request.method, &request.path));
    let path_ref = params
        .get("ref")
        .or_else(|| params.get("id"))
        .map(String::as_str);
    let normalized = normalize_validation_body(request, path_ref)?;
    if let Some(endpoint) = endpoint {
        contracts::validate_endpoint_body(contract, endpoint, &normalized)?;
    } else {
        let reference = normalized
            .get("reference")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::new(400, "INVALID_REQUEST", "reference is required"))?;
        if reference.trim().is_empty() {
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                "reference is required",
            ));
        }
        let amount = normalized
            .get("amount")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::new(400, "AMOUNT_INVALID", "amount is required"))?;
        contracts::validate_amount(contract, amount)?;
    }
    let reference = normalized
        .get("reference")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let amount = normalized
        .get("amount")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let currency = normalized
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or(contract.amount.default_currency)
        .to_ascii_uppercase();
    Ok(RailResponse::json(
        200,
        json!({
            "valid": true,
            "eligible": true,
            "reference": reference,
            "amount": amount,
            "currency": currency,
            "fee": "0.0000",
            "gateway": descriptor.gateway_code,
            "railCode": descriptor.rail_code,
            "collectionModes": descriptor.collection_modes,
            "executionPlane": execution_plane,
        }),
    ))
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
            phase: FailPhase::Submit,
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
            phase: FailPhase::Verify,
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
            phase: FailPhase::Submit,
            handler: Handler::ReceiptSubmit,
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
            phase: FailPhase::Verify,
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
            phase: FailPhase::Submit,
            handler: Handler::QrSubmit,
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
            phase: FailPhase::Submit,
            handler: Handler::Inquiry,
        },
        // Canonical provider-contract paths (see provider-contracts/*/v1/manifest.json).
        RailRoute {
            gateway_codes: &["mobicash"],
            method: "POST",
            path: "/payment",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["mobicash"],
            method: "POST",
            path: "/payment/:id/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["onepay"],
            method: "POST",
            path: "/payment",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["onepay"],
            method: "POST",
            path: "/payment/:id/confirm",
            phase: FailPhase::Submit,
            handler: Handler::OtpConfirm,
        },
        RailRoute {
            gateway_codes: &["onepay"],
            method: "GET",
            path: "/get",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["moamalat"],
            method: "POST",
            path: "/sessions",
            phase: FailPhase::Initiate,
            handler: Handler::RedirectInitiate,
        },
        RailRoute {
            gateway_codes: &["moamalat"],
            method: "GET",
            path: "/GetTransactionStatus",
            phase: FailPhase::Submit,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["mpgs"],
            method: "POST",
            path: "/checkout/sessions",
            phase: FailPhase::Initiate,
            handler: Handler::RedirectInitiate,
        },
        RailRoute {
            gateway_codes: &["mypay"],
            method: "POST",
            path: "/oauth/token",
            phase: FailPhase::Verify,
            handler: Handler::Token,
        },
        RailRoute {
            gateway_codes: &["mypay"],
            method: "POST",
            path: "/payment/:id/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        },
        RailRoute {
            gateway_codes: &["mypay"],
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["neompay"],
            method: "GET",
            path: "/payments/requests/:id",
            phase: FailPhase::Submit,
            handler: Handler::PushSubmit,
        },
        RailRoute {
            gateway_codes: &["plutu"],
            method: "GET",
            path: "/status/:ref",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["yussor"],
            method: "POST",
            path: "/payment",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["yussor"],
            method: "POST",
            path: "/payment/:id/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        },
        RailRoute {
            gateway_codes: &["yussor"],
            method: "GET",
            path: "/get",
            phase: FailPhase::Verify,
            handler: Handler::Inquiry,
        },
        RailRoute {
            gateway_codes: &["sahara"],
            method: "POST",
            path: "/payment",
            phase: FailPhase::Initiate,
            handler: Handler::AsyncInitiate,
        },
        RailRoute {
            gateway_codes: &["sahara"],
            method: "POST",
            path: "/payment/:id/confirm",
            phase: FailPhase::Submit,
            handler: Handler::AsyncConfirm,
        },
        RailRoute {
            gateway_codes: &["sahara"],
            method: "GET",
            path: "/get",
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
#[must_use]
pub fn is_gateway_health_request(method: &str, path: &str) -> bool {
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
            // Use random UUIDv7 tail bytes; byte 0 is the shared timestamp prefix and collides
            // for concurrent requests generated in the same millisecond.
            let suffix = uuid_v7();
            let compact: String = suffix.chars().filter(|ch| *ch != '-').collect();
            let tail = &compact[compact.len().saturating_sub(8)..];
            format!("FK-{}-{tail}", AppState::now_ms())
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
    webhook_extra: Map<String, Value>,
    /// Authoritative signing credential key id resolved before any write transaction.
    webhook_signing_key_id: Option<String>,
    pre_settled_amount_lyd: Option<String>,
    otp_failures: u32,
    fault: Option<crate::chaos::ChaosDecision>,
    started_at: Instant,
    /// Durable refund identity computed by the refund handler and committed atomically with the
    /// transaction update/account effect/webhooks.
    refund_scope: Option<RefundScope>,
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
        let status = self.transaction.status.clone();
        let amount = if status.contains("REFUND") {
            self.transaction
                .settled_amount_lyd
                .clone()
                .unwrap_or_else(|| self.transaction.normalized_amount_lyd.clone())
        } else {
            self.transaction
                .settled_amount_lyd
                .clone()
                .unwrap_or_else(|| self.transaction.normalized_amount_lyd.clone())
        };
        let mut payload = self.success_base();
        for (key, value) in &self.webhook_extra {
            payload.insert(key.clone(), value.clone());
        }
        payload.insert("event".to_owned(), json!(event));
        payload.insert("status".to_owned(), json!(status));
        let event_amount = self
            .webhook_extra
            .get("refunded_amount")
            .cloned()
            .unwrap_or_else(|| json!(amount));
        payload.insert("amount".to_owned(), event_amount);
        payload.insert(
            "settled_amount".to_owned(),
            json!(self
                .transaction
                .settled_amount_lyd
                .clone()
                .unwrap_or_else(|| self.transaction.normalized_amount_lyd.clone())),
        );
        let transaction = self.transaction.clone();
        let signer = match self.webhook_signing_key_id.as_deref() {
            Some(key_id) => crate::webhook::WebhookSigner::KeyId(key_id),
            None => crate::webhook::WebhookSigner::Legacy,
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
            signer,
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
    body.insert(
        "otp_length".to_owned(),
        json!(context.descriptor.otp_length),
    );
    let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(300))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    body.insert("expires_at".to_owned(), json!(expires_at));
    body.insert("approval_state".to_owned(), json!("PENDING"));
    body.insert(
        "masked_customer".to_owned(),
        json!(context.transaction.customer_identifier_masked),
    );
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
    let request_body_raw = crate::redact::redact_and_truncate(&context.request.raw_body, 200_000);
    let response_status = Some(i64::from(response.status));
    let response_body_raw = crate::redact::redact_and_truncate(&response.body_text(), 200_000);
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
    let request_body_raw = crate::redact::redact_and_truncate(&request.raw_body, 200_000);
    PrecomputedRequestAudit {
        headers_json,
        request_body_raw,
    }
}

fn insert_step_event_for_context(
    connection: &crate::sql_compat::Connection,
    context: &RailContext<'_>,
    audit: &PrecomputedRequestAudit,
    response: &RailResponse,
    duration_ms: i64,
) -> Option<String> {
    if skip_step_events() {
        return None;
    }
    let response_body_raw = crate::redact::redact_and_truncate(&response.body_text(), 200_000);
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
    context.state.hub.broadcast_in_plane(
        &context.transaction.execution_plane,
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
            "fault": context.fault.as_ref().map(|fault| fault.failure_mode.as_str()),
            "durationMs": duration_ms,
        }),
    );
}

fn apply_patch_conn(
    connection: &crate::sql_compat::Connection,
    transaction_id: &str,
    expected_status: Option<&str>,
    expected_settled: Option<&str>,
    patch: &[(&str, Value)],
) -> ApiResult<()> {
    if patch.is_empty() {
        return Ok(());
    }
    if let Some(expected) = expected_status {
        if let Some((_, Value::String(new_status))) =
            patch.iter().rev().find(|(name, _)| *name == "status")
        {
            let includes_settled = patch.iter().any(|(name, _)| *name == "settled_amount_lyd");
            let changed = if includes_settled {
                if let Some(expected_settled) = expected_settled {
                    connection.execute(
                        "UPDATE fake_transactions
                            SET status = ?, updated_at = ?
                          WHERE id = ? AND status = ?
                            AND settled_amount_lyd IS NOT DISTINCT FROM CAST(? AS NUMERIC)",
                        crate::params![
                            new_status.clone(),
                            now_iso(),
                            transaction_id.to_owned(),
                            expected.to_owned(),
                            expected_settled.to_owned()
                        ],
                    )?
                } else {
                    connection.execute(
                        "UPDATE fake_transactions
                            SET status = ?, updated_at = ?
                          WHERE id = ? AND status = ? AND settled_amount_lyd IS NULL",
                        crate::params![
                            new_status.clone(),
                            now_iso(),
                            transaction_id.to_owned(),
                            expected.to_owned()
                        ],
                    )?
                }
            } else {
                connection.execute(
                    "UPDATE fake_transactions SET status = ?, updated_at = ? WHERE id = ? AND status = ?",
                    crate::params![
                        new_status.clone(),
                        now_iso(),
                        transaction_id.to_owned(),
                        expected.to_owned()
                    ],
                )?
            };
            if changed != 1 {
                return Err(ApiError::new(
                    409,
                    "INVALID_STATE",
                    "Concurrent transaction state transition rejected; refresh the transaction status",
                ));
            }
            update_transaction_conn(connection, transaction_id, patch)?;
            return Ok(());
        }
    }
    update_transaction_conn(connection, transaction_id, patch)
}

async fn otp_failure_count(
    state: &AppState,
    gateway_code: &str,
    execution_plane: &str,
    reference: &str,
) -> u32 {
    state
        .db
        .count_async(
            "SELECT COUNT(*) FROM fake_step_events e
             JOIN fake_transactions t ON t.id = e.transaction_id
             WHERE t.gateway_code = ? AND t.execution_plane = ? AND t.our_reference = ?
               AND e.phase = 'SUBMIT' AND e.response_body_raw LIKE '%WRONG_OTP%'"
                .to_owned(),
            vec![
                crate::db::text(gateway_code.to_owned()),
                crate::db::text(execution_plane.to_owned()),
                crate::db::text(reference.to_owned()),
            ],
        )
        .await
        .unwrap_or(0)
        .max(0) as u32
}

fn fault_state_allowed(handler: Handler, status: &str) -> bool {
    match handler {
        Handler::Inquiry
        | Handler::Token
        | Handler::Statement
        | Handler::LedgerExport
        | Handler::CredentialCheck
        | Handler::PreInitiate => false,
        Handler::Refund => crate::lifecycle::is_refundable_status(status),
        Handler::Reversal => crate::lifecycle::is_reversible_status(status),
        Handler::Cancel
        | Handler::Void
        | Handler::OtpConfirm
        | Handler::AsyncConfirm
        | Handler::Capture
        | Handler::ReceiptSubmit
        | Handler::PushSubmit
        | Handler::QrSubmit => crate::lifecycle::is_open_status(status),
        Handler::OtpInitiate | Handler::AsyncInitiate | Handler::RedirectInitiate => true,
    }
}

fn commit_action_conn(
    connection: &crate::sql_compat::Connection,
    context: &RailContext<'_>,
    audit: &PrecomputedRequestAudit,
    action: RailAction,
    expected_status: &str,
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
    if let Some(scope) = &context.refund_scope {
        if let Some(stored) = scope.replay(connection)? {
            return Ok((stored_refund_response(stored)?, None, Vec::new()));
        }
    }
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
    let effect = account_effect_for_transition(
        &context.transaction,
        context.pre_settled_amount_lyd.as_deref(),
        &outcome_status,
        &patch,
    );
    apply_patch_conn(
        connection,
        &context.transaction.id,
        Some(expected_status),
        context.pre_settled_amount_lyd.as_deref(),
        &patch,
    )?;
    apply_account_effect_conn(connection, today, &context.transaction.id, &effect)?;
    persist_completed_refund(
        connection,
        context.refund_scope.as_ref(),
        &response,
        &context.transaction.status,
    )?;
    if !prepared_deliveries.is_empty() {
        crate::webhook::WebhookService::insert_deliveries_conn(connection, &prepared_deliveries)?;
    }
    let event_id =
        insert_step_event_for_context(connection, context, audit, &response, duration_ms);
    Ok((response, event_id, prepared_deliveries))
}

/// Rebuilds the stored provider response for a durable refund replay.
fn stored_refund_response(stored: StoredRefund) -> ApiResult<RailResponse> {
    let body: Value = serde_json::from_str(&stored.response_json).map_err(|error| {
        ApiError::new(
            500,
            "REFUND_RECORD_CORRUPT",
            format!("The persisted refund response is corrupt: {error}"),
        )
    })?;
    let status = u16::try_from(stored.response_status).unwrap_or(200);
    Ok(RailResponse::json(status, body))
}

/// Persists a completed refund (and only a successful refund action carrying a provider
/// reference) inside the caller's transaction.
fn persist_completed_refund(
    connection: &crate::sql_compat::Connection,
    scope: Option<&RefundScope>,
    response: &RailResponse,
    fallback_status: &str,
) -> ApiResult<()> {
    let Some(scope) = scope else {
        return Ok(());
    };
    if response.status != 200 {
        return Ok(());
    }
    let Some(provider_ref) = response
        .body
        .get("provider_refund_ref")
        .and_then(Value::as_str)
    else {
        return Ok(());
    };
    let amount = response
        .body
        .get("refunded_amount")
        .or_else(|| response.body.get("amount"))
        .and_then(Value::as_str)
        .unwrap_or("0.0000");
    let status = response
        .body
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or(fallback_status);
    let response_json = response.body_text();
    scope.persist(
        connection,
        provider_ref,
        amount,
        status,
        i64::from(response.status),
        &response_json,
    )
}

async fn commit_rail_outcome(
    context: &RailContext<'_>,
    action: RailAction,
    expected_status: &str,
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
    let effect = account_effect_for_transition(
        &context.transaction,
        context.pre_settled_amount_lyd.as_deref(),
        &outcome_status,
        &patch,
    );

    if let Some(store) = &context.state.tx_store {
        let mut refund_guard = if context.refund_scope.is_some() {
            Some(store.lock_refund_mutation()?)
        } else {
            None
        };
        let replayed = match (context.refund_scope.as_ref(), refund_guard.as_mut()) {
            (Some(scope), Some(guard)) => crate::tx_store::replay_refund_in(
                guard,
                &scope.execution_plane,
                &scope.gateway_code,
                &scope.transaction_id,
                &scope.request,
            )?,
            _ => None,
        };
        let replay_detected = replayed.is_some();
        let response = if let Some(stored) = replayed {
            stored_refund_response(stored)?
        } else {
            if let (Some(scope), Some(guard)) =
                (context.refund_scope.as_ref(), refund_guard.as_mut())
            {
                crate::tx_store::ensure_refund_capacity(guard, scope)?;
            }
            if !patch.is_empty() {
                store.apply_patch_checked(
                    &context.transaction.gateway_code,
                    &context.transaction.execution_plane,
                    &context.transaction.our_reference,
                    Some(expected_status),
                    context.pre_settled_amount_lyd.as_deref(),
                    &patch,
                )?;
            }
            match &effect {
                AccountEffect::Capture { .. } => {
                    store.apply_account_outcome(&today, &context.transaction.id, "PAID")
                }
                AccountEffect::Release => {
                    store.apply_account_outcome(&today, &context.transaction.id, "FAILED")
                }
                AccountEffect::Refund { amount } => {
                    store.apply_account_refund(&context.transaction.id, amount)
                }
                AccountEffect::None => {}
            }
            if let (Some(scope), Some(guard)) =
                (context.refund_scope.as_ref(), refund_guard.as_mut())
            {
                if response.status == 200 {
                    if let Some(provider_ref) = response
                        .body
                        .get("provider_refund_ref")
                        .and_then(Value::as_str)
                    {
                        let stored = StoredRefund {
                            request_hash: scope.request.request_hash.clone(),
                            response_status: i64::from(response.status),
                            response_json: response.body_text(),
                            provider_refund_ref: provider_ref.to_owned(),
                        };
                        crate::tx_store::persist_refund_in(guard, scope, stored)?;
                    }
                }
            }
            response
        };
        if !replay_detected && !prepared_deliveries.is_empty() {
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
        let request_body_raw =
            crate::redact::redact_and_truncate(&context.request.raw_body, 200_000);
        let response_body_raw = crate::redact::redact_and_truncate(&response.body_text(), 200_000);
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
    let expected_status = expected_status.to_owned();
    let refund_scope = context.refund_scope.clone();
    let response_for_refund = response.clone();
    let transaction_status = context.transaction.status.clone();
    let expected_settled = context.pre_settled_amount_lyd.clone();

    let (replayed, event_id, deliveries) = context
        .state
        .db
        .transaction_async(move |connection| {
            if refund_scope.is_some() {
                crate::refunds::lock_transaction_for_refund(connection, &tx_id)?;
            }
            if let Some(scope) = &refund_scope {
                if let Some(stored) = scope.replay(connection)? {
                    return Ok((Some(stored), None, Vec::new()));
                }
            }
            apply_patch_conn(
                connection,
                &tx_id,
                Some(expected_status.as_str()),
                expected_settled.as_deref(),
                &patch_owned,
            )?;
            apply_account_effect_conn(connection, &today, &tx_id, &effect)?;
            persist_completed_refund(
                connection,
                refund_scope.as_ref(),
                &response_for_refund,
                &transaction_status,
            )?;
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
            Ok((None, event_id, prepared_deliveries))
        })
        .await?;

    if let Some(stored) = replayed {
        return stored_refund_response(stored);
    }
    if !deliveries.is_empty() {
        context.state.webhooks.finalize_dispatch(&deliveries);
    }
    broadcast_rail_event(context, &response, event_id, duration_ms);
    Ok(response)
}

// Core sends the pinned route cost in transaction currency. Standalone simulator
// clients have no route model and retain the zero-fee default.
fn gateway_fee(header: Option<&str>) -> ApiResult<String> {
    let value = header.unwrap_or("0.0000");
    if let Some((whole, fraction)) = value.split_once('.') {
        if (1..=14).contains(&whole.len())
            && fraction.len() == 4
            && whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Ok(value.to_owned());
        }
    }
    Err(ApiError::new(
        400,
        "INVALID_GATEWAY_FEE",
        "Expected a non-negative four-decimal gateway fee",
    ))
}

#[allow(clippy::too_many_arguments)]
fn build_new_transaction(
    config: &crate::config::Config,
    request: &RailRequest,
    descriptor: &'static RailDescriptor,
    contract: &'static ProviderContract,
    reference: &str,
    scenario: &Scenario,
    execution_plane: &str,
    collection_mode: &str,
    currency: &str,
) -> ApiResult<Transaction> {
    let Some(wire) = deep_find(&request.body, AMOUNT_KEYS, 0) else {
        return Err(ApiError::new(400, "AMOUNT_INVALID", "amount is required"));
    };
    let micros = contracts::validate_amount(contract, &wire)?;
    let (requested_wire, normalized_lyd, _scale) =
        contracts::normalize_wire_amount(contract, &wire);
    if normalized_lyd != lyd(micros) {
        // Keep the profile precision normalization authoritative for stored ledger amounts.
    }
    let normalized_lyd = lyd(micros);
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
        .or_else(|| request.header("x-pg-plane"))
        .map(str::to_owned)
        .or_else(|| deep_find(&request.body, &["env", "environment"], 0));
    let env: String = match environment {
        Some(value) if value.to_ascii_uppercase().contains("LIVE") => "LIVE".to_owned(),
        Some(_) => "SANDBOX".to_owned(),
        None => execution_plane.to_owned(),
    };
    let currency = if currency.trim().is_empty() {
        contract.amount.default_currency.to_owned()
    } else {
        currency.trim().to_ascii_uppercase()
    };
    if !contract
        .amount
        .supported_currencies
        .iter()
        .any(|allowed| *allowed == currency)
    {
        return Err(ApiError::new(
            400,
            "UNSUPPORTED_CURRENCY",
            format!("Currency '{currency}' is not supported by this provider"),
        ));
    }
    let stamp = AppState::now_ms();
    let suffix = uuid_v7();
    // UUIDv7 starts with the millisecond timestamp, so hashing only byte 0 collides for
    // concurrent transactions created in the same millisecond. Use random tail hex instead.
    let compact_suffix: String = suffix.chars().filter(|ch| *ch != '-').collect();
    let random_tail = &compact_suffix[compact_suffix.len().saturating_sub(8)..];
    let provider_reference = format!(
        "FK-{}-{stamp}-{random_tail}",
        descriptor
            .rail_code
            .to_ascii_uppercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>(),
    );
    // Use the random UUIDv7 tail, never the timestamp-prefixed leading characters: several
    // payments in the same millisecond would otherwise receive identical network references.
    let compact_suffix: String = suffix.chars().filter(|ch| *ch != '-').collect();
    let random_tail = &compact_suffix[compact_suffix.len().saturating_sub(12)..];
    let network_reference =
        if ["moamalat", "ly_pay", "onepay", "mpgs"].contains(&descriptor.rail_code) {
            Some(format!("NET-{}", random_tail.to_ascii_uppercase()))
        } else {
            None
        };
    let collection_mode = if collection_mode.trim().is_empty() {
        contract
            .descriptor_collection_modes
            .first()
            .or_else(|| contract.collection_modes.first())
            .copied()
            .unwrap_or("OTP_PULL")
            .to_owned()
    } else {
        collection_mode.trim().to_ascii_uppercase()
    };
    let transaction = Transaction {
        id: uuid_v7(),
        gateway_code: descriptor.gateway_code.to_owned(),
        rail_code: descriptor.rail_code.to_owned(),
        execution_plane: execution_plane.to_owned(),
        env: env.clone(),
        our_reference: reference.to_owned(),
        provider_reference,
        network_reference,
        idempotency_key: request.header("idempotency-key").map(str::to_owned),
        requested_amount_wire: requested_wire,
        normalized_amount_lyd: normalized_lyd,
        settled_amount_lyd: None,
        gateway_fee_lyd: gateway_fee(request.header("x-pg-gateway-fee"))?,
        currency,
        collection_mode,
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

#[derive(Debug, Clone)]
enum AccountEffect {
    None,
    Capture { settled: Option<String> },
    Release,
    Refund { amount: String },
}

fn patch_value<'a>(patch: &'a [(&str, Value)], column: &str) -> Option<&'a Value> {
    patch
        .iter()
        .rev()
        .find(|(name, _)| *name == column)
        .map(|(_, value)| value)
}

fn account_effect_for_transition(
    transaction: &Transaction,
    previous_settled: Option<&str>,
    outcome_status: &str,
    patch: &[(&str, Value)],
) -> AccountEffect {
    let status = outcome_status.to_ascii_uppercase();
    match status.as_str() {
        "PAID" | "SUCCEEDED" | "CAPTURED" => {
            let settled = patch_value(patch, "settled_amount_lyd")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| transaction.normalized_amount_lyd.clone());
            AccountEffect::Capture {
                settled: Some(settled),
            }
        }
        "REFUNDED" | "PARTIALLY_REFUNDED" | "CHARGEBACK_REVERSED" | "REVERSED" => {
            let old_remaining = previous_settled
                .map(str::to_owned)
                .or_else(|| transaction.settled_amount_lyd.clone())
                .unwrap_or_else(|| transaction.normalized_amount_lyd.clone());
            let new_remaining = patch_value(patch, "settled_amount_lyd")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    if matches!(
                        status.as_str(),
                        "REFUNDED" | "CHARGEBACK_REVERSED" | "REVERSED"
                    ) {
                        "0.0000".to_owned()
                    } else {
                        old_remaining.clone()
                    }
                });
            let old_micros = micros(&old_remaining);
            let new_micros = micros(&new_remaining);
            let amount = if new_micros < old_micros {
                old_micros - new_micros
            } else if matches!(
                status.as_str(),
                "REFUNDED" | "CHARGEBACK_REVERSED" | "REVERSED"
            ) {
                old_micros
            } else {
                0
            };
            if amount > 0 {
                AccountEffect::Refund {
                    amount: lyd(amount),
                }
            } else {
                AccountEffect::None
            }
        }
        "FAILED" | "CANCELLED" | "VOIDED" | "EXPIRED" | "DECLINED" => AccountEffect::Release,
        _ => AccountEffect::None,
    }
}

fn apply_account_effect_conn(
    connection: &crate::sql_compat::Connection,
    today: &str,
    transaction_id: &str,
    effect: &AccountEffect,
) -> ApiResult<()> {
    match effect {
        AccountEffect::None => Ok(()),
        AccountEffect::Capture { settled } => {
            let captured =
                capture_hold_conn(connection, today, transaction_id, settled.as_deref())?;
            if captured.is_none() {
                return Err(ApiError::new(
                    409,
                    "CAPTURE_HOLD_NOT_ACTIVE",
                    "Capture requires an active held test-customer account hold",
                ));
            }
            Ok(())
        }
        AccountEffect::Release => {
            let _ = release_hold_conn(connection, transaction_id, "Payment failed or cancelled")?;
            Ok(())
        }
        AccountEffect::Refund { amount } => {
            let _ = refund_transaction_conn(
                connection,
                transaction_id,
                Some(amount.as_str()),
                "Refund returned to the test customer account",
            )?;
            Ok(())
        }
    }
}

#[allow(clippy::large_enum_variant)]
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
        otp_failures: u32,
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
    webhook_signing_key_id: Option<String>,
) -> RailContext<'a> {
    let pre_settled_amount_lyd = transaction.settled_amount_lyd.clone();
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
        webhook_extra: Map::new(),
        webhook_signing_key_id,
        pre_settled_amount_lyd,
        otp_failures: 0,
        fault,
        started_at,
        refund_scope: None,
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
        Handler::Reversal => Some(reversal(context)),
        Handler::Cancel => Some(cancel(context)),
        Handler::ReceiptSubmit => Some(receipt_submit(context)),
        Handler::PushSubmit | Handler::QrSubmit => Some(async_confirm_or_inquiry(context)),
        Handler::Void => Some(void_operation(context)),
        Handler::Capture => Some(capture_operation(context)),
        Handler::AsyncConfirm => Some(async_confirm(context)),
        Handler::Token => Some(RailAction {
            response: token_response(context.descriptor),
            patch: Vec::new(),
            webhook_event: None,
        }),
        Handler::LedgerExport
        | Handler::Statement
        | Handler::CredentialCheck
        | Handler::PreInitiate => None,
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
    let execution_plane =
        crate::plane::resolve_provider_plane(state, &request.headers, &request.body)?;
    // The gateway environment base URL (`<origin>/rails/<gateway>`) is what the
    // credential/route-health probe GETs. It is not a payment endpoint, but a 200 here
    // proves the emulated gateway is reachable; health is deliberately unauthenticated so a
    // route-health probe does not record a 401 while provider auth is enabled.
    if is_gateway_health_request(&request.method, &request.path) {
        return Ok(RailResponse::json(
            200,
            json!({
                "status": "ok",
                "gateway": descriptor.gateway_code,
                "railCode": descriptor.rail_code,
                "collectionModes": descriptor.collection_modes,
                "executionPlane": execution_plane,
                "storeMode": state.config.store_mode,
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
    let route = match_route(table, &codes, &request.method, &request.path)
        .or_else(|| {
            match_route(
                table,
                &codes,
                &request.method,
                request.path.trim_end_matches('/'),
            )
        })
        .or_else(|| match_generic_route(&request.method, &request.path));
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
    // Token endpoints authenticate the client credentials in the request itself; they must not
    // require an already-issued bearer token (that would be circular).
    if matches!(route.handler, Handler::Token) {
        return token_endpoint_direct(state, request, descriptor, &execution_plane).await;
    }
    let contract = provider_contract(descriptor);
    let auth_ctx = crate::provider_auth::ProviderAuthRequest {
        headers: &request.headers,
        method: &request.method,
        path: &request.path,
        query: &request.query,
        body: &request.body,
        raw_body: &request.raw_body,
    };
    let authenticated_provider = crate::provider_auth::authenticate_provider_request_http(
        state,
        &request.gateway_code,
        &execution_plane,
        &auth_ctx,
    )?;
    let provider_merchant_scope = authenticated_provider
        .as_ref()
        .and_then(|provider| provider.merchant_id.clone());
    // Endpoints that do not operate on a single transaction (ledger export, statements) are
    // served directly; they must not fabricate transaction rows.
    match route.handler {
        Handler::CredentialCheck => {
            return Ok(credential_check_response(
                descriptor,
                &execution_plane,
                authenticated_provider.as_ref(),
            ))
        }
        Handler::PreInitiate => {
            return pre_initiate_response(descriptor, contract, request, &execution_plane, &params)
        }
        Handler::Statement => {
            return statement_direct(
                state,
                request,
                descriptor.gateway_code,
                &execution_plane,
                provider_merchant_scope.as_deref(),
            )
            .await
        }
        Handler::LedgerExport => {
            return ledger_export_direct(
                state,
                request,
                descriptor.gateway_code,
                &execution_plane,
                provider_merchant_scope.as_deref(),
            )
            .await
        }
        _ => {}
    }
    let scenario = {
        let db = state.db.clone();
        let rail_code = descriptor.rail_code.to_owned();
        let plane_for_scenario = execution_plane.clone();
        ntex::rt::spawn_blocking(move || {
            get_scenario_cached_in_plane(&db, &rail_code, &plane_for_scenario)
        })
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
    let query_reference = [
        "reference",
        "ref",
        "id",
        "uuid",
        "our_reference",
        "merchantRef",
    ]
    .iter()
    .find_map(|key| request.query.get(*key))
    .map(|value| value.trim().to_owned())
    .filter(|value| !value.is_empty());
    let path_reference_for_validation = path_reference.clone();
    let reference = path_reference
        .clone()
        .or(query_reference)
        .unwrap_or_else(|| extract_reference(&request.body, request));
    let route_handler = route.handler;
    let is_initiate = matches!(
        route_handler,
        Handler::OtpInitiate | Handler::AsyncInitiate | Handler::RedirectInitiate
    );
    let endpoint_spec = contracts::endpoint_for_path(contract, &request.method, &request.path);
    if let Some(endpoint) = endpoint_spec {
        validate_provider_request(
            contract,
            endpoint,
            request,
            path_reference_for_validation.as_deref(),
            &reference,
        )?;
    }
    let collection_mode = if is_initiate {
        resolve_collection_mode(contract, request, &request.path)?
    } else {
        String::new()
    };
    let currency = if is_initiate {
        deep_find(&request.body, &["currency", "Currency"], 0)
            .unwrap_or_else(|| contract.amount.default_currency.to_owned())
            .trim()
            .to_ascii_uppercase()
    } else {
        String::new()
    };
    if is_initiate && state.tx_store.is_none() {
        if let Some(merchant_id) = request
            .header("x-pg-merchant-id")
            .or_else(|| request.header("x-merchant-id"))
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if !state.db.is_merchant_seeded(&execution_plane, merchant_id) {
                let db = state.db.clone();
                let merchant_id = merchant_id.to_owned();
                let plane_for_presets = execution_plane.clone();
                ntex::rt::spawn_blocking(move || {
                    ensure_merchant_presets_in_plane(&db, &merchant_id, &plane_for_presets)
                })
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
    let skip_events = should_skip_step_events(state);
    let audit = precompute_request_audit(request, skip_events);

    // For non-initiate requests (OtpConfirm, AsyncConfirm, Inquiry, etc.), look up the
    // transaction on `tx_store` (when enabled) or `read_pool` first so fault evaluation,
    // handler logic, webhook HMAC signing/JSON serialization, and header redaction all run
    // outside the writer lock.
    let existing_tx = if !is_initiate {
        let found = if let Some(store) = &state.tx_store {
            if let Some(tx) =
                store.get_by_reference(descriptor.gateway_code, &execution_plane, &reference)
            {
                Some(tx)
            } else {
                let gateway_code = descriptor.gateway_code;
                let ref_lookup = reference.clone();
                let plane_lookup = execution_plane.clone();
                state
                    .db
                    .read_async(move |connection| {
                        find_transaction_by_reference_in_plane_conn(
                            connection,
                            gateway_code,
                            &ref_lookup,
                            &plane_lookup,
                        )
                    })
                    .await?
            }
        } else {
            let gateway_code = descriptor.gateway_code;
            let ref_lookup = reference.clone();
            let plane_lookup = execution_plane.clone();
            state
                .db
                .read_async(move |connection| {
                    find_transaction_by_reference_in_plane_conn(
                        connection,
                        gateway_code,
                        &ref_lookup,
                        &plane_lookup,
                    )
                })
                .await?
        };
        let tx = found.ok_or_else(|| {
            ApiError::new(
                404,
                "UNKNOWN_REFERENCE",
                format!(
                    "No Fake Rails transaction found for reference '{}'",
                    reference
                ),
            )
        })?;
        enforce_provider_merchant_scope(&tx, provider_merchant_scope.as_deref())?;
        // Durable refund replay is checked before lifecycle validation so a retry after a full
        // refund reaches the stored success response even though the transaction is terminal.
        if matches!(route_handler, Handler::Refund) {
            let identity = refund_request_identity(request)?;
            if let Some(store) = &state.tx_store {
                let mut guard = store.lock_refund_mutation()?;
                if let Some(stored) = crate::tx_store::replay_refund_in(
                    &mut guard,
                    &tx.execution_plane,
                    descriptor.gateway_code,
                    &tx.id,
                    &identity,
                )? {
                    return stored_refund_response(stored);
                }
            } else {
                let stored = state.db.with(|connection| {
                    crate::refunds::replay_or_conflict_conn(
                        connection,
                        &tx.execution_plane,
                        descriptor.gateway_code,
                        &tx.id,
                        &identity,
                    )
                })?;
                if let Some(stored) = stored {
                    return stored_refund_response(stored);
                }
            }
        }
        if let Some(operation) = handler_operation(route_handler) {
            let allow_inquiry_fallback = matches!(
                route_handler,
                Handler::ReceiptSubmit | Handler::PushSubmit | Handler::QrSubmit
            );
            if let Err(error) = crate::lifecycle::validate_operation(&tx.status, operation) {
                if !(allow_inquiry_fallback && !crate::lifecycle::is_open_status(&tx.status)) {
                    return Err(error);
                }
            }
        }
        Some(tx)
    } else {
        None
    };

    let prior_otp_failures = if !is_initiate {
        otp_failure_count(state, descriptor.gateway_code, &execution_plane, &reference).await
    } else {
        0
    };
    let step = if let Some(tx) = existing_tx {
        let pinned = (
            tx.assigned_fail_phase.as_deref().and_then(FailPhase::parse),
            tx.assigned_failure_mode
                .as_deref()
                .and_then(FailureMode::parse),
        );
        let fault = if fault_state_allowed(route_handler, &tx.status) {
            evaluate(
                &request.body,
                &request.raw_body,
                &scenario,
                route_phase,
                Some(pinned),
            )
        } else {
            None
        };
        let webhook_signing_key_id = crate::provider_auth::resolve_signing_key_id_db(
            &state.db,
            &tx.gateway_code,
            &tx.rail_code,
            &tx.execution_plane,
            tx.merchant_id.as_deref(),
        )
        .ok()
        .flatten();
        let mut context = build_rail_context(
            state,
            request,
            descriptor,
            scenario.clone(),
            tx,
            route_phase,
            fault,
            started_at,
            webhook_signing_key_id,
        );
        context.otp_failures = prior_otp_failures;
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
                otp_failures: context.otp_failures,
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
                    let response_body_raw =
                        crate::redact::redact_and_truncate(&decision.body_text(), 200_000);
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
                let expected_status = context.transaction.status.clone();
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
                        let mut refund_guard = if context.refund_scope.is_some() {
                            Some(store.lock_refund_mutation()?)
                        } else {
                            None
                        };
                        let replayed = match (context.refund_scope.as_ref(), refund_guard.as_mut())
                        {
                            (Some(scope), Some(guard)) => crate::tx_store::replay_refund_in(
                                guard,
                                &scope.execution_plane,
                                &scope.gateway_code,
                                &scope.transaction_id,
                                &scope.request,
                            )?,
                            _ => None,
                        };
                        let replay_detected = replayed.is_some();
                        let response = if let Some(stored) = replayed {
                            stored_refund_response(stored)?
                        } else {
                            if let (Some(scope), Some(guard)) =
                                (context.refund_scope.as_ref(), refund_guard.as_mut())
                            {
                                crate::tx_store::ensure_refund_capacity(guard, scope)?;
                            }
                            let effect = account_effect_for_transition(
                                &context.transaction,
                                context.pre_settled_amount_lyd.as_deref(),
                                &outcome_status,
                                &patch,
                            );
                            if !patch.is_empty() {
                                store.apply_patch_checked(
                                    &context.transaction.gateway_code,
                                    &context.transaction.execution_plane,
                                    &context.transaction.our_reference,
                                    Some(expected_status.as_str()),
                                    context.pre_settled_amount_lyd.as_deref(),
                                    &patch,
                                )?;
                            }
                            match &effect {
                                AccountEffect::Capture { .. } => store.apply_account_outcome(
                                    &today,
                                    &context.transaction.id,
                                    "PAID",
                                ),
                                AccountEffect::Release => store.apply_account_outcome(
                                    &today,
                                    &context.transaction.id,
                                    "FAILED",
                                ),
                                AccountEffect::Refund { amount } => {
                                    store.apply_account_refund(&context.transaction.id, amount)
                                }
                                AccountEffect::None => {}
                            }
                            if let (Some(scope), Some(guard)) =
                                (context.refund_scope.as_ref(), refund_guard.as_mut())
                            {
                                if response.status == 200 {
                                    if let Some(provider_ref) = response
                                        .body
                                        .get("provider_refund_ref")
                                        .and_then(Value::as_str)
                                    {
                                        let stored = StoredRefund {
                                            request_hash: scope.request.request_hash.clone(),
                                            response_status: i64::from(response.status),
                                            response_json: response.body_text(),
                                            provider_refund_ref: provider_ref.to_owned(),
                                        };
                                        crate::tx_store::persist_refund_in(guard, scope, stored)?;
                                    }
                                }
                            }
                            response
                        };
                        CoalescedStep::Done {
                            transaction: context.transaction,
                            fault: context.fault,
                            response,
                            event_id: None,
                            deliveries: if replay_detected {
                                Vec::new()
                            } else {
                                prepared_deliveries
                            },
                            duration_ms,
                        }
                    } else {
                        let response_status = Some(i64::from(response.status));
                        let response_body_raw: String = if skip_events {
                            String::new()
                        } else {
                            crate::redact::redact_and_truncate(&response.body_text(), 200_000)
                        };
                        let tx_id = context.transaction.id.clone();
                        let expected_status = expected_status.clone();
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
                        let effect = account_effect_for_transition(
                            &context.transaction,
                            context.pre_settled_amount_lyd.as_deref(),
                            &outcome_status,
                            &patch,
                        );
                        let refund_scope = context.refund_scope.clone();
                        let response_for_refund = response.clone();
                        let transaction_status = context.transaction.status.clone();
                        let expected_settled = context.pre_settled_amount_lyd.clone();
                        let (replayed, event_id, deliveries) = state
                            .db
                            .transaction_async(move |connection| {
                                if refund_scope.is_some() {
                                    crate::refunds::lock_transaction_for_refund(
                                        connection, &tx_id,
                                    )?;
                                }
                                if let Some(scope) = &refund_scope {
                                    if let Some(stored) = scope.replay(connection)? {
                                        return Ok((Some(stored), None, Vec::new()));
                                    }
                                }
                                apply_patch_conn(
                                    connection,
                                    &tx_id,
                                    Some(expected_status.as_str()),
                                    expected_settled.as_deref(),
                                    &patch,
                                )?;
                                apply_account_effect_conn(connection, &today, &tx_id, &effect)?;
                                persist_completed_refund(
                                    connection,
                                    refund_scope.as_ref(),
                                    &response_for_refund,
                                    &transaction_status,
                                )?;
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
                                Ok((None, event_id, prepared_deliveries))
                            })
                            .await?;
                        let response = match replayed {
                            Some(stored) => stored_refund_response(stored)?,
                            None => response,
                        };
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
                        otp_failures: context.otp_failures,
                    }
                }
            }
        }
    } else if let Some(store) = &state.tx_store {
        let mut tx =
            match store.get_by_reference(descriptor.gateway_code, &execution_plane, &reference) {
                Some(existing) => {
                    if is_initiate {
                        crate::lifecycle::validate_operation(
                            &existing.status,
                            crate::lifecycle::Operation::Initiate,
                        )?;
                    }
                    existing
                }
                None => build_new_transaction(
                    &state.config,
                    request,
                    descriptor,
                    contract,
                    &reference,
                    &scenario,
                    &execution_plane,
                    &collection_mode,
                    &currency,
                )?,
            };
        enforce_provider_merchant_scope(&tx, provider_merchant_scope.as_deref())?;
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
                    currency: Some(tx.currency.as_str()),
                    execution_plane: Some(tx.execution_plane.as_str()),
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
        let fault = if fault_state_allowed(route_handler, &tx.status) {
            evaluate(
                &request.body,
                &request.raw_body,
                &scenario,
                route_phase,
                Some(pinned),
            )
        } else {
            None
        };
        let webhook_signing_key_id = crate::provider_auth::resolve_signing_key_id_db(
            &state.db,
            &tx.gateway_code,
            &tx.rail_code,
            &tx.execution_plane,
            tx.merchant_id.as_deref(),
        )
        .ok()
        .flatten();
        let mut context = build_rail_context(
            state,
            request,
            descriptor,
            scenario.clone(),
            tx,
            route_phase,
            fault,
            started_at,
            webhook_signing_key_id,
        );
        context.otp_failures = prior_otp_failures;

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
                    otp_failures: context.otp_failures,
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
                                &context.transaction.execution_plane,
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
                            otp_failures: context.otp_failures,
                        }
                    }
                }
            }
        }
    } else {
        let state_owned = state.clone();
        let request_owned = request.clone();
        let scenario_for_tx = scenario.clone();
        let plane_for_tx = execution_plane.clone();
        let provider_scope_for_tx = provider_merchant_scope.clone();
        state
            .db
            .transaction_async(move |connection| {
                let mut tx = match find_transaction_by_reference_in_plane_conn(
                    connection,
                    descriptor.gateway_code,
                    &reference,
                    &plane_for_tx,
                )? {
                    Some(existing) => {
                        if is_initiate {
                            crate::lifecycle::validate_operation(
                                &existing.status,
                                crate::lifecycle::Operation::Initiate,
                            )?;
                        }
                        existing
                    }
                    None => {
                        if !is_initiate {
                            return Err(ApiError::new(
                                404,
                                "UNKNOWN_REFERENCE",
                                "No Fake Rails transaction found for reference",
                            ));
                        }
                        let created = build_new_transaction(
                            &state_owned.config,
                            &request_owned,
                            descriptor,
                            contract,
                            &reference,
                            &scenario_for_tx,
                            &plane_for_tx,
                            &collection_mode,
                            &currency,
                        )?;
                        insert_transaction_conn(connection, &created)?;
                        created
                    }
                };
                enforce_provider_merchant_scope(&tx, provider_scope_for_tx.as_deref())?;
                if !is_initiate {
                    // Serialize concurrent mutations for this transaction row across PostgreSQL
                    // writer connections, then re-read the row at READ COMMITTED after the lock
                    // so a raced mutation is observed before handler validation and the status CAS.
                    crate::refunds::lock_transaction_for_refund(connection, &tx.id)?;
                    if let Some(refreshed) = find_transaction_by_reference_in_plane_conn(
                        connection,
                        descriptor.gateway_code,
                        &reference,
                        &plane_for_tx,
                    )? {
                        tx = refreshed;
                    }
                    if matches!(route_handler, Handler::Refund) {
                        let identity = refund_request_identity(&request_owned)?;
                        if let Some(stored) = crate::refunds::replay_or_conflict_conn(
                            connection,
                            &plane_for_tx,
                            descriptor.gateway_code,
                            &tx.id,
                            &identity,
                        )? {
                            let response = stored_refund_response(stored)?;
                            return Ok(CoalescedStep::Done {
                                transaction: tx,
                                fault: None,
                                response,
                                event_id: None,
                                deliveries: Vec::new(),
                                duration_ms: started_at.elapsed().as_millis() as i64,
                            });
                        }
                    }
                }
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
                            currency: Some(tx.currency.as_str()),
                            execution_plane: Some(tx.execution_plane.as_str()),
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
                let fault = if fault_state_allowed(route_handler, &tx.status) {
                    evaluate(
                        &request_owned.body,
                        &request_owned.raw_body,
                        &scenario_for_tx,
                        route_phase,
                        Some(pinned),
                    )
                } else {
                    None
                };
                let webhook_signing_key_id = crate::provider_auth::resolve_signing_key_id_conn(
                    connection,
                    &tx.gateway_code,
                    &tx.rail_code,
                    &tx.execution_plane,
                    tx.merchant_id.as_deref(),
                )
                .ok()
                .flatten();
                let mut context = build_rail_context(
                    &state_owned,
                    &request_owned,
                    descriptor,
                    scenario_for_tx.clone(),
                    tx,
                    route_phase,
                    fault,
                    started_at,
                    webhook_signing_key_id,
                );
                context.otp_failures = prior_otp_failures;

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
                        otp_failures: context.otp_failures,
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

                let expected_status = context.transaction.status.clone();
                if let Some(decision) = context.fault.clone() {
                    if let Some(action) = finalize_fault(&mut context, &decision) {
                        let (response, event_id, deliveries) = commit_action_conn(
                            connection,
                            &context,
                            &audit,
                            action,
                            &expected_status,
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
                        otp_failures: context.otp_failures,
                    });
                };
                let (response, event_id, deliveries) = commit_action_conn(
                    connection,
                    &context,
                    &audit,
                    action,
                    &expected_status,
                    &today,
                    duration_ms,
                )?;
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
                let webhook_signing_key_id = crate::provider_auth::resolve_signing_key_id_db(
                    &state.db,
                    &transaction.gateway_code,
                    &transaction.rail_code,
                    &transaction.execution_plane,
                    transaction.merchant_id.as_deref(),
                )
                .ok()
                .flatten();
                let context = build_rail_context(
                    state,
                    request,
                    descriptor,
                    scenario,
                    transaction,
                    route.phase,
                    fault,
                    started_at,
                    webhook_signing_key_id,
                );
                broadcast_rail_event(&context, &response, event_id, duration_ms);
            }
            Ok(response)
        }
        CoalescedStep::ContinueAsync {
            transaction,
            fault,
            delay,
            otp_failures,
        } => {
            let webhook_signing_key_id = crate::provider_auth::resolve_signing_key_id_db(
                &state.db,
                &transaction.gateway_code,
                &transaction.rail_code,
                &transaction.execution_plane,
                transaction.merchant_id.as_deref(),
            )
            .ok()
            .flatten();
            let mut context = build_rail_context(
                state,
                request,
                descriptor,
                scenario,
                transaction,
                route.phase,
                fault,
                started_at,
                webhook_signing_key_id,
            );
            context.otp_failures = otp_failures;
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
            let expected_status = context.transaction.status.clone();
            if let Some(decision) = context.fault.clone() {
                if let Some(action) = finalize_fault(&mut context, &decision) {
                    return commit_rail_outcome(&context, action, &expected_status).await;
                }
            }

            let action = match run_pure_handler(route.handler, &mut context) {
                Some(action) => action,
                None => {
                    return Err(ApiError::new(
                        500,
                        "INTERNAL_STATE",
                        "non-transaction provider endpoint reached the transaction flow",
                    ))
                }
            };
            commit_rail_outcome(&context, action, &expected_status).await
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

fn otp_required_response(context: &RailContext<'_>) -> RailAction {
    RailAction {
        response: RailResponse::json(
            400,
            json!({
                "code": "OTP_REQUIRED",
                "error": "OTP_REQUIRED",
                "message": "An OTP is required to confirm this transaction",
                "reference": context.reference,
                "status": "AWAITING_CUSTOMER",
                "success": false,
            }),
        ),
        patch: Vec::new(),
        webhook_event: None,
    }
}

fn explicit_action(context: &RailContext<'_>) -> Option<String> {
    deep_find(&context.body, &["action", "Action"], 0)
        .map(|value| value.trim().to_ascii_uppercase())
}

fn decline_action(context: &mut RailContext<'_>) -> RailAction {
    context.transaction.status = "FAILED".to_owned();
    context.transaction.settled_amount_lyd = None;
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "our_reference": context.transaction.our_reference,
                "provider_reference": context.transaction.provider_reference,
                "transaction_id": context.transaction.provider_reference,
                "status": "FAILED",
                "success": false,
                "error": "DECLINED",
                "error_code": "DECLINED",
                "message": "Payment declined by the customer",
                "amount": context.transaction.normalized_amount_lyd,
                "currency": context.transaction.currency,
                "env": context.transaction.env,
                "environment": context.transaction.env,
                "ActionCode": "05",
            }),
        ),
        patch: vec![
            ("status", json!("FAILED")),
            ("settled_amount_lyd", Value::Null),
        ],
        webhook_event: Some("payment.failed"),
    }
}

fn otp_attempt_cap() -> u32 {
    3
}

fn confirm_payment(context: &mut RailContext<'_>, allow_terminal_inquiry: bool) -> RailAction {
    let current_status = context.transaction.status.to_ascii_uppercase();
    if allow_terminal_inquiry && !crate::lifecycle::is_open_status(&current_status) {
        return RailAction {
            response: inquiry(context),
            patch: Vec::new(),
            webhook_event: None,
        };
    }
    if explicit_action(context).as_deref() == Some("DECLINE") {
        return decline_action(context);
    }
    let mode = context.transaction.collection_mode.to_ascii_uppercase();
    let otp_required = matches!(mode.as_str(), "OTP_PULL" | "HYBRID")
        && context.transaction.expected_otp.is_some();
    if otp_required {
        let Some(expected) = context.transaction.expected_otp.clone() else {
            unreachable!();
        };
        let Some(provided) = extract_otp(&context.body) else {
            return otp_required_response(context);
        };
        if provided != expected {
            let attempts = context.otp_failures.saturating_add(1);
            if attempts >= otp_attempt_cap() {
                context.transaction.status = "FAILED".to_owned();
                context.transaction.settled_amount_lyd = None;
                return RailAction {
                    response: RailResponse::json(
                        409,
                        json!({
                            "code": "OTP_ATTEMPTS_EXCEEDED",
                            "error": "OTP_ATTEMPTS_EXCEEDED",
                            "message": "Maximum OTP attempts reached; the payment is declined",
                            "reference": context.reference,
                            "provider_reference": context.transaction.provider_reference,
                            "status": "FAILED",
                            "success": false,
                            "amount": context.transaction.normalized_amount_lyd,
                            "currency": context.transaction.currency,
                        }),
                    ),
                    patch: vec![
                        ("status", json!("FAILED")),
                        ("settled_amount_lyd", Value::Null),
                    ],
                    webhook_event: Some("payment.failed"),
                };
            }
            context.transaction.status = "AWAITING_ACTION".to_owned();
            return RailAction {
                response: RailResponse::json(
                    200,
                    json!({
                        "reference": context.reference,
                        "our_reference": context.transaction.our_reference,
                        "provider_reference": context.transaction.provider_reference,
                        "transaction_id": context.transaction.provider_reference,
                        "status": "AWAITING_CUSTOMER",
                        "success": false,
                        "error": "WRONG_OTP",
                        "error_code": "WRONG_OTP",
                        "message": "The OTP is incorrect",
                        "retryable": true,
                        "attempts_remaining": otp_attempt_cap().saturating_sub(attempts),
                        "amount": context.transaction.normalized_amount_lyd,
                        "currency": context.transaction.currency,
                    }),
                ),
                patch: vec![("status", json!("AWAITING_ACTION"))],
                webhook_event: None,
            };
        }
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
    extra.insert(
        "settled_amount".to_owned(),
        json!(context.transaction.normalized_amount_lyd),
    );
    success_response_action(context, "PAID", extra, Some("payment.paid"))
}

fn otp_confirm(context: &mut RailContext<'_>) -> RailAction {
    confirm_payment(context, false)
}

fn receipt_submit(context: &mut RailContext<'_>) -> RailAction {
    confirm_payment(context, true)
}

fn async_confirm(context: &mut RailContext<'_>) -> RailAction {
    confirm_payment(context, false)
}

fn async_confirm_or_inquiry(context: &mut RailContext<'_>) -> RailAction {
    confirm_payment(context, true)
}

fn async_initiate(context: &mut RailContext<'_>) -> RailAction {
    let base = context.state.config.public_origin();
    let qr_payload = format!(
        "EMVCO|{}|{}|{}|LYD",
        context.descriptor.rail_code,
        context.transaction.provider_reference,
        context.transaction.normalized_amount_lyd
    );
    let deep_link = format!(
        "{base}/hosted/redirect/{}?plane={}",
        context.transaction.id, context.transaction.execution_plane
    );
    context.transaction.qr_payload = Some(qr_payload.clone());
    context.transaction.deep_link_url = Some(deep_link.clone());
    let expires_at = (chrono::Utc::now() + chrono::Duration::minutes(15))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut extra = Map::new();
    extra.insert("qr_code".to_owned(), json!(qr_payload));
    extra.insert("qr_payload".to_owned(), json!(qr_payload));
    extra.insert("deep_link".to_owned(), json!(deep_link));
    extra.insert("deep_link_url".to_owned(), json!(deep_link));
    extra.insert("redirect_url".to_owned(), json!(deep_link));
    extra.insert(
        "push_reference".to_owned(),
        json!(context.transaction.provider_reference),
    );
    extra.insert(
        "pay_code".to_owned(),
        json!(context.transaction.expected_otp),
    );
    extra.insert("expires_at".to_owned(), json!(expires_at));
    extra.insert(
        "otp_length".to_owned(),
        json!(context.descriptor.otp_length),
    );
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
    let redirect_url = format!(
        "{base}/hosted/redirect/{}?plane={}",
        context.transaction.id, context.transaction.execution_plane
    );
    context.transaction.status = "AWAITING_ACTION".to_owned();
    context.transaction.redirect_url = Some(redirect_url.clone());
    let expires_at = (chrono::Utc::now() + chrono::Duration::minutes(15))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "our_reference": context.transaction.our_reference,
                "provider_reference": context.transaction.provider_reference,
                "transaction_id": context.transaction.provider_reference,
                "status": "AWAITING_CUSTOMER",
                "amount": context.transaction.normalized_amount_lyd,
                "currency": context.transaction.currency,
                "env": context.transaction.env,
                "environment": context.transaction.env,
                "redirect_url": redirect_url,
                "session_id": context.transaction.provider_reference,
                "widget_url": redirect_url,
                "return_url": context.transaction.return_url,
                "cancel_url": context.transaction.cancel_url,
                "expires_in_seconds": 900,
                "expires_at": expires_at,
                "otp_length": context.descriptor.otp_length,
                "masked_customer": context.transaction.customer_identifier_masked,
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
    let paid = matches!(
        status.as_str(),
        "PAID" | "SUCCEEDED" | "PARTIALLY_REFUNDED" | "REFUNDED"
    );
    let failed = matches!(
        status.as_str(),
        "FAILED" | "CANCELLED" | "VOIDED" | "EXPIRED" | "CHARGEBACK_REVERSED"
    );
    let wire_status = match status.as_str() {
        "PARTIALLY_REFUNDED" => "PARTIALLY_REFUNDED",
        "REFUNDED" => "REFUNDED",
        "CANCELLED" => "CANCELLED",
        "VOIDED" => "VOIDED",
        "EXPIRED" => "EXPIRED",
        "CHARGEBACK_REVERSED" => "REVERSED",
        _ if paid => "PAID",
        _ if failed => "FAILED",
        _ => "PENDING",
    };
    RailResponse::json(
        200,
        json!({
            "reference": context.reference,
            "our_reference": context.transaction.our_reference,
            "provider_reference": context.transaction.provider_reference,
            "transaction_id": context.transaction.provider_reference,
            "network_reference": context.transaction.network_reference,
            "status": wire_status,
            "result": if paid { "SUCCESS" } else if failed { "FAILED" } else { "PENDING" },
            "payment": { "status": if paid { "Captured" } else if failed { "Declined" } else { "Pending" } },
            "amount": context.transaction.normalized_amount_lyd,
            "settled_amount": context.transaction.settled_amount_lyd,
            "success": paid,
            "bank_reference": context.transaction.provider_reference,
            "currency": context.transaction.currency,
            "env": context.transaction.env,
            "environment": context.transaction.env,
            "execution_plane": context.transaction.execution_plane,
            "ActionCode": if paid { "00" } else if failed { "05" } else { "09" },
        }),
    )
}

fn strict_positive_micros(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.starts_with('+') {
        return None;
    }
    let (whole, fraction) = trimmed.split_once('.').unwrap_or((trimmed, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    if !whole.chars().all(|ch| ch.is_ascii_digit())
        || !fraction.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    if fraction.len() > 4 {
        return None;
    }
    let value = crate::money::parse_scaled(trimmed, 4)?;
    let value = i64::try_from(value).ok()?;
    (value > 0).then_some(value)
}

fn parse_ledger_amount(contract: &'static ProviderContract, raw: &str) -> Option<i64> {
    if contract.amount.wire_format == "INTEGER_MINOR_UNITS"
        && !raw.trim().contains('.')
        && !raw.trim().is_empty()
        && raw.trim().chars().all(|ch| ch.is_ascii_digit())
    {
        let integer: i128 = raw.trim().parse().ok()?;
        let exponent = i128::from(contract.amount.currency_exponent.max(1));
        if exponent == 0 || 10_000 % exponent != 0 {
            return None;
        }
        let value = integer.checked_mul(10_000 / exponent)?;
        let value = i64::try_from(value).ok()?;
        return (value > 0).then_some(value);
    }
    strict_positive_micros(raw)
}

/// Computes the canonical durable refund identity. The core sends `adjustment_id` and the same
/// value in `Idempotency-Key`; either one (when equal) identifies the same logical refund, so a
/// retry that drops one of them still replays the stored response. Conflicting values are
/// rejected rather than silently choosing one.
fn refund_request_identity(request: &RailRequest) -> ApiResult<RefundRequestIdentity> {
    let adjustment = deep_find(&request.body, &["adjustment_id", "adjustmentId"], 0)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let header = request
        .header(crate::idempotency::HEADER)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let value = match (&adjustment, &header) {
        (Some(left), Some(right)) if left != right => {
            return Err(ApiError::new(
                409,
                "IDEMPOTENCY_CONFLICT",
                "adjustment_id and Idempotency-Key disagree for the same refund request",
            ));
        }
        (Some(value), _) | (_, Some(value)) => value.clone(),
        (None, None) => format!("auto-{}", uuid::Uuid::new_v4().simple()),
    };
    let query_material = serde_json::to_string(&request.query).unwrap_or_default();
    let fingerprint_material = format!(
        "{} {} {} {}",
        request.method, request.path, query_material, request.raw_body
    );
    Ok(RefundRequestIdentity::new(
        "refund",
        &value,
        &fingerprint_material,
    ))
}

fn refund(context: &mut RailContext<'_>) -> RailAction {
    // Durable idempotency identity (canonical adjustment_id / Idempotency-Key value) is
    // established before any validation so the commit transaction can always replay an already
    // stored refund response, even when the transaction is now terminal (`NOT_REFUNDABLE`).
    let request_identity = match refund_request_identity(context.request) {
        Ok(identity) => identity,
        Err(error) => {
            return RailAction {
                response: RailResponse::json(
                    error.status,
                    json!({"code": error.code, "message": error.message}),
                ),
                patch: Vec::new(),
                webhook_event: None,
            };
        }
    };
    context.refund_scope = Some(RefundScope {
        transaction_id: context.transaction.id.clone(),
        execution_plane: context.transaction.execution_plane.clone(),
        gateway_code: context.descriptor.gateway_code.to_owned(),
        rail_code: context.descriptor.rail_code.to_owned(),
        our_reference: context.transaction.our_reference.clone(),
        provider_reference: context.transaction.provider_reference.clone(),
        currency: context.transaction.currency.clone(),
        request: request_identity,
    });
    let remaining_str = context
        .pre_settled_amount_lyd
        .clone()
        .or_else(|| context.transaction.settled_amount_lyd.clone())
        .unwrap_or_else(|| context.transaction.normalized_amount_lyd.clone());
    let remaining = micros(&remaining_str);
    if remaining <= 0 {
        return RailAction {
            response: RailResponse::json(
                409,
                json!({
                    "code": "NOT_REFUNDABLE",
                    "reference": context.reference,
                    "status": context.transaction.status,
                    "success": false,
                    "message": "The transaction has nothing left to refund",
                }),
            ),
            patch: Vec::new(),
            webhook_event: None,
        };
    }
    let requested_raw = deep_find(
        &context.body,
        &[
            "refund_amount",
            "refundAmount",
            "amount",
            "Amount",
            "amount_lyd",
            "value",
        ],
        0,
    );
    let contract = provider_contract(context.descriptor);
    let requested = match requested_raw {
        Some(raw) => match parse_ledger_amount(contract, &raw) {
            Some(amount) => amount,
            None => {
                return RailAction {
                    response: RailResponse::json(
                        400,
                        json!({
                            "code": "AMOUNT_INVALID",
                            "message": "Refund amount must be a positive decimal with at most 4 decimals",
                        }),
                    ),
                    patch: Vec::new(),
                    webhook_event: None,
                };
            }
        },
        None => remaining,
    };
    if requested > remaining {
        return RailAction {
            response: RailResponse::json(
                409,
                json!({
                    "code": "REFUND_EXCEEDS_CAPTURED_AMOUNT",
                    "reference": context.reference,
                    "success": false,
                    "message": format!(
                        "Refund {} LYD would exceed the remaining captured amount {} LYD",
                        lyd(requested),
                        lyd(remaining)
                    ),
                    "remaining_amount": lyd(remaining),
                }),
            ),
            patch: Vec::new(),
            webhook_event: None,
        };
    }
    let next_remaining = remaining - requested;
    let status = crate::lifecycle::refund_result_status(next_remaining).to_owned();
    let next_remaining_lyd = lyd(next_remaining);
    let refunded_lyd = lyd(requested);
    // Provider references use the random v4 tail; the durable row + unique constraint guarantee
    // uniqueness across retries, restarts and partial-refund slots.
    let random_suffix = uuid::Uuid::new_v4().simple().to_string();
    let provider_refund_ref = format!(
        "RF-{}-{}",
        context.transaction.provider_reference,
        &random_suffix[..12]
    );
    context.transaction.status = status.clone();
    context.transaction.settled_amount_lyd = Some(next_remaining_lyd.clone());
    context
        .webhook_extra
        .insert("provider_refund_ref".to_owned(), json!(provider_refund_ref));
    context
        .webhook_extra
        .insert("refunded_amount".to_owned(), json!(refunded_lyd));
    context
        .webhook_extra
        .insert("remaining_amount".to_owned(), json!(next_remaining_lyd));
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "provider_reference": context.transaction.provider_reference,
                "transaction_id": context.transaction.provider_reference,
                "provider_refund_ref": provider_refund_ref,
                "status": status,
                "success": true,
                "amount": refunded_lyd,
                "refunded_amount": refunded_lyd,
                "settled_amount": next_remaining_lyd,
                "remaining_amount": next_remaining_lyd,
                "currency": context.transaction.currency,
                "partial": status == "PARTIALLY_REFUNDED",
            }),
        ),
        patch: vec![
            ("status", json!(status)),
            ("settled_amount_lyd", json!(next_remaining_lyd)),
        ],
        webhook_event: Some("payment.refunded"),
    }
}

fn reversal(context: &mut RailContext<'_>) -> RailAction {
    if explicit_action(context).as_deref() == Some("DISPUTE") {
        if crate::lifecycle::is_disputed_status(&context.transaction.status) {
            return RailAction {
                response: RailResponse::json(
                    409,
                    json!({
                        "code": "DISPUTE_ALREADY_OPEN",
                        "message": "A dispute is already open for this payment",
                        "status": "DISPUTED",
                        "success": false,
                    }),
                ),
                patch: Vec::new(),
                webhook_event: None,
            };
        }
        context.transaction.status = "DISPUTED".to_owned();
        return RailAction {
            response: RailResponse::json(
                200,
                json!({
                    "reference": context.reference,
                    "provider_reference": context.transaction.provider_reference,
                    "status": "DISPUTED",
                    "canonical_status": "DISPUTED",
                    "success": true,
                    "amount": context.transaction.settled_amount_lyd.clone().unwrap_or_else(|| context.transaction.normalized_amount_lyd.clone()),
                    "currency": context.transaction.currency,
                }),
            ),
            patch: vec![("status", json!("DISPUTED"))],
            webhook_event: Some("payment.reversed"),
        };
    }
    let previous = context
        .pre_settled_amount_lyd
        .clone()
        .or_else(|| context.transaction.settled_amount_lyd.clone())
        .unwrap_or_else(|| context.transaction.normalized_amount_lyd.clone());
    let previous_micros = micros(&previous);
    if previous_micros <= 0 {
        return RailAction {
            response: RailResponse::json(
                409,
                json!({
                    "code": "NOT_REVERSIBLE",
                    "reference": context.reference,
                    "status": context.transaction.status,
                    "success": false,
                    "message": "The transaction has nothing left to reverse",
                }),
            ),
            patch: Vec::new(),
            webhook_event: None,
        };
    }
    let contract = provider_contract(context.descriptor);
    let requested_raw = deep_find(
        &context.body,
        &["amount", "Amount", "reversal_amount", "reversalAmount"],
        0,
    );
    let requested = match requested_raw {
        Some(raw) => match parse_ledger_amount(contract, &raw) {
            Some(value) if value > 0 => value,
            _ => {
                return RailAction {
                    response: RailResponse::json(
                        400,
                        json!({
                            "code": "AMOUNT_INVALID",
                            "message": "Reversal amount must be a positive decimal with at most 4 decimals",
                        }),
                    ),
                    patch: Vec::new(),
                    webhook_event: None,
                }
            }
        },
        None => previous_micros,
    };
    if requested > previous_micros {
        return RailAction {
            response: RailResponse::json(
                409,
                json!({
                    "code": "REVERSAL_EXCEEDS_CAPTURED_AMOUNT",
                    "reference": context.reference,
                    "status": context.transaction.status,
                    "success": false,
                    "message": format!(
                        "Reversal {} LYD would exceed the remaining captured amount {} LYD",
                        lyd(requested),
                        lyd(previous_micros)
                    ),
                    "remaining_amount": lyd(previous_micros),
                }),
            ),
            patch: Vec::new(),
            webhook_event: None,
        };
    }
    let next_remaining = previous_micros - requested;
    let requested_lyd = lyd(requested);
    let next_remaining_lyd = lyd(next_remaining);
    let partial = next_remaining > 0;
    let status = if partial {
        "PARTIALLY_REFUNDED"
    } else {
        "CHARGEBACK_REVERSED"
    };
    context.transaction.status = status.to_owned();
    context.transaction.settled_amount_lyd = Some(next_remaining_lyd.clone());
    context
        .webhook_extra
        .insert("refunded_amount".to_owned(), json!(requested_lyd));
    context
        .webhook_extra
        .insert("remaining_amount".to_owned(), json!(next_remaining_lyd));
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "provider_reference": context.transaction.provider_reference,
                "transaction_id": context.transaction.provider_reference,
                "status": if partial { "PARTIALLY_REFUNDED" } else { "REVERSED" },
                "canonical_status": status,
                "success": true,
                "amount": requested_lyd,
                "reversed_amount": requested_lyd,
                "remaining_amount": next_remaining_lyd,
                "settled_amount": next_remaining_lyd,
                "partial": partial,
                "currency": context.transaction.currency,
            }),
        ),
        patch: vec![
            ("status", json!(status)),
            ("settled_amount_lyd", json!(next_remaining_lyd)),
        ],
        webhook_event: Some(if partial {
            "payment.refunded"
        } else {
            "payment.reversed"
        }),
    }
}

fn cancel(context: &mut RailContext<'_>) -> RailAction {
    let amount = context.transaction.normalized_amount_lyd.clone();
    context.transaction.status = "CANCELLED".to_owned();
    context.transaction.settled_amount_lyd = None;
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "our_reference": context.transaction.our_reference,
                "provider_reference": context.transaction.provider_reference,
                "transaction_id": context.transaction.provider_reference,
                "status": "CANCELLED",
                "success": true,
                "amount": amount,
                "currency": context.transaction.currency,
                "env": context.transaction.env,
                "environment": context.transaction.env,
            }),
        ),
        patch: vec![
            ("status", json!("CANCELLED")),
            ("settled_amount_lyd", Value::Null),
        ],
        webhook_event: Some("payment.cancelled"),
    }
}

fn void_operation(context: &mut RailContext<'_>) -> RailAction {
    let amount = context.transaction.normalized_amount_lyd.clone();
    context.transaction.status = "VOIDED".to_owned();
    context.transaction.settled_amount_lyd = None;
    RailAction {
        response: RailResponse::json(
            200,
            json!({
                "reference": context.reference,
                "our_reference": context.transaction.our_reference,
                "provider_reference": context.transaction.provider_reference,
                "transaction_id": context.transaction.provider_reference,
                "status": "VOIDED",
                "success": true,
                "amount": amount,
                "currency": context.transaction.currency,
                "env": context.transaction.env,
                "environment": context.transaction.env,
            }),
        ),
        patch: vec![
            ("status", json!("VOIDED")),
            ("settled_amount_lyd", Value::Null),
        ],
        webhook_event: Some("payment.voided"),
    }
}

fn capture_operation(context: &mut RailContext<'_>) -> RailAction {
    if explicit_action(context).as_deref() == Some("DECLINE") {
        return decline_action(context);
    }
    let mode = context.transaction.collection_mode.to_ascii_uppercase();
    let requires_otp = matches!(mode.as_str(), "OTP_PULL" | "HYBRID")
        && context.transaction.expected_otp.is_some()
        && !context
            .transaction
            .status
            .eq_ignore_ascii_case("AUTHORIZED");
    if requires_otp {
        let Some(provided) = extract_otp(&context.body) else {
            return otp_required_response(context);
        };
        let expected = context.transaction.expected_otp.clone().unwrap_or_default();
        if provided != expected {
            return confirm_payment(context, false);
        }
    }
    let held = context
        .transaction
        .held_amount_lyd
        .clone()
        .unwrap_or_else(|| context.transaction.normalized_amount_lyd.clone());
    let capture_amount = deep_find(
        &context.body,
        &["amount", "Amount", "capture_amount", "captureAmount"],
        0,
    );
    let contract = provider_contract(context.descriptor);
    let settled = match capture_amount {
        Some(raw) => match parse_ledger_amount(contract, &raw) {
            Some(value) if value <= micros(&held) => lyd(value),
            Some(_) => {
                return RailAction {
                    response: RailResponse::json(
                        409,
                        json!({
                            "code": "CAPTURE_EXCEEDS_AVAILABLE",
                            "message": "Capture amount exceeds the held amount",
                            "held_amount": held,
                        }),
                    ),
                    patch: Vec::new(),
                    webhook_event: None,
                };
            }
            None => {
                return RailAction {
                    response: RailResponse::json(
                        400,
                        json!({
                            "code": "AMOUNT_INVALID",
                            "message": "Capture amount must be a positive decimal with at most 4 decimals",
                        }),
                    ),
                    patch: Vec::new(),
                    webhook_event: None,
                };
            }
        },
        None => held,
    };
    let mut extra = Map::new();
    extra.insert(
        "transaction_id".to_owned(),
        json!(context.transaction.provider_reference),
    );
    extra.insert("settled_amount".to_owned(), json!(settled));
    extra.insert("amount".to_owned(), json!(settled));
    context.transaction.status = "PAID".to_owned();
    context.transaction.settled_amount_lyd = Some(settled.clone());
    let mut body = context.success_base();
    body.insert("status".to_owned(), json!("PAID"));
    body.insert("success".to_owned(), json!(true));
    body.insert("ActionCode".to_owned(), json!("00"));
    body.insert("settled_amount".to_owned(), json!(settled));
    for (key, value) in extra {
        body.insert(key, value);
    }
    RailAction {
        response: RailResponse::json(200, Value::Object(body)),
        patch: vec![
            ("status", json!("PAID")),
            ("settled_amount_lyd", json!(settled)),
        ],
        webhook_event: Some("payment.paid"),
    }
}

fn token_response(descriptor: &RailDescriptor) -> RailResponse {
    RailResponse::json(
        200,
        json!({
            "access_token": format!("fake-access-{}-{}", descriptor.gateway_code, AppState::now_ms()),
            "token": format!("fake-access-{}-{}", descriptor.gateway_code, AppState::now_ms()),
            "token_type": "Bearer",
            "expires_in": if descriptor.gateway_code == "mypay" { 600 } else { 3600 },
            "scope": "payments",
        }),
    )
}

/// OAuth2 client-credentials token endpoint for TOKEN_ENDPOINT provider profiles.
async fn token_endpoint_direct(
    state: &AppState,
    request: &RailRequest,
    descriptor: &'static RailDescriptor,
    execution_plane: &str,
) -> ApiResult<RailResponse> {
    let contract = provider_contract(descriptor);
    let token_spec = contract
        .auth
        .profiles
        .iter()
        .find(|profile| profile.kind == "TOKEN_ENDPOINT")
        .and_then(|profile| profile.token_endpoint.as_ref());
    let Some(token_spec) = token_spec else {
        return Ok(token_response(descriptor));
    };
    // Legacy/dev compatibility: when provider auth is disabled and no credential exists for this
    // provider/plane, keep the historical unauthenticated fake token behaviour.
    if !state.config.require_provider_auth {
        let provider_credentials =
            crate::provider_auth::list_credentials(&state.db, None, Some(contract.code))?;
        let wildcard_credentials =
            crate::provider_auth::list_credentials(&state.db, None, Some("*"))?;
        if provider_credentials.is_empty() && wildcard_credentials.is_empty() {
            return Ok(token_response(descriptor));
        }
    }
    let body = &request.body;
    let grant_type = body
        .get("grant_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if grant_type != token_spec.grant_type {
        return Err(ApiError::new(
            400,
            "INVALID_REQUEST",
            format!("grant_type must be {}", token_spec.grant_type),
        ));
    }
    let client_id = body
        .get("client_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    let client_secret = body
        .get("client_secret")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(ApiError::new(
            400,
            "INVALID_REQUEST",
            "client_id and client_secret are required",
        ));
    }
    let credential = crate::provider_auth::verify_client_credentials(
        state,
        Some(contract),
        descriptor.gateway_code,
        execution_plane,
        client_id,
        client_secret,
    )?;
    let ttl = if token_spec.default_expires_in_seconds > 0 {
        token_spec.default_expires_in_seconds
    } else {
        3600
    };
    let access_token =
        crate::provider_auth::issue_access_token(&state.config.seeder_token, &credential, ttl);
    let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(ttl))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    Ok(RailResponse::json(
        200,
        json!({
            "access_token": access_token,
            "token": access_token,
            "token_type": token_spec.header_scheme,
            "expires_in": ttl,
            "expires_at": expires_at,
            "scope": "provider:pay provider:refund provider:status",
            "credentialId": credential.id,
        }),
    ))
}

async fn ledger_export_direct(
    state: &AppState,
    request: &RailRequest,
    gateway_code: &str,
    execution_plane: &str,
    merchant_scope: Option<&str>,
) -> ApiResult<RailResponse> {
    let contract = provider_contract(
        resolve_rail(gateway_code)
            .ok_or_else(|| ApiError::new(404, "UNKNOWN_GATEWAY", "Unknown provider"))?,
    );
    let limit = match request.query.get("limit") {
        Some(raw) => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|value| (1..=5000).contains(value))
            .ok_or_else(|| {
                ApiError::new(400, "INVALID_REQUEST", "limit must be between 1 and 5000")
            })?,
        None => 5000,
    };
    let offset = match request.query.get("offset") {
        Some(raw) => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|value| *value >= 0)
            .ok_or_else(|| {
                ApiError::new(
                    400,
                    "INVALID_REQUEST",
                    "offset must be a non-negative integer",
                )
            })?,
        None => 0,
    };
    let reference_filter = request
        .query
        .get("reference")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let reference_echo = reference_filter.clone();
    let db = state.db.clone();
    let gateway = gateway_code.to_owned();
    let plane = execution_plane.to_owned();
    let filter_for_query = reference_filter.clone();
    let merchant_for_query = merchant_scope.map(str::to_owned);
    let (rows, total) = ntex::rt::spawn_blocking(move || -> ApiResult<(Vec<Value>, i64)> {
        let mut clauses = vec![
            "gateway_code = ?".to_owned(),
            "execution_plane = ?".to_owned(),
        ];
        let mut params = vec![crate::db::text(gateway.clone()), crate::db::text(plane.clone())];
        if let Some(merchant) = &merchant_for_query {
            clauses.push("merchant_id = ?".to_owned());
            params.push(crate::db::text(merchant.clone()));
        }
        if let Some(reference) = &filter_for_query {
            clauses.push("(provider_reference LIKE ? OR our_reference LIKE ?)".to_owned());
            let pattern = format!("%{reference}%");
            params.push(crate::db::text(pattern.clone()));
            params.push(crate::db::text(pattern));
        }
        let where_clause = clauses.join(" AND ");
        let total = db
            .query_one_json(
                &format!("SELECT COUNT(*) AS count FROM fake_transactions WHERE {where_clause}"),
                params.clone(),
            )?
            .and_then(|row| row.get("count").and_then(Value::as_i64))
            .unwrap_or(0);
        let mut page_params = params;
        page_params.push(crate::db::int(limit));
        page_params.push(crate::db::int(offset));
        let rows = db.query_json(
            &format!(
                "SELECT provider_reference, our_reference, normalized_amount_lyd, settled_amount_lyd,
                        gateway_fee_lyd, status, currency, created_at
                 FROM fake_transactions WHERE {where_clause}
                 ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?"
            ),
            page_params,
        )?;
        Ok((rows, total))
    })
    .await
    .map_err(|error| {
        ApiError::new(
            500,
            "DB_TASK_JOIN_FAILED",
            format!("ledger export failed: {error}"),
        )
    })??;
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
                "currency": row.get("currency").cloned().unwrap_or(Value::Null),
                "created_at": row.get("created_at").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    Ok(RailResponse::json(
        200,
        json!({
            "gateway": gateway_code,
            "execution_plane": execution_plane,
            "exported_at": now_iso(),
            "currency": contract.amount.default_currency,
            "entries": entries,
            "reference": reference_echo,
            "total_count": total,
            "limit": limit,
            "offset": offset,
        }),
    ))
}

async fn statement_direct(
    state: &AppState,
    request: &RailRequest,
    gateway_code: &str,
    execution_plane: &str,
    merchant_scope: Option<&str>,
) -> ApiResult<RailResponse> {
    let format = request.query.get("format").map(String::as_str);
    let accept = request.header("accept");
    let from = request.query.get("from").map(String::as_str);
    let to = request.query.get("to").map(String::as_str);
    let cursor = request
        .query
        .get("cursor")
        .or_else(|| request.query.get("pageToken"))
        .map(String::as_str);
    let limit = match request
        .query
        .get("limit")
        .or_else(|| request.query.get("pageSize"))
    {
        Some(raw) => Some(raw.trim().parse::<i64>().map_err(|_| {
            ApiError::new(400, "INVALID_REQUEST", "limit/pageSize must be an integer")
        })?),
        None => None,
    };
    let db = state.db.clone();
    let gateway_for_query = gateway_code.to_owned();
    let plane = execution_plane.to_owned();
    let options_from = from.map(str::to_owned);
    let options_to = to.map(str::to_owned);
    let options_format = format.map(str::to_owned);
    let options_accept = accept.map(str::to_owned);
    let options_cursor = cursor.map(str::to_owned);
    let options_merchant = merchant_scope.map(str::to_owned);
    let page = ntex::rt::spawn_blocking(move || {
        crate::statements::gateway_statement_page_in_plane(
            &db,
            &crate::statements::StatementRequestOptions {
                gateway_code: &gateway_for_query,
                execution_plane: &plane,
                merchant_scope: options_merchant.as_deref(),
                from: options_from.as_deref(),
                to: options_to.as_deref(),
                format: options_format.as_deref(),
                accept: options_accept.as_deref(),
                cursor: options_cursor.as_deref(),
                limit,
            },
        )
    })
    .await
    .map_err(|error| {
        ApiError::new(
            500,
            "DB_TASK_JOIN_FAILED",
            format!("statement export failed: {error}"),
        )
    })??;
    let mut rail_response = RailResponse::bytes(200, &page.content_type, page.body.clone());
    rail_response.headers = page.headers.clone();
    rail_response.headers.push((
        "content-disposition".to_owned(),
        format!(
            "attachment; filename=\"{}-statement.{}",
            gateway_code, page.format
        ),
    ));
    Ok(rail_response)
}

/// Whether a provider route may be called before provider authentication (health or the
/// OAuth2 client-credentials token endpoint, which authenticates the body credentials itself).
#[must_use]
pub fn route_is_public(gateway_code: &str, method: &str, path: &str) -> bool {
    let Some(descriptor) = resolve_rail(gateway_code) else {
        return false;
    };
    if is_gateway_health_request(method, path) {
        return true;
    }
    let codes: Vec<&str> = match descriptor.rail_code {
        "ly_pay" => vec!["ly_pay", "cbl_lypay"],
        "evopay" => vec!["evopay", "evo_pay"],
        _ => vec![descriptor.gateway_code],
    };
    let table = route_table();
    let route = match_route(table, &codes, method, path)
        .or_else(|| match_route(table, &codes, method, path.trim_end_matches('/')))
        .or_else(|| match_generic_route(method, path));
    matches!(route, Some((route, _)) if matches!(route.handler, Handler::Token))
}

/// A provider credential scoped to one merchant may only operate on that merchant's
/// transactions. Unscoped platform credentials retain gateway-wide access.
pub(crate) fn enforce_provider_merchant_scope(
    transaction: &Transaction,
    provider_scope: Option<&str>,
) -> ApiResult<()> {
    let Some(scope) = provider_scope else {
        return Ok(());
    };
    if transaction.merchant_id.as_deref() != Some(scope) {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential is not valid for this merchant's transaction",
        )
        .with_details(json!({"reason": "PROVIDER_CREDENTIAL_SCOPE_DENIED"})));
    }
    Ok(())
}

/// Public entry point used by the HTTP dispatcher.
pub async fn handle_rails(state: &AppState, request: &RailRequest) -> ApiResult<RailResponse> {
    handle_request(state, request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_fee_defaults_only_when_absent() {
        assert_eq!(gateway_fee(None).unwrap(), "0.0000");
        for invalid in ["", "-0.3000", "1.23456", "1e2.0000", "100000000000000.0000"] {
            assert!(gateway_fee(Some(invalid)).is_err());
        }
    }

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
