#!/usr/bin/env bash
# Capture the backend's current build inputs without updating the Git index.
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "usage: bash backend-rs/tools/benchmark-snapshot.sh <new-archive.tar>" >&2
    exit 2
fi

output=$(realpath -m -- "$1")
if [[ -e "$output" || -L "$output" || -e "$output.sha256" || -L "$output.sha256" ]]; then
    echo "snapshot archive or checksum already exists" >&2
    exit 2
fi

repo=$(git -C "$(dirname -- "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
if [[ "$output" == "$repo/"* ]]; then
    echo "place the snapshot archive outside the repository" >&2
    exit 2
fi
scratch=$(mktemp -d -- "$(dirname -- "$output")/.snapshot.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT

# Only backend build inputs and fixtures. Deployment configuration, secrets,
# local PKI, target directories and earlier benchmark reports stay outside.
git -C "$repo" ls-files -z --cached --others --exclude-standard -- \
    backend-rs/Cargo.toml backend-rs/Cargo.lock backend-rs/rust-toolchain.toml \
    backend-rs/.cargo backend-rs/.config backend-rs/bins backend-rs/crates \
    backend-rs/content backend-rs/db backend-rs/tests backend-rs/tools \
    | while IFS= read -r -d '' path; do
        if [[ -f "$repo/$path" || -L "$repo/$path" ]]; then
            printf '%s\0' "$path"
        fi
    done \
    | LC_ALL=C sort -zu \
    | tar -C "$repo" --null --verbatim-files-from -T - \
        --mtime=@0 --owner=0 --group=0 --numeric-owner -cf "$scratch/snapshot.tar"

digest=$(sha256sum < "$scratch/snapshot.tar")
printf '%s  %s\n' "${digest%% *}" "${output##*/}" > "$scratch/checksum"
chmod a-w "$scratch/snapshot.tar" "$scratch/checksum"
# A hard link fails when a concurrent invocation already installed this path.
ln -T -- "$scratch/snapshot.tar" "$output"
ln -T -- "$scratch/checksum" "$output.sha256"
printf '%s  %s\n' "${digest%% *}" "$output"
