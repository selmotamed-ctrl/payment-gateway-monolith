#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"
# shellcheck source=lib/vm.sh
source "$LAB_VM_DIR/lib/vm.sh"
# shellcheck source=lib/image.sh
source "$LAB_VM_DIR/lib/image.sh"
# shellcheck source=lib/smoke.sh
source "$LAB_VM_DIR/lib/smoke.sh"

usage() {
  cat <<'EOF'
Usage: ./status.sh [--json] [--smoke] [--short]

Human table: VM state, QEMU pid, SSH address, LAN address, cloud-init, uptime,
RSS and the host's CPU/RAM/disk budget.
  --json   machine-readable (never includes secret values)
  --smoke  run the SSH/network/egress smoke checks and exit non-zero on FAIL
  --short  one summary line
EOF
}

JSON=0
SMOKE=0
SHORT=0
while (($#)); do
  case "$1" in
    --json) JSON=1; shift ;;
    --smoke) SMOKE=1; shift ;;
    --short) SHORT=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option '$1' (see --help)" ;;
  esac
done
[[ "$JSON" == "1" && "$SMOKE" == "1" ]] && die "--json and --smoke cannot be combined"

TRANSPORT="$(state_get transport "${LAB_TRANSPORT:-socket}")"
LAB_TRANSPORT="$TRANSPORT"
MODE="$(state_get net-mode offline)"

total_vcpu=0; total_mem=0
for idx in "${!VM_NAMES[@]}"; do
  total_vcpu=$((total_vcpu + VM_VCPUS[idx]))
  total_mem=$((total_mem + VM_MEM_MB[idx]))
done
running=0
qemu_rss_kb=0
for idx in "${!VM_NAMES[@]}"; do
  if vm_running "$idx"; then
    running=$((running + 1))
    rss="$(ps -o rss= -p "$(vm_pid "$idx")" 2>/dev/null | tr -d ' ' || true)"
    qemu_rss_kb=$((qemu_rss_kb + ${rss:-0}))
  fi
done

if [[ "$SHORT" == "1" ]]; then
  printf 'lab=%s transport=%s egress=%s running=%d/%d vcpu=%d mem=%dMiB\n' \
    "$LAB_NAME" "$TRANSPORT" "$MODE" "$running" "${#VM_NAMES[@]}" "$total_vcpu" "$total_mem"
  exit 0
fi

tmp="$(mktemp "${TMPDIR:-/tmp}/pg-lab-status.XXXXXX")"
trap 'rm -f "$tmp"' EXIT

for idx in "${!VM_NAMES[@]}"; do
  name="${VM_NAMES[$idx]}"
  pid="$(vm_pid "$idx")"
  state="stopped"; vm_running "$idx" && state="running"
  ssh_state="-"; lan_ip="-"; cloud="-"; uptime="-"; rss="0"
  if [[ "$state" == "running" ]]; then
    rss="$(ps -o rss= -p "$pid" 2>/dev/null | awk '{print $1}' || true)"
    rss="${rss:-0}"
    if ssh_vm_quiet 4 "$idx" true; then
      ssh_state="ok"
      hostname_out="$(ssh_vm_quiet 5 "$idx" hostname || true)"
      [[ "$hostname_out" == "$name" ]] || ssh_state="name-mismatch"
      lan_ip="$(ssh_vm_quiet 5 "$idx" "ip -4 -o addr show scope global | awk '{print \$4}' | cut -d/ -f1 | head -n1" || true)"
      [[ -n "$lan_ip" ]] || lan_ip="-"
      cloud_json="$(ssh_vm_quiet 8 "$idx" 'cloud-init status --format=json 2>/dev/null' || true)"
      if grep -Eq '"status"[[:space:]]*:[[:space:]]*"done"' <<<"$cloud_json"; then cloud="done"
      elif grep -Eq '"status"[[:space:]]*:[[:space:]]*"error"' <<<"$cloud_json"; then cloud="error"
      elif grep -Eq '"status"[[:space:]]*:[[:space:]]*"running"' <<<"$cloud_json"; then cloud="running"
      else cloud="unknown"; fi
      uptime="$(ssh_vm_quiet 5 "$idx" 'uptime -p 2>/dev/null || true' || true)"
      [[ -n "$uptime" ]] || uptime="-"
    else
      ssh_state="fail"
    fi
  fi
  rss="${rss:-0}"
  [[ "$rss" =~ ^[0-9]+$ ]] || rss=0
  printf '%s|%s|%s|%s|%s|%s|%s|%s|%s|%s\n' \
    "$name" "$state" "${pid:--}" "$ssh_state" "$(ssh_target_label "$idx")" "$lan_ip" "$cloud" "$uptime" "$rss" "${VM_MEM_MB[$idx]}" >>"$tmp"
done

host_total_mem="$(free -m | awk '/^Mem:/ {print $2}')"
host_free_mem="$(free -m | awk '/^Mem:/ {print $7}')"
host_free_disk="$(df -Ph "$LAB_ROOT" | awk 'NR==2 {print $4}')"
image_path="$(image_path)"
image_size="-"
[[ -f "$image_path" ]] && image_size="$(du -h "$image_path" | awk '{print $1}')"

if [[ "$JSON" == "1" ]]; then
  python3 - "$tmp" "$LAB_NAME" "$TRANSPORT" "$MODE" "$total_vcpu" "$total_mem" \
    "$running" "${#VM_NAMES[@]}" "$host_total_mem" "$host_free_mem" "$host_free_disk" \
    "$((qemu_rss_kb / 1024))" "$image_size" <<'PY'
import json, sys
path, lab, transport, mode, vcpu, mem, running, count, host_mem, host_free, disk_free, rss, image = sys.argv[1:]
vms = []
with open(path, encoding="utf-8") as handle:
    for line in handle:
        line = line.rstrip("\n")
        if not line:
            continue
        name, state, pid, ssh, target, lan, cloud, uptime, rss_kb, vm_mem = line.split("|")
        vms.append({
            "name": name, "state": state, "pid": None if pid == "-" else int(pid),
            "ssh": ssh, "target": target, "lanIp": lan, "cloudInit": cloud,
            "uptime": uptime, "rssMiB": round(int(rss_kb or 0) / 1024, 1),
            "memoryMiB": int(vm_mem),
        })
print(json.dumps({
    "lab": lab, "transport": transport, "egress": mode,
    "host": {"totalVcpu": int(vcpu), "guestMemoryMiB": int(mem), "running": int(running),
             "vms": int(count), "totalMemoryMiB": int(host_mem), "availableMemoryMiB": int(host_free),
             "freeDisk": disk_free, "qemuRssMiB": int(rss), "baseImage": image},
    "vms": vms,
}, indent=2))
PY
  exit 0
fi

printf 'lab=%s  transport=%s  egress=%s  image=%s (%s)\n' "$LAB_NAME" "$TRANSPORT" "$MODE" "$(basename "$image_path")" "$image_size"
printf '%-16s %-8s %-7s %-24s %-12s %-10s %-8s %s\n' "VM" "STATE" "PID" "SSH" "LAN" "CLOUD-INIT" "RSS" "UPTIME"
while IFS='|' read -r name state pid ssh target lan cloud uptime rss mem; do
  [[ -n "$name" ]] || continue
  if [[ "$ssh" == "ok" ]]; then
    ssh_lan="ok $lan"
  else
    ssh_lan="$ssh"
  fi
  printf '%-16s %-8s %-7s %-24s %-18s %-10s %-8s %s\n' \
    "$name" "$state" "$pid" "$target" "$ssh_lan" "$cloud" "$(awk -v k="$rss" 'BEGIN{printf "%.0fM", k/1024}')" "$uptime"
done <"$tmp"
printf '\nHost: %d vCPU and %d MiB guest RAM allocated; %d/%d VMs running; QEMU RSS %d MiB\n' \
  "$total_vcpu" "$total_mem" "$running" "${#VM_NAMES[@]}" "$((qemu_rss_kb / 1024))"
printf '      memory %s MiB available of %s MiB; disk %s free under %s\n' \
  "$host_free_mem" "$host_total_mem" "$host_free_disk" "$LAB_ROOT"
printf '      ssh: %s\n' "$LAB_SSH_CONFIG"

if [[ "$SMOKE" == "1" ]]; then
  smoke_run
fi
