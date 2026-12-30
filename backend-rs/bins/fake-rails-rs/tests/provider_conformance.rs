//! Black-box provider contract conformance for all 20 provider families.
//!
//! Reads the committed `provider-contracts/*/v1/manifest.json` files and proves:
//! - every manifest maps to a Fake Rails runtime descriptor;
//! - every manifest endpoint method/path resolves to a mounted runtime route (including the
//!   canonical provider-contract aliases and generic operations);
//! - every endpoint answers through the `/providers/{provider}/v1/*` provider-shaped surface
//!   without an unknown-provider or unknown-endpoint error;
//! - every provider/alias health probe answers 200.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use ntex::http::{Method, Request, Response};
use ntex::web::{self, test, App, WebAppConfig};
use serde_json::{json, Value};

use fake_rails_rs::config::Config;
use fake_rails_rs::http::ntex_dispatch;
use fake_rails_rs::rails::resolve_runtime_endpoint;
use fake_rails_rs::state::AppState;

fn contracts_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../provider-contracts")
}

fn load_manifests() -> Vec<(String, Value)> {
    let root = contracts_root();
    let mut out = Vec::new();
    let entries = std::fs::read_dir(&root).expect("provider-contracts directory");
    for entry in entries {
        let entry = entry.expect("contract entry");
        let path = entry.path();
        if !path.is_dir() || !path.join("v1/manifest.json").is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(path.join("v1/manifest.json")).expect("manifest");
        let value: Value = serde_json::from_str(&raw).expect("manifest JSON");
        let code = value["provider"]["code"]
            .as_str()
            .expect("provider.code")
            .to_owned();
        out.push((code, value));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

type Pipeline =
    ntex::service::Pipeline<Request, Response, ntex::web::WebError<(), ntex::web::DefaultError>>;

fn state() -> AppState {
    let config = Config {
        portal_rate_limit: 100_000,
        trust_proxy_client_cert: true,
        ..Config::test_config(":memory:")
    };
    AppState::new(config).expect("state")
}

async fn service(state: AppState) -> Pipeline {
    test::init_service(
        App::default()
            .with_config(WebAppConfig::new().set_value(state))
            .service(web::resource("/{tail}*").to(ntex_dispatch)),
    )
    .await
}

struct Reply {
    status: u16,
    body: Vec<u8>,
}

impl Reply {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

async fn send(app: &Pipeline, method: &str, uri: &str, body: Option<&Value>) -> Reply {
    let method = match method {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        other => panic!("unsupported method {other}"),
    };
    let mut builder = test::TestRequest::with_uri(uri)
        .method(method)
        .peer_addr("127.0.0.1:12345".parse().expect("peer"));
    if let Some(body) = body {
        builder = builder
            .header("content-type", "application/json")
            .payload(body.to_string());
    }
    let response = app.call(builder.to_request()).await.expect("service call");
    let status = response.status().as_u16();
    let bytes = test::read_body(response).await.to_vec();
    Reply {
        status,
        body: bytes,
    }
}

fn concrete_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 16);
    let mut segment = String::new();
    let flush = |segment: &mut String, out: &mut String| {
        if segment.is_empty() {
            return;
        }
        if segment.starts_with('{') && segment.ends_with('}') {
            let name = &segment[1..segment.len() - 1];
            out.push_str(&format!("sample-{name}"));
        } else {
            out.push_str(segment);
        }
        segment.clear();
    };
    for ch in path.chars() {
        if ch == '/' {
            flush(&mut segment, &mut out);
            out.push('/');
        } else {
            segment.push(ch);
        }
    }
    flush(&mut segment, &mut out);
    out
}

fn allowed_handlers(operation: &str) -> &'static [&'static str] {
    match operation {
        "credential_check" => &["credential_check", "token"],
        "pre_initiate" => &["pre_initiate"],
        "initiate" => &["otp_initiate", "async_initiate", "redirect_initiate"],
        "submit" => &[
            "otp_confirm",
            "async_confirm",
            "inquiry",
            "receipt_submit",
            "push_submit",
            "qr_submit",
        ],
        "verify" => &["inquiry"],
        "cancel" => &["cancel"],
        "void" => &["void"],
        "capture" => &["capture"],
        "refund_full" => &["refund"],
        "reversal" => &["reversal"],
        "settlement" => &["statement", "ledger_export"],
        other => panic!("unexpected manifest operation {other}"),
    }
}

fn example_body(manifest: &Value, endpoint: &Value) -> Option<Value> {
    let endpoint_id = endpoint["id"].as_str().unwrap_or_default();
    let operation = endpoint["operation"].as_str().unwrap_or_default();
    let examples = manifest["examples"].as_array()?;
    for example in examples {
        let matches_endpoint = example["endpointId"].as_str() == Some(endpoint_id)
            || example["endpointId"].as_str() == Some(operation);
        if matches_endpoint {
            if let Some(body) = example["request"]["body"].as_object() {
                return Some(Value::Object(body.clone()));
            }
        }
    }
    None
}

#[test]
fn manifests_cover_all_twenty_descriptors_and_resolve_to_runtime_routes() {
    let manifests = load_manifests();
    assert_eq!(manifests.len(), 20, "expected 20 provider manifests");
    let descriptor_count = fake_rails_rs::chaos::RAIL_DESCRIPTORS.len();
    assert_eq!(descriptor_count, 20);

    for (code, manifest) in &manifests {
        let provider = &manifest["provider"];
        assert_eq!(provider["code"].as_str(), Some(code.as_str()));
        let descriptor = fake_rails_rs::chaos::resolve_rail(code)
            .unwrap_or_else(|| panic!("{code}: no runtime descriptor for provider code"));
        let rail_code = provider["railCode"].as_str().expect("railCode");
        assert_eq!(descriptor.rail_code, rail_code, "{code}: railCode");
        assert_eq!(
            descriptor.gateway_code,
            provider["gatewayCodes"][0]
                .as_str()
                .expect("gatewayCodes[0]"),
            "{code}: gateway code"
        );
        for gateway_code in provider["gatewayCodes"].as_array().expect("gatewayCodes") {
            let gateway_code = gateway_code.as_str().expect("gateway code");
            assert!(
                fake_rails_rs::chaos::resolve_rail(gateway_code).is_some(),
                "{code}: gateway code {gateway_code} does not resolve in the runtime"
            );
        }
        for alias in descriptor.aliases {
            assert!(
                fake_rails_rs::chaos::resolve_rail(alias).is_some(),
                "{code}: descriptor alias {alias} does not resolve in the runtime"
            );
        }

        let endpoints = manifest["endpoints"].as_array().expect("endpoints");
        assert!(!endpoints.is_empty(), "{code}: no endpoints");
        for endpoint in endpoints {
            let method = endpoint["method"].as_str().expect("method");
            let path = endpoint["path"].as_str().expect("path");
            let operation = endpoint["operation"].as_str().expect("operation");
            let concrete = concrete_path(path);
            let resolved = resolve_runtime_endpoint(code, method, &concrete).unwrap_or_else(|| {
                panic!("{code}: manifest endpoint {method} {path} is not mounted")
            });
            let allowed = allowed_handlers(operation);
            assert!(
                allowed.contains(&resolved.1),
                "{code}: {method} {path} ({operation}) resolved to handler '{}', expected one of {allowed:?}",
                resolved.1
            );
        }
    }
}

#[ntex::test]
async fn every_provider_manifest_endpoint_answers_through_the_provider_alias_surface() {
    let manifests = load_manifests();
    for (code, manifest) in &manifests {
        let app = service(state()).await;
        let provider = &manifest["provider"];
        let gateway_code = provider["gatewayCodes"][0].as_str().expect("gateway code");

        // Provider-shaped health probe.
        let health = send(&app, "GET", &format!("/providers/{code}/v1/"), None).await;
        assert_eq!(
            health.status,
            200,
            "{code}: provider health failed: {}",
            health.text()
        );
        let health_body = health.json();
        assert_eq!(
            health_body["gateway"], gateway_code,
            "{code}: health gateway"
        );
        assert_eq!(
            health_body["executionPlane"], "SANDBOX",
            "{code}: health plane"
        );

        // Every runtime gateway code and descriptor alias resolves the credential probe.
        let descriptor = fake_rails_rs::chaos::resolve_rail(code).expect("descriptor");
        let mut runtime_codes: Vec<String> = descriptor
            .aliases
            .iter()
            .map(|alias| (*alias).to_owned())
            .collect();
        for gateway_code in provider["gatewayCodes"].as_array().expect("gatewayCodes") {
            runtime_codes.push(gateway_code.as_str().expect("gateway code").to_owned());
        }
        runtime_codes.sort();
        runtime_codes.dedup();
        for alias in runtime_codes {
            let probe = send(
                &app,
                "GET",
                &format!("/providers/{alias}/v1/credential/check"),
                None,
            )
            .await;
            assert_eq!(
                probe.status,
                200,
                "{code}: alias {alias} credential check failed: {}",
                probe.text()
            );
        }

        for endpoint in manifest["endpoints"].as_array().expect("endpoints") {
            let method = endpoint["method"].as_str().expect("method");
            let path = concrete_path(endpoint["path"].as_str().expect("path"));
            let uri = format!("/providers/{code}/v1{path}");
            let body = if method == "POST" {
                example_body(manifest, endpoint).or_else(|| {
                    Some(json!({
                        "reference": "CONF-REF-001",
                        "amount": "10.00",
                        "currency": "LYD",
                        "customer_mobile": "0910000001",
                        "otp": "123456",
                    }))
                })
            } else {
                None
            };
            let response = send(&app, method, &uri, body.as_ref()).await;
            let text = response.text();
            assert!(
                !text.contains("UNKNOWN_RAIL_ENDPOINT")
                    && !text.contains("No emulated endpoint")
                    && !text.contains("UNKNOWN_GATEWAY")
                    && !text.contains(&format!("No emulated gateway '{code}'")),
                "{code}: {method} {uri} hit an unknown route/gateway: status={} body={text}",
                response.status
            );
            assert!(
                response.status < 500,
                "{code}: {method} {uri} returned {}: {text}",
                response.status
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// D-24 runtime contract fidelity tests
// ---------------------------------------------------------------------------------------------

use std::collections::BTreeMap;

use fake_rails_rs::contracts;

struct HeaderReply {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl HeaderReply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

async fn send_with_headers(
    app: &Pipeline,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    headers: &[(&str, &str)],
) -> HeaderReply {
    let method = match method {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        other => panic!("unsupported method {other}"),
    };
    let mut builder = test::TestRequest::with_uri(uri)
        .method(method)
        .peer_addr("127.0.0.1:12345".parse().expect("peer"));
    if let Some(body) = body {
        builder = builder
            .header("content-type", "application/json")
            .payload(body.to_string());
    }
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = app.call(builder.to_request()).await.expect("service call");
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
        })
        .collect();
    let bytes = test::read_body(response).await.to_vec();
    HeaderReply {
        status,
        headers,
        body: bytes,
    }
}

async fn send_raw_body(
    app: &Pipeline,
    method: &str,
    uri: &str,
    content_type: &str,
    raw: &str,
) -> HeaderReply {
    let method = match method {
        "POST" => Method::POST,
        "GET" => Method::GET,
        other => panic!("unsupported method {other}"),
    };
    let builder = test::TestRequest::with_uri(uri)
        .method(method)
        .peer_addr("127.0.0.1:12345".parse().expect("peer"))
        .header("content-type", content_type)
        .payload(raw.to_owned());
    let response = app.call(builder.to_request()).await.expect("service call");
    let status = response.status().as_u16();
    let bytes = test::read_body(response).await.to_vec();
    HeaderReply {
        status,
        headers: BTreeMap::new(),
        body: bytes,
    }
}

fn wire_amount(manifest: &Value) -> String {
    let profile = &manifest["amount"]["currencyProfile"];
    let wire_format = profile["wireFormat"].as_str().unwrap_or("STRING_DECIMAL");
    if wire_format == "INTEGER_MINOR_UNITS" {
        "10500".to_owned()
    } else {
        let precision = profile["amountPrecision"].as_u64().unwrap_or(2) as usize;
        let mut amount = "10".to_owned();
        if precision > 0 {
            amount.push('.');
            amount.push_str(&"0".repeat(precision));
        }
        amount
    }
}

fn required_default(
    manifest: &Value,
    _contract: &'static contracts::ProviderContract,
    endpoint: &Value,
    field: &str,
    reference: &str,
    otp: Option<&str>,
) -> Value {
    let spec = endpoint["request"]["fields"][field].clone();
    let ty = spec["type"].as_str().unwrap_or("string");
    match field {
        "reference" | "merchant_reference" | "MerchantReference" | "our_reference" => {
            json!(reference)
        }
        "amount" | "Amount" | "AmountTrxn" => json!(wire_amount(manifest)),
        "currency" => json!("LYD"),
        "customer_mobile" | "mobile_number" | "phone" => json!("0910000001"),
        "customer_email" => json!("tester@example.com"),
        "otp" | "OTP" => json!(otp.unwrap_or("123456")),
        "action" => json!("APPROVE"),
        "reason" => json!("contract test"),
        "return_url" | "cancel_url" | "webhook_url" => json!("https://merchant.example/return"),
        "wallet_id" => json!("NP-123456789012"),
        "birth_year" => json!("1990"),
        _ => {
            if let Some(values) = spec["enum"].as_array() {
                if let Some(first) = values.first() {
                    return first.clone();
                }
            }
            match ty {
                "PHONE" => json!("0910000001"),
                "OTP" => json!(otp.unwrap_or("123456")),
                "WALLET_ID" => json!("NP-123456789012"),
                "PAN" => json!("123456789"),
                "BIRTH_YEAR" => json!("1990"),
                "object" => json!({}),
                _ => match spec["format"].as_str() {
                    Some("uri") | Some("date-time") => json!("https://merchant.example/return"),
                    _ => {
                        if spec["pattern"]
                            .as_str()
                            .is_some_and(|pattern| pattern.contains("0-9"))
                        {
                            if let Some(length) = spec["pattern"]
                                .as_str()
                                .and_then(|p| p.split("{").nth(1))
                                .and_then(|p| p.split('}').next())
                                .and_then(|p| p.split(',').next())
                                .and_then(|p| p.parse::<usize>().ok())
                            {
                                json!("1".repeat(length))
                            } else {
                                json!("sample")
                            }
                        } else {
                            json!("sample")
                        }
                    }
                },
            }
        }
    }
}

fn body_for_endpoint(
    manifest: &Value,
    endpoint: &Value,
    reference: &str,
    otp: Option<&str>,
) -> Value {
    let contract = contracts::provider(manifest["provider"]["code"].as_str().unwrap_or_default())
        .expect("runtime contract");
    let endpoint_id = endpoint["id"].as_str().unwrap_or_default();
    let mut body = manifest["examples"]
        .as_array()
        .and_then(|examples| {
            examples.iter().find_map(|example| {
                let matched = example["endpointId"].as_str() == Some(endpoint_id)
                    || example["endpointId"].as_str() == endpoint["operation"].as_str();
                if matched {
                    example["request"]["body"].as_object().cloned()
                } else {
                    None
                }
            })
        })
        .unwrap_or_default();
    body.remove("webhook_url");
    body.remove("webhookUrl");
    body.insert("reference".to_owned(), json!(reference));
    if endpoint["request"]["fields"].get("amount").is_some()
        || endpoint["operation"].as_str() == Some("initiate")
        || endpoint["id"].as_str() == Some("pre_initiate")
    {
        body.insert("amount".to_owned(), json!(wire_amount(manifest)));
    }
    if endpoint["request"]["fields"].get("currency").is_some()
        || endpoint["operation"].as_str() == Some("initiate")
    {
        body.insert("currency".to_owned(), json!("LYD"));
    }
    if endpoint["request"]["fields"]
        .get("customer_mobile")
        .is_some()
    {
        body.insert("customer_mobile".to_owned(), json!("0910000001"));
    }
    if let Some(otp) = otp {
        if endpoint["request"]["fields"].get("otp").is_some() {
            body.insert("otp".to_owned(), json!(otp));
        }
    }
    if let Some(required) = endpoint["request"]["requiredFields"].as_array() {
        for field in required {
            if let Some(field) = field.as_str() {
                if !body.contains_key(field) {
                    body.insert(
                        field.to_owned(),
                        required_default(manifest, contract, endpoint, field, reference, otp),
                    );
                }
            }
        }
    }
    Value::Object(body)
}

fn expected_handlers(manifest: &Value, endpoint: &Value) -> Vec<&'static str> {
    let code = manifest["provider"]["code"].as_str().unwrap_or_default();
    let operation = endpoint["operation"].as_str().unwrap_or_default();
    let endpoint_id = endpoint["id"].as_str().unwrap_or_default();
    let path = endpoint["path"].as_str().unwrap_or_default();
    match operation {
        "credential_check" => {
            if endpoint_id == "token_endpoint" {
                vec!["token"]
            } else {
                vec!["credential_check"]
            }
        }
        "pre_initiate" => vec!["pre_initiate"],
        "initiate" => {
            if path.ends_with("/payment/create")
                || path.ends_with("/sessions")
                || path.ends_with("/sessions/open")
                || path.ends_with("/checkout/sessions")
                || path.ends_with("/tlync/create")
            {
                vec!["redirect_initiate"]
            } else if path.ends_with("/verify")
                && (code == "edfali" || code == "sadad" || code == "plutu")
            {
                vec!["otp_initiate"]
            } else {
                vec!["async_initiate"]
            }
        }
        "submit" => {
            if code == "tlync" {
                vec!["receipt_submit"]
            } else if code == "neompay" && endpoint_id == "submit_push" {
                vec!["push_submit"]
            } else if code == "neompay" && endpoint_id == "submit_qr" {
                vec!["qr_submit"]
            } else if code == "evo_pay"
                || code == "mpgs"
                || code == "moamalat"
                || endpoint_id == "order_status"
                || endpoint_id == "payment_status"
            {
                vec!["inquiry"]
            } else if endpoint_id == "submit_otp" {
                vec!["async_confirm"]
            } else {
                vec!["otp_confirm", "async_confirm"]
            }
        }
        "verify" => vec!["inquiry"],
        "cancel" => vec!["cancel"],
        "void" => vec!["void"],
        "capture" => vec!["capture"],
        "refund_full" | "refund_partial" => vec!["refund"],
        "reversal" => vec!["reversal"],
        "settlement" => {
            if path == "/ledger-export" {
                vec!["ledger_export"]
            } else {
                vec!["statement"]
            }
        }
        other => panic!("unexpected operation {other}"),
    }
}

fn expected_runtime_phase(phase: &str) -> &'static [&'static str] {
    match phase {
        "INITIATE" => &["INITIATE"],
        "SUBMIT" => &["SUBMIT"],
        "VERIFY" => &["VERIFY"],
        "REFUND" => &["REFUND"],
        "CANCEL" => &["SUBMIT", "REFUND"],
        "VOID" => &["REFUND"],
        "CAPTURE" => &["SUBMIT"],
        "CREDENTIAL_CHECK" => &["VERIFY"],
        "PRE_INITIATE" => &["INITIATE"],
        "SETTLEMENT_FETCH" => &["VERIFY"],
        other => panic!("unexpected manifest phase {other}"),
    }
}

#[test]
fn runtime_contract_tables_match_every_manifest() {
    for (code, manifest) in load_manifests() {
        let contract =
            contracts::provider(&code).unwrap_or_else(|| panic!("contracts table missing {code}"));
        let provider = &manifest["provider"];
        assert_eq!(contract.code, provider["code"].as_str().unwrap());
        assert_eq!(contract.rail_code, provider["railCode"].as_str().unwrap());
        let gateway_codes: Vec<&str> = provider["gatewayCodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(contract.gateway_codes, gateway_codes.as_slice());
        assert_eq!(
            contract.descriptor_collection_modes,
            provider["descriptor"]["collectionModes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .as_slice()
        );
        assert_eq!(
            contract.default_otp,
            provider["descriptor"]["defaultOtp"].as_str().unwrap()
        );
        assert_eq!(
            contract.otp_length,
            provider["descriptor"]["otpLength"].as_u64().unwrap() as usize
        );

        // Amount profile.
        let amount = &manifest["amount"]["currencyProfile"];
        assert_eq!(
            contract.amount.default_currency,
            amount["defaultCurrency"].as_str().unwrap()
        );
        assert_eq!(
            contract.amount.amount_precision,
            amount["amountPrecision"].as_u64().unwrap() as u32
        );
        assert_eq!(
            contract.amount.min_amount,
            amount["minAmount"].as_str().unwrap()
        );
        assert_eq!(
            contract.amount.max_amount,
            amount["maxAmount"].as_str().unwrap()
        );
        assert_eq!(
            contract.amount.wire_format,
            amount["wireFormat"].as_str().unwrap()
        );

        // Auth profiles.
        let manifest_profiles = manifest["auth"]["profiles"].as_array().unwrap();
        assert_eq!(contract.auth.profiles.len(), manifest_profiles.len());
        for (runtime, declared) in contract.auth.profiles.iter().zip(manifest_profiles) {
            assert_eq!(runtime.id, declared["id"].as_str().unwrap());
            assert_eq!(runtime.kind, declared["type"].as_str().unwrap());
            assert_eq!(runtime.apply, declared["apply"].as_str().unwrap());
            assert_eq!(runtime.required, declared["required"].as_bool().unwrap());
            let headers: Vec<&str> = declared["headers"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|h| h["name"].as_str())
                .collect();
            let runtime_headers: Vec<&str> = runtime.headers.iter().map(|h| h.name).collect();
            assert_eq!(runtime_headers, headers);
            match &runtime.token_endpoint {
                Some(token) => {
                    let declared_token = &declared["tokenEndpoint"];
                    assert_eq!(token.path, declared_token["path"].as_str().unwrap());
                    assert_eq!(
                        token.default_expires_in_seconds,
                        declared_token["defaultExpiresInSeconds"].as_i64().unwrap()
                    );
                    assert_eq!(
                        token.grant_type,
                        declared_token["grantType"].as_str().unwrap()
                    );
                }
                None => assert!(declared["tokenEndpoint"].is_null()),
            }
            match &runtime.signature {
                Some(signature) => {
                    let declared_sig = &declared["signature"];
                    assert_eq!(
                        signature.algorithm,
                        declared_sig["algorithm"].as_str().unwrap()
                    );
                    assert_eq!(
                        signature.canonicalization_mode,
                        declared_sig["canonicalizationMode"].as_str().unwrap()
                    );
                    assert_eq!(
                        signature.output_encoding,
                        declared_sig["outputEncoding"].as_str().unwrap()
                    );
                    assert_eq!(
                        signature.secret_encoding,
                        declared_sig["secretEncoding"].as_str().unwrap()
                    );
                    assert_eq!(
                        signature.signature_header,
                        declared_sig["signatureHeader"].as_str().unwrap()
                    );
                    assert_eq!(
                        signature.timestamp_header,
                        declared_sig["timestampHeader"].as_str()
                    );
                }
                None => assert!(declared["signature"].is_null()),
            }
        }

        // Endpoints.
        let declared_endpoints = manifest["endpoints"].as_array().unwrap();
        assert_eq!(contract.endpoints.len(), declared_endpoints.len());
        for (runtime, declared) in contract.endpoints.iter().zip(declared_endpoints) {
            assert_eq!(runtime.id, declared["id"].as_str().unwrap());
            assert_eq!(runtime.operation, declared["operation"].as_str().unwrap());
            assert_eq!(runtime.phase, declared["phase"].as_str().unwrap());
            assert_eq!(runtime.method, declared["method"].as_str().unwrap());
            assert_eq!(runtime.path, declared["path"].as_str().unwrap());
            assert_eq!(runtime.auth, declared["auth"].as_str().unwrap());
            assert_eq!(runtime.sub_mode, declared["subMode"].as_str());
            let legacy: Vec<(&str, &str)> = declared["legacyPaths"]
                .as_array()
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(|entry| {
                            Some((entry["method"].as_str()?, entry["path"].as_str()?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(runtime.legacy_paths, legacy.as_slice());
            let query_names: Vec<&str> = declared["request"]["queryParameters"]
                .as_array()
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(|entry| entry["name"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            let runtime_query: Vec<&str> =
                runtime.query_parameters.iter().map(|q| q.name).collect();
            assert_eq!(runtime_query, query_names);
        }

        // Webhook signing/retry/profile.
        let signing = &manifest["webhooks"]["signing"];
        let retry = &manifest["webhooks"]["retry"];
        assert_eq!(
            contract.webhooks.profile_id,
            signing["profileId"].as_str().unwrap()
        );
        assert_eq!(
            contract.webhooks.algorithm,
            signing["algorithm"].as_str().unwrap()
        );
        assert_eq!(
            contract.webhooks.canonicalization_mode,
            signing["canonicalizationMode"].as_str().unwrap()
        );
        assert_eq!(
            contract.webhooks.output_encoding,
            signing["outputEncoding"].as_str().unwrap()
        );
        assert_eq!(
            contract.webhooks.secret_encoding,
            signing["secretEncoding"].as_str().unwrap()
        );
        assert_eq!(
            contract.webhooks.signature_header,
            signing["signatureHeader"].as_str().unwrap()
        );
        assert_eq!(
            contract.webhooks.timestamp_header,
            signing["timestampHeader"].as_str()
        );
        assert_eq!(
            contract.webhooks.max_attempts,
            retry["maxAttempts"].as_i64().unwrap()
        );
        let backoff: Vec<u64> = retry["backoffSeconds"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_u64)
            .collect();
        assert_eq!(contract.webhooks.backoff_seconds, backoff.as_slice());
        let events: Vec<&str> = manifest["webhooks"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|event| event["name"].as_str())
            .collect();
        assert_eq!(contract.webhooks.events, events.as_slice());

        // Statements.
        let statement = &manifest["reconciliation"]["statement"];
        let formats: Vec<&str> = statement["formats"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(contract.statement.formats, formats.as_slice());
        let columns: Vec<&str> = statement["csvColumns"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(contract.statement.csv_columns, columns.as_slice());

        // Error catalog and operation flags.
        let catalog = manifest["errors"]["catalog"].as_array().unwrap();
        assert_eq!(contract.errors.len(), catalog.len());
        for (runtime, declared) in contract.errors.iter().zip(catalog) {
            assert_eq!(runtime.code, declared["code"].as_str().unwrap());
            assert_eq!(
                runtime.http_status,
                declared["httpStatus"].as_u64().unwrap() as u16
            );
            assert_eq!(runtime.retryable, declared["retryable"].as_bool().unwrap());
        }
        for declared in manifest["operations"].as_array().unwrap() {
            let id = declared["id"].as_str().unwrap();
            let runtime = contracts::operation(contract, id)
                .unwrap_or_else(|| panic!("{code}: missing {id}"));
            assert_eq!(runtime.supported, declared["supported"].as_bool().unwrap());
            assert_eq!(runtime.mode, declared["mode"].as_str().unwrap());
        }
    }
}

#[test]
fn manifest_routes_resolve_to_the_documented_handlers_and_phases() {
    for (code, manifest) in load_manifests() {
        for endpoint in manifest["endpoints"].as_array().unwrap() {
            let method = endpoint["method"].as_str().unwrap();
            let path = concrete_path(endpoint["path"].as_str().unwrap());
            let (phase, handler) = resolve_runtime_endpoint(&code, method, &path)
                .unwrap_or_else(|| panic!("{code}: {method} {path} did not resolve"));
            let expected = expected_handlers(&manifest, endpoint);
            assert!(
                expected.contains(&handler),
                "{code}: {method} {path} ({}) resolved to {handler}, expected {expected:?}",
                endpoint["id"].as_str().unwrap_or_default()
            );
            let allowed_phases = expected_runtime_phase(endpoint["phase"].as_str().unwrap());
            assert!(
                allowed_phases.contains(&phase),
                "{code}: {method} {path} resolved phase {phase}, expected {allowed_phases:?}"
            );
            for legacy in endpoint["legacyPaths"].as_array().into_iter().flatten() {
                let legacy_method = legacy["method"].as_str().unwrap();
                let legacy_path = concrete_path(legacy["path"].as_str().unwrap());
                let (_, legacy_handler) =
                    resolve_runtime_endpoint(&code, legacy_method, &legacy_path).unwrap_or_else(
                        || panic!("{code}: legacy {legacy_method} {legacy_path} did not resolve"),
                    );
                // Moamalat and MPGS expose a legacy POST /confirm (or /order/:id/confirm)
                // simulator that settles synchronously via the async-confirm handler; their
                // manifest submit endpoint is the GET status/order-status inquiry.
                let legacy_path_template = legacy["path"].as_str().unwrap_or_default();
                let operation = endpoint["operation"].as_str().unwrap_or_default();
                let legacy_expected: Vec<&'static str> =
                    match (code.as_str(), operation, legacy_path_template) {
                        ("moamalat" | "mpgs", "submit", _) => vec!["async_confirm"],
                        ("mobicash", "initiate", "/open") => vec!["otp_initiate"],
                        ("onepay", "initiate", "/verify") => vec!["otp_initiate"],
                        _ => expected.clone(),
                    };
                assert!(
                    legacy_expected.contains(&legacy_handler),
                    "{code}: legacy {legacy_method} {legacy_path} resolved to {legacy_handler}, expected {legacy_expected:?}"
                );
            }
        }
    }
}

#[ntex::test]
async fn request_validation_rejects_malformed_bodies_amounts_and_currencies() {
    let app = service(state()).await;
    let malformed = send_raw_body(
        &app,
        "POST",
        "/rails/edfali/verify",
        "application/json",
        "{not-json",
    )
    .await;
    assert_eq!(malformed.status, 400, "{}", malformed.text());
    assert_eq!(malformed.json()["code"], "INVALID_REQUEST");

    for (body, expected_code) in [
        (
            json!({"reference": "VAL-1", "amount": "0", "phone": "0910000001"}),
            "AMOUNT_INVALID",
        ),
        (
            json!({"reference": "VAL-2", "amount": "-5.00", "phone": "0910000001"}),
            "AMOUNT_INVALID",
        ),
        (
            json!({"reference": "VAL-3", "amount": "0.50", "phone": "0910000001"}),
            "AMOUNT_INVALID",
        ),
        (
            json!({"reference": "VAL-4", "amount": "10001.00", "phone": "0910000001"}),
            "AMOUNT_INVALID",
        ),
        (
            json!({"reference": "VAL-5", "amount": "10.000", "phone": "0910000001"}),
            "AMOUNT_INVALID",
        ),
        (
            json!({"reference": "VAL-6", "amount": "10.00", "currency": "USD", "phone": "0910000001"}),
            "UNSUPPORTED_CURRENCY",
        ),
        (
            json!({"amount": "10.00", "phone": "0910000001"}),
            "INVALID_REQUEST",
        ),
        (
            json!({"reference": "VAL-7", "amount": "10.00", "phone": "0810000001"}),
            "INVALID_REQUEST",
        ),
        (
            json!({"reference": "VAL-8", "amount": "10.00", "phone": "0910000001", "currency": "LYD", "subMode": "PUSH_APPROVAL"}),
            "INVALID_REQUEST",
        ),
    ] {
        let reply = send_with_headers(&app, "POST", "/rails/edfali/verify", Some(&body), &[]).await;
        assert_eq!(reply.status, 400, "{body}: {}", reply.text());
        assert_eq!(
            reply.json()["code"],
            expected_code,
            "{body}: {}",
            reply.text()
        );
    }

    let pre_initiate = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/pre-initiate",
        Some(&json!({"reference": "PRE-1", "amount": "10.50", "currency": "LYD"})),
        &[],
    )
    .await;
    assert_eq!(pre_initiate.status, 200, "{}", pre_initiate.text());
    let pre = pre_initiate.json();
    assert_eq!(pre["valid"], true);
    assert_eq!(pre["eligible"], true);
    assert_eq!(pre["reference"], "PRE-1");
    assert_eq!(pre["currency"], "LYD");
    assert!(pre["fee"].is_string());

    let credential_check = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/credential/check",
        None,
        &[],
    )
    .await;
    assert_eq!(credential_check.status, 200);
    let check = credential_check.json();
    assert_eq!(check["valid"], true);
    assert_eq!(check["provider"], "edfali");
    assert!(check.get("credentialId").is_some());
    assert!(check["scopes"].is_array());
}

#[ntex::test]
async fn manifest_auth_profiles_enforce_credentials_and_validate_requests() {
    // API_KEY provider.
    let app = service(state()).await;
    let db = {
        // Borrow the DB through a second state sharing the same in-memory connection is not
        // possible; issue credentials on the exact state used by the app instead.
        // The service owns the state clone; use the public HTTP/control API to issue credentials.
        None::<()>
    };
    let _ = db;
    let issued = send_with_headers(
        &app,
        "POST",
        "/control/credentials",
        Some(&json!({"provider": "edfali", "scheme": "API_KEY", "label": "conformance"})),
        &[],
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.text());
    let issued = issued.json();
    let credential_id = issued["credential"]["id"]
        .as_str()
        .expect("credential id")
        .to_owned();
    let key = issued["apiKey"].as_str().expect("apiKey").to_owned();
    let secret = issued["apiSecret"].as_str().expect("apiSecret").to_owned();

    let body = json!({"reference": "AUTH-CONF-1", "amount": "10.00", "phone": "0910000001", "currency": "LYD"});
    let unauth = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&body),
        &[],
    )
    .await;
    assert_eq!(unauth.status, 401, "{}", unauth.text());
    assert_eq!(unauth.json()["code"], "UNAUTHENTICATED");
    let wrong = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&body),
        &[("authorization", &format!("Bearer {key}.wrong-secret"))],
    )
    .await;
    assert_eq!(wrong.status, 401, "{}", wrong.text());
    assert_eq!(wrong.json()["code"], "UNAUTHENTICATED");
    let ok = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&body),
        &[("x-api-key", &key), ("x-api-secret", &secret)],
    )
    .await;
    assert_eq!(ok.status, 200, "{}", ok.text());
    assert_eq!(ok.json()["status"], "AWAITING_CUSTOMER");
    assert_eq!(ok.json()["otp"].as_str().map(str::len), Some(4));
    let check = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/credential/check",
        None,
        &[("authorization", &format!("Bearer {key}.{secret}"))],
    )
    .await;
    assert_eq!(check.status, 200, "{}", check.text());
    assert_eq!(check.json()["credentialId"], credential_id);

    // TOKEN_ENDPOINT provider: exchange client credentials, then use access token.
    let token_issued = send_with_headers(
        &app,
        "POST",
        "/control/credentials",
        Some(&json!({"provider": "cbl_lypay", "label": "token-conformance"})),
        &[],
    )
    .await;
    assert_eq!(token_issued.status, 201, "{}", token_issued.text());
    let token_issued = token_issued.json();
    let token_key = token_issued["apiKey"]
        .as_str()
        .expect("token apiKey")
        .to_owned();
    let token_secret = token_issued["apiSecret"]
        .as_str()
        .expect("token secret")
        .to_owned();
    assert_eq!(token_issued["credential"]["scheme"], "TOKEN_ENDPOINT");

    let token_response = send_with_headers(
        &app,
        "POST",
        "/providers/cbl_lypay/v1/api/v1/auth/token",
        Some(&json!({
            "grant_type": "client_credentials",
            "client_id": token_key,
            "client_secret": token_secret,
        })),
        &[],
    )
    .await;
    assert_eq!(token_response.status, 200, "{}", token_response.text());
    let token_body = token_response.json();
    let access_token = token_body["access_token"]
        .as_str()
        .expect("access_token")
        .to_owned();
    assert!(access_token.starts_with("fat1."));
    assert_eq!(token_body["token_type"], "Bearer");
    assert_eq!(token_body["expires_in"], 3600);

    let cbl_body = json!({
        "reference": "CBL-AUTH-1",
        "amount": "10.00",
        "currency": "LYD",
        "customer_alias": "tester wallet",
    });
    let cbl_unauth = send_with_headers(
        &app,
        "POST",
        "/providers/cbl_lypay/v1/api/v1/payments/funds-transfers",
        Some(&cbl_body),
        &[],
    )
    .await;
    assert_eq!(cbl_unauth.status, 401, "{}", cbl_unauth.text());
    let cbl_ok = send_with_headers(
        &app,
        "POST",
        "/providers/cbl_lypay/v1/api/v1/payments/funds-transfers",
        Some(&cbl_body),
        &[("authorization", &format!("Bearer {access_token}"))],
    )
    .await;
    assert_eq!(cbl_ok.status, 200, "{}", cbl_ok.text());
    let cbl_tampered = send_with_headers(
        &app,
        "POST",
        "/providers/cbl_lypay/v1/api/v1/payments/funds-transfers",
        Some(&json!({"reference": "CBL-AUTH-2", "amount": "10.00", "currency": "LYD"})),
        &[("authorization", &format!("Bearer {access_token}x"))],
    )
    .await;
    assert_eq!(cbl_tampered.status, 401, "{}", cbl_tampered.text());

    // REQUEST_SIGNATURE provider (HMAC-SHA256 sorted key=value pairs, HEX_LOWER).
    let sig_issued = send_with_headers(
        &app,
        "POST",
        "/control/credentials",
        Some(&json!({"provider": "gpay_libya", "label": "signature-conformance"})),
        &[],
    )
    .await;
    assert_eq!(sig_issued.status, 201, "{}", sig_issued.text());
    let sig_issued = sig_issued.json();
    let sig_key = sig_issued["apiKey"]
        .as_str()
        .expect("sig apiKey")
        .to_owned();
    let sig_secret = sig_issued["apiSecret"]
        .as_str()
        .expect("sig secret")
        .to_owned();
    assert_eq!(sig_issued["credential"]["scheme"], "REQUEST_SIGNATURE");

    let sig_body = json!({
        "reference": "GPAY-SIG-1",
        "amount": "10.00",
        "currency": "LYD",
        "customer_mobile": "0910000001",
    });
    let timestamp = chrono::Utc::now().timestamp().to_string();
    let mut pairs: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in sig_body.as_object().unwrap() {
        pairs.insert(key.clone(), value.as_str().unwrap_or_default().to_owned());
    }
    let canonical = pairs
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let signature = fake_rails_rs::crypto::hex_lower(
        &fake_rails_rs::crypto::hmac_sha256(sig_secret.as_bytes(), canonical.as_bytes())
            .expect("hmac"),
    );
    let sig_ok = send_with_headers(
        &app,
        "POST",
        "/providers/gpay_libya/v1/request",
        Some(&sig_body),
        &[
            ("x-api-key", &sig_key),
            ("x-timestamp", &timestamp),
            ("x-signature", &signature),
        ],
    )
    .await;
    assert_eq!(sig_ok.status, 200, "{}", sig_ok.text());

    let sig_bad = send_with_headers(
        &app,
        "POST",
        "/providers/gpay_libya/v1/request",
        Some(&sig_body),
        &[
            ("x-api-key", &sig_key),
            ("x-timestamp", &timestamp),
            (
                "x-signature",
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
        ],
    )
    .await;
    assert_eq!(sig_bad.status, 401, "{}", sig_bad.text());
    assert_eq!(sig_bad.json()["code"], "UNAUTHENTICATED");

    let stale_ts = (chrono::Utc::now().timestamp() - 3600).to_string();
    let sig_stale = send_with_headers(
        &app,
        "POST",
        "/providers/gpay_libya/v1/request",
        Some(&sig_body),
        &[
            ("x-api-key", &sig_key),
            ("x-timestamp", &stale_ts),
            ("x-signature", &signature),
        ],
    )
    .await;
    assert_eq!(sig_stale.status, 401, "{}", sig_stale.text());

    let sig_missing_ts = send_with_headers(
        &app,
        "POST",
        "/providers/gpay_libya/v1/request",
        Some(&sig_body),
        &[("x-api-key", &sig_key), ("x-signature", &signature)],
    )
    .await;
    assert_eq!(sig_missing_ts.status, 401, "{}", sig_missing_ts.text());
}

#[ntex::test]
async fn manifest_basic_bearer_and_mutual_tls_profiles_enforce_credentials() {
    let app = service(state()).await;

    // BASIC (MPGS).
    let issued = send_with_headers(
        &app,
        "POST",
        "/control/credentials",
        Some(&json!({"provider": "mpgs", "label": "basic-conformance"})),
        &[],
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.text());
    let issued = issued.json();
    let mpgs_key = issued["apiKey"].as_str().expect("mpgs key").to_owned();
    let mpgs_secret = issued["apiSecret"]
        .as_str()
        .expect("mpgs secret")
        .to_owned();
    assert_eq!(issued["credential"]["scheme"], "BASIC");
    let mpgs_body = json!({"reference": "CONF-BASIC-1", "amount": "10.50", "currency": "LYD"});
    let unauth = send_with_headers(
        &app,
        "POST",
        "/providers/mpgs/v1/checkout/sessions",
        Some(&mpgs_body),
        &[],
    )
    .await;
    assert_eq!(unauth.status, 401, "{}", unauth.text());
    {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD
            .encode(format!("{mpgs_key}:{mpgs_secret}").as_bytes());
        let basic = format!("Basic {encoded}");
        let ok = send_with_headers(
            &app,
            "POST",
            "/providers/mpgs/v1/checkout/sessions",
            Some(&mpgs_body),
            &[("authorization", &basic)],
        )
        .await;
        assert_eq!(ok.status, 200, "{}", ok.text());
        assert_eq!(ok.json()["status"], "AWAITING_CUSTOMER");
        let wrong = send_with_headers(
            &app,
            "POST",
            "/providers/mpgs/v1/checkout/sessions",
            Some(&mpgs_body),
            &[("authorization", "Basic bm9wZTpub3Bl")],
        )
        .await;
        assert_eq!(wrong.status, 401, "{}", wrong.text());
    }

    // PERMANENT_TOKEN (MobiCash bearer).
    let issued = send_with_headers(
        &app,
        "POST",
        "/control/credentials",
        Some(&json!({"provider": "mobicash", "label": "bearer-conformance"})),
        &[],
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.text());
    let issued = issued.json();
    let mobi_key = issued["apiKey"].as_str().expect("mobi key").to_owned();
    let mobi_secret = issued["apiSecret"]
        .as_str()
        .expect("mobi secret")
        .to_owned();
    assert_eq!(issued["credential"]["scheme"], "PERMANENT_TOKEN");
    let mobi_body = json!({
        "reference": "CONF-BEARER-1",
        "amount": "10.50",
        "currency": "LYD",
        "customer_mobile": "0910000001",
        "subMode": "OTP_PULL",
    });
    let unauth = send_with_headers(
        &app,
        "POST",
        "/providers/mobicash/v1/payment",
        Some(&mobi_body),
        &[],
    )
    .await;
    assert_eq!(unauth.status, 401, "{}", unauth.text());
    let bearer = format!("Bearer {mobi_key}.{mobi_secret}");
    let ok = send_with_headers(
        &app,
        "POST",
        "/providers/mobicash/v1/payment",
        Some(&mobi_body),
        &[("authorization", &bearer)],
    )
    .await;
    assert_eq!(ok.status, 200, "{}", ok.text());
    assert_eq!(ok.json()["status"], "AWAITING_CUSTOMER");
    let wrong = send_with_headers(
        &app,
        "POST",
        "/providers/mobicash/v1/payment",
        Some(&mobi_body),
        &[("authorization", &format!("Bearer {mobi_key}.wrong-secret"))],
    )
    .await;
    assert_eq!(wrong.status, 401, "{}", wrong.text());

    // MUTUAL_TLS uses the per-credential client certificate issued once; the API key pair is not
    // accepted for this profile.
    let issued = send_with_headers(
        &app,
        "POST",
        "/control/credentials",
        Some(&json!({"provider": "neompay", "label": "mtls-conformance"})),
        &[],
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.text());
    let issued = issued.json();
    let neo_cert = issued["clientCertificate"]
        .as_str()
        .expect("neo client certificate")
        .to_owned();
    assert!(issued["privateKey"].is_string());
    assert_eq!(issued["credential"]["scheme"], "MUTUAL_TLS");
    let neo_body = json!({
        "reference": "CONF-MTLS-1",
        "amount": "10.500",
        "currency": "LYD",
        "wallet_id": "NP-123456789012",
    });
    let unauth = send_with_headers(
        &app,
        "POST",
        "/providers/neompay/v1/payments/requests",
        Some(&neo_body),
        &[],
    )
    .await;
    assert_eq!(unauth.status, 401, "{}", unauth.text());
    {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(neo_cert.as_bytes());
        let ok = send_with_headers(
            &app,
            "POST",
            "/providers/neompay/v1/payments/requests",
            Some(&neo_body),
            &[("x-ssl-client-cert", &encoded)],
        )
        .await;
        assert_eq!(ok.status, 200, "{}", ok.text());
        assert_eq!(ok.json()["status"], "AWAITING_CUSTOMER");
        let spoofed = send_with_headers(
            &app,
            "POST",
            "/providers/neompay/v1/payments/requests",
            Some(&neo_body),
            &[(
                "x-ssl-client-cert",
                &base64::engine::general_purpose::STANDARD
                    .encode("-----BEGIN CERTIFICATE-----\nWRONG\n-----END CERTIFICATE-----"),
            )],
        )
        .await;
        assert_eq!(spoofed.status, 401, "{}", spoofed.text());
        let legacy_spoof = send_with_headers(
            &app,
            "POST",
            "/providers/neompay/v1/payments/requests",
            Some(&neo_body),
            &[("x-fake-rails-client-cert", &encoded)],
        )
        .await;
        assert_eq!(
            legacy_spoof.status, 401,
            "the legacy header must never authenticate a caller"
        );
    }
}

#[ntex::test]
async fn every_provider_manifest_initiates_and_cancels_a_payment() {
    let app = service(state()).await;
    for (code, manifest) in load_manifests() {
        let endpoint = manifest["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|endpoint| endpoint["operation"].as_str() == Some("initiate"))
            .unwrap_or_else(|| panic!("{code}: initiate endpoint"));
        let reference = format!("CONF-{code}-INIT-1");
        let path = concrete_path(endpoint["path"].as_str().unwrap());
        let body = body_for_endpoint(&manifest, endpoint, &reference, None);
        let reply = send_with_headers(
            &app,
            "POST",
            &format!("/providers/{code}/v1{path}"),
            Some(&body),
            &[],
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "{code} initiate failed: {}",
            reply.text()
        );
        let initiated = reply.json();
        assert_eq!(
            initiated["reference"],
            reference,
            "{code}: {}",
            reply.text()
        );
        assert!(
            initiated["status"].is_string(),
            "{code}: missing status: {}",
            reply.text()
        );
        assert!(
            initiated["provider_reference"].is_string(),
            "{code}: missing provider_reference"
        );
        assert!(
            initiated["amount"].is_string() || initiated["amount"].is_number(),
            "{code}: missing amount"
        );
        assert_eq!(initiated["currency"], "LYD", "{code}");
        for (field, spec) in endpoint["response"]["fields"].as_object().unwrap() {
            if spec["required"].as_bool() == Some(true) {
                assert!(
                    initiated.get(field).is_some_and(|value| !value.is_null()),
                    "{code}: initiate response missing required manifest field '{field}': {}",
                    reply.text()
                );
            }
        }

        let cancel = send_with_headers(
            &app,
            "POST",
            &format!("/providers/{code}/v1/cancel"),
            Some(&json!({"reference": reference, "reason": "conformance cancel"})),
            &[],
        )
        .await;
        assert_eq!(
            cancel.status,
            200,
            "{code} cancel failed: {}",
            cancel.text()
        );
        let cancelled = cancel.json();
        assert_eq!(
            cancelled["status"],
            "CANCELLED",
            "{code}: {}",
            cancel.text()
        );
        assert!(cancelled["amount"].is_string(), "{code}: cancel amount");
        assert_eq!(cancelled["currency"], "LYD", "{code}: cancel currency");
        let cancel_endpoint = manifest["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["operation"] == "cancel")
            .expect("cancel endpoint");
        for (field, spec) in cancel_endpoint["response"]["fields"].as_object().unwrap() {
            if spec["required"].as_bool() == Some(true) {
                assert!(
                    cancelled.get(field).is_some_and(|value| !value.is_null()),
                    "{code}: cancel response missing required manifest field '{field}': {}",
                    cancel.text()
                );
            }
        }

        let second_cancel = send_with_headers(
            &app,
            "POST",
            &format!("/providers/{code}/v1/cancel"),
            Some(&json!({"reference": reference})),
            &[],
        )
        .await;
        assert_eq!(
            second_cancel.status,
            409,
            "{code}: {}",
            second_cancel.text()
        );
        assert_eq!(second_cancel.json()["code"], "INVALID_STATE");

        let unknown = send_with_headers(
            &app,
            "POST",
            &format!("/providers/{code}/v1/cancel"),
            Some(&json!({"reference": format!("UNKNOWN-{code}")})),
            &[],
        )
        .await;
        assert_eq!(unknown.status, 404, "{code}: {}", unknown.text());
        assert_eq!(unknown.json()["code"], "UNKNOWN_REFERENCE");
    }
}

#[ntex::test]
async fn lifecycle_confirm_refund_reversal_decline_and_otp_caps() {
    let app_state = state();
    let app = service(app_state.clone()).await;

    // OTP wrong attempts and cap.
    let otp_body = json!({"reference": "CONF-OTP-CAP", "amount": "10.00", "phone": "0910000001", "currency": "LYD"});
    let verify = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&otp_body),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let _otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    for attempt in 1..=2 {
        let wrong = send_with_headers(
            &app,
            "POST",
            "/providers/edfali/v1/confirm",
            Some(&json!({"reference": "CONF-OTP-CAP", "otp": "0001"})),
            &[],
        )
        .await;
        assert_eq!(wrong.status, 200, "attempt {attempt}: {}", wrong.text());
        assert_eq!(wrong.json()["status"], "AWAITING_CUSTOMER");
        assert_eq!(wrong.json()["error"], "WRONG_OTP");
    }
    let exceeded = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/confirm",
        Some(&json!({"reference": "CONF-OTP-CAP", "otp": "0001"})),
        &[],
    )
    .await;
    assert_eq!(exceeded.status, 409, "{}", exceeded.text());
    assert_eq!(exceeded.json()["code"], "OTP_ATTEMPTS_EXCEEDED");
    assert_eq!(exceeded.json()["status"], "FAILED");
    let status = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/status/CONF-OTP-CAP",
        None,
        &[],
    )
    .await;
    assert_eq!(status.json()["status"], "FAILED");

    // Validation error on wrong OTP still works and correct OTP settles; partial + full refund.
    let verify = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({"reference": "CONF-REFUND-1", "amount": "10.00", "phone": "0910000001", "currency": "LYD"})),
        &[("x-pg-gateway-fee", "0.3000")],
    )
    .await;
    let otp = verify.json()["otp"].as_str().unwrap().to_owned();
    let confirm = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/confirm",
        Some(&json!({"reference": "CONF-REFUND-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200, "{}", confirm.text());
    assert_eq!(confirm.json()["status"], "PAID");
    assert!(confirm.json()["settled_amount"].is_string());
    let tx = fake_rails_rs::db::find_transaction_any(&app_state.db, "CONF-REFUND-1")
        .unwrap()
        .unwrap();
    assert_eq!(tx.gateway_fee_lyd, "0.3000");
    assert_eq!(app_state.db.count(
        "SELECT COUNT(*) FROM fake_clearing_entries WHERE transaction_id = ? AND entry_type = 'CAPTURE' AND gateway_fee_lyd = ?",
        vec![fake_rails_rs::db::text(&tx.id), fake_rails_rs::db::text("0.3000")],
    ).unwrap(), 1);
    let partial = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/refund",
        Some(&json!({"reference": "CONF-REFUND-1", "amount": "4.00"})),
        &[],
    )
    .await;
    assert_eq!(partial.status, 200, "{}", partial.text());
    assert_eq!(partial.json()["status"], "PARTIALLY_REFUNDED");
    assert_eq!(partial.json()["remaining_amount"], "6.0000");
    let full = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/refund",
        Some(&json!({"reference": "CONF-REFUND-1"})),
        &[],
    )
    .await;
    assert_eq!(full.status, 200, "{}", full.text());
    assert_eq!(full.json()["status"], "REFUNDED");
    assert_eq!(full.json()["remaining_amount"], "0.0000");

    // Statement reports the gross amount after a full refund (and remains in the window).
    let statement = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/statement?format=json",
        None,
        &[],
    )
    .await;
    assert_eq!(statement.status, 200, "{}", statement.text());
    let statement_json = statement.json();
    let line = statement_json["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["our_reference"] == "CONF-REFUND-1")
        .expect("refunded statement line");
    assert_eq!(line["status"], "REFUNDED");
    assert_eq!(line["amount"], "10.0000");

    // Explicit DECLINE action.
    let verify = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({"reference": "CONF-DECLINE-1", "amount": "5.00", "phone": "0910000001", "currency": "LYD"})),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200);
    let decline = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/confirm",
        Some(&json!({"reference": "CONF-DECLINE-1", "action": "DECLINE"})),
        &[],
    )
    .await;
    assert_eq!(decline.status, 200, "{}", decline.text());
    assert_eq!(decline.json()["status"], "FAILED");
    assert_eq!(decline.json()["success"], false);

    // Reversal path.
    let verify = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({"reference": "CONF-REV-1", "amount": "8.00", "phone": "0910000001", "currency": "LYD"})),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().unwrap().to_owned();
    let confirm = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/confirm",
        Some(&json!({"reference": "CONF-REV-1", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200, "{}", confirm.text());
    let reversal = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/reversal",
        Some(&json!({"reference": "CONF-REV-1", "reason": "chargeback"})),
        &[],
    )
    .await;
    assert_eq!(reversal.status, 200, "{}", reversal.text());
    assert_eq!(reversal.json()["status"], "REVERSED");
    assert_eq!(reversal.json()["canonical_status"], "CHARGEBACK_REVERSED");
    let status = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/status/CONF-REV-1",
        None,
        &[],
    )
    .await;
    assert_eq!(status.json()["status"], "REVERSED");

    // Capture with explicit amount and void path on a push rail.
    let request = send_with_headers(
        &app,
        "POST",
        "/providers/hawelli/v1/request",
        Some(&json!({"reference": "CONF-CAP-1", "amount": "20.00", "currency": "LYD"})),
        &[],
    )
    .await;
    assert_eq!(request.status, 200, "{}", request.text());
    let capture = send_with_headers(
        &app,
        "POST",
        "/providers/hawelli/v1/capture",
        Some(&json!({"reference": "CONF-CAP-1", "amount": "5.00"})),
        &[],
    )
    .await;
    assert_eq!(capture.status, 200, "{}", capture.text());
    assert_eq!(capture.json()["status"], "PAID");
    assert_eq!(capture.json()["settled_amount"], "5.0000");
    let request = send_with_headers(
        &app,
        "POST",
        "/providers/hawelli/v1/request",
        Some(&json!({"reference": "CONF-VOID-1", "amount": "6.00", "currency": "LYD"})),
        &[],
    )
    .await;
    assert_eq!(request.status, 200);
    let void = send_with_headers(
        &app,
        "POST",
        "/providers/hawelli/v1/void",
        Some(&json!({"reference": "CONF-VOID-1"})),
        &[],
    )
    .await;
    assert_eq!(void.status, 200, "{}", void.text());
    assert_eq!(void.json()["status"], "VOIDED");
    assert_eq!(void.json()["amount"], "6.0000");
    let refund_void = send_with_headers(
        &app,
        "POST",
        "/providers/hawelli/v1/refund",
        Some(&json!({"reference": "CONF-VOID-1"})),
        &[],
    )
    .await;
    assert_eq!(refund_void.status, 409);
    assert_eq!(refund_void.json()["code"], "INVALID_STATE");

    // T-LYNC receipt submit doubles as inquiry once settled.
    let create = send_with_headers(
        &app,
        "POST",
        "/providers/tlync/v1/payment/create",
        Some(&json!({"reference": "CONF-TLYNC-1", "amount": "12.00", "currency": "LYD"})),
        &[],
    )
    .await;
    assert_eq!(create.status, 200, "{}", create.text());
    let receipt = send_with_headers(
        &app,
        "POST",
        "/providers/tlync/v1/receipt/transaction",
        Some(&json!({"reference": "CONF-TLYNC-1"})),
        &[],
    )
    .await;
    assert_eq!(receipt.status, 200, "{}", receipt.text());
    assert_eq!(receipt.json()["status"], "PAID");
    let receipt_again = send_with_headers(
        &app,
        "POST",
        "/providers/tlync/v1/receipt/transaction",
        Some(&json!({"reference": "CONF-TLYNC-1"})),
        &[],
    )
    .await;
    assert_eq!(receipt_again.status, 200, "{}", receipt_again.text());
    assert_eq!(receipt_again.json()["status"], "PAID");

    // NeomPay OTP submit and QR submit settle.
    let neo = send_with_headers(
        &app,
        "POST",
        "/providers/neompay/v1/payments/requests",
        Some(&json!({"reference": "CONF-NEO-1", "amount": "9.00", "currency": "LYD", "wallet_id": "NEOM-WALLET-19-RICH"})),
        &[],
    )
    .await;
    assert_eq!(neo.status, 200, "{}", neo.text());
    let neo_otp = neo.json()["otp"].as_str().unwrap_or("123456").to_owned();
    let neo_confirm = send_with_headers(
        &app,
        "POST",
        "/providers/neompay/v1/payments/CONF-NEO-1/confirm",
        Some(&json!({"reference": "CONF-NEO-1", "otp": neo_otp})),
        &[],
    )
    .await;
    assert_eq!(neo_confirm.status, 200, "{}", neo_confirm.text());
    assert_eq!(neo_confirm.json()["status"], "PAID");
    let neo_push = send_with_headers(
        &app,
        "POST",
        "/providers/neompay/v1/payments/requests",
        Some(&json!({"reference": "CONF-NEO-2", "amount": "9.00", "currency": "LYD", "wallet_id": "NEOM-WALLET-19-RICH", "subMode": "PUSH_APPROVAL"})),
        &[],
    )
    .await;
    assert_eq!(neo_push.status, 200, "{}", neo_push.text());
    let neo_push_submit = send_with_headers(
        &app,
        "GET",
        "/providers/neompay/v1/payments/requests/CONF-NEO-2",
        None,
        &[],
    )
    .await;
    assert_eq!(neo_push_submit.status, 200, "{}", neo_push_submit.text());
    assert_eq!(neo_push_submit.json()["status"], "PAID");
}

#[ntex::test]
async fn concurrent_duplicate_confirmations_allow_exactly_one_state_transition() {
    let app_state = state();
    let app = service(app_state.clone()).await;
    let reference = "CONF-CONCURRENT-CONFIRM";
    let verify = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({
            "reference": reference,
            "amount": "10.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let body = json!({"reference": reference, "otp": otp});
    let replies = futures_util::future::join_all((0..8).map(|_| {
        send_with_headers(
            &app,
            "POST",
            "/providers/edfali/v1/confirm",
            Some(&body),
            &[],
        )
    }))
    .await;
    let mut paid = 0;
    let mut conflicts = 0;
    for reply in &replies {
        if reply.status == 200 && reply.json()["status"] == "PAID" {
            paid += 1;
        } else if reply.status == 409 && reply.json()["code"] == "INVALID_STATE" {
            conflicts += 1;
        } else {
            panic!(
                "unexpected concurrent confirm reply: {} {}",
                reply.status,
                reply.text()
            );
        }
    }
    assert_eq!(paid, 1, "exactly one confirmation must settle the payment");
    assert_eq!(
        conflicts, 7,
        "the losing concurrent confirmations must receive 409 INVALID_STATE"
    );
    let captures = app_state
        .db
        .count(
            "SELECT COUNT(*) FROM fake_clearing_entries WHERE our_reference = ? AND entry_type = 'CAPTURE'",
            vec![fake_rails_rs::db::text(reference)],
        )
        .expect("capture count");
    assert_eq!(captures, 1, "only one clearing capture entry may be posted");
    let status = send_with_headers(
        &app,
        "GET",
        &format!("/providers/edfali/v1/status/{reference}"),
        None,
        &[],
    )
    .await;
    assert_eq!(status.status, 200, "{}", status.text());
    assert_eq!(status.json()["status"], "PAID");
}

#[ntex::test]
async fn partial_reversal_dispute_and_remaining_chargeback_lifecycle() {
    let app_state = state();
    let app = service(app_state.clone()).await;

    let verify = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({
            "reference": "CONF-REV-PARTIAL",
            "amount": "10.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    assert_eq!(verify.status, 200, "{}", verify.text());
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let confirm = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/confirm",
        Some(&json!({"reference": "CONF-REV-PARTIAL", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200, "{}", confirm.text());

    let partial = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/reversal",
        Some(&json!({"reference": "CONF-REV-PARTIAL", "amount": "4.00", "reason": "chargeback"})),
        &[],
    )
    .await;
    assert_eq!(partial.status, 200, "{}", partial.text());
    assert_eq!(partial.json()["status"], "PARTIALLY_REFUNDED");
    assert_eq!(partial.json()["remaining_amount"], "6.0000");
    assert_eq!(partial.json()["reversed_amount"], "4.0000");
    assert_eq!(partial.json()["partial"], true);

    // An oversized partial reversal is refused without mutating the remaining amount.
    let too_much = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/reversal",
        Some(&json!({"reference": "CONF-REV-PARTIAL", "amount": "9.00"})),
        &[],
    )
    .await;
    assert_eq!(too_much.status, 409, "{}", too_much.text());
    assert_eq!(too_much.json()["code"], "REVERSAL_EXCEEDS_CAPTURED_AMOUNT");

    let rest = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/reversal",
        Some(&json!({"reference": "CONF-REV-PARTIAL"})),
        &[],
    )
    .await;
    assert_eq!(rest.status, 200, "{}", rest.text());
    assert_eq!(rest.json()["status"], "REVERSED");
    assert_eq!(rest.json()["canonical_status"], "CHARGEBACK_REVERSED");
    assert_eq!(rest.json()["remaining_amount"], "0.0000");

    let terminal = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/reversal",
        Some(&json!({"reference": "CONF-REV-PARTIAL"})),
        &[],
    )
    .await;
    assert_eq!(terminal.status, 409, "{}", terminal.text());
    assert_eq!(terminal.json()["code"], "INVALID_STATE");

    // An explicit DISPUTE action opens a dispute and cannot be opened twice.
    let verify = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({
            "reference": "CONF-DISPUTE-OPEN",
            "amount": "7.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[],
    )
    .await;
    let otp = verify.json()["otp"].as_str().expect("otp").to_owned();
    let confirm = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/confirm",
        Some(&json!({"reference": "CONF-DISPUTE-OPEN", "otp": otp})),
        &[],
    )
    .await;
    assert_eq!(confirm.status, 200, "{}", confirm.text());
    let opened = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/reversal",
        Some(&json!({"reference": "CONF-DISPUTE-OPEN", "action": "DISPUTE"})),
        &[],
    )
    .await;
    assert_eq!(opened.status, 200, "{}", opened.text());
    assert_eq!(opened.json()["status"], "DISPUTED");
    let duplicate = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/reversal",
        Some(&json!({"reference": "CONF-DISPUTE-OPEN", "action": "DISPUTE"})),
        &[],
    )
    .await;
    assert_eq!(duplicate.status, 409, "{}", duplicate.text());
    assert_eq!(duplicate.json()["code"], "DISPUTE_ALREADY_OPEN");
}

#[ntex::test]
async fn statements_pagination_checksum_xlsx_and_idempotency_controls() {
    let config = Config {
        portal_rate_limit: 100_000,
        ..Config::test_config(":memory:")
    };
    let app = service(AppState::new(config).expect("state")).await;

    for index in 0..3 {
        let reply = send_with_headers(
            &app,
            "POST",
            "/providers/edfali/v1/verify",
            Some(&json!({
                "reference": format!("CONF-STMT-{index}"),
                "amount": "10.00",
                "phone": "0910000001",
                "currency": "LYD",
            })),
            &[],
        )
        .await;
        assert_eq!(reply.status, 200, "{}", reply.text());
        let otp = reply.json()["otp"].as_str().unwrap().to_owned();
        let confirm = send_with_headers(
            &app,
            "POST",
            "/providers/edfali/v1/confirm",
            Some(&json!({"reference": format!("CONF-STMT-{index}"), "otp": otp})),
            &[],
        )
        .await;
        assert_eq!(confirm.status, 200, "{}", confirm.text());
    }

    let first = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/statement?format=json&limit=1",
        None,
        &[],
    )
    .await;
    assert_eq!(first.status, 200, "{}", first.text());
    let first_json = first.json();
    assert_eq!(first_json["row_count"], 1);
    assert_eq!(first_json["truncated"], true);
    assert_eq!(first_json["total_count"], 3);
    let cursor = first_json["next_cursor"]
        .as_str()
        .expect("next_cursor")
        .to_owned();
    let checksum = first
        .headers
        .get("x-statement-sha256")
        .cloned()
        .expect("checksum header");
    assert_eq!(first_json["checksum_sha256"], checksum);
    let second = send_with_headers(
        &app,
        "GET",
        &format!("/providers/edfali/v1/statement?format=json&limit=1&cursor={cursor}"),
        None,
        &[],
    )
    .await;
    assert_eq!(second.status, 200, "{}", second.text());
    assert_eq!(second.json()["row_count"], 1);
    let second_json = second.json();
    let first_ref = first_json["lines"][0]["our_reference"].as_str().unwrap();
    let second_ref = second_json["lines"][0]["our_reference"].as_str().unwrap();
    assert_ne!(first_ref, second_ref);

    let xlsx = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/statement?format=xlsx",
        None,
        &[],
    )
    .await;
    assert_eq!(xlsx.status, 200);
    assert_eq!(&xlsx.body[..2], b"PK");
    assert!(xlsx
        .headers
        .get("content-type")
        .is_some_and(|value| value.contains("spreadsheetml")));

    let accept_json = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/statement",
        None,
        &[("accept", "application/json")],
    )
    .await;
    assert_eq!(accept_json.status, 200);
    assert_eq!(accept_json.json()["row_count"], 3);

    let bad_format = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/statement?format=xml",
        None,
        &[],
    )
    .await;
    assert_eq!(bad_format.status, 400);
    assert_eq!(bad_format.json()["code"], "INVALID_REQUEST");
    let bad_window = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/statement?from=2026-06-01T00:00:00.000Z&to=2026-01-01T00:00:00.000Z",
        None,
        &[],
    )
    .await;
    assert_eq!(bad_window.status, 400);
    assert_eq!(bad_window.json()["code"], "INVALID_WINDOW");

    // Idempotency: replay header, body/content-type conflict, cross-route canonical scope.
    let body = json!({"reference": "CONF-IDEM-1", "amount": "3.00", "phone": "0910000001", "currency": "LYD"});
    let first = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&body),
        &[("idempotency-key", "conf-idem-key")],
    )
    .await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert!(!first.headers.contains_key("idempotent-replayed"));
    let replay = send_with_headers(
        &app,
        "POST",
        "/rails/edfali/verify",
        Some(&body),
        &[("idempotency-key", "conf-idem-key")],
    )
    .await;
    assert_eq!(replay.status, 200, "{}", replay.text());
    assert_eq!(
        replay
            .headers
            .get("idempotent-replayed")
            .map(String::as_str),
        Some("true")
    );
    assert_eq!(replay.json(), first.json());
    let conflict = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({"reference": "CONF-IDEM-2", "amount": "3.00", "phone": "0910000001", "currency": "LYD"})),
        &[("idempotency-key", "conf-idem-key")],
    )
    .await;
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.json()["code"], "IDEMPOTENCY_CONFLICT");
    let content_type_conflict = send_raw_body(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        "text/plain",
        &body.to_string(),
    )
    .await;
    // Without an Idempotency-Key this is only a validation/parse path; with the key and a
    // different content type the persisted fingerprint must conflict.
    let _ = content_type_conflict;
    let content_type_conflict = {
        let builder = test::TestRequest::with_uri("/providers/edfali/v1/verify")
            .method(Method::POST)
            .peer_addr("127.0.0.1:12345".parse().expect("peer"))
            .header("content-type", "text/plain")
            .header("idempotency-key", "conf-idem-key")
            .payload(body.to_string());
        let response = app.call(builder.to_request()).await.expect("call");
        let status = response.status().as_u16();
        let bytes = test::read_body(response).await.to_vec();
        HeaderReply {
            status,
            headers: BTreeMap::new(),
            body: bytes,
        }
    };
    assert_eq!(
        content_type_conflict.status,
        409,
        "{}",
        content_type_conflict.text()
    );

    // Non-2xx outcomes are not cached: the claim is released so a corrected retry with the same
    // key executes normally instead of returning the earlier error or a conflict.
    let invalid = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({
            "reference": "CONF-IDEM-RETRY",
            "amount": "0",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[("idempotency-key", "conf-retry-key")],
    )
    .await;
    assert_eq!(invalid.status, 400, "{}", invalid.text());
    assert_eq!(invalid.json()["code"], "AMOUNT_INVALID");
    let retried = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/verify",
        Some(&json!({
            "reference": "CONF-IDEM-RETRY",
            "amount": "2.00",
            "phone": "0910000001",
            "currency": "LYD"
        })),
        &[("idempotency-key", "conf-retry-key")],
    )
    .await;
    assert_eq!(retried.status, 200, "{}", retried.text());
    assert!(!retried.headers.contains_key("idempotent-replayed"));
}

#[ntex::test]
async fn provider_credential_merchant_scope_denies_other_merchant_transactions_and_statements() {
    let config = Config {
        require_provider_auth: true,
        ..Config::test_config(":memory:")
    };
    let state = AppState::new(config).expect("state");
    let issued = fake_rails_rs::provider_auth::issue_credential(
        &state.db,
        &state.config.seeder_token,
        &fake_rails_rs::provider_auth::IssueInput {
            provider: "edfali".to_owned(),
            merchant_id: Some("merchant-a".to_owned()),
            execution_plane: "SANDBOX".to_owned(),
            label: Some("scope-test".to_owned()),
            scheme: Some("API_KEY".to_owned()),
            expires_in_seconds: None,
        },
    )
    .expect("issue");
    let stamp = fake_rails_rs::db::now_iso();
    for (id, reference, merchant) in [
        ("tx-scope-a", "REF-SCOPE-A", "merchant-a"),
        ("tx-scope-b", "REF-SCOPE-B", "merchant-b"),
    ] {
        fake_rails_rs::db::insert_transaction(
            &state.db,
            &fake_rails_rs::db::Transaction {
                id: id.to_owned(),
                gateway_code: "edfali".to_owned(),
                rail_code: "edfali".to_owned(),
                execution_plane: "SANDBOX".to_owned(),
                env: "SANDBOX".to_owned(),
                our_reference: reference.to_owned(),
                provider_reference: format!("PRV-{reference}"),
                network_reference: None,
                idempotency_key: None,
                requested_amount_wire: "10.0000".to_owned(),
                normalized_amount_lyd: "10.0000".to_owned(),
                settled_amount_lyd: Some("10.0000".to_owned()),
                gateway_fee_lyd: "0.1000".to_owned(),
                currency: "LYD".to_owned(),
                collection_mode: "OTP_PULL".to_owned(),
                customer_identifier_masked: None,
                expected_otp: None,
                merchant_id: Some(merchant.to_owned()),
                qr_payload: None,
                deep_link_url: None,
                redirect_url: None,
                account_id: None,
                held_amount_lyd: None,
                status: "PAID".to_owned(),
                assigned_fail_phase: None,
                assigned_failure_mode: None,
                inquiry_override_status: None,
                return_url: None,
                cancel_url: None,
                webhook_url: None,
                is_seeded_historical: 0,
                created_at: stamp.clone(),
                updated_at: stamp.clone(),
            },
        )
        .expect("insert transaction");
    }
    let app = service(state).await;
    let bearer = format!("Bearer {}", issued.token);
    let headers = [
        ("authorization", bearer.as_str()),
        ("x-pg-merchant-id", "merchant-a"),
    ];
    let denied = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/status/REF-SCOPE-B",
        None,
        &headers,
    )
    .await;
    assert_eq!(denied.status, 403, "{}", denied.text());
    assert_eq!(denied.json()["code"], "FORBIDDEN_CREDENTIAL");

    let denied_refund = send_with_headers(
        &app,
        "POST",
        "/providers/edfali/v1/refund",
        Some(&json!({"reference": "REF-SCOPE-B", "amount": "5.00", "currency": "LYD"})),
        &headers,
    )
    .await;
    assert_eq!(denied_refund.status, 403, "{}", denied_refund.text());
    assert_eq!(denied_refund.json()["code"], "FORBIDDEN_CREDENTIAL");

    let statement = send_with_headers(
        &app,
        "GET",
        "/providers/edfali/v1/statement?format=json",
        None,
        &headers,
    )
    .await;
    assert_eq!(statement.status, 200, "{}", statement.text());
    let text = statement.text();
    assert!(
        text.contains("REF-SCOPE-A"),
        "own transaction appears: {text}"
    );
    assert!(
        !text.contains("REF-SCOPE-B"),
        "other merchant transaction leaked: {text}"
    );
}
