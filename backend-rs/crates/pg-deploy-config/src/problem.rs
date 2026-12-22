//! Validation findings with stable codes.
//!
//! Port of the `string[]` problem list of `deploy/lib/configSchema.ts` (`validateDeployConfig`,
//! `panRailGuardProblems`, `weakSecretProblems`) into a typed finding. Codes are stable: scripts,
//! tests and the Guide reference them, so their spelling must not change.

#![forbid(unsafe_code)]

use std::fmt;

use serde::Serialize;

/// How serious a finding is.
///
/// `Error` makes `pgctl config validate` and `pgctl plan` exit 1; `Warning` is reported but does
/// not block. This mirrors the TS engine, which returned a flat problem list and refused the
/// deploy whenever it was non-empty, plus the new non-blocking checks of chapter 7 §7.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The configuration cannot be applied.
    Error,
    /// The configuration can be applied, but the operator should look at it.
    Warning,
}

impl Severity {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }

    #[must_use]
    pub fn is_error(self) -> bool {
        matches!(self, Self::Error)
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One validation finding.
///
/// `path` is a dotted TOML path (`services.core.port`, `hosts[1].roles`, `extra.DB_NAME`); it is
/// deliberately not a Rust field path, because that is what an operator edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigProblem {
    /// Stable machine-readable code (see [`codes`]).
    pub code: &'static str,
    /// Dotted TOML path of the offending value.
    pub path: String,
    /// Human-readable explanation. Never contains a secret value.
    pub message: String,
    /// Error or warning.
    pub severity: Severity,
}

impl ConfigProblem {
    #[must_use]
    pub fn new(
        code: &'static str,
        path: impl Into<String>,
        message: impl Into<String>,
        severity: Severity,
    ) -> Self {
        Self {
            code,
            path: path.into(),
            message: message.into(),
            severity,
        }
    }

    /// A blocking finding.
    #[must_use]
    pub fn error(code: &'static str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(code, path, message, Severity::Error)
    }

    /// A non-blocking finding.
    #[must_use]
    pub fn warning(
        code: &'static str,
        path: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(code, path, message, Severity::Warning)
    }

    #[must_use]
    pub fn is_error(&self) -> bool {
        self.severity.is_error()
    }
}

impl fmt::Display for ConfigProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} [{}] {}: {}",
            self.severity, self.code, self.path, self.message
        )
    }
}

/// True when any finding blocks the deployment.
#[must_use]
pub fn has_errors(problems: &[ConfigProblem]) -> bool {
    problems.iter().any(ConfigProblem::is_error)
}

/// The distinct codes present in a finding list, sorted.
#[must_use]
pub fn codes_of(problems: &[ConfigProblem]) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = problems.iter().map(|problem| problem.code).collect();
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// Stable validation codes.
///
/// Names follow the TS prefix style (`MULTI_NODE_SHARED_STORAGE_REQUIRED`,
/// `PAN_RAIL_GUARD`, `FAKE_RAILS_PRODUCTION_GUARD_BLOCKED`) where the TS engine already had one,
/// so an operator's runbook keeps working after the port.
pub mod codes {
    // Structure and hosts.
    pub const INVALID_VERSION: &str = "INVALID_VERSION";
    pub const NO_HOSTS: &str = "NO_HOSTS";
    pub const DUPLICATE_HOST: &str = "DUPLICATE_HOST";
    pub const INVALID_HOST_ADDRESS: &str = "INVALID_HOST_ADDRESS";
    pub const INVALID_SSH_USER: &str = "INVALID_SSH_USER";
    pub const INVALID_IP: &str = "INVALID_IP";
    pub const NO_ROLES: &str = "NO_ROLES";
    pub const NO_HOST_FOR_ROLE: &str = "NO_HOST_FOR_ROLE";

    // Database.
    pub const RESERVED_ROLE_NAME: &str = "RESERVED_ROLE_NAME";
    pub const INVALID_DATABASE_NAME: &str = "INVALID_DATABASE_NAME";
    pub const DATABASE_ENGINE_UNSUPPORTED: &str = "DATABASE_ENGINE_UNSUPPORTED";
    pub const DATABASE_HOST_REQUIRED: &str = "DATABASE_HOST_REQUIRED";
    pub const STORAGE_TLS_REQUIRED: &str = "STORAGE_TLS_REQUIRED";
    pub const APP_ROLE_INVALID: &str = "APP_ROLE_INVALID";

    // Ports.
    pub const INVALID_SERVICE_PORT: &str = "INVALID_SERVICE_PORT";
    pub const PORT_COLLISION: &str = "PORT_COLLISION";

    // Production guards.
    pub const PRODUCTION_REQUIRES_TLS: &str = "PRODUCTION_REQUIRES_TLS";
    /// Retained for backward compatibility with historical runbooks; Fake Rails is mandatory in
    /// every environment and production hardening is validated instead (`FAKE_RAILS_*` codes).
    pub const FAKE_RAILS_PRODUCTION_GUARD_BLOCKED: &str = "FAKE_RAILS_PRODUCTION_GUARD_BLOCKED";
    /// Sandbox and Fake Rails are mandatory in every deployment environment.
    pub const SANDBOX_MANDATORY: &str = "SANDBOX_MANDATORY";
    pub const FAKE_RAILS_MANDATORY: &str = "FAKE_RAILS_MANDATORY";
    /// A production Fake Rails public base URL must be HTTPS (loopback exception in dev/test).
    pub const FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS: &str = "FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS";
    /// Production Fake Rails tester portal allowlist is too broad (must be explicit narrow CIDRs).
    pub const FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION: &str =
        "FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION";
    /// Production Fake Rails must serve its tester portal over TLS.
    pub const FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION: &str = "FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION";
    /// Production requires explicit secret references and stored values for Fake Rails.
    pub const FAKE_RAILS_SECRET_REQUIRED: &str = "FAKE_RAILS_SECRET_REQUIRED";
    /// A resolved Fake Rails secret is a placeholder or has low entropy.
    pub const FAKE_RAILS_WEAK_SECRET: &str = "FAKE_RAILS_WEAK_SECRET";
    /// The Fake Rails webhook RSA private key is not a valid PKCS#8 RSA-2048 PEM key.
    pub const FAKE_RAILS_WEBHOOK_RSA_KEY_INVALID: &str = "FAKE_RAILS_WEBHOOK_RSA_KEY_INVALID";
    /// Deprecated `allow_in_production` flag: parsed for old documents but ignored.
    pub const FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED: &str =
        "FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED";
    /// Fake Rails store mode must be `postgres` in deployed environments/production.
    pub const FAKE_RAILS_STORE_INVALID: &str = "FAKE_RAILS_STORE_INVALID";
    /// Fake Rails database name/user/pool placement is invalid or collides with another database.
    pub const FAKE_RAILS_DB_CONFIG_INVALID: &str = "FAKE_RAILS_DB_CONFIG_INVALID";
    /// Fake Rails provider authentication must remain required in every deployed environment.
    pub const FAKE_RAILS_PROVIDER_AUTH_REQUIRED: &str = "FAKE_RAILS_PROVIDER_AUTH_REQUIRED";
    /// Legacy `SEED_FAKE_RAILS_BLUEPRINTS` no longer controls Sandbox provider seeding.
    pub const SEED_FAKE_RAILS_BLUEPRINTS_DEPRECATED: &str = "SEED_FAKE_RAILS_BLUEPRINTS_DEPRECATED";
    /// Fake Rails is deployed without a core-plane host (Live core or Sandbox host); its control
    /// API binds loopback and needs a core-plane consumer/proxy.
    pub const FAKE_RAILS_CONTROL_REQUIRES_CORE: &str = "FAKE_RAILS_CONTROL_REQUIRES_CORE";
    /// Retained for compatibility; remote synthetic seeding is supported through the Fake Rails
    /// provider vhost/public base URL.
    pub const FAKE_RAILS_REMOTE_SEED_UNSUPPORTED: &str = "FAKE_RAILS_REMOTE_SEED_UNSUPPORTED";
    pub const SEED_PRODUCTION_GUARD: &str = "SEED_PRODUCTION_GUARD";
    /// Testing-server Live emulated provider bootstrap is strictly forbidden in production.
    pub const TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN: &str =
        "TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN";
    /// Testing-server Live emulated provider bootstrap requires deployment.testing_server = true.
    pub const TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER: &str =
        "TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER";
    pub const OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN: &str =
        "OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN";
    pub const BACKUP_INSECURE_HTTP_FORBIDDEN: &str = "BACKUP_INSECURE_HTTP_FORBIDDEN";
    pub const BACKUP_S3_INSECURE_HTTP_FORBIDDEN: &str = "BACKUP_S3_INSECURE_HTTP_FORBIDDEN";
    pub const REDIS_TLS_REQUIRED_IN_PRODUCTION: &str = "REDIS_TLS_REQUIRED_IN_PRODUCTION";

    // Object storage.
    pub const OBJECT_STORAGE_HOST_REQUIRED: &str = "OBJECT_STORAGE_HOST_REQUIRED";
    pub const OBJECT_STORAGE_HOST_DUPLICATE: &str = "OBJECT_STORAGE_HOST_DUPLICATE";
    pub const OBJECT_STORAGE_ROOT_UNSAFE: &str = "OBJECT_STORAGE_ROOT_UNSAFE";
    pub const OBJECT_STORAGE_KEK_REQUIRED: &str = "OBJECT_STORAGE_KEK_REQUIRED";
    pub const OBJECT_STORAGE_KEK_MUST_BE_REFERENCE: &str = "OBJECT_STORAGE_KEK_MUST_BE_REFERENCE";
    pub const OBJECT_STORAGE_KEK_SHARED: &str = "OBJECT_STORAGE_KEK_SHARED";
    pub const OBJECT_STORAGE_CLIENT_CN_REQUIRED: &str = "OBJECT_STORAGE_CLIENT_CN_REQUIRED";
    pub const MULTI_NODE_SHARED_STORAGE_REQUIRED: &str = "MULTI_NODE_SHARED_STORAGE_REQUIRED";

    // TLS and network.
    pub const INVALID_DOMAIN: &str = "INVALID_DOMAIN";
    pub const CERT_SAN_MISMATCH: &str = "CERT_SAN_MISMATCH";
    pub const INVALID_CIDR: &str = "INVALID_CIDR";
    /// The dedicated SSH allowlist permits every IPv4/IPv6 source.
    pub const SSH_WORLD_OPEN: &str = "SSH_WORLD_OPEN";
    pub const INVALID_CORS_ORIGIN: &str = "INVALID_CORS_ORIGIN";
    pub const CORE_BACK_URL_INVALID: &str = "CORE_BACK_URL_INVALID";

    // Sandbox and seeds.
    pub const SANDBOX_DB_NAME_CONFLICT: &str = "SANDBOX_DB_NAME_CONFLICT";
    pub const SANDBOX_REQUIRES_FAKE_RAILS: &str = "SANDBOX_REQUIRES_FAKE_RAILS";

    // Testing server and provider policy (`pg-provider-policy`).
    pub const TESTING_SERVER_PRODUCTION_FORBIDDEN: &str = "TESTING_SERVER_PRODUCTION_FORBIDDEN";
    pub const DEPRECATED_IS_TEST_SERVER: &str = "DEPRECATED_IS_TEST_SERVER";
    pub const PROVIDER_POLICY_VIOLATION: &str = "PROVIDER_POLICY_VIOLATION";

    // Backup.
    pub const BACKUP_S3_INCOMPLETE: &str = "BACKUP_S3_INCOMPLETE";
    pub const BACKUP_RETENTION_INVALID: &str = "BACKUP_RETENTION_INVALID";
    pub const BACKUP_SETTING_INVALID: &str = "BACKUP_SETTING_INVALID";
    pub const PATH_INVALID: &str = "PATH_INVALID";
    pub const CRON_INVALID: &str = "CRON_INVALID";

    // Observability (D5-T07).
    pub const OBSERVABILITY_HOST_REQUIRED: &str = "OBSERVABILITY_HOST_REQUIRED";
    pub const OBSERVABILITY_HOST_UNKNOWN: &str = "OBSERVABILITY_HOST_UNKNOWN";
    pub const OBSERVABILITY_RETENTION_INVALID: &str = "OBSERVABILITY_RETENTION_INVALID";
    pub const OBSERVABILITY_SETTING_INVALID: &str = "OBSERVABILITY_SETTING_INVALID";
    pub const OBSERVABILITY_SECRET_REQUIRED: &str = "OBSERVABILITY_SECRET_REQUIRED";
    pub const OBSERVABILITY_ALERT_RULE_INVALID: &str = "OBSERVABILITY_ALERT_RULE_INVALID";
    pub const OBSERVABILITY_ALERT_RULE_DUPLICATE: &str = "OBSERVABILITY_ALERT_RULE_DUPLICATE";

    // Runtime settings.
    pub const INVALID_CURRENCY: &str = "INVALID_CURRENCY";
    pub const INVALID_TIMEZONE: &str = "INVALID_TIMEZONE";
    pub const INVALID_CLAMD_ADDRESS: &str = "INVALID_CLAMD_ADDRESS";
    pub const INVALID_REDIS_MEMORY: &str = "INVALID_REDIS_MEMORY";
    pub const INVALID_EMAIL: &str = "INVALID_EMAIL";
    pub const INVALID_URL: &str = "INVALID_URL";
    pub const INVALID_VERSION_TAG: &str = "INVALID_VERSION_TAG";
    pub const INVALID_COMMAND_NAME: &str = "INVALID_COMMAND_NAME";
    pub const INVALID_SEED_SETTING: &str = "INVALID_SEED_SETTING";

    // Secrets and card data.
    pub const PAN_RAIL_GUARD: &str = "PAN_RAIL_GUARD";
    pub const SECRET_REFERENCE_INVALID: &str = "SECRET_REFERENCE_INVALID";
    pub const WEAK_SECRET: &str = "WEAK_SECRET";
    pub const SECRET_EXTRACTED: &str = "SECRET_EXTRACTED";

    // Importer & topology audit.
    pub const INVALID_NODE_LIST: &str = "INVALID_NODE_LIST";
    pub const UNMAPPED: &str = "UNMAPPED";
    pub const INVALID_ENV_VALUE: &str = "INVALID_ENV_VALUE";
    pub const IGNORED_ENV_KEY: &str = "IGNORED_ENV_KEY";
    pub const WATCH_INVALID: &str = "WATCH_INVALID";
    pub const SSH_HOST_CREDENTIAL_CONFLICT: &str = "SSH_HOST_CREDENTIAL_CONFLICT";
    pub const PROD_DB_ON_PUBLIC_EDGE: &str = "PROD_DB_ON_PUBLIC_EDGE";
    pub const PROD_BACKUP_ON_PRIMARY_HOST: &str = "PROD_BACKUP_ON_PRIMARY_HOST";
    pub const MULTI_CORE_PGBOUNCER_RECOMMENDED: &str = "MULTI_CORE_PGBOUNCER_RECOMMENDED";
    pub const MAIL_SINK_IN_PRODUCTION: &str = "MAIL_SINK_IN_PRODUCTION";
    pub const UAT_STUDIO_IN_PRODUCTION: &str = "UAT_STUDIO_IN_PRODUCTION";
    pub const ADMIN_BOOTSTRAP_INVALID: &str = "ADMIN_BOOTSTRAP_INVALID";
    pub const ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED: &str = "ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED";
    pub const ADMIN_PUBLIC_EXPOSURE: &str = "ADMIN_PUBLIC_EXPOSURE";
    pub const ADMIN_PUBLIC_HOST_REQUIRED: &str = "ADMIN_PUBLIC_HOST_REQUIRED";

    // Production secrets & control-host state backup (D-22).
    pub const PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS: &str =
        "PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS";
    pub const PRODUCTION_DATA_KEY_REQUIRED: &str = "PRODUCTION_DATA_KEY_REQUIRED";
    pub const PRODUCTION_REQUIRES_STATE_BACKUP: &str = "PRODUCTION_REQUIRES_STATE_BACKUP";
    pub const PRODUCTION_REQUIRES_SERVER_DRILL: &str = "PRODUCTION_REQUIRES_SERVER_DRILL";
    pub const STATE_BACKUP_PASSPHRASE_REQUIRED: &str = "STATE_BACKUP_PASSPHRASE_REQUIRED";
    pub const STATE_BACKUP_PASSPHRASE_MUST_BE_REFERENCE: &str =
        "STATE_BACKUP_PASSPHRASE_MUST_BE_REFERENCE";
    pub const STATE_BACKUP_PASSPHRASE_WEAK: &str = "STATE_BACKUP_PASSPHRASE_WEAK";
    pub const STATE_BACKUP_GDRIVE_FOLDER_REQUIRED: &str = "STATE_BACKUP_GDRIVE_FOLDER_REQUIRED";
    pub const STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE: &str = "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE";
    pub const STATE_BACKUP_GDRIVE_AUTH_AMBIGUOUS: &str = "STATE_BACKUP_GDRIVE_AUTH_AMBIGUOUS";
    pub const STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED: &str =
        "STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED";
    pub const STATE_BACKUP_ENDPOINT_OVERRIDE_FORBIDDEN: &str =
        "STATE_BACKUP_ENDPOINT_OVERRIDE_FORBIDDEN";
    pub const STATE_BACKUP_RETENTION_INVALID: &str = "STATE_BACKUP_RETENTION_INVALID";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_and_warning_severity_is_distinguishable() {
        let error = ConfigProblem::error(codes::PAN_RAIL_GUARD, "extra.PAN_RAIL", "refused");
        let warning = ConfigProblem::warning(codes::UNMAPPED, "extra.FOO", "no home");
        assert!(error.is_error());
        assert!(!warning.is_error());
        assert_eq!(error.severity.to_string(), "error");
        assert_eq!(warning.severity.to_string(), "warning");
        assert!(has_errors(&[error, warning]));
    }

    #[test]
    fn display_carries_code_path_and_message() {
        let problem = ConfigProblem::error(
            codes::PORT_COLLISION,
            "services.admin.port",
            "port 4101 is claimed twice",
        );
        assert_eq!(
            problem.to_string(),
            "error [PORT_COLLISION] services.admin.port: port 4101 is claimed twice"
        );
    }

    #[test]
    fn codes_are_sorted_and_deduplicated() {
        let problems = vec![
            ConfigProblem::warning(codes::UNMAPPED, "extra.A", "a"),
            ConfigProblem::error(codes::PAN_RAIL_GUARD, "extra.PAN", "b"),
            ConfigProblem::warning(codes::UNMAPPED, "extra.B", "c"),
        ];
        assert_eq!(
            codes_of(&problems),
            vec![codes::PAN_RAIL_GUARD, codes::UNMAPPED]
        );
    }
}
