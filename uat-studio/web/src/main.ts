import {
  DEFAULT_SERVICE_URLS,
  bulkToggleChecks,
  compareRuns,
  createDefect,
  createRun,
  deleteDefect,
  deleteRun,
  esc,
  flattenSteps,
  getActionLogs,
  getCatalog,
  getRunProgress,
  importRunSnapshot,
  listRuns,
  probeStack,
  runDataAction,
  toggleCheck,
  updateDefect,
  updateRun,
  updateStep,
  type CheckKind,
  type ComparisonCategory,
  type DataActionCategory,
  type DataActionLog,
  type DefectSeverity,
  type DefectStack,
  type DefectStatus,
  type PortalId,
  type ProbeReport,
  type RunComparison,
  type RunProgress,
  type ServiceUrls,
  type StackProfile,
  type StepVerdict,
  type UatCatalog,
  type UatRun,
} from "./api.ts";
import { t, verdictLabel, type Locale } from "./i18n.ts";
import { renderCoverageView, type CoverageTab } from "./views/CoverageView.ts";
import { renderDashboardView } from "./views/DashboardView.ts";
import { renderDataLabView } from "./views/DataLabView.ts";
import { renderExportView } from "./views/ExportView.ts";
import { renderStoryView, type LearningTab } from "./views/StoryView.ts";

type ViewId = "dashboard" | "story" | "datalab" | "coverage" | "export";
type Theme = "dark" | "light";

interface ToastItem {
  id: number;
  message: string;
  kind: "info" | "pass" | "fail" | "warn";
}

interface PaletteHit {
  type: "ACT" | "STEP" | "WORKER" | "ROUTE" | "BUG" | "TRANSCRIPT" | "DATA_ACTION";
  title: string;
  subtitle: string;
  badge: string;
  action: () => void;
}

type ActiveModal =
  | { kind: "none" }
  | { kind: "run"; mode: "create" | "edit" }
  | { kind: "defect"; stepId: string }
  | {
      kind: "data-action";
      actionId: string;
      confirmPhrase: string;
      busy: boolean;
      output: string | null;
      outputMode: "DRY_RUN" | "EXECUTE" | null;
      outputOk: boolean;
    };

interface AppState {
  loading: boolean;
  bootError: string | null;
  catalog: UatCatalog | null;
  runs: UatRun[];
  activeRunId: string;
  progress: RunProgress | null;
  activeView: ViewId;
  activeStepId: string;

  // Story View state
  railActFilter: string;
  railSearch: string;
  expandedActs: Set<string>;
  activeLearningTab: LearningTab;
  activeCheckKind: CheckKind | "ALL";
  /** `${stepId}:${checkId}` keys whose plain-English help panel is expanded. */
  expandedCheckHelp: Set<string>;
  notesDirty: boolean;

  // Dashboard state
  probeReport: ProbeReport | null;
  probing: boolean;

  // Data Lab state
  dataLabCategory: DataActionCategory | "ALL";
  paramDrafts: Record<string, Record<string, string>>;
  consoleOutput: {
    title: string;
    mode: "DRY_RUN" | "EXECUTE";
    ok: boolean;
    content: string;
    durationMs?: number;
  } | null;
  runningActionId: string | null;
  actionLogs: DataActionLog[];

  // Coverage state
  coverageTab: CoverageTab;
  coverageSearch: string;
  coveragePortalFilter: PortalId | "ALL";

  // Export & run comparison state
  compareRunAId: string;
  compareRunBId: string;
  comparison: RunComparison | null;
  comparing: boolean;
  diffFilter: ComparisonCategory | "ALL" | "DIFF_ONLY";

  // Preferences & UI chrome
  theme: Theme;
  locale: Locale;
  searchOpen: boolean;
  searchQuery: string;
  paletteSelectedIdx: number;
  modal: ActiveModal;
  toasts: ToastItem[];
}

const STORAGE_THEME = "uat-studio-theme";
const STORAGE_LOCALE = "uat-studio-locale";
const STORAGE_RUN = "uat-studio-active-run";

const savedTheme = (localStorage.getItem(STORAGE_THEME) as Theme | null) === "light" ? "light" : "dark";
const savedLocale = (localStorage.getItem(STORAGE_LOCALE) as Locale | null) === "ar" ? "ar" : "en";

const state: AppState = {
  loading: true,
  bootError: null,
  catalog: null,
  runs: [],
  activeRunId: localStorage.getItem(STORAGE_RUN) ?? "",
  progress: null,
  activeView: "dashboard",
  activeStepId: "",

  railActFilter: "",
  railSearch: "",
  expandedActs: new Set<string>(),
  activeLearningTab: "why",
  activeCheckKind: "ALL",
  expandedCheckHelp: new Set<string>(),
  notesDirty: false,

  probeReport: null,
  probing: false,

  dataLabCategory: "ALL",
  paramDrafts: {},
  consoleOutput: null,
  runningActionId: null,
  actionLogs: [],

  coverageTab: "workers",
  coverageSearch: "",
  coveragePortalFilter: "ALL",

  compareRunAId: "",
  compareRunBId: "",
  comparison: null,
  comparing: false,
  diffFilter: "ALL",

  theme: savedTheme,
  locale: savedLocale,
  searchOpen: false,
  searchQuery: "",
  paletteSelectedIdx: 0,
  modal: { kind: "none" },
  toasts: [],
};

let toastSeq = 1;
let notesDebounceTimer: number | null = null;

function applyChromeAttributes(): void {
  document.documentElement.setAttribute("data-theme", state.theme);
  document.documentElement.setAttribute("lang", state.locale);
  document.documentElement.setAttribute("dir", state.locale === "ar" ? "rtl" : "ltr");
}

function showToast(message: string, kind: ToastItem["kind"] = "info"): void {
  const id = toastSeq++;
  state.toasts.push({ id, message, kind });
  renderToastsOnly();
  window.setTimeout(() => {
    state.toasts = state.toasts.filter((item) => item.id !== id);
    renderToastsOnly();
  }, 3600);
}

function renderToastsOnly(): void {
  const host = document.getElementById("toast-host");
  if (!host) return;
  host.innerHTML = state.toasts
    .map(
      (toast) => `
      <div class="toast ${toast.kind}">
        <span>${esc(toast.message)}</span>
        <button class="btn btn-xs btn-ghost" data-action="dismiss-toast" data-toast-id="${toast.id}">✕</button>
      </div>
    `,
    )
    .join("");
}

function activeRun(): UatRun | null {
  return state.runs.find((r) => r.id === state.activeRunId) ?? state.runs[0] ?? null;
}

function ensureStepState(stepId: string): {
  stepId: string;
  verdict: StepVerdict;
  observedResult: string;
  notes: string;
  checks: Record<string, boolean>;
} {
  if (!state.progress) {
    throw new Error("No active run progress loaded");
  }
  if (!state.progress.steps[stepId]) {
    state.progress.steps[stepId] = {
      stepId,
      verdict: "NOT_STARTED",
      observedResult: "",
      notes: "",
      checks: {},
    };
  }
  return state.progress.steps[stepId];
}

function getActionParams(actionId: string): Record<string, string> {
  const action = state.catalog?.dataActions.find((a) => a.id === actionId);
  const out: Record<string, string> = {};
  if (action?.params) {
    for (const p of action.params) {
      if (p.defaultValue !== undefined) out[p.name] = p.defaultValue;
    }
  }
  return { ...out, ...(state.paramDrafts[actionId] ?? {}) };
}

function buildPaletteHits(query: string): PaletteHit[] {
  if (!state.catalog) return [];
  const q = query.trim().toLowerCase();
  const hits: PaletteHit[] = [];

  for (const act of state.catalog.acts) {
    if (!q || `${act.number} ${act.title} ${act.subtitle} ${act.chapterTag}`.toLowerCase().includes(q)) {
      hits.push({
        type: "ACT",
        title: `Act ${String(act.number).padStart(2, "0")}: ${act.title}`,
        subtitle: act.subtitle,
        badge: `${act.steps.length} steps`,
        action: () => openStep(act.steps[0]?.id ?? ""),
      });
    }
    for (const step of act.steps) {
      if (
        !q ||
        `${step.id} ${step.title} ${step.routePath} ${step.portal} ${step.apis.join(" ")}`
          .toLowerCase()
          .includes(q)
      ) {
        hits.push({
          type: "STEP",
          title: step.title,
          subtitle: `Act ${act.number} · ${step.portal} · ${step.routePath}`,
          badge: step.id,
          action: () => openStep(step.id),
        });
      }
    }
  }

  for (const w of state.catalog.workers) {
    if (!q || `${w.name} ${w.layer} ${w.purpose}`.toLowerCase().includes(q)) {
      hits.push({
        type: "WORKER",
        title: w.name,
        subtitle: `${w.layer} · ${w.cadence} — ${w.purpose}`,
        badge: w.rustStatus,
        action: () => {
          state.activeView = "coverage";
          state.coverageTab = "workers";
          state.coverageSearch = w.name;
          render();
        },
      });
    }
  }

  for (const r of state.catalog.portalRoutes) {
    if (!q || `${r.portal} ${r.route} ${r.screenName}`.toLowerCase().includes(q)) {
      hits.push({
        type: "ROUTE",
        title: `${r.route} — ${r.screenName}`,
        subtitle: r.portal,
        badge: "ROUTE",
        action: () => {
          if (r.stepIds[0]) {
            openStep(r.stepIds[0]);
          } else {
            state.activeView = "coverage";
            state.coverageTab = "routes";
            state.coverageSearch = r.route;
            render();
          }
        },
      });
    }
  }

  for (const b of state.catalog.knownBugs) {
    if (!q || `${b.id} ${b.area} ${b.summary}`.toLowerCase().includes(q)) {
      hits.push({
        type: "BUG",
        title: `${b.id}: ${b.area}`,
        subtitle: b.summary,
        badge: b.severity,
        action: () => {
          state.activeView = "coverage";
          state.coverageTab = "bugs";
          state.coverageSearch = b.id;
          render();
        },
      });
    }
  }

  for (const tr of state.catalog.transcripts) {
    if (!q || `${tr.id} ${tr.filenameOrCode} ${tr.description}`.toLowerCase().includes(q)) {
      hits.push({
        type: "TRANSCRIPT",
        title: `${tr.id}: ${tr.filenameOrCode}`,
        subtitle: tr.description,
        badge: tr.category,
        action: () => {
          state.activeView = "coverage";
          state.coverageTab = "transcripts";
          state.coverageSearch = tr.id;
          render();
        },
      });
    }
  }

  for (const act of state.catalog.dataActions) {
    if (!q || `${act.id} ${act.title} ${act.description}`.toLowerCase().includes(q)) {
      hits.push({
        type: "DATA_ACTION",
        title: act.title,
        subtitle: `${act.category} · ${act.targetPlane}`,
        badge: act.riskLevel,
        action: () => openDataActionModal(act.id),
      });
    }
  }

  return hits.slice(0, 40);
}

function openStep(stepId: string): void {
  if (!state.catalog) return;
  const all = flattenSteps(state.catalog);
  const found = all.find((s) => s.id === stepId) ?? all[0];
  if (!found) return;
  state.activeStepId = found.id;
  state.expandedActs.add(found.actId);
  state.activeCheckKind = "ALL";
  state.activeView = "story";
  state.notesDirty = false;
  render();
  window.scrollTo({ top: 0, behavior: "smooth" });
}

function openDataActionModal(actionId: string): void {
  state.modal = {
    kind: "data-action",
    actionId,
    confirmPhrase: "",
    busy: false,
    output: null,
    outputMode: null,
    outputOk: true,
  };
  render();
}

async function selectRun(runId: string): Promise<void> {
  state.activeRunId = runId;
  localStorage.setItem(STORAGE_RUN, runId);
  state.probeReport = null;
  state.notesDirty = false;
  try {
    const [progress, logs] = await Promise.all([getRunProgress(runId), getActionLogs(runId).catch(() => [])]);
    state.progress = progress;
    state.actionLogs = logs;
    // Refresh run entry in runs list in case updated
    const idx = state.runs.findIndex((r) => r.id === runId);
    if (idx >= 0) {
      state.runs[idx] = progress.run;
    }
  } catch (err) {
    showToast(`Failed to load run: ${(err as Error).message}`, "fail");
  }
  render();
}

async function bootstrap(): Promise<void> {
  applyChromeAttributes();
  render();
  try {
    const [catalog, runsList] = await Promise.all([getCatalog(), listRuns()]);
    state.catalog = catalog;
    let runs = runsList;

    if (runs.length === 0) {
      const defaultRun = await createRun({
        name: "Rust Stack — Local Full UAT Baseline",
        stackProfile: "LOCAL",
        testerName: "Lead QA",
        serviceUrls: { ...DEFAULT_SERVICE_URLS },
      });
      runs = [defaultRun];
    }

    state.runs = runs;
    const validSaved = runs.find((r) => r.id === state.activeRunId);
    state.activeRunId = validSaved ? validSaved.id : runs[0].id;
    localStorage.setItem(STORAGE_RUN, state.activeRunId);

    const firstStep = catalog.acts[0]?.steps[0];
    if (firstStep) {
      state.activeStepId = firstStep.id;
      state.expandedActs.add(firstStep.actId);
    }

    state.compareRunAId = runs[0].id;
    state.compareRunBId = runs[1]?.id ?? runs[0].id;

    const [progress, logs] = await Promise.all([
      getRunProgress(state.activeRunId),
      getActionLogs(state.activeRunId).catch(() => []),
    ]);
    state.progress = progress;
    state.actionLogs = logs;
    state.loading = false;
    state.bootError = null;
  } catch (err) {
    state.loading = false;
    state.bootError = (err as Error).message || "Unable to connect to UAT Studio API.";
  }
  render();
}

function renderRunModal(mode: "create" | "edit"): string {
  const existing = mode === "edit" ? activeRun() : null;
  const urls: ServiceUrls = { ...DEFAULT_SERVICE_URLS, ...(existing?.serviceUrls ?? {}) };
  const urlFields: Array<[keyof ServiceUrls, string]> = [
    ["adminFront", "Admin Front URL"],
    ["merchantFront", "Merchant Front URL"],
    ["checkoutFront", "Checkout Front URL"],
    ["fakeRailsFront", "Fake Rails Front URL"],
    ["adminApi", "Admin Edge BFF API"],
    ["merchantApi", "Merchant Edge BFF API"],
    ["checkoutApi", "Checkout Edge BFF API"],
    ["fakeRailsApi", "Fake Rails API"],
    ["coreLive", "Core Live (mTLS)"],
    ["coreSandbox", "Core Sandbox (mTLS)"],
    ["objectStorage", "Object Storage Daemon"],
    ["backupDaemon", "Backup Daemon"],
    ["maildev", "MailDev Web UI"],
    ["postgresHost", "PostgreSQL Host"],
    ["postgresPort", "PostgreSQL Port"],
    ["redisHost", "Redis Host"],
    ["redisPort", "Redis Port"],
  ];

  return `
    <div class="modal-backdrop" data-action="close-modal-backdrop">
      <div class="modal-panel wide" role="dialog" aria-modal="true">
        <div class="modal-header">
          <h3 class="modal-title">${mode === "create" ? "Create New UAT Run" : `Edit Run Settings — ${esc(existing?.name ?? "")}`}</h3>
          <button class="btn btn-xs btn-ghost" data-action="close-modal">✕</button>
        </div>
        <form id="run-modal-form" data-mode="${mode}">
          <div class="modal-body">
            <div class="field-grid">
              <div>
                <label class="field-label">Run Name *</label>
                <input name="name" class="input" required value="${esc(existing?.name ?? "")}" placeholder="e.g. Release Candidate 2026.12 — Staging Pass #1" />
              </div>
              <div>
                <label class="field-label">Target Environment (Rust stack) *</label>
                <select name="stackProfile" class="select">
                  ${(["LOCAL", "STAGING", "RELEASE"] as StackProfile[])
                    .map(
                      (sp) =>
                        `<option value="${sp}" ${(existing?.stackProfile ?? "LOCAL") === sp ? "selected" : ""}>${sp}</option>`,
                    )
                    .join("")}
                </select>
              </div>
              <div>
                <label class="field-label">Tester Name *</label>
                <input name="testerName" class="input" required value="${esc(existing?.testerName ?? "QA Engineer")}" />
              </div>
            </div>
            <div>
              <label class="field-label">Run Notes</label>
              <textarea name="notes" class="textarea" style="min-height: 64px;" placeholder="Git SHA, target build notes, or scope…">${esc(existing?.notes ?? "")}</textarea>
            </div>
            <div style="border-top: 1px solid var(--border); padding-top: 12px;">
              <div style="font-weight: 700; font-size: 13px; margin-bottom: 10px;">Service & Portal Endpoints</div>
              <div class="field-grid">
                ${urlFields
                  .map(
                    ([key, label]) => `
                  <div>
                    <label class="field-label">${esc(label)}</label>
                    <input name="url_${esc(String(key))}" class="input mono" value="${esc(urls[key] ?? "")}" />
                  </div>
                `,
                  )
                  .join("")}
              </div>
            </div>
          </div>
          <div class="modal-footer" style="justify-content: space-between;">
            <div>
              ${
                mode === "edit" && state.runs.length > 1
                  ? `<button type="button" class="btn btn-fail btn-sm" data-action="delete-active-run">Delete Run</button>`
                  : ""
              }
            </div>
            <div style="display: flex; gap: 8px;">
              <button type="button" class="btn btn-sm" data-action="close-modal">Cancel</button>
              <button type="submit" class="btn btn-primary btn-sm">${mode === "create" ? "Create Run" : "Save Settings"}</button>
            </div>
          </div>
        </form>
      </div>
    </div>
  `;
}

function renderDefectModal(stepId: string): string {
  const defaultStack: DefectStack = "BACKEND";
  return `
    <div class="modal-backdrop" data-action="close-modal-backdrop">
      <div class="modal-panel" role="dialog" aria-modal="true">
        <div class="modal-header">
          <h3 class="modal-title">Log UAT Defect ${stepId ? `— ${esc(stepId)}` : ""}</h3>
          <button class="btn btn-xs btn-ghost" data-action="close-modal">✕</button>
        </div>
        <form id="defect-modal-form">
          <input type="hidden" name="stepId" value="${esc(stepId)}" />
          <div class="modal-body">
            <div>
              <label class="field-label">Defect Title *</label>
              <input name="title" class="input" required placeholder="e.g. Refund approval returns 500 on Rust core" />
            </div>
            <div class="field-grid">
              <div>
                <label class="field-label">Severity</label>
                <select name="severity" class="select">
                  <option value="CRITICAL">CRITICAL</option>
                  <option value="HIGH" selected>HIGH</option>
                  <option value="MEDIUM">MEDIUM</option>
                  <option value="LOW">LOW</option>
                </select>
              </div>
              <div>
                <label class="field-label">Affected Stack</label>
                <select name="stack" class="select">
                  ${(["BACKEND", "FRONTEND", "BOTH"] as DefectStack[])
                    .map((s) => `<option value="${s}" ${defaultStack === s ? "selected" : ""}>${s}</option>`)
                    .join("")}
                </select>
              </div>
            </div>
            <div>
              <label class="field-label">Reproduction Notes & Evidence *</label>
              <textarea name="description" class="textarea" required placeholder="What happened, API endpoint, trace IDs, payload details…"></textarea>
            </div>
            <div class="field-grid">
              <div>
                <label class="field-label">Expected Behavior</label>
                <textarea name="expectedBehavior" class="textarea" style="min-height: 64px;"></textarea>
              </div>
              <div>
                <label class="field-label">Actual Behavior</label>
                <textarea name="actualBehavior" class="textarea" style="min-height: 64px;"></textarea>
              </div>
            </div>
          </div>
          <div class="modal-footer">
            <button type="button" class="btn btn-sm" data-action="close-modal">Cancel</button>
            <button type="submit" class="btn btn-fail btn-sm">Save Defect</button>
          </div>
        </form>
      </div>
    </div>
  `;
}

function renderDataActionModal(modal: Extract<ActiveModal, { kind: "data-action" }>): string {
  const action = state.catalog?.dataActions.find((a) => a.id === modal.actionId);
  if (!action) return "";

  const params = getActionParams(action.id);
  const riskCls =
    action.riskLevel === "DESTRUCTIVE"
      ? "pill-fail"
      : action.riskLevel === "MODERATE"
        ? "pill-warn"
        : "pill-pass";

  const canExecute =
    !action.requiresConfirmPhrase || modal.confirmPhrase.trim() === action.requiresConfirmPhrase.trim();

  return `
    <div class="modal-backdrop" data-action="close-modal-backdrop">
      <div class="modal-panel wide" role="dialog" aria-modal="true">
        <div class="modal-header">
          <div>
            <h3 class="modal-title">🧪 ${esc(action.title)}</h3>
            <div class="chip-row" style="margin-top: 4px;">
              <span class="pill ${riskCls}">${esc(action.riskLevel)}</span>
              <span class="pill pill-info mono">${esc(action.targetPlane)}</span>
              <span class="pill pill-muted mono">${esc(action.id)}</span>
            </div>
          </div>
          <button class="btn btn-xs btn-ghost" data-action="close-modal">✕</button>
        </div>
        <div class="modal-body">
          <p style="margin: 0; color: var(--text-secondary);">${esc(action.description)}</p>
          <div class="safety-banner" style="padding: 10px 12px; font-size: 12px;">
            <strong>Append-Only Guardrail:</strong> ${esc(action.appendOnlyNote)}
          </div>

          ${
            action.params && action.params.length > 0
              ? `<div class="field-grid">
                  ${action.params
                    .map((p) => {
                      const val = params[p.name] ?? "";
                      if (p.type === "select" && p.options) {
                        return `
                          <div>
                            <label class="field-label">${esc(p.label)}</label>
                            <select class="select" data-action="datalab-param" data-action-id="${esc(action.id)}" data-param-name="${esc(p.name)}">
                              ${p.options.map((opt) => `<option value="${esc(opt)}" ${val === opt ? "selected" : ""}>${esc(opt)}</option>`).join("")}
                            </select>
                          </div>
                        `;
                      }
                      return `
                        <div>
                          <label class="field-label">${esc(p.label)}</label>
                          <input type="text" class="input mono" placeholder="${esc(p.placeholder ?? "")}" value="${esc(val)}" data-action="datalab-param" data-action-id="${esc(action.id)}" data-param-name="${esc(p.name)}" />
                        </div>
                      `;
                    })
                    .join("")}
                </div>`
              : ""
          }

          ${
            action.requiresConfirmPhrase
              ? `<div>
                  <label class="field-label">Type confirmation phrase <code class="mono" style="color: var(--fail);">${esc(action.requiresConfirmPhrase)}</code> to unlock Execute:</label>
                  <input type="text" class="input mono" value="${esc(modal.confirmPhrase)}" placeholder="${esc(action.requiresConfirmPhrase)}" data-action="modal-confirm-phrase" />
                </div>`
              : ""
          }

          <div>
            <div style="font-size: 11.5px; font-weight: 700; color: var(--text-muted); margin-bottom: 6px;">
              ${modal.output ? `RESULT (${modal.outputMode} · ${modal.outputOk ? "OK" : "ERROR"})` : "STATIC COMMAND PREVIEW"}
            </div>
            <pre class="console-box">${esc(modal.output ?? action.previewCommands.join("\n"))}</pre>
          </div>
        </div>
        <div class="modal-footer">
          <button class="btn btn-sm" data-action="close-modal">Close</button>
          <button class="btn btn-sm" data-action="modal-run-action" data-mode="DRY_RUN" ${modal.busy ? "disabled" : ""}>
            👁 Dry-Run Preview
          </button>
          <button
            class="btn btn-sm ${action.riskLevel === "DESTRUCTIVE" ? "btn-fail" : "btn-primary"}"
            data-action="modal-run-action"
            data-mode="EXECUTE"
            ${modal.busy || !canExecute ? "disabled" : ""}
          >
            ${modal.busy ? "⟳ Executing…" : "▶ Execute Action"}
          </button>
        </div>
      </div>
    </div>
  `;
}

function renderCommandPalette(): string {
  const hits = buildPaletteHits(state.searchQuery);
  const safeIdx = Math.min(state.paletteSelectedIdx, Math.max(0, hits.length - 1));
  return `
    <div class="modal-backdrop" data-action="close-palette-backdrop">
      <div class="modal-panel" role="dialog" aria-modal="true">
        <div class="palette-input-wrap">
          <span style="color: var(--accent);">⌘</span>
          <input
            id="palette-search-input"
            type="text"
            class="palette-input"
            placeholder="${esc(t(state.locale, "searchTrigger"))}"
            value="${esc(state.searchQuery)}"
            data-action="palette-input"
            autocomplete="off"
          />
          <kbd class="kbd">ESC</kbd>
        </div>
        <div class="palette-results">
          ${
            hits.length === 0
              ? `<div class="empty-state" style="padding: 24px;">No matches for “${esc(state.searchQuery)}”.</div>`
              : hits
                  .map(
                    (h, idx) => `
                  <button
                    class="palette-item ${idx === safeIdx ? "selected" : ""}"
                    data-action="palette-select"
                    data-idx="${idx}"
                  >
                    <div style="min-width: 0;">
                      <div class="palette-item-title">
                        <span class="pill pill-muted mono" style="margin-inline-end: 6px;">${esc(h.type)}</span>
                        ${esc(h.title)}
                      </div>
                      <div class="palette-item-sub">${esc(h.subtitle)}</div>
                    </div>
                    <span class="pill pill-accent mono">${esc(h.badge)}</span>
                  </button>
                `,
                  )
                  .join("")
          }
        </div>
      </div>
    </div>
  `;
}

function render(): void {
  applyChromeAttributes();
  const root = document.getElementById("app");
  if (!root) return;

  // Preserve active input focus + cursor when re-rendering live search inputs
  const activeEl = document.activeElement as HTMLInputElement | HTMLTextAreaElement | null;
  const activeAction = activeEl?.getAttribute("data-action");
  const activeSelStart = activeEl && "selectionStart" in activeEl ? activeEl.selectionStart : null;
  const activeSelEnd = activeEl && "selectionEnd" in activeEl ? activeEl.selectionEnd : null;

  if (state.loading) {
    root.innerHTML = `
      <div class="boot-loader">
        <div class="boot-spinner"></div>
        <div class="boot-label">Loading UAT Studio Catalog & SQLite Runs…</div>
      </div>
    `;
    return;
  }

  if (state.bootError || !state.catalog || !state.progress) {
    root.innerHTML = `
      <div class="boot-loader" style="max-width: 520px; margin: 0 auto; text-align: center; padding: 24px;">
        <h2 style="margin: 0; color: var(--fail);">UAT Studio Failed to Initialize</h2>
        <p style="color: var(--text-muted);">${esc(state.bootError ?? "Unknown error")}</p>
        <button class="btn btn-primary" data-action="retry-boot">Retry Connection</button>
      </div>
    `;
    return;
  }

  const run = activeRun()!;
  const navItems: Array<{ id: ViewId; label: string; icon: string }> = [
    { id: "dashboard", label: t(state.locale, "navDashboard"), icon: "◈" },
    { id: "story", label: t(state.locale, "navStory"), icon: "📖" },
    { id: "datalab", label: t(state.locale, "navDataLab"), icon: "🧪" },
    { id: "coverage", label: t(state.locale, "navCoverage"), icon: "🧭" },
    { id: "export", label: t(state.locale, "navExport"), icon: "⚖" },
  ];

  let viewHtml = "";
  switch (state.activeView) {
    case "dashboard":
      viewHtml = renderDashboardView({
        catalog: state.catalog,
        run,
        progress: state.progress,
        probeReport: state.probeReport,
        probing: state.probing,
        locale: state.locale,
      });
      break;
    case "story":
      viewHtml = renderStoryView({
        catalog: state.catalog,
        run,
        progress: state.progress,
        activeStepId: state.activeStepId,
        railActFilter: state.railActFilter,
        railSearch: state.railSearch,
        expandedActs: state.expandedActs,
        activeLearningTab: state.activeLearningTab,
        activeCheckKind: state.activeCheckKind,
        expandedCheckHelp: state.expandedCheckHelp,
        notesDirty: state.notesDirty,
        locale: state.locale,
      });
      break;
    case "datalab":
      viewHtml = renderDataLabView({
        catalog: state.catalog,
        activeCategory: state.dataLabCategory,
        paramDrafts: state.paramDrafts,
        consoleOutput: state.consoleOutput,
        runningActionId: state.runningActionId,
        actionLogs: state.actionLogs,
        locale: state.locale,
      });
      break;
    case "coverage":
      viewHtml = renderCoverageView({
        catalog: state.catalog,
        progress: state.progress,
        activeTab: state.coverageTab,
        searchQuery: state.coverageSearch,
        portalFilter: state.coveragePortalFilter,
        locale: state.locale,
      });
      break;
    case "export":
      viewHtml = renderExportView({
        runs: state.runs,
        activeRun: run,
        compareRunAId: state.compareRunAId,
        compareRunBId: state.compareRunBId,
        comparison: state.comparison,
        comparing: state.comparing,
        diffFilter: state.diffFilter,
        locale: state.locale,
      });
      break;
  }

  let modalHtml = "";
  if (state.searchOpen) {
    modalHtml = renderCommandPalette();
  } else if (state.modal.kind === "run") {
    modalHtml = renderRunModal(state.modal.mode);
  } else if (state.modal.kind === "defect") {
    modalHtml = renderDefectModal(state.modal.stepId);
  } else if (state.modal.kind === "data-action") {
    modalHtml = renderDataActionModal(state.modal);
  }

  root.innerHTML = `
    <div class="app-shell">
      <header class="topbar">
        <div class="topbar-brand">
          <div class="brand-mark">PG</div>
          <div>
            <div class="brand-title">${esc(t(state.locale, "appTitle"))}</div>
            <span class="brand-sub">${esc(t(state.locale, "appSubtitle"))}</span>
          </div>
        </div>

        <nav class="topbar-nav" aria-label="Primary Navigation">
          ${navItems
            .map(
              (item) => `
            <button
              class="nav-tab ${state.activeView === item.id ? "active" : ""}"
              data-action="switch-view"
              data-view="${item.id}"
            >
              <span>${item.icon}</span>
              <span>${esc(item.label)}</span>
            </button>
          `,
            )
            .join("")}
        </nav>

        <div class="topbar-controls">
          <select class="run-select" data-action="switch-run" title="Active UAT Run">
            ${state.runs
              .map(
                (r) =>
                  `<option value="${esc(r.id)}" ${r.id === run.id ? "selected" : ""}>[${esc(r.stackProfile)}] ${esc(r.name)}</option>`,
              )
              .join("")}
          </select>

          <button class="kbd-btn" data-action="open-palette" title="Global Search">
            <span>⌕</span>
            <kbd class="kbd">Ctrl+K</kbd>
          </button>

          <button class="icon-btn" data-action="toggle-theme" title="Toggle Dark / Light Theme">
            ${state.theme === "dark" ? "☀" : "☾"}
          </button>

          <button class="icon-btn" data-action="toggle-locale" title="Toggle English / Arabic RTL">
            ${esc(t(state.locale, "langToggle"))}
          </button>
        </div>
      </header>

      <div class="main-content ${state.activeView === "story" ? "story-mode" : ""}">
        ${viewHtml}
      </div>

      ${modalHtml}
      <div class="toast-container" id="toast-host"></div>
    </div>
  `;

  renderToastsOnly();

  // Restore focus for continuous-typing search inputs
  if (
    activeAction === "rail-search" ||
    activeAction === "coverage-search" ||
    activeAction === "palette-input" ||
    activeAction === "modal-confirm-phrase"
  ) {
    const restored = root.querySelector<HTMLInputElement>(`[data-action="${activeAction}"]`);
    if (restored) {
      restored.focus();
      if (activeSelStart !== null && activeSelEnd !== null) {
        try {
          restored.setSelectionRange(activeSelStart, activeSelEnd);
        } catch {
          // ignore non-selectable input types
        }
      }
    }
  }
}

async function persistStepNotes(stepId: string, silent = false): Promise<void> {
  if (!state.progress) return;
  const st = ensureStepState(stepId);
  try {
    await updateStep(state.activeRunId, stepId, {
      verdict: st.verdict,
      observedResult: st.observedResult,
      notes: st.notes,
    });
    state.notesDirty = false;
    const ind = document.getElementById("notes-save-indicator");
    if (ind) ind.textContent = "All notes synced to SQLite.";
    if (!silent) showToast("Step notes & observed result saved.", "pass");
  } catch (err) {
    showToast(`Failed to save notes: ${(err as Error).message}`, "fail");
  }
}

async function executeDataActionFlow(
  actionId: string,
  mode: "DRY_RUN" | "EXECUTE",
  confirmPhrase?: string,
  inModal = false,
): Promise<void> {
  const action = state.catalog?.dataActions.find((a) => a.id === actionId);
  if (!action) return;

  if (mode === "EXECUTE" && action.requiresConfirmPhrase && !inModal) {
    openDataActionModal(actionId);
    return;
  }

  const params = getActionParams(actionId);
  if (inModal && state.modal.kind === "data-action") {
    state.modal.busy = true;
    render();
  } else {
    state.runningActionId = actionId;
    render();
  }

  try {
    const res = await runDataAction(state.activeRunId, actionId, {
      mode,
      params,
      confirmPhrase,
    });
    const combined = [
      res.summary ? `# ${res.summary}` : "",
      res.stdout ?? "",
      res.preview && !res.stdout ? res.preview : "",
      res.stderr ? `[stderr]\n${res.stderr}` : "",
      res.error ? `[error] ${res.error}` : "",
    ]
      .filter(Boolean)
      .join("\n\n");

    const text = combined || "(Action completed with no output)";
    state.consoleOutput = {
      title: action.title,
      mode,
      ok: res.ok,
      content: text,
      durationMs: res.durationMs,
    };

    if (inModal && state.modal.kind === "data-action") {
      state.modal.busy = false;
      state.modal.output = text;
      state.modal.outputMode = mode;
      state.modal.outputOk = res.ok;
    } else {
      state.runningActionId = null;
    }

    state.actionLogs = await getActionLogs(state.activeRunId).catch(() => state.actionLogs);
    showToast(
      res.ok ? `${action.title} (${mode}) completed.` : `${action.title} failed.`,
      res.ok ? "pass" : "fail",
    );
  } catch (err) {
    const msg = (err as Error).message;
    if (inModal && state.modal.kind === "data-action") {
      state.modal.busy = false;
      state.modal.output = `Error: ${msg}`;
      state.modal.outputMode = mode;
      state.modal.outputOk = false;
    } else {
      state.runningActionId = null;
      state.consoleOutput = {
        title: action.title,
        mode,
        ok: false,
        content: `Error: ${msg}`,
      };
    }
    showToast(`Data action error: ${msg}`, "fail");
  }
  render();
}

// ============================================================================
// Delegated Event Handlers
// ============================================================================

document.addEventListener("click", async (event) => {
  const target = (event.target as HTMLElement | null)?.closest<HTMLElement>("[data-action]");
  if (!target) return;

  const action = target.getAttribute("data-action");
  if (!action) return;

  switch (action) {
    case "retry-boot":
      state.loading = true;
      state.bootError = null;
      await bootstrap();
      break;

    case "dismiss-toast": {
      const id = Number(target.getAttribute("data-toast-id"));
      state.toasts = state.toasts.filter((item) => item.id !== id);
      renderToastsOnly();
      break;
    }

    case "switch-view": {
      const view = target.getAttribute("data-view") as ViewId;
      state.activeView = view;
      if (view === "datalab") {
        state.actionLogs = await getActionLogs(state.activeRunId).catch(() => state.actionLogs);
      }
      render();
      break;
    }

    case "toggle-theme":
      state.theme = state.theme === "dark" ? "light" : "dark";
      localStorage.setItem(STORAGE_THEME, state.theme);
      render();
      break;

    case "toggle-locale":
      state.locale = state.locale === "en" ? "ar" : "en";
      localStorage.setItem(STORAGE_LOCALE, state.locale);
      render();
      break;

    case "open-palette":
      state.searchOpen = true;
      state.searchQuery = "";
      state.paletteSelectedIdx = 0;
      render();
      window.setTimeout(() => document.getElementById("palette-search-input")?.focus(), 10);
      break;

    case "close-palette-backdrop":
      if (event.target === target) {
        state.searchOpen = false;
        render();
      }
      break;

    case "palette-select": {
      const idx = Number(target.getAttribute("data-idx"));
      const hits = buildPaletteHits(state.searchQuery);
      const hit = hits[idx];
      state.searchOpen = false;
      if (hit) hit.action();
      else render();
      break;
    }

    case "open-step":
    case "select-step": {
      const stepId = target.getAttribute("data-step-id") ?? "";
      if (stepId) openStep(stepId);
      break;
    }

    case "toggle-rail-act": {
      const actId = target.getAttribute("data-act-id") ?? "";
      if (state.expandedActs.has(actId)) state.expandedActs.delete(actId);
      else state.expandedActs.add(actId);
      render();
      break;
    }

    case "learning-tab": {
      state.activeLearningTab = (target.getAttribute("data-tab") as LearningTab) || "why";
      render();
      break;
    }

    case "check-kind-filter": {
      state.activeCheckKind = (target.getAttribute("data-kind") as CheckKind | "ALL") || "ALL";
      render();
      break;
    }

    case "toggle-check-help": {
      const stepId = target.getAttribute("data-step-id") ?? "";
      const checkId = target.getAttribute("data-check-id") ?? "";
      if (!stepId || !checkId) break;
      const key = `${stepId}:${checkId}`;
      if (state.expandedCheckHelp.has(key)) state.expandedCheckHelp.delete(key);
      else state.expandedCheckHelp.add(key);
      render();
      // The help button is recreated by render(); return focus to it for keyboard users.
      document
        .querySelector<HTMLButtonElement>(
          `[data-action="toggle-check-help"][data-step-id="${stepId}"][data-check-id="${checkId}"]`,
        )
        ?.focus();
      break;
    }

    case "bulk-check": {
      const stepId = target.getAttribute("data-step-id") ?? "";
      const checked = target.getAttribute("data-checked") === "true";
      const step = state.catalog ? flattenSteps(state.catalog).find((s) => s.id === stepId) : null;
      if (!step) break;
      const st = ensureStepState(stepId);
      for (const c of step.checks) {
        st.checks[c.id] = checked;
      }
      render();
      try {
        await bulkToggleChecks(state.activeRunId, stepId, checked);
        showToast(checked ? "All sub-checks marked complete." : "All sub-checks cleared.", "pass");
      } catch (err) {
        showToast(`Failed to update checks: ${(err as Error).message}`, "fail");
      }
      break;
    }

    case "set-verdict": {
      const stepId = target.getAttribute("data-step-id") ?? "";
      const verdict = target.getAttribute("data-verdict") as StepVerdict;
      const st = ensureStepState(stepId);
      st.verdict = verdict;
      render();
      try {
        await updateStep(state.activeRunId, stepId, {
          verdict,
          observedResult: st.observedResult,
          notes: st.notes,
        });
        showToast(`Step verdict set to ${verdictLabel(verdict)}.`, "pass");
      } catch (err) {
        showToast(`Failed to update verdict: ${(err as Error).message}`, "fail");
      }
      break;
    }

    case "save-step-notes": {
      const stepId = target.getAttribute("data-step-id") ?? "";
      await persistStepNotes(stepId, false);
      break;
    }

    case "copy-text": {
      const copyVal = target.getAttribute("data-copy") ?? "";
      if (copyVal && navigator.clipboard) {
        try {
          await navigator.clipboard.writeText(copyVal);
          const preview = copyVal.replace(/\s+/g, " ").trim();
          const label = preview.length > 68 ? `${preview.slice(0, 65)}…` : preview;
          showToast(`Copied: ${label}`, "info");
        } catch {
          showToast("Clipboard permission denied.", "warn");
        }
      }
      break;
    }

    case "probe-stack": {
      state.probing = true;
      render();
      try {
        state.probeReport = await probeStack(state.activeRunId);
        showToast(
          `Stack probed: ${state.probeReport.healthyCount}/${state.probeReport.totalCount} services reachable.`,
          state.probeReport.healthyCount === state.probeReport.totalCount ? "pass" : "warn",
        );
      } catch (err) {
        showToast(`Probe failed: ${(err as Error).message}`, "fail");
      } finally {
        state.probing = false;
        render();
      }
      break;
    }

    case "open-new-run-modal":
      state.modal = { kind: "run", mode: "create" };
      render();
      break;

    case "open-edit-run-modal":
      state.modal = { kind: "run", mode: "edit" };
      render();
      break;

    case "open-defect-modal":
      state.modal = { kind: "defect", stepId: target.getAttribute("data-step-id") ?? "" };
      render();
      break;

    case "open-data-action-modal": {
      const actionId = target.getAttribute("data-action-id") ?? "";
      if (actionId) openDataActionModal(actionId);
      break;
    }

    case "close-modal":
      state.modal = { kind: "none" };
      render();
      break;

    case "close-modal-backdrop":
      if (event.target === target) {
        state.modal = { kind: "none" };
        render();
      }
      break;

    case "delete-active-run": {
      if (state.runs.length <= 1) break;
      const run = activeRun();
      if (!run) break;
      if (!window.confirm(`Delete UAT run "${run.name}" permanently?`)) break;
      try {
        await deleteRun(run.id);
        state.runs = state.runs.filter((r) => r.id !== run.id);
        state.modal = { kind: "none" };
        showToast(`Deleted run "${run.name}".`, "warn");
        await selectRun(state.runs[0].id);
      } catch (err) {
        showToast(`Failed to delete run: ${(err as Error).message}`, "fail");
      }
      break;
    }

    case "delete-defect": {
      const defectId = target.getAttribute("data-defect-id") ?? "";
      if (!defectId || !window.confirm("Delete this defect?")) break;
      try {
        await deleteDefect(defectId);
        if (state.progress) {
          state.progress.defects = state.progress.defects.filter((d) => d.id !== defectId);
        }
        showToast("Defect deleted.", "info");
        render();
      } catch (err) {
        showToast(`Delete failed: ${(err as Error).message}`, "fail");
      }
      break;
    }

    case "datalab-category":
      state.dataLabCategory = (target.getAttribute("data-category") as DataActionCategory | "ALL") || "ALL";
      render();
      break;

    case "datalab-dry-run": {
      const actionId = target.getAttribute("data-action-id") ?? "";
      if (actionId) await executeDataActionFlow(actionId, "DRY_RUN", undefined, false);
      break;
    }

    case "datalab-execute": {
      const actionId = target.getAttribute("data-action-id") ?? "";
      if (actionId) await executeDataActionFlow(actionId, "EXECUTE", undefined, false);
      break;
    }

    case "modal-run-action": {
      if (state.modal.kind !== "data-action") break;
      const mode = target.getAttribute("data-mode") as "DRY_RUN" | "EXECUTE";
      await executeDataActionFlow(state.modal.actionId, mode, state.modal.confirmPhrase, true);
      break;
    }

    case "refresh-action-logs":
      state.actionLogs = await getActionLogs(state.activeRunId).catch(() => state.actionLogs);
      render();
      break;

    case "open-coverage-tab":
    case "coverage-tab":
      state.activeView = "coverage";
      state.coverageTab = (target.getAttribute("data-tab") as CoverageTab) || "workers";
      render();
      break;

    case "coverage-portal-filter":
      state.coveragePortalFilter = (target.getAttribute("data-portal") as PortalId | "ALL") || "ALL";
      render();
      break;

    case "run-compare": {
      if (!state.compareRunAId || !state.compareRunBId) break;
      state.comparing = true;
      render();
      try {
        state.comparison = await compareRuns(state.compareRunAId, state.compareRunBId);
        showToast("Run comparison ready.", "pass");
      } catch (err) {
        showToast(`Comparison failed: ${(err as Error).message}`, "fail");
      } finally {
        state.comparing = false;
        render();
      }
      break;
    }

    case "compare-filter":
      state.diffFilter = (target.getAttribute("data-filter") as ComparisonCategory | "ALL" | "DIFF_ONLY") || "ALL";
      render();
      break;
  }
});

document.addEventListener("change", async (event) => {
  const el = event.target as HTMLInputElement | HTMLSelectElement | null;
  if (!el) return;
  const action = el.getAttribute("data-action");
  if (!action) return;

  switch (action) {
    case "switch-run":
      await selectRun(el.value);
      break;

    case "rail-act-filter":
      state.railActFilter = el.value;
      if (el.value) state.expandedActs.add(el.value);
      render();
      break;

    case "toggle-check": {
      const input = el as HTMLInputElement;
      const stepId = input.getAttribute("data-step-id") ?? "";
      const checkId = input.getAttribute("data-check-id") ?? "";
      const checked = input.checked;
      const st = ensureStepState(stepId);
      st.checks[checkId] = checked;
      if (checked && st.verdict === "NOT_STARTED") {
        st.verdict = "IN_PROGRESS";
      }
      render();
      try {
        await toggleCheck(state.activeRunId, stepId, checkId, checked);
      } catch (err) {
        st.checks[checkId] = !checked;
        render();
        showToast(`Check update failed: ${(err as Error).message}`, "fail");
      }
      break;
    }

    case "defect-status": {
      const defectId = el.getAttribute("data-defect-id") ?? "";
      const status = el.value as DefectStatus;
      try {
        const updated = await updateDefect(defectId, { status });
        if (state.progress) {
          const idx = state.progress.defects.findIndex((d) => d.id === defectId);
          if (idx >= 0) state.progress.defects[idx] = updated;
        }
        showToast(`Defect status updated to ${status}.`, "pass");
        render();
      } catch (err) {
        showToast(`Status update failed: ${(err as Error).message}`, "fail");
      }
      break;
    }

    case "datalab-param": {
      const actionId = el.getAttribute("data-action-id") ?? "";
      const paramName = el.getAttribute("data-param-name") ?? "";
      if (!state.paramDrafts[actionId]) state.paramDrafts[actionId] = {};
      state.paramDrafts[actionId][paramName] = el.value;
      break;
    }

    case "compare-select-a":
      state.compareRunAId = el.value;
      render();
      break;

    case "compare-select-b":
      state.compareRunBId = el.value;
      render();
      break;

    case "import-snapshot-file": {
      const input = el as HTMLInputElement;
      const file = input.files?.[0];
      if (!file) break;
      try {
        const text = await file.text();
        const parsed = JSON.parse(text);
        const imported = await importRunSnapshot(parsed);
        state.runs = [imported, ...state.runs];
        showToast(`Imported run "${imported.name}" successfully.`, "pass");
        await selectRun(imported.id);
      } catch (err) {
        showToast(`Import failed: ${(err as Error).message}`, "fail");
      } finally {
        input.value = "";
      }
      break;
    }
  }
});

document.addEventListener("input", (event) => {
  const el = event.target as HTMLInputElement | HTMLTextAreaElement | null;
  if (!el) return;
  const action = el.getAttribute("data-action");
  if (!action) return;

  switch (action) {
    case "rail-search":
      state.railSearch = el.value;
      render();
      break;

    case "coverage-search":
      state.coverageSearch = el.value;
      render();
      break;

    case "palette-input":
      state.searchQuery = el.value;
      state.paletteSelectedIdx = 0;
      render();
      break;

    case "datalab-param": {
      const actionId = el.getAttribute("data-action-id") ?? "";
      const paramName = el.getAttribute("data-param-name") ?? "";
      if (!state.paramDrafts[actionId]) state.paramDrafts[actionId] = {};
      state.paramDrafts[actionId][paramName] = el.value;
      break;
    }

    case "modal-confirm-phrase":
      if (state.modal.kind === "data-action") {
        state.modal.confirmPhrase = el.value;
        render();
      }
      break;

    case "step-observed-input":
    case "step-notes-input": {
      const stepId = el.getAttribute("data-step-id") ?? "";
      const st = ensureStepState(stepId);
      if (action === "step-observed-input") st.observedResult = el.value;
      else st.notes = el.value;
      state.notesDirty = true;
      const ind = document.getElementById("notes-save-indicator");
      if (ind) ind.textContent = "Unsaved changes (auto-saves shortly)…";
      if (notesDebounceTimer !== null) window.clearTimeout(notesDebounceTimer);
      notesDebounceTimer = window.setTimeout(() => {
        void persistStepNotes(stepId, true);
      }, 950);
      break;
    }
  }
});

document.addEventListener("submit", async (event) => {
  const form = event.target as HTMLFormElement | null;
  if (!form) return;

  if (form.id === "run-modal-form") {
    event.preventDefault();
    const mode = form.getAttribute("data-mode") as "create" | "edit";
    const fd = new FormData(form);
    const serviceUrls: Partial<ServiceUrls> = {};
    for (const [k, v] of fd.entries()) {
      if (k.startsWith("url_")) {
        const key = k.slice(4) as keyof ServiceUrls;
        const val = String(v).trim();
        if (!val) continue;
        if (key === "postgresPort" || key === "redisPort") {
          const num = Number(val);
          if (Number.isFinite(num) && num > 0) serviceUrls[key] = Math.trunc(num);
        } else {
          serviceUrls[key] = val;
        }
      }
    }

    const payload = {
      name: String(fd.get("name") ?? "").trim(),
      stackProfile: (String(fd.get("stackProfile") ?? "LOCAL") as StackProfile) || "LOCAL",
      testerName: String(fd.get("testerName") ?? "QA Engineer").trim(),
      notes: String(fd.get("notes") ?? "").trim(),
      serviceUrls,
    };

    try {
      if (mode === "create") {
        const created = await createRun(payload);
        state.runs = [created, ...state.runs];
        state.modal = { kind: "none" };
        showToast(`Created UAT run "${created.name}".`, "pass");
        await selectRun(created.id);
      } else {
        const run = activeRun();
        if (!run) return;
        const updated = await updateRun(run.id, payload);
        state.runs = state.runs.map((r) => (r.id === updated.id ? updated : r));
        if (state.progress) state.progress.run = updated;
        state.modal = { kind: "none" };
        showToast("Run settings updated.", "pass");
        render();
      }
    } catch (err) {
      showToast(`Failed to save run: ${(err as Error).message}`, "fail");
    }
  } else if (form.id === "defect-modal-form") {
    event.preventDefault();
    const fd = new FormData(form);
    const stepId = String(fd.get("stepId") ?? "").trim() || null;
    try {
      const defect = await createDefect(state.activeRunId, {
        stepId,
        title: String(fd.get("title") ?? "").trim(),
        severity: (String(fd.get("severity") ?? "HIGH") as DefectSeverity) || "HIGH",
        stack: (String(fd.get("stack") ?? "BOTH") as DefectStack) || "BOTH",
        description: String(fd.get("description") ?? "").trim(),
        expectedBehavior: String(fd.get("expectedBehavior") ?? "").trim() || undefined,
        actualBehavior: String(fd.get("actualBehavior") ?? "").trim() || undefined,
      });
      if (state.progress) {
        state.progress.defects = [defect, ...state.progress.defects];
      }
      state.modal = { kind: "none" };
      showToast(`Defect "${defect.title}" logged.`, "pass");
      render();
    } catch (err) {
      showToast(`Failed to log defect: ${(err as Error).message}`, "fail");
    }
  }
});

// Keyboard shortcuts: Ctrl+K / Cmd+K, Escape, Arrow navigation in palette, j/k in Story Mode
document.addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    state.searchOpen = !state.searchOpen;
    if (state.searchOpen) {
      state.searchQuery = "";
      state.paletteSelectedIdx = 0;
    }
    render();
    if (state.searchOpen) {
      window.setTimeout(() => document.getElementById("palette-search-input")?.focus(), 10);
    }
    return;
  }

  if (event.key === "Escape") {
    if (state.searchOpen) {
      state.searchOpen = false;
      render();
      return;
    }
    if (state.modal.kind !== "none") {
      state.modal = { kind: "none" };
      render();
      return;
    }
  }

  if (state.searchOpen) {
    const hits = buildPaletteHits(state.searchQuery);
    if (event.key === "ArrowDown" && hits.length > 0) {
      event.preventDefault();
      state.paletteSelectedIdx = (state.paletteSelectedIdx + 1) % hits.length;
      render();
      return;
    }
    if (event.key === "ArrowUp" && hits.length > 0) {
      event.preventDefault();
      state.paletteSelectedIdx = (state.paletteSelectedIdx - 1 + hits.length) % hits.length;
      render();
      return;
    }
    if (event.key === "Enter" && hits.length > 0) {
      event.preventDefault();
      const hit = hits[Math.min(state.paletteSelectedIdx, hits.length - 1)];
      state.searchOpen = false;
      if (hit) hit.action();
      return;
    }
    return;
  }

  // Ignore single-key shortcuts when typing in a form field
  const tag = (event.target as HTMLElement | null)?.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
  if (state.modal.kind !== "none") return;

  if (state.activeView === "story" && state.catalog) {
    const all = flattenSteps(state.catalog);
    const idx = all.findIndex((s) => s.id === state.activeStepId);
    if (event.key === "j" && idx >= 0 && idx < all.length - 1) {
      event.preventDefault();
      openStep(all[idx + 1].id);
    } else if (event.key === "k" && idx > 0) {
      event.preventDefault();
      openStep(all[idx - 1].id);
    }
  }
});

void bootstrap();
