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
use std::time::Duration;

use clap::{Parser, Subcommand};
use ntex::time::Seconds;
use ntex::web::{self, App, HttpRequest, HttpServer};
use ntex::SharedCfg;
use pg_config::Env;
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
    /// Seed the platform reference data (`prisma/seed.ts`).
    Base,
    /// Seed the Fake Rails bridge (`prisma/seedFakeRails.ts`).
    #[command(name = "fake-rails")]
    FakeRails,
    /// Seed the multi-year synthetic operational history (`prisma/syntheticSeeder/index.ts`).
    Synthetic(Box<core_rs::synthetic_seed::cli::SyntheticArgs>),
}

#[ntex::main(name = "core-rs", signals = false)]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    let result = match cli.command.unwrap_or(Command::Serve) {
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
            SeedCommand::FakeRails => {
                let token = std::env::var("FAKE_RAILS_SEEDER_TOKEN")
                    .map_err(|_| "FAKE_RAILS_SEEDER_TOKEN is required".to_owned())?;
                let public_base_url = std::env::var("FAKE_RAILS_PUBLIC_BASE_URL")
                    .unwrap_or_else(|_| "http://127.0.0.1:8444".to_owned());
                let allowed_hosts = std::env::var("FAKE_RAILS_ALLOWED_HOSTS")
                    .unwrap_or_default()
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .collect();
                let options = core_rs::seed::FakeRailsSeedOptions {
                    public_base_url: public_base_url.clone(),
                    browser_base_url: std::env::var("FAKE_RAILS_BROWSER_BASE_URL").ok(),
                    seeder_token: token,
                    allowed_hosts,
                    plaintext: env_bool("SEED_PLAINTEXT_SECRETS", false),
                    execution_plane: std::env::var("EXECUTION_PLANE").ok(),
                    sandbox_db_name: std::env::var("SANDBOX_DB_NAME").ok(),
                    node_env_production: std::env::var("NODE_ENV").ok().as_deref()
                        == Some("production"),
                    plane_fence_allow_fake_rails_on_live: env_bool(
                        "PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE",
                        false,
                    ),
                };
                let summary = core_rs::seed::seed_fake_rails(&pool, &options)
                    .await
                    .map_err(|error| error.to_string())?;
                println!("{}", summary.summary_line());
                Ok(())
            }
            SeedCommand::Synthetic(args) => core_rs::synthetic_seed::cli::execute(&pool, *args)
                .await
                .map_err(|error| error.to_string()),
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

async fn audit_command(command: cli::audit::AuditCommand) -> std::io::Result<()> {
    let config = load_config()?;
    let pool = pg_db::connect_pool(&config.database.primary)
        .await
        .map_err(io_err)?;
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
    let host = config.host.clone();
    let port = config.port;
    let readiness_release = config.release.clone().unwrap_or_else(|| "dev".to_owned());
    let mtls_required = config.mtls_required;
    let mtls = config.mtls.clone();
    let mtls_reload_seconds = config.mtls_reload_seconds;

    let state = AppState::connect(config)
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?;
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

    tokio::select! {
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
    }
}

fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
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
