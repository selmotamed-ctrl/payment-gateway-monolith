//! Validation: the cross-field rules of `deploy/lib/configSchema.ts` plus the new rules of
//! chapter 7 §7.
//!
//! The TypeScript engine returned a flat `string[]`; here every finding carries a stable code and
//! a dotted TOML path so `pgctl config validate` and CI can act on it. Messages never contain a
//! secret value: the model only holds references, and the importer reports secret *names* only.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::net::IpAddr;

use ipnet::IpNet;

use crate::model::{
    DatabaseMode, DatabaseTlsMode, Environment, Host, PgctlConfig, Role, S3Mode, SmtpSecurity,
    TlsMode,
};
use crate::ports;
use crate::problem::{codes, ConfigProblem};

/// The placeholder markers of `weakSecretReason` (port verbatim).
const PLACEHOLDER_MARKERS: &[&str] = &[
    "change-me",
    "changeme",
    "change_me",
    "replace-me",
    "replaceme",
    "replace_me",
    "your-",
    "your_",
    "example",
    "placeholder",
    "password",
    "passwd",
    "admin",
    "default",
    "secret123",
    "xxxx",
];

/// Roles whose passwords are referenced by the model. Exposed for tooling and tests; every path
/// here must be validated as `secret:<name>`.
pub const SECRET_FIELDS: &[&str] = &[
    "database.owner_password",
    "database.app_password",
    "database.worker_password",
    "database.replication_password",
    "database.url",
    "audit_database.password",
    "log_database.password",
    "redis.password",
    "communication.smtp.password",
    "communication.sms.webhook_secret",
    "communication.google.client_secret",
    "services.core.kms_master_key",
    "services.core.kms_master_key_hex",
    "services.core.kms_keys_json",
    "services.core.session_signing_ed25519_seed",
    "object_storage.kek",
    "object_storage.live_kek",
    "object_storage.sandbox_kek",
    "backup.access_key",
    "backup.secret_key",
    "backup.encryption_key",
    "services.fake_rails.admin_password",
    "services.fake_rails.jwt_secret",
    "services.fake_rails.seeder_token",
    "services.fake_rails.control_token",
    "services.fake_rails.database_password",
    "services.fake_rails.database_url",
    "services.fake_rails.provider_api_key",
    "services.fake_rails.provider_api_secret",
    "services.fake_rails.webhook_rsa_private_key",
    "observability.grafana.admin_password",
    "observability.postgres_exporter.data_source",
    "admin_bootstrap.password",
    "admin_bootstrap.dev_password",
    "uat_studio.basic_auth_password",
    "uat_studio.data_lab_password",
    "uat_studio.operator_password",
    "uat_studio.verifier_password",
    "uat_studio.case_b_owner_password",
    "storage.patroni.superuser_password",
    "storage.patroni.restapi_password",
    "storage.redis.core_password",
    "storage.redis.worker_password",
    "storage.redis.backup_password",
    "storage.audit.owner_password",
    "storage.audit.writer_password",
    "storage.log.owner_password",
    "storage.log.writer_password",
    "state_backup.passphrase",
    "state_backup.gdrive.service_account_json",
    "state_backup.gdrive.oauth_client_secret",
    "state_backup.gdrive.oauth_refresh_token",
];

/// True when a value is a reference into the encrypted store (`secret:<name>`).
#[must_use]
pub fn is_secret_reference(value: &str) -> bool {
    value.strip_prefix("secret:").is_some_and(|name| {
        !name.is_empty()
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.')
    })
}

/// Luhn mod-10 check for a digit string.
#[must_use]
pub fn luhn_valid(digits: &str) -> bool {
    if digits.is_empty() {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for byte in digits.bytes().rev() {
        if !byte.is_ascii_digit() {
            return false;
        }
        let mut digit = u32::from(byte - b'0');
        if double {
            digit *= 2;
            if digit > 9 {
                digit -= 9;
            }
        }
        sum += digit;
        double = !double;
    }
    sum.is_multiple_of(10)
}

/// True when the text contains a standalone Luhn-valid 13-19 digit run (card PAN shape).
/// Port of `looksLikeCardPan`, but without the regex crate: the boundary rule (`[\w-]`) is
/// implemented by hand and an underscore is treated like `\w`.
#[must_use]
pub fn looks_like_card_pan(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let boundary = |ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
    let mut index = 0usize;
    while index < chars.len() {
        if !chars[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        if index > 0 && !boundary(chars[index - 1]) {
            index += 1;
            continue;
        }
        let start = index;
        let mut digits = String::new();
        let mut cursor = index;
        while cursor < chars.len() {
            let ch = chars[cursor];
            if ch.is_ascii_digit() {
                digits.push(ch);
                cursor += 1;
            } else if (ch == ' ' || ch == '-')
                && cursor + 1 < chars.len()
                && chars[cursor + 1].is_ascii_digit()
            {
                cursor += 1;
            } else {
                break;
            }
        }
        let ends_cleanly = cursor >= chars.len() || boundary(chars[cursor]);
        if ends_cleanly && (13..=19).contains(&digits.len()) && luhn_valid(&digits) {
            return true;
        }
        index = cursor.max(start + 1);
    }
    false
}

/// Port of the TS `PAN_KEY` guard: a key that names card data is refused outright.
#[must_use]
pub fn is_pan_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    let segments: Vec<&str> = upper.split('_').collect();
    const NAMES: &[&str] = &[
        "PAN",
        "CVV",
        "CVV2",
        "CVC",
        "CVC2",
        "CARD_NUMBER",
        "CARD_NO",
        "PAN_RAIL",
        "PAN_RAILS",
        "CARD_RAIL",
        "CARD_RAILS",
    ];
    NAMES.iter().any(|name| {
        let parts: Vec<&str> = name.split('_').collect();
        segments
            .windows(parts.len())
            .any(|window| window == parts.as_slice())
    })
}

/// Port of `panRailGuardProblems`: deploy configuration must never carry PAN rails or card data
/// (the gateway is out of PCI cardholder-data scope; `docs/pci-scope.md`).
#[must_use]
pub fn pan_rail_guard(values: &BTreeMap<String, String>) -> Vec<ConfigProblem> {
    let mut problems = Vec::new();
    for (key, value) in values {
        if is_pan_key(key) {
            problems.push(ConfigProblem::error(
                codes::PAN_RAIL_GUARD,
                format!("extra.{key}"),
                format!(
                    "{key} is refused: card PAN/CVV rails are out of PCI scope (docs/pci-scope.md)"
                ),
            ));
        } else if looks_like_card_pan(value) {
            problems.push(ConfigProblem::error(
                codes::PAN_RAIL_GUARD,
                format!("extra.{key}"),
                format!("{key} holds card-PAN-shaped data (Luhn-valid 13-19 digits); refused"),
            ));
        }
    }
    problems
}

/// Port of `weakSecretReason`: `Some(reason)` when a secret looks like a placeholder or has low
/// entropy. Used by the importer, where literal values still exist.
#[must_use]
pub fn weak_secret_reason(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    if let Some(marker) = PLACEHOLDER_MARKERS
        .iter()
        .find(|marker| lower.contains(*marker))
    {
        return Some(format!(
            "contains the placeholder/guessable word '{marker}' - replace this placeholder with a generated secret (e.g. 'openssl rand -base64 36')"
        ));
    }
    let chars: Vec<char> = value.chars().collect();
    if chars.is_empty() {
        return None;
    }
    if chars.iter().all(|ch| *ch == chars[0]) {
        return Some("is a single repeated character".to_owned());
    }
    for unit in 1..=16usize {
        if chars.len() >= unit * 2
            && chars.len().is_multiple_of(unit)
            && (0..chars.len()).all(|index| chars[index] == chars[index % unit])
        {
            return Some("is a repeated pattern".to_owned());
        }
    }
    let mut ascending = 1usize;
    let mut descending = 1usize;
    for window in chars.windows(2) {
        let delta = window[1] as i32 - window[0] as i32;
        ascending = if delta == 1 { ascending + 1 } else { 1 };
        descending = if delta == -1 { descending + 1 } else { 1 };
        if ascending >= 8 || descending >= 8 {
            return Some("contains a sequential run (e.g. 01234567 / abcdefgh)".to_owned());
        }
    }
    let distinct = chars
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    if chars.len() >= 24 && distinct < 10 {
        return Some("has too few distinct characters (low entropy)".to_owned());
    }
    if chars.len() >= 12 && distinct < 6 {
        return Some("has too few distinct characters (low entropy)".to_owned());
    }
    None
}

/// True for a comma free, whitespace free PostgreSQL identifier (`[A-Za-z0-9_]`, 1..=64).
#[must_use]
pub fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// True for an FQDN as the TS `domain` schema accepts it.
#[must_use]
pub fn is_fqdn(value: &str) -> bool {
    if value.len() < 3 || value.len() > 253 || !value.contains('.') {
        return false;
    }
    value.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphanumeric())
            && label
                .chars()
                .last()
                .is_some_and(|ch| ch.is_ascii_alphanumeric())
            && label
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    })
}

/// True for a CIDR that `ipnet` accepts (IPv4 or IPv6).
#[must_use]
pub fn is_cidr(value: &str) -> bool {
    value.parse::<IpNet>().is_ok()
}

/// True when an `http://` origin points at loopback (`localhost`, `127.0.0.0/8`, `::1`).
#[must_use]
pub fn is_loopback_http_origin(value: &str) -> bool {
    let trimmed = value.trim();
    if !trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
    {
        return false;
    }
    let rest = &trimmed[7..];
    let host = if let Some(after_open) = rest.strip_prefix('[') {
        after_open.split(']').next().unwrap_or_default()
    } else {
        rest.split(['/', ':']).next().unwrap_or_default()
    };
    let host = host.trim().to_ascii_lowercase();
    host == "localhost" || host == "::1" || host == "127.0.0.1" || host.starts_with("127.")
}

/// True when a CIDR is too broad for a production Fake Rails tester allowlist.
fn cidr_is_broad_for_production(net: IpNet) -> bool {
    match net {
        IpNet::V4(v4) => v4.prefix_len() < 24,
        IpNet::V6(v6) => v6.prefix_len() < 64,
    }
}

/// True for `http(s)://host[:port]` with no path, query, fragment or userinfo.
#[must_use]
pub fn is_http_origin(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.is_empty()
        && !rest.contains('/')
        && !rest.contains('@')
        && !rest.contains('?')
        && !rest.contains('#')
        && rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':' | '[' | ']'))
}

/// True for an absolute `https://` URL with a host and no whitespace.
#[must_use]
pub fn is_https_url(value: &str) -> bool {
    value.starts_with("https://") && is_http_url(value)
}

/// True for an absolute `http(s)://` URL with a host and no whitespace; a path is allowed.
#[must_use]
pub fn is_http_url(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    !host.is_empty() && !value.chars().any(char::is_whitespace)
}

/// True for a normalized absolute POSIX path using the TS `SAFE_ABS_PATH` alphabet.
#[must_use]
pub fn is_safe_abs_path(value: &str) -> bool {
    if !value.starts_with('/') || value.len() > 300 {
        return false;
    }
    if value.split('/').any(|part| part == "..") {
        return false;
    }
    if value.contains("//") {
        return false;
    }
    value.chars().all(|ch| {
        ch == '/' || ch == '.' || ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '@' | '-')
    })
}

/// True for a cron field set the TS `cronExpr` schema accepts (charset and length only; the
/// scheduler validates the real syntax at run time).
#[must_use]
pub fn is_cron_like(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 120
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '*' | '/' | ',' | '@' | ' ' | '-'))
}

/// True for a unix account name the TS `unixUser` schema accepts.
#[must_use]
pub fn is_unix_user(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    value.len() <= 64 && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

/// True for a 64-character hexadecimal SHA-256.
#[must_use]
pub fn is_hex_sha256(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

/// True for a dotted `x.y.z` release tag (Bun, WAL-G).
#[must_use]
pub fn is_semver_triplet(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

/// True for a Barman release (`x.y` or `x.y.z`).
#[must_use]
pub fn is_barman_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    (parts.len() == 2 || parts.len() == 3)
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

/// True for a Redis `maxmemory` value such as `4gb` (TS `/^\d+[kmgt]?b$/i`).
#[must_use]
pub fn is_redis_memory(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let Some(digits) = lower.strip_suffix('b') else {
        return false;
    };
    let digits = digits
        .strip_suffix('k')
        .or_else(|| digits.strip_suffix('m'))
        .or_else(|| digits.strip_suffix('g'))
        .or_else(|| digits.strip_suffix('t'))
        .unwrap_or(digits);
    !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
}

/// True for a Prometheus duration such as `15d`, `6h`, `1y` or `500ms` (TSDB retention syntax).
#[must_use]
pub fn is_prometheus_duration(value: &str) -> bool {
    let value = value.trim();
    if value.len() < 2 || value.len() > 12 {
        return false;
    }
    let (number, unit) = if let Some(number) = value.strip_suffix("ms") {
        (number, "ms")
    } else if let Some(number) = value.strip_suffix('s') {
        (number, "s")
    } else if let Some(number) = value.strip_suffix('m') {
        (number, "m")
    } else if let Some(number) = value.strip_suffix('h') {
        (number, "h")
    } else if let Some(number) = value.strip_suffix('d') {
        (number, "d")
    } else if let Some(number) = value.strip_suffix('w') {
        (number, "w")
    } else if let Some(number) = value.strip_suffix('y') {
        (number, "y")
    } else {
        return false;
    };
    !number.is_empty()
        && number.chars().all(|ch| ch.is_ascii_digit())
        && number.parse::<u64>().is_ok_and(|amount| amount > 0)
        && matches!(unit, "ms" | "s" | "m" | "h" | "d" | "w" | "y")
}

/// True for a Prometheus alert name (`[A-Za-z_][A-Za-z0-9_]*`).
#[must_use]
pub fn is_prometheus_alert_name(value: &str) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && value.len() <= 128
        && characters.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// True for a command name or path using the TS `binName` alphabet.
#[must_use]
pub fn is_bin_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 300
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '@' | '/' | '-'))
}

/// True for a host/target using the TS `hostLike` alphabet.
#[must_use]
pub fn is_host_like(value: &str) -> bool {
    value.len() <= 253
        && value.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(
                    ch,
                    '.' | '_' | ':' | '@' | '/' | '~' | ',' | '[' | ']' | ' ' | '-'
                )
        })
}

/// True for a plain e-mail address (the TS `z.email()` subset that matters here: one `@`, a dot in
/// the domain, no whitespace). Not a full RFC parser.
#[must_use]
pub fn is_email_address(value: &str) -> bool {
    if value.chars().any(char::is_whitespace) || value.len() > 320 {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.contains('.') && !domain.contains('@')
}

/// True for an absolute `http://` or `https://` URL (used by `SMS_WEBHOOK_URL`/`GOOGLE_REDIRECT_URI`).
#[must_use]
pub fn is_http_or_https_url(value: &str) -> bool {
    (value.starts_with("http://") || value.starts_with("https://"))
        && !value.chars().any(char::is_whitespace)
}

/// True for a `postgresql://` or `postgres://` URL with a host.
#[must_use]
pub fn is_postgres_url(value: &str) -> bool {
    let rest = value
        .strip_prefix("postgresql://")
        .or_else(|| value.strip_prefix("postgres://"));
    match rest {
        Some(rest) => {
            let authority = rest.split('/').next().unwrap_or_default();
            let host_port = authority.rsplit('@').next().unwrap_or(authority);
            !host_port.is_empty() && !value.chars().any(char::is_whitespace)
        }
        None => false,
    }
}

/// True for a MinIO data directory that is not a system path (TS `BACKUP_MINIO_DATA_DIR`).
#[must_use]
pub fn is_dedicated_data_dir(value: &str) -> bool {
    if !is_safe_abs_path(value) {
        return false;
    }
    if value == "/var/lib/minio" || value.starts_with("/var/lib/minio/") {
        return true;
    }
    const SYSTEM: &[&str] = &[
        "/etc", "/usr", "/bin", "/sbin", "/boot", "/dev", "/proc", "/sys", "/var", "/var/lib",
        "/var/log", "/home", "/root",
    ];
    !SYSTEM
        .iter()
        .any(|prefix| value == *prefix || value.starts_with(&format!("{prefix}/")))
}

/// True for a path under the dedicated object-storage vault (TS `objectStorageDir`).
#[must_use]
pub fn is_object_storage_dir(value: &str) -> bool {
    is_safe_abs_path(value)
        && value
            .strip_prefix("/var/lib/pg-object-storage/")
            .is_some_and(|rest| !rest.is_empty())
}

/// True for an optional absolute file path (TS `optionalSafeFile`: empty or a safe absolute path).
#[must_use]
pub fn is_optional_safe_file(value: &str) -> bool {
    value.is_empty() || is_safe_abs_path(value)
}

/// True for a plausible IANA timezone identifier (`Africa/Tripoli`, `UTC`, `Etc/GMT+2`).
#[must_use]
pub fn is_timezone_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '+' | '-' | '.'))
}

/// True for a 3-character currency code (the TS schema trims and checks the length only).
#[must_use]
pub fn is_currency_code(value: &str) -> bool {
    value.trim().chars().count() == 3
}

/// Validate a whole document.
///
/// Port of `deploy/lib/configSchema.ts:validateDeployConfig` plus the new rules of chapter 7 §7.
/// Deterministic: findings are sorted by code, path and message and duplicates are removed.
#[must_use]
pub fn validate(config: &PgctlConfig) -> Vec<ConfigProblem> {
    let mut problems = Vec::new();
    check_version(config, &mut problems);
    check_hosts(config, &mut problems);
    check_core_runtime(config, &mut problems);
    check_database(config, &mut problems);
    check_audit_and_log(config, &mut problems);
    check_ports(config, &mut problems);
    check_production_guards(config, &mut problems);
    check_communication(config, &mut problems);
    check_tls(config, &mut problems);
    check_network(config, &mut problems);
    check_object_storage(config, &mut problems);
    check_shared_storage(config, &mut problems);
    check_backup(config, &mut problems);
    check_sandbox_and_seed(config, &mut problems);
    check_services(config, &mut problems);
    check_admin_exposure(config, &mut problems);
    check_observability(config, &mut problems);
    check_auxiliary_tiers(config, &mut problems);
    check_state_backup(config, &mut problems);
    check_secret_references(config, &mut problems);
    check_watch_and_ssh(config, &mut problems);
    problems.extend(audit_topology(config));
    problems.extend(pan_rail_guard(&config.extra));
    problems.extend(crate::policy::validate_provider_policy(config));
    problems.sort_by(|left, right| {
        (left.code, &left.path, &left.message).cmp(&(right.code, &right.path, &right.message))
    });
    problems.dedup();
    problems
}

fn check_version(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    if config.version != crate::model::CONFIG_VERSION {
        problems.push(ConfigProblem::error(
            codes::INVALID_VERSION,
            "version",
            format!(
                "must be {} (found {}); a newer pgctl is required for this document",
                crate::model::CONFIG_VERSION,
                config.version
            ),
        ));
    }
}

fn check_core_runtime(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let core = &config.services.core;
    if !is_currency_code(&core.base_currency) {
        problems.push(ConfigProblem::error(
            codes::INVALID_CURRENCY,
            "services.core.base_currency",
            "must be a 3-letter currency code such as LYD",
        ));
    }
    if !is_timezone_identifier(&core.gateway_timezone) {
        problems.push(ConfigProblem::error(
            codes::INVALID_TIMEZONE,
            "services.core.gateway_timezone",
            "must be an IANA timezone identifier such as Africa/Tripoli",
        ));
    }
    if !(1..=256).contains(&core.storage_shard_count) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.core.storage_shard_count",
            "must be between 1 and 256",
        ));
    }
    if core.read_replica_max_lag_ms > 600_000 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.core.read_replica_max_lag_ms",
            "must be between 0 and 600000 ms",
        ));
    }
    if !is_safe_abs_path(&core.remote_dir) {
        problems.push(ConfigProblem::error(
            codes::PATH_INVALID,
            "services.core.remote_dir",
            "must be a normalized absolute path",
        ));
    }
    if !core.kyb_clamd_address.is_empty() {
        let address = &core.kyb_clamd_address;
        let is_socket = address
            .strip_prefix("unix:")
            .unwrap_or(address)
            .starts_with('/')
            && is_safe_abs_path(address.strip_prefix("unix:").unwrap_or(address));
        let host_port = address.rsplit_once(':').is_some_and(|(host, port)| {
            !host.is_empty()
                && !port.is_empty()
                && port.len() <= 5
                && port.chars().all(|ch| ch.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
                && host.chars().all(|ch| {
                    ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':' | '[' | ']')
                })
        });
        if !is_socket && !host_port {
            problems.push(ConfigProblem::error(
                codes::INVALID_CLAMD_ADDRESS,
                "services.core.kyb_clamd_address",
                "must be an absolute Unix socket path or host:port",
            ));
        }
    }
    if !(0..=3_650).contains(&core.kyb_rescan_days) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.core.kyb_rescan_days",
            "must be between 0 and 3650 days",
        ));
    }
    if !(1..=100).contains(&config.deployment.rolling_batch_size) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "deployment.rolling_batch_size",
            "must be between 1 and 100 nodes",
        ));
    }
    if !is_semver_triplet(&config.deployment.bun_version) {
        problems.push(ConfigProblem::error(
            codes::INVALID_VERSION_TAG,
            "deployment.bun_version",
            "must be a release such as 1.4.4",
        ));
    }
    if let Some(sha) = &config.deployment.bun_sha256 {
        if !sha.is_empty() && !is_hex_sha256(sha) {
            problems.push(ConfigProblem::error(
                codes::INVALID_VERSION_TAG,
                "deployment.bun_sha256",
                "must be a 64-hex-character SHA-256 of bun-linux-x64.zip",
            ));
        }
    }
    if core.session_signing_v2_enabled
        && core
            .session_signing_ed25519_seed
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        problems.push(ConfigProblem::error(
            codes::SECRET_REFERENCE_INVALID,
            "services.core.session_signing_ed25519_seed",
            "SESSION_SIGNING_V2_ENABLED=true requires the Ed25519 seed (secret:<name>)",
        ));
    }
    if let Some(key_id) = core.session_signing_key_id.as_deref() {
        if !is_key_id(key_id) {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "services.core.session_signing_key_id",
                "must be 1-64 characters of letters, digits, '.', '_' or '-'",
            ));
        }
    }
    if !(1..=366 * 24 * 60 * 60).contains(&core.session_refresh_ttl_seconds) {
        problems.push(ConfigProblem::error(
            codes::INVALID_ENV_VALUE,
            "services.core.session_refresh_ttl_seconds",
            "must be a positive number of seconds (at most 366 days)",
        ));
    }
    for (key_id, version) in &core.vault_v2_active_versions {
        if !is_key_id(key_id) || *version == 0 {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "services.core.vault_v2_active_versions",
                format!("'{key_id}' must map to a key id with a positive version"),
            ));
        }
    }
    if core.vault_v2_write_enabled && core.vault_v2_active_versions.is_empty() {
        problems.push(ConfigProblem::warning(
            codes::INVALID_ENV_VALUE,
            "services.core.vault_v2_active_versions",
            "VAULT_V2_WRITE_ENABLED is on but no active version is configured; writes fail closed until one is set",
        ));
    }
}

/// A Vault/session key identifier (the crypto crates accept the same alphabet).
fn is_key_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn check_hosts(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    if config.hosts.is_empty() {
        problems.push(ConfigProblem::error(
            codes::NO_HOSTS,
            "hosts",
            "at least one host is required",
        ));
        return;
    }
    let mut names = std::collections::BTreeSet::new();
    for (index, host) in config.hosts.iter().enumerate() {
        let path = format!("hosts[{index}]");
        if host.name.is_empty()
            || !host
                .name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
        {
            problems.push(ConfigProblem::error(
                codes::INVALID_HOST_ADDRESS,
                format!("{path}.name"),
                "must be a non-empty node id using [A-Za-z0-9_.-]",
            ));
        } else if !names.insert(host.name.clone()) {
            problems.push(ConfigProblem::error(
                codes::DUPLICATE_HOST,
                format!("{path}.name"),
                format!("host name '{}' is used more than once", host.name),
            ));
        }
        check_host_address(host, &path, problems);
        if host.ssh_port == 0 {
            problems.push(ConfigProblem::error(
                codes::INVALID_SERVICE_PORT,
                format!("{path}.ssh_port"),
                "SSH port must be 1..65535",
            ));
        }
        if !is_unix_user(&host.ssh_user) {
            problems.push(ConfigProblem::error(
                codes::INVALID_SSH_USER,
                format!("{path}.ssh_user"),
                "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
            ));
        }
        if host.roles.is_empty() {
            problems.push(ConfigProblem::error(
                codes::NO_ROLES,
                format!("{path}.roles"),
                "a host must carry at least one role",
            ));
        }
        for (field, value) in [
            ("private_ip", &host.private_ip),
            ("public_ip", &host.public_ip),
        ] {
            if !value.is_empty() && value.parse::<IpAddr>().is_err() {
                problems.push(ConfigProblem::error(
                    codes::INVALID_IP,
                    format!("{path}.{field}"),
                    format!("'{value}' must be an IPv4 or IPv6 address"),
                ));
            }
        }
        if let Some(port) = host.service_port {
            if port == 0 {
                problems.push(ConfigProblem::error(
                    codes::INVALID_SERVICE_PORT,
                    format!("{path}.service_port"),
                    "service port must be 1..65535",
                ));
            }
        }
    }
}

fn check_host_address(host: &Host, path: &str, problems: &mut Vec<ConfigProblem>) {
    if host.address.is_empty() {
        problems.push(ConfigProblem::error(
            codes::INVALID_HOST_ADDRESS,
            format!("{path}.address"),
            "SSH address is required",
        ));
        return;
    }
    let valid = host.address.parse::<IpAddr>().is_ok()
        || (host.address.len() <= 253
            && !host.address.chars().any(char::is_whitespace)
            && host
                .address
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':' | '_')));
    if !valid {
        problems.push(ConfigProblem::error(
            codes::INVALID_HOST_ADDRESS,
            format!("{path}.address"),
            "must be an IP address or a DNS name without whitespace",
        ));
    }
}

fn check_database(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let database = &config.database;
    if !is_identifier(&database.name) {
        problems.push(ConfigProblem::error(
            codes::INVALID_DATABASE_NAME,
            "database.name",
            "must be a PostgreSQL identifier ([A-Za-z0-9_], at most 64 characters)",
        ));
    }
    for (field, role) in [
        ("owner_role", &database.owner_role),
        ("app_role", &database.app_role),
        ("replication_role", &database.replication_role),
    ] {
        if !is_identifier(role) {
            problems.push(ConfigProblem::error(
                codes::INVALID_DATABASE_NAME,
                format!("database.{field}"),
                "must be a PostgreSQL identifier ([A-Za-z0-9_], at most 64 characters)",
            ));
        } else if role.to_ascii_lowercase().starts_with("pg_") {
            problems.push(ConfigProblem::error(
                codes::RESERVED_ROLE_NAME,
                format!("database.{field}"),
                "must not start with pg_ (role names with that prefix are reserved by PostgreSQL)",
            ));
        }
    }
    if database.owner_role.eq_ignore_ascii_case("postgres") {
        problems.push(ConfigProblem::error(
            codes::RESERVED_ROLE_NAME,
            "database.owner_role",
            "must not be 'postgres': that is the cluster superuser",
        ));
    }
    if !is_unix_user(&database.pg_ssh_user) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SSH_USER,
            "database.pg_ssh_user",
            "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
        ));
    }
    if database.pg_ssh_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "database.pg_ssh_port",
            "SSH port must be 1..65535",
        ));
    }
    if !(1..=2).contains(&database.pg_version.len())
        || !database.pg_version.chars().all(|ch| ch.is_ascii_digit())
    {
        problems.push(ConfigProblem::error(
            codes::INVALID_VERSION_TAG,
            "database.pg_version",
            "must be a PostgreSQL major version such as 18",
        ));
    }
    if !(1..=10_000).contains(&database.pgbouncer_default_pool_size) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "database.pgbouncer_default_pool_size",
            "must be between 1 and 10000",
        ));
    }
    if !(1..=100_000).contains(&database.pgbouncer_max_client_conn) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "database.pgbouncer_max_client_conn",
            "must be between 1 and 100000",
        ));
    }
    if !(0..=10_000).contains(&database.pgbouncer_max_prepared_statements) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "database.pgbouncer_max_prepared_statements",
            "must be between 0 and 10000",
        ));
    }
    if let Some(value) = &database.pg_ram_gb {
        if !(1..=4_096).contains(value) {
            problems.push(ConfigProblem::error(
                codes::INVALID_SERVICE_PORT,
                "database.pg_ram_gb",
                "must be between 1 and 4096 GB",
            ));
        }
    }
    for (field, value) in [
        ("database.pg_data_dir", database.pg_data_dir.as_ref()),
        (
            "database.pg_audit_data_dir",
            database.pg_audit_data_dir.as_ref(),
        ),
    ] {
        if let Some(value) = value {
            if !is_optional_safe_file(value) {
                problems.push(ConfigProblem::error(
                    codes::PATH_INVALID,
                    field,
                    "must be empty or a normalized absolute path",
                ));
            }
        }
    }
    if let Some(value) = &database.leader_election_url {
        if !is_secret_reference(value) && !is_postgres_url(value) {
            problems.push(ConfigProblem::error(
                codes::INVALID_URL,
                "database.leader_election_url",
                "must be a postgresql:// URL or a secret:<name> reference",
            ));
        }
    }
    if database.app_password.is_some() {
        let app = database.app_role.to_ascii_lowercase();
        if matches!(
            app.as_str(),
            "postgres" | "pgw_app" | "pgw_ledger_maintenance"
        ) {
            problems.push(ConfigProblem::error(
                codes::APP_ROLE_INVALID,
                "database.app_role",
                format!(
                    "'{}' is already a privileged or group role; choose a dedicated LOGIN role",
                    database.app_role
                ),
            ));
        }
        if database.app_role == database.owner_role {
            problems.push(ConfigProblem::error(
                codes::APP_ROLE_INVALID,
                "database.app_role",
                "must differ from owner_role: the application must not run as the database owner",
            ));
        }
        if database.app_role == database.replication_role {
            problems.push(ConfigProblem::error(
                codes::APP_ROLE_INVALID,
                "database.app_role",
                "must differ from replication_role",
            ));
        }
        if database.app_password == database.owner_password {
            problems.push(ConfigProblem::error(
                codes::APP_ROLE_INVALID,
                "database.app_password",
                "must differ from owner_password",
            ));
        }
    }
    if database.is_managed() {
        if database.host.is_none() {
            problems.push(ConfigProblem::error(
                codes::DATABASE_HOST_REQUIRED,
                "database.host",
                "is required when database.mode = 'managed'",
            ));
        }
        if database.effective_tls_mode() == DatabaseTlsMode::Off {
            problems.push(ConfigProblem::error(
                codes::STORAGE_TLS_REQUIRED,
                "database.tls",
                "a managed cluster is hostssl-only; use database.tls = true (tls_mode = 'managed') or tls_mode = 'external' with operator TLS",
            ));
        }
    } else if database.host.is_none() && database.url.is_none() {
        problems.push(ConfigProblem::warning(
            codes::DATABASE_HOST_REQUIRED,
            "database.host",
            "neither host nor url is set; the runtime cannot reach an external database",
        ));
    }
    if database.mode == DatabaseMode::External
        && database.pgbouncer
        && database.effective_tls_mode() == DatabaseTlsMode::Off
    {
        problems.push(ConfigProblem::warning(
            codes::STORAGE_TLS_REQUIRED,
            "database.tls",
            "PgBouncer is configured without TLS; production requires encrypted database traffic",
        ));
    }
    check_database_tls(config, problems);
}

fn check_database_tls(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let database = &config.database;
    const SSL_MODES: [&str; 6] = [
        "disable",
        "allow",
        "prefer",
        "require",
        "verify-ca",
        "verify-full",
    ];
    if let Some(value) = database.sslmode.as_deref() {
        if !SSL_MODES.contains(&value.trim()) {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "database.sslmode",
                "must be one of disable, allow, prefer, require, verify-ca, verify-full",
            ));
        }
    }
    for (field, value) in [
        ("database.ca_cert", database.ca_cert.as_ref()),
        ("database.client_cert", database.client_cert.as_ref()),
        ("database.client_key", database.client_key.as_ref()),
    ] {
        if let Some(value) = value {
            if !is_optional_safe_file(value) {
                problems.push(ConfigProblem::error(
                    codes::PATH_INVALID,
                    field,
                    "must be an absolute path on the connecting hosts (operator-managed TLS material)",
                ));
            }
        }
    }
    if database.client_cert.is_some() != database.client_key.is_some() {
        problems.push(ConfigProblem::error(
            codes::STORAGE_TLS_REQUIRED,
            "database.client_key",
            "database.client_cert and database.client_key must be set together",
        ));
    }
    if database.is_managed() && database.effective_tls_mode() == DatabaseTlsMode::External {
        problems.push(ConfigProblem::error(
            codes::STORAGE_TLS_REQUIRED,
            "database.tls_mode",
            "a pgctl-managed cluster is hostssl-only with the internal CA; use tls_mode = 'managed' or database.mode = 'external'",
        ));
    }
    match database.effective_tls_mode() {
        DatabaseTlsMode::Managed => {
            if let Some(value) = database.sslmode.as_deref() {
                if value.trim() != "verify-full" {
                    problems.push(ConfigProblem::error(
                        codes::STORAGE_TLS_REQUIRED,
                        "database.sslmode",
                        "a managed cluster requires sslmode = verify-full (the internal CA and client leaf)",
                    ));
                }
            }
            if database.ca_cert.is_some()
                || database.client_cert.is_some()
                || database.client_key.is_some()
            {
                problems.push(ConfigProblem::warning(
                    codes::STORAGE_TLS_REQUIRED,
                    "database.ca_cert",
                    "operator certificate paths are ignored in tls_mode = 'managed'; use tls_mode = 'external' for an operator-managed PKI",
                ));
            }
        }
        DatabaseTlsMode::External => {
            let sslmode = database.effective_sslmode();
            if sslmode == "verify-ca"
                && database
                    .ca_cert
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(str::is_empty)
            {
                problems.push(ConfigProblem::error(
                    codes::STORAGE_TLS_REQUIRED,
                    "database.ca_cert",
                    "is required when database.sslmode = verify-ca",
                ));
            }
            if config.is_production() && !matches!(sslmode, "verify-full" | "verify-ca") {
                problems.push(ConfigProblem::error(
                    codes::STORAGE_TLS_REQUIRED,
                    "database.sslmode",
                    "production external TLS must verify the server: verify-full (with database.ca_cert or the host root store) or verify-ca with database.ca_cert",
                ));
            }
        }
        DatabaseTlsMode::Off => {
            if database.ca_cert.is_some()
                || database.client_cert.is_some()
                || database.client_key.is_some()
            {
                problems.push(ConfigProblem::error(
                    codes::STORAGE_TLS_REQUIRED,
                    "database.ca_cert",
                    "operator certificate paths require database.tls_mode = 'external'",
                ));
            }
            if let Some(value) = database.sslmode.as_deref() {
                if matches!(value.trim(), "require" | "verify-ca" | "verify-full") {
                    problems.push(ConfigProblem::error(
                        codes::STORAGE_TLS_REQUIRED,
                        "database.sslmode",
                        format!("'{value}' conflicts with database.tls_mode = 'off'"),
                    ));
                }
            }
            if config.is_production() {
                problems.push(ConfigProblem::warning(
                    codes::STORAGE_TLS_REQUIRED,
                    "database.tls_mode",
                    "production database traffic is plaintext; use tls_mode = 'external' with verify-full when the database is not on a trusted loopback",
                ));
            }
        }
    }
}

fn check_audit_and_log(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let audit = &config.audit_database;
    if !is_identifier(&audit.name) {
        problems.push(ConfigProblem::error(
            codes::INVALID_DATABASE_NAME,
            "audit_database.name",
            "must be a PostgreSQL identifier ([A-Za-z0-9_], at most 64 characters)",
        ));
    }
    if !is_identifier(&audit.user) || audit.user.to_ascii_lowercase().starts_with("pg_") {
        problems.push(ConfigProblem::error(
            codes::RESERVED_ROLE_NAME,
            "audit_database.user",
            "must be a PostgreSQL identifier that does not start with pg_",
        ));
    }
    if !is_unix_user(&audit.ssh_user) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SSH_USER,
            "audit_database.ssh_user",
            "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
        ));
    }
    if audit.ssh_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "audit_database.ssh_port",
            "SSH port must be 1..65535",
        ));
    }
    let log = &config.log_database;
    if !is_identifier(&log.name) {
        problems.push(ConfigProblem::error(
            codes::INVALID_DATABASE_NAME,
            "log_database.name",
            "must be a PostgreSQL identifier ([A-Za-z0-9_], at most 64 characters)",
        ));
    }
    if !is_identifier(&log.user) || log.user.to_ascii_lowercase().starts_with("pg_") {
        problems.push(ConfigProblem::error(
            codes::RESERVED_ROLE_NAME,
            "log_database.user",
            "must be a PostgreSQL identifier that does not start with pg_",
        ));
    }
    if !is_unix_user(&log.ssh_user) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SSH_USER,
            "log_database.ssh_user",
            "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
        ));
    }
    if log.ssh_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "log_database.ssh_port",
            "SSH port must be 1..65535",
        ));
    }
    if !(1..=120).contains(&log.retention_months) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "log_database.retention_months",
            "must be between 1 and 120 months",
        ));
    }
}

fn check_ports(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let listeners = config.backend_listeners();
    let mut by_port: BTreeMap<u16, Vec<&str>> = BTreeMap::new();
    for (port, path) in &listeners {
        if *port == 0 {
            problems.push(ConfigProblem::error(
                codes::INVALID_SERVICE_PORT,
                path.clone(),
                "port must be 1..65535",
            ));
            continue;
        }
        by_port.entry(*port).or_default().push(path);
    }
    for (port, paths) in by_port {
        if paths.len() > 1 {
            problems.push(ConfigProblem::error(
                codes::PORT_COLLISION,
                paths[1],
                format!(
                    "port {port} is claimed by both {} and {}",
                    paths[0], paths[1]
                ),
            ));
        }
    }
    if config.services.core.enabled
        && config.services.core.sandbox_port == config.services.core.port
    {
        problems.push(ConfigProblem::error(
            codes::PORT_COLLISION,
            "services.core.sandbox_port",
            "must differ from services.core.port",
        ));
    }
    if config.services.edges.admin.nginx_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.edges.admin.nginx_port",
            "port must be 1..65535",
        ));
    }
    // Distinct listeners within a portal; the two public portals may share 80/443 because
    // `server_name` tells them apart.
    for (role, edge) in [
        ("merchant", &config.services.edges.merchant),
        ("checkout", &config.services.edges.checkout),
    ] {
        let mut ports: Vec<(&str, u16)> = vec![
            ("http_port", edge.http_port),
            ("nginx_port", edge.nginx_port),
        ];
        if let Some(lan) = edge.lan_port {
            if lan > 0 {
                ports.push(("lan_port", lan));
            }
        }
        for (index, (name, port)) in ports.iter().enumerate() {
            if *port == 0 {
                problems.push(ConfigProblem::error(
                    codes::INVALID_SERVICE_PORT,
                    format!("services.edges.{role}.{name}"),
                    "port must be 1..65535",
                ));
            }
            for (other_name, other_port) in ports.iter().skip(index + 1) {
                if port == other_port {
                    problems.push(ConfigProblem::error(
                        codes::PORT_COLLISION,
                        format!("services.edges.{role}.{other_name}"),
                        format!(
                            "services.edges.{role}.{name} and services.edges.{role}.{other_name} must differ"
                        ),
                    ));
                }
            }
        }
        if edge.http_port == config.services.edges.admin.nginx_port {
            problems.push(ConfigProblem::error(
                codes::PORT_COLLISION,
                format!("services.edges.{role}.http_port"),
                "must differ from services.edges.admin.nginx_port",
            ));
        }
    }
    let lan_ports: Vec<(&str, u16)> = [
        (
            "services.edges.merchant.lan_port",
            config.services.edges.merchant.lan_port.unwrap_or(0),
        ),
        (
            "services.edges.checkout.lan_port",
            config.services.edges.checkout.lan_port.unwrap_or(0),
        ),
        (
            "services.edges.admin.nginx_port",
            config.services.edges.admin.nginx_port,
        ),
    ]
    .into_iter()
    .filter(|(_, port)| *port > 0)
    .collect();
    for (index, (name, port)) in lan_ports.iter().enumerate() {
        for (other_name, other_port) in lan_ports.iter().skip(index + 1) {
            if port == other_port {
                problems.push(ConfigProblem::error(
                    codes::PORT_COLLISION,
                    *name,
                    format!(
                        "{name} and {other_name} must differ (two LAN listeners on the same port)"
                    ),
                ));
            }
        }
    }
}

/// Public admin exposure: allowed without ceremony only for `development`/`test`; any other
/// environment needs `acknowledge_public_risk = true`, and every exposure is reported.
fn check_admin_exposure(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let edges = &config.services.edges;
    let admin = &edges.admin;
    if !edges.enabled || !admin.enabled {
        return;
    }
    if !admin.expose_public {
        if admin.acknowledge_public_risk {
            problems.push(ConfigProblem::warning(
                codes::ADMIN_PUBLIC_EXPOSURE,
                "services.edges.admin.acknowledge_public_risk",
                "acknowledge_public_risk is set but expose_public is false; the admin portal stays LAN-only",
            ));
        }
        return;
    }
    if !admin.is_public() {
        problems.push(ConfigProblem::error(
            codes::ADMIN_PUBLIC_HOST_REQUIRED,
            "services.edges.admin.public_host",
            "expose_public = true requires a public_host (the FQDN the admin vhost and certificate serve)",
        ));
        return;
    }
    let dev_only = matches!(
        config.deployment.environment,
        Environment::Development | Environment::Test
    );
    if !dev_only && !admin.acknowledge_public_risk {
        problems.push(ConfigProblem::error(
            codes::ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED,
            "services.edges.admin.acknowledge_public_risk",
            format!(
                "exposing the admin portal publicly in a {} deployment requires acknowledge_public_risk = true \
                 (ADMIN_ACKNOWLEDGE_PUBLIC_RISK=true); keep it LAN-only unless you accept the back-office attack surface",
                config.deployment.environment.as_str()
            ),
        ));
        return;
    }
    if admin.nginx_port == ports::ADMIN_NGINX_LAN_PORT {
        problems.push(ConfigProblem::warning(
            codes::ADMIN_PUBLIC_EXPOSURE,
            "services.edges.admin.nginx_port",
            "public admin still listens on the LAN port 8443; set nginx_port = 443 to share the public HTTPS listener",
        ));
    }
    problems.push(ConfigProblem::warning(
        codes::ADMIN_PUBLIC_EXPOSURE,
        "services.edges.admin.expose_public",
        format!(
            "the admin portal is publicly reachable at https://{} ({}); the LAN allowlist is not applied, so MFA, \
             strong passwords and server-side maker-checker are the only barriers",
            admin.public_host.as_deref().unwrap_or_default(),
            if dev_only { "development/test deployment" } else { "risk acknowledged" }
        ),
    ));
}

fn check_production_guards(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    if config.is_production() {
        if config.seed.run_synthetic {
            problems.push(ConfigProblem::error(
                codes::SEED_PRODUCTION_GUARD,
                "seed.run_synthetic",
                "the synthetic history seed is refused in a production deployment",
            ));
        }
        if config.services.object_storage.enabled && config.object_storage.allow_insecure_http {
            problems.push(ConfigProblem::error(
                codes::OBJECT_STORAGE_INSECURE_HTTP_FORBIDDEN,
                "object_storage.allow_insecure_http",
                "must be false in a production deployment",
            ));
        }
        if config.backup_active() && config.backup.allow_insecure_http {
            problems.push(ConfigProblem::error(
                codes::BACKUP_INSECURE_HTTP_FORBIDDEN,
                "backup.allow_insecure_http",
                "must be false in a production deployment; the daemon is mTLS-only",
            ));
        }
        if config.redis.enabled && !config.redis.tls {
            problems.push(ConfigProblem::error(
                codes::REDIS_TLS_REQUIRED_IN_PRODUCTION,
                "redis.tls",
                "must be true in production (chapter 7 §9: Redis/Valkey is TLS-only with ACL users)",
            ));
        }
        if config.deployment.auto_generate_missing_secrets {
            problems.push(ConfigProblem::error(
                codes::PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS,
                "deployment.auto_generate_missing_secrets",
                "AUTO_GENERATE_MISSING_SECRETS=true is strictly forbidden in production; declare all data keys and service credentials explicitly in deploy.env or secrets.age so a fresh control host can never silently mint new keys",
            ));
        }
        if config.services.core.enabled && config.services.core.kms_master_key.is_none() {
            problems.push(ConfigProblem::error(
                codes::PRODUCTION_DATA_KEY_REQUIRED,
                "services.core.kms_master_key",
                "KMS_MASTER_KEY is required in production (missing data keys cannot be auto-generated)",
            ));
        }
        if config.services.core.enabled
            && config.services.core.session_signing_v2_enabled
            && config.services.core.session_signing_ed25519_seed.is_none()
        {
            problems.push(ConfigProblem::error(
                codes::PRODUCTION_DATA_KEY_REQUIRED,
                "services.core.session_signing_ed25519_seed",
                "SESSION_SIGNING_ED25519_SEED is required in production when SESSION_SIGNING_V2_ENABLED=true",
            ));
        }
        if config.backup_active() && config.backup.encryption_key.is_none() {
            problems.push(ConfigProblem::error(
                codes::PRODUCTION_DATA_KEY_REQUIRED,
                "backup.encryption_key",
                "BACKUP_ENCRYPTION_KEY_HEX is required in production when backup is enabled",
            ));
        }
    }
}

fn check_communication(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let communication = &config.communication;
    let smtp = &communication.smtp;
    if smtp.port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "communication.smtp.port",
            "port must be 1..65535",
        ));
    }
    if !(1..=120_000).contains(&smtp.timeout_ms) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "communication.smtp.timeout_ms",
            "must be between 1 and 120000 ms",
        ));
    }
    if let Some(from) = &smtp.from_email {
        if !is_email_address(from) {
            problems.push(ConfigProblem::error(
                codes::INVALID_EMAIL,
                "communication.smtp.from_email",
                "must be an e-mail address",
            ));
        }
    }
    if let Some(reply_to) = &smtp.reply_to {
        if !is_email_address(reply_to) {
            problems.push(ConfigProblem::error(
                codes::INVALID_EMAIL,
                "communication.smtp.reply_to",
                "must be an e-mail address",
            ));
        }
    }
    if !(1..=120_000).contains(&communication.sms.timeout_ms) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "communication.sms.timeout_ms",
            "must be between 1 and 120000 ms",
        ));
    }
    if let Some(url) = &communication.sms.webhook_url {
        if !is_http_or_https_url(url) {
            problems.push(ConfigProblem::error(
                codes::INVALID_URL,
                "communication.sms.webhook_url",
                "must be an absolute http(s) URL",
            ));
        }
    }
    if let Some(uri) = &communication.google.redirect_uri {
        if !is_http_or_https_url(uri) {
            problems.push(ConfigProblem::error(
                codes::INVALID_URL,
                "communication.google.redirect_uri",
                "must be an absolute URL",
            ));
        } else if config.is_production() && !uri.starts_with("https://") {
            problems.push(ConfigProblem::error(
                codes::INVALID_URL,
                "communication.google.redirect_uri",
                "must use https:// in a production deployment",
            ));
        }
    }
    if let Some(email) = &communication.platform_alert_email {
        if !is_email_address(email) {
            problems.push(ConfigProblem::error(
                codes::INVALID_EMAIL,
                "communication.platform_alert_email",
                "must be an e-mail address",
            ));
        }
    }
    if config.is_production() && communication.smtp.allow_insecure {
        problems.push(ConfigProblem::error(
            codes::INVALID_URL,
            "communication.smtp.allow_insecure",
            "must be false in a production deployment",
        ));
    }
    if config.is_production() && communication.smtp.security == SmtpSecurity::None {
        problems.push(ConfigProblem::error(
            codes::INVALID_URL,
            "communication.smtp.security",
            "SMTP_SECURITY=NONE is forbidden in a production deployment",
        ));
    }
    if communication.email_enabled {
        if communication.smtp.host.is_none() {
            problems.push(ConfigProblem::error(
                codes::INVALID_EMAIL,
                "communication.smtp.host",
                "is required when communication.email_enabled = true",
            ));
        }
        if communication.smtp.from_email.is_none() {
            problems.push(ConfigProblem::error(
                codes::INVALID_EMAIL,
                "communication.smtp.from_email",
                "is required when communication.email_enabled = true",
            ));
        }
        if communication.smtp.user.is_some() && communication.smtp.password.is_none() {
            problems.push(ConfigProblem::error(
                codes::SECRET_REFERENCE_INVALID,
                "communication.smtp.password",
                "is required when communication.smtp.user is set",
            ));
        }
    }
    if communication.sms_enabled {
        if communication.sms.webhook_url.is_none() {
            problems.push(ConfigProblem::error(
                codes::INVALID_URL,
                "communication.sms.webhook_url",
                "is required when communication.sms_enabled = true",
            ));
        }
        if communication.sms.webhook_secret.is_none() {
            problems.push(ConfigProblem::error(
                codes::SECRET_REFERENCE_INVALID,
                "communication.sms.webhook_secret",
                "is required when communication.sms_enabled = true",
            ));
        }
    }
    if communication.google.enabled {
        if communication.google.client_id.is_none() {
            problems.push(ConfigProblem::error(
                codes::INVALID_URL,
                "communication.google.client_id",
                "is required when communication.google.enabled = true",
            ));
        }
        if communication.google.client_secret.is_none() {
            problems.push(ConfigProblem::error(
                codes::SECRET_REFERENCE_INVALID,
                "communication.google.client_secret",
                "is required when communication.google.enabled = true",
            ));
        }
        if communication.google.redirect_uri.is_none() {
            problems.push(ConfigProblem::error(
                codes::INVALID_URL,
                "communication.google.redirect_uri",
                "is required when communication.google.enabled = true",
            ));
        }
    }
}

fn check_tls(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let tls = &config.tls;
    if config.is_production() && tls.mode == TlsMode::SelfSigned {
        problems.push(ConfigProblem::error(
            codes::PRODUCTION_REQUIRES_TLS,
            "tls.mode",
            "self-signed leaves are refused in production; use certbot, custom certificates or mtls",
        ));
    }
    if tls.leaf_days == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "tls.leaf_days",
            "leaf lifetime must be at least one day",
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (index, domain) in tls.certbot_domains.iter().enumerate() {
        if !is_fqdn(domain) {
            problems.push(ConfigProblem::error(
                codes::INVALID_DOMAIN,
                format!("tls.certbot_domains[{index}]"),
                format!("'{domain}' must be a fully qualified domain name"),
            ));
        } else if !seen.insert(domain.to_ascii_lowercase()) {
            problems.push(ConfigProblem::error(
                codes::INVALID_DOMAIN,
                format!("tls.certbot_domains[{index}]"),
                format!("'{domain}' is listed more than once"),
            ));
        }
    }
    if tls.mode == TlsMode::Certbot && tls.certbot_domains.is_empty() {
        problems.push(ConfigProblem::warning(
            codes::CERT_SAN_MISMATCH,
            "tls.certbot_domains",
            "certbot mode is configured without any domain; nothing can be issued",
        ));
    }
    let mut public_hosts: Vec<(&str, Option<&String>)> = Vec::new();
    let edges = &config.services.edges;
    if edges.enabled {
        if edges.admin.enabled {
            public_hosts.push((
                "services.edges.admin.public_host",
                edges.admin.public_host.as_ref(),
            ));
        }
        if edges.merchant.enabled {
            public_hosts.push((
                "services.edges.merchant.public_host",
                edges.merchant.public_host.as_ref(),
            ));
        }
        if edges.checkout.enabled {
            public_hosts.push((
                "services.edges.checkout.public_host",
                edges.checkout.public_host.as_ref(),
            ));
        }
    }
    if config.services.fake_rails.enabled && tls.mode == TlsMode::Certbot {
        public_hosts.push((
            "services.fake_rails.public_host",
            config.services.fake_rails.public_host.as_ref(),
        ));
    }
    for (path, host) in public_hosts {
        let Some(host) = host else { continue };
        if !is_fqdn(host) {
            problems.push(ConfigProblem::error(
                codes::INVALID_DOMAIN,
                path,
                format!("'{host}' must be a fully qualified domain name"),
            ));
            continue;
        }
        if tls.mode == TlsMode::Certbot
            && !tls
                .certbot_domains
                .iter()
                .any(|domain| domain.eq_ignore_ascii_case(host))
        {
            problems.push(ConfigProblem::error(
                codes::CERT_SAN_MISMATCH,
                path,
                format!("'{host}' is not listed in tls.certbot_domains; the certificate SAN would not cover it"),
            ));
        }
    }
    if let (Some(merchant), Some(checkout)) = (
        config.services.edges.merchant.public_host.as_ref(),
        config.services.edges.checkout.public_host.as_ref(),
    ) {
        if merchant == checkout {
            problems.push(ConfigProblem::error(
                codes::INVALID_DOMAIN,
                "services.edges.checkout.public_host",
                "MERCHANT_DOMAIN and CHECKOUT_DOMAIN must differ (two public vhosts)",
            ));
        }
    }
}

fn check_network(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    for (index, cidr) in config.network.trusted_proxies.iter().enumerate() {
        if !is_cidr(cidr) {
            problems.push(ConfigProblem::error(
                codes::INVALID_CIDR,
                format!("network.trusted_proxies[{index}]"),
                format!("'{cidr}' must be a CIDR (e.g. 10.0.0.0/8, ::1/128)"),
            ));
        }
    }
    for (index, cidr) in config.network.lan_allowlist.iter().enumerate() {
        if !is_cidr(cidr) {
            problems.push(ConfigProblem::error(
                codes::INVALID_CIDR,
                format!("network.lan_allowlist[{index}]"),
                format!("'{cidr}' must be a CIDR (e.g. 10.0.0.0/8, ::1/128)"),
            ));
        }
    }
    for (index, cidr) in config.network.ssh_allowlist.iter().enumerate() {
        if !is_cidr(cidr) {
            problems.push(ConfigProblem::error(
                codes::INVALID_CIDR,
                format!("network.ssh_allowlist[{index}]"),
                format!("'{cidr}' must be a CIDR (e.g. 10.0.0.0/8, ::1/128)"),
            ));
        }
    }
    if config
        .network
        .ssh_allowlist
        .iter()
        .any(|cidr| matches!(cidr.trim(), "0.0.0.0/0" | "::/0"))
    {
        problems.push(ConfigProblem::warning(
            codes::SSH_WORLD_OPEN,
            "network.ssh_allowlist",
            "a 0.0.0.0/0 or ::/0 SSH allowlist exposes SSH to every source; prefer a bastion or a fixed admin range",
        ));
    }
    // `LAN_ALLOWED_CIDRS` gates SSH *and* the LAN-only admin/merchant/checkout vhosts,
    // Fake Rails tester and observability UIs. A `/0` there silently exposes the back office
    // without the explicit public-admin acknowledgement.
    let broad_allowlist = config
        .network
        .lan_allowlist
        .iter()
        .any(|cidr| matches!(cidr.trim(), "0.0.0.0/0" | "::/0"));
    let admin = &config.services.edges.admin;
    if broad_allowlist && !(admin.expose_public && admin.acknowledge_public_risk) {
        problems.push(ConfigProblem::error(
            codes::ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED,
            "network.lan_allowlist",
            "a 0.0.0.0/0 or ::/0 LAN allowlist exposes the admin/merchant/checkout LAN vhosts and SSH; \
             set services.edges.admin.expose_public = true with acknowledge_public_risk = true, or list the LAN ranges",
        ));
    }
    for (index, origin) in config.network.cors_origins.iter().enumerate() {
        if !is_http_origin(origin) {
            problems.push(ConfigProblem::error(
                codes::INVALID_CORS_ORIGIN,
                format!("network.cors_origins[{index}]"),
                format!("'{origin}' must be scheme://host[:port] with no path"),
            ));
        }
    }
    for (field, urls) in [
        ("network.core_back_urls", &config.network.core_back_urls),
        (
            "network.sandbox_core_back_urls",
            &config.network.sandbox_core_back_urls,
        ),
    ] {
        for (index, url) in urls.iter().enumerate() {
            if !is_https_url(url) {
                problems.push(ConfigProblem::error(
                    codes::CORE_BACK_URL_INVALID,
                    format!("{field}[{index}]"),
                    format!("'{url}' must be an absolute https:// URL"),
                ));
            }
        }
    }
}

fn check_object_storage(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let active = config.object_storage_active();
    if active {
        let hosts = config.hosts_with_role(Role::ObjectStorage);
        if hosts.is_empty() {
            problems.push(ConfigProblem::error(
                codes::OBJECT_STORAGE_HOST_REQUIRED,
                "hosts",
                "a host with role = \"object-storage\" is required when the object storage tier is enabled",
            ));
        } else if hosts.len() > 1 {
            problems.push(ConfigProblem::error(
                codes::OBJECT_STORAGE_HOST_DUPLICATE,
                "hosts",
                "exactly one host may carry role = \"object-storage\"",
            ));
        }
        if config.is_production() {
            // Production must use distinct per-plane keyrings. The legacy shared `kek` alone is
            // not accepted: every plane's core receives only its own key material.
            if config.object_storage.live_kek.is_none() {
                problems.push(ConfigProblem::error(
                    codes::OBJECT_STORAGE_KEK_REQUIRED,
                    "object_storage.live_kek",
                    "is required in production (OBJECT_STORAGE_LIVE_KEK_KEYRING): the Live vault cannot be written without its own per-plane KEK",
                ));
            }
            if config.object_storage.sandbox_kek.is_none() {
                problems.push(ConfigProblem::error(
                    codes::OBJECT_STORAGE_KEK_REQUIRED,
                    "object_storage.sandbox_kek",
                    "is required in production (OBJECT_STORAGE_SANDBOX_KEK_KEYRING): the Sandbox vault cannot be written without its own per-plane KEK",
                ));
            }
            if let (Some(live), Some(sandbox)) = (
                config.object_storage.live_kek.as_deref(),
                config.object_storage.sandbox_kek.as_deref(),
            ) {
                if live.trim().eq_ignore_ascii_case(sandbox.trim()) {
                    problems.push(ConfigProblem::error(
                        codes::OBJECT_STORAGE_KEK_SHARED,
                        "object_storage.sandbox_kek",
                        "live_kek and sandbox_kek must reference distinct secret keys in production; Live and Sandbox must not share KEK material",
                    ));
                }
            }
        }
        for required_cn in [
            "object-storage-live-client",
            "object-storage-sandbox-client",
            "object-storage-client",
        ] {
            if !config
                .object_storage
                .allowed_client_cns
                .iter()
                .any(|cn| cn == required_cn)
            {
                problems.push(ConfigProblem::error(
                    codes::OBJECT_STORAGE_CLIENT_CN_REQUIRED,
                    "object_storage.allowed_client_cns",
                    format!("must include {required_cn}"),
                ));
            }
        }
    }
    for (path, kek) in [
        ("object_storage.kek", config.object_storage.kek.as_ref()),
        (
            "object_storage.live_kek",
            config.object_storage.live_kek.as_ref(),
        ),
        (
            "object_storage.sandbox_kek",
            config.object_storage.sandbox_kek.as_ref(),
        ),
    ] {
        if let Some(kek) = kek {
            if !is_secret_reference(kek) {
                problems.push(ConfigProblem::error(
                    codes::OBJECT_STORAGE_KEK_MUST_BE_REFERENCE,
                    path,
                    "must be a reference (secret:<name>): key material never belongs in pgctl.toml",
                ));
            }
        }
    }
    let root = &config.object_storage.root;
    let under_vault = root
        .strip_prefix("/var/lib/pg-object-storage/")
        .is_some_and(|rest| !rest.is_empty());
    if !under_vault || !is_safe_abs_path(root) {
        problems.push(ConfigProblem::error(
            codes::OBJECT_STORAGE_ROOT_UNSAFE,
            "object_storage.root",
            "must be a normalized absolute path under /var/lib/pg-object-storage/ (never a system path)",
        ));
    }
    if config.object_storage.active_kek_version == 0 {
        problems.push(ConfigProblem::error(
            codes::OBJECT_STORAGE_KEK_REQUIRED,
            "object_storage.active_kek_version",
            "must be at least 1",
        ));
    }
    if !is_object_storage_dir(&config.object_storage.daemon_cert_dir) {
        problems.push(ConfigProblem::error(
            codes::OBJECT_STORAGE_ROOT_UNSAFE,
            "object_storage.daemon_cert_dir",
            "must be under /var/lib/pg-object-storage/ (not a system path)",
        ));
    }
    if !(1..=120_000).contains(&config.object_storage.daemon_timeout_ms) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "object_storage.daemon_timeout_ms",
            "must be between 1 and 120000 ms",
        ));
    }
    if !is_unix_user(&config.object_storage.ssh_user) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SSH_USER,
            "object_storage.ssh_user",
            "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
        ));
    }
    if config.object_storage.ssh_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "object_storage.ssh_port",
            "SSH port must be 1..65535",
        ));
    }
    if !(1..=365).contains(&config.object_storage.trash_retention_days) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "object_storage.trash_retention_days",
            "must be between 1 and 365 days",
        ));
    }
    if !(1..=720).contains(&config.object_storage.gc_grace_hours) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "object_storage.gc_grace_hours",
            "must be between 1 and 720 hours",
        ));
    }
}

fn check_shared_storage(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let core_hosts = config.hosts_with_role(Role::Core);
    let backup_host = config.first_host_with_role(Role::Backup);
    let first_core = core_hosts.first().copied();
    let backup_on_separate_host = config.backup_active()
        && backup_host.is_some()
        && first_core.is_some()
        && backup_host.map(|host| host.peer_address())
            != first_core.map(|host| host.peer_address());
    let multi_node = core_hosts.len() > 1;
    if (multi_node || backup_on_separate_host) && !config.object_storage_active() {
        problems.push(ConfigProblem::error(
            codes::MULTI_NODE_SHARED_STORAGE_REQUIRED,
            "hosts",
            "OBJECT_STORAGE_NODE is required when deploying multiple CORE_NODES or a separate BACKUP_NODE: \
             storing objects on individual core nodes is strictly forbidden",
        ));
    }
    if config.services.object_storage.enabled
        && !config
            .hosts
            .iter()
            .any(|host| host.has_role(Role::ObjectStorage))
    {
        problems.push(ConfigProblem::error(
            codes::OBJECT_STORAGE_HOST_REQUIRED,
            "services.object_storage.enabled",
            "the daemon needs a host with role = \"object-storage\"",
        ));
    }
}

fn check_backup(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let backup = &config.backup;
    if !is_safe_abs_path(&backup.local_repo) {
        problems.push(ConfigProblem::error(
            codes::PATH_INVALID,
            "backup.local_repo",
            "must be a normalized absolute path",
        ));
    }
    for (field, cron) in [
        ("backup.schedule.full", &backup.schedule.full),
        ("backup.schedule.incremental", &backup.schedule.incremental),
        ("backup.schedule.drill", &backup.schedule.drill),
    ] {
        if !is_cron_like(cron) {
            problems.push(ConfigProblem::error(
                codes::CRON_INVALID,
                field,
                "must be a cron expression (letters, digits and * / , - @ only)",
            ));
        }
    }
    if backup.retention.full_count == 0 {
        problems.push(ConfigProblem::error(
            codes::BACKUP_RETENTION_INVALID,
            "backup.retention.full_count",
            "at least one full backup must be retained",
        ));
    }
    if backup.retention.wal_days == 0 {
        problems.push(ConfigProblem::error(
            codes::BACKUP_RETENTION_INVALID,
            "backup.retention.wal_days",
            "at least one day of WAL must be retained",
        ));
    }
    for (field, value) in [
        ("backup.daemon_cert_dir", &backup.daemon_cert_dir),
        ("backup.catalog_path", &backup.catalog_path),
        ("backup.pgpassfile", &backup.pgpassfile),
        ("backup.scratch_dir", &backup.scratch_dir),
    ] {
        if !is_safe_abs_path(value) {
            problems.push(ConfigProblem::error(
                codes::PATH_INVALID,
                field,
                "must be a normalized absolute path",
            ));
        }
    }
    if let Some(value) = &backup.scratch_audit_dir {
        if !is_optional_safe_file(value) {
            problems.push(ConfigProblem::error(
                codes::PATH_INVALID,
                "backup.scratch_audit_dir",
                "must be empty or a normalized absolute path",
            ));
        }
    }
    let object_cert_dir = &config.object_storage.daemon_cert_dir;
    if backup.daemon_cert_dir == *object_cert_dir
        || backup
            .daemon_cert_dir
            .starts_with(&format!("{object_cert_dir}/"))
        || object_cert_dir.starts_with(&format!("{}/", backup.daemon_cert_dir))
    {
        problems.push(ConfigProblem::error(
            codes::PATH_INVALID,
            "backup.daemon_cert_dir",
            "backup.daemon_cert_dir and object_storage.daemon_cert_dir must be separate, non-nested directories",
        ));
    }
    if backup.scratch_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "backup.scratch_port",
            "port must be 1..65535",
        ));
    }
    if backup.scratch_audit_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "backup.scratch_audit_port",
            "port must be 1..65535",
        ));
    }
    if backup.scratch_port == backup.scratch_audit_port {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "backup.scratch_audit_port",
            "must differ from backup.scratch_port",
        ));
    }
    if !(1..=120_000).contains(&backup.daemon_timeout_ms) {
        problems.push(ConfigProblem::error(
            codes::BACKUP_SETTING_INVALID,
            "backup.daemon_timeout_ms",
            "must be between 1 and 120000 ms",
        ));
    }
    if !(1..=86_400).contains(&backup.alert_lag_seconds) {
        problems.push(ConfigProblem::error(
            codes::BACKUP_SETTING_INVALID,
            "backup.alert_lag_seconds",
            "must be between 1 and 86400 seconds",
        ));
    }
    if !(1..=3_600_000).contains(&backup.scheduler_tick_ms) {
        problems.push(ConfigProblem::error(
            codes::BACKUP_SETTING_INVALID,
            "backup.scheduler_tick_ms",
            "must be between 1 and 3600000 ms",
        ));
    }
    if !(1..=86_400_000).contains(&backup.command_timeout_ms) {
        problems.push(ConfigProblem::error(
            codes::BACKUP_SETTING_INVALID,
            "backup.command_timeout_ms",
            "must be between 1 and 86400000 ms",
        ));
    }
    if !is_semver_triplet(&backup.walg_version) {
        problems.push(ConfigProblem::error(
            codes::INVALID_VERSION_TAG,
            "backup.walg_version",
            "must be a release such as 3.0.9",
        ));
    }
    if !is_barman_version(&backup.barman_version) {
        problems.push(ConfigProblem::error(
            codes::INVALID_VERSION_TAG,
            "backup.barman_version",
            "must be a barman release such as 3.10.1",
        ));
    }
    for (field, value) in [
        ("backup.walg_bin", &backup.walg_bin),
        ("backup.barman_bin", &backup.barman_bin),
        ("backup.barman_cloud_bin", &backup.barman_cloud_bin),
        ("backup.redis_cli_bin", &backup.redis_cli_bin),
    ] {
        if !is_bin_name(value) {
            problems.push(ConfigProblem::error(
                codes::INVALID_COMMAND_NAME,
                field,
                "must be a command name or path ([A-Za-z0-9._+@/-])",
            ));
        }
    }
    if let Some(sha) = &backup.walg_sha256 {
        if !sha.is_empty() && !is_hex_sha256(sha) {
            problems.push(ConfigProblem::error(
                codes::INVALID_VERSION_TAG,
                "backup.walg_sha256",
                "must be a 64-hex-character SHA-256",
            ));
        }
    }
    if !backup.secondary_ssh_target.is_empty() && !is_host_like(&backup.secondary_ssh_target) {
        problems.push(ConfigProblem::error(
            codes::BACKUP_SETTING_INVALID,
            "backup.secondary_ssh_target",
            "contains characters that are not allowed in a host/target",
        ));
    }
    if !is_dedicated_data_dir(&backup.minio.data_dir) {
        problems.push(ConfigProblem::error(
            codes::BACKUP_SETTING_INVALID,
            "backup.minio.data_dir",
            "must be a dedicated data directory, not a system path",
        ));
    }
    if backup.minio.console_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "backup.minio.console_port",
            "port must be 1..65535",
        ));
    }
    if !backup.minio.binary_url.is_empty()
        && !(is_http_or_https_url(&backup.minio.binary_url)
            || backup.minio.binary_url.starts_with("file://"))
    {
        problems.push(ConfigProblem::error(
            codes::INVALID_URL,
            "backup.minio.binary_url",
            "must be empty or an http(s):// or file:// URL",
        ));
    }
    if backup.minio.version.is_empty()
        || backup.minio.version.len() > 64
        || !backup
            .minio
            .version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        problems.push(ConfigProblem::error(
            codes::INVALID_VERSION_TAG,
            "backup.minio.version",
            "must be a safe version tag ([A-Za-z0-9._-], at most 64 characters)",
        ));
    }
    for (field, cns) in [
        ("backup.allowed_client_cns", &backup.allowed_client_cns),
        ("backup.wal_client_cns", &backup.wal_client_cns),
    ] {
        if cns.is_empty() {
            problems.push(ConfigProblem::error(
                codes::BACKUP_SETTING_INVALID,
                field,
                "must contain at least one certificate name",
            ));
            continue;
        }
        for (index, cn) in cns.iter().enumerate() {
            if cn.is_empty()
                || !cn
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
            {
                problems.push(ConfigProblem::error(
                    codes::BACKUP_SETTING_INVALID,
                    format!("{field}[{index}]"),
                    "must be a certificate CN using [A-Za-z0-9._-]",
                ));
            }
        }
    }
    if !is_unix_user(&backup.ssh_user) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SSH_USER,
            "backup.ssh_user",
            "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
        ));
    }
    if backup.ssh_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "backup.ssh_port",
            "SSH port must be 1..65535",
        ));
    }
    match (&backup.endpoint, &backup.bucket) {
        (None, Some(_)) => problems.push(ConfigProblem::error(
            codes::BACKUP_S3_INCOMPLETE,
            "backup.endpoint",
            "is required when backup.bucket is set (leave both empty for a local-repo-only pg-native setup)",
        )),
        (Some(_), None) => problems.push(ConfigProblem::error(
            codes::BACKUP_S3_INCOMPLETE,
            "backup.bucket",
            "is required when backup.endpoint is set",
        )),
        _ => {}
    }
    if let Some(endpoint) = &backup.endpoint {
        if !is_http_url(endpoint) {
            problems.push(ConfigProblem::error(
                codes::BACKUP_S3_INCOMPLETE,
                "backup.endpoint",
                "must be an absolute http(s) URL",
            ));
        }
        if backup.s3_mode == S3Mode::ManagedMinio {
            if endpoint.starts_with("https://") {
                problems.push(ConfigProblem::error(
                    codes::BACKUP_S3_INCOMPLETE,
                    "backup.endpoint",
                    "a managed MinIO is installed without TLS; use an http:// endpoint or s3_mode = \"external\"",
                ));
            }
            if endpoint.starts_with("http://") && !backup.s3_allow_insecure_http {
                problems.push(ConfigProblem::error(
                    codes::BACKUP_S3_INSECURE_HTTP_FORBIDDEN,
                    "backup.s3_allow_insecure_http",
                    "must be true for a managed MinIO on an http:// endpoint (BACKUP_S3_ALLOW_INSECURE_HTTP)",
                ));
            }
        }
    }
}

fn check_sandbox_and_seed(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    if !config.sandbox.enabled {
        problems.push(ConfigProblem::error(
            codes::SANDBOX_MANDATORY,
            "sandbox.enabled",
            "the Sandbox execution plane is mandatory in every deployment environment; set sandbox.enabled = true (SANDBOX_ENABLED=true)",
        ));
    }
    if !config.services.fake_rails.enabled {
        problems.push(ConfigProblem::error(
            codes::FAKE_RAILS_MANDATORY,
            "services.fake_rails.enabled",
            "Fake Rails is mandatory infrastructure in every deployment environment (the Sandbox plane settles through it); set services.fake_rails.enabled = true (FAKE_RAILS_ENABLED=true)",
        ));
    }
    if config.sandbox.db_name == config.database.name {
        problems.push(ConfigProblem::error(
            codes::SANDBOX_DB_NAME_CONFLICT,
            "sandbox.db_name",
            "must differ from database.name: the sandbox core must never receive the Live database name",
        ));
    }
    if !config.seed.fake_rails_blueprints {
        problems.push(ConfigProblem::warning(
            codes::SEED_FAKE_RAILS_BLUEPRINTS_DEPRECATED,
            "seed.fake_rails_blueprints",
            "SEED_FAKE_RAILS_BLUEPRINTS is deprecated and ignored: Sandbox emulated providers (`seed sandbox-providers`) are provisioned unconditionally on the Sandbox database in every deploy",
        ));
    }
    if config.seed.run_synthetic {
        if config.is_production() {
            problems.push(ConfigProblem::error(
                codes::SEED_PRODUCTION_GUARD,
                "seed.run_synthetic",
                "the synthetic history seed is refused in a production deployment",
            ));
        } else if !config.is_testing_server() {
            problems.push(ConfigProblem::error(
                codes::SEED_PRODUCTION_GUARD,
                "seed.run_synthetic",
                "requires deployment.testing_server = true (TESTING_SERVER) on a non-production testing server",
            ));
        }
    }
    if config.seed.testing_live_emulators {
        if config.is_production() {
            problems.push(ConfigProblem::error(
                codes::TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN,
                "seed.testing_live_emulators",
                "testing-server Live emulated provider bootstrap is strictly forbidden in production; production Live accepts only official production providers",
            ));
        } else if !config.is_testing_server() {
            problems.push(ConfigProblem::error(
                codes::TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER,
                "seed.testing_live_emulators",
                "Live emulated provider bootstrap requires deployment.testing_server = true (TESTING_SERVER) on a non-production attested testing server",
            ));
        }
    }
    if config.sandbox.remote_dir == config.services.core.remote_dir {
        problems.push(ConfigProblem::error(
            codes::PATH_INVALID,
            "sandbox.remote_dir",
            "must differ from services.core.remote_dir",
        ));
    }
    if !is_safe_abs_path(&config.sandbox.remote_dir) {
        problems.push(ConfigProblem::error(
            codes::PATH_INVALID,
            "sandbox.remote_dir",
            "must be a normalized absolute path",
        ));
    }
    if config.seed.key.is_empty() || config.seed.key.len() > 200 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SEED_SETTING,
            "seed.key",
            "must be 1..200 characters",
        ));
    }
    match config.seed.years_span.parse::<f64>() {
        Ok(years) if (0.5..=10.0).contains(&years) => {}
        _ => problems.push(ConfigProblem::error(
            codes::INVALID_SEED_SETTING,
            "seed.years_span",
            "must be a number between 0.5 and 10",
        )),
    }
}

fn check_services(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let warn_missing =
        |problems: &mut Vec<ConfigProblem>, enabled: bool, role: Role, path: &str| {
            if enabled && config.first_host_with_role(role).is_none() {
                problems.push(ConfigProblem::warning(
                    codes::NO_HOST_FOR_ROLE,
                    path,
                    format!(
                    "no host carries role = \"{}\"; the planner will place it on the first host",
                    role.as_str()
                ),
                ));
            }
        };
    warn_missing(
        problems,
        config.services.core.enabled,
        Role::Core,
        "services.core",
    );
    warn_missing(
        problems,
        config.services.edges.enabled && config.services.edges.admin.enabled,
        Role::Admin,
        "services.edges.admin",
    );
    warn_missing(
        problems,
        config.services.edges.enabled && config.services.edges.merchant.enabled,
        Role::Merchant,
        "services.edges.merchant",
    );
    warn_missing(
        problems,
        config.services.edges.enabled && config.services.edges.checkout.enabled,
        Role::Checkout,
        "services.edges.checkout",
    );
    warn_missing(
        problems,
        config.services.fake_rails.enabled,
        Role::FakeRails,
        "services.fake_rails",
    );
    warn_missing(
        problems,
        config.backup_active(),
        Role::Backup,
        "services.backup",
    );
    warn_missing(
        problems,
        config.object_storage_active(),
        Role::ObjectStorage,
        "services.object_storage",
    );
    warn_missing(problems, config.redis.enabled, Role::Redis, "redis");
    let admin = &config.services.edges.admin;
    if !is_safe_abs_path(&admin.remote_dir) {
        problems.push(ConfigProblem::error(
            codes::PATH_INVALID,
            "services.edges.admin.remote_dir",
            "must be a normalized absolute path",
        ));
    }
    for (role, edge) in [
        ("merchant", &config.services.edges.merchant),
        ("checkout", &config.services.edges.checkout),
    ] {
        if !is_safe_abs_path(&edge.remote_dir) {
            problems.push(ConfigProblem::error(
                codes::PATH_INVALID,
                format!("services.edges.{role}.remote_dir"),
                "must be a normalized absolute path",
            ));
        }
        for (field, value) in [
            ("ssl_cert_path", edge.ssl_cert_path.as_ref()),
            ("ssl_key_path", edge.ssl_key_path.as_ref()),
        ] {
            if let Some(value) = value {
                if !is_optional_safe_file(value) {
                    problems.push(ConfigProblem::error(
                        codes::PATH_INVALID,
                        format!("services.edges.{role}.{field}"),
                        "must be empty or a normalized absolute path",
                    ));
                }
            }
        }
        if edge.http_port == 0 {
            problems.push(ConfigProblem::error(
                codes::INVALID_SERVICE_PORT,
                format!("services.edges.{role}.http_port"),
                "port must be 1..65535",
            ));
        }
        if edge.ssl
            && edge.ssl_mode == Some(TlsMode::Custom)
            && (edge.ssl_cert_path.is_none() || edge.ssl_key_path.is_none())
        {
            problems.push(ConfigProblem::error(
                codes::PRODUCTION_REQUIRES_TLS,
                format!("services.edges.{role}.ssl_mode"),
                "custom TLS requires both ssl_cert_path and ssl_key_path",
            ));
        }
    }
    if !(1..=1_000_000).contains(&config.services.edges.checkout.pay_rate_limit_max) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.edges.checkout.pay_rate_limit_max",
            "must be between 1 and 1000000 requests",
        ));
    }
    let fake_rails = &config.services.fake_rails;
    if fake_rails.enabled && fake_rails.nginx_port == u16::MAX {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.fake_rails.nginx_port",
            "the internal /control proxy listens one port above this value; 65535 has no next port",
        ));
    }
    if !is_safe_abs_path(&fake_rails.remote_dir) {
        problems.push(ConfigProblem::error(
            codes::PATH_INVALID,
            "services.fake_rails.remote_dir",
            "must be a normalized absolute path",
        ));
    }
    if !is_http_or_https_url(&fake_rails.public_base_url) {
        problems.push(ConfigProblem::error(
            codes::INVALID_URL,
            "services.fake_rails.public_base_url",
            "must be an absolute http(s) URL",
        ));
    }
    for (index, cidr) in fake_rails.allowed_cidrs.iter().enumerate() {
        if !is_cidr(cidr) {
            problems.push(ConfigProblem::error(
                codes::INVALID_CIDR,
                format!("services.fake_rails.allowed_cidrs[{index}]"),
                format!("'{cidr}' must be a CIDR (e.g. 10.0.0.0/8, ::1/128)"),
            ));
        }
    }
    if fake_rails.allowed_cidrs.is_empty() {
        problems.push(ConfigProblem::error(
            codes::INVALID_CIDR,
            "services.fake_rails.allowed_cidrs",
            "must contain at least one CIDR",
        ));
    }
    for (index, host) in fake_rails.allowed_hosts.iter().enumerate() {
        if !is_host_like(host) {
            problems.push(ConfigProblem::error(
                codes::INVALID_HOST_ADDRESS,
                format!("services.fake_rails.allowed_hosts[{index}]"),
                "contains characters that are not allowed in a host name",
            ));
        }
    }
    if let Some(user) = &fake_rails.admin_user {
        if !(4..=128).contains(&user.len())
            || !user
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '@' | '-'))
        {
            problems.push(ConfigProblem::error(
                codes::INVALID_SSH_USER,
                "services.fake_rails.admin_user",
                "must be 4..128 characters using [A-Za-z0-9._@-]",
            ));
        }
    }
    if !is_unix_user(&fake_rails.ssh_user) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SSH_USER,
            "services.fake_rails.ssh_user",
            "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
        ));
    }
    if fake_rails.ssh_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.fake_rails.ssh_port",
            "SSH port must be 1..65535",
        ));
    }
    if let Some(ip) = &fake_rails.private_ip {
        if ip.parse::<IpAddr>().is_err() {
            problems.push(ConfigProblem::error(
                codes::INVALID_IP,
                "services.fake_rails.private_ip",
                format!("'{ip}' must be an IPv4 or IPv6 address"),
            ));
        }
    }
    if let Some(host) = &fake_rails.ssh_host {
        if host.parse::<IpAddr>().is_err() {
            problems.push(ConfigProblem::error(
                codes::INVALID_IP,
                "services.fake_rails.ssh_host",
                format!("'{host}' must be an IPv4 or IPv6 address"),
            ));
        }
    }
    if fake_rails.replicas == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.fake_rails.replicas",
            "at least one Fake Rails replica is required",
        ));
    }
    if fake_rails.allow_in_production {
        problems.push(ConfigProblem::warning(
            codes::FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED,
            "services.fake_rails.allow_in_production",
            "FAKE_RAILS_ALLOW_IN_PRODUCTION is deprecated and ignored: Fake Rails is mandatory in every environment and production is accepted with hardening (HTTPS, TLS, scoped tester allowlist, explicit secrets)",
        ));
    }
    if config.is_production() && fake_rails.store_mode == crate::model::FakeRailsStoreMode::Sqlite {
        problems.push(ConfigProblem::error(
            codes::FAKE_RAILS_STORE_INVALID,
            "services.fake_rails.store_mode",
            "Fake Rails must use its dedicated PostgreSQL database in production (FAKE_RAILS_STORE=postgres)",
        ));
    }
    if !fake_rails.require_provider_auth {
        problems.push(ConfigProblem::error(
            codes::FAKE_RAILS_PROVIDER_AUTH_REQUIRED,
            "services.fake_rails.require_provider_auth",
            "FAKE_RAILS_REQUIRE_PROVIDER_AUTH must stay true: Fake Rails provider APIs are authenticated in every deployed environment",
        ));
    }
    if !is_identifier(&fake_rails.database_name)
        || fake_rails
            .database_name
            .to_ascii_lowercase()
            .starts_with("pg_")
        || [&config.database.name, &config.sandbox.db_name].contains(&&fake_rails.database_name)
        || (!config.audit_database.name.trim().is_empty()
            && config.audit_database.name == fake_rails.database_name)
        || (!config.log_database.name.trim().is_empty()
            && config.log_database.name == fake_rails.database_name)
    {
        problems.push(ConfigProblem::error(
            codes::FAKE_RAILS_DB_CONFIG_INVALID,
            "services.fake_rails.database_name",
            "must be a distinct PostgreSQL identifier (no pg_ prefix) that differs from the Live, Sandbox, audit and log database names",
        ));
    }
    if !is_identifier(&fake_rails.database_user)
        || fake_rails
            .database_user
            .to_ascii_lowercase()
            .starts_with("pg_")
        || [
            &config.database.owner_role,
            &config.database.app_role,
            &config.database.worker_role,
            &config.database.replication_role,
        ]
        .contains(&&fake_rails.database_user)
    {
        problems.push(ConfigProblem::error(
            codes::FAKE_RAILS_DB_CONFIG_INVALID,
            "services.fake_rails.database_user",
            "must be a dedicated PostgreSQL identifier (no pg_ prefix) different from the core database roles",
        ));
    }
    if !(1..=256).contains(&fake_rails.database_pool_size) {
        problems.push(ConfigProblem::error(
            codes::FAKE_RAILS_DB_CONFIG_INVALID,
            "services.fake_rails.database_pool_size",
            "must be between 1 and 256 connections",
        ));
    }
    if fake_rails.database_port == Some(0) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.fake_rails.database_port",
            "port must be 1..65535",
        ));
    }
    if let Some(host) = fake_rails
        .database_host
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if host.parse::<IpAddr>().is_err() && !is_fqdn(host) && host != "localhost" {
            problems.push(ConfigProblem::error(
                codes::INVALID_HOST_ADDRESS,
                "services.fake_rails.database_host",
                format!("'{host}' must be an IPv4/IPv6 address or hostname"),
            ));
        }
    }
    if fake_rails.ssl_cert_path.is_some() != fake_rails.ssl_key_path.is_some() {
        problems.push(ConfigProblem::error(
            codes::INVALID_ENV_VALUE,
            "services.fake_rails.ssl_cert_path",
            "FAKE_RAILS_SSL_CERT_PATH and FAKE_RAILS_SSL_KEY_PATH must be set together",
        ));
    }
    let fake_hosts = config.hosts_with_role(Role::FakeRails);
    if fake_rails.enabled && !fake_hosts.is_empty() && config.core_plane_hosts().is_empty() {
        problems.push(ConfigProblem::error(
            codes::FAKE_RAILS_CONTROL_REQUIRES_CORE,
            "services.fake_rails.enabled",
            "Fake Rails binds its control API on 127.0.0.1; a Live core host or the Sandbox core host (sandbox.host) must share the host or reach the internal-TLS /control proxy",
        ));
    }
    if fake_rails
        .public_base_url
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("http://")
    {
        if config.is_production() {
            problems.push(ConfigProblem::error(
                codes::FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS,
                "services.fake_rails.public_base_url",
                "must be an https:// URL in a production deployment (a plain HTTP public base is refused)",
            ));
        } else if config.deployment.environment == Environment::Staging
            && !config.is_testing_server()
            && !is_loopback_http_origin(&fake_rails.public_base_url)
        {
            problems.push(ConfigProblem::error(
                codes::FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS,
                "services.fake_rails.public_base_url",
                "must be https:// or a loopback http:// origin outside development/test/testing-server deployments",
            ));
        }
    }
    if config.is_production() {
        if !fake_rails.ssl {
            problems.push(ConfigProblem::error(
                codes::FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION,
                "services.fake_rails.ssl",
                "must be true in a production deployment: the tester portal and provider API are served over TLS",
            ));
        }
        for (index, cidr) in fake_rails.allowed_cidrs.iter().enumerate() {
            if let Ok(net) = cidr.trim().parse::<IpNet>() {
                if cidr_is_broad_for_production(net) {
                    problems.push(ConfigProblem::error(
                        codes::FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION,
                        format!("services.fake_rails.allowed_cidrs[{index}]"),
                        format!(
                            "'{cidr}' is too broad for a production tester portal allowlist; list explicit admin/tester hosts or /24 IPv4 (/64 IPv6) ranges at most"
                        ),
                    ));
                }
            }
        }
        for (field, value) in [
            ("admin_password", fake_rails.admin_password.as_deref()),
            ("jwt_secret", fake_rails.jwt_secret.as_deref()),
            ("seeder_token", fake_rails.seeder_token.as_deref()),
            ("control_token", fake_rails.control_token.as_deref()),
            (
                "webhook_rsa_private_key",
                fake_rails.webhook_rsa_private_key.as_deref(),
            ),
        ] {
            if value.map(str::trim).filter(|v| !v.is_empty()).is_none() {
                problems.push(ConfigProblem::error(
                    codes::FAKE_RAILS_SECRET_REQUIRED,
                    format!("services.fake_rails.{field}"),
                    format!(
                        "services.fake_rails.{field} is required in production as a secret:<name> reference"
                    ),
                ));
            }
        }
    }
    if !is_redis_memory(&config.redis.maxmemory) {
        problems.push(ConfigProblem::error(
            codes::INVALID_REDIS_MEMORY,
            "redis.maxmemory",
            "must be a Redis memory size such as 4gb",
        ));
    }
    if !is_unix_user(&config.redis.ssh_user) {
        problems.push(ConfigProblem::error(
            codes::INVALID_SSH_USER,
            "redis.ssh_user",
            "must be a plain unix user name ([A-Za-z0-9_-], starting with a letter or _)",
        ));
    }
    if config.redis.ssh_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "redis.ssh_port",
            "SSH port must be 1..65535",
        ));
    }
    if config.services.core.replicas == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "services.core.replicas",
            "at least one replica is required",
        ));
    }
}

fn check_observability(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let observability = &config.observability;
    if !observability.enabled {
        return;
    }
    // Every component lives on a document host: pgctl can only deploy to a machine it can reach.
    match observability.host.as_deref().map(str::trim) {
        Some(host) if !host.is_empty() => {
            check_observability_host(config, host, "observability.host", problems);
        }
        _ => problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_HOST_REQUIRED,
            "observability.host",
            "the monitoring stack needs a monitor node: name a [[hosts]] entry, address or private IP",
        )),
    }
    for (path, host) in [
        (
            "observability.prometheus.host",
            observability.prometheus.host.as_deref(),
        ),
        (
            "observability.alertmanager.host",
            observability.alertmanager.host.as_deref(),
        ),
        (
            "observability.grafana.host",
            observability.grafana.host.as_deref(),
        ),
    ] {
        if let Some(host) = host.map(str::trim).filter(|host| !host.is_empty()) {
            check_observability_host(config, host, path, problems);
        }
    }
    // An exporter that is disabled cannot be deployed, so a stale host on it is not an error.
    for (path, host, enabled) in [
        (
            "observability.postgres_exporter.host",
            observability.postgres_exporter.host.as_deref(),
            observability.postgres_exporter.enabled,
        ),
        (
            "observability.redis_exporter.host",
            observability.redis_exporter.host.as_deref(),
            observability.redis_exporter.enabled,
        ),
    ] {
        if !enabled {
            continue;
        }
        if let Some(host) = host.map(str::trim).filter(|host| !host.is_empty()) {
            check_observability_host(config, host, path, problems);
        }
    }
    if observability.node_exporter.enabled {
        for host in &observability.node_exporter.hosts {
            check_observability_host(
                config,
                host.trim(),
                "observability.node_exporter.hosts",
                problems,
            );
        }
    }

    let mut listeners: Vec<(&str, u16)> = vec![
        (
            "observability.prometheus.port",
            observability.prometheus.port,
        ),
        (
            "observability.prometheus.core_metrics_port",
            observability.prometheus.core_metrics_port,
        ),
        (
            "observability.alertmanager.port",
            observability.alertmanager.port,
        ),
        ("observability.grafana.port", observability.grafana.port),
    ];
    if observability.node_exporter.enabled {
        listeners.push((
            "observability.node_exporter.port",
            observability.node_exporter.port,
        ));
    }
    if observability.postgres_exporter.enabled {
        listeners.push((
            "observability.postgres_exporter.port",
            observability.postgres_exporter.port,
        ));
    }
    if observability.redis_exporter.enabled {
        listeners.push((
            "observability.redis_exporter.port",
            observability.redis_exporter.port,
        ));
    }
    for (index, (path, port)) in listeners.iter().enumerate() {
        if *port == 0 {
            problems.push(ConfigProblem::error(
                codes::INVALID_SERVICE_PORT,
                *path,
                "port must be 1..65535",
            ));
        }
        for (other_path, other_port) in listeners.iter().skip(index + 1) {
            if port == other_port {
                problems.push(ConfigProblem::error(
                    codes::PORT_COLLISION,
                    *other_path,
                    format!("{path} and {other_path} must differ"),
                ));
            }
        }
    }

    if !is_prometheus_duration(&observability.prometheus.retention) {
        problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_RETENTION_INVALID,
            "observability.prometheus.retention",
            "must be a Prometheus duration such as 15d, 6h or 1y",
        ));
    }
    if !(1..=3_600).contains(&observability.prometheus.scrape_interval_seconds) {
        problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_SETTING_INVALID,
            "observability.prometheus.scrape_interval_seconds",
            "must be between 1 and 3600 seconds",
        ));
    }
    if !(1..=3_600).contains(&observability.prometheus.evaluation_interval_seconds) {
        problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_SETTING_INVALID,
            "observability.prometheus.evaluation_interval_seconds",
            "must be between 1 and 3600 seconds",
        ));
    }

    let grafana = &observability.grafana;
    if grafana.admin_user.trim().is_empty()
        || grafana
            .admin_user
            .chars()
            .any(|ch| ch.is_whitespace() || ch == ':')
    {
        problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_SETTING_INVALID,
            "observability.grafana.admin_user",
            "must be a non-empty account name without whitespace or ':'",
        ));
    }
    match &grafana.admin_password {
        Some(reference) if is_secret_reference(reference) => {}
        Some(_) => problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_SECRET_REQUIRED,
            "observability.grafana.admin_password",
            "must be a reference (secret:<name>); the password is never stored in pgctl.toml",
        )),
        None if config.is_production() => problems.push(ConfigProblem::warning(
            codes::OBSERVABILITY_SETTING_INVALID,
            "observability.grafana.admin_password",
            "no administrator password reference: Grafana starts with its built-in default account",
        )),
        None => {}
    }

    let postgres_exporter = &observability.postgres_exporter;
    match (&postgres_exporter.data_source, postgres_exporter.enabled) {
        (Some(reference), _) if !is_secret_reference(reference) => {
            problems.push(ConfigProblem::error(
                codes::OBSERVABILITY_SECRET_REQUIRED,
                "observability.postgres_exporter.data_source",
                "must be a reference (secret:<name>); the DSN is never stored in pgctl.toml",
            ));
        }
        (None, true) => problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_SECRET_REQUIRED,
            "observability.postgres_exporter.data_source",
            "set data_source = \"secret:<name>\" or disable postgres_exporter",
        )),
        _ => {}
    }
    if observability.redis_exporter.enabled && !config.redis.enabled {
        problems.push(ConfigProblem::warning(
            codes::OBSERVABILITY_SETTING_INVALID,
            "observability.redis_exporter",
            "redis is disabled; the scrape target has nothing to observe",
        ));
    }

    if let Some(path) = &observability.alert_rules_path {
        if !is_safe_abs_path(path) {
            problems.push(ConfigProblem::error(
                codes::PATH_INVALID,
                "observability.alert_rules_path",
                "must be a normalized absolute path on the monitor host",
            ));
        }
    }
    let mut names = std::collections::BTreeSet::new();
    for (index, rule) in observability.alert_rules.iter().enumerate() {
        let path = format!("observability.alert_rules[{index}]");
        if !is_prometheus_alert_name(&rule.name) {
            problems.push(ConfigProblem::error(
                codes::OBSERVABILITY_ALERT_RULE_INVALID,
                format!("{path}.name"),
                "must match [A-Za-z_][A-Za-z0-9_]*",
            ));
        } else if !names.insert(rule.name.as_str()) {
            problems.push(ConfigProblem::error(
                codes::OBSERVABILITY_ALERT_RULE_DUPLICATE,
                format!("{path}.name"),
                format!("duplicate alert name \"{}\"", rule.name),
            ));
        }
        if rule.expr.trim().is_empty() || rule.expr.contains('\n') || rule.expr.len() > 4_096 {
            problems.push(ConfigProblem::error(
                codes::OBSERVABILITY_ALERT_RULE_INVALID,
                format!("{path}.expr"),
                "must be a single-line PromQL expression of at most 4096 bytes",
            ));
        }
        if rule.for_seconds > 86_400 {
            problems.push(ConfigProblem::error(
                codes::OBSERVABILITY_ALERT_RULE_INVALID,
                format!("{path}.for_seconds"),
                "must be at most 86400 seconds",
            ));
        }
        if rule.summary.trim().is_empty() || rule.summary.contains('\n') {
            problems.push(ConfigProblem::error(
                codes::OBSERVABILITY_ALERT_RULE_INVALID,
                format!("{path}.summary"),
                "must be a one-line summary",
            ));
        }
    }
}

/// A monitor/exporter host must be a `[[hosts]]` entry (matched by name, address or private IP):
/// pgctl can only place a service on a machine it can reach.
fn check_observability_host(
    config: &PgctlConfig,
    value: &str,
    path: &str,
    problems: &mut Vec<ConfigProblem>,
) {
    if value.is_empty() || !is_host_like(value) {
        problems.push(ConfigProblem::error(
            codes::OBSERVABILITY_HOST_UNKNOWN,
            path,
            "must be a host name, address or private IP of a [[hosts]] entry",
        ));
        return;
    }
    if config
        .hosts
        .iter()
        .any(|host| host.name == value || host.address == value || host.private_ip == value)
    {
        return;
    }
    problems.push(ConfigProblem::error(
        codes::OBSERVABILITY_HOST_UNKNOWN,
        path,
        format!("no [[hosts]] entry matches \"{value}\" (name, address or private_ip)"),
    ));
}

fn check_watch_and_ssh(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let watch = &config.deployment.watch;
    if !(1..=120).contains(&watch.window_minutes) {
        problems.push(ConfigProblem::error(
            codes::WATCH_INVALID,
            "deployment.watch.window_minutes",
            "must be between 1 and 120 minutes",
        ));
    }
    if !(1..=10_000).contains(&watch.max_error_bps) {
        problems.push(ConfigProblem::error(
            codes::WATCH_INVALID,
            "deployment.watch.max_error_bps",
            "must be between 1 and 10000 basis points",
        ));
    }
    if watch.max_p95_ms == 0 {
        problems.push(ConfigProblem::error(
            codes::WATCH_INVALID,
            "deployment.watch.max_p95_ms",
            "must be at least 1 ms",
        ));
    }
    for (index, host) in config.hosts.iter().enumerate() {
        if let Some(key) = &host.ssh_key {
            if key.trim().is_empty() {
                problems.push(ConfigProblem::error(
                    codes::SECRET_REFERENCE_INVALID,
                    format!("hosts[{index}].ssh_key"),
                    "must be a non-empty private key path",
                ));
            }
        }
        if let Some(reference) = &host.sudo_password {
            if !is_secret_reference(reference) {
                problems.push(ConfigProblem::error(
                    codes::SECRET_REFERENCE_INVALID,
                    format!("hosts[{index}].sudo_password"),
                    "must be a reference (secret:<name>); sudo passwords are never stored in pgctl.toml",
                ));
            }
        }
    }
}

fn check_secret_references(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let mut values: Vec<(&str, Option<&String>)> = vec![
        (
            "database.owner_password",
            config.database.owner_password.as_ref(),
        ),
        (
            "database.app_password",
            config.database.app_password.as_ref(),
        ),
        (
            "database.worker_password",
            config.database.worker_password.as_ref(),
        ),
        (
            "database.replication_password",
            config.database.replication_password.as_ref(),
        ),
        ("database.url", config.database.url.as_ref()),
        (
            "audit_database.password",
            config.audit_database.password.as_ref(),
        ),
        (
            "log_database.password",
            config.log_database.password.as_ref(),
        ),
        ("redis.password", config.redis.password.as_ref()),
        (
            "communication.smtp.password",
            config.communication.smtp.password.as_ref(),
        ),
        (
            "communication.sms.webhook_secret",
            config.communication.sms.webhook_secret.as_ref(),
        ),
        (
            "communication.google.client_secret",
            config.communication.google.client_secret.as_ref(),
        ),
        (
            "services.core.kms_master_key",
            config.services.core.kms_master_key.as_ref(),
        ),
        (
            "services.core.kms_master_key_hex",
            config.services.core.kms_master_key_hex.as_ref(),
        ),
        (
            "services.core.kms_keys_json",
            config.services.core.kms_keys_json.as_ref(),
        ),
        (
            "services.core.session_signing_ed25519_seed",
            config.services.core.session_signing_ed25519_seed.as_ref(),
        ),
        ("object_storage.kek", config.object_storage.kek.as_ref()),
        (
            "object_storage.live_kek",
            config.object_storage.live_kek.as_ref(),
        ),
        (
            "object_storage.sandbox_kek",
            config.object_storage.sandbox_kek.as_ref(),
        ),
        ("backup.access_key", config.backup.access_key.as_ref()),
        ("backup.secret_key", config.backup.secret_key.as_ref()),
        (
            "backup.encryption_key",
            config.backup.encryption_key.as_ref(),
        ),
        (
            "services.fake_rails.admin_password",
            config.services.fake_rails.admin_password.as_ref(),
        ),
        (
            "services.fake_rails.jwt_secret",
            config.services.fake_rails.jwt_secret.as_ref(),
        ),
        (
            "services.fake_rails.seeder_token",
            config.services.fake_rails.seeder_token.as_ref(),
        ),
        (
            "services.fake_rails.control_token",
            config.services.fake_rails.control_token.as_ref(),
        ),
        (
            "services.fake_rails.database_password",
            config.services.fake_rails.database_password.as_ref(),
        ),
        (
            "services.fake_rails.database_url",
            config.services.fake_rails.database_url.as_ref(),
        ),
        (
            "services.fake_rails.provider_api_key",
            config.services.fake_rails.provider_api_key.as_ref(),
        ),
        (
            "services.fake_rails.provider_api_secret",
            config.services.fake_rails.provider_api_secret.as_ref(),
        ),
        (
            "services.fake_rails.webhook_rsa_private_key",
            config.services.fake_rails.webhook_rsa_private_key.as_ref(),
        ),
        (
            "admin_bootstrap.password",
            config.admin_bootstrap.password.as_ref(),
        ),
        (
            "admin_bootstrap.dev_password",
            config.admin_bootstrap.dev_password.as_ref(),
        ),
        (
            "uat_studio.basic_auth_password",
            config.uat_studio.basic_auth_password.as_ref(),
        ),
        (
            "uat_studio.data_lab_password",
            config.uat_studio.data_lab_password.as_ref(),
        ),
        (
            "uat_studio.operator_password",
            config.uat_studio.operator_password.as_ref(),
        ),
        (
            "uat_studio.verifier_password",
            config.uat_studio.verifier_password.as_ref(),
        ),
        (
            "uat_studio.case_b_owner_password",
            config.uat_studio.case_b_owner_password.as_ref(),
        ),
        (
            "storage.patroni.superuser_password",
            config.storage.patroni.superuser_password.as_ref(),
        ),
        (
            "storage.patroni.restapi_password",
            config.storage.patroni.restapi_password.as_ref(),
        ),
        (
            "storage.redis.core_password",
            config.storage.redis.core_password.as_ref(),
        ),
        (
            "storage.redis.worker_password",
            config.storage.redis.worker_password.as_ref(),
        ),
        (
            "storage.redis.backup_password",
            config.storage.redis.backup_password.as_ref(),
        ),
        (
            "storage.audit.owner_password",
            config.storage.audit.owner_password.as_ref(),
        ),
        (
            "storage.audit.writer_password",
            config.storage.audit.writer_password.as_ref(),
        ),
        (
            "storage.log.owner_password",
            config.storage.log.owner_password.as_ref(),
        ),
        (
            "storage.log.writer_password",
            config.storage.log.writer_password.as_ref(),
        ),
        (
            "state_backup.passphrase",
            config.state_backup.passphrase.as_ref(),
        ),
        (
            "state_backup.gdrive.service_account_json",
            config.state_backup.gdrive.service_account_json.as_ref(),
        ),
        (
            "state_backup.gdrive.oauth_client_secret",
            config.state_backup.gdrive.oauth_client_secret.as_ref(),
        ),
        (
            "state_backup.gdrive.oauth_refresh_token",
            config.state_backup.gdrive.oauth_refresh_token.as_ref(),
        ),
    ];
    values.retain(|(_, value)| value.is_some());
    for (path, value) in values {
        if let Some(value) = value {
            if !is_secret_reference(value) {
                problems.push(ConfigProblem::error(
                    codes::SECRET_REFERENCE_INVALID,
                    path,
                    "must be a reference (secret:<name>); secrets are never stored in pgctl.toml",
                ));
            }
        }
    }
}

fn is_valid_gdrive_folder_id(value: &str) -> bool {
    let trimmed = value.trim();
    (10..=128).contains(&trimmed.len())
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn looks_like_google_public_api_key(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.starts_with("AIza")
        && trimmed.len() >= 30
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn check_state_backup(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    let sb = &config.state_backup;
    if config.is_production() && !sb.enabled {
        problems.push(ConfigProblem::error(
            codes::PRODUCTION_REQUIRES_STATE_BACKUP,
            "state_backup.enabled",
            "production requires state_backup.enabled = true (mandatory local + Google Drive encrypted state backup and pre-deploy restore drill)",
        ));
    }
    if config.is_production() && config.backup_active() && !sb.require_server_drill_on_update {
        problems.push(ConfigProblem::error(
            codes::PRODUCTION_REQUIRES_SERVER_DRILL,
            "state_backup.require_server_drill_on_update",
            "production requires state_backup.require_server_drill_on_update = true when backup is enabled",
        ));
    }
    if config.is_production() && sb.gdrive.endpoint_override.is_some() {
        problems.push(ConfigProblem::error(
            codes::STATE_BACKUP_ENDPOINT_OVERRIDE_FORBIDDEN,
            "state_backup.gdrive.endpoint_override",
            "endpoint_override is strictly forbidden in production",
        ));
    }
    if sb.local_retention_count == 0 {
        problems.push(ConfigProblem::error(
            codes::STATE_BACKUP_RETENTION_INVALID,
            "state_backup.local_retention_count",
            "must be at least 1",
        ));
    }
    if sb.fast_reuse_max_age_hours > 168 {
        problems.push(ConfigProblem::error(
            codes::STATE_BACKUP_RETENTION_INVALID,
            "state_backup.fast_reuse_max_age_hours",
            "must be 0..=168 hours",
        ));
    }
    if !sb.enabled {
        return;
    }

    match sb.passphrase.as_deref().map(str::trim) {
        None | Some("") => {
            problems.push(ConfigProblem::error(
                codes::STATE_BACKUP_PASSPHRASE_REQUIRED,
                "state_backup.passphrase",
                "DEPLOY_STATE_BACKUP_PASSPHRASE (secret:deploy_state_backup_passphrase) is required when state_backup.enabled = true",
            ));
        }
        Some(value) if !is_secret_reference(value) => {
            problems.push(ConfigProblem::error(
                codes::STATE_BACKUP_PASSPHRASE_MUST_BE_REFERENCE,
                "state_backup.passphrase",
                "must be a secret:<name> reference (never store the passphrase literal in pgctl.toml)",
            ));
        }
        Some(_) => {}
    }

    let gdrive = &sb.gdrive;
    match gdrive.folder_id.as_deref().map(str::trim) {
        None | Some("") => {
            problems.push(ConfigProblem::error(
                codes::STATE_BACKUP_GDRIVE_FOLDER_REQUIRED,
                "state_backup.gdrive.folder_id",
                "DEPLOY_STATE_GDRIVE_FOLDER_ID is required when state_backup.enabled = true",
            ));
        }
        Some(id) if !is_valid_gdrive_folder_id(id) => {
            problems.push(ConfigProblem::error(
                codes::STATE_BACKUP_GDRIVE_FOLDER_REQUIRED,
                "state_backup.gdrive.folder_id",
                "must be a Google Drive folder ID (10-128 alphanumeric/'_'/'-' characters)",
            ));
        }
        Some(_) => {}
    }

    let has_sa = gdrive
        .service_account_json_path
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty())
        || gdrive
            .service_account_json
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty());
    let has_oauth_id = gdrive
        .oauth_client_id
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty());
    let has_oauth_secret = gdrive
        .oauth_client_secret
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty());
    let has_oauth_token = gdrive
        .oauth_refresh_token
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty());
    let has_oauth_complete = has_oauth_id && has_oauth_secret && has_oauth_token;
    let has_oauth_partial = has_oauth_id || has_oauth_secret || has_oauth_token;

    match gdrive.auth_mode {
        crate::model::GdriveAuthMode::ServiceAccount => {
            if !has_sa {
                problems.push(ConfigProblem::error(
                    codes::STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE,
                    "state_backup.gdrive",
                    "auth_mode=service-account requires DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH or DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON",
                ));
            }
        }
        crate::model::GdriveAuthMode::OauthRefreshToken => {
            if !has_oauth_complete {
                problems.push(ConfigProblem::error(
                    codes::STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE,
                    "state_backup.gdrive",
                    "auth_mode=oauth-refresh-token requires DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID, DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET, and DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN (run `pgctl state gdrive-auth`)",
                ));
            }
        }
        crate::model::GdriveAuthMode::Auto => {
            if !has_sa && !has_oauth_complete {
                problems.push(ConfigProblem::error(
                    codes::STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE,
                    "state_backup.gdrive",
                    if has_oauth_partial {
                        "incomplete OAuth 2.0 Google Drive credentials: set CLIENT_ID, CLIENT_SECRET, and REFRESH_TOKEN (or run `pgctl state gdrive-auth`)"
                    } else {
                        "Google Drive credentials are required: configure Service Account JSON or run `pgctl state gdrive-auth` for OAuth 2.0"
                    },
                ));
            } else if has_sa && has_oauth_complete {
                problems.push(ConfigProblem::warning(
                    codes::STATE_BACKUP_GDRIVE_AUTH_AMBIGUOUS,
                    "state_backup.gdrive.auth_mode",
                    "both Service Account and OAuth refresh token are configured with auth_mode=auto; Service Account will be used unless auth_mode is set explicitly",
                ));
            }
        }
    }
}

fn check_auxiliary_tiers(config: &PgctlConfig, problems: &mut Vec<ConfigProblem>) {
    if config.deployment.parallel == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_ENV_VALUE,
            "deployment.parallel",
            "must be at least 1",
        ));
    }
    if config.is_production() && config.mail_sink.enabled {
        problems.push(ConfigProblem::error(
            codes::MAIL_SINK_IN_PRODUCTION,
            "mail_sink.enabled",
            "local mail sink cannot run in a production deployment",
        ));
    }
    if config.is_production() && config.uat_studio.enabled {
        problems.push(ConfigProblem::error(
            codes::UAT_STUDIO_IN_PRODUCTION,
            "uat_studio.enabled",
            "UAT Studio cannot run in a production deployment",
        ));
    }
    if config.uat_studio.enabled
        && config.uat_studio.domain.as_deref().is_some_and(is_fqdn)
        && (config.uat_studio.basic_auth_user.is_none()
            || config.uat_studio.basic_auth_password.is_none())
    {
        problems.push(ConfigProblem::error(
            codes::INVALID_ENV_VALUE,
            "uat_studio.basic_auth_password",
            "a UAT Studio vhost on a public domain needs basic_auth_user and basic_auth_password: \
             UAT Studio has no login of its own and its data lab can run actions",
        ));
    }
    if config.uat_studio.enabled {
        for (path, explicit) in [
            (
                "uat_studio.data_lab_password",
                config.uat_studio.data_lab_password.as_deref(),
            ),
            (
                "uat_studio.operator_password",
                config.uat_studio.operator_password.as_deref(),
            ),
            (
                "uat_studio.verifier_password",
                config.uat_studio.verifier_password.as_deref(),
            ),
            (
                "uat_studio.case_b_owner_password",
                config.uat_studio.case_b_owner_password.as_deref(),
            ),
        ] {
            if crate::uat::uat_password_reference(config, explicit).is_none() {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    path,
                    crate::uat::UAT_PASSWORD_INPUT_REQUIRED,
                ));
            }
        }
        if uuid::Uuid::parse_str(config.uat_studio.lab_merchant_id.trim()).is_err() {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "uat_studio.lab_merchant_id",
                "must be a UUID",
            ));
        }
        if config.uat_studio.allowed_hosts.is_empty() {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "uat_studio.allowed_hosts",
                "must list at least one allowed host",
            ));
        }
        if config
            .uat_studio
            .tracks
            .iter()
            .any(|track| !track.is_empty())
        {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "uat_studio.tracks",
                "UAT_STUDIO_TRACKS is not supported by the UAT v2 server; remove it from the env file.",
            ));
        }
    }
    if config.uat_studio.enabled && config.uat_studio.nginx_port == 0 {
        problems.push(ConfigProblem::error(
            codes::INVALID_SERVICE_PORT,
            "uat_studio.nginx_port",
            "port must be 1..65535",
        ));
    }
    if let Some(domain) = &config.uat_studio.domain {
        if !domain.eq_ignore_ascii_case("localhost") && !is_fqdn(domain) {
            problems.push(ConfigProblem::error(
                codes::INVALID_DOMAIN,
                "uat_studio.domain",
                format!("'{domain}' must be localhost or a fully qualified domain name"),
            ));
        }
    }
    if let Some(email) = &config.certbot.email {
        if !is_email_address(email) {
            problems.push(ConfigProblem::error(
                codes::INVALID_EMAIL,
                "certbot.email",
                "must be an e-mail address",
            ));
        }
    }
    let boot = &config.admin_bootstrap;
    if let Some(email) = &boot.email {
        if !is_email_address(email) {
            problems.push(ConfigProblem::error(
                codes::ADMIN_BOOTSTRAP_INVALID,
                "admin_bootstrap.email",
                "must be an e-mail address",
            ));
        }
    } else if boot.password.is_some() {
        problems.push(ConfigProblem::error(
            codes::ADMIN_BOOTSTRAP_INVALID,
            "admin_bootstrap.email",
            "is required when admin_bootstrap.password is set",
        ));
    }
    if boot.create_dev_users && boot.dev_password.is_none() {
        problems.push(ConfigProblem::error(
            codes::ADMIN_BOOTSTRAP_INVALID,
            "admin_bootstrap.dev_password",
            "create_dev_users needs a dev_password secret reference (secret:dev_password)",
        ));
    }
    for (index, email) in boot
        .dev_admin_email
        .iter()
        .chain(boot.dev_checker_email.iter())
        .chain(boot.dev_merchant_email.iter())
        .chain(boot.dev_extra_admins.iter())
        .enumerate()
    {
        if !is_email_address(email) {
            problems.push(ConfigProblem::error(
                codes::ADMIN_BOOTSTRAP_INVALID,
                "admin_bootstrap.dev_extra_admins",
                format!("entry {index} ('{email}') must be an e-mail address"),
            ));
        }
    }
    if config.is_production() && boot.create_dev_users {
        problems.push(ConfigProblem::error(
            codes::ADMIN_BOOTSTRAP_INVALID,
            "admin_bootstrap.create_dev_users",
            "development user bootstrap is refused in a production deployment",
        ));
    }
    if let Some(worker) = Some(config.database.worker_role.as_str()).filter(|r| !r.is_empty()) {
        if !is_identifier(worker) || worker.to_ascii_lowercase().starts_with("pg_") {
            problems.push(ConfigProblem::error(
                codes::RESERVED_ROLE_NAME,
                "database.worker_role",
                "must be a PostgreSQL identifier that does not start with pg_",
            ));
        }
    }
}

/// Topology safety and optimization audit for multi-host & production readiness.
#[must_use]
pub fn audit_topology(config: &PgctlConfig) -> Vec<ConfigProblem> {
    let mut problems = Vec::new();
    if config.is_production() {
        for (index, host) in config.hosts.iter().enumerate() {
            let has_db = host.has_role(Role::Db)
                || host.has_role(Role::PgPrimary)
                || host.has_role(Role::PgReplica);
            let has_public_edge = host.has_role(Role::Merchant) || host.has_role(Role::Checkout);
            if has_db && has_public_edge {
                problems.push(ConfigProblem::warning(
                    codes::PROD_DB_ON_PUBLIC_EDGE,
                    format!("hosts[{index}]"),
                    format!(
                        "host '{}' runs PostgreSQL alongside a public internet edge in production; split data and public DMZ tiers onto separate machines",
                        host.name
                    ),
                ));
            }
            if host.has_role(Role::Backup) && host.has_role(Role::PgPrimary) {
                problems.push(ConfigProblem::warning(
                    codes::PROD_BACKUP_ON_PRIMARY_HOST,
                    format!("hosts[{index}]"),
                    format!(
                        "host '{}' runs backup storage alongside the PostgreSQL primary in production; place backups on a dedicated host for failure isolation",
                        host.name
                    ),
                ));
            }
        }
    }
    if config.hosts_with_role(Role::Core).len() >= 2 && !config.database.pgbouncer {
        problems.push(ConfigProblem::warning(
            codes::MULTI_CORE_PGBOUNCER_RECOMMENDED,
            "database.pgbouncer",
            "multiple core hosts are configured without PgBouncer transaction pooling",
        ));
    }
    problems
}

/// Validate resolved plain-text secrets (checking weakness without exposing values).
#[must_use]
pub fn validate_secrets(
    config: &PgctlConfig,
    secrets: &BTreeMap<String, String>,
) -> Vec<ConfigProblem> {
    let mut problems = Vec::new();
    let refs: [(&str, Option<&String>); 32] = [
        (
            "database.owner_password",
            config.database.owner_password.as_ref(),
        ),
        (
            "database.app_password",
            config.database.app_password.as_ref(),
        ),
        (
            "database.worker_password",
            config.database.worker_password.as_ref(),
        ),
        (
            "database.replication_password",
            config.database.replication_password.as_ref(),
        ),
        (
            "audit_database.password",
            config.audit_database.password.as_ref(),
        ),
        (
            "log_database.password",
            config.log_database.password.as_ref(),
        ),
        ("redis.password", config.redis.password.as_ref()),
        (
            "communication.smtp.password",
            config.communication.smtp.password.as_ref(),
        ),
        (
            "communication.sms.webhook_secret",
            config.communication.sms.webhook_secret.as_ref(),
        ),
        (
            "communication.google.client_secret",
            config.communication.google.client_secret.as_ref(),
        ),
        (
            "services.core.kms_master_key",
            config.services.core.kms_master_key.as_ref(),
        ),
        (
            "services.core.kms_master_key_hex",
            config.services.core.kms_master_key_hex.as_ref(),
        ),
        (
            "services.core.session_signing_ed25519_seed",
            config.services.core.session_signing_ed25519_seed.as_ref(),
        ),
        ("object_storage.kek", config.object_storage.kek.as_ref()),
        (
            "object_storage.live_kek",
            config.object_storage.live_kek.as_ref(),
        ),
        (
            "object_storage.sandbox_kek",
            config.object_storage.sandbox_kek.as_ref(),
        ),
        ("backup.access_key", config.backup.access_key.as_ref()),
        ("backup.secret_key", config.backup.secret_key.as_ref()),
        (
            "backup.encryption_key",
            config.backup.encryption_key.as_ref(),
        ),
        (
            "services.fake_rails.admin_password",
            config.services.fake_rails.admin_password.as_ref(),
        ),
        (
            "services.fake_rails.jwt_secret",
            config.services.fake_rails.jwt_secret.as_ref(),
        ),
        (
            "services.fake_rails.seeder_token",
            config.services.fake_rails.seeder_token.as_ref(),
        ),
        (
            "services.fake_rails.control_token",
            config.services.fake_rails.control_token.as_ref(),
        ),
        (
            "observability.grafana.admin_password",
            config.observability.grafana.admin_password.as_ref(),
        ),
        (
            "admin_bootstrap.password",
            config.admin_bootstrap.password.as_ref(),
        ),
        (
            "admin_bootstrap.dev_password",
            config.admin_bootstrap.dev_password.as_ref(),
        ),
        (
            "uat_studio.basic_auth_password",
            config.uat_studio.basic_auth_password.as_ref(),
        ),
        (
            "uat_studio.data_lab_password",
            config.uat_studio.data_lab_password.as_ref(),
        ),
        (
            "uat_studio.operator_password",
            config.uat_studio.operator_password.as_ref(),
        ),
        (
            "uat_studio.verifier_password",
            config.uat_studio.verifier_password.as_ref(),
        ),
        (
            "uat_studio.case_b_owner_password",
            config.uat_studio.case_b_owner_password.as_ref(),
        ),
        (
            "storage.patroni.restapi_password",
            config.storage.patroni.restapi_password.as_ref(),
        ),
    ];
    for (path, reference) in refs {
        let Some(ref_str) = reference else { continue };
        let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
        if let Some(val) = crate::secrets_registry::lookup_secret(secrets, key) {
            if let Some(reason) = weak_secret_reason(val) {
                problems.push(ConfigProblem::warning(
                    codes::WEAK_SECRET,
                    format!("secrets.{path}"),
                    format!("secret for {path} {reason}"),
                ));
            }
        }
    }
    for (path, reference) in [
        (
            "uat_studio.data_lab_password",
            config.uat_studio.data_lab_password.as_deref(),
        ),
        (
            "uat_studio.operator_password",
            config.uat_studio.operator_password.as_deref(),
        ),
        (
            "uat_studio.verifier_password",
            config.uat_studio.verifier_password.as_deref(),
        ),
        (
            "uat_studio.case_b_owner_password",
            config.uat_studio.case_b_owner_password.as_deref(),
        ),
    ] {
        let Some(ref_str) = reference.map(str::trim).filter(|value| !value.is_empty()) else {
            continue;
        };
        let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
        if crate::secrets_registry::lookup_secret(secrets, key).is_none() {
            problems.push(ConfigProblem::error(
                codes::SECRET_REFERENCE_INVALID,
                format!("secrets.{path}"),
                format!("secret for {path} ({ref_str}) is not present in the secret store"),
            ));
        }
    }
    if config.object_storage_active() && config.is_production() {
        for (path, reference) in [
            (
                "object_storage.live_kek",
                config.object_storage.live_kek.as_deref(),
            ),
            (
                "object_storage.sandbox_kek",
                config.object_storage.sandbox_kek.as_deref(),
            ),
        ] {
            let Some(ref_str) = reference else {
                continue;
            };
            let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
            if crate::secrets_registry::lookup_secret(secrets, key).is_none() {
                problems.push(ConfigProblem::error(
                    codes::OBJECT_STORAGE_KEK_REQUIRED,
                    format!("secrets.{path}"),
                    format!("secret for {path} is not present in the secret store (required in production)"),
                ));
            }
        }
        if let (Some(live), Some(sandbox)) = (
            config.object_storage.live_kek.as_deref(),
            config.object_storage.sandbox_kek.as_deref(),
        ) {
            let live_key = live.strip_prefix("secret:").unwrap_or(live);
            let sandbox_key = sandbox.strip_prefix("secret:").unwrap_or(sandbox);
            if let (Some(live_val), Some(sandbox_val)) = (
                crate::secrets_registry::lookup_secret(secrets, live_key),
                crate::secrets_registry::lookup_secret(secrets, sandbox_key),
            ) {
                if live_val.trim() == sandbox_val.trim() {
                    problems.push(ConfigProblem::error(
                        codes::OBJECT_STORAGE_KEK_SHARED,
                        "secrets.object_storage.sandbox_kek",
                        "Live and Sandbox per-plane KEK secrets must not contain the same key material in production",
                    ));
                }
            }
        }
    }
    if config.services.fake_rails.enabled {
        for (path, reference) in [
            (
                "services.fake_rails.admin_password",
                config.services.fake_rails.admin_password.as_deref(),
            ),
            (
                "services.fake_rails.jwt_secret",
                config.services.fake_rails.jwt_secret.as_deref(),
            ),
            (
                "services.fake_rails.seeder_token",
                config.services.fake_rails.seeder_token.as_deref(),
            ),
            (
                "services.fake_rails.control_token",
                config.services.fake_rails.control_token.as_deref(),
            ),
            (
                "services.fake_rails.provider_api_key",
                config.services.fake_rails.provider_api_key.as_deref(),
            ),
            (
                "services.fake_rails.provider_api_secret",
                config.services.fake_rails.provider_api_secret.as_deref(),
            ),
            (
                "services.fake_rails.webhook_rsa_private_key",
                config
                    .services
                    .fake_rails
                    .webhook_rsa_private_key
                    .as_deref(),
            ),
        ] {
            let trimmed = reference.map(str::trim).filter(|value| !value.is_empty());
            let Some(ref_str) = trimmed else {
                if config.is_production() {
                    problems.push(ConfigProblem::error(
                        codes::FAKE_RAILS_SECRET_REQUIRED,
                        "secrets",
                        format!("secret for {path} is required in production"),
                    ));
                }
                continue;
            };
            let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
            match crate::secrets_registry::lookup_secret(secrets, key) {
                None => {
                    if config.is_production() {
                        problems.push(ConfigProblem::error(
                            codes::FAKE_RAILS_SECRET_REQUIRED,
                            format!("secrets.{path}"),
                            format!(
                                "secret for {path} is not present in the secret store (required in production)"
                            ),
                        ));
                    }
                }
                Some(val) => {
                    if path == "services.fake_rails.webhook_rsa_private_key" {
                        if let Err(reason) =
                            crate::fake_rails_key::decode_fake_rails_webhook_rsa_key(val)
                        {
                            problems.push(ConfigProblem::error(
                                codes::FAKE_RAILS_WEBHOOK_RSA_KEY_INVALID,
                                format!("secrets.{path}"),
                                format!("Fake Rails webhook RSA key {reason}"),
                            ));
                        }
                    } else if let Some(reason) = weak_secret_reason(val) {
                        problems.push(ConfigProblem::error(
                            codes::FAKE_RAILS_WEAK_SECRET,
                            format!("secrets.{path}"),
                            format!("secret for {path} {reason}"),
                        ));
                    }
                }
            }
        }
        if config.services.fake_rails.store_mode == crate::model::FakeRailsStoreMode::Postgres {
            let has_url = config
                .services
                .fake_rails
                .database_url
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty());
            let password = config
                .services
                .fake_rails
                .database_password
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            match password {
                Some(reference) => {
                    let key = reference.strip_prefix("secret:").unwrap_or(reference);
                    match crate::secrets_registry::lookup_secret(secrets, key) {
                        None => problems.push(ConfigProblem::error(
                            codes::FAKE_RAILS_SECRET_REQUIRED,
                            "services.fake_rails.database_password",
                            "secret for the Fake Rails database password is not present in the secret store",
                        )),
                        Some(value) => {
                            if let Some(reason) = weak_secret_reason(value) {
                                problems.push(ConfigProblem::error(
                                    codes::FAKE_RAILS_WEAK_SECRET,
                                    "services.fake_rails.database_password",
                                    format!("Fake Rails database password {reason}"),
                                ));
                            }
                        }
                    }
                }
                None if !has_url && config.is_production() => problems.push(ConfigProblem::error(
                    codes::FAKE_RAILS_SECRET_REQUIRED,
                    "services.fake_rails.database_password",
                    "services.fake_rails.database_password (FAKE_RAILS_DB_PASSWORD) is required in production when no database_url secret reference is configured",
                )),
                None => {}
            }
            if let Some(reference) = config
                .services
                .fake_rails
                .database_url
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                let key = reference.strip_prefix("secret:").unwrap_or(reference);
                if crate::secrets_registry::lookup_secret(secrets, key).is_none()
                    && config.is_production()
                {
                    problems.push(ConfigProblem::error(
                        codes::FAKE_RAILS_SECRET_REQUIRED,
                        "services.fake_rails.database_url",
                        "FAKE_RAILS_DATABASE_URL secret is not present in the secret store",
                    ));
                }
            }
        }
    }
    if config.state_backup.enabled {
        if let Some(ref_str) = config.state_backup.passphrase.as_deref() {
            let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
            match crate::secrets_registry::lookup_secret(secrets, key) {
                None => {
                    problems.push(ConfigProblem::error(
                        codes::STATE_BACKUP_PASSPHRASE_REQUIRED,
                        "secrets.state_backup.passphrase",
                        "DEPLOY_STATE_BACKUP_PASSPHRASE is not present in the secret store",
                    ));
                }
                Some(val) => {
                    let trimmed = val.trim();
                    let char_len = trimmed.chars().count();
                    let distinct: std::collections::BTreeSet<char> = trimmed.chars().collect();
                    if char_len < 16 || distinct.len() < 8 || weak_secret_reason(trimmed).is_some()
                    {
                        problems.push(ConfigProblem::error(
                            codes::STATE_BACKUP_PASSPHRASE_WEAK,
                            "secrets.state_backup.passphrase",
                            "state backup passphrase must be at least 16 characters with >= 8 distinct characters and no placeholder words",
                        ));
                    }
                }
            }
        }
        for (path, reference) in [
            (
                "state_backup.gdrive.oauth_client_secret",
                config.state_backup.gdrive.oauth_client_secret.as_deref(),
            ),
            (
                "state_backup.gdrive.oauth_refresh_token",
                config.state_backup.gdrive.oauth_refresh_token.as_deref(),
            ),
            (
                "state_backup.gdrive.service_account_json",
                config.state_backup.gdrive.service_account_json.as_deref(),
            ),
        ] {
            if let Some(ref_str) = reference {
                let key = ref_str.strip_prefix("secret:").unwrap_or(ref_str);
                if let Some(val) = crate::secrets_registry::lookup_secret(secrets, key) {
                    if looks_like_google_public_api_key(val) {
                        problems.push(ConfigProblem::error(
                            codes::STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED,
                            format!("secrets.{path}"),
                            "Google Drive API v3 does not allow private file uploads with a public API key (AIza...); use OAuth 2.0 (`pgctl state gdrive-auth`) or a Service Account JSON key",
                        ));
                    }
                }
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Backup, BackupEngine, Environment, Host, ObjectStorage, Role, Sandbox};

    fn host(name: &str, role: Role, ip: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: ip.to_owned(),
            roles: vec![role],
            private_ip: ip.to_owned(),
            ..Host::default()
        }
    }

    fn base() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", Role::Core, "10.0.0.11"),
            host("admin-1", Role::Admin, "10.0.0.30"),
            host("web-1", Role::Merchant, "203.0.113.10"),
        ];
        config.hosts[2].roles.push(Role::Checkout);
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        config.database.mode = DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.tls = true;
        config.tls.mode = TlsMode::Certbot;
        config.tls.certbot_domains = vec![
            "merchant.example.ly".to_owned(),
            "pay.example.ly".to_owned(),
        ];
        config.services.edges.merchant.public_host = Some("merchant.example.ly".to_owned());
        config.services.edges.checkout.public_host = Some("pay.example.ly".to_owned());
        config.state_backup.passphrase = Some("secret:deploy_state_backup_passphrase".to_owned());
        config.state_backup.gdrive.folder_id = Some("1AbCdEfGhIjKlMnOpQrStUvWxYz012345".to_owned());
        config.state_backup.gdrive.service_account_json =
            Some("secret:deploy_state_gdrive_service_account_json".to_owned());
        config
    }

    fn codes(config: &PgctlConfig) -> Vec<&'static str> {
        let mut codes: Vec<&'static str> = validate(config)
            .into_iter()
            .map(|problem| problem.code)
            .collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    }

    #[test]
    fn public_admin_needs_acknowledgement_outside_development_and_test() {
        let mut config = base();
        config.services.edges.admin.public_host = Some("admin.example.ly".to_owned());
        config
            .tls
            .certbot_domains
            .push("admin.example.ly".to_owned());
        config.services.edges.admin.nginx_port = 443;
        config.services.edges.admin.expose_public = true;

        // Development: allowed without the acknowledgement, but always reported.
        assert!(codes(&config).contains(&codes::ADMIN_PUBLIC_EXPOSURE));
        assert!(!codes(&config).contains(&codes::ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED));

        // Staging and production: refused until the risk is acknowledged.
        for environment in [Environment::Staging, Environment::Production] {
            config.deployment.environment = environment;
            config.services.edges.admin.acknowledge_public_risk = false;
            assert!(codes(&config).contains(&codes::ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED));
            config.services.edges.admin.acknowledge_public_risk = true;
            assert!(!codes(&config).contains(&codes::ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED));
            assert!(codes(&config).contains(&codes::ADMIN_PUBLIC_EXPOSURE));
        }

        // Exposure without a public host is an error.
        config.services.edges.admin.public_host = None;
        assert!(codes(&config).contains(&codes::ADMIN_PUBLIC_HOST_REQUIRED));
    }

    #[test]
    fn dev_users_need_a_password_reference_and_valid_emails() {
        let mut config = base();
        config.admin_bootstrap.create_dev_users = true;
        assert!(codes(&config).contains(&codes::ADMIN_BOOTSTRAP_INVALID));
        config.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());
        assert!(!codes(&config).contains(&codes::ADMIN_BOOTSTRAP_INVALID));
        config.admin_bootstrap.dev_extra_admins = vec!["not-an-email".to_owned()];
        assert!(codes(&config).contains(&codes::ADMIN_BOOTSTRAP_INVALID));
        config.admin_bootstrap.dev_extra_admins = vec!["ok@pg.dev".to_owned()];
        config.admin_bootstrap.dev_password = Some("plaintext".to_owned());
        assert!(codes(&config).contains(&codes::SECRET_REFERENCE_INVALID));
    }

    #[test]
    fn public_uat_studio_requires_basic_auth() {
        let mut config = base();
        config.uat_studio.enabled = true;
        config.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());
        config.uat_studio.domain = Some("uat.example.ly".to_owned());
        assert!(codes(&config).contains(&codes::INVALID_ENV_VALUE));
        config.uat_studio.basic_auth_user = Some("uat".to_owned());
        config.uat_studio.basic_auth_password = Some("secret:uat_password".to_owned());
        assert!(!codes(&config).contains(&codes::INVALID_ENV_VALUE));
        let problems = validate(&config);
        assert!(problems
            .iter()
            .all(|problem| problem.message != crate::uat::UAT_PASSWORD_INPUT_REQUIRED));
        config.uat_studio.tracks = vec!["salem".to_owned()];
        let problems = validate(&config);
        let track = problems
            .iter()
            .find(|problem| problem.path == "uat_studio.tracks")
            .expect("non-empty tracks must be rejected");
        assert_eq!(
            track.message,
            "UAT_STUDIO_TRACKS is not supported by the UAT v2 server; remove it from the env file."
        );
        config.uat_studio.tracks = vec![String::new()];
        assert!(!codes(&config).contains(&codes::INVALID_ENV_VALUE));
    }

    #[test]
    fn uat_fixture_passwords_fall_back_to_dev_password_or_explicit_overrides() {
        let mut config = base();
        config.uat_studio.enabled = true;
        config.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());
        assert!(!validate(&config)
            .iter()
            .any(|problem| { problem.message == crate::uat::UAT_PASSWORD_INPUT_REQUIRED }));

        config.admin_bootstrap.dev_password = None;
        let problems = validate(&config);
        let missing: Vec<&ConfigProblem> = problems
            .iter()
            .filter(|problem| problem.message == crate::uat::UAT_PASSWORD_INPUT_REQUIRED)
            .collect();
        assert_eq!(missing.len(), 4, "{problems:?}");
        for path in [
            "uat_studio.data_lab_password",
            "uat_studio.operator_password",
            "uat_studio.verifier_password",
            "uat_studio.case_b_owner_password",
        ] {
            assert!(missing.iter().any(|problem| problem.path == path), "{path}");
        }

        config.uat_studio.data_lab_password = Some("secret:uat_data_lab_password".to_owned());
        config.uat_studio.operator_password = Some("secret:uat_operator_password".to_owned());
        config.uat_studio.verifier_password = Some("secret:uat_verifier_password".to_owned());
        config.uat_studio.case_b_owner_password =
            Some("secret:uat_case_b_owner_password".to_owned());
        assert!(!validate(&config)
            .iter()
            .any(|problem| { problem.message == crate::uat::UAT_PASSWORD_INPUT_REQUIRED }));
    }

    #[test]
    fn uat_fixture_validation_checks_lab_merchant_hosts_and_explicit_secret_refs() {
        let mut config = base();
        config.uat_studio.enabled = true;
        config.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());

        config.uat_studio.lab_merchant_id = "not-a-uuid".to_owned();
        let problems = validate(&config);
        assert!(problems
            .iter()
            .any(|problem| problem.path == "uat_studio.lab_merchant_id"));
        config.uat_studio.lab_merchant_id = "0192f6a0-1111-7111-8111-111111111111".to_owned();

        config.uat_studio.allowed_hosts.clear();
        let problems = validate(&config);
        assert!(problems
            .iter()
            .any(|problem| problem.path == "uat_studio.allowed_hosts"));
        config.uat_studio.allowed_hosts = vec!["127.0.0.1".to_owned()];

        // An explicit reference that is present must resolve; it never falls back to
        // `DEV_PASSWORD` in validation.
        config.uat_studio.data_lab_password = Some("secret:uat_data_lab_password".to_owned());
        let mut secrets = BTreeMap::new();
        secrets.insert(
            "DEV_PASSWORD".to_owned(),
            "fallback-password-value".to_owned(),
        );
        let problems = validate_secrets(&config, &secrets);
        let problem = problems
            .iter()
            .find(|problem| problem.path == "secrets.uat_studio.data_lab_password")
            .expect("missing explicit UAT password secret must be reported");
        assert!(problem.message.contains("secret:uat_data_lab_password"));
        assert!(!problem.message.contains("fallback-password-value"));
        secrets.insert(
            "UAT_DATA_LAB_PASSWORD".to_owned(),
            "Zx9#mQ2vLx7$Rw4nZt8B".to_owned(),
        );
        assert!(!validate_secrets(&config, &secrets)
            .iter()
            .any(|problem| problem.path == "secrets.uat_studio.data_lab_password"));
    }

    #[test]
    fn session_signing_v2_requires_the_seed_and_bounds_the_refresh_ttl() {
        let mut config = base();
        config.services.core.session_signing_v2_enabled = true;
        assert!(codes(&config).contains(&codes::SECRET_REFERENCE_INVALID));

        config.services.core.session_signing_ed25519_seed =
            Some("secret:session_signing_ed25519_seed".to_owned());
        assert!(!crate::problem::has_errors(&validate(&config)));

        config.services.core.session_refresh_ttl_seconds = 0;
        assert!(codes(&config).contains(&codes::INVALID_ENV_VALUE));
        config.services.core.session_refresh_ttl_seconds = 3_600;

        config.services.core.session_signing_key_id = Some("bad key id".to_owned());
        assert!(codes(&config).contains(&codes::INVALID_ENV_VALUE));
    }

    #[test]
    fn vault_v2_versions_must_be_positive_keyed_versions() {
        let mut config = base();
        config.services.core.vault_v2_write_enabled = true;
        config
            .services
            .core
            .vault_v2_active_versions
            .insert("pii-enc".to_owned(), 2);
        assert!(!crate::problem::has_errors(&validate(&config)));

        config
            .services
            .core
            .vault_v2_active_versions
            .insert("bad key".to_owned(), 1);
        assert!(codes(&config).contains(&codes::INVALID_ENV_VALUE));

        let mut empty = base();
        empty.services.core.vault_v2_write_enabled = true;
        assert!(validate(&empty).iter().any(|problem| problem.path
            == "services.core.vault_v2_active_versions"
            && !problem.is_error()));
    }

    #[test]
    fn a_clean_development_document_has_no_errors() {
        let problems = validate(&base());
        assert!(!crate::problem::has_errors(&problems), "{problems:?}");
    }

    #[test]
    fn production_requires_public_tls() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.tls.mode = TlsMode::SelfSigned;
        assert!(codes(&config).contains(&codes::PRODUCTION_REQUIRES_TLS));
    }

    #[test]
    fn fake_rails_is_mandatory_and_production_is_accepted_with_hardening() {
        let mut config = base();
        config.services.fake_rails.enabled = false;
        assert!(codes(&config).contains(&codes::FAKE_RAILS_MANDATORY));
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        assert!(validate(&config).iter().any(|problem| {
            problem.code == codes::FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED && !problem.is_error()
        }));

        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.fake_rails.allow_in_production = true;
        config.services.fake_rails.public_base_url = "http://10.0.0.60:8444".to_owned();
        config.services.fake_rails.ssl = false;
        config.services.fake_rails.allowed_cidrs =
            vec!["0.0.0.0/0".to_owned(), "10.0.0.0/8".to_owned()];
        config.services.fake_rails.admin_password = None;
        let found = codes(&config);
        assert!(!found.contains(&codes::FAKE_RAILS_PRODUCTION_GUARD_BLOCKED));
        assert!(found.contains(&codes::FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS));
        assert!(found.contains(&codes::FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION));
        assert!(found.contains(&codes::FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION));
        assert!(found.contains(&codes::FAKE_RAILS_SECRET_REQUIRED));

        // Explicit hardening clears the production-foundation findings.
        config.services.fake_rails.public_base_url = "https://fakerails.internal:8444".to_owned();
        config.services.fake_rails.ssl = true;
        config.services.fake_rails.allowed_cidrs = vec!["10.0.0.0/24".to_owned()];
        config.services.fake_rails.admin_password =
            Some("secret:fake_rails_admin_password".to_owned());
        config.services.fake_rails.jwt_secret = Some("secret:fake_rails_jwt_secret".to_owned());
        config.services.fake_rails.seeder_token = Some("secret:fake_rails_seeder_token".to_owned());
        config.services.fake_rails.control_token =
            Some("secret:fake_rails_control_token".to_owned());
        config.services.fake_rails.webhook_rsa_private_key =
            Some("secret:fake_rails_webhook_rsa_private_key".to_owned());
        config.services.fake_rails.allow_in_production = false;
        let found = codes(&config);
        for absent in [
            codes::FAKE_RAILS_PUBLIC_URL_REQUIRES_HTTPS,
            codes::FAKE_RAILS_TLS_REQUIRED_IN_PRODUCTION,
            codes::FAKE_RAILS_BROAD_ALLOWLIST_IN_PRODUCTION,
            codes::FAKE_RAILS_SECRET_REQUIRED,
            codes::FAKE_RAILS_ALLOW_IN_PRODUCTION_DEPRECATED,
        ] {
            assert!(
                !found.contains(&absent),
                "{absent} still present: {found:?}"
            );
        }
    }

    #[test]
    fn production_fake_rails_rejects_weak_secret_values() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.fake_rails.admin_password =
            Some("secret:fake_rails_admin_password".to_owned());
        config.services.fake_rails.jwt_secret = Some("secret:fake_rails_jwt_secret".to_owned());
        config.services.fake_rails.seeder_token = Some("secret:fake_rails_seeder_token".to_owned());
        config.services.fake_rails.control_token =
            Some("secret:fake_rails_control_token".to_owned());
        let secrets = BTreeMap::from([
            (
                "fake_rails_admin_password".to_owned(),
                "change-me-tester-password".to_owned(),
            ),
            (
                "fake_rails_jwt_secret".to_owned(),
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            ),
            (
                "fake_rails_seeder_token".to_owned(),
                "Zt9#mQ2vLx7$Rw4nZt8BQqKf9mQ2vLx7".to_owned(),
            ),
            (
                "fake_rails_control_token".to_owned(),
                "Ml8#mQ2vLx7$Rw4nZt8BQqKf9mQ2vLx7".to_owned(),
            ),
        ]);
        let found: Vec<&str> = validate_secrets(&config, &secrets)
            .into_iter()
            .map(|problem| problem.code)
            .collect();
        assert!(found.contains(&codes::FAKE_RAILS_WEAK_SECRET));
    }

    #[test]
    fn fake_rails_nginx_port_must_leave_room_for_the_control_proxy() {
        let mut config = base();
        config.services.fake_rails.nginx_port = u16::MAX;
        assert!(codes(&config).contains(&codes::INVALID_SERVICE_PORT));
    }

    #[test]
    fn fake_rails_requires_a_core_plane_host_and_allows_remote_seed() {
        let mut config = base();
        config
            .hosts
            .push(host("rails-1", Role::FakeRails, "10.0.0.60"));
        // A core exists elsewhere: the internal-TLS control proxy carries /control.
        assert!(!codes(&config).contains(&codes::FAKE_RAILS_CONTROL_REQUIRES_CORE));
        assert!(!codes(&config).contains(&codes::FAKE_RAILS_REMOTE_SEED_UNSUPPORTED));

        // Remote synthetic seeding is supported through the Fake Rails provider vhost/public URL.
        config.deployment.testing_server = true;
        config.seed.run_synthetic = true;
        let found = codes(&config);
        assert!(!found.contains(&codes::FAKE_RAILS_REMOTE_SEED_UNSUPPORTED));
        assert!(!found.contains(&codes::SEED_PRODUCTION_GUARD));

        // No core-plane host at all: there is nobody to serve the control plane.
        let mut config = base();
        config.hosts.retain(|host| !host.has_role(Role::Core));
        config
            .hosts
            .push(host("rails-1", Role::FakeRails, "10.0.0.60"));
        assert!(codes(&config).contains(&codes::FAKE_RAILS_CONTROL_REQUIRES_CORE));

        // A dedicated Sandbox host that does not carry Role::Core counts as a core-plane host.
        let mut dedicated = base();
        dedicated.hosts.retain(|host| !host.has_role(Role::Core));
        dedicated
            .hosts
            .push(host("rails-1", Role::FakeRails, "10.0.0.60"));
        dedicated
            .hosts
            .push(host("sbx-1", Role::Admin, "10.0.0.70"));
        dedicated.hosts.last_mut().expect("sbx").roles.clear();
        dedicated.sandbox.host = Some("10.0.0.70".to_owned());
        assert!(!codes(&dedicated).contains(&codes::FAKE_RAILS_CONTROL_REQUIRES_CORE));

        // A co-located host keeps the loopback path and may seed.
        let mut config = base();
        config.deployment.testing_server = true;
        config.seed.run_synthetic = true;
        config
            .hosts
            .last_mut()
            .expect("rails host")
            .roles
            .push(Role::Core);
        assert!(!codes(&config).contains(&codes::FAKE_RAILS_REMOTE_SEED_UNSUPPORTED));
    }

    #[test]
    fn managed_storage_requires_tls() {
        let mut config = base();
        config.database.tls = false;
        assert!(codes(&config).contains(&codes::STORAGE_TLS_REQUIRED));
    }

    #[test]
    fn external_tls_uses_the_operator_ca_and_rejects_invalid_sslmode() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.fake_rails.enabled = false;
        config.database.mode = DatabaseMode::External;
        config.database.pgbouncer = false;
        config.database.tls = false;
        config.database.tls_mode = Some(DatabaseTlsMode::External);
        config.database.sslmode = Some("verify-ca".to_owned());

        let path_error = |config: &PgctlConfig| {
            validate(config)
                .into_iter()
                .any(|problem| problem.path == "database.ca_cert" && problem.is_error())
        };
        assert!(path_error(&config), "verify-ca without a CA must fail");

        config.database.ca_cert = Some("/etc/pg/external/ca.crt".to_owned());
        assert!(!path_error(&config));

        // verify-full may use the host root store (no ca_cert required).
        config.database.sslmode = Some("verify-full".to_owned());
        config.database.ca_cert = None;
        assert!(!validate(&config)
            .iter()
            .any(|problem| problem.is_error() && problem.path.starts_with("database.")));

        config.database.sslmode = Some("no-verify".to_owned());
        assert!(validate(&config)
            .iter()
            .any(|problem| problem.path == "database.sslmode" && problem.is_error()));
    }

    #[test]
    fn external_plaintext_is_allowed_but_reported_in_production() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.fake_rails.enabled = false;
        config.database.mode = DatabaseMode::External;
        config.database.pgbouncer = false;
        config.database.tls = false;
        config.database.tls_mode = Some(DatabaseTlsMode::Off);

        let problems = validate(&config);
        assert!(
            !problems
                .iter()
                .any(|problem| problem.is_error() && problem.path.starts_with("database.")),
            "{problems:?}"
        );
        assert!(problems
            .iter()
            .any(|problem| problem.path == "database.tls_mode" && !problem.is_error()));

        config.database.sslmode = Some("verify-full".to_owned());
        assert!(validate(&config)
            .iter()
            .any(|problem| problem.path == "database.sslmode" && problem.is_error()));
    }

    #[test]
    fn managed_tls_rejects_a_weaker_sslmode() {
        let mut config = base();
        config.database.sslmode = Some("require".to_owned());
        assert!(validate(&config)
            .iter()
            .any(|problem| problem.path == "database.sslmode" && problem.is_error()));
        config.database.sslmode = Some("verify-full".to_owned());
        assert!(!validate(&config)
            .iter()
            .any(|problem| problem.path == "database.sslmode" && problem.is_error()));
    }

    #[test]
    fn reserved_pg_role_names_are_rejected() {
        let mut config = base();
        config.database.owner_role = "pg_owner".to_owned();
        assert!(codes(&config).contains(&codes::RESERVED_ROLE_NAME));
    }

    #[test]
    fn sandbox_database_must_differ_from_live() {
        let mut config = base();
        config.sandbox = Sandbox {
            enabled: true,
            db_name: config.database.name.clone(),
            ..Sandbox::default()
        };
        assert!(codes(&config).contains(&codes::SANDBOX_DB_NAME_CONFLICT));
    }

    #[test]
    fn sandbox_and_fake_rails_are_mandatory() {
        let mut config = base();
        config.services.fake_rails.enabled = false;
        assert!(codes(&config).contains(&codes::FAKE_RAILS_MANDATORY));
        let mut config = base();
        config.sandbox.enabled = false;
        assert!(codes(&config).contains(&codes::SANDBOX_MANDATORY));
        assert!(!codes(&base()).contains(&codes::SANDBOX_MANDATORY));
        assert!(!codes(&base()).contains(&codes::FAKE_RAILS_MANDATORY));
    }

    #[test]
    fn object_storage_requires_a_host_and_a_kek_in_production() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.object_storage.enabled = true;
        config.object_storage = ObjectStorage::default();
        let problems = validate(&config);
        assert!(codes(&config).contains(&codes::OBJECT_STORAGE_HOST_REQUIRED));
        assert!(codes(&config).contains(&codes::OBJECT_STORAGE_KEK_REQUIRED));
        assert!(problems.iter().any(|problem| problem.path == "hosts"));
    }

    #[test]
    fn production_object_storage_requires_distinct_explicit_per_plane_keks() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.fake_rails.enabled = false;
        config.services.object_storage.enabled = true;
        config
            .hosts
            .push(host("obj-1", Role::ObjectStorage, "10.0.0.50"));
        config.object_storage = ObjectStorage {
            allowed_client_cns: vec![
                "object-storage-live-client".to_owned(),
                "object-storage-sandbox-client".to_owned(),
                "object-storage-client".to_owned(),
            ],
            ..ObjectStorage::default()
        };
        // Legacy shared KEK alone is not enough in production.
        config.object_storage.kek = Some("secret:object_storage_kek_keyring".to_owned());
        let problems = validate(&config);
        assert!(problems.iter().any(|problem| {
            problem.code == codes::OBJECT_STORAGE_KEK_REQUIRED
                && problem.path == "object_storage.live_kek"
        }));
        assert!(problems.iter().any(|problem| {
            problem.code == codes::OBJECT_STORAGE_KEK_REQUIRED
                && problem.path == "object_storage.sandbox_kek"
        }));

        // Same reference for both planes is refused.
        config.object_storage.live_kek = Some("secret:shared_keyring".to_owned());
        config.object_storage.sandbox_kek = Some("secret:shared_keyring".to_owned());
        let problems = validate(&config);
        assert!(problems
            .iter()
            .any(|problem| problem.code == codes::OBJECT_STORAGE_KEK_SHARED));

        // Distinct per-plane references pass validation (secret values checked separately).
        config.object_storage.live_kek = Some("secret:object_storage_live_kek_keyring".to_owned());
        config.object_storage.sandbox_kek =
            Some("secret:object_storage_sandbox_kek_keyring".to_owned());
        let problems = validate(&config);
        assert!(
            !problems.iter().any(|problem| {
                problem.is_error()
                    && (problem.path.starts_with("object_storage.live_kek")
                        || problem.path.starts_with("object_storage.sandbox_kek")
                        || problem.code == codes::OBJECT_STORAGE_KEK_SHARED)
            }),
            "{problems:?}"
        );

        // A missing per-plane client CN is refused.
        config
            .object_storage
            .allowed_client_cns
            .retain(|cn| cn != "object-storage-sandbox-client");
        let problems = validate(&config);
        assert!(problems.iter().any(|problem| {
            problem.code == codes::OBJECT_STORAGE_CLIENT_CN_REQUIRED
                && problem.message.contains("object-storage-sandbox-client")
        }));
    }

    #[test]
    fn object_storage_kek_must_be_a_reference_and_root_must_be_in_the_vault() {
        let mut config = base();
        config.services.object_storage.enabled = true;
        config
            .hosts
            .push(host("obj-1", Role::ObjectStorage, "10.0.0.50"));
        config.object_storage.kek =
            Some("v1:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff".to_owned());
        config.object_storage.root = "/etc/pg-object-storage".to_owned();
        let codes = codes(&config);
        assert!(codes.contains(&codes::OBJECT_STORAGE_KEK_MUST_BE_REFERENCE));
        assert!(codes.contains(&codes::OBJECT_STORAGE_ROOT_UNSAFE));
    }

    #[test]
    fn multi_node_requires_shared_storage() {
        let mut config = base();
        config.hosts.push(host("core-2", Role::Core, "10.0.0.12"));
        assert!(codes(&config).contains(&codes::MULTI_NODE_SHARED_STORAGE_REQUIRED));

        let mut config = base();
        config.hosts.push(host("core-2", Role::Core, "10.0.0.12"));
        config.services.object_storage.enabled = true;
        config
            .hosts
            .push(host("obj-1", Role::ObjectStorage, "10.0.0.50"));
        config.object_storage.kek = Some("secret:object_storage_kek_keyring".to_owned());
        assert!(!codes(&config).contains(&codes::MULTI_NODE_SHARED_STORAGE_REQUIRED));
    }

    #[test]
    fn a_separate_backup_host_requires_shared_storage() {
        let mut config = base();
        config.services.backup.enabled = true;
        config
            .hosts
            .push(host("backup-1", Role::Backup, "10.0.0.60"));
        assert!(codes(&config).contains(&codes::MULTI_NODE_SHARED_STORAGE_REQUIRED));
    }

    #[test]
    fn port_collisions_are_reported_per_listener() {
        let mut config = base();
        config.services.edges.admin.port = 4000;
        let problems = validate(&config);
        assert!(problems.iter().any(
            |problem| problem.code == codes::PORT_COLLISION && problem.message.contains("4000")
        ));
        assert!(problems
            .iter()
            .any(|problem| problem.path == "services.edges.admin.port"));
    }

    #[test]
    fn ssh_allowlist_is_validated_and_warns_when_world_open() {
        let mut config = base();
        config.network.ssh_allowlist = vec!["not-a-cidr".to_owned()];
        assert!(codes(&config).contains(&codes::INVALID_CIDR));

        config.network.ssh_allowlist = vec!["0.0.0.0/0".to_owned()];
        let problems = validate(&config);
        assert!(problems.iter().any(|problem| {
            problem.code == codes::SSH_WORLD_OPEN
                && problem.severity == crate::problem::Severity::Warning
        }));
    }

    #[test]
    fn trusted_proxies_and_cors_are_validated() {
        let mut config = base();
        config.network.trusted_proxies = vec!["10.0.0.0/8".to_owned(), "not-a-cidr".to_owned()];
        config.network.cors_origins = vec![
            "https://*.example.ly".to_owned(),
            "https://app.example.ly".to_owned(),
        ];
        let codes = codes(&config);
        assert!(codes.contains(&codes::INVALID_CIDR));
        assert!(codes.contains(&codes::INVALID_CORS_ORIGIN));
    }

    #[test]
    fn a_world_open_lan_allowlist_needs_the_public_admin_acknowledgement() {
        let mut config = base();
        config.network.lan_allowlist = vec!["0.0.0.0/0".to_owned(), "::/0".to_owned()];
        assert!(codes(&config).contains(&codes::ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED));

        config.services.edges.admin.public_host = Some("admin.example.ly".to_owned());
        config
            .tls
            .certbot_domains
            .push("admin.example.ly".to_owned());
        config.services.edges.admin.expose_public = true;
        config.services.edges.admin.acknowledge_public_risk = true;
        assert!(!codes(&config).contains(&codes::ADMIN_PUBLIC_EXPOSURE_UNACKNOWLEDGED));
    }

    #[test]
    fn certbot_san_must_cover_every_public_host() {
        let mut config = base();
        config.services.edges.merchant.public_host = Some("merchant.other.ly".to_owned());
        assert!(codes(&config).contains(&codes::CERT_SAN_MISMATCH));
    }

    #[test]
    fn pan_keys_and_luhn_values_are_refused() {
        let mut config = base();
        config
            .extra
            .insert("PAN_RAIL".to_owned(), "edfali".to_owned());
        // 4111 1111 1111 1111 is a Luhn-valid test PAN.
        config
            .extra
            .insert("SMOKE_VALUE".to_owned(), "4111 1111 1111 1111".to_owned());
        let problems = validate(&config);
        assert_eq!(
            problems
                .iter()
                .filter(|problem| problem.code == codes::PAN_RAIL_GUARD)
                .count(),
            2
        );
    }

    #[test]
    fn backup_s3_settings_are_cross_checked() {
        let mut config = base();
        config.services.backup.enabled = true;
        config.backup = Backup {
            bucket: Some("s3://pg-backups/prod".to_owned()),
            ..Backup::default()
        };
        assert!(codes(&config).contains(&codes::BACKUP_S3_INCOMPLETE));

        let mut config = base();
        config.services.backup.enabled = true;
        config.backup.engine = BackupEngine::Auto;
        config.backup.endpoint = Some("http://127.0.0.1:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        config.backup.s3_mode = S3Mode::ManagedMinio;
        // The daemon API flag must not gate the object store: a managed MinIO is HTTP-only, so
        // production keeps `allow_insecure_http = false` and only enables the S3 switch.
        config.backup.allow_insecure_http = false;
        assert!(codes(&config).contains(&codes::BACKUP_S3_INSECURE_HTTP_FORBIDDEN));
        assert!(!codes(&config).contains(&codes::BACKUP_INSECURE_HTTP_FORBIDDEN));

        config.backup.s3_allow_insecure_http = true;
        assert!(!codes(&config).contains(&codes::BACKUP_S3_INSECURE_HTTP_FORBIDDEN));
    }

    #[test]
    fn cron_fields_reject_shell_metacharacters() {
        let mut config = base();
        config.backup.schedule.full = "0 2 * * *; rm -rf /".to_owned();
        assert!(codes(&config).contains(&codes::CRON_INVALID));
    }

    #[test]
    fn secret_references_must_use_the_secret_prefix() {
        let mut config = base();
        config.database.owner_password = Some("hunter2-not-a-reference".to_owned());
        assert!(codes(&config).contains(&codes::SECRET_REFERENCE_INVALID));
        config.database.owner_password = Some("secret:pg_db_password".to_owned());
        assert!(!codes(&config).contains(&codes::SECRET_REFERENCE_INVALID));
    }

    #[test]
    fn app_role_must_differ_from_the_owner() {
        let mut config = base();
        config.database.app_password = Some("secret:pg_app_password".to_owned());
        config.database.app_role = config.database.owner_role.clone();
        config.database.owner_password = Some("secret:pg_db_password".to_owned());
        assert!(codes(&config).contains(&codes::APP_ROLE_INVALID));
    }

    #[test]
    fn invalid_documents_report_version_hosts_and_ips() {
        let config = PgctlConfig {
            version: 9,
            hosts: vec![Host {
                name: "bad host".to_owned(),
                address: String::new(),
                roles: Vec::new(),
                private_ip: "10.0.0.999".to_owned(),
                ssh_user: "9root".to_owned(),
                ..Host::default()
            }],
            ..PgctlConfig::default()
        };
        let codes = codes(&config);
        assert!(codes.contains(&codes::INVALID_VERSION));
        assert!(codes.contains(&codes::INVALID_HOST_ADDRESS));
        assert!(codes.contains(&codes::INVALID_SSH_USER));
        assert!(codes.contains(&codes::INVALID_IP));
        assert!(codes.contains(&codes::NO_ROLES));
    }

    #[test]
    fn empty_document_reports_missing_hosts() {
        assert!(codes(&PgctlConfig::default()).contains(&codes::NO_HOSTS));
    }

    #[test]
    fn no_host_for_role_is_a_warning_only() {
        let mut config = base();
        config.services.fake_rails.enabled = true;
        config.redis.enabled = true;
        let problems = validate(&config);
        assert!(problems
            .iter()
            .any(|problem| problem.code == codes::NO_HOST_FOR_ROLE && !problem.is_error()));
    }

    #[test]
    fn luhn_and_pan_detection_match_the_ts_vectors() {
        assert!(luhn_valid("4111111111111111"));
        assert!(!luhn_valid("4111111111111112"));
        assert!(looks_like_card_pan("4111 1111 1111 1111"));
        assert!(looks_like_card_pan("card=4111-1111-1111-1111;"));
        assert!(!looks_like_card_pan("invoice 4111111111111112"));
        assert!(!looks_like_card_pan("order 1234567890123"));
        assert!(
            !looks_like_card_pan("x4111111111111111"),
            "no leading boundary"
        );
        assert!(
            !looks_like_card_pan("4111111111111111x"),
            "no trailing boundary"
        );
    }

    #[test]
    fn weak_secret_reasons_match_the_ts_vectors() {
        assert!(weak_secret_reason("change-me-strong-db-password").is_some());
        assert!(weak_secret_reason("aaaaaaaaaaaaaaaa").is_some());
        assert!(weak_secret_reason("abcabcabcabc").is_some());
        assert!(weak_secret_reason("abcdefghijkl").is_some());
        assert!(weak_secret_reason("0123456789").is_some());
        assert!(weak_secret_reason("Kf9#mQ2vLx7$Rw4nZt8B").is_none());
    }

    #[test]
    fn pan_key_segments_match_whole_words_only() {
        assert!(is_pan_key("CARD_NUMBER"));
        assert!(is_pan_key("PAN_RAILS"));
        assert!(is_pan_key("ACME_CVV2"));
        assert!(!is_pan_key("PANEL_COLOR"));
        assert!(!is_pan_key("CARD_HOLDER_NAME"));
    }

    #[test]
    fn watch_and_ssh_settings_are_validated() {
        let mut config = base();
        config.deployment.watch.window_minutes = 0;
        config.deployment.watch.max_error_bps = 20_000;
        config.hosts[0].sudo_password = Some("literal-password".to_owned());
        let found = codes(&config);
        assert!(found.contains(&codes::WATCH_INVALID));
        assert!(found.contains(&codes::SECRET_REFERENCE_INVALID));
        config.deployment.watch = crate::model::Watch::default();
        config.hosts[0].sudo_password = Some("secret:core_sudo".to_owned());
        assert!(!codes(&config).contains(&codes::WATCH_INVALID));
    }

    #[test]
    fn domain_and_path_helpers() {
        assert!(is_fqdn("merchant.example.ly"));
        assert!(!is_fqdn("localhost"));
        assert!(!is_fqdn("-bad.example.ly"));
        assert!(is_safe_abs_path("/var/lib/pg-object-storage/vault"));
        assert!(!is_safe_abs_path("/var/lib/../etc"));
        assert!(!is_safe_abs_path("relative/path"));
        assert!(is_cidr("::1/128"));
        assert!(!is_cidr("10.0.0.0"));
        assert!(is_https_url("https://10.0.0.11:4000"));
        assert!(!is_https_url("http://10.0.0.11:4000"));
        assert!(is_http_origin("https://app.example.ly:8443"));
        assert!(!is_http_origin("https://app.example.ly/path"));
        let sha = "a".repeat(64);
        assert!(is_hex_sha256(sha.as_str()));
        assert!(!is_hex_sha256("abc"));
        assert!(is_semver_triplet("1.4.4"));
        assert!(!is_semver_triplet("1.4"));
        assert!(is_barman_version("3.10"));
        assert!(is_barman_version("3.10.1"));
        assert!(!is_barman_version("3"));
        assert!(is_redis_memory("4gb"));
        assert!(is_redis_memory("512mb"));
        assert!(is_redis_memory("64b"));
        assert!(!is_redis_memory("4g"));
        assert!(!is_redis_memory("many"));
        assert!(is_bin_name("/usr/local/bin/wal-g"));
        assert!(!is_bin_name("wal g"));
        assert!(is_host_like("backup-vault@198.51.100.99:/mnt/offsite"));
        assert!(is_email_address("gateway@example.ly"));
        assert!(!is_email_address("gateway@example"));
        assert!(is_http_or_https_url("https://sms.example.ly/send"));
        assert!(!is_http_or_https_url("ftp://sms.example.ly"));
        assert!(is_postgres_url("postgresql://db.internal/pg"));
        assert!(!is_postgres_url("mysql://db.internal/pg"));
        assert!(is_dedicated_data_dir("/var/lib/minio/data"));
        assert!(!is_dedicated_data_dir("/var/lib"));
        assert!(is_object_storage_dir(
            "/var/lib/pg-object-storage/shared/certs"
        ));
        assert!(!is_object_storage_dir("/etc/pg"));
        assert!(is_timezone_identifier("Africa/Tripoli"));
        assert!(!is_timezone_identifier("Africa Tripoli"));
        assert!(is_currency_code("LYD"));
        assert!(!is_currency_code("LY"));
    }

    #[test]
    fn core_runtime_settings_are_validated() {
        let mut config = base();
        config.services.core.base_currency = "LY".to_owned();
        config.services.core.gateway_timezone = "Africa Tripoli".to_owned();
        config.services.core.storage_shard_count = 0;
        config.services.core.read_replica_max_lag_ms = 700_000;
        config.services.core.remote_dir = "relative/core".to_owned();
        config.services.core.kyb_scanner_mode = crate::model::KybScannerMode::Clamd;
        config.services.core.kyb_clamd_address = "not an address".to_owned();
        config.services.core.kyb_rescan_days = 3_700;
        config.deployment.rolling_batch_size = 0;
        config.deployment.bun_version = "latest".to_owned();
        config.deployment.bun_sha256 = Some("xyz".to_owned());
        let found = codes(&config);
        for expected in [
            codes::INVALID_CURRENCY,
            codes::INVALID_TIMEZONE,
            codes::INVALID_SERVICE_PORT,
            codes::PATH_INVALID,
            codes::INVALID_CLAMD_ADDRESS,
            codes::INVALID_VERSION_TAG,
        ] {
            assert!(found.contains(&expected), "{expected} missing: {found:?}");
        }
    }

    #[test]
    fn test_server_flag_is_refused_in_production() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.core.is_test_server = true;
        let found = codes(&config);
        assert!(found.contains(&codes::TESTING_SERVER_PRODUCTION_FORBIDDEN));
        // Legacy alias only; the new field has the same refusal.
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.deployment.testing_server = true;
        let found = codes(&config);
        assert!(found.contains(&codes::TESTING_SERVER_PRODUCTION_FORBIDDEN));
        // Non-production testing server is accepted (warning for the legacy alias only).
        let mut dev = base();
        dev.deployment.testing_server = true;
        assert!(!codes(&dev).contains(&codes::TESTING_SERVER_PRODUCTION_FORBIDDEN));
        let mut legacy = base();
        legacy.services.core.is_test_server = true;
        let found = codes(&legacy);
        assert!(found.contains(&codes::DEPRECATED_IS_TEST_SERVER));
        assert!(!found.contains(&codes::TESTING_SERVER_PRODUCTION_FORBIDDEN));
    }

    #[test]
    fn audit_and_log_databases_are_validated() {
        let mut config = base();
        config.audit_database.name = "bad-name".to_owned();
        config.audit_database.user = "pg_audit".to_owned();
        config.audit_database.ssh_user = "-bad".to_owned();
        config.audit_database.ssh_port = 0;
        config.log_database.name = "bad-name".to_owned();
        config.log_database.user = "pg_log".to_owned();
        config.log_database.retention_months = 0;
        let found = codes(&config);
        assert!(found.contains(&codes::INVALID_DATABASE_NAME));
        assert!(found.contains(&codes::RESERVED_ROLE_NAME));
        assert!(found.contains(&codes::INVALID_SSH_USER));
        assert!(found.contains(&codes::INVALID_SERVICE_PORT));
    }

    #[test]
    fn communication_settings_are_cross_checked() {
        let mut config = base();
        config.communication.email_enabled = true;
        config.communication.smtp.user = Some("smtp-user".to_owned());
        config.communication.smtp.from_email = Some("not-an-email".to_owned());
        config.communication.sms_enabled = true;
        config.communication.google.enabled = true;
        let found = codes(&config);
        assert!(found.contains(&codes::INVALID_EMAIL));
        assert!(found.contains(&codes::SECRET_REFERENCE_INVALID));
        assert!(found.contains(&codes::INVALID_URL));

        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.communication.smtp.security = crate::model::SmtpSecurity::None;
        config.communication.smtp.allow_insecure = true;
        config.communication.google.redirect_uri =
            Some("http://merchant.example.ly/auth/google/callback".to_owned());
        let found = codes(&config);
        assert!(found.contains(&codes::INVALID_URL));
    }

    #[test]
    fn communication_secrets_must_be_references() {
        let mut config = base();
        config.communication.smtp.password = Some("literal-password".to_owned());
        config.communication.sms.webhook_secret = Some("literal-secret".to_owned());
        config.communication.google.client_secret = Some("literal-client-secret".to_owned());
        config.services.core.kms_master_key = Some("literal-kms".to_owned());
        config.backup.encryption_key = Some("literal-backup-key".to_owned());
        config.services.fake_rails.jwt_secret = Some("literal-jwt".to_owned());
        let found = codes(&config);
        assert!(found.contains(&codes::SECRET_REFERENCE_INVALID));
    }

    #[test]
    fn backup_tuning_and_paths_are_validated() {
        let mut config = base();
        config.services.backup.enabled = true;
        config.backup.daemon_timeout_ms = 0;
        config.backup.alert_lag_seconds = 0;
        config.backup.scheduler_tick_ms = 0;
        config.backup.command_timeout_ms = 0;
        config.backup.walg_version = "latest".to_owned();
        config.backup.barman_version = "new".to_owned();
        config.backup.walg_bin = "bad bin".to_owned();
        config.backup.walg_sha256 = Some("xyz".to_owned());
        config.backup.secondary_ssh_target = "bad target".to_owned();
        config.backup.minio.data_dir = "/var/lib".to_owned();
        config.backup.minio.console_port = 0;
        config.backup.minio.version = "".to_owned();
        config.backup.allowed_client_cns = vec!["bad cn".to_owned()];
        config.backup.scratch_port = 0;
        config.backup.scratch_audit_port = 0;
        let found = codes(&config);
        assert!(found.contains(&codes::BACKUP_SETTING_INVALID));
        assert!(found.contains(&codes::INVALID_VERSION_TAG));
        assert!(found.contains(&codes::INVALID_COMMAND_NAME));
        assert!(found.contains(&codes::INVALID_SERVICE_PORT));
    }

    #[test]
    fn portal_and_fake_rails_settings_are_validated() {
        let mut config = base();
        config.services.edges.merchant.remote_dir = "relative".to_owned();
        config.services.edges.checkout.http_port = 443;
        config.services.edges.checkout.pay_rate_limit_max = 0;
        config.services.edges.merchant.ssl_mode = Some(TlsMode::Custom);
        config.services.fake_rails.remote_dir = "relative".to_owned();
        config.services.fake_rails.public_base_url = "ftp://fakerails".to_owned();
        config.services.fake_rails.allowed_cidrs = vec!["10.0.0.0".to_owned()];
        config.services.fake_rails.allowed_hosts = vec!["bad?host".to_owned()];
        config.services.fake_rails.admin_user = Some("x".to_owned());
        config.services.fake_rails.ssh_port = 0;
        config.redis.maxmemory = "lots".to_owned();
        config.redis.ssh_port = 0;
        let found = codes(&config);
        assert!(found.contains(&codes::PATH_INVALID));
        assert!(found.contains(&codes::PORT_COLLISION));
        assert!(found.contains(&codes::INVALID_SERVICE_PORT));
        assert!(found.contains(&codes::PRODUCTION_REQUIRES_TLS));
        assert!(found.contains(&codes::INVALID_URL));
        assert!(found.contains(&codes::INVALID_CIDR));
        assert!(found.contains(&codes::INVALID_HOST_ADDRESS));
        assert!(found.contains(&codes::INVALID_SSH_USER));
        assert!(found.contains(&codes::INVALID_REDIS_MEMORY));
    }

    #[test]
    fn testing_live_emulators_is_refused_in_production_and_requires_a_testing_server() {
        let mut production = base();
        production.deployment.environment = Environment::Production;
        production.seed.testing_live_emulators = true;
        let found = codes(&production);
        assert!(found.contains(&codes::TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN));

        let mut dev = base();
        dev.deployment.environment = Environment::Development;
        dev.deployment.testing_server = false;
        dev.seed.testing_live_emulators = true;
        let found = codes(&dev);
        assert!(found.contains(&codes::TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER));

        dev.deployment.testing_server = true;
        let found = codes(&dev);
        assert!(!found.contains(&codes::TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER));
        assert!(!found.contains(&codes::TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN));
    }

    #[test]
    fn sandbox_and_seed_settings_are_validated() {
        let mut config = base();
        config.sandbox.enabled = true;
        config.sandbox.remote_dir = config.services.core.remote_dir.clone();
        config.seed.run_synthetic = true;
        config.seed.key = String::new();
        config.seed.years_span = "99".to_owned();
        let found = codes(&config);
        assert!(found.contains(&codes::PATH_INVALID));
        assert!(found.contains(&codes::INVALID_SEED_SETTING));
        assert!(found.contains(&codes::SEED_PRODUCTION_GUARD));
    }

    #[test]
    fn observability_is_optional_and_needs_a_document_host() {
        let mut config = base();
        // Disabled: nothing is validated and nothing changes.
        assert!(!config.observability.enabled);
        assert!(
            !validate(&config)
                .iter()
                .any(|problem| problem.path.starts_with("observability")),
            "a disabled stack must not produce findings"
        );

        config.observability.enabled = true;
        let found = codes(&config);
        assert!(found.contains(&codes::OBSERVABILITY_HOST_REQUIRED));

        config.observability.host = Some("mon.example.ly".to_owned());
        let found = codes(&config);
        assert!(
            found.contains(&codes::OBSERVABILITY_HOST_UNKNOWN),
            "a host outside [[hosts]] cannot be deployed to"
        );

        config.observability.host = Some("core-1".to_owned());
        config.observability.postgres_exporter.enabled = false;
        let problems = validate(&config);
        assert!(
            !problems.iter().any(|problem| problem.is_error()),
            "{problems:?}"
        );
    }

    #[test]
    fn observability_ports_retention_and_secrets_are_validated() {
        let mut config = base();
        let observability = &mut config.observability;
        observability.enabled = true;
        observability.host = Some("10.0.0.11".to_owned());
        observability.prometheus.port = 4000; // collides with the core listener
        observability.alertmanager.port = 9090; // collides with Prometheus
        observability.grafana.port = 0;
        observability.prometheus.retention = "a month".to_owned();
        observability.prometheus.scrape_interval_seconds = 0;
        observability.prometheus.evaluation_interval_seconds = 5_000;
        observability.grafana.admin_password = Some("hunter2".to_owned());
        observability.postgres_exporter.data_source = Some("postgres://x".to_owned());
        observability.alert_rules_path = Some("relative.yml".to_owned());
        observability.node_exporter.hosts = vec!["ghost-1".to_owned()];
        observability.redis_exporter.enabled = true;
        observability.alert_rules = vec![
            crate::model::AlertRuleConfig {
                name: "not a name".to_owned(),
                expr: "up == 0\n".to_owned(),
                for_seconds: 100_000,
                severity: crate::model::AlertSeverity::Critical,
                summary: String::new(),
            },
            crate::model::AlertRuleConfig {
                name: "PgCoreDown".to_owned(),
                expr: "up == 0".to_owned(),
                ..crate::model::AlertRuleConfig::default()
            },
        ];
        let found = codes(&config);
        for expected in [
            codes::PORT_COLLISION,
            codes::INVALID_SERVICE_PORT,
            codes::OBSERVABILITY_RETENTION_INVALID,
            codes::OBSERVABILITY_SETTING_INVALID,
            codes::OBSERVABILITY_SECRET_REQUIRED,
            codes::OBSERVABILITY_HOST_UNKNOWN,
            codes::OBSERVABILITY_ALERT_RULE_INVALID,
            codes::PATH_INVALID,
        ] {
            assert!(found.contains(&expected), "missing {expected}: {found:?}");
        }

        // Duplicate inline names are refused; the summary of the second rule is empty.
        config.observability.alert_rules[1].name = "PgCoreDown".to_owned();
        config.observability.alert_rules[1].summary = "duplicate".to_owned();
        config
            .observability
            .alert_rules
            .push(crate::model::AlertRuleConfig {
                name: "PgCoreDown".to_owned(),
                expr: "up == 0".to_owned(),
                summary: "again".to_owned(),
                ..crate::model::AlertRuleConfig::default()
            });
        assert!(codes(&config).contains(&codes::OBSERVABILITY_ALERT_RULE_DUPLICATE));
    }

    #[test]
    fn observability_duration_and_alert_name_helpers_match_prometheus() {
        for value in ["15d", "6h", "1y", "30m", "500ms", "1s", "2w"] {
            assert!(is_prometheus_duration(value), "{value}");
        }
        for value in ["", "d", "0d", "15", "-1d", "15 d", "1.5h", "15dd"] {
            assert!(!is_prometheus_duration(value), "{value}");
        }
        for value in ["PgCoreDown", "_internal", "A1_b2"] {
            assert!(is_prometheus_alert_name(value), "{value}");
        }
        for value in ["", "1Up", "has space", "has-dash", "a.b"] {
            assert!(!is_prometheus_alert_name(value), "{value}");
        }
    }

    #[test]
    fn fake_rails_store_provider_auth_and_database_fields_are_validated() {
        let mut config = base();
        config.services.fake_rails.store_mode = crate::model::FakeRailsStoreMode::Sqlite;
        config.deployment.environment = Environment::Production;
        assert!(
            codes(&config).contains(&codes::FAKE_RAILS_STORE_INVALID),
            "production must refuse the embedded SQLite store"
        );

        let mut config = base();
        config.services.fake_rails.require_provider_auth = false;
        assert!(codes(&config).contains(&codes::FAKE_RAILS_PROVIDER_AUTH_REQUIRED));

        let mut config = base();
        config.database.name = "payment_gateway_fake_rails".to_owned();
        assert!(codes(&config).contains(&codes::FAKE_RAILS_DB_CONFIG_INVALID));

        let mut config = base();
        config.services.fake_rails.database_user = "pg_fake_rails".to_owned();
        assert!(codes(&config).contains(&codes::FAKE_RAILS_DB_CONFIG_INVALID));

        let mut config = base();
        config.services.fake_rails.ssl_cert_path = Some("/etc/pg/fake-rails.crt".to_owned());
        assert!(codes(&config).contains(&codes::INVALID_ENV_VALUE));
    }

    #[test]
    fn production_fake_rails_secret_refs_cover_database_and_provider_auth() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        let problems = validate_secrets(&config, &BTreeMap::new());
        for path in [
            "services.fake_rails.provider_api_key",
            "services.fake_rails.provider_api_secret",
            "services.fake_rails.database_password",
            "services.fake_rails.webhook_rsa_private_key",
        ] {
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.code == codes::FAKE_RAILS_SECRET_REQUIRED
                        && problem.message.contains(path)),
                "missing {path}: {problems:?}"
            );
        }

        for (field, secret) in [
            ("admin_password", "fake_rails_admin_password"),
            ("jwt_secret", "fake_rails_jwt_secret"),
            ("seeder_token", "fake_rails_seeder_token"),
            ("control_token", "fake_rails_control_token"),
            ("database_password", "fake_rails_password"),
            ("provider_api_key", "fake_rails_provider_api_key"),
            ("provider_api_secret", "fake_rails_provider_api_secret"),
            (
                "webhook_rsa_private_key",
                "fake_rails_webhook_rsa_private_key",
            ),
        ] {
            let reference = Some(format!("secret:{secret}"));
            match field {
                "admin_password" => config.services.fake_rails.admin_password = reference,
                "jwt_secret" => config.services.fake_rails.jwt_secret = reference,
                "seeder_token" => config.services.fake_rails.seeder_token = reference,
                "control_token" => config.services.fake_rails.control_token = reference,
                "database_password" => config.services.fake_rails.database_password = reference,
                "provider_api_key" => config.services.fake_rails.provider_api_key = reference,
                "provider_api_secret" => config.services.fake_rails.provider_api_secret = reference,
                "webhook_rsa_private_key" => {
                    config.services.fake_rails.webhook_rsa_private_key = reference
                }
                _ => unreachable!(),
            }
        }
        let webhook_pem =
            crate::fake_rails_key::generate_fake_rails_webhook_rsa_key_pem().expect("key");
        let secrets = BTreeMap::from([
            (
                "fake_rails_webhook_rsa_private_key".to_owned(),
                crate::fake_rails_key::encode_fake_rails_webhook_rsa_key(&webhook_pem),
            ),
            (
                "fake_rails_admin_password".to_owned(),
                "T7!qZ2#vL9@wR4$xK8&mN3".to_owned(),
            ),
            (
                "fake_rails_jwt_secret".to_owned(),
                "f3a8c2e19d7b6504a1e8c3f72b9d605e".to_owned(),
            ),
            (
                "fake_rails_seeder_token".to_owned(),
                "7b3e9d1c6a4f80e25d9c2b7a1f603e84".to_owned(),
            ),
            (
                "fake_rails_control_token".to_owned(),
                "c4f8e2a9b7d1635f0a1c9e7d2b4865f3".to_owned(),
            ),
            (
                "fake_rails_password".to_owned(),
                "N6#vB2!qM9@xK4$pT7&wR3".to_owned(),
            ),
            (
                "fake_rails_provider_api_key".to_owned(),
                "fk_uat_8c2e4a7f1b9d6053e2a8c4f1b7d9e605".to_owned(),
            ),
            (
                "fake_rails_provider_api_secret".to_owned(),
                "S8!dF2@hJ5#kL9$mN4%pQ".to_owned(),
            ),
        ]);
        let remaining: Vec<_> = validate_secrets(&config, &secrets)
            .into_iter()
            .filter(|problem| {
                matches!(
                    problem.code,
                    codes::FAKE_RAILS_SECRET_REQUIRED | codes::FAKE_RAILS_WEAK_SECRET
                )
            })
            .collect();
        assert!(
            remaining.is_empty(),
            "strong explicit references must clear the errors: {remaining:?}"
        );

        // A malformed or wrong-size webhook RSA key fails closed with a dedicated code.
        let mut bad = secrets.clone();
        bad.insert(
            "fake_rails_webhook_rsa_private_key".to_owned(),
            "base64:AAAA".to_owned(),
        );
        let invalid = validate_secrets(&config, &bad);
        assert!(
            invalid
                .iter()
                .any(|problem| problem.code == codes::FAKE_RAILS_WEBHOOK_RSA_KEY_INVALID),
            "{invalid:?}"
        );
    }

    #[test]
    fn production_forbids_auto_generate_missing_secrets_and_state_backup_disable() {
        let mut config = base();
        config.deployment.environment = Environment::Production;
        config.services.fake_rails.enabled = false;
        config.deployment.auto_generate_missing_secrets = true;
        config.state_backup.enabled = false;
        config.state_backup.require_server_drill_on_update = false;
        config.services.backup.enabled = true;
        config.state_backup.gdrive.endpoint_override = Some("http://127.0.0.1:8080".to_owned());
        let found = codes(&config);
        assert!(found.contains(&codes::PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS));
        assert!(found.contains(&codes::PRODUCTION_DATA_KEY_REQUIRED));
        assert!(found.contains(&codes::PRODUCTION_REQUIRES_STATE_BACKUP));
        assert!(found.contains(&codes::PRODUCTION_REQUIRES_SERVER_DRILL));
        assert!(found.contains(&codes::STATE_BACKUP_ENDPOINT_OVERRIDE_FORBIDDEN));
    }

    #[test]
    fn state_backup_rejects_public_api_keys_and_weak_passphrases() {
        let config = base();
        let mut secrets = BTreeMap::new();
        secrets.insert(
            "deploy_state_backup_passphrase".to_owned(),
            "short".to_owned(),
        );
        secrets.insert(
            "deploy_state_gdrive_service_account_json".to_owned(),
            "AIzaSyDummyPublicApiKey1234567890123456".to_owned(),
        );
        let found: Vec<&'static str> = validate_secrets(&config, &secrets)
            .into_iter()
            .map(|p| p.code)
            .collect();
        assert!(found.contains(&codes::STATE_BACKUP_PASSPHRASE_WEAK));
        assert!(found.contains(&codes::STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED));
    }
}
