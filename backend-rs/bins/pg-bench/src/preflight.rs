//! Read-only readiness checks before a benchmark writes anything.

#![forbid(unsafe_code)]

use anyhow::Result;
use serde::Serialize;
use serde_json::{json, Value};

use crate::config::BenchConfig;
use crate::http::BenchHttp;
use crate::ssh::SshTarget;

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct PreflightReport {
    pub checks: Vec<Check>,
    pub blockers: Vec<String>,
    #[serde(default)]
    pub checkout_rtt_ms: Option<f64>,
    pub details: Value,
}

impl PreflightReport {
    fn push(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        if !ok {
            self.blockers.push(format!("{name}: {detail}"));
        }
        self.checks.push(Check {
            name: name.to_owned(),
            ok,
            detail,
        });
    }

    fn note(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        self.checks.push(Check {
            name: name.to_owned(),
            ok,
            detail: detail.into(),
        });
    }
}

pub async fn run(
    config: &BenchConfig,
    http: &BenchHttp,
    ssh: Option<&SshTarget>,
    link_key: Option<&str>,
) -> Result<PreflightReport> {
    let mut report = PreflightReport::default();
    let mut details = serde_json::Map::new();

    for (name, url) in [
        ("checkout health", health_url(&config.checkout_url)),
        ("merchant health", health_url(&config.merchant_url)),
        ("admin health", health_url(&config.admin_url)),
        ("fake-rails health", config.fake_rails_health_url.clone()),
    ] {
        match http.get(&url, &[]).await {
            Ok(response) => report.push(
                name,
                response.is_success(),
                format!("HTTP {} in {:.0} ms", response.status, response.latency_ms),
            ),
            Err(error) => report.push(name, false, error.to_string()),
        }
    }

    // A short pooled-connection probe of the payer origin. This is the best available estimate of
    // the network floor per request; the report subtracts it from the raw journey latency so the
    // operator can see that most of the absolute p50 is network RTT, not server processing.
    let mut rtts = Vec::new();
    for _ in 0..5 {
        if let Ok(response) = http.get(&health_url(&config.checkout_url), &[]).await {
            if response.is_success() {
                rtts.push(response.latency_ms);
            }
        }
    }
    if !rtts.is_empty() {
        rtts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let median = rtts[rtts.len() / 2];
        report.checkout_rtt_ms = Some(median);
        report.note(
            "network RTT",
            true,
            format!(
                "checkout /health median {median:.1} ms over {} probes",
                rtts.len()
            ),
        );
        details.insert("checkoutRttMs".to_owned(), json!(median));
    }

    let Some(ssh) = ssh else {
        report.note(
            "SSH",
            false,
            "no SSH key; skipping route-health, database and service-env checks",
        );
        return Ok(report);
    };
    if !ssh.is_available() {
        report.note(
            "SSH",
            false,
            format!(
                "key {} does not exist; skipping remote checks",
                ssh.key.display()
            ),
        );
        return Ok(report);
    }

    let route_rows = ssh
        .psql(
            &config.db_name,
            "SELECT r.code, \
                    CASE WHEN rr.health_override_state IS NOT NULL \
                              AND (rr.health_override_expires_at IS NULL OR rr.health_override_expires_at > now()) \
                         THEN rr.health_override_state::text \
                         ELSE coalesce(rr.health_computed_state::text, rr.health_state::text) END, \
                    coalesce(rr.health_computed_reason, ''), \
                    coalesce(to_char(rr.health_override_expires_at, 'YYYY-MM-DD\"T\"HH24:MI:SS'), '') \
               FROM rail_routes rr JOIN rails r ON r.id = rr.rail_id \
              ORDER BY r.code;",
        )
        .await;
    match route_rows {
        Ok(rows) => {
            let mut healthy = Vec::new();
            let mut unhealthy = Vec::new();
            let mut by_rail = Vec::new();
            for line in rows.lines().filter(|line| !line.trim().is_empty()) {
                let fields: Vec<&str> = line.split('\t').collect();
                if fields.len() < 4 {
                    continue;
                }
                let effective = fields[1];
                by_rail.push(json!({
                    "rail": fields[0],
                    "effective": effective,
                    "reason": fields[2],
                    "overrideExpires": fields[3],
                }));
                if effective == "HEALTHY" {
                    healthy.push(fields[0]);
                } else {
                    unhealthy.push(format!("{}={}", fields[0], effective));
                }
            }
            report.note(
                "route health",
                !healthy.is_empty(),
                format!("healthy={:?}; unhealthy={:?}", healthy, unhealthy),
            );
            if healthy.is_empty() {
                report.blockers.push(
                    "route health: no effective HEALTHY route; set an expiring override in Admin > Gateways & Rails > Routes or fix Fake Rails HTTPS".to_owned(),
                );
            }
            details.insert("routes".to_owned(), Value::Array(by_rail));
        }
        Err(error) => report.note("route health", false, error.to_string()),
    }

    match ssh.read_root_file("/etc/pg/pg-core-back/config.env").await {
        Ok(text) => {
            let insecure = env_value(&text, "FAKE_RAILS_ALLOW_INSECURE_HTTP");
            let hosts = env_value(&text, "FAKE_RAILS_ALLOWED_HOSTS");
            let fake_rails_http = config.fake_rails_url.trim_start().starts_with("http://");
            let ok = !fake_rails_http || insecure.as_deref() == Some("true");
            report.push(
                "core Fake Rails egress",
                ok,
                format!(
                    "FAKE_RAILS_ALLOW_INSECURE_HTTP={:?} FAKE_RAILS_ALLOWED_HOSTS={:?}",
                    insecure, hosts
                ),
            );
            details.insert(
                "coreFakeRails".to_owned(),
                json!({
                    "allowInsecureHttp": insecure,
                    "allowedHosts": hosts,
                }),
            );
        }
        Err(error) => report.note("core Fake Rails egress", false, error.to_string()),
    }

    match ssh
        .read_root_file("/etc/pg/pg-checkout-back/config.env")
        .await
    {
        Ok(text) => {
            let limit = env_value(&text, "PAY_RATE_LIMIT_MAX");
            report.note(
                "checkout payer limit",
                true,
                format!("PAY_RATE_LIMIT_MAX={limit:?}"),
            );
            details.insert("payRateLimitMax".to_owned(), json!(limit));
        }
        Err(error) => report.note("checkout payer limit", false, error.to_string()),
    }

    match ssh
        .psql(
            &config.db_name,
            "SELECT 'merchants='||(SELECT count(*) FROM merchants)||\
                    ' links='||(SELECT count(*) FROM payment_links)||\
                    ' attempts='||(SELECT count(*) FROM payment_attempts)||\
                    ' journal_lines='||(SELECT count(*) FROM journal_lines)||\
                    ' db_size='||pg_size_pretty(pg_database_size(current_database()));",
        )
        .await
    {
        Ok(row) => {
            report.note("database", true, row.trim());
            details.insert("database".to_owned(), json!(row.trim()));
        }
        Err(error) => report.note("database", false, error.to_string()),
    }

    if let Ok(row) = ssh
        .psql(
            &config.db_name,
            "SELECT 'shared_buffers='||current_setting('shared_buffers')||\
                    ' effective_cache_size='||current_setting('effective_cache_size')||\
                    ' max_connections='||current_setting('max_connections')||\
                    ' work_mem='||current_setting('work_mem');",
        )
        .await
    {
        report.note("postgresql tuning", true, row.trim());
        details.insert("postgresql".to_owned(), json!(row.trim()));
    }

    let mut key = link_key.map(str::to_owned);
    if key.is_none() {
        if let Ok(row) = ssh
            .psql(
                &config.db_name,
                "SELECT pl.key FROM payment_links pl \
                   JOIN applications a ON a.id = pl.application_id \
                   JOIN merchants m ON m.id = a.merchant_id \
                  WHERE pl.state = 'PENDING' AND pl.env = 'LIVE' \
                    AND m.status = 'ACTIVE' AND a.status = 'ACTIVE' \
                  ORDER BY pl.created_at DESC LIMIT 1;",
            )
            .await
        {
            key = row
                .lines()
                .next()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned);
        }
    }
    if let Some(key) = key {
        match http
            .get(&format!("{}/api/v1/pay/{key}", config.checkout_url), &[])
            .await
        {
            Ok(response) => {
                let visible = response
                    .data()
                    .get("visibleRails")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                let excluded = response
                    .data()
                    .get("excludedRails")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                report.push(
                    "sample link payer view",
                    visible > 0,
                    format!("link={key} visibleRails={visible} excludedRails={excluded}"),
                );
                details.insert(
                    "sampleLink".to_owned(),
                    json!({
                        "key": key,
                        "visibleRails": visible,
                        "excludedRails": excluded,
                        "status": response.status,
                    }),
                );
            }
            Err(error) => report.note("sample link payer view", false, error.to_string()),
        }
    } else {
        report.note(
            "sample link payer view",
            false,
            "no PENDING LIVE link found; run `pg-bench fixtures` first",
        );
    }

    report.details = Value::Object(details);
    Ok(report)
}

pub fn print(report: &PreflightReport) {
    for check in &report.checks {
        println!(
            "[{}] {}: {}",
            if check.ok { "ok" } else { "warn" },
            check.name,
            check.detail
        );
    }
    if report.blockers.is_empty() {
        println!("preflight: ready");
    } else {
        println!("preflight blockers:");
        for blocker in &report.blockers {
            println!("  - {blocker}");
        }
    }
}

fn health_url(base: &str) -> String {
    format!("{}/health", base.trim_end_matches('/'))
}

fn env_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        if name.trim() == key {
            Some(value.trim().trim_matches('"').to_owned())
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_values_are_read_without_quotes() {
        let text = "A=1\nFAKE_RAILS_ALLOW_INSECURE_HTTP=\"true\"\n";
        assert_eq!(
            env_value(text, "FAKE_RAILS_ALLOW_INSECURE_HTTP").as_deref(),
            Some("true")
        );
        assert_eq!(env_value(text, "MISSING"), None);
    }

    #[test]
    fn health_urls_are_joined_once() {
        assert_eq!(health_url("https://example/"), "https://example/health");
    }
}
