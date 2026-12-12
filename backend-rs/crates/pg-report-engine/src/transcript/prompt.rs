//! Migration prompts for stored report and chrome specs.
//!
//! Port of `core-back/lib/reportEngineSdk/migrations/buildMigrationPrompt.ts` and
//! `reportMigrationRegistry.ts`. The registry is empty in the TypeScript SDK today, so every prompt
//! renders the same "no subject-specific guide" fallback; the guide type and lookup are ported so a
//! future registered transition has one obvious place to add.
//!
//! The prompt embeds the caller's already-built target transcript (the routes build it with the
//! request timestamp, like `engine.buildTranscript({})`), the stored spec exactly as persisted and
//! the compatibility finding from the shared classifier.

#![forbid(unsafe_code)]

use serde_json::Value;

use crate::version::{
    major_version_of, REPORT_CHROME_SPEC_VERSION, REPORT_CHROME_TRANSCRIPT_VERSION,
    REPORT_ENGINE_VERSION, REPORT_SPEC_VERSION, REPORT_TRANSCRIPT_VERSION,
};

use super::render::pretty_json;

/// `MigrationSubject`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationSubject {
    /// Report descriptors.
    Report,
    /// Header/footer chrome.
    Chrome,
}

/// One registered engine-major transition (`ReportEngineMigrationGuide`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportEngineMigrationGuide {
    /// The guide id.
    pub id: &'static str,
    /// `REPORT` or `CHROME`.
    pub subject: MigrationSubject,
    /// The stored engine major.
    pub from_engine_major: u32,
    /// The target engine major.
    pub to_engine_major: u32,
    /// A one-line summary.
    pub summary: &'static str,
    /// Breaking changes, rendered as bullets.
    pub breaking_changes: &'static [&'static str],
    /// Extra prompt notes, rendered as bullets.
    pub prompt_notes: &'static [&'static str],
}

/// `REPORT_ENGINE_MIGRATION_GUIDES` — empty in the TypeScript SDK (engine 1.0.0 is the first major).
pub const REPORT_ENGINE_MIGRATION_GUIDES: &[ReportEngineMigrationGuide] = &[];

/// `findMigrationGuide(subject, fromEngineVersion, toEngineVersion)`.
#[must_use]
pub fn find_migration_guide(
    subject: MigrationSubject,
    from_engine_version: Option<&str>,
    to_engine_version: &str,
) -> Option<&'static ReportEngineMigrationGuide> {
    let from_major = major_version_of(from_engine_version)?;
    let to_major = major_version_of(Some(to_engine_version))?;
    REPORT_ENGINE_MIGRATION_GUIDES.iter().find(|guide| {
        guide.subject == subject
            && guide.from_engine_major == from_major
            && guide.to_engine_major == to_major
    })
}

/// One compatibility issue on the wire (`path`, `code`, `message`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MigrationIssue<'a> {
    /// `issue.path`.
    pub path: &'a str,
    /// `issue.code`.
    pub code: &'a str,
    /// `issue.message`.
    pub message: &'a str,
}

/// The compatibility finding the prompt renders.
///
/// Built from the API's compatibility JSON so the rendered status uses the wire names
/// (`COMPATIBLE` / `NEEDS_MIGRATION` / `INVALID`) exactly like `reportCompatibilityOf(row)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationCompatibility<'a> {
    /// `status`.
    pub status: &'a str,
    /// `reasonCode` (`UNKNOWN` when absent, as the TS template literal prints it).
    pub reason_code: Option<&'a str>,
    /// `message`.
    pub message: &'a str,
    /// `storedEngineVersion`.
    pub stored_engine_version: Option<&'a str>,
    /// `storedSpecVersion`.
    pub stored_spec_version: Option<&'a str>,
    /// `issues`.
    pub issues: Vec<MigrationIssue<'a>>,
}

impl<'a> MigrationCompatibility<'a> {
    /// Reads the finding from the compatibility JSON (`report_compatibility_json` / chrome view).
    ///
    /// Missing string fields fall back to the TS template-literal text (`undefined`), so a partial
    /// object never panics.
    #[must_use]
    pub fn from_json(value: &'a Value) -> Self {
        let text = |key: &str| value.get(key).and_then(Value::as_str);
        let issues = value
            .get("issues")
            .and_then(Value::as_array)
            .map(|issues| {
                issues
                    .iter()
                    .map(|issue| MigrationIssue {
                        path: issue
                            .get("path")
                            .and_then(Value::as_str)
                            .unwrap_or("undefined"),
                        code: issue
                            .get("code")
                            .and_then(Value::as_str)
                            .unwrap_or("undefined"),
                        message: issue
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("undefined"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            status: text("status").unwrap_or("undefined"),
            reason_code: text("reasonCode"),
            message: text("message").unwrap_or("undefined"),
            stored_engine_version: text("storedEngineVersion"),
            stored_spec_version: text("storedSpecVersion"),
            issues,
        }
    }
}

/// Everything `buildReportMigrationPrompt` / `buildChromeMigrationPrompt` reads.
#[derive(Debug, Clone)]
pub struct MigrationPromptInput<'a> {
    /// `report.code` / `chrome.code`.
    pub code: &'a str,
    /// The stored version.
    pub version: i32,
    /// The stored `spec_json`.
    pub old_spec: &'a Value,
    /// The compatibility finding.
    pub compatibility: MigrationCompatibility<'a>,
    /// The target transcript body (already stamped).
    pub target_transcript: &'a str,
    /// `transcript.transcriptVersion`; empty falls back to the released version.
    pub target_transcript_version: &'a str,
    /// Merchant line: merchant-safe models and the merchant Studio reminder.
    pub merchant_mode: bool,
}

fn render_compatibility(compatibility: &MigrationCompatibility<'_>) -> Vec<String> {
    let mut lines = vec![
        "### Compatibility Finding".to_owned(),
        format!("Status: {}", compatibility.status),
        format!("Reason: {}", compatibility.reason_code.unwrap_or("UNKNOWN")),
        format!("Message: {}", compatibility.message),
        format!(
            "Stored engine version: {}",
            compatibility.stored_engine_version.unwrap_or("unknown")
        ),
        format!(
            "Stored spec version: {}",
            compatibility.stored_spec_version.unwrap_or("unknown")
        ),
    ];
    if !compatibility.issues.is_empty() {
        lines.push("Issues:".to_owned());
        for issue in &compatibility.issues {
            lines.push(format!(
                "- [{}] {}: {}",
                issue.code, issue.path, issue.message
            ));
        }
    }
    lines
}

fn render_guide(
    subject: MigrationSubject,
    compatibility: &MigrationCompatibility<'_>,
) -> Vec<String> {
    let guide = find_migration_guide(
        subject,
        compatibility.stored_engine_version,
        REPORT_ENGINE_VERSION,
    );
    let Some(guide) = guide else {
        return vec![
            "### Migration Guide".to_owned(),
            "No subject-specific guide is registered for this transition. Use the target transcript and preserve the report semantics exactly.".to_owned(),
        ];
    };
    let mut lines = vec![
        "### Migration Guide".to_owned(),
        format!("Summary: {}", guide.summary),
        "Breaking changes:".to_owned(),
    ];
    lines.extend(
        guide
            .breaking_changes
            .iter()
            .map(|entry| format!("- {entry}")),
    );
    if !guide.prompt_notes.is_empty() {
        lines.push("Migration notes:".to_owned());
        lines.extend(guide.prompt_notes.iter().map(|entry| format!("- {entry}")));
    }
    lines
}

fn target_version<'a>(provided: &'a str, fallback: &'a str) -> &'a str {
    if provided.is_empty() {
        fallback
    } else {
        provided
    }
}

/// `buildReportMigrationPrompt`.
#[must_use]
pub fn build_report_migration_prompt(input: &MigrationPromptInput<'_>) -> String {
    let dry_run_reminder = if input.merchant_mode {
        "Verify the migrated spec in Merchant Report Studio; it may only use merchant-safe models, inputs and assets."
    } else {
        "Verify the migrated spec in Report Studio; it must pass all five verification layers."
    };
    let mut lines = vec![
        "# Report Descriptor Migration".to_owned(),
        String::new(),
        format!(
            "You are migrating the stored report `{}` version {} to the current Report Engine contract.",
            input.code, input.version
        ),
        format!("Target engine version: `{REPORT_ENGINE_VERSION}`"),
        format!("Target report spec version: `{REPORT_SPEC_VERSION}`"),
        format!(
            "Target authoring transcript version: `{}`",
            target_version(input.target_transcript_version, REPORT_TRANSCRIPT_VERSION)
        ),
        String::new(),
        "Return exactly one complete JSON `REPORT_DESCRIPTOR` object. No markdown fences, no commentary, no partial patch.".to_owned(),
        String::new(),
        "## Rules".to_owned(),
        "- Preserve the report's business meaning, datasets, filters, sections and bilingual intent.".to_owned(),
        "- Preserve `report.code`; `report.version` may stay unchanged because saving creates the next stored version.".to_owned(),
        "- Use only models, columns, relations, operators, transforms, sections, variables and limits from the target transcript.".to_owned(),
        "- Do not invent fields, SQL, external URLs, scripts or secrets.".to_owned(),
        "- Keep `i18n.locales.en` and `i18n.locales.ar` complete.".to_owned(),
        "- Do not author headers/footers inside the report spec. Keep the existing chrome selection mode; chrome is a separate workflow.".to_owned(),
        format!("- {dry_run_reminder}"),
        String::new(),
    ];
    lines.extend(render_compatibility(&input.compatibility));
    lines.push(String::new());
    lines.extend(render_guide(MigrationSubject::Report, &input.compatibility));
    lines.extend([
        String::new(),
        "## Original Stored Spec".to_owned(),
        "```json".to_owned(),
        pretty_json(input.old_spec),
        "```".to_owned(),
        String::new(),
        "## Target Authoring Transcript".to_owned(),
        input.target_transcript.to_owned(),
        String::new(),
        "## Required Output".to_owned(),
        "Return only the migrated JSON object. Before returning, run the target transcript's mandatory self-validation checklist.".to_owned(),
    ]);
    lines.join("\n")
}

/// `buildChromeMigrationPrompt`.
#[must_use]
pub fn build_chrome_migration_prompt(input: &MigrationPromptInput<'_>) -> String {
    let mut lines = vec![
        "# Report Header/Footer Migration".to_owned(),
        String::new(),
        format!(
            "You are migrating the stored header/footer `{}` version {} to the current Report Engine contract.",
            input.code, input.version
        ),
        format!("Target engine version: `{REPORT_ENGINE_VERSION}`"),
        format!("Target chrome spec version: `{REPORT_CHROME_SPEC_VERSION}`"),
        format!(
            "Target chrome transcript version: `{}`",
            target_version(input.target_transcript_version, REPORT_CHROME_TRANSCRIPT_VERSION)
        ),
        String::new(),
        "Return exactly one complete JSON `REPORT_CHROME` object. No markdown fences, no commentary, no partial patch.".to_owned(),
        String::new(),
        "## Rules".to_owned(),
        "- Preserve the chrome code and chrome type.".to_owned(),
        "- Preserve the intended visual design, height, first-page behaviour and accent/border style.".to_owned(),
        "- Preserve every locale and translation key; `en` and `ar` remain mandatory.".to_owned(),
        "- Use only variables and fields documented in the target chrome transcript.".to_owned(),
        "- Assets must be declared in `required_assets` and referenced as `asset://asset_key`; no external or data URLs.".to_owned(),
        "- Keep `used_variables` exactly in sync with the template.".to_owned(),
        "- If the original chrome had assets, remind the user to re-attach the asset zip when saving the migrated version.".to_owned(),
        "- Verify the migrated chrome in Chrome Studio or Report Branding and save it as a new version.".to_owned(),
        String::new(),
    ];
    lines.extend(render_compatibility(&input.compatibility));
    lines.push(String::new());
    lines.extend(render_guide(MigrationSubject::Chrome, &input.compatibility));
    lines.extend([
        String::new(),
        "## Original Stored Chrome Spec".to_owned(),
        "```json".to_owned(),
        pretty_json(input.old_spec),
        "```".to_owned(),
        String::new(),
        "## Target Chrome Authoring Transcript".to_owned(),
        input.target_transcript.to_owned(),
        String::new(),
        "## Required Output".to_owned(),
        "Return only the migrated JSON object. Before returning, run the target transcript's mandatory self-validation checklist.".to_owned(),
    ]);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn compatibility_value() -> Value {
        json!({
            "status": "NEEDS_MIGRATION",
            "reasonCode": "ENGINE_MAJOR_VERSION_MISMATCH",
            "message": "The report was authored for engine major 2; this engine is 1.0.0",
            "storedEngineVersion": "2.0.0",
            "storedSpecVersion": "0.9",
            "currentEngineVersion": "1.0.0",
            "currentSpecVersion": "1.0",
            "declaredSpecVersion": "0.9",
            "issues": [
                {"path": "spec_version", "code": "invalid_literal", "message": "Expected \"1.0\""}
            ],
            "promptAvailable": true
        })
    }

    #[test]
    fn the_report_prompt_matches_the_ts_layout_and_fallback_guide() {
        let old_spec = json!({"spec_kind": "REPORT_DESCRIPTOR", "report": {"code": "legacy"}});
        let compatibility = compatibility_value();
        let prompt = build_report_migration_prompt(&MigrationPromptInput {
            code: "legacy",
            version: 3,
            old_spec: &old_spec,
            compatibility: MigrationCompatibility::from_json(&compatibility),
            target_transcript: "## Target transcript\n",
            target_transcript_version: "1.1",
            merchant_mode: false,
        });
        assert!(prompt.starts_with("# Report Descriptor Migration\n"));
        assert!(prompt.contains("You are migrating the stored report `legacy` version 3"));
        assert!(prompt.contains("Target authoring transcript version: `1.1`"));
        assert!(prompt.contains("### Compatibility Finding\nStatus: NEEDS_MIGRATION"));
        assert!(prompt.contains("Reason: ENGINE_MAJOR_VERSION_MISMATCH"));
        assert!(prompt.contains("- [invalid_literal] spec_version: Expected \"1.0\""));
        assert!(prompt.contains("### Migration Guide\nNo subject-specific guide is registered"));
        assert!(prompt.contains("- Verify the migrated spec in Report Studio"));
        assert!(prompt.contains("## Original Stored Spec\n```json\n{\n  \"spec_kind\""));
        assert!(prompt.contains("## Target Authoring Transcript\n## Target transcript\n"));
        assert!(prompt.ends_with(
            "## Required Output\nReturn only the migrated JSON object. Before returning, run the target transcript's mandatory self-validation checklist."
        ));
    }

    #[test]
    fn merchant_and_empty_version_variants() {
        let old_spec = json!({"spec_kind": "REPORT_DESCRIPTOR"});
        let compatibility = compatibility_value();
        let prompt = build_report_migration_prompt(&MigrationPromptInput {
            code: "legacy",
            version: 1,
            old_spec: &old_spec,
            compatibility: MigrationCompatibility::from_json(&compatibility),
            target_transcript: "",
            target_transcript_version: "",
            merchant_mode: true,
        });
        assert!(prompt.contains("- Verify the migrated spec in Merchant Report Studio"));
        assert!(prompt.contains("Target authoring transcript version: `1.1`"));
    }

    #[test]
    fn the_chrome_prompt_uses_the_chrome_versions_and_fallbacks() {
        let old_spec = json!({"spec_kind": "REPORT_CHROME"});
        let compatibility = json!({
            "status": "INVALID",
            "reasonCode": null,
            "message": "Missing version metadata",
            "storedEngineVersion": null,
            "storedSpecVersion": null,
            "issues": [],
        });
        let prompt = build_chrome_migration_prompt(&MigrationPromptInput {
            code: "legacy-header",
            version: 2,
            old_spec: &old_spec,
            compatibility: MigrationCompatibility::from_json(&compatibility),
            target_transcript: "chrome",
            target_transcript_version: "",
            merchant_mode: false,
        });
        assert!(prompt.starts_with("# Report Header/Footer Migration\n"));
        assert!(prompt.contains("Target chrome spec version: `1.0`"));
        assert!(prompt.contains("Target chrome transcript version: `1.1`"));
        assert!(prompt.contains("Status: INVALID"));
        assert!(prompt.contains("Reason: UNKNOWN"));
        assert!(prompt.contains("Stored engine version: unknown"));
        assert!(prompt.contains("Stored spec version: unknown"));
        assert!(!prompt.contains("Issues:"));
    }

    #[test]
    fn the_guide_registry_is_empty_and_lookup_is_version_gated() {
        assert!(REPORT_ENGINE_MIGRATION_GUIDES.is_empty());
        assert!(find_migration_guide(MigrationSubject::Report, Some("2.0.0"), "1.0.0").is_none());
        assert!(find_migration_guide(MigrationSubject::Report, None, "1.0.0").is_none());
        assert!(find_migration_guide(MigrationSubject::Chrome, Some("1.0.0"), "1.0.0").is_none());
    }
}
