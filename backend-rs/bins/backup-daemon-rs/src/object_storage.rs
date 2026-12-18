//! Object & asset storage backup parity — plane-scoped (D-27).
//!
//! Every execution plane (`LIVE`, `SANDBOX`) is backed up independently:
//!
//! * the vault source for a plane is that plane's namespace (`<root>/live` / `<root>/sandbox`, or
//!   `/v1/planes/{PLANE}/...` on the shared mTLS daemon);
//! * the control-plane rows come from that plane's database (`storage_objects.execution_plane`);
//! * the repository stores blobs under `object-blobs/<plane>/...`, the manifest under
//!   `object-storage/<plane>/active-manifest.json` (carrying `executionPlane`) and the KEK escrow
//!   under `object-storage/<plane>/kek-escrow*.enc` encrypted with a plane-separated escrow key;
//! * the restore drill verifies only the matching plane's manifest, rows, escrow and blobs and
//!   rejects cross-plane metadata/envelopes.
//!
//! A LIVE backup therefore never copies SANDBOX blobs unmanifested, and a SANDBOX backup never
//! appends to the LIVE manifest.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::artifacts::ArtifactRepository;
use crate::command_runner::{CommandRunner, RunOptions};
use crate::config::{object_storage_backup_configured, Config, ObjectStoragePlaneConfig};
use crate::engine::build_psql_command;
use crate::pg_tools::run_tool;
use crate::util::random_bytes;

pub const OBJECT_STORAGE_MANIFEST_VERSION: u32 = 2;
pub const OBJECT_BLOB_PREFIX: &str = "object-blobs";
pub const OBJECT_STORAGE_ESCROW_MAGIC: &[u8] = b"PGOSESC1";
const ESCROW_IV_BYTES: usize = 12;
const ESCROW_TAG_BYTES: usize = 16;
pub const PGOS2_MAGIC: &[u8] = b"pgos2";
pub const PGOS1_LEGACY_MAGIC: &[u8] = b"pgos1";
const PGOS1_MIN_CHUNK: usize = 4 * 1024;
const PGOS1_MAX_CHUNK: usize = 16 * 1024 * 1024;
const PLANE_KEK_DOMAIN: &[u8] = b"pgw-object-storage-plane-kek-v1";

fn normalize_plane(plane: &str) -> Result<&'static str, String> {
    match plane.trim().to_ascii_uppercase().as_str() {
        "LIVE" => Ok("LIVE"),
        "SANDBOX" => Ok("SANDBOX"),
        other => Err(format!(
            "unknown execution plane '{other}'; expected LIVE or SANDBOX"
        )),
    }
}

fn plane_dir(plane: &str) -> Result<&'static str, String> {
    match normalize_plane(plane)? {
        "LIVE" => Ok("live"),
        "SANDBOX" => Ok("sandbox"),
        _ => unreachable!(),
    }
}

#[must_use]
pub fn object_blob_prefix(plane: &str) -> String {
    format!("{OBJECT_BLOB_PREFIX}/{}", plane.trim().to_ascii_lowercase())
}

#[must_use]
pub fn object_blob_key(plane: &str, bucket: &str, storage_key: &str) -> String {
    format!("{}/{}/{}", object_blob_prefix(plane), bucket, storage_key)
}

#[must_use]
pub fn object_storage_manifest_key(plane: &str) -> String {
    format!(
        "object-storage/{}/active-manifest.json",
        plane.trim().to_ascii_lowercase()
    )
}

#[must_use]
pub fn object_storage_escrow_key(plane: &str) -> String {
    format!(
        "object-storage/{}/kek-escrow.enc",
        plane.trim().to_ascii_lowercase()
    )
}

#[must_use]
pub fn object_storage_escrow_key_for_version(plane: &str, version: u32) -> String {
    format!(
        "object-storage/{}/kek-escrow-v{version}.enc",
        plane.trim().to_ascii_lowercase()
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManifestObject {
    pub id: String,
    #[serde(rename = "executionPlane")]
    pub execution_plane: String,
    pub bucket: String,
    #[serde(rename = "storageKey")]
    pub storage_key: String,
    #[serde(rename = "sha256Hex")]
    pub sha256_hex: String,
    #[serde(rename = "byteSize")]
    pub byte_size: String,
    /// Crypto metadata needed to verify decryption from the backup repository alone (restore and
    /// drill). Empty only in legacy v1 manifests.
    #[serde(rename = "chunkSize", default)]
    pub chunk_size: u64,
    #[serde(rename = "chunkCount", default)]
    pub chunk_count: u64,
    #[serde(rename = "kekKeyVersion", default)]
    pub kek_key_version: u32,
    #[serde(rename = "wrappedDekHex", default)]
    pub wrapped_dek_hex: String,
    #[serde(rename = "dekNonceHex", default)]
    pub dek_nonce_hex: String,
    #[serde(rename = "streamNoncePrefixHex", default)]
    pub stream_nonce_prefix_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObjectStorageManifest {
    pub version: u32,
    #[serde(rename = "executionPlane")]
    pub execution_plane: String,
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
    pub count: usize,
    pub objects: Vec<ManifestObject>,
    /// HMAC-SHA256 over the manifest payload (domain/plane-separated key derived from the
    /// deployment master key). Missing on legacy v1/v2 manifests; restore and drill reject an
    /// unsigned/tampered manifest (finding OS-02).
    #[serde(
        rename = "hmacSha256",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub hmac_sha256: Option<String>,
}

#[must_use]
pub fn build_object_storage_manifest(
    objects: &[ManifestObject],
    execution_plane: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> ObjectStorageManifest {
    ObjectStorageManifest {
        version: OBJECT_STORAGE_MANIFEST_VERSION,
        execution_plane: normalize_plane(execution_plane)
            .unwrap_or("LIVE")
            .to_owned(),
        generated_at: now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        count: objects.len(),
        objects: objects.to_vec(),
        hmac_sha256: None,
    }
}

fn manifest_hmac_key(master_hex: &str, plane: &str) -> Result<Vec<u8>, String> {
    let master = hex::decode(master_hex.trim())
        .map_err(|_| "backup encryption key is not valid hex".to_owned())?;
    let catalog_key = crate::crypto::derive_manifest_key(&master)
        .map_err(|error| format!("cannot derive object manifest key: {error}"))?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&catalog_key)
        .map_err(|error| format!("cannot key object manifest HMAC: {error}"))?;
    mac.update(b"pgw-object-storage-manifest-v2:");
    mac.update(normalize_plane(plane)?.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

fn manifest_signing_bytes(manifest: &ObjectStorageManifest) -> Result<Vec<u8>, String> {
    let mut unsigned = manifest.clone();
    unsigned.hmac_sha256 = None;
    serde_json::to_vec(&unsigned)
        .map_err(|error| format!("cannot encode object manifest for signing: {error}"))
}

/// Attach the authenticated HMAC to a plane manifest before writing it to the repository.
pub fn sign_object_storage_manifest(
    master_hex: &str,
    manifest: &mut ObjectStorageManifest,
) -> Result<(), String> {
    let key = manifest_hmac_key(master_hex, &manifest.execution_plane)?;
    let payload = manifest_signing_bytes(manifest)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key)
        .map_err(|error| format!("cannot key object manifest HMAC: {error}"))?;
    mac.update(&payload);
    manifest.hmac_sha256 = Some(hex::encode(mac.finalize().into_bytes()));
    Ok(())
}

/// Verify a manifest's HMAC; unsigned or tampered manifests are rejected.
pub fn verify_object_storage_manifest(
    master_hex: &str,
    manifest: &ObjectStorageManifest,
) -> Result<(), String> {
    let _ = manifest_hmac_key(master_hex, &manifest.execution_plane)?;
    let supplied = manifest
        .hmac_sha256
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            "OBJECT_STORAGE_MANIFEST_UNSIGNED: the object-storage backup manifest has no HMAC"
                .to_owned()
        })?;
    let expected = {
        let key = manifest_hmac_key(master_hex, &manifest.execution_plane)?;
        let payload = manifest_signing_bytes(manifest)?;
        let mut mac = Hmac::<Sha256>::new_from_slice(&key)
            .map_err(|error| format!("cannot key object manifest HMAC: {error}"))?;
        mac.update(&payload);
        hex::encode(mac.finalize().into_bytes())
    };
    if !constant_time_eq(supplied.as_bytes(), expected.as_bytes()) {
        return Err(
            "OBJECT_STORAGE_MANIFEST_HMAC_INVALID: the object-storage backup manifest failed authentication"
                .to_owned(),
        );
    }
    Ok(())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Compare the restored active rows with the manifest captured at backup time. Any cross-plane
/// row or object metadata is a hard mismatch.
#[must_use]
pub fn compare_object_storage_manifest(
    manifest: &ObjectStorageManifest,
    restored: &[ManifestObject],
) -> (bool, String) {
    let expected_plane = manifest.execution_plane.trim().to_ascii_uppercase();
    if expected_plane != "LIVE" && expected_plane != "SANDBOX" {
        return (
            false,
            format!(
                "object manifest has an invalid executionPlane '{}'",
                manifest.execution_plane
            ),
        );
    }
    if let Some(wrong) = manifest
        .objects
        .iter()
        .find(|object| object.execution_plane.trim().to_ascii_uppercase() != expected_plane)
    {
        return (
            false,
            format!(
                "object manifest object {} belongs to plane '{}' but the manifest is {}",
                wrong.id, wrong.execution_plane, expected_plane
            ),
        );
    }
    if let Some(wrong) = restored
        .iter()
        .find(|object| object.execution_plane.trim().to_ascii_uppercase() != expected_plane)
    {
        return (
            false,
            format!(
                "restored ACTIVE object {} belongs to plane '{}' but the manifest is {}",
                wrong.id, wrong.execution_plane, expected_plane
            ),
        );
    }
    let expected: BTreeMap<&str, &ManifestObject> = manifest
        .objects
        .iter()
        .map(|object| (object.id.as_str(), object))
        .collect();
    let actual: BTreeMap<&str, &ManifestObject> = restored
        .iter()
        .map(|object| (object.id.as_str(), object))
        .collect();
    let missing = expected
        .keys()
        .filter(|id| !actual.contains_key(*id))
        .count();
    let extra = actual
        .keys()
        .filter(|id| !expected.contains_key(*id))
        .count();
    let changed = expected
        .values()
        .filter(|object| {
            actual.get(object.id.as_str()).is_some_and(|row| {
                row.storage_key != object.storage_key
                    || row.bucket != object.bucket
                    || row.sha256_hex != object.sha256_hex
                    || row.execution_plane.trim().to_ascii_uppercase() != expected_plane
                    || object.execution_plane.trim().to_ascii_uppercase() != expected_plane
            })
        })
        .count();
    if missing + extra + changed > 0 {
        (
            false,
            format!("object manifest mismatch: missing={missing} extra={extra} changed={changed}"),
        )
    } else {
        (
            true,
            format!(
                "manifest matches {} restored ACTIVE object(s) on {}",
                restored.len(),
                expected_plane
            ),
        )
    }
}

pub const OBJECT_STORAGE_EXISTS_QUERY: &str =
    "SELECT to_regclass('public.storage_objects') IS NOT NULL;";

pub fn restored_active_refs_query(plane: &str) -> Result<String, String> {
    let plane = normalize_plane(plane)?;
    Ok(format!(
        "SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT id::text AS \"id\", execution_plane AS \"executionPlane\", bucket::text AS \"bucket\", storage_key AS \"storageKey\", sha256_hex AS \"sha256Hex\", byte_size::text AS \"byteSize\", chunk_size_bytes AS \"chunkSize\", chunk_count AS \"chunkCount\", kek_key_version AS \"kekKeyVersion\", encode(wrapped_dek, 'hex') AS \"wrappedDekHex\", encode(dek_nonce, 'hex') AS \"dekNonceHex\", encode(stream_nonce_prefix, 'hex') AS \"streamNoncePrefixHex\" FROM storage_objects WHERE status = 'ACTIVE' AND execution_plane = '{plane}') t;"
    ))
}

pub fn active_objects_query(plane: &str) -> Result<String, String> {
    let plane = normalize_plane(plane)?;
    Ok(format!(
        "SELECT COALESCE(json_agg(row_to_json(t) ORDER BY t.\"createdAt\"), '[]'::json)::text FROM (SELECT id::text AS \"id\", execution_plane AS \"executionPlane\", bucket::text AS \"bucket\", storage_key AS \"storageKey\", sha256_hex AS \"sha256Hex\", byte_size::text AS \"byteSize\", chunk_size_bytes AS \"chunkSize\", chunk_count AS \"chunkCount\", kek_key_version AS \"kekKeyVersion\", encode(wrapped_dek, 'hex') AS \"wrappedDekHex\", encode(dek_nonce, 'hex') AS \"dekNonceHex\", encode(stream_nonce_prefix, 'hex') AS \"streamNoncePrefixHex\", created_at::text AS \"createdAt\" FROM storage_objects WHERE status = 'ACTIVE' AND execution_plane = '{plane}') t;"
    ))
}

/// Reads the recorded manifest for one plane from the backup repository. Rejects a manifest whose
/// `executionPlane` does not match the requested plane.
pub async fn load_manifest_for_plane(
    repository: &ArtifactRepository,
    plane: &str,
) -> Result<Option<ObjectStorageManifest>, String> {
    let plane = normalize_plane(plane)?;
    let key = object_storage_manifest_key(plane);
    let Some(raw) = repository.get_buffer(&key).await else {
        return Ok(None);
    };
    let manifest: ObjectStorageManifest = serde_json::from_slice(&raw)
        .map_err(|error| format!("object-storage manifest {key} is unreadable: {error}"))?;
    if manifest.version != OBJECT_STORAGE_MANIFEST_VERSION {
        return Err(format!(
            "object-storage manifest {key} has unsupported version {}",
            manifest.version
        ));
    }
    if manifest.execution_plane.trim().to_ascii_uppercase() != plane {
        return Err(format!(
            "OBJECT_STORAGE_MANIFEST_PLANE_MISMATCH: {key} records plane '{}' but {plane} was requested",
            manifest.execution_plane
        ));
    }
    Ok(Some(manifest))
}

/// Parses the restored ACTIVE rows returned by [`restored_active_refs_query`].
pub fn parse_restored_objects(stdout: &str) -> Result<Vec<ManifestObject>, String> {
    let value: Value = serde_json::from_str(stdout.trim())
        .map_err(|error| format!("restored object query: {error}"))?;
    serde_json::from_value(value).map_err(|error| format!("restored object rows: {error}"))
}

/// The manifest parity half of the restore drill.
pub async fn verify_manifest_parity(
    repository: &Arc<ArtifactRepository>,
    plane: &str,
    restored: &[ManifestObject],
    master_hex: &str,
) -> Result<Option<(bool, String)>, String> {
    let Some(manifest) = load_manifest_for_plane(repository, plane).await? else {
        return Ok(None);
    };
    verify_object_storage_manifest(master_hex, &manifest)?;
    Ok(Some(compare_object_storage_manifest(&manifest, restored)))
}

// ---------------------------------------------------------------------------
// Object & asset storage backup: blob copy, KEK escrow and drill decryption
// ---------------------------------------------------------------------------

pub fn sample_query(plane: &str, limit: u32) -> Result<String, String> {
    let plane = normalize_plane(plane)?;
    Ok(format!(
        "SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT id::text AS \"id\", execution_plane AS \"executionPlane\", bucket::text AS \"bucket\", storage_key AS \"storageKey\", sha256_hex AS \"sha256Hex\", byte_size::text AS \"byteSize\", chunk_size_bytes AS \"chunkSize\", chunk_count AS \"chunkCount\", kek_key_version AS \"kekKeyVersion\", encode(wrapped_dek, 'hex') AS \"wrappedDekHex\", encode(dek_nonce, 'hex') AS \"dekNonceHex\", encode(stream_nonce_prefix, 'hex') AS \"streamNoncePrefixHex\" FROM storage_objects WHERE status = 'ACTIVE' AND execution_plane = '{plane}' ORDER BY random() LIMIT {limit}) t;"
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveStorageObject {
    pub id: String,
    pub execution_plane: String,
    pub bucket: String,
    pub storage_key: String,
    pub sha256_hex: String,
    pub byte_size: String,
    pub chunk_size: u64,
    pub chunk_count: u64,
    pub kek_key_version: u32,
    pub wrapped_dek_hex: String,
    pub dek_nonce_hex: String,
    pub stream_nonce_prefix_hex: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ObjectStorageSyncResult {
    pub enabled: bool,
    pub copied_blobs: usize,
    pub scanned_blobs: usize,
    pub active_objects: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plane: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub fn parse_active_objects(stdout: &str) -> Result<Vec<ActiveStorageObject>, String> {
    let value: Value = serde_json::from_str(stdout.trim())
        .map_err(|error| format!("storage_objects manifest query: {error}"))?;
    serde_json::from_value(value).map_err(|error| format!("storage_objects manifest rows: {error}"))
}

pub fn parse_sample_objects(stdout: &str) -> Result<Vec<ActiveStorageObject>, String> {
    parse_active_objects(stdout).map_err(|error| format!("object sample query: {error}"))
}

/// A `v1:<hex>,v2:<hex>` keyring with the TS fallback to the highest version when the configured
/// active version is absent.
pub fn parse_kek_keyring(
    spec: &str,
    configured_active: u32,
) -> Result<(BTreeMap<u32, String>, u32), String> {
    let mut keys = BTreeMap::new();
    for entry in spec.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((version, hex)) = entry.split_once(':') else {
            return Err(
                "invalid OBJECT_STORAGE_KEK_KEYRING entry: expected v<N>:<64 hex characters>"
                    .to_owned(),
            );
        };
        let version = version
            .trim()
            .strip_prefix('v')
            .or_else(|| version.trim().strip_prefix('V'))
            .unwrap_or(version.trim())
            .parse::<u32>()
            .map_err(|_| {
                "invalid OBJECT_STORAGE_KEK_KEYRING version: must look like v1".to_owned()
            })?;
        if version == 0 {
            return Err("invalid OBJECT_STORAGE_KEK_KEYRING version: must be >= 1".to_owned());
        }
        let normalized = hex.trim().to_ascii_lowercase();
        let bytes = hex::decode(&normalized)
            .map_err(|_| format!("OBJECT_STORAGE_KEK_KEYRING v{version} is not hex"))?;
        if bytes.len() != 32 || bytes.iter().all(|byte| *byte == 0) {
            return Err(format!(
                "OBJECT_STORAGE_KEK_KEYRING v{version} must be 32 non-zero bytes"
            ));
        }
        keys.insert(version, normalized);
    }
    if keys.is_empty() {
        return Err("OBJECT_STORAGE_KEK_KEYRING contains no key".to_owned());
    }
    let active = if keys.contains_key(&configured_active) {
        configured_active
    } else {
        *keys
            .keys()
            .next_back()
            .ok_or_else(|| "OBJECT_STORAGE_KEK_KEYRING contains no key".to_owned())?
    };
    Ok((keys, active))
}

fn escrow_key(master_hex: &str, plane: &str) -> Result<[u8; 32], String> {
    let master = crate::crypto::master_key_from_hex(master_hex)
        .map_err(|error| format!("BACKUP_ENCRYPTION_KEY_HEX: {error}"))?;
    let plane = normalize_plane(plane)?;
    let hkdf = Hkdf::<Sha256>::new(Some(b"object-storage-kek-escrow"), &master);
    let mut key = [0_u8; 32];
    hkdf.expand(format!("kek-escrow:{plane}").as_bytes(), &mut key)
        .map_err(|_| "HKDF output length is invalid".to_owned())?;
    Ok(key)
}

/// Self-describing escrow envelope: magic | iv | ciphertext | tag, keyed per execution plane.
pub fn seal_kek_escrow(
    master_hex: &str,
    plane: &str,
    keyring_json: &str,
) -> Result<Vec<u8>, String> {
    let key = escrow_key(master_hex, plane)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "invalid escrow key".to_owned())?;
    let iv = random_bytes(ESCROW_IV_BYTES)
        .map_err(|error| format!("cannot generate the escrow IV: {error}"))?;
    let mut iv_array = [0_u8; ESCROW_IV_BYTES];
    iv_array.copy_from_slice(&iv);
    let sealed = cipher
        .encrypt(
            &Nonce::from(iv_array),
            Payload {
                msg: keyring_json.as_bytes(),
                aad: OBJECT_STORAGE_ESCROW_MAGIC,
            },
        )
        .map_err(|_| "kek escrow encryption failed".to_owned())?;
    let mut output =
        Vec::with_capacity(OBJECT_STORAGE_ESCROW_MAGIC.len() + iv.len() + sealed.len());
    output.extend_from_slice(OBJECT_STORAGE_ESCROW_MAGIC);
    output.extend_from_slice(&iv);
    output.extend_from_slice(&sealed);
    Ok(output)
}

/// Opens an escrow envelope for one plane.
pub fn open_kek_escrow(master_hex: &str, plane: &str, envelope: &[u8]) -> Result<String, String> {
    if envelope.len() < OBJECT_STORAGE_ESCROW_MAGIC.len() + ESCROW_IV_BYTES + ESCROW_TAG_BYTES {
        return Err("kek-escrow.enc is truncated".to_owned());
    }
    if !envelope.starts_with(OBJECT_STORAGE_ESCROW_MAGIC) {
        return Err("kek-escrow.enc has an invalid magic header".to_owned());
    }
    let iv_start = OBJECT_STORAGE_ESCROW_MAGIC.len();
    let mut iv = [0_u8; ESCROW_IV_BYTES];
    iv.copy_from_slice(&envelope[iv_start..iv_start + ESCROW_IV_BYTES]);
    let sealed = &envelope[iv_start + ESCROW_IV_BYTES..];
    let key = escrow_key(master_hex, plane)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "invalid escrow key".to_owned())?;
    let plain = cipher
        .decrypt(
            &Nonce::from(iv),
            Payload {
                msg: sealed,
                aad: OBJECT_STORAGE_ESCROW_MAGIC,
            },
        )
        .map_err(|_| "kek-escrow.enc authentication failed".to_owned())?;
    String::from_utf8(plain).map_err(|_| "kek-escrow.enc is not UTF-8".to_owned())
}

/// Reads the escrowed KEK for one plane/version, falling back to that plane's all-version file.
pub async fn escrow_key_for_version(
    repository: &ArtifactRepository,
    master_hex: &str,
    plane: &str,
    version: u32,
) -> Result<[u8; 32], String> {
    let plane = normalize_plane(plane)?;
    let per_version = object_storage_escrow_key_for_version(plane, version);
    let per_version_envelope = repository
        .get_buffer_verified(&per_version, |value| {
            open_kek_escrow(master_hex, plane, value).map(|_| ())
        })
        .await
        .ok()
        .flatten();
    if let Some(envelope) = per_version_envelope {
        let json = open_kek_escrow(master_hex, plane, &envelope)?;
        return key_from_escrow_json(&json, version, plane);
    }
    let legacy_key = object_storage_escrow_key(plane);
    let envelope = repository
        .get_buffer_verified(&legacy_key, |value| {
            open_kek_escrow(master_hex, plane, value).map(|_| ())
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| {
            format!("the backup repository has no {plane} escrow for KEK version {version}")
        })?;
    let json = open_kek_escrow(master_hex, plane, &envelope)?;
    key_from_escrow_json(&json, version, plane)
}

fn key_from_escrow_json(json: &str, version: u32, plane: &str) -> Result<[u8; 32], String> {
    let parsed: Value = serde_json::from_str(json)
        .map_err(|error| format!("escrow payload is unreadable: {error}"))?;
    if let Some(recorded) = parsed.get("executionPlane").and_then(Value::as_str) {
        if recorded.trim().to_ascii_uppercase() != plane {
            return Err(format!(
                "OBJECT_STORAGE_ESCROW_PLANE_MISMATCH: escrow records {recorded} but {plane} was requested"
            ));
        }
    }
    let key = parsed
        .get("keys")
        .and_then(|keys| keys.get(version.to_string()))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("escrow has no key version {version}"))?;
    let bytes = hex::decode(key).map_err(|_| "escrowed KEK is not hex".to_owned())?;
    bytes
        .try_into()
        .map_err(|_| "escrowed KEK is not 32 bytes".to_owned())
}

fn derive_plane_kek(raw_key: &[u8; 32], plane: &str, version: u32) -> Result<[u8; 32], String> {
    let plane = normalize_plane(plane)?;
    let hkdf = Hkdf::<Sha256>::new(Some(PLANE_KEK_DOMAIN), raw_key);
    let mut out = [0_u8; 32];
    hkdf.expand(format!("{plane}:v{version}").as_bytes(), &mut out)
        .map_err(|_| "HKDF output length is invalid".to_owned())?;
    Ok(out)
}

fn chunk_nonce(prefix: &[u8; 7], index: u32, final_flag: bool) -> [u8; 12] {
    let mut nonce = [0_u8; 12];
    nonce[..7].copy_from_slice(prefix);
    nonce[7..11].copy_from_slice(&index.to_be_bytes());
    nonce[11] = u8::from(final_flag);
    nonce
}

fn plane_byte(plane: &str) -> u8 {
    if plane == "SANDBOX" {
        b'S'
    } else {
        b'L'
    }
}

fn plane_wrap_aad(plane: &str, object_id: Uuid, version: u32) -> String {
    format!("pgw-object-storage:pgos2:{plane}:dek:{object_id}:v{version}")
}

fn legacy_wrap_aad(object_id: Uuid, version: u32) -> String {
    format!("dek:{object_id}:v{version}")
}

fn plane_chunk_aad(plane: &str, object_id: Uuid, index: u32, final_flag: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(52);
    aad.extend_from_slice(b"pgw-object-storage:pgos2:");
    aad.push(plane_byte(plane));
    aad.extend_from_slice(object_id.as_bytes());
    aad.extend_from_slice(&index.to_be_bytes());
    aad.push(u8::from(final_flag));
    aad
}

fn legacy_chunk_aad(object_id: Uuid, index: u32, final_flag: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(21);
    aad.extend_from_slice(object_id.as_bytes());
    aad.extend_from_slice(&index.to_be_bytes());
    aad.push(u8::from(final_flag));
    aad
}

/// Decrypts a `pgos2` blob (or a legacy `pgos1` blob on LIVE) with the raw configured key for the
/// object's recorded plane; derives the plane KEK and verifies size and SHA-256.
pub fn decrypt_object(
    object: &ActiveStorageObject,
    stream: &[u8],
    raw_key: &[u8; 32],
) -> Result<Vec<u8>, String> {
    let plane = normalize_plane(&object.execution_plane)?;
    let object_id =
        Uuid::parse_str(&object.id).map_err(|_| "object id is not a UUID".to_owned())?;
    if stream.len() < 5 {
        return Err("missing pgos2/pgos1 magic".to_owned());
    }
    let (is_legacy, header_len) = if stream.starts_with(PGOS2_MAGIC) {
        if stream.len() < 6 {
            return Err("pgos2 stream is truncated".to_owned());
        }
        let expected = plane_byte(plane);
        if stream[5] != expected {
            let stream_plane = if stream[5] == b'S' { "SANDBOX" } else { "LIVE" };
            return Err(format!(
                "cross-plane pgos2 envelope: blob plane tag {stream_plane} does not match object plane {plane}"
            ));
        }
        (false, 6_usize)
    } else if stream.starts_with(PGOS1_LEGACY_MAGIC) {
        if plane != "LIVE" {
            return Err("legacy pgos1 blobs cannot be decrypted on the SANDBOX plane".to_owned());
        }
        (true, 5_usize)
    } else {
        return Err("missing pgos2/pgos1 magic".to_owned());
    };
    let chunk_size = object.chunk_size as usize;
    if !(PGOS1_MIN_CHUNK..=PGOS1_MAX_CHUNK).contains(&chunk_size) {
        return Err(format!("chunk size {chunk_size} is outside 4 KiB..16 MiB"));
    }
    let wrapped =
        hex::decode(&object.wrapped_dek_hex).map_err(|_| "wrapped DEK is not hex".to_owned())?;
    let dek_nonce =
        hex::decode(&object.dek_nonce_hex).map_err(|_| "DEK nonce is not hex".to_owned())?;
    let prefix = hex::decode(&object.stream_nonce_prefix_hex)
        .map_err(|_| "stream nonce prefix is not hex".to_owned())?;
    if dek_nonce.len() != 12 || prefix.len() != 7 {
        return Err("pgos2 metadata has an invalid nonce".to_owned());
    }
    let mut nonce = [0_u8; 12];
    nonce.copy_from_slice(&dek_nonce);
    let derived = derive_plane_kek(raw_key, plane, object.kek_key_version)?;
    let dek = if is_legacy {
        let cipher = Aes256Gcm::new_from_slice(raw_key).map_err(|_| "invalid KEK".to_owned())?;
        let aad = legacy_wrap_aad(object_id, object.kek_key_version);
        match cipher.decrypt(
            &Nonce::from(nonce),
            Payload {
                msg: &wrapped,
                aad: aad.as_bytes(),
            },
        ) {
            Ok(dek) => dek,
            Err(_) => {
                // Rewrapped legacy payload: plane-derived KEK + plane wrap AAD.
                let cipher =
                    Aes256Gcm::new_from_slice(&derived).map_err(|_| "invalid KEK".to_owned())?;
                let aad = plane_wrap_aad(plane, object_id, object.kek_key_version);
                cipher
                    .decrypt(
                        &Nonce::from(nonce),
                        Payload {
                            msg: &wrapped,
                            aad: aad.as_bytes(),
                        },
                    )
                    .map_err(|_| "wrapped DEK authentication failed".to_owned())?
            }
        }
    } else {
        let cipher = Aes256Gcm::new_from_slice(&derived).map_err(|_| "invalid KEK".to_owned())?;
        let aad = plane_wrap_aad(plane, object_id, object.kek_key_version);
        cipher
            .decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: &wrapped,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| "pgos2 wrapped DEK authentication failed".to_owned())?
    };
    let cipher = Aes256Gcm::new_from_slice(&dek).map_err(|_| "invalid DEK".to_owned())?;
    let mut prefix_array = [0_u8; 7];
    prefix_array.copy_from_slice(&prefix);
    let mut offset = header_len;
    let mut plaintext: Vec<u8> = Vec::with_capacity(
        object
            .byte_size
            .parse::<usize>()
            .unwrap_or_default()
            .min(8 * 1024 * 1024),
    );
    for index in 0..object.chunk_count {
        if offset + 4 > stream.len() {
            return Err("pgos2 stream is truncated".to_owned());
        }
        let plain_len = u32::from_be_bytes(
            stream[offset..offset + 4]
                .try_into()
                .map_err(|_| "pgos2 frame header is malformed".to_owned())?,
        ) as usize;
        offset += 4;
        if plain_len > PGOS1_MAX_CHUNK {
            return Err(format!("pgos2 frame of {plain_len} bytes exceeds 16 MiB"));
        }
        let sealed_len = plain_len + 16;
        if offset + sealed_len > stream.len() {
            return Err("pgos2 stream is truncated".to_owned());
        }
        let sealed = &stream[offset..offset + sealed_len];
        offset += sealed_len;
        let final_flag = index + 1 == object.chunk_count;
        let nonce = chunk_nonce(&prefix_array, index as u32, final_flag);
        let aad = if is_legacy {
            legacy_chunk_aad(object_id, index as u32, final_flag)
        } else {
            plane_chunk_aad(plane, object_id, index as u32, final_flag)
        };
        let chunk = cipher
            .decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: sealed,
                    aad: &aad,
                },
            )
            .map_err(|_| "pgos2 authentication failed".to_owned())?;
        plaintext.extend_from_slice(&chunk);
    }
    if offset != stream.len() {
        return Err("pgos2 stream is truncated".to_owned());
    }
    let expected_size = object
        .byte_size
        .parse::<u64>()
        .map_err(|_| "stored byte size is not a number".to_owned())?;
    if plaintext.len() as u64 != expected_size {
        return Err("pgos2 plaintext size does not match metadata".to_owned());
    }
    if hex::encode(Sha256::digest(&plaintext)) != object.sha256_hex {
        return Err("pgos2 plaintext SHA-256 does not match metadata".to_owned());
    }
    Ok(plaintext)
}

/// Main entry point: backs up every configured execution plane independently. A LIVE backup never
/// copies SANDBOX blobs and vice versa.
pub async fn sync_object_storage(
    config: &Config,
    repository: &ArtifactRepository,
    runner: &dyn CommandRunner,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<ObjectStorageSyncResult, String> {
    if !object_storage_backup_configured(config) {
        return Ok(ObjectStorageSyncResult {
            enabled: false,
            reason: Some("object storage is not configured on the backup daemon".to_owned()),
            ..ObjectStorageSyncResult::default()
        });
    }
    let planes = config.backup_planes();
    let mut aggregate = ObjectStorageSyncResult::default();
    let mut disabled_reasons = Vec::new();
    for plane in planes {
        let result = sync_object_storage_for_plane(config, repository, runner, now, plane)
            .await
            .map_err(|error| format!("OBJECT_STORAGE_BACKUP[{plane}]: {error}"))?;
        if result.enabled {
            aggregate.enabled = true;
            aggregate.copied_blobs += result.copied_blobs;
            aggregate.scanned_blobs += result.scanned_blobs;
            aggregate.active_objects += result.active_objects;
            tracing::info!(
                plane,
                copied = result.copied_blobs,
                scanned = result.scanned_blobs,
                active = result.active_objects,
                "object-storage plane backup completed"
            );
        } else if let Some(reason) = result.reason {
            disabled_reasons.push(format!("{plane}: {reason}"));
        }
    }
    if !aggregate.enabled {
        aggregate.reason = Some(disabled_reasons.join("; "));
    }
    Ok(aggregate)
}

/// Back up one execution plane: copy its hot/cold blobs, verify parity against that plane's ACTIVE
/// rows, write its own manifest and escrow its own KEK keyring.
pub async fn sync_object_storage_for_plane(
    config: &Config,
    repository: &ArtifactRepository,
    runner: &dyn CommandRunner,
    now: chrono::DateTime<chrono::Utc>,
    plane_name: &str,
) -> Result<ObjectStorageSyncResult, String> {
    let plane = normalize_plane(plane_name)?;
    let plane_config = config.object_storage_plane(plane)?;
    if plane_config.daemon_url.is_none() && plane_config.root_dir.is_none() {
        return Ok(ObjectStorageSyncResult {
            enabled: false,
            plane: Some(plane.to_owned()),
            reason: Some(format!(
                "object storage is not configured for the {plane} plane on the backup daemon"
            )),
            ..ObjectStorageSyncResult::default()
        });
    }
    let source = build_blob_source(&plane_config, config.command_timeout_ms, runner, plane)
        .map_err(|reason| format!("OBJECT_STORAGE_BACKUP_CONFIG: {reason}"))?;
    let Some(active) = fetch_active_objects(config, runner, &plane_config, plane).await? else {
        tracing::warn!(
            plane,
            "the database has no storage_objects table yet; object backup skipped"
        );
        return Ok(ObjectStorageSyncResult {
            enabled: false,
            plane: Some(plane.to_owned()),
            reason: Some("schema does not contain storage_objects".to_owned()),
            ..ObjectStorageSyncResult::default()
        });
    };
    if let Some(wrong) = active
        .iter()
        .find(|object| object.execution_plane.trim().to_ascii_uppercase() != plane)
    {
        return Err(format!(
            "OBJECT_STORAGE_ROW_PLANE_MISMATCH: object {} records plane '{}' while backing up {plane}",
            wrong.id, wrong.execution_plane
        ));
    }

    let mut copied_blobs = 0usize;
    let mut scanned_blobs = 0usize;
    for bucket in ["HOT", "COLD"] {
        let blobs = source.list(bucket).await?;
        for relative in blobs {
            if !relative.ends_with(".v1.enc") {
                continue;
            }
            scanned_blobs += 1;
            let key = object_blob_key(plane, bucket, &relative);
            let missing = repository.missing_stores(&key).await;
            if missing.is_empty() {
                continue;
            }
            let Some(bytes) = source.read(bucket, &relative).await? else {
                return Err(format!(
                    "OBJECT_STORAGE_BACKUP_SOURCE_MISSING: the {plane} vault lists {bucket}/{relative} but cannot read it"
                ));
            };
            repository
                .put_buffer(&key, &bytes, Some(missing.as_slice()))
                .await
                .map_err(|error| error.message)?;
            copied_blobs += 1;
        }
    }

    let required: std::collections::BTreeSet<String> =
        repository.required_store_ids().into_iter().collect();
    if config.object_storage_verify_parity {
        let mut missing_active = Vec::new();
        for object in &active {
            let key = object_blob_key(plane, &object.bucket, &object.storage_key);
            let missing: Vec<String> = repository
                .missing_stores(&key)
                .await
                .into_iter()
                .filter(|id| required.contains(id))
                .collect();
            if !missing.is_empty() {
                missing_active.push(object.id.clone());
            }
        }
        if !missing_active.is_empty() {
            return Err(format!(
                "OBJECT_STORAGE_BACKUP_PARITY_ERROR: {} {plane} ACTIVE storage object(s) have no blob in the backup repository (first: {})",
                missing_active.len(),
                missing_active
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }

    let manifest_objects: Vec<ManifestObject> = active
        .iter()
        .map(|object| ManifestObject {
            id: object.id.clone(),
            execution_plane: object.execution_plane.clone(),
            bucket: object.bucket.clone(),
            storage_key: object.storage_key.clone(),
            sha256_hex: object.sha256_hex.clone(),
            byte_size: object.byte_size.clone(),
            chunk_size: object.chunk_size,
            chunk_count: object.chunk_count,
            kek_key_version: object.kek_key_version,
            wrapped_dek_hex: object.wrapped_dek_hex.clone(),
            dek_nonce_hex: object.dek_nonce_hex.clone(),
            stream_nonce_prefix_hex: object.stream_nonce_prefix_hex.clone(),
        })
        .collect();
    let mut manifest = build_object_storage_manifest(&manifest_objects, plane, now);
    sign_object_storage_manifest(&config.encryption_key_hex, &mut manifest)?;
    let manifest_bytes = serde_json::to_vec(&manifest)
        .map_err(|error| format!("cannot serialise the object manifest: {error}"))?;
    repository
        .put_buffer(&object_storage_manifest_key(plane), &manifest_bytes, None)
        .await
        .map_err(|error| error.message)?;

    let (keys, active_version) =
        parse_kek_keyring(&plane_config.kek_keyring, plane_config.active_kek_version)?;
    for (version, hex_key) in &keys {
        let mut single = serde_json::Map::new();
        single.insert(version.to_string(), serde_json::json!(hex_key));
        let payload = serde_json::json!({
            "activeVersion": version,
            "executionPlane": plane,
            "keys": single,
        });
        let sealed = seal_kek_escrow(&config.encryption_key_hex, plane, &payload.to_string())?;
        repository
            .put_buffer(
                &object_storage_escrow_key_for_version(plane, *version),
                &sealed,
                None,
            )
            .await
            .map_err(|error| error.message)?;
    }
    let mut legacy_keys = serde_json::Map::new();
    for (version, hex_key) in &keys {
        legacy_keys.insert(version.to_string(), serde_json::json!(hex_key));
    }
    let legacy = serde_json::json!({
        "activeVersion": active_version,
        "executionPlane": plane,
        "keys": legacy_keys,
    });
    let sealed = seal_kek_escrow(&config.encryption_key_hex, plane, &legacy.to_string())?;
    repository
        .put_buffer(&object_storage_escrow_key(plane), &sealed, None)
        .await
        .map_err(|error| error.message)?;

    Ok(ObjectStorageSyncResult {
        enabled: true,
        copied_blobs,
        scanned_blobs,
        active_objects: active.len(),
        plane: Some(plane.to_owned()),
        reason: None,
    })
}

/// Restore one plane's encrypted vault objects from the backup repository into a target root. The
/// plane manifest, escrow and every object are verified before a blob is written; blobs from another
/// plane's manifest/prefix are rejected. Targeted at scratch rebuilds and restore drills.
pub async fn restore_object_storage_plane(
    repository: &ArtifactRepository,
    plane_name: &str,
    target_root: &Path,
    master_hex: &str,
) -> Result<ObjectStorageRestoreResult, String> {
    let plane = normalize_plane(plane_name)?;
    let manifest = load_manifest_for_plane(repository, plane)
        .await?
        .ok_or_else(|| {
            format!("no {plane} object-storage manifest exists in the backup repository")
        })?;
    verify_object_storage_manifest(master_hex, &manifest)?;
    if manifest.count != manifest.objects.len() {
        return Err(format!(
            "object-storage manifest count {} does not match its {} object(s)",
            manifest.count,
            manifest.objects.len()
        ));
    }
    let mut restored_objects = 0usize;
    let mut restored_bytes = 0u64;
    for object in &manifest.objects {
        if object.execution_plane.trim().to_ascii_uppercase() != plane {
            return Err(format!(
                "OBJECT_STORAGE_MANIFEST_PLANE_MISMATCH: object {} is plane {} in the {plane} manifest",
                object.id, object.execution_plane
            ));
        }
        let relative = sanitize_object_relative(&object.storage_key)?;
        let bucket_dir = match object.bucket.trim().to_ascii_uppercase().as_str() {
            "HOT" => "hot",
            "COLD" => "cold",
            "QUARANTINE" => "quarantine",
            other => return Err(format!("invalid storage bucket tier: {other}")),
        };
        let key = object_blob_key(
            plane,
            &object.bucket.to_ascii_uppercase(),
            &object.storage_key,
        );
        let Some(bytes) = repository.get_buffer(&key).await else {
            return Err(format!(
                "the backup repository is missing {plane} blob {key}"
            ));
        };
        if object.chunk_count == 0 || object.wrapped_dek_hex.is_empty() {
            return Err(format!(
                "OBJECT_STORAGE_MANIFEST_INCOMPLETE: object {} lacks crypto metadata for restore verification",
                object.id
            ));
        }
        let raw_key =
            escrow_key_for_version(repository, master_hex, plane, object.kek_key_version).await?;
        let storage_object = ActiveStorageObject {
            id: object.id.clone(),
            execution_plane: plane.to_owned(),
            bucket: object.bucket.to_ascii_uppercase(),
            storage_key: object.storage_key.clone(),
            sha256_hex: object.sha256_hex.clone(),
            byte_size: object.byte_size.clone(),
            chunk_size: object.chunk_size,
            chunk_count: object.chunk_count,
            kek_key_version: object.kek_key_version,
            wrapped_dek_hex: object.wrapped_dek_hex.clone(),
            dek_nonce_hex: object.dek_nonce_hex.clone(),
            stream_nonce_prefix_hex: object.stream_nonce_prefix_hex.clone(),
        };
        // Verify the blob decrypts and matches its recorded SHA-256/plane before publishing it to
        // the restore target.
        decrypt_object(&storage_object, &bytes, &raw_key)?;
        let destination = target_root
            .join(plane_dir(plane)?)
            .join(bucket_dir)
            .join(&relative);
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        tokio::fs::write(&destination, &bytes)
            .await
            .map_err(|error| format!("cannot write {}: {error}", destination.display()))?;
        restored_objects += 1;
        restored_bytes += bytes.len() as u64;
    }
    Ok(ObjectStorageRestoreResult {
        execution_plane: plane.to_owned(),
        restored_objects,
        restored_bytes,
        target_dir: target_root.join(plane_dir(plane)?).display().to_string(),
    })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ObjectStorageRestoreResult {
    #[serde(rename = "executionPlane")]
    pub execution_plane: String,
    #[serde(rename = "restoredObjects")]
    pub restored_objects: usize,
    #[serde(rename = "restoredBytes")]
    pub restored_bytes: u64,
    #[serde(rename = "targetDir")]
    pub target_dir: String,
}

fn sanitize_object_relative(value: &str) -> Result<PathBuf, String> {
    let mut path = PathBuf::new();
    for component in value.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(format!("unsafe object storage key '{value}'"));
        }
        path.push(component);
    }
    if path.as_os_str().is_empty() {
        return Err("empty object storage key".to_owned());
    }
    Ok(path)
}

async fn fetch_active_objects(
    config: &Config,
    runner: &dyn CommandRunner,
    plane_config: &ObjectStoragePlaneConfig,
    plane: &str,
) -> Result<Option<Vec<ActiveStorageObject>>, String> {
    // Verify the database identity before reading any rows: a mis-pointed sandbox DB name must
    // never copy LIVE rows into the SANDBOX manifest (finding OS-04).
    let actual_plane = psql_on(
        config,
        runner,
        plane_config,
        "SELECT plane FROM system_execution_plane WHERE id = 1",
    )
    .await?;
    if !actual_plane.trim().eq_ignore_ascii_case(plane) {
        return Err(format!(
            "OBJECT_STORAGE_PLANE_DB_MISMATCH: database {} reports execution plane '{}' but plane {plane} was requested",
            plane_config.pg_db_name,
            actual_plane.trim()
        ));
    }
    let present = psql_on(config, runner, plane_config, OBJECT_STORAGE_EXISTS_QUERY).await?;
    if present.trim() != "t" && present.trim() != "true" {
        return Ok(None);
    }
    let query = active_objects_query(plane)?;
    let raw = psql_on(config, runner, plane_config, &query).await?;
    let parsed = parse_active_objects(&raw)?;
    Ok(Some(parsed))
}

async fn psql_on(
    config: &Config,
    runner: &dyn CommandRunner,
    plane_config: &ObjectStoragePlaneConfig,
    sql: &str,
) -> Result<String, String> {
    let command = build_psql_command(
        config,
        sql,
        &plane_config.pg_db_name,
        &plane_config.pg_endpoint,
        &plane_config.pg_endpoint.user,
    );
    run_tool(runner, &command, "psql (object storage)")
        .await
        .map(|result| result.stdout)
}

// ---------------------------------------------------------------------------
// Blob source: the local vault directory or the mTLS daemon
// ---------------------------------------------------------------------------

enum BlobSource<'a> {
    Local(PathBuf),
    Remote(RemoteVault<'a>),
}

impl BlobSource<'_> {
    async fn list(&self, bucket: &str) -> Result<Vec<String>, String> {
        match self {
            Self::Local(root) => list_local(root, bucket).await,
            Self::Remote(remote) => remote.list(bucket).await,
        }
    }

    async fn read(&self, bucket: &str, relative: &str) -> Result<Option<Vec<u8>>, String> {
        match self {
            Self::Local(root) => read_local(root, bucket, relative).await,
            Self::Remote(remote) => remote.read(bucket, relative).await,
        }
    }
}

fn bucket_dir(bucket: &str) -> Result<&'static str, String> {
    match bucket {
        "HOT" => Ok("hot"),
        "COLD" => Ok("cold"),
        "QUARANTINE" => Ok("quarantine"),
        other => Err(format!("Invalid storage bucket tier: {other}")),
    }
}

async fn list_local(root: &Path, bucket: &str) -> Result<Vec<String>, String> {
    let base = root.join(bucket_dir(bucket)?);
    let mut stack = vec![base.clone()];
    let mut keys = Vec::new();
    while let Some(directory) = stack.pop() {
        let mut entries = match tokio::fs::read_dir(&directory).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
        };
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|error| error.to_string())?
        {
            let file_type = entry.file_type().await.map_err(|error| error.to_string())?;
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file() {
                if let Ok(relative) = entry.path().strip_prefix(&base) {
                    keys.push(relative.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    keys.sort();
    Ok(keys)
}

async fn read_local(root: &Path, bucket: &str, relative: &str) -> Result<Option<Vec<u8>>, String> {
    if relative.is_empty()
        || relative.starts_with('/')
        || !Path::new(relative)
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
    {
        return Err("unsafe object path".to_owned());
    }
    let path = root.join(bucket_dir(bucket)?).join(relative);
    match tokio::fs::read(&path).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

struct RemoteVault<'a> {
    runner: &'a dyn CommandRunner,
    base: String,
    plane: String,
    ca: Option<String>,
    cert: Option<String>,
    key: Option<String>,
    allow_insecure_http: bool,
    timeout_ms: u64,
}

impl<'a> RemoteVault<'a> {
    fn new(
        plane_config: &ObjectStoragePlaneConfig,
        plane: &str,
        runner: &'a dyn CommandRunner,
        timeout_ms: u64,
    ) -> Result<Self, String> {
        let Some(raw) = plane_config.daemon_url.as_deref() else {
            return Err(format!(
                "OBJECT_STORAGE_DAEMON_URL is not configured for plane {plane}"
            ));
        };
        let base = raw.trim().trim_end_matches('/').to_owned();
        let https = base.starts_with("https://");
        let http = base.starts_with("http://");
        if !https && !http {
            return Err(format!("OBJECT_STORAGE_DAEMON_URL is not a URL: {base}"));
        }
        if http && !plane_config.allow_insecure_http {
            return Err(
                "OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN: the shared vault must use mTLS; set \
                 OBJECT_STORAGE_ALLOW_INSECURE_HTTP=true only for an isolated local deployment"
                    .to_owned(),
            );
        }
        if https
            && (plane_config.tls_ca_path.is_none()
                || plane_config.tls_client_cert_path.is_none()
                || plane_config.tls_client_key_path.is_none())
        {
            return Err(
                "OBJECT_STORAGE_TLS_INCOMPLETE: the CA, client certificate and client key are \
                 required for an https object-storage daemon URL"
                    .to_owned(),
            );
        }
        Ok(Self {
            runner,
            base,
            plane: normalize_plane(plane)?.to_owned(),
            ca: plane_config.tls_ca_path.clone(),
            cert: plane_config.tls_client_cert_path.clone(),
            key: plane_config.tls_client_key_path.clone(),
            allow_insecure_http: plane_config.allow_insecure_http,
            timeout_ms,
        })
    }

    fn curl_args(&self, method: &str, path: &str, response: &Path, with_body: bool) -> Vec<String> {
        let seconds = (self.timeout_ms / 1000).max(1).to_string();
        let mut args = vec![
            "--silent".to_owned(),
            "--show-error".to_owned(),
            "--max-time".to_owned(),
            seconds,
            "--max-redirs".to_owned(),
            "0".to_owned(),
            "--request".to_owned(),
            method.to_owned(),
            "--output".to_owned(),
            response.to_string_lossy().into_owned(),
            "--write-out".to_owned(),
            "%{http_code}".to_owned(),
        ];
        if self.base.starts_with("https://") {
            args.push("--tlsv1.3".to_owned());
            args.push("--proto".to_owned());
            args.push("=https".to_owned());
            if let Some(ca) = &self.ca {
                args.push("--cacert".to_owned());
                args.push(ca.clone());
            }
            if let Some(cert) = &self.cert {
                args.push("--cert".to_owned());
                args.push(cert.clone());
            }
            if let Some(key) = &self.key {
                args.push("--key".to_owned());
                args.push(key.clone());
            }
        } else {
            args.push("--proto".to_owned());
            args.push(
                if self.allow_insecure_http {
                    "=http"
                } else {
                    "=https"
                }
                .to_owned(),
            );
        }
        if with_body {
            args.push("--data-binary".to_owned());
            args.push("@-".to_owned());
        }
        args.push(format!("{}{}", self.base, path));
        args
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&[u8]>,
    ) -> Result<(u16, Vec<u8>), String> {
        let response = tempfile::NamedTempFile::new()
            .map_err(|error| format!("cannot create the object-storage response file: {error}"))?;
        let args = self.curl_args(method, path, response.path(), body.is_some());
        let result = self
            .runner
            .run(
                "curl",
                &args,
                RunOptions {
                    input: body.map(|bytes| bytes.to_vec()),
                    timeout_ms: Some(self.timeout_ms),
                    ..RunOptions::default()
                },
            )
            .await
            .map_err(|error| format!("object-storage request failed: {error}"))?;
        let status = result.stdout.trim().parse::<u16>().map_err(|_| {
            format!(
                "object-storage daemon returned no HTTP status: {}",
                result.stderr
            )
        })?;
        let bytes = tokio::fs::read(response.path()).await.unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(format!(
                "object-storage daemon {method} {path} returned {status}: {}",
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(300)
                    .collect::<String>()
            ));
        }
        Ok((status, bytes))
    }

    async fn list(&self, bucket: &str) -> Result<Vec<String>, String> {
        let (_, body) = self
            .request(
                "GET",
                &format!("/v1/planes/{}/list/{bucket}", self.plane),
                None,
            )
            .await?;
        parse_list_body(&body)
    }

    async fn read(&self, bucket: &str, relative: &str) -> Result<Option<Vec<u8>>, String> {
        let encoded = percent_encode_path(relative);
        match self
            .request(
                "GET",
                &format!("/v1/planes/{}/blobs/{bucket}/{encoded}", self.plane),
                None,
            )
            .await
        {
            Ok((_, body)) => Ok(Some(body)),
            Err(error) if error.contains(" returned 404") => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn parse_list_body(body: &[u8]) -> Result<Vec<String>, String> {
    let parsed: Value = serde_json::from_slice(body)
        .map_err(|error| format!("object-storage list response is not JSON: {error}"))?;
    Ok(parsed
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("relPath").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default())
}

fn percent_encode_path(value: &str) -> String {
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

fn build_blob_source<'a>(
    plane_config: &ObjectStoragePlaneConfig,
    timeout_ms: u64,
    runner: &'a dyn CommandRunner,
    plane: &str,
) -> Result<BlobSource<'a>, String> {
    let plane = normalize_plane(plane)?;
    if plane_config.daemon_url.is_some() {
        return RemoteVault::new(plane_config, plane, runner, timeout_ms).map(BlobSource::Remote);
    }
    if let Some(root) = &plane_config.root_dir {
        // Mirrors FsBlobStore::new_for_plane: each plane owns `<root>/<plane-dir>`.
        return Ok(BlobSource::Local(
            PathBuf::from(root).join(plane_dir(plane)?),
        ));
    }
    Err(format!(
        "object storage is not configured for plane {plane}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(id: &str, key: &str, hash: &str) -> ManifestObject {
        ManifestObject {
            id: id.to_owned(),
            execution_plane: "LIVE".to_owned(),
            bucket: "HOT".to_owned(),
            storage_key: key.to_owned(),
            sha256_hex: hash.to_owned(),
            byte_size: "10".to_owned(),
            chunk_size: 0,
            chunk_count: 0,
            kek_key_version: 1,
            wrapped_dek_hex: String::new(),
            dek_nonce_hex: String::new(),
            stream_nonce_prefix_hex: String::new(),
        }
    }

    #[test]
    fn parity_requires_an_exact_active_set() {
        let objects = vec![object("a", "k/a", "h1"), object("b", "k/b", "h2")];
        let manifest = build_object_storage_manifest(
            &objects,
            "LIVE",
            chrono::DateTime::parse_from_rfc3339("2026-11-06T00:00:00Z")
                .expect("date")
                .with_timezone(&chrono::Utc),
        );
        assert_eq!(manifest.execution_plane, "LIVE");
        assert_eq!(manifest.version, 2);
        assert!(compare_object_storage_manifest(&manifest, &objects).0);
        let mut missing = objects.clone();
        missing.pop();
        assert!(!compare_object_storage_manifest(&manifest, &missing).0);
        let mut changed = objects.clone();
        changed[0].storage_key = "k/other".to_owned();
        let (ok, detail) = compare_object_storage_manifest(&manifest, &changed);
        assert!(!ok);
        assert!(detail.contains("changed=1"));

        // A restored row stamped SANDBOX is a hard cross-plane mismatch against a LIVE manifest.
        let mut cross_plane = objects.clone();
        cross_plane[0].execution_plane = "SANDBOX".to_owned();
        let (ok, detail) = compare_object_storage_manifest(&manifest, &cross_plane);
        assert!(!ok);
        assert!(detail.contains("belongs to plane 'SANDBOX'"));
    }

    #[test]
    fn kek_keyring_parses_and_falls_back_to_the_highest_version() {
        let spec = format!("v1:{},v2:{}", "11".repeat(32), "22".repeat(32));
        let (keys, active) = parse_kek_keyring(&spec, 9).expect("keyring");
        assert_eq!(active, 2);
        assert_eq!(keys.len(), 2);
        let (_, active) = parse_kek_keyring(&spec, 1).expect("keyring");
        assert_eq!(active, 1);
        assert!(parse_kek_keyring("", 1).is_err());
        assert!(parse_kek_keyring(&format!("v1:{}", "00".repeat(32)), 1).is_err());
        assert!(parse_kek_keyring(&format!("v0:{}", "11".repeat(32)), 1).is_err());
    }

    #[test]
    fn the_kek_escrow_round_trips_per_plane_and_refuses_cross_plane_or_tampering() {
        let master = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let payload = r#"{"activeVersion":1,"executionPlane":"LIVE","keys":{"1":"11"}}"#;
        let sealed = seal_kek_escrow(master, "LIVE", payload).expect("seal");
        assert!(sealed.starts_with(OBJECT_STORAGE_ESCROW_MAGIC));
        assert_eq!(
            open_kek_escrow(master, "LIVE", &sealed).expect("open"),
            payload
        );
        assert!(
            open_kek_escrow(master, "SANDBOX", &sealed).is_err(),
            "a SANDBOX escrow key must not open a LIVE escrow"
        );
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(open_kek_escrow(master, "LIVE", &tampered).is_err());
        assert!(open_kek_escrow(master, "LIVE", b"short").is_err());

        let sandbox_payload = r#"{"activeVersion":1,"executionPlane":"SANDBOX","keys":{"1":"11"}}"#;
        let sandbox_sealed = seal_kek_escrow(master, "SANDBOX", sandbox_payload).expect("seal");
        assert_ne!(sealed, sandbox_sealed);
        assert_eq!(
            open_kek_escrow(master, "SANDBOX", &sandbox_sealed).expect("open"),
            sandbox_payload
        );
        assert!(open_kek_escrow(master, "LIVE", &sandbox_sealed).is_err());
        assert!(
            key_from_escrow_json(payload, 1, "SANDBOX").is_err(),
            "escrow payload executionPlane must match"
        );
    }

    fn sealed_pgos2(
        object_id: Uuid,
        plane: &str,
        plaintext: &[u8],
        raw_kek: &[u8; 32],
        corrupt: bool,
    ) -> (Vec<u8>, ActiveStorageObject) {
        let chunk_size = 4096usize;
        let chunks: Vec<&[u8]> = plaintext.chunks(chunk_size).collect();
        let dek = [9u8; 32];
        let prefix = [7u8; 7];
        let cipher = Aes256Gcm::new_from_slice(&dek).expect("dek");
        let mut stream = PGOS2_MAGIC.to_vec();
        stream.push(plane_byte(plane));
        for (index, chunk) in chunks.iter().enumerate() {
            let final_flag = index + 1 == chunks.len();
            let nonce = chunk_nonce(&prefix, index as u32, final_flag);
            let aad = plane_chunk_aad(plane, object_id, index as u32, final_flag);
            let mut sealed = cipher
                .encrypt(
                    &Nonce::from(nonce),
                    Payload {
                        msg: chunk,
                        aad: &aad,
                    },
                )
                .expect("chunk");
            if corrupt && index == 0 {
                let last = sealed.len() - 1;
                sealed[last] ^= 1;
            }
            stream.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
            stream.extend_from_slice(&sealed);
        }
        let dek_nonce = [3u8; 12];
        let plane_kek = derive_plane_kek(raw_kek, plane, 1).expect("plane kek");
        let kek_cipher = Aes256Gcm::new_from_slice(&plane_kek).expect("kek");
        let wrap_aad = plane_wrap_aad(plane, object_id, 1);
        let wrapped = kek_cipher
            .encrypt(
                &Nonce::from(dek_nonce),
                Payload {
                    msg: &dek,
                    aad: wrap_aad.as_bytes(),
                },
            )
            .expect("wrap");
        let metadata = ActiveStorageObject {
            id: object_id.to_string(),
            execution_plane: plane.to_owned(),
            bucket: "HOT".to_owned(),
            storage_key: "2026/11/a.v1.enc".to_owned(),
            sha256_hex: hex::encode(Sha256::digest(plaintext)),
            byte_size: plaintext.len().to_string(),
            chunk_size: chunk_size as u64,
            chunk_count: chunks.len() as u64,
            kek_key_version: 1,
            wrapped_dek_hex: hex::encode(wrapped),
            dek_nonce_hex: hex::encode(dek_nonce),
            stream_nonce_prefix_hex: hex::encode(prefix),
        };
        (stream, metadata)
    }

    #[test]
    fn pgos2_blobs_decrypt_and_reject_cross_plane_or_tampering() {
        let id = Uuid::new_v4();
        let plaintext: Vec<u8> = (0..10_000).map(|index| (index % 251) as u8).collect();
        let raw = [5u8; 32];
        let (stream, metadata) = sealed_pgos2(id, "LIVE", &plaintext, &raw, false);
        assert_eq!(
            decrypt_object(&metadata, &stream, &raw).expect("open"),
            plaintext
        );
        let (tampered, metadata) = sealed_pgos2(id, "LIVE", &plaintext, &raw, true);
        assert!(decrypt_object(&metadata, &tampered, &raw).is_err());
        let (stream, metadata) = sealed_pgos2(id, "LIVE", &plaintext, &raw, false);
        assert!(decrypt_object(&metadata, &stream, &[6u8; 32]).is_err());

        // A SANDBOX-plane pgos2 blob must not decrypt under LIVE metadata and vice versa.
        let (sandbox_stream, mut sandbox_meta) =
            sealed_pgos2(id, "SANDBOX", &plaintext, &raw, false);
        let mut wrong_plane_meta = sandbox_meta.clone();
        wrong_plane_meta.execution_plane = "LIVE".to_owned();
        assert!(decrypt_object(&wrong_plane_meta, &sandbox_stream, &raw).is_err());
        sandbox_meta.execution_plane = "SANDBOX".to_owned();
        assert_eq!(
            decrypt_object(&sandbox_meta, &sandbox_stream, &raw).expect("sandbox open"),
            plaintext
        );
        let (live_stream, live_meta) = sealed_pgos2(id, "LIVE", &plaintext, &raw, false);
        assert!(decrypt_object(&sandbox_meta, &live_stream, &raw).is_err());
        assert_eq!(
            decrypt_object(&live_meta, &live_stream, &raw).expect("live open"),
            plaintext
        );
    }

    #[test]
    fn legacy_pgos1_blobs_decrypt_on_live_only() {
        let id = Uuid::new_v4();
        let plaintext: Vec<u8> = (0..5_000).map(|index| (index % 251) as u8).collect();
        let raw = [3u8; 32];
        let chunk_size = 4096usize;
        let chunks: Vec<&[u8]> = plaintext.chunks(chunk_size).collect();
        let dek = [8u8; 32];
        let prefix = [4u8; 7];
        let cipher = Aes256Gcm::new_from_slice(&dek).expect("dek");
        let mut stream = PGOS1_LEGACY_MAGIC.to_vec();
        for (index, chunk) in chunks.iter().enumerate() {
            let final_flag = index + 1 == chunks.len();
            let sealed = cipher
                .encrypt(
                    &Nonce::from(chunk_nonce(&prefix, index as u32, final_flag)),
                    Payload {
                        msg: chunk,
                        aad: &legacy_chunk_aad(id, index as u32, final_flag),
                    },
                )
                .expect("chunk");
            stream.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
            stream.extend_from_slice(&sealed);
        }
        let dek_nonce = [6u8; 12];
        let kek_cipher = Aes256Gcm::new_from_slice(&raw).expect("kek");
        let wrapped = kek_cipher
            .encrypt(
                &Nonce::from(dek_nonce),
                Payload {
                    msg: &dek,
                    aad: legacy_wrap_aad(id, 1).as_bytes(),
                },
            )
            .expect("wrap");
        let metadata = ActiveStorageObject {
            id: id.to_string(),
            execution_plane: "LIVE".to_owned(),
            bucket: "HOT".to_owned(),
            storage_key: "2026/11/legacy.v1.enc".to_owned(),
            sha256_hex: hex::encode(Sha256::digest(&plaintext)),
            byte_size: plaintext.len().to_string(),
            chunk_size: chunk_size as u64,
            chunk_count: chunks.len() as u64,
            kek_key_version: 1,
            wrapped_dek_hex: hex::encode(wrapped),
            dek_nonce_hex: hex::encode(dek_nonce),
            stream_nonce_prefix_hex: hex::encode(prefix),
        };
        assert_eq!(
            decrypt_object(&metadata, &stream, &raw).expect("live legacy open"),
            plaintext
        );
        let mut sandbox_meta = metadata.clone();
        sandbox_meta.execution_plane = "SANDBOX".to_owned();
        assert!(decrypt_object(&sandbox_meta, &stream, &raw).is_err());
    }

    #[test]
    fn object_blob_manifest_and_escrow_keys_are_plane_scoped() {
        assert_eq!(
            object_blob_key("LIVE", "HOT", "2026/11/a.v1.enc"),
            "object-blobs/live/HOT/2026/11/a.v1.enc"
        );
        assert_eq!(
            object_blob_key("SANDBOX", "HOT", "2026/11/a.v1.enc"),
            "object-blobs/sandbox/HOT/2026/11/a.v1.enc"
        );
        assert_eq!(
            object_storage_manifest_key("LIVE"),
            "object-storage/live/active-manifest.json"
        );
        assert_eq!(
            object_storage_manifest_key("SANDBOX"),
            "object-storage/sandbox/active-manifest.json"
        );
        assert_eq!(
            object_storage_escrow_key_for_version("LIVE", 3),
            "object-storage/live/kek-escrow-v3.enc"
        );
        assert_eq!(
            object_storage_escrow_key_for_version("SANDBOX", 3),
            "object-storage/sandbox/kek-escrow-v3.enc"
        );
        assert_eq!(
            object_storage_escrow_key("SANDBOX"),
            "object-storage/sandbox/kek-escrow.enc"
        );
    }

    #[tokio::test]
    async fn restore_rejects_cross_plane_manifest_and_writes_only_the_requested_plane() {
        use crate::artifacts::{ArtifactRepository, MemoryArtifactStore, StoreKind};

        let master = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let store = Arc::new(MemoryArtifactStore::new(
            "primary-s3",
            "Primary S3 Bucket",
            StoreKind::S3,
        ));
        let repository = ArtifactRepository::new(vec![store.clone()]);
        let target = tempfile::tempdir().expect("target");
        let raw = [11u8; 32];
        let plaintext = b"plane scoped restore payload";
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-17T00:00:00Z")
            .expect("date")
            .with_timezone(&chrono::Utc);

        // Build matching LIVE and SANDBOX manifests/escrow/blobs in the same repository.
        for plane in ["LIVE", "SANDBOX"] {
            let id = Uuid::new_v4();
            let (stream, metadata) = sealed_pgos2(id, plane, plaintext, &raw, false);
            let object = ManifestObject {
                id: metadata.id.clone(),
                execution_plane: plane.to_owned(),
                bucket: "HOT".to_owned(),
                storage_key: metadata.storage_key.clone(),
                sha256_hex: metadata.sha256_hex.clone(),
                byte_size: metadata.byte_size.clone(),
                chunk_size: metadata.chunk_size,
                chunk_count: metadata.chunk_count,
                kek_key_version: metadata.kek_key_version,
                wrapped_dek_hex: metadata.wrapped_dek_hex.clone(),
                dek_nonce_hex: metadata.dek_nonce_hex.clone(),
                stream_nonce_prefix_hex: metadata.stream_nonce_prefix_hex.clone(),
            };
            let mut manifest =
                build_object_storage_manifest(std::slice::from_ref(&object), plane, now);
            sign_object_storage_manifest(master, &mut manifest).expect("sign manifest");
            store.put_object(
                &object_storage_manifest_key(plane),
                serde_json::to_vec(&manifest).expect("manifest json"),
            );
            store.put_object(&object_blob_key(plane, "HOT", &object.storage_key), stream);
            let payload = serde_json::json!({
                "activeVersion": 1,
                "executionPlane": plane,
                "keys": {"1": hex::encode(raw)},
            });
            let sealed = seal_kek_escrow(master, plane, &payload.to_string()).expect("escrow");
            store.put_object(&object_storage_escrow_key_for_version(plane, 1), sealed);
        }

        // Cross-plane escrow/manifest access is rejected.
        assert!(load_manifest_for_plane(&repository, "LIVE")
            .await
            .expect("load live")
            .is_some());

        // Tamper a LIVE manifest to claim SANDBOX plane: load/restore must reject it.
        let mut bad_manifest = build_object_storage_manifest(&[], "LIVE", now);
        bad_manifest.execution_plane = "SANDBOX".to_owned();
        store.put_object(
            &object_storage_manifest_key("LIVE"),
            serde_json::to_vec(&bad_manifest).expect("bad json"),
        );
        let error = restore_object_storage_plane(&repository, "LIVE", target.path(), master)
            .await
            .expect_err("cross-plane manifest");
        assert!(error.contains("PLANE_MISMATCH"), "{error}");

        // Restore SANDBOX only: only the sandbox subtree is written.
        let restored = restore_object_storage_plane(&repository, "SANDBOX", target.path(), master)
            .await
            .expect("restore sandbox");
        assert_eq!(restored.execution_plane, "SANDBOX");
        assert_eq!(restored.restored_objects, 1);
        assert!(target.path().join("sandbox/hot/2026/11/a.v1.enc").is_file());
        assert!(!target.path().join("live").exists());
    }
}
