//! `core-rs comms …` — communication bootstrap and test delivery (P8-T07).
//!
//! Ports the two operator entry points of the TypeScript communication layer:
//!
//! * `core-rs comms bootstrap` — `core-back/scripts/bootstrapCommunication.ts`. Copies the
//!   deployment environment into the Platform Settings `communication.email`, `communication.sms`
//!   and `auth.google` when no administrator configured the key, then prints a secret-free
//!   readiness summary. Idempotent (advisory lock), safe from every core node, and it never
//!   overwrites an `ADMIN` value (including `enabled: false`).
//! * `core-rs comms test-send --channel email|sms --to <address>` — the CLI form of
//!   `POST /internal/admin/settings/communication/test-email|test-sms`. It uses the same transport
//!   the workers use: `SmtpEmailSender` (lettre) for e-mail and the signed SMS webhook request for
//!   the SMS provider.
//!
//! Secrets never reach stdout: the bootstrap prints only key names and booleans, `test-send` masks
//! the recipient and reports a sanitised error.

#![forbid(unsafe_code)]

use clap::{Args, Subcommand, ValueEnum};
use pg_crypto::vault::EnvironmentKeyResolver;
use pg_crypto::Vault;
use pg_workers::lifecycle_workers::notification::format_from_address;
use pg_workers::lifecycle_workers::{
    load_communication_configuration, mask_email, mask_phone, EmailMessage, EmailSender,
    ProcessVault, SmsRequest, SmsSender, SmtpEmailSender,
};
use serde::Serialize;
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::worker_transports::HttpSmsSender;

/// The advisory lock of the bootstrap (`bootstrap.ts:23`).
pub const BOOTSTRAP_LOCK_NAME: &str = "pgw:communication-settings-bootstrap:v1";

/// Platform Setting keys (`lib/communication/settings.ts`).
pub const EMAIL_KEY: &str = "communication.email";
/// SMS key.
pub const SMS_KEY: &str = "communication.sms";
/// Google sign-in key.
pub const GOOGLE_KEY: &str = "auth.google";

/// The Vault associated data of a platform-setting secret (`settingsWrite.ts`).
const SETTING_SECRET_KEY_ID: &str = "platform-setting-secret";

/// `core-rs comms …`.
#[derive(Debug, Subcommand)]
pub enum CommsCommand {
    /// Copy the deployment environment into the communication Platform Settings.
    Bootstrap(BootstrapArgs),
    /// Send one test message through the configured transport.
    #[command(name = "test-send")]
    TestSend(TestSendArgs),
}

/// `comms bootstrap`.
#[derive(Debug, Args)]
pub struct BootstrapArgs {
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `comms test-send`.
#[derive(Debug, Args)]
pub struct TestSendArgs {
    /// Channel to test.
    #[arg(long, value_enum)]
    pub channel: TestChannel,
    /// Recipient: an e-mail address or a phone number.
    #[arg(long)]
    pub to: String,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// The channel of `test-send`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TestChannel {
    /// SMTP e-mail.
    Email,
    /// The signed SMS webhook.
    Sms,
}

impl TestChannel {
    /// Wire spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "EMAIL",
            Self::Sms => "SMS",
        }
    }
}

/// `BootstrapResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResult {
    /// Keys created with version 1.
    pub created: Vec<String>,
    /// Keys whose `ENV_BOOTSTRAP` row changed.
    pub updated: Vec<String>,
    /// Keys left alone (ADMIN value, unchanged environment or disabled bootstrap).
    pub skipped: Vec<String>,
}

/// The readiness summary printed by `bootstrap` (`communicationStatus`, secret-free).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunicationStatus {
    /// E-mail delivery is enabled and fully configured.
    pub email_configured: bool,
    /// SMS delivery is enabled and fully configured.
    pub sms_configured: bool,
    /// Google sign-in is enabled and fully configured.
    pub google_configured: bool,
    /// Maintenance code when merchant registration/sign-in is blocked.
    pub maintenance: Option<String>,
}

/// What `test-send` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestDeliveryReport {
    /// True when the provider accepted the message.
    pub ok: bool,
    /// `EMAIL` or `SMS`.
    pub channel: &'static str,
    /// Masked recipient (never the raw address).
    pub to: String,
    /// Provider message id when the transport returns one.
    pub provider_message_id: Option<String>,
    /// Sanitised failure text.
    pub error: Option<String>,
}

impl TestDeliveryReport {
    fn failed(channel: TestChannel, to: &str, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            channel: channel.as_str(),
            to: mask_recipient(channel, to),
            provider_message_id: None,
            error: Some(error.into()),
        }
    }
}

fn mask_recipient(channel: TestChannel, to: &str) -> String {
    match channel {
        TestChannel::Email => mask_email(to),
        TestChannel::Sms => mask_phone(to),
    }
}

fn print_json(value: &impl Serialize) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|error| format!("serialise JSON: {error}"))?
    );
    Ok(())
}

fn vault() -> Vault<EnvironmentKeyResolver> {
    Vault::new(EnvironmentKeyResolver::from_process_env())
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn environment_bool(name: &str, fallback: bool) -> bool {
    match std::env::var(name) {
        Ok(value) => matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => fallback,
    }
}

fn environment_number(name: &str, fallback: u64) -> u64 {
    environment(name)
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(fallback)
}

/* ----------------------------------------------------------------------------------- bootstrap */

struct Candidate {
    key: &'static str,
    value: Value,
    secrets: Vec<(&'static str, String)>,
}

fn email_candidate() -> Option<Candidate> {
    let enabled = environment_bool("COMMUNICATION_EMAIL_ENABLED", false);
    let host = environment("SMTP_HOST");
    let from = environment("SMTP_FROM_EMAIL");
    let user = environment("SMTP_USER");
    if host.is_none() && from.is_none() && user.is_none() && !enabled {
        return None;
    }
    let value = json!({
        "enabled": enabled,
        "provider": "SMTP",
        "fromEmail": from.unwrap_or_default(),
        "fromName": environment("SMTP_FROM_NAME").unwrap_or_else(|| "Payment Gateway".to_owned()),
        "replyTo": environment("SMTP_REPLY_TO").unwrap_or_default(),
        "smtpHost": host.unwrap_or_default(),
        "smtpPort": environment_number("SMTP_PORT", 587),
        "smtpSecurity": environment("SMTP_SECURITY").unwrap_or_else(|| "STARTTLS".to_owned()),
        "smtpUsername": user.unwrap_or_default(),
        "timeoutMs": environment_number("SMTP_TIMEOUT_MS", 10_000),
        "allowInsecure": environment_bool("SMTP_ALLOW_INSECURE", false),
    });
    let secrets = environment("SMTP_PASSWORD")
        .map(|password| vec![("smtpPassword", password)])
        .unwrap_or_default();
    Some(Candidate {
        key: EMAIL_KEY,
        value,
        secrets,
    })
}

fn sms_candidate() -> Option<Candidate> {
    let enabled = environment_bool("COMMUNICATION_SMS_ENABLED", false);
    let url = environment("SMS_WEBHOOK_URL");
    let secret = environment("SMS_WEBHOOK_SECRET");
    if url.is_none() && secret.is_none() && !enabled {
        return None;
    }
    let value = json!({
        "enabled": enabled,
        "provider": "WEBHOOK",
        "webhookUrl": url.unwrap_or_default(),
        "senderId": environment("SMS_SENDER_ID").unwrap_or_default(),
        "timeoutMs": environment_number("SMS_TIMEOUT_MS", 10_000),
    });
    let secrets = secret
        .map(|secret| vec![("webhookSecret", secret)])
        .unwrap_or_default();
    Some(Candidate {
        key: SMS_KEY,
        value,
        secrets,
    })
}

fn google_candidate() -> Option<Candidate> {
    let enabled = environment_bool("GOOGLE_AUTH_ENABLED", false);
    let client_id = environment("GOOGLE_CLIENT_ID");
    let client_secret = environment("GOOGLE_CLIENT_SECRET");
    let redirect = environment("GOOGLE_REDIRECT_URI");
    if client_id.is_none() && client_secret.is_none() && redirect.is_none() && !enabled {
        return None;
    }
    let value = json!({
        "enabled": enabled,
        "clientId": client_id.unwrap_or_default(),
        "redirectUri": redirect.unwrap_or_default(),
        "hostedDomain": environment("GOOGLE_HOSTED_DOMAIN").unwrap_or_default(),
    });
    let secrets = client_secret
        .map(|secret| vec![("clientSecret", secret)])
        .unwrap_or_default();
    Some(Candidate {
        key: GOOGLE_KEY,
        value,
        secrets,
    })
}

fn candidates() -> Vec<Candidate> {
    [email_candidate(), sms_candidate(), google_candidate()]
        .into_iter()
        .flatten()
        .collect()
}

/// `bootstrapCommunicationSettingsFromEnv`.
pub async fn bootstrap(pool: &PgPool) -> Result<BootstrapResult, String> {
    let mut result = BootstrapResult::default();
    if !environment_bool("COMMUNICATION_BOOTSTRAP_ENABLED", true) {
        return Ok(result);
    }
    let configured = candidates();
    if configured.is_empty() {
        return Ok(result);
    }
    let vault = vault();
    let mut tx = pool.begin().await.map_err(|error| error.to_string())?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(BOOTSTRAP_LOCK_NAME)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("bootstrap lock: {error}"))?;

    for candidate in configured {
        let latest = sqlx::query(
            "SELECT version, source, value_json
               FROM platform_settings
              WHERE key = $1 AND scope = 'PLATFORM'
              ORDER BY version DESC
              LIMIT 1",
        )
        .bind(candidate.key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| format!("read {}: {error}", candidate.key))?;
        let (version, source, stored) = match latest {
            Some(row) => {
                let version: i32 = row.try_get("version").map_err(|error| error.to_string())?;
                let source: String = row.try_get("source").map_err(|error| error.to_string())?;
                let value: Value = row
                    .try_get("value_json")
                    .map_err(|error| error.to_string())?;
                (Some(version), source.to_ascii_uppercase(), Some(value))
            }
            None => (None, String::new(), None),
        };
        if version.is_some() && source != "ENV_BOOTSTRAP" {
            result.skipped.push(candidate.key.to_owned());
            continue;
        }
        // Semantic comparison: an administrator reordering keys in the JSON does not create a new
        // version on every boot (`JSON.stringify` in the TypeScript bootstrap is order-sensitive).
        if stored.as_ref() == Some(&candidate.value) {
            result.skipped.push(candidate.key.to_owned());
            continue;
        }
        let next_version = version.unwrap_or(0) + 1;
        let now = chrono::Utc::now().naive_utc();
        sqlx::query(
            "INSERT INTO platform_settings
                 (id, created_at, updated_at, key, scope, value_json, version, source, effective_from)
             VALUES ($1, $2, $2, $3, 'PLATFORM', $4, $5, 'ENV_BOOTSTRAP', $2)",
        )
        .bind(Uuid::now_v7())
        .bind(now)
        .bind(candidate.key)
        .bind(&candidate.value)
        .bind(next_version)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("create {}: {error}", candidate.key))?;
        sqlx::query(
            "DELETE FROM platform_setting_secrets WHERE key = $1 AND scope = 'PLATFORM' AND version = $2",
        )
        .bind(candidate.key)
        .bind(next_version)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("clear {} secrets: {error}", candidate.key))?;
        for (field, plaintext) in &candidate.secrets {
            let ciphertext = vault
                .encrypt_secret(plaintext, SETTING_SECRET_KEY_ID)
                .map_err(|error| format!("encrypt {}:{field}: {error}", candidate.key))?;
            sqlx::query(
                "INSERT INTO platform_setting_secrets
                     (id, created_at, updated_at, key, scope, version, field, ciphertext)
                 VALUES ($1, $2, $2, $3, 'PLATFORM', $4, $5, $6)",
            )
            .bind(Uuid::now_v7())
            .bind(now)
            .bind(candidate.key)
            .bind(next_version)
            .bind(field)
            .bind(ciphertext)
            .execute(&mut *tx)
            .await
            .map_err(|error| format!("seal {}:{field}: {error}", candidate.key))?;
        }
        if version.is_some() {
            result.updated.push(candidate.key.to_owned());
        } else {
            result.created.push(candidate.key.to_owned());
        }
    }
    tx.commit().await.map_err(|error| error.to_string())?;
    Ok(result)
}

/// `communicationStatus` reduced to the secret-free summary the bootstrap script prints.
pub async fn status(pool: &PgPool) -> Result<CommunicationStatus, String> {
    let cipher = ProcessVault::from_process_env();
    let configuration = load_communication_configuration(pool, Some(&cipher))
        .await
        .map_err(|error| error.to_string())?;
    let google_configured = google_configured(pool).await?;
    let email_configured = configuration.email.configured;
    Ok(CommunicationStatus {
        email_configured,
        sms_configured: configuration.sms.configured,
        google_configured,
        maintenance: if email_configured {
            None
        } else {
            Some("EMAIL_NOT_CONFIGURED".to_owned())
        },
    })
}

async fn google_configured(pool: &PgPool) -> Result<bool, String> {
    let row = sqlx::query(
        "SELECT version, value_json FROM platform_settings
          WHERE key = $1 AND scope = 'PLATFORM' AND effective_from <= now()
          ORDER BY version DESC LIMIT 1",
    )
    .bind(GOOGLE_KEY)
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read {GOOGLE_KEY}: {error}"))?;
    let (version, object) = match row {
        Some(row) => {
            let version: i32 = row.try_get("version").map_err(|error| error.to_string())?;
            let value: Value = row
                .try_get("value_json")
                .map_err(|error| error.to_string())?;
            let object = match value {
                Value::Object(object) => object,
                _ => Map::new(),
            };
            (Some(version), object)
        }
        None => (None, Map::new()),
    };
    let admin_disabled = object.get("enabled") == Some(&Value::Bool(false));
    let secret = match version {
        Some(version) => {
            let ciphertext: Option<String> = sqlx::query_scalar(
                "SELECT ciphertext FROM platform_setting_secrets
                  WHERE key = $1 AND scope = 'PLATFORM' AND version = $2 AND field = 'clientSecret'",
            )
            .bind(GOOGLE_KEY)
            .bind(version)
            .fetch_optional(pool)
            .await
            .map_err(|error| format!("read {GOOGLE_KEY} secret: {error}"))?;
            ciphertext
                .and_then(|ciphertext| vault().decrypt_secret(&ciphertext).ok())
                .unwrap_or_default()
        }
        None => String::new(),
    };
    let client_id = text_field(&object, "clientId").or_else(|| environment("GOOGLE_CLIENT_ID"));
    let client_secret = Some(secret)
        .filter(|value| !value.is_empty())
        .or_else(|| environment("GOOGLE_CLIENT_SECRET"));
    let redirect =
        text_field(&object, "redirectUri").or_else(|| environment("GOOGLE_REDIRECT_URI"));
    // The TypeScript `mergedGoogle` lets the environment gate `enabled` first.
    let enabled = if admin_disabled {
        false
    } else {
        environment_bool(
            "GOOGLE_AUTH_ENABLED",
            object.get("enabled") == Some(&Value::Bool(true)),
        )
    };
    Ok(!admin_disabled
        && enabled
        && client_id.is_some_and(|value| !value.is_empty())
        && client_secret.is_some_and(|value| !value.is_empty())
        && redirect.is_some_and(|value| !value.is_empty()))
}

fn text_field(object: &Map<String, Value>, key: &str) -> Option<String> {
    match object.get(key) {
        Some(Value::String(value)) if !value.trim().is_empty() => Some(value.trim().to_owned()),
        _ => None,
    }
}

/* ----------------------------------------------------------------------------------- test-send */

/// `comms test-send`.
pub async fn test_send(pool: &PgPool, args: &TestSendArgs) -> Result<TestDeliveryReport, String> {
    let to = args.to.trim();
    if to.is_empty() {
        return Ok(TestDeliveryReport::failed(
            args.channel,
            to,
            "RECIPIENT_ADDRESS_MISSING",
        ));
    }
    let cipher = ProcessVault::from_process_env();
    let configuration = load_communication_configuration(pool, Some(&cipher))
        .await
        .map_err(|error| error.to_string())?;
    match args.channel {
        TestChannel::Email => {
            if !configuration.email.configured {
                return Ok(TestDeliveryReport::failed(
                    args.channel,
                    to,
                    "CHANNEL_NOT_CONFIGURED: e-mail",
                ));
            }
            let body = "This is a test message from the Payment Gateway. If you received it, email delivery is configured correctly.";
            let message = EmailMessage {
                from: format_from_address(&configuration.email),
                to: to.to_owned(),
                reply_to: Some(configuration.email.reply_to.clone())
                    .filter(|value| !value.is_empty()),
                subject: "Payment Gateway communication test".to_owned(),
                text: body.to_owned(),
                html: pg_workers::lifecycle_workers::notification::body_to_html(body),
                notification_id: Uuid::new_v4(),
                template_code: "COMMUNICATION_TEST".to_owned(),
            };
            let sender = SmtpEmailSender;
            match sender.send(&message, &configuration.email).await {
                Ok(provider_message_id) => Ok(TestDeliveryReport {
                    ok: true,
                    channel: args.channel.as_str(),
                    to: mask_recipient(args.channel, to),
                    provider_message_id,
                    error: None,
                }),
                Err(error) => Ok(TestDeliveryReport::failed(
                    args.channel,
                    to,
                    sanitise(&error.message),
                )),
            }
        }
        TestChannel::Sms => {
            if !configuration.sms.configured {
                return Ok(TestDeliveryReport::failed(
                    args.channel,
                    to,
                    "CHANNEL_NOT_CONFIGURED: SMS",
                ));
            }
            let notification_id = format!("test-{}", chrono::Utc::now().timestamp_millis());
            let body = "Payment Gateway test message. SMS delivery is configured correctly.";
            let payload = pg_domain_comms::sms::SmsPayload::new(
                &notification_id,
                &notification_id,
                to,
                &configuration.sms.sender_id,
                "COMMUNICATION_TEST",
                body,
                pg_domain_comms::NotificationLocale::En,
            );
            let headers = match payload.headers(&configuration.sms.webhook_secret) {
                Ok(headers) => headers,
                Err(error) => {
                    return Ok(TestDeliveryReport::failed(
                        args.channel,
                        to,
                        format!("SMS_PAYLOAD_FAILED: {error}"),
                    ))
                }
            };
            let signature = headers
                .iter()
                .find(|(name, _)| *name == pg_domain_comms::sms::NOTIFICATION_SIGNATURE_HEADER)
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            let body = match payload.to_json() {
                Ok(body) => body,
                Err(error) => {
                    return Ok(TestDeliveryReport::failed(
                        args.channel,
                        to,
                        format!("SMS_PAYLOAD_FAILED: {error}"),
                    ))
                }
            };
            let request = SmsRequest {
                url: configuration.sms.webhook_url.clone(),
                body,
                signature,
                delivery_id: notification_id,
                timeout_ms: configuration.sms.timeout_ms,
            };
            match HttpSmsSender::new()
                .map_err(|error| format!("SMS transport: {error}"))?
                .send(&request)
                .await
            {
                Ok(provider_message_id) => Ok(TestDeliveryReport {
                    ok: true,
                    channel: args.channel.as_str(),
                    to: mask_recipient(args.channel, to),
                    provider_message_id,
                    error: None,
                }),
                Err(error) => Ok(TestDeliveryReport::failed(
                    args.channel,
                    to,
                    sanitise(&error.message),
                )),
            }
        }
    }
}

/// Strip CR/LF (header safety) and cap the length so a provider error cannot flood the terminal.
fn sanitise(message: &str) -> String {
    message
        .replace(['\r', '\n'], " ")
        .chars()
        .take(300)
        .collect()
}

/// Run one comms command.
pub async fn run(pool: &PgPool, command: CommsCommand) -> Result<bool, String> {
    match command {
        CommsCommand::Bootstrap(args) => {
            let result = bootstrap(pool).await?;
            let status = status(pool).await?;
            if args.json {
                print_json(&json!({
                    "created": result.created,
                    "updated": result.updated,
                    "skipped": result.skipped,
                    "status": status,
                }))?;
            } else {
                println!("created: {}", join_or_dash(&result.created));
                println!("updated: {}", join_or_dash(&result.updated));
                println!("skipped: {}", join_or_dash(&result.skipped));
                println!(
                    "email configured: {}  sms configured: {}  google configured: {}",
                    status.email_configured, status.sms_configured, status.google_configured
                );
                if let Some(code) = &status.maintenance {
                    println!("maintenance: {code}");
                }
            }
            Ok(true)
        }
        CommsCommand::TestSend(args) => {
            let report = test_send(pool, &args).await?;
            if args.json {
                print_json(&report)?;
            } else if report.ok {
                println!(
                    "{} test message accepted ({}){}",
                    report.channel,
                    report.to,
                    report
                        .provider_message_id
                        .as_deref()
                        .map(|id| format!(" id {id}"))
                        .unwrap_or_default()
                );
            } else {
                println!(
                    "{} test message FAILED ({}): {}",
                    report.channel,
                    report.to,
                    report.error.as_deref().unwrap_or("unknown error")
                );
            }
            Ok(report.ok)
        }
    }
}

fn join_or_dash(values: &[String]) -> String {
    if values.is_empty() {
        "-".to_owned()
    } else {
        values.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, Parser)]
    struct TestCli {
        #[command(subcommand)]
        command: CommsCommand,
    }

    #[test]
    fn the_commands_parse() {
        let cli = TestCli::try_parse_from(["core-rs", "bootstrap", "--json"]).expect("bootstrap");
        let CommsCommand::Bootstrap(args) = cli.command else {
            panic!("expected bootstrap")
        };
        assert!(args.json);

        let cli = TestCli::try_parse_from([
            "core-rs",
            "test-send",
            "--channel",
            "sms",
            "--to",
            "+218910000000",
        ])
        .expect("sms");
        let CommsCommand::TestSend(args) = cli.command else {
            panic!("expected test-send")
        };
        assert_eq!(args.channel, TestChannel::Sms);
        assert_eq!(args.to, "+218910000000");

        assert!(TestCli::try_parse_from([
            "core-rs",
            "test-send",
            "--channel",
            "carrier-pigeon",
            "--to",
            "x"
        ])
        .is_err());
        assert!(TestCli::try_parse_from(["core-rs", "test-send", "--to", "x"]).is_err());
    }

    #[test]
    fn recipients_are_masked_in_the_report() {
        let report = TestDeliveryReport::failed(
            TestChannel::Email,
            "merchant@example.com",
            "SMTP delivery failed",
        );
        assert_eq!(report.to, "me***@example.com");
        assert_eq!(report.channel, "EMAIL");
        assert!(!report.ok);
        let report = TestDeliveryReport::failed(TestChannel::Sms, "+218910000000", "x");
        assert!(!report.to.contains("000000"));
    }

    #[test]
    fn errors_are_single_line_and_capped() {
        let text = sanitise(&format!("line one\r\nline two {}", "x".repeat(500)));
        assert!(!text.contains('\n'));
        assert!(!text.contains('\r'));
        assert!(text.len() <= 300);
    }

    #[test]
    fn the_status_payload_is_camel_case_and_secret_free() {
        let value = serde_json::to_value(CommunicationStatus {
            email_configured: true,
            sms_configured: false,
            google_configured: false,
            maintenance: None,
        })
        .expect("json");
        assert_eq!(value["emailConfigured"], true);
        assert!(value.get("smtpPassword").is_none());
        let text = value.to_string();
        assert!(!text.contains("password"));
        assert!(!text.contains("secret"));
    }

    #[test]
    fn the_bootstrap_result_is_camel_case() {
        let value = serde_json::to_value(BootstrapResult {
            created: vec![EMAIL_KEY.to_owned()],
            updated: Vec::new(),
            skipped: vec![SMS_KEY.to_owned()],
        })
        .expect("json");
        assert_eq!(value["created"][0], EMAIL_KEY);
        assert_eq!(value["skipped"][0], SMS_KEY);
    }

    #[test]
    fn candidates_need_at_least_one_environment_value() {
        // The test process may carry any of these variables; only assert the shape, not emptiness.
        for candidate in candidates() {
            assert!(matches!(candidate.key, EMAIL_KEY | SMS_KEY | GOOGLE_KEY));
            assert!(candidate.value.is_object());
        }
    }
}
