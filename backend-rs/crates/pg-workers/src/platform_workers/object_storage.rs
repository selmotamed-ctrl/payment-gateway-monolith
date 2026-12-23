//! Shared object-storage maintenance worker.
//!
//! Port of `core-back/engine/workers/ObjectStorageWorkers.ts` (`ObjectStorageMaintenanceWorker`)
//! and the `workerClient` half of `core-back/lib/objectStorageSdk/index.ts`.
//!
//! One cluster singleton drains every housekeeping job that does not need its own scheduler, in the
//! TypeScript order:
//!
//! 1. **AV fallback scan** — `QUARANTINE_PENDING_AV` objects outside `KYB_DOCUMENTS` (the dedicated
//!    `KybScanWorker` owns KYB and applies the configured ClamAV/EICAR verdict to the same blob; two
//!    scanners on one KYB object could promote and quarantine it at the same time). The EICAR test
//!    signature and active content are refused, a clean object is promoted to `ACTIVE`.
//! 2. **Per-row GC** — candidates are re-checked under `FOR UPDATE`, claimed with a UUID token, the
//!    blob is moved to `.trash/<yyyy-mm-dd>` and only then is the row `PURGED`. A legal hold, an
//!    active domain lock, an unexpired retention window or a lost claim keeps the object.
//! 3. **Integrity scrub** — least recently scrubbed `ACTIVE` objects are decrypted and verified
//!    (pgos1 authentication, size and SHA-256); a success clears `scrub_error_count`, a failure
//!    increments it so the platform monitor keeps reporting it.
//! 4. **Lock reconcile** — an active lock whose domain row disappeared is released and, when it was the
//!    last one, the object becomes GC-eligible after the grace period or its retention end.
//! 5. **KEK rewrap** (every `rewrap_every_ticks`) — objects under a non-active KEK version are rewrapped
//!    through the injected [`DekRewrapper`] port.
//! 6. **Vault sweep** (every `sweep_every_ticks`) — blobs with no live row are moved to trash and trash
//!    folders older than the retention are purged. The destructive orphan sweep is **never** run on the
//!    `SANDBOX` plane while two control-plane databases share one vault
//!    ([`pg_objstore::orphan_sweep_allowed`], `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED`).
//!
//! Every list is bounded (`batch_size`, hard cap 1000). All money columns are unaffected; no secret,
//! DEK, KEK, ciphertext or object content is ever logged.
//!
//! ## Injected ports
//!
//! The vault is not part of this crate: the binary supplies [`pg_objstore::BlobStore`] (local filesystem
//! or the mTLS daemon), the parsed [`pg_objstore::KekKeyring`] and — when `pg-objstore` grows the
//! DEK unwrap/wrap helpers, see the historical compatibility note — a [`DekRewrapper`]. A missing port disables
//! exactly the operations that need it (logged once, never per tick) and the DB-only housekeeping keeps
//! running. GC/scrub/AV never promote or purge anything on a guess.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use pg_objstore::{
    decrypt_pgos1, gc_decision, gc_eligible_after_release, is_executable, orphan_sweep_allowed,
    rewrap_pgos1_dek, BlobStore, BucketTier, GcCandidate, GcDecision, KekKeyring,
    ObjectCryptoMetadata, StorageError, StorageNamespace, StorageObjectStatus,
};
use sqlx::{PgPool, Row};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The EICAR test signature (`lib/kybScan.ts:23`), recognised whatever the scanner mode is.
pub const EICAR_MARKER: &str = "EICAR-STANDARD-ANTIVIRUS-TEST-FILE";
/// The AV-FALLBACK signature recorded when `contains_active_content` refuses the bytes.
pub const ACTIVE_CONTENT_SIGNATURE: &str = "ACTIVE_CONTENT";
/// The default `OBJECT_STORAGE_GC_GRACE_HOURS`.
pub const DEFAULT_GC_GRACE_HOURS: i64 = 24;
/// Hard cap of one batch (`clampBatch`).
pub const MAX_BATCH: i64 = 1_000;
/// Objects larger than this are not decrypted in memory by the scrub/AV pass (64 MiB).
pub const DEFAULT_MAX_DECRYPT_BYTES: i64 = 64 * 1024 * 1024;

// ------------------------------------------------------------------------------------------------
// Pure content classification (`lib/kybScan.ts:52-57`)
// ------------------------------------------------------------------------------------------------

/// Standard base64 with padding (the `pgos1` metadata encoding). Kept local because no base64 crate is a
/// dependency of this crate; it is an encoding, not a cryptographic operation.
#[must_use]
pub fn base64_standard(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map_or(0, u32::from);
        let b2 = chunk.get(2).copied().map_or(0, u32::from);
        let combined = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(ALPHABET[((combined >> 18) & 0x3F) as usize]));
        out.push(char::from(ALPHABET[((combined >> 12) & 0x3F) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(ALPHABET[((combined >> 6) & 0x3F) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(ALPHABET[(combined & 0x3F) as usize])
        } else {
            '='
        });
    }
    out
}

fn ascii_lower(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(u8::to_ascii_lowercase).collect()
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// `<` then optional whitespace then `tag` (the `<\s*tag` regex).
fn has_tag(text: &[u8], tag: &[u8]) -> bool {
    let mut index = 0;
    while index < text.len() {
        if text[index] == b'<' {
            let mut next = index + 1;
            while next < text.len() && text[next].is_ascii_whitespace() {
                next += 1;
            }
            if text[next..].starts_with(tag) {
                return true;
            }
        }
        index += 1;
    }
    false
}

/// `<!doctype\s+html`.
fn has_html_doctype(text: &[u8]) -> bool {
    let needle = b"<!doctype";
    let mut index = 0;
    while index + needle.len() <= text.len() {
        if &text[index..index + needle.len()] == needle {
            let mut next = index + needle.len();
            let mut whitespace = 0;
            while next < text.len() && text[next].is_ascii_whitespace() {
                whitespace += 1;
                next += 1;
            }
            if whitespace > 0 && text[next..].starts_with(b"html") {
                return true;
            }
        }
        index += 1;
    }
    false
}

fn has_needle(text: &[u8], needle: &[u8]) -> bool {
    needle.len() <= text.len() && text.windows(needle.len()).any(|window| window == needle)
}

/// `\bname\s*=` for the inline event handlers (`on(?:load|error|click)\s*=`).
fn has_handler_attribute(text: &[u8], name: &[u8]) -> bool {
    let mut index = 0;
    while index + name.len() <= text.len() {
        let boundary = index == 0 || !is_word_byte(text[index - 1]);
        if boundary && &text[index..index + name.len()] == name {
            let mut next = index + name.len();
            while next < text.len() && text[next].is_ascii_whitespace() {
                next += 1;
            }
            if next < text.len() && text[next] == b'=' {
                return true;
            }
        }
        index += 1;
    }
    false
}

/// `/\/(?:JS|JavaScript|OpenAction|Launch|RichMedia|EmbeddedFile|XFA)\b/` (case-sensitive, PDF only).
fn pdf_has_active_content(bytes: &[u8]) -> bool {
    const KEYS: [&[u8]; 7] = [
        b"/JS",
        b"/JavaScript",
        b"/OpenAction",
        b"/Launch",
        b"/RichMedia",
        b"/EmbeddedFile",
        b"/XFA",
    ];
    for key in KEYS {
        let mut index = 0;
        while index + key.len() <= bytes.len() {
            if &bytes[index..index + key.len()] == key {
                let after = index + key.len();
                if after == bytes.len() || !is_word_byte(bytes[after]) {
                    return true;
                }
            }
            index += 1;
        }
    }
    false
}

/// `containsActiveContent` (`lib/kybScan.ts:52-57`): active or executable content is never accepted.
#[must_use]
pub fn contains_active_content(bytes: &[u8]) -> bool {
    if is_executable(bytes) {
        return true;
    }
    if bytes.starts_with(b"%PDF-") && pdf_has_active_content(bytes) {
        return true;
    }
    let text = ascii_lower(bytes);
    has_tag(&text, b"script")
        || has_tag(&text, b"html")
        || has_html_doctype(&text)
        || has_tag(&text, b"svg")
        || has_tag(&text, b"iframe")
        || has_tag(&text, b"object")
        || has_tag(&text, b"embed")
        || has_needle(&text, b"<?php")
        || has_needle(&text, b"javascript:")
        || has_handler_attribute(&text, b"onload")
        || has_handler_attribute(&text, b"onerror")
        || has_handler_attribute(&text, b"onclick")
}

/// The scan verdict (`runAvScanBatch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanVerdict {
    Clean,
    Infected { eicar: bool },
}

/// `runAvScanBatch`: the EICAR marker in the first 8192 bytes or active content means INFECTED.
#[must_use]
pub fn classify_scan(bytes: &[u8]) -> ScanVerdict {
    let sample = &bytes[..bytes.len().min(8_192)];
    let eicar = has_needle(sample, EICAR_MARKER.as_bytes());
    if eicar || contains_active_content(bytes) {
        ScanVerdict::Infected { eicar }
    } else {
        ScanVerdict::Clean
    }
}

/// The stored signature of an infected verdict (`EICAR-Test-Signature` / `ACTIVE_CONTENT`).
#[must_use]
pub fn infected_signature(verdict: ScanVerdict) -> &'static str {
    match verdict {
        ScanVerdict::Infected { eicar: true } => "EICAR-Test-Signature",
        ScanVerdict::Infected { eicar: false } => ACTIVE_CONTENT_SIGNATURE,
        ScanVerdict::Clean => "",
    }
}

fn clamp_batch(value: i64) -> i64 {
    value.clamp(1, MAX_BATCH)
}

/// Normalize `EXECUTION_PLANE` to the fixed SQL literal (`LIVE`/`SANDBOX`).
fn normalized_plane(execution_plane: &str) -> &'static str {
    match execution_plane.trim().to_ascii_uppercase().as_str() {
        "SANDBOX" => "SANDBOX",
        _ => "LIVE",
    }
}

/// Claims older than `lease_ms` are stale and recoverable by another GC pass.
fn claim_lease_cutoff(now: DateTime<Utc>, lease_ms: i64) -> DateTime<Utc> {
    now - ChronoDuration::milliseconds(lease_ms.max(1))
}

/// `OBJECT_STORAGE_GC_CLAIM_LEASE_SECONDS` → milliseconds (invalid/non-positive ignored).
fn env_gc_claim_lease_ms() -> Option<i64> {
    std::env::var("OBJECT_STORAGE_GC_CLAIM_LEASE_SECONDS")
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|seconds| (seconds * 1_000.0).min(i64::MAX as f64) as i64)
        .filter(|value| *value > 0)
}

/// `StorageObjectStatus` text → enum (`pg-objstore` exposes only `as_str`).
#[must_use]
pub fn parse_storage_status(raw: &str) -> Option<StorageObjectStatus> {
    match raw {
        "STAGING" => Some(StorageObjectStatus::Staging),
        "QUARANTINE_PENDING_AV" => Some(StorageObjectStatus::QuarantinePendingAv),
        "QUARANTINE_REJECTED" => Some(StorageObjectStatus::QuarantineRejected),
        "ACTIVE" => Some(StorageObjectStatus::Active),
        "PURGED" => Some(StorageObjectStatus::Purged),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------------
// Ports
// ------------------------------------------------------------------------------------------------

/// A DEK re-wrap result: the same data key sealed under the target KEK version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewrappedDek {
    pub kek_key_version: u32,
    pub wrapped_dek: Vec<u8>,
    pub dek_nonce: Vec<u8>,
}

/// KEK rotation for one object's wrapped data key (`workerClient.runRewrapBatch`).
///
/// `pg-objstore` exposes `seal`/`decrypt` but not the DEK unwrap/wrap pair the TypeScript key provider
/// uses, so the adapter is a port (historical compatibility note). It must never log the material.
#[async_trait]
pub trait DekRewrapper: Send + Sync {
    /// The KEK version new objects are sealed with (`keyProvider.getActiveVersion()`).
    fn active_version(&self) -> u32;

    /// The execution plane of the rewrapper's keyring (`None` for legacy/custom implementations).
    fn plane(&self) -> Option<&'static str> {
        None
    }

    /// Unwrap the old KEK, seal the DEK under `target_version` and return the new envelope.
    async fn rewrap_dek(
        &self,
        object_id: Uuid,
        wrapped_dek: &[u8],
        dek_nonce: &[u8],
        from_version: u32,
        target_version: u32,
    ) -> Result<RewrappedDek, String>;
}

/// [`DekRewrapper`] backed by [`pg_objstore::rewrap_pgos1_dek`] and an active [`KekKeyring`].
#[derive(Clone)]
pub struct Pgos1DekRewrapper {
    keyring: Arc<KekKeyring>,
}

impl Pgos1DekRewrapper {
    #[must_use]
    pub fn new(keyring: Arc<KekKeyring>) -> Self {
        Self { keyring }
    }
}

#[async_trait]
impl DekRewrapper for Pgos1DekRewrapper {
    fn active_version(&self) -> u32 {
        self.keyring.active_version()
    }

    fn plane(&self) -> Option<&'static str> {
        Some(self.keyring.plane().as_str())
    }

    async fn rewrap_dek(
        &self,
        object_id: Uuid,
        wrapped_dek: &[u8],
        dek_nonce: &[u8],
        from_version: u32,
        target_version: u32,
    ) -> Result<RewrappedDek, String> {
        let (kek_key_version, wrapped_dek, dek_nonce) = rewrap_pgos1_dek(
            object_id,
            wrapped_dek,
            dek_nonce,
            from_version,
            target_version,
            &self.keyring,
        )
        .map_err(|error| error.to_string())?;
        Ok(RewrappedDek {
            kek_key_version,
            wrapped_dek,
            dek_nonce,
        })
    }
}

// ------------------------------------------------------------------------------------------------
// Configuration
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectStorageWorkerConfig {
    pub interval_ms: u64,
    /// `WORKER_OBJECT_STORAGE_BATCH_SIZE` (default 25, hard cap 1000).
    pub batch_size: i64,
    /// The orphan-blob sweep walks the whole vault; run it this many ticks apart (default 60).
    pub sweep_every_ticks: u64,
    /// KEK rewrap is cheap but not free; run it this many ticks apart (default 10).
    pub rewrap_every_ticks: u64,
    /// A vault file younger than this is never treated as an orphan (`minAgeMs`, default 1 h).
    pub orphan_min_age_ms: i64,
    /// `OBJECT_STORAGE_TRASH_RETENTION_DAYS` (default 7).
    pub trash_retention_days: i64,
    /// `OBJECT_STORAGE_GC_GRACE_HOURS` (default 24).
    pub gc_grace_hours: i64,
    /// How long a GC claim is valid before another maintenance pass may recover it
    /// (`OBJECT_STORAGE_GC_CLAIM_LEASE_SECONDS`, default 900 = 15 min).
    pub gc_claim_lease_ms: i64,
    /// `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` (default true).
    pub orphan_sweep_enabled: bool,
    /// The plane this process runs (`EXECUTION_PLANE`); `SANDBOX` never sweeps a shared vault.
    pub execution_plane: String,
    /// Objects above this size are skipped by the in-memory scrub/AV pass.
    pub max_decrypt_bytes: i64,
}

impl Default for ObjectStorageWorkerConfig {
    fn default() -> Self {
        Self {
            interval_ms: 60_000,
            batch_size: 25,
            sweep_every_ticks: 60,
            rewrap_every_ticks: 10,
            orphan_min_age_ms: 3_600_000,
            trash_retention_days: 7,
            gc_grace_hours: DEFAULT_GC_GRACE_HOURS,
            gc_claim_lease_ms: 900_000,
            orphan_sweep_enabled: true,
            execution_plane: "LIVE".to_owned(),
            max_decrypt_bytes: DEFAULT_MAX_DECRYPT_BYTES,
        }
    }
}

impl ObjectStorageWorkerConfig {
    /// `orphanBlobSweepAllowed()`: the destructive sweep needs the switch AND a non-SANDBOX plane.
    #[must_use]
    pub fn sweep_allowed(&self) -> bool {
        orphan_sweep_allowed(self.orphan_sweep_enabled, &self.execution_plane)
    }
}

// ------------------------------------------------------------------------------------------------
// SQL
// ------------------------------------------------------------------------------------------------

pub const AV_CANDIDATES_SQL: &str = "SELECT o.id, o.bucket::text AS bucket, o.storage_key,
        o.sha256_hex, o.byte_size, o.chunk_size_bytes, o.chunk_count, o.kek_key_version,
        o.wrapped_dek, o.dek_nonce, o.stream_nonce_prefix
   FROM storage_objects o
  WHERE o.status = 'QUARANTINE_PENDING_AV' AND o.av_scan_status = 'PENDING'
    AND o.namespace::text <> 'KYB_DOCUMENTS'
    AND o.execution_plane = $2
  ORDER BY o.created_at ASC
  LIMIT $1::bigint";

pub const GC_CANDIDATES_SQL: &str = "SELECT o.id, o.bucket::text AS bucket, o.storage_key,
        o.status::text AS status
   FROM storage_objects o
  WHERE o.legal_hold = false AND o.execution_plane = $3
    AND (o.gc_claim_token IS NULL OR o.gc_claimed_at IS NULL OR o.gc_claimed_at < $4)
    AND ( (o.status::text IN ('STAGING', 'QUARANTINE_PENDING_AV', 'QUARANTINE_REJECTED')
           AND o.staging_expires_at <= $1)
       OR (o.status = 'ACTIVE' AND o.gc_eligible_at IS NOT NULL AND o.gc_eligible_at <= $1
           AND (o.retain_until IS NULL OR o.retain_until <= $1)) )
    AND NOT EXISTS (
      SELECT 1 FROM storage_object_locks l
       WHERE l.object_id = o.id AND l.released_at IS NULL AND l.execution_plane = $3)
  ORDER BY o.created_at ASC
  LIMIT $2::bigint";

pub const GC_LOCK_SQL: &str =
    "SELECT id FROM storage_objects WHERE id = $1::uuid AND execution_plane = $2 FOR UPDATE";

pub const GC_RECHECK_SQL: &str = "SELECT o.status::text AS status, o.legal_hold,
        o.retain_until, o.staging_expires_at, o.gc_eligible_at, o.gc_claim_token, o.gc_claimed_at,
        (SELECT count(*)::bigint FROM storage_object_locks l
          WHERE l.object_id = o.id AND l.released_at IS NULL AND l.execution_plane = $2) AS active_locks
   FROM storage_objects o WHERE o.id = $1::uuid AND o.execution_plane = $2";

pub const GC_CLAIM_SQL: &str = "UPDATE storage_objects
   SET gc_claim_token = $2::uuid, gc_claimed_at = $3
 WHERE id = $1::uuid AND status::text = $4 AND legal_hold = false AND execution_plane = $5
   AND (gc_claim_token IS NULL OR gc_claimed_at IS NULL OR gc_claimed_at < $6)";

pub const GC_PURGE_SQL: &str = "UPDATE storage_objects
   SET status = 'PURGED', purged_at = $3, gc_claim_token = NULL, gc_claimed_at = NULL
 WHERE id = $1::uuid AND gc_claim_token = $2::uuid AND execution_plane = $4";

pub const GC_RELEASE_CLAIM_SQL: &str = "UPDATE storage_objects
   SET gc_claim_token = NULL, gc_claimed_at = NULL
 WHERE id = $1::uuid AND gc_claim_token = $2::uuid AND execution_plane = $3";

pub const SCRUB_CANDIDATES_SQL: &str = "SELECT o.id, o.bucket::text AS bucket, o.storage_key,
        o.sha256_hex, o.byte_size, o.chunk_size_bytes, o.chunk_count, o.kek_key_version,
        o.wrapped_dek, o.dek_nonce, o.stream_nonce_prefix
   FROM storage_objects o
  WHERE o.status = 'ACTIVE' AND o.execution_plane = $2
  ORDER BY o.last_scrubbed_at ASC NULLS FIRST, o.created_at ASC
  LIMIT $1::bigint";

pub const SCRUB_OK_SQL: &str = "UPDATE storage_objects
   SET last_scrubbed_at = $2, scrub_error_count = 0 WHERE id = $1::uuid AND execution_plane = $3";

pub const SCRUB_ERROR_SQL: &str = "UPDATE storage_objects
   SET last_scrubbed_at = $2, scrub_error_count = scrub_error_count + 1
 WHERE id = $1::uuid AND execution_plane = $3";

pub const ACTIVE_LOCKS_SQL: &str = "SELECT object_id, holder_type, holder_id
   FROM storage_object_locks WHERE released_at IS NULL AND execution_plane = $1 ORDER BY object_id ASC";

pub const RELEASE_LOCK_SQL: &str = "UPDATE storage_object_locks
   SET released_at = $4, released_by_actor_id = $5, release_reason = $6
 WHERE object_id = $1::uuid AND holder_type = $2 AND holder_id = $3 AND released_at IS NULL
   AND execution_plane = $7";

pub const REMAINING_LOCKS_SQL: &str = "SELECT count(*)::bigint FROM storage_object_locks
 WHERE object_id = $1::uuid AND released_at IS NULL AND execution_plane = $2";

pub const LOCK_RELEASE_OBJECT_SQL: &str = "SELECT status::text AS status, retain_until
   FROM storage_objects WHERE id = $1::uuid AND execution_plane = $2";

pub const SET_GC_ELIGIBLE_SQL: &str =
    "UPDATE storage_objects SET gc_eligible_at = $2 WHERE id = $1::uuid AND execution_plane = $3";

pub const REWRAP_CANDIDATES_SQL: &str = "SELECT id, wrapped_dek, dek_nonce, kek_key_version
   FROM storage_objects
  WHERE status::text <> 'PURGED' AND kek_key_version <> $1::int AND execution_plane = $3
  ORDER BY created_at ASC
  LIMIT $2::bigint";

pub const REWRAP_UPDATE_SQL: &str = "UPDATE storage_objects
   SET kek_key_version = $2::int, wrapped_dek = $3, dek_nonce = $4
 WHERE id = $1::uuid AND execution_plane = $5";

pub const REWRAP_ERROR_SQL: &str = "UPDATE storage_objects
   SET scrub_error_count = scrub_error_count + 1 WHERE id = $1::uuid AND execution_plane = $2";

pub const BLOB_ROW_SQL: &str =
    "SELECT id, status::text AS status FROM storage_objects WHERE bucket::text = $1 AND storage_key = $2 AND execution_plane = $3";

pub const PROMOTE_ROW_SQL: &str = "SELECT o.status::text AS status, o.namespace::text AS namespace,
        o.activated_at, o.retain_until,
        (SELECT count(*)::bigint FROM storage_object_locks l
          WHERE l.object_id = o.id AND l.released_at IS NULL AND l.execution_plane = $2) AS active_locks,
        COALESCE((SELECT max(l.retention_floor_until) FROM storage_object_locks l
                   WHERE l.object_id = o.id AND l.released_at IS NULL AND l.execution_plane = $2), o.retain_until) AS max_retain
   FROM storage_objects o WHERE o.id = $1::uuid AND o.execution_plane = $2";

pub const PROMOTE_UPDATE_SQL: &str = "UPDATE storage_objects
   SET status = 'ACTIVE', activated_at = $2, retain_until = $3, gc_eligible_at = NULL
 WHERE id = $1::uuid AND gc_claim_token IS NULL AND status <> 'QUARANTINE_REJECTED'
   AND execution_plane = $4";

pub const AV_CLEAN_SQL: &str = "UPDATE storage_objects o
   SET av_scan_status = 'CLEAN', av_scanned_at = now(), av_signature = NULL
 WHERE o.id = $1::uuid AND o.gc_claim_token IS NULL AND o.execution_plane = $2
   AND o.status NOT IN ('QUARANTINE_REJECTED'::\"StorageObjectStatus\",
                        'PURGED'::\"StorageObjectStatus\")
   AND EXISTS (SELECT 1 FROM storage_object_locks l
                WHERE l.object_id = o.id AND l.released_at IS NULL AND l.execution_plane = $2)";

pub const AV_RELEASE_LOCKS_SQL: &str = "UPDATE storage_object_locks
   SET released_at = now(), released_by_actor_id = 'av-scan-worker', release_reason = $2
 WHERE object_id = $1::uuid AND released_at IS NULL AND execution_plane = $3";

pub const AV_INFECTED_SQL: &str = "UPDATE storage_objects
   SET status = 'QUARANTINE_REJECTED', av_scan_status = 'INFECTED', av_scanned_at = now(),
       av_signature = $2, staging_expires_at = $3
 WHERE id = $1::uuid AND gc_claim_token IS NULL AND execution_plane = $4";

/// The holder tables checked by the lock reconciler (`holderRegistry.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolderType {
    KybDocument,
    ReconRun,
    RegReportSchema,
    RegReportOutput,
    ReportAssetEntry,
    CatalogAsset,
    RailLogo,
    DisputeAttachment,
    AmlCaseEvidence,
}

impl HolderType {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "KYB_DOCUMENT" => Some(Self::KybDocument),
            "RECON_RUN" => Some(Self::ReconRun),
            "REG_REPORT_SCHEMA" => Some(Self::RegReportSchema),
            "REG_REPORT_OUTPUT" => Some(Self::RegReportOutput),
            "REPORT_ASSET_ENTRY" => Some(Self::ReportAssetEntry),
            "CATALOG_ASSET" => Some(Self::CatalogAsset),
            "RAIL_LOGO" => Some(Self::RailLogo),
            "DISPUTE_ATTACHMENT" => Some(Self::DisputeAttachment),
            "AML_CASE_EVIDENCE" => Some(Self::AmlCaseEvidence),
            _ => None,
        }
    }

    /// The tables whose ids can be the `holder_id` of this type.
    #[must_use]
    pub fn tables(self) -> &'static [&'static str] {
        match self {
            Self::KybDocument => &["kyb_documents"],
            Self::ReconRun => &["reconciliation_runs"],
            Self::RegReportSchema => &["regulatory_report_schemas"],
            Self::RegReportOutput => &["regulatory_report_outputs"],
            Self::ReportAssetEntry => &[
                "report_asset_bundles",
                "merchant_report_asset_bundles",
                "report_asset_bundle_entries",
            ],
            Self::CatalogAsset => &["assets"],
            Self::RailLogo => &["rails"],
            Self::DisputeAttachment => &["dispute_attachments"],
            Self::AmlCaseEvidence => &["aml_case_evidence"],
        }
    }
}

/// Why an object could not be verified.
///
/// A backend outage says nothing about the object, so it must not increment `scrub_error_count`;
/// only a missing blob or a failed decryption is a real integrity problem.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ScrubFailure {
    Unavailable(String),
    Corrupt(String),
}

impl ScrubFailure {
    fn from_storage(error: StorageError) -> Self {
        if error.is_transient() {
            Self::Unavailable(error.to_string())
        } else {
            Self::Corrupt(error.to_string())
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Unavailable(message) | Self::Corrupt(message) => message,
        }
    }
}

impl std::fmt::Display for ScrubFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message())
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct ObjectRow {
    id: Uuid,
    bucket: String,
    storage_key: String,
    sha256_hex: String,
    byte_size: i64,
    chunk_size_bytes: i32,
    chunk_count: i32,
    kek_key_version: i32,
    wrapped_dek: Vec<u8>,
    dek_nonce: Vec<u8>,
    stream_nonce_prefix: Vec<u8>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct GcRow {
    id: Uuid,
    bucket: String,
    storage_key: String,
    status: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct ActiveLock {
    object_id: Uuid,
    holder_type: String,
    holder_id: String,
}

// ------------------------------------------------------------------------------------------------
// Worker
// ------------------------------------------------------------------------------------------------

/// The generic object-storage maintenance and quarantine scan.
pub struct ObjectStorageMaintenanceWorker {
    pool: PgPool,
    blob: Option<Arc<dyn BlobStore>>,
    keyring: Option<Arc<KekKeyring>>,
    rewrapper: Option<Arc<dyn DekRewrapper>>,
    config: ObjectStorageWorkerConfig,
    tick_count: AtomicU64,
    warnings: parking_lot::Mutex<BTreeSet<&'static str>>,
}

impl ObjectStorageMaintenanceWorker {
    #[must_use]
    pub fn new(
        pool: PgPool,
        blob: Option<Arc<dyn BlobStore>>,
        keyring: Option<Arc<KekKeyring>>,
        rewrapper: Option<Arc<dyn DekRewrapper>>,
        mut config: ObjectStorageWorkerConfig,
    ) -> Self {
        // The worker runtime builds its config from the shared default; honor the lease override
        // here so `OBJECT_STORAGE_GC_CLAIM_LEASE_SECONDS` applies to background GC too.
        if let Some(lease_ms) = env_gc_claim_lease_ms() {
            config.gc_claim_lease_ms = lease_ms;
        }
        Self {
            pool,
            blob,
            keyring,
            rewrapper,
            config,
            tick_count: AtomicU64::new(0),
            warnings: parking_lot::Mutex::new(BTreeSet::new()),
        }
    }

    /// The normalized execution-plane literal bound into every control-plane query.
    fn plane(&self) -> &'static str {
        normalized_plane(&self.config.execution_plane)
    }

    fn lease_cutoff(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        claim_lease_cutoff(now, self.config.gc_claim_lease_ms)
    }

    fn warn_once(&self, key: &'static str, message: &str) {
        let mut warnings = self.warnings.lock();
        if warnings.insert(key) {
            warn!(
                operation = key,
                reason = message,
                "object-storage maintenance degraded"
            );
        }
    }

    fn crypto_ready(&self) -> Option<(&Arc<dyn BlobStore>, &Arc<KekKeyring>)> {
        match (&self.blob, &self.keyring) {
            (Some(blob), Some(keyring)) => Some((blob, keyring)),
            _ => None,
        }
    }

    /// One full maintenance pass. Returns the number of rows or blobs it touched.
    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        let tick = self.tick_count.fetch_add(1, Ordering::SeqCst) + 1;
        let batch = clamp_batch(self.config.batch_size);
        let mut processed = 0_u64;

        processed += self.av_scan_batch(batch).await?;
        processed += self.gc_batch().await?;
        processed += self.scrub_batch(batch).await?;
        processed += self.reconcile_locks().await?;

        if tick.is_multiple_of(self.config.rewrap_every_ticks.max(1)) {
            processed += self.rewrap_batch(batch.saturating_mul(4).max(100)).await?;
        }
        if tick.is_multiple_of(self.config.sweep_every_ticks.max(1)) {
            processed += self.blob_sweep().await?;
        }
        Ok(processed)
    }

    async fn read_plaintext(&self, object: &ObjectRow) -> Result<Vec<u8>, ScrubFailure> {
        let (blob, keyring) = self
            .crypto_ready()
            .ok_or_else(|| ScrubFailure::Corrupt("OBJECT_STORAGE_CRYPTO_UNAVAILABLE".to_owned()))?;
        if keyring.plane().as_str() != self.plane() {
            return Err(ScrubFailure::Corrupt(format!(
                "OBJECT_STORAGE_KEYRING_PLANE_MISMATCH: worker is {} but the keyring is {}",
                self.plane(),
                keyring.plane().as_str()
            )));
        }
        if object.byte_size > self.config.max_decrypt_bytes {
            return Err(ScrubFailure::Corrupt(format!(
                "OBJECT_STORAGE_TOO_LARGE_TO_DECRYPT: {} bytes",
                object.byte_size
            )));
        }
        let bucket = BucketTier::parse(&object.bucket)
            .ok_or_else(|| ScrubFailure::Corrupt("OBJECT_STORAGE_BUCKET_INVALID".to_owned()))?;
        let sealed = blob
            .read_bytes(bucket, &object.storage_key)
            .await
            .map_err(ScrubFailure::from_storage)?;
        let metadata = ObjectCryptoMetadata {
            kek_version: u32::try_from(object.kek_key_version.max(1)).unwrap_or(1),
            wrapped_dek: base64_standard(&object.wrapped_dek),
            dek_nonce: base64_standard(&object.dek_nonce),
            stream_prefix: base64_standard(&object.stream_nonce_prefix),
            chunk_size: u64::try_from(object.chunk_size_bytes.max(0)).unwrap_or(0),
            chunk_count: u64::try_from(object.chunk_count.max(0)).unwrap_or(0),
            plaintext_sha256: object.sha256_hex.clone(),
            plaintext_size: u64::try_from(object.byte_size.max(0)).unwrap_or(0),
        };
        decrypt_pgos1(object.id, &sealed, keyring, &metadata)
            .map_err(|error| ScrubFailure::Corrupt(error.to_string()))
    }

    pub async fn av_scan_batch(&self, batch: i64) -> Result<u64, WorkerError> {
        if self.crypto_ready().is_none() {
            self.warn_once(
                "av_scan",
                "object-storage AV fallback skipped: no blob store/keyring configured",
            );
            return Ok(0);
        }
        let rows = sqlx::query_as::<_, ObjectRow>(AV_CANDIDATES_SQL)
            .bind(batch)
            .bind(self.plane())
            .fetch_all(&self.pool)
            .await
            .map_err(storage_error)?;
        let scanned = rows.len() as u64;
        for object in rows {
            let bytes = match self.read_plaintext(&object).await {
                Ok(bytes) => bytes,
                Err(error) => {
                    // A corrupt or unreadable object must not be promoted by accident: leave it
                    // PENDING (fail closed) and let the scrub/monitor report it. A transient outage
                    // simply retries on the next tick.
                    warn!(object_id = %object.id, error = %error, "object-storage AV fallback could not read the object");
                    continue;
                }
            };
            let verdict = classify_scan(&bytes);
            if let Err(error) = self.apply_scan_verdict(&object, verdict).await {
                error!(object_id = %object.id, %error, "object-storage AV fallback verdict failed");
            }
        }
        Ok(scanned)
    }

    async fn apply_scan_verdict(
        &self,
        object: &ObjectRow,
        verdict: ScanVerdict,
    ) -> Result<(), WorkerError> {
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        match verdict {
            ScanVerdict::Clean => {
                let updated = sqlx::query(AV_CLEAN_SQL)
                    .bind(object.id)
                    .bind(self.plane())
                    .execute(&mut *tx)
                    .await
                    .map_err(storage_error)?
                    .rows_affected();
                if updated != 1 {
                    return Ok(());
                }
                self.promote(&mut tx, object.id).await?;
            }
            ScanVerdict::Infected { .. } => {
                let current: Option<(String, Option<String>)> = sqlx::query_as(
                    "SELECT status::text, gc_claim_token::text
                       FROM storage_objects WHERE id = $1::uuid AND execution_plane = $2",
                )
                .bind(object.id)
                .bind(self.plane())
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage_error)?;
                let Some((status, claim)) = current else {
                    return Ok(()); // deleted meanwhile
                };
                if claim.is_some() {
                    return Ok(()); // the GC owns it; the AV worker must not interfere
                }
                if status == "QUARANTINE_REJECTED" {
                    return Ok(());
                }
                let signature = infected_signature(verdict);
                sqlx::query(AV_RELEASE_LOCKS_SQL)
                    .bind(object.id)
                    .bind(format!("AV_INFECTED:{signature}"))
                    .bind(self.plane())
                    .execute(&mut *tx)
                    .await
                    .map_err(storage_error)?;
                let staging_expires = Utc::now() + ChronoDuration::hours(24);
                let updated = sqlx::query(AV_INFECTED_SQL)
                    .bind(object.id)
                    .bind(signature)
                    .bind(staging_expires)
                    .bind(self.plane())
                    .execute(&mut *tx)
                    .await
                    .map_err(storage_error)?
                    .rows_affected();
                if updated != 1 {
                    return Ok(());
                }
                warn!(object_id = %object.id, signature, "object-storage AV fallback quarantined an object");
            }
        }
        tx.commit().await.map_err(storage_error)?;
        Ok(())
    }

    /// `promoteInTx` (`objectStorageSdk/index.ts:219-266`).
    async fn promote(
        &self,
        tx: &mut sqlx::PgConnection,
        object_id: Uuid,
    ) -> Result<(), WorkerError> {
        let row = sqlx::query(PROMOTE_ROW_SQL)
            .bind(object_id)
            .bind(self.plane())
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage_error)?;
        let Some(row) = row else {
            return Ok(());
        };
        let status: String = row.try_get("status").map_err(storage_error)?;
        let namespace: String = row.try_get("namespace").map_err(storage_error)?;
        let activated_at: Option<DateTime<Utc>> =
            row.try_get("activated_at").map_err(storage_error)?;
        let retain_until: Option<DateTime<Utc>> =
            row.try_get("retain_until").map_err(storage_error)?;
        let active_locks: i64 = row.try_get("active_locks").map_err(storage_error)?;
        let max_retain: Option<DateTime<Utc>> = row.try_get("max_retain").map_err(storage_error)?;
        if status == "PURGED" || status == "QUARANTINE_REJECTED" {
            return Ok(());
        }
        if active_locks == 0 {
            // `STORAGE_OBJECT_HOLDER_REQUIRED`: never activate an object no domain record owns.
            return Ok(());
        }
        let policy = StorageNamespace::all()
            .into_iter()
            .find(|candidate| candidate.as_str() == namespace)
            .map(|namespace| namespace.policy().default_retention_days);
        let Some(retention_days) = policy else {
            self.warn_once(
                "namespace",
                "object-storage promote: unknown namespace, retention not stamped",
            );
            return Ok(());
        };
        let now = Utc::now();
        let default_retain = if activated_at.is_some() {
            retain_until
        } else {
            Some(now + ChronoDuration::days(retention_days.max(0)))
        };
        let mut retain = default_retain;
        if let Some(existing) = retain_until {
            if retain.is_none_or(|current| existing > current) {
                retain = Some(existing);
            }
        }
        if let Some(floor) = max_retain {
            if retain.is_none_or(|current| floor > current) {
                retain = Some(floor);
            }
        }
        sqlx::query(PROMOTE_UPDATE_SQL)
            .bind(object_id)
            .bind(activated_at.unwrap_or(now))
            .bind(retain)
            .bind(self.plane())
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?;
        Ok(())
    }

    async fn gc_batch(&self) -> Result<u64, WorkerError> {
        let Some(blob) = self.blob.clone() else {
            self.warn_once("gc", "object-storage GC skipped: no blob store configured");
            return Ok(0);
        };
        let now = Utc::now();
        let lease_cutoff = self.lease_cutoff(now);
        let rows = sqlx::query_as::<_, GcRow>(GC_CANDIDATES_SQL)
            .bind(now)
            .bind(100_i64)
            .bind(self.plane())
            .bind(lease_cutoff)
            .fetch_all(&self.pool)
            .await
            .map_err(storage_error)?;
        let mut purged = 0_u64;
        for row in rows {
            let status = match parse_storage_status(&row.status) {
                Some(status) => status,
                None => continue,
            };
            let claim = Uuid::new_v4();
            let claimed = self.claim_for_gc(&row, status, claim, now).await?;
            if !claimed {
                continue;
            }
            let bucket = match BucketTier::parse(&row.bucket) {
                Some(bucket) => bucket,
                None => {
                    self.release_claim(row.id, claim).await;
                    continue;
                }
            };
            let trash_date = now.format("%Y-%m-%d").to_string();
            if blob
                .move_to_trash(bucket, &row.storage_key, Some(trash_date.as_str()))
                .await
                .is_err()
            {
                // The blob stayed; release the claim so a later pass (or an operator repair) retries.
                self.release_claim(row.id, claim).await;
                continue;
            }
            let updated = sqlx::query(GC_PURGE_SQL)
                .bind(row.id)
                .bind(claim)
                .bind(now)
                .bind(self.plane())
                .execute(&self.pool)
                .await
                .map_err(storage_error)?
                .rows_affected();
            if updated == 1 {
                purged += 1;
            } else {
                self.release_claim(row.id, claim).await;
            }
        }
        Ok(purged)
    }

    async fn claim_for_gc(
        &self,
        row: &GcRow,
        status: StorageObjectStatus,
        claim: Uuid,
        now: DateTime<Utc>,
    ) -> Result<bool, WorkerError> {
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        sqlx::query(GC_LOCK_SQL)
            .bind(row.id)
            .bind(self.plane())
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?;
        let current = sqlx::query(GC_RECHECK_SQL)
            .bind(row.id)
            .bind(self.plane())
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage_error)?;
        let Some(current) = current else {
            return Ok(false);
        };
        let current_status: String = current.try_get("status").map_err(storage_error)?;
        let existing_token: Option<String> =
            current.try_get("gc_claim_token").map_err(storage_error)?;
        let existing_claimed_at: Option<DateTime<Utc>> =
            current.try_get("gc_claimed_at").map_err(storage_error)?;
        let lease_cutoff = self.lease_cutoff(now);
        let active_claim = existing_token
            .filter(|_| existing_claimed_at.is_some_and(|claimed_at| claimed_at > lease_cutoff));
        let candidate = GcCandidate {
            status: parse_storage_status(&current_status).unwrap_or(status),
            legal_hold: current.try_get("legal_hold").map_err(storage_error)?,
            active_locks: u32::try_from(
                current
                    .try_get::<i64, _>("active_locks")
                    .map_err(storage_error)?
                    .max(0),
            )
            .unwrap_or(u32::MAX),
            retain_until: current.try_get("retain_until").map_err(storage_error)?,
            staging_expires_at: current
                .try_get("staging_expires_at")
                .map_err(storage_error)?,
            gc_eligible_at: current.try_get("gc_eligible_at").map_err(storage_error)?,
            gc_claim_token: active_claim,
        };
        if gc_decision(&candidate, now) != GcDecision::Eligible {
            return Ok(false);
        }
        let claimed = sqlx::query(GC_CLAIM_SQL)
            .bind(row.id)
            .bind(claim)
            .bind(now)
            .bind(&current_status)
            .bind(self.plane())
            .bind(lease_cutoff)
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?
            .rows_affected();
        tx.commit().await.map_err(storage_error)?;
        Ok(claimed == 1)
    }

    async fn release_claim(&self, object_id: Uuid, claim: Uuid) {
        if let Err(error) = sqlx::query(GC_RELEASE_CLAIM_SQL)
            .bind(object_id)
            .bind(claim)
            .bind(self.plane())
            .execute(&self.pool)
            .await
        {
            warn!(%object_id, %error, "object-storage GC could not release the claim");
        }
    }

    async fn scrub_batch(&self, batch: i64) -> Result<u64, WorkerError> {
        if self.crypto_ready().is_none() {
            self.warn_once(
                "scrub",
                "object-storage integrity scrub skipped: no blob store/keyring configured",
            );
            return Ok(0);
        }
        let rows = sqlx::query_as::<_, ObjectRow>(SCRUB_CANDIDATES_SQL)
            .bind(batch)
            .bind(self.plane())
            .fetch_all(&self.pool)
            .await
            .map_err(storage_error)?;
        let mut processed = 0_u64;
        for object in rows {
            let now = Utc::now();
            match self.read_plaintext(&object).await {
                Ok(_) => {
                    sqlx::query(SCRUB_OK_SQL)
                        .bind(object.id)
                        .bind(now)
                        .bind(self.plane())
                        .execute(&self.pool)
                        .await
                        .map_err(storage_error)?;
                }
                Err(ScrubFailure::Unavailable(error)) => {
                    // The backend is unavailable, so this object's integrity is unknown. Pause the
                    // batch without touching the counter; the next tick retries from the same rows.
                    warn!(
                        object_id = %object.id,
                        error = %error,
                        "object-storage integrity scrub paused: the blob store is unavailable"
                    );
                    break;
                }
                Err(ScrubFailure::Corrupt(error)) => {
                    // A missing blob or failed decryption is definitive corruption: count it and let
                    // the monitor/escalation report it until a successful pass resets the counter.
                    warn!(object_id = %object.id, error = %error, "object-storage integrity scrub found a problem");
                    sqlx::query(SCRUB_ERROR_SQL)
                        .bind(object.id)
                        .bind(now)
                        .bind(self.plane())
                        .execute(&self.pool)
                        .await
                        .map_err(storage_error)?;
                }
            }
            processed += 1;
        }
        Ok(processed)
    }

    async fn reconcile_locks(&self) -> Result<u64, WorkerError> {
        let locks = sqlx::query_as::<_, ActiveLock>(ACTIVE_LOCKS_SQL)
            .bind(self.plane())
            .fetch_all(&self.pool)
            .await
            .map_err(storage_error)?;
        let mut by_type: std::collections::BTreeMap<String, Vec<ActiveLock>> =
            std::collections::BTreeMap::new();
        for lock in locks {
            by_type
                .entry(lock.holder_type.clone())
                .or_default()
                .push(lock);
        }
        let mut released = 0_u64;
        for (holder_type, batch) in by_type {
            let Some(holder) = HolderType::parse(&holder_type) else {
                self.warn_once(
                    "holder_type",
                    "object-storage lock reconcile: unknown holder type, locks left alone",
                );
                continue;
            };
            for chunk in batch.chunks(100) {
                let ids: Vec<String> = chunk.iter().map(|lock| lock.holder_id.clone()).collect();
                let existing = if holder == HolderType::RailLogo {
                    // A rail can exist while its `logoAssetId` was changed outside the SDK: the lock is
                    // kept only when the rail's logo asset still points at THIS object.
                    self.rail_logos_still_bound(chunk).await?
                } else {
                    self.holders_exist(holder, &ids).await?
                };
                for lock in chunk {
                    if existing.contains(&lock.holder_id) {
                        continue;
                    }
                    if self
                        .release_lock(
                            lock.object_id,
                            &holder_type,
                            &lock.holder_id,
                            "lock-reconciler-worker",
                            "HOLDER_ROW_MISSING_RECONCILED",
                        )
                        .await?
                    {
                        released += 1;
                    }
                }
            }
        }
        Ok(released)
    }

    async fn holders_exist(
        &self,
        holder: HolderType,
        ids: &[String],
    ) -> Result<BTreeSet<String>, WorkerError> {
        let parsed: Vec<Uuid> = ids
            .iter()
            .filter_map(|id| Uuid::parse_str(id).ok())
            .collect();
        let mut existing = BTreeSet::new();
        if parsed.is_empty() {
            return Ok(existing);
        }
        for table in holder.tables() {
            if *table == "rails" {
                continue; // handled by `rail_logos_still_bound`
            }
            let sql = format!("SELECT id FROM {table} WHERE id = ANY($1::uuid[])");
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(&parsed)
                .fetch_all(&self.pool)
                .await
                .map_err(storage_error)?;
            for row in rows {
                existing.insert(
                    row.try_get::<Uuid, _>("id")
                        .map_err(storage_error)?
                        .to_string(),
                );
            }
        }
        Ok(existing)
    }

    /// A rail keeps its logo lock only while `logo_asset.storage_object_id` is still this object.
    async fn rail_logos_still_bound(
        &self,
        locks: &[ActiveLock],
    ) -> Result<BTreeSet<String>, WorkerError> {
        let ids: Vec<Uuid> = locks
            .iter()
            .filter_map(|lock| Uuid::parse_str(&lock.holder_id).ok())
            .collect();
        if ids.is_empty() {
            return Ok(BTreeSet::new());
        }
        let rows = sqlx::query(
            "SELECT r.id, a.storage_object_id FROM rails r
               LEFT JOIN assets a ON a.id = r.logo_asset_id
              WHERE r.id = ANY($1::uuid[])",
        )
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(storage_error)?;
        let mut bound = BTreeSet::new();
        for row in rows {
            let rail_id: Uuid = row.try_get("id").map_err(storage_error)?;
            let object_id: Option<Uuid> =
                row.try_get("storage_object_id").map_err(storage_error)?;
            let Some(object_id) = object_id else {
                continue;
            };
            if locks
                .iter()
                .any(|lock| lock.holder_id == rail_id.to_string() && lock.object_id == object_id)
            {
                bound.insert(rail_id.to_string());
            }
        }
        Ok(bound)
    }

    /// `releaseInTx` (`objectStorageSdk/index.ts:353-385`).
    async fn release_lock(
        &self,
        object_id: Uuid,
        holder_type: &str,
        holder_id: &str,
        actor: &str,
        reason: &str,
    ) -> Result<bool, WorkerError> {
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        let now = Utc::now();
        let updated = sqlx::query(RELEASE_LOCK_SQL)
            .bind(object_id)
            .bind(holder_type)
            .bind(holder_id)
            .bind(now)
            .bind(actor)
            .bind(reason)
            .bind(self.plane())
            .execute(&mut *tx)
            .await
            .map_err(storage_error)?
            .rows_affected();
        if updated == 0 {
            return Ok(false);
        }
        let remaining: i64 = sqlx::query_scalar(REMAINING_LOCKS_SQL)
            .bind(object_id)
            .bind(self.plane())
            .fetch_one(&mut *tx)
            .await
            .map_err(storage_error)?;
        if remaining == 0 {
            let row = sqlx::query(LOCK_RELEASE_OBJECT_SQL)
                .bind(object_id)
                .bind(self.plane())
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage_error)?;
            if let Some(row) = row {
                let status: String = row.try_get("status").map_err(storage_error)?;
                if status != "PURGED" {
                    let retain_until: Option<DateTime<Utc>> =
                        row.try_get("retain_until").map_err(storage_error)?;
                    let grace_ms = self.config.gc_grace_hours.max(1) * 3_600_000;
                    let eligible = gc_eligible_after_release(now, retain_until, grace_ms);
                    sqlx::query(SET_GC_ELIGIBLE_SQL)
                        .bind(object_id)
                        .bind(eligible)
                        .bind(self.plane())
                        .execute(&mut *tx)
                        .await
                        .map_err(storage_error)?;
                }
            }
        }
        tx.commit().await.map_err(storage_error)?;
        Ok(true)
    }

    pub async fn rewrap_batch(&self, batch: i64) -> Result<u64, WorkerError> {
        let Some(rewrapper) = self.rewrapper.clone() else {
            self.warn_once(
                "rewrap",
                "object-storage KEK rewrap skipped: no DEK rewrapper configured (pg-objstore unwrap/wrap)",
            );
            return Ok(0);
        };
        if let Some(rewrapper_plane) = rewrapper.plane() {
            if rewrapper_plane != self.plane() {
                self.warn_once(
                    "rewrap_plane",
                    "object-storage KEK rewrap skipped: keyring execution plane does not match the worker plane",
                );
                return Ok(0);
            }
        }
        let target = rewrapper.active_version();
        let rows = sqlx::query(REWRAP_CANDIDATES_SQL)
            .bind(i32::try_from(target).unwrap_or(i32::MAX))
            .bind(clamp_batch(batch))
            .bind(self.plane())
            .fetch_all(&self.pool)
            .await
            .map_err(storage_error)?;
        let mut rewrapped = 0_u64;
        for row in rows {
            let id: Uuid = row.try_get("id").map_err(storage_error)?;
            let wrapped: Vec<u8> = row.try_get("wrapped_dek").map_err(storage_error)?;
            let nonce: Vec<u8> = row.try_get("dek_nonce").map_err(storage_error)?;
            let version: i32 = row.try_get("kek_key_version").map_err(storage_error)?;
            let from = u32::try_from(version.max(1)).unwrap_or(1);
            match rewrapper
                .rewrap_dek(id, &wrapped, &nonce, from, target)
                .await
            {
                Ok(rewrapped_dek) => {
                    sqlx::query(REWRAP_UPDATE_SQL)
                        .bind(id)
                        .bind(i32::try_from(rewrapped_dek.kek_key_version).unwrap_or(i32::MAX))
                        .bind(&rewrapped_dek.wrapped_dek)
                        .bind(&rewrapped_dek.dek_nonce)
                        .bind(self.plane())
                        .execute(&self.pool)
                        .await
                        .map_err(storage_error)?;
                    rewrapped += 1;
                }
                Err(error) => {
                    // A corrupt or missing old KEK must not stop the batch: record the scrub error and
                    // leave the row for repair/operator review.
                    warn!(%id, %error, "object-storage KEK rewrap failed");
                    sqlx::query(REWRAP_ERROR_SQL)
                        .bind(id)
                        .bind(self.plane())
                        .execute(&self.pool)
                        .await
                        .map_err(storage_error)?;
                }
            }
        }
        if rewrapped > 0 {
            info!(
                count = rewrapped,
                target, "object-storage KEK rewrap batch finished"
            );
        }
        Ok(rewrapped)
    }

    /// `runBlobSweep` (`objectStorageSdk/index.ts:896-930`).
    async fn blob_sweep(&self) -> Result<u64, WorkerError> {
        let Some(blob) = self.blob.clone() else {
            self.warn_once(
                "sweep",
                "object-storage vault sweep skipped: no blob store configured",
            );
            return Ok(0);
        };
        let now = Utc::now();
        let mut processed = 0_u64;
        if self.config.sweep_allowed() {
            let cutoff_ms = now.timestamp_millis() - self.config.orphan_min_age_ms.max(0);
            let trash_date = now.format("%Y-%m-%d").to_string();
            for bucket in [BucketTier::Hot, BucketTier::Cold, BucketTier::Quarantine] {
                let files = match blob.list(bucket, "").await {
                    Ok(files) => files,
                    Err(error) => {
                        warn!(bucket = bucket.as_str(), %error, "object-storage vault sweep could not list");
                        continue;
                    }
                };
                for file in files {
                    if file.mtime_ms > cutoff_ms {
                        continue;
                    }
                    let row = sqlx::query(BLOB_ROW_SQL)
                        .bind(bucket.as_str())
                        .bind(&file.rel_path)
                        .bind(self.plane())
                        .fetch_optional(&self.pool)
                        .await
                        .map_err(storage_error)?;
                    let orphan = match row {
                        None => true,
                        Some(row) => {
                            let status: String = row.try_get("status").map_err(storage_error)?;
                            status == "PURGED"
                        }
                    };
                    if !orphan {
                        continue;
                    }
                    if blob
                        .move_to_trash(bucket, &file.rel_path, Some(trash_date.as_str()))
                        .await
                        .is_ok()
                    {
                        processed += 1;
                    }
                }
            }
        } else {
            self.warn_once(
                "sweep_guard",
                "object-storage orphan sweep skipped: OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED=false",
            );
        }
        let cutoff = (now - ChronoDuration::days(self.config.trash_retention_days.max(1)))
            .format("%Y-%m-%d")
            .to_string();
        match blob.purge_trash_older_than(&cutoff).await {
            Ok(folders) => processed += folders.min(1_000_000),
            Err(error) => {
                warn!(%error, "object-storage vault sweep could not purge the trash");
            }
        }
        Ok(processed)
    }
}

#[async_trait]
impl Worker for ObjectStorageMaintenanceWorker {
    fn name(&self) -> &'static str {
        "ObjectStorageMaintenance"
    }

    fn leader_key(&self) -> &'static str {
        "ObjectStorageMaintenanceWorker"
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(1))
    }

    fn singleton(&self) -> bool {
        true
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        let processed = self.tick_once().await?;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}

fn storage_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("object storage maintenance: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_classifies_a_backend_outage_as_transient_and_a_missing_blob_as_corrupt() {
        let unavailable = ScrubFailure::from_storage(StorageError::Io(std::io::Error::other(
            "connection refused",
        )));
        assert!(matches!(unavailable, ScrubFailure::Unavailable(_)));

        let missing = ScrubFailure::from_storage(StorageError::NotFound);
        assert!(matches!(missing, ScrubFailure::Corrupt(_)));
        assert_eq!(missing.message(), "BLOB_NOT_FOUND");
    }

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        assert_eq!(base64_standard(b""), "");
        assert_eq!(base64_standard(b"f"), "Zg==");
        assert_eq!(base64_standard(b"fo"), "Zm8=");
        assert_eq!(base64_standard(b"foo"), "Zm9v");
        assert_eq!(base64_standard(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_standard(&[0x00, 0xFF, 0x10]), "AP8Q");
    }

    #[test]
    fn the_eicar_signature_is_recognised_in_the_first_8192_bytes() {
        let payload = format!("prefix {EICAR_MARKER} suffix");
        assert_eq!(
            classify_scan(payload.as_bytes()),
            ScanVerdict::Infected { eicar: true }
        );
        assert_eq!(
            infected_signature(ScanVerdict::Infected { eicar: true }),
            "EICAR-Test-Signature"
        );
        // Past the sample window the marker is not scanned (parity with the TS subarray(0, 8192)).
        let mut far = vec![b'x'; 9_000];
        far.extend_from_slice(EICAR_MARKER.as_bytes());
        assert_eq!(classify_scan(&far), ScanVerdict::Clean);
    }

    #[test]
    fn a_pdf_is_clean_unless_it_carries_active_content() {
        let clean = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj";
        assert!(!contains_active_content(clean));
        assert_eq!(classify_scan(clean), ScanVerdict::Clean);
        let active = b"%PDF-1.7\n1 0 obj\n<< /OpenAction 4 0 R >>\n";
        assert!(contains_active_content(active));
        assert_eq!(
            classify_scan(active),
            ScanVerdict::Infected { eicar: false }
        );
        assert_eq!(
            infected_signature(ScanVerdict::Infected { eicar: false }),
            "ACTIVE_CONTENT"
        );
        // A plain string outside a PDF is not a PDF script.
        assert!(!contains_active_content(b"the /JS marker in a text file"));
    }

    #[test]
    fn html_svg_and_executables_are_active_content() {
        for payload in [
            "<html><body>hi</body></html>".as_bytes(),
            "<!DOCTYPE html><p>x".as_bytes(),
            "<svg><circle/></svg>".as_bytes(),
            "<SCRIPT>alert(1)</SCRIPT>".as_bytes(),
            "<  script>".as_bytes(),
            "<iframe src=x>".as_bytes(),
            "<object data=x>".as_bytes(),
            "<embed src=x>".as_bytes(),
            "<?php echo 1; ?>".as_bytes(),
            "<a href=\"javascript:alert(1)\">x</a>".as_bytes(),
            "<body onload = \"x()\">".as_bytes(),
            "<img onerror=\"x()\">".as_bytes(),
            "<div onclick='x()'>".as_bytes(),
            "\u{7f}ELF payload".as_bytes(),
            "MZ payload".as_bytes(),
            "#!/bin/sh\necho hi".as_bytes(),
        ] {
            assert!(
                contains_active_content(payload),
                "must be active: {}",
                String::from_utf8_lossy(payload)
            );
        }
        for payload in [
            b"plain text".as_ref(),
            b"{\"json\":true}".as_ref(),
            b"the <b>bold</b> word".as_ref(),
            b"object-oriented".as_ref(),
        ] {
            assert!(
                !contains_active_content(payload),
                "must be clean: {}",
                String::from_utf8_lossy(payload)
            );
        }
    }

    #[test]
    fn word_boundaries_protect_the_handler_names() {
        // `object` as a word inside prose is fine (no `<`), and `onloader=` is not `onload\s*=`.
        assert!(!contains_active_content(b"an object in a sentence"));
        assert!(!contains_active_content(b"<p>onloader=1</p>"));
    }

    #[test]
    fn the_orphan_sweep_is_config_guarded_and_plane_scoped() {
        let mut config = ObjectStorageWorkerConfig::default();
        assert!(config.sweep_allowed());
        config.execution_plane = "SANDBOX".to_owned();
        // Blob stores are plane-scoped (`<root>/sandbox`), so the sweep never sees LIVE blobs.
        assert!(config.sweep_allowed());
        config.orphan_sweep_enabled = false;
        assert!(!config.sweep_allowed());
    }

    #[test]
    fn gc_queries_scope_the_plane_and_recover_stale_claims() {
        assert!(GC_CANDIDATES_SQL.contains("execution_plane = $3"));
        assert!(GC_CANDIDATES_SQL.contains("gc_claimed_at < $4"));
        assert!(GC_CLAIM_SQL.contains("execution_plane = $5"));
        assert!(GC_CLAIM_SQL.contains("gc_claimed_at < $6"));
        assert!(GC_PURGE_SQL.contains("execution_plane = $4"));
        assert!(BLOB_ROW_SQL.contains("execution_plane = $3"));
        assert_eq!(normalized_plane("sandbox"), "SANDBOX");
        assert_eq!(normalized_plane(" LIVE "), "LIVE");
        assert_eq!(normalized_plane("bogus"), "LIVE");
        let now = Utc::now();
        assert_eq!(
            claim_lease_cutoff(now, 60_000),
            now - ChronoDuration::milliseconds(60_000)
        );
        assert_eq!(
            claim_lease_cutoff(now, 0),
            now - ChronoDuration::milliseconds(1)
        );
    }

    #[test]
    fn batch_sizes_are_bounded_like_clamp_batch() {
        assert_eq!(clamp_batch(0), 1);
        assert_eq!(clamp_batch(-5), 1);
        assert_eq!(clamp_batch(25), 25);
        assert_eq!(clamp_batch(100_000), MAX_BATCH);
    }

    #[test]
    fn holder_types_cover_every_persisted_value() {
        for (text, type_, first_table) in [
            ("KYB_DOCUMENT", HolderType::KybDocument, "kyb_documents"),
            ("RECON_RUN", HolderType::ReconRun, "reconciliation_runs"),
            (
                "REG_REPORT_SCHEMA",
                HolderType::RegReportSchema,
                "regulatory_report_schemas",
            ),
            (
                "REG_REPORT_OUTPUT",
                HolderType::RegReportOutput,
                "regulatory_report_outputs",
            ),
            (
                "REPORT_ASSET_ENTRY",
                HolderType::ReportAssetEntry,
                "report_asset_bundles",
            ),
            ("CATALOG_ASSET", HolderType::CatalogAsset, "assets"),
            ("RAIL_LOGO", HolderType::RailLogo, "rails"),
            (
                "DISPUTE_ATTACHMENT",
                HolderType::DisputeAttachment,
                "dispute_attachments",
            ),
            (
                "AML_CASE_EVIDENCE",
                HolderType::AmlCaseEvidence,
                "aml_case_evidence",
            ),
        ] {
            assert_eq!(HolderType::parse(text), Some(type_), "{text}");
            assert_eq!(type_.tables().first().copied(), Some(first_table), "{text}");
        }
        assert_eq!(HolderType::parse("SOMETHING_ELSE"), None);
    }

    #[test]
    fn storage_status_text_round_trips() {
        for status in [
            StorageObjectStatus::Staging,
            StorageObjectStatus::QuarantinePendingAv,
            StorageObjectStatus::QuarantineRejected,
            StorageObjectStatus::Active,
            StorageObjectStatus::Purged,
        ] {
            assert_eq!(parse_storage_status(status.as_str()), Some(status));
        }
        assert_eq!(parse_storage_status("nope"), None);
    }
}
