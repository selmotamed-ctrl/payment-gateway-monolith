//! Atomic filesystem blob store.
//!
//! Byte-identical semantics to the TS `FsBlobStore`: same bucket directories, same path rules,
//! atomic write through `tmp/<uuid>.part` with fsync then rename, mode 0640, the same `.trash`
//! layout and the same list/stat shapes.

#![forbid(unsafe_code)]

use std::path::{Component, Path, PathBuf};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::plane::ExecutionPlane;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum BucketTier {
    Hot,
    Cold,
    Quarantine,
}

impl BucketTier {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_uppercase().as_str() {
            "HOT" => Some(Self::Hot),
            "COLD" => Some(Self::Cold),
            "QUARANTINE" => Some(Self::Quarantine),
            _ => None,
        }
    }

    #[must_use]
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Hot => "hot",
            Self::Cold => "cold",
            Self::Quarantine => "quarantine",
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hot => "HOT",
            Self::Cold => "COLD",
            Self::Quarantine => "QUARANTINE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobListEntry {
    pub bucket: String,
    #[serde(rename = "relPath")]
    pub rel_path: String,
    #[serde(rename = "byteSize")]
    pub byte_size: u64,
    #[serde(rename = "mtimeMs")]
    pub mtime_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlobHealthReport {
    pub ok: bool,
    pub mode: String,
    #[serde(rename = "rootDirOrUrl")]
    pub root_dir_or_url: String,
    #[serde(rename = "freeBytes")]
    pub free_bytes: u64,
    #[serde(rename = "latencyMs")]
    pub latency_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("Unsafe storage relative path rejected: \"{0}\"")]
    UnsafePath(String),
    #[error("Path traversal outside bucket root rejected: {0}")]
    Traversal(String),
    #[error("Invalid storage bucket tier: {0}")]
    InvalidBucket(String),
    #[error("BLOB_NOT_FOUND")]
    NotFound,
    #[error("storage I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("request body exceeds {0} bytes")]
    BodyTooLarge(usize),
    #[error("BLOB_SHA256_MISMATCH: expected {0}")]
    HashMismatch(String),
    #[error(
        "plaintext object-storage transport is refused for '{0}'; configure mTLS (https) or opt in explicitly"
    )]
    InsecureTransport(String),
    #[error("object-storage response exceeds {0} bytes")]
    ResponseTooLarge(usize),
}

impl StorageError {
    /// True when the backend was unavailable, so retrying later may succeed.
    ///
    /// A missing blob (`NotFound`), an unsafe path or an integrity failure is definitive: callers
    /// such as the scrub must never treat those as transient and hide real corruption.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        matches!(self, Self::Io(_))
    }
}

#[async_trait]
pub trait BlobStore: Send + Sync {
    async fn put(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        data: &[u8],
    ) -> Result<(u64, String), StorageError>;
    async fn read_bytes(&self, bucket: BucketTier, rel_path: &str)
        -> Result<Vec<u8>, StorageError>;
    async fn stat(&self, bucket: BucketTier, rel_path: &str) -> Result<(bool, u64), StorageError>;
    async fn move_to_trash(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        trash_date_iso: Option<&str>,
    ) -> Result<(), StorageError>;
    async fn purge_trash_older_than(&self, cutoff_date_iso: &str) -> Result<u64, StorageError>;
    async fn list(
        &self,
        bucket: BucketTier,
        prefix: &str,
    ) -> Result<Vec<BlobListEntry>, StorageError>;
    async fn health_check(&self) -> BlobHealthReport;
}

/// `sanitizeRelPath`: POSIX-normalise, strip leading slashes, reject `..`, `.` and NUL.
pub fn sanitize_rel_path(rel_path: &str) -> Result<String, StorageError> {
    if rel_path.contains('\0') {
        return Err(StorageError::UnsafePath(rel_path.to_owned()));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in rel_path.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Err(StorageError::UnsafePath(rel_path.to_owned())),
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(StorageError::UnsafePath(rel_path.to_owned()));
    }
    Ok(parts.join("/"))
}

/// A filesystem blob store rooted at `<base_root>/<plane>` (for example `vault/live`).
///
/// The plane directory is a hard namespace boundary: listing, trash and purge operations only
/// ever see blobs inside this plane's subtree. `FsBlobStore::new` defaults to the process
/// execution plane (`EXECUTION_PLANE`, LIVE when unset); use [`FsBlobStore::new_for_plane`] when a
/// process manages both planes (the vault daemon and backup daemon).
#[derive(Debug, Clone)]
pub struct FsBlobStore {
    base_root: PathBuf,
    root_dir: PathBuf,
    plane: ExecutionPlane,
}

impl FsBlobStore {
    pub async fn new(root_dir: impl Into<PathBuf>) -> Result<Self, StorageError> {
        Self::new_for_plane(root_dir, ExecutionPlane::from_env()).await
    }

    pub async fn new_for_plane(
        base_root: impl Into<PathBuf>,
        plane: ExecutionPlane,
    ) -> Result<Self, StorageError> {
        let base_root = base_root.into();
        let absolute = std::path::absolute(&base_root)?;
        let root_dir = absolute.join(plane.dir_name());
        let store = Self {
            base_root: absolute,
            root_dir,
            plane,
        };
        store.ensure_layout().await?;
        Ok(store)
    }

    pub async fn ensure_layout(&self) -> Result<(), StorageError> {
        for sub in ["hot", "cold", "quarantine", "tmp", ".trash"] {
            fs::create_dir_all(self.root_dir.join(sub)).await?;
        }
        Ok(())
    }

    #[must_use]
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// The shared vault root that contains every plane subtree.
    #[must_use]
    pub fn base_root(&self) -> &Path {
        &self.base_root
    }

    #[must_use]
    pub fn plane(&self) -> ExecutionPlane {
        self.plane
    }

    /// Write a blob atomically, reusing a caller-verified SHA-256 hex digest when provided so
    /// verified PUTs do not hash the payload twice.
    pub async fn put_with_sha256(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        data: &[u8],
        known_sha256_hex: Option<&str>,
    ) -> Result<(u64, String), StorageError> {
        let target = self.resolve(bucket, rel_path)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp_path = self
            .root_dir
            .join("tmp")
            .join(format!("{}.part", Uuid::new_v4()));
        let mut file = tokio::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o640)
            .open(&tmp_path)
            .await?;
        file.write_all(data).await?;
        file.sync_all().await?;
        drop(file);
        // tokio::fs::rename replaces the target atomically on POSIX.
        if let Err(error) = fs::rename(&tmp_path, &target).await {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(error.into());
        }
        // Persist the directory entry too: `sync_all` above only guarantees the temporary inode.
        // Best effort, because some filesystems refuse a directory fsync and the rename is already
        // atomic; a crash may still lose the entry, never a partially written file.
        if let Some(parent) = target.parent() {
            if let Ok(directory) = fs::File::open(parent).await {
                let _ = directory.sync_all().await;
            }
        }
        let sha256_hex = match known_sha256_hex {
            Some(existing) => existing.to_owned(),
            None => hex::encode(Sha256::digest(data)),
        };
        Ok((data.len() as u64, sha256_hex))
    }

    /// Stream a source file into a blob with a fixed 64 KiB buffer, computing the SHA-256 and
    /// never materialising the payload in memory. Used by the object-storage daemon for
    /// multi-GB PUTs.
    pub async fn put_file_with_sha256(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        source: &Path,
        known_sha256_hex: Option<&str>,
    ) -> Result<(u64, String), StorageError> {
        let target = self.resolve(bucket, rel_path)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp_path = self
            .root_dir
            .join("tmp")
            .join(format!("{}.part", Uuid::new_v4()));
        let copied = async {
            let mut input = fs::File::open(source).await?;
            let mut output = tokio::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o640)
                .open(&tmp_path)
                .await?;
            let mut hasher = Sha256::new();
            let mut buffer = vec![0_u8; 64 * 1024];
            let mut total = 0_u64;
            loop {
                let read = input.read(&mut buffer).await?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                output.write_all(&buffer[..read]).await?;
                total += read as u64;
            }
            output.sync_all().await?;
            Ok::<(u64, String), StorageError>((total, hex::encode(hasher.finalize())))
        }
        .await;
        let (total, sha256_hex) = match copied {
            Ok(value) => value,
            Err(error) => {
                let _ = fs::remove_file(&tmp_path).await;
                return Err(error);
            }
        };
        if let Some(expected) = known_sha256_hex {
            if expected != sha256_hex {
                let _ = fs::remove_file(&tmp_path).await;
                return Err(StorageError::HashMismatch(expected.to_owned()));
            }
        }
        if let Err(error) = fs::rename(&tmp_path, &target).await {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(error.into());
        }
        if let Some(parent) = target.parent() {
            if let Ok(directory) = fs::File::open(parent).await {
                let _ = directory.sync_all().await;
            }
        }
        Ok((total, sha256_hex))
    }

    /// Verify a fully written spool file and publish it with a rename, without copying its bytes.
    ///
    /// The daemon spools an upload into [`Self::tmp_dir`] on the same filesystem as the target.
    /// Hashing the spool is a read-only pass; the payload is then moved into place atomically, so
    /// a multi-GB PUT is written once instead of twice.
    pub async fn put_spooled_file_with_sha256(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        source: &Path,
        expected_sha256_hex: &str,
    ) -> Result<(u64, String), StorageError> {
        let mut input = fs::File::open(source).await?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let read = input.read(&mut buffer).await?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        let sha256_hex = hex::encode(hasher.finalize());
        if sha256_hex != expected_sha256_hex {
            let _ = fs::remove_file(source).await;
            return Err(StorageError::HashMismatch(expected_sha256_hex.to_owned()));
        }
        self.publish_spooled_file(bucket, rel_path, source, &sha256_hex)
            .await
    }

    /// Publish a spool file whose SHA-256 was computed while it was written.
    ///
    /// No second read is needed: the daemon hashed the bytes during the streaming spool and has
    /// not published this random, `create_new` path to any other writer. The rename keeps the
    /// write count at one payload size; the only extra work is the directory fsync.
    pub async fn publish_spooled_file(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        source: &Path,
        sha256_hex: &str,
    ) -> Result<(u64, String), StorageError> {
        let tmp_dir = self.tmp_dir();
        if !source.starts_with(&tmp_dir) {
            return Err(StorageError::Traversal(source.display().to_string()));
        }
        let target = self.resolve(bucket, rel_path)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }
        let total = fs::metadata(source).await?.len();
        if let Err(error) = fs::rename(source, &target).await {
            // The spool and vault are normally on one filesystem. If they are not, keep the
            // original streaming-copy path (the caller cleans the spool up).
            if error.raw_os_error() == Some(18) {
                return self
                    .put_file_with_sha256(bucket, rel_path, source, Some(sha256_hex))
                    .await;
            }
            return Err(error.into());
        }
        // Best effort, as in `put_file_with_sha256`: the rename is already atomic, and a crash
        // may lose the directory entry but never a partially written blob.
        if let Some(parent) = target.parent() {
            if let Ok(directory) = fs::File::open(parent).await {
                let _ = directory.sync_all().await;
            }
        }
        Ok((total, sha256_hex.to_owned()))
    }

    /// Directory used for daemon spool files (disk-backed, inside the vault root).
    #[must_use]
    pub fn tmp_dir(&self) -> PathBuf {
        self.root_dir.join("tmp")
    }

    /// Resolve a blob path for streaming readers (GET). The path is validated by `resolve`.
    pub fn path_for(&self, bucket: BucketTier, rel_path: &str) -> Result<PathBuf, StorageError> {
        self.resolve(bucket, rel_path)
    }

    fn resolve(&self, bucket: BucketTier, rel_path: &str) -> Result<PathBuf, StorageError> {
        let safe = sanitize_rel_path(rel_path)?;
        let bucket_root = self.root_dir.join(bucket.dir_name());
        let resolved = bucket_root.join(&safe);
        // Normalise lexically; no symlink resolution (the store never creates symlinks).
        let mut normalised = PathBuf::new();
        for component in resolved.components() {
            match component {
                Component::ParentDir => {
                    normalised.pop();
                }
                Component::CurDir => {}
                other => normalised.push(other.as_os_str()),
            }
        }
        if !normalised.starts_with(&bucket_root) {
            return Err(StorageError::Traversal(rel_path.to_owned()));
        }
        Ok(normalised)
    }
}

#[async_trait]
impl BlobStore for FsBlobStore {
    async fn put(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        data: &[u8],
    ) -> Result<(u64, String), StorageError> {
        self.put_with_sha256(bucket, rel_path, data, None).await
    }

    async fn read_bytes(
        &self,
        bucket: BucketTier,
        rel_path: &str,
    ) -> Result<Vec<u8>, StorageError> {
        let target = self.resolve(bucket, rel_path)?;
        match fs::read(&target).await {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(StorageError::NotFound)
            }
            Err(error) => Err(error.into()),
        }
    }

    async fn stat(&self, bucket: BucketTier, rel_path: &str) -> Result<(bool, u64), StorageError> {
        let target = self.resolve(bucket, rel_path)?;
        match fs::metadata(&target).await {
            Ok(metadata) => Ok((metadata.is_file(), metadata.len())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((false, 0)),
            // A transient EACCES/EIO must not look like "absent": the WORM publisher would
            // overwrite an existing anchor (Campaign v2 R8).
            Err(error) => Err(error.into()),
        }
    }

    async fn move_to_trash(
        &self,
        bucket: BucketTier,
        rel_path: &str,
        trash_date_iso: Option<&str>,
    ) -> Result<(), StorageError> {
        let target = self.resolve(bucket, rel_path)?;
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let requested: String = trash_date_iso
            .unwrap_or(&today)
            .chars()
            .filter(|ch| ch.is_ascii_digit() || *ch == '-')
            .collect();
        let day = if valid_day(&requested) {
            requested
        } else {
            today
        };
        let safe = sanitize_rel_path(rel_path)?;
        let trash_target = self
            .root_dir
            .join(".trash")
            .join(day)
            .join(bucket.dir_name())
            .join(safe);
        if let Some(parent) = trash_target.parent() {
            fs::create_dir_all(parent).await?;
        }
        match fs::rename(&target, &trash_target).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    async fn purge_trash_older_than(&self, cutoff_date_iso: &str) -> Result<u64, StorageError> {
        let trash_root = self.root_dir.join(".trash");
        let mut entries = match fs::read_dir(&trash_root).await {
            Ok(entries) => entries,
            Err(_) => return Ok(0),
        };
        let mut purged = 0;
        while let Some(entry) = entries.next_entry().await? {
            let file_type = entry.file_type().await?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if file_type.is_dir() && valid_day(&name) && name.as_str() < cutoff_date_iso {
                fs::remove_dir_all(entry.path()).await?;
                purged += 1;
            }
        }
        Ok(purged)
    }

    async fn list(
        &self,
        bucket: BucketTier,
        prefix: &str,
    ) -> Result<Vec<BlobListEntry>, StorageError> {
        let bucket_root = self.root_dir.join(bucket.dir_name());
        let clean_prefix = if prefix.is_empty() {
            String::new()
        } else {
            sanitize_rel_path(prefix)?
        };
        let mut results = Vec::new();
        let mut stack = vec![bucket_root.clone()];
        while let Some(dir) = stack.pop() {
            let mut entries = match fs::read_dir(&dir).await {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            while let Some(entry) = entries.next_entry().await? {
                let file_type = entry.file_type().await?;
                if file_type.is_dir() {
                    stack.push(entry.path());
                } else if file_type.is_file() {
                    let relative = entry
                        .path()
                        .strip_prefix(&bucket_root)
                        .map(|path| path.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_default();
                    if !clean_prefix.is_empty() && !relative.starts_with(&clean_prefix) {
                        continue;
                    }
                    let metadata = entry.metadata().await?;
                    let mtime_ms = metadata
                        .modified()
                        .ok()
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|duration| duration.as_millis() as i64)
                        .unwrap_or(0);
                    results.push(BlobListEntry {
                        bucket: bucket.as_str().to_owned(),
                        rel_path: relative,
                        byte_size: metadata.len(),
                        mtime_ms,
                    });
                }
            }
        }
        results.sort_by(|left, right| left.rel_path.cmp(&right.rel_path));
        Ok(results)
    }

    async fn health_check(&self) -> BlobHealthReport {
        let started = std::time::Instant::now();
        let mode = "FS_LOCAL".to_owned();
        let root = self.root_dir.display().to_string();
        let probe_path = self
            .root_dir
            .join("tmp")
            .join(format!(".health-{}", Uuid::new_v4()));
        let result = async {
            fs::write(&probe_path, b"ok").await?;
            fs::remove_file(&probe_path).await?;
            Ok::<(), std::io::Error>(())
        }
        .await;
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
        let latency_ms = (latency_ms * 100.0).round() / 100.0;
        match result {
            Ok(()) => {
                let root_dir = self.root_dir.clone();
                let free = tokio::task::spawn_blocking(move || free_bytes(&root_dir))
                    .await
                    .unwrap_or(0);
                BlobHealthReport {
                    ok: true,
                    mode,
                    root_dir_or_url: root,
                    free_bytes: free,
                    latency_ms,
                    error: None,
                }
            }
            Err(error) => BlobHealthReport {
                ok: false,
                mode,
                root_dir_or_url: root,
                free_bytes: 0,
                latency_ms,
                error: Some(error.to_string()),
            },
        }
    }
}

fn valid_day(value: &str) -> bool {
    value.len() == 10
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[7] == b'-'
        && value
            .bytes()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
}

fn free_bytes(path: &Path) -> u64 {
    // nix::sys::statvfs is safe and returns the same bavail * bsize value as the TS store.
    nix::sys::statvfs::statvfs(path)
        .map(|stat| stat.blocks_available().saturating_mul(stat.fragment_size()))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_errors_are_transient_only_when_the_backend_is_unavailable() {
        assert!(StorageError::Io(std::io::Error::other("connection reset")).is_transient());
        assert!(!StorageError::NotFound.is_transient());
        assert!(!StorageError::InsecureTransport("http://x".to_owned()).is_transient());
        assert!(!StorageError::BodyTooLarge(1).is_transient());
    }

    #[tokio::test]
    async fn put_read_stat_trash() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsBlobStore::new(dir.path()).await.expect("store");
        let (size, sha) = store
            .put(BucketTier::Hot, "2026/11/a.bin", b"hello")
            .await
            .expect("put");
        assert_eq!(size, 5);
        assert_eq!(
            sha,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(
            store
                .read_bytes(BucketTier::Hot, "2026/11/a.bin")
                .await
                .expect("read"),
            b"hello"
        );
        assert_eq!(
            store
                .stat(BucketTier::Hot, "2026/11/a.bin")
                .await
                .expect("stat"),
            (true, 5)
        );
        store
            .move_to_trash(BucketTier::Hot, "2026/11/a.bin", Some("2026-11-01"))
            .await
            .expect("trash");
        assert!(matches!(
            store.read_bytes(BucketTier::Hot, "2026/11/a.bin").await,
            Err(StorageError::NotFound)
        ));
        let purged = store
            .purge_trash_older_than("2026-11-02")
            .await
            .expect("purge");
        assert_eq!(purged, 1);
    }

    #[test]
    fn rejects_traversal() {
        assert!(sanitize_rel_path("../etc/passwd").is_err());
        assert!(sanitize_rel_path("a/../b").is_err());
        assert!(sanitize_rel_path("/a//b/").is_ok());
        assert!(sanitize_rel_path("a/\0b").is_err());
        assert!(sanitize_rel_path("").is_err());
        assert!(sanitize_rel_path(".").is_err());
        assert!(sanitize_rel_path("a/../../b").is_err());
    }

    #[tokio::test]
    async fn spooled_put_publishes_by_rename_and_rejects_a_bad_hash() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsBlobStore::new(dir.path()).await.expect("store");
        let spool = store.tmp_dir().join("upload-test.part");
        fs::create_dir_all(store.tmp_dir()).await.expect("tmp");
        fs::write(&spool, b"hello").await.expect("spool");
        let sha = hex::encode(Sha256::digest(b"hello"));
        let (size, got) = store
            .publish_spooled_file(BucketTier::Hot, "a/b.bin", &spool, &sha)
            .await
            .expect("publish");
        assert_eq!(size, 5);
        assert_eq!(got, sha);
        assert!(!spool.exists(), "the spool is moved into the vault");
        assert_eq!(
            store
                .read_bytes(BucketTier::Hot, "a/b.bin")
                .await
                .expect("read"),
            b"hello"
        );

        let bad = store.tmp_dir().join("upload-bad.part");
        fs::write(&bad, b"hello").await.expect("bad spool");
        assert!(matches!(
            store
                .put_spooled_file_with_sha256(BucketTier::Hot, "a/c.bin", &bad, &"0".repeat(64))
                .await,
            Err(StorageError::HashMismatch(_))
        ));
        assert!(!bad.exists(), "a rejected spool is removed");
    }

    #[tokio::test]
    async fn put_replaces_an_existing_blob_atomically() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = FsBlobStore::new(dir.path()).await.expect("store");
        store
            .put(BucketTier::Hot, "a/b.bin", b"one")
            .await
            .expect("first");
        store
            .put(BucketTier::Hot, "a/b.bin", b"two")
            .await
            .expect("second");
        assert_eq!(
            store
                .read_bytes(BucketTier::Hot, "a/b.bin")
                .await
                .expect("read"),
            b"two"
        );
        assert!(matches!(
            store.put(BucketTier::Hot, "../escape", b"x").await,
            Err(StorageError::UnsafePath(_))
        ));
        // The tmp directory never leaks a partial file after a successful write.
        let tmp_entries = std::fs::read_dir(dir.path().join("live").join("tmp"))
            .expect("tmp dir")
            .count();
        assert_eq!(tmp_entries, 0, "the temporary file was renamed away");
    }

    #[tokio::test]
    async fn plane_stores_are_physically_isolated_and_trash_purge_is_scoped() {
        use crate::plane::ExecutionPlane;

        let dir = tempfile::tempdir().expect("tempdir");
        let live = FsBlobStore::new_for_plane(dir.path(), ExecutionPlane::Live)
            .await
            .expect("live store");
        let sandbox = FsBlobStore::new_for_plane(dir.path(), ExecutionPlane::Sandbox)
            .await
            .expect("sandbox store");
        assert_eq!(live.plane(), ExecutionPlane::Live);
        assert_eq!(sandbox.plane(), ExecutionPlane::Sandbox);
        assert_eq!(live.root_dir(), dir.path().join("live"));
        assert_eq!(sandbox.root_dir(), dir.path().join("sandbox"));

        live.put(BucketTier::Hot, "shared/key.bin", b"live-bytes")
            .await
            .expect("live put");
        sandbox
            .put(BucketTier::Hot, "shared/key.bin", b"sandbox-bytes")
            .await
            .expect("sandbox put");
        assert_eq!(
            live.read_bytes(BucketTier::Hot, "shared/key.bin")
                .await
                .expect("live read"),
            b"live-bytes"
        );
        assert_eq!(
            sandbox
                .read_bytes(BucketTier::Hot, "shared/key.bin")
                .await
                .expect("sandbox read"),
            b"sandbox-bytes"
        );
        assert_eq!(
            live.list(BucketTier::Hot, "")
                .await
                .expect("live list")
                .len(),
            1
        );
        assert_eq!(
            sandbox
                .list(BucketTier::Hot, "")
                .await
                .expect("sandbox list")
                .len(),
            1
        );

        live.move_to_trash(BucketTier::Hot, "shared/key.bin", Some("2026-12-01"))
            .await
            .expect("live trash");
        sandbox
            .move_to_trash(BucketTier::Hot, "shared/key.bin", Some("2026-12-01"))
            .await
            .expect("sandbox trash");
        // Purging the LIVE trash never deletes the SANDBOX trash folder.
        assert_eq!(
            live.purge_trash_older_than("2026-12-02")
                .await
                .expect("live purge"),
            1
        );
        assert!(
            dir.path().join("sandbox/.trash/2026-12-01").exists(),
            "sandbox trash must remain after the LIVE purge"
        );
        assert_eq!(
            sandbox
                .purge_trash_older_than("2026-12-02")
                .await
                .expect("sandbox purge"),
            1
        );
    }
}
