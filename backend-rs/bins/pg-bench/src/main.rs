//! `pg-bench` — env-driven load and scaling benchmark for a deployed stack.
//!
//! It reads the same deployment document as `pgctl`, discovers the public/edge endpoints, creates
//! a namespaced merchant token and link pool, optionally applies reversible test overrides, runs
//! link-create and checkout scenarios, samples the host/database over SSH, and writes a Markdown +
//! JSON report.

#![forbid(unsafe_code)]

mod config;
mod fixtures;
mod http;
mod ledger;
mod load;
mod preflight;
mod report;
mod sampler;
mod ssh;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::json;

use crate::config::BenchConfig;
use crate::fixtures::{FakeRailsMode, FixtureOptions, FixtureState, RouteHealthMode, VelocityMode};
use crate::http::BenchHttp;
use crate::load::{BenchContext, RunSettings, Scenario};
use crate::report::{
    FixtureSummary, Report, RunMeta, ScalingSummary, ServerSummary, StageResource, StressSummary,
};
use crate::sampler::Sampler;
use crate::ssh::SshTarget;

#[derive(Parser, Debug)]
#[command(
    name = "pg-bench",
    version,
    about = "Env-driven load and scaling benchmark for a deployed payment gateway"
)]
struct Cli {
    /// Deployment document (deploy.env or pgctl.toml).
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        default_value = "deploy/pg-dev/deploy.env"
    )]
    env: PathBuf,

    /// SSH private key override (otherwise the deployment env / ~/.ssh/id_ed25519).
    #[arg(long, global = true, value_name = "PATH")]
    ssh_key: Option<PathBuf>,

    /// Accept self-signed TLS on the public endpoints (test only).
    #[arg(long, global = true)]
    insecure: bool,

    /// Skip SSH preflight, fixtures overrides and the server sampler.
    #[arg(long, global = true)]
    no_ssh: bool,

    /// Execute bash -s and psql locally without SSH keys (auto-enabled for localhost targets).
    #[arg(long, global = true)]
    local: bool,

    /// Print machine-readable JSON for plan/preflight/report.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Print the resolved target, limits and planned services without contacting the host.
    Plan,
    /// Check health, route health, egress switches and the database before load.
    Preflight {
        /// Optional payment-link key to use for the payer-view check.
        #[arg(long, value_name = "KEY")]
        link_key: Option<String>,
    },
    /// Create the benchmark merchant token, link pool and test overrides.
    Fixtures {
        #[arg(long, value_name = "ID")]
        run_id: Option<String>,
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 20)]
        links: usize,
        #[arg(long, value_enum, default_value_t = RouteHealthArg::Check)]
        route_health: RouteHealthArg,
        #[arg(long, value_enum, default_value_t = FakeRailsArg::Default)]
        fake_rails: FakeRailsArg,
        #[arg(long, value_enum, default_value_t = VelocityArg::Keep)]
        velocity: VelocityArg,
        /// Temporarily raise the checkout and merchant edge rate limits (restored by cleanup).
        #[arg(long)]
        raise_limits: bool,
        /// Pause between link creates to stay below the external API limiter.
        #[arg(long, default_value_t = 550)]
        link_sleep_ms: u64,
    },
    /// Run the load stages and write the report.
    Run(RunArgs),
    /// Restore the route/Fake Rails overrides recorded by a fixture run.
    Cleanup {
        #[arg(long, value_name = "DIR")]
        run: PathBuf,
    },
    /// Reprint an existing report.
    Report {
        #[arg(long, value_name = "DIR")]
        run: PathBuf,
    },
    /// Benchmark direct pg_ledger::post_entry throughput, latency, CPU and D1-D5 invariants.
    Ledger(LedgerArgs),
}

#[derive(Debug, Clone, Args)]
struct LedgerArgs {
    /// PostgreSQL connection URL (falls back to DATABASE_URL env var).
    #[arg(long, value_name = "URL")]
    database_url: Option<String>,
    /// Comma-separated concurrent poster counts, e.g. `1,8,16,32,64`.
    #[arg(long, default_value = "1,8,16,32,64")]
    posters: String,
    /// Duration per poster stage, e.g. `15s`.
    #[arg(long, default_value = "15s")]
    duration: String,
    /// Shard count for the scratch GL accounts.
    #[arg(long, default_value_t = 16)]
    shards: i16,
}

#[derive(Debug, Clone, Args)]
struct RunArgs {
    #[arg(long, value_name = "DIR")]
    fixtures_dir: Option<PathBuf>,
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    #[arg(long, value_name = "ID")]
    run_id: Option<String>,
    #[arg(long, default_value = "as-deployed")]
    profile: String,
    #[arg(long, value_enum, default_value_t = ScenarioArg::CheckoutE2e)]
    scenario: ScenarioArg,
    /// Comma-separated target rates (ops/s), e.g. `1,2,5,10`.
    #[arg(long)]
    stages: Option<String>,
    /// Single target rate, shorthand for one stage.
    #[arg(long)]
    rate: Option<f64>,
    #[arg(long, default_value = "30s")]
    duration: String,
    #[arg(long, default_value = "0s")]
    warmup: String,
    #[arg(long, default_value_t = 256)]
    max_concurrency: usize,
    /// Treat `--stages` as concurrency levels and run back-to-back journeys (closed loop). This is
    /// the mode for resource-saturation stress tests; open loop measures a fixed offered rate.
    #[arg(long)]
    closed_loop: bool,
    /// Use the edge backend ports directly, bypassing Nginx and public TLS.
    #[arg(long)]
    edge: bool,
    /// Do not restore route/Fake Rails overrides after the report.
    #[arg(long)]
    keep_fixtures: bool,
    /// Continue even when preflight finds blockers.
    #[arg(long)]
    allow_blockers: bool,
    /// Do not run the SSH sampler.
    #[arg(long)]
    no_sampler: bool,
    #[arg(long, default_value_t = 20)]
    links: usize,
    #[arg(long, value_enum, default_value_t = RouteHealthArg::Check)]
    route_health: RouteHealthArg,
    #[arg(long, value_enum, default_value_t = FakeRailsArg::Default)]
    fake_rails: FakeRailsArg,
    #[arg(long, value_enum, default_value_t = VelocityArg::Keep)]
    velocity: VelocityArg,
    /// Temporarily raise the checkout and merchant edge rate limits (the `capacity` profile does
    /// this automatically; cleanup restores the original service env files).
    #[arg(long)]
    raise_limits: bool,
    #[arg(long, default_value_t = 550)]
    link_sleep_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ScenarioArg {
    LinkCreate,
    CheckoutPage,
    CheckoutInitiate,
    CheckoutConfirm,
    CheckoutE2e,
    Mixed,
}

impl From<ScenarioArg> for Scenario {
    fn from(value: ScenarioArg) -> Self {
        match value {
            ScenarioArg::LinkCreate => Scenario::LinkCreate,
            ScenarioArg::CheckoutPage => Scenario::CheckoutPage,
            ScenarioArg::CheckoutInitiate => Scenario::CheckoutInitiate,
            ScenarioArg::CheckoutConfirm => Scenario::CheckoutConfirm,
            ScenarioArg::CheckoutE2e => Scenario::CheckoutE2e,
            ScenarioArg::Mixed => Scenario::Mixed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum RouteHealthArg {
    Check,
    Override,
}

impl From<RouteHealthArg> for RouteHealthMode {
    fn from(value: RouteHealthArg) -> Self {
        match value {
            RouteHealthArg::Check => RouteHealthMode::Check,
            RouteHealthArg::Override => RouteHealthMode::Override,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum FakeRailsArg {
    Default,
    Clean,
}

impl From<FakeRailsArg> for FakeRailsMode {
    fn from(value: FakeRailsArg) -> Self {
        match value {
            FakeRailsArg::Default => FakeRailsMode::Default,
            FakeRailsArg::Clean => FakeRailsMode::Clean,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum VelocityArg {
    Keep,
    Relaxed,
}

impl From<VelocityArg> for VelocityMode {
    fn from(value: VelocityArg) -> Self {
        match value {
            VelocityArg::Keep => VelocityMode::Keep,
            VelocityArg::Relaxed => VelocityMode::Relaxed,
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(code) => code,
        Err(error) => {
            eprintln!("pg-bench: {error:#}");
            ExitCode::from(1)
        }
    }
}

async fn run(cli: Cli) -> Result<ExitCode> {
    if let Command::Ledger(args) = &cli.command {
        let database_url = args
            .database_url
            .clone()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|value| !value.trim().is_empty())
            .context("--database-url or DATABASE_URL is required for `pg-bench ledger`")?;
        let posters = ledger::parse_posters(&args.posters)?;
        let duration = parse_duration(&args.duration)?;
        let shards = args.shards.clamp(1, 64);
        ledger::run(
            ledger::LedgerConfig {
                database_url,
                posters,
                duration,
                shards,
            },
            cli.json,
        )
        .await?;
        return Ok(ExitCode::SUCCESS);
    }

    let mut config = BenchConfig::load(&cli.env)?;
    if let Some(key) = cli.ssh_key {
        config.ssh_key = expand_tilde(&key);
    }
    let http = BenchHttp::new(cli.insecure)?;

    match &cli.command {
        Command::Plan => {
            print_plan(&config, cli.json)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Preflight { link_key } => {
            let ssh = ssh_target(&config, cli.no_ssh, cli.local);
            let report = preflight::run(&config, &http, ssh.as_ref(), link_key.as_deref()).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                preflight::print(&report);
            }
            if report.blockers.is_empty() {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(3))
            }
        }
        Command::Fixtures {
            run_id,
            out,
            links,
            route_health,
            fake_rails,
            velocity,
            raise_limits,
            link_sleep_ms,
        } => {
            let run_id = run_id.clone().unwrap_or_else(|| {
                format!("pg-bench-{}", chrono::Utc::now().format("%Y%m%d%H%M%S"))
            });
            let out = out
                .clone()
                .unwrap_or_else(|| PathBuf::from("reports/bench").join(&run_id));
            let ssh = ssh_target(&config, cli.no_ssh, cli.local);
            let state = fixtures::setup(
                &config,
                &http,
                &FixtureOptions {
                    run_id: run_id.clone(),
                    out_dir: out.clone(),
                    links: *links,
                    route_health: (*route_health).into(),
                    fake_rails: (*fake_rails).into(),
                    velocity: (*velocity).into(),
                    raise_limits: *raise_limits,
                    ssh,
                    link_sleep: Duration::from_millis(*link_sleep_ms),
                },
            )
            .await?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "runId": state.run_id,
                        "out": out,
                        "links": state.links.len(),
                        "tokenId": state.token_id,
                        "routeOverride": state.route_override.is_some(),
                    }))?
                );
            } else {
                println!(
                    "fixtures ready: run={} links={} tokenId={} routeOverride={} dir={}",
                    state.run_id,
                    state.links.len(),
                    state.token_id,
                    state.route_override.is_some(),
                    out.display()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Run(args) => {
            run_benchmark(&config, &http, cli.no_ssh, cli.local, cli.json, args).await
        }
        Command::Cleanup { run } => {
            let ssh = ssh_target(&config, cli.no_ssh, cli.local);
            fixtures::cleanup(&config, &http, run, ssh.as_ref()).await?;
            println!("cleanup: restored test overrides for {}", run.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Report { run } => {
            let json_path = run.join("summary.json");
            let markdown_path = run.join("report.md");
            if cli.json {
                let text = std::fs::read_to_string(&json_path)
                    .with_context(|| format!("cannot read {}", json_path.display()))?;
                println!("{text}");
            } else {
                let text = std::fs::read_to_string(&markdown_path)
                    .with_context(|| format!("cannot read {}", markdown_path.display()))?;
                print!("{text}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Ledger(_) => unreachable!("ledger command handled above"),
    }
}

async fn run_benchmark(
    config: &BenchConfig,
    http: &BenchHttp,
    no_ssh: bool,
    local: bool,
    json_output: bool,
    args: &RunArgs,
) -> Result<ExitCode> {
    let ssh = ssh_target(config, no_ssh, local);
    let (fixtures, out_dir, cleanup_needed) = if let Some(dir) = &args.fixtures_dir {
        let state = fixtures::read_state(dir)?;
        if state.cleaned {
            bail!(
                "fixtures in {} were already cleaned; create a fresh fixture run",
                dir.display()
            );
        }
        (state, dir.clone(), false)
    } else {
        let run_id = args
            .run_id
            .clone()
            .unwrap_or_else(|| format!("pg-bench-{}", chrono::Utc::now().format("%Y%m%d%H%M%S")));
        let out = args
            .out
            .clone()
            .unwrap_or_else(|| PathBuf::from("reports/bench").join(&run_id));
        let state = fixtures::setup(
            config,
            http,
            &FixtureOptions {
                run_id,
                out_dir: out.clone(),
                links: args.links,
                route_health: args.route_health.into(),
                fake_rails: args.fake_rails.into(),
                velocity: args.velocity.into(),
                raise_limits: args.raise_limits
                    || args.profile == "capacity"
                    || args.profile == "stress",
                ssh: ssh.clone(),
                link_sleep: Duration::from_millis(args.link_sleep_ms),
            },
        )
        .await?;
        (state, out, true)
    };

    let preflight_report = preflight::run(
        config,
        http,
        ssh.as_ref(),
        fixtures.links.first().map(String::as_str),
    )
    .await?;
    if !preflight_report.blockers.is_empty() && !args.allow_blockers {
        preflight::print(&preflight_report);
        if cleanup_needed && !args.keep_fixtures {
            fixtures::cleanup(config, http, &out_dir, ssh.as_ref())
                .await
                .ok();
        }
        return Ok(ExitCode::from(3));
    }

    let scenario: Scenario = args.scenario.into();
    let stages = parse_stages(args)?;
    let duration = parse_duration(&args.duration)?;
    let warmup = parse_duration(&args.warmup)?;
    let checkout_base = if args.edge {
        config.checkout_edge_url.clone()
    } else {
        config.checkout_url.clone()
    };
    let merchant_base = if args.edge {
        config.merchant_edge_url.clone()
    } else {
        config.merchant_url.clone()
    };
    let context = Arc::new(BenchContext {
        config: Arc::new(config.clone()),
        http: http.clone(),
        token: fixtures.token.clone(),
        links: Arc::new(fixtures.links.clone()),
        run_id: fixtures.run_id.clone(),
        checkout_base: checkout_base.clone(),
        merchant_base: merchant_base.clone(),
        counter: Arc::new(AtomicU64::new(0)),
        mixed_counter: Arc::new(AtomicU64::new(0)),
    });
    let settings = RunSettings {
        scenario,
        stages: stages.clone(),
        duration,
        warmup,
        max_concurrency: args.max_concurrency.max(1),
        closed_loop: args.closed_loop,
        timeout: Duration::from_secs(60),
    };

    let sampler = if args.no_sampler {
        None
    } else if let Some(ssh) = &ssh {
        match Sampler::start(ssh, &config.db_name).await {
            Ok(sampler) => Some(sampler),
            Err(error) => {
                eprintln!("server sampler disabled: {error:#}");
                None
            }
        }
    } else {
        None
    };

    let started_at = chrono::Utc::now().to_rfc3339();
    let run_result = load::run(Arc::clone(&context), &settings).await;
    let samples = match sampler {
        Some(sampler) => sampler.stop().await,
        None => Vec::new(),
    };
    let finished_at = chrono::Utc::now().to_rfc3339();

    let stages = match run_result {
        Ok(stages) => stages,
        Err(error) => {
            if cleanup_needed && !args.keep_fixtures {
                fixtures::cleanup(config, http, &out_dir, ssh.as_ref())
                    .await
                    .ok();
            }
            return Err(error);
        }
    };

    let notes = run_notes(config, args, &fixtures);
    let stage_resources = stages
        .iter()
        .map(|stage| {
            StageResource::from_window(
                stage,
                &samples,
                preflight_report.checkout_rtt_ms,
                scenario.as_str(),
            )
        })
        .collect::<Vec<_>>();
    if !args.no_sampler
        && stage_resources.iter().any(|stage| {
            stage.samples >= 2
                && (stage.postgres_counters.sample_window_ms.is_none()
                    || stage.service_cpu_pct.is_empty())
        })
    {
        bail!(
            "benchmark telemetry is incomplete: a measured stage has no two usable database samples or no matched service CPU; the trial is invalid (rerun it, never treat missing telemetry as zero)"
        );
    }
    let stress =
        StressSummary::from_resources(&stages, &stage_resources, preflight_report.checkout_rtt_ms);
    let report = Report {
        meta: RunMeta {
            run_id: fixtures.run_id.clone(),
            deployment: config.deployment_name.clone(),
            environment: config.environment.as_str().to_owned(),
            target_host: config.target_host.clone(),
            profile: args.profile.clone(),
            scenario: scenario.as_str().to_owned(),
            closed_loop: args.closed_loop,
            checkout_base,
            merchant_base,
            source_sha256: config.source_sha256.clone(),
            started_at,
            finished_at,
        },
        fixtures: FixtureSummary {
            merchant_email: fixtures.merchant_email.clone(),
            token_id: fixtures.token_id.clone(),
            link_count: fixtures.links.len(),
            route_override: fixtures.route_override.is_some(),
            velocity_relaxed: !fixtures.velocity_rules.is_empty(),
            limits_raised: fixtures.limit_override.is_some(),
            fake_rails_clean: matches!(args.fake_rails, FakeRailsArg::Clean),
        },
        preflight: preflight_report,
        stage_resources,
        scaling: ScalingSummary::from_stages(&stages),
        stress,
        stages,
        server: ServerSummary::from_samples(&samples),
        notes,
    };
    report.write_samples(&out_dir, &samples)?;
    let report_path = report.write(&out_dir)?;

    if cleanup_needed && !args.keep_fixtures {
        fixtures::cleanup(config, http, &out_dir, ssh.as_ref()).await?;
    }

    if json_output {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", report.markdown());
    }
    println!("report: {}", report_path.display());
    Ok(ExitCode::SUCCESS)
}

fn parse_stages(args: &RunArgs) -> Result<Vec<f64>> {
    if let Some(stages) = &args.stages {
        let parsed = stages
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.parse::<f64>().context("invalid --stages rate"))
            .collect::<Result<Vec<_>>>()?;
        if parsed.is_empty() {
            bail!("--stages is empty");
        }
        return Ok(parsed);
    }
    if let Some(rate) = args.rate {
        return Ok(vec![rate]);
    }
    Ok(vec![1.0, 2.0, 5.0])
}

fn parse_duration(value: &str) -> Result<Duration> {
    let value = value.trim();
    if let Some(seconds) = value.strip_suffix('s') {
        return Ok(Duration::from_secs_f64(
            seconds.parse().context("invalid duration seconds")?,
        ));
    }
    if let Some(minutes) = value.strip_suffix('m') {
        return Ok(Duration::from_secs_f64(
            minutes.parse::<f64>().context("invalid duration minutes")? * 60.0,
        ));
    }
    Ok(Duration::from_secs(
        value.parse().context("invalid duration")?,
    ))
}

fn ssh_target(config: &BenchConfig, no_ssh: bool, local: bool) -> Option<SshTarget> {
    if no_ssh {
        return None;
    }
    Some(SshTarget::from_config(config, local))
}

fn print_plan(config: &BenchConfig, json: bool) -> Result<()> {
    let plan = config.plan();
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "deployment": config.deployment_name,
                "environment": config.environment.as_str(),
                "sourceSha256": config.source_sha256,
                "targetHost": config.target_host,
                "ssh": {
                    "user": config.ssh_user,
                    "port": config.ssh_port,
                    "key": config.ssh_key,
                },
                "merchant": config.merchant_url,
                "checkout": config.checkout_url,
                "merchantEdge": config.merchant_edge_url,
                "checkoutEdge": config.checkout_edge_url,
                "fakeRails": config.fake_rails_url,
                "limits": {
                    "checkoutPayPerWindow": config.pay_rate_limit_max,
                    "checkoutPayWindowMs": config.pay_rate_limit_window_ms,
                    "merchantApiPerMinute": config.merchant_api_rate_limit_max,
                    "merchantExternalPerMinute": config.merchant_external_rate_limit_max,
                    "nginxPerSecond": config.nginx_rate_per_second,
                    "fakeRailsPerSecond": config.fake_rails_rate_per_second,
                },
                "services": plan.services.iter().map(|service| json!({
                    "name": service.name,
                    "host": service.host,
                    "port": service.port,
                })).collect::<Vec<_>>(),
                "warnings": config.warnings().map(|problem| problem.to_string()).collect::<Vec<_>>(),
            }))?
        );
        return Ok(());
    }
    println!(
        "deployment: {} ({})",
        config.deployment_name,
        config.environment.as_str()
    );
    println!(
        "source: {} sha256={}",
        config.source_path.display(),
        config.source_sha256
    );
    println!(
        "target: {} (ssh {}@{}:{})",
        config.target_host, config.ssh_user, config.target_host, config.ssh_port
    );
    println!("public merchant: {}", config.merchant_url);
    println!("public checkout: {}", config.checkout_url);
    println!("edge merchant:  {}", config.merchant_edge_url);
    println!("edge checkout:  {}", config.checkout_edge_url);
    println!("fake rails:     {}", config.fake_rails_url);
    println!(
        "limits: checkout {}/{} ms/IP; merchant api {:?}/min; external {:?}/min; nginx {}/s; fake rails {}/s",
        config.pay_rate_limit_max,
        config.pay_rate_limit_window_ms,
        config.merchant_api_rate_limit_max,
        config.merchant_external_rate_limit_max,
        config.nginx_rate_per_second,
        config.fake_rails_rate_per_second
    );
    println!("planned services: {}", plan.services.len());
    for warning in config.warnings() {
        println!("warning: {warning}");
    }
    Ok(())
}

fn run_notes(config: &BenchConfig, args: &RunArgs, fixtures: &FixtureState) -> Vec<String> {
    let mut notes = Vec::new();
    if args.profile == "as-deployed" {
        notes.push(format!(
            "As-deployed profile: the checkout edge accepts {} pay requests per {} ms per source IP; a full journey is multiple requests.",
            config.pay_rate_limit_max, config.pay_rate_limit_window_ms
        ));
        notes.push(format!(
            "Nginx is generated at {} r/s per source IP; Fake Rails is generated at {} r/s.",
            config.nginx_rate_per_second, config.fake_rails_rate_per_second
        ));
    }
    if args.profile == "stress" {
        notes.push(
            "Stress profile: capacity overrides are applied. Capacity is judged by resource saturation and the throughput plateau, not by the payer latency SLO; raw latency includes the generator's network RTT."
                .to_owned(),
        );
    }
    if args.edge {
        notes.push(
            "Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies."
                .to_owned(),
        );
    }
    if fixtures.route_override.is_some() {
        notes.push(
            "A temporary HEALTHY route override was used; the cleanup command restores the previous state."
                .to_owned(),
        );
    }
    if !fixtures.velocity_rules.is_empty() {
        notes.push(
            "Velocity rules were temporarily disabled for this run so a single source IP could reach system capacity; cleanup restores them."
                .to_owned(),
        );
    }
    if fixtures.limit_override.is_some() {
        notes.push(
            "Checkout and merchant edge rate limits were temporarily raised for capacity measurement; cleanup restores the original service env files."
                .to_owned(),
        );
    }
    notes
}

fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_accept_seconds_and_minutes() {
        assert_eq!(parse_duration("30s").expect("seconds").as_secs(), 30);
        assert_eq!(parse_duration("2m").expect("minutes").as_secs(), 120);
        assert_eq!(parse_duration("15").expect("bare").as_secs(), 15);
    }

    #[test]
    fn stages_parse_a_comma_list() {
        let args = RunArgs {
            fixtures_dir: None,
            out: None,
            run_id: None,
            profile: "as-deployed".to_owned(),
            scenario: ScenarioArg::CheckoutE2e,
            stages: Some("1, 2,5".to_owned()),
            rate: None,
            duration: "1s".to_owned(),
            warmup: "0s".to_owned(),
            max_concurrency: 1,
            closed_loop: false,
            edge: false,
            keep_fixtures: false,
            allow_blockers: false,
            no_sampler: false,
            links: 0,
            route_health: RouteHealthArg::Check,
            fake_rails: FakeRailsArg::Default,
            velocity: VelocityArg::Keep,
            raise_limits: false,
            link_sleep_ms: 0,
        };
        assert_eq!(parse_stages(&args).expect("stages"), vec![1.0, 2.0, 5.0]);
    }
}
