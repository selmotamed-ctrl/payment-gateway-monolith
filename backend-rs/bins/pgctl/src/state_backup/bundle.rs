//! Deterministic control-host state bundle packing, `age::scrypt` encryption, and safe
//! path-traversal-proof unpacking.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path};
use std::process::{Command, Stdio};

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

    // Decompress into a 0600 temp file (bounded to MAX_BUNDLE_BYTES) and validate every raw
    // 512-byte tar header before unpacking — never parse whitespace-delimited `tar -tvf` output.
    let raw_tar_path = tmp.path().join("bundle.tar");
    decompress_zstd_bounded(&tar_path, &raw_tar_path, MAX_BUNDLE_BYTES)?;
    validate_tar_file(&raw_tar_path, MAX_BUNDLE_BYTES)?;

    let extract_out = Command::new("tar")
        .arg("--no-same-owner")
        .arg("-xf")
        .arg(&raw_tar_path)
        .arg("-C")
        .arg(dest_dir)
        .output()
        .map_err(|e| format!("unpack validated tar: {e}"))?;
    if !extract_out.status.success() {
        return Err(format!(
            "tar -xf failed: {}",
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
    for entry in &manifest.files {
        validate_safe_file_path(&entry.path)?;
    }
    Ok(manifest)
}

fn decompress_zstd_bounded(src: &Path, dst: &Path, max_bytes: usize) -> Result<(), String> {
    let mut child = Command::new("zstd")
        .arg("-d")
        .arg("-q")
        .arg("-c")
        .arg(src)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn zstd -d: {e}"))?;
    let mut out_opts = std::fs::OpenOptions::new();
    out_opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        out_opts.mode(0o600);
    }
    let mut out_file = out_opts
        .open(dst)
        .map_err(|e| format!("create temp raw tar: {e}"))?;
    let limit = (max_bytes as u64).saturating_add(1);
    let copied = if let Some(mut stdout) = child.stdout.take() {
        std::io::copy(&mut stdout.by_ref().take(limit), &mut out_file)
            .map_err(|e| format!("decompress bundle tar stream: {e}"))?
    } else {
        0
    };
    if copied > max_bytes as u64 {
        let _ = child.kill();
        let _ = child.wait();
        return Err("decompressed bundle tar exceeds maximum allowed size".to_owned());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("wait for zstd -d: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "zstd -d failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    out_file
        .sync_all()
        .map_err(|e| format!("sync temp raw tar: {e}"))?;
    Ok(())
}

/// Validate every tar header directly from the archive bytes using a strict allowlist
/// (regular files and directories only), supporting POSIX ustar `prefix`, PAX extended `path`,
/// and GNU LongName (`L`) headers so whitespace or control chars can never bypass path checks.
fn validate_tar_file(path: &Path, max_total_bytes: usize) -> Result<(), String> {
    const BLOCK: usize = 512;
    const MAX_META_BYTES: u64 = 1024 * 1024;
    let mut file = std::fs::File::open(path).map_err(|e| format!("open raw tar: {e}"))?;
    let mut header = [0u8; BLOCK];
    let mut pax_path: Option<String> = None;
    let mut gnu_long_name: Option<String> = None;
    let mut total_bytes = 0u64;

    loop {
        if !read_exact_or_eof(&mut file, &mut header)? {
            break;
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        verify_tar_checksum(&header)?;
        let size = parse_tar_size(&header[124..136])?;
        let padded = size
            .checked_add((BLOCK as u64 - (size % BLOCK as u64)) % BLOCK as u64)
            .ok_or_else(|| "tar entry size overflow".to_owned())?;
        total_bytes = total_bytes
            .checked_add(BLOCK as u64)
            .and_then(|v| v.checked_add(padded))
            .ok_or_else(|| "tar archive size overflow".to_owned())?;
        if total_bytes > max_total_bytes as u64 {
            return Err("tar archive exceeds maximum allowed size".to_owned());
        }

        let typeflag = header[156];
        match typeflag {
            b'x' | b'g' => {
                if size > MAX_META_BYTES {
                    return Err("PAX header exceeds maximum allowed size".to_owned());
                }
                let mut meta = vec![0u8; size as usize];
                file.read_exact(&mut meta)
                    .map_err(|e| format!("read PAX header: {e}"))?;
                let pad = padded - size;
                if pad > 0 {
                    file.seek(SeekFrom::Current(pad as i64))
                        .map_err(|e| format!("skip PAX padding: {e}"))?;
                }
                if let Some(p) = parse_pax_records(&meta, typeflag == b'g')? {
                    pax_path = Some(p);
                }
            }
            b'L' => {
                if size > 64 * 1024 {
                    return Err("GNU LongName header exceeds maximum allowed size".to_owned());
                }
                let mut meta = vec![0u8; size as usize];
                file.read_exact(&mut meta)
                    .map_err(|e| format!("read GNU LongName header: {e}"))?;
                let pad = padded - size;
                if pad > 0 {
                    file.seek(SeekFrom::Current(pad as i64))
                        .map_err(|e| format!("skip GNU LongName padding: {e}"))?;
                }
                let trimmed = match meta.iter().position(|&b| b == 0) {
                    Some(end) => &meta[..end],
                    None => &meta[..],
                };
                if trimmed.contains(&0) {
                    return Err("refusing NUL byte in GNU LongName path".to_owned());
                }
                let name = std::str::from_utf8(trimmed)
                    .map_err(|_| "non-UTF-8 GNU LongName path in bundle".to_owned())?;
                gnu_long_name = Some(name.to_owned());
            }
            b'0' | b'\0' | b'5' => {
                let entry_path = if let Some(p) = pax_path.take() {
                    gnu_long_name = None;
                    p
                } else if let Some(p) = gnu_long_name.take() {
                    p
                } else {
                    header_entry_path(&header)?
                };
                if typeflag == b'5' {
                    validate_safe_rel_path(&entry_path)?;
                } else {
                    validate_safe_file_path(&entry_path)?;
                }
                if padded > 0 {
                    file.seek(SeekFrom::Current(padded as i64))
                        .map_err(|e| format!("skip tar entry payload: {e}"))?;
                }
            }
            other => {
                return Err(format!(
                    "refusing unsafe archive entry type byte 0x{other:02x}"
                ));
            }
        }
    }
    Ok(())
}

fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> Result<bool, String> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) if filled == 0 => return Ok(false),
            Ok(0) => return Err("truncated tar header in bundle".to_owned()),
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read tar header: {e}")),
        }
    }
    Ok(true)
}

fn verify_tar_checksum(header: &[u8; 512]) -> Result<(), String> {
    let field = &header[148..156];
    let expected = parse_tar_octal(field)?;
    let mut sum = 0u64;
    for (idx, &byte) in header.iter().enumerate() {
        if (148..156).contains(&idx) {
            sum += u64::from(b' ');
        } else {
            sum += u64::from(byte);
        }
    }
    if sum != expected {
        return Err(format!(
            "invalid tar header checksum (expected {expected}, computed {sum})"
        ));
    }
    Ok(())
}

fn parse_tar_octal(field: &[u8]) -> Result<u64, String> {
    let start = field
        .iter()
        .position(|&b| b != b' ' && b != 0)
        .unwrap_or(field.len());
    let rest = &field[start..];
    let end = rest
        .iter()
        .position(|&b| b == 0 || b == b' ')
        .unwrap_or(rest.len());
    let trimmed = &rest[..end];
    if trimmed.is_empty() {
        return Ok(0);
    }
    let text = std::str::from_utf8(trimmed)
        .map_err(|_| "non-UTF-8 octal field in tar header".to_owned())?;
    u64::from_str_radix(text, 8)
        .map_err(|e| format!("invalid octal field '{text}' in tar header: {e}"))
}

fn parse_tar_size(field: &[u8]) -> Result<u64, String> {
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        // GNU base-256 unsigned encoding (positive sizes have bit 6 clear).
        if field[0] & 0x40 != 0 {
            return Err("refusing negative tar entry size".to_owned());
        }
        let mut value = u64::from(field[0] & 0x7f);
        for &byte in &field[1..] {
            value = value
                .checked_shl(8)
                .and_then(|v| v.checked_add(u64::from(byte)))
                .ok_or_else(|| "tar base-256 size overflow".to_owned())?;
        }
        return Ok(value);
    }
    parse_tar_octal(field)
}

fn parse_pax_records(data: &[u8], is_global: bool) -> Result<Option<String>, String> {
    let mut path_override = None;
    let mut pos = 0;
    while pos < data.len() {
        let Some(space_rel) = data[pos..].iter().position(|&b| b == b' ') else {
            return Err("malformed PAX record (missing length separator)".to_owned());
        };
        let len_str = std::str::from_utf8(&data[pos..pos + space_rel])
            .map_err(|_| "malformed PAX record length".to_owned())?;
        let record_len = len_str
            .parse::<usize>()
            .map_err(|_| "invalid PAX record length".to_owned())?;
        if record_len < space_rel + 2 || pos + record_len > data.len() {
            return Err("PAX record length out of bounds".to_owned());
        }
        let body = &data[pos + space_rel + 1..pos + record_len];
        if !body.ends_with(b"\n") {
            return Err("PAX record missing trailing newline".to_owned());
        }
        let kv = &body[..body.len() - 1];
        if let Some(eq) = kv.iter().position(|&b| b == b'=') {
            let key = &kv[..eq];
            let val = &kv[eq + 1..];
            if key == b"linkpath" || key == b"GNU.sparse.name" {
                return Err("refusing forbidden PAX linkpath/sparse override in bundle".to_owned());
            }
            if key == b"path" {
                if is_global {
                    return Err("refusing path override in PAX global header".to_owned());
                }
                if val.contains(&0) {
                    return Err("refusing NUL byte in PAX path".to_owned());
                }
                let text = std::str::from_utf8(val)
                    .map_err(|_| "non-UTF-8 PAX path in bundle".to_owned())?;
                path_override = Some(text.to_owned());
            }
        }
        pos += record_len;
    }
    Ok(path_override)
}

fn cstr_utf8(field: &[u8]) -> Result<&str, String> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end]).map_err(|_| "non-UTF-8 path in tar header".to_owned())
}

fn header_entry_path(header: &[u8; 512]) -> Result<String, String> {
    let name = cstr_utf8(&header[0..100])?;
    let prefix = if &header[257..262] == b"ustar" {
        cstr_utf8(&header[345..500])?
    } else {
        ""
    };
    if prefix.is_empty() {
        Ok(name.to_owned())
    } else {
        Ok(format!("{prefix}/{name}"))
    }
}

pub(super) fn validate_safe_rel_path(raw: &str) -> Result<(), String> {
    if raw.contains('\0') {
        return Err("refusing NUL byte in bundle path".to_owned());
    }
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

pub(super) fn validate_safe_file_path(raw: &str) -> Result<(), String> {
    validate_safe_rel_path(raw)?;
    let cleaned = raw.trim_start_matches("./");
    if cleaned.is_empty() || cleaned == "." {
        return Err(format!("refusing empty/dot file path in bundle: {raw}"));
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

    fn make_tar_header(name: &str, typeflag: u8, size: usize) -> [u8; 512] {
        let mut h = [0u8; 512];
        let nb = name.as_bytes();
        h[..nb.len()].copy_from_slice(nb);
        h[100..107].copy_from_slice(b"0000644");
        h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        h[148..156].copy_from_slice(b"        ");
        h[156] = typeflag;
        h[257..263].copy_from_slice(b"ustar\0");
        let sum: u64 = h.iter().map(|&b| u64::from(b)).sum();
        let chk = format!("{sum:06o}\0 ");
        h[148..156].copy_from_slice(chk.as_bytes());
        h
    }

    #[test]
    fn tar_validator_rejects_traversal_with_spaces_and_special_entries() {
        let tmp = tempfile::tempdir().expect("tempdir");

        // Regular file with safe spaces must be accepted.
        let ok_tar = tmp.path().join("ok.tar");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&make_tar_header("dir/safe name.txt", b'0', 2));
        let mut payload = [0u8; 512];
        payload[..2].copy_from_slice(b"ok");
        bytes.extend_from_slice(&payload);
        bytes.extend_from_slice(&[0u8; 1024]);
        std::fs::write(&ok_tar, &bytes).expect("write ok");
        assert!(validate_tar_file(&ok_tar, MAX_BUNDLE_BYTES).is_ok());

        // Traversal hidden before whitespace must be rejected.
        let slip_tar = tmp.path().join("slip.tar");
        let mut slip = Vec::new();
        slip.extend_from_slice(&make_tar_header("../etc/cron.d/pwn safe", b'0', 0));
        slip.extend_from_slice(&[0u8; 1024]);
        std::fs::write(&slip_tar, &slip).expect("write slip");
        assert!(validate_tar_file(&slip_tar, MAX_BUNDLE_BYTES).is_err());

        // Symlink and hardlink must be rejected.
        for (name, flag) in [("sym.tar", b'2'), ("hard.tar", b'1'), ("fifo.tar", b'6')] {
            let p = tmp.path().join(name);
            let mut buf = Vec::new();
            buf.extend_from_slice(&make_tar_header("a", flag, 0));
            buf.extend_from_slice(&[0u8; 1024]);
            std::fs::write(&p, &buf).expect("write");
            assert!(validate_tar_file(&p, MAX_BUNDLE_BYTES).is_err(), "{name}");
        }
    }
}
