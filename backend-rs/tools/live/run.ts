/**
 * Live-shadow smoke runner for the Rust/ntex services.
 *
 * This is **not** a unit test and not a parity replay: it starts the release binaries against a
 * scratch PostgreSQL 18 + Redis on loopback and drives a small, real request matrix through the
 * public edge listeners and the internal mTLS channels. A green run is evidence that the
 * `core-rs` / `*-edge` / `object-storage-daemon-rs` binaries served those routes themselves,
 * which is what the route ledger needs to move a row from `ported` to `live-rs`.
 *
 * What it does, in order:
 *   1. create three scratch databases (main/audit/log) on the server named by `--admin-url`;
 *   2. apply the Rust core migrator and the audit/log migrators;
 *   3. seed the minimal fixture (`fixture.ts`) with ordinary SQL against the real schema;
 *   4. generate an internal CA and the server/client certificates with openssl;
 *   5. start object-storage-daemon-rs, core-rs, admin-edge, merchant-edge and checkout-edge with
 *      generated `.env` files (`DOTENV_PATH`) and a clean process environment;
 *   6. wait for every `/health`, then execute `collection.ts` (status/JSON/body assertions,
 *      captures, negative controls, SSE and object storage);
 *   7. write `tools/live/report.json` + `tools/live/report.md` and exit non-zero on failure.
 *
 * Safety:
 * - every generated secret lives only in a 0600 `.env` file under a temp directory; on a failed
 *   run the directory is pruned to `logs/` + `meta.json` before it is kept;
 * - nothing is printed unredacted: token/JWT/API-token/database-URL shapes are masked, and
 *   response bodies are recorded as a hash + key-shaped "shape", never as text;
 * - children are always stopped, and the three databases are dropped unless `--keep-db`.
 *
 * Deliberately no build step: the runner refuses to start if a binary is missing and prints the
 * command the coordinator should run. It never invokes cargo, bun install or a test suite.
 *
 * Usage is documented in `tools/live/README.md`.
 */

import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import net from "node:net";
import path from "node:path";
import { URL } from "node:url";

import { BACKEND_RS_ROOT, REPO_ROOT } from "../parity/binaries";
import { isSafeDatabaseName } from "../parity/command";
import { httpRequest, parseJsonBody, redactUrl } from "../parity/http-client";
import { redactedTail, redactText, redactValue } from "../parity/redact";
import { adminDatabaseUrl, readExecutionPlane, scratchDatabaseUrl } from "../parity/scratch-db";

import {
  LIVE_COLLECTION,
  liveFamilies,
  requestsFor,
  resolveVariables,
  toPostmanCollection,
  type LiveFamily,
  type LiveRequest,
  type LiveRequest as CollectionRequest,
  type TlsProfile,
} from "./collection";
import {
  buildFixture,
  sha256Hex,
  sqlLiteral,
  type Fixture,
  type FixtureIds,
  type FixtureSecrets,
} from "./fixture";

/* ------------------------------------------------------------------ types */

interface Args {
  adminUrl: string;
  binDir: string;
  dbPrefix: string;
  reportDir: string;
  keep: boolean;
  keepDb: boolean;
  redisUrl?: string;
  redisPort: number;
  ports: { object: number; core: number; admin: number; merchant: number; checkout: number };
  only: Set<LiveFamily> | null;
  startupTimeoutMs: number;
  requestTimeoutMs: number;
  streamTimeoutMs: number;
  printCollection: boolean;
  list: boolean;
  help: boolean;
}

interface CommandResult {
  code: number;
  stdout: string;
  stderr: string;
  durationMs: number;
  timedOut: boolean;
}

interface ServiceChild {
  name: string;
  proc: Bun.Subprocess<"ignore", "pipe", "pipe">;
  logPath: string;
  envPath: string;
}

interface MigrationEvidence {
  ok: boolean;
  durationMs: number;
  applied: number;
  alreadyApplied: number;
  schemaVersion: number | null;
  requiredSchemaVersion: number | null;
  schemaCompatible: boolean | null;
  detail: string;
}

interface RequestEvidence {
  id: string;
  family: LiveFamily;
  description: string;
  method: string;
  path: string;
  url: string;
  tls: TlsProfile;
  expectedStatus: number[];
  status: number | null;
  ok: boolean;
  skipped: boolean;
  latencyMs: number | null;
  bodySha256: string | null;
  bodyBytes: number;
  contentType: string | null;
  shape: unknown;
  errorCode: string | null;
  failures: string[];
  covers: string[];
  note: string | null;
}

interface LiveReport {
  schemaVersion: 1;
  tool: string;
  mode: "live-shadow";
  ok: boolean;
  error: string | null;
  startedAt: string;
  finishedAt: string | null;
  durationMs: number | null;
  gitCommit: string | null;
  binaries: Record<string, { path: string; sha256: string }>;
  environment: {
    postgres: {
      host: string;
      port: string;
      databases: { main: string; audit: string; log: string };
      executionPlane: string | null;
    } | null;
    redis: { url: string; managed: boolean } | null;
    ports: Args["ports"];
    nodeEnv: string;
    workers: "disabled";
  };
  migrations: Record<string, MigrationEvidence>;
  fixture:
    | {
        ids: FixtureIds;
        counts: Record<string, number>;
        expected: Record<string, number>;
        ok: boolean;
      }
    | null;
  summary: {
    total: number;
    passed: number;
    failed: number;
    skipped: number;
    byFamily: Record<string, { passed: number; failed: number; skipped: number }>;
  };
  requests: RequestEvidence[];
  ledgerCandidates: string[];
  warnings: string[];
  notes: string[];
  artifacts: { tempDir: string; kept: boolean; logs: string[] } | null;
}

/* --------------------------------------------------------------- utilities */

const sleep = (ms: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, ms);
  });

const nowIso = (): string => new Date().toISOString();

const toolDir = path.resolve(import.meta.dir);
const repoRoot = REPO_ROOT;
const backendRoot = BACKEND_RS_ROOT;

const helpText = (): string => `live-shadow smoke runner

Usage:
  bun backend-rs/tools/live/run.ts [options]

Options:
  --admin-url <url>         PostgreSQL maintenance URL (default $PG_LIVE_SHADOW_ADMIN_URL or
                            postgresql://postgres@127.0.0.1:55432/postgres)
  --bin-dir <dir>           Directory holding core-rs/admin-edge/merchant-edge/checkout-edge/
                            object-storage-daemon-rs (default backend-rs/target/release)
  --db-prefix <name>        Scratch database prefix (default pgw_shadow; must be lowercase)
  --report-dir <dir>        Where report.json/report.md are written (default tools/live)
  --redis-url <url>         Reuse an existing Redis instead of starting one
  --redis-port <port>       Managed Redis port (default 56379)
  --object-port <port>      object-storage-daemon-rs port (default 4095)
  --core-port <port>        core-rs port (default 4100)
  --admin-port <port>       admin-edge port (default 4101)
  --merchant-port <port>    merchant-edge port (default 4102)
  --checkout-port <port>    checkout-edge port (default 4103)
  --only <families>         Comma list: health,guards,admin,merchant,checkout,object-storage
  --startup-timeout-ms <n>  Migration/readiness budget per step (default 120000)
  --request-timeout-ms <n>  Per-request HTTP timeout (default 15000)
  --stream-timeout-ms <n>   SSE first-frame timeout (default 5000)
  --keep                    Keep the temp directory (including generated secrets; local only)
  --keep-db                 Keep the three scratch databases
  --list                    Print the request matrix and exit
  --print-collection        Print a Postman v2.1 collection and exit
  --help                    This text

Exit codes: 0 all required evidence green, 1 a failure, 2 usage/configuration error.
`;

const usageError = (message: string): never => {
  throw new Error(`USAGE: ${message}\n\n${helpText()}`);
};

const readNumber = (raw: string | undefined, fallback: number, key: string): number => {
  if (raw === undefined) return fallback;
  const value = Number(raw);
  if (!Number.isInteger(value) || value < 1 || value > 65535) {
    usageError(`${key} must be an integer between 1 and 65535`);
  }
  return value;
};

const parseArgs = (argv: string[]): Args => {
  const args: Args = {
    adminUrl:
      process.env.PG_LIVE_SHADOW_ADMIN_URL ??
      "postgresql://postgres@127.0.0.1:55432/postgres",
    binDir: path.join(backendRoot, "target", "release"),
    dbPrefix: "pgw_shadow",
    reportDir: toolDir,
    keep: false,
    keepDb: false,
    redisUrl: process.env.PG_LIVE_SHADOW_REDIS_URL,
    redisPort: 56379,
    ports: { object: 4095, core: 4100, admin: 4101, merchant: 4102, checkout: 4103 },
    only: null,
    startupTimeoutMs: 120_000,
    requestTimeoutMs: 15_000,
    streamTimeoutMs: 5_000,
    printCollection: false,
    list: false,
    help: false,
  };

  const families = new Set<string>(liveFamilies());
  const take = (index: number, flag: string): string => {
    const value = argv[index + 1];
    if (value === undefined || value.startsWith("--")) usageError(`${flag} needs a value`);
    return value;
  };

  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]!;
    switch (arg) {
      case "--admin-url":
        args.adminUrl = take(index, arg);
        index += 1;
        break;
      case "--bin-dir":
        args.binDir = path.resolve(take(index, arg));
        index += 1;
        break;
      case "--db-prefix":
        args.dbPrefix = take(index, arg).toLowerCase();
        if (!/^[a-z][a-z0-9_]*$/.test(args.dbPrefix)) {
          usageError("--db-prefix must be lowercase letters, digits and underscores");
        }
        index += 1;
        break;
      case "--report-dir":
        args.reportDir = path.resolve(take(index, arg));
        index += 1;
        break;
      case "--redis-url":
        args.redisUrl = take(index, arg);
        index += 1;
        break;
      case "--redis-port":
        args.redisPort = readNumber(take(index, arg), args.redisPort, arg);
        index += 1;
        break;
      case "--object-port":
        args.ports.object = readNumber(take(index, arg), args.ports.object, arg);
        index += 1;
        break;
      case "--core-port":
        args.ports.core = readNumber(take(index, arg), args.ports.core, arg);
        index += 1;
        break;
      case "--admin-port":
        args.ports.admin = readNumber(take(index, arg), args.ports.admin, arg);
        index += 1;
        break;
      case "--merchant-port":
        args.ports.merchant = readNumber(take(index, arg), args.ports.merchant, arg);
        index += 1;
        break;
      case "--checkout-port":
        args.ports.checkout = readNumber(take(index, arg), args.ports.checkout, arg);
        index += 1;
        break;
      case "--only": {
        const raw = take(index, arg);
        const selected = new Set<LiveFamily>();
        for (const entry of raw.split(",").map((value) => value.trim()).filter(Boolean)) {
          if (!families.has(entry)) {
            usageError(`--only has unknown family '${entry}' (known: ${[...families].join(",")})`);
          }
          selected.add(entry as LiveFamily);
        }
        if (selected.size === 0) usageError("--only needs at least one family");
        args.only = selected;
        index += 1;
        break;
      }
      case "--startup-timeout-ms":
        args.startupTimeoutMs = readNumber(take(index, arg), args.startupTimeoutMs, arg);
        index += 1;
        break;
      case "--request-timeout-ms":
        args.requestTimeoutMs = readNumber(take(index, arg), args.requestTimeoutMs, arg);
        index += 1;
        break;
      case "--stream-timeout-ms":
        args.streamTimeoutMs = readNumber(take(index, arg), args.streamTimeoutMs, arg);
        index += 1;
        break;
      case "--keep":
        args.keep = true;
        break;
      case "--keep-db":
        args.keepDb = true;
        break;
      case "--list":
        args.list = true;
        break;
      case "--print-collection":
        args.printCollection = true;
        break;
      case "--help":
      case "-h":
        args.help = true;
        break;
      default:
        usageError(`unknown option '${arg}'`);
    }
  }
  return args;
};

/* ------------------------------------------------------------------ child */

const baseEnvironment = (tmpDir: string): Record<string, string> => ({
  PATH: process.env.PATH ?? "/usr/local/bin:/usr/bin:/bin",
  HOME: tmpDir,
  TMPDIR: tmpDir,
  LANG: "C.UTF-8",
  LC_ALL: "C.UTF-8",
  TZ: "UTC",
});

/**
 * Run a tool and capture its output. The environment is explicit (never inherited): a stray
 * `DATABASE_URL` in the caller's shell must not override the generated `.env`.
 */
const runCapture = async (
  cmd: string[],
  options: {
    cwd: string;
    env: Record<string, string>;
    timeoutMs?: number;
  },
): Promise<CommandResult> => {
  const started = Date.now();
  const timeoutMs = options.timeoutMs ?? 120_000;
  const proc = Bun.spawn({
    cmd,
    cwd: options.cwd,
    env: options.env,
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
  });
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    try {
      proc.kill("SIGKILL");
    } catch {
      // Already gone.
    }
  }, timeoutMs);
  const [stdout, stderr] = await Promise.all([
    proc.stdout ? new Response(proc.stdout as ReadableStream<Uint8Array>).text() : "",
    proc.stderr ? new Response(proc.stderr as ReadableStream<Uint8Array>).text() : "",
  ]);
  const code = await proc.exited;
  clearTimeout(timer);
  return { code, stdout, stderr, durationMs: Date.now() - started, timedOut };
};

const spawnService = (
  children: ServiceChild[],
  name: string,
  binary: string,
  envPath: string,
  tmpDir: string,
): ServiceChild => {
  const logPath = path.join(tmpDir, "logs", `${name}.log`);
  fs.mkdirSync(path.dirname(logPath), { recursive: true });
  const fd = fs.openSync(logPath, "a", 0o600);
  const proc = Bun.spawn({
    cmd: [binary, "serve"],
    cwd: tmpDir,
    env: { ...baseEnvironment(tmpDir), DOTENV_PATH: envPath },
    stdin: "ignore",
    stdout: fd,
    stderr: fd,
  });
  fs.closeSync(fd);
  const child: ServiceChild = { name, proc, logPath, envPath };
  children.push(child);
  return child;
};

const stopChildren = async (children: ServiceChild[]): Promise<void> => {
  for (const child of children) {
    if (child.proc.exitCode !== null) continue;
    try {
      child.proc.kill("SIGTERM");
    } catch {
      // Already gone.
    }
  }
  await Promise.all(
    children.map(async (child) => {
      if (child.proc.exitCode !== null) return;
      const exited = await Promise.race([
        child.proc.exited.then(() => true).catch(() => true),
        sleep(5_000).then(() => false),
      ]);
      if (!exited && child.proc.exitCode === null) {
        try {
          child.proc.kill("SIGKILL");
        } catch {
          // Already gone.
        }
      }
    }),
  );
};

const readLogTail = (child: ServiceChild, lines = 40): string => {
  try {
    return redactedTail(fs.readFileSync(child.logPath, "utf8"), lines);
  } catch {
    return "";
  }
};

/* -------------------------------------------------------------- networking */

const assertPortFree = async (port: number, label: string): Promise<void> => {
  const occupied = await new Promise<boolean>((resolve) => {
    const socket = net.connect({ host: "127.0.0.1", port });
    let settled = false;
    const finish = (value: boolean): void => {
      if (settled) return;
      settled = true;
      socket.destroy();
      resolve(value);
    };
    socket.setTimeout(500, () => finish(false));
    socket.once("connect", () => finish(true));
    socket.once("error", () => finish(false));
  });
  if (occupied) {
    throw new Error(
      `PORT_IN_USE: ${label} port ${port} is already listening; stop it or pass a different --*-port`,
    );
  }
};

interface TlsFiles {
  ca: string;
  cert: string;
  key: string;
}

const tlsFor = (profile: TlsProfile, tlsDir: string): TlsFiles | "ca-only" | undefined => {
  const ca = path.join(tlsDir, "ca.pem");
  switch (profile) {
    case "core-admin":
      return {
        ca,
        cert: path.join(tlsDir, "admin-edge.pem"),
        key: path.join(tlsDir, "admin-edge.key"),
      };
    case "core-merchant":
      return {
        ca,
        cert: path.join(tlsDir, "merchant-edge.pem"),
        key: path.join(tlsDir, "merchant-edge.key"),
      };
    case "core-checkout":
      return {
        ca,
        cert: path.join(tlsDir, "checkout-edge.pem"),
        key: path.join(tlsDir, "checkout-edge.key"),
      };
    case "core-ca-only":
    case "object-ca-only":
      return "ca-only";
    case "object-storage":
      return {
        ca,
        cert: path.join(tlsDir, "object-storage-client.pem"),
        key: path.join(tlsDir, "object-storage-client.key"),
      };
    case "none":
      return undefined;
  }
};

const tlsMaterial = (
  profile: TlsProfile,
  tlsDir: string,
): { ca?: string; cert?: string; key?: string; rejectUnauthorized?: boolean } | undefined => {
  const files = tlsFor(profile, tlsDir);
  if (files === undefined) return undefined;
  if (files === "ca-only") {
    return { ca: path.join(tlsDir, "ca.pem"), rejectUnauthorized: true };
  }
  return { ...files, rejectUnauthorized: true };
};

interface HttpResponseLike {
  status: number;
  headers: Record<string, string | string[]>;
  bodyText: string;
  bodyBytes: number;
}

const headerValue = (
  headers: Record<string, string | string[]>,
  name: string,
): string | null => {
  const value = headers[name.toLowerCase()];
  if (Array.isArray(value)) return value.join(", ");
  return value ?? null;
};

const httpOnce = async (
  url: string,
  request: { method: string; headers: Record<string, string>; body?: string },
  tlsProfile: TlsProfile,
  tlsDir: string,
  timeoutMs: number,
): Promise<HttpResponseLike> => {
  const response = await httpRequest(
    url,
    {
      method: request.method,
      headers: request.headers,
      ...(request.body !== undefined ? { body: request.body } : {}),
      timeoutMs,
    },
    tlsMaterial(tlsProfile, tlsDir),
  );
  return {
    status: response.status,
    headers: response.headers,
    bodyText: response.bodyText,
    bodyBytes: response.body.length,
  };
};

interface StreamResult {
  status: number;
  headers: Record<string, string | string[]>;
  contentType: string | null;
  firstChunk: string;
  bytes: number;
}

/** Read only the first SSE chunk, then destroy the request (the stream is 10 minutes long). */
const streamOnce = (
  url: string,
  headers: Record<string, string>,
  timeoutMs: number,
): Promise<StreamResult> => {
  const parsed = new URL(url);
  const transport = parsed.protocol === "https:" ? https : http;
  return new Promise<StreamResult>((resolve, reject) => {
    let settled = false;
    const request = transport.request(parsed, { method: "GET", headers }, (response) => {
      let bytes = 0;
      let first = "";
      const finish = (): void => {
        if (settled) return;
        settled = true;
        const collected: Record<string, string | string[]> = {};
        for (const [name, value] of Object.entries(response.headers)) {
          if (value !== undefined) collected[name.toLowerCase()] = value;
        }
        resolve({
          status: response.statusCode ?? 0,
          headers: collected,
          contentType: headerValue(collected, "content-type"),
          firstChunk: first,
          bytes,
        });
        request.destroy();
      };
      const timer = setTimeout(finish, timeoutMs);
      timer.unref?.();
      response.on("data", (chunk: Buffer) => {
        bytes += chunk.length;
        if (first.length === 0) first = chunk.toString("utf8");
        finish();
      });
      response.on("end", finish);
      response.on("error", (error) => {
        if (settled) return;
        settled = true;
        reject(error);
      });
    });
    request.setTimeout(timeoutMs, () => {
      if (settled) return;
      settled = true;
      request.destroy(new Error("SSE_TIMEOUT"));
      reject(new Error(`SSE_TIMEOUT after ${timeoutMs} ms`));
    });
    request.on("error", (error) => {
      if (settled) return;
      settled = true;
      reject(error);
    });
    request.end();
  });
};

/* ----------------------------------------------------------- body evidence */

const digestRedactedBody = (body: Buffer, contentType: string | null): string => {
  let text: string;
  if (contentType?.includes("json")) {
    try {
      text = JSON.stringify(redactValue(JSON.parse(body.toString("utf8"))));
    } catch {
      text = redactText(body.toString("utf8"));
    }
  } else {
    text = redactText(body.toString("utf8"));
  }
  return sha256Hex(text);
};

const shapeOfValue = (value: unknown, depth = 0): unknown => {
  if (value === null) return "null";
  if (Array.isArray(value)) {
    return {
      kind: "array",
      length: value.length,
      ...(depth < 1 && value.length > 0 ? { item: shapeOfValue(value[0], depth + 1) } : {}),
    };
  }
  switch (typeof value) {
    case "object": {
      const keys = Object.keys(value as Record<string, unknown>).sort();
      return depth < 1
        ? { kind: "object", keys }
        : { kind: "object", keyCount: keys.length };
    }
    case "string":
      return { kind: "string", length: value.length };
    case "number":
      return "number";
    case "boolean":
      return "boolean";
    case "undefined":
      return "undefined";
    default:
      return typeof value;
  }
};

const shapeOfBody = (body: Buffer, contentType: string | null): unknown => {
  if (body.length === 0) return { kind: "empty" };
  const text = body.toString("utf8");
  const trimmed = text.trimStart();
  const looksJson =
    contentType?.includes("json") || trimmed.startsWith("{") || trimmed.startsWith("[");
  if (looksJson) {
    try {
      return shapeOfValue(JSON.parse(text));
    } catch {
      // Fall through to the text shape.
    }
  }
  if (contentType?.includes("text/event-stream")) {
    return { kind: "stream", bytes: body.length };
  }
  return { kind: "text", bytes: body.length };
};

const errorCodeOf = (json: unknown): string | null => {
  if (json === null || typeof json !== "object") return null;
  const record = json as Record<string, unknown>;
  if (typeof record.code === "string") return record.code;
  const nested = record.error;
  if (nested !== null && typeof nested === "object") {
    const code = (nested as Record<string, unknown>).code;
    if (typeof code === "string") return code;
  }
  return null;
};

const getPath = (value: unknown, dotted: string): unknown => {
  let current: unknown = value;
  for (const part of dotted.split(".")) {
    if (current === null || typeof current !== "object") return undefined;
    current = (current as Record<string, unknown>)[part];
  }
  return current;
};

/* ------------------------------------------------------------------ report */

const emptySummary = (): LiveReport["summary"] => ({
  total: 0,
  passed: 0,
  failed: 0,
  skipped: 0,
  byFamily: {},
});

const baseReport = (args: Args): LiveReport => ({
  schemaVersion: 1,
  tool: "backend-rs/tools/live/run.ts",
  mode: "live-shadow",
  ok: false,
  error: null,
  startedAt: nowIso(),
  finishedAt: null,
  durationMs: null,
  gitCommit: null,
  binaries: {},
  environment: {
    postgres: null,
    redis: null,
    ports: args.ports,
    nodeEnv: "development",
    workers: "disabled",
  },
  migrations: {},
  fixture: null,
  summary: emptySummary(),
  requests: [],
  ledgerCandidates: [],
  warnings: [],
  notes: [],
  artifacts: null,
});

const summarize = (requests: RequestEvidence[]): LiveReport["summary"] => {
  const summary = emptySummary();
  summary.total = requests.length;
  for (const request of requests) {
    const family = (summary.byFamily[request.family] ??= {
      passed: 0,
      failed: 0,
      skipped: 0,
    });
    if (request.skipped) summary.skipped += 1;
    if (request.ok) {
      summary.passed += 1;
      family.passed += 1;
    } else {
      summary.failed += 1;
      family.failed += 1;
    }
    if (request.skipped) family.skipped += 1;
  }
  return summary;
};

const statusLabel = (request: RequestEvidence): string => {
  if (request.status !== null) return String(request.status);
  if (request.failures.length === 0 && !request.skipped) return "TLS rejected";
  return "-";
};

const writeReports = (report: LiveReport, args: Args): { json: string; markdown: string } => {
  fs.mkdirSync(args.reportDir, { recursive: true });
  const redacted = redactValue(report) as LiveReport;
  const jsonPath = path.join(args.reportDir, "report.json");
  const markdownPath = path.join(args.reportDir, "report.md");
  fs.writeFileSync(jsonPath, `${JSON.stringify(redacted, null, 2)}\n`);

  const lines: string[] = [];
  lines.push("# Live shadow smoke report");
  lines.push("");
  lines.push(
    report.ok
      ? `**Result: PASS** — ${report.summary.passed}/${report.summary.total} requests green` +
          ` (${report.summary.failed} failed, ${report.summary.skipped} skipped).`
      : `**Result: FAIL** — ${report.summary.failed} failed, ${report.summary.skipped} skipped,` +
          ` ${report.summary.passed} passed.`,
  );
  lines.push("");
  if (report.error) {
    lines.push("```text");
    lines.push(report.error);
    lines.push("```");
    lines.push("");
  }
  lines.push(`- Started: ${report.startedAt}`);
  lines.push(`- Finished: ${report.finishedAt ?? "-"}`);
  lines.push(`- Duration: ${report.durationMs ?? "-"} ms`);
  lines.push(`- Git commit: ${report.gitCommit ?? "-"}`);
  if (report.environment.postgres) {
    const pg = report.environment.postgres;
    lines.push(
      `- PostgreSQL: ${pg.host}:${pg.port} — \`${pg.databases.main}\`` +
        ` (audit \`${pg.databases.audit}\`, log \`${pg.databases.log}\`), plane ${pg.executionPlane ?? "?"}`,
    );
  }
  if (report.environment.redis) {
    lines.push(
      `- Redis: ${redactUrl(report.environment.redis.url)}` +
        (report.environment.redis.managed ? " (managed by this run)" : " (reused)"),
    );
  }
  const coreMigration = report.migrations.core;
  if (coreMigration) {
    lines.push(
      `- Schema: ${coreMigration.schemaVersion ?? "?"}` +
        ` (required ${coreMigration.requiredSchemaVersion ?? "?"},` +
        ` compatible ${coreMigration.schemaCompatible ?? "?"})`,
    );
  }
  if (report.fixture) {
    lines.push(
      `- Fixture: merchant \`${report.fixture.ids.merchantId}\`, link \`${report.fixture.ids.linkKey}\`,` +
        ` attempt \`${report.fixture.ids.attemptId}\`, gateway \`${report.fixture.ids.gatewayCode}\``,
    );
    lines.push(`- Fixture counts: ${report.fixture.ok ? "match" : "MISMATCH"}`);
  }
  lines.push("");
  lines.push("## Request matrix");
  lines.push("");
  lines.push("| # | id | family | method | path | status | ms | result |");
  lines.push("| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |");
  report.requests.forEach((request, index) => {
    const result = request.skipped ? "skipped" : request.ok ? "pass" : "FAIL";
    lines.push(
      `| ${index + 1} | \`${request.id}\` | ${request.family} | ${request.method} |` +
        ` \`${request.path}\` | ${statusLabel(request)} | ${request.latencyMs ?? "-"} | ${result} |`,
    );
  });
  const failed = report.requests.filter((request) => !request.ok && !request.skipped);
  if (failed.length > 0) {
    lines.push("");
    lines.push("## Failures");
    lines.push("");
    for (const request of failed) {
      lines.push(
        `- \`${request.id}\`: ${request.failures.join("; ") || "unknown failure"}` +
          (request.note ? ` — ${request.note}` : ""),
      );
    }
  }
  const skipped = report.requests.filter((request) => request.skipped);
  if (skipped.length > 0) {
    lines.push("");
    lines.push("## Skipped");
    lines.push("");
    for (const request of skipped) {
      lines.push(`- \`${request.id}\`: ${request.note ?? "missing requirement"}`);
    }
  }
  if (report.ledgerCandidates.length > 0) {
    lines.push("");
    lines.push("## Ledger candidates");
    lines.push("");
    lines.push(
      "A green row below is evidence that the Rust binary served that route. Move only these keys" +
        " from `ported` to `live-rs` in `backend-rs/tools/parity/status.json` (the release binary" +
        " hash above is part of the evidence), then regenerate `PARITY.md`.",
    );
    lines.push("");
    lines.push("```text");
    for (const key of report.ledgerCandidates) lines.push(key);
    lines.push("```");
  }
  if (report.warnings.length > 0) {
    lines.push("");
    lines.push("## Warnings");
    lines.push("");
    for (const warning of report.warnings) lines.push(`- ${warning}`);
  }
  if (report.notes.length > 0) {
    lines.push("");
    lines.push("## Notes");
    lines.push("");
    for (const note of report.notes) lines.push(`- ${note}`);
  }
  if (report.artifacts?.kept) {
    lines.push("");
    lines.push("## Artifacts");
    lines.push("");
    lines.push(`- Kept at \`${report.artifacts.tempDir}\` (logs only; generated secrets pruned).`);
    for (const log of report.artifacts.logs) lines.push(`  - \`logs/${log}.log\``);
  }
  lines.push("");
  fs.writeFileSync(markdownPath, lines.join("\n"));
  return { json: jsonPath, markdown: markdownPath };
};

/* ------------------------------------------------------------- files/env */

const writeEnvFile = (file: string, values: Record<string, string>): void => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const lines: string[] = [];
  for (const [key, value] of Object.entries(values)) {
    if (!/^[A-Z][A-Z0-9_]*$/.test(key)) throw new Error(`ENV_KEY_INVALID: ${key}`);
    if (/[\r\n]/.test(value)) throw new Error(`ENV_VALUE_INVALID: ${key} contains a newline`);
    lines.push(`${key}=${value}`);
  }
  fs.writeFileSync(file, `${lines.join("\n")}\n`, { mode: 0o600 });
  fs.chmodSync(file, 0o600);
};

const openssl = async (args: string[], cwd: string, env: Record<string, string>): Promise<void> => {
  const result = await runCapture(["openssl", ...args], { cwd, env, timeoutMs: 30_000 });
  if (result.code !== 0 || result.timedOut) {
    throw new Error(
      `OPENSSL_FAILED (${args[0] ?? "?"}): ${redactedTail(
        [result.stderr, result.stdout].filter(Boolean).join("\n"),
        12,
      )}`,
    );
  }
};

const generateCertificates = async (
  tlsDir: string,
  tmpDir: string,
): Promise<void> => {
  fs.mkdirSync(tlsDir, { recursive: true });
  const env = { ...baseEnvironment(tmpDir), RANDFILE: path.join(tlsDir, ".rnd") };
  await openssl(
    [
      "genrsa",
      "-out",
      "ca.key",
      "2048",
    ],
    tlsDir,
    env,
  );
  await openssl(
    [
      "req",
      "-x509",
      "-new",
      "-key",
      "ca.key",
      "-sha256",
      "-days",
      "2",
      "-subj",
      "/CN=PG Live Shadow Test CA",
      "-addext",
      "basicConstraints=critical,CA:TRUE",
      "-addext",
      "keyUsage=critical,keyCertSign,cRLSign",
      "-addext",
      "subjectKeyIdentifier=hash",
      "-out",
      "ca.pem",
    ],
    tlsDir,
    env,
  );
  fs.chmodSync(path.join(tlsDir, "ca.key"), 0o600);

  const leaf = async (
    file: string,
    commonName: string,
    extendedKeyUsage: "serverAuth" | "clientAuth",
    subjectAltName: string,
  ): Promise<void> => {
    await openssl(["genrsa", "-out", `${file}.key`, "2048"], tlsDir, env);
    await openssl(
      ["req", "-new", "-key", `${file}.key`, "-out", `${file}.csr`, "-subj", `/CN=${commonName}`, "-batch"],
      tlsDir,
      env,
    );
    const extension = [
      "basicConstraints=critical,CA:FALSE",
      extendedKeyUsage === "serverAuth"
        ? "keyUsage=critical,digitalSignature,keyEncipherment"
        : "keyUsage=critical,digitalSignature",
      `extendedKeyUsage=${extendedKeyUsage}`,
      `subjectAltName=${subjectAltName}`,
      "authorityKeyIdentifier=keyid,issuer",
      "subjectKeyIdentifier=hash",
      "",
    ].join("\n");
    fs.writeFileSync(path.join(tlsDir, `${file}.ext`), extension, { mode: 0o600 });
    await openssl(
      [
        "x509",
        "-req",
        "-in",
        `${file}.csr`,
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-out",
        `${file}.pem`,
        "-days",
        "2",
        "-sha256",
        "-extfile",
        `${file}.ext`,
      ],
      tlsDir,
      env,
    );
    fs.chmodSync(path.join(tlsDir, `${file}.key`), 0o600);
  };

  // Server names. The SAN IP is what the edges/runners validate when they dial 127.0.0.1.
  await leaf("core-server", "core", "serverAuth", "IP:127.0.0.1,DNS:localhost,DNS:core");
  await leaf(
    "object-storage-server",
    "object-storage-daemon",
    "serverAuth",
    "IP:127.0.0.1,DNS:localhost,DNS:object-storage-daemon",
  );

  // Channel identities. The CN is the core contract (`pg_mtls::allowed_channel_cns`); the DNS SAN
  // keeps the process name readable when the certificate is inspected.
  await leaf("admin-edge", "admin-back", "clientAuth", "DNS:admin-edge");
  await leaf("merchant-edge", "merchant-back", "clientAuth", "DNS:merchant-edge");
  await leaf("checkout-edge", "checkout-back", "clientAuth", "DNS:checkout-edge");
  await leaf(
    "object-storage-client",
    "object-storage-client",
    "clientAuth",
    "DNS:object-storage-client",
  );
};

/* ---------------------------------------------------------------- database */

type SqlClient = {
  unsafe: (query: string, values?: unknown[]) => Promise<Record<string, unknown>[]>;
  close: () => Promise<void>;
};

const sqlClient = (url: string): SqlClient => {
  const SQL = (globalThis as { Bun?: { SQL?: unknown } }).Bun?.SQL;
  if (typeof SQL !== "function") {
    throw new Error("BUN_SQL_MISSING: the live runner needs Bun's built-in SQL client (Bun >= 1.2)");
  }
  return new (SQL as new (url: string, options?: Record<string, unknown>) => SqlClient)(url, {
    max: 1,
  });
};

const quoteIdent = (name: string): string => `"${name.replaceAll('"', '""')}"`;

const createScratchDatabase = async (adminUrl: string, name: string): Promise<void> => {
  if (!isSafeDatabaseName(name)) throw new Error(`DATABASE_NAME_INVALID: ${name}`);
  const sql = sqlClient(adminUrl);
  try {
    await sql.unsafe(
      "SELECT pg_terminate_backend(pid) FROM pg_stat_activity " +
        `WHERE datname = ${sqlLiteral(name)} AND pid <> pg_backend_pid()`,
    );
    await sql.unsafe(`DROP DATABASE IF EXISTS ${quoteIdent(name)} WITH (FORCE)`);
    await sql.unsafe(`CREATE DATABASE ${quoteIdent(name)} TEMPLATE template0 ENCODING 'UTF8'`);
  } finally {
    await sql.close();
  }
};

const dropScratchDatabase = async (adminUrl: string, name: string): Promise<void> => {
  if (!isSafeDatabaseName(name)) return;
  const sql = sqlClient(adminUrl);
  try {
    await sql.unsafe(
      "SELECT pg_terminate_backend(pid) FROM pg_stat_activity " +
        `WHERE datname = ${sqlLiteral(name)} AND pid <> pg_backend_pid()`,
    );
    await sql.unsafe(`DROP DATABASE IF EXISTS ${quoteIdent(name)} WITH (FORCE)`);
  } finally {
    await sql.close();
  }
};

const databaseCounts = async (
  mainUrl: string,
  fixture: Fixture,
): Promise<{ counts: Record<string, number>; plane: string | null }> => {
  const sql = sqlClient(mainUrl);
  try {
    const expressions = [
      `(SELECT count(*)::int FROM "users" WHERE "role" = 'COMPLIANCE' AND "merchant_id" IS NULL) AS "staffUsers"`,
      `(SELECT count(*)::int FROM "users" WHERE "role" = 'MERCHANT_ADMIN') AS "merchantUsers"`,
      `(SELECT count(*)::int FROM "merchants") AS "merchants"`,
      `(SELECT count(*)::int FROM "wallets") AS "wallets"`,
      `(SELECT count(*)::int FROM "gl_account_shards" WHERE "gl_account_id" = ${sqlLiteral(
        fixture.ids.glAccountId,
      )}) AS "glShards"`,
      `(SELECT count(*)::int FROM "applications") AS "applications"`,
      `(SELECT count(*)::int FROM "access_tokens") AS "accessTokens"`,
      `(SELECT count(*)::int FROM "gateways") AS "gateways"`,
      `(SELECT count(*)::int FROM "gateway_versions") AS "gatewayVersions"`,
      `(SELECT count(*)::int FROM "rails") AS "rails"`,
      `(SELECT count(*)::int FROM "rail_routes") AS "railRoutes"`,
      `(SELECT count(*)::int FROM "credential_sets") AS "credentialSets"`,
      `(SELECT count(*)::int FROM "commission_profiles") AS "commissionProfiles"`,
      `(SELECT count(*)::int FROM "payment_links") AS "paymentLinks"`,
      `(SELECT count(*)::int FROM "attempt_groups") AS "attemptGroups"`,
      `(SELECT count(*)::int FROM "payment_attempts") AS "paymentAttempts"`,
      `(SELECT count(*)::int FROM "platform_settings") AS "platformSettings"`,
    ];
    const rows = await sql.unsafe(`SELECT ${expressions.join(", ")}`);
    const row = rows[0] ?? {};
    const counts: Record<string, number> = {};
    for (const [key, value] of Object.entries(row)) {
      counts[key] = Number(value);
    }
    return { counts, plane: null };
  } finally {
    await sql.close();
  }
};

/* ---------------------------------------------------------------- matrix */

const requirementsMissing = (
  request: LiveRequest,
  variables: Record<string, string>,
): string[] =>
  (request.requires ?? []).filter((name) => variables[name] === undefined);

export const evidenceBase = (request: LiveRequest): RequestEvidence => ({
  id: request.id,
  family: request.family,
  description: request.description,
  method: request.method,
  // The real path is resolved with the fixture variables at the top of `runRequest`; resolving
  // here with only the collection variables threw `MISSING_VARIABLE` for `{{walletId}}`/`{{attemptId}}`
  // URLs before the request could run.
  path: request.url,
  url: request.url,
  tls: request.tls,
  expectedStatus: Array.isArray(request.expect.status)
    ? request.expect.status
    : [request.expect.status],
  status: null,
  ok: false,
  skipped: false,
  latencyMs: null,
  bodySha256: null,
  bodyBytes: 0,
  contentType: null,
  shape: null,
  errorCode: null,
  failures: [],
  covers: request.covers ?? [],
  note: request.note ?? null,
});

const resolveExpectationText = (
  value: string,
  variables: Record<string, string>,
): string => resolveVariables(value, variables);

const evaluateEvidence = (
  evidence: RequestEvidence,
  request: LiveRequest,
  http: HttpResponseLike | null,
  variables: Record<string, string>,
  json: unknown,
): void => {
  const expect = request.expect;
  const failures = evidence.failures;
  const accepted = evidence.expectedStatus;
  if (http) {
    if (!accepted.includes(http.status)) {
      failures.push(`status ${http.status}, expected ${accepted.join(" or ")}`);
    }
    if (expect.contentTypeIncludes) {
      if (!(evidence.contentType ?? "").includes(expect.contentTypeIncludes)) {
        failures.push(
          `content-type '${evidence.contentType ?? "?"}' does not include '${expect.contentTypeIncludes}'`,
        );
      }
    }
    for (const key of expect.jsonKeys ?? []) {
      if (json === null || typeof json !== "object" || Array.isArray(json)) {
        failures.push(`response is not a JSON object, expected key '${key}'`);
        break;
      }
      if (!Object.prototype.hasOwnProperty.call(json, key)) {
        failures.push(`missing JSON key '${key}'`);
      }
    }
    for (const check of expect.jsonPath ?? []) {
      const actual = getPath(json, check.path);
      const expected =
        typeof check.equals === "string"
          ? resolveExpectationText(check.equals, variables)
          : check.equals;
      if (actual !== expected) {
        failures.push(
          `${check.path}=${JSON.stringify(actual)} expected ${JSON.stringify(expected)}`,
        );
      }
    }
    if (expect.arrayMinLength) {
      const actual = getPath(json, expect.arrayMinLength.path);
      if (!Array.isArray(actual) || actual.length < expect.arrayMinLength.min) {
        failures.push(
          `${expect.arrayMinLength.path} length ${Array.isArray(actual) ? actual.length : "?"}` +
            ` expected >= ${expect.arrayMinLength.min}`,
        );
      }
    }
    for (const needle of expect.bodyContains ?? []) {
      const resolved = resolveExpectationText(needle, variables);
      if (!http.bodyText.includes(resolved)) {
        failures.push(`body does not contain '${resolved}'`);
      }
    }
    if (expect.errorCode) {
      const codes = Array.isArray(expect.errorCode) ? expect.errorCode : [expect.errorCode];
      const actual = evidence.errorCode;
      if (actual === null || !codes.includes(actual)) {
        failures.push(`error code '${actual ?? "?"}' expected ${codes.join(" or ")}`);
      }
    }
  }
  evidence.ok = failures.length === 0;
};

const runRequest = async (
  request: LiveRequest,
  context: {
    args: Args;
    variables: Record<string, string>;
    tlsDir: string;
  },
): Promise<RequestEvidence> => {
  const evidence = evidenceBase(request);
  // The path uses the collection's fixed URL variables; the fixture variables do not change it.
  evidence.path = new URL(
    resolveVariables(request.url, {
      ...LIVE_COLLECTION.variables,
      ...context.variables,
    }),
  ).pathname;

  const missing = requirementsMissing(request, context.variables);
  if (missing.length > 0) {
    evidence.skipped = true;
    evidence.ok = Boolean(request.optional);
    evidence.note = `missing variable(s): ${missing.join(", ")}`;
    if (!request.optional) evidence.failures.push(evidence.note);
    return evidence;
  }

  const variables = { ...LIVE_COLLECTION.variables, ...context.variables };
  const url = resolveVariables(request.url, variables);
  const headers: Record<string, string> = {};
  for (const [name, value] of Object.entries(request.headers ?? {})) {
    headers[name] = resolveVariables(value, variables);
  }
  const body = request.body === undefined ? undefined : resolveVariables(request.body, variables);
  const started = Date.now();

  if (request.expect.tlsError) {
    try {
      await httpOnce(
        url,
        { method: request.method, headers, ...(body !== undefined ? { body } : {}) },
        request.tls,
        context.tlsDir,
        context.args.requestTimeoutMs,
      );
      evidence.latencyMs = Date.now() - started;
      evidence.failures.push("the request completed, but a TLS handshake failure was expected");
      return evidence;
    } catch (error) {
      evidence.latencyMs = Date.now() - started;
      evidence.ok = true;
      evidence.note = `TLS handshake refused as expected: ${redactText(
        (error as Error).message,
      ).slice(0, 160)}`;
      return evidence;
    }
  }

  try {
    if (request.expect.stream) {
      const stream = await streamOnce(url, headers, context.args.streamTimeoutMs);
      evidence.latencyMs = Date.now() - started;
      evidence.status = stream.status;
      evidence.contentType = stream.contentType;
      evidence.bodyBytes = stream.bytes;
      evidence.bodySha256 = sha256Hex(redactText(stream.firstChunk));
      evidence.shape = { kind: "stream", firstEvent: /event:\s*\S+/.exec(stream.firstChunk)?.[0] ?? null };
      const failures = evidence.failures;
      if (!evidence.expectedStatus.includes(stream.status)) {
        failures.push(`status ${stream.status}, expected ${evidence.expectedStatus.join(" or ")}`);
      }
      if (!(stream.contentType ?? "").includes("text/event-stream")) {
        failures.push(`content-type '${stream.contentType ?? "?"}' is not text/event-stream`);
      }
      if (!stream.firstChunk.includes("event: status")) {
        failures.push("the stream did not emit an `event: status` frame");
      }
      evidence.ok = failures.length === 0;
      return evidence;
    }

    const response = await httpOnce(
      url,
      { method: request.method, headers, ...(body !== undefined ? { body } : {}) },
      request.tls,
      context.tlsDir,
      context.args.requestTimeoutMs,
    );
    evidence.latencyMs = Date.now() - started;
    evidence.status = response.status;
    evidence.contentType = headerValue(response.headers, "content-type");
    evidence.bodyBytes = response.bodyBytes;
    const raw = Buffer.from(response.bodyText, "utf8");
    evidence.bodySha256 = digestRedactedBody(raw, evidence.contentType);
    evidence.shape = shapeOfBody(raw, evidence.contentType);
    const json = parseJsonBody({
      status: response.status,
      headers: response.headers,
      body: raw,
      bodyText: response.bodyText,
    });
    evidence.errorCode = errorCodeOf(json);

    if (request.capture) {
      const captured = getPath(json, request.capture.path);
      if (typeof captured === "string" && captured.length > 0) {
        context.variables[request.capture.name] = captured;
      } else if (typeof captured === "number" || typeof captured === "boolean") {
        context.variables[request.capture.name] = String(captured);
      } else {
        evidence.failures.push(
          `capture '${request.capture.name}' not found at '${request.capture.path}'`,
        );
        evidence.ok = false;
        return evidence;
      }
    }

    evaluateEvidence(evidence, request, response, variables, json);
    if (request.capture && !evidence.ok) {
      // A failed request must not leave a half-captured token behind for later requests.
      delete context.variables[request.capture.name];
      evidence.failures.push("capture discarded because the response failed its assertions");
    }
    return evidence;
  } catch (error) {
    evidence.latencyMs = Date.now() - started;
    evidence.failures.push(redactText((error as Error).message));
    return evidence;
  }
};

/* ---------------------------------------------------------------- run main */

const resolveBinary = (name: string, binDir: string): string => {
  const candidates = [path.join(binDir, name), path.join(backendRoot, "target", "debug", name)];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  throw new Error(
    `BINARY_MISSING: ${name} not found under ${binDir}; build the release binaries first:\n` +
      "  cd backend-rs && cargo build --release --workspace",
  );
};

const binaryEvidence = (binaries: Record<string, string>): Record<string, { path: string; sha256: string }> => {
  const out: Record<string, { path: string; sha256: string }> = {};
  for (const [name, file] of Object.entries(binaries)) {
    out[name] = { path: file, sha256: sha256Hex(fs.readFileSync(file)) };
  }
  return out;
};

const gitCommit = async (tmpDir: string): Promise<string | null> => {
  try {
    const result = await runCapture(["git", "rev-parse", "--short", "HEAD"], {
      cwd: repoRoot,
      env: baseEnvironment(tmpDir),
      timeoutMs: 10_000,
    });
    return result.code === 0 ? result.stdout.trim() || null : null;
  } catch {
    return null;
  }
};

const waitForHealth = async (
  child: ServiceChild,
  url: string,
  tlsProfile: TlsProfile,
  tlsDir: string,
  timeoutMs: number,
): Promise<void> => {
  const deadline = Date.now() + timeoutMs;
  let lastError = "";
  while (Date.now() < deadline) {
    if (child.proc.exitCode !== null) {
      throw new Error(
        `SERVICE_EXITED: ${child.name} exited with code ${child.proc.exitCode}\n${readLogTail(child)}`,
      );
    }
    try {
      const response = await httpOnce(
        url,
        { method: "GET", headers: {} },
        tlsProfile,
        tlsDir,
        2_000,
      );
      if (response.status === 200) return;
      lastError = `status ${response.status}`;
    } catch (error) {
      lastError = redactText((error as Error).message).slice(0, 200);
    }
    await sleep(250);
  }
  throw new Error(
    `READINESS_TIMEOUT: ${child.name} did not answer ${url} within ${timeoutMs} ms` +
      `${lastError ? ` (last: ${lastError})` : ""}\n${readLogTail(child)}`,
  );
};

const managedRedis = async (
  args: Args,
  tmpDir: string,
): Promise<{ url: string; managed: boolean; child: ServiceChild | null }> => {
  if (args.redisUrl) {
    return { url: args.redisUrl, managed: false, child: null };
  }
  await assertPortFree(args.redisPort, "managed Redis");
  const redisDir = path.join(tmpDir, "redis");
  fs.mkdirSync(redisDir, { recursive: true });
  const logPath = path.join(tmpDir, "logs", "redis.log");
  fs.mkdirSync(path.dirname(logPath), { recursive: true });
  const fd = fs.openSync(logPath, "a", 0o600);
  const proc = Bun.spawn({
    cmd: [
      "redis-server",
      "--bind",
      "127.0.0.1",
      "--port",
      String(args.redisPort),
      "--save",
      "",
      "--appendonly",
      "no",
      "--dir",
      redisDir,
      "--daemonize",
      "no",
    ],
    cwd: redisDir,
    env: baseEnvironment(tmpDir),
    stdin: "ignore",
    stdout: fd,
    stderr: fd,
  });
  fs.closeSync(fd);
  const child: ServiceChild = {
    name: "redis",
    proc,
    logPath,
    envPath: "",
  };
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    if (proc.exitCode !== null) {
      throw new Error(`REDIS_EXITED: code ${proc.exitCode}\n${readLogTail(child)}`);
    }
    const pong = await new Promise<boolean>((resolve) => {
      const socket = net.connect({ host: "127.0.0.1", port: args.redisPort });
      let data = "";
      let settled = false;
      const finish = (value: boolean): void => {
        if (settled) return;
        settled = true;
        socket.destroy();
        resolve(value);
      };
      socket.setTimeout(1_000, () => finish(false));
      socket.once("connect", () => socket.write("PING\r\n"));
      socket.on("data", (chunk: Buffer) => {
        data += chunk.toString("utf8");
        if (data.includes("+PONG")) finish(true);
      });
      socket.once("error", () => finish(false));
    });
    if (pong) {
      return {
        url: `redis://127.0.0.1:${args.redisPort}`,
        managed: true,
        child,
      };
    }
    await sleep(150);
  }
  throw new Error(`REDIS_READY_TIMEOUT: no PONG on 127.0.0.1:${args.redisPort}\n${readLogTail(child)}`);
};

const ensureFixture = async (
  mainUrl: string,
  fixture: Fixture,
): Promise<void> => {
  const sql = sqlClient(mainUrl);
  try {
    for (let index = 0; index < fixture.statements.length; index += 1) {
      try {
        await sql.unsafe(fixture.statements[index]!);
      } catch (error) {
        throw new Error(
          `FIXTURE_FAILED at statement ${index + 1}/${fixture.statements.length}: ` +
            redactText((error as Error).message).slice(0, 400),
        );
      }
    }
  } finally {
    await sql.close();
  }
};

const pruneSecrets = (tmpDir: string): void => {
  for (const entry of ["env", "tls"]) {
    try {
      fs.rmSync(path.join(tmpDir, entry), { recursive: true, force: true });
    } catch {
      // Best effort.
    }
  }
};

const run = async (args: Args): Promise<number> => {
  if (args.list) {
    for (const request of requestsFor(args.only)) {
      process.stdout.write(
        `${request.id.padEnd(44)} ${request.method.padEnd(6)} ${request.tls.padEnd(15)} ${request.url}\n`,
      );
    }
    return 0;
  }
  if (args.printCollection) {
    process.stdout.write(`${JSON.stringify(toPostmanCollection(), null, 2)}\n`);
    return 0;
  }

  const started = Date.now();
  const runId = crypto.randomBytes(4).toString("hex");
  const tmpDir = path.join("/tmp/opencode", `pg-live-shadow-${runId}`);
  fs.mkdirSync(tmpDir, { recursive: true });
  const tlsDir = path.join(tmpDir, "tls");
  const envDir = path.join(tmpDir, "env");

  const report = baseReport(args);
  report.gitCommit = await gitCommit(tmpDir);
  const children: ServiceChild[] = [];
  let redisChild: ServiceChild | null = null;
  let databaseNames: { main: string; audit: string; log: string } | null = null;
  let adminUrl: string | null = null;
  let fatal: Error | null = null;
  let fixtures: Fixture | null = null;

  const binaries = {
    core: resolveBinary("core-rs", args.binDir),
    adminEdge: resolveBinary("admin-edge", args.binDir),
    merchantEdge: resolveBinary("merchant-edge", args.binDir),
    checkoutEdge: resolveBinary("checkout-edge", args.binDir),
    objectStorage: resolveBinary("object-storage-daemon-rs", args.binDir),
  };
  report.binaries = binaryEvidence({
    "core-rs": binaries.core,
    "admin-edge": binaries.adminEdge,
    "merchant-edge": binaries.merchantEdge,
    "checkout-edge": binaries.checkoutEdge,
    "object-storage-daemon-rs": binaries.objectStorage,
  });

  try {
    const databaseHost = new URL(args.adminUrl);
    report.environment.postgres = {
      host: databaseHost.hostname,
      port: databaseHost.port || "5432",
      databases: { main: "", audit: "", log: "" },
      executionPlane: null,
    };
    adminUrl = adminDatabaseUrl(args.adminUrl);
    const runSuffix = runId.toLowerCase();
    databaseNames = {
      main: `${args.dbPrefix}_${runSuffix}_main`,
      audit: `${args.dbPrefix}_${runSuffix}_audit`,
      log: `${args.dbPrefix}_${runSuffix}_log`,
    };
    for (const name of Object.values(databaseNames)) {
      if (!isSafeDatabaseName(name)) throw new Error(`DATABASE_NAME_INVALID: ${name}`);
    }
    const mainUrl = scratchDatabaseUrl(args.adminUrl, databaseNames.main);
    const auditUrl = scratchDatabaseUrl(args.adminUrl, databaseNames.audit);
    const logUrl = scratchDatabaseUrl(args.adminUrl, databaseNames.log);
    report.environment.postgres.databases = databaseNames;

    for (const port of [args.ports.core, args.ports.admin, args.ports.merchant, args.ports.checkout, args.ports.object]) {
      const label = Object.entries(args.ports).find(([, value]) => value === port)?.[0] ?? "service";
      await assertPortFree(port, label);
    }

    /* 1. databases ------------------------------------------------------ */
    process.stdout.write(`live-shadow ${runId}: creating scratch databases\n`);
    for (const name of Object.values(databaseNames)) {
      await createScratchDatabase(adminUrl, name);
    }

    /* 2. redis ---------------------------------------------------------- */
    const redis = await managedRedis(args, tmpDir);
    redisChild = redis.child;
    if (redis.child) children.push(redis.child);
    report.environment.redis = { url: redis.url, managed: redis.managed };

    /* 3. fixture + migrations ------------------------------------------ */
    process.stdout.write("live-shadow: generating certificates and fixture\n");
    await generateCertificates(tlsDir, tmpDir);
    fixtures = await buildFixture({ runId });

    const migrationEnvPath = path.join(envDir, "migrate.env");
    writeEnvFile(migrationEnvPath, {
      NODE_ENV: "development",
      DATABASE_URL: mainUrl,
      AUDIT_DATABASE_URL: auditUrl,
      LOG_DATABASE_URL: logUrl,
      PGBOUNCER_ENABLED: "false",
      EXECUTION_PLANE: "LIVE",
      KMS_MASTER_KEY: fixtures.secrets.kmsMasterKey,
    });
    const migrationEnv = { ...baseEnvironment(tmpDir), DOTENV_PATH: migrationEnvPath };
    process.stdout.write("live-shadow: applying core migrations\n");
    const coreMigration = await runCapture([binaries.core, "migrate", "deploy", "--json"], {
      cwd: tmpDir,
      env: migrationEnv,
      timeoutMs: args.startupTimeoutMs,
    });
    if (coreMigration.code !== 0 || coreMigration.timedOut) {
      throw new Error(
        `CORE_MIGRATION_FAILED: exit ${coreMigration.code}` +
          `${coreMigration.timedOut ? " (timed out)" : ""}\n` +
          redactedTail([coreMigration.stderr, coreMigration.stdout].filter(Boolean).join("\n")),
      );
    }
    const deployJson = (() => {
      const text = coreMigration.stdout;
      const start = text.indexOf("{");
      const end = text.lastIndexOf("}");
      if (start < 0 || end <= start) return null;
      try {
        return JSON.parse(text.slice(start, end + 1)) as Record<string, unknown>;
      } catch {
        return null;
      }
    })();
    report.migrations.core = {
      ok: true,
      durationMs: coreMigration.durationMs,
      applied: Array.isArray(deployJson?.applied) ? deployJson.applied.length : 0,
      alreadyApplied: Number(deployJson?.alreadyApplied ?? 0),
      schemaVersion: deployJson?.schemaVersion === undefined ? null : Number(deployJson.schemaVersion),
      requiredSchemaVersion:
        deployJson?.requiredSchemaVersion === undefined
          ? null
          : Number(deployJson.requiredSchemaVersion),
      schemaCompatible:
        typeof deployJson?.schemaCompatible === "boolean" ? deployJson.schemaCompatible : null,
      detail: deployJson ? "core-rs migrate deploy --json" : "deploy output was not JSON",
    };
    if (report.migrations.core.schemaCompatible === false) {
      throw new Error(
        `SCHEMA_INCOMPATIBLE: database ${report.migrations.core.schemaVersion} vs required ` +
          `${report.migrations.core.requiredSchemaVersion}`,
      );
    }

    for (const [kind, url, command] of [
      ["audit", auditUrl, "audit"],
      ["log", logUrl, "log"],
    ] as const) {
      const result = await runCapture([binaries.core, "migrate", command, "deploy"], {
        cwd: tmpDir,
        env: migrationEnv,
        timeoutMs: args.startupTimeoutMs,
      });
      report.migrations[kind] = {
        ok: result.code === 0 && !result.timedOut,
        durationMs: result.durationMs,
        applied: 0,
        alreadyApplied: 0,
        schemaVersion: null,
        requiredSchemaVersion: null,
        schemaCompatible: null,
        detail: `core-rs migrate ${command} deploy`,
      };
      if (!report.migrations[kind]!.ok) {
        throw new Error(
          `DATABASE_MIGRATION_FAILED (${kind}): exit ${result.code}\n` +
            redactedTail([result.stderr, result.stdout].filter(Boolean).join("\n")),
        );
      }
    }

    await ensureFixture(mainUrl, fixtures);
    const plane = await readExecutionPlane(mainUrl);
    report.environment.postgres.executionPlane = plane?.plane ?? null;
    if (plane && plane.plane !== "LIVE") {
      throw new Error(`EXECUTION_PLANE_MISMATCH: scratch database reports ${plane.plane}`);
    }

    /* 4. env files ------------------------------------------------------ */
    const coreEnvPath = path.join(envDir, "core.env");
    writeEnvFile(coreEnvPath, {
      NODE_ENV: "development",
      PORT: String(args.ports.core),
      HOST: "127.0.0.1",
      MTLS_REQUIRED: "true",
      MTLS_CA_CERT_PATH: path.join(tlsDir, "ca.pem"),
      MTLS_SERVER_CERT_PATH: path.join(tlsDir, "core-server.pem"),
      MTLS_SERVER_KEY_PATH: path.join(tlsDir, "core-server.key"),
      KMS_MASTER_KEY: fixtures.secrets.kmsMasterKey,
      EXECUTION_PLANE: "LIVE",
      DATABASE_URL: mainUrl,
      AUDIT_DATABASE_URL: auditUrl,
      LOG_DATABASE_URL: logUrl,
      LEADER_ELECTION_DATABASE_URL: mainUrl,
      PGBOUNCER_ENABLED: "false",
      REDIS_URL: redis.url,
      // The smoke run proves the HTTP surface, not the workers. The drain flag is the documented
      // way to disable workers without stranding the queue-only routes.
      WORKER_ENABLED: "false",
      WORKER_BACKGROUND_JOBS_ENABLED: "false",
      WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY: "true",
      APP_RELEASE: "live-shadow",
      APP_COMMIT: report.gitCommit ?? "live-shadow-local",
      RUST_LOG: "info",
    });

    const edgeEnvironment = (port: number, bindKey: string | null, cert: string) => ({
      NODE_ENV: "development",
      PORT: String(port),
      ...(bindKey ? { [bindKey]: "127.0.0.1" } : {}),
      CORE_BACK_URL: `https://127.0.0.1:${args.ports.core}`,
      MTLS_CLIENT_CERT_PATH: path.join(tlsDir, `${cert}.pem`),
      MTLS_CLIENT_KEY_PATH: path.join(tlsDir, `${cert}.key`),
      MTLS_CA_CERT_PATH: path.join(tlsDir, "ca.pem"),
      TRUSTED_PROXY_CIDRS: "127.0.0.1/32,::1/128",
      APP_RELEASE: "live-shadow",
      APP_COMMIT: report.gitCommit ?? "live-shadow-local",
      RUST_LOG: "info",
    });
    const adminEnvPath = path.join(envDir, "admin-edge.env");
    writeEnvFile(adminEnvPath, {
      ...edgeEnvironment(args.ports.admin, "ADMIN_BIND_HOST", "admin-edge"),
      ADMIN_LAN_CIDRS: "127.0.0.1/32,::1/128",
    });
    const merchantEnvPath = path.join(envDir, "merchant-edge.env");
    writeEnvFile(merchantEnvPath, {
      ...edgeEnvironment(args.ports.merchant, "BIND_HOST", "merchant-edge"),
      PG_LIVE_TOKEN_PREFIX: "pg_live_",
    });
    const checkoutEnvPath = path.join(envDir, "checkout-edge.env");
    writeEnvFile(checkoutEnvPath, {
      ...edgeEnvironment(args.ports.checkout, "BIND_HOST", "checkout-edge"),
      CHECKOUT_FRONT_BASE_URL: "http://127.0.0.1:5203",
    });
    const objectEnvPath = path.join(envDir, "object-storage.env");
    writeEnvFile(objectEnvPath, {
      NODE_ENV: "development",
      OBJECT_STORAGE_DAEMON_BIND_HOST: "127.0.0.1",
      OBJECT_STORAGE_DAEMON_PORT: String(args.ports.object),
      OBJECT_STORAGE_ROOT_DIR: path.join(tmpDir, "vault"),
      OBJECT_STORAGE_REQUIRE_MTLS: "true",
      OBJECT_STORAGE_DAEMON_TLS_CA_PATH: path.join(tlsDir, "ca.pem"),
      OBJECT_STORAGE_DAEMON_TLS_CERT_PATH: path.join(tlsDir, "object-storage-server.pem"),
      OBJECT_STORAGE_DAEMON_TLS_KEY_PATH: path.join(tlsDir, "object-storage-server.key"),
      OBJECT_STORAGE_ALLOWED_CLIENT_CNS: "object-storage-client",
      RUST_LOG: "info",
    });
    fs.mkdirSync(path.join(tmpDir, "vault"), { recursive: true });

    /* 5. services ------------------------------------------------------- */
    process.stdout.write("live-shadow: starting object storage, core and edges\n");
    const objectChild = spawnService(children, "object-storage", binaries.objectStorage, objectEnvPath, tmpDir);
    const coreChild = spawnService(children, "core", binaries.core, coreEnvPath, tmpDir);
    const adminChild = spawnService(children, "admin-edge", binaries.adminEdge, adminEnvPath, tmpDir);
    const merchantChild = spawnService(children, "merchant-edge", binaries.merchantEdge, merchantEnvPath, tmpDir);
    const checkoutChild = spawnService(children, "checkout-edge", binaries.checkoutEdge, checkoutEnvPath, tmpDir);

    const objectHealth = `https://127.0.0.1:${args.ports.object}/v1/health`;
    const coreHealth = `https://127.0.0.1:${args.ports.core}/health`;
    const adminHealth = `http://127.0.0.1:${args.ports.admin}/health`;
    const merchantHealth = `http://127.0.0.1:${args.ports.merchant}/health`;
    const checkoutHealth = `http://127.0.0.1:${args.ports.checkout}/health`;

    await waitForHealth(objectChild, objectHealth, "object-storage", tlsDir, args.startupTimeoutMs);
    await waitForHealth(coreChild, coreHealth, "core-admin", tlsDir, args.startupTimeoutMs);
    await waitForHealth(adminChild, adminHealth, "none", tlsDir, args.startupTimeoutMs);
    await waitForHealth(merchantChild, merchantHealth, "none", tlsDir, args.startupTimeoutMs);
    await waitForHealth(checkoutChild, checkoutHealth, "none", tlsDir, args.startupTimeoutMs);

    const counts = await databaseCounts(mainUrl, fixtures);
    report.fixture = {
      ids: fixtures.ids,
      counts: counts.counts,
      expected: fixtures.expect as unknown as Record<string, number>,
      ok: Object.entries(fixtures.expect).every(
        ([key, value]) => Number(counts.counts[key]) === value,
      ),
    };
    if (!report.fixture.ok) {
      throw new Error(
        `FIXTURE_COUNT_MISMATCH: ${JSON.stringify(counts.counts)} vs ${JSON.stringify(fixtures.expect)}`,
      );
    }

    /* 6. matrix --------------------------------------------------------- */
    const blobBody = `live-shadow-object:${runId}`;
    const variables: Record<string, string> = {
      ...LIVE_COLLECTION.variables,
      core: `https://127.0.0.1:${args.ports.core}`,
      admin: `http://127.0.0.1:${args.ports.admin}`,
      merchant: `http://127.0.0.1:${args.ports.merchant}`,
      checkout: `http://127.0.0.1:${args.ports.checkout}`,
      objectStorage: `https://127.0.0.1:${args.ports.object}`,
      staffEmail: fixtures.ids.staffEmail,
      merchantEmail: fixtures.ids.merchantEmail,
      staffPassword: fixtures.secrets.staffPassword,
      merchantPassword: fixtures.secrets.merchantPassword,
      wrongPassword: crypto.randomBytes(18).toString("base64url"),
      apiToken: fixtures.secrets.apiToken,
      merchantId: fixtures.ids.merchantId,
      walletId: fixtures.ids.walletId,
      applicationId: fixtures.ids.applicationId,
      linkKey: fixtures.ids.linkKey,
      attemptId: fixtures.ids.attemptId,
      attemptReference: fixtures.ids.attemptReference,
      blobKey: `live-shadow/${runId}/proof.txt`,
      blobBody,
      blobSha: sha256Hex(blobBody),
    };

    const requests = requestsFor(args.only);
    process.stdout.write(`live-shadow: executing ${requests.length} request(s)\n`);
    for (const request of requests) {
      const evidence = await runRequest(request, { args, variables, tlsDir });
      report.requests.push(evidence);
      const label = evidence.skipped ? "skip" : evidence.ok ? " ok " : "FAIL";
      const status = evidence.status ?? (evidence.failures.length === 0 ? "tls" : "-");
      process.stdout.write(
        `  [${label}] ${request.id.padEnd(42)} ${String(status).padEnd(4)} ${evidence.latencyMs ?? "-"} ms\n`,
      );
    }
  } catch (error) {
    fatal = error instanceof Error ? error : new Error(String(error));
    process.stderr.write(`live-shadow error: ${redactText(fatal.message)}\n`);
  } finally {
    await stopChildren(children);
    redisChild = null;
    report.finishedAt = nowIso();
    report.durationMs = Date.now() - started;
    report.summary = summarize(report.requests);
    report.ledgerCandidates = [
      ...new Set(
        report.requests
          .filter((request) => request.ok)
          .flatMap((request) => request.covers),
      ),
    ].sort();
    report.error = fatal ? redactText(fatal.message) : null;
    const requestsOk =
      report.summary.failed === 0 && report.requests.every((request) => request.ok || request.skipped);
    report.ok = fatal === null && requestsOk && report.fixture?.ok === true;

    if (databaseNames && adminUrl && !args.keepDb) {
      for (const name of Object.values(databaseNames)) {
        try {
          await dropScratchDatabase(adminUrl, name);
        } catch (error) {
          report.warnings.push(
            `could not drop scratch database ${name}: ${redactText((error as Error).message)}`,
          );
        }
      }
    }

    // Secrets are only in env/ and tls/; fail the run by pruning them before the directory is kept.
    if (!report.ok) {
      report.notes.push(
        "The run failed; generated env files and private keys were pruned. Logs were kept for diagnosis.",
      );
      if (!args.keep) pruneSecrets(tmpDir);
    }

    report.artifacts = {
      tempDir: tmpDir,
      kept: fs.existsSync(tmpDir) && (args.keep || !report.ok),
      logs: children.map((child) => child.name),
    };
    if (report.artifacts.kept) {
      fs.writeFileSync(
        path.join(tmpDir, "meta.json"),
        `${JSON.stringify(
          redactValue({
            runId,
            databases: databaseNames,
            ports: args.ports,
            fixture: report.fixture?.ids ?? null,
            redis: report.environment.redis,
            warnings: report.warnings,
          }),
          null,
          2,
        )}\n`,
        { mode: 0o600 },
      );
    }

    if (!report.ok) {
      const failed = report.requests.filter((request) => !request.ok && !request.skipped);
      for (const request of failed) {
        process.stderr.write(
          `  ${request.id}: ${request.failures.join("; ") || "unknown failure"}\n`,
        );
      }
      const failedLogs = children.filter((child) => child.proc.exitCode !== null);
      for (const child of failedLogs) {
        const tail = readLogTail(child, 20);
        if (tail) process.stderr.write(`  ${child.name} log tail:\n${tail}\n`);
      }
    }

    try {
      const written = writeReports(report, args);
      process.stdout.write(
        `live-shadow: ${report.summary.passed}/${report.summary.total} green` +
          ` (${report.summary.failed} failed, ${report.summary.skipped} skipped)\n` +
          `  report:   ${written.json}\n` +
          `  markdown: ${written.markdown}\n`,
      );
      if (report.artifacts.kept) {
        process.stdout.write(`  logs kept: ${tmpDir}/logs\n`);
      }
    } catch (error) {
      process.stderr.write(
        `REPORT_WRITE_FAILED: ${redactText((error as Error).message)}\n` +
          `report was computed in memory; temp dir: ${tmpDir}\n`,
      );
      if (fatal === null) fatal = error as Error;
      report.ok = false;
    }

    if (report.ok && !args.keep) {
      try {
        fs.rmSync(tmpDir, { recursive: true, force: true });
      } catch {
        // Best effort; the artifacts block says whether it was kept.
      }
    }
  }

  return report.ok ? 0 : 1;
};

const main = async (): Promise<void> => {
  let args: Args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (error) {
    process.stderr.write(`${redactText((error as Error).message)}\n`);
    process.exitCode = 2;
    return;
  }
  if (args.help) {
    process.stdout.write(helpText());
    return;
  }
  process.exitCode = await run(args);
};

if (import.meta.main) {
  await main();
}
