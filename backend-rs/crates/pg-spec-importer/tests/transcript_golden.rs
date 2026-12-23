//! Byte-for-byte golden contract for the AI transcript builder.
//!
//! The fixtures are the committed released transcript artefacts generated with
//! `generatedAt = 2026-01-01T00:00:00.000Z`.

use chrono::{TimeZone, Utc};
use pg_spec_importer::transcript::{build_transcript_kit, RailKind, JSON_SCHEMA_ARTEFACT};
use pg_spec_importer::SPEC_VERSION;

fn generated_at() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
        .single()
        .expect("a valid instant")
}

fn manifest() -> serde_json::Value {
    serde_json::from_str(include_str!("fixtures/transcript-manifest.json"))
        .expect("the manifest fixture must be valid JSON")
}

fn sha256_hex(value: &str) -> String {
    pg_crypto::sha256_hex(value.as_bytes())
}

fn assert_text_equal(actual: &str, expected: &str, key: &str) {
    if actual == expected {
        return;
    }
    let left = actual.as_bytes();
    let right = expected.as_bytes();
    let index = left
        .iter()
        .zip(right.iter())
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| left.len().min(right.len()));
    let start = index.saturating_sub(120);
    let end_actual = (index + 200).min(left.len());
    let end_expected = (index + 200).min(right.len());
    panic!(
        "markdown drifted for {key} at byte {index}\nrust: {:?}\nts:   {:?}",
        String::from_utf8_lossy(&left[start..end_actual]),
        String::from_utf8_lossy(&right[start..end_expected])
    );
}

#[test]
fn every_rail_kind_reproduces_the_committed_markdown() {
    let manifest = manifest();
    let cases: [(&str, Option<RailKind>, &str); 7] = [
        (
            "generic",
            None,
            include_str!("fixtures/transcript-generic.md"),
        ),
        (
            "OTP_PULL",
            Some(RailKind::OtpPull),
            include_str!("fixtures/transcript-otp.md"),
        ),
        (
            "REDIRECT",
            Some(RailKind::Redirect),
            include_str!("fixtures/transcript-redirect.md"),
        ),
        (
            "EMBEDDED",
            Some(RailKind::Embedded),
            include_str!("fixtures/transcript-embedded.md"),
        ),
        (
            "QR_DISPLAY",
            Some(RailKind::QrDisplay),
            include_str!("fixtures/transcript-qr_display.md"),
        ),
        (
            "PUSH_APPROVAL",
            Some(RailKind::PushApproval),
            include_str!("fixtures/transcript-push_approval.md"),
        ),
        (
            "HYBRID",
            Some(RailKind::Hybrid),
            include_str!("fixtures/transcript-hybrid.md"),
        ),
    ];
    for (key, kind, expected) in cases {
        let kit = build_transcript_kit(kind, generated_at());
        assert_text_equal(&kit.markdown, expected, key);
        assert_eq!(kit.spec_version, SPEC_VERSION);
        assert_eq!(kit.content_type, "text/markdown");
        assert_eq!(
            kit.filename,
            manifest[key]["filename"].as_str().expect("filename"),
            "filename drifted for {key}"
        );
        let digest = sha256_hex(&kit.markdown);
        assert_eq!(
            digest,
            manifest[key]["markdownSha256"].as_str().expect("sha256"),
            "markdown sha256 drifted for {key}"
        );
    }
}

#[test]
fn the_response_body_is_byte_identical_to_the_committed_json() {
    let kit = build_transcript_kit(None, generated_at());
    let actual = serde_json::to_string(&kit).expect("serialisable kit");
    let expected = include_str!("fixtures/transcript-generic.json").trim_end_matches('\n');
    if actual != expected {
        // Show the first divergence so a failure is actionable.
        let left = actual.as_bytes();
        let right = expected.as_bytes();
        let index = left
            .iter()
            .zip(right.iter())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| left.len().min(right.len()));
        let start = index.saturating_sub(80);
        let end = (index + 120).min(left.len()).min(right.len());
        panic!(
            "response body drifted at byte {index}\nrust: {}\nts:   {}",
            String::from_utf8_lossy(&left[start..end]),
            String::from_utf8_lossy(&right[start..end])
        );
    }
}

#[test]
fn the_committed_json_schema_is_the_transcript_block() {
    let kit = build_transcript_kit(None, generated_at());
    assert!(
        kit.markdown.contains(JSON_SCHEMA_ARTEFACT),
        "the transcript must embed the committed z.toJSONSchema artefact verbatim"
    );
    // The artefact is the pretty-printed `JSON.stringify(schema, null, 2)`.
    let value: serde_json::Value =
        serde_json::from_str(JSON_SCHEMA_ARTEFACT).expect("valid JSON schema");
    let repretty = serde_json::to_string_pretty(&value).expect("re-serialisable");
    assert_eq!(
        repretty, JSON_SCHEMA_ARTEFACT,
        "the artefact must be canonical pretty JSON"
    );
}

#[test]
fn the_vocabulary_is_the_closed_set_fixture() {
    let kit = build_transcript_kit(None, generated_at());
    let actual = serde_json::to_string_pretty(&serde_json::Value::Object(kit.vocabulary.clone()))
        .expect("serialisable vocabulary");
    let expected = include_str!("fixtures/vocabulary.json").trim_end_matches('\n');
    assert_eq!(actual, expected);
}

#[test]
fn the_generated_at_stamp_uses_the_committed_iso_format() {
    let kit = build_transcript_kit(None, generated_at());
    assert!(
        kit.markdown
            .contains("> Generated by the platform on 2026-01-01T00:00:00.000Z."),
        "the builder must stamp the exact millisecond ISO string"
    );
}
