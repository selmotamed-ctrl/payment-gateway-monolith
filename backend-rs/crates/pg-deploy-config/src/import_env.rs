//! Importer: `deploy/deploy.env` -> [`PgctlConfig`].
//!
//! Port of `deploy/lib/configSchema.ts` (`parseDeployEnv`, the `nodeId@sshHost:sshPort:privateIp:servicePort`
//! grammar) and the `deploy/deploy.env.example` key set (chapter 7 §7, D0-T02).
//!
//! # Mapping table
//!
//! The table below is authoritative: [`ENV_KEY_MAP`] holds the same pairs, and a test asserts that
//! importing the repository's `deploy/deploy.env.example` consumes every listed key.
//!
//! | `deploy.env` | `pgctl.toml` |
//! | :--- | :--- |
//! | `DEPLOY_ENV` | `deployment.environment` (`production` default) |
//! | `DEPLOY_MODE` | `deployment.mode` |
//! | `KEEP_RELEASES` | `deployment.keep_releases` |
//! | `DEPLOY_NAME` | `deployment.name` |
//! | `ROTATE_MTLS_CERTS` / `MTLS_VALIDITY_DAYS` / `MTLS_RENEW_WITHIN_DAYS` | `tls.rotate` / `tls.leaf_days` / `tls.renew_within_days` |
//! | `LAN_ALLOWED_CIDRS` | `network.lan_allowlist` |
//! | `CORE_NODES` / `ADMIN_NODES` / `MERCHANT_NODES` / `CHECKOUT_NODES` | `hosts[]` with roles `core`/`admin`/`merchant`/`checkout` |
//! | `CORE_SSH_HOST`,`CORE_SSH_PORT`,`CORE_SSH_USER`,`CORE_PRIVATE_IP` (same for ADMIN/MERCHANT/CHECKOUT/DB) | legacy `hosts[]` entries when the node array is empty |
//! | `PG_PRIMARY_NODE` / `PG_REPLICA_NODES` / `REDIS_NODES` / `AUDIT_DB_NODE` / `LOG_DB_NODE` / `BACKUP_NODE` / `OBJECT_STORAGE_NODE` / `FAKE_RAILS_NODE` | `hosts[]` with the matching storage role |
//! | `CORE_PORT` / `SANDBOX_CORE_PORT` | `services.core.port` / `services.core.sandbox_port` |
//! | `ADMIN_BACK_PORT` / `ADMIN_NGINX_LAN_PORT` | `services.edges.admin.port` / `.nginx_port` |
//! | `MERCHANT_BACK_PORT` / `MERCHANT_HTTPS_PORT` / `MERCHANT_LAN_PORT` | `services.edges.merchant.port` / `.nginx_port` / `.lan_port` |
//! | `CHECKOUT_BACK_PORT` / `CHECKOUT_HTTPS_PORT` / `CHECKOUT_LAN_PORT` | `services.edges.checkout.port` / `.nginx_port` / `.lan_port` |
//! | `FAKE_RAILS_ENABLED` / `FAKE_RAILS_BACK_PORT` / `FAKE_RAILS_NGINX_PORT` / `FAKE_RAILS_ALLOW_IN_PRODUCTION` / `FAKE_RAILS_DOMAIN` | `services.fake_rails.*` |
//! | `BACKUP_ENABLED` / `BACKUP_DAEMON_PORT` | `services.backup.enabled` / `.port` |
//! | `OBJECT_STORAGE_ENABLED` / `OBJECT_STORAGE_DAEMON_PORT` | `services.object_storage.enabled` / `.port` |
//! | `DB_ENGINE`,`DB_PORT`,`DB_NAME`,`DB_USER`,`DB_PRIVATE_IP` | `database.mode = "external"`, `.port`, `.name`, `.owner_role`, `.host` |
//! | `PG_MANAGE_VIA_SSH`,`PG_DB_NAME`,`PG_DB_USER`,`PG_APP_USER`,`PG_REPLICATION_USER` | `database.mode`, `.name`, `.owner_role`, `.app_role`, `.replication_role` |
//! | `PGBOUNCER_ENABLED` / `PGBOUNCER_PORT` | `database.pgbouncer` / `.pgbouncer_port` |
//! | `DATABASE_TLS_MODE` / `DATABASE_SSL_MODE` (`PG_SSL_MODE`) / `DATABASE_CA_CERT` / `DATABASE_CLIENT_CERT` / `DATABASE_CLIENT_KEY` | `database.tls_mode` / `.sslmode` / `.ca_cert` / `.client_cert` / `.client_key` |
//! | `REDIS_NODES` / `REDIS_URL` / `REDIS_PASSWORD` | `redis.enabled`, `.host`, `.port`, `.tls`, `.password` |
//! | `OBJECT_STORAGE_ROOT_DIR` / `OBJECT_STORAGE_DAEMON_BIND_HOST` / `OBJECT_STORAGE_ACTIVE_KEK_VERSION` / `OBJECT_STORAGE_ALLOW_INSECURE_HTTP` / `OBJECT_STORAGE_ALLOWED_CLIENT_CNS` / `OBJECT_STORAGE_TRASH_RETENTION_DAYS` / `OBJECT_STORAGE_GC_GRACE_HOURS` | `object_storage.*` |
//! | `BACKUP_ENGINE_MODE` (`auto` -> `pg-native`) / `BACKUP_LOCAL_REPO_DIR` / `BACKUP_FULL_CRON` / `BACKUP_DELTA_CRON` / `BACKUP_DRILL_CRON` / `BACKUP_RETENTION_FULL_COUNT` / `BACKUP_RETENTION_WAL_DAYS` / `BACKUP_PRIMARY_S3_*` / `BACKUP_S3_MODE` / `BACKUP_ALLOW_INSECURE_HTTP` | `backup.*` |
//! | `MERCHANT_DOMAIN` / `CHECKOUT_DOMAIN` | `services.edges.merchant.public_host` / `.checkout.public_host`, and `tls.certbot_domains` |
//! | `CHECKOUT_PUBLIC_BASE_URL` | `services.edges.checkout.public_base_url` |
//! | `MERCHANT_SSL_MODE` / `CHECKOUT_SSL_MODE` | `tls.mode` |
//! | `CORE_BACK_URLS` / `SANDBOX_CORE_BACK_URLS` / `TRUSTED_PROXY_CIDRS` / `CORS_ORIGINS` | `network.*` |
//! | `SANDBOX_ENABLED` / `SANDBOX_DB_NAME` / `SANDBOX_NODE` | `sandbox.enabled` / `.db_name` / `.host` |
//! | `RUN_PRISMA_SEED` / `RUN_SYNTHETIC_HISTORY_SEED` / `SYNTHETIC_SEED_PROFILE` | `seed.run_base` / `.run_synthetic` / `.profile` |
//! | `AGE_FILE` / `SYSTEMD_CREDENTIALS` | `secrets.age_file` / `.systemd_credentials` |
//!
//! # Secrets
//!
//! A secret value is never copied into the document. The importer records a *reference*
//! (`secret:<lowercase-key>`) and reports the key name through
//! [`ImportOutcome::extracted_secrets`] so `pgctl config import` can write it into `secrets.age`.
//! Keys with no TOML home go to [`PgctlConfig::extra`] and are reported as `UNMAPPED` warnings —
//! nothing is dropped silently, and no value is ever echoed in a problem message.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::model::{
    BackupCompression, BackupEngine, DatabaseMode, DatabaseTlsMode, Environment, Host, ImplKind,
    KybScannerMode, PgIoMethod, PgctlConfig, Role, S3Mode, SeedProfile, SmtpSecurity, TlsMode,
};
use crate::problem::{codes, ConfigProblem};
use crate::storage_model::{
    BuildStrategyMode, ClamavMode, ClientCertMode, HaMode, IoMethod, KnownHostsPolicy, RedisEngine,
    ResourceProfile, SentinelMode, SyncCommit, TlsVerify,
};
use crate::validate::{
    is_fqdn, is_pan_key, looks_like_card_pan, validate, validate_secrets, weak_secret_reason,
};

/// Environment keys the importer understands and where each one lands.
///
/// This is the machine-readable copy of the mapping table in the module documentation. It is
/// documentation and a test fixture, not a dispatch table: the importer reads each key by name so
/// the compiler checks the target field.
pub const ENV_KEY_MAP: &[(&str, &str)] = &[
    ("DEPLOY_ENV", "deployment.environment"),
    ("DEPLOY_MODE", "deployment.mode"),
    ("KEEP_RELEASES", "deployment.keep_releases"),
    ("DEPLOY_NAME", "deployment.name"),
    ("TESTING_SERVER", "deployment.testing_server"),
    (
        "ALLOW_OFFICIAL_SANDBOX_ON_LIVE",
        "deployment.allow_official_sandbox_on_live",
    ),
    ("ROTATE_MTLS_CERTS", "tls.rotate"),
    ("MTLS_VALIDITY_DAYS", "tls.leaf_days"),
    ("MTLS_RENEW_WITHIN_DAYS", "tls.renew_within_days"),
    ("LAN_ALLOWED_CIDRS", "network.lan_allowlist"),
    ("SSH_ALLOWED_CIDRS", "network.ssh_allowlist"),
    ("CORE_NODES", "hosts"),
    ("ADMIN_NODES", "hosts"),
    ("MERCHANT_NODES", "hosts"),
    ("CHECKOUT_NODES", "hosts"),
    ("CORE_SSH_HOST", "hosts"),
    ("CORE_SSH_PORT", "hosts"),
    ("CORE_SSH_USER", "hosts"),
    ("CORE_PRIVATE_IP", "hosts"),
    ("ADMIN_SSH_HOST", "hosts"),
    ("ADMIN_PRIVATE_IP", "hosts"),
    ("MERCHANT_SSH_HOST", "hosts"),
    ("MERCHANT_PRIVATE_IP", "hosts"),
    ("CHECKOUT_SSH_HOST", "hosts"),
    ("CHECKOUT_PRIVATE_IP", "hosts"),
    ("DB_SSH_HOST", "hosts"),
    ("DB_PRIVATE_IP", "hosts"),
    ("PG_PRIMARY_NODE", "database.host"),
    ("PG_REPLICA_NODES", "hosts"),
    ("REDIS_NODES", "redis.host"),
    ("AUDIT_DB_NODE", "hosts"),
    ("LOG_DB_NODE", "hosts"),
    ("BACKUP_NODE", "hosts"),
    ("OBJECT_STORAGE_NODE", "hosts"),
    ("FAKE_RAILS_NODE", "hosts"),
    ("CORE_PORT", "services.core.port"),
    ("SANDBOX_CORE_PORT", "services.core.sandbox_port"),
    ("ADMIN_BACK_PORT", "services.edges.admin.port"),
    ("ADMIN_NGINX_LAN_PORT", "services.edges.admin.nginx_port"),
    ("ADMIN_DOMAIN", "services.edges.admin.domain"),
    ("MERCHANT_BACK_PORT", "services.edges.merchant.port"),
    ("MERCHANT_HTTPS_PORT", "services.edges.merchant.nginx_port"),
    ("MERCHANT_LAN_PORT", "services.edges.merchant.lan_port"),
    ("MERCHANT_DOMAIN", "services.edges.merchant.public_host"),
    ("CHECKOUT_BACK_PORT", "services.edges.checkout.port"),
    ("CHECKOUT_HTTPS_PORT", "services.edges.checkout.nginx_port"),
    ("CHECKOUT_LAN_PORT", "services.edges.checkout.lan_port"),
    ("CHECKOUT_DOMAIN", "services.edges.checkout.public_host"),
    (
        "CHECKOUT_PUBLIC_BASE_URL",
        "services.edges.checkout.public_base_url",
    ),
    ("MERCHANT_SSL", "tls.mode"),
    ("MERCHANT_SSL_MODE", "tls.mode"),
    ("CHECKOUT_SSL", "tls.mode"),
    ("CHECKOUT_SSL_MODE", "tls.mode"),
    ("FAKE_RAILS_ENABLED", "services.fake_rails.enabled"),
    ("FAKE_RAILS_BACK_PORT", "services.fake_rails.port"),
    ("FAKE_RAILS_NGINX_PORT", "services.fake_rails.nginx_port"),
    ("FAKE_RAILS_STORE", "services.fake_rails.store_mode"),
    ("FAKE_RAILS_DB_NAME", "services.fake_rails.database_name"),
    ("FAKE_RAILS_DB_USER", "services.fake_rails.database_user"),
    ("FAKE_RAILS_DB_HOST", "services.fake_rails.database_host"),
    ("FAKE_RAILS_DB_PORT", "services.fake_rails.database_port"),
    (
        "FAKE_RAILS_DB_POOL_SIZE",
        "services.fake_rails.database_pool_size",
    ),
    (
        "FAKE_RAILS_REQUIRE_PROVIDER_AUTH",
        "services.fake_rails.require_provider_auth",
    ),
    (
        "FAKE_RAILS_SSL_CERT_PATH",
        "services.fake_rails.ssl_cert_path",
    ),
    (
        "FAKE_RAILS_SSL_KEY_PATH",
        "services.fake_rails.ssl_key_path",
    ),
    ("FAKE_RAILS_DATABASE_URL", "secret:fake_rails_database_url"),
    ("FAKE_RAILS_DB_PASSWORD", "secret:fake_rails_password"),
    (
        "FAKE_RAILS_PROVIDER_API_KEY",
        "secret:fake_rails_provider_api_key",
    ),
    (
        "FAKE_RAILS_PROVIDER_API_SECRET",
        "secret:fake_rails_provider_api_secret",
    ),
    (
        "FAKE_RAILS_ALLOW_IN_PRODUCTION",
        "services.fake_rails.allow_in_production",
    ),
    ("FAKE_RAILS_DOMAIN", "services.fake_rails.public_host"),
    ("BACKUP_ENABLED", "services.backup.enabled"),
    ("BACKUP_DAEMON_PORT", "services.backup.port"),
    ("OBJECT_STORAGE_ENABLED", "services.object_storage.enabled"),
    (
        "OBJECT_STORAGE_MANAGE_VIA_SSH",
        "services.object_storage.enabled",
    ),
    ("OBJECT_STORAGE_DAEMON_PORT", "services.object_storage.port"),
    ("OBJECT_STORAGE_ROOT_DIR", "object_storage.root"),
    ("OBJECT_STORAGE_DAEMON_BIND_HOST", "object_storage.bind"),
    (
        "OBJECT_STORAGE_ACTIVE_KEK_VERSION",
        "object_storage.active_kek_version",
    ),
    (
        "OBJECT_STORAGE_ALLOW_INSECURE_HTTP",
        "object_storage.allow_insecure_http",
    ),
    (
        "OBJECT_STORAGE_ALLOWED_CLIENT_CNS",
        "object_storage.allowed_client_cns",
    ),
    (
        "OBJECT_STORAGE_TRASH_RETENTION_DAYS",
        "object_storage.trash_retention_days",
    ),
    (
        "OBJECT_STORAGE_GC_GRACE_HOURS",
        "object_storage.gc_grace_hours",
    ),
    ("DB_ENGINE", "database.mode"),
    ("DB_PORT", "database.port"),
    ("DB_NAME", "database.name"),
    ("DB_USER", "database.owner_role"),
    ("PG_MANAGE_VIA_SSH", "database.mode"),
    ("PG_DB_NAME", "database.name"),
    ("PG_DB_USER", "database.owner_role"),
    ("PG_APP_USER", "database.app_role"),
    ("PG_REPLICATION_USER", "database.replication_role"),
    ("PGBOUNCER_ENABLED", "database.pgbouncer"),
    ("PGBOUNCER_PORT", "database.pgbouncer_port"),
    ("DATABASE_TLS_MODE", "database.tls_mode"),
    ("DATABASE_SSL_MODE", "database.sslmode"),
    ("PG_SSL_MODE", "database.sslmode"),
    ("DATABASE_CA_CERT", "database.ca_cert"),
    ("DATABASE_CLIENT_CERT", "database.client_cert"),
    ("DATABASE_CLIENT_KEY", "database.client_key"),
    ("REDIS_URL", "redis.host"),
    ("BACKUP_ENGINE_MODE", "backup.engine"),
    ("BACKUP_LOCAL_REPO_DIR", "backup.local_repo"),
    ("BACKUP_PRIMARY_S3_ENDPOINT", "backup.endpoint"),
    ("BACKUP_PRIMARY_S3_BUCKET", "backup.bucket"),
    ("BACKUP_S3_MODE", "backup.s3_mode"),
    ("BACKUP_ALLOW_INSECURE_HTTP", "backup.allow_insecure_http"),
    (
        "BACKUP_S3_ALLOW_INSECURE_HTTP",
        "backup.s3_allow_insecure_http",
    ),
    ("BACKUP_ALLOWED_CLIENT_CNS", "backup.allowed_client_cns"),
    ("BACKUP_WAL_CLIENT_CNS", "backup.wal_client_cns"),
    ("BACKUP_FULL_CRON", "backup.schedule.full"),
    ("BACKUP_DELTA_CRON", "backup.schedule.incremental"),
    ("BACKUP_DRILL_CRON", "backup.schedule.drill"),
    ("BACKUP_RETENTION_FULL_COUNT", "backup.retention.full_count"),
    ("BACKUP_RETENTION_WAL_DAYS", "backup.retention.wal_days"),
    ("CORE_BACK_URLS", "network.core_back_urls"),
    ("SANDBOX_CORE_BACK_URLS", "network.sandbox_core_back_urls"),
    ("TRUSTED_PROXY_CIDRS", "network.trusted_proxies"),
    ("CORS_ORIGINS", "network.cors_origins"),
    ("SANDBOX_ENABLED", "sandbox.enabled"),
    ("SANDBOX_NODE", "sandbox.host"),
    ("SANDBOX_DB_NAME", "sandbox.db_name"),
    ("RUN_PRISMA_SEED", "seed.run_base"),
    ("RUN_SYNTHETIC_HISTORY_SEED", "seed.run_synthetic"),
    ("SYNTHETIC_SEED_PROFILE", "seed.profile"),
    ("AGE_FILE", "secrets.age_file"),
    ("SYSTEMD_CREDENTIALS", "secrets.systemd_credentials"),
    ("DEPLOY_STATE_BACKUP_ENABLED", "state_backup.enabled"),
    ("DEPLOY_STATE_BACKUP_LOCAL_DIR", "state_backup.local_dir"),
    (
        "DEPLOY_STATE_BACKUP_LOCAL_RETENTION_COUNT",
        "state_backup.local_retention_count",
    ),
    ("DEPLOY_STATE_BACKUP_PASSPHRASE", "state_backup.passphrase"),
    (
        "DEPLOY_STATE_REQUIRE_SERVER_DRILL",
        "state_backup.require_server_drill_on_update",
    ),
    (
        "DEPLOY_STATE_FAST_REUSE_MAX_AGE_HOURS",
        "state_backup.fast_reuse_max_age_hours",
    ),
    (
        "DEPLOY_STATE_GDRIVE_AUTH_MODE",
        "state_backup.gdrive.auth_mode",
    ),
    (
        "DEPLOY_STATE_GDRIVE_FOLDER_ID",
        "state_backup.gdrive.folder_id",
    ),
    (
        "DEPLOY_STATE_GDRIVE_RETENTION_COUNT",
        "state_backup.gdrive.retention_count",
    ),
    (
        "DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH",
        "state_backup.gdrive.service_account_json_path",
    ),
    (
        "DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON",
        "state_backup.gdrive.service_account_json",
    ),
    (
        "DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID",
        "state_backup.gdrive.oauth_client_id",
    ),
    (
        "DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET",
        "state_backup.gdrive.oauth_client_secret",
    ),
    (
        "DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN",
        "state_backup.gdrive.oauth_refresh_token",
    ),
    (
        "DEPLOY_STATE_GDRIVE_ENDPOINT_OVERRIDE",
        "state_backup.gdrive.endpoint_override",
    ),
    // Typed sites, runtime and storage settings (formerly `[extra]`; the historical compatibility note follow-up).
    ("ROLLING_BATCH_SIZE", "deployment.rolling_batch_size"),
    ("BUN_VERSION", "deployment.bun_version"),
    ("BUN_SHA256", "deployment.bun_sha256"),
    ("CORE_REMOTE_DIR", "services.core.remote_dir"),
    ("KMS_MASTER_KEY_HEX", "services.core.kms_master_key_hex"),
    ("KMS_MASTER_KEY_ID", "services.core.kms_master_key_id"),
    (
        "SESSION_SIGNING_V2_ENABLED",
        "services.core.session_signing_v2_enabled",
    ),
    (
        "SESSION_SIGNING_KEY_ID",
        "services.core.session_signing_key_id",
    ),
    (
        "SESSION_REFRESH_TOKENS_ENABLED",
        "services.core.session_refresh_tokens_enabled",
    ),
    (
        "SESSION_REFRESH_TTL_SECONDS",
        "services.core.session_refresh_ttl_seconds",
    ),
    (
        "VAULT_V2_WRITE_ENABLED",
        "services.core.vault_v2_write_enabled",
    ),
    (
        "VAULT_V2_ACTIVE_VERSIONS",
        "services.core.vault_v2_active_versions",
    ),
    (
        "VAULT_V2_BOUND_AAD_ENABLED",
        "services.core.vault_v2_bound_aad_enabled",
    ),
    ("STORAGE_SHARD_COUNT", "services.core.storage_shard_count"),
    (
        "READ_REPLICA_MAX_LAG_MS",
        "services.core.read_replica_max_lag_ms",
    ),
    ("KYB_SCANNER_MODE", "services.core.kyb_scanner_mode"),
    ("KYB_CLAMD_ADDRESS", "services.core.kyb_clamd_address"),
    ("KYB_RESCAN_DAYS", "services.core.kyb_rescan_days"),
    ("BASE_CURRENCY", "services.core.base_currency"),
    ("GATEWAY_TIMEZONE", "services.core.gateway_timezone"),
    (
        "IS_TEST_SERVER",
        "services.core.is_test_server (legacy non-production alias of deployment.testing_server)",
    ),
    ("ADMIN_SSL", "services.edges.admin.ssl"),
    ("ADMIN_PUBLIC_HOST", "services.edges.admin.public_host"),
    ("ADMIN_EXPOSE_PUBLIC", "services.edges.admin.expose_public"),
    (
        "ADMIN_ACKNOWLEDGE_PUBLIC_RISK",
        "services.edges.admin.acknowledge_public_risk",
    ),
    ("ADMIN_REMOTE_DIR", "services.edges.admin.remote_dir"),
    (
        "ADMIN_SHOW_CHECKLISTS",
        "services.edges.admin.show_checklists",
    ),
    (
        "ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST",
        "services.edges.admin.show_snapshot_export_checklist",
    ),
    (
        "ADMIN_SHOW_HELP_PANELS",
        "services.edges.admin.show_help_panels",
    ),
    ("MERCHANT_HTTP_PORT", "services.edges.merchant.http_port"),
    ("MERCHANT_LAN_SSL", "services.edges.merchant.lan_ssl"),
    ("MERCHANT_REMOTE_DIR", "services.edges.merchant.remote_dir"),
    (
        "MERCHANT_SSL_CERT_PATH",
        "services.edges.merchant.ssl_cert_path",
    ),
    (
        "MERCHANT_SSL_KEY_PATH",
        "services.edges.merchant.ssl_key_path",
    ),
    ("CHECKOUT_HTTP_PORT", "services.edges.checkout.http_port"),
    ("CHECKOUT_LAN_SSL", "services.edges.checkout.lan_ssl"),
    ("CHECKOUT_REMOTE_DIR", "services.edges.checkout.remote_dir"),
    (
        "CHECKOUT_SSL_CERT_PATH",
        "services.edges.checkout.ssl_cert_path",
    ),
    (
        "CHECKOUT_SSL_KEY_PATH",
        "services.edges.checkout.ssl_key_path",
    ),
    (
        "PAY_RATE_LIMIT_MAX",
        "services.edges.checkout.pay_rate_limit_max",
    ),
    ("FAKE_RAILS_ADMIN_USER", "services.fake_rails.admin_user"),
    (
        "FAKE_RAILS_ALLOWED_CIDRS",
        "services.fake_rails.allowed_cidrs",
    ),
    (
        "FAKE_RAILS_ALLOWED_HOSTS",
        "services.fake_rails.allowed_hosts",
    ),
    ("FAKE_RAILS_PRIVATE_IP", "services.fake_rails.private_ip"),
    (
        "FAKE_RAILS_PUBLIC_BASE_URL",
        "services.fake_rails.public_base_url",
    ),
    ("FAKE_RAILS_REMOTE_DIR", "services.fake_rails.remote_dir"),
    ("FAKE_RAILS_SSH_HOST", "services.fake_rails.ssh_host"),
    ("FAKE_RAILS_SSH_PORT", "services.fake_rails.ssh_port"),
    ("FAKE_RAILS_SSH_USER", "services.fake_rails.ssh_user"),
    ("FAKE_RAILS_SSL", "services.fake_rails.ssl"),
    ("FAKE_RAILS_SSL_MODE", "services.fake_rails.ssl_mode"),
    ("DB_MANAGE_VIA_SSH", "database.legacy_manage_via_ssh"),
    (
        "LEADER_ELECTION_DATABASE_URL",
        "database.leader_election_url",
    ),
    ("PG_VERSION", "database.pg_version"),
    ("PG_SSH_USER", "database.pg_ssh_user"),
    ("PG_SSH_PORT", "database.pg_ssh_port"),
    ("PG_DATA_DIR", "database.pg_data_dir"),
    ("PG_AUDIT_DATA_DIR", "database.pg_audit_data_dir"),
    ("PG_IO_METHOD", "database.pg_io_method"),
    ("PG_RAM_GB", "database.pg_ram_gb"),
    ("PG_REPLICA_REBUILD", "database.pg_replica_rebuild"),
    (
        "PGBOUNCER_DEFAULT_POOL_SIZE",
        "database.pgbouncer_default_pool_size",
    ),
    (
        "PGBOUNCER_MAX_CLIENT_CONN",
        "database.pgbouncer_max_client_conn",
    ),
    (
        "PGBOUNCER_MAX_PREPARED_STATEMENTS",
        "database.pgbouncer_max_prepared_statements",
    ),
    ("AUDIT_DB_MANAGE_VIA_SSH", "audit_database.manage_via_ssh"),
    ("AUDIT_DB_NAME", "audit_database.name"),
    ("AUDIT_DB_USER", "audit_database.user"),
    ("AUDIT_DB_PASSWORD", "audit_database.password"),
    ("AUDIT_DB_SSH_USER", "audit_database.ssh_user"),
    ("AUDIT_DB_SSH_PORT", "audit_database.ssh_port"),
    ("LOG_DB_MANAGE_VIA_SSH", "log_database.manage_via_ssh"),
    ("LOG_DB_NAME", "log_database.name"),
    ("LOG_DB_USER", "log_database.user"),
    ("LOG_DB_PASSWORD", "log_database.password"),
    ("LOG_DB_SSH_USER", "log_database.ssh_user"),
    ("LOG_DB_SSH_PORT", "log_database.ssh_port"),
    ("LOG_RETENTION_MONTHS", "log_database.retention_months"),
    ("REDIS_MANAGE_VIA_SSH", "redis.manage_via_ssh"),
    ("REDIS_MAXMEMORY", "redis.maxmemory"),
    ("REDIS_SSH_USER", "redis.ssh_user"),
    ("REDIS_SSH_PORT", "redis.ssh_port"),
    ("BACKUP_SSH_USER", "backup.ssh_user"),
    ("BACKUP_SSH_PORT", "backup.ssh_port"),
    ("BACKUP_ALERT_LAG_SECONDS", "backup.alert_lag_seconds"),
    ("BACKUP_CATALOG_PATH", "backup.catalog_path"),
    ("BACKUP_COMMAND_TIMEOUT_MS", "backup.command_timeout_ms"),
    ("BACKUP_COMPRESSION", "backup.compression"),
    ("BACKUP_DAEMON_CERT_DIR", "backup.daemon_cert_dir"),
    ("BACKUP_DAEMON_TIMEOUT_MS", "backup.daemon_timeout_ms"),
    ("BACKUP_MINIO_CONSOLE_PORT", "backup.minio.console_port"),
    ("BACKUP_MINIO_DATA_DIR", "backup.minio.data_dir"),
    ("BACKUP_MINIO_BINARY_URL", "backup.minio.binary_url"),
    ("BACKUP_MINIO_VERSION", "backup.minio.version"),
    ("BACKUP_PGPASSFILE", "backup.pgpassfile"),
    ("BACKUP_REDIS_CLI_BIN", "backup.redis_cli_bin"),
    ("BACKUP_SCHEDULER_ENABLED", "backup.scheduler_enabled"),
    ("BACKUP_SCHEDULER_TICK_MS", "backup.scheduler_tick_ms"),
    ("BACKUP_SCRATCH_AUDIT_DIR", "backup.scratch_audit_dir"),
    ("BACKUP_SCRATCH_AUDIT_PORT", "backup.scratch_audit_port"),
    ("BACKUP_SCRATCH_DIR", "backup.scratch_dir"),
    ("BACKUP_SCRATCH_PORT", "backup.scratch_port"),
    ("BACKUP_SECONDARY_SSH_TARGET", "backup.secondary_ssh_target"),
    (
        "BACKUP_SECONDARY_MIRROR_DELETE",
        "backup.secondary_mirror_delete",
    ),
    ("BACKUP_CORE_S3_PREFIX", "backup.core_s3_prefix"),
    ("BACKUP_AUDIT_S3_PREFIX", "backup.audit_s3_prefix"),
    ("BACKUP_DAEMON_BIND_HOST", "backup.daemon_bind_host"),
    ("BACKUP_WALG_BIN", "backup.walg_bin"),
    ("BACKUP_WALG_VERSION", "backup.walg_version"),
    ("BACKUP_WALG_ASSET", "backup.walg_asset"),
    ("BACKUP_WALG_SHA256", "backup.walg_sha256"),
    ("BACKUP_BARMAN_BIN", "backup.barman_bin"),
    ("BACKUP_BARMAN_CLOUD_BIN", "backup.barman_cloud_bin"),
    ("BACKUP_BARMAN_VERSION", "backup.barman_version"),
    ("BARMAN_AUDIT_SERVER", "backup.barman_audit_server"),
    (
        "OBJECT_STORAGE_DAEMON_CERT_DIR",
        "object_storage.daemon_cert_dir",
    ),
    (
        "OBJECT_STORAGE_DAEMON_TIMEOUT_MS",
        "object_storage.daemon_timeout_ms",
    ),
    ("OBJECT_STORAGE_SSH_USER", "object_storage.ssh_user"),
    ("OBJECT_STORAGE_SSH_PORT", "object_storage.ssh_port"),
    (
        "COMMUNICATION_BOOTSTRAP_ENABLED",
        "communication.bootstrap_enabled",
    ),
    ("COMMUNICATION_EMAIL_ENABLED", "communication.email_enabled"),
    ("COMMUNICATION_SMS_ENABLED", "communication.sms_enabled"),
    ("SMTP_HOST", "communication.smtp.host"),
    ("SMTP_PORT", "communication.smtp.port"),
    ("SMTP_SECURITY", "communication.smtp.security"),
    ("SMTP_USER", "communication.smtp.user"),
    ("SMTP_FROM_EMAIL", "communication.smtp.from_email"),
    ("SMTP_FROM_NAME", "communication.smtp.from_name"),
    ("SMTP_REPLY_TO", "communication.smtp.reply_to"),
    ("SMTP_TIMEOUT_MS", "communication.smtp.timeout_ms"),
    ("SMTP_ALLOW_INSECURE", "communication.smtp.allow_insecure"),
    ("SMS_WEBHOOK_URL", "communication.sms.webhook_url"),
    ("SMS_SENDER_ID", "communication.sms.sender_id"),
    ("SMS_TIMEOUT_MS", "communication.sms.timeout_ms"),
    ("GOOGLE_AUTH_ENABLED", "communication.google.enabled"),
    ("GOOGLE_CLIENT_ID", "communication.google.client_id"),
    ("GOOGLE_HOSTED_DOMAIN", "communication.google.hosted_domain"),
    ("GOOGLE_REDIRECT_URI", "communication.google.redirect_uri"),
    ("PLATFORM_ALERT_EMAIL", "communication.platform_alert_email"),
    ("PLATFORM_ALERT_SMS", "communication.platform_alert_sms"),
    ("SANDBOX_REMOTE_DIR", "sandbox.remote_dir"),
    ("FIREWALL_ENABLED", "network.firewall_enabled"),
    ("SEED_TESTING_LIVE_EMULATORS", "seed.testing_live_emulators"),
    ("SEED_FAKE_RAILS_BLUEPRINTS", "seed.fake_rails_blueprints"),
    ("SYNTHETIC_SEED_FINALIZE_EXISTING", "seed.finalize_existing"),
    ("SYNTHETIC_SEED_KEY", "seed.key"),
    ("SYNTHETIC_YEARS_SPAN", "seed.years_span"),
    // Per-tier SSH settings attached to the generated `hosts[]` entries.
    ("ADMIN_SSH_PORT", "hosts[].ssh_port"),
    ("ADMIN_SSH_USER", "hosts[].ssh_user"),
    ("ADMIN_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("ADMIN_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("MERCHANT_SSH_PORT", "hosts[].ssh_port"),
    ("MERCHANT_SSH_USER", "hosts[].ssh_user"),
    ("MERCHANT_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("MERCHANT_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("CHECKOUT_SSH_PORT", "hosts[].ssh_port"),
    ("CHECKOUT_SSH_USER", "hosts[].ssh_user"),
    ("CHECKOUT_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("CHECKOUT_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("CORE_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("CORE_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("DB_SSH_PORT", "hosts[].ssh_port"),
    ("DB_SSH_USER", "hosts[].ssh_user"),
    ("DB_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("DB_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("PG_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("PG_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("REDIS_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("REDIS_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("AUDIT_DB_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("AUDIT_DB_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("LOG_DB_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("LOG_DB_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("BACKUP_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("BACKUP_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("OBJECT_STORAGE_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("OBJECT_STORAGE_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("FAKE_RAILS_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("FAKE_RAILS_SUDO_PASSWORD", "hosts[].sudo_password"),
    // Secret keys: the value is extracted to a reference, the name is reported.
    ("KMS_MASTER_KEY", "secret:kms_master_key"),
    ("KMS_KEYS_JSON", "secret:kms_keys_json"),
    (
        "SESSION_SIGNING_ED25519_SEED",
        "secret:session_signing_ed25519_seed",
    ),
    ("DB_PASSWORD", "database.owner_password"),
    ("DATABASE_URL", "database.url"),
    ("PG_DB_PASSWORD", "database.owner_password"),
    ("PG_APP_PASSWORD", "database.app_password"),
    ("PG_REPLICATION_PASSWORD", "database.replication_password"),
    ("REDIS_PASSWORD", "redis.password"),
    ("OBJECT_STORAGE_KEK_KEYRING", "object_storage.kek"),
    ("OBJECT_STORAGE_LIVE_KEK_KEYRING", "object_storage.live_kek"),
    (
        "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
        "object_storage.sandbox_kek",
    ),
    (
        "BACKUP_ENCRYPTION_KEY_HEX",
        "secret:backup_encryption_key_hex",
    ),
    ("BACKUP_PRIMARY_S3_ACCESS_KEY", "backup.access_key"),
    ("BACKUP_PRIMARY_S3_SECRET_KEY", "backup.secret_key"),
    (
        "FAKE_RAILS_ADMIN_PASSWORD",
        "secret:fake_rails_admin_password",
    ),
    ("FAKE_RAILS_JWT_SECRET", "secret:fake_rails_jwt_secret"),
    ("FAKE_RAILS_SEEDER_TOKEN", "secret:fake_rails_seeder_token"),
    (
        "FAKE_RAILS_CONTROL_TOKEN",
        "secret:fake_rails_control_token",
    ),
    (
        "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY",
        "secret:fake_rails_webhook_rsa_private_key",
    ),
    ("SMTP_PASSWORD", "secret:smtp_password"),
    ("SMS_PASSWORD", "secret:sms_webhook_secret"),
    ("SMS_WEBHOOK_SECRET", "secret:sms_webhook_secret"),
    ("GOOGLE_CLIENT_SECRET", "secret:google_client_secret"),
    // V3 unified deployment, storage, resource policy, observability, bootstrap & auxiliary tiers.
    ("DEPLOY_TARGET_HOST", "hosts[].address"),
    ("DEPLOY_TARGET_IP", "hosts[].address"),
    ("DEPLOY_PRIVATE_IP", "hosts[].private_ip"),
    ("DEPLOY_PUBLIC_IP", "hosts[].public_ip"),
    ("DEPLOY_SSH_USER", "hosts[].ssh_user"),
    ("DEPLOY_SSH_PORT", "hosts[].ssh_port"),
    ("DEPLOY_SSH_KEY_PATH", "hosts[].ssh_key"),
    ("DEPLOY_SUDO_PASSWORD", "hosts[].sudo_password"),
    ("BUILD_STRATEGY", "deployment.build_strategy"),
    ("SSH_KNOWN_HOSTS_POLICY", "deployment.known_hosts_policy"),
    ("DEPLOY_PARALLEL", "deployment.parallel"),
    (
        "AUTO_GENERATE_MISSING_SECRETS",
        "deployment.auto_generate_missing_secrets",
    ),
    ("RESOURCE_PROFILE", "resources.profile"),
    ("CORE_WORKERS", "resources.core_workers"),
    ("EDGE_WORKERS", "resources.edge_workers"),
    ("CORE_DB_POOL_MAX", "resources.core_db_pool_max"),
    ("WORKER_DB_POOL_MAX", "resources.worker_db_pool_max"),
    ("CGROUP_LIMITS", "resources.cgroup_limits"),
    ("SYSCTL_TUNING", "resources.sysctl_tuning"),
    ("PG_WORKER_USER", "database.worker_role"),
    ("PG_WORKER_PASSWORD", "database.worker_password"),
    ("PG_SOURCE", "storage.postgres.source"),
    ("PG_MAX_CONNECTIONS", "storage.postgres.max_connections"),
    ("PG_WORK_MEM_MB", "storage.postgres.work_mem_mb"),
    (
        "PG_SYNCHRONOUS_COMMIT",
        "storage.postgres.synchronous_commit",
    ),
    ("PG_SYNC_STANDBYS", "storage.postgres.sync_standbys"),
    ("PG_HA_MODE", "storage.postgres.ha"),
    ("PG_TLS_MODE", "storage.postgres.tls"),
    ("PG_CLIENT_CERT", "storage.postgres.client_cert"),
    ("PATRONI_SCOPE", "storage.patroni.scope"),
    ("PATRONI_NAMESPACE", "storage.patroni.namespace"),
    ("PATRONI_RESTAPI_PORT", "storage.patroni.restapi_port"),
    ("PATRONI_SUPERUSER", "storage.patroni.superuser"),
    (
        "PATRONI_SUPERUSER_PASSWORD",
        "storage.patroni.superuser_password",
    ),
    (
        "PATRONI_RESTAPI_PASSWORD",
        "storage.patroni.restapi_password",
    ),
    ("REDIS_ENABLED", "redis.enabled"),
    ("REDIS_PORT", "redis.port"),
    ("REDIS_TLS", "redis.tls"),
    ("REDIS_ENGINE", "storage.redis.engine"),
    ("REDIS_ACL", "storage.redis.acl"),
    ("REDIS_HA_MODE", "storage.redis.ha"),
    ("REDIS_SENTINEL_PORT", "storage.redis.sentinel_port"),
    ("REDIS_SENTINEL_QUORUM", "storage.redis.sentinel_quorum"),
    ("REDIS_SENTINEL_HOSTS", "storage.redis.sentinel_hosts"),
    ("REDIS_APPENDONLY", "storage.redis.appendonly"),
    ("CLAMAV_MODE", "storage.clamav.mode"),
    ("CLAMAV_MAX_THREADS", "storage.clamav.max_threads"),
    ("CLAMAV_MIN_MEMORY_MB", "storage.clamav.min_memory_mb"),
    ("CERTBOT_EMAIL", "certbot.email"),
    ("CERTBOT_STAGING", "certbot.staging"),
    ("CERTBOT_AUTO_ISSUE", "certbot.auto_issue"),
    ("CERTBOT_WEBROOT", "certbot.webroot_dir"),
    ("TLS_PKI_DIR", "tls.pki_dir"),
    ("SANDBOX_AUTO_SYNC_ON_DEPLOY", "sandbox.auto_sync_on_deploy"),
    ("OBSERVABILITY_ENABLED", "observability.enabled"),
    ("OBSERVABILITY_HOST", "observability.host"),
    ("GRAFANA_ADMIN_USER", "observability.grafana.admin_user"),
    (
        "GRAFANA_ADMIN_PASSWORD",
        "observability.grafana.admin_password",
    ),
    ("PROMETHEUS_PORT", "observability.prometheus.port"),
    ("ALERTMANAGER_PORT", "observability.alertmanager.port"),
    ("GRAFANA_PORT", "observability.grafana.port"),
    (
        "POSTGRES_EXPORTER_DATA_SOURCE",
        "observability.postgres_exporter.data_source",
    ),
    ("WATCH_ENABLED", "deployment.watch.enabled"),
    ("WATCH_WINDOW_MINUTES", "deployment.watch.window_minutes"),
    ("WATCH_MAX_ERROR_BPS", "deployment.watch.max_error_bps"),
    ("WATCH_MAX_P95_MS", "deployment.watch.max_p95_ms"),
    (
        "WATCH_MAX_WORKER_ERRORS",
        "deployment.watch.max_worker_errors",
    ),
    ("WATCH_AUTO_ROLLBACK", "deployment.watch.auto_rollback"),
    ("ADMIN_BOOTSTRAP_EMAIL", "admin_bootstrap.email"),
    ("ADMIN_BOOTSTRAP_PASSWORD", "admin_bootstrap.password"),
    ("ADMIN_BOOTSTRAP_FULL_NAME", "admin_bootstrap.full_name"),
    ("ADMIN_CREATE_DEV_USERS", "admin_bootstrap.create_dev_users"),
    ("DEV_PASSWORD", "admin_bootstrap.dev_password"),
    ("DEV_ADMIN_EMAIL", "admin_bootstrap.dev_admin_email"),
    ("DEV_CHECKER_EMAIL", "admin_bootstrap.dev_checker_email"),
    ("DEV_MERCHANT_EMAIL", "admin_bootstrap.dev_merchant_email"),
    (
        "DEV_MERCHANT_UNSCOPED",
        "admin_bootstrap.dev_merchant_unscoped",
    ),
    ("DEV_EXTRA_ADMIN_EMAILS", "admin_bootstrap.dev_extra_admins"),
    ("UAT_STUDIO_BASIC_AUTH_USER", "uat_studio.basic_auth_user"),
    (
        "UAT_STUDIO_BASIC_AUTH_PASSWORD",
        "uat_studio.basic_auth_password",
    ),
    ("UAT_DATA_LAB_PASSWORD", "secret:uat_data_lab_password"),
    ("UAT_OPERATOR_PASSWORD", "secret:uat_operator_password"),
    ("UAT_VERIFIER_PASSWORD", "secret:uat_verifier_password"),
    (
        "UAT_CASE_B_OWNER_PASSWORD",
        "secret:uat_case_b_owner_password",
    ),
    ("UAT_LAB_MERCHANT_ID", "uat_studio.lab_merchant_id"),
    ("UAT_ALLOWED_HOSTS", "uat_studio.allowed_hosts"),
    ("UAT_PUBLIC_ORIGIN", "uat_studio.public_origin"),
    ("UAT_DATA_LAB_EMAIL", "uat_studio.data_lab_email"),
    ("UAT_OPERATOR_EMAIL", "uat_studio.operator_email"),
    ("UAT_VERIFIER_EMAIL", "uat_studio.verifier_email"),
    ("UAT_CASE_B_OWNER_EMAIL", "uat_studio.case_b_owner_email"),
    ("UAT_ADMIN_API", "uat_studio.admin_api_url"),
    ("UAT_MERCHANT_API", "uat_studio.merchant_api_url"),
    ("UAT_CHECKOUT_API", "uat_studio.checkout_api_url"),
    ("UAT_PUBLIC_CHECKOUT_URL", "uat_studio.public_checkout_url"),
    ("UAT_ADMIN_PORTAL_URL", "uat_studio.admin_portal_url"),
    ("UAT_MERCHANT_PORTAL_URL", "uat_studio.merchant_portal_url"),
    ("UAT_CHECKOUT_PORTAL_URL", "uat_studio.checkout_portal_url"),
    (
        "UAT_FAKE_RAILS_PORTAL_URL",
        "uat_studio.fake_rails_portal_url",
    ),
    ("UAT_STUDIO_TRACKS", "uat_studio.tracks"),
    ("UAT_STUDIO_ENABLED", "uat_studio.enabled"),
    ("UAT_STUDIO_PORT", "uat_studio.port"),
    ("UAT_STUDIO_NGINX_PORT", "uat_studio.nginx_port"),
    ("UAT_STUDIO_DOMAIN", "uat_studio.domain"),
    ("UAT_STUDIO_SSL", "uat_studio.ssl"),
    ("LOCAL_MAIL_SINK_ENABLED", "mail_sink.enabled"),
    ("LOCAL_MAIL_SINK_SMTP_PORT", "mail_sink.smtp_port"),
    ("LOCAL_MAIL_SINK_HTTP_PORT", "mail_sink.http_port"),
];

/// One entry of `nodeId@sshHost:sshPort:privateIp:servicePort` (port of [`NodeSpec`]).
///
/// [`NodeSpec`]: https://example.invalid
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedNode {
    /// Node id.
    pub node_id: String,
    /// Address the orchestrator connects to.
    pub ssh_host: String,
    /// SSH port.
    pub ssh_port: u16,
    /// LAN address advertised to peers.
    pub private_ip: String,
    /// Service listener.
    pub service_port: u16,
}

/// Result of an import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    /// The mapped document.
    pub config: PgctlConfig,
    /// Import findings: unmapped keys, extracted secrets, weak secrets, PAN guard, bad nodes.
    pub problems: Vec<ConfigProblem>,
    /// Keys that went to [`PgctlConfig::extra`] (no TOML home).
    pub unmapped: Vec<String>,
    /// Secret keys whose *value* was not copied. Names only.
    pub extracted_secrets: Vec<String>,
}

/// Import a parsed environment map, returning only the document.
#[must_use]
pub fn import_env(env: &BTreeMap<String, String>) -> PgctlConfig {
    import_env_detailed(env).config
}

/// Import a parsed environment map and keep the findings.
///
/// Port of `deploy/lib/configSchema.ts:loadDeployConfig` (parse, map, guard, report), split so the
/// document and the findings can be inspected separately.
#[must_use]
pub fn import_env_detailed(env: &BTreeMap<String, String>) -> ImportOutcome {
    let mut config = PgctlConfig::default();
    let mut reader = Reader::new(env);
    let mut problems = Vec::new();
    let mut extracted = Vec::new();

    import_deployment(&mut reader, &mut config, &mut problems);
    import_resources(&mut reader, &mut config, &mut problems);
    import_core_runtime(&mut reader, &mut config, &mut problems, &mut extracted);
    import_communication(&mut reader, &mut config, &mut problems, &mut extracted);
    import_tls(&mut reader, &mut config, &mut problems);
    import_network(&mut reader, &mut config, &mut problems);
    import_secrets(&mut reader, &mut config, &mut problems);
    import_database(&mut reader, &mut config, &mut problems, &mut extracted);
    import_audit_and_log(&mut reader, &mut config, &mut problems, &mut extracted);
    import_redis(&mut reader, &mut config, &mut problems, &mut extracted);
    import_backup(&mut reader, &mut config, &mut problems, &mut extracted);
    import_object_storage(&mut reader, &mut config, &mut problems, &mut extracted);
    import_services(&mut reader, &mut config, &mut problems, &mut extracted);
    import_observability(&mut reader, &mut config, &mut problems, &mut extracted);
    import_auxiliary(&mut reader, &mut config, &mut problems, &mut extracted);
    import_hosts(&mut reader, &mut config, &mut problems, &mut extracted);
    import_sandbox_and_seed(&mut reader, &mut config, &mut problems);
    import_state_backup(&mut reader, &mut config, &mut problems, &mut extracted);

    // Every remaining key either becomes a non-secret fallback or a reported secret name.
    for (key, value) in env {
        if reader.consumed.contains(key) || value.trim().is_empty() {
            continue;
        }
        if is_secret_key(key) {
            extracted.push(key.clone());
            problems.push(ConfigProblem::warning(
                codes::SECRET_EXTRACTED,
                format!("secrets.{key}"),
                format!(
                    "{key} has no TOML home; its value was not copied - store it in secrets.age"
                ),
            ));
        } else {
            config.extra.insert(key.clone(), value.clone());
            problems.push(ConfigProblem::warning(
                codes::UNMAPPED,
                format!("extra.{key}"),
                format!("{key} has no pgctl.toml home; kept in extra for review"),
            ));
        }
    }

    // Weak secrets are checked while the values still exist (they never enter the document).
    for key in raw_secret_keys(env) {
        // The webhook RSA key is PEM/base64 material, not a passphrase; its PKCS#8 RSA-2048
        // shape is validated in `validate_secrets` instead of the entropy heuristics.
        if key.eq_ignore_ascii_case(crate::fake_rails_key::FAKE_RAILS_WEBHOOK_RSA_KEY_SECRET) {
            continue;
        }
        if let Some(value) = env.get(&key) {
            if value.trim().is_empty() {
                continue;
            }
            if let Some(reason) = weak_secret_reason(value) {
                problems.push(ConfigProblem::warning(
                    codes::WEAK_SECRET,
                    format!("secrets.{key}"),
                    format!("{key} {reason}"),
                ));
            }
        }
    }

    // PAN guard over the raw environment, exactly like `loadDeployConfig`.
    for (key, value) in env {
        if is_pan_key(key) {
            problems.push(ConfigProblem::error(
                codes::PAN_RAIL_GUARD,
                format!("env.{key}"),
                format!(
                    "{key} is refused: card PAN/CVV rails are out of PCI scope (docs/pci-scope.md)"
                ),
            ));
        } else if looks_like_card_pan(value) {
            problems.push(ConfigProblem::error(
                codes::PAN_RAIL_GUARD,
                format!("env.{key}"),
                format!("{key} holds card-PAN-shaped data (Luhn-valid 13-19 digits); refused"),
            ));
        }
    }

    problems.sort_by(|left, right| {
        (left.code, &left.path, &left.message).cmp(&(right.code, &right.path, &right.message))
    });
    problems.dedup();
    let unmapped = config.extra.keys().cloned().collect();
    ImportOutcome {
        config,
        problems,
        unmapped,
        extracted_secrets: extracted,
    }
}

/// Parse `deploy.env` text. Port of `parseDeployEnv`:
///
/// - a quoted value ends at its closing quote, so an inline `# "auto" | "fresh"` comment is not
///   part of the value;
/// - an unquoted value stops at ` #`;
/// - blank lines, comments and lines without `=` are ignored;
/// - the last duplicate wins.
#[must_use]
pub fn parse_env_source(source: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for raw_line in source.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            continue;
        }
        let value = raw_value.trim();
        let value = if let Some(rest) = value.strip_prefix('"') {
            rest.split('"').next().unwrap_or(rest)
        } else if let Some(rest) = value.strip_prefix('\'') {
            rest.split('\'').next().unwrap_or(rest)
        } else if let Some(index) = value.find(" #") {
            value[..index].trim()
        } else {
            value
        };
        values.insert(key.to_owned(), value.to_owned());
    }
    values
}

/// Read and parse an environment file.
pub fn parse_env_file(path: &std::path::Path) -> Result<BTreeMap<String, String>, std::io::Error> {
    let text = std::fs::read_to_string(path)?;
    Ok(parse_env_source(&text))
}

/// Port of `parseNodeList`: comma separated `nodeId@sshHost:sshPort:privateIp:servicePort`.
pub fn parse_node_list(value: &str) -> Result<Vec<ParsedNode>, String> {
    let mut nodes = Vec::new();
    let mut ids = BTreeSet::new();
    let mut endpoints = BTreeSet::new();
    for raw_entry in value.split(',') {
        let entry = raw_entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((node_id, rest)) = entry.split_once('@') else {
            return Err(format!(
                "node '{entry}' must use nodeId@sshHost:sshPort:privateIp:servicePort"
            ));
        };
        if node_id.is_empty() || rest.is_empty() {
            return Err(format!(
                "node '{entry}' must use nodeId@sshHost:sshPort:privateIp:servicePort"
            ));
        }
        let (ssh_host, ssh_port_raw, private_ip, service_port_raw) = split_node_fields(rest)
            .ok_or_else(|| {
                format!(
                    "node '{entry}' must have exactly sshHost:sshPort:privateIp:servicePort after '@'"
                )
            })?;
        if !is_valid_node_id(node_id) {
            return Err(format!("node id '{node_id}' is invalid"));
        }
        check_host_or_ip(ssh_host, &format!("node '{node_id}' sshHost"))?;
        check_host_or_ip(private_ip, &format!("node '{node_id}' privateIp"))?;
        let ssh_port = parse_port(ssh_port_raw, &format!("node '{node_id}' sshPort"))?;
        let service_port = parse_port(service_port_raw, &format!("node '{node_id}' servicePort"))?;
        if !ids.insert(node_id.to_owned()) {
            return Err(format!("duplicate node id '{node_id}'"));
        }
        let endpoint = format!("{private_ip}:{service_port}");
        if !endpoints.insert(endpoint.clone()) {
            return Err(format!("duplicate endpoint '{endpoint}' in node list"));
        }
        nodes.push(ParsedNode {
            node_id: node_id.to_owned(),
            ssh_host: ssh_host.to_owned(),
            ssh_port,
            private_ip: private_ip.to_owned(),
            service_port,
        });
    }
    Ok(nodes)
}

fn is_valid_node_id(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

fn split_node_fields(rest: &str) -> Option<(&str, &str, &str, &str)> {
    fn take_host_and_colon(input: &str) -> Option<(&str, &str)> {
        let trimmed = input.trim_start();
        if let Some(after_open) = trimmed.strip_prefix('[') {
            let close = after_open.find(']')?;
            let host = &after_open[..close];
            let rem = after_open[close + 1..].trim_start().strip_prefix(':')?;
            Some((host.trim(), rem))
        } else {
            let (host, rem) = trimmed.split_once(':')?;
            Some((host.trim(), rem))
        }
    }
    let (ssh_host, rem1) = take_host_and_colon(rest)?;
    let (ssh_port, rem2) = rem1.split_once(':')?;
    let (private_ip, service_port) = take_host_and_colon(rem2)?;
    if service_port.contains(':') {
        return None;
    }
    Some((ssh_host, ssh_port.trim(), private_ip, service_port.trim()))
}

fn check_host_or_ip(value: &str, label: &str) -> Result<(), String> {
    if value.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    // Purely numeric dotted notation (e.g. `10.0.0.999`) must fail as bad IPv4, not pass as DNS.
    let digits_or_dots = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit() || c == '.');
    if digits_or_dots {
        return Err(format!(
            "{label}: '{value}' must be an IPv4/IPv6 address or hostname"
        ));
    }
    let valid_dns = !value.is_empty()
        && value.len() <= 253
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value.split('.').all(|seg| {
            !seg.is_empty()
                && seg.len() <= 63
                && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    if valid_dns {
        Ok(())
    } else {
        Err(format!(
            "{label}: '{value}' must be an IPv4/IPv6 address or hostname"
        ))
    }
}

fn parse_port(value: &str, label: &str) -> Result<u16, String> {
    if value.is_empty() || !value.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(format!("{label}: '{value}' must be a port number"));
    }
    value
        .parse::<u16>()
        .map_err(|_| format!("{label}: '{value}' is out of range"))
}

/// True when a key holds a secret value that must be moved to `secrets.age` instead of the TOML.
#[must_use]
pub fn is_secret_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if upper.ends_with("_PATH") || upper.ends_with("_DIR") || upper.ends_with("_ID") {
        return false;
    }
    // Names that contain a secret word but are plain configuration.
    const NOT_SECRET: &[&str] = &[
        "SYNTHETIC_SEED_KEY",
        "KMS_MASTER_KEY_ID",
        "BACKUP_WALG_SHA256",
        // A filesystem path on the connecting hosts; the key bytes are not in the env value.
        "DATABASE_CLIENT_KEY",
    ];
    if NOT_SECRET.contains(&upper.as_str()) {
        return false;
    }
    const EXPLICIT: &[&str] = &[
        "KMS_MASTER_KEY",
        "KMS_KEYS_JSON",
        "KMS_MASTER_KEY_HEX",
        "SESSION_SIGNING_ED25519_SEED",
        "DB_PASSWORD",
        "DATABASE_URL",
        "PG_DB_PASSWORD",
        "PG_APP_PASSWORD",
        "PG_REPLICATION_PASSWORD",
        "LEADER_ELECTION_DATABASE_URL",
        "REDIS_PASSWORD",
        "AUDIT_DB_PASSWORD",
        "LOG_DB_PASSWORD",
        "BACKUP_ENCRYPTION_KEY_HEX",
        "BACKUP_PRIMARY_S3_ACCESS_KEY",
        "BACKUP_PRIMARY_S3_SECRET_KEY",
        "OBJECT_STORAGE_KEK_KEYRING",
        "OBJECT_STORAGE_LIVE_KEK_KEYRING",
        "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
        "FAKE_RAILS_ADMIN_PASSWORD",
        "FAKE_RAILS_JWT_SECRET",
        "FAKE_RAILS_SEEDER_TOKEN",
        "FAKE_RAILS_CONTROL_TOKEN",
        "FAKE_RAILS_DATABASE_URL",
        "FAKE_RAILS_DB_PASSWORD",
        "FAKE_RAILS_PROVIDER_API_KEY",
        "FAKE_RAILS_PROVIDER_API_SECRET",
        "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY",
        "SMTP_PASSWORD",
        "SMS_WEBHOOK_SECRET",
        "GOOGLE_CLIENT_SECRET",
        "DEPLOY_STATE_BACKUP_PASSPHRASE",
        "DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON",
        "DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET",
        "DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN",
        "GOOGLE_DRIVE_API_KEY",
        "DEPLOY_STATE_GDRIVE_API_KEY",
    ];
    if EXPLICIT.contains(&upper.as_str()) {
        return true;
    }
    upper.ends_with("_PASSWORD")
        || upper.ends_with("_PASSWD")
        || upper.ends_with("_SECRET")
        || upper.ends_with("_TOKEN")
        || upper.ends_with("_KEY")
        || upper.ends_with("_KEYRING")
        || upper.ends_with("_KEY_HEX")
}

fn raw_secret_keys(env: &BTreeMap<String, String>) -> Vec<String> {
    env.keys()
        .filter(|key| is_secret_key(key))
        .cloned()
        .collect()
}

struct Reader<'a> {
    env: &'a BTreeMap<String, String>,
    consumed: BTreeSet<String>,
}

impl<'a> Reader<'a> {
    fn new(env: &'a BTreeMap<String, String>) -> Self {
        Self {
            env,
            consumed: BTreeSet::new(),
        }
    }

    /// Read a key, mark it consumed and return `None` for a blank value (TS `.default()`).
    fn raw(&mut self, key: &str) -> Option<String> {
        self.consumed.insert(key.to_owned());
        self.env
            .get(key)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    /// Peek without consuming (tier SSH user defaults).
    fn peek(&self, key: &str) -> Option<&str> {
        self.env.get(key).map(String::as_str)
    }
}

fn take_port(reader: &mut Reader<'_>, key: &str, problems: &mut Vec<ConfigProblem>) -> Option<u16> {
    let value = reader.raw(key)?;
    match value.parse::<u16>() {
        Ok(port) if port > 0 => Some(port),
        _ => {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                key,
                "must be a port between 1 and 65535",
            ));
            None
        }
    }
}

fn take_u32(reader: &mut Reader<'_>, key: &str, problems: &mut Vec<ConfigProblem>) -> Option<u32> {
    let value = reader.raw(key)?;
    match value.parse::<u32>() {
        Ok(number) => Some(number),
        Err(_) => {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                key,
                "must be an unsigned integer",
            ));
            None
        }
    }
}

fn take_u16(reader: &mut Reader<'_>, key: &str, problems: &mut Vec<ConfigProblem>) -> Option<u16> {
    let value = reader.raw(key)?;
    match value.parse::<u16>() {
        Ok(number) => Some(number),
        Err(_) => {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                key,
                "must be an unsigned integer",
            ));
            None
        }
    }
}

fn take_bool(
    reader: &mut Reader<'_>,
    key: &str,
    problems: &mut Vec<ConfigProblem>,
) -> Option<bool> {
    let value = reader.raw(key)?;
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                key,
                "must be true/false, 1/0 or yes/no",
            ));
            None
        }
    }
}

/// Parse a JSON object of `key -> positive integer` (for example `{"pii-enc":2}`).
fn take_json_versions(
    reader: &mut Reader<'_>,
    key: &str,
    problems: &mut Vec<ConfigProblem>,
) -> Option<BTreeMap<String, u32>> {
    let value = reader.raw(key)?;
    let parsed = serde_json::from_str::<serde_json::Value>(&value)
        .ok()
        .and_then(|value| value.as_object().cloned());
    let Some(entries) = parsed else {
        problems.push(ConfigProblem::error(
            codes::INVALID_ENV_VALUE,
            key,
            "must be a JSON object such as {\"pii-enc\":2}",
        ));
        return None;
    };
    let mut versions = BTreeMap::new();
    for (name, version) in entries {
        match version.as_u64().and_then(|value| u32::try_from(value).ok()) {
            Some(version) if version >= 1 => {
                versions.insert(name, version);
            }
            _ => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    key,
                    format!("'{name}' must map to a positive integer version"),
                ));
            }
        }
    }
    Some(versions)
}

fn take_secret(reader: &mut Reader<'_>, key: &str, extracted: &mut Vec<String>) -> Option<String> {
    reader.raw(key)?;
    extracted.push(key.to_owned());
    Some(format!("secret:{}", key.to_ascii_lowercase()))
}

/// Parse `DATABASE_TLS_MODE` (`managed`, `external`, `off`; `disabled`/`none` alias `off`).
fn parse_database_tls_mode(value: &str) -> Option<DatabaseTlsMode> {
    match value.trim().to_ascii_lowercase().as_str() {
        "managed" => Some(DatabaseTlsMode::Managed),
        "external" => Some(DatabaseTlsMode::External),
        "off" | "disabled" | "disable" | "none" => Some(DatabaseTlsMode::Off),
        _ => None,
    }
}

/// Parse a libpq `sslmode` (`verify_ca`/`verify_full` accepted as aliases).
fn parse_sslmode(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "disable" => Some("disable"),
        "allow" => Some("allow"),
        "prefer" => Some("prefer"),
        "require" => Some("require"),
        // node-postgres spelling used by the retired TypeScript engine; sqlx/libpq call it
        // `require` (encrypted, no certificate verification).
        "no-verify" | "no_verify" => Some("require"),
        "verify-ca" | "verify_ca" => Some("verify-ca"),
        "verify-full" | "verify_full" => Some("verify-full"),
        _ => None,
    }
}

fn non_empty(reader: &Reader<'_>, key: &str) -> bool {
    reader
        .peek(key)
        .is_some_and(|value| !value.trim().is_empty())
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

fn import_deployment(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
) {
    if let Some(value) = reader.raw("DEPLOY_ENV") {
        config.deployment.environment = match value.to_ascii_lowercase().as_str() {
            "production" => Environment::Production,
            "staging" => Environment::Staging,
            "development" => Environment::Development,
            "test" => Environment::Test,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "DEPLOY_ENV",
                    format!("'{other}' must be production, staging, development or test"),
                ));
                Environment::Production
            }
        };
    }
    if let Some(value) = reader.raw("DEPLOY_MODE") {
        config.deployment.mode = match value.to_ascii_lowercase().as_str() {
            "auto" => crate::model::DeployMode::Auto,
            "fresh" => crate::model::DeployMode::Fresh,
            "update" => crate::model::DeployMode::Update,
            "rolling_update" | "rolling-update" => crate::model::DeployMode::RollingUpdate,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "DEPLOY_MODE",
                    format!("'{other}' must be auto, fresh, update or rolling_update"),
                ));
                config.deployment.mode
            }
        };
    }
    if let Some(value) = take_u32(reader, "KEEP_RELEASES", problems) {
        config.deployment.keep_releases = value;
    }
    if let Some(value) = take_u16(reader, "ROLLING_BATCH_SIZE", problems) {
        config.deployment.rolling_batch_size = value;
    }
    if let Some(value) = reader.raw("BUN_VERSION") {
        config.deployment.bun_version = value;
    }
    if let Some(value) = reader.raw("BUN_SHA256") {
        config.deployment.bun_sha256 = Some(value);
    }
    if let Some(value) = reader.raw("DEPLOY_NAME") {
        config.deployment.name = value;
    }
    if let Some(value) = reader.raw("BUILD_STRATEGY") {
        config.deployment.build_strategy = match value.to_ascii_lowercase().as_str() {
            "auto" => BuildStrategyMode::Auto,
            "local" => BuildStrategyMode::Local,
            "remote" => BuildStrategyMode::Remote,
            "skip" => BuildStrategyMode::Skip,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "BUILD_STRATEGY",
                    format!("'{other}' must be auto, local, remote or skip"),
                ));
                config.deployment.build_strategy
            }
        };
    }
    if let Some(value) = reader.raw("SSH_KNOWN_HOSTS_POLICY") {
        config.deployment.known_hosts_policy = match value.to_ascii_lowercase().as_str() {
            "strict" => KnownHostsPolicy::Strict,
            "prompt" => KnownHostsPolicy::Prompt,
            "tofu" => KnownHostsPolicy::Tofu,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "SSH_KNOWN_HOSTS_POLICY",
                    format!("'{other}' must be strict, prompt or tofu"),
                ));
                config.deployment.known_hosts_policy
            }
        };
    }
    if let Some(value) = take_u16(reader, "DEPLOY_PARALLEL", problems) {
        config.deployment.parallel = value;
    }
    if let Some(value) = take_bool(reader, "AUTO_GENERATE_MISSING_SECRETS", problems) {
        config.deployment.auto_generate_missing_secrets = value;
    }
    if let Some(value) = take_bool(reader, "WATCH_ENABLED", problems) {
        config.deployment.watch.enabled = value;
    }
    if let Some(value) = take_u16(reader, "WATCH_WINDOW_MINUTES", problems) {
        config.deployment.watch.window_minutes = value;
    }
    if let Some(value) = take_u32(reader, "WATCH_MAX_ERROR_BPS", problems) {
        config.deployment.watch.max_error_bps = value;
    }
    if let Some(value) = take_u32(reader, "WATCH_MAX_P95_MS", problems) {
        config.deployment.watch.max_p95_ms = value;
    }
    if let Some(value) = take_u32(reader, "WATCH_MAX_WORKER_ERRORS", problems) {
        config.deployment.watch.max_worker_errors = value;
    }
    if let Some(value) = take_bool(reader, "WATCH_AUTO_ROLLBACK", problems) {
        config.deployment.watch.auto_rollback = value;
    }
    let testing_server_explicit = reader
        .peek("TESTING_SERVER")
        .is_some_and(|value| !value.trim().is_empty());
    if let Some(value) = take_bool(reader, "TESTING_SERVER", problems) {
        config.deployment.testing_server = value;
    }
    if let Some(value) = take_bool(reader, "ALLOW_OFFICIAL_SANDBOX_ON_LIVE", problems) {
        config.deployment.allow_official_sandbox_on_live = value;
    }
    // Legacy `IS_TEST_SERVER` maps onto `deployment.testing_server` only on non-production
    // deployments; production validation refuses both spellings with
    // `TESTING_SERVER_PRODUCTION_FORBIDDEN`. An explicit `TESTING_SERVER` wins when both are set.
    if let Some(value) = take_bool(reader, "IS_TEST_SERVER", problems) {
        if testing_server_explicit {
            if value && config.is_production() {
                problems.push(ConfigProblem::error(
                    codes::TESTING_SERVER_PRODUCTION_FORBIDDEN,
                    "IS_TEST_SERVER",
                    "IS_TEST_SERVER (services.core.is_test_server) is refused when the deployment environment is production",
                ));
            } else if value {
                problems.push(ConfigProblem::warning(
                    codes::DEPRECATED_IS_TEST_SERVER,
                    "IS_TEST_SERVER",
                    "IS_TEST_SERVER is deprecated and ignored because TESTING_SERVER is set",
                ));
            }
        } else {
            config.services.core.is_test_server = value;
            if value && !config.is_production() {
                config.deployment.testing_server = true;
                problems.push(ConfigProblem::warning(
                    codes::DEPRECATED_IS_TEST_SERVER,
                    "IS_TEST_SERVER",
                    "IS_TEST_SERVER is deprecated; use TESTING_SERVER (deployment.testing_server) on a non-production testing server",
                ));
            }
        }
    }
}

fn import_resources(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
) {
    if let Some(value) = reader.raw("RESOURCE_PROFILE") {
        config.resources.profile = match value.to_ascii_lowercase().as_str() {
            "auto" => ResourceProfile::Auto,
            "compact" => ResourceProfile::Compact,
            "balanced" => ResourceProfile::Balanced,
            "performance" => ResourceProfile::Performance,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "RESOURCE_PROFILE",
                    format!("'{other}' must be auto, compact, balanced or performance"),
                ));
                config.resources.profile
            }
        };
    }
    if let Some(value) = take_u16(reader, "CORE_WORKERS", problems) {
        config.resources.core_workers = Some(value);
    }
    if let Some(value) = take_u16(reader, "EDGE_WORKERS", problems) {
        config.resources.edge_workers = Some(value);
    }
    if let Some(value) = take_u16(reader, "CORE_DB_POOL_MAX", problems) {
        config.resources.core_db_pool_max = Some(value);
    }
    if let Some(value) = take_u16(reader, "WORKER_DB_POOL_MAX", problems) {
        config.resources.worker_db_pool_max = Some(value);
    }
    if let Some(value) = take_bool(reader, "CGROUP_LIMITS", problems) {
        config.resources.cgroup_limits = value;
    }
    if let Some(value) = take_bool(reader, "SYSCTL_TUNING", problems) {
        config.resources.sysctl_tuning = value;
    }
}

fn import_core_runtime(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = reader.raw("CORE_REMOTE_DIR") {
        config.services.core.remote_dir = value;
    }
    if let Some(value) = take_secret(reader, "KMS_MASTER_KEY", extracted) {
        config.services.core.kms_master_key = Some(value);
    }
    if let Some(value) = reader.raw("KMS_MASTER_KEY_ID") {
        config.services.core.kms_master_key_id = value;
    }
    if let Some(value) = take_secret(reader, "KMS_MASTER_KEY_HEX", extracted) {
        config.services.core.kms_master_key_hex = Some(value);
    }
    if let Some(value) = take_secret(reader, "KMS_KEYS_JSON", extracted) {
        config.services.core.kms_keys_json = Some(value);
    }
    if let Some(value) = take_secret(reader, "SESSION_SIGNING_ED25519_SEED", extracted) {
        config.services.core.session_signing_ed25519_seed = Some(value);
    }
    if let Some(value) = take_bool(reader, "SESSION_SIGNING_V2_ENABLED", problems) {
        config.services.core.session_signing_v2_enabled = value;
    }
    if let Some(value) = reader.raw("SESSION_SIGNING_KEY_ID") {
        config.services.core.session_signing_key_id = Some(value);
    }
    if let Some(value) = take_bool(reader, "SESSION_REFRESH_TOKENS_ENABLED", problems) {
        config.services.core.session_refresh_tokens_enabled = Some(value);
    }
    if let Some(value) = take_u32(reader, "SESSION_REFRESH_TTL_SECONDS", problems) {
        config.services.core.session_refresh_ttl_seconds = value;
    }
    if let Some(value) = take_bool(reader, "VAULT_V2_WRITE_ENABLED", problems) {
        config.services.core.vault_v2_write_enabled = value;
    }
    if let Some(value) = take_json_versions(reader, "VAULT_V2_ACTIVE_VERSIONS", problems) {
        config.services.core.vault_v2_active_versions = value;
    }
    if let Some(value) = take_bool(reader, "VAULT_V2_BOUND_AAD_ENABLED", problems) {
        config.services.core.vault_v2_bound_aad_enabled = value;
    }
    if let Some(value) = take_u16(reader, "STORAGE_SHARD_COUNT", problems) {
        config.services.core.storage_shard_count = value;
    }
    if let Some(value) = take_u32(reader, "READ_REPLICA_MAX_LAG_MS", problems) {
        config.services.core.read_replica_max_lag_ms = value;
    }
    if let Some(value) = reader.raw("KYB_SCANNER_MODE") {
        config.services.core.kyb_scanner_mode = match value.to_ascii_lowercase().as_str() {
            "eicar" => KybScannerMode::Eicar,
            "disabled" => KybScannerMode::Disabled,
            "clamd" => KybScannerMode::Clamd,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "KYB_SCANNER_MODE",
                    format!("'{other}' must be eicar, disabled or clamd"),
                ));
                config.services.core.kyb_scanner_mode
            }
        };
    }
    if let Some(value) = reader.raw("KYB_CLAMD_ADDRESS") {
        config.services.core.kyb_clamd_address = value;
    }
    if let Some(value) = take_u16(reader, "KYB_RESCAN_DAYS", problems) {
        config.services.core.kyb_rescan_days = value;
    }
    if let Some(value) = reader.raw("BASE_CURRENCY") {
        config.services.core.base_currency = value;
    }
    if let Some(value) = reader.raw("GATEWAY_TIMEZONE") {
        config.services.core.gateway_timezone = value;
    }
    // `IS_TEST_SERVER` is imported in `import_deployment` (legacy alias of
    // `deployment.testing_server`, non-production only).
}

fn import_communication(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    let communication = &mut config.communication;
    if let Some(value) = take_bool(reader, "COMMUNICATION_BOOTSTRAP_ENABLED", problems) {
        communication.bootstrap_enabled = value;
    }
    if let Some(value) = take_bool(reader, "COMMUNICATION_EMAIL_ENABLED", problems) {
        communication.email_enabled = value;
    }
    if let Some(value) = reader.raw("SMTP_HOST") {
        communication.smtp.host = Some(value);
    }
    if let Some(value) = take_port(reader, "SMTP_PORT", problems) {
        communication.smtp.port = value;
    }
    if let Some(value) = reader.raw("SMTP_SECURITY") {
        communication.smtp.security = match value.to_ascii_uppercase().as_str() {
            "TLS" => SmtpSecurity::Tls,
            "STARTTLS" => SmtpSecurity::Starttls,
            "NONE" => SmtpSecurity::None,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "SMTP_SECURITY",
                    format!("'{other}' must be TLS, STARTTLS or NONE"),
                ));
                communication.smtp.security
            }
        };
    }
    if let Some(value) = reader.raw("SMTP_USER") {
        communication.smtp.user = Some(value);
    }
    if let Some(value) = take_secret(reader, "SMTP_PASSWORD", extracted) {
        communication.smtp.password = Some(value);
    }
    if let Some(value) = reader.raw("SMTP_FROM_EMAIL") {
        communication.smtp.from_email = Some(value);
    }
    if let Some(value) = reader.raw("SMTP_FROM_NAME") {
        communication.smtp.from_name = value;
    }
    if let Some(value) = reader.raw("SMTP_REPLY_TO") {
        communication.smtp.reply_to = Some(value);
    }
    if let Some(value) = take_u32(reader, "SMTP_TIMEOUT_MS", problems) {
        communication.smtp.timeout_ms = value;
    }
    if let Some(value) = take_bool(reader, "SMTP_ALLOW_INSECURE", problems) {
        communication.smtp.allow_insecure = value;
    }
    if let Some(value) = take_bool(reader, "COMMUNICATION_SMS_ENABLED", problems) {
        communication.sms_enabled = value;
    }
    if let Some(value) = reader.raw("SMS_WEBHOOK_URL") {
        communication.sms.webhook_url = Some(value);
    }
    if let Some(value) = take_secret(reader, "SMS_WEBHOOK_SECRET", extracted) {
        communication.sms.webhook_secret = Some(value);
    }
    if let Some(value) = reader.raw("SMS_SENDER_ID") {
        communication.sms.sender_id = Some(value);
    }
    if let Some(value) = take_u32(reader, "SMS_TIMEOUT_MS", problems) {
        communication.sms.timeout_ms = value;
    }
    if let Some(value) = take_bool(reader, "GOOGLE_AUTH_ENABLED", problems) {
        communication.google.enabled = value;
    }
    if let Some(value) = reader.raw("GOOGLE_CLIENT_ID") {
        communication.google.client_id = Some(value);
    }
    if let Some(value) = take_secret(reader, "GOOGLE_CLIENT_SECRET", extracted) {
        communication.google.client_secret = Some(value);
    }
    if let Some(value) = reader.raw("GOOGLE_HOSTED_DOMAIN") {
        communication.google.hosted_domain = Some(value);
    }
    if let Some(value) = reader.raw("GOOGLE_REDIRECT_URI") {
        communication.google.redirect_uri = Some(value);
    }
    if let Some(value) = reader.raw("PLATFORM_ALERT_EMAIL") {
        communication.platform_alert_email = Some(value);
    }
    if let Some(value) = reader.raw("PLATFORM_ALERT_SMS") {
        communication.platform_alert_sms = Some(value);
    }
}

fn import_tls(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
) {
    if let Some(value) = take_bool(reader, "ROTATE_MTLS_CERTS", problems) {
        config.tls.rotate = value;
    }
    if let Some(value) = take_u16(reader, "MTLS_VALIDITY_DAYS", problems) {
        config.tls.leaf_days = value;
    }
    if let Some(value) = take_u16(reader, "MTLS_RENEW_WITHIN_DAYS", problems) {
        config.tls.renew_within_days = value;
    }
    let mut modes = Vec::new();
    for (key, portal) in [
        ("MERCHANT_SSL_MODE", "merchant"),
        ("CHECKOUT_SSL_MODE", "checkout"),
    ] {
        if let Some(value) = reader.raw(key) {
            let mode = match value.to_ascii_lowercase().as_str() {
                "certbot" => Some(TlsMode::Certbot),
                "custom" => Some(TlsMode::Custom),
                "self_signed" | "self-signed" => Some(TlsMode::SelfSigned),
                other => {
                    problems.push(ConfigProblem::error(
                        codes::INVALID_ENV_VALUE,
                        key,
                        format!("'{other}' must be certbot, custom or self_signed"),
                    ));
                    None
                }
            };
            if let Some(mode) = mode {
                match portal {
                    "merchant" => config.services.edges.merchant.ssl_mode = Some(mode),
                    "checkout" => config.services.edges.checkout.ssl_mode = Some(mode),
                    _ => {}
                }
                modes.push((portal, mode));
            }
        }
    }
    for (key, portal) in [("MERCHANT_SSL", "merchant"), ("CHECKOUT_SSL", "checkout")] {
        if let Some(enabled) = take_bool(reader, key, problems) {
            match portal {
                "merchant" => config.services.edges.merchant.ssl = enabled,
                "checkout" => config.services.edges.checkout.ssl = enabled,
                _ => {}
            }
            if !enabled {
                problems.push(ConfigProblem::warning(
                    codes::PRODUCTION_REQUIRES_TLS,
                    key,
                    format!("{portal} serves plain HTTP; production validation will refuse it"),
                ));
                modes.push((portal, TlsMode::SelfSigned));
            }
        }
    }
    if let Some(value) = reader.raw("MERCHANT_SSL_CERT_PATH") {
        config.services.edges.merchant.ssl_cert_path = Some(value);
    }
    if let Some(value) = reader.raw("MERCHANT_SSL_KEY_PATH") {
        config.services.edges.merchant.ssl_key_path = Some(value);
    }
    if let Some(value) = reader.raw("CHECKOUT_SSL_CERT_PATH") {
        config.services.edges.checkout.ssl_cert_path = Some(value);
    }
    if let Some(value) = reader.raw("CHECKOUT_SSL_KEY_PATH") {
        config.services.edges.checkout.ssl_key_path = Some(value);
    }
    if let Some((_, first_mode)) = modes.first() {
        if modes.iter().any(|(_, mode)| mode != first_mode) {
            problems.push(ConfigProblem::warning(
                codes::INVALID_ENV_VALUE,
                "tls.mode",
                "MERCHANT_SSL_MODE and CHECKOUT_SSL_MODE differ; pgctl.toml has one public TLS mode, using the merchant one",
            ));
        }
        config.tls.mode = *first_mode;
    }
    if let Some(value) = reader.raw("MERCHANT_DOMAIN") {
        config.services.edges.merchant.public_host = Some(value);
    }
    if let Some(value) = reader.raw("CHECKOUT_DOMAIN") {
        config.services.edges.checkout.public_host = Some(value);
    }
    if let Some(value) = reader.raw("CHECKOUT_PUBLIC_BASE_URL") {
        config.services.edges.checkout.public_base_url = Some(value);
    }
    if let Some(value) = reader.raw("ADMIN_DOMAIN") {
        // The admin `server_name` is LAN-only; it is not a public TLS identity, so it is never
        // added to `tls.certbot_domains` (that mapping produced CERT_SAN_MISMATCH).
        config.services.edges.admin.domain = Some(value);
    }
    if let Some(value) = reader.raw("CERTBOT_EMAIL") {
        config.certbot.email = Some(value);
    }
    if let Some(value) = take_bool(reader, "CERTBOT_STAGING", problems) {
        config.certbot.staging = value;
    }
    if let Some(value) = take_bool(reader, "CERTBOT_AUTO_ISSUE", problems) {
        config.certbot.auto_issue = value;
    }
    if let Some(value) = reader.raw("CERTBOT_WEBROOT") {
        config.certbot.webroot_dir = value;
    }
    if let Some(value) = reader.raw("TLS_PKI_DIR") {
        config.tls.pki_dir = value;
    }
    let fake_rails_host = config
        .services
        .fake_rails
        .public_host
        .clone()
        .or_else(|| reader.peek("FAKE_RAILS_DOMAIN").map(str::to_owned));
    for host in [
        config.services.edges.merchant.public_host.clone(),
        config.services.edges.checkout.public_host.clone(),
        fake_rails_host,
    ]
    .into_iter()
    .flatten()
    {
        if is_fqdn(&host)
            && !config
                .tls
                .certbot_domains
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&host))
        {
            config.tls.certbot_domains.push(host);
        }
    }
}

fn import_network(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
) {
    if let Some(value) = take_bool(reader, "FIREWALL_ENABLED", problems) {
        config.network.firewall_enabled = value;
    }
    if let Some(value) = reader.raw("LAN_ALLOWED_CIDRS") {
        config.network.lan_allowlist = split_list(&value);
    }
    if let Some(value) = reader.raw("SSH_ALLOWED_CIDRS") {
        config.network.ssh_allowlist = split_list(&value);
    }
    if let Some(value) = reader.raw("TRUSTED_PROXY_CIDRS") {
        config.network.trusted_proxies = split_list(&value);
    }
    if let Some(value) = reader.raw("CORS_ORIGINS") {
        config.network.cors_origins = split_list(&value);
    }
    if let Some(value) = reader.raw("CORE_BACK_URLS") {
        config.network.core_back_urls = split_list(&value);
    }
    if let Some(value) = reader.raw("SANDBOX_CORE_BACK_URLS") {
        config.network.sandbox_core_back_urls = split_list(&value);
    }
}

fn import_secrets(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
) {
    if let Some(value) = reader.raw("AGE_FILE") {
        config.secrets.age_file = Some(value);
    }
    if let Some(value) = reader.raw("SYSTEMD_CREDENTIALS") {
        match parse_boolish(&value) {
            Some(parsed) => config.secrets.systemd_credentials = parsed,
            None => problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "SYSTEMD_CREDENTIALS",
                "must be true/false, 1/0 or yes/no",
            )),
        }
    }
}

fn parse_boolish(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn import_database(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    let managed = take_bool(reader, "PG_MANAGE_VIA_SSH", problems);
    if managed == Some(true) {
        config.database.mode = DatabaseMode::Managed;
        config.database.tls = true;
    }
    if let Some(value) = take_bool(reader, "DB_MANAGE_VIA_SSH", problems) {
        config.database.legacy_manage_via_ssh = value;
    }
    if let Some(value) = reader.raw("DB_ENGINE") {
        if !value.eq_ignore_ascii_case("postgresql") {
            problems.push(ConfigProblem::error(
                codes::DATABASE_ENGINE_UNSUPPORTED,
                "DB_ENGINE",
                "PostgreSQL 18 is the only supported runtime database",
            ));
        }
    }
    if let Some(value) = take_port(reader, "DB_PORT", problems) {
        config.database.port = value;
    }
    if let Some(value) = reader.raw("DB_NAME") {
        config.database.name = value;
    }
    if let Some(value) = reader.raw("DB_USER") {
        config.database.owner_role = value;
    }
    if let Some(value) = take_secret(reader, "DB_PASSWORD", extracted) {
        config.database.owner_password = Some(value);
    }
    if let Some(value) = reader.raw("DB_PRIVATE_IP") {
        config.database.host = Some(value);
    }
    if let Some(value) = take_secret(reader, "DATABASE_URL", extracted) {
        config.database.url = Some(value);
        let raw = reader.env.get("DATABASE_URL").cloned().unwrap_or_default();
        apply_database_url(config, &raw);
    }

    // The PostgreSQL 18 storage tier is authoritative when configured (TS `pgStorageConfigured`:
    // PG_MANAGE_VIA_SSH, a primary/replica node array, or PG_DB_PASSWORD). A stray PG_DB_NAME on an
    // external database is reported instead of silently renaming it.
    let pg_configured = managed == Some(true)
        || non_empty(reader, "PG_PRIMARY_NODE")
        || non_empty(reader, "PG_REPLICA_NODES")
        || non_empty(reader, "PG_DB_PASSWORD");
    if let Some(value) = reader.raw("PG_DB_NAME") {
        if pg_configured {
            config.database.name = value;
        } else {
            problems.push(ConfigProblem::warning(
                codes::IGNORED_ENV_KEY,
                "PG_DB_NAME",
                "has no effect until the PostgreSQL 18 storage tier is configured; DB_NAME wins",
            ));
        }
    }
    if let Some(value) = reader.raw("PG_DB_USER") {
        if pg_configured {
            config.database.owner_role = value;
        } else {
            problems.push(ConfigProblem::warning(
                codes::IGNORED_ENV_KEY,
                "PG_DB_USER",
                "has no effect until the PostgreSQL 18 storage tier is configured; DB_USER wins",
            ));
        }
    }
    if let Some(value) = take_secret(reader, "PG_DB_PASSWORD", extracted) {
        config.database.owner_password = Some(value);
    }
    if let Some(value) = reader.raw("PG_APP_USER") {
        if pg_configured {
            config.database.app_role = value;
        } else {
            problems.push(ConfigProblem::warning(
                codes::IGNORED_ENV_KEY,
                "PG_APP_USER",
                "has no effect until the PostgreSQL 18 storage tier is configured",
            ));
        }
    }
    if let Some(value) = take_secret(reader, "PG_APP_PASSWORD", extracted) {
        config.database.app_password = Some(value);
    }
    if let Some(value) = reader.raw("PG_WORKER_USER") {
        if pg_configured {
            config.database.worker_role = value;
        } else {
            problems.push(ConfigProblem::warning(
                codes::IGNORED_ENV_KEY,
                "PG_WORKER_USER",
                "has no effect until the PostgreSQL 18 storage tier is configured",
            ));
        }
    }
    if let Some(value) = take_secret(reader, "PG_WORKER_PASSWORD", extracted) {
        config.database.worker_password = Some(value);
    }
    if let Some(value) = reader.raw("PG_REPLICATION_USER") {
        if pg_configured {
            config.database.replication_role = value;
        } else {
            problems.push(ConfigProblem::warning(
                codes::IGNORED_ENV_KEY,
                "PG_REPLICATION_USER",
                "has no effect until the PostgreSQL 18 storage tier is configured",
            ));
        }
    }
    if let Some(value) = take_secret(reader, "PG_REPLICATION_PASSWORD", extracted) {
        config.database.replication_password = Some(value);
    }
    if let Some(value) = reader.raw("PG_VERSION") {
        config.database.pg_version = value;
    }
    if let Some(value) = reader.raw("PG_SSH_USER") {
        config.database.pg_ssh_user = value;
    }
    if let Some(value) = take_port(reader, "PG_SSH_PORT", problems) {
        config.database.pg_ssh_port = value;
    }
    if let Some(value) = reader.raw("PG_DATA_DIR") {
        config.database.pg_data_dir = Some(value);
    }
    if let Some(value) = reader.raw("PG_AUDIT_DATA_DIR") {
        config.database.pg_audit_data_dir = Some(value);
    }
    if let Some(value) = reader.raw("PG_IO_METHOD") {
        config.database.pg_io_method = match value.to_ascii_lowercase().as_str() {
            "worker" => PgIoMethod::Worker,
            "io_uring" => PgIoMethod::IoUring,
            "sync" => PgIoMethod::Sync,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "PG_IO_METHOD",
                    format!("'{other}' must be worker, io_uring or sync"),
                ));
                config.database.pg_io_method
            }
        };
    }
    if let Some(value) = take_u16(reader, "PG_RAM_GB", problems) {
        // One knob sizes both the resource plan and the generated `postgresql.conf`. Without the
        // storage override the provisioner falls back to its 32 GB reference profile (8 GB
        // shared_buffers) on a small box, which is unsafe.
        config.database.pg_ram_gb = Some(value);
        config.storage.postgres.ram_gb = Some(u32::from(value));
    }
    if let Some(value) = take_bool(reader, "PG_REPLICA_REBUILD", problems) {
        config.database.pg_replica_rebuild = value;
    }
    if let Some(value) = take_bool(reader, "PGBOUNCER_ENABLED", problems) {
        config.database.pgbouncer = value;
    }
    if let Some(value) = take_port(reader, "PGBOUNCER_PORT", problems) {
        config.database.pgbouncer_port = value;
    }
    if let Some(value) = take_u16(reader, "PGBOUNCER_DEFAULT_POOL_SIZE", problems) {
        config.database.pgbouncer_default_pool_size = value;
    }
    if let Some(value) = take_u32(reader, "PGBOUNCER_MAX_CLIENT_CONN", problems) {
        config.database.pgbouncer_max_client_conn = value;
    }
    if let Some(value) = take_u16(reader, "PGBOUNCER_MAX_PREPARED_STATEMENTS", problems) {
        config.database.pgbouncer_max_prepared_statements = value;
    }
    if let Some(value) = reader.raw("DATABASE_TLS_MODE") {
        match parse_database_tls_mode(&value) {
            Some(mode) => config.database.tls_mode = Some(mode),
            None => problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "DATABASE_TLS_MODE",
                format!("'{value}' must be managed, external or off"),
            )),
        }
    }
    // `DATABASE_SSL_MODE` is the current deployment key; `PG_SSL_MODE` is the legacy spelling.
    let database_sslmode = reader.raw("DATABASE_SSL_MODE");
    let pg_sslmode = reader.raw("PG_SSL_MODE");
    if let Some(value) = database_sslmode.or(pg_sslmode) {
        match parse_sslmode(&value) {
            Some(mode) => {
                config.database.sslmode = Some(mode.to_owned());
                if mode == "disable" {
                    config.database.tls = false;
                } else if config.database.tls_mode.is_none() {
                    config.database.tls = true;
                }
            }
            None => problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "DATABASE_SSL_MODE",
                format!(
                    "'{value}' must be disable, allow, prefer, require, verify-ca or verify-full"
                ),
            )),
        }
    }
    // Operator-supplied certificate material for an external TLS database. These are absolute
    // paths on the connecting hosts, never copied values.
    let mut external_tls_material = false;
    if let Some(value) = reader.raw("DATABASE_CA_CERT") {
        config.database.ca_cert = Some(value);
        external_tls_material = true;
    }
    if let Some(value) = reader.raw("DATABASE_CLIENT_CERT") {
        config.database.client_cert = Some(value);
        external_tls_material = true;
    }
    if let Some(value) = reader.raw("DATABASE_CLIENT_KEY") {
        config.database.client_key = Some(value);
        external_tls_material = true;
    }
    if external_tls_material && config.database.tls_mode != Some(DatabaseTlsMode::Off) {
        // Certificate material implies TLS; without an explicit mode the end of this function
        // selects `external` for an external database and `managed` for a pgctl-owned one.
        config.database.tls = true;
    }
    if let Some(value) = reader.raw("PG_SOURCE") {
        config.storage.postgres.source = match value.to_ascii_lowercase().as_str() {
            "pgdg" => Some(crate::storage_model::PgSource::Pgdg),
            "distro" => Some(crate::storage_model::PgSource::Distro),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "PG_SOURCE",
                    format!("'{other}' must be pgdg or distro"),
                ));
                config.storage.postgres.source
            }
        };
    }
    if let Some(value) = take_u16(reader, "PG_MAX_CONNECTIONS", problems) {
        config.storage.postgres.max_connections = Some(value);
    }
    if let Some(value) = take_u32(reader, "PG_WORK_MEM_MB", problems) {
        config.storage.postgres.work_mem_mb = Some(value);
    }
    if let Some(value) = reader.raw("PG_SYNCHRONOUS_COMMIT") {
        config.storage.postgres.synchronous_commit = match value.to_ascii_lowercase().as_str() {
            "on" => Some(SyncCommit::On),
            "off" => Some(SyncCommit::Off),
            "remote_apply" | "remote-apply" => Some(SyncCommit::RemoteApply),
            "remote_write" | "remote-write" => Some(SyncCommit::RemoteWrite),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "PG_SYNCHRONOUS_COMMIT",
                    format!("'{other}' must be on, off, remote_apply or remote_write"),
                ));
                config.storage.postgres.synchronous_commit
            }
        };
    }
    if let Some(value) = take_bool(reader, "PG_SYNC_STANDBYS", problems) {
        config.storage.postgres.sync_standbys = Some(value);
    }
    if let Some(value) = reader.raw("PG_HA_MODE") {
        config.storage.postgres.ha = match value.to_ascii_lowercase().as_str() {
            "none" => Some(HaMode::None),
            "manual_standby" | "manual-standby" => Some(HaMode::ManualStandby),
            "patroni" => Some(HaMode::Patroni),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "PG_HA_MODE",
                    format!("'{other}' must be none, manual_standby or patroni"),
                ));
                config.storage.postgres.ha
            }
        };
    }
    if let Some(value) = reader.raw("PG_TLS_MODE") {
        config.storage.postgres.tls = match value.to_ascii_lowercase().as_str() {
            "require" => Some(TlsVerify::Require),
            "verify_ca" | "verify-ca" => Some(TlsVerify::VerifyCa),
            "verify_full" | "verify-full" => Some(TlsVerify::VerifyFull),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "PG_TLS_MODE",
                    format!("'{other}' must be require, verify-ca or verify-full"),
                ));
                config.storage.postgres.tls
            }
        };
    }
    if let Some(value) = reader.raw("PG_CLIENT_CERT") {
        config.storage.postgres.client_cert = match value.to_ascii_lowercase().as_str() {
            "off" => Some(ClientCertMode::Off),
            "verify_ca" | "verify-ca" => Some(ClientCertMode::VerifyCa),
            "verify_full" | "verify-full" => Some(ClientCertMode::VerifyFull),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "PG_CLIENT_CERT",
                    format!("'{other}' must be off, verify-ca or verify-full"),
                ));
                config.storage.postgres.client_cert
            }
        };
    }
    if let Some(value) = reader.raw("PATRONI_SCOPE") {
        config.storage.patroni.scope = Some(value);
    }
    if let Some(value) = reader.raw("PATRONI_NAMESPACE") {
        config.storage.patroni.namespace = Some(value);
    }
    if let Some(value) = take_port(reader, "PATRONI_RESTAPI_PORT", problems) {
        config.storage.patroni.restapi_port = Some(value);
    }
    if let Some(value) = reader.raw("PATRONI_SUPERUSER") {
        config.storage.patroni.superuser = Some(value);
    }
    if let Some(value) = take_secret(reader, "PATRONI_SUPERUSER_PASSWORD", extracted) {
        config.storage.patroni.superuser_password = Some(value);
    }
    if let Some(value) = take_secret(reader, "PATRONI_RESTAPI_PASSWORD", extracted) {
        config.storage.patroni.restapi_password = Some(value);
    }
    if config.database.pg_io_method != PgIoMethod::Worker {
        config.storage.postgres.io_method = Some(match config.database.pg_io_method {
            PgIoMethod::Worker => IoMethod::Worker,
            PgIoMethod::IoUring => IoMethod::IoUring,
            PgIoMethod::Sync => IoMethod::Sync,
        });
    }
    if let Some(value) = reader.raw("LEADER_ELECTION_DATABASE_URL") {
        // It may carry a password; never copy it. A credential-free URL is kept literally.
        if value.contains('@') {
            extracted.push("LEADER_ELECTION_DATABASE_URL".to_owned());
            problems.push(ConfigProblem::warning(
                codes::SECRET_EXTRACTED,
                "secrets.LEADER_ELECTION_DATABASE_URL",
                "LEADER_ELECTION_DATABASE_URL contains credentials; its value was not copied",
            ));
            config.database.leader_election_url =
                Some("secret:leader_election_database_url".to_owned());
        } else {
            config.database.leader_election_url = Some(value);
        }
    }
    if config.database.mode == DatabaseMode::Managed {
        config.database.tls = true;
    }
    // Preserve the legacy boolean model: `tls = true` means the internal managed CA unless
    // `DATABASE_TLS_MODE` says otherwise. An external database that only sets `tls = true`
    // therefore keeps its historical managed behaviour.
    if config.database.tls_mode.is_none() && config.database.tls {
        config.database.tls_mode = Some(if config.database.mode.is_managed() {
            DatabaseTlsMode::Managed
        } else {
            DatabaseTlsMode::External
        });
    }
    if let Some(mode) = config.database.tls_mode {
        config.database.tls = mode != DatabaseTlsMode::Off;
    }
}

fn apply_database_url(config: &mut PgctlConfig, raw: &str) {
    let Some(rest) = raw
        .strip_prefix("postgresql://")
        .or_else(|| raw.strip_prefix("postgres://"))
    else {
        return;
    };
    let (authority, query) = match rest.split_once('?') {
        Some((authority, query)) => (authority, Some(query)),
        None => (rest, None),
    };
    let (authority, database) = match authority.split_once('/') {
        Some((authority, database)) => (authority, Some(database)),
        None => (authority, None),
    };
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()),
        None => (host_port, None),
    };
    if !host.is_empty() && host != config.database.host.as_deref().unwrap_or("") {
        config.database.host = Some(host.trim_matches(['[', ']']).to_owned());
    }
    if let Some(port) = port {
        config.database.port = port;
    }
    if let Some(database) = database.filter(|name| !name.is_empty()) {
        config.database.name = database.to_owned();
    }
    if query.is_some_and(|query| query.contains("sslmode=")) {
        config.database.tls = true;
    }
}

fn import_audit_and_log(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = take_bool(reader, "AUDIT_DB_MANAGE_VIA_SSH", problems) {
        config.audit_database.manage_via_ssh = value;
    }
    if let Some(value) = reader.raw("AUDIT_DB_NAME") {
        config.audit_database.name = value;
    }
    if let Some(value) = reader.raw("AUDIT_DB_USER") {
        config.audit_database.user = value;
    }
    if let Some(value) = take_secret(reader, "AUDIT_DB_PASSWORD", extracted) {
        config.audit_database.password = Some(value);
    }
    if let Some(value) = reader.raw("AUDIT_DB_SSH_USER") {
        config.audit_database.ssh_user = value;
    }
    if let Some(value) = take_port(reader, "AUDIT_DB_SSH_PORT", problems) {
        config.audit_database.ssh_port = value;
    }
    if let Some(value) = take_bool(reader, "LOG_DB_MANAGE_VIA_SSH", problems) {
        config.log_database.manage_via_ssh = value;
    }
    if let Some(value) = reader.raw("LOG_DB_NAME") {
        config.log_database.name = value;
    }
    if let Some(value) = reader.raw("LOG_DB_USER") {
        config.log_database.user = value;
    }
    if let Some(value) = take_secret(reader, "LOG_DB_PASSWORD", extracted) {
        config.log_database.password = Some(value);
    }
    if let Some(value) = reader.raw("LOG_DB_SSH_USER") {
        config.log_database.ssh_user = value;
    }
    if let Some(value) = take_port(reader, "LOG_DB_SSH_PORT", problems) {
        config.log_database.ssh_port = value;
    }
    if let Some(value) = take_u16(reader, "LOG_RETENTION_MONTHS", problems) {
        config.log_database.retention_months = value;
    }
}

fn import_redis(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = take_bool(reader, "REDIS_MANAGE_VIA_SSH", problems) {
        config.redis.manage_via_ssh = value;
    }
    if let Some(value) = reader.raw("REDIS_SSH_USER") {
        config.redis.ssh_user = value;
    }
    if let Some(value) = take_port(reader, "REDIS_SSH_PORT", problems) {
        config.redis.ssh_port = value;
    }
    if let Some(value) = reader.raw("REDIS_MAXMEMORY") {
        config.redis.maxmemory = value;
    }
    if let Some(value) = take_bool(reader, "REDIS_ENABLED", problems) {
        config.redis.enabled = value;
    }
    if let Some(value) = take_port(reader, "REDIS_PORT", problems) {
        config.redis.port = value;
    }
    if let Some(value) = take_bool(reader, "REDIS_TLS", problems) {
        config.redis.tls = value;
    }
    if let Some(value) = reader.raw("REDIS_ENGINE") {
        config.storage.redis.engine = match value.to_ascii_lowercase().as_str() {
            "redis" => Some(RedisEngine::Redis),
            "valkey" => Some(RedisEngine::Valkey),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "REDIS_ENGINE",
                    format!("'{other}' must be redis or valkey"),
                ));
                config.storage.redis.engine
            }
        };
    }
    if let Some(value) = take_bool(reader, "REDIS_ACL", problems) {
        config.storage.redis.acl = Some(value);
    }
    if let Some(value) = reader.raw("REDIS_HA_MODE") {
        config.storage.redis.ha = match value.to_ascii_lowercase().as_str() {
            "none" => Some(SentinelMode::None),
            "sentinel" => Some(SentinelMode::Sentinel),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "REDIS_HA_MODE",
                    format!("'{other}' must be none or sentinel"),
                ));
                config.storage.redis.ha
            }
        };
    }
    if let Some(value) = take_port(reader, "REDIS_SENTINEL_PORT", problems) {
        config.storage.redis.sentinel_port = Some(value);
    }
    if let Some(value) = take_u16(reader, "REDIS_SENTINEL_QUORUM", problems) {
        if let Ok(q) = u8::try_from(value) {
            config.storage.redis.sentinel_quorum = Some(q);
        }
    }
    if let Some(value) = reader.raw("REDIS_SENTINEL_HOSTS") {
        config.storage.redis.sentinel_hosts = Some(split_list(&value));
    }
    if let Some(value) = take_bool(reader, "REDIS_APPENDONLY", problems) {
        config.storage.redis.appendonly = Some(value);
    }
    if let Some(value) = take_secret(reader, "REDIS_PASSWORD", extracted) {
        config.redis.password = Some(value);
    }
    if let Some(value) = reader.raw("REDIS_URL") {
        if value.contains('@') {
            extracted.push("REDIS_URL".to_owned());
            problems.push(ConfigProblem::warning(
                codes::SECRET_EXTRACTED,
                "secrets.REDIS_URL",
                "REDIS_URL contains credentials; only host, port and TLS were copied",
            ));
        }
        if value.starts_with("redis://") || value.starts_with("rediss://") {
            apply_redis_url(config, &value);
        } else {
            problems.push(ConfigProblem::error(
                codes::INVALID_ENV_VALUE,
                "REDIS_URL",
                "must start with redis:// or rediss://",
            ));
        }
    }
}

fn apply_redis_url(config: &mut PgctlConfig, raw: &str) {
    let (tls, rest) = if let Some(rest) = raw.strip_prefix("rediss://") {
        (true, rest)
    } else if let Some(rest) = raw.strip_prefix("redis://") {
        (false, rest)
    } else {
        return;
    };
    config.redis.enabled = true;
    config.redis.tls = tls;
    let authority = rest.split('/').next().unwrap_or(rest);
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()),
        None => (host_port, None),
    };
    if !host.is_empty() {
        config.redis.host = Some(host.to_owned());
    }
    if let Some(port) = port {
        config.redis.port = port;
    }
}

fn import_backup(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = take_bool(reader, "BACKUP_ENABLED", problems) {
        config.services.backup.enabled = value;
    }
    if let Some(value) = reader.raw("BACKUP_SSH_USER") {
        config.backup.ssh_user = value;
    }
    if let Some(value) = take_port(reader, "BACKUP_SSH_PORT", problems) {
        config.backup.ssh_port = value;
    }
    if let Some(value) = reader.raw("BACKUP_ENGINE_MODE") {
        config.backup.engine = match value.to_ascii_lowercase().as_str() {
            "pg-native" => BackupEngine::PgNative,
            "wal-g" => BackupEngine::WalG,
            "barman" => BackupEngine::Barman,
            // `auto` resolves to pg-native (ADR-0004 / resolveBackupEngineMode).
            "auto" => BackupEngine::PgNative,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "BACKUP_ENGINE_MODE",
                    format!("'{other}' must be pg-native, wal-g, barman or auto"),
                ));
                config.backup.engine
            }
        };
    }
    if let Some(value) = reader.raw("BACKUP_LOCAL_REPO_DIR") {
        config.backup.local_repo = value;
    }
    if let Some(value) = reader.raw("BACKUP_PRIMARY_S3_ENDPOINT") {
        config.backup.endpoint = Some(value);
    }
    if let Some(value) = reader.raw("BACKUP_PRIMARY_S3_BUCKET") {
        config.backup.bucket = Some(value);
    }
    if let Some(value) = reader.raw("BACKUP_S3_MODE") {
        config.backup.s3_mode = match value.to_ascii_lowercase().as_str() {
            "auto" => S3Mode::Auto,
            "external" => S3Mode::External,
            "managed-minio" => S3Mode::ManagedMinio,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "BACKUP_S3_MODE",
                    format!("'{other}' must be auto, external or managed-minio"),
                ));
                config.backup.s3_mode
            }
        };
    }
    if let Some(value) = take_bool(reader, "BACKUP_ALLOW_INSECURE_HTTP", problems) {
        config.backup.allow_insecure_http = value;
    }
    if let Some(value) = take_bool(reader, "BACKUP_S3_ALLOW_INSECURE_HTTP", problems) {
        config.backup.s3_allow_insecure_http = value;
    }
    if let Some(value) = reader.raw("BACKUP_ALLOWED_CLIENT_CNS") {
        config.backup.allowed_client_cns = split_list(&value);
    }
    if let Some(value) = reader.raw("BACKUP_WAL_CLIENT_CNS") {
        config.backup.wal_client_cns = split_list(&value);
    }
    if let Some(value) = take_secret(reader, "BACKUP_PRIMARY_S3_ACCESS_KEY", extracted) {
        config.backup.access_key = Some(value);
    }
    if let Some(value) = take_secret(reader, "BACKUP_PRIMARY_S3_SECRET_KEY", extracted) {
        config.backup.secret_key = Some(value);
    }
    if let Some(value) = take_secret(reader, "BACKUP_ENCRYPTION_KEY_HEX", extracted) {
        config.backup.encryption_key = Some(value);
    }
    if let Some(value) = reader.raw("BACKUP_COMPRESSION") {
        config.backup.compression = match value.to_ascii_lowercase().as_str() {
            "zstd" => BackupCompression::Zstd,
            "lz4" => BackupCompression::Lz4,
            "lzma" => BackupCompression::Lzma,
            "brotli" => BackupCompression::Brotli,
            "none" => BackupCompression::Uncompressed,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "BACKUP_COMPRESSION",
                    format!("'{other}' must be zstd, lz4, lzma, brotli or none"),
                ));
                config.backup.compression
            }
        };
    }
    if let Some(value) = take_u32(reader, "BACKUP_DAEMON_TIMEOUT_MS", problems) {
        config.backup.daemon_timeout_ms = value;
    }
    if let Some(value) = reader.raw("BACKUP_MINIO_DATA_DIR") {
        config.backup.minio.data_dir = value;
    }
    if let Some(value) = take_port(reader, "BACKUP_MINIO_CONSOLE_PORT", problems) {
        config.backup.minio.console_port = value;
    }
    if let Some(value) = reader.raw("BACKUP_MINIO_BINARY_URL") {
        config.backup.minio.binary_url = value;
    }
    if let Some(value) = reader.raw("BACKUP_MINIO_VERSION") {
        config.backup.minio.version = value;
    }
    if let Some(value) = reader.raw("BACKUP_CORE_S3_PREFIX") {
        config.backup.core_s3_prefix = value;
    }
    if let Some(value) = reader.raw("BACKUP_AUDIT_S3_PREFIX") {
        config.backup.audit_s3_prefix = value;
    }
    if let Some(value) = reader.raw("BACKUP_SECONDARY_SSH_TARGET") {
        config.backup.secondary_ssh_target = value;
    }
    if let Some(value) = take_bool(reader, "BACKUP_SECONDARY_MIRROR_DELETE", problems) {
        config.backup.secondary_mirror_delete = value;
    }
    if let Some(value) = take_u32(reader, "BACKUP_ALERT_LAG_SECONDS", problems) {
        config.backup.alert_lag_seconds = value;
    }
    if let Some(value) = take_bool(reader, "BACKUP_SCHEDULER_ENABLED", problems) {
        config.backup.scheduler_enabled = value;
    }
    if let Some(value) = take_u32(reader, "BACKUP_SCHEDULER_TICK_MS", problems) {
        config.backup.scheduler_tick_ms = value;
    }
    if let Some(value) = reader.raw("BACKUP_DAEMON_BIND_HOST") {
        config.backup.daemon_bind_host = value;
    }
    if let Some(value) = reader.raw("BACKUP_DAEMON_CERT_DIR") {
        config.backup.daemon_cert_dir = value;
    }
    if let Some(value) = reader.raw("BACKUP_CATALOG_PATH") {
        config.backup.catalog_path = value;
    }
    if let Some(value) = reader.raw("BACKUP_PGPASSFILE") {
        config.backup.pgpassfile = value;
    }
    if let Some(value) = reader.raw("BACKUP_SCRATCH_DIR") {
        config.backup.scratch_dir = value;
    }
    if let Some(value) = reader.raw("BACKUP_SCRATCH_AUDIT_DIR") {
        config.backup.scratch_audit_dir = Some(value);
    }
    if let Some(value) = take_port(reader, "BACKUP_SCRATCH_PORT", problems) {
        config.backup.scratch_port = value;
    }
    if let Some(value) = take_port(reader, "BACKUP_SCRATCH_AUDIT_PORT", problems) {
        config.backup.scratch_audit_port = value;
    }
    if let Some(value) = take_u32(reader, "BACKUP_COMMAND_TIMEOUT_MS", problems) {
        config.backup.command_timeout_ms = value;
    }
    if let Some(value) = reader.raw("BACKUP_WALG_BIN") {
        config.backup.walg_bin = value;
    }
    if let Some(value) = reader.raw("BACKUP_WALG_VERSION") {
        config.backup.walg_version = value;
    }
    if let Some(value) = reader.raw("BACKUP_WALG_ASSET") {
        config.backup.walg_asset = value;
    }
    if let Some(value) = reader.raw("BACKUP_WALG_SHA256") {
        config.backup.walg_sha256 = Some(value);
    }
    if let Some(value) = reader.raw("BACKUP_BARMAN_BIN") {
        config.backup.barman_bin = value;
    }
    if let Some(value) = reader.raw("BACKUP_BARMAN_CLOUD_BIN") {
        config.backup.barman_cloud_bin = value;
    }
    if let Some(value) = reader.raw("BACKUP_BARMAN_VERSION") {
        config.backup.barman_version = value;
    }
    if let Some(value) = reader.raw("BARMAN_AUDIT_SERVER") {
        config.backup.barman_audit_server = value;
    }
    if let Some(value) = reader.raw("BACKUP_REDIS_CLI_BIN") {
        config.backup.redis_cli_bin = value;
    }
    if let Some(value) = reader.raw("BACKUP_FULL_CRON") {
        config.backup.schedule.full = value;
    }
    if let Some(value) = reader.raw("BACKUP_DELTA_CRON") {
        config.backup.schedule.incremental = value;
    }
    if let Some(value) = reader.raw("BACKUP_DRILL_CRON") {
        config.backup.schedule.drill = value;
    }
    if let Some(value) = take_u32(reader, "BACKUP_RETENTION_FULL_COUNT", problems) {
        config.backup.retention.full_count = value;
    }
    if let Some(value) = take_u32(reader, "BACKUP_RETENTION_WAL_DAYS", problems) {
        config.backup.retention.wal_days = value;
    }
    if let Some(value) = take_port(reader, "BACKUP_DAEMON_PORT", problems) {
        config.services.backup.port = value;
    }
}

fn import_object_storage(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = take_bool(reader, "OBJECT_STORAGE_ENABLED", problems) {
        config.services.object_storage.enabled = value;
    }
    if let Some(value) = take_bool(reader, "OBJECT_STORAGE_MANAGE_VIA_SSH", problems) {
        config.object_storage.manage_via_ssh = value;
        if value {
            config.services.object_storage.enabled = true;
        }
    }
    if let Some(value) = reader.raw("OBJECT_STORAGE_SSH_USER") {
        config.object_storage.ssh_user = value;
    }
    if let Some(value) = take_port(reader, "OBJECT_STORAGE_SSH_PORT", problems) {
        config.object_storage.ssh_port = value;
    }
    if let Some(value) = take_port(reader, "OBJECT_STORAGE_DAEMON_PORT", problems) {
        config.services.object_storage.port = value;
    }
    if let Some(value) = reader.raw("OBJECT_STORAGE_ROOT_DIR") {
        config.object_storage.root = value;
    }
    if let Some(value) = reader.raw("OBJECT_STORAGE_DAEMON_BIND_HOST") {
        config.object_storage.bind = value;
    }
    if let Some(value) = take_secret(reader, "OBJECT_STORAGE_KEK_KEYRING", extracted) {
        config.object_storage.kek = Some(value);
    }
    if let Some(value) = take_secret(reader, "OBJECT_STORAGE_LIVE_KEK_KEYRING", extracted) {
        config.object_storage.live_kek = Some(value);
    }
    if let Some(value) = take_secret(reader, "OBJECT_STORAGE_SANDBOX_KEK_KEYRING", extracted) {
        config.object_storage.sandbox_kek = Some(value);
    }
    if let Some(value) = take_u32(reader, "OBJECT_STORAGE_ACTIVE_KEK_VERSION", problems) {
        config.object_storage.active_kek_version = value;
    }
    if let Some(value) = take_bool(reader, "OBJECT_STORAGE_ALLOW_INSECURE_HTTP", problems) {
        config.object_storage.allow_insecure_http = value;
    }
    if let Some(value) = reader.raw("OBJECT_STORAGE_ALLOWED_CLIENT_CNS") {
        config.object_storage.allowed_client_cns = split_list(&value);
    }
    if let Some(value) = take_u32(reader, "OBJECT_STORAGE_TRASH_RETENTION_DAYS", problems) {
        config.object_storage.trash_retention_days = value;
    }
    if let Some(value) = take_u32(reader, "OBJECT_STORAGE_GC_GRACE_HOURS", problems) {
        config.object_storage.gc_grace_hours = value;
    }
    if let Some(value) = reader.raw("OBJECT_STORAGE_DAEMON_CERT_DIR") {
        config.object_storage.daemon_cert_dir = value;
    }
    if let Some(value) = take_u32(reader, "OBJECT_STORAGE_DAEMON_TIMEOUT_MS", problems) {
        config.object_storage.daemon_timeout_ms = value;
    }
}

fn import_services(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = take_port(reader, "CORE_PORT", problems) {
        config.services.core.port = value;
    }
    if let Some(value) = take_port(reader, "SANDBOX_CORE_PORT", problems) {
        config.services.core.sandbox_port = value;
    }
    if let Some(value) = take_port(reader, "ADMIN_BACK_PORT", problems) {
        config.services.edges.admin.port = value;
    }
    if let Some(value) = take_port(reader, "ADMIN_NGINX_LAN_PORT", problems) {
        config.services.edges.admin.nginx_port = value;
    }
    if let Some(value) = take_bool(reader, "ADMIN_SSL", problems) {
        config.services.edges.admin.ssl = value;
    }
    if let Some(value) = take_bool(reader, "ADMIN_EXPOSE_PUBLIC", problems) {
        config.services.edges.admin.expose_public = value;
    }
    if let Some(value) = take_bool(reader, "ADMIN_ACKNOWLEDGE_PUBLIC_RISK", problems) {
        config.services.edges.admin.acknowledge_public_risk = value;
    }
    if let Some(value) = reader.raw("ADMIN_PUBLIC_HOST") {
        config.services.edges.admin.public_host = Some(value);
    }
    // A publicly exposed admin portal is a TLS identity like merchant/checkout: its host joins
    // `tls.certbot_domains` so the certificate can be issued (`ADMIN_PUBLIC_HOST`).
    if config.services.edges.admin.expose_public {
        if let Some(host) = config.services.edges.admin.public_host.clone() {
            if is_fqdn(&host)
                && !config
                    .tls
                    .certbot_domains
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&host))
            {
                config.tls.certbot_domains.push(host);
            }
        }
    }
    if let Some(value) = reader.raw("ADMIN_REMOTE_DIR") {
        config.services.edges.admin.remote_dir = value;
    }
    if let Some(value) = take_bool(reader, "ADMIN_SHOW_CHECKLISTS", problems) {
        config.services.edges.admin.show_checklists = Some(value);
    }
    if let Some(value) = take_bool(reader, "ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST", problems) {
        config.services.edges.admin.show_snapshot_export_checklist = value;
    }
    if let Some(value) = take_bool(reader, "ADMIN_SHOW_HELP_PANELS", problems) {
        config.services.edges.admin.show_help_panels = value;
    }
    if let Some(value) = take_port(reader, "MERCHANT_BACK_PORT", problems) {
        config.services.edges.merchant.port = value;
    }
    if let Some(value) = take_port(reader, "MERCHANT_HTTP_PORT", problems) {
        config.services.edges.merchant.http_port = value;
    }
    if let Some(value) = take_port(reader, "MERCHANT_HTTPS_PORT", problems) {
        config.services.edges.merchant.nginx_port = value;
    }
    if let Some(value) = take_bool(reader, "MERCHANT_LAN_SSL", problems) {
        config.services.edges.merchant.lan_ssl = value;
    }
    if let Some(value) = reader.raw("MERCHANT_REMOTE_DIR") {
        config.services.edges.merchant.remote_dir = value;
    }
    if let Some(value) = take_port(reader, "MERCHANT_LAN_PORT", problems) {
        config.services.edges.merchant.lan_port = if value == 0 { None } else { Some(value) };
    }
    if let Some(value) = take_port(reader, "CHECKOUT_BACK_PORT", problems) {
        config.services.edges.checkout.port = value;
    }
    if let Some(value) = take_port(reader, "CHECKOUT_HTTP_PORT", problems) {
        config.services.edges.checkout.http_port = value;
    }
    if let Some(value) = take_port(reader, "CHECKOUT_HTTPS_PORT", problems) {
        config.services.edges.checkout.nginx_port = value;
    }
    if let Some(value) = take_bool(reader, "CHECKOUT_LAN_SSL", problems) {
        config.services.edges.checkout.lan_ssl = value;
    }
    if let Some(value) = reader.raw("CHECKOUT_REMOTE_DIR") {
        config.services.edges.checkout.remote_dir = value;
    }
    if let Some(value) = take_port(reader, "CHECKOUT_LAN_PORT", problems) {
        config.services.edges.checkout.lan_port = if value == 0 { None } else { Some(value) };
    }
    if let Some(value) = take_u32(reader, "PAY_RATE_LIMIT_MAX", problems) {
        config.services.edges.checkout.pay_rate_limit_max = value;
    }
    if let Some(value) = take_bool(reader, "FAKE_RAILS_ENABLED", problems) {
        config.services.fake_rails.enabled = value;
    }
    if let Some(value) = take_port(reader, "FAKE_RAILS_BACK_PORT", problems) {
        config.services.fake_rails.port = value;
    }
    if let Some(value) = take_port(reader, "FAKE_RAILS_NGINX_PORT", problems) {
        config.services.fake_rails.nginx_port = value;
    }
    if let Some(value) = take_bool(reader, "FAKE_RAILS_ALLOW_IN_PRODUCTION", problems) {
        config.services.fake_rails.allow_in_production = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_DOMAIN") {
        config.services.fake_rails.public_host = Some(value);
    }
    if let Some(value) = reader.raw("FAKE_RAILS_REMOTE_DIR") {
        config.services.fake_rails.remote_dir = value;
    }
    if let Some(value) = take_bool(reader, "FAKE_RAILS_SSL", problems) {
        config.services.fake_rails.ssl = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_SSL_MODE") {
        config.services.fake_rails.ssl_mode = match value.to_ascii_lowercase().as_str() {
            "certbot" => TlsMode::Certbot,
            "custom" => TlsMode::Custom,
            "self_signed" | "self-signed" => TlsMode::SelfSigned,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "FAKE_RAILS_SSL_MODE",
                    format!("'{other}' must be certbot, custom or self_signed"),
                ));
                config.services.fake_rails.ssl_mode
            }
        };
    }
    if let Some(value) = reader.raw("FAKE_RAILS_PUBLIC_BASE_URL") {
        config.services.fake_rails.public_base_url = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_ALLOWED_CIDRS") {
        config.services.fake_rails.allowed_cidrs = split_list(&value);
    }
    if let Some(value) = reader.raw("FAKE_RAILS_ALLOWED_HOSTS") {
        config.services.fake_rails.allowed_hosts = split_list(&value);
    }
    if let Some(value) = reader.raw("FAKE_RAILS_ADMIN_USER") {
        config.services.fake_rails.admin_user = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_ADMIN_PASSWORD", extracted) {
        config.services.fake_rails.admin_password = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_JWT_SECRET", extracted) {
        config.services.fake_rails.jwt_secret = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_SEEDER_TOKEN", extracted) {
        config.services.fake_rails.seeder_token = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_CONTROL_TOKEN", extracted) {
        config.services.fake_rails.control_token = Some(value);
    }
    if let Some(value) = reader.raw("FAKE_RAILS_SSH_HOST") {
        config.services.fake_rails.ssh_host = Some(value);
    }
    if let Some(value) = take_port(reader, "FAKE_RAILS_SSH_PORT", problems) {
        config.services.fake_rails.ssh_port = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_SSH_USER") {
        config.services.fake_rails.ssh_user = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_PRIVATE_IP") {
        config.services.fake_rails.private_ip = Some(value);
    }
    if let Some(value) = reader.raw("FAKE_RAILS_STORE") {
        config.services.fake_rails.store_mode = match value.trim().to_ascii_lowercase().as_str() {
            "postgres" | "postgresql" => crate::model::FakeRailsStoreMode::Postgres,
            "sqlite" => crate::model::FakeRailsStoreMode::Sqlite,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "FAKE_RAILS_STORE",
                    format!("'{other}' must be postgres or sqlite"),
                ));
                config.services.fake_rails.store_mode
            }
        };
    }
    if let Some(value) = reader.raw("FAKE_RAILS_DB_NAME") {
        config.services.fake_rails.database_name = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_DB_USER") {
        config.services.fake_rails.database_user = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_DB_HOST") {
        config.services.fake_rails.database_host = Some(value);
    }
    if let Some(value) = take_port(reader, "FAKE_RAILS_DB_PORT", problems) {
        config.services.fake_rails.database_port = Some(value);
    }
    if let Some(value) = take_u16(reader, "FAKE_RAILS_DB_POOL_SIZE", problems) {
        config.services.fake_rails.database_pool_size = value;
    }
    if let Some(value) = take_bool(reader, "FAKE_RAILS_REQUIRE_PROVIDER_AUTH", problems) {
        config.services.fake_rails.require_provider_auth = value;
    }
    if let Some(value) = reader.raw("FAKE_RAILS_SSL_CERT_PATH") {
        config.services.fake_rails.ssl_cert_path = Some(value);
    }
    if let Some(value) = reader.raw("FAKE_RAILS_SSL_KEY_PATH") {
        config.services.fake_rails.ssl_key_path = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_DATABASE_URL", extracted) {
        config.services.fake_rails.database_url = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_DB_PASSWORD", extracted) {
        config.services.fake_rails.database_password = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_PROVIDER_API_KEY", extracted) {
        config.services.fake_rails.provider_api_key = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_PROVIDER_API_SECRET", extracted) {
        config.services.fake_rails.provider_api_secret = Some(value);
    }
    if let Some(value) = take_secret(reader, "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY", extracted) {
        config.services.fake_rails.webhook_rsa_private_key = Some(value);
    }
    // The TypeScript services are retired (tags `ts-deploy-final` / `ts-backend-final`), so an
    // imported document always plans the Rust implementation. `impl = "ts"` remains parseable for
    // historical documents but is never produced by the importer.
    config.services.core.implementation = ImplKind::Rs;
    config.services.edges.implementation = ImplKind::Rs;
    config.services.fake_rails.implementation = ImplKind::Rs;
    config.services.backup.implementation = ImplKind::Rs;
    config.services.object_storage.implementation = ImplKind::Rs;
    if let Some(value) = reader.raw("CLAMAV_MODE") {
        config.storage.clamav.mode = match value.to_ascii_lowercase().as_str() {
            "managed" => Some(ClamavMode::Managed),
            "external" => Some(ClamavMode::External),
            "disabled" => Some(ClamavMode::Disabled),
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "CLAMAV_MODE",
                    format!("'{other}' must be managed, external or disabled"),
                ));
                config.storage.clamav.mode
            }
        };
    }
    if let Some(value) = take_u32(reader, "CLAMAV_MAX_THREADS", problems) {
        config.storage.clamav.max_threads = Some(value);
    }
    if let Some(value) = take_u32(reader, "CLAMAV_MIN_MEMORY_MB", problems) {
        config.storage.clamav.min_memory_mb = Some(value);
    }
}

fn import_observability(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = take_bool(reader, "OBSERVABILITY_ENABLED", problems) {
        config.observability.enabled = value;
    }
    if let Some(value) = reader.raw("OBSERVABILITY_HOST") {
        config.observability.host = Some(value);
    }
    if let Some(value) = reader.raw("GRAFANA_ADMIN_USER") {
        config.observability.grafana.admin_user = value;
    }
    if let Some(value) = take_secret(reader, "GRAFANA_ADMIN_PASSWORD", extracted) {
        config.observability.grafana.admin_password = Some(value);
    }
    if let Some(value) = take_port(reader, "PROMETHEUS_PORT", problems) {
        config.observability.prometheus.port = value;
    }
    if let Some(value) = take_port(reader, "ALERTMANAGER_PORT", problems) {
        config.observability.alertmanager.port = value;
    }
    if let Some(value) = take_port(reader, "GRAFANA_PORT", problems) {
        config.observability.grafana.port = value;
    }
    if let Some(value) = take_secret(reader, "POSTGRES_EXPORTER_DATA_SOURCE", extracted) {
        config.observability.postgres_exporter.data_source = Some(value);
    }
}

fn import_auxiliary(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    if let Some(value) = reader.raw("ADMIN_BOOTSTRAP_EMAIL") {
        config.admin_bootstrap.email = Some(value);
    }
    if let Some(value) = take_secret(reader, "ADMIN_BOOTSTRAP_PASSWORD", extracted) {
        config.admin_bootstrap.password = Some(value);
    }
    if let Some(value) = reader.raw("ADMIN_BOOTSTRAP_FULL_NAME") {
        config.admin_bootstrap.full_name = Some(value);
    }
    if let Some(value) = take_bool(reader, "ADMIN_CREATE_DEV_USERS", problems) {
        config.admin_bootstrap.create_dev_users = value;
    }
    if let Some(value) = take_secret(reader, "DEV_PASSWORD", extracted) {
        config.admin_bootstrap.dev_password = Some(value);
    }
    if let Some(value) = reader.raw("DEV_ADMIN_EMAIL") {
        config.admin_bootstrap.dev_admin_email = Some(value);
    }
    if let Some(value) = reader.raw("DEV_CHECKER_EMAIL") {
        config.admin_bootstrap.dev_checker_email = Some(value);
    }
    if let Some(value) = reader.raw("DEV_MERCHANT_EMAIL") {
        config.admin_bootstrap.dev_merchant_email = Some(value);
    }
    if let Some(value) = take_bool(reader, "DEV_MERCHANT_UNSCOPED", problems) {
        config.admin_bootstrap.dev_merchant_unscoped = value;
    }
    if let Some(value) = reader.raw("DEV_EXTRA_ADMIN_EMAILS") {
        config.admin_bootstrap.dev_extra_admins = split_list(&value);
    }
    if let Some(value) = reader.raw("UAT_STUDIO_BASIC_AUTH_USER") {
        config.uat_studio.basic_auth_user = Some(value);
    }
    if let Some(value) = take_secret(reader, "UAT_STUDIO_BASIC_AUTH_PASSWORD", extracted) {
        config.uat_studio.basic_auth_password = Some(value);
    }
    if let Some(value) = take_secret(reader, "UAT_DATA_LAB_PASSWORD", extracted) {
        config.uat_studio.data_lab_password = Some(value);
    }
    if let Some(value) = take_secret(reader, "UAT_OPERATOR_PASSWORD", extracted) {
        config.uat_studio.operator_password = Some(value);
    }
    if let Some(value) = take_secret(reader, "UAT_VERIFIER_PASSWORD", extracted) {
        config.uat_studio.verifier_password = Some(value);
    }
    if let Some(value) = take_secret(reader, "UAT_CASE_B_OWNER_PASSWORD", extracted) {
        config.uat_studio.case_b_owner_password = Some(value);
    }
    if let Some(value) = reader.raw("UAT_LAB_MERCHANT_ID") {
        config.uat_studio.lab_merchant_id = value.trim().to_owned();
    }
    if let Some(value) = reader.raw("UAT_ALLOWED_HOSTS") {
        config.uat_studio.allowed_hosts = split_list(&value);
    }
    if let Some(value) = reader.raw("UAT_PUBLIC_ORIGIN") {
        config.uat_studio.public_origin = Some(value);
    }
    if let Some(value) = reader.raw("UAT_DATA_LAB_EMAIL") {
        config.uat_studio.data_lab_email = value;
    }
    if let Some(value) = reader.raw("UAT_OPERATOR_EMAIL") {
        config.uat_studio.operator_email = value;
    }
    if let Some(value) = reader.raw("UAT_VERIFIER_EMAIL") {
        config.uat_studio.verifier_email = value;
    }
    if let Some(value) = reader.raw("UAT_CASE_B_OWNER_EMAIL") {
        config.uat_studio.case_b_owner_email = value;
    }
    if let Some(value) = reader.raw("UAT_ADMIN_API") {
        config.uat_studio.admin_api_url = value;
    }
    if let Some(value) = reader.raw("UAT_MERCHANT_API") {
        config.uat_studio.merchant_api_url = value;
    }
    if let Some(value) = reader.raw("UAT_CHECKOUT_API") {
        config.uat_studio.checkout_api_url = value;
    }
    if let Some(value) = reader.raw("UAT_PUBLIC_CHECKOUT_URL") {
        config.uat_studio.public_checkout_url = value;
    }
    if let Some(value) = reader.raw("UAT_ADMIN_PORTAL_URL") {
        config.uat_studio.admin_portal_url = value;
    }
    if let Some(value) = reader.raw("UAT_MERCHANT_PORTAL_URL") {
        config.uat_studio.merchant_portal_url = value;
    }
    if let Some(value) = reader.raw("UAT_CHECKOUT_PORTAL_URL") {
        config.uat_studio.checkout_portal_url = value;
    }
    if let Some(value) = reader.raw("UAT_FAKE_RAILS_PORTAL_URL") {
        config.uat_studio.fake_rails_portal_url = value;
    }
    if let Some(value) = reader.raw("UAT_STUDIO_TRACKS") {
        config.uat_studio.tracks = split_list(&value);
    }
    if let Some(value) = take_bool(reader, "UAT_STUDIO_ENABLED", problems) {
        config.uat_studio.enabled = value;
    }
    if let Some(value) = take_port(reader, "UAT_STUDIO_PORT", problems) {
        config.uat_studio.port = value;
    }
    if let Some(value) = take_port(reader, "UAT_STUDIO_NGINX_PORT", problems) {
        config.uat_studio.nginx_port = value;
    }
    if let Some(value) = reader.raw("UAT_STUDIO_DOMAIN") {
        config.uat_studio.domain = Some(value);
    }
    if let Some(value) = take_bool(reader, "UAT_STUDIO_SSL", problems) {
        config.uat_studio.ssl = value;
    }
    if let Some(value) = take_bool(reader, "LOCAL_MAIL_SINK_ENABLED", problems) {
        config.mail_sink.enabled = value;
    }
    if let Some(value) = take_port(reader, "LOCAL_MAIL_SINK_SMTP_PORT", problems) {
        config.mail_sink.smtp_port = value;
    }
    if let Some(value) = take_port(reader, "LOCAL_MAIL_SINK_HTTP_PORT", problems) {
        config.mail_sink.http_port = value;
    }
}

fn import_sandbox_and_seed(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
) {
    if let Some(value) = take_bool(reader, "SANDBOX_ENABLED", problems) {
        config.sandbox.enabled = value;
    }
    if let Some(value) = take_bool(reader, "SANDBOX_AUTO_SYNC_ON_DEPLOY", problems) {
        config.sandbox.auto_sync_on_deploy = value;
    }
    if let Some(value) = reader.raw("SANDBOX_DB_NAME") {
        config.sandbox.db_name = value;
    }
    if let Some(value) = reader.raw("SANDBOX_REMOTE_DIR") {
        config.sandbox.remote_dir = value;
    }
    if let Some(value) = reader.raw("SANDBOX_NODE") {
        match parse_node_list(&value) {
            Ok(mut nodes) if nodes.len() == 1 => {
                if let Some(node) = nodes.pop() {
                    config.sandbox.host = Some(node.private_ip);
                }
            }
            Ok(_) => problems.push(ConfigProblem::error(
                codes::INVALID_NODE_LIST,
                "SANDBOX_NODE",
                "must describe exactly one node",
            )),
            Err(message) => problems.push(ConfigProblem::error(
                codes::INVALID_NODE_LIST,
                "SANDBOX_NODE",
                message,
            )),
        }
    }
    if let Some(value) = take_bool(reader, "RUN_PRISMA_SEED", problems) {
        config.seed.run_base = value;
    }
    if let Some(value) = take_bool(reader, "RUN_SYNTHETIC_HISTORY_SEED", problems) {
        config.seed.run_synthetic = value;
    }
    if let Some(value) = take_bool(reader, "SEED_TESTING_LIVE_EMULATORS", problems) {
        config.seed.testing_live_emulators = value;
    }
    if let Some(value) = take_bool(reader, "SEED_FAKE_RAILS_BLUEPRINTS", problems) {
        config.seed.fake_rails_blueprints = value;
    }
    if let Some(value) = take_bool(reader, "SYNTHETIC_SEED_FINALIZE_EXISTING", problems) {
        config.seed.finalize_existing = value;
    }
    if let Some(value) = reader.raw("SYNTHETIC_SEED_KEY") {
        config.seed.key = value;
    }
    if let Some(value) = reader.raw("SYNTHETIC_YEARS_SPAN") {
        config.seed.years_span = value;
    }
    if let Some(value) = reader.raw("SYNTHETIC_SEED_PROFILE") {
        config.seed.profile = match value.to_ascii_uppercase().as_str() {
            "COMPACT" => SeedProfile::Compact,
            "STANDARD" => SeedProfile::Standard,
            "STRESS" => SeedProfile::Stress,
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "SYNTHETIC_SEED_PROFILE",
                    format!("'{other}' must be COMPACT, STANDARD or STRESS"),
                ));
                config.seed.profile
            }
        };
    }
}

fn extract_gdrive_folder_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(after) = trimmed.split("/folders/").nth(1) {
        return after
            .split(['?', '/', '#'])
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
    }
    trimmed.to_owned()
}

fn import_state_backup(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    for api_key_name in ["GOOGLE_DRIVE_API_KEY", "DEPLOY_STATE_GDRIVE_API_KEY"] {
        if let Some(val) = reader.raw(api_key_name) {
            if !val.trim().is_empty() {
                extracted.push(api_key_name.to_owned());
                problems.push(ConfigProblem::error(
                    codes::STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED,
                    format!("state_backup.gdrive.{api_key_name}"),
                    "Google Drive API v3 does not allow private file uploads with a public API key (AIza...). Configure OAuth 2.0 via 'pgctl state gdrive-auth --env <path>' (personal Google Drive) or set DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH (Service Account + Shared Drive).",
                ));
            }
        }
    }
    if let Some(value) = take_bool(reader, "DEPLOY_STATE_BACKUP_ENABLED", problems) {
        config.state_backup.enabled = value;
    }
    if let Some(value) = reader.raw("DEPLOY_STATE_BACKUP_LOCAL_DIR") {
        config.state_backup.local_dir = Some(value);
    }
    if let Some(value) = take_u32(
        reader,
        "DEPLOY_STATE_BACKUP_LOCAL_RETENTION_COUNT",
        problems,
    ) {
        config.state_backup.local_retention_count = value;
    }
    if let Some(reference) = take_secret(reader, "DEPLOY_STATE_BACKUP_PASSPHRASE", extracted) {
        config.state_backup.passphrase = Some(reference);
    }
    if let Some(value) = take_bool(reader, "DEPLOY_STATE_REQUIRE_SERVER_DRILL", problems) {
        config.state_backup.require_server_drill_on_update = value;
    }
    if let Some(value) = take_u32(reader, "DEPLOY_STATE_FAST_REUSE_MAX_AGE_HOURS", problems) {
        config.state_backup.fast_reuse_max_age_hours = value;
    }
    if let Some(value) = reader.raw("DEPLOY_STATE_GDRIVE_AUTH_MODE") {
        config.state_backup.gdrive.auth_mode = match value.to_ascii_lowercase().as_str() {
            "auto" => crate::model::GdriveAuthMode::Auto,
            "service-account" | "service_account" | "sa" => {
                crate::model::GdriveAuthMode::ServiceAccount
            }
            "oauth-refresh-token" | "oauth_refresh_token" | "oauth" | "oauth2" => {
                crate::model::GdriveAuthMode::OauthRefreshToken
            }
            other => {
                problems.push(ConfigProblem::error(
                    codes::INVALID_ENV_VALUE,
                    "DEPLOY_STATE_GDRIVE_AUTH_MODE",
                    format!("'{other}' must be auto, service-account, or oauth-refresh-token"),
                ));
                config.state_backup.gdrive.auth_mode
            }
        };
    }
    if let Some(value) = reader.raw("DEPLOY_STATE_GDRIVE_FOLDER_ID") {
        config.state_backup.gdrive.folder_id = Some(extract_gdrive_folder_id(&value));
    }
    if let Some(value) = take_u32(reader, "DEPLOY_STATE_GDRIVE_RETENTION_COUNT", problems) {
        config.state_backup.gdrive.retention_count = value;
    }
    if let Some(value) = reader.raw("DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH") {
        config.state_backup.gdrive.service_account_json_path = Some(value);
    }
    if let Some(reference) = take_secret(
        reader,
        "DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON",
        extracted,
    ) {
        config.state_backup.gdrive.service_account_json = Some(reference);
    }
    if let Some(value) = reader.raw("DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID") {
        config.state_backup.gdrive.oauth_client_id = Some(value);
    }
    if let Some(reference) =
        take_secret(reader, "DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET", extracted)
    {
        config.state_backup.gdrive.oauth_client_secret = Some(reference);
    }
    if let Some(reference) =
        take_secret(reader, "DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN", extracted)
    {
        config.state_backup.gdrive.oauth_refresh_token = Some(reference);
    }
    if let Some(value) = reader.raw("DEPLOY_STATE_GDRIVE_ENDPOINT_OVERRIDE") {
        config.state_backup.gdrive.endpoint_override = Some(value);
    }
}

fn import_hosts(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
    extracted: &mut Vec<String>,
) {
    // Global SSH defaults + tier SSH users (`DEPLOY_SSH_*` acts as fleet fallback).
    let global_user = reader.raw("DEPLOY_SSH_USER");
    let global_port = take_port(reader, "DEPLOY_SSH_PORT", problems);
    let default_user = global_user.as_deref().unwrap_or("ubuntu");

    let core_user = reader
        .peek("CORE_SSH_USER")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(default_user)
        .to_owned();
    let admin_user = reader
        .peek("ADMIN_SSH_USER")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(&core_user)
        .to_owned();
    let merchant_user = reader
        .peek("MERCHANT_SSH_USER")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(&core_user)
        .to_owned();
    let checkout_user = reader
        .peek("CHECKOUT_SSH_USER")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(&core_user)
        .to_owned();

    let tier_or_default = |val: &str| {
        if val == "ubuntu" {
            default_user.to_owned()
        } else {
            val.to_owned()
        }
    };
    let pg_user = tier_or_default(&config.database.pg_ssh_user);
    let redis_user = tier_or_default(&config.redis.ssh_user);
    let audit_user = tier_or_default(&config.audit_database.ssh_user);
    let log_user = tier_or_default(&config.log_database.ssh_user);
    let backup_user = tier_or_default(&config.backup.ssh_user);
    let object_user = tier_or_default(&config.object_storage.ssh_user);
    let fake_rails_user = tier_or_default(&config.services.fake_rails.ssh_user);

    // Track explicit per-tier SSH users/keys on shared (address, ssh_port) to catch conflicts.
    let mut explicit_users: BTreeMap<(String, u16), (String, String)> = BTreeMap::new();
    let mut record_explicit_user =
        |node: &ParsedNode,
         key: &str,
         user: &str,
         has_explicit: bool,
         problems: &mut Vec<ConfigProblem>| {
            if !has_explicit {
                return;
            }
            let endpoint = (node.ssh_host.clone(), node.ssh_port);
            if let Some((prev_key, prev_user)) = explicit_users.get(&endpoint) {
                if prev_user != user {
                    problems.push(ConfigProblem::error(
                    codes::SSH_HOST_CREDENTIAL_CONFLICT,
                    format!("hosts[{}:{}].ssh_user", node.ssh_host, node.ssh_port),
                    format!(
                        "{key} specifies SSH user '{user}' on {}:{}, conflicting with {prev_key} ('{prev_user}')",
                        node.ssh_host, node.ssh_port
                    ),
                ));
                }
            } else {
                explicit_users.insert(endpoint, (key.to_owned(), user.to_owned()));
            }
        };

    // The primary node also carries the database endpoint and, with PgBouncer, the pooler role.
    if let Some(value) = reader.raw("PG_PRIMARY_NODE") {
        match parse_node_list(&value) {
            Ok(nodes) => {
                if nodes.len() > 1 {
                    problems.push(ConfigProblem::error(
                        codes::INVALID_NODE_LIST,
                        "PG_PRIMARY_NODE",
                        "must describe exactly one primary",
                    ));
                }
                if let Some(node) = nodes.first() {
                    upsert_host(config, node, Role::PgPrimary, &pg_user);
                    config.database.host = Some(node.private_ip.clone());
                    config.database.port = node.service_port;
                }
            }
            Err(message) => problems.push(ConfigProblem::error(
                codes::INVALID_NODE_LIST,
                "PG_PRIMARY_NODE",
                message,
            )),
        }
    }

    for (key, role, user, user_env) in [
        ("CORE_NODES", Role::Core, &core_user, "CORE_SSH_USER"),
        ("ADMIN_NODES", Role::Admin, &admin_user, "ADMIN_SSH_USER"),
        (
            "MERCHANT_NODES",
            Role::Merchant,
            &merchant_user,
            "MERCHANT_SSH_USER",
        ),
        (
            "CHECKOUT_NODES",
            Role::Checkout,
            &checkout_user,
            "CHECKOUT_SSH_USER",
        ),
        ("PG_REPLICA_NODES", Role::PgReplica, &pg_user, "PG_SSH_USER"),
        ("REDIS_NODES", Role::Redis, &redis_user, "REDIS_SSH_USER"),
        (
            "AUDIT_DB_NODE",
            Role::AuditDb,
            &audit_user,
            "AUDIT_DB_SSH_USER",
        ),
        ("LOG_DB_NODE", Role::LogDb, &log_user, "LOG_DB_SSH_USER"),
        ("BACKUP_NODE", Role::Backup, &backup_user, "BACKUP_SSH_USER"),
        (
            "OBJECT_STORAGE_NODE",
            Role::ObjectStorage,
            &object_user,
            "OBJECT_STORAGE_SSH_USER",
        ),
        (
            "FAKE_RAILS_NODE",
            Role::FakeRails,
            &fake_rails_user,
            "FAKE_RAILS_SSH_USER",
        ),
    ] {
        let has_explicit = non_empty(reader, user_env);
        if let Some(value) = reader.raw(key) {
            match parse_node_list(&value) {
                Ok(nodes) => {
                    for node in &nodes {
                        record_explicit_user(node, key, user, has_explicit, problems);
                        upsert_host(config, node, role, user);
                    }
                    // Co-located hosts are merged by address, so the host row keeps the first
                    // service port (5432). The Redis node's own endpoint must not be lost: the
                    // cache URL is built from `redis.port`, not from the shared host row. Setting
                    // host/port here also prevents the role fallback below from reading 5432.
                    // An explicit `REDIS_URL` (imported earlier) wins, and the first node is the
                    // primary, as in the runtime (`pg-redis` endpoint: "first entry") and the
                    // role fallback below; a later entry may be a read-only replica.
                    if key == "REDIS_NODES" {
                        if let Some(node) = nodes.first() {
                            config.redis.enabled = true;
                            if config.redis.host.is_none() {
                                config.redis.host = Some(node.private_ip.clone());
                            }
                            // Co-located hosts are merged by address and keep the first node's
                            // service port (usually 5432); take the Redis node's own port unless an
                            // explicit REDIS_URL already set a non-default one.
                            if config.redis.port == 5432 || config.redis.port == 6379 {
                                config.redis.port = node.service_port;
                            }
                        }
                    }
                }
                Err(message) => {
                    problems.push(ConfigProblem::error(codes::INVALID_NODE_LIST, key, message))
                }
            }
        }
    }

    // Redis node arrays also enable the cache tier and carry its endpoint.
    if config.redis.host.is_none() {
        let redis_endpoint = config
            .hosts_with_role(Role::Redis)
            .first()
            .map(|host| (host.peer_address().to_owned(), host.service_port));
        if let Some((address, port)) = redis_endpoint {
            config.redis.enabled = true;
            config.redis.host = Some(address);
            if let Some(port) = port {
                config.redis.port = port;
            }
        }
    }

    // Backup/object-storage activity is implied by their node arrays.
    if config.first_host_with_role(Role::Backup).is_some() {
        config.services.backup.enabled = true;
    }
    if config.first_host_with_role(Role::ObjectStorage).is_some() {
        config.services.object_storage.enabled = true;
    }
    if config.first_host_with_role(Role::Redis).is_some() {
        config.redis.enabled = true;
    }

    // Legacy single-host fields, used only when the array of that tier is empty.
    let core_service_port = config.services.core.port;
    let fake_rails_port = config.services.fake_rails.port;
    let fake_rails_enabled = config.services.fake_rails.enabled;
    import_legacy_host(
        reader,
        config,
        Role::Core,
        "CORE",
        Some(core_service_port),
        problems,
    );
    import_legacy_host(reader, config, Role::Admin, "ADMIN", None, problems);
    import_legacy_host(reader, config, Role::Merchant, "MERCHANT", None, problems);
    import_legacy_host(reader, config, Role::Checkout, "CHECKOUT", None, problems);
    import_legacy_db_host(reader, config, problems);
    if fake_rails_enabled {
        import_legacy_host(
            reader,
            config,
            Role::FakeRails,
            "FAKE_RAILS",
            Some(fake_rails_port),
            problems,
        );
    }

    // Single-target / shorthand expansion: `DEPLOY_TARGET_HOST` (or `DEPLOY_TARGET_IP`)
    // synthesizes a co-located node carrying core, edges, DB, redis, audit, and log when no
    // explicit host lists were declared.
    let target_host = reader
        .raw("DEPLOY_TARGET_HOST")
        .or_else(|| reader.raw("DEPLOY_TARGET_IP"));
    let explicit_priv = reader.raw("DEPLOY_PRIVATE_IP");
    let explicit_pub = reader.raw("DEPLOY_PUBLIC_IP");
    if let Some(addr) = target_host {
        let _ = reader.raw("DEPLOY_TARGET_IP");
        if config.hosts.is_empty() {
            let ssh_port = global_port.unwrap_or(22);
            let is_loopback = addr == "127.0.0.1" || addr == "::1" || addr == "localhost";
            let private_ip = explicit_priv.unwrap_or_else(|| {
                if is_loopback {
                    "127.0.0.1".to_owned()
                } else {
                    addr.clone()
                }
            });
            let mut roles = vec![
                Role::PgPrimary,
                Role::Redis,
                Role::Core,
                Role::Admin,
                Role::Merchant,
                Role::Checkout,
                Role::AuditDb,
                Role::LogDb,
            ];
            if config.database.pgbouncer {
                roles.push(Role::Pgbouncer);
            }
            if config.services.backup.enabled {
                roles.push(Role::Backup);
            }
            if config.services.object_storage.enabled {
                roles.push(Role::ObjectStorage);
            }
            if config.services.fake_rails.enabled {
                roles.push(Role::FakeRails);
            }
            config.hosts.push(Host {
                name: "node-1".to_owned(),
                address: addr.clone(),
                ssh_port,
                ssh_user: default_user.to_owned(),
                roles,
                private_ip: private_ip.clone(),
                public_ip: explicit_pub.unwrap_or_default(),
                service_port: None,
                ssh_key: None,
                sudo_password: None,
            });
            if config.database.mode == DatabaseMode::External && config.database.host.is_none() {
                config.database.mode = DatabaseMode::Managed;
                config.database.tls = true;
                config.database.tls_mode = Some(DatabaseTlsMode::Managed);
            }
            if config.database.host.is_none() {
                config.database.host = Some(private_ip.clone());
            }
            config.redis.enabled = true;
            if config.redis.host.is_none() {
                config.redis.host = Some(private_ip);
            }
        }
    } else if let Some(pub_ip) = explicit_pub {
        if let Some(first) = config.hosts.first_mut() {
            if first.public_ip.is_empty() {
                first.public_ip = pub_ip;
            }
        }
    }

    if config.database.pgbouncer {
        let mut poolers: Vec<(String, u16)> = Vec::new();
        for host in &config.hosts {
            if host.has_role(Role::PgPrimary) || host.has_role(Role::PgReplica) {
                poolers.push((
                    host.name.clone(),
                    host.service_port.unwrap_or(config.database.port),
                ));
            }
        }
        for (name, _) in poolers {
            if let Some(host) = config.hosts.iter_mut().find(|host| host.name == name) {
                if !host.has_role(Role::Pgbouncer) {
                    host.roles.push(Role::Pgbouncer);
                }
            }
        }
    }
    attach_ssh_settings(reader, config, extracted);
}

/// Per-tier SSH key and sudo password (chapter 7 §5: per-node credentials, sudo over stdin).
fn attach_ssh_settings(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    extracted: &mut Vec<String>,
) {
    const TIERS: &[(&str, &[Role])] = &[
        ("CORE", &[Role::Core]),
        ("ADMIN", &[Role::Admin]),
        ("MERCHANT", &[Role::Merchant]),
        ("CHECKOUT", &[Role::Checkout]),
        ("DB", &[Role::Db]),
        ("PG", &[Role::PgPrimary, Role::PgReplica]),
        ("REDIS", &[Role::Redis]),
        ("AUDIT_DB", &[Role::AuditDb]),
        ("LOG_DB", &[Role::LogDb]),
        ("BACKUP", &[Role::Backup]),
        ("OBJECT_STORAGE", &[Role::ObjectStorage]),
        ("FAKE_RAILS", &[Role::FakeRails]),
    ];
    for (prefix, roles) in TIERS {
        if let Some(key) = reader.raw(&format!("{prefix}_SSH_KEY_PATH")) {
            for host in &mut config.hosts {
                if roles.iter().any(|role| host.has_role(*role)) && host.ssh_key.is_none() {
                    host.ssh_key = Some(key.clone());
                }
            }
        }
        let sudo_key = format!("{prefix}_SUDO_PASSWORD");
        if reader.raw(&sudo_key).is_some() {
            let reference = format!("secret:{}", sudo_key.to_ascii_lowercase());
            for host in &mut config.hosts {
                if roles.iter().any(|role| host.has_role(*role)) && host.sudo_password.is_none() {
                    host.sudo_password = Some(reference.clone());
                }
            }
            extracted.push(sudo_key);
        }
    }
    if let Some(key) = reader.raw("DEPLOY_SSH_KEY_PATH") {
        for host in &mut config.hosts {
            if host.ssh_key.is_none() {
                host.ssh_key = Some(key.clone());
            }
        }
    }
    if reader.raw("DEPLOY_SUDO_PASSWORD").is_some() {
        let reference = "secret:deploy_sudo_password".to_owned();
        for host in &mut config.hosts {
            if host.sudo_password.is_none() {
                host.sudo_password = Some(reference.clone());
            }
        }
        extracted.push("DEPLOY_SUDO_PASSWORD".to_owned());
    }
}

fn import_legacy_host(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    role: Role,
    prefix: &str,
    service_port: Option<u16>,
    problems: &mut Vec<ConfigProblem>,
) {
    let host_key = format!("{prefix}_SSH_HOST");
    let Some(address) = reader.raw(&host_key) else {
        // Consume the rest so they are reported as unmapped, not silently skipped.
        for suffix in ["SSH_PORT", "SSH_USER", "PRIVATE_IP"] {
            let _ = reader.raw(&format!("{prefix}_{suffix}"));
        }
        return;
    };
    if config.first_host_with_role(role).is_some() {
        return;
    }
    let ssh_port = take_port(reader, &format!("{prefix}_SSH_PORT"), problems).unwrap_or(22);
    if merge_role_at_endpoint(config, &address, ssh_port, role) {
        let _ = reader.raw(&format!("{prefix}_SSH_USER"));
        let _ = reader.raw(&format!("{prefix}_PRIVATE_IP"));
        return;
    }
    let ssh_user = reader
        .raw(&format!("{prefix}_SSH_USER"))
        .unwrap_or_else(|| "ubuntu".to_owned());
    let private_ip = reader
        .raw(&format!("{prefix}_PRIVATE_IP"))
        .unwrap_or_else(|| address.clone());
    config.hosts.push(Host {
        name: format!("{}-1", role.as_str()),
        address,
        ssh_port,
        ssh_user,
        roles: vec![role],
        private_ip,
        public_ip: String::new(),
        service_port,
        ssh_key: None,
        sudo_password: None,
    });
}

fn import_legacy_db_host(
    reader: &mut Reader<'_>,
    config: &mut PgctlConfig,
    problems: &mut Vec<ConfigProblem>,
) {
    let Some(address) = reader.raw("DB_SSH_HOST") else {
        for suffix in ["SSH_PORT", "SSH_USER", "PRIVATE_IP"] {
            let _ = reader.raw(&format!("DB_{suffix}"));
        }
        return;
    };
    if config.first_host_with_role(Role::Db).is_some() {
        return;
    }
    let ssh_port = take_port(reader, "DB_SSH_PORT", problems).unwrap_or(22);
    if merge_role_at_endpoint(config, &address, ssh_port, Role::Db) {
        let _ = reader.raw("DB_SSH_USER");
        let _ = reader.raw("DB_PRIVATE_IP");
        return;
    }
    let ssh_user = reader
        .raw("DB_SSH_USER")
        .unwrap_or_else(|| "ubuntu".to_owned());
    let private_ip = reader
        .raw("DB_PRIVATE_IP")
        .unwrap_or_else(|| address.clone());
    let service_port = config.database.port;
    config.hosts.push(Host {
        name: "db-1".to_owned(),
        address,
        ssh_port,
        ssh_user,
        roles: vec![Role::Db],
        private_ip,
        public_ip: String::new(),
        service_port: Some(service_port),
        ssh_key: None,
        sudo_password: None,
    });
}

fn upsert_host(config: &mut PgctlConfig, node: &ParsedNode, role: Role, ssh_user: &str) {
    // Group by SSH endpoint like the TypeScript planner (`hostPlanner.allTargets`): two roles on
    // one machine are one host, not two. The tier's user wins only for a host we create.
    if let Some(host) = config
        .hosts
        .iter_mut()
        .find(|host| host.address == node.ssh_host && host.ssh_port == node.ssh_port)
    {
        if host.name.is_empty() {
            host.name = node.node_id.clone();
        }
        if host.private_ip.is_empty() {
            host.private_ip = node.private_ip.clone();
        }
        if host.service_port.is_none() {
            host.service_port = Some(node.service_port);
        }
        if !host.roles.contains(&role) {
            host.roles.push(role);
        }
        return;
    }
    config.hosts.push(Host {
        name: node.node_id.clone(),
        address: node.ssh_host.clone(),
        ssh_port: node.ssh_port,
        ssh_user: ssh_user.to_owned(),
        roles: vec![role],
        private_ip: node.private_ip.clone(),
        public_ip: String::new(),
        service_port: Some(node.service_port),
        ssh_key: None,
        sudo_password: None,
    });
}

/// Attach `role` to an existing host at the same SSH endpoint. Returns false when there is none.
fn merge_role_at_endpoint(
    config: &mut PgctlConfig,
    address: &str,
    ssh_port: u16,
    role: Role,
) -> bool {
    if let Some(host) = config
        .hosts
        .iter_mut()
        .find(|host| host.address == address && host.ssh_port == ssh_port)
    {
        if !host.roles.contains(&role) {
            host.roles.push(role);
        }
        return true;
    }
    false
}

/// Full in-memory compilation result from a `.env` map (v3 single source of truth).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledEnv {
    /// Compiled `PgctlConfig` document (holds `secret:<name>` references only).
    pub config: PgctlConfig,
    /// In-memory plaintext secrets keyed by lowercase secret name (never persisted to TOML).
    pub secrets: BTreeMap<String, String>,
    /// Lowercase secret names generated automatically because `auto_generate_missing_secrets` is enabled.
    pub generated_secrets: Vec<String>,
    /// Combined import, validation, topology audit, and secret-strength findings.
    pub problems: Vec<ConfigProblem>,
    /// Deterministic SHA-256 hex digest of canonicalized input key/value pairs.
    pub source_sha256: String,
}

/// Starter preset for [`generate_env_template`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvPreset {
    SingleServer,
    Staging,
    ProductionHa,
}

fn csprng_hex(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    rand::rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

/// Compile a parsed `.env` map into a validated [`PgctlConfig`] and in-memory secret store.
#[must_use]
pub fn compile_env(env: &BTreeMap<String, String>) -> CompiledEnv {
    let mut hasher = Sha256::new();
    for (k, v) in env {
        hasher.update(k.as_bytes());
        hasher.update(b"=");
        hasher.update(v.as_bytes());
        hasher.update(b"\n");
    }
    let source_sha256 = hex::encode(hasher.finalize());

    let outcome = import_env_detailed(env);
    let mut config = outcome.config;
    let mut secrets = BTreeMap::new();
    let mut generated_secrets = Vec::new();
    let mut generation_problems: Vec<ConfigProblem> = Vec::new();

    for (key, value) in env {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_secret_key(key) || outcome.extracted_secrets.iter().any(|k| k == key) {
            secrets.insert(key.to_ascii_lowercase(), trimmed.to_owned());
        }
    }

    if config.deployment.auto_generate_missing_secrets && !config.is_production() {
        let ensure = |slot: &mut Option<String>,
                      key: &str,
                      value_fn: fn() -> String,
                      secrets: &mut BTreeMap<String, String>,
                      generated: &mut Vec<String>| {
            if slot.is_none() {
                *slot = Some(format!("secret:{key}"));
            }
            if let Some(ref_name) = slot.as_deref().and_then(|r| r.strip_prefix("secret:")) {
                if !secrets.contains_key(ref_name) {
                    secrets.insert(ref_name.to_owned(), value_fn());
                    generated.push(ref_name.to_owned());
                }
            }
        };

        ensure(
            &mut config.services.core.kms_master_key,
            "kms_master_key",
            || csprng_hex(32),
            &mut secrets,
            &mut generated_secrets,
        );
        ensure(
            &mut config.services.core.kms_master_key_hex,
            "kms_master_key_hex",
            || csprng_hex(32),
            &mut secrets,
            &mut generated_secrets,
        );
        if config.services.core.session_signing_v2_enabled {
            ensure(
                &mut config.services.core.session_signing_ed25519_seed,
                "session_signing_ed25519_seed",
                || csprng_hex(32),
                &mut secrets,
                &mut generated_secrets,
            );
        }
        if config.database.is_managed() {
            ensure(
                &mut config.database.owner_password,
                "pg_db_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.database.app_password,
                "pg_app_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.database.worker_password,
                "pg_worker_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.database.replication_password,
                "pg_replication_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.audit_database.password,
                "audit_db_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.log_database.password,
                "log_db_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
        }
        if config.redis.enabled {
            ensure(
                &mut config.redis.password,
                "redis_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
        }
        if config.services.object_storage.enabled {
            // Per-plane KEK keyrings. The legacy shared `kek` is honoured only as an explicit
            // non-production compatibility fallback; when it is present we never invent different
            // per-plane keys that would make existing dev vaults undecryptable.
            if config.object_storage.kek.is_none() {
                ensure(
                    &mut config.object_storage.live_kek,
                    "object_storage_live_kek_keyring",
                    || format!("v1:{}", csprng_hex(32)),
                    &mut secrets,
                    &mut generated_secrets,
                );
                ensure(
                    &mut config.object_storage.sandbox_kek,
                    "object_storage_sandbox_kek_keyring",
                    || format!("v1:{}", csprng_hex(32)),
                    &mut secrets,
                    &mut generated_secrets,
                );
            }
        }
        if config.backup_active() {
            ensure(
                &mut config.backup.access_key,
                "backup_primary_s3_access_key",
                || csprng_hex(16),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.backup.secret_key,
                "backup_primary_s3_secret_key",
                || csprng_hex(32),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.backup.encryption_key,
                "backup_encryption_key_hex",
                || csprng_hex(32),
                &mut secrets,
                &mut generated_secrets,
            );
        }
        // Fake Rails is mandatory infrastructure; non-production deployments auto-generate its
        // portal/JWT/seeder/control secrets (production requires explicit strong secrets).
        if config.services.fake_rails.enabled {
            ensure(
                &mut config.services.fake_rails.admin_password,
                "fake_rails_admin_password",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.services.fake_rails.jwt_secret,
                "fake_rails_jwt_secret",
                || csprng_hex(32),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.services.fake_rails.seeder_token,
                "fake_rails_seeder_token",
                || csprng_hex(32),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.services.fake_rails.control_token,
                "fake_rails_control_token",
                || csprng_hex(32),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.services.fake_rails.provider_api_key,
                "fake_rails_provider_api_key",
                || format!("frk_{}", &csprng_hex(16)[..24]),
                &mut secrets,
                &mut generated_secrets,
            );
            ensure(
                &mut config.services.fake_rails.provider_api_secret,
                "fake_rails_provider_api_secret",
                || csprng_hex(24),
                &mut secrets,
                &mut generated_secrets,
            );
            if config.services.fake_rails.webhook_rsa_private_key.is_none() {
                config.services.fake_rails.webhook_rsa_private_key = Some(format!(
                    "secret:{}",
                    crate::fake_rails_key::FAKE_RAILS_WEBHOOK_RSA_KEY_REF_STEM
                ));
            }
            if let Some(ref_name) = config
                .services
                .fake_rails
                .webhook_rsa_private_key
                .as_deref()
                .and_then(|reference| reference.strip_prefix("secret:"))
            {
                if !secrets.contains_key(ref_name) {
                    match crate::fake_rails_key::generate_fake_rails_webhook_rsa_key_pem() {
                        Ok(pem) => {
                            secrets.insert(
                                ref_name.to_owned(),
                                crate::fake_rails_key::encode_fake_rails_webhook_rsa_key(&pem),
                            );
                            generated_secrets.push(ref_name.to_owned());
                        }
                        Err(error) => generation_problems.push(ConfigProblem::error(
                            codes::FAKE_RAILS_WEBHOOK_RSA_KEY_INVALID,
                            "services.fake_rails.webhook_rsa_private_key",
                            format!("Fake Rails webhook RSA key auto-generation failed: {error}"),
                        )),
                    }
                }
            }
            if config.services.fake_rails.store_mode == crate::model::FakeRailsStoreMode::Postgres {
                ensure(
                    &mut config.services.fake_rails.database_password,
                    "fake_rails_password",
                    || csprng_hex(24),
                    &mut secrets,
                    &mut generated_secrets,
                );
            }
        }
    }

    let mut problems = outcome.problems;
    problems.extend(generation_problems);
    problems.extend(validate(&config));
    problems.extend(validate_secrets(&config, &secrets));
    problems.sort_by(|a, b| (a.code, &a.path, &a.message).cmp(&(b.code, &b.path, &b.message)));
    problems.dedup();

    CompiledEnv {
        config,
        secrets,
        generated_secrets,
        problems,
        source_sha256,
    }
}

/// Generate a commented `.env` starter template for the requested preset.
#[must_use]
pub fn generate_env_template(preset: EnvPreset) -> String {
    match preset {
        EnvPreset::SingleServer => "\
# Payment Gateway — Single-Server Development / Test Deployment
DEPLOY_NAME=payment-gateway
DEPLOY_ENV=development
DEPLOY_MODE=auto
TESTING_SERVER=false
ALLOW_OFFICIAL_SANDBOX_ON_LIVE=false
SANDBOX_ENABLED=true
FAKE_RAILS_ENABLED=true
DEPLOY_TARGET_HOST=127.0.0.1
DEPLOY_SSH_USER=ubuntu
DEPLOY_SSH_PORT=22
AUTO_GENERATE_MISSING_SECRETS=true
RESOURCE_PROFILE=auto

# Domains (self-signed internal CA for single-server testbed)
ADMIN_DOMAIN=admin.local
MERCHANT_DOMAIN=merchant.local
CHECKOUT_DOMAIN=checkout.local
MERCHANT_SSL_MODE=self_signed
CHECKOUT_SSL_MODE=self_signed

# PostgreSQL 18 + Redis
PG_MANAGE_VIA_SSH=true
PGBOUNCER_ENABLED=true
REDIS_ENABLED=true
REDIS_TLS=true

# Bootstrap initial admin user (optional)
ADMIN_BOOTSTRAP_EMAIL=admin@gateway.local
ADMIN_CREATE_DEV_USERS=true
UAT_STUDIO_ENABLED=true

# Mandatory Control-Host State Backup & Google Drive Mirror (default-on in dev, staging & prod)
DEPLOY_STATE_BACKUP_ENABLED=true
DEPLOY_STATE_BACKUP_PASSPHRASE=
DEPLOY_STATE_GDRIVE_FOLDER_ID=
# Auth option A (personal Google Drive — run `pgctl state gdrive-auth --env deploy/deploy.env`):
# DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID=
# DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET=
# DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN=
# Auth option B (headless / CI / Workspace Shared Drive):
# DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH=~/.config/pgctl/gdrive-sa.json
"
        .to_owned(),
        EnvPreset::Staging => "\
# Payment Gateway — Multi-Node Staging Deployment
DEPLOY_NAME=payment-gateway-staging
DEPLOY_ENV=staging
DEPLOY_MODE=auto
TESTING_SERVER=false
ALLOW_OFFICIAL_SANDBOX_ON_LIVE=false
SANDBOX_ENABLED=true
FAKE_RAILS_ENABLED=true
DEPLOY_SSH_USER=ubuntu
SSH_KNOWN_HOSTS_POLICY=tofu
AUTO_GENERATE_MISSING_SECRETS=true
RESOURCE_PROFILE=balanced

# Node topology: nodeId@sshHost:sshPort:privateIp:servicePort
CORE_NODES=core-1@10.0.1.11:22:10.0.1.11:4000
ADMIN_NODES=admin-1@10.0.1.30:22:10.0.1.30:4101
MERCHANT_NODES=edge-1@10.0.1.40:22:10.0.1.40:4102
CHECKOUT_NODES=edge-1@10.0.1.40:22:10.0.1.40:4103
PG_PRIMARY_NODE=pg-pri@10.0.1.21:22:10.0.1.21:5432
REDIS_NODES=redis-1@10.0.1.25:22:10.0.1.25:6379
AUDIT_DB_NODE=pg-pri@10.0.1.21:22:10.0.1.21:5432
LOG_DB_NODE=pg-pri@10.0.1.21:22:10.0.1.21:5432
BACKUP_NODE=bak-1@10.0.1.50:22:10.0.1.50:4090
OBJECT_STORAGE_NODE=obj-1@10.0.1.51:22:10.0.1.51:4095

PG_MANAGE_VIA_SSH=true
PGBOUNCER_ENABLED=true
REDIS_TLS=true
MERCHANT_DOMAIN=staging-merchant.example.com
CHECKOUT_DOMAIN=staging-pay.example.com
MERCHANT_SSL_MODE=certbot
CHECKOUT_SSL_MODE=certbot
CERTBOT_STAGING=true

# Mandatory Control-Host State Backup & Google Drive Mirror (default-on)
DEPLOY_STATE_BACKUP_ENABLED=true
DEPLOY_STATE_BACKUP_PASSPHRASE=
DEPLOY_STATE_GDRIVE_FOLDER_ID=
# DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID=
# DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET=
# DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN=
# DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH=~/.config/pgctl/gdrive-sa.json
"
        .to_owned(),
        EnvPreset::ProductionHa => "\
# Payment Gateway — Production HA Multi-Node Deployment
DEPLOY_NAME=payment-gateway-prod
DEPLOY_ENV=production
TESTING_SERVER=false
ALLOW_OFFICIAL_SANDBOX_ON_LIVE=false
SANDBOX_ENABLED=true
FAKE_RAILS_ENABLED=true
DEPLOY_MODE=auto
DEPLOY_SSH_USER=deploy
SSH_KNOWN_HOSTS_POLICY=strict
AUTO_GENERATE_MISSING_SECRETS=false
RESOURCE_PROFILE=performance

# Separate hosts for compute, public edges, HA PostgreSQL, Redis Sentinel, and backup/object vault
CORE_NODES=core-1@10.10.1.11:22:10.10.1.11:4000,core-2@10.10.1.12:22:10.10.1.12:4000
ADMIN_NODES=admin-1@10.10.1.30:22:10.10.1.30:4101
MERCHANT_NODES=edge-1@10.10.2.40:22:10.10.2.40:4102,edge-2@10.10.2.41:22:10.10.2.41:4102
CHECKOUT_NODES=edge-1@10.10.2.40:22:10.10.2.40:4103,edge-2@10.10.2.41:22:10.10.2.41:4103
PG_PRIMARY_NODE=pg-1@10.10.3.21:22:10.10.3.21:5432
PG_REPLICA_NODES=pg-2@10.10.3.22:22:10.10.3.22:5432
REDIS_NODES=redis-1@10.10.3.25:22:10.10.3.25:6379
AUDIT_DB_NODE=audit-1@10.10.3.23:22:10.10.3.23:5432
LOG_DB_NODE=log-1@10.10.3.24:22:10.10.3.24:5432
BACKUP_NODE=bak-1@10.10.4.50:22:10.10.4.50:4090
OBJECT_STORAGE_NODE=obj-1@10.10.4.51:22:10.10.4.51:4095
OBSERVABILITY_ENABLED=true
OBSERVABILITY_HOST=admin-1

PG_MANAGE_VIA_SSH=true
PG_HA_MODE=patroni
PGBOUNCER_ENABLED=true
REDIS_TLS=true
MERCHANT_DOMAIN=merchant.example.com
CHECKOUT_DOMAIN=pay.example.com
MERCHANT_SSL_MODE=certbot
CHECKOUT_SSL_MODE=certbot
CERTBOT_EMAIL=ops@example.com
LAN_ALLOWED_CIDRS=10.10.0.0/16
TRUSTED_PROXY_CIDRS=10.10.2.0/24
# Mandatory Fake Rails production hardening
FAKE_RAILS_SSL=true
FAKE_RAILS_DOMAIN=fakerails.example.com
FAKE_RAILS_PUBLIC_BASE_URL=https://fakerails.example.com:8444
FAKE_RAILS_ALLOWED_CIDRS=10.10.0.0/24

# Supply strong production secrets here (never committed to git)
# KMS_MASTER_KEY=...
# PG_DB_PASSWORD=...
# PG_APP_PASSWORD=...
# PG_WORKER_PASSWORD=...
# PG_REPLICATION_PASSWORD=...
# AUDIT_DB_PASSWORD=...
# LOG_DB_PASSWORD=...
# REDIS_PASSWORD=...
# OBJECT_STORAGE_LIVE_KEK_KEYRING=...
# OBJECT_STORAGE_SANDBOX_KEK_KEYRING=...
# BACKUP_ENCRYPTION_KEY_HEX=...
# FAKE_RAILS_ADMIN_PASSWORD=...
# FAKE_RAILS_JWT_SECRET=...
# FAKE_RAILS_SEEDER_TOKEN=...
# FAKE_RAILS_CONTROL_TOKEN=...
# Persistent RSA_SHA256 webhook signing key (PKCS#8 RSA-2048 PEM; base64:<PEM> or one-line PEM with \n escapes)
# FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY=...

# Mandatory Control-Host State Backup & Google Drive Mirror (non-bypassable in production)
DEPLOY_STATE_BACKUP_ENABLED=true
DEPLOY_STATE_REQUIRE_SERVER_DRILL=true
# DEPLOY_STATE_BACKUP_PASSPHRASE=...
# DEPLOY_STATE_GDRIVE_FOLDER_ID=...
# DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH=~/.config/pgctl/gdrive-sa.json
# Or OAuth 2.0 via `pgctl state gdrive-auth --env deploy/deploy.env`:
# DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID=...
# DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET=...
# DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN=...
"
        .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::validate;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn example_source() -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/deploy.env.example");
        std::fs::read_to_string(&path)
            .expect("tests/fixtures/deploy.env.example is part of the crate")
    }

    #[test]
    fn ssh_allowlist_is_imported_separately_from_lan() {
        let source = "\
DEPLOY_NAME=allowlist-test
DEPLOY_ENV=development
DEPLOY_TARGET_HOST=127.0.0.1
LAN_ALLOWED_CIDRS=10.0.0.0/8
SSH_ALLOWED_CIDRS=192.0.2.0/24
AUTO_GENERATE_MISSING_SECRETS=true
";
        let parsed = parse_env_source(source);
        let outcome = import_env_detailed(&parsed);
        assert!(
            !crate::problem::has_errors(&outcome.problems),
            "{:?}",
            outcome.problems
        );
        assert_eq!(
            outcome.config.network.lan_allowlist,
            vec!["10.0.0.0/8".to_owned()]
        );
        assert_eq!(
            outcome.config.network.ssh_allowlist,
            vec!["192.0.2.0/24".to_owned()]
        );
    }

    #[test]
    fn env_parser_handles_quotes_and_inline_comments() {
        let source = "\
# comment
DEPLOY_MODE=\"auto\"                  # \"auto\" | \"fresh\" | \"update\"
DEPLOY_ENV=production # fail-safe
DB_PASSWORD='p#ss word'
IGNORED_LINE
EMPTY=
";
        let parsed = parse_env_source(source);
        assert_eq!(parsed.get("DEPLOY_MODE").map(String::as_str), Some("auto"));
        assert_eq!(
            parsed.get("DEPLOY_ENV").map(String::as_str),
            Some("production")
        );
        assert_eq!(
            parsed.get("DB_PASSWORD").map(String::as_str),
            Some("p#ss word")
        );
        assert_eq!(parsed.get("EMPTY").map(String::as_str), Some(""));
        assert!(!parsed.contains_key("IGNORED_LINE"));
    }

    #[test]
    fn node_grammar_matches_the_ts_errors() {
        let nodes = parse_node_list(
            "core-1@10.0.0.11:22:10.0.0.11:4000,core-2@10.0.0.12:2222:10.0.0.12:4010",
        )
        .expect("valid node list");
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[1].ssh_port, 2222);
        assert_eq!(nodes[1].service_port, 4010);

        assert!(parse_node_list("core-1@10.0.0.11:22:10.0.0.11").is_err());
        assert!(parse_node_list(
            "core-1@10.0.0.11:22:10.0.0.11:4000,core-1@10.0.0.12:22:10.0.0.12:4000"
        )
        .is_err());
        assert!(parse_node_list(
            "core-1@10.0.0.11:22:10.0.0.11:4000,core-2@10.0.0.11:22:10.0.0.11:4000"
        )
        .is_err());
        assert!(parse_node_list("bad id@10.0.0.11:22:10.0.0.11:4000").is_err());
        assert!(parse_node_list("core-1@10.0.0.999:22:10.0.0.11:4000").is_err());
        assert!(parse_node_list("")
            .expect("empty list is allowed")
            .is_empty());
    }

    #[test]
    fn session_signing_and_vault_v2_keys_are_typed() {
        let outcome = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            ("SESSION_SIGNING_V2_ENABLED", "true"),
            ("SESSION_SIGNING_ED25519_SEED", "seed-material"),
            ("SESSION_SIGNING_KEY_ID", "key-2026-q4"),
            ("SESSION_REFRESH_TOKENS_ENABLED", "true"),
            ("SESSION_REFRESH_TTL_SECONDS", "3600"),
            ("VAULT_V2_WRITE_ENABLED", "true"),
            ("VAULT_V2_ACTIVE_VERSIONS", r#"{"pii-enc":2,"aml":3}"#),
            ("VAULT_V2_BOUND_AAD_ENABLED", "true"),
        ]));
        let core = &outcome.config.services.core;
        assert!(core.session_signing_v2_enabled);
        assert_eq!(
            core.session_signing_ed25519_seed.as_deref(),
            Some("secret:session_signing_ed25519_seed")
        );
        assert_eq!(core.session_signing_key_id.as_deref(), Some("key-2026-q4"));
        assert_eq!(core.session_refresh_tokens_enabled, Some(true));
        assert_eq!(core.session_refresh_ttl_seconds, 3600);
        assert!(core.vault_v2_write_enabled);
        assert_eq!(core.vault_v2_active_versions.get("pii-enc"), Some(&2));
        assert_eq!(core.vault_v2_active_versions.get("aml"), Some(&3));
        assert!(core.vault_v2_bound_aad_enabled);
        assert!(outcome
            .extracted_secrets
            .iter()
            .any(|key| key == "SESSION_SIGNING_ED25519_SEED"));

        // Invalid forms are reported, not silently dropped.
        let bad = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            ("SESSION_REFRESH_TTL_SECONDS", "0"),
            ("VAULT_V2_ACTIVE_VERSIONS", "not-json"),
        ]));
        assert!(bad
            .problems
            .iter()
            .any(|problem| problem.path == "VAULT_V2_ACTIVE_VERSIONS"));
    }

    #[test]
    fn co_located_redis_port_and_rust_impl_survive_import() {
        let outcome = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            ("PG_PRIMARY_NODE", "pg-pri@127.0.0.1:22:127.0.0.1:5432"),
            ("REDIS_NODES", "redis-1@127.0.0.1:22:127.0.0.1:6379"),
            ("CORE_NODES", "core-1@127.0.0.1:22:127.0.0.1:4000"),
        ]));
        let config = &outcome.config;
        // The shared host row keeps 5432; the Redis endpoint must keep 6379.
        assert_eq!(config.redis.port, 6379);
        assert_eq!(config.redis.host.as_deref(), Some("127.0.0.1"));
        assert!(config.redis.enabled);
        // The TypeScript services are retired, so imports plan Rust.
        assert_eq!(config.services.core.implementation, ImplKind::Rs);
        assert_eq!(config.services.edges.implementation, ImplKind::Rs);
        assert_eq!(config.services.fake_rails.implementation, ImplKind::Rs);
        assert_eq!(config.services.backup.implementation, ImplKind::Rs);
        assert_eq!(config.services.object_storage.implementation, ImplKind::Rs);
    }

    #[test]
    fn redis_nodes_use_the_primary_and_never_override_an_explicit_redis_url() {
        let listed = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            (
                "REDIS_NODES",
                "redis-1@10.0.0.31:22:10.0.0.31:6379,redis-2@10.0.0.32:22:10.0.0.32:6380",
            ),
        ]));
        assert_eq!(listed.config.redis.host.as_deref(), Some("10.0.0.31"));
        assert_eq!(listed.config.redis.port, 6379);

        let explicit = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            ("REDIS_URL", "rediss://cache.internal:6390"),
            ("REDIS_NODES", "redis-1@10.0.0.31:22:10.0.0.31:6379"),
        ]));
        assert_eq!(
            explicit.config.redis.host.as_deref(),
            Some("cache.internal")
        );
        assert_eq!(explicit.config.redis.port, 6390);
    }

    #[test]
    fn the_repository_example_imports_cleanly() {
        let source = example_source();
        let parsed = parse_env_source(&source);
        let outcome = import_env_detailed(&parsed);
        assert!(
            !crate::problem::has_errors(&outcome.problems),
            "{:?}",
            outcome.problems
        );

        let config = &outcome.config;
        assert_eq!(config.deployment.environment, Environment::Production);
        assert_eq!(config.deployment.mode, crate::model::DeployMode::Auto);
        assert_eq!(config.services.core.port, 4000);
        assert_eq!(config.services.core.sandbox_port, 4005);
        assert_eq!(config.services.edges.admin.port, 4101);
        assert_eq!(config.services.edges.admin.nginx_port, 8443);
        assert_eq!(config.services.edges.merchant.port, 4102);
        assert_eq!(config.services.edges.merchant.lan_port, Some(8081));
        assert_eq!(config.services.edges.checkout.port, 4103);
        assert_eq!(config.services.edges.checkout.lan_port, Some(8082));
        assert_eq!(config.services.fake_rails.port, 4104);
        assert_eq!(config.services.fake_rails.nginx_port, 8444);
        assert_eq!(config.database.port, 5432);
        assert_eq!(config.database.name, "payment_gateway_prod");
        assert_eq!(config.database.owner_role, "gw_core_user");
        assert_eq!(config.database.host.as_deref(), Some("10.10.0.10"));
        assert_eq!(config.backup.engine, BackupEngine::PgNative);
        assert_eq!(config.services.backup.port, 4090);
        assert_eq!(config.services.object_storage.port, 4095);
        assert_eq!(config.tls.mode, TlsMode::Certbot);
        assert!(config
            .tls
            .certbot_domains
            .iter()
            .any(|domain| domain == "merchant.yourdomain.ly"));
        assert_eq!(config.seed.profile, SeedProfile::Compact);
        assert_eq!(config.hosts_with_role(Role::Core)[0].address, "10.10.0.20");
        assert_eq!(
            config.hosts_with_role(Role::Merchant)[0].private_ip,
            "10.10.0.40"
        );
        assert_eq!(config.hosts_with_role(Role::Db).len(), 1);

        // The document never carries a secret value, and the TOML never carries it either.
        let toml = toml::to_string_pretty(config).expect("serialisable");
        assert!(!toml.contains("change-me"), "{toml}");
        let json = serde_json::to_string(config).expect("serialisable");
        assert!(!json.contains("change-me-strong-db-password"));
        assert_eq!(
            config.database.owner_password.as_deref(),
            Some("secret:db_password")
        );
        assert!(outcome
            .extracted_secrets
            .iter()
            .any(|key| key == "DB_PASSWORD"));
        assert!(outcome
            .extracted_secrets
            .iter()
            .any(|key| key == "KMS_MASTER_KEY"));
    }

    #[test]
    fn every_documented_key_is_consumed_by_the_example() {
        let parsed = parse_env_source(&example_source());
        let outcome = import_env_detailed(&parsed);
        for (key, target) in ENV_KEY_MAP {
            if !parsed.contains_key(*key) {
                continue;
            }
            if parsed
                .get(*key)
                .map(|value| value.trim().is_empty())
                .unwrap_or(true)
            {
                continue;
            }
            assert!(
                !outcome.unmapped.iter().any(|entry| entry == key),
                "{key} is documented as mapped but landed in extra"
            );
            if target.starts_with("secret:") {
                assert!(
                    outcome.extracted_secrets.iter().any(|entry| entry == key),
                    "{key} is documented as a secret but was not extracted"
                );
            }
        }
    }

    #[test]
    fn firewall_can_be_disabled_from_the_env() {
        let parsed = parse_env_source("FIREWALL_ENABLED=false\n");
        let outcome = import_env_detailed(&parsed);
        assert!(!outcome.config.network.firewall_enabled);
        assert!(
            !outcome.unmapped.iter().any(|key| key == "FIREWALL_ENABLED"),
            "{:?}",
            outcome.unmapped
        );
        let enabled = import_env_detailed(&parse_env_source(""));
        assert!(enabled.config.network.firewall_enabled);
    }

    #[test]
    fn unmapped_keys_land_in_extra_with_a_warning() {
        let outcome = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            ("ADMIN_SHOW_HELP_PANELS", "false"),
            ("ROLLING_BATCH_SIZE", "2"),
            ("FUTURE_ADMIN_FLAG", "true"),
        ]));
        // Formerly untyped keys are now typed fields, not `[extra]` values.
        assert!(!outcome.config.services.edges.admin.show_help_panels);
        assert_eq!(outcome.config.deployment.rolling_batch_size, 2);
        assert_eq!(
            outcome
                .config
                .extra
                .get("FUTURE_ADMIN_FLAG")
                .map(String::as_str),
            Some("true")
        );
        assert!(outcome.problems.iter().any(|problem| {
            problem.code == codes::UNMAPPED && problem.path == "extra.FUTURE_ADMIN_FLAG"
        }));

        // Lossless: `[extra]` survives the TOML round trip, so an unknown future key drops nothing.
        let text = toml::to_string_pretty(&outcome.config).expect("serialisable");
        assert!(text.contains("[extra]"), "{text}");
        let parsed: PgctlConfig = toml::from_str(&text).expect("parsable");
        assert_eq!(parsed, outcome.config);
        assert_eq!(
            parsed.extra.get("FUTURE_ADMIN_FLAG").map(String::as_str),
            Some("true")
        );
    }

    #[test]
    fn the_repository_deploy_env_imports_every_key_without_dropping_any() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/deploy.env.example");
        let parsed = parse_env_file(&path).expect("deploy.env.example");
        assert!(
            parsed.len() > 250,
            "the example should carry the full key set, got {}",
            parsed.len()
        );
        let outcome = import_env_detailed(&parsed);

        // Every non-empty key ends up in exactly one visible place: a typed field, `[extra]`, or
        // the extracted secret list. A key that landed nowhere (neither a typed field, nor a
        // secret, nor an extra value) is a silently lossy import.
        for (key, value) in &parsed {
            if value.trim().is_empty() {
                continue;
            }
            let in_extra = outcome.config.extra.contains_key(key);
            let is_secret = outcome.extracted_secrets.iter().any(|entry| entry == key);
            assert!(
                !(in_extra && is_secret),
                "{key} is both a secret and an extra value"
            );
        }

        // No example key may be untyped: the former `[extra]` baseline (99 keys) is closed. A new
        // example key must be mapped or added to the allow-list below with a reason.
        assert!(
            outcome.unmapped.is_empty(),
            "example keys without a typed home: {:?}",
            outcome.unmapped
        );
        for (key, reason) in UNTYPED_ALLOW_LIST {
            assert!(
                outcome.unmapped.iter().any(|entry| entry.as_str() == *key),
                "{key} is allowed to stay untyped ({reason}) but is no longer untyped"
            );
        }
        assert!(
            !outcome
                .problems
                .iter()
                .any(|problem| problem.code == codes::SECRET_EXTRACTED),
            "an example secret has no typed home: {:?}",
            outcome.problems
        );

        // Secret values never reach the document.
        let toml = toml::to_string_pretty(&outcome.config).expect("serialisable");
        for key in &outcome.extracted_secrets {
            if let Some(value) = parsed.get(key) {
                if value.len() >= 8 {
                    assert!(
                        !toml.contains(value.as_str()),
                        "{key} leaked into pgctl.toml"
                    );
                }
            }
        }

        // And the imported document is round-trippable, `[extra]` included.
        let reloaded: PgctlConfig = toml::from_str(&toml).expect("round trip");
        assert_eq!(reloaded, outcome.config);
    }

    /// Every key that used to land in `[extra]` is now read into a typed field with the TS default
    /// or the value from `deploy/deploy.env.example`.
    #[test]
    fn formerly_untyped_example_keys_are_typed() {
        let outcome = import_env_detailed(&parse_env_source(&example_source()));
        let config = &outcome.config;

        assert_eq!(config.deployment.rolling_batch_size, 1);
        assert_eq!(config.deployment.bun_version, "1.4.4");
        assert_eq!(config.deployment.bun_sha256, None);

        let core = &config.services.core;
        assert_eq!(core.remote_dir, "/var/www/pg-core");
        assert_eq!(core.storage_shard_count, 16);
        assert_eq!(core.read_replica_max_lag_ms, 2_000);
        assert_eq!(core.kyb_scanner_mode, KybScannerMode::Eicar);
        assert_eq!(core.kyb_rescan_days, 30);
        assert_eq!(core.base_currency, "LYD");
        assert_eq!(core.gateway_timezone, "Africa/Tripoli");
        assert!(!core.is_test_server);
        assert_eq!(core.kms_master_key_id, "v1");
        assert_eq!(
            core.kms_master_key.as_deref(),
            Some("secret:kms_master_key")
        );
        assert!(!core.session_signing_v2_enabled);
        assert_eq!(core.session_signing_ed25519_seed, None);
        assert_eq!(core.session_signing_key_id, None);
        assert_eq!(core.session_refresh_tokens_enabled, None);
        assert_eq!(core.session_refresh_ttl_seconds, 2_592_000);
        assert!(!core.vault_v2_write_enabled);
        assert!(core.vault_v2_active_versions.is_empty());
        assert!(!core.vault_v2_bound_aad_enabled);

        let admin = &config.services.edges.admin;
        assert!(admin.ssl);
        assert_eq!(admin.remote_dir, "/var/www/pg-admin");
        assert_eq!(admin.show_checklists, Some(true));
        assert!(admin.show_snapshot_export_checklist);
        assert!(admin.show_help_panels);
        let merchant = &config.services.edges.merchant;
        assert_eq!(merchant.http_port, 80);
        assert!(merchant.lan_ssl);
        assert_eq!(merchant.remote_dir, "/var/www/pg-merchant");
        assert_eq!(
            merchant.ssl_cert_path.as_deref(),
            Some("/etc/letsencrypt/live/merchant.yourdomain.ly/fullchain.pem")
        );
        assert_eq!(
            merchant.ssl_key_path.as_deref(),
            Some("/etc/letsencrypt/live/merchant.yourdomain.ly/privkey.pem")
        );
        let checkout = &config.services.edges.checkout;
        assert_eq!(checkout.http_port, 80);
        assert!(checkout.lan_ssl);
        assert_eq!(checkout.remote_dir, "/var/www/pg-checkout");
        assert_eq!(checkout.pay_rate_limit_max, 120);

        let fake_rails = &config.services.fake_rails;
        assert_eq!(fake_rails.remote_dir, "/var/www/pg-fake-rails");
        assert!(fake_rails.ssl);
        assert_eq!(fake_rails.ssl_mode, TlsMode::Certbot);
        assert_eq!(
            fake_rails.public_base_url,
            "https://fakerails.internal:8444"
        );
        assert_eq!(fake_rails.allowed_cidrs.len(), 2);
        assert_eq!(fake_rails.allowed_hosts.len(), 4);
        assert_eq!(fake_rails.admin_user.as_deref(), Some("tester_admin"));
        assert_eq!(
            fake_rails.admin_password.as_deref(),
            Some("secret:fake_rails_admin_password")
        );
        assert_eq!(
            fake_rails.control_token.as_deref(),
            Some("secret:fake_rails_control_token")
        );
        assert!(!config.deployment.testing_server);
        assert!(!config.deployment.allow_official_sandbox_on_live);
        assert!(!config.services.core.is_test_server);
        assert_eq!(fake_rails.ssh_host.as_deref(), Some("10.10.0.60"));
        assert_eq!(fake_rails.ssh_port, 22);
        assert_eq!(fake_rails.ssh_user, "ubuntu");
        assert_eq!(fake_rails.private_ip.as_deref(), Some("10.10.0.60"));

        let database = &config.database;
        assert!(database.legacy_manage_via_ssh);
        assert_eq!(database.pg_version, "18");
        assert_eq!(database.pg_ssh_user, "ubuntu");
        assert_eq!(database.pg_ssh_port, 22);
        assert_eq!(database.pg_io_method, PgIoMethod::Worker);
        assert_eq!(database.pg_ram_gb, None);
        assert!(!database.pg_replica_rebuild);
        assert_eq!(database.pgbouncer_default_pool_size, 50);
        assert_eq!(database.pgbouncer_max_client_conn, 2_000);
        assert_eq!(database.pgbouncer_max_prepared_statements, 256);

        let audit = &config.audit_database;
        assert!(!audit.manage_via_ssh);
        assert_eq!(audit.name, "pg_audit_db");
        assert_eq!(audit.user, "gw_audit_writer");
        assert_eq!(audit.password.as_deref(), Some("secret:audit_db_password"));
        assert_eq!(audit.ssh_user, "ubuntu");
        assert_eq!(audit.ssh_port, 22);
        let log = &config.log_database;
        assert_eq!(log.name, "pg_logs_db");
        assert_eq!(log.user, "gw_log_writer");
        assert_eq!(log.retention_months, 12);

        assert!(!config.redis.manage_via_ssh);
        assert_eq!(config.redis.maxmemory, "4gb");
        assert_eq!(config.redis.ssh_user, "ubuntu");
        assert_eq!(config.redis.ssh_port, 22);

        let backup = &config.backup;
        assert_eq!(backup.daemon_timeout_ms, 15_000);
        assert_eq!(backup.compression, BackupCompression::Zstd);
        assert_eq!(backup.minio.data_dir, "/var/lib/minio/data");
        assert_eq!(backup.minio.console_port, 9001);
        assert_eq!(backup.minio.version, "latest");
        assert_eq!(
            backup.secondary_ssh_target,
            "backup-vault@198.51.100.99:/mnt/offsite-vault/pg"
        );
        assert_eq!(backup.alert_lag_seconds, 300);
        assert!(backup.scheduler_enabled);
        assert_eq!(backup.scheduler_tick_ms, 30_000);
        assert_eq!(backup.daemon_cert_dir, "/var/lib/pg-backup/shared/certs");
        assert_eq!(backup.catalog_path, "/var/lib/pg-backup/catalog.json");
        assert_eq!(backup.pgpassfile, "/var/lib/pg-backup/.pgpass");
        assert_eq!(backup.scratch_port, 55432);
        assert_eq!(backup.scratch_audit_port, 55433);
        assert_eq!(backup.command_timeout_ms, 1_800_000);
        assert_eq!(backup.walg_bin, "wal-g");
        assert_eq!(backup.walg_version, "3.0.9");
        assert_eq!(backup.barman_version, "3.10.1");
        assert_eq!(backup.redis_cli_bin, "redis-cli");
        assert_eq!(
            backup.encryption_key, None,
            "an empty key is not a reference"
        );
        assert_eq!(backup.ssh_user, "ubuntu");
        assert_eq!(backup.ssh_port, 22);

        let object = &config.object_storage;
        assert_eq!(
            object.daemon_cert_dir,
            "/var/lib/pg-object-storage/shared/certs"
        );
        assert_eq!(object.daemon_timeout_ms, 30_000);
        assert_eq!(object.ssh_user, "ubuntu");
        assert_eq!(object.ssh_port, 22);

        let communication = &config.communication;
        assert!(communication.bootstrap_enabled);
        assert!(!communication.email_enabled);
        assert_eq!(communication.smtp.port, 587);
        assert_eq!(communication.smtp.security, SmtpSecurity::Starttls);
        assert_eq!(communication.smtp.from_name, "Payment Gateway");
        assert_eq!(communication.smtp.timeout_ms, 10_000);
        assert!(!communication.smtp.allow_insecure);
        assert!(!communication.sms_enabled);
        assert_eq!(communication.sms.timeout_ms, 10_000);
        assert!(!communication.google.enabled);

        assert_eq!(config.sandbox.remote_dir, "/var/www/pg-core-sandbox");
        assert!(config.seed.fake_rails_blueprints);
        assert_eq!(config.seed.key, "libya-pg-2023-2026");
        assert_eq!(config.seed.years_span, "3.5");
        assert!(!config.seed.testing_live_emulators);
    }

    #[test]
    fn dev_merchant_unscoped_env_maps_to_admin_bootstrap() {
        let outcome = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DEV_MERCHANT_UNSCOPED", "true"),
        ]));
        assert!(outcome.config.admin_bootstrap.dev_merchant_unscoped);
        let outcome = import_env_detailed(&env(&[("DEPLOY_ENV", "development")]));
        assert!(!outcome.config.admin_bootstrap.dev_merchant_unscoped);
    }

    #[test]
    fn uat_fixture_env_keys_import_and_extract_secrets() {
        let outcome = import_env_detailed(&env(&[
            ("UAT_STUDIO_ENABLED", "true"),
            ("UAT_DATA_LAB_PASSWORD", "Dl-Test-Password-123"),
            ("UAT_OPERATOR_PASSWORD", "Op-Test-Password-123"),
            ("UAT_VERIFIER_PASSWORD", "Vr-Test-Password-123"),
            ("UAT_CASE_B_OWNER_PASSWORD", "Cb-Test-Password-123"),
            (
                "UAT_LAB_MERCHANT_ID",
                " 0192f6a0-1111-7111-8111-111111111111 ",
            ),
            ("UAT_ALLOWED_HOSTS", "127.0.0.1, localhost ,[::1]"),
            ("UAT_PUBLIC_ORIGIN", "http://127.0.0.1:8083"),
            ("UAT_DATA_LAB_EMAIL", "uat.datalab@pg.dev"),
            ("UAT_OPERATOR_EMAIL", "uat.operator@pg.dev"),
            ("UAT_VERIFIER_EMAIL", "uat.verifier@pg.dev"),
            ("UAT_CASE_B_OWNER_EMAIL", "uat.caseb.owner@uat.local"),
            ("UAT_ADMIN_API", "http://127.0.0.1:4101"),
            ("UAT_MERCHANT_API", "http://127.0.0.1:4102"),
            ("UAT_CHECKOUT_API", "http://127.0.0.1:4103"),
            ("UAT_PUBLIC_CHECKOUT_URL", "http://127.0.0.1:8083"),
            ("UAT_ADMIN_PORTAL_URL", "http://127.0.0.1:8080"),
            ("UAT_MERCHANT_PORTAL_URL", "http://127.0.0.1:8085"),
            ("UAT_CHECKOUT_PORTAL_URL", "http://127.0.0.1:8083"),
            ("UAT_FAKE_RAILS_PORTAL_URL", "https://127.0.0.1:8447"),
        ]));
        let uat = &outcome.config.uat_studio;
        assert_eq!(
            uat.data_lab_password.as_deref(),
            Some("secret:uat_data_lab_password")
        );
        assert_eq!(
            uat.operator_password.as_deref(),
            Some("secret:uat_operator_password")
        );
        assert_eq!(
            uat.verifier_password.as_deref(),
            Some("secret:uat_verifier_password")
        );
        assert_eq!(
            uat.case_b_owner_password.as_deref(),
            Some("secret:uat_case_b_owner_password")
        );
        assert_eq!(uat.lab_merchant_id, "0192f6a0-1111-7111-8111-111111111111");
        assert_eq!(uat.allowed_hosts, vec!["127.0.0.1", "localhost", "[::1]"]);
        assert_eq!(uat.public_origin.as_deref(), Some("http://127.0.0.1:8083"));
        assert_eq!(uat.data_lab_email, "uat.datalab@pg.dev");
        assert_eq!(uat.operator_email, "uat.operator@pg.dev");
        assert_eq!(uat.verifier_email, "uat.verifier@pg.dev");
        assert_eq!(uat.case_b_owner_email, "uat.caseb.owner@uat.local");
        assert_eq!(uat.admin_api_url, "http://127.0.0.1:4101");
        assert_eq!(uat.merchant_api_url, "http://127.0.0.1:4102");
        assert_eq!(uat.checkout_api_url, "http://127.0.0.1:4103");
        assert_eq!(uat.public_checkout_url, "http://127.0.0.1:8083");
        assert_eq!(uat.admin_portal_url, "http://127.0.0.1:8080");
        assert_eq!(uat.merchant_portal_url, "http://127.0.0.1:8085");
        assert_eq!(uat.checkout_portal_url, "http://127.0.0.1:8083");
        assert_eq!(uat.fake_rails_portal_url, "https://127.0.0.1:8447");
        for key in [
            "UAT_DATA_LAB_PASSWORD",
            "UAT_OPERATOR_PASSWORD",
            "UAT_VERIFIER_PASSWORD",
            "UAT_CASE_B_OWNER_PASSWORD",
        ] {
            assert!(outcome.extracted_secrets.iter().any(|entry| entry == key));
        }
        let json = serde_json::to_string(&outcome.config).expect("serialisable");
        for secret in [
            "Dl-Test-Password-123",
            "Op-Test-Password-123",
            "Vr-Test-Password-123",
            "Cb-Test-Password-123",
        ] {
            assert!(!json.contains(secret), "UAT password leaked into config");
        }
    }

    #[test]
    fn uat_fixture_defaults_and_track_rejection() {
        let defaults = crate::storage_model::UatStudioConfig::default();
        assert_eq!(defaults.data_lab_email, "uat.datalab@pg.dev");
        assert_eq!(defaults.operator_email, "uat.operator@pg.dev");
        assert_eq!(defaults.verifier_email, "uat.verifier@pg.dev");
        assert_eq!(defaults.case_b_owner_email, "uat.caseb.owner@uat.local");
        assert_eq!(
            defaults.lab_merchant_id,
            "0192f6a0-1111-7111-8111-111111111111"
        );
        assert_eq!(defaults.admin_api_url, "http://127.0.0.1:4101");
        assert_eq!(defaults.merchant_api_url, "http://127.0.0.1:4102");
        assert_eq!(defaults.checkout_api_url, "http://127.0.0.1:4103");
        assert_eq!(defaults.public_checkout_url, "http://127.0.0.1:8083");
        assert_eq!(defaults.admin_portal_url, "http://127.0.0.1:8080");
        assert_eq!(defaults.merchant_portal_url, "http://127.0.0.1:8085");
        assert_eq!(defaults.checkout_portal_url, "http://127.0.0.1:8083");
        assert_eq!(defaults.fake_rails_portal_url, "https://127.0.0.1:8447");
        assert_eq!(
            defaults.allowed_hosts,
            vec!["127.0.0.1", "localhost", "[::1]", "uat.pg.lan"]
        );
        assert_eq!(defaults.public_origin, None);

        let mut config = PgctlConfig::new(crate::model::Environment::Development);
        config.uat_studio.enabled = true;
        config.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());
        config.uat_studio.tracks = vec!["salem".to_owned()];
        let problems = validate(&config);
        assert!(problems.iter().any(|problem| {
            problem.path == "uat_studio.tracks"
                && problem.message
                    == "UAT_STUDIO_TRACKS is not supported by the UAT v2 server; remove it from the env file."
        }));

        // Empty / imported-empty tracks stay valid.
        let imported = import_env_detailed(&env(&[
            ("UAT_STUDIO_ENABLED", "true"),
            ("DEV_PASSWORD", "Fallback-Password-123"),
            ("UAT_STUDIO_TRACKS", ""),
        ]));
        assert!(imported.config.uat_studio.tracks.is_empty());
        let track_problems: Vec<ConfigProblem> = validate(&imported.config)
            .into_iter()
            .filter(|problem| problem.path == "uat_studio.tracks")
            .collect();
        assert!(track_problems.is_empty(), "{track_problems:?}");
    }

    #[test]
    fn uat_password_reference_prefers_explicit_and_trims() {
        let mut config = PgctlConfig::new(crate::model::Environment::Development);
        assert_eq!(crate::uat::uat_password_reference(&config, None), None);
        assert_eq!(
            crate::uat::uat_password_reference(&config, Some("  ")),
            None
        );
        config.admin_bootstrap.dev_password = Some(" secret:dev_password ".to_owned());
        assert_eq!(
            crate::uat::uat_password_reference(&config, None),
            Some("secret:dev_password")
        );
        assert_eq!(
            crate::uat::uat_password_reference(&config, Some(" secret:uat_data_lab_password ")),
            Some("secret:uat_data_lab_password")
        );
        assert_eq!(
            crate::uat::uat_password_reference(&config, Some("  ")),
            Some("secret:dev_password")
        );
    }

    #[test]
    fn testing_live_emulators_env_is_imported() {
        let outcome = import_env_detailed(&env(&[("SEED_TESTING_LIVE_EMULATORS", "true")]));
        assert!(outcome.config.seed.testing_live_emulators);
        let outcome = import_env_detailed(&env(&[("SEED_TESTING_LIVE_EMULATORS", "false")]));
        assert!(!outcome.config.seed.testing_live_emulators);
    }

    #[test]
    fn communication_and_tier_secrets_are_referenced_and_never_stored() {
        let outcome = import_env_detailed(&env(&[
            ("COMMUNICATION_EMAIL_ENABLED", "true"),
            ("SMTP_HOST", "smtp.example.ly"),
            ("SMTP_FROM_EMAIL", "gateway@example.ly"),
            ("SMTP_USER", "smtp-user"),
            ("SMTP_PASSWORD", "Zx9#mQ2vLx7$Rw4nZt8B"),
            ("COMMUNICATION_SMS_ENABLED", "true"),
            ("SMS_WEBHOOK_URL", "https://sms.example.ly/send"),
            ("SMS_WEBHOOK_SECRET", "Kf9mQ2vLx7Rw4nZt8BQq"),
            ("GOOGLE_AUTH_ENABLED", "true"),
            ("GOOGLE_CLIENT_ID", "client.apps.googleusercontent.com"),
            ("GOOGLE_CLIENT_SECRET", "Gc9mQ2vLx7Rw4nZt8B"),
            (
                "GOOGLE_REDIRECT_URI",
                "https://merchant.example.ly/auth/google/callback",
            ),
            ("AUDIT_DB_PASSWORD", "Aud9mQ2vLx7Rw4nZt8B"),
            ("LOG_DB_PASSWORD", "Log9mQ2vLx7Rw4nZt8B"),
            ("PG_MANAGE_VIA_SSH", "true"),
            ("PG_PRIMARY_NODE", "pg-pri@10.0.0.21:22:10.0.0.21:5432"),
            ("PG_SUDO_PASSWORD", "Sudo9mQ2vLx7Rw4nZt8B"),
        ]));
        let config = &outcome.config;
        assert_eq!(
            config.communication.smtp.password.as_deref(),
            Some("secret:smtp_password")
        );
        assert_eq!(
            config.communication.sms.webhook_secret.as_deref(),
            Some("secret:sms_webhook_secret")
        );
        assert_eq!(
            config.communication.google.client_secret.as_deref(),
            Some("secret:google_client_secret")
        );
        assert_eq!(
            config.audit_database.password.as_deref(),
            Some("secret:audit_db_password")
        );
        assert_eq!(
            config.log_database.password.as_deref(),
            Some("secret:log_db_password")
        );
        let toml = toml::to_string_pretty(config).expect("serialisable");
        for secret in [
            "Zx9#mQ2vLx7",
            "Kf9mQ2vLx7Rw4nZt8BQq",
            "Gc9mQ2vLx7Rw4nZt8B",
            "Aud9mQ2vLx7Rw4nZt8B",
            "Log9mQ2vLx7Rw4nZt8B",
            "Sudo9mQ2vLx7Rw4nZt8B",
        ] {
            assert!(!toml.contains(secret), "{secret} leaked into pgctl.toml");
        }
        for key in [
            "SMTP_PASSWORD",
            "SMS_WEBHOOK_SECRET",
            "GOOGLE_CLIENT_SECRET",
            "AUDIT_DB_PASSWORD",
            "LOG_DB_PASSWORD",
            "PG_SUDO_PASSWORD",
        ] {
            assert!(
                outcome.extracted_secrets.iter().any(|entry| entry == key),
                "{key} was not extracted"
            );
        }
    }

    #[test]
    fn invalid_typed_values_become_findings() {
        let outcome = import_env_detailed(&env(&[
            ("BASE_CURRENCY", "LYDD"),
            ("KYB_SCANNER_MODE", "antivirus"),
            ("PG_IO_METHOD", "posix"),
            ("BACKUP_COMPRESSION", "rar"),
            ("SMTP_SECURITY", "SSL"),
            ("SMTP_PORT", "not-a-port"),
            ("ADMIN_SHOW_CHECKLISTS", "maybe"),
            ("SYNTHETIC_YEARS_SPAN", "many"),
        ]));
        let invalid: Vec<&str> = outcome
            .problems
            .iter()
            .filter(|problem| problem.code == codes::INVALID_ENV_VALUE)
            .map(|problem| problem.path.as_str())
            .collect();
        for expected in [
            "KYB_SCANNER_MODE",
            "PG_IO_METHOD",
            "BACKUP_COMPRESSION",
            "SMTP_SECURITY",
            "SMTP_PORT",
            "ADMIN_SHOW_CHECKLISTS",
        ] {
            assert!(
                invalid.contains(&expected),
                "{expected} was accepted: {invalid:?}"
            );
        }
        // `BASE_CURRENCY` and `SYNTHETIC_YEARS_SPAN` are syntactically imported and rejected by
        // validation, not by the importer (TS coerces/validates in the second phase too).
        assert_eq!(outcome.config.services.core.base_currency, "LYDD");
        assert_eq!(outcome.config.seed.years_span, "many");
    }

    /// Keys that may deliberately stay in `[extra]` even though they appear in
    /// `deploy/deploy.env.example`: an explicit, reason-bearing allow-list. It is empty: every
    /// example key now has a typed field (the historical compatibility note closed). Adding an entry requires a reason and a
    /// decision, because an untyped runtime key silently does nothing.
    const UNTYPED_ALLOW_LIST: &[(&str, &str)] = &[];

    #[test]
    fn secrets_are_referenced_and_never_stored() {
        let outcome = import_env_detailed(&env(&[
            ("PG_MANAGE_VIA_SSH", "true"),
            ("PG_PRIMARY_NODE", "pg-pri@10.0.0.21:22:10.0.0.21:5432"),
            ("PG_DB_PASSWORD", "Kf9#mQ2vLx7$Rw4nZt8B"),
            ("PG_APP_PASSWORD", "aVeryLongSecretPassword99"),
        ]));
        let config = &outcome.config;
        assert_eq!(config.database.mode, DatabaseMode::Managed);
        assert_eq!(
            config.database.owner_password.as_deref(),
            Some("secret:pg_db_password")
        );
        assert_eq!(
            config.database.app_password.as_deref(),
            Some("secret:pg_app_password")
        );
        let json = serde_json::to_string(&config).expect("serialisable");
        assert!(!json.contains("Kf9#mQ2vLx7"), "{json}");
        assert_eq!(
            outcome.extracted_secrets,
            vec!["PG_DB_PASSWORD".to_owned(), "PG_APP_PASSWORD".to_owned()]
        );
        // These keys have a TOML home, so they are extracted as references without the
        // "no home" warning; the value still never reaches the document.
        assert!(outcome
            .problems
            .iter()
            .all(|problem| problem.code != codes::SECRET_EXTRACTED));
    }

    #[test]
    fn weak_and_pan_secrets_are_reported_without_echoing_values() {
        let outcome = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DB_PASSWORD", "change-me-strong-db-password"),
            ("PAN_RAIL", "edfali"),
            ("SMOKE", "4111 1111 1111 1111"),
        ]));
        assert!(outcome
            .problems
            .iter()
            .any(|problem| problem.code == codes::WEAK_SECRET && !problem.is_error()));
        assert_eq!(
            outcome
                .problems
                .iter()
                .filter(|problem| problem.code == codes::PAN_RAIL_GUARD)
                .count(),
            2
        );
        for problem in &outcome.problems {
            assert!(
                !problem.message.contains("change-me-strong"),
                "{}",
                problem.message
            );
        }
    }

    #[test]
    fn backup_auto_resolves_to_pg_native_and_s3_mode_is_kept() {
        let outcome = import_env_detailed(&env(&[
            ("BACKUP_ENABLED", "true"),
            ("BACKUP_ENGINE_MODE", "auto"),
            ("BACKUP_S3_MODE", "managed-minio"),
            ("BACKUP_FULL_CRON", "0 3 * * 0"),
        ]));
        assert_eq!(outcome.config.backup.engine, BackupEngine::PgNative);
        assert_eq!(outcome.config.backup.s3_mode, S3Mode::ManagedMinio);
        assert_eq!(outcome.config.backup.schedule.full, "0 3 * * 0");
        assert!(outcome.config.services.backup.enabled);
    }

    #[test]
    fn storage_nodes_and_pgbouncer_roles_merge_by_ssh_endpoint() {
        let outcome = import_env_detailed(&env(&[
            ("PG_MANAGE_VIA_SSH", "true"),
            ("PG_PRIMARY_NODE", "pg-pri@10.0.0.21:22:10.0.0.21:5432"),
            ("PG_REPLICA_NODES", "pg-rep-1@10.0.0.22:22:10.0.0.22:5432"),
            ("PGBOUNCER_ENABLED", "true"),
            ("PGBOUNCER_PORT", "6432"),
        ]));
        let config = &outcome.config;
        assert_eq!(config.hosts.len(), 2);
        assert!(config.hosts[0].has_role(Role::PgPrimary));
        assert!(config.hosts[0].has_role(Role::Pgbouncer));
        assert!(config.hosts[1].has_role(Role::PgReplica));
        assert!(config.hosts[1].has_role(Role::Pgbouncer));
        assert_eq!(config.database.pgbouncer_port, 6432);
        assert_eq!(config.database.name, "payment_gateway_prod");
    }

    #[test]
    fn a_multi_node_fleet_imports_every_host() {
        let outcome = import_env_detailed(&env(&[
            (
                "CORE_NODES",
                "core-1@10.0.0.11:22:10.0.0.11:4000,core-2@10.0.0.12:22:10.0.0.12:4000",
            ),
            ("ADMIN_NODES", "admin-1@10.0.0.30:22:10.0.0.30:4101"),
            ("OBJECT_STORAGE_NODE", "obj-1@10.0.0.50:22:10.0.0.50:4095"),
            (
                "OBJECT_STORAGE_KEK_KEYRING",
                "v1:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            ),
        ]));
        let config = &outcome.config;
        assert_eq!(config.hosts_with_role(Role::Core).len(), 2);
        assert_eq!(config.hosts_with_role(Role::Admin)[0].name, "admin-1");
        assert!(config.services.object_storage.enabled);
        assert_eq!(
            config.object_storage.kek.as_deref(),
            Some("secret:object_storage_kek_keyring")
        );
        assert!(
            !crate::problem::has_errors(&outcome.problems),
            "{:?}",
            outcome.problems
        );
    }

    #[test]
    fn sandbox_node_becomes_the_sandbox_host() {
        let outcome = import_env_detailed(&env(&[
            ("SANDBOX_ENABLED", "true"),
            ("SANDBOX_DB_NAME", "pg_sandbox"),
            ("SANDBOX_NODE", "sandbox-1@10.0.0.70:22:10.0.0.70:4005"),
        ]));
        assert!(outcome.config.sandbox.enabled);
        assert_eq!(outcome.config.sandbox.db_name, "pg_sandbox");
        assert_eq!(outcome.config.sandbox.host.as_deref(), Some("10.0.0.70"));
    }

    #[test]
    fn a_database_url_is_parsed_but_never_stored() {
        let outcome = import_env_detailed(&env(&[(
            "DATABASE_URL",
            "postgresql://gw_core_user:s3cret@db.internal:5433/payment_gateway_prod?sslmode=require",
        )]));
        let config = &outcome.config;
        assert_eq!(config.database.url.as_deref(), Some("secret:database_url"));
        assert_eq!(config.database.host.as_deref(), Some("db.internal"));
        assert_eq!(config.database.port, 5433);
        assert_eq!(config.database.name, "payment_gateway_prod");
        assert!(config.database.tls);
        assert!(!serde_json::to_string(config)
            .expect("serialisable")
            .contains("s3cret"));
    }

    #[test]
    fn pg_ram_gb_sizes_the_generated_postgresql_conf() {
        let outcome = import_env_detailed(&env(&[("PG_RAM_GB", "4")]));
        assert_eq!(outcome.config.database.pg_ram_gb, Some(4));
        assert_eq!(outcome.config.storage.postgres.ram_gb, Some(4));
        assert!(
            !crate::problem::has_errors(&outcome.problems),
            "{:?}",
            outcome.problems
        );

        // The default (unset) keeps the provisioner's reference-profile fallback.
        let default = import_env_detailed(&env(&[]));
        assert_eq!(default.config.storage.postgres.ram_gb, None);
    }

    #[test]
    fn database_tls_mode_and_operator_material_are_imported() {
        let outcome = import_env_detailed(&env(&[
            ("DATABASE_TLS_MODE", "external"),
            ("DATABASE_SSL_MODE", "verify-ca"),
            ("DATABASE_CA_CERT", "/etc/pg/external/ca.crt"),
            ("DATABASE_CLIENT_CERT", "/etc/pg/external/client.crt"),
            ("DATABASE_CLIENT_KEY", "/etc/pg/external/client.key"),
        ]));
        let database = &outcome.config.database;
        assert_eq!(database.tls_mode, Some(DatabaseTlsMode::External));
        assert_eq!(database.sslmode.as_deref(), Some("verify-ca"));
        assert_eq!(database.ca_cert.as_deref(), Some("/etc/pg/external/ca.crt"));
        assert_eq!(
            database.client_cert.as_deref(),
            Some("/etc/pg/external/client.crt")
        );
        assert_eq!(
            database.client_key.as_deref(),
            Some("/etc/pg/external/client.key")
        );
        assert_eq!(database.effective_tls_mode(), DatabaseTlsMode::External);
        assert_eq!(database.effective_sslmode(), "verify-ca");

        // A managed cluster keeps the internal CA and `verify-full`.
        let managed = import_env_detailed(&env(&[("PG_MANAGE_VIA_SSH", "true")]));
        assert_eq!(
            managed.config.database.tls_mode,
            Some(DatabaseTlsMode::Managed)
        );
        assert_eq!(managed.config.database.effective_sslmode(), "verify-full");

        // The legacy `PG_SSL_MODE` spelling and a bare `tls` flag stay supported.
        let legacy = import_env_detailed(&env(&[("PG_SSL_MODE", "verify-full")]));
        assert_eq!(
            legacy.config.database.sslmode.as_deref(),
            Some("verify-full")
        );
        assert_eq!(
            legacy.config.database.effective_tls_mode(),
            DatabaseTlsMode::External
        );

        let disabled = import_env_detailed(&env(&[("PG_SSL_MODE", "disable")]));
        assert_eq!(
            disabled.config.database.effective_tls_mode(),
            DatabaseTlsMode::Off
        );
        assert_eq!(disabled.config.database.effective_sslmode(), "disable");

        // Certificate material alone implies TLS; an external database gets `verify-full` with it.
        let inferred =
            import_env_detailed(&env(&[("DATABASE_CA_CERT", "/etc/pg/external/ca.crt")]));
        assert_eq!(
            inferred.config.database.effective_tls_mode(),
            DatabaseTlsMode::External
        );
        assert_eq!(inferred.config.database.effective_sslmode(), "verify-full");
    }

    #[test]
    fn ssh_key_and_sudo_are_attached_to_the_tier_hosts() {
        let outcome = import_env_detailed(&env(&[
            ("CORE_NODES", "core-1@10.0.0.11:22:10.0.0.11:4000"),
            ("CORE_SSH_KEY_PATH", "~/.ssh/pg_core"),
            ("CORE_SUDO_PASSWORD", "Kf9mQ2vLx7Rw4nZt8B"),
            ("PG_PRIMARY_NODE", "pg-pri@10.0.0.21:22:10.0.0.21:5432"),
            ("PG_SSH_KEY_PATH", "~/.ssh/pg_db"),
        ]));
        let core = outcome
            .config
            .hosts_with_role(Role::Core)
            .first()
            .copied()
            .expect("core host");
        assert_eq!(core.ssh_key.as_deref(), Some("~/.ssh/pg_core"));
        assert_eq!(
            core.sudo_password.as_deref(),
            Some("secret:core_sudo_password")
        );
        let primary = outcome
            .config
            .hosts_with_role(Role::PgPrimary)
            .first()
            .copied()
            .expect("pg host");
        assert_eq!(primary.ssh_key.as_deref(), Some("~/.ssh/pg_db"));
        assert!(outcome
            .extracted_secrets
            .iter()
            .any(|key| key == "CORE_SUDO_PASSWORD"));
        assert!(!serde_json::to_string(&outcome.config)
            .expect("serialisable")
            .contains("Kf9mQ2vLx7Rw4nZt8B"));
    }

    #[test]
    fn invalid_values_become_findings_not_panics() {
        let outcome = import_env_detailed(&env(&[
            ("DEPLOY_ENV", "qa"),
            ("CORE_PORT", "not-a-port"),
            ("CORE_NODES", "broken"),
            ("BACKUP_ENGINE_MODE", "rsync"),
            ("SYNTHETIC_SEED_PROFILE", "HUGE"),
        ]));
        let codes: Vec<&str> = outcome
            .problems
            .iter()
            .map(|problem| problem.code)
            .collect();
        assert!(codes.contains(&codes::INVALID_ENV_VALUE));
        assert!(codes.contains(&codes::INVALID_NODE_LIST));
        assert!(outcome.problems.iter().all(|problem| problem.is_error()));
    }

    #[test]
    fn fake_rails_store_database_and_provider_fields_import_and_autogenerate() {
        let compiled = compile_env(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DEPLOY_TARGET_HOST", "127.0.0.1"),
            ("AUTO_GENERATE_MISSING_SECRETS", "true"),
            ("FAKE_RAILS_ENABLED", "true"),
            ("FAKE_RAILS_STORE", "postgres"),
            ("FAKE_RAILS_DB_NAME", "custom_fake_rails"),
            ("FAKE_RAILS_DB_USER", "custom_rails_role"),
            ("FAKE_RAILS_DB_POOL_SIZE", "12"),
            ("FAKE_RAILS_REQUIRE_PROVIDER_AUTH", "true"),
        ]));
        assert_eq!(
            compiled.config.services.fake_rails.store_mode,
            crate::model::FakeRailsStoreMode::Postgres
        );
        assert_eq!(
            compiled.config.services.fake_rails.database_name,
            "custom_fake_rails"
        );
        assert_eq!(
            compiled.config.services.fake_rails.database_user,
            "custom_rails_role"
        );
        assert_eq!(compiled.config.services.fake_rails.database_pool_size, 12);
        assert!(compiled.config.services.fake_rails.require_provider_auth);
        for generated in [
            "fake_rails_password",
            "fake_rails_provider_api_key",
            "fake_rails_provider_api_secret",
            "fake_rails_webhook_rsa_private_key",
        ] {
            assert!(
                compiled
                    .generated_secrets
                    .iter()
                    .any(|name| name == generated),
                "missing auto-generated {generated}: {:?}",
                compiled.generated_secrets
            );
            assert!(compiled.secrets.contains_key(generated), "{generated}");
        }
        assert_eq!(
            compiled
                .config
                .services
                .fake_rails
                .webhook_rsa_private_key
                .as_deref(),
            Some("secret:fake_rails_webhook_rsa_private_key")
        );
        let generated_key = &compiled.secrets["fake_rails_webhook_rsa_private_key"];
        assert!(generated_key.starts_with("base64:"));
        assert!(!generated_key.contains('\n'));
        let decoded =
            crate::fake_rails_key::decode_fake_rails_webhook_rsa_key(generated_key).expect("pem");
        assert!(decoded.starts_with("-----BEGIN PRIVATE KEY-----"));

        let explicit = compile_env(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DEPLOY_TARGET_HOST", "127.0.0.1"),
            ("FAKE_RAILS_ENABLED", "true"),
            ("FAKE_RAILS_DB_PASSWORD", "N6#vB2!qM9@xK4$pT7&wR3"),
            (
                "FAKE_RAILS_PROVIDER_API_KEY",
                "fk_uat_8c2e4a7f1b9d6053e2a8c4f1b7d9e605",
            ),
            ("FAKE_RAILS_PROVIDER_API_SECRET", "S8!dF2@hJ5#kL9$mN4%pQ"),
        ]));
        assert_eq!(
            explicit
                .config
                .services
                .fake_rails
                .database_password
                .as_deref(),
            Some("secret:fake_rails_db_password")
        );
        assert_eq!(
            explicit
                .config
                .services
                .fake_rails
                .provider_api_key
                .as_deref(),
            Some("secret:fake_rails_provider_api_key")
        );
        assert_eq!(
            explicit
                .config
                .services
                .fake_rails
                .provider_api_secret
                .as_deref(),
            Some("secret:fake_rails_provider_api_secret")
        );
        assert!(explicit.secrets.contains_key("fake_rails_db_password"));
        assert!(explicit
            .secrets
            .contains_key("fake_rails_provider_api_secret"));

        let sqlite = compile_env(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DEPLOY_TARGET_HOST", "127.0.0.1"),
            ("FAKE_RAILS_ENABLED", "true"),
            ("FAKE_RAILS_STORE", "sqlite"),
        ]));
        assert_eq!(
            sqlite.config.services.fake_rails.store_mode,
            crate::model::FakeRailsStoreMode::Sqlite
        );
        assert!(!sqlite
            .generated_secrets
            .iter()
            .any(|name| name == "fake_rails_password"));
    }

    #[test]
    fn imported_example_validates_without_errors() {
        let parsed = parse_env_source(&example_source());
        let problems = validate(&import_env(&parsed));
        assert!(!crate::problem::has_errors(&problems), "{problems:?}");
    }

    #[test]
    fn testing_server_import_maps_canonical_and_legacy_flags_with_precedence() {
        let canonical = compile_env(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DEPLOY_TARGET_HOST", "127.0.0.1"),
            ("TESTING_SERVER", "true"),
            ("ALLOW_OFFICIAL_SANDBOX_ON_LIVE", "true"),
            ("AUTO_GENERATE_MISSING_SECRETS", "true"),
        ]));
        assert!(canonical.config.deployment.testing_server);
        assert!(canonical.config.deployment.allow_official_sandbox_on_live);
        assert!(canonical.config.is_testing_server());

        // Legacy alias maps on non-production and emits a deprecation warning.
        let legacy = compile_env(&env(&[
            ("DEPLOY_ENV", "test"),
            ("DEPLOY_TARGET_HOST", "127.0.0.1"),
            ("IS_TEST_SERVER", "true"),
            ("AUTO_GENERATE_MISSING_SECRETS", "true"),
        ]));
        assert!(legacy.config.deployment.testing_server);
        assert!(
            legacy
                .problems
                .iter()
                .any(|problem| problem.code == codes::DEPRECATED_IS_TEST_SERVER
                    && !problem.is_error())
        );

        // Explicit TESTING_SERVER wins over a conflicting legacy alias.
        let canonical_wins = compile_env(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DEPLOY_TARGET_HOST", "127.0.0.1"),
            ("TESTING_SERVER", "false"),
            ("IS_TEST_SERVER", "true"),
            ("AUTO_GENERATE_MISSING_SECRETS", "true"),
        ]));
        assert!(!canonical_wins.config.deployment.testing_server);
        assert!(!canonical_wins.config.is_testing_server());
        assert!(canonical_wins.problems.iter().any(|problem| {
            problem.code == codes::DEPRECATED_IS_TEST_SERVER && problem.message.contains("ignored")
        }));

        // Legacy IS_TEST_SERVER is forbidden in production.
        let production = compile_env(&env(&[
            ("DEPLOY_ENV", "production"),
            ("DEPLOY_TARGET_HOST", "10.0.1.10"),
            ("IS_TEST_SERVER", "true"),
        ]));
        assert!(production
            .problems
            .iter()
            .any(|problem| problem.code == codes::TESTING_SERVER_PRODUCTION_FORBIDDEN));
    }

    #[test]
    fn production_env_never_auto_generates_secrets_and_default_templates_enable_state_backup() {
        let compiled = compile_env(&env(&[
            ("DEPLOY_ENV", "production"),
            ("DEPLOY_TARGET_HOST", "10.0.1.10"),
            ("AUTO_GENERATE_MISSING_SECRETS", "true"),
        ]));
        assert!(compiled.generated_secrets.is_empty());
        assert!(!compiled.secrets.contains_key("kms_master_key"));
        assert!(compiled
            .problems
            .iter()
            .any(|p| p.code == codes::PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS));
        assert!(compiled
            .problems
            .iter()
            .any(|p| p.code == codes::PRODUCTION_DATA_KEY_REQUIRED));

        // Even in development, state backup is enabled by default and passphrase is never auto-minted.
        let dev_template = generate_env_template(EnvPreset::SingleServer);
        assert!(dev_template.contains("DEPLOY_STATE_BACKUP_ENABLED=true"));
        let dev_compiled = compile_env(&env(&[
            ("DEPLOY_ENV", "development"),
            ("DEPLOY_TARGET_HOST", "127.0.0.1"),
            ("AUTO_GENERATE_MISSING_SECRETS", "true"),
        ]));
        assert!(dev_compiled.config.state_backup.enabled);
        assert!(!dev_compiled
            .generated_secrets
            .contains(&"deploy_state_backup_passphrase".to_owned()));
        assert!(dev_compiled
            .problems
            .iter()
            .any(|p| p.code == codes::STATE_BACKUP_PASSPHRASE_REQUIRED));
    }

    #[test]
    fn google_drive_public_api_key_is_rejected_without_echoing_value() {
        let compiled = compile_env(&env(&[
            ("DEPLOY_ENV", "development"),
            ("GOOGLE_DRIVE_API_KEY", "AIzaSySecretKeyNeverEcho1234567890"),
            (
                "DEPLOY_STATE_GDRIVE_FOLDER_ID",
                "https://drive.google.com/drive/folders/1AbCdEfGhIjKlMnOpQrStUvWxYz012345?usp=sharing",
            ),
        ]));
        assert_eq!(
            compiled.config.state_backup.gdrive.folder_id.as_deref(),
            Some("1AbCdEfGhIjKlMnOpQrStUvWxYz012345")
        );
        assert!(compiled
            .problems
            .iter()
            .any(|p| p.code == codes::STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED));
        for p in &compiled.problems {
            assert!(!p.message.contains("AIzaSySecretKeyNeverEcho1234567890"));
        }
    }
}
