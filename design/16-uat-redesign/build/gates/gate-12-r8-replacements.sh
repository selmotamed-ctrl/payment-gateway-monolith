#!/usr/bin/env bash
# Gate 12 — R8 replacement tests: SERVER_PDF 501, live-PG outbox read-model, route contract,
# planner expected plan, renamed contract tests, money/backup/std parity behaviour, schema gates,
# frozen golden manifest.
# Procedural limit (documented in coverage C-62 and WP-16): named replacement tests and the
# structured OUTBOX_READ_MODEL_PG_OK marker are builder-authored; this gate attests the tests ran
# against scratch PostgreSQL and printed the exact marker after their SQL/rollback assertions and
# scans the source, but it is not independent proof of SQL semantics.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 12: R8 replacement tests =="

missing=0
for f in \
  backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs \
  backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs \
  backend-rs/bins/core-rs/tests/route_contract.rs \
  backend-rs/crates/pg-deploy-plan/tests/planner_expected_plan.rs \
  backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.env \
  backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.plan.json \
  backend-rs/crates/pg-guard/tests/resolver_contract.rs \
  backend-rs/crates/pg-report-engine/tests/spec_hash_contract.rs \
  backend-rs/crates/pg-spec-importer/tests/schema_issue_contract.rs \
  backend-rs/crates/pg-spec-importer/tests/transcript_golden.rs; do
  if [ -f "$f" ]; then
    pass "replacement file exists: $f"
  else
    fail "missing replacement file: $f"
    missing=1
  fi
done
if [ "$missing" -eq 1 ]; then
  finish
fi

require_grep 'admin_server_pdf_render_mode_returns_501_server_pdf_not_configured' \
  backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs 'admin SERVER_PDF 501 DB-backed handler test exists'
require_grep 'merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured' \
  backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs 'merchant SERVER_PDF 501 DB-backed handler test exists'
require_grep 'SERVER_PDF_NOT_CONFIGURED' \
  backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs 'admin SERVER_PDF 501 assertion marker'
require_grep 'SERVER_PDF_NOT_CONFIGURED' \
  backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs 'merchant SERVER_PDF 501 assertion marker'
require_grep 'REQUIRE_DB_TESTS' \
  backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs 'admin report DB helper is strict under REQUIRE_DB_TESTS=1'
require_grep 'REQUIRE_DB_TESTS' \
  backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs 'merchant report DB helper is strict under REQUIRE_DB_TESTS=1'
require_grep 'REQUIRE_DB_TESTS' \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs 'outbox read-model test has its own strict DB helper'
require_grep 'apply_attempt_read_model_deltas' \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs 'outbox read-model test calls projection helper'
require_grep 'rm_merchant_daily_stats' \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs 'outbox read-model test asserts merchant read-model rows'
require_grep 'rm_route_daily_volumes' \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs 'outbox read-model test asserts route read-model rows'
require_grep 'rollback' \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs 'outbox read-model test rolls back its transaction'
require_grep 'OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2' \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs 'outbox read-model test has exact structured completion marker'
require_grep 'relay_transaction_updates_merchant_and_route_read_models' \
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs 'outbox read-model live-PG test exists'
require_grep 'mounted_routes_are_unique_and_match_the_route_policy' \
  backend-rs/bins/core-rs/tests/route_contract.rs 'Rust-owned route contract test exists'
require_grep 'imported_example_env_projects_the_expected_services' \
  backend-rs/crates/pg-deploy-plan/tests/planner_expected_plan.rs 'planner expected-plan test exists'

DB_URL="${GATE_DATABASE_URL:-${DATABASE_URL:-}}"
if [ -z "$DB_URL" ]; then
  if bash "$GATES_DIR/test-env.sh" setup; then
    # shellcheck disable=SC1091
    source /tmp/opencode/uat-test-env/env.sh
    DB_URL="$DATABASE_URL"
  else
    fail "DATABASE_URL (or GATE_DATABASE_URL) is required and scratch test PostgreSQL/Redis setup failed"
    finish
  fi
fi
export DATABASE_URL="$DB_URL"
export PG_TEST_DATABASE_URL="${PG_TEST_DATABASE_URL:-$DB_URL}"
export REQUIRE_DB_TESTS=1
export EXECUTION_PLANE="${EXECUTION_PLANE:-LIVE}"

run_one() {
  local label="$1"; shift
  local out rc
  out="$(cd "$REPO_ROOT/backend-rs" && "$@" 2>&1)"
  rc=$?
  if [ "$rc" -eq 0 ] && echo "$out" | grep -Eq '[1-9][0-9]* passed' && ! echo "$out" | grep -Eq '[1-9][0-9]* (failed|ignored)' ; then
    pass "$label"
  else
    fail "$label (exit $rc; expected at least 1 passed and 0 failed/ignored)"
    echo "$out" | tail -n 14 | sanitize
  fi
  LAST_OUT="$out"
}

run_cmd() {
  local label="$1"; shift
  local out rc
  out="$(cd "$REPO_ROOT" && "$@" 2>&1)"
  rc=$?
  if [ "$rc" -eq 0 ]; then
    pass "$label"
  else
    fail "$label (exit $rc)"
    echo "$out" | tail -n 12 | sanitize
  fi
  LAST_OUT="$out"
}

run_one "admin SERVER_PDF 501 test" \
  cargo test -q -p core-rs --lib admin_server_pdf_render_mode_returns_501_server_pdf_not_configured
run_one "merchant SERVER_PDF 501 test" \
  cargo test -q -p core-rs --lib merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured
run_one "outbox read-model live-PG test" \
  cargo test -q -p pg-workers --test outbox_read_model_pg -- --nocapture
OUTBOX_MARKER='OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2'
if echo "$LAST_OUT" | grep -qF "$OUTBOX_MARKER"; then
  pass "outbox read-model live-PG test executed its assertions and printed the exact structured state summary"
else
  fail "outbox read-model live-PG test did not print exact structured marker '$OUTBOX_MARKER' (run with --nocapture after real SQL assertions and rollback)"
fi
run_one "route_contract" cargo test -q -p core-rs --test route_contract
run_one "planner_expected_plan" cargo test -q -p pg-deploy-plan --test planner_expected_plan
run_one "resolver_contract" cargo test -q -p pg-guard --test resolver_contract
run_one "spec_hash_contract" cargo test -q -p pg-report-engine --test spec_hash_contract
run_one "schema_issue_contract" cargo test -q -p pg-spec-importer --test schema_issue_contract
run_one "transcript_golden" cargo test -q -p pg-spec-importer --test transcript_golden

# Money/backup/storage parity behaviour tests (not just string markers).
run_one "ledger parity repair behaviour" cargo test -q -p pg-ledger --lib parity
run_one "backup object-storage manifest parity behaviour" cargo test -q -p backup-daemon-rs --lib parity_requires_an_exact_active_set

# Schema / route / migration gates invoked by C-62 (project-design checks run in gate-06).
run_one_cmd() {
  local label="$1"; shift
  local out rc
  out="$(cd "$REPO_ROOT/backend-rs" && "$@" 2>&1)"
  rc=$?
  if [ "$rc" -eq 0 ]; then
    pass "$label"
  else
    fail "$label (exit $rc)"
    echo "$out" | tail -n 12 | sanitize
  fi
}
run_one_cmd "core-rs migrate lint" cargo run -q -p core-rs -- migrate lint
run_one_cmd "core-rs routes check" cargo run -q -p core-rs -- routes check
run_one_cmd "core-rs schema snapshot --check" cargo run -q -p core-rs -- schema snapshot --check
run_one_cmd "core-rs schema codegen --check" cargo run -q -p core-rs -- schema codegen --check
run_one_cmd "core-rs schema check-sql-objects --strict" cargo run -q -p core-rs -- schema check-sql-objects --strict
man="$(cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256 2>&1)"
if [ "$?" -eq 0 ]; then
  pass "frozen golden-vector MANIFEST.sha256 intact"
else
  fail "frozen golden-vector MANIFEST.sha256 changed"
fi

finish
