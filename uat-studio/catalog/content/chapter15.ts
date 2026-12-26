import type { StepContent } from "../types.ts";

export const CHAPTER15_CONTENT: Record<string, StepContent> = {
  "act18-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["golden-vector", "migration", "verification-runner"],
    optionalDataLab: [],
    behindTheScenes: [
      "vr-verify-golden verifies all 55 files in backend-rs/tests/golden-vectors/MANIFEST.sha256; vr-verify-route-contract checks all 672 routes in routes-policy.json; vr-verify-codegen checks PostgreSQL catalog parity against pg-types.",
      "core-rs migrate lint guards new SQL migrations against unsafe DDL before deployment.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health before contract audit",
      description: "Confirms deployed services are healthy.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "three-packaged-runners", label: "I ran vr-verify-golden (55 files), vr-verify-route-contract (672 routes), and vr-verify-codegen on /signoff." },
      { id: "evolution-and-lint", label: "I checked vr-evolution-e2e preflight/run status and core-rs migrate lint." },
    ],
    failureHints: [
      { symptom: "vr-evolution-e2e reports preflight failure on /signoff.", fix: "Record honestly when UAT_EVOLUTION_TEST_DATABASE_URL or the packaged test binary is not installed on this test host." },
      { symptom: "vr-verify-route-contract fails after adding a route.", fix: "Run core-rs routes export --out routes-policy.json and commit the updated policy." },
    ],
    engineeringReference: {
      title: "Codegen, Route Contract, Migration Lint & 55 Golden Vectors",
      lines: [
        "CLI & crate: core-rs schema, core-rs routes (export|check), core-rs migrate, pg-types.",
        "Artifacts: Golden vectors MANIFEST.sha256 (55 files), core-rs routes-policy.json (672 routes).",
        "Runners: vr-verify-route-contract, vr-verify-golden, vr-verify-codegen, vr-evolution-e2e.",
      ],
    },
  },
  "act18-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["mtls", "backup"],
    optionalDataLab: [],
    behindTheScenes: [
      "pgctl compiles desired infrastructure state via pg-deploy-config and pg-deploy-plan, signs/verifies release bundles with minisign, arms a 60-second firewall auto-revert timer, and keeps secrets out of argv.",
      "pgctl up --fast is hard-forbidden when ENVIRONMENT=production and cannot be combined with --fresh, --force-fresh, or --rotate-certs.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify deployed stack health",
      description: "Confirms deployed services managed by pgctl are healthy.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "pgctl-readonly-checks", label: "I audited all 30 pgctl commands and verified read-only config/pki/secrets/firewall/plan checks." },
      { id: "fast-and-admin-guards", label: "I confirmed --fast is forbidden in production, ops vault-rewrap defaults to dry-run, and core-rs admin reads passwords from env only." },
    ],
    failureHints: [
      { symptom: "pgctl preflight or up stops with missing prerequisite.", fix: "Supply the missing credential, PKI bundle, or state backup passphrase; never bypass safety gates or pass --skip-* flags." },
    ],
    engineeringReference: {
      title: "pgctl Full Lifecycle CLI (30 Commands) & core-rs admin",
      lines: [
        "Binary & crates: pgctl, core-rs admin, pg-deploy-config, pg-deploy-plan.",
        "Commands (1/3): pgctl version (version), pgctl config (validate|check|import|schema), pgctl env (init), pgctl plan, pgctl preflight, pgctl provision (plan|apply), pgctl db (switchover|failover), pgctl hosts (enrol), pgctl service (install), pgctl deploy.",
        "Commands (2/3): pgctl rollback, pgctl watch, pgctl verify, pgctl up, pgctl status, pgctl logs, pgctl destroy, pgctl route-table, pgctl workers (handover), pgctl push.",
        "Commands (3/3): pgctl firewall (plan|apply|verify), pgctl release (build|sign|verify), pgctl pki (init|issue|renew|revoke|inventory|verify|dev|storage), pgctl secrets (init|encrypt|decrypt|list|set|get|rotate|check|status|verify), pgctl local (up|smoke|status|down), pgctl lab (validate|plan|bootstrap|run|teardown), pgctl stress (run|list), pgctl sandbox (sync), pgctl ops (vault-rewrap), pgctl state (gdrive-auth|backup|drill|list|restore).",
      ],
    },
  },
  "act18-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["verification-runner"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-bench measures achieved ops/s, errors, client/server-estimated p99 latency, and host CPU/locks/WAL, requiring failure == 0 and p99_ms <= slo for a latency-stable point.",
      "vr-bench-smoke requires UAT_BENCH_TARGET_ENV and typed confirmation RUN BENCH SMOKE on a non-production target; destructive pgctl stress scenarios require explicit --destructive.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health",
      description: "Confirms services are healthy before and after reviewing benchmark tooling.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "bench-preflight", label: "I checked vr-bench-smoke preflight on /signoff (and ran it only if UAT_BENCH_TARGET_ENV is configured on an isolated test target)." },
      { id: "stress-15", label: "I verified pg-bench, fake-rails-load, and all 15 pgctl stress scenarios and their safety guards." },
    ],
    failureHints: [
      { symptom: "vr-bench-smoke preflight fails.", fix: "Expected when UAT_BENCH_TARGET_ENV is unset; configure it only on an isolated non-production benchmark host." },
    ],
    engineeringReference: {
      title: "pg-bench, fake-rails-load & pgctl stress",
      lines: [
        "Binaries: pg-bench (plan|preflight|fixtures|run|cleanup|report|ledger), fake-rails-load.",
        "Runner & CLI: vr-bench-smoke (RUN BENCH SMOKE), pgctl stress list|run (15 scenarios).",
      ],
    },
  },
  "act18-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["go-live-gates", "checknow", "data-lab"],
    optionalDataLab: [],
    behindTheScenes: [
      "computeGateSummary unlocks Ready for sign-off only when all 86/86 steps are authored and manually passed, every required system check's latest run is PASSED, every confirmation is ticked, and openDefects == 0.",
      "Sign-off exports (/api/v3/signoff/export?format=markdown|json|csv) serialize redacted run evidence, check logs, and defect records for formal archival.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify final stack health before sign-off export",
      description: "Confirms all deployed services remain healthy at sign-off time.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "coverage-713", label: "I verified 713 / 713 mapped (0 unmapped) across all 12 tabs of /coverage." },
      { id: "gate-and-defects", label: "I reviewed the Go-Live Gate counters, all 9 Verification Runners, run comparator, and Defects triage on /signoff." },
      { id: "signoff-exported", label: "I exported the redacted sign-off evidence packet in Markdown, JSON, and CSV." },
    ],
    failureHints: [
      { symptom: "Go-Live Gate displays Blocked — not ready for sign-off.", fix: "Check the 6 counters on /signoff: any step missing a manual pass, a latest PASSED Check Now result, a ticked confirmation, or any OPEN defect keeps the gate honestly blocked." },
    ],
    engineeringReference: {
      title: "Coverage Audit, Go-Live Gate & Sign-Off Exports",
      lines: [
        "/coverage — Live Coverage Matrix (12 searchable tabs, 713 mapped items).",
        "/signoff — Go-Live Gate (computeGateSummary), 9 Verification Runners, Defects (Copy OpenCode Bug Prompt), and Markdown/JSON/CSV exports.",
      ],
    },
  },
};
