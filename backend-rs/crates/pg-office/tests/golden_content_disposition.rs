//! Golden vectors for `Content-Disposition` (`content-disposition.json`).
//!
//! `pg-office` has no JSON dependency (and the change that added this consumer may not edit
//! `Cargo.toml`), so `tools/golden/consumer-fixtures.ts` renders the vector into the Rust table
//! included below. `tools/golden/check.ts` fails when the table drifts from the committed vector,
//! so the cases are still exactly the TypeScript output.

use pg_office::disposition::{content_disposition_with, DispositionKind};

include!("fixtures/content_disposition_cases.rs");

#[test]
fn the_vector_covers_every_shape() {
    assert_eq!(CONTENT_DISPOSITION_CASES.len(), 20);
}

#[test]
fn every_case_matches_the_typescript_helper() {
    for (id, kind, file_name, fallback, expected) in CONTENT_DISPOSITION_CASES {
        let kind = match *kind {
            "attachment" => DispositionKind::Attachment,
            "inline" => DispositionKind::Inline,
            other => panic!("{id}: unknown disposition kind {other}"),
        };
        let actual = content_disposition_with(kind, *file_name, fallback);
        assert_eq!(actual, *expected, "{id}");
    }
}
