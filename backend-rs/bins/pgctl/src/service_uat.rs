//! UAT Studio + test mail sink on a non-production host (`[uat_studio]`, `[mail_sink]`).
//!
//! `pgctl up` ships the UAT Studio bundle (server, catalog, built SPA) and the zero-dependency mail
//! sink, installs hardened systemd units, publishes an Nginx vhost (ACME certificate, HTTP basic
//! auth in front of UAT Studio and the `/mail/` inbox) and finally creates the configured UAT runs
//! ("tracks") idempotently through the UAT Studio API on loopback.
//!
//! Secrets never reach argv: the basic-auth password is hashed remotely (`openssl passwd -6`) from
//! stdin.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pg_deploy_config::{Environment, PgctlConfig, TlsMode};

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
    let status = Command::new("tar")
        .arg("--zstd")
        .arg("-cf")
        .arg(out)
        .arg("-C")
        .arg(repo)
        .args([
            "uat-studio/package.json",
            "uat-studio/server",
            "uat-studio/catalog",
            "uat-studio/dist",
            "scripts/local-mail-sink.py",
        ])
        .status()
        .map_err(|error| format!("cannot run tar: {error}"))?;
    if !status.success() {
        return Err(format!("tar failed packaging UAT Studio: {status}"));
    }
    Ok(out.to_path_buf())
}

/// `pg-uat-studio.service`.
#[must_use]
pub fn uat_unit(config: &PgctlConfig) -> String {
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
         Environment=UAT_HOST=127.0.0.1\n\
         Environment=PORT={port}\n\
         Environment=UAT_PORT={port}\n\
         Environment=UAT_DB_PATH={UAT_STATE_DIR}/uat-studio.sqlite\n\
         Environment=NODE_ENV={env}\n\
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
         MemoryMax=512M\n\n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        port = config.uat_studio.port,
        env = config.deployment.environment.as_str(),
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
            format!("    listen {port} ssl;\n    listen [::]:{port} ssl;\n    http2 on;\n", port = uat.nginx_port),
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

/// JSON body of one UAT run ("track") pointed at the deployed stack.
#[must_use]
pub fn track_body(config: &PgctlConfig, name: &str) -> String {
    let edges = &config.services.edges;
    let public = |host: Option<&str>| {
        host.map(|value| format!("https://{value}"))
            .unwrap_or_default()
    };
    let admin_front = public(
        edges
            .admin
            .public_host
            .as_deref()
            .filter(|_| edges.admin.is_public())
            .or(edges.admin.domain.as_deref()),
    );
    let fake_front = config
        .hosts
        .iter()
        .find(|host| host.has_role(pg_deploy_config::Role::FakeRails))
        .map(|host| {
            let address = if host.public_ip.trim().is_empty() {
                host.peer_address().to_owned()
            } else {
                host.public_ip.clone()
            };
            let scheme = if config.services.fake_rails.ssl {
                "https"
            } else {
                "http"
            };
            format!(
                "{scheme}://{address}:{}",
                config.services.fake_rails.nginx_port
            )
        })
        .unwrap_or_default();
    let urls = serde_json::json!({
        "adminFront": admin_front,
        "merchantFront": public(edges.merchant.public_host.as_deref()),
        "checkoutFront": public(edges.checkout.public_host.as_deref()),
        "fakeRailsFront": fake_front,
        "adminApi": format!("http://127.0.0.1:{}", edges.admin.port),
        "merchantApi": format!("http://127.0.0.1:{}", edges.merchant.port),
        "checkoutApi": format!("http://127.0.0.1:{}", edges.checkout.port),
        "fakeRailsApi": format!("http://127.0.0.1:{}", config.services.fake_rails.port),
        "coreLive": format!("https://127.0.0.1:{}", config.services.core.port),
        "coreSandbox": format!("https://127.0.0.1:{}", config.services.core.sandbox_port),
        "objectStorage": format!("https://127.0.0.1:{}", config.services.object_storage.port),
        "backupDaemon": format!("https://127.0.0.1:{}", config.services.backup.port),
        "maildev": domain(config).map(|d| format!("https://{d}/mail/")).unwrap_or_default(),
        "postgresHost": "127.0.0.1",
        "postgresPort": config.database.port,
        "redisHost": "127.0.0.1",
        "redisPort": config.redis.port,
    });
    serde_json::json!({
        "name": name,
        "testerName": name,
        "stackProfile": "STAGING",
        "notes": format!("Track for {name} on {}", config.deployment.name),
        "urls": urls,
    })
    .to_string()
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

/// Deploy UAT Studio (and the mail sink) on a connected host; returns operator log lines.
pub fn deploy(
    runner: &mut RemoteRunner,
    config: &PgctlConfig,
    bundle: &Path,
    release_id: &str,
    basic_auth_password: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut log = Vec::new();
    let release_dir = format!("{UAT_ROOT}/releases/{release_id}");
    let remote_bundle = format!("{release_dir}.tar.zst");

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

    // 5. Health, then tracks (idempotent by name).
    let port = config.uat_studio.port;
    checked(
        runner,
        "UAT health",
        &format!(
            "for i in $(seq 1 40); do curl -fsS --max-time 2 http://127.0.0.1:{port}/api/health >/dev/null 2>&1 && exit 0; sleep 1; done; journalctl -u {UAT_UNIT} -n 30 --no-pager >&2; exit 1"
        ),
        Duration::from_secs(60),
    )?;
    for track in config
        .uat_studio
        .tracks
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
    {
        let needle = serde_json::to_string(&serde_json::json!({ "name": track }))
            .map_err(|error| error.to_string())?;
        // `{"name":"x"}` → `"name":"x"` (the substring the list response contains).
        let needle = needle
            .trim_start_matches('{')
            .trim_end_matches('}')
            .to_owned();
        let body = track_body(config, track);
        let out = checked(
            runner,
            &format!("UAT track {track}"),
            &format!(
                "set -eu\nruns=$(curl -fsS --max-time 10 http://127.0.0.1:{port}/api/runs)\nif printf '%s' \"$runs\" | grep -qF -- {needle}; then echo exists; else printf '%s' {body} | curl -fsS --max-time 10 -X POST -H 'content-type: application/json' --data-binary @- http://127.0.0.1:{port}/api/runs >/dev/null && echo created; fi",
                needle = shell_quote(&needle),
                body = shell_quote(&body),
            ),
            Duration::from_secs(30),
        )?;
        log.push(format!("  uat track {track}: {}", out.trim()));
    }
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
    fn track_body_points_at_public_portals() {
        let body: serde_json::Value =
            serde_json::from_str(&track_body(&config(), "salem")).expect("json");
        assert_eq!(body["name"], "salem");
        assert_eq!(body["testerName"], "salem");
        assert_eq!(body["stackProfile"], "STAGING");
        assert_eq!(body["urls"]["merchantFront"], "https://m.example.ly");
        assert_eq!(body["urls"]["fakeRailsFront"], "http://203.0.113.5:8444");
        assert_eq!(body["urls"]["maildev"], "https://uat.example.ly/mail/");
    }

    #[test]
    fn units_are_hardened_and_loopback_only() {
        let unit = uat_unit(&config());
        assert!(unit.contains("User=pguat"));
        assert!(unit.contains("Environment=UAT_HOST=127.0.0.1"));
        assert!(unit.contains("ProtectSystem=strict"));
        let mail = mail_unit(&config());
        assert!(mail.contains("--smtp-host 127.0.0.1"));
        assert!(mail.contains("DynamicUser=true"));
    }

    #[test]
    fn htpasswd_script_prefers_http_group_then_www_data() {
        let script = htpasswd_script("tester", UAT_HTPASSWD);
        assert!(script.contains("id -gn http"));
        assert!(script.contains("chgrp http"));
        assert!(script.contains("chgrp www-data"));
    }
}
