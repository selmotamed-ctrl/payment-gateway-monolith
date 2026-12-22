//! Sandbox emulated provider provisioning (P1-T04 / AD-06 / FR-A-14).
//!
//! Runs against the **SANDBOX** execution-plane database only (`EXECUTION_PLANE=SANDBOX` and,
//! when configured, `SANDBOX_DB_NAME`). It provisions all twenty provider families from the
//! committed emulator fixture catalogue and the versioned provider manifests:
//!
//! 1. verifies the database plane row and policy allow emulated providers;
//! 2. upserts the provider gateway/rail/route/version/flows/channels/status rules with
//!    `EMULATED_FAKE_RAILS` / `EMULATOR` classification and fixture provenance. Existing operator
//!    edits (suspended/retired status, route priority/cost/scope/status, rail blocked/help/logo)
//!    are preserved and an operator/official gateway with the same code is skipped and reported;
//! 3. issues independent provider credentials through the Fake Rails control plane, verifies them
//!    with the provider's credential-check contract, seals them with the Vault (`credential-set`
//!    key) and stores them in `credential_sets` as `VERIFIED`. No secret is derived from the core
//!    seeder token and no secret/ciphertext is ever logged;
//! 4. writes one `SANDBOX_PROVIDERS_PROVISIONED` audit row only when rows changed.
//!
//! The whole seed runs in one transaction under a PostgreSQL advisory lock, so concurrent reruns
//! are serialized and a failure rolls back every database change.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use pg_egress::{
    CallContext, EgressClient, EgressConfig, EgressPolicy, EgressRequest, GatewayAuthConfig,
    GatewayCredentials, HostAllowlist, RequestBody, SystemResolver, TokenKey,
};
use pg_provider_policy::{
    allowed_provider_classes, ExecutionPlane as PolicyExecutionPlane, PolicyContext, ProviderClass,
};
use pg_types::generated::enums;

use crate::routes::fake_rails_control::ControlEndpoint;
use crate::seed::blueprints::{
    self, normalize_route_scope, refresh_config_for, BlueprintAuth, BlueprintCatalogEntry,
    BlueprintEnvironment, BlueprintGateway, BlueprintRail, BlueprintRailRoute, Catalog,
};
use crate::seed::fake_rails::{
    allowed_hosts_for, provider_base_url, sdk_for_gateway, strip_one_trailing_slash,
};
use crate::seed::{ensure_schema_version, SeedError};

const SEED_ACTOR_EMAIL: &str = "gateway-admin@payment-gateway.internal";
const CREDENTIAL_SET_KEY: &str = "credential-set";
const PLATFORM_EXTERNAL_MERCHANT_ID: &str = "PLATFORM";
const PROVIDER_SOURCE: &str = "EMULATED_FAKE_RAILS";
const PROVENANCE: &str = "EMULATOR_FIXTURE";
const FIXTURE_REVISION_FALLBACK: &str = "2026-12-17.2";

const EMULATOR_PROVIDERS: &str = include_str!("data/emulator/providers.json");

/// The twenty provider manifests compiled into the seeder so contract metadata and webhook/auth
/// profiles come from the canonical manifest rather than hand-copied constants.
const MANIFESTS: [(&str, &str); 20] = [
    (
        "cbl_lypay",
        include_str!("../../../../../provider-contracts/cbl_lypay/v1/manifest.json"),
    ),
    (
        "dpay",
        include_str!("../../../../../provider-contracts/dpay/v1/manifest.json"),
    ),
    (
        "edfali",
        include_str!("../../../../../provider-contracts/edfali/v1/manifest.json"),
    ),
    (
        "evo_pay",
        include_str!("../../../../../provider-contracts/evo_pay/v1/manifest.json"),
    ),
    (
        "gpay_libya",
        include_str!("../../../../../provider-contracts/gpay_libya/v1/manifest.json"),
    ),
    (
        "hawelli",
        include_str!("../../../../../provider-contracts/hawelli/v1/manifest.json"),
    ),
    (
        "libyana",
        include_str!("../../../../../provider-contracts/libyana/v1/manifest.json"),
    ),
    (
        "masrefy",
        include_str!("../../../../../provider-contracts/masrefy/v1/manifest.json"),
    ),
    (
        "moamalat",
        include_str!("../../../../../provider-contracts/moamalat/v1/manifest.json"),
    ),
    (
        "mobicash",
        include_str!("../../../../../provider-contracts/mobicash/v1/manifest.json"),
    ),
    (
        "mpgs",
        include_str!("../../../../../provider-contracts/mpgs/v1/manifest.json"),
    ),
    (
        "mypay",
        include_str!("../../../../../provider-contracts/mypay/v1/manifest.json"),
    ),
    (
        "neompay",
        include_str!("../../../../../provider-contracts/neompay/v1/manifest.json"),
    ),
    (
        "numo_pay",
        include_str!("../../../../../provider-contracts/numo_pay/v1/manifest.json"),
    ),
    (
        "onepay",
        include_str!("../../../../../provider-contracts/onepay/v1/manifest.json"),
    ),
    (
        "plutu",
        include_str!("../../../../../provider-contracts/plutu/v1/manifest.json"),
    ),
    (
        "sadad",
        include_str!("../../../../../provider-contracts/sadad/v1/manifest.json"),
    ),
    (
        "sahara",
        include_str!("../../../../../provider-contracts/sahara/v1/manifest.json"),
    ),
    (
        "tlync",
        include_str!("../../../../../provider-contracts/tlync/v1/manifest.json"),
    ),
    (
        "yussor",
        include_str!("../../../../../provider-contracts/yussor/v1/manifest.json"),
    ),
];

/// Target execution plane of the emulated provider bootstrap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderSeedPlane {
    Sandbox,
    Live,
}

impl ProviderSeedPlane {
    /// Wire/SQL database plane value.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sandbox => "SANDBOX",
            Self::Live => "LIVE",
        }
    }

    /// The `GatewayEnvironmentType` used by child rows (`gateway_environments`, `gateway_auth`,
    /// `credential_sets`, `confirmation_channels.execution_plane`).
    #[must_use]
    pub fn gateway_environment(self) -> enums::GatewayEnvironmentType {
        match self {
            Self::Sandbox => enums::GatewayEnvironmentType::Sandbox,
            Self::Live => enums::GatewayEnvironmentType::Live,
        }
    }

    /// Environment variable holding the optional expected database name.
    #[must_use]
    pub fn db_name_env(self) -> &'static str {
        match self {
            Self::Sandbox => "SANDBOX_DB_NAME",
            Self::Live => "TESTING_LIVE_DB_NAME",
        }
    }

    /// Credential label suffix / audit identifiers.
    #[must_use]
    pub fn audit_action(self) -> &'static str {
        match self {
            Self::Sandbox => "SANDBOX_PROVIDERS_PROVISIONED",
            Self::Live => "TESTING_LIVE_EMULATOR_PROVIDERS_PROVISIONED",
        }
    }

    #[must_use]
    pub fn audit_entity(self) -> &'static str {
        match self {
            Self::Sandbox => "SANDBOX_PROVIDERS",
            Self::Live => "TESTING_LIVE_EMULATOR_PROVIDERS",
        }
    }

    #[must_use]
    pub fn summary_label(self) -> &'static str {
        match self {
            Self::Sandbox => "Sandbox providers",
            Self::Live => "Testing-Live emulator providers",
        }
    }
}

/// Options for the emulated provider bootstrap ([`seed_sandbox_providers`] or
/// [`seed_testing_live_providers`]).
#[derive(Clone)]
pub struct EmulatorProviderSeedOptions {
    /// Fake Rails public base URL used for provider endpoint base URLs.
    pub public_base_url: String,
    /// Browser-facing Fake Rails origin used for widget SDK URLs; defaults to the public base URL.
    pub browser_base_url: Option<String>,
    /// Additional allowed hosts for provider egress.
    pub allowed_hosts: Vec<String>,
    /// Optional guard: the database name must equal this value (`SANDBOX_DB_NAME` for Sandbox,
    /// `TESTING_LIVE_DB_NAME` for the testing-server Live bootstrap).
    pub target_db_name: Option<String>,
    /// Explicit Fake Rails control endpoint; defaults to the environment (`ControlEndpoint::from_env`).
    pub control: Option<ControlEndpoint>,
    /// Injectable credential provisioner (tests/stubs). Defaults to the Fake Rails HTTP client.
    pub provisioner: Option<Arc<dyn EmulatorCredentialProvisioner>>,
}

impl std::fmt::Debug for EmulatorProviderSeedOptions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EmulatorProviderSeedOptions")
            .field("public_base_url", &self.public_base_url)
            .field("browser_base_url", &self.browser_base_url)
            .field("allowed_hosts", &self.allowed_hosts)
            .field("target_db_name", &self.target_db_name)
            .field("has_control_endpoint", &self.control.is_some())
            .field("has_custom_provisioner", &self.provisioner.is_some())
            .finish()
    }
}

/// Backwards-compatible alias for the Sandbox-plane provider bootstrap options.
pub type SandboxProviderSeedOptions = EmulatorProviderSeedOptions;

impl Default for EmulatorProviderSeedOptions {
    fn default() -> Self {
        Self {
            public_base_url: "http://127.0.0.1:8444".to_owned(),
            browser_base_url: None,
            allowed_hosts: Vec::new(),
            target_db_name: None,
            control: None,
            provisioner: None,
        }
    }
}

impl EmulatorProviderSeedOptions {
    /// Reads `FAKE_RAILS_PUBLIC_BASE_URL`, `FAKE_RAILS_BROWSER_BASE_URL`,
    /// `FAKE_RAILS_ALLOWED_HOSTS` and the Sandbox target database guard (`SANDBOX_DB_NAME`).
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_env_for_plane(ProviderSeedPlane::Sandbox)
    }

    /// Reads the shared environment and the target database-name guard for `plane`
    /// (`SANDBOX_DB_NAME` or `TESTING_LIVE_DB_NAME`).
    #[must_use]
    pub fn from_env_for_plane(plane: ProviderSeedPlane) -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let public_base_url =
            var("FAKE_RAILS_PUBLIC_BASE_URL").unwrap_or_else(|| "http://127.0.0.1:8444".to_owned());
        let browser_base_url = var("FAKE_RAILS_BROWSER_BASE_URL");
        let allowed_hosts = var("FAKE_RAILS_ALLOWED_HOSTS")
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            public_base_url,
            browser_base_url,
            allowed_hosts,
            target_db_name: var(plane.db_name_env()),
            control: None,
            provisioner: None,
        }
    }

    fn browser_base(&self) -> String {
        match &self.browser_base_url {
            Some(value) if !value.trim().is_empty() => value.trim().to_owned(),
            _ => self.public_base_url.clone(),
        }
    }
}

/// An independent provider credential issued by Fake Rails' control plane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedEmulatorCredential {
    pub credential_id: String,
    pub key_id: String,
    pub secret: String,
    pub token: String,
    /// Deterministic per-credential HMAC webhook signing secret.
    pub webhook_secret: String,
    /// Active RSA webhook signing public key PEM (RSA providers only).
    pub webhook_public_key: Option<String>,
    /// Per-credential client certificate PEM issued by the emulator for `MUTUAL_TLS` providers.
    pub client_certificate: Option<String>,
    /// Matching private key PEM returned once at issue/rotate time and sealed in the core Vault.
    pub private_key: Option<String>,
}

/// Injectable provider credential issuance + verification contract.
#[async_trait]
pub trait EmulatorCredentialProvisioner: Send + Sync {
    /// Issue a new independent credential for one provider.
    async fn issue(&self, provider: &str, label: &str) -> Result<IssuedEmulatorCredential, String>;

    /// Exercise the provider credential-check contract with the supplied auth configuration and
    /// decrypted credential map.
    async fn verify(
        &self,
        provider: &str,
        gateway_auth: &Value,
        credentials: &BTreeMap<String, String>,
        provider_base_url: &str,
    ) -> Result<bool, String>;
}

/// Default HTTP provisioner that uses the Fake Rails control API and the shared egress client.
pub struct FakeRailsControlProvisioner {
    endpoint: ControlEndpoint,
    plane: ProviderSeedPlane,
}

impl FakeRailsControlProvisioner {
    #[must_use]
    pub fn new(endpoint: ControlEndpoint, plane: ProviderSeedPlane) -> Self {
        Self { endpoint, plane }
    }

    fn endpoint_for(options: &EmulatorProviderSeedOptions) -> ControlEndpoint {
        options
            .control
            .clone()
            .unwrap_or_else(ControlEndpoint::from_env)
    }
}

fn extra_provider_headers(
    provider: &str,
    credentials: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let header = |key: &str| {
        credentials
            .get(key)
            .filter(|value| !value.is_empty())
            .map(|value| (String::new(), value.clone()))
    };
    match provider {
        "sadad" => header("api_key")
            .map(|(_, value)| vec![("X-API-KEY".to_owned(), value)])
            .unwrap_or_default(),
        "moamalat" => header("MID")
            .map(|(_, value)| vec![("X-MID".to_owned(), value)])
            .unwrap_or_default(),
        "tlync" => header("store_id")
            .map(|(_, value)| vec![("X-Store-Id".to_owned(), value)])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[async_trait]
impl EmulatorCredentialProvisioner for FakeRailsControlProvisioner {
    async fn issue(&self, provider: &str, label: &str) -> Result<IssuedEmulatorCredential, String> {
        let path = format!("/v1/providers/{provider}/credentials");
        // Request the manifest's declared authentication scheme so MUTUAL_TLS providers receive a
        // freshly generated per-deployment client certificate/private key instead of a generic
        // API key credential.
        let scheme = manifest_map()
            .ok()
            .and_then(|manifests| {
                manifests
                    .get(provider)
                    .map(|(_, manifest)| manifest.clone())
            })
            .and_then(|manifest| {
                manifest["auth"]["profiles"][0]["type"]
                    .as_str()
                    .map(str::to_owned)
            })
            .filter(|value| {
                matches!(
                    value.as_str(),
                    "API_KEY"
                        | "PERMANENT_TOKEN"
                        | "BASIC"
                        | "TOKEN_ENDPOINT"
                        | "REQUEST_SIGNATURE"
                        | "MUTUAL_TLS"
                )
            })
            .unwrap_or_else(|| "API_KEY".to_owned());
        let body = json!({
            "provider": provider,
            "label": label,
            "scheme": scheme,
            "executionPlane": self.plane.as_str(),
            "plane": self.plane.as_str()
        });
        let response = self
            .endpoint
            .request_json_with_plane("POST", &path, Some(&body), Some(self.plane.as_str()))
            .await
            .map_err(|error| format!("{}: {}", error.code, error.message))?;
        let issued = parse_issue_response(&response)?;
        if scheme == "MUTUAL_TLS"
            && (issued.client_certificate.is_none() || issued.private_key.is_none())
        {
            return Err(format!(
                "Fake Rails credential response for {provider} is missing the generated clientCertificate/privateKey"
            ));
        }
        Ok(issued)
    }

    async fn verify(
        &self,
        provider: &str,
        gateway_auth: &Value,
        credentials: &BTreeMap<String, String>,
        provider_base_url: &str,
    ) -> Result<bool, String> {
        let mut auth_object = Map::new();
        auth_object.insert(
            "method".to_owned(),
            gateway_auth
                .get("method")
                .cloned()
                .unwrap_or_else(|| Value::String("API_KEY".to_owned())),
        );
        auth_object.insert(
            "apply".to_owned(),
            gateway_auth
                .get("authApply")
                .or_else(|| gateway_auth.get("apply"))
                .cloned()
                .unwrap_or_else(|| Value::String("HEADER".to_owned())),
        );
        if let Some(Value::Object(refresh)) = gateway_auth.get("refreshConfigJson") {
            for (key, value) in refresh {
                auth_object.insert(key.clone(), value.clone());
            }
        }
        let auth_config = GatewayAuthConfig::from_json(&Value::Object(auth_object))
            .map_err(|error| format!("gateway auth config: {error}"))?;
        let creds = GatewayCredentials::from_pairs(
            credentials
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        let url = format!(
            "{}/credential/check",
            provider_base_url.trim_end_matches('/')
        );
        let parsed = url::Url::parse(&url).map_err(|error| format!("provider URL: {error}"))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| "provider URL has no host".to_owned())?
            .to_owned();
        let port = parsed.port_or_known_default().unwrap_or(80);
        let allowed_hosts = [host.as_str()];
        let mut policy = EgressPolicy::new(HostAllowlist::new(&allowed_hosts));
        policy.allow_insecure_http = true;
        policy.allow_private_hosts = true;
        if port != 80 && port != 443 {
            policy.extra_ports.push(port);
        }
        let mut config = EgressConfig::new(policy, Arc::new(SystemResolver)).with_timeouts(
            Duration::from_secs(5),
            Duration::from_secs(10),
            Duration::from_secs(15),
        );
        if let Some(ca_path) = std::env::var("FAKE_RAILS_CA_CERT_PATH")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                std::env::var("FAKE_RAILS_CONTROL_CA_PATH")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            })
        {
            if let Ok(ca) = std::fs::read_to_string(ca_path) {
                if !ca.trim().is_empty() {
                    config = config.with_trust_root(ca);
                }
            }
        }
        let client = EgressClient::new(config).map_err(|error| error.to_string())?;
        // REQUEST_SIGNATURE canonicalisation needs a structured body; GET sends no body bytes,
        // but the signer still canonicalises the empty JSON object.
        let mut request = EgressRequest::new(reqwest::Method::GET, url)
            .with_timeout(Duration::from_secs(10))
            .with_body(RequestBody::Json(json!({})));
        request = request.with_header("x-pg-plane", self.plane.as_str());
        for (name, value) in extra_provider_headers(provider, credentials) {
            request = request.with_header(name, value);
        }
        let context = CallContext::new(
            &auth_config,
            &creds,
            TokenKey::new(
                format!("emulator-{provider}"),
                "emulator",
                self.plane.as_str(),
            ),
        )
        .with_header("x-pg-plane", self.plane.as_str());
        match client.request(&context, request).await {
            Ok(response) => Ok((200..300).contains(&response.status)),
            Err(error) => {
                let message = error.to_string();
                if message.contains("401") || message.contains("403") {
                    Ok(false)
                } else {
                    Err(message)
                }
            }
        }
    }
}

/// Parses a Fake Rails control credential issuance response. Older/mock responders that omit
/// `webhookSecret` fall back to the API secret; RSA providers expose `webhookPublicKey` for the
/// active runtime key.
fn parse_issue_response(response: &Value) -> Result<IssuedEmulatorCredential, String> {
    let credential = response.get("credential").unwrap_or(&Value::Null);
    let credential_id = credential
        .get("id")
        .or_else(|| response.get("id"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "credential response is missing the credential id".to_owned())?
        .to_owned();
    let key_id = response
        .get("keyId")
        .or_else(|| credential.get("keyId"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "credential response is missing keyId".to_owned())?
        .to_owned();
    let secret = response
        .get("secret")
        .or_else(|| response.get("apiSecret"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "credential response is missing the secret".to_owned())?
        .to_owned();
    let token = response
        .get("token")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map_or_else(|| format!("{key_id}.{secret}"), str::to_owned);
    let webhook_secret = response
        .get("webhookSecret")
        .or_else(|| credential.get("webhookSecret"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map_or_else(|| secret.clone(), str::to_owned);
    let webhook_public_key = response
        .get("webhookPublicKey")
        .or_else(|| credential.get("webhookPublicKey"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let client_certificate = response
        .get("clientCertificate")
        .or_else(|| response.get("certificate"))
        .or_else(|| credential.get("clientCertificate"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let private_key = response
        .get("privateKey")
        .or_else(|| credential.get("privateKey"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    Ok(IssuedEmulatorCredential {
        credential_id,
        key_id,
        secret,
        token,
        webhook_secret,
        webhook_public_key,
        client_certificate,
        private_key,
    })
}

/// A redacted provisioning summary; never contains a credential or ciphertext.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorProviderSeedSummary {
    pub providers: u32,
    pub created: u32,
    pub updated: u32,
    pub unchanged: u32,
    pub skipped: u32,
    pub collisions: Vec<String>,
    pub gateways: u64,
    pub rails: u64,
    pub rail_fields: u64,
    pub routes: u64,
    pub versions: u64,
    pub flows: u64,
    pub flow_steps: u64,
    pub status_rules: u64,
    pub channels: u64,
    pub credentials_created: u64,
    pub credentials_updated: u64,
    pub credentials_unchanged: u64,
    pub credential_checks: u64,
}

/// Backwards-compatible alias for the provider bootstrap summary.
pub type SandboxProviderSeedSummary = EmulatorProviderSeedSummary;

impl EmulatorProviderSeedSummary {
    /// One redacted summary line for logs/CLI.
    #[must_use]
    pub fn summary_line_for(&self, plane: ProviderSeedPlane) -> String {
        format!(
            "{} {}: {} families ({} created, {} updated, {} unchanged, {} skipped), \
             {} gateways, {} rails, {} routes, {} versions, {} flows, {} channels, \
             credentials {} created / {} updated / {} unchanged / {} verified; collisions: {}",
            plane.summary_label(),
            plane.as_str(),
            self.providers,
            self.created,
            self.updated,
            self.unchanged,
            self.skipped,
            self.gateways,
            self.rails,
            self.routes,
            self.versions,
            self.flows,
            self.channels,
            self.credentials_created,
            self.credentials_updated,
            self.credentials_unchanged,
            self.credential_checks,
            if self.collisions.is_empty() {
                "none".to_owned()
            } else {
                self.collisions.join("; ")
            }
        )
    }

    /// One redacted summary line for logs/CLI, retaining the existing Sandbox wording.
    #[must_use]
    pub fn summary_line(&self) -> String {
        self.summary_line_for(ProviderSeedPlane::Sandbox)
    }
}

/// Parses the embedded emulator fixture catalogue.
///
/// # Errors
/// Returns [`SeedError::Data`] when the committed fixture is malformed.
pub fn fixture_catalog() -> Result<Catalog, SeedError> {
    serde_json::from_str(EMULATOR_PROVIDERS)
        .map_err(|error| SeedError::Data(format!("seed data/emulator/providers.json: {error}")))
}

fn manifest_map() -> Result<BTreeMap<String, (String, Value)>, SeedError> {
    let mut out = BTreeMap::new();
    for (provider, raw) in MANIFESTS {
        let value: Value = serde_json::from_str(raw)
            .map_err(|error| SeedError::Data(format!("manifest {provider}: {error}")))?;
        out.insert(provider.to_owned(), (raw.to_owned(), value));
    }
    Ok(out)
}

/// Validates the fixture catalogue against the manifests (all 20 families, auth and webhook
/// signing profiles match).
///
/// # Errors
/// Returns [`SeedError::Data`] on any mismatch.
pub fn verify_fixture(
    catalog: &Catalog,
    manifests: &BTreeMap<String, (String, Value)>,
) -> Result<(), SeedError> {
    if catalog.catalogue.len() != manifests.len() {
        return Err(SeedError::Data(format!(
            "emulator fixture has {} provider families, expected {}",
            catalog.catalogue.len(),
            manifests.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for entry in &catalog.catalogue {
        let Some(gateway) = entry.gateways.first() else {
            return Err(SeedError::Data(format!(
                "emulator fixture {} has no gateway",
                entry.key
            )));
        };
        let provider = gateway.code.as_str();
        let Some((_, manifest)) = manifests.get(provider) else {
            return Err(SeedError::Data(format!(
                "emulator fixture provider {provider} has no manifest"
            )));
        };
        if !seen.insert(provider.to_owned()) {
            return Err(SeedError::Data(format!(
                "duplicate emulator provider {provider}"
            )));
        }
        let manifest_kind = manifest["provider"]["kind"].as_str().unwrap_or_default();
        if gateway.kind.as_str() != manifest_kind {
            return Err(SeedError::Data(format!(
                "emulator provider {provider} kind {} does not match manifest {manifest_kind}",
                gateway.kind.as_str()
            )));
        }
        let signing = &manifest["webhooks"]["signing"];
        let profile_id = signing["profileId"].as_str().unwrap_or_default();
        let profile = gateway
            .crypto_profiles
            .iter()
            .find(|profile| profile.name == profile_id)
            .ok_or_else(|| {
                SeedError::Data(format!(
                    "emulator provider {provider} is missing crypto profile {profile_id}"
                ))
            })?;
        if profile.algorithm.as_str() != signing["algorithm"].as_str().unwrap_or_default()
            || profile.canonicalization_mode.as_str()
                != signing["canonicalizationMode"].as_str().unwrap_or_default()
            || profile.output_encoding.as_str()
                != signing["outputEncoding"].as_str().unwrap_or_default()
        {
            return Err(SeedError::Data(format!(
                "emulator provider {provider} crypto profile {profile_id} does not match the manifest"
            )));
        }
        let webhook = gateway
            .channels
            .iter()
            .find(|channel| channel.kind == enums::ConfirmationChannelType::Webhook)
            .ok_or_else(|| {
                SeedError::Data(format!(
                    "emulator provider {provider} has no WEBHOOK confirmation channel"
                ))
            })?;
        if webhook.signature_header.as_deref() != signing["signatureHeader"].as_str() {
            return Err(SeedError::Data(format!(
                "emulator provider {provider} webhook signature header does not match the manifest"
            )));
        }
        if i64::from(webhook.timestamp_tolerance_sec)
            != signing["timestampToleranceSeconds"].as_i64().unwrap_or(0)
        {
            return Err(SeedError::Data(format!(
                "emulator provider {provider} webhook timestamp tolerance does not match the manifest"
            )));
        }
        if webhook.crypto_profile_name.as_deref() != Some(profile_id) {
            return Err(SeedError::Data(format!(
                "emulator provider {provider} webhook channel does not reference {profile_id}"
            )));
        }
    }
    for provider in manifests.keys() {
        if !seen.contains(provider) {
            return Err(SeedError::Data(format!(
                "manifest {provider} is missing from the emulator fixture"
            )));
        }
    }
    Ok(())
}

/* ------------------------------------------------------------------------- *
 * Credential entries
 * ------------------------------------------------------------------------- */

#[derive(Debug, Clone)]
struct PlainCredentialEntry {
    key: String,
    value: String,
    is_secret: bool,
}

fn push_entry(
    entries: &mut Vec<PlainCredentialEntry>,
    key: &str,
    value: impl Into<String>,
    is_secret: bool,
) {
    let value = value.into();
    if value.is_empty() {
        return;
    }
    if let Some(existing) = entries.iter_mut().find(|entry| entry.key == key) {
        existing.value = value;
        existing.is_secret = is_secret;
    } else {
        entries.push(PlainCredentialEntry {
            key: key.to_owned(),
            value,
            is_secret,
        });
    }
}

fn provider_cert_material(issued: &IssuedEmulatorCredential) -> Option<(&str, &str)> {
    match (
        issued.client_certificate.as_deref(),
        issued.private_key.as_deref(),
    ) {
        (Some(certificate), Some(key)) if !certificate.is_empty() && !key.is_empty() => {
            Some((certificate, key))
        }
        _ => None,
    }
}

fn build_credential_entries(
    provider: &str,
    manifest: &Value,
    issued: &IssuedEmulatorCredential,
    fixture_revision: &str,
) -> Vec<PlainCredentialEntry> {
    let profile = &manifest["auth"]["profiles"][0];
    let auth_type = profile["type"].as_str().unwrap_or("API_KEY");
    let credential_fields: Vec<&str> = profile["credentialFields"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let mut entries = Vec::new();
    // Provenance markers (non-secret, deterministic).
    push_entry(
        &mut entries,
        "__emulator_credential_id",
        issued.credential_id.clone(),
        false,
    );
    push_entry(
        &mut entries,
        "__emulator_key_id",
        issued.key_id.clone(),
        false,
    );
    push_entry(&mut entries, "__emulator_provider", provider, false);
    push_entry(
        &mut entries,
        "__emulator_fixture_revision",
        fixture_revision,
        false,
    );

    // Every provider has at least a webhook-signing secret stored under the runtime, Vault and
    // manifest-compatible names. The webhook secret is independent from the API secret.
    let add_common_secret = |entries: &mut Vec<PlainCredentialEntry>| {
        push_entry(entries, "secret", issued.secret.clone(), true);
        push_entry(
            entries,
            "webhook_secret",
            issued.webhook_secret.clone(),
            true,
        );
        push_entry(
            entries,
            "webhookSecret",
            issued.webhook_secret.clone(),
            true,
        );
    };

    match auth_type {
        "API_KEY" => {
            push_entry(&mut entries, "apiKey", issued.token.clone(), true);
            push_entry(&mut entries, "api_key", issued.token.clone(), true);
            push_entry(&mut entries, "api_secret", issued.secret.clone(), true);
            push_entry(&mut entries, "secret_key", issued.secret.clone(), true);
            add_common_secret(&mut entries);
            if credential_fields.contains(&"store_id") {
                push_entry(&mut entries, "store_id", issued.key_id.clone(), false);
            }
            if provider == "evo_pay" {
                if let Some(public_key) = issued.webhook_public_key.clone() {
                    push_entry(&mut entries, "publicKey", public_key.clone(), false);
                    push_entry(&mut entries, "PublicKey", public_key, false);
                }
            }
            if credential_fields.contains(&"api_secret")
                || matches!(
                    provider,
                    "dpay" | "hawelli" | "libyana" | "masrefy" | "numo_pay" | "plutu"
                )
            {
                push_entry(&mut entries, "api_secret", issued.secret.clone(), true);
            }
        }
        "PERMANENT_TOKEN" => {
            push_entry(&mut entries, "access_token", issued.token.clone(), true);
            push_entry(&mut entries, "accessToken", issued.token.clone(), true);
            push_entry(&mut entries, "token", issued.token.clone(), true);
            add_common_secret(&mut entries);
            if credential_fields.contains(&"api_key") {
                push_entry(&mut entries, "api_key", issued.key_id.clone(), false);
            }
        }
        "BASIC" => {
            push_entry(&mut entries, "username", issued.key_id.clone(), false);
            push_entry(&mut entries, "user", issued.key_id.clone(), false);
            push_entry(&mut entries, "password", issued.secret.clone(), true);
            push_entry(&mut entries, "pass", issued.secret.clone(), true);
            add_common_secret(&mut entries);
        }
        "TOKEN_ENDPOINT" => {
            push_entry(&mut entries, "client_id", issued.key_id.clone(), false);
            push_entry(&mut entries, "clientId", issued.key_id.clone(), false);
            push_entry(&mut entries, "client_secret", issued.secret.clone(), true);
            push_entry(&mut entries, "clientSecret", issued.secret.clone(), true);
            add_common_secret(&mut entries);
        }
        "REQUEST_SIGNATURE" => {
            add_common_secret(&mut entries);
            push_entry(&mut entries, "secret_key", issued.secret.clone(), true);
            push_entry(&mut entries, "api_secret", issued.secret.clone(), true);
            if provider == "moamalat" {
                push_entry(&mut entries, "merchant_id", issued.key_id.clone(), false);
                push_entry(&mut entries, "MID", issued.key_id.clone(), false);
                push_entry(&mut entries, "TID", issued.key_id.clone(), false);
                // The issued token is not guaranteed to be valid hex; core reads the UTF-8 secret.
                push_entry(&mut entries, "secret_encoding", "UTF8", false);
            } else {
                push_entry(&mut entries, "apiKey", issued.token.clone(), true);
                push_entry(&mut entries, "api_key", issued.token.clone(), true);
            }
        }
        "MUTUAL_TLS" => {
            add_common_secret(&mut entries);
            if let Some((cert, key)) = provider_cert_material(issued) {
                push_entry(&mut entries, "certificate", cert, true);
                push_entry(&mut entries, "cert", cert, true);
                push_entry(&mut entries, "mtlsCert", cert, true);
                push_entry(&mut entries, "client_certificate", cert, true);
                push_entry(&mut entries, "privateKey", key, true);
                push_entry(&mut entries, "key", key, true);
                push_entry(&mut entries, "mtlsKey", key, true);
                push_entry(&mut entries, "private_key", key, true);
            }
        }
        other => {
            add_common_secret(&mut entries);
            push_entry(&mut entries, "apiKey", issued.token.clone(), true);
            push_entry(&mut entries, "api_key", issued.token.clone(), true);
            let _ = other;
        }
    }
    entries
}

fn decrypt_existing_entries(
    vault: &pg_crypto::Vault<pg_crypto::vault::EnvironmentKeyResolver>,
    entries: &Value,
) -> Option<BTreeMap<String, String>> {
    let Value::Array(items) = entries else {
        return None;
    };
    let mut out = BTreeMap::new();
    for item in items {
        let Value::Object(entry) = item else {
            continue;
        };
        let Some(key) = entry.get("key").and_then(Value::as_str) else {
            continue;
        };
        let Some(value) = entry.get("value").and_then(Value::as_str) else {
            continue;
        };
        let is_secret = entry
            .get("isSecret")
            .or_else(|| entry.get("is_secret"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let plain = if is_secret {
            vault.decrypt_secret(value).ok()?
        } else {
            value.to_owned()
        };
        out.insert(key.to_owned(), plain);
    }
    Some(out)
}

fn seal_entries(
    vault: &pg_crypto::Vault<pg_crypto::vault::EnvironmentKeyResolver>,
    entries: &[PlainCredentialEntry],
) -> Result<Value, SeedError> {
    let mut sealed = Vec::with_capacity(entries.len());
    for entry in entries {
        let value = if entry.is_secret {
            vault
                .encrypt_secret(&entry.value, CREDENTIAL_SET_KEY)
                .map_err(|error| SeedError::Vault(error.to_string()))?
        } else {
            entry.value.clone()
        };
        sealed.push(json!({
            "key": entry.key,
            "type": "HEADER",
            "value": value,
            "isSecret": entry.is_secret,
            "secretVersion": 1
        }));
    }
    Ok(Value::Array(sealed))
}

/* ------------------------------------------------------------------------- *
 * Seeding helpers
 * ------------------------------------------------------------------------- */

fn json_text(value: &Value) -> Result<String, SeedError> {
    serde_json::to_string(value).map_err(|error| SeedError::Data(format!("json value: {error}")))
}

fn resolved_environment(
    gateway: &BlueprintGateway,
    base_url: &str,
    allowed_hosts: &[String],
    plane: ProviderSeedPlane,
) -> BlueprintEnvironment {
    let mut base_urls = Map::new();
    let target_env = plane.gateway_environment();
    let placeholders = gateway
        .environments
        .iter()
        .find(|environment| environment.env == target_env)
        .and_then(|environment| environment.base_urls.as_object())
        .cloned()
        .unwrap_or_default();
    if placeholders.is_empty() {
        base_urls.insert("api".to_owned(), Value::String(base_url.to_owned()));
        base_urls.insert("inquiry".to_owned(), Value::String(base_url.to_owned()));
    } else {
        for (key, value) in placeholders {
            let resolved = match value.as_str() {
                Some(text) if text.contains("__PROVIDER_BASE__") => {
                    text.replace("__PROVIDER_BASE__", base_url)
                }
                Some(text)
                    if text.starts_with("http") && value.as_str() != Some("__PROVIDER_BASE__") =>
                {
                    // Fixture URLs are placeholders; always point the emulator at Fake Rails.
                    base_url.to_owned()
                }
                Some(_) => base_url.to_owned(),
                None => "__PROVIDER_BASE__".to_owned(),
            };
            base_urls.insert(key, Value::String(resolved));
        }
    }
    BlueprintEnvironment {
        env: target_env,
        base_urls: Value::Object(base_urls),
        allowed_hosts: allowed_hosts.to_vec(),
        inbound_ip_allowlist: Vec::new(),
    }
}

fn emulator_refresh_config(
    auth: &BlueprintAuth,
    environment: &BlueprintEnvironment,
) -> Option<Value> {
    let mut refresh = refresh_config_for(auth, environment)?;
    if let Some(object) = refresh.as_object_mut() {
        // Token-endpoint providers advertise both the token endpoint and a refresh URL (the same
        // endpoint for client_credentials); core reads `token_endpoint`, refresh-token flows read
        // `refresh_url`.
        if let Some(token_endpoint) = object.get("token_endpoint").cloned() {
            object
                .entry("refresh_url".to_owned())
                .or_insert(token_endpoint);
        }
    }
    Some(refresh)
}

/// Merge the manifest's declared request-signature parameters into the fixture auth recipe.
///
/// The emulator catalog fixture carries the header names, algorithm and canonicalization mode,
/// but provider manifests are authoritative for secret/output encodings (for example Moamalat's
/// HEX key and HEX_UPPER output). Stored `gateway_auth.refresh_config_json` and the seed-time
/// credential check use the same merged recipe.
fn merge_manifest_signature_auth(auth: &mut BlueprintAuth, manifest: &Value) {
    let Some(signature) = manifest["auth"]["profiles"]
        .as_array()
        .and_then(|profiles| profiles.first())
        .and_then(|profile| profile.get("signature"))
    else {
        return;
    };
    if !signature.is_object() {
        return;
    }
    let map = auth
        .refresh_config_json
        .get_or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut();
    let Some(map) = map else {
        return;
    };
    let mut insert = |key: &str, value: Value| {
        if !value.is_null() {
            map.entry(key.to_owned()).or_insert(value);
        }
    };
    if let Some(value) = signature.get("secretEncoding").and_then(Value::as_str) {
        insert("secret_key_encoding", Value::String(value.to_owned()));
    }
    if let Some(value) = signature.get("outputEncoding").and_then(Value::as_str) {
        insert("output_encoding", Value::String(value.to_owned()));
    }
    if let Some(value) = signature.get("algorithm").and_then(Value::as_str) {
        insert("signature_algorithm", Value::String(value.to_owned()));
    }
    if let Some(value) = signature
        .get("canonicalizationMode")
        .and_then(Value::as_str)
    {
        insert("canonicalization_mode", Value::String(value.to_owned()));
    }
    if let Some(value) = signature.get("signatureHeader").and_then(Value::as_str) {
        insert("signature_header", Value::String(value.to_owned()));
    }
    if let Some(value) = signature.get("timestampHeader").and_then(Value::as_str) {
        insert("timestamp_header", Value::String(value.to_owned()));
    }
    if let Some(value) = signature
        .get("includedFields")
        .and_then(Value::as_array)
        .cloned()
    {
        insert("included_fields", Value::Array(value));
    }
    if let Some(value) = signature
        .get("excludedFields")
        .and_then(Value::as_array)
        .cloned()
    {
        insert("excluded_fields", Value::Array(value));
    }
}

fn auth_json_for_storage(
    auth: &BlueprintAuth,
    environment: &BlueprintEnvironment,
) -> Result<Value, SeedError> {
    let refresh = emulator_refresh_config(auth, environment);
    let mut object = Map::new();
    object.insert(
        "method".to_owned(),
        Value::String(auth.method.as_str().to_owned()),
    );
    object.insert(
        "authApply".to_owned(),
        Value::String(auth.auth_apply.as_str().to_owned()),
    );
    if let Some(Value::Object(refresh)) = refresh {
        object.insert("refreshConfigJson".to_owned(), Value::Object(refresh));
    }
    Ok(Value::Object(object))
}

async fn rail_row_id(conn: &mut PgConnection, code: &str) -> Result<Option<Uuid>, SeedError> {
    Ok(sqlx::query_scalar("SELECT id FROM rails WHERE code = $1")
        .bind(code)
        .fetch_optional(&mut *conn)
        .await?)
}

/// Builds a bilingual checkout help-guide document for rails inserted by the Sandbox provider
/// seed (OD/help coverage). Existing guides are preserved by `COALESCE`, so operators keep their
/// edited copy.
fn rail_help_guide(rail: &BlueprintRail) -> Value {
    let required_ar: Vec<String> = rail
        .fields
        .iter()
        .filter(|field| field.required && !field.label_ar.trim().is_empty())
        .map(|field| field.label_ar.trim().to_owned())
        .collect();
    let required_en: Vec<String> = rail
        .fields
        .iter()
        .filter(|field| field.required && !field.label_en.trim().is_empty())
        .map(|field| field.label_en.trim().to_owned())
        .collect();
    let mut steps_ar = Vec::new();
    if !rail.instructions_ar.trim().is_empty() {
        steps_ar.push(rail.instructions_ar.trim().to_owned());
    } else {
        steps_ar.push(format!(
            "املأ بيانات الدفع المطلوبة لاستخدام {}.",
            rail.name_ar
        ));
    }
    if !required_ar.is_empty() {
        steps_ar.push(format!("أدخل الحقول المطلوبة: {}.", required_ar.join("، ")));
    }
    steps_ar.push("اضغط زر المتابعة وأكمل التأكيد كما يظهر على صفحة الدفع.".to_owned());
    steps_ar.push("إذا طُلب رمز تحقق أو موافقة من التطبيق فأكملها خلال المهلة المعروضة.".to_owned());

    let mut steps_en = Vec::new();
    if !rail.instructions_en.trim().is_empty() {
        steps_en.push(rail.instructions_en.trim().to_owned());
    } else {
        steps_en.push(format!(
            "Enter the payment details required for {}.",
            rail.name_en
        ));
    }
    if !required_en.is_empty() {
        steps_en.push(format!(
            "Complete the required fields: {}.",
            required_en.join(", ")
        ));
    }
    steps_en
        .push("Press continue and complete confirmation as shown on the checkout page.".to_owned());
    steps_en.push(
        "If an OTP or app approval is requested, finish it within the displayed timeout."
            .to_owned(),
    );

    let prerequisites_ar = if required_ar.is_empty() {
        vec!["رقم الهاتف أو حساب المزوّد النشط".to_owned()]
    } else {
        required_ar
    };
    let prerequisites_en = if required_en.is_empty() {
        vec!["An active mobile number or provider account".to_owned()]
    } else {
        required_en
    };

    serde_json::json!({
        "steps_ar": steps_ar,
        "steps_en": steps_en,
        "prerequisites_ar": prerequisites_ar,
        "prerequisites_en": prerequisites_en,
        "troubleshooting_ar": [
            {
                "q_ar": "فشلت عملية الدفع أو انتهت مهلتها",
                "a_ar": "لا تعد الدفع قبل التحقق من حالة العملية؛ فإن ظهر خصم فتواصل مع الدعم مع رقم المرجع."
            },
            {
                "q_ar": "رفض رمز التحقق",
                "a_ar": "تحقق من الرمز المرسل إلى هاتفك وأعد إدخاله ضمن عدد المحاولات المسموح بها."
            }
        ],
        "troubleshooting_en": [
            {
                "q_en": "The payment failed or timed out",
                "a_en": "Do not pay again before checking the payment status; if you were charged, contact support with the payment reference."
            },
            {
                "q_en": "The verification code was rejected",
                "a_en": "Check the code sent to your phone and re-enter it within the allowed number of attempts."
            }
        ]
    })
}

async fn seed_rail(
    conn: &mut PgConnection,
    blueprint: &BlueprintCatalogEntry,
    rail: &BlueprintRail,
    capabilities: &str,
    fixture_revision: &str,
    summary: &mut EmulatorProviderSeedSummary,
) -> Result<Uuid, SeedError> {
    let metadata = json_text(&json!({
        "blueprintKey": blueprint.key,
        "emulatorFixture": true,
        "fixtureRevision": fixture_revision,
        "collectionModes": blueprint.collection_modes,
    }))?;
    let sub_modes = json_text(
        &serde_json::to_value(&rail.sub_modes)
            .map_err(|error| SeedError::Data(format!("rail subModes: {error}")))?,
    )?;
    let help_guide = json_text(&rail_help_guide(rail))?;
    let existing: Option<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, metadata ->> 'fixtureRevision' FROM rails WHERE code = $1")
            .bind(&rail.code)
            .fetch_optional(&mut *conn)
            .await?;
    let unchanged = existing
        .as_ref()
        .is_some_and(|(_, revision)| revision.as_deref() == Some(fixture_revision));
    let rail_id = if let Some((id, _)) = existing {
        if !unchanged {
            // Preserve operator-owned rail flags (blocked/help guide/logo/display order/refund window).
            sqlx::query(
                r#"UPDATE rails SET
                     name_ar = $2,
                     name_en = $3,
                     collection_mode = $4::"CollectionMode",
                     sub_modes = $5::jsonb,
                     min_amount = $6,
                     max_amount = $7,
                     capabilities = $8::jsonb,
                     instructions_ar = $9,
                     instructions_en = $10,
                     help_guide_json = COALESCE(help_guide_json, $12::jsonb),
                     metadata = $11::jsonb,
                     updated_at = now()
                   WHERE id = $1"#,
            )
            .bind(id)
            .bind(&rail.name_ar)
            .bind(&rail.name_en)
            .bind(rail.collection_mode)
            .bind(&sub_modes)
            .bind(rail.min_amount)
            .bind(rail.max_amount)
            .bind(capabilities)
            .bind(&rail.instructions_ar)
            .bind(&rail.instructions_en)
            .bind(&metadata)
            .bind(&help_guide)
            .execute(&mut *conn)
            .await?;
        }
        id
    } else {
        let id = Uuid::now_v7();
        sqlx::query(
            r#"INSERT INTO rails
                 (id, updated_at, code, name_ar, name_en, collection_mode, sub_modes, currency,
                  min_amount, max_amount, blocked, capabilities, instructions_ar, instructions_en,
                  help_guide_json, metadata)
               VALUES ($1, now(), $2, $3, $4, $5::"CollectionMode", $6::jsonb, 'LYD',
                       $7, $8, false, $9::jsonb, $10, $11, $12::jsonb, $13::jsonb)"#,
        )
        .bind(id)
        .bind(&rail.code)
        .bind(&rail.name_ar)
        .bind(&rail.name_en)
        .bind(rail.collection_mode)
        .bind(&sub_modes)
        .bind(rail.min_amount)
        .bind(rail.max_amount)
        .bind(capabilities)
        .bind(&rail.instructions_ar)
        .bind(&rail.instructions_en)
        .bind(&help_guide)
        .bind(&metadata)
        .execute(&mut *conn)
        .await?;
        id
    };
    summary.rails += 1;
    summary.rail_fields += rail.fields.len() as u64;
    if unchanged {
        return Ok(rail_id);
    }

    for field in &rail.fields {
        sqlx::query(
            r#"INSERT INTO rail_fields
                 (id, updated_at, rail_id, key, type, checksum, label_ar, label_en,
                  placeholder_ar, placeholder_en, regex, min_length, max_length, min_val,
                  max_val, options_json, required, order_index, sensitivity)
               VALUES ($1, now(), $2, $3, $4::"RailFieldType", $5::"ChecksumType", $6, $7,
                       $8, $9, $10, $11, $12, $13, $14, $15::jsonb, $16, $17,
                       $18::"RailFieldSensitivity")
               ON CONFLICT (rail_id, key) DO UPDATE SET
                 type = EXCLUDED.type,
                 checksum = EXCLUDED.checksum,
                 label_ar = EXCLUDED.label_ar,
                 label_en = EXCLUDED.label_en,
                 placeholder_ar = EXCLUDED.placeholder_ar,
                 placeholder_en = EXCLUDED.placeholder_en,
                 regex = EXCLUDED.regex,
                 min_length = EXCLUDED.min_length,
                 max_length = EXCLUDED.max_length,
                 min_val = EXCLUDED.min_val,
                 max_val = EXCLUDED.max_val,
                 options_json = EXCLUDED.options_json,
                 required = EXCLUDED.required,
                 order_index = EXCLUDED.order_index,
                 sensitivity = EXCLUDED.sensitivity,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(rail_id)
        .bind(&field.key)
        .bind(field.kind)
        .bind(field.checksum.unwrap_or(enums::ChecksumType::None))
        .bind(&field.label_ar)
        .bind(&field.label_en)
        .bind(&field.placeholder_ar)
        .bind(&field.placeholder_en)
        .bind(&field.regex)
        .bind(field.min_length)
        .bind(field.max_length)
        .bind(field.min_val)
        .bind(field.max_val)
        .bind(
            field
                .options_json
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|error| SeedError::Data(format!("rail field options: {error}")))?,
        )
        .bind(field.required)
        .bind(field.order_index)
        .bind(field.sensitivity)
        .execute(&mut *conn)
        .await?;
    }
    Ok(rail_id)
}

async fn seed_route(
    conn: &mut PgConnection,
    rail_id: Uuid,
    gateway_id: Uuid,
    gateway_code: &str,
    route: &BlueprintRailRoute,
    browser_base: &str,
    summary: &mut EmulatorProviderSeedSummary,
) -> Result<(), SeedError> {
    let cost_model = json_text(&route.cost_model)?;
    let mismatch = json_text(&route.mismatch_policy)?;
    let scope = json_text(&normalize_route_scope(&route.scope))?;
    // Existing routes are operator-tunable fixtures; never rewrite priority/cost/scope/status on
    // rerun. Only insert a missing route.
    let inserted: Option<Uuid> = sqlx::query_scalar(
        r#"INSERT INTO rail_routes
             (id, updated_at, rail_id, gateway_id, credential_policy, priority,
              routing_strategy, weight, cost_model, mismatch_policy, min_amount, max_amount,
              daily_cap_amount, status, health_state, maintenance_windows, scope,
              provider_source, provider_environment)
           VALUES ($1, now(), $2, $3, $4::"CredentialPolicy", $5,
                   $6::"RoutingStrategy", $7, $8::jsonb, $9::jsonb, $10, $11, $12,
                   $13::"RouteStatus", $14::"HealthState", '[]'::jsonb, $15::jsonb,
                   'EMULATED_FAKE_RAILS'::"ProviderSource", 'EMULATOR'::"ProviderEnvironment")
           ON CONFLICT (rail_id, gateway_id, credential_policy) DO NOTHING
           RETURNING id"#,
    )
    .bind(Uuid::now_v7())
    .bind(rail_id)
    .bind(gateway_id)
    .bind(route.credential_policy)
    .bind(route.priority)
    .bind(
        route
            .routing_strategy
            .unwrap_or(enums::RoutingStrategy::EffectiveCost),
    )
    .bind(route.weight.unwrap_or(100))
    .bind(&cost_model)
    .bind(&mismatch)
    .bind(route.min_amount)
    .bind(route.max_amount)
    .bind(route.daily_cap_amount)
    .bind(route.status)
    .bind(route.health_state)
    .bind(&scope)
    .fetch_optional(&mut *conn)
    .await?;
    summary.routes += 1;
    let route_id = match inserted {
        Some(id) => id,
        None => {
            sqlx::query_scalar(
                "SELECT id FROM rail_routes WHERE rail_id = $1 AND gateway_id = $2 \
             AND credential_policy = $3::\"CredentialPolicy\" LIMIT 1",
            )
            .bind(rail_id)
            .bind(gateway_id)
            .bind(route.credential_policy)
            .fetch_one(&mut *conn)
            .await?
        }
    };

    if let Some(policy) = &route.poll_policy {
        let backoff = json_text(&policy.backoff_seconds)?;
        let stop = json_text(&policy.stop_on_states)?;
        sqlx::query(
            r#"INSERT INTO poll_policies
                 (id, updated_at, route_id, first_after_seconds, backoff_seconds,
                  max_duration_seconds, stop_on_states)
               VALUES ($1, now(), $2, $3, $4::jsonb, $5, $6::jsonb)
               ON CONFLICT (route_id) DO NOTHING"#,
        )
        .bind(Uuid::now_v7())
        .bind(route_id)
        .bind(policy.first_after_seconds)
        .bind(&backoff)
        .bind(policy.max_duration_seconds)
        .bind(&stop)
        .execute(&mut *conn)
        .await?;
    }

    if let Some(widget) = &route.widget {
        let origin = strip_one_trailing_slash(browser_base).to_owned();
        let script_url =
            sdk_for_gateway(gateway_code).map(|script| json!([format!("{origin}/sdk/{script}")]));
        let script_urls = match &script_url {
            Some(value) => json_text(value)?,
            None => json_text(&widget.script_urls)?,
        };
        let allowed_origins = match &script_url {
            Some(_) => json_text(&json!([origin]))?,
            None => json_text(&widget.allowed_origins)?,
        };
        let csp_additions = match &script_url {
            Some(_) => Some(format!("frame-src {origin}")),
            None => widget.csp_additions.clone(),
        };
        sqlx::query(
            r#"INSERT INTO widget_definitions
                 (id, updated_at, route_id, kind, sdk_driver, script_urls, script_sri_hashes,
                  config_template, callbacks_map, allowed_origins, iframe_sandbox_attrs,
                  csp_additions)
               VALUES ($1, now(), $2, $3::"WidgetKind", $4, $5::jsonb, '[]'::jsonb, $6::jsonb,
                       $7::jsonb, $8::jsonb, $9::jsonb, $10)
               ON CONFLICT (route_id) DO NOTHING"#,
        )
        .bind(Uuid::now_v7())
        .bind(route_id)
        .bind(widget.kind)
        .bind(&widget.sdk_driver)
        .bind(&script_urls)
        .bind(json_text(&widget.config_template)?)
        .bind(json_text(&widget.callbacks_map)?)
        .bind(&allowed_origins)
        .bind(json_text(&widget.iframe_sandbox_attrs)?)
        .bind(&csp_additions)
        .execute(&mut *conn)
        .await?;
    }

    if let Some(redirect) = &route.redirect {
        sqlx::query(
            r#"INSERT INTO redirect_definitions
                 (id, updated_at, route_id, method, url_source_output, form_fields_output,
                  target, return_method_expected, return_params_map)
               VALUES ($1, now(), $2, $3::"RedirectMethod", $4, $5,
                       $6::"RedirectTarget", $7::"ReturnMethod", $8::jsonb)
               ON CONFLICT (route_id) DO NOTHING"#,
        )
        .bind(Uuid::now_v7())
        .bind(route_id)
        .bind(redirect.method)
        .bind(&redirect.url_source_output)
        .bind(&redirect.form_fields_output)
        .bind(redirect.target)
        .bind(redirect.return_method_expected)
        .bind(json_text(&redirect.return_params_map)?)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

struct VersionSeedInput<'a> {
    blueprint: &'a BlueprintCatalogEntry,
    gateway: &'a BlueprintGateway,
    environment: &'a BlueprintEnvironment,
    auth: &'a BlueprintAuth,
    browser_base: &'a str,
}

async fn seed_version_children(
    conn: &mut PgConnection,
    input: VersionSeedInput<'_>,
    gateway_id: Uuid,
    force_rebuild: bool,
    actor: Uuid,
    summary: &mut EmulatorProviderSeedSummary,
) -> Result<Uuid, SeedError> {
    let VersionSeedInput {
        blueprint,
        gateway,
        environment,
        auth,
        browser_base,
    } = input;
    let settings = gateway.typed_settings()?;
    let snapshot = blueprints::snapshot_for(blueprint, gateway)?;
    let hash = blueprints::content_hash(&blueprint.key, &gateway.code);

    let existing_version: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, snapshot_ciphertext, content_hash FROM gateway_versions \
         WHERE content_hash = $1 OR (gateway_id = $2 AND version_number = 1) LIMIT 1",
    )
    .bind(&hash)
    .bind(gateway_id)
    .fetch_optional(&mut *conn)
    .await?;

    // Determine whether the existing version already matches this fixture. The caller triggers a
    // child rebuild when the gateway metadata fixture revision changed; here we compare snapshot
    // text/hash and verify child row existence.
    let existing_version_id = existing_version.as_ref().map(|(id, _, _)| *id);
    let snapshot_matches =
        existing_version
            .as_ref()
            .is_some_and(|(_, snapshot_text, stored_hash)| {
                snapshot_text == &snapshot && stored_hash == &hash
            });
    let has_flows: bool = if let Some(version_id) = existing_version_id {
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM flows WHERE gateway_version_id = $1)")
            .bind(version_id)
            .fetch_one(&mut *conn)
            .await?
    } else {
        false
    };
    let rebuild = force_rebuild || !snapshot_matches || !has_flows;

    let version_id = if let Some((id, _, _)) = existing_version {
        if rebuild {
            sqlx::query(
                "UPDATE gateway_versions SET snapshot_ciphertext = $2, content_hash = $3, \
                 state = 'LIVE'::\"GatewayVersionState\", change_note = $4, updated_at = now() \
                 WHERE id = $1",
            )
            .bind(id)
            .bind(&snapshot)
            .bind(&hash)
            .bind(format!("Seeded emulator fixture '{}'.", blueprint.key))
            .execute(&mut *conn)
            .await?;
        }
        id
    } else {
        let id = Uuid::now_v7();
        sqlx::query(
            r#"INSERT INTO gateway_versions
                 (id, updated_at, gateway_id, version_number, snapshot_ciphertext, content_hash,
                  state, created_by, change_note)
               VALUES ($1, now(), $2, 1, $3, $4, 'LIVE'::"GatewayVersionState", $5, $6)"#,
        )
        .bind(id)
        .bind(gateway_id)
        .bind(&snapshot)
        .bind(&hash)
        .bind(actor)
        .bind(format!("Seeded emulator fixture '{}'.", blueprint.key))
        .execute(&mut *conn)
        .await?;
        id
    };
    summary.versions += 1;

    if !rebuild {
        // Already seeded and unchanged; do not rewrite rows or bump any version.
        let flow_steps: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM flow_steps s JOIN flows f ON f.id = s.flow_id \
             WHERE f.gateway_version_id = $1",
        )
        .bind(version_id)
        .fetch_one(&mut *conn)
        .await?;
        let flows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM flows WHERE gateway_version_id = $1")
                .bind(version_id)
                .fetch_one(&mut *conn)
                .await?;
        let rules: i64 =
            sqlx::query_scalar("SELECT count(*) FROM status_rules WHERE gateway_version_id = $1")
                .bind(version_id)
                .fetch_one(&mut *conn)
                .await?;
        let channels: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM confirmation_channels WHERE gateway_version_id = $1",
        )
        .bind(version_id)
        .fetch_one(&mut *conn)
        .await?;
        summary.flows += flows as u64;
        summary.flow_steps += flow_steps as u64;
        summary.status_rules += rules as u64;
        summary.channels += channels as u64;
        return Ok(version_id);
    }

    sqlx::query(
        r#"INSERT INTO gateway_environments
             (id, updated_at, gateway_version_id, env, base_urls, allowed_hosts,
              inbound_ip_allowlist, outbound_egress_ips, enabled)
           VALUES ($1, now(), $2, $3::"GatewayEnvironmentType", $4::jsonb, $5::jsonb,
                   $6::jsonb, '[]'::jsonb, true)
           ON CONFLICT (gateway_version_id, env) DO UPDATE SET
             base_urls = EXCLUDED.base_urls,
             allowed_hosts = EXCLUDED.allowed_hosts,
             inbound_ip_allowlist = EXCLUDED.inbound_ip_allowlist,
             outbound_egress_ips = '[]'::jsonb,
             enabled = true,
             updated_at = now()"#,
    )
    .bind(Uuid::now_v7())
    .bind(version_id)
    .bind(environment.env)
    .bind(json_text(&environment.base_urls)?)
    .bind(json_text(
        &serde_json::to_value(&environment.allowed_hosts)
            .map_err(|error| SeedError::Data(format!("allowed hosts: {error}")))?,
    )?)
    .bind(json_text(
        &serde_json::to_value(&environment.inbound_ip_allowlist)
            .map_err(|error| SeedError::Data(format!("inbound allowlist: {error}")))?,
    )?)
    .execute(&mut *conn)
    .await?;

    let refresh = emulator_refresh_config(auth, environment);
    match refresh {
        Some(config) => {
            sqlx::query(
                r#"INSERT INTO gateway_auth
                     (id, updated_at, gateway_version_id, env, method, auth_apply,
                      refresh_config_json)
                   VALUES ($1, now(), $2, $3, $4::"AuthMethod", $5::"AuthApply", $6::jsonb)
                   ON CONFLICT (gateway_version_id, env) DO UPDATE SET
                     method = EXCLUDED.method,
                     auth_apply = EXCLUDED.auth_apply,
                     refresh_config_json = EXCLUDED.refresh_config_json,
                     updated_at = now()"#,
            )
            .bind(Uuid::now_v7())
            .bind(version_id)
            .bind(environment.env.as_str())
            .bind(auth.method)
            .bind(auth.auth_apply)
            .bind(json_text(&config)?)
            .execute(&mut *conn)
            .await?;
        }
        None => {
            sqlx::query(
                r#"INSERT INTO gateway_auth
                     (id, updated_at, gateway_version_id, env, method, auth_apply,
                      refresh_config_json)
                   VALUES ($1, now(), $2, $3, $4::"AuthMethod", $5::"AuthApply", NULL)
                   ON CONFLICT (gateway_version_id, env) DO UPDATE SET
                     method = EXCLUDED.method,
                     auth_apply = EXCLUDED.auth_apply,
                     refresh_config_json = NULL,
                     updated_at = now()"#,
            )
            .bind(Uuid::now_v7())
            .bind(version_id)
            .bind(environment.env.as_str())
            .bind(auth.method)
            .bind(auth.auth_apply)
            .execute(&mut *conn)
            .await?;
        }
    }

    sqlx::query(
        r#"INSERT INTO gateway_settings
             (id, updated_at, gateway_version_id, amount_scale, amount_precision, amount_rounding,
              amount_format, reference_format, session_ttl_seconds, otp_ttl_seconds,
              otp_resend_cooldown_seconds, max_otp_attempts, supports_status_check,
              status_check_min_age_seconds, supports_idempotency_key, supports_cancel, timeout_ms,
              max_response_bytes, gateway_timezone)
           VALUES ($1, now(), $2, $3, $4, $5, $6, $7::jsonb, $8, $9, $10, $11, $12, $13, $14,
                   $15, $16, $17, $18)
           ON CONFLICT (gateway_version_id) DO UPDATE SET
             amount_scale = EXCLUDED.amount_scale,
             amount_precision = EXCLUDED.amount_precision,
             amount_rounding = EXCLUDED.amount_rounding,
             amount_format = EXCLUDED.amount_format,
             reference_format = EXCLUDED.reference_format,
             session_ttl_seconds = EXCLUDED.session_ttl_seconds,
             otp_ttl_seconds = EXCLUDED.otp_ttl_seconds,
             otp_resend_cooldown_seconds = EXCLUDED.otp_resend_cooldown_seconds,
             max_otp_attempts = EXCLUDED.max_otp_attempts,
             supports_status_check = EXCLUDED.supports_status_check,
             status_check_min_age_seconds = EXCLUDED.status_check_min_age_seconds,
             supports_idempotency_key = EXCLUDED.supports_idempotency_key,
             supports_cancel = EXCLUDED.supports_cancel,
             timeout_ms = EXCLUDED.timeout_ms,
             max_response_bytes = EXCLUDED.max_response_bytes,
             gateway_timezone = EXCLUDED.gateway_timezone,
             updated_at = now()"#,
    )
    .bind(Uuid::now_v7())
    .bind(version_id)
    .bind(settings.amount_scale)
    .bind(settings.amount_precision)
    .bind(&settings.amount_rounding)
    .bind(&settings.amount_format)
    .bind(json_text(&settings.reference_format)?)
    .bind(settings.session_ttl_seconds)
    .bind(settings.otp_ttl_seconds)
    .bind(settings.otp_resend_cooldown_seconds)
    .bind(settings.max_otp_attempts)
    .bind(settings.supports_status_check)
    .bind(settings.status_check_min_age_seconds)
    .bind(settings.supports_idempotency_key)
    .bind(settings.supports_cancel)
    .bind(settings.timeout_ms)
    .bind(settings.max_response_bytes)
    .bind(&settings.gateway_timezone)
    .execute(&mut *conn)
    .await?;

    let mut profile_names = Vec::with_capacity(gateway.crypto_profiles.len());
    for profile in &gateway.crypto_profiles {
        profile_names.push(profile.name.clone());
        sqlx::query(
            r#"INSERT INTO crypto_profiles
                 (id, updated_at, gateway_version_id, name, purpose, algorithm, secret_key_ref,
                  secret_key_encoding, canonicalization_mode, template_string, included_fields,
                  excluded_fields, output_encoding)
               VALUES ($1, now(), $2, $3, $4::"CryptoPurpose", $5::"CryptoAlgorithm", $6,
                       $7::"SecretKeyEncoding", $8::"CanonicalizationMode", $9, $10::jsonb,
                       $11::jsonb, $12::"OutputEncoding")
               ON CONFLICT (gateway_version_id, name) DO UPDATE SET
                 purpose = EXCLUDED.purpose,
                 algorithm = EXCLUDED.algorithm,
                 secret_key_ref = EXCLUDED.secret_key_ref,
                 secret_key_encoding = EXCLUDED.secret_key_encoding,
                 canonicalization_mode = EXCLUDED.canonicalization_mode,
                 template_string = EXCLUDED.template_string,
                 included_fields = EXCLUDED.included_fields,
                 excluded_fields = EXCLUDED.excluded_fields,
                 output_encoding = EXCLUDED.output_encoding,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(&profile.name)
        .bind(profile.purpose)
        .bind(profile.algorithm)
        .bind(&profile.secret_key_ref)
        .bind(profile.secret_key_encoding)
        .bind(profile.canonicalization_mode)
        .bind(&profile.template_string)
        .bind(json_text(
            &serde_json::to_value(&profile.included_fields)
                .map_err(|error| SeedError::Data(format!("included fields: {error}")))?,
        )?)
        .bind(json_text(
            &serde_json::to_value(&profile.excluded_fields)
                .map_err(|error| SeedError::Data(format!("excluded fields: {error}")))?,
        )?)
        .bind(profile.output_encoding)
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query(
        "DELETE FROM crypto_profiles WHERE gateway_version_id = $1 \
         AND NOT (name = ANY($2::text[]))",
    )
    .bind(version_id)
    .bind(&profile_names)
    .execute(&mut *conn)
    .await?;

    // Rebuild flows/status rules for the fixture version.
    sqlx::query(
        "DELETE FROM step_outputs WHERE step_id IN ( \
           SELECT id FROM flow_steps WHERE flow_id IN ( \
             SELECT id FROM flows WHERE gateway_version_id = $1))",
    )
    .bind(version_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "DELETE FROM step_parameters WHERE step_id IN ( \
           SELECT id FROM flow_steps WHERE flow_id IN ( \
             SELECT id FROM flows WHERE gateway_version_id = $1))",
    )
    .bind(version_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "DELETE FROM flow_steps WHERE flow_id IN ( \
           SELECT id FROM flows WHERE gateway_version_id = $1)",
    )
    .bind(version_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM flows WHERE gateway_version_id = $1")
        .bind(version_id)
        .execute(&mut *conn)
        .await?;

    for flow in &gateway.flows {
        let rail_id = match &flow.rail_code {
            Some(code) => rail_row_id(conn, code).await?,
            None => None,
        };
        let flow_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO flows
                 (id, updated_at, gateway_version_id, rail_id, sub_mode, phase)
               VALUES ($1, now(), $2, $3, $4, $5::"FlowPhase") RETURNING id"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(rail_id)
        .bind(&flow.sub_mode)
        .bind(flow.phase)
        .fetch_one(&mut *conn)
        .await?;
        summary.flows += 1;
        for (index, step) in flow.steps.iter().enumerate() {
            let step_id: Uuid = sqlx::query_scalar(
                r#"INSERT INTO flow_steps
                     (id, updated_at, flow_id, order_index, type, method, url_template,
                      content_type, timeout_ms, success_check, side_effect, retry_policy,
                      idempotency_config, point_of_no_return)
                   VALUES ($1, now(), $2, $3, $4::"FlowStepType", $5, $6,
                           $7::"ContentType", $8, $9::jsonb, $10::"SideEffect",
                           $11::"RetryPolicy", $12::jsonb, $13)
                   RETURNING id"#,
            )
            .bind(Uuid::now_v7())
            .bind(flow_id)
            .bind(index as i32)
            .bind(step.kind)
            .bind(&step.method)
            .bind(&step.url_template)
            .bind(blueprints::content_type_for(step.content_type.as_deref()))
            .bind(step.timeout_ms)
            .bind(step.success_check.as_ref().map(json_text).transpose()?)
            .bind(step.side_effect)
            .bind(step.retry_policy)
            .bind(json_text(&step.idempotency_config)?)
            .bind(step.point_of_no_return)
            .fetch_one(&mut *conn)
            .await?;
            summary.flow_steps += 1;
            for parameter in &step.parameters {
                let transforms = parameter.transforms.clone().unwrap_or_else(|| json!([]));
                sqlx::query(
                    r#"INSERT INTO step_parameters
                         (id, updated_at, step_id, place, key, source, selector, constant_value,
                          transforms)
                       VALUES ($1, now(), $2, $3::"StepParameterPlace", $4,
                               $5::"StepParameterSource", $6, $7, $8::jsonb)"#,
                )
                .bind(Uuid::now_v7())
                .bind(step_id)
                .bind(parameter.place)
                .bind(&parameter.key)
                .bind(parameter.source)
                .bind(&parameter.selector)
                .bind(&parameter.constant_value)
                .bind(json_text(&transforms)?)
                .execute(&mut *conn)
                .await?;
            }
            for output in &step.outputs {
                let transforms = output.transforms.clone().unwrap_or_else(|| json!([]));
                sqlx::query(
                    r#"INSERT INTO step_outputs
                         (id, updated_at, step_id, name, selector, transforms, store_as, required)
                       VALUES ($1, now(), $2, $3, $4, $5::jsonb, $6::"StepOutputStoreAs", $7)"#,
                )
                .bind(Uuid::now_v7())
                .bind(step_id)
                .bind(&output.name)
                .bind(&output.selector)
                .bind(json_text(&transforms)?)
                .bind(output.store_as)
                .bind(output.required.unwrap_or(false))
                .execute(&mut *conn)
                .await?;
            }
        }
    }

    sqlx::query("DELETE FROM status_rules WHERE gateway_version_id = $1")
        .bind(version_id)
        .execute(&mut *conn)
        .await?;
    for (index, rule) in gateway.status_rules.iter().enumerate() {
        sqlx::query(
            r#"INSERT INTO status_rules
                 (id, updated_at, gateway_version_id, phase, order_index, selector, op,
                  value_json, canonical_status, canonical_substatus, canonical_error)
               VALUES ($1, now(), $2, $3, $4, $5, $6::"StatusRuleOp", $7::jsonb,
                       $8::"CanonicalStatus", $9, $10)"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(&rule.phase)
        .bind(index as i32)
        .bind(&rule.selector)
        .bind(rule.op)
        .bind(json_text(&rule.value.clone().unwrap_or(Value::Null))?)
        .bind(rule.canonical_status)
        .bind(&rule.canonical_substatus)
        .bind(&rule.canonical_error)
        .execute(&mut *conn)
        .await?;
        summary.status_rules += 1;
    }

    for channel in &gateway.channels {
        let route_id: Option<Uuid> = match rail_row_id(conn, &channel.rail_code).await? {
            Some(rail_id) => {
                sqlx::query_scalar(
                    "SELECT r.id FROM rail_routes r JOIN gateways g ON g.id = r.gateway_id \
                     WHERE r.rail_id = $1 AND g.code = $2 LIMIT 1",
                )
                .bind(rail_id)
                .bind(&gateway.code)
                .fetch_optional(&mut *conn)
                .await?
            }
            None => None,
        };
        let crypto_profile_id: Option<Uuid> =
            match &channel.crypto_profile_name {
                Some(name) => sqlx::query_scalar(
                    "SELECT id FROM crypto_profiles WHERE gateway_version_id = $1 AND name = $2 \
                     LIMIT 1",
                )
                .bind(version_id)
                .bind(name)
                .fetch_optional(&mut *conn)
                .await?,
                None => None,
            };
        let owner: Option<Uuid> = sqlx::query_scalar(
            "SELECT gateway_version_id FROM confirmation_channels WHERE path_token = $1",
        )
        .bind(&channel.path_token)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(owner) = owner {
            if owner != version_id {
                summary.collisions.push(format!(
                    "confirmation channel path_token {} is owned by another gateway version",
                    channel.path_token
                ));
                continue;
            }
        }
        let ip_allowlist = json_text(
            &serde_json::to_value(&channel.ip_allowlist)
                .map_err(|error| SeedError::Data(format!("channel allowlist: {error}")))?,
        )?;
        sqlx::query(
            r#"INSERT INTO confirmation_channels
                 (id, updated_at, gateway_version_id, route_id, type, path_token,
                  crypto_profile_id, verify_method, signature_header, timestamp_selector,
                  timestamp_tolerance_sec, ip_allowlist, body_format, correlation_selector,
                  dedupe_key_selector, event_map, must_inquire, ack_status, ack_body_template,
                  execution_plane)
               VALUES ($1, now(), $2, $3, $4::"ConfirmationChannelType", $5, $6,
                       $7::"VerifyMethod", $8, $9, $10, $11::jsonb, $12::"BodyFormat", $13,
                       $14, $15::jsonb, $16, $17, $18, $19::"GatewayEnvironmentType")
               ON CONFLICT (path_token) DO UPDATE SET
                 gateway_version_id = EXCLUDED.gateway_version_id,
                 route_id = EXCLUDED.route_id,
                 type = EXCLUDED.type,
                 crypto_profile_id = EXCLUDED.crypto_profile_id,
                 verify_method = EXCLUDED.verify_method,
                 signature_header = EXCLUDED.signature_header,
                 timestamp_selector = EXCLUDED.timestamp_selector,
                 timestamp_tolerance_sec = EXCLUDED.timestamp_tolerance_sec,
                 ip_allowlist = EXCLUDED.ip_allowlist,
                 body_format = EXCLUDED.body_format,
                 correlation_selector = EXCLUDED.correlation_selector,
                 dedupe_key_selector = EXCLUDED.dedupe_key_selector,
                 event_map = EXCLUDED.event_map,
                 must_inquire = EXCLUDED.must_inquire,
                 ack_status = EXCLUDED.ack_status,
                 ack_body_template = EXCLUDED.ack_body_template,
                 execution_plane = EXCLUDED.execution_plane,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(route_id)
        .bind(channel.kind)
        .bind(&channel.path_token)
        .bind(crypto_profile_id)
        .bind(channel.verify_method)
        .bind(&channel.signature_header)
        .bind(&channel.timestamp_selector)
        .bind(channel.timestamp_tolerance_sec)
        .bind(&ip_allowlist)
        .bind(channel.body_format)
        .bind(&channel.correlation_selector)
        .bind(&channel.dedupe_key_selector)
        .bind(json_text(&channel.event_map)?)
        .bind(channel.must_inquire)
        .bind(channel.ack_status)
        .bind(&channel.ack_body_template)
        .bind(environment.env.as_str())
        .execute(&mut *conn)
        .await?;
        summary.channels += 1;
    }
    let _ = browser_base;
    Ok(version_id)
}

enum CredentialOutcome {
    Created,
    Updated,
    Unchanged,
}

struct CredentialSeedInput<'a> {
    provisioner: &'a dyn EmulatorCredentialProvisioner,
    vault: &'a pg_crypto::Vault<pg_crypto::vault::EnvironmentKeyResolver>,
    provider: &'a str,
    manifest: &'a Value,
    gateway_auth: &'a Value,
    provider_base_url: &'a str,
    fixture_revision: &'a str,
    plane: ProviderSeedPlane,
}

async fn seed_credentials(
    conn: &mut PgConnection,
    input: CredentialSeedInput<'_>,
    gateway_id: Uuid,
    summary: &mut EmulatorProviderSeedSummary,
) -> Result<CredentialOutcome, SeedError> {
    let CredentialSeedInput {
        provisioner,
        vault,
        provider,
        manifest,
        gateway_auth,
        provider_base_url,
        fixture_revision,
        plane,
    } = input;
    let existing: Option<(Uuid, Value, String)> = sqlx::query_as(
        "SELECT id, entries_ciphertext, status::text FROM credential_sets \
         WHERE gateway_id = $1 AND env = $2::\"GatewayEnvironmentType\" \
           AND external_merchant_id = $3 LIMIT 1",
    )
    .bind(gateway_id)
    .bind(plane.as_str())
    .bind(PLATFORM_EXTERNAL_MERCHANT_ID)
    .fetch_optional(&mut *conn)
    .await?;

    if let Some((existing_id, entries, status)) = &existing {
        if let Some(decrypted) = decrypt_existing_entries(vault, entries) {
            let marker_ok = decrypted
                .get("__emulator_provider")
                .is_some_and(|value| value == provider)
                && decrypted
                    .get("__emulator_credential_id")
                    .is_some_and(|value| !value.is_empty())
                && decrypted
                    .get("__emulator_key_id")
                    .is_some_and(|value| !value.is_empty())
                && decrypted
                    .get("__emulator_fixture_revision")
                    .is_some_and(|value| value == fixture_revision);
            if marker_ok {
                let verified = provisioner
                    .verify(provider, gateway_auth, &decrypted, provider_base_url)
                    .await
                    .map_err(|error| {
                        SeedError::Config(format!(
                            "credential verification failed for {provider}: {error}"
                        ))
                    })?;
                summary.credential_checks += 1;
                if verified {
                    if status != "VERIFIED" {
                        sqlx::query(
                            "UPDATE credential_sets SET status = 'VERIFIED'::\"CredentialStatus\", \
                             last_verified_at = now(), updated_at = now() WHERE id = $1",
                        )
                        .bind(existing_id)
                        .execute(&mut *conn)
                        .await?;
                        summary.credentials_updated += 1;
                        return Ok(CredentialOutcome::Updated);
                    }
                    summary.credentials_unchanged += 1;
                    return Ok(CredentialOutcome::Unchanged);
                }
            }
        }
    }

    let label = format!(
        "emulator:{provider}:{}",
        plane.as_str().to_ascii_lowercase()
    );
    let issued = provisioner.issue(provider, &label).await.map_err(|error| {
        SeedError::Config(format!(
            "credential issuance failed for {provider}: {error}"
        ))
    })?;
    if manifest["webhooks"]["signing"]["algorithm"].as_str() == Some("RSA_SHA256")
        && issued
            .webhook_public_key
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        return Err(SeedError::Config(format!(
            "Fake Rails credential response for {provider} is missing webhookPublicKey; \
             configure FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH on Fake Rails and retry"
        )));
    }
    let entries_plain = build_credential_entries(provider, manifest, &issued, fixture_revision);
    let credentials_for_verify: BTreeMap<String, String> = entries_plain
        .iter()
        .filter(|entry| !entry.key.starts_with("__emulator_"))
        .map(|entry| (entry.key.clone(), entry.value.clone()))
        .collect();
    let verified = provisioner
        .verify(
            provider,
            gateway_auth,
            &credentials_for_verify,
            provider_base_url,
        )
        .await
        .map_err(|error| {
            SeedError::Config(format!(
                "credential verification failed for {provider}: {error}"
            ))
        })?;
    summary.credential_checks += 1;
    if !verified {
        return Err(SeedError::Config(format!(
            "provider credential check rejected the issued credential for {provider}"
        )));
    }
    let sealed = seal_entries(vault, &entries_plain)?;
    if let Some((existing_id, _, _)) = existing {
        sqlx::query(
            "UPDATE credential_sets SET owner_type = 'PLATFORM'::\"CredentialOwnerType\", \
             owner_merchant_id = NULL, settlement_target = 'PLATFORM_CLEARING'::\"SettlementTarget\", \
             entries_ciphertext = $2::jsonb, status = 'VERIFIED'::\"CredentialStatus\", \
             last_verified_at = now(), updated_at = now() WHERE id = $1",
        )
        .bind(existing_id)
        .bind(json_text(&sealed)?)
        .execute(&mut *conn)
        .await?;
        summary.credentials_updated += 1;
        Ok(CredentialOutcome::Updated)
    } else {
        let id = Uuid::now_v7();
        sqlx::query(
            r#"INSERT INTO credential_sets
                 (id, updated_at, gateway_id, env, owner_type, owner_merchant_id,
                  external_merchant_id, settlement_target, entries_ciphertext, status,
                  last_verified_at)
               VALUES ($1, now(), $2, $3::"GatewayEnvironmentType", 'PLATFORM'::"CredentialOwnerType",
                       NULL, $4, 'PLATFORM_CLEARING'::"SettlementTarget", $5::jsonb,
                       'VERIFIED'::"CredentialStatus", now())"#,
        )
        .bind(id)
        .bind(gateway_id)
        .bind(plane.as_str())
        .bind(PLATFORM_EXTERNAL_MERCHANT_ID)
        .bind(json_text(&sealed)?)
        .execute(&mut *conn)
        .await?;
        summary.credentials_created += 1;
        Ok(CredentialOutcome::Created)
    }
}

async fn write_audit(
    conn: &mut PgConnection,
    actor_id: Uuid,
    actor_role: &str,
    summary: &EmulatorProviderSeedSummary,
    plane: ProviderSeedPlane,
) -> Result<(), SeedError> {
    let now = Utc::now().naive_utc();
    let after = serde_json::to_value(summary)
        .map_err(|error| SeedError::Data(format!("audit summary: {error}")))?;
    sqlx::query(
        "INSERT INTO audit_log (id, created_at, updated_at, actor_id, role, action, entity_type, \
         entity_id, before_json, after_json) \
         VALUES ($1, $2, $2, $3, $4, $5, $6, $7, '{}'::jsonb, $8::jsonb)",
    )
    .bind(Uuid::now_v7())
    .bind(now)
    .bind(actor_id)
    .bind(actor_role)
    .bind(plane.audit_action())
    .bind(plane.audit_entity())
    .bind(plane.as_str())
    .bind(json_text(&after)?)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Provisions all twenty emulated provider families into the Sandbox execution-plane database.
///
/// # Errors
/// Returns [`SeedError::Config`] when the database is not the Sandbox plane (or does not match
/// `SANDBOX_DB_NAME`), when the base seed has not created the seed actor, or when Fake Rails
/// credential issuance/verification fails; [`SeedError::Database`] / [`SeedError::Data`] on
/// invalid fixture data or a rejected statement. Everything rolls back on failure.
pub async fn seed_sandbox_providers(
    pool: &PgPool,
    options: &EmulatorProviderSeedOptions,
) -> Result<EmulatorProviderSeedSummary, SeedError> {
    // Sandbox providers are explicitly legal on the Sandbox plane in every environment.
    let policy = PolicyContext::new(
        pg_provider_policy::DeploymentEnvironment::Production,
        PolicyExecutionPlane::Sandbox,
    );
    seed_emulated_providers(pool, options, ProviderSeedPlane::Sandbox, &policy).await
}

/// Provisions all twenty emulated Fake Rails provider families into an attested non-production
/// testing-server Live execution-plane database.
///
/// Callers must build `policy` from a valid signed testing-server attestation (for example
/// [`crate::config::CoreConfig::runtime_policy_context`]) and must reject production before
/// calling. This function independently requires the LIVE database plane, `allow_fake_rails`, a
/// testing-server-attested Live policy that allows `EMULATED_FAKE_RAILS/EMULATOR`, and a
/// non-production deployment context.
///
/// # Errors
/// Returns [`SeedError::Config`] on any plane, flag, policy, database-name, actor or Fake Rails
/// credential failure; [`SeedError::Database`] / [`SeedError::Data`] on SQL/fixture failures.
/// Everything rolls back on failure.
pub async fn seed_testing_live_providers(
    pool: &PgPool,
    options: &EmulatorProviderSeedOptions,
    policy: &PolicyContext,
) -> Result<EmulatorProviderSeedSummary, SeedError> {
    seed_emulated_providers(pool, options, ProviderSeedPlane::Live, policy).await
}

async fn seed_emulated_providers(
    pool: &PgPool,
    options: &EmulatorProviderSeedOptions,
    plane: ProviderSeedPlane,
    policy: &PolicyContext,
) -> Result<EmulatorProviderSeedSummary, SeedError> {
    ensure_schema_version(pool).await?;
    let row: Option<(String, bool)> = sqlx::query_as(
        "SELECT plane::text, allow_fake_rails FROM system_execution_plane WHERE id = 1",
    )
    .fetch_optional(pool)
    .await?;
    let Some((database_plane, allow_fake_rails)) = row else {
        return Err(SeedError::Config(
            "system_execution_plane row is missing; run the migrations before seeding providers"
                .to_owned(),
        ));
    };
    if database_plane != plane.as_str() {
        let message = match plane {
            ProviderSeedPlane::Sandbox => {
                "sandbox-providers only runs against the SANDBOX execution plane database; Live must use official production providers (or an explicitly attested testing-server configuration)"
            }
            ProviderSeedPlane::Live => {
                "testing-live-providers only runs against the LIVE execution plane database on an attested non-production testing server"
            }
        };
        return Err(SeedError::Config(message.to_owned()));
    }
    if plane == ProviderSeedPlane::Live {
        if policy.deployment_environment.is_production() {
            return Err(SeedError::Config(
                "TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN: testing-server Live emulated provider bootstrap is strictly forbidden in production"
                    .to_owned(),
            ));
        }
        if !policy.testing_server_active() || policy.execution_plane != PolicyExecutionPlane::Live {
            return Err(SeedError::Config(
                "TESTING_LIVE_EMULATOR_ATTESTATION_REQUIRED: a verified non-production signed testing-server attestation for the Live plane is required"
                    .to_owned(),
            ));
        }
        if !allow_fake_rails {
            return Err(SeedError::Config(
                "TESTING_LIVE_EMULATOR_NOT_ALLOWED: system_execution_plane.allow_fake_rails is false for the Live database; converge the testing-server plane policy before provisioning emulated providers"
                    .to_owned(),
            ));
        }
    }
    if !allowed_provider_classes(policy).contains(&ProviderClass::EMULATED) {
        return Err(SeedError::Config(
            "PROVIDER_POLICY_VIOLATION: the provider policy does not allow emulated Fake Rails providers for this deployment, plane and attestation state"
                .to_owned(),
        ));
    }
    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await?;
    if let Some(expected) = &options.target_db_name {
        if !expected.trim().is_empty() && expected.trim() != database {
            return Err(SeedError::Config(format!(
                "refusing to provision into database '{database}': it does not match {}",
                plane.db_name_env()
            )));
        }
    }

    let catalog = fixture_catalog()?;
    let fixture_revision = catalog
        .fixture_revision
        .clone()
        .unwrap_or_else(|| FIXTURE_REVISION_FALLBACK.to_owned());
    let manifests = manifest_map()?;
    verify_fixture(&catalog, &manifests)?;

    let actor: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, role::text FROM users WHERE email = $1")
            .bind(SEED_ACTOR_EMAIL)
            .fetch_optional(pool)
            .await?;
    let command = match plane {
        ProviderSeedPlane::Sandbox => "seed sandbox-providers",
        ProviderSeedPlane::Live => "seed testing-live-providers",
    };
    let (actor_id, actor_role) = actor.ok_or_else(|| {
        SeedError::Config(format!(
            "seed actor '{SEED_ACTOR_EMAIL}' does not exist; run `seed base` before `{command}`"
        ))
    })?;

    let vault = pg_crypto::Vault::new(pg_crypto::vault::EnvironmentKeyResolver::from_process_env());
    let provisioner: Arc<dyn EmulatorCredentialProvisioner> = match &options.provisioner {
        Some(provisioner) => provisioner.clone(),
        None => Arc::new(FakeRailsControlProvisioner::new(
            FakeRailsControlProvisioner::endpoint_for(options),
            plane,
        )),
    };
    let allowed_hosts = allowed_hosts_for(&options.public_base_url, &options.allowed_hosts);
    let browser_base = options.browser_base();
    let capabilities = json_text(&catalog.rail_capabilities)?;

    let mut tx = pool.begin().await?;
    // Serialize concurrent seed runs and make the whole provisioning atomic.
    sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
        .bind(0x5341_4E44_i32)
        .bind(0x5052_4F56_i32)
        .execute(&mut *tx)
        .await?;

    let mut summary = EmulatorProviderSeedSummary::default();
    for blueprint in &catalog.catalogue {
        let gateway = &blueprint.gateways[0];
        let provider = gateway.code.as_str();
        let Some((manifest_raw, manifest)) = manifests.get(provider) else {
            tx.rollback().await.ok();
            return Err(SeedError::Data(format!(
                "emulator provider {provider} has no manifest"
            )));
        };
        let contract_version = manifest["contractVersion"]
            .as_str()
            .unwrap_or("v1")
            .to_owned();
        let contract_hash = pg_crypto::sha256_hex(manifest_raw.as_bytes());
        let provider_family = manifest["provider"]["family"]
            .as_str()
            .unwrap_or(provider)
            .to_owned();
        let provider_base = provider_base_url(&options.public_base_url, provider);
        let environment = resolved_environment(gateway, &provider_base, &allowed_hosts, plane);
        let mut auth = gateway.typed_auth()?;
        merge_manifest_signature_auth(&mut auth, manifest);
        let gateway_auth_json = auth_json_for_storage(&auth, &environment)?;

        // Collision checks before any write: an official/operator gateway with the same code is
        // never modified. A rail already attached to an official gateway is also left alone.
        let existing_gateway: Option<(Uuid, String, String, Option<Uuid>)> = sqlx::query_as(
            "SELECT id, provider_source::text, status::text, active_version_id \
             FROM gateways WHERE code = $1",
        )
        .bind(provider)
        .fetch_optional(&mut *tx)
        .await?;
        let gateway_created = existing_gateway.is_none();
        let existing_meta_revision: Option<String> = if let Some((id, _, _, _)) = &existing_gateway
        {
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT metadata ->> 'fixtureRevision' FROM gateways WHERE id = $1",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten()
        } else {
            None
        };
        if let Some((_, source, _, _)) = &existing_gateway {
            if source != PROVIDER_SOURCE {
                summary.skipped += 1;
                summary.collisions.push(format!(
                    "gateway code '{provider}' belongs to {source}; skipped emulator provisioning"
                ));
                continue;
            }
        }
        let rail_code = &blueprint.rails[0].code;
        if let Some(rail_id) = rail_row_id(&mut tx, rail_code).await? {
            let official_route: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM rail_routes r JOIN gateways g ON g.id = r.gateway_id \
                 WHERE r.rail_id = $1 AND g.provider_source = 'OFFICIAL_PROVIDER')",
            )
            .bind(rail_id)
            .fetch_one(&mut *tx)
            .await?;
            if official_route {
                summary.skipped += 1;
                summary.collisions.push(format!(
                    "rail code '{rail_code}' is attached to an official provider; skipped {provider}"
                ));
                continue;
            }
        }

        summary.providers += 1;

        // 1. Gateway row (classification immutable once inserted; status/active version preserved
        //    unless the gateway is newly created or still an unactivated draft).
        let metadata = json_text(&json!({
            "blueprintKey": blueprint.key,
            "emulatorFixture": true,
            "fixtureRevision": fixture_revision,
            "collectionModes": blueprint.collection_modes,
            "description": blueprint.description,
            "providerContractVersion": contract_version,
            "providerContractHash": contract_hash,
        }))?;
        let aliases = json_text(
            &serde_json::to_value(&gateway.aliases)
                .map_err(|error| SeedError::Data(format!("gateway aliases: {error}")))?,
        )?;
        let gateway_id = if let Some((id, _, _, _)) = &existing_gateway {
            sqlx::query(
                "UPDATE gateways SET name = $2, operator = $3, country = $4, aliases = $5::jsonb, \
                 kind = $6::\"GatewayKind\", risk_class = $7::\"GatewayRiskClass\", \
                 metadata = $8::jsonb, provenance = $9, contract_version = $10, \
                 contract_hash = $11, updated_at = now() \
                 WHERE id = $1 AND provider_source = 'EMULATED_FAKE_RAILS'::\"ProviderSource\" \
                   AND (name IS DISTINCT FROM $2 OR operator IS DISTINCT FROM $3 \
                     OR country IS DISTINCT FROM $4 OR aliases IS DISTINCT FROM $5::jsonb \
                     OR kind IS DISTINCT FROM $6::\"GatewayKind\" \
                     OR risk_class IS DISTINCT FROM $7::\"GatewayRiskClass\" \
                     OR metadata IS DISTINCT FROM $8::jsonb \
                     OR provenance IS DISTINCT FROM $9 \
                     OR contract_version IS DISTINCT FROM $10 \
                     OR contract_hash IS DISTINCT FROM $11)",
            )
            .bind(id)
            .bind(&gateway.name)
            .bind(&gateway.operator)
            .bind(&blueprint.country)
            .bind(&aliases)
            .bind(gateway.kind)
            .bind(blueprint.risk_class)
            .bind(&metadata)
            .bind(PROVENANCE)
            .bind(&contract_version)
            .bind(&contract_hash)
            .execute(&mut *tx)
            .await?;
            *id
        } else {
            let id = Uuid::now_v7();
            sqlx::query(
                r#"INSERT INTO gateways
                     (id, updated_at, code, name, operator, country, aliases, kind, status,
                      verification_state, risk_class, metadata, provider_family, provider_source,
                      provider_environment, provenance, contract_version, contract_hash)
                   VALUES ($1, now(), $2, $3, $4, $5, $6::jsonb, $7::"GatewayKind",
                           'DRAFT'::"GatewayStatus", 'VERIFIED'::"GatewayVerificationState",
                           $8::"GatewayRiskClass", $9::jsonb, $10,
                           'EMULATED_FAKE_RAILS'::"ProviderSource",
                           'EMULATOR'::"ProviderEnvironment", $11, $12, $13)"#,
            )
            .bind(id)
            .bind(provider)
            .bind(&gateway.name)
            .bind(&gateway.operator)
            .bind(&blueprint.country)
            .bind(&aliases)
            .bind(gateway.kind)
            .bind(blueprint.risk_class)
            .bind(&metadata)
            .bind(&provider_family)
            .bind(PROVENANCE)
            .bind(&contract_version)
            .bind(&contract_hash)
            .execute(&mut *tx)
            .await?;
            id
        };
        summary.gateways += 1;

        // 2. Rail + fields + route (route priority/cost/scope/status are never rewritten).
        let rail_id = seed_rail(
            &mut tx,
            blueprint,
            &blueprint.rails[0],
            &capabilities,
            &fixture_revision,
            &mut summary,
        )
        .await?;
        for route in &blueprint.rails[0].routes {
            seed_route(
                &mut tx,
                rail_id,
                gateway_id,
                provider,
                route,
                &browser_base,
                &mut summary,
            )
            .await?;
        }

        // 3. Version + children. Rebuild only when the snapshot or fixture revision changed.
        let needs_rebuild =
            gateway_created || existing_meta_revision.as_deref() != Some(fixture_revision.as_str());
        let version_id = seed_version_children(
            &mut tx,
            VersionSeedInput {
                blueprint,
                gateway,
                environment: &environment,
                auth: &auth,
                browser_base: &browser_base,
            },
            gateway_id,
            needs_rebuild,
            actor_id,
            &mut summary,
        )
        .await?;

        // Activate newly created / unactivated gateways, but never reactivate a suspended or
        // retired gateway and never replace an existing active version.
        if let Some((_, _, status, active_version_id)) = &existing_gateway {
            if status != "SUSPENDED"
                && status != "RETIRED"
                && (status == "DRAFT" || active_version_id.is_none())
            {
                sqlx::query(
                    "UPDATE gateways SET active_version_id = $2, \
                     status = CASE WHEN status = 'DRAFT' THEN 'LIVE'::\"GatewayStatus\" ELSE status END, \
                     updated_at = now() WHERE id = $1",
                )
                .bind(gateway_id)
                .bind(version_id)
                .execute(&mut *tx)
                .await?;
            }
        } else {
            sqlx::query(
                "UPDATE gateways SET active_version_id = $2, status = 'LIVE'::\"GatewayStatus\", \
                 updated_at = now() WHERE id = $1",
            )
            .bind(gateway_id)
            .bind(version_id)
            .execute(&mut *tx)
            .await?;
        }

        // 4. Independent provider credential provisioning + sealing + verification.
        let credential_outcome = seed_credentials(
            &mut tx,
            CredentialSeedInput {
                provisioner: provisioner.as_ref(),
                vault: &vault,
                provider,
                manifest,
                gateway_auth: &gateway_auth_json,
                provider_base_url: &provider_base,
                fixture_revision: &fixture_revision,
                plane,
            },
            gateway_id,
            &mut summary,
        )
        .await?;

        if gateway_created {
            summary.created += 1;
        } else if needs_rebuild || !matches!(credential_outcome, CredentialOutcome::Unchanged) {
            summary.updated += 1;
        } else {
            summary.unchanged += 1;
        }
    }

    if summary.created > 0 || summary.updated > 0 {
        write_audit(&mut tx, actor_id, &actor_role, &summary, plane).await?;
    }
    tx.commit().await?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixture_covers_all_twenty_manifests_and_matches_webhook_and_auth_profiles() {
        let catalog = fixture_catalog().expect("fixture");
        let manifests = manifest_map().expect("manifests");
        verify_fixture(&catalog, &manifests).expect("fixture matches manifests");
        assert_eq!(catalog.catalogue.len(), 20);
        let providers: BTreeSet<&str> = catalog
            .catalogue
            .iter()
            .map(|entry| entry.gateways[0].code.as_str())
            .collect();
        for expected in [
            "cbl_lypay",
            "dpay",
            "edfali",
            "evo_pay",
            "gpay_libya",
            "hawelli",
            "libyana",
            "masrefy",
            "moamalat",
            "mobicash",
            "mpgs",
            "mypay",
            "neompay",
            "numo_pay",
            "onepay",
            "plutu",
            "sadad",
            "sahara",
            "tlync",
            "yussor",
        ] {
            assert!(providers.contains(expected), "missing {expected}");
        }
        assert_eq!(catalog.fixture_revision.as_deref(), Some("2026-12-17.2"));
    }

    #[test]
    fn every_provider_has_a_webhook_channel_flows_and_credential_refs() {
        let catalog = fixture_catalog().expect("fixture");
        for entry in &catalog.catalogue {
            let gateway = &entry.gateways[0];
            assert!(!gateway.flows.is_empty(), "{}", gateway.code);
            assert!(
                gateway
                    .channels
                    .iter()
                    .any(|channel| channel.kind == enums::ConfirmationChannelType::Webhook),
                "{} has no WEBHOOK channel",
                gateway.code
            );
            assert!(
                gateway
                    .status_rules
                    .iter()
                    .any(|rule| rule.phase == "VERIFY"),
                "{} has no VERIFY status rules",
                gateway.code
            );
            for profile in &gateway.crypto_profiles {
                assert!(
                    profile
                        .secret_key_ref
                        .as_deref()
                        .is_some_and(|reference| reference.starts_with("CREDENTIAL.")),
                    "{} crypto profile {}",
                    gateway.code,
                    profile.name
                );
            }
            assert_eq!(gateway.channels.len(), 3, "{}", gateway.code);
            assert!(!entry.rails.is_empty(), "{}", gateway.code);
        }
    }

    #[test]
    fn moamalat_pending_action_code_is_not_mapped_to_failed() {
        let catalog = fixture_catalog().expect("fixture");
        let moamalat = catalog
            .catalogue
            .iter()
            .find(|entry| entry.gateways[0].code == "moamalat")
            .expect("moamalat");
        let rules = &moamalat.gateways[0].status_rules;
        assert!(
            !rules
                .iter()
                .any(|rule| rule.op == enums::StatusRuleOp::NotEquals),
            "moamalat must not use NOT_EQUALS for pending ActionCode"
        );
        assert!(rules.iter().any(|rule| {
            rule.phase == "VERIFY"
                && rule.selector == "ActionCode"
                && rule.value.as_ref() == Some(&json!("09"))
                && rule.canonical_status == enums::CanonicalStatus::Verifying
        }));
    }

    #[test]
    fn evo_pay_uses_the_runtime_public_key_and_no_committed_private_key() {
        let catalog = fixture_catalog().expect("fixture");
        let evo = catalog
            .catalogue
            .iter()
            .find(|entry| entry.gateways[0].code == "evo_pay")
            .expect("evo_pay");
        let profile = &evo.gateways[0].crypto_profiles[0];
        assert_eq!(profile.algorithm, enums::CryptoAlgorithm::RsaSha256);
        assert_eq!(profile.secret_key_encoding, enums::SecretKeyEncoding::Utf8);
        assert_eq!(
            profile.secret_key_ref.as_deref(),
            Some("CREDENTIAL.publicKey")
        );
        let manifests = manifest_map().expect("manifests");
        let (_raw, manifest) = manifests.get("evo_pay").expect("evo manifest");
        let issued = IssuedEmulatorCredential {
            credential_id: "cred-1".to_owned(),
            key_id: "frk_1".to_owned(),
            secret: "frs_secret".to_owned(),
            token: "frk_1.frs_secret".to_owned(),
            webhook_secret: "wh_secret".to_owned(),
            webhook_public_key: Some(
                "-----BEGIN PUBLIC KEY-----\nTEST\n-----END PUBLIC KEY-----\n".to_owned(),
            ),
            client_certificate: None,
            private_key: None,
        };
        let entries = build_credential_entries("evo_pay", manifest, &issued, "rev");
        let keys: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
        assert!(keys.contains(&"publicKey"));
        assert!(keys.contains(&"PublicKey"));
        assert!(!keys.contains(&"PrivateKey"));
        assert!(!keys.contains(&"privateKey"));
        assert!(!keys.contains(&"signing_private_key"));
        let public = entries
            .iter()
            .find(|entry| entry.key == "publicKey")
            .expect("publicKey entry");
        assert!(!public.is_secret);
        assert!(public.value.starts_with("-----BEGIN PUBLIC KEY-----"));
    }

    #[test]
    fn mutual_tls_credentials_use_per_issuance_certificate_material() {
        let manifests = manifest_map().expect("manifests");
        let (_raw, manifest) = manifests.get("onepay").expect("onepay manifest");
        let issued = IssuedEmulatorCredential {
            credential_id: "cred-mtls".to_owned(),
            key_id: "frk_mtls".to_owned(),
            secret: "frs_secret".to_owned(),
            token: "frk_mtls.frs_secret".to_owned(),
            webhook_secret: "wh_secret".to_owned(),
            webhook_public_key: None,
            client_certificate: Some(
                "-----BEGIN CERTIFICATE-----\nISSUED-ONCE\n-----END CERTIFICATE-----".to_owned(),
            ),
            private_key: Some(
                "-----BEGIN PRIVATE KEY-----\nISSUED-ONCE\n-----END PRIVATE KEY-----".to_owned(),
            ),
        };
        let entries = build_credential_entries("onepay", manifest, &issued, "rev");
        for key in [
            "certificate",
            "client_certificate",
            "privateKey",
            "private_key",
        ] {
            let entry = entries
                .iter()
                .find(|entry| entry.key == key)
                .unwrap_or_else(|| panic!("missing {key}"));
            assert!(entry.is_secret, "{key} must be sealed");
            assert!(
                entry.value.contains("ISSUED-ONCE"),
                "{key} uses issued material"
            );
        }
        let absent = IssuedEmulatorCredential {
            client_certificate: None,
            private_key: None,
            ..issued
        };
        let empty_entries = build_credential_entries("onepay", manifest, &absent, "rev");
        assert!(empty_entries.iter().all(|entry| entry.key != "certificate"));
        assert!(empty_entries.iter().all(|entry| entry.key != "privateKey"));
    }

    #[test]
    fn all_hmac_profiles_reference_the_dedicated_webhook_secret() {
        let catalog = fixture_catalog().expect("fixture");
        for entry in &catalog.catalogue {
            let gateway = &entry.gateways[0];
            let profile = &gateway.crypto_profiles[0];
            let expected = if profile.algorithm == enums::CryptoAlgorithm::RsaSha256 {
                "CREDENTIAL.publicKey"
            } else {
                "CREDENTIAL.webhook_secret"
            };
            assert_eq!(
                profile.secret_key_ref.as_deref(),
                Some(expected),
                "{}",
                gateway.code
            );
        }
    }

    #[test]
    fn refund_flows_use_requested_amount_and_adjustment_idempotency() {
        let catalog = fixture_catalog().expect("fixture");
        for entry in &catalog.catalogue {
            let gateway = &entry.gateways[0];
            let refund = gateway
                .flows
                .iter()
                .find(|flow| flow.phase == enums::FlowPhase::Refund)
                .expect("refund flow");
            let step = &refund.steps[0];
            assert_eq!(
                step.idempotency_config.pointer("/source_template"),
                Some(&json!("{adjustmentId}")),
                "{}",
                gateway.code
            );
            assert!(
                step.parameters.iter().any(|parameter| {
                    parameter.key == "amount"
                        && parameter.source == enums::StepParameterSource::CustomerField
                        && parameter.selector.as_deref() == Some("amount")
                }),
                "{} refund amount",
                gateway.code
            );
        }
    }

    #[test]
    fn credential_entries_use_runtime_names_and_markers_without_plaintext_secret() {
        let manifests = manifest_map().expect("manifests");
        let (_raw, manifest) = manifests.get("edfali").expect("edfali");
        let issued = IssuedEmulatorCredential {
            credential_id: "cred-1".to_owned(),
            key_id: "frk_1".to_owned(),
            secret: "frs_secret".to_owned(),
            token: "frk_1.frs_secret".to_owned(),
            webhook_secret: "wh_derived".to_owned(),
            webhook_public_key: None,
            client_certificate: None,
            private_key: None,
        };
        let entries = build_credential_entries("edfali", manifest, &issued, "rev");
        let keys: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
        assert!(keys.contains(&"apiKey"));
        assert!(keys.contains(&"api_key"));
        assert!(keys.contains(&"secret"));
        assert!(keys.contains(&"webhook_secret"));
        assert!(keys.contains(&"webhookSecret"));
        assert!(keys.contains(&"__emulator_credential_id"));
        assert!(keys.contains(&"__emulator_fixture_revision"));
        let secret = entries
            .iter()
            .find(|entry| entry.key == "secret")
            .expect("secret");
        assert_eq!(secret.value, "frs_secret");
        let webhook_secret = entries
            .iter()
            .find(|entry| entry.key == "webhook_secret")
            .expect("webhook_secret");
        assert_eq!(webhook_secret.value, "wh_derived");
        assert_ne!(webhook_secret.value, secret.value);
        assert!(entries
            .iter()
            .any(|entry| entry.key == "apiKey" && entry.is_secret));
        assert!(entries.iter().all(|entry| entry.key != "seeder_token"));
    }

    #[test]
    fn issue_response_parses_webhook_secret_and_public_key_with_fallback() {
        let parsed = parse_issue_response(&json!({
            "credential": {"id": "cred-1", "keyId": "frk_1"},
            "keyId": "frk_1",
            "secret": "frs_secret",
            "token": "frk_1.frs_secret",
            "webhookSecret": "wh_secret",
            "webhookPublicKey": "-----BEGIN PUBLIC KEY-----\nABC\n-----END PUBLIC KEY-----\n"
        }))
        .expect("parse");
        assert_eq!(parsed.secret, "frs_secret");
        assert_eq!(parsed.webhook_secret, "wh_secret");
        assert_eq!(
            parsed.webhook_public_key.as_deref(),
            Some("-----BEGIN PUBLIC KEY-----\nABC\n-----END PUBLIC KEY-----")
        );
        // Older responders without webhookSecret/public key still parse.
        let legacy = parse_issue_response(&json!({
            "credential": {"id": "cred-2", "keyId": "frk_2"},
            "keyId": "frk_2",
            "secret": "frs_legacy"
        }))
        .expect("legacy parse");
        assert_eq!(legacy.webhook_secret, "frs_legacy");
        assert!(legacy.webhook_public_key.is_none());
        assert_eq!(legacy.token, "frk_2.frs_legacy");
    }

    #[test]
    fn manifest_signature_encodings_merge_into_emulator_auth_refresh_config() {
        let catalog = fixture_catalog().expect("fixture");
        let manifests = manifest_map().expect("manifests");
        let blueprint = catalog
            .catalogue
            .iter()
            .find(|entry| {
                entry
                    .gateways
                    .iter()
                    .any(|gateway| gateway.code == "moamalat")
            })
            .expect("moamalat blueprint");
        let gateway = blueprint
            .gateways
            .iter()
            .find(|gateway| gateway.code == "moamalat")
            .expect("moamalat gateway");
        let mut auth = gateway.typed_auth().expect("typed auth");
        let (_, manifest) = manifests.get("moamalat").expect("manifest");
        merge_manifest_signature_auth(&mut auth, manifest);
        let refresh = auth.refresh_config_json.as_ref().expect("refresh config");
        assert_eq!(refresh["secret_key_encoding"], "HEX");
        assert_eq!(refresh["output_encoding"], "HEX_UPPER");
        // Existing fixture fields remain authoritative.
        assert_eq!(refresh["signature_header"], "X-SecureHash");
        assert_eq!(refresh["canonicalization_mode"], "SORTED_KEY_VALUE_AMP");
    }

    #[test]
    fn summary_line_never_contains_secret_material() {
        let summary = EmulatorProviderSeedSummary::default();
        let line = summary.summary_line();
        assert!(!line.to_ascii_lowercase().contains("secret"));
        assert!(!line.to_ascii_lowercase().contains("ciphertext"));
    }
}
