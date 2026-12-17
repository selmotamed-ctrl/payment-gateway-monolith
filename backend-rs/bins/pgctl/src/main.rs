//! Binary wiring.
//!
//! `pgctl` is the operator-facing entry point of the Rust deploy engine (chapter 7 §3): config
//! validation/import, planning, provisioning, releases, PKI, secrets, local/lab stacks, stress
//! runs and Sandbox reference sync. Exit codes follow chapter 3 §10 (0 ok, 1 failure, 2 usage,
//! 3 precondition — the environment cannot satisfy the command).

#![forbid(unsafe_code)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod agent_guard;
mod attestation;
mod build;
mod cli;
mod commands;
mod commands_cutover;
mod commands_firewall;
mod commands_lab;
mod commands_local;
mod commands_ops;
mod commands_provision;
mod commands_release;
mod commands_secrets;
mod commands_state;
mod commands_stress;
mod commands_verify;
mod config_load;
mod credential_upload;
mod cutover;
mod db_urls;
mod deploy_remote;
mod fast_deploy;
mod fast_scope;
mod lab;
mod orchestrate;
mod pki;
mod preflight;
mod provision_exec;
mod redact;
mod release;
mod sandbox_sync;
mod scram;
mod secrets;
mod service_backup_daemon;
mod service_minio;
mod service_nginx;
mod service_object_storage;
mod service_observability;
mod service_uat;
mod ssh;
mod state;
mod state_backup;
mod stress;
mod util;
mod watch;

use clap::Parser;

fn main() -> std::process::ExitCode {
    let cli = cli::Cli::parse();
    if cli.verbose {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_writer(std::io::stderr)
            .try_init();
    }
    let report = commands::execute(&cli);
    let exit = commands::print(&report);
    std::process::ExitCode::from(exit)
}
