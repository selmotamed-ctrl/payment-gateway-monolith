// UAT Studio v3.2 Verification Runner catalog (9 read-only gates plus one controlled smoke).
import type { VerificationRunnerMeta } from "./types.ts";

export const VERIFICATION_RUNNERS: VerificationRunnerMeta[] = [
  {
    id: "vr-verify-transcripts",
    title: "Verify report/chrome transcript artefacts (7 test functions; historical 31 derived checks)",
    description:
      "Checks the frozen report, chrome and merchant transcripts against their committed snapshots and fixture manifests, failing if any artefact hash or required snapshot is missing or changed.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command:
      "cd backend-rs && cargo test -p core-rs --test report_transcripts",
    cwd: "backend-rs",
    prerequisites: [
      "Packaged transcript snapshots and golden-vector manifest under the runner asset root",
      "Packaged read-only runner assets from the deployment bundle",
    ],
    stepIds: ["act14-s04"],
    requiredEnv: [],
    produces: "Transcript snapshot hash report with per-fixture pass/fail lines",
  },
  {
    id: "vr-verify-route-contract",
    title: "Verify core route policy + edge route contract",
    description:
      "Runs the release core-rs route policy check, exports the mounted route table and compares it entry by entry with the committed routes-policy.json contract.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command:
      "cd backend-rs && cargo test -p core-rs --test route_contract && cargo run -p core-rs -- routes check",
    cwd: "backend-rs",
    prerequisites: [
      "Release core-rs binary available to the server runner",
      "Committed routes-policy.json packaged as a read-only asset",
    ],
    stepIds: ["act18-s01"],
    requiredEnv: [],
    produces: "Route policy validation and mounted-vs-committed diff summary",
  },
  {
    id: "vr-verify-golden",
    title: "Verify 55 golden vectors MANIFEST.sha256",
    description:
      "Recomputes SHA-256 for every entry in backend-rs/tests/golden-vectors/MANIFEST.sha256 and fails if any golden vector, snapshot or transcript fixture differs or is missing.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command: "cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256",
    cwd: "backend-rs",
    prerequisites: [
      "Packaged backend-rs/tests/golden-vectors tree and MANIFEST.sha256",
    ],
    stepIds: ["act18-s01"],
    requiredEnv: [],
    produces: "55-file SHA-256 verification report",
  },
  {
    id: "vr-verify-codegen",
    title: "Verify Rust codegen/schema against PostgreSQL",
    description:
      "Runs release core-rs schema codegen --check with the server-held read-only database connection, comparing the live PostgreSQL catalog against the committed Prisma metadata and enum catalogue.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command:
      "cd backend-rs && cargo run -p core-rs -- schema codegen --check",
    cwd: "backend-rs",
    prerequisites: [
      "Release core-rs binary",
      "Server-held read-only PostgreSQL connection URL",
    ],
    stepIds: ["act18-s01"],
    requiredEnv: ["UAT_SANDBOX_DATABASE_URL"],
    produces: "Schema codegen table/enum/column comparison report",
  },
  {
    id: "vr-verify-companion",
    title: "Verify companion content snapshot and zero exam leak",
    description:
      "Checks the packaged companion content snapshot and manifest against the canonical extraction metadata and confirms the public bundle contains no exam answer keys.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command: "cd companion-app && bun run content:check",
    cwd: "companion-app",
    prerequisites: [
      "Packaged companion content snapshot, manifest and canonical content metadata",
    ],
    stepIds: ["act17-s05"],
    requiredEnv: [],
    produces: "Content snapshot parity and zero-exam-leak report",
  },
  {
    id: "vr-live-shadow-smoke",
    title: "Rust live-shadow release-binary smoke",
    description:
      "Starts the release core-rs, three edge binaries and object-storage daemon against scratch databases and a scratch Redis, then drives the read-only and guarded live-shadow request matrix over loopback and mTLS.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command: "bun backend-rs/tools/live/run.ts",
    cwd: "backend-rs",
    prerequisites: [
      "Release binaries under /opt/pg/current/bin",
      "Server-held scratch database maintenance URL",
      "Scratch Redis or server-held Redis URL",
      "Packaged tools/live scripts",
    ],
    stepIds: ["act18-s04"],
    requiredEnv: ["UAT_LIVE_SHADOW_ADMIN_URL", "UAT_LIVE_SHADOW_REDIS_URL"],
    produces: "Live-shadow matrix report.json and report.md",
  },
  {
    id: "vr-evolution-e2e",
    title: "Evolution v2 integration suite",
    description:
      "Runs the Evolution v2 integration suite against a dedicated PostgreSQL test database, failing closed when the database is missing or skipped unless REQUIRE_DB_TESTS is requested.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command: "cd backend-rs && cargo test -p core-rs --test evolution_e2e",
    cwd: "backend-rs",
    prerequisites: [
      "Packaged evolution integration test runner",
      "Server-held PostgreSQL test database connection URL",
    ],
    stepIds: ["act18-s01"],
    requiredEnv: ["UAT_EVOLUTION_TEST_DATABASE_URL"],
    produces: "Five-test Evolution v2 integration report",
  },
  {
    id: "vr-bench-smoke",
    title: "pg-bench 10s Sandbox smoke",
    description:
      "Runs a bounded ten-second checkout-e2e load smoke through pg-bench against the test server Sandbox, creating fixtures it cleans up, and reports latency, error rate and ledger drift. This is a controlled mutating smoke, not a read-only gate, and is refused outside a non-production test server.",
    plane: "Test server controlled",
    mutates: true,
    confirmPhrase: "RUN BENCH SMOKE",
    command:
      "cd backend-rs && cargo run --release -p pg-bench -- --env <deploy.env> run --run-id <id> --profile as-deployed --scenario checkout-e2e --stages 1 --duration 10s",
    cwd: "backend-rs",
    prerequisites: [
      "Release pg-bench binary",
      "Server-held non-production target deployment configuration",
      "Non-production test server guard",
    ],
    stepIds: ["act18-s03"],
    requiredEnv: ["UAT_BENCH_TARGET_ENV"],
    produces: "Bounded benchmark summary with latency, errors and cleanup status",
  },
  {
    id: "vr-ledger-shard-repair",
    title: "Automated ledger shard repair integration test",
    description:
      "Runs the real ledger shard repair integration test against a dedicated PostgreSQL test database, proving parity repair with CAS history and the maker-checker approval gate without corrupting real ledger rows.",
    plane: "Test server read-only",
    mutates: false,
    confirmPhrase: null,
    command:
      "cd backend-rs && cargo test --release -p pg-ledger --test live_pg repair_recomputes_parity_drift_with_cas_history_and_approval_gate",
    cwd: "backend-rs",
    prerequisites: [
      "Packaged ledger shard-repair integration test runner",
      "Server-held PostgreSQL test database connection URL",
    ],
    stepIds: ["act10-s03"],
    requiredEnv: ["UAT_LEDGER_REPAIR_TEST_DATABASE_URL"],
    produces: "Ledger shard repair test pass/fail output",
  },
];

export const VERIFICATION_RUNNER_BY_ID = new Map(
  VERIFICATION_RUNNERS.map((runner) => [runner.id, runner]),
);

export function getVerificationRunner(id: string): VerificationRunnerMeta | null {
  return VERIFICATION_RUNNER_BY_ID.get(id) ?? null;
}
