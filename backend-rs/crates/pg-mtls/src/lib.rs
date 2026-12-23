//! Internal mTLS material and peer-identity extraction.
//!
//! Port of `core-back/index.ts:199-251`, `core-back/api/middleware/mtlsGuard.ts` and the daemon
//! CN/SAN allow-lists (chapter 2 §1).
//!
//! TLS 1.3 minimum, client certificate required and verified against the internal CA. A missing
//! certificate file produces the legacy startup message until S-OPS-03 changes it in both
//! implementations.
//!
//! The TypeScript stack has no CRL enforcement or certificate hot reload, so those are Rust-side
//! hardening (S-SEC): [`crl`] parses the `crl.pem` files `pgctl pki` already signs and [`reload`]
//! swaps CA/CRL/leaf material behind running rustls configs without a restart.

#![forbid(unsafe_code)]

pub mod crl;
pub mod reload;

pub use crl::{CrlPolicy, CrlSet};
pub use reload::{
    ClientTrust, FileFingerprint, LeafFingerprint, MaterialFingerprint, ReloadOutcome,
    ReloadableClientCertVerifier, ReloadableServerCertResolver, ReloadableServerCertVerifier,
    ReloadableServerConfig, ReloadableTlsMaterial, ServerTrust, TrustFingerprint,
};

use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustls::client::danger::ServerCertVerifier;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::danger::ClientCertVerifier;
use rustls::{ClientConfig, ServerConfig};
use thiserror::Error;
use x509_parser::prelude::{FromDer, X509Certificate};

/// ALPN protocols offered by every internal TLS endpoint.
///
/// HTTP/1.1 only, exactly like the TypeScript `tls.createServer` listeners. An empty
/// `ServerConfig::alpn_protocols` makes `ntex` advertise `["h2", "http/1.1"]`, so an edge client
/// (reqwest offers h2 by default) would silently negotiate HTTP/2 even though the ported contract
/// is HTTP/1.1; pinning the list keeps both sides on the protocol the TypeScript stack used.
pub const ALPN_PROTOCOLS: &[&[u8]] = &[b"http/1.1"];

fn alpn_protocols() -> Vec<Vec<u8>> {
    ALPN_PROTOCOLS
        .iter()
        .map(|protocol| protocol.to_vec())
        .collect()
}

#[derive(Debug, Error)]
pub enum MtlsError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("no certificates found in {path}")]
    NoCertificates { path: PathBuf },
    #[error("no private key found in {path}")]
    NoPrivateKey { path: PathBuf },
    #[error("invalid TLS configuration: {0}")]
    Rustls(String),
    #[error("invalid certificate revocation list in {path}: {reason}")]
    InvalidCrl { path: PathBuf, reason: String },
    #[error("no certificate revocation list found in {path}")]
    NoCrls { path: PathBuf },
    #[error("certificate revocation list in {path} expired at {next_update}")]
    CrlExpired { path: PathBuf, next_update: i64 },
    #[error("peer certificate {subject} (serial {serial}) is revoked")]
    Revoked { subject: String, serial: String },
    #[error("Run 'pgctl pki dev' to create the internal certificates")]
    MissingCertificates,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    /// Common Names from the subject, in certificate order.
    pub common_names: Vec<String>,
    /// DNS SAN entries.
    pub dns_names: Vec<String>,
    /// IP SAN entries as text.
    pub ip_addresses: Vec<String>,
    pub authorized_by_ca: bool,
}

impl PeerIdentity {
    /// First CN, like `Array.isArray(rawCn) ? rawCn[0] : rawCn`.
    #[must_use]
    pub fn primary_cn(&self) -> Option<&str> {
        self.common_names.first().map(String::as_str)
    }

    /// Core rules: authorize by CN only (first CN).
    #[must_use]
    pub fn allowed_by_cn<S: AsRef<str>>(&self, allowed: &[S]) -> bool {
        self.primary_cn()
            .is_some_and(|cn| allowed.iter().any(|entry| entry.as_ref() == cn))
    }

    /// Daemons: authorize by CN **or** DNS SAN.
    #[must_use]
    pub fn allowed_by_cn_or_san<S: AsRef<str>>(&self, allowed: &[S]) -> bool {
        let matches = |value: &str| allowed.iter().any(|entry| entry.as_ref() == value);
        self.common_names.iter().any(|cn| matches(cn))
            || self.dns_names.iter().any(|san| matches(san))
    }
}

/// Extract CN and SANs from a DER certificate.
pub fn peer_identity(cert_der: &[u8], authorized_by_ca: bool) -> Result<PeerIdentity, MtlsError> {
    let (_, certificate) = X509Certificate::from_der(cert_der)
        .map_err(|error| MtlsError::Rustls(format!("invalid peer certificate: {error}")))?;
    let common_names = certificate
        .subject()
        .iter_common_name()
        .filter_map(|attribute| attribute.as_str().ok().map(str::to_owned))
        .collect();
    let mut dns_names = Vec::new();
    let mut ip_addresses = Vec::new();
    if let Ok(Some(san)) = certificate.subject_alternative_name() {
        for name in &san.value.general_names {
            match name {
                x509_parser::extensions::GeneralName::DNSName(name) => {
                    dns_names.push((*name).to_owned());
                }
                x509_parser::extensions::GeneralName::IPAddress(bytes) => {
                    let address = match bytes.len() {
                        4 => Some(std::net::IpAddr::from([
                            bytes[0], bytes[1], bytes[2], bytes[3],
                        ])),
                        16 => {
                            let mut octets = [0_u8; 16];
                            octets.copy_from_slice(bytes);
                            Some(std::net::IpAddr::from(octets))
                        }
                        _ => None,
                    };
                    if let Some(address) = address {
                        ip_addresses.push(address.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    Ok(PeerIdentity {
        common_names,
        dns_names,
        ip_addresses,
        authorized_by_ca,
    })
}

/// Peer certificate bytes as exposed by ntex's `PeerCertDer` connection metadata.
pub fn identity_from_ntex(cert_der: &[u8]) -> Result<PeerIdentity, MtlsError> {
    // Verification is performed by the rustls client verifier; reaching a handler with a peer
    // certificate therefore means the CA accepted it.
    peer_identity(cert_der, true)
}

/// Server certificate material paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerTlsPaths {
    pub ca_cert: PathBuf,
    pub server_cert: PathBuf,
    pub server_key: PathBuf,
}

#[derive(Clone)]
pub struct ServerTls {
    pub config: Arc<ServerConfig>,
}

impl std::fmt::Debug for ServerTls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ServerTls(<rustls config>)")
    }
}

/// Install the ring CryptoProvider once per process (rustls has no default provider compiled in
/// when `aws-lc-rs` is disabled; see a historical build note).
pub fn install_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Build the internal server config: TLS 1.3, client certificate required and verified.
///
/// No CRL is configured; use [`server_config_with_crls`] when revocation must be enforced.
pub fn server_config(paths: &ServerTlsPaths) -> Result<ServerTls, MtlsError> {
    server_config_with_policy(paths, &[], CrlPolicy::default())
}

/// Build the internal server config with an optional CRL set.
///
/// When `crl_paths` is non-empty every file must be a readable PEM/DER CRL, or this function fails
/// (fail closed). The defaults of [`CrlPolicy`] apply: the end entity is checked and an unknown
/// revocation status is denied.
pub fn server_config_with_crls(
    paths: &ServerTlsPaths,
    crl_paths: &[PathBuf],
) -> Result<ServerTls, MtlsError> {
    server_config_with_policy(paths, crl_paths, CrlPolicy::default())
}

/// [`server_config_with_crls`] with an explicit [`CrlPolicy`].
pub fn server_config_with_policy(
    paths: &ServerTlsPaths,
    crl_paths: &[PathBuf],
    policy: CrlPolicy,
) -> Result<ServerTls, MtlsError> {
    install_crypto_provider();
    let trust = ClientTrust::from_paths(&paths.ca_cert, crl_paths, policy)?;
    let certs = load_certificates(&paths.server_cert)?;
    let key = load_private_key(&paths.server_key)?;
    let verifier: Arc<dyn ClientCertVerifier> = Arc::new(trust);
    let mut config = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
        .with_client_cert_verifier(verifier)
        .with_single_cert(certs, key)
        .map_err(|error| MtlsError::Rustls(error.to_string()))?;
    // Set an explicit list so `ntex` does not fall back to advertising HTTP/2 (see ALPN_PROTOCOLS).
    config.alpn_protocols = alpn_protocols();
    Ok(ServerTls {
        config: Arc::new(config),
    })
}

/// Client material for edge→core and daemon mTLS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientTlsPaths {
    pub ca_cert: PathBuf,
    pub client_cert: PathBuf,
    pub client_key: PathBuf,
}

#[derive(Clone)]
pub struct ClientTls {
    pub config: Arc<ClientConfig>,
}

impl std::fmt::Debug for ClientTls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClientTls(<rustls config>)")
    }
}

/// Build the internal client config: TLS 1.3, server verified against the internal CA.
pub fn client_config(paths: &ClientTlsPaths) -> Result<ClientTls, MtlsError> {
    client_config_with_policy(paths, &[], CrlPolicy::default())
}

/// Build the internal client config with an optional CRL set for the peer server certificate.
///
/// When `crl_paths` is non-empty every file must be a readable PEM/DER CRL, or this function fails
/// (fail closed).
pub fn client_config_with_crls(
    paths: &ClientTlsPaths,
    crl_paths: &[PathBuf],
) -> Result<ClientTls, MtlsError> {
    client_config_with_policy(paths, crl_paths, CrlPolicy::default())
}

/// [`client_config_with_crls`] with an explicit [`CrlPolicy`].
pub fn client_config_with_policy(
    paths: &ClientTlsPaths,
    crl_paths: &[PathBuf],
    policy: CrlPolicy,
) -> Result<ClientTls, MtlsError> {
    let trust = ServerTrust::from_paths(&paths.ca_cert, crl_paths, policy)?;
    let verifier: Arc<dyn ServerCertVerifier> = Arc::new(trust);
    client_config_with_verifier(paths, verifier)
}

/// Build the internal client config with a caller-supplied server verifier.
///
/// This is what lets an outgoing mTLS client use [`ReloadableServerCertVerifier`]: the config keeps
/// the same verifier `Arc`, so a CA/CRL reload is picked up on the next handshake without a
/// reconnect or a rebuilt `ClientConfig`.
pub fn client_config_with_verifier(
    paths: &ClientTlsPaths,
    verifier: Arc<dyn ServerCertVerifier>,
) -> Result<ClientTls, MtlsError> {
    install_crypto_provider();
    let certs = load_certificates(&paths.client_cert)?;
    let key = load_private_key(&paths.client_key)?;
    let mut config = ClientConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(certs, key)
        .map_err(|error| MtlsError::Rustls(error.to_string()))?;
    config.alpn_protocols = alpn_protocols();
    Ok(ClientTls {
        config: Arc::new(config),
    })
}

pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>, MtlsError> {
    std::fs::read(path).map_err(|source| MtlsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn load_certificates(path: &Path) -> Result<Vec<CertificateDer<'static>>, MtlsError> {
    let bytes = read_file(path)?;
    parse_certificates(path, &bytes)
}

pub(crate) fn parse_certificates(
    path: &Path,
    bytes: &[u8],
) -> Result<Vec<CertificateDer<'static>>, MtlsError> {
    let mut reader = BufReader::new(std::io::Cursor::new(bytes));
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut reader)
        .collect::<Result<_, _>>()
        .map_err(|source| MtlsError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    if certs.is_empty() {
        return Err(MtlsError::NoCertificates {
            path: path.to_path_buf(),
        });
    }
    Ok(certs)
}

fn load_private_key(path: &Path) -> Result<PrivateKeyDer<'static>, MtlsError> {
    let bytes = read_file(path)?;
    parse_private_key(path, &bytes)
}

pub(crate) fn parse_private_key(
    path: &Path,
    bytes: &[u8],
) -> Result<PrivateKeyDer<'static>, MtlsError> {
    let mut reader = BufReader::new(std::io::Cursor::new(bytes));
    rustls_pemfile::private_key(&mut reader)
        .map_err(|source| MtlsError::Io {
            path: path.to_path_buf(),
            source,
        })?
        .ok_or_else(|| MtlsError::NoPrivateKey {
            path: path.to_path_buf(),
        })
}

/// Whether `path` is the channel prefix itself or a path below it.
///
/// A plain `starts_with` would treat `/internal/administrator/...` as the admin channel; the
/// route table and the CN table must agree on whole path segments.
fn is_channel_path(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Core channel CN table (chapter 2 §1).
#[must_use]
pub fn allowed_channel_cns(path: &str) -> Option<&'static [&'static str]> {
    if is_channel_path(path, "/internal/sandbox") {
        Some(&["merchant-back", "admin-back"])
    } else if is_channel_path(path, "/internal/admin") {
        Some(&["admin-back"])
    } else if is_channel_path(path, "/internal/merchant") {
        Some(&["merchant-back"])
    } else if is_channel_path(path, "/internal/checkout") {
        Some(&["checkout-back"])
    } else if path == "/internal/auth/jwks.json" {
        // Session JWKS discovery is read-only public key material: every edge channel and the
        // sibling core may fetch it over mTLS, while an unauthenticated/unknown client cannot.
        Some(&[
            "admin-back",
            "merchant-back",
            "checkout-back",
            "core-back",
            "core-back.internal",
        ])
    } else if path == "/internal/auth/introspect" {
        // Only the (Sandbox) core introspects Live sessions over the internal service channel.
        Some(&["core-back", "core-back.internal"])
    } else if path.starts_with("/internal/") {
        // Fail closed: a future `/internal/*` route that nobody added to the table is denied
        // rather than silently reachable by any CA-signed client certificate.
        Some(&[])
    } else {
        None
    }
}

#[cfg(test)]
mod test_pki;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_table_matches_contract() {
        assert_eq!(
            allowed_channel_cns("/internal/sandbox/whatever"),
            Some(&["merchant-back", "admin-back"][..])
        );
        assert_eq!(
            allowed_channel_cns("/internal/admin/merchants"),
            Some(&["admin-back"][..])
        );
        assert_eq!(allowed_channel_cns("/health"), None);
    }

    #[test]
    fn channel_table_matches_whole_segments() {
        // A path that merely starts with a channel name is not that channel; unknown
        // `/internal/*` paths fail closed with an empty allow-list.
        assert_eq!(
            allowed_channel_cns("/internal/adminx"),
            Some(&[] as &[&str])
        );
        assert_eq!(
            allowed_channel_cns("/internal/administrator/users"),
            Some(&[] as &[&str])
        );
        assert_eq!(
            allowed_channel_cns("/internal/merchant-backup"),
            Some(&[] as &[&str])
        );
        assert_eq!(
            allowed_channel_cns("/internal/sandboxed"),
            Some(&[] as &[&str])
        );
        assert_eq!(
            allowed_channel_cns("/internal/checkoutextra"),
            Some(&[] as &[&str])
        );
        // Outside `/internal/` there is no service channel at all.
        assert_eq!(allowed_channel_cns("/internalx"), None);
        assert_eq!(allowed_channel_cns("/api/public/links"), None);
        // The prefix itself and a trailing slash are still the channel.
        assert_eq!(
            allowed_channel_cns("/internal/admin"),
            Some(&["admin-back"][..])
        );
        assert_eq!(
            allowed_channel_cns("/internal/admin/"),
            Some(&["admin-back"][..])
        );
    }

    #[test]
    fn internal_tls_offers_http11_only() {
        // `ntex` advertises h2 as soon as the rustls config has no ALPN list; pinning the list is
        // what keeps the Rust servers on the same protocol as the TypeScript HTTP/1.1 stack.
        assert_eq!(alpn_protocols(), vec![b"http/1.1".to_vec()]);
    }

    #[test]
    fn cn_and_san_rules() {
        let identity = PeerIdentity {
            common_names: vec!["backup-daemon".to_owned()],
            dns_names: vec!["object-storage-client".to_owned()],
            ip_addresses: vec![],
            authorized_by_ca: true,
        };
        assert!(identity.allowed_by_cn(&["backup-daemon"]));
        assert!(!identity.allowed_by_cn(&["object-storage-client"]));
        assert!(identity.allowed_by_cn_or_san(&["object-storage-client"]));
    }
}
