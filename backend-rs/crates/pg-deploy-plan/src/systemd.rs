//! systemd unit rendering.
//!
//! Port of the unit generation of `deploy/lib/hostPlanner.ts` + `deploy.ts` and the templates of
//! chapter 7 §10. Rust services are rendered here; PostgreSQL, PgBouncer, Redis and nginx are
//! provisioner-managed, so their "unit" is an explanatory stub that `pgctl apply` never writes.
//!
//! Templates are plain `format!` strings (no minijinja yet, no placeholders left behind):
//! The base `ExecStart` points at `/opt/pg/current` (or a per-service current link after a
//! handoff), never at an absolute release path, which is the fix for the PM2 rollback trap (§12,
//! GAP-039).
//!
//! # Dual-instance handoff (D3-T02 / the historical compatibility note)
//!
//! Chapter 7 §10's single-node zero-downtime restart is modelled by [`render_handoff_units`]: a
//! `pg-<service>@.service` template runs the staged release from a per-service next link beside the
//! main unit. The immutable tree `/opt/pg/releases` is shared by the node, but every handoff
//! service gets its own `/opt/pg/services/<service>/{current,next}` pair: two services on one host
//! can then be handed off independently (a single `/opt/pg/current` would be switched by the first
//! one and collide with the second). The listener must set `SO_REUSEPORT`, so both processes bind
//! the same port; `@next` is never enabled, is guarded by an `flock` (one instance per service) and
//! reports readiness on a private loopback port. [`supports_handoff`] is deliberately false for
//! the stateful daemons (fake rails SQLite, backup, object storage): a second writer beside the
//! first is not safe, so those services take a plain restart.

#![forbid(unsafe_code)]

use pg_deploy_config::ImplKind;

use crate::plan::PlannedService;

/// Instance name of the incoming release (`pg-core-back@next.service`).
pub const NEXT_INSTANCE: &str = "next";
/// Node-wide next symlink (provisioner/legacy; the handoff uses per-service links).
pub const NEXT_RELEASE_LINK: &str = "/opt/pg/next";
/// Node-wide current symlink (provisioner/legacy; the handoff uses per-service links).
pub const CURRENT_RELEASE_LINK: &str = "/opt/pg/current";
/// Root of the immutable release directories.
pub const RELEASE_ROOT: &str = "/opt/pg/releases";
/// Per-service release links (`/opt/pg/services/<service>/current|next`).
///
/// The node-wide `/opt/pg/current` cannot be switched by two services independently, so every
/// handoff-capable service gets its own pair of links into the shared immutable release tree.
pub const SERVICE_LINK_ROOT: &str = "/opt/pg/services";
/// Offset from the service port to the current instance's loopback readiness port.
pub const READINESS_PORT_OFFSET: u16 = 20_000;
/// Offset from the service port to the next instance's loopback readiness port.
pub const NEXT_READINESS_PORT_OFFSET: u16 = 21_000;
/// Hard cap on the graceful drain (`TimeoutStopSec` in the rendered units).
pub const HANDOFF_DRAIN_SECONDS: u32 = 15;
/// How long `pgctl handoff` waits for an instance to report ready.
pub const HANDOFF_READY_TIMEOUT_SECONDS: u32 = 60;

/// One systemd `LoadCredential=` entry: the service reads the file from `$CREDENTIALS_DIRECTORY/<id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential {
    /// Credential id inside the unit (`tls-ca`, `kek`, ...).
    pub id: String,
    /// Absolute path on the host, root-owned 0400.
    pub path: String,
}

impl Credential {
    /// One `LoadCredential=` file of a service (`/etc/pg/credentials/<service>/<file>`).
    #[must_use]
    pub fn new(id: &str, service: &str, file: &str) -> Self {
        Self {
            id: id.to_owned(),
            path: format!("/etc/pg/credentials/{service}/{file}"),
        }
    }
}

/// Credentials each Rust service receives through `LoadCredential=` (AD-13, chapter 7 §8).
///
/// The files are installed by the PKI/secrets steps (D4); until then systemd refuses to start the
/// unit, which is the intended fail-closed behaviour.
#[must_use]
pub fn credentials_for(service_name: &str) -> Vec<Credential> {
    let mut credentials = Vec::new();
    let mut push = |id: &str, file: &str| {
        credentials.push(Credential::new(id, service_name, file));
    };
    if service_name.starts_with("pg-core") {
        push("tls-ca", "internal-ca.crt");
        push("tls-server-cert", "core-back.crt");
        push("tls-server-key", "core-back.key");
        push("tls-crl", "crl.pem");
        push("KMS_MASTER_KEY", "kms_master_key");
    } else if service_name.starts_with("pg-admin-back") {
        push("tls-ca", "internal-ca.crt");
        push("tls-client-cert", "admin-back-client.crt");
        push("tls-client-key", "admin-back-client.key");
        push("tls-crl", "crl.pem");
    } else if service_name.starts_with("pg-merchant-back") {
        push("tls-ca", "internal-ca.crt");
        push("tls-client-cert", "merchant-back-client.crt");
        push("tls-client-key", "merchant-back-client.key");
        push("tls-crl", "crl.pem");
    } else if service_name.starts_with("pg-checkout-back") {
        push("tls-ca", "internal-ca.crt");
        push("tls-client-cert", "checkout-back-client.crt");
        push("tls-client-key", "checkout-back-client.key");
        push("tls-crl", "crl.pem");
    } else if service_name.starts_with("pg-fake-rails-back") {
        push("tls-ca", "internal-ca.crt");
        // The credential id is the environment key the service reads through `pg_config::Env`
        // (`$CREDENTIALS_DIRECTORY/<key>`); a display label such as `jwt-secret` would leave the
        // daemon with no secret and it would refuse to boot.
        push("FAKE_RAILS_ADMIN_PASSWORD", "fake_rails_admin_password");
        push("FAKE_RAILS_JWT_SECRET", "fake_rails_jwt_secret");
        push("FAKE_RAILS_SEEDER_TOKEN", "fake_rails_seeder_token");
        // Persistent PKCS#8 RSA-2048 webhook signing key. The unit exports the runtime path
        // variable into `%d/` so no key material ever lands in `config.env`.
        push(
            crate::fake_rails_webhook_key_credential_id(),
            crate::fake_rails_webhook_key_file(),
        );
    } else if service_name == "pg-uat-studio" {
        push("UAT_DATA_LAB_PASSWORD", "uat_data_lab_password");
        push("UAT_OPERATOR_PASSWORD", "uat_operator_password");
        push("UAT_VERIFIER_PASSWORD", "uat_verifier_password");
        push("UAT_CASE_B_OWNER_PASSWORD", "uat_case_b_owner_password");
    } else if service_name.starts_with("pg-backup-daemon") {
        push("tls-ca", "internal-ca.crt");
        push("tls-server-cert", "backup-daemon.crt");
        push("tls-server-key", "backup-daemon.key");
        push("tls-crl", "crl.pem");
        push("backup-key", "backup_encryption_key");
    } else if service_name.starts_with("pg-object-storage-daemon") {
        // The vault daemon only stores/streams ciphertext; it never decrypts, so it receives no
        // KEK keyring. Per-plane keyrings go to the matching core and the backup daemon.
        push("tls-ca", "internal-ca.crt");
        push("tls-server-cert", "object-storage-daemon.crt");
        push("tls-server-key", "object-storage-daemon.key");
        push("tls-crl", "crl.pem");
    }
    credentials
}

/// Writable state directory of a Rust service (used by the install step and `ReadWritePaths`).
#[must_use]
pub fn writable_path(service_name: &str) -> Option<&'static str> {
    runtime_for(service_name).map(|runtime| runtime.writable)
}

/// Runtime facts of one Rust service binary.
struct Runtime {
    binary: &'static str,
    user: &'static str,
    writable: &'static str,
    memory_deny_write_execute: bool,
    /// A second instance can serve beside the first (stateless request handler).
    handoff: bool,
}

/// Map a planned service to its Rust binary, service account and writable state directory.
fn runtime_for(name: &str) -> Option<Runtime> {
    if name.starts_with("pg-core-back") || name.starts_with("pg-core-sandbox") {
        return Some(Runtime {
            binary: "core-rs",
            user: "pgcore",
            writable: "/var/lib/pg-core",
            // A wasmtime-enabled core needs W+X (E-F07); keep the door open.
            memory_deny_write_execute: false,
            handoff: true,
        });
    }
    if name.starts_with("pg-admin-back") {
        return Some(Runtime {
            binary: "admin-edge",
            user: "pgadmin",
            writable: "/var/lib/pg-admin",
            memory_deny_write_execute: true,
            handoff: true,
        });
    }
    if name.starts_with("pg-merchant-back") {
        return Some(Runtime {
            binary: "merchant-edge",
            user: "pgmerchant",
            writable: "/var/lib/pg-merchant",
            memory_deny_write_execute: true,
            handoff: true,
        });
    }
    if name.starts_with("pg-checkout-back") {
        return Some(Runtime {
            binary: "checkout-edge",
            user: "pgcheckout",
            writable: "/var/lib/pg-checkout",
            memory_deny_write_execute: true,
            handoff: true,
        });
    }
    if name.starts_with("pg-fake-rails-back") {
        return Some(Runtime {
            binary: "fake-rails-rs",
            user: "pgfakerails",
            writable: "/var/lib/pg-fake-rails",
            memory_deny_write_execute: true,
            // Fake Rails keeps its accounts/hosted sessions in a local SQLite database: a second
            // writer beside the first would fork the emulator state.
            handoff: false,
        });
    }
    if name.starts_with("pg-backup-daemon") {
        return Some(Runtime {
            binary: "backup-daemon-rs",
            user: "pgbackup",
            writable: "/var/lib/pg-backup",
            memory_deny_write_execute: true,
            // One writer only: a second daemon beside the first would duplicate schedules and
            // contend for the same repository lock.
            handoff: false,
        });
    }
    if name.starts_with("pg-object-storage-daemon") {
        return Some(Runtime {
            binary: "object-storage-daemon-rs",
            user: "pgobjstore",
            writable: "/var/lib/pg-object-storage",
            memory_deny_write_execute: true,
            // The vault is a single writer; the daemon takes a plain restart.
            handoff: false,
        });
    }
    None
}

/// The binary that serves a planned service (`core-rs`, `admin-edge`, ...).
#[must_use]
pub fn binary_for(service_name: &str) -> Option<&'static str> {
    runtime_for(service_name).map(|runtime| runtime.binary)
}

/// True when a service may use the `@next` dual-instance handoff.
///
/// Provisioner-managed components have no Rust unit, TypeScript services run under PM2, and the
/// stateful daemons (`pg-backup-daemon`, `pg-object-storage-daemon`) must not run two writers.
#[must_use]
pub fn supports_handoff(service_name: &str) -> bool {
    runtime_for(service_name).is_some_and(|runtime| runtime.handoff)
}

/// Loopback readiness port of the current instance (`port + 20 000`, below the ephemeral range).
///
/// The whole readiness range must stay out of the Linux ephemeral range (32768-60999) so an
/// outgoing connection can never occupy it, and the `@next` range must not overlap the current
/// range: with the old adjacent offsets admin `@next` (4101 + 40001 = 44102) collided with
/// merchant's current readiness port (4102 + 40000 = 44102) on a co-located host.
#[must_use]
pub fn readiness_port(port: u16) -> Option<u16> {
    port.checked_add(READINESS_PORT_OFFSET)
}

/// Loopback readiness port of the `@next` instance (`port + 21 000`).
#[must_use]
pub fn next_readiness_port(port: u16) -> Option<u16> {
    port.checked_add(NEXT_READINESS_PORT_OFFSET)
}

/// Normalise a planned `systemd_unit` (`pg-core-back` or `pg-core-back.service`).
#[must_use]
pub fn unit_name(systemd_unit: &str) -> String {
    if systemd_unit.ends_with(".service") {
        systemd_unit.to_owned()
    } else {
        format!("{systemd_unit}.service")
    }
}

/// Template unit name (`pg-core-back@.service`).
#[must_use]
pub fn template_unit_name(systemd_unit: &str) -> String {
    let base = systemd_unit
        .strip_suffix(".service")
        .unwrap_or(systemd_unit);
    format!("{base}@.service")
}

/// Instance unit name (`pg-core-back@next.service`).
#[must_use]
pub fn instance_unit_name(systemd_unit: &str, instance: &str) -> String {
    let base = systemd_unit
        .strip_suffix(".service")
        .unwrap_or(systemd_unit);
    format!("{base}@{instance}.service")
}

/// Per-service current release link (`/opt/pg/services/<service>/current`).
#[must_use]
pub fn service_current_link(service_name: &str) -> String {
    format!("{SERVICE_LINK_ROOT}/{service_name}/current")
}

/// Per-service next release link (`/opt/pg/services/<service>/next`).
#[must_use]
pub fn service_next_link(service_name: &str) -> String {
    format!("{SERVICE_LINK_ROOT}/{service_name}/next")
}

/// True when `pg-deploy-provision` (not the release) owns the unit: PostgreSQL, PgBouncer, Redis
/// and nginx.
#[must_use]
pub fn is_provisioner_managed(service_name: &str) -> bool {
    runtime_for(service_name).is_none()
}

/// One file of the dual-instance handoff, relative to `/etc/systemd/system`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffUnit {
    /// Relative path below `/etc/systemd/system`.
    pub path: String,
    /// Full unit/drop-in content.
    pub content: String,
}

/// Render the handoff template, the `@next` drop-in and the current-unit drop-in of a service.
///
/// Returns an empty vector when the service is not a stateless Rust service ([`supports_handoff`]).
/// The files are pure templates: the local handoff executor installs them, starts `@next`, and
/// performs the release switch. Nothing here starts a process.
#[must_use]
pub fn render_handoff_units(service: &PlannedService) -> Vec<HandoffUnit> {
    render_handoff_units_with_options(service, &UnitOptions::default())
}

/// Render the handoff template and drop-ins with explicit service-account, credential and cgroup
/// options matching [`render_systemd_unit_with_options`].
#[must_use]
pub fn render_handoff_units_with_options(
    service: &PlannedService,
    options: &UnitOptions<'_>,
) -> Vec<HandoffUnit> {
    if service.impl_ != ImplKind::Rs {
        return Vec::new();
    }
    let Some(runtime) = runtime_for(&service.name) else {
        return Vec::new();
    };
    if !runtime.handoff {
        return Vec::new();
    }
    let Some(current_ready) = readiness_port(service.port) else {
        return Vec::new();
    };
    let Some(next_ready) = next_readiness_port(service.port) else {
        return Vec::new();
    };

    let unit = unit_name(&service.systemd_unit);
    let template = template_unit_name(&service.systemd_unit);
    let next = instance_unit_name(&service.systemd_unit, NEXT_INSTANCE);
    let current_link = service_current_link(&service.name);
    let next_link = service_next_link(&service.name);
    let mdwe = if runtime.memory_deny_write_execute {
        "yes"
    } else {
        "no"
    };
    let default_credentials;
    let credentials = match options.credentials {
        Some(credentials) => credentials,
        None => {
            default_credentials = credentials_for(&service.name);
            &default_credentials
        }
    };
    let mut credential_lines = String::new();
    for credential in credentials {
        credential_lines.push_str(&format!(
            "LoadCredential={}:{}\n",
            credential.id, credential.path
        ));
    }
    let environment_lines = credential_environment_lines(&service.name, credentials);
    let user = options.user.unwrap_or(runtime.user);
    let group = options.group.unwrap_or(user);
    let mut cgroup_lines = String::new();
    if let Some(high) = options.memory_high_mb {
        cgroup_lines.push_str(&format!("MemoryHigh={high}M\n"));
    }
    if let Some(max) = options.memory_max_mb {
        cgroup_lines.push_str(&format!("MemoryMax={max}M\n"));
    }
    if let Some(weight) = options.cpu_weight {
        cgroup_lines.push_str(&format!("CPUWeight={weight}\n"));
    }

    let template_content = format!(
        "\
# managed by pgctl, do not edit
# dual-instance handoff template (chapter 7 §10): pgctl starts `@next` beside `{unit}`,
# verifies the release on the private readiness port, switches the per-service current link,
# drains the old unit, then starts it again from the new release. `@next` is never enabled.
[Unit]
Description=%p next instance (SO_REUSEPORT handoff)
Documentation=file:/opt/pg/current/manifest.json
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=exec
User={user}
Group={group}
EnvironmentFile=/etc/pg/%p/config.env
EnvironmentFile=-/etc/pg/%p/next.env
Environment=PGCTL_INSTANCE=%i
Environment=PGCTL_RELEASE_LINK={link_root}/%p/%i
Environment=PGCTL_LISTEN_REUSE_PORT=1
{environment_lines}# One @next per service, even if an operator starts the unit by hand.
ExecStart=/usr/bin/flock -n /run/%p-%i/handoff.lock {link_root}/%p/%i/bin/{binary} serve
# readiness: Type=exec (READY=1); pgctl also probes /health on PGCTL_READINESS_PORT and
# compares the reported release with `readlink -f /opt/pg/%i` before switching the current link.
{credential_lines}Restart=no
RestartSec=0
TimeoutStartSec={ready_timeout}
TimeoutStopSec={drain}
KillSignal=SIGTERM
LimitNOFILE=1048576
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
RuntimeDirectory=%p-%i
StateDirectory=%p-%i
ReadWritePaths={writable}
ReadWritePaths=/var/lib/%p-%i
CapabilityBoundingSet=
SystemCallFilter=@system-service
MemoryDenyWriteExecute={mdwe}
{cgroup_lines}# no [Install]: @next is started by pgctl only and must never be enabled at boot.
",
        unit = unit,
        link_root = SERVICE_LINK_ROOT,
        user = user,
        group = group,
        binary = runtime.binary,
        writable = runtime.writable,
        environment_lines = environment_lines,
        credential_lines = credential_lines,
        ready_timeout = HANDOFF_READY_TIMEOUT_SECONDS,
        drain = HANDOFF_DRAIN_SECONDS,
        mdwe = mdwe,
        cgroup_lines = cgroup_lines,
    );

    let next_dropin = format!(
        "\
# managed by pgctl, do not edit
# Instance @next of {unit}: the staged release, started beside the current unit.
[Service]
Environment=PGCTL_INSTANCE={instance}
Environment=PGCTL_RELEASE_LINK={next_link}
Environment=PGCTL_READINESS_PORT={next_ready}
Environment=METRICS_BIND=
Restart=no
TimeoutStartSec={ready_timeout}
TimeoutStopSec={drain}
ExecStartPost=/usr/bin/curl -fsS --max-time 2 http://127.0.0.1:{next_ready}/health --retry 30 --retry-delay 1 --retry-connrefused
# readiness endpoint: http://127.0.0.1:{next_ready}/health
",
        unit = unit,
        instance = NEXT_INSTANCE,
        next_link = next_link,
        next_ready = next_ready,
        ready_timeout = HANDOFF_READY_TIMEOUT_SECONDS,
        drain = HANDOFF_DRAIN_SECONDS,
    );

    let current_dropin = format!(
        "\
# managed by pgctl, do not edit
# Current instance of {unit}: the steady-state unit after a handoff.
[Service]
EnvironmentFile=-/etc/pg/{name}/current.env
Environment=PGCTL_INSTANCE=current
Environment=PGCTL_RELEASE_LINK={current_link}
Environment=PGCTL_READINESS_PORT={current_ready}
Environment=PGCTL_LISTEN_REUSE_PORT=1
ExecStart=
ExecStart={current_link}/bin/{binary} serve
ExecStartPost=/usr/bin/curl -fsS --max-time 2 http://127.0.0.1:{current_ready}/health --retry 30 --retry-delay 1 --retry-connrefused
# readiness endpoint: http://127.0.0.1:{current_ready}/health
",
        unit = unit,
        name = service.name,
        current_link = current_link,
        current_ready = current_ready,
        binary = runtime.binary,
    );

    vec![
        HandoffUnit {
            path: template,
            content: template_content,
        },
        HandoffUnit {
            path: format!("{next}.d/handoff.conf"),
            content: next_dropin,
        },
        HandoffUnit {
            path: format!("{unit}.d/handoff.conf"),
            content: current_dropin,
        },
    ]
}

/// Overrides applied to a rendered unit.
///
/// The defaults reproduce [`render_systemd_unit`]: the runtime's service account, the static
/// `LoadCredential` list of [`credentials_for`] and no metrics listener. `pgctl` fills the
/// overrides from the document: the backup daemon switches to `postgres` for the WAL-G engine
/// (GAP-022) and every Rust service receives `METRICS_BIND` when the observability stack is
/// deployed ([`crate::metrics`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnitOptions<'a> {
    /// Service account (`User=` and `Group=`); `None` uses the runtime default.
    pub user: Option<&'a str>,
    /// Service group; `None` follows `user` (or the runtime default).
    pub group: Option<&'a str>,
    /// Explicit `LoadCredential` list; `None` uses [`credentials_for`].
    pub credentials: Option<&'a [Credential]>,
    /// `METRICS_BIND` value (`127.0.0.1:9600`); `None` adds no listener.
    pub metrics_bind: Option<&'a str>,
    /// Optional systemd cgroup v2 `MemoryHigh=` in MiB.
    pub memory_high_mb: Option<u64>,
    /// Optional systemd cgroup v2 `MemoryMax=` in MiB.
    pub memory_max_mb: Option<u64>,
    /// Optional systemd `CPUWeight=` (`1..=10000`).
    pub cpu_weight: Option<u16>,
}

/// Render idempotent POSIX shell snippet creating the least-privilege service account.
#[must_use]
pub fn ensure_service_user_script(
    service_name: &str,
    user_override: Option<&str>,
) -> Option<String> {
    let runtime = runtime_for(service_name)?;
    let user = user_override.unwrap_or(runtime.user);
    if !user
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(format!(
        "if ! getent group {u} >/dev/null 2>&1; then groupadd --system {u}; fi; \
         if ! id -u {u} >/dev/null 2>&1; then useradd --system --gid {u} --home-dir /nonexistent --shell /usr/sbin/nologin {u}; fi",
        u = user
    ))
}

/// Service account of a Rust service (`pgcore`, `pgbackup`, ...), when it has one.
#[must_use]
pub fn service_user(service_name: &str) -> Option<&'static str> {
    runtime_for(service_name).map(|runtime| runtime.user)
}

/// Render the unit file of a planned service.
///
/// Port of the unit generation in `deploy/deploy.ts` (PM2 ecosystem → systemd) and chapter 7 §10.
///
/// A Rust service gets a complete hardened unit; a provisioner-managed component gets a
/// comment-only stub that documents its distro unit and listener (nothing else is safe to write:
/// writing an `ExecStart` for PostgreSQL would replace the packaged unit).
#[must_use]
pub fn render_systemd_unit(service: &PlannedService) -> String {
    render_systemd_unit_with_options(service, &UnitOptions::default())
}

/// Render a unit with an explicit credential list.
#[must_use]
pub fn render_systemd_unit_with_credentials(
    service: &PlannedService,
    credentials: &[Credential],
) -> String {
    render_systemd_unit_with_options(
        service,
        &UnitOptions {
            credentials: Some(credentials),
            ..UnitOptions::default()
        },
    )
}

/// Render a unit with explicit service-account, credential and metrics overrides.
#[must_use]
pub fn render_systemd_unit_with_options(
    service: &PlannedService,
    options: &UnitOptions<'_>,
) -> String {
    match runtime_for(&service.name) {
        Some(runtime) => {
            let default_credentials;
            let credentials = match options.credentials {
                Some(credentials) => credentials,
                None => {
                    default_credentials = credentials_for(&service.name);
                    &default_credentials
                }
            };
            render_rust_unit(service, &runtime, credentials, options)
        }
        None => render_provisioner_stub(service),
    }
}

/// Environment variables that point a service at its `LoadCredential=` files.
///
/// systemd only places the files in `%d`; the process still has to be told which file is the CA,
/// the leaf, the key or the CRL. The ids here must match [`credentials_for`] exactly (the
/// `pg-config` credential directory reads `<KEY>` and the TLS loaders read `*_PATH`). Only
/// credentials actually loaded are exported, so a caller that supplies a reduced list does not
/// point the service at a file systemd never placed.
fn credential_environment_lines(service_name: &str, credentials: &[Credential]) -> String {
    let has = |id: &str| credentials.iter().any(|credential| credential.id == id);
    let mut lines = String::new();
    if service_name.starts_with("pg-core") {
        if has("tls-ca") {
            lines.push_str("Environment=MTLS_CA_CERT_PATH=%d/tls-ca\n");
        }
        if has("tls-server-cert") {
            lines.push_str("Environment=MTLS_SERVER_CERT_PATH=%d/tls-server-cert\n");
        }
        if has("tls-server-key") {
            lines.push_str("Environment=MTLS_SERVER_KEY_PATH=%d/tls-server-key\n");
        }
        if has("tls-crl") {
            lines.push_str("Environment=MTLS_CRL_PATH=%d/tls-crl\n");
            lines.push_str("Environment=MTLS_RELOAD_SECONDS=60\n");
        }
        // libpq-style defaults sqlx applies to every DATABASE_URL (verify-full + client leaf).
        if has("db-ca") {
            lines.push_str("Environment=PGSSLROOTCERT=%d/db-ca\n");
        }
        if has("db-client-cert") {
            lines.push_str("Environment=PGSSLCERT=%d/db-client-cert\n");
        }
        if has("db-client-key") {
            lines.push_str("Environment=PGSSLKEY=%d/db-client-key\n");
        }
        if has("tls-ca") && has("obj-client-cert") && has("obj-client-key") {
            lines.push_str("Environment=OBJECT_STORAGE_TLS_CA_PATH=%d/tls-ca\n");
            lines.push_str("Environment=OBJECT_STORAGE_TLS_CLIENT_CERT_PATH=%d/obj-client-cert\n");
            lines.push_str("Environment=OBJECT_STORAGE_TLS_CLIENT_KEY_PATH=%d/obj-client-key\n");
        }
        // The backup daemon control plane requires the dedicated backup-client CN; the core's
        // monitor and admin backup routes read these three variables directly.
        if has("tls-ca") && has("backup-client-cert") && has("backup-client-key") {
            lines.push_str("Environment=BACKUP_DAEMON_CA_CERT_PATH=%d/tls-ca\n");
            lines.push_str("Environment=BACKUP_DAEMON_CLIENT_CERT_PATH=%d/backup-client-cert\n");
            lines.push_str("Environment=BACKUP_DAEMON_CLIENT_KEY_PATH=%d/backup-client-key\n");
        }
        // Redis mTLS: the CA and the redis-client leaf are credentials, not files in the
        // root-only /etc/pg/credentials source directory.
        if has("tls-ca") && has("redis-client-cert") && has("redis-client-key") {
            lines.push_str("Environment=REDIS_CA_CERT_PATH=%d/tls-ca\n");
            lines.push_str("Environment=REDIS_CLIENT_CERT_PATH=%d/redis-client-cert\n");
            lines.push_str("Environment=REDIS_CLIENT_KEY_PATH=%d/redis-client-key\n");
        }
        // Per-plane KEK keyrings: the Live core receives only the LIVE file and the Sandbox core
        // only the SANDBOX file. The plane-specific variable is authoritative; the legacy
        // `OBJECT_STORAGE_KEK_KEYRING` path is pointed at the same plane file so direct route
        // readers still work while `KekKeyring` enforces the explicit per-plane keyring.
        if has("object_storage_live_kek_keyring") {
            lines.push_str(
                "Environment=OBJECT_STORAGE_LIVE_KEK_KEYRING_PATH=%d/object_storage_live_kek_keyring\n",
            );
            lines.push_str(
                "Environment=OBJECT_STORAGE_KEK_KEYRING_PATH=%d/object_storage_live_kek_keyring\n",
            );
        }
        if has("object_storage_sandbox_kek_keyring") {
            lines.push_str(
                "Environment=OBJECT_STORAGE_SANDBOX_KEK_KEYRING_PATH=%d/object_storage_sandbox_kek_keyring\n",
            );
            lines.push_str(
                "Environment=OBJECT_STORAGE_KEK_KEYRING_PATH=%d/object_storage_sandbox_kek_keyring\n",
            );
        }
        if has("object_storage_kek_keyring") {
            lines.push_str(
                "Environment=OBJECT_STORAGE_KEK_KEYRING_PATH=%d/object_storage_kek_keyring\n",
            );
        }
        if has("FAKE_RAILS_CONTROL_TOKEN") {
            lines.push_str(
                "Environment=FAKE_RAILS_CONTROL_TOKEN_PATH=%d/FAKE_RAILS_CONTROL_TOKEN\n",
            );
        }
        if has("FAKE_RAILS_SEEDER_TOKEN") {
            lines.push_str("Environment=FAKE_RAILS_SEEDER_TOKEN_PATH=%d/FAKE_RAILS_SEEDER_TOKEN\n");
        }
        if has("tls-ca") && has("fake-rails-client-cert") && has("fake-rails-client-key") {
            lines.push_str("Environment=FAKE_RAILS_CONTROL_CA_PATH=%d/tls-ca\n");
            lines.push_str(
                "Environment=FAKE_RAILS_CONTROL_CLIENT_CERT_PATH=%d/fake-rails-client-cert\n",
            );
            lines.push_str(
                "Environment=FAKE_RAILS_CONTROL_CLIENT_KEY_PATH=%d/fake-rails-client-key\n",
            );
        }
        if has("TESTING_SERVER_ATTESTATION") {
            lines.push_str(
                "Environment=TESTING_SERVER_ATTESTATION_PATH=%d/TESTING_SERVER_ATTESTATION\n",
            );
        }
        if has("TESTING_SERVER_ATTESTATION_PUBKEY") {
            lines.push_str(
                "Environment=TESTING_SERVER_ATTESTATION_PUBKEY_PATH=%d/TESTING_SERVER_ATTESTATION_PUBKEY\n",
            );
        }
        if has("SMTP_PASSWORD") {
            lines.push_str("Environment=SMTP_PASSWORD_PATH=%d/smtp_password\n");
        }
        if has("SMS_WEBHOOK_SECRET") {
            lines.push_str("Environment=SMS_WEBHOOK_SECRET_PATH=%d/sms_webhook_secret\n");
        }
        if has("GOOGLE_CLIENT_SECRET") {
            lines.push_str("Environment=GOOGLE_CLIENT_SECRET_PATH=%d/google_client_secret\n");
        }
    } else if service_name.starts_with("pg-admin-back")
        || service_name.starts_with("pg-merchant-back")
        || service_name.starts_with("pg-checkout-back")
    {
        if has("tls-ca") {
            lines.push_str("Environment=MTLS_CA_CERT_PATH=%d/tls-ca\n");
        }
        if has("tls-client-cert") {
            lines.push_str("Environment=MTLS_CLIENT_CERT_PATH=%d/tls-client-cert\n");
        }
        if has("tls-client-key") {
            lines.push_str("Environment=MTLS_CLIENT_KEY_PATH=%d/tls-client-key\n");
        }
        if has("tls-crl") {
            lines.push_str("Environment=MTLS_CRL_PATH=%d/tls-crl\n");
        }
    } else if service_name.starts_with("pg-fake-rails-back") {
        if has("FAKE_RAILS_CONTROL_TOKEN") {
            lines.push_str(
                "Environment=FAKE_RAILS_CONTROL_TOKEN_PATH=%d/FAKE_RAILS_CONTROL_TOKEN\n",
            );
        }
        if has("FAKE_RAILS_SEEDER_TOKEN") {
            lines.push_str("Environment=FAKE_RAILS_SEEDER_TOKEN_PATH=%d/FAKE_RAILS_SEEDER_TOKEN\n");
        }
        if has(crate::fake_rails_webhook_key_credential_id()) {
            lines.push_str(&format!(
                "Environment={}=%d/{}\n",
                crate::fake_rails_webhook_key_path_env(),
                crate::fake_rails_webhook_key_credential_id(),
            ));
        }
        // The Fake Rails PostgreSQL store uses sqlx with the same libpq-style TLS defaults as
        // the core: the CA/leaf come from LoadCredential and are pointed at `%d/`.
        if has("db-ca") {
            lines.push_str("Environment=PGSSLROOTCERT=%d/db-ca\n");
        }
        if has("db-client-cert") {
            lines.push_str("Environment=PGSSLCERT=%d/db-client-cert\n");
        }
        if has("db-client-key") {
            lines.push_str("Environment=PGSSLKEY=%d/db-client-key\n");
        }
        if has("FAKE_RAILS_DATABASE_URL") {
            lines.push_str("Environment=FAKE_RAILS_DATABASE_URL_PATH=%d/FAKE_RAILS_DATABASE_URL\n");
        }
    }
    lines
}

fn render_rust_unit(
    service: &PlannedService,
    runtime: &Runtime,
    credentials: &[Credential],
    options: &UnitOptions<'_>,
) -> String {
    let mut credential_lines = String::new();
    for credential in credentials {
        credential_lines.push_str(&format!(
            "LoadCredential={}:{}\n",
            credential.id, credential.path
        ));
    }
    let mut environment_lines = credential_environment_lines(&service.name, credentials);
    let current_env_file = if runtime.handoff {
        format!("EnvironmentFile=-/etc/pg/{}/current.env\n", service.name)
    } else {
        String::new()
    };
    if let Some(bind) = options.metrics_bind {
        environment_lines.push_str(&format!(
            "Environment={}\n",
            crate::metrics::metrics_env_line(bind)
        ));
    }
    let user = options.user.unwrap_or(runtime.user);
    let group = options.group.unwrap_or(user);
    // The base unit keeps the node-wide current link so a first install (no handoff yet) works.
    // The handoff `current` drop-in overrides ExecStart with the per-service link.
    let exec_start = format!("/opt/pg/current/bin/{}", runtime.binary);
    if runtime.handoff {
        environment_lines.push_str("Environment=PGCTL_INSTANCE=current\n");
        environment_lines.push_str("Environment=PGCTL_LISTEN_REUSE_PORT=1\n");
        if let Some(port) = readiness_port(service.port) {
            environment_lines.push_str(&format!("Environment=PGCTL_READINESS_PORT={port}\n"));
        }
    }
    let mut cgroup_lines = String::new();
    if let Some(high) = options.memory_high_mb {
        cgroup_lines.push_str(&format!("MemoryHigh={high}M\n"));
    }
    if let Some(max) = options.memory_max_mb {
        cgroup_lines.push_str(&format!("MemoryMax={max}M\n"));
    }
    if let Some(weight) = options.cpu_weight {
        cgroup_lines.push_str(&format!("CPUWeight={weight}\n"));
    }
    let listener_comment = if runtime.handoff {
        "# listener: the service listener must set SO_REUSEPORT (chapter 7 §10); pgctl performs the\n\
# @next handoff: start pg-<name>@next, verify the release, switch the per-service current link,\n\
# drain this unit for up to 15 s, then start it again from the new release."
    } else {
        "# listener: stateful service; pgctl restarts it in place (no @next handoff)."
    };
    format!(
        "\
# managed by pgctl, do not edit
{listener_comment}
[Unit]
Description={name} ({impl_} implementation, port {port})
Documentation=file:/opt/pg/releases/current/manifest.json
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=exec
User={user}
Group={group}
EnvironmentFile=/etc/pg/{name}/config.env
{current_env}{environment}ExecStart={exec_start} serve
{credentials}Restart=always
RestartSec=3
TimeoutStopSec={drain}
KillSignal=SIGTERM
LimitNOFILE=1048576
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
ReadWritePaths={writable}
CapabilityBoundingSet=
SystemCallFilter=@system-service
MemoryDenyWriteExecute={mdwe}
{cgroup_lines}# credentials: /etc/pg/credentials/{name}/ is delivered through LoadCredential by pgctl

[Install]
WantedBy=multi-user.target
",
        listener_comment = listener_comment,
        name = service.name,
        impl_ = service.impl_.as_str(),
        port = service.port,
        user = user,
        group = group,
        exec_start = exec_start,
        writable = runtime.writable,
        current_env = current_env_file,
        credentials = credential_lines,
        environment = environment_lines,
        drain = HANDOFF_DRAIN_SECONDS,
        mdwe = if runtime.memory_deny_write_execute {
            "yes"
        } else {
            "no"
        },
    )
}

fn render_provisioner_stub(service: &PlannedService) -> String {
    format!(
        "\
# managed by pgctl, do not edit
# provisioner-managed: {name} is installed and configured by pg-deploy-provision.
# unit: {unit}
# host: {host}
# listen: {port}
",
        name = service.name,
        unit = service.systemd_unit,
        host = service.host,
        port = service.port,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{plan, PlannedService};
    use pg_deploy_config::{Environment, Host, ImplKind, PgctlConfig, Role};

    fn service(name: &str, port: u16, unit: &str) -> PlannedService {
        PlannedService {
            name: name.to_owned(),
            host: "core-1".to_owned(),
            impl_: ImplKind::Rs,
            port,
            systemd_unit: unit.to_owned(),
            depends_on: Vec::new(),
            replicas: 1,
            upstreams: Vec::new(),
            sandbox_upstreams: Vec::new(),
            tls: false,
        }
    }

    #[test]
    fn a_core_unit_is_hardened_and_references_current() {
        let unit = render_systemd_unit(&service("pg-core-back", 4000, "pg-core-back"));
        assert!(
            unit.contains("ExecStart=/opt/pg/current/bin/core-rs serve"),
            "{unit}"
        );
        assert!(unit.contains("Type=exec"));
        assert!(unit.contains("EnvironmentFile=/etc/pg/pg-core-back/config.env"));
        assert!(unit.contains("User=pgcore"));
        assert!(unit.contains("NoNewPrivileges=yes"));
        assert!(unit.contains("ProtectSystem=strict"));
        assert!(unit.contains("ReadWritePaths=/var/lib/pg-core"));
        assert!(
            unit.contains("MemoryDenyWriteExecute=no"),
            "core may embed wasmtime"
        );
        assert!(unit.contains("Environment=PGCTL_INSTANCE=current"));
        assert!(unit.contains("Environment=PGCTL_LISTEN_REUSE_PORT=1"));
        assert!(unit.contains("Environment=PGCTL_READINESS_PORT=24000"));
        assert!(unit.contains("EnvironmentFile=-/etc/pg/pg-core-back/current.env"));
        assert!(unit.contains("TimeoutStopSec=15"));
        assert!(unit.contains("KillSignal=SIGTERM"));
        assert!(!unit.contains('{'), "no placeholder may survive: {unit}");
        assert!(unit.ends_with('\n'));
    }

    #[test]
    fn the_core_and_edge_units_point_the_tls_loaders_at_their_credentials() {
        let core = render_systemd_unit(&service("pg-core-back", 4000, "pg-core-back"));
        assert!(core.contains(
            "LoadCredential=KMS_MASTER_KEY:/etc/pg/credentials/pg-core-back/kms_master_key"
        ));
        assert!(core.contains("Environment=MTLS_CA_CERT_PATH=%d/tls-ca"));
        assert!(core.contains("Environment=MTLS_SERVER_CERT_PATH=%d/tls-server-cert"));
        assert!(core.contains("Environment=MTLS_SERVER_KEY_PATH=%d/tls-server-key"));
        assert!(core.contains("Environment=MTLS_CRL_PATH=%d/tls-crl"));
        assert!(core.contains("Environment=MTLS_RELOAD_SECONDS=60"));

        let edge = render_systemd_unit(&service("pg-admin-back", 4101, "pg-admin-back"));
        assert!(edge.contains("Environment=MTLS_CLIENT_CERT_PATH=%d/tls-client-cert"));
        assert!(edge.contains("Environment=MTLS_CLIENT_KEY_PATH=%d/tls-client-key"));
        assert!(edge.contains("Environment=MTLS_CA_CERT_PATH=%d/tls-ca"));
        assert!(!edge.contains("MTLS_SERVER_CERT_PATH"), "{edge}");
    }

    #[test]
    fn core_units_export_only_their_plane_kek_keyring_credential() {
        let mut live_credentials = credentials_for("pg-core-back");
        live_credentials.push(Credential::new(
            "object_storage_live_kek_keyring",
            "pg-core-back",
            "object_storage_live_kek_keyring",
        ));
        let live = credential_environment_lines("pg-core-back", &live_credentials);
        assert!(live.contains(
            "Environment=OBJECT_STORAGE_LIVE_KEK_KEYRING_PATH=%d/object_storage_live_kek_keyring"
        ));
        assert!(live.contains(
            "Environment=OBJECT_STORAGE_KEK_KEYRING_PATH=%d/object_storage_live_kek_keyring"
        ));
        assert!(!live.contains("SANDBOX_KEK_KEYRING"));

        let mut sandbox_credentials = credentials_for("pg-core-sandbox");
        sandbox_credentials.push(Credential::new(
            "object_storage_sandbox_kek_keyring",
            "pg-core-sandbox",
            "object_storage_sandbox_kek_keyring",
        ));
        let sandbox = credential_environment_lines("pg-core-sandbox", &sandbox_credentials);
        assert!(sandbox.contains(
            "Environment=OBJECT_STORAGE_SANDBOX_KEK_KEYRING_PATH=%d/object_storage_sandbox_kek_keyring"
        ));
        assert!(sandbox.contains(
            "Environment=OBJECT_STORAGE_KEK_KEYRING_PATH=%d/object_storage_sandbox_kek_keyring"
        ));
        assert!(!sandbox.contains("LIVE_KEK_KEYRING"));
    }

    #[test]
    fn core_redis_mtls_paths_point_at_load_credential_files() {
        let mut credentials = credentials_for("pg-core-back");
        credentials.push(Credential::new(
            "redis-client-cert",
            "pg-core-back",
            "redis-client.crt",
        ));
        credentials.push(Credential::new(
            "redis-client-key",
            "pg-core-back",
            "redis-client.key",
        ));
        let lines = credential_environment_lines("pg-core-back", &credentials);
        assert!(lines.contains("Environment=REDIS_CA_CERT_PATH=%d/tls-ca"));
        assert!(lines.contains("Environment=REDIS_CLIENT_CERT_PATH=%d/redis-client-cert"));
        assert!(lines.contains("Environment=REDIS_CLIENT_KEY_PATH=%d/redis-client-key"));
    }

    #[test]
    fn core_backup_client_paths_point_at_load_credential_files() {
        let mut credentials = credentials_for("pg-core-back");
        credentials.push(Credential::new(
            "backup-client-cert",
            "pg-core-back",
            "backup-client.crt",
        ));
        credentials.push(Credential::new(
            "backup-client-key",
            "pg-core-back",
            "backup-client.key",
        ));
        let lines = credential_environment_lines("pg-core-back", &credentials);
        assert!(lines.contains("Environment=BACKUP_DAEMON_CA_CERT_PATH=%d/tls-ca"));
        assert!(lines.contains("Environment=BACKUP_DAEMON_CLIENT_CERT_PATH=%d/backup-client-cert"));
        assert!(lines.contains("Environment=BACKUP_DAEMON_CLIENT_KEY_PATH=%d/backup-client-key"));
    }

    #[test]
    fn fake_rails_credentials_are_the_environment_keys_the_service_reads() {
        let ids: Vec<String> = credentials_for("pg-fake-rails-back")
            .into_iter()
            .map(|credential| credential.id)
            .collect();
        assert!(
            ids.iter().any(|id| id == "FAKE_RAILS_ADMIN_PASSWORD"),
            "{ids:?}"
        );
        assert!(
            ids.iter().any(|id| id == "FAKE_RAILS_JWT_SECRET"),
            "{ids:?}"
        );
        assert!(
            ids.iter().any(|id| id == "FAKE_RAILS_SEEDER_TOKEN"),
            "{ids:?}"
        );
        assert!(
            ids.iter()
                .any(|id| id == "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY"),
            "{ids:?}"
        );
        assert!(!ids.iter().any(|id| id == "jwt-secret"), "{ids:?}");
        assert!(!ids.iter().any(|id| id == "seeder-token"), "{ids:?}");

        let credentials = credentials_for("pg-fake-rails-back");
        let env_lines = credential_environment_lines("pg-fake-rails-back", &credentials);
        assert!(
            env_lines.contains(
                "Environment=FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH=%d/FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY"
            ),
            "{env_lines}"
        );
    }

    #[test]
    fn handoff_unit_names_are_stable() {
        assert_eq!(template_unit_name("pg-core-back"), "pg-core-back@.service");
        assert_eq!(
            instance_unit_name("pg-core-back", NEXT_INSTANCE),
            "pg-core-back@next.service"
        );
        assert_eq!(
            instance_unit_name("pg-core-back.service", NEXT_INSTANCE),
            "pg-core-back@next.service"
        );
        assert_eq!(unit_name("pg-core-back"), "pg-core-back.service");
        assert_eq!(unit_name("pg-core-back.service"), "pg-core-back.service");
        assert_eq!(readiness_port(4000), Some(24_000));
        assert_eq!(next_readiness_port(4000), Some(25_000));
        assert_eq!(readiness_port(60_000), None);
        assert_eq!(next_readiness_port(60_000), None);
    }

    #[test]
    fn only_stateless_single_writer_services_support_handoff() {
        for name in [
            "pg-core-back",
            "pg-core-sandbox",
            "pg-admin-back",
            "pg-merchant-back",
            "pg-checkout-back",
        ] {
            assert!(supports_handoff(name), "{name}");
        }
        for name in [
            "pg-fake-rails-back",
            "pg-backup-daemon",
            "pg-object-storage-daemon",
        ] {
            assert!(!supports_handoff(name), "{name}");
            assert!(binary_for(name).is_some(), "{name} still has a binary");
        }
        assert!(binary_for("pg-postgres-primary").is_none());
    }

    #[test]
    fn a_handoff_renders_template_next_and_current_dropins() {
        let service = service("pg-core-back", 4000, "pg-core-back");
        let units = render_handoff_units(&service);
        let paths: Vec<&str> = units.iter().map(|unit| unit.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "pg-core-back@.service",
                "pg-core-back@next.service.d/handoff.conf",
                "pg-core-back.service.d/handoff.conf",
            ]
        );

        let template = &units[0].content;
        assert!(template.contains("Description=%p next instance (SO_REUSEPORT handoff)"));
        assert!(template.contains(
            "ExecStart=/usr/bin/flock -n /run/%p-%i/handoff.lock /opt/pg/services/%p/%i/bin/core-rs serve"
        ));
        assert!(template.contains("Environment=PGCTL_LISTEN_REUSE_PORT=1"));
        assert!(template.contains("Environment=PGCTL_INSTANCE=%i"));
        assert!(template.contains("Restart=no"));
        assert!(template.contains("TimeoutStartSec=60"));
        assert!(template.contains("TimeoutStopSec=15"));
        assert!(template.contains("RuntimeDirectory=%p-%i"));
        assert!(template.contains("StateDirectory=%p-%i"));
        assert!(template.contains("ReadWritePaths=/var/lib/%p-%i"));
        assert!(
            !template.lines().any(|line| line.trim() == "[Install]"),
            "an @next instance must never be enabled at boot: {template}"
        );

        let next = &units[1].content;
        assert!(next.contains("Environment=PGCTL_INSTANCE=next"));
        assert!(next.contains("Environment=PGCTL_RELEASE_LINK=/opt/pg/services/pg-core-back/next"));
        assert!(next.contains("Environment=PGCTL_READINESS_PORT=25000"));
        assert!(next.contains(
            "ExecStartPost=/usr/bin/curl -fsS --max-time 2 http://127.0.0.1:25000/health"
        ));
        assert!(next.contains("http://127.0.0.1:25000/health"));

        let current = &units[2].content;
        assert!(current.contains("Environment=PGCTL_INSTANCE=current"));
        assert!(current
            .contains("Environment=PGCTL_RELEASE_LINK=/opt/pg/services/pg-core-back/current"));
        assert!(current.contains("Environment=PGCTL_READINESS_PORT=24000"));
        assert!(
            current.contains("ExecStart=/opt/pg/services/pg-core-back/current/bin/core-rs serve")
        );
        assert!(current.contains("EnvironmentFile=-/etc/pg/pg-core-back/current.env"));
    }

    #[test]
    fn stateful_and_scripted_services_have_no_handoff_units() {
        assert!(
            render_handoff_units(&service("pg-backup-daemon", 4090, "pg-backup-daemon")).is_empty()
        );
        assert!(render_handoff_units(&service(
            "pg-object-storage-daemon",
            4095,
            "pg-object-storage-daemon"
        ))
        .is_empty());
        assert!(
            render_handoff_units(&service("pg-fake-rails-back", 4104, "pg-fake-rails-back"))
                .is_empty()
        );
        let mut ts = service("pg-core-back", 4000, "pg-core-back");
        ts.impl_ = ImplKind::Ts;
        assert!(render_handoff_units(&ts).is_empty());
    }

    #[test]
    fn every_rust_service_has_its_own_binary_and_account() {
        let cases = [
            ("pg-admin-back", "admin-edge", "pgadmin"),
            ("pg-merchant-back", "merchant-edge", "pgmerchant"),
            ("pg-checkout-back", "checkout-edge", "pgcheckout"),
            ("pg-fake-rails-back", "fake-rails-rs", "pgfakerails"),
            ("pg-backup-daemon", "backup-daemon-rs", "pgbackup"),
            (
                "pg-object-storage-daemon",
                "object-storage-daemon-rs",
                "pgobjstore",
            ),
            ("pg-core-sandbox", "core-rs", "pgcore"),
        ];
        let mut binaries = std::collections::BTreeSet::new();
        for (name, binary, user) in cases {
            let unit = render_systemd_unit(&service(name, 4000, name));
            assert!(
                unit.contains(&format!("ExecStart=/opt/pg/current/bin/{binary} serve")),
                "{name}"
            );
            assert!(unit.contains(&format!("User={user}")), "{name}");
            // Only the core may need W+X (wasmtime, E-F07); every other Rust service keeps the
            // stricter default.
            let expected = if binary == "core-rs" { "no" } else { "yes" };
            assert!(
                unit.contains(&format!("MemoryDenyWriteExecute={expected}")),
                "{name}"
            );
            binaries.insert(binary);
        }
        assert_eq!(binaries.len(), 7);
    }

    #[test]
    fn suffixed_instances_keep_their_own_unit_name_and_config_dir() {
        let unit =
            render_systemd_unit(&service("pg-core-back-core-2", 4000, "pg-core-back-core-2"));
        assert!(unit.contains("EnvironmentFile=/etc/pg/pg-core-back-core-2/config.env"));
        assert!(unit.contains("Description=pg-core-back-core-2"));
    }

    #[test]
    fn storage_and_nginx_are_provisioner_managed_stubs() {
        for (name, unit_name) in [
            ("pg-postgres-primary", "postgresql"),
            ("pg-pgbouncer", "pgbouncer"),
            ("pg-redis", "redis"),
            ("pg-admin-nginx", "nginx"),
        ] {
            assert!(is_provisioner_managed(name), "{name}");
            let unit = render_systemd_unit(&service(name, 5432, unit_name));
            assert!(unit.starts_with("# managed by pgctl"), "{unit}");
            assert!(unit.contains("provisioner-managed"), "{unit}");
            assert!(unit.contains(&format!("unit: {unit_name}")), "{unit}");
            assert!(!unit.contains("ExecStart"), "{unit}");
        }
        assert!(!is_provisioner_managed("pg-core-back"));
    }

    #[test]
    fn credentials_are_delivered_through_load_credential() {
        let credentials = credentials_for("pg-object-storage-daemon");
        let ids: Vec<&str> = credentials
            .iter()
            .map(|credential| credential.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["tls-ca", "tls-server-cert", "tls-server-key", "tls-crl"]
        );
        assert_eq!(
            credentials[0].path,
            "/etc/pg/credentials/pg-object-storage-daemon/internal-ca.crt"
        );
        let unit = render_systemd_unit(&service(
            "pg-object-storage-daemon",
            4095,
            "pg-object-storage-daemon",
        ));
        assert!(unit.contains(
            "LoadCredential=tls-ca:/etc/pg/credentials/pg-object-storage-daemon/internal-ca.crt"
        ));
        assert!(
            unit.contains("stateful service; pgctl restarts it in place"),
            "{unit}"
        );
        assert_eq!(
            writable_path("pg-object-storage-daemon"),
            Some("/var/lib/pg-object-storage")
        );
        assert!(credentials_for("pg-admin-back")
            .iter()
            .any(|credential| credential.id == "tls-client-cert"));
        assert!(credentials_for("pg-postgres-primary").is_empty());
    }

    #[test]
    fn uat_studio_credentials_are_the_exact_four_password_files() {
        let credentials = credentials_for("pg-uat-studio");
        let pairs: Vec<(&str, &str)> = credentials
            .iter()
            .map(|credential| (credential.id.as_str(), credential.path.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                (
                    "UAT_DATA_LAB_PASSWORD",
                    "/etc/pg/credentials/pg-uat-studio/uat_data_lab_password"
                ),
                (
                    "UAT_OPERATOR_PASSWORD",
                    "/etc/pg/credentials/pg-uat-studio/uat_operator_password"
                ),
                (
                    "UAT_VERIFIER_PASSWORD",
                    "/etc/pg/credentials/pg-uat-studio/uat_verifier_password"
                ),
                (
                    "UAT_CASE_B_OWNER_PASSWORD",
                    "/etc/pg/credentials/pg-uat-studio/uat_case_b_owner_password"
                ),
            ]
        );
        let config = PgctlConfig::new(Environment::Development);
        assert_eq!(
            crate::credentials_for_config(&config, "pg-uat-studio"),
            credentials
        );
    }

    #[test]
    fn units_render_for_a_real_plan() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            Host {
                name: "db-1".to_owned(),
                address: "10.0.0.21".to_owned(),
                roles: vec![Role::PgPrimary],
                private_ip: "10.0.0.21".to_owned(),
                ..Host::default()
            },
            Host {
                name: "core-1".to_owned(),
                address: "10.0.0.11".to_owned(),
                roles: vec![Role::Core],
                private_ip: "10.0.0.11".to_owned(),
                ..Host::default()
            },
        ];
        config.database.mode = pg_deploy_config::DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.tls = true;
        let plan = plan(&config);
        for service in &plan.services {
            let unit = render_systemd_unit(service);
            assert!(!unit.is_empty());
            assert!(!unit.contains('{'), "{}: {unit}", service.name);
            if unit.contains("[Service]") {
                assert!(unit.contains("ExecStart=/opt/pg/"), "{}", service.name);
            }
        }
    }

    #[test]
    fn a_user_override_moves_user_and_group_together() {
        let service = service("pg-backup-daemon", 4090, "pg-backup-daemon");
        let unit = render_systemd_unit_with_options(
            &service,
            &UnitOptions {
                user: Some("postgres"),
                group: Some("postgres"),
                ..UnitOptions::default()
            },
        );
        assert!(unit.contains("User=postgres"), "{unit}");
        assert!(unit.contains("Group=postgres"), "{unit}");
        assert!(!unit.contains("User=pgbackup"), "{unit}");
        // The default still renders the runtime account.
        let default = render_systemd_unit(&service);
        assert!(default.contains("User=pgbackup"), "{default}");
        assert!(default.contains("Group=pgbackup"), "{default}");
        assert_eq!(service_user("pg-backup-daemon"), Some("pgbackup"));
        assert_eq!(service_user("pg-core-back"), Some("pgcore"));
        assert_eq!(service_user("postgresql"), None);
    }

    #[test]
    fn metrics_and_credentials_overrides_reach_the_unit() {
        let service = service("pg-core-back", 4000, "pg-core-back");
        let credentials = vec![Credential::new("custom", "pg-core-back", "custom.pem")];
        let unit = render_systemd_unit_with_options(
            &service,
            &UnitOptions {
                credentials: Some(credentials.as_slice()),
                metrics_bind: Some("127.0.0.1:9600"),
                ..UnitOptions::default()
            },
        );
        assert!(
            unit.contains("Environment=METRICS_BIND=127.0.0.1:9600"),
            "{unit}"
        );
        assert!(unit.contains("LoadCredential=custom:/etc/pg/credentials/pg-core-back/custom.pem"));
        assert!(
            !unit.contains("LoadCredential=tls-ca:"),
            "an explicit list replaces the static one: {unit}"
        );
        let without = render_systemd_unit(&service);
        assert!(!without.contains("METRICS_BIND"), "{without}");
    }
}
