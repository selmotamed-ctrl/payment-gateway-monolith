//! Golden vectors for the integration-spec JSON Schema and the AI transcript
//! (`spec-importer-schema.json`).
//!
//! Generated from `core-back/engine/specImporter/{specSchema,TranscriptBuilder}.ts` with
//! `generatedAt = 2026-01-01T00:00:00.000Z`.

use chrono::{TimeZone, Utc};
use pg_spec_importer::transcript::{build_transcript_kit, JSON_SCHEMA_ARTEFACT};
use serde::Deserialize;
use serde_json::{Map, Value};

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/spec-importer-schema.json"
));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    spec_version: String,
    filename: String,
    content_type: String,
    json_schema: Value,
    vocabulary: Map<String, Value>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    markdown: String,
    markdown_bytes: usize,
    markdown_sha256: String,
}

#[test]
fn the_json_schema_and_transcript_match_the_typescript_builder() {
    let file: File = serde_json::from_str(VECTOR).expect("spec importer vectors");
    assert_eq!(file.cases.len(), 1);
    let generated_at = Utc
        .with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
        .single()
        .expect("fixed instant");
    let kit = build_transcript_kit(None, generated_at);
    let case = &file.cases[0];
    assert_eq!(kit.spec_version, file.spec_version);
    assert_eq!(kit.filename, file.filename);
    assert_eq!(kit.content_type, file.content_type);
    assert_eq!(kit.vocabulary, file.vocabulary);
    assert_eq!(kit.markdown, case.markdown);
    assert_eq!(kit.markdown.len(), case.markdown_bytes);
    assert_eq!(
        pg_crypto::sha256_hex(kit.markdown.as_bytes()),
        case.markdown_sha256
    );

    let artefact: Value =
        serde_json::from_str(JSON_SCHEMA_ARTEFACT).expect("committed schema artefact");
    assert_eq!(artefact, file.json_schema);
}
