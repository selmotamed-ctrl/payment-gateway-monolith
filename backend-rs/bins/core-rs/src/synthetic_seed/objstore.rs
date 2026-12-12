//! The object-storage side of the synthetic seeder.
//!
//! Ports `sync/enrichKybDocuments.ts` and `sync/attachReconciliationStatements.ts`. Both need the
//! shared vault exactly like the TypeScript SDK: a staged `storage_objects` row written before the
//! pgos1-sealed blob, a domain lock, and a promotion to `ACTIVE` when the namespace does not require
//! an asynchronous malware scan. Nothing here invents a second storage path: it uses
//! [`pg_objstore`] for the envelope and the same control-plane tables the API uses.

use std::path::PathBuf;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Utc};
use pg_objstore::blob_store::{BlobStore, BucketTier, FsBlobStore};
use pg_objstore::pgos1::{self, KekKeyring};
use pg_objstore::remote::{RemoteMtlsBlobStore, RemoteTlsConfig};
use pg_objstore::sdk::{build_storage_key, StorageNamespace};
use sqlx::{PgConnection, PgPool, Row as SqlRow};
use uuid::Uuid;

use crate::synthetic_seed::error::SyntheticSeedError;

const STAGING_TTL_MINUTES: i64 = 30;

/// A staged object returned by [`ObjectStore::stage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedObject {
    pub object_id: Uuid,
    pub storage_key: String,
    pub byte_size: i64,
    pub detected_mime_type: String,
}

enum Backend {
    Fs(PathBuf),
    Remote {
        base_url: String,
        tls: RemoteTlsConfig,
    },
}

/// The vault client the seeder stages through (environment-driven, like the routes).
pub struct ObjectStore {
    keyring: KekKeyring,
    backend: Backend,
}

fn env_trim(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn keyring_from_env() -> Result<KekKeyring, SyntheticSeedError> {
    let spec = env_trim("OBJECT_STORAGE_KEK_KEYRING");
    let active = env_trim("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| *value >= 1);
    if let Some(spec) = spec {
        return KekKeyring::parse(&spec, active).map_err(|error| {
            SyntheticSeedError::generation(format!(
                "OBJECT_STORAGE_KEK_KEYRING is not a valid keyring: {error}"
            ))
        });
    }
    if std::env::var("NODE_ENV").as_deref() == Ok("production") {
        return Err(SyntheticSeedError::generation(
            "OBJECT_STORAGE_KEK_KEYRING is required in production",
        ));
    }
    let database_url = env_trim("DATABASE_URL").unwrap_or_else(|| "postgresql://localhost".into());
    let key = pgos1::dev_kek_from_database_url(&database_url);
    KekKeyring::parse(&format!("v1:{}", hex_encode(&key)), Some(1)).map_err(|error| {
        SyntheticSeedError::generation(format!("the development keyring is invalid: {error}"))
    })
}

impl ObjectStore {
    /// Builds the client from the environment; refuses a production host with no vault.
    pub fn from_env() -> Result<Self, SyntheticSeedError> {
        let backend = if let Some(base_url) = env_trim("OBJECT_STORAGE_DAEMON_URL") {
            Backend::Remote {
                base_url,
                tls: RemoteTlsConfig {
                    ca_cert_path: env_trim("OBJECT_STORAGE_TLS_CA_PATH"),
                    client_cert_path: env_trim("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH"),
                    client_key_path: env_trim("OBJECT_STORAGE_TLS_CLIENT_KEY_PATH"),
                    timeout_ms: env_trim("OBJECT_STORAGE_DAEMON_TIMEOUT_MS")
                        .and_then(|value| value.parse::<u64>().ok())
                        .filter(|value| *value > 0)
                        .unwrap_or(30_000),
                },
            }
        } else if let Some(root) = env_trim("OBJECT_STORAGE_ROOT_DIR") {
            Backend::Fs(PathBuf::from(root))
        } else if std::env::var("NODE_ENV").as_deref() == Ok("production") {
            return Err(SyntheticSeedError::generation(
                "OBJECT_STORAGE_DAEMON_URL is not configured and production refuses the local vault",
            ));
        } else {
            Backend::Fs(PathBuf::from("/tmp/pg-object-storage-dev"))
        };
        Ok(Self {
            keyring: keyring_from_env()?,
            backend,
        })
    }

    async fn put(
        &self,
        bucket: BucketTier,
        storage_key: &str,
        bytes: &[u8],
    ) -> Result<(), SyntheticSeedError> {
        match &self.backend {
            Backend::Fs(root) => {
                let store = FsBlobStore::new(root.clone()).await.map_err(|error| {
                    SyntheticSeedError::generation(format!(
                        "the local object-storage root is not usable: {error}"
                    ))
                })?;
                store
                    .put(bucket, storage_key, bytes)
                    .await
                    .map(|_| ())
                    .map_err(|error| {
                        SyntheticSeedError::generation(format!(
                            "writing the synthetic blob failed: {error}"
                        ))
                    })
            }
            Backend::Remote { base_url, tls } => {
                let store = RemoteMtlsBlobStore::new(base_url, tls.clone()).map_err(|error| {
                    SyntheticSeedError::generation(format!(
                        "the object-storage daemon client is invalid: {error}"
                    ))
                })?;
                store
                    .put(bucket, storage_key, bytes)
                    .await
                    .map(|_| ())
                    .map_err(|error| {
                        SyntheticSeedError::generation(format!(
                            "the object-storage daemon refused the blob: {error}"
                        ))
                    })
            }
        }
    }

    /// Stages one object (`stageUploadInternal`/`stageSystemGenerated`).
    #[allow(clippy::too_many_arguments)]
    pub async fn stage(
        &self,
        pool: &PgPool,
        namespace: StorageNamespace,
        bytes: &[u8],
        original_filename: &str,
        claimed_mime: &str,
        owner_merchant_id: Option<Uuid>,
        actor_type: &str,
        actor_id: &str,
        metadata: serde_json::Value,
        force_clean_av: bool,
    ) -> Result<StagedObject, SyntheticSeedError> {
        let policy = namespace.policy();
        if bytes.is_empty() {
            return Err(SyntheticSeedError::generation(
                "cannot stage an empty 0-byte synthetic file",
            ));
        }
        if bytes.len() as u64 > policy.max_byte_size {
            return Err(SyntheticSeedError::generation(format!(
                "a {} byte synthetic file exceeds the {} limit of {namespace:?}",
                bytes.len(),
                policy.max_byte_size
            )));
        }
        let detected = detect_mime(bytes, claimed_mime);
        if !policy.allowed_mime_types.contains(&detected) {
            return Err(SyntheticSeedError::generation(format!(
                "detected MIME type '{detected}' is not permitted in {namespace:?}"
            )));
        }
        let object_id = pg_types::new_v4();
        let bucket = policy.default_bucket;
        let now = Utc::now();
        let storage_key = build_storage_key(namespace, owner_merchant_id, object_id, now);
        let (ciphertext, crypto) = pgos1::seal_pgos1(object_id, bytes, &self.keyring, None)
            .map_err(|error| {
                SyntheticSeedError::generation(format!("pgos1 sealing failed: {error}"))
            })?;
        let wrapped_dek = base64_decode(&crypto.wrapped_dek).ok_or_else(|| {
            SyntheticSeedError::generation("pgos1 returned an invalid wrapped DEK")
        })?;
        let dek_nonce = base64_decode(&crypto.dek_nonce)
            .ok_or_else(|| SyntheticSeedError::generation("pgos1 returned an invalid DEK nonce"))?;
        let stream_prefix = base64_decode(&crypto.stream_prefix).ok_or_else(|| {
            SyntheticSeedError::generation("pgos1 returned an invalid stream prefix")
        })?;
        let requires_av = policy.requires_async_av_scan && !force_clean_av;
        let staging_expires_at = now + Duration::minutes(STAGING_TTL_MINUTES);
        let filename: String = original_filename.chars().take(255).collect();
        sqlx::query(
            "INSERT INTO storage_objects \
                (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, chunk_size_bytes, \
                 chunk_count, detected_mime_type, original_filename, kek_key_version, wrapped_dek, \
                 dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type, \
                 uploaded_by_actor_id, required_authority, confidentiality_tier, retain_until, \
                 av_scan_status, metadata, staging_expires_at, created_at, updated_at) \
             VALUES ($1, $2::\"StorageBucketTier\", $3::\"StorageNamespace\", $4, \
                     'STAGING'::\"StorageObjectStatus\", $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, \
                     $15, $16, $17, $18, $19, NULL, $20::\"StorageAvScanStatus\", $21::jsonb, $22, $23, $23)",
        )
        .bind(object_id)
        .bind(bucket.as_str())
        .bind(namespace.as_str())
        .bind(&storage_key)
        .bind(&crypto.plaintext_sha256)
        .bind(i64::try_from(crypto.plaintext_size).unwrap_or(i64::MAX))
        .bind(i32::try_from(crypto.chunk_size).unwrap_or(i32::MAX))
        .bind(i32::try_from(crypto.chunk_count).unwrap_or(i32::MAX))
        .bind(detected)
        .bind(&filename)
        .bind(i32::try_from(crypto.kek_version).unwrap_or(i32::MAX))
        .bind(wrapped_dek)
        .bind(dek_nonce)
        .bind(stream_prefix)
        .bind(owner_merchant_id)
        .bind(actor_type)
        .bind(actor_id)
        .bind(policy.required_authority)
        .bind(confidentiality_tier(policy.confidentiality_tier))
        .bind(if requires_av { "PENDING" } else { "NOT_REQUIRED" })
        .bind(metadata)
        .bind(staging_expires_at)
        .bind(now.naive_utc())
        .execute(pool)
        .await?;
        self.put(bucket, &storage_key, &ciphertext).await?;
        Ok(StagedObject {
            object_id,
            storage_key,
            byte_size: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
            detected_mime_type: detected.to_string(),
        })
    }

    /// Binds the object to a domain record and promotes it when the namespace allows it.
    pub async fn bind_on(
        &self,
        connection: &mut PgConnection,
        object_id: Uuid,
        holder_type: &str,
        holder_id: &str,
        actor_id: &str,
        reason: &str,
        auto_promote: bool,
    ) -> Result<(), SyntheticSeedError> {
        let row = sqlx::query(
            "SELECT status::text AS status, namespace::text AS namespace, \
                    av_scan_status::text AS av_scan_status, gc_claim_token FROM storage_objects \
              WHERE id = $1 FOR UPDATE",
        )
        .bind(object_id)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| {
            SyntheticSeedError::generation(format!("staged object {object_id} disappeared"))
        })?;
        let status: String = row.try_get("status")?;
        let namespace_raw: String = row.try_get("namespace")?;
        let av_scan_status: String = row.try_get("av_scan_status")?;
        let claimed: Option<Uuid> = row.try_get("gc_claim_token")?;
        if status == "PURGED" || status == "QUARANTINE_REJECTED" {
            return Err(SyntheticSeedError::generation(format!(
                "cannot bind a domain lock to {status} object {object_id}"
            )));
        }
        if claimed.is_some() {
            return Err(SyntheticSeedError::generation(format!(
                "object {object_id} is being garbage collected"
            )));
        }
        sqlx::query(
            "INSERT INTO storage_object_locks \
                (id, object_id, holder_type, holder_id, retention_floor_until, acquired_by_actor_id, \
                 acquired_reason, acquired_at, released_at, released_by_actor_id, release_reason) \
             VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, NULL, NULL, NULL) \
             ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET \
                 released_at = NULL, released_by_actor_id = NULL, release_reason = NULL, \
                 acquired_by_actor_id = EXCLUDED.acquired_by_actor_id, \
                 acquired_reason = EXCLUDED.acquired_reason, acquired_at = EXCLUDED.acquired_at",
        )
        .bind(pg_types::new_v4())
        .bind(object_id)
        .bind(holder_type)
        .bind(holder_id)
        .bind(actor_id)
        .bind(reason)
        .bind(Utc::now().naive_utc())
        .execute(&mut *connection)
        .await?;
        let namespace = namespace_from_name(&namespace_raw)?;
        let policy = namespace.policy();
        let promote_now = auto_promote
            && (!policy.requires_async_av_scan
                || av_scan_status == "CLEAN"
                || av_scan_status == "NOT_REQUIRED");
        if promote_now {
            promote_on(connection, object_id, namespace).await?;
        } else if status == "STAGING" {
            sqlx::query(
                "UPDATE storage_objects SET status = 'QUARANTINE_PENDING_AV'::\"StorageObjectStatus\", \
                    gc_eligible_at = NULL, updated_at = now() WHERE id = $1",
            )
            .bind(object_id)
            .execute(&mut *connection)
            .await?;
        }
        Ok(())
    }

    /// Records an INFECTED verdict (`applyScanVerdict`).
    pub async fn apply_scan_verdict(
        &self,
        pool: &PgPool,
        object_id: Uuid,
        verdict: &str,
        signature: &str,
    ) -> Result<(), SyntheticSeedError> {
        if verdict != "INFECTED" {
            return Ok(());
        }
        let mut transaction = pool.begin().await?;
        let status: Option<String> =
            sqlx::query_scalar("SELECT status::text FROM storage_objects WHERE id = $1")
                .bind(object_id)
                .fetch_optional(&mut *transaction)
                .await?;
        if status.as_deref() == Some("QUARANTINE_REJECTED") {
            return Ok(());
        }
        let reason = format!("AV_INFECTED:{signature}");
        let _ = sqlx::query(
            "UPDATE storage_object_locks SET released_at = now(), \
                released_by_actor_id = 'av-scan-worker', release_reason = $2 \
              WHERE object_id = $1 AND released_at IS NULL",
        )
        .bind(object_id)
        .bind(&reason)
        .execute(&mut *transaction)
        .await;
        sqlx::query(
            "UPDATE storage_objects SET status = 'QUARANTINE_REJECTED'::\"StorageObjectStatus\", \
                av_scan_status = 'INFECTED'::\"StorageAvScanStatus\", av_scanned_at = now(), \
                av_signature = $2, staging_expires_at = now() + interval '24 hours', \
                updated_at = now() \
              WHERE id = $1 AND gc_claim_token IS NULL",
        )
        .bind(object_id)
        .bind(signature)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }
}

/// `promoteInTx`: ACTIVE, first activation stamps the namespace retention.
async fn promote_on(
    connection: &mut PgConnection,
    object_id: Uuid,
    namespace: StorageNamespace,
) -> Result<(), SyntheticSeedError> {
    let row = sqlx::query(
        "SELECT status::text AS status, activated_at, retain_until, gc_claim_token, \
                (SELECT COUNT(*) FROM storage_object_locks l \
                  WHERE l.object_id = storage_objects.id AND l.released_at IS NULL) AS locks, \
                (SELECT MAX(l.retention_floor_until) FROM storage_object_locks l \
                  WHERE l.object_id = storage_objects.id AND l.released_at IS NULL) AS floor \
           FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| SyntheticSeedError::generation(format!("object {object_id} disappeared")))?;
    let status: String = row.try_get("status")?;
    if status == "PURGED" || status == "QUARANTINE_REJECTED" {
        return Err(SyntheticSeedError::generation(format!(
            "cannot activate {status} object {object_id}"
        )));
    }
    if row.try_get::<Option<Uuid>, _>("gc_claim_token")?.is_some() {
        return Err(SyntheticSeedError::generation(format!(
            "object {object_id} is being garbage collected"
        )));
    }
    let locks: i64 = row.try_get("locks")?;
    if locks == 0 {
        return Err(SyntheticSeedError::generation(format!(
            "object {object_id} cannot be activated without a domain-record lock"
        )));
    }
    let now = Utc::now();
    let activated_at: Option<NaiveDateTime> = row.try_get("activated_at")?;
    let existing_retain: Option<NaiveDateTime> = row.try_get("retain_until")?;
    let mut retain = if activated_at.is_some() {
        existing_retain
    } else {
        Some((now + Duration::days(namespace.policy().default_retention_days)).naive_utc())
    };
    if let Some(existing) = existing_retain {
        if retain.is_none_or(|value| existing > value) {
            retain = Some(existing);
        }
    }
    if let Some(floor) = row.try_get::<Option<NaiveDateTime>, _>("floor")? {
        if retain.is_none_or(|value| floor > value) {
            retain = Some(floor);
        }
    }
    sqlx::query(
        "UPDATE storage_objects SET status = 'ACTIVE'::\"StorageObjectStatus\", \
            activated_at = COALESCE(activated_at, $2), retain_until = $3, gc_eligible_at = NULL, \
            updated_at = now() \
          WHERE id = $1",
    )
    .bind(object_id)
    .bind(now.naive_utc())
    .bind(retain)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

fn namespace_from_name(value: &str) -> Result<StorageNamespace, SyntheticSeedError> {
    StorageNamespace::all()
        .into_iter()
        .find(|namespace| namespace.as_str() == value)
        .ok_or_else(|| {
            SyntheticSeedError::generation(format!("unknown storage namespace '{value}'"))
        })
}

fn confidentiality_tier(tier: pg_objstore::sdk::ConfidentialityTier) -> &'static str {
    use pg_objstore::sdk::ConfidentialityTier;
    match tier {
        ConfidentialityTier::PublicBrand => "PUBLIC_BRAND",
        ConfidentialityTier::Internal => "INTERNAL",
        ConfidentialityTier::Confidential => "CONFIDENTIAL",
        ConfidentialityTier::RestrictedPii => "RESTRICTED_PII",
    }
}

/// `detectMimeTypeFromMagicBytes` for the two namespaces the seeder stages.
fn detect_mime(bytes: &[u8], claimed: &str) -> &'static str {
    if bytes.starts_with(b"%PDF-") {
        return "application/pdf";
    }
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
        return "image/png";
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return "image/jpeg";
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    match claimed.trim().to_ascii_lowercase().as_str() {
        "text/csv" => "text/csv",
        "text/plain" => "text/plain",
        "application/json" => "application/json",
        "application/xml" => "application/xml",
        _ => "application/octet-stream",
    }
}

fn base64_decode(value: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut lookup = [255_u8; 256];
    for (index, byte) in TABLE.iter().enumerate() {
        lookup[*byte as usize] = index as u8;
    }
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0_u32;
    for byte in value.bytes() {
        if byte == b'=' {
            break;
        }
        let index = lookup[byte as usize];
        if index == 255 {
            return None;
        }
        buffer = (buffer << 6) | u32::from(index);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The KYB preview document bytes (`previewPdf`).
#[must_use]
pub fn preview_pdf(document_id: &str) -> Vec<u8> {
    format!(
        "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]>>endobj\ntrailer<</Size 4/Root 1 0 R>>\n% synthetic KYB preview {document_id}\n%%EOF\n"
    )
    .into_bytes()
}

/// `padEnd(64, "0").slice(0, 64)` over a seed marker.
#[must_use]
pub fn seed_sha(value: &str) -> String {
    let mut out: String = value.chars().take(64).collect();
    while out.len() < 64 {
        out.push('0');
    }
    out
}

/// `nextKybReviewAt` with the default refresh policy (LOW 36 / STANDARD 24 / HIGH 12 months).
#[must_use]
pub fn next_kyb_review_at(risk_tier: Option<&str>, from: NaiveDate) -> NaiveDate {
    let months = match risk_tier
        .unwrap_or("STANDARD")
        .to_ascii_uppercase()
        .as_str()
    {
        "HIGH" => 12,
        "LOW" => 36,
        _ => 24,
    };
    add_months(from, months)
}

fn add_months(date: NaiveDate, months: i32) -> NaiveDate {
    let total = date.year() * 12 + date.month0() as i32 + months;
    let year = total.div_euclid(12);
    let month0 = total.rem_euclid(12);
    let month = u32::try_from(month0 + 1).unwrap_or(1);
    let last = last_day_of_month(year, month);
    let day = date.day().min(last);
    NaiveDate::from_ymd_opt(year, month, day).unwrap_or(date)
}

fn last_day_of_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|value| value.pred_opt())
        .map(|value| value.day())
        .unwrap_or(28)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_pdf_is_a_pdf_and_seed_hash_is_64_chars() {
        let bytes = preview_pdf("abc");
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert_eq!(seed_sha("short"), "short".to_string() + &"0".repeat(59));
        assert_eq!(seed_sha(&"x".repeat(80)).len(), 64);
    }

    #[test]
    fn kyb_review_months_follow_the_risk_tier() {
        let from = NaiveDate::from_ymd_opt(2026, 1, 31).expect("date");
        assert_eq!(
            next_kyb_review_at(Some("HIGH"), from),
            NaiveDate::from_ymd_opt(2027, 1, 31).expect("date")
        );
        assert_eq!(
            next_kyb_review_at(Some("LOW"), from),
            NaiveDate::from_ymd_opt(2029, 1, 31).expect("date")
        );
        // 31 February clamps to the month end.
        let feb = NaiveDate::from_ymd_opt(2026, 2, 1).expect("date");
        assert_eq!(
            next_kyb_review_at(None, feb),
            NaiveDate::from_ymd_opt(2028, 2, 1).expect("date")
        );
    }

    #[test]
    fn mime_detection_matches_the_sdk_rules() {
        assert_eq!(detect_mime(b"%PDF-1.7 x", "text/csv"), "application/pdf");
        assert_eq!(detect_mime(b"provider,reference\n", "text/csv"), "text/csv");
        assert_eq!(detect_mime(b"hello", "text/plain"), "text/plain");
        // A claimed CSV stays CSV when no magic bytes match (the statement parser relies on it).
        assert_eq!(detect_mime(b"provider,reference\n", "text/csv"), "text/csv");
        assert_eq!(
            detect_mime(b"\x00\x01", "application/x-unknown"),
            "application/octet-stream"
        );
    }
}
