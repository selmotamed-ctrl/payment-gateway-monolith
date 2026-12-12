//! Receives WAL files (from `archive_command` over mTLS or the spool sweeper) and stores each one
//! compressed + encrypted. Port of `deploy/backup-daemon/src/walArchive.ts`.
//!
//! The write is idempotent: the same bytes uploaded again are acknowledged, different bytes for an
//! existing name are refused (409) so a segment in the archive can never be silently replaced.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::fs;

use crate::artifacts::ArtifactRepository;
use crate::crypto::{open_to_buffer, seal_file, SealOptions};
use crate::util::{sha256_file, temp_sibling};
use crate::wal_names::{is_archivable_wal_file, is_wal_segment_name, WalTarget};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalIngestError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl WalIngestError {
    #[must_use]
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_owned(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for WalIngestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for WalIngestError {}

#[must_use]
pub fn wal_key(target: WalTarget, file: &str) -> String {
    format!("wal/{}/{file}.zst.enc", target.as_str())
}

fn seal_id(file: &str) -> String {
    format!("wal/{file}")
}

fn seal_target(target: WalTarget) -> String {
    format!("wal:{}", target.as_str())
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WalTrackerState {
    pub last_archived_wal: String,
    pub last_archived_at: Option<String>,
    pub received: u64,
    pub duplicates: u64,
    pub conflicts: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestResult {
    pub status: String,
    pub key: String,
    pub bytes: u64,
}

/// Verified `(key -> plaintext sha)` pairs. `archive_command` retries the same segment after a
/// restart or a transient error; remembering the verified hash for a few minutes avoids
/// downloading and decrypting the stored artifact again on every retry. Bounded and TTL'd so a
/// reused key after retention can never be mistaken for the old artifact.
const DUP_CACHE_CAPACITY: usize = 4_096;
const DUP_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(300);

/// Bounded, TTL'd `key -> verified plaintext sha` cache (P2).
pub struct DuplicateHashCache {
    entries: Vec<(String, String, tokio::time::Instant)>,
    capacity: usize,
    ttl: std::time::Duration,
}

impl DuplicateHashCache {
    #[must_use]
    pub fn new(capacity: usize, ttl: std::time::Duration) -> Self {
        Self {
            entries: Vec::new(),
            capacity,
            ttl,
        }
    }

    pub fn get(&mut self, key: &str) -> Option<String> {
        let now = tokio::time::Instant::now();
        self.entries
            .retain(|(_, _, stored)| now.duration_since(*stored) < self.ttl);
        let position = self
            .entries
            .iter()
            .position(|(cached, _, _)| cached == key)?;
        let (_, sha, _) = self.entries.remove(position);
        self.entries.push((key.to_owned(), sha.clone(), now));
        Some(sha)
    }

    pub fn remember(&mut self, key: &str, sha: &str) {
        let now = tokio::time::Instant::now();
        self.entries.retain(|(cached, _, _)| cached != key);
        self.entries.push((key.to_owned(), sha.to_owned(), now));
        if self.entries.len() > self.capacity {
            let overflow = self.entries.len() - self.capacity;
            self.entries.drain(0..overflow);
        }
    }

    pub fn forget(&mut self, key: &str) {
        self.entries.retain(|(cached, _, _)| cached != key);
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for DuplicateHashCache {
    fn default() -> Self {
        Self::new(DUP_CACHE_CAPACITY, DUP_CACHE_TTL)
    }
}

pub struct WalArchive {
    repository: Arc<ArtifactRepository>,
    master: Vec<u8>,
    staging_dir: PathBuf,
    max_bytes: u64,
    clock: Box<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    tracker: Mutex<WalTrackerState>,
    in_flight: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    duplicate_hashes: Mutex<DuplicateHashCache>,
    pub mirror: Arc<WalMirror>,
}

impl WalArchive {
    #[must_use]
    pub fn new(
        repository: Arc<ArtifactRepository>,
        master: Vec<u8>,
        staging_dir: PathBuf,
        max_bytes: u64,
        clock: Box<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    ) -> Self {
        let mirror = Arc::new(WalMirror::new(Arc::clone(&repository), staging_dir.clone()));
        Self {
            repository,
            master,
            staging_dir,
            max_bytes,
            clock,
            tracker: Mutex::new(WalTrackerState::default()),
            in_flight: Mutex::new(HashMap::new()),
            duplicate_hashes: Mutex::new(DuplicateHashCache::default()),
            mirror,
        }
    }

    pub fn state(&self) -> WalTrackerState {
        self.tracker
            .lock()
            .map(|tracker| tracker.clone())
            .unwrap_or_default()
    }

    fn primary_ids(&self) -> Vec<String> {
        self.repository
            .stores()
            .first()
            .map(|store| vec![store.id().to_owned()])
            .unwrap_or_default()
    }

    pub fn validate(target: &str, file: &str) -> Result<WalTarget, WalIngestError> {
        let target = WalTarget::parse(target).ok_or_else(|| {
            WalIngestError::new(
                400,
                "invalid_wal_target",
                "target must be postgres_core or audit_db",
            )
        })?;
        if !is_archivable_wal_file(file) {
            return Err(WalIngestError::new(
                400,
                "invalid_wal_file",
                "not a WAL segment, timeline history or backup label file name",
            ));
        }
        Ok(target)
    }

    /// Streams a request body into a staging file (size capped), then stores it.
    pub async fn ingest_stream(
        &self,
        target: &str,
        file: &str,
        body: &[u8],
        declared_length: Option<u64>,
    ) -> Result<IngestResult, WalIngestError> {
        let wal_target = Self::validate(target, file)?;
        if let Some(declared) = declared_length {
            if declared > self.max_bytes {
                return Err(WalIngestError::new(
                    413,
                    "payload_too_large",
                    format!("WAL file exceeds {} bytes", self.max_bytes),
                ));
            }
        }
        if body.len() as u64 > self.max_bytes {
            return Err(WalIngestError::new(
                413,
                "payload_too_large",
                format!("WAL file exceeds {} bytes", self.max_bytes),
            ));
        }
        if body.is_empty() {
            return Err(WalIngestError::new(
                400,
                "empty_wal_file",
                "empty WAL upload",
            ));
        }
        if let Some(declared) = declared_length {
            if declared != body.len() as u64 {
                return Err(WalIngestError::new(
                    400,
                    "truncated_upload",
                    "uploaded size does not match Content-Length",
                ));
            }
        }
        let staging = self.staging_dir.join("wal-in");
        fs::create_dir_all(&staging)
            .await
            .map_err(|error| WalIngestError::new(500, "internal_error", error.to_string()))?;
        let incoming = staging.join(format!(
            "{}-{}-{}-{file}",
            std::process::id(),
            (self.clock)().timestamp_millis(),
            uuid::Uuid::new_v4()
        ));
        fs::write(&incoming, body)
            .await
            .map_err(|error| WalIngestError::new(500, "internal_error", error.to_string()))?;
        let result = self.ingest_file(wal_target, file, &incoming).await;
        let _ = fs::remove_file(&incoming).await;
        result
    }

    /// Stores a WAL file that is already on disk (also used by the spool sweeper).
    pub async fn ingest_file(
        &self,
        target: WalTarget,
        file: &str,
        path: &std::path::Path,
    ) -> Result<IngestResult, WalIngestError> {
        let key = wal_key(target, file);
        let gate = {
            let mut in_flight = self.in_flight.lock().map_err(|_| {
                WalIngestError::new(500, "internal_error", "WAL ingest lock poisoned")
            })?;
            Arc::clone(
                in_flight
                    .entry(key.clone())
                    .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
            )
        };
        let guard = gate.lock().await;
        let result = self.do_ingest(target, file, path, &key).await;
        drop(guard);
        // Bound the in-flight map: remove the entry when no other upload shares this key.
        if std::sync::Arc::strong_count(&gate) <= 2 {
            if let Ok(mut in_flight) = self.in_flight.lock() {
                in_flight.remove(&key);
            }
        }
        result
    }

    async fn do_ingest(
        &self,
        target: WalTarget,
        file: &str,
        path: &std::path::Path,
        key: &str,
    ) -> Result<IngestResult, WalIngestError> {
        let internal = |error: String| WalIngestError::new(500, "internal_error", error);
        let plain_sha = sha256_file(path)
            .await
            .map_err(|error| internal(error.to_string()))?;
        let size = fs::metadata(path)
            .await
            .map_err(|error| internal(error.to_string()))?
            .len();
        let existing = match self.cached_plaintext_sha(key) {
            // A cache hit only saves the download: it must still be backed by a stored artifact,
            // otherwise retention (or an operator delete) would be acked as a duplicate.
            Some(cached) if self.primary_artifact_exists(key).await => Some(cached),
            _ => self.existing_plaintext_sha(target, file, key).await?,
        };
        if let Some(existing) = existing {
            if existing == plain_sha {
                self.remember_plaintext_sha(key, &plain_sha);
                if let Ok(mut tracker) = self.tracker.lock() {
                    tracker.duplicates += 1;
                }
                self.touch(file);
                return Ok(IngestResult {
                    status: "duplicate".to_owned(),
                    key: key.to_owned(),
                    bytes: size,
                });
            }
            if let Ok(mut tracker) = self.tracker.lock() {
                tracker.conflicts += 1;
            }
            tracing::error!(
                key,
                "WAL conflict: already archived with different content; refusing to overwrite"
            );
            // The stored artifact is authoritative; drop any stale cache entry.
            if let Ok(mut cache) = self.duplicate_hashes.lock() {
                cache.forget(key);
            }
            return Err(WalIngestError::new(
                409,
                "wal_conflict",
                format!("{file} already archived with different content"),
            ));
        }
        let mut options = SealOptions::new(&self.master, &seal_target(target), &seal_id(file));
        // WAL segments are 16 MiB; level 3 + one zstd worker keeps the co-located CPU burst small
        // and the restore stream identical (Campaign v2 R7).
        options.level = 3;
        options.threads = "-T1";
        let sealed = self.temp_seal_path(file);
        seal_file(path, &sealed, &options)
            .await
            .map_err(|error| internal(error.to_string()))?;
        let outcome = self
            .repository
            .put_file(key, &sealed, Some(&self.primary_ids()))
            .await;
        let _ = fs::remove_file(&sealed).await;
        outcome.map_err(|error| {
            if let Ok(mut tracker) = self.tracker.lock() {
                tracker.last_error = Some(error.message.chars().take(300).collect());
            }
            internal(error.message)
        })?;
        self.remember_plaintext_sha(key, &plain_sha);
        if let Ok(mut tracker) = self.tracker.lock() {
            tracker.received += 1;
        }
        self.touch(file);
        self.mirror.schedule(key);
        let mirror = Arc::clone(&self.mirror);
        tokio::spawn(async move {
            let _ = mirror.drain_once().await;
        });
        Ok(IngestResult {
            status: "stored".to_owned(),
            key: key.to_owned(),
            bytes: size,
        })
    }

    fn temp_seal_path(&self, file: &str) -> PathBuf {
        temp_sibling(
            &self
                .staging_dir
                .join("wal-in")
                .join(format!("{file}.zst.enc")),
        )
    }

    fn touch(&self, file: &str) {
        if let Ok(mut tracker) = self.tracker.lock() {
            if is_wal_segment_name(file) && file > tracker.last_archived_wal.as_str() {
                tracker.last_archived_wal = file.to_owned();
            }
            tracker.last_archived_at =
                Some((self.clock)().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            tracker.last_error = None;
        }
    }

    /// SHA-256 of the stored plaintext, or None when the file has not been archived yet.
    fn cached_plaintext_sha(&self, key: &str) -> Option<String> {
        self.duplicate_hashes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(key)
    }

    fn remember_plaintext_sha(&self, key: &str, sha: &str) {
        self.duplicate_hashes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remember(key, sha);
    }

    async fn primary_artifact_exists(&self, key: &str) -> bool {
        match self.repository.stores().first() {
            Some(primary) => matches!(primary.exists(key).await, Ok(true)),
            None => false,
        }
    }

    async fn existing_plaintext_sha(
        &self,
        target: WalTarget,
        file: &str,
        key: &str,
    ) -> Result<Option<String>, WalIngestError> {
        let Some(primary) = self.repository.stores().first() else {
            return Ok(None);
        };
        if !matches!(primary.exists(key).await, Ok(true)) {
            return Ok(None);
        }
        let staging = self.staging_dir.join("wal-in");
        fs::create_dir_all(&staging)
            .await
            .map_err(|error| WalIngestError::new(500, "internal_error", error.to_string()))?;
        let tmp = staging.join(format!(
            "existing-{}-{}-{file}",
            std::process::id(),
            (self.clock)().timestamp_millis()
        ));
        let outcome = async {
            primary
                .get_file(key, &tmp)
                .await
                .map_err(|error| WalIngestError::new(500, "internal_error", error.to_string()))?;
            let plain = open_to_buffer(
                &tmp,
                &self.master,
                &seal_target(target),
                &seal_id(file),
                true,
            )
            .await
            .map_err(|error| WalIngestError::new(500, "internal_error", error.to_string()))?;
            Ok::<String, WalIngestError>(hex::encode(Sha256::digest(&plain)))
        }
        .await;
        let _ = fs::remove_file(&tmp).await;
        outcome.map(Some)
    }
}

// ---------------------------------------------------------------------------
// Asynchronous mirroring of WAL to the non-primary tiers
// ---------------------------------------------------------------------------

pub struct WalMirror {
    repository: Arc<ArtifactRepository>,
    staging_dir: PathBuf,
    pending: Mutex<BTreeSet<String>>,
    last_error: Mutex<Option<String>>,
    mirrored: AtomicU64,
    running: AtomicBool,
}

impl WalMirror {
    #[must_use]
    pub fn new(repository: Arc<ArtifactRepository>, staging_dir: PathBuf) -> Self {
        Self {
            repository,
            staging_dir,
            pending: Mutex::new(BTreeSet::new()),
            last_error: Mutex::new(None),
            mirrored: AtomicU64::new(0),
            running: AtomicBool::new(false),
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending
            .lock()
            .map(|pending| pending.len())
            .unwrap_or(0)
    }

    pub fn mirrored(&self) -> u64 {
        self.mirrored.load(Ordering::Relaxed)
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|value| value.clone())
    }

    pub fn schedule(&self, key: &str) {
        if self.repository.stores().len() < 2 {
            return;
        }
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(key.to_owned());
        }
    }

    /// Queues every WAL object that exists on the primary tier but not on a mirror tier.
    pub async fn reconcile(&self) -> usize {
        let listings = self.repository.list_by_store("wal").await;
        let Some(primary) = self.repository.stores().first() else {
            return 0;
        };
        let Some(source) = listings.get(primary.id()) else {
            return 0;
        };
        let mut queued = 0;
        for store in self.repository.stores().iter().skip(1) {
            let Some(have) = listings.get(store.id()) else {
                continue;
            };
            for key in source {
                if have.contains(key) {
                    continue;
                }
                if let Ok(mut pending) = self.pending.lock() {
                    if pending.insert(key.clone()) {
                        queued += 1;
                    }
                }
            }
        }
        queued
    }

    pub async fn drain_once(&self) -> (u64, u64) {
        if self.running.swap(true, Ordering::AcqRel) {
            return (0, 0);
        }
        let mut mirrored = 0;
        let mut failed = 0;
        let result: Result<(), String> = async {
            let Some(primary) = self.repository.stores().first().cloned() else {
                return Ok(());
            };
            let pending: Vec<String> = self
                .pending
                .lock()
                .map(|pending| pending.iter().cloned().collect())
                .unwrap_or_default();
            for key in pending {
                let mut temporary = false;
                let source = if let Some(path) = primary.local_path(&key) {
                    path
                } else {
                    let staging = self.staging_dir.join(format!(
                        "mirror-{}-{}.tmp",
                        std::process::id(),
                        chrono::Utc::now().timestamp_millis()
                    ));
                    if let Err(error) = primary.get_file(&key, &staging).await {
                        let _ = fs::remove_file(&staging).await;
                        return Err(error.to_string());
                    }
                    temporary = true;
                    staging
                };
                let mut all_mirrored = true;
                for store in self.repository.stores().iter().skip(1) {
                    if matches!(store.exists(&key).await, Ok(true)) {
                        continue;
                    }
                    if let Err(error) = store.put_file(&key, &source).await {
                        all_mirrored = false;
                        failed += 1;
                        if let Ok(mut slot) = self.last_error.lock() {
                            *slot = Some(format!("{}: {}", store.id(), error));
                        }
                        tracing::warn!(store = store.id(), key = key.as_str(), "WAL mirror failed");
                    }
                }
                if temporary {
                    let _ = fs::remove_file(&source).await;
                }
                if all_mirrored {
                    if let Ok(mut pending) = self.pending.lock() {
                        pending.remove(&key);
                    }
                    mirrored += 1;
                    self.mirrored.fetch_add(1, Ordering::Relaxed);
                }
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            if let Ok(mut slot) = self.last_error.lock() {
                *slot = Some(error.chars().take(200).collect());
            }
        }
        self.running.store(false, Ordering::Release);
        (mirrored, failed)
    }

    /// Periodic reconcile + drain. Every WAL object missing from a mirror tier is re-queued, so a
    /// daemon restart repairs the gap.
    pub fn start(self: &Arc<Self>, interval_ms: u64) {
        if self.repository.stores().len() < 2 {
            return;
        }
        let mirror = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_millis(interval_ms));
            loop {
                ticker.tick().await;
                let _ = mirror.reconcile().await;
                let _ = mirror.drain_once().await;
            }
        });
    }
}

#[cfg(test)]
mod cache_tests {
    use super::DuplicateHashCache;
    use std::time::Duration;

    #[test]
    fn the_duplicate_cache_is_bounded_and_forgets_on_demand() {
        let mut cache = DuplicateHashCache::new(2, Duration::from_secs(60));
        cache.remember("a", "1");
        cache.remember("b", "2");
        assert_eq!(cache.get("a").as_deref(), Some("1"));
        cache.remember("c", "3");
        assert_eq!(cache.len(), 2);
        // "b" was least recently used and was evicted by the bound.
        assert_eq!(cache.get("b"), None);
        assert_eq!(cache.get("a").as_deref(), Some("1"));
        assert_eq!(cache.get("c").as_deref(), Some("3"));
        cache.forget("a");
        assert_eq!(cache.get("a"), None);
    }

    #[test]
    fn an_expired_entry_is_never_returned() {
        let mut cache = DuplicateHashCache::new(8, Duration::ZERO);
        cache.remember("a", "1");
        assert_eq!(cache.get("a"), None);
        assert_eq!(cache.len(), 0);
    }
}
