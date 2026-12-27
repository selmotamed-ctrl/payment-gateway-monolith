// v3.2 API client: session bootstrap, CSRF header, runs, Data Lab, runners, state, exports.
import type { StepStatus } from "../../../catalog/types.ts";

export interface RunRow {
  id: string;
  mode: "LOCAL" | "STAGING" | "PRE-PROD-RC";
  name: string;
  active: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface StepStateRow {
  runId: string;
  stepId: string;
  status: StepStatus;
  notes: string;
  updatedAt: string;
}

export interface CheckResultRow {
  id: string;
  runId: string;
  stepId: string;
  checkId: string;
  status: "PASSED" | "FAILED" | "BLOCKED" | "NOT_VERIFIED";
  observed: unknown;
  checkedAt: string;
}

export interface ConfirmationRow {
  runId: string;
  stepId: string;
  confirmationId: string;
  checked: boolean;
  updatedAt: string;
}

export interface DefectRow {
  id: string;
  runId: string;
  stepId: string | null;
  title: string;
  severity: "LOW" | "MEDIUM" | "HIGH" | "CRITICAL";
  status: "OPEN" | "TRIAGED" | "FIXED" | "WONTFIX";
  reproNotes: string;
  expectedBehavior: string;
  actualBehavior: string;
  createdAt: string;
  updatedAt: string;
}

export interface ActionLogRow {
  id: string;
  sessionId: string;
  runId: string | null;
  actionId: string;
  dryRun: boolean;
  ok: boolean;
  summary: string;
  result: unknown;
  durationMs: number;
  createdAt: string;
}

export interface RunnerLogRow {
  id: string;
  sessionId: string;
  runId: string | null;
  runnerId: string;
  ok: boolean;
  summary: string;
  output: unknown;
  durationMs: number;
  createdAt: string;
}

export interface V3State {
  now: string;
  runs: RunRow[];
  activeRunId: string;
  stepStates: StepStateRow[];
  checks: CheckResultRow[];
  confirmations: ConfirmationRow[];
  defects: DefectRow[];
  actionLogs: ActionLogRow[];
  runnerLogs: RunnerLogRow[];
}

export interface VerificationEvidence {
  label: string;
  target: string;
  httpStatus: number | null;
  summary: string;
}

export interface VerificationResult {
  checkId: string;
  status: "PASSED" | "FAILED" | "BLOCKED" | "NOT_VERIFIED";
  observed: string[];
  expected: string[];
  reason: string | null;
  fixHint: string | null;
  checkedAt: string;
  evidence: VerificationEvidence[];
  resultId?: string;
}

export interface PreflightResult {
  actionId: string;
  ok: boolean;
  checks: Array<{ code: string; label: string; ok: boolean; detail: string }>;
  checkedAt: string;
}

export interface PreviewResult {
  actionId: string;
  ok: boolean;
  mutates: boolean;
  plane: string;
  requiresConfirmation: boolean;
  confirmPhrase: string | null;
  summary: string;
  preview: unknown;
}

export interface RunActionResponse {
  actionId: string;
  ok: boolean;
  result?: Record<string, unknown>;
  didForYou: string[];
  error?: { step: string; code: string; message: string };
  verification?: VerificationResult | null;
  logId: string;
  durationMs: number;
  cleanup: string;
}

export interface RunnerPreflight {
  runnerId: string;
  ok: boolean;
  checks: Array<{ code: string; label: string; ok: boolean; detail: string }>;
  checkedAt: string;
}

export interface RunnerRunResponse {
  runnerId: string;
  ok: boolean;
  exitCode: number | null;
  durationMs: number;
  output: { summary: string; stdout: string; stderr: string; details?: unknown };
  error?: { code: string; message: string };
  logId: string;
}

export class UatApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details?: unknown;
  constructor(status: number, code: string, message: string, details?: unknown) {
    super(message);
    this.name = "UatApiError";
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

let csrfToken = "";
let bootstrapped: Promise<void> | null = null;

async function ensureBootstrap(): Promise<void> {
  if (csrfToken) return;
  if (!bootstrapped) {
    bootstrapped = (async () => {
      const res = await fetch("/api/bootstrap", { headers: { accept: "application/json" } });
      const text = await res.text();
      let body: any = null;
      try {
        body = text ? JSON.parse(text) : null;
      } catch {
        body = null;
      }
      if (!res.ok) {
        throw new UatApiError(res.status, body?.code ?? `HTTP_${res.status}`, body?.message ?? "Bootstrap failed.");
      }
      csrfToken = typeof body?.csrfToken === "string" ? body.csrfToken : "";
      if (!csrfToken) throw new UatApiError(500, "BOOTSTRAP_FAILED", "Bootstrap did not return a CSRF token.");
    })().finally(() => {
      bootstrapped = null;
    });
  }
  await bootstrapped;
}

export async function api<T>(
  method: string,
  path: string,
  body?: unknown,
  options: { rawText?: boolean } = {},
): Promise<T> {
  await ensureBootstrap();
  const headers: Record<string, string> = { accept: "application/json" };
  if (method !== "GET" && method !== "HEAD" && csrfToken) headers["x-pg-uat-csrf"] = csrfToken;
  const init: RequestInit = { method, headers, credentials: "same-origin" };
  if (body !== undefined) {
    headers["content-type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  const res = await fetch(path, init);
  if (options.rawText) return (await res.text()) as unknown as T;
  const text = await res.text();
  let parsed: any = null;
  try {
    parsed = text ? JSON.parse(text) : null;
  } catch {
    parsed = null;
  }
  if (!res.ok) {
    throw new UatApiError(
      res.status,
      parsed?.code ?? `HTTP_${res.status}`,
      parsed?.message ?? `Request failed with HTTP ${res.status}.`,
      parsed?.details,
    );
  }
  return parsed as T;
}

export function fetchV3State(): Promise<V3State> {
  return api<V3State>("GET", "/api/v3/state");
}

export interface RunDetail {
  run: RunRow;
  stepStates: StepStateRow[];
  checks: CheckResultRow[];
  confirmations: ConfirmationRow[];
  defects: DefectRow[];
}

export function fetchRunState(runId: string): Promise<RunDetail> {
  return api<RunDetail>("GET", `/api/v3/runs/${encodeURIComponent(runId)}`);
}

export function createRun(mode: RunRow["mode"], name: string): Promise<{ run: RunRow }> {
  return api<{ run: RunRow }>("POST", "/api/v3/runs", { mode, name });
}

export function activateRun(runId: string): Promise<{ run: RunRow }> {
  return api<{ run: RunRow }>("POST", `/api/v3/runs/${encodeURIComponent(runId)}/activate`, {});
}

export function deleteRun(runId: string): Promise<{ ok: boolean }> {
  return api<{ ok: boolean }>("DELETE", `/api/v3/runs/${encodeURIComponent(runId)}`);
}

export function resetRun(runId: string): Promise<{ ok: boolean; runId: string }> {
  return api<{ ok: boolean; runId: string }>("POST", `/api/v3/runs/${encodeURIComponent(runId)}/reset`, {});
}

export function setStepStatus(
  runId: string,
  stepId: string,
  status: StepStateRow["status"],
  notes = "",
): Promise<{ stepState: StepStateRow }> {
  return api<{ stepState: StepStateRow }>(
    "PUT",
    `/api/v3/runs/${encodeURIComponent(runId)}/steps/${encodeURIComponent(stepId)}/status`,
    { status, notes },
  );
}

export function setConfirmation(
  runId: string,
  stepId: string,
  confirmationId: string,
  checked: boolean,
): Promise<{ confirmation: ConfirmationRow }> {
  return api<{ confirmation: ConfirmationRow }>(
    "PUT",
    `/api/v3/runs/${encodeURIComponent(runId)}/steps/${encodeURIComponent(stepId)}/confirmations/${encodeURIComponent(confirmationId)}`,
    { checked },
  );
}

export function runStepCheck(
  runId: string,
  stepId: string,
  checkId: string,
  params: Record<string, string> = {},
): Promise<VerificationResult> {
  return api<VerificationResult>(
    "POST",
    `/api/v3/runs/${encodeURIComponent(runId)}/steps/${encodeURIComponent(stepId)}/checks/${encodeURIComponent(checkId)}/run`,
    { params },
  );
}

export function createDefect(
  runId: string,
  input: {
    stepId?: string | null;
    title: string;
    severity?: DefectRow["severity"];
    reproNotes?: string;
    expectedBehavior?: string;
    actualBehavior?: string;
  },
): Promise<{ defect: DefectRow }> {
  return api<{ defect: DefectRow }>("POST", `/api/v3/runs/${encodeURIComponent(runId)}/defects`, input);
}

export function datalabPreflight(
  actionId: string,
  params: Record<string, unknown>,
): Promise<PreflightResult> {
  return api<PreflightResult>(
    "POST",
    `/api/v3/datalab/actions/${encodeURIComponent(actionId)}/preflight`,
    { params },
  );
}

export function datalabPreview(
  actionId: string,
  params: Record<string, unknown>,
): Promise<PreviewResult> {
  return api<PreviewResult>(
    "POST",
    `/api/v3/datalab/actions/${encodeURIComponent(actionId)}/preview`,
    { params },
  );
}

export function datalabRun(
  actionId: string,
  params: Record<string, unknown>,
  confirmPhrase?: string,
): Promise<RunActionResponse> {
  return api<RunActionResponse>(
    "POST",
    `/api/v3/datalab/actions/${encodeURIComponent(actionId)}/run`,
    confirmPhrase === undefined ? { params } : { params, confirmPhrase },
  );
}

export function runnerPreflight(runnerId: string): Promise<RunnerPreflight> {
  return api<RunnerPreflight>("POST", `/api/v3/runners/${encodeURIComponent(runnerId)}/preflight`, {});
}

export function runnerRun(runnerId: string, confirmPhrase?: string): Promise<RunnerRunResponse> {
  return api<RunnerRunResponse>(
    "POST",
    `/api/v3/runners/${encodeURIComponent(runnerId)}/run`,
    confirmPhrase === undefined ? {} : { confirmPhrase },
  );
}

export interface EnvironmentDiagnostics {
  probes: Array<{ id: string; label: string; url: string; kind: string; ok: boolean; status: number | null; detail: string }>;
  environment: Record<string, unknown>;
  links: Record<string, string>;
}

export function fetchEnvironment(): Promise<EnvironmentDiagnostics> {
  return api<EnvironmentDiagnostics>("GET", "/api/v3/environment");
}
