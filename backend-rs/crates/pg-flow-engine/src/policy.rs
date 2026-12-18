//! Provider-policy-driven outbound destination decisions (AD-04/AD-07, CORE-A-02/09).
//!
//! The single policy authority is [`pg_provider_policy`]. This module derives the per-call
//! destination rules from:
//!
//! - the runtime [`PolicyContext`] (deployment environment, execution plane, verified
//!   testing-server attestation, official-sandbox-on-live opt-in);
//! - the attempt/gateway provider classification snapshot (`ProviderSource` +
//!   `ProviderEnvironment`);
//! - the integration's declared endpoint class (or the class implied by the provider class when
//!   the integration has no explicit endpoint class yet);
//! - the configured host allowlists (gateway environment `allowed_hosts` for official providers,
//!   the scoped emulator host allowlist for emulated providers).
//!
//! Runtime policy never infers a destination class from URL substrings or provider names. An
//! unknown/missing classification fails closed. Official provider endpoints require HTTPS and
//! public addresses; emulated endpoints are restricted to the configured emulator host allowlist,
//! with plain HTTP only when the deployment explicitly enables it outside production.

#![forbid(unsafe_code)]

use pg_provider_policy::{
    evaluate_outbound_target, DestinationPolicy, EndpointClass, PolicyContext, ProviderEnvironment,
    ProviderSource,
};
use url::Url;

use crate::error::{codes, EngineError};

/// The runtime inputs of one attempt's outbound policy. Built by the core service from the
/// runtime configuration and the attempt's pinned gateway classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboundPolicyOptions {
    /// Deployment × execution-plane policy context (from the verified core configuration).
    pub policy_context: PolicyContext,
    /// The persisted provider source snapshot of the attempt (`EMULATED_FAKE_RAILS` or
    /// `OFFICIAL_PROVIDER`). Missing or unknown values fail closed.
    pub provider_source: Option<String>,
    /// The persisted provider environment snapshot (`EMULATOR`, `SANDBOX`, `PRODUCTION`).
    pub provider_environment: Option<String>,
    /// Explicit stored endpoint class; `None` derives the expected class from the provider
    /// classification. An explicit value that disagrees is rejected by the policy evaluator.
    pub endpoint_class: Option<String>,
    /// `gateway_environments.allowed_hosts` of the pinned gateway version environment. Used for
    /// official provider endpoints; must be non-empty for any official call.
    pub gateway_allowed_hosts: Vec<String>,
    /// The scoped emulator (Fake Rails) host allowlist. Used only for emulated providers.
    pub emulator_hosts: Vec<String>,
    /// Extra ports permitted for emulated endpoints (the emulator listens off 443).
    pub emulator_extra_ports: Vec<u16>,
    /// Plain HTTP is permitted for emulated endpoints only when this is set and the deployment is
    /// not production.
    pub allow_insecure_http_emulator: bool,
    /// Extra ports permitted for official endpoints (empty by default: HTTPS 443 only).
    pub official_extra_ports: Vec<u16>,
}

impl OutboundPolicyOptions {
    /// A policy for the given context and classification with no host configured yet.
    #[must_use]
    pub fn new(
        policy_context: PolicyContext,
        provider_source: impl Into<String>,
        provider_environment: impl Into<String>,
    ) -> Self {
        Self {
            policy_context,
            provider_source: Some(provider_source.into()),
            provider_environment: Some(provider_environment.into()),
            endpoint_class: None,
            gateway_allowed_hosts: Vec::new(),
            emulator_hosts: Vec::new(),
            emulator_extra_ports: Vec::new(),
            allow_insecure_http_emulator: false,
            official_extra_ports: Vec::new(),
        }
    }
}

/// The resolved destination rules of one outbound URL after policy evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedOutboundPolicy {
    pub source: ProviderSource,
    pub environment: ProviderEnvironment,
    pub endpoint_class: EndpointClass,
    pub destination: DestinationPolicy,
    /// The host allowlist the request must satisfy (already normalized).
    pub allowed_hosts: Vec<String>,
    pub require_https: bool,
    pub allow_private_hosts: bool,
    pub allow_insecure_http: bool,
    /// Extra ports allowed beyond 443 (and 80 when plain HTTP emulated is allowed).
    pub extra_ports: Vec<u16>,
    /// The normalized host (without IPv6 brackets) for diagnostics.
    pub host: String,
}

/// Resolves the effective outbound policy for one URL. Returns a stable error code and never
/// sends a packet: callers must call this before the egress port.
///
/// # Errors
/// - `PROVIDER_POLICY_UNRESOLVED` when the provider classification snapshot is missing/invalid;
/// - `PROVIDER_POLICY_VIOLATION` when the provider class or deployment/plane combination is
///   forbidden by the shared policy matrix;
/// - `DESTINATION_NOT_ALLOWED` for an unclassified endpoint, a mismatched endpoint class, a
///   metadata/private/plain-HTTP destination or a host outside the effective allowlist;
/// - `HOST_ALLOWLIST_EMPTY` when the effective allowlist is empty.
pub fn resolve_outbound_target(
    options: &OutboundPolicyOptions,
    url: &str,
) -> Result<ResolvedOutboundPolicy, EngineError> {
    let parsed = Url::parse(url).map_err(|_| {
        EngineError::new(
            400,
            codes::DESTINATION_NOT_ALLOWED,
            "Outbound URL is invalid",
        )
    })?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    let serialized_host = parsed
        .host_str()
        .map(str::to_owned)
        .filter(|host| !host.is_empty())
        .ok_or_else(|| {
            EngineError::new(
                400,
                codes::DESTINATION_NOT_ALLOWED,
                "Outbound URL has no host",
            )
        })?;
    let host = normalize_host(&serialized_host);
    let port = parsed.port_or_known_default().ok_or_else(|| {
        EngineError::new(
            400,
            codes::DESTINATION_NOT_ALLOWED,
            "Outbound URL has no valid port",
        )
    })?;

    let source = options
        .provider_source
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(ProviderSource::parse)
        .ok_or_else(|| {
            EngineError::new(
                400,
                codes::PROVIDER_POLICY_UNRESOLVED,
                "The attempt has no valid provider source classification; refusing outbound execution",
            )
        })?;
    let environment = options
        .provider_environment
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(ProviderEnvironment::parse)
        .ok_or_else(|| {
            EngineError::new(
                400,
                codes::PROVIDER_POLICY_UNRESOLVED,
                "The attempt has no valid provider environment classification; refusing outbound execution",
            )
        })?;

    let endpoint_class = match options.endpoint_class.as_deref() {
        Some(raw) if !raw.trim().is_empty() => parse_endpoint_class(raw).ok_or_else(|| {
            EngineError::new(
                400,
                codes::DESTINATION_NOT_ALLOWED,
                format!("Unknown provider endpoint class '{raw}'"),
            )
        })?,
        _ => expected_endpoint_class(source, environment),
    };

    let destination = evaluate_outbound_target(
        &options.policy_context,
        source,
        environment,
        endpoint_class,
        &serialized_host,
    )
    .map_err(|denial| {
        let code = if denial.code == pg_provider_policy::PROVIDER_POLICY_VIOLATION {
            codes::PROVIDER_POLICY_VIOLATION
        } else {
            codes::DESTINATION_NOT_ALLOWED
        };
        EngineError::new(400, code, denial.message)
    })?;

    if is_metadata_destination(&serialized_host) {
        return Err(EngineError::new(
            400,
            codes::DESTINATION_NOT_ALLOWED,
            "Cloud metadata addresses are never valid provider destinations",
        ));
    }

    let emulated = matches!(
        (source, environment),
        (
            ProviderSource::EmulatedFakeRails,
            ProviderEnvironment::Emulator
        )
    );
    let allow_insecure_http =
        emulated && options.allow_insecure_http_emulator && !options.policy_context.is_production();
    let require_https = destination.require_https || !allow_insecure_http;

    match scheme.as_str() {
        "https" => {}
        "http" if allow_insecure_http && !require_https => {}
        _ => {
            return Err(EngineError::new(
                400,
                codes::DESTINATION_NOT_ALLOWED,
                if destination.require_https || !emulated {
                    "Provider endpoints require HTTPS"
                } else {
                    "Plain HTTP is not enabled for emulated provider endpoints"
                },
            ))
        }
    }

    let allow_private_hosts = destination.allow_private_networks;
    if !allow_private_hosts && is_private_or_local_host(&host) {
        return Err(EngineError::new(
            400,
            codes::DESTINATION_NOT_ALLOWED,
            "Private, loopback and link-local provider destinations are not allowed",
        ));
    }

    let mut extra_ports = if emulated {
        options.emulator_extra_ports.clone()
    } else {
        options.official_extra_ports.clone()
    };
    extra_ports.retain(|entry| *entry != 443 && *entry != 80);

    let port_allowed = port == 443
        || (emulated && allow_insecure_http && port == 80)
        || extra_ports.contains(&port);
    if !port_allowed {
        return Err(EngineError::new(
            400,
            codes::DESTINATION_NOT_ALLOWED,
            format!("Outbound port {port} is not permitted by the provider destination policy"),
        ));
    }

    let configured_allowlist = if emulated {
        &options.emulator_hosts
    } else {
        &options.gateway_allowed_hosts
    };
    let host_with_port = match parsed.port() {
        Some(explicit) => format!("{serialized_host}:{explicit}"),
        None => serialized_host.clone(),
    };
    let normalized_host_with_port = match parsed.port() {
        Some(explicit) => format!("{host}:{explicit}"),
        None => host.clone(),
    };
    let normalized_serialized = normalize_allowlist_entry(&serialized_host);
    let normalized_emulator_hosts: Vec<String> = options
        .emulator_hosts
        .iter()
        .map(|entry| normalize_allowlist_entry(entry))
        .collect();
    if !emulated {
        let matches_emulator = normalized_emulator_hosts.iter().any(|entry| {
            entry == &normalized_serialized
                || entry == &host
                || entry == &host_with_port
                || entry == &normalized_host_with_port
        });
        if matches_emulator {
            return Err(EngineError::new(
                400,
                codes::DESTINATION_NOT_ALLOWED,
                "Official provider endpoints may never target the emulated provider host allowlist",
            ));
        }
    }
    let allowed_hosts: Vec<String> = configured_allowlist
        .iter()
        .map(|entry| normalize_allowlist_entry(entry))
        .filter(|entry| !entry.is_empty())
        .collect();
    if allowed_hosts.is_empty() {
        return Err(EngineError::new(
            400,
            codes::HOST_ALLOWLIST_EMPTY,
            if emulated {
                "No emulator provider host allowlist is configured; refusing the request"
            } else {
                "No official provider host allowlist is configured; refusing the request"
            },
        ));
    }
    if !allowed_hosts.iter().any(|entry| {
        entry == &normalized_serialized
            || entry == &host
            || entry == &host_with_port
            || entry == &normalized_host_with_port
    }) {
        return Err(EngineError::new(
            400,
            codes::DESTINATION_NOT_ALLOWED,
            format!(
                "Destination host '{serialized_host}' is not on the configured provider allowlist"
            ),
        ));
    }

    Ok(ResolvedOutboundPolicy {
        source,
        environment,
        endpoint_class,
        destination,
        allowed_hosts: {
            let mut hosts = allowed_hosts;
            for extra in [
                &serialized_host,
                &host_with_port,
                &host,
                &normalized_host_with_port,
            ] {
                if !hosts.contains(extra) {
                    hosts.push(extra.clone());
                }
            }
            hosts
        },
        require_https,
        allow_private_hosts,
        allow_insecure_http,
        extra_ports,
        host,
    })
}

fn parse_endpoint_class(raw: &str) -> Option<EndpointClass> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "EMULATOR_PROVIDER_API" => Some(EndpointClass::EmulatorProviderApi),
        "EMULATOR_CONTROL_API" => Some(EndpointClass::EmulatorControlApi),
        "OFFICIAL_SANDBOX_API" => Some(EndpointClass::OfficialSandboxApi),
        "OFFICIAL_PRODUCTION_API" => Some(EndpointClass::OfficialProductionApi),
        "UNKNOWN" => Some(EndpointClass::Unknown),
        _ => None,
    }
}

/// The endpoint class implied by a legal provider classification.
#[must_use]
pub fn expected_endpoint_class(
    source: ProviderSource,
    environment: ProviderEnvironment,
) -> EndpointClass {
    match (source, environment) {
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
    }
}

/// Normalizes a host from a URL / allowlist entry (lowercase, one trailing dot removed, IPv6
/// brackets removed).
#[must_use]
pub fn normalize_host(value: &str) -> String {
    let trimmed = value.trim();
    let without_dot = trimmed.strip_suffix('.').unwrap_or(trimmed);
    let unbracketed = without_dot
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(without_dot);
    unbracketed.to_ascii_lowercase()
}

fn normalize_allowlist_entry(value: &str) -> String {
    // Preserve `host:port` entries while normalizing the host part. An IPv6 literal without a
    // port keeps its colons.
    let trimmed = value.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((host, after)) = rest.split_once(']') {
            if let Some(port) = after.strip_prefix(':') {
                if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
                    return format!("[{}]:{port}", host.to_ascii_lowercase());
                }
            }
            return host.to_ascii_lowercase();
        }
    }
    if trimmed.matches(':').count() == 1 {
        if let Some((host, port)) = trimmed.rsplit_once(':') {
            if !host.is_empty() && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
                return format!("{}:{}", normalize_host(host), port);
            }
        }
    }
    normalize_host(trimmed)
}

/// True for cloud metadata host names and link-local/metadata addresses. Applied to every provider
/// class, including emulated providers (which otherwise permit private networks).
#[must_use]
pub fn is_metadata_destination(host: &str) -> bool {
    let normalized = normalize_host(host);
    if matches!(
        normalized.as_str(),
        "metadata"
            | "metadata.google.internal"
            | "instance-data"
            | "metadata.goog"
            | "100.100.100.200"
    ) {
        return true;
    }
    let Ok(address) = normalized.parse::<std::net::IpAddr>() else {
        return false;
    };
    match address {
        std::net::IpAddr::V4(v4) => {
            let octets = v4.octets();
            // 169.254.0.0/16 (link-local, includes 169.254.169.254 and AWS ECS metadata).
            octets[0] == 169 && octets[1] == 254
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                let octets = mapped.octets();
                return octets[0] == 169 && octets[1] == 254;
            }
            let segments = v6.segments();
            // AWS IMDSv6 fd00:ec2::254 and link-local fe80::/10.
            (segments[0] == 0xfd00
                && segments[1] == 0x0ec2
                && segments[2] == 0
                && segments[3] == 0
                && segments[4] == 0
                && segments[5] == 0
                && segments[6] == 0
                && segments[7] == 0x0254)
                || (segments[0] & 0xffc0) == 0xfe80
        }
    }
}

/// True for loopback, private, link-local and local-suffix host names/literals.
#[must_use]
pub fn is_private_or_local_host(host: &str) -> bool {
    let normalized = normalize_host(host);
    if normalized.is_empty() {
        return true;
    }
    if normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || normalized.ends_with(".internal")
    {
        return true;
    }
    if let Ok(address) = normalized.parse::<std::net::IpAddr>() {
        return !pg_egress::is_public_ip(address);
    }
    false
}

/// Validates a provider endpoint host against the policy's effective classification without a
/// full URL (used by adapters that already hold a resolved URL).
pub fn validate_policy_host(
    options: &OutboundPolicyOptions,
    url: &str,
) -> Result<ResolvedOutboundPolicy, EngineError> {
    resolve_outbound_target(options, url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_provider_policy::{DeploymentEnvironment, ExecutionPlane};

    fn context(env: DeploymentEnvironment, plane: ExecutionPlane) -> PolicyContext {
        PolicyContext::new(env, plane)
    }

    fn emulated(hosts: &[&str]) -> OutboundPolicyOptions {
        let mut options = OutboundPolicyOptions::new(
            context(DeploymentEnvironment::Test, ExecutionPlane::Sandbox),
            "EMULATED_FAKE_RAILS",
            "EMULATOR",
        );
        options.emulator_hosts = hosts.iter().map(|value| (*value).to_owned()).collect();
        options.emulator_extra_ports = vec![8444, 4104];
        options.allow_insecure_http_emulator = true;
        options
    }

    #[test]
    fn metadata_destinations_are_always_refused() {
        assert!(is_metadata_destination("169.254.169.254"));
        assert!(is_metadata_destination("metadata.google.internal"));
        assert!(is_metadata_destination("fd00:ec2::254"));
        assert!(is_metadata_destination("[fd00:ec2::254]"));
        assert!(!is_metadata_destination("api.example.ly"));

        let options = emulated(&["169.254.169.254"]);
        let error = resolve_outbound_target(&options, "http://169.254.169.254/latest")
            .expect_err("metadata");
        assert_eq!(error.code, codes::DESTINATION_NOT_ALLOWED);
    }

    #[test]
    fn emulated_endpoints_require_the_configured_emulator_allowlist() {
        let options = emulated(&["fake-rails.internal"]);
        let allowed = resolve_outbound_target(&options, "http://fake-rails.internal:8444/rails")
            .expect("emulated target");
        assert!(allowed.allow_private_hosts);
        assert!(!allowed.require_https);
        assert!(allowed.allow_insecure_http);
        assert!(allowed.destination.verify_tls);

        let denied = resolve_outbound_target(
            &emulated(&["fake-rails.internal"]),
            "http://other.internal:8444/rails",
        )
        .expect_err("host not allowlisted");
        assert_eq!(denied.code, codes::DESTINATION_NOT_ALLOWED);
    }

    #[test]
    fn official_endpoints_require_https_public_hosts_and_the_gateway_allowlist() {
        let mut options = OutboundPolicyOptions::new(
            context(DeploymentEnvironment::Production, ExecutionPlane::Sandbox),
            "OFFICIAL_PROVIDER",
            "SANDBOX",
        );
        options.gateway_allowed_hosts = vec!["sandbox.provider.example".to_owned()];
        assert!(resolve_outbound_target(&options, "https://sandbox.provider.example/pay").is_ok());
        assert_eq!(
            resolve_outbound_target(&options, "http://sandbox.provider.example/pay")
                .expect_err("http")
                .code,
            codes::DESTINATION_NOT_ALLOWED
        );
        assert_eq!(
            resolve_outbound_target(&options, "https://10.0.0.5/pay")
                .expect_err("private")
                .code,
            codes::DESTINATION_NOT_ALLOWED
        );
        // A Fake Rails host is never allowed for an official sandbox integration even if it was
        // explicitly placed on the gateway allowlist.
        options.gateway_allowed_hosts = vec!["fake-rails.internal".to_owned()];
        assert_eq!(
            resolve_outbound_target(&options, "https://fake-rails.internal/pay")
                .expect_err("official sandbox can never target Fake Rails")
                .code,
            codes::DESTINATION_NOT_ALLOWED
        );
        // A public-looking host that is registered as an emulator host is still refused.
        let mut options = OutboundPolicyOptions::new(
            context(DeploymentEnvironment::Production, ExecutionPlane::Sandbox),
            "OFFICIAL_PROVIDER",
            "SANDBOX",
        );
        options.gateway_allowed_hosts = vec!["fake-rails.example.com".to_owned()];
        options.emulator_hosts = vec!["fake-rails.example.com".to_owned()];
        assert_eq!(
            resolve_outbound_target(&options, "https://fake-rails.example.com/pay")
                .expect_err("official sandbox can never target the emulator allowlist")
                .code,
            codes::DESTINATION_NOT_ALLOWED
        );
    }

    #[test]
    fn production_sandbox_emulated_plain_http_is_refused() {
        let mut options = OutboundPolicyOptions::new(
            context(DeploymentEnvironment::Production, ExecutionPlane::Sandbox),
            "EMULATED_FAKE_RAILS",
            "EMULATOR",
        );
        options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
        options.allow_insecure_http_emulator = true;
        assert_eq!(
            resolve_outbound_target(&options, "http://fake-rails.internal/rails")
                .expect_err("production emulator requires TLS")
                .code,
            codes::DESTINATION_NOT_ALLOWED
        );
    }
}
