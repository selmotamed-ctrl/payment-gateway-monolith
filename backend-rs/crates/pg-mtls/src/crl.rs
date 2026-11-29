//! Certificate revocation lists (S-SEC-06, D4-T01).
//!
//! `pgctl pki revoke` signs a CRL with the issuing intermediate CA and writes it next to the CA
//! (`crl.pem`, the same file PostgreSQL is pointed at with `ssl_crl_file`). This module turns those
//! files into the two things a rustls endpoint needs:
//!
//! 1. the DER CRLs handed to `WebPkiClientVerifier::with_crls` / `WebPkiServerVerifier::with_crls`,
//!    so webpki performs the real chain, issuer and CRL-signature checks during the handshake; and
//! 2. an issuer-keyed revoked-serial index, used by the verifier wrappers for an explicit
//!    end-entity (and optional intermediate) check and by operators and tests for a clear answer.
//!
//! PEM (`X509 CRL`, as OpenSSL and rcgen emit it) and DER files are accepted; a PEM file may hold
//! several CRLs. A configured CRL that cannot be read or parsed is an error: an endpoint must
//! never silently fall back to "revocation not enforced".

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rustls::pki_types::{CertificateDer, CertificateRevocationListDer};
use x509_parser::prelude::FromDer;
use x509_parser::revocation_list::CertificateRevocationList;

use crate::MtlsError;

/// How a configured CRL set is enforced.
///
/// A CRL set is opt-in: with no CRL paths configured nothing is checked (the TypeScript stack has
/// no CRL support either). Once at least one CRL is configured every check below applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrlPolicy {
    /// Check every certificate in the chain instead of only the end entity.
    ///
    /// The default checks only the end entity because `pgctl pki` signs one CRL with the issuing
    /// intermediate: a root-issued CRL covering the intermediate normally does not exist, and a
    /// whole-chain check with `allow_unknown_status = false` would reject every peer.
    pub check_chain: bool,
    /// Treat "no applicable CRL for this issuer" as an error instead of an unknown status.
    ///
    /// This is webpki's default; the field exists so a deployment can relax it deliberately.
    pub allow_unknown_status: bool,
    /// Reject a CRL whose `nextUpdate` is in the past, at load time and during the handshake.
    ///
    /// Off by default: `pgctl pki` signs a 30-day CRL and re-signs it on `pki renew`/`revoke`, so
    /// enabling this requires a renewal timer (or a deploy frequency) shorter than the CRL
    /// lifetime; otherwise every new handshake fails when the file goes stale. The revoked-serial
    /// list itself is still enforced while expired.
    pub enforce_expiry: bool,
}

impl Default for CrlPolicy {
    fn default() -> Self {
        Self {
            check_chain: false,
            allow_unknown_status: false,
            enforce_expiry: false,
        }
    }
}

impl CrlPolicy {
    /// End entity only, unknown status denied (the default).
    #[must_use]
    pub const fn end_entity_only() -> Self {
        Self {
            check_chain: false,
            allow_unknown_status: false,
            enforce_expiry: false,
        }
    }

    /// Every certificate in the chain, unknown status denied.
    ///
    /// Requires a CRL for each issuer below the trust anchor; use it once the PKI publishes a
    /// root-issued CRL for the intermediate CA. Expiry stays opt-in (see
    /// [`CrlPolicy::enforce_expiry`]).
    #[must_use]
    pub const fn strict_chain() -> Self {
        Self {
            check_chain: true,
            allow_unknown_status: false,
            enforce_expiry: false,
        }
    }
}

/// Parsed CRLs: the DER forms rustls needs plus the issuer-keyed revoked serials.
#[derive(Debug, Clone, Default)]
pub struct CrlSet {
    der: Vec<CertificateRevocationListDer<'static>>,
    by_issuer: HashMap<Vec<u8>, HashSet<Vec<u8>>>,
    sources: Vec<PathBuf>,
    entries: usize,
    next_update: Option<i64>,
}

impl CrlSet {
    /// An empty set: no CRL configured, nothing is checked.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Read and parse every configured CRL file.
    ///
    /// A missing, unreadable, malformed or (with [`CrlPolicy::enforce_expiry`]) expired CRL is an
    /// error, so a misconfigured endpoint fails at startup rather than running unchecked.
    pub fn load(paths: &[PathBuf], policy: &CrlPolicy) -> Result<Self, MtlsError> {
        let mut sources = Vec::with_capacity(paths.len());
        for path in paths {
            sources.push((path.clone(), crate::read_file(path)?));
        }
        Self::from_sources(sources, policy)
    }

    /// Parse already-read files; each entry pairs the path (for diagnostics) with its bytes.
    pub fn from_sources(
        sources: Vec<(PathBuf, Vec<u8>)>,
        policy: &CrlPolicy,
    ) -> Result<Self, MtlsError> {
        let mut set = Self::default();
        let now = unix_now_seconds();
        for (path, bytes) in sources {
            let blocks = parse_blocks(&path, &bytes)?;
            set.sources.push(path.clone());
            for der in blocks {
                let (_, crl) = CertificateRevocationList::from_der(&der).map_err(|error| {
                    MtlsError::InvalidCrl {
                        path: path.clone(),
                        reason: format!("{error:?}"),
                    }
                })?;
                if let Some(next_update) = crl.next_update() {
                    let timestamp = next_update.timestamp();
                    if policy.enforce_expiry && timestamp < now {
                        return Err(MtlsError::CrlExpired {
                            path: path.clone(),
                            next_update: timestamp,
                        });
                    }
                    set.next_update = Some(
                        set.next_update
                            .map_or(timestamp, |current| current.min(timestamp)),
                    );
                }
                let issuer = crl.issuer().as_raw().to_vec();
                let serials: Vec<Vec<u8>> = crl
                    .iter_revoked_certificates()
                    .map(|revoked| normalise_serial(revoked.raw_serial()))
                    .collect();
                set.entries += serials.len();
                set.by_issuer.entry(issuer).or_default().extend(serials);
                set.der.push(CertificateRevocationListDer::from(der));
            }
        }
        Ok(set)
    }

    /// Whether no CRL is configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.der.is_empty()
    }

    /// Number of CRL files/blocks loaded.
    #[must_use]
    pub fn len(&self) -> usize {
        self.der.len()
    }

    /// Number of revoked serials across every loaded CRL.
    #[must_use]
    pub fn entries(&self) -> usize {
        self.entries
    }

    /// Earliest `nextUpdate` across the loaded CRLs (Unix seconds).
    #[must_use]
    pub fn next_update(&self) -> Option<i64> {
        self.next_update
    }

    /// Files the set was loaded from.
    #[must_use]
    pub fn sources(&self) -> &[PathBuf] {
        &self.sources
    }

    /// DER CRLs for `rustls`'s webpki verifier builders.
    #[must_use]
    pub fn der(&self) -> &[CertificateRevocationListDer<'static>] {
        &self.der
    }

    /// Whether `serial_der` is listed as revoked by the CRL issued by `issuer_der`.
    ///
    /// Serials are compared numerically (leading DER zero bytes are ignored), so a certificate and
    /// a CRL entry that encode the same integer differently still match.
    #[must_use]
    pub fn is_revoked(&self, issuer_der: &[u8], serial_der: &[u8]) -> bool {
        self.by_issuer
            .get(issuer_der)
            .is_some_and(|serials| serials.contains(&normalise_serial(serial_der)))
    }

    /// Reject `cert_der` when its issuer's CRL lists its serial.
    pub fn check_certificate(&self, cert_der: &[u8]) -> Result<(), MtlsError> {
        if self.der.is_empty() {
            return Ok(());
        }
        let (_, certificate) = x509_parser::prelude::X509Certificate::from_der(cert_der)
            .map_err(|error| MtlsError::Rustls(format!("invalid peer certificate: {error}")))?;
        if self.is_revoked(certificate.issuer().as_raw(), certificate.raw_serial()) {
            return Err(MtlsError::Revoked {
                subject: certificate.subject().to_string(),
                serial: certificate.raw_serial_as_string(),
            });
        }
        Ok(())
    }

    /// Reject a revoked end entity or any revoked intermediate.
    ///
    /// This is an explicit, issuer-keyed serial check on top of webpki's own CRL validation; it
    /// never rejects a certificate merely because its issuer has no CRL (webpki decides that via
    /// [`CrlPolicy::allow_unknown_status`]).
    pub fn check_chain(
        &self,
        end_entity: &[u8],
        intermediates: &[CertificateDer<'_>],
    ) -> Result<(), MtlsError> {
        self.check_certificate(end_entity)?;
        for intermediate in intermediates {
            self.check_certificate(intermediate.as_ref())?;
        }
        Ok(())
    }
}

/// Current Unix time in seconds (0 before the epoch, saturating at `i64::MAX`).
pub(crate) fn unix_now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// DER integer comparison ignores leading zero bytes.
fn normalise_serial(raw: &[u8]) -> Vec<u8> {
    let first = raw.iter().position(|byte| *byte != 0).unwrap_or(raw.len());
    raw[first..].to_vec()
}

fn parse_blocks(path: &Path, bytes: &[u8]) -> Result<Vec<Vec<u8>>, MtlsError> {
    if bytes.is_empty() {
        return Err(MtlsError::NoCrls {
            path: path.to_path_buf(),
        });
    }
    if starts_with_pem(bytes) {
        parse_pem_blocks(path, bytes)
    } else {
        Ok(vec![bytes.to_vec()])
    }
}

fn starts_with_pem(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|start| bytes[start..].starts_with(b"-----BEGIN"))
}

fn parse_pem_blocks(path: &Path, bytes: &[u8]) -> Result<Vec<Vec<u8>>, MtlsError> {
    let mut rest = bytes;
    let mut out = Vec::new();
    loop {
        let Some(start) = rest.iter().position(|byte| !byte.is_ascii_whitespace()) else {
            break;
        };
        rest = &rest[start..];
        if rest.is_empty() {
            break;
        }
        let (tail, pem) = x509_parser::pem::parse_x509_pem(rest).map_err(|error| {
            MtlsError::InvalidCrl {
                path: path.to_path_buf(),
                reason: format!("invalid PEM: {error:?}"),
            }
        })?;
        if pem.label != "X509 CRL" && pem.label != "CRL" {
            return Err(MtlsError::InvalidCrl {
                path: path.to_path_buf(),
                reason: format!(
                    "unexpected PEM block '{}' (expected X509 CRL)",
                    pem.label
                ),
            });
        }
        out.push(pem.contents);
        rest = tail;
    }
    if out.is_empty() {
        return Err(MtlsError::NoCrls {
            path: path.to_path_buf(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_pki::TestPki;

    #[test]
    fn pem_and_der_parse_to_the_same_revoked_set() -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("crl-pem-der")?;
        let leaf = pki.write_leaf("crl-client", &[0x10, 0x20, 0x30], Vec::new(), true, false)?;
        let crl_path = pki.write_crl("revoked.pem", &[leaf.serial.as_slice()], 30)?;

        let pem_set = CrlSet::load(std::slice::from_ref(&crl_path), &CrlPolicy::default())?;
        assert_eq!(pem_set.len(), 1);
        assert_eq!(pem_set.entries(), 1);
        assert!(!pem_set.is_empty());
        assert!(pem_set.next_update().is_some());
        assert!(pem_set.is_revoked(&pki.ca_subject_der(), &leaf.serial));
        assert!(matches!(
            pem_set.check_certificate(&leaf.cert_der),
            Err(MtlsError::Revoked { .. })
        ));

        // The same CRL as DER: PEM and DER must produce an identical revocation decision.
        let pem_bytes = std::fs::read(&crl_path)?;
        let pem = x509_parser::pem::parse_x509_pem(&pem_bytes)
            .map_err(|error| format!("{error:?}"))?
            .1;
        let der_path = pki.path("revoked.der");
        std::fs::write(&der_path, &pem.contents)?;
        let der_set = CrlSet::load(&[der_path], &CrlPolicy::default())?;
        assert_eq!(der_set.entries(), 1);
        assert!(der_set.is_revoked(&pki.ca_subject_der(), &leaf.serial));
        assert_eq!(der_set.der().len(), 1);
        Ok(())
    }

    #[test]
    fn unlisted_serial_is_accepted() -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("crl-unlisted")?;
        let revoked = pki.write_leaf("crl-a", &[0x01], Vec::new(), true, false)?;
        let clean = pki.write_leaf("crl-b", &[0x02], Vec::new(), true, false)?;
        let crl_path = pki.write_crl("revoked.pem", &[revoked.serial.as_slice()], 30)?;
        let set = CrlSet::load(&[crl_path], &CrlPolicy::default())?;
        set.check_certificate(&clean.cert_der)?;
        assert!(!set.is_revoked(&pki.ca_subject_der(), &clean.serial));
        assert!(set.check_chain(&clean.cert_der, &[]).is_ok());
        Ok(())
    }

    #[test]
    fn serials_compare_numerically() {
        assert_eq!(normalise_serial(&[0x00, 0x00, 0x2a]), vec![0x2a]);
        assert_eq!(normalise_serial(&[0x2a]), vec![0x2a]);
        assert_eq!(normalise_serial(&[0x00]), Vec::<u8>::new());
        let mut set = CrlSet::empty();
        set.by_issuer
            .entry(b"issuer".to_vec())
            .or_default()
            .insert(normalise_serial(&[0x2a]));
        assert!(set.is_revoked(b"issuer", &[0x00, 0x2a]));
        assert!(!set.is_revoked(b"issuer", &[0x2b]));
        assert!(!set.is_revoked(b"other", &[0x2a]));
    }

    #[test]
    fn malformed_or_missing_crl_fails_closed() -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("crl-bad")?;

        let bad_pem = pki.path("bad.pem");
        std::fs::write(
            &bad_pem,
            b"-----BEGIN X509 CRL-----\nnot base64 at all\n-----END X509 CRL-----\n",
        )?;
        assert!(matches!(
            CrlSet::load(&[bad_pem], &CrlPolicy::default()),
            Err(MtlsError::InvalidCrl { .. }) | Err(MtlsError::NoCrls { .. })
        ));

        let bad_der = pki.path("bad.der");
        std::fs::write(&bad_der, b"\x30\x03\x01\x01\x00")?;
        assert!(CrlSet::load(&[bad_der], &CrlPolicy::default()).is_err());

        let certificate = pki.path("not-a-crl.pem");
        std::fs::write(&certificate, pki.ca_cert_pem())?;
        assert!(matches!(
            CrlSet::load(&[certificate], &CrlPolicy::default()),
            Err(MtlsError::InvalidCrl { .. })
        ));

        let empty = pki.path("empty.pem");
        std::fs::write(&empty, b"")?;
        assert!(matches!(
            CrlSet::load(&[empty], &CrlPolicy::default()),
            Err(MtlsError::NoCrls { .. })
        ));

        let missing = pki.path("missing.pem");
        assert!(matches!(
            CrlSet::load(&[missing], &CrlPolicy::default()),
            Err(MtlsError::Io { .. })
        ));
        Ok(())
    }

    #[test]
    fn expired_crl_is_rejected_only_when_policy_requires_it(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let pki = TestPki::new("crl-expired")?;
        let path = pki.write_crl("expired.pem", &[], -1)?;
        // Expiry is opt-in: the revoked list is still the latest published one.
        assert!(CrlSet::load(&[path.clone()], &CrlPolicy::default()).is_ok());
        let strict = CrlPolicy {
            enforce_expiry: true,
            ..CrlPolicy::default()
        };
        assert!(matches!(
            CrlSet::load(&[path], &strict),
            Err(MtlsError::CrlExpired { .. })
        ));
        Ok(())
    }
}
