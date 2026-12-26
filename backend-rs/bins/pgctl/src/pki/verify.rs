//! Chain, expiry, revocation, SAN and permission verification (`pgctl pki verify`).
//!
//! Exit code 1 with precise problems, like the TypeScript `--check-certs`: a missing file, a
//! certificate signing no longer matching the CA, an expired certificate, a certificate inside the
//! renewal window, a revoked serial, a key readable by another user, or a SAN the plan requires
//! and the certificate does not carry.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use super::catalog::{CertKind, CertificateSpec};
use super::inventory::{self, CertificateStatus};
use super::issue::PkiPaths;
use super::revocation::{self, RevocationList};
use super::timeutil::days_until;

/// One problem found by `verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerifyProblem {
    /// Stable code (`MISSING`, `EXPIRED`, `RENEW`, `CHAIN`, `REVOKED`, `KEY_MODE`, ...).
    pub code: String,
    /// Certificate or directory name.
    pub name: String,
    /// Human explanation with the exact file and dates.
    pub message: String,
}

/// One certificate status row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CertificateRow {
    /// File stem.
    pub name: String,
    /// Usage.
    pub kind: CertKind,
    /// Serial (empty when the file is missing/unparseable).
    pub serial: String,
    /// Validity end (RFC 3339), when known.
    pub not_after: String,
    /// Whole days until expiry, when known.
    pub expires_in_days: Option<i64>,
    /// `ok`, `renew`, `expired`, `rotate-ca`, `revoked` or `missing`.
    pub state: String,
    /// Whether the serial is on the revocation list.
    pub revoked: bool,
}

/// The verification result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerifyReport {
    /// True when there are no problems.
    pub ok: bool,
    /// PKI directory.
    pub pki_dir: String,
    /// Renewal window.
    pub within_days: u16,
    /// Problems, sorted by name then code.
    pub problems: Vec<VerifyProblem>,
    /// Certificate statuses, sorted by name.
    pub certificates: Vec<CertificateRow>,
}

/// Verification inputs.
pub struct VerifyOptions<'a> {
    /// A leaf inside this window is a problem ("renew").
    pub within_days: u16,
    /// The comparison instant.
    pub now: i64,
    /// The catalogue the topology requires; when absent, the inventory/scan is verified.
    pub expected: Option<&'a [CertificateSpec]>,
}

struct Problems {
    inner: Vec<VerifyProblem>,
}

impl Problems {
    fn new() -> Self {
        Self { inner: Vec::new() }
    }

    fn push(&mut self, code: &str, name: &str, message: String) {
        self.inner.push(VerifyProblem {
            code: code.to_owned(),
            name: name.to_owned(),
            message,
        });
    }

    fn finish(self) -> Vec<VerifyProblem> {
        let mut problems = self.inner;
        problems.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then_with(|| left.code.cmp(&right.code))
        });
        problems
    }
}

fn mode_of(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .ok()
            .map(|metadata| metadata.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

fn expiry_problem(
    problems: &mut Problems,
    name: &str,
    status: &CertificateStatus,
    now: i64,
    within: u16,
    is_ca: bool,
) {
    let remaining = status.days_remaining(now);
    let not_after = super::timeutil::format_unix_rfc3339(status.not_after_unix);
    if status.not_before_unix > now {
        problems.push(
            "NOT_YET_VALID",
            name,
            format!(
                "not valid before {}",
                super::timeutil::format_unix_rfc3339(status.not_before_unix)
            ),
        );
    } else if remaining <= 0 {
        problems.push(
            if is_ca { "CA_EXPIRED" } else { "EXPIRED" },
            name,
            format!("expired on {not_after}"),
        );
    } else if i64::from(within) > remaining {
        problems.push(
            if is_ca { "ROTATE_CA" } else { "RENEW" },
            name,
            format!(
                "expires in {remaining} day(s) on {not_after}, inside the {within}-day window ({})",
                if is_ca {
                    "run 'pgctl pki init --rotate'"
                } else {
                    "run 'pgctl pki renew'"
                }
            ),
        );
    }
}

fn row(
    name: &str,
    kind: CertKind,
    status: Option<&CertificateStatus>,
    now: i64,
    within: u16,
    revoked: bool,
) -> CertificateRow {
    let Some(status) = status else {
        return CertificateRow {
            name: name.to_owned(),
            kind,
            serial: String::new(),
            not_after: String::new(),
            expires_in_days: None,
            state: "missing".to_owned(),
            revoked,
        };
    };
    let remaining = days_until(status.not_after_unix, now);
    let state = if revoked {
        "revoked"
    } else if remaining <= 0 {
        if kind == CertKind::Ca {
            "rotate-ca"
        } else {
            "expired"
        }
    } else if i64::from(within) > remaining {
        if kind == CertKind::Ca {
            "rotate-ca"
        } else {
            "renew"
        }
    } else {
        "ok"
    };
    CertificateRow {
        name: name.to_owned(),
        kind,
        serial: status.serial.clone(),
        not_after: super::timeutil::format_unix_rfc3339(status.not_after_unix),
        expires_in_days: Some(remaining),
        state: state.to_owned(),
        revoked,
    }
}

/// Verify a PKI directory.
pub fn verify(paths: &PkiPaths, options: &VerifyOptions<'_>) -> Result<VerifyReport> {
    let mut problems = Problems::new();
    let mut rows = Vec::new();

    if !paths.dir().is_dir() {
        problems.push(
            "MISSING",
            "pki",
            format!("the PKI directory {} does not exist", paths.dir().display()),
        );
        return Ok(VerifyReport {
            ok: false,
            pki_dir: paths.dir().display().to_string(),
            within_days: options.within_days,
            problems: problems.finish(),
            certificates: rows,
        });
    }

    let list = match revocation::load_list(paths) {
        Ok(list) => list,
        Err(error) => {
            problems.push("REVOCATION_LIST", "revoked.json", format!("{error:#}"));
            RevocationList::default()
        }
    };
    let is_revoked = |serial: &str| list.is_revoked(serial);

    // ---- CA --------------------------------------------------------------
    let root = read_optional(&paths.root_cert(), "internal-ca", &mut problems);
    let intermediate = read_optional(&paths.intermediate_cert(), "intermediate-ca", &mut problems);
    for (name, status) in [("internal-ca", &root), ("intermediate-ca", &intermediate)] {
        if let Some(status) = status {
            if !status.is_ca {
                problems.push(
                    "NOT_CA",
                    name,
                    "certificate does not carry basicConstraints CA:TRUE".to_owned(),
                );
            }
            expiry_problem(
                &mut problems,
                name,
                status,
                options.now,
                options.within_days,
                true,
            );
            let revoked = is_revoked(&status.serial);
            if revoked {
                problems.push(
                    "REVOKED",
                    name,
                    format!("serial {} is on the revocation list", status.serial),
                );
            }
            rows.push(row(
                name,
                CertKind::Ca,
                Some(status),
                options.now,
                options.within_days,
                revoked,
            ));
        }
    }
    if let (Some(root), Some(intermediate)) = (&root, &intermediate) {
        if let Err(error) = intermediate.verify_signed_by(root) {
            problems.push(
                "CHAIN",
                "intermediate-ca",
                format!("intermediate certificate is not signed by internal-ca: {error}"),
            );
        }
    }
    check_chain_file(paths, &root, &intermediate, &mut problems);

    // ---- leaves ----------------------------------------------------------
    // Every certificate the caller expects plus every leaf that is actually on disk. A stale
    // certificate left behind under an old name must still be chain/expiry/revocation checked;
    // otherwise `pki verify --file` reports a clean PKI while a deployable leaf is invalid.
    let mut expected = match options.expected {
        Some(specs) => specs.to_vec(),
        None => match inventory::read_inventory(paths) {
            // Include revoked leaves: verify must report them, unlike renew/rotate.
            Ok(Some(inventory)) => inventory.all_leaf_specs(),
            _ => Vec::new(),
        },
    };
    for scanned in inventory::scan_leaf_specs(paths, None) {
        if !expected.iter().any(|spec| spec.name == scanned.name) {
            expected.push(scanned);
        }
    }
    for spec in &expected {
        let path = paths.cert_path(&spec.name);
        let Some(status) = read_optional(&path, &spec.name, &mut problems) else {
            rows.push(row(
                &spec.name,
                spec.kind,
                None,
                options.now,
                options.within_days,
                false,
            ));
            continue;
        };
        let revoked = is_revoked(&status.serial);
        rows.push(row(
            &spec.name,
            spec.kind,
            Some(&status),
            options.now,
            options.within_days,
            revoked,
        ));
        if revoked {
            problems.push(
                "REVOKED",
                &spec.name,
                format!("serial {} is on the revocation list", status.serial),
            );
        }
        if status.common_name != spec.cn {
            problems.push(
                "CN_MISMATCH",
                &spec.name,
                format!(
                    "CN is '{}' but the catalogue requires '{}'",
                    status.common_name, spec.cn
                ),
            );
        }
        for required in spec.san_strings() {
            let present = required
                .strip_prefix("DNS:")
                .is_some_and(|name| status.dns_sans.iter().any(|entry| entry == name))
                || required
                    .strip_prefix("IP:")
                    .is_some_and(|ip| status.ip_sans.iter().any(|entry| entry == ip));
            if !present {
                let actual: Vec<String> = status
                    .dns_sans
                    .iter()
                    .map(|name| format!("DNS:{name}"))
                    .chain(status.ip_sans.iter().map(|ip| format!("IP:{ip}")))
                    .collect();
                problems.push(
                    "SAN_MISMATCH",
                    &spec.name,
                    format!(
                        "missing {required} (certificate has: {})",
                        if actual.is_empty() {
                            "no SANs".to_owned()
                        } else {
                            actual.join(", ")
                        }
                    ),
                );
            }
        }
        if spec.kind != CertKind::Ca {
            if status.is_ca {
                problems.push(
                    "NOT_A_LEAF",
                    &spec.name,
                    "certificate carries basicConstraints CA:TRUE and must not be deployed as a leaf"
                        .to_owned(),
                );
            }
            if status.eku_server != spec.kind.is_server()
                || status.eku_client != spec.kind.is_client()
            {
                problems.push(
                    "EKU_MISMATCH",
                    &spec.name,
                    format!(
                        "extendedKeyUsage is serverAuth={} clientAuth={} but the catalogue expects serverAuth={} clientAuth={}",
                        status.eku_server,
                        status.eku_client,
                        spec.kind.is_server(),
                        spec.kind.is_client()
                    ),
                );
            }
        }
        if !revoked {
            expiry_problem(
                &mut problems,
                &spec.name,
                &status,
                options.now,
                options.within_days,
                false,
            );
        }
        if let Some(intermediate) = &intermediate {
            if let Err(error) = status.verify_signed_by(intermediate) {
                problems.push(
                    "CHAIN",
                    &spec.name,
                    format!("certificate is not signed by intermediate-ca: {error}"),
                );
            }
        }
        check_modes(paths, spec, &mut problems);
        check_key(paths, spec, &status, &mut problems);
    }

    for (name, key, status) in [
        ("internal-ca", paths.root_key(), root.as_ref()),
        (
            "intermediate-ca",
            paths.intermediate_key(),
            intermediate.as_ref(),
        ),
    ] {
        let Some(status) = status else {
            continue;
        };
        // The root key is intentionally exported offline and removed; its absence is not a
        // problem. The intermediate key is required to issue and renew leaves.
        if !key.is_file() {
            if name == "intermediate-ca" {
                problems.push(
                    "KEY_MISSING",
                    name,
                    format!(
                        "CA private key {} does not exist; 'pki issue' and 'pki renew' cannot run",
                        key.display()
                    ),
                );
            }
            continue;
        }
        if let Some(mode) = mode_of(&key) {
            if mode & 0o077 != 0 || mode != 0o600 {
                problems.push(
                    "KEY_MODE",
                    name,
                    format!(
                        "CA private key {} is mode {mode:04o}; it must not be readable or writable by group/other (0600)",
                        key.display()
                    ),
                );
            }
        }
        match std::fs::read_to_string(&key) {
            Ok(pem) => match super::issue::key_matches_certificate(status, &pem) {
                Ok(true) => {}
                Ok(false) => problems.push(
                    "KEY_MISMATCH",
                    name,
                    format!(
                        "CA private key {} does not match {}",
                        key.display(),
                        paths
                            .dir()
                            .join(if name == "intermediate-ca" {
                                "intermediate-ca.crt"
                            } else {
                                "internal-ca.crt"
                            })
                            .display()
                    ),
                ),
                Err(error) => problems.push(
                    "KEY_INVALID",
                    name,
                    format!(
                        "CA private key {} cannot be loaded: {error:#}",
                        key.display()
                    ),
                ),
            },
            Err(error) => problems.push(
                "KEY_INVALID",
                name,
                format!("cannot read CA private key {}: {error}", key.display()),
            ),
        }
    }

    // ---- directory, CRL and inventory ------------------------------------
    if let Some(mode) = mode_of(paths.dir()) {
        if mode != 0o700 {
            problems.push(
                "DIR_MODE",
                "pki",
                format!(
                    "{} is mode {mode:04o}, expected 0700",
                    paths.dir().display()
                ),
            );
        }
    }
    if paths.crl().is_file() {
        // Verify the CRL even when the list is empty: after a CA rotation an old CRL signed by the
        // previous intermediate would otherwise stay undetected until PostgreSQL refused it.
        if let Some(intermediate) = &intermediate {
            if let Err(error) = revocation::verify_crl_bundle_signatures(
                paths,
                intermediate,
                root.as_ref(),
                options.now,
            ) {
                problems.push("CRL_SIGNATURE", "crl.pem", format!("{error:#}"));
            }
        }
        for entry in &list.entries {
            let is_intermediate = intermediate
                .as_ref()
                .is_some_and(|ca| ca.serial.eq_ignore_ascii_case(&entry.serial))
                || entry.name.as_deref() == Some("intermediate-ca");
            if is_intermediate {
                match revocation::root_crl_contains(paths, &entry.serial) {
                    Ok(true) => {}
                    Ok(false) => problems.push(
                        "CRL_STALE",
                        entry.name.as_deref().unwrap_or("intermediate-ca"),
                        format!(
                            "intermediate CA serial {} is on the revocation list but not in the root-issued CRL block of crl.pem",
                            entry.serial
                        ),
                    ),
                    Err(error) => problems.push("CRL", "crl.pem", format!("{error:#}")),
                }
            } else {
                match revocation::crl_contains(paths, &entry.serial) {
                    Ok(true) => {}
                    Ok(false) => problems.push(
                        "CRL_STALE",
                        entry.name.as_deref().unwrap_or("crl.pem"),
                        format!("serial {} is on the list but not in crl.pem", entry.serial),
                    ),
                    Err(error) => problems.push("CRL", "crl.pem", format!("{error:#}")),
                }
            }
        }
    } else {
        // The storage plan always configures `ssl_crl_file`, so a fresh PKI without a CRL blocks
        // PostgreSQL from starting even when nothing has been revoked yet.
        problems.push(
            "CRL_MISSING",
            "crl.pem",
            "no signed CRL exists; run 'pgctl pki init' (it publishes an empty one) or 'pgctl pki revoke'"
                .to_owned(),
        );
    }

    rows.sort_by(|left, right| left.name.cmp(&right.name));
    let problems = problems.finish();
    Ok(VerifyReport {
        ok: problems.is_empty(),
        pki_dir: paths.dir().display().to_string(),
        within_days: options.within_days,
        problems,
        certificates: rows,
    })
}

fn read_optional(path: &Path, name: &str, problems: &mut Problems) -> Option<CertificateStatus> {
    if !path.is_file() {
        problems.push(
            "MISSING",
            name,
            format!(
                "{} does not exist (run 'pgctl pki init' and 'pgctl pki issue')",
                path.display()
            ),
        );
        return None;
    }
    match inventory::inspect_certificate_file(path, name) {
        Ok(status) => Some(status),
        Err(error) => {
            problems.push("PARSE", name, format!("{error:#}"));
            None
        }
    }
}

fn check_chain_file(
    paths: &PkiPaths,
    root: &Option<CertificateStatus>,
    intermediate: &Option<CertificateStatus>,
    problems: &mut Problems,
) {
    let (Some(root), Some(intermediate)) = (root.as_ref(), intermediate.as_ref()) else {
        return;
    };
    let path = paths.chain();
    let Ok(data) = std::fs::read(&path) else {
        problems.push(
            "CHAIN_MISSING",
            "ca-chain.crt",
            format!("{} is missing (root + intermediate bundle)", path.display()),
        );
        return;
    };
    let mut fingerprints = Vec::new();
    let mut remaining = data.as_slice();
    while let Ok((rest, pem)) = x509_parser::pem::parse_x509_pem(remaining) {
        if let Ok(status) = inventory::parse_der(&pem.contents) {
            fingerprints.push(status.fingerprint_sha256);
        }
        remaining = rest;
    }
    // A bundle with two certificates is not enough: they must be the current CA pair, otherwise a
    // client that trusts ca-chain.crt cannot verify the leaves `pki verify` just called healthy.
    let root_present = fingerprints
        .iter()
        .any(|fingerprint| fingerprint == &root.fingerprint_sha256);
    let intermediate_present = fingerprints
        .iter()
        .any(|fingerprint| fingerprint == &intermediate.fingerprint_sha256);
    if !root_present || !intermediate_present {
        problems.push(
            "CHAIN_MISMATCH",
            "ca-chain.crt",
            format!(
                "the bundle must contain the current root (serial {}) and intermediate (serial {}) certificates",
                root.serial, intermediate.serial
            ),
        );
    }
}

fn check_key(
    paths: &PkiPaths,
    spec: &CertificateSpec,
    status: &CertificateStatus,
    problems: &mut Problems,
) {
    let key = paths.key_path(&spec.name);
    if !key.is_file() {
        problems.push(
            "KEY_MISSING",
            &spec.name,
            format!(
                "private key {} does not exist; the service cannot complete a TLS handshake",
                key.display()
            ),
        );
        return;
    }
    match std::fs::read_to_string(&key) {
        Ok(pem) => match super::issue::key_matches_certificate(status, &pem) {
            Ok(true) => {}
            Ok(false) => problems.push(
                "KEY_MISMATCH",
                &spec.name,
                format!(
                    "private key {} does not match {}",
                    key.display(),
                    paths.cert_path(&spec.name).display()
                ),
            ),
            Err(error) => problems.push(
                "KEY_INVALID",
                &spec.name,
                format!("private key {} cannot be loaded: {error:#}", key.display()),
            ),
        },
        Err(error) => problems.push(
            "KEY_INVALID",
            &spec.name,
            format!("cannot read private key {}: {error}", key.display()),
        ),
    }
}

fn check_modes(paths: &PkiPaths, spec: &CertificateSpec, problems: &mut Problems) {
    if let Some(mode) = mode_of(&paths.cert_path(&spec.name)) {
        if mode != 0o644 {
            problems.push(
                "CERT_MODE",
                &spec.name,
                format!(
                    "{} is mode {mode:04o}, expected 0644",
                    paths.cert_path(&spec.name).display()
                ),
            );
        }
    }
    if let Some(mode) = mode_of(&paths.key_path(&spec.name)) {
        if mode & 0o077 != 0 {
            problems.push(
                "KEY_MODE",
                &spec.name,
                format!(
                    "private key {} is mode {mode:04o}; it must not be readable or writable by group/other (0600)",
                    paths.key_path(&spec.name).display()
                ),
            );
        } else if mode != 0o600 {
            problems.push(
                "KEY_MODE",
                &spec.name,
                format!(
                    "private key {} is mode {mode:04o}, expected 0600",
                    paths.key_path(&spec.name).display()
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pki::catalog::CertificateSpec;
    use crate::pki::issue::{create_ca, issue_leaf, load_ca, CaOptions};
    use crate::pki::revocation::{revoke, RevokeSelector};
    use crate::pki::timeutil::DAY_SECONDS;

    fn temp_paths(tag: &str) -> PkiPaths {
        let dir = std::env::temp_dir().join(format!(
            "pgctl-verify-{}-{}-{tag}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default()
        ));
        PkiPaths::new(dir)
    }

    fn setup(tag: &str) -> (PkiPaths, i64) {
        let paths = temp_paths(tag);
        let now = 1_800_000_000;
        create_ca(&paths, CaOptions::default(), now).expect("ca");
        let ca = load_ca(&paths).expect("ca");
        let mut core = CertificateSpec::new(
            "core-back",
            "core-back.internal",
            CertKind::ServerClient,
            90,
        );
        core.dns_sans = vec!["core-back.internal".to_owned()];
        core.ip_sans = vec!["10.0.0.11".to_owned(), "127.0.0.1".to_owned()];
        core.normalize().expect("spec");
        issue_leaf(&paths, &ca, &core, now, true, 0).expect("core");
        issue_leaf(
            &paths,
            &ca,
            &CertificateSpec::new("admin-back-client", "admin-back", CertKind::Client, 90),
            now,
            true,
            0,
        )
        .expect("edge");
        (paths, now)
    }

    fn specs() -> Vec<CertificateSpec> {
        let mut core = CertificateSpec::new(
            "core-back",
            "core-back.internal",
            CertKind::ServerClient,
            90,
        );
        core.dns_sans = vec!["core-back.internal".to_owned()];
        core.ip_sans = vec!["10.0.0.11".to_owned(), "127.0.0.1".to_owned()];
        core.normalize().expect("spec");
        let mut client =
            CertificateSpec::new("admin-back-client", "admin-back", CertKind::Client, 90);
        client.normalize().expect("spec");
        vec![core, client]
    }

    #[test]
    fn healthy_pki_has_no_problems() {
        let (paths, now) = setup("healthy");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(report.ok, "{:?}", report.problems);
        assert_eq!(report.certificates.len(), 4);
        assert!(report.certificates.iter().all(|row| row.state == "ok"));
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn expiry_windows_and_expired_leaves_fail() {
        let (paths, now) = setup("expiry");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now: now + 70 * DAY_SECONDS,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(!report.ok);
        assert!(
            report
                .problems
                .iter()
                .any(|problem| problem.code == "RENEW"),
            "{:?}",
            report.problems
        );

        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now: now + 100 * DAY_SECONDS,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "EXPIRED"));
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn san_and_cn_drift_fail_with_the_missing_entry() {
        let (paths, now) = setup("san");
        let mut drifted = specs();
        drifted[0].ip_sans.push("10.9.9.9".to_owned());
        drifted[0].normalize().expect("spec");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&drifted),
            },
        )
        .expect("verify");
        assert!(!report.ok);
        let problem = report
            .problems
            .iter()
            .find(|problem| problem.code == "SAN_MISMATCH")
            .expect("san mismatch");
        assert!(
            problem.message.contains("IP:10.9.9.9"),
            "{}",
            problem.message
        );
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn revoked_serial_is_a_problem() {
        let (paths, now) = setup("revoked");
        revoke(&paths, RevokeSelector::Name("admin-back-client"), "", now).expect("revoke");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(!report.ok);
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "REVOKED" && problem.name == "admin-back-client"));
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn a_tampered_certificate_fails_chain_verification() {
        let (paths, now) = setup("tamper");
        let path = paths.cert_path("core-back");
        let mut bytes = std::fs::read(&path).expect("read");
        // Flip a byte inside the base64 body; the PEM still parses as text but the DER is invalid,
        // so the file must be rejected (PARSE) or fail the chain check.
        let marker = b"-----BEGIN CERTIFICATE-----";
        let start = bytes
            .windows(marker.len())
            .position(|window| window == marker)
            .expect("pem");
        let index = start + marker.len() + 10;
        bytes[index] = if bytes[index] == b'A' { b'B' } else { b'A' };
        std::fs::write(&path, bytes).expect("write");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(!report.ok);
        assert!(report
            .problems
            .iter()
            .any(|problem| matches!(problem.code.as_str(), "PARSE" | "CHAIN" | "MISSING")));
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn a_readable_private_key_fails() {
        let (paths, now) = setup("mode");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                paths.key_path("core-back"),
                std::fs::Permissions::from_mode(0o644),
            )
            .expect("chmod");
        }
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        #[cfg(unix)]
        {
            assert!(!report.ok);
            assert!(report
                .problems
                .iter()
                .any(|problem| problem.code == "KEY_MODE"));
        }
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn a_missing_leaf_key_is_reported() {
        let (paths, now) = setup("missing-key");
        std::fs::remove_file(paths.key_path("admin-back-client")).expect("remove key");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(!report.ok);
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "KEY_MISSING" && problem.name == "admin-back-client"));
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn mismatched_leaf_key_is_reported() {
        let (paths, now) = setup("key-mismatch");
        let other = temp_paths("key-mismatch-other");
        create_ca(&other, CaOptions::default(), now).expect("ca");
        let ca = load_ca(&other).expect("ca");
        issue_leaf(
            &other,
            &ca,
            &CertificateSpec::new("admin-back-client", "admin-back", CertKind::Client, 90),
            now,
            true,
            0,
        )
        .expect("leaf");
        std::fs::copy(
            other.key_path("admin-back-client"),
            paths.key_path("admin-back-client"),
        )
        .expect("copy key");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "KEY_MISMATCH" && problem.name == "admin-back-client"));
        let _ = std::fs::remove_dir_all(paths.dir());
        let _ = std::fs::remove_dir_all(other.dir());
    }

    #[test]
    fn extra_certificates_are_chain_checked_even_with_an_expected_catalogue() {
        let (paths, now) = setup("extra-leaf");
        let foreign = temp_paths("extra-leaf-foreign");
        create_ca(&foreign, CaOptions::default(), now).expect("ca");
        let ca = load_ca(&foreign).expect("ca");
        issue_leaf(
            &foreign,
            &ca,
            &CertificateSpec::new("stray", "stray", CertKind::Client, 90),
            now,
            true,
            0,
        )
        .expect("stray");
        std::fs::copy(foreign.cert_path("stray"), paths.cert_path("stray"))
            .expect("copy stray certificate");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(
            report
                .problems
                .iter()
                .any(|problem| problem.code == "CHAIN" && problem.name == "stray"),
            "{:?}",
            report.problems
        );
        let _ = std::fs::remove_dir_all(paths.dir());
        let _ = std::fs::remove_dir_all(foreign.dir());
    }

    #[test]
    fn eku_drift_from_the_catalogue_is_reported() {
        let (paths, now) = setup("eku");
        // The catalogue expects a server leaf while the file on disk is a client leaf.
        let server_spec =
            CertificateSpec::new("admin-back-client", "admin-back", CertKind::Server, 90);
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&[server_spec]),
            },
        )
        .expect("verify");
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "EKU_MISMATCH" && problem.name == "admin-back-client"));
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn the_chain_bundle_must_contain_the_current_ca_pair() {
        let (paths, now) = setup("chain-content");
        let root_only = std::fs::read(paths.root_cert()).expect("root");
        std::fs::write(paths.chain(), root_only).expect("rewrite chain");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "CHAIN_MISMATCH" && problem.name == "ca-chain.crt"));
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn a_crl_from_another_ca_is_rejected_even_when_nothing_is_revoked() {
        let (paths, now) = setup("stale-crl");
        let foreign = temp_paths("stale-crl-foreign");
        create_ca(&foreign, CaOptions::default(), now).expect("ca");
        let ca = load_ca(&foreign).expect("ca");
        issue_leaf(
            &foreign,
            &ca,
            &CertificateSpec::new("other", "other", CertKind::Client, 90),
            now,
            true,
            0,
        )
        .expect("leaf");
        revoke(&foreign, RevokeSelector::Name("other"), "", now).expect("revoke");
        std::fs::copy(foreign.crl(), paths.crl()).expect("copy crl");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "CRL_SIGNATURE"));
        let _ = std::fs::remove_dir_all(paths.dir());
        let _ = std::fs::remove_dir_all(foreign.dir());
    }

    #[test]
    fn an_exported_root_key_is_not_a_problem() {
        let (paths, now) = setup("offline-root-verify");
        std::fs::remove_file(paths.root_key()).expect("remove root key");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(report.ok, "{:?}", report.problems);
        let _ = std::fs::remove_dir_all(paths.dir());
    }

    #[test]
    fn a_missing_certificate_is_reported() {
        let (paths, now) = setup("missing");
        std::fs::remove_file(paths.cert_path("admin-back-client")).expect("remove");
        let report = verify(
            &paths,
            &VerifyOptions {
                within_days: 30,
                now,
                expected: Some(&specs()),
            },
        )
        .expect("verify");
        assert!(report
            .problems
            .iter()
            .any(|problem| problem.code == "MISSING" && problem.name == "admin-back-client"));
        let _ = std::fs::remove_dir_all(paths.dir());
    }
}
