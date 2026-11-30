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
use merchant_edge::server::handle;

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
            pg_http::net::validate_readiness_port(config.port, listener_options).map_err(io_err)?;
            let release = release();
            let commit = commit();
            if listener_options.reuse_port {
                serve_with_reuse_listener(config, release, commit, listener_options).await
            } else {
                if let Some(readiness_port) = listener_options.readiness_port {
                    pg_http::net::spawn_readiness_listener(readiness_port, release.clone())
                        .map_err(io_err)?;
                }
                merchant_edge::server::serve(config, release, commit).await
            }
        }
        Command::Config {
            command: ConfigCommand::Validate,
        } => {
            EdgeConfig::load().map_err(config_error)?;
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

/// The `SO_REUSEPORT` path: the same application shell as `server::serve`, but on a pre-bound
/// listener so `@next` can share the port. The default path still uses `server::serve` exactly.
async fn serve_with_reuse_listener(
    config: EdgeConfig,
    release: String,
    commit: String,
    listener_options: pg_http::net::ListenerOptions,
) -> std::io::Result<()> {
    let bind_host = config.bind_host.clone();
    let port = config.port;
    let max_streams = config.max_streams_per_ip;
    let state = Arc::new(
        AppState::production(config, release.clone(), commit).map_err(std::io::Error::other)?,
    );
    let app_state = state.clone();
    let workers = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1);
    let listener = pg_http::net::service_listener(&bind_host, port, true)?;
    let local_address = listener.local_addr()?;
    if let Some(readiness_port) = listener_options.readiness_port {
        pg_http::net::spawn_readiness_listener(readiness_port, release)?;
    }
    info!(
        bind = %local_address,
        max_streams_per_ip = max_streams,
        "merchant-edge listening (SO_REUSEPORT)"
    );
    HttpServer::new(async move |_| {
        let state = Arc::clone(&app_state);
        App::new().service(web::resource("/{tail}*").to(
            async move |req: HttpRequest, payload: web::types::Payload| {
                handle(Arc::clone(&state), req, payload).await
            },
        ))
    })
    .workers(workers)
    .graceful_shutdown_timeout(Seconds(10))
    .listen(listener, SharedCfg::new("merchant-edge"))?
    .run()
    .await
    .map_err(|error| std::io::Error::other(format!("{bind_host}:{port}: {error}")))
}

fn release() -> String {
    std::env::var("APP_RELEASE").unwrap_or_else(|_| "dev".to_owned())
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
        // 105 inventory API routes + /health + the `/sandbox/{*rest}` wildcard.
        assert_eq!(ROUTES.len(), 107);
    }
}
