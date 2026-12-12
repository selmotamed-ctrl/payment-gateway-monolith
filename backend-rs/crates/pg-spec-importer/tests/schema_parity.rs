//! Zod-issue parity: every path/message of the generated corpus must match the Rust decoder.
//!
//! `tests/fixtures/schema-issues.json` is produced by the TypeScript generator from
//! `IntegrationSpecSchema.safeParse` (zod 4.6.7), one entry per mutated spec.

use pg_spec_importer::decode_integration_spec;
use serde_json::Value;

struct Case {
    name: String,
    success: bool,
    issues: Vec<(String, String)>,
    input: Value,
}

fn cases() -> Vec<Case> {
    // The corpus file only carries the issues; the mutated inputs live beside it in the
    // generator. Rebuild the same mutations by embedding the fixture's `input` field.
    let raw: Value = serde_json::from_str(include_str!("fixtures/schema-issues.json"))
        .expect("schema issue corpus");
    raw.as_array()
        .expect("an array")
        .iter()
        .map(|entry| Case {
            name: entry["name"].as_str().unwrap_or_default().to_owned(),
            success: entry["success"].as_bool().unwrap_or(false),
            issues: entry["issues"]
                .as_array()
                .map(|issues| {
                    issues
                        .iter()
                        .map(|issue| {
                            let path = issue["path"]
                                .as_array()
                                .map(|segments| {
                                    let mut out = String::new();
                                    for segment in segments {
                                        match segment {
                                            Value::Number(number) => {
                                                out.push('[');
                                                out.push_str(&number.to_string());
                                                out.push(']');
                                            }
                                            Value::String(key) => {
                                                if !out.is_empty() {
                                                    out.push('.');
                                                }
                                                out.push_str(key);
                                            }
                                            _ => {}
                                        }
                                    }
                                    out
                                })
                                .unwrap_or_default();
                            (
                                path,
                                issue["message"].as_str().unwrap_or_default().to_owned(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            input: entry["input"].clone(),
        })
        .collect()
}

#[test]
fn the_corpus_is_present() {
    assert!(
        cases().len() >= 50,
        "the schema corpus must cover the vocabulary"
    );
}

#[test]
fn every_zod_issue_matches_the_rust_decoder() {
    let mut failures = Vec::new();
    for case in cases() {
        let decoded = decode_integration_spec(&case.input);
        match (case.success, decoded) {
            (true, Ok(_)) => {}
            (true, Err(issues)) => {
                failures.push(format!("{}: expected success, got {:?}", case.name, issues))
            }
            (false, Ok(_)) => failures.push(format!("{}: expected issues, decoded", case.name)),
            (false, Err(issues)) => {
                let actual: Vec<(String, String)> = issues
                    .iter()
                    .map(|issue| (issue.path.clone(), issue.message.clone()))
                    .collect();
                if actual != case.issues {
                    failures.push(format!(
                        "{}:\n  rust: {:?}\n  zod:  {:?}",
                        case.name, actual, case.issues
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} schema cases drifted:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
