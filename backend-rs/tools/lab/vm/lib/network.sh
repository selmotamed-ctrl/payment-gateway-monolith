# shellcheck shell=bash
# Host-side L2 networking. Socket mode needs no privileges; bridge mode does.

host_wan_if() {
  ip route show default 2>/dev/null | awk '{print $5; exit}'
}

bridge_setup() {
  [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]] || return 0
  [[ "$(id -u)" -eq 0 ]] || die "bridge_setup must run as root"
  require_cmd ip

  if ! ip link show "$LAB_BRIDGE" >/dev/null 2>&1; then
    ip link add name "$LAB_BRIDGE" type bridge
    info "created bridge $LAB_BRIDGE"
  fi
  local bridge_addrs
  bridge_addrs="$(ip addr show dev "$LAB_BRIDGE")"
  if ! grep -q " ${LAB_HOST_IP}/" <<<"$bridge_addrs"; then
    ip addr add "${LAB_HOST_IP}/24" dev "$LAB_BRIDGE"
  fi
  ip link set "$LAB_BRIDGE" up

  local idx tap
  for idx in "${!VM_NAMES[@]}"; do
    tap="$(vm_tap_name "$idx")"
    if ! ip link show "$tap" >/dev/null 2>&1; then
      ip tuntap add dev "$tap" mode tap
      info "created tap $tap"
    fi
    ip link set "$tap" master "$LAB_BRIDGE" up
  done

  if [[ "${LAB_NET_ONLINE:-0}" == "1" ]]; then
    bridge_nat_on
  fi
}

bridge_nat_on() {
  [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]] || return 0
  [[ "$(id -u)" -eq 0 ]] || die "bridge NAT must run as root"
  local wan
  wan="$(host_wan_if)"
  [[ -n "$wan" ]] || die "no default route: cannot enable internet for the bridge"
  if ! command -v iptables >/dev/null 2>&1; then
    warn "iptables is not installed; bridge guests will have no internet"
    return 0
  fi
  local original
  original="$(cat /proc/sys/net/ipv4/ip_forward 2>/dev/null || echo 0)"
  if [[ ! -f "$LAB_STATE_DIR/ip-forward-original" ]]; then
    printf '%s\n' "$original" >"$LAB_STATE_DIR/ip-forward-original"
    chmod 600 "$LAB_STATE_DIR/ip-forward-original"
  fi
  sysctl -q -w net.ipv4.ip_forward=1

  iptables -t nat -C POSTROUTING -s "${LAB_LAN_PREFIX}.0/24" ! -d "${LAB_LAN_PREFIX}.0/24" -o "$wan" -j MASQUERADE 2>/dev/null \
    || iptables -t nat -A POSTROUTING -s "${LAB_LAN_PREFIX}.0/24" ! -d "${LAB_LAN_PREFIX}.0/24" -o "$wan" -j MASQUERADE
  iptables -C FORWARD -i "$LAB_BRIDGE" -o "$wan" -j ACCEPT 2>/dev/null \
    || iptables -A FORWARD -i "$LAB_BRIDGE" -o "$wan" -j ACCEPT
  iptables -C FORWARD -i "$wan" -o "$LAB_BRIDGE" -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT 2>/dev/null \
    || iptables -A FORWARD -i "$wan" -o "$LAB_BRIDGE" -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT
  info "bridge internet enabled via $wan (NAT); disable with ./net.sh off or ./down.sh"
}

bridge_nat_off() {
  [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]] || return 0
  [[ "$(id -u)" -eq 0 ]] || return 0
  local wan
  wan="$(host_wan_if)"
  if [[ -n "$wan" ]] && command -v iptables >/dev/null 2>&1; then
    iptables -t nat -D POSTROUTING -s "${LAB_LAN_PREFIX}.0/24" ! -d "${LAB_LAN_PREFIX}.0/24" -o "$wan" -j MASQUERADE 2>/dev/null || true
    iptables -D FORWARD -i "$LAB_BRIDGE" -o "$wan" -j ACCEPT 2>/dev/null || true
    iptables -D FORWARD -i "$wan" -o "$LAB_BRIDGE" -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT 2>/dev/null || true
  fi
  if [[ -f "$LAB_STATE_DIR/ip-forward-original" ]]; then
    sysctl -q -w "net.ipv4.ip_forward=$(cat "$LAB_STATE_DIR/ip-forward-original")" || true
    rm -f "$LAB_STATE_DIR/ip-forward-original"
  fi
}

bridge_teardown() {
  [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]] || return 0
  [[ "$(id -u)" -eq 0 ]] || die "bridge teardown needs root: sudo $0 --destroy"
  bridge_nat_off
  local idx tap
  for idx in "${!VM_NAMES[@]}"; do
    tap="$(vm_tap_name "$idx")"
    if ip link show "$tap" >/dev/null 2>&1; then
      ip link set "$tap" down || true
      ip link delete "$tap" type tap || true
    fi
  done
  if ip link show "$LAB_BRIDGE" >/dev/null 2>&1; then
    ip link set "$LAB_BRIDGE" down || true
    ip link delete "$LAB_BRIDGE" type bridge || true
    info "removed bridge $LAB_BRIDGE"
  fi
}

network_up() {
  if [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]]; then
    bridge_setup
  else
    [[ "$LAB_MCAST" =~ ^[0-9.]+:[0-9]+$ ]] || die "LAB_MCAST must be HOST:PORT (got '$LAB_MCAST')"
  fi
}

network_down() {
  if [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]]; then
    bridge_teardown
  fi
}
