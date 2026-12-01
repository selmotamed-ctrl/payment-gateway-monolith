/**
 * Dual-database write replay (P0-T10 §3.4).
 *
 * Restore the same COMPACT fixture into database A and database B, point A at the TS
 * implementation and B at the Rust implementation, run one ordered scenario against each side,
 * compare the normalised responses (including values captured from earlier steps), then compare
 * the two databases semantically with `db-diff.ts`.
 *
 * Safety
 * ------
 * - `--confirm-writes` is mandatory (and `--dry-run` is the only way to inspect without it).
 * - A and B must be different services and different databases.
 * - `PARITY_SOURCE_DATABASE_URL`/`--source` is refused as either target, so a write run can never
 *   mutate the source database by accident.
 * - `--restore-fixture` additionally requires `--yes-delete-data`; it restores only into A and B.
 *
 * Run:
 *   bun backend-rs/tools/parity/write-replay.ts \
 *     --scenario backend-rs/tests/parity-fixtures/writes/checkout-otp.json \
 *     --a http://127.0.0.1:5101 --b http://127.0.0.1:7101 \
 *     --a-db postgres://.../parity_a --b-db postgres://.../parity_b \
 *     --confirm-writes
 *
 * Exit codes: 0 equal, 1 differences, 2 configuration/harness error.
 */

import fs from "node:fs";
import path from "node:path";
import { FIXTURES_ROOT } from "./fixtures";
import { parityPlaceholders } from "./replay";
import {
  assertDistinctDatabases,
  httpRequest,
  redactUrl,
  type HttpResponse,
  type TlsMaterial,
} from "./http-client";
import {
  diffResponses,
  formatDifferences,
  normalizeResponse,
  type DiffEntry,
  type NormalizeOptions,
} from "./normalize";
import { diffDatabases, type DbDiffReport, type DbDiffRules } from "./db-diff";
import { restoreFixture } from "./db-fixture";

export interface WriteStep {
  name?: string;
  method: string;
  path: string;
  headers?: Record<string, string>;
  body?: unknown;
  /** Capture a response value into a variable used by later steps: `{ attemptId: "attempt.id" }`. */
  capture?: Record<string, string>;
  /** Statuses accepted for this step. Undefined accepts any status. */
  expectStatus?: number[];
  normalize?: NormalizeOptions;
  notes?: string;
}

export interface WriteScenario {
  name: string;
  surface?: "edge" | "core";
  variables?: Record<string, string>;
  steps: WriteStep[];
  dbRules?: DbDiffRules;
  skipDb?: boolean;
}

export interface WriteStepResult {
  name: string;
  method: string;
  path: string;
  status: number;
  headers: Record<string, string | string[]>;
  body: unknown;
  rawBody: string;
  captured: Record<string, string>;
  expectedStatusOk: boolean;
  error?: string;
}

export interface WriteStepComparison {
  name: string;
  method: string;
  path: string;
  aStatus: number;
  bStatus: number;
  captured: Record<string, { a?: string; b?: string }>;
  differences: DiffEntry[];
  passed: boolean;
}

export interface WriteReplayReport {
  mode: "write-replay";
  scenario: string;
  surface: "edge" | "core";
  pair: { a: string; b: string; labelA: string; labelB: string; tls: boolean };
  databases?: { a: string; b: string };
  steps: WriteStepComparison[];
  db?: DbDiffReport;
  dbError?: string;
  summary: {
    steps: number;
    passed: number;
    failed: number;
    differences: number;
    dbFailed: number;
    dbChecked: boolean;
  };
}

export interface WriteReplayOptions {
  scenario: string;
  a: string;
  b: string;
  aDb?: string;
  bDb?: string;
  sourceDb?: string;
  rules?: DbDiffRules;
  tls?: TlsMaterial;
  timeoutMs?: number;
  labelA?: string;
  labelB?: string;
  noDb?: boolean;
}

export const DEFAULT_WRITE_DIR = path.join(FIXTURES_ROOT, "writes");

const readJson = <T>(file: string): T => JSON.parse(fs.readFileSync(file, "utf8")) as T;

const listJsonFiles = (target: string): string[] => {
  const absolute = path.resolve(target);
  const stat = fs.statSync(absolute);
  if (stat.isFile()) return [absolute];
  return fs
    .readdirSync(absolute)
    .filter((entry) => entry.endsWith(".json"))
    .sort()
    .map((entry) => path.join(absolute, entry));
};

const normalizeScenario = (value: unknown, source: string): WriteScenario => {
  const record = value as Partial<WriteScenario>;
  if (record === null || typeof record !== "object" || !Array.isArray(record.steps)) {
    throw new Error(`${source}: expected { name, steps: [...] }`);
  }
  if (record.steps.length === 0) {
    throw new Error(`${source}: the scenario has no steps`);
  }
  const steps: WriteStep[] = record.steps.map((entry, index) => {
    if (entry === null || typeof entry !== "object") {
      throw new Error(`${source}: step ${index} is not an object`);
    }
    const step = entry as Record<string, unknown>;
    if (typeof step.method !== "string" || typeof step.path !== "string") {
      throw new Error(`${source}: step ${index} needs a string method and path`);
    }
    return {
      name: typeof step.name === "string" ? step.name : `${step.method.toUpperCase()} ${step.path}`,
      method: step.method.toUpperCase(),
      path: step.path,
      headers:
        step.headers !== undefined && step.headers !== null
          ? (step.headers as Record<string, string>)
          : undefined,
      body: step.body,
      capture:
        step.capture !== undefined && step.capture !== null
          ? (step.capture as Record<string, string>)
          : undefined,
      expectStatus: Array.isArray(step.expectStatus)
        ? step.expectStatus.filter((status): status is number => typeof status === "number")
        : typeof step.expectStatus === "number"
          ? [step.expectStatus]
          : undefined,
      normalize:
        step.normalize !== undefined && step.normalize !== null
          ? (step.normalize as NormalizeOptions)
          : undefined,
      notes: typeof step.notes === "string" ? step.notes : undefined,
    } satisfies WriteStep;
  });
  const surface = record.surface === "core" ? "core" : "edge";
  return {
    name: typeof record.name === "string" ? record.name : path.basename(source, ".json"),
    surface,
    steps,
    ...(record.variables && typeof record.variables === "object"
      ? { variables: record.variables as Record<string, string> }
      : {}),
    ...(record.dbRules && typeof record.dbRules === "object"
      ? { dbRules: record.dbRules as DbDiffRules }
      : {}),
    ...(record.skipDb === true ? { skipDb: true } : {}),
  };
};

export const loadWriteScenario = (target: string): WriteScenario => {
  const files = listJsonFiles(target);
  if (files.length !== 1) {
    throw new Error(
      `PARITY_SCENARIO_AMBIGUOUS: ${target} contains ${files.length} JSON files; pass one scenario file`,
    );
  }
  return normalizeScenario(readJson<unknown>(files[0]!), files[0]!);
};

const PLACEHOLDER = /\{\{\s*([A-Za-z0-9_.:-]+)\s*\}\}/g;

export const interpolateString = (value: string, variables: Record<string, string>): string =>
  value.replace(PLACEHOLDER, (whole, name: string) =>
    variables[name] === undefined ? whole : variables[name]!,
  );

export const interpolateValue = (value: unknown, variables: Record<string, string>): unknown => {
  if (typeof value === "string") return interpolateString(value, variables);
  if (Array.isArray(value)) return value.map((entry) => interpolateValue(entry, variables));
  if (value !== null && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const [key, entry] of Object.entries(value)) {
      out[key] = interpolateValue(entry, variables);
    }
    return out;
  }
  return value;
};

const segments = (capturePath: string): string[] =>
  capturePath
    .replaceAll("[", ".")
    .replaceAll("]", "")
    .split(".")
    .map((segment) => segment.trim())
    .filter((segment) => segment.length > 0);

const lookup = (value: unknown, capturePath: string): unknown => {
  let current: unknown = value;
  for (const segment of segments(capturePath)) {
    if (Array.isArray(current)) {
      const index = Number.parseInt(segment, 10);
      if (!Number.isFinite(index)) return undefined;
      current = current[index];
      continue;
    }
    if (current === null || typeof current !== "object") return undefined;
    current = (current as Record<string, unknown>)[segment];
  }
  return current;
};

const scalar = (value: unknown): string | undefined => {
  if (value === undefined || value === null) return undefined;
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return JSON.stringify(value);
};

export const captureValue = (
  response: { status: number; headers: Record<string, string | string[]>; body: unknown; rawBody: string },
  capturePath: string,
): string | undefined => {
  if (capturePath === "status") return String(response.status);
  if (capturePath.startsWith("header:")) {
    const header = response.headers[capturePath.slice("header:".length).toLowerCase()];
    return Array.isArray(header) ? header[0] : scalar(header);
  }
  if (capturePath === "body" || capturePath === "rawBody") {
    return typeof response.body === "string" ? response.body : response.rawBody;
  }
  return scalar(lookup(response.body, capturePath));
};

export const expandWriteStep = (
  step: WriteStep,
  variables: Record<string, string>,
): WriteStep => ({
  ...step,
  name: step.name ? interpolateString(step.name, variables) : step.name,
  path: interpolateString(step.path, variables),
  headers: step.headers
    ? Object.fromEntries(
        Object.entries(step.headers).map(([key, value]) => [
          interpolateString(key, variables),
          interpolateString(value, variables),
        ]),
      )
    : undefined,
  body: interpolateValue(step.body, variables),
});

const bodyText = (body: unknown): string | undefined => {
  if (body === undefined) return undefined;
  if (typeof body === "string") return body;
  return JSON.stringify(body);
};

const parseBody = (text: string): unknown => {
  if (text.trim().length === 0) return null;
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
};

const joinUrl = (base: string, route: string): string => {
  if (/^https?:\/\//i.test(route)) return route;
  return `${base.replace(/\/+$/, "")}${route.startsWith("/") ? "" : "/"}${route}`;
};

const runSide = async (
  base: string,
  scenario: WriteScenario,
  options: WriteReplayOptions,
): Promise<WriteStepResult[]> => {
  const variables: Record<string, string> = { ...parityPlaceholders(), ...(scenario.variables ?? {}) };
  const results: WriteStepResult[] = [];
  for (const step of scenario.steps) {
    const expanded = expandWriteStep(step, variables);
    const body = bodyText(expanded.body);
    const headers = { ...(expanded.headers ?? {}) };
    if (body !== undefined) headers["content-type"] ??= "application/json";
    let response: HttpResponse;
    try {
      response = await httpRequest(
        joinUrl(base, expanded.path),
        {
          method: expanded.method,
          headers,
          ...(body !== undefined ? { body } : {}),
          ...(options.timeoutMs !== undefined ? { timeoutMs: options.timeoutMs } : {}),
        },
        options.tls,
      );
    } catch (error) {
      results.push({
        name: expanded.name ?? `${expanded.method} ${expanded.path}`,
        method: expanded.method,
        path: expanded.path,
        status: 0,
        headers: {},
        body: null,
        rawBody: "",
        captured: {},
        expectedStatusOk: false,
        error: (error as Error).message,
      });
      break;
    }
    const parsed = parseBody(response.bodyText);
    const captured: Record<string, string> = {};
    for (const [name, capturePath] of Object.entries(expanded.capture ?? {})) {
      const value = captureValue(
        { status: response.status, headers: response.headers, body: parsed, rawBody: response.bodyText },
        capturePath,
      );
      if (value !== undefined) {
        captured[name] = value;
        variables[name] = value;
      }
    }
    const expectedStatusOk =
      !expanded.expectStatus || expanded.expectStatus.includes(response.status);
    results.push({
      name: expanded.name ?? `${expanded.method} ${expanded.path}`,
      method: expanded.method,
      path: expanded.path,
      status: response.status,
      headers: response.headers,
      body: parsed,
      rawBody: response.bodyText,
      captured,
      expectedStatusOk,
    });
  }
  return results;
};

const normalized = (result: WriteStepResult, step: WriteStep) =>
  normalizeResponse(
    {
      status: result.status,
      headers: result.headers,
      body: result.rawBody,
    },
    step.normalize,
  );

export const compareWriteResults = (
  scenario: WriteScenario,
  a: WriteStepResult[],
  b: WriteStepResult[],
): WriteStepComparison[] => {
  return scenario.steps.map((step, index) => {
    const left = a[index];
    const right = b[index];
    const name = step.name ?? `${step.method} ${step.path}`;
    if (!left || !right) {
      return {
        name,
        method: step.method,
        path: step.path,
        aStatus: left?.status ?? 0,
        bStatus: right?.status ?? 0,
        captured: {},
        differences: [
          {
            path: "/step",
            kind: left ? "missing-right" : "missing-left",
            left: left ? "executed" : "missing",
            right: right ? "executed" : "missing",
          },
        ],
        passed: false,
      };
    }
    const differences = diffResponses(normalized(left, step), normalized(right, step)).differences;
    if (left.error) {
      differences.push({ path: "/error", kind: "missing-right", left: left.error, right: undefined });
    }
    if (right.error) {
      differences.push({ path: "/error", kind: "missing-left", left: undefined, right: right.error });
    }
    if (!left.expectedStatusOk) {
      differences.push({
        path: "/expectedStatus",
        kind: "value",
        left: step.expectStatus?.join("|") ?? "any",
        right: left.status,
      });
    }
    if (!right.expectedStatusOk) {
      differences.push({
        path: "/expectedStatus",
        kind: "value",
        left: step.expectStatus?.join("|") ?? "any",
        right: right.status,
      });
    }
    const captured: Record<string, { a?: string; b?: string }> = {};
    for (const key of new Set([...Object.keys(left.captured), ...Object.keys(right.captured)])) {
      captured[key] = { a: left.captured[key], b: right.captured[key] };
    }
    return {
      name,
      method: step.method,
      path: step.path,
      aStatus: left.status,
      bStatus: right.status,
      captured,
      differences,
      passed: differences.length === 0,
    };
  });
};

export const assertWriteGuards = (options: {
  a: string;
  b: string;
  aDb?: string;
  bDb?: string;
  sourceDb?: string;
  confirmWrites: boolean;
}): void => {
  if (!options.confirmWrites) {
    throw new Error(
      "PARITY_WRITE_CONFIRMATION_REQUIRED: a write replay mutates two databases; pass --confirm-writes",
    );
  }
  const strip = (url: string): string => url.replace(/\/+$/, "");
  if (strip(options.a) === strip(options.b)) {
    throw new Error("PARITY_SERVICE_SAME: the two sides must be different services");
  }
  if (options.aDb && options.bDb) {
    assertDistinctDatabases({
      a: options.aDb,
      b: options.bDb,
      ...(options.sourceDb ? { source: options.sourceDb } : {}),
    });
  }
};

export const runWriteReplay = async (
  scenario: WriteScenario,
  options: WriteReplayOptions,
): Promise<WriteReplayReport> => {
  const a = await runSide(options.a, scenario, options);
  const b = await runSide(options.b, scenario, options);
  const steps = compareWriteResults(scenario, a, b);

  let db: DbDiffReport | undefined;
  let dbError: string | undefined;
  const dbChecked = !options.noDb && !scenario.skipDb && Boolean(options.aDb && options.bDb);
  if (dbChecked) {
    try {
      assertDistinctDatabases({
        a: options.aDb!,
        b: options.bDb!,
        ...(options.sourceDb ? { source: options.sourceDb } : {}),
      });
      const rules: DbDiffRules = {
        ...(scenario.dbRules ?? {}),
        ...(options.rules ?? {}),
        tables: {
          ...(scenario.dbRules?.tables ?? {}),
          ...(options.rules?.tables ?? {}),
        },
      };
      db = await diffDatabases({ a: options.aDb!, b: options.bDb!, rules });
    } catch (error) {
      dbError = (error as Error).message;
    }
  }

  const dbFailed = db
    ? db.summary.diff + db.summary.exactFailed
    : dbError
      ? 1
      : 0;
  return {
    mode: "write-replay",
    scenario: scenario.name,
    surface: scenario.surface ?? "edge",
    pair: {
      a: redactUrl(options.a),
      b: redactUrl(options.b),
      labelA: options.labelA ?? "ts",
      labelB: options.labelB ?? "rs",
      tls: Boolean(options.tls),
    },
    ...(options.aDb && options.bDb
      ? { databases: { a: redactUrl(options.aDb), b: redactUrl(options.bDb) } }
      : {}),
    steps,
    ...(db ? { db } : {}),
    ...(dbError ? { dbError } : {}),
    summary: {
      steps: steps.length,
      passed: steps.filter((step) => step.passed).length,
      failed: steps.filter((step) => !step.passed).length,
      differences: steps.reduce((total, step) => total + step.differences.length, 0),
      dbFailed,
      dbChecked,
    },
  };
};

export const writeReplayMarkdown = (report: WriteReplayReport): string => {
  const lines: string[] = [];
  lines.push("# Dual-database write parity");
  lines.push("");
  lines.push(`- Scenario: \`${report.scenario}\``);
  lines.push(`- Left: \`${report.pair.labelA}\` (${report.pair.a})`);
  lines.push(`- Right: \`${report.pair.labelB}\` (${report.pair.b})`);
  if (report.databases) {
    lines.push(`- Databases: A=${report.databases.a} B=${report.databases.b}`);
  }
  lines.push("");
  lines.push("| Step | Method | Path | A | B | Result |");
  lines.push("| :--- | :--- | :--- | ---: | ---: | :--- |");
  for (const step of report.steps) {
    lines.push(
      `| ${step.name.replaceAll("|", "\\|")} | ${step.method} | \`${step.path.replaceAll("|", "\\|")}\` | ` +
        `${step.aStatus} | ${step.bStatus} | ${step.passed ? "PASS" : "DIFF"} |`,
    );
  }
  lines.push("");
  for (const step of report.steps.filter((entry) => !entry.passed)) {
    lines.push(`### ${step.name}`);
    lines.push("");
    lines.push("```text");
    for (const line of formatDifferences(step.differences, 40)) lines.push(line);
    lines.push("```");
    lines.push("");
  }
  if (report.db) {
    lines.push("## Database diff");
    lines.push("");
    lines.push(
      `${report.db.summary.equal}/${report.db.summary.tables} tables equal, ` +
        `${report.db.summary.diff} table diff(s), ` +
        `${report.db.summary.exactChecks - report.db.summary.exactFailed}/${report.db.summary.exactChecks} exact checks passed.`,
    );
    lines.push("");
    for (const table of report.db.tables.filter((entry) => entry.status === "diff")) {
      lines.push(`- DIFF \`${table.table}\`: ${table.aCount}/${table.bCount}`);
    }
    for (const check of report.db.exact.filter((entry) => !entry.equal)) {
      lines.push(`- DIFF \`${check.name}\`: ${check.note ?? "rows differ"}`);
    }
    lines.push("");
  }
  if (report.dbError) {
    lines.push("## Database diff failed");
    lines.push("");
    lines.push("```text");
    lines.push(report.dbError);
    lines.push("```");
    lines.push("");
  }
  const { summary } = report;
  const verdict = summary.failed === 0 && summary.dbFailed === 0 ? "PASS" : "DIFFS";
  lines.push(
    `**Result: ${verdict}** — ${summary.passed}/${summary.steps} steps, ` +
      `${summary.differences} response difference(s), ` +
      (summary.dbChecked ? `${summary.dbFailed} database difference(s).` : "database diff skipped."),
  );
  lines.push("");
  return lines.join("\n");
};

interface CliOptions {
  scenario?: string;
  a?: string;
  b?: string;
  aDb?: string;
  bDb?: string;
  sourceDb?: string;
  rules?: string;
  confirmWrites: boolean;
  dryRun: boolean;
  noDb: boolean;
  restoreFixture?: string;
  yesDeleteData: boolean;
  json?: string | true;
  markdown?: string | true;
  ca?: string;
  cert?: string;
  key?: string;
  insecure: boolean;
  timeoutMs?: number;
  verbose: boolean;
  help: boolean;
}

const HELP = `Usage: bun backend-rs/tools/parity/write-replay.ts --scenario <file> [options]

Runs one ordered write scenario against two services and compares responses plus databases.

Required in a real run:
  --scenario <file>          Scenario JSON (default directory tests/parity-fixtures/writes).
  --a <url> --b <url>        TS and Rust service bases (or PARITY_TS_BASE_URL / PARITY_RS_BASE_URL).
  --confirm-writes           Acknowledge that both databases will be mutated.

Options:
  --a-db/--b-db <url>        Databases written by A and B (or PARITY_TS_DATABASE_URL / PARITY_RS_DATABASE_URL).
  --source <url>             Source database that must never be a target (or PARITY_SOURCE_DATABASE_URL).
  --rules <file>             Extra db-diff rules JSON (business keys, ignored columns).
  --no-db                    Skip the database diff.
  --restore-fixture <dir>    Restore the P0-T11 fixture into A and B first (needs --yes-delete-data).
  --yes-delete-data          Acknowledge the destructive fixture restore.
  --dry-run                  Load and print the plan; send no request.
  --ca/--cert/--key <path>   Client TLS material.
  --insecure                 Do not verify the server certificate (lab only).
  --timeout <ms>             Per-request timeout (default 30000).
  --json[=<path>]            Emit the JSON report (stdout when no path).
  --markdown[=<path>]        Emit a Markdown report (stdout when no path).
  --verbose
  --help
`;

const nextValue = (argv: string[], index: number, inline: string | undefined, flag: string): { value: string; index: number } => {
  if (inline !== undefined) return { value: inline, index };
  const value = argv[index + 1];
  if (value === undefined || value.startsWith("--")) throw new Error(`${flag} requires a value`);
  return { value, index: index + 1 };
};

export const parseWriteCli = (argv: string[]): CliOptions => {
  const options: CliOptions = {
    confirmWrites: false,
    dryRun: false,
    noDb: false,
    yesDeleteData: false,
    insecure: false,
    verbose: false,
    help: false,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const raw = argv[index]!;
    const [flag, inline] = raw.startsWith("--") ? raw.split("=", 2) : [raw, undefined];
    const take = (): { value: string; index: number } => nextValue(argv, index, inline, flag);
    switch (flag) {
      case "--scenario": {
        const next = take();
        options.scenario = next.value;
        index = next.index;
        break;
      }
      case "--a": {
        const next = take();
        options.a = next.value;
        index = next.index;
        break;
      }
      case "--b": {
        const next = take();
        options.b = next.value;
        index = next.index;
        break;
      }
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
      case "--source": {
        const next = take();
        options.sourceDb = next.value;
        index = next.index;
        break;
      }
      case "--rules": {
        const next = take();
        options.rules = next.value;
        index = next.index;
        break;
      }
      case "--restore-fixture": {
        const next = take();
        options.restoreFixture = next.value;
        index = next.index;
        break;
      }
      case "--ca": {
        const next = take();
        options.ca = next.value;
        index = next.index;
        break;
      }
      case "--cert": {
        const next = take();
        options.cert = next.value;
        index = next.index;
        break;
      }
      case "--key": {
        const next = take();
        options.key = next.value;
        index = next.index;
        break;
      }
      case "--confirm-writes":
        options.confirmWrites = true;
        break;
      case "--dry-run":
        options.dryRun = true;
        break;
      case "--no-db":
        options.noDb = true;
        break;
      case "--yes-delete-data":
        options.yesDeleteData = true;
        break;
      case "--insecure":
        options.insecure = true;
        break;
      case "--timeout": {
        const next = nextValue(argv, index, inline, flag);
        const parsed = Number.parseInt(next.value, 10);
        if (!Number.isFinite(parsed) || parsed <= 0) throw new Error("--timeout must be a positive integer");
        options.timeoutMs = parsed;
        index = next.index;
        break;
      }
      case "--json":
        options.json = inline !== undefined ? inline : true;
        break;
      case "--markdown":
        options.markdown = inline !== undefined ? inline : true;
        break;
      case "--verbose":
        options.verbose = true;
        break;
      case "--help":
      case "-h":
        options.help = true;
        break;
      default:
        if (flag.startsWith("-")) throw new Error(`unknown option ${raw}`);
        throw new Error(`unexpected argument ${raw}`);
    }
  }
  return options;
};

const writeOutput = (target: string | true, content: string, label: string): void => {
  if (target === true) {
    console.log(content);
    return;
  }
  const resolved = path.resolve(target);
  fs.mkdirSync(path.dirname(resolved), { recursive: true });
  fs.writeFileSync(resolved, content.endsWith("\n") ? content : `${content}\n`, "utf8");
  console.log(`${label} report: ${resolved}`);
};

const main = async (): Promise<number> => {
  let options: CliOptions;
  try {
    options = parseWriteCli(process.argv.slice(2));
  } catch (error) {
    console.error((error as Error).message);
    console.error(HELP);
    return 2;
  }
  if (options.help) {
    console.log(HELP);
    return 0;
  }
  const scenarioPath = options.scenario ?? DEFAULT_WRITE_DIR;
  try {
    const scenario = loadWriteScenario(scenarioPath);
    const a = options.a ?? process.env.PARITY_TS_BASE_URL;
    const b = options.b ?? process.env.PARITY_RS_BASE_URL;
    const aDb = options.aDb ?? process.env.PARITY_TS_DATABASE_URL;
    const bDb = options.bDb ?? process.env.PARITY_RS_DATABASE_URL;
    const sourceDb = options.sourceDb ?? process.env.PARITY_SOURCE_DATABASE_URL;
    if (!a || !b) {
      console.error("PARITY_SERVICE_MISSING: pass --a/--b or set PARITY_TS_BASE_URL and PARITY_RS_BASE_URL");
      return 2;
    }
    if (!options.noDb && !scenario.skipDb && (!aDb || !bDb)) {
      console.error(
        "PARITY_DATABASE_MISSING: pass --a-db/--b-db (or PARITY_TS_DATABASE_URL/PARITY_RS_DATABASE_URL), or use --no-db",
      );
      return 2;
    }
    if (options.dryRun) {
      console.log(`Scenario: ${scenario.name} (${scenario.steps.length} steps, surface ${scenario.surface ?? "edge"})`);
      console.log(`A: ${a}  B: ${b}`);
      if (aDb && bDb) console.log(`A db: ${redactUrl(aDb)}  B db: ${redactUrl(bDb)}`);
      for (const [index, step] of scenario.steps.entries()) {
        console.log(`  ${index + 1}. ${step.method} ${step.path}${step.capture ? ` capture ${Object.keys(step.capture).join(",")}` : ""}`);
      }
      return 0;
    }
    assertWriteGuards({
      a,
      b,
      ...(aDb ? { aDb } : {}),
      ...(bDb ? { bDb } : {}),
      ...(sourceDb ? { sourceDb } : {}),
      confirmWrites: options.confirmWrites,
    });
    if (options.restoreFixture) {
      if (!options.yesDeleteData) {
        console.error(
          "PARITY_RESTORE_CONFIRMATION_REQUIRED: --restore-fixture drops and recreates objects; add --yes-delete-data",
        );
        return 2;
      }
      if (!aDb || !bDb) {
        console.error("PARITY_DATABASE_MISSING: --restore-fixture needs --a-db and --b-db");
        return 2;
      }
      if (sourceDb) {
        assertDistinctDatabases({ a: aDb, b: bDb, source: sourceDb });
      }
      restoreFixture(aDb, path.resolve(options.restoreFixture));
      restoreFixture(bDb, path.resolve(options.restoreFixture));
    }
    const tlsPaths = {
      ca: options.ca ?? process.env.PARITY_CORE_CA,
      cert: options.cert ?? process.env.PARITY_CORE_CERT,
      key: options.key ?? process.env.PARITY_CORE_KEY,
    };
    const tls: TlsMaterial | undefined =
      tlsPaths.ca || tlsPaths.cert || tlsPaths.key || options.insecure
        ? {
            ...(tlsPaths.ca ? { ca: tlsPaths.ca } : {}),
            ...(tlsPaths.cert ? { cert: tlsPaths.cert } : {}),
            ...(tlsPaths.key ? { key: tlsPaths.key } : {}),
            rejectUnauthorized: !options.insecure,
          }
        : undefined;
    const report = await runWriteReplay(scenario, {
      scenario: scenarioPath,
      a,
      b,
      ...(aDb ? { aDb } : {}),
      ...(bDb ? { bDb } : {}),
      ...(sourceDb ? { sourceDb } : {}),
      ...(options.rules
        ? { rules: JSON.parse(fs.readFileSync(path.resolve(options.rules), "utf8")) as DbDiffRules }
        : {}),
      ...(tls ? { tls } : {}),
      ...(options.timeoutMs !== undefined ? { timeoutMs: options.timeoutMs } : {}),
      noDb: options.noDb,
    });
    if (options.json === true) {
      console.log(JSON.stringify(report, null, 2));
    } else {
      console.log(
        `Write replay — ${report.scenario}: ${report.summary.passed}/${report.summary.steps} steps, ` +
          `${report.summary.differences} response difference(s)` +
          (report.summary.dbChecked ? `, ${report.summary.dbFailed} database difference(s)` : ", database diff skipped"),
      );
      for (const step of report.steps) {
        console.log(
          `  [${step.passed ? "PASS" : "FAIL"}] ${step.name} (${step.method} ${step.path}) ` +
            `status ${step.aStatus}/${step.bStatus}`,
        );
        if (!step.passed) {
          for (const line of formatDifferences(step.differences, options.verbose ? 40 : 10)) {
            console.log(`         ${line}`);
          }
        }
      }
      if (typeof options.json === "string") {
        writeOutput(options.json, `${JSON.stringify(report, null, 2)}\n`, "JSON");
      }
    }
    if (options.markdown !== undefined) {
      writeOutput(options.markdown, writeReplayMarkdown(report), "Markdown");
    }
    return report.summary.failed === 0 && report.summary.dbFailed === 0 ? 0 : 1;
  } catch (error) {
    console.error(`PARITY_WRITE_HARNESS_FAILED: ${(error as Error).message}`);
    if (options.verbose) console.error((error as Error).stack);
    return 2;
  }
};

if (import.meta.main) {
  process.exitCode = await main();
}
