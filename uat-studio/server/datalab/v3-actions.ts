// UAT Studio v3 Data Lab action engine: preflight, dry-run preview, guarded execution and audit.
import {
  DATA_LAB_ACTIONS_V3,
  getDataLabActionV3,
} from "../../catalog/datalab.ts";
import type { DataLabActionMeta } from "../../catalog/types.ts";
import type { VerificationResult } from "../../catalog/l5/types.ts";
import { HttpError } from "../http.ts";
import { labMerchantId, portalBase, readSecret } from "../credentials.ts";
import {
  createReadOnlyClients,
  ProductClient,
  type ProductResponse,
} from "../product-client.ts";
import { redactString } from "../redact.ts";
import type { UatStore } from "../store.ts";
import { preflightAction, recordPreflight, getPreflightCacheState } from "./preflight.ts";
import type { PreflightCheck, PreflightResult } from "./preflight.ts";
import { runAction as runLegacyAction } from "./actions.ts";
import {
  cliCleanupHint,
  isCliAction,
  preflightCliAction,
  previewCliAction,
  runCliAction,
} from "./cli-runner.ts";
import {
  checkLiveReadonlyPlane,
  checkSandboxDatabasePlane,
  executeBackdateEmergency,
  executeBackdateExpiry,
  executeSqlReset,
  isSqlResetAction,
  previewBackdateEmergency,
  previewBackdateExpiry,
  previewSqlReset,
  hasLiveReadonlyDatabaseUrl,
  hasSandboxDatabaseUrl,
  LIVE_RO_DB_URL_SECRET,
  SANDBOX_DB_URL_SECRET,
} from "./sql-actions.ts";

export const V3_LEGACY_ALIASES: Record<string, string> = {
  "dl-prep-edfali-timeout": "prepare-case-a",
  "dl-reset-edfali-timeout": "reset-case-a",
  "dl-find-kyb-aml-merchant": "find-case-b",
};

const KEPT_ACTIONS = new Set(Object.keys(V3_LEGACY_ALIASES));
const SEED_HISTORY_CHECKLIST = [
  "MERCHANT_SCOPE_VERIFIED",
  "DEMO_DATA_UNDERSTOOD",
  "NO_LIVE_IMPACT_CONFIRMED",
];
const RESET_CHECKLIST = [
  "MERCHANT_SCOPE_VERIFIED",
  "LIVE_ISOLATION_CONFIRMED",
  "RESET_IMPACT_ACKNOWLEDGED",
  "AUTHORITY_CONFIRMED",
];
const ACCOUNTS_RESET_CHECKLIST = [
  "ACCOUNT_SCOPE_VERIFIED",
  "RESET_IMPACT_ACKNOWLEDGED",
  "SANDBOX_ONLY_CONFIRMED",
];
const GLOBAL_RESET_CHECKLIST = [
  "SANDBOX_SCOPE_VERIFIED",
  "LIVE_ISOLATION_CONFIRMED",
  "RESET_IMPACT_ACKNOWLEDGED",
  "AUTHORITY_CONFIRMED",
];

const API_ACTION_IDS = new Set([
  "dl-sbx-seed-demo",
  "dl-sbx-seed-history",
  "dl-sbx-reset-merchant",
  "dl-sbx-reset-global",
  "dl-fr-reset-accounts",
  "dl-fr-chaos-preset",
  "dl-fr-generate-statement",
  "dl-fr-settle-clearing",
]);

const TIME_SHIFT_ACTIONS = new Set([
  "dl-pg-backdate-expiry",
  "dl-pg-backdate-emergency-ratification",
]);

export interface V3ActionError {
  step: string;
  code: string;
  message: string;
}

export interface V3RunResult {
  actionId: string;
  ok: boolean;
  result?: Record<string, unknown>;
  didForYou: string[];
  error?: V3ActionError;
  verification?: VerificationResult | null;
  logId: string;
  durationMs: number;
  cleanup: string;
}

export interface V3PreviewResult {
  actionId: string;
  ok: boolean;
  mutates: boolean;
  plane: DataLabActionMeta["plane"];
  requiresConfirmation: boolean;
  confirmPhrase: string | null;
  summary: string;
  preview: unknown;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function numberValue(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function stringField(value: unknown): string | null {
  return typeof value === "string" ? value : null;
}

function normalizeParams(
  action: DataLabActionMeta,
  raw: unknown,
): Record<string, string> {
  if (raw === undefined || raw === null) raw = {};
  if (!isRecord(raw)) {
    throw new HttpError(400, "INVALID_PARAMS", "params must be a JSON object.");
  }
  const definitions = new Map(action.params.map((entry) => [entry.name, entry]));
  for (const key of Object.keys(raw)) {
    if (!definitions.has(key)) {
      throw new HttpError(400, "INVALID_PARAMS", `Unknown parameter: ${key}.`);
    }
  }
  const out: Record<string, string> = {};
  for (const def of action.params) {
    let value = raw[def.name];
    if (value === undefined || value === null || value === "") {
      if (def.defaultValue !== undefined) value = def.defaultValue;
      else if (def.required) {
        throw new HttpError(400, "INVALID_PARAMS", `Missing required parameter: ${def.name}.`);
      } else continue;
    }
    if (typeof value === "boolean") value = value ? "true" : "false";
    if (typeof value !== "string") {
      throw new HttpError(400, "INVALID_PARAMS", `Parameter ${def.name} must be a string or boolean.`);
    }
    const trimmed = value.trim();
    if (trimmed.length === 0) {
      if (def.required) {
        throw new HttpError(400, "INVALID_PARAMS", `Missing required parameter: ${def.name}.`);
      }
      continue;
    }
    if (trimmed.length > 512 || /[\u0000-\u001f\u007f]/.test(trimmed)) {
      throw new HttpError(400, "INVALID_PARAMS", `Parameter ${def.name} is too long or contains control characters.`);
    }
    if (def.type === "boolean") {
      const lowered = trimmed.toLowerCase();
      if (!["true", "false", "1", "0"].includes(lowered)) {
        throw new HttpError(400, "INVALID_PARAMS", `Parameter ${def.name} must be true or false.`);
      }
      out[def.name] = lowered === "true" || lowered === "1" ? "true" : "false";
      continue;
    }
    if (def.type === "select" && def.options && !def.options.includes(trimmed)) {
      throw new HttpError(
        400,
        "INVALID_PARAMS",
        `Parameter ${def.name} must be one of: ${def.options.join(", ")}.`,
      );
    }
    out[def.name] = trimmed;
  }
  return out;
}

function sanitizeError(error: unknown): string {
  const raw = error instanceof Error ? error.message : String(error);
  return redactString(raw).slice(0, 500);
}

function check(code: string, label: string, ok: boolean, detail: string): PreflightCheck {
  return { code, label, ok, detail: redactString(detail) };
}

function failureResult(
  actionId: string,
  step: string,
  code: string,
  message: string,
  cleanup: string,
): V3RunResult {
  return {
    actionId,
    ok: false,
    didForYou: [],
    error: { step, code: redactString(code), message: sanitizeError(message) },
    verification: null,
    logId: "",
    durationMs: 0,
    cleanup,
  };
}

function recordLog(
  store: UatStore,
  sessionId: string,
  effect: {
    actionId: string;
    ok: boolean;
    result?: unknown;
    summary: string;
    durationMs: number;
    startedAt: number;
  },
): string {
  const runId = store.getActiveV3Run(sessionId)?.id ?? null;
  const row = store.recordV3Action(sessionId, runId, {
    actionId: effect.actionId,
    dryRun: false,
    ok: effect.ok,
    summary: effect.summary,
    result: effect.result ?? null,
    durationMs: effect.durationMs,
  });
  return row.id;
}

function finalizeFailure(
  actionId: string,
  step: string,
  code: string,
  message: string,
  cleanup: string,
  store: UatStore,
  sessionId: string,
  startedAt: number,
): V3RunResult {
  const durationMs = Math.max(0, Math.round(performance.now() - startedAt));
  const failed = failureResult(actionId, step, code, message, cleanup);
  const logId = recordLog(store, sessionId, {
    actionId,
    ok: false,
    result: failed.error,
    summary: `${actionId} failed at ${step}: ${code}`,
    durationMs,
    startedAt,
  });
  return { ...failed, logId, durationMs };
}

function finalizeSuccess(
  action: DataLabActionMeta,
  result: Record<string, unknown>,
  didForYou: string[],
  summary: string,
  store: UatStore,
  sessionId: string,
  startedAt: number,
): V3RunResult {
  const durationMs = Math.max(0, Math.round(performance.now() - startedAt));
  const logId = recordLog(store, sessionId, {
    actionId: action.id,
    ok: true,
    result,
    summary,
    durationMs,
    startedAt,
  });
  return {
    actionId: action.id,
    ok: true,
    result,
    didForYou,
    verification: null,
    logId,
    durationMs,
    cleanup: action.cleanup,
  };
}

function recordPreflightResult(
  sessionId: string,
  actionId: string,
  result: PreflightResult,
): PreflightResult {
  recordPreflight(sessionId, actionId, result);
  return result;
}

async function preflightApiAction(
  action: DataLabActionMeta,
  sessionId: string,
): Promise<PreflightResult> {
  const checks: PreflightCheck[] = [];
  const passwordKey = "UAT_DATA_LAB_PASSWORD";
  const credentialOk = readSecret(passwordKey) !== null;
  checks.push(
    check(
      "CREDENTIALS_PRESENT",
      "Data Lab service credential is present on this server",
      credentialOk,
      credentialOk
        ? "Credential present."
        : `Missing server credential: ${passwordKey}. Ask the operator to redeploy UAT Studio with LoadCredential ${passwordKey.toLowerCase()}.`,
    ),
  );
  const datalab = new ProductClient({ identity: "datalab" });
  let loginOk = false;
  if (credentialOk) {
    const me = await datalab.adminGet("/auth/me");
    loginOk = me.ok && me.status === 200;
    checks.push(
      check(
        "ADMIN_LOGIN",
        "Data Lab admin session signs in at the Admin edge",
        loginOk,
        loginOk ? "Data Lab admin session authenticated." : `Admin login failed (HTTP ${me.status} ${me.code ?? ""}).`,
      ),
    );
  } else {
    checks.push(check("ADMIN_LOGIN", "Data Lab admin session signs in at the Admin edge", false, `Missing server credential: ${passwordKey}.`));
  }

  let overviewOk = false;
  let fakeRailsOk = false;
  let overviewDetail = "Sandbox overview not checked because login failed.";
  let fakeDetail = "Fake Rails health not checked because login failed.";
  if (credentialOk && loginOk) {
    const overview = await datalab.adminGet("/sandbox/overview");
    const body = overview.ok && overview.status === 200 && isRecord(overview.body) ? overview.body : null;
    overviewOk = body !== null && body.plane === "SANDBOX";
    overviewDetail = overviewOk ? "Sandbox overview plane=SANDBOX." : "Overview did not report plane=SANDBOX.";
    const fake = body && isRecord(body.fakeRails) ? body.fakeRails : null;
    fakeRailsOk = fake !== null && fake.ok === true;
    fakeDetail = fakeRailsOk ? "Sandbox overview fakeRails.ok=true." : "Sandbox overview fakeRails.ok is not true.";
  }
  checks.push(check("SANDBOX_PLANE", "Sandbox core reports plane SANDBOX", overviewOk, overviewDetail));
  checks.push(check("FAKE_RAILS_REACHABLE", "Sandbox Fake Rails control answers through the core", fakeRailsOk, fakeDetail));

  let contractOk = false;
  let contractDetail = "Scenarios API not checked because login failed.";
  if (credentialOk && loginOk) {
    const scenarios = await datalab.adminGet("/sandbox/fake-rails/scenarios");
    const list = isRecord(scenarios.body) && Array.isArray(scenarios.body.scenarios) ? scenarios.body.scenarios : [];
    contractOk = scenarios.ok && scenarios.status === 200 && list.some((entry) => isRecord(entry) && entry.railCode === "edfali");
    contractDetail = contractOk ? "Sandbox scenarios API returned the edfali scenario." : "Sandbox scenarios API did not return the edfali scenario.";
  }
  checks.push(
    check(
      "API_CONTRACT",
      "Sandbox control endpoints are reachable (read-only probe)",
      contractOk,
      contractDetail,
    ),
  );

  if (action.id === "dl-sbx-seed-history") {
    let hasLink = false;
    let detail = "Merchant workspace was not checked because login failed.";
    if (credentialOk && loginOk) {
      const overview = await datalab.adminGet(`/sandbox/merchants/${encodeURIComponent(labMerchantId())}/overview`);
      const counts = isRecord(overview.body) && isRecord(overview.body.counts) ? overview.body.counts : null;
      const links = counts ? numberValue(counts.links) : null;
      hasLink = overview.ok && overview.status === 200 && links !== null && links > 0;
      detail = hasLink ? "Practice merchant already has at least one Sandbox link." : "The practice merchant has no Sandbox link yet; run Seed Sandbox demo workspace first.";
    }
    checks.push(check("SEED_LINK_PRESENT", "A Sandbox demo link exists before seeding history", hasLink, detail));
  }

  return recordPreflightResult(sessionId, action.id, {
    actionId: action.id,
    ok: checks.every((entry) => entry.ok),
    checks,
    checkedAt: new Date().toISOString(),
  });
}

async function preflightDatabaseAction(
  action: DataLabActionMeta,
  sessionId: string,
): Promise<PreflightResult> {
  const checks: PreflightCheck[] = [];
  const credentialOk = hasSandboxDatabaseUrl();
  checks.push(
    check(
      "SANDBOX_DB_CREDENTIAL",
      "Sandbox database credential is present on this server",
      credentialOk,
      credentialOk
        ? "Sandbox database URL credential present."
        : `Missing server credential ${SANDBOX_DB_URL_SECRET}.`,
    ),
  );
  if (credentialOk) {
    const plane = await checkSandboxDatabasePlane();
    checks.push(
      check(
        "SANDBOX_DB_PLANE",
        "Connected database reports execution plane SANDBOX",
        plane.ok,
        plane.detail,
      ),
    );
  }
  if (action.id === "dl-pg-backdate-emergency-ratification" || action.id === "dl-pg-backdate-expiry" || action.id.startsWith("dl-pg-reset-")) {
    checks.push(
      check(
        "PARAMETERIZED_SQL_ONLY",
        "Action runs reviewed parameterized SQL in one Sandbox transaction",
        true,
        "The server-side plan only contains fixed SQL statements with bound parameters.",
      ),
    );
  }
  return recordPreflightResult(sessionId, action.id, {
    actionId: action.id,
    ok: checks.every((entry) => entry.ok),
    checks,
    checkedAt: new Date().toISOString(),
  });
}

export async function preflightActionV3(
  actionId: string,
  paramsRaw: unknown,
  sessionId: string,
): Promise<PreflightResult> {
  const action = getDataLabActionV3(actionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  const params = normalizeParams(action, paramsRaw);

  if (KEPT_ACTIONS.has(action.id)) {
    const legacyId = V3_LEGACY_ALIASES[action.id]!;
    const result = await preflightAction(legacyId, sessionId);
    recordPreflight(sessionId, action.id, result);
    return { ...result, actionId: action.id };
  }

  if (API_ACTION_IDS.has(action.id)) {
    return preflightApiAction(action, sessionId);
  }

  if (isCliAction(action.id)) {
    const checks: PreflightCheck[] = [];
    const cli = preflightCliAction(action.id, params);
    checks.push(
      check(
        "RUNNER_PREREQUISITES",
        "Allowlisted release binary and server-held credentials are present",
        cli.ok,
        cli.detail,
      ),
    );
    if (action.id === "dl-cli-pgctl-sandbox-sync") {
      const credentialOk = hasSandboxDatabaseUrl() && hasLiveReadonlyDatabaseUrl();
      checks.push(
        check(
          "DATABASE_CREDENTIALS",
          "Sandbox writer and Live read-only credentials are present",
          credentialOk,
          credentialOk
            ? "Both server-held database credentials are present."
            : `Missing ${SANDBOX_DB_URL_SECRET} or ${LIVE_RO_DB_URL_SECRET}.`,
        ),
      );
    }
    if (hasSandboxDatabaseUrl()) {
      const plane = await checkSandboxDatabasePlane();
      checks.push(
        check("SANDBOX_DB_PLANE", "Target database reports execution plane SANDBOX", plane.ok, plane.detail),
      );
    } else {
      checks.push(check("SANDBOX_DB_PLANE", "Target database reports execution plane SANDBOX", false, `Missing ${SANDBOX_DB_URL_SECRET}.`));
    }
    if (action.id === "dl-cli-pgctl-sandbox-sync") {
      if (hasLiveReadonlyDatabaseUrl()) {
        const live = await checkLiveReadonlyPlane();
        checks.push(check("LIVE_SOURCE_PLANE", "Source connection reports execution plane LIVE (read-only)", live.ok, live.detail));
      } else {
        checks.push(check("LIVE_SOURCE_PLANE", "Source connection reports execution plane LIVE (read-only)", false, `Missing ${LIVE_RO_DB_URL_SECRET}.`));
      }
    }
    return recordPreflightResult(sessionId, action.id, {
      actionId: action.id,
      ok: checks.every((entry) => entry.ok),
      checks,
      checkedAt: new Date().toISOString(),
    });
  }

  return preflightDatabaseAction(action, sessionId);
}

export async function previewActionV3(
  actionId: string,
  paramsRaw: unknown,
  sessionId: string,
  store: UatStore,
): Promise<V3PreviewResult> {
  const action = getDataLabActionV3(actionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  const params = normalizeParams(action, paramsRaw);
  const startedAt = performance.now();
  let preview: unknown;
  let summary: string;
  if (KEPT_ACTIONS.has(action.id)) {
    preview = {
      kind: "api",
      note: "Server-side Sandbox preparation action; see the action description for the ordered admin API calls.",
      merchantId: labMerchantId(),
    };
    summary = `${action.id} dry-run preview (kept Sandbox preparation action)`;
  } else if (API_ACTION_IDS.has(action.id)) {
    preview = previewApiAction(action, params);
    summary = `${action.id} dry-run preview (ordered admin Sandbox API calls)`;
  } else if (isCliAction(action.id)) {
    preview = previewCliAction(action.id, params);
    summary = `${action.id} dry-run preview (allowlisted server runner command)`;
  } else if (isSqlResetAction(action.id)) {
    preview = await previewSqlReset(action.id, params);
    summary = `${action.id} dry-run preview (Sandbox row counts and parameterized SQL)`;
  } else if (action.id === "dl-pg-backdate-expiry") {
    preview = await previewBackdateExpiry(params);
    summary = `${action.id} dry-run preview (Sandbox expiry time shift)`;
  } else if (action.id === "dl-pg-backdate-emergency-ratification") {
    preview = await previewBackdateEmergency(params);
    summary = `${action.id} dry-run preview (Sandbox emergency ratification time shift)`;
  } else {
    throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  }
  const durationMs = Math.max(0, Math.round(performance.now() - startedAt));
  const runId = store.getActiveV3Run(sessionId)?.id ?? null;
  store.recordV3Action(sessionId, runId, {
    actionId: action.id,
    dryRun: true,
    ok: true,
    summary,
    result: preview,
    durationMs,
  });
  return {
    actionId: action.id,
    ok: true,
    mutates: action.mutates,
    plane: action.plane,
    requiresConfirmation: action.mutates,
    confirmPhrase: action.confirmPhrase,
    summary,
    preview,
  };
}

function previewApiAction(
  action: DataLabActionMeta,
  params: Record<string, string>,
): Record<string, unknown> {
  const merchantId = labMerchantId();
  switch (action.id) {
    case "dl-sbx-seed-demo":
      return {
        kind: "api",
        plane: "Sandbox",
        merchantId,
        steps: [`POST /api/v1/admin/sandbox/merchants/${merchantId}/seed`],
      };
    case "dl-sbx-seed-history":
      return {
        kind: "api",
        plane: "Sandbox",
        merchantId,
        body: {
          count: Number(params.count ?? "5"),
          amountLyd: params.amountLyd ?? null,
          checklist: SEED_HISTORY_CHECKLIST,
        },
        steps: [`POST /api/v1/admin/sandbox/merchants/${merchantId}/seed-history`],
      };
    case "dl-sbx-reset-merchant":
      return {
        kind: "api",
        plane: "Sandbox",
        merchantId,
        steps: ["POST /api/v1/admin/sandbox/reset"],
      };
    case "dl-sbx-reset-global":
      return {
        kind: "api",
        plane: "Sandbox",
        steps: ["POST /api/v1/admin/sandbox/global-reset"],
      };
    case "dl-fr-reset-accounts":
      return {
        kind: "api",
        plane: "Sandbox",
        steps: ["POST /api/v1/admin/sandbox/fake-rails/accounts/reset"],
      };
    case "dl-fr-chaos-preset":
      return {
        kind: "api",
        plane: "Sandbox",
        scope: params.scope ?? "rail",
        railCode: params.railCode ?? "edfali",
        preset: params.preset ?? "healthy",
        steps:
          params.scope === "reset"
            ? ["POST /api/v1/admin/sandbox/fake-rails/scenarios/reset"]
            : params.scope === "global"
              ? [`POST /api/v1/admin/sandbox/fake-rails/scenarios/global/${params.preset ?? "healthy"}`]
              : [`POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/${params.railCode ?? "edfali"}/${params.preset ?? "healthy"}`],
      };
    case "dl-fr-generate-statement":
      return {
        kind: "api",
        plane: "Sandbox",
        body: {
          gatewayCode: params.gatewayCode ?? "edfali",
          ...(params.from ? { from: params.from } : {}),
          ...(params.to ? { to: params.to } : {}),
          includeSettled: (params.includeSettled ?? "true") === "true",
          includeIncluded: (params.includeIncluded ?? "true") === "true",
        },
        steps: ["POST /api/v1/admin/sandbox/fake-rails/clearing/generate-statement"],
      };
    case "dl-fr-settle-clearing":
      return {
        kind: "api",
        plane: "Sandbox",
        body: params.gatewayCode ? { gatewayCode: params.gatewayCode } : {},
        steps: ["POST /api/v1/admin/sandbox/fake-rails/clearing/settle"],
      };
    default:
      return { kind: "api", plane: "Sandbox" };
  }
}

function isOk(response: ProductResponse, expected: number | number[]): boolean {
  const statuses = Array.isArray(expected) ? expected : [expected];
  return response.ok && statuses.includes(response.status) && !(isRecord(response.body) && response.body.ok === false);
}

function methodError(response: ProductResponse): { code: string; message: string } {
  return {
    code: response.code ?? `HTTP_${response.status}`,
    message: response.message || `Sandbox API returned HTTP ${response.status}.`,
  };
}

function compactScenario(entry: unknown): Record<string, unknown> | null {
  if (!isRecord(entry)) return null;
  return {
    railCode: entry.railCode ?? entry.gatewayCode ?? null,
    enabled: entry.enabled ?? null,
    overallFailureChancePercent: entry.overallFailureChancePercent ?? null,
    latencyMs: entry.latencyMs ?? null,
  };
}

async function executeApiAction(
  action: DataLabActionMeta,
  params: Record<string, string>,
  store: UatStore,
  sessionId: string,
  startedAt: number,
): Promise<V3RunResult> {
  const datalab = new ProductClient({ identity: "datalab" });
  const merchantId = labMerchantId();
  const fail = (step: string, response: ProductResponse, target: string) => {
    const error = methodError(response);
    return finalizeFailure(
      action.id,
      step,
      error.code,
      `${target}: ${error.message}`,
      action.cleanup,
      store,
      sessionId,
      startedAt,
    );
  };

  if (action.id === "dl-sbx-seed-demo") {
    const response = await datalab.adminPost(`/sandbox/merchants/${encodeURIComponent(merchantId)}/seed`, {});
    if (!isOk(response, 201) || !isRecord(response.body)) {
      return fail("seed-demo", response, "Sandbox demo seed");
    }
    const body = response.body;
    const linkKeys = Array.isArray(body.linkKeys) ? body.linkKeys.filter((entry): entry is string => typeof entry === "string") : [];
    const checkoutUrls = Array.isArray(body.checkoutUrls) ? body.checkoutUrls.filter((entry): entry is string => typeof entry === "string") : [];
    const result: Record<string, unknown> = {
      merchantId,
      walletId: stringField(body.walletId),
      applicationId: stringField(body.applicationId),
      linkKey: stringField(body.linkKey) ?? linkKeys[0] ?? null,
      linkKeys,
      checkoutUrl: stringField(body.checkoutUrl) ?? checkoutUrls[0] ?? null,
      checkoutUrls,
      oneTimeTokenIssued: body.testToken !== null && body.testToken !== undefined,
      tokenNotice: "A one-time Sandbox API token may have been created; it is never shown in UAT output.",
    };
    return finalizeSuccess(
      action,
      result,
      [
        "Ensured the Sandbox practice merchant wallet, application, three fixed payment links and POS terminal exist.",
        "Created or refreshed one Sandbox API token without returning its value to the browser.",
      ],
      `seeded Sandbox demo workspace for ${merchantId}`,
      store,
      sessionId,
      startedAt,
    );
  }

  if (action.id === "dl-sbx-seed-history") {
    const count = Number(params.count ?? "5");
    if (!Number.isInteger(count) || count < 1 || count > 100) {
      throw new HttpError(400, "INVALID_PARAMS", "count must be a whole number from 1 to 100.");
    }
    const body: Record<string, unknown> = { count, checklist: SEED_HISTORY_CHECKLIST };
    if (params.amountLyd) {
      if (!/^\d{1,12}(?:\.\d{1,4})?$/.test(params.amountLyd)) {
        throw new HttpError(400, "INVALID_PARAMS", "amountLyd must be a positive decimal string with at most 4 decimals.");
      }
      body.amountLyd = params.amountLyd;
    }
    const response = await datalab.adminPost(
      `/sandbox/merchants/${encodeURIComponent(merchantId)}/seed-history`,
      body,
    );
    if (!isOk(response, 201) || !isRecord(response.body)) {
      return fail("seed-history", response, "Sandbox history seed");
    }
    const created = numberValue(response.body.created) ?? 0;
    const attemptIds = Array.isArray(response.body.attemptIds)
      ? response.body.attemptIds.filter((entry): entry is string => typeof entry === "string").slice(0, 20)
      : [];
    return finalizeSuccess(
      action,
      { merchantId, created, attemptIds, checklist: SEED_HISTORY_CHECKLIST },
      [
        `Created ${created} Sandbox payment history attempt(s) for the practice merchant.`,
        "Kept all generated payments on the Sandbox plane only.",
      ],
      `seeded ${created} Sandbox history payment(s) for ${merchantId}`,
      store,
      sessionId,
      startedAt,
    );
  }

  if (action.id === "dl-sbx-reset-merchant") {
    const response = await datalab.adminPost("/sandbox/reset", {
      merchantId,
      confirm: "RESET",
      checklist: RESET_CHECKLIST,
    });
    if (!isOk(response, 200) || !isRecord(response.body)) {
      return fail("reset-merchant", response, "Sandbox merchant reset");
    }
    const body = response.body;
    const result = {
      merchantId: stringField(body.merchantId) ?? merchantId,
      attempts: numberValue(body.attempts) ?? 0,
      applications: numberValue(body.applications) ?? 0,
      links: numberValue(body.links) ?? 0,
      disputes: numberValue(body.disputes) ?? 0,
      storageObjectsPurged: numberValue(body.storageObjectsPurged) ?? 0,
      storageLocksReleased: numberValue(body.storageLocksReleased) ?? 0,
      storageBlobsTrashed: numberValue(body.storageBlobsTrashed) ?? 0,
      storageCleanupSkipped: body.storageCleanupSkipped === true,
      fakeCustomerAccountsRemoved: numberValue(body.fakeCustomerAccountsRemoved) ?? 0,
      message: stringField(body.message),
    };
    return finalizeSuccess(
      action,
      result,
      [
        "Removed the practice merchant's Sandbox wallets, applications, links, payments, disputes, storage objects and test accounts.",
        "Kept append-only Sandbox journal/GL history and wrote the Sandbox reset audit row.",
      ],
      `reset Sandbox merchant ${merchantId}`,
      store,
      sessionId,
      startedAt,
    );
  }

  if (action.id === "dl-sbx-reset-global") {
    const response = await datalab.adminPost("/sandbox/global-reset", {
      confirm: "RESET SANDBOX",
      checklist: GLOBAL_RESET_CHECKLIST,
    });
    if (!isOk(response, 200) || !isRecord(response.body)) {
      return fail("reset-global", response, "Sandbox global reset");
    }
    const body = response.body;
    const merchants = Array.isArray(body.merchants) ? body.merchants : [];
    const fakeRails = isRecord(body.fakeRails)
      ? {
          ok: body.fakeRails.ok ?? null,
          removed: numberValue(body.fakeRails.removed) ?? null,
        }
      : null;
    const result = {
      merchantsReset: merchants.length,
      storageObjectsPurged: numberValue(body.storageObjectsPurged) ?? 0,
      storageLocksReleased: numberValue(body.storageLocksReleased) ?? 0,
      storageBlobsTrashed: numberValue(body.storageBlobsTrashed) ?? 0,
      storageCleanupSkipped: body.storageCleanupSkipped === true,
      fakeRails,
      summary: "Every Sandbox merchant workspace and Fake Rails test account collection was reset; Live was not touched.",
    };
    return finalizeSuccess(
      action,
      result,
      [
        `Reset ${merchants.length} Sandbox merchant workspace(s) and the shared Sandbox test-bank accounts.`,
        "Kept Live data isolated and kept Sandbox journal/GL append-only history intact.",
      ],
      `reset global Sandbox environment (${merchants.length} merchant workspace(s))`,
      store,
      sessionId,
      startedAt,
    );
  }

  if (action.id === "dl-fr-reset-accounts") {
    const response = await datalab.adminPost("/sandbox/fake-rails/accounts/reset", {
      checklist: ACCOUNTS_RESET_CHECKLIST,
    });
    if (!isOk(response, 200) || !isRecord(response.body)) {
      return fail("reset-accounts", response, "Fake Rails accounts reset");
    }
    const body = response.body;
    const result = {
      ok: true,
      removed: numberValue(body.removed) ?? numberValue(body.accountsRemoved) ?? null,
      message: stringField(body.message),
    };
    return finalizeSuccess(
      action,
      result,
      [
        "Asked Sandbox Fake Rails to remove all simulated customer accounts and balances.",
        "Kept scenario presets and Sandbox gateway data untouched.",
      ],
      "reset Sandbox Fake Rails simulated customer accounts",
      store,
      sessionId,
      startedAt,
    );
  }

  if (action.id === "dl-fr-chaos-preset") {
    const scope = params.scope ?? "rail";
    const railCode = params.railCode ?? "edfali";
    const preset = params.preset ?? "healthy";
    let path: string;
    if (scope === "reset") path = "/sandbox/fake-rails/scenarios/reset";
    else if (scope === "global") path = `/sandbox/fake-rails/scenarios/global/${encodeURIComponent(preset)}`;
    else path = `/sandbox/fake-rails/scenarios/preset/${encodeURIComponent(railCode)}/${encodeURIComponent(preset)}`;
    const response = await datalab.adminPost(path, {});
    if (!isOk(response, 200) || !isRecord(response.body)) {
      return fail("chaos-preset", response, "Fake Rails scenario preset");
    }
    const body = response.body;
    const scenario = isRecord(body.scenario) ? compactScenario(body.scenario) : null;
    const scenarios = Array.isArray(body.scenarios)
      ? body.scenarios
          .map(compactScenario)
          .filter((entry): entry is Record<string, unknown> => entry !== null)
          .slice(0, 20)
      : [];
    const result = {
      scope,
      railCode: scope === "rail" ? railCode : null,
      preset: scope === "reset" ? null : preset,
      scenario,
      scenarios,
    };
    return finalizeSuccess(
      action,
      result,
      [
        scope === "rail"
          ? `Applied Fake Rails preset '${preset}' to ${railCode} on the Sandbox plane.`
          : scope === "global"
            ? `Applied Fake Rails preset '${preset}' to every Sandbox rail.`
            : "Reset every Sandbox Fake Rails scenario to its default state.",
      ],
      `applied Fake Rails preset (${scope}/${scope === "rail" ? `${railCode}/${preset}` : preset})`,
      store,
      sessionId,
      startedAt,
    );
  }

  if (action.id === "dl-fr-generate-statement") {
    const gatewayCode = (params.gatewayCode ?? "edfali").trim();
    if (gatewayCode.length === 0 || gatewayCode.length > 64) {
      throw new HttpError(400, "INVALID_PARAMS", "gatewayCode must be 1 to 64 characters.");
    }
    const body: Record<string, unknown> = { gatewayCode };
    if (params.from) body.from = params.from;
    if (params.to) body.to = params.to;
    body.includeSettled = (params.includeSettled ?? "true") === "true";
    body.includeIncluded = (params.includeIncluded ?? "true") === "true";
    const response = await datalab.adminPost("/sandbox/fake-rails/clearing/generate-statement", body);
    if (!isOk(response, 200)) {
      return fail("generate-statement", response, "Fake Rails clearing statement");
    }
    const rawBody = response.body;
    const json = isRecord(rawBody) ? rawBody : {};
    const rows = Array.isArray(json.rows) ? json.rows : [];
    const result = {
      gatewayCode,
      statementId: stringField(json.id) ?? stringField(json.statementId),
      rowCount: rows.length > 0 ? rows.length : numberValue(json.rowCount) ?? numberValue(json.rows) ?? null,
      currency: stringField(json.currency),
      format: stringField(json.format) ?? "csv",
      totals: isRecord(json.totals) ? json.totals : null,
      from: stringField(json.from) ?? params.from ?? null,
      to: stringField(json.to) ?? params.to ?? null,
      preview: rows.slice(0, 5),
      truncated: rows.length > 5,
    };
    return finalizeSuccess(
      action,
      result,
      [
        `Generated a Fake Rails clearing statement for gateway ${gatewayCode} on the Sandbox plane.`,
        "Returned a short metadata summary instead of the full statement payload.",
      ],
      `generated Fake Rails clearing statement for ${gatewayCode}`,
      store,
      sessionId,
      startedAt,
    );
  }

  if (action.id === "dl-fr-settle-clearing") {
    const gatewayCode = (params.gatewayCode ?? "").trim();
    if (gatewayCode.length > 64) {
      throw new HttpError(400, "INVALID_PARAMS", "gatewayCode must be at most 64 characters.");
    }
    const body = gatewayCode.length > 0 ? { gatewayCode } : {};
    const response = await datalab.adminPost("/sandbox/fake-rails/clearing/settle", body);
    if (!isOk(response, 200) || !isRecord(response.body)) {
      return fail("settle-clearing", response, "Fake Rails clearing settlement");
    }
    const payload = response.body;
    const result = {
      ok: true,
      settled: numberValue(payload.settled) ?? numberValue(payload.settledCount) ?? 0,
      gatewayCode: gatewayCode || null,
      scope: isRecord(payload.scope) ? payload.scope : null,
      message: stringField(payload.message),
    };
    return finalizeSuccess(
      action,
      result,
      [
        gatewayCode
          ? `Settled pending Fake Rails clearing items for ${gatewayCode} on the Sandbox plane.`
          : "Settled pending Fake Rails clearing items across the Sandbox plane.",
      ],
      `settled Fake Rails clearing batch (${gatewayCode || "all gateways"})`,
      store,
      sessionId,
      startedAt,
    );
  }

  throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown API Data Lab action.");
}

async function executeSqlOrTimeShiftAction(
  action: DataLabActionMeta,
  params: Record<string, string>,
  store: UatStore,
  sessionId: string,
  startedAt: number,
): Promise<V3RunResult> {
  let result: Record<string, unknown>;
  let didForYou: string[];
  let summary: string;
  try {
    if (isSqlResetAction(action.id)) {
      const outcome = await executeSqlReset(action.id, params);
      result = { ...outcome };
      didForYou = [
        `Executed ${outcome.affected.length} reviewed Sandbox SQL statements inside one transaction after the plane fence check.`,
        "Left append-only ledger/audit evidence and Live data untouched.",
      ];
      summary = `${action.id} reset Sandbox rows (${outcome.affected.map((entry) => `${entry.label}=${entry.count}`).join(", ")})`;
    } else if (action.id === "dl-pg-backdate-expiry") {
      const outcome = await executeBackdateExpiry(params);
      result = { ...outcome };
      didForYou = [
        "Backdated the real Sandbox expiry field(s) by one minute inside a checked transaction.",
        "Left the record for the real Sandbox expiry worker to process.",
      ];
      summary = `${action.id} backdated ${params.target ?? "payment_link"}`;
    } else if (action.id === "dl-pg-backdate-emergency-ratification") {
      const outcome = await executeBackdateEmergency(params);
      result = { ...outcome };
      didForYou = [
        "Moved the emergency approval ratify_due_at 49 hours into the past and aligned expires_at one hour past.",
        "Left the pending approval for the real Sandbox DeadlineWorker to process.",
      ];
      summary = `${action.id} backdated emergency ratification approval`;
    } else {
      throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown SQL Data Lab action.");
    }
  } catch (error) {
    if (error instanceof HttpError) {
      return finalizeFailure(action.id, "execute", error.code, error.message, action.cleanup, store, sessionId, startedAt);
    }
    return finalizeFailure(action.id, "execute", "DATABASE_ACTION_FAILED", sanitizeError(error), action.cleanup, store, sessionId, startedAt);
  }
  return finalizeSuccess(action, result, didForYou, summary, store, sessionId, startedAt);
}

async function executeCliActionV3(
  action: DataLabActionMeta,
  params: Record<string, string>,
  store: UatStore,
  sessionId: string,
  startedAt: number,
): Promise<V3RunResult> {
  let outcome;
  try {
    outcome = await runCliAction(action.id, params);
  } catch (error) {
    if (error instanceof HttpError) {
      return finalizeFailure(action.id, "runner", error.code, error.message, action.cleanup, store, sessionId, startedAt);
    }
    return finalizeFailure(action.id, "runner", "RUNNER_FAILED", sanitizeError(error), action.cleanup, store, sessionId, startedAt);
  }
  const result = {
    binary: outcome.binary,
    args: outcome.args,
    exitCode: outcome.exitCode,
    stdout: outcome.stdout,
    stderr: outcome.stderr,
    cleanup: cliCleanupHint(action.id),
  };
  if (!outcome.ok) {
    const failed = finalizeFailure(
      action.id,
      "runner",
      "CLI_EXIT_NONZERO",
      outcome.stderr.trim() || outcome.stdout.trim() || `Runner exited with code ${outcome.exitCode}.`,
      action.cleanup,
      store,
      sessionId,
      startedAt,
    );
    return { ...failed, result };
  }
  return finalizeSuccess(
    action,
    result,
    [
      `Ran allowlisted server runner ${outcome.binary} ${outcome.args.join(" ")} with server-held Sandbox credentials.`,
      "Captured redacted stdout/stderr; no database credential or secret reached the browser.",
    ],
    `${action.id} runner exited 0 in ${outcome.durationMs} ms`,
    store,
    sessionId,
    startedAt,
  );
}

export async function runActionV3(
  actionId: string,
  confirmPhrase: unknown,
  paramsRaw: unknown,
  sessionId: string,
  store: UatStore,
): Promise<V3RunResult> {
  const action = getDataLabActionV3(actionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  const cacheState = getPreflightCacheState(sessionId, action.id);
  if (cacheState === "missing") {
    throw new HttpError(400, "PREFLIGHT_REQUIRED", "Run this action's preflight first.");
  }
  if (cacheState === "failed") {
    throw new HttpError(409, "PREFLIGHT_FAILED", "Fix the failed preflight check and run preflight again.");
  }
  if (action.mutates) {
    if (typeof confirmPhrase !== "string" || confirmPhrase !== action.confirmPhrase) {
      throw new HttpError(400, "CONFIRMATION_REQUIRED", "Type the exact confirmation phrase.");
    }
  }
  const params = normalizeParams(action, paramsRaw);
  const startedAt = performance.now();

  if (KEPT_ACTIONS.has(action.id)) {
    const legacyId = V3_LEGACY_ALIASES[action.id]!;
    const legacy = await runLegacyAction(legacyId, confirmPhrase, sessionId, store);
    const result: Record<string, unknown> = isRecord(legacy.result) ? { ...legacy.result } : {};
    const mapped: V3RunResult = {
      actionId: action.id,
      ok: legacy.ok,
      result,
      didForYou: [...legacy.didForYou],
      error: legacy.error,
      verification: legacy.verification,
      logId: legacy.logId,
      durationMs: Math.max(0, Math.round(performance.now() - startedAt)),
      cleanup: action.cleanup,
    };
    const durationMs = mapped.durationMs;
    const v3LogId = recordLog(store, sessionId, {
      actionId: action.id,
      ok: mapped.ok,
      result,
      summary: mapped.ok
        ? `${action.id} completed through the kept Sandbox action and verified result`
        : `${action.id} failed: ${legacy.error?.code ?? "UNKNOWN"}`,
      durationMs,
      startedAt,
    });
    return { ...mapped, logId: v3LogId };
  }

  if (API_ACTION_IDS.has(action.id)) {
    return executeApiAction(action, params, store, sessionId, startedAt);
  }

  if (isCliAction(action.id)) {
    return executeCliActionV3(action, params, store, sessionId, startedAt);
  }

  if (isSqlResetAction(action.id) || TIME_SHIFT_ACTIONS.has(action.id)) {
    return executeSqlOrTimeShiftAction(action, params, store, sessionId, startedAt);
  }

  throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
}

export function listDataLabActionsV3(): DataLabActionMeta[] {
  return DATA_LAB_ACTIONS_V3.map((action) => ({
    ...action,
    params: action.params.map((param) => ({ ...param, options: param.options ? [...param.options] : undefined })),
    replaces: action.replaces ? [...action.replaces] : undefined,
    stepIds: [...action.stepIds],
  }));
}

export { KEPT_ACTIONS, API_ACTION_IDS, TIME_SHIFT_ACTIONS };
export { portalBase };
