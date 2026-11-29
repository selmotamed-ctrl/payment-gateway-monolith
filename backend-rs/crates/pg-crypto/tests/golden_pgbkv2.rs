//! Golden vectors for the PGBKv2 key hierarchy and manifest HMAC (`pgbkv2.json`).
//!
//! Generated from `deploy/backup-daemon/src/cryptoEnvelope.ts`. The manifest/signature functions
//! themselves live in the `backup-daemon-rs` binary; this crate asserts the shared HKDF/HMAC
//! contract the binary implements.

use pg_crypto::{encode_output, hkdf_sha256, hmac_sha256, OutputEncoding};
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/pgbkv2.json"
));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    envelope_magic: String,
    envelope_version: u8,
    header_bytes: usize,
    salt_bytes: usize,
    iv_bytes: usize,
    tag_bytes: usize,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    kind: String,
    #[serde(default)]
    master_key_hex: String,
    #[serde(default)]
    payload_salt_hex: String,
    #[serde(default)]
    payload_target: String,
    #[serde(default)]
    payload_id: String,
    #[serde(default)]
    manifest_key_hex: String,
    #[serde(default)]
    payload_key_hex: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    manifest_payload: String,
    #[serde(default)]
    signature: String,
}

fn hex(value: &[u8]) -> String {
    encode_output(value, OutputEncoding::HexLower)
}

#[test]
fn the_envelope_constants_match_the_typescript_source() {
    let file: File = serde_json::from_str(VECTOR).expect("pgbkv2 vectors");
    assert_eq!(file.envelope_magic, "PGBKv2");
    assert_eq!(file.envelope_version, 2);
    assert_eq!(file.header_bytes, 6 + 1 + file.salt_bytes + file.iv_bytes);
    assert_eq!(file.salt_bytes, 16);
    assert_eq!(file.iv_bytes, 12);
    assert_eq!(file.tag_bytes, 16);
}

#[test]
fn the_key_hierarchy_and_manifest_hmac_match_the_typescript_envelope() {
    let file: File = serde_json::from_str(VECTOR).expect("pgbkv2 vectors");
    let keys = file
        .cases
        .iter()
        .find(|case| case.kind == "keys")
        .expect("keys case");
    let master = pg_crypto::decode_hex_strict(&keys.master_key_hex).expect("master key");
    let manifest_key = hkdf_sha256(
        &master,
        b"pg-backup-v2-catalog",
        b"manifest-hmac-sha256",
        32,
    )
    .expect("manifest key");
    assert_eq!(hex(&manifest_key), keys.manifest_key_hex);

    let salt = pg_crypto::decode_hex_strict(&keys.payload_salt_hex).expect("salt");
    let info = format!(
        "pg-backup-v2:payload:{}:{}",
        keys.payload_target, keys.payload_id
    );
    let payload_key = hkdf_sha256(&master, &salt, info.as_bytes(), 32).expect("payload key");
    assert_eq!(hex(&payload_key), keys.payload_key_hex);

    let text = file
        .cases
        .iter()
        .find(|case| case.kind == "signText")
        .expect("signText case");
    assert_eq!(
        hex(&hmac_sha256(&manifest_key, text.text.as_bytes())),
        text.signature
    );

    let manifest = file
        .cases
        .iter()
        .find(|case| case.kind == "manifest")
        .expect("manifest case");
    assert_eq!(
        hex(&hmac_sha256(
            &manifest_key,
            manifest.manifest_payload.as_bytes()
        )),
        manifest.signature
    );
}
