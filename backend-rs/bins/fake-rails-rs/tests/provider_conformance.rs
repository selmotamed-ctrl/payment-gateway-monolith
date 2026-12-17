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
        "submit" => &["otp_confirm", "async_confirm", "inquiry"],
        "verify" => &["inquiry"],
        "cancel" => &["cancel"],
        "void" => &["void"],
        "capture" => &["capture"],
        "refund_full" | "reversal" => &["refund"],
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
