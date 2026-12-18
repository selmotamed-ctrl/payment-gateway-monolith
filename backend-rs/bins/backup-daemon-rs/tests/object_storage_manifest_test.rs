//! Port of `deploy/backup-daemon/test/objectStorageManifest.test.ts` — plane-scoped (D-27).

mod common;

use std::sync::Arc;

use backup_daemon::artifacts::{ArtifactRepository, MemoryArtifactStore, StoreKind};
use backup_daemon::object_storage::{
    build_object_storage_manifest, compare_object_storage_manifest, load_manifest_for_plane,
    object_storage_manifest_key, sign_object_storage_manifest, verify_manifest_parity,
    ManifestObject,
};
use chrono::{DateTime, Utc};

fn object(id: &str, key: &str, hash: &str) -> ManifestObject {
    ManifestObject {
        id: id.to_owned(),
        execution_plane: "LIVE".to_owned(),
        bucket: "HOT".to_owned(),
        storage_key: key.to_owned(),
        sha256_hex: hash.to_owned(),
        byte_size: "10".to_owned(),
        chunk_size: 0,
        chunk_count: 0,
        kek_key_version: 1,
        wrapped_dek_hex: String::new(),
        dek_nonce_hex: String::new(),
        stream_nonce_prefix_hex: String::new(),
    }
}

const TEST_MASTER: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn manifest(objects: &[ManifestObject]) -> backup_daemon::object_storage::ObjectStorageManifest {
    let now = DateTime::parse_from_rfc3339("2026-11-06T00:00:00Z")
        .expect("date")
        .with_timezone(&Utc);
    let mut manifest = build_object_storage_manifest(objects, "LIVE", now);
    sign_object_storage_manifest(TEST_MASTER, &mut manifest).expect("sign");
    manifest
}

#[test]
fn matches_the_restored_active_set_exactly() {
    let objects = vec![object("a", "k/a", "h1"), object("b", "k/b", "h2")];
    let manifest = manifest(&objects);
    assert_eq!(manifest.count, 2);
    assert_eq!(manifest.execution_plane, "LIVE");
    let (ok, detail) = compare_object_storage_manifest(&manifest, &objects);
    assert!(ok);
    assert!(detail.contains("matches 2 restored ACTIVE object(s)"));
}

#[test]
fn detects_a_row_missing_from_the_restored_database_or_the_backup() {
    let objects = vec![object("a", "k/a", "h1"), object("b", "k/b", "h2")];
    let manifest = manifest(&objects);
    let mut missing = objects.clone();
    missing.pop();
    let (ok, detail) = compare_object_storage_manifest(&manifest, &missing);
    assert!(!ok);
    assert!(detail.contains("missing=1"));
    let extra = {
        let mut rows = objects.clone();
        rows.push(object("c", "k/c", "h3"));
        rows
    };
    let (ok, detail) = compare_object_storage_manifest(&manifest, &extra);
    assert!(!ok);
    assert!(detail.contains("extra=1"));
}

#[test]
fn detects_a_changed_storage_key_or_hash() {
    let objects = vec![object("a", "k/a", "h1")];
    let manifest = manifest(&objects);
    let mut changed = objects;
    changed[0].storage_key = "k/moved".to_owned();
    let (ok, detail) = compare_object_storage_manifest(&manifest, &changed);
    assert!(!ok);
    assert!(detail.contains("changed=1"));
}

#[test]
fn rejects_cross_plane_rows_in_a_manifest_or_restored_set() {
    let objects = vec![object("a", "k/a", "h1")];
    let manifest = manifest(&objects);
    let mut cross_plane_rows = objects.clone();
    cross_plane_rows[0].execution_plane = "SANDBOX".to_owned();
    let (ok, detail) = compare_object_storage_manifest(&manifest, &cross_plane_rows);
    assert!(!ok);
    assert!(detail.contains("belongs to plane 'SANDBOX'"), "{detail}");

    let mut wrong_object = objects.clone();
    wrong_object[0].execution_plane = "SANDBOX".to_owned();
    let wrong_manifest = build_object_storage_manifest(
        &wrong_object,
        "LIVE",
        DateTime::parse_from_rfc3339("2026-11-06T00:00:00Z")
            .expect("date")
            .with_timezone(&Utc),
    );
    let (ok, detail) = compare_object_storage_manifest(&wrong_manifest, &objects);
    assert!(!ok);
    assert!(detail.contains("belongs to plane 'SANDBOX'"), "{detail}");
}

#[tokio::test]
async fn the_recorded_manifest_is_read_from_the_backup_repository_per_plane() {
    let store = Arc::new(MemoryArtifactStore::new(
        "primary-s3",
        "Primary S3 Bucket",
        StoreKind::S3,
    ));
    let repository = Arc::new(ArtifactRepository::new(vec![store.clone()]));
    assert!(load_manifest_for_plane(&repository, "LIVE")
        .await
        .expect("load")
        .is_none());
    assert!(load_manifest_for_plane(&repository, "SANDBOX")
        .await
        .expect("load")
        .is_none());

    let objects = vec![object("a", "k/a", "h1")];
    store.put_object(
        &object_storage_manifest_key("LIVE"),
        serde_json::to_vec(&manifest(&objects)).expect("json"),
    );
    let recorded = load_manifest_for_plane(&repository, "LIVE")
        .await
        .expect("load")
        .expect("manifest");
    assert_eq!(recorded.objects, objects);
    // The LIVE manifest key does not answer for SANDBOX.
    assert!(load_manifest_for_plane(&repository, "SANDBOX")
        .await
        .expect("load sandbox")
        .is_none());

    let (ok, detail) = verify_manifest_parity(&repository, "LIVE", &objects, TEST_MASTER)
        .await
        .expect("parity")
        .expect("manifest");
    assert!(ok, "{detail}");
    let (ok, _) = verify_manifest_parity(&repository, "LIVE", &[], TEST_MASTER)
        .await
        .expect("parity")
        .expect("manifest");
    assert!(!ok);

    // A LIVE key holding a SANDBOX-stamped manifest is rejected.
    let mut wrong = manifest(&objects);
    wrong.execution_plane = "SANDBOX".to_owned();
    store.put_object(
        &object_storage_manifest_key("LIVE"),
        serde_json::to_vec(&wrong).expect("json"),
    );
    let error = load_manifest_for_plane(&repository, "LIVE")
        .await
        .expect_err("cross-plane manifest");
    assert!(error.contains("PLANE_MISMATCH"), "{error}");
}
