#!/usr/bin/env bash
# Export the internal PKI as a base64 tar.gz for the GitHub Actions `DEPLOY_PKI_TAR` secret.
#
# The archive contains the internal CA private key and every service leaf key. Treat the output as
# a secret: do not commit it, paste it into a ticket, or leave it on a shared host. The recommended
# flow is:
#
#   ./scripts/pki-export-secret.sh deploy/pki --out /tmp/pki.b64
#   # GitHub -> Settings -> Secrets and variables -> Actions -> DEPLOY_PKI_TAR
#   # paste the single line, then remove the file
#
# The workflow restores this archive into the same directory before every deploy. Without it, an
# ephemeral runner would generate a new CA and invalidate the target's existing certificates.
#
# Note: For full control-host disaster recovery (deploy.env + PKI + known_hosts + state), prefer
# `pgctl state backup --env deploy/deploy.env` and `pgctl state restore --env deploy/deploy.env --from-gdrive --latest`.
set -euo pipefail

usage() {
  echo "usage: $0 [pki-dir] [--out FILE]" >&2
}

pki_dir="deploy/pki"
out=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --out)
      [[ $# -ge 2 ]] || { usage; exit 2; }
      out="$2"
      shift 2
      ;;
    -*)
      usage
      exit 2
      ;;
    *)
      pki_dir="$1"
      shift
      ;;
  esac
done

for file in internal-ca.crt internal-ca.key intermediate-ca.crt intermediate-ca.key; do
  if [[ ! -s "${pki_dir}/${file}" ]]; then
    echo "error: ${pki_dir}/${file} is missing or empty; pass the directory that holds the PKI" >&2
    exit 1
  fi
done

umask 077
if [[ -n "${out}" ]]; then
  tmp="$(mktemp "${out}.XXXXXX")"
  trap 'rm -f "${tmp}"' EXIT
  tar -C "${pki_dir}" -czf - . | base64 | tr -d '\n' > "${tmp}"
  chmod 600 "${tmp}"
  mv -f "${tmp}" "${out}"
  trap - EXIT
  echo "wrote ${out} (mode 0600; contains private keys)" >&2
else
  echo "warning: the output contains private keys; redirect with 'umask 077' or use --out FILE" >&2
  tar -C "${pki_dir}" -czf - . | base64 | tr -d '\n'
  echo
fi
