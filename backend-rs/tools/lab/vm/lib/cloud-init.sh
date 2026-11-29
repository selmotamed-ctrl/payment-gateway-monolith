# shellcheck shell=bash
# Cloud-init NoCloud seed rendering and ISO creation.

cloud_init_template() {
  case "$1" in
    user-data) printf '%s/cloud-init/user-data.tmpl' "$LAB_VM_DIR" ;;
    meta-data) printf '%s/cloud-init/meta-data.tmpl' "$LAB_VM_DIR" ;;
    network)   printf '%s/cloud-init/network-config-%s.tmpl' "$LAB_VM_DIR" "${LAB_TRANSPORT:-socket}" ;;
    *) return 1 ;;
  esac
}

render_cloud_init() {
  local idx="$1"
  local hostname="${VM_NAMES[$idx]}"
  local ip="${VM_IPS[$idx]}"
  local fqdn="${hostname}.${LAB_NAME}.internal"
  local role="${VM_ROLE_LABELS[$idx]}"
  local instance_id="${LAB_NAME}-${VM_IDS[$idx]}-v1"
  local seed_dir
  seed_dir="$(vm_seed_dir "$idx")"
  mkdir -p "$seed_dir"

  local pubkey
  pubkey="$(cat "$LAB_SSH_KEY.pub")"
  local created="${LAB_CREATED_AT:-$(date -u +%Y-%m-%dT%H:%M:%SZ)}"

  python3 "$LAB_VM_DIR/lib/render_cloud_init.py" \
    "$(cloud_init_template user-data)" "$seed_dir/user-data" \
    "HOSTNAME=$hostname" "FQDN=$fqdn" "IP=$ip" "LAB_NAME=$LAB_NAME" \
    "ROLE=$role" "CREATED_AT=$created" "SSH_PUBKEY=$pubkey" \
    "INSTANCE_ID=$instance_id" "MARKER=$LAB_MARKER" "SSH_USER=$LAB_SSH_USER"

  python3 "$LAB_VM_DIR/lib/render_cloud_init.py" \
    "$(cloud_init_template meta-data)" "$seed_dir/meta-data" \
    "INSTANCE_ID=$instance_id" "HOSTNAME=$hostname"

  python3 "$LAB_VM_DIR/lib/render_cloud_init.py" \
    "$(cloud_init_template network)" "$seed_dir/network-config" \
    "MAC_LAN=${VM_MAC_LAN[$idx]}" "MAC_WAN=${VM_MAC_WAN[$idx]}" \
    "IP=$ip" "GATEWAY=$LAB_HOST_IP"

  build_seed_iso "$idx"
}

build_seed_iso() {
  local idx="$1"
  local seed_dir iso
  seed_dir="$(vm_seed_dir "$idx")"
  iso="$(vm_seed_iso "$idx")"

  if [[ -f "$iso" ]] && [[ "$iso" -nt "$seed_dir/user-data" ]] \
    && [[ "$iso" -nt "$seed_dir/meta-data" ]] && [[ "$iso" -nt "$seed_dir/network-config" ]]; then
    return 0
  fi

  local tool=""
  if command -v xorriso >/dev/null 2>&1; then
    tool="xorriso"
  elif command -v genisoimage >/dev/null 2>&1; then
    tool="genisoimage"
  elif command -v mkisofs >/dev/null 2>&1; then
    tool="mkisofs"
  else
    die "no ISO builder found; install libisoburn (xorriso) or cdrtools (mkisofs)"
  fi

  local tmp
  tmp="$iso.part"
  rm -f "$tmp"
  case "$tool" in
    xorriso)
      xorriso -as mkisofs -quiet -volid cidata -joliet -rock -output "$tmp" "$seed_dir" >/dev/null
      ;;
    genisoimage)
      genisoimage -quiet -volid cidata -joliet -rock -o "$tmp" "$seed_dir" >/dev/null
      ;;
    mkisofs)
      mkisofs -quiet -volid cidata -joliet -rock -o "$tmp" "$seed_dir" >/dev/null
      ;;
  esac
  mv -f "$tmp" "$iso"
  chmod 600 "$iso"
  info "cloud-init seed ready for $(vm_name "$idx") ($(du -h "$iso" | awk '{print $1}'))"
}

render_all_cloud_init() {
  local idx
  for idx in "${!VM_NAMES[@]}"; do
    render_cloud_init "$idx"
  done
}
