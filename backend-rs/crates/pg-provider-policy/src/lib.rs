//! Shared provider-environment and execution-plane policy.
//!
//! This crate is the single authority for the deployment × execution-plane × provider-source
//! matrix, outbound destination rules and the signed testing-server attestation contract. It is
//! deliberately pure (no database or network access) so deploy validation, core boot/API checks,
//! flow egress, inbound resolution and tests all evaluate the exact same table.
//!
//! Four concepts are kept separate:
//! - `DeploymentEnvironment`: the deployment profile (`development`/`test`/`staging`/`production`);
//! - `ExecutionPlane`: where PG processes and financial truth live (`LIVE`/`SANDBOX`);
//! - `ProviderSource`: who provides the upstream (`EMULATED_FAKE_RAILS`/`OFFICIAL_PROVIDER`);
//! - `ProviderEnvironment`: which upstream API (`EMULATOR`/`SANDBOX`/`PRODUCTION`).

#![forbid(unsafe_code)]

use std::fmt;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Stable error code for provider-classification denials.
pub const PROVIDER_POLICY_VIOLATION: &str = "PROVIDER_POLICY_VIOLATION";
/// Stable error code for an invalid testing-server attestation.
pub const TESTING_SERVER_ATTESTATION_INVALID: &str = "TESTING_SERVER_ATTESTATION_INVALID";
/// Stable error code for a destination that the outbound policy refuses.
pub const DESTINATION_NOT_ALLOWED: &str = "DESTINATION_NOT_ALLOWED";
/// Stable error code for production trying to enable the testing-server designation.
pub const TESTING_SERVER_PRODUCTION_FORBIDDEN: &str = "TESTING_SERVER_PRODUCTION_FORBIDDEN";

/// Deployment environment profile. Separate from the PG execution plane and provider environment.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeploymentEnvironment {
    #[default]
    Development,
    Test,
    Staging,
    Production,
}

impl DeploymentEnvironment {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "development" | "dev" => Some(Self::Development),
            "test" | "testing" => Some(Self::Test),
            "staging" | "stage" => Some(Self::Staging),
            "production" | "prod" => Some(Self::Production),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Test => "test",
            Self::Staging => "staging",
            Self::Production => "production",
        }
    }

    #[must_use]
    pub fn is_production(self) -> bool {
        self == Self::Production
    }
}

impl fmt::Display for DeploymentEnvironment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// PG execution plane. `LIVE` and `SANDBOX` are physically separate databases/processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExecutionPlane {
    Live,
    Sandbox,
}

impl ExecutionPlane {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "LIVE" => Some(Self::Live),
            "SANDBOX" => Some(Self::Sandbox),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "LIVE",
            Self::Sandbox => "SANDBOX",
        }
    }
}

impl fmt::Display for ExecutionPlane {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Provider source classification. `EMULATED_FAKE_RAILS` always pairs with `EMULATOR`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProviderSource {
    EmulatedFakeRails,
    OfficialProvider,
}

impl ProviderSource {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "EMULATED_FAKE_RAILS" => Some(Self::EmulatedFakeRails),
            "OFFICIAL_PROVIDER" => Some(Self::OfficialProvider),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EmulatedFakeRails => "EMULATED_FAKE_RAILS",
            Self::OfficialProvider => "OFFICIAL_PROVIDER",
        }
    }
}

/// Provider environment. `SANDBOX`/`PRODUCTION` belong to `OFFICIAL_PROVIDER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProviderEnvironment {
    Emulator,
    Sandbox,
    Production,
}

impl ProviderEnvironment {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "EMULATOR" => Some(Self::Emulator),
            "SANDBOX" => Some(Self::Sandbox),
            "PRODUCTION" => Some(Self::Production),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Emulator => "EMULATOR",
            Self::Sandbox => "SANDBOX",
            Self::Production => "PRODUCTION",
        }
    }
}

impl fmt::Display for ProviderEnvironment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A legal `(source, environment)` pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProviderClass {
    pub source: ProviderSource,
    pub environment: ProviderEnvironment,
}

impl ProviderClass {
    pub const EMULATED: Self = Self {
        source: ProviderSource::EmulatedFakeRails,
        environment: ProviderEnvironment::Emulator,
    };
    pub const OFFICIAL_SANDBOX: Self = Self {
        source: ProviderSource::OfficialProvider,
        environment: ProviderEnvironment::Sandbox,
    };
    pub const OFFICIAL_PRODUCTION: Self = Self {
        source: ProviderSource::OfficialProvider,
        environment: ProviderEnvironment::Production,
    };

    #[must_use]
    pub fn new(source: ProviderSource, environment: ProviderEnvironment) -> Self {
        Self {
            source,
            environment,
        }
    }

    /// The three legal pairs. Any other combination is rejected by every layer.
    pub const ALL: [Self; 3] = [
        Self::EMULATED,
        Self::OFFICIAL_SANDBOX,
        Self::OFFICIAL_PRODUCTION,
    ];

    #[must_use]
    pub fn is_legal_pair(self) -> bool {
        matches!(
            (self.source, self.environment),
            (
                ProviderSource::EmulatedFakeRails,
                ProviderEnvironment::Emulator
            ) | (
                ProviderSource::OfficialProvider,
                ProviderEnvironment::Sandbox | ProviderEnvironment::Production
            )
        )
    }

    #[must_use]
    pub fn badge_key(self) -> &'static str {
        match (self.source, self.environment) {
            (ProviderSource::EmulatedFakeRails, ProviderEnvironment::Emulator) => "emulated",
            (ProviderSource::OfficialProvider, ProviderEnvironment::Sandbox) => "official-sandbox",
            _ => "official-live",
        }
    }
}

/// Policy evaluation context. `testing_server_attested` is only meaningful for a non-production
/// deployment; callers must verify the signed attestation before setting it to `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyContext {
    pub deployment_environment: DeploymentEnvironment,
    pub testing_server_attested: bool,
    pub allow_official_sandbox_on_live: bool,
    pub execution_plane: ExecutionPlane,
}

impl PolicyContext {
    #[must_use]
    pub fn new(
        deployment_environment: DeploymentEnvironment,
        execution_plane: ExecutionPlane,
    ) -> Self {
        Self {
            deployment_environment,
            testing_server_attested: false,
            allow_official_sandbox_on_live: false,
            execution_plane,
        }
    }

    #[must_use]
    pub fn with_testing_server(mut self, attested: bool) -> Self {
        self.testing_server_attested = attested && !self.deployment_environment.is_production();
        self
    }

    #[must_use]
    pub fn with_official_sandbox_on_live(mut self, allow: bool) -> Self {
        self.allow_official_sandbox_on_live = allow;
        self
    }

    #[must_use]
    pub fn is_production(&self) -> bool {
        self.deployment_environment.is_production()
    }

    /// A testing-server designation is never effective in production, even if a caller passes a
    /// forged boolean. Deploy validation separately rejects `testing_server=true` in production.
    #[must_use]
    pub fn testing_server_active(&self) -> bool {
        self.testing_server_attested && !self.is_production()
    }
}

/// Why a provider classification or destination was refused. The `code` is the stable API error
/// code; the message never contains secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyDenial {
    pub code: String,
    pub message: String,
}

impl PolicyDenial {
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    #[must_use]
    pub fn provider(message: impl Into<String>) -> Self {
        Self::new(PROVIDER_POLICY_VIOLATION, message)
    }

    #[must_use]
    pub fn destination(message: impl Into<String>) -> Self {
        Self::new(DESTINATION_NOT_ALLOWED, message)
    }
}

impl fmt::Display for PolicyDenial {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PolicyDenial {}

/// Endpoint class declared by the provider integration. It must agree with the provider class;
/// runtime policy never infers the class from URL substrings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EndpointClass {
    EmulatorProviderApi,
    EmulatorControlApi,
    OfficialSandboxApi,
    OfficialProductionApi,
    Unknown,
}

/// Destination decision returned by [`evaluate_outbound_target`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DestinationPolicy {
    pub allow_private_networks: bool,
    pub require_https: bool,
    pub verify_tls: bool,
    pub reject_redirects: bool,
    pub reject_metadata_addresses: bool,
    pub allowed_host_class: &'static str,
}

impl DestinationPolicy {
    const EMULATOR: Self = Self {
        allow_private_networks: true,
        require_https: false,
        verify_tls: true,
        reject_redirects: true,
        reject_metadata_addresses: true,
        allowed_host_class: "emulator_allowlist",
    };
    const OFFICIAL_SANDBOX: Self = Self {
        allow_private_networks: false,
        require_https: true,
        verify_tls: true,
        reject_redirects: true,
        reject_metadata_addresses: true,
        allowed_host_class: "official_sandbox_allowlist",
    };
    const OFFICIAL_PRODUCTION: Self = Self {
        allow_private_networks: false,
        require_https: true,
        verify_tls: true,
        reject_redirects: true,
        reject_metadata_addresses: true,
        allowed_host_class: "official_production_allowlist",
    };
}

/// Validates the legal pair and the deployment × execution-plane matrix.
///
/// The matrix is authoritative:
/// - Production / Live: only `OFFICIAL/PRODUCTION`.
/// - Production / Sandbox: `EMULATED/EMULATOR` or `OFFICIAL/SANDBOX`.
/// - Non-production non-testing / Live: only `OFFICIAL/PRODUCTION` (testing-server-only classes
///   require an explicit signed attestation; ordinary dev/test configs cannot opt in).
/// - Non-production non-testing / Sandbox: emulated or official sandbox.
/// - Attested testing server (never production) / Live: emulated always allowed; official sandbox
///   only when `allow_official_sandbox_on_live` is true; official production allowed per credentials.
/// - Any plane / Sandbox: duplicate of the non-production Sandbox behavior; production Sandbox is
///   covered above.
pub fn validate_provider_classification(
    ctx: &PolicyContext,
    source: ProviderSource,
    environment: ProviderEnvironment,
) -> Result<(), PolicyDenial> {
    let class = ProviderClass::new(source, environment);
    if !class.is_legal_pair() {
        return Err(PolicyDenial::provider(format!(
            "illegal provider classification {source:?}/{environment:?}: EMULATED_FAKE_RAILS requires EMULATOR and OFFICIAL_PROVIDER requires SANDBOX or PRODUCTION"
        )));
    }
    if ctx.is_production() {
        if ctx.testing_server_attested {
            // Defense in depth: production never treats an attestation as active.
        }
        return match (ctx.execution_plane, class) {
            (ExecutionPlane::Live, ProviderClass::OFFICIAL_PRODUCTION)
            | (ExecutionPlane::Sandbox, ProviderClass::EMULATED)
            | (ExecutionPlane::Sandbox, ProviderClass::OFFICIAL_SANDBOX) => Ok(()),
            _ => Err(PolicyDenial::provider(format!(
                "provider class {} is forbidden on the production {} plane",
                class.badge_key(),
                ctx.execution_plane
            ))),
        };
    }
    if ctx.testing_server_active() && ctx.execution_plane == ExecutionPlane::Live {
        return match class {
            ProviderClass::EMULATED => Ok(()),
            ProviderClass::OFFICIAL_SANDBOX if ctx.allow_official_sandbox_on_live => Ok(()),
            ProviderClass::OFFICIAL_SANDBOX => Err(PolicyDenial::provider(
                "official provider sandbox APIs on a testing-server Live plane require allow_official_sandbox_on_live = true",
            )),
            ProviderClass::OFFICIAL_PRODUCTION => Ok(()),
            _ => Err(PolicyDenial::provider(format!(
                "provider class {} is forbidden on the testing-server Live plane",
                class.badge_key()
            ))),
        };
    }
    match (ctx.execution_plane, class) {
        (ExecutionPlane::Live, ProviderClass::OFFICIAL_PRODUCTION) => Ok(()),
        (ExecutionPlane::Sandbox, ProviderClass::EMULATED)
        | (ExecutionPlane::Sandbox, ProviderClass::OFFICIAL_SANDBOX) => Ok(()),
        (ExecutionPlane::Live, _) => Err(PolicyDenial::provider(format!(
            "provider class {} is forbidden on the Live plane without a valid testing-server attestation (production/non-testing Live accepts only official production providers)",
            class.badge_key()
        ))),
        (ExecutionPlane::Sandbox, _) => Err(PolicyDenial::provider(
            "provider class is forbidden in the Sandbox plane",
        )),
    }
}

/// The legal provider classes for a context, in stable order.
#[must_use]
pub fn allowed_provider_classes(ctx: &PolicyContext) -> Vec<ProviderClass> {
    ProviderClass::ALL
        .iter()
        .copied()
        .filter(|class| {
            validate_provider_classification(ctx, class.source, class.environment).is_ok()
        })
        .collect()
}

/// Evaluates the destination rules for one outbound provider call. The endpoint class is derived
/// from the integration's stored classification, never guessed from provider names or URLs.
pub fn evaluate_outbound_target(
    ctx: &PolicyContext,
    source: ProviderSource,
    environment: ProviderEnvironment,
    endpoint_class: EndpointClass,
    host: &str,
) -> Result<DestinationPolicy, PolicyDenial> {
    validate_provider_classification(ctx, source, environment)?;
    let expected = match (source, environment) {
        (ProviderSource::EmulatedFakeRails, ProviderEnvironment::Emulator) => {
            EndpointClass::EmulatorProviderApi
        }
        (ProviderSource::OfficialProvider, ProviderEnvironment::Sandbox) => {
            EndpointClass::OfficialSandboxApi
        }
        (ProviderSource::OfficialProvider, ProviderEnvironment::Production) => {
            EndpointClass::OfficialProductionApi
        }
        _ => EndpointClass::Unknown,
    };
    if endpoint_class == EndpointClass::Unknown {
        return Err(PolicyDenial::destination(
            "unclassified provider endpoint: configure an explicit endpoint class and allowed host before execution",
        ));
    }
    if source == ProviderSource::EmulatedFakeRails
        && endpoint_class == EndpointClass::EmulatorControlApi
    {
        return Err(PolicyDenial::destination(
            "the Fake Rails testing/control API is not a provider payment endpoint",
        ));
    }
    if endpoint_class != expected {
        return Err(PolicyDenial::destination(format!(
            "endpoint class {endpoint_class:?} does not match provider classification {source:?}/{environment:?}"
        )));
    }
    let host = host.trim();
    if host.is_empty() || host.contains('/') || host.contains('@') || host.contains(' ') {
        return Err(PolicyDenial::destination(
            "provider host must be a bare hostname or IP literal",
        ));
    }
    if is_metadata_host(host) {
        return Err(PolicyDenial::destination(
            "cloud metadata addresses are never valid provider destinations",
        ));
    }
    if environment == ProviderEnvironment::Emulator
        && endpoint_class == EndpointClass::EmulatorProviderApi
    {
        Ok(DestinationPolicy::EMULATOR)
    } else if environment == ProviderEnvironment::Sandbox {
        Ok(DestinationPolicy::OFFICIAL_SANDBOX)
    } else {
        Ok(DestinationPolicy::OFFICIAL_PRODUCTION)
    }
}

fn is_metadata_host(host: &str) -> bool {
    let normalized = host
        .trim()
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "169.254.169.254"
            | "fd00:ec2::254"
            | "metadata.google.internal"
            | "metadata"
            | "instance-data"
    )
}

/// Validates the deploy-time testing-server designation: it is a non-production concept and
/// production config must refuse it before any attestation key is generated or signed.
pub fn validate_testing_server_designation(
    deployment_environment: DeploymentEnvironment,
    testing_server: bool,
) -> Result<(), PolicyDenial> {
    if testing_server && deployment_environment.is_production() {
        return Err(PolicyDenial::new(
            TESTING_SERVER_PRODUCTION_FORBIDDEN,
            "deployment.testing_server cannot be enabled in a production deployment",
        ));
    }
    Ok(())
}

/// Version of the signed testing-server attestation payload.
pub const ATTESTATION_VERSION: u8 = 1;

/// Decodes a 32-byte Ed25519 key seed from hex (64 chars) or standard/base64-url text.
pub fn decode_ed25519_seed(text: &str) -> Result<[u8; 32], PolicyDenial> {
    let trimmed = text.trim();
    let bytes = if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        hex_decode(trimmed)?
    } else {
        BASE64
            .decode(trimmed)
            .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed))
            .map_err(|_| {
                PolicyDenial::new(
                    TESTING_SERVER_ATTESTATION_INVALID,
                    "Ed25519 seed must be 64 hex characters or base64",
                )
            })?
    };
    bytes.try_into().map_err(|_| {
        PolicyDenial::new(
            TESTING_SERVER_ATTESTATION_INVALID,
            "Ed25519 seed must decode to exactly 32 bytes",
        )
    })
}

/// Encodes a raw Ed25519 public key in standard base64 for environment/credential transport.
#[must_use]
pub fn encode_verifying_key(key: &VerifyingKey) -> String {
    BASE64.encode(key.to_bytes())
}

/// Decodes an Ed25519 verifying (public) key from hex or standard/base64-url text.
pub fn decode_verifying_key(text: &str) -> Result<VerifyingKey, PolicyDenial> {
    let trimmed = text.trim();
    let bytes = if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        hex_decode(trimmed)?
    } else {
        BASE64
            .decode(trimmed)
            .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed))
            .map_err(|_| {
                PolicyDenial::new(
                    TESTING_SERVER_ATTESTATION_INVALID,
                    "Ed25519 public key must be 64 hex characters or base64",
                )
            })?
    };
    let raw: [u8; 32] = bytes.try_into().map_err(|_| {
        PolicyDenial::new(
            TESTING_SERVER_ATTESTATION_INVALID,
            "Ed25519 public key must decode to exactly 32 bytes",
        )
    })?;
    VerifyingKey::from_bytes(&raw).map_err(|_| {
        PolicyDenial::new(
            TESTING_SERVER_ATTESTATION_INVALID,
            "invalid Ed25519 public key",
        )
    })
}

/// Builds a signing key from a 32-byte seed encoded as hex or base64.
pub fn decode_signing_key(text: &str) -> Result<SigningKey, PolicyDenial> {
    Ok(SigningKey::from_bytes(&decode_ed25519_seed(text)?))
}

fn hex_decode(text: &str) -> Result<Vec<u8>, PolicyDenial> {
    let mut bytes = Vec::with_capacity(text.len() / 2);
    let chars: Vec<u8> = text.bytes().collect();
    for pair in chars.as_chunks::<2>().0 {
        let byte = (hex_nibble(pair[0]) << 4) | hex_nibble(pair[1]);
        bytes.push(byte);
    }
    if bytes.is_empty() {
        return Err(PolicyDenial::new(
            TESTING_SERVER_ATTESTATION_INVALID,
            "empty key text",
        ));
    }
    Ok(bytes)
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0,
    }
}

/// Canonical payload signed by the deploy control host and verified by core before allowing
/// testing-server provider classes on the Live plane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestingServerAttestationClaims {
    pub version: u8,
    pub deployment_name: String,
    pub environment: DeploymentEnvironment,
    pub testing_server: bool,
    pub issued_at: i64,
    pub expires_at: i64,
    pub config_fingerprint: String,
}

impl TestingServerAttestationClaims {
    pub fn new(
        deployment_name: impl Into<String>,
        environment: DeploymentEnvironment,
        issued_at: i64,
        expires_at: i64,
        config_fingerprint: impl Into<String>,
    ) -> Result<Self, PolicyDenial> {
        if environment.is_production() {
            return Err(PolicyDenial::new(
                TESTING_SERVER_PRODUCTION_FORBIDDEN,
                "a testing-server attestation can never be issued for a production deployment",
            ));
        }
        Ok(Self {
            version: ATTESTATION_VERSION,
            deployment_name: deployment_name.into(),
            environment,
            testing_server: true,
            issued_at,
            expires_at,
            config_fingerprint: config_fingerprint.into(),
        })
    }

    /// Canonical JSON bytes for signing/verification. Field order is fixed by the struct.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, PolicyDenial> {
        serde_json::to_vec(self).map_err(|error| {
            PolicyDenial::new(
                TESTING_SERVER_ATTESTATION_INVALID,
                format!("attestation payload could not be encoded: {error}"),
            )
        })
    }
}

/// Signed attestation envelope delivered as a systemd `LoadCredential`/environment JSON value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedTestingServerAttestation {
    pub key_id: String,
    pub payload: TestingServerAttestationClaims,
    pub signature: String,
}

impl SignedTestingServerAttestation {
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(raw: &str) -> Result<Self, PolicyDenial> {
        serde_json::from_str(raw).map_err(|error| {
            PolicyDenial::new(
                TESTING_SERVER_ATTESTATION_INVALID,
                format!("attestation is not valid JSON: {error}"),
            )
        })
    }
}

/// Signs the claims with an Ed25519 deploy key. Signing itself does not validate the environment;
/// callers must already have rejected production via [`validate_testing_server_designation`].
pub fn sign_testing_server_attestation(
    claims: &TestingServerAttestationClaims,
    signing_key: &SigningKey,
    key_id: impl Into<String>,
) -> Result<SignedTestingServerAttestation, PolicyDenial> {
    if claims.environment.is_production() {
        return Err(PolicyDenial::new(
            TESTING_SERVER_PRODUCTION_FORBIDDEN,
            "refusing to sign a testing-server attestation for production",
        ));
    }
    let bytes = claims.canonical_bytes()?;
    let signature = signing_key.sign(&bytes);
    Ok(SignedTestingServerAttestation {
        key_id: key_id.into(),
        payload: claims.clone(),
        signature: BASE64.encode(signature.to_bytes()),
    })
}

/// Verifies the signature, binding, expiry and non-production rule. Returns the verified claims.
pub fn verify_testing_server_attestation(
    raw: &str,
    verifying_key: &VerifyingKey,
    expected_deployment_name: &str,
    expected_environment: DeploymentEnvironment,
    now: i64,
) -> Result<TestingServerAttestationClaims, PolicyDenial> {
    verify_testing_server_attestation_with_keys(
        raw,
        &[("".to_owned(), *verifying_key)],
        expected_deployment_name,
        expected_environment,
        None,
        &[],
        now,
    )
}

/// Verifies an attestation against one expected configuration fingerprint and an optional list
/// of allowed signing `key_id`s. An empty `allowed_key_ids` accepts any key id signed by the
/// supplied verifying key. Pass `expected_config_fingerprint = Some(hash)` whenever the caller can
/// compute the deployment fingerprint: the signed claim must match it exactly.
pub fn verify_testing_server_attestation_bound(
    raw: &str,
    verifying_key: &VerifyingKey,
    expected_deployment_name: &str,
    expected_environment: DeploymentEnvironment,
    expected_config_fingerprint: Option<&str>,
    allowed_key_ids: &[String],
    now: i64,
) -> Result<TestingServerAttestationClaims, PolicyDenial> {
    verify_testing_server_attestation_with_keys(
        raw,
        &[("".to_owned(), *verifying_key)],
        expected_deployment_name,
        expected_environment,
        expected_config_fingerprint,
        allowed_key_ids,
        now,
    )
}

/// Parses a key-rotation overlap keyring delivered as a JSON object
/// `{"<key_id>": "<hex-or-base64-ed25519-public-key>"}`. An empty document is an empty keyring.
pub fn parse_attestation_keyring(raw: &str) -> Result<Vec<(String, VerifyingKey)>, PolicyDenial> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let map: std::collections::BTreeMap<String, String> =
        serde_json::from_str(trimmed).map_err(|error| {
            PolicyDenial::new(
                TESTING_SERVER_ATTESTATION_INVALID,
                format!(
                    "attestation keyring is not a JSON object of key_id -> public key: {error}"
                ),
            )
        })?;
    let mut keys = Vec::with_capacity(map.len());
    for (key_id, encoded) in map {
        if key_id.trim().is_empty() {
            return Err(PolicyDenial::new(
                TESTING_SERVER_ATTESTATION_INVALID,
                "attestation keyring contains an empty key_id",
            ));
        }
        let key = decode_verifying_key(&encoded)?;
        keys.push((key_id, key));
    }
    Ok(keys)
}

/// Verifies an attestation against a keyring (current key plus rotation-overlap keys), an
/// expected configuration fingerprint and an allowed `key_id` list. The envelope `key_id` must
/// match a keyring entry and the entry must verify the signature.
pub fn verify_testing_server_attestation_keyring(
    raw: &str,
    keyring: &[(String, VerifyingKey)],
    expected_deployment_name: &str,
    expected_environment: DeploymentEnvironment,
    expected_config_fingerprint: Option<&str>,
    allowed_key_ids: &[String],
    now: i64,
) -> Result<TestingServerAttestationClaims, PolicyDenial> {
    if keyring.is_empty() {
        return Err(PolicyDenial::new(
            TESTING_SERVER_ATTESTATION_INVALID,
            "testing-server attestation rejected: empty verification keyring",
        ));
    }
    verify_testing_server_attestation_with_keys(
        raw,
        keyring,
        expected_deployment_name,
        expected_environment,
        expected_config_fingerprint,
        allowed_key_ids,
        now,
    )
}

fn verify_testing_server_attestation_with_keys(
    raw: &str,
    keys: &[(String, VerifyingKey)],
    expected_deployment_name: &str,
    expected_environment: DeploymentEnvironment,
    expected_config_fingerprint: Option<&str>,
    allowed_key_ids: &[String],
    now: i64,
) -> Result<TestingServerAttestationClaims, PolicyDenial> {
    let envelope = SignedTestingServerAttestation::from_json(raw)?;
    let invalid = |detail: &str| {
        PolicyDenial::new(
            TESTING_SERVER_ATTESTATION_INVALID,
            format!("testing-server attestation rejected: {detail}"),
        )
    };
    if envelope.payload.version != ATTESTATION_VERSION {
        return Err(invalid("unsupported version"));
    }
    if !envelope.payload.testing_server {
        return Err(invalid("testing_server claim is false"));
    }
    if envelope.payload.environment.is_production() || expected_environment.is_production() {
        return Err(invalid(
            "production cannot accept a testing-server attestation",
        ));
    }
    if envelope.payload.environment != expected_environment {
        return Err(invalid("deployment environment mismatch"));
    }
    if envelope.payload.deployment_name != expected_deployment_name {
        return Err(invalid("deployment name mismatch"));
    }
    if envelope.payload.expires_at <= now {
        return Err(invalid("expired"));
    }
    if envelope.payload.issued_at > now.saturating_add(300) {
        return Err(invalid("issued in the future"));
    }
    if envelope.key_id.trim().is_empty() {
        return Err(invalid("key_id is empty"));
    }
    if let Some(expected) = expected_config_fingerprint
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if envelope.payload.config_fingerprint != expected {
            return Err(invalid("configuration fingerprint mismatch"));
        }
    }
    if !allowed_key_ids.is_empty() && !allowed_key_ids.iter().any(|id| id == &envelope.key_id) {
        return Err(invalid("key_id is not in the allowed key list"));
    }
    let bytes = envelope.payload.canonical_bytes()?;
    let signature_bytes = BASE64
        .decode(envelope.signature.trim())
        .map_err(|_| invalid("signature is not base64"))?;
    let signature =
        Signature::from_slice(&signature_bytes).map_err(|_| invalid("signature length invalid"))?;
    let named = keys.iter().filter(|(id, _)| !id.is_empty()).count();
    let candidates: Vec<&VerifyingKey> = if named == 0 {
        keys.iter().map(|(_, key)| key).collect()
    } else {
        let matched: Vec<&VerifyingKey> = keys
            .iter()
            .filter(|(id, _)| id == &envelope.key_id)
            .map(|(_, key)| key)
            .collect();
        if matched.is_empty() {
            return Err(invalid("unknown key_id"));
        }
        matched
    };
    if candidates
        .iter()
        .any(|key| key.verify(&bytes, &signature).is_ok())
    {
        return Ok(envelope.payload);
    }
    Err(invalid("signature mismatch"))
}

/// True when a key id is included in the configured overlap allowlist, or the allowlist is empty.
#[must_use]
pub fn attestation_key_id_allowed(key_id: &str, allowed: &[String]) -> bool {
    allowed.is_empty() || allowed.iter().any(|candidate| candidate == key_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(env: DeploymentEnvironment, plane: ExecutionPlane) -> PolicyContext {
        PolicyContext::new(env, plane)
    }

    #[test]
    fn exhaustive_matrix_matches_the_authoritative_table() {
        let deployments = [
            DeploymentEnvironment::Development,
            DeploymentEnvironment::Test,
            DeploymentEnvironment::Staging,
            DeploymentEnvironment::Production,
        ];
        let planes = [ExecutionPlane::Live, ExecutionPlane::Sandbox];
        let classes = ProviderClass::ALL;
        for deployment in deployments {
            for plane in planes {
                for attested in [false, true] {
                    for allow_sb_on_live in [false, true] {
                        let context = PolicyContext {
                            deployment_environment: deployment,
                            testing_server_attested: attested,
                            allow_official_sandbox_on_live: allow_sb_on_live,
                            execution_plane: plane,
                        };
                        for class in classes {
                            let verdict = validate_provider_classification(
                                &context,
                                class.source,
                                class.environment,
                            );
                            let expected = if deployment.is_production() {
                                matches!(
                                    (plane, class),
                                    (ExecutionPlane::Live, ProviderClass::OFFICIAL_PRODUCTION)
                                        | (ExecutionPlane::Sandbox, ProviderClass::EMULATED)
                                        | (
                                            ExecutionPlane::Sandbox,
                                            ProviderClass::OFFICIAL_SANDBOX
                                        )
                                )
                            } else if attested && plane == ExecutionPlane::Live {
                                match class {
                                    ProviderClass::EMULATED => true,
                                    ProviderClass::OFFICIAL_SANDBOX => allow_sb_on_live,
                                    ProviderClass::OFFICIAL_PRODUCTION => true,
                                    _ => false,
                                }
                            } else {
                                matches!(
                                    (plane, class),
                                    (ExecutionPlane::Live, ProviderClass::OFFICIAL_PRODUCTION)
                                        | (ExecutionPlane::Sandbox, ProviderClass::EMULATED)
                                        | (
                                            ExecutionPlane::Sandbox,
                                            ProviderClass::OFFICIAL_SANDBOX
                                        )
                                )
                            };
                            assert_eq!(
                                verdict.is_ok(),
                                expected,
                                "deployment={deployment} plane={plane} attested={attested} allow_sb={allow_sb_on_live} class={class:?} verdict={verdict:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn illegal_source_environment_pairs_are_rejected_everywhere() {
        let context =
            PolicyContext::new(DeploymentEnvironment::Development, ExecutionPlane::Sandbox);
        for (source, environment) in [
            (
                ProviderSource::EmulatedFakeRails,
                ProviderEnvironment::Sandbox,
            ),
            (
                ProviderSource::EmulatedFakeRails,
                ProviderEnvironment::Production,
            ),
            (
                ProviderSource::OfficialProvider,
                ProviderEnvironment::Emulator,
            ),
        ] {
            let denial = validate_provider_classification(&context, source, environment)
                .expect_err("illegal pair");
            assert_eq!(denial.code, PROVIDER_POLICY_VIOLATION);
        }
    }

    #[test]
    fn production_never_activates_testing_server_even_with_forged_boolean() {
        let mut context =
            PolicyContext::new(DeploymentEnvironment::Production, ExecutionPlane::Live);
        context.testing_server_attested = true;
        assert!(!context.testing_server_active());
        assert!(validate_provider_classification(
            &context,
            ProviderSource::EmulatedFakeRails,
            ProviderEnvironment::Emulator
        )
        .is_err());
        assert!(validate_provider_classification(
            &context,
            ProviderSource::OfficialProvider,
            ProviderEnvironment::Sandbox
        )
        .is_err());
    }

    #[test]
    fn allowed_classes_follow_context() {
        let prod_sandbox = ctx(DeploymentEnvironment::Production, ExecutionPlane::Sandbox);
        assert_eq!(
            allowed_provider_classes(&prod_sandbox),
            vec![ProviderClass::EMULATED, ProviderClass::OFFICIAL_SANDBOX]
        );
        let live = ctx(DeploymentEnvironment::Production, ExecutionPlane::Live);
        assert_eq!(
            allowed_provider_classes(&live),
            vec![ProviderClass::OFFICIAL_PRODUCTION]
        );
        let mut testing = ctx(DeploymentEnvironment::Test, ExecutionPlane::Live)
            .with_testing_server(true)
            .with_official_sandbox_on_live(true);
        assert_eq!(
            allowed_provider_classes(&testing),
            vec![
                ProviderClass::EMULATED,
                ProviderClass::OFFICIAL_SANDBOX,
                ProviderClass::OFFICIAL_PRODUCTION
            ]
        );
        testing.allow_official_sandbox_on_live = false;
        assert!(!allowed_provider_classes(&testing).contains(&ProviderClass::OFFICIAL_SANDBOX));
    }

    #[test]
    fn outbound_target_requires_a_matching_class_and_rejects_metadata() {
        let sandbox = ctx(DeploymentEnvironment::Production, ExecutionPlane::Sandbox);
        let policy = evaluate_outbound_target(
            &sandbox,
            ProviderSource::EmulatedFakeRails,
            ProviderEnvironment::Emulator,
            EndpointClass::EmulatorProviderApi,
            "fake-rails.internal",
        )
        .expect("emulated destination");
        assert!(policy.allow_private_networks);
        assert_eq!(policy.allowed_host_class, "emulator_allowlist");

        let policy = evaluate_outbound_target(
            &sandbox,
            ProviderSource::OfficialProvider,
            ProviderEnvironment::Sandbox,
            EndpointClass::OfficialSandboxApi,
            "sandbox.provider.test",
        )
        .expect("official sandbox destination");
        assert!(policy.require_https);
        assert!(!policy.allow_private_networks);

        for class in [
            EndpointClass::Unknown,
            EndpointClass::EmulatorControlApi,
            EndpointClass::OfficialProductionApi,
        ] {
            assert!(evaluate_outbound_target(
                &sandbox,
                ProviderSource::EmulatedFakeRails,
                ProviderEnvironment::Emulator,
                class,
                "fake-rails.internal",
            )
            .is_err());
        }
        assert!(evaluate_outbound_target(
            &sandbox,
            ProviderSource::OfficialProvider,
            ProviderEnvironment::Sandbox,
            EndpointClass::OfficialSandboxApi,
            "169.254.169.254",
        )
        .is_err());
        let live = ctx(DeploymentEnvironment::Production, ExecutionPlane::Live);
        assert!(evaluate_outbound_target(
            &live,
            ProviderSource::EmulatedFakeRails,
            ProviderEnvironment::Emulator,
            EndpointClass::EmulatorProviderApi,
            "fake-rails.internal",
        )
        .is_err());
    }

    #[test]
    fn attestation_sign_verify_binding_expiry_and_production_refusal() {
        let signing_key = SigningKey::from_bytes(&[7_u8; 32]);
        let verifying_key = signing_key.verifying_key();
        let claims = TestingServerAttestationClaims::new(
            "dev-test-server",
            DeploymentEnvironment::Test,
            1_000,
            2_000,
            "fingerprint-1",
        )
        .expect("claims");
        let signed = sign_testing_server_attestation(&claims, &signing_key, "key-1").expect("sign");
        let raw = signed.to_json();
        let verified = verify_testing_server_attestation(
            &raw,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Test,
            1_500,
        )
        .expect("verify");
        assert_eq!(verified, claims);

        assert!(verify_testing_server_attestation(
            &raw,
            &verifying_key,
            "other-server",
            DeploymentEnvironment::Test,
            1_500,
        )
        .is_err());
        assert!(verify_testing_server_attestation(
            &raw,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Staging,
            1_500,
        )
        .is_err());
        assert!(verify_testing_server_attestation(
            &raw,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Test,
            2_000,
        )
        .is_err());
        assert!(verify_testing_server_attestation(
            &raw,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Production,
            1_500,
        )
        .is_err());
        let tampered = raw.replace("fingerprint-1", "fingerprint-2");
        assert!(verify_testing_server_attestation(
            &tampered,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Test,
            1_500,
        )
        .is_err());
        assert!(TestingServerAttestationClaims::new(
            "prod",
            DeploymentEnvironment::Production,
            1_000,
            2_000,
            "fp"
        )
        .is_err());
        let mut prod_claims = claims.clone();
        prod_claims.environment = DeploymentEnvironment::Production;
        assert!(sign_testing_server_attestation(&prod_claims, &signing_key, "key-1").is_err());
        assert!(
            validate_testing_server_designation(DeploymentEnvironment::Production, true).is_err()
        );
        assert!(validate_testing_server_designation(DeploymentEnvironment::Test, true).is_ok());
    }

    #[test]
    fn bound_verification_checks_fingerprint_key_id_allowlist_and_overlap_keyring() {
        let signing_key = SigningKey::from_bytes(&[7_u8; 32]);
        let old_key = SigningKey::from_bytes(&[8_u8; 32]);
        let other_key = SigningKey::from_bytes(&[9_u8; 32]);
        let claims = TestingServerAttestationClaims::new(
            "dev-test-server",
            DeploymentEnvironment::Test,
            1_000,
            2_000,
            "fp-expected",
        )
        .expect("claims");
        let signed =
            sign_testing_server_attestation(&claims, &signing_key, "att-v1-current").expect("sign");
        let raw = signed.to_json();
        let verifying_key = signing_key.verifying_key();

        // Matching fingerprint + allowed key id verifies.
        verify_testing_server_attestation_bound(
            &raw,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Test,
            Some("fp-expected"),
            &["att-v1-current".to_owned(), "att-v1-old".to_owned()],
            1_500,
        )
        .expect("bound verification");

        // Wrong fingerprint fails even with a valid signature.
        let wrong_fp = verify_testing_server_attestation_bound(
            &raw,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Test,
            Some("fp-other"),
            &[],
            1_500,
        )
        .expect_err("fingerprint mismatch");
        assert!(wrong_fp
            .message
            .contains("configuration fingerprint mismatch"));

        // Unknown key id outside the allowlist fails.
        let unknown = verify_testing_server_attestation_bound(
            &raw,
            &verifying_key,
            "dev-test-server",
            DeploymentEnvironment::Test,
            Some("fp-expected"),
            &["att-v1-other".to_owned()],
            1_500,
        )
        .expect_err("key id not allowed");
        assert!(unknown.message.contains("key_id"));

        // Rotation overlap: the keyring accepts a token signed by a previous key that is still in
        // the overlap window, and rejects an unknown key id or tampered payload.
        let old_claims = TestingServerAttestationClaims::new(
            "dev-test-server",
            DeploymentEnvironment::Test,
            900,
            3_000,
            "fp-expected",
        )
        .expect("old claims");
        let old_signed =
            sign_testing_server_attestation(&old_claims, &old_key, "att-v1-old").expect("old sign");
        let keyring = vec![
            ("att-v1-current".to_owned(), signing_key.verifying_key()),
            ("att-v1-old".to_owned(), old_key.verifying_key()),
        ];
        let claims_old = verify_testing_server_attestation_keyring(
            &old_signed.to_json(),
            &keyring,
            "dev-test-server",
            DeploymentEnvironment::Test,
            Some("fp-expected"),
            &["att-v1-current".to_owned(), "att-v1-old".to_owned()],
            1_500,
        )
        .expect("overlap key verifies");
        assert_eq!(claims_old.issued_at, 900);
        verify_testing_server_attestation_keyring(
            &old_signed.to_json(),
            &keyring,
            "dev-test-server",
            DeploymentEnvironment::Test,
            Some("fp-expected"),
            &["att-v1-current".to_owned(), "att-v1-old".to_owned()],
            3_000,
        )
        .expect_err("expired overlap token");
        let unknown_signed =
            sign_testing_server_attestation(&claims, &other_key, "att-v1-unknown").expect("sign");
        verify_testing_server_attestation_keyring(
            &unknown_signed.to_json(),
            &keyring,
            "dev-test-server",
            DeploymentEnvironment::Test,
            Some("fp-expected"),
            &[],
            1_500,
        )
        .expect_err("unknown key id");
        let tampered = raw.replace("fp-expected", "fp-expectedx");
        verify_testing_server_attestation_keyring(
            &tampered,
            &keyring,
            "dev-test-server",
            DeploymentEnvironment::Test,
            Some("fp-expected"),
            &[],
            1_500,
        )
        .expect_err("tampered payload");

        let parsed = parse_attestation_keyring(&format!(
            r#"{{"att-v1-current":"{}","att-v1-old":"{}"}}"#,
            encode_verifying_key(&verifying_key),
            encode_verifying_key(&old_key.verifying_key())
        ))
        .expect("keyring json");
        assert_eq!(parsed.len(), 2);
        assert!(parse_attestation_keyring("not-json").is_err());
        assert!(parse_attestation_keyring("").expect("empty").is_empty());
    }
}
