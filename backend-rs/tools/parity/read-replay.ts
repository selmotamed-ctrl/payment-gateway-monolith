/**
 * Read replay against already-running services (P0-T10).
 *
 * `replay.ts` compares two edges booted by the harness against an in-process fake core. This
 * runner complements it: it sends the same GET/HEAD fixtures to two **deployed** bases, for
 * example the TS edge and the Rust edge, or the TS core and the Rust core, and compares the
 * normalised responses.
 *
 * Read-only by construction: every case is checked with `assertReadOnlyMethod` before a socket is
 * opened. The runner never restores, seeds or writes; point it at two databases that already hold
 * the same fixture.
 *
 * Run:
 *   PARITY_TS_BASE_URL=http://127.0.0.1:5101 \
 *   PARITY_RS_BASE_URL=http://127.0.0.1:7101 \
 *     bun backend-rs/tools/parity/read-replay.ts --surface edge
 *
 *   EDGE_UNDER_TEST=rs bun backend-rs/tools/parity/read-replay.ts \
 *     --a https://core-ts:4000 --b https://core-rs:4010 --surface core \
 *     --ca certs/ca.crt --cert certs/client.crt --key certs/client.key
 *
 * Exit codes: 0 equal, 1 differences, 2 configuration/harness error.
 */

import fs from "node:fs";
import path from "node:path";
import { FIXTURES_ROOT, expandCasePlaceholders } from "./fixtures";
import { parityPlaceholders } from "./replay";
import {
  assertReadOnlyMethod,
  httpRequest,
  isHttps,
  redactUrl,
  type HttpResponse,
  type TlsMaterial,
} from "./http-client";
import {
  diffResponses,
  formatDifferences,
  normalizeResponse,
  ruleTableLines,
  type DiffEntry,
  type NormalizeOptions,
} from "./normalize";

export type ReplaySurface = "edge" | "core";

export interface ReadCase {
  name?: string;
  method: string;
  path: string;
  headers?: Record<string, string>;
  body?: unknown;
  normalize?: NormalizeOptions;
  /** Statuses that are acceptable for both sides. Undefined means "do not assert". */
  expectStatus?: number[];
  notes?: string;
}

export interface ReadFixtureFile {
  name?: string;
  surface: ReplaySurface;
  cases: ReadCase[];
  source: string;
}

export interface ReadCaseResult {
  name: string;
  method: string;
  path: string;
  aStatus: number;
  bStatus: number;
  expectedStatus?: number[];
  expectedStatusOk: boolean;
  differences: DiffEntry[];
  passed: boolean;
}

export interface ReadFixtureResult {
  name: string;
  source: string;
  surface: ReplaySurface;
  cases: ReadCaseResult[];
  passed: number;
  failed: number;
}

export interface ReadReplayReport {
  mode: "read-replay";
  surface: ReplaySurface;
  pair: { a: string; b: string; labelA: string; labelB: string; tls: boolean };
  fixtures: ReadFixtureResult[];
  summary: {
    fixtures: number;
    cases: number;
    passed: number;
    failed: number;
    differences: number;
  };
}

export interface ReadReplayOptions {
  /** Left/source base URL (the TS implementation in a normal run). */
  a: string;
  /** Right/target base URL (the Rust implementation). */
  b: string;
  fixtures?: string;
  surface?: ReplaySurface;
  tls?: TlsMaterial;
  only?: string[];
  timeoutMs?: number;
  labelA?: string;
  labelB?: string;
}

export const DEFAULT_READ_DIRS: Record<ReplaySurface, string> = {
  edge: path.join(FIXTURES_ROOT, "reads"),
  core: path.join(FIXTURES_ROOT, "core-reads"),
};

const surfaceFromPath = (file: string): ReplaySurface =>
  path.basename(path.dirname(file)) === "core-reads" ? "core" : "edge";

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

const normalizeReadCase = (value: unknown, source: string, fallback: ReplaySurface): ReadFixtureFile => {
  const record = value as { name?: unknown; surface?: unknown; cases?: unknown };
  const rawCases = Array.isArray(value) ? value : record.cases;
  if (!Array.isArray(rawCases)) {
    throw new Error(`${source}: expected a JSON list of cases or { surface, cases: [...] }`);
  }
  const surface: ReplaySurface =
    record.surface === "core" || record.surface === "edge"
      ? record.surface
      : fallback;
  const cases: ReadCase[] = rawCases.map((entry, index) => {
    if (entry === null || typeof entry !== "object") {
      throw new Error(`${source}: case ${index} is not an object`);
    }
    const candidate = entry as Record<string, unknown>;
    if (typeof candidate.method !== "string" || typeof candidate.path !== "string") {
      throw new Error(`${source}: case ${index} needs a string method and path`);
    }
    assertReadOnlyMethod(candidate.method);
    let expectStatus: number[] | undefined;
    if (typeof candidate.expectStatus === "number") {
      expectStatus = [candidate.expectStatus];
    } else if (Array.isArray(candidate.expectStatus)) {
      expectStatus = candidate.expectStatus.map((status) => {
        if (typeof status !== "number") {
          throw new Error(`${source}: case ${index} has a non-numeric expectStatus`);
        }
        return status;
      });
    }
    return {
      name: typeof candidate.name === "string" ? candidate.name : undefined,
      method: candidate.method.toUpperCase(),
      path: candidate.path,
      headers:
        candidate.headers !== undefined && candidate.headers !== null
          ? (candidate.headers as Record<string, string>)
          : undefined,
      body: candidate.body,
      normalize:
        candidate.normalize !== undefined && candidate.normalize !== null
          ? (candidate.normalize as NormalizeOptions)
          : undefined,
      expectStatus,
      notes: typeof candidate.notes === "string" ? candidate.notes : undefined,
    } satisfies ReadCase;
  });
  return {
    name: typeof record.name === "string" ? record.name : path.basename(source, ".json"),
    surface,
    cases,
    source,
  };
};

export const loadReadFixtures = (options: {
  input?: string;
  surface?: ReplaySurface;
  only?: string[];
} = {}): ReadFixtureFile[] => {
  const surface = options.surface ?? "edge";
  const input = path.resolve(options.input ?? DEFAULT_READ_DIRS[surface]);
  const files = listJsonFiles(input);
  if (files.length === 0) throw new Error(`PARITY_FIXTURES_MISSING: no JSON files in ${input}`);
  const fixtures = files.map((file) =>
    normalizeReadCase(readJson<unknown>(file), file, surfaceFromPath(file)),
  );
  const filtered = options.only && options.only.length > 0
    ? fixtures
        .map((fixture) => ({
          ...fixture,
          cases: fixture.cases.filter((entry) => {
            const name = entry.name ?? `${entry.method} ${entry.path}`;
            return options.only!.some((needle) => name.includes(needle));
          }),
        }))
        .filter((fixture) => fixture.cases.length > 0)
    : fixtures;
  if (filtered.length === 0) {
    throw new Error(`PARITY_FIXTURES_MISSING: no case matched ${options.only?.join(", ")}`);
  }
  return filtered;
};

const joinUrl = (base: string, route: string): string => {
  if (/^https?:\/\//i.test(route)) return route;
  const left = base.replace(/\/+$/, "");
  const right = route.startsWith("/") ? route : `/${route}`;
  return `${left}${right}`;
};

const caseBody = (fixtureCase: ReadCase): string | undefined => {
  if (fixtureCase.body === undefined) return undefined;
  if (typeof fixtureCase.body === "string") return fixtureCase.body;
  return JSON.stringify(fixtureCase.body);
};

const requestCase = async (
  base: string,
  fixtureCase: ReadCase,
  tls: TlsMaterial | undefined,
  timeoutMs: number | undefined,
): Promise<HttpResponse> => {
  assertReadOnlyMethod(fixtureCase.method);
  const headers = { ...(fixtureCase.headers ?? {}) };
  const body = caseBody(fixtureCase);
  if (body !== undefined) headers["content-type"] ??= "application/json";
  return httpRequest(
    joinUrl(base, fixtureCase.path),
    {
      method: fixtureCase.method,
      headers,
      ...(body !== undefined ? { body } : {}),
      ...(timeoutMs !== undefined ? { timeoutMs } : {}),
    },
    tls,
  );
};

const normalize = (response: HttpResponse, options: NormalizeOptions | undefined) =>
  normalizeResponse(
    { status: response.status, headers: response.headers, body: response.bodyText },
    options,
  );

const expectedStatusDifference = (
  expected: number[] | undefined,
  actual: number,
): DiffEntry[] => {
  if (!expected || expected.length === 0 || expected.includes(actual)) return [];
  return [
    {
      path: "/status",
      kind: "value",
      left: expected.join("|"),
      right: actual,
    },
  ];
};

const caseName = (fixtureCase: ReadCase): string =>
  fixtureCase.name ?? `${fixtureCase.method} ${fixtureCase.path}`;

export const runReadReplay = async (options: ReadReplayOptions): Promise<ReadReplayReport> => {
  const surface = options.surface ?? "edge";
  const fixtures = loadReadFixtures({
    ...(options.fixtures !== undefined ? { input: options.fixtures } : {}),
    surface,
    ...(options.only ? { only: options.only } : {}),
  });
  const variables = parityPlaceholders();
  const hasTls = Boolean(options.tls);
  const fixtureResults: ReadFixtureResult[] = [];

  for (const fixture of fixtures) {
    const cases: ReadCaseResult[] = [];
    for (const rawCase of fixture.cases) {
      const fixtureCase = expandCasePlaceholders(rawCase as never, variables) as ReadCase;
      const a = await requestCase(options.a, fixtureCase, options.tls, options.timeoutMs);
      const b = await requestCase(options.b, fixtureCase, options.tls, options.timeoutMs);
      const differences = diffResponses(normalize(a, fixtureCase.normalize), normalize(b, fixtureCase.normalize)).differences;
      const expected = expectedStatusDifference(fixtureCase.expectStatus, a.status);
      if (expected.length > 0) differences.push(...expected);
      if (fixtureCase.expectStatus && !fixtureCase.expectStatus.includes(b.status)) {
        differences.push({
          path: "/status",
          kind: "value",
          left: fixtureCase.expectStatus.join("|"),
          right: b.status,
        });
      }
      cases.push({
        name: caseName(fixtureCase),
        method: fixtureCase.method,
        path: fixtureCase.path,
        aStatus: a.status,
        bStatus: b.status,
        ...(fixtureCase.expectStatus ? { expectedStatus: fixtureCase.expectStatus } : {}),
        expectedStatusOk:
          !fixtureCase.expectStatus ||
          (fixtureCase.expectStatus.includes(a.status) && fixtureCase.expectStatus.includes(b.status)),
        differences,
        passed: differences.length === 0,
      });
    }
    fixtureResults.push({
      name: fixture.name ?? fixture.source,
      source: fixture.source,
      surface: fixture.surface,
      cases,
      passed: cases.filter((entry) => entry.passed).length,
      failed: cases.filter((entry) => !entry.passed).length,
    });
  }

  const all = fixtureResults.flatMap((fixture) => fixture.cases);
  return {
    mode: "read-replay",
    surface,
    pair: {
      a: redactUrl(options.a),
      b: redactUrl(options.b),
      labelA: options.labelA ?? "ts",
      labelB: options.labelB ?? "rs",
      tls: hasTls,
    },
    fixtures: fixtureResults,
    summary: {
      fixtures: fixtureResults.length,
      cases: all.length,
      passed: all.filter((entry) => entry.passed).length,
      failed: all.filter((entry) => !entry.passed).length,
      differences: all.reduce((total, entry) => total + entry.differences.length, 0),
    },
  };
};

export const readReplayMarkdown = (report: ReadReplayReport): string => {
  const lines: string[] = [];
  lines.push("# HTTP read parity");
  lines.push("");
  lines.push(`- Surface: \`${report.surface}\``);
  lines.push(`- Left: \`${report.pair.labelA}\` (${report.pair.a})`);
  lines.push(`- Right: \`${report.pair.labelB}\` (${report.pair.b})`);
  lines.push(`- TLS client material: ${report.pair.tls ? "yes" : "no"}`);
  lines.push("");
  for (const fixture of report.fixtures) {
    lines.push(`## ${fixture.name}`);
    lines.push("");
    lines.push("| Case | Method | Path | Left | Right | Result |");
    lines.push("| :--- | :--- | :--- | ---: | ---: | :--- |");
    for (const entry of fixture.cases) {
      lines.push(
        `| ${entry.name.replaceAll("|", "\\|")} | ${entry.method} | \`${entry.path.replaceAll("|", "\\|")}\` | ` +
          `${entry.aStatus} | ${entry.bStatus} | ${entry.passed ? "PASS" : "DIFF"} |`,
      );
    }
    lines.push("");
    for (const entry of fixture.cases.filter((candidate) => !candidate.passed)) {
      lines.push(`### ${entry.name}`);
      lines.push("");
      lines.push("```text");
      for (const line of formatDifferences(entry.differences, 40)) lines.push(line);
      lines.push("```");
      lines.push("");
    }
  }
  const { summary } = report;
  lines.push(
    `**Result: ${summary.failed === 0 ? "PASS" : "DIFFS"}** — ` +
      `${summary.passed}/${summary.cases} cases, ${summary.differences} difference(s) across ${summary.fixtures} fixture file(s).`,
  );
  lines.push("");
  return lines.join("\n");
};

export const printReadReport = (report: ReadReplayReport, verbose: boolean): void => {
  console.log(`Read replay — ${report.pair.labelA} (${report.pair.a}) vs ${report.pair.labelB} (${report.pair.b})`);
  console.log(`Surface: ${report.surface}${report.pair.tls ? " (client TLS)" : ""}`);
  for (const fixture of report.fixtures) {
    console.log(`\n${fixture.name}: ${fixture.cases.length} cases — ${fixture.passed} passed, ${fixture.failed} failed`);
    for (const entry of fixture.cases) {
      console.log(
        `  [${entry.passed ? "PASS" : "FAIL"}] ${entry.name} (${entry.method} ${entry.path}) ` +
          `status ${entry.aStatus}/${entry.bStatus}`,
      );
      if (!entry.passed) {
        for (const line of formatDifferences(entry.differences, verbose ? 40 : 10)) {
          console.log(`         ${line}`);
        }
      }
    }
  }
  const { summary } = report;
  console.log(
    `\nRESULT: ${summary.failed === 0 ? "PASS" : "DIFFS"} — ${summary.passed}/${summary.cases} cases, ` +
      `${summary.differences} difference(s)`,
  );
};

interface CliOptions {
  a?: string;
  b?: string;
  selfCheck: boolean;
  surface: ReplaySurface;
  fixtures?: string;
  only: string[];
  json?: string | true;
  markdown?: string | true;
  ca?: string;
  cert?: string;
  key?: string;
  insecure: boolean;
  timeoutMs?: number;
  verbose: boolean;
  printRules: boolean;
  help: boolean;
}

const HELP = `Usage: bun backend-rs/tools/parity/read-replay.ts [options]

Sends read-only fixtures to two running services and compares normalised responses.

Options:
  --a <url>                  Left/source base (default PARITY_TS_BASE_URL or PARITY_TS_CORE_URL).
  --b <url>                  Right/target base (default PARITY_RS_BASE_URL or PARITY_RS_CORE_URL).
  --ts-vs-ts                 Run both sides against --a (harness self-check).
  --surface edge|core        Fixture set (default edge).
  --fixtures <path>          Fixture file or directory.
  --only <text>              Only cases whose name contains the text (repeatable).
  --ca/--cert/--key <path>   Client TLS material for an HTTPS core.
  --insecure                 Do not verify the server certificate (lab only).
  --timeout <ms>             Per-request timeout (default 30000).
  --json[=<path>]            Emit the JSON report (stdout when no path).
  --markdown[=<path>]        Emit a Markdown report (stdout when no path).
  --verbose                  More diff lines.
  --print-rules              Print the normalisation rules and exit.
  --help

Environment:
  EDGE_UNDER_TEST=ts|rs      Chooses the default right-hand label/pair.
  PARITY_TS_BASE_URL         Left edge.
  PARITY_RS_BASE_URL         Right edge.
  PARITY_TS_CORE_URL         Left core.
  PARITY_RS_CORE_URL         Right core.
  PARITY_MERCHANT_TOKEN      Synthetic merchant session for fixtures.
  PARITY_ADMIN_TOKEN         Synthetic admin session for fixtures.
  PARITY_CORE_CA/CERT/KEY    Client TLS paths (same as --ca/--cert/--key).
`;

const nextValue = (argv: string[], index: number, inline: string | undefined, flag: string): { value: string; index: number } => {
  if (inline !== undefined) return { value: inline, index };
  const value = argv[index + 1];
  if (value === undefined || value.startsWith("--")) throw new Error(`${flag} requires a value`);
  return { value, index: index + 1 };
};

export const parseReadCli = (argv: string[]): CliOptions => {
  const options: CliOptions = {
    selfCheck: false,
    surface: "edge",
    only: [],
    insecure: false,
    verbose: false,
    printRules: false,
    help: false,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const raw = argv[index]!;
    const [flag, inline] = raw.startsWith("--") ? raw.split("=", 2) : [raw, undefined];
    switch (flag) {
      case "--a": {
        const next = nextValue(argv, index, inline, flag);
        options.a = next.value;
        index = next.index;
        break;
      }
      case "--b": {
        const next = nextValue(argv, index, inline, flag);
        options.b = next.value;
        index = next.index;
        break;
      }
      case "--ts-vs-ts":
        options.selfCheck = true;
        break;
      case "--surface": {
        const next = nextValue(argv, index, inline, flag);
        if (next.value !== "edge" && next.value !== "core") {
          throw new Error(`--surface must be edge or core, got ${next.value}`);
        }
        options.surface = next.value;
        index = next.index;
        break;
      }
      case "--fixtures": {
        const next = nextValue(argv, index, inline, flag);
        options.fixtures = next.value;
        index = next.index;
        break;
      }
      case "--only": {
        const next = nextValue(argv, index, inline, flag);
        options.only.push(next.value);
        index = next.index;
        break;
      }
      case "--ca": {
        const next = nextValue(argv, index, inline, flag);
        options.ca = next.value;
        index = next.index;
        break;
      }
      case "--cert": {
        const next = nextValue(argv, index, inline, flag);
        options.cert = next.value;
        index = next.index;
        break;
      }
      case "--key": {
        const next = nextValue(argv, index, inline, flag);
        options.key = next.value;
        index = next.index;
        break;
      }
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
      case "--print-rules":
        options.printRules = true;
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

const resolveUrls = (options: CliOptions): { a: string; b: string } => {
  const core = options.surface === "core";
  const envA = core ? process.env.PARITY_TS_CORE_URL ?? process.env.PARITY_TS_BASE_URL : process.env.PARITY_TS_BASE_URL;
  const envB = core ? process.env.PARITY_RS_CORE_URL ?? process.env.PARITY_RS_BASE_URL : process.env.PARITY_RS_BASE_URL;
  const a = options.a ?? envA;
  const b = options.selfCheck ? a : options.b ?? envB;
  if (!a) {
    throw new Error(
      "PARITY_TS_URL_MISSING: pass --a <url> or set " +
        (core ? "PARITY_TS_CORE_URL" : "PARITY_TS_BASE_URL"),
    );
  }
  if (!b) {
    throw new Error(
      "PARITY_RS_URL_MISSING: pass --b <url> or set " +
        (core ? "PARITY_RS_CORE_URL" : "PARITY_RS_BASE_URL") +
        " (EDGE_UNDER_TEST=rs selects the Rust side)",
    );
  }
  return { a, b };
};

const main = async (): Promise<number> => {
  let options: CliOptions;
  try {
    options = parseReadCli(process.argv.slice(2));
  } catch (error) {
    console.error((error as Error).message);
    console.error(HELP);
    return 2;
  }
  if (options.help) {
    console.log(HELP);
    return 0;
  }
  if (options.printRules) {
    console.log("id\tscope\tmatch\taction");
    for (const line of ruleTableLines()) console.log(line);
    return 0;
  }
  let urls: { a: string; b: string };
  try {
    urls = resolveUrls(options);
  } catch (error) {
    console.error((error as Error).message);
    return 2;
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
  if (options.surface === "core" && (isHttps(urls.a) || isHttps(urls.b)) && (!tls?.cert || !tls?.key)) {
    console.error(
      "PARITY_TLS_REQUIRED: an HTTPS core needs --cert/--key (or PARITY_CORE_CERT/PARITY_CORE_KEY)",
    );
    return 2;
  }
  try {
    const report = await runReadReplay({
      a: urls.a,
      b: urls.b,
      ...(options.fixtures !== undefined ? { fixtures: options.fixtures } : {}),
      surface: options.surface,
      ...(tls ? { tls } : {}),
      ...(options.only.length > 0 ? { only: options.only } : {}),
      ...(options.timeoutMs !== undefined ? { timeoutMs: options.timeoutMs } : {}),
      labelA: options.surface === "core" ? "ts-core" : "ts",
      labelB: options.surface === "core" ? "rs-core" : "rs",
    });
    if (options.json === true) {
      console.log(JSON.stringify(report, null, 2));
    } else {
      printReadReport(report, options.verbose);
      if (typeof options.json === "string") {
        writeOutput(options.json, `${JSON.stringify(report, null, 2)}\n`, "JSON");
      }
    }
    if (options.markdown !== undefined) {
      writeOutput(options.markdown, readReplayMarkdown(report), "Markdown");
    }
    return report.summary.failed === 0 ? 0 : 1;
  } catch (error) {
    console.error(`PARITY_HARNESS_FAILED: ${(error as Error).message}`);
    if (options.verbose) console.error((error as Error).stack);
    return 2;
  }
};

if (import.meta.main) {
  process.exitCode = await main();
}
