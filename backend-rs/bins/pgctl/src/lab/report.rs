//! Lab reports: redacted JSON and Markdown under `backend-rs/tools/lab/reports/<run-id>/`.
//!
//! The TypeScript harness wrote `report.md` and `report.json`; this port keeps the same shape (a
//! topology table, the resolved intensity, a gate column that shows passed/failed/skipped/not-run
//! explicitly, and full check detail) and adds the bootstrap summary. Every string passes through
//! [`crate::ssh::Redactor`] before it is written, so a secret that reaches a note (for example from
//! a remote error message) is replaced by `***` even if a gate forgot to redact it.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::lab::bootstrap::BootstrapReport;
use crate::lab::gates::{GateResult, GateStatus};
use crate::lab::model::{LabError, LabProblem, ScenarioKind};
use crate::lab::plan::{DerivedTopology, PlanMachine, ResolvedIntensity, SkippedFamily};
use crate::ssh::Redactor;
use crate::util;

/// One scenario's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioResult {
    /// Scenario kind.
    pub id: ScenarioKind,
    /// Human name.
    pub title: String,
    /// Verdict.
    pub status: GateStatus,
    /// Checks the scenario measured.
    pub checks: Vec<crate::lab::gates::GateCheck>,
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// Operator notes.
    pub notes: Vec<String>,
    /// Redacted failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ScenarioResult {
    /// A skipped scenario.
    #[must_use]
    pub fn skipped(id: ScenarioKind, title: &str, reason: &str) -> Self {
        Self {
            id,
            title: title.to_owned(),
            status: GateStatus::Skipped,
            checks: vec![crate::lab::gates::GateCheck::skip(title, reason)],
            duration_ms: 0,
            notes: Vec::new(),
            error: None,
        }
    }

    /// True when the scenario passed or was not applicable.
    #[must_use]
    pub fn is_acceptable(&self) -> bool {
        matches!(self.status, GateStatus::Passed | GateStatus::Skipped)
    }
}

/// One topology's run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyRun {
    /// Topology.
    pub topology: DerivedTopology,
    /// Bootstrap result, when it ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<BootstrapReport>,
    /// Scenario results.
    pub scenarios: Vec<ScenarioResult>,
    /// Gate results.
    pub gates: Vec<GateResult>,
    /// True when every gate passed or was not applicable and at least one passed.
    pub passed: bool,
    /// ISO-8601 UTC start.
    pub started_at: String,
    /// ISO-8601 UTC finish.
    pub finished_at: String,
    /// Redacted failure that stopped the topology before the gates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl TopologyRun {
    /// Counts of gate verdicts.
    #[must_use]
    pub fn gate_counts(&self) -> (usize, usize, usize, usize) {
        count_gates(&self.gates)
    }
}

fn count_gates(gates: &[GateResult]) -> (usize, usize, usize, usize) {
    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let mut not_run = 0;
    for gate in gates {
        match gate.status {
            GateStatus::Passed => passed += 1,
            GateStatus::Failed => failed += 1,
            GateStatus::Skipped => skipped += 1,
            GateStatus::NotRun => not_run += 1,
        }
    }
    (passed, failed, skipped, not_run)
}

/// The complete run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabRun {
    /// `YYYYMMDDTHHMMSSZ-<hash8>`.
    pub run_id: String,
    /// Lab name.
    pub lab: String,
    /// Canonical document hash.
    pub document_hash: String,
    /// Resolved intensity.
    pub intensity: ResolvedIntensity,
    /// Canonical intensity hash.
    pub intensity_hash: String,
    /// Selected scenarios.
    pub scenarios: Vec<ScenarioKind>,
    /// Machines.
    pub machines: Vec<PlanMachine>,
    /// Per-topology results.
    pub topologies: Vec<TopologyRun>,
    /// Families that produced nothing.
    pub skipped_families: Vec<SkippedFamily>,
    /// ISO-8601 UTC start.
    pub started_at: String,
    /// ISO-8601 UTC finish.
    pub finished_at: String,
    /// Validation findings (warnings/notes).
    pub problems: Vec<LabProblem>,
    /// Git commit of the controller, best effort.
    pub git_commit: String,
}

impl LabRun {
    /// True when every topology passed and there is at least one topology.
    #[must_use]
    pub fn passed(&self) -> bool {
        !self.topologies.is_empty()
            && self.topologies.iter().all(|topology| topology.passed)
    }

    /// The verdict word used by the command output.
    #[must_use]
    pub fn verdict(&self) -> &'static str {
        if self.passed() {
            "CERTIFIED"
        } else {
            "NOT CERTIFIED"
        }
    }
}

/// Where the report was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportPaths {
    /// Markdown report.
    pub markdown: PathBuf,
    /// JSON report.
    pub json: PathBuf,
}

/// Default report root (`backend-rs/tools/lab/reports`, overridable with `PGCTL_LAB_REPORTS`).
#[must_use]
pub fn default_reports_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PGCTL_LAB_REPORTS") {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/lab/reports")
}

/// Default generated-config root (`backend-rs/tools/lab/configs`).
#[must_use]
pub fn default_configs_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PGCTL_LAB_CONFIGS") {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/lab/configs")
}

/// Days-to-civil conversion (Howard Hinnant's algorithm), UTC only.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let month = month as u32;
    (year + i64::from(month <= 2), month, day)
}

/// `YYYY-MM-DDTHH:MM:SSZ` for a Unix timestamp.
#[must_use]
pub fn format_utc(unix: u64) -> String {
    let days = i64::try_from(unix / 86_400).unwrap_or(i64::MAX);
    let seconds = unix % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    )
}

/// Current UTC timestamp.
#[must_use]
pub fn now_utc() -> String {
    format_utc(util::now_unix())
}

/// A run id that is safe as a directory name.
#[must_use]
pub fn run_id(document_hash: &str) -> String {
    let stamp = now_utc().replace('-', "").replace(':', "");
    let short = document_hash.get(..8).unwrap_or(document_hash);
    format!("{stamp}-{short}")
}

/// Git commit of the controller, best effort (`unknown` when git is unavailable).
#[must_use]
pub fn git_commit() -> String {
    if let Ok(commit) = std::env::var("GIT_COMMIT") {
        let trimmed = commit.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        _ => "unknown".to_owned(),
    }
}

fn status_word(status: GateStatus) -> &'static str {
    status.as_str()
}

/// Render the Markdown report.
#[must_use]
pub fn render_markdown(run: &LabRun) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("# Multi-machine lab report — {}", run.lab));
    lines.push(String::new());
    lines.push(format!(
        "- Run: `{}` · started {} · finished {}",
        run.run_id, run.started_at, run.finished_at
    ));
    lines.push(format!(
        "- Document: sha256 `{}` · git `{}`",
        run.document_hash, run.git_commit
    ));
    lines.push(format!(
        "- Intensity: `{}`{} · sha256 `{}`",
        run.intensity.preset,
        if run.intensity.overridden.is_empty() {
            String::new()
        } else {
            format!(" + overrides ({})", run.intensity.overridden.join(", "))
        },
        run.intensity_hash
    ));
    lines.push(format!(
        "- Scenarios: {}",
        run.scenarios
            .iter()
            .map(|scenario| scenario.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    lines.push(format!(
        "- Machines: {}",
        run.machines
            .iter()
            .map(|machine| format!(
                "`{}` {} [{}]",
                machine.id,
                machine.address,
                machine
                    .roles
                    .iter()
                    .map(|role| role.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            ))
            .collect::<Vec<_>>()
            .join("; ")
    ));
    lines.push(String::new());
    lines.push("| Topology | Family | Deploy | Passed | Failed | Skipped | Not run | Verdict |".to_owned());
    lines.push("| :--- | :--- | :--- | ---: | ---: | ---: | ---: | :--- |".to_owned());
    for topology in &run.topologies {
        let (passed, failed, skipped, not_run) = count_gates(&topology.gates);
        lines.push(format!(
            "| {} | {} | {} | {passed} | {failed} | {skipped} | {not_run} | {} |",
            topology.topology.id,
            topology.topology.family.as_str(),
            topology.topology.deploy_mode.as_str(),
            if topology.passed {
                "CERTIFIED"
            } else {
                "NOT CERTIFIED"
            }
        ));
    }
    if run.skipped_families.is_empty() {
        lines.push(String::new());
    } else {
        lines.push(String::new());
        lines.push("## Families that produced no topology".to_owned());
        lines.push(String::new());
        for entry in &run.skipped_families {
            lines.push(format!("- `{}`: {}", entry.family.as_str(), entry.reason));
        }
    }
    lines.push(String::new());
    lines.push("## Resolved intensity".to_owned());
    lines.push(String::new());
    lines.push("```json".to_owned());
    lines.push(
        serde_json::to_string_pretty(&run.intensity).unwrap_or_else(|_| "{}".to_owned()),
    );
    lines.push("```".to_owned());
    lines.push(String::new());
    lines.push("## Gate detail".to_owned());
    lines.push(String::new());
    for topology in &run.topologies {
        lines.push(format!(
            "### {} — {}",
            topology.topology.id, topology.topology.name
        ));
        lines.push(String::new());
        lines.push(format!(
            "Started {} · finished {} · machines {}",
            topology.started_at,
            topology.finished_at,
            topology.topology.machines_used.join(", ")
        ));
        lines.push(String::new());
        if let Some(error) = &topology.error {
            lines.push(format!("Topology failed before the gates: {error}"));
            lines.push(String::new());
        }
        if let Some(bootstrap) = &topology.bootstrap {
            lines.push(format!(
                "Bootstrap: {} machine(s) checked, {} provisioner host(s) converged, {} pinned, release {}",
                bootstrap.machines.len(),
                bootstrap.provisioned.len(),
                bootstrap.pinned.len(),
                bootstrap
                    .release
                    .as_ref()
                    .map(|release| release.release_id.as_str())
                    .unwrap_or("not configured")
            ));
            for note in &bootstrap.notes {
                lines.push(format!("- note: {note}"));
            }
            lines.push(String::new());
        }
        for scenario in &topology.scenarios {
            lines.push(format!(
                "- **Scenario {}** — {} ({}ms)",
                scenario.id.as_str(),
                status_word(scenario.status),
                scenario.duration_ms
            ));
            for check in &scenario.checks {
                lines.push(format!(
                    "  - {} {} — {}",
                    check.status.as_str(),
                    check.name,
                    check.detail.replace('\n', " ")
                ));
            }
            for note in &scenario.notes {
                lines.push(format!("  - note: {note}"));
            }
            if let Some(error) = &scenario.error {
                lines.push(format!("  - error: {error}"));
            }
        }
        if !topology.scenarios.is_empty() {
            lines.push(String::new());
        }
        for gate in &topology.gates {
            lines.push(format!(
                "- **Gate {}** — {} ({}ms) — {}",
                gate.gate.as_str(),
                status_word(gate.status),
                gate.duration_ms,
                gate.name
            ));
            for check in &gate.checks {
                lines.push(format!(
                    "  - {} {} — {}",
                    check.status.as_str(),
                    check.name,
                    check.detail.replace('\n', " ")
                ));
            }
            if let Some(error) = &gate.error {
                lines.push(format!("  - note: {error}"));
            }
        }
        lines.push(String::new());
    }
    lines.push("## Verdict rule".to_owned());
    lines.push(String::new());
    lines.push(
        "A topology is CERTIFIED only when it deployed, every gate PASSED or SKIPPED (not applicable) \
         and at least one gate PASSED. SKIPPED checks never count as passes. The ledger gate asserts \
         zero double-entry drift and `gl_account_shards == journal_lines` plus the per-shard \
         checkpoint/sequence proof."
            .to_owned(),
    );
    lines.push(String::new());
    lines.join("\n")
}

/// Write both reports atomically (0600) and return their paths.
pub fn write_report(
    run: &LabRun,
    directory: &Path,
    secrets: &[String],
) -> Result<ReportPaths, LabError> {
    let redactor = Redactor::new(secrets.iter().cloned());
    let dir = directory.join(&run.run_id);
    std::fs::create_dir_all(&dir).map_err(|error| LabError::Io {
        path: dir.display().to_string(),
        message: error.to_string(),
    })?;
    let json_path = dir.join("report.json");
    let markdown_path = dir.join("report.md");
    let json = serde_json::to_string_pretty(run).unwrap_or_else(|_| "{}".to_owned());
    let markdown = render_markdown(run);
    util::write_atomic(
        &json_path,
        format!("{}\n", redactor.redact(&json)).as_bytes(),
        0o600,
    )
    .map_err(|error| LabError::Io {
        path: json_path.display().to_string(),
        message: error.to_string(),
    })?;
    util::write_atomic(
        &markdown_path,
        format!("{}\n", redactor.redact(&markdown)).as_bytes(),
        0o600,
    )
    .map_err(|error| LabError::Io {
        path: markdown_path.display().to_string(),
        message: error.to_string(),
    })?;
    Ok(ReportPaths {
        markdown: markdown_path,
        json: json_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;
    use crate::lab::plan::build_plan;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    const DOC: &str = r#"
    {
      "version": 1,
      "lab": { "name": "report-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "vm1", "address": "10.0.0.61",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "object", "fake-rails"] }
      ],
      "services": { "objectStore": { "machine": "vm1" } }
    }
    "#;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pgctl-lab-report-{name}-{}-{}-{unique}",
            std::process::id(),
            util::now_unix()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn utc_formatting_matches_known_timestamps() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_utc(1_767_225_600), "2026-01-01T00:00:00Z");
    }

    #[test]
    fn run_ids_are_safe_directory_names() {
        let id = run_id("0123456789abcdef0123456789abcdef");
        assert!(id.ends_with("-01234567"));
        assert!(!id.contains(':'));
        assert_eq!(run_id("abc").split('-').count(), 2);
    }

    #[test]
    fn a_report_is_redacted_and_written_0600() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secret = "super-secret-value-123";
        let run = LabRun {
            run_id: "20260101T000000Z-deadbeef".to_owned(),
            lab: doc.lab.name.clone(),
            document_hash: plan.document_hash.clone(),
            intensity: plan.intensity.clone(),
            intensity_hash: plan.intensity_hash.clone(),
            scenarios: vec![ScenarioKind::Deploy],
            machines: plan.machines.clone(),
            topologies: vec![TopologyRun {
                topology: plan.topologies[0].clone(),
                bootstrap: None,
                scenarios: vec![ScenarioResult::skipped(
                    ScenarioKind::Deploy,
                    "deploy",
                    &format!("failed with password={secret}"),
                )],
                gates: Vec::new(),
                passed: false,
                started_at: now_utc(),
                finished_at: now_utc(),
                error: Some(format!("DB_PASSWORD={secret}")),
            }],
            skipped_families: plan.skipped.clone(),
            started_at: now_utc(),
            finished_at: now_utc(),
            problems: plan.problems.clone(),
            git_commit: "abc1234".to_owned(),
        };
        assert!(!run.passed());
        assert_eq!(run.verdict(), "NOT CERTIFIED");
        let dir = temp_dir("write");
        let paths = write_report(&run, &dir, &[secret.to_owned()]).expect("write");
        let markdown = std::fs::read_to_string(&paths.markdown).expect("markdown");
        let json = std::fs::read_to_string(&paths.json).expect("json");
        assert!(!markdown.contains(secret));
        assert!(!json.contains(secret));
        assert!(markdown.contains("# Multi-machine lab report"));
        assert!(markdown.contains("| Topology |"));
        assert!(markdown.contains("NOT CERTIFIED"));
        assert!(markdown.contains("SKIP deploy"));
        assert!(json.contains("\"runId\""));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in [&paths.markdown, &paths.json] {
                assert_eq!(
                    std::fs::metadata(path).expect("meta").permissions().mode() & 0o777,
                    0o600
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate_counts_are_explicit() {
        let gates = vec![
            GateResult {
                gate: crate::lab::gates::GateId::Health,
                name: "Service health".to_owned(),
                status: GateStatus::Passed,
                checks: Vec::new(),
                duration_ms: 1,
                error: None,
            },
            GateResult {
                gate: crate::lab::gates::GateId::Redis,
                name: "Redis".to_owned(),
                status: GateStatus::Failed,
                checks: Vec::new(),
                duration_ms: 1,
                error: None,
            },
            GateResult {
                gate: crate::lab::gates::GateId::RoleTls,
                name: "TLS".to_owned(),
                status: GateStatus::Skipped,
                checks: Vec::new(),
                duration_ms: 0,
                error: None,
            },
            GateResult {
                gate: crate::lab::gates::GateId::BackupRestore,
                name: "Backup".to_owned(),
                status: GateStatus::NotRun,
                checks: Vec::new(),
                duration_ms: 0,
                error: None,
            },
        ];
        assert_eq!(count_gates(&gates), (1, 1, 1, 1));
    }
}
