//! Testing-server attestation lifecycle (P4-T02).
//!
//! A testing server is a non-production deployment designated with `deployment.testing_server`
//! (`TESTING_SERVER`). The deploy control host owns an Ed25519 signing key, issues a signed
//! [`pg_provider_policy::SignedTestingServerAttestation`] bound to:
//!
//! - the deployment name (`deployment.name`),
//! - the deployment environment (`deployment.environment`),
//! - a SHA-256 fingerprint of the canonical compiled configuration,
//! - an explicit issuance/expiry window.
//!
//! The token and its public key are delivered to core services through systemd `LoadCredential`
//! (`TESTING_SERVER_ATTESTATION` / `TESTING_SERVER_ATTESTATION_PUBKEY`) and exported as
//! `TESTING_SERVER_ATTESTATION_PATH` / `TESTING_SERVER_ATTESTATION_PUBKEY_PATH`; the local
//! launcher passes them directly in the process environment. Production validation refuses the
//! designation before any key is generated or token signed. The signing key is persisted in the
//! control-host state (`<state_root>/testing-server-attestation.key`, mode 0600) and mirrored in
//! the secret map; replacing/removing it (or calling [`rotate`]) rotates the key and key id.
//!
//! This module is pure apart from the key file; it never prints a key or token value.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use ed25519_dalek::{SigningKey, VerifyingKey};
use pg_deploy_config::PgctlConfig;
use pg_provider_policy::{
    sign_testing_server_attestation, validate_testing_server_designation,
    SignedTestingServerAttestation, TestingServerAttestationClaims,
    TESTING_SERVER_PRODUCTION_FORBIDDEN,
};

use crate::secrets::SecretMap;
use crate::util;

/// Secret-store name for the Ed25519 seed (32 bytes, lowercase hex).
pub const SIGNING_KEY_SECRET: &str = "TESTING_SERVER_ATTESTATION_SIGNING_KEY";
/// Secret-store name for the signed attestation JSON (derived on each deploy).
pub const ATTESTATION_SECRET: &str = "TESTING_SERVER_ATTESTATION";
/// Secret-store name for the Ed25519 public key (32 bytes, lowercase hex).
pub const PUBKEY_SECRET: &str = "TESTING_SERVER_ATTESTATION_PUBKEY";
/// Optional explicit key id override; derived from the public key when absent.
pub const KEY_ID_SECRET: &str = "TESTING_SERVER_ATTESTATION_KEY_ID";
/// JSON keyring `{key_id: pubkey_hex}` delivered to core for rotation-overlap verification.
pub const PUBKEYS_SECRET: &str = "TESTING_SERVER_ATTESTATION_PUBKEYS";
/// Comma-separated allowed key ids delivered to core (rotation overlap allowlist).
pub const KEY_IDS_SECRET: &str = "TESTING_SERVER_ATTESTATION_KEY_IDS";
/// Previous public keys retained while a rotated token overlap window is active.
pub const PREVIOUS_PUBKEYS_SECRET: &str = "TESTING_SERVER_ATTESTATION_PREVIOUS_PUBKEYS";
/// Rotation timestamps (`{key_id: unix_seconds}`) used to retire overlap keys after the window.
pub const ROTATED_AT_SECRET: &str = "TESTING_SERVER_ATTESTATION_PREVIOUS_PUBKEYS_ROTATED_AT";
/// Rotation-overlap lifetime for retired public keys (7 days).
pub const ROTATION_OVERLAP_SECONDS: i64 = 7 * 24 * 60 * 60;
/// Persistent control-host signing key file under the deployment state root.
pub const SIGNING_KEY_FILE: &str = "testing-server-attestation.key";
/// Default attestation lifetime (90 days); every deploy issues a fresh token.
pub const DEFAULT_TTL_SECONDS: i64 = 90 * 24 * 60 * 60;

/// A freshly prepared testing-server attestation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedAttestation {
    /// Signed envelope JSON (the `TESTING_SERVER_ATTESTATION` value).
    pub token_json: String,
    /// Lowercase hex Ed25519 public key (the `TESTING_SERVER_ATTESTATION_PUBKEY` value).
    pub public_key_hex: String,
    /// Signing key identifier recorded in the envelope.
    pub key_id: String,
    /// Signed claims (for diagnostics/tests).
    pub claims: TestingServerAttestationClaims,
}

/// Path of the persistent signing key file under a deployment state root.
#[must_use]
pub fn signing_key_path(state_root: &Path) -> PathBuf {
    state_root.join(SIGNING_KEY_FILE)
}

/// Generate a new random 32-byte Ed25519 signing seed as lowercase hex.
#[must_use]
pub fn generate_signing_key_hex() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Derive the stable key id of a verifying key (`att-v1-<first 8 bytes hex>`).
#[must_use]
pub fn key_id_for(verifying_key: &VerifyingKey) -> String {
    let bytes = verifying_key.to_bytes();
    format!("att-v1-{}", hex::encode(&bytes[..8]))
}

/// Parse a 32-byte lowercase/uppercase hex seed into a signing key.
pub fn parse_signing_key_hex(value: &str) -> Result<SigningKey, String> {
    let bytes = hex::decode(value.trim()).map_err(|_| {
        "testing-server attestation signing key must be 64 hex characters".to_owned()
    })?;
    if bytes.len() != 32 {
        return Err(
            "testing-server attestation signing key must be exactly 32 bytes (64 hex characters)"
                .to_owned(),
        );
    }
    let mut array = [0u8; 32];
    array.copy_from_slice(&bytes);
    Ok(SigningKey::from_bytes(&array))
}

/// Parse a 32-byte hex public key.
#[cfg(test)]
fn parse_verifying_key_hex(value: &str) -> Result<VerifyingKey, String> {
    let bytes = hex::decode(value.trim()).map_err(|_| {
        "testing-server attestation public key must be 64 hex characters".to_owned()
    })?;
    if bytes.len() != 32 {
        return Err(
            "testing-server attestation public key must be exactly 32 bytes (64 hex characters)"
                .to_owned(),
        );
    }
    let mut array = [0u8; 32];
    array.copy_from_slice(&bytes);
    VerifyingKey::from_bytes(&array).map_err(|_| {
        "testing-server attestation public key is not a valid Ed25519 point".to_owned()
    })
}

fn secret_value<'a>(secrets: &'a SecretMap, name: &str) -> Option<&'a str> {
    secrets
        .get(&name.to_ascii_uppercase())
        .or_else(|| secrets.get(name))
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn insert_secret(secrets: &mut SecretMap, name: &str, value: impl Into<String>) {
    let upper = name.to_ascii_uppercase();
    secrets.remove(name);
    secrets.insert(upper, value.into());
}

fn remove_secret(secrets: &mut SecretMap, name: &str) {
    secrets.remove(&name.to_ascii_uppercase());
    secrets.remove(name);
}

/// Read the persisted key seed from `<state_root>/testing-server-attestation.key`, if present.
pub fn read_signing_key_file(state_root: &Path) -> Result<Option<String>, String> {
    let path = signing_key_path(state_root);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Err(format!(
                    "{} is empty; remove it to regenerate a testing-server attestation key",
                    path.display()
                ));
            }
            Ok(Some(trimmed.to_owned()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

fn write_signing_key_file(state_root: &Path, seed_hex: &str) -> Result<(), String> {
    std::fs::create_dir_all(state_root)
        .map_err(|error| format!("cannot create {}: {error}", state_root.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(state_root, std::fs::Permissions::from_mode(0o700));
    }
    let path = signing_key_path(state_root);
    util::write_atomic(&path, seed_hex.as_bytes(), 0o600)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Compute the canonical configuration fingerprint bound into the attestation.
pub fn config_fingerprint(config: &PgctlConfig) -> Result<String, String> {
    pg_deploy_config::config_fingerprint(config)
}

/// Resolve or generate the deployment's Ed25519 signing key.
///
/// Precedence: explicit secret-store value, persisted state key file, freshly generated key
/// (persisted to the state root with mode 0600). Production is refused before any generation.
pub fn ensure_signing_key(
    config: &PgctlConfig,
    state_root: &Path,
    secrets: &mut SecretMap,
) -> Result<(SigningKey, String), String> {
    let environment = pg_deploy_config::provider_environment(config.deployment.environment);
    validate_testing_server_designation(environment, config.testing_server_designated())
        .map_err(|denial| format!("{}: {}", denial.code, denial.message))?;
    if config.is_production() {
        return Err(format!(
            "{TESTING_SERVER_PRODUCTION_FORBIDDEN}: testing-server attestation keys cannot be generated for production"
        ));
    }
    let (seed_hex, persisted) = if let Some(value) = secret_value(secrets, SIGNING_KEY_SECRET) {
        (value.to_owned(), false)
    } else if let Some(value) = read_signing_key_file(state_root)? {
        (value, false)
    } else {
        (generate_signing_key_hex(), true)
    };
    let signing_key = parse_signing_key_hex(&seed_hex)?;
    if persisted {
        write_signing_key_file(state_root, &seed_hex)?;
    }
    insert_secret(secrets, SIGNING_KEY_SECRET, seed_hex);
    let key_id = secret_value(secrets, KEY_ID_SECRET)
        .filter(|value| valid_key_id(value))
        .map(str::to_owned)
        .unwrap_or_else(|| key_id_for(&signing_key.verifying_key()));
    Ok((signing_key, key_id))
}

fn valid_key_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

/// Prepare attestation secrets for a load/edit cycle.
///
/// Returns `Ok(None)` when `config` is not an effective testing server (and removes any stale
/// derived attestation entries from the secret map). Production is rejected before key
/// generation. For a testing server it ensures the signing key, issues a fresh signed token for
/// `now` (Unix seconds) and inserts `TESTING_SERVER_ATTESTATION` and
/// `TESTING_SERVER_ATTESTATION_PUBKEY` into `secrets`.
pub fn prepare(
    config: &PgctlConfig,
    state_root: &Path,
    secrets: &mut SecretMap,
    now: i64,
) -> Result<Option<PreparedAttestation>, String> {
    if !config.testing_server_designated() {
        remove_secret(secrets, ATTESTATION_SECRET);
        remove_secret(secrets, PUBKEY_SECRET);
        remove_secret(secrets, KEY_ID_SECRET);
        remove_secret(secrets, PUBKEYS_SECRET);
        remove_secret(secrets, KEY_IDS_SECRET);
        remove_secret(secrets, ROTATED_AT_SECRET);
        return Ok(None);
    }
    let environment = pg_deploy_config::provider_environment(config.deployment.environment);
    validate_testing_server_designation(environment, true)
        .map_err(|denial| format!("{}: {}", denial.code, denial.message))?;
    if config.is_production() {
        return Err(format!(
            "{TESTING_SERVER_PRODUCTION_FORBIDDEN}: refusing to generate a testing-server attestation for production"
        ));
    }
    let (signing_key, key_id) = ensure_signing_key(config, state_root, secrets)?;
    let verifying_key = signing_key.verifying_key();
    let public_key_hex = hex::encode(verifying_key.to_bytes());
    let fingerprint = config_fingerprint(config)?;
    let claims = TestingServerAttestationClaims::new(
        config.deployment.name.clone(),
        environment,
        now,
        now.saturating_add(DEFAULT_TTL_SECONDS),
        fingerprint,
    )
    .map_err(|denial| format!("{}: {}", denial.code, denial.message))?;
    let signed: SignedTestingServerAttestation =
        sign_testing_server_attestation(&claims, &signing_key, key_id.clone())
            .map_err(|denial| format!("{}: {}", denial.code, denial.message))?;
    let token_json = signed.to_json();
    insert_secret(secrets, ATTESTATION_SECRET, token_json.clone());
    insert_secret(secrets, PUBKEY_SECRET, public_key_hex.clone());
    insert_secret(secrets, KEY_ID_SECRET, key_id.clone());
    // Key-rotation overlap metadata: keep previously rotated public keys in the allowlisted
    // keyring while the explicit overlap secret is present, and always include the current key.
    let mut keyring: std::collections::BTreeMap<String, String> =
        secret_value(secrets, PREVIOUS_PUBKEYS_SECRET)
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
    let mut rotated_at: std::collections::BTreeMap<String, i64> =
        secret_value(secrets, ROTATED_AT_SECRET)
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
    // Retire overlap keys older than the bounded rotation window (POL-03): a rotated key
    // remains accepted only while rolling replicas may still hold a token signed by it.
    let expired_ids: Vec<String> = keyring
        .keys()
        .filter(|id| {
            rotated_at
                .get(*id)
                .is_none_or(|rotated| now.saturating_sub(*rotated) > ROTATION_OVERLAP_SECONDS)
        })
        .cloned()
        .collect();
    for id in expired_ids {
        keyring.remove(&id);
        rotated_at.remove(&id);
    }
    rotated_at.retain(|id, _| keyring.contains_key(id));
    keyring.insert(key_id.clone(), public_key_hex.clone());
    let allowed: Vec<String> = keyring.keys().cloned().collect();
    if let Ok(json) = serde_json::to_string(&keyring) {
        insert_secret(secrets, PREVIOUS_PUBKEYS_SECRET, json.clone());
        insert_secret(secrets, PUBKEYS_SECRET, json);
    }
    if let Ok(json) = serde_json::to_string(&rotated_at) {
        insert_secret(secrets, ROTATED_AT_SECRET, json);
    }
    insert_secret(secrets, KEY_IDS_SECRET, allowed.join(","));
    Ok(Some(PreparedAttestation {
        token_json,
        public_key_hex,
        key_id,
        claims,
    }))
}

/// Rotate the testing-server signing key: remove the state key file and stored seed, then issue
/// a fresh attestation with a new key id. Refused for production/non-testing configurations.
#[allow(dead_code)]
pub fn rotate(
    config: &PgctlConfig,
    state_root: &Path,
    secrets: &mut SecretMap,
    now: i64,
) -> Result<Option<PreparedAttestation>, String> {
    if !config.testing_server_designated() {
        remove_secret(secrets, ATTESTATION_SECRET);
        remove_secret(secrets, PUBKEY_SECRET);
        remove_secret(secrets, KEY_ID_SECRET);
        remove_secret(secrets, PUBKEYS_SECRET);
        remove_secret(secrets, KEY_IDS_SECRET);
        remove_secret(secrets, ROTATED_AT_SECRET);
        return Ok(None);
    }
    let environment = pg_deploy_config::provider_environment(config.deployment.environment);
    validate_testing_server_designation(environment, true)
        .map_err(|denial| format!("{}: {}", denial.code, denial.message))?;
    if config.is_production() {
        return Err(format!(
            "{TESTING_SERVER_PRODUCTION_FORBIDDEN}: refusing to rotate a testing-server attestation key for production"
        ));
    }
    // Preserve the current public key in the overlap metadata so a token issued just before
    // rotation remains verifiable while the allowlist still names its key id.
    if let (Some(old_key_id), Some(old_pubkey)) = (
        secret_value(secrets, KEY_ID_SECRET).map(str::to_owned),
        secret_value(secrets, PUBKEY_SECRET).map(str::to_owned),
    ) {
        let mut previous: std::collections::BTreeMap<String, String> =
            secret_value(secrets, PREVIOUS_PUBKEYS_SECRET)
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or_default();
        let mut rotated_at: std::collections::BTreeMap<String, i64> =
            secret_value(secrets, ROTATED_AT_SECRET)
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or_default();
        // Prune already-expired overlap keys before recording the newly rotated key.
        let expired_ids: Vec<String> = previous
            .keys()
            .filter(|id| {
                rotated_at
                    .get(*id)
                    .is_none_or(|rotated| now.saturating_sub(*rotated) > ROTATION_OVERLAP_SECONDS)
            })
            .cloned()
            .collect();
        for id in expired_ids {
            previous.remove(&id);
            rotated_at.remove(&id);
        }
        previous.insert(old_key_id.clone(), old_pubkey);
        rotated_at.insert(old_key_id, now);
        // Bound the overlap set to the current key + the three most recent rotated keys.
        while previous.len() > 3 {
            if let Some(first) = previous.keys().next().cloned() {
                previous.remove(&first);
                rotated_at.remove(&first);
            } else {
                break;
            }
        }
        rotated_at.retain(|id, _| previous.contains_key(id));
        if let Ok(json) = serde_json::to_string(&previous) {
            insert_secret(secrets, PREVIOUS_PUBKEYS_SECRET, json);
        }
        if let Ok(json) = serde_json::to_string(&rotated_at) {
            insert_secret(secrets, ROTATED_AT_SECRET, json);
        }
    }
    remove_secret(secrets, SIGNING_KEY_SECRET);
    remove_secret(secrets, KEY_ID_SECRET);
    remove_secret(secrets, PUBKEYS_SECRET);
    remove_secret(secrets, KEY_IDS_SECRET);
    let path = signing_key_path(state_root);
    if path.exists() {
        std::fs::remove_file(&path)
            .map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
    }
    prepare(config, state_root, secrets, now)
}

/// Prepare attestation material for a loaded deployment (used by orchestration and service
/// install before state materialization/credential resolution).
pub fn prepare_loaded(
    loaded: &mut crate::config_load::LoadedDeployment,
    now: i64,
) -> Result<Option<PreparedAttestation>, String> {
    prepare(&loaded.config, &loaded.state_root, &mut loaded.secrets, now)
}

/// Verify a rendered attestation token against a rendered public key using the shared policy
/// crate. Primarily used by tests and diagnostics; core-rs verifies the same contract at boot.
#[cfg(test)]
pub fn verify_rendered(
    token_json: &str,
    public_key_hex: &str,
    config: &PgctlConfig,
    now: i64,
) -> Result<TestingServerAttestationClaims, String> {
    let verifying_key = parse_verifying_key_hex(public_key_hex)?;
    let environment: pg_provider_policy::DeploymentEnvironment =
        pg_deploy_config::provider_environment(config.deployment.environment);
    let claims = pg_provider_policy::verify_testing_server_attestation(
        token_json,
        &verifying_key,
        &config.deployment.name,
        environment,
        now,
    )
    .map_err(|denial| format!("{}: {}", denial.code, denial.message))?;
    let expected_fingerprint = config_fingerprint(config)?;
    if claims.config_fingerprint != expected_fingerprint {
        return Err(
            "TESTING_SERVER_ATTESTATION_INVALID: testing-server attestation rejected: configuration fingerprint mismatch"
                .to_owned(),
        );
    }
    Ok(claims)
}

/// Shortcut for tests: the provider classification allowed for a policy context (ensures the
/// policy crate is exercised with the same context the deploy validation uses).
#[cfg(test)]
fn testing_live_allows_emulated(config: &PgctlConfig) -> bool {
    let context =
        pg_deploy_config::policy_context(config, pg_provider_policy::ExecutionPlane::Live);
    pg_provider_policy::validate_provider_classification(
        &context,
        pg_provider_policy::ProviderSource::EmulatedFakeRails,
        pg_provider_policy::ProviderEnvironment::Emulator,
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::Environment;
    use pg_provider_policy::DeploymentEnvironment;

    fn testing_config(environment: Environment) -> PgctlConfig {
        let mut config = PgctlConfig::new(environment);
        config.deployment.name = "test-server-1".to_owned();
        config.deployment.testing_server = true;
        config
    }

    #[test]
    fn prepares_a_signed_attestation_and_persists_the_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = testing_config(Environment::Test);
        let mut secrets = SecretMap::new();
        let prepared = prepare(&config, dir.path(), &mut secrets, 1_000)
            .expect("prepare")
            .expect("testing server");
        assert!(prepared.key_id.starts_with("att-v1-"));
        assert_eq!(prepared.claims.deployment_name, "test-server-1");
        assert_eq!(prepared.claims.environment, DeploymentEnvironment::Test);
        assert_eq!(prepared.claims.issued_at, 1_000);
        assert_eq!(prepared.claims.expires_at, 1_000 + DEFAULT_TTL_SECONDS);
        assert!(!prepared.claims.config_fingerprint.is_empty());
        assert_eq!(
            secret_value(&secrets, ATTESTATION_SECRET),
            Some(prepared.token_json.as_str())
        );
        assert_eq!(
            secret_value(&secrets, PUBKEY_SECRET),
            Some(prepared.public_key_hex.as_str())
        );
        assert!(signing_key_path(dir.path()).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(signing_key_path(dir.path()))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let verified = verify_rendered(
            &prepared.token_json,
            &prepared.public_key_hex,
            &config,
            1_500,
        )
        .expect("verified");
        assert_eq!(verified, prepared.claims);
    }

    #[test]
    fn tamper_wrong_binding_and_expiry_are_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = testing_config(Environment::Test);
        let mut secrets = SecretMap::new();
        let prepared = prepare(&config, dir.path(), &mut secrets, 1_000)
            .expect("prepare")
            .expect("testing server");
        let tampered = prepared.token_json.replace("test-server-1", "other-server");
        assert!(verify_rendered(&tampered, &prepared.public_key_hex, &config, 1_500).is_err());
        let mut other = config.clone();
        other.deployment.name = "other-server".to_owned();
        assert!(verify_rendered(
            &prepared.token_json,
            &prepared.public_key_hex,
            &other,
            1_500
        )
        .is_err());
        let mut staging = config.clone();
        staging.deployment.environment = Environment::Staging;
        assert!(verify_rendered(
            &prepared.token_json,
            &prepared.public_key_hex,
            &staging,
            1_500
        )
        .is_err());
        assert!(verify_rendered(
            &prepared.token_json,
            &prepared.public_key_hex,
            &config,
            prepared.claims.expires_at
        )
        .is_err());
        let wrong_pubkey = hex::encode([9u8; 32]);
        assert!(verify_rendered(&prepared.token_json, &wrong_pubkey, &config, 1_500).is_err());
    }

    #[test]
    fn production_refuses_before_generating_or_signing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = PgctlConfig::new(Environment::Production);
        config.deployment.testing_server = true;
        let mut secrets = SecretMap::new();
        let error = prepare(&config, dir.path(), &mut secrets, 1_000)
            .expect_err("production must be refused");
        assert!(
            error.contains(TESTING_SERVER_PRODUCTION_FORBIDDEN),
            "{error}"
        );
        assert!(!signing_key_path(dir.path()).exists());
        assert!(secrets.is_empty());
        assert!(rotate(&config, dir.path(), &mut secrets, 1_000).is_err());
    }

    #[test]
    fn non_testing_server_renders_nothing_and_clears_stale_derived_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = PgctlConfig::new(Environment::Development);
        let mut secrets = SecretMap::new();
        insert_secret(&mut secrets, ATTESTATION_SECRET, "stale");
        insert_secret(&mut secrets, PUBKEY_SECRET, "stale");
        assert!(prepare(&config, dir.path(), &mut secrets, 1_000)
            .expect("non-testing")
            .is_none());
        assert!(!secrets.contains_key(ATTESTATION_SECRET));
        assert!(!secrets.contains_key(PUBKEY_SECRET));
        assert!(!signing_key_path(dir.path()).exists());
    }

    #[test]
    fn key_is_reused_from_state_and_rotation_changes_key_id_and_pubkey() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = testing_config(Environment::Development);
        let mut first_secrets = SecretMap::new();
        let first = prepare(&config, dir.path(), &mut first_secrets, 1_000)
            .expect("prepare")
            .expect("testing server");
        // A fresh secret map still loads the persisted state key file.
        let mut second_secrets = SecretMap::new();
        let second = prepare(&config, dir.path(), &mut second_secrets, 2_000)
            .expect("prepare")
            .expect("testing server");
        assert_eq!(first.public_key_hex, second.public_key_hex);
        assert_eq!(first.key_id, second.key_id);
        assert_ne!(first.token_json, second.token_json);

        let mut rotated_secrets = second_secrets;
        let rotated = rotate(&config, dir.path(), &mut rotated_secrets, 3_000)
            .expect("rotate")
            .expect("testing server");
        assert_ne!(rotated.public_key_hex, first.public_key_hex);
        assert_ne!(rotated.key_id, first.key_id);
        // The old token no longer verifies against the rotated public key.
        assert!(
            verify_rendered(&first.token_json, &rotated.public_key_hex, &config, 3_500).is_err()
        );
        assert!(
            verify_rendered(&rotated.token_json, &rotated.public_key_hex, &config, 3_500).is_ok()
        );
    }

    #[test]
    fn rotation_keeps_previous_key_in_the_overlap_keyring() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = testing_config(Environment::Test);
        let mut secrets = SecretMap::new();
        let first = prepare(&config, dir.path(), &mut secrets, 1_000)
            .expect("prepare")
            .expect("testing server");
        let rotated = rotate(&config, dir.path(), &mut secrets, 2_000)
            .expect("rotate")
            .expect("testing server");
        assert_ne!(first.key_id, rotated.key_id);
        let pubkeys = secret_value(&secrets, PUBKEYS_SECRET).expect("overlap keyring");
        let keyring: std::collections::BTreeMap<String, String> =
            serde_json::from_str(pubkeys).expect("keyring json");
        assert_eq!(
            keyring.get(&first.key_id).map(String::as_str),
            Some(first.public_key_hex.as_str())
        );
        assert_eq!(
            keyring.get(&rotated.key_id).map(String::as_str),
            Some(rotated.public_key_hex.as_str())
        );
        let allowed = secret_value(&secrets, KEY_IDS_SECRET).expect("allowed key ids");
        assert!(allowed.split(',').any(|id| id == first.key_id));
        assert!(allowed.split(',').any(|id| id == rotated.key_id));
        assert_eq!(
            secret_value(&secrets, ATTESTATION_SECRET),
            Some(rotated.token_json.as_str())
        );
    }

    #[test]
    fn rotation_overlap_keys_retire_after_the_window() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = testing_config(Environment::Test);
        let mut secrets = SecretMap::new();
        let first = prepare(&config, dir.path(), &mut secrets, 1_000)
            .expect("prepare")
            .expect("testing server");
        let rotated = rotate(&config, dir.path(), &mut secrets, 2_000)
            .expect("rotate")
            .expect("testing server");
        // Within the window the previous key remains in the keyring and allowlist.
        let prepare_within = prepare(
            &config,
            dir.path(),
            &mut secrets,
            2_000 + ROTATION_OVERLAP_SECONDS,
        )
        .expect("prepare within window")
        .expect("testing server");
        let keyring: std::collections::BTreeMap<String, String> =
            serde_json::from_str(secret_value(&secrets, PUBKEYS_SECRET).expect("keyring"))
                .expect("keyring json");
        assert!(keyring.contains_key(&first.key_id));
        assert!(keyring.contains_key(&rotated.key_id));
        let allowed = secret_value(&secrets, KEY_IDS_SECRET).expect("allowed");
        assert!(allowed.split(',').any(|id| id == first.key_id));
        assert_eq!(prepare_within.key_id, rotated.key_id);
        // Past the overlap window the retired key is pruned from the keyring and allowlist.
        prepare(
            &config,
            dir.path(),
            &mut secrets,
            2_001 + ROTATION_OVERLAP_SECONDS,
        )
        .expect("prepare after window")
        .expect("testing server");
        let keyring: std::collections::BTreeMap<String, String> =
            serde_json::from_str(secret_value(&secrets, PUBKEYS_SECRET).expect("keyring"))
                .expect("keyring json");
        assert!(!keyring.contains_key(&first.key_id));
        assert!(keyring.contains_key(&rotated.key_id));
        let allowed = secret_value(&secrets, KEY_IDS_SECRET).expect("allowed");
        assert!(!allowed.split(',').any(|id| id == first.key_id));
        assert!(allowed.split(',').any(|id| id == rotated.key_id));
    }

    #[test]
    fn config_fingerprint_changes_with_deployment_configuration() {
        let base = testing_config(Environment::Development);
        let first = config_fingerprint(&base).expect("fingerprint");
        assert_eq!(first.len(), 64);
        assert_eq!(first, config_fingerprint(&base).expect("stable"));
        let mut changed = base.clone();
        changed.deployment.name = "renamed".to_owned();
        assert_ne!(first, config_fingerprint(&changed).expect("fingerprint"));
        // A token issued for one configuration must not verify against a changed one.
        let dir = tempfile::tempdir().expect("tempdir");
        let mut secrets = SecretMap::new();
        let prepared = prepare(&base, dir.path(), &mut secrets, 1_000)
            .expect("prepare")
            .expect("testing server");
        let mut modified = base.clone();
        modified.deployment.keep_releases = 9;
        assert!(verify_rendered(
            &prepared.token_json,
            &prepared.public_key_hex,
            &modified,
            1_500
        )
        .is_err());
    }

    #[test]
    fn testing_live_policy_allows_emulated_only_with_testing_server() {
        assert!(testing_live_allows_emulated(&testing_config(
            Environment::Development
        )));
        assert!(!testing_live_allows_emulated(&PgctlConfig::new(
            Environment::Development
        )));
        assert!(!testing_live_allows_emulated(&PgctlConfig::new(
            Environment::Production
        )));
    }
}
