import { stepTitle } from "../lesson.ts";
// Verification Runners & Go-Live Sign-Off: runners panel, run comparator, defects and exports.
import { STEP_BY_ID, STEPS } from "../../../../catalog/path.ts";
import { computeGateSummary, type GateSummary } from "../../../../catalog/gate.ts";
import { VERIFICATION_RUNNERS } from "../../../../catalog/runners.ts";
import type { VerificationRunnerMeta } from "../../../../catalog/types.ts";
import {
  createDefect,
  fetchRunState,
  runnerPreflight,
  runnerRun,
  type DefectRow,
  type PreflightResult,
  type RunDetail,
  type RunnerPreflight,
  type RunnerRunResponse,
} from "../api.ts";
import { h, formatDateTime } from "../dom.ts";
import { t } from "../i18n.ts";
import type { ViewContext } from "../context.ts";

type RunnerResult = PreflightResult | RunnerPreflight | RunnerRunResponse;

const signoffState: {
  phrases: Record<string, string>;
  results: Record<string, RunnerResult>;
  errors: Record<string, string>;
  busy: Record<string, string | null>;
  defectDraft: {
    stepId: string;
    title: string;
    severity: DefectRow["severity"];
    reproNotes: string;
    expectedBehavior: string;
    actualBehavior: string;
  };
  compareLeft: string;
  compareRight: string;
  compareResult: { left: RunDetail; right: RunDetail } | null;
  compareError: string | null;
  compareBusy: boolean;
  lastPrompt: string | null;
} = {
  phrases: {},
  results: {},
  errors: {},
  busy: {},
  defectDraft: {
    stepId: "",
    title: "",
    severity: "MEDIUM",
    reproNotes: "",
    expectedBehavior: "",
    actualBehavior: "",
  },
  compareLeft: "",
  compareRight: "",
  compareResult: null,
  compareError: null,
  compareBusy: false,
  lastPrompt: null,
};

async function runnerInvoke(
  ctx: ViewContext,
  runner: VerificationRunnerMeta,
  mode: "preflight" | "run",
): Promise<void> {
  signoffState.busy[runner.id] = mode;
  signoffState.errors[runner.id] = "";
  ctx.rerender();
  try {
    if (mode === "preflight") {
      signoffState.results[runner.id] = await runnerPreflight(runner.id);
    } else {
      signoffState.results[runner.id] = await runnerRun(
        runner.id,
        runner.confirmPhrase ? signoffState.phrases[runner.id] : undefined,
      );
      await ctx.refreshState();
    }
  } catch (error) {
    signoffState.errors[runner.id] = error instanceof Error ? error.message : String(error);
  } finally {
    signoffState.busy[runner.id] = null;
    ctx.rerender();
  }
}

function renderRunnerCard(ctx: ViewContext, runner: VerificationRunnerMeta): HTMLElement {
  const card = h("article", { class: "v3-card v3-runner-card", "data-runner-id": runner.id });
  card.appendChild(
    h(
      "div",
      { class: "v3-runner-head" },
      h("div", null, h("h3", null, runner.title), h("code", { class: "v3-small" }, runner.id)),
      h(
        "div",
        { class: "v3-chip-row" },
        h("span", { class: `v3-plane-chip plane-${runner.plane.includes("Test server") ? "live" : "sandbox"}` }, runner.plane),
        h("span", { class: "v3-chip" }, runner.mutates ? "Controlled" : "Read-only"),
      ),
    ),
  );
  card.appendChild(h("p", null, runner.description));
  if (runner.prerequisites.length > 0) {
    card.appendChild(h("h4", null, t("prerequisitesLabel")));
    card.appendChild(h("ul", { class: "v3-list v3-small" }, runner.prerequisites.map((line) => h("li", null, line))));
  }
  card.appendChild(
    h(
      "div",
      { class: "v3-runner-meta" },
      h("span", null, h("strong", null, `${t("commandLabel")}: `), h("code", null, runner.command)),
      runner.requiredEnv.length > 0
        ? h("span", { class: "v3-small v3-muted" }, `Server-held env: ${runner.requiredEnv.join(", ")}`)
        : null,
      h(
        "span",
        { class: "v3-small v3-muted" },
        `${t("relatedSteps")}: `,
        ...runner.stepIds.map((stepId) => {
          const step = STEP_BY_ID.get(stepId);
          return h("a", { href: step?.path ?? "/", class: "v3-step-pill" }, stepId);
        }),
      ),
    ),
  );

  if (runner.confirmPhrase) {
    const phraseInput = h("input", {
      type: "text",
      class: "v3-input v3-mono",
      placeholder: t("confirmationPhrase"),
      value: signoffState.phrases[runner.id] ?? "",
      onInput: (event: Event) => {
        signoffState.phrases[runner.id] = (event.target as HTMLInputElement).value;
        updateRunButton();
      },
    }) as HTMLInputElement;
    card.appendChild(
      h(
        "div",
        { class: "v3-confirm-box" },
        h("p", { class: "v3-phrase-hint" }, "Type exactly: ", h("code", null, runner.confirmPhrase)),
        h("label", { class: "v3-field" }, h("span", null, t("confirmationPhrase")), phraseInput),
      ),
    );
  }

  const buttons = h("div", { class: "v3-action-row" });
  const preflightButton = h(
    "button",
    {
      type: "button",
      class: "v3-btn",
      disabled: signoffState.busy[runner.id] != null,
      onClick: () => void runnerInvoke(ctx, runner, "preflight"),
    },
    signoffState.busy[runner.id] === "preflight" ? t("loading") : t("runnerPreflight"),
  );
  const runButton = h(
    "button",
    {
      type: "button",
      class: "v3-btn v3-btn-primary",
      "data-uat-v3-runner-run": runner.id,
      disabled: signoffState.busy[runner.id] != null || !runnerAllowed(runner),
      onClick: () => void runnerInvoke(ctx, runner, "run"),
    },
    signoffState.busy[runner.id] === "run" ? t("loading") : t("runnerRun"),
  ) as HTMLButtonElement;
  function updateRunButton(): void {
    runButton.disabled = signoffState.busy[runner.id] != null || !runnerAllowed(runner);
  }
  buttons.appendChild(preflightButton);
  buttons.appendChild(runButton);
  card.appendChild(buttons);

  const error = signoffState.errors[runner.id];
  if (error) card.appendChild(h("div", { class: "v3-callout tone-danger" }, error));

  const result = signoffState.results[runner.id];
  if (result) {
    const box = h("div", { class: "v3-result-box" });
    if ("checks" in result) {
      box.appendChild(h("h4", null, `Preflight · ${result.ok ? "PASSED" : "FAILED"} · ${formatDateTime(result.checkedAt)}`));
      const list = h("ul", { class: "v3-check-list" });
      for (const check of result.checks) {
        list.appendChild(
          h(
            "li",
            { class: check.ok ? "is-ok" : "is-fail" },
            h("span", { class: `v3-dot v3-dot-${check.ok ? "ok" : "bad"}`, "aria-hidden": "true" }),
            h("div", null, h("strong", null, check.label), h("p", { class: "v3-muted v3-small" }, `${check.code} · ${check.detail}`)),
          ),
        );
      }
      box.appendChild(list);
    } else {
      box.appendChild(
        h(
          "h4",
          null,
          `${t("runnerOutput")} · ${result.ok ? "PASSED" : "FAILED"} · ${t("exitCodeLabel")} ${result.exitCode ?? "—"} · ${result.durationMs} ms`,
        ),
      );
      if (result.error) {
        box.appendChild(h("div", { class: "v3-callout tone-danger" }, `${result.error.code}: ${result.error.message}`));
      }
      box.appendChild(h("p", null, h("strong", null, result.output.summary)));
      if (result.output.stdout) {
        box.appendChild(h("pre", { class: "v3-json" }, result.output.stdout));
      }
      if (result.output.stderr) {
        box.appendChild(h("pre", { class: "v3-json v3-stderr" }, result.output.stderr));
      }
    }
    card.appendChild(box);
  }
  return card;
}

function runnerAllowed(runner: VerificationRunnerMeta): boolean {
  if (!runner.confirmPhrase) return true;
  return signoffState.phrases[runner.id] === runner.confirmPhrase;
}

function runMetrics(detail: Pick<RunDetail, "stepStates" | "checks" | "defects">) {
  const count = (status: string) => detail.stepStates.filter((row) => row.status === status).length;
  return {
    passed: count("passed"),
    failed: count("failed"),
    blocked: count("blocked"),
    inProgress: count("in_progress"),
    checksPassed: detail.checks.filter((row) => row.status === "PASSED").length,
    checksFailed: detail.checks.filter((row) => row.status === "FAILED").length,
    checksOther: detail.checks.filter((row) => row.status !== "PASSED" && row.status !== "FAILED").length,
    defectsOpen: detail.defects.filter((row) => row.status === "OPEN").length,
    defectsTotal: detail.defects.length,
  };
}

function renderComparator(ctx: ViewContext): HTMLElement {
  const card = h("section", { class: "v3-card", "data-uat-v3-comparator": "true" });
  card.appendChild(h("h2", null, t("comparator")));
  card.appendChild(h("p", { class: "v3-muted" }, t("compareNote")));
  const runs = ctx.state.runs;
  if (!signoffState.compareLeft || !runs.some((run) => run.id === signoffState.compareLeft)) {
    signoffState.compareLeft = ctx.state.activeRunId;
    signoffState.compareResult = null;
  }
  if (!signoffState.compareRight || !runs.some((run) => run.id === signoffState.compareRight)) {
    const other = runs.find((run) => run.id !== signoffState.compareLeft) ?? runs[0];
    signoffState.compareRight = other?.id ?? signoffState.compareLeft;
    signoffState.compareResult = null;
  }

  const leftSelect = h("select", {
    class: "v3-input",
    "aria-label": t("leftRun"),
    onChange: (event: Event) => {
      signoffState.compareLeft = (event.target as HTMLSelectElement).value;
    },
  }) as HTMLSelectElement;
  const rightSelect = h("select", {
    class: "v3-input",
    "aria-label": t("rightRun"),
    onChange: (event: Event) => {
      signoffState.compareRight = (event.target as HTMLSelectElement).value;
    },
  }) as HTMLSelectElement;
  for (const select of [leftSelect, rightSelect]) {
    for (const run of runs) {
      select.appendChild(h("option", { value: run.id }, `${run.name} · ${run.mode}`));
    }
  }
  leftSelect.value = signoffState.compareLeft;
  rightSelect.value = signoffState.compareRight;

  const compareButton = h(
    "button",
    {
      type: "button",
      class: "v3-btn v3-btn-primary",
      disabled: signoffState.compareBusy,
      onClick: async () => {
        signoffState.compareBusy = true;
        signoffState.compareError = null;
        ctx.rerender();
        try {
          const load = async (runId: string): Promise<RunDetail> => {
            if (runId === ctx.state.activeRunId) {
              return {
                run: runs.find((run) => run.id === runId)!,
                stepStates: ctx.state.stepStates,
                checks: ctx.state.checks,
                confirmations: ctx.state.confirmations,
                defects: ctx.state.defects,
              };
            }
            return fetchRunState(runId);
          };
          const [left, right] = await Promise.all([
            load(signoffState.compareLeft),
            load(signoffState.compareRight),
          ]);
          signoffState.compareResult = { left, right };
        } catch (error) {
          signoffState.compareError = error instanceof Error ? error.message : String(error);
        } finally {
          signoffState.compareBusy = false;
          ctx.rerender();
        }
      },
    },
    signoffState.compareBusy ? t("loading") : t("comparator"),
  );
  card.appendChild(
    h(
      "div",
      { class: "v3-form-row" },
      h("label", { class: "v3-field" }, h("span", null, t("leftRun")), leftSelect),
      h("label", { class: "v3-field" }, h("span", null, t("rightRun")), rightSelect),
      compareButton,
    ),
  );
  if (signoffState.compareError) {
    card.appendChild(h("div", { class: "v3-callout tone-danger" }, signoffState.compareError));
  }
  if (signoffState.compareResult) {
    const { left, right } = signoffState.compareResult;
    const lm = runMetrics(left);
    const rm = runMetrics(right);
    const summary = h("table", { class: "v3-table v3-compare-summary" });
    summary.appendChild(
      h(
        "thead",
        null,
        h(
          "tr",
          null,
          h("th", { scope: "col" }, "Metric"),
          h("th", { scope: "col" }, `${left.run.name} (${left.run.mode})`),
          h("th", { scope: "col" }, `${right.run.name} (${right.run.mode})`),
        ),
      ),
    );
    const rows: Array<[string, number, number]> = [
      ["Passed steps", lm.passed, rm.passed],
      ["Failed steps", lm.failed, rm.failed],
      ["Blocked steps", lm.blocked, rm.blocked],
      ["In-progress steps", lm.inProgress, rm.inProgress],
      [t("checksPassed"), lm.checksPassed, rm.checksPassed],
      [t("checksFailed"), lm.checksFailed, rm.checksFailed],
      [t("defectsOpen"), lm.defectsOpen, rm.defectsOpen],
      ["Defects total", lm.defectsTotal, rm.defectsTotal],
    ];
    const tbody = h("tbody");
    for (const [label, lv, rv] of rows) {
      tbody.appendChild(
        h(
          "tr",
          { class: lv === rv ? "" : "is-different" },
          h("td", null, label),
          h("td", null, String(lv)),
          h("td", null, String(rv)),
        ),
      );
    }
    summary.appendChild(tbody);
    card.appendChild(summary);

    const table = h("table", { class: "v3-table v3-compare-table" });
    table.appendChild(
      h(
        "thead",
        null,
        h(
          "tr",
          null,
          h("th", { scope: "col" }, "Chapter"),
          h("th", { scope: "col" }, t("stepLabel")),
          h("th", { scope: "col" }, t("leftRun")),
          h("th", { scope: "col" }, t("rightRun")),
        ),
      ),
    );
    const body = h("tbody");
    const lStatus = new Map(left.stepStates.map((row) => [row.stepId, row.status]));
    const rStatus = new Map(right.stepStates.map((row) => [row.stepId, row.status]));
    for (const step of STEPS) {
      const ls = lStatus.get(step.id) ?? "not_started";
      const rs = rStatus.get(step.id) ?? "not_started";
      body.appendChild(
        h(
          "tr",
          { class: ls === rs ? "" : "is-different" },
          h("td", null, String(step.chapterNumber)),
          h("td", null, h("a", { href: step.path }, stepTitle(step))),
          h("td", null, h("span", { class: `v3-status-chip status-${ls}` }, ls)),
          h("td", null, h("span", { class: `v3-status-chip status-${rs}` }, rs)),
        ),
      );
    }
    table.appendChild(body);
    card.appendChild(h("h3", null, t("stepComparisons")));
    card.appendChild(h("div", { class: "v3-table-scroll" }, table));
  }
  return card;
}

async function copyPrompt(ctx: ViewContext, defect: DefectRow): Promise<void> {
  const activeRun = ctx.state.runs.find((run) => run.id === ctx.state.activeRunId);
  const step = defect.stepId ? STEP_BY_ID.get(defect.stepId) : null;
  const prompt = [
    "# Bug report — UAT Studio v3.2",
    `Run: ${activeRun?.name ?? "unknown"} (${activeRun?.mode ?? "LOCAL"}) [${activeRun?.id ?? "n/a"}]`,
    `Step: ${defect.stepId ?? "n/a"}${step ? ` — ${stepTitle(step)}` : ""}`,
    `Severity: ${defect.severity}; Status: ${defect.status}`,
    `Title: ${defect.title}`,
    `Reproduction: ${defect.reproNotes || "—"}`,
    `Expected: ${defect.expectedBehavior || "—"}`,
    `Actual: ${defect.actualBehavior || "—"}`,
  ].join("\n");
  signoffState.lastPrompt = prompt;
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(prompt);
      ctx.toast(t("bugPromptReady"));
    } else {
      ctx.toast(t("copyFailed"));
    }
  } catch {
    ctx.toast(t("copyFailed"));
  }
  ctx.rerender();
}

function renderDefects(ctx: ViewContext): HTMLElement {
  const card = h("section", { class: "v3-card", id: "defects", "data-uat-v3-defects": "true" });
  card.appendChild(h("h2", null, t("defects")));
  if (ctx.state.defects.length === 0) {
    card.appendChild(h("p", { class: "v3-muted" }, t("noDefects")));
  } else {
    const list = h("ul", { class: "v3-defect-list" });
    for (const defect of ctx.state.defects) {
      const step = defect.stepId ? STEP_BY_ID.get(defect.stepId) : null;
      list.appendChild(
        h(
          "li",
          { class: "v3-defect-row" },
          h(
            "div",
            { class: "v3-defect-head" },
            h("span", { class: `v3-sev sev-${defect.severity.toLowerCase()}` }, defect.severity),
            h("strong", null, defect.title),
            h("span", { class: "v3-chip" }, defect.status),
            defect.stepId ? h("a", { class: "v3-step-pill", href: step?.path ?? "/" }, defect.stepId) : null,
          ),
          defect.reproNotes ? h("p", { class: "v3-small" }, defect.reproNotes) : null,
          h(
            "div",
            { class: "v3-action-row" },
            h(
              "button",
              {
                type: "button",
                class: "v3-btn v3-btn-small",
                "data-uat-v3-copy-bug": defect.id,
                onClick: () => void copyPrompt(ctx, defect),
              },
              t("copyBugPrompt"),
            ),
          ),
        ),
      );
    }
    card.appendChild(list);
  }
  if (signoffState.lastPrompt) {
    card.appendChild(h("h3", null, "OpenCode bug prompt"));
    card.appendChild(h("pre", { class: "v3-json v3-prompt" }, signoffState.lastPrompt));
  }

  const draft = signoffState.defectDraft;
  const titleInput = h("input", {
    type: "text",
    class: "v3-input",
    placeholder: t("defectTitle"),
    value: draft.title,
    onInput: (event: Event) => {
      draft.title = (event.target as HTMLInputElement).value;
    },
  });
  const stepSelect = h("select", {
    class: "v3-input",
    onChange: (event: Event) => {
      draft.stepId = (event.target as HTMLSelectElement).value;
    },
  }) as HTMLSelectElement;
  stepSelect.appendChild(h("option", { value: "" }, "—"));
  for (const step of STEPS) {
    stepSelect.appendChild(h("option", { value: step.id, ...(draft.stepId === step.id ? { selected: true } : {}) }, `${step.id} — ${stepTitle(step)}`));
  }
  const severitySelect = h("select", {
    class: "v3-input",
    onChange: (event: Event) => {
      draft.severity = (event.target as HTMLSelectElement).value as DefectRow["severity"];
    },
  }) as HTMLSelectElement;
  for (const severity of ["LOW", "MEDIUM", "HIGH", "CRITICAL"] as const) {
    severitySelect.appendChild(h("option", { value: severity, ...(draft.severity === severity ? { selected: true } : {}) }, severity));
  }
  const reproInput = h("textarea", {
    class: "v3-input",
    rows: "2",
    placeholder: t("defectRepro"),
    onInput: (event: Event) => {
      draft.reproNotes = (event.target as HTMLTextAreaElement).value;
    },
  });
  const expectedInput = h("input", {
    type: "text",
    class: "v3-input",
    placeholder: t("defectExpected"),
    value: draft.expectedBehavior,
    onInput: (event: Event) => {
      draft.expectedBehavior = (event.target as HTMLInputElement).value;
    },
  });
  const actualInput = h("input", {
    type: "text",
    class: "v3-input",
    placeholder: t("defectActual"),
    value: draft.actualBehavior,
    onInput: (event: Event) => {
      draft.actualBehavior = (event.target as HTMLInputElement).value;
    },
  });

  card.appendChild(h("h3", null, t("logDefect")));
  card.appendChild(
    h(
      "div",
      { class: "v3-defect-form" },
      h("label", { class: "v3-field" }, h("span", null, t("defectTitle")), titleInput),
      h("label", { class: "v3-field" }, h("span", null, t("defectStep")), stepSelect),
      h("label", { class: "v3-field" }, h("span", null, t("defectSeverity")), severitySelect),
      h("label", { class: "v3-field" }, h("span", null, t("defectRepro")), reproInput),
      h("label", { class: "v3-field" }, h("span", null, t("defectExpected")), expectedInput),
      h("label", { class: "v3-field" }, h("span", null, t("defectActual")), actualInput),
      h(
        "button",
        {
          type: "button",
          class: "v3-btn v3-btn-primary v3-btn-small",
          "data-uat-v3-add-defect": "true",
          onClick: async () => {
            const title = draft.title.trim();
            if (!title) {
              ctx.toast("A defect title is required.");
              return;
            }
            await createDefect(ctx.state.activeRunId, {
              stepId: draft.stepId || null,
              title,
              severity: draft.severity,
              reproNotes: draft.reproNotes,
              expectedBehavior: draft.expectedBehavior,
              actualBehavior: draft.actualBehavior,
            });
            draft.title = "";
            draft.reproNotes = "";
            draft.expectedBehavior = "";
            draft.actualBehavior = "";
            ctx.toast(t("defectLogged"));
            await ctx.refreshState();
            ctx.rerender();
          },
        },
        t("addDefect"),
      ),
    ),
  );
  return card;
}

function renderGateSummary(gate: GateSummary): HTMLElement {
  const card = h("section", { class: "v3-card v3-gate-summary", "data-uat-v3-signoff-gate": "true" });
  card.appendChild(
    h(
      "div",
      { class: "v3-section-head" },
      h("h2", null, "Go-Live Gate"),
      h(
        "span",
        { class: `v3-status-chip status-${gate.ready ? "passed" : "failed"}`, "data-uat-v3-signoff-gate-state": gate.ready ? "ready" : "blocked" },
        gate.ready ? "Ready for sign-off" : "Blocked — not ready for sign-off",
      ),
    ),
  );
  const facts = h("dl", { class: "v3-facts", "data-uat-v3-signoff-gate-counts": "true" });
  const rows: Array<[string, string]> = [
    [t("authoredSteps"), `${gate.authoredSteps}/${gate.totalSteps}`],
    ["Steps verified", `${gate.verifiedSteps}/${gate.totalSteps}`],
    ["Manual passed steps", `${gate.passedSteps}/${gate.totalSteps}`],
    ["System checks passed", `${gate.passedSystemChecks}/${gate.totalSystemChecks}`],
    ["Confirmations checked", `${gate.checkedConfirmations}/${gate.totalConfirmations}`],
    ["Open defects", String(gate.openDefects)],
  ];
  for (const [label, value] of rows) {
    facts.appendChild(h("dt", null, label));
    facts.appendChild(h("dd", null, value));
  }
  card.appendChild(facts);
  card.appendChild(
    h(
      "p",
      { class: "v3-muted v3-small" },
      "A step counts as verified only when its manual status is passed, every required Check Now system check has a recorded PASSED result in this run, and every tester confirmation on that step is checked. Any unrun/failed check, unchecked confirmation or open defect blocks Ready for sign-off.",
    ),
  );
  if (!gate.ready) {
    const authoredMissing = gate.steps.filter(
      (step) =>
        step.passed &&
        (!step.authored || step.missingChecks.length > 0 || step.missingConfirmations.length > 0),
    );
    const notPassed = gate.steps.filter((step) => !step.passed).length;
    const unauthoredPassed = gate.steps.filter((step) => !step.authored && step.passed).length;
    const reasons: string[] = [];
    if (notPassed > 0) reasons.push(`${notPassed} step(s) not marked passed`);
    if (unauthoredPassed > 0) reasons.push(`${unauthoredPassed} passed step(s) have no authored content`);
    if (gate.passedSystemChecks !== gate.totalSystemChecks) {
      reasons.push(`${gate.totalSystemChecks - gate.passedSystemChecks} required system check(s) unrun/failed`);
    }
    if (gate.checkedConfirmations !== gate.totalConfirmations) {
      reasons.push(`${gate.totalConfirmations - gate.checkedConfirmations} required confirmation(s) unchecked`);
    }
    if (gate.openDefects > 0) reasons.push(`${gate.openDefects} open defect(s)`);
    card.appendChild(h("div", { class: "v3-callout tone-warning", "data-uat-v3-signoff-blockers": "true" }, `Blocked by: ${reasons.join(" · ")}`));
    if (authoredMissing.length > 0) {
      const note = authoredMissing
        .slice(0, 12)
        .map((step) => {
          const parts: string[] = [];
          if (!step.authored) parts.push("no authored content");
          if (step.missingChecks.length > 0) parts.push(`checks: ${step.missingChecks.join(", ")}`);
          if (step.missingConfirmations.length > 0) parts.push(`${step.missingConfirmations.length} confirmation(s)`);
          return `${step.stepId} (${parts.join("; ")})`;
        })
        .join(" · ");
      card.appendChild(h("p", { class: "v3-small", "data-uat-v3-signoff-missing": "true" }, `Passed but not gate-verified: ${note}`));
    }
  }
  return card;
}

export function renderSignoff(ctx: ViewContext): HTMLElement {
  const root = h("div", { class: "v3-view v3-signoff" });
  root.appendChild(
    h(
      "div",
      { class: "v3-page-head" },
      h("div", null, h("h1", null, t("signoffTitle")), h("p", { class: "v3-muted" }, t("runnersSafety"))),
      h("span", { class: "v3-chip" }, `${VERIFICATION_RUNNERS.length} runners`),
    ),
  );

  const gate = computeGateSummary(ctx.state);
  root.appendChild(renderGateSummary(gate));

  const exportCard = h("section", { class: "v3-card v3-export-card" });
  exportCard.appendChild(h("h2", null, t("exportTitle")));
  exportCard.appendChild(h("p", { class: "v3-muted" }, t("exportHint")));
  const activeRun = ctx.state.runs.find((run) => run.id === ctx.state.activeRunId);
  exportCard.appendChild(
    h(
      "div",
      { class: "v3-action-row" },
      h(
        "a",
        {
          class: "v3-btn v3-btn-primary",
          href: "/api/v3/signoff/export?format=markdown",
          download: `uat-go-live-signoff-${(activeRun?.mode ?? "local").toLowerCase()}.md`,
        },
        t("exportMarkdown"),
      ),
      h(
        "a",
        {
          class: "v3-btn",
          href: "/api/v3/signoff/export?format=json",
          download: `uat-go-live-signoff-${(activeRun?.mode ?? "local").toLowerCase()}.json`,
        },
        t("exportJson"),
      ),
      h(
        "a",
        {
          class: "v3-btn",
          href: "/api/v3/signoff/export?format=csv",
          download: `uat-go-live-signoff-${(activeRun?.mode ?? "local").toLowerCase()}.csv`,
        },
        t("exportCsv"),
      ),
    ),
  );
  root.appendChild(exportCard);

  const runnersSection = h("section", { class: "v3-section", "data-uat-v3-runners": "true" });
  runnersSection.appendChild(h("h2", null, t("runnersTitle")));
  runnersSection.appendChild(
    h(
      "p",
      { class: "v3-muted" },
      "Read-only system gates run on the server with server-held credentials. A controlled runner requires the exact confirmation phrase before it starts.",
    ),
  );
  const runnerGrid = h("div", { class: "v3-runner-grid" });
  for (const runner of VERIFICATION_RUNNERS) {
    runnerGrid.appendChild(renderRunnerCard(ctx, runner));
  }
  runnersSection.appendChild(runnerGrid);
  root.appendChild(runnersSection);

  const logsCard = h("section", { class: "v3-card", "data-uat-v3-runner-logs": "true" });
  logsCard.appendChild(h("h2", null, "Recent runner runs"));
  if (ctx.state.runnerLogs.length === 0) {
    logsCard.appendChild(h("p", { class: "v3-muted" }, t("noRunnerLogs")));
  } else {
    const list = h("ul", { class: "v3-log-list" });
    for (const row of ctx.state.runnerLogs.slice(0, 50)) {
      const details = h("details", { class: "v3-small" });
      details.appendChild(h("summary", null, `${row.runnerId} · ${row.ok ? "PASSED" : "FAILED"} · ${row.summary}`));
      details.appendChild(h("pre", { class: "v3-json" }, JSON.stringify(row.output, null, 2)));
      list.appendChild(
        h(
          "li",
          { class: row.ok ? "is-ok" : "is-fail" },
          h("span", { class: `v3-dot v3-dot-${row.ok ? "ok" : "bad"}`, "aria-hidden": "true" }),
          h(
            "div",
            null,
            h("strong", null, row.runnerId),
            h("p", { class: "v3-muted v3-small" }, `${row.durationMs} ms · ${formatDateTime(row.createdAt)}`),
            details,
          ),
        ),
      );
    }
    logsCard.appendChild(list);
  }
  root.appendChild(logsCard);

  root.appendChild(renderComparator(ctx));
  root.appendChild(renderDefects(ctx));
  return root;
}
