// UAT Studio v3.2 run state, checks, confirmations, defects, environment diagnostics and exports.
import fs from "node:fs";
import path from "node:path";
import { HttpError, json, readJsonBody, securityHeaders } from "../http.ts";
import type { StoredSession, UatStore } from "../store.ts";
import { STEP_BY_ID, STEPS, CHAPTERS } from "../../catalog/path.ts";
import { COVERAGE_TABS } from "../../catalog/coverage.ts";
import { getStepContent } from "../../catalog/content/index.ts";
import { computeGateSummary } from "../../catalog/gate.ts";
import { ALL_VERIFIER_SPECS } from "../../catalog/verifiers.ts";
import { V3_VERIFIER_SPECS } from "../../catalog/verifiers-v3.ts";
import {
  PARAMS_BY_CHECK,
  runVerifier,
} from "../verifiers/registry.ts";
import {
  V3_PARAMS_BY_CHECK,
  runV3Verifier,
} from "../verifiers/v3-registry.ts";
import { createServerReadOnlyClients } from "../product-client.ts";
import { getLastPreparedLinkKey } from "../datalab/actions.ts";
import { redactString } from "../redact.ts";
import { apiBase, portalBase, type ApiPlane, type PortalKind } from "../credentials.ts";
import type { RunMode, StepStatus, DefectSeverity } from "../../catalog/types.ts";

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const RUN_MODES: RunMode[] = ["LOCAL", "STAGING", "PRE-PROD-RC"];
const STEP_STATUSES: StepStatus[] = ["not_started", "in_progress", "passed", "failed", "blocked"];
const DEFECT_SEVERITIES: DefectSeverity[] = ["LOW", "MEDIUM", "HIGH", "CRITICAL"];

function runState(store: UatStore, sessionId: string, runId: string) {
  return {
    runId,
    stepStates: store.listV3StepStates(sessionId, runId),
    checks: store.listV3Checks(sessionId, runId),
    confirmations: store.listV3Confirmations(sessionId, runId),
    defects: store.listV3Defects(sessionId, runId),
  };
}

function validateRunOwned(store: UatStore, sessionId: string, runId: string): void {
  const owned = store.listV3Runs(sessionId).some((run) => run.id === runId);
  if (!owned) throw new HttpError(404, "RUN_NOT_FOUND", "Unknown run for this session.");
}

function parseStepParams(checkId: string, body: unknown): Record<string, string> {
  if (!isPlainObject(body)) {
    throw new HttpError(400, "INVALID_PARAMS", "Invalid parameter: body.");
  }
  for (const key of Object.keys(body)) {
    if (key !== "params") throw new HttpError(400, "INVALID_PARAMS", `Invalid parameter: ${key}.`);
  }
  const rawParams = body.params;
  if (rawParams === undefined) return {};
  if (!isPlainObject(rawParams)) throw new HttpError(400, "INVALID_PARAMS", "Invalid parameter: params.");
  const allowed = new Set([
    ...(PARAMS_BY_CHECK[checkId]?.allowed ?? []),
    ...(V3_PARAMS_BY_CHECK[checkId]?.allowed ?? []),
  ]);
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(rawParams)) {
    if (!allowed.has(key)) throw new HttpError(400, "INVALID_PARAMS", `Invalid parameter: ${key}.`);
    if (typeof value !== "string" || value.length > 256) {
      throw new HttpError(400, "INVALID_PARAMS", `Invalid parameter: ${key}.`);
    }
    params[key] = value;
  }
  return params;
}

interface ProbeTlsOptions {
  ca?: string;
  cert?: string;
  key?: string;
  rejectUnauthorized?: boolean;
}

function readCredentialText(name: string): string | null {
  const dir = process.env.CREDENTIALS_DIRECTORY?.trim();
  if (!dir) return null;
  try {
    const file = path.join(dir, name);
    if (!fs.statSync(file).isFile()) return null;
    const value = fs.readFileSync(file, "utf8");
    return value.length > 0 ? value : null;
  } catch {
    return null;
  }
}

async function probeUrl(
  url: string,
  options: { allowSelfSigned?: boolean; tls?: ProbeTlsOptions } = {},
): Promise<{
  ok: boolean;
  status: number | null;
  detail: string;
}> {
  const init: RequestInit & { tls?: ProbeTlsOptions } = {
    method: "GET",
    redirect: "manual",
    signal: AbortSignal.timeout(2500),
    headers: { accept: "application/json,text/html;q=0.8,*/*;q=0.5" },
  };
  if (options.tls) init.tls = { rejectUnauthorized: true, ...options.tls };
  else if (options.allowSelfSigned) init.tls = { rejectUnauthorized: false };
  try {
    const res = await fetch(url, init);
    return {
      ok: res.status >= 200 && res.status < 500,
      status: res.status,
      detail: `HTTP ${res.status}`,
    };
  } catch (error) {
    return {
      ok: false,
      status: null,
      detail: redactString(error instanceof Error ? error.message : String(error)).slice(0, 200),
    };
  }
}

/** The object-storage vault is mTLS-only: present the Live client identity delivered by systemd. */
async function probeObjectStorage(baseUrl: string): Promise<{
  ok: boolean;
  status: number | null;
  detail: string;
}> {
  const root = baseUrl.replace(/\/+$/, "");
  const url = `${root}/v1/health`;
  let tls: ProbeTlsOptions | undefined;
  if (/^https:\/\//i.test(root)) {
    const cert = readCredentialText("obj-live-client-cert");
    const key = readCredentialText("obj-live-client-key");
    const ca = readCredentialText("tls-ca");
    if (cert && key) {
      tls = { cert, key, rejectUnauthorized: Boolean(ca), ...(ca ? { ca } : {}) };
    } else {
      tls = { rejectUnauthorized: false };
    }
  }
  const init: RequestInit & { tls?: ProbeTlsOptions } = {
    method: "GET",
    redirect: "manual",
    signal: AbortSignal.timeout(2500),
    headers: { accept: "application/json" },
  };
  if (tls) init.tls = tls;
  try {
    const res = await fetch(url, init);
    let healthOk = res.status === 200;
    let detail = `HTTP ${res.status}`;
    try {
      const payload = (await res.json()) as { ok?: unknown; mode?: unknown } | null;
      if (isPlainObject(payload) && typeof payload.ok === "boolean") {
        healthOk = res.status === 200 && payload.ok === true;
        detail = healthOk
          ? `health ok${typeof payload.mode === "string" ? ` (${payload.mode})` : ""}`
          : `health not ok (HTTP ${res.status})`;
      }
    } catch {
      // Non-JSON body: keep the HTTP-only detail.
    }
    return { ok: healthOk, status: res.status, detail };
  } catch (error) {
    return {
      ok: false,
      status: null,
      detail: redactString(error instanceof Error ? error.message : String(error)).slice(0, 200),
    };
  }
}

async function environmentDiagnostics(): Promise<Record<string, unknown>> {
  const apiPlanes: Array<{ key: ApiPlane; label: string; path: string }> = [
    { key: "admin", label: "Admin edge API", path: "/health" },
    { key: "merchant", label: "Merchant edge API", path: "/health" },
    { key: "checkout", label: "Checkout edge API", path: "/health" },
  ];
  const portalKinds: Array<{ key: PortalKind; label: string; path: string; allowSelfSigned?: boolean }> = [
    { key: "admin", label: "Admin portal", path: "/" },
    { key: "merchant", label: "Merchant portal", path: "/" },
    { key: "checkout", label: "Checkout portal", path: "/" },
    { key: "fakeRails", label: "Fake Rails portal", path: "/health", allowSelfSigned: true },
  ];
  const pending: Array<Promise<Record<string, unknown>>> = [];
  for (const item of apiPlanes) {
    const base = apiBase(item.key);
    pending.push(
      probeUrl(`${base}${item.path}`).then((result) => ({
        id: `api-${item.key}`,
        label: item.label,
        url: base,
        kind: "api",
        ...result,
      })),
    );
  }
  for (const item of portalKinds) {
    const base = portalBase(item.key);
    pending.push(
      probeUrl(`${base}${item.path}`, { allowSelfSigned: item.allowSelfSigned }).then((result) => ({
        id: `portal-${item.key}`,
        label: item.label,
        url: base,
        kind: "portal",
        ...result,
      })),
    );
  }
  const objectStorageUrl = process.env.UAT_RUNNER_OBJECT_STORAGE_URL?.trim();
  if (objectStorageUrl) {
    pending.push(
      probeObjectStorage(objectStorageUrl).then((result) => ({
        id: "object-storage",
        label: "Object storage daemon",
        url: objectStorageUrl,
        kind: "daemon",
        ...result,
      })),
    );
  }
  // Run every probe concurrently: a down host cannot stall the response past Bun's idle timeout.
  const probes = await Promise.all(pending);
  const safeProbes = probes.map((entry) => ({
    ...entry,
    url: typeof entry.url === "string" ? redactString(entry.url) : entry.url,
  }));
  return {
    probes: safeProbes,
    environment: {
      deploymentEnv: process.env.UAT_RUNNER_DEPLOYMENT_ENV ?? process.env.NODE_ENV ?? "unknown",
      testingServer: process.env.UAT_RUNNER_TESTING_SERVER === "true",
      sandboxDatabaseConfigured: Boolean(process.env.UAT_SANDBOX_DATABASE_URL || process.env.CREDENTIALS_DIRECTORY),
      coreBinConfigured: Boolean(process.env.UAT_CORE_BIN),
      pgctlBinConfigured: Boolean(process.env.UAT_PGCTL_BIN),
    },
    links: {
      adminPortal: portalBase("admin"),
      merchantPortal: portalBase("merchant"),
      checkoutPortal: portalBase("checkout"),
      fakeRailsPortal: portalBase("fakeRails"),
    },
    chapters: CHAPTERS.length,
    steps: STEPS.length,
    coverageTabs: COVERAGE_TABS.length,
  };
}

function csvEscape(value: unknown): string {
  const raw = String(value ?? "");
  // Neutralize spreadsheet formula prefixes (CWE-1236) while keeping plain text readable.
  const safe = /^[=+\-@\t\r]/.test(raw) ? `'${raw}` : raw;
  return /[",\r\n]/.test(safe) ? `"${safe.replaceAll('"', '""')}"` : safe;
}

function renderExport(store: UatStore, sessionId: string, format: string): {
  contentType: string;
  filename: string;
  body: string;
} {
  const active = store.getActiveV3Run(sessionId) ?? store.ensureActiveV3Run(sessionId, "LOCAL");
  const state = runState(store, sessionId, active.id);
  const gate = computeGateSummary({
    stepStates: state.stepStates,
    checks: state.checks,
    confirmations: state.confirmations,
    defects: state.defects,
  });
  const actions = store.listV3Actions(sessionId, 200).filter((row) => row.runId === active.id);
  const runnerLogs = store.listV3RunnerLogs(sessionId, 200).filter((row) => row.runId === active.id);
  if (format === "json") {
    return {
      contentType: "application/json; charset=utf-8",
      filename: `uat-go-live-signoff-${active.mode.toLowerCase()}.json`,
      body: JSON.stringify(
        {
          generatedAt: new Date().toISOString(),
          run: active,
          summary: {
            chapters: CHAPTERS.length,
            steps: STEPS.length,
            authoredSteps: gate.authoredSteps,
            passedSteps: gate.passedSteps,
            verifiedSteps: gate.verifiedSteps,
            totalSystemChecks: gate.totalSystemChecks,
            passedSystemChecks: gate.passedSystemChecks,
            totalConfirmations: gate.totalConfirmations,
            checkedConfirmations: gate.checkedConfirmations,
            failedSteps: state.stepStates.filter((row) => row.status === "failed").length,
            blockedSteps: state.stepStates.filter((row) => row.status === "blocked").length,
            checks: state.checks.length,
            defectsOpen: gate.openDefects,
            goLiveReady: gate.ready,
          },
          stepStates: state.stepStates,
          checks: state.checks,
          confirmations: state.confirmations,
          defects: state.defects,
          actions,
          runnerLogs,
        },
        null,
        2,
      ),
    };
  }
  if (format === "csv") {
    const lines = [
      ["record_type", "run_id", "mode", "step_id", "item_id", "status", "title_or_summary", "timestamp"]
        .map(csvEscape)
        .join(","),
    ];
    for (const row of state.stepStates) {
      lines.push(
        ["step_state", active.id, active.mode, row.stepId, "", row.status, row.notes, row.updatedAt]
          .map(csvEscape)
          .join(","),
      );
    }
    for (const row of state.checks) {
      lines.push(
        ["check", active.id, active.mode, row.stepId, row.checkId, row.status, row.checkId, row.checkedAt]
          .map(csvEscape)
          .join(","),
      );
    }
    for (const row of state.defects) {
      lines.push(
        [
          "defect",
          active.id,
          active.mode,
          row.stepId ?? "",
          row.severity,
          row.status,
          row.title,
          row.updatedAt,
        ]
          .map(csvEscape)
          .join(","),
      );
    }
    return {
      contentType: "text/csv; charset=utf-8",
      filename: `uat-go-live-signoff-${active.mode.toLowerCase()}.csv`,
      body: lines.join("\n"),
    };
  }
  const lines: string[] = [
    `# Go-Live Sign-Off — ${active.name}`,
    "",
    `- Generated: ${new Date().toISOString()}`,
    `- Run: ${active.id}`,
    `- Mode: ${active.mode}`,
    `- Chapters: ${CHAPTERS.length}; starting steps: ${STEPS.length}`,
    `- Go-Live Gate: ${gate.ready ? "READY for sign-off" : "BLOCKED — not ready for sign-off"}`,
    `- Authored steps: ${gate.authoredSteps}/${gate.totalSteps}`,
    `- Steps verified: ${gate.verifiedSteps}/${gate.totalSteps} (manual passed: ${gate.passedSteps})`,
    `- System checks passed: ${gate.passedSystemChecks}/${gate.totalSystemChecks}`,
    `- Confirmations checked: ${gate.checkedConfirmations}/${gate.totalConfirmations}`,
    `- Failed steps: ${state.stepStates.filter((row) => row.status === "failed").length}`,
    `- Blocked steps: ${state.stepStates.filter((row) => row.status === "blocked").length}`,
    `- Check runs recorded: ${state.checks.length}`,
    `- Open defects: ${gate.openDefects}`,
    "",
    "## Step status",
    "",
  ];
  for (const step of STEPS) {
    const stateRow = state.stepStates.find((row) => row.stepId === step.id);
    lines.push(`- ${step.id} — ${step.title}: **${stateRow?.status ?? "not_started"}**`);
  }
  lines.push("", "## Defects", "");
  if (state.defects.length === 0) lines.push("No defects logged.");
  for (const defect of state.defects) {
    lines.push(
      `- [${defect.severity}] ${defect.status} — ${defect.title}${defect.stepId ? ` (${defect.stepId})` : ""}`,
    );
  }
  lines.push("", "## Data Lab and runner activity", "");
  if (actions.length === 0 && runnerLogs.length === 0) lines.push("No activity recorded for this run.");
  for (const action of actions) {
    lines.push(`- Data Lab ${action.actionId}: ${action.ok ? "ok" : "failed"} — ${action.summary}`);
  }
  for (const log of runnerLogs) {
    lines.push(`- Runner ${log.runnerId}: ${log.ok ? "ok" : "failed"} — ${log.summary}`);
  }
  return {
    contentType: "text/markdown; charset=utf-8",
    filename: `uat-go-live-signoff-${active.mode.toLowerCase()}.md`,
    body: `${lines.join("\n")}\n`,
  };
}

export async function handleV3StateRequest(
  req: Request,
  method: string,
  pathname: string,
  url: URL,
  session: StoredSession,
  store: UatStore,
): Promise<Response | null> {
  if (!pathname.startsWith("/api/v3/")) return null;

  if (pathname === "/api/v3/state" && method === "GET") {
    const active = store.ensureActiveV3Run(session.id, "LOCAL");
    return json(req, {
      now: new Date().toISOString(),
      runs: store.listV3Runs(session.id),
      activeRunId: active.id,
      ...runState(store, session.id, active.id),
      actionLogs: store.listV3Actions(session.id, 100),
      runnerLogs: store.listV3RunnerLogs(session.id, 100),
    });
  }

  if (pathname === "/api/v3/environment" && method === "GET") {
    return json(req, await environmentDiagnostics());
  }

  if (pathname === "/api/v3/signoff/export" && method === "GET") {
    const format = (url.searchParams.get("format") ?? "markdown").toLowerCase();
    if (!["markdown", "md", "json", "csv"].includes(format)) {
      throw new HttpError(400, "INVALID_REQUEST", "format must be markdown, json or csv.");
    }
    const rendered = renderExport(store, session.id, format === "md" ? "markdown" : format);
    return new Response(rendered.body, {
      status: 200,
      headers: securityHeaders({
        "Content-Type": rendered.contentType,
        "Content-Disposition": `attachment; filename="${rendered.filename}"`,
      }),
    });
  }

  if (pathname === "/api/v3/runs") {
    if (method === "GET") return json(req, { runs: store.listV3Runs(session.id) });
    if (method === "POST") {
      const body = await readJsonBody(req, 4096);
      if (!isPlainObject(body)) throw new HttpError(400, "INVALID_REQUEST", "Request body must be a JSON object.");
      for (const key of Object.keys(body)) {
        if (key !== "mode" && key !== "name") throw new HttpError(400, "INVALID_REQUEST", "Unknown body field.");
      }
      const mode = body.mode === undefined ? "LOCAL" : body.mode;
      if (typeof mode !== "string" || !RUN_MODES.includes(mode as RunMode)) {
        throw new HttpError(400, "INVALID_REQUEST", "mode must be LOCAL, STAGING or PRE-PROD-RC.");
      }
      if (body.name !== undefined && typeof body.name !== "string") {
        throw new HttpError(400, "INVALID_REQUEST", "name must be a string.");
      }
      const run = store.createV3Run(session.id, { mode: mode as RunMode, name: body.name as string | undefined });
      return json(req, { run }, 201);
    }
    return null;
  }

  const runMatch = /^\/api\/v3\/runs\/([^/]+)(?:\/(activate|reset))?$/.exec(pathname);
  if (runMatch) {
    let runId: string;
    try {
      runId = decodeURIComponent(runMatch[1] ?? "");
    } catch {
      throw new HttpError(400, "INVALID_REQUEST", "Invalid run id.");
    }
    const action = runMatch[2];
    if (!action && method === "GET") {
      validateRunOwned(store, session.id, runId);
      const run = store.listV3Runs(session.id).find((entry) => entry.id === runId);
      return json(req, { run, ...runState(store, session.id, runId) });
    }
    if (action === "activate" && method === "POST") {
      return json(req, { run: store.activateV3Run(session.id, runId) });
    }
    if (action === "reset" && method === "POST") {
      store.resetV3Run(session.id, runId);
      return json(req, { ok: true, runId });
    }
    if (!action && method === "DELETE") {
      const deleted = store.deleteV3Run(session.id, runId);
      if (!deleted) throw new HttpError(404, "RUN_NOT_FOUND", "Unknown run for this session.");
      return json(req, { ok: true });
    }
    return null;
  }

  const stepMatch = /^\/api\/v3\/runs\/([^/]+)\/steps\/([^/]+)\/(status|checks|confirmations)(?:\/([^/]+)(?:\/(run))?)?$/.exec(
    pathname,
  );
  if (stepMatch) {
    let runId: string;
    let stepId: string;
    let tail: string;
    try {
      runId = decodeURIComponent(stepMatch[1] ?? "");
      stepId = decodeURIComponent(stepMatch[2] ?? "");
      tail = decodeURIComponent(stepMatch[4] ?? "");
    } catch {
      throw new HttpError(400, "INVALID_REQUEST", "Invalid route parameter.");
    }
    if (!STEP_BY_ID.has(stepId)) throw new HttpError(404, "STEP_NOT_FOUND", "Unknown step id.");
    validateRunOwned(store, session.id, runId);
    const kind = stepMatch[3];
    const content = getStepContent(stepId);
    if (!content && kind !== "status") {
      throw new HttpError(409, "STEP_NOT_AUTHORED", "This step has no walkthrough yet.");
    }

    if (kind === "status" && method === "PUT") {
      const body = await readJsonBody(req, 4096);
      if (!isPlainObject(body)) throw new HttpError(400, "INVALID_REQUEST", "Request body must be a JSON object.");
      for (const key of Object.keys(body)) {
        if (key !== "status" && key !== "notes") throw new HttpError(400, "INVALID_REQUEST", "Unknown body field.");
      }
      if (typeof body.status !== "string" || !STEP_STATUSES.includes(body.status as StepStatus)) {
        throw new HttpError(400, "INVALID_REQUEST", "status is invalid.");
      }
      if (body.notes !== undefined && typeof body.notes !== "string") {
        throw new HttpError(400, "INVALID_REQUEST", "notes must be a string.");
      }
      if (!content && body.status === "passed") {
        throw new HttpError(409, "STEP_NOT_AUTHORED", "A pending walkthrough cannot pass.");
      }
      const row = store.setV3StepStatus(session.id, runId, stepId, body.status as StepStatus, body.notes as string | undefined);
      return json(req, { stepState: row });
    }

    if (kind === "confirmations" && stepMatch[5] === undefined && method === "PUT") {
      if (!tail) throw new HttpError(400, "INVALID_REQUEST", "Missing confirmation id.");
      if (!content?.confirmations.some(({ id }) => id === tail) &&
          !content?.checks.some((check) => check.kind !== "system" && check.id === tail)) {
        throw new HttpError(404, "CONFIRMATION_NOT_FOUND", "Unknown confirmation for this step.");
      }
      const body = await readJsonBody(req, 2048);
      if (!isPlainObject(body) || typeof body.checked !== "boolean") {
        throw new HttpError(400, "INVALID_REQUEST", "Body must contain boolean checked.");
      }
      const row = store.setV3Confirmation(session.id, runId, stepId, tail, body.checked);
      return json(req, { confirmation: row });
    }

    if (kind === "checks" && stepMatch[5] === "run" && method === "POST") {
      const checkId = tail;
      if (!content?.checks.some((check) => check.kind === "system" && check.verifierId === checkId) ||
          !ALL_VERIFIER_SPECS[checkId]) throw new HttpError(404, "VERIFIER_NOT_FOUND", "Unknown verifier check.");
      const body = await readJsonBody(req, 8192);
      const params = parseStepParams(checkId, body);
      const clients = createServerReadOnlyClients();
      const ctx = {
        clients,
        lastPreparedLinkKey: getLastPreparedLinkKey(session.id),
        now: new Date(),
      };
      const result = V3_VERIFIER_SPECS[checkId]
        ? await runV3Verifier(checkId, params, ctx)
        : await runVerifier(checkId, params, ctx);
      store.recordVerification({
        sessionId: session.id,
        checkId,
        status: result.status,
        observed: result.observed,
        checkedAt: result.checkedAt,
      });
      const resultId = store.recordV3Check(session.id, runId, {
        stepId,
        checkId,
        status: result.status,
        observed: result,
        checkedAt: result.checkedAt,
      });
      return json(req, { ...result, resultId });
    }
  }

  const defectsMatch = /^\/api\/v3\/runs\/([^/]+)\/defects$/.exec(pathname);
  if (defectsMatch) {
    let runId: string;
    try {
      runId = decodeURIComponent(defectsMatch[1] ?? "");
    } catch {
      throw new HttpError(400, "INVALID_REQUEST", "Invalid run id.");
    }
    validateRunOwned(store, session.id, runId);
    if (method === "GET") return json(req, { defects: store.listV3Defects(session.id, runId) });
    if (method === "POST") {
      const body = await readJsonBody(req, 16384);
      if (!isPlainObject(body)) throw new HttpError(400, "INVALID_REQUEST", "Request body must be a JSON object.");
      for (const key of Object.keys(body)) {
        if (!["stepId", "title", "severity", "status", "reproNotes", "expectedBehavior", "actualBehavior"].includes(key)) {
          throw new HttpError(400, "INVALID_REQUEST", "Unknown body field.");
        }
      }
      if (typeof body.title !== "string") throw new HttpError(400, "INVALID_REQUEST", "title is required.");
      if (body.stepId !== undefined && body.stepId !== null && (typeof body.stepId !== "string" || !STEP_BY_ID.has(body.stepId))) {
        throw new HttpError(400, "INVALID_REQUEST", "stepId is invalid.");
      }
      if (body.severity !== undefined && (typeof body.severity !== "string" || !DEFECT_SEVERITIES.includes(body.severity as DefectSeverity))) {
        throw new HttpError(400, "INVALID_REQUEST", "severity is invalid.");
      }
      try {
        const defect = store.createV3Defect(session.id, runId, {
          stepId: (body.stepId as string | null | undefined) ?? null,
          title: body.title,
          severity: body.severity as DefectSeverity | undefined,
          reproNotes: typeof body.reproNotes === "string" ? body.reproNotes : undefined,
          expectedBehavior: typeof body.expectedBehavior === "string" ? body.expectedBehavior : undefined,
          actualBehavior: typeof body.actualBehavior === "string" ? body.actualBehavior : undefined,
        });
        return json(req, { defect }, 201);
      } catch (error) {
        throw new HttpError(400, "INVALID_REQUEST", error instanceof Error ? error.message : "Unable to create defect.");
      }
    }
  }

  return null;
}
