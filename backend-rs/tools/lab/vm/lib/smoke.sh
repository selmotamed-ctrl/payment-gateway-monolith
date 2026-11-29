# shellcheck shell=bash
# End-to-end smoke checks: QEMU, SSH, addressing, inter-VM L2 and egress policy.

SMOKE_FAIL=0
SMOKE_PASS=0
SMOKE_WARN=0

smoke_pass() { SMOKE_PASS=$((SMOKE_PASS + 1)); ok "$*"; }
smoke_fail() { SMOKE_FAIL=$((SMOKE_FAIL + 1)); printf '  %sFAIL%s  %s\n' "$C_RED" "$C_RESET" "$*"; }
smoke_warn() { SMOKE_WARN=$((SMOKE_WARN + 1)); warn "$*"; }

smoke_check_vm() {
  local idx="$1" name ip out qmp
  name="${VM_NAMES[$idx]}"
  ip="${VM_IPS[$idx]}"

  if vm_running "$idx"; then
    smoke_pass "$name QEMU process alive (pid $(vm_pid "$idx"))"
  else
    smoke_fail "$name QEMU is not running"
    return
  fi

  qmp="$(qmp_cmd "$idx" status 2>/dev/null || true)"
  if grep -q '"status": "running"' <<<"$qmp"; then
    smoke_pass "$name QMP reports running"
  else
    smoke_fail "$name QMP is not answering: $(head -c 200 <<<"$qmp")"
  fi

  if ! out="$(ssh_vm "$idx" hostname 2>/dev/null)"; then
    smoke_fail "$name SSH key authentication failed"
    return
  fi
  if [[ "$out" == "$name" ]]; then
    smoke_pass "$name SSH hostname=$name"
  else
    smoke_fail "$name SSH hostname is '$out', expected '$name'"
  fi

  if ssh_vm_quiet 8 "$idx" "ip -4 -o addr show | grep -q 'inet ${ip}/24'"; then
    smoke_pass "$name LAN address ${ip}/24"
  else
    smoke_fail "$name LAN address ${ip}/24 is not configured"
  fi

  if ssh_vm_quiet 8 "$idx" "test -f '$LAB_MARKER'"; then
    smoke_pass "$name lab marker $LAB_MARKER"
  else
    smoke_fail "$name lab marker $LAB_MARKER is missing (teardown would refuse)"
  fi

  if ssh_vm_quiet 8 "$idx" "sudo -n true"; then
    smoke_pass "$name passwordless sudo"
  else
    smoke_fail "$name passwordless sudo is not available for $LAB_SSH_USER"
  fi

  out="$(ssh_vm_quiet 10 "$idx" 'cloud-init status --format=json 2>/dev/null' || true)"
  if grep -Eq '"status"[[:space:]]*:[[:space:]]*"done"' <<<"$out"; then
    smoke_pass "$name cloud-init done"
  elif grep -Eq '"status"[[:space:]]*:[[:space:]]*"error"' <<<"$out"; then
    smoke_fail "$name cloud-init reported an error"
  else
    smoke_warn "$name cloud-init still running"
  fi
}

smoke_check_mesh() {
  local from to from_name to_name
  for from in "${!VM_NAMES[@]}"; do
    from_name="${VM_NAMES[$from]}"
    for to in "${!VM_NAMES[@]}"; do
      [[ "$from" == "$to" ]] && continue
      to_name="${VM_NAMES[$to]}"
      if ssh_vm_quiet 8 "$from" "ping -c 1 -W 2 -q ${VM_IPS[$to]} >/dev/null 2>&1"; then
        smoke_pass "$from_name -> $to_name ICMP (${VM_IPS[$to]})"
      else
        smoke_fail "$from_name -> $to_name ICMP (${VM_IPS[$to]})"
      fi
    done
  done
}

smoke_check_host_forwards() {
  [[ "${LAB_TRANSPORT:-socket}" == "socket" ]] || return 0
  local idx port listening
  if ! command -v ss >/dev/null 2>&1; then
    smoke_warn "ss is not installed; skipped host listener checks"
    return 0
  fi
  listening="$(ss -ltnH 2>/dev/null || true)"
  for idx in "${!VM_NAMES[@]}"; do
    while IFS= read -r port; do
      [[ -n "$port" ]] || continue
      if grep -q "${VM_LOOPBACK_IPS[$idx]}:${port} " <<<"$listening"; then
        smoke_pass "host forward ${VM_LOOPBACK_IPS[$idx]}:${port} -> ${VM_NAMES[$idx]}:${port}"
      else
        smoke_fail "host forward ${VM_LOOPBACK_IPS[$idx]}:${port} is not listening"
      fi
    done < <(vm_ports "$idx")
  done
}

smoke_check_egress() {
  local mode idx name
  mode="$(state_get net-mode offline)"
  for idx in "${!VM_NAMES[@]}"; do
    name="${VM_NAMES[$idx]}"
    if ! ssh_vm_quiet 8 "$idx" "command -v curl >/dev/null 2>&1"; then
      smoke_warn "$name curl is not installed; egress check skipped"
      continue
    fi
    if [[ "$mode" == "online" ]]; then
      if ssh_vm_quiet 15 "$idx" "curl -fsS --max-time 8 https://deb.debian.org/ -o /dev/null"; then
        smoke_pass "$name egress online (expected)"
      else
        smoke_warn "$name egress is enabled but the upstream is unreachable"
      fi
    else
      if ssh_vm_quiet 15 "$idx" "curl -fsS --max-time 8 https://deb.debian.org/ -o /dev/null"; then
        smoke_fail "$name has outbound internet while the lab is offline"
      else
        smoke_pass "$name egress blocked (offline)"
      fi
    fi
  done
}

smoke_check_bridge_host() {
  [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]] || return 0
  local idx
  for idx in "${!VM_NAMES[@]}"; do
    if ping -c 1 -W 2 -q "${VM_IPS[$idx]}" >/dev/null 2>&1; then
      smoke_pass "host -> $(vm_name "$idx") ICMP (${VM_IPS[$idx]})"
    else
      smoke_fail "host -> $(vm_name "$idx") ICMP (${VM_IPS[$idx]})"
    fi
  done
}

smoke_run() {
  SMOKE_FAIL=0; SMOKE_PASS=0; SMOKE_WARN=0
  local idx
  step "smoke: QEMU, SSH, LAN, mesh and egress"

  for idx in "${!VM_NAMES[@]}"; do
    smoke_check_vm "$idx"
  done
  smoke_check_mesh
  smoke_check_host_forwards
  smoke_check_bridge_host
  smoke_check_egress

  printf '\n'
  if [[ "$SMOKE_FAIL" -eq 0 ]]; then
    printf '%ssmoke: %d passed, %d warnings, 0 failed%s\n' "$C_GREEN" "$SMOKE_PASS" "$SMOKE_WARN" "$C_RESET"
    return 0
  fi
  printf '%ssmoke: %d passed, %d warnings, %d FAILED%s\n' "$C_RED" "$SMOKE_PASS" "$SMOKE_WARN" "$SMOKE_FAIL" "$C_RESET"
  return 1
}
