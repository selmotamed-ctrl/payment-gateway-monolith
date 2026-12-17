//! `fake-rails-rs` binary entrypoint.
//!
//! `serve` starts the HTTP emulator; `db migrate` creates/upgrades the SQLite store; `db reset`
//! deletes it and recreates an empty, migrated store.

#![forbid(unsafe_code)]
#![allow(clippy::result_large_err)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::sync::Arc;

use clap::{Parser, Subcommand};
use ntex::web::{self, App, HttpServer};
use ntex::{time::Seconds, SharedCfg};
use tracing::info;

use fake_rails_rs::config::Config;
use fake_rails_rs::http::ntex_dispatch;
use fake_rails_rs::state::AppState;

const SERVICE: &str = "fake-rails-rs";

#[derive(Parser, Debug)]
#[command(
    name = "fake-rails-rs",
    version,
    about = "Fake Payment Rails emulator (Rust port)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the HTTP server (default).
    Serve,
    /// Database maintenance.
    Db {
        #[command(subcommand)]
        command: DbCommand,
    },
}

#[derive(Subcommand, Debug)]
enum DbCommand {
    /// Create or upgrade the embedded SQLite schema.
    Migrate,
    /// Delete the SQLite store (including WAL/SHM) and recreate it.
    Reset,
}

#[ntex::main(name = "fake-rails-rs", signals = true)]
async fn main() -> std::io::Result<()> {
    let config = Config::from_process_env().map_err(io_err)?;
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(config.log_level.clone())),
        )
        .init();
    match Cli::parse().command.unwrap_or(Command::Serve) {
        Command::Serve => serve(config).await,
        Command::Db {
            command: DbCommand::Migrate,
        } => {
            let state = AppState::new(config).map_err(io_err)?;
            let scenarios = state
                .db
                .count("SELECT COUNT(*) FROM fake_rail_scenarios", vec![])
                .map_err(io_err)?;
            let accounts = state
                .db
                .count("SELECT COUNT(*) FROM fake_accounts", vec![])
                .map_err(io_err)?;
            let version = state.db.schema_version().unwrap_or(0);
            println!(
                "fake-rails-rs database migrated (schema v{}): {} scenarios, {} test accounts",
                version, scenarios, accounts
            );
            Ok(())
        }
        Command::Db {
            command: DbCommand::Reset,
        } => {
            for suffix in ["", "-wal", "-shm"] {
                let path = format!("{}{suffix}", config.db_path);
                let _ = std::fs::remove_file(path);
            }
            let state = AppState::new(config).map_err(io_err)?;
            let accounts = state
                .db
                .count("SELECT COUNT(*) FROM fake_accounts", vec![])
                .map_err(io_err)?;
            println!("fake-rails-rs database reset: {} test accounts", accounts);
            Ok(())
        }
    }
}

fn io_err(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

async fn serve(config: Config) -> std::io::Result<()> {
    let listener_options = pg_http::net::listener_options_from_env().map_err(io_err)?;
    validate_listener_options(config.port, listener_options).map_err(io_err)?;
    let host = config.host.clone();
    let port = config.port;
    let readiness_release = release();
    let node_env = config.node_env.clone();
    let data_path = config.db_path.clone();
    // S-SEC-10: build the optional TLS material before the listener exists, so a bad certificate is
    // a startup error instead of a half-configured public port.
    let tls = fake_rails_rs::tls::server_config(&config).map_err(io_err)?;
    let state = Arc::new(AppState::new(config).map_err(io_err)?);
    // S-OPS-02: `METRICS_BIND` is optional and loopback-only; the thread lives for the process.
    let metrics_bind = pg_http::metrics::metrics_bind_from_env();
    let metrics_server = match &metrics_bind {
        Some(bind) => Some(
            pg_http::metrics::LoopbackMetricsServer::spawn(bind, state.metrics.clone())
                .map_err(io_err)?,
        ),
        None => None,
    };
    let listener = pg_http::net::service_listener(
        strip_ipv6_brackets(&host),
        port,
        listener_options.reuse_port,
    )?;
    let local_address = listener.local_addr()?;
    let factory_state = state.clone();
    let server = HttpServer::new(move |_: &()| {
        let state = (*factory_state).clone();
        async move {
            App::default()
                .with_config(web::WebAppConfig::new().set_value(state))
                .service(web::resource("/{tail}*").to(ntex_dispatch))
        }
    })
    .workers(workers_from_env())
    .graceful_shutdown_timeout(Seconds(10));
    let tls_enabled = tls.is_some();
    let server = match tls {
        Some(config) => server.listen_rustls(listener, SharedCfg::new(SERVICE), config)?,
        None => server.listen(listener, SharedCfg::new(SERVICE))?,
    };
    if let Some(readiness_port) = listener_options.readiness_port {
        pg_http::net::spawn_readiness_listener(readiness_port, readiness_release)?;
    }
    fake_rails_rs::automation::spawn_background(state.clone());
    info!(
        bind = %local_address,
        env = %node_env,
        db = %data_path,
        reuse_port = listener_options.reuse_port,
        tls = tls_enabled,
        metrics = ?metrics_bind,
        "{SERVICE} listening"
    );
    let _metrics_server = metrics_server;
    server.run().await
}

fn workers_from_env() -> usize {
    std::env::var("FAKE_RAILS_WORKERS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(8)
        .clamp(1, 16)
}

fn validate_listener_options(
    service_port: u16,
    options: pg_http::net::ListenerOptions,
) -> Result<(), String> {
    pg_http::net::validate_readiness_port(service_port, options)
}

fn release() -> String {
    std::env::var("APP_RELEASE")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "dev".to_owned())
}

fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listener_options_validation_accepts_plain_and_distinct_readiness_port() {
        let plain = pg_http::net::parse_listener_options(None, None).expect("default");
        assert!(!plain.reuse_port);
        assert_eq!(plain.readiness_port, None);
        assert!(validate_listener_options(4104, plain).is_ok());

        let handoff =
            pg_http::net::parse_listener_options(Some("1"), Some("44104")).expect("handoff");
        assert!(handoff.reuse_port);
        assert_eq!(handoff.readiness_port, Some(44_104));
        assert!(validate_listener_options(4104, handoff).is_ok());
    }

    #[test]
    fn listener_options_validation_rejects_port_collision_and_zero() {
        let colliding = pg_http::net::ListenerOptions {
            reuse_port: true,
            readiness_port: Some(4104),
        };
        assert!(validate_listener_options(4104, colliding).is_err());

        let zero = pg_http::net::ListenerOptions {
            reuse_port: false,
            readiness_port: Some(0),
        };
        assert!(validate_listener_options(4104, zero).is_err());
        assert!(pg_http::net::parse_listener_options(Some("nope"), None).is_err());
    }

    #[test]
    fn strip_ipv6_brackets_normalizes_bracketed_hosts() {
        assert_eq!(strip_ipv6_brackets("[::1]"), "::1");
        assert_eq!(strip_ipv6_brackets("::1"), "::1");
        assert_eq!(strip_ipv6_brackets("127.0.0.1"), "127.0.0.1");
    }
}
