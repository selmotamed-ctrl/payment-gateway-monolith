//! Golden vectors for the audit hash chain row formula (`audit-hash.json`).
//!
//! Generated from `core-back/lib/storageEngine/auditAndLogAdapters.ts`
//! (`stableJson`, `computeAuditRowHash`, `computeAuditRowHashFromText`).

use chrono::NaiveDateTime;
use pg_workers::compliance_workers::audit_chain_anchor::compute_audit_row_hash;
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/audit-hash.json"
));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    kind: String,
    // Only the `row` and `text` cases carry chain metadata; `stableJson` cases carry
    // `value`/`text` only, so the metadata is optional per case.
    /// Some generated files carry `null` for the first row instead of omitting it; the formula
    /// treats both as the empty previous hash.
    #[serde(default)]
    previous_hash: Option<String>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    actor_id: String,
    #[serde(default)]
    action: String,
    #[serde(default)]
    entity_type: String,
    #[serde(default)]
    entity_id: String,
    #[serde(default)]
    before_json_text: String,
    #[serde(default)]
    after_json_text: String,
    #[serde(default)]
    row_hash: String,
    #[serde(default)]
    row_hash_from_text: String,
}

fn created_at(raw: &str) -> NaiveDateTime {
    chrono::DateTime::parse_from_rfc3339(raw)
        .unwrap_or_else(|error| panic!("bad createdAt {raw}: {error}"))
        .naive_utc()
}

#[test]
fn audit_row_hashes_match_the_typescript_chain() {
    let file: File = serde_json::from_str(VECTOR).expect("audit hash vectors");
    let mut rows = 0;
    for case in &file.cases {
        if case.kind != "row" {
            continue;
        }
        let hash = compute_audit_row_hash(
            case.previous_hash.as_deref().unwrap_or_default(),
            &case.id,
            created_at(&case.created_at),
            &case.actor_id,
            &case.action,
            &case.entity_type,
            &case.entity_id,
            &case.before_json_text,
            &case.after_json_text,
        );
        assert_eq!(hash, case.row_hash, "{}", case.id);
        assert_eq!(hash, case.row_hash_from_text, "{} (text path)", case.id);
        rows += 1;
    }
    assert_eq!(rows, 7);
}

#[test]
fn postgres_jsonb_text_rows_match_the_text_variant() {
    let file: File = serde_json::from_str(VECTOR).expect("audit hash vectors");
    let mut text_rows = 0;
    for case in &file.cases {
        if case.kind != "text" {
            continue;
        }
        let hash = compute_audit_row_hash(
            case.previous_hash.as_deref().unwrap_or_default(),
            &case.id,
            created_at(&case.created_at),
            &case.actor_id,
            &case.action,
            &case.entity_type,
            &case.entity_id,
            &case.before_json_text,
            &case.after_json_text,
        );
        assert_eq!(hash, case.row_hash, "{}", case.id);
        text_rows += 1;
    }
    assert_eq!(text_rows, 4);
}
