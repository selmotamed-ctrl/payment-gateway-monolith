// UAT Studio v3 Verification Runner backend.
// Runs allowlisted read-only checks against packaged assets and release binaries; only
// vr-bench-smoke mutates its Sandbox target and is guarded by preflight + confirmation.
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { VERIFICATION_RUNNERS, getVerificationRunner } from "../../catalog/runners.ts";
import type { VerificationRunnerMeta } from "../../catalog/types.ts";
import { readSecret } from "../credentials.ts";
import { HttpError } from "../http.ts";
import { redactString } from "../redact.ts";
import type { UatStore } from "../store.ts";

const PREFLIGHT_TTL_MS = 10 * 60 * 1000;
const runnerPreflightCache = new Map<string, Map<string, { ok: boolean; at: number }>>();
const RUNNER_TIMEOUT_MS = 10 * 60 * 1000;

export interface RunnerCheck {
  code: string;
  label: string;
  ok: boolean;
  detail: string;
}

export interface RunnerPreflightResult {
  runnerId: string;
  ok: boolean;
  checks: RunnerCheck[];
  checkedAt: string;
}

export interface RunnerRunResult {
  runnerId: string;
  ok: boolean;
  exitCode: number | null;
  durationMs: number;
  output: {
    summary: string;
    stdout: string;
    stderr: string;
    details?: unknown;
  };
  error?: { code: string; message: string };
  logId: string;
}

function check(code: string, label: string, ok: boolean, detail: string): RunnerCheck {
  return { code, label, ok, detail: redactString(detail) };
}

function clean(value: string, limit = 12_000): string {
  return redactString(value)
    .replace(/postgres(?:ql)?:\/\/\S+/gi, "<redacted-db-url>")
    .replace(/\bBearer\s+\S+/gi, "<redacted>")
    .slice(0, limit);
}

function assetRoot(): string {
  const explicit = process.env.UAT_RUNNER_ROOT?.trim();
  if (explicit) return path.resolve(explicit);
  // server/runners -> uat-studio -> repository/release root (the bundle keeps assets beside
  // uat-studio under /opt/pg-uat/current).
  return path.resolve(import.meta.dir, "../../..");
}

function asset(...parts: string[]): string {
  return path.join(assetRoot(), ...parts);
}

function coreBinary(): string {
  const explicit = process.env.UAT_CORE_BIN?.trim();
  if (explicit && explicit.length > 0) {
    if (fs.existsSync(explicit)) {
      try {
        fs.accessSync(explicit, fs.constants.X_OK);
        return explicit;
      } catch {
        // fall back below
      }
    }
    if (fs.existsSync("/opt/pg/current/bin/core-rs")) return "/opt/pg/current/bin/core-rs";
    return explicit;
  }
  return "/opt/pg/current/bin/core-rs";
}

function benchBinary(): string {
  const explicit = process.env.UAT_BENCH_PG_BIN?.trim();
  return explicit || asset("backend-rs", "target", "release", "pg-bench");
}

function binaryExists(file: string): boolean {
  try {
    const stat = fs.statSync(file);
    if (!stat.isFile()) return false;
    fs.accessSync(file, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function readJsonFile<T = unknown>(file: string): T {
  return JSON.parse(fs.readFileSync(file, "utf8")) as T;
}

function sha256Hex(data: Buffer | string): string {
  return crypto.createHash("sha256").update(data).digest("hex");
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readCredential(name: string): string | null {
  return readSecret(name);
}

async function spawnCaptured(
  argv: string[],
  env: Record<string, string>,
  cwd: string | undefined,
  timeoutMs: number,
): Promise<{ exitCode: number; stdout: string; stderr: string; timedOut: boolean }> {
  let proc: ReturnType<typeof Bun.spawn>;
  try {
    proc = Bun.spawn(argv, {
      env,
      cwd: cwd && fs.existsSync(cwd) ? cwd : undefined,
      stdout: "pipe",
      stderr: "pipe",
      stdin: "ignore",
    });
  } catch (error) {
    return {
      exitCode: 127,
      stdout: "",
      stderr: error instanceof Error ? error.message : String(error),
      timedOut: false,
    };
  }
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    try {
      proc.kill();
    } catch {
      // ignore kill failure
    }
  }, timeoutMs);
  try {
    const [stdout, stderr, code] = await Promise.all([
      new Response(proc.stdout as ReadableStream<Uint8Array>).text(),
      new Response(proc.stderr as ReadableStream<Uint8Array>).text(),
      proc.exited,
    ]);
    return {
      exitCode: timedOut ? 124 : Number(code),
      stdout,
      stderr,
      timedOut,
    };
  } finally {
    clearTimeout(timer);
  }
}

function baseEnv(extra: Record<string, string> = {}): Record<string, string> {
  return {
    PATH: process.env.PATH ?? "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
    HOME: process.env.UAT_RUNNER_HOME || "/var/lib/pg-uat",
    TMPDIR: process.env.TMPDIR || "/tmp",
    NODE_ENV: process.env.NODE_ENV ?? "development",
    ...extra,
  };
}

function databasesForCodegen(): { url: string; source: string } | null {
  const live = readCredential("UAT_LIVE_READONLY_DATABASE_URL");
  if (live) return { url: live, source: "Live read-only credential" };
  const sandbox = readCredential("UAT_SANDBOX_DATABASE_URL");
  if (sandbox) return { url: sandbox, source: "Sandbox credential" };
  return null;
}

function verifyGolden(): { ok: boolean; stdout: string; stderr: string; details: unknown } {
  const base = asset("backend-rs");
  const manifestPath = path.join(base, "tests", "golden-vectors", "MANIFEST.sha256");
  if (!fs.existsSync(manifestPath)) {
    return {
      ok: false,
      stdout: "",
      stderr: `Missing golden vector manifest at ${manifestPath}`,
      details: null,
    };
  }
  const lines = fs
    .readFileSync(manifestPath, "utf8")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  const failures: string[] = [];
  let verified = 0;
  const outputLines: string[] = [];
  for (const line of lines) {
    const match = /^([0-9a-f]{64})\s+\*?(.+)$/.exec(line);
    if (!match) {
      failures.push(`malformed manifest line: ${line.slice(0, 120)}`);
      continue;
    }
    const expected = match[1]!;
    const rel = match[2]!.trim();
    const full = path.join(base, rel);
    if (!fs.existsSync(full)) {
      failures.push(`MISSING ${rel}`);
      outputLines.push(`FAILED ${rel}: missing`);
      continue;
    }
    const actual = sha256Hex(fs.readFileSync(full));
    if (actual !== expected) {
      failures.push(`MISMATCH ${rel}`);
      outputLines.push(`FAILED ${rel}: expected ${expected} got ${actual}`);
    } else {
      verified += 1;
      outputLines.push(`OK ${rel}`);
    }
  }
  return {
    ok: failures.length === 0 && verified === lines.length,
    stdout: outputLines.join("\n"),
    stderr: failures.join("\n"),
    details: { manifestEntries: lines.length, verified, failures: failures.length },
  };
}

function verifyTranscripts(): { ok: boolean; stdout: string; stderr: string; details: unknown } {
  const fixtureDir = asset("backend-rs", "tests", "golden-vectors", "report-transcripts");
  if (!fs.existsSync(fixtureDir)) {
    return { ok: false, stdout: "", stderr: `Missing transcript fixture directory ${fixtureDir}`, details: null };
  }
  const failures: string[] = [];
  const lines: string[] = [];
  const mainManifestPath = path.join(fixtureDir, "manifest.json");
  const mainManifest = readJsonFile<{ cases?: Array<Record<string, unknown>> }>(mainManifestPath);
  const cases = Array.isArray(mainManifest.cases) ? mainManifest.cases : [];
  if (cases.length < 10) failures.push("report transcript manifest has fewer than 10 cases");
  for (const entry of cases) {
    const file = typeof entry.markdown_file === "string" ? entry.markdown_file : "";
    const expected = typeof entry.markdown_sha256 === "string" ? entry.markdown_sha256 : "";
    const expectedOut = entry.expected;
    const full = path.join(fixtureDir, file);
    if (!file || !fs.existsSync(full)) {
      failures.push(`missing transcript fixture ${file || "(empty)"}`);
      continue;
    }
    const actual = sha256Hex(fs.readFileSync(full));
    if (actual !== expected) failures.push(`hash mismatch ${file}`);
    if (!isRecord(expectedOut)) {
      failures.push(`missing expected response metadata for ${file}`);
    } else {
      for (const key of ["filename", "contentType", "specVersion", "engineVersion", "transcriptVersion"]) {
        if (typeof expectedOut[key] !== "string" || expectedOut[key] === "") {
          failures.push(`missing expected.${key} for ${file}`);
        }
      }
    }
    lines.push(`${actual === expected ? "OK" : "FAILED"} ${file}`);
  }
  const merchantManifest = readJsonFile<Record<string, any>>(path.join(fixtureDir, "merchant.json"));
  for (const key of ["assets", "no_assets", "chrome"]) {
    const entry = merchantManifest[key];
    if (!isRecord(entry)) {
      failures.push(`merchant.json missing ${key}`);
      continue;
    }
    const file = typeof entry.markdown_file === "string" ? entry.markdown_file : "";
    const full = path.join(fixtureDir, file);
    if (!file || !fs.existsSync(full)) {
      failures.push(`missing merchant transcript fixture ${key}/${file}`);
      continue;
    }
    const actual = sha256Hex(fs.readFileSync(full));
    if (actual !== entry.sha256) failures.push(`hash mismatch merchant ${key}`);
    lines.push(`${actual === entry.sha256 ? "OK" : "FAILED"} ${file} (merchant ${key})`);
  }
  const promptManifest = readJsonFile<{ cases?: unknown[]; full_transcript?: unknown }>(
    path.join(fixtureDir, "prompts", "cases.json"),
  );
  const promptCases = Array.isArray(promptManifest.cases) ? promptManifest.cases : [];
  if (promptCases.length < 4) failures.push("migration prompt cases fewer than 4");
  for (const file of [
    "prompts/report.md",
    "prompts/chrome.md",
    "prompts/chrome-no-issues.md",
    "prompts/report-full-transcript.md",
    "prompts/report-empty-target-version.md",
    "prompts/report-merchant.md",
  ]) {
    const full = path.join(fixtureDir, file);
    if (!fs.existsSync(full) || fs.readFileSync(full).length === 0) {
      failures.push(`missing or empty migration prompt fixture ${file}`);
    } else {
      lines.push(`OK ${file}`);
    }
  }
  const committedPairs: Array<[string, string]> = [
    [
      "backend-rs/bins/core-rs/src/routes/admin_report_engine/transcript_admin.md",
      "report-full.md",
    ],
    [
      "backend-rs/bins/core-rs/src/routes/admin_report_engine/transcript_chrome_admin.md",
      "chrome-full.md",
    ],
    [
      "backend-rs/bins/core-rs/src/routes/merchant/transcript_merchant_assets.md",
      "report-merchant-assets.md",
    ],
    [
      "backend-rs/bins/core-rs/src/routes/merchant/transcript_merchant_no_assets.md",
      "report-merchant-no-assets.md",
    ],
    [
      "backend-rs/bins/core-rs/src/routes/merchant/transcript_chrome_merchant.md",
      "chrome-merchant.md",
    ],
  ];
  for (const [committedRel, fixtureName] of committedPairs) {
    const committed = asset(committedRel);
    const fixture = path.join(fixtureDir, fixtureName);
    if (!fs.existsSync(committed)) {
      failures.push(`missing committed transcript snapshot ${committedRel}`);
      continue;
    }
    if (!fs.existsSync(fixture)) {
      failures.push(`missing transcript fixture ${fixtureName}`);
      continue;
    }
    const same = Buffer.compare(fs.readFileSync(committed), fs.readFileSync(fixture)) === 0;
    if (!same) failures.push(`committed snapshot ${committedRel} differs from ${fixtureName}`);
    lines.push(`${same ? "OK" : "FAILED"} committed ${path.basename(committedRel)} == ${fixtureName}`);
  }
  return {
    ok: failures.length === 0,
    stdout: lines.join("\n"),
    stderr: failures.join("\n"),
    details: {
      reportCases: cases.length,
      promptCases: promptCases.length,
      committedSnapshots: committedPairs.length,
      failures: failures.length,
    },
  };
}

async function verifyRouteContract(): Promise<{
  ok: boolean;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  details?: unknown;
}> {
  const binary = coreBinary();
  if (!binaryExists(binary)) {
    return { ok: false, exitCode: 127, stdout: "", stderr: `Missing core-rs binary at ${binary}` };
  }
  const env = baseEnv();
  const check = await spawnCaptured([binary, "routes", "check"], env, undefined, 60_000);
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-route-contract-"));
  const exportedFile = path.join(tmpDir, "routes-export.json");
  try {
    const exported = await spawnCaptured([binary, "routes", "export", "--out", exportedFile], env, undefined, 60_000);
    const failures: string[] = [];
    if (check.exitCode !== 0) failures.push(`routes check exited ${check.exitCode}`);
    if (exported.exitCode !== 0) failures.push(`routes export exited ${exported.exitCode}`);
    let comparedEntries = 0;
    let shippedEntries = 0;
    if (exported.exitCode === 0 && fs.existsSync(exportedFile)) {
      const committedPath = asset("backend-rs", "bins", "core-rs", "routes-policy.json");
      if (!fs.existsSync(committedPath)) {
        failures.push("packaged routes-policy.json is missing");
      } else {
        const exportedJson = readJsonFile<Array<Record<string, unknown>>>(exportedFile);
        const committedJson = readJsonFile<Array<Record<string, unknown>>>(committedPath);
        shippedEntries = committedJson.length;
        const keyOf = (entry: Record<string, unknown>) =>
          `${String(entry.method ?? "").toUpperCase()} ${String(entry.path ?? "")}`;
        const exportedMap = new Map(exportedJson.map((entry) => [keyOf(entry), entry]));
        const committedMap = new Map(committedJson.map((entry) => [keyOf(entry), entry]));
        for (const [key, committedEntry] of committedMap) {
          const exportedEntry = exportedMap.get(key);
          if (!exportedEntry) {
            failures.push(`mounted routes missing committed policy entry ${key}`);
            continue;
          }
          comparedEntries += 1;
          for (const field of ["method", "path", "channel", "authn"]) {
            const expected = field === "method" ? String(committedEntry[field] ?? "").toUpperCase() : committedEntry[field];
            const actual = field === "method" ? String(exportedEntry[field] ?? "").toUpperCase() : exportedEntry[field];
            if (JSON.stringify(expected) !== JSON.stringify(actual)) {
              failures.push(`field ${field} mismatch for ${key}`);
            }
          }
          if (String(committedEntry.tsOrigin ?? "").trim().length === 0) {
            failures.push(`committed policy entry ${key} has empty tsOrigin`);
          }
        }
        for (const key of exportedMap.keys()) {
          if (!committedMap.has(key)) failures.push(`mounted route ${key} is absent from committed routes-policy.json`);
        }
        if (exportedJson.length === 0) failures.push("routes export returned zero entries");
      }
    } else {
      failures.push("routes export output file was not produced");
    }
    return {
      ok: failures.length === 0,
      exitCode: failures.length === 0 ? 0 : 1,
      stdout: [check.stdout.trim(), exported.stdout.trim()].filter(Boolean).join("\n"),
      stderr: failures.join("\n") || exported.stderr,
      details: { shippedEntries, comparedEntries, failures: failures.length },
    };
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function verifyCodegen(): Promise<{
  ok: boolean;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  details?: unknown;
}> {
  const binary = coreBinary();
  const db = databasesForCodegen();
  if (!binaryExists(binary)) {
    return { ok: false, exitCode: 127, stdout: "", stderr: `Missing core-rs binary at ${binary}` };
  }
  if (!db) {
    return {
      ok: false,
      exitCode: 127,
      stdout: "",
      stderr: "Missing read-only database credential for schema codegen.",
    };
  }
  const env = baseEnv({
    DATABASE_URL: db.url,
    PGBOUNCER_ENABLED: "false",
    MTLS_REQUIRED: "false",
    EXECUTION_PLANE: "SANDBOX",
    DEPLOYMENT_ENV: process.env.NODE_ENV ?? "development",
  });
  const result = await spawnCaptured([binary, "schema", "codegen", "--check"], env, undefined, 120_000);
  return {
    ok: result.exitCode === 0 && !result.timedOut,
    exitCode: result.exitCode,
    stdout: result.stdout,
    stderr: result.stderr,
    details: { databaseSource: db.source, timedOut: result.timedOut },
  };
}

function verifyCompanion(): { ok: boolean; stdout: string; stderr: string; details: unknown } {
  const dir = asset("companion-app", "public", "content");
  const bundlePath = path.join(dir, "bundle.json");
  const manifestPath = path.join(dir, "manifest.json");
  if (!fs.existsSync(bundlePath) || !fs.existsSync(manifestPath)) {
    return {
      ok: false,
      stdout: "",
      stderr: "Packaged companion content bundle or manifest is missing.",
      details: null,
    };
  }
  const failures: string[] = [];
  const lines: string[] = [];
  const rawBundle = fs.readFileSync(bundlePath);
  const manifest = readJsonFile<Record<string, any>>(manifestPath);
  const bundle = readJsonFile<Record<string, any>>(bundlePath);
  const bundleHash = sha256Hex(rawBundle);
  if (manifest.bundleSha256 !== bundleHash) failures.push("manifest.bundleSha256 does not match bundle bytes");
  if (manifest.bundleBytes !== rawBundle.length) failures.push("manifest.bundleBytes does not match bundle size");
  lines.push(`bundle sha256 ${bundleHash}`);
  const meta = isRecord(bundle.meta) ? bundle.meta : {};
  for (const key of ["bundleSha256", "bundleBytes"]) {
    // meta may legitimately omit bundle self-hash; if present it must match.
    if (key in meta && meta[key] !== manifest[key]) failures.push(`bundle.meta.${key} does not match manifest`);
  }
  for (const key of ["contentVersion", "contentHash", "guideSourceSha256", "academyContentHash"]) {
    if (meta[key] !== manifest[key]) failures.push(`bundle.meta.${key} does not match manifest`);
  }
  const bundleCounts = isRecord(meta.counts) ? meta.counts : {};
  const manifestCounts = isRecord(manifest.counts) ? manifest.counts : {};
  for (const [key, value] of Object.entries(manifestCounts)) {
    if (bundleCounts[key] !== value) failures.push(`count mismatch for ${key}`);
  }
  const academy = isRecord(bundle.academy) ? bundle.academy : {};
  const academyMeta = isRecord(academy.meta) ? academy.meta : {};
  if (academyMeta.contentHash !== manifest.academyContentHash) failures.push("academy meta contentHash mismatch");
  if ("examPool" in academy) failures.push("academy bundle contains examPool (server-graded questions leaked)");
  if ("examPoolQuestions" in academy || "examQuestions" in academy) failures.push("academy bundle contains exam question array");
  const blueprints = Array.isArray(academy.examBlueprints) ? academy.examBlueprints : [];
  for (const blueprint of blueprints) {
    if (isRecord(blueprint) && ("questions" in blueprint || "answers" in blueprint)) {
      failures.push("exam blueprint contains question/answer payload");
    }
  }
  const rawSearch = rawBundle.toString("utf8");
  if (rawSearch.includes("correctOption") || rawSearch.includes("answerKey") || rawSearch.includes("\"examPool\":")) {
    failures.push("bundle text contains a server-exam answer-key marker");
  }
  lines.push(`manifest counts keys=${Object.keys(manifestCounts).length}`);
  lines.push(`exam blueprints=${blueprints.length}; no exam answer pool present`);
  return {
    ok: failures.length === 0,
    stdout: lines.join("\n"),
    stderr: failures.join("\n"),
    details: {
      bundleBytes: rawBundle.length,
      countsChecked: Object.keys(manifestCounts).length,
      examBlueprints: blueprints.length,
      failures: failures.length,
    },
  };
}

async function verifyLiveShadow(): Promise<{
  ok: boolean;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  details?: unknown;
}> {
  const adminUrl = readCredential("UAT_LIVE_SHADOW_ADMIN_URL");
  if (!adminUrl) {
    return {
      ok: false,
      exitCode: 127,
      stdout: "",
      stderr: "Missing server-held scratch database maintenance URL credential (UAT_LIVE_SHADOW_ADMIN_URL).",
    };
  }
  const script = asset("backend-rs", "tools", "live", "run.ts");
  if (!fs.existsSync(script)) {
    return { ok: false, exitCode: 127, stdout: "", stderr: `Packaged live-shadow runner script is missing at ${script}` };
  }
  const binDir = process.env.UAT_LIVE_SHADOW_BIN_DIR?.trim() || "/opt/pg/current/bin";
  const reportDir = process.env.UAT_LIVE_SHADOW_REPORT_DIR?.trim() || "/var/lib/pg-uat";
  const redisUrl = readCredential("UAT_LIVE_SHADOW_REDIS_URL") || process.env.PG_LIVE_SHADOW_REDIS_URL || "";
  const env = baseEnv({
    PG_LIVE_SHADOW_ADMIN_URL: adminUrl,
    ...(redisUrl ? { PG_LIVE_SHADOW_REDIS_URL: redisUrl } : {}),
  });
  const argv = [
    process.execPath,
    script,
    "--bin-dir",
    binDir,
    "--report-dir",
    reportDir,
    "--object-port",
    process.env.UAT_LIVE_SHADOW_OBJECT_PORT || "14095",
    "--core-port",
    process.env.UAT_LIVE_SHADOW_CORE_PORT || "14100",
    "--admin-port",
    process.env.UAT_LIVE_SHADOW_ADMIN_PORT || "14101",
    "--merchant-port",
    process.env.UAT_LIVE_SHADOW_MERCHANT_PORT || "14102",
    "--checkout-port",
    process.env.UAT_LIVE_SHADOW_CHECKOUT_PORT || "14103",
  ];
  if (!redisUrl) {
    argv.push("--redis-port", process.env.UAT_LIVE_SHADOW_REDIS_PORT || "14679");
  }
  const result = await spawnCaptured(argv, env, assetRoot(), RUNNER_TIMEOUT_MS);
  return {
    ok: result.exitCode === 0 && !result.timedOut,
    exitCode: result.exitCode,
    stdout: result.stdout,
    stderr: result.stderr,
    details: { reportDir, timedOut: result.timedOut },
  };
}

async function verifyPackagedTestBinary(
  runnerId: string,
  binaryEnv: string,
  dbCredential: string,
  testFilter: string | null,
  timeoutMs: number,
): Promise<{
  ok: boolean;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  details?: unknown;
}> {
  const binary = process.env[binaryEnv]?.trim() || "";
  const dbUrl = readCredential(dbCredential);
  if (!binary || !binaryExists(binary)) {
    return {
      ok: false,
      exitCode: 127,
      stdout: "",
      stderr: `Missing packaged runner binary for ${runnerId} (${binaryEnv}).`,
    };
  }
  if (!dbUrl) {
    return {
      ok: false,
      exitCode: 127,
      stdout: "",
      stderr: `Missing server-held test database credential ${dbCredential}.`,
    };
  }
  const env = baseEnv({
    PG_TEST_DATABASE_URL: dbUrl,
    DATABASE_URL: dbUrl,
    REQUIRE_DB_TESTS: "1",
  });
  const argv = [binary, ...(testFilter ? [testFilter, "--nocapture"] : ["--nocapture"])];
  const result = await spawnCaptured(argv, env, undefined, timeoutMs);
  const outputText = `${result.stdout}\n${result.stderr}`;
  const skipped = /\bSKIP\b/.test(outputText) || /skip: PostgreSQL/i.test(outputText);
  return {
    ok: result.exitCode === 0 && !result.timedOut && !skipped,
    exitCode: result.exitCode,
    stdout: result.stdout,
    stderr: skipped ? `${result.stderr}\nRunner refused a skipped database test.` : result.stderr,
    details: { skipped },
  };
}

const PRODUCTION_TARGET_RE =
  /^\s*(?:export\s+)?(?:DEPLOY_ENV|DEPLOYMENT_ENV|ENVIRONMENT)\s*=\s*(?:"production"|'production'|production)\s*(?:#.*)?$/im;

function resolveBenchTargetEnv():
  | { ok: true; envPath: string }
  | { ok: false; stderr: string } {
  const envPath =
    process.env.UAT_BENCH_TARGET_ENV?.trim() || readCredential("UAT_BENCH_TARGET_ENV") || "";
  if (!envPath || !fs.existsSync(envPath)) {
    return {
      ok: false,
      stderr: "Missing server-held pg-bench target deployment document (UAT_BENCH_TARGET_ENV).",
    };
  }
  let raw: string;
  try {
    raw = fs.readFileSync(envPath, "utf8");
  } catch {
    return {
      ok: false,
      stderr: "Server-held pg-bench target deployment document (UAT_BENCH_TARGET_ENV) could not be read.",
    };
  }
  if (PRODUCTION_TARGET_RE.test(raw)) {
    return {
      ok: false,
      stderr: "Refusing pg-bench smoke against a production deployment.",
    };
  }
  return { ok: true, envPath };
}

async function verifyBenchSmoke(): Promise<{
  ok: boolean;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  details?: unknown;
}> {
  const binary = benchBinary();
  if (!binaryExists(binary)) {
    return { ok: false, exitCode: 127, stdout: "", stderr: "Packaged pg-bench binary is missing." };
  }
  const target = resolveBenchTargetEnv();
  if (!target.ok) {
    return { ok: false, exitCode: 127, stdout: "", stderr: target.stderr };
  }
  const { envPath } = target;
  const runId = `uat-smoke-${Date.now()}`;
  const env = baseEnv({
    DEV_PASSWORD: readCredential("DEV_PASSWORD") || "",
    DATABASE_URL: readCredential("UAT_LIVE_READONLY_DATABASE_URL") || "",
    FAKE_RAILS_SEEDER_TOKEN: readCredential("FAKE_RAILS_SEEDER_TOKEN") || "",
    FAKE_RAILS_CONTROL_TOKEN: readCredential("FAKE_RAILS_CONTROL_TOKEN") || "",
  });
  const result = await spawnCaptured(
    [
      binary,
      "--env",
      envPath,
      "run",
      "--run-id",
      runId,
      "--profile",
      "as-deployed",
      "--scenario",
      "checkout-e2e",
      "--stages",
      "1",
      "--duration",
      "10s",
      "--links",
      "2",
      "--no-ssh",
      "--no-sampler",
    ],
    env,
    "/var/lib/pg-uat",
    180_000,
  );
  return {
    ok: result.exitCode === 0 && !result.timedOut,
    exitCode: result.exitCode,
    stdout: result.stdout,
    stderr: result.stderr,
    details: { runId, timeoutMs: 180_000, timedOut: result.timedOut },
  };
}

function recordPreflight(sessionId: string, runnerId: string, result: RunnerPreflightResult): void {
  let byRunner = runnerPreflightCache.get(sessionId);
  if (!byRunner) {
    byRunner = new Map();
    runnerPreflightCache.set(sessionId, byRunner);
  }
  byRunner.set(runnerId, { ok: result.ok, at: Date.now() });
}

function preflightState(sessionId: string, runnerId: string): "missing" | "passed" | "failed" {
  const entry = runnerPreflightCache.get(sessionId)?.get(runnerId);
  if (!entry) return "missing";
  if (Date.now() - entry.at >= PREFLIGHT_TTL_MS) {
    runnerPreflightCache.get(sessionId)?.delete(runnerId);
    return "missing";
  }
  return entry.ok ? "passed" : "failed";
}

export async function preflightRunner(
  runnerId: string,
  sessionId: string,
): Promise<RunnerPreflightResult> {
  const runner = getVerificationRunner(runnerId);
  if (!runner) throw new HttpError(404, "RUNNER_NOT_FOUND", "Unknown Verification Runner action.");
  const checks: RunnerCheck[] = [];
  const add = (code: string, label: string, ok: boolean, detail: string) =>
    checks.push(check(code, label, ok, detail));

  const benchTarget = runner.id === "vr-bench-smoke" ? resolveBenchTargetEnv() : null;
  const assetChecks: Record<string, boolean> = {
    "vr-verify-transcripts": fs.existsSync(
      asset("backend-rs", "tests", "golden-vectors", "report-transcripts", "manifest.json"),
    ),
    "vr-verify-route-contract":
      binaryExists(coreBinary()) &&
      fs.existsSync(asset("backend-rs", "bins", "core-rs", "routes-policy.json")),
    "vr-verify-golden": fs.existsSync(
      asset("backend-rs", "tests", "golden-vectors", "MANIFEST.sha256"),
    ),
    "vr-verify-codegen": binaryExists(coreBinary()) && databasesForCodegen() !== null,
    "vr-verify-companion":
      fs.existsSync(asset("companion-app", "public", "content", "bundle.json")) &&
      fs.existsSync(asset("companion-app", "public", "content", "manifest.json")),
    "vr-live-shadow-smoke":
      fs.existsSync(asset("backend-rs", "tools", "live", "run.ts")) &&
      readCredential("UAT_LIVE_SHADOW_ADMIN_URL") !== null &&
      ["core-rs", "admin-edge", "merchant-edge", "checkout-edge", "object-storage-daemon-rs"].every(
        (name) => binaryExists(path.join(process.env.UAT_LIVE_SHADOW_BIN_DIR || "/opt/pg/current/bin", name)),
      ),
    "vr-evolution-e2e": Boolean(process.env.UAT_EVOLUTION_RUNNER_BIN && binaryExists(process.env.UAT_EVOLUTION_RUNNER_BIN)) &&
      readCredential("UAT_EVOLUTION_TEST_DATABASE_URL") !== null,
    "vr-bench-smoke":
      binaryExists(benchBinary()) && Boolean(benchTarget?.ok),
    "vr-ledger-shard-repair":
      Boolean(process.env.UAT_LEDGER_REPAIR_RUNNER_BIN && binaryExists(process.env.UAT_LEDGER_REPAIR_RUNNER_BIN)) &&
      readCredential("UAT_LEDGER_REPAIR_TEST_DATABASE_URL") !== null,
  };

  if (runner.id === "vr-verify-codegen") {
    const db = databasesForCodegen();
    add(
      "CODEGEN_PREREQUISITES",
      "Release core-rs binary and read-only PostgreSQL credential are present",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? `core-rs and ${db?.source} are available.`
        : "Missing core-rs binary or read-only database credential.",
    );
  } else if (runner.id === "vr-verify-route-contract") {
    add(
      "ROUTE_ASSETS",
      "Release core-rs binary and committed routes-policy.json are packaged",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? "core-rs and routes-policy.json are present under the runner asset root."
        : "Missing core-rs binary or packaged routes-policy.json.",
    );
  } else if (runner.id === "vr-verify-golden") {
    add(
      "GOLDEN_ASSETS",
      "Golden-vector manifest and files are packaged",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? "MANIFEST.sha256 is present under the runner asset root."
        : "Missing packaged backend-rs/tests/golden-vectors/MANIFEST.sha256.",
    );
  } else if (runner.id === "vr-verify-transcripts") {
    add(
      "TRANSCRIPT_ASSETS",
      "Transcript fixtures and committed snapshots are packaged",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? "Report/transcript fixture manifests are present."
        : "Missing packaged report transcript fixtures.",
    );
  } else if (runner.id === "vr-verify-companion") {
    add(
      "COMPANION_ASSETS",
      "Companion content bundle and manifest are packaged",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? "companion bundle.json and manifest.json are present."
        : "Missing packaged companion content bundle or manifest.",
    );
  } else if (runner.id === "vr-live-shadow-smoke") {
    add(
      "LIVE_SHADOW_PREREQUISITES",
      "Release binaries, packaged live scripts and scratch database credential are present",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? "Five release binaries, tools/live script and scratch admin credential are available."
        : "Missing release binary, packaged tools/live script or UAT_LIVE_SHADOW_ADMIN_URL.",
    );
  } else if (runner.id === "vr-evolution-e2e") {
    add(
      "EVOLUTION_RUNNER",
      "Packaged evolution test binary and dedicated test database credential are present",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? "Evolution runner binary and test database credential are available."
        : "Missing UAT_EVOLUTION_RUNNER_BIN or UAT_EVOLUTION_TEST_DATABASE_URL.",
    );
  } else if (runner.id === "vr-bench-smoke") {
    const prodGuard = assetChecks[runner.id] ?? false;
    add(
      "BENCH_PREREQUISITES",
      "pg-bench binary, non-production target document and test-server guard are present",
      prodGuard,
      prodGuard
        ? "pg-bench and a non-production UAT_BENCH_TARGET_ENV are configured."
        : (benchTarget && !benchTarget.ok
            ? benchTarget.stderr
            : "Missing packaged pg-bench binary or non-production UAT_BENCH_TARGET_ENV."),
    );
  } else if (runner.id === "vr-ledger-shard-repair") {
    add(
      "LEDGER_RUNNER",
      "Packaged ledger test binary and dedicated test database credential are present",
      assetChecks[runner.id] ?? false,
      assetChecks[runner.id]
        ? "Ledger runner binary and test database credential are available."
        : "Missing UAT_LEDGER_REPAIR_RUNNER_BIN or UAT_LEDGER_REPAIR_TEST_DATABASE_URL.",
    );
  } else {
    add("RUNNER_PREREQUISITES", "Runner prerequisites are present", false, "Unknown runner.");
  }

  const result: RunnerPreflightResult = {
    runnerId: runner.id,
    ok: checks.every((entry) => entry.ok),
    checks,
    checkedAt: new Date().toISOString(),
  };
  recordPreflight(sessionId, runner.id, result);
  return result;
}

export async function runRunner(
  runnerId: string,
  confirmPhrase: unknown,
  sessionId: string,
  store: UatStore,
): Promise<RunnerRunResult> {
  const runner = getVerificationRunner(runnerId);
  if (!runner) throw new HttpError(404, "RUNNER_NOT_FOUND", "Unknown Verification Runner action.");
  const state = preflightState(sessionId, runner.id);
  if (state === "missing") {
    throw new HttpError(400, "PREFLIGHT_REQUIRED", "Run this runner's preflight first.");
  }
  if (state === "failed") {
    throw new HttpError(409, "PREFLIGHT_FAILED", "Fix the failed preflight check and run preflight again.");
  }
  if (runner.mutates) {
    if (typeof confirmPhrase !== "string" || confirmPhrase !== runner.confirmPhrase) {
      throw new HttpError(400, "CONFIRMATION_REQUIRED", "Type the exact confirmation phrase.");
    }
  }
  const startedAt = performance.now();
  let outcome: {
    ok: boolean;
    exitCode?: number | null;
    stdout: string;
    stderr: string;
    details?: unknown;
    summary: string;
    error?: { code: string; message: string };
  };

  try {
    if (runner.id === "vr-verify-golden") {
      const result = verifyGolden();
      outcome = {
        ok: result.ok,
        exitCode: result.ok ? 0 : 1,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "All golden vectors match MANIFEST.sha256." : "Golden-vector verification failed.",
      };
    } else if (runner.id === "vr-verify-transcripts") {
      const result = verifyTranscripts();
      outcome = {
        ok: result.ok,
        exitCode: result.ok ? 0 : 1,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Transcript snapshots and fixtures verified." : "Transcript verification failed.",
      };
    } else if (runner.id === "vr-verify-route-contract") {
      const result = await verifyRouteContract();
      outcome = {
        ok: result.ok,
        exitCode: result.exitCode,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Mounted routes match committed routes-policy.json." : "Route contract verification failed.",
      };
    } else if (runner.id === "vr-verify-codegen") {
      const result = await verifyCodegen();
      outcome = {
        ok: result.ok,
        exitCode: result.exitCode,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Live PostgreSQL schema matches committed Prisma metadata." : "Schema codegen check failed.",
      };
    } else if (runner.id === "vr-verify-companion") {
      const result = verifyCompanion();
      outcome = {
        ok: result.ok,
        exitCode: result.ok ? 0 : 1,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Companion content snapshot valid; zero exam leakage." : "Companion content check failed.",
      };
    } else if (runner.id === "vr-live-shadow-smoke") {
      const result = await verifyLiveShadow();
      outcome = {
        ok: result.ok,
        exitCode: result.exitCode,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Live-shadow release-binary matrix passed." : "Live-shadow smoke failed.",
      };
    } else if (runner.id === "vr-evolution-e2e") {
      const result = await verifyPackagedTestBinary(
        runner.id,
        "UAT_EVOLUTION_RUNNER_BIN",
        "UAT_EVOLUTION_TEST_DATABASE_URL",
        null,
        RUNNER_TIMEOUT_MS,
      );
      outcome = {
        ok: result.ok,
        exitCode: result.exitCode,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Evolution v2 integration suite passed." : "Evolution v2 suite failed or skipped.",
      };
    } else if (runner.id === "vr-bench-smoke") {
      const result = await verifyBenchSmoke();
      outcome = {
        ok: result.ok,
        exitCode: result.exitCode,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Bounded pg-bench Sandbox smoke completed." : "pg-bench smoke failed.",
      };
    } else if (runner.id === "vr-ledger-shard-repair") {
      const result = await verifyPackagedTestBinary(
        runner.id,
        "UAT_LEDGER_REPAIR_RUNNER_BIN",
        "UAT_LEDGER_REPAIR_TEST_DATABASE_URL",
        "repair_recomputes_parity_drift_with_cas_history_and_approval_gate",
        RUNNER_TIMEOUT_MS,
      );
      outcome = {
        ok: result.ok,
        exitCode: result.exitCode,
        stdout: result.stdout,
        stderr: result.stderr,
        details: result.details,
        summary: result.ok ? "Ledger shard repair integration test passed." : "Ledger shard repair test failed or skipped.",
      };
    } else {
      throw new HttpError(404, "RUNNER_NOT_FOUND", "Unknown Verification Runner action.");
    }
  } catch (error) {
    if (error instanceof HttpError) throw error;
    outcome = {
      ok: false,
      exitCode: null,
      stdout: "",
      stderr: error instanceof Error ? error.message : String(error),
      summary: `${runner.id} failed before execution.`,
      error: { code: "RUNNER_FAILED", message: "Runner execution failed." },
    };
  }

  const durationMs = Math.max(0, Math.round(performance.now() - startedAt));
  const stdout = clean(outcome.stdout);
  const stderr = clean(outcome.stderr);
  const output = {
    summary: outcome.summary,
    stdout,
    stderr,
    details: outcome.details ?? null,
  };
  const runId = store.getActiveV3Run(sessionId)?.id ?? null;
  const log = store.recordV3Runner(sessionId, runId, {
    runnerId: runner.id,
    ok: outcome.ok,
    summary: outcome.summary,
    output,
    durationMs,
  });
  return {
    runnerId: runner.id,
    ok: outcome.ok,
    exitCode: outcome.exitCode ?? null,
    durationMs,
    output,
    error: outcome.error ?? (outcome.ok ? undefined : { code: "RUNNER_FAILED", message: outcome.summary }),
    logId: log.id,
  };
}

export function listRunners(): VerificationRunnerMeta[] {
  return VERIFICATION_RUNNERS.map((runner) => ({
    ...runner,
    prerequisites: [...runner.prerequisites],
    stepIds: [...runner.stepIds],
    requiredEnv: [...runner.requiredEnv],
  }));
}
