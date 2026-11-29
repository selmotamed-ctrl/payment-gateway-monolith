/**
 * Parity report generator (P0-T10 / P5-T09 gate).
 *
 * Collects the evidence produced by the harness and produces one verdict:
 *
 *   read replay  (read-replay.ts --json)   HTTP responses
 *   write replay (write-replay.ts --json)  responses + dual-DB diff
 *   db diff      (db-diff.ts --json)       database-only comparison
 *   migrator     (migrate status --json)   schema compatibility
 *   route ledger (status.json)             live-rs / ported / scaffold / deferred / todo counts
 *
 * A run is PASS when every supplied evidence source is green and at least one source exists.
 * `cutoverReady` is stricter: read, write, db and migrate must all be present and green. A report
 * with no evidence is INCOMPLETE, never PASS: an empty cutover gate cannot pass.
 *
 * Run:
 *   bun backend-rs/tools/parity/report.ts \
 *     --read /tmp/parity/read.json --write /tmp/parity/write.json \
 *     --status backend-rs/tools/parity/status.json \
 *     --json /tmp/parity/report.json --markdown /tmp/parity/REPORT.md --check
 *
 *   bun backend-rs/tools/parity/report.ts --read ... --write ... --cutover --prefix checkout
 *
 * Exit codes: 0 PASS (and cutover ready when asked), 1 FAIL/INCOMPLETE/blocked, 2 usage/IO.
 */

import fs from "node:fs";
import path from "node:path";
import type { ReadReplayReport } from "./read-replay";
import type { WriteReplayReport } from "./write-replay";
import type { DbDiffReport } from "./db-diff";

export interface RouteStatusFile {
  version: number;
  statuses: Record<
    string,
    "live-rs" | "ported" | "scaffold" | "deferred" | "todo"
  >;
}

export interface MigrateStatusEvidence {
  upToDate?: boolean;
  persistenceInitialized?: boolean;
  schemaCompatible?: boolean;
  pending?: unknown[];
  failed?: unknown[];
  modified?: unknown[];
  missingLocally?: unknown[];
}

export interface ParityReportInput {
  read?: ReadReplayReport;
  write?: WriteReplayReport;
  db?: DbDiffReport;
  migrate?: MigrateStatusEvidence;
  routes?: RouteStatusFile;
  implementation?: string;
}

export interface ParityCheck {
  name: string;
  source: string;
  status: "pass" | "fail" | "missing";
  detail: string;
}

export interface ParityReport {
  generatedAt: string;
  implementation: string;
  verdict: "PASS" | "FAIL" | "INCOMPLETE";
  cutoverReady: boolean;
  checks: ParityCheck[];
  routes?: {
    total: number;
    liveRs: number;
    ported: number;
    scaffold: number;
    deferred: number;
    todo: number;
  };
  summary: {
    evidenceSources: number;
    failed: number;
    missing: number;
  };
}

const DEFAULT_STATUS = path.resolve(import.meta.dir, "status.json");

const readJson = <T>(file: string): T => JSON.parse(fs.readFileSync(file, "utf8")) as T;

const readCheck = (report: ReadReplayReport | undefined, source: string): ParityCheck => {
  if (!report) {
    return { name: "read-replay", source, status: "missing", detail: "no read replay report" };
  }
  const failed = report.summary.failed;
  return {
    name: "read-replay",
    source,
    status: failed === 0 && report.summary.cases > 0 ? "pass" : "fail",
    detail: `${report.summary.passed}/${report.summary.cases} cases, ${report.summary.differences} difference(s)`,
  };
};

const writeCheck = (report: WriteReplayReport | undefined, source: string): ParityCheck => {
  if (!report) {
    return { name: "write-replay", source, status: "missing", detail: "no write replay report" };
  }
  const failed = report.summary.failed + report.summary.dbFailed;
  return {
    name: "write-replay",
    source,
    status: failed === 0 && report.summary.steps > 0 ? "pass" : "fail",
    detail:
      `${report.summary.passed}/${report.summary.steps} steps, ` +
      `${report.summary.differences} response difference(s), ` +
      `${report.summary.dbChecked ? `${report.summary.dbFailed} database difference(s)` : "database diff skipped"}`,
  };
};

const dbCheck = (report: DbDiffReport | undefined, source: string): ParityCheck => {
  if (!report) {
    return { name: "db-diff", source, status: "missing", detail: "no database diff report" };
  }
  const failed = report.summary.diff + report.summary.exactFailed;
  return {
    name: "db-diff",
    source,
    status: failed === 0 ? "pass" : "fail",
    detail:
      `${report.summary.equal}/${report.summary.tables} tables equal, ` +
      `${report.summary.diff} table diff(s), ` +
      `${report.summary.exactChecks - report.summary.exactFailed}/${report.summary.exactChecks} exact checks`,
  };
};

const migrateCheck = (
  report: MigrateStatusEvidence | undefined,
  source: string,
): ParityCheck => {
  if (!report) {
    return { name: "migrate-status", source, status: "missing", detail: "no migrate status report" };
  }
  const pending = report.pending?.length ?? 0;
  const failed = report.failed?.length ?? 0;
  const modified = report.modified?.length ?? 0;
  const missing = report.missingLocally?.length ?? 0;
  const ok =
    report.upToDate === true &&
    failed === 0 &&
    modified === 0 &&
    missing === 0 &&
    report.schemaCompatible !== false;
  return {
    name: "migrate-status",
    source,
    status: ok ? "pass" : "fail",
    detail: `upToDate=${String(report.upToDate ?? false)}, pending=${pending}, failed=${failed}, modified=${modified}, missing=${missing}`,
  };
};

export const routeCounts = (routes: RouteStatusFile | undefined): ParityReport["routes"] => {
  if (!routes) return undefined;
  const values = Object.values(routes.statuses);
  return {
    total: values.length,
    liveRs: values.filter((value) => value === "live-rs").length,
    ported: values.filter((value) => value === "ported").length,
    scaffold: values.filter((value) => value === "scaffold").length,
    deferred: values.filter((value) => value === "deferred").length,
    todo: values.filter((value) => value === "todo").length,
  };
};

export const buildParityReport = (input: ParityReportInput): ParityReport => {
  const checks: ParityCheck[] = [
    readCheck(input.read, "read-replay"),
    writeCheck(input.write, "write-replay"),
    dbCheck(input.db, "db-diff"),
    migrateCheck(input.migrate, "migrate-status"),
  ];
  const supplied = checks.filter((check) => check.status !== "missing");
  const failed = checks.filter((check) => check.status === "fail").length;
  const missing = checks.filter((check) => check.status === "missing").length;
  const verdict: ParityReport["verdict"] =
    supplied.length === 0 ? "INCOMPLETE" : failed > 0 ? "FAIL" : "PASS";
  // `cutoverReady` is deliberately strict: read + write + db + migrate all present and green.
  const cutoverReady = verdict === "PASS" && checks.every((check) => check.status === "pass");
  return {
    generatedAt: new Date().toISOString(),
    implementation: input.implementation ?? (process.env.EDGE_UNDER_TEST === "rs" ? "rs" : "ts"),
    verdict,
    cutoverReady,
    checks,
    ...(input.routes ? { routes: routeCounts(input.routes) } : {}),
    summary: {
      evidenceSources: supplied.length,
      failed,
      missing,
    },
  };
};

export interface CutoverCheck {
  ready: boolean;
  reasons: string[];
  prefix: string;
  routes: { key: string; status: string }[];
}

export const checkCutover = (
  report: ParityReport,
  routes: RouteStatusFile | undefined,
  prefix: string,
): CutoverCheck => {
  const reasons: string[] = [];
  if (!report.cutoverReady) {
    reasons.push(`parity verdict is ${report.verdict}; read, write, db and migrate evidence must all pass`);
  }
  if (!routes) {
    reasons.push("route ledger is missing");
    return { ready: false, reasons, prefix, routes: [] };
  }
  const selected = Object.entries(routes.statuses)
    .filter(([key]) => key.includes(prefix))
    .map(([key, status]) => ({ key, status }));
  if (selected.length === 0) reasons.push(`no routes matched prefix "${prefix}"`);
  const notLive = selected.filter((route) => route.status !== "live-rs");
  if (notLive.length > 0) {
    reasons.push(`${notLive.length} route(s) are not live-rs (for example ${notLive[0]!.key})`);
  }
  return { ready: reasons.length === 0, reasons, prefix, routes: selected };
};

export const parityMarkdown = (report: ParityReport, cutover?: CutoverCheck): string => {
  const lines: string[] = [];
  lines.push("# Parity report");
  lines.push("");
  lines.push(`- Generated: ${report.generatedAt}`);
  lines.push(`- Implementation under test: \`${report.implementation}\``);
  lines.push(`- Verdict: **${report.verdict}**`);
  lines.push(`- Cutover ready: ${report.cutoverReady ? "yes" : "no"}`);
  lines.push("");
  lines.push("| Check | Status | Detail |");
  lines.push("| :--- | :--- | :--- |");
  for (const check of report.checks) {
    lines.push(`| ${check.name} | ${check.status.toUpperCase()} | ${check.detail.replaceAll("|", "\\|")} |`);
  }
  lines.push("");
  if (report.routes) {
    lines.push("## Route ledger");
    lines.push("");
    lines.push(
      `${report.routes.total} routes: ${report.routes.liveRs} live-rs, ${report.routes.ported} ported, ` +
        `${report.routes.scaffold} scaffold, ${report.routes.deferred} deferred, ${report.routes.todo} todo.`,
    );
    lines.push("");
  }
  if (cutover) {
    lines.push(`## Cutover gate (${cutover.prefix})`);
    lines.push("");
    lines.push(cutover.ready ? "READY" : "BLOCKED");
    lines.push("");
    for (const reason of cutover.reasons) lines.push(`- ${reason}`);
    lines.push("");
  }
  return lines.join("\n");
};

interface CliOptions {
  read?: string;
  write?: string;
  db?: string;
  migrate?: string;
  status: string;
  implementation?: string;
  json?: string;
  markdown?: string;
  check: boolean;
  cutover: boolean;
  prefix: string;
  help: boolean;
}

const HELP = `Usage: bun backend-rs/tools/parity/report.ts [options]

Collects parity evidence into one verdict. Exit 0 only on PASS (and a ready cutover gate).

Options:
  --read <file>          read-replay.ts --json report.
  --write <file>         write-replay.ts --json report.
  --db <file>            db-diff.ts --json report.
  --migrate <file>       core-rs migrate status --json report.
  --status <file>        Route ledger (default tools/parity/status.json).
  --implementation <ts|rs>
  --json <file>          Write the machine-readable report.
  --markdown <file>      Write the Markdown report.
  --check                Fail (1) unless the verdict is PASS.
  --cutover              Also require the prefixed routes to be live-rs.
  --prefix <text>        Cutover route prefix (default "checkout").
  --help
`;

const nextValue = (argv: string[], index: number, inline: string | undefined, flag: string): { value: string; index: number } => {
  if (inline !== undefined) return { value: inline, index };
  const value = argv[index + 1];
  if (value === undefined || value.startsWith("--")) throw new Error(`${flag} requires a value`);
  return { value, index: index + 1 };
};

export const parseReportCli = (argv: string[]): CliOptions => {
  const options: CliOptions = {
    status: DEFAULT_STATUS,
    check: false,
    cutover: false,
    prefix: "checkout",
    help: false,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const raw = argv[index]!;
    const [flag, inline] = raw.startsWith("--") ? raw.split("=", 2) : [raw, undefined];
    const take = (): string => {
      const next = nextValue(argv, index, inline, flag);
      index = next.index;
      return next.value;
    };
    switch (flag) {
      case "--read":
        options.read = take();
        break;
      case "--write":
        options.write = take();
        break;
      case "--db":
        options.db = take();
        break;
      case "--migrate":
        options.migrate = take();
        break;
      case "--status":
        options.status = take();
        break;
      case "--implementation":
        options.implementation = take();
        break;
      case "--json":
        options.json = take();
        break;
      case "--markdown":
        options.markdown = take();
        break;
      case "--check":
        options.check = true;
        break;
      case "--cutover":
        options.cutover = true;
        break;
      case "--prefix":
        options.prefix = take();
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

const main = (): number => {
  let options: CliOptions;
  try {
    options = parseReportCli(process.argv.slice(2));
  } catch (error) {
    console.error((error as Error).message);
    console.error(HELP);
    return 2;
  }
  if (options.help) {
    console.log(HELP);
    return 0;
  }
  try {
    const input: ParityReportInput = {
      ...(options.read ? { read: readJson(options.read) } : {}),
      ...(options.write ? { write: readJson(options.write) } : {}),
      ...(options.db ? { db: readJson(options.db) } : {}),
      ...(options.migrate ? { migrate: readJson(options.migrate) } : {}),
      ...(fs.existsSync(options.status) ? { routes: readJson(options.status) } : {}),
      ...(options.implementation ? { implementation: options.implementation } : {}),
    };
    const report = buildParityReport(input);
    const cutover = options.cutover
      ? checkCutover(report, input.routes, options.prefix)
      : undefined;
    const markdown = parityMarkdown(report, cutover);
    console.log(
      `Parity: ${report.verdict} (${report.summary.evidenceSources} evidence source(s), ` +
        `${report.summary.failed} failed, ${report.summary.missing} missing)` +
        (cutover ? `; cutover ${cutover.ready ? "READY" : "BLOCKED"}` : ""),
    );
    if (options.json) {
      const resolved = path.resolve(options.json);
      fs.mkdirSync(path.dirname(resolved), { recursive: true });
      fs.writeFileSync(resolved, `${JSON.stringify({ report, cutover }, null, 2)}\n`, "utf8");
      console.log(`JSON report: ${resolved}`);
    }
    if (options.markdown) {
      const resolved = path.resolve(options.markdown);
      fs.mkdirSync(path.dirname(resolved), { recursive: true });
      fs.writeFileSync(resolved, markdown, "utf8");
      console.log(`Markdown report: ${resolved}`);
    } else if (!options.json) {
      console.log(markdown);
    }
    if (options.check && report.verdict !== "PASS") return 1;
    if (cutover && !cutover.ready) return 1;
    return 0;
  } catch (error) {
    console.error(`PARITY_REPORT_FAILED: ${(error as Error).message}`);
    return 2;
  }
};

if (import.meta.main) {
  process.exitCode = main();
}
