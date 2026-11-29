//! KYB document content port: reads the shared object vault and keeps the object verdict in step.
//!
//! Port of `objectStorageSdk.workerClient.readForScan` and `applyScanVerdict`
//! (`core-back/lib/objectStorageSdk/index.ts:743-812`). `KybScanWorker` only sees the bytes; the
//! storage control plane lives in the core database, which is why this adapter is in the binary.
//!
//! The object row is found from the claimed `kyb_documents.storage_object_id`. A legacy document
//! without one falls back to a `storage_objects` row with the same `storage_key` in the
//! `KYB_DOCUMENTS` namespace (the pre-v36 `content_ciphertext` column was dropped by schema 36;
//! there is no byte source left for those rows, so they fail closed with the same "no shared
//! object-storage content" message as the TypeScript worker).
//!
//! Guard rules reproduced exactly:
//!
//! - `readForScan`: `STORAGE_OBJECT_NOT_FOUND`, `STORAGE_OBJECT_GC_IN_PROGRESS`, `PURGED`;
//! - `applyScanVerdict` CLEAN: refuse `QUARANTINE_REJECTED`, update only an unclaimed row, then
//!   `promote` it (a domain lock is required, retention is stamped once at first activation);
//! - `applyScanVerdict` INFECTED: release every active domain lock with `AV_INFECTED:<signature>`,
//!   set `QUARANTINE_REJECTED`/`INFECTED`, and give the quarantine 24 hours before GC.
//!
//! No key, DEK, ciphertext or document byte is logged.

#![forbid(unsafe_code)]

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use pg_objstore::{
    decrypt_pgos1, BlobStore, BucketTier, KekKeyring, ObjectCryptoMetadata, StorageNamespace,
};
use sqlx::{PgPool, Row};
use tracing::warn;
use uuid::Uuid;

use pg_workers::compliance_workers::{KybContentSource, ScanObjectVerdict, ScanVerdict};
use pg_workers::runtime::WorkerError;

/// The read projection of one vault row.
#[derive(Debug, Clone)]
pub struct StorageObjectRow {
    pub id: Uuid,
    pub bucket: String,
    pub namespace: String,
    pub storage_key: String,
    pub status: String,
    pub gc_claim_token: Option<Uuid>,
    pub sha256_hex: String,
    pub byte_size: i64,
    pub chunk_size_bytes: i32,
    pub chunk_count: i32,
    pub kek_key_version: i32,
    pub wrapped_dek: Vec<u8>,
    pub dek_nonce: Vec<u8>,
    pub stream_nonce_prefix: Vec<u8>,
}

fn column<T>(row: &sqlx::postgres::PgRow, name: &str) -> Result<T, WorkerError>
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get(name)
        .map_err(|error| WorkerError::Failed(format!("kyb storage object: {error}")))
}

impl StorageObjectRow {
    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, WorkerError> {
        Ok(Self {
            id: column(row, "id")?,
            bucket: column(row, "bucket")?,
            namespace: column(row, "namespace")?,
            storage_key: column(row, "storage_key")?,
            status: column(row, "status")?,
            gc_claim_token: column(row, "gc_claim_token")?,
            sha256_hex: column(row, "sha256_hex")?,
            byte_size: column(row, "byte_size")?,
            chunk_size_bytes: column(row, "chunk_size_bytes")?,
            chunk_count: column(row, "chunk_count")?,
            kek_key_version: column(row, "kek_key_version")?,
            wrapped_dek: column(row, "wrapped_dek")?,
            dek_nonce: column(row, "dek_nonce")?,
            stream_nonce_prefix: column(row, "stream_nonce_prefix")?,
        })
    }
}

const OBJECT_COLUMNS: &str =
    "id, bucket::text AS bucket, namespace::text AS namespace, storage_key, \
     status::text AS status, gc_claim_token, sha256_hex, byte_size, chunk_size_bytes, chunk_count, \
     kek_key_version, wrapped_dek, dek_nonce, stream_nonce_prefix";

fn base64(bytes: &[u8]) -> String {
    pg_crypto::encode_output(bytes, pg_crypto::OutputEncoding::Base64)
}

fn decrypt(
    row: &StorageObjectRow,
    keyring: &KekKeyring,
    stream: &[u8],
) -> Result<Vec<u8>, WorkerError> {
    let metadata = ObjectCryptoMetadata {
        kek_version: u32::try_from(row.kek_key_version)
            .map_err(|_| WorkerError::Failed("kyb storage object: bad KEK version".to_owned()))?,
        wrapped_dek: base64(&row.wrapped_dek),
        dek_nonce: base64(&row.dek_nonce),
        stream_prefix: base64(&row.stream_nonce_prefix),
        chunk_size: u64::try_from(row.chunk_size_bytes)
            .map_err(|_| WorkerError::Failed("kyb storage object: bad chunk size".to_owned()))?,
        chunk_count: u64::try_from(row.chunk_count)
            .map_err(|_| WorkerError::Failed("kyb storage object: bad chunk count".to_owned()))?,
        plaintext_sha256: row.sha256_hex.clone(),
        plaintext_size: u64::try_from(row.byte_size)
            .map_err(|_| WorkerError::Failed("kyb storage object: bad byte size".to_owned()))?,
    };
    let plaintext = decrypt_pgos1(row.id, stream, keyring, &metadata).map_err(|error| {
        // The error is an envelope failure, never the bytes.
        WorkerError::Failed(format!("kyb storage object decrypt: {error}"))
    })?;
    Ok(plaintext)
}

/// The vault-backed [`KybContentSource`].
pub struct ObjectStorageKybContentSource {
    pool: PgPool,
    store: Arc<dyn BlobStore>,
    keyring: Arc<KekKeyring>,
}

impl ObjectStorageKybContentSource {
    #[must_use]
    pub fn new(pool: PgPool, store: Arc<dyn BlobStore>, keyring: Arc<KekKeyring>) -> Self {
        Self {
            pool,
            store,
            keyring,
        }
    }

    async fn object_for(&self, object_id: Uuid) -> Result<StorageObjectRow, WorkerError> {
        let sql =
            format!("SELECT {OBJECT_COLUMNS} FROM storage_objects WHERE id = $1::uuid LIMIT 1");
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(object_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb storage object: {error}")))?
            .ok_or_else(|| WorkerError::Failed("STORAGE_OBJECT_NOT_FOUND".to_owned()))?;
        StorageObjectRow::from_row(&row)
    }

    async fn legacy_object_for(&self, document_id: Uuid) -> Result<Option<Uuid>, WorkerError> {
        // A pre-v36 document kept the storage key only; the object row may still exist.
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT o.id FROM kyb_documents d \
               JOIN storage_objects o ON o.storage_key = d.storage_key \
                                      AND o.namespace = 'KYB_DOCUMENTS'::\"StorageNamespace\" \
              WHERE d.id = $1::uuid AND d.storage_object_id IS NULL \
              ORDER BY o.created_at DESC LIMIT 1",
        )
        .bind(document_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb storage object: {error}")))?;
        Ok(found)
    }

    /// The bytes of a legacy document (no `storage_object_id`), by its shared storage key.
    pub async fn read_document(&self, document_id: Uuid) -> Result<Vec<u8>, WorkerError> {
        match self.legacy_object_for(document_id).await? {
            Some(object_id) => self.read_object(object_id).await,
            None => Err(WorkerError::Failed(
                "the document has no shared object-storage content to scan".to_owned(),
            )),
        }
    }

    /// The bytes of an object, after the read guards of `readForScan`.
    pub async fn read_object(&self, object_id: Uuid) -> Result<Vec<u8>, WorkerError> {
        let row = self.object_for(object_id).await?;
        if row.gc_claim_token.is_some() {
            return Err(WorkerError::Failed(
                "STORAGE_OBJECT_GC_IN_PROGRESS".to_owned(),
            ));
        }
        if row.status == "PURGED" {
            return Err(WorkerError::Failed("STORAGE_OBJECT_PURGED".to_owned()));
        }
        let bucket = BucketTier::parse(&row.bucket)
            .ok_or_else(|| WorkerError::Failed("kyb storage object: invalid bucket".to_owned()))?;
        let stream = self
            .store
            .read_bytes(bucket, &row.storage_key)
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb storage object read: {error}")))?;
        decrypt(&row, &self.keyring, &stream)
    }

    /// `promoteInTx`: activate a scanned clean object, but never without a domain lock and never
    /// past the namespace retention stamp (stamped once at first activation).
    async fn promote(
        &self,
        conn: &mut sqlx::PgConnection,
        object_id: Uuid,
    ) -> Result<(), WorkerError> {
        let row = sqlx::query(
            "SELECT o.status::text AS status, o.namespace::text AS namespace,
                    o.activated_at, o.retain_until,
                    (SELECT count(*)::bigint FROM storage_object_locks l
                      WHERE l.object_id = o.id AND l.released_at IS NULL) AS active_locks,
                    COALESCE((SELECT max(l.retention_floor_until) FROM storage_object_locks l
                               WHERE l.object_id = o.id AND l.released_at IS NULL), o.retain_until) AS max_retain
               FROM storage_objects o WHERE o.id = $1::uuid",
        )
        .bind(object_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb storage promote: {error}")))?;
        let Some(row) = row else {
            return Ok(());
        };
        let status: String = row
            .try_get("status")
            .map_err(|error| WorkerError::Failed(format!("kyb storage promote: {error}")))?;
        if status == "PURGED" || status == "QUARANTINE_REJECTED" {
            return Ok(());
        }
        let namespace: String = row
            .try_get("namespace")
            .map_err(|error| WorkerError::Failed(format!("kyb storage promote: {error}")))?;
        let active_locks: i64 = row
            .try_get("active_locks")
            .map_err(|error| WorkerError::Failed(format!("kyb storage promote: {error}")))?;
        if active_locks == 0 {
            // `STORAGE_OBJECT_HOLDER_REQUIRED`: never activate an object no domain record owns.
            return Ok(());
        }
        let activated_at: Option<DateTime<Utc>> = row.try_get("activated_at").ok();
        let retain_until: Option<DateTime<Utc>> = row.try_get("retain_until").ok();
        let max_retain: Option<DateTime<Utc>> = row.try_get("max_retain").ok();
        let retention_days = StorageNamespace::all()
            .into_iter()
            .find(|candidate| candidate.as_str() == namespace)
            .map(|namespace| namespace.policy().default_retention_days);
        let Some(retention_days) = retention_days else {
            warn!(
                object_id = %object_id,
                "kyb storage promote: unknown namespace, retention not stamped"
            );
            return Ok(());
        };
        let now = Utc::now();
        let default_retain = if activated_at.is_some() {
            retain_until
        } else {
            Some(now + Duration::days(retention_days.max(0)))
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
        sqlx::query(
            "UPDATE storage_objects
                SET status = 'ACTIVE'::\"StorageObjectStatus\", activated_at = $2,
                    retain_until = $3, gc_eligible_at = NULL
              WHERE id = $1::uuid AND gc_claim_token IS NULL
                AND status <> 'QUARANTINE_REJECTED'::\"StorageObjectStatus\"",
        )
        .bind(object_id)
        .bind(activated_at.unwrap_or(now))
        .bind(retain)
        .execute(&mut *conn)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb storage promote: {error}")))?;
        Ok(())
    }
}

#[async_trait]
impl KybContentSource for ObjectStorageKybContentSource {
    async fn read_for_scan(&self, object_id: Uuid) -> Result<Vec<u8>, WorkerError> {
        self.read_object(object_id).await
    }

    async fn apply_scan_verdict(
        &self,
        object_id: Uuid,
        verdict: ScanObjectVerdict,
        signature: Option<&str>,
    ) -> Result<(), WorkerError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))?;
        let row = sqlx::query(
            "SELECT status::text AS status, gc_claim_token FROM storage_objects
              WHERE id = $1::uuid FOR UPDATE",
        )
        .bind(object_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))?
        .ok_or_else(|| WorkerError::Failed("STORAGE_OBJECT_NOT_FOUND".to_owned()))?;
        let status: String = row
            .try_get("status")
            .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))?;
        let claimed: Option<Uuid> = row
            .try_get("gc_claim_token")
            .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))?;
        if claimed.is_some() {
            return Err(WorkerError::Failed(
                "STORAGE_OBJECT_GC_IN_PROGRESS".to_owned(),
            ));
        }
        if status == "PURGED" {
            return Err(WorkerError::Failed("STORAGE_OBJECT_PURGED".to_owned()));
        }
        match verdict {
            ScanVerdict::Clean => {
                if status == "QUARANTINE_REJECTED" {
                    return Err(WorkerError::Failed("QUARANTINE_REJECTED".to_owned()));
                }
                let updated = sqlx::query(
                    "UPDATE storage_objects
                        SET av_scan_status = 'CLEAN'::\"StorageAvScanStatus\", av_scanned_at = now(),
                            av_signature = NULL
                      WHERE id = $1::uuid AND gc_claim_token IS NULL",
                )
                .bind(object_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))?
                .rows_affected();
                if updated != 1 {
                    return Err(WorkerError::Failed(
                        "STORAGE_OBJECT_GC_IN_PROGRESS".to_owned(),
                    ));
                }
                self.promote(&mut tx, object_id).await?;
            }
            ScanVerdict::Infected => {
                if status == "QUARANTINE_REJECTED" {
                    tx.commit().await.map_err(|error| {
                        WorkerError::Failed(format!("kyb storage verdict: {error}"))
                    })?;
                    return Ok(());
                }
                let signature = signature.unwrap_or("MALWARE");
                sqlx::query(
                    "UPDATE storage_object_locks
                        SET released_at = now(), released_by_actor_id = 'av-scan-worker',
                            release_reason = $2
                      WHERE object_id = $1::uuid AND released_at IS NULL",
                )
                .bind(object_id)
                .bind(format!("AV_INFECTED:{signature}"))
                .execute(&mut *tx)
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))?;
                let staging_expires = Utc::now() + Duration::hours(24);
                let updated = sqlx::query(
                    "UPDATE storage_objects
                        SET status = 'QUARANTINE_REJECTED'::\"StorageObjectStatus\",
                            av_scan_status = 'INFECTED'::\"StorageAvScanStatus\",
                            av_scanned_at = now(), av_signature = $2, staging_expires_at = $3
                      WHERE id = $1::uuid AND gc_claim_token IS NULL",
                )
                .bind(object_id)
                .bind(signature)
                .bind(staging_expires)
                .execute(&mut *tx)
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))?
                .rows_affected();
                if updated != 1 {
                    return Err(WorkerError::Failed(
                        "STORAGE_OBJECT_GC_IN_PROGRESS".to_owned(),
                    ));
                }
            }
        }
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb storage verdict: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_objstore::{seal_pgos1, KekKeyring};

    fn keyring() -> KekKeyring {
        KekKeyring::parse(&format!("v1:{}", "11".repeat(32)), None).expect("keyring")
    }

    fn row(_stream: &[u8], metadata: &ObjectCryptoMetadata) -> StorageObjectRow {
        StorageObjectRow {
            id: Uuid::from_u128(7),
            bucket: "HOT".to_owned(),
            namespace: "KYB_DOCUMENTS".to_owned(),
            storage_key: "kyb/m/doc".to_owned(),
            status: "ACTIVE".to_owned(),
            gc_claim_token: None,
            sha256_hex: metadata.plaintext_sha256.clone(),
            byte_size: i64::try_from(metadata.plaintext_size).expect("size"),
            chunk_size_bytes: i32::try_from(metadata.chunk_size).expect("chunk"),
            chunk_count: i32::try_from(metadata.chunk_count).expect("count"),
            kek_key_version: i32::try_from(metadata.kek_version).expect("version"),
            wrapped_dek: pg_crypto::decode_base64_strict(&metadata.wrapped_dek).expect("dek"),
            dek_nonce: pg_crypto::decode_base64_strict(&metadata.dek_nonce).expect("nonce"),
            stream_nonce_prefix: pg_crypto::decode_base64_strict(&metadata.stream_prefix)
                .expect("prefix"),
        }
    }

    #[test]
    fn an_object_with_the_wrong_sha_is_refused() {
        let keyring = keyring();
        let (stream, metadata) =
            seal_pgos1(Uuid::from_u128(7), b"document bytes", &keyring, None).expect("seal");
        let mut broken = row(&stream, &metadata);
        broken.sha256_hex = "00".repeat(32);
        assert!(decrypt(&broken, &keyring, &stream).is_err());
    }

    #[test]
    fn a_sealed_document_decrypts_to_its_bytes() {
        let keyring = keyring();
        let (stream, metadata) =
            seal_pgos1(Uuid::from_u128(7), b"document bytes", &keyring, None).expect("seal");
        let object = row(&stream, &metadata);
        assert_eq!(
            decrypt(&object, &keyring, &stream).expect("open"),
            b"document bytes"
        );
    }

    #[test]
    fn a_payload_sealed_under_another_key_is_refused() {
        let keyring = keyring();
        let (stream, metadata) =
            seal_pgos1(Uuid::from_u128(7), b"#! /bin/sh\necho hi", &keyring, None).expect("seal");
        let object = row(&stream, &metadata);
        let other =
            KekKeyring::parse(&format!("v1:{}", "22".repeat(32)), None).expect("other keyring");
        assert!(decrypt(&object, &other, &stream).is_err());
    }
}
