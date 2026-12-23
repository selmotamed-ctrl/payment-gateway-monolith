# Signed Rust releases (`pgctl`)

D6-T04 adds a tag-only GitHub Actions pipeline that turns a tagged commit into a signed `pgctl`
release bundle. It is the CI counterpart of the local `pgctl release build|sign|verify` commands
(D1-T01) described in `backend-rs/README.md` and `project-design/parts/07-deploy/04-pipeline.md`.

The workflow is `.github/workflows/release.yml`. It does **not** run on pull requests: the normal
PR/push gates remain in `.github/workflows/ci.yml`. The release gates run once per tag on the
tagged commit.

## Trigger

| Trigger | Behaviour |
| :--- | :--- |
| Push of a tag matching `v*` | Build, verify and (by default) publish the GitHub release. |
| `workflow_dispatch` with `tag: v2026.11.30` | Re-run the pipeline for an existing tag. `publish: false` stops after the verified artefact is uploaded and skips the GitHub release. |

The tag must already exist on the remote. It is never moved by the workflow: a new commit needs a
new tag. Re-running a tag after a successful publish fails closed because the GitHub release already
exists; delete the release (`gh release delete <tag> --yes`) before re-running.

## Jobs

| Job | What it does |
| :--- | :--- |
| `prepare` | Checks out the tag, validates `^v[0-9A-Za-z]([0-9A-Za-z._-]*[0-9A-Za-z])?$` (starts with `v`, ends with a letter or digit, only `[A-Za-z0-9._-]`), and derives `version` (tag without `v`), `commit` (`git rev-parse --short=12`), `epoch` (tagged commit time, used as `SOURCE_DATE_EPOCH`), `release_id` (`<version>-<commit>`), `prerelease` and `publish`. |
| `gates` | Re-runs the deterministic gates on the tagged commit: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, pinned `cargo deny check`, `cargo nextest run --workspace --no-fail-fast` and `cargo test --workspace --doc` against PostgreSQL 18 + Redis, then the codegen / route-inventory / golden / seed-snapshot / report-transcript `--check` gates (no migration-comparison gates remain after the R8 cleanup). |
| `build` | `cargo build --release --workspace --locked`, then `pgctl release build` (deterministic `.tar.zst` + `manifest.json` + embedded `sbom.json` + `<archive>.sha256`), the dependency-inventory SBOM, `SHA256SUMS`, and minisign signatures for the archive and `SHA256SUMS`. The workflow fails closed in `prepare` when `MINISIGN_SECRET_KEY` is absent. |
| `verify` | Downloads the built bundle, materializes the public key, builds a **trusted** `pgctl` from the tagged commit, and runs `scripts/release/verify.sh` (checksums, archive contents, manifest equality, archive signature, `SHA256SUMS` signature). Uploads the verified bundle. |
| `publish` | Downloads the verified bundle and creates the GitHub release with `gh release create`, unless the manual dispatch set `publish: false`. |

`prepare`, `gates`, `build` and `verify` have `contents: read` and `actions: read`; only `publish`
has `contents: write` (needed to create the release). The only non-`actions/*` action is
`dtolnay/rust-toolchain`, the same toolchain action already used by CI. Bun, `cargo-nextest` and
`cargo-deny` are installed by pinned shell steps (`BUN_VERSION`, `CARGO_NEXTEST_VERSION`,
`CARGO_DENY_VERSION` at the top of the workflow). The Rust channel is read from
`backend-rs/rust-toolchain.toml`, so the workflow follows the workspace toolchain.

## Required secrets and variables

| Name | Kind | Required | Purpose |
| :--- | :--- | :--- | :--- |
| `MINISIGN_SECRET_KEY` | Secret | Yes | Base64 of the minisign secret key file (`minisign.key`). The `prepare` job refuses to continue without it. |
| `MINISIGN_PASSWORD` | Secret | Only for an encrypted key | Password for the secret key. An unencrypted key may leave it unset. |
| `MINISIGN_PUBLIC_KEY` | Secret **or** repository variable | Yes | The `minisign.pub` contents, as base64 or as the raw file text. Used by the `verify` job; `prepare` refuses to continue without it. |
| `GITHUB_TOKEN` | Automatic | Yes | Used by `gh release create`; its `contents: write` permission comes from the `publish` job. |

The secret value is decoded into `$RUNNER_TEMP/minisign.key` with mode `0600`, never printed, and
removed after signing. The public key is not sensitive, but storing it as a secret or variable keeps
it out of the repository history; either works.

Protect `v*` tags with a repository ruleset: a tag push runs this workflow with the signing secret,
so only trusted maintainers should be able to create release tags.

## Artefact names

Given tag `v2026.11.30` on commit `abc1234def56` (`release_id = 2026.11.30-abc1234def56`):

| File | Description |
| :--- | :--- |
| `pg-release-<release_id>.tar.zst` | Deterministic archive: `bin/core-rs`, `bin/admin-edge`, `bin/merchant-edge`, `bin/checkout-edge`, `bin/fake-rails-rs`, `bin/backup-daemon-rs`, `bin/object-storage-daemon-rs`, `bin/wal-fetch`, `manifest.json`, `sbom.json`. `pgctl` is the control-plane CLI and is built on the operator host, not shipped in the service release. |
| `pg-release-<release_id>.tar.zst.sha256` | Single-line SHA-256 sidecar written by `pgctl release build` (consumed by `pgctl deploy`). |
| `pg-release-<release_id>.tar.zst.minisig` | minisign signature of the archive. |
| `manifest.json` | Version, commit, target, schema bounds, and SHA-256/size/mode of every file in the archive. The current workspace schema is **v53** (`pg_db::REQUIRED_SCHEMA_VERSION`); a deploy refuses a database outside `[schema_min, schema_max]`. |
| `sbom-<release_id>.inventory.json` | Deterministic dependency inventory from `cargo metadata --locked`: every package, version, checksum, licence, source, `Cargo.lock` SHA-256 and workspace members. |
| `SHA256SUMS` | SHA-256 of the archive, its `.sha256`, `manifest.json` and the inventory. |
| `SHA256SUMS.minisig` | minisign signature of `SHA256SUMS`. |

The archive name is exactly `pg-release-${version}-${commit}.tar.zst`, matching
`project-design/parts/07-deploy/04-pipeline.md`. The archive's embedded `sbom.json` is the
SPDX-lite binary list; the external inventory is the dependency-graph SBOM.

### Why not CycloneDX?

The design pins `cargo-cyclonedx 0.5.10`. That tool emits one BOM per crate next to every
`Cargo.toml`, not one aggregate workspace document. The pipeline therefore always produces the
deterministic inventory above. To add CycloneDX locally with the pinned tool:

```bash
cargo install cargo-cyclonedx --version 0.5.10 --locked
(cd backend-rs && cargo cyclonedx --format json --spec-version 1.5)
```

## Key generation

Generate the key on an offline/operator workstation (not on a runner):

```bash
mkdir -p ~/.config/pg-release
minisign -G -p ~/.config/pg-release/minisign.pub -s ~/.config/pg-release/minisign.key

# Base64 for the secret store (GNU base64; macOS: base64 | tr -d '\n')
base64 -w0 ~/.config/pg-release/minisign.key > ~/.config/pg-release/minisign.key.b64

# Store the secrets in the repository
gh secret set MINISIGN_SECRET_KEY < ~/.config/pg-release/minisign.key.b64
gh secret set MINISIGN_PASSWORD          # only when the key is encrypted
gh secret set MINISIGN_PUBLIC_KEY < ~/.config/pg-release/minisign.pub
# or, as a single-line repository variable:
# base64 -w0 ~/.config/pg-release/minisign.pub | gh variable set MINISIGN_PUBLIC_KEY
```

Keep `minisign.key` offline and backed up. The public key is the trust anchor operators pin on
hosts; distribute it out of band (for example, commit a copy to the private operations repository or
copy it to `/opt/pg/minisign.pub` on each host). Never commit the secret key.

## Verify a release on a host

Build a trusted `pgctl` from the release tag, then verify before unpacking or switching anything:

```bash
git checkout v2026.11.30
(cd backend-rs && cargo build --release -p pgctl --locked)

gh release download v2026.11.30 --pattern '*' --dir pg-release
scripts/release/verify.sh \
  --dist pg-release \
  --public-key /etc/pg/minisign.pub \
  --pgctl backend-rs/target/release/pgctl
```

The script checks `SHA256SUMS`, the `<archive>.sha256` sidecar, the archive name against
`manifest.json`, the eight deployable binaries plus `manifest.json`/`sbom.json` inside the archive, equality of
the inner and outer manifest, and the archive and `SHA256SUMS` minisign signatures. It never reads a
secret.

Manual minisign-only verification, if a trusted `pgctl` is not available yet:

```bash
minisign -Vm pg-release/pg-release-2026.11.30-<commit>.tar.zst \
  -p /etc/pg/minisign.pub
```

(Equivalent to the crate's prehashed verification; `pgctl release verify` is the supported path.)

## Operator flow for a release

1. Land the release commit on the release branch; CI (`ci.yml`) must be green.
2. Create and push a tag: `git tag -a v2026.11.30 -m "PG release 2026.11.30" && git push origin v2026.11.30`.
3. Watch the `Release` workflow. `gates` and `build` must pass; `verify` must pass; `publish`
   creates the GitHub release with the files above.
4. On each host, download the release, run `scripts/release/verify.sh`, unpack to
   `/opt/pg/releases/<release_id>/`, and only then switch `/opt/pg/current` and restart the services
   (the deployed release is switched by `pgctl deploy --config pgctl.toml --archive <archive> --execute`
   on the target host; this workflow builds and signs it).
5. For an existing tag (for example after fixing workflow-only infrastructure), use
   **Actions → Release → Run workflow**, enter the tag, and leave `publish` on. To build and verify
   without publishing, set `publish: false`.

## Rotation and revocation

minisign has no CRL. Rotation is a trust-anchor rollover:

1. Generate a new key pair with `minisign -G` and store the new `MINISIGN_SECRET_KEY`,
   `MINISIGN_PASSWORD` (if used) and `MINISIGN_PUBLIC_KEY` as above.
2. Keep the old public key available for verifying releases published before the rotation, and
   distribute the new public key to every host (and to the operators who verify manually) **before**
   the first release signed with it. Record the key IDs and the rotation date.
3. Publish a new tag; do not re-sign old archives in place. If the old key may have leaked, treat all
   releases signed with it as untrusted and rebuild/retag them with the new key.
4. Delete the old secret from GitHub after the overlap window. GitHub keeps old workflow runs, but
   not the secret values; rotation is still required if a key is compromised.

The workflow fails closed: if `MINISIGN_SECRET_KEY` or the public key is missing, the `prepare` job
stops before any binary is built or uploaded.

## Re-running and troubleshooting

| Symptom | Cause / action |
| :--- | :--- |
| `MINISIGN_SECRET_KEY is not configured` | Add the repository secret (see above); the pipeline will not build an unsigned release. |
| `tag '<x>' does not exist in this checkout` | The manual dispatch input is not a tag, or the tag was not fetched. Push the tag and retry. |
| `a GitHub release for <tag> already exists` | The tag was already published. Do not move the tag; delete the release only when you intentionally want to rebuild the same tag, or create a new tag. |
| `the decoded value is not a minisign ... key` | The secret is neither the raw key file nor base64 of it. Re-create it with `base64 -w0 minisign.key`. |
| `archive is missing bin/<name>` | The release build did not produce all eight deployable binaries. Check `cargo build --release --workspace --locked`. |
| `archive name ... does not match the manifest` | `manifest.json` and the archive come from different builds; download the complete asset set again. |

## Not covered

- No Windows/macOS binaries: the release target is `x86_64-unknown-linux-gnu`, the deployment target.
- No binary reproducibility guarantee across machines: the archive layout, file order and mtime are
  deterministic (`SOURCE_DATE_EPOCH` = tagged commit time), but Rust binaries depend on the pinned
  toolchain and build environment.
- No container image, OS package, notarisation or SLSA provenance: the signed tar.zst is the
  artefact.
- Rendered configuration (`rendered/plan.json`, route table, workers, systemd units) is only included
  when `pgctl release build` receives a `pgctl.toml`. The workflow does not ship deployment config;
  it is rendered per environment by the deploy engine.
- The two live-lab tests remain opt-in and are skipped by `cargo nextest` unless their credentials
  are present; see the backup-daemon and testing parts (`project-design/parts/07-deploy/06-backup-daemon.md`, `project-design/parts/08-testing/01-suite-catalog.md`).
