//! Daily verification of the LIVE audit hash chain with a signed anchor (AUTO-27).
//!
//! Port of `engine/workers/AuditChainAnchorWorker.ts` and
//! `lib/storageEngine/auditAndLogAdapters.ts` (`verifyChainSegment`, `rowHashAt`,
//! `computeAuditRowHashFromText`).
//!
//! Every tick the worker
//!
//! 1. loads the newest anchor and verifies its HMAC (an edited or forged anchor row is an incident);
//! 2. checks that the audit database still holds the anchored row with the anchored hash (the chain
//!    alone cannot show a removed tail);
//! 3. verifies the rows added since the anchor in bounded segments, linking the first new row to
//!    the anchored hash;
//! 4. stores a new signed anchor at the end of the verified range and writes one audit row
//!    `AUDIT_CHAIN_ANCHORED`.
//!
//! Any failure opens ONE keyed P1 case (`audit.anchor_invalid`, `audit.chain_rewritten`,
//! `audit.chain_broken`) and never moves the anchor over rows that did not verify. The cases are
//! never auto-resolved: an integrity incident needs a person.
//!
//! The worker is a cluster singleton and is registered only when a dedicated audit database is
//! configured (the core binary passes `audit_pool`); without one it stays idle. The optional
//! `full_chain_check` runs `pg_db::audit::first_broken_chain_row` once when no anchor exists, as a
//! defence-in-depth pre-check for a fresh database.
//!
//! External WORM anchor (E-SEC-08, `AUDIT_ANCHOR_WORM_ENABLED`): when a [`WormAnchorPublisher`] is
//! configured ([`AuditChainAnchorWorker::with_worm_publisher`]), every newly stored anchor is also
//! rendered as a `pg_crypto::audit_anchor::WormObjectLockPayload` (COMPLIANCE lock mode, retain-until
//! = now + retention days) and written to object storage. The record's `anchor_hmac_hex` is the
//! anchor's own Vault HMAC signature, so no key material leaves the signer. Limit: the
//! object-storage daemon does not implement S3 Object Lock, so retention is advisory metadata (a
//! `.retention.json` sidecar) plus a no-overwrite rule enforced by [`BlobStoreWormPublisher`]; a
//! different object already at the key is refused and raised as `audit.anchor_worm_conflict`. A
//! failed publish raises `audit.anchor_worm_publish_failed` and fails the tick (never silently
//! skipped). Without a publisher the worker behaves exactly as before.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool, Row};
use tracing::error;
use uuid::Uuid;

use crate::cases::{
    raise_keyed_case, write_system_audit, CaseKind, KeyedCaseInput, MonitorPriority, SystemAudit,
};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

use super::common::sanitize_error_message;

/// `AUDIT_ANCHOR_WORM_ENABLED`.
pub const WORM_ENABLED_ENV: &str = "AUDIT_ANCHOR_WORM_ENABLED";
/// `AUDIT_ANCHOR_WORM_RETENTION_DAYS`.
pub const WORM_RETENTION_DAYS_ENV: &str = "AUDIT_ANCHOR_WORM_RETENTION_DAYS";
/// Default WORM retention: seven years.
pub const DEFAULT_WORM_RETENTION_DAYS: u32 = 2_555;
/// The logical database name recorded in the WORM anchor.
pub const WORM_ANCHOR_DATABASE: &str = "audit";

/// Publishes an anchor to an external write-once target (E-SEC-08).
#[async_trait]
pub trait WormAnchorPublisher: Send + Sync {
    /// Retention window applied to every published anchor.
    fn retention_days(&self) -> u32;

    /// Write the payload once. Re-publishing identical bytes is a no-op; a different object at the
    /// same key must be refused with [`WormPublishError::Conflict`].
    async fn publish(
        &self,
        payload: &pg_crypto::WormObjectLockPayload,
    ) -> Result<(), WormPublishError>;
}

/// Why a WORM publish failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WormPublishError {
    /// A different object already exists at the anchor key (never overwritten).
    Conflict(String),
    /// The target could not be written (or is not configured).
    Unavailable(String),
}

impl std::fmt::Display for WormPublishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Conflict(key) => write!(
                f,
                "a different WORM anchor object already exists at {key}; it was not overwritten"
            ),
            Self::Unavailable(reason) => write!(f, "WORM anchor target unavailable: {reason}"),
        }
    }
}

/// [`WormAnchorPublisher`] over the shared object-storage [`pg_objstore::BlobStore`] (COLD bucket).
///
/// Writes the anchor JSON at `payload.object_key` and a `<key>.retention.json` sidecar carrying
/// `retainUntil`, `lockMode` and the SHA-256 of the body. The daemon has no Object Lock, so the
/// immutability guarantee is the no-overwrite rule below plus the advisory retention metadata.
pub struct BlobStoreWormPublisher {
    store: Arc<dyn pg_objstore::BlobStore>,
    retention_days: u32,
}

impl BlobStoreWormPublisher {
    #[must_use]
    pub fn new(store: Arc<dyn pg_objstore::BlobStore>, retention_days: u32) -> Self {
        Self {
            store,
            retention_days: retention_days.max(1),
        }
    }

    async fn write_once(&self, key: &str, body: &[u8]) -> Result<(), WormPublishError> {
        let bucket = pg_objstore::BucketTier::Cold;
        let (exists, _) = self
            .store
            .stat(bucket, key)
            .await
            .map_err(|error| WormPublishError::Unavailable(error.to_string()))?;
        if exists {
            let current = self
                .store
                .read_bytes(bucket, key)
                .await
                .map_err(|error| WormPublishError::Unavailable(error.to_string()))?;
            if pg_crypto::sha256(&current) == pg_crypto::sha256(body) {
                return Ok(());
            }
            return Err(WormPublishError::Conflict(key.to_owned()));
        }
        self.store
            .put(bucket, key, body)
            .await
            .map(|_| ())
            .map_err(|error| WormPublishError::Unavailable(error.to_string()))
    }
}

#[async_trait]
impl WormAnchorPublisher for BlobStoreWormPublisher {
    fn retention_days(&self) -> u32 {
        self.retention_days
    }

    async fn publish(
        &self,
        payload: &pg_crypto::WormObjectLockPayload,
    ) -> Result<(), WormPublishError> {
        self.write_once(&payload.object_key, &payload.body_json)
            .await?;
        let sidecar = worm_retention_sidecar(payload);
        self.write_once(&format!("{}.retention.json", payload.object_key), &sidecar)
            .await
    }
}

/// A publisher that always fails: used when WORM is enabled but no object storage is reachable,
/// so the worker reports the failure instead of silently skipping the external anchor.
pub struct UnavailableWormPublisher {
    reason: String,
    retention_days: u32,
}

impl UnavailableWormPublisher {
    #[must_use]
    pub fn new(reason: impl Into<String>, retention_days: u32) -> Self {
        Self {
            reason: reason.into(),
            retention_days: retention_days.max(1),
        }
    }
}

#[async_trait]
impl WormAnchorPublisher for UnavailableWormPublisher {
    fn retention_days(&self) -> u32 {
        self.retention_days
    }

    async fn publish(
        &self,
        _payload: &pg_crypto::WormObjectLockPayload,
    ) -> Result<(), WormPublishError> {
        Err(WormPublishError::Unavailable(self.reason.clone()))
    }
}

/// The `.retention.json` sidecar bytes (stable key order).
#[must_use]
pub fn worm_retention_sidecar(payload: &pg_crypto::WormObjectLockPayload) -> Vec<u8> {
    serde_json::to_vec_pretty(&json!({
        "objectKey": payload.object_key,
        "retainUntil": payload.retain_until_iso,
        "lockMode": payload.lock_mode,
        "contentSha256": payload.content_sha256_hex,
        "contentMd5": payload.content_md5_b64,
        "enforcement": "advisory-no-overwrite",
    }))
    .unwrap_or_default()
}

/// Build the WORM payload for one stored anchor. `signature` is the anchor's Vault HMAC (hex), so
/// the record carries the same proof as the database row without exposing key bytes.
pub fn build_worm_anchor_payload(
    seq_from: i64,
    seq_to: i64,
    head_hash_hex: &str,
    signature: &str,
    published_at: DateTime<Utc>,
    retention_days: u32,
) -> Result<pg_crypto::WormObjectLockPayload, WorkerError> {
    let record = pg_crypto::AuditChainAnchorRecord {
        anchor_date: published_at.format("%Y-%m-%d").to_string(),
        database: WORM_ANCHOR_DATABASE.to_owned(),
        seq_from,
        seq_to,
        head_hash_hex: head_hash_hex.to_owned(),
        anchor_hmac_hex: signature.to_owned(),
        published_at,
    };
    let retain_until = published_at + chrono::Duration::days(i64::from(retention_days.max(1)));
    record
        .to_worm_object_payload(retain_until)
        .map_err(|error| WorkerError::Failed(format!("audit anchor WORM payload: {error}")))
}

/// The TypeScript worker name.
pub const WORKER_NAME: &str = "AuditChainAnchorWorker";

/// `GENESIS_HASH`: sixty-four zeros.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Default anchor table.
pub const DEFAULT_ANCHOR_TABLE: &str = "audit_chain_anchors";
/// Default rows verified per query (`AUDIT_ANCHOR_SEGMENT_ROWS`).
pub const DEFAULT_SEGMENT_ROWS: i64 = 5_000;
/// Default segments per tick (`AUDIT_ANCHOR_MAX_SEGMENTS_PER_TICK`).
pub const DEFAULT_MAX_SEGMENTS_PER_TICK: u32 = 40;
/// Default key (`AUDIT_ANCHOR_KEY_ID`).
pub const DEFAULT_ANCHOR_KEY_ID: &str = "audit-anchor-v1";
/// Default daily interval.
pub const DEFAULT_INTERVAL_MS: u64 = 24 * 60 * 60 * 1_000;
/// Logical namespace of the anchor cases.
pub const AUDIT_ANCHOR_NAMESPACE: &str = "audit";

/// The message an anchor signs: versioned and positional.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnchorMessageInput<'a> {
    pub last_seq_no: &'a str,
    pub last_row_hash: &'a str,
    pub rows_verified_total: &'a str,
}

/// `anchorMessage`.
#[must_use]
pub fn anchor_message(input: AnchorMessageInput<'_>) -> String {
    format!(
        "audit-anchor/v1|{}|{}|{}",
        input.last_seq_no, input.last_row_hash, input.rows_verified_total
    )
}

/// One stored anchor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorRow {
    pub id: Uuid,
    pub last_seq_no: i64,
    pub last_row_hash: String,
    pub rows_verified_total: i64,
    pub key_id: String,
    pub signature: String,
}

/// `AnchorSigner` (`Vault.sign`/`verifySignature`).
#[async_trait]
pub trait AnchorSigner: Send + Sync {
    async fn sign(&self, data: &str, key_id: &str) -> Result<String, WorkerError>;
    async fn verify_signature(
        &self,
        data: &str,
        signature: &str,
        key_id: &str,
    ) -> Result<bool, WorkerError>;
}

/// The Vault-backed signer (`AUDIT_ANCHOR_KEY_ID`).
pub struct VaultAnchorSigner {
    vault: pg_crypto::Vault<pg_crypto::vault::EnvironmentKeyResolver>,
}

impl VaultAnchorSigner {
    /// Builds the signer from a caller-supplied key resolver.
    #[must_use]
    pub fn new(resolver: pg_crypto::vault::EnvironmentKeyResolver) -> Self {
        Self {
            vault: pg_crypto::Vault::new(resolver),
        }
    }
}

#[async_trait]
impl AnchorSigner for VaultAnchorSigner {
    async fn sign(&self, data: &str, key_id: &str) -> Result<String, WorkerError> {
        self.vault
            .sign(data, key_id)
            .map_err(|error| WorkerError::Failed(format!("audit anchor sign: {error}")))
    }

    async fn verify_signature(
        &self,
        data: &str,
        signature: &str,
        key_id: &str,
    ) -> Result<bool, WorkerError> {
        self.vault
            .verify_signature(data, signature, key_id)
            .map_err(|error| WorkerError::Failed(format!("audit anchor verify: {error}")))
    }
}

/// What one segment verification found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditSegmentVerification {
    pub valid: bool,
    pub verified_count: u64,
    pub last_seq_no: Option<i64>,
    pub last_row_hash: Option<String>,
    pub first_broken_id: Option<Uuid>,
}

/// Alias expected by the public surface.
pub type AuditSegment = AuditSegmentVerification;

/// `AuditChainSource` (`DedicatedAuditDatabaseDriver`).
#[async_trait]
pub trait AuditChainSource: Send + Sync {
    async fn verify_chain_segment(
        &self,
        after_seq_no: Option<i64>,
        previous_hash: &str,
        limit: i64,
    ) -> Result<AuditSegmentVerification, WorkerError>;

    async fn row_hash_at(&self, seq_no: i64) -> Result<Option<String>, WorkerError>;

    /// Full-chain pre-check (`pg_db::audit::first_broken_chain_row`); optional.
    async fn first_broken_row(&self) -> Result<Option<Uuid>, WorkerError> {
        Ok(None)
    }
}

/// The dedicated audit database source.
pub struct PgAuditChainSource {
    pool: PgPool,
}

impl PgAuditChainSource {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// `computeAuditRowHashFromText` (`auditAndLogAdapters.ts:64-82`).
///
/// The nine positional fields are the exact canonical order of the TypeScript helper; folding them
/// into a struct would obscure the wire formula.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn compute_audit_row_hash(
    previous_hash: &str,
    id: &str,
    created_at: NaiveDateTime,
    actor_id: &str,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json_text: &str,
    after_json_text: &str,
) -> String {
    let created_at = created_at
        .and_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let canonical = [
        previous_hash,
        id,
        &created_at,
        actor_id,
        action,
        entity_type,
        entity_id,
        before_json_text,
        after_json_text,
    ]
    .join("|");
    pg_crypto::sha256_hex(canonical.as_bytes())
}

#[async_trait]
impl AuditChainSource for PgAuditChainSource {
    async fn verify_chain_segment(
        &self,
        after_seq_no: Option<i64>,
        previous_hash: &str,
        limit: i64,
    ) -> Result<AuditSegmentVerification, WorkerError> {
        let rows = sqlx::query(
            "SELECT id, seq_no, created_at, actor_id, action, entity_type, entity_id,
                    before_json::text AS before_json_text, after_json::text AS after_json_text,
                    prev_hash, row_hash
               FROM audit_records WHERE seq_no > $1 ORDER BY seq_no ASC LIMIT $2",
        )
        .bind(after_seq_no.unwrap_or(0))
        .bind(limit.max(1))
        .fetch_all(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
        let mut previous = previous_hash.to_owned();
        let mut verified = 0_u64;
        let mut last_seq_no: Option<i64> = None;
        for row in &rows {
            let id: Uuid = row
                .try_get("id")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let seq_no: i64 = row
                .try_get("seq_no")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let created_at: DateTime<Utc> = row
                .try_get("created_at")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let actor_id: Uuid = row
                .try_get("actor_id")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let action: String = row
                .try_get("action")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let entity_type: String = row
                .try_get("entity_type")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let entity_id: String = row
                .try_get("entity_id")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let before_text: Option<String> = row.try_get("before_json_text").ok();
            let after_text: Option<String> = row.try_get("after_json_text").ok();
            let prev_hash: String = row
                .try_get("prev_hash")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let row_hash: String = row
                .try_get("row_hash")
                .map_err(|error| WorkerError::Failed(format!("audit chain segment: {error}")))?;
            let computed = compute_audit_row_hash(
                &previous,
                &id.to_string(),
                created_at.naive_utc(),
                &actor_id.to_string(),
                &action,
                &entity_type,
                &entity_id,
                before_text.as_deref().unwrap_or("{}"),
                after_text.as_deref().unwrap_or("{}"),
            );
            if prev_hash.trim() != previous.as_str() || row_hash.trim() != computed.as_str() {
                return Ok(AuditSegmentVerification {
                    valid: false,
                    verified_count: verified,
                    last_seq_no,
                    last_row_hash: if verified > 0 { Some(previous) } else { None },
                    first_broken_id: Some(id),
                });
            }
            previous = row_hash.trim().to_owned();
            last_seq_no = Some(seq_no);
            verified += 1;
        }
        Ok(AuditSegmentVerification {
            valid: true,
            verified_count: verified,
            last_seq_no,
            last_row_hash: if verified > 0 { Some(previous) } else { None },
            first_broken_id: None,
        })
    }

    async fn row_hash_at(&self, seq_no: i64) -> Result<Option<String>, WorkerError> {
        let hash: Option<String> =
            sqlx::query_scalar("SELECT row_hash FROM audit_records WHERE seq_no = $1 LIMIT 1")
                .bind(seq_no)
                .fetch_optional(&self.pool)
                .await
                .map_err(|error| WorkerError::Failed(format!("audit chain row: {error}")))?;
        Ok(hash.map(|value| value.trim().to_owned()))
    }

    async fn first_broken_row(&self) -> Result<Option<Uuid>, WorkerError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|error| WorkerError::Failed(format!("audit chain check: {error}")))?;
        pg_db::audit::first_broken_chain_row(&mut conn)
            .await
            .map_err(|error| WorkerError::Failed(format!("audit chain check: {error}")))
    }
}

/// `AuditChainAnchorWorkerDeps` (configuration half).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditChainAnchorConfig {
    pub interval_ms: u64,
    /// Vault key the anchors are signed with.
    pub key_id: String,
    pub segment_rows: i64,
    pub max_segments_per_tick: u32,
    /// Anchor table; production keeps the default (tests may use a private copy).
    pub anchor_table: String,
    /// Runs the full-chain probe once when no anchor exists.
    pub full_chain_check: bool,
}

impl Default for AuditChainAnchorConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_INTERVAL_MS,
            key_id: DEFAULT_ANCHOR_KEY_ID.to_owned(),
            segment_rows: DEFAULT_SEGMENT_ROWS,
            max_segments_per_tick: DEFAULT_MAX_SEGMENTS_PER_TICK,
            anchor_table: DEFAULT_ANCHOR_TABLE.to_owned(),
            full_chain_check: false,
        }
    }
}

/// AUTO-27: verifies the live audit chain and stores a signed anchor.
pub struct AuditChainAnchorWorker {
    pool: PgPool,
    source: Option<Arc<dyn AuditChainSource>>,
    signer: Option<Arc<dyn AnchorSigner>>,
    config: AuditChainAnchorConfig,
    table: String,
    worm: Option<Arc<dyn WormAnchorPublisher>>,
}

impl AuditChainAnchorWorker {
    /// Also publish every new anchor to an external WORM target (E-SEC-08).
    #[must_use]
    pub fn with_worm_publisher(mut self, publisher: Option<Arc<dyn WormAnchorPublisher>>) -> Self {
        self.worm = publisher;
        self
    }

    pub fn new(
        pool: PgPool,
        audit_pool: Option<PgPool>,
        signer: Option<Arc<dyn AnchorSigner>>,
        config: AuditChainAnchorConfig,
    ) -> Self {
        let source = audit_pool
            .map(|pool| Arc::new(PgAuditChainSource::new(pool)) as Arc<dyn AuditChainSource>);
        let table = config.anchor_table.clone();
        Self {
            pool,
            source,
            signer,
            config,
            table,
            worm: None,
        }
    }

    /// Constructor with an explicit source (tests and custom audit drivers).
    pub fn with_source(
        pool: PgPool,
        source: Arc<dyn AuditChainSource>,
        signer: Option<Arc<dyn AnchorSigner>>,
        config: AuditChainAnchorConfig,
    ) -> Result<Self, WorkerError> {
        validate_anchor_table(&config.anchor_table)?;
        let table = config.anchor_table.clone();
        Ok(Self {
            pool,
            source: Some(source),
            signer,
            config,
            table,
            worm: None,
        })
    }

    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        validate_anchor_table(&self.table)?;
        let Some(source) = self.source.as_ref() else {
            return Ok(0);
        };
        let Some(signer) = self.signer.as_ref() else {
            return Err(WorkerError::Failed(
                "AuditChainAnchorWorker: anchor signer is not configured".to_owned(),
            ));
        };
        let now = Utc::now();
        let anchor = self.latest_anchor().await?;
        if let Some(anchor) = &anchor {
            let message = anchor_message(AnchorMessageInput {
                last_seq_no: &anchor.last_seq_no.to_string(),
                last_row_hash: &anchor.last_row_hash,
                rows_verified_total: &anchor.rows_verified_total.to_string(),
            });
            if !signer
                .verify_signature(&message, &anchor.signature, &anchor.key_id)
                .await?
            {
                self.raise(
                    "audit.anchor_invalid",
                    &format!(
                        "The latest audit-chain anchor (sequence {}, id {}) does not verify under key {}: \
                         the anchor row was edited or forged.",
                        anchor.last_seq_no, anchor.id, anchor.key_id
                    ),
                    now.naive_utc(),
                )
                .await?;
                return Ok(0);
            }
            let current = source.row_hash_at(anchor.last_seq_no).await?;
            if current.as_deref() != Some(anchor.last_row_hash.as_str()) {
                let notes = match current {
                    None => format!(
                        "The audit database no longer holds row {}, which was verified and anchored \
                         (anchor {}): its tail was truncated.",
                        anchor.last_seq_no, anchor.id
                    ),
                    Some(_) => format!(
                        "Audit row {} no longer has the hash that was anchored (anchor {}): the \
                         audited past was rewritten.",
                        anchor.last_seq_no, anchor.id
                    ),
                };
                self.raise("audit.chain_rewritten", &notes, now.naive_utc())
                    .await?;
                return Ok(0);
            }
        } else if self.config.full_chain_check {
            if let Some(broken) = source.first_broken_row().await? {
                self.raise(
                    "audit.chain_broken",
                    &format!(
                        "The audit hash chain is broken at row id {broken}; the full-chain pre-check \
                         found a link that does not chain."
                    ),
                    now.naive_utc(),
                )
                .await?;
                return Ok(0);
            }
        }

        let mut after_seq_no = anchor.as_ref().map(|anchor| anchor.last_seq_no);
        let mut previous_hash = anchor
            .as_ref()
            .map(|anchor| anchor.last_row_hash.clone())
            .unwrap_or_else(|| GENESIS_HASH.to_owned());
        let mut verified_this_run = 0_u64;
        for _ in 0..self.config.max_segments_per_tick.max(1) {
            let result = source
                .verify_chain_segment(
                    after_seq_no,
                    &previous_hash,
                    self.config.segment_rows.max(1),
                )
                .await?;
            if !result.valid {
                // Cross-check with the shared pg-db helper; it only runs on an incident, so the
                // normal tick stays bounded by the segment size.
                let first_broken = match source.first_broken_row().await {
                    Ok(Some(id)) => Some(id),
                    _ => result.first_broken_id,
                };
                self.raise(
                    "audit.chain_broken",
                    &format!(
                        "The audit hash chain is broken at row id {}, after {} verified row(s) since \
                         the last anchor. The audit database was modified outside the append path.",
                        first_broken
                            .map(|id| id.to_string())
                            .unwrap_or_else(|| "unknown".to_owned()),
                        verified_this_run + result.verified_count
                    ),
                    now.naive_utc(),
                )
                .await?;
                if result.verified_count > 0 {
                    if let (Some(last_seq_no), Some(last_row_hash)) =
                        (result.last_seq_no, result.last_row_hash.as_deref())
                    {
                        self.store_anchor(
                            last_seq_no,
                            last_row_hash,
                            verified_this_run + result.verified_count,
                            anchor.as_ref(),
                            now.naive_utc(),
                            false,
                        )
                        .await?;
                    }
                }
                return Ok(verified_this_run + result.verified_count);
            }
            let (Some(last_seq_no), Some(last_row_hash)) =
                (result.last_seq_no, result.last_row_hash)
            else {
                break;
            };
            if result.verified_count == 0 {
                break;
            }
            verified_this_run += result.verified_count;
            after_seq_no = Some(last_seq_no);
            previous_hash = last_row_hash.clone();
            if result.verified_count < u64::try_from(self.config.segment_rows.max(1)).unwrap_or(0) {
                break;
            }
        }
        if verified_this_run > 0 {
            if let Some(after_seq_no) = after_seq_no {
                self.store_anchor(
                    after_seq_no,
                    &previous_hash,
                    verified_this_run,
                    anchor.as_ref(),
                    now.naive_utc(),
                    true,
                )
                .await?;
            }
        }
        Ok(verified_this_run)
    }

    async fn latest_anchor(&self) -> Result<Option<AnchorRow>, WorkerError> {
        let sql = format!(
            "SELECT id::text AS id, last_seq_no::text AS last_seq_text, last_row_hash,
                    rows_verified_total::text AS rows_verified_total, key_id, signature
               FROM {} ORDER BY last_seq_no DESC LIMIT 1",
            self.table
        );
        let row = sqlx::query(AssertSqlSafe(sql.as_str()))
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        let Some(row) = row else {
            return Ok(None);
        };
        let id: String = row
            .try_get("id")
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        let last_seq_text: String = row
            .try_get("last_seq_text")
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        let rows_verified_total: String = row
            .try_get("rows_verified_total")
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        let last_row_hash: String = row
            .try_get("last_row_hash")
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        let key_id: String = row
            .try_get("key_id")
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        let signature: String = row
            .try_get("signature")
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        Ok(Some(AnchorRow {
            id: Uuid::parse_str(&id)
                .map_err(|_| WorkerError::Failed("audit anchor id is not a UUID".to_owned()))?,
            last_seq_no: last_seq_text.parse::<i64>().map_err(|_| {
                WorkerError::Failed("audit anchor sequence is not a number".to_owned())
            })?,
            last_row_hash: last_row_hash.trim().to_owned(),
            rows_verified_total: rows_verified_total.parse::<i64>().map_err(|_| {
                WorkerError::Failed("audit anchor total is not a number".to_owned())
            })?,
            key_id,
            signature: signature.trim().to_owned(),
        }))
    }

    async fn store_anchor(
        &self,
        last_seq_no: i64,
        last_row_hash: &str,
        rows_this_run: u64,
        previous: Option<&AnchorRow>,
        now: NaiveDateTime,
        clean: bool,
    ) -> Result<(), WorkerError> {
        let total = i64::try_from(rows_this_run)
            .unwrap_or(i64::MAX)
            .saturating_add(previous.map_or(0, |anchor| anchor.rows_verified_total));
        let message = anchor_message(AnchorMessageInput {
            last_seq_no: &last_seq_no.to_string(),
            last_row_hash,
            rows_verified_total: &total.to_string(),
        });
        let Some(signer) = self.signer.as_ref() else {
            return Err(WorkerError::Failed(
                "AuditChainAnchorWorker: anchor signer is not configured".to_owned(),
            ));
        };
        let signature = signer.sign(&message, &self.config.key_id).await?;
        let sql = format!(
            "INSERT INTO {} (id, created_at, last_seq_no, last_row_hash, rows_verified_total,
                             rows_verified_this_run, key_id, signature)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (last_seq_no) DO NOTHING RETURNING id::text",
            self.table
        );
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        let inserted: Option<String> = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
            .bind(Uuid::now_v7())
            .bind(now)
            .bind(last_seq_no)
            .bind(last_row_hash)
            .bind(total)
            .bind(i32::try_from(rows_this_run).unwrap_or(i32::MAX))
            .bind(&self.config.key_id)
            .bind(&signature)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        if inserted.is_none() {
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
            return Ok(());
        }
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "AUDIT_CHAIN_ANCHORED",
                "AUDIT_CHAIN",
                &last_seq_no.to_string(),
                json!({ "previousSeqNo": previous.map(|anchor| anchor.last_seq_no) }),
                json!({
                    "lastSeqNo": last_seq_no,
                    "lastRowHash": last_row_hash,
                    "rowsVerifiedThisRun": rows_this_run,
                    "rowsVerifiedTotal": total,
                    "keyId": self.config.key_id,
                    "clean": clean,
                }),
            ),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("audit anchor: {error}")))?;
        if let Some(publisher) = self.worm.as_ref() {
            let seq_from = previous.map_or(1, |anchor| anchor.last_seq_no.saturating_add(1));
            let payload = build_worm_anchor_payload(
                seq_from,
                last_seq_no,
                last_row_hash,
                &signature,
                now.and_utc(),
                publisher.retention_days(),
            )?;
            if let Err(error) = publisher.publish(&payload).await {
                let subject = match error {
                    WormPublishError::Conflict(_) => "audit.anchor_worm_conflict",
                    WormPublishError::Unavailable(_) => "audit.anchor_worm_publish_failed",
                };
                let notes = format!(
                    "The audit anchor at sequence {last_seq_no} was stored but could not be \
                     published to the external WORM target: {error}"
                );
                self.raise(subject, &notes, now).await?;
                return Err(WorkerError::Failed(format!(
                    "AuditChainAnchorWorker: WORM publish failed: {}",
                    sanitize_error_message(&error.to_string())
                )));
            }
        }
        Ok(())
    }

    async fn raise(
        &self,
        subject: &str,
        notes: &str,
        now: NaiveDateTime,
    ) -> Result<(), WorkerError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("audit anchor case: {error}")))?;
        raise_keyed_case(
            &mut tx,
            &KeyedCaseInput {
                kind: CaseKind::ManualReview,
                priority: MonitorPriority::P1,
                subject_key: subject,
                attempt_id: None,
                reconciliation_item_id: None,
                notes,
                sla_hours: 4,
                now,
                dedupe_on_attempt: false,
                title: None,
            },
        )
        .await?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("audit anchor case: {error}")))?;
        error!(subject, notes = %sanitize_error_message(notes), "AuditChainAnchorWorker: incident");
        Ok(())
    }
}

/// `^[a-z_][a-z0-9_]{0,62}$` without a regex dependency.
pub fn validate_anchor_table(table: &str) -> Result<(), WorkerError> {
    let mut bytes = table.bytes();
    let first = bytes.next();
    let valid_first = matches!(first, Some(byte) if byte == b'_' || byte.is_ascii_lowercase());
    let valid_rest =
        bytes.all(|byte| byte == b'_' || byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if valid_first && valid_rest && table.len() <= 63 && !table.is_empty() {
        Ok(())
    } else {
        Err(WorkerError::Failed(format!(
            "invalid anchor table name: {table}"
        )))
    }
}

#[async_trait]
impl Worker for AuditChainAnchorWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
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
        let verified = self.tick_once().await?;
        if verified == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(verified))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn the_anchor_message_is_versioned_and_positional() {
        assert_eq!(
            anchor_message(AnchorMessageInput {
                last_seq_no: "42",
                last_row_hash: "abc",
                rows_verified_total: "100",
            }),
            "audit-anchor/v1|42|abc|100"
        );
    }

    #[test]
    fn the_genesis_hash_is_sixty_four_zeroes() {
        assert_eq!(GENESIS_HASH.len(), 64);
        assert!(GENESIS_HASH.chars().all(|character| character == '0'));
    }

    #[test]
    fn the_row_hash_uses_the_database_text_form() {
        let created = NaiveDate::from_ymd_opt(2026, 11, 28)
            .expect("date")
            .and_hms_milli_opt(12, 34, 56, 789)
            .expect("time");
        let hash = compute_audit_row_hash(
            GENESIS_HASH,
            "018f0000-0000-7000-8000-000000000001",
            created,
            "018f0000-0000-7000-8000-000000000002",
            "MERCHANT_UPDATED",
            "MERCHANT",
            "m-1",
            "{\"a\": 1}",
            "{}",
        );
        assert_eq!(hash.len(), 64);
        let canonical = format!(
            "{GENESIS_HASH}|018f0000-0000-7000-8000-000000000001|2026-11-28T12:34:56.789Z|\
             018f0000-0000-7000-8000-000000000002|MERCHANT_UPDATED|MERCHANT|m-1|{{\"a\": 1}}|{{}}"
        );
        assert_eq!(hash, pg_crypto::sha256_hex(canonical.as_bytes()));
    }

    #[test]
    fn anchor_table_names_are_strict() {
        assert!(validate_anchor_table("audit_chain_anchors").is_ok());
        assert!(validate_anchor_table("_private_1").is_ok());
        for invalid in [
            "",
            "Audit",
            "1abc",
            "audit-anchors",
            "audit;drop",
            &"a".repeat(64),
        ] {
            assert!(validate_anchor_table(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn the_worm_payload_carries_the_anchor_signature_and_retention() {
        let at = DateTime::parse_from_rfc3339("2026-12-02T00:00:00Z")
            .expect("ts")
            .with_timezone(&Utc);
        let payload = build_worm_anchor_payload(11, 20, "ab", "sig-hex", at, 10).expect("payload");
        assert_eq!(
            payload.object_key,
            "audit-anchors/audit/2026-12-02/11-20.json"
        );
        assert_eq!(payload.lock_mode, "COMPLIANCE");
        assert!(payload.retain_until_iso.starts_with("2026-12-12"));
        let body: serde_json::Value = serde_json::from_slice(&payload.body_json).expect("json");
        assert_eq!(body["anchor_hmac_hex"], "sig-hex");
        let sidecar: serde_json::Value =
            serde_json::from_slice(&worm_retention_sidecar(&payload)).expect("sidecar");
        assert_eq!(sidecar["contentSha256"], payload.content_sha256_hex);
    }

    #[tokio::test]
    async fn the_blob_store_publisher_never_overwrites_a_different_object() {
        let dir = std::env::temp_dir().join(format!("worm-anchor-{}", Uuid::now_v7()));
        let store = pg_objstore::FsBlobStore::new(&dir).await.expect("store");
        let publisher = BlobStoreWormPublisher::new(Arc::new(store), 30);
        let at = Utc::now();
        let first = build_worm_anchor_payload(1, 5, "aa", "s1", at, 30).expect("payload");
        publisher.publish(&first).await.expect("first publish");
        publisher
            .publish(&first)
            .await
            .expect("identical re-publish");
        let mut forged = first.clone();
        forged.body_json = b"{}".to_vec();
        assert!(matches!(
            publisher.publish(&forged).await,
            Err(WormPublishError::Conflict(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn an_unavailable_publisher_fails_instead_of_skipping() {
        let publisher = UnavailableWormPublisher::new("no object storage", 1);
        let payload = build_worm_anchor_payload(1, 1, "aa", "s", Utc::now(), 1).expect("payload");
        assert!(matches!(
            publisher.publish(&payload).await,
            Err(WormPublishError::Unavailable(_))
        ));
    }

    #[test]
    fn the_defaults_match_the_typescript_worker() {
        let config = AuditChainAnchorConfig::default();
        assert_eq!(config.interval_ms, 24 * 60 * 60 * 1_000);
        assert_eq!(config.key_id, "audit-anchor-v1");
        assert_eq!(config.segment_rows, 5_000);
        assert_eq!(config.max_segments_per_tick, 40);
        assert_eq!(config.anchor_table, "audit_chain_anchors");
        assert!(!config.full_chain_check);
    }
}
