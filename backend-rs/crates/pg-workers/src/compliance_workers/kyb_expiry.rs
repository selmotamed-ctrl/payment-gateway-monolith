//! KYB lifecycle: expiry, notices, grace suspension, periodic re-verification and overdue
//! revalidation expiry.
//!
//! Port of `engine/workers/KybExpiryWorker.ts` with `lib/kybReview.ts`,
//! `lib/joinRequestOnboarding.ts` (`readRequiredDocuments`) and `lib/kybNotifications.ts`.
//!
//! The tick is five bounded passes, each independent:
//!
//! 1. `ACCEPTED`/`UPLOADED` documents whose `expires_on` passed become `EXPIRED` (audited
//!    `KYB_DOCUMENT_EXPIRED` in the same transaction);
//! 2. the 30-day and 7-day expiry notices are queued on the notification outbox with a stable
//!    `kyb:expiring:<id>:<days>` event id and a conditional marker so a duplicate leader never
//!    overwrites the sent time;
//! 3. an `ACTIVE` merchant whose required document is more than `expiryGraceDays` past expiry and
//!    has no replacement is suspended (`KYB_EXPIRED`, `kyb_status = PENDING`), audited
//!    `MERCHANT_SUSPENDED_KYB_EXPIRED` and told `KYB_EXPIRED_SUSPENSION`. The pass walks every
//!    merchant with the `kyb_expiry.suspension` keyset cursor (AUTO-25), so it never evaluates only
//!    the first batch forever;
//! 4. a merchant whose `next_kyb_review_at` is due gets one `OPEN` `PERIODIC_REVIEW` request per
//!    required document type and the next review date from the `kyb.refresh_policy` platform
//!    setting (`nextKybReviewAt`);
//! 5. `OPEN` requests past `due_at` become `EXPIRED`.
//!
//! The worker is a cluster singleton (`productionRuntime` registers it with the advisory lock).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::json;
use sqlx::{PgPool, Row};
use tracing::{error, info};
use uuid::Uuid;

use crate::cases::{write_system_audit, SystemAudit};
use crate::notices::NoticeAddressCipher;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

use super::common::{
    days_until_expiry, next_kyb_review_at, read_kyb_refresh_policy, read_required_documents,
    sanitize_error_message, start_of_utc_day, KybRefreshPolicy, WorkerCursorStore,
    KYB_SUSPENSION_CURSOR,
};
use super::notify::{
    kyb_doc_expiring_notice, kyb_expired_suspension_notice, kyb_revalidation_due_notice,
    queue_kyb_notice,
};

/// The TypeScript worker name.
pub const WORKER_NAME: &str = "KybExpiryWorker";

/// Default interval (`WORKER_KYB_EXPIRY_INTERVAL_MS`): six hours.
pub const DEFAULT_INTERVAL_MS: u64 = 6 * 60 * 60 * 1_000;
/// Default batch (`WORKER_KYB_EXPIRY_BATCH_SIZE`): 200.
pub const DEFAULT_BATCH_SIZE: i64 = 200;

/// `KybExpiryWorkerOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KybExpiryConfig {
    pub interval_ms: u64,
    pub batch_size: i64,
}

impl Default for KybExpiryConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_INTERVAL_MS,
            batch_size: DEFAULT_BATCH_SIZE,
        }
    }
}

/// Counters of one tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KybExpirySummary {
    pub expired_documents: u64,
    pub notices: u64,
    pub suspended_merchants: u64,
    pub revalidations_scheduled: u64,
    pub revalidations_expired: u64,
}

#[derive(Debug, Clone)]
struct ExpiringDocument {
    id: Uuid,
    merchant_id: Uuid,
    doc_type: String,
    expires_on: NaiveDate,
}

/// The two expiry-notice windows: (marker column, days before expiry, from, to).
fn expiry_notice_windows(today: NaiveDate) -> [(&'static str, i64, NaiveDate, NaiveDate); 2] {
    let today_plus = |days: i64| {
        today
            .checked_add_signed(chrono::Duration::days(days))
            .unwrap_or(today)
    };
    [
        (
            "expiry_notice_30_sent_at",
            30,
            today_plus(8),
            today_plus(30),
        ),
        ("expiry_notice_7_sent_at", 7, today, today_plus(7)),
    ]
}

/// The documents due for a notice in either window: one statement for both windows, each with
/// its own `LIMIT` (a windowed query per window before). Returns the window index with each row.
async fn expiry_notice_candidates(
    pool: &PgPool,
    batch_size: i64,
    ranges: &[(&'static str, i64, NaiveDate, NaiveDate); 2],
) -> Result<Vec<(ExpiringDocument, i64, usize)>, WorkerError> {
    let rows = sqlx::query(
        "SELECT * FROM (
            SELECT id, merchant_id, doc_type::text AS doc_type, expires_on, 30 AS days, 0 AS window
              FROM kyb_documents
             WHERE status = 'ACCEPTED' AND expires_on >= $1 AND expires_on <= $2
               AND expiry_notice_30_sent_at IS NULL
             ORDER BY expires_on ASC LIMIT $3
         ) thirty
         UNION ALL
         SELECT * FROM (
            SELECT id, merchant_id, doc_type::text AS doc_type, expires_on, 7 AS days, 1 AS window
              FROM kyb_documents
             WHERE status = 'ACCEPTED' AND expires_on >= $4 AND expires_on <= $5
               AND expiry_notice_7_sent_at IS NULL
             ORDER BY expires_on ASC LIMIT $6
         ) seven",
    )
    .bind(ranges[0].2)
    .bind(ranges[0].3)
    .bind(batch_size)
    .bind(ranges[1].2)
    .bind(ranges[1].3)
    .bind(batch_size)
    .fetch_all(pool)
    .await
    .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?;
    let mut candidates = Vec::with_capacity(rows.len());
    for row in &rows {
        let document = ExpiringDocument {
            id: row
                .try_get("id")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?,
            merchant_id: row
                .try_get("merchant_id")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?,
            doc_type: row
                .try_get("doc_type")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?,
            expires_on: row
                .try_get("expires_on")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?,
        };
        // The `UNION ALL` arms carry `INT4` day markers, widened to `i64` here.
        let days: i32 = row
            .try_get("days")
            .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?;
        let days = i64::from(days);
        let window: i32 = row
            .try_get("window")
            .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?;
        candidates.push((document, days, usize::try_from(window).unwrap_or(0)));
    }
    Ok(candidates)
}

#[derive(Debug, Clone)]
struct SuspensionMerchant {
    id: Uuid,
    legal_name: String,
    trade_name: Option<String>,
    business_category: Option<String>,
    kyb_status: String,
}

#[derive(Debug, Clone)]
struct DocumentRow {
    id: Uuid,
    doc_type: String,
    status: String,
    expires_on: Option<NaiveDate>,
}

#[derive(Debug, Clone)]
struct DueMerchant {
    id: Uuid,
    business_category: Option<String>,
    risk_tier: String,
}

/// AUTO-06/§16.4: the KYB lifecycle worker.
pub struct KybExpiryWorker {
    pool: PgPool,
    config: KybExpiryConfig,
    cursors: Arc<dyn WorkerCursorStore>,
    notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
}

impl KybExpiryWorker {
    pub fn new(
        pool: PgPool,
        config: KybExpiryConfig,
        cursors: Arc<dyn WorkerCursorStore>,
        notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
    ) -> Self {
        Self {
            pool,
            config,
            cursors,
            notice_cipher,
        }
    }

    pub async fn tick_once(&self) -> Result<KybExpirySummary, WorkerError> {
        if self.config.batch_size < 1 {
            return Err(WorkerError::Failed(
                "KybExpiryWorker: batchSize must be positive".to_owned(),
            ));
        }
        let now = crate::db::now_utc();
        let today = start_of_utc_day(now);
        let policy = {
            let mut conn = self
                .pool
                .acquire()
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb expiry: {error}")))?;
            read_kyb_refresh_policy(&mut conn).await?
        };
        Ok(KybExpirySummary {
            expired_documents: self.mark_expired_documents(now, today).await?,
            notices: self.send_expiry_notices(now, today).await?,
            suspended_merchants: self
                .suspend_merchants_with_expired_required_documents(now, today, policy)
                .await?,
            revalidations_scheduled: self.start_periodic_revalidations(now, policy).await?,
            revalidations_expired: self.expire_overdue_revalidations(now).await?,
        })
    }

    async fn mark_expired_documents(
        &self,
        now: NaiveDateTime,
        today: NaiveDate,
    ) -> Result<u64, WorkerError> {
        let rows = sqlx::query(
            "SELECT id, merchant_id, status::text AS status, expires_on, join_request_id
               FROM kyb_documents
              WHERE status IN ('ACCEPTED', 'UPLOADED') AND expires_on < $1
              ORDER BY expires_on ASC LIMIT $2",
        )
        .bind(today)
        .bind(self.config.batch_size)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?;
        if rows.is_empty() {
            return Ok(0);
        }
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?;
        let mut expired = 0_u64;
        for row in &rows {
            let id: Uuid = row
                .try_get("id")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?;
            let status: String = row
                .try_get("status")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?;
            let expires_on: Option<NaiveDate> = row
                .try_get("expires_on")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?;
            let join_request_id: Option<Uuid> = row
                .try_get("join_request_id")
                .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?;
            let changed = sqlx::query(
                "UPDATE kyb_documents
                    SET status = 'EXPIRED', status_changed_at = $2, expired_at = $2
                  WHERE id = $1 AND status IN ('ACCEPTED', 'UPLOADED')",
            )
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?
            .rows_affected();
            if changed == 0 {
                continue;
            }
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "KYB_DOCUMENT_EXPIRED",
                    "KYB_DOCUMENT",
                    &id.to_string(),
                    json!({
                        "status": status,
                        "expiresOn": expires_on.map(|date| date
                            .and_hms_opt(0, 0, 0)
                            .unwrap_or_default()
                            .and_utc()
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                        "joinRequestId": join_request_id,
                    }),
                    json!({ "status": "EXPIRED", "expiredAt": iso(now) }),
                ),
            )
            .await?;
            expired += 1;
        }
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry documents: {error}")))?;
        if expired > 0 {
            info!(expired, "KybExpiryWorker: marked expired documents");
        }
        Ok(expired)
    }

    async fn send_expiry_notices(
        &self,
        now: NaiveDateTime,
        today: NaiveDate,
    ) -> Result<u64, WorkerError> {
        let ranges = expiry_notice_windows(today);
        let candidates =
            expiry_notice_candidates(&self.pool, self.config.batch_size, &ranges).await?;
        let mut sent = 0_u64;
        let mut sent_by_window = [0_usize; 2];
        for (document, days, window) in candidates {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?;
            let definition = kyb_doc_expiring_notice();
            let event_key = format!("expiring:{}:{}", document.id, days);
            let payload = json!({
                "documentType": document.doc_type,
                "expiresOn": document.expires_on.to_string(),
                "daysUntilExpiry": days_until_expiry(Some(document.expires_on), today),
            });
            queue_kyb_notice(
                &mut tx,
                &definition,
                &event_key,
                &payload,
                document.merchant_id,
                self.notice_cipher.as_deref(),
            )
            .await?;
            let marker_sql = format!(
                "UPDATE kyb_documents SET {} = $2 WHERE id = $1 AND {} IS NULL",
                ranges[window].0, ranges[window].0
            );
            sqlx::query(sqlx::AssertSqlSafe(marker_sql.as_str()))
                .bind(document.id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?;
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb expiry notices: {error}")))?;
            sent += 1;
            sent_by_window[window] += 1;
        }
        for (index, queued) in sent_by_window.iter().enumerate() {
            if *queued > 0 {
                info!(
                    days = ranges[index].1,
                    documents = *queued,
                    "KybExpiryWorker: queued expiry notices"
                );
            }
        }
        Ok(sent)
    }

    async fn suspend_merchants_with_expired_required_documents(
        &self,
        now: NaiveDateTime,
        today: NaiveDate,
        policy: KybRefreshPolicy,
    ) -> Result<u64, WorkerError> {
        let cutoff = today
            .checked_sub_signed(chrono::Duration::days(policy.expiry_grace_days.max(0)))
            .unwrap_or(today);
        let after = self.cursors.read(KYB_SUSPENSION_CURSOR).await?;
        let after_id = after
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok());
        let rows = sqlx::query(
            "SELECT id, legal_name, trade_name, business_category,
                    kyb_status::text AS kyb_status
               FROM merchants
              WHERE status = 'ACTIVE' AND ($1::uuid IS NULL OR id > $1)
              ORDER BY id ASC LIMIT $2",
        )
        .bind(after_id)
        .bind(self.config.batch_size)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry suspension: {error}")))?;
        let merchants: Vec<SuspensionMerchant> = rows
            .iter()
            .map(|row| {
                Ok::<_, WorkerError>(SuspensionMerchant {
                    id: row.try_get("id").map_err(|error| {
                        WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                    })?,
                    legal_name: row.try_get("legal_name").map_err(|error| {
                        WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                    })?,
                    trade_name: row.try_get("trade_name").map_err(|error| {
                        WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                    })?,
                    business_category: row.try_get("business_category").map_err(|error| {
                        WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                    })?,
                    kyb_status: row.try_get("kyb_status").map_err(|error| {
                        WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                    })?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut required_cache: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut suspended = 0_u64;
        for merchant in &merchants {
            let cache_key = merchant.business_category.clone().unwrap_or_default();
            if !required_cache.contains_key(&cache_key) {
                let mut conn = self.pool.acquire().await.map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                })?;
                let required =
                    read_required_documents(&mut conn, merchant.business_category.as_deref())
                        .await?;
                drop(conn);
                required_cache.insert(cache_key.clone(), required);
            }
            let required = required_cache.get(&cache_key).cloned().unwrap_or_default();
            match self
                .evaluate_merchant_for_suspension(merchant, now, today, cutoff, &required)
                .await
            {
                Ok(true) => suspended += 1,
                Ok(false) => {}
                Err(error) => {
                    error!(
                        merchant = %merchant.id,
                        error = %sanitize_error_message(&error.to_string()),
                        "KybExpiryWorker: suspension evaluation failed"
                    );
                }
            }
        }
        let next = if i64::try_from(merchants.len()).unwrap_or(0) < self.config.batch_size {
            None
        } else {
            merchants.last().map(|merchant| merchant.id.to_string())
        };
        if after != next {
            self.cursors
                .write(KYB_SUSPENSION_CURSOR, next.as_deref())
                .await?;
        }
        Ok(suspended)
    }

    async fn evaluate_merchant_for_suspension(
        &self,
        merchant: &SuspensionMerchant,
        now: NaiveDateTime,
        today: NaiveDate,
        cutoff: NaiveDate,
        required: &[String],
    ) -> Result<bool, WorkerError> {
        let rows = sqlx::query(
            "SELECT id, doc_type::text AS doc_type, status::text AS status, expires_on
               FROM kyb_documents WHERE merchant_id = $1",
        )
        .bind(merchant.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry suspension: {error}")))?;
        let mut documents = Vec::with_capacity(rows.len());
        for row in &rows {
            documents.push(DocumentRow {
                id: row.try_get("id").map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                })?,
                doc_type: row.try_get("doc_type").map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                })?,
                status: row.try_get("status").map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                })?,
                expires_on: row.try_get("expires_on").map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry suspension: {error}"))
                })?,
            });
        }
        let valid_accepted: std::collections::BTreeSet<String> = documents
            .iter()
            .filter(|document| {
                document.status == "ACCEPTED"
                    && document.expires_on.is_none_or(|expires| expires >= today)
            })
            .map(|document| document.doc_type.clone())
            .collect();
        let blocking: Vec<&DocumentRow> = documents
            .iter()
            .filter(|document| {
                (document.status == "ACCEPTED" || document.status == "EXPIRED")
                    && document.expires_on.is_some_and(|expires| expires < cutoff)
                    && required.contains(&document.doc_type)
                    && !valid_accepted.contains(&document.doc_type)
            })
            .collect();
        if blocking.is_empty() {
            return Ok(false);
        }
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry suspension: {error}")))?;
        let changed = sqlx::query(
            "UPDATE merchants
                SET status = 'SUSPENDED', kyb_status = 'PENDING', suspended_at = $2,
                    suspension_reason_code = 'KYB_EXPIRED', version = version + 1
              WHERE id = $1 AND status = 'ACTIVE'",
        )
        .bind(merchant.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry suspension: {error}")))?
        .rows_affected();
        if changed == 0 {
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("kyb expiry suspension: {error}")))?;
            return Ok(false);
        }
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "MERCHANT_SUSPENDED_KYB_EXPIRED",
                "MERCHANT",
                &merchant.id.to_string(),
                json!({ "status": "ACTIVE", "kybStatus": merchant.kyb_status }),
                json!({
                    "status": "SUSPENDED",
                    "kybStatus": "PENDING",
                    "reasonCode": "KYB_EXPIRED",
                    "expiredDocumentIds": blocking.iter().map(|document| document.id).collect::<Vec<_>>(),
                }),
            ),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry suspension: {error}")))?;
        let definition = kyb_expired_suspension_notice();
        let event_key = format!(
            "expired-suspension:{}:{}",
            merchant.id,
            today.format("%Y-%m-%d")
        );
        let mut document_types: Vec<String> = Vec::new();
        for document in &blocking {
            if !document_types.contains(&document.doc_type) {
                document_types.push(document.doc_type.clone());
            }
        }
        let payload = json!({
            "merchantName": merchant
                .trade_name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| merchant.legal_name.clone()),
            "documentTypes": document_types,
        });
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry suspension: {error}")))?;
        queue_kyb_notice(
            &mut conn,
            &definition,
            &event_key,
            &payload,
            merchant.id,
            self.notice_cipher.as_deref(),
        )
        .await?;
        info!(
            merchant = %merchant.id,
            documents = blocking.len(),
            "KybExpiryWorker: suspended merchant for expired KYB"
        );
        Ok(true)
    }

    async fn start_periodic_revalidations(
        &self,
        now: NaiveDateTime,
        policy: KybRefreshPolicy,
    ) -> Result<u64, WorkerError> {
        let rows = sqlx::query(
            "SELECT id, business_category, risk_tier::text AS risk_tier
               FROM merchants
              WHERE status = 'ACTIVE' AND next_kyb_review_at IS NOT NULL AND next_kyb_review_at <= $1
              ORDER BY next_kyb_review_at ASC LIMIT $2",
        )
        .bind(now)
        .bind(self.config.batch_size)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?;
        let mut created_total = 0_u64;
        for row in &rows {
            let merchant = DueMerchant {
                id: row.try_get("id").map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
                })?,
                business_category: row.try_get("business_category").map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
                })?,
                risk_tier: row.try_get("risk_tier").map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
                })?,
            };
            match self.start_revalidation_for(merchant, now, policy).await {
                Ok(created) => created_total += created,
                Err(error) => error!(
                    merchant = %row.try_get::<Uuid, _>("id").unwrap_or(Uuid::nil()),
                    error = %sanitize_error_message(&error.to_string()),
                    "KybExpiryWorker: periodic revalidation failed"
                ),
            }
        }
        Ok(created_total)
    }

    async fn start_revalidation_for(
        &self,
        merchant: DueMerchant,
        now: NaiveDateTime,
        policy: KybRefreshPolicy,
    ) -> Result<u64, WorkerError> {
        let mut conn =
            self.pool.acquire().await.map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
        let required =
            read_required_documents(&mut conn, merchant.business_category.as_deref()).await?;
        let open_rows = sqlx::query(
            "SELECT doc_type::text AS doc_type FROM kyb_revalidation_requests
              WHERE merchant_id = $1 AND status = 'OPEN'",
        )
        .bind(merchant.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?;
        let mut already_open: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for row in &open_rows {
            already_open.insert(row.try_get("doc_type").map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?);
        }
        let document_rows = sqlx::query(
            "SELECT id, doc_type::text AS doc_type FROM kyb_documents
              WHERE merchant_id = $1 AND status = 'ACCEPTED' ORDER BY created_at DESC",
        )
        .bind(merchant.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?;
        let mut latest_by_type: BTreeMap<String, Uuid> = BTreeMap::new();
        for row in &document_rows {
            let doc_type: String = row.try_get("doc_type").map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            let id: Uuid = row.try_get("id").map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            latest_by_type.entry(doc_type).or_insert(id);
        }
        drop(conn);
        let mut tx =
            self.pool.begin().await.map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
        let actor_id = crate::cases::ensure_system_actor_fresh(&mut tx).await?;
        let due_at = now + chrono::Duration::days(policy.revalidation_due_days.max(0));
        let mut created: Vec<(Uuid, String)> = Vec::new();
        for doc_type in &required {
            if already_open.contains(doc_type) {
                continue;
            }
            let Some(source_document_id) = latest_by_type.get(doc_type).copied() else {
                continue;
            };
            let request_id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO kyb_revalidation_requests (
                    id, created_at, updated_at, merchant_id, document_id, doc_type, reason_code,
                    message, status, requested_by, requested_at, due_at
                 ) VALUES ($1, $2, $2, $3, $4, $5::\"KybDocumentType\", 'PERIODIC_REVIEW', $6,
                           'OPEN', $7, $2, $8)",
            )
            .bind(request_id)
            .bind(now)
            .bind(merchant.id)
            .bind(source_document_id)
            .bind(doc_type)
            .bind(format!(
                "Periodic KYB re-verification is due for {doc_type}. Please upload a current document."
            ))
            .bind(actor_id)
            .bind(due_at)
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?;
            created.push((request_id, doc_type.clone()));
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "KYB_REVALIDATION_SCHEDULED",
                    "KYB_REVALIDATION_REQUEST",
                    &request_id.to_string(),
                    json!({}),
                    json!({
                        "merchantId": merchant.id,
                        "docType": doc_type,
                        "sourceDocumentId": source_document_id,
                    }),
                ),
            )
            .await?;
        }
        let created_any = !created.is_empty();
        let next_review = next_kyb_review_at(Some(merchant.risk_tier.as_str()), now, policy);
        sqlx::query(
            "UPDATE merchants
                SET kyb_status = CASE WHEN $2 THEN 'PENDING'::\"KybStatus\" ELSE kyb_status END,
                    next_kyb_review_at = $3, updated_at = now(), version = version + 1
              WHERE id = $1",
        )
        .bind(merchant.id)
        .bind(created_any)
        .bind(next_review)
        .execute(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?;
        for (request_id, doc_type) in &created {
            let definition = kyb_revalidation_due_notice();
            let event_key = format!("revalidation-due:{request_id}");
            let payload = json!({ "documentType": doc_type });
            let mut conn = self.pool.acquire().await.map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            queue_kyb_notice(
                &mut conn,
                &definition,
                &event_key,
                &payload,
                merchant.id,
                self.notice_cipher.as_deref(),
            )
            .await?;
        }
        if !created.is_empty() {
            info!(
                merchant = %merchant.id,
                requests = created.len(),
                "KybExpiryWorker: scheduled periodic KYB revalidation"
            );
        }
        Ok(u64::try_from(created.len()).unwrap_or(0))
    }

    async fn expire_overdue_revalidations(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let rows = sqlx::query(
            "SELECT id, merchant_id, doc_type::text AS doc_type
               FROM kyb_revalidation_requests
              WHERE status = 'OPEN' AND due_at IS NOT NULL AND due_at < $1
              ORDER BY due_at ASC LIMIT $2",
        )
        .bind(now)
        .bind(self.config.batch_size)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?;
        let mut expired = 0_u64;
        for row in &rows {
            let id: Uuid = row.try_get("id").map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            let merchant_id: Uuid = row.try_get("merchant_id").map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            let doc_type: String = row.try_get("doc_type").map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            let mut tx = self.pool.begin().await.map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            let changed = sqlx::query(
                "UPDATE kyb_revalidation_requests SET status = 'EXPIRED', updated_at = $2
                  WHERE id = $1 AND status = 'OPEN'",
            )
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("kyb expiry revalidation: {error}")))?
            .rows_affected();
            if changed == 0 {
                tx.commit().await.map_err(|error| {
                    WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
                })?;
                continue;
            }
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "KYB_REVALIDATION_EXPIRED",
                    "KYB_REVALIDATION_REQUEST",
                    &id.to_string(),
                    json!({ "status": "OPEN" }),
                    json!({ "status": "EXPIRED", "merchantId": merchant_id, "docType": doc_type }),
                ),
            )
            .await?;
            tx.commit().await.map_err(|error| {
                WorkerError::Failed(format!("kyb expiry revalidation: {error}"))
            })?;
            expired += 1;
        }
        if expired > 0 {
            info!(
                expired,
                "KybExpiryWorker: expired overdue revalidation requests"
            );
        }
        Ok(expired)
    }
}

fn iso(value: NaiveDateTime) -> String {
    value
        .and_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[async_trait]
impl Worker for KybExpiryWorker {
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
        let summary = self.tick_once().await?;
        let processed = summary.expired_documents
            + summary.notices
            + summary.suspended_merchants
            + summary.revalidations_scheduled
            + summary.revalidations_expired;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_typescript_worker() {
        let config = KybExpiryConfig::default();
        assert_eq!(config.interval_ms, 6 * 60 * 60 * 1_000);
        assert_eq!(config.batch_size, 200);
    }

    #[test]
    fn the_suspension_cursor_key_is_the_typescript_one() {
        assert_eq!(KYB_SUSPENSION_CURSOR, "kyb_expiry.suspension");
    }

    #[tokio::test]
    async fn expiry_notice_candidates_cover_both_windows_without_marked_documents() {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let Ok(pool) = PgPool::connect(&url).await else {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}");
            return;
        };
        let Some(merchant_id): Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM merchants ORDER BY created_at LIMIT 1")
                .fetch_optional(&pool)
                .await
                .unwrap_or(None)
        else {
            return;
        };
        let today = NaiveDate::from_ymd_opt(2027, 3, 1).expect("date");
        let ranges = expiry_notice_windows(today);
        let in_seven = today + chrono::Duration::days(3);
        let in_thirty = today + chrono::Duration::days(20);
        let ids = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
        // Two documents in the two windows, plus one already marked in the seven-day window.
        for (index, (id, expires_on)) in ids.iter().zip([in_seven, in_thirty, in_seven]).enumerate()
        {
            sqlx::query(
                "INSERT INTO kyb_documents
                   (id, merchant_id, subject_type, subject_id, doc_type, storage_key, sha256,
                    mime, size_bytes, status, expires_on, expiry_notice_7_sent_at)
                 VALUES ($1, $2, 'MERCHANT', $2::text, 'COMMERCIAL_REGISTRY', $3, $4,
                         'application/pdf', 10, 'ACCEPTED', $5, $6)",
            )
            .bind(id)
            .bind(merchant_id)
            .bind(format!("expiry-test/{id}.pdf"))
            .bind(format!("{id:032x}"))
            .bind(expires_on)
            .bind(if index == 2 {
                Some(chrono::Utc::now().naive_utc())
            } else {
                None
            })
            .execute(&pool)
            .await
            .expect("insert kyb document");
        }
        let candidates = expiry_notice_candidates(&pool, 10, &ranges)
            .await
            .expect("expiry candidates");
        let ours: Vec<(Uuid, i64, usize)> = candidates
            .iter()
            .filter(|(document, _, _)| ids.contains(&document.id))
            .map(|(document, days, window)| (document.id, *days, *window))
            .collect();
        for id in ids.iter() {
            sqlx::query("DELETE FROM kyb_documents WHERE id = $1")
                .bind(id)
                .execute(&pool)
                .await
                .expect("clean kyb document");
        }
        assert_eq!(ours.len(), 2, "the marked document is not a candidate");
        let seven = ours.iter().find(|(id, ..)| *id == ids[0]).expect("seven");
        assert_eq!((seven.1, seven.2), (7, 1));
        let thirty = ours.iter().find(|(id, ..)| *id == ids[1]).expect("thirty");
        assert_eq!((thirty.1, thirty.2), (30, 0));
        assert!(ours.iter().all(|(id, ..)| *id != ids[2]));
    }

    #[test]
    fn the_next_review_respects_the_risk_tier_months() {
        let now = NaiveDate::from_ymd_opt(2026, 11, 28)
            .expect("date")
            .and_hms_opt(12, 0, 0)
            .expect("time");
        let policy = KybRefreshPolicy {
            low_months: 36,
            standard_months: 24,
            high_months: 12,
            ..KybRefreshPolicy::default()
        };
        assert_eq!(
            next_kyb_review_at(Some("LOW"), now, policy).date(),
            NaiveDate::from_ymd_opt(2029, 11, 28).expect("date")
        );
        assert_eq!(
            next_kyb_review_at(Some("STANDARD"), now, policy).date(),
            NaiveDate::from_ymd_opt(2028, 11, 28).expect("date")
        );
        assert_eq!(
            next_kyb_review_at(Some("HIGH"), now, policy).date(),
            NaiveDate::from_ymd_opt(2027, 11, 28).expect("date")
        );
    }
}
