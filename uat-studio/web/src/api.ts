import type {
  DataLabActionMeta,
  VerificationResult,
} from "../../catalog/l5/types.ts";

// Compatibility re-exports for the not-yet-removed old catalog test (removed in WP-13).
export { RUN_TEMPLATE_KEYS, resolveRunText } from "./api.legacy.ts";

export interface CatalogSummary {
  screens: number;
  steps: number;
  areas: number;
  actions: number;
  verifiers: number;
}

export interface ProgressState {
  visited: string[];
  lastScreen: string | null;
}

export interface PreflightCheck {
  code: string;
  label: string;
  ok: boolean;
  detail: string;
}

export interface PreflightResult {
  actionId: string;
  ok: boolean;
  checks: PreflightCheck[];
  checkedAt: string;
}

export interface ActionError {
  step: string;
  code: string;
  message: string;
}

export interface ActionLogRow {
  id: string;
  actionId: string;
  result: "PASSED" | "FAILED";
  durationMs: number;
  createdAt: string;
  summary: string;
}

export interface RunResult {
  actionId: string;
  ok: boolean;
  result?: Record<string, unknown>;
  didForYou: string[];
  error?: ActionError;
  verification: VerificationResult;
  logId: string;
}

export interface CaseBLookup {
  caseId: string;
  caseRef: string;
  subjectReference: string;
  merchantEmail: string;
  confidential: boolean;
  allowedRole: string[];
  deniedRole: string;
  accounts: { operator: string; merchantOwner: string };
}

export class UatApiError extends Error {
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "UatApiError";
    this.status = status;
    this.code = code;
  }
}

const AUTH_MESSAGE = "Open the UAT Studio page first.";

let csrfToken = "";
let summary: CatalogSummary = { screens: 0, steps: 0, areas: 0, actions: 0, verifiers: 0 };
let progress: ProgressState = { visited: [], lastScreen: null };
let lastPreparedLinkKey: string | null = null;
let lastCaseBLookup: CaseBLookup | null = null;

export function getSummary(): CatalogSummary {
  return summary;
}

export function getProgressSnapshot(): ProgressState {
  return progress;
}

export function getLastPreparedLinkKey(): string | null {
  return lastPreparedLinkKey;
}

export function setLastPreparedLinkKey(key: string | null): void {
  lastPreparedLinkKey = key;
}

export function getLastCaseBLookup(): CaseBLookup | null {
  return lastCaseBLookup;
}

export function setLastCaseBLookup(value: CaseBLookup | null): void {
  lastCaseBLookup = value;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

async function parseResponse(res: Response): Promise<{
  status: number;
  ok: boolean;
  body: unknown;
  text: string;
}> {
  const text = await res.text();
  let body: unknown = null;
  try {
    body = text ? JSON.parse(text) : null;
  } catch {
    body = null;
  }
  return { status: res.status, ok: res.ok, body, text };
}

export async function bootstrap(): Promise<void> {
  const res = await fetch("/api/bootstrap", {
    method: "GET",
    credentials: "same-origin",
    headers: { Accept: "application/json" },
  });
  const parsed = await parseResponse(res);
  if (!parsed.ok || !isRecord(parsed.body)) {
    throw new UatApiError(parsed.status, "BOOTSTRAP_FAILED", "The wall could not load. Reload the page.");
  }
  const body = parsed.body;
  if (typeof body.csrfToken !== "string" || !body.csrfToken) {
    throw new UatApiError(500, "BOOTSTRAP_FAILED", "The wall could not load. Reload the page.");
  }
  csrfToken = body.csrfToken;
  if (isRecord(body.summary)) {
    summary = {
      screens: Number(body.summary.screens) || 0,
      steps: Number(body.summary.steps) || 0,
      areas: Number(body.summary.areas) || 0,
      actions: Number(body.summary.actions) || 0,
      verifiers: Number(body.summary.verifiers) || 0,
    };
  }
  if (isRecord(body.progress) && Array.isArray(body.progress.visited)) {
    progress = {
      visited: body.progress.visited.filter((v): v is string => typeof v === "string"),
      lastScreen: typeof body.progress.lastScreen === "string" ? body.progress.lastScreen : null,
    };
  } else {
    progress = { visited: [], lastScreen: null };
  }
}

export interface JsonResult {
  status: number;
  ok: boolean;
  body: unknown;
  text: string;
}

export async function requestJson(
  path: string,
  options: { method?: string; body?: unknown } = {},
): Promise<JsonResult> {
  const method = options.method ?? "GET";
  const send = async (): Promise<Response> => {
    const headers: Record<string, string> = { Accept: "application/json" };
    if (method !== "GET" && method !== "HEAD") {
      headers["x-pg-uat-csrf"] = csrfToken;
    }
    let payload: string | undefined;
    if (options.body !== undefined) {
      headers["Content-Type"] = "application/json";
      payload = JSON.stringify(options.body);
    }
    return fetch(path, {
      method,
      headers,
      body: payload,
      credentials: "same-origin",
    });
  };

  let res = await send();
  if (res.status === 401) {
    try {
      await bootstrap();
    } catch {
      // keep the original 401 below
    }
    res = await send();
    if (res.status === 401) {
      await res.text().catch(() => "");
      throw new UatApiError(401, "UAT_SESSION_REQUIRED", AUTH_MESSAGE);
    }
  }
  const parsed = await parseResponse(res);
  if (parsed.status === 401) {
    throw new UatApiError(401, "UAT_SESSION_REQUIRED", AUTH_MESSAGE);
  }
  return parsed;
}

function errorFromBody(body: unknown, status: number): UatApiError {
  if (isRecord(body)) {
    const code = typeof body.code === "string" ? body.code : `HTTP_${status}`;
    const message = typeof body.message === "string" ? body.message : `HTTP ${status}`;
    return new UatApiError(status, code, message);
  }
  return new UatApiError(status, `HTTP_${status}`, `HTTP ${status}`);
}

export async function fetchProgress(): Promise<ProgressState> {
  const res = await requestJson("/api/progress");
  if (!res.ok || !isRecord(res.body)) throw errorFromBody(res.body, res.status);
  progress = {
    visited: Array.isArray(res.body.visited)
      ? res.body.visited.filter((v): v is string => typeof v === "string")
      : [],
    lastScreen: typeof res.body.lastScreen === "string" ? res.body.lastScreen : null,
  };
  return progress;
}

export async function visitScreen(screenId: string): Promise<void> {
  const res = await requestJson("/api/progress/visit", {
    method: "POST",
    body: { screenId },
  });
  if (!res.ok) throw errorFromBody(res.body, res.status);
}

export async function resetProgress(): Promise<void> {
  const res = await requestJson("/api/progress/reset", { method: "POST" });
  if (!res.ok) throw errorFromBody(res.body, res.status);
  progress = { visited: [], lastScreen: null };
}

export async function runVerify(
  checkId: string,
  params: Record<string, string>,
): Promise<VerificationResult> {
  const res = await requestJson(`/api/verify/${encodeURIComponent(checkId)}`, {
    method: "POST",
    body: { params },
  });
  if (!res.ok || !isRecord(res.body)) throw errorFromBody(res.body, res.status);
  return res.body as unknown as VerificationResult;
}

export async function fetchDatalabActions(): Promise<DataLabActionMeta[]> {
  const res = await requestJson("/api/datalab/actions");
  if (!res.ok || !isRecord(res.body)) throw errorFromBody(res.body, res.status);
  const actions = Array.isArray(res.body.actions) ? res.body.actions : [];
  return actions as DataLabActionMeta[];
}

export async function fetchDatalabLogs(limit = 25): Promise<ActionLogRow[]> {
  const res = await requestJson(`/api/datalab/logs?limit=${encodeURIComponent(String(limit))}`);
  if (!res.ok || !isRecord(res.body)) throw errorFromBody(res.body, res.status);
  return Array.isArray(res.body.logs) ? (res.body.logs as ActionLogRow[]) : [];
}

export async function runPreflight(actionId: string): Promise<PreflightResult> {
  const res = await requestJson(
    `/api/datalab/actions/${encodeURIComponent(actionId)}/preflight`,
    { method: "POST", body: {} },
  );
  if (!res.ok || !isRecord(res.body)) throw errorFromBody(res.body, res.status);
  return res.body as unknown as PreflightResult;
}

export async function runDatalabAction(
  actionId: string,
  confirmPhrase?: string,
): Promise<RunResult> {
  const body = confirmPhrase === undefined ? {} : { confirmPhrase };
  const res = await requestJson(
    `/api/datalab/actions/${encodeURIComponent(actionId)}/run`,
    { method: "POST", body },
  );
  if (!res.ok || !isRecord(res.body)) throw errorFromBody(res.body, res.status);
  const result = res.body as unknown as RunResult;
  if (result.ok && result.result) {
    if (actionId === "prepare-case-a" && typeof result.result.linkKey === "string") {
      lastPreparedLinkKey = result.result.linkKey;
    }
    if (actionId === "reset-case-a") {
      lastPreparedLinkKey = null;
    }
    if (actionId === "find-case-b") {
      const r = result.result;
      if (typeof r.caseId === "string" && typeof r.caseRef === "string") {
        lastCaseBLookup = {
          caseId: r.caseId,
          caseRef: r.caseRef,
          subjectReference: typeof r.subjectReference === "string" ? r.subjectReference : "",
          merchantEmail: typeof r.merchantEmail === "string" ? r.merchantEmail : "",
          confidential: r.confidential === true,
          allowedRole: Array.isArray(r.allowedRole)
            ? r.allowedRole.filter((x): x is string => typeof x === "string")
            : [],
          deniedRole: typeof r.deniedRole === "string" ? r.deniedRole : "",
          accounts: isRecord(r.accounts)
            ? {
                operator: typeof r.accounts.operator === "string" ? r.accounts.operator : "",
                merchantOwner:
                  typeof r.accounts.merchantOwner === "string" ? r.accounts.merchantOwner : "",
              }
            : { operator: "", merchantOwner: "" },
        };
      }
    }
  }
  return result;
}
