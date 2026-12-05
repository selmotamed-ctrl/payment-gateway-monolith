#!/usr/bin/env bash
# Print memory-safe Rust/portal build settings for the current machine.
#
# Usage:
#   eval "$(bash scripts/adaptive-cargo-env.sh)"
#
# The workspace release profile uses fat LTO and one codegen unit, which is fast at runtime but
# can exhaust a small WSL/CI machine. This script caps rustc jobs by available memory, degrades
# to thin LTO / 16 codegen units on low-memory hosts, and reports safe portal-build concurrency.
# Explicit CARGO_BUILD_JOBS / CARGO_PROFILE_RELEASE_* values win.
set -euo pipefail

mem_kb="${PGCTL_MEM_AVAILABLE_KB:-}"
if [ -z "${mem_kb}" ]; then
  mem_kb="$(awk '/^MemAvailable:/{print $2; exit}' /proc/meminfo 2>/dev/null || true)"
fi
if [ -z "${mem_kb}" ] || ! [ "${mem_kb}" -gt 0 ] 2>/dev/null; then
  # Unknown host: stay conservative. A 4 GiB budget permits two rustc jobs.
  mem_kb=4194304
fi

cpus="${PGCTL_CPU_COUNT:-}"
if [ -z "${cpus}" ]; then
  cpus="$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)"
fi
case "${cpus}" in
  ''|*[!0-9]*) cpus=2 ;;
esac
[ "${cpus}" -ge 1 ] || cpus=1

# rustc/linker need roughly 2 GiB per concurrent job at this workspace's release profile.
jobs=$((mem_kb / 2097152))
[ "${jobs}" -ge 1 ] || jobs=1
[ "${jobs}" -le "${cpus}" ] || jobs="${cpus}"

if [ -z "${CARGO_BUILD_JOBS:-}" ]; then
  echo "export CARGO_BUILD_JOBS=${jobs}"
fi

# Below ~12 GiB available, fat LTO + codegen-units=1 is the main OOM risk.
if [ "${mem_kb}" -lt 12582912 ]; then
  if [ -z "${CARGO_PROFILE_RELEASE_LTO:-}" ]; then
    echo "export CARGO_PROFILE_RELEASE_LTO=thin"
  fi
  if [ -z "${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-}" ]; then
    echo "export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16"
  fi
fi
# The deploy strips the binaries anyway; line tables only slow the link and enlarge the cache.
if [ -z "${CARGO_PROFILE_RELEASE_DEBUG:-}" ]; then
  echo "export CARGO_PROFILE_RELEASE_DEBUG=0"
fi

# Each Vite/rolldown portal build can use ~3 GiB. This is an upper bound, not a target.
portal=$((mem_kb / 3145728))
[ "${portal}" -ge 1 ] || portal=1
[ "${portal}" -le 6 ] || portal=6
echo "export PGCTL_PORTAL_BUILD_PARALLEL=${portal}"

# Run Rust and portal builds sequentially unless the two independently sized budgets plus a
# 2 GiB safety margin actually fit in available memory. `jobs` and `portal` are upper bounds, so
# comparing them separately to `mem_kb` is not enough; a 16 GiB runner would otherwise overlap
# eight rustc jobs with five Vite builds and invite an OOM kill.
overlap_budget_kb=$(( jobs * 2097152 + portal * 3145728 + 2097152 ))
if [ "${mem_kb}" -lt "${overlap_budget_kb}" ]; then
  echo "export PGCTL_BUILD_CONCURRENT=0"
else
  echo "export PGCTL_BUILD_CONCURRENT=1"
fi
