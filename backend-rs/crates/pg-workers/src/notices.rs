//! Merchant and staff notices queued by the background automations
//! (`core-back/lib/automationNotices.ts`).
//!
//! [`queue_address_notice`] covers the address-only notices of `lib/communication/notices.ts`
//! (the `PLATFORM_ALERT_*` fallbacks): no user or merchant recipient, the destination sealed and
//! only its masked form stored.
//!
//! Every notice is queued on the notification outbox (rendered and sent by the outbox notification
//! worker) with a stable event id, so a repeated tick, a restart or a second node never sends it
//! twice. The helper only issues statements that cannot fail on a duplicate
//! (`ON CONFLICT DO NOTHING`), so it is safe INSIDE a database transaction.
//!
//! Tipping-off: the templates are `MERCHANT` or `INTERNAL` class and carry no compliance detail;
//! anything touching AML is never sent through here.
//!
//! Deviation from the TypeScript helper: sealing the recipient address is a Vault operation, and
//! `pg-workers` does not depend on `pg-crypto`. A caller that wants EMAIL or SMS delivery injects a
//! [`NoticeAddressCipher`]; without one, the in-app row is still queued (it has no address and stores
//! an empty ciphertext, exactly like TypeScript) and the addressed channel is skipped with a warning
//! instead of being queued undeliverable.

#![forbid(unsafe_code)]

use pg_types::generated::enums::{ConfidentialityClass, NotificationChannel, NotificationLang};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use tracing::warn;
use uuid::Uuid;

use crate::runtime::WorkerError;

/// The Vault associated data TypeScript uses for notification addresses.
pub const NOTICE_ADDRESS_AAD: &str = "notification-address";

/// Placeholder e-mails that are not real destinations (`automationNotices.ts:7-10`).
pub const PLACEHOLDER_ADDRESS_SUFFIXES: [&str; 2] = [
    "@pending.payment-gateway.local",
    "@invited.payment-gateway.local",
];

/// The maximum length of the unique `event_id` (`automationNotices.ts:191`).
pub const MAX_EVENT_ID_LENGTH: usize = 191;

/// One template of a notice (`NoticeTemplate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeTemplate {
    pub channel: NotificationChannel,
    pub lang: NotificationLang,
    pub subject: Option<&'static str>,
    pub body: &'static str,
}

/// A notice definition with its bilingual templates (`NoticeDefinition`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeDefinition {
    pub code: &'static str,
    pub audience: ConfidentialityClass,
    pub templates: Vec<NoticeTemplate>,
}

/// `bilingualNotice`: in-app and e-mail templates in English and Arabic.
#[must_use]
pub fn bilingual_notice(
    code: &'static str,
    audience: ConfidentialityClass,
    en: (&'static str, &'static str),
    ar: (&'static str, &'static str),
) -> NoticeDefinition {
    NoticeDefinition {
        code,
        audience,
        templates: vec![
            NoticeTemplate {
                channel: NotificationChannel::InApp,
                lang: NotificationLang::En,
                subject: None,
                body: en.1,
            },
            NoticeTemplate {
                channel: NotificationChannel::Email,
                lang: NotificationLang::En,
                subject: Some(en.0),
                body: en.1,
            },
            NoticeTemplate {
                channel: NotificationChannel::InApp,
                lang: NotificationLang::Ar,
                subject: None,
                body: ar.1,
            },
            NoticeTemplate {
                channel: NotificationChannel::Email,
                lang: NotificationLang::Ar,
                subject: Some(ar.0),
                body: ar.1,
            },
        ],
    }
}

/// `JOIN_REQUEST_DRAFT_EXPIRED_NOTICE` (`JoinRequestExpiryWorker.ts:11`).
#[must_use]
pub fn join_request_draft_expired_notice() -> NoticeDefinition {
    bilingual_notice(
        "JOIN_REQUEST_DRAFT_EXPIRED",
        ConfidentialityClass::Merchant,
        (
            "Your merchant application draft has expired",
            "Your merchant application draft was not submitted within {{days}} days and has expired. You can start a new application at any time.",
        ),
        (
            "انتهت صلاحية مسودة طلب الانضمام",
            "انتهت صلاحية مسودة طلب الانضمام الخاص بك لأنها لم تُرسل خلال {{days}} يوما. يمكنك بدء طلب جديد في أي وقت.",
        ),
    )
}

/// `JOIN_REQUEST_REVIEW_EXPIRED_NOTICE`.
#[must_use]
pub fn join_request_review_expired_notice() -> NoticeDefinition {
    bilingual_notice(
        "JOIN_REQUEST_REVIEW_EXPIRED",
        ConfidentialityClass::Merchant,
        (
            "Your merchant application has expired",
            "We could not complete the review of your merchant application in time and it has expired. Please submit a new application.",
        ),
        (
            "انتهت صلاحية طلب الانضمام",
            "لم نتمكن من إكمال مراجعة طلب الانضمام الخاص بك في الوقت المحدد وانتهت صلاحيته. يرجى تقديم طلب جديد.",
        ),
    )
}

/// `APPROVAL_EXPIRED_NOTICE` (`ExpiryHousekeepingWorker.ts`).
#[must_use]
pub fn approval_expired_notice() -> NoticeDefinition {
    bilingual_notice(
        "APPROVAL_REQUEST_EXPIRED",
        ConfidentialityClass::Internal,
        (
            "Your approval request expired",
            "Your approval request for {{subjectType}} {{subjectId}} was not decided before it expired. Submit it again if the change is still needed.",
        ),
        (
            "انتهت صلاحية طلب الموافقة",
            "انتهت صلاحية طلب الموافقة الخاص بك على {{subjectType}} {{subjectId}} قبل اتخاذ قرار بشأنه. قدّمه من جديد إذا كان التغيير لا يزال مطلوبا.",
        ),
    )
}

/// `STAFF_INVITATION_EXPIRED_NOTICE`.
#[must_use]
pub fn staff_invitation_expired_notice() -> NoticeDefinition {
    bilingual_notice(
        "STAFF_INVITATION_EXPIRED",
        ConfidentialityClass::Internal,
        (
            "A staff invitation expired",
            "The invitation for {{email}} expired before it was accepted. Invite the user again if access is still needed.",
        ),
        (
            "انتهت صلاحية دعوة موظف",
            "انتهت صلاحية الدعوة المرسلة إلى {{email}} قبل قبولها. أرسل دعوة جديدة إذا كان الوصول لا يزال مطلوبا.",
        ),
    )
}

/// `maskNoticeAddress`: a redacted address safe for storage and lists.
#[must_use]
pub fn mask_notice_address(value: Option<&str>) -> String {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return "merchant-contact".to_owned();
    };
    if let Some((local, domain)) = value.split_once('@') {
        let local: String = local.chars().take(2).collect();
        return format!("{local}***@{domain}");
    }
    let tail: String = {
        let chars: Vec<char> = value.chars().collect();
        let start = chars.len().saturating_sub(4);
        chars[start..].iter().collect()
    };
    format!("*******{tail}")
}

/// `hasRealAddress`: an address that is not a placeholder.
#[must_use]
pub fn has_real_address(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return false;
    };
    value.contains('@')
        && !PLACEHOLDER_ADDRESS_SUFFIXES
            .iter()
            .any(|suffix| value.ends_with(suffix))
}

/// Seals a notification address for the outbox worker.
///
/// The production implementation will call `pg_crypto` (Vault) with
/// [`NOTICE_ADDRESS_AAD`]; tests and dry environments can provide a passthrough.
pub trait NoticeAddressCipher: Send + Sync {
    fn seal(&self, address: &str, associated_data: &str) -> Result<String, WorkerError>;
}

/// One cached merchant read: the merchant row and its active admin, either may be absent.
type CachedMerchantContacts = (Option<MerchantContact>, Option<UserContact>);

/// A tick-scoped cache of the merchant/admin contacts [`queue_notice`] needs for the merchant
/// path. Keyed by merchant id; the owning worker clears it at the start of a tick, so one lookup
/// serves every merchant notice of that tick.
#[derive(Default)]
pub struct MerchantContactCache {
    entries: std::sync::Mutex<std::collections::HashMap<Uuid, CachedMerchantContacts>>,
    loads: std::sync::atomic::AtomicU64,
}

impl MerchantContactCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The merchant and its active `MERCHANT_ADMIN`, from the cache when this tick already asked.
    pub(crate) async fn contacts(
        &self,
        conn: &mut PgConnection,
        merchant_id: Uuid,
    ) -> Result<CachedMerchantContacts, WorkerError> {
        if let Some(found) = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&merchant_id)
            .cloned()
        {
            return Ok(found);
        }
        let loaded = load_merchant_with_admin(conn, merchant_id).await?;
        self.loads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(merchant_id, loaded.clone());
        Ok(loaded)
    }

    /// How many contact reads this cache has issued (the tick's statement count for its callers).
    #[cfg(test)]
    fn loads(&self) -> u64 {
        self.loads.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Drops every entry; call at the start of a tick.
    pub fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

/// The input of [`queue_notice`] (`QueueNoticeInput`).
pub struct QueueNoticeInput<'a> {
    pub definition: &'a NoticeDefinition,
    /// Unique per (subject, stage): the event id becomes `notice:<event_key>:<channel>`.
    pub event_key: &'a str,
    pub payload: Value,
    /// The recipient user; otherwise the merchant's active `MERCHANT_ADMIN`.
    pub user_id: Option<Uuid>,
    pub merchant_id: Option<Uuid>,
    /// Defaults to `[IN_APP, EMAIL]`.
    pub channels: Option<&'a [NotificationChannel]>,
    pub lang: NotificationLang,
    pub cipher: Option<&'a dyn NoticeAddressCipher>,
    /// The tick-scoped merchant contact cache (the merchant path only).
    pub merchant_cache: Option<&'a MerchantContactCache>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserContact {
    id: Uuid,
    email: Option<String>,
    phone: Option<String>,
    merchant_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MerchantContact {
    id: Uuid,
    contact_email: Option<String>,
    contact_phone: Option<String>,
}

/// `ensureNoticeTemplates`: four rows per definition, duplicate-safe.
pub async fn ensure_notice_templates(
    conn: &mut PgConnection,
    definitions: &[&NoticeDefinition],
) -> Result<(), WorkerError> {
    // One statement for every template of every definition (an insert per row before); the rows
    // travel as JSON through `jsonb_to_recordset` and the conflict clause is unchanged.
    let rows: Vec<Value> = definitions
        .iter()
        .flat_map(|definition| {
            definition.templates.iter().map(|template| {
                (
                    definition.code,
                    template,
                    confidentiality_str(definition.audience),
                )
            })
        })
        .map(|(code, template, class)| {
            serde_json::json!({
                "id": Uuid::now_v7().to_string(),
                "code": code,
                "channel": template.channel.as_str(),
                "lang": template.lang.as_str(),
                "subject": template.subject,
                "body": template.body,
                "class": class,
            })
        })
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO notification_templates (
            id, created_at, updated_at, code, channel, lang, subject_template, body_template,
            confidentiality_class, version, active
         )
         SELECT r.id, now(), now(), r.code, r.channel::\"NotificationChannel\",
                r.lang::\"NotificationLang\", r.subject, r.body,
                r.class::\"ConfidentialityClass\", 1, true
           FROM jsonb_to_recordset($1::jsonb) AS r(
                id uuid, code text, channel text, lang text, subject text, body text, class text)
         ON CONFLICT (code, channel, lang, version) DO NOTHING",
    )
    .bind(Value::Array(rows))
    .execute(&mut *conn)
    .await
    .map_err(notice_error)?;
    Ok(())
}

/// How long a successful template seed is trusted before it is repeated.
pub const TEMPLATE_SEED_TTL: std::time::Duration = std::time::Duration::from_secs(60);

fn template_seed_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<&'static str, std::time::Instant>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<&'static str, std::time::Instant>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// [`ensure_notice_templates`] with a short-lived memo: a code-owned definition's rows are seeded
/// once and the answer reused for [`TEMPLATE_SEED_TTL`], so a notice burst does not re-issue the
/// same idempotent insert for every subject. Returns whether this call actually seeded.
pub async fn ensure_notice_templates_cached(
    conn: &mut PgConnection,
    definition: &NoticeDefinition,
) -> Result<bool, WorkerError> {
    let fresh = {
        let cache = template_seed_cache()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache
            .get(definition.code)
            .is_some_and(|seeded| seeded.elapsed() < TEMPLATE_SEED_TTL)
    };
    if fresh {
        return Ok(false);
    }
    ensure_notice_templates(conn, &[definition]).await?;
    template_seed_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(definition.code, std::time::Instant::now());
    Ok(true)
}

/// Drops the template seed memo (tests, and an operator template edit).
pub fn reset_notice_template_seed_cache() {
    template_seed_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

fn confidentiality_str(class: ConfidentialityClass) -> &'static str {
    match class {
        ConfidentialityClass::Public => "PUBLIC",
        ConfidentialityClass::Merchant => "MERCHANT",
        ConfidentialityClass::Internal => "INTERNAL",
    }
}

async fn load_user(conn: &mut PgConnection, id: Uuid) -> Result<Option<UserContact>, WorkerError> {
    let row = sqlx::query("SELECT id, email, phone, merchant_id FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(notice_error)?;
    Ok(row.map(|row| UserContact {
        id: row.get("id"),
        email: row.get("email"),
        phone: row.get("phone"),
        merchant_id: row.get("merchant_id"),
    }))
}

/// The merchant and its active `MERCHANT_ADMIN` in one statement (a read each before).
async fn load_merchant_with_admin(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<(Option<MerchantContact>, Option<UserContact>), WorkerError> {
    let row = sqlx::query(
        "SELECT m.id AS merchant_id, m.contact_email, m.contact_phone,
                u.id AS user_id, u.email AS user_email, u.phone AS user_phone,
                u.merchant_id AS user_merchant_id
           FROM merchants m
           LEFT JOIN LATERAL (
                SELECT id, email, phone, merchant_id FROM users
                 WHERE merchant_id = m.id AND role = 'MERCHANT_ADMIN' AND status = 'ACTIVE'
                 ORDER BY created_at ASC LIMIT 1
           ) u ON TRUE
          WHERE m.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(notice_error)?;
    let Some(row) = row else {
        return Ok((None, None));
    };
    let merchant = MerchantContact {
        id: row.try_get("merchant_id").map_err(notice_error)?,
        contact_email: row.try_get("contact_email").map_err(notice_error)?,
        contact_phone: row.try_get("contact_phone").map_err(notice_error)?,
    };
    let user_id: Option<Uuid> = row.try_get("user_id").map_err(notice_error)?;
    let admin = match user_id {
        Some(id) => Some(UserContact {
            id,
            email: row.try_get("user_email").map_err(notice_error)?,
            phone: row.try_get("user_phone").map_err(notice_error)?,
            merchant_id: row.try_get("user_merchant_id").map_err(notice_error)?,
        }),
        None => None,
    };
    Ok((Some(merchant), admin))
}

/// The event id of one notice row (`notice:<event_key>:<channel>`, capped at
/// [`MAX_EVENT_ID_LENGTH`]), so every notice helper builds it the same way.
fn notice_event_id(event_key: &str, channel: NotificationChannel) -> String {
    let event_id = format!("notice:{event_key}:{}", channel.as_str());
    event_id.chars().take(MAX_EVENT_ID_LENGTH).collect()
}

/// Queues the notice; returns how many NEW notifications were created (0 on a repeat).
pub async fn queue_notice(
    conn: &mut PgConnection,
    input: &QueueNoticeInput<'_>,
) -> Result<u32, WorkerError> {
    ensure_notice_templates_cached(conn, input.definition).await?;
    let mut user = match input.user_id {
        Some(id) => load_user(conn, id).await?,
        None => None,
    };
    let merchant_id = input
        .merchant_id
        .or_else(|| user.as_ref().and_then(|user| user.merchant_id));
    let (merchant, admin) = match merchant_id {
        Some(id) => match input.merchant_cache {
            Some(cache) => cache.contacts(conn, id).await?,
            None => load_merchant_with_admin(conn, id).await?,
        },
        None => (None, None),
    };
    if user.is_none() {
        user = admin;
    }
    if user.is_none() && merchant.is_none() {
        return Ok(0);
    }
    let email = user
        .as_ref()
        .and_then(|user| user.email.as_deref())
        .filter(|value| has_real_address(Some(value)))
        .map(str::to_owned)
        .or_else(|| {
            merchant
                .as_ref()
                .and_then(|merchant| merchant.contact_email.as_deref())
                .filter(|value| has_real_address(Some(value)))
                .map(str::to_owned)
        });
    let phone = user
        .as_ref()
        .and_then(|user| user.phone.clone())
        .or_else(|| {
            merchant
                .as_ref()
                .and_then(|merchant| merchant.contact_phone.clone())
        });
    let default_channels = [NotificationChannel::InApp, NotificationChannel::Email];
    let channels = input.channels.unwrap_or(&default_channels);
    let mut rows: Vec<Value> = Vec::with_capacity(channels.len());
    for channel in channels {
        let address = match channel {
            NotificationChannel::Email => email.clone(),
            NotificationChannel::Sms => phone.clone(),
            NotificationChannel::InApp => None,
        };
        if matches!(
            channel,
            NotificationChannel::Email | NotificationChannel::Sms
        ) && address.is_none()
        {
            continue;
        }
        let ciphertext = match (&address, input.cipher) {
            (Some(address), Some(cipher)) => cipher.seal(address, NOTICE_ADDRESS_AAD)?,
            (Some(_), None) => {
                warn!(
                    notice = input.definition.code,
                    channel = channel.as_str(),
                    "notice address cipher is not configured; skipping the addressed channel"
                );
                continue;
            }
            (None, _) => String::new(),
        };
        let masked = match channel {
            NotificationChannel::InApp => "in-app".to_owned(),
            _ => mask_notice_address(address.as_deref()),
        };
        let event_id = notice_event_id(input.event_key, *channel);
        rows.push(serde_json::json!({
            "id": Uuid::now_v7().to_string(),
            "event_id": event_id,
            "recipient_user_id": user.as_ref().map(|user| user.id.to_string()),
            "recipient_merchant_id": merchant.as_ref().map(|merchant| merchant.id.to_string()),
            "address_masked": masked,
            "address_ciphertext": ciphertext,
            "template_code": input.definition.code,
            "channel": channel.as_str(),
            "lang": input.lang.as_str(),
            "payload": input.payload,
        }));
    }
    if rows.is_empty() {
        return Ok(0);
    }
    // One statement for every channel row (an insert per channel before); the rows travel as
    // JSON through `jsonb_to_recordset` and the conflict clause is unchanged.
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
    .map_err(notice_error)?
    .rows_affected();
    Ok(u32::try_from(created).unwrap_or(0))
}

/// One row [`queue_address_notice`] would insert, decided without touching the database.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AddressNoticeTarget<'a> {
    channel: NotificationChannel,
    /// The real destination; only ever sealed, never stored or logged in clear.
    address: Option<&'a str>,
    /// What the row stores in `address_masked`.
    masked: String,
}

/// An address longer than this is not a usable e-mail or phone number: the row is skipped instead
/// of sealing an unbounded value.
const MAX_NOTICE_ADDRESS_LENGTH: usize = 320;

/// The input of [`queue_address_notice`]: a notice with no staff or merchant recipient (the
/// `PLATFORM_ALERT_*` fallbacks of `queueCommunicationNotice` called without a `userId`).
pub struct AddressNoticeInput<'a> {
    pub definition: &'a NoticeDefinition,
    /// Unique per logical event: the event id becomes `notice:<event_key>:<channel>`.
    pub event_key: &'a str,
    pub email: Option<&'a str>,
    pub phone: Option<&'a str>,
    /// Channels to attempt; an addressed channel without a usable address is skipped.
    pub channels: &'a [NotificationChannel],
    pub lang: NotificationLang,
    pub cipher: Option<&'a dyn NoticeAddressCipher>,
}

/// `queueCommunicationNotice`'s row selection (`lib/communication/notices.ts:28-53`): in-app has no
/// address, e-mail needs a real address, SMS needs a non-empty phone. Order follows the request.
fn address_notice_targets<'a>(input: &AddressNoticeInput<'a>) -> Vec<AddressNoticeTarget<'a>> {
    let mut targets = Vec::with_capacity(input.channels.len());
    for channel in input.channels {
        let address = match channel {
            NotificationChannel::Email => input
                .email
                .filter(|email| has_real_address(Some(*email)))
                .filter(|email| email.len() <= MAX_NOTICE_ADDRESS_LENGTH),
            NotificationChannel::Sms => input
                .phone
                .filter(|phone| !phone.is_empty())
                .filter(|phone| phone.len() <= MAX_NOTICE_ADDRESS_LENGTH),
            NotificationChannel::InApp => None,
        };
        if matches!(
            channel,
            NotificationChannel::Email | NotificationChannel::Sms
        ) && address.is_none()
        {
            continue;
        }
        let masked = match channel {
            NotificationChannel::InApp => "in-app".to_owned(),
            _ => mask_notice_address(address),
        };
        targets.push(AddressNoticeTarget {
            channel: *channel,
            address,
            masked,
        });
    }
    targets
}

/// Queues a notice for an address that has no `users` or `merchants` row (the
/// `PLATFORM_ALERT_SMS` / `PLATFORM_ALERT_EMAIL` fallbacks). Both recipient ids are `NULL`; the
/// real destination is sealed with [`NOTICE_ADDRESS_AAD`] and only the masked form is stored.
///
/// A channel whose address is missing, is a placeholder or exceeds `MAX_NOTICE_ADDRESS_LENGTH` is
/// skipped. Without a [`NoticeAddressCipher`] an addressed channel is skipped with a warning rather
/// than queued undeliverable (the in-app row needs no cipher). Duplicate-safe
/// (`ON CONFLICT (event_id) DO NOTHING`), so a repeated tick never queues a second row.
///
/// # Errors
/// A template or notification insert failed, or the cipher could not seal an address. The error
/// never contains the address.
pub async fn queue_address_notice(
    conn: &mut PgConnection,
    input: &AddressNoticeInput<'_>,
) -> Result<u32, WorkerError> {
    ensure_notice_templates_cached(conn, input.definition).await?;
    let mut rows: Vec<Value> = Vec::new();
    for target in address_notice_targets(input) {
        let ciphertext = match (target.address, input.cipher) {
            (Some(address), Some(cipher)) => cipher.seal(address, NOTICE_ADDRESS_AAD)?,
            (Some(_), None) => {
                warn!(
                    notice = input.definition.code,
                    channel = target.channel.as_str(),
                    "notice address cipher is not configured; skipping the addressed channel"
                );
                continue;
            }
            (None, _) => String::new(),
        };
        let event_id = notice_event_id(input.event_key, target.channel);
        rows.push(serde_json::json!({
            "id": Uuid::now_v7().to_string(),
            "event_id": event_id,
            "address_masked": target.masked,
            "address_ciphertext": ciphertext,
            "template_code": input.definition.code,
            "channel": target.channel.as_str(),
            "lang": input.lang.as_str(),
            "payload": {},
        }));
    }
    if rows.is_empty() {
        return Ok(0);
    }
    // One statement for every target row (an insert per target before).
    let created = sqlx::query(
        "INSERT INTO notifications (
            id, created_at, updated_at, event_id, recipient_user_id, recipient_merchant_id,
            address_masked, address_ciphertext, template_code, channel, lang, payload_json,
            status, attempts
         )
         SELECT r.id, now(), now(), r.event_id, NULL, NULL, r.address_masked,
                r.address_ciphertext, r.template_code, r.channel::\"NotificationChannel\",
                r.lang::\"NotificationLang\", r.payload, 'QUEUED', 0
           FROM jsonb_to_recordset($1::jsonb) AS r(
                id uuid, event_id text, address_masked text, address_ciphertext text,
                template_code text, channel text, lang text, payload jsonb)
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(Value::Array(rows))
    .execute(&mut *conn)
    .await
    .map_err(notice_error)?
    .rows_affected();
    Ok(u32::try_from(created).unwrap_or(0))
}

fn notice_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("notice: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cache's contract for its owning workers: one contact read per merchant per tick,
    /// regardless of how many notices that merchant gets (a KYB batch scans several documents of
    /// one merchant; the join-request pass can touch the same merchant twice).
    #[tokio::test]
    async fn merchant_contact_cache_issues_one_load_per_merchant_per_tick() {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let Ok(pool) = sqlx::PgPool::connect(&url).await else {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}");
            return;
        };
        let suffix = Uuid::now_v7().simple().to_string();
        let first_id = Uuid::now_v7();
        let second_id = Uuid::now_v7();
        let email = format!("loads-{suffix}@example.test");
        for (merchant_id, name) in [
            (first_id, format!("Cache Loads One {suffix}")),
            (second_id, format!("Cache Loads Two {suffix}")),
        ] {
            sqlx::query(
                "INSERT INTO merchants
                   (id, updated_at, legal_name, trade_name, status, kyb_status, risk_tier,
                    onboarding_channel, country, contact_email, negative_balance_ceiling)
                 VALUES ($1, now(), $2, $2, 'ACTIVE', 'VERIFIED', 'STANDARD', 'SELF_SERVICE', 'LY', $3, 0)",
            )
            .bind(merchant_id)
            .bind(name)
            .bind(&email)
            .execute(&pool)
            .await
            .expect("insert merchant");
        }
        let mut conn = pool.acquire().await.expect("connection");
        let cache = MerchantContactCache::new();
        let first = cache.contacts(&mut conn, first_id).await.expect("first");
        let first_again = cache
            .contacts(&mut conn, first_id)
            .await
            .expect("first again");
        assert_eq!(first, first_again, "the second notice reuses the entry");
        assert_eq!(cache.loads(), 1, "one read for two notices of one merchant");
        let direct = load_merchant_with_admin(&mut conn, first_id)
            .await
            .expect("direct");
        assert_eq!(first, direct, "the cached record equals the direct load");
        let second = cache.contacts(&mut conn, second_id).await.expect("second");
        assert_eq!(cache.loads(), 2, "another merchant is its own read");
        assert_ne!(first, second, "each merchant keeps its own record");
        cache.contacts(&mut conn, first_id).await.expect("hit");
        assert_eq!(cache.loads(), 2, "a repeat still does not read");
        cache.clear();
        cache.contacts(&mut conn, first_id).await.expect("new tick");
        assert_eq!(cache.loads(), 3, "a tick boundary reads again");
        for merchant_id in [first_id, second_id] {
            let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
                .bind(merchant_id)
                .execute(&mut *conn)
                .await;
        }
    }

    #[tokio::test]
    async fn merchant_contacts_cache_matches_the_direct_load_and_requeue_is_idempotent() {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let Ok(pool) = sqlx::PgPool::connect(&url).await else {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}");
            return;
        };
        let suffix = Uuid::now_v7().simple().to_string();
        let merchant_id = Uuid::now_v7();
        let user_id = Uuid::now_v7();
        let email = format!("cache-{suffix}@example.test");
        let event_key = format!("cachetest-{suffix}");
        let event_pattern = format!("notice:{event_key}:%");
        sqlx::query(
            "INSERT INTO merchants
               (id, updated_at, legal_name, trade_name, status, kyb_status, risk_tier,
                onboarding_channel, country, contact_email, negative_balance_ceiling)
             VALUES ($1, now(), $2, $2, 'ACTIVE', 'VERIFIED', 'STANDARD', 'SELF_SERVICE', 'LY', $3, 0)",
        )
        .bind(merchant_id)
        .bind(format!("Cache Fixture {suffix}"))
        .bind(&email)
        .execute(&pool)
        .await
        .expect("insert merchant");
        sqlx::query(
            "INSERT INTO users (id, updated_at, email, role, authorities_map, status, merchant_id)
             VALUES ($1, now(), $2, 'MERCHANT_ADMIN', '[]'::jsonb, 'ACTIVE', $3)",
        )
        .bind(user_id)
        .bind(&email)
        .bind(merchant_id)
        .execute(&pool)
        .await
        .expect("insert merchant admin");
        let cache = MerchantContactCache::new();
        let definition = crate::compliance_workers::notify::commission_receivable_due_notice();
        let mut conn = pool.acquire().await.expect("connection");
        let input = QueueNoticeInput {
            definition: &definition,
            event_key: &event_key,
            payload: serde_json::json!({ "receivable": "1.0000" }),
            user_id: None,
            merchant_id: Some(merchant_id),
            channels: None,
            lang: NotificationLang::En,
            cipher: None,
            merchant_cache: Some(&cache),
        };
        let created = queue_notice(&mut conn, &input).await.expect("queue once");
        assert!(created >= 1, "the in-app row is queued");
        let again = queue_notice(&mut conn, &input).await.expect("queue twice");
        assert_eq!(again, 0, "the event id makes a repeat a no-op");
        let direct = load_merchant_with_admin(&mut conn, merchant_id)
            .await
            .expect("direct contacts");
        let cached = cache
            .contacts(&mut conn, merchant_id)
            .await
            .expect("cached contacts");
        let cached_again = cache
            .contacts(&mut conn, merchant_id)
            .await
            .expect("cached contacts again");
        assert_eq!(direct, cached, "cached equals the direct load");
        assert_eq!(cached, cached_again, "a warm entry is stable");
        // A deleted admin stays visible to a warm tick cache and disappears after a clear.
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user_id)
            .execute(&mut *conn)
            .await
            .expect("delete admin");
        let warm = cache
            .contacts(&mut conn, merchant_id)
            .await
            .expect("warm contacts");
        assert_eq!(warm, cached, "the tick keeps the contact it already read");
        cache.clear();
        let cold = cache
            .contacts(&mut conn, merchant_id)
            .await
            .expect("cold contacts");
        assert!(cold.1.is_none(), "after a clear the deleted admin is gone");
        let _ = sqlx::query("DELETE FROM notifications WHERE event_id LIKE $1")
            .bind(&event_pattern)
            .execute(&mut *conn)
            .await;
        let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .execute(&mut *conn)
            .await;
    }

    #[tokio::test]
    async fn template_seeds_are_memoised_and_reset() {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let Ok(pool) = sqlx::PgPool::connect(&url).await else {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}");
            return;
        };
        // A unique code keeps the process-wide memo away from the shared definitions.
        let code: &'static str =
            Box::leak(format!("TEST_MEMO_{}", Uuid::now_v7().simple()).into_boxed_str());
        let definition = bilingual_notice(
            code,
            ConfidentialityClass::Internal,
            ("Subject", "Body"),
            ("موضوع", "نص"),
        );
        reset_notice_template_seed_cache();
        let Ok(mut conn) = pool.acquire().await else {
            return;
        };
        async fn count(conn: &mut sqlx::PgConnection, code: &str) -> Result<i64, sqlx::Error> {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*)::bigint FROM notification_templates WHERE code = $1",
            )
            .bind(code)
            .fetch_one(conn)
            .await
        }
        assert!(
            ensure_notice_templates_cached(&mut conn, &definition)
                .await
                .expect("cold seed"),
            "the first call seeds"
        );
        assert_eq!(count(&mut conn, code).await.expect("rows"), 4);
        assert!(
            !ensure_notice_templates_cached(&mut conn, &definition)
                .await
                .expect("warm memo"),
            "the second call reuses the memo"
        );
        // Removing the rows does not make the memo re-seed before the TTL.
        sqlx::query("DELETE FROM notification_templates WHERE code = $1")
            .bind(code)
            .execute(&mut *conn)
            .await
            .expect("delete templates");
        assert!(
            !ensure_notice_templates_cached(&mut conn, &definition)
                .await
                .expect("warm memo after delete"),
            "a warm memo skips the seed"
        );
        assert_eq!(count(&mut conn, code).await.expect("rows"), 0);
        // A reset seeds again (operator template edit or a new process).
        reset_notice_template_seed_cache();
        assert!(
            ensure_notice_templates_cached(&mut conn, &definition)
                .await
                .expect("seed after reset"),
            "a reset seeds again"
        );
        assert_eq!(count(&mut conn, code).await.expect("rows"), 4);
        let _ = sqlx::query("DELETE FROM notification_templates WHERE code = $1")
            .bind(code)
            .execute(&mut *conn)
            .await;
        reset_notice_template_seed_cache();
    }

    #[test]
    fn masked_addresses_never_contain_the_full_local_part() {
        assert_eq!(
            mask_notice_address(Some("merchant@example.com")),
            "me***@example.com"
        );
        assert_eq!(mask_notice_address(Some("+218912345678")), "*******5678");
        assert_eq!(mask_notice_address(None), "merchant-contact");
    }

    #[test]
    fn placeholder_addresses_are_not_real() {
        assert!(has_real_address(Some("ops@example.com")));
        assert!(!has_real_address(Some("x@pending.payment-gateway.local")));
        assert!(!has_real_address(Some("x@invited.payment-gateway.local")));
        assert!(!has_real_address(Some("")));
        assert!(!has_real_address(None));
    }

    #[test]
    fn a_bilingual_notice_has_four_templates() {
        let notice = join_request_draft_expired_notice();
        assert_eq!(notice.templates.len(), 4);
        assert_eq!(notice.audience, ConfidentialityClass::Merchant);
        assert!(notice
            .templates
            .iter()
            .any(|template| template.lang == NotificationLang::Ar
                && template.channel == NotificationChannel::Email));
        assert!(notice.templates[0].body.contains("{{days}}"));
    }

    fn address_input<'a>(
        definition: &'a NoticeDefinition,
        email: Option<&'a str>,
        phone: Option<&'a str>,
        channels: &'a [NotificationChannel],
    ) -> AddressNoticeInput<'a> {
        AddressNoticeInput {
            definition,
            event_key: "communication-alert:2026-11-30:env-sms",
            email,
            phone,
            channels,
            lang: NotificationLang::En,
            cipher: None,
        }
    }

    #[test]
    fn address_notices_only_target_channels_with_a_usable_address() {
        let definition = approval_expired_notice();
        let channels = [
            NotificationChannel::InApp,
            NotificationChannel::Sms,
            NotificationChannel::Email,
        ];

        let input = address_input(
            &definition,
            Some("ops@example.test"),
            Some("+218910000000"),
            &channels,
        );
        let targets = address_notice_targets(&input);
        assert_eq!(targets.len(), 3);
        // In-app needs no address and is always first when requested.
        assert_eq!(targets[0].channel, NotificationChannel::InApp);
        assert!(targets[0].address.is_none());
        assert_eq!(targets[0].masked, "in-app");
        // The real addresses are only carried for sealing; the row keeps the masked form.
        assert_eq!(targets[1].address, Some("+218910000000"));
        assert_eq!(targets[1].masked, "*******0000");
        assert_eq!(targets[2].address, Some("ops@example.test"));
        assert_eq!(targets[2].masked, "op***@example.test");

        // Without an address only the in-app channel remains.
        let input = address_input(&definition, None, None, &channels);
        let targets = address_notice_targets(&input);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].channel, NotificationChannel::InApp);

        // A placeholder e-mail and an empty phone are not usable destinations.
        let input = address_input(
            &definition,
            Some("x@invited.payment-gateway.local"),
            Some(""),
            &channels,
        );
        assert_eq!(address_notice_targets(&input).len(), 1);

        // An over-long address is refused instead of sealed.
        let oversized = format!("{}@example.test", "a".repeat(MAX_NOTICE_ADDRESS_LENGTH));
        let input = address_input(
            &definition,
            Some(oversized.as_str()),
            Some("+218910000000"),
            &channels,
        );
        let targets = address_notice_targets(&input);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[1].channel, NotificationChannel::Sms);

        // An e-mail-only request without an e-mail queues nothing at all.
        let only_email = [NotificationChannel::Email];
        let input = address_input(&definition, None, Some("+218910000000"), &only_email);
        assert!(address_notice_targets(&input).is_empty());

        // The same oversized address alone is refused even though it parses as an address.
        assert!(has_real_address(Some(oversized.as_str())));
        let input = address_input(&definition, Some(oversized.as_str()), None, &only_email);
        assert!(address_notice_targets(&input).is_empty());
    }

    #[test]
    fn address_notice_event_ids_are_stable_and_channel_scoped() {
        let sms = notice_event_id(
            "communication-alert:2026-11-30:env-sms",
            NotificationChannel::Sms,
        );
        assert_eq!(sms, "notice:communication-alert:2026-11-30:env-sms:SMS");
        // A re-tick on the same UTC day must produce the same dedupe key.
        assert_eq!(
            sms,
            notice_event_id(
                "communication-alert:2026-11-30:env-sms",
                NotificationChannel::Sms
            ),
            "the same day and event must dedupe"
        );
        // Channel, day and recipient marker are all part of the key.
        assert_ne!(
            sms,
            notice_event_id(
                "communication-alert:2026-11-30:env-sms",
                NotificationChannel::Email
            )
        );
        assert_ne!(
            sms,
            notice_event_id(
                "communication-alert:2026-12-01:env-sms",
                NotificationChannel::Sms
            )
        );
        assert_ne!(
            sms,
            notice_event_id(
                "communication-alert:2026-11-30:env-email",
                NotificationChannel::Sms
            )
        );

        // The event id column is bounded at 191 characters.
        let long_key = "k".repeat(MAX_EVENT_ID_LENGTH * 2);
        let capped = notice_event_id(&long_key, NotificationChannel::InApp);
        assert_eq!(capped.chars().count(), MAX_EVENT_ID_LENGTH);
        assert!(capped.starts_with("notice:"));
    }
}
