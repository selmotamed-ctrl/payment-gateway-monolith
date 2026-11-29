#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"
# shellcheck source=lib/image.sh
source "$LAB_VM_DIR/lib/image.sh"
# shellcheck source=lib/vm.sh
source "$LAB_VM_DIR/lib/vm.sh"

usage() {
  cat <<'EOF'
Usage: ./snapshot.sh create [NAME] | list | restore <NAME> | delete <NAME> | info

Snapshots are qcow2 internal snapshots of all three overlays and require the
VMs to be stopped (`./down.sh`). They include the guest disks, so cloud-init,
the PostgreSQL cluster and every generated secret on disk are part of the
snapshot. Restore is offline and overwrites the current guest state.

Examples:
  ./down.sh && ./snapshot.sh create baseline && ./up.sh
  ./down.sh && ./snapshot.sh restore baseline && ./up.sh
EOF
}

require_stopped() {
  local idx
  for idx in "${!VM_NAMES[@]}"; do
    if vm_running "$idx"; then
      die "$(vm_name "$idx") is running; run ./down.sh before snapshot operations"
    fi
  done
}

snapshot_name() {
  local name="${1:-snap-$(date -u +%Y%m%d-%H%M%S)}"
  [[ "$name" =~ ^[A-Za-z0-9._-]{1,64}$ ]] || die "snapshot name must match [A-Za-z0-9._-]{1,64}"
  printf '%s' "$name"
}

snapshot_meta() { printf '%s/%s.json' "$LAB_SNAPSHOT_DIR" "$1"; }

create_snapshot() {
  local name="$1" idx disk
  require_stopped
  ensure_dirs
  mkdir -p "$LAB_SNAPSHOT_DIR"
  for idx in "${!VM_NAMES[@]}"; do
    disk="$(vm_disk_file "$idx")"
    [[ -f "$disk" ]] || die "missing disk $disk"
    if qemu-img snapshot -l "$disk" | awk '{print $2}' | grep -qx "$name"; then
      die "snapshot '$name' already exists on $(vm_name "$idx")"
    fi
  done
  for idx in "${!VM_NAMES[@]}"; do
    disk="$(vm_disk_file "$idx")"
    info "snapshotting $(vm_name "$idx") as '$name'"
    qemu-img snapshot -c "$name" "$disk"
  done
  python3 - "$(snapshot_meta "$name")" "$name" "$LAB_NAME" "$(state_get transport "${LAB_TRANSPORT:-socket}")" "${VM_NAMES[@]}" <<'PY'
import datetime, json, os, subprocess, sys
path, name, lab, transport = sys.argv[1:5]
vms = sys.argv[5:]
record = {
    "version": 1,
    "name": name,
    "lab": lab,
    "transport": transport,
    "createdAt": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "disks": vms,
    "note": "offline qcow2 internal snapshot; includes guest state and on-disk secrets",
}
with open(path, "w", encoding="utf-8") as handle:
    json.dump(record, handle, indent=2)
    handle.write("\n")
os.chmod(path, 0o600)
PY
  info "snapshot '$name' created ($(snapshot_meta "$name"))"
}

list_snapshots() {
  shopt -s nullglob
  local files=("$LAB_SNAPSHOT_DIR"/*.json)
  shopt -u nullglob
  if [[ ${#files[@]} -eq 0 ]]; then
    echo "no snapshots in $LAB_SNAPSHOT_DIR"
    return 0
  fi
  python3 - "${files[@]}" <<'PY'
import json, sys
print(f"{'NAME':32} {'CREATED':22} {'TRANSPORT':10} DISKS")
for path in sorted(sys.argv[1:]):
    with open(path, encoding="utf-8") as handle:
        record = json.load(handle)
    print(f"{record.get('name','?'):32} {record.get('createdAt','?'):22} {record.get('transport','?'):10} {', '.join(record.get('disks', []))}")
PY
}

restore_snapshot() {
  local name="$1" idx disk
  require_stopped
  [[ -f "$(snapshot_meta "$name")" ]] || die "unknown snapshot '$name'"
  for idx in "${!VM_NAMES[@]}"; do
    disk="$(vm_disk_file "$idx")"
    [[ -f "$disk" ]] || die "missing disk $disk"
    if ! qemu-img snapshot -l "$disk" | awk '{print $2}' | grep -qx "$name"; then
      die "snapshot '$name' is missing from $(vm_name "$idx")"
    fi
  done
  for idx in "${!VM_NAMES[@]}"; do
    disk="$(vm_disk_file "$idx")"
    info "restoring $(vm_name "$idx") from '$name'"
    qemu-img snapshot -a "$name" "$disk"
  done
  info "restored '$name'; boot with ./up.sh"
}

delete_snapshot() {
  local name="$1" idx disk
  require_stopped
  [[ -f "$(snapshot_meta "$name")" ]] || die "unknown snapshot '$name'"
  for idx in "${!VM_NAMES[@]}"; do
    disk="$(vm_disk_file "$idx")"
    [[ -f "$disk" ]] || continue
    if qemu-img snapshot -l "$disk" | awk '{print $2}' | grep -qx "$name"; then
      qemu-img snapshot -d "$name" "$disk"
    fi
  done
  rm -f "$(snapshot_meta "$name")"
  info "deleted snapshot '$name'"
}

show_info() {
  local idx disk
  for idx in "${!VM_NAMES[@]}"; do
    disk="$(vm_disk_file "$idx")"
    printf '\n== %s (%s) ==\n' "$(vm_name "$idx")" "$disk"
    if [[ -f "$disk" ]]; then
      qemu-img info "$disk"
      qemu-img snapshot -l "$disk" || true
    else
      echo "disk missing"
    fi
  done
}

command="${1:-list}"
case "$command" in
  create) create_snapshot "$(snapshot_name "${2:-}")" ;;
  list) list_snapshots ;;
  restore) [[ -n "${2:-}" ]] || die "usage: ./snapshot.sh restore <NAME>"; restore_snapshot "$2" ;;
  delete) [[ -n "${2:-}" ]] || die "usage: ./snapshot.sh delete <NAME>"; delete_snapshot "$2" ;;
  info) show_info ;;
  -h|--help) usage ;;
  *) usage; exit 2 ;;
esac
