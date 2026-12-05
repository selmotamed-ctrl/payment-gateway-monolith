#!/usr/bin/env bash
# Host-side verification of a pgctl release bundle (D6-T04).
#
# Checks, in order:
#   1. every file listed in SHA256SUMS matches (the archive, its .sha256, manifest.json, the SBOM);
#   2. manifest.json agrees with the archive name and the archive signature verifies against the
#      supplied public key;
#   3. the archive contains the eight deployable binaries, manifest.json and sbom.json, and the manifest is
#      byte-identical inside and outside the archive;
#   4. SHA256SUMS.minisig verifies too.
#
# This script never reads a secret. `pgctl` must be a trusted build (build it from the tag:
# `cd backend-rs && cargo build --release -p pgctl --locked`); do not verify an archive with the
# pgctl binary copied out of that same archive.
#
# Usage:
#   scripts/release/verify.sh --dist <dir> --public-key <minisign.pub> [--pgctl <path>] [--archive <path>]
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/release/verify.sh --dist <dir> --public-key <minisign.pub> [--pgctl <path>] [--archive <path>]

  --dist <dir>          Directory containing the release bundle (default: the archive's directory).
  --public-key <file>   minisign public key (minisign.pub) used to verify the signatures.
  --pgctl <path>        Trusted pgctl binary. Defaults to `pgctl` on PATH.
  --archive <path>      Archive to verify. Defaults to the single pg-release-*.tar.zst in --dist.
  -h, --help            Show this help.

Requires: bash, tar, zstd, and sha256sum or shasum.
EOF
}

die() {
  echo "error: $*" >&2
  exit 1
}

note() {
  echo "==> $*"
}

dist=""
public_key=""
pgctl=""
archive=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dist)
      [[ $# -ge 2 ]] || die "--dist needs a value"
      dist="$2"
      shift 2
      ;;
    --public-key)
      [[ $# -ge 2 ]] || die "--public-key needs a value"
      public_key="$2"
      shift 2
      ;;
    --pgctl)
      [[ $# -ge 2 ]] || die "--pgctl needs a value"
      pgctl="$2"
      shift 2
      ;;
    --archive)
      [[ $# -ge 2 ]] || die "--archive needs a value"
      archive="$2"
      shift 2
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      die "unknown argument: $1 (try --help)"
      ;;
  esac
done

command -v tar >/dev/null 2>&1 || die "tar is required"
command -v zstd >/dev/null 2>&1 || die "zstd is required (install zstd, for example: apt-get install zstd)"

[[ -n "${public_key}" ]] || die "--public-key is required"
[[ -f "${public_key}" ]] || die "public key not found: ${public_key}"
[[ -s "${public_key}" ]] || die "public key is empty: ${public_key}"
head -n 1 "${public_key}" | grep -q '^untrusted comment:' ||
  die "${public_key} does not look like a minisign public key"
public_key="$(cd "$(dirname "${public_key}")" && pwd)/$(basename "${public_key}")"

if [[ -z "${pgctl}" ]]; then
  pgctl="$(command -v pgctl || true)"
elif [[ "${pgctl}" != */* ]]; then
  pgctl="$(command -v "${pgctl}" || true)"
fi
[[ -n "${pgctl}" ]] || die "--pgctl is required (or put pgctl on PATH); build it from the release tag"
[[ -x "${pgctl}" ]] || die "pgctl is not executable: ${pgctl}"
pgctl="$(cd "$(dirname "${pgctl}")" && pwd)/$(basename "${pgctl}")"

# Resolve the archive relative to the caller's directory before changing into --dist.
if [[ -n "${archive}" ]]; then
  [[ -f "${archive}" ]] || die "archive not found: ${archive}"
  archive="$(cd "$(dirname "${archive}")" && pwd)/$(basename "${archive}")"
fi

if [[ -z "${dist}" ]]; then
  [[ -n "${archive}" ]] || die "--dist is required (or pass --archive)"
  dist="$(dirname "${archive}")"
fi
[[ -d "${dist}" ]] || die "release directory not found: ${dist}"
dist="$(cd "${dist}" && pwd)"

cd "${dist}"

[[ -f SHA256SUMS ]] || die "SHA256SUMS is missing from ${dist}"
note "checking SHA256SUMS"
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum -c SHA256SUMS
elif command -v shasum >/dev/null 2>&1; then
  shasum -a 256 -c SHA256SUMS
else
  die "sha256sum or shasum is required"
fi

if [[ -z "${archive}" ]]; then
  archives=()
  while IFS= read -r candidate; do
    archives+=("${candidate}")
  done < <(find "${dist}" -maxdepth 1 -type f -name 'pg-release-*.tar.zst' | LC_ALL=C sort)
  [[ "${#archives[@]}" -eq 1 ]] ||
    die "expected exactly one pg-release-*.tar.zst in ${dist}; pass --archive when the directory holds several"
  archive="${archives[0]}"
fi
[[ -f "${archive}" ]] || die "archive not found: ${archive}"

[[ -f manifest.json ]] || die "manifest.json is missing from ${dist}"

json_string() {
  local key="$1"
  grep -o "\"${key}\"[[:space:]]*:[[:space:]]*\"[^\"]*\"" manifest.json |
    head -n 1 |
    sed 's/.*"\([^"]*\)"$/\1/'
}

# Same rule as pgctl's util::sanitize_component: keep [A-Za-z0-9._-], replace the rest with '-',
# trim leading/trailing dashes. It keeps the check correct for archives built locally with a version
# that contains a character the release workflow rejects (for example '+').
sanitize_component() {
  printf '%s' "$1" | sed 's/[^A-Za-z0-9._-]/-/g; s/^-*//; s/-*$//'
}

version="$(json_string version)"
commit="$(json_string commit)"
[[ -n "${version}" ]] || die "manifest.json has no version"
[[ -n "${commit}" ]] || die "manifest.json has no commit"

expected="pg-release-$(sanitize_component "${version}")-$(sanitize_component "${commit}").tar.zst"
actual="$(basename "${archive}")"
[[ "${actual}" == "${expected}" ]] ||
  die "archive name ${actual} does not match the manifest (${expected})"
note "release ${version}-${commit}"

if [[ -f "${archive}.sha256" ]]; then
  note "checking ${actual}.sha256"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum -c "${actual}.sha256"
  else
    shasum -a 256 -c "${actual}.sha256"
  fi
else
  note "warning: ${actual}.sha256 is absent (pgctl deploy expects it next to the archive)"
fi

note "verifying the archive signature with pgctl"
"${pgctl}" release verify --file "${archive}" --public-key "${public_key}"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/pg-release-verify.XXXXXX")"
trap 'rm -rf "${tmp}"' EXIT

note "checking the archive contents"
zstd -dc "${archive}" | tar -xf - -C "${tmp}"
entries="$(cd "${tmp}" && find . -type f | sed 's#^\./##' | LC_ALL=C sort)"
for name in \
  core-rs admin-edge merchant-edge checkout-edge fake-rails-rs \
  backup-daemon-rs object-storage-daemon-rs wal-fetch; do
  printf '%s\n' "${entries}" | grep -qx "bin/${name}" || die "archive is missing bin/${name}"
done
printf '%s\n' "${entries}" | grep -qx 'manifest.json' || die "archive is missing manifest.json"
printf '%s\n' "${entries}" | grep -qx 'sbom.json' || die "archive is missing sbom.json"
cmp -s "${tmp}/manifest.json" manifest.json ||
  die "the manifest inside the archive differs from ${dist}/manifest.json"

if [[ -f SHA256SUMS.minisig ]]; then
  note "verifying the SHA256SUMS signature with pgctl"
  "${pgctl}" release verify --file SHA256SUMS --public-key "${public_key}"
else
  die "SHA256SUMS.minisig is missing; cannot authenticate the checksum list"
fi

note "release ${version}-${commit} verified"
