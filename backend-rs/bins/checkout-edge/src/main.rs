//! `checkout-edge` — Rust port of `checkout-back`.
//!
//! Serves the real checkout routes on plain HTTP (Nginx terminates TLS), with an mTLS client to
//! core. See `README.md` for the route table, environment and known deviations.

#![forbid(unsafe_code)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use clap::{Parser, Subcommand};
use pg_config::Env;
use std::sync::Arc;
use tracing::info;

use checkout_edge::config::CheckoutConfig;
use checkout_edge::core::{CoreClient, ReqwestTransport};
use checkout_edge::server::{run_server_with_listener, spawn_metrics_listener};
use checkout_edge::EdgeService;

const SERVICE: &str = "checkout-back";

#[derive(Parser, Debug)]
#[command(
    name = "checkout-edge",
    version,
    about = "checkout-back edge (Rust port)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    Serve,
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

#[derive(Subcommand, Debug)]
enum ConfigCommand {
    Validate,
}

#[ntex::main(name = "checkout-edge", signals = true)]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    match Cli::parse().command.unwrap_or(Command::Serve) {
        Command::Serve => serve().await,
        Command::Config {
            command: ConfigCommand::Validate,
        } => config_validate(),
    }
}

fn io_err(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

fn load_config() -> std::io::Result<CheckoutConfig> {
    let env = Env::load_default().map_err(io_err)?;
    CheckoutConfig::load(&env).map_err(io_err)
}

fn config_validate() -> std::io::Result<()> {
    let config = load_config()?;
    if let Some(bind) = pg_http::metrics::metrics_bind_from_env() {
        pg_http::metrics::validate_loopback_bind(&bind).map_err(io_err)?;
    }
    // Build the TLS config and the reqwest client once so a missing/unreadable certificate is a
    // configuration failure instead of a runtime 500 on the first request.
    ReqwestTransport::new(&config.mtls, config.request_timeout).map_err(io_err)?;
    println!(
        "config OK ({} live node(s), sandbox {})",
        config.live_urls().len(),
        if config.sandbox_urls().is_some() {
            "configured"
        } else {
            "not configured"
        }
    );
    Ok(())
}

async fn serve() -> std::io::Result<()> {
    let config = Arc::new(load_config()?);
    let listener_options = pg_http::net::listener_options_from_env().map_err(io_err)?;
    validate_listener_options(config.port, listener_options).map_err(io_err)?;
    let readiness_release = config.release.clone();
    let transport = ReqwestTransport::new(&config.mtls, config.request_timeout).map_err(io_err)?;
    let core = Arc::new(CoreClient::from_config(&config, Arc::new(transport)));
    let service = Arc::new(EdgeService::new(config.clone(), core));
    let metrics_server = spawn_metrics_listener(Arc::clone(service.metrics())).map_err(io_err)?;
    let metrics_addr = metrics_server.as_ref().map_or_else(
        || "disabled".to_owned(),
        |server| server.local_addr().to_string(),
    );
    let bind = bind_address(&config.bind_host, config.port);

    // A tiny startup probe makes a broken environment visible before the listen line: the same
    // validations run in `config validate`.
    info!(
        service = SERVICE,
        bind = %bind,
        release = %config.release,
        commit = %config.commit,
        live_nodes = config.live_urls().len(),
        sandbox = config.sandbox_urls().is_some(),
        json_limit = config.json_limit,
        inbound_limit = config.inbound_limit,
        reuse_port = listener_options.reuse_port,
        metrics = %metrics_addr,
        "checkout edge starting"
    );

    let listener = pg_http::net::service_listener(
        strip_ipv6_brackets(&config.bind_host),
        config.port,
        listener_options.reuse_port,
    )?;
    if let Some(readiness_port) = listener_options.readiness_port {
        pg_http::net::spawn_readiness_listener(readiness_port, readiness_release)?;
    }
    let outcome = run_server_with_listener(service, listener).await;
    // Hold the optional listener until the server stops; dropping it detaches the thread.
    drop(metrics_server);
    outcome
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

/// Format an IPv4/IPv6 socket address for diagnostics (`::` → `[::]:4103`).
#[must_use]
fn bind_address(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_address_formats_ipv6() {
        assert_eq!(bind_address("0.0.0.0", 4103), "0.0.0.0:4103");
        assert_eq!(bind_address("127.0.0.1", 4103), "127.0.0.1:4103");
        assert_eq!(bind_address("::", 4103), "[::]:4103");
        assert_eq!(bind_address("::1", 4103), "[::1]:4103");
        assert_eq!(bind_address("[::1]", 4103), "[::1]:4103");
    }

    #[test]
    fn strip_ipv6_brackets_normalizes_bracketed_hosts() {
        assert_eq!(strip_ipv6_brackets("[::1]"), "::1");
        assert_eq!(strip_ipv6_brackets("::1"), "::1");
        assert_eq!(strip_ipv6_brackets("0.0.0.0"), "0.0.0.0");
    }

    #[test]
    fn the_metrics_listener_refuses_a_non_loopback_bind() {
        let registry = Arc::new(pg_http::metrics::HttpMetricsRegistry::new(
            checkout_edge::server::METRICS_PREFIX,
        ));
        let error = pg_http::metrics::LoopbackMetricsServer::spawn("0.0.0.0:9103", registry)
            .expect_err("a public bind must be refused");
        assert!(error.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));
        assert!(pg_http::metrics::validate_loopback_bind("127.0.0.1:9103").is_ok());
    }

    #[test]
    fn listener_options_validation_accepts_plain_and_distinct_readiness_port() {
        let plain = pg_http::net::parse_listener_options(None, None).expect("default");
        assert!(!plain.reuse_port);
        assert_eq!(plain.readiness_port, None);
        assert!(validate_listener_options(4103, plain).is_ok());

        let handoff =
            pg_http::net::parse_listener_options(Some("true"), Some("44103")).expect("handoff");
        assert!(handoff.reuse_port);
        assert_eq!(handoff.readiness_port, Some(44_103));
        assert!(validate_listener_options(4103, handoff).is_ok());

        let readiness_only =
            pg_http::net::parse_listener_options(Some("false"), Some("44103")).expect("readiness");
        assert!(!readiness_only.reuse_port);
        assert!(validate_listener_options(4103, readiness_only).is_ok());
    }

    #[test]
    fn listener_options_validation_rejects_port_collision_and_zero() {
        let colliding = pg_http::net::ListenerOptions {
            reuse_port: true,
            readiness_port: Some(4103),
        };
        assert!(validate_listener_options(4103, colliding).is_err());

        let zero = pg_http::net::ListenerOptions {
            reuse_port: false,
            readiness_port: Some(0),
        };
        assert!(validate_listener_options(4103, zero).is_err());
        assert!(pg_http::net::parse_listener_options(Some("maybe"), None).is_err());
    }
}
