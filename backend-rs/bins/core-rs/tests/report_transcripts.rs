//! Golden vectors for the dynamic authoring transcripts and migration prompts (P8-T01).
//!
//! The fixtures under `tests/golden-vectors/report-transcripts/` are generated from the TypeScript
//! SDK by `backend-rs/tools/report-transcripts/gen.ts` (run it without `--check` to refresh, with
//! `--check` in CI). This test proves the Rust builder reproduces them byte for byte against the
//! real committed host catalogue (`routes/admin_report_engine/admin_report_catalog.json`) and the
//! released merchant catalogue.
//!
//! Run with `cargo test -p core-rs --test report_transcripts`. No database is required.

use std::path::PathBuf;

use core_rs::routes::report_host;
use pg_report_engine::transcript::{
    build_admin_transcript, build_chrome_authoring_transcript, build_chrome_migration_prompt,
    build_released_merchant_report_authoring_transcript, build_report_migration_prompt,
    MigrationCompatibility, MigrationPromptInput, ReportTranscriptOptions, TranscriptCatalog,
    TranscriptRequest,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden-vectors/report-transcripts")
}

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn read_json(path: &std::path::Path) -> Value {
    serde_json::from_str(&read(path))
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn epoch() -> chrono::DateTime<chrono::Utc> {
    pg_report_engine::transcript::snapshot_generated_at()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing string field {key}: {value}"))
}

fn optional_text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[test]
fn the_unfiltered_report_transcript_is_the_committed_snapshot() {
    let snapshot = report_host::host_snapshot();
    let request = TranscriptRequest {
        generated_at: Some(epoch()),
        ..TranscriptRequest::default()
    };
    let result = build_admin_transcript(
        &snapshot.host,
        &snapshot.catalog,
        TranscriptCatalog::released(),
        &request,
    );
    let committed = read(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/routes/admin_report_engine/transcript_admin.md"),
    );
    assert_eq!(result.markdown, committed);
    assert_eq!(result.filename, "report-engine-ai-transcript-v1.1.md");
    assert_eq!(result.content_type, "text/markdown");
    assert_eq!(result.spec_version, "1.0");
    assert_eq!(result.engine_version, "1.0.0");
    assert_eq!(result.transcript_version, "1.1");
}

#[test]
fn the_unfiltered_chrome_transcript_is_the_committed_snapshot() {
    let snapshot = report_host::host_snapshot();
    let result = build_chrome_authoring_transcript(
        &snapshot.host,
        &pg_report_engine::transcript::ChromeTranscriptOptions {
            generated_at: Some(epoch()),
            merchant_mode: false,
        },
    );
    let committed = read(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/routes/admin_report_engine/transcript_chrome_admin.md"),
    );
    assert_eq!(result.markdown, committed);
    assert_eq!(result.filename, "chrome-engine-ai-transcript-v1.1.md");
    assert_eq!(result.spec_version, "1.0");
}

#[test]
fn every_route_shaped_transcript_case_matches_the_typescript_builder() {
    let directory = fixtures_dir();
    let manifest = read_json(&directory.join("manifest.json"));
    let cases = manifest["cases"]
        .as_array()
        .expect("manifest cases")
        .clone();
    assert!(
        cases.len() >= 10,
        "the manifest must cover the filter matrix"
    );
    let snapshot = report_host::host_snapshot();
    for case in cases {
        let name = text(&case, "name");
        let request = TranscriptRequest {
            kind: optional_text(&case, "kind"),
            domains: optional_text(&case, "domains"),
            models: optional_text(&case, "models"),
            brief: optional_text(&case, "brief"),
            generated_at: Some(epoch()),
        };
        let result = build_admin_transcript(
            &snapshot.host,
            &snapshot.catalog,
            TranscriptCatalog::released(),
            &request,
        );
        let file = text(&case, "markdown_file");
        let expected = read(&directory.join(file));
        assert_eq!(
            result.markdown, expected,
            "transcript case {name} ({file}) differs from the TypeScript builder"
        );
        assert_eq!(sha256_hex(&result.markdown), text(&case, "markdown_sha256"));
        let response = &case["expected"];
        assert_eq!(result.filename, text(response, "filename"), "{name}");
        assert_eq!(result.content_type, text(response, "contentType"), "{name}");
        assert_eq!(result.spec_version, text(response, "specVersion"), "{name}");
        assert_eq!(
            result.engine_version,
            text(response, "engineVersion"),
            "{name}"
        );
        assert_eq!(
            result.transcript_version,
            text(response, "transcriptVersion"),
            "{name}"
        );
        assert_eq!(result.to_json()["markdown"], result.markdown);
    }
}

#[test]
fn the_merchant_transcripts_match_the_merchant_snapshots() {
    let directory = fixtures_dir();
    let manifest = read_json(&directory.join("merchant.json"));
    let merchant_module = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/routes/merchant");

    let assets = build_released_merchant_report_authoring_transcript(&ReportTranscriptOptions {
        generated_at: Some(epoch()),
        merchant_assets_enabled: true,
        ..ReportTranscriptOptions::default()
    });
    let expected_assets = read(&directory.join(text(&manifest["assets"], "markdown_file")));
    assert_eq!(assets.markdown, expected_assets);
    assert_eq!(
        assets.markdown,
        read(&merchant_module.join("transcript_merchant_assets.md"))
    );
    assert_eq!(
        sha256_hex(&assets.markdown),
        text(&manifest["assets"], "sha256")
    );

    let no_assets = build_released_merchant_report_authoring_transcript(&ReportTranscriptOptions {
        generated_at: Some(epoch()),
        merchant_assets_enabled: false,
        ..ReportTranscriptOptions::default()
    });
    let expected_no_assets = read(&directory.join(text(&manifest["no_assets"], "markdown_file")));
    assert_eq!(no_assets.markdown, expected_no_assets);
    assert_eq!(
        no_assets.markdown,
        read(&merchant_module.join("transcript_merchant_no_assets.md"))
    );

    let host = pg_report_engine::transcript::merchant_snapshot();
    let chrome = build_chrome_authoring_transcript(
        &host.host,
        &pg_report_engine::transcript::ChromeTranscriptOptions {
            generated_at: Some(epoch()),
            merchant_mode: true,
        },
    );
    assert_eq!(
        chrome.markdown,
        read(&directory.join(text(&manifest["chrome"], "markdown_file")))
    );
    assert_eq!(
        chrome.markdown,
        read(&merchant_module.join("transcript_chrome_merchant.md"))
    );
}

#[test]
fn every_migration_prompt_case_matches_the_typescript_builder() {
    let directory = fixtures_dir();
    let manifest = read_json(&directory.join("prompts/cases.json"));
    let cases = manifest["cases"].as_array().expect("prompt cases").clone();
    assert!(cases.len() >= 4);
    for case in &cases {
        let name = text(case, "name");
        let subject = text(case, "subject");
        let old_spec = &case["old_spec"];
        let compatibility = MigrationCompatibility::from_json(&case["compatibility"]);
        let input = MigrationPromptInput {
            code: text(case, "code"),
            version: i32::try_from(case["version"].as_i64().expect("version")).expect("version"),
            old_spec,
            compatibility,
            target_transcript: text(case, "target_transcript"),
            target_transcript_version: text(case, "target_transcript_version"),
            merchant_mode: case["merchant_mode"].as_bool().unwrap_or(false),
        };
        let prompt = if subject == "CHROME" {
            build_chrome_migration_prompt(&input)
        } else {
            build_report_migration_prompt(&input)
        };
        let expected = read(&directory.join("prompts").join(text(case, "prompt_file")));
        assert_eq!(prompt, expected, "prompt case {name} differs");
        assert_eq!(sha256_hex(&prompt), text(case, "prompt_sha256"), "{name}");
    }
}

#[test]
fn the_full_transcript_prompt_embeds_the_released_transcript() {
    let directory = fixtures_dir();
    let manifest = read_json(&directory.join("prompts/cases.json"));
    let full = &manifest["full_transcript"];
    let snapshot = report_host::host_snapshot();
    let transcript = build_admin_transcript(
        &snapshot.host,
        &snapshot.catalog,
        TranscriptCatalog::released(),
        &TranscriptRequest {
            generated_at: Some(epoch()),
            ..TranscriptRequest::default()
        },
    );
    let compatibility = MigrationCompatibility::from_json(&full["compatibility"]);
    let prompt = build_report_migration_prompt(&MigrationPromptInput {
        code: text(full, "code"),
        version: i32::try_from(full["version"].as_i64().expect("version")).expect("version"),
        old_spec: &full["old_spec"],
        compatibility,
        target_transcript: &transcript.markdown,
        target_transcript_version: text(full, "target_transcript_version"),
        merchant_mode: false,
    });
    let expected = read(&directory.join("prompts").join(text(full, "prompt_file")));
    assert_eq!(prompt, expected);
    assert!(prompt.contains(
        "# Libyan National Payment Gateway — Dynamic Report Engine AI Authoring Transcript (v1.1)"
    ));
}

#[test]
fn the_generator_check_gate_covers_every_released_file() {
    // A lightweight guard so a stale fixture directory is noticed even when the generator is not
    // run: every manifest entry must exist and every committed snapshot must be non-empty.
    let directory = fixtures_dir();
    let manifest = read_json(&directory.join("manifest.json"));
    for case in manifest["cases"].as_array().expect("cases") {
        let path = directory.join(text(case, "markdown_file"));
        assert!(path.is_file(), "missing fixture {}", path.display());
        assert_eq!(sha256_hex(&read(&path)), text(case, "markdown_sha256"));
    }
    let prompts = read_json(&directory.join("prompts/cases.json"));
    for case in prompts["cases"].as_array().expect("prompt cases") {
        let path = directory.join("prompts").join(text(case, "prompt_file"));
        assert!(path.is_file(), "missing prompt fixture {}", path.display());
        assert_eq!(sha256_hex(&read(&path)), text(case, "prompt_sha256"));
    }
}
