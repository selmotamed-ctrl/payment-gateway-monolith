//! Hot-reloadable TLS material (S-SEC-06 / E-SEC-06, D4-T01).
//!
//! The TypeScript stack builds one `tls.createServer` at boot and needs a process restart to pick
//! up a renewed leaf; the Rust port can do better because rustls keeps the client verifier and the
//! server certificate resolver behind `Arc`s that a running config shares.
//!
//! Two levels are provided:
//!
//! * [`ReloadableClientCertVerifier`] / [`ReloadableServerCertVerifier`] wrap the webpki verifier
//!   plus a [`CrlSet`] behind a lock. Reloading them swaps the CA roots and CRLs, and every
//!   `ServerConfig`/`ClientConfig` that already holds the wrapper starts using them on the next
//!   handshake. This is what a SIGHUP handler should call for CA/CRL rotation.
//! * [`ReloadableTlsMaterial`] ties the server verifier, the leaf resolver and the `ServerConfig`
//!   together. [`ReloadableTlsMaterial::reload`] replaces both halves and the config in one step,
//!   while unchanged file fingerprints (size + mtime in nanoseconds + SHA-256) skip the rebuild
//!   entirely.
//!
//! Leaf rotation alone does not need a new listener either: [`ReloadableServerCertResolver`]
//! implements `rustls::server::ResolvesServerCert` and resolves the current certificate chain and
//! key at handshake time, so `ntex`'s `bind_rustls` acceptor (which holds an `Arc<ServerConfig>`)
//! serves the new leaf without a restart or a rebind.
//!
//! Fail-closed rules:
//!
//! * A configured CRL that cannot be read or parsed fails the build ([`ReloadableTlsMaterial::new`],
//!   `server_config_with_crls`, `client_config_with_crls`).
//! * A failed reload keeps the previous material: transports keep enforcing the previous CA/CRL and
//!   keep serving the previous leaf instead of dropping to an unchecked state.
//! * A revocation that happens between reloads is reported by
//!   `ReloadableClientCertVerifier::has_changed` / `ReloadableTlsMaterial::has_changed`, which a
//!   SIGHUP handler or a timer can poll without rebuilding anything.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::UNIX_EPOCH;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{ClientHello, ResolvesServerCert, WebPkiClientVerifier};
use rustls::sign::CertifiedKey;
use rustls::{
    DigitallySignedStruct, DistinguishedName, RootCertStore, ServerConfig, SignatureScheme,
};
use sha2::{Digest, Sha256};

use crate::crl::{CrlPolicy, CrlSet};
use crate::{MtlsError, ServerTls, ServerTlsPaths};

/// Result of a reload attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadOutcome {
    /// Every watched file still has the same fingerprint; nothing was rebuilt.
    Unchanged {
        /// Current material generation (starts at 1).
        generation: u64,
    },
    /// New material was loaded and is now served to new handshakes.
    Reloaded {
        /// New material generation.
        generation: u64,
    },
}

impl ReloadOutcome {
    /// The generation carried by either outcome.
    #[must_use]
    pub fn generation(self) -> u64 {
        match self {
            Self::Unchanged { generation } | Self::Reloaded { generation } => generation,
        }
    }

    /// Whether material was rebuilt.
    #[must_use]
    pub fn is_reloaded(self) -> bool {
        matches!(self, Self::Reloaded { .. })
    }
}

/// Fingerprint of one TLS file: size, modification time (nanoseconds since the epoch) and SHA-256.
#[derive(Clone, PartialEq, Eq)]
pub struct FileFingerprint {
    len: u64,
    modified_nanos: Option<u128>,
    sha256: Vec<u8>,
}

impl FileFingerprint {
    /// File size in bytes at the time it was fingerprinted.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Whether the file was empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Modification time in nanoseconds since the Unix epoch, when the platform reports one.
    #[must_use]
    pub fn modified_nanos(&self) -> Option<u128> {
        self.modified_nanos
    }

    /// SHA-256 of the file bytes.
    #[must_use]
    pub fn sha256(&self) -> &[u8] {
        &self.sha256
    }

    /// Lowercase hexadecimal SHA-256, handy for logs.
    #[must_use]
    pub fn sha256_hex(&self) -> String {
        let mut out = String::with_capacity(self.sha256.len() * 2);
        for byte in &self.sha256 {
            out.push_str(&format!("{byte:02x}"));
        }
        out
    }
}

impl fmt::Debug for FileFingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileFingerprint")
            .field("len", &self.len)
            .field("modified_nanos", &self.modified_nanos)
            .field("sha256", &self.sha256_hex())
            .finish()
    }
}

/// Fingerprint of the trust inputs: the CA bundle and every configured CRL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustFingerprint {
    /// CA bundle (`MTLS_CA_CERT_PATH`).
    pub ca_cert: FileFingerprint,
    /// CRLs in configuration order.
    pub crls: Vec<FileFingerprint>,
}

/// Fingerprint of the server/client leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafFingerprint {
    /// Certificate chain file.
    pub cert: FileFingerprint,
    /// Private key file.
    pub key: FileFingerprint,
}

/// Full fingerprint of a [`ReloadableTlsMaterial`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialFingerprint {
    /// CA/CRL inputs.
    pub trust: TrustFingerprint,
    /// Leaf inputs.
    pub leaf: LeafFingerprint,
}

fn read_lock<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write_lock<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

fn modified_nanos(metadata: &std::fs::Metadata) -> Option<u128> {
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
}

/// Fingerprint one file.
///
/// The SHA-256 is authoritative: size and mtime are recorded in the fingerprint for operators but
/// are never trusted to skip a read, so a same-size replacement inside one filesystem timestamp
/// tick (or a restored file with a preserved mtime) is still detected. TLS material is a few
/// kilobytes and reloads are SIGHUP/timer driven, so hashing is the cheap and safe choice.
///
/// Returns `(fingerprint, changed)`.
fn fingerprint_file(
    path: &Path,
    previous: Option<&FileFingerprint>,
) -> Result<(FileFingerprint, bool), MtlsError> {
    let metadata = std::fs::metadata(path).map_err(|source| MtlsError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let bytes = crate::read_file(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = hasher.finalize().to_vec();
    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let changed = previous.is_none_or(|previous| previous.sha256 != sha256 || previous.len != len);
    Ok((
        FileFingerprint {
            len,
            modified_nanos: modified_nanos(&metadata),
            sha256,
        },
        changed,
    ))
}

fn refresh_trust(
    previous: Option<&TrustFingerprint>,
    ca_cert: &Path,
    crl_paths: &[PathBuf],
) -> Result<(TrustFingerprint, bool), MtlsError> {
    let (ca_cert, mut changed) = fingerprint_file(ca_cert, previous.map(|entry| &entry.ca_cert))?;
    let previous_crls = previous.map(|entry| entry.crls.as_slice()).unwrap_or(&[]);
    let comparable = previous_crls.len() == crl_paths.len();
    if !comparable {
        changed = true;
    }
    let mut crls = Vec::with_capacity(crl_paths.len());
    for (index, path) in crl_paths.iter().enumerate() {
        let previous = if comparable {
            previous_crls.get(index)
        } else {
            None
        };
        let (fingerprint, file_changed) = fingerprint_file(path, previous)?;
        changed |= file_changed;
        crls.push(fingerprint);
    }
    Ok((TrustFingerprint { ca_cert, crls }, changed))
}

fn refresh_leaf(
    previous: Option<&LeafFingerprint>,
    cert: &Path,
    key: &Path,
) -> Result<(LeafFingerprint, bool), MtlsError> {
    let (cert, cert_changed) = fingerprint_file(cert, previous.map(|entry| &entry.cert))?;
    let (key, key_changed) = fingerprint_file(key, previous.map(|entry| &entry.key))?;
    Ok((
        LeafFingerprint { cert, key },
        cert_changed || key_changed,
    ))
}

/// Install the process-default provider once and return it.
///
/// Matches [`crate::install_crypto_provider`]: the workspace uses `ring` (DEV-001). A provider that
/// another component already installed wins.
fn crypto_provider() -> &'static CryptoProvider {
    crate::install_crypto_provider();
    static RING: LazyLock<CryptoProvider> = LazyLock::new(rustls::crypto::ring::default_provider);
    CryptoProvider::get_default()
        .map(|provider| provider.as_ref())
        .unwrap_or(&RING)
}

fn build_roots(path: &Path, bytes: &[u8]) -> Result<RootCertStore, MtlsError> {
    let certificates = crate::parse_certificates(path, bytes)?;
    let mut roots = RootCertStore::empty();
    for certificate in certificates {
        roots
            .add(certificate)
            .map_err(|error| MtlsError::Rustls(error.to_string()))?;
    }
    if roots.is_empty() {
        return Err(MtlsError::NoCertificates {
            path: path.to_path_buf(),
        });
    }
    Ok(roots)
}

/// CA roots plus the CRL set used by a client-certificate verifier (server role).
pub struct ClientTrust {
    inner: Arc<dyn ClientCertVerifier>,
    crls: CrlSet,
}

impl fmt::Debug for ClientTrust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientTrust")
            .field("crl_files", &self.crls.len())
            .field("revoked_serials", &self.crls.entries())
            .finish_non_exhaustive()
    }
}

impl ClientTrust {
    /// Load the CA bundle and optional CRLs.
    ///
    /// A configured CRL that cannot be read or parsed is an error (fail closed).
    pub fn from_paths(
        ca_cert: &Path,
        crl_paths: &[PathBuf],
        policy: CrlPolicy,
    ) -> Result<Self, MtlsError> {
        crate::install_crypto_provider();
        let ca_bytes = crate::read_file(ca_cert)?;
        let mut sources = Vec::with_capacity(crl_paths.len());
        for path in crl_paths {
            sources.push((path.clone(), crate::read_file(path)?));
        }
        Self::from_material(ca_cert, &ca_bytes, sources, policy)
    }

    fn from_material(
        ca_cert: &Path,
        ca_bytes: &[u8],
        crl_sources: Vec<(PathBuf, Vec<u8>)>,
        policy: CrlPolicy,
    ) -> Result<Self, MtlsError> {
        let roots = build_roots(ca_cert, ca_bytes)?;
        let crls = CrlSet::from_sources(crl_sources, &policy)?;
        let mut builder = WebPkiClientVerifier::builder(Arc::new(roots));
        if !crls.is_empty() {
            builder = builder.with_crls(crls.der().iter().cloned());
            if !policy.check_chain {
                builder = builder.only_check_end_entity_revocation();
            }
            if policy.allow_unknown_status {
                builder = builder.allow_unknown_revocation_status();
            }
            if policy.enforce_expiry {
                builder = builder.enforce_revocation_expiration();
            }
        }
        let inner = builder.build().map_err(|error| {
            MtlsError::Rustls(format!("client certificate verifier: {error}"))
        })?;
        Ok(Self { inner, crls })
    }

    /// The parsed CRLs backing this trust snapshot.
    #[must_use]
    pub fn crls(&self) -> &CrlSet {
        &self.crls
    }
}

fn crl_error_to_rustls(error: MtlsError) -> rustls::Error {
    match error {
        MtlsError::Revoked { .. } => {
            rustls::Error::InvalidCertificate(rustls::CertificateError::Revoked)
        }
        _ => rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding),
    }
}

impl ClientCertVerifier for ClientTrust {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        self.inner.root_hint_subjects()
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.inner
            .verify_client_cert(end_entity, intermediates, now)?;
        self.crls
            .check_chain(end_entity.as_ref(), intermediates)
            .map_err(crl_error_to_rustls)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

struct ClientVerifierState {
    trust: Arc<ClientTrust>,
    fingerprint: TrustFingerprint,
    generation: u64,
}

/// A [`ClientCertVerifier`] whose CA roots and CRLs can be swapped while it is in use.
///
/// `root_hint_subjects` returns an empty list because a reference cannot be borrowed through the
/// reload lock; an empty hint list is legal (rustls documents that the client then chooses its own
/// certificate), and none of the internal clients depend on hints. Every other method reads the
/// current trust snapshot, so configs that were already built pick up a reload on the next
/// handshake.
pub struct ReloadableClientCertVerifier {
    ca_cert: PathBuf,
    crl_paths: Vec<PathBuf>,
    policy: CrlPolicy,
    state: RwLock<ClientVerifierState>,
}

impl fmt::Debug for ReloadableClientCertVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReloadableClientCertVerifier")
            .field("ca_cert", &self.ca_cert)
            .field("crl_paths", &self.crl_paths)
            .field("generation", &self.generation())
            .finish()
    }
}

impl ReloadableClientCertVerifier {
    /// Build the verifier from disk; a configured but broken CRL fails here.
    pub fn new(
        ca_cert: impl Into<PathBuf>,
        crl_paths: Vec<PathBuf>,
        policy: CrlPolicy,
    ) -> Result<Self, MtlsError> {
        let ca_cert = ca_cert.into();
        let (fingerprint, _) = refresh_trust(None, &ca_cert, &crl_paths)?;
        let trust = ClientTrust::from_paths(&ca_cert, &crl_paths, policy)?;
        Ok(Self {
            ca_cert,
            crl_paths,
            policy,
            state: RwLock::new(ClientVerifierState {
                trust: Arc::new(trust),
                fingerprint,
                generation: 1,
            }),
        })
    }

    /// Current generation (starts at 1, increments on every applied reload).
    #[must_use]
    pub fn generation(&self) -> u64 {
        read_lock(&self.state).generation
    }

    /// The current trust snapshot; the caller can hand it to a whole new verifier if needed.
    #[must_use]
    pub fn trust(&self) -> Arc<ClientTrust> {
        read_lock(&self.state).trust.clone()
    }

    /// Re-read the configured CA and CRLs. Unchanged fingerprints skip the rebuild.
    pub fn reload_from_disk(&self) -> Result<ReloadOutcome, MtlsError> {
        let previous = read_lock(&self.state).fingerprint.clone();
        let (fingerprint, changed) =
            refresh_trust(Some(&previous), &self.ca_cert, &self.crl_paths)?;
        if !changed {
            return Ok(ReloadOutcome::Unchanged {
                generation: self.generation(),
            });
        }
        // Build first: a malformed CRL or CA leaves the running trust untouched.
        let trust = Arc::new(ClientTrust::from_paths(
            &self.ca_cert,
            &self.crl_paths,
            self.policy,
        )?);
        let mut state = write_lock(&self.state);
        state.trust = trust;
        state.fingerprint = fingerprint;
        state.generation = state.generation.saturating_add(1);
        let generation = state.generation;
        drop(state);
        Ok(ReloadOutcome::Reloaded { generation })
    }

    /// Whether a reload would rebuild anything, without rebuilding it.
    pub fn has_changed(&self) -> Result<bool, MtlsError> {
        let previous = read_lock(&self.state).fingerprint.clone();
        let (_, changed) = refresh_trust(Some(&previous), &self.ca_cert, &self.crl_paths)?;
        Ok(changed)
    }

    pub(crate) fn replace(&self, trust: Arc<ClientTrust>, fingerprint: TrustFingerprint) -> u64 {
        let mut state = write_lock(&self.state);
        state.trust = trust;
        state.fingerprint = fingerprint;
        state.generation = state.generation.saturating_add(1);
        state.generation
    }
}

impl ClientCertVerifier for ReloadableClientCertVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        // See the type docs: hints cannot be borrowed through the reload lock, and an empty list is
        // legal. Verification itself always uses the current trust snapshot.
        &[]
    }

    fn offer_client_auth(&self) -> bool {
        self.trust().offer_client_auth()
    }

    fn client_auth_mandatory(&self) -> bool {
        self.trust().client_auth_mandatory()
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.trust()
            .verify_client_cert(end_entity, intermediates, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.trust().verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.trust().verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.trust().supported_verify_schemes()
    }
}

/// CA roots plus the CRL set used by a server-certificate verifier (client/egress role).
pub struct ServerTrust {
    inner: Arc<dyn ServerCertVerifier>,
    crls: CrlSet,
}

impl fmt::Debug for ServerTrust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerTrust")
            .field("crl_files", &self.crls.len())
            .field("revoked_serials", &self.crls.entries())
            .finish_non_exhaustive()
    }
}

impl ServerTrust {
    /// Load the CA bundle and optional CRLs for verifying a peer server (edge, egress, daemon).
    pub fn from_paths(
        ca_cert: &Path,
        crl_paths: &[PathBuf],
        policy: CrlPolicy,
    ) -> Result<Self, MtlsError> {
        crate::install_crypto_provider();
        let roots = build_roots(ca_cert, &crate::read_file(ca_cert)?)?;
        let mut sources = Vec::with_capacity(crl_paths.len());
        for path in crl_paths {
            sources.push((path.clone(), crate::read_file(path)?));
        }
        let crls = CrlSet::from_sources(sources, &policy)?;
        let mut builder = WebPkiServerVerifier::builder(Arc::new(roots));
        if !crls.is_empty() {
            builder = builder.with_crls(crls.der().iter().cloned());
            if !policy.check_chain {
                builder = builder.only_check_end_entity_revocation();
            }
            if policy.allow_unknown_status {
                builder = builder.allow_unknown_revocation_status();
            }
            if policy.enforce_expiry {
                builder = builder.enforce_revocation_expiration();
            }
        }
        let inner: Arc<dyn ServerCertVerifier> = builder
            .build()
            .map_err(|error| MtlsError::Rustls(format!("server certificate verifier: {error}")))?;
        Ok(Self { inner, crls })
    }

    /// The parsed CRLs backing this trust snapshot.
    #[must_use]
    pub fn crls(&self) -> &CrlSet {
        &self.crls
    }
}

impl ServerCertVerifier for ServerTrust {
    fn root_hint_subjects(&self) -> Option<&[DistinguishedName]> {
        self.inner.root_hint_subjects()
    }

    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        )?;
        self.crls
            .check_chain(end_entity.as_ref(), intermediates)
            .map_err(crl_error_to_rustls)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

struct ServerVerifierState {
    trust: Arc<ServerTrust>,
    fingerprint: TrustFingerprint,
    generation: u64,
}

/// A [`ServerCertVerifier`] whose CA roots and CRLs can be swapped while it is in use.
///
/// Same contract as [`ReloadableClientCertVerifier`], for outgoing TLS (edge → core, core → daemon,
/// egress webhooks).
pub struct ReloadableServerCertVerifier {
    ca_cert: PathBuf,
    crl_paths: Vec<PathBuf>,
    policy: CrlPolicy,
    state: RwLock<ServerVerifierState>,
}

impl fmt::Debug for ReloadableServerCertVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReloadableServerCertVerifier")
            .field("ca_cert", &self.ca_cert)
            .field("crl_paths", &self.crl_paths)
            .field("generation", &self.generation())
            .finish()
    }
}

impl ReloadableServerCertVerifier {
    /// Build the verifier from disk; a configured but broken CRL fails here.
    pub fn new(
        ca_cert: impl Into<PathBuf>,
        crl_paths: Vec<PathBuf>,
        policy: CrlPolicy,
    ) -> Result<Self, MtlsError> {
        let ca_cert = ca_cert.into();
        let (fingerprint, _) = refresh_trust(None, &ca_cert, &crl_paths)?;
        let trust = ServerTrust::from_paths(&ca_cert, &crl_paths, policy)?;
        Ok(Self {
            ca_cert,
            crl_paths,
            policy,
            state: RwLock::new(ServerVerifierState {
                trust: Arc::new(trust),
                fingerprint,
                generation: 1,
            }),
        })
    }

    /// Current generation (starts at 1).
    #[must_use]
    pub fn generation(&self) -> u64 {
        read_lock(&self.state).generation
    }

    /// The current trust snapshot.
    #[must_use]
    pub fn trust(&self) -> Arc<ServerTrust> {
        read_lock(&self.state).trust.clone()
    }

    /// Re-read the configured CA and CRLs. Unchanged fingerprints skip the rebuild.
    pub fn reload_from_disk(&self) -> Result<ReloadOutcome, MtlsError> {
        let previous = read_lock(&self.state).fingerprint.clone();
        let (fingerprint, changed) =
            refresh_trust(Some(&previous), &self.ca_cert, &self.crl_paths)?;
        if !changed {
            return Ok(ReloadOutcome::Unchanged {
                generation: self.generation(),
            });
        }
        let trust = Arc::new(ServerTrust::from_paths(
            &self.ca_cert,
            &self.crl_paths,
            self.policy,
        )?);
        let mut state = write_lock(&self.state);
        state.trust = trust;
        state.fingerprint = fingerprint;
        state.generation = state.generation.saturating_add(1);
        let generation = state.generation;
        drop(state);
        Ok(ReloadOutcome::Reloaded { generation })
    }

    /// Whether a reload would rebuild anything.
    pub fn has_changed(&self) -> Result<bool, MtlsError> {
        let previous = read_lock(&self.state).fingerprint.clone();
        let (_, changed) = refresh_trust(Some(&previous), &self.ca_cert, &self.crl_paths)?;
        Ok(changed)
    }
}

impl ServerCertVerifier for ReloadableServerCertVerifier {
    fn root_hint_subjects(&self) -> Option<&[DistinguishedName]> {
        // As with the client verifier: hints cannot be borrowed through the lock; `None` sends no
        // hints and does not change verification.
        None
    }

    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.trust().verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        )
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.trust().verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.trust().verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.trust().supported_verify_schemes()
    }
}

/// Load a leaf certificate chain and key into a [`CertifiedKey`] for rustls.
fn load_certified_key(cert_path: &Path, key_path: &Path) -> Result<Arc<CertifiedKey>, MtlsError> {
    let cert_bytes = crate::read_file(cert_path)?;
    let key_bytes = crate::read_file(key_path)?;
    certified_key_from_bytes(cert_path, &cert_bytes, key_path, &key_bytes)
}

fn certified_key_from_bytes(
    cert_path: &Path,
    cert_bytes: &[u8],
    key_path: &Path,
    key_bytes: &[u8],
) -> Result<Arc<CertifiedKey>, MtlsError> {
    let certificates = crate::parse_certificates(cert_path, cert_bytes)?;
    let key: PrivateKeyDer<'static> = crate::parse_private_key(key_path, key_bytes)?;
    let key = CertifiedKey::from_der(certificates, key, crypto_provider())
        .map_err(|error| MtlsError::Rustls(format!("leaf certificate/key: {error}")))?;
    Ok(Arc::new(key))
}

struct ResolverState {
    key: Arc<CertifiedKey>,
    fingerprint: LeafFingerprint,
    generation: u64,
}

/// A [`ResolvesServerCert`] that serves the current leaf, reloadable from disk.
///
/// rustls calls `resolve` once per handshake, so a rotation only needs
/// [`ReloadableServerCertResolver::reload_from_disk`]; existing connections keep their negotiated
/// keys and no listener restart or rebind is required.
pub struct ReloadableServerCertResolver {
    cert_path: PathBuf,
    key_path: PathBuf,
    state: RwLock<ResolverState>,
}

impl fmt::Debug for ReloadableServerCertResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReloadableServerCertResolver")
            .field("cert_path", &self.cert_path)
            .field("key_path", &self.key_path)
            .field("generation", &self.generation())
            .finish()
    }
}

impl ReloadableServerCertResolver {
    /// Load the initial leaf; a malformed chain or key fails here.
    pub fn new(
        cert_path: impl Into<PathBuf>,
        key_path: impl Into<PathBuf>,
    ) -> Result<Self, MtlsError> {
        let cert_path = cert_path.into();
        let key_path = key_path.into();
        let (fingerprint, _) = refresh_leaf(None, &cert_path, &key_path)?;
        let key = load_certified_key(&cert_path, &key_path)?;
        Ok(Self {
            cert_path,
            key_path,
            state: RwLock::new(ResolverState {
                key,
                fingerprint,
                generation: 1,
            }),
        })
    }

    /// Current leaf (certificate chain plus signing key).
    #[must_use]
    pub fn current(&self) -> Arc<CertifiedKey> {
        read_lock(&self.state).key.clone()
    }

    /// Current generation (starts at 1).
    #[must_use]
    pub fn generation(&self) -> u64 {
        read_lock(&self.state).generation
    }

    /// Re-read the leaf files; unchanged fingerprints skip the rebuild.
    pub fn reload_from_disk(&self) -> Result<ReloadOutcome, MtlsError> {
        let previous = read_lock(&self.state).fingerprint.clone();
        let (fingerprint, changed) =
            refresh_leaf(Some(&previous), &self.cert_path, &self.key_path)?;
        if !changed {
            return Ok(ReloadOutcome::Unchanged {
                generation: self.generation(),
            });
        }
        let key = load_certified_key(&self.cert_path, &self.key_path)?;
        Ok(ReloadOutcome::Reloaded {
            generation: self.replace(key, fingerprint),
        })
    }

    /// Whether a reload would rebuild anything.
    pub fn has_changed(&self) -> Result<bool, MtlsError> {
        let previous = read_lock(&self.state).fingerprint.clone();
        let (_, changed) = refresh_leaf(Some(&previous), &self.cert_path, &self.key_path)?;
        Ok(changed)
    }

    pub(crate) fn replace(&self, key: Arc<CertifiedKey>, fingerprint: LeafFingerprint) -> u64 {
        let mut state = write_lock(&self.state);
        state.key = key;
        state.fingerprint = fingerprint;
        state.generation = state.generation.saturating_add(1);
        state.generation
    }
}

impl ResolvesServerCert for ReloadableServerCertResolver {
    fn resolve(&self, _client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(self.current())
    }
}

#[derive(Clone)]
struct MaterialPaths {
    server: ServerTlsPaths,
    crls: Vec<PathBuf>,
}

struct MaterialState {
    paths: MaterialPaths,
    config: Arc<ServerConfig>,
    fingerprint: MaterialFingerprint,
    generation: u64,
}

fn build_server_config(
    verifier: Arc<dyn ClientCertVerifier>,
    resolver: Arc<dyn ResolvesServerCert>,
) -> ServerConfig {
    let mut config = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
        .with_client_cert_verifier(verifier)
        .with_cert_resolver(resolver);
    config.alpn_protocols = crate::alpn_protocols();
    config
}

/// A complete server-side TLS material set that can be reloaded without a restart.
///
/// Holds the client-certificate verifier, the leaf resolver and the `ServerConfig` built from them.
/// Reloading builds the new CA/CRL trust and leaf first, then swaps them and publishes a new config
/// generation; a failure at any point leaves the previous material serving traffic.
///
/// `ntex`'s `bind_rustls` keeps an `Arc<ServerConfig>` that shares the verifier and resolver
/// `Arc`s, so even the already-bound acceptor starts using reloaded material on the next handshake.
pub struct ReloadableTlsMaterial {
    verifier: Arc<ReloadableClientCertVerifier>,
    resolver: Arc<ReloadableServerCertResolver>,
    policy: CrlPolicy,
    state: RwLock<MaterialState>,
}

impl fmt::Debug for ReloadableTlsMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReloadableTlsMaterial")
            .field("verifier", &self.verifier)
            .field("resolver", &self.resolver)
            .field("generation", &self.generation())
            .finish()
    }
}

impl ReloadableTlsMaterial {
    /// Build the initial material from disk.
    ///
    /// A configured CRL that cannot be read or parsed (or is expired under the policy) fails here.
    pub fn new(
        paths: ServerTlsPaths,
        crl_paths: Vec<PathBuf>,
        policy: CrlPolicy,
    ) -> Result<Self, MtlsError> {
        crate::install_crypto_provider();
        let verifier = Arc::new(ReloadableClientCertVerifier::new(
            paths.ca_cert.clone(),
            crl_paths.clone(),
            policy,
        )?);
        let resolver = Arc::new(ReloadableServerCertResolver::new(
            paths.server_cert.clone(),
            paths.server_key.clone(),
        )?);
        let (trust, _) = refresh_trust(None, &paths.ca_cert, &crl_paths)?;
        let (leaf, _) = refresh_leaf(None, &paths.server_cert, &paths.server_key)?;
        let verifier_trait: Arc<dyn ClientCertVerifier> = verifier.clone();
        let resolver_trait: Arc<dyn ResolvesServerCert> = resolver.clone();
        let config = Arc::new(build_server_config(verifier_trait, resolver_trait));
        Ok(Self {
            verifier,
            resolver,
            policy,
            state: RwLock::new(MaterialState {
                paths: MaterialPaths {
                    server: paths,
                    crls: crl_paths,
                },
                config,
                fingerprint: MaterialFingerprint { trust, leaf },
                generation: 1,
            }),
        })
    }

    /// Current material generation (starts at 1, increments on every applied reload).
    #[must_use]
    pub fn generation(&self) -> u64 {
        read_lock(&self.state).generation
    }

    /// The current `ServerConfig` (what a not-yet-bound listener should use).
    #[must_use]
    pub fn current(&self) -> Arc<ServerConfig> {
        read_lock(&self.state).config.clone()
    }

    /// The current leaf, for diagnostics and tests.
    #[must_use]
    pub fn current_leaf(&self) -> Arc<CertifiedKey> {
        self.resolver.current()
    }

    /// Snapshot of the file fingerprints the current material was built from.
    #[must_use]
    pub fn fingerprint(&self) -> MaterialFingerprint {
        read_lock(&self.state).fingerprint.clone()
    }

    /// A [`ServerTls`] view for the initial bind.
    #[must_use]
    pub fn server_tls(&self) -> ServerTls {
        ServerTls {
            config: self.current(),
        }
    }

    /// Reload from the configured paths. Unchanged fingerprints skip the rebuild.
    pub fn reload_from_disk(&self) -> Result<ReloadOutcome, MtlsError> {
        let paths = read_lock(&self.state).paths.clone();
        self.reload_material(&paths)
    }

    /// Reload from explicit paths (SIGHUP after a deploy moved the certificate directory).
    ///
    /// On success the new paths become the configured ones for later reloads; on failure the old
    /// paths and material stay in place.
    pub fn reload(
        &self,
        paths: &ServerTlsPaths,
        crl_paths: &[PathBuf],
    ) -> Result<ReloadOutcome, MtlsError> {
        let target = MaterialPaths {
            server: paths.clone(),
            crls: crl_paths.to_vec(),
        };
        self.reload_material(&target)
    }

    /// Whether a reload from the configured paths would rebuild anything.
    pub fn has_changed(&self) -> Result<bool, MtlsError> {
        let state = read_lock(&self.state);
        let previous = state.fingerprint.clone();
        let paths = state.paths.clone();
        drop(state);
        let (_, trust_changed) =
            refresh_trust(Some(&previous.trust), &paths.server.ca_cert, &paths.crls)?;
        let (_, leaf_changed) =
            refresh_leaf(Some(&previous.leaf), &paths.server.server_cert, &paths.server.server_key)?;
        Ok(trust_changed || leaf_changed)
    }

    fn reload_material(&self, target: &MaterialPaths) -> Result<ReloadOutcome, MtlsError> {
        let (previous, previous_paths) = {
            let state = read_lock(&self.state);
            (state.fingerprint.clone(), state.paths.clone())
        };
        let same_paths = previous_paths.server == target.server && previous_paths.crls == target.crls;
        let (trust_fingerprint, trust_changed) = if same_paths {
            refresh_trust(
                Some(&previous.trust),
                &target.server.ca_cert,
                &target.crls,
            )?
        } else {
            refresh_trust(None, &target.server.ca_cert, &target.crls)?
        };
        let (leaf_fingerprint, leaf_changed) = if same_paths {
            refresh_leaf(
                Some(&previous.leaf),
                &target.server.server_cert,
                &target.server.server_key,
            )?
        } else {
            refresh_leaf(None, &target.server.server_cert, &target.server.server_key)?
        };
        if !trust_changed && !leaf_changed {
            return Ok(ReloadOutcome::Unchanged {
                generation: self.generation(),
            });
        }

        // Everything fallible happens before the first swap: a malformed CRL or key keeps the old
        // material serving.
        let trust = if trust_changed {
            Some(Arc::new(ClientTrust::from_paths(
                &target.server.ca_cert,
                &target.crls,
                self.policy,
            )?))
        } else {
            None
        };
        let leaf = if leaf_changed {
            Some(load_certified_key(
                &target.server.server_cert,
                &target.server.server_key,
            )?)
        } else {
            None
        };

        if let Some(trust) = trust {
            self.verifier
                .replace(trust, trust_fingerprint.clone());
        }
        if let Some(leaf) = leaf {
            self.resolver.replace(leaf, leaf_fingerprint.clone());
        }
        let verifier_trait: Arc<dyn ClientCertVerifier> = self.verifier.clone();
        let resolver_trait: Arc<dyn ResolvesServerCert> = self.resolver.clone();
        let config = Arc::new(build_server_config(verifier_trait, resolver_trait));
        let mut state = write_lock(&self.state);
        state.paths = target.clone();
        state.config = config;
        state.fingerprint = MaterialFingerprint {
            trust: trust_fingerprint,
            leaf: leaf_fingerprint,
        };
        state.generation = state.generation.saturating_add(1);
        let generation = state.generation;
        drop(state);
        Ok(ReloadOutcome::Reloaded { generation })
    }
}

/// Alias used in the security plan for the reloadable server configuration.
pub type ReloadableServerConfig = ReloadableTlsMaterial;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_pki::TestPki;

    fn now() -> UnixTime {
        UnixTime::now()
    }

    #[test]
    fn valid_client_chain_is_accepted() -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("tls-valid-client")?;
        let leaf = pki.write_leaf("merchant-back", &[0x01, 0x02, 0x03], Vec::new(), true, false)?;

        // No CRL configured: revocation checking is opt-in.
        let plain =
            ReloadableClientCertVerifier::new(pki.ca_pem_path(), Vec::new(), CrlPolicy::default())?;
        plain.verify_client_cert(&leaf.cert_der, &[], now())?;

        // A configured but empty CRL: the chain is known-good, so it is still accepted.
        let crl = pki.write_crl("empty.pem", &[], 30)?;
        let with_crl = ReloadableClientCertVerifier::new(
            pki.ca_pem_path(),
            vec![crl],
            CrlPolicy::default(),
        )?;
        with_crl.verify_client_cert(&leaf.cert_der, &[], now())?;
        Ok(())
    }

    #[test]
    fn revoked_client_serial_is_rejected() -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("tls-revoked-client")?;
        let leaf = pki.write_leaf("revoked-back", &[0x2a, 0x2b, 0x2c], Vec::new(), true, false)?;
        let crl = pki.write_crl("revoked.pem", &[leaf.serial.as_slice()], 30)?;
        let verifier = ReloadableClientCertVerifier::new(
            pki.ca_pem_path(),
            vec![crl],
            CrlPolicy::default(),
        )?;
        let error = verifier
            .verify_client_cert(&leaf.cert_der, &[], now())
            .err()
            .ok_or("a revoked client certificate was accepted")?;
        assert!(
            matches!(
                error,
                rustls::Error::InvalidCertificate(rustls::CertificateError::Revoked)
            ),
            "unexpected error: {error:?}"
        );
        Ok(())
    }

    #[test]
    fn revoked_server_certificate_is_rejected_on_the_client_side(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("tls-revoked-server")?;
        let good = pki.write_leaf(
            "core-good",
            &[0x31],
            vec!["core-back.internal".to_owned()],
            false,
            true,
        )?;
        let revoked = pki.write_leaf(
            "core-revoked",
            &[0x32],
            vec!["core-back.internal".to_owned()],
            false,
            true,
        )?;
        let crl = pki.write_crl("revoked.pem", &[revoked.serial.as_slice()], 30)?;
        let verifier = ReloadableServerCertVerifier::new(
            pki.ca_pem_path(),
            vec![crl],
            CrlPolicy::default(),
        )?;
        let name = ServerName::try_from("core-back.internal")?;
        verifier.verify_server_cert(&good.cert_der, &[], &name, &[], now())?;
        let error = verifier
            .verify_server_cert(&revoked.cert_der, &[], &name, &[], now())
            .err()
            .ok_or("a revoked server certificate was accepted")?;
        assert!(
            matches!(
                error,
                rustls::Error::InvalidCertificate(rustls::CertificateError::Revoked)
            ),
            "unexpected error: {error:?}"
        );
        Ok(())
    }

    #[test]
    fn malformed_crl_fails_closed() -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("tls-bad-crl")?;
        let leaf = pki.write_leaf(
            "core-back",
            &[0x41],
            vec!["core-back.internal".to_owned()],
            true,
            true,
        )?;
        let bad = pki.path("broken.pem");
        std::fs::write(&bad, b"definitely not a CRL")?;
        let server_paths = ServerTlsPaths {
            ca_cert: pki.ca_pem_path(),
            server_cert: leaf.cert_path.clone(),
            server_key: leaf.key_path.clone(),
        };
        assert!(crate::server_config_with_crls(&server_paths, &[bad.clone()]).is_err());
        assert!(ReloadableTlsMaterial::new(
            server_paths,
            vec![bad.clone()],
            CrlPolicy::default()
        )
        .is_err());

        let client_paths = crate::ClientTlsPaths {
            ca_cert: pki.ca_pem_path(),
            client_cert: leaf.cert_path,
            client_key: leaf.key_path,
        };
        assert!(crate::client_config_with_crls(&client_paths, &[bad]).is_err());
        Ok(())
    }

    #[test]
    fn reload_swaps_the_leaf_and_keeps_unchanged_files() -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("tls-reload")?;
        let first = pki.write_leaf(
            "core-one",
            &[0x51],
            vec!["core-back.internal".to_owned()],
            false,
            true,
        )?;
        let second = pki.write_leaf(
            "core-two-longer-name",
            &[0x52],
            vec!["core-back.internal".to_owned()],
            false,
            true,
        )?;
        let crl = pki.write_crl("empty.pem", &[], 30)?;
        let paths = ServerTlsPaths {
            ca_cert: pki.ca_pem_path(),
            server_cert: first.cert_path.clone(),
            server_key: first.key_path.clone(),
        };
        let material =
            ReloadableTlsMaterial::new(paths.clone(), vec![crl], CrlPolicy::default())?;
        assert_eq!(material.generation(), 1);
        assert_eq!(
            material.current_leaf().cert.as_slice(),
            first.chain.as_slice()
        );

        // Nothing touched: the fingerprint short-circuit must not rebuild the config.
        let before = material.current();
        assert_eq!(
            material.reload_from_disk()?,
            ReloadOutcome::Unchanged { generation: 1 }
        );
        assert!(Arc::ptr_eq(&before, &material.current()));

        // Rotate the leaf in place.
        std::fs::copy(&second.cert_path, &first.cert_path)?;
        std::fs::copy(&second.key_path, &first.key_path)?;
        assert_eq!(
            material.reload_from_disk()?,
            ReloadOutcome::Reloaded { generation: 2 }
        );
        assert_eq!(
            material.current_leaf().cert.as_slice(),
            second.chain.as_slice()
        );
        assert_eq!(
            material.reload_from_disk()?,
            ReloadOutcome::Unchanged { generation: 2 }
        );

        // A malformed key must leave the previous leaf and generation in place.
        std::fs::write(&first.key_path, b"not a private key")?;
        let error = material
            .reload_from_disk()
            .err()
            .ok_or("a malformed private key was accepted")?;
        assert!(
            matches!(
                error,
                MtlsError::NoPrivateKey { .. } | MtlsError::Io { .. } | MtlsError::Rustls(_)
            ),
            "unexpected error: {error:?}"
        );
        assert_eq!(material.generation(), 2);
        assert_eq!(
            material.current_leaf().cert.as_slice(),
            second.chain.as_slice()
        );
        Ok(())
    }

    #[test]
    fn crl_reload_is_picked_up_by_the_existing_verifier(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("tls-reload-crl")?;
        let leaf = pki.write_leaf("edge-back", &[0x61, 0x62], Vec::new(), true, false)?;
        let crl = pki.write_crl("live.pem", &[], 30)?;
        let verifier = ReloadableClientCertVerifier::new(
            pki.ca_pem_path(),
            vec![crl.clone()],
            CrlPolicy::default(),
        )?;
        verifier.verify_client_cert(&leaf.cert_der, &[], now())?;

        pki.write_crl("live.pem", &[leaf.serial.as_slice()], 30)?;
        assert!(verifier.has_changed()?);
        assert_eq!(
            verifier.reload_from_disk()?,
            ReloadOutcome::Reloaded { generation: 2 }
        );
        assert!(verifier
            .verify_client_cert(&leaf.cert_der, &[], now())
            .is_err());
        assert_eq!(
            verifier.reload_from_disk()?,
            ReloadOutcome::Unchanged { generation: 2 }
        );
        Ok(())
    }

    #[test]
    fn explicit_paths_are_stored_after_a_successful_reload(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("tls-reload-paths")?;
        let first = pki.write_leaf(
            "core-a",
            &[0x71],
            vec!["core-back.internal".to_owned()],
            false,
            true,
        )?;
        let second = pki.write_leaf(
            "core-b",
            &[0x72],
            vec!["core-back.internal".to_owned()],
            false,
            true,
        )?;
        let paths = ServerTlsPaths {
            ca_cert: pki.ca_pem_path(),
            server_cert: first.cert_path.clone(),
            server_key: first.key_path.clone(),
        };
        let material = ReloadableTlsMaterial::new(paths, Vec::new(), CrlPolicy::default())?;
        let newer = ServerTlsPaths {
            ca_cert: pki.ca_pem_path(),
            server_cert: second.cert_path.clone(),
            server_key: second.key_path.clone(),
        };
        assert_eq!(
            material.reload(&newer, &[])?,
            ReloadOutcome::Reloaded { generation: 2 }
        );
        assert_eq!(
            material.current_leaf().cert.as_slice(),
            second.chain.as_slice()
        );
        // The new paths are now the configured ones, so a plain reload reports unchanged.
        assert_eq!(
            material.reload_from_disk()?,
            ReloadOutcome::Unchanged { generation: 2 }
        );
        Ok(())
    }
}
