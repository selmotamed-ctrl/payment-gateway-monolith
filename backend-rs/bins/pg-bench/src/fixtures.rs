//! Benchmark fixtures: merchant session, API token, link pool, route-health override and
//! Fake Rails scenario capture/restore.
//!
//! The fixtures are deliberately namespaced (`pg-bench-<run-id>`) and every mutation is recorded
//! in `fixtures.json` so `pg-bench cleanup --run <dir>` can put the test deployment back.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::BenchConfig;
use crate::http::BenchHttp;
use crate::ssh::SshTarget;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixtureState {
    pub run_id: String,
    pub created_at: String,
    pub merchant_email: String,
    pub token_id: String,
    pub token: String,
    pub links: Vec<String>,
    pub route_override: Option<RouteOverride>,
    #[serde(default)]
    pub velocity_rules: Vec<VelocityRuleOverride>,
    #[serde(default)]
    pub limit_override: Option<LimitOverride>,
    pub fake_rails_scenario: Option<Value>,
    pub fake_rails_rail: String,
    /// Set after cleanup has restored the route/velocity/Fake Rails overrides. A cleaned fixture
    /// cannot be reused because its test assumptions are no longer active.
    #[serde(default)]
    pub cleaned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VelocityRuleOverride {
    pub id: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LimitOverride {
    pub services: Vec<String>,
    pub backups: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteOverride {
    pub route_id: String,
    pub previous_state: Option<String>,
    pub previous_reason: Option<String>,
    pub previous_set_at: Option<String>,
    pub previous_expires_at: Option<String>,
    pub previous_set_by: Option<String>,
    #[serde(default)]
    pub previous_daily_cap_amount: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteHealthMode {
    Check,
    Override,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeRailsMode {
    Default,
    Clean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VelocityMode {
    Keep,
    Relaxed,
}

pub struct FixtureOptions {
    pub run_id: String,
    pub out_dir: PathBuf,
    pub links: usize,
    pub route_health: RouteHealthMode,
    pub fake_rails: FakeRailsMode,
    pub velocity: VelocityMode,
    pub raise_limits: bool,
    pub ssh: Option<SshTarget>,
    pub link_sleep: Duration,
}

/// Create the benchmark merchant token, link pool and optional test overrides.
pub async fn setup(
    config: &BenchConfig,
    http: &BenchHttp,
    options: &FixtureOptions,
) -> Result<FixtureState> {
    if !is_safe_run_id(&options.run_id) {
        bail!(
            "invalid run id {:?}: use letters, digits, '-' or '.' (max 96)",
            options.run_id
        );
    }
    fs::create_dir_all(&options.out_dir)
        .with_context(|| format!("cannot create {}", options.out_dir.display()))?;
    let login = http
        .post_json(
            &format!("{}/api/v1/merchant/auth/login", config.merchant_url),
            &[],
            &json!({
                "identifier": config.merchant_email,
                "password": config.merchant_password,
            }),
        )
        .await?;
    if !login.is_success() {
        bail!(
            "merchant login failed with HTTP {}: {}",
            login.status,
            login.code().unwrap_or("NO_CODE")
        );
    }
    let session = login
        .data()
        .get("token")
        .and_then(Value::as_str)
        .context("merchant login returned no session token")?
        .to_owned();

    let token_response = http
        .post_json(
            &format!("{}/api/v1/merchant/tokens", config.merchant_url),
            &[("authorization".to_owned(), format!("Bearer {session}"))],
            &json!({
                "name": format!("pg-bench {}", options.run_id),
                "scopes": ["link:write", "link:read", "payment:read"],
                "tokenVersion": 1,
            }),
        )
        .await?;
    if !token_response.is_success() {
        bail!(
            "merchant API-token creation failed with HTTP {}: {}",
            token_response.status,
            token_response.code().unwrap_or("NO_CODE")
        );
    }
    let token = token_response
        .data()
        .get("token")
        .and_then(Value::as_str)
        .context("token response contains no token")?
        .to_owned();
    let token_id = token_response
        .data()
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();

    let mut links = Vec::with_capacity(options.links);
    for index in 0..options.links {
        let key = create_link(config, http, &token, &options.run_id, index).await?;
        links.push(key);
        if options.link_sleep > Duration::ZERO {
            tokio::time::sleep(options.link_sleep).await;
        }
    }

    let mut route_override = None;
    if options.route_health == RouteHealthMode::Override {
        let ssh = options
            .ssh
            .as_ref()
            .context("--route-health=override needs SSH access")?;
        route_override = Some(apply_route_override(ssh, config, &options.run_id).await?);
    }

    let mut velocity_rules = Vec::new();
    if options.velocity == VelocityMode::Relaxed {
        let ssh = options
            .ssh
            .as_ref()
            .context("--velocity=relaxed needs SSH access")?;
        velocity_rules = apply_velocity_relaxation(ssh, config).await?;
    }

    let mut fake_rails_scenario = None;
    if options.fake_rails == FakeRailsMode::Clean {
        let original = read_fake_rails_scenario(http, config).await?;
        set_fake_rails_scenario(
            http,
            config,
            &json!({
                "overallFailureChancePercent": 0,
                "latencyMs": {"min": 0, "max": 0},
                "bypassMagicTriggers": true
            }),
        )
        .await?;
        fake_rails_scenario = original;
    }

    let mut limit_override = None;
    if options.raise_limits {
        let ssh = options
            .ssh
            .as_ref()
            .context("--raise-limits needs SSH access")?;
        limit_override = Some(apply_limit_override(ssh).await?);
    }

    let state = FixtureState {
        run_id: options.run_id.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
        merchant_email: config.merchant_email.clone(),
        token_id,
        token,
        links,
        route_override,
        velocity_rules,
        limit_override,
        fake_rails_scenario,
        fake_rails_rail: config.rail_code.clone(),
        cleaned: false,
    };
    write_state(&options.out_dir, &state)?;
    Ok(state)
}

async fn create_link(
    config: &BenchConfig,
    http: &BenchHttp,
    token: &str,
    run_id: &str,
    index: usize,
) -> Result<String> {
    let body = json!({
        "title": format!("pg-bench {run_id} {index}"),
        "amount": config.amount,
        "currency": config.currency,
        "infiniteUse": true,
        "maxUses": 1_000_000,
        "allowedRails": [config.rail_code],
    });
    let mut attempt = 0;
    loop {
        let response = http
            .post_json(
                &format!("{}/api/v1/external/links", config.merchant_url),
                &[("authorization".to_owned(), format!("Bearer {token}"))],
                &body,
            )
            .await?;
        if response.is_success() {
            return response
                .data()
                .get("key")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .context("link response contains no key");
        }
        if response.status == 429 && attempt < 4 {
            attempt += 1;
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }
        bail!(
            "link creation failed with HTTP {}: {}",
            response.status,
            response.code().unwrap_or("NO_CODE")
        );
    }
}

async fn apply_route_override(
    ssh: &SshTarget,
    config: &BenchConfig,
    run_id: &str,
) -> Result<RouteOverride> {
    if !is_safe_rail(&config.rail_code) {
        bail!("unsafe rail code {}", config.rail_code);
    }
    let rows = ssh
        .psql(
            &config.db_name,
            &format!(
                "SELECT rr.id::text, coalesce(rr.health_override_state::text, ''), \
                        coalesce(rr.health_override_reason, ''), \
                        coalesce(to_char(rr.health_override_set_at, 'YYYY-MM-DD\"T\"HH24:MI:SS'), ''), \
                        coalesce(to_char(rr.health_override_expires_at, 'YYYY-MM-DD\"T\"HH24:MI:SS'), ''), \
                        coalesce(rr.health_override_set_by::text, ''), \
                        coalesce(rr.daily_cap_amount::text, '') \
                   FROM rail_routes rr JOIN rails r ON r.id = rr.rail_id \
                  WHERE r.code = '{}' ORDER BY rr.id LIMIT 1;",
                config.rail_code
            ),
        )
        .await?;
    let row = rows
        .lines()
        .find(|line| !line.trim().is_empty())
        .context("benchmark rail has no route")?;
    let fields: Vec<&str> = row.split('\t').collect();
    if fields.len() < 7 {
        bail!("route override query returned an unexpected row");
    }
    let route_id = fields[0].to_owned();
    if !is_uuid(&route_id) {
        bail!("route override query returned an invalid id");
    }
    let state = RouteOverride {
        route_id: route_id.clone(),
        previous_state: non_empty(fields[1]),
        previous_reason: non_empty(fields[2]),
        previous_set_at: non_empty(fields[3]),
        previous_expires_at: non_empty(fields[4]),
        previous_set_by: non_empty(fields[5]),
        previous_daily_cap_amount: non_empty(fields[6]),
    };
    let reason = format!("pg-bench {run_id}");
    ssh.psql(
        &config.db_name,
        &format!(
            "UPDATE rail_routes SET \
               health_override_state = 'HEALTHY'::\"HealthState\", \
               health_override_reason = '{}', \
               health_override_set_at = now(), \
               health_override_expires_at = now() + interval '4 hours', \
               daily_cap_amount = NULL, \
               updated_at = now() \
             WHERE id = '{route_id}';",
            escape_sql(&reason)
        ),
    )
    .await?;
    Ok(state)
}

/// Disable every active velocity rule for the duration of the run and record the original state.
/// This is the only way a single source IP can measure checkout capacity: the seeded
/// `END_CLIENT_IP` rule correctly refuses the 13th attempt in 15 minutes.
async fn apply_velocity_relaxation(
    ssh: &SshTarget,
    config: &BenchConfig,
) -> Result<Vec<VelocityRuleOverride>> {
    let rows = ssh
        .psql(
            &config.db_name,
            "SELECT id::text, active FROM velocity_rules ORDER BY id;",
        )
        .await?;
    let mut rules = Vec::new();
    for line in rows.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 2 {
            continue;
        }
        let id = fields[0].trim();
        if !is_uuid(id) {
            continue;
        }
        let active = matches!(fields[1].trim(), "t" | "true" | "1");
        rules.push(VelocityRuleOverride {
            id: id.to_owned(),
            active,
        });
    }
    if !rules.is_empty() {
        ssh.psql(
            &config.db_name,
            "UPDATE velocity_rules SET active = false, updated_at = now() WHERE active = true;",
        )
        .await?;
    }
    Ok(rules)
}

async fn restore_velocity_rules(
    ssh: &SshTarget,
    config: &BenchConfig,
    rules: &[VelocityRuleOverride],
) -> Result<()> {
    for rule in rules {
        if !is_uuid(&rule.id) {
            bail!("fixtures.json has an invalid velocity rule id");
        }
        let active = if rule.active { "true" } else { "false" };
        ssh.psql(
            &config.db_name,
            &format!(
                "UPDATE velocity_rules SET active = {active}, updated_at = now() WHERE id = '{}';",
                rule.id
            ),
        )
        .await?;
    }
    Ok(())
}

/// Temporarily raise the edge limiters and restart the two stateless edges.
///
/// The original files are copied beside each `config.env`; cleanup restores them byte for byte.
async fn apply_limit_override(ssh: &SshTarget) -> Result<LimitOverride> {
    let services = vec!["pg-checkout-back".to_owned(), "pg-merchant-back".to_owned()];
    let backups = services
        .iter()
        .map(|service| format!("/etc/pg/{service}/config.env.pgbench.bak"))
        .collect::<Vec<_>>();
    let script = r#"set -e
for svc in pg-checkout-back pg-merchant-back; do
  f=/etc/pg/$svc/config.env
  [ -f "$f" ] || { echo "missing $f" >&2; exit 1; }
  if [ -f "$f.pgbench.bak" ]; then
    echo "a previous limit override is still active at $f.pgbench.bak; run cleanup first" >&2
    exit 1
  fi
  cp -p "$f" "$f.pgbench.bak"
done
f=/etc/pg/pg-checkout-back/config.env
sed -i '/^PAY_RATE_LIMIT_MAX=/d; /^PAY_RATE_LIMIT_WINDOW_MS=/d' "$f"
printf 'PAY_RATE_LIMIT_MAX=1000000\nPAY_RATE_LIMIT_WINDOW_MS=60000\n' >> "$f"
f=/etc/pg/pg-merchant-back/config.env
sed -i '/^API_RATE_LIMIT_MAX=/d; /^API_RATE_LIMIT_WINDOW_MS=/d; /^EXTERNAL_RATE_LIMIT_MAX=/d; /^EXTERNAL_RATE_LIMIT_WINDOW_MS=/d' "$f"
printf 'API_RATE_LIMIT_MAX=1000000\nAPI_RATE_LIMIT_WINDOW_MS=60000\nEXTERNAL_RATE_LIMIT_MAX=1000000\nEXTERNAL_RATE_LIMIT_WINDOW_MS=60000\n' >> "$f"
systemctl restart pg-checkout-back pg-merchant-back
for i in $(seq 1 30); do
  if curl -sf --max-time 1 http://127.0.0.1:4103/health >/dev/null && \
     curl -sf --max-time 1 http://127.0.0.1:4102/health >/dev/null; then
    exit 0
  fi
  sleep 1
done
echo "edge health did not recover after the limit override" >&2
exit 1
"#;
    ssh.run_script(script, true, Duration::from_secs(90))
        .await?;
    Ok(LimitOverride { services, backups })
}

async fn restore_limit_override(ssh: &SshTarget, limit: &LimitOverride) -> Result<()> {
    for backup in &limit.backups {
        if !backup.starts_with("/etc/pg/") || !backup.ends_with(".pgbench.bak") {
            bail!("fixtures.json has an invalid limiter backup path");
        }
        let target = backup.trim_end_matches(".pgbench.bak");
        if !target.starts_with("/etc/pg/") || target.contains('\'') {
            bail!("fixtures.json has an invalid limiter target path");
        }
        ssh.run_script(
            &format!(
                "set -e\n[ -f '{backup}' ] || exit 1\ncp -p '{backup}' '{target}'\nrm -f '{backup}'\n"
            ),
            true,
            Duration::from_secs(30),
        )
        .await?;
    }
    let restart = limit
        .services
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    if !restart.is_empty() {
        ssh.run_script(
            &format!("systemctl restart {restart}\nsleep 2\n"),
            true,
            Duration::from_secs(60),
        )
        .await?;
    }
    Ok(())
}

async fn read_fake_rails_scenario(http: &BenchHttp, config: &BenchConfig) -> Result<Option<Value>> {
    let token = config
        .fake_rails_control_token
        .as_deref()
        .context("FAKE_RAILS_CONTROL_TOKEN is required for --fake-rails=clean")?;
    let url = fake_rails_control_url(&config.fake_rails_url, &config.rail_code)?;
    let response = http
        .get(
            &url,
            &[("x-fake-rails-control-token".to_owned(), token.to_owned())],
        )
        .await?;
    if !response.is_success() {
        bail!(
            "reading Fake Rails scenario from {url} failed with HTTP {}: {}",
            response.status,
            response.code().unwrap_or("NO_CODE")
        );
    }
    Ok(Some(
        response
            .body
            .get("scenario")
            .cloned()
            .unwrap_or(response.body),
    ))
}

async fn set_fake_rails_scenario(
    http: &BenchHttp,
    config: &BenchConfig,
    scenario: &Value,
) -> Result<()> {
    let token = config
        .fake_rails_control_token
        .as_deref()
        .context("FAKE_RAILS_CONTROL_TOKEN is required for --fake-rails=clean")?;
    let url = fake_rails_control_url(&config.fake_rails_url, &config.rail_code)?;
    let response = http
        .request(
            reqwest::Method::PUT,
            &url,
            &[("x-fake-rails-control-token".to_owned(), token.to_owned())],
            Some(scenario),
            Duration::from_secs(10),
        )
        .await?;
    if !response.is_success() {
        bail!(
            "updating Fake Rails scenario at {url} failed with HTTP {}: {}",
            response.status,
            response.code().unwrap_or("NO_CODE")
        );
    }
    Ok(())
}

fn fake_rails_control_url(base: &str, rail_code: &str) -> Result<String> {
    if !is_safe_rail(rail_code) {
        bail!("unsafe rail code {rail_code}");
    }
    let trimmed = base.trim().trim_end_matches('/');
    let origin = if let Some(rest) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
    {
        let (host_port, _) = rest.split_once('/').unwrap_or((rest, ""));
        let scheme = if trimmed.starts_with("https://") {
            "https"
        } else {
            "http"
        };
        format!("{scheme}://{host_port}")
    } else {
        trimmed.to_owned()
    };
    Ok(format!("{origin}/control/scenarios/{rail_code}"))
}

/// Restore the route-health override and Fake Rails scenario recorded in `fixtures.json`.
pub async fn cleanup(
    config: &BenchConfig,
    http: &BenchHttp,
    run_dir: &Path,
    ssh: Option<&SshTarget>,
) -> Result<()> {
    let mut state = read_state(run_dir)?;
    if let Some(scenario) = &state.fake_rails_scenario {
        set_fake_rails_scenario(http, config, scenario).await?;
    }
    if let Some(ssh) = ssh {
        if let Some(route) = &state.route_override {
            if !is_uuid(&route.route_id) {
                bail!("fixtures.json has an invalid route id");
            }
            let restore = if let Some(previous) = &route.previous_state {
                format!(
                    "UPDATE rail_routes SET health_override_state = '{previous}'::\"HealthState\", \
                     health_override_reason = {}, \
                     health_override_set_at = {}, \
                     health_override_expires_at = {}, \
                     health_override_set_by = {}, \
                     daily_cap_amount = {}, updated_at = now() WHERE id = '{}';",
                    sql_option(route.previous_reason.as_deref()),
                    sql_timestamp(route.previous_set_at.as_deref()),
                    sql_timestamp(route.previous_expires_at.as_deref()),
                    sql_option(route.previous_set_by.as_deref()),
                    sql_option(route.previous_daily_cap_amount.as_deref()),
                    route.route_id
                )
            } else {
                format!(
                    "UPDATE rail_routes SET health_override_state = NULL, \
                     health_override_reason = NULL, health_override_set_at = NULL, \
                     health_override_expires_at = NULL, health_override_set_by = NULL, \
                     daily_cap_amount = {}, \
                     updated_at = now() WHERE id = '{}';",
                    sql_option(route.previous_daily_cap_amount.as_deref()),
                    route.route_id
                )
            };
            ssh.psql(&config.db_name, &restore).await?;
        }
        if !state.velocity_rules.is_empty() {
            restore_velocity_rules(ssh, config, &state.velocity_rules).await?;
        }
        if let Some(limit) = &state.limit_override {
            restore_limit_override(ssh, limit).await?;
        }
        cleanup_benchmark_data(ssh, config, &state).await?;
        // The token is revoked above; do not keep the plaintext secret in a cleaned fixture.
        state.token.clear();
    }
    state.cleaned = true;
    write_state(run_dir, &state)?;
    Ok(())
}

/// Revoke the run's API token and cancel every still-pending link it created.
///
/// Links created by the load scenarios carry a `pg-bench <run-id> <n>` title, so this also covers
/// `link-create` runs; a link that already completed is left untouched as history.
async fn cleanup_benchmark_data(
    ssh: &SshTarget,
    config: &BenchConfig,
    state: &FixtureState,
) -> Result<()> {
    if !state.token_id.is_empty() {
        if !is_uuid(&state.token_id) {
            bail!("fixtures.json has an invalid token id");
        }
        ssh.psql(
            &config.db_name,
            &format!(
                "UPDATE access_tokens SET revoked_at = COALESCE(revoked_at, now()), \
                 updated_at = now() WHERE id = '{}';",
                state.token_id
            ),
        )
        .await?;
    }
    let mut predicates = Vec::with_capacity(state.links.len() + 1);
    for key in &state.links {
        if !is_safe_link_key(key) {
            bail!("fixtures.json has an invalid link key");
        }
        predicates.push(format!("key = '{}'", escape_sql(key)));
    }
    if is_safe_run_id(&state.run_id) {
        predicates.push(format!(
            "title LIKE 'pg-bench {} %'",
            escape_sql(&state.run_id)
        ));
    }
    if !predicates.is_empty() {
        ssh.psql(
            &config.db_name,
            &format!(
                "UPDATE payment_links SET state = 'CANCELLED', updated_at = now() \
                 WHERE state = 'PENDING' AND ({});",
                predicates.join(" OR ")
            ),
        )
        .await?;
    }
    Ok(())
}

fn write_state(dir: &Path, state: &FixtureState) -> Result<()> {
    let path = dir.join("fixtures.json");
    let text = serde_json::to_string_pretty(state)?;
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn read_state(dir: &Path) -> Result<FixtureState> {
    let path = dir.join("fixtures.json");
    let text =
        fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text).context("invalid fixtures.json")
}

fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_owned())
    }
}

fn is_safe_rail(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn is_safe_run_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '.')
}

fn is_safe_link_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn is_uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok()
}

fn escape_sql(value: &str) -> String {
    value.replace('\'', "''")
}

fn sql_option(value: Option<&str>) -> String {
    value.map_or_else(
        || "NULL".to_owned(),
        |value| format!("'{}'", escape_sql(value)),
    )
}

fn sql_timestamp(value: Option<&str>) -> String {
    value.map_or_else(
        || "NULL".to_owned(),
        |value| format!("'{}'::timestamp", escape_sql(value)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_identifiers_are_strict() {
        assert!(is_safe_rail("edfali"));
        assert!(!is_safe_rail("edfali;drop"));
        assert!(is_uuid("01a24a51-4eb5-75c3-8828-fee105ed82b6"));
        assert!(!is_uuid("not-a-uuid"));
        assert!(is_safe_run_id("pg-bench-capacity-003"));
        assert!(is_safe_run_id("2026.12.06"));
        assert!(!is_safe_run_id("run id"));
        assert!(!is_safe_run_id("run_id"));
        assert!(!is_safe_run_id("run%"));
        assert!(is_safe_link_key("pl_zM7dGe04T6a7DwEz"));
        assert!(!is_safe_link_key("pl_x'; DROP TABLE payment_links;--"));
    }

    #[test]
    fn cleanup_sql_handles_empty_and_present_values() {
        assert_eq!(sql_option(None), "NULL");
        assert_eq!(sql_option(Some("o'hare")), "'o''hare'");
        assert_eq!(sql_timestamp(None), "NULL");
    }

    #[test]
    fn fake_rails_control_url_preserves_custom_port_and_strips_path() {
        assert_eq!(
            fake_rails_control_url("http://127.0.0.1:14104/rails/edfali", "edfali").expect("url"),
            "http://127.0.0.1:14104/control/scenarios/edfali"
        );
        assert_eq!(
            fake_rails_control_url("https://rails.example:8444", "sadad").expect("url"),
            "https://rails.example:8444/control/scenarios/sadad"
        );
    }
}
