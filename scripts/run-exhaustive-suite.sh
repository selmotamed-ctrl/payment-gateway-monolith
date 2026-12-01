#!/usr/bin/env bash
#
# Master runner for the verification blueprint.
#
#   ./scripts/run-exhaustive-suite.sh            # run every suite
#   ./scripts/run-exhaustive-suite.sh --deploy   # run every suite, then start locally
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

DEPLOY=0
for argument in "$@"; do
  case "$argument" in
    --deploy) DEPLOY=1 ;;
    *) echo "Unknown option: $argument" >&2; exit 2 ;;
  esac
done

step() {
  printf '\n\033[1;36m== %s ==\033[0m\n' "$1"
}

step "Project design consistency"
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts

step "Rust workspace format, clippy, policy, docs and tests"
(
  cd backend-rs
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo deny check
  cargo test --workspace
  sha256sum -c tests/golden-vectors/MANIFEST.sha256
  cargo run -p core-rs -- migrate lint
  cargo run -p core-rs -- routes check
)

step "@pg/ui design system, portals & tests"
bun run ui:audit
bun run ui:icons:check
bun run ui:typecheck
bun run ui:test
for portal in admin-front merchant-front checkout-front fake-rails-front; do
  (cd "$portal" && bun run build)
done
(cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build)
(cd uat-studio && bun test && bun run build)

if [[ -n "${DATABASE_URL:-}" ]]; then
  step "Database schema & codegen verification"
  (
    cd backend-rs
    cargo run -p core-rs -- migrate status --check
    cargo run -p core-rs -- schema check-sql-objects --strict
    cargo run -p core-rs -- schema snapshot --check
    cargo run -p core-rs -- schema codegen --check
  )
fi

if [[ "${E2E_LIVE:-0}" == "1" ]]; then
  step "Live stack verification"
  bun backend-rs/tools/live/run.ts
  (cd tests && bunx playwright test -c playwright.exhaustive.config.ts)
fi

if [[ "$DEPLOY" == "1" ]]; then
  step "Local deployment"
  exec ./scripts/deploy-localhost.sh
fi

echo
echo "All verification suites completed cleanly."
