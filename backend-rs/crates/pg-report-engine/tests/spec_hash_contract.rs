//! Contract tests for `pg_report_engine::spec_hash` and `pg_report_engine::sha256` against the
//! released canonical spec-hash vector and standard JSON serialisation semantics.

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::fmt::Write as _;

use pg_report_engine::sha256;
use pg_report_engine::spec_hash::{
    canonical_json, cmp_canonical_key, cmp_utf16, spec_hash, spec_hash_from_str,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn sha2_hex(input: &[u8]) -> String {
    let hash = Sha256::digest(input);
    let bytes: &[u8] = &hash;
    let mut out = String::with_capacity(64);
    for &byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[test]
fn golden_spec_hash_matches_released_vector() {
    let spec = json!({
        "spec_kind": "REPORT_DESCRIPTOR",
        "spec_version": "1.0",
        "report": {"code": "ops-daily", "audience_scope": "BACKOFFICE_INTERNAL"},
        "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}],
        "sections": [{"section_id": "kpis", "section_type": "KPI_GRID", "cards": [{"dataset_id": "daily", "value_field": "volume"}]}]
    });

    let expected_canonical = concat!(
        r#"{"datasets":[{"dataset_id":"daily","from_model":"paymentAttempt","#,
        r#""select":[{"alias":"volume","column":"total_charged_amount"}]}],"#,
        r#""report":{"audience_scope":"BACKOFFICE_INTERNAL","code":"ops-daily"},"#,
        r#""sections":[{"cards":[{"dataset_id":"daily","value_field":"volume"}],"#,
        r#""section_id":"kpis","section_type":"KPI_GRID"}],"#,
        r#""spec_kind":"REPORT_DESCRIPTOR","spec_version":"1.0"}"#,
    );
    let expected_hash = "7942fcd2c1e4f80df61cb7caaedb6801564eb05ab99be9d0ddbca49d284a4f3f";

    assert_eq!(canonical_json(&spec), expected_canonical);
    assert_eq!(sha2_hex(expected_canonical.as_bytes()), expected_hash);
    assert_eq!(spec_hash(&spec), expected_hash);
    assert_eq!(
        spec_hash_from_str(&spec.to_string()),
        Some(expected_hash.to_owned())
    );

    // Keys scrambled in PostgreSQL `jsonb` length-then-byte order must hash identically.
    let jsonb_ordered = json!({
        "report": {"code": "ops-daily", "audience_scope": "BACKOFFICE_INTERNAL"},
        "datasets": [{"select": [{"alias": "volume", "column": "total_charged_amount"}], "dataset_id": "daily", "from_model": "paymentAttempt"}],
        "sections": [{"cards": [{"dataset_id": "daily", "value_field": "volume"}], "section_id": "kpis", "section_type": "KPI_GRID"}],
        "spec_kind": "REPORT_DESCRIPTOR",
        "spec_version": "1.0"
    });
    assert_eq!(spec_hash(&jsonb_ordered), expected_hash);
}

#[test]
fn integer_keys_follow_ecma262_array_index_order_before_utf16_strings() {
    // ECMA-262 OrdinaryOwnPropertyKeys enumerates array-index keys (0..=2^32 - 2) numerically
    // first, even when `Object.keys(x).sort()` inserted `"10"` before `"2"` and `""` before `"0"`.
    let simple = json!({"b": 1, "10": 2, "2": 3, "a": 4, "0": 5});
    assert_eq!(
        canonical_json(&simple),
        r#"{"0":5,"2":3,"10":2,"a":4,"b":1}"#
    );
    assert_eq!(
        spec_hash(&simple),
        sha2_hex(br#"{"0":5,"2":3,"10":2,"a":4,"b":1}"#)
    );

    // Boundary checks around 2^32 - 2 (`4294967294`), leading zeros, negative numbers and empty key.
    let boundaries = json!({
        "a": 12,
        "4294967296": 9,
        "4294967295": 8,
        "4294967294": 7,
        "01": 4,
        "00": 5,
        "-1": 3,
        "!": 2,
        "": 1,
        "10": 10,
        "2": 11,
        "0": 6
    });
    let expected = concat!(
        r#"{"0":6,"2":11,"10":10,"4294967294":7,"#,
        r#""":1,"!":2,"-1":3,"00":5,"01":4,"4294967295":8,"4294967296":9,"a":12}"#
    );
    assert_eq!(canonical_json(&boundaries), expected);
    assert_eq!(spec_hash(&boundaries), sha2_hex(expected.as_bytes()));

    // Nested objects inside arrays keep array element order while sorting object keys recursively.
    let nested = json!([
        {"10": "ten", "2": "two", "b": 1, "a": 2},
        {"z": {"20": true, "3": false, "03": null}}
    ]);
    assert_eq!(
        canonical_json(&nested),
        r#"[{"2":"two","10":"ten","a":2,"b":1},{"z":{"3":false,"20":true,"03":null}}]"#
    );

    assert_eq!(cmp_canonical_key("2", "10"), Ordering::Less);
    assert_eq!(cmp_canonical_key("4294967294", ""), Ordering::Less);
    assert_eq!(cmp_canonical_key("4294967294", "01"), Ordering::Less);
    assert_eq!(
        cmp_canonical_key("4294967294", "4294967295"),
        Ordering::Less
    );
    assert_eq!(cmp_canonical_key("00", "01"), Ordering::Less);
    assert_eq!(cmp_canonical_key("\u{10000}", "\u{FFFD}"), Ordering::Less);
}

#[test]
fn unicode_escapes_and_utf16_key_sorting_match_json_stringify() {
    let payload = json!({
        "s": "\u{0000}\u{0007}\u{0008}\t\n\u{000b}\u{000c}\r\u{001b}\u{001f}\"\\/\u{007f}\u{2028}\u{2029}مرحبا😀"
    });
    let expected = format!(
        "{{\"s\":\"\\u0000\\u0007\\b\\t\\n\\u000b\\f\\r\\u001b\\u001f\\\"\\\\/{}\"}}",
        "\u{007f}\u{2028}\u{2029}مرحبا😀"
    );
    assert_eq!(canonical_json(&payload), expected);
    assert_eq!(spec_hash(&payload), sha2_hex(expected.as_bytes()));

    // UTF-16 code unit ordering places astral surrogate pairs (0xD800..=0xDBFF) between
    // U+D7FF and U+E000..=U+FFFF, unlike UTF-8 byte order.
    let unicode_keys = json!({
        "\u{FFFD}": 6,
        "\u{E000}": 5,
        "\u{10FFFF}": 4,
        "\u{1F600}": 3,
        "\u{10000}": 2,
        "\u{D7FF}": 1
    });
    assert_eq!(
        canonical_json(&unicode_keys),
        "{\"\u{D7FF}\":1,\"\u{10000}\":2,\"\u{1F600}\":3,\"\u{10FFFF}\":4,\"\u{E000}\":5,\"\u{FFFD}\":6}"
    );
    assert_eq!(cmp_utf16("\u{D7FF}", "\u{10000}"), Ordering::Less);
    assert_eq!(cmp_utf16("\u{10000}", "\u{1F600}"), Ordering::Less);
    assert_eq!(cmp_utf16("\u{1F600}", "\u{10FFFF}"), Ordering::Less);
    assert_eq!(cmp_utf16("\u{10FFFF}", "\u{E000}"), Ordering::Less);
    assert_eq!(cmp_utf16("\u{E000}", "\u{FFFD}"), Ordering::Less);

    // Control characters in object keys are also JSON-escaped.
    let control_key = json!({"\n\u{0000}\"": 1});
    assert_eq!(canonical_json(&control_key), r#"{"\n\u0000\"":1}"#);
}

#[test]
fn negative_zero_serializes_and_hashes_like_zero() {
    let from_macro = json!({"v": -0.0_f64});
    let from_str_int = serde_json::from_str::<Value>(r#"{"v": -0}"#).expect("valid json");
    let from_str_float = serde_json::from_str::<Value>(r#"{"v": -0.0}"#).expect("valid json");
    let pos_zero = json!({"v": 0});

    let expected_canonical = r#"{"v":0}"#;
    let expected_hash = sha2_hex(expected_canonical.as_bytes());

    for candidate in [&from_macro, &from_str_int, &from_str_float, &pos_zero] {
        assert_eq!(canonical_json(candidate), expected_canonical);
        assert_eq!(spec_hash(candidate), expected_hash);
    }
    assert_eq!(spec_hash_from_str(r#"{"v":-0}"#), Some(expected_hash));
}

#[test]
fn extreme_float_exponents_match_ecmascript_json_stringify() {
    let extremes = json!({
        "e20": 1e20_f64,
        "e21": 1e21_f64,
        "neg_e21": -1e21_f64,
        "e_neg6": 1e-6_f64,
        "e_neg7": 1e-7_f64,
        "just_under_e_neg6": 9.99999e-7_f64,
        "neg_e_neg7": -1e-7_f64,
        "ieee_sum": 0.1_f64 + 0.2_f64,
        "max_f64": f64::MAX,
        "min_subnormal": 5e-324_f64,
        "max_safe_int": 9_007_199_254_740_991_i64,
        "min_safe_int": -9_007_199_254_740_991_i64,
        "above_max_safe_int": 9_007_199_254_740_993_u64
    });

    let expected = concat!(
        r#"{"above_max_safe_int":9007199254740992,"#,
        r#""e20":100000000000000000000,"#,
        r#""e21":1e+21,"#,
        r#""e_neg6":0.000001,"#,
        r#""e_neg7":1e-7,"#,
        r#""ieee_sum":0.30000000000000004,"#,
        r#""just_under_e_neg6":9.99999e-7,"#,
        r#""max_f64":1.7976931348623157e+308,"#,
        r#""max_safe_int":9007199254740991,"#,
        r#""min_safe_int":-9007199254740991,"#,
        r#""min_subnormal":5e-324,"#,
        r#""neg_e21":-1e+21,"#,
        r#""neg_e_neg7":-1e-7}"#
    );

    assert_eq!(canonical_json(&extremes), expected);
    assert_eq!(spec_hash(&extremes), sha2_hex(expected.as_bytes()));

    // Round-tripping from raw JSON text produces the exact same canonical representation.
    let parsed = serde_json::from_str::<Value>(r#"{"a":1e21,"b":1e-7,"c":1e-6}"#).expect("json");
    assert_eq!(
        canonical_json(&parsed),
        r#"{"a":1e+21,"b":1e-7,"c":0.000001}"#
    );
}

#[test]
fn sha256_wrapper_matches_sha2_and_nist_vectors() {
    for (input, expected) in [
        (
            &b""[..],
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            &b"abc"[..],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            &b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"[..],
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
    ] {
        assert_eq!(sha256::digest_hex(input), expected);
        assert_eq!(sha2_hex(input), expected);
        let direct = Sha256::digest(input);
        assert_eq!(&sha256::digest(input)[..], &direct[..]);
    }
}
