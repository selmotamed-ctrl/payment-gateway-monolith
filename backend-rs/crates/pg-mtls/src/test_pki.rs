//! Test-only PKI helpers built on `rcgen` (dev-dependency).
//!
//! Mirrors the shape of the deployed PKI: one CA that signs leaves (client and server EKU) and the
//! CRL, exactly like `pgctl pki` (which signs the CRL with the issuing intermediate). Files are
//! written under a unique temporary directory so the reload tests can rewrite and re-read them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rcgen::{
    BasicConstraints, Certificate, CertificateParams, CertificateRevocationListParams,
    DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyIdMethod, KeyPair,
    KeyUsagePurpose, RevocationReason, RevokedCertParams, SerialNumber, date_time_ymd,
};
use rustls::pki_types::CertificateDer;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// One temporary PKI directory with the CA and any issued leaves.
pub struct TestPki {
    dir: PathBuf,
    ca_params: CertificateParams,
    ca_key: KeyPair,
    ca_cert: Certificate,
}

/// A leaf certificate and key written to disk.
pub struct TestLeaf {
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
    pub cert_der: CertificateDer<'static>,
    pub serial: Vec<u8>,
    pub chain: Vec<CertificateDer<'static>>,
}

impl TestPki {
    /// Create the directory and a self-signed CA with `keyCertSign`/`cRLSign`.
    pub fn new(label: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let dir = unique_dir(label);
        std::fs::create_dir_all(&dir)?;
        let mut ca_params = CertificateParams::new(Vec::<String>::new())?;
        ca_params.distinguished_name = distinguished_name("Payment Gateway Test CA");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        ca_params.serial_number = Some(SerialNumber::from_slice(&[0x01]));
        let ca_key = KeyPair::generate()?;
        let ca_cert = ca_params.self_signed(&ca_key)?;
        std::fs::write(dir.join("ca.pem"), ca_cert.pem())?;
        Ok(Self {
            dir,
            ca_params,
            ca_key,
            ca_cert,
        })
    }

    /// Path inside the PKI directory.
    #[must_use]
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// CA certificate path (`ca.pem`), the trust anchor given to both sides.
    #[must_use]
    pub fn ca_pem_path(&self) -> PathBuf {
        self.dir.join("ca.pem")
    }

    /// CA certificate PEM, for the "path points at a certificate" negative test.
    #[must_use]
    pub fn ca_cert_pem(&self) -> String {
        self.ca_cert.pem()
    }

    /// Raw DER of the CA subject name (what a CRL names as its issuer).
    #[must_use]
    pub fn ca_subject_der(&self) -> Vec<u8> {
        use x509_parser::prelude::FromDer;
        x509_parser::prelude::X509Certificate::from_der(self.ca_cert.der())
            .map(|(_, certificate)| certificate.subject().as_raw().to_vec())
            .unwrap_or_default()
    }

    /// Issue a leaf signed by the CA and write `<name>.crt` / `<name>.key`.
    pub fn write_leaf(
        &self,
        name: &str,
        serial: &[u8],
        dns_sans: Vec<String>,
        client_auth: bool,
        server_auth: bool,
    ) -> Result<TestLeaf, Box<dyn std::error::Error>> {
        let mut params = CertificateParams::new(dns_sans)?;
        params.distinguished_name = distinguished_name(name);
        params.serial_number = Some(SerialNumber::from_slice(serial));
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        let mut usages = Vec::new();
        if client_auth {
            usages.push(ExtendedKeyUsagePurpose::ClientAuth);
        }
        if server_auth {
            usages.push(ExtendedKeyUsagePurpose::ServerAuth);
        }
        params.extended_key_usages = usages;
        let key = KeyPair::generate()?;
        let issuer = Issuer::from_params(&self.ca_params, &self.ca_key);
        let certificate = params.signed_by(&key, &issuer)?;
        let cert_path = self.path(&format!("{name}.crt"));
        let key_path = self.path(&format!("{name}.key"));
        std::fs::write(&cert_path, certificate.pem())?;
        std::fs::write(&key_path, key.serialize_pem())?;
        let cert_der = certificate.der().clone();
        Ok(TestLeaf {
            cert_path,
            key_path,
            cert_der: cert_der.clone(),
            serial: serial.to_vec(),
            chain: vec![cert_der],
        })
    }

    /// Write a CA-signed CRL named `file`, revoking `revoked` serials.
    ///
    /// `next_update_days` is relative to today; a negative value produces an expired CRL (the
    /// previous update is ten days before that, as rcgen requires `next_update > this_update`).
    pub fn write_crl(
        &self,
        file: &str,
        revoked: &[&[u8]],
        next_update_days: i64,
    ) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let (year, month, day) = civil_from_days(today_days() - 10);
        let this_update = date_time_ymd(year, month, day);
        let (year, month, day) = civil_from_days(today_days() + next_update_days);
        let next_update = date_time_ymd(year, month, day);
        let params = CertificateRevocationListParams {
            this_update,
            next_update,
            crl_number: SerialNumber::from(1_u64),
            issuing_distribution_point: None,
            revoked_certs: revoked
                .iter()
                .map(|serial| RevokedCertParams {
                    serial_number: SerialNumber::from_slice(serial),
                    revocation_time: this_update,
                    reason_code: Some(RevocationReason::KeyCompromise),
                    invalidity_date: None,
                })
                .collect(),
            key_identifier_method: KeyIdMethod::Sha256,
        };
        let issuer = Issuer::from_params(&self.ca_params, &self.ca_key);
        let crl = params.signed_by(&issuer)?;
        let path = self.path(file);
        std::fs::write(&path, crl.pem()?)?;
        Ok(path)
    }
}

impl Drop for TestPki {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn distinguished_name(common_name: &str) -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, common_name);
    name
}

fn unique_dir(label: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("pg-mtls-{label}-{}-{id}", std::process::id()))
}

fn today_days() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX) / 86_400)
        .unwrap_or(0)
}

/// Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year =
        day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year as i32, month as u8, day as u8)
}
