#!/usr/bin/env bash
set -Eeuo pipefail
# Install the host packages the lab needs. Run once on the KVM host.
# Arch is the reference target; Debian/Ubuntu hosts get the equivalent names.

if command -v pacman >/dev/null 2>&1; then
  sudo pacman -S --needed --noconfirm \
    qemu-system-x86 qemu-img libisoburn openssh curl python
elif command -v apt-get >/dev/null 2>&1; then
  sudo apt-get update
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y \
    qemu-system-x86 qemu-utils xorriso openssh-client curl python3
else
  echo "unsupported host: install qemu-system-x86_64, qemu-img, xorriso, ssh and python3 manually" >&2
  exit 1
fi

sudo modprobe kvm_intel 2>/dev/null || sudo modprobe kvm_amd 2>/dev/null || true
if [[ ! -e /dev/kvm ]]; then
  echo "ERROR: /dev/kvm is still missing; enable VT-x/AMD-V in firmware and load kvm_intel/kvm_amd" >&2
  exit 1
fi
if [[ ! -r /dev/kvm || ! -w /dev/kvm ]]; then
  echo "Add $USER to the kvm group, then log out and back in:"
  echo "  sudo usermod -aG kvm $USER"
  exit 1
fi

echo "host dependencies OK:"
qemu-system-x86_64 --version | head -n1
qemu-img --version | head -n1
for tool in xorriso genisoimage mkisofs; do
  if command -v "$tool" >/dev/null 2>&1; then
    echo "ISO builder: $tool"
    break
  fi
done
