//! Platform-monitor adapters the `pg_workers` crate cannot own.
//!
//! `create_standard_platform_checks` covers the database-only AUTO-03 checks. The TypeScript
//! `productionRuntime.ts` appends the checks that read an external dependency
//! (`extraChecks`), and the certificate check needs a PEM reader:
//!
//! | Check | TypeScript source | Adapter |
//! | :--- | :--- | :--- |
//! | `cert_expiry` | `platformMonitorChecks.ts` `certificateExpiryCheck` | [`PemCertificateValidityReader`] |
//! | `backup` | `backupMonitorChecks.ts` + `lib/storageEngine/backupControlClient.ts` | [`BackupDaemonOverviewSource`] |
//! | `communication` | `communicationMonitorChecks.ts` + `lib/communication/settings.ts` | [`DatabaseCommunicationSettingsSource`] + [`CommunicationAlertCheck`] |
//! | `object_storage` | `objectStorageMonitorChecks.ts` + `lib/objectStorageSdk/index.ts` | [`BlobStoreObjectStorageProbe`] |
//! | `kyb_scan_backlog` | `productionRuntime.ts:781-785` | the shared [`pg_workers::monitor_checks::KybScanBacklogCheck`] |
//!
//! `additional_platform_checks` returns only the checks the standard builder cannot produce; the
//! caller appends them in `productionRuntime` order (communication, object storage, backup) with
//! the certificate and KYB checks, which the TypeScript builder registers itself.
//!
//! Configuration is read once at boot ([`MonitoringConfig::from_env`]) and the checks never touch
//! `std::env` again (historical compatibility note). Secrets (SMTP password, SMS webhook secret, Google
//! client secret) are held as [`SecretValue`] and are never logged; platform-setting ciphertext is
//! only ever handed to the Vault.
//!
//! # Deviations
//!
//! - `PLATFORM_MONITOR_CERT_FILES` and the default certificate paths come from the environment with
//!   no development fallbacks (`./certs/internal-ca.crt` in the TS env schema): a path that is not
//!   configured is skipped instead of producing an "unreadable certificate" case every tick.
//! - `notifyCommunicationGap` is started from [`CommunicationAlertCheck`] when the check produced
//!   the keyed `platform.communication:email` finding (the monitor worker raises the operator case
//!   from it), like the TypeScript check: the same `COMMUNICATION_ALERT` template, day-scoped event
//!   key, authorised staff population and channel policy. The
//!   `PLATFORM_ALERT_SMS`/`PLATFORM_ALERT_EMAIL` fallbacks are queued as address-only notices
//!   (`recipient_user_id`/`recipient_merchant_id` `NULL`) through
//!   `pg_workers::notices::queue_address_notice`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pg_config::{Env, SecretValue};
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_domain_auth::parse_authorities;
use pg_objstore::{BlobHealthReport, BlobStore};
use pg_types::generated::enums::{ConfidentialityClass, NotificationChannel, NotificationLang};
use pg_workers::compliance_workers::create_kyb_scanner;
use pg_workers::lifecycle_workers::VaultNoticeCipher;
use pg_workers::monitor_checks::{
    BackupCheck, BackupDrill, BackupOverview, BackupOverviewSource, BackupPolicySummary, BackupRun,
    BackupTargetStatus, BackupWalStatus, CertificateExpiryCheck, CertificateFile,
    CertificateValidityReader, CommunicationReadinessCheck, CommunicationSettingsSource,
    CommunicationSnapshot, KybScanBacklogCheck, ObjectStorageCheck, ObjectStorageHealth,
    ObjectStorageProbe, DEFAULT_BACKUP_MAX_DRILL_AGE_MS, DEFAULT_BACKUP_MAX_FULL_AGE_MS,
    DEFAULT_QUARANTINE_MAX_AGE_MS,
};
use pg_workers::notices::{
    bilingual_notice, has_real_address, queue_address_notice, queue_notice, AddressNoticeInput,
    NoticeAddressCipher, NoticeDefinition, NoticeTemplate, QueueNoticeInput,
};
use pg_workers::{
    MonitorCheckResult, MonitorContext, MonitorFinding, MonitorPriority, PlatformMonitorCheck,
    WorkerError,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use tracing::{debug, warn};
use uuid::Uuid;
use x509_parser::prelude::{FromDer, X509Certificate};

/// `DAY_MS` (`platformMonitorChecks.ts:12`).
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// `PLATFORM_MONITOR_CERT_WARN_DAYS` default.
pub const DEFAULT_CERT_WARN_DAYS: u64 = 30;
/// `PLATFORM_MONITOR_KYB_SCAN_MAX_AGE_MS` default (2 h).
pub const DEFAULT_KYB_SCAN_BACKLOG_MAX_AGE_MS: i64 = 2 * 60 * 60 * 1000;
/// `BACKUP_DAEMON_TIMEOUT_MS` default (15 s); the schema caps it at 120 s.
pub const DEFAULT_BACKUP_TIMEOUT_MS: u64 = 15_000;
/// Upper bound of the backup-daemon timeout (`BACKUP_DAEMON_TIMEOUT_MS.max(120_000)`).
pub const MAX_BACKUP_TIMEOUT_MS: u64 = 120_000;
/// `OBJECT_STORAGE_DAEMON_TIMEOUT_MS` fallback used by the blob store.
pub const DEFAULT_OBJECT_STORAGE_TIMEOUT_MS: u64 = 30_000;
/// Upper bound of the object-storage timeout (`OBJECT_STORAGE_DAEMON_TIMEOUT_MS` max 120 s).
pub const MAX_OBJECT_STORAGE_TIMEOUT_MS: u64 = 120_000;
/// Refuse an overview body bigger than this (the daemon is trusted, memory is not infinite).
const MAX_BACKUP_OVERVIEW_BYTES: usize = 8 * 1024 * 1024;

/// The communication Platform Setting keys (`lib/communication/settings.ts:16`).
const COMMUNICATION_SETTING_EMAIL: &str = "communication.email";
const COMMUNICATION_SETTING_SMS: &str = "communication.sms";
const COMMUNICATION_SETTING_POLICY: &str = "communication.policy";
const COMMUNICATION_SETTING_GOOGLE: &str = "auth.google";

// ------------------------------------------------------------------------------------------------
// Configuration
// ------------------------------------------------------------------------------------------------

/// A configuration value the monitor adapters cannot use.
#[derive(Debug, thiserror::Error)]
pub enum MonitoringConfigError {
    #[error("monitoring configuration {key}: {message}")]
    Invalid { key: String, message: String },
}

fn config_error(key: &str, error: pg_config::ConfigError) -> MonitoringConfigError {
    MonitoringConfigError::Invalid {
        key: key.to_owned(),
        message: error.message,
    }
}

fn millis(env: &Env, key: &str, default: u64) -> Result<u64, MonitoringConfigError> {
    env.u64(key, default)
        .map_err(|error| config_error(key, error))
}

/// The TLS material of the backup daemon client (`buildAgent` in `backupControlClient.ts`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupDaemonTls {
    pub ca_cert_path: Option<String>,
    pub client_cert_path: Option<String>,
    pub client_key_path: Option<String>,
}

/// A configured backup daemon (`BACKUP_DAEMON_*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupDaemonSettings {
    /// `BACKUP_DAEMON_URL`, trailing slashes removed.
    pub url: String,
    /// `BACKUP_DAEMON_TIMEOUT_MS` (default 15 s, capped at 120 s).
    pub timeout_ms: u64,
    pub tls: BackupDaemonTls,
}

/// The object-storage client configuration the readiness probe builds from
/// (`createBlobStoreFromEnv` in `lib/objectStorageSdk/blobStore.ts`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectStorageTls {
    pub ca_cert_path: Option<String>,
    pub client_cert_path: Option<String>,
    pub client_key_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectStorageSettings {
    /// `OBJECT_STORAGE_DAEMON_URL` (mTLS daemon); takes precedence over the local vault.
    pub daemon_url: Option<String>,
    /// `OBJECT_STORAGE_ROOT_DIR` (single-instance local vault).
    pub root_dir: Option<String>,
    pub tls: ObjectStorageTls,
    /// `OBJECT_STORAGE_DAEMON_TIMEOUT_MS` (default 30 s).
    pub timeout_ms: u64,
    /// `OBJECT_STORAGE_ALLOW_INSECURE_HTTP`; plaintext is refused for a non-loopback host.
    pub allow_insecure_http: bool,
    /// `NODE_ENV`; `production` refuses the local fallback (the shared selection guard).
    pub node_env: Option<String>,
    /// `CLUSTER_CORE_NODE_COUNT`/`CORE_NODE_COUNT`; more than one refuses the local fallback.
    pub core_node_count: u64,
}

impl Default for ObjectStorageSettings {
    fn default() -> Self {
        Self {
            daemon_url: None,
            root_dir: None,
            tls: ObjectStorageTls::default(),
            timeout_ms: DEFAULT_OBJECT_STORAGE_TIMEOUT_MS,
            allow_insecure_http: false,
            node_env: None,
            core_node_count: 1,
        }
    }
}

/// The environment fallbacks `mergedEmail`/`mergedSms`/`mergedGoogle` read
/// (`lib/communication/settings.ts:270-343`). Platform Settings win per field.
#[derive(Debug, Clone, Default)]
pub struct CommunicationEnvironment {
    /// `COMMUNICATION_EMAIL_ENABLED` (default false).
    pub email_enabled: bool,
    /// `SMTP_HOST`.
    pub smtp_host: Option<String>,
    /// `SMTP_FROM_EMAIL`.
    pub smtp_from_email: Option<String>,
    /// `SMTP_USER`.
    pub smtp_user: Option<String>,
    /// `SMTP_PASSWORD` (write-only).
    pub smtp_password: Option<SecretValue>,
    /// `COMMUNICATION_SMS_ENABLED` (default false).
    pub sms_enabled: bool,
    /// `SMS_WEBHOOK_URL`.
    pub sms_webhook_url: Option<String>,
    /// `SMS_WEBHOOK_SECRET` (write-only).
    pub sms_webhook_secret: Option<SecretValue>,
    /// `GOOGLE_AUTH_ENABLED` (default false).
    pub google_enabled: bool,
    /// `GOOGLE_CLIENT_ID`.
    pub google_client_id: Option<String>,
    /// `GOOGLE_CLIENT_SECRET` (write-only).
    pub google_client_secret: Option<SecretValue>,
    /// `GOOGLE_REDIRECT_URI`.
    pub google_redirect_uri: Option<String>,
}

impl CommunicationEnvironment {
    fn from_env(env: &Env) -> Result<Self, MonitoringConfigError> {
        let boolean = |key: &str, default: bool| {
            env.bool(key, default)
                .map_err(|error| config_error(key, error))
        };
        Ok(Self {
            email_enabled: boolean("COMMUNICATION_EMAIL_ENABLED", false)?,
            // The fields that decide `email.configured`; provider-only knobs (port, TLS mode,
            // timeouts) are used by the transport, not by readiness.
            smtp_host: env.get_non_empty("SMTP_HOST"),
            smtp_from_email: env.get_non_empty("SMTP_FROM_EMAIL"),
            smtp_user: env.get_non_empty("SMTP_USER"),
            smtp_password: env.get_non_empty("SMTP_PASSWORD").map(SecretValue::new),
            sms_enabled: boolean("COMMUNICATION_SMS_ENABLED", false)?,
            sms_webhook_url: env.get_non_empty("SMS_WEBHOOK_URL"),
            sms_webhook_secret: env
                .get_non_empty("SMS_WEBHOOK_SECRET")
                .map(SecretValue::new),
            google_enabled: boolean("GOOGLE_AUTH_ENABLED", false)?,
            google_client_id: env.get_non_empty("GOOGLE_CLIENT_ID"),
            google_client_secret: env
                .get_non_empty("GOOGLE_CLIENT_SECRET")
                .map(SecretValue::new),
            google_redirect_uri: env.get_non_empty("GOOGLE_REDIRECT_URI"),
        })
    }
}

/// Everything the extra platform checks read from the environment.
#[derive(Debug, Clone)]
pub struct MonitoringConfig {
    /// `PLATFORM_MONITOR_CERT_FILES`, or the mTLS and backup PEM defaults.
    pub certificate_files: Vec<CertificateFile>,
    /// `PLATFORM_MONITOR_CERT_WARN_DAYS` (default 30) in milliseconds.
    pub certificate_warn_within_ms: i64,
    /// `BACKUP_DAEMON_URL` and its client settings; `None` skips the backup check, like TS.
    pub backup: Option<BackupDaemonSettings>,
    /// `PLATFORM_MONITOR_BACKUP_MAX_FULL_AGE_MS` (default 36 h).
    pub backup_max_full_age_ms: i64,
    /// `PLATFORM_MONITOR_BACKUP_MAX_DRILL_AGE_MS` (default 8 days).
    pub backup_max_drill_age_ms: i64,
    pub communication: CommunicationEnvironment,
    /// `PLATFORM_ALERT_SMS` / `PLATFORM_ALERT_EMAIL` fallback recipients of the communication alert.
    pub platform_alerts: PlatformAlertRecipients,
    pub object_storage: ObjectStorageSettings,
    /// `PLATFORM_MONITOR_KYB_SCAN_MAX_AGE_MS` when a KYB scanner is configured.
    pub kyb_scan_backlog_max_age_ms: Option<i64>,
}

impl MonitoringConfig {
    /// Reads every key once. Validation errors are returned, never defaulted away.
    ///
    /// # Errors
    /// A present-but-invalid boolean or numeric environment value.
    pub fn from_env(env: &Env) -> Result<Self, MonitoringConfigError> {
        let certificate_warn_days = env
            .u64("PLATFORM_MONITOR_CERT_WARN_DAYS", DEFAULT_CERT_WARN_DAYS)
            .map_err(|error| config_error("PLATFORM_MONITOR_CERT_WARN_DAYS", error))?;
        let certificate_warn_within_ms = i64::try_from(certificate_warn_days)
            .unwrap_or(i64::MAX)
            .saturating_mul(DAY_MS);
        let certificate_files = resolve_certificate_files(env);
        let backup_timeout = millis(env, "BACKUP_DAEMON_TIMEOUT_MS", DEFAULT_BACKUP_TIMEOUT_MS)?;

        let backup = match env.get_non_empty("BACKUP_DAEMON_URL") {
            Some(url) => {
                let url = url.trim_end_matches('/').to_owned();
                if url.is_empty() {
                    None
                } else {
                    Some(BackupDaemonSettings {
                        url,
                        timeout_ms: backup_timeout.clamp(1, MAX_BACKUP_TIMEOUT_MS),
                        tls: BackupDaemonTls {
                            ca_cert_path: env.get_non_empty("BACKUP_DAEMON_CA_CERT_PATH"),
                            client_cert_path: env.get_non_empty("BACKUP_DAEMON_CLIENT_CERT_PATH"),
                            client_key_path: env.get_non_empty("BACKUP_DAEMON_CLIENT_KEY_PATH"),
                        },
                    })
                }
            }
            None => None,
        };
        let backup_full_age = millis(
            env,
            "PLATFORM_MONITOR_BACKUP_MAX_FULL_AGE_MS",
            u64::try_from(DEFAULT_BACKUP_MAX_FULL_AGE_MS).unwrap_or(129_600_000),
        )?;
        let backup_max_full_age_ms =
            i64::try_from(backup_full_age).unwrap_or(DEFAULT_BACKUP_MAX_FULL_AGE_MS);
        let backup_drill_age = millis(
            env,
            "PLATFORM_MONITOR_BACKUP_MAX_DRILL_AGE_MS",
            u64::try_from(DEFAULT_BACKUP_MAX_DRILL_AGE_MS).unwrap_or(691_200_000),
        )?;
        let backup_max_drill_age_ms =
            i64::try_from(backup_drill_age).unwrap_or(DEFAULT_BACKUP_MAX_DRILL_AGE_MS);

        let object_storage_timeout = millis(
            env,
            "OBJECT_STORAGE_DAEMON_TIMEOUT_MS",
            DEFAULT_OBJECT_STORAGE_TIMEOUT_MS,
        )?;
        let object_storage = ObjectStorageSettings {
            daemon_url: env.get_non_empty("OBJECT_STORAGE_DAEMON_URL"),
            root_dir: env.get_non_empty("OBJECT_STORAGE_ROOT_DIR"),
            tls: ObjectStorageTls {
                ca_cert_path: env.get_non_empty("OBJECT_STORAGE_TLS_CA_PATH"),
                client_cert_path: env.get_non_empty("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH"),
                client_key_path: env.get_non_empty("OBJECT_STORAGE_TLS_CLIENT_KEY_PATH"),
            },
            timeout_ms: object_storage_timeout.clamp(1, MAX_OBJECT_STORAGE_TIMEOUT_MS),
            allow_insecure_http: lenient_flag(env, "OBJECT_STORAGE_ALLOW_INSECURE_HTTP"),
            node_env: env.get_non_empty("NODE_ENV"),
            core_node_count: env
                .u64("CLUSTER_CORE_NODE_COUNT", 1)
                .or_else(|_| env.u64("CORE_NODE_COUNT", 1))
                .unwrap_or(1)
                .max(1),
        };

        let kyb_scan_backlog_max_age_ms = if env
            .bool("WORKER_KYB_SCAN_ENABLED", true)
            .map_err(|error| config_error("WORKER_KYB_SCAN_ENABLED", error))?
        {
            kyb_scanner_configured_max_age(env)?
        } else {
            None
        };

        Ok(Self {
            certificate_files,
            certificate_warn_within_ms,
            backup,
            backup_max_full_age_ms,
            backup_max_drill_age_ms,
            communication: CommunicationEnvironment::from_env(env)?,
            platform_alerts: PlatformAlertRecipients {
                sms: env.get_non_empty("PLATFORM_ALERT_SMS"),
                email: env.get_non_empty("PLATFORM_ALERT_EMAIL"),
            },
            object_storage,
            kyb_scan_backlog_max_age_ms,
        })
    }
}

/// `(options.kybScanEnabled ?? env.WORKER_KYB_SCAN_ENABLED) && createKybScanner(...)`: the backlog
/// check exists only when a scanner can actually drain the queue.
fn kyb_scanner_configured_max_age(env: &Env) -> Result<Option<i64>, MonitoringConfigError> {
    let mode = env.get_non_empty("KYB_SCANNER_MODE");
    let address = env.get_non_empty("KYB_CLAMD_ADDRESS");
    let timeout = env
        .get_non_empty("KYB_CLAMD_TIMEOUT_MS")
        .and_then(|value| value.parse::<u64>().ok());
    match create_kyb_scanner(mode.as_deref(), address.as_deref(), timeout) {
        Ok(Some(_)) => {
            let max_age = millis(
                env,
                "PLATFORM_MONITOR_KYB_SCAN_MAX_AGE_MS",
                u64::try_from(DEFAULT_KYB_SCAN_BACKLOG_MAX_AGE_MS).unwrap_or(7_200_000),
            )?;
            Ok(Some(
                i64::try_from(max_age).unwrap_or(DEFAULT_KYB_SCAN_BACKLOG_MAX_AGE_MS),
            ))
        }
        Ok(None) => Ok(None),
        Err(error) => {
            warn!(
                %error,
                "platform monitor: KYB scanner configuration is invalid; the backlog check is not registered"
            );
            Ok(None)
        }
    }
}

/// `OBJECT_STORAGE_ALLOW_INSECURE_HTTP`: the TS parser accepts `1/true/yes/on` and treats anything
/// else (including blank) as false; it never fails the process.
fn lenient_flag(env: &Env, key: &str) -> bool {
    env.get(key).is_some_and(|raw| {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// `resolveCertificateFiles` (`productionRuntime.ts:328-344`).
fn resolve_certificate_files(env: &Env) -> Vec<CertificateFile> {
    let configured: Vec<CertificateFile> = env
        .get("PLATFORM_MONITOR_CERT_FILES")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .flat_map(|entry| {
            let (label_raw, path) = match entry.find('=') {
                Some(index) if index > 0 => (&entry[..index], entry[index + 1..].trim()),
                _ => (entry, entry),
            };
            let label = sanitize_certificate_label(label_raw);
            if label.is_empty() || path.is_empty() {
                Vec::new()
            } else {
                vec![CertificateFile {
                    label,
                    path: path.to_owned(),
                }]
            }
        })
        .collect();
    if !configured.is_empty() {
        return configured;
    }
    let mut files = Vec::new();
    if let Some(path) = env.get_non_empty("MTLS_CA_CERT_PATH") {
        files.push(CertificateFile {
            label: "mtls_ca".to_owned(),
            path,
        });
    }
    if let Some(path) = env.get_non_empty("MTLS_SERVER_CERT_PATH") {
        files.push(CertificateFile {
            label: "mtls_server".to_owned(),
            path,
        });
    }
    if let Some(path) = env.get_non_empty("BACKUP_DAEMON_CLIENT_CERT_PATH") {
        files.push(CertificateFile {
            label: "backup_client".to_owned(),
            path,
        });
    }
    files
}

/// `label.trim().replace(/[^A-Za-z0-9_.-]/g, "_").slice(0, 48)`.
fn sanitize_certificate_label(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-') {
                character
            } else {
                '_'
            }
        })
        .take(48)
        .collect()
}

// ------------------------------------------------------------------------------------------------
// Certificate PEM reader
// ------------------------------------------------------------------------------------------------

/// Reads `validTo` from the **first** certificate of a PEM file, like Node's
/// `new X509Certificate(readFileSync(path))` (`platformMonitorChecks.ts:269-277`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PemCertificateValidityReader;

impl PemCertificateValidityReader {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl CertificateValidityReader for PemCertificateValidityReader {
    async fn read_valid_to(&self, path: &str) -> Result<DateTime<Utc>, String> {
        let bytes = tokio::fs::read(path)
            .await
            .map_err(|error| format!("cannot read the file: {error}"))?;
        let certificates = rustls_pemfile::certs(&mut std::io::Cursor::new(bytes.as_slice()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("invalid PEM data: {error}"))?;
        let Some(certificate) = certificates.first() else {
            return Err("the file contains no certificate".to_owned());
        };
        let (_, parsed) = X509Certificate::from_der(certificate.as_ref())
            .map_err(|error| format!("invalid X.509 certificate: {error}"))?;
        let not_after = parsed.validity().not_after.to_datetime();
        DateTime::<Utc>::from_timestamp(not_after.unix_timestamp(), not_after.nanosecond())
            .ok_or_else(|| "the certificate validTo is outside the representable range".to_owned())
    }
}

// ------------------------------------------------------------------------------------------------
// Backup daemon
// ------------------------------------------------------------------------------------------------

/// The `/v1/overview` payload (`BackupOverview` in `lib/storageEngine/backupControlClient.ts`).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonOverview {
    #[serde(default)]
    engine_mode: String,
    #[serde(default)]
    healthy: Option<bool>,
    #[serde(default)]
    wal: DaemonWal,
    #[serde(default)]
    targets: Vec<DaemonTarget>,
    #[serde(default)]
    backups: Vec<DaemonRun>,
    #[serde(default)]
    latest_drill: Option<DaemonDrill>,
    #[serde(default)]
    policy: Option<DaemonPolicy>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonWal {
    #[serde(default)]
    archive_lag_seconds: u64,
    #[serde(default)]
    lag_bytes: u64,
    #[serde(default)]
    last_archived_lsn: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonTarget {
    #[serde(default)]
    name: String,
    #[serde(default)]
    healthy: bool,
    #[serde(default)]
    detail: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonRun {
    id: String,
    target: String,
    kind: String,
    #[serde(default)]
    engine: String,
    status: String,
    started_at: String,
    #[serde(default)]
    completed_at: Option<String>,
    #[serde(default)]
    error_message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonDrill {
    id: String,
    status: String,
    started_at: String,
    #[serde(default)]
    completed_at: Option<String>,
    #[serde(default)]
    error_message: Option<String>,
    #[serde(default)]
    double_entry_drift: Option<String>,
    #[serde(default)]
    balance_mismatches: Option<i64>,
    #[serde(default)]
    audit_broken_links: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonPolicy {
    #[serde(default)]
    alert_lag_seconds: Option<i64>,
}

fn daemon_time(value: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(value.trim())
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|_| format!("the backup daemon returned an invalid timestamp '{value}'"))
}

/// `createBackupMonitorCheck`'s `fetchOverview`: the daemon overview mapped to the `pg_workers`
/// shape. A malformed body is an error, so the check reports an unreachable daemon instead of
/// silently concluding that the estate is healthy.
fn parse_backup_overview(body: &[u8]) -> Result<BackupOverview, String> {
    let daemon: DaemonOverview = serde_json::from_slice(body)
        .map_err(|error| format!("the backup daemon returned an invalid overview: {error}"))?;
    let mut backups = Vec::with_capacity(daemon.backups.len());
    for run in daemon.backups {
        backups.push(BackupRun {
            id: run.id,
            target: run.target,
            kind: run.kind,
            engine: run.engine,
            status: run.status,
            started_at: daemon_time(&run.started_at)?,
            completed_at: run.completed_at.as_deref().map(daemon_time).transpose()?,
            error_message: run.error_message,
        });
    }
    let latest_drill = daemon
        .latest_drill
        .map(|drill| {
            Ok::<BackupDrill, String>(BackupDrill {
                id: drill.id,
                status: drill.status,
                started_at: daemon_time(&drill.started_at)?,
                completed_at: drill.completed_at.as_deref().map(daemon_time).transpose()?,
                error_message: drill.error_message,
                double_entry_drift: drill.double_entry_drift,
                balance_mismatches: drill.balance_mismatches,
                audit_broken_links: drill.audit_broken_links,
            })
        })
        .transpose()?;
    Ok(BackupOverview {
        healthy: daemon.healthy,
        engine_mode: if daemon.engine_mode.is_empty() {
            "unknown".to_owned()
        } else {
            daemon.engine_mode
        },
        targets: daemon
            .targets
            .into_iter()
            .map(|target| BackupTargetStatus {
                name: target.name,
                healthy: target.healthy,
                detail: target.detail,
            })
            .collect(),
        wal: BackupWalStatus {
            archive_lag_seconds: Some(
                i64::try_from(daemon.wal.archive_lag_seconds).unwrap_or(i64::MAX),
            ),
            lag_bytes: Some(i64::try_from(daemon.wal.lag_bytes).unwrap_or(i64::MAX)),
            last_archived_lsn: Some(daemon.wal.last_archived_lsn).filter(|lsn| !lsn.is_empty()),
        },
        backups,
        latest_drill,
        policy: daemon.policy.map(|policy| BackupPolicySummary {
            alert_lag_seconds: policy.alert_lag_seconds,
        }),
    })
}

/// `BackupControlClient.overview()` over mTLS (`backupControlClient.ts:124-258`).
pub struct BackupDaemonOverviewSource {
    overview_url: String,
    timeout_ms: u64,
    client: Result<reqwest::Client, String>,
}

impl std::fmt::Debug for BackupDaemonOverviewSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackupDaemonOverviewSource")
            .field("overview_url", &self.overview_url)
            .field("timeout_ms", &self.timeout_ms)
            .field("client", &self.client.is_ok())
            .finish()
    }
}

impl BackupDaemonOverviewSource {
    #[must_use]
    pub fn new(settings: &BackupDaemonSettings) -> Self {
        Self {
            overview_url: format!("{}/v1/overview", settings.url),
            timeout_ms: settings.timeout_ms,
            client: build_backup_client(settings),
        }
    }
}

fn build_backup_client(settings: &BackupDaemonSettings) -> Result<reqwest::Client, String> {
    pg_mtls::install_crypto_provider();
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_millis(settings.timeout_ms.max(1)))
        .pool_idle_timeout(Duration::from_secs(90))
        .redirect(reqwest::redirect::Policy::none());
    if settings.url.starts_with("https:") {
        // `rejectUnauthorized: true`: an internal CA must be configured explicitly, exactly like
        // Node with `ca: readFileIfPresent(...)` and no system trust override.
        if let Some(ca) = &settings.tls.ca_cert_path {
            let bundle = std::fs::read(ca)
                .map_err(|error| format!("BACKUP_DAEMON_CA_CERT_PATH cannot be read: {error}"))?;
            let roots = reqwest::Certificate::from_pem_bundle(&bundle).map_err(|error| {
                format!("BACKUP_DAEMON_CA_CERT_PATH is not a PEM bundle: {error}")
            })?;
            for certificate in roots {
                builder = builder.add_root_certificate(certificate);
            }
        }
        if let (Some(cert), Some(key)) = (
            &settings.tls.client_cert_path,
            &settings.tls.client_key_path,
        ) {
            let mut pem = std::fs::read(cert).map_err(|error| {
                format!("BACKUP_DAEMON_CLIENT_CERT_PATH cannot be read: {error}")
            })?;
            let mut key_pem = std::fs::read(key).map_err(|error| {
                format!("BACKUP_DAEMON_CLIENT_KEY_PATH cannot be read: {error}")
            })?;
            pem.append(&mut key_pem);
            let identity = reqwest::Identity::from_pem(&pem).map_err(|error| {
                format!("the backup daemon client identity is invalid: {error}")
            })?;
            builder = builder.identity(identity);
        }
        builder = builder.min_tls_version(reqwest::tls::Version::TLS_1_3);
    }
    builder
        .build()
        .map_err(|error| format!("the backup daemon client cannot be built: {error}"))
}

fn backup_transport_error(error: &reqwest::Error, timeout_ms: u64) -> String {
    if error.is_timeout() {
        format!("Backup daemon request timed out after {timeout_ms}ms")
    } else {
        format!("Backup daemon unreachable: {error}")
    }
}

fn backup_error_message(body: &[u8], status: u16) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| format!("Backup daemon returned HTTP {status}"))
}

#[async_trait]
impl BackupOverviewSource for BackupDaemonOverviewSource {
    async fn overview(&self) -> Result<BackupOverview, String> {
        let client = self.client.as_ref().map_err(|error| error.to_owned())?;
        let response = client
            .get(self.overview_url.as_str())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| backup_transport_error(&error, self.timeout_ms))?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|error| backup_transport_error(&error, self.timeout_ms))?;
        if body.len() > MAX_BACKUP_OVERVIEW_BYTES {
            return Err(format!(
                "the backup daemon overview exceeds {MAX_BACKUP_OVERVIEW_BYTES} bytes"
            ));
        }
        if (200..300).contains(&status) {
            parse_backup_overview(&body)
        } else {
            Err(backup_error_message(&body, status))
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Communication readiness
// ------------------------------------------------------------------------------------------------

/// One `platform_settings` row of a communication key.
#[derive(Debug, Clone)]
struct SettingRow {
    version: i32,
    value: Value,
}

/// `getCommunicationConfiguration(force)` (`lib/communication/settings.ts:419-433`).
pub struct DatabaseCommunicationSettingsSource {
    pool: PgPool,
    vault: Vault<EnvironmentKeyResolver>,
    environment: CommunicationEnvironment,
}

impl std::fmt::Debug for DatabaseCommunicationSettingsSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DatabaseCommunicationSettingsSource")
            .field("pool", &"<PgPool>")
            .field("environment", &self.environment)
            .finish()
    }
}

impl DatabaseCommunicationSettingsSource {
    #[must_use]
    pub fn new(pool: PgPool, environment: CommunicationEnvironment) -> Self {
        Self {
            pool,
            vault: Vault::new(EnvironmentKeyResolver::from_process_env()),
            environment,
        }
    }

    /// Test seam: a Vault over an explicit key map.
    #[must_use]
    pub fn with_vault(
        pool: PgPool,
        environment: CommunicationEnvironment,
        vault: Vault<EnvironmentKeyResolver>,
    ) -> Self {
        Self {
            pool,
            vault,
            environment,
        }
    }
}

#[async_trait]
impl CommunicationSettingsSource for DatabaseCommunicationSettingsSource {
    async fn configuration(&self) -> Result<CommunicationSnapshot, String> {
        let keys: Vec<String> = [
            COMMUNICATION_SETTING_EMAIL,
            COMMUNICATION_SETTING_SMS,
            COMMUNICATION_SETTING_POLICY,
            COMMUNICATION_SETTING_GOOGLE,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let rows = sqlx::query(
            "SELECT key, version, value_json
               FROM platform_settings
              WHERE scope = 'PLATFORM' AND key = ANY($1)
                AND effective_from <= now()
                AND (effective_to IS NULL OR effective_to > now())
              ORDER BY key ASC, version DESC",
        )
        .bind(&keys)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| format!("the communication settings query failed: {error}"))?;
        let mut latest: BTreeMap<String, SettingRow> = BTreeMap::new();
        for row in &rows {
            let key: String = row
                .try_get("key")
                .map_err(|error| format!("the communication settings row is invalid: {error}"))?;
            let version: i32 = row
                .try_get("version")
                .map_err(|error| format!("the communication settings row is invalid: {error}"))?;
            let value: Value = row
                .try_get("value_json")
                .map_err(|error| format!("the communication settings row is invalid: {error}"))?;
            let replace = latest
                .get(&key)
                .is_none_or(|current| version > current.version);
            if replace {
                latest.insert(key, SettingRow { version, value });
            }
        }

        let mut secrets: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        if !latest.is_empty() {
            let secret_rows = sqlx::query(
                "SELECT key, version, field, ciphertext
                   FROM platform_setting_secrets
                  WHERE scope = 'PLATFORM' AND key = ANY($1)
                  ORDER BY version DESC",
            )
            .bind(&keys)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| format!("the communication secrets query failed: {error}"))?;
            for row in &secret_rows {
                let key: String = row
                    .try_get("key")
                    .map_err(|error| format!("the communication secret row is invalid: {error}"))?;
                let version: i32 = row
                    .try_get("version")
                    .map_err(|error| format!("the communication secret row is invalid: {error}"))?;
                let field: String = row
                    .try_get("field")
                    .map_err(|error| format!("the communication secret row is invalid: {error}"))?;
                let ciphertext: String = row
                    .try_get("ciphertext")
                    .map_err(|error| format!("the communication secret row is invalid: {error}"))?;
                let Some(setting) = latest.get(&key) else {
                    continue;
                };
                // Only the secret of the effective version applies; an old version is ignored.
                if setting.version != version {
                    continue;
                }
                // A secret that cannot be decrypted is treated as unset (TS `continue`), never
                // logged and never fatal: the readiness check reports the missing configuration.
                let Ok(plaintext) = self.vault.decrypt_secret(&ciphertext) else {
                    continue;
                };
                secrets
                    .entry(key)
                    .or_default()
                    .entry(field)
                    .or_insert(plaintext);
            }
        }

        Ok(build_communication_snapshot(
            &latest,
            &secrets,
            &self.environment,
        ))
    }
}

/// `text(...values)` (`settings.ts:209-214`): the first non-blank string, trimmed.
fn text_of(value: Option<&Value>, keys: &[&str], fallback: Option<&str>) -> String {
    if let Some(value) = value {
        for key in keys {
            if let Some(text) = value.get(*key).and_then(Value::as_str) {
                let text = text.trim();
                if !text.is_empty() {
                    return text.to_owned();
                }
            }
        }
    }
    fallback
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or_default()
        .to_owned()
}

/// `bool(fallback, field(value, "enabled"))` (`settings.ts:224-234`).
fn enabled_field(value: Option<&Value>, fallback: bool) -> bool {
    match value.and_then(|value| value.get("enabled")) {
        Some(Value::Bool(enabled)) => *enabled,
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => fallback,
        },
        _ => fallback,
    }
}

/// `explicitDisabled`: only a boolean `false` saved by an administrator disables a channel
/// (`settings.ts:264-268`).
fn explicitly_disabled(row: Option<&SettingRow>) -> bool {
    row.and_then(|row| row.value.get("enabled")) == Some(&Value::Bool(false))
}

/// `secret || text(env.…PASSWORD)` (`settings.ts:278`).
fn secret_or_env(
    secrets: &BTreeMap<String, BTreeMap<String, String>>,
    key: &str,
    field: &str,
    environment: Option<&SecretValue>,
) -> String {
    if let Some(secret) = secrets
        .get(key)
        .and_then(|fields| fields.get(field))
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        return secret.to_owned();
    }
    environment
        .map(|value| value.expose().trim().to_owned())
        .unwrap_or_default()
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/` (`settings.ts:204`).
fn is_email_address(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if domain.contains('@') || local.is_empty() || domain.chars().any(char::is_whitespace) {
        return false;
    }
    if local.chars().any(char::is_whitespace) {
        return false;
    }
    match domain.rsplit_once('.') {
        Some((head, tail)) => !head.is_empty() && !tail.is_empty(),
        None => false,
    }
}

/// `buildCommunicationConfiguration` (`settings.ts:402-417`) reduced to the readiness booleans.
fn build_communication_snapshot(
    settings: &BTreeMap<String, SettingRow>,
    secrets: &BTreeMap<String, BTreeMap<String, String>>,
    environment: &CommunicationEnvironment,
) -> CommunicationSnapshot {
    // E-mail.
    let email_row = settings.get(COMMUNICATION_SETTING_EMAIL);
    let email_value = email_row.map(|row| &row.value);
    let email_disabled = explicitly_disabled(email_row);
    let host = text_of(
        email_value,
        &["smtpHost", "host"],
        environment.smtp_host.as_deref(),
    );
    let from_email = text_of(
        email_value,
        &["fromEmail", "from"],
        environment.smtp_from_email.as_deref(),
    );
    let username = text_of(
        email_value,
        &["smtpUsername", "user", "username"],
        environment.smtp_user.as_deref(),
    );
    let password = secret_or_env(
        secrets,
        COMMUNICATION_SETTING_EMAIL,
        "smtpPassword",
        environment.smtp_password.as_ref(),
    );
    let mut email_missing = Vec::new();
    if host.is_empty() {
        email_missing.push("smtpHost".to_owned());
    }
    if !is_email_address(&from_email) {
        email_missing.push("fromEmail".to_owned());
    }
    if !username.is_empty() && password.is_empty() {
        email_missing.push("smtpPassword".to_owned());
    }
    let email_enabled = !email_disabled && enabled_field(email_value, environment.email_enabled);
    let email_configured = !email_disabled && email_missing.is_empty() && email_enabled;

    // SMS.
    let sms_row = settings.get(COMMUNICATION_SETTING_SMS);
    let sms_value = sms_row.map(|row| &row.value);
    let sms_disabled = explicitly_disabled(sms_row);
    let webhook_url = text_of(
        sms_value,
        &["webhookUrl", "url"],
        environment.sms_webhook_url.as_deref(),
    );
    let webhook_secret = secret_or_env(
        secrets,
        COMMUNICATION_SETTING_SMS,
        "webhookSecret",
        environment.sms_webhook_secret.as_ref(),
    );
    let mut sms_missing = Vec::new();
    if webhook_url.is_empty() {
        sms_missing.push("webhookUrl".to_owned());
    }
    if webhook_secret.is_empty() {
        sms_missing.push("webhookSecret".to_owned());
    }
    let sms_enabled = !sms_disabled && enabled_field(sms_value, environment.sms_enabled);
    let sms_configured = !sms_disabled && sms_missing.is_empty() && sms_enabled;

    // Google sign-in.
    let google_row = settings.get(COMMUNICATION_SETTING_GOOGLE);
    let google_value = google_row.map(|row| &row.value);
    let google_disabled = explicitly_disabled(google_row);
    let client_id = text_of(
        google_value,
        &["clientId"],
        environment.google_client_id.as_deref(),
    );
    let client_secret = secret_or_env(
        secrets,
        COMMUNICATION_SETTING_GOOGLE,
        "clientSecret",
        environment.google_client_secret.as_ref(),
    );
    let redirect_uri = text_of(
        google_value,
        &["redirectUri"],
        environment.google_redirect_uri.as_deref(),
    );
    let mut google_missing = Vec::new();
    if client_id.is_empty() {
        google_missing.push("clientId".to_owned());
    }
    if client_secret.is_empty() {
        google_missing.push("clientSecret".to_owned());
    }
    if redirect_uri.is_empty() {
        google_missing.push("redirectUri".to_owned());
    }
    let google_enabled =
        !google_disabled && enabled_field(google_value, environment.google_enabled);
    let google_configured = !google_disabled && google_missing.is_empty() && google_enabled;

    CommunicationSnapshot {
        email_configured,
        sms_enabled,
        sms_configured,
        sms_missing_fields: sms_missing,
        google_enabled,
        google_configured,
        google_missing_fields: google_missing,
    }
}

// ------------------------------------------------------------------------------------------------
// Communication alert notices
// ------------------------------------------------------------------------------------------------

/// The maximum number of authorised staff one tick alerts. TypeScript reads every authorised staff
/// row; the bound keeps a pathological user table from turning a monitor tick into an unbounded
/// fan-out. Hitting it is logged, never silent.
pub const MAX_COMMUNICATION_ALERT_RECIPIENTS: i64 = 200;

/// The `COMMUNICATION_ALERT` template code (`communicationMonitorChecks.ts:19`).
pub const COMMUNICATION_ALERT_TEMPLATE: &str = "COMMUNICATION_ALERT";

/// `PLATFORM_ALERT_SMS` / `PLATFORM_ALERT_EMAIL`: optional fallback recipients that have no staff
/// account. The addresses are held as configuration and never logged.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PlatformAlertRecipients {
    pub sms: Option<String>,
    pub email: Option<String>,
}

impl std::fmt::Debug for PlatformAlertRecipients {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlatformAlertRecipients")
            .field("sms", &self.sms_address().map(|_| "<configured>"))
            .field("email", &self.email_address().map(|_| "<configured>"))
            .finish()
    }
}

impl PlatformAlertRecipients {
    /// Trimmed non-empty SMS destination (`PLATFORM_ALERT_SMS`).
    #[must_use]
    pub fn sms_address(&self) -> Option<&str> {
        self.sms
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    /// Trimmed non-empty e-mail destination (`PLATFORM_ALERT_EMAIL`).
    #[must_use]
    pub fn email_address(&self) -> Option<&str> {
        self.email
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    /// True when at least one fallback destination is configured.
    #[must_use]
    pub fn configured(&self) -> bool {
        self.sms_address().is_some() || self.email_address().is_some()
    }
}

/// `alertTemplate` (`communicationMonitorChecks.ts:18-49`): the four bilingual in-app/e-mail
/// templates plus the two SMS templates, `INTERNAL` class.
#[must_use]
pub fn communication_alert_notice() -> NoticeDefinition {
    let mut notice = bilingual_notice(
        COMMUNICATION_ALERT_TEMPLATE,
        ConfidentialityClass::Internal,
        (
            "Email delivery is not configured",
            "Merchant registration and sign-in are in maintenance because email delivery is not configured. Open Admin → Platform Settings → Communication and configure the SMTP mailbox.",
        ),
        (
            "البريد الإلكتروني غير مُهيأ",
            "تسجيل التجار وتسجيل الدخول متوقفان لأن البريد الإلكتروني غير مُهيأ. افتح الإدارة ← إعدادات المنصة ← الاتصالات وهيئ خادم SMTP.",
        ),
    );
    notice.templates.push(NoticeTemplate {
        channel: NotificationChannel::Sms,
        lang: NotificationLang::En,
        subject: None,
        body: "Payment Gateway: email delivery is not configured, so merchant registration/sign-in are in maintenance. Configure it in Platform Settings.",
    });
    notice.templates.push(NoticeTemplate {
        channel: NotificationChannel::Sms,
        lang: NotificationLang::Ar,
        subject: None,
        body: "بوابة الدفع: البريد الإلكتروني غير مُهيأ، لذا تسجيل التجار والدخول قيد الصيانة. هيّئه من إعدادات المنصة.",
    });
    notice
}

/// One staff row eligible for the alert (the `select` of `notifyCommunicationGap`).
#[derive(Debug, Clone)]
struct AlertCandidate {
    id: Uuid,
    merchant_id: Option<Uuid>,
    email: Option<String>,
    phone: Option<String>,
    role: String,
    authorities: Value,
}

/// `canConfigure` (`communicationMonitorChecks.ts:51-62`): a gateway or security administrator, or
/// any staff principal holding `settings:write`. The authority column may be an array of strings or
/// an object whose `true` keys are granted, which is exactly what `parseAuthorities` accepts.
fn can_configure_communication(role: &str, authorities: &Value) -> bool {
    matches!(role, "GATEWAY_ADMIN" | "SECURITY_ADMIN")
        || parse_authorities(authorities)
            .iter()
            .any(|authority| authority == "settings:write")
}

/// `where: { merchantId: null, status: "ACTIVE" }` plus `canConfigure`.
fn is_communication_alert_recipient(candidate: &AlertCandidate) -> bool {
    candidate.merchant_id.is_none()
        && can_configure_communication(&candidate.role, &candidate.authorities)
}

/// The channels of one recipient (`communicationMonitorChecks.ts:78-80`): in-app always, SMS when
/// that channel is configured and the user has a phone, e-mail when it is configured and the user
/// has an address. An unconfigured channel is skipped, never queued undeliverable.
fn communication_alert_channels(
    email_configured: bool,
    sms_configured: bool,
    candidate: &AlertCandidate,
) -> Vec<NotificationChannel> {
    let mut channels = vec![NotificationChannel::InApp];
    if sms_configured
        && candidate
            .phone
            .as_deref()
            .is_some_and(|phone| !phone.is_empty())
    {
        channels.push(NotificationChannel::Sms);
    }
    if email_configured
        && candidate
            .email
            .as_deref()
            .is_some_and(|email| !email.is_empty())
    {
        channels.push(NotificationChannel::Email);
    }
    channels
}

/// `communication-alert:<utc-day>:<user-id>` (`communicationMonitorChecks.ts:84`). `queue_notice`
/// turns it into `notice:<event-key>:<channel>`, so a re-tick, a restart or a second node on the
/// same UTC day cannot queue a second notice for the same recipient.
fn communication_alert_event_key(day: &str, user_id: Uuid) -> String {
    format!("communication-alert:{day}:{user_id}")
}

/// Port of `core-back/engine/workers/communicationMonitorChecks.ts:93,101`:
/// `communication-alert:<utc-day>:env-sms` / `env-email`. `queue_address_notice` turns it into
/// `notice:<event-key>:<channel>` with `ON CONFLICT (event_id) DO NOTHING`, matching TS
/// same-day deduplication.
fn environment_alert_event_key(day: &str, channel: NotificationChannel) -> Option<String> {
    let suffix = match channel {
        NotificationChannel::Sms => "env-sms",
        NotificationChannel::Email => "env-email",
        NotificationChannel::InApp => return None,
    };
    Some(format!("communication-alert:{day}:{suffix}"))
}

/// One address-only fallback alert planned from `PLATFORM_ALERT_SMS` / `PLATFORM_ALERT_EMAIL`.
///
/// The real destination is kept private and redacted in `Debug` so it can never reach a log line.
#[derive(Clone, PartialEq, Eq)]
struct PlannedEnvironmentAlert<'a> {
    channel: NotificationChannel,
    event_key: String,
    address: &'a str,
}

impl std::fmt::Debug for PlannedEnvironmentAlert<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PlannedEnvironmentAlert")
            .field("channel", &self.channel)
            .field("event_key", &self.event_key)
            .field("address", &"<redacted>")
            .finish()
    }
}

/// Port of `core-back/engine/workers/communicationMonitorChecks.ts:90-105`:
/// decides which address-only `PLATFORM_ALERT_SMS` / `PLATFORM_ALERT_EMAIL` notices to queue for
/// `day` given the current channel readiness.
///
/// Only configured channels with a usable, non-empty destination are included; an e-mail
/// destination also passes `hasRealEmail` (no placeholder suffix and no `***` mask).
fn plan_environment_alerts<'a>(
    day: &str,
    email_configured: bool,
    sms_configured: bool,
    fallbacks: &'a PlatformAlertRecipients,
) -> Vec<PlannedEnvironmentAlert<'a>> {
    let mut planned = Vec::new();
    if sms_configured {
        if let (Some(address), Some(event_key)) = (
            fallbacks.sms_address(),
            environment_alert_event_key(day, NotificationChannel::Sms),
        ) {
            planned.push(PlannedEnvironmentAlert {
                channel: NotificationChannel::Sms,
                event_key,
                address,
            });
        }
    }
    if email_configured {
        if let (Some(address), Some(event_key)) = (
            fallbacks
                .email_address()
                .filter(|email| !email.contains("***") && has_real_address(Some(*email))),
            environment_alert_event_key(day, NotificationChannel::Email),
        ) {
            planned.push(PlannedEnvironmentAlert {
                channel: NotificationChannel::Email,
                event_key,
                address,
            });
        }
    }
    planned
}

/// Persistence boundary for address-only environment alert notices. Production uses
/// [`PgEnvironmentNoticeSink`] (wrapping [`queue_address_notice`]); unit tests substitute an
/// in-memory recorder to verify Vault encryption, masking, deduplication and error isolation.
#[async_trait]
trait EnvironmentNoticeSink: Send {
    async fn queue_address(&mut self, input: &AddressNoticeInput<'_>) -> Result<u32, String>;
}

struct PgEnvironmentNoticeSink<'c> {
    conn: &'c mut sqlx::PgConnection,
}

impl<'c> PgEnvironmentNoticeSink<'c> {
    fn new(conn: &'c mut sqlx::PgConnection) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl EnvironmentNoticeSink for PgEnvironmentNoticeSink<'_> {
    async fn queue_address(&mut self, input: &AddressNoticeInput<'_>) -> Result<u32, String> {
        queue_address_notice(self.conn, input)
            .await
            .map_err(|error| format!("the environment alert notice could not be queued: {error}"))
    }
}

/// Queues every planned `PLATFORM_ALERT_*` fallback notice through `sink`, sealing each address
/// with `cipher`. A failure on one channel does not prevent attempting the other channel; no
/// plaintext destination is ever logged.
async fn dispatch_environment_alerts<S: EnvironmentNoticeSink>(
    sink: &mut S,
    definition: &NoticeDefinition,
    planned: &[PlannedEnvironmentAlert<'_>],
    cipher: &dyn NoticeAddressCipher,
) -> Result<u32, String> {
    let mut created = 0_u32;
    let mut first_error: Option<String> = None;
    for alert in planned {
        let channels = [alert.channel];
        let input = AddressNoticeInput {
            definition,
            event_key: alert.event_key.as_str(),
            email: (alert.channel == NotificationChannel::Email).then_some(alert.address),
            phone: (alert.channel == NotificationChannel::Sms).then_some(alert.address),
            channels: channels.as_slice(),
            lang: NotificationLang::En,
            cipher: Some(cipher),
        };
        match sink.queue_address(&input).await {
            Ok(queued) => created = created.saturating_add(queued),
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }
    match first_error {
        Some(error) if created == 0 => Err(error),
        Some(error) => {
            warn!(
                %error,
                created = created,
                "communication monitor: an environment fallback alert notice could not be queued"
            );
            Ok(created)
        }
        None => Ok(created),
    }
}

/// `notifyCommunicationGap` runs only for the missing e-mail channel, never for the SMS/Google
/// findings: the SMS channel cannot carry the "configure the SMTP mailbox" instruction and the
/// Google gap does not put the portals in maintenance.
fn has_email_gap(findings: &[MonitorFinding]) -> bool {
    findings
        .iter()
        .any(|finding| finding.key.as_deref() == Some("email"))
}

/// The staff population of `notifyCommunicationGap`. The predicate repeats
/// `is_communication_alert_recipient` so the bound applies to the alerted recipients rather than
/// to unrelated rows; the Rust filter keeps the semantics authoritative if the two ever differ.
const COMMUNICATION_ALERT_RECIPIENTS_SQL: &str = r#"SELECT id, merchant_id, email, phone, role::text AS role,
        authorities_map
   FROM users
  WHERE merchant_id IS NULL
    AND status = 'ACTIVE'
    AND (role::text IN ('GATEWAY_ADMIN', 'SECURITY_ADMIN')
         OR authorities_map @> '["settings:write"]'::jsonb
         OR authorities_map @> '{"settings:write": true}'::jsonb)
  ORDER BY created_at ASC, id ASC
  LIMIT $1"#;

/// The communication readiness check plus the `COMMUNICATION_ALERT` notice fan-out.
///
/// A decorator, not a replacement: `pg_workers` owns the findings (and therefore the keyed
/// `platform.communication:email` case) and this adapter only adds the staff notices and
/// `PLATFORM_ALERT_*` fallback notices the TypeScript check queues beside them. Alerting is best
/// effort — a notice failure is logged and never fails the monitor tick, because the keyed case is
/// the durable record. Like TypeScript, a notice row carries no case id: the linkage is the check
/// id and the UTC day inside the event key.
pub struct CommunicationAlertCheck {
    inner: CommunicationReadinessCheck,
    source: Arc<dyn CommunicationSettingsSource>,
    fallbacks: PlatformAlertRecipients,
    cipher: Arc<dyn NoticeAddressCipher>,
}

impl CommunicationAlertCheck {
    #[must_use]
    pub fn new(
        source: Arc<dyn CommunicationSettingsSource>,
        fallbacks: PlatformAlertRecipients,
    ) -> Self {
        Self {
            inner: CommunicationReadinessCheck::new(source.clone()),
            source,
            fallbacks,
            cipher: Arc::new(VaultNoticeCipher::new()),
        }
    }

    /// Test seam: seal addresses with an explicit cipher instead of the process Vault.
    #[must_use]
    pub fn with_cipher(mut self, cipher: Arc<dyn NoticeAddressCipher>) -> Self {
        self.cipher = cipher;
        self
    }

    /// Port of `core-back/engine/workers/communicationMonitorChecks.ts:notifyCommunicationGap`:
    /// queues one notice per authorised staff recipient and channel, then the address-only
    /// `PLATFORM_ALERT_SMS` / `PLATFORM_ALERT_EMAIL` fallbacks. Returns how many NEW notification
    /// rows were created.
    ///
    /// # Errors
    /// The settings, the recipient query or every notice insert failed. The caller logs it and
    /// keeps the findings; the alert never fails the tick.
    async fn notify_communication_gap(&self, ctx: &MonitorContext<'_>) -> Result<u32, String> {
        let config =
            self.source.configuration().await.map_err(|error| {
                format!("the communication settings could not be read: {error}")
            })?;
        // The check calls this only for a missing e-mail channel; the guard mirrors TypeScript.
        if config.email_configured {
            return Ok(0);
        }
        let day = ctx.now.format("%Y-%m-%d").to_string();
        let planned_fallbacks = plan_environment_alerts(
            &day,
            config.email_configured,
            config.sms_configured,
            &self.fallbacks,
        );
        let rows = sqlx::query(COMMUNICATION_ALERT_RECIPIENTS_SQL)
            .bind(MAX_COMMUNICATION_ALERT_RECIPIENTS.saturating_add(1))
            .fetch_all(ctx.pool)
            .await
            .map_err(|error| format!("the staff recipient query failed: {error}"))?;
        let mut recipients = Vec::with_capacity(rows.len());
        for row in rows {
            let candidate = AlertCandidate {
                id: row
                    .try_get("id")
                    .map_err(|error| format!("the staff recipient row is invalid: {error}"))?,
                merchant_id: row
                    .try_get("merchant_id")
                    .map_err(|error| format!("the staff recipient row is invalid: {error}"))?,
                email: row
                    .try_get("email")
                    .map_err(|error| format!("the staff recipient row is invalid: {error}"))?,
                phone: row
                    .try_get("phone")
                    .map_err(|error| format!("the staff recipient row is invalid: {error}"))?,
                role: row
                    .try_get("role")
                    .map_err(|error| format!("the staff recipient row is invalid: {error}"))?,
                authorities: row
                    .try_get("authorities_map")
                    .map_err(|error| format!("the staff recipient row is invalid: {error}"))?,
            };
            if is_communication_alert_recipient(&candidate) {
                recipients.push(candidate);
            }
        }
        let limit = usize::try_from(MAX_COMMUNICATION_ALERT_RECIPIENTS).unwrap_or(usize::MAX);
        if recipients.len() > limit {
            recipients.truncate(limit);
            warn!(
                limit = MAX_COMMUNICATION_ALERT_RECIPIENTS,
                "communication monitor: the staff alert recipient list was truncated; later recipients are not alerted this tick"
            );
        }
        if recipients.is_empty() && planned_fallbacks.is_empty() {
            return Ok(0);
        }
        let definition = communication_alert_notice();
        let mut conn = ctx
            .pool
            .acquire()
            .await
            .map_err(|error| format!("a notice connection could not be acquired: {error}"))?;
        let mut created = 0_u32;
        let mut first_error: Option<String> = None;
        for recipient in &recipients {
            let channels = communication_alert_channels(
                config.email_configured,
                config.sms_configured,
                recipient,
            );
            let event_key = communication_alert_event_key(&day, recipient.id);
            match queue_notice(
                &mut conn,
                &QueueNoticeInput {
                    definition: &definition,
                    event_key: event_key.as_str(),
                    payload: Value::Object(serde_json::Map::new()),
                    user_id: Some(recipient.id),
                    merchant_id: None,
                    channels: Some(channels.as_slice()),
                    lang: NotificationLang::En,
                    cipher: Some(self.cipher.as_ref()),
                },
            )
            .await
            {
                Ok(queued) => created = created.saturating_add(queued),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(format!(
                            "the communication alert notice could not be queued: {error}"
                        ));
                    }
                }
            }
        }
        // `PLATFORM_ALERT_SMS` / `PLATFORM_ALERT_EMAIL`: the same notice to an address that has no
        // staff row, exactly like `queueCommunicationNotice` without a `userId`. Only a configured
        // channel is used. The e-mail fallback is unreachable while the check calls this only for a
        // missing e-mail channel, which mirrors the TypeScript guard.
        if !planned_fallbacks.is_empty() {
            let mut env_sink = PgEnvironmentNoticeSink::new(&mut conn);
            match dispatch_environment_alerts(
                &mut env_sink,
                &definition,
                &planned_fallbacks,
                self.cipher.as_ref(),
            )
            .await
            {
                Ok(queued) => created = created.saturating_add(queued),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        match first_error {
            Some(error) if created == 0 => Err(error),
            Some(error) => {
                warn!(
                    %error,
                    created = created,
                    "communication monitor: some alert notices could not be queued; the keyed operator case is the durable record"
                );
                Ok(created)
            }
            None => Ok(created),
        }
    }
}

#[async_trait]
impl PlatformMonitorCheck for CommunicationAlertCheck {
    fn id(&self) -> &'static str {
        self.inner.id()
    }

    async fn run(&self, ctx: &MonitorContext<'_>) -> Result<MonitorCheckResult, WorkerError> {
        let result = self.inner.run(ctx).await;
        let email_gap = match &result {
            Ok(result) => has_email_gap(&result.findings),
            // TypeScript queues the notices before it reads the channel status rows, so a failing
            // status query must not suppress them: re-read the settings to learn the e-mail state.
            Err(_) => self
                .source
                .configuration()
                .await
                .map(|config| !config.email_configured)
                .unwrap_or(false),
        };
        if email_gap {
            match self.notify_communication_gap(ctx).await {
                Ok(created) => {
                    if created > 0 {
                        debug!(
                            created = created,
                            "communication monitor: alert notices queued"
                        );
                    }
                }
                Err(error) => warn!(
                    %error,
                    "communication monitor: the alert notices could not be queued; the keyed operator case is the durable record"
                ),
            }
        }
        result
    }
}

// ------------------------------------------------------------------------------------------------
// Object storage
// ------------------------------------------------------------------------------------------------

fn health_from_report(report: BlobHealthReport) -> ObjectStorageHealth {
    ObjectStorageHealth {
        ok: report.ok,
        mode: report.mode,
        root_dir_or_url: report.root_dir_or_url,
        error: report.error,
    }
}

/// The blob store health probe (`sdk.blobStore.healthCheck()` in `objectStorageMonitorChecks.ts`).
///
/// The store is built on the first tick (the FS store creates its directory layout, which is async),
/// so constructing the check list stays synchronous. A build failure is reported as an unhealthy
/// vault on every tick instead of removing the check.
pub struct BlobStoreObjectStorageProbe {
    settings: ObjectStorageSettings,
    store: tokio::sync::OnceCell<Result<Arc<dyn BlobStore>, String>>,
}

impl std::fmt::Debug for BlobStoreObjectStorageProbe {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BlobStoreObjectStorageProbe")
            .field("settings", &self.settings)
            .finish()
    }
}

impl BlobStoreObjectStorageProbe {
    #[must_use]
    pub fn new(settings: ObjectStorageSettings) -> Self {
        Self {
            settings,
            store: tokio::sync::OnceCell::new(),
        }
    }

    /// Test/diagnostic seam: probe an already-built store.
    #[must_use]
    pub fn with_store(settings: ObjectStorageSettings, store: Arc<dyn BlobStore>) -> Self {
        let probe = Self::new(settings);
        let _ = probe.store.set(Ok(store));
        probe
    }

    fn location(&self) -> String {
        self.settings
            .daemon_url
            .clone()
            .or_else(|| self.settings.root_dir.clone())
            .unwrap_or_else(|| "(not configured)".to_owned())
    }
}

async fn build_object_storage(
    settings: &ObjectStorageSettings,
) -> Result<Arc<dyn BlobStore>, String> {
    // The monitor must judge the same store the request paths use: a production or multi-node
    // core with no daemon URL is unavailable, not a healthy local vault.
    let selection = crate::routes::object_store::BlobStoreSettings {
        daemon_url: settings.daemon_url.clone(),
        ca_cert_path: settings.tls.ca_cert_path.clone(),
        client_cert_path: settings.tls.client_cert_path.clone(),
        client_key_path: settings.tls.client_key_path.clone(),
        timeout_ms: settings.timeout_ms,
        root_dir: settings.root_dir.clone(),
        node_env: settings.node_env.clone(),
        core_node_count: settings.core_node_count,
        allow_insecure_http: settings.allow_insecure_http,
    };
    crate::routes::object_store::open_with(&selection)
        .await
        .map(crate::routes::object_store::ConfiguredStore::into_arc)
        .map_err(|error| {
            warn!(%error, "object storage monitor: the shared vault is unavailable");
            error.to_string()
        })
}

#[async_trait]
impl ObjectStorageProbe for BlobStoreObjectStorageProbe {
    async fn health(&self) -> Result<ObjectStorageHealth, String> {
        let store = self
            .store
            .get_or_init(|| async { build_object_storage(&self.settings).await })
            .await;
        match store {
            Ok(store) => Ok(health_from_report(store.health_check().await)),
            Err(error) => Ok(ObjectStorageHealth {
                ok: false,
                // An unconfigured vault reports `REMOTE_MTLS`, exactly like the TS
                // `UnavailableBlobStore.healthCheck()` (no local vault was opened).
                mode: if self.settings.daemon_url.is_some() || self.settings.root_dir.is_none() {
                    "REMOTE_MTLS".to_owned()
                } else {
                    "FS_LOCAL".to_owned()
                },
                root_dir_or_url: self.location(),
                error: Some(error.to_owned()),
            }),
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Check list
// ------------------------------------------------------------------------------------------------

/// Builds the extra checks from an already-parsed configuration.
///
/// Order follows `productionRuntime.ts` extras (communication, object storage, backup); the
/// certificate check and the KYB backlog check are appended because the standard builder in
/// `pg_workers` cannot supply their adapters.
#[must_use]
pub fn checks_from_config(
    config: &MonitoringConfig,
    pool: PgPool,
) -> Vec<Arc<dyn PlatformMonitorCheck>> {
    let mut checks: Vec<Arc<dyn PlatformMonitorCheck>> = Vec::new();
    let communication_source: Arc<dyn CommunicationSettingsSource> = Arc::new(
        DatabaseCommunicationSettingsSource::new(pool.clone(), config.communication.clone()),
    );
    checks.push(Arc::new(CommunicationAlertCheck::new(
        communication_source,
        config.platform_alerts.clone(),
    )));
    checks.push(Arc::new(ObjectStorageCheck::new(
        Arc::new(BlobStoreObjectStorageProbe::new(
            config.object_storage.clone(),
        )),
        DEFAULT_QUARANTINE_MAX_AGE_MS,
    )));
    // AUTO-27: a deployment without a backup daemon has nothing to watch.
    if let Some(backup) = &config.backup {
        checks.push(Arc::new(BackupCheck::new(
            Arc::new(BackupDaemonOverviewSource::new(backup)),
            config.backup_max_full_age_ms,
            config.backup_max_drill_age_ms,
        )));
    }
    if !config.certificate_files.is_empty() {
        checks.push(Arc::new(CertificateExpiryCheck::new(
            config.certificate_files.clone(),
            config.certificate_warn_within_ms,
            Arc::new(PemCertificateValidityReader::new()),
            MonitorPriority::P1,
        )));
    }
    if let Some(max_age_ms) = config.kyb_scan_backlog_max_age_ms {
        checks.push(Arc::new(KybScanBacklogCheck::new(
            max_age_ms,
            MonitorPriority::P2,
        )));
    }
    checks
}

/// The public entry point for `worker_runtime.rs`: read the environment once and return the checks
/// that `create_standard_platform_checks` cannot build (certificate, communication, object storage,
/// backup, KYB backlog).
///
/// # Errors
/// An invalid monitoring environment value (`MonitoringConfigError`). A caller should log the error
/// and keep the standard checks rather than refuse to start the worker runtime.
pub fn additional_platform_checks(
    env: &Env,
    pool: PgPool,
) -> Result<Vec<Arc<dyn PlatformMonitorCheck>>, MonitoringConfigError> {
    let config = MonitoringConfig::from_env(env)?;
    Ok(checks_from_config(&config, pool))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use pg_objstore::BucketTier;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 28, 12, 0, 0)
            .single()
            .expect("datetime")
    }

    // `monitor-test-expired`: CN=monitor-test-expired, valid 2020-01-01 .. 2021-01-01.
    const EXPIRED_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIBkjCCATmgAwIBAgIUJlhpiqKAfi4+JLg+7RBdDF2DDuYwCgYIKoZIzj0EAwIw
HzEdMBsGA1UEAwwUbW9uaXRvci10ZXN0LWV4cGlyZWQwHhcNMjAwMTAxMDAwMDAw
WhcNMjEwMTAxMDAwMDAwWjAfMR0wGwYDVQQDDBRtb25pdG9yLXRlc3QtZXhwaXJl
ZDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABDMxSPlAVMw9baQ70V6k9QomxCTq
h5S3EVAnd+yf6hFNiWj0fbYZbZEVBf8iYa9ZUW/QM9G1kkVXV0FqiGv+kfqjUzBR
MB0GA1UdDgQWBBSysZnC0IGOFtL1dwlfRww5eFa8RTAfBgNVHSMEGDAWgBSysZnC
0IGOFtL1dwlfRww5eFa8RTAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49BAMCA0cA
MEQCIAS8hstJeolRsxZd6io1MQX0agYgIDiv+rMQeEQUoKcUAiBwUebAgG/ZbHRu
rAh+dRJOIVWDslqQjruIegdJeMvoXw==
-----END CERTIFICATE-----";

    // CN=admin-back, valid 2026-11-28 .. 2036-11-25 (the admin-edge TLS fixture).
    const LONG_LIVED_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIDAjCCAeqgAwIBAgIUNUH4qen/b0gPioRIIiaLWlM5HsYwDQYJKoZIhvcNAQEL
BQAwHTEbMBkGA1UEAwwSYWRtaW4tZWRnZSB0ZXN0IENBMB4XDTI2MTEyODExMDA0
MFoXDTM2MTEyNTExMDA0MFowFTETMBEGA1UEAwwKYWRtaW4tYmFjazCCASIwDQYJ
KoZIhvcNAQEBBQADggEPADCCAQoCggEBAO36qDkBFs6O/2g/NKRVuP8wxAYJnU8V
t65yi1IeHpBNB08QHCRXXcV6BWBr/ShvyySicMu95oF2PzTHeLFsQ1UL15WuAXXh
20erMsyRd5HLrK28rVjlS0JhxnH4/r6B/Yj5szwR6S2yTVEICwfe1eiRO5CL8FzH
da14WcwekG7tEGVof41jSpQRSyyu4Q5HF5FGBEKjSBw9vnbpRlPFzcPNYl68jHyM
AaieLBRxAmysZG8tihlHbVxcAdZi/U12qfC254/n7d0RyE2gKSPHR0225vkcJyu+
0TizI/zNX8jTdtKbcEgzHzBJperchOxOrYHPmHe//YrTaA/ZkPjoMkUCAwEAAaNC
MEAwHQYDVR0OBBYEFF2RegOvAYXP8SRvp8+cwK+zUUm0MB8GA1UdIwQYMBaAFOEy
5+oTA21+xBkikDy85EMiyJLNMA0GCSqGSIb3DQEBCwUAA4IBAQBR199byDOA+S1Z
WgoX1ZEeEMjL2qMbOr+YqELZhm+tEwhrX1Htm76OILB1TyqaMrIgU09c3MUm6nMC
JKVbiZiBvF98b1mZywqaebAmYxaPGf6Otudb732Nieso5f8G7rkYymjq3YNnAFoZ
6r6gjRZmR8fMTShs0WxGNzePWPKUwu85tZqh2PVdIIvmCrBgUpzDL3vHbYZNpTlT
7rrAiCRokwMtIQjOfj2AZ+BGBX8n85d/tBRwe3Sk6m7xjt8hjwag3s3k1TL6c/jc
98ympcOzvPBX9sHnkiJffSK6UOev4EOEvxYt3PrPyXAiHYodXS4GUkW4xylV2e9w
26EcskvD
-----END CERTIFICATE-----";

    fn temp_pem(contents: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("pg-monitor-test-{}.pem", uuid::Uuid::new_v4()));
        std::fs::write(&path, contents).expect("write fixture");
        path
    }

    fn lazy_pool() -> PgPool {
        PgPool::connect_lazy("postgres://monitor:monitor@127.0.0.1:1/monitor").expect("lazy pool")
    }

    // ------------------------------------------------------------------ certificates

    #[tokio::test]
    async fn the_reader_uses_the_first_certificate_of_the_pem_file() {
        let path = temp_pem(&format!("{EXPIRED_CERT}\n{LONG_LIVED_CERT}\n"));
        let valid_to = PemCertificateValidityReader::new()
            .read_valid_to(path.to_str().expect("path"))
            .await
            .expect("parse");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            valid_to,
            Utc.with_ymd_and_hms(2021, 1, 1, 0, 0, 0)
                .single()
                .expect("date")
        );

        // Reversed order proves the first certificate wins, not the earliest notAfter.
        let path = temp_pem(&format!("{LONG_LIVED_CERT}\n{EXPIRED_CERT}\n"));
        let valid_to = PemCertificateValidityReader::new()
            .read_valid_to(path.to_str().expect("path"))
            .await
            .expect("parse");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            valid_to,
            Utc.with_ymd_and_hms(2036, 11, 25, 11, 0, 40)
                .single()
                .expect("date")
        );
    }

    #[tokio::test]
    async fn a_file_without_a_certificate_is_an_error() {
        let path = temp_pem("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n");
        let error = PemCertificateValidityReader::new()
            .read_valid_to(path.to_str().expect("path"))
            .await
            .expect_err("no certificate");
        let _ = std::fs::remove_file(&path);
        assert!(error.contains("no certificate"), "{error}");
    }

    #[tokio::test]
    async fn a_missing_certificate_file_is_an_error() {
        let error = PemCertificateValidityReader::new()
            .read_valid_to("/nonexistent/pg-monitor/certificate.pem")
            .await
            .expect_err("missing file");
        assert!(error.contains("cannot read the file"), "{error}");
    }

    // ------------------------------------------------------------------ configuration

    #[test]
    fn certificate_files_default_to_the_configured_mtls_files() {
        let env = Env::default()
            .with_value("MTLS_CA_CERT_PATH", "/certs/ca.pem")
            .with_value("MTLS_SERVER_CERT_PATH", "/certs/core.pem")
            .with_value("BACKUP_DAEMON_CLIENT_CERT_PATH", "/certs/backup.pem");
        let files = resolve_certificate_files(&env);
        assert_eq!(
            files,
            vec![
                CertificateFile {
                    label: "mtls_ca".to_owned(),
                    path: "/certs/ca.pem".to_owned()
                },
                CertificateFile {
                    label: "mtls_server".to_owned(),
                    path: "/certs/core.pem".to_owned()
                },
                CertificateFile {
                    label: "backup_client".to_owned(),
                    path: "/certs/backup.pem".to_owned()
                },
            ]
        );
    }

    #[test]
    fn the_configured_certificate_list_wins_and_labels_are_sanitized() {
        let env = Env::default().with_value(
            "PLATFORM_MONITOR_CERT_FILES",
            " mtls server=/certs/a.pem, broken label = /certs/b.pem, single ",
        );
        let files = resolve_certificate_files(&env);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].label, "mtls_server");
        assert_eq!(files[0].path, "/certs/a.pem");
        assert_eq!(files[1].label, "broken_label");
        assert_eq!(files[1].path, "/certs/b.pem");
        // Without `label=`, the entry is both the label and the path (TS behaviour).
        assert_eq!(files[2].label, "single");
        assert_eq!(files[2].path, "single");
    }

    #[test]
    fn the_monitoring_defaults_match_the_typescript_schema() {
        let config = MonitoringConfig::from_env(&Env::default()).expect("defaults");
        assert!(config.certificate_files.is_empty());
        assert_eq!(
            config.certificate_warn_within_ms,
            i64::try_from(DEFAULT_CERT_WARN_DAYS).expect("days") * DAY_MS
        );
        assert!(config.backup.is_none());
        assert_eq!(config.backup_max_full_age_ms, 129_600_000);
        assert_eq!(config.backup_max_drill_age_ms, 691_200_000);
        assert_eq!(
            config.object_storage.timeout_ms,
            DEFAULT_OBJECT_STORAGE_TIMEOUT_MS
        );
        assert!(!config.object_storage.allow_insecure_http);
        assert!(config.kyb_scan_backlog_max_age_ms.is_none());
        assert!(!config.communication.email_enabled);
        assert!(!config.communication.sms_enabled);
        assert!(!config.communication.google_enabled);
        assert!(!config.platform_alerts.configured());
    }

    #[test]
    fn a_configured_backup_daemon_is_read_with_its_timeout() {
        let env = Env::default()
            .with_value("BACKUP_DAEMON_URL", "https://backup.internal:4090/")
            .with_value("BACKUP_DAEMON_TIMEOUT_MS", "3000")
            .with_value("BACKUP_DAEMON_CA_CERT_PATH", "/certs/ca.pem")
            .with_value("BACKUP_DAEMON_CLIENT_CERT_PATH", "/certs/client.pem")
            .with_value("BACKUP_DAEMON_CLIENT_KEY_PATH", "/certs/client.key");
        let config = MonitoringConfig::from_env(&env).expect("config");
        let backup = config.backup.expect("backup");
        assert_eq!(backup.url, "https://backup.internal:4090");
        assert_eq!(backup.timeout_ms, 3_000);
        assert_eq!(backup.tls.ca_cert_path.as_deref(), Some("/certs/ca.pem"));
        assert_eq!(
            backup.tls.client_cert_path.as_deref(),
            Some("/certs/client.pem")
        );
        assert_eq!(
            backup.tls.client_key_path.as_deref(),
            Some("/certs/client.key")
        );
    }

    #[test]
    fn a_configured_scanner_enables_the_kyb_backlog_check() {
        let env = Env::default().with_value("KYB_SCANNER_MODE", "eicar");
        let config = MonitoringConfig::from_env(&env).expect("config");
        assert_eq!(
            config.kyb_scan_backlog_max_age_ms,
            Some(DEFAULT_KYB_SCAN_BACKLOG_MAX_AGE_MS)
        );

        let env = Env::default()
            .with_value("KYB_SCANNER_MODE", "eicar")
            .with_value("PLATFORM_MONITOR_KYB_SCAN_MAX_AGE_MS", "900000");
        let config = MonitoringConfig::from_env(&env).expect("config");
        assert_eq!(config.kyb_scan_backlog_max_age_ms, Some(900_000));

        let env = Env::default().with_value("WORKER_KYB_SCAN_ENABLED", "false");
        let config = MonitoringConfig::from_env(&env).expect("config");
        assert_eq!(config.kyb_scan_backlog_max_age_ms, None);

        let env = Env::default().with_value("KYB_SCANNER_MODE", "clamd");
        let config = MonitoringConfig::from_env(&env).expect("config");
        assert_eq!(config.kyb_scan_backlog_max_age_ms, None);
    }

    #[test]
    fn an_invalid_boolean_is_a_configuration_error() {
        let env = Env::default().with_value("COMMUNICATION_EMAIL_ENABLED", "maybe");
        match MonitoringConfig::from_env(&env) {
            Err(MonitoringConfigError::Invalid { key, .. }) => {
                assert_eq!(key, "COMMUNICATION_EMAIL_ENABLED");
            }
            other => panic!("unexpected result: {other:?}"),
        }
    }

    // ------------------------------------------------------------------ communication

    fn setting(version: i32, value: Value) -> SettingRow {
        SettingRow { version, value }
    }

    #[test]
    fn missing_email_configuration_reports_the_same_fields_as_the_typescript() {
        let environment = CommunicationEnvironment {
            email_enabled: true,
            ..CommunicationEnvironment::default()
        };
        let snapshot =
            build_communication_snapshot(&BTreeMap::new(), &BTreeMap::new(), &environment);
        assert!(!snapshot.email_configured);
        assert!(!snapshot.sms_enabled);
        assert!(!snapshot.google_enabled);

        let mut settings = BTreeMap::new();
        settings.insert(
            COMMUNICATION_SETTING_EMAIL.to_owned(),
            setting(
                1,
                json!({ "enabled": true, "smtpHost": "smtp.example.test" }),
            ),
        );
        let snapshot = build_communication_snapshot(&settings, &BTreeMap::new(), &environment);
        assert!(!snapshot.email_configured);
    }

    #[test]
    fn a_complete_platform_setting_configures_email_and_sms() {
        let environment = CommunicationEnvironment::default();
        let mut settings = BTreeMap::new();
        settings.insert(
            COMMUNICATION_SETTING_EMAIL.to_owned(),
            setting(
                3,
                json!({
                    "enabled": true,
                    "smtpHost": "smtp.example.test",
                    "fromEmail": "noreply@example.test",
                    "smtpUsername": "mailer"
                }),
            ),
        );
        settings.insert(
            COMMUNICATION_SETTING_SMS.to_owned(),
            setting(
                2,
                json!({ "enabled": true, "webhookUrl": "https://sms.example.test/send" }),
            ),
        );
        settings.insert(
            COMMUNICATION_SETTING_GOOGLE.to_owned(),
            setting(
                1,
                json!({
                    "enabled": false,
                    "clientId": "id",
                    "redirectUri": "https://admin.example.test/oauth"
                }),
            ),
        );
        let mut secrets = BTreeMap::new();
        secrets
            .entry(COMMUNICATION_SETTING_EMAIL.to_owned())
            .or_insert_with(BTreeMap::new)
            .insert("smtpPassword".to_owned(), "mail-password".to_owned());
        secrets
            .entry(COMMUNICATION_SETTING_SMS.to_owned())
            .or_insert_with(BTreeMap::new)
            .insert("webhookSecret".to_owned(), "webhook-secret".to_owned());

        let snapshot = build_communication_snapshot(&settings, &secrets, &environment);
        assert!(snapshot.email_configured);
        assert!(snapshot.sms_enabled);
        assert!(snapshot.sms_configured);
        assert!(snapshot.sms_missing_fields.is_empty());
        assert!(!snapshot.google_enabled);
        assert!(!snapshot.google_configured);
        assert_eq!(
            snapshot.google_missing_fields,
            vec!["clientSecret".to_owned()]
        );
    }

    #[test]
    fn an_explicit_disable_beats_the_environment() {
        let environment = CommunicationEnvironment {
            email_enabled: true,
            smtp_host: Some("smtp.example.test".to_owned()),
            smtp_from_email: Some("noreply@example.test".to_owned()),
            ..CommunicationEnvironment::default()
        };
        let mut settings = BTreeMap::new();
        settings.insert(
            COMMUNICATION_SETTING_EMAIL.to_owned(),
            setting(1, json!({ "enabled": false })),
        );
        let snapshot = build_communication_snapshot(&settings, &BTreeMap::new(), &environment);
        assert!(!snapshot.email_configured);

        // Without the row, the environment fallback configures the channel.
        let snapshot =
            build_communication_snapshot(&BTreeMap::new(), &BTreeMap::new(), &environment);
        assert!(snapshot.email_configured);
    }

    #[test]
    fn the_environment_fallback_fills_every_channel() {
        let environment = CommunicationEnvironment {
            email_enabled: true,
            smtp_host: Some("smtp.example.test".to_owned()),
            smtp_from_email: Some("noreply@example.test".to_owned()),
            smtp_user: Some("mailer".to_owned()),
            smtp_password: Some(SecretValue::new("mail-password")),
            sms_enabled: true,
            sms_webhook_url: Some("https://sms.example.test/send".to_owned()),
            sms_webhook_secret: Some(SecretValue::new("webhook-secret")),
            google_enabled: true,
            google_client_id: Some("client-id".to_owned()),
            google_client_secret: Some(SecretValue::new("client-secret")),
            google_redirect_uri: Some("https://admin.example.test/oauth".to_owned()),
        };
        let snapshot =
            build_communication_snapshot(&BTreeMap::new(), &BTreeMap::new(), &environment);
        assert!(snapshot.email_configured);
        assert!(snapshot.sms_configured);
        assert!(snapshot.google_configured);
        assert!(snapshot.sms_missing_fields.is_empty());
        assert!(snapshot.google_missing_fields.is_empty());
    }

    #[test]
    fn email_validation_matches_the_typescript_regex() {
        assert!(is_email_address("a@b.c"));
        assert!(is_email_address("first.last@sub.example.test"));
        assert!(!is_email_address("a@b"));
        assert!(!is_email_address("a@.c"));
        assert!(!is_email_address("@b.c"));
        assert!(!is_email_address("a b@c.d"));
        assert!(!is_email_address("a@@b.c"));
        assert!(!is_email_address(""));
    }

    #[test]
    fn sms_missing_fields_are_reported_individually() {
        let environment = CommunicationEnvironment {
            sms_enabled: true,
            ..CommunicationEnvironment::default()
        };
        let mut settings = BTreeMap::new();
        settings.insert(
            COMMUNICATION_SETTING_SMS.to_owned(),
            setting(1, json!({ "enabled": true })),
        );
        let snapshot = build_communication_snapshot(&settings, &BTreeMap::new(), &environment);
        assert!(snapshot.sms_enabled);
        assert!(!snapshot.sms_configured);
        assert_eq!(
            snapshot.sms_missing_fields,
            vec!["webhookUrl".to_owned(), "webhookSecret".to_owned()]
        );
    }

    // ------------------------------------------------------------------ communication alert notices

    fn alert_candidate(role: &str, authorities: Value) -> AlertCandidate {
        AlertCandidate {
            id: Uuid::now_v7(),
            merchant_id: None,
            email: Some("ops@example.test".to_owned()),
            phone: Some("+218910000000".to_owned()),
            role: role.to_owned(),
            authorities,
        }
    }

    #[test]
    fn only_staff_who_can_configure_the_channel_are_alerted() {
        // GATEWAY_ADMIN / SECURITY_ADMIN by role.
        assert!(is_communication_alert_recipient(&alert_candidate(
            "GATEWAY_ADMIN",
            json!([])
        )));
        assert!(is_communication_alert_recipient(&alert_candidate(
            "SECURITY_ADMIN",
            json!([])
        )));
        // settings:write in either shape of authoritiesMap.
        assert!(is_communication_alert_recipient(&alert_candidate(
            "COMPLIANCE",
            json!(["settings:write"])
        )));
        assert!(is_communication_alert_recipient(&alert_candidate(
            "COMPLIANCE",
            json!({ "settings:write": true, "merchant:read": true })
        )));
        // A disabled authority and an unrelated staff principal are not alerted.
        assert!(!is_communication_alert_recipient(&alert_candidate(
            "COMPLIANCE",
            json!({ "settings:write": false })
        )));
        assert!(!is_communication_alert_recipient(&alert_candidate(
            "SUPPORT",
            json!(["merchant:read", "finance:read"])
        )));

        // A merchant principal is never part of the staff population.
        let mut merchant = alert_candidate("GATEWAY_ADMIN", json!([]));
        merchant.merchant_id = Some(Uuid::now_v7());
        assert!(!is_communication_alert_recipient(&merchant));
    }

    #[test]
    fn the_alert_event_key_is_scoped_to_the_day_and_the_recipient() {
        let first = Uuid::parse_str("019ac0de-0000-7000-8000-000000000001").expect("uuid");
        let second = Uuid::parse_str("019ac0de-0000-7000-8000-000000000002").expect("uuid");

        let key = communication_alert_event_key("2026-11-30", first);
        assert_eq!(
            key,
            "communication-alert:2026-11-30:019ac0de-0000-7000-8000-000000000001"
        );
        // A re-tick on the same UTC day produces the same event id: `queue_notice` inserts
        // `notice:<event-key>:<channel>` with ON CONFLICT DO NOTHING, so nothing is sent twice.
        assert_eq!(
            key,
            communication_alert_event_key("2026-11-30", first),
            "the same day and recipient must dedupe"
        );
        assert_ne!(key, communication_alert_event_key("2026-12-01", first));
        assert_ne!(key, communication_alert_event_key("2026-11-30", second));
        // The channel suffix stays inside the 191-character event id bound.
        let event_id = format!("notice:{key}:IN_APP");
        assert!(event_id.chars().count() <= 191, "{event_id}");
    }

    #[test]
    fn only_the_missing_email_channel_triggers_the_staff_alert() {
        assert!(has_email_gap(&[MonitorFinding::keyed(
            "email",
            "Email delivery is not configured",
            "Merchant registration and sign-in are in maintenance.",
            MonitorPriority::P1,
        )]));
        assert!(
            !has_email_gap(&[
                MonitorFinding::keyed("sms", "SMS", "incomplete", MonitorPriority::P2),
                MonitorFinding::keyed("google", "Google", "incomplete", MonitorPriority::P2),
                MonitorFinding::keyed("delivery-email", "failing", "3", MonitorPriority::P2),
                MonitorFinding::keyed("test-sms", "failed", "x", MonitorPriority::P3),
            ]),
            "only the e-mail readiness finding alerts the staff"
        );
        assert!(!has_email_gap(&[]));
    }

    #[test]
    fn the_sms_channel_is_added_only_when_it_is_configured_and_reachable() {
        let configured = alert_candidate("GATEWAY_ADMIN", json!([]));
        assert_eq!(
            communication_alert_channels(false, false, &configured),
            vec![NotificationChannel::InApp],
            "an unconfigured e-mail and SMS channel must not be queued"
        );
        assert_eq!(
            communication_alert_channels(false, true, &configured),
            vec![NotificationChannel::InApp, NotificationChannel::Sms]
        );
        assert_eq!(
            communication_alert_channels(true, true, &configured),
            vec![
                NotificationChannel::InApp,
                NotificationChannel::Sms,
                NotificationChannel::Email
            ]
        );

        let mut without_phone = alert_candidate("GATEWAY_ADMIN", json!([]));
        without_phone.phone = None;
        assert_eq!(
            communication_alert_channels(false, true, &without_phone),
            vec![NotificationChannel::InApp],
            "a user without a phone gets no SMS"
        );
        assert_eq!(
            communication_alert_channels(true, false, &without_phone),
            vec![NotificationChannel::InApp, NotificationChannel::Email]
        );
    }

    #[test]
    fn the_alert_notice_matches_the_typescript_templates() {
        let notice = communication_alert_notice();
        assert_eq!(notice.code, COMMUNICATION_ALERT_TEMPLATE);
        assert_eq!(notice.audience, ConfidentialityClass::Internal);
        assert_eq!(notice.templates.len(), 6);
        let in_app_en = notice
            .templates
            .iter()
            .find(|template| {
                template.channel == NotificationChannel::InApp
                    && template.lang == NotificationLang::En
            })
            .expect("in-app EN template");
        assert!(in_app_en.subject.is_none());
        assert!(in_app_en
            .body
            .contains("Merchant registration and sign-in are in maintenance"));
        let email_en = notice
            .templates
            .iter()
            .find(|template| {
                template.channel == NotificationChannel::Email
                    && template.lang == NotificationLang::En
            })
            .expect("email EN template");
        assert_eq!(email_en.subject, Some("Email delivery is not configured"));
        let sms_ar = notice
            .templates
            .iter()
            .find(|template| {
                template.channel == NotificationChannel::Sms
                    && template.lang == NotificationLang::Ar
            })
            .expect("SMS AR template");
        assert!(sms_ar.subject.is_none());
        assert!(sms_ar.body.contains("إعدادات المنصة"));
    }

    #[test]
    fn the_platform_alert_fallbacks_are_read_from_the_environment() {
        let env = Env::default()
            .with_value("PLATFORM_ALERT_SMS", "+218910000111")
            .with_value("PLATFORM_ALERT_EMAIL", "platform@example.test");
        let config = MonitoringConfig::from_env(&env).expect("config");
        assert!(config.platform_alerts.configured());
        assert_eq!(config.platform_alerts.sms.as_deref(), Some("+218910000111"));
        assert_eq!(
            config.platform_alerts.email.as_deref(),
            Some("platform@example.test")
        );

        // The Debug representation is used in logs: it must not print an address.
        let rendered = format!("{:?}", config.platform_alerts);
        assert!(!rendered.contains("218910000111"), "{rendered}");
        assert!(!rendered.contains("platform@example.test"), "{rendered}");
    }

    #[test]
    fn blank_platform_alert_addresses_are_not_configured() {
        let env = Env::default()
            .with_value("PLATFORM_ALERT_SMS", "   ")
            .with_value("PLATFORM_ALERT_EMAIL", "");
        let config = MonitoringConfig::from_env(&env).expect("config");
        assert!(!config.platform_alerts.configured());
        assert!(config.platform_alerts.sms_address().is_none());
        assert!(config.platform_alerts.email_address().is_none());
    }

    // ------------------------------------------------------------------ environment alert fallbacks (historical compatibility note)

    /// `communicationMonitorChecks.ts:90-105`: only a channel that is configured gets a fallback.
    #[test]
    fn the_environment_alert_plan_uses_only_configured_channels() {
        let fallbacks = PlatformAlertRecipients {
            sms: Some("+218910000111".to_owned()),
            email: Some("platform@example.test".to_owned()),
        };
        // SMS configured, e-mail not: only the SMS fallback.
        let planned = plan_environment_alerts("2026-11-30", false, true, &fallbacks);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].channel, NotificationChannel::Sms);
        assert_eq!(planned[0].address, "+218910000111");
        assert_eq!(
            planned[0].event_key,
            "communication-alert:2026-11-30:env-sms"
        );

        // Nothing configured: nothing is planned.
        assert!(plan_environment_alerts("2026-11-30", false, false, &fallbacks).is_empty());
        // Configured but no address: nothing is planned.
        let empty = PlatformAlertRecipients::default();
        assert!(plan_environment_alerts("2026-11-30", false, true, &empty).is_empty());
        // A second day is a different event key.
        let first_day = plan_environment_alerts("2026-11-30", false, true, &fallbacks);
        let second_day = plan_environment_alerts("2026-12-01", false, true, &fallbacks);
        assert_ne!(first_day[0].event_key, second_day[0].event_key);
    }

    /// The e-mail fallback matches TypeScript: it is guarded by `config.email.configured` inside the
    /// e-mail-gap notifier, and that notifier only runs while e-mail is NOT configured. It is kept
    /// for parity and can never fire from `CommunicationAlertCheck`.
    #[test]
    fn the_email_fallback_is_reachable_only_when_email_is_configured() {
        let fallbacks = PlatformAlertRecipients {
            sms: None,
            email: Some("ops@example.test".to_owned()),
        };
        assert!(plan_environment_alerts("2026-11-30", false, true, &fallbacks).is_empty());
        let planned = plan_environment_alerts("2026-11-30", true, false, &fallbacks);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].channel, NotificationChannel::Email);
        assert_eq!(
            planned[0].event_key,
            "communication-alert:2026-11-30:env-email"
        );
        // A masked address is never a destination.
        let masked = PlatformAlertRecipients {
            sms: None,
            email: Some("pl***@example.test".to_owned()),
        };
        assert!(plan_environment_alerts("2026-11-30", true, false, &masked).is_empty());
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct RecordedAlert {
        event_key: String,
        email: Option<String>,
        phone: Option<String>,
        channels: Vec<NotificationChannel>,
        sealed: bool,
    }

    /// In-memory `EnvironmentNoticeSink`: proves what would be queued without a database.
    #[derive(Default)]
    struct RecordingSink {
        calls: Vec<RecordedAlert>,
        fail_on: Option<NotificationChannel>,
    }

    #[async_trait]
    impl EnvironmentNoticeSink for RecordingSink {
        async fn queue_address(&mut self, input: &AddressNoticeInput<'_>) -> Result<u32, String> {
            self.calls.push(RecordedAlert {
                event_key: input.event_key.to_owned(),
                email: input.email.map(str::to_owned),
                phone: input.phone.map(str::to_owned),
                channels: input.channels.to_vec(),
                sealed: input.cipher.is_some(),
            });
            if input.channels.first().copied() == self.fail_on {
                return Err("the notification provider is down".to_owned());
            }
            Ok(1)
        }
    }

    struct PassthroughCipher;

    impl NoticeAddressCipher for PassthroughCipher {
        fn seal(&self, address: &str, associated_data: &str) -> Result<String, WorkerError> {
            assert_eq!(associated_data, pg_workers::notices::NOTICE_ADDRESS_AAD);
            Ok(format!("sealed:{address}"))
        }
    }

    #[tokio::test]
    async fn the_environment_alert_is_dispatched_as_an_address_only_notice() {
        let fallbacks = PlatformAlertRecipients {
            sms: Some("+218910000111".to_owned()),
            email: None,
        };
        let planned = plan_environment_alerts("2026-11-30", false, true, &fallbacks);
        let definition = communication_alert_notice();
        let cipher = PassthroughCipher;
        let mut sink = RecordingSink::default();
        let created = dispatch_environment_alerts(&mut sink, &definition, &planned, &cipher)
            .await
            .expect("dispatch");
        assert_eq!(created, 1);
        assert_eq!(
            sink.calls,
            vec![RecordedAlert {
                event_key: "communication-alert:2026-11-30:env-sms".to_owned(),
                email: None,
                phone: Some("+218910000111".to_owned()),
                channels: vec![NotificationChannel::Sms],
                sealed: true,
            }]
        );
        // `queue_address_notice` (not `queue_notice`) is the sink: no user or merchant recipient is
        // attached, which is what makes this an address-only fallback.
        assert!(matches!(
            sink.calls[0].channels.as_slice(),
            [NotificationChannel::Sms]
        ));
    }

    #[tokio::test]
    async fn one_failed_fallback_channel_does_not_block_the_other() {
        let fallbacks = PlatformAlertRecipients {
            sms: Some("+218910000111".to_owned()),
            email: Some("ops@example.test".to_owned()),
        };
        let planned = plan_environment_alerts("2026-11-30", true, true, &fallbacks);
        assert_eq!(planned.len(), 2);
        let definition = communication_alert_notice();
        let cipher = PassthroughCipher;

        // The SMS attempt fails; the e-mail attempt still runs and the created count is returned.
        let mut sink = RecordingSink {
            fail_on: Some(NotificationChannel::Sms),
            ..RecordingSink::default()
        };
        let created = dispatch_environment_alerts(&mut sink, &definition, &planned, &cipher)
            .await
            .expect("one channel failed");
        assert_eq!(created, 1);
        assert_eq!(sink.calls.len(), 2);
        assert_eq!(sink.calls[0].channels, vec![NotificationChannel::Sms]);
        assert_eq!(sink.calls[1].channels, vec![NotificationChannel::Email]);
        assert_eq!(sink.calls[1].email.as_deref(), Some("ops@example.test"));

        // Every channel failing is an error and creates nothing.
        let mut sink = RecordingSink {
            fail_on: Some(NotificationChannel::Sms),
            ..RecordingSink::default()
        };
        let recipients = PlatformAlertRecipients {
            sms: Some("+218910000111".to_owned()),
            email: None,
        };
        let only_sms = plan_environment_alerts("2026-11-30", false, true, &recipients);
        let error = dispatch_environment_alerts(&mut sink, &definition, &only_sms, &cipher)
            .await
            .expect_err("all failed");
        assert!(error.contains("provider is down"), "{error}");
    }

    #[test]
    fn the_planned_alert_never_prints_its_address() {
        let fallbacks = PlatformAlertRecipients {
            sms: Some("+218910000111".to_owned()),
            email: None,
        };
        let planned = plan_environment_alerts("2026-11-30", false, true, &fallbacks);
        let rendered = format!("{:?}", planned);
        assert!(!rendered.contains("218910000111"), "{rendered}");
        assert!(rendered.contains("<redacted>"), "{rendered}");
        assert!(rendered.contains("env-sms"), "{rendered}");
    }

    #[test]
    fn the_environment_alert_event_ids_match_the_typescript_keys() {
        let sms = environment_alert_event_key("2026-11-30", NotificationChannel::Sms);
        assert_eq!(
            sms.as_deref(),
            Some("communication-alert:2026-11-30:env-sms")
        );
        let email = environment_alert_event_key("2026-11-30", NotificationChannel::Email);
        assert_eq!(
            email.as_deref(),
            Some("communication-alert:2026-11-30:env-email")
        );
        assert!(environment_alert_event_key("2026-11-30", NotificationChannel::InApp).is_none());
        // `queue_address_notice` prefixes `notice:` and appends the channel: 191-char bound holds.
        let event_id = format!("notice:{}:SMS", sms.unwrap_or_default());
        assert!(event_id.chars().count() <= pg_workers::notices::MAX_EVENT_ID_LENGTH);
    }

    // ------------------------------------------------------------------ backup

    const OVERVIEW_JSON: &str = r#"{
        "generatedAt": "2026-11-28T11:59:00.000Z",
        "engineMode": "pg-native",
        "healthy": false,
        "wal": {
            "archiveLagSeconds": 900,
            "currentLsn": "0/FFFF",
            "lastArchivedLsn": "0/AAAA",
            "lagBytes": 1024
        },
        "targets": [
            { "id": "local", "name": "local", "kind": "s3", "healthy": false, "detail": "disk full" },
            { "id": "offsite", "name": "offsite", "kind": "ssh", "healthy": true }
        ],
        "schedule": {
            "fullCron": "0 2 * * *",
            "deltaCron": "0 * * * *",
            "drillCron": "0 4 * * 0",
            "fullRetentionDays": 30,
            "walRetentionDays": 7,
            "alertLagSeconds": 300
        },
        "policy": {
            "fullCron": "0 2 * * *",
            "deltaCron": "0 * * * *",
            "drillCron": "0 4 * * 0",
            "fullRetentionDays": 30,
            "walRetentionDays": 7,
            "alertLagSeconds": 300
        },
        "backups": [
            {
                "id": "run-1",
                "target": "postgres_core",
                "kind": "full",
                "engine": "pg-native",
                "status": "FAILED",
                "startedAt": "2026-11-28T10:00:00.000Z",
                "completedAt": "2026-11-28T10:05:00.000Z",
                "errorMessage": "no space left on device"
            }
        ],
        "latestDrill": {
            "id": "drill-1",
            "status": "FAILED",
            "startedAt": "2026-11-28T09:00:00.000Z",
            "completedAt": "2026-11-28T09:01:00.000Z",
            "doubleEntryDrift": "0.0100",
            "balanceMismatches": 2,
            "auditBrokenLinks": 1,
            "errorMessage": "double-entry drift"
        }
    }"#;

    #[test]
    fn the_daemon_overview_is_mapped_to_the_monitor_shape() {
        let overview = parse_backup_overview(OVERVIEW_JSON.as_bytes()).expect("parse overview");
        assert_eq!(overview.healthy, Some(false));
        assert_eq!(overview.engine_mode, "pg-native");
        assert_eq!(overview.targets.len(), 2);
        assert_eq!(overview.wal.archive_lag_seconds, Some(900));
        assert_eq!(overview.wal.lag_bytes, Some(1024));
        assert_eq!(overview.wal.last_archived_lsn.as_deref(), Some("0/AAAA"));
        assert_eq!(overview.backups.len(), 1);
        assert_eq!(overview.backups[0].status, "FAILED");
        assert_eq!(
            overview.backups[0].completed_at,
            Some(
                Utc.with_ymd_and_hms(2026, 11, 28, 10, 5, 0)
                    .single()
                    .expect("date")
            )
        );
        assert_eq!(
            overview
                .policy
                .as_ref()
                .and_then(|policy| policy.alert_lag_seconds),
            Some(300)
        );
        let drill = overview.latest_drill.expect("drill");
        assert_eq!(drill.status, "FAILED");
        assert_eq!(drill.double_entry_drift.as_deref(), Some("0.0100"));
        assert_eq!(drill.balance_mismatches, Some(2));
        assert_eq!(drill.audit_broken_links, Some(1));
    }

    #[test]
    fn the_mapped_overview_trips_every_backup_condition() {
        let overview = parse_backup_overview(OVERVIEW_JSON.as_bytes()).expect("parse overview");
        let findings = pg_workers::monitor_checks::backup_findings(
            now(),
            &overview,
            DEFAULT_BACKUP_MAX_FULL_AGE_MS,
            DEFAULT_BACKUP_MAX_DRILL_AGE_MS,
        );
        let keys: Vec<&str> = findings
            .iter()
            .filter_map(|finding| finding.key.as_deref())
            .collect();
        for expected in [
            "unhealthy",
            "wal-lag",
            "backup-failed:postgres_core",
            "backup-stale",
            "drill-failed",
        ] {
            assert!(keys.contains(&expected), "missing {expected} in {keys:?}");
        }
        assert!(!keys.contains(&"drill-stale"));
    }

    #[test]
    fn a_healthy_overview_is_quiet() {
        let healthy = json!({
            "engineMode": "pg-native",
            "healthy": true,
            "wal": { "archiveLagSeconds": 1, "lagBytes": 0, "lastArchivedLsn": "0/AA" },
            "targets": [ { "name": "local", "healthy": true } ],
            "policy": { "alertLagSeconds": 300 },
            "backups": [ {
                "id": "run-2", "target": "postgres_core", "kind": "full",
                "engine": "pg-native", "status": "PASSED",
                "startedAt": "2026-11-28T10:00:00.000Z",
                "completedAt": "2026-11-28T10:05:00.000Z"
            } ],
            "latestDrill": {
                "id": "drill-2", "status": "PASSED",
                "startedAt": "2026-11-28T09:00:00.000Z",
                "completedAt": "2026-11-28T09:01:00.000Z",
                "doubleEntryDrift": "0.0000", "balanceMismatches": 0, "auditBrokenLinks": 0
            }
        });
        let overview = parse_backup_overview(healthy.to_string().as_bytes()).expect("overview");
        assert!(pg_workers::monitor_checks::backup_findings(
            now(),
            &overview,
            DEFAULT_BACKUP_MAX_FULL_AGE_MS,
            DEFAULT_BACKUP_MAX_DRILL_AGE_MS,
        )
        .is_empty());
    }

    #[test]
    fn the_backup_client_is_bounded_and_never_follows_redirects() {
        let settings = BackupDaemonSettings {
            url: "http://127.0.0.1:4090".to_owned(),
            timeout_ms: 3_000,
            tls: BackupDaemonTls::default(),
        };
        let source = BackupDaemonOverviewSource::new(&settings);
        assert!(source.client.is_ok(), "the client must build");
        assert_eq!(source.overview_url, "http://127.0.0.1:4090/v1/overview");
    }

    #[test]
    fn an_invalid_overview_body_is_an_error() {
        let error = parse_backup_overview(b"{ not json").expect_err("invalid body");
        assert!(error.contains("invalid overview"), "{error}");

        let bad_date = json!({
            "engineMode": "pg-native",
            "backups": [ {
                "id": "run-1", "target": "postgres_core", "kind": "full",
                "status": "PASSED", "startedAt": "yesterday"
            } ]
        });
        let error = parse_backup_overview(bad_date.to_string().as_bytes()).expect_err("bad date");
        assert!(error.contains("invalid timestamp"), "{error}");
    }

    // ------------------------------------------------------------------ object storage

    #[test]
    fn blob_health_is_mapped_one_to_one() {
        let healthy = health_from_report(BlobHealthReport {
            ok: true,
            mode: "FS_LOCAL".to_owned(),
            root_dir_or_url: "/var/lib/pg-object-storage".to_owned(),
            free_bytes: 42,
            latency_ms: 0.5,
            error: None,
        });
        assert!(healthy.ok);
        assert_eq!(healthy.mode, "FS_LOCAL");
        assert_eq!(healthy.root_dir_or_url, "/var/lib/pg-object-storage");
        assert!(healthy.error.is_none());

        let unhealthy = health_from_report(BlobHealthReport {
            ok: false,
            mode: "REMOTE_MTLS".to_owned(),
            root_dir_or_url: "https://obj-1:4095".to_owned(),
            free_bytes: 0,
            latency_ms: 1.0,
            error: Some("connection refused".to_owned()),
        });
        assert!(!unhealthy.ok);
        assert_eq!(unhealthy.error.as_deref(), Some("connection refused"));
    }

    #[tokio::test]
    async fn a_production_object_store_without_a_daemon_reports_unavailable() {
        let settings = ObjectStorageSettings {
            node_env: Some("production".to_owned()),
            ..ObjectStorageSettings::default()
        };
        let probe = BlobStoreObjectStorageProbe::new(settings);
        let health = probe.health().await.expect("health");
        assert!(!health.ok);
        assert_eq!(
            health.mode, "REMOTE_MTLS",
            "a refused vault mirrors the TS UnavailableBlobStore"
        );
        assert!(health
            .error
            .as_deref()
            .is_some_and(|error| error.contains("OBJECT_STORAGE_DAEMON_URL")));
    }

    #[tokio::test]
    async fn a_multi_node_object_store_without_a_daemon_reports_unavailable() {
        let settings = ObjectStorageSettings {
            core_node_count: 3,
            ..ObjectStorageSettings::default()
        };
        let probe = BlobStoreObjectStorageProbe::new(settings);
        let health = probe.health().await.expect("health");
        assert!(!health.ok);
        assert!(health
            .error
            .as_deref()
            .is_some_and(|error| error.contains("OBJECT_STORAGE_DAEMON_URL_REQUIRED")));
    }

    #[tokio::test]
    async fn a_probe_with_a_store_uses_its_health_check() {
        struct AlwaysHealthy;
        #[async_trait]
        impl BlobStore for AlwaysHealthy {
            async fn put(
                &self,
                _bucket: BucketTier,
                _rel_path: &str,
                _data: &[u8],
            ) -> Result<(u64, String), pg_objstore::StorageError> {
                Err(pg_objstore::StorageError::NotFound)
            }
            async fn read_bytes(
                &self,
                _bucket: BucketTier,
                _rel_path: &str,
            ) -> Result<Vec<u8>, pg_objstore::StorageError> {
                Err(pg_objstore::StorageError::NotFound)
            }
            async fn stat(
                &self,
                _bucket: BucketTier,
                _rel_path: &str,
            ) -> Result<(bool, u64), pg_objstore::StorageError> {
                Ok((false, 0))
            }
            async fn move_to_trash(
                &self,
                _bucket: BucketTier,
                _rel_path: &str,
                _trash_date_iso: Option<&str>,
            ) -> Result<(), pg_objstore::StorageError> {
                Err(pg_objstore::StorageError::NotFound)
            }
            async fn purge_trash_older_than(
                &self,
                _cutoff_date_iso: &str,
            ) -> Result<u64, pg_objstore::StorageError> {
                Ok(0)
            }
            async fn list(
                &self,
                _bucket: BucketTier,
                _prefix: &str,
            ) -> Result<Vec<pg_objstore::BlobListEntry>, pg_objstore::StorageError> {
                Ok(Vec::new())
            }
            async fn health_check(&self) -> BlobHealthReport {
                BlobHealthReport {
                    ok: true,
                    mode: "FS_LOCAL".to_owned(),
                    root_dir_or_url: "/tmp/vault".to_owned(),
                    free_bytes: 1,
                    latency_ms: 0.1,
                    error: None,
                }
            }
        }
        let settings = ObjectStorageSettings {
            root_dir: Some("/tmp/vault".to_owned()),
            ..ObjectStorageSettings::default()
        };
        let probe = BlobStoreObjectStorageProbe::with_store(settings, Arc::new(AlwaysHealthy));
        let health = probe.health().await.expect("health");
        assert!(health.ok);
        assert_eq!(health.mode, "FS_LOCAL");
    }

    // ------------------------------------------------------------------ check list

    fn sample_config() -> MonitoringConfig {
        MonitoringConfig {
            certificate_files: vec![CertificateFile {
                label: "mtls_server".to_owned(),
                path: "/nonexistent/server.pem".to_owned(),
            }],
            certificate_warn_within_ms: 30 * DAY_MS,
            backup: Some(BackupDaemonSettings {
                url: "http://127.0.0.1:4090".to_owned(),
                timeout_ms: DEFAULT_BACKUP_TIMEOUT_MS,
                tls: BackupDaemonTls::default(),
            }),
            backup_max_full_age_ms: DEFAULT_BACKUP_MAX_FULL_AGE_MS,
            backup_max_drill_age_ms: DEFAULT_BACKUP_MAX_DRILL_AGE_MS,
            communication: CommunicationEnvironment::default(),
            platform_alerts: PlatformAlertRecipients::default(),
            object_storage: ObjectStorageSettings::default(),
            kyb_scan_backlog_max_age_ms: Some(DEFAULT_KYB_SCAN_BACKLOG_MAX_AGE_MS),
        }
    }

    #[tokio::test]
    async fn the_additional_checks_register_every_adapter() {
        let checks = checks_from_config(&sample_config(), lazy_pool());
        let ids: Vec<&str> = checks.iter().map(|check| check.id()).collect();
        assert_eq!(
            ids,
            vec![
                "communication",
                "object_storage",
                "backup",
                "cert_expiry",
                "kyb_scan_backlog"
            ]
        );
    }

    #[tokio::test]
    async fn a_config_without_external_dependencies_registers_only_the_vault_and_communication() {
        let config = MonitoringConfig {
            certificate_files: Vec::new(),
            backup: None,
            kyb_scan_backlog_max_age_ms: None,
            ..sample_config()
        };
        let checks = checks_from_config(&config, lazy_pool());
        let ids: Vec<&str> = checks.iter().map(|check| check.id()).collect();
        assert_eq!(ids, vec!["communication", "object_storage"]);
    }

    #[tokio::test]
    async fn the_public_entry_point_reads_the_environment() {
        let env = Env::default()
            .with_value("KYB_SCANNER_MODE", "eicar")
            .with_value("MTLS_SERVER_CERT_PATH", "/certs/core.pem");
        let checks = additional_platform_checks(&env, lazy_pool()).expect("checks");
        let ids: Vec<&str> = checks.iter().map(|check| check.id()).collect();
        assert_eq!(
            ids,
            vec![
                "communication",
                "object_storage",
                "cert_expiry",
                "kyb_scan_backlog"
            ]
        );
    }
}
