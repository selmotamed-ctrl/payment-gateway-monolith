//! Notification templates, rendering and the delivery transports.
//!
//! Ports `core-back/engine/notifications/NotificationTransport.ts`,
//! `core-back/engine/notifications/CommunicationTransport.ts`,
//! `core-back/engine/compliance/tippingOff.ts` (through `pg-domain-comms`),
//! `core-back/lib/communication/{settings,policy}.ts` and the delivery half of
//! `core-back/engine/workers/OutboxNotificationWorker.ts`.
//!
//! Rules carried over from TS:
//!
//! - the template of a notification is re-checked for the no-tipping-off rule before it is rendered
//!   and again by the transport, so no transport can send a message whose template references AML
//!   variables outside the `INTERNAL` class;
//! - the payload of an `INTERNAL` template is never logged and a code/token ciphertext is opened
//!   only for delivery;
//! - the recipient address is resolved from the sealed address, then from the user row, then from
//!   the merchant contact, and a masked address is never used as a destination;
//! - SMTP security modes map to `TLS` (implicit), `STARTTLS` (required upgrade) and `NONE`, and
//!   `allowInsecure` disables certificate verification (development only);
//! - the SMS webhook body is the exact `pg_domain_comms::SmsPayload` JSON, signed with
//!   `x-notification-signature` and carrying `x-notification-delivery-id`.
//!
//! Deviation (reported with the task): the HTTP write itself is a port
//! ([`SmsSender`], [`LegacyWebhookSender`]). `reqwest` is not a dependency of `pg-workers`, and
//! `pg-egress` exposes a gateway executor rather than a generic pinned POST. The bytes, signatures,
//! headers and timeout are produced here; the caller supplies the socket.

#![forbid(unsafe_code)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use pg_crypto::digest::{encode_output, hmac_sha256};
use pg_crypto::vault::EnvironmentKeyResolver;
use pg_crypto::{OutputEncoding, Vault};
use pg_domain_comms::sms::{
    derive_notification_webhook_secret, LegacyNotificationPayload, LegacyNotificationWebhook,
    SmsPayload, DEFAULT_NOTIFICATION_WEBHOOK_TIMEOUT_MS, NOTIFICATION_DELIVERY_HEADER,
    NOTIFICATION_SIGNATURE_HEADER,
};
use pg_domain_comms::{
    render_template, should_send_sms, ConfidentialityClass, NotificationLocale, SmsMode,
};
use serde_json::{Map, Value};
use sqlx::{PgConnection, PgPool, Row};
use tracing::{info, warn};
use uuid::Uuid;

use crate::notices::NoticeAddressCipher;
use crate::runtime::WorkerError;

/// The Vault associated data of a notification address (`automationNotices.ts` / `mfaChallenges.ts`).
pub const NOTIFICATION_ADDRESS_KEY: &str = "notification-address";

/// `DEFAULT_NOTIFICATION_WEBHOOK_TIMEOUT_MS`.
pub const LEGACY_WEBHOOK_TIMEOUT_MS: u64 = DEFAULT_NOTIFICATION_WEBHOOK_TIMEOUT_MS;

/// The channel of a notification row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationChannelKind {
    Email,
    Sms,
    InApp,
}

impl NotificationChannelKind {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "EMAIL" | "Email" | "email" => Some(Self::Email),
            "SMS" | "Sms" | "sms" => Some(Self::Sms),
            "IN_APP" | "InApp" | "in_app" => Some(Self::InApp),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Email => "EMAIL",
            Self::Sms => "SMS",
            Self::InApp => "IN_APP",
        }
    }

    #[must_use]
    pub const fn is_external(self) -> bool {
        matches!(self, Self::Email | Self::Sms)
    }
}

/// `NotificationLang` as a delivery-time value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationLanguage {
    En,
    Ar,
}

impl NotificationLanguage {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        NotificationLocale::from_wire(raw).map(|locale| match locale {
            NotificationLocale::En => Self::En,
            NotificationLocale::Ar => Self::Ar,
        })
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::Ar => "AR",
        }
    }

    #[must_use]
    pub const fn locale(self) -> NotificationLocale {
        match self {
            Self::En => NotificationLocale::En,
            Self::Ar => NotificationLocale::Ar,
        }
    }
}

/// One `notifications` row as the delivery needs it.
#[derive(Debug, Clone)]
pub struct NotificationRow {
    pub id: Uuid,
    pub event_id: String,
    pub recipient_user_id: Option<Uuid>,
    pub recipient_merchant_id: Option<Uuid>,
    pub address_masked: String,
    pub address_ciphertext: String,
    pub template_code: String,
    pub channel: NotificationChannelKind,
    pub lang: NotificationLanguage,
    pub payload_json: Value,
    pub attempts: i32,
}

/// One `notification_templates` row (`NotificationTemplateRow`).
#[derive(Debug, Clone)]
pub struct NotificationTemplateRow {
    pub code: String,
    pub channel: NotificationChannelKind,
    pub lang: NotificationLanguage,
    pub subject_template: Option<String>,
    pub body_template: String,
    pub confidentiality_class: ConfidentialityClass,
}

/// A rendered message (`RenderedNotification`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedNotification {
    pub subject: Option<String>,
    pub body: String,
    pub template_code: String,
    pub confidentiality_class: ConfidentialityClass,
    pub subject_template: Option<String>,
    pub body_template: String,
}

/// `NotificationDeliveryStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryStatus {
    Delivered,
    Sent,
    Failed,
}

impl DeliveryStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Delivered => "DELIVERED",
            Self::Sent => "SENT",
            Self::Failed => "FAILED",
        }
    }
}

/// `NotificationDeliveryResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryResult {
    pub status: DeliveryStatus,
    pub provider_message_id: Option<String>,
    pub error: Option<String>,
    /// Configuration made the failure permanent; retrying cannot help.
    pub permanent: bool,
}

impl DeliveryResult {
    #[must_use]
    pub fn delivered(provider_message_id: Option<String>) -> Self {
        Self {
            status: DeliveryStatus::Delivered,
            provider_message_id,
            error: None,
            permanent: false,
        }
    }

    #[must_use]
    pub fn sent(provider_message_id: Option<String>) -> Self {
        Self {
            status: DeliveryStatus::Sent,
            provider_message_id,
            error: None,
            permanent: false,
        }
    }

    #[must_use]
    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            status: DeliveryStatus::Failed,
            provider_message_id: None,
            error: Some(error.into()),
            permanent: false,
        }
    }

    #[must_use]
    pub fn permanent(error: impl Into<String>) -> Self {
        Self {
            status: DeliveryStatus::Failed,
            provider_message_id: None,
            error: Some(error.into()),
            permanent: true,
        }
    }

    #[must_use]
    pub fn is_failed(&self) -> bool {
        self.status == DeliveryStatus::Failed
    }
}

/// An address can be sealed for the outbox and opened at delivery time.
pub trait NotificationAddressVault: Send + Sync {
    fn seal(&self, address: &str, associated_data: &str) -> Result<String, WorkerError>;
    fn open(&self, ciphertext: &str) -> Option<String>;

    /// Opens a row-bound Vault v2 ciphertext (`VAULT_V2_BOUND_AAD_ENABLED`).
    ///
    /// The default ignores the row context and calls [`Self::open`], which is correct for a vault
    /// without row-bound AAD. [`ProcessVault`] overrides it: when the flag is on it decrypts with
    /// `VaultAadContext::new(table, column, row_id)` (the same context the writer used) and only
    /// falls back to the unbound read for ciphertext written before the flag was enabled.
    fn open_bound(
        &self,
        table: &str,
        column: &str,
        row_id: &str,
        ciphertext: &str,
    ) -> Option<String> {
        let _ = (table, column, row_id);
        self.open(ciphertext)
    }

    /// Seals a value bound to a specific row context (`VAULT_V2_BOUND_AAD_ENABLED`).
    ///
    /// The default ignores the row context and calls [`Self::seal`], matching [`Self::open_bound`]
    /// for vaults without row-bound AAD. [`ProcessVault`] overrides it so fanned-out rows can
    /// re-seal copied secrets to the destination row's id before insert.
    fn seal_row_bound(
        &self,
        plaintext: &str,
        key_id: &str,
        table: &str,
        column: &str,
        row_id: &str,
    ) -> Option<String> {
        let _ = (table, column, row_id);
        self.seal(plaintext, key_id).ok()
    }
}

/// The production Vault, built from `KMS_KEYS_JSON` / `KMS_MASTER_KEY`.
pub struct ProcessVault {
    vault: Vault<EnvironmentKeyResolver>,
}

impl std::fmt::Debug for ProcessVault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ProcessVault(<redacted>)")
    }
}

impl Default for ProcessVault {
    fn default() -> Self {
        Self::from_process_env()
    }
}

impl ProcessVault {
    #[must_use]
    pub fn from_process_env() -> Self {
        Self {
            vault: Vault::new(EnvironmentKeyResolver::from_process_env()),
        }
    }

    /// Builds a vault from an explicit key map (tests and embedders).
    ///
    /// The map is the same one [`EnvironmentKeyResolver`] takes (`KMS_KEYS_JSON`, `KMS_MASTER_KEY`
    /// and the `VAULT_V2_*` switches); `from_process_env` is the production path.
    #[must_use]
    pub fn from_map(values: std::collections::BTreeMap<String, String>) -> Self {
        Self {
            vault: Vault::new(EnvironmentKeyResolver::from_map(values)),
        }
    }

    /// The bound-AAD switch (`VAULT_V2_BOUND_AAD_ENABLED`).
    #[must_use]
    pub fn bound_aad_enabled(&self) -> bool {
        self.vault.bound_aad_enabled()
    }

    /// Seals with the row context when `VAULT_V2_BOUND_AAD_ENABLED` is on, unbound otherwise.
    ///
    /// Mirror of the writer (`seal_notification_secret` in the auth routes): the column string is
    /// `address_ciphertext` or `payload_json.<field>Ciphertext`, and the row id is the notification
    /// id, so the delivery reader can supply exactly the same context.
    #[must_use]
    pub fn seal_bound(
        &self,
        plaintext: &str,
        key_id: &str,
        table: &str,
        column: &str,
        row_id: &str,
    ) -> Option<String> {
        if !self.vault.bound_aad_enabled() {
            return self.encrypt(plaintext, key_id);
        }
        let context = pg_crypto::vault_v2::VaultAadContext::new(table, column, row_id);
        self.vault
            .encrypt_secret_bound(plaintext, key_id, context)
            .ok()
    }

    #[must_use]
    pub fn encrypt(&self, plaintext: &str, key_id: &str) -> Option<String> {
        self.vault.encrypt_secret(plaintext, key_id).ok()
    }

    /// `openMfaCode`: the key id travels inside the payload, so one opener serves every AAD.
    #[must_use]
    pub fn decrypt(&self, payload: &str) -> Option<String> {
        self.vault.decrypt_secret(payload).ok()
    }

    /// Opens a row-bound ciphertext (`VAULT_V2_BOUND_AAD_ENABLED`).
    ///
    /// A bound ciphertext from another row (or another column) fails authentication; an unbound
    /// ciphertext written before the flag is still readable through the unbound fallback.
    #[must_use]
    pub fn decrypt_bound(
        &self,
        payload: &str,
        table: &str,
        column: &str,
        row_id: &str,
    ) -> Option<String> {
        if !self.vault.bound_aad_enabled() {
            return self.decrypt(payload);
        }
        let context = pg_crypto::vault_v2::VaultAadContext::new(table, column, row_id);
        match self.vault.decrypt_secret_bound(payload, context) {
            Ok(plaintext) => Some(plaintext),
            // Legacy unbound v2/v1 rows: readable, but a bound ciphertext never takes this path
            // because its AAD no longer matches after a row swap.
            Err(_) => self.decrypt(payload),
        }
    }
}

impl NotificationAddressVault for ProcessVault {
    fn seal(&self, address: &str, associated_data: &str) -> Result<String, WorkerError> {
        self.vault
            .encrypt_secret(address, associated_data)
            .map_err(|error| WorkerError::Failed(format!("vault: {error}")))
    }

    fn open(&self, ciphertext: &str) -> Option<String> {
        self.vault.decrypt_secret(ciphertext).ok()
    }

    fn open_bound(
        &self,
        table: &str,
        column: &str,
        row_id: &str,
        ciphertext: &str,
    ) -> Option<String> {
        self.decrypt_bound(ciphertext, table, column, row_id)
    }

    fn seal_row_bound(
        &self,
        plaintext: &str,
        key_id: &str,
        table: &str,
        column: &str,
        row_id: &str,
    ) -> Option<String> {
        ProcessVault::seal_bound(self, plaintext, key_id, table, column, row_id)
    }
}

/// Adapter so [`ProcessVault`] can be the notice cipher of the automations.
pub struct VaultNoticeCipher {
    vault: ProcessVault,
}

impl Default for VaultNoticeCipher {
    fn default() -> Self {
        Self::new()
    }
}

impl VaultNoticeCipher {
    #[must_use]
    pub fn new() -> Self {
        Self {
            vault: ProcessVault::from_process_env(),
        }
    }
}

impl NoticeAddressCipher for VaultNoticeCipher {
    fn seal(&self, address: &str, associated_data: &str) -> Result<String, WorkerError> {
        self.vault.seal(address, associated_data)
    }
}

/// `maskEmailAddress`.
#[must_use]
pub fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        None => {
            if email.is_empty() {
                String::new()
            } else {
                format!("{}***", prefix(email, 2))
            }
        }
        Some((local, domain)) => format!("{}***@{domain}", prefix(local, 2)),
    }
}

/// `maskPhoneNumber`.
#[must_use]
pub fn mask_phone(phone: &str) -> String {
    let clean: String = phone
        .chars()
        .filter(|character| character.is_ascii_digit() || *character == '+')
        .collect();
    if clean.chars().count() >= 4 {
        let tail: String = clean
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("*******{tail}")
    } else {
        "*******".to_owned()
    }
}

fn prefix(value: &str, count: usize) -> String {
    value.chars().take(count).collect()
}

/// `hasRealEmail`: a deliverable address that is not a mask or a placeholder.
#[must_use]
pub fn has_real_email(email: Option<&str>) -> bool {
    let value = email.unwrap_or("").trim().to_lowercase();
    if !value.contains('@') || value.contains("***") {
        return false;
    }
    !value.ends_with(".local") && !value.ends_with(".internal")
}

/// `hasRealAddress`: the placeholder suffixes of `automationNotices.ts`.
#[must_use]
pub fn has_real_address(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return false;
    };
    value.contains('@')
        && !crate::notices::PLACEHOLDER_ADDRESS_SUFFIXES
            .iter()
            .any(|suffix| value.ends_with(suffix))
}

/// `SMTP_SECURITY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpSecurity {
    Tls,
    StartTls,
    None,
}

impl SmtpSecurity {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_uppercase().as_str() {
            "TLS" => Self::Tls,
            "NONE" => Self::None,
            _ => Self::StartTls,
        }
    }
}

/// `EmailConfiguration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailConfiguration {
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_username: String,
    pub smtp_password: String,
    pub smtp_security: SmtpSecurity,
    pub from_email: String,
    pub from_name: String,
    pub reply_to: String,
    pub timeout_ms: u64,
    pub allow_insecure: bool,
    pub configured: bool,
}

impl Default for EmailConfiguration {
    fn default() -> Self {
        Self {
            smtp_host: String::new(),
            smtp_port: 587,
            smtp_username: String::new(),
            smtp_password: String::new(),
            smtp_security: SmtpSecurity::StartTls,
            from_email: String::new(),
            from_name: "Payment Gateway".to_owned(),
            reply_to: String::new(),
            timeout_ms: 10_000,
            allow_insecure: false,
            configured: false,
        }
    }
}

/// `SmsConfiguration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmsConfiguration {
    pub webhook_url: String,
    pub webhook_secret: String,
    pub sender_id: String,
    pub timeout_ms: u64,
    pub configured: bool,
}

impl Default for SmsConfiguration {
    fn default() -> Self {
        Self {
            webhook_url: String::new(),
            webhook_secret: String::new(),
            sender_id: String::new(),
            timeout_ms: 10_000,
            configured: false,
        }
    }
}

/// `CommunicationPolicy`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunicationPolicy {
    pub sms_mode: SmsMode,
    pub sms_template_codes: Vec<String>,
    pub staff_sms_fallback_when_email_missing: bool,
}

impl Default for CommunicationPolicy {
    fn default() -> Self {
        Self {
            sms_mode: SmsMode::CriticalOnly,
            sms_template_codes: pg_domain_comms::DEFAULT_SMS_TEMPLATES
                .iter()
                .map(|code| (*code).to_owned())
                .collect(),
            staff_sms_fallback_when_email_missing: false,
        }
    }
}

impl CommunicationPolicy {
    /// `shouldSendSms` of `lib/communication/policy.ts` (the TS ordering, including its quirk).
    #[must_use]
    pub fn should_send_sms(&self, template_code: &str, sms_configured: bool) -> bool {
        should_send_sms(
            self.sms_mode,
            template_code,
            &self.sms_template_codes,
            sms_configured,
        )
    }
}

/// `CommunicationConfiguration`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommunicationConfiguration {
    pub email: EmailConfiguration,
    pub sms: SmsConfiguration,
    pub policy: CommunicationPolicy,
}

/// Reads the latest effective `communication.*` Platform Settings.
///
/// Each field falls back to the environment bootstrap, exactly like
/// `mergedEmail`/`mergedSms`: an explicit admin value wins, a blank one falls through, and the
/// channel is `configured` only when it is enabled and has no missing field. A setting that is
/// disabled by an administrator (`enabled=false`) wins over a later bootstrap.
#[derive(Clone)]
struct CachedCommunicationConfiguration {
    at: Instant,
    config: CommunicationConfiguration,
}

/// One-entry, 30 s TTL cache of the communication settings snapshot. Platform-setting writes
/// happen in the core process; a worker accepts up to the TTL of staleness and never caches a
/// failed load. `WORKER_COMMUNICATION_CONFIG_TTL_MS=0` disables it.
static COMMUNICATION_CONFIG_CACHE: Mutex<Option<CachedCommunicationConfiguration>> =
    Mutex::new(None);

/// Clears the cached snapshot (tests and an explicit configuration bootstrap).
pub fn reset_communication_config_cache() {
    *COMMUNICATION_CONFIG_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

fn communication_config_ttl_ms() -> u64 {
    std::env::var("WORKER_COMMUNICATION_CONFIG_TTL_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(30_000)
        .min(300_000)
}

pub async fn load_communication_configuration(
    pool: &PgPool,
    vault: Option<&dyn NotificationAddressVault>,
) -> Result<CommunicationConfiguration, WorkerError> {
    let ttl = communication_config_ttl_ms();
    if ttl > 0 {
        let cached = COMMUNICATION_CONFIG_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .filter(|cached| cached.at.elapsed() < Duration::from_millis(ttl))
            .map(|cached| cached.config.clone());
        if let Some(config) = cached {
            return Ok(config);
        }
    }
    let config = load_communication_configuration_uncached(pool, vault).await?;
    if ttl > 0 {
        *COMMUNICATION_CONFIG_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some(CachedCommunicationConfiguration {
                at: Instant::now(),
                config: config.clone(),
            });
    }
    Ok(config)
}

async fn load_communication_configuration_uncached(
    pool: &PgPool,
    vault: Option<&dyn NotificationAddressVault>,
) -> Result<CommunicationConfiguration, WorkerError> {
    let rows = sqlx::query(
        "SELECT key, version, value_json FROM platform_settings
          WHERE scope = 'PLATFORM' AND key = ANY($1::text[]) AND effective_from <= now()
            AND (effective_to IS NULL OR effective_to > now())
          ORDER BY key ASC, version DESC",
    )
    .bind(vec![
        "communication.email".to_owned(),
        "communication.sms".to_owned(),
        "communication.policy".to_owned(),
    ])
    .fetch_all(pool)
    .await
    .map_err(|error| WorkerError::Failed(format!("communication settings: {error}")))?;

    let mut email = Map::new();
    let mut sms = Map::new();
    let mut policy = Map::new();
    let mut versions: Vec<(String, i32)> = Vec::new();
    for row in &rows {
        let key: String = row.try_get("key").map_err(config_error)?;
        let version: i32 = row.try_get("version").map_err(config_error)?;
        if versions.iter().any(|(seen, _)| *seen == key) {
            continue;
        }
        versions.push((key.clone(), version));
        let value: Value = row.try_get("value_json").map_err(config_error)?;
        let object = match value {
            Value::Object(object) => object,
            _ => Map::new(),
        };
        match key.as_str() {
            "communication.email" => email = object,
            "communication.sms" => sms = object,
            "communication.policy" => policy = object,
            _ => {}
        }
    }

    let secrets = load_communication_secrets(pool, &versions, vault).await?;
    Ok(build_communication_configuration(
        &email, &sms, &policy, &secrets,
    ))
}

type Secrets = std::collections::BTreeMap<String, String>;

async fn load_communication_secrets(
    pool: &PgPool,
    versions: &[(String, i32)],
    vault: Option<&dyn NotificationAddressVault>,
) -> Result<Secrets, WorkerError> {
    let mut secrets = Secrets::new();
    if versions.is_empty() {
        return Ok(secrets);
    }
    let keys: Vec<String> = versions.iter().map(|(key, _)| key.clone()).collect();
    let rows = sqlx::query(
        "SELECT key, version, field, ciphertext FROM platform_setting_secrets
          WHERE scope = 'PLATFORM' AND key = ANY($1::text[])",
    )
    .bind(&keys)
    .fetch_all(pool)
    .await
    .map_err(|error| WorkerError::Failed(format!("communication secrets: {error}")))?;
    for row in &rows {
        let key: String = row.try_get("key").map_err(config_error)?;
        let version: i32 = row.try_get("version").map_err(config_error)?;
        let matches = versions
            .iter()
            .any(|(seen, current)| *seen == key && *current == version);
        if !matches {
            continue;
        }
        let field: String = row.try_get("field").map_err(config_error)?;
        let ciphertext: String = row.try_get("ciphertext").map_err(config_error)?;
        let Some(vault) = vault else {
            continue;
        };
        // A stored secret that cannot be decrypted is an error, not "unconfigured": caching the
        // failed open for 30 s would make every delivery in the window fail as
        // CHANNEL_NOT_CONFIGURED (Adversarial R2-ADV-05).
        let plaintext = vault.open(&ciphertext).ok_or_else(|| {
            WorkerError::Failed(format!(
                "communication secret {key}:{field} could not be decrypted"
            ))
        })?;
        secrets.insert(format!("{key}:{field}"), plaintext);
    }
    Ok(secrets)
}

fn config_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("communication settings: {error}"))
}

fn text_field(object: &Map<String, Value>, names: &[&str], fallback: &str) -> String {
    for name in names {
        if let Some(Value::String(value)) = object.get(*name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    fallback.trim().to_owned()
}

fn bool_field(object: &Map<String, Value>, name: &str, fallback: bool) -> bool {
    match object.get(name) {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => matches!(
            value.trim().to_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        _ => fallback,
    }
}

fn number_field(object: &Map<String, Value>, name: &str, fallback: u64) -> u64 {
    match object.get(name) {
        Some(Value::Number(value)) => value.as_u64().unwrap_or(fallback),
        Some(Value::String(value)) => value.trim().parse::<u64>().unwrap_or(fallback),
        _ => fallback,
    }
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
}

fn environment_text(name: &str, fallback: &str) -> String {
    environment(name)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

fn environment_bool(name: &str, fallback: bool) -> bool {
    match environment(name) {
        Some(value) => matches!(value.to_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        None => fallback,
    }
}

/// The pure merge of `mergedEmail`, `mergedSms` and the policy row.
#[must_use]
pub fn build_communication_configuration(
    email: &Map<String, Value>,
    sms: &Map<String, Value>,
    policy: &Map<String, Value>,
    secrets: &Secrets,
) -> CommunicationConfiguration {
    let email_admin_disabled = matches!(email.get("enabled"), Some(Value::Bool(false)));
    let smtp_host = text_field(
        email,
        &["smtpHost", "host"],
        &environment_text("SMTP_HOST", ""),
    );
    let from_email = text_field(
        email,
        &["fromEmail", "from"],
        &environment_text("SMTP_FROM_EMAIL", ""),
    );
    let smtp_password = secrets
        .get("communication.email:smtpPassword")
        .cloned()
        .unwrap_or_else(|| environment_text("SMTP_PASSWORD", ""));
    let smtp_username = text_field(
        email,
        &["smtpUsername", "username", "user"],
        &environment_text("SMTP_USER", ""),
    );
    let mut email_missing = Vec::new();
    if smtp_host.is_empty() {
        email_missing.push("smtpHost");
    }
    if !from_email.contains('@') {
        email_missing.push("fromEmail");
    }
    let email_configured = !email_admin_disabled
        && email_missing.is_empty()
        && bool_field(
            email,
            "enabled",
            environment_bool("COMMUNICATION_EMAIL_ENABLED", false),
        );
    let email = EmailConfiguration {
        smtp_host,
        smtp_port: u16::try_from(number_field(
            email,
            "smtpPort",
            environment("SMTP_PORT")
                .and_then(|value| value.parse().ok())
                .unwrap_or(587),
        ))
        .unwrap_or(587),
        smtp_username,
        smtp_password,
        smtp_security: SmtpSecurity::parse(&text_field(
            email,
            &["smtpSecurity", "security"],
            &environment_text("SMTP_SECURITY", "STARTTLS"),
        )),
        from_email,
        from_name: text_field(
            email,
            &["fromName"],
            &environment_text("SMTP_FROM_NAME", "Payment Gateway"),
        ),
        reply_to: text_field(email, &["replyTo"], &environment_text("SMTP_REPLY_TO", "")),
        timeout_ms: number_field(
            email,
            "timeoutMs",
            environment("SMTP_TIMEOUT_MS")
                .and_then(|value| value.parse().ok())
                .unwrap_or(10_000),
        ),
        allow_insecure: bool_field(
            email,
            "allowInsecure",
            environment_bool("SMTP_ALLOW_INSECURE", false),
        ),
        configured: email_configured,
    };

    let sms_admin_disabled = matches!(sms.get("enabled"), Some(Value::Bool(false)));
    let webhook_url = text_field(
        sms,
        &["webhookUrl", "url"],
        &environment_text("SMS_WEBHOOK_URL", ""),
    );
    let webhook_secret = secrets
        .get("communication.sms:webhookSecret")
        .cloned()
        .unwrap_or_else(|| environment_text("SMS_WEBHOOK_SECRET", ""));
    let sms_configured = !sms_admin_disabled
        && !webhook_url.is_empty()
        && !webhook_secret.is_empty()
        && bool_field(
            sms,
            "enabled",
            environment_bool("COMMUNICATION_SMS_ENABLED", false),
        );
    let sms = SmsConfiguration {
        webhook_url,
        webhook_secret,
        sender_id: text_field(sms, &["senderId"], &environment_text("SMS_SENDER_ID", "")),
        timeout_ms: number_field(
            sms,
            "timeoutMs",
            environment("SMS_TIMEOUT_MS")
                .and_then(|value| value.parse().ok())
                .unwrap_or(10_000),
        ),
        configured: sms_configured,
    };

    let mode_text = text_field(policy, &["smsMode", "mode"], "CRITICAL_ONLY").to_uppercase();
    let sms_mode = match mode_text.as_str() {
        "OFF" => SmsMode::Off,
        "AUTH_ONLY" => SmsMode::AuthOnly,
        "ALL" => SmsMode::All,
        _ => SmsMode::CriticalOnly,
    };
    let sms_template_codes = match policy.get("smsTemplateCodes") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(|code| code.trim().to_owned())
            .filter(|code| !code.is_empty())
            .collect(),
        _ => pg_domain_comms::DEFAULT_SMS_TEMPLATES
            .iter()
            .map(|code| (*code).to_owned())
            .collect(),
    };
    CommunicationConfiguration {
        email,
        sms,
        policy: CommunicationPolicy {
            sms_mode,
            sms_template_codes,
            staff_sms_fallback_when_email_missing: bool_field(
                policy,
                "staffSmsFallbackWhenEmailMissing",
                false,
            ),
        },
    }
}

/// `recordCommunicationDelivery`: channel telemetry, best effort.
pub async fn record_communication_delivery(
    pool: &PgPool,
    channel: NotificationChannelKind,
    result: &DeliveryResult,
) {
    if matches!(channel, NotificationChannelKind::InApp) {
        return;
    }
    let error = match result.status {
        DeliveryStatus::Failed => Some(
            result
                .error
                .clone()
                .unwrap_or_else(|| "Delivery failed".to_owned()),
        ),
        _ => None,
    };
    let _ = sqlx::query(
        "INSERT INTO communication_channel_status (
            channel, created_at, updated_at, last_delivery_at, last_delivery_status,
            last_delivery_error, consecutive_failures
         ) VALUES ($1, now(), now(), now(), $2, $3, $4)
         ON CONFLICT (channel) DO UPDATE SET
            updated_at = now(), last_delivery_at = now(), last_delivery_status = $2,
            last_delivery_error = $3,
            consecutive_failures = CASE WHEN $3::text IS NULL THEN 0
                                        ELSE communication_channel_status.consecutive_failures + 1 END",
    )
    .bind(channel.as_str())
    .bind(result.status.as_str())
    .bind(error)
    .bind(i32::from(result.is_failed()))
    .execute(pool)
    .await;
}

/// The template lookup (`repositories.notifications.findTemplate`).
#[derive(Clone)]
struct CachedTemplate {
    at: Instant,
    row: NotificationTemplateRow,
}

const TEMPLATE_CACHE_MAX: usize = 256;
type TemplateCache = Mutex<Vec<((String, String, String), CachedTemplate)>>;
static TEMPLATE_CACHE: TemplateCache = Mutex::new(Vec::new());

fn template_ttl_ms() -> u64 {
    std::env::var("WORKER_NOTIFICATION_TEMPLATE_TTL_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(60_000)
        .min(300_000)
}

/// Clears the template cache (tests and an explicit template publish).
pub fn reset_notification_template_cache() {
    TEMPLATE_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

pub async fn find_notification_template(
    pool: &PgPool,
    code: &str,
    channel: NotificationChannelKind,
    lang: NotificationLanguage,
) -> Result<Option<NotificationTemplateRow>, WorkerError> {
    let key = (
        code.to_owned(),
        channel.as_str().to_owned(),
        lang.as_str().to_owned(),
    );
    let ttl = template_ttl_ms();
    if ttl > 0 {
        let mut cache = TEMPLATE_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, cached)) = cache.iter().find(|(seen, _)| *seen == key) {
            if cached.at.elapsed() < Duration::from_millis(ttl) {
                return Ok(Some(cached.row.clone()));
            }
        }
        cache.retain(|(_, cached)| cached.at.elapsed() < Duration::from_millis(ttl));
    }
    let row = sqlx::query(
        "SELECT code, channel::text AS channel, lang::text AS lang, subject_template, body_template,
                confidentiality_class::text AS confidentiality_class
           FROM notification_templates
          WHERE code = $1 AND channel = $2::\"NotificationChannel\" AND lang = $3::\"NotificationLang\"
            AND active = true
          ORDER BY version DESC LIMIT 1",
    )
    .bind(code)
    .bind(channel.as_str())
    .bind(lang.as_str())
    .fetch_optional(pool)
    .await
    .map_err(|error| WorkerError::Failed(format!("notification template: {error}")))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let channel_text: String = row.try_get("channel").map_err(template_error)?;
    let lang_text: String = row.try_get("lang").map_err(template_error)?;
    let class_text: String = row
        .try_get("confidentiality_class")
        .map_err(template_error)?;
    let template = NotificationTemplateRow {
        code: row.try_get("code").map_err(template_error)?,
        channel: NotificationChannelKind::parse(&channel_text)
            .unwrap_or(NotificationChannelKind::InApp),
        lang: NotificationLanguage::parse(&lang_text).unwrap_or(NotificationLanguage::En),
        subject_template: row.try_get("subject_template").map_err(template_error)?,
        body_template: row.try_get("body_template").map_err(template_error)?,
        confidentiality_class: parse_confidentiality(&class_text),
    };
    if ttl > 0 {
        let mut cache = TEMPLATE_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= TEMPLATE_CACHE_MAX {
            cache.retain(|(_, cached)| cached.at.elapsed() < Duration::from_millis(ttl));
            if cache.len() >= TEMPLATE_CACHE_MAX {
                cache.clear();
            }
        }
        cache.push((
            key,
            CachedTemplate {
                at: Instant::now(),
                row: template.clone(),
            },
        ));
    }
    Ok(Some(template))
}

fn template_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("notification template: {error}"))
}

/// `NOTIFICATION_TEMPLATE_STORE_ENABLED` (default `false`): route template lookups through the
/// `pg_domain_comms::template_store` selection (built-ins + validated operator rows).
pub const TEMPLATE_STORE_ENABLED_ENV: &str = "NOTIFICATION_TEMPLATE_STORE_ENABLED";

/// The delivery template lookup.
///
/// With `NOTIFICATION_TEMPLATE_STORE_ENABLED` unset/false this is exactly
/// [`find_notification_template`]. When enabled, the `notification_templates` row is treated as an
/// operator override and passed through `pg_domain_comms::select_delivery_template`:
/// authentication templates stay code-owned, an operator row refused by the tipping-off /
/// validation guard falls back to the code-owned built-in (or fails the delivery when none
/// exists), and a missing row falls back to the built-in.
pub async fn resolve_notification_template(
    pool: &PgPool,
    code: &str,
    channel: NotificationChannelKind,
    lang: NotificationLanguage,
) -> Result<Option<NotificationTemplateRow>, WorkerError> {
    let row = find_notification_template(pool, code, channel, lang).await?;
    if !environment_bool(TEMPLATE_STORE_ENABLED_ENV, false) {
        return Ok(row);
    }
    select_template_from_store(code, channel, lang, row)
}

/// The pure half of [`resolve_notification_template`] when the template store is enabled.
pub fn select_template_from_store(
    code: &str,
    channel: NotificationChannelKind,
    lang: NotificationLanguage,
    row: Option<NotificationTemplateRow>,
) -> Result<Option<NotificationTemplateRow>, WorkerError> {
    let store_channel = match channel {
        NotificationChannelKind::Email => pg_domain_comms::NotificationChannel::Email,
        NotificationChannelKind::Sms => pg_domain_comms::NotificationChannel::Sms,
        NotificationChannelKind::InApp => pg_domain_comms::NotificationChannel::InApp,
    };
    let operator = row.map(|row| pg_domain_comms::OperatorTemplateRow {
        code: row.code,
        channel: store_channel,
        locale: lang.locale(),
        subject: row.subject_template,
        body: row.body_template,
        confidentiality: row.confidentiality_class,
    });
    let selected = pg_domain_comms::select_delivery_template(
        code,
        store_channel,
        lang.locale(),
        operator.as_ref(),
    )
    .map_err(|refusal| {
        WorkerError::Failed(format!("notification template {code} refused: {refusal}"))
    })?;
    Ok(selected.map(|selected| {
        if selected.operator_refusal.is_some() {
            warn!(
                template = code,
                "operator notification template refused by validation; using the built-in"
            );
        }
        NotificationTemplateRow {
            code: selected.code,
            channel,
            lang,
            subject_template: selected.subject,
            body_template: selected.body,
            confidentiality_class: selected.confidentiality,
        }
    }))
}

/// `ConfidentialityClass` from its wire text; an unknown class is treated as `INTERNAL`.
#[must_use]
pub fn parse_confidentiality(raw: &str) -> ConfidentialityClass {
    match raw.trim() {
        "PUBLIC" => ConfidentialityClass::Public,
        "MERCHANT" => ConfidentialityClass::Merchant,
        _ => ConfidentialityClass::Internal,
    }
}

/// `renderTemplate` + the no-tipping-off check, without any I/O.
pub fn render_notification(
    template: &NotificationTemplateRow,
    payload: &Value,
) -> Result<RenderedNotification, String> {
    pg_domain_comms::assert_no_tipping_off(&pg_domain_comms::TemplateView {
        code: Some(template.code.as_str()),
        subject_template: template.subject_template.as_deref(),
        body_template: &template.body_template,
        confidentiality: template.confidentiality_class,
    })
    .map_err(|refusal| format!("{}: {}", refusal.code(), refusal.message()))?;
    let payload = redact_payload(payload, template.confidentiality_class);
    Ok(RenderedNotification {
        subject: template
            .subject_template
            .as_deref()
            .map(|subject| render_template(subject, &payload)),
        body: render_template(&template.body_template, &payload),
        template_code: template.code.clone(),
        confidentiality_class: template.confidentiality_class,
        subject_template: template.subject_template.clone(),
        body_template: template.body_template.clone(),
    })
}

fn redact_payload(payload: &Value, class: ConfidentialityClass) -> Value {
    match payload {
        Value::Object(object) => Value::Object(pg_domain_comms::redact_aml_payload(object, class)),
        other => other.clone(),
    }
}

/// `formatNotificationLogLine`: a confidential body is never written to the log.
#[must_use]
pub fn format_notification_log_line(
    notification: &NotificationRow,
    rendered: &RenderedNotification,
) -> String {
    let head = format!(
        "[notification] {} {} -> {}",
        notification.channel.as_str(),
        notification.template_code,
        notification.address_masked
    );
    if rendered.confidentiality_class.is_internal() {
        return head;
    }
    let collapsed = rendered
        .body
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    format!("{head} :: {collapsed}")
}

/// `redactDeliveryError`: codes, addresses and long numbers never reach the delivery list.
#[must_use]
pub fn redact_delivery_error(reason: &str) -> String {
    let characters: Vec<char> = reason.chars().collect();
    let mut output = String::with_capacity(reason.len());
    let mut index = 0;
    while index < characters.len() {
        if !characters[index].is_ascii_digit() {
            output.push(characters[index]);
            index += 1;
            continue;
        }
        let start = index;
        while index < characters.len() && characters[index].is_ascii_digit() {
            index += 1;
        }
        if index - start >= 6 {
            output.push_str("******");
        } else {
            for character in &characters[start..index] {
                output.push(*character);
            }
        }
    }
    let with_emails = mask_emails_in_text(&output);
    with_emails.chars().take(500).collect()
}

fn mask_emails_in_text(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut token = String::new();
    for character in value.chars() {
        if character.is_whitespace() {
            output.push_str(&mask_one_email(&token));
            token.clear();
            output.push(character);
        } else {
            token.push(character);
        }
    }
    output.push_str(&mask_one_email(&token));
    output
}

fn mask_one_email(token: &str) -> String {
    match token.split_once('@') {
        Some((local, domain)) if domain.contains('.') && !local.contains('*') => {
            format!("{}***@{domain}", prefix(local, 2))
        }
        _ => token.to_owned(),
    }
}

/// An email message handed to an [`EmailSender`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailMessage {
    pub from: String,
    pub to: String,
    pub reply_to: Option<String>,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub notification_id: Uuid,
    pub template_code: String,
}

/// A transport-level failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportFailure {
    pub message: String,
    pub permanent: bool,
}

impl TransportFailure {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            permanent: false,
        }
    }

    #[must_use]
    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            permanent: true,
        }
    }
}

/// The SMTP write. Production is [`SmtpEmailSender`]; tests inject a recorder.
#[async_trait]
pub trait EmailSender: Send + Sync {
    async fn send(
        &self,
        message: &EmailMessage,
        config: &EmailConfiguration,
    ) -> Result<Option<String>, TransportFailure>;
}

/// `formatFromAddress`: `"Name" <addr>` unless the name is empty.
#[must_use]
pub fn format_from_address(config: &EmailConfiguration) -> String {
    let name: String = config
        .from_name
        .chars()
        .filter(|character| *character != '\r' && *character != '\n' && *character != '"')
        .collect();
    let name = name.trim();
    if name.is_empty() {
        config.from_email.clone()
    } else {
        format!("\"{name}\" <{}>", config.from_email)
    }
}

/// `bodyToHtml`.
#[must_use]
pub fn body_to_html(body: &str) -> String {
    let escaped = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
        .replace('\n', "<br />");
    format!(
        "<div style=\"font-family:Arial,Helvetica,sans-serif;font-size:14px;line-height:1.55;color:#111\">{escaped}</div>"
    )
}

/// A non-ASCII subject is sent as an RFC 2047 encoded word, like nodemailer does.
#[must_use]
pub fn encode_subject(subject: &str) -> String {
    if subject.is_ascii() {
        return subject.to_owned();
    }
    format!(
        "=?UTF-8?B?{}?=",
        encode_output(subject.as_bytes(), OutputEncoding::Base64)
    )
}

/// `defaultSendMail` with the TS transport options.
#[derive(Debug, Default)]
pub struct SmtpEmailSender;

#[async_trait]
impl EmailSender for SmtpEmailSender {
    async fn send(
        &self,
        message: &EmailMessage,
        config: &EmailConfiguration,
    ) -> Result<Option<String>, TransportFailure> {
        if !config.configured {
            return Err(TransportFailure::permanent(
                "CHANNEL_NOT_CONFIGURED: e-mail",
            ));
        }
        let from: Mailbox = message.from.parse().map_err(|error| {
            TransportFailure::permanent(format!("INVALID_FROM_ADDRESS: {error}"))
        })?;
        let to: Mailbox = message.to.parse().map_err(|error| {
            TransportFailure::permanent(format!("RECIPIENT_ADDRESS_MISSING: {error}"))
        })?;
        let mut builder = Message::builder()
            .from(from)
            .to(to)
            .subject(encode_subject(&message.subject));
        if let Some(reply_to) = message
            .reply_to
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            if let Ok(mailbox) = reply_to.parse::<Mailbox>() {
                builder = builder.reply_to(mailbox);
            }
        }
        let email = builder
            .multipart(MultiPart::alternative_plain_html(
                message.text.clone(),
                message.html.clone(),
            ))
            .map_err(|error| {
                TransportFailure::permanent(format!("MESSAGE_BUILD_FAILED: {error}"))
            })?;

        let tls_parameters = TlsParameters::builder(config.smtp_host.clone())
            .dangerous_accept_invalid_certs(config.allow_insecure)
            .build()
            .map_err(|error| {
                TransportFailure::permanent(format!("SMTP_TLS_SETUP_FAILED: {error}"))
            })?;
        let tls = match config.smtp_security {
            SmtpSecurity::Tls => Tls::Wrapper(tls_parameters),
            SmtpSecurity::StartTls => Tls::Required(tls_parameters),
            SmtpSecurity::None => Tls::None,
        };
        let mut builder =
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(config.smtp_host.clone())
                .port(config.smtp_port)
                .tls(tls)
                .timeout(Some(Duration::from_millis(config.timeout_ms)));
        if !config.smtp_username.is_empty() {
            builder = builder.credentials(Credentials::new(
                config.smtp_username.clone(),
                config.smtp_password.clone(),
            ));
        }
        let transport = builder.build();
        match transport.send(email).await {
            // lettre's SMTP response exposes no provider message id (nodemailer's `messageId`),
            // so the delivery row records none.
            Ok(_response) => Ok(None),
            Err(error) => Err(TransportFailure::new(format!(
                "SMTP delivery failed: {}",
                sanitize_transport_error(&error.to_string())
            ))),
        }
    }
}

fn sanitize_transport_error(message: &str) -> String {
    redact_delivery_error(message).chars().take(300).collect()
}

/// One signed SMS webhook request (`SmsWebhookTransport`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmsRequest {
    pub url: String,
    pub body: String,
    pub signature: String,
    pub delivery_id: String,
    pub timeout_ms: u64,
}

impl SmsRequest {
    /// The TS headers, in order.
    #[must_use]
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        vec![
            ("content-type", "application/json".to_owned()),
            (NOTIFICATION_SIGNATURE_HEADER, self.signature.clone()),
            (NOTIFICATION_DELIVERY_HEADER, self.delivery_id.clone()),
        ]
    }
}

/// The SMS webhook write.
#[async_trait]
pub trait SmsSender: Send + Sync {
    /// Returns the provider message id (the notification id in the TS transport).
    async fn send(&self, request: &SmsRequest) -> Result<Option<String>, TransportFailure>;
}

/// Builds the exact signed payload of one SMS delivery.
pub fn build_sms_request(
    notification: &NotificationRow,
    rendered: &RenderedNotification,
    to: &str,
    config: &SmsConfiguration,
) -> Result<SmsRequest, TransportFailure> {
    let notification_id = notification.id.to_string();
    let payload = SmsPayload::new(
        &notification_id,
        &notification.event_id,
        to,
        &config.sender_id,
        &rendered.template_code,
        &rendered.body,
        notification.lang.locale(),
    );
    let body = payload
        .to_json()
        .map_err(|error| TransportFailure::permanent(format!("SMS_PAYLOAD_FAILED: {error}")))?;
    let signature = pg_domain_comms::sign_notification_payload(&config.webhook_secret, &body);
    Ok(SmsRequest {
        url: config.webhook_url.clone(),
        body,
        signature,
        delivery_id: notification.id.to_string(),
        timeout_ms: config.timeout_ms,
    })
}

/// One signed legacy aggregator request (`WebhookNotificationTransport`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyWebhookRequest {
    pub url: String,
    pub body: String,
    pub signature: String,
    pub delivery_id: String,
    pub timeout_ms: u64,
}

impl LegacyWebhookRequest {
    #[must_use]
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        vec![
            ("content-type", "application/json".to_owned()),
            (NOTIFICATION_SIGNATURE_HEADER, self.signature.clone()),
            (NOTIFICATION_DELIVERY_HEADER, self.delivery_id.clone()),
        ]
    }
}

/// The legacy notification webhook write.
#[async_trait]
pub trait LegacyWebhookSender: Send + Sync {
    async fn send(
        &self,
        request: &LegacyWebhookRequest,
    ) -> Result<Option<String>, TransportFailure>;
}

/// Builds the legacy webhook request with the derived key (`core-back/notification-webhook/v1`).
pub fn build_legacy_webhook_request(
    notification: &NotificationRow,
    rendered: &RenderedNotification,
    recipient: Option<&str>,
    config: &LegacyWebhookConfiguration,
) -> Result<LegacyWebhookRequest, TransportFailure> {
    let notification_id = notification.id.to_string();
    let lang = notification.lang.as_str().to_lowercase();
    let payload = LegacyNotificationPayload {
        notification_id: &notification_id,
        event_id: &notification.event_id,
        channel: notification.channel.as_str(),
        lang: &lang,
        template_code: &rendered.template_code,
        confidentiality_class: rendered.confidentiality_class.as_str(),
        recipient,
        subject: rendered.subject.as_deref(),
        body: &rendered.body,
    };
    let body = payload
        .to_json()
        .map_err(|error| TransportFailure::permanent(format!("WEBHOOK_PAYLOAD_FAILED: {error}")))?;
    let webhook = LegacyNotificationWebhook::new(&config.url, &config.secret);
    let signature = webhook.sign(&body);
    Ok(LegacyWebhookRequest {
        url: config.url.clone(),
        body,
        signature,
        delivery_id: notification.id.to_string(),
        timeout_ms: config.timeout_ms,
    })
}

/// The legacy aggregator configuration (a deployment setting, not a Platform Setting).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyWebhookConfiguration {
    pub url: String,
    pub secret: String,
    pub timeout_ms: u64,
}

impl LegacyWebhookConfiguration {
    /// From the process environment: `NOTIFICATION_WEBHOOK_URL` and a key derived from
    /// `KMS_MASTER_KEY` (the TS `createNotificationTransport` rules).
    #[must_use]
    pub fn from_environment() -> Option<Self> {
        let url = environment("NOTIFICATION_WEBHOOK_URL").filter(|value| !value.is_empty())?;
        let timeout_ms = environment("NOTIFICATION_WEBHOOK_TIMEOUT_MS")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(LEGACY_WEBHOOK_TIMEOUT_MS);
        let secret = match environment("NOTIFICATION_WEBHOOK_SECRET") {
            Some(secret) if !secret.is_empty() => secret,
            _ => {
                let master = environment("KMS_MASTER_KEY")?;
                derive_notification_webhook_secret(&master)
            }
        };
        Some(Self {
            url,
            secret,
            timeout_ms,
        })
    }
}

/// The recipient resolver (`resolveNotificationAddress`).
pub async fn resolve_notification_address(
    pool: &PgPool,
    notification: &NotificationRow,
    vault: Option<&dyn NotificationAddressVault>,
) -> Option<String> {
    if let Some(vault) = vault {
        let sealed = notification.address_ciphertext.trim();
        if !sealed.is_empty() {
            let row_id = notification.id.to_string();
            if let Some(address) =
                vault.open_bound("notifications", "address_ciphertext", &row_id, sealed)
            {
                let address = address.trim();
                if !address.is_empty() {
                    return Some(address.to_owned());
                }
            }
        }
    }
    if let Some(user_id) = notification.recipient_user_id {
        let row = sqlx::query("SELECT email, phone FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
        if let Some(row) = row {
            let email: Option<String> = row.try_get("email").ok();
            let phone: Option<String> = row.try_get("phone").ok();
            match notification.channel {
                NotificationChannelKind::Email => {
                    if let Some(email) = email.filter(|value| has_real_email(Some(value.as_str())))
                    {
                        return Some(email);
                    }
                }
                NotificationChannelKind::Sms => {
                    if let Some(phone) = phone.filter(|value| !value.trim().is_empty()) {
                        return Some(phone.trim().to_owned());
                    }
                }
                NotificationChannelKind::InApp => {}
            }
        }
    }
    if let Some(merchant_id) = notification.recipient_merchant_id {
        let row = sqlx::query("SELECT contact_email, contact_phone FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
        if let Some(row) = row {
            let email: Option<String> = row.try_get("contact_email").ok();
            let phone: Option<String> = row.try_get("contact_phone").ok();
            match notification.channel {
                NotificationChannelKind::Email => {
                    if let Some(email) = email.filter(|value| has_real_email(Some(value.as_str())))
                    {
                        return Some(email);
                    }
                }
                NotificationChannelKind::Sms => {
                    if let Some(phone) = phone.filter(|value| !value.trim().is_empty()) {
                        return Some(phone.trim().to_owned());
                    }
                }
                NotificationChannelKind::InApp => {}
            }
        }
    }
    None
}

/// The runtime transport of one delivery: channel routing plus address resolution.
pub struct RuntimeNotificationTransport {
    pool: PgPool,
    vault: Option<std::sync::Arc<dyn NotificationAddressVault>>,
    email: Option<std::sync::Arc<dyn EmailSender>>,
    sms: Option<std::sync::Arc<dyn SmsSender>>,
    legacy: Option<(
        LegacyWebhookConfiguration,
        std::sync::Arc<dyn LegacyWebhookSender>,
    )>,
    /// Test seam: the communication configuration (production reads it per delivery).
    configuration: Option<std::sync::Arc<CommunicationConfiguration>>,
}

impl RuntimeNotificationTransport {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            vault: None,
            email: None,
            sms: None,
            legacy: None,
            configuration: None,
        }
    }

    #[must_use]
    pub fn with_vault(mut self, vault: std::sync::Arc<dyn NotificationAddressVault>) -> Self {
        self.vault = Some(vault);
        self
    }

    #[must_use]
    pub fn with_email(mut self, email: std::sync::Arc<dyn EmailSender>) -> Self {
        self.email = Some(email);
        self
    }

    #[must_use]
    pub fn with_sms(mut self, sms: std::sync::Arc<dyn SmsSender>) -> Self {
        self.sms = Some(sms);
        self
    }

    #[must_use]
    pub fn with_legacy(
        mut self,
        config: LegacyWebhookConfiguration,
        sender: std::sync::Arc<dyn LegacyWebhookSender>,
    ) -> Self {
        self.legacy = Some((config, sender));
        self
    }

    /// Pin the configuration (tests and fixed deployments).
    #[must_use]
    pub fn with_configuration(mut self, configuration: CommunicationConfiguration) -> Self {
        self.configuration = Some(std::sync::Arc::new(configuration));
        self
    }
}

#[async_trait]
pub trait NotificationTransportPort: Send + Sync {
    /// Delivers one notification. The caller has already rendered it and checked the template.
    async fn deliver(
        &self,
        notification: &NotificationRow,
        rendered: &RenderedNotification,
    ) -> DeliveryResult;
}

#[async_trait]
impl NotificationTransportPort for RuntimeNotificationTransport {
    async fn deliver(
        &self,
        notification: &NotificationRow,
        rendered: &RenderedNotification,
    ) -> DeliveryResult {
        // Every transport re-asserts the no-tipping-off rule.
        if let Err(refusal) =
            pg_domain_comms::assert_no_tipping_off(&pg_domain_comms::TemplateView {
                code: Some(rendered.template_code.as_str()),
                subject_template: rendered.subject_template.as_deref(),
                body_template: &rendered.body_template,
                confidentiality: rendered.confidentiality_class,
            })
        {
            return DeliveryResult::permanent(format!("{}: {}", refusal.code(), refusal.message()));
        }

        if notification.channel == NotificationChannelKind::InApp {
            info!("{}", format_notification_log_line(notification, rendered));
            return DeliveryResult::delivered(Some(format!("in-app-{}", notification.id)));
        }

        let configuration = match &self.configuration {
            Some(configuration) => configuration.as_ref().clone(),
            None => match load_communication_configuration(&self.pool, self.vault.as_deref()).await
            {
                Ok(configuration) => configuration,
                Err(_) => return DeliveryResult::failed("COMMUNICATION_SETTINGS_UNAVAILABLE"),
            },
        };
        let recipient =
            resolve_notification_address(&self.pool, notification, self.vault.as_deref()).await;
        let result = match notification.channel {
            NotificationChannelKind::Email => {
                self.deliver_email(notification, rendered, recipient.as_deref(), &configuration)
                    .await
            }
            NotificationChannelKind::Sms => {
                self.deliver_sms(notification, rendered, recipient.as_deref(), &configuration)
                    .await
            }
            NotificationChannelKind::InApp => DeliveryResult::failed("UNSUPPORTED_CHANNEL"),
        };
        record_communication_delivery(&self.pool, notification.channel, &result).await;
        result
    }
}

impl RuntimeNotificationTransport {
    async fn deliver_email(
        &self,
        notification: &NotificationRow,
        rendered: &RenderedNotification,
        recipient: Option<&str>,
        configuration: &CommunicationConfiguration,
    ) -> DeliveryResult {
        let config = &configuration.email;
        if !config.configured {
            if self.legacy.is_some() {
                return self.deliver_legacy(notification, rendered, recipient).await;
            }
            return DeliveryResult::permanent("CHANNEL_NOT_CONFIGURED: e-mail");
        }
        let Some(to) = recipient.filter(|value| has_real_email(Some(*value))) else {
            return DeliveryResult::permanent("RECIPIENT_ADDRESS_MISSING");
        };
        let Some(sender) = &self.email else {
            // No SMTP transport registered: fall back to the legacy aggregator, like
            // `createNotificationTransport` in a deployment without Platform Settings e-mail.
            return self.deliver_legacy(notification, rendered, Some(to)).await;
        };
        let subject = rendered
            .subject
            .clone()
            .unwrap_or_else(|| rendered.template_code.replace('_', " ").to_lowercase());
        let message = EmailMessage {
            from: format_from_address(config),
            to: to.to_owned(),
            reply_to: Some(config.reply_to.clone()).filter(|value| !value.is_empty()),
            subject,
            text: rendered.body.clone(),
            html: body_to_html(&rendered.body),
            notification_id: notification.id,
            template_code: rendered.template_code.clone(),
        };
        match sender.send(&message, config).await {
            Ok(provider_message_id) => {
                info!(
                    "[notification] EMAIL {} -> {} :: accepted by SMTP",
                    notification.template_code,
                    mask_email(to)
                );
                DeliveryResult::sent(provider_message_id)
            }
            Err(failure) => {
                warn!(
                    "[notification] EMAIL {} failed: {}",
                    notification.template_code,
                    redact_delivery_error(&failure.message)
                );
                DeliveryResult {
                    status: DeliveryStatus::Failed,
                    provider_message_id: None,
                    error: Some(failure.message),
                    permanent: failure.permanent,
                }
            }
        }
    }

    async fn deliver_sms(
        &self,
        notification: &NotificationRow,
        rendered: &RenderedNotification,
        recipient: Option<&str>,
        configuration: &CommunicationConfiguration,
    ) -> DeliveryResult {
        let config = &configuration.sms;
        if !config.configured {
            if self.legacy.is_some() {
                return self.deliver_legacy(notification, rendered, recipient).await;
            }
            return DeliveryResult::permanent("CHANNEL_NOT_CONFIGURED: SMS");
        }
        let Some(to) = recipient.filter(|value| !value.trim().is_empty()) else {
            return DeliveryResult::permanent("RECIPIENT_ADDRESS_MISSING");
        };
        let Some(sender) = &self.sms else {
            // No signed-webhook transport registered: fall back to the legacy aggregator when the
            // deployment configured one, exactly like `createNotificationTransport` without SMS.
            return self.deliver_legacy(notification, rendered, Some(to)).await;
        };
        let request = match build_sms_request(notification, rendered, to, config) {
            Ok(request) => request,
            Err(failure) => {
                return DeliveryResult {
                    status: DeliveryStatus::Failed,
                    provider_message_id: None,
                    error: Some(failure.message),
                    permanent: failure.permanent,
                }
            }
        };
        match sender.send(&request).await {
            Ok(provider_message_id) => {
                info!(
                    "[notification] SMS {} -> {} :: accepted by provider",
                    notification.template_code,
                    mask_phone(to)
                );
                DeliveryResult::sent(provider_message_id)
            }
            Err(failure) => {
                warn!(
                    "[notification] SMS {} failed: {}",
                    notification.template_code,
                    redact_delivery_error(&failure.message)
                );
                DeliveryResult {
                    status: DeliveryStatus::Failed,
                    provider_message_id: None,
                    error: Some(failure.message),
                    permanent: failure.permanent,
                }
            }
        }
    }
}

impl RuntimeNotificationTransport {
    /// `WebhookNotificationTransport`: the pre-v46 HMAC aggregator, signed with the derived key.
    async fn deliver_legacy(
        &self,
        notification: &NotificationRow,
        rendered: &RenderedNotification,
        recipient: Option<&str>,
    ) -> DeliveryResult {
        let Some((legacy, sender)) = &self.legacy else {
            return DeliveryResult::permanent("LEGACY_WEBHOOK_NOT_CONFIGURED");
        };
        let request = match build_legacy_webhook_request(notification, rendered, recipient, legacy)
        {
            Ok(request) => request,
            Err(failure) => {
                return DeliveryResult {
                    status: DeliveryStatus::Failed,
                    provider_message_id: None,
                    error: Some(failure.message),
                    permanent: failure.permanent,
                }
            }
        };
        match sender.send(&request).await {
            Ok(provider_message_id) => DeliveryResult::sent(provider_message_id),
            Err(failure) => DeliveryResult {
                status: DeliveryStatus::Failed,
                provider_message_id: None,
                error: Some(failure.message),
                permanent: failure.permanent,
            },
        }
    }
}

/// `maskPhoneNumber`/`maskEmailAddress` helpers reused by the callers.
#[must_use]
pub fn mask_address(channel: NotificationChannelKind, address: Option<&str>) -> String {
    match channel {
        NotificationChannelKind::InApp => "in-app".to_owned(),
        NotificationChannelKind::Email => mask_email(address.unwrap_or_default()),
        NotificationChannelKind::Sms => mask_phone(address.unwrap_or_default()),
    }
}

/// Loads one notification row by id (the outbox worker keeps its claim in memory, this is the
/// re-read used after a lease).
pub async fn load_notification(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<NotificationRow>, WorkerError> {
    let row = sqlx::query(
        "SELECT id, event_id, recipient_user_id, recipient_merchant_id, address_masked,
                address_ciphertext, template_code, channel::text AS channel, lang::text AS lang,
                payload_json, attempts
           FROM notifications WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("notification row: {error}")))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let channel_text: String = row.try_get("channel").map_err(notification_row_error)?;
    let lang_text: String = row.try_get("lang").map_err(notification_row_error)?;
    Ok(Some(NotificationRow {
        id: row.try_get("id").map_err(notification_row_error)?,
        event_id: row.try_get("event_id").map_err(notification_row_error)?,
        recipient_user_id: row
            .try_get("recipient_user_id")
            .map_err(notification_row_error)?,
        recipient_merchant_id: row
            .try_get("recipient_merchant_id")
            .map_err(notification_row_error)?,
        address_masked: row
            .try_get("address_masked")
            .map_err(notification_row_error)?,
        address_ciphertext: row
            .try_get("address_ciphertext")
            .map_err(notification_row_error)?,
        template_code: row
            .try_get("template_code")
            .map_err(notification_row_error)?,
        channel: NotificationChannelKind::parse(&channel_text)
            .unwrap_or(NotificationChannelKind::InApp),
        lang: NotificationLanguage::parse(&lang_text).unwrap_or(NotificationLanguage::En),
        payload_json: row
            .try_get("payload_json")
            .map_err(notification_row_error)?,
        attempts: row.try_get("attempts").map_err(notification_row_error)?,
    }))
}

fn notification_row_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("notification row: {error}"))
}

/// A stable `[0, 10_000]` sample for the retry jitter, derived from the event id and attempt.
///
/// TS uses `Math.random()`; a deterministic sample keeps a restart (or a retried tick) on the same
/// schedule and makes the tests reproducible.
#[must_use]
pub fn jitter_sample(event_id: &str, attempt: i32) -> u32 {
    let digest = hmac_sha256(event_id.as_bytes(), format!("jitter:{attempt}").as_bytes());
    let bytes = &digest[..4];
    let value = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    value % 10_001
}

/// `seal_notification_address` for the SMS fan-out.
pub fn seal_address(vault: Option<&dyn NotificationAddressVault>, address: &str) -> Option<String> {
    vault?.seal(address, NOTIFICATION_ADDRESS_KEY).ok()
}

/// Token and credential notices are queued with the same helper as the automations.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn template() -> NotificationTemplateRow {
        NotificationTemplateRow {
            code: "PAYMENT_SETTLED".to_owned(),
            channel: NotificationChannelKind::Email,
            lang: NotificationLanguage::En,
            subject_template: Some("Payment {{reference}} settled".to_owned()),
            body_template: "We received {{amount}} for {{reference}}.".to_owned(),
            confidentiality_class: ConfidentialityClass::Merchant,
        }
    }

    #[test]
    fn template_store_selection_keeps_auth_built_ins_and_refuses_leaky_operator_rows() {
        // A clean operator row is delivered unchanged.
        let clean = select_template_from_store(
            "PAYMENT_SETTLED",
            NotificationChannelKind::Email,
            NotificationLanguage::En,
            Some(template()),
        )
        .expect("ok")
        .expect("row");
        assert_eq!(clean.body_template, template().body_template);
        // An auth code with no row falls back to the code-owned built-in.
        let builtin = select_template_from_store(
            "LOGIN_MFA",
            NotificationChannelKind::Sms,
            NotificationLanguage::Ar,
            None,
        )
        .expect("ok")
        .expect("built-in");
        assert!(builtin.confidentiality_class.is_internal());
        // A leaky operator row without a built-in fails the delivery.
        let mut leaky = template();
        leaky.body_template = "Held for sanctions screening".to_owned();
        assert!(select_template_from_store(
            "PAYMENT_SETTLED",
            NotificationChannelKind::Email,
            NotificationLanguage::En,
            Some(leaky),
        )
        .is_err());
    }

    #[test]
    fn rendering_rejects_aml_variables_outside_internal_templates() {
        let mut bad = template();
        bad.body_template = "Your AML case {{aml_case_id}} was updated".to_owned();
        let error = render_notification(&bad, &json!({ "aml_case_id": "x" })).expect_err("refusal");
        assert!(
            error.starts_with("TIPPING_OFF_TEMPLATE_REJECTED"),
            "{error}"
        );

        let mut internal = bad.clone();
        internal.confidentiality_class = ConfidentialityClass::Internal;
        let rendered = render_notification(&internal, &json!({ "aml_case_id": "case-1" }))
            .expect("internal template");
        assert!(rendered.body.contains("case-1"));
    }

    #[test]
    fn rendering_redacts_non_internal_payload_keys() {
        let rendered = render_notification(
            &template(),
            &json!({ "reference": "PL-1", "amount": "10.0000", "risk_score": 90 }),
        )
        .expect("render");
        assert_eq!(rendered.subject.as_deref(), Some("Payment PL-1 settled"));
        assert_eq!(rendered.body, "We received 10.0000 for PL-1.");
    }

    #[test]
    fn masks_hide_the_useful_part_of_an_address() {
        assert_eq!(mask_email("merchant@example.com"), "me***@example.com");
        assert_eq!(mask_email("a@example.com"), "a***@example.com");
        assert_eq!(mask_email("broken"), "br***");
        assert_eq!(mask_phone("+218 91 234 5678"), "*******5678");
        assert_eq!(mask_phone("12"), "*******");
        assert_eq!(
            mask_address(NotificationChannelKind::InApp, Some("x@y.z")),
            "in-app"
        );
        assert!(has_real_email(Some("ops@example.com")));
        assert!(!has_real_email(Some("me***@example.com")));
        assert!(!has_real_email(Some("ops@example.local")));
        assert!(!has_real_email(None));
    }

    #[test]
    fn subjects_are_rfc_2047_encoded_only_when_needed() {
        assert_eq!(encode_subject("Plain subject"), "Plain subject");
        let arabic = encode_subject("رمز الدخول");
        assert!(arabic.starts_with("=?UTF-8?B?"));
        assert!(arabic.ends_with("?="));
    }

    #[test]
    fn the_from_header_keeps_the_quoted_name() {
        let config = EmailConfiguration {
            from_email: "ops@example.com".to_owned(),
            from_name: "Payment \"Gateway\"".to_owned(),
            ..EmailConfiguration::default()
        };
        assert_eq!(
            format_from_address(&config),
            "\"Payment Gateway\" <ops@example.com>"
        );
        let nameless = EmailConfiguration {
            from_email: "ops@example.com".to_owned(),
            from_name: String::new(),
            ..EmailConfiguration::default()
        };
        assert_eq!(format_from_address(&nameless), "ops@example.com");
    }

    #[test]
    fn the_html_body_escapes_and_breaks_lines() {
        let html = body_to_html("a < b & \"c\"\nd");
        assert!(html.contains("a &lt; b &amp; &quot;c&quot;<br />d"));
        assert!(html.starts_with("<div style="));
    }

    #[test]
    fn delivery_errors_drop_codes_and_addresses() {
        assert_eq!(
            redact_delivery_error("code 123456 rejected for ops@example.com"),
            "code ****** rejected for op***@example.com"
        );
        assert!(!redact_delivery_error(&"x".repeat(2000)).contains(&"x".repeat(501)));
    }

    #[test]
    fn the_sms_payload_is_signed_over_its_own_bytes() {
        let notification = NotificationRow {
            id: Uuid::nil(),
            event_id: "evt-1".to_owned(),
            recipient_user_id: None,
            recipient_merchant_id: None,
            address_masked: "*******0000".to_owned(),
            address_ciphertext: String::new(),
            template_code: "LOGIN_MFA".to_owned(),
            channel: NotificationChannelKind::Sms,
            lang: NotificationLanguage::En,
            payload_json: json!({ "code": "123456" }),
            attempts: 0,
        };
        let rendered = RenderedNotification {
            subject: None,
            body: "Your sign-in code is 123456.".to_owned(),
            template_code: "LOGIN_MFA".to_owned(),
            confidentiality_class: ConfidentialityClass::Internal,
            subject_template: None,
            body_template: "Your sign-in code is {{code}}.".to_owned(),
        };
        let config = SmsConfiguration {
            webhook_url: "https://sms.example/hook".to_owned(),
            webhook_secret: "secret".to_owned(),
            sender_id: "PG".to_owned(),
            timeout_ms: 1_000,
            configured: true,
        };
        let request = build_sms_request(&notification, &rendered, "+218910000000", &config)
            .expect("sms request");
        assert!(request.body.contains("\"channel\":\"SMS\""));
        assert!(request.body.ends_with("\"lang\":\"en\"}"));
        assert_eq!(request.signature.len(), "sha256=".len() + 64);
        assert_eq!(request.headers()[2].0, NOTIFICATION_DELIVERY_HEADER);
    }

    #[test]
    fn the_policy_reproduces_the_ts_ordering() {
        let policy = CommunicationPolicy::default();
        assert!(policy.should_send_sms("LOGIN_MFA", true));
        assert!(!policy.should_send_sms("LOGIN_MFA", false));
        assert!(!policy.should_send_sms("PAYMENT_SETTLED", true));
        let all = CommunicationPolicy {
            sms_mode: SmsMode::All,
            ..CommunicationPolicy::default()
        };
        assert!(all.should_send_sms("PAYMENT_SETTLED", true));
        let off = CommunicationPolicy {
            sms_mode: SmsMode::Off,
            ..CommunicationPolicy::default()
        };
        assert!(!off.should_send_sms("LOGIN_MFA", true));
    }

    #[test]
    fn the_configuration_merge_prefers_the_admin_value() {
        let mut email = Map::new();
        email.insert("enabled".to_owned(), Value::Bool(true));
        email.insert("host".to_owned(), Value::String("smtp.example".to_owned()));
        email.insert(
            "from".to_owned(),
            Value::String("ops@example.com".to_owned()),
        );
        let mut secrets = Secrets::new();
        secrets.insert(
            "communication.email:smtpPassword".to_owned(),
            "s3cret".to_owned(),
        );
        let config = build_communication_configuration(&email, &Map::new(), &Map::new(), &secrets);
        assert!(config.email.configured);
        assert_eq!(config.email.smtp_host, "smtp.example");
        assert_eq!(config.email.smtp_password, "s3cret");
        assert_eq!(config.email.smtp_security, SmtpSecurity::StartTls);
        assert!(!config.sms.configured);
        assert_eq!(config.policy.sms_mode, SmsMode::CriticalOnly);

        let disabled = build_communication_configuration(
            &Map::new(),
            &Map::new(),
            &Map::new(),
            &Secrets::new(),
        );
        assert!(!disabled.email.configured);
    }

    #[test]
    fn jitter_samples_are_stable_and_bounded() {
        let sample = jitter_sample("event-1", 2);
        assert_eq!(sample, jitter_sample("event-1", 2));
        assert!(sample <= 10_000);
        assert!(jitter_sample("event-1", 3) <= 10_000);
        assert_ne!(sample, jitter_sample("event-2", 2));
    }

    #[test]
    fn legacy_payload_channel_language_and_signature() {
        let notification = NotificationRow {
            id: Uuid::nil(),
            event_id: "evt-2".to_owned(),
            recipient_user_id: None,
            recipient_merchant_id: None,
            address_masked: "me***@example.com".to_owned(),
            address_ciphertext: String::new(),
            template_code: "PAYMENT_SETTLED".to_owned(),
            channel: NotificationChannelKind::Email,
            lang: NotificationLanguage::Ar,
            payload_json: json!({}),
            attempts: 0,
        };
        let rendered = RenderedNotification {
            subject: Some("تم".to_owned()),
            body: "نص".to_owned(),
            template_code: "PAYMENT_SETTLED".to_owned(),
            confidentiality_class: ConfidentialityClass::Merchant,
            subject_template: Some("تم".to_owned()),
            body_template: "نص".to_owned(),
        };
        let config = LegacyWebhookConfiguration {
            url: "https://provider.example/hook".to_owned(),
            secret: "derived".to_owned(),
            timeout_ms: 5_000,
        };
        let request = build_legacy_webhook_request(
            &notification,
            &rendered,
            Some("merchant@example.com"),
            &config,
        )
        .expect("legacy request");
        assert!(request.body.contains("\"lang\":\"ar\""));
        assert!(request
            .body
            .contains("\"confidentialityClass\":\"MERCHANT\""));
        assert_eq!(request.timeout_ms, 5_000);
        assert_eq!(request.headers().len(), 3);
    }

    #[test]
    fn a_row_bound_notification_secret_only_opens_on_its_own_row() {
        use pg_crypto::vault::VAULT_V2_BOUND_AAD_ENABLED_ENV;
        let key = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc="; // 32 bytes of 0x07
        let mut map = std::collections::BTreeMap::new();
        map.insert(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"notification-address":"{key}"}}"#),
        );
        map.insert(VAULT_V2_BOUND_AAD_ENABLED_ENV.to_owned(), "true".to_owned());
        let vault = ProcessVault::from_map(map);
        assert!(vault.bound_aad_enabled());

        let id = Uuid::now_v7().to_string();
        let other = Uuid::now_v7().to_string();
        let sealed = vault
            .seal_bound(
                "payer@example.com",
                "notification-address",
                "notifications",
                "address_ciphertext",
                &id,
            )
            .expect("sealed");
        assert!(sealed.starts_with("v2:notification-address:"), "{sealed}");

        // The right row and column open.
        assert_eq!(
            vault
                .decrypt_bound(&sealed, "notifications", "address_ciphertext", &id)
                .as_deref(),
            Some("payer@example.com")
        );
        // A swapped row id and a swapped column are refused: the AAD no longer matches.
        assert_eq!(
            vault.decrypt_bound(&sealed, "notifications", "address_ciphertext", &other),
            None
        );
        assert_eq!(
            vault.decrypt_bound(&sealed, "notifications", "payload_json.codeCiphertext", &id),
            None
        );
        // The trait path used by the delivery worker behaves the same way.
        let trait_vault: &dyn NotificationAddressVault = &vault;
        assert_eq!(
            trait_vault.open_bound("notifications", "address_ciphertext", &id, &sealed),
            Some("payer@example.com".to_owned())
        );
        assert_eq!(
            trait_vault.open_bound("notifications", "address_ciphertext", &other, &sealed),
            None
        );
        // Re-sealing through the trait binds to the destination row id.
        let resealed = trait_vault
            .seal_row_bound(
                "payer@example.com",
                "notification-address",
                "notifications",
                "address_ciphertext",
                &other,
            )
            .expect("resealed");
        assert_eq!(
            trait_vault.open_bound("notifications", "address_ciphertext", &other, &resealed),
            Some("payer@example.com".to_owned())
        );
        assert_eq!(
            trait_vault.open_bound("notifications", "address_ciphertext", &id, &resealed),
            None
        );
    }

    #[test]
    fn with_bound_aad_off_the_reader_stays_unbound_and_still_opens_old_rows() {
        use pg_crypto::vault::VAULT_V2_BOUND_AAD_ENABLED_ENV;
        let key = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=";
        let mut map = std::collections::BTreeMap::new();
        map.insert(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"notification-address":"{key}"}}"#),
        );
        let unbound_vault = ProcessVault::from_map(map.clone());
        assert!(!unbound_vault.bound_aad_enabled());
        let id = Uuid::now_v7().to_string();
        let legacy = unbound_vault
            .seal_bound(
                "legacy@example.com",
                "notification-address",
                "notifications",
                "address_ciphertext",
                &id,
            )
            .expect("sealed");
        assert_ne!(legacy, "", "a value is always produced");

        // Turn the flag on: the legacy unbound row is still readable through the fallback ...
        map.insert(VAULT_V2_BOUND_AAD_ENABLED_ENV.to_owned(), "true".to_owned());
        let bound_vault = ProcessVault::from_map(map);
        assert!(bound_vault.bound_aad_enabled());
        assert_eq!(
            bound_vault
                .decrypt_bound(&legacy, "notifications", "address_ciphertext", &id)
                .as_deref(),
            Some("legacy@example.com")
        );
        // ... but a row-bound ciphertext is never recovered without its own row id.
        let sealed = bound_vault
            .seal_bound(
                "fresh@example.com",
                "notification-address",
                "notifications",
                "address_ciphertext",
                &id,
            )
            .expect("sealed");
        let other = Uuid::now_v7().to_string();
        assert_eq!(
            bound_vault.decrypt_bound(&sealed, "notifications", "address_ciphertext", &other),
            None
        );
    }
}
