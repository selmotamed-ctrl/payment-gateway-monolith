# shellcheck shell=bash
# Disk, QEMU process and lifecycle helpers.

disk_create() {
  local idx="$1" base="$2"
  local disk size format
  disk="$(vm_disk_file "$idx")"
  size="${VM_DISKS[$idx]}"
  if [[ -f "$disk" ]]; then
    return 0
  fi
  format="$(qemu-img info --output=json "$base" | python3 -c 'import json,sys; print(json.load(sys.stdin)["format"])')"
  info "creating ${VM_NAMES[$idx]} overlay ($size, backing $(basename "$base"))"
  qemu-img create -q -f qcow2 -b "$base" -F "$format" "$disk" "$size" >/dev/null
  chmod 600 "$disk"
}

disk_remove() {
  local idx="$1" disk
  disk="$(vm_disk_file "$idx")"
  if [[ -f "$disk" ]]; then
    rm -f "$disk"
    info "removed $disk"
  fi
}

ensure_disks() {
  local base="$1" idx
  for idx in "${!VM_NAMES[@]}"; do
    disk_create "$idx" "$base"
  done
}

qemu_restrict_value() {
  if [[ "${1:-0}" == "1" ]]; then printf 'off'; else printf 'on'; fi
}

build_hostfwd() {
  local idx="$1" fwd="" port
  # SSH first, then the documented application ports.
  fwd="hostfwd=tcp:${VM_LOOPBACK_IPS[$idx]}:${VM_SSH_PORTS[$idx]}-:22"
  while IFS= read -r port; do
    [[ -n "$port" ]] || continue
    fwd+=",hostfwd=tcp:${VM_LOOPBACK_IPS[$idx]}:${port}-:${port}"
  done < <(vm_ports "$idx")
  printf '%s' "$fwd"
}

start_vm() {
  local idx="$1" online="${2:-0}"
  local name disk seed qmp pidfile log tap restrict
  name="${VM_NAMES[$idx]}"
  disk="$(vm_disk_file "$idx")"
  seed="$(vm_seed_iso "$idx")"
  qmp="$(vm_qmp_socket "$idx")"
  pidfile="$(vm_pid_file "$idx")"
  log="$(vm_log_file "$idx")"

  if vm_running "$idx"; then
    info "$name already running (pid $(vm_pid "$idx"))"
    return 0
  fi
  [[ -f "$disk" ]] || die "missing disk $disk; run ./up.sh"
  [[ -f "$seed" ]] || die "missing cloud-init seed $seed; run ./up.sh"

  rm -f "$qmp" "$pidfile"
  mkdir -p "$(dirname "$qmp")" "$(dirname "$log")"

  if [[ "${LAB_TRANSPORT:-socket}" == "socket" ]]; then
    check_forwarded_ports "$idx" || die "host ports for $name are busy; stop the conflicting process or change LAB_SSH_PORT_BASE"
    restrict="$(qemu_restrict_value "$online")"
  fi

  local args=(
    -name "$name"
    -machine "$LAB_MACHINE"
    -accel kvm
    -cpu "$LAB_CPU"
    -smp "${VM_VCPUS[$idx]}"
    -m "${VM_MEM_MB[$idx]}"
    -rtc base=utc,clock=host
    -boot order=c
    -display none
    -vga none
    -monitor none
    -object "rng-random,filename=/dev/urandom,id=rng0"
    -device "virtio-rng-pci,rng=rng0"
    -drive "file=$disk,if=virtio,format=qcow2,cache=writeback,discard=unmap"
    -drive "file=$seed,if=virtio,format=raw,readonly=on"
    -serial "file:$log"
    -qmp "unix:$qmp,server=on,wait=off"
    -pidfile "$pidfile"
    -daemonize
  )

  if [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]]; then
    tap="$(vm_tap_name "$idx")"
    args+=(
      -netdev "tap,id=lan0,ifname=$tap,script=no,downscript=no"
      -device "virtio-net-pci,netdev=lan0,mac=${VM_MAC_LAN[$idx]}"
    )
  else
    args+=(
      -netdev "socket,id=lan0,mcast=$LAB_MCAST"
      -device "virtio-net-pci,netdev=lan0,mac=${VM_MAC_LAN[$idx]}"
      -netdev "user,id=wan0,restrict=$restrict,$(build_hostfwd "$idx")"
      -device "virtio-net-pci,netdev=wan0,mac=${VM_MAC_WAN[$idx]}"
    )
  fi

  info "starting $name (${VM_VCPUS[$idx]} vCPU, ${VM_MEM_MB[$idx]} MiB, egress $( [[ "$online" == "1" ]] && echo on || echo off ))"
  if ! qemu-system-x86_64 "${args[@]}"; then
    rm -f "$qmp" "$pidfile"
    die "qemu failed to start $name; see $log"
  fi

  local waited=0
  while [[ ! -s "$pidfile" && "$waited" -lt 50 ]]; do
    sleep 0.1
    waited=$((waited + 1))
  done
  [[ -s "$pidfile" ]] || die "qemu did not write $pidfile"
  chmod 600 "$pidfile" 2>/dev/null || true
  sleep 0.3
  vm_running "$idx" || die "$name exited immediately; see $log"
}

start_all() {
  local online="$1" idx
  for idx in "${!VM_NAMES[@]}"; do
    start_vm "$idx" "$online"
  done
}

stop_vm() {
  local idx="$1" force="${2:-0}"
  local name qmp pid deadline
  name="${VM_NAMES[$idx]}"
  qmp="$(vm_qmp_socket "$idx")"

  if ! vm_running "$idx"; then
    rm -f "$(vm_pid_file "$idx")" "$qmp"
    return 0
  fi
  pid="$(vm_pid "$idx")"
  info "stopping $name (pid $pid)"

  if [[ "$force" != "1" && -S "$qmp" ]]; then
    qmp_cmd "$idx" system_powerdown >/dev/null 2>&1 || true
    deadline=$(( $(date +%s) + LAB_SHUTDOWN_TIMEOUT ))
    while (( $(date +%s) < deadline )); do
      vm_running "$idx" || break
      sleep 1
    done
  fi

  if vm_running "$idx"; then
    info "$name did not power down; requesting QEMU quit"
    qmp_cmd "$idx" quit >/dev/null 2>&1 || true
    deadline=$(( $(date +%s) + 10 ))
    while (( $(date +%s) < deadline )); do
      vm_running "$idx" || break
      sleep 0.5
    done
  fi
  if vm_running "$idx"; then
    warn "$name still running; sending SIGTERM"
    kill -TERM "$pid" 2>/dev/null || true
    sleep 3
  fi
  if vm_running "$idx"; then
    warn "$name still running; sending SIGKILL"
    kill -KILL "$pid" 2>/dev/null || true
    sleep 1
  fi
  rm -f "$(vm_pid_file "$idx")" "$qmp"
}

stop_all() {
  local idx
  for idx in "${!VM_NAMES[@]}"; do
    stop_vm "$idx" "${1:-0}"
  done
}

wait_all_ssh() {
  local timeout_s="${1:-$LAB_BOOT_TIMEOUT}" idx
  for idx in "${!VM_NAMES[@]}"; do
    if ! wait_ssh "$idx" "$timeout_s"; then
      die "$(vm_name "$idx") did not answer SSH within ${timeout_s}s; see $(vm_log_file "$idx")"
    fi
    info "$(vm_name "$idx") SSH ready"
  done
}

wait_all_cloud_init() {
  local timeout_s="${1:-$LAB_CLOUD_INIT_TIMEOUT}" idx status
  for idx in "${!VM_NAMES[@]}"; do
    status=0
    wait_cloud_init "$idx" "$timeout_s" || status=$?
    if [[ "$status" -eq 0 ]]; then
      info "$(vm_name "$idx") cloud-init done"
    elif [[ "$status" -eq 2 ]]; then
      warn "$(vm_name "$idx") cloud-init finished with errors; inspect: ./ssh.sh ${VM_IDS[$idx]} 'sudo cloud-init status --long'"
    else
      warn "$(vm_name "$idx") cloud-init still running; continuing"
    fi
  done
}

ssh_target_label() {
  local idx="$1"
  if [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]]; then
    printf '%s:22' "${VM_IPS[$idx]}"
  else
    printf '%s:%s' "${VM_LOOPBACK_IPS[$idx]}" "${VM_SSH_PORTS[$idx]}"
  fi
}
