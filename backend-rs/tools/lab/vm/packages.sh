#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"
# shellcheck source=lib/vm.sh
source "$LAB_VM_DIR/lib/vm.sh"

usage() {
  cat <<'EOF'
Usage: ./packages.sh <store|core|backup|all> [--pgdg] [package ...]

Installs the baseline OS packages (or the packages you name) with apt. The lab
must be online: run ./net.sh on first, then ./net.sh off afterwards.

  --pgdg   (store only) add the PGDG apt repository and install
           PostgreSQL 18, the matching client, PgBouncer and Redis.
           This only installs packages; pgctl/provisioners configure them.

Examples:
  ./net.sh on
  ./packages.sh store --pgdg
  ./packages.sh all
  ./net.sh off
EOF
}

[[ $# -ge 1 ]] || { usage; exit 2; }
target="$1"; shift
PGDG=0
packages=()
while (($#)); do
  case "$1" in
    --pgdg) PGDG=1; shift ;;
    -h|--help) usage; exit 0 ;;
    -*) die "unknown option '$1'" ;;
    *) packages+=("$1"); shift ;;
  esac
done

mode="$(state_get net-mode offline)"
[[ "$mode" == "online" ]] || die "guest egress is '$mode'; run ./net.sh on (restarts the lab) before installing packages"

if [[ ${#packages[@]} -eq 0 ]]; then
  packages=(qemu-guest-agent rsync curl ca-certificates chrony jq python3 nftables iputils-ping)
fi
for package in "${packages[@]}"; do
  [[ "$package" =~ ^[A-Za-z0-9.+_-]+$ ]] || die "invalid package name '$package'"
done

targets=()
if [[ "$target" == "all" ]]; then
  targets=(0 1 2)
else
  idx="$(vm_index_by_name "$target")" || die "unknown VM '$target' (store|core|backup|all)"
  targets=("$idx")
fi
if [[ "$PGDG" == "1" ]]; then
  [[ "$target" == "store" ]] || die "--pgdg only applies to the store VM"
fi

for idx in "${targets[@]}"; do
  [[ "$(state_get net-mode offline)" == "online" ]] || die "egress was disabled mid-run"
  if ! vm_running "$idx"; then
    die "$(vm_name "$idx") is not running"
  fi
  step "installing packages on $(vm_name "$idx")"
  if [[ "$PGDG" == "1" ]]; then
    ssh_vm "$idx" bash -s <<'REMOTE'
set -euo pipefail
sudo install -d -m 0755 /usr/share/postgresql-common/pgdg
curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc \
  | sudo tee /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc >/dev/null
. /etc/os-release
echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt ${VERSION_CODENAME}-pgdg main" \
  | sudo tee /etc/apt/sources.list.d/pgdg.list >/dev/null
sudo apt-get update -qq
sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y postgresql-18 postgresql-client-18 pgbouncer
sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y redis-server || sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y valkey-server
REMOTE
  else
    package_list="$(printf '%s ' "${packages[@]}")"
    ssh_vm "$idx" "sudo apt-get update -qq && sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y $package_list"
  fi
  ok "$(vm_name "$idx") packages installed"
done

info "packages installed; services are not configured by this script (use pgctl provision)"
