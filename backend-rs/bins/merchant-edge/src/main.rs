//! `merchant-edge` — the merchant-back edge of the payment gateway (Rust/ntex port).
//!
//! Phase P2-T04: all 105 merchant API routes of `backend-rs/tests/golden-vectors/route-inventory`
//! plus `/health`, the `/sandbox/*` wildcard of the Sandbox Studio proxy, contract translation,
//! zReady validation, uploads, limiters, cookie sessions and the POS SSE stream.
//!
//! ```
//! merchant-edge serve              # run the edge (PORT 4102 by default)
//! merchant-edge config validate    # validate CORE_BACK_URL(S), mTLS files and limits
//! merchant-edge routes             # print the registered route table
//! ```

#![forbid(unsafe_code)]
// The error envelope (`code`/`message`/`details`/`reference`) is intentionally a small owned
// struct; boxing every `Result` would obscure the request handlers for a 152-byte value.
#![allow(clippy::result_large_err)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::sync::Arc;

use clap::{Parser, Subcommand};
use ntex::time::Seconds;
use ntex::web::{self, App, HttpRequest, HttpServer};
use ntex::SharedCfg;
use tracing::info;
use tracing_subscriber::EnvFilter;

use merchant_edge::app::AppState;
use merchant_edge::config::EdgeConfig;
use merchant_edge::routes::ROUTES;
use merchant_edge::server::{handle, spawn_metrics_listener, METRICS_PREFIX};

#[derive(Parser, Debug)]
#[command(
    name = "merchant-edge",
    version,
    about = "merchant-back edge (Rust port)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the HTTP server.
    Serve,
    /// Configuration helpers.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Print the registered routes.
    Routes,
}

#[derive(Subcommand, Debug)]
enum ConfigCommand {
    Validate,
}

#[ntex::main(name = "merchant-edge", signals = true)]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    match Cli::parse().command.unwrap_or(Command::Serve) {
        Command::Serve => {
            let config = EdgeConfig::load().map_err(config_error)?;
            let listener_options = pg_http::net::listener_options_from_env().map_err(io_err)?;
            validate_listener_options(config.port, listener_options).map_err(io_err)?;
            let release = release();
            let commit = commit();
            serve_with_listener(config, release, commit, listener_options).await
        }
        Command::Config {
            command: ConfigCommand::Validate,
        } => {
            EdgeConfig::load().map_err(config_error)?;
            if let Some(bind) = pg_http::metrics::metrics_bind_from_env() {
                pg_http::metrics::validate_loopback_bind(&bind).map_err(io_err)?;
            }
            println!("config OK");
            Ok(())
        }
        Command::Routes => {
            for route in ROUTES.iter() {
                println!("{:6} {}", route.method, route.pattern);
            }
            println!("{} routes", ROUTES.len());
            Ok(())
        }
    }
}

fn io_err(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

fn validate_listener_options(
    service_port: u16,
    options: pg_http::net::ListenerOptions,
) -> Result<(), String> {
    pg_http::net::validate_readiness_port(service_port, options)
}

fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host)
}

/// Bind the service listener (plain or `SO_REUSEPORT` per `PGCTL_LISTEN_REUSE_PORT`) and attach
/// the optional loopback readiness listener (`PGCTL_READINESS_PORT`) only after the service socket
/// is bound.
async fn serve_with_listener(
    config: EdgeConfig,
    release: String,
    commit: String,
    listener_options: pg_http::net::ListenerOptions,
) -> std::io::Result<()> {
    let bind_host = config.bind_host.clone();
    let port = config.port;
    let max_streams = config.max_streams_per_ip;
    let mut state =
        AppState::production(config, release.clone(), commit).map_err(std::io::Error::other)?;
    let metrics = Arc::new(pg_http::metrics::HttpMetricsRegistry::new(METRICS_PREFIX));
    state.metrics = Arc::clone(&metrics);
    let app_state = Arc::new(state);
    let metrics_server = spawn_metrics_listener(metrics).map_err(io_err)?;
    let metrics_addr = metrics_server.as_ref().map_or_else(
        || "disabled".to_owned(),
        |server| server.local_addr().to_string(),
    );
    let workers = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1);
    let listener = pg_http::net::service_listener(
        strip_ipv6_brackets(&bind_host),
        port,
        listener_options.reuse_port,
    )?;
    let local_address = listener.local_addr()?;
    let server = HttpServer::new(async move |_| {
        let state = Arc::clone(&app_state);
        App::new().service(web::resource("/{tail}*").to(
            async move |req: HttpRequest, payload: web::types::Payload| {
                handle(Arc::clone(&state), req, payload).await
            },
        ))
    })
    .workers(workers)
    .graceful_shutdown_timeout(Seconds(10))
    .listen(listener, SharedCfg::new("merchant-edge"))?;
    if let Some(readiness_port) = listener_options.readiness_port {
        pg_http::net::spawn_readiness_listener(readiness_port, release)?;
    }
    info!(
        bind = %local_address,
        max_streams_per_ip = max_streams,
        reuse_port = listener_options.reuse_port,
        metrics = %metrics_addr,
        "merchant-edge listening"
    );
    let outcome = server
        .run()
        .await
        .map_err(|error| std::io::Error::other(format!("{bind_host}:{port}: {error}")));
    // Hold the optional listener until the server stops; dropping it detaches the thread.
    drop(metrics_server);
    outcome
}

fn release() -> String {
    std::env::var("APP_RELEASE")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "dev".to_owned())
}

fn commit() -> String {
    std::env::var("APP_COMMIT")
        .or_else(|_| std::env::var("GIT_COMMIT"))
        .unwrap_or_else(|_| "unknown".to_owned())
}

fn config_error(error: merchant_edge::config::ConfigError) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_route_table_matches_the_inventory_size() {
        // 105 inventory API routes + /health + the `/sandbox/{*rest}` wildcard + the Evolution and
        // system-finalization routes that postdate the TypeScript inventory + `/options/:kind`.
        assert_eq!(ROUTES.len(), 126);
    }

    #[test]
    fn listener_options_validation_accepts_plain_and_distinct_readiness_port() {
        let plain = pg_http::net::parse_listener_options(None, None).expect("default");
        assert!(!plain.reuse_port);
        assert_eq!(plain.readiness_port, None);
        assert!(validate_listener_options(4102, plain).is_ok());

        let handoff =
            pg_http::net::parse_listener_options(Some("1"), Some("44102")).expect("handoff");
        assert!(handoff.reuse_port);
        assert_eq!(handoff.readiness_port, Some(44_102));
        assert!(validate_listener_options(4102, handoff).is_ok());

        let readiness_only =
            pg_http::net::parse_listener_options(Some("0"), Some("44102")).expect("readiness");
        assert!(!readiness_only.reuse_port);
        assert!(validate_listener_options(4102, readiness_only).is_ok());
    }

    #[test]
    fn listener_options_validation_rejects_port_collision_and_zero() {
        let colliding = pg_http::net::ListenerOptions {
            reuse_port: true,
            readiness_port: Some(4102),
        };
        assert!(validate_listener_options(4102, colliding).is_err());

        let zero = pg_http::net::ListenerOptions {
            reuse_port: false,
            readiness_port: Some(0),
        };
        assert!(validate_listener_options(4102, zero).is_err());
        assert!(pg_http::net::parse_listener_options(Some("invalid"), None).is_err());
    }

    #[test]
    fn strip_ipv6_brackets_normalizes_bracketed_hosts() {
        assert_eq!(strip_ipv6_brackets("[::1]"), "::1");
        assert_eq!(strip_ipv6_brackets("::1"), "::1");
        assert_eq!(strip_ipv6_brackets("0.0.0.0"), "0.0.0.0");
    }

    #[test]
    fn the_metrics_listener_refuses_a_non_loopback_bind() {
        let registry = Arc::new(pg_http::metrics::HttpMetricsRegistry::new(METRICS_PREFIX));
        let error = pg_http::metrics::LoopbackMetricsServer::spawn("0.0.0.0:9102", registry)
            .expect_err("a public bind must be refused");
        assert!(error.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));
        assert!(pg_http::metrics::validate_loopback_bind("127.0.0.1:9102").is_ok());
    }
}
