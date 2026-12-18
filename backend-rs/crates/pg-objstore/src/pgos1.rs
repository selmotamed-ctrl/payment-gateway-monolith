//! `pgos1` / `pgos2` object envelopes.
//!
//! New blobs use `pgos2`: magic `pgos2` | plane tag (`L` Live / `S` Sandbox) | frames
//! `u32be(len) | ciphertext | tag(16)`; chunk nonce `prefix[0..7] | u32be(index) | u8(final)`;
//! chunk AAD `pgw-object-storage:pgos2:<plane>|uuidBytes(objectId)|u32be(index)|u8(final)`; DEK
//! wrapped under the plane-derived active KEK with AAD
//! `pgw-object-storage:pgos2:<plane>:dek:<objectId>:v<N>`.
//!
//! The legacy `pgos1` envelope (TS writer) is still readable on the LIVE plane with the raw
//! configured keyring (`AAD uuidBytes|u32be(index)|u8(final)`, wrap AAD `dek:<objectId>:v<N>`).
//! Legacy blobs cannot be opened on the SANDBOX plane: the Sandbox is rebuildable and its storage
//! must never be able to decrypt old exported Live ciphertext.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::plane::{derive_plane_kek, plane_env_name, ExecutionPlane};

const LEGACY_MAGIC: &[u8; 5] = b"pgos1";
const MAGIC: &[u8; 5] = b"pgos2";
pub const PGOS2_MAGIC: &[u8; 5] = MAGIC;
pub const PGOS1_LEGACY_MAGIC: &[u8; 5] = LEGACY_MAGIC;
pub const DEFAULT_CHUNK_SIZE: usize = 64 * 1024;
pub const MIN_CHUNK_SIZE: usize = 4 * 1024;
pub const MAX_CHUNK_SIZE: usize = 16 * 1024 * 1024;
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pgos1Error {
    EmptyPayload,
    InvalidMagic,
    InvalidChunkSize(usize),
    FrameTooLarge(usize),
    Truncated,
    UnknownKek(u32),
    Crypto,
    SizeMismatch,
    HashMismatch,
    PlaneMismatch {
        expected: ExecutionPlane,
        actual: ExecutionPlane,
    },
    LegacyPlaneRejected,
    BadKeyring(String),
    Io(String),
}

impl std::fmt::Display for Pgos1Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyPayload => f.write_str("refusing to encrypt an empty payload"),
            Self::InvalidMagic => f.write_str("missing pgos2/pgos1 magic"),
            Self::InvalidChunkSize(size) => write!(f, "chunk size {size} is outside 4 KiB..16 MiB"),
            Self::FrameTooLarge(size) => write!(f, "object frame of {size} bytes exceeds 16 MiB"),
            Self::Truncated => f.write_str("object stream is truncated"),
            Self::UnknownKek(version) => write!(f, "KEK version {version} is not in the keyring"),
            Self::Crypto => f.write_str("object authentication failed"),
            Self::SizeMismatch => f.write_str("object plaintext size does not match metadata"),
            Self::HashMismatch => f.write_str("object plaintext SHA-256 does not match metadata"),
            Self::PlaneMismatch { expected, actual } => write!(
                f,
                "execution-plane mismatch: keyring is {expected} but the blob is {actual}"
            ),
            Self::LegacyPlaneRejected => {
                f.write_str("legacy pgos1 blobs cannot be decrypted on the SANDBOX plane")
            }
            Self::BadKeyring(message) => write!(f, "{message}"),
            Self::Io(message) => write!(f, "object I/O error: {message}"),
        }
    }
}

impl std::error::Error for Pgos1Error {}

/// Parsed `OBJECT_STORAGE_KEK_KEYRING="v1:<64hex>,v2:<64hex>"` for one execution plane.
///
/// The configured raw keys are retained for legacy `pgos1` reads on LIVE; all new encryption and
/// `pgos2` decryption use per-plane HKDF-derived keys (or the explicit per-plane keyring when
/// `OBJECT_STORAGE_<PLANE>_KEK_KEYRING` is set).
#[derive(Debug, Clone)]
pub struct KekKeyring {
    plane: ExecutionPlane,
    keys: BTreeMap<u32, [u8; 32]>,
    legacy_keys: BTreeMap<u32, [u8; 32]>,
    active: u32,
    explicit_plane_keyring: bool,
}

fn parse_raw_keyring(
    spec: &str,
    active: Option<u32>,
) -> Result<(BTreeMap<u32, [u8; 32]>, u32), Pgos1Error> {
    let mut keys = BTreeMap::new();
    for entry in spec.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((version, hex_key)) = entry.split_once(':') else {
            return Err(Pgos1Error::BadKeyring(
                "each keyring entry must be v<N>:<64 hex characters>".to_owned(),
            ));
        };
        let version = version
            .trim()
            .strip_prefix('v')
            .and_then(|value| value.parse::<u32>().ok())
            .ok_or_else(|| {
                Pgos1Error::BadKeyring("keyring version must look like v1".to_owned())
            })?;
        let bytes = hex::decode(hex_key.trim()).map_err(|_| {
            Pgos1Error::BadKeyring("keyring keys must be 32-byte hex strings".to_owned())
        })?;
        let key: [u8; 32] = bytes.try_into().map_err(|_| {
            Pgos1Error::BadKeyring("keyring keys must be 32-byte hex strings".to_owned())
        })?;
        keys.insert(version, key);
    }
    if keys.is_empty() {
        return Err(Pgos1Error::BadKeyring("keyring is empty".to_owned()));
    }
    let active = match active {
        Some(active) => active,
        None => keys
            .keys()
            .next_back()
            .copied()
            .ok_or_else(|| Pgos1Error::BadKeyring("keyring is empty".to_owned()))?,
    };
    if !keys.contains_key(&active) {
        return Err(Pgos1Error::BadKeyring(format!(
            "active KEK version {active} is not in the keyring"
        )));
    }
    for (version, key) in &keys {
        if key.iter().all(|byte| *byte == 0) {
            return Err(Pgos1Error::BadKeyring(format!(
                "KEK v{version} is all zeroes"
            )));
        }
    }
    Ok((keys, active))
}

fn env_text(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

impl KekKeyring {
    /// Parse the process keyring for the current execution plane.
    ///
    /// If `OBJECT_STORAGE_<PLANE>_KEK_KEYRING` is set it overrides the supplied shared/legacy
    /// `spec` (optionally with `OBJECT_STORAGE_<PLANE>_ACTIVE_KEK_VERSION`). The configured keys are
    /// domain-separated per plane with HKDF. In production the shared
    /// `OBJECT_STORAGE_KEK_KEYRING` fallback is refused: each plane must receive its own explicit
    /// per-plane keyring. The shared fallback remains only for local/development/test runs.
    pub fn parse(spec: &str, active: Option<u32>) -> Result<Self, Pgos1Error> {
        let plane = ExecutionPlane::from_env();
        let production = std::env::var("NODE_ENV").as_deref() == Ok("production");
        Self::parse_with(spec, active, plane, production, env_text)
    }

    /// Deterministic environment-independent parser used by tests and embedders.
    ///
    /// `lookup` returns a trimmed non-empty value for an environment variable name, mirroring
    /// [`env_text`]. When `production` is true an explicit `OBJECT_STORAGE_<PLANE>_KEK_KEYRING` is
    /// mandatory; the legacy shared `spec` fallback fails closed.
    pub fn parse_with<F>(
        spec: &str,
        active: Option<u32>,
        plane: ExecutionPlane,
        production: bool,
        lookup: F,
    ) -> Result<Self, Pgos1Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        let explicit_key = lookup(&plane_env_name("OBJECT_STORAGE", plane, "KEK_KEYRING"));
        let explicit_active = lookup(&plane_env_name(
            "OBJECT_STORAGE",
            plane,
            "ACTIVE_KEK_VERSION",
        ))
        .and_then(|value| value.parse::<u32>().ok());
        let (spec_to_use, active_to_use, explicit) = match explicit_key {
            Some(explicit) => (explicit, explicit_active.or(active), true),
            None if production => {
                return Err(Pgos1Error::BadKeyring(format!(
                    "OBJECT_STORAGE_{}_KEK_KEYRING is required in production; the shared OBJECT_STORAGE_KEK_KEYRING fallback is disabled",
                    plane.as_str()
                )));
            }
            None => (spec.to_owned(), active, false),
        };
        Self::parse_for_plane(&spec_to_use, active_to_use, plane, explicit)
    }

    /// Deterministic constructor for one plane. `explicit_plane_keyring` marks that the supplied
    /// spec already came from a plane-specific secret (used by the backup daemon to decide whether
    /// production policy is satisfied).
    pub fn parse_for_plane(
        spec: &str,
        active: Option<u32>,
        plane: ExecutionPlane,
        explicit_plane_keyring: bool,
    ) -> Result<Self, Pgos1Error> {
        let (raw_keys, active) = parse_raw_keyring(spec, active)?;
        let mut keys = BTreeMap::new();
        for (version, raw) in &raw_keys {
            let derived = derive_plane_kek(raw, plane, *version).map_err(Pgos1Error::BadKeyring)?;
            keys.insert(*version, derived);
        }
        Ok(Self {
            plane,
            keys,
            legacy_keys: raw_keys,
            active,
            explicit_plane_keyring,
        })
    }

    /// Build a keyring from already-decoded raw hex keys (used by the backup daemon after it
    /// parses its plane configuration).
    pub fn from_raw_hex_keys(
        raw_keys: &BTreeMap<u32, String>,
        active: u32,
        plane: ExecutionPlane,
        explicit_plane_keyring: bool,
    ) -> Result<Self, Pgos1Error> {
        let mut raw = BTreeMap::new();
        for (version, value) in raw_keys {
            let bytes = hex::decode(value.trim()).map_err(|_| {
                Pgos1Error::BadKeyring(format!("KEK v{version} is not a 32-byte hex key"))
            })?;
            let key: [u8; 32] = bytes
                .try_into()
                .map_err(|_| Pgos1Error::BadKeyring(format!("KEK v{version} is not 32 bytes")))?;
            raw.insert(*version, key);
        }
        let mut keys = BTreeMap::new();
        for (version, key) in &raw {
            keys.insert(
                *version,
                derive_plane_kek(key, plane, *version).map_err(Pgos1Error::BadKeyring)?,
            );
        }
        Ok(Self {
            plane,
            keys,
            legacy_keys: raw,
            active,
            explicit_plane_keyring,
        })
    }

    #[must_use]
    pub fn active_version(&self) -> u32 {
        self.active
    }

    #[must_use]
    pub fn plane(&self) -> ExecutionPlane {
        self.plane
    }

    #[must_use]
    pub fn is_explicit_plane_keyring(&self) -> bool {
        self.explicit_plane_keyring
    }

    fn key(&self, version: u32) -> Result<[u8; 32], Pgos1Error> {
        self.keys
            .get(&version)
            .copied()
            .ok_or(Pgos1Error::UnknownKek(version))
    }

    fn legacy_key(&self, version: u32) -> Result<[u8; 32], Pgos1Error> {
        self.legacy_keys
            .get(&version)
            .copied()
            .ok_or(Pgos1Error::UnknownKek(version))
    }
}

/// The development fallback `SHA-256(DATABASE_URL)`. Refused in production by the caller.
#[must_use]
pub fn dev_kek_from_database_url(database_url: &str) -> [u8; 32] {
    let digest = Sha256::digest(database_url.as_bytes());
    let mut key = [0_u8; 32];
    key.copy_from_slice(&digest);
    key
}

/// Everything the control plane stores next to a `pgos1` blob.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectCryptoMetadata {
    pub kek_version: u32,
    pub wrapped_dek: String,
    pub dek_nonce: String,
    pub stream_prefix: String,
    pub chunk_size: u64,
    pub chunk_count: u64,
    pub plaintext_sha256: String,
    pub plaintext_size: u64,
}

/// Encrypt `plaintext` into a plane-bound `pgos2` stream; returns the bytes and metadata.
pub fn seal_pgos1(
    object_id: Uuid,
    plaintext: &[u8],
    keyring: &KekKeyring,
    chunk_size: Option<usize>,
) -> Result<(Vec<u8>, ObjectCryptoMetadata), Pgos1Error> {
    if plaintext.is_empty() {
        return Err(Pgos1Error::EmptyPayload);
    }
    let chunk_size = chunk_size.unwrap_or(DEFAULT_CHUNK_SIZE);
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(Pgos1Error::InvalidChunkSize(chunk_size));
    }
    let plane = keyring.plane();
    let mut dek = Zeroizing::new([0_u8; 32]);
    rand::rng().fill_bytes(&mut dek[..]);
    let mut prefix = [0_u8; 7];
    rand::rng().fill_bytes(&mut prefix);
    let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| Pgos1Error::Crypto)?;

    let chunks: Vec<&[u8]> = plaintext.chunks(chunk_size).collect();
    let chunk_count = chunks.len();
    let mut output = Vec::with_capacity(plaintext.len() + chunk_count * 21 + MAGIC.len() + 1);
    output.extend_from_slice(MAGIC);
    output.push(plane.tag_byte());

    for (index, chunk) in chunks.iter().enumerate() {
        let final_flag = index + 1 == chunk_count;
        let nonce = Nonce::from(chunk_nonce(&prefix, index as u32, final_flag));
        let aad = chunk_aad(plane, object_id, index as u32, final_flag);
        let sealed = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: chunk,
                    aad: &aad,
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?;
        if chunk.len() > MAX_FRAME_BYTES {
            return Err(Pgos1Error::FrameTooLarge(chunk.len()));
        }
        // TS writes the PLAINTEXT length; the tag follows the ciphertext.
        output.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
        output.extend_from_slice(&sealed);
    }

    let kek = keyring.key(keyring.active_version())?;
    let kek_cipher = Aes256Gcm::new_from_slice(&kek).map_err(|_| Pgos1Error::Crypto)?;
    let mut dek_nonce = [0_u8; 12];
    rand::rng().fill_bytes(&mut dek_nonce);
    let wrap_aad = plane_wrap_aad(plane, object_id, keyring.active_version());
    let dek_nonce_value = Nonce::from(dek_nonce);
    let wrapped = kek_cipher
        .encrypt(
            &dek_nonce_value,
            Payload {
                msg: &dek[..],
                aad: wrap_aad.as_bytes(),
            },
        )
        .map_err(|_| Pgos1Error::Crypto)?;

    let sha = Sha256::digest(plaintext);
    let metadata = ObjectCryptoMetadata {
        kek_version: keyring.active_version(),
        wrapped_dek: base64_encode(&wrapped),
        dek_nonce: base64_encode(&dek_nonce),
        stream_prefix: base64_encode(&prefix),
        chunk_size: chunk_size as u64,
        chunk_count: chunk_count as u64,
        plaintext_sha256: hex::encode(sha),
        plaintext_size: plaintext.len() as u64,
    };
    Ok((output, metadata))
}

/// Streaming counterpart of [`seal_pgos1`]: reads the plaintext in `chunk_size` frames and
/// writes the identical plane-bound `pgos2` stream to `writer`, never holding more than one chunk
/// in memory.
///
/// Metadata is returned separately exactly as the control plane stores it; the format is
/// byte-compatible with the buffered implementation (only the random DEK/prefix differ).
pub fn seal_pgos1_stream<R: Read, W: Write>(
    object_id: Uuid,
    reader: R,
    writer: &mut W,
    keyring: &KekKeyring,
    chunk_size: Option<usize>,
) -> Result<(ObjectCryptoMetadata, u64, String), Pgos1Error> {
    let chunk_size = chunk_size.unwrap_or(DEFAULT_CHUNK_SIZE);
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(Pgos1Error::InvalidChunkSize(chunk_size));
    }
    let plane = keyring.plane();
    let mut dek = Zeroizing::new([0_u8; 32]);
    rand::rng().fill_bytes(&mut dek[..]);
    let mut prefix = [0_u8; 7];
    rand::rng().fill_bytes(&mut prefix);
    let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| Pgos1Error::Crypto)?;
    let mut reader = BufReader::new(reader);
    let mut pending = read_chunk(&mut reader, chunk_size)?;
    if pending.is_empty() {
        return Err(Pgos1Error::EmptyPayload);
    }
    writer.write_all(MAGIC).map_err(io_error)?;
    writer.write_all(&[plane.tag_byte()]).map_err(io_error)?;
    let mut hasher = Sha256::new();
    let mut total = 0_u64;
    let mut index = 0_u64;
    loop {
        let next = read_chunk(&mut reader, chunk_size)?;
        let final_flag = next.is_empty();
        hasher.update(&pending);
        total += pending.len() as u64;
        let index_u32 = u32::try_from(index).map_err(|_| Pgos1Error::FrameTooLarge(usize::MAX))?;
        let nonce = Nonce::from(chunk_nonce(&prefix, index_u32, final_flag));
        let aad = chunk_aad(plane, object_id, index_u32, final_flag);
        let sealed = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: &pending,
                    aad: &aad,
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?;
        writer
            .write_all(&(pending.len() as u32).to_be_bytes())
            .map_err(io_error)?;
        writer.write_all(&sealed).map_err(io_error)?;
        index += 1;
        if final_flag {
            break;
        }
        pending = next;
    }
    let kek = keyring.key(keyring.active_version())?;
    let kek_cipher = Aes256Gcm::new_from_slice(&kek).map_err(|_| Pgos1Error::Crypto)?;
    let mut dek_nonce = [0_u8; 12];
    rand::rng().fill_bytes(&mut dek_nonce);
    let wrap_aad = plane_wrap_aad(plane, object_id, keyring.active_version());
    let dek_nonce_value = Nonce::from(dek_nonce);
    let wrapped = kek_cipher
        .encrypt(
            &dek_nonce_value,
            Payload {
                msg: &dek[..],
                aad: wrap_aad.as_bytes(),
            },
        )
        .map_err(|_| Pgos1Error::Crypto)?;
    let sha = hex::encode(hasher.finalize());
    let metadata = ObjectCryptoMetadata {
        kek_version: keyring.active_version(),
        wrapped_dek: base64_encode(&wrapped),
        dek_nonce: base64_encode(&dek_nonce),
        stream_prefix: base64_encode(&prefix),
        chunk_size: chunk_size as u64,
        chunk_count: index,
        plaintext_sha256: sha.clone(),
        plaintext_size: total,
    };
    Ok((metadata, total, sha))
}

/// Streaming counterpart of [`decrypt_pgos1`]: decrypts frame by frame, verifies the declared
/// chunk count, final size and SHA-256, and writes the plaintext to `writer`.
pub fn decrypt_pgos1_stream<R: Read, W: Write>(
    object_id: Uuid,
    reader: R,
    writer: &mut W,
    keyring: &KekKeyring,
    metadata: &ObjectCryptoMetadata,
) -> Result<u64, Pgos1Error> {
    let chunk_size = metadata.chunk_size as usize;
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(Pgos1Error::InvalidChunkSize(chunk_size));
    }
    let mut reader = BufReader::new(reader);
    let (plane, legacy) = read_stream_header(&mut reader, keyring)?;
    let dek = unwrap_stream_dek(object_id, metadata, keyring, plane, legacy)?;
    let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| Pgos1Error::Crypto)?;
    let prefix = base64_decode(&metadata.stream_prefix)?;
    if prefix.len() != 7 {
        return Err(Pgos1Error::Crypto);
    }
    let prefix: [u8; 7] = prefix.try_into().map_err(|_| Pgos1Error::Crypto)?;
    let chunk_count = usize::try_from(metadata.chunk_count).map_err(|_| Pgos1Error::Truncated)?;
    if chunk_count == 0 || metadata.plaintext_size == 0 {
        return Err(Pgos1Error::Truncated);
    }
    let mut hasher = Sha256::new();
    let mut total = 0_u64;
    for index in 0..chunk_count {
        let mut len_bytes = [0_u8; 4];
        reader
            .read_exact(&mut len_bytes)
            .map_err(|_| Pgos1Error::Truncated)?;
        let plain_len = u32::from_be_bytes(len_bytes) as usize;
        if plain_len > MAX_FRAME_BYTES {
            return Err(Pgos1Error::FrameTooLarge(plain_len));
        }
        let mut sealed = vec![0_u8; plain_len + 16];
        reader
            .read_exact(&mut sealed)
            .map_err(|_| Pgos1Error::Truncated)?;
        let final_flag = index + 1 == chunk_count;
        let nonce = Nonce::from(chunk_nonce(&prefix, index as u32, final_flag));
        let aad = if legacy {
            legacy_chunk_aad(object_id, index as u32, final_flag)
        } else {
            chunk_aad(plane, object_id, index as u32, final_flag)
        };
        let chunk = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &sealed,
                    aad: &aad,
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?;
        hasher.update(&chunk);
        total += chunk.len() as u64;
        writer.write_all(&chunk).map_err(io_error)?;
    }
    let mut extra = [0_u8; 1];
    if reader.read(&mut extra).map_err(io_error)? != 0 {
        return Err(Pgos1Error::Truncated);
    }
    if total != metadata.plaintext_size {
        return Err(Pgos1Error::SizeMismatch);
    }
    if hex::encode(hasher.finalize()) != metadata.plaintext_sha256 {
        return Err(Pgos1Error::HashMismatch);
    }
    Ok(total)
}

fn read_chunk<R: Read>(reader: &mut R, size: usize) -> Result<Vec<u8>, Pgos1Error> {
    let mut buffer = Vec::with_capacity(size);
    (&mut *reader)
        .take(size as u64)
        .read_to_end(&mut buffer)
        .map_err(io_error)?;
    Ok(buffer)
}

fn io_error(error: std::io::Error) -> Pgos1Error {
    Pgos1Error::Io(error.to_string())
}

/// Re-wrap a `pgos1` object's 32-byte DEK from `from_version` under `target_version`
/// without rewriting the encrypted `.enc` payload chunks on disk.
pub fn rewrap_pgos1_dek(
    object_id: Uuid,
    wrapped_dek: &[u8],
    dek_nonce: &[u8],
    from_version: u32,
    target_version: u32,
    keyring: &KekKeyring,
) -> Result<(u32, Vec<u8>, Vec<u8>), Pgos1Error> {
    if dek_nonce.len() != 12 {
        return Err(Pgos1Error::Crypto);
    }
    let plane = keyring.plane();
    let old_kek = keyring.key(from_version)?;
    let old_cipher = Aes256Gcm::new_from_slice(&old_kek).map_err(|_| Pgos1Error::Crypto)?;
    let old_nonce = Nonce::try_from(dek_nonce).map_err(|_| Pgos1Error::Crypto)?;
    let plane_unwrap_aad = plane_wrap_aad(plane, object_id, from_version);
    let dek = match old_cipher.decrypt(
        &old_nonce,
        Payload {
            msg: wrapped_dek,
            aad: plane_unwrap_aad.as_bytes(),
        },
    ) {
        Ok(dek) => Zeroizing::new(dek),
        Err(_) if plane == ExecutionPlane::Live => {
            // Legacy `pgos1` rows were wrapped with the raw key and the old AAD.
            let legacy_kek = keyring.legacy_key(from_version)?;
            let legacy_cipher =
                Aes256Gcm::new_from_slice(&legacy_kek).map_err(|_| Pgos1Error::Crypto)?;
            let legacy_aad = legacy_wrap_aad(object_id, from_version);
            Zeroizing::new(
                legacy_cipher
                    .decrypt(
                        &old_nonce,
                        Payload {
                            msg: wrapped_dek,
                            aad: legacy_aad.as_bytes(),
                        },
                    )
                    .map_err(|_| Pgos1Error::Crypto)?,
            )
        }
        Err(_) => return Err(Pgos1Error::Crypto),
    };

    let new_kek = keyring.key(target_version)?;
    let new_cipher = Aes256Gcm::new_from_slice(&new_kek).map_err(|_| Pgos1Error::Crypto)?;
    let mut new_nonce = [0_u8; 12];
    rand::rng().fill_bytes(&mut new_nonce);
    let wrap_aad = plane_wrap_aad(plane, object_id, target_version);
    let new_nonce_val = Nonce::from(new_nonce);
    let new_wrapped = new_cipher
        .encrypt(
            &new_nonce_val,
            Payload {
                msg: &dek[..],
                aad: wrap_aad.as_bytes(),
            },
        )
        .map_err(|_| Pgos1Error::Crypto)?;

    Ok((target_version, new_wrapped, new_nonce.to_vec()))
}

/// Decrypt a `pgos2`/`pgos1` stream and verify size and SHA-256.
pub fn decrypt_pgos1(
    object_id: Uuid,
    stream: &[u8],
    keyring: &KekKeyring,
    metadata: &ObjectCryptoMetadata,
) -> Result<Vec<u8>, Pgos1Error> {
    let chunk_size = metadata.chunk_size as usize;
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(Pgos1Error::InvalidChunkSize(chunk_size));
    }
    if stream.len() < 5 {
        return Err(Pgos1Error::InvalidMagic);
    }
    let (plane, legacy, header_len) = if &stream[..5] == LEGACY_MAGIC {
        if keyring.plane() != ExecutionPlane::Live {
            return Err(Pgos1Error::LegacyPlaneRejected);
        }
        (ExecutionPlane::Live, true, 5_usize)
    } else if &stream[..5] == MAGIC {
        if stream.len() < 6 {
            return Err(Pgos1Error::Truncated);
        }
        let actual = ExecutionPlane::from_tag(stream[5]).ok_or(Pgos1Error::InvalidMagic)?;
        if actual != keyring.plane() {
            return Err(Pgos1Error::PlaneMismatch {
                expected: keyring.plane(),
                actual,
            });
        }
        (actual, false, 6_usize)
    } else {
        return Err(Pgos1Error::InvalidMagic);
    };
    let dek = unwrap_stream_dek(object_id, metadata, keyring, plane, legacy)?;
    let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| Pgos1Error::Crypto)?;
    let prefix = base64_decode(&metadata.stream_prefix)?;
    if prefix.len() != 7 {
        return Err(Pgos1Error::Crypto);
    }
    let prefix: [u8; 7] = prefix.try_into().map_err(|_| Pgos1Error::Crypto)?;

    // The writer refuses an empty payload, so a stream with no frame is corrupt rather than an
    // empty object. Without this check a bare header plus a matching empty SHA-256 would
    // decrypt to zero bytes (the TS reader rejects it).
    let chunk_count = usize::try_from(metadata.chunk_count).map_err(|_| Pgos1Error::Truncated)?;
    if chunk_count == 0 || metadata.plaintext_size == 0 {
        return Err(Pgos1Error::Truncated);
    }
    if u32::try_from(chunk_count).is_err() {
        return Err(Pgos1Error::Truncated);
    }

    let mut offset = header_len;
    // A corrupt size must not reserve an unbounded buffer; the stream still bounds the real size.
    let capacity = usize::try_from(metadata.plaintext_size)
        .unwrap_or(usize::MAX)
        .min(8 * 1024 * 1024);
    let mut plaintext = Vec::with_capacity(capacity);
    for index in 0..chunk_count {
        if offset + 4 > stream.len() {
            return Err(Pgos1Error::Truncated);
        }
        let mut len_bytes = [0_u8; 4];
        len_bytes.copy_from_slice(&stream[offset..offset + 4]);
        offset += 4;
        let plain_len = u32::from_be_bytes(len_bytes) as usize;
        if plain_len > MAX_FRAME_BYTES {
            return Err(Pgos1Error::FrameTooLarge(plain_len));
        }
        let sealed_len = plain_len + 16;
        if offset + sealed_len > stream.len() {
            return Err(Pgos1Error::Truncated);
        }
        let sealed = &stream[offset..offset + sealed_len];
        offset += sealed_len;
        let final_flag = index + 1 == chunk_count;
        let nonce = Nonce::from(chunk_nonce(&prefix, index as u32, final_flag));
        let aad = if legacy {
            legacy_chunk_aad(object_id, index as u32, final_flag)
        } else {
            chunk_aad(plane, object_id, index as u32, final_flag)
        };
        let chunk = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: sealed,
                    aad: &aad,
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?;
        plaintext.extend_from_slice(&chunk);
    }
    if offset != stream.len() {
        return Err(Pgos1Error::Truncated);
    }
    if plaintext.len() as u64 != metadata.plaintext_size {
        return Err(Pgos1Error::SizeMismatch);
    }
    let sha = Sha256::digest(&plaintext);
    if hex::encode(sha) != metadata.plaintext_sha256 {
        return Err(Pgos1Error::HashMismatch);
    }
    Ok(plaintext)
}

fn read_stream_header<R: Read>(
    reader: &mut R,
    keyring: &KekKeyring,
) -> Result<(ExecutionPlane, bool), Pgos1Error> {
    let mut magic = [0_u8; 5];
    reader
        .read_exact(&mut magic)
        .map_err(|_| Pgos1Error::Truncated)?;
    if &magic == LEGACY_MAGIC {
        if keyring.plane() != ExecutionPlane::Live {
            return Err(Pgos1Error::LegacyPlaneRejected);
        }
        return Ok((ExecutionPlane::Live, true));
    }
    if &magic != MAGIC {
        return Err(Pgos1Error::InvalidMagic);
    }
    let mut tag = [0_u8; 1];
    reader
        .read_exact(&mut tag)
        .map_err(|_| Pgos1Error::Truncated)?;
    let actual = ExecutionPlane::from_tag(tag[0]).ok_or(Pgos1Error::InvalidMagic)?;
    if actual != keyring.plane() {
        return Err(Pgos1Error::PlaneMismatch {
            expected: keyring.plane(),
            actual,
        });
    }
    Ok((actual, false))
}

fn unwrap_stream_dek(
    object_id: Uuid,
    metadata: &ObjectCryptoMetadata,
    keyring: &KekKeyring,
    plane: ExecutionPlane,
    legacy: bool,
) -> Result<Zeroizing<Vec<u8>>, Pgos1Error> {
    let dek_nonce = base64_decode(&metadata.dek_nonce)?;
    if dek_nonce.len() != 12 {
        return Err(Pgos1Error::Crypto);
    }
    let wrapped = base64_decode(&metadata.wrapped_dek)?;
    let dek_nonce_value = Nonce::try_from(dek_nonce.as_slice()).map_err(|_| Pgos1Error::Crypto)?;
    if legacy {
        let kek = keyring.legacy_key(metadata.kek_version)?;
        let cipher = Aes256Gcm::new_from_slice(&kek).map_err(|_| Pgos1Error::Crypto)?;
        let aad = legacy_wrap_aad(object_id, metadata.kek_version);
        if let Ok(dek) = cipher.decrypt(
            &dek_nonce_value,
            Payload {
                msg: &wrapped,
                aad: aad.as_bytes(),
            },
        ) {
            return Ok(Zeroizing::new(dek));
        }
        // A legacy object rewrapped by the new worker uses the plane AAD but keeps its pgos1
        // payload framing.
        let effective = keyring.key(metadata.kek_version)?;
        let cipher = Aes256Gcm::new_from_slice(&effective).map_err(|_| Pgos1Error::Crypto)?;
        let aad = plane_wrap_aad(plane, object_id, metadata.kek_version);
        let dek = cipher
            .decrypt(
                &dek_nonce_value,
                Payload {
                    msg: &wrapped,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?;
        return Ok(Zeroizing::new(dek));
    }
    let kek = keyring.key(metadata.kek_version)?;
    let cipher = Aes256Gcm::new_from_slice(&kek).map_err(|_| Pgos1Error::Crypto)?;
    let aad = plane_wrap_aad(plane, object_id, metadata.kek_version);
    let dek = cipher
        .decrypt(
            &dek_nonce_value,
            Payload {
                msg: &wrapped,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| Pgos1Error::Crypto)?;
    Ok(Zeroizing::new(dek))
}

fn chunk_nonce(prefix: &[u8; 7], index: u32, final_flag: bool) -> [u8; 12] {
    let mut nonce = [0_u8; 12];
    nonce[..7].copy_from_slice(prefix);
    nonce[7..11].copy_from_slice(&index.to_be_bytes());
    nonce[11] = u8::from(final_flag);
    nonce
}

fn plane_wrap_aad(plane: ExecutionPlane, object_id: Uuid, version: u32) -> String {
    format!(
        "pgw-object-storage:pgos2:{}:dek:{}:v{}",
        plane.as_str(),
        object_id,
        version
    )
}

fn legacy_wrap_aad(object_id: Uuid, version: u32) -> String {
    format!("dek:{object_id}:v{version}")
}

fn chunk_aad(plane: ExecutionPlane, object_id: Uuid, index: u32, final_flag: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(52);
    aad.extend_from_slice(b"pgw-object-storage:pgos2:");
    aad.push(plane.tag_byte());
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

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;

fn base64_encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

fn base64_decode(value: &str) -> Result<Vec<u8>, Pgos1Error> {
    STANDARD.decode(value).map_err(|_| Pgos1Error::Crypto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn stream_test_keyring() -> KekKeyring {
        KekKeyring::parse(&format!("v1:{}", "11".repeat(32)), Some(1)).expect("keyring")
    }

    #[test]
    fn streaming_seal_and_open_are_cross_compatible_with_the_buffered_format() {
        let object = Uuid::new_v4();
        let keyring = KekKeyring::parse_for_plane(
            &format!("v1:{}", "11".repeat(32)),
            Some(1),
            ExecutionPlane::Sandbox,
            false,
        )
        .expect("keyring");
        let payload: Vec<u8> = (0..150_000_u32).map(|value| value as u8).collect();

        // Buffered seal -> streaming decrypt.
        let (stream, metadata) =
            seal_pgos1(object, &payload, &keyring, Some(16 * 1024)).expect("seal");
        let mut opened = Vec::new();
        let size = decrypt_pgos1_stream(
            object,
            Cursor::new(&stream),
            &mut opened,
            &keyring,
            &metadata,
        )
        .expect("stream decrypt");
        assert_eq!(size, payload.len() as u64);
        assert_eq!(opened, payload);

        // Streaming seal -> buffered decrypt.
        let mut streamed = Vec::new();
        let (metadata, size, _sha) = seal_pgos1_stream(
            object,
            Cursor::new(&payload),
            &mut streamed,
            &keyring,
            Some(16 * 1024),
        )
        .expect("stream seal");
        assert_eq!(size, payload.len() as u64);
        let plain =
            decrypt_pgos1(object, &streamed, &keyring, &metadata).expect("buffered decrypt");
        assert_eq!(plain, payload);
    }

    #[test]
    fn streaming_rejects_a_truncated_frame() {
        let object = Uuid::new_v4();
        let keyring = stream_test_keyring();
        let payload = vec![7_u8; 40_000];
        let (stream, metadata) =
            seal_pgos1(object, &payload, &keyring, Some(16 * 1024)).expect("seal");
        let mut opened = Vec::new();
        let error = decrypt_pgos1_stream(
            object,
            Cursor::new(&stream[..stream.len() - 3]),
            &mut opened,
            &keyring,
            &metadata,
        )
        .expect_err("truncated");
        assert!(matches!(error, Pgos1Error::Truncated));
    }

    fn keyring() -> KekKeyring {
        KekKeyring::parse(&format!("v1:{}", "11".repeat(32)), Some(1)).expect("keyring")
    }

    #[test]
    fn round_trip_multiple_chunks() {
        let id = Uuid::new_v4();
        let plaintext: Vec<u8> = (0..10_000).map(|index| (index % 251) as u8).collect();
        let (sealed, metadata) = seal_pgos1(id, &plaintext, &keyring(), Some(4096)).expect("seal");
        assert!(sealed.starts_with(b"pgos2"));
        assert_eq!(
            sealed[5],
            ExecutionPlane::Live.tag_byte(),
            "envelope carries the LIVE plane tag"
        );
        assert_eq!(metadata.chunk_count, 3);
        assert_eq!(
            decrypt_pgos1(id, &sealed, &keyring(), &metadata).expect("open"),
            plaintext
        );
    }

    #[test]
    fn plane_bound_envelopes_reject_cross_plane_decryption() {
        let id = Uuid::new_v4();
        let spec = format!("v1:{}", "11".repeat(32));
        let live = KekKeyring::parse_for_plane(&spec, Some(1), ExecutionPlane::Live, false)
            .expect("live keyring");
        let sandbox = KekKeyring::parse_for_plane(&spec, Some(1), ExecutionPlane::Sandbox, true)
            .expect("sandbox keyring");
        let (sealed, metadata) =
            seal_pgos1(id, b"live-only bytes", &live, Some(4096)).expect("seal");

        // Even with a Sandbox keyring built from the same configured key material, the LIVE
        // envelope cannot be opened (plane tag + plane AAD + derived key all differ).
        assert_eq!(
            decrypt_pgos1(id, &sealed, &sandbox, &metadata).expect_err("cross plane"),
            Pgos1Error::PlaneMismatch {
                expected: ExecutionPlane::Sandbox,
                actual: ExecutionPlane::Live
            }
        );

        let (sandbox_sealed, sandbox_meta) =
            seal_pgos1(id, b"sandbox bytes", &sandbox, Some(4096)).expect("sandbox seal");
        assert_eq!(sandbox_sealed[5], ExecutionPlane::Sandbox.tag_byte());
        assert_eq!(
            decrypt_pgos1(id, &sandbox_sealed, &live, &sandbox_meta).expect_err("cross plane"),
            Pgos1Error::PlaneMismatch {
                expected: ExecutionPlane::Live,
                actual: ExecutionPlane::Sandbox
            }
        );
        assert_eq!(
            decrypt_pgos1(id, &sandbox_sealed, &sandbox, &sandbox_meta).expect("sandbox open"),
            b"sandbox bytes"
        );
    }

    #[test]
    fn legacy_pgos1_is_readable_only_on_the_live_plane_with_the_raw_keyring() {
        let id = Uuid::new_v4();
        let raw_key = [9_u8; 32];
        let spec = hex::encode(raw_key);
        let live = KekKeyring::parse_for_plane(
            &format!("v1:{spec}"),
            Some(1),
            ExecutionPlane::Live,
            false,
        )
        .expect("live keyring");
        let sandbox = KekKeyring::parse_for_plane(
            &format!("v1:{spec}"),
            Some(1),
            ExecutionPlane::Sandbox,
            true,
        )
        .expect("sandbox keyring");

        // Build a legacy pgos1 stream using the old raw-key wrap and chunk AAD.
        let plaintext = b"legacy ts payload";
        let dek = [4_u8; 32];
        let prefix = [2_u8; 7];
        let cipher = Aes256Gcm::new_from_slice(&dek).expect("dek");
        let mut stream = LEGACY_MAGIC.to_vec();
        let nonce = chunk_nonce(&prefix, 0, true);
        let sealed = cipher
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: plaintext,
                    aad: &legacy_chunk_aad(id, 0, true),
                },
            )
            .expect("chunk");
        stream.extend_from_slice(&(plaintext.len() as u32).to_be_bytes());
        stream.extend_from_slice(&sealed);
        let kek_cipher = Aes256Gcm::new_from_slice(&raw_key).expect("kek");
        let dek_nonce = [5_u8; 12];
        let wrap_aad = legacy_wrap_aad(id, 1);
        let wrapped = kek_cipher
            .encrypt(
                &Nonce::from(dek_nonce),
                Payload {
                    msg: &dek,
                    aad: wrap_aad.as_bytes(),
                },
            )
            .expect("wrap");
        let metadata = ObjectCryptoMetadata {
            kek_version: 1,
            wrapped_dek: base64_encode(&wrapped),
            dek_nonce: base64_encode(&dek_nonce),
            stream_prefix: base64_encode(&prefix),
            chunk_size: 4096,
            chunk_count: 1,
            plaintext_sha256: hex::encode(Sha256::digest(plaintext)),
            plaintext_size: plaintext.len() as u64,
        };
        assert_eq!(
            decrypt_pgos1(id, &stream, &live, &metadata).expect("legacy live open"),
            plaintext
        );
        assert_eq!(
            decrypt_pgos1(id, &stream, &sandbox, &metadata).expect_err("legacy sandbox"),
            Pgos1Error::LegacyPlaneRejected
        );
    }

    #[test]
    fn wrong_object_id_fails() {
        let id = Uuid::new_v4();
        let (sealed, metadata) = seal_pgos1(id, b"hello", &keyring(), Some(4096)).expect("seal");
        assert_eq!(
            decrypt_pgos1(Uuid::new_v4(), &sealed, &keyring(), &metadata).expect_err("aad"),
            Pgos1Error::Crypto
        );
    }

    #[test]
    fn tamper_fails() {
        let id = Uuid::new_v4();
        let (mut sealed, metadata) =
            seal_pgos1(id, b"hello", &keyring(), Some(4096)).expect("seal");
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(decrypt_pgos1(id, &sealed, &keyring(), &metadata).is_err());
    }

    #[test]
    fn empty_is_refused() {
        assert_eq!(
            seal_pgos1(Uuid::new_v4(), b"", &keyring(), None).expect_err("empty"),
            Pgos1Error::EmptyPayload
        );
    }

    #[test]
    fn a_stream_with_no_frame_is_corrupt_not_empty() {
        let id = Uuid::new_v4();
        let (_, mut metadata) = seal_pgos1(id, b"hello", &keyring(), Some(4096)).expect("seal");
        metadata.chunk_count = 0;
        metadata.plaintext_size = 0;
        metadata.plaintext_sha256 = hex::encode(Sha256::digest(b""));
        assert_eq!(
            decrypt_pgos1(id, b"pgos1", &keyring(), &metadata).expect_err("no frame"),
            Pgos1Error::Truncated
        );
    }

    #[test]
    fn a_lying_plaintext_size_does_not_reserve_an_unbounded_buffer() {
        let id = Uuid::new_v4();
        let (sealed, mut metadata) =
            seal_pgos1(id, b"hello", &keyring(), Some(4096)).expect("seal");
        metadata.plaintext_size = u64::MAX;
        // The stream still decrypts to five bytes and the size check rejects it; the reservation
        // is capped, so a corrupt row cannot make the reader allocate petabytes.
        assert_eq!(
            decrypt_pgos1(id, &sealed, &keyring(), &metadata).expect_err("size"),
            Pgos1Error::SizeMismatch
        );
    }

    #[test]
    fn rewrap_rotates_kek_version_without_touching_payload() {
        let id = Uuid::new_v4();
        let spec_v1 = "v1:0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
        let spec_v1_v2 = "v1:0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20,v2:201f1e1d1c1b1a191817161514131211100f0e0d0c0b0a090807060504030201";
        let ring_v1 = KekKeyring::parse(spec_v1, Some(1)).expect("ring v1");
        let (sealed, mut meta) =
            seal_pgos1(id, b"rewrap payload check", &ring_v1, Some(4096)).expect("seal");
        let wrapped_bytes = base64_decode(&meta.wrapped_dek).expect("wrapped");
        let nonce_bytes = base64_decode(&meta.dek_nonce).expect("nonce");
        let ring_v2 = KekKeyring::parse(spec_v1_v2, Some(2)).expect("ring v2");
        let (ver, new_wrapped, new_nonce) = rewrap_pgos1_dek(
            id,
            &wrapped_bytes,
            &nonce_bytes,
            meta.kek_version,
            ring_v2.active_version(),
            &ring_v2,
        )
        .expect("rewrap");
        meta.kek_version = ver;
        meta.wrapped_dek = base64_encode(&new_wrapped);
        meta.dek_nonce = base64_encode(&new_nonce);
        assert_eq!(ver, 2);
        assert_eq!(
            decrypt_pgos1(id, &sealed, &ring_v2, &meta).expect("open after rewrap"),
            b"rewrap payload check"
        );
    }
    #[test]
    fn production_refuses_the_shared_fallback_and_requires_the_plane_variable() {
        let spec = format!("v1:{}", "11".repeat(32));
        let shared_only = |_: &str| None;
        let error = KekKeyring::parse_with(&spec, Some(1), ExecutionPlane::Live, true, shared_only)
            .expect_err("production requires explicit LIVE keyring");
        assert!(
            matches!(error, Pgos1Error::BadKeyring(message) if message.contains("OBJECT_STORAGE_LIVE_KEK_KEYRING"))
        );

        let sandbox_explicit = format!("v1:{}", "22".repeat(32));
        let ring = KekKeyring::parse_with(&spec, Some(1), ExecutionPlane::Sandbox, true, |name| {
            (name == "OBJECT_STORAGE_SANDBOX_KEK_KEYRING").then(|| sandbox_explicit.clone())
        })
        .expect("explicit sandbox keyring accepted");
        assert!(ring.is_explicit_plane_keyring());

        // Non-production keeps the legacy/shared fallback for local development.
        let dev = KekKeyring::parse_with(&spec, Some(1), ExecutionPlane::Live, false, |_| None)
            .expect("dev fallback accepted");
        assert!(!dev.is_explicit_plane_keyring());
    }

    #[test]
    fn distinct_live_and_sandbox_key_material_does_not_decrypt_across_planes() {
        let live_spec = format!("v1:{}", "11".repeat(32));
        let sandbox_spec = format!("v1:{}", "22".repeat(32));
        let live =
            KekKeyring::parse_with(&live_spec, Some(1), ExecutionPlane::Live, true, |name| {
                (name == "OBJECT_STORAGE_LIVE_KEK_KEYRING").then(|| live_spec.clone())
            })
            .expect("live keyring");
        let sandbox = KekKeyring::parse_with(
            &sandbox_spec,
            Some(1),
            ExecutionPlane::Sandbox,
            true,
            |name| (name == "OBJECT_STORAGE_SANDBOX_KEK_KEYRING").then(|| sandbox_spec.clone()),
        )
        .expect("sandbox keyring");
        let id = Uuid::new_v4();
        let (sealed, metadata) = seal_pgos1(id, b"live bytes", &live, Some(4096)).expect("seal");
        assert_eq!(
            decrypt_pgos1(id, &sealed, &sandbox, &metadata).expect_err("cross plane"),
            Pgos1Error::PlaneMismatch {
                expected: ExecutionPlane::Sandbox,
                actual: ExecutionPlane::Live
            }
        );
        // Same plane with different key material (e.g. wrong keyring) fails authentication.
        let other_live_spec = format!("v1:{}", "33".repeat(32));
        let other_live = KekKeyring::parse_with(
            &other_live_spec,
            Some(1),
            ExecutionPlane::Live,
            true,
            |name| (name == "OBJECT_STORAGE_LIVE_KEK_KEYRING").then(|| other_live_spec.clone()),
        )
        .expect("other live keyring");
        assert_eq!(
            decrypt_pgos1(id, &sealed, &other_live, &metadata).expect_err("wrong key"),
            Pgos1Error::Crypto
        );
    }
}
