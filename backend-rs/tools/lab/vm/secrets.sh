#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"

usage() {
  cat <<'EOF'
Usage: ./secrets.sh init|show|get <NAME> [--reveal]|write-pgctl [PATH]

init        create .state/secrets.env (0600) if missing; never overwrites
show        print the secret names and file mode (values stay hidden)
get         print [redacted:NAME] unless --reveal is given
write-pgctl write a 0600 NAME=value store whose names match the secret:<name>
            references in lab.toml (db-owner, db-app, redis, ...)

The generated values are reserved for pgctl/provisioning use; the VM harness
itself only needs the SSH key. Never commit or paste this file.
EOF
}

write_pgctl_store() {
  ensure_secrets
  local out="${1:-$LAB_STATE_DIR/pgctl.secrets.env}"
  mkdir -p "$(dirname "$out")"
  (
    # shellcheck disable=SC1090
    source "$LAB_SECRETS_FILE"
    umask 077
    {
      printf 'db-owner=%s\n' "${LAB_DB_OWNER_PASSWORD:-}"
      printf 'db-app=%s\n' "${LAB_DB_APP_PASSWORD:-}"
      printf 'db-replication=%s\n' "${LAB_DB_REPLICATION_PASSWORD:-}"
      printf 'redis=%s\n' "${LAB_REDIS_PASSWORD:-}"
      printf 'object-storage-kek=%s\n' "${LAB_OBJECT_STORAGE_KEK:-}"
      printf 'backup-encryption-key=%s\n' "${LAB_BACKUP_ENCRYPTION_KEY:-}"
      printf 'kms-master-key=%s\n' "${LAB_KMS_MASTER_KEY:-}"
      printf 'fake-rails-api-key=%s\n' "${LAB_FAKE_RAILS_API_KEY:-}"
      printf 's3-access-key=%s\n' "${LAB_S3_ACCESS_KEY:-}"
      printf 's3-secret-key=%s\n' "${LAB_S3_SECRET_KEY:-}"
    } >"$out"
  )
  chmod 600 "$out"
  info "wrote pgctl secret store $out (0600); values are not printed"
}

command="${1:-init}"
case "$command" in
  init)
    ensure_secrets
    stat -c 'secrets: %n (mode %a, %s bytes)' "$LAB_SECRETS_FILE"
    ;;
  show)
    [[ -f "$LAB_SECRETS_FILE" ]] || die "no secrets yet; run ./secrets.sh init"
    stat -c 'file: %n (mode %a)' "$LAB_SECRETS_FILE"
    while IFS='=' read -r name _value; do
      [[ -z "$name" || "$name" == \#* ]] && continue
      printf '  %s=[redacted]\n' "$name"
    done <"$LAB_SECRETS_FILE"
    ;;
  get)
    name="${2:?usage: ./secrets.sh get <NAME> [--reveal]}"
    reveal="${3:-}"
    [[ -f "$LAB_SECRETS_FILE" ]] || die "no secrets yet; run ./secrets.sh init"
    value="$(awk -F= -v key="$name" '$1 == key { sub(/^[^=]*=/, ""); print; exit }' "$LAB_SECRETS_FILE")"
    [[ -n "$value" ]] || die "secret '$name' not found"
    if [[ "$reveal" == "--reveal" ]]; then
      printf '%s\n' "$value"
    else
      printf '[redacted:%s]\n' "$name"
    fi
    ;;
  write-pgctl) write_pgctl_store "${2:-}" ;;
  -h|--help) usage ;;
  *) usage; exit 2 ;;
esac
