// Allowlisted server-side CLI runner for Data Lab seeders and reference sync.
// Secrets stay in the child environment or systemd credential files; never argv, output or SQLite.
import fs from "node:fs";
import path from "node:path";
import { readSecret } from "../credentials.ts";
import { HttpError } from "../http.ts";
import { redactString } from "../redact.ts";
import { LIVE_RO_DB_URL_SECRET, SANDBOX_DB_URL_SECRET } from "./sql-actions.ts";

const SAFE_SYNC_TABLES = [
  "currencies",
  "config_definitions",
  "worker_controls",
  "feature_flags",
  "retry_policies",
  "sla_policies",
  "case_types",
  "aml_policies",
  "jurisdictions",
  "business_calendar",
  "regulator_profiles",
  "gateways",
] as const;

const FORBIDDEN_SYNC_TABLES = new Set([
  "users",
  "merchants",
  "wallets",
  "gl_accounts",
  "journal_entries",
  "journal_lines",
  "payment_attempts",
  "payment_attempt_details",
  "payment_links",
  "api_tokens",
  "refresh_token_families",
  "credential_sets",
  "audit_logs",
  "pii_access_logs",
]);

export const CLI_ACTION_IDS = [
  "dl-cli-db-seed",
  "dl-cli-seed-sandbox-providers",
  "dl-cli-seed-case-showcase",
  "dl-cli-seed-synthetic-compact",
  "dl-cli-pgctl-sandbox-sync",
] as const;

export function isCliAction(actionId: string): boolean {
  return (CLI_ACTION_IDS as readonly string[]).includes(actionId);
}

export interface CliPreview {
  binary: string;
  args: string[];
  envKeys: string[];
  cwd: string;
  note?: string;
}

export interface CliRunOutput {
  binary: string;
  args: string[];
  exitCode: number;
  ok: boolean;
  stdout: string;
  stderr: string;
  durationMs: number;
}

function coreBinary(): string {
  const explicit = process.env.UAT_CORE_BIN?.trim();
  if (explicit && explicit.length > 0) {
    if (isExecutable(explicit)) return explicit;
    if (fs.existsSync("/opt/pg/current/bin/core-rs")) return "/opt/pg/current/bin/core-rs";
    return explicit;
  }
  return "/opt/pg/current/bin/core-rs";
}

function pgctlBinary(): string {
  const explicit = process.env.UAT_PGCTL_BIN?.trim();
  if (explicit && explicit.length > 0) return explicit;
  return path.resolve(import.meta.dir, "../../../backend-rs/target/release/pgctl");
}

function isExecutable(file: string): boolean {
  try {
    const stat = fs.statSync(file);
    if (!stat.isFile()) return false;
    fs.accessSync(file, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function databaseNameFromUrl(url: string, fallback: string): string {
  try {
    const pathname = new URL(url).pathname.replace(/^\/+/, "");
    return decodeURIComponent(pathname) || fallback;
  } catch {
    return fallback;
  }
}

function cleanText(value: string): string {
  return redactString(value)
    .replace(/postgres(?:ql)?:\/\/\S+/gi, "<redacted-db-url>")
    .replace(/\b(?:Bearer\s+\S+|eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+)\b/gi, "<redacted>")
    .slice(0, 12_000);
}

function credentialValue(name: string): string | null {
  return readSecret(name);
}

function buildChildEnv(options: {
  sandboxUrl: string;
  liveReadonlyUrl?: string;
}): Record<string, string> {
  const env: Record<string, string> = {
    PATH: process.env.PATH ?? "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
    NODE_ENV: process.env.NODE_ENV ?? "development",
    DEPLOYMENT_ENV: process.env.UAT_RUNNER_DEPLOYMENT_ENV ?? process.env.NODE_ENV ?? "development",
    ...(process.env.UAT_RUNNER_DEPLOYMENT_NAME?.trim()
      ? { DEPLOYMENT_NAME: process.env.UAT_RUNNER_DEPLOYMENT_NAME.trim() }
      : {}),
    EXECUTION_PLANE: "SANDBOX",
    DATABASE_URL: options.sandboxUrl,
    LEADER_ELECTION_DATABASE_URL: options.sandboxUrl,
    PGBOUNCER_ENABLED: "false",
    MTLS_REQUIRED: "false",
    SANDBOX_DB_NAME:
      process.env.UAT_RUNNER_SANDBOX_DB_NAME ??
      databaseNameFromUrl(options.sandboxUrl, "payment_gateway_sandbox"),
    TESTING_SERVER: process.env.UAT_RUNNER_TESTING_SERVER ?? "false",
    ALLOW_FAKE_RAILS_HOSTS: "true",
    ALLOW_PRIVATE_OUTBOUND_HOSTS: "true",
    FAKE_RAILS_ENABLED: "true",
    FAKE_RAILS_PUBLIC_BASE_URL:
      process.env.UAT_FAKE_RAILS_PORTAL_URL?.trim() || "https://127.0.0.1:8447",
    FAKE_RAILS_ALLOWED_HOSTS:
      process.env.UAT_RUNNER_FAKE_RAILS_ALLOWED_HOSTS?.trim() ||
      "fakerails.internal,127.0.0.1,localhost",
    FAKE_RAILS_CONTROL_URL:
      process.env.UAT_RUNNER_FAKE_RAILS_CONTROL_URL?.trim() || "http://127.0.0.1:4104",
    OBJECT_STORAGE_ACTIVE_KEK_VERSION: "1",
    OBJECT_STORAGE_SANDBOX_ACTIVE_KEK_VERSION: "1",
  };

  if (process.env.UAT_RUNNER_OBJECT_STORAGE_URL?.trim()) {
    env.OBJECT_STORAGE_DAEMON_URL = process.env.UAT_RUNNER_OBJECT_STORAGE_URL.trim();
  }
  const credentialsDir = process.env.CREDENTIALS_DIRECTORY?.trim();
  if (credentialsDir) {
    env.FAKE_RAILS_CA_CERT_PATH = `${credentialsDir}/tls-ca`;
    env.FAKE_RAILS_CONTROL_CA_PATH = `${credentialsDir}/tls-ca`;
    env.OBJECT_STORAGE_TLS_CA_PATH = `${credentialsDir}/tls-ca`;
    env.OBJECT_STORAGE_TLS_CLIENT_CERT_PATH = `${credentialsDir}/obj-client-cert`;
    env.OBJECT_STORAGE_TLS_CLIENT_KEY_PATH = `${credentialsDir}/obj-client-key`;
    env.OBJECT_STORAGE_SANDBOX_KEK_KEYRING_PATH = `${credentialsDir}/object_storage_sandbox_kek_keyring`;
    env.OBJECT_STORAGE_KEK_KEYRING_PATH = `${credentialsDir}/object_storage_sandbox_kek_keyring`;
  }

  const passThrough = [
    "KMS_MASTER_KEY",
    "KMS_KEYS_JSON",
    "KMS_MASTER_KEY_ID",
    "VAULT_V2_WRITE_ENABLED",
    "VAULT_V2_BOUND_AAD_ENABLED",
    "FAKE_RAILS_CONTROL_TOKEN",
    "FAKE_RAILS_SEEDER_TOKEN",
    "TESTING_SERVER_ATTESTATION",
    "TESTING_SERVER_ATTESTATION_PUBKEY",
    "TESTING_SERVER_ATTESTATION_PUBKEYS",
    "TESTING_SERVER_ATTESTATION_KEY_IDS",
  ];
  for (const key of passThrough) {
    const value = credentialValue(key);
    if (value !== null) env[key] = value;
  }
  const fingerprint = process.env.UAT_RUNNER_CONFIG_FINGERPRINT?.trim();
  if (fingerprint) env.TESTING_SERVER_CONFIG_FINGERPRINT = fingerprint;
  if (options.liveReadonlyUrl) {
    env.LIVE_DATABASE_URL = options.liveReadonlyUrl;
    env.SANDBOX_DATABASE_URL = options.sandboxUrl;
  }
  return env;
}

function validateSyncTables(raw: string | undefined): string[] {
  const value = (raw ?? "").trim() || "currencies,business_calendar";
  const tables = value
    .split(",")
    .map((entry) => entry.trim())
    .filter((entry) => entry.length > 0);
  if (tables.length === 0) {
    throw new HttpError(400, "INVALID_PARAMS", "tables must name at least one safe reference table.");
  }
  for (const table of tables) {
    if (FORBIDDEN_SYNC_TABLES.has(table)) {
      throw new HttpError(
        400,
        "INVALID_PARAMS",
        `Refusing protected/PII/ledger table '${table}' in sandbox sync.`,
      );
    }
    if (!(SAFE_SYNC_TABLES as readonly string[]).includes(table)) {
      throw new HttpError(
        400,
        "INVALID_PARAMS",
        `Unknown or non-allowlisted sync table '${table}'.`,
      );
    }
  }
  return [...new Set(tables)];
}

function validateToken(value: string, field: string): string {
  const trimmed = value.trim();
  if (!/^[A-Za-z0-9_.-]{1,64}$/.test(trimmed)) {
    throw new HttpError(400, "INVALID_PARAMS", `${field} must match [A-Za-z0-9_.-]{1,64}.`);
  }
  return trimmed;
}

function validateYearsSpan(value: string | undefined): string {
  const raw = (value ?? "").trim() || "1";
  const parsed = Number(raw);
  if (!Number.isFinite(parsed) || parsed <= 0 || parsed > 10) {
    throw new HttpError(400, "INVALID_PARAMS", "yearsSpan must be a number greater than 0 and at most 10.");
  }
  return raw;
}

function buildInvocation(
  actionId: string,
  params: Record<string, string>,
): { binary: string; args: string[]; cwd: string; envKeys: string[] } {
  if (actionId === "dl-cli-db-seed") {
    return {
      binary: coreBinary(),
      args: ["seed", "base"],
      cwd: "/opt/pg/current",
      envKeys: ["DATABASE_URL", "EXECUTION_PLANE"],
    };
  }
  if (actionId === "dl-cli-seed-sandbox-providers") {
    return {
      binary: coreBinary(),
      args: ["seed", "sandbox-providers"],
      cwd: "/opt/pg/current",
      envKeys: [
        "DATABASE_URL",
        "EXECUTION_PLANE",
        "KMS_MASTER_KEY",
        "FAKE_RAILS_CONTROL_URL",
        "FAKE_RAILS_CONTROL_TOKEN",
      ],
    };
  }
  if (actionId === "dl-cli-seed-case-showcase") {
    return {
      binary: coreBinary(),
      args: ["cases", "backfill"],
      cwd: "/opt/pg/current",
      envKeys: ["DATABASE_URL", "EXECUTION_PLANE"],
    };
  }
  if (actionId === "dl-cli-seed-synthetic-compact") {
    const seedKey = validateToken(params.seedKey ?? "uat-lab-compact", "seedKey");
    const namespace = validateToken(params.namespace ?? "uatlab", "namespace");
    const yearsSpan = validateYearsSpan(params.yearsSpan);
    return {
      binary: coreBinary(),
      args: [
        "seed",
        "synthetic",
        "--profile",
        "compact",
        "--seed-key",
        seedKey,
        "--namespace",
        namespace,
        "--years-span",
        yearsSpan,
      ],
      cwd: "/opt/pg/current",
      envKeys: [
        "DATABASE_URL",
        "EXECUTION_PLANE",
        "TESTING_SERVER",
        "KMS_MASTER_KEY",
        "FAKE_RAILS_SEEDER_TOKEN",
        "OBJECT_STORAGE_DAEMON_URL",
      ],
    };
  }
  if (actionId === "dl-cli-pgctl-sandbox-sync") {
    const tables = validateSyncTables(params.tables);
    return {
      binary: pgctlBinary(),
      args: ["sandbox", "sync", "--execute", "--tables", tables.join(",")],
      cwd: "/opt/pg/current",
      envKeys: ["LIVE_DATABASE_URL", "SANDBOX_DATABASE_URL"],
    };
  }
  throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown CLI Data Lab action.");
}

export function previewCliAction(
  actionId: string,
  params: Record<string, string>,
): CliPreview {
  const invocation = buildInvocation(actionId, params);
  return {
    binary: path.basename(invocation.binary),
    args: invocation.args,
    envKeys: invocation.envKeys,
    cwd: invocation.cwd,
    note:
      actionId === "dl-cli-seed-sandbox-providers"
        ? "The provider bootstrap is idempotent and talks only to the Sandbox database and Sandbox Fake Rails."
        : actionId === "dl-cli-pgctl-sandbox-sync"
          ? "The Live connection is a read-only role; only the listed safe reference tables are merged into Sandbox."
          : undefined,
  };
}

export interface CliPreflightResult {
  ok: boolean;
  detail: string;
  binary?: string;
}

export function preflightCliAction(
  actionId: string,
  params: Record<string, string>,
): CliPreflightResult {
  let invocation: ReturnType<typeof buildInvocation>;
  try {
    invocation = buildInvocation(actionId, params);
  } catch (error) {
    return {
      ok: false,
      detail: error instanceof HttpError ? error.message : "Invalid action parameters.",
    };
  }
  if (!isExecutable(invocation.binary)) {
    return {
      ok: false,
      detail: `Server runner binary is not present or not executable at ${path.basename(invocation.binary)}.`,
    };
  }
  if (readSecret(SANDBOX_DB_URL_SECRET) === null) {
    return { ok: false, detail: `Missing server credential ${SANDBOX_DB_URL_SECRET}.` };
  }
  if (actionId === "dl-cli-seed-sandbox-providers") {
    const missing = ["KMS_MASTER_KEY", "FAKE_RAILS_CONTROL_TOKEN"].filter(
      (key) => readSecret(key) === null,
    );
    if (missing.length > 0) {
      return {
        ok: false,
        detail: `Missing server credential(s) for Sandbox provider seeding: ${missing.join(", ")}.`,
      };
    }
  }
  if (actionId === "dl-cli-seed-synthetic-compact") {
    const missing = [
      "KMS_MASTER_KEY",
      "FAKE_RAILS_SEEDER_TOKEN",
      "TESTING_SERVER_ATTESTATION",
      "TESTING_SERVER_ATTESTATION_PUBKEY",
    ].filter((key) => readSecret(key) === null);
    if (missing.length > 0) {
      return {
        ok: false,
        detail: `Missing server credential(s) for synthetic seeding: ${missing.join(", ")}.`,
      };
    }
    if ((process.env.UAT_RUNNER_TESTING_SERVER ?? "false") !== "true") {
      return {
        ok: false,
        detail: "The synthetic seeder requires an attested non-production testing server (UAT_RUNNER_TESTING_SERVER=true).",
      };
    }
  }
  if (actionId === "dl-cli-pgctl-sandbox-sync" && readSecret(LIVE_RO_DB_URL_SECRET) === null) {
    return { ok: false, detail: `Missing server credential ${LIVE_RO_DB_URL_SECRET}.` };
  }
  return { ok: true, detail: `Allowlisted binary ${path.basename(invocation.binary)} and credentials are present.`, binary: path.basename(invocation.binary) };
}

export async function runCliAction(
  actionId: string,
  params: Record<string, string>,
): Promise<CliRunOutput> {
  const invocation = buildInvocation(actionId, params);
  if (!isExecutable(invocation.binary)) {
    throw new HttpError(
      409,
      "RUNNER_BINARY_MISSING",
      `Server runner binary ${path.basename(invocation.binary)} is not executable.`,
    );
  }
  const sandboxUrl = readSecret(SANDBOX_DB_URL_SECRET);
  if (sandboxUrl === null) {
    throw new HttpError(409, "DATABASE_CREDENTIAL_MISSING", `Missing server credential ${SANDBOX_DB_URL_SECRET}.`);
  }
  const liveReadonlyUrl =
    actionId === "dl-cli-pgctl-sandbox-sync" ? readSecret(LIVE_RO_DB_URL_SECRET) : null;
  if (actionId === "dl-cli-pgctl-sandbox-sync" && liveReadonlyUrl === null) {
    throw new HttpError(409, "DATABASE_CREDENTIAL_MISSING", `Missing server credential ${LIVE_RO_DB_URL_SECRET}.`);
  }
  const env = buildChildEnv({
    sandboxUrl,
    liveReadonlyUrl: liveReadonlyUrl ?? undefined,
  });
  const timeoutMs = actionId === "dl-cli-seed-synthetic-compact" ? 15 * 60 * 1000 : 2 * 60 * 1000;
  const started = performance.now();
  let proc: ReturnType<typeof Bun.spawn>;
  try {
    proc = Bun.spawn([invocation.binary, ...invocation.args], {
      env,
      cwd: fs.existsSync(invocation.cwd) ? invocation.cwd : undefined,
      stdout: "pipe",
      stderr: "pipe",
      stdin: "ignore",
    });
  } catch (error) {
    throw new HttpError(
      502,
      "RUNNER_SPAWN_FAILED",
      cleanText(error instanceof Error ? error.message : String(error)),
    );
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
    const [stdoutText, stderrText, exitCode] = await Promise.all([
      new Response(proc.stdout as ReadableStream<Uint8Array>).text(),
      new Response(proc.stderr as ReadableStream<Uint8Array>).text(),
      proc.exited,
    ]);
    const durationMs = Math.max(0, Math.round(performance.now() - started));
    const stdout = timedOut
      ? `${cleanText(stdoutText)}\n[runner timed out after ${timeoutMs} ms]`.trim()
      : cleanText(stdoutText);
    const stderr = cleanText(stderrText);
    const code = timedOut ? 124 : Number(exitCode);
    return {
      binary: path.basename(invocation.binary),
      args: invocation.args,
      exitCode: code,
      ok: !timedOut && code === 0,
      stdout,
      stderr,
      durationMs,
    };
  } finally {
    clearTimeout(timer);
  }
}

export function cliCleanupHint(actionId: string): string {
  if (actionId === "dl-cli-pgctl-sandbox-sync") {
    return "Sync upserts the selected reference rows into Sandbox and records an audit row plus revision bump.";
  }
  return "Seeder finished; idempotent reference/setup state remains on Sandbox only.";
}
