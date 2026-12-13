//! Merchant and staff notices of the compliance workers.
//!
//! Ports `lib/kybNotifications.ts`, `lib/commissionNotifications.ts`, the KYB quarantine template
//! of `KybScanWorker.ts`, `REGULATORY_REPORT_DRAFTED_NOTICE` of `RegulatoryReportWorker.ts` and the
//! queueing shape of `lib/automationNotices.ts` (`queueNotice`).
//!
//! The TypeScript helpers use a family prefix in the unique `event_id`
//! (`kyb:<eventKey>:<channel>`, `commission:<eventKey>:<channel>`), which is what makes a repeated
//! tick idempotent. [`queue_kyb_notice`] and [`queue_commission_notice`] keep those prefixes;
//! [`regulatory_report_drafted_notice`] is queued through the generic
//! [`crate::notices::queue_notice`] (`notice:` prefix, exactly like `queueNotice`).
//!
//! Templates are bilingual EN/AR and merchant-class unless they are internal. Nothing here names
//! a detection, an AML outcome or a list match.

#![forbid(unsafe_code)]

use pg_types::generated::enums::{ConfidentialityClass, NotificationChannel, NotificationLang};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use tracing::warn;
use uuid::Uuid;

use crate::notices::{
    has_real_address, mask_notice_address, NoticeAddressCipher, NoticeDefinition,
    MAX_EVENT_ID_LENGTH, NOTICE_ADDRESS_AAD,
};
use crate::runtime::WorkerError;

/// `KYB_DOCUMENT_QUARANTINED_NOTICE` (`KybScanWorker.ts:12-22`).
#[must_use]
pub fn kyb_document_quarantined_notice() -> NoticeDefinition {
    crate::notices::bilingual_notice(
        "KYB_DOCUMENT_QUARANTINED",
        ConfidentialityClass::Merchant,
        (
            "A document you uploaded could not be accepted",
            "The {{docType}} document you uploaded failed our security check and cannot be used. Please upload a clean replacement.",
        ),
        (
            "تعذر قبول مستند قمت برفعه",
            "لم يجتز المستند ({{docType}}) الذي رفعته الفحص الأمني ولا يمكن استخدامه. يرجى رفع نسخة بديلة سليمة.",
        ),
    )
}

/// `KYB_DOC_EXPIRING` (`kybNotifications.ts`).
#[must_use]
pub fn kyb_doc_expiring_notice() -> NoticeDefinition {
    crate::notices::bilingual_notice(
        "KYB_DOC_EXPIRING",
        ConfidentialityClass::Merchant,
        (
            "KYB document expiring: {{documentType}}",
            "Your KYB document {{documentType}} expires on {{expiresOn}}. Please upload a replacement before the expiry date.",
        ),
        (
            "قرب انتهاء وثيقة KYB: {{documentType}}",
            "تنتهي صلاحية وثيقة KYB من نوع {{documentType}} في {{expiresOn}}. يرجى رفع بديل قبل تاريخ الانتهاء.",
        ),
    )
}

/// `KYB_REVALIDATION_DUE` (`kybNotifications.ts`).
#[must_use]
pub fn kyb_revalidation_due_notice() -> NoticeDefinition {
    crate::notices::bilingual_notice(
        "KYB_REVALIDATION_DUE",
        ConfidentialityClass::Merchant,
        (
            "Periodic KYB re-verification due",
            "Periodic KYB re-verification is due for {{documentType}}. Please upload a current document.",
        ),
        (
            "موعد إعادة التحقق الدوري من KYB",
            "حان موعد إعادة التحقق الدوري من KYB لوثيقة {{documentType}}. يرجى رفع وثيقة حديثة.",
        ),
    )
}

/// `KYB_EXPIRED_SUSPENSION` (`kybNotifications.ts`).
#[must_use]
pub fn kyb_expired_suspension_notice() -> NoticeDefinition {
    crate::notices::bilingual_notice(
        "KYB_EXPIRED_SUSPENSION",
        ConfidentialityClass::Merchant,
        (
            "Account suspended: KYB document expired",
            "Your account is suspended because a required KYB document expired. Contact support to restore access.",
        ),
        (
            "تم تعليق الحساب: انتهت صلاحية وثيقة KYB",
            "تم تعليق حسابك لانتهاء صلاحية وثيقة KYB مطلوبة. يرجى التواصل مع الدعم لاستعادة الوصول.",
        ),
    )
}

/// `COMMISSION_RECEIVABLE_SETTLEMENT_DUE` (`commissionNotifications.ts`).
#[must_use]
pub fn commission_receivable_due_notice() -> NoticeDefinition {
    crate::notices::bilingual_notice(
        "COMMISSION_RECEIVABLE_SETTLEMENT_DUE",
        ConfidentialityClass::Merchant,
        (
            "Action needed: settle your outstanding platform commission",
            "Your outstanding platform commission of {{receivable}} {{currency}} is above your limit of {{ceiling}} {{currency}} and your wallet balance cannot cover it. Merchant-direct payments are paused until it is settled. They resume automatically once the amount is back under the limit.",
        ),
        (
            "إجراء مطلوب: تسوية عمولة المنصة المستحقة",
            "عمولة المنصة المستحقة عليك وقدرها {{receivable}} {{currency}} تجاوزت الحد المسموح {{ceiling}} {{currency}} ورصيد محفظتك لا يغطيها. تم إيقاف المدفوعات المباشرة إلى حين تسويتها، وتستأنف تلقائيا عند عودة المبلغ دون الحد.",
        ),
    )
}

/// `REGULATORY_REPORT_DRAFTED_NOTICE` (`RegulatoryReportWorker.ts:27-38`).
#[must_use]
pub fn regulatory_report_drafted_notice() -> NoticeDefinition {
    crate::notices::bilingual_notice(
        "REGULATORY_REPORT_DRAFTED",
        ConfidentialityClass::Internal,
        (
            "Regulatory report drafted: {{returnCode}} {{periodKey}}",
            "A draft of the {{returnCode}} report for {{periodKey}} is ready for review. It is due {{dueAt}}. Review it, complete the sections marked pending, then submit it for approval and file it.",
        ),
        (
            "تمت صياغة تقرير تنظيمي: {{returnCode}} {{periodKey}}",
            "مسودة التقرير {{returnCode}} للفترة {{periodKey}} جاهزة للمراجعة. موعد تقديمه {{dueAt}}. راجعها وأكمل الأقسام المعلّقة ثم قدّمها للموافقة وقم بتقديمها للجهة المختصة.",
        ),
    )
}

#[derive(Debug, Clone)]
struct UserContact {
    id: Uuid,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Debug, Clone)]
struct MerchantContact {
    id: Uuid,
    contact_email: Option<String>,
    contact_phone: Option<String>,
}

/// The merchant and its active `MERCHANT_ADMIN` in one statement (a read each before).
async fn load_merchant_with_admin(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<(MerchantContact, Option<UserContact>)>, WorkerError> {
    let row = sqlx::query(
        "SELECT m.id AS merchant_id, m.contact_email, m.contact_phone,
                u.id AS user_id, u.email AS user_email, u.phone AS user_phone
           FROM merchants m
           LEFT JOIN LATERAL (
                SELECT id, email, phone FROM users
                 WHERE merchant_id = m.id AND role = 'MERCHANT_ADMIN' AND status = 'ACTIVE'
                 ORDER BY created_at ASC LIMIT 1
           ) u ON TRUE
          WHERE m.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("notice merchant: {error}")))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let merchant = MerchantContact {
        id: row.get("merchant_id"),
        contact_email: row.get("contact_email"),
        contact_phone: row.get("contact_phone"),
    };
    let user_id: Option<Uuid> = row.get("user_id");
    let recipient = user_id.map(|id| UserContact {
        id,
        email: row.get("user_email"),
        phone: row.get("user_phone"),
    });
    Ok(Some((merchant, recipient)))
}

/// Queues one merchant notice with the family prefix in the unique event id.
///
/// `prefix` is `kyb` or `commission` in production. The signature mirrors
/// `queueKybNotification`/`queueCommissionNotification`: no user id means the merchant's active
/// `MERCHANT_ADMIN` is the recipient, and only IN_APP and EMAIL are used.
pub async fn queue_prefixed_merchant_notice(
    conn: &mut PgConnection,
    definition: &NoticeDefinition,
    prefix: &str,
    event_key: &str,
    payload: &Value,
    merchant_id: Uuid,
    cipher: Option<&dyn NoticeAddressCipher>,
) -> Result<u32, WorkerError> {
    crate::notices::ensure_notice_templates_cached(conn, definition).await?;
    let Some((merchant, recipient)) = load_merchant_with_admin(conn, merchant_id).await? else {
        return Ok(0);
    };
    let email = recipient
        .as_ref()
        .and_then(|user| user.email.as_deref())
        .filter(|value| has_real_address(Some(value)))
        .map(str::to_owned)
        .or_else(|| {
            merchant
                .contact_email
                .as_deref()
                .filter(|value| has_real_address(Some(value)))
                .map(str::to_owned)
        });
    let address = recipient
        .as_ref()
        .and_then(|user| user.email.clone())
        .or_else(|| recipient.as_ref().and_then(|user| user.phone.clone()))
        .or_else(|| merchant.contact_email.clone())
        .or_else(|| merchant.contact_phone.clone());
    let masked = mask_notice_address(address.as_deref());
    let mut rows: Vec<Value> = Vec::with_capacity(2);
    for channel in [NotificationChannel::InApp, NotificationChannel::Email] {
        if channel == NotificationChannel::Email && email.is_none() {
            continue;
        }
        let ciphertext = match channel {
            NotificationChannel::Email => match (&email, cipher) {
                (Some(value), Some(cipher)) => cipher.seal(value, NOTICE_ADDRESS_AAD)?,
                (Some(_), None) => {
                    warn!(
                        notice = definition.code,
                        "notice address cipher is not configured; skipping e-mail"
                    );
                    continue;
                }
                (None, _) => String::new(),
            },
            _ => String::new(),
        };
        let event_id = format!("{prefix}:{event_key}:{}", channel.as_str());
        let event_id: String = event_id.chars().take(MAX_EVENT_ID_LENGTH).collect();
        rows.push(serde_json::json!({
            "id": Uuid::now_v7().to_string(),
            "event_id": event_id,
            "recipient_user_id": recipient.as_ref().map(|user| user.id.to_string()),
            "recipient_merchant_id": merchant.id.to_string(),
            "address_masked": masked,
            "address_ciphertext": ciphertext,
            "template_code": definition.code,
            "channel": channel.as_str(),
            "lang": NotificationLang::En.as_str(),
            "payload": payload,
        }));
    }
    if rows.is_empty() {
        return Ok(0);
    }
    // One statement for both channel rows (an insert per channel before).
    let created = sqlx::query(
        "INSERT INTO notifications (
            id, created_at, updated_at, event_id, recipient_user_id, recipient_merchant_id,
            address_masked, address_ciphertext, template_code, channel, lang, payload_json,
            status, attempts
         )
         SELECT r.id, now(), now(), r.event_id, r.recipient_user_id, r.recipient_merchant_id,
                r.address_masked, r.address_ciphertext, r.template_code,
                r.channel::\"NotificationChannel\", r.lang::\"NotificationLang\", r.payload,
                'QUEUED', 0
           FROM jsonb_to_recordset($1::jsonb) AS r(
                id uuid, event_id text, recipient_user_id uuid, recipient_merchant_id uuid,
                address_masked text, address_ciphertext text, template_code text, channel text,
                lang text, payload jsonb)
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(Value::Array(rows))
    .execute(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("notice queue: {error}")))?
    .rows_affected();
    Ok(u32::try_from(created).unwrap_or(0))
}

/// `queueKybNotification` with the `kyb:` event prefix.
pub async fn queue_kyb_notice(
    conn: &mut PgConnection,
    definition: &NoticeDefinition,
    event_key: &str,
    payload: &Value,
    merchant_id: Uuid,
    cipher: Option<&dyn NoticeAddressCipher>,
) -> Result<u32, WorkerError> {
    queue_prefixed_merchant_notice(
        conn,
        definition,
        "kyb",
        event_key,
        payload,
        merchant_id,
        cipher,
    )
    .await
}

/// `queueCommissionNotification` with the `commission:` event prefix.
pub async fn queue_commission_notice(
    conn: &mut PgConnection,
    event_key: &str,
    payload: &Value,
    merchant_id: Uuid,
    cipher: Option<&dyn NoticeAddressCipher>,
) -> Result<u32, WorkerError> {
    queue_prefixed_merchant_notice(
        conn,
        &commission_receivable_due_notice(),
        "commission",
        event_key,
        payload,
        merchant_id,
        cipher,
    )
    .await
}

/// A sealed-address cipher that is a no-op: tests only.
#[derive(Debug, Default)]
pub struct PlainAddressCipher;

impl NoticeAddressCipher for PlainAddressCipher {
    fn seal(&self, address: &str, _associated_data: &str) -> Result<String, WorkerError> {
        Ok(format!("test-sealed:{address}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_notice_has_four_bilingual_templates() {
        for notice in [
            kyb_document_quarantined_notice(),
            kyb_doc_expiring_notice(),
            kyb_revalidation_due_notice(),
            kyb_expired_suspension_notice(),
            commission_receivable_due_notice(),
            regulatory_report_drafted_notice(),
        ] {
            assert_eq!(notice.templates.len(), 4, "{}", notice.code);
            assert!(notice
                .templates
                .iter()
                .any(|template| template.lang == NotificationLang::Ar));
            assert!(notice
                .templates
                .iter()
                .any(|template| template.channel == NotificationChannel::Email));
        }
    }

    #[test]
    fn the_quarantine_notice_never_names_the_detection() {
        let notice = kyb_document_quarantined_notice();
        for template in &notice.templates {
            let body = template.body.to_lowercase();
            assert!(!body.contains("eicar"));
            assert!(!body.contains("virus"));
            assert!(!body.contains("malware"));
            assert!(body.contains("{{doctype}}") || body.contains("المستند"));
        }
    }

    #[test]
    fn the_report_draft_notice_is_internal() {
        assert_eq!(
            regulatory_report_drafted_notice().audience,
            ConfidentialityClass::Internal
        );
    }
}
