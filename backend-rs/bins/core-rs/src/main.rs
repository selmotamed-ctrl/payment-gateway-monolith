//! `core-rs` — the Rust core server and its CLI.
//!
//! P3 shell: mTLS, request pipeline, authentication double check, `/health`, channel health, the
//! route policy registry and graceful shutdown with systemd readiness notifications. Domain routes
//! arrive in P4/P5/P7; an unported core route answers `501 NOT_IMPLEMENTED_ROUTE` so the parity
//! harness can classify it instead of reading a 404.

#![forbid(unsafe_code)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand};
use ntex::time::Seconds;
use ntex::web::{self, App, HttpRequest, HttpServer};
use ntex::SharedCfg;
use pg_config::Env;
use pg_http::metrics::{GaugeSample, HttpMetricsRegistry, LoopbackMetricsServer};
use tracing::{info, warn};

use core_rs::{app, cli, config::CoreConfig, routes, state::AppState};

#[derive(Parser, Debug)]
#[command(name = "core-rs", version, about = "Payment gateway core (Rust port)")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the HTTP server.
    Serve,
    /// Validate the environment and TLS files.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Schema helpers.
    Schema {
        #[command(subcommand)]
        command: core_rs::migrate::SchemaCommand,
    },
    /// Route policy registry helpers.
    Routes {
        #[command(subcommand)]
        command: RoutesCommand,
    },
    /// Prisma-compatible migrations.
    Migrate {
        #[command(subcommand)]
        command: core_rs::migrate::MigrateCommand,
    },
    /// Seed reference data.
    Seed {
        #[command(subcommand)]
        command: SeedCommand,
    },
    /// Administrator bootstrap and development users.
    Admin {
        #[command(subcommand)]
        command: cli::admin::AdminCommand,
    },
    /// Ledger maintenance operations (P6-T06).
    Ledger {
        #[command(subcommand)]
        command: cli::ledger::LedgerCommand,
    },
    /// Communication bootstrap and test delivery (P8-T07).
    Comms {
        #[command(subcommand)]
        command: cli::comms::CommsCommand,
    },
    /// Type-aware operator-case tools.
    Cases {
        #[command(subcommand)]
        command: cli::cases::CasesCommand,
    },
    /// Read-only operational audits.
    Audit {
        #[command(subcommand)]
        command: cli::audit::AuditCommand,
    },
}

#[derive(Subcommand, Debug)]
enum ConfigCommand {
    Validate,
}

/// Commands that validate the listener environment: the server and the explicit config check.
/// Every other CLI command is offline and must not require mTLS certificate files.
const fn command_needs_listener_mtls(command: &Command) -> bool {
    matches!(command, Command::Serve | Command::Config { .. })
}

#[derive(Subcommand, Debug)]
enum RoutesCommand {
    /// Write the route policy table.
    Export {
        #[arg(long, default_value = "routes-policy.json")]
        out: String,
    },
    /// Fail when a `routes-policy.json` names an unknown route or omits a mounted one.
    Check {
        /// Defaults to the document committed next to this crate.
        #[arg(long)]
        file: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum SeedCommand {
    /// Seed the platform reference data (`prisma/seed.ts`); no executable provider integrations.
    Base,
    /// Provision the Sandbox emulated provider integrations from Fake Rails (Sandbox DB only).
    #[command(name = "sandbox-providers")]
    SandboxProviders,
    /// Explicit attested non-production testing-server Live opt-in: provision the 20 emulated
    /// Fake Rails provider families into the LIVE database (never production).
    #[command(
        name = "testing-live-providers",
        visible_alias = "testing-live-emulators"
    )]
    TestingLiveProviders,
    /// Historical alias of `sandbox-providers`; refuses Live for production safety.
    #[command(name = "fake-rails")]
    FakeRails,
    /// Seed the multi-year synthetic operational history (`prisma/syntheticSeeder/index.ts`).
    Synthetic(Box<core_rs::synthetic_seed::cli::SyntheticArgs>),
}

/// Hydrate a secret from its systemd `LoadCredential` file when the unit provides
/// `<NAME>_PATH` (for example `OBJECT_STORAGE_KEK_KEYRING_PATH`).
///
/// Secrets are never written to `config.env`; the core reads/writes encrypted blobs and calls the
/// Fake Rails control API directly, and those code paths read the value from the process
/// environment. The files live in systemd's credential tmpfs and are service-readable only.
fn hydrate_secret(name: &str) {
    if std::env::var(name)
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
    {
        return;
    }
    let Some(path) = std::env::var_os(format!("{name}_PATH")) else {
        return;
    };
    let Ok(value) = std::fs::read_to_string(path) else {
        return;
    };
    let value = value.trim();
    if !value.is_empty() {
        std::env::set_var(name, value);
    }
}

fn hydrate_runtime_secrets() {
    // Per-plane object-storage KEK: the unit provides only the matching plane file
    // (`OBJECT_STORAGE_LIVE_KEK_KEYRING_PATH` or `OBJECT_STORAGE_SANDBOX_KEK_KEYRING_PATH`).
    // Hydrate the plane-specific variable (authoritative and required in production) plus the
    // legacy generic name pointing at the same plane file for direct route readers.
    let plane = std::env::var("EXECUTION_PLANE")
        .map(|value| value.trim().to_ascii_uppercase())
        .unwrap_or_else(|_| "LIVE".to_owned());
    match plane.as_str() {
        "SANDBOX" => hydrate_secret("OBJECT_STORAGE_SANDBOX_KEK_KEYRING"),
        _ => hydrate_secret("OBJECT_STORAGE_LIVE_KEK_KEYRING"),
    }
    hydrate_secret("OBJECT_STORAGE_KEK_KEYRING");
    hydrate_secret("FAKE_RAILS_CONTROL_TOKEN");
    hydrate_secret("SMTP_PASSWORD");
    hydrate_secret("SMS_WEBHOOK_SECRET");
    hydrate_secret("GOOGLE_CLIENT_SECRET");
}

#[ntex::main(name = "core-rs", signals = false)]
async fn main() -> std::io::Result<()> {
    // `reqwest` is built with `rustls-no-provider`; every process path that may build an HTTP
    // client (including the Sandbox Live-introspection client built during `AppState::connect`)
    // needs the ring provider installed before the first client.
    pg_mtls::install_crypto_provider();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    hydrate_runtime_secrets();
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Command::Serve);
    // Only `serve` accepts mTLS connections and `config validate` is the explicit full-environment
    // check. Offline CLIs (seed, admin, migrate, schema, audit…) never listen, so they must not
    // demand listener certificates; an operator can still set MTLS_REQUIRED=true explicitly.
    if !command_needs_listener_mtls(&command) && std::env::var_os("MTLS_REQUIRED").is_none() {
        std::env::set_var("MTLS_REQUIRED", "false");
    }
    let result = match command {
        Command::Serve => serve().await,
        Command::Config {
            command: ConfigCommand::Validate,
        } => config_validate(),
        Command::Schema { command } => schema_command(command).await,
        Command::Routes {
            command: RoutesCommand::Export { out },
        } => routes_export(&out),
        Command::Routes {
            command: RoutesCommand::Check { file },
        } => routes_check(file.as_deref()),
        Command::Admin { command } => admin_command(command).await,
        Command::Cases { command } => cases_command(command).await,
        Command::Audit { command } => audit_command(command).await,
        Command::Seed { command } => seed_command(command).await,
        Command::Migrate { command } => migrate_command(command).await,
        Command::Ledger { command } => ledger_command(command).await,
        Command::Comms { command } => comms_command(command).await,
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

fn io_err(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

async fn migrate_command(command: core_rs::migrate::MigrateCommand) -> std::io::Result<()> {
    let env = Env::load_default().map_err(io_err)?;
    core_rs::migrate::run_env(&env, command)
        .await
        .map_err(|error| {
            io_err(
                error
                    .to_string()
                    .replace(&env_database_url_for_redaction(&env), "<redacted>"),
            )
        })
}

async fn schema_command(command: core_rs::migrate::SchemaCommand) -> std::io::Result<()> {
    let env = Env::load_default().map_err(io_err)?;
    core_rs::migrate::run_schema_env(&env, command)
        .await
        .map_err(|error| {
            io_err(
                error
                    .to_string()
                    .replace(&env_database_url_for_redaction(&env), "<redacted>"),
            )
        })
}

fn env_database_url_for_redaction(env: &Env) -> String {
    env.get_non_empty("DATABASE_URL").unwrap_or_default()
}

fn env_bool(key: &str, default: bool) -> bool {
    std::env::var(key)
        .ok()
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(default)
}

async fn seed_command(command: SeedCommand) -> std::io::Result<()> {
    let config = load_config()?;
    let pool = pg_db::connect_pool(&config.database.primary)
        .await
        .map_err(io_err)?;
    let result: Result<(), String> = async {
        core_rs::seed::ensure_schema_version(&pool)
            .await
            .map_err(|error| error.to_string())?;
        match command {
            SeedCommand::Base => {
                let options = core_rs::seed::SeedOptions {
                    plaintext: env_bool("SEED_PLAINTEXT_SECRETS", false),
                    ..core_rs::seed::SeedOptions::default()
                };
                let summary = core_rs::seed::seed_base(&pool, &options)
                    .await
                    .map_err(|error| error.to_string())?;
                println!("{}", core_rs::seed::base::summary_line(&summary));
                Ok(())
            }
            SeedCommand::FakeRails | SeedCommand::SandboxProviders => {
                let plane: Option<String> =
                    sqlx::query_scalar("SELECT plane FROM system_execution_plane WHERE id = 1")
                        .fetch_optional(&pool)
                        .await
                        .map_err(|error| error.to_string())?;
                if plane.as_deref() != Some("SANDBOX") {
                    return Err(
                        "sandbox-providers only runs against the SANDBOX execution plane database"
                            .to_owned(),
                    );
                }
                // The legacy `seed fake-rails` command is a Sandbox-only alias of the new
                // provider bootstrap; it never derives credentials from the seeder token.
                let options = core_rs::seed::EmulatorProviderSeedOptions::from_env_for_plane(
                    core_rs::seed::ProviderSeedPlane::Sandbox,
                );
                let summary = core_rs::seed::seed_sandbox_providers(&pool, &options)
                    .await
                    .map_err(|error| error.to_string())?;
                println!(
                    "{}",
                    summary.summary_line_for(core_rs::seed::ProviderSeedPlane::Sandbox)
                );
                Ok(())
            }
            SeedCommand::TestingLiveProviders => {
                if config.deployment_environment.is_production() {
                    return Err(
                        "TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN: testing-live-providers is strictly forbidden in production"
                            .to_owned(),
                    );
                }
                if config.execution_plane.as_str() != "LIVE" {
                    return Err(
                        "testing-live-providers requires EXECUTION_PLANE=LIVE on the Live testing server core"
                            .to_owned(),
                    );
                }
                let now = chrono::Utc::now().timestamp();
                let policy = config.runtime_policy_context(now);
                if !policy.testing_server_active() {
                    return Err(
                        "TESTING_LIVE_EMULATOR_ATTESTATION_REQUIRED: testing-live-providers requires a valid signed non-production testing-server attestation"
                            .to_owned(),
                    );
                }
                let options = core_rs::seed::EmulatorProviderSeedOptions::from_env_for_plane(
                    core_rs::seed::ProviderSeedPlane::Live,
                );
                let summary =
                    core_rs::seed::seed_testing_live_providers(&pool, &options, &policy)
                        .await
                        .map_err(|error| error.to_string())?;
                println!(
                    "{}",
                    summary.summary_line_for(core_rs::seed::ProviderSeedPlane::Live)
                );
                Ok(())
            }
            SeedCommand::Synthetic(args) => {
                core_rs::synthetic_seed::cli::execute_verified(&pool, *args, &config)
                    .await
                    .map_err(|error| error.to_string())
            }
        }
    }
    .await;
    pool.close().await;
    result.map_err(io_err)
}

async fn cases_command(command: cli::cases::CasesCommand) -> std::io::Result<()> {
    let config = load_config()?;
    let pool = pg_db::connect_pool(&config.database.primary)
        .await
        .map_err(io_err)?;
    let result = cli::cases::run(&pool, command).await;
    pool.close().await;
    result.map_err(io_err)
}

async fn connect_cli_primary_pool() -> std::io::Result<sqlx::PgPool> {
    let env = Env::load_default().map_err(io_err)?;
    let url = core_rs::migrate::resolve_database_url(&env, None).map_err(io_err)?;
    let spec = core_rs::migrate::pool_for(&url);
    pg_db::connect_pool(&spec)
        .await
        .map_err(|error| io_err(error.to_string().replace(&url, "<redacted>")))
}

async fn audit_command(command: cli::audit::AuditCommand) -> std::io::Result<()> {
    let pool = connect_cli_primary_pool().await?;
    let result = cli::audit::run(&pool, command).await;
    pool.close().await;
    match result {
        Ok(true) => Ok(()),
        Ok(false) => std::process::exit(1),
        Err(error) => Err(io_err(error)),
    }
}

async fn ledger_command(command: cli::ledger::LedgerCommand) -> std::io::Result<()> {
    let config = load_config()?;
    let pool = pg_db::connect_pool(&config.database.primary)
        .await
        .map_err(io_err)?;
    let result = cli::ledger::run(&pool, command).await;
    pool.close().await;
    match result {
        Ok(true) => Ok(()),
        Ok(false) => std::process::exit(1),
        Err(error) => Err(io_err(error)),
    }
}

async fn comms_command(command: cli::comms::CommsCommand) -> std::io::Result<()> {
    let config = load_config()?;
    let pool = pg_db::connect_pool(&config.database.primary)
        .await
        .map_err(io_err)?;
    let result = cli::comms::run(&pool, command).await;
    pool.close().await;
    match result {
        Ok(true) => Ok(()),
        Ok(false) => std::process::exit(1),
        Err(error) => Err(io_err(error)),
    }
}

async fn admin_command(command: cli::admin::AdminCommand) -> std::io::Result<()> {
    let config = load_config()?;
    let pool = pg_db::connect_pool(&config.database.primary)
        .await
        .map_err(io_err)?;
    let result = match command {
        cli::admin::AdminCommand::Create(args) => {
            cli::admin::print_start("admin create");
            cli::admin::run_create(&pool, &args, cli::admin::admin_password_from_env()).await
        }
        cli::admin::AdminCommand::DevUsers(args) => {
            cli::admin::print_start("admin dev-users");
            cli::admin::run_dev_users(&pool, &args, cli::admin::dev_password_from_env()).await
        }
        cli::admin::AdminCommand::SeedUat(_) => {
            cli::admin::print_start("admin seed-uat");
            cli::admin::run_seed_uat(&pool, &config).await.map(|_| ())
        }
    };
    pool.close().await;
    result.map_err(io_err)
}

fn load_config() -> std::io::Result<CoreConfig> {
    let env = Env::load_default().map_err(io_err)?;
    CoreConfig::from_env(&env).map_err(io_err)
}

fn config_validate() -> std::io::Result<()> {
    let config = load_config()?;
    config.validate_files().map_err(io_err)?;
    println!(
        "config OK (plane {}, mtls {}, workers {})",
        config.execution_plane.as_str(),
        if config.mtls_required {
            "required"
        } else {
            "disabled"
        },
        if config.workers_enabled {
            "enabled"
        } else {
            "disabled"
        }
    );
    Ok(())
}

fn routes_export(out: &str) -> std::io::Result<()> {
    let json = routes::export_json().map_err(io_err)?;
    std::fs::write(out, format!("{json}\n"))?;
    println!("wrote {out} ({} routes)", routes::mounted_routes().len());
    Ok(())
}

fn routes_check(file: Option<&str>) -> std::io::Result<()> {
    let json = match file {
        Some(path) => std::fs::read_to_string(path)?,
        None => routes::COMMITTED_POLICY.to_owned(),
    };
    match routes::check_policy_document(&json) {
        Ok(()) => {
            println!(
                "routes-policy OK ({} routes)",
                routes::mounted_routes().len()
            );
            Ok(())
        }
        Err(error) => {
            eprintln!("routes-policy FAILED: {error}");
            std::process::exit(3);
        }
    }
}

async fn serve() -> std::io::Result<()> {
    let config = load_config()?;
    config.validate_files().map_err(io_err)?;
    core_rs::config::assert_background_job_queue_drainable(
        config.workers_enabled,
        config.background_jobs_enabled,
        config.background_jobs_drained_externally,
    )
    .map_err(io_err)?;
    let listener_options = pg_http::net::listener_options_from_env().map_err(io_err)?;
    pg_http::net::validate_readiness_port(config.port, listener_options).map_err(io_err)?;
    // S-OPS-02: an explicitly configured metrics listener must be a loopback `ip:port`; an invalid
    // or public value is refused here, before the service (or metrics) listener is opened.
    let metrics_bind = configured_metrics_bind()?;
    let host = config.host.clone();
    let port = config.port;
    let readiness_release = config.release.clone().unwrap_or_else(|| "dev".to_owned());
    let mtls_required = config.mtls_required;
    let mtls = config.mtls.clone();
    let mtls_reload_seconds = config.mtls_reload_seconds;

    let state = AppState::connect(config)
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    // The loopback `/metrics` listener is independent of the service listener: its own socket, its
    // own thread, and only started when `METRICS_BIND` is set.
    let metrics_registry = Arc::new(HttpMetricsRegistry::new("pg_core"));
    register_core_gauges(&metrics_registry, &state);
    let foundation_gauges = Arc::new(core_rs::metrics_gauges::FoundationGauges::default());
    let mut metrics_gauges_task: Option<tokio::task::JoinHandle<()>> = None;
    if metrics_bind.is_some() {
        // Populate the database-backed alert gauges before the listener can serve a scrape, then
        // keep them fresh off the scrape path.
        foundation_gauges.refresh(&state).await;
        let collector = Arc::clone(&foundation_gauges);
        metrics_registry.register_gauge_collector(move || collector.samples());
        metrics_gauges_task = Some(core_rs::metrics_gauges::spawn_refresh_task(
            Arc::clone(&state),
            Arc::clone(&foundation_gauges),
        ));
    }
    let metrics_server = start_metrics_listener(metrics_bind.as_deref(), &metrics_registry)?;
    if metrics_server.is_some() {
        core_rs::http::install_http_metrics(Arc::clone(&metrics_registry));
    }
    // Best-effort report chrome reconciliation (P8-T02, `core-back/index.ts:379`): never stops the
    // process, revokes only incompatible defaults.
    core_rs::routes::report_host::startup::reconcile_report_chrome_defaults_best_effort(&state)
        .await;

    let mut tls_material: Option<std::sync::Arc<pg_mtls::ReloadableTlsMaterial>> = None;
    let tls = match &mtls {
        Some(paths) => Some({
            let material = std::sync::Arc::new(
                pg_mtls::ReloadableTlsMaterial::new(
                    pg_mtls::ServerTlsPaths {
                        ca_cert: paths.ca_cert.clone(),
                        server_cert: paths.server_cert.clone(),
                        server_key: paths.server_key.clone(),
                    },
                    paths.crl_paths.clone(),
                    pg_mtls::CrlPolicy::default(),
                )
                .map_err(io_err)?,
            );
            let tls = material.server_tls();
            tls_material = Some(material);
            tls
        }),
        None => {
            warn!("mTLS certificates are not configured; serving plain HTTP (MTLS_REQUIRED=false)");
            None
        }
    };

    let factory_state = state.clone();
    let server = HttpServer::new(async move |_| {
        let state = factory_state.clone();
        App::new().default_service(web::to(
            async move |request: HttpRequest, payload: ntex::web::types::Payload| {
                let state = state.clone();
                app::dispatch(state, request, payload).await
            },
        ))
    })
    .workers(worker_count())
    // Signals are handled below so systemd sees `STOPPING=1` before the drain begins.
    .disable_signals()
    .graceful_shutdown_timeout(Seconds(10));

    let listener = pg_http::net::service_listener(&host, port, listener_options.reuse_port)?;
    let local_address = listener.local_addr()?;
    let server = match &tls {
        Some(tls) => server.listen_rustls(
            listener,
            SharedCfg::new("core-rs"),
            tls.config.as_ref().clone(),
        )?,
        None => server.listen(listener, SharedCfg::new("core-rs"))?,
    };
    if let Some(readiness_port) = listener_options.readiness_port {
        pg_http::net::spawn_readiness_listener(readiness_port, readiness_release)?;
    }
    let mut server = server.run();
    let actual_bind = match &tls {
        Some(_) => format!(
            "{local_address} (TLS 1.3, client certificates {})",
            if mtls_required {
                "required"
            } else {
                "optional"
            }
        ),
        None => local_address.to_string(),
    };
    info!(bind = %actual_bind, "core-rs listening");
    let _ = sd_notify::notify(&[sd_notify::NotifyState::Ready]);
    if let Some(material) = tls_material {
        spawn_tls_reload(material, mtls_reload_seconds);
    }

    // Workers start only after the listener is bound (recorded deviation): a process that could not
    // serve must not drain a shared queue or take leader locks. `start` is a no-op when
    // `WORKER_ENABLED=false`.
    let workers = core_rs::worker_runtime::start(state.clone())
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    info!(workers = workers.names().len(), "worker runtime started");

    let outcome: std::io::Result<()> = tokio::select! {
        result = &mut server => {
            workers.stop().await;
            state.close().await;
            result
        }
        _ = shutdown_signal() => {
            info!("shutdown requested");
            let _ = sd_notify::notify(&[sd_notify::NotifyState::Stopping]);
            server.stop(true).await;
            workers.stop().await;
            state.close().await;
            let _ = sd_notify::notify(&[sd_notify::NotifyState::Stopping]);
            // Flush the terminal logger before the process exits.
            let _ = std::io::stdout().flush();
            Ok(())
        }
    };
    // Best-effort: stop the metrics listener thread and release its loopback port. A scrape in
    // flight is allowed to finish (the loop handles one connection at a time).
    if let Some(task) = metrics_gauges_task {
        task.abort();
    }
    if let Some(metrics) = metrics_server {
        metrics.shutdown();
    }
    outcome
}

/// Read and validate `METRICS_BIND` through the binary's environment loader (`.env`, process env
/// and systemd credentials), like every other core setting. `None` means the listener is disabled.
fn configured_metrics_bind() -> std::io::Result<Option<String>> {
    let env = Env::load_default().map_err(io_err)?;
    let raw = env.get_non_empty("METRICS_BIND");
    validate_metrics_bind(raw.as_deref())
}

/// Validate and normalise `METRICS_BIND` (empty/blank means disabled).
fn validate_metrics_bind(bind: Option<&str>) -> std::io::Result<Option<String>> {
    let Some(bind) = pg_http::metrics::parse_metrics_bind(bind) else {
        return Ok(None);
    };
    pg_http::metrics::validate_loopback_bind(&bind).map_err(io_err)?;
    Ok(Some(bind))
}

/// Start the loopback `/metrics` listener for `bind`; `None` when metrics are disabled.
fn start_metrics_listener(
    bind: Option<&str>,
    registry: &Arc<HttpMetricsRegistry>,
) -> std::io::Result<Option<LoopbackMetricsServer>> {
    let Some(bind) = validate_metrics_bind(bind)? else {
        return Ok(None);
    };
    let server = LoopbackMetricsServer::spawn(&bind, Arc::clone(registry)).map_err(io_err)?;
    info!(bind = %server.local_addr(), "metrics listener started");
    Ok(Some(server))
}

/// Register the process gauges served by `/metrics` (S-OPS-02).
///
/// The collectors are lock-free from the registry's point of view: each scrape reads the worker
/// registry, the main pool counters and the in-memory leader keys. No SQL and no network call runs
/// on the metrics thread.
fn register_core_gauges(registry: &HttpMetricsRegistry, state: &Arc<AppState>) {
    let workers = Arc::clone(state);
    registry.register_gauge_collector(move || worker_samples(&workers.workers.all()));

    let pool = Arc::clone(state);
    registry.register_gauge_collector(move || {
        pool_samples(pool.pools.main.size(), pool.pools.main.num_idle())
    });

    let leader = Arc::clone(state);
    registry.register_gauge_collector(move || {
        let held = leader
            .leader
            .as_ref()
            .map(|election| election.held())
            .unwrap_or_default();
        leader_samples(&held)
    });
}

/// Worker gauges: registered count and workers whose last tick recorded an error.
fn worker_samples(workers: &[core_rs::workers::WorkerView]) -> Vec<GaugeSample> {
    let unhealthy = workers
        .iter()
        .filter(|worker| worker.last_error.is_some())
        .count();
    vec![
        GaugeSample::uint(
            "pg_core_workers_registered",
            "Workers registered in this process.",
            workers.len() as u64,
        ),
        GaugeSample::uint(
            "pg_core_workers_unhealthy",
            "Registered workers whose last tick recorded an error.",
            unhealthy as u64,
        ),
    ]
}

/// Main-pool gauges (`sqlx` counters, no query).
fn pool_samples(size: u32, idle: usize) -> Vec<GaugeSample> {
    vec![
        GaugeSample::uint(
            "pg_core_db_pool_connections",
            "Connections open in the main database pool.",
            u64::from(size),
        ),
        GaugeSample::uint(
            "pg_core_db_pool_idle",
            "Idle connections in the main database pool.",
            idle as u64,
        ),
    ]
}

/// Leader gauges: whether this process holds any singleton key, plus one labelled series per
/// expected key (`pg_core_leader_held{key="..."}`), so a dashboard shows a stable set of series.
fn leader_samples(held: &[String]) -> Vec<GaugeSample> {
    let mut samples = vec![
        GaugeSample::uint(
            "pg_core_leader",
            "1 when this process holds at least one singleton leader key.",
            u64::from(!held.is_empty()),
        ),
        GaugeSample::uint(
            "pg_core_leader_keys_held",
            "Singleton leader keys held by this process.",
            held.len() as u64,
        ),
    ];
    samples.extend(pg_db::EXPECTED_SINGLETON_KEYS.iter().map(|key| {
        let value = u64::from(held.iter().any(|held_key| held_key.as_str() == *key));
        GaugeSample::uint(
            "pg_core_leader_held",
            "1 when this process holds the named singleton leader key.",
            value,
        )
        .with_label("key", *key)
    }));
    samples
}

fn worker_count() -> usize {
    std::env::var("CORE_WORKERS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|count| count.max(1))
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(std::num::NonZeroUsize::get)
                .unwrap_or(1)
        })
}

/// Reload the mTLS leaf/CA/CRL material on a timer and on `SIGHUP` without rebinding.
fn spawn_tls_reload(material: std::sync::Arc<pg_mtls::ReloadableTlsMaterial>, seconds: u64) {
    if seconds > 0 {
        let material = material.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(seconds));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                reload_tls(&material);
            }
        });
    }
    #[cfg(unix)]
    {
        tokio::spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};
            let Ok(mut hangup) = signal(SignalKind::hangup()) else {
                return;
            };
            loop {
                hangup.recv().await;
                reload_tls(&material);
            }
        });
    }
}

fn reload_tls(material: &std::sync::Arc<pg_mtls::ReloadableTlsMaterial>) {
    match material.reload_from_disk() {
        Ok(pg_mtls::ReloadOutcome::Reloaded { generation }) => {
            info!(generation, "mTLS material reloaded")
        }
        Ok(pg_mtls::ReloadOutcome::Unchanged { .. }) => {}
        Err(error) => warn!(%error, "mTLS reload failed; keeping the previous material"),
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = match signal(SignalKind::terminate()) {
            Ok(stream) => stream,
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };
        tokio::select! {
            _ = terminate.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rs::workers::WorkerView;
    use pg_http::metrics::MetricValue;

    fn scrape(addr: std::net::SocketAddr) -> String {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(addr).expect("connect to loopback metrics");
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout");
        stream
            .write_all(b"GET /metrics HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
            .expect("write scrape");
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("read scrape");
        response
    }

    #[test]
    fn metrics_are_disabled_when_the_bind_is_unset_or_blank() {
        for unset in [None, Some(""), Some("   ")] {
            assert_eq!(validate_metrics_bind(unset).expect("disabled"), None);
        }
        let registry = Arc::new(HttpMetricsRegistry::new("pg_core"));
        assert!(start_metrics_listener(None, &registry)
            .expect("disabled")
            .is_none());
    }

    #[test]
    fn metrics_refuse_a_public_or_invalid_bind_before_listening() {
        let public = validate_metrics_bind(Some("0.0.0.0:9600")).expect_err("public bind");
        assert!(public.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));

        let wildcard = validate_metrics_bind(Some("[::]:9600")).expect_err("wildcard v6");
        assert!(wildcard.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));

        for invalid in ["localhost:9600", "127.0.0.1", "not-a-address"] {
            let error = validate_metrics_bind(Some(invalid)).expect_err(invalid);
            assert!(error.to_string().contains("METRICS_BIND_INVALID"));
        }

        // The listener start path refuses too, and opens no socket.
        let registry = Arc::new(HttpMetricsRegistry::new("pg_core"));
        let started = start_metrics_listener(Some("0.0.0.0:19100"), &registry);
        let error = started.expect_err("public bind must be refused");
        assert!(error.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));
        let loopback = validate_metrics_bind(Some("127.0.0.1:9600")).expect("loopback");
        assert!(loopback.is_some());
        let loopback_v6 = validate_metrics_bind(Some("[::1]:9600")).expect("loopback v6");
        assert!(loopback_v6.is_some());
    }

    #[test]
    fn the_metrics_listener_serves_prometheus_text_and_stops_cleanly() {
        let registry = Arc::new(HttpMetricsRegistry::new("pg_core"));
        registry.observe(200, 3.5);
        registry.observe(503, 12.0);
        let started = start_metrics_listener(Some("127.0.0.1:0"), &registry);
        let server = started.expect("spawn metrics").expect("metrics enabled");
        assert!(server.local_addr().ip().is_loopback());

        let response = scrape(server.local_addr());
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(response.contains("text/plain; version=0.0.4; charset=utf-8"));
        assert!(response.contains("# TYPE pg_core_http_requests_total counter\n"));
        assert!(response.contains("pg_core_http_requests_total 2\n"));
        assert!(response.contains("# TYPE pg_core_http_request_duration_ms histogram\n"));
        assert!(response.contains("pg_core_http_responses_total{class=\"2xx\"} 1\n"));
        assert!(response.contains("pg_core_http_responses_total{class=\"5xx\"} 1\n"));
        assert!(response.contains("# TYPE pg_core_uptime_seconds gauge\n"));
        server.shutdown();
    }

    #[test]
    fn worker_gauges_report_registered_and_unhealthy_counts() {
        let mut failed = WorkerView::new("Poll", true, true);
        failed.last_error = Some("inquiry runtime is not configured".to_owned());
        let workers = vec![WorkerView::new("OutboxRelayWorker", true, false), failed];
        let samples = worker_samples(&workers);
        let by_name = |name: &str| {
            samples
                .iter()
                .find(|sample| sample.name == name)
                .map(|sample| sample.value)
        };
        assert_eq!(
            by_name("pg_core_workers_registered"),
            Some(MetricValue::Uint(2))
        );
        assert_eq!(
            by_name("pg_core_workers_unhealthy"),
            Some(MetricValue::Uint(1))
        );
    }

    #[test]
    fn pool_gauges_report_the_main_pool_counters() {
        let samples = pool_samples(12, 7);
        assert_eq!(samples[0].name, "pg_core_db_pool_connections");
        assert_eq!(samples[0].value, MetricValue::Uint(12));
        assert_eq!(samples[1].name, "pg_core_db_pool_idle");
        assert_eq!(samples[1].value, MetricValue::Uint(7));
    }

    #[test]
    fn leader_gauges_emit_one_labelled_series_per_expected_key() {
        let held = vec![
            "LedgerCheckpointWorker".to_owned(),
            "PlatformMonitorWorker".to_owned(),
        ];
        let registry = HttpMetricsRegistry::new("pg_core");
        registry.register_gauge_collector(move || leader_samples(&held));
        let text = registry.render();

        assert!(text.contains("# TYPE pg_core_leader gauge\n"));
        assert!(text.contains("\npg_core_leader 1\n"));
        assert!(text.contains("\npg_core_leader_keys_held 2\n"));
        assert_eq!(
            text.matches("# TYPE pg_core_leader_held gauge").count(),
            1,
            "one family header: {text}"
        );
        assert!(
            text.contains("pg_core_leader_held{key=\"LedgerCheckpointWorker\"} 1\n"),
            "{text}"
        );
        assert!(
            text.contains("pg_core_leader_held{key=\"PlatformMonitorWorker\"} 1\n"),
            "{text}"
        );
        assert!(text.contains("pg_core_leader_held{key=\"RetentionWorker\"} 0\n"));
        assert_eq!(
            text.matches("pg_core_leader_held{key=").count(),
            pg_db::EXPECTED_SINGLETON_KEYS.len()
        );

        // No leader election attached (workers disabled): every key reads 0.
        let idle = leader_samples(&[]);
        assert_eq!(idle[0].value, MetricValue::Uint(0));
    }
}
