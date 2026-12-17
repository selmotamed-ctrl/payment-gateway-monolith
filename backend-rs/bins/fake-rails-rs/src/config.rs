//! Startup configuration of the standalone Fake Payment Rails service.
//!
//! TS: `lib/env/index.ts`, extended by the standalone-engine redesign:
//!  1. the service must be enabled (`FAKE_RAILS_ENABLED=true`),
//!  2. production is allowed without an opt-in flag because Fake Rails is mandatory
//!     infrastructure for the Sandbox plane; production hardening still requires strong
//!     tester/JWT/seeder/control credentials and provider authentication,
//!  3. the tester credentials, the JWT secret, the seeder token and (in production) the
//!     control token must be strong and distinct,
//!  4. the execution-plane namespace (`SANDBOX` or `LIVE`) and store mode are validated.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use pg_config::Env;

use crate::clock::BusinessZone;
use crate::error::ApiError;
use crate::net::TrustProxy;

const DEFAULT_PASSWORDS: &[&str] = &[
    "ChangeMe-Strong-Tester-Pass-2026!",
    "changeme",
    "password",
    "tester_admin",
];

const PLACEHOLDER_MARKERS: &[&str] = &[
    "change-me",
    "changeme",
    "change_me",
    "replace-me",
    "replaceme",
    "your-",
    "example",
    "placeholder",
    "password",
    "admin",
    "default",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub node_env: String,
    pub host: String,
    pub port: u16,
    pub log_level: String,
    pub enabled: bool,
    /// Kept for backward-compatible login payloads / environment parsing. Production no longer
    /// refuses startup when this is false: Fake Rails is mandatory Sandbox infrastructure.
    pub allow_in_production: bool,
    /// Typed namespace for mutable Fake Rails state: `SANDBOX` (default) or `LIVE` (attested
    /// testing-server Live emulator usage).
    pub execution_plane: String,
    /// `sqlite` (embedded default) or `postgres` (validated + reported; the embedded build
    /// fails closed at startup if selected until the PG repository is compiled in).
    pub store_mode: String,
    /// PostgreSQL connection URL required when `FAKE_RAILS_STORE=postgres`.
    pub database_url: Option<String>,
    /// When true every `/rails/*` and `/providers/*` endpoint requires provider credentials.
    /// Production enforces `true`; non-production defaults to false so legacy HTTP tests pass.
    pub require_provider_auth: bool,
    /// Deterministic provider credential bootstrap for tests/deployments.
    pub provider_api_key: Option<String>,
    pub provider_api_secret: Option<String>,
    /// TTL for persisted provider idempotency records (seconds).
    pub idempotency_ttl_seconds: i64,
    pub public_base_url: String,
    pub data_dir: String,
    pub db_path: String,
    pub core_inbound_base_url: String,
    pub admin_user: String,
    pub admin_password: String,
    pub jwt_secret: String,
    pub seeder_token: String,
    pub control_token: Option<String>,
    pub trust_proxy: String,
    pub portal_account_lockout: u32,
    pub allowed_cidrs: String,
    pub webhook_allowed_hosts: String,
    pub webhook_timeout_ms: u64,
    pub max_body_bytes: usize,
    pub portal_rate_limit: u32,
    pub portal_rate_window_ms: i64,
    pub timeout_hang_ms: u64,
    pub timezone: String,
    /// S-SEC-10: PEM certificate chain for the listener. TLS is disabled when unset.
    pub tls_cert_path: Option<String>,
    /// S-SEC-10: PEM private key matching `tls_cert_path`.
    pub tls_key_path: Option<String>,
    /// S-SEC-10: internal CA used to verify client certificates (mTLS) when set.
    pub tls_ca_path: Option<String>,
    /// Round 6 fast-test mode: keep transactions, holds, and webhook dispatch in memory.
    pub in_memory_tx: bool,
}

impl Config {
    /// Parses and validates the process environment (the service's own `.env` included).
    pub fn from_process_env() -> Result<Self, ApiError> {
        let env = Env::load_default().map_err(|error| {
            ApiError::new(
                500,
                "CONFIG_ERROR",
                format!("could not load the environment: {error}"),
            )
        })?;
        Self::from_env(&env)
    }

    pub fn from_env(env: &Env) -> Result<Self, ApiError> {
        let node_env = env
            .get_non_empty("NODE_ENV")
            .unwrap_or_else(|| "development".to_owned());
        let data_dir = env
            .get_non_empty("FAKE_RAILS_DATA_DIR")
            .unwrap_or_else(|| "shared/data".to_owned());
        let db_path = env.get_non_empty("FAKE_RAILS_DB_PATH").unwrap_or_else(|| {
            Path::new(&data_dir)
                .join("fake-rails.sqlite")
                .to_string_lossy()
                .into_owned()
        });
        let require_provider_auth = env
            .bool("FAKE_RAILS_REQUIRE_PROVIDER_AUTH", node_env == "production")
            .map_err(config_error)?;
        let execution_plane = env
            .get_non_empty("FAKE_RAILS_EXECUTION_PLANE")
            .or_else(|| env.get_non_empty("FAKE_RAILS_PLANE_NAMESPACE"))
            .unwrap_or_else(|| "SANDBOX".to_owned())
            .trim()
            .to_ascii_uppercase();
        let store_mode = env
            .get_non_empty("FAKE_RAILS_STORE")
            .unwrap_or_else(|| "sqlite".to_owned())
            .trim()
            .to_ascii_lowercase();
        let config = Self {
            node_env,
            host: env
                .get_non_empty("HOST")
                .unwrap_or_else(|| "127.0.0.1".to_owned()),
            // TS default (`fake-rails-back/lib/env/index.ts`).
            port: env.u16("PORT", 4104).map_err(config_error)?,
            log_level: env
                .get_non_empty("LOG_LEVEL")
                .unwrap_or_else(|| "info".to_owned()),
            enabled: env.bool("FAKE_RAILS_ENABLED", true).map_err(config_error)?,
            allow_in_production: env
                .bool("FAKE_RAILS_ALLOW_IN_PRODUCTION", false)
                .map_err(config_error)?,
            execution_plane,
            store_mode,
            database_url: env.get_non_empty("FAKE_RAILS_DATABASE_URL"),
            require_provider_auth,
            provider_api_key: env.get_non_empty("FAKE_RAILS_PROVIDER_API_KEY"),
            provider_api_secret: env.get_non_empty("FAKE_RAILS_PROVIDER_API_SECRET"),
            idempotency_ttl_seconds: env
                .u64("FAKE_RAILS_IDEMPOTENCY_TTL_SECONDS", 86_400)
                .map_err(config_error)?
                .clamp(1, 31_536_000) as i64,
            public_base_url: env
                .get_non_empty("FAKE_RAILS_PUBLIC_BASE_URL")
                .unwrap_or_else(|| "http://127.0.0.1:8444".to_owned()),
            data_dir,
            db_path,
            core_inbound_base_url: env
                .get_non_empty("CORE_INBOUND_BASE_URL")
                .unwrap_or_else(|| "http://127.0.0.1:4103/api/v1/inbound".to_owned()),
            admin_user: env
                .get_non_empty("FAKE_RAILS_ADMIN_USER")
                .unwrap_or_default(),
            admin_password: env
                .get_non_empty("FAKE_RAILS_ADMIN_PASSWORD")
                .unwrap_or_default(),
            jwt_secret: env
                .get_non_empty("FAKE_RAILS_JWT_SECRET")
                .unwrap_or_default(),
            seeder_token: env
                .get_non_empty("FAKE_RAILS_SEEDER_TOKEN")
                .unwrap_or_default(),
            control_token: env.get_non_empty("FAKE_RAILS_CONTROL_TOKEN"),
            // TS: `FAKE_RAILS_TRUST_PROXY` (default "loopback"). The shared edge variable is
            // accepted as a fallback so a host that already defines `TRUSTED_PROXY_CIDRS` for the
            // portals does not need a second copy for the emulator.
            trust_proxy: env
                .get_non_empty("FAKE_RAILS_TRUST_PROXY")
                .or_else(|| env.get_non_empty("TRUSTED_PROXY_CIDRS"))
                .unwrap_or_else(|| "loopback".to_owned()),
            portal_account_lockout: env
                .u64("FAKE_RAILS_PORTAL_ACCOUNT_LOCKOUT", 5)
                .map_err(config_error)?
                .clamp(1, 1000) as u32,
            allowed_cidrs: env
                .get_non_empty("FAKE_RAILS_ALLOWED_CIDRS")
                .unwrap_or_else(|| "127.0.0.1/32,10.0.0.0/8,192.168.0.0/16".to_owned()),
            webhook_allowed_hosts: env
                .get_non_empty("FAKE_RAILS_WEBHOOK_ALLOWED_HOSTS")
                .unwrap_or_default(),
            webhook_timeout_ms: env
                .u64("FAKE_RAILS_WEBHOOK_TIMEOUT_MS", 10_000)
                .map_err(config_error)?
                .clamp(1, 120_000),
            max_body_bytes: env
                .u64("FAKE_RAILS_MAX_BODY_BYTES", 10 * 1024 * 1024)
                .map_err(config_error)?
                .clamp(1, 50 * 1024 * 1024) as usize,
            portal_rate_limit: env
                .u64("FAKE_RAILS_PORTAL_RATE_LIMIT", 10)
                .map_err(config_error)?
                .clamp(1, 1000) as u32,
            portal_rate_window_ms: env
                .u64("FAKE_RAILS_PORTAL_RATE_WINDOW_MS", 15 * 60_000)
                .map_err(config_error)? as i64,
            timeout_hang_ms: env
                .u64("FAKE_RAILS_TIMEOUT_HANG_MS", 20_000)
                .map_err(config_error)?
                .max(1),
            timezone: env
                .get_non_empty("FAKE_RAILS_TIMEZONE")
                .unwrap_or_else(|| "Africa/Tripoli".to_owned()),
            tls_cert_path: env.get_non_empty("FAKE_RAILS_TLS_CERT_PATH"),
            tls_key_path: env.get_non_empty("FAKE_RAILS_TLS_KEY_PATH"),
            tls_ca_path: env.get_non_empty("FAKE_RAILS_TLS_CA_PATH"),
            in_memory_tx: env
                .bool("FAKE_RAILS_IN_MEMORY_TX", false)
                .map_err(config_error)?
                || env
                    .bool("FAKE_RAILS_FAST_TEST", false)
                    .map_err(config_error)?,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ApiError> {
        if !matches!(self.execution_plane.as_str(), "SANDBOX" | "LIVE") {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "FAKE_RAILS_EXECUTION_PLANE/FAKE_RAILS_PLANE_NAMESPACE must be SANDBOX or LIVE",
            ));
        }
        if !matches!(self.store_mode.as_str(), "sqlite" | "postgres") {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "FAKE_RAILS_STORE must be sqlite or postgres",
            ));
        }
        if self.store_mode == "postgres" {
            let Some(url) = self.database_url.as_deref() else {
                return Err(ApiError::new(
                    500,
                    "CONFIG_ERROR",
                    "FAKE_RAILS_DATABASE_URL is required when FAKE_RAILS_STORE=postgres",
                ));
            };
            match parse_url(url) {
                Some(parsed)
                    if parsed.scheme() == "postgres" || parsed.scheme() == "postgresql" => {}
                _ => {
                    return Err(ApiError::new(
                        500,
                        "CONFIG_ERROR",
                        "FAKE_RAILS_DATABASE_URL must be a postgres:// or postgresql:// URL",
                    ))
                }
            }
        }
        if self.node_env == "production" && !self.require_provider_auth {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_INSECURE_PROVIDER_AUTH",
                "FAKE_RAILS_REQUIRE_PROVIDER_AUTH must be true in production",
            ));
        }
        if self.node_env == "production" && self.control_token.is_none() {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_CONTROL_TOKEN is required in production",
            ));
        }
        if self.provider_api_key.is_some() != self.provider_api_secret.is_some() {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "FAKE_RAILS_PROVIDER_API_KEY and FAKE_RAILS_PROVIDER_API_SECRET must be set together",
            ));
        }
        if let Some(key) = &self.provider_api_key {
            if key.len() < 8 || key.len() > 128 {
                return Err(ApiError::new(
                    500,
                    "FAKE_RAILS_WEAK_CREDENTIALS",
                    "FAKE_RAILS_PROVIDER_API_KEY must be 8-128 characters",
                ));
            }
        }
        if let Some(secret) = &self.provider_api_secret {
            if secret.len() < 16 || secret.len() > 512 {
                return Err(ApiError::new(
                    500,
                    "FAKE_RAILS_WEAK_CREDENTIALS",
                    "FAKE_RAILS_PROVIDER_API_SECRET must be 16-512 characters",
                ));
            }
            if let Some(reason) = weak_secret_reason(secret) {
                return Err(ApiError::new(
                    500,
                    "FAKE_RAILS_WEAK_CREDENTIALS",
                    format!("FAKE_RAILS_PROVIDER_API_SECRET {reason}"),
                ));
            }
        }
        if !self.enabled {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_DISABLED",
                "FAKE_RAILS_ENABLED must be 'true' to start the service",
            ));
        }
        if self.admin_user.len() < 4 || self.admin_user.len() > 128 {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_ADMIN_USER must be 4-128 characters",
            ));
        }
        if self.admin_password.len() < 12 || self.admin_password.len() > 512 {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_ADMIN_PASSWORD must be 12-512 characters",
            ));
        }
        if self.jwt_secret.len() < 32 || self.jwt_secret.len() > 512 {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_JWT_SECRET must be 32-512 characters",
            ));
        }
        if self.seeder_token.len() < 32 || self.seeder_token.len() > 512 {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_SEEDER_TOKEN must be 32-512 characters",
            ));
        }
        if DEFAULT_PASSWORDS.contains(&self.admin_password.as_str()) {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_ADMIN_PASSWORD must not be a default value",
            ));
        }
        for (name, secret) in [
            ("FAKE_RAILS_ADMIN_PASSWORD", &self.admin_password),
            ("FAKE_RAILS_JWT_SECRET", &self.jwt_secret),
            ("FAKE_RAILS_SEEDER_TOKEN", &self.seeder_token),
        ] {
            if let Some(reason) = weak_secret_reason(secret) {
                return Err(ApiError::new(
                    500,
                    "FAKE_RAILS_WEAK_CREDENTIALS",
                    format!("{name} {reason}; replace this placeholder with a generated secret"),
                ));
            }
        }
        if self.jwt_secret == self.seeder_token {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_JWT_SECRET and FAKE_RAILS_SEEDER_TOKEN must differ",
            ));
        }
        if self.admin_user == self.admin_password {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "the tester username and password must differ",
            ));
        }
        if let Some(token) = &self.control_token {
            if token.len() < 16 || token.len() > 512 {
                return Err(ApiError::new(
                    500,
                    "FAKE_RAILS_WEAK_CREDENTIALS",
                    "FAKE_RAILS_CONTROL_TOKEN must be 16-512 characters",
                ));
            }
            if let Some(reason) = weak_secret_reason(token) {
                return Err(ApiError::new(
                    500,
                    "FAKE_RAILS_WEAK_CREDENTIALS",
                    format!("FAKE_RAILS_CONTROL_TOKEN {reason}"),
                ));
            }
        }
        if parse_url(&self.public_base_url).is_none() {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "FAKE_RAILS_PUBLIC_BASE_URL must be an absolute URL",
            ));
        }
        if parse_url(&self.core_inbound_base_url).is_none() {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "CORE_INBOUND_BASE_URL must be an absolute URL",
            ));
        }
        if BusinessZone::parse(&self.timezone).is_none() {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                format!(
                    "FAKE_RAILS_TIMEZONE must be a valid IANA time zone (got '{}')",
                    self.timezone
                ),
            ));
        }
        if self.tls_cert_path.is_some() != self.tls_key_path.is_some() {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "FAKE_RAILS_TLS_CERT_PATH and FAKE_RAILS_TLS_KEY_PATH must be set together",
            ));
        }
        if self.tls_ca_path.is_some() && self.tls_cert_path.is_none() {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "FAKE_RAILS_TLS_CA_PATH requires FAKE_RAILS_TLS_CERT_PATH and FAKE_RAILS_TLS_KEY_PATH",
            ));
        }
        if let Err(reason) = TrustProxy::parse(&self.trust_proxy) {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                format!("FAKE_RAILS_TRUST_PROXY/TRUSTED_PROXY_CIDRS {reason}"),
            ));
        }
        Ok(())
    }

    /// Test/dev configuration with the same shape as a valid environment. Every secret is
    /// non-placeholder so the production guards are exercised only when a test asks for them.
    #[must_use]
    pub fn test_config(db_path: impl Into<PathBuf>) -> Self {
        Self {
            node_env: "test".to_owned(),
            host: "127.0.0.1".to_owned(),
            port: 4104,
            log_level: "info".to_owned(),
            enabled: true,
            allow_in_production: false,
            execution_plane: "SANDBOX".to_owned(),
            store_mode: "sqlite".to_owned(),
            database_url: None,
            require_provider_auth: false,
            provider_api_key: None,
            provider_api_secret: None,
            idempotency_ttl_seconds: 86_400,
            public_base_url: "http://127.0.0.1:8444".to_owned(),
            data_dir: "/tmp/fake-rails-rs-test".to_owned(),
            db_path: db_path.into().to_string_lossy().into_owned(),
            core_inbound_base_url: "http://core.lab.internal:4103/api/v1/inbound".to_owned(),
            admin_user: "tester_admin".to_owned(),
            admin_password: "Strong-Tester-Pass-2026!".to_owned(),
            jwt_secret: "jwt-Rk7Qm2Xv9Lp4Zn8Bc3Wd6Th1Yg5Js0Af".to_owned(),
            seeder_token: "seed-Hv3Tn8Yq1Dz6Mk4Pw9Xc2Lb7Rg5Fj0Ua".to_owned(),
            control_token: None,
            trust_proxy: "loopback".to_owned(),
            portal_account_lockout: 5,
            allowed_cidrs: "127.0.0.1/32,10.0.0.0/8,192.168.0.0/16".to_owned(),
            webhook_allowed_hosts: "receiver.lab.internal, hook.lab.internal:9443".to_owned(),
            webhook_timeout_ms: 500,
            max_body_bytes: 10 * 1024 * 1024,
            portal_rate_limit: 10,
            portal_rate_window_ms: 15 * 60_000,
            timeout_hang_ms: 40,
            timezone: "Africa/Tripoli".to_owned(),
            tls_cert_path: None,
            tls_key_path: None,
            tls_ca_path: None,
            in_memory_tx: false,
        }
    }

    /// Origin used by hosted pages and the SDK scripts (trailing slash removed).
    #[must_use]
    pub fn public_origin(&self) -> String {
        self.public_base_url.trim_end_matches('/').to_owned()
    }
}

fn config_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::new(500, "CONFIG_ERROR", error.to_string())
}

fn parse_url(value: &str) -> Option<url::Url> {
    url::Url::parse(value).ok()
}

/// Mirrors `lib/security/index.ts::weakSecretReason`.
#[must_use]
pub fn weak_secret_reason(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    if let Some(marker) = PLACEHOLDER_MARKERS
        .iter()
        .find(|marker| lower.contains(**marker))
    {
        return Some(format!(
            "contains the placeholder/guessable word '{marker}'"
        ));
    }
    let chars: Vec<char> = value.chars().collect();
    for unit in 1..=16usize {
        if chars.len() >= unit * 2
            && chars.len().is_multiple_of(unit)
            && chars.chunks(unit).all(|chunk| chunk == &chars[..unit])
        {
            return Some("is a repeated pattern".to_owned());
        }
    }
    let mut ascending = 1usize;
    let mut descending = 1usize;
    for pair in chars.windows(2) {
        let delta = i32::from(pair[1] as u8) - i32::from(pair[0] as u8);
        ascending = if delta == 1 { ascending + 1 } else { 1 };
        descending = if delta == -1 { descending + 1 } else { 1 };
        if ascending >= 8 || descending >= 8 {
            return Some("contains a sequential run".to_owned());
        }
    }
    let distinct = chars
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    if (chars.len() >= 24 && distinct < 10) || (chars.len() >= 12 && distinct < 6) {
        return Some("has too few distinct characters".to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_secret_detection_matches_ts() {
        assert!(weak_secret_reason("change-me-fake-rails-jwt-secret").is_some());
        assert!(weak_secret_reason("0123456789abcdef0123456789abcdef").is_some());
        assert!(weak_secret_reason("jwt-Rk7Qm2Xv9Lp4Zn8Bc3Wd6Th1Yg5Js0Af").is_none());
    }

    #[test]
    fn test_config_validates() {
        let config = Config::test_config("/tmp/x.sqlite");
        assert!(config.validate().is_ok());
        assert_eq!(config.public_origin(), "http://127.0.0.1:8444");
    }

    #[test]
    fn production_is_mandatory_sandbox_infrastructure_not_an_opt_in_flag() {
        let mut config = Config::test_config("/tmp/x.sqlite");
        config.node_env = "production".to_owned();
        // Production now requires control token and provider auth, not allow_in_production.
        let error = config.validate().expect_err("must require hardening");
        assert_eq!(error.code, "FAKE_RAILS_INSECURE_PROVIDER_AUTH");
        config.require_provider_auth = true;
        let error = config.validate().expect_err("must require control token");
        assert_eq!(error.code, "FAKE_RAILS_WEAK_CREDENTIALS");
        config.control_token = Some("control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd".to_owned());
        // allow_in_production=false does not block production.
        assert!(config.validate().is_ok());
        // Weak credentials are still refused in production.
        config.admin_password = "password".to_owned();
        assert_eq!(
            config.validate().expect_err("weak").code,
            "FAKE_RAILS_WEAK_CREDENTIALS"
        );
    }

    #[test]
    fn env_parses_production_plane_store_provider_auth_and_bootstrap() {
        let base = || {
            Env::default()
                .with_value("FAKE_RAILS_ENABLED", "true")
                .with_value("FAKE_RAILS_ADMIN_USER", "tester_admin")
                .with_value("FAKE_RAILS_ADMIN_PASSWORD", "Strong-Tester-Pass-2026!")
                .with_value(
                    "FAKE_RAILS_JWT_SECRET",
                    "jwt-Rk7Qm2Xv9Lp4Zn8Bc3Wd6Th1Yg5Js0Af",
                )
                .with_value(
                    "FAKE_RAILS_SEEDER_TOKEN",
                    "seed-Hv3Tn8Yq1Dz6Mk4Pw9Xc2Lb7Rg5Fj0Ua",
                )
        };
        let env = base()
            .with_value("NODE_ENV", "production")
            .with_value("FAKE_RAILS_ALLOW_IN_PRODUCTION", "false")
            .with_value(
                "FAKE_RAILS_CONTROL_TOKEN",
                "control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd",
            )
            .with_value("FAKE_RAILS_EXECUTION_PLANE", "live")
            .with_value("FAKE_RAILS_STORE", "sqlite")
            .with_value("FAKE_RAILS_PROVIDER_API_KEY", "frk_env_test")
            .with_value("FAKE_RAILS_PROVIDER_API_SECRET", "Pq7Lm4Tz8Rv3Nx6Kd2Ws");
        let config = Config::from_env(&env).expect("production config without allow flag");
        assert_eq!(config.node_env, "production");
        assert!(!config.allow_in_production);
        assert_eq!(config.execution_plane, "LIVE");
        assert_eq!(config.store_mode, "sqlite");
        assert!(
            config.require_provider_auth,
            "production defaults provider auth to required"
        );
        assert_eq!(config.provider_api_key.as_deref(), Some("frk_env_test"));
        // Production refuses a false provider auth setting and a missing control token.
        let missing_control = base()
            .with_value("NODE_ENV", "production")
            .with_value("FAKE_RAILS_EXECUTION_PLANE", "SANDBOX");
        assert_eq!(
            Config::from_env(&missing_control)
                .expect_err("control token")
                .code,
            "FAKE_RAILS_WEAK_CREDENTIALS"
        );
        let insecure = base()
            .with_value("NODE_ENV", "production")
            .with_value(
                "FAKE_RAILS_CONTROL_TOKEN",
                "control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd",
            )
            .with_value("FAKE_RAILS_REQUIRE_PROVIDER_AUTH", "false");
        assert_eq!(
            Config::from_env(&insecure).expect_err("provider auth").code,
            "FAKE_RAILS_INSECURE_PROVIDER_AUTH"
        );
        // Development defaults to legacy-compatible false unless explicitly enabled.
        let dev = base().with_value("NODE_ENV", "development");
        let config = Config::from_env(&dev).expect("dev config");
        assert!(!config.require_provider_auth);
        assert_eq!(config.execution_plane, "SANDBOX");
    }

    #[test]
    fn execution_plane_store_and_provider_bootstrap_are_validated() {
        let mut config = Config::test_config("/tmp/x.sqlite");
        config.execution_plane = "LIVE".to_owned();
        assert!(config.validate().is_ok());
        config.execution_plane = "MARS".to_owned();
        assert_eq!(config.validate().expect_err("plane").code, "CONFIG_ERROR");
        config.execution_plane = "SANDBOX".to_owned();
        config.store_mode = "postgres".to_owned();
        assert_eq!(config.validate().expect_err("url").code, "CONFIG_ERROR");
        config.database_url = Some("mysql://localhost/fake".to_owned());
        assert_eq!(config.validate().expect_err("scheme").code, "CONFIG_ERROR");
        config.database_url = Some("postgresql://localhost/fake".to_owned());
        assert!(config.validate().is_ok());
        config.store_mode = "oracle".to_owned();
        assert_eq!(config.validate().expect_err("store").code, "CONFIG_ERROR");
        config.store_mode = "sqlite".to_owned();
        config.provider_api_key = Some("frk_test_1234".to_owned());
        assert_eq!(config.validate().expect_err("pair").code, "CONFIG_ERROR");
        config.provider_api_secret = Some("provider-secret-M9x2Qp7Lm4Tz8Rv3".to_owned());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn timezone_and_trust_proxy_are_validated() {
        let mut config = Config::test_config("/tmp/x.sqlite");
        config.timezone = "UTC".to_owned();
        assert!(config.validate().is_ok());
        config.timezone = "Africa/Tripoli".to_owned();
        config.trust_proxy = "loopback,10.0.0.0/8".to_owned();
        assert!(config.validate().is_ok());
        // Any valid IANA zone is accepted, with its DST rules (TS `Intl.DateTimeFormat`).
        config.timezone = "Europe/London".to_owned();
        assert!(config.validate().is_ok());
        config.timezone = "America/New_York".to_owned();
        assert!(config.validate().is_ok());
        config.timezone = "europe/london".to_owned();
        assert!(config.validate().is_ok());
        // Only an invalid zone is refused.
        config.timezone = "Europe/Atlantis".to_owned();
        assert_eq!(config.validate().expect_err("zone").code, "CONFIG_ERROR");
        config.timezone = "Africa/Tripoli".to_owned();
        config.trust_proxy = "not-a-proxy".to_owned();
        assert_eq!(
            config.validate().expect_err("trust proxy").code,
            "CONFIG_ERROR"
        );
    }

    #[test]
    fn tls_paths_must_be_paired_and_ca_requires_a_listener_certificate() {
        let mut config = Config::test_config("/tmp/x.sqlite");
        config.tls_cert_path = Some("/certs/server.crt".to_owned());
        assert_eq!(config.validate().expect_err("key").code, "CONFIG_ERROR");
        config.tls_key_path = Some("/certs/server.key".to_owned());
        assert!(config.validate().is_ok());
        config.tls_ca_path = Some("/certs/internal-ca.crt".to_owned());
        assert!(config.validate().is_ok());
        config.tls_cert_path = None;
        config.tls_key_path = None;
        assert_eq!(config.validate().expect_err("ca").code, "CONFIG_ERROR");
    }
}
