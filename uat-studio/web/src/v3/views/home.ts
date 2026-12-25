// Journey Home: run selector, health strip, orientation, 15-chapter progress rail, Go-Live banner.
import { CHAPTERS, STEPS } from "../../../../catalog/path.ts";
import { COVERAGE_ITEMS_BY_CATEGORY } from "../../../../catalog/coverage.ts";
import { getStepContent } from "../../../../catalog/content/index.ts";
import { computeGateSummary } from "../../../../catalog/gate.ts";
import {
  activateRun,
  createRun,
  deleteRun,
  type EnvironmentDiagnostics,
  type V3State,
} from "../api.ts";
import { h } from "../dom.ts";
import { t } from "../i18n.ts";
import type { ViewContext } from "../context.ts";

const BINARY_PROBE: Record<string, string> = {
  "admin-edge": "api-admin",
  "merchant-edge": "api-merchant",
  "checkout-edge": "api-checkout",
  "fake-rails-rs": "portal-fakeRails",
  "object-storage-daemon-rs": "object-storage",
};

function probeForBinary(label: string): string | null {
  for (const [needle, probe] of Object.entries(BINARY_PROBE)) {
    if (label.toLowerCase().includes(needle)) return probe;
  }
  return null;
}

function progressForSteps(state: V3State, stepIds: string[]) {
  const statusById = new Map(state.stepStates.map((row) => [row.stepId, row.status]));
  let passed = 0;
  for (const stepId of stepIds) {
    if (statusById.get(stepId) === "passed") passed += 1;
  }
  return { total: stepIds.length, passed };
}

function healthStrip(env: EnvironmentDiagnostics | null): HTMLElement {
  const probes = env?.probes ?? [];
  const probeById = new Map(probes.map((probe) => [probe.id, probe]));
  const binaries = COVERAGE_ITEMS_BY_CATEGORY.binaries;
  const strip = h("div", { class: "v3-health-grid", "data-uat-v3-health": "true" });
  for (const binary of binaries) {
    const probeId = probeForBinary(binary.label);
    const probe = probeId ? probeById.get(probeId) : undefined;
    const state = probe ? (probe.ok ? "ok" : "bad") : "none";
    const statusText = probe
      ? `${probe.detail}${probe.status !== null ? ` · HTTP ${probe.status}` : ""}`
      : "No direct browser probe";
    strip.appendChild(
      h(
        "div",
        { class: `v3-health-tile is-${state}`, title: statusText },
        h("span", { class: `v3-dot v3-dot-${state === "ok" ? "ok" : state === "bad" ? "bad" : "idle"}`, "aria-hidden": "true" }),
        h("span", { class: "v3-health-name" }, binary.label),
        h("span", { class: "v3-health-detail" }, probe ? probe.detail : state === "none" ? "indirect" : "down"),
      ),
    );
  }
  return strip;
}

export function renderHome(ctx: ViewContext): HTMLElement {
  const { state } = ctx;
  const root = h("div", { class: "v3-view v3-home" });

  // Hero + Go-Live Gate banner (honest: manual passed alone is never enough)
  const gate = computeGateSummary(state);
  const goLiveReady = gate.ready;
  const gateCounts = `${t("authoredSteps")}: ${gate.authoredSteps}/${gate.totalSteps} · Steps verified: ${gate.verifiedSteps}/${gate.totalSteps} · System checks passed: ${gate.passedSystemChecks}/${gate.totalSystemChecks} · Confirmations checked: ${gate.checkedConfirmations}/${gate.totalConfirmations} · Open defects: ${gate.openDefects}`;
  const authored = STEPS.filter((step) => getStepContent(step.id) !== null);
  const resumeTarget =
    authored.find((step) => state.stepStates.find((row) => row.stepId === step.id)?.status !== "passed") ??
    STEPS.find((step) => state.stepStates.find((row) => row.stepId === step.id)?.status !== "passed") ??
    STEPS[0]!;

  root.appendChild(
    h(
      "section",
      { class: "v3-hero v3-card" },
      h(
        "div",
        { class: "v3-hero-copy" },
        h("p", { class: "v3-eyebrow" }, "UAT Studio v3.2 · Payment Gateway Monolith"),
        h("h1", null, t("homeHeroTitle")),
        h("p", { class: "v3-lead" }, t("homeHeroIntro")),
        h(
          "div",
          { class: "v3-hero-actions" },
          h("a", { class: "v3-btn v3-btn-primary", href: resumeTarget.path }, `${t("resume")}: ${resumeTarget.title}`),
          h("a", { class: "v3-btn", href: "/coverage" }, t("navCoverage")),
          h("a", { class: "v3-btn", href: "/glossary" }, t("navGlossary")),
        ),
      ),
      h(
        "div",
        { class: `v3-gate-banner ${goLiveReady ? "is-ready" : "is-not-ready"}`, "data-uat-v3-golive": "true" },
        h("span", { class: "v3-gate-title" }, t("goLiveBanner")),
        h(
          "strong",
          { class: "v3-gate-state", "data-uat-v3-gate-state": goLiveReady ? "ready" : "blocked" },
          goLiveReady ? "Ready for sign-off" : `Blocked — ${gateCounts}`,
        ),
        h(
          "span",
          { class: "v3-gate-detail", "data-uat-v3-gate-counts": "true" },
          goLiveReady
            ? t("goLiveDetail")
            : `${gateCounts} (manual passed steps: ${gate.passedSteps}/${gate.totalSteps})`,
        ),
        h("div", { class: "v3-progress-track", "aria-hidden": "true" },
          h("span", { class: "v3-progress-fill", style: `width:${Math.round((gate.verifiedSteps / gate.totalSteps) * 100)}%` }),
        ),
      ),
    ),
  );

  // Runs manager
  const runRows = h("div", { class: "v3-run-list" });
  for (const run of state.runs) {
    const isActive = run.id === state.activeRunId;
    const counts = progressForSteps(state, STEPS.map((step) => step.id));
    runRows.appendChild(
      h(
        "div",
        { class: `v3-run-row${isActive ? " is-active" : ""}` },
        h(
          "div",
          { class: "v3-run-main" },
          h("strong", null, run.name),
          h("span", { class: `v3-mode-chip mode-${run.mode.toLowerCase().replace(/[^a-z]/g, "")}` }, run.mode),
          isActive ? h("span", { class: "v3-active-pill" }, "Active") : null,
          isActive
            ? h("span", { class: "v3-muted" }, t("stepsProgress").replace("{done}", String(counts.passed)).replace("{total}", String(counts.total)).replace("{passed}", String(counts.passed)))
            : null,
        ),
        h(
          "div",
          { class: "v3-run-actions" },
          !isActive
            ? h(
                "button",
                {
                  type: "button",
                  class: "v3-btn v3-btn-small",
                  onClick: async () => {
                    await activateRun(run.id);
                    await ctx.refreshState();
                    ctx.rerender();
                  },
                },
                t("activate"),
              )
            : null,
          state.runs.length > 1
            ? h(
                "button",
                {
                  type: "button",
                  class: "v3-btn v3-btn-small v3-btn-danger-ghost",
                  onClick: async () => {
                    await deleteRun(run.id);
                    await ctx.refreshState();
                    ctx.rerender();
                  },
                },
                t("deleteRun"),
              )
            : null,
        ),
      ),
    );
  }

  const nameInput = h("input", {
    type: "text",
    class: "v3-input",
    placeholder: "e.g. Staging rehearsal",
    "aria-label": t("runName"),
    maxlength: "120",
  }) as HTMLInputElement;
  const modeSelect = h("select", { class: "v3-input", "aria-label": t("mode") }) as HTMLSelectElement;
  for (const mode of ["LOCAL", "STAGING", "PRE-PROD-RC"] as const) {
    modeSelect.appendChild(h("option", { value: mode }, mode));
  }
  const createButton = h(
    "button",
    {
      type: "button",
      class: "v3-btn v3-btn-primary",
      onClick: async () => {
        const created = await createRun(
          (modeSelect.value as "LOCAL" | "STAGING" | "PRE-PROD-RC") || "LOCAL",
          nameInput.value.trim() || "New run",
        );
        await activateRun(created.run.id);
        await ctx.refreshState();
        ctx.rerender();
      },
    },
    t("createRun"),
  );

  root.appendChild(
    h(
      "section",
      { class: "v3-card", id: "runs" },
      h("h2", null, t("runsTitle")),
      runRows,
      h("div", { class: "v3-form-row" }, nameInput, modeSelect, createButton),
    ),
  );

  // Live 10-binary health strip
  root.appendChild(
    h(
      "section",
      { class: "v3-card" },
      h(
        "div",
        { class: "v3-section-head" },
        h("h2", null, t("healthTitle")),
        h(
          "button",
          {
            type: "button",
            class: "v3-btn v3-btn-small",
            onClick: async () => {
              await ctx.refreshEnv();
              ctx.rerender();
            },
          },
          t("refresh"),
        ),
      ),
      healthStrip(ctx.env),
      ctx.env
        ? h(
            "p",
            { class: "v3-muted v3-small" },
            `Deployment environment: ${String(ctx.env.environment.deploymentEnv ?? "unknown")} · testing server: ${
              ctx.env.environment.testingServer ? "yes" : "no"
            }`,
          )
        : h("p", { class: "v3-muted" }, t("loading")),
    ),
  );

  // Orientation
  root.appendChild(
    h(
      "section",
      { class: "v3-card v3-orientation" },
      h("h2", null, t("orientation")),
      h(
        "div",
        { class: "v3-prose" },
        h(
          "p",
          null,
          "A payment gateway sits between a shop and the outside payment provider. A customer opens a payment link, chooses a payment method, and the gateway checks the request, asks the provider to confirm it, records the result in double-entry books, and keeps evidence of every decision.",
        ),
        h(
          "p",
          null,
          "Everything you do here runs on the Sandbox plane: practice merchants, test links and a built-in pretend bank called Fake Rails. Fake Rails speaks the real provider protocols, so one real payment can be traced across checkout, the merchant portal, the pretend bank and the ledger without moving real money.",
        ),
        h(
          "p",
          null,
          "Each chapter answers a question raised by the previous one. You can follow the by-hand route with the live product portals, or use an optional Data Lab shortcut for setup and reset only. System checks are read-only; automated suites and verification gates live under Runners & Sign-Off.",
        ),
        h(
          "p",
          { class: "v3-muted" },
          "New words are explained the first time they appear. The glossary keeps every term, and the coverage matrix maps every page, binary, CLI group, crate, worker, provider and failure path to at least one step.",
        ),
      ),
    ),
  );

  // 15-chapter progress rail
  const rail = h("div", { class: "v3-chapter-rail", "data-uat-v3-chapters": "true" });
  for (const chapter of CHAPTERS) {
    const counts = progressForSteps(state, chapter.stepIds);
    const pct = counts.total === 0 ? 0 : Math.round((counts.passed / counts.total) * 100);
    const firstUnpassed =
      chapter.stepIds.find(
        (stepId) => state.stepStates.find((row) => row.stepId === stepId)?.status !== "passed",
      ) ?? chapter.stepIds[0];
    const firstStep = STEPS.find((step) => step.id === firstUnpassed) ?? STEPS.find((step) => step.chapterNumber === chapter.number);
    const done = counts.passed === counts.total;
    rail.appendChild(
      h(
        "article",
        { class: `v3-chapter-card${done ? " is-done" : ""}` },
        h(
          "div",
          { class: "v3-chapter-head" },
          h("span", { class: "v3-chapter-num" }, String(chapter.number).padStart(2, "0")),
          h("span", { class: `v3-status-chip status-${done ? "passed" : counts.passed > 0 ? "in_progress" : "not_started"}` }, `${counts.passed}/${counts.total} ${t("progressLabel")}`),
        ),
        h("h3", null, chapter.title),
        h("p", { class: "v3-chapter-question" }, chapter.question),
        h("div", { class: "v3-progress-track", "aria-hidden": "true" },
          h("span", { class: "v3-progress-fill", style: `width:${pct}%` }),
        ),
        h(
          "div",
          { class: "v3-chapter-steps" },
          chapter.stepIds.map((stepId) => {
            const step = STEPS.find((entry) => entry.id === stepId);
            if (!step) return null;
            const status = state.stepStates.find((row) => row.stepId === stepId)?.status ?? "not_started";
            return h(
              "a",
              { href: step.path, class: `v3-step-link status-${status}` },
              h("span", { class: "v3-step-dot", "aria-hidden": "true" }),
              step.title,
            );
          }),
        ),
        firstStep
          ? h(
              "a",
              { class: "v3-btn v3-btn-small", href: firstStep.path },
              counts.passed > 0 && !done ? t("continueChapter") : t("startChapter"),
            )
          : null,
      ),
    );
  }
  root.appendChild(
    h(
      "section",
      { class: "v3-section" },
      h("h2", null, t("chapterProgress")),
      rail,
    ),
  );

  return root;
}
