//! Canonical secret registry shared by `pg-deploy-config`, `pg-deploy-plan`, and `pgctl`.
//!
//! Having one registry prevents secret-name drift across `.env` compilation, storage provisioners,
//! and systemd `LoadCredential=` uploads (e.g. `pg_db_password` vs `pgw_owner_password`,
//! `redis_password` vs `redis_core_password`, `backup_primary_s3_access_key` vs
//! `backup_s3_access_key`, `backup_encryption_key_hex` vs `backup_encryption_key`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

/// Canonical secret identifiers in the store (normalized to uppercase when persisted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SecretId {
    DbOwnerPassword,
    DbAppPassword,
    DbWorkerPassword,
    DbReplicationPassword,
    DatabaseUrl,
    AuditDbOwnerPassword,
    AuditDbPassword,
    LogDbPassword,
    RedisPassword,
    RedisCorePassword,
    RedisWorkerPassword,
    RedisBackupPassword,
    SmtpPassword,
    SmsWebhookSecret,
    GoogleClientSecret,
    KmsMasterKey,
    KmsMasterKeyHex,
    KmsKeysJson,
    SessionSigningEd25519Seed,
    ObjectStorageKekKeyring,
    ObjectStorageLiveKekKeyring,
    ObjectStorageSandboxKekKeyring,
    BackupS3AccessKey,
    BackupS3SecretKey,
    BackupEncryptionKey,
    FakeRailsAdminPassword,
    FakeRailsJwtSecret,
    FakeRailsSeederToken,
    FakeRailsControlToken,
    FakeRailsDatabasePassword,
    FakeRailsProviderApiKey,
    FakeRailsProviderApiSecret,
    FakeRailsWebhookRsaPrivateKey,
    AdminBootstrapPassword,
    GrafanaAdminPassword,
    PostgresExporterDsn,
    PgSuperuserPassword,
    PatroniRestapiPassword,
    DeploySudoPassword,
    DeployStateBackupPassphrase,
    DeployStateGdriveServiceAccountJson,
    DeployStateGdriveOauthClientSecret,
    DeployStateGdriveOauthRefreshToken,
}

impl SecretId {
    /// Canonical lowercase reference stem (`secret:<stem>`).
    #[must_use]
    pub const fn ref_stem(self) -> &'static str {
        match self {
            Self::DbOwnerPassword => "pg_db_password",
            Self::DbAppPassword => "pg_app_password",
            Self::DbWorkerPassword => "pg_worker_password",
            Self::DbReplicationPassword => "pg_replication_password",
            Self::DatabaseUrl => "database_url",
            Self::AuditDbOwnerPassword => "pgw_owner_password",
            Self::AuditDbPassword => "audit_db_password",
            Self::LogDbPassword => "log_db_password",
            Self::RedisPassword => "redis_password",
            Self::RedisCorePassword => "redis_core_password",
            Self::RedisWorkerPassword => "redis_worker_password",
            Self::RedisBackupPassword => "redis_backup_password",
            Self::SmtpPassword => "smtp_password",
            Self::SmsWebhookSecret => "sms_webhook_secret",
            Self::GoogleClientSecret => "google_client_secret",
            Self::KmsMasterKey => "kms_master_key",
            Self::KmsMasterKeyHex => "kms_master_key_hex",
            Self::KmsKeysJson => "kms_keys_json",
            Self::SessionSigningEd25519Seed => "session_signing_ed25519_seed",
            Self::ObjectStorageKekKeyring => "object_storage_kek_keyring",
            Self::ObjectStorageLiveKekKeyring => "object_storage_live_kek_keyring",
            Self::ObjectStorageSandboxKekKeyring => "object_storage_sandbox_kek_keyring",
            Self::BackupS3AccessKey => "backup_primary_s3_access_key",
            Self::BackupS3SecretKey => "backup_primary_s3_secret_key",
            Self::BackupEncryptionKey => "backup_encryption_key_hex",
            Self::FakeRailsAdminPassword => "fake_rails_admin_password",
            Self::FakeRailsJwtSecret => "fake_rails_jwt_secret",
            Self::FakeRailsSeederToken => "fake_rails_seeder_token",
            Self::FakeRailsControlToken => "fake_rails_control_token",
            Self::FakeRailsDatabasePassword => "fake_rails_password",
            Self::FakeRailsProviderApiKey => "fake_rails_provider_api_key",
            Self::FakeRailsProviderApiSecret => "fake_rails_provider_api_secret",
            Self::FakeRailsWebhookRsaPrivateKey => "fake_rails_webhook_rsa_private_key",
            Self::AdminBootstrapPassword => "admin_bootstrap_password",
            Self::GrafanaAdminPassword => "grafana_admin_password",
            Self::PostgresExporterDsn => "postgres_exporter_dsn",
            Self::PgSuperuserPassword => "pg_superuser_password",
            Self::PatroniRestapiPassword => "patroni_restapi_password",
            Self::DeploySudoPassword => "deploy_sudo_password",
            Self::DeployStateBackupPassphrase => "deploy_state_backup_passphrase",
            Self::DeployStateGdriveServiceAccountJson => "deploy_state_gdrive_service_account_json",
            Self::DeployStateGdriveOauthClientSecret => "deploy_state_gdrive_oauth_client_secret",
            Self::DeployStateGdriveOauthRefreshToken => "deploy_state_gdrive_oauth_refresh_token",
        }
    }

    /// Canonical uppercase store key (`NAME=value`).
    #[must_use]
    pub fn store_key(self) -> String {
        self.ref_stem().to_ascii_uppercase()
    }

    /// Full `secret:<stem>` reference string.
    #[must_use]
    pub fn reference(self) -> String {
        format!("secret:{}", self.ref_stem())
    }
}

/// Known legacy/cross-crate secret-name aliases.
///
/// Whenever a key is missing under its primary name, callers may fall back in order to its
/// equivalent aliases.
#[must_use]
pub fn aliases_for(name: &str) -> &'static [&'static str] {
    let lower = name.trim();
    if lower.eq_ignore_ascii_case("pg_db_password")
        || lower.eq_ignore_ascii_case("db_password")
        || lower.eq_ignore_ascii_case("pgw_owner_password")
    {
        return &["pg_db_password", "db_password", "pgw_owner_password"];
    }
    if lower.eq_ignore_ascii_case("backup_encryption_key")
        || lower.eq_ignore_ascii_case("backup_encryption_key_hex")
    {
        return &["backup_encryption_key_hex", "backup_encryption_key"];
    }
    if lower.eq_ignore_ascii_case("backup_s3_access_key")
        || lower.eq_ignore_ascii_case("backup_primary_s3_access_key")
    {
        return &["backup_primary_s3_access_key", "backup_s3_access_key"];
    }
    if lower.eq_ignore_ascii_case("backup_s3_secret_key")
        || lower.eq_ignore_ascii_case("backup_primary_s3_secret_key")
    {
        return &["backup_primary_s3_secret_key", "backup_s3_secret_key"];
    }
    if lower.eq_ignore_ascii_case("redis_core_password")
        || lower.eq_ignore_ascii_case("redis_worker_password")
        || lower.eq_ignore_ascii_case("redis_backup_password")
        || lower.eq_ignore_ascii_case("redis_password")
    {
        return &[
            "redis_core_password",
            "redis_worker_password",
            "redis_backup_password",
            "redis_password",
        ];
    }
    &[]
}

/// Resolve a secret reference (`secret:<name>` or `<NAME>`) against a store map using canonical
/// names and cross-crate aliases.
#[must_use]
pub fn lookup_secret<'a>(store: &'a BTreeMap<String, String>, key_or_ref: &str) -> Option<&'a str> {
    let raw = key_or_ref.strip_prefix("secret:").unwrap_or(key_or_ref);
    let upper = raw.trim().to_ascii_uppercase();
    if let Some(found) = store.get(&upper).filter(|v| !v.is_empty()) {
        return Some(found.as_str());
    }
    if let Some(found) = store.get(raw.trim()).filter(|v| !v.is_empty()) {
        return Some(found.as_str());
    }
    for alias in aliases_for(raw) {
        let alias_upper = alias.to_ascii_uppercase();
        if let Some(found) = store.get(&alias_upper).filter(|v| !v.is_empty()) {
            return Some(found.as_str());
        }
        if let Some(found) = store.get(*alias).filter(|v| !v.is_empty()) {
            return Some(found.as_str());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_resolve_cross_crate_names() {
        let mut store = BTreeMap::new();
        store.insert("PG_DB_PASSWORD".to_owned(), "owner-pw".to_owned());
        store.insert("REDIS_PASSWORD".to_owned(), "redis-pw".to_owned());
        store.insert("BACKUP_ENCRYPTION_KEY_HEX".to_owned(), "00".repeat(32));

        assert_eq!(
            lookup_secret(&store, "secret:pgw_owner_password"),
            Some("owner-pw")
        );
        assert_eq!(
            lookup_secret(&store, "secret:redis_core_password"),
            Some("redis-pw")
        );
        assert_eq!(
            lookup_secret(&store, "backup_encryption_key"),
            Some("00".repeat(32).as_str())
        );
    }
}
