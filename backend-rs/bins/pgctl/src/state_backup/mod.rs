//! Control-host deployment state backup, Google Drive mirror, and pre-deploy restore drills.
//!
//! Covers:
//! - [`bundle`]: deterministic `.tar.zst` packaging, `deploy.hydrated.env` generation,
//!   `bundle-manifest.json`, and `age::scrypt` passphrase encryption/decryption;
//! - [`drill`]: 8-point Google Drive round-trip download & scratch restore verification;
//! - [`gdrive`]: native Rust Google Drive API v3 client (Service Account RS256 + OAuth 2.0);
//! - [`gdrive_auth`]: one-time loopback PKCE OAuth helper for personal Google Drive;
//! - [`server_drill`]: mTLS `backup-daemon-rs` pre-deploy full backup + scratch restore drill.

#![forbid(unsafe_code)]

pub mod bundle;
pub mod drill;
pub mod gdrive;
pub mod gdrive_auth;
pub mod server_drill;

use std::path::{Path, PathBuf};

use pg_deploy_config::{lookup_secret, PgctlConfig};
use serde::{Deserialize, Serialize};

use crate::config_load::LoadedDeployment;
use crate::util;

/// Default local backup directory: `<source_parent>/.pgctl-backups/<deploy_name>`.
#[must_use]
pub fn resolve_local_backup_dir(loaded: &LoadedDeployment) -> PathBuf {
    if let Some(explicit) = loaded
        .config
        .state_backup
        .local_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return util::expand_tilde(Path::new(explicit));
    }
    let base = loaded
        .source_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let safe_name = util::sanitize_component(&loaded.config.deployment.name);
    base.join(".pgctl-backups").join(safe_name)
}

/// Resolve the passphrase from `LoadedDeployment.secrets` (or `PGCTL_STATE_BACKUP_PASSPHRASE`).
pub fn resolve_passphrase(loaded: &LoadedDeployment) -> Result<secrecy::SecretString, String> {
    if let Some(ref_str) = loaded.config.state_backup.passphrase.as_deref() {
        let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
        if let Some(val) = lookup_secret(&loaded.secrets, key) {
            if !val.trim().is_empty() {
                return Ok(secrecy::SecretString::from(val.to_owned()));
            }
        }
    }
    if let Ok(env_val) = std::env::var("PGCTL_STATE_BACKUP_PASSPHRASE") {
        if !env_val.trim().is_empty() {
            return Ok(secrecy::SecretString::from(env_val));
        }
    }
    Err(crate::agent_guard::format_input_required(
        "STATE_BACKUP_PASSPHRASE_REQUIRED",
        "state_backup.passphrase",
        "DEPLOY_STATE_BACKUP_PASSPHRASE is missing from deploy.env / secrets store",
        "DEPLOY_STATE_BACKUP_PASSPHRASE (at least 16 characters) in your 0600 deploy.env",
    ))
}

/// Compute the composite `state_fingerprint_sha256` across `.env`/TOML, secrets, `pki/`, and
/// `known_hosts` (used by `--fast` receipt reuse in non-production).
#[must_use]
pub fn compute_state_fingerprint(loaded: &LoadedDeployment, known_hosts_path: &Path) -> String {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    let config_toml = toml::to_string(&loaded.config).unwrap_or_default();
    hasher.update(b"config\n");
    hasher.update(config_toml.as_bytes());

    hasher.update(b"secrets\n");
    for (k, v) in &loaded.secrets {
        hasher.update(k.as_bytes());
        hasher.update(b"=");
        hasher.update(v.as_bytes());
        hasher.update(b"\n");
    }

    hasher.update(b"pki\n");
    let pki_dir = util::expand_tilde(Path::new(&loaded.config.tls.pki_dir));
    if pki_dir.is_dir() {
        let mut entries: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&pki_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let (Some(name), Ok(sha)) = (
                        p.file_name().and_then(|s| s.to_str()),
                        util::sha256_file(&p),
                    ) {
                        entries.push(format!("{name}:{sha}"));
                    }
                }
            }
        }
        entries.sort();
        for item in entries {
            hasher.update(item.as_bytes());
            hasher.update(b"\n");
        }
    }

    hasher.update(b"known_hosts\n");
    if known_hosts_path.is_file() {
        if let Ok(sha) = util::sha256_file(known_hosts_path) {
            hasher.update(sha.as_bytes());
        }
    }

    util::hex_lower(&hasher.finalize())
}

/// Receipt persisted after a verified control-host backup + Google Drive round-trip drill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateBackupReceipt {
    pub format_version: u32,
    pub bundle_id: String,
    pub deployment_name: String,
    pub environment: String,
    pub drilled_at_unix: u64,
    pub state_fingerprint_sha256: String,
    pub bundle_sha256: String,
    pub size_bytes: u64,
    pub local_bundle_path: String,
    pub gdrive_file_id: String,
    pub gdrive_folder_id: String,
    pub drill_passed: bool,
    pub pki_ca_sha256: Option<String>,
}

/// Check whether an existing `--fast` receipt can be safely reused (non-production only).
#[must_use]
pub fn try_reuse_fast_receipt(
    loaded: &LoadedDeployment,
    current_fingerprint: &str,
    now_unix: u64,
) -> Option<StateBackupReceipt> {
    if loaded.config.is_production() {
        return None;
    }
    let receipt_path = loaded.state_root.join("last-state-backup-receipt.json");
    let text = std::fs::read_to_string(&receipt_path).ok()?;
    let receipt: StateBackupReceipt = serde_json::from_str(&text).ok()?;
    if !receipt.drill_passed || receipt.gdrive_file_id.trim().is_empty() {
        return None;
    }
    if receipt.state_fingerprint_sha256 != current_fingerprint {
        return None;
    }
    let max_age_secs = u64::from(loaded.config.state_backup.fast_reuse_max_age_hours) * 3600;
    if now_unix.saturating_sub(receipt.drilled_at_unix) > max_age_secs {
        return None;
    }
    let local_path = Path::new(&receipt.local_bundle_path);
    if !local_path.is_file() {
        return None;
    }
    let on_disk_sha = util::sha256_file(local_path).ok()?;
    if on_disk_sha != receipt.bundle_sha256 {
        return None;
    }
    Some(receipt)
}

/// Persist the verified receipt atomically (`0600`).
pub fn save_receipt(
    loaded: &LoadedDeployment,
    local_dir: &Path,
    receipt: &StateBackupReceipt,
) -> Result<(), String> {
    let json = util::json_pretty(receipt).map_err(|e| format!("serialize receipt: {e}"))?;
    let local_receipt = local_dir.join(format!("{}.receipt.json", receipt.bundle_id));
    util::write_atomic(&local_receipt, json.as_bytes(), 0o600)
        .map_err(|e| format!("write {}: {e}", local_receipt.display()))?;
    let state_receipt = loaded.state_root.join("last-state-backup-receipt.json");
    util::write_atomic(&state_receipt, json.as_bytes(), 0o600)
        .map_err(|e| format!("write {}: {e}", state_receipt.display()))?;
    Ok(())
}

/// Prune old local `.tar.zst.age` + `.receipt.json` pairs, always keeping at least `keep.max(1)`
/// and never deleting `keep_bundle_id`.
pub fn prune_local_bundles(local_dir: &Path, keep: usize, keep_bundle_id: &str) {
    let keep = keep.max(1);
    let Ok(rd) = std::fs::read_dir(local_dir) else {
        return;
    };
    let mut entries: Vec<(u64, String, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.ends_with(".tar.zst.age") {
            continue;
        }
        let stem = name.trim_end_matches(".tar.zst.age").to_owned();
        if stem == keep_bundle_id {
            continue;
        }
        let mtime = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entries.push((mtime, stem, p));
    }
    // Newest first. `keep - 1` old entries + `keep_bundle_id` == `keep` total.
    entries.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, stem, path) in entries.into_iter().skip(keep.saturating_sub(1)) {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(local_dir.join(format!("{stem}.receipt.json")));
    }
}

/// Extract the critical data keys from a secret map for invariance checks during drills/restores.
#[must_use]
pub fn critical_data_key_names(config: &PgctlConfig) -> Vec<&'static str> {
    let mut keys = Vec::new();
    if config.services.core.enabled {
        keys.push("KMS_MASTER_KEY");
        if config.services.core.kms_master_key_hex.is_some() {
            keys.push("KMS_MASTER_KEY_HEX");
        }
        if config.services.core.kms_keys_json.is_some() {
            keys.push("KMS_KEYS_JSON");
        }
        if config.services.core.session_signing_v2_enabled {
            keys.push("SESSION_SIGNING_ED25519_SEED");
        }
    }
    if config.object_storage_active() {
        if config.object_storage.live_kek.is_some() {
            keys.push("OBJECT_STORAGE_LIVE_KEK_KEYRING");
        }
        if config.object_storage.sandbox_kek.is_some() {
            keys.push("OBJECT_STORAGE_SANDBOX_KEK_KEYRING");
        }
        if config.object_storage.kek.is_some()
            || (config.object_storage.live_kek.is_none()
                && config.object_storage.sandbox_kek.is_none())
        {
            keys.push("OBJECT_STORAGE_KEK_KEYRING");
        }
    }
    if config.backup_active() {
        keys.push("BACKUP_ENCRYPTION_KEY_HEX");
    }
    keys
}
