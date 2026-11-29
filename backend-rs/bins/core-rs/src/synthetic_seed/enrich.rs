//! The asynchronous object-storage enrichment of the synthetic history.
//!
//! Ports `sync/enrichKybDocuments.ts` and `sync/attachReconciliationStatements.ts`. Both run after
//! the bulk write (the rows they update must exist) and before the Fake Rails sync, in the
//! TypeScript order.

use chrono::{Duration, NaiveDate, Utc};
use pg_objstore::sdk::StorageNamespace;
use sqlx::{PgPool, Row as SqlRow};
use uuid::Uuid;

use crate::synthetic_seed::builders::required_documents_from_setting;
use crate::synthetic_seed::context::SeederContext;
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::objstore::{next_kyb_review_at, preview_pdf, seed_sha, ObjectStore};
use crate::synthetic_seed::registry::format_iso;

/// What the KYB enrichment wrote (`enrichKybDocuments` result).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KybEnrichmentReport {
    pub documents: u64,
    pub owner_documents: u64,
    pub revalidations: u64,
    pub merchants_scheduled: u64,
}

struct KybDocumentRow {
    id: Uuid,
    merchant_id: Uuid,
    doc_type: String,
    original_file_name: Option<String>,
    av_status: String,
}

async fn uploader_id(pool: &PgPool) -> Result<Option<Uuid>, SyntheticSeedError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM users WHERE merchant_id IS NULL ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?)
}

async fn attach_preview(
    store: &ObjectStore,
    pool: &PgPool,
    actor_id: &str,
    document: &KybDocumentRow,
) -> Result<(), SyntheticSeedError> {
    let bytes = preview_pdf(&document.id.to_string());
    let file_name = document
        .original_file_name
        .clone()
        .unwrap_or_else(|| format!("{}.pdf", document.doc_type.to_ascii_lowercase()));
    let clean = document.av_status == "CLEAN";
    let staged = store
        .stage(
            pool,
            StorageNamespace::KybDocuments,
            &bytes,
            &file_name,
            "application/pdf",
            Some(document.merchant_id),
            "SYSTEM_WORKER",
            actor_id,
            serde_json::json!({"synthetic": true, "documentId": document.id}),
            clean,
        )
        .await?;
    let mut transaction = pool.begin().await?;
    sqlx::query(
        "UPDATE kyb_documents SET storage_object_id = $2, storage_key = $3, \
            original_file_name = $4, updated_at = now() WHERE id = $1",
    )
    .bind(document.id)
    .bind(staged.object_id)
    .bind(&staged.storage_key)
    .bind(&file_name)
    .execute(&mut *transaction)
    .await?;
    store
        .bind_on(
            &mut transaction,
            staged.object_id,
            "KYB_DOCUMENT",
            &document.id.to_string(),
            actor_id,
            "SYNTHETIC_KYB_DOCUMENT",
            clean,
        )
        .await?;
    transaction.commit().await?;
    if document.av_status == "INFECTED" {
        store
            .apply_scan_verdict(
                pool,
                staged.object_id,
                "INFECTED",
                "SYNTHETIC_INFECTED_DOCUMENT",
            )
            .await?;
    }
    Ok(())
}

/// Adds the shared object content, owner documents, re-verification requests and review dates
/// (`enrichKybDocuments`).
pub async fn enrich_kyb_documents(
    pool: &PgPool,
    ctx: &SeederContext,
) -> Result<KybEnrichmentReport, SyntheticSeedError> {
    let store = ObjectStore::from_env()?;
    let mut report = KybEnrichmentReport::default();
    let uploader = uploader_id(pool).await?;
    let actor_id = uploader
        .map(|id| id.to_string())
        .unwrap_or_else(|| "synthetic-seeder".to_string());
    let now = Utc::now().naive_utc();

    let rows = sqlx::query(
        "SELECT id, merchant_id, doc_type::text AS doc_type, original_file_name, \
                av_status::text AS av_status \
           FROM kyb_documents WHERE storage_object_id IS NULL ORDER BY created_at ASC, id ASC",
    )
    .fetch_all(pool)
    .await?;
    let documents: Vec<KybDocumentRow> = rows
        .iter()
        .map(|row| -> Result<KybDocumentRow, sqlx::Error> {
            Ok(KybDocumentRow {
                id: row.try_get("id")?,
                merchant_id: row.try_get("merchant_id")?,
                doc_type: row.try_get("doc_type")?,
                original_file_name: row.try_get("original_file_name")?,
                av_status: row.try_get("av_status")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    for document in &documents {
        attach_preview(&store, pool, &actor_id, document).await?;
        if let Some(uploader) = uploader {
            sqlx::query(
                "UPDATE kyb_documents SET uploaded_by = COALESCE(uploaded_by, $2) WHERE id = $1",
            )
            .bind(document.id)
            .bind(uploader)
            .execute(pool)
            .await?;
        }
    }
    report.documents = documents.len() as u64;

    // A valid document set for every ACTIVE merchant (the onboarding lifecycle owns the rest).
    let active: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, business_category FROM merchants WHERE status = 'ACTIVE' ORDER BY created_at ASC",
    )
    .fetch_all(pool)
    .await?;
    let today = now.date();
    for (merchant_id, category) in active {
        let required = required_documents_from_setting(
            ctx.refs.required_documents_setting.as_ref(),
            category.as_deref(),
        );
        let existing = sqlx::query(
            "SELECT doc_type::text AS doc_type, status::text AS status, expires_on \
               FROM kyb_documents WHERE merchant_id = $1",
        )
        .bind(merchant_id)
        .fetch_all(pool)
        .await?;
        let mut valid: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for row in &existing {
            let status: String = row.try_get("status")?;
            let expires: Option<NaiveDate> = row.try_get("expires_on")?;
            if status == "ACCEPTED" && expires.is_none_or(|value| value >= today) {
                valid.insert(row.try_get("doc_type")?);
            }
        }
        let join_request: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM join_requests WHERE merchant_id = $1 AND status = 'APPROVED' \
              ORDER BY created_at DESC, id DESC LIMIT 1",
        )
        .bind(merchant_id)
        .fetch_optional(pool)
        .await?;
        for doc_type in required {
            if valid.contains(&doc_type) {
                continue;
            }
            let id = pg_types::new_v4();
            let bytes = preview_pdf(&id.to_string());
            let expires_on = (now + Duration::days(365)).date();
            sqlx::query(
                "INSERT INTO kyb_documents \
                    (id, created_at, updated_at, merchant_id, join_request_id, subject_type, \
                     subject_id, doc_type, storage_key, original_file_name, sha256, mime, size_bytes, \
                     av_status, status, uploaded_by, reviewed_by, reviewed_at, expires_on, \
                     status_changed_at) \
                 VALUES ($1, now(), now(), $2, $3, 'MERCHANT', $4, $5::\"KybDocumentType\", $6, $7, $8, \
                         'application/pdf', $9, 'CLEAN', 'ACCEPTED', $10, $10, now(), $11, now())",
            )
            .bind(id)
            .bind(merchant_id)
            .bind(join_request)
            .bind(merchant_id.to_string())
            .bind(&doc_type)
            .bind(format!("pending-object-storage/{id}"))
            .bind(format!("{}.pdf", doc_type.to_ascii_lowercase()))
            .bind(seed_sha(&format!("seed-valid-{merchant_id}-{doc_type}")))
            .bind(i64::try_from(bytes.len()).unwrap_or(i64::MAX))
            .bind(uploader)
            .bind(expires_on)
            .execute(pool)
            .await?;
            attach_preview(
                &store,
                pool,
                &actor_id,
                &KybDocumentRow {
                    id,
                    merchant_id,
                    doc_type: doc_type.clone(),
                    original_file_name: Some(format!("{}.pdf", doc_type.to_ascii_lowercase())),
                    av_status: "CLEAN".to_string(),
                },
            )
            .await?;
            report.documents += 1;
        }
    }

    // Owner identity documents.
    let owners: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT o.id, o.merchant_id, o.full_name_ar FROM beneficial_owners o \
          WHERE o.active = true ORDER BY o.created_at ASC LIMIT 24",
    )
    .fetch_all(pool)
    .await?;
    for (owner_id, merchant_id, full_name) in owners {
        let exists: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM kyb_documents WHERE subject_type = 'BENEFICIAL_OWNER' \
              AND subject_id = $1 AND doc_type = 'OWNER_ID' LIMIT 1",
        )
        .bind(owner_id.to_string())
        .fetch_optional(pool)
        .await?;
        if exists.is_some() {
            continue;
        }
        let join_request: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM join_requests WHERE merchant_id = $1 \
              ORDER BY created_at DESC, id DESC LIMIT 1",
        )
        .bind(merchant_id)
        .fetch_optional(pool)
        .await?;
        let id = pg_types::new_v4();
        let bytes = preview_pdf(&id.to_string());
        let original_file_name = format!(
            "{}-identity.pdf",
            full_name.split_whitespace().collect::<Vec<_>>().join("-")
        );
        sqlx::query(
            "INSERT INTO kyb_documents \
                (id, created_at, updated_at, merchant_id, join_request_id, subject_type, subject_id, \
                 doc_type, storage_key, original_file_name, sha256, mime, size_bytes, av_status, \
                 status, uploaded_by, expires_on, status_changed_at) \
             VALUES ($1, now(), now(), $2, $3, 'BENEFICIAL_OWNER', $4, 'OWNER_ID', $5, $6, $7, \
                     'application/pdf', $8, 'CLEAN', 'UPLOADED', $9, $10, now())",
        )
        .bind(id)
        .bind(merchant_id)
        .bind(join_request)
        .bind(owner_id.to_string())
        .bind(format!("pending-object-storage/{id}"))
        .bind(&original_file_name)
        .bind(seed_sha(&format!("seed-owner-{owner_id}")))
        .bind(i64::try_from(bytes.len()).unwrap_or(i64::MAX))
        .bind(uploader)
        .bind((now + Duration::days(365)).date())
        .execute(pool)
        .await?;
        attach_preview(
            &store,
            pool,
            &actor_id,
            &KybDocumentRow {
                id,
                merchant_id,
                doc_type: "OWNER_ID".to_string(),
                original_file_name: Some(original_file_name),
                av_status: "CLEAN".to_string(),
            },
        )
        .await?;
        report.owner_documents += 1;
    }

    // The next periodic review date of every ACTIVE merchant.
    let review_rows = sqlx::query(
        "SELECT id, risk_tier::text AS risk_tier FROM merchants \
          WHERE status = 'ACTIVE' AND next_kyb_review_at IS NULL ORDER BY created_at ASC",
    )
    .fetch_all(pool)
    .await?;
    for row in review_rows {
        let merchant_id: Uuid = row.try_get("id")?;
        let risk_tier: String = row.try_get("risk_tier")?;
        let next = next_kyb_review_at(Some(&risk_tier), now.date()).and_time(now.time());
        sqlx::query("UPDATE merchants SET next_kyb_review_at = $2 WHERE id = $1")
            .bind(merchant_id)
            .bind(next)
            .execute(pool)
            .await?;
        report.merchants_scheduled += 1;
    }

    // Periodic re-verification requests.
    let accepted: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT d.id, d.merchant_id, d.doc_type::text FROM kyb_documents d \
           JOIN join_requests j ON j.id = d.join_request_id \
          WHERE d.status = 'ACCEPTED' AND d.subject_type = 'MERCHANT' AND j.status = 'APPROVED' \
          ORDER BY d.created_at ASC LIMIT 12",
    )
    .fetch_all(pool)
    .await?;
    let requester = match uploader {
        Some(id) => id,
        None => {
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users ORDER BY created_at ASC LIMIT 1")
                .fetch_optional(pool)
                .await?
                .ok_or_else(|| {
                    SyntheticSeedError::generation(
                        "the synthetic history has no user to request a KYB re-validation",
                    )
                })?
        }
    };
    for (document_id, merchant_id, doc_type) in accepted {
        let open: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM kyb_revalidation_requests \
              WHERE merchant_id = $1 AND status = 'OPEN' LIMIT 1",
        )
        .bind(merchant_id)
        .fetch_optional(pool)
        .await?;
        if open.is_some() {
            continue;
        }
        sqlx::query(
            "INSERT INTO kyb_revalidation_requests \
                (id, created_at, updated_at, merchant_id, document_id, doc_type, reason_code, \
                 message, status, requested_by, requested_at, due_at) \
             VALUES ($1, now(), now(), $2, $3, $4::\"KybDocumentType\", 'PERIODIC_REVIEW', $5, 'OPEN', $6, now(), $7)",
        )
        .bind(pg_types::new_v4())
        .bind(merchant_id)
        .bind(document_id)
        .bind(&doc_type)
        .bind(format!(
            "Periodic KYB re-verification is due for {doc_type}. Please upload a current document."
        ))
        .bind(requester)
        .bind(now + Duration::days(30))
        .execute(pool)
        .await?;
        sqlx::query("UPDATE merchants SET kyb_status = 'PENDING'::\"KybStatus\" WHERE id = $1")
            .bind(merchant_id)
            .execute(pool)
            .await?;
        report.revalidations += 1;
    }
    Ok(report)
}

/// Reconstructs the statement CSV from the seeded items and binds it to each run
/// (`attachReconciliationStatements`).
pub async fn attach_reconciliation_statements(
    pool: &PgPool,
    actor_id: &str,
) -> Result<u64, SyntheticSeedError> {
    let runs: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, file_name FROM reconciliation_runs WHERE storage_object_id IS NULL \
          ORDER BY created_at ASC",
    )
    .fetch_all(pool)
    .await?;
    if runs.is_empty() {
        return Ok(0);
    }
    let store = ObjectStore::from_env()?;
    let mut attached = 0_u64;
    for (run_id, file_name) in runs {
        let items = sqlx::query(
            "SELECT provider_reference, our_reference, statement_amount, statement_fee, \
                    result::text AS result, created_at \
               FROM reconciliation_items WHERE run_id = $1 ORDER BY created_at ASC, id ASC",
        )
        .bind(run_id)
        .fetch_all(pool)
        .await?;
        let mut lines = String::from(
            "provider_reference,our_reference,amount,fee,currency,status,settled_at\n",
        );
        for item in &items {
            let provider: String = item.try_get("provider_reference")?;
            let ours: String = item.try_get("our_reference")?;
            let amount: rust_decimal::Decimal = item.try_get("statement_amount")?;
            let fee: rust_decimal::Decimal = item.try_get("statement_fee")?;
            let result: String = item.try_get("result")?;
            let created_at: chrono::NaiveDateTime = item.try_get("created_at")?;
            lines.push_str(&format!(
                "{provider},{ours},{},{},LYD,{},{}\n",
                crate::synthetic_seed::money::money(amount),
                crate::synthetic_seed::money::money(fee),
                if result == "MATCHED" {
                    "PAID"
                } else {
                    "REVIEW"
                },
                format_iso(created_at)
            ));
        }
        let staged = store
            .stage(
                pool,
                StorageNamespace::ReconStatements,
                lines.as_bytes(),
                file_name
                    .as_deref()
                    .unwrap_or(&format!("statement-{run_id}.csv")),
                "text/csv",
                None,
                "SYSTEM_WORKER",
                actor_id,
                serde_json::json!({"synthetic": true, "runId": run_id}),
                true,
            )
            .await?;
        let mut transaction = pool.begin().await?;
        sqlx::query("UPDATE reconciliation_runs SET storage_object_id = $2 WHERE id = $1")
            .bind(run_id)
            .bind(staged.object_id)
            .execute(&mut *transaction)
            .await?;
        store
            .bind_on(
                &mut transaction,
                staged.object_id,
                "RECON_RUN",
                &run_id.to_string(),
                actor_id,
                "SYNTHETIC_RECON_STATEMENT",
                true,
            )
            .await?;
        transaction.commit().await?;
        attached += 1;
    }
    Ok(attached)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_documents_are_valid_pdfs() {
        let bytes = preview_pdf("00000000-0000-7000-8000-000000000001");
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn seed_hashes_are_exactly_64_characters() {
        assert_eq!(seed_sha("seed-valid-a-BANK_LETTER").len(), 64);
        assert_eq!(seed_sha(&"a".repeat(90)).len(), 64);
    }
}
