//! Object & asset storage backup parity. Port of `deploy/backup-daemon/src/objectStorageBackup.ts`.
//!
//! The backup half copies every immutable HOT/COLD `*.v1.enc` blob the repository is missing,
//! checks that every restored `ACTIVE` control-plane row has its blob on the required tiers
//! (`object-storage/active-manifest.json`), seals the KEK keyring (per version and the legacy
//! all-version file) under the backup master key, and the restore drill half decrypts a bounded
//! random sample of `pgos1` blobs straight from the **backup repository** with the escrowed KEK and
//! verifies their recorded SHA-256.
//!
//! Blobs are read from `OBJECT_STORAGE_ROOT_DIR` when the vault is local, or from the mTLS daemon
//! (`OBJECT_STORAGE_DAEMON_URL`) with its CA/client certificate; QUARANTINE is never mirrored.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::artifacts::ArtifactRepository;
use crate::command_runner::{CommandRunner, RunOptions};
use crate::config::{object_storage_backup_configured, Config};
use crate::engine::build_psql_command;
use crate::pg_tools::{run_tool, sql_endpoint, PgCluster};
use crate::util::random_bytes;

pub const OBJECT_STORAGE_MANIFEST_KEY: &str = "object-storage/active-manifest.json";
pub const OBJECT_BLOB_PREFIX: &str = "object-blobs";
pub const OBJECT_STORAGE_ESCROW_KEY: &str = "object-storage/kek-escrow.enc";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManifestObject {
    pub id: String,
    pub bucket: String,
    #[serde(rename = "storageKey")]
    pub storage_key: String,
    #[serde(rename = "sha256Hex")]
    pub sha256_hex: String,
    #[serde(rename = "byteSize")]
    pub byte_size: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObjectStorageManifest {
    pub version: u32,
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
    pub count: usize,
    pub objects: Vec<ManifestObject>,
}

#[must_use]
pub fn build_object_storage_manifest(
    objects: &[ManifestObject],
    now: chrono::DateTime<chrono::Utc>,
) -> ObjectStorageManifest {
    ObjectStorageManifest {
        version: 1,
        generated_at: now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        count: objects.len(),
        objects: objects.to_vec(),
    }
}

/// Compare the restored active rows with the manifest captured at backup time.
#[must_use]
pub fn compare_object_storage_manifest(
    manifest: &ObjectStorageManifest,
    restored: &[ManifestObject],
) -> (bool, String) {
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
                "manifest matches {} restored ACTIVE object(s)",
                restored.len()
            ),
        )
    }
}

pub const OBJECT_STORAGE_EXISTS_QUERY: &str =
    "SELECT to_regclass('public.storage_objects') IS NOT NULL;";

pub const RESTORED_ACTIVE_REFS_QUERY: &str = "SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT id::text AS \"id\", bucket::text AS \"bucket\", storage_key AS \"storageKey\", sha256_hex AS \"sha256Hex\", byte_size::text AS \"byteSize\" FROM storage_objects WHERE status = 'ACTIVE') t;";

/// Reads the recorded manifest from the backup repository.
pub async fn load_manifest(
    repository: &ArtifactRepository,
) -> Result<Option<ObjectStorageManifest>, String> {
    let Some(raw) = repository.get_buffer(OBJECT_STORAGE_MANIFEST_KEY).await else {
        return Ok(None);
    };
    serde_json::from_slice(&raw)
        .map(Some)
        .map_err(|error| format!("object-storage active-manifest.json is unreadable: {error}"))
}

/// Parses the restored ACTIVE rows returned by [`RESTORED_ACTIVE_REFS_QUERY`].
pub fn parse_restored_objects(stdout: &str) -> Result<Vec<ManifestObject>, String> {
    let value: Value = serde_json::from_str(stdout.trim())
        .map_err(|error| format!("restored object query: {error}"))?;
    serde_json::from_value(value).map_err(|error| format!("restored object rows: {error}"))
}

/// The manifest parity half of the restore drill. Returns `None` when no manifest was recorded
/// (object storage was not configured at backup time).
pub async fn verify_manifest_parity(
    repository: &Arc<ArtifactRepository>,
    restored: &[ManifestObject],
) -> Result<Option<(bool, String)>, String> {
    let Some(manifest) = load_manifest(repository).await? else {
        return Ok(None);
    };
    Ok(Some(compare_object_storage_manifest(&manifest, restored)))
}

// ---------------------------------------------------------------------------
// Object & asset storage backup: blob copy, KEK escrow and drill decryption
// Port of the non-manifest half of `deploy/backup-daemon/src/objectStorageBackup.ts`.
// ---------------------------------------------------------------------------

pub const OBJECT_STORAGE_ESCROW_MAGIC: &[u8] = b"PGOSESC1";
const ESCROW_IV_BYTES: usize = 12;
const ESCROW_TAG_BYTES: usize = 16;
pub const PGOS1_MAGIC: &[u8] = b"pgos1";
const PGOS1_MIN_CHUNK: usize = 4 * 1024;
const PGOS1_MAX_CHUNK: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveStorageObject {
    pub id: String,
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
    pub reason: Option<String>,
}

pub const ACTIVE_OBJECTS_QUERY: &str = "SELECT COALESCE(json_agg(row_to_json(t) ORDER BY t.\"createdAt\"), '[]'::json)::text FROM (SELECT id::text AS \"id\", bucket::text AS \"bucket\", storage_key AS \"storageKey\", sha256_hex AS \"sha256Hex\", byte_size::text AS \"byteSize\", chunk_size_bytes AS \"chunkSize\", chunk_count AS \"chunkCount\", kek_key_version AS \"kekKeyVersion\", encode(wrapped_dek, 'hex') AS \"wrappedDekHex\", encode(dek_nonce, 'hex') AS \"dekNonceHex\", encode(stream_nonce_prefix, 'hex') AS \"streamNoncePrefixHex\", created_at::text AS \"createdAt\" FROM storage_objects WHERE status = 'ACTIVE') t;";
#[must_use]
pub fn sample_query(limit: u32) -> String {
    format!(
        "SELECT COALESCE(json_agg(row_to_json(t)), '[]'::json)::text FROM (SELECT id::text AS \"id\", bucket::text AS \"bucket\", storage_key AS \"storageKey\", sha256_hex AS \"sha256Hex\", byte_size::text AS \"byteSize\", chunk_size_bytes AS \"chunkSize\", chunk_count AS \"chunkCount\", kek_key_version AS \"kekKeyVersion\", encode(wrapped_dek, 'hex') AS \"wrappedDekHex\", encode(dek_nonce, 'hex') AS \"dekNonceHex\", encode(stream_nonce_prefix, 'hex') AS \"streamNoncePrefixHex\" FROM storage_objects WHERE status = 'ACTIVE' ORDER BY random() LIMIT {limit}) t;"
    )
}

#[must_use]
pub fn object_blob_key(bucket: &str, storage_key: &str) -> String {
    format!("{OBJECT_BLOB_PREFIX}/{bucket}/{storage_key}")
}

#[must_use]
pub fn object_storage_escrow_key_for_version(version: u32) -> String {
    format!("object-storage/kek-escrow-v{version}.enc")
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
            return Err(format!("invalid OBJECT_STORAGE_KEK_KEYRING entry: {entry}"));
        };
        let version = version
            .trim()
            .strip_prefix('v')
            .or_else(|| version.trim().strip_prefix('V'))
            .unwrap_or(version.trim())
            .parse::<u32>()
            .map_err(|_| format!("invalid OBJECT_STORAGE_KEK_KEYRING version: {version}"))?;
        if version == 0 {
            return Err(format!(
                "invalid OBJECT_STORAGE_KEK_KEYRING version: {version}"
            ));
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

fn escrow_key(master_hex: &str) -> Result<[u8; 32], String> {
    let master = crate::crypto::master_key_from_hex(master_hex)
        .map_err(|error| format!("BACKUP_ENCRYPTION_KEY_HEX: {error}"))?;
    let hkdf = Hkdf::<Sha256>::new(Some(b"object-storage-kek-escrow"), &master);
    let mut key = [0_u8; 32];
    hkdf.expand(b"kek-escrow", &mut key)
        .map_err(|_| "HKDF output length is invalid".to_owned())?;
    Ok(key)
}

/// Self-describing escrow envelope: magic | iv | ciphertext | tag. Port of `sealKekEscrow`.
pub fn seal_kek_escrow(master_hex: &str, keyring_json: &str) -> Result<Vec<u8>, String> {
    let key = escrow_key(master_hex)?;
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

/// Opens an escrow envelope. Port of `openKekEscrow`.
pub fn open_kek_escrow(master_hex: &str, envelope: &[u8]) -> Result<String, String> {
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
    let key = escrow_key(master_hex)?;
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

/// Reads the escrowed KEK for one version, falling back to the legacy all-version file.
pub async fn escrow_key_for_version(
    repository: &ArtifactRepository,
    master_hex: &str,
    version: u32,
) -> Result<[u8; 32], String> {
    let per_version = object_storage_escrow_key_for_version(version);
    let per_version_envelope = repository
        .get_buffer_verified(&per_version, |value| {
            open_kek_escrow(master_hex, value).map(|_| ())
        })
        .await
        .ok()
        .flatten();
    if let Some(envelope) = per_version_envelope {
        let json = open_kek_escrow(master_hex, &envelope)?;
        return key_from_escrow_json(&json, version);
    }
    let envelope = repository
        .get_buffer_verified(OBJECT_STORAGE_ESCROW_KEY, |value| {
            open_kek_escrow(master_hex, value).map(|_| ())
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| format!("the backup repository has no escrow for KEK version {version}"))?;
    let json = open_kek_escrow(master_hex, &envelope)?;
    key_from_escrow_json(&json, version)
}

fn key_from_escrow_json(json: &str, version: u32) -> Result<[u8; 32], String> {
    let parsed: Value = serde_json::from_str(json)
        .map_err(|error| format!("escrow payload is unreadable: {error}"))?;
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

fn chunk_nonce(prefix: &[u8; 7], index: u32, final_flag: bool) -> [u8; 12] {
    let mut nonce = [0_u8; 12];
    nonce[..7].copy_from_slice(prefix);
    nonce[7..11].copy_from_slice(&index.to_be_bytes());
    nonce[11] = u8::from(final_flag);
    nonce
}

fn chunk_aad(object_id: Uuid, index: u32, final_flag: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(21);
    aad.extend_from_slice(object_id.as_bytes());
    aad.extend_from_slice(&index.to_be_bytes());
    aad.push(u8::from(final_flag));
    aad
}

/// Decrypts a `pgos1` blob with the row metadata and verifies size and SHA-256. Port of
/// `decryptPgos1ToBuffer` (the Rust object-storage engine's wire format).
///
/// The blob itself is fetched by the caller; this function only unwraps the DEK and authenticates
/// every frame.
pub fn decrypt_object(
    object: &ActiveStorageObject,
    stream: &[u8],
    key: &[u8; 32],
) -> Result<Vec<u8>, String> {
    if stream.len() < PGOS1_MAGIC.len() || !stream.starts_with(PGOS1_MAGIC) {
        return Err("missing pgos1 magic".to_owned());
    }
    let chunk_size = object.chunk_size as usize;
    if !(PGOS1_MIN_CHUNK..=PGOS1_MAX_CHUNK).contains(&chunk_size) {
        return Err(format!("chunk size {chunk_size} is outside 4 KiB..16 MiB"));
    }
    let object_id =
        Uuid::parse_str(&object.id).map_err(|_| "object id is not a UUID".to_owned())?;
    let wrapped =
        hex::decode(&object.wrapped_dek_hex).map_err(|_| "wrapped DEK is not hex".to_owned())?;
    let dek_nonce =
        hex::decode(&object.dek_nonce_hex).map_err(|_| "DEK nonce is not hex".to_owned())?;
    let prefix = hex::decode(&object.stream_nonce_prefix_hex)
        .map_err(|_| "stream nonce prefix is not hex".to_owned())?;
    if dek_nonce.len() != 12 || prefix.len() != 7 {
        return Err("pgos1 metadata has an invalid nonce".to_owned());
    }
    let mut nonce = [0_u8; 12];
    nonce.copy_from_slice(&dek_nonce);
    let kek = Aes256Gcm::new_from_slice(key).map_err(|_| "invalid KEK".to_owned())?;
    let wrap_aad = format!("dek:{object_id}:v{}", object.kek_key_version);
    let dek = kek
        .decrypt(
            &Nonce::from(nonce),
            Payload {
                msg: &wrapped,
                aad: wrap_aad.as_bytes(),
            },
        )
        .map_err(|_| "pgos1 wrapped DEK authentication failed".to_owned())?;
    let cipher = Aes256Gcm::new_from_slice(&dek).map_err(|_| "invalid DEK".to_owned())?;
    let mut prefix_array = [0_u8; 7];
    prefix_array.copy_from_slice(&prefix);
    let mut offset = PGOS1_MAGIC.len();
    // The stored size comes from a restored row; never preallocate more than the pgos1 reader's
    // 8 MiB cap for a corrupt/malicious value (Campaign v2 R8).
    let mut plaintext: Vec<u8> = Vec::with_capacity(
        object
            .byte_size
            .parse::<usize>()
            .unwrap_or_default()
            .min(8 * 1024 * 1024),
    );
    for index in 0..object.chunk_count {
        if offset + 4 > stream.len() {
            return Err("pgos1 stream is truncated".to_owned());
        }
        let plain_len = u32::from_be_bytes(
            stream[offset..offset + 4]
                .try_into()
                .map_err(|_| "pgos1 frame header is malformed".to_owned())?,
        ) as usize;
        offset += 4;
        if plain_len > PGOS1_MAX_CHUNK {
            return Err(format!("pgos1 frame of {plain_len} bytes exceeds 16 MiB"));
        }
        let sealed_len = plain_len + 16;
        if offset + sealed_len > stream.len() {
            return Err("pgos1 stream is truncated".to_owned());
        }
        let sealed = &stream[offset..offset + sealed_len];
        offset += sealed_len;
        let final_flag = index + 1 == object.chunk_count;
        let nonce = chunk_nonce(&prefix_array, index as u32, final_flag);
        let aad = chunk_aad(object_id, index as u32, final_flag);
        let chunk = cipher
            .decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: sealed,
                    aad: &aad,
                },
            )
            .map_err(|_| "pgos1 authentication failed".to_owned())?;
        plaintext.extend_from_slice(&chunk);
    }
    if offset != stream.len() {
        return Err("pgos1 stream is truncated".to_owned());
    }
    let expected_size = object
        .byte_size
        .parse::<u64>()
        .map_err(|_| "stored byte size is not a number".to_owned())?;
    if plaintext.len() as u64 != expected_size {
        return Err("pgos1 plaintext size does not match metadata".to_owned());
    }
    if hex::encode(Sha256::digest(&plaintext)) != object.sha256_hex {
        return Err("pgos1 plaintext SHA-256 does not match metadata".to_owned());
    }
    Ok(plaintext)
}

/// Main entry point: copies every `*.v1.enc` blob the repository is missing, checks ACTIVE-row
/// parity, records the manifest and escrows every KEK version. Mirrors
/// `syncObjectStorageBackup`.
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
    // A configured but unusable vault (bad TLS material, plain http in production) must fail the
    // backup, never silently skip the object half.
    let source = build_blob_source(config, runner)
        .map_err(|reason| format!("OBJECT_STORAGE_BACKUP_CONFIG: {reason}"))?;
    let Some(active) = fetch_active_objects(config, runner).await? else {
        tracing::warn!("the database has no storage_objects table yet; object backup skipped");
        return Ok(ObjectStorageSyncResult {
            enabled: false,
            reason: Some("schema does not contain storage_objects".to_owned()),
            ..ObjectStorageSyncResult::default()
        });
    };

    let mut copied_blobs = 0usize;
    let mut scanned_blobs = 0usize;
    // TS copies HOT and COLD only: quarantine holds rejected evidence and must not be mirrored
    // into the backup repository as a valid object.
    for bucket in ["HOT", "COLD"] {
        let blobs = source.list(bucket).await?;
        for relative in blobs {
            if !relative.ends_with(".v1.enc") {
                continue;
            }
            scanned_blobs += 1;
            let key = object_blob_key(bucket, &relative);
            let missing = repository.missing_stores(&key).await;
            if missing.is_empty() {
                continue;
            }
            let Some(bytes) = source.read(bucket, &relative).await? else {
                return Err(format!(
                    "OBJECT_STORAGE_BACKUP_SOURCE_MISSING: the vault lists {bucket}/{relative} but cannot read it"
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
            let key = object_blob_key(&object.bucket, &object.storage_key);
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
                "OBJECT_STORAGE_BACKUP_PARITY_ERROR: {} ACTIVE storage object(s) have no blob in the backup repository (first: {})",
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
            bucket: object.bucket.clone(),
            storage_key: object.storage_key.clone(),
            sha256_hex: object.sha256_hex.clone(),
            byte_size: object.byte_size.clone(),
        })
        .collect();
    let manifest_bytes = serde_json::to_vec(&build_object_storage_manifest(&manifest_objects, now))
        .map_err(|error| format!("cannot serialise the object manifest: {error}"))?;
    repository
        .put_buffer(OBJECT_STORAGE_MANIFEST_KEY, &manifest_bytes, None)
        .await
        .map_err(|error| error.message)?;

    let (keys, active_version) = parse_kek_keyring(
        &config.object_storage_kek_keyring,
        config.object_storage_active_kek_version,
    )?;
    for (version, hex) in &keys {
        let mut single = serde_json::Map::new();
        single.insert(version.to_string(), serde_json::json!(hex));
        let payload = serde_json::json!({"activeVersion": version, "keys": single});
        let sealed = seal_kek_escrow(&config.encryption_key_hex, &payload.to_string())?;
        repository
            .put_buffer(
                &object_storage_escrow_key_for_version(*version),
                &sealed,
                None,
            )
            .await
            .map_err(|error| error.message)?;
    }
    let mut legacy_keys = serde_json::Map::new();
    for (version, hex) in &keys {
        legacy_keys.insert(version.to_string(), serde_json::json!(hex));
    }
    let legacy = serde_json::json!({"activeVersion": active_version, "keys": legacy_keys});
    let sealed = seal_kek_escrow(&config.encryption_key_hex, &legacy.to_string())?;
    repository
        .put_buffer(OBJECT_STORAGE_ESCROW_KEY, &sealed, None)
        .await
        .map_err(|error| error.message)?;

    Ok(ObjectStorageSyncResult {
        enabled: true,
        copied_blobs,
        scanned_blobs,
        active_objects: active.len(),
        reason: None,
    })
}

async fn fetch_active_objects(
    config: &Config,
    runner: &dyn CommandRunner,
) -> Result<Option<Vec<ActiveStorageObject>>, String> {
    let present = psql(config, runner, OBJECT_STORAGE_EXISTS_QUERY).await?;
    if present.trim() != "t" && present.trim() != "true" {
        return Ok(None);
    }
    let raw = psql(config, runner, ACTIVE_OBJECTS_QUERY).await?;
    let parsed = parse_active_objects(&raw)?;
    Ok(Some(parsed))
}

async fn psql(config: &Config, runner: &dyn CommandRunner, sql: &str) -> Result<String, String> {
    let endpoint = sql_endpoint(config, PgCluster::Core);
    let command = build_psql_command(
        config,
        sql,
        &config.pg_primary_db_name,
        &endpoint,
        &endpoint.user,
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
    ca: Option<String>,
    cert: Option<String>,
    key: Option<String>,
    allow_insecure_http: bool,
    timeout_ms: u64,
}

impl<'a> RemoteVault<'a> {
    fn new(config: &Config, runner: &'a dyn CommandRunner) -> Result<Self, String> {
        let Some(raw) = config.object_storage_daemon_url.as_deref() else {
            return Err("OBJECT_STORAGE_DAEMON_URL is not configured".to_owned());
        };
        let base = raw.trim().trim_end_matches('/').to_owned();
        let https = base.starts_with("https://");
        let http = base.starts_with("http://");
        if !https && !http {
            return Err(format!("OBJECT_STORAGE_DAEMON_URL is not a URL: {base}"));
        }
        if http && !config.object_storage_allow_insecure_http {
            return Err(
                "OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN: the shared vault must use mTLS; set \
                 OBJECT_STORAGE_ALLOW_INSECURE_HTTP=true only for an isolated local deployment"
                    .to_owned(),
            );
        }
        if https
            && (config.object_storage_tls_ca_path.is_none()
                || config.object_storage_tls_client_cert_path.is_none()
                || config.object_storage_tls_client_key_path.is_none())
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
            ca: config.object_storage_tls_ca_path.clone(),
            cert: config.object_storage_tls_client_cert_path.clone(),
            key: config.object_storage_tls_client_key_path.clone(),
            allow_insecure_http: config.object_storage_allow_insecure_http,
            timeout_ms: config.command_timeout_ms,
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
            .request("GET", &format!("/v1/list/{bucket}"), None)
            .await?;
        parse_list_body(&body)
    }

    async fn read(&self, bucket: &str, relative: &str) -> Result<Option<Vec<u8>>, String> {
        let encoded = percent_encode_path(relative);
        match self
            .request("GET", &format!("/v1/blobs/{bucket}/{encoded}"), None)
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
    config: &Config,
    runner: &'a dyn CommandRunner,
) -> Result<BlobSource<'a>, String> {
    if config.object_storage_daemon_url.is_some() {
        return RemoteVault::new(config, runner).map(BlobSource::Remote);
    }
    if let Some(root) = &config.object_storage_root_dir {
        return Ok(BlobSource::Local(PathBuf::from(root)));
    }
    Err("object storage is not configured on the backup daemon".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(id: &str, key: &str, hash: &str) -> ManifestObject {
        ManifestObject {
            id: id.to_owned(),
            bucket: "HOT".to_owned(),
            storage_key: key.to_owned(),
            sha256_hex: hash.to_owned(),
            byte_size: "10".to_owned(),
        }
    }

    #[test]
    fn parity_requires_an_exact_active_set() {
        let objects = vec![object("a", "k/a", "h1"), object("b", "k/b", "h2")];
        let manifest = build_object_storage_manifest(
            &objects,
            chrono::DateTime::parse_from_rfc3339("2026-11-06T00:00:00Z")
                .expect("date")
                .with_timezone(&chrono::Utc),
        );
        assert!(compare_object_storage_manifest(&manifest, &objects).0);
        let mut missing = objects.clone();
        missing.pop();
        assert!(!compare_object_storage_manifest(&manifest, &missing).0);
        let mut changed = objects.clone();
        changed[0].storage_key = "k/other".to_owned();
        let (ok, detail) = compare_object_storage_manifest(&manifest, &changed);
        assert!(!ok);
        assert!(detail.contains("changed=1"));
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
    fn the_kek_escrow_round_trips_and_refuses_tampering() {
        let master = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let payload = r#"{"activeVersion":1,"keys":{"1":"11"}}"#;
        let sealed = seal_kek_escrow(master, payload).expect("seal");
        assert!(sealed.starts_with(OBJECT_STORAGE_ESCROW_MAGIC));
        assert_eq!(open_kek_escrow(master, &sealed).expect("open"), payload);
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(open_kek_escrow(master, &tampered).is_err());
        assert!(open_kek_escrow(master, b"short").is_err());
    }

    fn sealed_pgos1(
        object_id: Uuid,
        plaintext: &[u8],
        kek: &[u8; 32],
        corrupt: bool,
    ) -> (Vec<u8>, ActiveStorageObject) {
        let chunk_size = 4096usize;
        let chunks: Vec<&[u8]> = plaintext.chunks(chunk_size).collect();
        let dek = [9u8; 32];
        let prefix = [7u8; 7];
        let cipher = Aes256Gcm::new_from_slice(&dek).expect("dek");
        let mut stream = PGOS1_MAGIC.to_vec();
        for (index, chunk) in chunks.iter().enumerate() {
            let final_flag = index + 1 == chunks.len();
            let nonce = chunk_nonce(&prefix, index as u32, final_flag);
            let aad = chunk_aad(object_id, index as u32, final_flag);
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
        let kek_cipher = Aes256Gcm::new_from_slice(kek).expect("kek");
        let wrap_aad = format!("dek:{object_id}:v1");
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
    fn pgos1_blobs_decrypt_and_verify_their_metadata() {
        let id = Uuid::new_v4();
        let plaintext: Vec<u8> = (0..10_000).map(|index| (index % 251) as u8).collect();
        let kek = [5u8; 32];
        let (stream, metadata) = sealed_pgos1(id, &plaintext, &kek, false);
        assert_eq!(
            decrypt_object(&metadata, &stream, &kek).expect("open"),
            plaintext
        );
        let (tampered, metadata) = sealed_pgos1(id, &plaintext, &kek, true);
        assert!(decrypt_object(&metadata, &tampered, &kek).is_err());
        let (stream, metadata) = sealed_pgos1(id, &plaintext, &kek, false);
        assert!(decrypt_object(&metadata, &stream, &[6u8; 32]).is_err());
        assert!(decrypt_object(&metadata, b"not-pgos1", &kek).is_err());
    }

    #[test]
    fn object_blob_keys_are_tenant_and_bucket_scoped() {
        assert_eq!(
            object_blob_key("HOT", "2026/11/a.v1.enc"),
            "object-blobs/HOT/2026/11/a.v1.enc"
        );
        assert_eq!(
            object_storage_escrow_key_for_version(3),
            "object-storage/kek-escrow-v3.enc"
        );
    }
}
