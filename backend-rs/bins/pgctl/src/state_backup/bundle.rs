//! Deterministic control-host state bundle packing, `age::scrypt` encryption, and safe
//! path-traversal-proof unpacking.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path};
use std::process::Command;

use pg_deploy_config::parse_env_source;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::config_load::LoadedDeployment;
use crate::util;

/// Maximum bundle ciphertext size accepted on download/open (64 MiB).
pub const MAX_BUNDLE_BYTES: usize = 64 * 1024 * 1024;

/// Default scrypt work factor for production/normal runs (~200 ms); tests may pass 10.
pub const DEFAULT_SCRYPT_WORK_FACTOR: u8 = 18;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleFileEntry {
    pub path: String,
    pub mode: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundlePkiSummary {
    pub internal_ca_sha256: Option<String>,
    pub intermediate_ca_sha256: Option<String>,
    pub leaf_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleSecretsInventory {
    pub count: usize,
    pub names: Vec<String>,
    pub canonical_map_sha256: String,
    pub critical_data_key_fingerprints: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleManifest {
    pub format_version: u32,
    pub bundle_id: String,
    pub deployment_name: String,
    pub environment: String,
    pub created_at_unix: u64,
    pub source_filename: String,
    pub is_env_source: bool,
    pub git_commit: String,
    pub git_tag: Option<String>,
    pub git_dirty: bool,
    pub release_id: String,
    pub state_fingerprint_sha256: String,
    pub pki: BundlePkiSummary,
    pub secrets_inventory: BundleSecretsInventory,
    pub ssh_key_hints: Vec<String>,
    pub files: Vec<BundleFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseRef {
    pub git_commit: String,
    pub git_tag: Option<String>,
    pub git_dirty: bool,
    pub release_id: String,
    pub created_at_unix: u64,
}

pub struct SealedBundle {
    pub manifest: BundleManifest,
    pub ciphertext: Zeroizing<Vec<u8>>,
    pub bundle_sha256: String,
}

#[derive(Debug, Clone)]
pub struct BundleBuildOptions {
    pub release_id: String,
    pub git_commit: String,
    pub git_tag: Option<String>,
    pub git_dirty: bool,
    pub scrypt_work_factor: u8,
}

impl Default for BundleBuildOptions {
    fn default() -> Self {
        Self {
            release_id: "local".to_owned(),
            git_commit: "local".to_owned(),
            git_tag: None,
            git_dirty: false,
            scrypt_work_factor: DEFAULT_SCRYPT_WORK_FACTOR,
        }
    }
}

/// Render a self-contained `.env` where `AUTO_GENERATE_MISSING_SECRETS=false` and every resolved
/// secret in `loaded.secrets` is materialized explicitly.
#[must_use]
pub fn render_hydrated_env(original_env_text: &str, loaded: &LoadedDeployment) -> String {
    let existing = parse_env_source(original_env_text);
    let mut lines = Vec::new();
    let mut saw_auto_gen = false;

    for line in original_env_text.lines() {
        let trimmed = line.trim_start();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim() == "AUTO_GENERATE_MISSING_SECRETS" {
                    lines.push("AUTO_GENERATE_MISSING_SECRETS=false".to_owned());
                    saw_auto_gen = true;
                    continue;
                }
            }
        }
        lines.push(line.to_owned());
    }

    if !saw_auto_gen {
        lines.push(String::new());
        lines.push("# Forced false in hydrated recovery bundle".to_owned());
        lines.push("AUTO_GENERATE_MISSING_SECRETS=false".to_owned());
    }

    let mut materialized = Vec::new();
    for (k, v) in &loaded.secrets {
        let upper = k.to_ascii_uppercase();
        let already_present = existing
            .get(&upper)
            .is_some_and(|val| !val.trim().is_empty());
        if !already_present && !v.trim().is_empty() {
            materialized.push((upper, v.clone()));
        }
    }
    if !materialized.is_empty() {
        lines.push(String::new());
        lines.push("# Materialized durable secrets (pgctl state backup)".to_owned());
        for (k, v) in materialized {
            let escaped = v.replace('\\', "\\\\").replace('"', "\\\"");
            lines.push(format!("{k}=\"{escaped}\""));
        }
    }

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Package all control-host deployment state into a deterministic `.tar.zst` and encrypt it with
/// `age::scrypt` using `passphrase`.
pub fn build_and_seal_bundle(
    loaded: &LoadedDeployment,
    known_hosts_path: &Path,
    passphrase: &SecretString,
    opts: &BundleBuildOptions,
) -> Result<SealedBundle, String> {
    let now = util::now_unix();
    let ts = chrono::DateTime::<chrono::Utc>::from_timestamp(now as i64, 0)
        .map(|dt| dt.format("%Y%m%dT%H%M%SZ").to_string())
        .unwrap_or_else(|| now.to_string());
    let deploy_slug = util::sanitize_component(&loaded.config.deployment.name);
    let env_slug = util::sanitize_component(loaded.config.deployment.environment.as_str());
    let commit_slug = util::sanitize_component(&opts.git_commit);
    let bundle_id = format!("{deploy_slug}-{env_slug}-{ts}-{commit_slug}");

    let staging = tempfile::Builder::new()
        .prefix("pgctl-state-stage-")
        .tempdir()
        .map_err(|e| format!("create bundle staging dir: {e}"))?;
    set_dir_mode_0700(staging.path())?;

    let mut files: Vec<BundleFileEntry> = Vec::new();

    // 1. Source `.env` or `pgctl.toml` + `deploy.hydrated.env`.
    let source_dir = staging.path().join("source");
    std::fs::create_dir_all(&source_dir).map_err(|e| format!("create source dir: {e}"))?;
    set_dir_mode_0700(&source_dir)?;
    let source_filename = loaded
        .source_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(if loaded.is_env_source {
            "deploy.env"
        } else {
            "pgctl.toml"
        })
        .to_owned();
    let source_bytes = std::fs::read(&loaded.source_path)
        .map_err(|e| format!("read {}: {e}", loaded.source_path.display()))?;
    stage_bytes(
        staging.path(),
        &format!("source/{source_filename}"),
        &source_bytes,
        0o600,
        &mut files,
    )?;
    if loaded.is_env_source {
        let original_text = String::from_utf8_lossy(&source_bytes);
        let hydrated = render_hydrated_env(&original_text, loaded);
        stage_bytes(
            staging.path(),
            "source/deploy.hydrated.env",
            hydrated.as_bytes(),
            0o600,
            &mut files,
        )?;
    }

    // 2. Internal PKI tree (including internal-ca.key and intermediate-ca.key).
    let pki_dir = util::expand_tilde(Path::new(&loaded.config.tls.pki_dir));
    let mut leaf_count = 0usize;
    let mut internal_ca_sha256 = None;
    let mut intermediate_ca_sha256 = None;
    if pki_dir.is_dir() {
        let staged_pki = staging.path().join("pki");
        std::fs::create_dir_all(&staged_pki).map_err(|e| format!("create staged pki: {e}"))?;
        set_dir_mode_0700(&staged_pki)?;
        let mut pki_files = Vec::new();
        for entry in std::fs::read_dir(&pki_dir).map_err(|e| format!("read pki dir: {e}"))? {
            let entry = entry.map_err(|e| format!("read pki entry: {e}"))?;
            let path = entry.path();
            if path.is_file() {
                if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                    pki_files.push((name.to_owned(), path));
                }
            }
        }
        pki_files.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in pki_files {
            let bytes = std::fs::read(&path)
                .map_err(|e| format!("read pki file {}: {e}", path.display()))?;
            let mode = if name.ends_with(".key") { 0o600 } else { 0o644 };
            let sha = util::sha256_bytes(&bytes);
            if name == "internal-ca.crt" {
                internal_ca_sha256 = Some(sha);
            } else if name == "intermediate-ca.crt" {
                intermediate_ca_sha256 = Some(sha);
            } else if name.ends_with(".crt") && name != "ca-chain.crt" {
                leaf_count += 1;
            }
            stage_bytes(
                staging.path(),
                &format!("pki/{name}"),
                &bytes,
                mode,
                &mut files,
            )?;
        }
    }

    // 3. `.pgctl-state/<name>/` (explicit allowlist: excludes releases/, fast-tmp/, receipts, checkpoints).
    if loaded.state_root.is_dir() {
        let staged_state = staging.path().join("pgctl-state");
        std::fs::create_dir_all(&staged_state).map_err(|e| format!("create staged state: {e}"))?;
        set_dir_mode_0700(&staged_state)?;
        for name in [
            "compiled.pgctl.toml",
            "generated-secrets.env",
            "secrets.env",
            "secrets.age",
            "secrets.agekey",
            "secrets.agepub",
            "testing-server-attestation.key",
            "plan.json",
            "resource-plan.json",
        ] {
            let src = loaded.state_root.join(name);
            if src.is_file() {
                let bytes = std::fs::read(&src)
                    .map_err(|e| format!("read state file {}: {e}", src.display()))?;
                let mode = if name == "secrets.agepub" {
                    0o644
                } else {
                    0o600
                };
                stage_bytes(
                    staging.path(),
                    &format!("pgctl-state/{name}"),
                    &bytes,
                    mode,
                    &mut files,
                )?;
            }
        }
    }

    // 4. `known_hosts` if present.
    if known_hosts_path.is_file() {
        let staged_ssh = staging.path().join("ssh");
        std::fs::create_dir_all(&staged_ssh).map_err(|e| format!("create staged ssh: {e}"))?;
        set_dir_mode_0700(&staged_ssh)?;
        let bytes = std::fs::read(known_hosts_path)
            .map_err(|e| format!("read known_hosts {}: {e}", known_hosts_path.display()))?;
        stage_bytes(staging.path(), "ssh/known_hosts", &bytes, 0o600, &mut files)?;
    }

    // 5. Release lineage metadata.
    let release_dir = staging.path().join("release");
    std::fs::create_dir_all(&release_dir).map_err(|e| format!("create release dir: {e}"))?;
    let release_ref = ReleaseRef {
        git_commit: opts.git_commit.clone(),
        git_tag: opts.git_tag.clone(),
        git_dirty: opts.git_dirty,
        release_id: opts.release_id.clone(),
        created_at_unix: now,
    };
    let release_json =
        util::json_pretty(&release_ref).map_err(|e| format!("serialize release-ref.json: {e}"))?;
    stage_bytes(
        staging.path(),
        "release/release-ref.json",
        release_json.as_bytes(),
        0o644,
        &mut files,
    )?;

    // 6. Build secrets inventory (names & fingerprints only — NEVER values).
    let mut secret_names: Vec<String> = loaded.secrets.keys().cloned().collect();
    secret_names.sort();
    let canonical_secrets_sha = {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        for (k, v) in &loaded.secrets {
            h.update(k.as_bytes());
            h.update(b"=");
            h.update(v.as_bytes());
            h.update(b"\n");
        }
        util::hex_lower(&h.finalize())
    };
    let mut critical_fps = BTreeMap::new();
    for key in super::critical_data_key_names(&loaded.config) {
        if let Some(val) = pg_deploy_config::lookup_secret(&loaded.secrets, key) {
            let fp = util::sha256_bytes(val.as_bytes());
            let short: String = fp.chars().take(16).collect();
            critical_fps.insert(key.to_owned(), format!("sha256:{short}"));
        }
    }

    let ssh_key_hints: Vec<String> = loaded
        .config
        .hosts
        .iter()
        .filter_map(|h| h.ssh_key.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    files.sort_by(|a, b| a.path.cmp(&b.path));

    let manifest = BundleManifest {
        format_version: 1,
        bundle_id: bundle_id.clone(),
        deployment_name: loaded.config.deployment.name.clone(),
        environment: loaded.config.deployment.environment.as_str().to_owned(),
        created_at_unix: now,
        source_filename,
        is_env_source: loaded.is_env_source,
        git_commit: opts.git_commit.clone(),
        git_tag: opts.git_tag.clone(),
        git_dirty: opts.git_dirty,
        release_id: opts.release_id.clone(),
        state_fingerprint_sha256: super::compute_state_fingerprint(loaded, known_hosts_path),
        pki: BundlePkiSummary {
            internal_ca_sha256,
            intermediate_ca_sha256,
            leaf_count,
        },
        secrets_inventory: BundleSecretsInventory {
            count: secret_names.len(),
            names: secret_names,
            canonical_map_sha256: canonical_secrets_sha,
            critical_data_key_fingerprints: critical_fps,
        },
        ssh_key_hints,
        files,
    };
    let manifest_json =
        util::json_pretty(&manifest).map_err(|e| format!("serialize bundle-manifest.json: {e}"))?;
    util::write_atomic(
        &staging.path().join("bundle-manifest.json"),
        manifest_json.as_bytes(),
        0o644,
    )
    .map_err(|e| format!("write bundle-manifest.json: {e}"))?;

    // 7. Create deterministic `.tar.zst` via `tar --zstd` into a temporary file, then age-encrypt.
    let tar_dir = tempfile::Builder::new()
        .prefix("pgctl-state-tar-")
        .tempdir()
        .map_err(|e| format!("create tar temp dir: {e}"))?;
    set_dir_mode_0700(tar_dir.path())?;
    let tar_path = tar_dir.path().join("bundle.tar.zst");

    let tar_out = Command::new("tar")
        .arg("--sort=name")
        .arg("--mtime=@0")
        .arg("--owner=0")
        .arg("--group=0")
        .arg("--numeric-owner")
        .arg("--zstd")
        .arg("-cf")
        .arg(&tar_path)
        .arg("-C")
        .arg(staging.path())
        .arg(".")
        .output()
        .map_err(|e| format!("invoke tar --zstd: {e}"))?;
    if !tar_out.status.success() {
        return Err(format!(
            "tar --zstd failed: {}",
            String::from_utf8_lossy(&tar_out.stderr)
        ));
    }

    let tar_bytes =
        Zeroizing::new(std::fs::read(&tar_path).map_err(|e| format!("read tar.zst: {e}"))?);
    let ciphertext = encrypt_with_passphrase(&tar_bytes, passphrase, opts.scrypt_work_factor)?;
    let bundle_sha256 = util::sha256_bytes(&ciphertext);

    Ok(SealedBundle {
        manifest,
        ciphertext,
        bundle_sha256,
    })
}

/// Encrypt bytes with `age::scrypt::Recipient`.
pub fn encrypt_with_passphrase(
    plaintext: &[u8],
    passphrase: &SecretString,
    work_factor: u8,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut recipient = age::scrypt::Recipient::new(passphrase.clone());
    recipient.set_work_factor(work_factor);
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
            .map_err(|e| format!("create age encryptor: {e}"))?;
    let mut out = Zeroizing::new(Vec::with_capacity(plaintext.len() + 256));
    let mut writer = encryptor
        .wrap_output(&mut *out)
        .map_err(|e| format!("open age encryption stream: {e}"))?;
    writer
        .write_all(plaintext)
        .map_err(|e| format!("write age ciphertext: {e}"))?;
    writer
        .finish()
        .map_err(|e| format!("finish age encryption: {e}"))?;
    Ok(out)
}

/// Decrypt `age::scrypt` ciphertext using `passphrase`.
pub fn decrypt_with_passphrase(
    ciphertext: &[u8],
    passphrase: &SecretString,
) -> Result<Zeroizing<Vec<u8>>, String> {
    if ciphertext.len() > MAX_BUNDLE_BYTES {
        return Err(format!(
            "bundle exceeds maximum allowed size ({} > {} bytes)",
            ciphertext.len(),
            MAX_BUNDLE_BYTES
        ));
    }
    let decryptor =
        age::Decryptor::new(ciphertext).map_err(|e| format!("parse age header: {e}"))?;
    let mut identity = age::scrypt::Identity::new(passphrase.clone());
    identity.set_max_work_factor(22);
    let reader = decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|e| {
            format!("decrypt state bundle (wrong passphrase or tampered ciphertext): {e}")
        })?;
    let mut plaintext = Zeroizing::new(Vec::new());
    reader
        .take((MAX_BUNDLE_BYTES + 1) as u64)
        .read_to_end(&mut plaintext)
        .map_err(|e| format!("read decrypted tar stream: {e}"))?;
    if plaintext.len() > MAX_BUNDLE_BYTES {
        return Err("decrypted bundle exceeds maximum allowed size".to_owned());
    }
    Ok(plaintext)
}

/// Decrypt and safely unpack a `.tar.zst.age` bundle into `dest_dir` (which must already exist
/// with `0700` permissions). Rejects symlinks, hardlinks, `..`, and absolute paths before extract.
pub fn open_and_unpack_bundle(
    ciphertext: &[u8],
    passphrase: &SecretString,
    dest_dir: &Path,
) -> Result<BundleManifest, String> {
    let tar_zst = decrypt_with_passphrase(ciphertext, passphrase)?;
    let tmp = tempfile::Builder::new()
        .prefix("pgctl-state-open-")
        .tempdir()
        .map_err(|e| format!("create temp dir for tar unpack: {e}"))?;
    set_dir_mode_0700(tmp.path())?;
    let tar_path = tmp.path().join("bundle.tar.zst");
    util::write_atomic(&tar_path, &tar_zst, 0o600)
        .map_err(|e| format!("stage decrypted archive: {e}"))?;

    // Inspect archive entries first (`tar --zstd -tvf`) to reject any unsafe entry before unpacking.
    let list_out = Command::new("tar")
        .arg("--zstd")
        .arg("-tvf")
        .arg(&tar_path)
        .output()
        .map_err(|e| format!("inspect tar entries: {e}"))?;
    if !list_out.status.success() {
        return Err(format!(
            "tar --zstd -tvf failed: {}",
            String::from_utf8_lossy(&list_out.stderr)
        ));
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    for line in listing.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first = trimmed.chars().next().unwrap_or('-');
        if matches!(first, 'l' | 'h' | 'b' | 'c' | 'p') {
            return Err(format!("refusing unsafe archive entry type: {trimmed}"));
        }
        if let Some(entry_path) = trimmed.split_whitespace().last() {
            validate_safe_rel_path(entry_path)?;
        }
    }

    let extract_out = Command::new("tar")
        .arg("--zstd")
        .arg("-xf")
        .arg(&tar_path)
        .arg("-C")
        .arg(dest_dir)
        .output()
        .map_err(|e| format!("unpack tar --zstd: {e}"))?;
    if !extract_out.status.success() {
        return Err(format!(
            "tar --zstd -xf failed: {}",
            String::from_utf8_lossy(&extract_out.stderr)
        ));
    }

    let manifest_path = dest_dir.join("bundle-manifest.json");
    let manifest_text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("read unpacked bundle-manifest.json: {e}"))?;
    let manifest: BundleManifest = serde_json::from_str(&manifest_text)
        .map_err(|e| format!("parse bundle-manifest.json: {e}"))?;
    if manifest.format_version != 1 {
        return Err(format!(
            "unsupported bundle format_version {}",
            manifest.format_version
        ));
    }
    Ok(manifest)
}

fn validate_safe_rel_path(raw: &str) -> Result<(), String> {
    let cleaned = raw.trim_start_matches("./");
    if cleaned.is_empty() || cleaned == "." {
        return Ok(());
    }
    if cleaned.starts_with('/') {
        return Err(format!("refusing absolute path in bundle: {raw}"));
    }
    for comp in Path::new(cleaned).components() {
        match comp {
            Component::Normal(_) => {}
            _ => return Err(format!("refusing unsafe path component in bundle: {raw}")),
        }
    }
    Ok(())
}

fn stage_bytes(
    root: &Path,
    rel: &str,
    bytes: &[u8],
    mode: u32,
    files: &mut Vec<BundleFileEntry>,
) -> Result<(), String> {
    let dest = root.join(rel);
    util::write_atomic(&dest, bytes, mode).map_err(|e| format!("stage {rel}: {e}"))?;
    files.push(BundleFileEntry {
        path: rel.to_owned(),
        mode: format!("{mode:04o}"),
        size_bytes: bytes.len() as u64,
        sha256: util::sha256_bytes(bytes),
    });
    Ok(())
}

pub fn set_dir_mode_0700(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("chmod 0700 {}: {e}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;

    #[test]
    fn seal_and_open_round_trip_and_wrong_passphrase_fails() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let env_path = tmp.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "DEPLOY_NAME=test-bundle\nDEPLOY_ENV=development\nDEPLOY_TARGET_HOST=127.0.0.1\nAUTO_GENERATE_MISSING_SECRETS=true\nDEPLOY_STATE_BACKUP_ENABLED=false\n",
        )
        .expect("write env");
        let cli = Cli::try_parse_from(["pgctl", "--env", env_path.to_str().unwrap(), "plan"])
            .expect("cli");
        let loaded = crate::config_load::load_deployment_source(&cli, None, None).expect("load");
        loaded.persist_generated_secrets().expect("persist");
        loaded.materialize_state().expect("materialize");

        let pass = SecretString::from("my-very-strong-test-passphrase-123".to_owned());
        let sealed = build_and_seal_bundle(
            &loaded,
            &tmp.path().join("missing_known_hosts"),
            &pass,
            &BundleBuildOptions {
                scrypt_work_factor: 10,
                ..BundleBuildOptions::default()
            },
        )
        .expect("seal");

        let wrong = SecretString::from("wrong-passphrase-1234567890".to_owned());
        assert!(open_and_unpack_bundle(&sealed.ciphertext, &wrong, tmp.path()).is_err());

        let unpack_dir = tempfile::tempdir().expect("unpack");
        let manifest =
            open_and_unpack_bundle(&sealed.ciphertext, &pass, unpack_dir.path()).expect("open");
        assert_eq!(manifest.deployment_name, "test-bundle");
        assert!(unpack_dir
            .path()
            .join("source/deploy.hydrated.env")
            .is_file());
        let hydrated =
            std::fs::read_to_string(unpack_dir.path().join("source/deploy.hydrated.env"))
                .expect("hydrated");
        assert!(hydrated.contains("AUTO_GENERATE_MISSING_SECRETS=false"));
    }
}
