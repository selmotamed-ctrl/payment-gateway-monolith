//! UAT Studio + test mail sink on a non-production host (`[uat_studio]`, `[mail_sink]`).
//!
//! `pgctl up` ships the UAT Studio bundle (server, catalog, built SPA) and the zero-dependency mail
//! sink, installs hardened systemd units, publishes an Nginx vhost (ACME certificate, HTTP basic
//! auth in front of UAT Studio and the `/mail/` inbox), and delivers the four UAT fixture
//! credentials as root-owned `0400` `LoadCredential=` files. UAT v2 has no configured run/track
//! bootstrap; a non-empty `[uat_studio].tracks` input is rejected by configuration validation.
//!
//! Secrets never reach argv: the basic-auth password is hashed remotely (`openssl passwd -6`) from
//! stdin, and the fixture passwords are uploaded with `RemoteRunner::upload` and never logged.
//!
//! A deployed UAT instance needs no separate database/connection credential beyond the four
//! fixture passwords: the server holds no database connection string and reads only the
//! non-secret inline environment rendered into its unit.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pg_deploy_config::{Environment, PgctlConfig, Role, TlsMode};

use crate::ssh::transport::shell_quote;
use crate::ssh::RemoteRunner;

/// Root of the UAT Studio releases on the host.
pub const UAT_ROOT: &str = "/opt/pg-uat";
/// SQLite state of UAT Studio (systemd `StateDirectory=pg-uat`).
pub const UAT_STATE_DIR: &str = "/var/lib/pg-uat";
/// Nginx basic-auth file of the UAT vhost.
pub const UAT_HTPASSWD: &str = "/etc/nginx/pg-uat.htpasswd";
/// Nginx vhost of UAT Studio.
pub const UAT_SITE: &str = "/etc/nginx/sites-available/pg-uat-studio.conf";
const UAT_SITE_ENABLED: &str = "/etc/nginx/sites-enabled/pg-uat-studio.conf";
const UAT_UNIT: &str = "pg-uat-studio.service";
const MAIL_UNIT: &str = "pg-mail-sink.service";

/// Whether this deployment ships UAT Studio at all.
#[must_use]
pub fn enabled(config: &PgctlConfig) -> bool {
    config.uat_studio.enabled && config.deployment.environment != Environment::Production
}

/// Host name that serves UAT Studio (explicit `uat_studio.host`, else the first core host).
#[must_use]
pub fn uat_host(config: &PgctlConfig) -> Option<String> {
    if let Some(host) = config
        .uat_studio
        .host
        .as_deref()
        .filter(|h| !h.trim().is_empty())
    {
        return Some(host.to_owned());
    }
    config
        .hosts
        .iter()
        .find(|host| host.has_role(pg_deploy_config::Role::Core))
        .map(|host| host.name.clone())
}

/// Package `uat-studio/{package.json,server,catalog,dist}` and the mail sink script.
pub fn package_bundle(repo: &Path, out: &Path) -> Result<PathBuf, String> {
    let dist = repo.join("uat-studio/dist/index.html");
    if !dist.is_file() {
        return Err(format!(
            "{} is missing: build UAT Studio first (`cd uat-studio && bun run build`)",
            dist.display()
        ));
    }
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let mut entries: Vec<String> = vec![
        "uat-studio/package.json".to_owned(),
        "uat-studio/server".to_owned(),
        "uat-studio/catalog".to_owned(),
        "uat-studio/dist".to_owned(),
        "scripts/local-mail-sink.py".to_owned(),
        // Read-only runner assets packaged beside uat-studio under the release root.
        "backend-rs/tests/golden-vectors".to_owned(),
        "backend-rs/bins/core-rs/routes-policy.json".to_owned(),
        "backend-rs/bins/core-rs/src/routes/admin_report_engine/transcript_admin.md".to_owned(),
        "backend-rs/bins/core-rs/src/routes/admin_report_engine/transcript_chrome_admin.md"
            .to_owned(),
        "backend-rs/bins/core-rs/src/routes/merchant/transcript_merchant_assets.md".to_owned(),
        "backend-rs/bins/core-rs/src/routes/merchant/transcript_merchant_no_assets.md".to_owned(),
        "backend-rs/bins/core-rs/src/routes/merchant/transcript_chrome_merchant.md".to_owned(),
        "companion-app/public/content/bundle.json".to_owned(),
        "companion-app/public/content/manifest.json".to_owned(),
        "backend-rs/tools/live".to_owned(),
    ];
    for optional in [
        "backend-rs/target/release/core-rs",
        "backend-rs/target/release/pgctl",
        "backend-rs/target/release/pg-bench",
    ] {
        if repo.join(optional).is_file() {
            entries.push(optional.to_owned());
        }
    }
    let status = Command::new("tar")
        .arg("--zstd")
        .arg("-cf")
        .arg(out)
        .arg("-C")
        .arg(repo)
        .args(&entries)
        .status()
        .map_err(|error| format!("cannot run tar: {error}"))?;
    if !status.success() {
        return Err(format!("tar failed packaging UAT Studio: {status}"));
    }
    Ok(out.to_path_buf())
}

/// Four resolved UAT fixture-account passwords. `Debug` redacts every value.
pub struct UatPasswords {
    pub data_lab: String,
    pub operator: String,
    pub verifier: String,
    pub case_b_owner: String,
}

impl fmt::Debug for UatPasswords {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UatPasswords")
            .field("data_lab", &"<redacted>")
            .field("operator", &"<redacted>")
            .field("verifier", &"<redacted>")
            .field("case_b_owner", &"<redacted>")
            .finish()
    }
}

/// Resolve the four UAT fixture passwords from the secret store.
///
/// Each key independently uses its trimmed non-empty explicit `uat_studio.*_password` reference
/// when present; otherwise `admin_bootstrap.dev_password` (`DEV_PASSWORD`). An explicit reference
/// that was supplied never falls back when absent from the store, and neither is a password
/// invented. Error messages name only the key and/or reference, never a value.
pub fn resolve_uat_passwords(
    config: &PgctlConfig,
    secrets: &crate::secrets::SecretMap,
) -> Result<UatPasswords, String> {
    if config.is_production() {
        return Err("UAT_STUDIO_IN_PRODUCTION".to_owned());
    }
    let resolve = |path: &str, explicit_ref: Option<&str>| -> Result<String, String> {
        let explicit = explicit_ref
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let reference = match explicit {
            Some(reference) => pg_deploy_config::uat_password_reference(config, Some(reference))
                .ok_or_else(|| format!("{path}: explicit reference is empty"))?,
            None => pg_deploy_config::uat_password_reference(config, None)
                .ok_or_else(|| pg_deploy_config::UAT_PASSWORD_INPUT_REQUIRED.to_owned())?,
        };
        crate::db_urls::SecretLookup::value(secrets, reference).ok_or_else(|| {
            if explicit.is_some() {
                format!("{path}: secret {reference} is not in the secret store")
            } else {
                format!(
                    "admin_bootstrap.dev_password: secret {reference} is not in the secret store"
                )
            }
        })
    };
    Ok(UatPasswords {
        data_lab: resolve(
            "uat_studio.data_lab_password",
            config.uat_studio.data_lab_password.as_deref(),
        )?,
        operator: resolve(
            "uat_studio.operator_password",
            config.uat_studio.operator_password.as_deref(),
        )?,
        verifier: resolve(
            "uat_studio.verifier_password",
            config.uat_studio.verifier_password.as_deref(),
        )?,
        case_b_owner: resolve(
            "uat_studio.case_b_owner_password",
            config.uat_studio.case_b_owner_password.as_deref(),
        )?,
    })
}

/// Runner credentials delivered to `pg-uat-studio.service` in addition to the four fixture
/// passwords. Database URLs live in root-owned `0400` files under `/etc/pg/credentials/pg-uat-studio`;
/// the remaining files are read by systemd as root from the core credential directories. Both
/// object-storage plane leaves are delivered: `obj-client-*` is the Sandbox identity used by the
/// Data Lab CLI runner and `obj-live-client-*` is the Live identity used by the environment
/// diagnostics probe (the vault daemon is mTLS-only and enforces one plane per CN).
#[must_use]
pub fn uat_runner_credentials(config: &PgctlConfig) -> Vec<(String, String)> {
    let mut entries = vec![
        (
            "UAT_SANDBOX_DATABASE_URL".to_owned(),
            "/etc/pg/credentials/pg-uat-studio/uat_sandbox_database_url".to_owned(),
        ),
        (
            "UAT_LIVE_READONLY_DATABASE_URL".to_owned(),
            "/etc/pg/credentials/pg-uat-studio/uat_live_readonly_database_url".to_owned(),
        ),
        (
            "UAT_LIVE_SHADOW_ADMIN_URL".to_owned(),
            "/etc/pg/credentials/pg-uat-studio/uat_shadow_admin_url".to_owned(),
        ),
        (
            "KMS_MASTER_KEY".to_owned(),
            "/etc/pg/credentials/pg-core-sandbox/kms_master_key".to_owned(),
        ),
        (
            "FAKE_RAILS_CONTROL_TOKEN".to_owned(),
            "/etc/pg/credentials/pg-core-sandbox/fake_rails_control_token".to_owned(),
        ),
        (
            "FAKE_RAILS_SEEDER_TOKEN".to_owned(),
            "/etc/pg/credentials/pg-core-sandbox/fake_rails_seeder_token".to_owned(),
        ),
        (
            "TESTING_SERVER_ATTESTATION".to_owned(),
            "/etc/pg/credentials/pg-core-sandbox/testing_server_attestation".to_owned(),
        ),
        (
            "TESTING_SERVER_ATTESTATION_PUBKEY".to_owned(),
            "/etc/pg/credentials/pg-core-sandbox/testing_server_attestation_pubkey".to_owned(),
        ),
        (
            "TESTING_SERVER_ATTESTATION_PUBKEYS".to_owned(),
            "/etc/pg/credentials/pg-core-sandbox/testing_server_attestation_pubkeys".to_owned(),
        ),
        (
            "TESTING_SERVER_ATTESTATION_KEY_IDS".to_owned(),
            "/etc/pg/credentials/pg-core-sandbox/testing_server_attestation_key_ids".to_owned(),
        ),
    ];
    if config.services.object_storage.enabled {
        entries.extend([
            (
                "tls-ca".to_owned(),
                "/etc/pg/credentials/pg-core-sandbox/internal-ca.crt".to_owned(),
            ),
            (
                "obj-client-cert".to_owned(),
                "/etc/pg/credentials/pg-core-sandbox/object-storage-sandbox-client.crt".to_owned(),
            ),
            (
                "obj-client-key".to_owned(),
                "/etc/pg/credentials/pg-core-sandbox/object-storage-sandbox-client.key".to_owned(),
            ),
            (
                "obj-live-client-cert".to_owned(),
                "/etc/pg/credentials/pg-core-back/object-storage-live-client.crt".to_owned(),
            ),
            (
                "obj-live-client-key".to_owned(),
                "/etc/pg/credentials/pg-core-back/object-storage-live-client.key".to_owned(),
            ),
            (
                "object_storage_sandbox_kek_keyring".to_owned(),
                "/etc/pg/credentials/pg-core-sandbox/object_storage_sandbox_kek_keyring".to_owned(),
            ),
        ]);
    }
    entries
}

/// `pg-uat-studio.service`.
#[must_use]
pub fn uat_unit(config: &PgctlConfig) -> String {
    let port = config.uat_studio.port;
    let env = config.deployment.environment.as_str();
    let allowed_hosts = config.uat_studio.allowed_hosts.join(",");
    let public_origin = config
        .uat_studio
        .public_origin
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("Environment=UAT_PUBLIC_ORIGIN={value}\n"))
        .unwrap_or_default();
    let mut load_credentials = String::new();
    for credential in pg_deploy_plan::credentials_for_config(config, "pg-uat-studio") {
        load_credentials.push_str(&format!(
            "LoadCredential={}:{}\n",
            credential.id, credential.path
        ));
    }
    for (id, path) in uat_runner_credentials(config) {
        load_credentials.push_str(&format!("LoadCredential={id}:{path}\n"));
    }
    let fake_rails_hosts = {
        let mut hosts: Vec<String> = config
            .services
            .fake_rails
            .allowed_hosts
            .iter()
            .map(|host| host.trim().to_ascii_lowercase())
            .filter(|host| !host.is_empty())
            .collect();
        for extra in ["127.0.0.1", "localhost"] {
            if !hosts.iter().any(|host| host == extra) {
                hosts.push(extra.to_owned());
            }
        }
        if let Ok(url) = url::Url::parse(&config.services.fake_rails.public_base_url) {
            if let Some(host) = url.host_str() {
                let normalized = host.to_ascii_lowercase();
                if !hosts.iter().any(|entry| entry == &normalized) {
                    hosts.push(normalized);
                }
            }
        }
        hosts.join(",")
    };
    let testing_server = config.deployment.testing_server && !config.is_production();
    let fingerprint = pg_deploy_config::config_fingerprint(config).unwrap_or_default();
    let object_storage_url = if config.services.object_storage.enabled {
        let scheme = if config.object_storage.allow_insecure_http {
            "http"
        } else {
            "https"
        };
        format!(
            "{scheme}://127.0.0.1:{}",
            config.services.object_storage.port
        )
    } else {
        String::new()
    };
    let runner_env = format!(
        "Environment=UAT_CORE_BIN=/opt/pg-uat/current/backend-rs/target/release/core-rs\n\
         Environment=UAT_PGCTL_BIN=/opt/pg-uat/current/backend-rs/target/release/pgctl\n\
         Environment=UAT_RUNNER_ROOT=/opt/pg-uat/current\n\
         Environment=UAT_RUNNER_DEPLOYMENT_ENV={env}\n\
         Environment=UAT_RUNNER_TESTING_SERVER={}\n\
         Environment=UAT_RUNNER_CONFIG_FINGERPRINT={fingerprint}\n\
         Environment=UAT_RUNNER_SANDBOX_DB_NAME={}\n\
         Environment=UAT_RUNNER_DEPLOYMENT_NAME={}\n\
         Environment=UAT_RUNNER_FAKE_RAILS_CONTROL_URL=http://127.0.0.1:{}\n\
         Environment=UAT_RUNNER_FAKE_RAILS_ALLOWED_HOSTS={fake_rails_hosts}\n\
         Environment=UAT_RUNNER_OBJECT_STORAGE_URL={object_storage_url}\n\
         Environment=UAT_LIVE_SHADOW_BIN_DIR=/opt/pg/current/bin\n\
         Environment=UAT_LIVE_SHADOW_REPORT_DIR=/var/lib/pg-uat\n\
         Environment=UAT_RUNNER_HOME=/var/lib/pg-uat\n",
        if testing_server { "true" } else { "false" },
        config.sandbox.db_name,
        config.deployment.name,
        config.services.fake_rails.port,
    );
    format!(
        "# managed by pgctl\n\
         [Unit]\n\
         Description=Payment Gateway UAT Studio (non-production)\n\
         After=network-online.target\n\
         Wants=network-online.target\n\n\
         [Service]\n\
         Type=simple\n\
         User=pguat\n\
         Group=pguat\n\
         WorkingDirectory={UAT_ROOT}/current/uat-studio\n\
         {load_credentials}\
         Environment=UAT_HOST=127.0.0.1\n\
         Environment=PORT={port}\n\
         Environment=UAT_PORT={port}\n\
         Environment=UAT_DB_PATH={UAT_STATE_DIR}/uat-studio.sqlite\n\
         Environment=NODE_ENV={env}\n\
         Environment=UAT_ADMIN_API={admin_api}\n\
         Environment=UAT_MERCHANT_API={merchant_api}\n\
         Environment=UAT_CHECKOUT_API={checkout_api}\n\
         Environment=UAT_PUBLIC_CHECKOUT_URL={public_checkout}\n\
         Environment=UAT_ADMIN_PORTAL_URL={admin_portal}\n\
         Environment=UAT_MERCHANT_PORTAL_URL={merchant_portal}\n\
         Environment=UAT_CHECKOUT_PORTAL_URL={checkout_portal}\n\
         Environment=UAT_FAKE_RAILS_PORTAL_URL={fake_rails_portal}\n\
         Environment=UAT_LAB_MERCHANT_ID={lab_merchant_id}\n\
         Environment=UAT_ALLOWED_HOSTS={allowed_hosts}\n\
         {public_origin}\
         {runner_env}\
         Environment=UAT_DATA_LAB_EMAIL={data_lab_email}\n\
         Environment=UAT_OPERATOR_EMAIL={operator_email}\n\
         Environment=UAT_VERIFIER_EMAIL={verifier_email}\n\
         Environment=UAT_CASE_B_OWNER_EMAIL={case_b_owner_email}\n\
         ExecStart=/usr/local/bin/bun run server/index.ts\n\
         Restart=on-failure\n\
         RestartSec=3\n\
         StateDirectory=pg-uat\n\
         StateDirectoryMode=0750\n\
         NoNewPrivileges=true\n\
         PrivateTmp=true\n\
         ProtectSystem=strict\n\
         ProtectHome=true\n\
         ReadWritePaths={UAT_STATE_DIR}\n\
         MemoryMax=1024M\n\n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        admin_api = config.uat_studio.admin_api_url,
        merchant_api = config.uat_studio.merchant_api_url,
        checkout_api = config.uat_studio.checkout_api_url,
        public_checkout = config.uat_studio.public_checkout_url,
        admin_portal = config.uat_studio.admin_portal_url,
        merchant_portal = config.uat_studio.merchant_portal_url,
        checkout_portal = config.uat_studio.checkout_portal_url,
        fake_rails_portal = config.uat_studio.fake_rails_portal_url,
        lab_merchant_id = config.uat_studio.lab_merchant_id,
        data_lab_email = config.uat_studio.data_lab_email,
        operator_email = config.uat_studio.operator_email,
        verifier_email = config.uat_studio.verifier_email,
        case_b_owner_email = config.uat_studio.case_b_owner_email,
    )
}

/// `pg-mail-sink.service` (loopback SMTP + inbox, in-memory, no relay).
#[must_use]
pub fn mail_unit(config: &PgctlConfig) -> String {
    format!(
        "# managed by pgctl\n\
         [Unit]\n\
         Description=Payment Gateway test mail sink (loopback SMTP {smtp}, inbox {http})\n\
         After=network-online.target\n\n\
         [Service]\n\
         Type=simple\n\
         DynamicUser=true\n\
         ExecStart=/usr/bin/python3 {UAT_ROOT}/current/scripts/local-mail-sink.py --smtp-host 127.0.0.1 --smtp-port {smtp} --http-host 127.0.0.1 --http-port {http}\n\
         Restart=on-failure\n\
         RestartSec=3\n\
         NoNewPrivileges=true\n\
         ProtectSystem=strict\n\
         ProtectHome=true\n\
         MemoryMax=128M\n\n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        smtp = config.mail_sink.smtp_port,
        http = config.mail_sink.http_port,
    )
}

fn domain(config: &PgctlConfig) -> Option<&str> {
    config
        .uat_studio
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn cert_paths(config: &PgctlConfig, domain: &str) -> (String, String) {
    if config.tls.mode == TlsMode::Certbot {
        (
            format!("/etc/letsencrypt/live/{domain}/fullchain.pem"),
            format!("/etc/letsencrypt/live/{domain}/privkey.pem"),
        )
    } else {
        (
            format!("/etc/nginx/ssl/{domain}.crt"),
            format!("/etc/nginx/ssl/{domain}.key"),
        )
    }
}

/// The UAT vhost (HTTP redirect + ACME, TLS, basic auth, optional `/mail/` inbox).
#[must_use]
pub fn vhost(config: &PgctlConfig) -> Option<String> {
    let domain = domain(config)?;
    let uat = &config.uat_studio;
    let (cert, key) = cert_paths(config, domain);
    let mut allow = String::new();
    if !uat.allowed_cidrs.is_empty() {
        for cidr in &uat.allowed_cidrs {
            allow.push_str(&format!("    allow {cidr};\n"));
        }
        allow.push_str("    deny all;\n");
    }
    let auth = if uat.basic_auth_user.is_some() {
        format!("    auth_basic \"UAT Studio (non-production)\";\n    auth_basic_user_file {UAT_HTPASSWD};\n")
    } else {
        String::new()
    };
    let mail = if config.mail_sink.enabled {
        format!(
            "    location = /mail {{ return 301 /mail/; }}\n    location /mail/ {{\n        proxy_pass http://127.0.0.1:{}/;\n        proxy_set_header Host $host;\n    }}\n",
            config.mail_sink.http_port
        )
    } else {
        String::new()
    };
    let (listen_tls, tls) = if uat.ssl {
        (
            format!("    listen {port} ssl http2;\n    listen [::]:{port} ssl http2;\n", port = uat.nginx_port),
            format!(
                "    ssl_certificate {cert};\n    ssl_certificate_key {key};\n    ssl_protocols TLSv1.2 TLSv1.3;\n    add_header Strict-Transport-Security \"max-age=31536000\" always;\n"
            ),
        )
    } else {
        (
            format!(
                "    listen {port};\n    listen [::]:{port};\n",
                port = uat.nginx_port
            ),
            String::new(),
        )
    };
    let redirect = if uat.ssl {
        format!(
            "server {{\n    listen 80;\n    listen [::]:80;\n    server_name {domain};\n    server_tokens off;\n    location /.well-known/acme-challenge/ {{ root {webroot}; }}\n    location / {{ return 308 https://$host$request_uri; }}\n}}\n\n",
            webroot = config.certbot.webroot_dir
        )
    } else {
        String::new()
    };
    Some(format!(
        "# managed by pgctl: UAT Studio (non-production)\n{redirect}server {{\n{listen_tls}    server_name {domain};\n    server_tokens off;\n{tls}    add_header X-Content-Type-Options nosniff always;\n    add_header Referrer-Policy no-referrer always;\n    client_max_body_size 20m;\n{allow}{auth}\n{mail}    location / {{\n        proxy_pass http://127.0.0.1:{port};\n        proxy_http_version 1.1;\n        proxy_set_header Host $host;\n        proxy_set_header X-Real-IP $remote_addr;\n        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;\n        proxy_set_header X-Forwarded-Proto $scheme;\n        proxy_read_timeout 300s;\n    }}\n}}\n",
        port = uat.port,
    ))
}

fn htpasswd_script(user: &str, file: &str) -> String {
    format!(
        "set -eu\n\
         IFS= read -r pw\n\
         hash=$(printf '%s' \"$pw\" | openssl passwd -6 -stdin)\n\
         umask 027\n\
         printf '%s:%s\\n' {user} \"$hash\" > {file}.tmp\n\
         if id -gn http >/dev/null 2>&1 || getent group http >/dev/null 2>&1; then\n\
         \x20 chgrp http {file}.tmp 2>/dev/null || true\n\
         else\n\
         \x20 chgrp www-data {file}.tmp 2>/dev/null || true\n\
         fi\n\
         chmod 0640 {file}.tmp\n\
         mv {file}.tmp {file}",
        user = shell_quote(user),
        file = shell_quote(file),
    )
}

fn checked(
    runner: &mut RemoteRunner,
    label: &str,
    script: &str,
    timeout: Duration,
) -> Result<String, String> {
    runner
        .run_privileged_checked(script, timeout)
        .map_err(|error| format!("{label}: {error}"))
}

fn lab_role_sql(config: &PgctlConfig, runner_urls: &crate::db_urls::UatRunnerUrls) -> String {
    let password = runner_urls.role_password.replace('\'', "''");
    let live_db = &config.database.name;
    let sandbox_db = &config.sandbox.db_name;
    let owner = &config.database.owner_role;
    let sandbox_role = crate::db_urls::UAT_SANDBOX_ROLE;
    let live_role = crate::db_urls::UAT_LIVE_READONLY_ROLE;
    let shadow_role = crate::db_urls::UAT_SHADOW_ROLE;
    format!(
        "DO $$ BEGIN\n\
           IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{sandbox_role}') THEN CREATE ROLE {sandbox_role} LOGIN; END IF;\n\
           IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{live_role}') THEN CREATE ROLE {live_role} LOGIN; END IF;\n\
           IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{shadow_role}') THEN CREATE ROLE {shadow_role} LOGIN; END IF;\n\
         END $$;\n\
         ALTER ROLE {sandbox_role} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION BYPASSRLS PASSWORD '{password}';\n\
         ALTER ROLE {live_role} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD '{password}';\n\
         ALTER ROLE {shadow_role} WITH LOGIN NOSUPERUSER CREATEDB NOCREATEROLE NOREPLICATION PASSWORD '{password}';\n\
         GRANT {owner} TO {sandbox_role} WITH INHERIT FALSE, SET FALSE;\n\
         GRANT pgw_app, pgw_core_rt, pgw_merchant_rt, pgw_worker_rt, pgw_report_ro, pgw_ledger_maintenance, pgw_retention TO {shadow_role} WITH ADMIN OPTION, INHERIT FALSE, SET FALSE;\n\
         ALTER ROLE {sandbox_role} SET statement_timeout = '60s';\n\
         ALTER ROLE {sandbox_role} SET idle_in_transaction_session_timeout = '60s';\n\
         GRANT CONNECT ON DATABASE \"{live_db}\" TO {live_role};\n\
         GRANT CONNECT ON DATABASE \"{sandbox_db}\" TO {sandbox_role};\n\
         GRANT CREATE ON DATABASE \"{sandbox_db}\" TO {sandbox_role};\n\
         \\connect \"{live_db}\"\n\
         GRANT USAGE ON SCHEMA public TO {live_role};\n\
         DO $$ DECLARE t text; BEGIN\n\
           FOREACH t IN ARRAY ARRAY['currencies','config_definitions','worker_controls','feature_flags','retry_policies','sla_policies','case_types','aml_policies','jurisdictions','business_calendar','regulator_profiles','gateways','system_execution_plane'] LOOP\n\
             IF to_regclass(format('public.%I', t)) IS NOT NULL THEN\n\
               EXECUTE format('GRANT SELECT ON public.%I TO {live_role}', t);\n\
             END IF;\n\
           END LOOP;\n\
         END $$;\n\
         \\connect \"{sandbox_db}\"\n\
         GRANT USAGE, CREATE ON SCHEMA public TO {sandbox_role};\n\
         GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO {sandbox_role};\n\
         GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO {sandbox_role};\n\
         GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA public TO {sandbox_role};\n\
         ALTER DEFAULT PRIVILEGES FOR ROLE \"{owner}\" IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO {sandbox_role};\n\
         ALTER DEFAULT PRIVILEGES FOR ROLE \"{owner}\" IN SCHEMA public GRANT USAGE, SELECT ON SEQUENCES TO {sandbox_role};\n"
    )
}

fn provision_lab_database_roles(
    runner: &mut RemoteRunner,
    config: &PgctlConfig,
    host_name: &str,
    runner_urls: &crate::db_urls::UatRunnerUrls,
) -> Result<(), String> {
    let colocated_primary = config
        .hosts
        .iter()
        .any(|host| host.name == host_name && host.has_role(Role::PgPrimary));
    if !colocated_primary {
        return Err(
            "UAT_STUDIO_LAB_ROLES_NEED_LOCAL_PRIMARY: the UAT deploy host must carry the pg-primary role so the Sandbox lab roles can be provisioned over the local superuser socket"
                .to_owned(),
        );
    }
    let sql = lab_role_sql(config, runner_urls);
    let script = "set -eu\nexec runuser -u postgres -- psql -v ON_ERROR_STOP=1 -d postgres";
    let out = runner
        .run_privileged_with_stdin(script, Duration::from_secs(60), sql.as_bytes())
        .map_err(|error| format!("provision UAT lab database roles: {error}"))?;
    if !out.success() {
        let stderr = String::from_utf8_lossy(&out.stderr)
            .replace(&runner_urls.role_password, "<redacted>")
            .replace('\n', " | ");
        let lines = stderr
            .lines()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(format!(
            "provision UAT lab database roles failed (status {}): {lines}",
            out.status
        ));
    }
    Ok(())
}

/// Deploy UAT Studio (and the mail sink) on a connected host; returns operator log lines.
#[allow(clippy::too_many_arguments)]
pub fn deploy(
    runner: &mut RemoteRunner,
    config: &PgctlConfig,
    bundle: &Path,
    release_id: &str,
    basic_auth_password: Option<&str>,
    passwords: &UatPasswords,
    runner_urls: &crate::db_urls::UatRunnerUrls,
    host_name: &str,
) -> Result<Vec<String>, String> {
    let mut log = Vec::new();
    let release_dir = format!("{UAT_ROOT}/releases/{release_id}");
    let remote_bundle = format!("{release_dir}.tar.zst");

    // 0. The four UAT fixture credential files, root-owned 0400, before the unit references them.
    for (file, value) in [
        ("uat_data_lab_password", passwords.data_lab.as_str()),
        ("uat_operator_password", passwords.operator.as_str()),
        ("uat_verifier_password", passwords.verifier.as_str()),
        ("uat_case_b_owner_password", passwords.case_b_owner.as_str()),
    ] {
        runner
            .upload(
                &format!("/etc/pg/credentials/pg-uat-studio/{file}"),
                0o400,
                value.as_bytes(),
            )
            .map_err(|error| format!("upload UAT credential {file}: {error}"))?;
    }

    for (file, value) in [
        (
            "uat_sandbox_database_url",
            runner_urls.sandbox_database_url.as_str(),
        ),
        (
            "uat_live_readonly_database_url",
            runner_urls.live_readonly_database_url.as_str(),
        ),
        (
            "uat_shadow_admin_url",
            runner_urls.shadow_admin_url.as_str(),
        ),
    ] {
        runner
            .upload(
                &format!("/etc/pg/credentials/pg-uat-studio/{file}"),
                0o400,
                value.as_bytes(),
            )
            .map_err(|error| {
                format!("upload UAT runner database URL credential {file}: {error}")
            })?;
    }
    provision_lab_database_roles(runner, config, host_name, runner_urls)?;

    // 1. Bundle, service account, current link.
    checked(
        runner,
        "prepare UAT release",
        &format!(
            "install -d -m 0755 {root} {root}/releases\n\
             getent group pguat >/dev/null 2>&1 || groupadd --system pguat\n\
             id -u pguat >/dev/null 2>&1 || useradd --system --gid pguat --home-dir /nonexistent --shell /usr/sbin/nologin pguat\n\
             want={bun}\n             if ! command -v bun >/dev/null 2>&1 || [ \"$(bun --version 2>/dev/null)\" != \"$want\" ]; then\n               case \"$(uname -m)\" in x86_64|amd64) asset=bun-linux-x64 ;; aarch64|arm64) asset=bun-linux-aarch64 ;; *) echo \"unsupported arch for bun\" >&2; exit 1 ;; esac\n               command -v unzip >/dev/null 2>&1 || (DEBIAN_FRONTEND=noninteractive apt-get install -y -qq unzip || pacman -S --noconfirm --needed unzip)\n               tmp=$(mktemp -d)\n               curl -fsSL \"https://github.com/oven-sh/bun/releases/download/bun-v$want/$asset.zip\" -o \"$tmp/bun.zip\"\n               unzip -q \"$tmp/bun.zip\" -d \"$tmp\"\n               install -m 0755 \"$tmp/$asset/bun\" /usr/local/bin/bun\n               rm -rf \"$tmp\"\n             fi",
            root = shell_quote(UAT_ROOT),
            bun = shell_quote(&config.deployment.bun_version),
        ),
        Duration::from_secs(60),
    )?;
    runner
        .upload_file_streamed(bundle, &remote_bundle, 0o644, 1024 * 1024)
        .map_err(|error| format!("upload UAT bundle: {error}"))?;
    checked(
        runner,
        "unpack UAT release",
        &format!(
            "set -e\nrm -rf {dir}\ninstall -d -m 0755 {dir}\ntar --zstd -xf {tar} -C {dir}\nrm -f {tar}\nchown -R root:root {dir}\nchmod -R go-w {dir}\nln -sfn {dir} {root}/current\n\
             ls -1dt {root}/releases/*/ 2>/dev/null | tail -n +4 | xargs -r rm -rf",
            dir = shell_quote(&release_dir),
            tar = shell_quote(&remote_bundle),
            root = shell_quote(UAT_ROOT)
        ),
        Duration::from_secs(120),
    )?;

    // 2. Units.
    runner
        .upload(
            &format!("/etc/systemd/system/{UAT_UNIT}"),
            0o644,
            uat_unit(config).as_bytes(),
        )
        .map_err(|error| format!("upload {UAT_UNIT}: {error}"))?;
    let mut units = vec![UAT_UNIT];
    if config.mail_sink.enabled {
        runner
            .upload(
                &format!("/etc/systemd/system/{MAIL_UNIT}"),
                0o644,
                mail_unit(config).as_bytes(),
            )
            .map_err(|error| format!("upload {MAIL_UNIT}: {error}"))?;
        units.push(MAIL_UNIT);
    }
    checked(
        runner,
        "start UAT services",
        &format!(
            "systemctl daemon-reload\nfor u in {units}; do systemctl enable \"$u\" >/dev/null 2>&1 || true; systemctl restart \"$u\"; done",
            units = units.join(" ")
        ),
        Duration::from_secs(60),
    )?;
    log.push(format!("  uat: {} started", units.join(", ")));

    // 3. Basic auth (password hashed remotely from stdin).
    if let (Some(user), Some(password)) = (
        config.uat_studio.basic_auth_user.as_deref(),
        basic_auth_password,
    ) {
        if user.contains(':') || user.contains('\n') || password.contains('\n') {
            return Err(
                "uat_studio basic-auth user/password contain an invalid character".to_owned(),
            );
        }
        let script = htpasswd_script(user, UAT_HTPASSWD);
        let out = runner
            .run_privileged_with_stdin(
                &script,
                Duration::from_secs(30),
                format!("{password}\n").as_bytes(),
            )
            .map_err(|error| format!("write UAT basic auth: {error}"))?;
        if !out.success() {
            return Err(format!(
                "write UAT basic auth failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }

    // 4. Vhost + certificate.
    if let (Some(domain), Some(site)) = (domain(config), vhost(config)) {
        let (cert, key) = cert_paths(config, domain);
        if config.uat_studio.ssl && config.tls.mode == TlsMode::Certbot {
            let email_flag = match config.certbot.email.as_deref() {
                Some(email) if !email.trim().is_empty() => {
                    format!("--email {}", shell_quote(email))
                }
                _ => "--register-unsafely-without-email".to_owned(),
            };
            let staging = if config.certbot.staging {
                "--staging"
            } else {
                ""
            };
            checked(
                runner,
                "UAT certificate",
                &format!(
                    "set -eu\nif [ ! -s {cert} ] || [ ! -s {key} ]; then\n  install -d -m 0755 {webroot}\n  cat > /etc/nginx/sites-enabled/00-pg-acme-uat.conf <<'PGACME'\nserver {{\n    listen 80;\n    listen [::]:80;\n    server_name {domain};\n    location /.well-known/acme-challenge/ {{ root {webroot_raw}; }}\n}}\nPGACME\n  nginx -t && (systemctl is-active --quiet nginx && systemctl reload nginx || systemctl start nginx)\n  certbot certonly --webroot -w {webroot} -d {domain_q} --non-interactive --agree-tos {email_flag} {staging} || true\n  rm -f /etc/nginx/sites-enabled/00-pg-acme-uat.conf\nfi\n[ -s {cert} ] || {{ echo 'certbot could not issue {domain}' >&2; exit 3; }}",
                    cert = shell_quote(&cert),
                    key = shell_quote(&key),
                    webroot = shell_quote(&config.certbot.webroot_dir),
                    webroot_raw = config.certbot.webroot_dir,
                    domain_q = shell_quote(domain),
                ),
                Duration::from_secs(180),
            )?;
        } else if config.uat_studio.ssl {
            checked(
                runner,
                "UAT self-signed certificate",
                &format!(
                    "set -eu\ninstall -d -m 0755 /etc/nginx/ssl\nif [ ! -s {cert} ]; then openssl req -x509 -newkey rsa:2048 -nodes -keyout {key} -out {cert} -days 365 -subj {subj} -addext {ext}; chmod 0600 {key}; fi",
                    cert = shell_quote(&cert),
                    key = shell_quote(&key),
                    subj = shell_quote(&format!("/CN={domain}")),
                    ext = shell_quote(&format!("subjectAltName=DNS:{domain}")),
                ),
                Duration::from_secs(60),
            )?;
        }
        runner
            .upload(UAT_SITE, 0o644, site.as_bytes())
            .map_err(|error| format!("upload UAT vhost: {error}"))?;
        checked(
            runner,
            "enable UAT vhost",
            &format!(
                "ln -sfn {site} {enabled}\nnginx -t\nsystemctl reload nginx",
                site = shell_quote(UAT_SITE),
                enabled = shell_quote(UAT_SITE_ENABLED)
            ),
            Duration::from_secs(60),
        )?;
        log.push(format!(
            "  uat: https://{domain} (basic auth{})",
            if config.mail_sink.enabled {
                ", inbox at /mail/"
            } else {
                ""
            }
        ));
    }

    // 5. Health (no run/track bootstrap: UAT v2 has no runs API).
    let port = config.uat_studio.port;
    checked(
        runner,
        "UAT health",
        &format!(
            "for i in $(seq 1 40); do curl -fsS --max-time 2 http://127.0.0.1:{port}/api/health >/dev/null 2>&1 && exit 0; sleep 1; done; journalctl -u {UAT_UNIT} -n 30 --no-pager >&2; exit 1"
        ),
        Duration::from_secs(60),
    )?;
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Host, Role};

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Staging);
        config.hosts.push(Host {
            name: "main".to_owned(),
            address: "203.0.113.5".to_owned(),
            public_ip: "203.0.113.5".to_owned(),
            roles: vec![Role::Core, Role::FakeRails],
            ..Host::default()
        });
        config.uat_studio.enabled = true;
        config.uat_studio.domain = Some("uat.example.ly".to_owned());
        config.uat_studio.basic_auth_user = Some("uat".to_owned());
        config.uat_studio.basic_auth_password = Some("secret:uat_basic_auth_password".to_owned());
        config.mail_sink.enabled = true;
        config.tls.mode = TlsMode::Certbot;
        config.services.edges.merchant.public_host = Some("m.example.ly".to_owned());
        config
    }

    #[test]
    fn vhost_has_auth_tls_redirect_and_mail_inbox() {
        let site = vhost(&config()).expect("vhost");
        assert!(site.contains("server_name uat.example.ly;"));
        assert!(site.contains("/etc/letsencrypt/live/uat.example.ly/fullchain.pem"));
        assert!(site.contains("auth_basic_user_file /etc/nginx/pg-uat.htpasswd;"));
        assert!(site.contains("location /mail/"));
        assert!(site.contains("return 308 https://$host$request_uri;"));
        assert!(!site.contains("deny all"));
    }

    #[test]
    fn production_never_ships_uat() {
        let mut cfg = config();
        cfg.deployment.environment = Environment::Production;
        assert!(!enabled(&cfg));
        assert!(enabled(&config()));
        assert_eq!(uat_host(&config()).as_deref(), Some("main"));
    }

    #[test]
    fn units_are_hardened_and_loopback_only() {
        let mut cfg = config();
        cfg.uat_studio.data_lab_password = Some("secret:uat_data_lab_password".to_owned());
        cfg.uat_studio.operator_password = Some("secret:uat_operator_password".to_owned());
        cfg.uat_studio.verifier_password = Some("secret:uat_verifier_password".to_owned());
        cfg.uat_studio.case_b_owner_password = Some("secret:uat_case_b_owner_password".to_owned());
        let unit = uat_unit(&cfg);
        assert!(unit.contains("User=pguat"));
        assert!(unit.contains("Environment=UAT_HOST=127.0.0.1"));
        assert!(unit.contains("ProtectSystem=strict"));
        assert!(unit.contains("ProtectHome=true"));
        assert!(unit.contains("ReadWritePaths=/var/lib/pg-uat"));
        assert!(unit.contains("NoNewPrivileges=true"));
        assert!(unit.contains("PrivateTmp=true"));
        assert!(!unit.contains("EnvironmentFile="));
        assert!(!unit.contains("/etc/pg/pg-uat-studio/config.env"));
        for line in [
            "LoadCredential=UAT_DATA_LAB_PASSWORD:/etc/pg/credentials/pg-uat-studio/uat_data_lab_password",
            "LoadCredential=UAT_OPERATOR_PASSWORD:/etc/pg/credentials/pg-uat-studio/uat_operator_password",
            "LoadCredential=UAT_VERIFIER_PASSWORD:/etc/pg/credentials/pg-uat-studio/uat_verifier_password",
            "LoadCredential=UAT_CASE_B_OWNER_PASSWORD:/etc/pg/credentials/pg-uat-studio/uat_case_b_owner_password",
        ] {
            assert!(unit.contains(line), "missing {line}: {unit}");
        }
        for line in [
            "Environment=UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite",
            "Environment=NODE_ENV=staging",
            "Environment=UAT_ADMIN_API=http://127.0.0.1:4101",
            "Environment=UAT_MERCHANT_API=http://127.0.0.1:4102",
            "Environment=UAT_CHECKOUT_API=http://127.0.0.1:4103",
            "Environment=UAT_PUBLIC_CHECKOUT_URL=http://127.0.0.1:8083",
            "Environment=UAT_ADMIN_PORTAL_URL=http://127.0.0.1:8080",
            "Environment=UAT_MERCHANT_PORTAL_URL=http://127.0.0.1:8085",
            "Environment=UAT_CHECKOUT_PORTAL_URL=http://127.0.0.1:8083",
            "Environment=UAT_FAKE_RAILS_PORTAL_URL=https://127.0.0.1:8447",
            "Environment=UAT_LAB_MERCHANT_ID=0192f6a0-1111-7111-8111-111111111111",
            "Environment=UAT_ALLOWED_HOSTS=127.0.0.1,localhost,[::1],uat.pg.lan",
            "Environment=UAT_DATA_LAB_EMAIL=uat.datalab@pg.dev",
            "Environment=UAT_OPERATOR_EMAIL=uat.operator@pg.dev",
            "Environment=UAT_VERIFIER_EMAIL=uat.verifier@pg.dev",
            "Environment=UAT_CASE_B_OWNER_EMAIL=uat.caseb.owner@uat.local",
        ] {
            assert!(unit.contains(line), "missing {line}: {unit}");
        }
        assert!(!unit.contains("UAT_PUBLIC_ORIGIN"));
        assert!(!unit.contains("secret:"));
        cfg.uat_studio.public_origin = Some("https://uat.example.ly".to_owned());
        let with_origin = uat_unit(&cfg);
        assert!(with_origin.contains("Environment=UAT_PUBLIC_ORIGIN=https://uat.example.ly"));
        let mail = mail_unit(&config());
        assert!(mail.contains("--smtp-host 127.0.0.1"));
        assert!(mail.contains("DynamicUser=true"));
    }

    #[test]
    fn resolve_uat_passwords_prefers_explicit_refs_and_falls_back_per_key() {
        let mut cfg = config();
        cfg.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());
        cfg.uat_studio.data_lab_password = Some("secret:uat_data_lab_password".to_owned());
        let secrets = crate::secrets::SecretMap::from([
            ("DEV_PASSWORD".to_owned(), "fallback-pass".to_owned()),
            (
                "UAT_DATA_LAB_PASSWORD".to_owned(),
                "data-lab-pass".to_owned(),
            ),
        ]);
        let resolved = resolve_uat_passwords(&cfg, &secrets).expect("resolved");
        assert_eq!(resolved.data_lab, "data-lab-pass");
        assert_eq!(resolved.operator, "fallback-pass");
        assert_eq!(resolved.verifier, "fallback-pass");
        assert_eq!(resolved.case_b_owner, "fallback-pass");
        let debug = format!("{resolved:?}");
        for secret in ["data-lab-pass", "fallback-pass"] {
            assert!(!debug.contains(secret), "{debug}");
        }
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn resolve_uat_passwords_never_falls_back_when_explicit_ref_is_missing() {
        let mut cfg = config();
        cfg.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());
        cfg.uat_studio.data_lab_password = Some("secret:uat_data_lab_password".to_owned());
        let secrets = crate::secrets::SecretMap::from([(
            "DEV_PASSWORD".to_owned(),
            "fallback-pass".to_owned(),
        )]);
        let error = resolve_uat_passwords(&cfg, &secrets).expect_err("must fail");
        assert!(error.contains("uat_studio.data_lab_password"), "{error}");
        assert!(error.contains("secret:uat_data_lab_password"), "{error}");
        assert!(!error.contains("fallback-pass"), "{error}");
    }

    #[test]
    fn resolve_uat_passwords_requires_input_when_no_dev_password_exists() {
        let cfg = config();
        let error = resolve_uat_passwords(&cfg, &crate::secrets::SecretMap::new())
            .expect_err("must require input");
        assert_eq!(error, pg_deploy_config::UAT_PASSWORD_INPUT_REQUIRED);
        assert_eq!(
            error,
            "[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit UAT_*_PASSWORD) in deploy/deploy.local.env; the operator must add it."
        );
    }

    #[test]
    fn resolve_uat_passwords_refuses_production() {
        let mut cfg = config();
        cfg.deployment.environment = Environment::Production;
        cfg.admin_bootstrap.dev_password = Some("secret:dev_password".to_owned());
        let secrets = crate::secrets::SecretMap::from([(
            "DEV_PASSWORD".to_owned(),
            "fallback-pass".to_owned(),
        )]);
        assert_eq!(
            resolve_uat_passwords(&cfg, &secrets).expect_err("production refused"),
            "UAT_STUDIO_IN_PRODUCTION"
        );
    }

    #[test]
    fn v2_deploy_has_no_tracks_api_calls() {
        let source = include_str!("service_uat.rs");
        let runs_endpoint = concat!("/api/", "runs");
        let track_helper = concat!("track", "_body");
        let track_call = format!("{track_helper}(");
        let track_definition = format!("fn {track_helper}");
        assert!(
            source.contains("pub fn deploy("),
            "expected service_uat source"
        );
        assert!(
            !source.contains(runs_endpoint),
            "removed tracks endpoint returned"
        );
        assert!(
            !source.contains(&track_call),
            "removed tracks helper call returned"
        );
        assert!(
            !source.contains(&track_definition),
            "removed tracks helper definition returned"
        );
    }

    #[test]
    fn uat_runner_unit_carries_runner_credentials_and_environment() {
        let mut cfg = config();
        cfg.services.object_storage.enabled = true;
        cfg.deployment.testing_server = true;
        let unit = uat_unit(&cfg);
        for line in [
            "LoadCredential=UAT_SANDBOX_DATABASE_URL:/etc/pg/credentials/pg-uat-studio/uat_sandbox_database_url",
            "LoadCredential=UAT_LIVE_READONLY_DATABASE_URL:/etc/pg/credentials/pg-uat-studio/uat_live_readonly_database_url",
            "LoadCredential=UAT_LIVE_SHADOW_ADMIN_URL:/etc/pg/credentials/pg-uat-studio/uat_shadow_admin_url",
            "LoadCredential=KMS_MASTER_KEY:/etc/pg/credentials/pg-core-sandbox/kms_master_key",
            "LoadCredential=FAKE_RAILS_CONTROL_TOKEN:/etc/pg/credentials/pg-core-sandbox/fake_rails_control_token",
            "LoadCredential=FAKE_RAILS_SEEDER_TOKEN:/etc/pg/credentials/pg-core-sandbox/fake_rails_seeder_token",
            "LoadCredential=obj-client-cert:/etc/pg/credentials/pg-core-sandbox/object-storage-sandbox-client.crt",
            "LoadCredential=obj-live-client-cert:/etc/pg/credentials/pg-core-back/object-storage-live-client.crt",
            "LoadCredential=obj-live-client-key:/etc/pg/credentials/pg-core-back/object-storage-live-client.key",
            "Environment=UAT_CORE_BIN=/opt/pg-uat/current/backend-rs/target/release/core-rs",
            "Environment=UAT_PGCTL_BIN=/opt/pg-uat/current/backend-rs/target/release/pgctl",
            "Environment=UAT_RUNNER_ROOT=/opt/pg-uat/current",
            "Environment=UAT_RUNNER_TESTING_SERVER=true",
            "Environment=UAT_RUNNER_SANDBOX_DB_NAME=payment_gateway_sandbox",
            "Environment=UAT_RUNNER_DEPLOYMENT_NAME=payment-gateway",
            "Environment=UAT_RUNNER_FAKE_RAILS_CONTROL_URL=http://127.0.0.1:4104",
            "Environment=UAT_RUNNER_OBJECT_STORAGE_URL=https://127.0.0.1:4095",
        ] {
            assert!(unit.contains(line), "missing {line}: {unit}");
        }
        assert!(unit.contains("MemoryMax=1024M"));
        assert!(unit.contains("UAT_DATA_LAB_PASSWORD"));
        assert!(!unit.contains("secret:"));
    }

    #[test]
    fn lab_role_sql_grants_only_sandbox_dml_and_live_reference_reads() {
        let urls = crate::db_urls::UatRunnerUrls {
            sandbox_database_url: "postgres://pgw_uat_lab:pw@127.0.0.1:5432/sandbox".to_owned(),
            live_readonly_database_url: "postgres://pgw_uat_live_ro:pw@127.0.0.1:5432/live"
                .to_owned(),
            shadow_admin_url: "postgres://pgw_uat_shadow:pw@127.0.0.1:5432/postgres".to_owned(),
            role_password: "p'w".to_owned(),
        };
        let sql = lab_role_sql(&config(), &urls);
        assert!(sql.contains("ALTER ROLE pgw_uat_lab WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION BYPASSRLS PASSWORD 'p''w';"));
        assert!(sql.contains("GRANT gw_core_user TO pgw_uat_lab WITH INHERIT FALSE, SET FALSE;"));
        assert!(sql.contains("GRANT pgw_app, pgw_core_rt, pgw_merchant_rt, pgw_worker_rt, pgw_report_ro, pgw_ledger_maintenance, pgw_retention TO pgw_uat_shadow WITH ADMIN OPTION, INHERIT FALSE, SET FALSE;"));
        assert!(sql.contains("ALTER ROLE pgw_uat_live_ro WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD 'p''w';"));
        assert!(sql.contains("ALTER ROLE pgw_uat_shadow WITH LOGIN NOSUPERUSER CREATEDB NOCREATEROLE NOREPLICATION PASSWORD 'p''w';"));
        assert!(
            sql.contains("GRANT CONNECT ON DATABASE \"payment_gateway_prod\" TO pgw_uat_live_ro;")
        );
        assert!(
            sql.contains("GRANT CONNECT ON DATABASE \"payment_gateway_sandbox\" TO pgw_uat_lab;")
        );
        assert!(sql.contains(
            "GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO pgw_uat_lab;"
        ));
        assert!(sql.contains("EXECUTE format('GRANT SELECT ON public.%I TO pgw_uat_live_ro', t);"));
        assert!(!sql.contains("TO pgw_uat_live_ro\" IN SCHEMA public"));
        assert!(!sql.contains("INSERT ON ALL TABLES IN SCHEMA public TO pgw_uat_live_ro"));
        assert!(sql.contains("\\connect \"payment_gateway_prod\""));
        assert!(sql.contains("\\connect \"payment_gateway_sandbox\""));
    }

    #[test]
    fn htpasswd_script_prefers_http_group_then_www_data() {
        let script = htpasswd_script("tester", UAT_HTPASSWD);
        assert!(script.contains("id -gn http"));
        assert!(script.contains("chgrp http"));
        assert!(script.contains("chgrp www-data"));
    }
}
