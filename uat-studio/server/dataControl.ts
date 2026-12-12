import { SQL } from "bun";
import path from "node:path";
import { DATA_ACTION_BY_ID, DATA_LAB_ACTIONS } from "../catalog/index.ts";
import type { DataLabAction } from "../catalog/types.ts";
import {
  REPO_ROOT,
  type ActionLogRecord,
  type StackUrls,
  type UatRun,
  type UatStore,
} from "./db.ts";

const MAX_OUTPUT_BYTES = 32 * 1024;
const CLI_TIMEOUT_MS = 120_000;
const HTTP_TIMEOUT_MS = 15_000;

export const FORBIDDEN_APPEND_ONLY_TABLES = [
  "journal_entries",
  "journal_lines",
  "audit_log",
  "audit_chain_anchors",
  "operator_case_events",
  "gl_shard_repairs",
  "storage_objects",
  "storage_object_locks",
  "storage_object_access_logs",
  "report_execution_audit",
  "merchant_report_execution_audit",
] as const;

export interface ExecuteDataActionInput {
  actionId: string;
  dryRun: boolean;
  confirmPhrase?: string;
  params?: Record<string, string>;
  repoRoot?: string;
}

export interface DataActionPreview {
  targetPlane: DataLabAction["targetPlane"];
  riskLevel: DataLabAction["riskLevel"];
  appendOnlyNote: string;
  commands: string[];
  httpRequest?: {
    method: string;
    url: string;
    headers: string[];
    body?: unknown;
  };
  sqlStatements?: string[];
}

export interface DataActionExecutionResult {
  statusCode: number;
  errorCode?: string;
  ok: boolean;
  dryRun: boolean;
  action: DataLabAction | null;
  summary: string;
  outputText: string;
  durationMs: number;
  log: ActionLogRecord | null;
  preview?: DataActionPreview;
}

function lookupDataAction(actionId: string): DataLabAction | undefined {
  const index = DATA_ACTION_BY_ID as
    | ReadonlyMap<string, DataLabAction>
    | Readonly<Record<string, DataLabAction>>;
  if (index instanceof Map) {
    return index.get(actionId);
  }
  const direct = (index as Readonly<Record<string, DataLabAction>>)[actionId];
  if (direct) return direct;
  return DATA_LAB_ACTIONS.find((a) => a.id === actionId);
}

function truncateOutput(text: string): string {
  const buf = Buffer.from(text, "utf8");
  if (buf.byteLength <= MAX_OUTPUT_BYTES) return text;
  const sliced = buf.subarray(0, MAX_OUTPUT_BYTES).toString("utf8");
  return `${sliced}\n\n... [output truncated at ${MAX_OUTPUT_BYTES} bytes]`;
}

function sanitizeParam(value: string | undefined, fallback = ""): string {
  return typeof value === "string" ? value.trim() : fallback;
}

function stripBearerPrefix(token: string): string {
  return token.replace(/^Bearer\s+/i, "").trim();
}

function joinUrl(base: string, pathname: string): string {
  return `${base.replace(/\/+$/, "")}${pathname}`;
}

function isSafeTokenParam(value: string): boolean {
  return /^[a-zA-Z0-9._-]{1,64}$/.test(value);
}

function isSafeUuid(value: string): boolean {
  return /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/.test(value);
}

// ── 1. Allowlisted CLI Seeder & Verification Gate Commands ──────────────────

interface CliRecipe {
  idAliases: string[];
  matchSubstrings: string[];
  cmd: string[];
  cwdRelative: string;
  description: string;
  defaultEnv?: Record<string, string>;
  allowSyntheticEnv?: boolean;
  /** Appends `--tables` / `--execute` from the `tables` and `mode` params (pgctl sandbox sync). */
  sandboxSyncArgs?: boolean;
}

const ALLOWLISTED_CLI_RECIPES: CliRecipe[] = [
  {
    idAliases: ["cli-db-seed", "cli-seed-core", "seed-core-base"],
    matchSubstrings: ["prisma/seed.ts", "db-seed", "seed base"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "seed", "base"],
    cwdRelative: "backend-rs",
    description: "Run core-rs canonical base seed (GL accounts, blueprints, guides, platform defaults)",
  },
  {
    idAliases: ["cli-create-admin", "seed-create-admin"],
    matchSubstrings: ["create-admin.ts", "create-admin", "admin create"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "admin", "create"],
    cwdRelative: "backend-rs",
    description: "Bootstrap initial Super Admin user in core-rs",
  },
  {
    idAliases: ["cli-dev-users", "cli-create-dev-users", "seed-dev-users"],
    matchSubstrings: ["create-dev-users.ts", "create-dev-users", "admin dev-users"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "admin", "dev-users"],
    cwdRelative: "backend-rs",
    description: "Seed development admin & merchant persona accounts",
  },
  {
    idAliases: ["cli-seed-fake-rails", "seed-fake-rails"],
    matchSubstrings: ["seedFakeRails.ts", "seed-fake-rails", "seed fake-rails"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "seed", "fake-rails"],
    cwdRelative: "backend-rs",
    description: "Seed Fake Payment Rails gateways, routes, and credentials in core-rs",
  },
  {
    idAliases: [
      "cli-seed-synthetic-compact",
      "cli-seed-synthetic-history",
      "cli-synthetic-seeder",
      "seed-synthetic-history",
    ],
    matchSubstrings: ["syntheticSeeder/index.ts", "seed-synthetic-history", "seed synthetic"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "seed", "synthetic"],
    cwdRelative: "backend-rs",
    description: "Run deterministic synthetic history seeder (default SYNTHETIC_SEED_PROFILE=COMPACT)",
    defaultEnv: { SYNTHETIC_SEED_PROFILE: "COMPACT" },
    allowSyntheticEnv: true,
  },
  {
    idAliases: ["cli-seed-case-showcase", "cli-seed-operator-showcase", "seed-operator-case-showcase"],
    matchSubstrings: ["cases backfill", "backfill-operator-cases", "seed-operator-case-showcase"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "cases", "backfill"],
    cwdRelative: "backend-rs",
    description: "Backfill and verify operator case timelines in core-rs",
  },
  {
    idAliases: ["cli-backfill-operator-cases", "backfill-operator-cases"],
    matchSubstrings: ["backfillOperatorCases.ts", "backfill-operator-cases"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "cases", "backfill"],
    cwdRelative: "backend-rs",
    description: "Backfill operator cases from historical payment attempts",
  },
  {
    idAliases: ["cli-bootstrap-communication", "bootstrap-communication"],
    matchSubstrings: ["bootstrapCommunication.ts", "communication:bootstrap", "comms bootstrap"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "comms", "bootstrap"],
    cwdRelative: "backend-rs",
    description: "Bootstrap notification templates and communication channels",
  },
  {
    idAliases: ["cli-generate-mtls-certs", "generate-mtls-certs"],
    matchSubstrings: ["generate-mtls-certs.ts", "generate-mtls-certs", "pki dev"],
    cmd: ["cargo", "run", "-p", "pgctl", "--", "pki", "dev"],
    cwdRelative: "backend-rs",
    description: "Generate local development mTLS certificates via pgctl",
  },
  {
    idAliases: ["cli-prisma-migrate-deploy", "prisma-migrate-deploy"],
    matchSubstrings: ["prisma migrate deploy", "migrate deploy"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "migrate", "deploy"],
    cwdRelative: "backend-rs",
    description: "Apply pending PostgreSQL migrations via core-rs",
  },
  // Verification & invariant gates
  {
    idAliases: ["cli-live-shadow-smoke", "gate-live-shadow-smoke"],
    matchSubstrings: ["tools/live/run.ts"],
    cmd: ["bun", "backend-rs/tools/live/run.ts"],
    cwdRelative: ".",
    description: "Run the Rust live-shadow smoke runner against release binaries",
  },
  {
    idAliases: ["cli-evolution-e2e", "gate-evolution-e2e"],
    matchSubstrings: ["--test evolution_e2e"],
    cmd: ["cargo", "test", "-p", "core-rs", "--test", "evolution_e2e"],
    cwdRelative: "backend-rs",
    description: "Run the DB-gated core-rs Evolution v2 end-to-end suite",
  },
  {
    idAliases: ["cli-pgctl-sandbox-sync", "pgctl-sandbox-sync"],
    matchSubstrings: ["pgctl -- sandbox sync"],
    cmd: ["cargo", "run", "-p", "pgctl", "--", "sandbox", "sync"],
    cwdRelative: "backend-rs",
    description: "Plan or execute the LIVE → SANDBOX reference-data sync via pgctl",
    sandboxSyncArgs: true,
  },
  {
    idAliases: ["cli-verify-transcripts", "gate-verify-transcripts"],
    matchSubstrings: ["report_transcripts", "MANIFEST.sha256"],
    cmd: ["cargo", "test", "-p", "core-rs", "--test", "report_transcripts"],
    cwdRelative: "backend-rs",
    description: "Verify frozen report-engine transcript byte-for-byte fixtures in Rust",
  },
  {
    idAliases: ["gate-project-design", "verify-project-design"],
    matchSubstrings: ["scripts/project-design/build.ts --check"],
    cmd: ["bun", "scripts/project-design/build.ts", "--check"],
    cwdRelative: ".",
    description: "Verify generated project-design documentation is up to date",
  },
  {
    idAliases: ["cli-verify-codegen", "gate-rust-codegen", "verify-rust-codegen"],
    matchSubstrings: ["schema codegen --check", "codegen"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "schema", "codegen", "--check"],
    cwdRelative: "backend-rs",
    description: "Verify pg-types metadata matches live PostgreSQL catalog",
  },
  {
    idAliases: [
      "cli-verify-route-inventory",
      "gate-rust-route-inventory",
      "verify-rust-route-inventory",
      "gate-route-inventory",
    ],
    matchSubstrings: ["routes check", "route-inventory"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "routes", "check"],
    cwdRelative: "backend-rs",
    description: "Verify core-rs mounted route policy coverage",
  },
  {
    idAliases: ["cli-verify-golden", "gate-rust-golden", "verify-rust-golden", "gate-golden"],
    matchSubstrings: ["MANIFEST.sha256", "golden/check.ts"],
    cmd: ["sha256sum", "-c", "tests/golden-vectors/MANIFEST.sha256"],
    cwdRelative: "backend-rs",
    description: "Verify frozen golden vector, transcript and seed snapshot SHA-256 manifest",
  },
  {
    idAliases: ["gate-ui-audit", "verify-ui-audit"],
    matchSubstrings: ["ui:audit", "ui-full-sweep-audit.ts"],
    cmd: ["bun", "run", "ui:audit"],
    cwdRelative: ".",
    description: "Run @pg/ui design system audit across all frontend portals",
  },
  {
    idAliases: ["gate-ui-icons", "verify-ui-icons"],
    matchSubstrings: ["ui:icons:check"],
    cmd: ["bun", "run", "ui:icons:check"],
    cwdRelative: ".",
    description: "Verify frontend icon registry completeness",
  },
  {
    idAliases: ["gate-sql-only-objects", "verify-sql-only-objects"],
    matchSubstrings: ["check-sql-objects", "schema:sql-only-check"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "schema", "check-sql-objects", "--strict"],
    cwdRelative: "backend-rs",
    description: "Verify PostgreSQL SQL-only objects allowlist integrity",
  },
  {
    idAliases: ["gate-legacy-evidence", "verify-legacy-evidence"],
    matchSubstrings: ["legacy-evidence", "legacy-evidence:check"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "audit", "legacy-evidence"],
    cwdRelative: "backend-rs",
    description: "Verify legacy evidence vault migration check",
  },
  {
    idAliases: ["gate-currency-mismatch", "verify-currency-mismatch"],
    matchSubstrings: ["currency-mismatch", "currency:mismatch-report"],
    cmd: ["cargo", "run", "-p", "core-rs", "--", "audit", "currency-mismatch"],
    cwdRelative: "backend-rs",
    description: "Run currency mismatch audit across ledger and wallets",
  },
  {
    idAliases: ["cli-verify-companion", "gate-companion-content", "verify-companion-content"],
    matchSubstrings: ["content:check"],
    cmd: ["bun", "run", "content:check"],
    cwdRelative: "companion-app",
    description: "Verify companion-app canonical guide/academy snapshot freshness",
  },
  {
    idAliases: ["gate-rust-clippy-test", "gate-rust-tests", "verify-rust-workspace"],
    matchSubstrings: ["cargo test --workspace", "cargo clippy"],
    cmd: ["cargo", "test", "--workspace"],
    cwdRelative: "backend-rs",
    description: "Run backend-rs Rust workspace unit test suite",
  },
  {
    idAliases: ["gate-codespaces-smoke", "verify-codespaces-smoke"],
    matchSubstrings: ["codespaces-smoke.ts", "codespaces-start.sh smoke"],
    cmd: ["bash", "scripts/codespaces-start.sh", "smoke"],
    cwdRelative: ".",
    description: "Run live stack smoke verification script",
  },
  {
    idAliases: ["pg-reset-full-sandbox-db"],
    matchSubstrings: ["prepare-databases.sh"],
    cmd: ["bash", "./scripts/prepare-databases.sh"],
    cwdRelative: ".",
    description: "Prepare PostgreSQL 18 databases (live, test, sandbox) and apply migrations",
  },
];

function resolveCliRecipe(action: DataLabAction): CliRecipe | null {
  for (const recipe of ALLOWLISTED_CLI_RECIPES) {
    if (recipe.idAliases.includes(action.id)) return recipe;
  }
  const haystack = `${action.id} ${action.previewCommands.join(" ")}`;
  for (const recipe of ALLOWLISTED_CLI_RECIPES) {
    if (recipe.matchSubstrings.some((sub) => haystack.includes(sub))) {
      return recipe;
    }
  }
  return null;
}

const SAFE_TABLE_LIST = /^[a-z_][a-z0-9_]{0,62}(,[a-z_][a-z0-9_]{0,62}){0,63}$/;

export function buildCliArgv(recipe: CliRecipe, params: Record<string, string>): string[] {
  const argv = [...recipe.cmd];
  if (recipe.sandboxSyncArgs) {
    const tables = sanitizeParam(params.tables).replace(/\s+/g, "");
    if (tables && SAFE_TABLE_LIST.test(tables)) {
      argv.push("--tables", tables);
    }
    if (sanitizeParam(params.mode) === "execute") {
      argv.push("--execute");
    }
  }
  return argv;
}

function buildCliExtraEnv(recipe: CliRecipe, params: Record<string, string>): Record<string, string> {
  const extra: Record<string, string> = { ...(recipe.defaultEnv ?? {}) };
  if (recipe.allowSyntheticEnv) {
    const profile = sanitizeParam(params.profile);
    if (profile && isSafeTokenParam(profile)) {
      extra.SYNTHETIC_SEED_PROFILE = profile.toUpperCase();
    }
    const seedKey = sanitizeParam(params.seedKey || params.seed);
    if (seedKey && isSafeTokenParam(seedKey)) {
      extra.SYNTHETIC_SEED_KEY = seedKey;
    }
  }
  const dbUrl = sanitizeParam(params.databaseUrl);
  if (dbUrl) {
    extra.DATABASE_URL = dbUrl;
  }
  return extra;
}

async function runAllowlistedCli(
  recipe: CliRecipe,
  params: Record<string, string>,
  repoRoot: string,
): Promise<{ ok: boolean; exitCode: number | null; summary: string; outputText: string }> {
  const argv = buildCliArgv(recipe, params);
  const cwd = path.resolve(repoRoot, recipe.cwdRelative);

  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (typeof v === "string") env[k] = v;
  }
  const extraEnv = buildCliExtraEnv(recipe, params);
  Object.assign(env, extraEnv);

  const envPrefix = Object.entries(extraEnv)
    .filter(([k]) => k !== "DATABASE_URL")
    .map(([k, v]) => `${k}=${v}`)
    .join(" ");
  const cmdDisplay = envPrefix ? `${envPrefix} ${argv.join(" ")}` : argv.join(" ");

  let timedOut = false;
  const proc = Bun.spawn(argv, {
    cwd,
    env,
    stdout: "pipe",
    stderr: "pipe",
  });

  const timer = setTimeout(() => {
    timedOut = true;
    try {
      proc.kill("SIGTERM");
    } catch {
      // ignore
    }
  }, CLI_TIMEOUT_MS);

  try {
    const [stdoutText, stderrText, exitCode] = await Promise.all([
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
      proc.exited,
    ]);

    const combined = [
      `$ (cd ${recipe.cwdRelative} && ${cmdDisplay})`,
      stdoutText.trim() ? `\n--- STDOUT ---\n${stdoutText.trim()}` : "",
      stderrText.trim() ? `\n--- STDERR ---\n${stderrText.trim()}` : "",
      timedOut ? `\n--- TIMEOUT ---\nProcess killed after ${CLI_TIMEOUT_MS / 1000}s.` : "",
    ]
      .filter(Boolean)
      .join("\n");

    const ok = !timedOut && exitCode === 0;
    const summary = timedOut
      ? `Command timed out after ${CLI_TIMEOUT_MS / 1000}s: ${argv.join(" ")}`
      : ok
        ? `Exited 0: ${recipe.description}`
        : `Exited with code ${exitCode}: ${argv.join(" ")}`;

    return {
      ok,
      exitCode,
      summary,
      outputText: truncateOutput(combined),
    };
  } finally {
    clearTimeout(timer);
  }
}

// ── 2. Sandbox API Request Builder & Executor ───────────────────────────────

interface BuiltHttpRequest {
  method: "GET" | "POST" | "PUT" | "DELETE";
  url: string;
  headers: Record<string, string>;
  redactedHeaders: string[];
  body?: unknown;
  requiresBearer?: boolean;
  authHint: string;
}

function buildSandboxHttpRequest(
  action: DataLabAction,
  urls: StackUrls,
  params: Record<string, string>,
): BuiltHttpRequest {
  const merchantId = sanitizeParam(params.merchantId, "demo-merchant");
  const walletId = sanitizeParam(params.walletId, "demo-wallet");
  const bearerRaw = sanitizeParam(params.bearerToken);
  const token = bearerRaw ? stripBearerPrefix(bearerRaw) : "";

  const headers: Record<string, string> = {
    "content-type": "application/json",
    accept: "application/json",
  };
  const redactedHeaders = ["content-type: application/json", "accept: application/json"];
  if (token) {
    headers.authorization = `Bearer ${token}`;
    redactedHeaders.push("authorization: Bearer ***");
  }

  const hint = `${action.id} ${action.previewCommands.join(" ")}`.toLowerCase();
  const targetMerchantPortal =
    sanitizeParam(params.portal).toLowerCase() === "merchant" ||
    hint.includes("merchant/sandbox") ||
    action.id.includes("merchant-sandbox");

  if (targetMerchantPortal) {
    if (hint.includes("seed-history") || hint.includes("history")) {
      return {
        method: "POST",
        url: joinUrl(urls.merchantApi, "/api/v1/merchant/sandbox/seed-history"),
        headers,
        redactedHeaders,
        body: { days: Number(params.days || 14) || 14 },
        requiresBearer: true,
        authHint: "Paste a Merchant Portal JWT into the bearerToken parameter.",
      };
    }
    if (hint.includes("reset")) {
      return {
        method: "POST",
        url: joinUrl(urls.merchantApi, "/api/v1/merchant/sandbox/reset"),
        headers,
        redactedHeaders,
        body: {},
        requiresBearer: true,
        authHint: "Paste a Merchant Portal JWT into the bearerToken parameter.",
      };
    }
    if (hint.includes("webhook") || hint.includes("test-ping")) {
      return {
        method: "POST",
        url: joinUrl(urls.merchantApi, "/api/v1/merchant/sandbox/webhooks/test-ping"),
        headers,
        redactedHeaders,
        body: {},
        requiresBearer: true,
        authHint: "Paste a Merchant Portal JWT into the bearerToken parameter.",
      };
    }
    if (hint.includes("overview")) {
      return {
        method: "GET",
        url: joinUrl(urls.merchantApi, "/api/v1/merchant/sandbox/overview"),
        headers,
        redactedHeaders,
        requiresBearer: true,
        authHint: "Paste a Merchant Portal JWT into the bearerToken parameter.",
      };
    }
    return {
      method: "POST",
      url: joinUrl(urls.merchantApi, "/api/v1/merchant/sandbox/seed-demo"),
      headers,
      redactedHeaders,
      body: {},
      requiresBearer: true,
      authHint: "Paste a Merchant Portal JWT into the bearerToken parameter.",
    };
  }

  // Default: Admin Sandbox API
  if (
    hint.includes("global-reset") ||
    hint.includes("global_reset") ||
    hint.includes("reset-global")
  ) {
    return {
      method: "POST",
      url: joinUrl(urls.adminApi, "/api/v1/admin/sandbox/global-reset"),
      headers,
      redactedHeaders,
      body: { confirm: true },
      requiresBearer: true,
      authHint: "Paste an Admin Portal JWT (with SANDBOX_MANAGE authority) into bearerToken.",
    };
  }
  if (hint.includes("seed-history") || hint.includes("history")) {
    return {
      method: "POST",
      url: joinUrl(
        urls.adminApi,
        `/api/v1/admin/sandbox/merchants/${encodeURIComponent(merchantId)}/seed-history`,
      ),
      headers,
      redactedHeaders,
      body: { days: Number(params.days || 14) || 14 },
      requiresBearer: true,
      authHint: "Paste an Admin Portal JWT into bearerToken and specify merchantId.",
    };
  }
  if (hint.includes("wallet") && hint.includes("balance")) {
    return {
      method: "POST",
      url: joinUrl(
        urls.adminApi,
        `/api/v1/admin/sandbox/merchants/${encodeURIComponent(merchantId)}/wallets/${encodeURIComponent(walletId)}/balance`,
      ),
      headers,
      redactedHeaders,
      body: { balance: sanitizeParam(params.balance, "10000.00") },
      requiresBearer: true,
      authHint: "Paste an Admin Portal JWT into bearerToken and specify merchantId & walletId.",
    };
  }
  if (hint.includes("reset")) {
    return {
      method: "POST",
      url: joinUrl(
        urls.adminApi,
        `/api/v1/admin/sandbox/merchants/${encodeURIComponent(merchantId)}/reset`,
      ),
      headers,
      redactedHeaders,
      body: {},
      requiresBearer: true,
      authHint: "Paste an Admin Portal JWT into bearerToken and specify merchantId.",
    };
  }
  if (hint.includes("overview")) {
    return {
      method: "GET",
      url: joinUrl(urls.adminApi, "/api/v1/admin/sandbox/overview"),
      headers,
      redactedHeaders,
      requiresBearer: true,
      authHint: "Paste an Admin Portal JWT into bearerToken.",
    };
  }

  return {
    method: "POST",
    url: joinUrl(
      urls.adminApi,
      `/api/v1/admin/sandbox/merchants/${encodeURIComponent(merchantId)}/seed`,
    ),
    headers,
    redactedHeaders,
    body: {},
    requiresBearer: true,
    authHint: "Paste an Admin Portal JWT into bearerToken and specify merchantId.",
  };
}

// ── 3. Fake Rails Request Builder ───────────────────────────────────────────

function buildFakeRailsHttpRequest(
  action: DataLabAction,
  urls: StackUrls,
  params: Record<string, string>,
): BuiltHttpRequest {
  const controlToken = sanitizeParam(
    params.fakeRailsToken || params.controlToken || process.env.FAKE_RAILS_CONTROL_TOKEN,
  );
  const seederToken = sanitizeParam(params.seederToken || process.env.FAKE_RAILS_SEEDER_TOKEN);
  const bearerRaw = sanitizeParam(params.bearerToken);
  const bearerToken = bearerRaw ? stripBearerPrefix(bearerRaw) : "";
  const useAdminProxy = sanitizeParam(params.useAdminProxy) === "true" && bearerToken.length > 0;

  const headers: Record<string, string> = {
    "content-type": "application/json",
    accept: "application/json",
  };
  const redactedHeaders = ["content-type: application/json", "accept: application/json"];

  if (useAdminProxy) {
    headers.authorization = `Bearer ${bearerToken}`;
    redactedHeaders.push("authorization: Bearer ***");
  } else {
    if (controlToken) {
      headers["x-fake-rails-control-token"] = controlToken;
      redactedHeaders.push("x-fake-rails-control-token: ***");
    }
    if (seederToken) {
      headers["x-fake-rails-seeder-token"] = seederToken;
      redactedHeaders.push("x-fake-rails-seeder-token: ***");
    }
  }

  const baseUrl = useAdminProxy
    ? joinUrl(urls.adminApi, "/api/v1/admin/sandbox/fake-rails")
    : joinUrl(urls.fakeRailsApi, "/control");

  const hint = `${action.id} ${action.previewCommands.join(" ")}`.toLowerCase();
  const preset = sanitizeParam(params.preset, "healthy");
  const railCode = sanitizeParam(params.railCode, "MDF");
  const merchantId = sanitizeParam(params.merchantId);

  if (
    hint.includes("generate-statement") ||
    (hint.includes("clearing") && hint.includes("generate"))
  ) {
    return {
      method: "POST",
      url: joinUrl(baseUrl, "/clearing/generate-statement"),
      headers,
      redactedHeaders,
      body: {
        railCode: sanitizeParam(params.railCode) || undefined,
        currency: sanitizeParam(params.currency, "LYD"),
      },
      authHint: "Set fakeRailsToken (x-fake-rails-control-token) if FAKE_RAILS_CONTROL_TOKEN is configured.",
    };
  }

  if (
    hint.includes("settle-clearing") ||
    (hint.includes("clearing") && hint.includes("settle"))
  ) {
    return {
      method: "POST",
      url: joinUrl(baseUrl, "/clearing/settle"),
      headers,
      redactedHeaders,
      body: {
        railCode: sanitizeParam(params.railCode) || undefined,
        poolId: sanitizeParam(params.poolId) || undefined,
      },
      authHint: "Set fakeRailsToken (x-fake-rails-control-token) if FAKE_RAILS_CONTROL_TOKEN is configured.",
    };
  }

  if (hint.includes("clearing") && hint.includes("mark")) {
    return {
      method: "POST",
      url: joinUrl(baseUrl, "/clearing/mark-included"),
      headers,
      redactedHeaders,
      body: {
        railCode: sanitizeParam(params.railCode) || undefined,
      },
      authHint: "Set fakeRailsToken (x-fake-rails-control-token) if FAKE_RAILS_CONTROL_TOKEN is configured.",
    };
  }

  if (hint.includes("chaos") || hint.includes("scenario")) {
    if (hint.includes("reset") || preset === "healthy" || preset === "reset") {
      return {
        method: "POST",
        url: joinUrl(baseUrl, "/scenarios/reset"),
        headers,
        redactedHeaders,
        body: {},
        authHint: "Set fakeRailsToken (x-fake-rails-control-token) if FAKE_RAILS_CONTROL_TOKEN is configured.",
      };
    }
    if (params.railCode && !hint.includes("global")) {
      return {
        method: "POST",
        url: joinUrl(
          baseUrl,
          `/scenarios/preset/${encodeURIComponent(railCode)}/${encodeURIComponent(preset)}`,
        ),
        headers,
        redactedHeaders,
        body: {},
        authHint: "Set fakeRailsToken (x-fake-rails-control-token) if FAKE_RAILS_CONTROL_TOKEN is configured.",
      };
    }
    return {
      method: "POST",
      url: joinUrl(baseUrl, `/scenarios/global/${encodeURIComponent(preset)}`),
      headers,
      redactedHeaders,
      body: {},
      authHint: "Set fakeRailsToken (x-fake-rails-control-token) if FAKE_RAILS_CONTROL_TOKEN is configured.",
    };
  }

  // Default: reset fake accounts
  return {
    method: "POST",
    url: joinUrl(baseUrl, "/accounts/reset"),
    headers,
    redactedHeaders,
    body: merchantId ? { merchantId } : {},
    authHint: "Set fakeRailsToken (x-fake-rails-control-token) if FAKE_RAILS_CONTROL_TOKEN is configured.",
  };
}

async function executeHttpAction(
  req: BuiltHttpRequest,
): Promise<{ ok: boolean; statusCode: number; summary: string; outputText: string }> {
  if (req.requiresBearer && !req.headers.authorization) {
    return {
      ok: false,
      statusCode: 200,
      summary: `Authentication token required for ${req.method} ${req.url}`,
      outputText: [
        `Target: ${req.method} ${req.url}`,
        `Status: Skipped (missing bearerToken)`,
        `Action required: ${req.authHint}`,
        `Tip: Open the portal in your browser, copy your active session JWT, and paste it into the bearerToken input.`,
      ].join("\n"),
    };
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), HTTP_TIMEOUT_MS);

  try {
    const response = await fetch(req.url, {
      method: req.method,
      headers: req.headers,
      body: req.method === "GET" ? undefined : JSON.stringify(req.body ?? {}),
      signal: controller.signal,
    });

    const rawBody = await response.text();
    let prettyBody = rawBody;
    try {
      prettyBody = JSON.stringify(JSON.parse(rawBody), null, 2);
    } catch {
      // leave raw text
    }

    const ok = response.status >= 200 && response.status < 300;
    const extraHint =
      response.status === 401 || response.status === 403
        ? `\nHint: ${req.authHint}`
        : "";

    return {
      ok,
      statusCode: 200,
      summary: `${req.method} ${req.url} -> HTTP ${response.status}`,
      outputText: truncateOutput(
        [
          `Request: ${req.method} ${req.url}`,
          `Headers: ${req.redactedHeaders.join(", ")}`,
          `Response HTTP Status: ${response.status} ${response.statusText}`,
          prettyBody ? `\n--- RESPONSE BODY ---\n${prettyBody}` : "(empty response body)",
          extraHint,
        ]
          .filter(Boolean)
          .join("\n"),
      ),
    };
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    return {
      ok: false,
      statusCode: 200,
      summary: `Network error calling ${req.method} ${req.url}`,
      outputText: [
        `Request: ${req.method} ${req.url}`,
        `Error: ${msg}`,
        `Tip: Run the Stack Health Probe to verify the target service is running and reachable.`,
      ].join("\n"),
    };
  } finally {
    clearTimeout(timer);
  }
}

// ── 4. PostgreSQL Scoped Leaf-Table Reset Plans ─────────────────────────────

interface SqlResetStatement {
  label: string;
  sql: string;
  values: unknown[];
}

interface PgResetPlan {
  scopeName: string;
  statements: SqlResetStatement[];
  isFullDatabaseScript?: boolean;
}

function assertNoAppendOnlyTables(statements: SqlResetStatement[]): void {
  for (const stmt of statements) {
    const lower = stmt.sql.toLowerCase();
    for (const forbidden of FORBIDDEN_APPEND_ONLY_TABLES) {
      if (lower.includes(forbidden)) {
        throw new Error(
          `SAFETY VIOLATION: Scoped reset attempted to touch append-only table '${forbidden}'. Aborted.`,
        );
      }
    }
  }
}

function buildPgResetPlan(
  action: DataLabAction,
  params: Record<string, string>,
): PgResetPlan {
  const merchantId = sanitizeParam(params.merchantId);
  const validMerchantUuid = merchantId && isSafeUuid(merchantId) ? merchantId : null;
  const userId = sanitizeParam(params.userId);
  const validUserUuid = userId && isSafeUuid(userId) ? userId : null;

  const id = action.id.toLowerCase();

  if (id === "pg-reset-full-sandbox-db" || id.includes("full-sandbox")) {
    return {
      scopeName: "Full Sandbox Database Reset",
      isFullDatabaseScript: true,
      statements: [
        {
          label: "Guidance: Recreate Sandbox database via prepare-databases.sh",
          sql: "-- Run: POSTGRES_HOST=<host> POSTGRES_PORT=<port> bash scripts/prepare-databases.sh",
          values: [],
        },
      ],
    };
  }

  if (id === "pg-reset-onboarding" || id.includes("onboarding") || id.includes("kyb")) {
    return {
      scopeName: "Onboarding / KYB Draft Leaf Tables",
      statements: validMerchantUuid
        ? [
            {
              label: "Delete non-approved KYB documents for merchant",
              sql: "DELETE FROM kyb_documents WHERE merchant_id = $1::uuid AND status <> 'APPROVED'",
              values: [validMerchantUuid],
            },
            {
              label: "Delete open KYB revalidation requests for merchant",
              sql: "DELETE FROM kyb_revalidation_requests WHERE merchant_id = $1::uuid AND status IN ('OPEN', 'PENDING')",
              values: [validMerchantUuid],
            },
            {
              label: "Delete beneficial owners for merchant",
              sql: "DELETE FROM beneficial_owners WHERE merchant_id = $1::uuid",
              values: [validMerchantUuid],
            },
            {
              label: "Delete pending join requests",
              sql: "DELETE FROM join_requests WHERE status = 'PENDING'",
              values: [],
            },
          ]
        : [
            {
              label: "Delete non-approved KYB documents (sandbox leaf rows)",
              sql: "DELETE FROM kyb_documents WHERE status <> 'APPROVED'",
              values: [],
            },
            {
              label: "Delete open KYB revalidation requests",
              sql: "DELETE FROM kyb_revalidation_requests WHERE status IN ('OPEN', 'PENDING')",
              values: [],
            },
            {
              label: "Delete pending join requests",
              sql: "DELETE FROM join_requests WHERE status = 'PENDING'",
              values: [],
            },
          ],
    };
  }

  if (id === "pg-reset-links-pos" || id.includes("links") || id.includes("pos")) {
    return {
      scopeName: "Payment Links & POS Terminal Leaf Tables",
      statements: validMerchantUuid
        ? [
            {
              label: "Delete POS screens for merchant applications",
              sql: "DELETE FROM pos_screens WHERE pos_id IN (SELECT pt.id FROM pos_terminals pt JOIN applications a ON a.id = pt.application_id WHERE a.merchant_id = $1::uuid)",
              values: [validMerchantUuid],
            },
            {
              label: "Delete POS terminals for merchant applications",
              sql: "DELETE FROM pos_terminals WHERE application_id IN (SELECT id FROM applications WHERE merchant_id = $1::uuid)",
              values: [validMerchantUuid],
            },
            {
              label: "Delete unused payment links for merchant applications",
              sql: "DELETE FROM payment_links WHERE confirmed_count = 0 AND active_locked_count = 0 AND application_id IN (SELECT id FROM applications WHERE merchant_id = $1::uuid)",
              values: [validMerchantUuid],
            },
          ]
        : [
            {
              label: "Delete POS screens",
              sql: "DELETE FROM pos_screens",
              values: [],
            },
            {
              label: "Delete POS terminals",
              sql: "DELETE FROM pos_terminals",
              values: [],
            },
            {
              label: "Delete unused payment links (confirmed_count = 0 AND active_locked_count = 0)",
              sql: "DELETE FROM payment_links WHERE confirmed_count = 0 AND active_locked_count = 0",
              values: [],
            },
          ],
    };
  }

  if (id === "pg-reset-webhooks-notifs" || id.includes("webhook") || id.includes("notif")) {
    return {
      scopeName: "Webhook Deliveries & Notifications Leaf Tables",
      statements: validMerchantUuid
        ? [
            {
              label: "Delete merchant webhook deliveries for merchant",
              sql: "DELETE FROM merchant_webhook_deliveries WHERE merchant_id = $1::uuid",
              values: [validMerchantUuid],
            },
            {
              label: "Delete notifications for merchant",
              sql: "DELETE FROM notifications WHERE recipient_merchant_id = $1::uuid",
              values: [validMerchantUuid],
            },
          ]
        : [
            {
              label: "Delete merchant webhook deliveries",
              sql: "DELETE FROM merchant_webhook_deliveries",
              values: [],
            },
            {
              label: "Delete notifications",
              sql: "DELETE FROM notifications",
              values: [],
            },
            {
              label: "Delete inbound webhook events",
              sql: "DELETE FROM inbound_events",
              values: [],
            },
          ],
    };
  }

  if (id === "pg-reset-jobs-inquiries" || id.includes("jobs") || id.includes("inquir")) {
    return {
      scopeName: "Background Jobs, Inquiry Schedules, Deadline Stages & Health Samples",
      statements: [
        {
          label: "Delete completed/failed/queued background jobs",
          sql: "DELETE FROM background_jobs",
          values: [],
        },
        {
          label: "Delete gateway inquiry schedules",
          sql: "DELETE FROM gateway_inquiry_schedules",
          values: [],
        },
        {
          label: "Delete deadline stages",
          sql: "DELETE FROM deadline_stages",
          values: [],
        },
        {
          label: "Delete route health probes",
          sql: "DELETE FROM route_health_probes",
          values: [],
        },
        {
          label: "Delete gateway health samples",
          sql: "DELETE FROM gateway_health_samples",
          values: [],
        },
      ],
    };
  }

  if (id === "pg-reset-academy-progress" || id.includes("academy")) {
    return {
      scopeName: "Academy Certificates Leaf Table",
      statements: validUserUuid
        ? [
            {
              label: "Delete academy certificates for user",
              sql: "DELETE FROM academy_certificates WHERE user_id = $1::uuid",
              values: [validUserUuid],
            },
          ]
        : [
            {
              label: "Delete academy certificates",
              sql: "DELETE FROM academy_certificates",
              values: [],
            },
          ],
    };
  }

  // Safe fallback for any unrecognized PG_SCOPED_RESET action ID: no-op inspection query
  return {
    scopeName: `Unmapped PG Reset Scope (${action.id})`,
    statements: [
      {
        label: "Inspect execution plane (no destructive statements mapped for this action ID)",
        sql: "SELECT plane, allow_fake_rails, updated_at FROM system_execution_plane WHERE id = 1",
        values: [],
      },
    ],
  };
}

async function executePgScopedReset(
  action: DataLabAction,
  run: UatRun,
  params: Record<string, string>,
  repoRoot: string,
): Promise<{
  ok: boolean;
  statusCode: number;
  errorCode?: string;
  summary: string;
  outputText: string;
}> {
  const plan = buildPgResetPlan(action, params);

  if (plan.isFullDatabaseScript) {
    if (sanitizeParam(params.runScript) === "true") {
      const recipe = resolveCliRecipe(action);
      if (recipe) {
        const cliResult = await runAllowlistedCli(
          recipe,
          {
            ...params,
            POSTGRES_HOST: run.urls.postgresHost,
            POSTGRES_PORT: String(run.urls.postgresPort),
          },
          repoRoot,
        );
        return {
          ok: cliResult.ok,
          statusCode: 200,
          summary: cliResult.summary,
          outputText: cliResult.outputText,
        };
      }
    }

    const guidance = [
      "Full Sandbox Database Reset requires recreating the PostgreSQL 18 sandbox database cleanly because append-only triggers protect journal_entries, audit_log, operator_case_events, storage_objects, and report_execution_audit.",
      "",
      "Recommended commands:",
      `  1. dropdb --host=${run.urls.postgresHost} --port=${run.urls.postgresPort} --username=postgres --if-exists payment_gateway_sandbox`,
      `  2. POSTGRES_HOST=${run.urls.postgresHost} POSTGRES_PORT=${run.urls.postgresPort} bash scripts/prepare-databases.sh`,
      "  3. cd backend-rs && cargo run -p core-rs -- seed base && cargo run -p core-rs -- seed fake-rails",
      "",
      "Or pass param runScript=true to invoke scripts/prepare-databases.sh directly.",
    ].join("\n");

    return {
      ok: true,
      statusCode: 200,
      summary: "Returned safe full-sandbox PostgreSQL reset commands (pass runScript=true to run prepare-databases.sh)",
      outputText: guidance,
    };
  }

  assertNoAppendOnlyTables(plan.statements);

  const databaseUrl = sanitizeParam(
    params.databaseUrl || process.env.UAT_SANDBOX_DATABASE_URL || process.env.DATABASE_URL,
  );
  if (!databaseUrl) {
    return {
      ok: false,
      statusCode: 200,
      summary: "Missing PostgreSQL connection string (databaseUrl / UAT_SANDBOX_DATABASE_URL)",
      outputText: [
        `Scope: ${plan.scopeName}`,
        "Provide `params.databaseUrl` (e.g. postgresql://gateway:gateway@127.0.0.1:5432/payment_gateway_sandbox) or export `UAT_SANDBOX_DATABASE_URL` before running a live PG scoped reset.",
        "",
        "Planned SQL statements:",
        ...plan.statements.map((s) => `  -- ${s.label}\n  ${s.sql};`),
      ].join("\n"),
    };
  }

  const sql = new SQL(databaseUrl);
  try {
    // Verify execution plane before mutating anything
    let detectedPlane = "UNKNOWN";
    try {
      const rows = (await sql.unsafe(
        "SELECT plane FROM system_execution_plane WHERE id = 1",
      )) as Array<{ plane?: string }>;
      if (rows.length > 0 && typeof rows[0]?.plane === "string") {
        detectedPlane = rows[0].plane.toUpperCase();
      }
    } catch {
      detectedPlane = "UNSET_TABLE";
    }

    const allowLivePlane = sanitizeParam(params.allowLivePlane) === "true";
    if (detectedPlane === "LIVE" && !allowLivePlane) {
      return {
        ok: false,
        statusCode: 403,
        errorCode: "LIVE_PLANE_GUARD",
        summary: "Blocked: target database reports system_execution_plane = LIVE",
        outputText: [
          `Safety guard triggered for '${action.id}'.`,
          "The target PostgreSQL database reports `system_execution_plane.plane = 'LIVE'`.",
          "Point `databaseUrl` at `payment_gateway_sandbox` (SANDBOX plane), or explicitly pass `allowLivePlane=true` if you intentionally want to reset non-append-only leaf rows in a dev LIVE database.",
        ].join("\n"),
      };
    }

    const lines: string[] = [
      `Scope: ${plan.scopeName}`,
      `Detected execution plane: ${detectedPlane}`,
      "Protected append-only tables untouched: " + FORBIDDEN_APPEND_ONLY_TABLES.join(", "),
      "",
    ];

    await sql.begin(async (tx) => {
      for (const stmt of plan.statements) {
        const result = (await tx.unsafe(stmt.sql, stmt.values)) as unknown[] & {
          count?: number;
        };
        const affected =
          typeof result.count === "number"
            ? result.count
            : Array.isArray(result)
              ? result.length
              : 0;
        lines.push(`[OK] ${stmt.label}`);
        lines.push(`     SQL: ${stmt.sql}`);
        lines.push(`     Rows affected/returned: ${affected}`);
      }
    });

    return {
      ok: true,
      statusCode: 200,
      summary: `Executed ${plan.statements.length} scoped SQL statements (${plan.scopeName}, plane=${detectedPlane})`,
      outputText: truncateOutput(lines.join("\n")),
    };
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    return {
      ok: false,
      statusCode: 200,
      summary: `PostgreSQL scoped reset failed: ${msg}`,
      outputText: truncateOutput(
        [
          `Scope: ${plan.scopeName}`,
          `Error: ${msg}`,
          "",
          "Note: All statements run inside a single transaction; any error rolls back all changes cleanly.",
        ].join("\n"),
      ),
    };
  } finally {
    try {
      await sql.close();
    } catch {
      // ignore close errors
    }
  }
}

// ── Main Orchestrator ───────────────────────────────────────────────────────

function buildDryRunPreview(
  action: DataLabAction,
  run: UatRun,
  params: Record<string, string>,
): { preview: DataActionPreview; outputText: string } {
  const preview: DataActionPreview = {
    targetPlane: action.targetPlane,
    riskLevel: action.riskLevel,
    appendOnlyNote: action.appendOnlyNote,
    commands: [...action.previewCommands],
  };

  const lines: string[] = [
    `[DRY RUN] ${action.title} (${action.id})`,
    `Category: ${action.category} | Target Plane: ${action.targetPlane} | Risk: ${action.riskLevel}`,
    `Append-only invariant note: ${action.appendOnlyNote}`,
  ];

  if (action.requiresConfirmPhrase) {
    lines.push(`Required confirmation phrase for live execution: "${action.requiresConfirmPhrase}"`);
  }

  if (action.category === "CLI_SEEDER" || action.category === "VERIFICATION_GATE") {
    const recipe = resolveCliRecipe(action);
    if (recipe) {
      const argv = buildCliArgv(recipe, params);
      const extraEnv = buildCliExtraEnv(recipe, params);
      const envPrefix = Object.entries(extraEnv)
        .filter(([k]) => k !== "DATABASE_URL")
        .map(([k, v]) => `${k}=${v}`)
        .join(" ");
      const cmdStr = envPrefix ? `${envPrefix} ${argv.join(" ")}` : argv.join(" ");
      const rendered = `(cd ${recipe.cwdRelative} && ${cmdStr})`;
      preview.commands = [rendered];
      lines.push("", "Allowlisted CLI command:", `  ${rendered}`);
    } else {
      lines.push("", "Preview commands:", ...action.previewCommands.map((c) => `  ${c}`));
    }
  } else if (action.category === "SANDBOX_API") {
    const req = buildSandboxHttpRequest(action, run.urls, params);
    preview.httpRequest = {
      method: req.method,
      url: req.url,
      headers: req.redactedHeaders,
      body: req.body,
    };
    lines.push(
      "",
      `HTTP Request: ${req.method} ${req.url}`,
      `Headers: ${req.redactedHeaders.join(", ")}`,
      req.body !== undefined ? `Body: ${JSON.stringify(req.body)}` : "Body: (none)",
      `Auth note: ${req.authHint}`,
    );
  } else if (action.category === "FAKE_RAILS") {
    const req = buildFakeRailsHttpRequest(action, run.urls, params);
    preview.httpRequest = {
      method: req.method,
      url: req.url,
      headers: req.redactedHeaders,
      body: req.body,
    };
    lines.push(
      "",
      `HTTP Request: ${req.method} ${req.url}`,
      `Headers: ${req.redactedHeaders.join(", ")}`,
      req.body !== undefined ? `Body: ${JSON.stringify(req.body)}` : "Body: (none)",
      `Auth note: ${req.authHint}`,
    );
  } else if (action.category === "PG_SCOPED_RESET") {
    const plan = buildPgResetPlan(action, params);
    assertNoAppendOnlyTables(plan.statements);
    preview.sqlStatements = plan.statements.map((s) => s.sql);
    lines.push(
      "",
      `PostgreSQL Scoped Reset Plan: ${plan.scopeName}`,
      "Never touches append-only tables: " + FORBIDDEN_APPEND_ONLY_TABLES.join(", "),
      "Planned SQL:",
      ...plan.statements.map((s) => `  -- ${s.label}\n  ${s.sql};`),
    );
  }

  lines.push("", "No side effects were performed (dryRun = true).");

  return {
    preview,
    outputText: lines.join("\n"),
  };
}

export async function executeDataAction(
  store: UatStore,
  run: UatRun,
  input: ExecuteDataActionInput,
): Promise<DataActionExecutionResult> {
  const startedAt = performance.now();
  const action = lookupDataAction(input.actionId);

  if (!action) {
    return {
      statusCode: 404,
      errorCode: "ACTION_NOT_FOUND",
      ok: false,
      dryRun: input.dryRun,
      action: null,
      summary: `Unknown Data Lab action: ${input.actionId}`,
      outputText: `No Data Lab action registered with id '${input.actionId}'.`,
      durationMs: Math.max(0, Math.round(performance.now() - startedAt)),
      log: null,
    };
  }

  const params = input.params ?? {};
  const repoRoot = input.repoRoot ?? REPO_ROOT;

  // Enforce confirmation phrase on live execution when required
  if (!input.dryRun && action.requiresConfirmPhrase) {
    const supplied = (input.confirmPhrase ?? "").trim();
    if (supplied !== action.requiresConfirmPhrase) {
      return {
        statusCode: 400,
        errorCode: "CONFIRMATION_REQUIRED",
        ok: false,
        dryRun: false,
        action,
        summary: `Confirmation phrase required: "${action.requiresConfirmPhrase}"`,
        outputText: `Action '${action.id}' (${action.riskLevel}) requires exact confirmPhrase="${action.requiresConfirmPhrase}" when dryRun is false.`,
        durationMs: Math.max(0, Math.round(performance.now() - startedAt)),
        log: null,
      };
    }
  }

  if (input.dryRun) {
    const { preview, outputText } = buildDryRunPreview(action, run, params);
    const durationMs = Math.max(0, Math.round(performance.now() - startedAt));
    const summary = `Dry-run preview generated for ${action.title}`;
    const log = store.logAction({
      runId: run.id,
      actionId: action.id,
      dryRun: true,
      ok: true,
      summary,
      outputText,
      durationMs,
    });
    return {
      statusCode: 200,
      ok: true,
      dryRun: true,
      action,
      summary,
      outputText,
      durationMs,
      log,
      preview,
    };
  }

  // Live execution dispatch by category
  let statusCode = 200;
  let errorCode: string | undefined;
  let ok = false;
  let summary = "";
  let outputText = "";

  if (action.category === "CLI_SEEDER" || action.category === "VERIFICATION_GATE") {
    const recipe = resolveCliRecipe(action);
    if (!recipe) {
      ok = false;
      statusCode = 400;
      errorCode = "ACTION_NOT_ALLOWLISTED";
      summary = `Action '${action.id}' has no allowlisted CLI command binding`;
      outputText = `For security, UAT Studio only executes hardcoded allowlisted commands. Preview commands:\n${action.previewCommands.join("\n")}`;
    } else {
      const res = await runAllowlistedCli(recipe, params, repoRoot);
      ok = res.ok;
      summary = res.summary;
      outputText = res.outputText;
    }
  } else if (action.category === "SANDBOX_API") {
    const req = buildSandboxHttpRequest(action, run.urls, params);
    const res = await executeHttpAction(req);
    ok = res.ok;
    statusCode = res.statusCode;
    summary = res.summary;
    outputText = res.outputText;
  } else if (action.category === "FAKE_RAILS") {
    const req = buildFakeRailsHttpRequest(action, run.urls, params);
    const res = await executeHttpAction(req);
    ok = res.ok;
    statusCode = res.statusCode;
    summary = res.summary;
    outputText = res.outputText;
  } else if (action.category === "PG_SCOPED_RESET") {
    const res = await executePgScopedReset(action, run, params, repoRoot);
    ok = res.ok;
    statusCode = res.statusCode;
    errorCode = res.errorCode;
    summary = res.summary;
    outputText = res.outputText;
  }

  const durationMs = Math.max(0, Math.round(performance.now() - startedAt));
  const log = store.logAction({
    runId: run.id,
    actionId: action.id,
    dryRun: false,
    ok,
    summary,
    outputText,
    durationMs,
  });

  return {
    statusCode,
    errorCode,
    ok,
    dryRun: false,
    action,
    summary,
    outputText,
    durationMs,
    log,
  };
}
