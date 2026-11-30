#!/usr/bin/env bash
# Materialize a minisign key from a workflow secret or a local environment variable.
#
# The key material is read from MINISIGN_KEY_MATERIAL, never from argv, so it does not appear in a
# process list. The value may be either the key file itself (starting with "untrusted comment:") or
# a base64-encoded copy of it. CI stores MINISIGN_SECRET_KEY as base64 so the multi-line key survives
# a GitHub secret; operators with a key file normally pass its path to `pgctl release sign --key`.
#
# Usage: MINISIGN_KEY_MATERIAL=<value> materialize-key.sh <output-path> [secret|public]
#
# The output is written with mode 0600 and the first line must be a minisign "untrusted comment:".
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: MINISIGN_KEY_MATERIAL=<value> materialize-key.sh <output-path> [secret|public]

  <output-path>  Destination file (written with mode 0600).
  secret|public  Key kind for error messages (default: secret).

The key material is a raw minisign key file or base64 of it. It is never printed.
EOF
}

case "${1:-}" in
  -h | --help)
    usage
    exit 0
    ;;
esac

if [[ $# -lt 1 || $# -gt 2 ]]; then
  usage >&2
  exit 2
fi

out="${1}"
kind="${2:-secret}"
value="${MINISIGN_KEY_MATERIAL:-}"

case "${kind}" in
  secret | public) ;;
  *)
    echo "error: kind must be 'secret' or 'public' (got '${kind}')" >&2
    exit 2
    ;;
esac

if [[ -z "${value}" ]]; then
  echo "error: MINISIGN_KEY_MATERIAL is empty; cannot materialize the minisign ${kind} key" >&2
  exit 1
fi

mkdir -p "$(dirname "${out}")"
umask 077

# Accept the raw key file as well as base64. A minisign key always starts with a comment line;
# anything else is treated as base64 so a secret can be stored as one line.
if [[ "${value}" == "untrusted comment:"* ]]; then
  printf '%s\n' "${value}" > "${out}"
else
  if printf 'eA==' | base64 --decode >/dev/null 2>&1; then
    printf '%s' "${value}" | base64 --decode > "${out}"
  else
    printf '%s' "${value}" | base64 -D > "${out}"
  fi
fi

if [[ ! -s "${out}" ]]; then
  rm -f "${out}"
  echo "error: decoded minisign ${kind} key is empty" >&2
  exit 1
fi

first_line="$(head -n 1 "${out}")"
if [[ "${first_line}" != "untrusted comment:"* ]]; then
  rm -f "${out}"
  echo "error: the decoded value is not a minisign ${kind} key (missing untrusted comment line)" >&2
  exit 1
fi

chmod 600 "${out}"
echo "materialized minisign ${kind} key at ${out}"
