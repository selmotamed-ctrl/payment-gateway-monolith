//! Authenticated encryption for every backup artifact and WAL segment.
//! Port of `deploy/backup-daemon/src/cryptoEnvelope.ts`.
//!
//! File layout (self-describing, no sidecar needed to decrypt):
//!
//! ```text
//! magic "PGBKv2" (6) | version (1) | salt (16) | iv (12) | ciphertext ... | authTag (16)
//! ```
//!
//! Key hierarchy (HKDF-SHA256, RFC 5869):
//!   payload key  = HKDF(master, salt = random 16 bytes, info = "pg-backup-v2:payload:<target>:<id>")
//!   manifest key = HKDF(master, salt = "pg-backup-v2-catalog", info = "manifest-hmac-sha256")
//!
//! The header plus a `<target>:<id>` context string are bound as GCM additional authenticated
//! data, so a valid ciphertext cannot be moved to another artifact or have its header swapped.
//! Compression (zstd) happens BEFORE encryption.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::process::Command;

use crate::util::{random_bytes, stable_json, temp_sibling};

type HmacSha256 = Hmac<Sha256>;

pub const ENVELOPE_MAGIC: &[u8] = b"PGBKv2";
pub const ENVELOPE_VERSION: u8 = 2;
/// Chunked streaming envelope (P2): `PGBKv3 | v3 | salt(16) | prefix(7)` then frames
/// `final(1) | len(u32be) | ciphertext | tag(16)`.  Readable alongside `PGBKv2`, which is kept for
/// every artifact written before this change.
pub const ENVELOPE_V3_MAGIC: &[u8] = b"PGBKv3";
pub const ENVELOPE_V3_VERSION: u8 = 3;
pub const V3_PREFIX_BYTES: usize = 7;
pub const V3_CHUNK_BYTES: usize = 1024 * 1024;
pub const V3_HEADER_BYTES: usize = ENVELOPE_V3_MAGIC.len() + 1 + SALT_BYTES + V3_PREFIX_BYTES;
pub const SALT_BYTES: usize = 16;
pub const IV_BYTES: usize = 12;
pub const TAG_BYTES: usize = 16;
pub const HEADER_BYTES: usize = ENVELOPE_MAGIC.len() + 1 + SALT_BYTES + IV_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    Envelope(String),
    Io(String),
    Hkdf,
    Compression(String),
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Envelope(message) => write!(formatter, "{message}"),
            Self::Io(message) => write!(formatter, "{message}"),
            Self::Hkdf => write!(formatter, "HKDF output length is invalid"),
            Self::Compression(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for CryptoError {}

pub fn master_key_from_hex(hex_key: &str) -> Result<Vec<u8>, CryptoError> {
    let normalized = hex_key.trim();
    if normalized.is_empty()
        || !normalized.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !normalized.len().is_multiple_of(2)
        || normalized.len() < 32
    {
        return Err(CryptoError::Envelope(
            "encryption key must be an even-length hex string of at least 16 bytes".to_owned(),
        ));
    }
    hex::decode(normalized)
        .map_err(|_| CryptoError::Envelope("encryption key is not hexadecimal".to_owned()))
}

fn hkdf(ikm: &[u8], salt: &[u8], info: &str) -> Result<Vec<u8>, CryptoError> {
    let hkdf = Hkdf::<Sha256>::new(Some(salt), ikm);
    let mut output = vec![0_u8; 32];
    hkdf.expand(info.as_bytes(), &mut output)
        .map_err(|_| CryptoError::Hkdf)?;
    Ok(output)
}

pub fn derive_payload_key(
    master: &[u8],
    salt: &[u8],
    target: &str,
    id: &str,
) -> Result<Vec<u8>, CryptoError> {
    hkdf(master, salt, &format!("pg-backup-v2:payload:{target}:{id}"))
}

pub fn derive_manifest_key(master: &[u8]) -> Result<Vec<u8>, CryptoError> {
    hkdf(master, b"pg-backup-v2-catalog", "manifest-hmac-sha256")
}

fn aad(header: &[u8], target: &str, id: &str) -> Vec<u8> {
    let mut aad = header.to_vec();
    aad.extend_from_slice(format!("|{target}:{id}").as_bytes());
    aad
}

#[derive(Debug, Clone)]
pub struct EnvelopeContext {
    pub master: Vec<u8>,
    pub target: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealResult {
    pub salt_hex: String,
    pub iv_hex: String,
    pub auth_tag_hex: String,
    pub sha256_plaintext: String,
    pub sha256_ciphertext: String,
    pub uncompressed_bytes: u64,
    /// Size of the encrypted file on disk.
    pub compressed_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct SealOptions {
    pub master: Vec<u8>,
    pub target: String,
    pub id: String,
    /// `false` for `pg_dump --format=custom` output, which is already compressed.
    pub compress: bool,
    pub level: u8,
    /// zstd worker threads (`-T1` for WAL-sized segments, `-T0` for full-cluster tars).
    pub threads: &'static str,
}

impl SealOptions {
    #[must_use]
    pub fn new(master: &[u8], target: &str, id: &str) -> Self {
        Self {
            master: master.to_vec(),
            target: target.to_owned(),
            id: id.to_owned(),
            compress: true,
            level: 6,
            threads: "-T0",
        }
    }
}

async fn zstd_compress(
    source: &Path,
    destination: &Path,
    level: u8,
    threads: &str,
) -> Result<(), CryptoError> {
    let status = Command::new("zstd")
        .arg("-q")
        .arg(format!("-{level}"))
        .arg(threads)
        .arg("-f")
        .arg("-o")
        .arg(destination)
        .arg(source)
        .status()
        .await
        .map_err(|error| CryptoError::Compression(format!("zstd could not start: {error}")))?;
    if !status.success() {
        return Err(CryptoError::Compression(format!(
            "zstd exited with code {}",
            status.code().unwrap_or(1)
        )));
    }
    Ok(())
}

async fn zstd_decompress(source: &Path, destination: &Path) -> Result<(), CryptoError> {
    let status = Command::new("zstd")
        .arg("-d")
        .arg("-q")
        .arg("-f")
        .arg("-o")
        .arg(destination)
        .arg(source)
        .status()
        .await
        .map_err(|error| CryptoError::Compression(format!("zstd could not start: {error}")))?;
    if !status.success() {
        return Err(CryptoError::Compression(format!(
            "zstd exited with code {}",
            status.code().unwrap_or(1)
        )));
    }
    Ok(())
}

/// source -> sha256(plain) -> [zstd] -> AES-256-GCM -> sha256(cipher) -> temp file -> rename.
///
/// The destination only ever holds a complete, authenticated artifact. The plaintext (and the
/// compressed intermediate) are buffered: the workspace has no `zstd` crate and the CLI writes
/// through files, which is recorded as a deviation from the streaming TS pipeline.
pub async fn seal_file(
    source: &Path,
    dest_path: &Path,
    options: &SealOptions,
) -> Result<SealResult, CryptoError> {
    // P2: stream through fixed buffers instead of buffering the whole artifact.  The plaintext is
    // hashed in its own sequential pass, compression runs file-to-file, and the PGBKv3 chunk
    // cipher writes one 1 MiB frame at a time.
    let (uncompressed, sha256_plaintext) = hash_file(source).await?;
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
    }
    let mut staging_holder = None;
    let staged: PathBuf = if options.compress {
        let staging = temp_sibling(dest_path).with_extension("zst");
        zstd_compress(source, &staging, options.level, options.threads).await?;
        staging_holder = Some(staging.clone());
        staging
    } else {
        source.to_path_buf()
    };

    let salt = random_bytes(SALT_BYTES)?;
    let prefix = random_bytes(V3_PREFIX_BYTES)?;
    let mut header = Vec::with_capacity(V3_HEADER_BYTES);
    header.extend_from_slice(ENVELOPE_V3_MAGIC);
    header.push(ENVELOPE_V3_VERSION);
    header.extend_from_slice(&salt);
    header.extend_from_slice(&prefix);
    let key = derive_payload_key(&options.master, &salt, &options.target, &options.id)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| CryptoError::Envelope("invalid payload key".to_owned()))?;
    let mut prefix_array = [0_u8; V3_PREFIX_BYTES];
    prefix_array.copy_from_slice(&prefix);

    let tmp = temp_sibling(dest_path);
    let write_result = async {
        use tokio::io::AsyncWriteExt;
        let mut input = fs::File::open(&staged)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        let mut output = fs::File::create(&tmp)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        let mut cipher_hasher = Sha256::new();
        output
            .write_all(&header)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        cipher_hasher.update(&header);
        let mut pending = vec![0_u8; V3_CHUNK_BYTES];
        let mut next = vec![0_u8; V3_CHUNK_BYTES];
        let mut pending_len = read_full(&mut input, &mut pending)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        let mut index: u32 = 0;
        loop {
            let next_len = read_full(&mut input, &mut next)
                .await
                .map_err(|error| CryptoError::Io(error.to_string()))?;
            let final_flag = next_len == 0;
            let aad = v3_aad(&header, &options.target, &options.id, index, final_flag);
            let nonce = Nonce::from(v3_nonce(&prefix_array, index, final_flag));
            let sealed = cipher
                .encrypt(
                    &nonce,
                    Payload {
                        msg: &pending[..pending_len],
                        aad: &aad,
                    },
                )
                .map_err(|_| CryptoError::Envelope("encryption failed".to_owned()))?;
            let mut frame = Vec::with_capacity(1 + 4 + sealed.len());
            frame.push(u8::from(final_flag));
            frame.extend_from_slice(&(pending_len as u32).to_be_bytes());
            frame.extend_from_slice(&sealed);
            output
                .write_all(&frame)
                .await
                .map_err(|error| CryptoError::Io(error.to_string()))?;
            cipher_hasher.update(&frame);
            if final_flag {
                break;
            }
            std::mem::swap(&mut pending, &mut next);
            pending_len = next_len;
            index = index
                .checked_add(1)
                .ok_or_else(|| CryptoError::Envelope("too many envelope chunks".to_owned()))?;
        }
        output
            .sync_all()
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        drop(output);
        fs::rename(&tmp, dest_path)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        Ok::<String, CryptoError>(hex::encode(cipher_hasher.finalize()))
    }
    .await;
    if let Some(holder) = staging_holder {
        let _ = fs::remove_file(holder).await;
    }
    let sha256_ciphertext = match write_result {
        Ok(sha) => sha,
        Err(error) => {
            let _ = fs::remove_file(&tmp).await;
            return Err(error);
        }
    };
    let ciphertext_bytes = fs::metadata(dest_path)
        .await
        .map_err(|error| CryptoError::Io(error.to_string()))?
        .len();

    Ok(SealResult {
        salt_hex: hex::encode(&salt),
        iv_hex: hex::encode(&prefix),
        auth_tag_hex: String::new(),
        sha256_plaintext,
        sha256_ciphertext,
        uncompressed_bytes: uncompressed,
        compressed_bytes: ciphertext_bytes,
    })
}

async fn hash_file(path: &Path) -> Result<(u64, String), CryptoError> {
    use tokio::io::AsyncReadExt;
    let mut file = fs::File::open(path)
        .await
        .map_err(|error| CryptoError::Io(format!("{}: {error}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; V3_CHUNK_BYTES];
    let mut total = 0_u64;
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    Ok((total, hex::encode(hasher.finalize())))
}

async fn read_full(file: &mut fs::File, buffer: &mut [u8]) -> std::io::Result<usize> {
    use tokio::io::AsyncReadExt;
    let mut filled = 0_usize;
    while filled < buffer.len() {
        let read = file.read(&mut buffer[filled..]).await?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    Ok(filled)
}

fn v3_nonce(prefix: &[u8; V3_PREFIX_BYTES], index: u32, final_flag: bool) -> [u8; IV_BYTES] {
    let mut nonce = [0_u8; IV_BYTES];
    nonce[..V3_PREFIX_BYTES].copy_from_slice(prefix);
    nonce[V3_PREFIX_BYTES..IV_BYTES - 1].copy_from_slice(&index.to_be_bytes());
    nonce[IV_BYTES - 1] = u8::from(final_flag);
    nonce
}

fn v3_aad(header: &[u8], target: &str, id: &str, index: u32, final_flag: bool) -> Vec<u8> {
    let mut aad = aad(header, target, id);
    aad.extend_from_slice(&index.to_be_bytes());
    aad.push(u8::from(final_flag));
    aad
}

pub async fn seal_buffer(
    data: &[u8],
    dest_path: &Path,
    options: &SealOptions,
) -> Result<SealResult, CryptoError> {
    seal_bytes(data, dest_path, options).await
}

async fn seal_bytes(
    plain: &[u8],
    dest_path: &Path,
    options: &SealOptions,
) -> Result<SealResult, CryptoError> {
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
    }

    let mut compressed_holder = None;
    let compressed: Vec<u8> = if options.compress {
        let staging = temp_sibling(dest_path).with_extension("zst");
        let plain_path = temp_sibling(dest_path).with_extension("plain");
        fs::write(&plain_path, plain)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        let result = zstd_compress(&plain_path, &staging, options.level, options.threads).await;
        let _ = fs::remove_file(&plain_path).await;
        if let Err(error) = result {
            let _ = fs::remove_file(&staging).await;
            return Err(error);
        }
        let bytes = fs::read(&staging)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        compressed_holder = Some(staging);
        bytes
    } else {
        plain.to_vec()
    };

    let salt = random_bytes(SALT_BYTES)?;
    let iv = random_bytes(IV_BYTES)?;
    let mut header = Vec::with_capacity(HEADER_BYTES);
    header.extend_from_slice(ENVELOPE_MAGIC);
    header.push(ENVELOPE_VERSION);
    header.extend_from_slice(&salt);
    header.extend_from_slice(&iv);

    let key = derive_payload_key(&options.master, &salt, &options.target, &options.id)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| CryptoError::Envelope("invalid payload key".to_owned()))?;
    let mut iv_array = [0_u8; IV_BYTES];
    iv_array.copy_from_slice(&iv);
    let nonce = Nonce::from(iv_array);
    let sealed = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: &compressed,
                aad: &aad(&header, &options.target, &options.id),
            },
        )
        .map_err(|_| CryptoError::Envelope("encryption failed".to_owned()))?;
    if sealed.len() < TAG_BYTES {
        return Err(CryptoError::Envelope(
            "encryption produced no tag".to_owned(),
        ));
    }
    let split = sealed.len() - TAG_BYTES;
    let (body, tag) = sealed.split_at(split);

    let mut ciphertext = header;
    ciphertext.extend_from_slice(body);
    ciphertext.extend_from_slice(tag);

    let tmp = temp_sibling(dest_path);
    let write_result = async {
        use tokio::io::AsyncWriteExt;
        let mut file = fs::File::create(&tmp)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        file.write_all(&ciphertext)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        file.sync_all()
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        fs::rename(&tmp, dest_path)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))
    }
    .await;
    if let Some(holder) = compressed_holder {
        let _ = fs::remove_file(holder).await;
    }
    write_result?;

    Ok(SealResult {
        salt_hex: hex::encode(&salt),
        iv_hex: hex::encode(&iv),
        auth_tag_hex: hex::encode(tag),
        sha256_plaintext: hex::encode(Sha256::digest(plain)),
        sha256_ciphertext: hex::encode(Sha256::digest(&ciphertext)),
        uncompressed_bytes: plain.len() as u64,
        compressed_bytes: ciphertext.len() as u64,
    })
}

#[derive(Debug, Clone)]
pub struct OpenResult {
    pub sha256_plaintext: String,
    pub bytes: u64,
}

/// Descrypts and authenticates an envelope, then decompresses it. Port of `openStream`/`openFile`.
pub async fn open_to_buffer(
    source: &Path,
    master: &[u8],
    target: &str,
    id: &str,
    compress: bool,
) -> Result<Vec<u8>, CryptoError> {
    // Every artifact written since R1 is PGBKv3 (chunked). WAL fetch and duplicate detection both
    // call this function, so it must understand both formats; PGBKv2 stays readable for old
    // artifacts. The decrypt still materialises one artifact (a WAL segment is 16 MiB) exactly as
    // the pre-R1 code did, but it goes through the streaming implementation.
    if envelope_is_v3(source).await? {
        let directory = tempfile::tempdir().map_err(|error| CryptoError::Io(error.to_string()))?;
        let plain = directory.path().join("plain.bin");
        open_v3_to_file(source, &plain, master, target, id, compress).await?;
        return fs::read(&plain)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()));
    }
    let ciphertext = fs::read(source)
        .await
        .map_err(|error| CryptoError::Io(format!("{}: {error}", source.display())))?;
    if ciphertext.len() < HEADER_BYTES + TAG_BYTES {
        return Err(CryptoError::Envelope(
            "cipher authentication failed: envelope is truncated".to_owned(),
        ));
    }
    let header = &ciphertext[..HEADER_BYTES];
    if &header[..ENVELOPE_MAGIC.len()] != ENVELOPE_MAGIC {
        return Err(CryptoError::Envelope(
            "not a pg-backup v2 envelope (bad magic)".to_owned(),
        ));
    }
    let version = header[ENVELOPE_MAGIC.len()];
    if version != ENVELOPE_VERSION {
        return Err(CryptoError::Envelope(format!(
            "unsupported envelope version {version}"
        )));
    }
    let salt_start = ENVELOPE_MAGIC.len() + 1;
    let salt = &header[salt_start..salt_start + SALT_BYTES];
    let iv = &header[salt_start + SALT_BYTES..HEADER_BYTES];
    let key = derive_payload_key(master, salt, target, id)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| CryptoError::Envelope("invalid payload key".to_owned()))?;
    let mut iv_array = [0_u8; IV_BYTES];
    iv_array.copy_from_slice(iv);
    let nonce = Nonce::from(iv_array);
    let body = &ciphertext[HEADER_BYTES..ciphertext.len() - TAG_BYTES];
    let tag = &ciphertext[ciphertext.len() - TAG_BYTES..];
    let mut sealed = body.to_vec();
    sealed.extend_from_slice(tag);
    let compressed = cipher
        .decrypt(
            &nonce,
            Payload {
                msg: &sealed,
                aad: &aad(header, target, id),
            },
        )
        .map_err(|_| {
            CryptoError::Envelope(
                "cipher authentication failed: ciphertext, header or context was modified"
                    .to_owned(),
            )
        })?;

    if !compress {
        return Ok(compressed);
    }
    let staging = tempfile::tempdir().map_err(|error| CryptoError::Io(error.to_string()))?;
    let input = staging.path().join("payload.zst");
    let output = staging.path().join("payload");
    fs::write(&input, &compressed)
        .await
        .map_err(|error| CryptoError::Io(error.to_string()))?;
    zstd_decompress(&input, &output).await?;
    fs::read(&output)
        .await
        .map_err(|error| CryptoError::Io(error.to_string()))
}

/// Decrypts to a temp file and renames it into place only after authentication succeeds.
pub async fn open_to_file(
    source: &Path,
    dest_path: &Path,
    master: &[u8],
    target: &str,
    id: &str,
    compress: bool,
) -> Result<OpenResult, CryptoError> {
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
    }
    if envelope_is_v3(source).await? {
        return open_v3_to_file(source, dest_path, master, target, id, compress).await;
    }
    // Legacy PGBKv2 artifacts stay readable; they are only ever the pre-change backups.
    let plain = open_to_buffer(source, master, target, id, compress).await?;
    let tmp = temp_sibling(dest_path);
    let write_result = async {
        use tokio::io::AsyncWriteExt;
        let mut file = fs::File::create(&tmp)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        file.write_all(&plain)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        file.sync_all()
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        fs::rename(&tmp, dest_path)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))
    }
    .await;
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp).await;
    }
    write_result?;
    Ok(OpenResult {
        sha256_plaintext: hex::encode(Sha256::digest(&plain)),
        bytes: plain.len() as u64,
    })
}

async fn envelope_is_v3(source: &Path) -> Result<bool, CryptoError> {
    use tokio::io::AsyncReadExt;
    let mut file = fs::File::open(source)
        .await
        .map_err(|error| CryptoError::Io(format!("{}: {error}", source.display())))?;
    let mut magic = [0_u8; 6];
    match file.read_exact(&mut magic).await {
        Ok(_) => Ok(magic == *ENVELOPE_V3_MAGIC),
        Err(_) => Err(CryptoError::Envelope(
            "cipher authentication failed: envelope is truncated".to_owned(),
        )),
    }
}

async fn open_v3_to_file(
    source: &Path,
    dest_path: &Path,
    master: &[u8],
    target: &str,
    id: &str,
    compress: bool,
) -> Result<OpenResult, CryptoError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut input = fs::File::open(source)
        .await
        .map_err(|error| CryptoError::Io(format!("{}: {error}", source.display())))?;
    let mut header = vec![0_u8; V3_HEADER_BYTES];
    input.read_exact(&mut header).await.map_err(|_| {
        CryptoError::Envelope("cipher authentication failed: envelope is truncated".to_owned())
    })?;
    if &header[..ENVELOPE_V3_MAGIC.len()] != ENVELOPE_V3_MAGIC {
        return Err(CryptoError::Envelope(
            "not a pg-backup v3 envelope (bad magic)".to_owned(),
        ));
    }
    if header[ENVELOPE_V3_MAGIC.len()] != ENVELOPE_V3_VERSION {
        return Err(CryptoError::Envelope(format!(
            "unsupported envelope version {}",
            header[ENVELOPE_V3_MAGIC.len()]
        )));
    }
    let salt_start = ENVELOPE_V3_MAGIC.len() + 1;
    let salt = &header[salt_start..salt_start + SALT_BYTES];
    let prefix_start = salt_start + SALT_BYTES;
    let mut prefix_bytes = [0_u8; V3_PREFIX_BYTES];
    prefix_bytes.copy_from_slice(&header[prefix_start..prefix_start + V3_PREFIX_BYTES]);
    let key = derive_payload_key(master, salt, target, id)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| CryptoError::Envelope("invalid payload key".to_owned()))?;

    let staging_dir = tempfile::tempdir().map_err(|error| CryptoError::Io(error.to_string()))?;
    let staged = staging_dir.path().join("payload.bin");
    let tmp = temp_sibling(dest_path);
    let result = async {
        let mut staged_file = if compress {
            fs::File::create(&staged)
                .await
                .map_err(|error| CryptoError::Io(error.to_string()))?
        } else {
            fs::File::create(&tmp)
                .await
                .map_err(|error| CryptoError::Io(error.to_string()))?
        };
        let mut plain_hasher = Sha256::new();
        let mut total = 0_u64;
        let mut index: u32 = 0;
        loop {
            let mut flag = [0_u8; 1];
            input.read_exact(&mut flag).await.map_err(|_| {
                CryptoError::Envelope(
                    "cipher authentication failed: envelope is truncated".to_owned(),
                )
            })?;
            let final_flag = flag[0] != 0;
            let mut len_bytes = [0_u8; 4];
            input.read_exact(&mut len_bytes).await.map_err(|_| {
                CryptoError::Envelope(
                    "cipher authentication failed: envelope is truncated".to_owned(),
                )
            })?;
            let plain_len = u32::from_be_bytes(len_bytes) as usize;
            if plain_len > V3_CHUNK_BYTES {
                return Err(CryptoError::Envelope(format!(
                    "envelope chunk exceeds {V3_CHUNK_BYTES} bytes"
                )));
            }
            let mut sealed = vec![0_u8; plain_len + TAG_BYTES];
            input.read_exact(&mut sealed).await.map_err(|_| {
                CryptoError::Envelope(
                    "cipher authentication failed: envelope is truncated".to_owned(),
                )
            })?;
            let aad = v3_aad(&header, target, id, index, final_flag);
            let nonce = Nonce::from(v3_nonce(&prefix_bytes, index, final_flag));
            let chunk = cipher
                .decrypt(
                    &nonce,
                    Payload {
                        msg: &sealed,
                        aad: &aad,
                    },
                )
                .map_err(|_| {
                    CryptoError::Envelope(
                        "cipher authentication failed: ciphertext, header or context was modified"
                            .to_owned(),
                    )
                })?;
            plain_hasher.update(&chunk);
            total += chunk.len() as u64;
            staged_file
                .write_all(&chunk)
                .await
                .map_err(|error| CryptoError::Io(error.to_string()))?;
            index = index
                .checked_add(1)
                .ok_or_else(|| CryptoError::Envelope("too many envelope chunks".to_owned()))?;
            if final_flag {
                break;
            }
        }
        let mut trailing = [0_u8; 1];
        if input
            .read(&mut trailing)
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?
            != 0
        {
            return Err(CryptoError::Envelope(
                "cipher authentication failed: trailing bytes after the final chunk".to_owned(),
            ));
        }
        staged_file
            .sync_all()
            .await
            .map_err(|error| CryptoError::Io(error.to_string()))?;
        drop(staged_file);
        if compress {
            zstd_decompress(&staged, &tmp).await?;
            let (size, sha) = hash_file(&tmp).await?;
            return Ok::<(u64, String), CryptoError>((size, sha));
        }
        Ok::<(u64, String), CryptoError>((total, hex::encode(plain_hasher.finalize())))
    }
    .await;
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp).await;
        return Err(error);
    }
    let (bytes, sha256_plaintext) = result?;
    if let Err(error) = fs::rename(&tmp, dest_path).await {
        let _ = fs::remove_file(&tmp).await;
        return Err(CryptoError::Io(error.to_string()));
    }
    Ok(OpenResult {
        sha256_plaintext,
        bytes,
    })
}

// ---------------------------------------------------------------------------
// Signed manifests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestEncryption {
    pub algorithm: String,
    pub kdf: String,
    pub salt_hex: String,
    pub iv_hex: String,
    pub auth_tag_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PgVerifyBackup {
    pub verified: bool,
    pub manifest_checksum_algorithm: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRecord {
    pub sha256_ciphertext: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub schema_version: u32,
    pub backup_id: String,
    pub target: String,
    pub kind: String,
    pub engine: String,
    pub cluster_topology: String,
    pub started_at: String,
    pub completed_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_lsn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_lsn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wal_segment_start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wal_segment_end: Option<String>,
    /// Backup chain: the manifest id this incremental backup was taken against.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_backup_id: Option<String>,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
    pub sha256_plaintext: String,
    pub sha256_ciphertext: String,
    pub encryption: ManifestEncryption,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pg_verify_backup: Option<PgVerifyBackup>,
    /// Companion artifacts (logical dumps) recorded as file name -> sha256 of ciphertext.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<BTreeMap<String, ArtifactRecord>>,
    pub storage_targets: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

fn manifest_payload(manifest: &BackupManifest) -> String {
    let mut value = serde_json::to_value(manifest).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.remove("signature");
    }
    stable_json(&value)
}

pub fn sign_manifest(
    manifest: &BackupManifest,
    master: &[u8],
) -> Result<BackupManifest, CryptoError> {
    let key = derive_manifest_key(master)?;
    let mut mac = HmacSha256::new_from_slice(&key)
        .map_err(|_| CryptoError::Envelope("invalid manifest key".to_owned()))?;
    mac.update(manifest_payload(manifest).as_bytes());
    let signature = hex::encode(mac.finalize().into_bytes());
    let mut signed = manifest.clone();
    signed.signature = Some(signature);
    Ok(signed)
}

pub fn verify_manifest_signature(manifest: &BackupManifest, master: &[u8]) -> bool {
    let Some(signature) = manifest.signature.as_deref() else {
        return false;
    };
    if signature.is_empty() {
        return false;
    }
    let Ok(key) = derive_manifest_key(master) else {
        return false;
    };
    let Ok(mut mac) = HmacSha256::new_from_slice(&key) else {
        return false;
    };
    mac.update(manifest_payload(manifest).as_bytes());
    match hex::decode(signature) {
        Ok(actual) => mac.verify_slice(&actual).is_ok(),
        Err(_) => false,
    }
}

/// Signs arbitrary catalog JSON text (used for catalog mirroring).
pub fn sign_text(text: &str, master: &[u8]) -> Result<String, CryptoError> {
    let key = derive_manifest_key(master)?;
    let mut mac = HmacSha256::new_from_slice(&key)
        .map_err(|_| CryptoError::Envelope("invalid manifest key".to_owned()))?;
    mac.update(text.as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

pub fn verify_text_signature(text: &str, signature: &str, master: &[u8]) -> bool {
    let Ok(expected) = sign_text(text, master) else {
        return false;
    };
    let expected_bytes = hex::decode(expected).unwrap_or_default();
    let cleaned: String = signature.chars().filter(char::is_ascii_hexdigit).collect();
    let Ok(actual) = hex::decode(cleaned) else {
        return false;
    };
    if actual.len() != expected_bytes.len() {
        return false;
    }
    // Constant-time comparison of the two MACs.
    let mut difference = 0_u8;
    for (left, right) in expected_bytes.iter().zip(actual.iter()) {
        difference |= left ^ right;
    }
    difference == 0
}

fn hmac_key_from_hex(key_hex: &str) -> Vec<u8> {
    let normalized = key_hex.trim();
    if !normalized.is_empty()
        && normalized.bytes().all(|byte| byte.is_ascii_hexdigit())
        && normalized.len().is_multiple_of(2)
    {
        hex::decode(normalized).unwrap_or_else(|_| normalized.as_bytes().to_vec())
    } else {
        normalized.as_bytes().to_vec()
    }
}

/// HMAC-SHA256 over a stable-JSON payload with the raw (hex) key bytes.
pub fn sign_stable_json(payload: &Value, key_hex: &str) -> Result<String, CryptoError> {
    let key = hmac_key_from_hex(key_hex);
    let mut mac = HmacSha256::new_from_slice(&key)
        .map_err(|_| CryptoError::Envelope("invalid HMAC key".to_owned()))?;
    mac.update(stable_json(payload).as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

#[must_use]
pub fn verify_stable_json(payload: &Value, signature: &str, key_hex: &str) -> bool {
    let Ok(expected_hex) = sign_stable_json(payload, key_hex) else {
        return false;
    };
    let Ok(expected) = hex::decode(expected_hex) else {
        return false;
    };
    let Ok(actual) = hex::decode(signature) else {
        return false;
    };
    if actual.len() != expected.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (left, right) in expected.iter().zip(actual.iter()) {
        difference |= left ^ right;
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn master_key_rejects_short_and_malformed_values() {
        assert!(master_key_from_hex("abcd").is_err());
        assert!(master_key_from_hex(&"zz".repeat(16)).is_err());
        assert!(master_key_from_hex(&"a".repeat(33)).is_err());
    }

    #[tokio::test]
    async fn streaming_envelope_round_trips_and_matches_the_manifest_hashes() {
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("payload.bin");
        let payload: Vec<u8> = (0..(3 * 1024 * 1024 + 12_345_u32))
            .map(|value| (value % 251) as u8)
            .collect();
        fs::write(&source, &payload).await.expect("write payload");
        let sealed = directory.path().join("payload.pgbk");
        let master = master_key_from_hex(KEY).expect("key");
        let mut options = SealOptions::new(&master, "postgres_core", "bkp_stream");
        options.compress = false;
        let seal = seal_file(&source, &sealed, &options).await.expect("seal");
        assert_eq!(seal.uncompressed_bytes, payload.len() as u64);
        assert_eq!(seal.sha256_plaintext, hex::encode(Sha256::digest(&payload)));
        assert_eq!(
            seal.sha256_ciphertext,
            hex::encode(Sha256::digest(
                fs::read(&sealed).await.expect("read sealed")
            ))
        );
        // Streaming header: magic + version + salt + prefix.
        let head = fs::read(&sealed).await.expect("head");
        assert_eq!(&head[..ENVELOPE_V3_MAGIC.len()], ENVELOPE_V3_MAGIC);
        assert_eq!(head[ENVELOPE_V3_MAGIC.len()], ENVELOPE_V3_VERSION);

        let restored = directory.path().join("restored.bin");
        let open = open_to_file(
            &sealed,
            &restored,
            &master,
            "postgres_core",
            "bkp_stream",
            false,
        )
        .await
        .expect("open");
        assert_eq!(open.bytes, payload.len() as u64);
        assert_eq!(open.sha256_plaintext, seal.sha256_plaintext);
        assert_eq!(fs::read(&restored).await.expect("restored"), payload);

        // A flipped byte must fail authentication and must not publish the destination.
        let failed = directory.path().join("failed.bin");
        let mut corrupted = fs::read(&sealed).await.expect("corrupt read");
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0x01;
        let corrupted_path = directory.path().join("corrupted.pgbk");
        fs::write(&corrupted_path, &corrupted).await.expect("write");
        assert!(open_to_file(
            &corrupted_path,
            &failed,
            &master,
            "postgres_core",
            "bkp_stream",
            false
        )
        .await
        .is_err());
        assert!(!failed.exists());
    }

    #[tokio::test]
    async fn streaming_envelope_round_trips_with_compression() {
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("payload.bin");
        let payload: Vec<u8> = (0..(2 * 1024 * 1024 + 7_u32))
            .map(|value| (value % 251) as u8)
            .collect();
        fs::write(&source, &payload).await.expect("write");
        let sealed = directory.path().join("payload.pgbk");
        let master = master_key_from_hex(KEY).expect("key");
        let mut options = SealOptions::new(&master, "postgres_core", "bkp_zstd");
        options.compress = true;
        let seal = seal_file(&source, &sealed, &options).await.expect("seal");
        assert_eq!(seal.uncompressed_bytes, payload.len() as u64);
        let restored = directory.path().join("restored.bin");
        open_to_file(
            &sealed,
            &restored,
            &master,
            "postgres_core",
            "bkp_zstd",
            true,
        )
        .await
        .expect("open");
        assert_eq!(fs::read(&restored).await.expect("restored"), payload);
    }

    #[tokio::test]
    async fn the_buffered_reader_opens_a_streamed_wal_envelope() {
        // Regression: WAL fetch and the duplicate check call `open_to_buffer`; before the fix it
        // only understood PGBKv2 and every streamed WAL segment failed to decrypt.
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("wal.bin");
        let payload = vec![0x5a_u8; 16 * 1024];
        fs::write(&source, &payload).await.expect("write");
        let sealed = directory.path().join("wal.enc");
        let master = master_key_from_hex(KEY).expect("key");
        let mut options =
            SealOptions::new(&master, "wal:postgres_core", "000000010000000000000001");
        options.level = 3;
        options.threads = "-T1";
        let seal = seal_file(&source, &sealed, &options).await.expect("seal");
        assert!(!seal.auth_tag_hex.is_empty() || seal.iv_hex.len() == V3_PREFIX_BYTES * 2);
        let opened = open_to_buffer(
            &sealed,
            &master,
            "wal:postgres_core",
            "000000010000000000000001",
            true,
        )
        .await
        .expect("v3 buffer open");
        assert_eq!(opened, payload);
    }

    #[tokio::test]
    async fn streaming_envelope_supports_an_empty_object() {
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("empty.bin");
        fs::write(&source, b"").await.expect("write");
        let sealed = directory.path().join("empty.pgbk");
        let master = master_key_from_hex(KEY).expect("key");
        let mut options = SealOptions::new(&master, "postgres_core", "bkp_empty");
        options.compress = false;
        let seal = seal_file(&source, &sealed, &options).await.expect("seal");
        assert_eq!(seal.uncompressed_bytes, 0);
        let restored = directory.path().join("empty.out");
        open_to_file(
            &sealed,
            &restored,
            &master,
            "postgres_core",
            "bkp_empty",
            false,
        )
        .await
        .expect("open");
        assert_eq!(fs::metadata(&restored).await.expect("meta").len(), 0);
    }

    #[test]
    fn payload_keys_are_domain_separated() {
        let master = master_key_from_hex(KEY).expect("key");
        let salt = vec![7_u8; SALT_BYTES];
        let base = derive_payload_key(&master, &salt, "postgres_core", "bkp_1").expect("key");
        let variants = [
            derive_payload_key(&master, &salt, "audit_db", "bkp_1").expect("key"),
            derive_payload_key(&master, &salt, "redis", "bkp_1").expect("key"),
            derive_payload_key(&master, &salt, "postgres_core", "bkp_2").expect("key"),
            derive_payload_key(&master, &[8_u8; SALT_BYTES], "postgres_core", "bkp_1")
                .expect("key"),
        ];
        for variant in variants {
            assert_ne!(variant, base);
        }
        assert_ne!(
            derive_manifest_key(&master).expect("key"),
            derive_payload_key(&master, &[0_u8; SALT_BYTES], "catalog", "x").expect("key")
        );
    }
}
