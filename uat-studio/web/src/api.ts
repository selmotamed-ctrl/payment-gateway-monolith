import type {
  CheckKind,
  DataActionCategory,
  DataLabAction,
  EvolutionCoverageItem,
  KnownBugItem,
  PortalId,
  PortalRouteCoverageItem,
  RustDeviationItem,
  RustParityStatus,
  SafeguardCoverageItem,
  StackProfile,
  StepVerdict,
  StoryAct,
  TranscriptCoverageItem,
  UatCatalogSummary,
  UatStep,
  WorkerCoverageItem,
} from "../../catalog/types.ts";

export type {
  CheckKind,
  DataActionCategory,
  DataLabAction,
  EvolutionCoverageItem,
  KnownBugItem,
  PortalId,
  PortalRouteCoverageItem,
  RustDeviationItem,
  RustParityStatus,
  SafeguardCoverageItem,
  StackProfile,
  StepVerdict,
  StoryAct,
  TranscriptCoverageItem,
  UatCatalogSummary,
  UatStep,
  WorkerCoverageItem,
};

export interface ServiceUrls {
  adminFront: string;
  merchantFront: string;
  checkoutFront: string;
  fakeRailsFront: string;
  adminApi: string;
  merchantApi: string;
  checkoutApi: string;
  fakeRailsApi: string;
  coreLive: string;
  coreSandbox: string;
  objectStorage: string;
  backupDaemon: string;
  maildev: string;
  postgresHost: string;
  postgresPort: number;
  redisHost: string;
  redisPort: number;
}

export const DEFAULT_SERVICE_URLS: ServiceUrls = {
  adminFront: "http://localhost:5101",
  merchantFront: "http://localhost:5102",
  checkoutFront: "http://localhost:5103",
  fakeRailsFront: "http://localhost:5104",
  adminApi: "http://127.0.0.1:4101",
  merchantApi: "http://127.0.0.1:4102",
  checkoutApi: "http://127.0.0.1:4103",
  fakeRailsApi: "http://127.0.0.1:4104",
  coreLive: "https://127.0.0.1:4000",
  coreSandbox: "https://127.0.0.1:4005",
  objectStorage: "https://127.0.0.1:4095",
  backupDaemon: "https://127.0.0.1:4090",
  maildev: "http://127.0.0.1:1080",
  postgresHost: "127.0.0.1",
  postgresPort: 5432,
  redisHost: "127.0.0.1",
  redisPort: 6379,
};

export interface UatCatalog {
  summary: UatCatalogSummary;
  acts: StoryAct[];
  dataActions: DataLabAction[];
  workers: WorkerCoverageItem[];
  transcripts: TranscriptCoverageItem[];
  safeguards: SafeguardCoverageItem[];
  knownBugs: KnownBugItem[];
  rustDeviations: RustDeviationItem[];
  portalRoutes: PortalRouteCoverageItem[];
  evolution: EvolutionCoverageItem[];
  appendOnlyTables?: string[];
}

export interface UatRun {
  id: string;
  name: string;
  stackProfile: StackProfile;
  testerName: string;
  environmentLabel?: string;
  notes?: string;
  serviceUrls: ServiceUrls;
  createdAt: string;
  updatedAt: string;
}

export interface StepState {
  stepId: string;
  verdict: StepVerdict;
  observedResult: string;
  notes: string;
  evidence?: string;
  updatedAt?: string;
  checks: Record<string, boolean>;
}

export type DefectSeverity = "CRITICAL" | "HIGH" | "MEDIUM" | "LOW";
export type DefectStatus = "OPEN" | "IN_PROGRESS" | "FIXED" | "WONT_FIX" | "VERIFIED";
export type DefectStack = "BACKEND" | "FRONTEND" | "BOTH";

export interface UatDefect {
  id: string;
  runId: string;
  stepId?: string | null;
  title: string;
  severity: DefectSeverity;
  status: DefectStatus;
  stack: DefectStack;
  description: string;
  expectedBehavior?: string;
  actualBehavior?: string;
  createdAt: string;
  updatedAt: string;
}

export interface RunProgress {
  run: UatRun;
  steps: Record<string, StepState>;
  defects: UatDefect[];
}

export interface ComputedRunStats {
  totalSteps: number;
  completedSteps: number;
  passed: number;
  inProgress: number;
  failed: number;
  blocked: number;
  rust501: number;
  skipped: number;
  notStarted: number;
  totalChecks: number;
  checkedCount: number;
  stepPercent: number;
  checkPercent: number;
}

export interface ProbeTargetResult {
  id: string;
  name: string;
  url: string;
  ok: boolean;
  status?: number | null;
  latencyMs: number;
  detail?: string;
  category?: string;
}

export interface ProbeReport {
  probedAt: string;
  results: ProbeTargetResult[];
  healthyCount: number;
  totalCount: number;
}

export interface DataActionLog {
  id: string;
  runId: string;
  actionId: string;
  mode: "DRY_RUN" | "EXECUTE";
  status: "SUCCESS" | "FAILED" | "PREVIEW";
  summary?: string;
  commandOrRequest?: string;
  stdout?: string;
  stderr?: string;
  exitCode?: number | null;
  durationMs?: number;
  createdAt: string;
}

export interface RunDataActionBody {
  mode: "DRY_RUN" | "EXECUTE";
  params?: Record<string, string>;
  confirmPhrase?: string;
}

export interface RunDataActionResponse {
  ok: boolean;
  mode: "DRY_RUN" | "EXECUTE";
  summary?: string;
  preview?: string;
  commandOrRequest?: string;
  stdout?: string;
  stderr?: string;
  exitCode?: number | null;
  durationMs?: number;
  error?: string;
}

export type ComparisonCategory =
  | "MATCHING_PASS"
  | "REGRESSION_IN_B"
  | "IMPROVEMENT_IN_B"
  | "EXPECTED_RUST_501"
  | "KNOWN_DEVIATION"
  | "MISMATCH"
  | "BOTH_PENDING";

export interface RunComparisonRow {
  stepId: string;
  actNumber: number;
  actTitle: string;
  stepTitle: string;
  portal: PortalId;
  rustParityStatus: RustParityStatus;
  verdictA: StepVerdict;
  verdictB: StepVerdict;
  category: ComparisonCategory;
  note?: string;
}

export interface RunComparison {
  runA: UatRun;
  runB: UatRun;
  summary: {
    totalSteps: number;
    matchingPass: number;
    regressionsInB: number;
    improvementsInB: number;
    expectedRust501: number;
    knownDeviations: number;
    mismatches: number;
    bothPending: number;
  };
  rows: RunComparisonRow[];
}

export interface CreateRunPayload {
  name: string;
  stackProfile: StackProfile;
  testerName: string;
  notes?: string;
  serviceUrls?: Partial<ServiceUrls>;
}

export interface UpdateRunPayload {
  name?: string;
  stackProfile?: StackProfile;
  testerName?: string;
  notes?: string;
  serviceUrls?: Partial<ServiceUrls>;
}

export interface UpdateStepPayload {
  verdict?: StepVerdict;
  observedResult?: string;
  notes?: string;
  evidence?: string;
}

export interface CreateDefectPayload {
  stepId?: string | null;
  title: string;
  severity: DefectSeverity;
  stack?: DefectStack;
  status?: DefectStatus;
  description: string;
  expectedBehavior?: string;
  actualBehavior?: string;
}

export interface UpdateDefectPayload {
  title?: string;
  severity?: DefectSeverity;
  stack?: DefectStack;
  status?: DefectStatus;
  description?: string;
  expectedBehavior?: string;
  actualBehavior?: string;
}

/**
 * Escape untrusted or catalog strings before inserting into HTML templates.
 */
export function esc(value: unknown): string {
  if (value === null || value === undefined) return "";
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function stripTrailingSlash(url: string): string {
  return url.replace(/\/+$/, "");
}

function deriveServerHost(urls: ServiceUrls): string {
  const candidates = [urls.adminFront, urls.adminApi, urls.merchantFront, urls.coreLive];
  for (const raw of candidates) {
    if (!raw) continue;
    try {
      const host = new URL(raw).hostname;
      if (host) return host;
    } catch {
      // ignore invalid URL
    }
  }
  return urls.postgresHost || "your-server";
}

export const RUN_TEMPLATE_KEYS = [
  "adminFront",
  "merchantFront",
  "checkoutFront",
  "fakeRailsFront",
  "adminApi",
  "merchantApi",
  "checkoutApi",
  "fakeRailsApi",
  "coreLive",
  "coreSandbox",
  "objectStorage",
  "backupDaemon",
  "maildev",
  "postgresHost",
  "postgresPort",
  "redisHost",
  "redisPort",
  "serverHost",
] as const;

/**
 * Replace `{{token}}` placeholders in catalog copy & commands with the active
 * UAT run's configured service/portal URLs so instructions always match the
 * target deployed environment (never hardcoded to localhost).
 */
export function resolveRunText(
  value: unknown,
  urls?: Partial<ServiceUrls> | null,
): string {
  if (value === null || value === undefined) return "";
  const effective: ServiceUrls = { ...DEFAULT_SERVICE_URLS, ...(urls ?? {}) };
  const map: Record<string, string> = {
    adminFront: stripTrailingSlash(effective.adminFront),
    merchantFront: stripTrailingSlash(effective.merchantFront),
    checkoutFront: stripTrailingSlash(effective.checkoutFront),
    fakeRailsFront: stripTrailingSlash(effective.fakeRailsFront),
    adminApi: stripTrailingSlash(effective.adminApi),
    merchantApi: stripTrailingSlash(effective.merchantApi),
    checkoutApi: stripTrailingSlash(effective.checkoutApi),
    fakeRailsApi: stripTrailingSlash(effective.fakeRailsApi),
    coreLive: stripTrailingSlash(effective.coreLive),
    coreSandbox: stripTrailingSlash(effective.coreSandbox),
    objectStorage: stripTrailingSlash(effective.objectStorage),
    backupDaemon: stripTrailingSlash(effective.backupDaemon),
    maildev: stripTrailingSlash(effective.maildev),
    postgresHost: String(effective.postgresHost),
    postgresPort: String(effective.postgresPort),
    redisHost: String(effective.redisHost),
    redisPort: String(effective.redisPort),
    serverHost: deriveServerHost(effective),
  };
  return String(value).replace(/\{\{([a-zA-Z0-9_]+)\}\}/g, (full, key: string) =>
    key in map ? map[key]! : full,
  );
}

/**
 * Safely render lightweight inline formatting (`code` and **bold**) after full HTML escaping.
 */
export function formatRichText(
  value: unknown,
  urls?: Partial<ServiceUrls> | null,
): string {
  const resolved = urls ? resolveRunText(value, urls) : String(value ?? "");
  const escaped = esc(resolved);
  return escaped
    .replace(/`([^`\n]+)`/g, '<code class="inline-code">$1</code>')
    .replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>");
}

/**
 * Turns a portal identifier + routePath into a clickable live URL based on the active run's serviceUrls.
 */
export function buildPortalUrl(
  urls: Partial<ServiceUrls> | undefined | null,
  portal: PortalId,
  routePath: string,
): string | null {
  const effective: ServiceUrls = { ...DEFAULT_SERVICE_URLS, ...(urls ?? {}) };
  let base: string | undefined;
  switch (portal) {
    case "admin-front":
      base = effective.adminFront;
      break;
    case "merchant-front":
      base = effective.merchantFront;
      break;
    case "checkout-front":
      base = effective.checkoutFront;
      break;
    case "fake-rails-front":
      base = effective.fakeRailsFront;
      break;
    case "companion-app":
    case "cli-backend":
      return null;
  }
  if (!base) return null;
  const trimmedBase = base.replace(/\/+$/, "");
  const cleanRoute = (routePath || "/").trim();
  if (!cleanRoute || cleanRoute === "/" || cleanRoute.startsWith("CLI")) {
    return `${trimmedBase}/`;
  }
  if (cleanRoute.startsWith("http://") || cleanRoute.startsWith("https://")) {
    return cleanRoute;
  }
  const normalizedRoute = cleanRoute.startsWith("/") ? cleanRoute : `/${cleanRoute}`;
  return `${trimmedBase}${normalizedRoute}`;
}

export function computeRunStats(catalog: UatCatalog, progress: RunProgress | null): ComputedRunStats {
  let totalSteps = 0;
  let passed = 0;
  let inProgress = 0;
  let failed = 0;
  let blocked = 0;
  let rust501 = 0;
  let skipped = 0;
  let notStarted = 0;
  let totalChecks = 0;
  let checkedCount = 0;

  for (const act of catalog.acts) {
    for (const step of act.steps) {
      totalSteps += 1;
      const st = progress?.steps?.[step.id];
      const verdict: StepVerdict = st?.verdict ?? "NOT_STARTED";
      switch (verdict) {
        case "PASSED":
          passed += 1;
          break;
        case "IN_PROGRESS":
          inProgress += 1;
          break;
        case "FAILED":
          failed += 1;
          break;
        case "BLOCKED":
          blocked += 1;
          break;
        case "RUST_501_EXPECTED":
          rust501 += 1;
          break;
        case "SKIPPED":
          skipped += 1;
          break;
        default:
          notStarted += 1;
      }

      for (const chk of step.checks) {
        totalChecks += 1;
        if (st?.checks?.[chk.id]) {
          checkedCount += 1;
        }
      }
    }
  }

  const completedSteps = passed + rust501 + skipped;
  const stepPercent = totalSteps > 0 ? Math.round((completedSteps / totalSteps) * 100) : 0;
  const checkPercent = totalChecks > 0 ? Math.round((checkedCount / totalChecks) * 100) : 0;

  return {
    totalSteps,
    completedSteps,
    passed,
    inProgress,
    failed,
    blocked,
    rust501,
    skipped,
    notStarted,
    totalChecks,
    checkedCount,
    stepPercent,
    checkPercent,
  };
}

export function flattenSteps(catalog: UatCatalog): UatStep[] {
  const out: UatStep[] = [];
  for (const act of catalog.acts) {
    for (const step of act.steps) {
      out.push(step);
    }
  }
  return out;
}

class ApiError extends Error {
  status: number;
  outputText?: string;
  constructor(message: string, status: number, outputText?: string) {
    super(message);
    this.status = status;
    this.outputText = outputText;
  }
}

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    ...init,
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
  });

  const text = await res.text();
  let data: unknown = undefined;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { message: text };
    }
  }

  if (!res.ok) {
    const obj = typeof data === "object" && data !== null ? (data as Record<string, unknown>) : null;
    const errMsg =
      (obj && ("error" in obj || "message" in obj)
        ? String(obj.error ?? obj.message)
        : `HTTP ${res.status}`) || `HTTP ${res.status}`;
    const outputText = obj && typeof obj.outputText === "string" ? obj.outputText : undefined;
    throw new ApiError(errMsg, res.status, outputText);
  }

  return data as T;
}

const STACK_PROFILES: readonly StackProfile[] = ["LOCAL", "STAGING", "RELEASE"];
const DEFECT_STACKS: readonly DefectStack[] = ["BACKEND", "FRONTEND", "BOTH"];

/** Legacy TS/RUST/HYBRID profiles predate the TS backend retirement; treat them as LOCAL. */
export function normalizeStackProfile(value: unknown): StackProfile {
  return STACK_PROFILES.includes(value as StackProfile) ? (value as StackProfile) : "LOCAL";
}

export function normalizeDefectStack(value: unknown): DefectStack {
  if (DEFECT_STACKS.includes(value as DefectStack)) return value as DefectStack;
  return value === "TS" || value === "RUST" ? "BACKEND" : "BOTH";
}

function normalizeRun(raw: Record<string, unknown>): UatRun {
  const urls = (raw.urls ?? raw.serviceUrls ?? raw.service_urls ?? {}) as Partial<ServiceUrls>;
  return {
    id: String(raw.id ?? ""),
    name: String(raw.name ?? "Untitled Run"),
    stackProfile: normalizeStackProfile(raw.stackProfile ?? raw.stack_profile),
    testerName: String(raw.testerName ?? raw.tester_name ?? "UAT Team"),
    notes: raw.notes ? String(raw.notes) : "",
    serviceUrls: { ...DEFAULT_SERVICE_URLS, ...urls },
    createdAt: String(raw.createdAt ?? raw.created_at ?? new Date().toISOString()),
    updatedAt: String(raw.updatedAt ?? raw.updated_at ?? new Date().toISOString()),
  };
}

function normalizeDefect(raw: Record<string, unknown>): UatDefect {
  return {
    id: String(raw.id ?? ""),
    runId: String(raw.runId ?? raw.run_id ?? ""),
    stepId: (raw.stepId ?? raw.step_id ?? null) as string | null,
    title: String(raw.title ?? ""),
    severity: (raw.severity ?? "MEDIUM") as DefectSeverity,
    status: (raw.status ?? "OPEN") as DefectStatus,
    stack: normalizeDefectStack(raw.stack),
    description: String(raw.reproNotes ?? raw.repro_notes ?? raw.description ?? ""),
    expectedBehavior: raw.expectedBehavior
      ? String(raw.expectedBehavior)
      : raw.expected_behavior
        ? String(raw.expected_behavior)
        : "",
    actualBehavior: raw.actualBehavior
      ? String(raw.actualBehavior)
      : raw.actual_behavior
        ? String(raw.actual_behavior)
        : "",
    createdAt: String(raw.createdAt ?? raw.created_at ?? new Date().toISOString()),
    updatedAt: String(raw.updatedAt ?? raw.updated_at ?? new Date().toISOString()),
  };
}

function normalizeProgress(raw: Record<string, unknown>): RunProgress {
  const runObj = normalizeRun((raw.run ?? {}) as Record<string, unknown>);
  const stepsMap: Record<string, StepState> = {};

  const rawSteps = raw.stepResults ?? raw.steps ?? raw.stepStates;
  if (Array.isArray(rawSteps)) {
    for (const item of rawSteps) {
      const s = item as Record<string, unknown>;
      const stepId = String(s.stepId ?? s.step_id ?? "");
      if (!stepId) continue;
      stepsMap[stepId] = {
        stepId,
        verdict: (s.verdict ?? "NOT_STARTED") as StepVerdict,
        observedResult: String(s.observedStatus ?? s.observed_status ?? s.observedResult ?? ""),
        notes: String(s.notes ?? ""),
        evidence: String(s.evidence ?? ""),
        updatedAt: s.updatedAt ? String(s.updatedAt) : undefined,
        checks: {},
      };
    }
  }

  const rawChecks = raw.checkResults ?? raw.checks;
  if (Array.isArray(rawChecks)) {
    for (const item of rawChecks) {
      const c = item as Record<string, unknown>;
      const stepId = String(c.stepId ?? c.step_id ?? "");
      const checkId = String(c.checkId ?? c.check_id ?? "");
      if (!stepId || !checkId) continue;
      if (!stepsMap[stepId]) {
        stepsMap[stepId] = { stepId, verdict: "NOT_STARTED", observedResult: "", notes: "", checks: {} };
      }
      stepsMap[stepId].checks[checkId] = Boolean(c.checked);
    }
  }

  const rawDefects = Array.isArray(raw.defects) ? raw.defects : [];
  const defects = rawDefects.map((d) => normalizeDefect(d as Record<string, unknown>));

  return { run: runObj, steps: stepsMap, defects };
}

function mapClassification(raw: string): ComparisonCategory {
  switch (raw) {
    case "MATCH_PASS":
    case "MATCHING_PASS":
      return "MATCHING_PASS";
    case "REGRESSION_IN_B":
      return "REGRESSION_IN_B";
    case "FIXED_IN_B":
    case "IMPROVEMENT_IN_B":
      return "IMPROVEMENT_IN_B";
    case "EXPECTED_RUST_501":
      return "EXPECTED_RUST_501";
    case "KNOWN_DEVIATION_DIFF":
    case "KNOWN_DEVIATION":
      return "KNOWN_DEVIATION";
    case "BOTH_PENDING":
      return "BOTH_PENDING";
    default:
      return "MISMATCH";
  }
}

export async function getCatalog(): Promise<UatCatalog> {
  const raw = await requestJson<Record<string, unknown>>("/api/catalog");
  const cov = (raw.coverage ?? {}) as Record<string, unknown>;
  return {
    summary: raw.summary as UatCatalogSummary,
    acts: (raw.acts ?? []) as StoryAct[],
    dataActions: (raw.dataActions ?? []) as DataLabAction[],
    workers: (cov.workers ?? raw.workers ?? []) as WorkerCoverageItem[],
    portalRoutes: (cov.routes ?? raw.portalRoutes ?? []) as PortalRouteCoverageItem[],
    transcripts: (cov.transcripts ?? raw.transcripts ?? []) as TranscriptCoverageItem[],
    safeguards: (cov.safeguards ?? raw.safeguards ?? []) as SafeguardCoverageItem[],
    knownBugs: (cov.knownBugs ?? raw.knownBugs ?? []) as KnownBugItem[],
    rustDeviations: (cov.rustDeviations ?? raw.rustDeviations ?? []) as RustDeviationItem[],
    evolution: (cov.evolution ?? raw.evolution ?? []) as EvolutionCoverageItem[],
  };
}

export async function listRuns(): Promise<UatRun[]> {
  const raw = await requestJson<unknown>("/api/runs");
  const arr = Array.isArray(raw)
    ? raw
    : typeof raw === "object" && raw !== null && Array.isArray((raw as Record<string, unknown>).runs)
      ? ((raw as Record<string, unknown>).runs as unknown[])
      : [];
  return arr.map((r) => normalizeRun(r as Record<string, unknown>));
}

export async function createRun(payload: CreateRunPayload): Promise<UatRun> {
  const raw = await requestJson<Record<string, unknown>>("/api/runs", {
    method: "POST",
    body: JSON.stringify({
      name: payload.name,
      testerName: payload.testerName,
      stackProfile: payload.stackProfile,
      notes: payload.notes ?? "",
      urls: payload.serviceUrls,
    }),
  });
  return normalizeRun((raw.run ?? raw) as Record<string, unknown>);
}

export async function updateRun(id: string, payload: UpdateRunPayload): Promise<UatRun> {
  const raw = await requestJson<Record<string, unknown>>(`/api/runs/${encodeURIComponent(id)}`, {
    method: "PATCH",
    body: JSON.stringify({
      name: payload.name,
      testerName: payload.testerName,
      stackProfile: payload.stackProfile,
      notes: payload.notes,
      urls: payload.serviceUrls,
    }),
  });
  return normalizeRun((raw.run ?? raw) as Record<string, unknown>);
}

export async function deleteRun(id: string): Promise<void> {
  await requestJson<unknown>(`/api/runs/${encodeURIComponent(id)}`, {
    method: "DELETE",
  });
}

export async function getRunProgress(runId: string): Promise<RunProgress> {
  const raw = await requestJson<Record<string, unknown>>(
    `/api/runs/${encodeURIComponent(runId)}/progress`,
  );
  return normalizeProgress(raw);
}

export async function updateStep(
  runId: string,
  stepId: string,
  payload: UpdateStepPayload,
): Promise<StepState> {
  const raw = await requestJson<Record<string, unknown>>(
    `/api/runs/${encodeURIComponent(runId)}/steps/${encodeURIComponent(stepId)}`,
    {
      method: "PUT",
      body: JSON.stringify({
        verdict: payload.verdict,
        observedStatus: payload.observedResult,
        notes: payload.notes,
        evidence: payload.evidence,
      }),
    },
  );
  const s = (raw.stepResult ?? raw.step ?? raw) as Record<string, unknown>;
  return {
    stepId: String(s.stepId ?? stepId),
    verdict: (s.verdict ?? payload.verdict ?? "NOT_STARTED") as StepVerdict,
    observedResult: String(s.observedStatus ?? payload.observedResult ?? ""),
    notes: String(s.notes ?? payload.notes ?? ""),
    evidence: String(s.evidence ?? payload.evidence ?? ""),
    updatedAt: s.updatedAt ? String(s.updatedAt) : undefined,
    checks: {},
  };
}

export async function toggleCheck(
  runId: string,
  stepId: string,
  checkId: string,
  checked: boolean,
): Promise<{ ok: boolean }> {
  await requestJson<unknown>(
    `/api/runs/${encodeURIComponent(runId)}/steps/${encodeURIComponent(stepId)}/checks/${encodeURIComponent(checkId)}`,
    {
      method: "PUT",
      body: JSON.stringify({ checked }),
    },
  );
  return { ok: true };
}

export async function bulkToggleChecks(
  runId: string,
  stepId: string,
  checked: boolean,
): Promise<{ ok: boolean }> {
  await requestJson<unknown>(
    `/api/runs/${encodeURIComponent(runId)}/steps/${encodeURIComponent(stepId)}/checks/bulk`,
    {
      method: "POST",
      body: JSON.stringify({ checked }),
    },
  );
  return { ok: true };
}

export async function createDefect(runId: string, payload: CreateDefectPayload): Promise<UatDefect> {
  const raw = await requestJson<Record<string, unknown>>(
    `/api/runs/${encodeURIComponent(runId)}/defects`,
    {
      method: "POST",
      body: JSON.stringify({
        stepId: payload.stepId ?? null,
        title: payload.title,
        severity: payload.severity,
        stack: payload.stack ?? "BOTH",
        status: payload.status ?? "OPEN",
        reproNotes: payload.description,
        expectedBehavior: payload.expectedBehavior ?? "",
        actualBehavior: payload.actualBehavior ?? "",
      }),
    },
  );
  return normalizeDefect((raw.defect ?? raw) as Record<string, unknown>);
}

export async function updateDefect(
  defectId: string,
  payload: UpdateDefectPayload,
): Promise<UatDefect> {
  const body: Record<string, unknown> = {};
  if (payload.title !== undefined) body.title = payload.title;
  if (payload.severity !== undefined) body.severity = payload.severity;
  if (payload.stack !== undefined) body.stack = payload.stack;
  if (payload.status !== undefined) body.status = payload.status;
  if (payload.description !== undefined) body.reproNotes = payload.description;
  if (payload.expectedBehavior !== undefined) body.expectedBehavior = payload.expectedBehavior;
  if (payload.actualBehavior !== undefined) body.actualBehavior = payload.actualBehavior;

  const raw = await requestJson<Record<string, unknown>>(
    `/api/defects/${encodeURIComponent(defectId)}`,
    {
      method: "PATCH",
      body: JSON.stringify(body),
    },
  );
  return normalizeDefect((raw.defect ?? raw) as Record<string, unknown>);
}

export async function deleteDefect(defectId: string): Promise<void> {
  await requestJson<unknown>(`/api/defects/${encodeURIComponent(defectId)}`, {
    method: "DELETE",
  });
}

export async function probeStack(runId: string): Promise<ProbeReport> {
  const raw = await requestJson<Record<string, unknown>>(
    `/api/runs/${encodeURIComponent(runId)}/probe`,
    {
      method: "POST",
      body: JSON.stringify({}),
    },
  );
  const rep = (raw.report ?? raw) as Record<string, unknown>;
  const rawServices = (rep.services ?? rep.results ?? []) as Array<Record<string, unknown>>;
  const results: ProbeTargetResult[] = rawServices.map((r, i) => ({
    id: String(r.id ?? `svc-${i}`),
    name: String(r.label ?? r.name ?? r.id ?? "Service"),
    url: String(r.url ?? ""),
    ok: Boolean(r.reachable ?? r.ok),
    status: typeof r.httpStatus === "number" ? r.httpStatus : typeof r.status === "number" ? r.status : null,
    latencyMs: Number(r.latencyMs ?? 0),
    detail: r.detail ? String(r.detail) : undefined,
    category: r.kind ? String(r.kind) : undefined,
  }));
  const healthyCount = results.filter((r) => r.ok).length;
  return {
    probedAt: String(rep.checkedAt ?? rep.probedAt ?? new Date().toISOString()),
    results,
    healthyCount,
    totalCount: results.length,
  };
}

export async function getActionLogs(runId: string): Promise<DataActionLog[]> {
  const raw = await requestJson<unknown>(
    `/api/runs/${encodeURIComponent(runId)}/actions`,
  );
  const arr = Array.isArray(raw)
    ? raw
    : typeof raw === "object" && raw !== null && Array.isArray((raw as Record<string, unknown>).logs)
      ? ((raw as Record<string, unknown>).logs as unknown[])
      : [];
  return arr.map((item) => {
    const l = item as Record<string, unknown>;
    const isDryRun = Boolean(l.dryRun ?? l.dry_run);
    const isOk = Boolean(l.ok);
    return {
      id: String(l.id ?? ""),
      runId: String(l.runId ?? l.run_id ?? runId),
      actionId: String(l.actionId ?? l.action_id ?? ""),
      mode: isDryRun ? "DRY_RUN" : "EXECUTE",
      status: isDryRun ? "PREVIEW" : isOk ? "SUCCESS" : "FAILED",
      summary: l.summary ? String(l.summary) : undefined,
      stdout: l.outputText ? String(l.outputText) : l.stdout ? String(l.stdout) : undefined,
      durationMs: typeof l.durationMs === "number" ? l.durationMs : undefined,
      createdAt: String(l.createdAt ?? l.created_at ?? new Date().toISOString()),
    };
  });
}

export async function runDataAction(
  runId: string,
  actionId: string,
  body: RunDataActionBody,
): Promise<RunDataActionResponse> {
  const raw = await requestJson<Record<string, unknown>>(
    `/api/runs/${encodeURIComponent(runId)}/actions/${encodeURIComponent(actionId)}`,
    {
      method: "POST",
      body: JSON.stringify({
        dryRun: body.mode === "DRY_RUN",
        params: body.params ?? {},
        confirmPhrase: body.confirmPhrase,
      }),
    },
  );
  const previewObj = raw.preview as
    | { commands?: string[]; sqlStatements?: string[]; httpRequest?: { method: string; url: string; headers: string[]; body?: unknown } }
    | undefined;
  let previewText: string | undefined;
  if (previewObj && typeof previewObj === "object") {
    const parts: string[] = [];
    if (previewObj.commands?.length) parts.push(previewObj.commands.join("\n"));
    if (previewObj.httpRequest) {
      parts.push(
        `${previewObj.httpRequest.method} ${previewObj.httpRequest.url}\nHeaders: ${previewObj.httpRequest.headers.join(", ")}\nBody: ${JSON.stringify(previewObj.httpRequest.body ?? {}, null, 2)}`,
      );
    }
    if (previewObj.sqlStatements?.length) parts.push(previewObj.sqlStatements.join("\n"));
    if (parts.length) previewText = parts.join("\n\n");
  }

  return {
    ok: Boolean(raw.ok ?? true),
    mode: raw.dryRun ? "DRY_RUN" : body.mode,
    summary: raw.summary ? String(raw.summary) : undefined,
    preview: previewText,
    stdout: raw.outputText ? String(raw.outputText) : undefined,
    durationMs: typeof raw.durationMs === "number" ? raw.durationMs : undefined,
    error: raw.error ? String(raw.error) : undefined,
  };
}

export async function compareRuns(runA: string, runB: string): Promise<RunComparison> {
  const raw = await requestJson<Record<string, unknown>>(
    `/api/compare?runA=${encodeURIComponent(runA)}&runB=${encodeURIComponent(runB)}`,
  );
  const comp = (raw.comparison ?? raw) as Record<string, unknown>;
  const s = (comp.summaryCounts ?? comp.summary ?? {}) as Record<string, number>;
  const rows = ((comp.rows ?? []) as Array<Record<string, unknown>>).map((r) => ({
    stepId: String(r.stepId ?? ""),
    actNumber: Number(r.actNumber ?? 0),
    actTitle: String(r.actTitle ?? ""),
    stepTitle: String(r.stepTitle ?? ""),
    portal: (r.portal ?? "admin-front") as PortalId,
    rustParityStatus: (r.expectedRustParity ?? r.rustParityStatus ?? "EXACT") as RustParityStatus,
    verdictA: (r.verdictA ?? "NOT_STARTED") as StepVerdict,
    verdictB: (r.verdictB ?? "NOT_STARTED") as StepVerdict,
    category: mapClassification(String(r.classification ?? r.category ?? "BOTH_PENDING")),
    note: r.rustParityNote ? String(r.rustParityNote) : undefined,
  }));

  return {
    runA: normalizeRun((comp.runA ?? {}) as Record<string, unknown>),
    runB: normalizeRun((comp.runB ?? {}) as Record<string, unknown>),
    summary: {
      totalSteps: Number(s.totalSteps ?? rows.length),
      matchingPass: Number(s.matchPass ?? s.matchingPass ?? 0),
      regressionsInB: Number(s.regressionInB ?? s.regressionsInB ?? 0),
      improvementsInB: Number(s.fixedInB ?? s.improvementsInB ?? 0),
      expectedRust501: Number(s.expectedRust501 ?? 0),
      knownDeviations: Number(s.knownDeviationDiff ?? s.knownDeviations ?? 0),
      mismatches: Number(s.mismatch ?? s.mismatches ?? 0),
      bothPending: Number(s.bothPending ?? 0),
    },
    rows,
  };
}

export async function importRunSnapshot(snapshot: unknown): Promise<UatRun> {
  const raw = await requestJson<Record<string, unknown>>("/api/runs/import", {
    method: "POST",
    body: JSON.stringify(snapshot),
  });
  return normalizeRun((raw.run ?? raw) as Record<string, unknown>);
}

export function exportMarkdownUrl(runId: string, compareWithRunId?: string): string {
  const base = `/api/runs/${encodeURIComponent(runId)}/export/markdown`;
  return compareWithRunId ? `${base}?compareWith=${encodeURIComponent(compareWithRunId)}` : base;
}

export function exportJsonUrl(runId: string): string {
  return `/api/runs/${encodeURIComponent(runId)}/export/json`;
}

export function exportDefectsCsvUrl(runId: string): string {
  return `/api/runs/${encodeURIComponent(runId)}/export/defects.csv`;
}
