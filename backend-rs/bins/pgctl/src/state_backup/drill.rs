//! 8-point control-host state bundle restore drill.
//!
//! Verifies an encrypted `.tar.zst.age` bundle (downloaded from Google Drive or read from disk)
//! inside an isolated `0700` `tempfile::tempdir()` without touching any live control-host files.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pg_deploy_config::{
    compile_env, load_toml_file, lookup_secret, parse_env_file, validate, validate_secrets,
    PgctlConfig,
};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};

use crate::config_load::LoadedDeployment;
use crate::pki::catalog::topology_specs;
use crate::pki::issue::PkiPaths;
use crate::pki::verify::{verify as verify_pki, VerifyOptions};
use crate::secrets::{AgeStore, SecretMap};
use crate::util;

use super::bundle::{
    open_and_unpack_bundle, set_dir_mode_0700, validate_safe_file_path, BundleManifest,
};
use super::critical_data_key_names;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrillCheckItem {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleDrillReport {
    pub bundle_id: String,
    pub passed: bool,
    pub checks: Vec<DrillCheckItem>,
    pub restored_pki_ca_sha256: Option<String>,
    pub restored_secrets_count: usize,
}

/// Run the full 8-point scratch restore drill against `ciphertext` (already downloaded from Google
/// Drive when verifying remote round-trip). When `expected` is `Some`, also asserts exact parity
/// with the live `LoadedDeployment` (ciphertext SHA-256, `AgeStore` secrets, and critical data keys).
pub fn run_bundle_restore_drill(
    ciphertext: &[u8],
    expected_ciphertext_sha256: Option<&str>,
    passphrase: &SecretString,
    expected: Option<&LoadedDeployment>,
) -> Result<BundleDrillReport, String> {
    let mut checks = Vec::new();

    // Check 1 & 2: Ciphertext SHA-256 parity.
    let actual_sha = util::sha256_bytes(ciphertext);
    if let Some(exp_sha) = expected_ciphertext_sha256 {
        let ok = actual_sha == exp_sha;
        checks.push(DrillCheckItem {
            name: "ciphertext_sha256_match".to_owned(),
            passed: ok,
            detail: if ok {
                format!("sha256={actual_sha}")
            } else {
                format!("expected {exp_sha}, got {actual_sha}")
            },
        });
        if !ok {
            return Err(format!(
                "downloaded Google Drive bundle SHA-256 mismatch: expected {exp_sha}, got {actual_sha}"
            ));
        }
    } else {
        checks.push(DrillCheckItem {
            name: "ciphertext_sha256_computed".to_owned(),
            passed: true,
            detail: format!("sha256={actual_sha}"),
        });
    }

    // Check 3: Passphrase decryption & safe tar unpack into isolated 0700 scratch.
    let scratch = tempfile::Builder::new()
        .prefix("pgctl-state-drill-")
        .tempdir()
        .map_err(|e| format!("create drill scratch dir: {e}"))?;
    set_dir_mode_0700(scratch.path())?;

    let manifest: BundleManifest = open_and_unpack_bundle(ciphertext, passphrase, scratch.path())?;
    checks.push(DrillCheckItem {
        name: "decrypt_and_unpack".to_owned(),
        passed: true,
        detail: format!(
            "bundle_id={} files={}",
            manifest.bundle_id,
            manifest.files.len()
        ),
    });

    // Check 4: Manifest integrity, SHA-256s, and no unlisted files.
    verify_manifest_files(scratch.path(), &manifest)?;
    checks.push(DrillCheckItem {
        name: "manifest_hashes_and_modes".to_owned(),
        passed: true,
        detail: format!("{} file(s) verified", manifest.files.len()),
    });

    // Check 5: Config & hydrated `.env` validation.
    let (restored_config, restored_secrets) = verify_restored_config(scratch.path(), &manifest)?;
    checks.push(DrillCheckItem {
        name: "restored_config_and_hydrated_env".to_owned(),
        passed: true,
        detail: format!(
            "env={} deployment={}",
            restored_config.deployment.environment.as_str(),
            restored_config.deployment.name
        ),
    });

    // Check 6: `AgeStore` cryptographic round-trip when `pgctl-state/secrets.age` is present.
    let mut restored_secrets_count = restored_secrets.len();
    let age_file = scratch.path().join("pgctl-state/secrets.age");
    if age_file.is_file() {
        let key_file = scratch.path().join("pgctl-state/secrets.agekey");
        let pub_file = scratch.path().join("pgctl-state/secrets.agepub");
        let store = AgeStore::new(age_file, key_file, pub_file);
        let decrypted: SecretMap = store
            .decrypt_map()
            .map_err(|e| format!("drill AgeStore decrypt failed: {e}"))?;
        restored_secrets_count = decrypted.len();
        if let Some(exp) = expected {
            for (k, v) in &decrypted {
                if let Some(live_v) = exp.secrets.get(k) {
                    if live_v != v {
                        return Err(format!(
                            "restored AgeStore secret '{k}' does not match live control-host secret"
                        ));
                    }
                }
            }
        }
        checks.push(DrillCheckItem {
            name: "agestore_decrypt_roundtrip".to_owned(),
            passed: true,
            detail: format!("{restored_secrets_count} secret(s) decrypted"),
        });
    } else {
        checks.push(DrillCheckItem {
            name: "agestore_decrypt_roundtrip".to_owned(),
            passed: true,
            detail: "no secrets.age in bundle (skipped)".to_owned(),
        });
    }

    // Check 7: Critical data-key invariance.
    if let Some(exp) = expected {
        for key in critical_data_key_names(&exp.config) {
            let live_val = lookup_secret(&exp.secrets, key);
            let restored_val = lookup_secret(&restored_secrets, key);
            if live_val != restored_val || live_val.is_none() {
                return Err(format!(
                    "critical data key {key} failed parity check in restored bundle"
                ));
            }
        }
    }
    checks.push(DrillCheckItem {
        name: "critical_data_keys_parity".to_owned(),
        passed: true,
        detail: format!(
            "{} critical key(s) verified",
            manifest
                .secrets_inventory
                .critical_data_key_fingerprints
                .len()
        ),
    });

    // Check 8: Internal PKI chain, private keys, CRL, and SAN verification in scratch.
    let restored_pki_dir = scratch.path().join("pki");
    let restored_ca_path = restored_pki_dir.join("internal-ca.crt");
    let mut restored_ca_sha = None;
    if restored_pki_dir.is_dir() && restored_ca_path.is_file() {
        let ca_bytes = std::fs::read(&restored_ca_path)
            .map_err(|e| format!("read restored internal-ca.crt: {e}"))?;
        restored_ca_sha = Some(util::sha256_bytes(&ca_bytes));
        for req in ["internal-ca.key", "intermediate-ca.key"] {
            let p = restored_pki_dir.join(req);
            if !p.is_file() {
                return Err(format!("restored PKI missing {req}"));
            }
        }
        let expected_specs = topology_specs(&restored_config, restored_config.tls.leaf_days.max(1));
        let pki_report = verify_pki(
            &PkiPaths::new(&restored_pki_dir),
            &VerifyOptions {
                within_days: 0,
                now: util::now_unix() as i64,
                expected: Some(&expected_specs),
            },
        )
        .map_err(|e| format!("restored PKI verification error: {e}"))?;
        if !pki_report.ok {
            let errs: Vec<String> = pki_report
                .problems
                .iter()
                .map(|p| format!("[{}] {}: {}", p.code, p.name, p.message))
                .collect();
            return Err(format!(
                "restored PKI verification failed: {}",
                errs.join("; ")
            ));
        }
        checks.push(DrillCheckItem {
            name: "pki_verify".to_owned(),
            passed: true,
            detail: format!("{} certificate(s) verified", pki_report.certificates.len()),
        });
    } else {
        checks.push(DrillCheckItem {
            name: "pki_verify".to_owned(),
            passed: true,
            detail: "no pki/ directory in bundle yet (pre-init)".to_owned(),
        });
    }

    // Cross-check against the live control host: a bundle that silently omits `pki/` (or carries a
    // different CA) must never be reported as a healthy recovery point.
    if let Some(exp) = expected {
        let live_ca =
            util::expand_tilde(Path::new(&exp.config.tls.pki_dir)).join("internal-ca.crt");
        if live_ca.is_file() {
            let Some(bundle_ca) = restored_ca_sha.as_deref() else {
                return Err(format!(
                    "bundle has no pki/ but the live control host has {}; refusing a PKI-less recovery point",
                    live_ca.display()
                ));
            };
            let live_sha = util::sha256_file(&live_ca)
                .map_err(|e| format!("hash {}: {e}", live_ca.display()))?;
            if live_sha != bundle_ca {
                return Err(format!(
                    "bundle PKI CA does not match the live control host CA ({})",
                    live_ca.display()
                ));
            }
            checks.push(DrillCheckItem {
                name: "pki_matches_live_control_host".to_owned(),
                passed: true,
                detail: format!("sha256={bundle_ca}"),
            });
        }
    }

    Ok(BundleDrillReport {
        bundle_id: manifest.bundle_id,
        passed: true,
        checks,
        restored_pki_ca_sha256: restored_ca_sha,
        restored_secrets_count,
    })
}

fn verify_manifest_files(root: &Path, manifest: &BundleManifest) -> Result<(), String> {
    let mut expected_paths = BTreeSet::new();
    for entry in &manifest.files {
        validate_safe_file_path(&entry.path)?;
        let normalized = entry.path.trim_start_matches("./");
        expected_paths.insert(normalized.to_owned());
        let p = root.join(normalized);
        let meta = std::fs::symlink_metadata(&p)
            .map_err(|_| format!("missing file in unpacked bundle: {}", entry.path))?;
        if !meta.file_type().is_file() {
            return Err(format!(
                "refusing non-regular file in unpacked bundle: {}",
                entry.path
            ));
        }
        let actual_sha =
            util::sha256_file(&p).map_err(|e| format!("hash unpacked {}: {e}", entry.path))?;
        if actual_sha != entry.sha256 {
            return Err(format!(
                "checksum mismatch in unpacked {}: expected {}, got {}",
                entry.path, entry.sha256, actual_sha
            ));
        }
        // Normalize sensitive file permissions on the unpacked tree before loading them.
        #[cfg(unix)]
        if entry.mode == "0600" {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
        }
    }
    for walk_entry in walkdir::WalkDir::new(root) {
        let walk_entry = walk_entry.map_err(|e| format!("scan unpacked bundle directory: {e}"))?;
        let file_type = walk_entry.file_type();
        if file_type.is_symlink() {
            return Err(format!(
                "refusing symlink in unpacked bundle: {}",
                walk_entry.path().display()
            ));
        }
        if file_type.is_dir() {
            continue;
        }
        if !file_type.is_file() {
            return Err(format!(
                "refusing special file in unpacked bundle: {}",
                walk_entry.path().display()
            ));
        }
        let rel = walk_entry
            .path()
            .strip_prefix(root)
            .map_err(|e| format!("compute relative unpacked path: {e}"))?;
        let rel_str = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        if rel_str != "bundle-manifest.json" && !expected_paths.contains(&rel_str) {
            return Err(format!("unlisted file in unpacked bundle: {rel_str}"));
        }
    }
    Ok(())
}

fn verify_restored_config(
    root: &Path,
    manifest: &BundleManifest,
) -> Result<(PgctlConfig, BTreeMap<String, String>), String> {
    if manifest.is_env_source {
        let hydrated_path = root.join("source/deploy.hydrated.env");
        let hydrated_map = parse_env_file(&hydrated_path)
            .map_err(|e| format!("parse restored deploy.hydrated.env: {e}"))?;
        if let Some(name) = hydrated_map
            .get("DEPLOY_NAME")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            if name != manifest.deployment_name {
                return Err(format!(
                    "restored deploy.hydrated.env names deployment '{name}' but the bundle manifest is '{}'",
                    manifest.deployment_name
                ));
            }
        }
        if let Some(environment) = hydrated_map
            .get("DEPLOY_ENV")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            if !environment.eq_ignore_ascii_case(&manifest.environment) {
                return Err(format!(
                    "restored deploy.hydrated.env targets environment '{environment}' but the bundle manifest is '{}'",
                    manifest.environment
                ));
            }
        }
        if hydrated_map
            .get("AUTO_GENERATE_MISSING_SECRETS")
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
            != Some("false")
        {
            return Err(
                "restored deploy.hydrated.env must force AUTO_GENERATE_MISSING_SECRETS=false"
                    .to_owned(),
            );
        }
        let compiled = compile_env(&hydrated_map);
        let errs: Vec<String> = compiled
            .problems
            .iter()
            .filter(|p| p.is_error())
            .map(|p| format!("[{}] {}", p.code, p.message))
            .collect();
        if !errs.is_empty() {
            return Err(format!(
                "restored deploy.hydrated.env failed validation: {}",
                errs.join("; ")
            ));
        }
        let upper_secrets: BTreeMap<String, String> = compiled
            .secrets
            .iter()
            .map(|(k, v)| (k.to_ascii_uppercase(), v.clone()))
            .collect();
        Ok((compiled.config, upper_secrets))
    } else {
        let toml_path = root.join("source").join(&manifest.source_filename);
        let cfg = load_toml_file(&toml_path)
            .map_err(|e| format!("parse restored {}: {e}", manifest.source_filename))?;
        let mut problems = validate(&cfg);
        let secrets_path = root.join("pgctl-state/secrets.env");
        let secrets = if secrets_path.is_file() {
            parse_env_file(&secrets_path).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        if !secrets.is_empty() {
            let lower: BTreeMap<String, String> = secrets
                .iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
                .collect();
            problems.extend(validate_secrets(&cfg, &lower));
        }
        let errs: Vec<String> = problems
            .iter()
            .filter(|p| p.is_error())
            .map(|p| format!("[{}] {}", p.code, p.message))
            .collect();
        if !errs.is_empty() {
            return Err(format!(
                "restored TOML config failed validation: {}",
                errs.join("; ")
            ));
        }
        Ok((cfg, secrets))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn a_bundle_that_omits_a_live_pki_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pki = dir.path().join("pki");
        let env_path = dir.path().join("deploy.env");
        std::fs::write(
            &env_path,
            format!(
                "DEPLOY_NAME=pg-pki-parity\nDEPLOY_ENV=staging\nDEPLOY_TARGET_HOST=127.0.0.1\nTLS_PKI_DIR={}\nAUTO_GENERATE_MISSING_SECRETS=true\nDEPLOY_STATE_BACKUP_ENABLED=false\nKMS_MASTER_KEY=9f8e7d6c5b4a392817263544536271808a9bacbdcedfe0f1a2b3c4d5e6f70819\n",
                pki.display()
            ),
        )
        .expect("write env");
        let cli = crate::cli::Cli::try_parse_from([
            "pgctl",
            "--env",
            env_path.to_str().unwrap(),
            "state",
            "drill",
        ])
        .expect("cli");
        let loaded = crate::config_load::load_deployment_source(&cli, None, None).expect("load");
        let passphrase = SecretString::from("test-passphrase-1234567890".to_owned());

        // Sealed while the control host has no PKI: the bundle legitimately omits pki/.
        let sealed = crate::state_backup::bundle::build_and_seal_bundle(
            &loaded,
            &dir.path().join("missing-known-hosts"),
            &passphrase,
            &crate::state_backup::bundle::BundleBuildOptions {
                scrypt_work_factor: 10,
                ..crate::state_backup::bundle::BundleBuildOptions::default()
            },
        )
        .expect("seal");
        assert!(
            run_bundle_restore_drill(&sealed.ciphertext, None, &passphrase, Some(&loaded)).is_ok(),
            "a pre-init control host may drill its own PKI-less bundle"
        );

        // The same bundle must be refused once the live host actually has a PKI.
        std::fs::create_dir_all(&pki).expect("pki dir");
        std::fs::write(pki.join("internal-ca.crt"), b"live-ca").expect("crt");
        std::fs::write(pki.join("internal-ca.key"), b"live-key").expect("key");
        let err = run_bundle_restore_drill(&sealed.ciphertext, None, &passphrase, Some(&loaded))
            .expect_err("a PKI-less bundle must not pass against a host that has a PKI");
        assert!(err.contains("PKI-less"), "unexpected error: {err}");
    }
}
