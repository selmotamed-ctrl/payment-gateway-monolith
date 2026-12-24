// Data Lab view: 23 setup/reset/time-shift actions with preflight, dry-run preview, phrase guard and audit log.
import {
  DATA_LAB_ACTIONS_V3,
  getDataLabActionV3,
} from "../../../../catalog/datalab.ts";
import type { DataLabActionMeta } from "../../../../catalog/types.ts";
import {
  datalabPreflight,
  datalabPreview,
  datalabRun,
  type PreflightResult,
  type PreviewResult,
  type RunActionResponse,
} from "../api.ts";
import { h, formatDateTime } from "../dom.ts";
import { t } from "../i18n.ts";
import { navigate } from "../router.ts";
import { readSessionJson, runStorageKey, writeSessionJson } from "../storage.ts";
import type { ViewContext } from "../context.ts";

interface PersistedDataLabState {
  lastActionId: string | null;
  filter: string;
  params: Record<string, string>;
  confirm: string;
  preflight: PreflightResult | null;
  preview: PreviewResult | null;
  run: RunActionResponse | null;
  error: string | null;
}

const dlState: PersistedDataLabState & {
  busy: "preflight" | "preview" | "run" | null;
} = {
  lastActionId: null,
  filter: "",
  params: {},
  confirm: "",
  preflight: null,
  preview: null,
  run: null,
  busy: null,
  error: null,
};

let loadedDlRunId: string | null = null;

function persistDlState(runId: string): void {
  const snapshot: PersistedDataLabState = {
    lastActionId: dlState.lastActionId,
    filter: dlState.filter,
    params: dlState.params,
    confirm: dlState.confirm,
    preflight: dlState.preflight,
    preview: dlState.preview,
    run: dlState.run,
    error: dlState.error,
  };
  writeSessionJson(runStorageKey(runId, "datalab"), snapshot);
}

function ensureDlRunState(runId: string): void {
  if (loadedDlRunId === runId) return;
  loadedDlRunId = runId;
  const stored = readSessionJson<Partial<PersistedDataLabState>>(runStorageKey(runId, "datalab"), {});
  dlState.lastActionId = typeof stored.lastActionId === "string" ? stored.lastActionId : null;
  dlState.filter = typeof stored.filter === "string" ? stored.filter : "";
  dlState.params =
    stored.params && typeof stored.params === "object" && !Array.isArray(stored.params)
      ? { ...(stored.params as Record<string, string>) }
      : {};
  dlState.confirm = typeof stored.confirm === "string" ? stored.confirm : "";
  dlState.preflight = stored.preflight ?? null;
  dlState.preview = stored.preview ?? null;
  dlState.run = stored.run ?? null;
  dlState.busy = null;
  dlState.error = typeof stored.error === "string" ? stored.error : null;
}

function defaultsFor(action: DataLabActionMeta): Record<string, string> {
  const values: Record<string, string> = {};
  for (const param of action.params) {
    values[param.name] = param.defaultValue ?? "";
  }
  return values;
}

function collectParams(action: DataLabActionMeta): Record<string, string> {
  const out: Record<string, string> = {};
  for (const param of action.params) {
    const value = dlState.params[param.name] ?? param.defaultValue ?? "";
    if (value.trim().length > 0) out[param.name] = value.trim();
  }
  return out;
}

function renderChecks(checks: Array<{ code: string; label: string; ok: boolean; detail: string }>): HTMLElement {
  const list = h("ul", { class: "v3-check-list" });
  for (const check of checks) {
    list.appendChild(
      h(
        "li",
        { class: check.ok ? "is-ok" : "is-fail" },
        h("span", { class: `v3-dot v3-dot-${check.ok ? "ok" : "bad"}`, "aria-hidden": "true" }),
        h("div", null, h("strong", null, check.label), h("p", { class: "v3-muted v3-small" }, `${check.code} · ${check.detail}`)),
      ),
    );
  }
  return list;
}

function renderActionList(ctx: ViewContext, selectedId: string | null): HTMLElement {
  const root = h("div", { class: "v3-card v3-dl-list" });
  root.appendChild(h("h2", null, "Data Lab actions"));
  const filter = h("input", {
    type: "search",
    class: "v3-input",
    placeholder: t("dataLabFilter"),
    value: dlState.filter,
  }) as HTMLInputElement;
  const list = h("div", { class: "v3-dl-items" });

  const paint = () => {
    list.replaceChildren();
    const q = dlState.filter.trim().toLowerCase();
    const actions = DATA_LAB_ACTIONS_V3.filter((action) => {
      if (!q) return true;
      return `${action.id} ${action.title} ${action.category} ${action.description}`.toLowerCase().includes(q);
    });
    if (actions.length === 0) {
      list.appendChild(h("p", { class: "v3-muted" }, t("dataLabNoMatch")));
      return;
    }
    for (const action of actions) {
      const active = action.id === selectedId;
      list.appendChild(
        h(
          "button",
          {
            type: "button",
            class: active ? "v3-dl-item is-active" : "v3-dl-item",
            "data-action-id": action.id,
            onClick: () => navigate(`/data-lab?action=${encodeURIComponent(action.id)}`),
          },
          h("strong", null, action.title),
          h("code", { class: "v3-small" }, action.id),
          h(
            "span",
            { class: "v3-dl-item-meta" },
            h("span", { class: "v3-chip" }, action.category),
            h("span", { class: `v3-plane-chip plane-${action.plane.startsWith("Live") ? "live" : "sandbox"}` }, action.plane),
            h("span", { class: `v3-risk-chip risk-${action.risk.toLowerCase()}` }, action.risk),
          ),
        ),
      );
    }
  };
  filter.addEventListener("input", () => {
    dlState.filter = filter.value;
    persistDlState(ctx.state.activeRunId);
    paint();
  });
  paint();
  root.appendChild(filter);
  root.appendChild(list);
  return root;
}

function renderDetail(ctx: ViewContext, action: DataLabActionMeta): HTMLElement {
  const card = h("div", { class: "v3-card v3-dl-detail", "data-dl-action": action.id });
  card.appendChild(
    h(
      "div",
      { class: "v3-dl-detail-head" },
      h("div", null, h("h2", null, action.title), h("code", { class: "v3-small" }, action.id)),
      h(
        "div",
        { class: "v3-chip-row" },
        h("span", { class: "v3-chip" }, action.category),
        h("span", { class: `v3-plane-chip plane-${action.plane.startsWith("Live") ? "live" : "sandbox"}` }, action.plane),
        h("span", { class: `v3-risk-chip risk-${action.risk.toLowerCase()}` }, action.risk),
        h("span", { class: "v3-chip" }, action.mutates ? "Mutates Sandbox" : "Read-only"),
      ),
    ),
  );
  card.appendChild(h("p", null, action.description));
  card.appendChild(
    h(
      "div",
      { class: "v3-safety-banner" },
      action.plane === "Live (read-only)"
        ? "Live read-only lookup: no record is written. Sandbox setup, reset and time-shift actions are fenced to the Sandbox plane."
        : "LIVE fence: this action runs only when the target database reports the SANDBOX execution plane. LIVE writes are refused.",
    ),
  );
  card.appendChild(
    h(
      "dl",
      { class: "v3-facts" },
      h("dt", null, t("cleanupHint")),
      h("dd", null, action.cleanup),
      ...(action.replaces && action.replaces.length > 0
        ? [h("dt", null, t("replacesLabel")), h("dd", null, action.replaces.join(", "))]
        : []),
    ),
  );

  // Parameters
  if (action.params.length > 0) {
    const grid = h("div", { class: "v3-param-grid" });
    for (const param of action.params) {
      const current = dlState.params[param.name] ?? param.defaultValue ?? "";
      let input: HTMLInputElement | HTMLSelectElement;
      if (param.type === "select" && param.options) {
        const select = h("select", {
          class: "v3-input",
          "data-dl-param": param.name,
          onChange: (event: Event) => {
            dlState.params[param.name] = (event.target as HTMLSelectElement).value;
            persistDlState(ctx.state.activeRunId);
          },
        }) as HTMLSelectElement;
        if (!param.required) select.appendChild(h("option", { value: "" }, "—"));
        for (const option of param.options) {
          select.appendChild(
            h("option", { value: option, ...(option === current ? { selected: true } : {}) }, option),
          );
        }
        input = select;
      } else if (param.type === "boolean") {
        const select = h("select", {
          class: "v3-input",
          "data-dl-param": param.name,
          onChange: (event: Event) => {
            dlState.params[param.name] = (event.target as HTMLSelectElement).value;
            persistDlState(ctx.state.activeRunId);
          },
        }) as HTMLSelectElement;
        for (const option of ["true", "false"]) {
          select.appendChild(
            h("option", { value: option, ...(option === current ? { selected: true } : {}) }, option),
          );
        }
        input = select;
      } else {
        input = h("input", {
          type: "text",
          class: "v3-input",
          placeholder: param.placeholder ?? param.defaultValue ?? param.label,
          value: current,
          "data-dl-param": param.name,
          onInput: (event: Event) => {
            dlState.params[param.name] = (event.target as HTMLInputElement).value;
            persistDlState(ctx.state.activeRunId);
          },
        }) as HTMLInputElement;
      }
      grid.appendChild(
        h(
          "label",
          { class: "v3-field" },
          h(
            "span",
            null,
            param.label,
            " ",
            h("span", { class: "v3-muted v3-small" }, param.required ? `(${t("requiredLabel")})` : `(${t("optionalLabel")})`),
          ),
          input,
          param.help ? h("span", { class: "v3-muted v3-small" }, param.help) : null,
        ),
      );
    }
    card.appendChild(h("h3", null, t("params")));
    card.appendChild(grid);
  }

  if (action.mutates) {
    const confirmInput = h("input", {
      type: "text",
      class: "v3-input v3-mono",
      placeholder: t("confirmationPhrase"),
      value: dlState.confirm,
      "data-uat-v3-confirm-phrase": "true",
      onInput: (event: Event) => {
        dlState.confirm = (event.target as HTMLInputElement).value;
        persistDlState(ctx.state.activeRunId);
        updateButtons();
      },
    }) as HTMLInputElement;
    const phraseHint = action.confirmPhrase
      ? h(
          "p",
          { class: "v3-phrase-hint" },
          "Type exactly: ",
          h("code", null, action.confirmPhrase),
        )
      : null;
    card.appendChild(
      h(
        "div",
        { class: "v3-confirm-box" },
        h("label", { class: "v3-field" }, h("span", null, t("confirmationPhrase")), confirmInput),
        phraseHint,
        h("p", { class: "v3-muted v3-small", "data-uat-v3-confirm-status": "true" }, confirmStatus(action)),
      ),
    );
  }

  if (dlState.error) {
    card.appendChild(h("div", { class: "v3-callout tone-danger", "data-uat-v3-dl-error": "true" }, dlState.error));
  }

  const buttons = h(
    "div",
    { class: "v3-action-row" },
    h(
      "button",
      {
        type: "button",
        class: "v3-btn",
        "data-uat-v3-dl-preflight": "true",
        disabled: dlState.busy !== null,
        onClick: () => void invoke(ctx, action, "preflight"),
      },
      dlState.busy === "preflight" ? t("loading") : t("preflight"),
    ),
    h(
      "button",
      {
        type: "button",
        class: "v3-btn",
        "data-uat-v3-dl-preview": "true",
        disabled: dlState.busy !== null,
        onClick: () => void invoke(ctx, action, "preview"),
      },
      dlState.busy === "preview" ? t("loading") : t("preview"),
    ),
    h(
      "button",
      {
        type: "button",
        class: "v3-btn v3-btn-primary",
        "data-uat-v3-dl-run": "true",
        disabled: dlState.busy !== null || !runAllowed(action),
        onClick: () => void invoke(ctx, action, "run"),
      },
      dlState.busy === "run" ? t("loading") : t("runAction"),
    ),
  );
  card.appendChild(buttons);

  function updateButtons(): void {
    const runButton = buttons.querySelector("[data-uat-v3-dl-run]") as HTMLButtonElement | null;
    if (runButton) runButton.disabled = dlState.busy !== null || !runAllowed(action);
    const status = card.querySelector("[data-uat-v3-confirm-status]") as HTMLElement | null;
    if (status) status.textContent = confirmStatus(action);
  }

  // Results
  if (dlState.preflight) {
    const box = h("section", { class: "v3-result-box", "data-uat-v3-dl-preflight-result": "true" });
    box.appendChild(
      h(
        "h3",
        null,
        `Preflight · ${dlState.preflight.ok ? "PASSED" : "FAILED"} · ${formatDateTime(dlState.preflight.checkedAt)}`,
      ),
    );
    box.appendChild(renderChecks(dlState.preflight.checks));
    card.appendChild(box);
  }
  if (dlState.preview) {
    const box = h("section", { class: "v3-result-box", "data-uat-v3-dl-preview-result": "true" });
    box.appendChild(h("h3", null, `${t("preview")} · ${dlState.preview.summary}`));
    box.appendChild(h("p", { class: "v3-small v3-muted" }, `${t("planeLabel")}: ${dlState.preview.plane} · mutates: ${dlState.preview.mutates ? "yes" : "no"}`));
    box.appendChild(h("pre", { class: "v3-json" }, JSON.stringify(dlState.preview.preview, null, 2)));
    card.appendChild(box);
  }
  if (dlState.run) {
    const run = dlState.run;
    const box = h("section", {
      class: `v3-result-box ${run.ok ? "is-ok" : "is-fail"}`,
      "data-uat-v3-dl-run-result": "true",
    });
    box.appendChild(
      h(
        "h3",
        null,
        `${t("result")} · ${run.ok ? t("runSucceeded") : t("runFailed")} · ${run.durationMs} ms`,
      ),
    );
    if (run.didForYou.length > 0) {
      box.appendChild(h("h4", null, t("didForYou")));
      box.appendChild(h("ul", { class: "v3-list" }, run.didForYou.map((line) => h("li", null, line))));
    }
    if (run.error) {
      box.appendChild(
        h("div", { class: "v3-callout tone-danger" }, `${run.error.code} at ${run.error.step}: ${run.error.message}`),
      );
    }
    if (run.result !== undefined) {
      box.appendChild(h("pre", { class: "v3-json" }, JSON.stringify(run.result, null, 2)));
    }
    box.appendChild(h("p", { class: "v3-small v3-muted" }, `${t("cleanupHint")}: ${run.cleanup} · log ${run.logId}`));
    card.appendChild(box);
  }
  return card;
}

function confirmStatus(action: DataLabActionMeta): string {
  if (!action.mutates) return "Read-only action: no confirmation phrase needed.";
  if (!action.confirmPhrase) return "No confirmation phrase configured.";
  return dlState.confirm === action.confirmPhrase
    ? "Confirmation phrase matches."
    : t("confirmationMismatch");
}

function runAllowed(action: DataLabActionMeta): boolean {
  if (!action.mutates) return true;
  if (!action.confirmPhrase) return true;
  return dlState.confirm === action.confirmPhrase;
}

async function invoke(
  ctx: ViewContext,
  action: DataLabActionMeta,
  mode: "preflight" | "preview" | "run",
): Promise<void> {
  dlState.busy = mode;
  dlState.error = null;
  ctx.rerender();
  try {
    const params = collectParams(action);
    if (mode === "preflight") {
      dlState.preflight = await datalabPreflight(action.id, params);
    } else if (mode === "preview") {
      dlState.preview = await datalabPreview(action.id, params);
    } else {
      dlState.run = await datalabRun(action.id, params, action.mutates ? dlState.confirm : undefined);
      await ctx.refreshState();
    }
  } catch (error) {
    dlState.error = error instanceof Error ? error.message : String(error);
  } finally {
    dlState.busy = null;
    persistDlState(ctx.state.activeRunId);
    ctx.rerender();
  }
}

export function renderDataLab(ctx: ViewContext, actionId: string | null): HTMLElement {
  ensureDlRunState(ctx.state.activeRunId);
  const root = h("div", { class: "v3-view v3-datalab" });
  root.appendChild(
    h(
      "div",
      { class: "v3-page-head" },
      h("div", null, h("h1", null, t("dataLabTitle")), h("p", { class: "v3-muted" }, t("dataLabSafety"))),
      h("span", { class: "v3-chip" }, `${DATA_LAB_ACTIONS_V3.length} actions`),
    ),
  );

  const action = actionId ? getDataLabActionV3(actionId) : null;
  if (action && dlState.lastActionId !== action.id) {
    dlState.lastActionId = action.id;
    dlState.params = defaultsFor(action);
    dlState.confirm = "";
    dlState.preflight = null;
    dlState.preview = null;
    dlState.run = null;
    dlState.error = null;
    persistDlState(ctx.state.activeRunId);
  }

  const layout = h("div", { class: "v3-datalab-layout" });
  layout.appendChild(renderActionList(ctx, action?.id ?? null));
  const right = h("div", { class: "v3-datalab-right" });
  if (action) {
    right.appendChild(renderDetail(ctx, action));
  } else {
    right.appendChild(
      h(
        "div",
        { class: "v3-card v3-empty-card" },
        h("h2", null, t("navDataLab")),
        h("p", { class: "v3-muted" }, t("selectAction")),
      ),
    );
  }

  // SQLite audit log
  const logCard = h("section", { class: "v3-card", "data-uat-v3-dl-logs": "true" });
  logCard.appendChild(h("h2", null, t("auditLog")));
  if (ctx.state.actionLogs.length === 0) {
    logCard.appendChild(h("p", { class: "v3-muted" }, t("noAudit")));
  } else {
    const list = h("ul", { class: "v3-log-list" });
    for (const row of ctx.state.actionLogs.slice(0, 50)) {
      list.appendChild(
        h(
          "li",
          { class: row.ok ? "is-ok" : "is-fail" },
          h("span", { class: `v3-dot v3-dot-${row.ok ? "ok" : "bad"}`, "aria-hidden": "true" }),
          h("div", null, h("strong", null, row.actionId), h("p", { class: "v3-muted v3-small" }, `${row.summary} · ${row.durationMs} ms · ${formatDateTime(row.createdAt)}`)),
        ),
      );
    }
    logCard.appendChild(list);
  }
  right.appendChild(logCard);
  layout.appendChild(right);
  root.appendChild(layout);
  return root;
}
