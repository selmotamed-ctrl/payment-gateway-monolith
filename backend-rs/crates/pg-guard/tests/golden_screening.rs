//! Golden vectors for Arabic name normalisation and similarity (`screening.json`).
//!
//! Generated from `core-back/engine/guards/ScreeningProvider.ts`.

use pg_guard::screening::{
    arabic_digits_to_ascii, name_similarity, normalize_arabic_name, normalize_arabic_text,
    normalize_identifier, tokenize_name,
};
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/screening.json"
));

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    kind: String,
    #[serde(default)]
    input: String,
    #[serde(default)]
    normalized_text: String,
    #[serde(default)]
    normalized_name: String,
    #[serde(default)]
    tokens: Vec<String>,
    #[serde(default)]
    identifier: String,
    #[serde(default)]
    ascii_digits: String,
    #[serde(default)]
    left: String,
    #[serde(default)]
    right: String,
    #[serde(default)]
    similarity: u8,
}

#[test]
fn normalisation_matches_the_typescript_helpers() {
    let file: File = serde_json::from_str(VECTOR).expect("screening vectors");
    let mut normalised = 0;
    for case in &file.cases {
        if case.kind != "normalise" {
            continue;
        }
        assert_eq!(
            normalize_arabic_text(&case.input),
            case.normalized_text,
            "{}",
            case.id
        );
        assert_eq!(
            normalize_arabic_name(&case.input),
            case.normalized_name,
            "{}",
            case.id
        );
        assert_eq!(tokenize_name(&case.input), case.tokens, "{}", case.id);
        assert_eq!(
            normalize_identifier(&case.input),
            case.identifier,
            "{}",
            case.id
        );
        assert_eq!(
            arabic_digits_to_ascii(&case.input),
            case.ascii_digits,
            "{}",
            case.id
        );
        normalised += 1;
    }
    assert_eq!(normalised, 40);
}

#[test]
fn similarity_matches_the_typescript_matrix() {
    let file: File = serde_json::from_str(VECTOR).expect("screening vectors");
    let mut pairs = 0;
    for case in &file.cases {
        if case.kind != "similarity" {
            continue;
        }
        assert_eq!(
            name_similarity(&case.left, &case.right),
            case.similarity,
            "{}",
            case.id
        );
        pairs += 1;
    }
    assert_eq!(pairs, 820);
}
