/**
 * Dual-database replay: TypeScript core vs Rust core on two real PostgreSQL databases.
 *
 * What it does, in order:
 * 1. takes two URLs (`--a-db`/`--b-db`) or creates two scratch databases from a template
 *    (`--template`), stamped `SANDBOX` at the database level;
 * 2. migrates A with Prisma and B with `core-rs migrate deploy`, then applies the same base seed,
 *    Fake Rails bridge and development users to both;
 * 3. starts `fake-rails-rs` and both cores on loopback with the repository's mTLS generator;
 * 4. replays the `core-reads` fixture catalogue plus health, unauthenticated 401, admin/merchant
 *    authenticated reads and Sandbox Studio reads;
 * 5. seeds the Sandbox demo workspace through the real endpoint, runs the selected Fake Rails
 *    journeys (default: Edfali OTP success) through both cores and compares the terminal attempt,
 *    journal totals, outbox events and audit rows;
 * 6. normalises volatile fields, writes `report/dual-db-<timestamp>.json` and `.md`, and exits
 *    non-zero on any difference.
 *
 * Run:
 *   bun backend-rs/tools/parity/dual-db-replay.ts --template postgresql://.../postgres
 *   bun backend-rs/tools/parity/dual-db-replay.ts --a-db ... --b-db ... --journeys all
 *
 * The harness never builds Rust. Build `core-rs` and `fake-rails-rs` first
 * (`cargo build --release -p core-rs -p fake-rails-rs`) or set
 * `PARITY_RS_CORE_BIN`/`PARITY_FAKE_RAILS_BIN`.
 */

import { randomBytes } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import {
  FIXTURES_ROOT,
  type FixtureCase,
} from "./fixtures";
import {
  loadReadFixtures,
  type ReadCase,
} from "./read-replay";
import {
  diffResponses,
  formatDifferences,
  normalizeResponse,
  type DiffEntry,
  type NormalizeOptions,
} from "./normalize";
import {
  describeCorePki,
  disposeCorePki,
  loadOrCreateCorePki,
  type CoreChannelName,
} from "./core-pki";
import {
  coreEnvironment,
  startCore,
  type CoreHandle,
} from "./core-launcher";
import {
  startFakeRails,
  type FakeRailsHandle,
} from "./fake-rails-launcher";
import { startWebhookBridge, type WebhookBridge } from "./webhook-bridge";
import {
  acceptDatabasePair,
  createScratchDatabases,
  databaseNameFromUrl,
  describeDatabasePair,
  dropScratchDatabases,
  readExecutionPlane,
  type DatabasePair,
} from "./scratch-db";
import {
  alignFakeRailsWebhookSelectors,
  applyPrismaMigrations,
  applyRustMigrations,
  seedSideBase,
  type DatabasePrepContext,
} from "./database-prep";
import {
  loadSideIdentities,
  describeIdentities,
} from "./db-identity";
import { mintSessionToken } from "./core-auth";
import {
  openSnapshotSql,
  readJourneySnapshot,
} from "./db-snapshot";
import {
  JOURNEY_MATRIX,
  RAIL_COVERAGE,
  applyJourneyScenario,
  compareJourneyObservations,
  executeJourney,
  journeyById,
  journeyDiffLines,
  railMatrixRows,
  resetJourneyScenarios,
  runnableJourneys,
  type JourneyComparison,
  type RailMatrixRow,
} from "./journeys";
import {
  describeCoreRsCommand,
  describeFakeRailsCommand,
} from "./binaries";
import { redactedJson, redactedTail, redactReport, redactText, redactUrl } from "./redact";

const HERE = path.resolve(import.meta.dir);
const DEFAULT_REPORT_DIR = path.join(HERE, "report");
const DEFAULT_JOURNEYS = ["edfali-success"];

// ---------------------------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------------------------

export interface DualDbReplayOptions {
  aDb?: string;
  bDb?: string;
  template?: string;
  name?: string;
  stamp?: string;
  implementationA: "ts" | "rs";
  implementationB: "ts" | "rs";
  keepDatabases: boolean;
  journeys: string[];
  skipMigrate: boolean;
  skipSeed: boolean;
  skipJourneys: boolean;
  reportDir: string;
  jsonPath?: string;
  markdownPath?: string;
  timeoutMs?: number;
  dryRun: boolean;
  verbose: boolean;
  help: boolean;
}

const HELP = `Usage: bun backend-rs/tools/parity/dual-db-replay.ts [options]

Runs both cores against two real PostgreSQL databases and compares HTTP + database outcomes.

Databases (choose one):
  --a-db <url> --b-db <url>   Existing databases. They must be empty or prepared for this tool and
                              carry the SANDBOX execution plane; the harness never drops them.
  --template <url>            Create two scratch databases on the template server, stamp SANDBOX,
                              migrate/seed them and drop them at the end.

Options:
  --name <prefix>             Scratch name prefix (default pg_parity).
  --stamp <text>              Fixed scratch suffix (mostly for reproducible local runs).
  --keep-db                   Do not drop scratch databases.
  --journeys <list|all>       Journey ids, comma separated (default ${DEFAULT_JOURNEYS.join(",")}).
  --a-impl <ts|rs>            Implementation of side A (default ts).
  --b-impl <ts|rs>            Implementation of side B (default rs).
  --ts-vs-ts                  Shorthand for --a-impl ts --b-impl ts (harness self-check).
  --rs-vs-rs                  Shorthand for --a-impl rs --b-impl rs (Rust regression check).
  --skip-migrate              Do not apply migrations (databases must already be migrated).
  --skip-seed                 Do not run the base seed/Fake Rails bridge/dev users (the
                              idempotent Sandbox demo workspace is still prepared for journeys).
  --skip-journeys             Only run the read matrix.
  --report-dir <dir>          Report directory (default backend-rs/tools/parity/report).
  --json[=<path>]             Override the JSON report path.
  --markdown[=<path>]         Override the Markdown report path.
  --timeout <ms>              Per-command timeout for migrations/seeds (default 240000).
  --dry-run                   Print the matrix, journeys and resolved database plan; do no work.
  --verbose                   More diff lines and process output.
  --help

Environment:
  PARITY_TMP_DIR              Temporary root (default /tmp/opencode).
  PARITY_CORE_PKI_DIR         Reuse certificates instead of generating them.
  PARITY_RS_CORE_BIN          Path to a built core-rs.
  PARITY_FAKE_RAILS_BIN       Path to a built fake-rails-rs.
  PARITY_MASTER_KEY           Override the generated KMS master key (at least 16 chars).
  PARITY_DEV_PASSWORD         Override the generated development-user password.
  PARITY_KEEP_PKI             Keep generated certificates.
  PARITY_KEEP_FAKE_RAILS_DATA Keep the Fake Rails SQLite directory.

Exit codes: 0 PASS, 1 differences, 2 harness/prerequisite error.
`;

const nextValue = (
  argv: string[],
  index: number,
  inline: string | undefined,
  flag: string,
): { value: string; index: number } => {
  if (inline !== undefined) return { value: inline, index };
  const value = argv[index + 1];
  if (value === undefined || value.startsWith("--")) {
    throw new Error(`${flag} requires a value`);
  }
  return { value, index: index + 1 };
};

export const parseDualDbCli = (argv: string[]): DualDbReplayOptions => {
  const options: DualDbReplayOptions = {
    implementationA: "ts",
    implementationB: "rs",
    keepDatabases: false,
    journeys: [...DEFAULT_JOURNEYS],
    skipMigrate: false,
    skipSeed: false,
    skipJourneys: false,
    reportDir: DEFAULT_REPORT_DIR,
    dryRun: false,
    verbose: false,
    help: false,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const raw = argv[index]!;
    const [flag, inline] = raw.startsWith("--") ? raw.split("=", 2) : [raw, undefined];
    const take = (): { value: string; index: number } => nextValue(argv, index, inline, flag);
    switch (flag) {
      case "--a-db": {
        const next = take();
        options.aDb = next.value;
        index = next.index;
        break;
      }
      case "--b-db": {
        const next = take();
        options.bDb = next.value;
        index = next.index;
        break;
      }
      case "--template": {
        const next = take();
        options.template = next.value;
        index = next.index;
        break;
      }
      case "--name": {
        const next = take();
        options.name = next.value;
        index = next.index;
        break;
      }
      case "--stamp": {
        const next = take();
        options.stamp = next.value;
        index = next.index;
        break;
      }
      case "--keep-db":
        options.keepDatabases = true;
        break;
      case "--journeys": {
        const next = take();
        options.journeys = next.value
          .split(",")
          .map((entry) => entry.trim())
          .filter(Boolean);
        if (options.journeys.length === 0) options.journeys = [...DEFAULT_JOURNEYS];
        index = next.index;
        break;
      }
      case "--a-impl": {
        const next = take();
        if (next.value !== "ts" && next.value !== "rs") {
          throw new Error("--a-impl must be ts or rs");
        }
        options.implementationA = next.value;
        index = next.index;
        break;
      }
      case "--b-impl": {
        const next = take();
        if (next.value !== "ts" && next.value !== "rs") {
          throw new Error("--b-impl must be ts or rs");
        }
        options.implementationB = next.value;
        index = next.index;
        break;
      }
      case "--ts-vs-ts":
        options.implementationA = "ts";
        options.implementationB = "ts";
        break;
      case "--rs-vs-rs":
        options.implementationA = "rs";
        options.implementationB = "rs";
        break;
      case "--skip-migrate":
        options.skipMigrate = true;
        break;
      case "--skip-seed":
        options.skipSeed = true;
        break;
      case "--skip-journeys":
        options.skipJourneys = true;
        break;
      case "--report-dir": {
        const next = take();
        options.reportDir = next.value;
        index = next.index;
        break;
      }
      case "--json":
        options.jsonPath = inline;
        break;
      case "--markdown":
        options.markdownPath = inline;
        break;
      case "--timeout": {
        const next = take();
        const parsed = Number.parseInt(next.value, 10);
        if (!Number.isFinite(parsed) || parsed <= 0) throw new Error("--timeout must be positive");
        options.timeoutMs = parsed;
        index = next.index;
        break;
      }
      case "--dry-run":
        options.dryRun = true;
        break;
      case "--verbose":
        options.verbose = true;
        break;
      case "--help":
      case "-h":
        options.help = true;
        break;
      default:
        throw new Error(`unknown option ${raw}`);
    }
  }
  return options;
};

// ---------------------------------------------------------------------------------------------
// Read matrix
// ---------------------------------------------------------------------------------------------

export interface MatrixCase extends ReadCase {
  channel: CoreChannelName;
  /** The inventory template when the case path contains a concrete id/key. */
  inventoryPath?: string;
  expectStatus: number[];
}

export interface MatrixInput {
  adminToken: string;
  merchantToken: string;
  merchantId: string;
  linkKey?: string;
  requestTag: string;
}

const stripQuery = (route: string): string => route.split("?")[0] ?? route;

const HEALTH_NORMALIZE: NormalizeOptions = {
  dropKeys: ["implementation", "service", "queue", "workers", "leader", "release", "commit", "uptime"],
  dropPaths: ["queue/*", "workers/*", "leader/*"],
};

const LIST_NORMALIZE: NormalizeOptions = { unorderedPaths: ["items"] };

const fixtureCaseToMatrix = (
  entry: FixtureCase,
  input: MatrixInput,
  tag: string,
): MatrixCase => ({
  ...entry,
  channel: "merchant",
  headers: {
    ...(entry.headers ?? {}),
    authorization: `Bearer ${input.merchantToken}`,
    "x-request-id": `parity-dual-db-${tag}-${input.requestTag}`,
  },
  expectStatus: [200],
});

export const buildReadMatrix = (input: MatrixInput): MatrixCase[] => {
  const fixtures = loadReadFixtures({
    input: path.join(FIXTURES_ROOT, "core-reads"),
    surface: "core",
  });
  const cases: MatrixCase[] = [];
  for (const fixture of fixtures) {
    fixture.cases.forEach((entry, index) => {
      cases.push(fixtureCaseToMatrix(entry, input, `${fixture.name ?? "core"}-${index + 1}`));
    });
  }

  cases.push(
    {
      name: "health",
      method: "GET",
      path: "/health",
      headers: { accept: "application/json", "x-request-id": `parity-dual-db-health-${input.requestTag}` },
      channel: "checkout",
      expectStatus: [200],
      normalize: HEALTH_NORMALIZE,
      notes: "Liveness only; queue/worker internals and release stamps are backend-specific.",
    },
    {
      name: "merchant list without a session",
      method: "GET",
      path: "/internal/merchant/payments?page=1&pageSize=5",
      headers: {
        accept: "application/json",
        "x-edge-service": "merchant-back",
        "x-request-id": `parity-dual-db-unauth-${input.requestTag}`,
      },
      channel: "merchant",
      expectStatus: [401],
      normalize: { dropKeys: ["reference"] },
      notes: "The mTLS certificate authenticates the edge, not the user.",
    },
    {
      name: "admin merchants",
      method: "GET",
      path: "/internal/admin/merchants?page=1&pageSize=5",
      headers: {
        accept: "application/json",
        authorization: `Bearer ${input.adminToken}`,
        "x-edge-service": "admin-back",
        "x-request-id": `parity-dual-db-admin-merchants-${input.requestTag}`,
      },
      channel: "admin",
      expectStatus: [200],
      normalize: LIST_NORMALIZE,
    },
    {
      name: "admin merchant detail",
      method: "GET",
      path: `/internal/admin/merchants/${input.merchantId}`,
      inventoryPath: "/internal/admin/merchants/:id",
      headers: {
        accept: "application/json",
        authorization: `Bearer ${input.adminToken}`,
        "x-edge-service": "admin-back",
        "x-request-id": `parity-dual-db-admin-merchant-${input.requestTag}`,
      },
      channel: "admin",
      expectStatus: [200],
    },
    {
      name: "admin dashboard",
      method: "GET",
      path: "/internal/admin/stats/overview?period=7d&currency=LYD",
      headers: {
        accept: "application/json",
        authorization: `Bearer ${input.adminToken}`,
        "x-edge-service": "admin-back",
        "x-request-id": `parity-dual-db-admin-stats-${input.requestTag}`,
      },
      channel: "admin",
      expectStatus: [200],
    },
    {
      name: "sandbox studio overview",
      method: "GET",
      path: "/internal/sandbox/merchant/studio/overview",
      headers: {
        accept: "application/json",
        authorization: `Bearer ${input.merchantToken}`,
        "x-edge-service": "merchant-back",
        "x-request-id": `parity-dual-db-sandbox-${input.requestTag}`,
      },
      channel: "merchant",
      expectStatus: [200],
    },
  );

  if (input.linkKey) {
    cases.push({
      name: "sandbox checkout link view",
      method: "GET",
      path: `/internal/checkout/pay/${input.linkKey}`,
      inventoryPath: "/internal/checkout/pay/:linkKey",
      headers: {
        accept: "application/json",
        "x-edge-service": "checkout-back",
        "x-client-user-agent": "parity-dual-db",
        "x-request-id": `parity-dual-db-link-${input.requestTag}`,
      },
      channel: "checkout",
      expectStatus: [200],
      normalize: {
        dropKeys: ["linkKey", "sandboxInspector"],
        placeholders: [
          { name: "sandbox-link-key", pattern: "^sbx_[A-Za-z0-9_-]+$", placeholder: "<sbx-link-key>" },
        ],
      },
      notes: "The link key and the synthetic sandbox inspector are per-side values.",
    });
  }

  // A request id is a volatile transport field, not part of a case identity.
  return cases.map((entry, index) => ({
    ...entry,
    name: entry.name ?? `${entry.method} ${entry.path}`,
    headers: {
      ...(entry.headers ?? {}),
      "x-request-id": `parity-dual-db-${index + 1}-${input.requestTag}`,
    },
  }));
};

interface InventoryRoute {
  method: string;
  fullPath: string;
}

const INVENTORY_FILE = path.join(
  HERE,
  "../../tests/golden-vectors/route-inventory/routes.json",
);

const inventoryKeys = (): Set<string> => {
  const rows = JSON.parse(fs.readFileSync(INVENTORY_FILE, "utf8")) as InventoryRoute[];
  return new Set(rows.map((row) => `${row.method.toUpperCase()} ${row.fullPath}`));
};

/** Refuse a matrix path that is not in the committed route inventory. */
export const assertMatrixInventory = (cases: MatrixCase[]): void => {
  const keys = inventoryKeys();
  const missing: string[] = [];
  for (const entry of cases) {
    const route = entry.inventoryPath ?? stripQuery(entry.path);
    if (!keys.has(`${entry.method.toUpperCase()} ${route}`)) {
      missing.push(`${entry.method.toUpperCase()} ${route}`);
    }
  }
  if (missing.length > 0) {
    throw new Error(`PARITY_INVENTORY_MISSING: ${[...new Set(missing)].join(", ")}`);
  }
};

export interface MatrixCaseResult {
  name: string;
  method: string;
  path: string;
  channel: CoreChannelName;
  aStatus: number;
  bStatus: number;
  expectedStatus: number[];
  differences: DiffEntry[];
  passed: boolean;
  error?: string;
}

export const compareMatrixCase = (
  entry: MatrixCase,
  a: { status: number; headers: Record<string, string | string[]>; bodyText: string },
  b: { status: number; headers: Record<string, string | string[]>; bodyText: string },
): MatrixCaseResult => {
  const differences = diffResponses(
    normalizeResponse({ status: a.status, headers: a.headers, body: a.bodyText }, entry.normalize),
    normalizeResponse({ status: b.status, headers: b.headers, body: b.bodyText }, entry.normalize),
  ).differences;
  if (!entry.expectStatus.includes(a.status)) {
    differences.push({
      path: "/status/expected",
      kind: "value",
      left: entry.expectStatus.join("|"),
      right: a.status,
    });
  }
  if (!entry.expectStatus.includes(b.status)) {
    differences.push({
      path: "/status/expected",
      kind: "value",
      left: entry.expectStatus.join("|"),
      right: b.status,
    });
  }
  return {
    name: entry.name ?? `${entry.method} ${entry.path}`,
    method: entry.method,
    path: entry.path,
    channel: entry.channel,
    aStatus: a.status,
    bStatus: b.status,
    expectedStatus: entry.expectStatus,
    differences,
    passed: differences.length === 0,
  };
};

const requestMatrixCase = async (
  core: CoreHandle,
  entry: MatrixCase,
): Promise<{ status: number; headers: Record<string, string | string[]>; bodyText: string }> => {
  const body = entry.body === undefined
    ? undefined
    : typeof entry.body === "string"
      ? entry.body
      : JSON.stringify(entry.body);
  const headers = { ...(entry.headers ?? {}) };
  if (body !== undefined) headers["content-type"] ??= "application/json";
  return core.request(entry.path, {
    method: entry.method,
    headers,
    ...(body !== undefined ? { body } : {}),
    channel: entry.channel,
    timeoutMs: 20_000,
  });
};

export const runReadMatrix = async (
  a: CoreHandle,
  b: CoreHandle,
  casesA: MatrixCase[],
  casesB: MatrixCase[] = casesA,
): Promise<MatrixCaseResult[]> => {
  if (casesA.length !== casesB.length) {
    throw new Error(
      `PARITY_MATRIX_MISMATCH: ${casesA.length} TS cases vs ${casesB.length} Rust cases`,
    );
  }
  const results: MatrixCaseResult[] = [];
  for (let index = 0; index < casesA.length; index += 1) {
    const leftCase = casesA[index]!;
    const rightCase = casesB[index]!;
    try {
      const left = await requestMatrixCase(a, leftCase);
      const right = await requestMatrixCase(b, rightCase);
      results.push(compareMatrixCase(leftCase, left, right));
    } catch (error) {
      results.push({
        name: leftCase.name ?? `${leftCase.method} ${leftCase.path}`,
        method: leftCase.method,
        path: leftCase.path,
        channel: leftCase.channel,
        aStatus: 0,
        bStatus: 0,
        expectedStatus: leftCase.expectStatus,
        differences: [
          { path: "/request", kind: "missing-left", left: undefined, right: (error as Error).message },
        ],
        passed: false,
        error: (error as Error).message,
      });
    }
  }
  return results;
};

// ---------------------------------------------------------------------------------------------
// Sandbox demo + report
// ---------------------------------------------------------------------------------------------

export interface SeedDemoResult {
  status: number;
  body: unknown;
  linkKeys: string[];
}

export const seedSandboxDemo = async (
  core: CoreHandle,
  merchantToken: string,
): Promise<SeedDemoResult> => {
  const response = await core.request("/internal/sandbox/merchant/seed-demo", {
    method: "POST",
    channel: "merchant",
    headers: {
      accept: "application/json",
      authorization: `Bearer ${merchantToken}`,
      "x-edge-service": "merchant-back",
      "content-type": "application/json",
    },
    body: JSON.stringify({
      checklist: ["MERCHANT_SCOPE_VERIFIED", "DEMO_DATA_UNDERSTOOD", "NO_LIVE_IMPACT_CONFIRMED"],
    }),
    timeoutMs: 30_000,
  });
  let body: unknown = null;
  try {
    body = JSON.parse(response.bodyText) as unknown;
  } catch {
    body = response.bodyText;
  }
  const record =
    body !== null && typeof body === "object" ? (body as Record<string, unknown>) : {};
  const linkKeys = Array.isArray(record.linkKeys)
    ? record.linkKeys.map(String)
    : typeof record.linkKey === "string"
      ? [record.linkKey]
      : [];
  return { status: response.status, body, linkKeys };
};

const SEED_DEMO_NORMALIZE: NormalizeOptions = {
  dropKeys: ["testToken", "testTokenWarning", "linkKey", "linkKeys", "checkoutUrl", "checkoutUrls"],
  placeholders: [
    { name: "sandbox-link-key", pattern: "^sbx_[A-Za-z0-9_-]+$", placeholder: "<sbx-link-key>" },
  ],
};

export interface DualDbReport {
  mode: "dual-db-replay";
  generatedAt: string;
  durationMs: number;
  verdict: "PASS" | "DIFFS" | "ERROR";
  environment: Record<string, unknown>;
  databases: Record<string, unknown>;
  matrix: MatrixCaseResult[];
  seedDemo: {
    aStatus: number;
    bStatus: number;
    differences: DiffEntry[];
    passed: boolean;
    skipped: boolean;
    linkKeys: { a: number; b: number };
  };
  journeys: JourneyComparison[];
  railMatrix: RailMatrixRow[];
  coverage: typeof RAIL_COVERAGE;
  summary: {
    matrixCases: number;
    matrixPassed: number;
    matrixFailed: number;
    journeys: number;
    journeysPassed: number;
    journeysFailed: number;
    journeysSkipped: number;
    differences: number;
  };
  error?: string;
}

export const dualDbMarkdown = (report: DualDbReport): string => {
  const safe = redactReport(report);
  const lines: string[] = [];
  lines.push("# Dual-database replay");
  lines.push("");
  lines.push(`- Generated: ${safe.generatedAt}`);
  lines.push(`- Verdict: **${safe.verdict}**`);
  lines.push(`- Duration: ${safe.durationMs} ms`);
  lines.push(`- Matrix: ${safe.summary.matrixPassed}/${safe.summary.matrixCases} cases`);
  lines.push(
    `- Journeys: ${safe.summary.journeysPassed}/${safe.summary.journeys} passed`,
  );
  lines.push("");
  lines.push("## Environment");
  lines.push("");
  lines.push("```json");
  lines.push(JSON.stringify(safe.environment, null, 2));
  lines.push("```");
  lines.push("");
  lines.push("## Read matrix");
  lines.push("");
  lines.push("| Case | Method | Path | A | B | Result |");
  lines.push("| :--- | :--- | :--- | ---: | ---: | :--- |");
  for (const entry of safe.matrix) {
    lines.push(
      `| ${entry.name.replaceAll("|", "\\|")} | ${entry.method} | \`${entry.path.replaceAll("|", "\\|")}\` | ` +
        `${entry.aStatus} | ${entry.bStatus} | ${entry.passed ? "PASS" : "DIFF"} |`,
    );
  }
  lines.push("");
  for (const entry of safe.matrix.filter((candidate) => !candidate.passed)) {
    lines.push(`### ${entry.name}`);
    lines.push("");
    lines.push("```text");
    for (const line of formatDifferences(entry.differences, 30)) lines.push(line);
    lines.push("```");
    lines.push("");
  }
  lines.push("");
  lines.push("## Sandbox seed-demo");
  lines.push("");
  if (safe.seedDemo.skipped) {
    lines.push("_Skipped._");
  } else {
    lines.push(
      `Status A/B: ${safe.seedDemo.aStatus}/${safe.seedDemo.bStatus}; links: ` +
        `${safe.seedDemo.linkKeys.a}/${safe.seedDemo.linkKeys.b}; ` +
        `${safe.seedDemo.passed ? "PASS" : "DIFF"}.`,
    );
    for (const line of formatDifferences(safe.seedDemo.differences, 20)) {
      lines.push(`- ${line}`);
    }
  }
  lines.push("");
  lines.push("## Rail matrix");
  lines.push("");
  lines.push("| Journey | Rail | Shape | Mode | A status | B status | Result |");
  lines.push("| :--- | :--- | :--- | :--- | :--- | :--- | :--- |");
  for (const row of safe.railMatrix) {
    const result = row.skipped ? "SKIP" : row.passed ? "PASS" : "DIFF";
    lines.push(
      `| ${row.journey} | \`${row.railCode}\` | ${row.shape} | ${row.collectionMode ?? "-"} | ` +
        `${row.tsStatus ?? "-"} | ${row.rsStatus ?? "-"} | ${result}${row.skipReason ? ` (${row.skipReason})` : ""} |`,
    );
  }
  lines.push("");
  lines.push("## Journeys");
  lines.push("");
  if (safe.journeys.length === 0) {
    lines.push("_No journey selected._");
    lines.push("");
  }
  for (const journey of safe.journeys) {
    lines.push(`### ${journey.journey} — ${journey.passed ? "PASS" : "DIFF"}`);
    lines.push("");
    lines.push("| Step | A status | B status | Result |");
    lines.push("| :--- | ---: | ---: | :--- |");
    for (const step of journey.steps) {
      lines.push(
        `| ${step.name.replaceAll("|", "\\|")} | ${step.aStatus} | ${step.bStatus} | ${step.passed ? "PASS" : "DIFF"} |`,
      );
    }
    lines.push("");
    if (!journey.passed) {
      lines.push("```text");
      for (const line of journeyDiffLines(journey, 40)) lines.push(line);
      lines.push("```");
      lines.push("");
    }
  }
  if (safe.error) {
    lines.push("## Harness error");
    lines.push("");
    lines.push("```text");
    lines.push(safe.error);
    lines.push("```");
    lines.push("");
  }
  return `${lines.join("\n")}\n`;
};

const timestamp = (): string =>
  new Date().toISOString().replace(/[-:]/g, "").replace(/\.\d+Z$/, "Z");

export const writeDualDbReport = (
  report: DualDbReport,
  options: Pick<DualDbReplayOptions, "reportDir" | "jsonPath" | "markdownPath">,
): { jsonPath: string; markdownPath: string } => {
  const stamp = timestamp();
  const dir = path.resolve(options.reportDir);
  fs.mkdirSync(dir, { recursive: true });
  const jsonPath = path.resolve(options.jsonPath ?? path.join(dir, `dual-db-${stamp}.json`));
  const markdownPath = path.resolve(
    options.markdownPath ?? path.join(dir, `dual-db-${stamp}.md`),
  );
  fs.mkdirSync(path.dirname(jsonPath), { recursive: true });
  fs.mkdirSync(path.dirname(markdownPath), { recursive: true });
  const safe = redactReport(report);
  fs.writeFileSync(jsonPath, redactedJson(safe), "utf8");
  fs.writeFileSync(markdownPath, dualDbMarkdown(safe), "utf8");
  return { jsonPath, markdownPath };
};

const writeFailureReport = (
  options: DualDbReplayOptions,
  error: unknown,
): { jsonPath: string; markdownPath: string } | null => {
  try {
    const report: DualDbReport = {
      mode: "dual-db-replay",
      generatedAt: new Date().toISOString(),
      durationMs: 0,
      verdict: "ERROR",
      environment: {
        cores: { ts: "bun core-back/index.ts", rs: describeCoreRsCommand() },
        fakeRails: describeFakeRailsCommand(),
      },
      databases: {},
      matrix: [],
      seedDemo: {
        aStatus: 0,
        bStatus: 0,
        differences: [],
        passed: false,
        skipped: true,
        linkKeys: { a: 0, b: 0 },
      },
      journeys: [],
      railMatrix: railMatrixRows(JOURNEY_MATRIX, []),
      coverage: RAIL_COVERAGE,
      summary: {
        matrixCases: 0,
        matrixPassed: 0,
        matrixFailed: 0,
        journeys: 0,
        journeysPassed: 0,
        journeysFailed: 0,
        journeysSkipped: JOURNEY_MATRIX.filter((journey) => journey.skipReason !== undefined).length,
        differences: 1,
      },
      error: redactText((error as Error)?.message ?? String(error)),
    };
    return writeDualDbReport(report, options);
  } catch {
    return null;
  }
};

// ---------------------------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------------------------

export const resolveSelectedJourneys = (requested: string[]): string[] => {
  if (requested.includes("all")) return runnableJourneys().map((entry) => entry.id);
  const selected = [...new Set(requested.map((entry) => journeyById(entry).id))];
  for (const id of selected) {
    const journey = journeyById(id);
    if (journey.skipReason) {
      throw new Error(`PARITY_JOURNEY_SKIPPED: ${id} is documented but not runnable: ${journey.skipReason}`);
    }
  }
  return selected;
};

const databasePlan = (options: DualDbReplayOptions): DatabasePair => {
  if (options.aDb && options.bDb) return acceptDatabasePair(options.aDb, options.bDb);
  if (options.aDb || options.bDb) {
    throw new Error("PARITY_DATABASE_PAIR_INCOMPLETE: pass both --a-db and --b-db");
  }
  const template = options.template ?? process.env.PARITY_DATABASE_TEMPLATE;
  if (!template) {
    throw new Error(
      "PARITY_DATABASE_SOURCE_MISSING: pass --template <postgres-url> to create two scratch databases, " +
        "or --a-db/--b-db for prepared databases",
    );
  }
  return {
    a: "",
    b: "",
    created: true,
    names: { a: "<pending>", b: "<pending>" },
    adminUrl: template,
  };
};

const randomKey = (): string => randomBytes(32).toString("base64url");

const describeMatrixPlan = (journeys: string[]): Record<string, unknown> => ({
  matrixCases: buildReadMatrix({
    adminToken: "<minted-at-run>",
    merchantToken: "<minted-at-run>",
    merchantId: "00000000-0000-4000-8000-000000000000",
    linkKey: "sbx_pending",
    requestTag: "plan",
  }).map((entry) => `${entry.method} ${entry.path}`),
  journeys,
});

export interface DualDbRun {
  report: DualDbReport;
  jsonPath: string;
  markdownPath: string;
}

export const runDualDbReplay = async (
  options: DualDbReplayOptions,
): Promise<DualDbRun> => {
  const started = Date.now();
  const generatedAt = new Date().toISOString();
  const selectedJourneys = resolveSelectedJourneys(options.journeys);
  const masterKey = process.env.PARITY_MASTER_KEY ?? randomKey();
  if (masterKey.length < 16) {
    throw new Error("PARITY_MASTER_KEY must be at least 16 characters");
  }
  const devPassword = process.env.PARITY_DEV_PASSWORD ?? "Parity-Dev-Password-2026!";
  const pki = loadOrCreateCorePki();
  const tmpRoot = process.env.PARITY_TMP_DIR ?? "/tmp/opencode";
  fs.mkdirSync(tmpRoot, { recursive: true });

  const plan = databasePlan(options);
  const pair: DatabasePair = plan.created
    ? await createScratchDatabases({
        template: options.template ?? process.env.PARITY_DATABASE_TEMPLATE!,
        ...(options.name !== undefined ? { name: options.name } : {}),
        ...(options.stamp !== undefined ? { stamp: options.stamp } : {}),
      })
    : plan;

  // One emulator per side. The webhook base URL is baked into the emulator's environment, and the
  // core under test receives the webhook through an mTLS bridge; sharing one emulator would let a
  // delayed retry from side A reach side B.
  let bridgeA: WebhookBridge | undefined;
  let bridgeB: WebhookBridge | undefined;
  let fakeRailsA: FakeRailsHandle | undefined;
  let fakeRailsB: FakeRailsHandle | undefined;
  try {
    bridgeA = startWebhookBridge();
    bridgeB = startWebhookBridge();
    fakeRailsA = await startFakeRails({
      tmpDir: tmpRoot,
      coreInboundBaseUrl: bridgeA.inboundBaseUrl,
    });
    fakeRailsB = await startFakeRails({
      tmpDir: tmpRoot,
      coreInboundBaseUrl: bridgeB.inboundBaseUrl,
    });
  } catch (error) {
    if (pair.created) await dropScratchDatabases(pair).catch(() => undefined);
    await fakeRailsA?.stop().catch(() => undefined);
    await fakeRailsB?.stop().catch(() => undefined);
    await bridgeA?.stop().catch(() => undefined);
    await bridgeB?.stop().catch(() => undefined);
    disposeCorePki(pki);
    throw error;
  }
  if (!bridgeA || !bridgeB || !fakeRailsA || !fakeRailsB) {
    throw new Error("PARITY_FAKE_RAILS_MISSING: the replay could not start both emulators");
  }
  const hookA = bridgeA;
  const hookB = bridgeB;
  const railsA = fakeRailsA;
  const railsB = fakeRailsB;
  const fakeRailsSettings = (handle: FakeRailsHandle) => ({
    seederToken: handle.secrets.seederToken,
    publicBaseUrl: handle.baseUrl,
    allowedHosts: "127.0.0.1,localhost",
  });
  const context = (databaseUrl: string, handle: FakeRailsHandle): DatabasePrepContext => ({
    databaseUrl,
    databaseName: databaseNameFromUrl(databaseUrl),
    masterKey,
    fakeRails: fakeRailsSettings(handle),
    devPassword,
    executionPlane: "SANDBOX",
    mtls: {
      ca: pki.ca,
      serverCert: pki.serverCert,
      serverKey: pki.serverKey,
    },
  });
  const contextA = context(pair.a, railsA);
  const contextB = context(pair.b, railsB);

  let coreA: CoreHandle | undefined;
  let coreB: CoreHandle | undefined;
  let snapshotA: ReturnType<typeof openSnapshotSql> | undefined;
  let snapshotB: ReturnType<typeof openSnapshotSql> | undefined;
  let alignedWebhookChannelsA = 0;
  let alignedWebhookChannelsB = 0;
  let created = pair.created;
  let report: DualDbReport | undefined;

  try {
    if (options.skipMigrate) {
      // The caller owns the schema; still refuse a Live database because the journeys use the
      // Sandbox refund endpoint and the Fake Rails emulator.
    } else {
      const migrateSide = (
        implementation: "ts" | "rs",
        context: DatabasePrepContext,
      ): Promise<void> =>
        implementation === "ts"
          ? applyPrismaMigrations(context, {
              timeoutMs: options.timeoutMs,
              ...(options.verbose
                ? { onLine: (line: string) => console.log(`[${implementation} migrate] ${line}`) }
                : {}),
            })
          : applyRustMigrations(context, {
              timeoutMs: options.timeoutMs,
              ...(options.verbose
                ? { onLine: (line: string) => console.log(`[${implementation} migrate] ${line}`) }
                : {}),
            });
      await Promise.all([
        migrateSide(options.implementationA, contextA),
        migrateSide(options.implementationB, contextB),
      ]);
    }
    const planeA = await readExecutionPlane(pair.a);
    const planeB = await readExecutionPlane(pair.b);
    if (!planeA || planeA.plane !== "SANDBOX" || !planeB || planeB.plane !== "SANDBOX") {
      throw new Error(
        "PARITY_PLANE_MISMATCH: both databases must be SANDBOX planes " +
          `(A=${planeA?.plane ?? "<missing>"}, B=${planeB?.plane ?? "<missing>"}); ` +
          "create scratch databases with --template or stamp them before running",
      );
    }

    if (!options.skipSeed) {
      await Promise.all([
        seedSideBase(options.implementationA, contextA, { timeoutMs: options.timeoutMs, ...(options.verbose ? { onLine: (line: string) => console.log(`[${options.implementationA} seed] ${line}`) } : {}) }),
        seedSideBase(options.implementationB, contextB, { timeoutMs: options.timeoutMs, ...(options.verbose ? { onLine: (line: string) => console.log(`[${options.implementationB} seed] ${line}`) } : {}) }),
      ]);
    }
    [alignedWebhookChannelsA, alignedWebhookChannelsB] = await Promise.all([
      alignFakeRailsWebhookSelectors(contextA),
      alignFakeRailsWebhookSelectors(contextB),
    ]);

    const objectRootA = path.join(tmpRoot, "pg-parity-objects-a");
    const objectRootB = path.join(tmpRoot, "pg-parity-objects-b");
    fs.mkdirSync(objectRootA, { recursive: true });
    fs.mkdirSync(objectRootB, { recursive: true });
    const envA = {
      ...coreEnvironment({
        databaseUrl: pair.a,
        masterKey,
        pki,
        fakeRails: {
          publicBaseUrl: railsA.baseUrl,
          controlToken: railsA.secrets.controlToken,
          allowedHosts: fakeRailsSettings(railsA).allowedHosts,
        },
        release: `parity-${options.implementationA}`,
      }),
      OBJECT_STORAGE_ROOT_DIR: objectRootA,
    };
    const envB = {
      ...coreEnvironment({
        databaseUrl: pair.b,
        masterKey,
        pki,
        fakeRails: {
          publicBaseUrl: railsB.baseUrl,
          controlToken: railsB.secrets.controlToken,
          allowedHosts: fakeRailsSettings(railsB).allowedHosts,
        },
        release: `parity-${options.implementationB}`,
      }),
      OBJECT_STORAGE_ROOT_DIR: objectRootB,
    };

    const startedA = await startCore({
      implementation: options.implementationA,
      env: envA,
      pki,
    });
    coreA = startedA;
    try {
      coreB = await startCore({
        implementation: options.implementationB,
        env: envB,
        pki,
      });
    } catch (error) {
      await startedA.stop().catch(() => undefined);
      coreA = undefined;
      throw error;
    }
    if (!coreA || !coreB) {
      throw new Error("PARITY_CORE_START_FAILED: one core handle is missing after startup");
    }
    hookA.setTarget({ coreBaseUrl: coreA.baseUrl, pki });
    hookB.setTarget({ coreBaseUrl: coreB.baseUrl, pki });

    const identitiesA = await loadSideIdentities(pair.a);
    const identitiesB = await loadSideIdentities(pair.b);
    const mintA = { databaseUrl: pair.a, masterKey, pki };
    const mintB = { databaseUrl: pair.b, masterKey, pki };
    const adminTokenA = await mintSessionToken(mintA, identitiesA.admin, "admin");
    const adminTokenB = await mintSessionToken(mintB, identitiesB.admin, "admin");
    const merchantTokenA = await mintSessionToken(mintA, identitiesA.merchant, "merchant");
    const merchantTokenB = await mintSessionToken(mintB, identitiesB.merchant, "merchant");
    const merchantIdA = identitiesA.merchant.merchantId;
    const merchantIdB = identitiesB.merchant.merchantId;
    if (!merchantIdA || !merchantIdB) {
      throw new Error("PARITY_MERCHANT_MISSING: the development merchant user has no merchant id");
    }

    const matrix = buildReadMatrix({
      adminToken: adminTokenA,
      merchantToken: merchantTokenA,
      merchantId: merchantIdA,
      requestTag: "ts",
    });
    const matrixB = buildReadMatrix({
      adminToken: adminTokenB,
      merchantToken: merchantTokenB,
      merchantId: merchantIdB,
      requestTag: "rs",
    });
    assertMatrixInventory([...matrix, ...matrixB]);
    const matrixResults = await runReadMatrix(coreA, coreB, matrix, matrixB);

    let seedA: SeedDemoResult = { status: 0, body: null, linkKeys: [] };
    let seedB: SeedDemoResult = { status: 0, body: null, linkKeys: [] };
    let seedDifferences: DiffEntry[] = [];
    if (!options.skipJourneys) {
      // seed-demo is idempotent and creates the Sandbox link both journeys need. It is separate
      // from `--skip-seed` (the base seed/Fake Rails bridge/dev users), so prepared databases can
      // still run journeys without re-seeding.
      seedA = await seedSandboxDemo(coreA, merchantTokenA);
      seedB = await seedSandboxDemo(coreB, merchantTokenB);
      seedDifferences = diffResponses(
        normalizeResponse(
          { status: seedA.status, headers: { "content-type": "application/json" }, body: JSON.stringify(seedA.body) },
          SEED_DEMO_NORMALIZE,
        ),
        normalizeResponse(
          { status: seedB.status, headers: { "content-type": "application/json" }, body: JSON.stringify(seedB.body) },
          SEED_DEMO_NORMALIZE,
        ),
      ).differences;
      if (seedA.status !== 201 || seedB.status !== 201) {
        seedDifferences.push({
          path: "/status",
          kind: "value",
          left: 201,
          right: seedA.status !== 201 ? seedA.status : seedB.status,
        });
      }
      if (!seedA.linkKeys[0] || !seedB.linkKeys[0]) {
        throw new Error(
          "PARITY_SEED_LINK_MISSING: seed-demo did not return a sandbox link key on both sides",
        );
      }
    }

    let linkMatrix: MatrixCaseResult[] = [];
    if (seedA.linkKeys[0] && seedB.linkKeys[0]) {
      const linkCases = buildReadMatrix({
        adminToken: adminTokenA,
        merchantToken: merchantTokenA,
        merchantId: merchantIdA,
        linkKey: seedA.linkKeys[0],
        requestTag: "ts",
      }).filter((entry) => entry.name === "sandbox checkout link view");
      const linkCase = linkCases[0]!;
      const linkCaseB: MatrixCase = {
        ...linkCase,
        path: `/internal/checkout/pay/${seedB.linkKeys[0]}`,
        headers: {
          ...(linkCase.headers ?? {}),
          authorization: `Bearer ${merchantTokenB}`,
        },
      };
      assertMatrixInventory([linkCase, linkCaseB]);
      const left = await requestMatrixCase(coreA, linkCase);
      const right = await requestMatrixCase(coreB, linkCaseB);
      linkMatrix = [compareMatrixCase(linkCase, left, right)];
    }

    const journeys: JourneyComparison[] = [];
    if (!options.skipJourneys) {
      snapshotA = openSnapshotSql(pair.a);
      snapshotB = openSnapshotSql(pair.b);
      for (const id of selectedJourneys) {
        const definition = journeyById(id);
        await applyJourneyScenario(railsA, definition);
        const sinceA = new Date().toISOString();
        const sideA = await executeJourney({
          journey: definition,
          side: {
            label: options.implementationA,
            linkKey: seedA.linkKeys[0] ?? "",
            merchantId: merchantIdA,
            adminToken: adminTokenA,
            merchantToken: merchantTokenA,
            request: (input) =>
              coreA!.request(input.path, {
                method: input.method,
                ...(input.headers ? { headers: input.headers } : {}),
                ...(input.body !== undefined ? { body: JSON.stringify(input.body) } : {}),
                channel: input.channel,
                ...(input.timeoutMs !== undefined ? { timeoutMs: input.timeoutMs } : {}),
              }),
          },
          fakeRails: railsA,
          snapshot: (attemptId) =>
            readJourneySnapshot(snapshotA!, {
              attemptId,
              merchantId: merchantIdA,
              since: sinceA,
            }),
        });

        await applyJourneyScenario(railsB, definition);
        const sinceB = new Date().toISOString();
        const sideB = await executeJourney({
          journey: definition,
          side: {
            label: options.implementationB,
            linkKey: seedB.linkKeys[0] ?? "",
            merchantId: merchantIdB,
            adminToken: adminTokenB,
            merchantToken: merchantTokenB,
            request: (input) =>
              coreB!.request(input.path, {
                method: input.method,
                ...(input.headers ? { headers: input.headers } : {}),
                ...(input.body !== undefined ? { body: JSON.stringify(input.body) } : {}),
                channel: input.channel,
                ...(input.timeoutMs !== undefined ? { timeoutMs: input.timeoutMs } : {}),
              }),
          },
          fakeRails: railsB,
          snapshot: (attemptId) =>
            readJourneySnapshot(snapshotB!, {
              attemptId,
              merchantId: merchantIdB,
              since: sinceB,
            }),
        });
        journeys.push(compareJourneyObservations(definition, sideA.observation, sideB.observation));
        await resetJourneyScenarios(railsA);
        await resetJourneyScenarios(railsB);
      }
    }

    const allMatrix = [...matrixResults, ...linkMatrix];
    const differences =
      allMatrix.reduce((total, entry) => total + entry.differences.length, 0) +
      seedDifferences.length +
      journeys.reduce((total, entry) => total + entry.differences.length, 0);
    const verdict: DualDbReport["verdict"] = differences === 0 ? "PASS" : "DIFFS";
    report = {
      mode: "dual-db-replay",
      generatedAt,
      durationMs: Date.now() - started,
      verdict,
      environment: {
        plane: "SANDBOX",
        cores: {
          ts: {
            implementation: options.implementationA,
            command:
              options.implementationA === "ts"
                ? "bun core-back/index.ts"
                : (describeCoreRsCommand().command as string[]).join(" "),
            release: `parity-${options.implementationA}`,
          },
          rs: {
            implementation: options.implementationB,
            command:
              options.implementationB === "ts"
                ? "bun core-back/index.ts"
                : (describeCoreRsCommand().command as string[]).join(" "),
            release: `parity-${options.implementationB}`,
          },
        },
        fakeRails: {
          ...describeFakeRailsCommand(),
          baseUrls: [redactUrl(railsA.baseUrl), redactUrl(railsB.baseUrl)],
          controlPlane: "used",
          webhookBridge: [redactUrl(hookA.baseUrl), redactUrl(hookB.baseUrl)],
        },
        pki: describeCorePki(pki),
        identities: {
          ts: describeIdentities(identitiesA),
          rs: describeIdentities(identitiesB),
        },
        workers: "disabled (WORKER_ENABLED=false, drained externally)",
      },
      databases: {
        ...describeDatabasePair(pair),
        schema: `migrations applied by Prisma (when ts) and core-rs (when rs); ` +
          `A=${options.implementationA}, B=${options.implementationB}`,
        seed: options.skipSeed
          ? "base + fake-rails + dev-users skipped; Sandbox demo workspace prepared for journeys"
          : "base + fake-rails + dev-users",
        webhookFixture: {
          alignedChannels: { a: alignedWebhookChannelsA, b: alignedWebhookChannelsB },
          note:
            "WEBHOOK channels correlate on `reference` and dedupe on `transaction_id` because the " +
            "generic Fake Rails payload does not carry the rail-specific production selectors",
        },
      },
      matrix: allMatrix,
      seedDemo: {
        aStatus: seedA.status,
        bStatus: seedB.status,
        differences: seedDifferences,
        passed: options.skipJourneys ? true : seedDifferences.length === 0,
        skipped: options.skipJourneys,
        linkKeys: { a: seedA.linkKeys.length, b: seedB.linkKeys.length },
      },
      journeys,
      railMatrix: railMatrixRows(JOURNEY_MATRIX, journeys),
      coverage: RAIL_COVERAGE,
      summary: {
        matrixCases: allMatrix.length,
        matrixPassed: allMatrix.filter((entry) => entry.passed).length,
        matrixFailed: allMatrix.filter((entry) => !entry.passed).length,
        journeys: journeys.length,
        journeysPassed: journeys.filter((entry) => entry.passed).length,
        journeysFailed: journeys.filter((entry) => !entry.passed).length,
        journeysSkipped: JOURNEY_MATRIX.filter((journey) => journey.skipReason !== undefined).length,
        differences,
      },
    };
  } finally {
    if (snapshotA) await snapshotA.close().catch(() => undefined);
    if (snapshotB) await snapshotB.close().catch(() => undefined);
    if (coreA) await coreA.stop().catch(() => undefined);
    if (coreB) await coreB.stop().catch(() => undefined);
    hookA?.setTarget(null);
    hookB?.setTarget(null);
    await railsA?.stop().catch(() => undefined);
    await railsB?.stop().catch(() => undefined);
    await hookA?.stop().catch(() => undefined);
    await hookB?.stop().catch(() => undefined);
    if (created && !options.keepDatabases) {
      await dropScratchDatabases(pair).catch(() => undefined);
    }
    if (!options.keepDatabases) created = false;
    disposeCorePki(pki);
  }

  if (!report) {
    throw new Error("PARITY_REPORT_MISSING: the replay produced no report");
  }
  const paths = writeDualDbReport(report, options);
  return { report, ...paths };
};

// ---------------------------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------------------------

const printReport = (run: DualDbRun, verbose: boolean): void => {
  const { report } = run;
  const safe = redactReport(report);
  console.log(`Dual-database replay — ${safe.verdict}`);
  console.log(
    `Matrix: ${safe.summary.matrixPassed}/${safe.summary.matrixCases} cases, ` +
      `journeys: ${safe.summary.journeysPassed}/${safe.summary.journeys} passed ` +
      `(${safe.summary.journeysSkipped} documented skip), ` +
      `${safe.summary.differences} difference(s)`,
  );
  for (const entry of safe.matrix) {
    const mark = entry.passed ? "PASS" : "FAIL";
    console.log(
      `  [${mark}] ${entry.name} (${entry.method} ${entry.path}) status ${entry.aStatus}/${entry.bStatus}`,
    );
    if (!entry.passed) {
      for (const line of formatDifferences(entry.differences, verbose ? 40 : 10)) {
        console.log(`         ${line}`);
      }
    }
  }
  if (!safe.seedDemo.passed) {
    console.log("  [FAIL] sandbox seed-demo");
    for (const line of formatDifferences(safe.seedDemo.differences, verbose ? 40 : 10)) {
      console.log(`         ${line}`);
    }
  }
  for (const journey of safe.journeys) {
    console.log(`  [${journey.passed ? "PASS" : "FAIL"}] journey ${journey.journey}`);
    if (!journey.passed) {
      for (const line of journeyDiffLines(journey, verbose ? 40 : 12)) {
        console.log(`         ${line}`);
      }
    }
  }
  for (const row of safe.railMatrix) {
    if (!row.skipped || row.skipReason === "not selected in this run") continue;
    console.log(`  [SKIP] journey ${row.journey} — ${row.skipReason ?? "documented skip"}`);
  }
  if (safe.error) console.log(`  error: ${safe.error}`);
  console.log(`JSON report: ${run.jsonPath}`);
  console.log(`Summary:     ${run.markdownPath}`);
};

const main = async (): Promise<number> => {
  let options: DualDbReplayOptions;
  try {
    options = parseDualDbCli(process.argv.slice(2));
  } catch (error) {
    console.error((error as Error).message);
    console.error(HELP);
    return 2;
  }
  if (options.help) {
    console.log(HELP);
    return 0;
  }
  if (options.dryRun) {
    try {
      const selected = resolveSelectedJourneys(options.journeys);
      const plan = describeMatrixPlan(selected);
      console.log("Dual-database replay plan (dry run)");
      console.log(`Implementations: A=${options.implementationA}, B=${options.implementationB}`);
      console.log(`Databases: ${options.aDb && options.bDb ? "caller-supplied" : "scratch from --template"}`);
      if (options.template) console.log(`Template: ${redactUrl(options.template)}`);
      console.log(`Journeys: ${selected.join(", ")}`);
      console.log("Rail coverage:");
      for (const row of RAIL_COVERAGE) {
        console.log(
          `  ${row.runnable ? "run " : "skip"} ${row.journey.padEnd(22)} ${row.railCode.padEnd(14)} ` +
            `${row.shape.padEnd(9)} ${row.collectionMode ?? "-"}${row.reason ? ` — ${row.reason}` : ""}`,
        );
      }
      console.log("Read matrix:");
      for (const entry of plan.matrixCases as string[]) console.log(`  ${entry}`);
      console.log("No database, seed, process or file was touched.");
      return 0;
    } catch (error) {
      console.error(`PARITY_DRY_RUN_FAILED: ${redactText((error as Error).message)}`);
      return 2;
    }
  }

  try {
    const run = await runDualDbReplay(options);
    printReport(run, options.verbose);
    return run.report.verdict === "PASS" ? 0 : 1;
  } catch (error) {
    const message = redactText((error as Error).message);
    console.error(`PARITY_DUAL_DB_FAILED: ${message}`);
    if (options.verbose) console.error(redactedTail((error as Error).stack ?? "", 60));
    const failure = writeFailureReport(options, error);
    if (failure) {
      console.error(`Failure report: ${failure.jsonPath}`);
      console.error(`Summary:        ${failure.markdownPath}`);
    }
    return 2;
  }
};

if (import.meta.main) {
  process.exitCode = await main();
}
