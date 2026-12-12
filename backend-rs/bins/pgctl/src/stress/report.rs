//! Redacted stress reports.
//!
//! The TypeScript harness writes `report.{md,json}` per run and never leaves the derived env files
//! behind. This port writes the same two files under `stress-reports/<run-id>/` with mode 0600 and
//! runs every string through [`StressRedactor`]: secret values from the document and the
//! operator's environment are replaced with `***`, `KEY=value` pairs are filtered by the shared
//! redactor, and credentials embedded in URLs are removed even when the key name is unknown.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::redact;
use crate::util;

/// Scenario status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Every check passed.
    Pass,
    /// At least one check failed, or the scenario returned an error.
    Fail,
    /// The machine cannot run the scenario; never counted as a pass.
    Skipped,
}

impl Status {
    /// Upper-case label used by the Markdown report.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Skipped => "SKIPPED",
        }
    }
}

/// One assertion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// What was asserted.
    pub name: String,
    /// Result.
    pub ok: bool,
    /// Failure detail (empty on success).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One measured value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    /// What was measured.
    pub name: String,
    /// Value rounded to two decimals.
    pub value: f64,
    /// Unit (`s`, `ms`, `queries`).
    pub unit: String,
}

/// One scenario result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenarioResult {
    /// Scenario id.
    pub id: String,
    /// Title.
    pub title: String,
    /// Outcome.
    pub status: Status,
    /// Duration in milliseconds.
    pub ms: u64,
    /// Assertions.
    pub checks: Vec<Check>,
    /// Measurements.
    pub measures: Vec<Measure>,
    /// Notes (measurements that are not assertions).
    pub notes: Vec<String>,
    /// Fatal error, when the scenario could not continue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Why the scenario was skipped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
}

impl ScenarioResult {
    /// A redacted copy: every string that can carry a value goes through the redactor.
    #[must_use]
    pub fn redacted(&self, redactor: &StressRedactor) -> Self {
        Self {
            id: self.id.clone(),
            title: redactor.scrub(&self.title),
            status: self.status,
            ms: self.ms,
            checks: self
                .checks
                .iter()
                .map(|check| Check {
                    name: redactor.scrub(&check.name),
                    ok: check.ok,
                    detail: check.detail.as_deref().map(|detail| redactor.scrub(detail)),
                })
                .collect(),
            measures: self
                .measures
                .iter()
                .map(|measure| Measure {
                    name: redactor.scrub(&measure.name),
                    value: measure.value,
                    unit: measure.unit.clone(),
                })
                .collect(),
            notes: self.notes.iter().map(|note| redactor.scrub(note)).collect(),
            error: self.error.as_deref().map(|error| redactor.scrub(error)),
            skip_reason: self
                .skip_reason
                .as_deref()
                .map(|reason| redactor.scrub(reason)),
        }
    }
}

/// Run metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunMeta {
    /// `YYYYMMDDHHMMSS`.
    pub run_id: String,
    /// ISO-8601 UTC.
    pub started_at: String,
    /// ISO-8601 UTC.
    pub finished_at: String,
    /// Unix start (stable under a different timezone).
    pub started_at_unix: u64,
    /// Unix finish.
    pub finished_at_unix: u64,
    /// `head` or `head+dirty`.
    pub commit: String,
    /// Host name.
    pub host: String,
    /// Intensity multiplier.
    pub intensity: f64,
    /// Budget multiplier.
    pub budget_factor: f64,
    /// Reproducible soak seed.
    pub seed: u64,
    /// Whether destructive scenarios were enabled.
    pub destructive: bool,
    /// `DEPLOY_ENV` (development/staging/test; production never reaches this point).
    pub environment: String,
    /// Scenario id.
    pub scenario: String,
}

impl RunMeta {
    /// A redacted copy.
    #[must_use]
    pub fn redacted(&self, redactor: &StressRedactor) -> Self {
        let mut copy = self.clone();
        copy.commit = redactor.scrub(&copy.commit);
        copy.host = redactor.scrub(&copy.host);
        copy.environment = redactor.scrub(&copy.environment);
        copy.scenario = redactor.scrub(&copy.scenario);
        copy
    }
}

/// Where the report files were written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportPaths {
    /// `report.md`.
    pub markdown: PathBuf,
    /// `report.json`.
    pub json: PathBuf,
}

/// Replaces secret values, `KEY=value` pairs and URL credentials in every report string.
#[derive(Debug, Clone, Default)]
pub struct StressRedactor {
    values: Vec<String>,
}

impl StressRedactor {
    /// Build from the document and the operator environment.
    ///
    /// A key counts as secret when the deploy-config importer says so; the well-known connection
    /// passwords are added even if their key spelling changes.
    #[must_use]
    pub fn from_environment(
        deploy_env: &BTreeMap<String, String>,
        operator_env: &BTreeMap<String, String>,
    ) -> Self {
        let mut values: Vec<String> = Vec::new();
        for (key, value) in deploy_env.iter().chain(operator_env.iter()) {
            if value.trim().is_empty() {
                continue;
            }
            let secret = pg_deploy_config::import_env::is_secret_key(key)
                || matches!(
                    key.as_str(),
                    "PG_DB_PASSWORD"
                        | "PGPASSWORD"
                        | "REDIS_PASSWORD"
                        | "PG_SUDO_PASSWORD"
                        | "CORE_SUDO_PASSWORD"
                        | "PGCTL_SUDO_PASSWORD"
                );
            if secret {
                values.push(value.clone());
            }
        }
        Self::new(values)
    }

    /// Build from explicit values (values shorter than four characters are ignored: replacing a
    /// one-character secret would mangle every report).
    #[must_use]
    pub fn new<I: IntoIterator<Item = String>>(values: I) -> Self {
        let mut values: Vec<String> = values
            .into_iter()
            .map(|value| value.trim().to_owned())
            .filter(|value| value.len() >= 4)
            .collect();
        values.sort_by_key(|value| std::cmp::Reverse(value.len()));
        values.dedup();
        Self { values }
    }

    /// Number of registered values (names are never printed).
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// True when nothing is registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Scrub one string.
    #[must_use]
    pub fn scrub(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for value in &self.values {
            out = out.replace(value.as_str(), "***");
        }
        let out = scrub_url_credentials(&out);
        redact::redact_line(&out)
    }
}

/// Remove `user:password@` from every URL-shaped token.
#[must_use]
pub fn scrub_url_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(scheme) = rest.find("://") {
        out.push_str(&rest[..scheme + 3]);
        let after = &rest[scheme + 3..];
        let end = after
            .find(|ch: char| {
                ch.is_whitespace() || matches!(ch, '"' | '\'' | ')' | ']' | '>' | ',' | ';')
            })
            .unwrap_or(after.len());
        let token = &after[..end];
        match token.find('@') {
            Some(at) => {
                out.push_str("***@");
                out.push_str(&token[at + 1..]);
            }
            None => out.push_str(token),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Render the Markdown report (inputs must already be redacted).
#[must_use]
pub fn render_markdown(meta: &RunMeta, results: &[ScenarioResult]) -> String {
    let passed = results
        .iter()
        .filter(|result| result.status == Status::Pass)
        .count();
    let failed = results
        .iter()
        .filter(|result| result.status == Status::Fail)
        .count();
    let skipped = results
        .iter()
        .filter(|result| result.status == Status::Skipped)
        .count();
    let mut lines = vec![
        format!("# Deploy stress report {}", meta.run_id),
        String::new(),
        format!("- commit: `{}`  host: `{}`", meta.commit, meta.host),
        format!(
            "- started {}, finished {}",
            meta.started_at, meta.finished_at
        ),
        format!(
            "- environment: `{}`, scenario `{}`, intensity x{}, budget factor x{}, seed {}, destructive scenarios {}",
            meta.environment,
            meta.scenario,
            meta.intensity,
            meta.budget_factor,
            meta.seed,
            if meta.destructive { "ENABLED" } else { "off" }
        ),
        format!("- **{passed} passed, {failed} failed, {skipped} skipped**"),
        String::new(),
        "| scenario | result | time | checks |".to_owned(),
        "| :--- | :--- | ---: | ---: |".to_owned(),
    ];
    for result in results {
        let ok = result.checks.iter().filter(|check| check.ok).count();
        lines.push(format!(
            "| {} | {} | {:.1}s | {}/{} |",
            result.id,
            result.status.label(),
            result.ms as f64 / 1000.0,
            ok,
            result.checks.len()
        ));
    }
    lines.push(String::new());
    for result in results {
        lines.push(format!("## {} - {}", result.id, result.status.label()));
        lines.push(String::new());
        lines.push(result.title.clone());
        lines.push(String::new());
        if let Some(reason) = &result.skip_reason {
            lines.push(format!("Skipped: {reason}"));
            lines.push(String::new());
        }
        if let Some(error) = &result.error {
            lines.push("```".to_owned());
            lines.push(error.chars().take(3000).collect());
            lines.push("```".to_owned());
            lines.push(String::new());
        }
        if !result.measures.is_empty() {
            lines.push("| measurement | value |".to_owned());
            lines.push("| :--- | ---: |".to_owned());
            for measure in &result.measures {
                lines.push(format!(
                    "| {} | {} {} |",
                    measure.name, measure.value, measure.unit
                ));
            }
            lines.push(String::new());
        }
        let failed_checks: Vec<&Check> = result.checks.iter().filter(|check| !check.ok).collect();
        if !failed_checks.is_empty() {
            lines.push("Failed checks:".to_owned());
            lines.push(String::new());
            for check in failed_checks {
                lines.push(format!(
                    "- {}{}",
                    check.name,
                    check
                        .detail
                        .as_deref()
                        .map(|detail| format!(" - {detail}"))
                        .unwrap_or_default()
                ));
            }
            lines.push(String::new());
        }
        if !result.notes.is_empty() {
            lines.push("Notes:".to_owned());
            lines.push(String::new());
            for note in &result.notes {
                lines.push(format!("- {note}"));
            }
            lines.push(String::new());
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

/// Write `report.json` and `report.md` under `<root>/<run-id>/` with mode 0600.
pub fn write_report(
    root: &Path,
    run_id: &str,
    meta: &RunMeta,
    results: &[ScenarioResult],
    redactor: &StressRedactor,
) -> Result<ReportPaths, String> {
    let mut directory = root.join(util::sanitize_component(run_id));
    if directory.exists() {
        directory = root.join(format!(
            "{}-{}",
            util::sanitize_component(run_id),
            std::process::id()
        ));
    }
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    let meta = meta.redacted(redactor);
    let results: Vec<ScenarioResult> = results
        .iter()
        .map(|result| result.redacted(redactor))
        .collect();
    let markdown_path = directory.join("report.md");
    let json_path = directory.join("report.json");
    let markdown = render_markdown(&meta, &results);
    let json = serde_json::to_string_pretty(&serde_json::json!({
        "meta": meta,
        "results": results,
    }))
    .map_err(|error| format!("report JSON: {error}"))?;
    util::write_atomic(&markdown_path, markdown.as_bytes(), 0o600)
        .map_err(|error| format!("{}: {error}", markdown_path.display()))?;
    util::write_atomic(&json_path, json.as_bytes(), 0o600)
        .map_err(|error| format!("{}: {error}", json_path.display()))?;
    Ok(ReportPaths {
        markdown: markdown_path,
        json: json_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> RunMeta {
        RunMeta {
            run_id: "20261129000000".to_owned(),
            started_at: "2026-11-29T00:00:00Z".to_owned(),
            finished_at: "2026-11-29T00:01:00Z".to_owned(),
            started_at_unix: 1_795_910_400,
            finished_at_unix: 1_795_910_460,
            commit: "abc123".to_owned(),
            host: "test-host".to_owned(),
            intensity: 2.0,
            budget_factor: 1.5,
            seed: 42,
            destructive: true,
            environment: "development".to_owned(),
            scenario: "noop-redeploy".to_owned(),
        }
    }

    fn result() -> ScenarioResult {
        ScenarioResult {
            id: "noop-redeploy".to_owned(),
            title: "No-op deploys bounce nothing".to_owned(),
            status: Status::Fail,
            ms: 1234,
            checks: vec![
                Check {
                    name: "deploy succeeds".to_owned(),
                    ok: false,
                    detail: Some(
                        "auth postgresql://gw_core_user:S3cretDbPass!@127.0.0.1:6432/db failed"
                            .to_owned(),
                    ),
                },
                Check {
                    name: "redis".to_owned(),
                    ok: true,
                    detail: None,
                },
            ],
            measures: vec![Measure {
                name: "deploy".to_owned(),
                value: 1.23,
                unit: "s".to_owned(),
            }],
            notes: vec!["PG_DB_PASSWORD=S3cretDbPass!".to_owned()],
            error: Some("token S3cretDbPass! leaked".to_owned()),
            skip_reason: None,
        }
    }

    #[test]
    fn secrets_are_removed_everywhere() {
        let redactor = StressRedactor::new(vec!["S3cretDbPass!".to_owned()]);
        let result = result().redacted(&redactor);
        let json = serde_json::to_string(&result).expect("json");
        let markdown = render_markdown(&meta(), &[result]);
        for text in [&json, &markdown] {
            assert!(!text.contains("S3cretDbPass!"), "{text}");
            assert!(text.contains("***"), "{text}");
        }
        assert!(!json.contains("gw_core_user:S3cretDbPass!"), "{json}");
    }

    #[test]
    fn url_credentials_are_scrubbed_without_a_registered_value() {
        let text = scrub_url_credentials(
            "connect postgresql://user:password@127.0.0.1:6432/db and https://a:b@example.test/x",
        );
        assert_eq!(
            text,
            "connect postgresql://***@127.0.0.1:6432/db and https://***@example.test/x"
        );
        assert_eq!(scrub_url_credentials("no url here"), "no url here");
    }

    #[test]
    fn short_values_are_not_registered() {
        let redactor = StressRedactor::new(vec!["a".to_owned(), "".to_owned()]);
        assert!(redactor.is_empty());
        assert_eq!(redactor.scrub("a b"), "a b");
    }

    #[test]
    fn the_report_files_are_redacted_and_private() {
        let dir = std::env::temp_dir().join(format!(
            "pgctl-stress-report-{}-{}",
            std::process::id(),
            crate::util::now_unix()
        ));
        let redactor = StressRedactor::new(vec!["S3cretDbPass!".to_owned()]);
        let paths = write_report(&dir, "run1", &meta(), &[result()], &redactor).expect("write");
        let json = std::fs::read_to_string(&paths.json).expect("json");
        let markdown = std::fs::read_to_string(&paths.markdown).expect("md");
        assert!(!json.contains("S3cretDbPass!"));
        assert!(!markdown.contains("S3cretDbPass!"));
        assert!(json.contains("\"fail\""));
        assert!(markdown.contains("FAIL"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in [&paths.json, &paths.markdown] {
                assert_eq!(
                    std::fs::metadata(path).expect("meta").permissions().mode() & 0o777,
                    0o600
                );
            }
            assert_eq!(
                std::fs::metadata(paths.json.parent().expect("dir"))
                    .expect("meta")
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_run_with_the_same_id_gets_a_suffix() {
        let dir = std::env::temp_dir().join(format!(
            "pgctl-stress-report-dup-{}-{}",
            std::process::id(),
            crate::util::now_unix()
        ));
        let redactor = StressRedactor::default();
        let first = write_report(&dir, "same", &meta(), &[result()], &redactor).expect("first");
        let second = write_report(&dir, "same", &meta(), &[result()], &redactor).expect("second");
        assert_ne!(first.json, second.json);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
