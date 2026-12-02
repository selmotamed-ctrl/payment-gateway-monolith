//! Typed environment and credentials loading.
//!
//! Port of `core-back/lib/env/index.ts` (schema shape), `deploy/object-storage-daemon/src/config.ts`
//! and the systemd-credentials extension described in chapter 2 §21 / AD-13.
//!
//! Rules reproduced from the TypeScript services:
//! - a `.env` file never overrides an already-set process variable (dotenvy semantics);
//! - a value read from `$CREDENTIALS_DIRECTORY/<KEY>` wins over the file and the process environment;
//! - booleans are `true/1/yes` (core, edges) or `true/1/yes/on` (daemons), case-insensitive;
//! - configuration errors carry the key name and never the value.

#![forbid(unsafe_code)]

mod credentials;
mod dotenv;
pub mod env;
pub mod flags;
mod object_storage;
pub mod policies;
pub mod registry;
pub mod sandbox_sync;
pub mod workers;

pub use credentials::{CredentialsDirectory, SecretValue};
pub use dotenv::{parse_dotenv, DotenvError};
pub use flags::{evaluate_flag, fnv1a32_utf16, FeatureFlag, FlagEvaluation, FlagRules};
pub use object_storage::{ObjectStorageConfigError, ObjectStorageDaemonConfig};
pub use policies::{
    BusinessCalendar, CalendarDayKind, JurisdictionProfile, RetryPolicy, SlaPolicy,
};
pub use registry::{
    ConfigDefinition, ConfigRegistry, ConfigReloadMode, ConfigScope, ConfigSensitivity,
    ResolvedSetting, ScopedSettingValue,
};
pub use sandbox_sync::{
    plan_sandbox_sync, SandboxSyncPlan, SANDBOX_SYNC_FORBIDDEN_TABLES, SANDBOX_SYNC_SAFE_TABLES,
};
pub use workers::{
    canonical_worker_control_name, WorkerControl, WorkerHealthSnapshot,
    LEGACY_MONEY_CRITICAL_ALIASES, MONEY_CRITICAL_WORKERS,
};

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

/// A single configuration error. The message always names the key, never the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub key: String,
    pub message: String,
}

impl ConfigError {
    #[must_use]
    pub fn new(key: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Invalid environment configuration: {}", self.key)
    }
}

impl std::error::Error for ConfigError {}

/// Runtime environment used by every Rust service.
///
/// Loading order (last wins): `.env` file, process environment, systemd credentials.
#[derive(Clone, Default)]
pub struct Env {
    values: BTreeMap<String, String>,
    credentials: Option<CredentialsDirectory>,
}

impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print values: some of them are secrets.
        f.debug_struct("Env")
            .field("keys", &self.values.keys().collect::<Vec<_>>())
            .field("credentials", &self.credentials.is_some())
            .finish()
    }
}

impl Env {
    /// Load the process environment only.
    #[must_use]
    pub fn process() -> Self {
        let mut env = Self::default();
        env.merge_process();
        env.credentials = CredentialsDirectory::from_process();
        env
    }

    /// Load a `.env` file (optional) and then the process environment.
    pub fn load(path: Option<&Path>) -> Result<Self, DotenvError> {
        let mut values = BTreeMap::new();
        if let Some(path) = path {
            values.extend(parse_dotenv(path)?);
        }
        let mut env = Self {
            values,
            credentials: None,
        };
        env.merge_process();
        env.credentials = CredentialsDirectory::from_process();
        Ok(env)
    }

    /// Load the file named by `DOTENV_PATH` (or `.env` in the working directory when it exists),
    /// then the process environment. This mirrors the Bun/Node services.
    pub fn load_default() -> Result<Self, DotenvError> {
        let explicit = std::env::var("DOTENV_PATH").ok();
        let path = explicit.map(std::path::PathBuf::from).or_else(|| {
            let candidate = Path::new(".env");
            candidate.is_file().then(|| candidate.to_path_buf())
        });
        Self::load(path.as_deref())
    }

    fn merge_process(&mut self) {
        for (key, value) in std::env::vars() {
            self.values.insert(key, value);
        }
    }

    /// Overrides for tests and embedders. Credentials still win.
    #[must_use]
    pub fn with_value(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.values.insert(key.into(), value.into());
        self
    }

    /// Replace the credentials directory (used by tests).
    #[must_use]
    pub fn with_credentials(mut self, credentials: CredentialsDirectory) -> Self {
        self.credentials = Some(credentials);
        self
    }

    /// Resolve a key with the credentials-directory override.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<String> {
        if let Some(credentials) = &self.credentials {
            if let Some(value) = credentials.read(key) {
                return Some(value);
            }
        }
        self.values.get(key).cloned()
    }

    /// Resolve a secret. The returned value zeroizes on drop and never implements `Display`.
    #[must_use]
    pub fn get_secret(&self, key: &str) -> Option<SecretValue> {
        self.get(key).map(SecretValue::new)
    }

    /// Trimmed value; an empty string is treated as unset, like `z.string().trim().min(1)`.
    #[must_use]
    pub fn get_non_empty(&self, key: &str) -> Option<String> {
        self.get(key)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    pub fn require(&self, key: &str) -> Result<String, ConfigError> {
        self.get_non_empty(key)
            .ok_or_else(|| ConfigError::new(key, "is required but is not set"))
    }

    /// Parse a boolean with the core/edge/Fake-Rails spellings (`true/1/yes`, `false/0/no`).
    ///
    /// A key that is present but blank is an error, exactly like the TS `booleanFromEnvironment`
    /// preprocessor (which hands an empty string to `z.boolean()`); only a missing key takes the
    /// default. This keeps a typo or an empty value from silently disabling a safety flag.
    pub fn bool(&self, key: &str, default: bool) -> Result<bool, ConfigError> {
        match self.get(key) {
            None => Ok(default),
            Some(raw) => parse_bool(&raw)
                .ok_or_else(|| ConfigError::new(key, "must be one of true, 1, yes, false, 0, no")),
        }
    }

    /// Daemon flavour of [`Env::bool`]: `on`/`off` are accepted too, and a blank value takes the
    /// default (`bool(value, fallback)` in the daemon configs).
    pub fn daemon_bool(&self, key: &str, default: bool) -> Result<bool, ConfigError> {
        match self.get(key) {
            None => Ok(default),
            Some(raw) if raw.trim().is_empty() => Ok(default),
            Some(raw) => parse_daemon_bool(&raw).ok_or_else(|| {
                ConfigError::new(key, "must be one of true, 1, yes, on, false, 0, no, off")
            }),
        }
    }

    pub fn u16(&self, key: &str, default: u16) -> Result<u16, ConfigError> {
        match self.get(key) {
            None => Ok(default),
            Some(raw) if raw.trim().is_empty() => Ok(default),
            Some(raw) => raw
                .trim()
                .parse::<u16>()
                .map_err(|_| ConfigError::new(key, "must be an unsigned 16-bit integer")),
        }
    }

    pub fn u64(&self, key: &str, default: u64) -> Result<u64, ConfigError> {
        match self.get(key) {
            None => Ok(default),
            Some(raw) if raw.trim().is_empty() => Ok(default),
            Some(raw) => raw
                .trim()
                .parse::<u64>()
                .map_err(|_| ConfigError::new(key, "must be an unsigned integer")),
        }
    }

    pub fn i64(&self, key: &str, default: i64) -> Result<i64, ConfigError> {
        match self.get(key) {
            None => Ok(default),
            Some(raw) if raw.trim().is_empty() => Ok(default),
            Some(raw) => raw
                .trim()
                .parse::<i64>()
                .map_err(|_| ConfigError::new(key, "must be an integer")),
        }
    }

    /// Comma-separated list, trimmed, empty entries dropped.
    #[must_use]
    pub fn csv(&self, key: &str) -> Vec<String> {
        self.get(key)
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// All keys, for diagnostics. Values are never exposed.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }
}

/// Parse the boolean spellings accepted by the core, edge and Fake Rails services (`on`/`off` are
/// not part of those schemas).
#[must_use]
pub fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" => Some(true),
        "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// Parse the daemon boolean spellings, which additionally accept `on`/`off`.
#[must_use]
pub fn parse_daemon_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "on" => Some(true),
        "off" => Some(false),
        other => parse_bool(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booleans_match_the_ts_spellings() {
        assert_eq!(parse_bool("TRUE"), Some(true));
        assert_eq!(parse_bool("0"), Some(false));
        assert_eq!(parse_bool("maybe"), None);
        // `on`/`off` belong to the daemon schemas only.
        assert_eq!(parse_bool(" on "), None);
        assert_eq!(parse_daemon_bool(" on "), Some(true));
        assert_eq!(parse_daemon_bool("off"), Some(false));
        assert_eq!(parse_daemon_bool("yes"), Some(true));
    }

    #[test]
    fn core_blank_or_daemon_spellings_are_rejected() {
        let env = Env::default().with_value("X", "  ");
        assert!(env.bool("X", true).is_err(), "blank is not a boolean");
        assert!(env
            .bool("X", true)
            .expect_err("blank")
            .message
            .contains("true"));
        let env = Env::default().with_value("X", "on");
        assert!(env.bool("X", true).is_err(), "core does not accept on/off");
    }

    #[test]
    fn daemon_blank_means_default() {
        let env = Env::default().with_value("X", "  ");
        assert!(env.daemon_bool("X", true).expect("valid"));
    }

    #[test]
    fn a_missing_key_takes_the_default() {
        let env = Env::default();
        assert!(env.bool("X", true).expect("default"));
        assert!(!env.bool("X", false).expect("default"));
    }
}
