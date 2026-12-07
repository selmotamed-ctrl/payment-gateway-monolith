//! Env-driven target discovery for `pg-bench`.
//!
//! The benchmark takes the same `deploy.env` / compiled `pgctl.toml` document as `pgctl`, so a
//! run against a four-core staging box and a future sixteen-core production-like box uses the
//! same command. Secrets are held in memory only and never printed by this module.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use pg_deploy_config::{
    compile_env, has_errors, parse_env_file, ConfigProblem, Environment, PgctlConfig, PublicEdge,
    Role,
};

/// A fully resolved benchmark target.
#[derive(Debug, Clone)]
pub struct BenchConfig {
    pub source_path: PathBuf,
    pub source_sha256: String,
    pub config: PgctlConfig,
    pub problems: Vec<ConfigProblem>,

    pub deployment_name: String,
    pub environment: Environment,
    pub target_host: String,
    pub ssh_user: String,
    pub ssh_port: u16,
    pub ssh_key: PathBuf,
    pub sudo_password: Option<String>,
    pub db_name: String,
    pub database_url: Option<String>,

    pub admin_url: String,
    pub merchant_url: String,
    pub checkout_url: String,
    pub merchant_edge_url: String,
    pub checkout_edge_url: String,
    pub fake_rails_url: String,
    pub fake_rails_health_url: String,

    pub pay_rate_limit_max: u32,
    pub pay_rate_limit_window_ms: u64,
    pub merchant_api_rate_limit_max: Option<u32>,
    pub merchant_external_rate_limit_max: Option<u32>,
    pub nginx_rate_per_second: u32,
    pub fake_rails_rate_per_second: u32,

    pub merchant_email: String,
    pub merchant_password: String,
    pub fake_rails_seeder_token: Option<String>,
    pub fake_rails_control_token: Option<String>,

    pub rail_code: String,
    pub amount: String,
    pub currency: String,
}

impl BenchConfig {
    /// Read, compile and validate a `.env` or `pgctl.toml` source.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = parse_env_file(path)
            .with_context(|| format!("cannot read deployment env {}", path.display()))?;
        let compiled = compile_env(&raw);
        if has_errors(&compiled.problems) {
            for problem in &compiled.problems {
                eprintln!("{problem}");
            }
            bail!("deployment configuration has blocking errors");
        }
        if compiled.config.is_production() {
            bail!(
                "refusing to run a load benchmark against a production deployment; \
                 set DEPLOY_ENV=staging, test or development"
            );
        }

        let config = compiled.config;
        let source_sha256 = compiled.source_sha256;
        let secrets = compiled.secrets;
        let problems = compiled.problems;
        let deployment_name = config.deployment.name.clone();
        let environment = config.deployment.environment;

        let target_host = config
            .hosts
            .iter()
            .find(|host| host.has_role(Role::Core))
            .map(|host| host.address.clone())
            .or_else(|| non_empty(&raw, "DEPLOY_TARGET_HOST"))
            .or_else(|| non_empty(&raw, "CORE_SSH_HOST"))
            .unwrap_or_else(|| "127.0.0.1".to_owned());

        let core_host = config
            .hosts
            .iter()
            .find(|host| host.has_role(Role::Core))
            .or_else(|| config.hosts.first());

        let ssh_user = core_host
            .map(|host| host.ssh_user.clone())
            .filter(|value| !value.trim().is_empty())
            .or_else(|| non_empty(&raw, "DEPLOY_SSH_USER"))
            .unwrap_or_else(|| "pgdeploy".to_owned());
        let ssh_port = core_host
            .map(|host| host.ssh_port)
            .filter(|port| *port != 0)
            .or_else(|| raw.get("DEPLOY_SSH_PORT").and_then(|v| v.parse().ok()))
            .unwrap_or(22);

        let default_key = std::env::var("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(".ssh/id_ed25519"))
            .unwrap_or_else(|_| PathBuf::from("~/.ssh/id_ed25519"));
        let ssh_key = std::env::var("PG_BENCH_SSH_KEY")
            .ok()
            .map(PathBuf::from)
            .or_else(|| {
                core_host
                    .and_then(|host| host.ssh_key.clone())
                    .filter(|path| !path.trim().is_empty() && !path.contains("/home/salem/"))
                    .map(PathBuf::from)
            })
            .or_else(|| non_empty(&raw, "PG_BENCH_SSH_KEY").map(PathBuf::from))
            .or_else(|| non_empty(&raw, "DEPLOY_SSH_KEY_PATH").map(PathBuf::from))
            .unwrap_or(default_key);
        let ssh_key = expand_tilde(&ssh_key);

        let sudo_password = secrets
            .get("deploy_sudo_password")
            .cloned()
            .or_else(|| non_empty(&raw, "DEPLOY_SUDO_PASSWORD"));

        let db_name = config.database.name.clone().trim().to_owned();
        let db_name = if db_name.is_empty() {
            non_empty(&raw, "PG_DB_NAME").unwrap_or_else(|| "payment_gateway".to_owned())
        } else {
            db_name
        };
        let database_url = std::env::var("DATABASE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| secrets.get("database_url").cloned())
            .or_else(|| non_empty(&raw, "DATABASE_URL"));

        let admin_url = admin_public_url(&config, &target_host);
        let merchant_url =
            public_edge_url(&config.services.edges.merchant, &target_host, "merchant");
        let checkout_url =
            public_edge_url(&config.services.edges.checkout, &target_host, "checkout");
        let merchant_edge_url = format!(
            "http://{target_host}:{}",
            config.services.edges.merchant.port
        );
        let checkout_edge_url = format!(
            "http://{target_host}:{}",
            config.services.edges.checkout.port
        );
        let fake_rails_url = config.services.fake_rails.public_base_url.clone();
        let fake_rails_health_url = fake_rails_health_url(&fake_rails_url);

        let pay_rate_limit_max = config.services.edges.checkout.pay_rate_limit_max;
        let pay_rate_limit_window_ms = raw
            .get("PAY_RATE_LIMIT_WINDOW_MS")
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(60_000);
        let merchant_api_rate_limit_max = raw
            .get("API_RATE_LIMIT_MAX")
            .and_then(|value| value.trim().parse().ok())
            .or_else(|| {
                config
                    .extra
                    .get("API_RATE_LIMIT_MAX")
                    .and_then(|value| value.parse().ok())
            });
        let merchant_external_rate_limit_max = raw
            .get("EXTERNAL_RATE_LIMIT_MAX")
            .and_then(|value| value.trim().parse().ok())
            .or_else(|| {
                config
                    .extra
                    .get("EXTERNAL_RATE_LIMIT_MAX")
                    .and_then(|value| value.parse().ok())
            });

        let merchant_email = std::env::var("PG_BENCH_MERCHANT_EMAIL")
            .ok()
            .or_else(|| non_empty(&raw, "DEV_MERCHANT_EMAIL"))
            .unwrap_or_else(|| "dev-merchant@payment-gateway.local".to_owned());
        let merchant_password = std::env::var("PG_BENCH_MERCHANT_PASSWORD")
            .ok()
            .or_else(|| secrets.get("dev_password").cloned())
            .or_else(|| non_empty(&raw, "DEV_PASSWORD"))
            .context(
                "missing merchant password: set DEV_PASSWORD in the env or PG_BENCH_MERCHANT_PASSWORD",
            )?;

        let fake_rails_seeder_token = secrets
            .get("fake_rails_seeder_token")
            .cloned()
            .or_else(|| non_empty(&raw, "FAKE_RAILS_SEEDER_TOKEN"));
        let fake_rails_control_token = secrets
            .get("fake_rails_control_token")
            .cloned()
            .or_else(|| non_empty(&raw, "FAKE_RAILS_CONTROL_TOKEN"));

        let rail_code = non_empty(&raw, "PG_BENCH_RAIL")
            .or_else(|| non_empty(&raw, "BENCH_RAIL"))
            .unwrap_or_else(|| "edfali".to_owned());
        let amount = non_empty(&raw, "PG_BENCH_AMOUNT").unwrap_or_else(|| "1.000".to_owned());
        let currency = config.services.core.base_currency.clone();

        Ok(Self {
            source_path: path.to_path_buf(),
            source_sha256,
            config,
            problems,
            deployment_name,
            environment,
            target_host,
            ssh_user,
            ssh_port,
            ssh_key,
            sudo_password,
            db_name,
            database_url,
            admin_url,
            merchant_url,
            checkout_url,
            merchant_edge_url,
            checkout_edge_url,
            fake_rails_url,
            fake_rails_health_url,
            pay_rate_limit_max,
            pay_rate_limit_window_ms,
            merchant_api_rate_limit_max,
            merchant_external_rate_limit_max,
            nginx_rate_per_second: 50,
            fake_rails_rate_per_second: 20,
            merchant_email,
            merchant_password,
            fake_rails_seeder_token,
            fake_rails_control_token,
            rail_code,
            amount,
            currency,
        })
    }

    /// Only the warnings, for the `plan` output.
    pub fn warnings(&self) -> impl Iterator<Item = &ConfigProblem> {
        self.problems.iter().filter(|problem| !problem.is_error())
    }

    /// The single-host or multi-host plan, for the `plan` output.
    #[must_use]
    pub fn plan(&self) -> pg_deploy_plan::plan::Plan {
        pg_deploy_plan::plan::plan(&self.config)
    }
}

fn public_edge_url(edge: &PublicEdge, host: &str, label: &str) -> String {
    if let Some(public_host) = edge
        .public_host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let scheme = if edge.ssl { "https" } else { "http" };
        let default_port = if edge.ssl { 443 } else { 80 };
        if edge.nginx_port == default_port {
            format!("{scheme}://{public_host}")
        } else {
            format!("{scheme}://{public_host}:{}", edge.nginx_port)
        }
    } else {
        // No public hostname: use the backend listener. This is the edge-direct profile,
        // not the Nginx/TLS path.
        let _ = label;
        format!("http://{host}:{}", edge.port)
    }
}

fn admin_public_url(config: &PgctlConfig, host: &str) -> String {
    let admin = &config.services.edges.admin;
    if admin.is_public() {
        if let Some(public_host) = admin
            .public_host
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let scheme = if admin.ssl { "https" } else { "http" };
            let default_port = if admin.ssl { 443 } else { 80 };
            if admin.nginx_port == default_port {
                return format!("{scheme}://{public_host}");
            }
            return format!("{scheme}://{public_host}:{}", admin.nginx_port);
        }
    }
    format!("http://{host}:{}", admin.port)
}

fn fake_rails_health_url(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    if let Some(rest) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    {
        let (origin, _) = rest.split_once('/').unwrap_or((rest, ""));
        let scheme = if trimmed.starts_with("https://") {
            "https"
        } else {
            "http"
        };
        format!("{scheme}://{origin}/health")
    } else {
        format!("{trimmed}/health")
    }
}

fn non_empty(raw: &BTreeMap<String, String>, key: &str) -> Option<String> {
    raw.get(key)
        .map(|value| value.trim().trim_matches('"').to_owned())
        .filter(|value| !value.is_empty())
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
    fn fake_rails_health_url_uses_the_origin_and_health_path() {
        assert_eq!(
            fake_rails_health_url("http://10.0.0.20:8444/rails/edfali"),
            "http://10.0.0.20:8444/health"
        );
        assert_eq!(
            fake_rails_health_url("https://rails.example/"),
            "https://rails.example/health"
        );
    }
}
