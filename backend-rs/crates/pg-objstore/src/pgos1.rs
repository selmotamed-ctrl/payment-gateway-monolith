//! `pgos1` object envelope.
//!
//! Port of `core-back/lib/objectStorageSdk/crypto.ts:142-154`:
//! `pgos1` | frames `u32be(len) | ciphertext | tag(16)`; chunk nonce
//! `prefix[0..7] | u32be(index) | u8(final)`; AAD `uuidBytes | u32be(index) | u8(final)`;
//! DEK wrapped under the active KEK with AAD `dek:<objectId>:v<N>`.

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

const MAGIC: &[u8; 5] = b"pgos1";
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
    BadKeyring(String),
    Io(String),
}

impl std::fmt::Display for Pgos1Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyPayload => f.write_str("refusing to encrypt an empty payload"),
            Self::InvalidMagic => f.write_str("missing pgos1 magic"),
            Self::InvalidChunkSize(size) => write!(f, "chunk size {size} is outside 4 KiB..16 MiB"),
            Self::FrameTooLarge(size) => write!(f, "pgos1 frame of {size} bytes exceeds 16 MiB"),
            Self::Truncated => f.write_str("pgos1 stream is truncated"),
            Self::UnknownKek(version) => write!(f, "KEK version {version} is not in the keyring"),
            Self::Crypto => f.write_str("pgos1 authentication failed"),
            Self::SizeMismatch => f.write_str("pgos1 plaintext size does not match metadata"),
            Self::HashMismatch => f.write_str("pgos1 plaintext SHA-256 does not match metadata"),
            Self::BadKeyring(message) => write!(f, "{message}"),
            Self::Io(message) => write!(f, "pgos1 I/O error: {message}"),
        }
    }
}

impl std::error::Error for Pgos1Error {}

/// Parsed `OBJECT_STORAGE_KEK_KEYRING="v1:<64hex>,v2:<64hex>"`.
#[derive(Debug, Clone)]
pub struct KekKeyring {
    keys: BTreeMap<u32, [u8; 32]>,
    active: u32,
}

impl KekKeyring {
    pub fn parse(spec: &str, active: Option<u32>) -> Result<Self, Pgos1Error> {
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
        Ok(Self { keys, active })
    }

    #[must_use]
    pub fn active_version(&self) -> u32 {
        self.active
    }

    fn key(&self, version: u32) -> Result<[u8; 32], Pgos1Error> {
        self.keys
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

/// Encrypt `plaintext` into the `pgos1` stream; returns the bytes and metadata.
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
    let mut dek = Zeroizing::new([0_u8; 32]);
    rand::rng().fill_bytes(&mut dek[..]);
    let mut prefix = [0_u8; 7];
    rand::rng().fill_bytes(&mut prefix);
    let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| Pgos1Error::Crypto)?;

    let chunks: Vec<&[u8]> = plaintext.chunks(chunk_size).collect();
    let chunk_count = chunks.len();
    let mut output = Vec::with_capacity(plaintext.len() + chunk_count * 21 + MAGIC.len());
    output.extend_from_slice(MAGIC);

    for (index, chunk) in chunks.iter().enumerate() {
        let final_flag = index + 1 == chunk_count;
        let nonce = Nonce::from(chunk_nonce(&prefix, index as u32, final_flag));
        let aad = chunk_aad(object_id, index as u32, final_flag);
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
    let wrap_aad = format!("dek:{object_id}:v{}", keyring.active_version());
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
/// writes the identical `pgos1` stream to `writer`, never holding more than one chunk in memory.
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
        let aad = chunk_aad(object_id, index_u32, final_flag);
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
    let wrap_aad = format!("dek:{object_id}:v{}", keyring.active_version());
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
    let mut magic = [0_u8; MAGIC.len()];
    reader
        .read_exact(&mut magic)
        .map_err(|_| Pgos1Error::Truncated)?;
    if &magic != MAGIC {
        return Err(Pgos1Error::InvalidMagic);
    }
    let kek = keyring.key(metadata.kek_version)?;
    let kek_cipher = Aes256Gcm::new_from_slice(&kek).map_err(|_| Pgos1Error::Crypto)?;
    let dek_nonce = base64_decode(&metadata.dek_nonce)?;
    if dek_nonce.len() != 12 {
        return Err(Pgos1Error::Crypto);
    }
    let wrapped = base64_decode(&metadata.wrapped_dek)?;
    let wrap_aad = format!("dek:{object_id}:v{}", metadata.kek_version);
    let dek_nonce_value = Nonce::try_from(dek_nonce.as_slice()).map_err(|_| Pgos1Error::Crypto)?;
    let dek = Zeroizing::new(
        kek_cipher
            .decrypt(
                &dek_nonce_value,
                Payload {
                    msg: &wrapped,
                    aad: wrap_aad.as_bytes(),
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?,
    );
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
        let aad = chunk_aad(object_id, index as u32, final_flag);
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
    let old_kek = keyring.key(from_version)?;
    let old_cipher = Aes256Gcm::new_from_slice(&old_kek).map_err(|_| Pgos1Error::Crypto)?;
    let old_nonce = Nonce::try_from(dek_nonce).map_err(|_| Pgos1Error::Crypto)?;
    let unwrap_aad = format!("dek:{object_id}:v{from_version}");
    let dek = Zeroizing::new(
        old_cipher
            .decrypt(
                &old_nonce,
                Payload {
                    msg: wrapped_dek,
                    aad: unwrap_aad.as_bytes(),
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?,
    );

    let new_kek = keyring.key(target_version)?;
    let new_cipher = Aes256Gcm::new_from_slice(&new_kek).map_err(|_| Pgos1Error::Crypto)?;
    let mut new_nonce = [0_u8; 12];
    rand::rng().fill_bytes(&mut new_nonce);
    let wrap_aad = format!("dek:{object_id}:v{target_version}");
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

/// Decrypt a `pgos1` stream and verify size and SHA-256.
pub fn decrypt_pgos1(
    object_id: Uuid,
    stream: &[u8],
    keyring: &KekKeyring,
    metadata: &ObjectCryptoMetadata,
) -> Result<Vec<u8>, Pgos1Error> {
    if stream.len() < MAGIC.len() || &stream[..MAGIC.len()] != MAGIC {
        return Err(Pgos1Error::InvalidMagic);
    }
    let chunk_size = metadata.chunk_size as usize;
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(Pgos1Error::InvalidChunkSize(chunk_size));
    }
    let kek = keyring.key(metadata.kek_version)?;
    let kek_cipher = Aes256Gcm::new_from_slice(&kek).map_err(|_| Pgos1Error::Crypto)?;
    let dek_nonce = base64_decode(&metadata.dek_nonce)?;
    if dek_nonce.len() != 12 {
        return Err(Pgos1Error::Crypto);
    }
    let wrapped = base64_decode(&metadata.wrapped_dek)?;
    let wrap_aad = format!("dek:{object_id}:v{}", metadata.kek_version);
    let dek_nonce_value = Nonce::try_from(dek_nonce.as_slice()).map_err(|_| Pgos1Error::Crypto)?;
    let dek = Zeroizing::new(
        kek_cipher
            .decrypt(
                &dek_nonce_value,
                Payload {
                    msg: &wrapped,
                    aad: wrap_aad.as_bytes(),
                },
            )
            .map_err(|_| Pgos1Error::Crypto)?,
    );
    let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| Pgos1Error::Crypto)?;
    let prefix = base64_decode(&metadata.stream_prefix)?;
    if prefix.len() != 7 {
        return Err(Pgos1Error::Crypto);
    }
    let prefix: [u8; 7] = prefix.try_into().map_err(|_| Pgos1Error::Crypto)?;

    // The writer refuses an empty payload, so a stream with no frame is corrupt rather than an
    // empty object. Without this check a bare `pgos1` stream plus a matching empty SHA-256 would
    // decrypt to zero bytes (the TS reader rejects it).
    let chunk_count = usize::try_from(metadata.chunk_count).map_err(|_| Pgos1Error::Truncated)?;
    if chunk_count == 0 || metadata.plaintext_size == 0 {
        return Err(Pgos1Error::Truncated);
    }
    if u32::try_from(chunk_count).is_err() {
        return Err(Pgos1Error::Truncated);
    }

    let mut offset = MAGIC.len();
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
        let aad = chunk_aad(object_id, index as u32, final_flag);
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
        let keyring = stream_test_keyring();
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
        assert!(sealed.starts_with(b"pgos1"));
        assert_eq!(metadata.chunk_count, 3);
        assert_eq!(
            decrypt_pgos1(id, &sealed, &keyring(), &metadata).expect("open"),
            plaintext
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
}
