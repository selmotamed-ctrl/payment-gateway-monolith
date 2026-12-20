//! Backup daemon provisioning plan (D5-T04).
//!
//! Port of `deploy/provisioners/backupEngineProvisioner.ts` (service account, state directories,
//! daemon environment, systemd unit) and the daemon half of `deploy/deploy.ts`. The daemon is the
//! Rust release binary `/opt/pg/current/bin/backup-daemon-rs serve`; the unit is the same hardened
//! unit [`crate::systemd`] renders for `pg-backup-daemon` (mTLS material, CRL, backup key via
//! `LoadCredential=`), so `pgctl provision` and `pgctl service install` cannot drift.
//!
//! The module is pure: it never reads a secret, a certificate or the filesystem, and the rendered
//! environment file carries no secret.
//!
//! ```no_run
//! use pg_deploy_config::load_toml_file;
//! use pg_deploy_plan::backup_daemon::plan_backup_daemon;
//! use pg_deploy_plan::storage::ProvisionMode;
//!
//! let Ok(config) = load_toml_file(std::path::Path::new("pgctl.toml")) else {
//!     return;
//! };
//! let plan = plan_backup_daemon(&config, ProvisionMode::Update);
//! println!("{}", plan.to_json_pretty());
//! ```

#![forbid(unsafe_code)]

use serde::Serialize;

use pg_deploy_config::validate::is_secret_reference;
use pg_deploy_config::{BackupEngine, DatabaseTlsMode, PgctlConfig, Role};

use crate::metrics::metrics_bind_for;
use crate::storage::model::{
    ProvisionFinding, ProvisionHost, ProvisionMode, ProvisionPlan, ProvisionStep, ProvisionTarget,
    RestartPolicy, ScriptSpec, StepApply, StepKind, VerifyExpect, PROVISION_PLAN_SCHEMA,
};
use crate::storage::postgres::{
    disable_main_cluster_script, pgdg_repository_script, postgres_common_packages,
};
use crate::storage::render::shell_quote;
use crate::storage::sha256_hex;
use crate::storage::steps::{file_step, packages_step, probe_step, script_step, verify_step};
use crate::systemd::{credentials_for, render_systemd_unit_with_options, Credential, UnitOptions};

/// JSON schema id of a rendered backup-daemon plan.
pub const BACKUP_DAEMON_PLAN_SCHEMA: &str = "pgctl.backup-daemon-plan/v1";

/// systemd service name of the daemon (matches `pg-deploy-plan::plan`).
pub const SERVICE_NAME: &str = "pg-backup-daemon";

/// Unprivileged service account.
pub const SERVICE_USER: &str = "pgbackup";

/// Service account the WAL-G engine must run as (GAP-022): WAL-G reads a 0700 PGDATA over the
/// local socket, so a co-located WAL-G daemon cannot run as the unprivileged `pgbackup` account.
pub const WALG_SERVICE_USER: &str = "postgres";

/// Credential id of the S3 access key inside the unit.
pub const S3_ACCESS_KEY_CREDENTIAL_ID: &str = "backup-s3-access-key";

/// Credential id of the S3 secret key inside the unit.
pub const S3_SECRET_KEY_CREDENTIAL_ID: &str = "backup-s3-secret-key";

/// File name of the S3 access key under `/etc/pg/credentials/<service>/`.
pub const S3_ACCESS_KEY_FILE: &str = "backup_s3_access_key";

/// File name of the S3 secret key under `/etc/pg/credentials/<service>/`.
pub const S3_SECRET_KEY_FILE: &str = "backup_s3_secret_key";

/// Default secret-store name of the S3 access key.
pub const DEFAULT_S3_ACCESS_SECRET: &str = "backup_s3_access_key";

/// Default secret-store name of the S3 secret key.
pub const DEFAULT_S3_SECRET_SECRET: &str = "backup_s3_secret_key";

/// Credential file carrying the primary/owner password.
pub const PG_PRIMARY_PASSWORD_FILE: &str = "pg_primary_password";

/// Credential file carrying the replication password.
pub const PG_REPLICATION_PASSWORD_FILE: &str = "pg_replication_password";

/// Credential file carrying the audit writer password.
pub const PG_AUDIT_PASSWORD_FILE: &str = "pg_audit_password";

/// Default secret-store name of the primary/owner password.
pub const DEFAULT_PG_PRIMARY_SECRET: &str = "PG_DB_PASSWORD";

/// Default secret-store name of the replication password.
pub const DEFAULT_PG_REPLICATION_SECRET: &str = "PG_REPLICATION_PASSWORD";

/// Default secret-store name of the audit writer password.
pub const DEFAULT_PG_AUDIT_SECRET: &str = "AUDIT_DB_PASSWORD";

/// State directory (catalog, repository, scratch).
pub const STATE_DIR: &str = "/var/lib/pg-backup";

/// Private WAL spool of the `pg_receivewal` supervisor (0700).
pub const WAL_SPOOL_DIR: &str = "/var/lib/pg-backup/wal-spool";

/// Directory of the non-secret daemon environment file (matches the base unit
/// `EnvironmentFile=/etc/pg/pg-backup-daemon/config.env`).
pub const ENV_DIR: &str = "/etc/pg/pg-backup-daemon";

/// Non-secret environment file read by the base unit.
pub const ENV_PATH: &str = "/etc/pg/pg-backup-daemon/config.env";

/// Unit file path.
pub const UNIT_PATH: &str = "/etc/systemd/system/pg-backup-daemon.service";

/// Drop-in that replaces the base `ExecStart` with the credential-loading launcher.
pub const UNIT_DROPIN_DIR: &str = "/etc/systemd/system/pg-backup-daemon.service.d";

/// Drop-in file name inside [`UNIT_DROPIN_DIR`].
pub const UNIT_DROPIN_PATH: &str =
    "/etc/systemd/system/pg-backup-daemon.service.d/10-credentials.conf";

/// Launcher that exports the `LoadCredential` files and execs the daemon.
pub const LAUNCHER_PATH: &str = "/usr/local/libexec/pg-backup-daemon-start";

/// Release binary of the daemon.
pub const DAEMON_BINARY: &str = "/opt/pg/current/bin/backup-daemon-rs";

/// Release binary of the standalone WAL fetch helper.
pub const WAL_FETCH_BINARY: &str = "/opt/pg/current/bin/wal-fetch";

/// Codes owned by this plan.
pub mod codes {
    /// The WAL-G engine has no pinned release checksum.
    pub const WALG_CHECKSUM: &str = "PROVISION_BACKUP_DAEMON_WALG_CHECKSUM";
    /// No backup encryption key reference is configured.
    pub const ENCRYPTION_KEY: &str = "PROVISION_BACKUP_DAEMON_ENCRYPTION_KEY";
    /// A writable path of the daemon lies outside the unit's `ReadWritePaths`.
    pub const WRITABLE_PATH: &str = "PROVISION_BACKUP_DAEMON_WRITABLE_PATH";
    /// WAL-G needs the `postgres` account to read PGDATA; a non-primary host cannot satisfy it.
    pub const WALG_COLOCATION: &str = "PROVISION_BACKUP_DAEMON_WALG_COLOCATION";
    /// An S3 access/secret reference is a literal instead of `secret:<name>`.
    pub const S3_CREDENTIALS: &str = "PROVISION_BACKUP_DAEMON_S3_CREDENTIALS";
}

/// Complete desired-state plan for the backup daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupDaemonPlan {
    /// JSON schema id ([`BACKUP_DAEMON_PLAN_SCHEMA`]).
    pub schema: &'static str,
    /// Generator and version.
    pub generator: &'static str,
    /// Deployment environment.
    pub environment: String,
    /// Fresh or update mode.
    pub mode: ProvisionMode,
    /// Deterministic SHA-256 fingerprint of this plan.
    pub fingerprint: String,
    /// Blocking and advisory findings.
    pub findings: Vec<ProvisionFinding>,
    /// Operator notes.
    pub notes: Vec<String>,
    /// Planned host steps (`None` when no backup host exists).
    pub host: Option<ProvisionHost>,
}

impl BackupDaemonPlan {
    /// True when any finding is a blocking error.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.findings.iter().any(ProvisionFinding::is_error)
    }

    /// Pretty-printed redacted JSON representation.
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        let value = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
        let value = crate::storage::redact::redact_value(&value);
        serde_json::to_string_pretty(&value)
            .unwrap_or_else(|_| "{\"schema\":\"pgctl.backup-daemon-plan/v1\"}".to_owned())
    }

    /// Convert to the generic [`ProvisionPlan`] consumed by the D5 executor.
    ///
    /// The plan carries [`ProvisionTarget::BackupDaemon`], so its convergence markers live under
    /// `provision/backup-daemon/` and cannot collide with a MinIO or object-storage plan on the
    /// same host.
    #[must_use]
    pub fn to_provision_plan(&self) -> ProvisionPlan {
        ProvisionPlan {
            schema: PROVISION_PLAN_SCHEMA,
            generator: self.generator,
            environment: self.environment.clone(),
            target: ProvisionTarget::BackupDaemon,
            mode: self.mode,
            fingerprint: self.fingerprint.clone(),
            findings: self.findings.clone(),
            hosts: self.host.iter().cloned().collect(),
            notes: self.notes.clone(),
        }
    }
}

/// Service account the daemon runs as, selected from the backup engine.
///
/// Port of GAP-022: WAL-G must read the primary's `0700` PGDATA (and connect over its socket), so
/// a WAL-G deployment runs as `postgres`; the pg-native engine and Barman own their state under
/// `/var/lib/pg-backup` and run as the unprivileged `pgbackup` account.
#[must_use]
pub fn service_user(config: &PgctlConfig) -> &'static str {
    if config.backup.engine.effective() == BackupEngine::WalG {
        WALG_SERVICE_USER
    } else {
        SERVICE_USER
    }
}

/// Group of [`service_user`] (each service account is its own group).
#[must_use]
pub fn service_group(config: &PgctlConfig) -> &'static str {
    service_user(config)
}

/// True when the daemon needs S3 credentials: any engine with an endpoint and a bucket
/// configured (the same condition [`render_env_file`] uses to emit the S3 keys).
///
/// `pg-native` keeps its artifacts in the encrypted local repository by default, but it also
/// mirrors them to the S3 tier when one is configured, so it needs the same pair of credentials
/// as `wal-g`/`barman`.
#[must_use]
pub fn s3_credentials_enabled(config: &PgctlConfig) -> bool {
    config
        .backup
        .endpoint
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        && config
            .backup
            .bucket
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
}

/// Secret-store names of the S3 access and secret keys, in that order.
///
/// A `secret:<name>` reference is honoured; a literal value never reaches a plan and resolves to
/// the documented default name (the plan reports it as a blocking finding when the document is
/// invalid). The names are labels; the values are read from the store at apply time.
#[must_use]
pub fn s3_secret_names(config: &PgctlConfig) -> (String, String) {
    let access = secret_name(
        config.backup.access_key.as_deref(),
        DEFAULT_S3_ACCESS_SECRET,
    );
    let secret = secret_name(
        config.backup.secret_key.as_deref(),
        DEFAULT_S3_SECRET_SECRET,
    );
    (access, secret)
}

fn secret_name(reference: Option<&str>, default_name: &str) -> String {
    match reference {
        Some(raw) if is_secret_reference(raw) => raw
            .trim()
            .strip_prefix("secret:")
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(default_name)
            .to_owned(),
        _ => default_name.to_owned(),
    }
}

/// Secret-store names for the daemon's PostgreSQL passwords.
///
/// The values are never rendered into the environment file: the launcher reads the matching
/// `LoadCredential` files and exports them as `PG_PRIMARY_PASSWORD`, `PG_REPLICATION_PASSWORD`
/// and `PG_AUDIT_PASSWORD` before exec, the same way the S3 key pair is handled.
#[must_use]
pub fn pg_secret_names(config: &PgctlConfig) -> (String, Option<String>, Option<String>) {
    let primary = secret_name(
        config.database.owner_password.as_deref(),
        DEFAULT_PG_PRIMARY_SECRET,
    );
    let replication = config.database.replication_password.as_deref().map(|_| {
        secret_name(
            config.database.replication_password.as_deref(),
            DEFAULT_PG_REPLICATION_SECRET,
        )
    });
    let audit = config
        .audit_database
        .password
        .as_deref()
        .filter(|_| !config.audit_database.name.trim().is_empty())
        .map(|_| {
            secret_name(
                config.audit_database.password.as_deref(),
                DEFAULT_PG_AUDIT_SECRET,
            )
        });
    (primary, replication, audit)
}

/// Credentials the daemon needs: the five static ones plus the S3 pair when configured.
///
/// `service_name` is the planned service (`pg-backup-daemon`, or a suffixed instance); the files
/// are placed under `/etc/pg/credentials/<service_name>/` and referenced by `LoadCredential=`.
#[must_use]
pub fn credentials(config: &PgctlConfig, service_name: &str) -> Vec<Credential> {
    let mut credentials = credentials_for(service_name);
    if s3_credentials_enabled(config) {
        credentials.push(Credential::new(
            S3_ACCESS_KEY_CREDENTIAL_ID,
            service_name,
            S3_ACCESS_KEY_FILE,
        ));
        credentials.push(Credential::new(
            S3_SECRET_KEY_CREDENTIAL_ID,
            service_name,
            S3_SECRET_KEY_FILE,
        ));
    }
    // A managed cluster's `pg_hba.conf` requires the matching client leaf (CN = role) on the
    // owner line. The daemon connects as the owner role, so it presents that leaf too; the audit
    // writer rule is `verify-ca`, which accepts the same CA-signed certificate.
    if config.database.is_managed()
        && config.database.effective_tls_mode() == DatabaseTlsMode::Managed
    {
        let owner = db_role_leaf(&config.database.owner_role);
        credentials.push(Credential::new(
            "db-owner-cert",
            service_name,
            &format!("{owner}.crt"),
        ));
        credentials.push(Credential::new(
            "db-owner-key",
            service_name,
            &format!("{owner}.key"),
        ));
        if !config.audit_database.name.trim().is_empty() {
            let audit = db_role_leaf(&config.audit_database.user);
            credentials.push(Credential::new(
                "db-audit-cert",
                service_name,
                &format!("{audit}.crt"),
            ));
            credentials.push(Credential::new(
                "db-audit-key",
                service_name,
                &format!("{audit}.key"),
            ));
        }
    }
    // The daemon talks to PostgreSQL over TCP as the owner/replication/audit roles. Their
    // passwords are delivered as LoadCredential files and exported by the launcher, never written
    // to `config.env`.
    if config.database.owner_password.is_some() {
        credentials.push(Credential::new(
            "pg-primary-password",
            service_name,
            PG_PRIMARY_PASSWORD_FILE,
        ));
    }
    if config.database.replication_password.is_some() {
        credentials.push(Credential::new(
            "pg-replication-password",
            service_name,
            PG_REPLICATION_PASSWORD_FILE,
        ));
    }
    if !config.audit_database.name.trim().is_empty() && config.audit_database.password.is_some() {
        credentials.push(Credential::new(
            "pg-audit-password",
            service_name,
            PG_AUDIT_PASSWORD_FILE,
        ));
    }
    // Restore drills decrypt sampled vault objects and verify object-storage parity, so the
    // daemon needs BOTH per-plane KEK keyrings (as separate credential files, never one aliased
    // value) and the matching per-plane mTLS client leaves. The backup identity is authorized for
    // both planes, but each plane is addressed with its own certificate.
    if config.services.object_storage.enabled {
        if !config.object_storage.allow_insecure_http {
            credentials.push(Credential::new(
                "obj-live-client-cert",
                service_name,
                "object-storage-live-client.crt",
            ));
            credentials.push(Credential::new(
                "obj-live-client-key",
                service_name,
                "object-storage-live-client.key",
            ));
            credentials.push(Credential::new(
                "obj-sandbox-client-cert",
                service_name,
                "object-storage-sandbox-client.crt",
            ));
            credentials.push(Credential::new(
                "obj-sandbox-client-key",
                service_name,
                "object-storage-sandbox-client.key",
            ));
        }
        credentials.push(Credential::new(
            crate::object_storage::LIVE_KEK_FILE,
            service_name,
            crate::object_storage::LIVE_KEK_FILE,
        ));
        credentials.push(Credential::new(
            crate::object_storage::SANDBOX_KEK_FILE,
            service_name,
            crate::object_storage::SANDBOX_KEK_FILE,
        ));
    }
    // The pre-migration trigger runs on the backup host and calls the daemon's own control plane.
    // Installing the client leaf here keeps the trigger independent of the legacy
    // `/var/lib/pg-backup/shared/certs` copy.
    credentials.push(Credential::new(
        "backup-client-cert",
        service_name,
        "backup-client.crt",
    ));
    credentials.push(Credential::new(
        "backup-client-key",
        service_name,
        "backup-client.key",
    ));
    credentials
}

/// File names of the S3 credentials, in unit order (`backup_s3_access_key`, ...).
#[must_use]
pub fn s3_credential_files() -> [&'static str; 2] {
    [S3_ACCESS_KEY_FILE, S3_SECRET_KEY_FILE]
}

/// Build the pure, deterministic backup-daemon provisioning plan.
#[must_use]
pub fn plan_backup_daemon(config: &PgctlConfig, mode: ProvisionMode) -> BackupDaemonPlan {
    let mut plan = BackupDaemonPlan {
        schema: BACKUP_DAEMON_PLAN_SCHEMA,
        generator: crate::storage::GENERATOR,
        environment: config.deployment.environment.as_str().to_owned(),
        mode,
        fingerprint: String::new(),
        findings: Vec::new(),
        notes: Vec::new(),
        host: None,
    };

    let desired = crate::plan::plan(config);
    let Some(service) = desired.service(SERVICE_NAME) else {
        plan.findings.push(ProvisionFinding::error(
            crate::storage::codes::HOST_MISSING,
            "hosts",
            "the backup daemon requires a host with role = \"backup\"",
        ));
        plan.fingerprint = fingerprint(&plan);
        return plan;
    };
    let address = config
        .hosts
        .iter()
        .find(|host| host.name == service.host && host.has_role(Role::Backup))
        .map(|host| {
            if host.private_ip.is_empty() {
                host.address.clone()
            } else {
                host.private_ip.clone()
            }
        })
        .unwrap_or_default();
    if service.host.is_empty() || service.host == "unassigned" || address.is_empty() {
        plan.findings.push(ProvisionFinding::error(
            crate::storage::codes::HOST_MISSING,
            "hosts",
            "the backup daemon requires a host with role = \"backup\"",
        ));
        plan.fingerprint = fingerprint(&plan);
        return plan;
    }

    let backup = &config.backup;
    let engine = backup.engine.effective();
    if engine == BackupEngine::WalG && backup.walg_sha256.as_deref().is_none_or(str::is_empty) {
        plan.findings.push(ProvisionFinding::error(
            codes::WALG_CHECKSUM,
            "backup.walg_sha256",
            "the wal-g engine needs a pinned release checksum (backup.walg_sha256)",
        ));
    }
    if engine == BackupEngine::WalG {
        let primary = config
            .hosts
            .iter()
            .find(|host| host.has_role(Role::PgPrimary));
        match primary {
            Some(primary) if primary.name == service.host => {
                plan.notes.push(
                    "wal-g is co-located with the primary: the daemon unit runs as postgres (GAP-022), not pgbackup"
                        .to_owned(),
                );
            }
            Some(primary) => plan.findings.push(ProvisionFinding::error(
                codes::WALG_COLOCATION,
                "backup.engine",
                format!(
                    "wal-g reads a 0700 PGDATA as the postgres account, so the daemon must run on the primary ({}); it is planned on {}",
                    primary.name, service.host
                ),
            )),
            None => plan.findings.push(ProvisionFinding::error(
                codes::WALG_COLOCATION,
                "backup.engine",
                "wal-g needs a planned PostgreSQL primary host (pg-primary) to read PGDATA; use the pg-native or barman engine for an external database",
            )),
        }
    }
    if s3_credentials_enabled(config) {
        for (path, reference) in [
            ("backup.access_key", config.backup.access_key.as_deref()),
            ("backup.secret_key", config.backup.secret_key.as_deref()),
        ] {
            match reference {
                Some(raw) if is_secret_reference(raw) => {}
                Some(_) => plan.findings.push(ProvisionFinding::error(
                    codes::S3_CREDENTIALS,
                    path,
                    "must be a secret:<name> reference: plaintext credentials never belong in pgctl.toml, a unit or an environment file",
                )),
                None if config.is_production() => plan.findings.push(ProvisionFinding::error(
                    codes::S3_CREDENTIALS,
                    path,
                    format!(
                        "is required when the backup daemon uses S3 (expected secret:{DEFAULT_S3_ACCESS_SECRET})"
                    ),
                )),
                None => plan.findings.push(ProvisionFinding::warning(
                    codes::S3_CREDENTIALS,
                    path,
                    format!(
                        "unset; defaulting the LoadCredential source to secret:{DEFAULT_S3_ACCESS_SECRET}"
                    ),
                )),
            }
        }
    }
    if backup.encryption_key.as_deref().is_none_or(str::is_empty) {
        plan.findings.push(ProvisionFinding::error(
            codes::ENCRYPTION_KEY,
            "backup.encryption_key",
            "the daemon refuses to start without BACKUP_ENCRYPTION_KEY_HEX; set backup.encryption_key = \"secret:<name>\" so the PKI/secrets step can place the backup-key credential",
        ));
    }
    for (path, value) in [
        ("backup.catalog_path", backup.catalog_path.as_str()),
        ("backup.local_repo", backup.local_repo.as_str()),
        ("backup.scratch_dir", backup.scratch_dir.as_str()),
    ]
    .into_iter()
    .chain(
        backup
            .scratch_audit_dir
            .as_deref()
            .map_or(Vec::new(), |value| {
                vec![("backup.scratch_audit_dir", value)]
            }),
    ) {
        if value.is_empty() {
            continue;
        }
        if !under_state_dir(value) {
            plan.findings.push(ProvisionFinding::error(
                codes::WRITABLE_PATH,
                path,
                format!(
                    "'{value}' is outside {STATE_DIR}; the hardened unit only grants ReadWritePaths={STATE_DIR}, so the daemon cannot write it"
                ),
            ));
        }
    }

    let user = service_user(config);
    let group = service_group(config);
    let credentials = credentials(config, SERVICE_NAME);
    let metrics_bind = metrics_bind_for(config, &service.name);

    plan.notes.push(
        "mTLS control/WAL planes, the CRL and the backup key reach the daemon through systemd LoadCredential=; the environment file carries no secret"
            .to_owned(),
    );
    plan.notes.push(format!(
        "the daemon runs as {user} from the active release ({DAEMON_BINARY}); restore_command uses its `wal-fetch <target> %f %p` subcommand, while the standalone {WAL_FETCH_BINARY} helper reads plaintext/S3 archives and is not used for the sealed repository"
    ));
    plan.notes.push(format!(
        "{LAUNCHER_PATH} exports BACKUP_ENCRYPTION_KEY_HEX and the TLS paths from $CREDENTIALS_DIRECTORY; {UNIT_DROPIN_PATH} replaces the base ExecStart with it"
    ));
    if s3_credentials_enabled(config) {
        plan.notes.push(format!(
            "S3 keys arrive as LoadCredential files ({S3_ACCESS_KEY_FILE}, {S3_SECRET_KEY_FILE}) and the launcher exports BACKUP_PRIMARY_S3_ACCESS_KEY/BACKUP_PRIMARY_S3_SECRET_KEY from $CREDENTIALS_DIRECTORY; the unit and the environment file carry no value. WAL-G/Barman also receive the effective per-target prefixes (BACKUP_CORE_S3_PREFIX/BACKUP_AUDIT_S3_PREFIX); pg-native keeps its own key layout and omits them."
        ));
    }
    if let Some(bind) = metrics_bind.as_deref() {
        plan.notes.push(format!(
            "observability is enabled: the unit receives METRICS_BIND={bind} (loopback only, backup-daemon-rs)"
        ));
    }

    let env = render_env_file(config, service.port);
    let unit = render_systemd_unit_with_options(
        service,
        &UnitOptions {
            user: Some(user),
            group: Some(group),
            credentials: Some(credentials.as_slice()),
            metrics_bind: metrics_bind.as_deref(),
            ..UnitOptions::default()
        },
    );
    let launcher = render_launcher_script_for(config);
    let dropin = render_unit_dropin();
    let mut steps = vec![
        probe_step(
            "probe-service-account",
            format!("check whether the {user} service account exists"),
            format!(
                "id -u {} >/dev/null 2>&1 && echo present || echo absent",
                shell_quote(user)
            ),
        ),
        // The backup daemon shells out to the PostgreSQL 18 tools on its own host: continuous
        // WAL streaming (`pg_receivewal`), physical/logical backups (`pg_basebackup`, `psql`,
        // `pg_dump`, `pg_restore`, `pg_verifybackup`) and the scratch restore drill (`initdb`,
        // `pg_ctl`, `pg_controldata`). Install the pinned PGDG server/client packages, but
        // disable the implicit `main` cluster so the backup host never runs a stray database.
        script_step(
            "pgdg-repository",
            "configure the PGDG apt repository for PostgreSQL 18 tools",
            StepKind::Repository,
            true,
            pgdg_repository_script(),
            RestartPolicy::None,
            Vec::new(),
        ),
        {
            let (debian, arch) = postgres_common_packages();
            packages_step(
                "install-postgresql-common",
                "install postgresql-common so the implicit main cluster can be disabled",
                debian,
                arch,
            )
        },
        script_step(
            "disable-main-cluster",
            "disable Debian's automatic main cluster on the backup host",
            StepKind::Cluster,
            true,
            disable_main_cluster_script(),
            RestartPolicy::None,
            Vec::new(),
        ),
        packages_step(
            "install-postgresql-tools",
            "install PostgreSQL 18 server/client binaries for backup, WAL streaming and restore drills",
            &["postgresql-18", "postgresql-client-18"],
            &["postgresql"],
        ),
        verify_step(
            "verify-postgresql-tools",
            "PostgreSQL 18 backup/restore tools are installed",
            "test -x /usr/lib/postgresql/18/bin/psql \
             && test -x /usr/lib/postgresql/18/bin/pg_basebackup \
             && test -x /usr/lib/postgresql/18/bin/pg_receivewal \
             && test -x /usr/lib/postgresql/18/bin/pg_dump \
             && test -x /usr/lib/postgresql/18/bin/pg_restore \
             && test -x /usr/lib/postgresql/18/bin/initdb \
             && test -x /usr/lib/postgresql/18/bin/pg_ctl \
             && test -x /usr/lib/postgresql/18/bin/pg_controldata",
            VerifyExpect::ExitZero,
        ),
        script_step(
            "service-account",
            format!("create system user {user} with home {STATE_DIR}"),
            StepKind::ConfigFile,
            true,
            render_service_account_script_for(user, group),
            RestartPolicy::None,
            Vec::new(),
        ),
        script_step(
            "state-dirs",
            format!("create {STATE_DIR}, {WAL_SPOOL_DIR} (0700) and {ENV_DIR}"),
            StepKind::ConfigFile,
            true,
            render_dirs_script(config),
            RestartPolicy::None,
            Vec::new(),
        ),
        file_step(
            "env-file",
            format!("write {ENV_PATH} (root:{group}, 0640, no secrets)"),
            StepKind::ConfigFile,
            ENV_PATH,
            0o640,
            "root",
            group,
            env.clone(),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ),
        file_step(
            "launcher",
            format!("write {LAUNCHER_PATH} (loads credentials, execs the daemon)"),
            StepKind::ConfigFile,
            LAUNCHER_PATH,
            0o755,
            "root",
            "root",
            launcher.clone(),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ),
        file_step(
            "unit-dropin",
            format!("write {UNIT_DROPIN_PATH} (ExecStart override)"),
            StepKind::Unit,
            UNIT_DROPIN_PATH,
            0o644,
            "root",
            "root",
            dropin.clone(),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ),
        file_step(
            "unit-file",
            format!("write {UNIT_PATH} (hardened, LoadCredential)"),
            StepKind::Unit,
            UNIT_PATH,
            0o644,
            "root",
            "root",
            unit.clone(),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ),
        credentials_step(&credentials),
    ];

    let mut service_step = script_step(
        "service",
        format!("enable and start {SERVICE_NAME}"),
        StepKind::Service,
        true,
        render_apply_script(),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    );
    service_step.idempotency_check = format!(
        "service:{}:{SERVICE_NAME}:{}",
        sha256_hex(format!("{env}\n{unit}\n{launcher}\n{dropin}").as_bytes()),
        service.port
    );
    steps.push(service_step);

    steps.push(verify_step(
        "verify-unit-active",
        format!("{SERVICE_NAME} is active"),
        format!("systemctl is-active --quiet {}", shell_quote(SERVICE_NAME)),
        VerifyExpect::ExitZero,
    ));
    steps.push(verify_step(
        "verify-state-dir-writable",
        format!("{user} can write {STATE_DIR}"),
        format!(
            "sudo -u {} test -w {}",
            shell_quote(user),
            shell_quote(STATE_DIR)
        ),
        VerifyExpect::ExitZero,
    ));
    steps.push(verify_step(
        "verify-wal-fetch",
        format!("{WAL_FETCH_BINARY} is installed"),
        format!("test -x {}", shell_quote(WAL_FETCH_BINARY)),
        VerifyExpect::ExitZero,
    ));
    steps.push(verify_step(
        "verify-port-listening",
        format!("the daemon listens on port {}", service.port),
        format!("ss -ltn 'sport = :{}' | grep -q LISTEN", service.port),
        VerifyExpect::ExitZero,
    ));

    plan.host = Some(ProvisionHost {
        id: service.host.clone(),
        address,
        role: "backup".to_owned(),
        service: SERVICE_NAME.to_owned(),
        port: service.port,
        cluster: None,
        steps,
    });
    plan.fingerprint = fingerprint(&plan);
    plan
}

/// Credentials delivered to the daemon (id, file) for operators and tests.
#[must_use]
pub fn credential_ids() -> Vec<String> {
    credentials_for(SERVICE_NAME)
        .into_iter()
        .map(|credential| credential.id)
        .collect()
}

/// Credentials of one planned instance, including the S3 pair when configured.
#[must_use]
pub fn credential_ids_for(config: &PgctlConfig, service_name: &str) -> Vec<String> {
    credentials(config, service_name)
        .into_iter()
        .map(|credential| credential.id)
        .collect()
}

/// Non-secret daemon environment (port of the TS `backup-daemon.env`).
///
/// The Rust daemon reads these keys through `Env`; the encryption key and the TLS material are
/// exported by [`render_launcher_script`] from `$CREDENTIALS_DIRECTORY`, so no secret is ever
/// written here.
#[must_use]
pub fn render_env_file(config: &PgctlConfig, port: u16) -> String {
    let backup = &config.backup;
    let bind_host = daemon_bind_host(config);
    let mut lines = vec![
        "# managed by pgctl, do not edit (no secrets live in this file)".to_owned(),
        format!("BACKUP_ENGINE_MODE={}", backup.engine.as_str()),
        format!("BACKUP_COMPRESSION={}", backup.compression.as_str()),
        format!("BACKUP_DAEMON_PORT={port}"),
        format!("BACKUP_DAEMON_BIND_HOST={bind_host}"),
        format!(
            "BACKUP_ALLOW_INSECURE_HTTP={}",
            if backup.allow_insecure_http {
                "true"
            } else {
                "false"
            }
        ),
        format!("BACKUP_CATALOG_PATH={}", backup.catalog_path),
        format!("BACKUP_LOCAL_REPO_DIR={}", backup.local_repo),
        format!("BACKUP_SCRATCH_DIR={}", backup.scratch_dir),
        format!("BACKUP_SCRATCH_PORT={}", backup.scratch_port),
        format!("BACKUP_SCRATCH_AUDIT_PORT={}", backup.scratch_audit_port),
        format!(
            "BACKUP_RETENTION_FULL_COUNT={}",
            backup.retention.full_count
        ),
        format!("BACKUP_RETENTION_WAL_DAYS={}", backup.retention.wal_days),
        format!("BACKUP_FULL_CRON={}", backup.schedule.full),
        format!("BACKUP_DELTA_CRON={}", backup.schedule.incremental),
        format!("BACKUP_DRILL_CRON={}", backup.schedule.drill),
        format!(
            "BACKUP_ALLOWED_CLIENT_CNS={}",
            backup.allowed_client_cns.join(",")
        ),
        format!("BACKUP_WAL_CLIENT_CNS={}", backup.wal_client_cns.join(",")),
        format!("SCHEDULER_ENABLED={}", backup.scheduler_enabled),
        format!("SCHEDULER_TICK_MS={}", backup.scheduler_tick_ms),
        format!("BACKUP_COMMAND_TIMEOUT_MS={}", backup.command_timeout_ms),
        format!("BACKUP_ALERT_LAG_SECONDS={}", backup.alert_lag_seconds),
        format!("BACKUP_WAL_SPOOL_DIR={WAL_SPOOL_DIR}"),
        // The daemon implements `wal-fetch <target> %f %p` and decrypts the sealed repository.
        // `/opt/pg/current/bin/wal-fetch` is the standalone plaintext/S3 helper with a different
        // argument list; pointing this variable at it without WAL_FETCH_TARGET is refused at
        // restore time instead of writing a restore_command that can never succeed.
        "# WAL_FETCH_BIN must implement `wal-fetch <postgres_core|audit_db> %f %p`".to_owned(),
        format!("WAL_FETCH_BIN={DAEMON_BINARY}"),
    ];
    // PostgreSQL endpoints the daemon backs up and drills. Passwords are credential files
    // exported by the launcher; every value here is non-secret.
    let backup_host = config.hosts_with_role(Role::Backup).first().copied();
    let primary_host = endpoint_address(config, Role::PgPrimary, backup_host)
        .or_else(|| config.database.host.clone())
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    let audit_host = endpoint_address(config, Role::AuditDb, backup_host)
        .unwrap_or_else(|| primary_host.clone());
    let owner_role = non_empty_or(&config.database.owner_role, "postgres");
    let replication_role = non_empty_or(&config.database.replication_role, owner_role);
    let primary_db = config.database.name.as_str();
    let audit_user = non_empty_or(&config.audit_database.user, "gw_audit_writer");
    let audit_db = non_empty_or(&config.audit_database.name, "pg_audit_db");
    let sslmode = config.database.effective_sslmode();
    lines.push(format!("PG_PRIMARY_HOST={primary_host}"));
    lines.push(format!(
        "PG_PRIMARY_PORT={port}",
        port = config.database.port
    ));
    lines.push(format!("PG_PRIMARY_USER={owner_role}"));
    lines.push(format!("PG_PRIMARY_DB_NAME={primary_db}"));
    lines.push(format!("PG_AUDIT_HOST={audit_host}"));
    lines.push(format!("PG_AUDIT_PORT={port}", port = config.database.port));
    lines.push(format!("PG_AUDIT_USER={audit_user}"));
    lines.push(format!("PG_AUDIT_DB_NAME={audit_db}"));
    lines.push(format!("PG_REPLICATION_USER={replication_role}"));
    lines.push(format!("PG_SSLMODE={sslmode}"));
    // External TLS uses the operator's material; managed TLS gets the internal CA and the role
    // leaves through LoadCredential exports in the launcher. `off` adds nothing.
    if config.database.effective_tls_mode() == DatabaseTlsMode::External {
        for (key, value) in [
            ("PGSSLROOTCERT", config.database.ca_cert.as_deref()),
            ("PGSSLCERT", config.database.client_cert.as_deref()),
            ("PGSSLKEY", config.database.client_key.as_deref()),
        ] {
            if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
                lines.push(format!("{key}={value}"));
            }
        }
    }
    let replica_port = config.database.port;
    let replicas: Vec<String> = config
        .hosts_with_role(Role::PgReplica)
        .iter()
        .filter_map(|host| {
            let address = host_address_of(host)?;
            let address = if address.contains(':') {
                format!("[{address}]")
            } else {
                address
            };
            Some(format!("{address}:{replica_port}"))
        })
        .collect();
    if !replicas.is_empty() {
        lines.push(format!("PG_REPLICA_NODES={}", replicas.join(",")));
    }
    if let Some(data_dir) = config.database.pg_data_dir.as_deref() {
        if !data_dir.trim().is_empty() {
            lines.push(format!("PG_DATA_DIR={data_dir}"));
        }
    }
    if let Some(data_dir) = config.database.pg_audit_data_dir.as_deref() {
        if !data_dir.trim().is_empty() {
            lines.push(format!("PG_AUDIT_DATA_DIR={data_dir}"));
        }
    }
    if config.services.object_storage.enabled {
        let settings = crate::object_storage::ObjectStorageSettings::resolve(config);
        let object = crate::object_storage::render_core_env(&settings);
        for key in [
            "OBJECT_STORAGE_DAEMON_URL",
            "OBJECT_STORAGE_ALLOW_INSECURE_HTTP",
            "OBJECT_STORAGE_ACTIVE_KEK_VERSION",
            "OBJECT_STORAGE_ROOT_DIR",
        ] {
            if let Some(value) = object.get(key) {
                lines.push(format!("{key}={value}"));
            }
        }
        // D-27: back up and drill both execution planes independently. The SANDBOX database
        // carries its own `storage_objects` rows and manifest/escrow under `object-storage/sandbox/`;
        // it shares the primary PostgreSQL cluster owner credentials and the plane-scoped daemon
        // endpoint. The launcher exports each plane's own KEK credential file into its explicit
        // per-plane variable; the two planes never share key material or a credential value.
        lines.push("OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX".to_owned());
        lines.push(format!(
            "BACKUP_SANDBOX_PG_DB_NAME={}",
            config.sandbox.db_name.trim()
        ));
        lines.push(format!("BACKUP_SANDBOX_PG_HOST={primary_host}"));
        lines.push(format!("BACKUP_SANDBOX_PG_PORT={}", config.database.port));
        lines.push(format!("BACKUP_SANDBOX_PG_USER={owner_role}"));
    }
    if let Some(bind) = metrics_bind_for(config, SERVICE_NAME) {
        lines.push(format!("{}={bind}", crate::metrics::METRICS_BIND_ENV));
    }
    if let Some(scratch_audit) = backup.scratch_audit_dir.as_deref() {
        if !scratch_audit.trim().is_empty() {
            lines.push(format!("BACKUP_SCRATCH_AUDIT_DIR={scratch_audit}"));
        }
    }
    if backup.engine.effective() == BackupEngine::WalG {
        lines.push(format!("BACKUP_WALG_BIN={}", backup.walg_bin));
    }
    if let Some(endpoint) = backup.endpoint.as_deref() {
        lines.push(format!("BACKUP_PRIMARY_S3_ENDPOINT={endpoint}"));
    }
    if let Some(bucket) = backup.bucket.as_deref() {
        lines.push(format!(
            "BACKUP_PRIMARY_S3_BUCKET={}",
            crate::minio::s3_bucket_name(bucket)
        ));
    }
    // WAL-G and Barman consume these prefixes as their repository roots. The pg-native engine
    // keeps its own `backups/<target>/` and `wal/<target>/` key layout under the bucket and has no
    // per-target prefix setting, so the keys are omitted there instead of advertising an ignored
    // knob. The effective value (configured, or the daemon's `<bucket>/<suffix>` default) is
    // forwarded for the engines that read it.
    if backup.engine.effective() != BackupEngine::PgNative {
        if let Some(prefix) = effective_s3_prefix(
            backup.bucket.as_deref(),
            &backup.core_s3_prefix,
            "postgres_core",
        ) {
            lines.push(format!("BACKUP_CORE_S3_PREFIX={prefix}"));
        }
        if let Some(prefix) = effective_s3_prefix(
            backup.bucket.as_deref(),
            &backup.audit_s3_prefix,
            "audit_db",
        ) {
            lines.push(format!("BACKUP_AUDIT_S3_PREFIX={prefix}"));
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

/// The prefix a target uses: the configured one, otherwise the daemon's `<bucket>/<suffix>`
/// default (the same derivation `backup-daemon-rs` applies when the variable is absent).
fn effective_s3_prefix(bucket: Option<&str>, configured: &str, suffix: &str) -> Option<String> {
    let configured = configured.trim();
    if !configured.is_empty() {
        return Some(configured.to_owned());
    }
    let bucket = bucket?.trim();
    if bucket.is_empty() {
        return None;
    }
    Some(format!("{}/{suffix}", crate::minio::s3_bucket_name(bucket)))
}

/// PostgreSQL endpoint for the daemon: loopback when the tier is on the backup host (the
/// `pg_hba.conf` loopback rule accepts the role certificate and the server certificate carries
/// loopback SANs), otherwise the tier's private address.
fn endpoint_address(
    config: &PgctlConfig,
    role: Role,
    backup_host: Option<&pg_deploy_config::Host>,
) -> Option<String> {
    let host = config.hosts_with_role(role).first().copied()?;
    if backup_host.is_some_and(|backup| backup.name == host.name) {
        Some("127.0.0.1".to_owned())
    } else {
        host_address_of(host)
    }
}

fn host_address_of(host: &pg_deploy_config::Host) -> Option<String> {
    let value = if host.private_ip.trim().is_empty() {
        host.address.trim()
    } else {
        host.private_ip.trim()
    };
    (!value.is_empty()).then(|| value.to_owned())
}

fn non_empty_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value.trim()
    }
}

/// Catalogue/credential file stem of a database role's client leaf (`db-role-<role>`).
fn db_role_leaf(role: &str) -> String {
    format!(
        "db-role-{}",
        role.trim().to_ascii_lowercase().replace('_', "-")
    )
}

/// Bind address of the daemon: `backup.daemon_bind_host` or the backup host's private IP.
#[must_use]
pub fn daemon_bind_host(config: &PgctlConfig) -> String {
    let configured = config.backup.daemon_bind_host.trim();
    if !configured.is_empty() {
        return configured.to_owned();
    }
    config
        .hosts
        .iter()
        .find(|host| host.has_role(Role::Backup))
        .map(|host| {
            if host.private_ip.trim().is_empty() {
                host.address.clone()
            } else {
                host.private_ip.clone()
            }
        })
        .unwrap_or_else(|| "127.0.0.1".to_owned())
}

/// Launcher that exports the `LoadCredential` material and execs the daemon.
///
/// The static form (no S3): used by tests and by callers that have no document. `pgctl` always
/// renders [`render_launcher_script_for`] so an S3 deployment exports its key pair too.
#[must_use]
pub fn render_launcher_script() -> String {
    render_launcher_script_with_s3(false)
}

/// Launcher for one document: adds the S3 exports when the daemon is configured for S3 and uses
/// the document's database TLS posture for the libpq certificate environment.
#[must_use]
pub fn render_launcher_script_for(config: &PgctlConfig) -> String {
    render_launcher_script_for_with_s3(config, s3_credentials_enabled(config))
}

/// Launcher for one document with an explicit S3 switch (used by `pgctl service install`).
#[must_use]
pub fn render_launcher_script_for_with_s3(config: &PgctlConfig, s3: bool) -> String {
    render_launcher_script_for_tls(s3, &database_tls_exports(&config.database))
}

/// The libpq certificate exports for one TLS posture.
///
/// Managed clusters point at the internal `tls-ca` credential and the owner leaf. External TLS and
/// `off` export nothing here: the non-secret daemon environment carries the operator's absolute
/// certificate paths, and the launcher must not overwrite them (or the operator's own `PGSSL*`
/// environment) with the internal CA.
fn database_tls_exports(database: &pg_deploy_config::Database) -> String {
    match database.effective_tls_mode() {
        DatabaseTlsMode::Managed => "export PGSSLROOTCERT=\"$CREDENTIALS_DIRECTORY/tls-ca\"\n\
if [ -r \"$CREDENTIALS_DIRECTORY/db-owner-cert\" ] && [ -r \"$CREDENTIALS_DIRECTORY/db-owner-key\" ]; then\n\
  export PGSSLCERT=\"$CREDENTIALS_DIRECTORY/db-owner-cert\"\n\
  export PGSSLKEY=\"$CREDENTIALS_DIRECTORY/db-owner-key\"\n\
fi\n"
        .to_owned(),
        DatabaseTlsMode::External | DatabaseTlsMode::Off => String::new(),
    }
}

/// Launcher with an explicit S3 switch (no document): keeps the managed TLS exports so the
/// historical `pgctl service install` path is unchanged.
#[must_use]
pub fn render_launcher_script_with_s3(s3: bool) -> String {
    render_launcher_script_for_tls(
        s3,
        "export PGSSLROOTCERT=\"$CREDENTIALS_DIRECTORY/tls-ca\"\n\
if [ -r \"$CREDENTIALS_DIRECTORY/db-owner-cert\" ] && [ -r \"$CREDENTIALS_DIRECTORY/db-owner-key\" ]; then\n\
  export PGSSLCERT=\"$CREDENTIALS_DIRECTORY/db-owner-cert\"\n\
  export PGSSLKEY=\"$CREDENTIALS_DIRECTORY/db-owner-key\"\n\
fi\n",
    )
}

fn render_launcher_script_for_tls(s3: bool, tls_exports: &str) -> String {
    let s3_exports = if s3 {
        format!(
            "export BACKUP_PRIMARY_S3_ACCESS_KEY=\"$(cat \"$CREDENTIALS_DIRECTORY/{S3_ACCESS_KEY_CREDENTIAL_ID}\")\"\n\
export BACKUP_PRIMARY_S3_SECRET_KEY=\"$(cat \"$CREDENTIALS_DIRECTORY/{S3_SECRET_KEY_CREDENTIAL_ID}\")\"\n"
        )
    } else {
        String::new()
    };
    format!(
        "#!/usr/bin/env bash\n\
# managed by pgctl {}, do not edit\n\
set -euo pipefail\n\
if [ -z \"${{CREDENTIALS_DIRECTORY:-}}\" ]; then\n\
  echo 'CREDENTIALS_DIRECTORY is not set; start the daemon through systemd' >&2\n\
  exit 1\n\
fi\n\
export BACKUP_ENCRYPTION_KEY_HEX=\"$(cat \"$CREDENTIALS_DIRECTORY/backup-key\")\"\n\
export BACKUP_DAEMON_CERT_PATH=\"$CREDENTIALS_DIRECTORY/tls-server-cert\"\n\
export BACKUP_DAEMON_KEY_PATH=\"$CREDENTIALS_DIRECTORY/tls-server-key\"\n\
export BACKUP_DAEMON_CA_CERT_PATH=\"$CREDENTIALS_DIRECTORY/tls-ca\"\n\
{tls_exports}\
for pair in pg-primary-password:PG_PRIMARY_PASSWORD pg-replication-password:PG_REPLICATION_PASSWORD pg-audit-password:PG_AUDIT_PASSWORD; do\n\
  file=\"${{pair%%:*}}\"; key=\"${{pair#*:}}\"\n\
  if [ -r \"$CREDENTIALS_DIRECTORY/$file\" ]; then\n\
    export \"$key=$(cat \"$CREDENTIALS_DIRECTORY/$file\")\"\n\
  fi\n\
done\n\
if [ -r \"$CREDENTIALS_DIRECTORY/object_storage_live_kek_keyring\" ]; then\n\
  export OBJECT_STORAGE_LIVE_KEK_KEYRING=\"$(cat \"$CREDENTIALS_DIRECTORY/object_storage_live_kek_keyring\")\"\n\
fi\n\
if [ -r \"$CREDENTIALS_DIRECTORY/object_storage_sandbox_kek_keyring\" ]; then\n\
  export OBJECT_STORAGE_SANDBOX_KEK_KEYRING=\"$(cat \"$CREDENTIALS_DIRECTORY/object_storage_sandbox_kek_keyring\")\"\n\
fi\n\
if [ -r \"$CREDENTIALS_DIRECTORY/obj-live-client-cert\" ] && [ -r \"$CREDENTIALS_DIRECTORY/obj-live-client-key\" ]; then\n\
  export OBJECT_STORAGE_LIVE_TLS_CA_PATH=\"$CREDENTIALS_DIRECTORY/tls-ca\"\n\
  export OBJECT_STORAGE_LIVE_TLS_CLIENT_CERT_PATH=\"$CREDENTIALS_DIRECTORY/obj-live-client-cert\"\n\
  export OBJECT_STORAGE_LIVE_TLS_CLIENT_KEY_PATH=\"$CREDENTIALS_DIRECTORY/obj-live-client-key\"\n\
fi\n\
if [ -r \"$CREDENTIALS_DIRECTORY/obj-sandbox-client-cert\" ] && [ -r \"$CREDENTIALS_DIRECTORY/obj-sandbox-client-key\" ]; then\n\
  export OBJECT_STORAGE_SANDBOX_TLS_CA_PATH=\"$CREDENTIALS_DIRECTORY/tls-ca\"\n\
  export OBJECT_STORAGE_SANDBOX_TLS_CLIENT_CERT_PATH=\"$CREDENTIALS_DIRECTORY/obj-sandbox-client-cert\"\n\
  export OBJECT_STORAGE_SANDBOX_TLS_CLIENT_KEY_PATH=\"$CREDENTIALS_DIRECTORY/obj-sandbox-client-key\"\n\
fi\n\
{s3_exports}exec {DAEMON_BINARY} serve\n",
        crate::storage::GENERATOR_VERSION
    )
}

/// Drop-in that replaces the base unit's `ExecStart` with [`render_launcher_script`].
#[must_use]
pub fn render_unit_dropin() -> String {
    format!(
        "# managed by pgctl, do not edit\n\
# LoadCredential= files are only readable by the unit; the launcher exports them before exec.\n\
[Service]\n\
ExecStart=\n\
ExecStart={LAUNCHER_PATH}\n"
    )
}

/// Step that proves every `LoadCredential` file exists before the unit starts.
fn credentials_step(credentials: &[Credential]) -> ProvisionStep {
    let mut script = String::from("set -euo pipefail\n");
    for credential in credentials {
        let quoted = shell_quote(&credential.path);
        script.push_str(&format!(
            "test -s {quoted} || {{ echo 'missing LoadCredential file {path}: run `pgctl pki issue` and install the secrets' >&2; exit 3; }}\n\
chown root:root {quoted}\n\
chmod 0400 {quoted}\n",
            path = credential.path
        ));
    }
    let check = format!("{}:credentials", sha256_hex(script.as_bytes()));
    ProvisionStep {
        id: "credentials".to_owned(),
        description:
            "verify the daemon LoadCredential files (TLS material, backup key and S3 keys)"
                .to_owned(),
        kind: StepKind::TlsMaterial,
        sensitive: true,
        restart: RestartPolicy::RestartIfChanged,
        idempotency_check: check,
        apply: StepApply::RunScript(ScriptSpec {
            privileged: true,
            script,
            secret_refs: Vec::new(),
        }),
    }
}

fn under_state_dir(path: &str) -> bool {
    let trimmed = path.trim();
    trimmed == STATE_DIR || trimmed.starts_with(&format!("{STATE_DIR}/"))
}

/// Create the service account (idempotent).
///
/// `postgres` already exists on a PostgreSQL host; the script is a no-op for it. `useradd` is only
/// called when the account is absent, so a WAL-G deployment never tries to create a system user.
#[must_use]
pub fn render_service_account_script() -> String {
    render_service_account_script_for(SERVICE_USER, SERVICE_USER)
}

/// Create the service account with an explicit user and group (idempotent).
#[must_use]
pub fn render_service_account_script_for(user: &str, group: &str) -> String {
    format!(
        // Group first: `useradd` without `--gid` refuses when a same-named group already exists
        // (left by an earlier install or created by the generic service-account step).
        "set -eu\ngetent group {group} >/dev/null 2>&1 || groupadd --system {group}\nid -u {user} >/dev/null 2>&1 || useradd --system --gid {group} --home-dir {state} --create-home --shell /usr/sbin/nologin {user}\n",
        user = shell_quote(user),
        group = shell_quote(group),
        state = shell_quote(STATE_DIR),
    )
}

/// Create the state directories with their modes (idempotent).
#[must_use]
pub fn render_dirs_script(config: &PgctlConfig) -> String {
    let backup = &config.backup;
    let user = service_user(config);
    let group = service_group(config);
    let launcher_dir = LAUNCHER_PATH
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("/usr/local/libexec");
    let mut script = format!(
        "set -eu\ninstall -d -m 0750 -o {user} -g {group} {state}\ninstall -d -m 0700 -o {user} -g {group} {spool}\ninstall -d -m 0700 -o {user} -g {group} {scratch}\ninstall -d -m 0750 -o root -g {group} {env}\ninstall -d -m 0755 -o root -g root {dropin}\ninstall -d -m 0755 -o root -g root {launcher_dir}\n",
        user = shell_quote(user),
        group = shell_quote(group),
        state = shell_quote(STATE_DIR),
        spool = shell_quote(WAL_SPOOL_DIR),
        scratch = shell_quote(&backup.scratch_dir),
        env = shell_quote(ENV_DIR),
        dropin = shell_quote(UNIT_DROPIN_DIR),
        launcher_dir = shell_quote(launcher_dir),
    );
    if let Some(scratch_audit) = backup.scratch_audit_dir.as_deref() {
        if !scratch_audit.trim().is_empty() && scratch_audit != backup.scratch_dir.as_str() {
            script.push_str(&format!(
                "install -d -m 0700 -o {user} -g {group} {scratch}\n",
                user = shell_quote(user),
                group = shell_quote(group),
                scratch = shell_quote(scratch_audit),
            ));
        }
    }
    script
}

/// Reload systemd and converge the service (idempotent).
#[must_use]
pub fn render_apply_script() -> String {
    format!(
        "set -eu\nsystemctl daemon-reload\nsystemctl enable {unit}\nsystemctl restart {unit}\n",
        unit = shell_quote(SERVICE_NAME),
    )
}

fn fingerprint(plan: &BackupDaemonPlan) -> String {
    let mut copy = plan.clone();
    copy.fingerprint.clear();
    let value = serde_json::to_value(&copy).unwrap_or(serde_json::Value::Null);
    sha256_hex(value.to_string().as_bytes())
}

// Silence an unused-import warning when the step type is only used through inference.
#[allow(dead_code)]
fn _step_type(_: &ProvisionStep) {}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host};

    fn config_with_backup_host() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "backup-1".to_owned(),
            address: "10.0.0.60".to_owned(),
            private_ip: "10.0.0.60".to_owned(),
            roles: vec![Role::Backup],
            ..Host::default()
        });
        config.services.backup.enabled = true;
        config
    }

    #[test]
    fn plan_without_backup_host_is_blocked() {
        let config = PgctlConfig::new(Environment::Development);
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(plan.host.is_none());
    }

    #[test]
    fn plan_with_backup_host_is_deterministic() {
        let config = config_with_backup_host();
        let first = plan_backup_daemon(&config, ProvisionMode::Fresh);
        let second = plan_backup_daemon(&config, ProvisionMode::Fresh);
        assert_eq!(first.fingerprint, second.fingerprint);
        assert_eq!(first.to_json_pretty(), second.to_json_pretty());
        let host = first.host.as_ref().expect("host");
        assert_eq!(host.id, "backup-1");
        assert_eq!(host.service, SERVICE_NAME);
        assert!(host.steps.iter().any(|step| step.id == "unit-file"));
        assert!(host.steps.iter().any(|step| step.id == "verify-wal-fetch"));
    }

    #[test]
    fn env_file_carries_no_secret_and_unit_loads_credentials() {
        let config = config_with_backup_host();
        let env = render_env_file(&config, 4090);
        assert!(env.contains("BACKUP_DAEMON_PORT=4090"));
        assert!(env.contains("BACKUP_WAL_SPOOL_DIR=/var/lib/pg-backup/wal-spool"));
        assert!(
            env.contains(&format!("WAL_FETCH_BIN={DAEMON_BINARY}")),
            "the daemon subcommand implements the pg-native restore contract: {env}"
        );
        assert!(
            env.contains("wal-fetch <postgres_core|audit_db> %f %p"),
            "{env}"
        );
        let lowered = env.to_ascii_lowercase();
        assert!(!lowered.contains("encryption_key"));
        assert!(!lowered.contains("password"));
        let ids = credential_ids();
        assert!(ids.iter().any(|id| id == "tls-crl"));
        assert!(ids.iter().any(|id| id == "backup-key"));
    }

    #[test]
    fn pg_and_object_storage_endpoints_reach_the_daemon_without_secrets() {
        let mut config = config_with_backup_host();
        config.hosts.push(Host {
            name: "db-1".to_owned(),
            address: "10.0.0.20".to_owned(),
            private_ip: "10.0.0.20".to_owned(),
            roles: vec![Role::PgPrimary, Role::AuditDb],
            ..Host::default()
        });
        config.hosts.push(Host {
            name: "obj-1".to_owned(),
            address: "10.0.0.50".to_owned(),
            private_ip: "10.0.0.50".to_owned(),
            roles: vec![Role::ObjectStorage],
            ..Host::default()
        });
        config.database.host = Some("10.0.0.20".to_owned());
        config.database.port = 5432;
        config.database.name = "payment_gateway".to_owned();
        config.database.owner_role = "gw_owner".to_owned();
        config.audit_database.name = "pg_audit_db".to_owned();
        config.audit_database.user = "gw_audit_writer".to_owned();
        config.database.tls = true;
        config.services.object_storage.enabled = true;

        let env = render_env_file(&config, 4090);
        assert!(env.contains("PG_PRIMARY_HOST=10.0.0.20"), "{env}");
        assert!(env.contains("PG_PRIMARY_USER=gw_owner"), "{env}");
        assert!(env.contains("PG_PRIMARY_DB_NAME=payment_gateway"), "{env}");
        assert!(env.contains("PG_AUDIT_HOST=10.0.0.20"), "{env}");
        assert!(env.contains("PG_AUDIT_DB_NAME=pg_audit_db"), "{env}");
        assert!(env.contains("PG_SSLMODE=verify-full"), "{env}");
        assert!(
            env.contains("OBJECT_STORAGE_DAEMON_URL=https://10.0.0.50:4095"),
            "{env}"
        );
        assert!(!env.to_ascii_lowercase().contains("password"), "{env}");
    }

    #[test]
    fn external_tls_uses_operator_material_and_never_the_internal_ca() {
        let mut config = config_with_backup_host();
        config.database.mode = pg_deploy_config::DatabaseMode::External;
        config.database.tls = true;
        config.database.tls_mode = Some(DatabaseTlsMode::External);
        config.database.ca_cert = Some("/etc/pg/external/ca.crt".to_owned());
        config.database.client_cert = Some("/etc/pg/external/client.crt".to_owned());
        config.database.client_key = Some("/etc/pg/external/client.key".to_owned());
        config.database.sslmode = Some("verify-ca".to_owned());

        let env = render_env_file(&config, 4090);
        assert!(env.contains("PG_SSLMODE=verify-ca"), "{env}");
        assert!(
            env.contains("PGSSLROOTCERT=/etc/pg/external/ca.crt"),
            "{env}"
        );
        assert!(
            env.contains("PGSSLCERT=/etc/pg/external/client.crt"),
            "{env}"
        );
        assert!(
            env.contains("PGSSLKEY=/etc/pg/external/client.key"),
            "{env}"
        );

        let launcher = render_launcher_script_for(&config);
        assert!(!launcher.contains("PGSSLROOTCERT"), "{launcher}");
        assert!(!launcher.contains("db-owner-cert"), "{launcher}");
        assert!(
            !launcher.contains("PGSSLCERT") && !launcher.contains("PGSSLKEY"),
            "{launcher}"
        );

        // Managed TLS still exports the internal CA and the owner leaf.
        config.database.tls_mode = Some(DatabaseTlsMode::Managed);
        config.database.mode = pg_deploy_config::DatabaseMode::Managed;
        let launcher = render_launcher_script_for(&config);
        assert!(launcher.contains("PGSSLROOTCERT=\"$CREDENTIALS_DIRECTORY/tls-ca\""));
        assert!(launcher.contains("db-owner-cert"));
    }

    #[test]
    fn database_passwords_and_vault_material_are_load_credentials() {
        let mut config = config_with_backup_host();
        config.database.owner_password = Some("secret:pg_db_password".to_owned());
        config.database.replication_password = Some("secret:pg_replication_password".to_owned());
        config.audit_database.password = Some("secret:audit_db_password".to_owned());
        config.services.object_storage.enabled = true;
        let ids = credential_ids_for(&config, SERVICE_NAME);
        for id in [
            "pg-primary-password",
            "pg-replication-password",
            "pg-audit-password",
            "obj-live-client-cert",
            "obj-live-client-key",
            "obj-sandbox-client-cert",
            "obj-sandbox-client-key",
            "object_storage_live_kek_keyring",
            "object_storage_sandbox_kek_keyring",
        ] {
            assert!(ids.iter().any(|candidate| candidate == id), "{ids:?}");
        }
        let launcher = render_launcher_script_for(&config);
        assert!(launcher.contains("pg-primary-password:PG_PRIMARY_PASSWORD"));
        assert!(launcher.contains("pg-replication-password:PG_REPLICATION_PASSWORD"));
        assert!(launcher.contains("pg-audit-password:PG_AUDIT_PASSWORD"));
        assert!(launcher.contains("OBJECT_STORAGE_LIVE_KEK_KEYRING"));
        assert!(launcher.contains("OBJECT_STORAGE_SANDBOX_KEK_KEYRING"));
        assert!(
            !launcher.contains("OBJECT_STORAGE_KEK_KEYRING"),
            "the backup daemon must not alias both plane keyrings to one shared variable: {launcher}"
        );
        assert!(launcher.contains("OBJECT_STORAGE_LIVE_TLS_CLIENT_CERT_PATH"));
        assert!(launcher.contains("OBJECT_STORAGE_SANDBOX_TLS_CLIENT_CERT_PATH"));
        let env_text = render_env_file(&config, 4090);
        assert!(env_text.contains("OBJECT_STORAGE_BACKUP_PLANES=LIVE,SANDBOX"));
        assert!(env_text.contains("BACKUP_SANDBOX_PG_DB_NAME=payment_gateway_sandbox"));
        assert!(env_text.contains("BACKUP_SANDBOX_PG_USER="));
        assert!(!launcher.contains("pg_db_password="));
    }

    #[test]
    fn to_provision_plan_keeps_the_host() {
        let config = config_with_backup_host();
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        let provision = plan.to_provision_plan();
        assert_eq!(provision.target, ProvisionTarget::BackupDaemon);
        assert_eq!(provision.hosts.len(), 1);
        assert_eq!(provision.fingerprint, plan.fingerprint);
    }

    #[test]
    fn the_service_account_follows_the_backup_engine() {
        let mut config = config_with_backup_host();
        assert_eq!(config.backup.engine.effective(), BackupEngine::PgNative);
        assert_eq!(service_user(&config), SERVICE_USER);
        assert_eq!(service_group(&config), SERVICE_USER);

        config.backup.engine = BackupEngine::Barman;
        assert_eq!(service_user(&config), SERVICE_USER);

        config.backup.engine = BackupEngine::WalG;
        assert_eq!(service_user(&config), WALG_SERVICE_USER);
        assert_eq!(service_group(&config), WALG_SERVICE_USER);
        // `auto` is pg-native (ADR-0004), never WAL-G.
        config.backup.engine = BackupEngine::Auto;
        assert_eq!(service_user(&config), SERVICE_USER);
    }

    #[test]
    fn wal_g_on_the_primary_renders_the_postgres_unit_and_state_directories() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "db-1".to_owned(),
            address: "10.0.0.21".to_owned(),
            private_ip: "10.0.0.21".to_owned(),
            roles: vec![Role::PgPrimary, Role::Backup],
            ..Host::default()
        });
        config.backup.engine = BackupEngine::WalG;
        config.backup.walg_sha256 = Some("00".repeat(32));
        config.services.backup.enabled = true;

        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        assert!(
            !plan
                .findings
                .iter()
                .any(|finding| finding.code == codes::WALG_COLOCATION),
            "{:?}",
            plan.findings
        );
        let host = plan.host.as_ref().expect("planned host");
        let unit = host
            .steps
            .iter()
            .find(|step| step.id == "unit-file")
            .and_then(|step| match &step.apply {
                StepApply::WriteFile(file) => Some(file.content.clone()),
                _ => None,
            })
            .expect("unit step");
        assert!(unit.contains("User=postgres"), "{unit}");
        assert!(unit.contains("Group=postgres"), "{unit}");
        assert!(!unit.contains("User=pgbackup"), "{unit}");
        let dirs = host
            .steps
            .iter()
            .find(|step| step.id == "state-dirs")
            .and_then(|step| match &step.apply {
                StepApply::RunScript(script) => Some(script.script.clone()),
                _ => None,
            })
            .expect("state-dirs step");
        assert!(dirs.contains("-o 'postgres' -g 'postgres'"), "{dirs}");
        assert!(plan
            .notes
            .iter()
            .any(|note| note.contains("runs as postgres")));
    }

    #[test]
    fn wal_g_off_the_primary_is_blocked_instead_of_rendering_an_unusable_account() {
        let mut config = config_with_backup_host();
        config.hosts.push(Host {
            name: "db-1".to_owned(),
            address: "10.0.0.21".to_owned(),
            private_ip: "10.0.0.21".to_owned(),
            roles: vec![Role::PgPrimary],
            ..Host::default()
        });
        config.backup.engine = BackupEngine::WalG;
        config.backup.walg_sha256 = Some("00".repeat(32));
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::WALG_COLOCATION && finding.is_error()));
    }

    #[test]
    fn s3_credentials_are_config_gated_and_never_rendered_as_values() {
        let mut config = config_with_backup_host();
        assert!(!s3_credentials_enabled(&config));
        let ids = credential_ids_for(&config, SERVICE_NAME);
        assert!(
            !ids.iter().any(|id| id.starts_with("backup-s3")),
            "a pg-native local-repo daemon without S3 needs no S3 credential: {ids:?}"
        );
        assert!(
            ids.iter().any(|id| id == "backup-client-cert"),
            "the pre-migration trigger needs the control leaf: {ids:?}"
        );

        // The default engine also mirrors its encrypted artifacts to the S3 tier when one is
        // configured, so the pair must be delivered for pg-native too (F4 audit item 2).
        config.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        config.backup.access_key = Some("secret:backup_s3_access_key".to_owned());
        config.backup.secret_key = Some("secret:backup_s3_secret_key".to_owned());
        assert_eq!(config.backup.engine.effective(), BackupEngine::PgNative);
        assert!(s3_credentials_enabled(&config));
        let ids = credential_ids_for(&config, SERVICE_NAME);
        assert!(ids.iter().any(|id| id == S3_ACCESS_KEY_CREDENTIAL_ID));
        assert!(ids.iter().any(|id| id == S3_SECRET_KEY_CREDENTIAL_ID));
        let env = render_env_file(&config, 4090);
        assert!(env.contains("BACKUP_PRIMARY_S3_ENDPOINT="), "{env}");
        assert!(
            !env.contains("BACKUP_CORE_S3_PREFIX="),
            "pg-native keeps its own key layout and has no target prefix: {env}"
        );
        assert!(
            !env.contains("BACKUP_AUDIT_S3_PREFIX="),
            "pg-native keeps its own key layout and has no target prefix: {env}"
        );
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        let host = plan.host.as_ref().expect("planned host");
        let unit = host
            .steps
            .iter()
            .find(|step| step.id == "unit-file")
            .and_then(|step| match &step.apply {
                StepApply::WriteFile(file) => Some(file.content.clone()),
                _ => None,
            })
            .expect("unit step");
        assert!(unit.contains(&format!(
            "LoadCredential={S3_ACCESS_KEY_CREDENTIAL_ID}:/etc/pg/credentials/{SERVICE_NAME}/{S3_ACCESS_KEY_FILE}"
        )));
        assert!(unit.contains(&format!(
            "LoadCredential={S3_SECRET_KEY_CREDENTIAL_ID}:/etc/pg/credentials/{SERVICE_NAME}/{S3_SECRET_KEY_FILE}"
        )));
        assert!(render_launcher_script_for(&config)
            .contains("export BACKUP_PRIMARY_S3_ACCESS_KEY=\"$(cat \"$CREDENTIALS_DIRECTORY/"));

        // Switching to WAL-G keeps the credential pair and the same per-target prefixes.
        config.backup.engine = BackupEngine::WalG;
        config.backup.walg_sha256 = Some("00".repeat(32));
        config.backup.core_s3_prefix = "pg-backups/custom-core".to_owned();
        assert!(s3_credentials_enabled(&config));
        let env = render_env_file(&config, 4090);
        assert!(
            env.contains("BACKUP_CORE_S3_PREFIX=pg-backups/custom-core"),
            "{env}"
        );
        assert!(
            env.contains("BACKUP_AUDIT_S3_PREFIX=pg-backups/audit_db"),
            "{env}"
        );
        assert_eq!(
            s3_secret_names(&config),
            (
                "backup_s3_access_key".to_owned(),
                "backup_s3_secret_key".to_owned()
            )
        );
        let ids = credential_ids_for(&config, SERVICE_NAME);
        assert!(ids.iter().any(|id| id == S3_ACCESS_KEY_CREDENTIAL_ID));
        assert!(ids.iter().any(|id| id == S3_SECRET_KEY_CREDENTIAL_ID));

        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        let host = plan.host.as_ref().expect("planned host");
        let unit = host
            .steps
            .iter()
            .find(|step| step.id == "unit-file")
            .and_then(|step| match &step.apply {
                StepApply::WriteFile(file) => Some(file.content.clone()),
                _ => None,
            })
            .expect("unit step");
        assert!(unit.contains(&format!(
            "LoadCredential={S3_ACCESS_KEY_CREDENTIAL_ID}:/etc/pg/credentials/{SERVICE_NAME}/{S3_ACCESS_KEY_FILE}"
        )));
        let credentials = host
            .steps
            .iter()
            .find(|step| step.id == "credentials")
            .and_then(|step| match &step.apply {
                StepApply::RunScript(script) => Some(script.script.clone()),
                _ => None,
            })
            .expect("credentials step");
        assert!(credentials.contains(S3_ACCESS_KEY_FILE));
        assert!(credentials.contains(S3_SECRET_KEY_FILE));
        assert!(!plan.to_json_pretty().contains("aws-secret"));
        // The launcher exports the pair from the credential directory, never inline.
        let launcher = render_launcher_script_for(&config);
        assert!(launcher.contains("BACKUP_PRIMARY_S3_ACCESS_KEY=\"$(cat \"$CREDENTIALS_DIRECTORY/"));
        assert!(launcher.contains("BACKUP_PRIMARY_S3_SECRET_KEY=\"$(cat \"$CREDENTIALS_DIRECTORY/"));
        assert!(!launcher.contains("backup_s3_access_key="));
        assert!(!render_launcher_script().contains("BACKUP_PRIMARY_S3_ACCESS_KEY"));
    }

    #[test]
    fn a_literal_s3_reference_blocks_the_plan_and_never_appears_in_the_launcher() {
        let mut config = config_with_backup_host();
        config.backup.engine = BackupEngine::WalG;
        config.backup.walg_sha256 = Some("00".repeat(32));
        config.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        config.backup.access_key = Some("LITERAL-ACCESS-KEY-999".to_owned());
        config.backup.secret_key = Some("secret:backup_s3_secret_key".to_owned());
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::S3_CREDENTIALS && finding.is_error()));
        let json = plan.to_json_pretty();
        assert!(!json.contains("LITERAL-ACCESS-KEY-999"), "{json}");
        assert_eq!(
            s3_secret_names(&config).0,
            DEFAULT_S3_ACCESS_SECRET,
            "an invalid reference falls back to the default label"
        );
        assert!(!render_launcher_script_for(&config).contains("LITERAL-ACCESS-KEY-999"));
    }

    #[test]
    fn observability_adds_a_loopback_metrics_listener_to_the_unit_and_env() {
        let mut config = config_with_backup_host();
        assert!(!render_env_file(&config, 4090).contains("METRICS_BIND="));

        config.observability.enabled = true;
        config.observability.prometheus.core_metrics_port = 9600;
        let env = render_env_file(&config, 4090);
        assert!(env.contains("METRICS_BIND=127.0.0.1:9614"), "{env}");
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        let host = plan.host.as_ref().expect("planned host");
        let unit = host
            .steps
            .iter()
            .find(|step| step.id == "unit-file")
            .and_then(|step| match &step.apply {
                StepApply::WriteFile(file) => Some(file.content.clone()),
                _ => None,
            })
            .expect("unit step");
        assert!(
            unit.contains("Environment=METRICS_BIND=127.0.0.1:9614"),
            "{unit}"
        );
    }

    #[test]
    fn wal_g_without_checksum_is_an_error() {
        let mut config = config_with_backup_host();
        config.backup.engine = BackupEngine::WalG;
        config.backup.walg_sha256 = None;
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::WALG_CHECKSUM && finding.is_error()));
    }

    #[test]
    fn missing_encryption_key_reference_blocks_the_plan() {
        let config = config_with_backup_host();
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::ENCRYPTION_KEY && finding.is_error()));
    }

    #[test]
    fn writable_paths_outside_the_state_directory_are_blocked() {
        let mut config = config_with_backup_host();
        config.backup.local_repo = "/mnt/backups/repo".to_owned();
        let plan = plan_backup_daemon(&config, ProvisionMode::Update);
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::WRITABLE_PATH && finding.is_error()));
        let env = render_env_file(&config, 4090);
        assert!(env.contains("BACKUP_LOCAL_REPO_DIR=/mnt/backups/repo"));
    }

    #[test]
    fn replica_nodes_include_the_configured_port_and_bracket_ipv6() {
        let mut config = config_with_backup_host();
        config.database.port = 5433;
        config.hosts.push(pg_deploy_config::Host {
            name: "replica-1".to_owned(),
            address: "10.0.0.70".to_owned(),
            private_ip: "10.0.0.70".to_owned(),
            roles: vec![Role::PgReplica],
            ..pg_deploy_config::Host::default()
        });
        let env = render_env_file(&config, 4090);
        assert!(env.contains("PG_REPLICA_NODES=10.0.0.70:5433"), "{env}");

        config.hosts.last_mut().expect("replica").private_ip = "2001:db8::70".to_owned();
        let env = render_env_file(&config, 4090);
        assert!(
            env.contains("PG_REPLICA_NODES=[2001:db8::70]:5433"),
            "{env}"
        );
    }

    #[test]
    fn env_file_matches_the_unit_and_exports_the_daemon_keys() {
        let mut config = config_with_backup_host();
        let env = render_env_file(&config, 4090);
        assert!(env.contains("BACKUP_ENGINE_MODE=pg-native"));
        assert!(env.contains("BACKUP_COMPRESSION=zstd"));
        assert!(env.contains("BACKUP_LOCAL_REPO_DIR=/var/lib/pg-backup/repo"));
        assert!(env.contains("BACKUP_DAEMON_BIND_HOST=10.0.0.60"));
        assert!(env.contains("BACKUP_ALLOW_INSECURE_HTTP=false"));
        config.backup.allow_insecure_http = true;
        assert!(render_env_file(&config, 4090).contains("BACKUP_ALLOW_INSECURE_HTTP=true"));
        assert!(env.contains("BACKUP_RETENTION_FULL_COUNT=8"));
        assert!(env.contains("BACKUP_FULL_CRON="));
        assert!(!env.to_ascii_lowercase().contains("encryption_key"));
        assert!(!env.to_ascii_lowercase().contains("password"));

        // The base unit reads `/etc/pg/pg-backup-daemon/config.env`; the plan writes exactly it.
        assert_eq!(ENV_PATH, "/etc/pg/pg-backup-daemon/config.env");
        assert!(UNIT_PATH.ends_with("pg-backup-daemon.service"));
    }

    #[test]
    fn launcher_and_dropin_carry_no_secret_values_and_override_execstart() {
        let launcher = render_launcher_script();
        assert!(launcher.contains("CREDENTIALS_DIRECTORY"));
        assert!(launcher.contains("BACKUP_ENCRYPTION_KEY_HEX=\"$(cat"));
        assert!(launcher.contains("exec /opt/pg/current/bin/backup-daemon-rs serve"));
        assert!(!launcher.contains("{{secret:"));

        let dropin = render_unit_dropin();
        assert!(dropin.contains("[Service]"));
        assert!(dropin.contains("ExecStart=\n"));
        assert!(dropin.contains(&format!("ExecStart={LAUNCHER_PATH}")));
        assert!(!dropin.contains("password"));
    }

    #[test]
    fn bind_host_honours_the_config_override() {
        let mut config = config_with_backup_host();
        config.backup.daemon_bind_host = "10.9.9.9".to_owned();
        assert_eq!(daemon_bind_host(&config), "10.9.9.9");
    }

    #[test]
    fn dirs_script_creates_the_audit_scratch_directory() {
        let mut config = config_with_backup_host();
        config.backup.scratch_audit_dir = Some("/var/lib/pg-backup/scratch-audit".to_owned());
        let script = render_dirs_script(&config);
        assert!(script.contains("/var/lib/pg-backup/scratch-audit"));
        assert!(script.contains(UNIT_DROPIN_DIR));
    }

    #[test]
    fn wal_g_env_carries_the_non_secret_s3_settings() {
        let mut config = config_with_backup_host();
        config.backup.engine = BackupEngine::WalG;
        config.backup.walg_sha256 = Some("00".repeat(32));
        config.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        config.backup.access_key = Some("secret:backup_s3_access_key".to_owned());
        config.backup.secret_key = Some("secret:backup_s3_secret_key".to_owned());
        let env = render_env_file(&config, 4090);
        assert!(env.contains("BACKUP_ENGINE_MODE=wal-g"));
        assert!(env.contains("BACKUP_PRIMARY_S3_ENDPOINT=https://10.0.0.60:9000"));
        assert!(env.contains("BACKUP_PRIMARY_S3_BUCKET=pg-backups"));
        assert!(env.contains("BACKUP_CORE_S3_PREFIX=pg-backups/postgres_core"));
        assert!(env.contains("BACKUP_AUDIT_S3_PREFIX=pg-backups/audit_db"));
        assert!(env.contains("BACKUP_WALG_BIN=wal-g"));
        assert!(!env.contains("backup_s3_access_key"));
        assert!(!env.contains("backup_s3_secret_key"));
    }
}
