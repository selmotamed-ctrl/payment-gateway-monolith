#!/usr/bin/env bash
#
# Storage-engine regression and benchmark runner (`backend-rs`).
#
# Exercises PostgreSQL 18 storage tests (partitioned journal writes, gl_account_shards,
# outbox_events, audit/log databases, live migration/seed checks) and Redis velocity.
#
#   DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
#     ./scripts/run-benchmarks.sh
#
# Optional:
#   STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379
#   BENCHMARK_FILTER=<test-filter>
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT/backend-rs"

if [[ -z "${DATABASE_URL:-}" && -z "${POSTGRES_TEST_DATABASE_URL:-}" && -z "${STORAGE_TEST_DATABASE_URL:-}" ]]; then
  echo "Set DATABASE_URL, POSTGRES_TEST_DATABASE_URL or STORAGE_TEST_DATABASE_URL." >&2
  exit 2
fi

export REQUIRE_DB_TESTS="${REQUIRE_DB_TESTS:-1}"
FILTER_ARGS=()
if [[ -n "${BENCHMARK_FILTER:-}" ]]; then
  FILTER_ARGS=("$BENCHMARK_FILTER")
fi

echo "== pg-db live storage & pool suite =="
cargo test --release -p pg-db --test live_pg -- "${FILTER_ARGS[@]}"

echo
echo "== pg-ledger live double-entry & shard suite =="
cargo test --release -p pg-ledger --test live_pg -- "${FILTER_ARGS[@]}"

echo
echo "== core-rs live migration, seed & ledger suite =="
cargo test --release -p core-rs --test migrate_pg --test seed_base_db --test admin_ledger -- "${FILTER_ARGS[@]}"

echo
echo "Storage regression suites completed."
