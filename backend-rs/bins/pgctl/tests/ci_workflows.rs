//! Rust CI & release workflow assertions (ported from `deploy/test/ci-workflows.test.ts`).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("repo root")
}

fn read(rel: &str) -> String {
    let path = repo_root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn ci_workflow_runs_rust_design_and_frontend_gates() {
    let ci = read(".github/workflows/ci.yml");
    for required in [
        "bun scripts/project-design/build.ts --check",
        "bun scripts/project-design/check.ts",
        "image: postgres:18",
        "55432:5432",
        "image: redis:7",
        "56379:6379",
        "cargo fmt --all --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo deny check",
        "sha256sum -c tests/golden-vectors/MANIFEST.sha256",
        "cargo run -p core-rs -- migrate lint",
        "cargo run -p core-rs -- routes check",
        "cargo run -p core-rs -- migrate deploy",
        "cargo run -p core-rs -- schema check-sql-objects --strict",
        "cargo run -p core-rs -- schema snapshot --check",
        "cargo run -p core-rs -- schema codegen --check",
        "cargo nextest run --workspace --no-fail-fast",
        "cargo test --workspace --doc",
        "REQUIRE_DB_TESTS",
        "admin-front",
        "merchant-front",
        "checkout-front",
        "fake-rails-front",
    ] {
        assert!(ci.contains(required), "ci.yml missing `{required}`");
    }
    for retired in [
        "core-back:",
        "tools/codegen/gen.ts",
        "tools/route-inventory/index.ts",
        "tools/golden/check.ts",
    ] {
        assert!(
            !ci.contains(retired),
            "ci.yml still references retired `{retired}`"
        );
    }
}

#[test]
fn ci_triggers_on_master() {
    let ci = read(".github/workflows/ci.yml");
    assert!(
        ci.contains("branches: [master"),
        "ci.yml should trigger on master"
    );
}

#[test]
fn release_workflow_uses_rust_native_gates_only() {
    let rel = read(".github/workflows/release.yml");
    for required in [
        "cargo fmt --all --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo deny check",
        "sha256sum -c tests/golden-vectors/MANIFEST.sha256",
        "cargo run -p core-rs -- schema check-sql-objects --strict",
        "cargo run -p core-rs -- schema snapshot --check",
        "cargo run -p core-rs -- schema codegen --check",
    ] {
        assert!(rel.contains(required), "release.yml missing `{required}`");
    }
    for retired in [
        "core-back dependencies",
        "tools/codegen/gen.ts",
        "tools/route-inventory/index.ts",
        "tools/golden/check.ts",
        "tools/seed-snapshot/gen.ts",
        "tools/report-transcripts/gen.ts",
        "tools/parity/parity-md.ts",
    ] {
        assert!(
            !rel.contains(retired),
            "release.yml still references retired `{retired}`"
        );
    }
}

#[test]
fn companion_workflow_scopes_signing_secrets_to_default_branch() {
    let companion = read(".github/workflows/companion.yml");
    for secret in ["ANDROID_KEYSTORE_BASE64", "COMPANION_CONTENT_SIGNING_KEY"] {
        let needle = format!(
            "{secret}: ${{{{ github.ref_name == github.event.repository.default_branch && secrets.{secret} || '' }}}}"
        );
        assert!(
            companion.contains(&needle),
            "companion.yml missing scoped secret `{secret}`"
        );
    }
    assert!(companion.contains("if: env.ANDROID_KEYSTORE_BASE64 != ''"));
}
