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
#
# Set PGCTL_BUILD_PROFILE=fast-deploy for `pgctl up --fast`: the fast-deploy profile uses
# opt-level=0, no LTO and incremental builds, so a rustc job needs ~1 GiB instead of ~2 GiB and
# the safe parallelism roughly doubles on 4-8 GiB laptops.
set -euo pipefail

profile="${PGCTL_BUILD_PROFILE:-release}"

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

# Under 16 GiB available the fat-LTO / one-codegen-unit release profile serialises codegen and
# dominated every build (4m12s for pgctl on a 12-vCPU / 14 GiB local host). Thin LTO with 16
# codegen units cut that to ~1m25s while keeping good runtime optimisation. The pinned stable
# toolchain does not accept `-Zthreads` / `--jobs-frontend`; forcing RUSTC_BOOTSTRAP=1 with
# -Zthreads=8 was measured at 152s vs 86s and rebuilt path dependencies, so it is intentionally
# not used. Parallelism comes from Cargo jobs plus parallel codegen units.
degrade_lto=0
if [ "${profile}" != "fast-deploy" ] && [ "${mem_kb}" -lt 16777216 ]; then
  degrade_lto=1
fi
if [ "${profile}" = "fast-deploy" ]; then
  # opt-level=0 + no LTO + incremental: ~1 GiB per rustc job.
  per_job_kb=1048576
elif [ "${mem_kb}" -lt 4194304 ]; then
  # Tiny hosts stay conservative even with thin LTO.
  per_job_kb=2097152
elif [ "${degrade_lto}" -eq 1 ]; then
  # Thin-LTO / 16 codegen-unit crates need roughly 1.5 GiB per concurrent rustc job.
  per_job_kb=1572864
else
  # fat LTO + one codegen unit: ~2 GiB per concurrent job.
  per_job_kb=2097152
fi
jobs=$((mem_kb / per_job_kb))
[ "${jobs}" -ge 1 ] || jobs=1
[ "${jobs}" -le "${cpus}" ] || jobs="${cpus}"

if [ -z "${CARGO_BUILD_JOBS:-}" ]; then
  echo "export CARGO_BUILD_JOBS=${jobs}"
fi

if [ "${profile}" = "fast-deploy" ]; then
  # The named profile already pins opt-level=0, debug=0, lto=false, codegen-units=256 and
  # incremental=true. Cargo ignores `CARGO_PROFILE_RELEASE_*` overrides for it, so do not emit
  # any. `pgctl` sets CARGO_INCREMENTAL itself for the Rust fast-deploy build.
  :
else
  if [ "${degrade_lto}" -eq 1 ]; then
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
overlap_budget_kb=$(( jobs * per_job_kb + portal * 3145728 + 2097152 ))
if [ "${mem_kb}" -lt "${overlap_budget_kb}" ]; then
  echo "export PGCTL_BUILD_CONCURRENT=0"
else
  echo "export PGCTL_BUILD_CONCURRENT=1"
fi
