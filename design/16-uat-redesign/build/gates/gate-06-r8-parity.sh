#!/usr/bin/env bash
# Gate 06 — R8 boundary: migration-parity artifacts removed, replacements present, money parity kept.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 06: R8 migration-parity removal boundary =="

BANNED_PATHS=(
  backend-rs/PARITY.md
  backend-rs/DEVIATIONS.md
  backend-rs/IMPLEMENTATION_TRACKER.md
  backend-rs/tests/parity
  backend-rs/tests/parity-fixtures
  backend-rs/crates/pg-deploy-plan/tests/planner_parity.rs
  backend-rs/crates/pg-guard/tests/resolver_parity.rs
  backend-rs/crates/pg-report-engine/tests/spec_hash_parity.rs
  backend-rs/crates/pg-spec-importer/tests/schema_parity.rs
  backend-rs/crates/pg-spec-importer/tests/transcript_parity.rs
  backend-rs/bins/core-rs/tests/inventory_parity.rs
  backend-rs/bins/pgctl/src/cutover.rs
  backend-rs/bins/pgctl/src/commands_cutover.rs
  backend-rs/bins/pgctl/src/cutover
  backend-rs/crates/pg-upstream/src/shadow.rs
  scripts/dev-cutover-to-rust.sh
  docs/runbooks/dev-cutover-to-rust.md
  design/14-rust-port
  uat-studio/catalog/types.ts
  uat-studio/catalog/coverage.ts
  uat-studio/catalog/index.ts
  uat-studio/catalog/acts-01-04.ts
  uat-studio/catalog/acts-05-06.ts
  uat-studio/catalog/act-07-integration.ts
  uat-studio/catalog/acts-08-11.ts
  uat-studio/catalog/acts-12-15.ts
  uat-studio/catalog/act-16-evolution.ts
  uat-studio/catalog/acts-17-18.ts
  uat-studio/server/db.ts
  uat-studio/server/dataControl.ts
  uat-studio/server/parityRunner.ts
  uat-studio/server/stackProbe.ts
  uat-studio/test/catalog.test.ts
  uat-studio/test/server.test.ts
  uat-studio/web/src/views/DashboardView.ts
  uat-studio/web/src/views/StoryView.ts
  uat-studio/web/src/views/DataLabView.ts
  uat-studio/web/src/views/CoverageView.ts
  uat-studio/web/src/views/ExportView.ts
)
for p in "${BANNED_PATHS[@]}"; do
  require_absent "$p"
done

REQUIRED_PATHS=(
  backend-rs/bins/core-rs/tests/route_contract.rs
  backend-rs/crates/pg-deploy-plan/tests/planner_expected_plan.rs
  backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.env
  backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.plan.json
  backend-rs/crates/pg-guard/tests/resolver_contract.rs
  backend-rs/crates/pg-report-engine/tests/spec_hash_contract.rs
  backend-rs/crates/pg-spec-importer/tests/schema_issue_contract.rs
  backend-rs/crates/pg-spec-importer/tests/transcript_golden.rs
  backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs
  uat-studio/catalog/l5/index.ts
  uat-studio/server/http.ts
  uat-studio/server/session.ts
  uat-studio/server/store.ts
  uat-studio/server/redact.ts
  uat-studio/server/credentials.ts
  uat-studio/server/datalab/actions.ts
  uat-studio/server/verifiers/registry.ts
)
for p in "${REQUIRED_PATHS[@]}"; do
  require_file "$p"
done

scan_absent_content() {
  local label="$1" pattern="$2"; shift 2
  local out
  out="$(grep -RInE -- "$pattern" "$@" 2>/dev/null | head -n 12)" || true
  if [ -z "$out" ]; then
    pass "$label"
  else
    fail "$label ($(echo "$out" | wc -l) match(es) shown below)"
    echo "$out" | sanitize
  fi
}

scan_absent_content "UAT active source has no parity/old strings" \
  'RustParityStatus|RUST_501|RUST-501|kind:[[:space:]]*"PARITY"|deviationIds|rustParity|compareRunsParity|parityRunner|RUST_DEVIATIONS|AML & Compliance|DEV-[0-9]{3}|18[- ]acts|80[- ]steps|550[- ]checks|27 data lab|localhost:5101|localhost:5102|localhost:5103|localhost:5104' \
  --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=test \
  uat-studio/server uat-studio/catalog uat-studio/web/src uat-studio/README.md uat-studio/package.json

scan_absent_content "backend source/blueprints have no removed parity/cutover artifacts" \
  'PARITY\.md|DEVIATIONS\.md|IMPLEMENTATION_TRACKER\.md|dev-cutover-to-rust|inventory_parity|planner_parity|resolver_parity|spec_hash_parity|schema_parity|transcript_parity|pg-upstream::shadow|commands_cutover|pgctl cutover|shadow::|design/14-rust-port' \
  --exclude-dir=target --exclude-dir=reports --exclude-dir=golden-vectors \
  backend-rs

# Live-runner parity ledger fields are migration-parity artifacts, but real money/backup parity
# constants (BALANCE_PARITY_QUERY, LEDGER_SHARD_PARITY_MISMATCH, OBJECT_STORAGE_BACKUP_PARITY_ERROR)
# must stay. Scan the live tools directory for its own parity-ledger vocabulary only.
scan_absent_content "backend live-runner tools have no parity-ledger vocabulary" \
  'PARITY_[A-Z]|parityLedger|parityManifest|paritySummary|parity-fixtures|tools/parity' \
  backend-rs/tools/live

for bp in \
  backend-rs/bins/core-rs/blueprint.md \
  backend-rs/bins/admin-edge/blueprint.md \
  backend-rs/bins/merchant-edge/blueprint.md \
  backend-rs/bins/checkout-edge/blueprint.md \
  backend-rs/bins/fake-rails-rs/blueprint.md \
  backend-rs/bins/pgctl/blueprint.md \
  backend-rs/bins/backup-daemon-rs/blueprint.md \
  admin-front/blueprint.md \
  merchant-front/blueprint.md \
  checkout-front/blueprint.md \
  fake-rails-front/blueprint.md; do
  if [ ! -f "$bp" ]; then
    fail "generated blueprint missing: $bp (run bun scripts/project-design/build.ts)"
  elif grep -qE 'PARITY\.md|DEVIATIONS\.md|IMPLEMENTATION_TRACKER\.md|pgctl cutover|inventory_parity|design/14-rust-port' "$bp"; then
    fail "generated blueprint still contains removed parity wording: $bp (update project-design/parts and regenerate)"
  else
    pass "generated blueprint clean: $bp"
  fi
done

scan_absent_content "docs have no removed parity/cutover artifacts" \
  'PARITY\.md|DEVIATIONS\.md|IMPLEMENTATION_TRACKER\.md|dev-cutover-to-rust|inventory_parity|planner_parity|resolver_parity|spec_hash_parity|schema_parity|transcript_parity|pg-upstream::shadow|commands_cutover|pgctl cutover|design/14-rust-port|shadow module' \
  docs

scan_absent_content "project-design parts have no removed parity/cutover artifacts" \
  'PARITY\.md|DEVIATIONS\.md|IMPLEMENTATION_TRACKER\.md|dev-cutover-to-rust|inventory_parity|planner_parity|resolver_parity|spec_hash_parity|schema_parity|transcript_parity|pg-upstream::shadow|commands_cutover|pgctl cutover|design/14-rust-port' \
  project-design/parts

# Positive boundaries that must remain.
require_grep '"tsOrigin"' backend-rs/bins/core-rs/routes-policy.json 'route policy provenance tsOrigin retained'
require_grep 'enum ImplKind' backend-rs/crates/pg-deploy-config/src/model.rs 'ImplKind compatibility enum retained'
require_grep 'ShardVerifyStatus::Parity' backend-rs/crates/pg-ledger/src/reads.rs 'ledger shard parity status retained'
require_grep 'verify_manifest_parity' backend-rs/bins/backup-daemon-rs/src/drill.rs 'backup manifest parity check retained'
if grep -q 'pub mod shadow' backend-rs/crates/pg-upstream/src/lib.rs 2>/dev/null; then
  fail "pg-upstream lib.rs still declares shadow module"
else
  pass "pg-upstream shadow module removed from lib.rs"
fi

if grep -q 'Cutover' backend-rs/bins/pgctl/src/cli.rs 2>/dev/null; then
  fail "pgctl cli.rs still exposes Cutover"
else
  pass "pgctl Cutover CLI variant removed"
fi

man="$(cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256 2>&1)"
rc=$?
if [ "$rc" -eq 0 ]; then
  pass "frozen golden-vector MANIFEST.sha256 intact ($(echo "$man" | wc -l) files)"
else
  fail "golden-vector MANIFEST.sha256 check failed"
  echo "$man" | tail -n 8
fi

# Generated project-design artifacts must be current with all updated parts and blueprints.
out="$(bun scripts/project-design/build.ts --check 2>&1)"
if [ $? -eq 0 ]; then
  pass "project-design build --check (all generated artifacts and 11 blueprints current)"
else
  fail "project-design build --check failed (run bun scripts/project-design/build.ts after editing parts)"
  echo "$out" | tail -n 12 | sanitize
fi
out="$(bun scripts/project-design/check.ts 2>&1)"
if [ $? -eq 0 ]; then
  pass "project-design check.ts passes"
else
  fail "project-design check.ts failed"
  echo "$out" | tail -n 12 | sanitize
fi

finish
