//! Golden vectors for the list-query cursor codec (`cursor.json`).
//!
//! Generated from `core-back/lib/listQuery.ts` `encodeListCursor`/`decodeListCursor`.

use pg_db::list_query::{
    decode_cursor, encode_cursor, CursorValue, KeysetField, KeysetPlan, SortDirection,
};
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/cursor.json"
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
    #[serde(default)]
    fields: Vec<Field>,
    #[serde(default)]
    values: Vec<TaggedValue>,
    #[serde(default)]
    token: String,
    #[serde(default)]
    cursor_applied: Option<bool>,
}

#[derive(Deserialize)]
struct Field {
    path: String,
    direction: String,
}

#[derive(Deserialize)]
struct TaggedValue {
    #[serde(rename = "type")]
    kind: String,
    value: serde_json::Value,
}

fn plan(fields: &[Field]) -> KeysetPlan {
    KeysetPlan {
        fields: fields
            .iter()
            .map(|field| KeysetField {
                path: field.path.clone(),
                direction: match field.direction.as_str() {
                    "asc" => SortDirection::Asc,
                    "desc" => SortDirection::Desc,
                    other => panic!("unexpected direction {other}"),
                },
            })
            .collect(),
    }
}

fn cursor_value(value: &TaggedValue) -> CursorValue {
    match value.kind.as_str() {
        "text" => CursorValue::Text(value.value.as_str().expect("text").to_owned()),
        "number" => CursorValue::Number(value.value.as_f64().expect("number")),
        "bool" => CursorValue::Bool(value.value.as_bool().expect("bool")),
        "date" => CursorValue::Date(value.value.as_str().expect("date ISO").to_owned()),
        "numeric" => CursorValue::Numeric(value.value.as_str().expect("numeric").to_owned()),
        other => panic!("unexpected cursor value type {other}"),
    }
}

#[test]
fn encode_and_decode_match_the_typescript_codec() {
    let file: File = serde_json::from_str(VECTOR).expect("cursor vectors");
    let decoded_cases = file
        .cases
        .iter()
        .filter(|case| case.kind == "encode")
        .count();
    assert_eq!(decoded_cases, 7);
    for case in &file.cases {
        if case.kind != "encode" {
            continue;
        }
        let plan = plan(&case.fields);
        let values: Vec<CursorValue> = case.values.iter().map(cursor_value).collect();
        let encoded =
            encode_cursor(&plan, &values).unwrap_or_else(|| panic!("{}: no token", case.id));
        assert_eq!(encoded, case.token, "{}", case.id);
        let decoded =
            decode_cursor(&plan, &encoded).unwrap_or_else(|| panic!("{}: no decode", case.id));
        assert_eq!(decoded, values, "{}", case.id);
    }
}

#[test]
fn invalid_tokens_are_rejected_like_the_typescript_decoder() {
    let file: File = serde_json::from_str(VECTOR).expect("cursor vectors");
    let mut rejected = 0;
    for case in &file.cases {
        if case.kind != "query" {
            continue;
        }
        let plan = plan(&[
            Field {
                path: "createdAt".to_owned(),
                direction: "desc".to_owned(),
            },
            Field {
                path: "id".to_owned(),
                direction: "desc".to_owned(),
            },
        ]);
        let decoded = decode_cursor(&plan, &case.token);
        if case.cursor_applied == Some(false) {
            assert!(decoded.is_none(), "{} should be rejected", case.id);
            rejected += 1;
        } else {
            assert!(decoded.is_some(), "{} should decode", case.id);
        }
    }
    assert_eq!(rejected, 7);
}
