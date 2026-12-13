import {
  buildPortalUrl,
  esc,
  flattenSteps,
  formatRichText,
  resolveRunText,
  type CheckKind,
  type RunProgress,
  type StepVerdict,
  type UatCatalog,
  type UatRun,
} from "../api.ts";
import {
  portalLabel,
  rustParityBadge,
  t,
  verdictDotClass,
  verdictLabel,
  verdictPillClass,
  type Locale,
} from "../i18n.ts";

export type LearningTab = "why" | "glossary" | "invariants" | "watch" | "refs";

export interface StoryViewParams {
  catalog: UatCatalog;
  run: UatRun;
  progress: RunProgress;
  activeStepId: string;
  railActFilter: string;
  railSearch: string;
  expandedActs: Set<string>;
  activeLearningTab: LearningTab;
  activeCheckKind: CheckKind | "ALL";
  expandedCheckHelp: Set<string>;
  notesDirty: boolean;
  locale: Locale;
}

const ALL_CHECK_KINDS: Array<CheckKind | "ALL"> = [
  "ALL",
  "UI_BUTTON",
  "DIALOG",
  "ROUTE",
  "API",
  "WORKER",
  "TRANSCRIPT",
  "INVARIANT",
  "LINK",
  "PARITY",
];

const VERDICT_OPTIONS: Array<{ value: StepVerdict; label: string }> = [
  { value: "NOT_STARTED", label: "Not Started" },
  { value: "IN_PROGRESS", label: "In Progress" },
  { value: "PASSED", label: "Pass" },
  { value: "FAILED", label: "Fail" },
  { value: "BLOCKED", label: "Blocked" },
  { value: "RUST_501_EXPECTED", label: "501 Expected" },
  { value: "SKIPPED", label: "Skip" },
];

function checkKindPillClass(kind: CheckKind): string {
  switch (kind) {
    case "UI_BUTTON":
    case "DIALOG":
    case "ROUTE":
      return "pill-accent";
    case "API":
    case "LINK":
      return "pill-info";
    case "WORKER":
    case "TRANSCRIPT":
      return "pill-warn";
    case "INVARIANT":
      return "pill-pass";
    case "PARITY":
      return "pill-rust";
  }
}

export function renderStoryView(params: StoryViewParams): string {
  const {
    catalog,
    run,
    progress,
    activeStepId,
    railActFilter,
    railSearch,
    expandedActs,
    activeLearningTab,
    activeCheckKind,
    expandedCheckHelp,
    notesDirty,
    locale,
  } = params;

  const allSteps = flattenSteps(catalog);
  const currentIdx = Math.max(
    0,
    allSteps.findIndex((s) => s.id === activeStepId),
  );
  const step = allSteps[currentIdx];

  if (!step) {
    return `<div class="story-stage"><div class="empty-state">No story steps found in catalog.</div></div>`;
  }

  const currentAct = catalog.acts.find((a) => a.id === step.actId) ?? catalog.acts[0];
  const stepIdxInAct = currentAct.steps.findIndex((s) => s.id === step.id);
  const isFirstInAct = stepIdxInAct === 0;
  const isLastInAct = stepIdxInAct === currentAct.steps.length - 1;

  const prevStep = currentIdx > 0 ? allSteps[currentIdx - 1] : null;
  const nextStep = currentIdx < allSteps.length - 1 ? allSteps[currentIdx + 1] : null;

  const stepState = progress.steps[step.id] ?? {
    stepId: step.id,
    verdict: "NOT_STARTED" as StepVerdict,
    observedResult: "",
    notes: "",
    checks: {},
  };

  // Build Left Sidebar Rail
  const q = railSearch.trim().toLowerCase();
  const railHtml = catalog.acts
    .filter((act) => !railActFilter || act.id === railActFilter)
    .map((act) => {
      const matchingSteps = act.steps.filter((s) => {
        if (!q) return true;
        return (
          s.title.toLowerCase().includes(q) ||
          s.id.toLowerCase().includes(q) ||
          s.routePath.toLowerCase().includes(q) ||
          s.portal.toLowerCase().includes(q) ||
          s.apis.some((api) => api.toLowerCase().includes(q)) ||
          s.workers.some((w) => w.toLowerCase().includes(q))
        );
      });
      if (q && matchingSteps.length === 0) return "";

      const isExpanded = Boolean(q) || expandedActs.has(act.id) || act.id === step.actId;
      const doneInAct = act.steps.filter((s) => {
        const v = progress.steps[s.id]?.verdict ?? "NOT_STARTED";
        return v === "PASSED" || v === "RUST_501_EXPECTED" || v === "SKIPPED";
      }).length;

      return `
        <div class="rail-act">
          <button class="rail-act-head" data-action="toggle-rail-act" data-act-id="${esc(act.id)}">
            <span>
              <span class="mono" style="color: var(--accent); margin-inline-end: 4px;">A${String(act.number).padStart(2, "0")}</span>
              ${esc(act.title)}
            </span>
            <span class="pill pill-muted mono">${doneInAct}/${act.steps.length} ${isExpanded ? "▾" : "▸"}</span>
          </button>
          ${
            isExpanded
              ? `<div class="rail-steps">
                  ${matchingSteps
                    .map((s) => {
                      const st = progress.steps[s.id];
                      const v: StepVerdict = st?.verdict ?? "NOT_STARTED";
                      const checkedInStep = s.checks.filter((c) => st?.checks?.[c.id]).length;
                      const isActive = s.id === step.id;
                      const rp = rustParityBadge(s.rustParity.status);
                      return `
                        <button class="rail-step ${isActive ? "active" : ""}" data-action="select-step" data-step-id="${esc(s.id)}">
                          <span class="dot ${verdictDotClass(v)}" style="margin-top: 4px;" title="${esc(verdictLabel(v))}"></span>
                          <div class="rail-step-body">
                            <div class="rail-step-title">${esc(s.title)}</div>
                            <div class="rail-step-meta">
                              <span class="mono">${esc(s.portal)}</span>
                              <span>·</span>
                              <span class="mono">${checkedInStep}/${s.checks.length}✓</span>
                              ${
                                s.rustParity.status !== "EXACT"
                                  ? `<span class="pill ${rp.cls}" style="padding: 0 5px; font-size: 9.5px;">${esc(s.rustParity.status === "RUST_501_DEFERRED" ? "501" : s.rustParity.status === "KNOWN_DEVIATION" ? "DEV" : "CLI")}</span>`
                                  : ""
                              }
                            </div>
                          </div>
                        </button>
                      `;
                    })
                    .join("")}
                </div>`
              : ""
          }
        </div>
      `;
    })
    .join("");

  // Scene Header metadata
  const liveUrl = buildPortalUrl(run.serviceUrls, step.portal, step.routePath);
  const parityBadge = rustParityBadge(step.rustParity.status);

  // Linked Known Bugs
  const linkedBugs = (step.knownBugIds ?? [])
    .map((id) => catalog.knownBugs.find((b) => b.id === id))
    .filter((b): b is NonNullable<typeof b> => Boolean(b));

  // Linked Data Actions
  const linkedDataActions = (step.dataActionIds ?? [])
    .map((id) => catalog.dataActions.find((a) => a.id === id))
    .filter((a): a is NonNullable<typeof a> => Boolean(a));

  // Checklist counts & filtering
  const totalChecks = step.checks.length;
  const checkedCount = step.checks.filter((c) => stepState.checks[c.id]).length;
  const presentKinds = new Set<CheckKind>(step.checks.map((c) => c.kind));
  const filteredChecks =
    activeCheckKind === "ALL" ? step.checks : step.checks.filter((c) => c.kind === activeCheckKind);

  // Learning Brief body
  const urls = run.serviceUrls;
  const rt = (v: unknown) => formatRichText(v, urls);
  const glossaryItems = step.glossary ?? [];
  const effectiveLearningTab: LearningTab =
    activeLearningTab === "glossary" && glossaryItems.length === 0 ? "why" : activeLearningTab;

  let learningBodyHtml = "";
  if (effectiveLearningTab === "why") {
    learningBodyHtml = `
      <div style="display: grid; gap: 14px;">
        <div>
          <div style="font-size: 11.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.04em; color: var(--accent); margin-bottom: 4px;">Why This Matters (Plain English)</div>
          <p class="brief-prose">${rt(step.learning.whyItExists)}</p>
        </div>
        <div>
          <div style="font-size: 11.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.04em; color: var(--pass); margin-bottom: 4px;">How It Works Behind the Scenes</div>
          <p class="brief-prose">${rt(step.learning.underTheHood)}</p>
        </div>
      </div>
    `;
  } else if (effectiveLearningTab === "glossary") {
    learningBodyHtml = `
      <div class="glossary-grid">
        ${glossaryItems
          .map(
            (g) => `
          <div class="glossary-item">
            <div class="glossary-term">${esc(g.term)}</div>
            <div class="glossary-meaning">${rt(g.meaning)}</div>
          </div>
        `,
          )
          .join("")}
      </div>
    `;
  } else if (effectiveLearningTab === "invariants") {
    learningBodyHtml =
      step.learning.keyInvariants.length > 0
        ? `<ul class="brief-list">${step.learning.keyInvariants.map((inv) => `<li>${rt(inv)}</li>`).join("")}</ul>`
        : `<p class="brief-prose">No special rules listed for this scene.</p>`;
  } else if (effectiveLearningTab === "watch") {
    const items = step.learning.watchOutFor ?? [];
    learningBodyHtml =
      items.length > 0
        ? `<ul class="brief-list">${items.map((w) => `<li>${rt(w)}</li>`).join("")}</ul>`
        : `<p class="brief-prose">No special gotchas flagged for this scene — verify standard error messages and audit logs.</p>`;
  } else {
    learningBodyHtml = `
      <div class="two-col-grid">
        <div class="card-subtle">
          <div style="font-size: 12px; font-weight: 700; margin-bottom: 6px;">Guide Book & Articles</div>
          ${
            step.learning.guideRefs.length > 0
              ? `<ul class="brief-list">${step.learning.guideRefs.map((r) => `<li class="mono" style="font-size: 12px;">${esc(r)}</li>`).join("")}</ul>`
              : `<div style="font-size: 12px; color: var(--text-muted);">None referenced.</div>`
          }
        </div>
        <div class="card-subtle">
          <div style="font-size: 12px; font-weight: 700; margin-bottom: 6px;">Academy Lessons & Labs</div>
          ${
            step.learning.academyRefs.length > 0
              ? `<ul class="brief-list">${step.learning.academyRefs.map((r) => `<li class="mono" style="font-size: 12px;">${esc(r)}</li>`).join("")}</ul>`
              : `<div style="font-size: 12px; color: var(--text-muted);">None referenced.</div>`
          }
        </div>
      </div>
    `;
  }

  // Step Defects
  const stepDefects = progress.defects.filter((d) => d.stepId === step.id);

  return `
    <div class="story-layout">
      <!-- Sticky Left Rail -->
      <aside class="story-rail">
        <div class="rail-controls">
          <select class="select" data-action="rail-act-filter" style="padding: 6px 8px; font-size: 12px;">
            <option value="">${esc(t(locale, "filterByAct"))}</option>
            ${catalog.acts
              .map(
                (a) =>
                  `<option value="${esc(a.id)}" ${railActFilter === a.id ? "selected" : ""}>Act ${String(a.number).padStart(2, "0")}: ${esc(a.title)}</option>`,
              )
              .join("")}
          </select>
          <input
            type="search"
            class="input"
            style="padding: 6px 9px; font-size: 12px;"
            placeholder="${esc(t(locale, "searchSteps"))}"
            value="${esc(railSearch)}"
            data-action="rail-search"
          />
          <div style="display: flex; justify-content: space-between; font-size: 11px; color: var(--text-muted);">
            <span>Step ${currentIdx + 1} of ${allSteps.length}</span>
            <span>Keys: <kbd class="kbd">j</kbd> / <kbd class="kbd">k</kbd></span>
          </div>
        </div>
        <div class="rail-list">
          ${railHtml || `<div class="empty-state" style="padding: 18px;">No matching steps.</div>`}
        </div>
      </aside>

      <!-- Main Interactive Story Stage -->
      <main class="story-stage">
        ${
          isFirstInAct
            ? `
          <div class="prologue-banner">
            <div class="banner-eyebrow">ACT ${esc(String(currentAct.number).padStart(2, "0"))} · ${esc(t(locale, "actPrologue"))} — ${esc(currentAct.chapterTag)}</div>
            <div style="font-weight: 700; font-size: 15px; margin-bottom: 4px;">${esc(currentAct.title)} — ${esc(currentAct.subtitle)}</div>
            <div style="font-size: 13.5px; color: var(--text-secondary);">${rt(currentAct.storyPrologue)}</div>
          </div>
        `
            : ""
        }

        <!-- Scene Header -->
        <section class="scene-header">
          <div class="scene-top-row">
            <div class="chip-row">
              <span class="pill pill-accent mono">Act ${esc(String(currentAct.number).padStart(2, "0"))} · ${esc(step.sceneTitle)}</span>
              <span class="pill pill-muted mono">${esc(step.id)}</span>
              <span class="pill ${verdictPillClass(stepState.verdict)}">${esc(verdictLabel(stepState.verdict))}</span>
              <span class="pill ${parityBadge.cls}">${esc(parityBadge.label)}</span>
            </div>
            <div class="chip-row">
              <span class="pill pill-muted">⏱ ~${step.estimatedMinutes}m</span>
              ${
                liveUrl
                  ? `<a class="btn btn-primary btn-xs" href="${esc(liveUrl)}" target="_blank" rel="noopener noreferrer">${esc(t(locale, "openRoute"))}</a>`
                  : ""
              }
            </div>
          </div>

          <h1 class="scene-title">${esc(step.title)}</h1>

          <div class="scene-meta-grid">
            <span class="pill pill-info">Persona: ${esc(step.persona)}</span>
            <span class="pill pill-muted">Portal: ${esc(portalLabel(step.portal))}</span>
            <span class="code-chip" data-action="copy-text" data-copy="${esc(step.routePath)}" title="Click to copy route">${esc(step.routePath)}</span>
            ${step.requiredAuthorities
              .map((auth) => `<span class="pill pill-muted mono">${esc(auth)}</span>`)
              .join("")}
          </div>

          ${
            step.rustParity.note
              ? `
            <div class="rust-callout">
              <strong>Platform Note (${esc(step.rustParity.status)}):</strong> ${rt(step.rustParity.note)}
              ${
                step.rustParity.deviationIds && step.rustParity.deviationIds.length > 0
                  ? `<span style="margin-inline-start: 8px;">${step.rustParity.deviationIds
                      .map((id) => `<span class="pill pill-rust mono">${esc(id)}</span>`)
                      .join(" ")}</span>`
                  : ""
              }
            </div>
          `
              : ""
          }

          ${linkedBugs
            .map(
              (bug) => `
            <div class="bug-callout">
              <div class="chip-row">
                <span class="pill pill-fail mono">KNOWN BUG: ${esc(bug.id)}</span>
                <span class="pill pill-warn">${esc(bug.severity)}</span>
                <span class="pill pill-muted">${esc(bug.affectsStacks)}</span>
                <span style="font-size: 12px; color: var(--text-muted);">${esc(bug.area)}</span>
              </div>
              <div style="font-size: 13px; color: var(--text);">${rt(bug.summary)}</div>
            </div>
          `,
            )
            .join("")}
        </section>

        <!-- Story Narrative -->
        <section class="narrative-card">
          <div style="font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.05em; color: var(--accent); margin-bottom: 6px;">
            ${esc(t(locale, "storyContext"))}
          </div>
          ${rt(step.narrative)}
        </section>

        <!-- Before You Start Prerequisites -->
        ${
          step.beforeYouStart && step.beforeYouStart.length > 0
            ? `
          <section class="prereq-card">
            <div class="prereq-eyebrow">🚦 ${esc(t(locale, "beforeYouStartTitle"))}</div>
            <ul class="prereq-list">
              ${step.beforeYouStart.map((item) => `<li>${rt(item)}</li>`).join("")}
            </ul>
          </section>
        `
            : ""
        }

        <!-- Plain-English Guide & Background -->
        <section class="card">
          <div class="section-head" style="margin-bottom: 10px;">
            <h2 class="section-title">📘 ${esc(t(locale, "learningBrief"))}</h2>
          </div>
          <div class="tabs-bar">
            <button class="tab-pill ${effectiveLearningTab === "why" ? "active" : ""}" data-action="learning-tab" data-tab="why">${esc(t(locale, "tabWhy"))}</button>
            ${
              glossaryItems.length > 0
                ? `<button class="tab-pill ${effectiveLearningTab === "glossary" ? "active" : ""}" data-action="learning-tab" data-tab="glossary">${esc(t(locale, "tabGlossary"))} (${glossaryItems.length})</button>`
                : ""
            }
            <button class="tab-pill ${effectiveLearningTab === "invariants" ? "active" : ""}" data-action="learning-tab" data-tab="invariants">${esc(t(locale, "tabInvariants"))} (${step.learning.keyInvariants.length})</button>
            <button class="tab-pill ${effectiveLearningTab === "watch" ? "active" : ""}" data-action="learning-tab" data-tab="watch">${esc(t(locale, "tabWatchOut"))} (${step.learning.watchOutFor?.length ?? 0})</button>
            <button class="tab-pill ${effectiveLearningTab === "refs" ? "active" : ""}" data-action="learning-tab" data-tab="refs">${esc(t(locale, "tabRefs"))}</button>
          </div>
          ${learningBodyHtml}
        </section>

        <!-- Zero-Stones-Unturned Interactive Checklist -->
        <section class="card">
          <div class="section-head">
            <div>
              <h2 class="section-title">✓ ${esc(t(locale, "checklistTitle"))} <span class="pill ${checkedCount === totalChecks && totalChecks > 0 ? "pill-pass" : "pill-accent"} mono">${checkedCount}/${totalChecks}</span></h2>
              <p class="section-sub">Every check is persisted immediately to SQLite for the active run.</p>
            </div>
            <div class="chip-row">
              <button class="btn btn-xs btn-pass" data-action="bulk-check" data-step-id="${esc(step.id)}" data-checked="true">${esc(t(locale, "checkAll"))}</button>
              <button class="btn btn-xs" data-action="bulk-check" data-step-id="${esc(step.id)}" data-checked="false">${esc(t(locale, "uncheckAll"))}</button>
            </div>
          </div>

          <div class="checklist-toolbar">
            <div class="chip-row">
              ${ALL_CHECK_KINDS.filter((k) => k === "ALL" || presentKinds.has(k))
                .map(
                  (k) => `
                <button class="tab-pill ${activeCheckKind === k ? "active" : ""}" data-action="check-kind-filter" data-kind="${k}">
                  ${k === "ALL" ? `All (${totalChecks})` : `${k} (${step.checks.filter((c) => c.kind === k).length})`}
                </button>
              `,
                )
                .join("")}
            </div>
          </div>

          <div class="list-stack">
            ${filteredChecks
              .map((chk) => {
                const isChecked = Boolean(stepState.checks[chk.id]);
                const inputId = `chk-${step.id}-${chk.id}`;
                const resolvedCommand = chk.command ? resolveRunText(chk.command, urls) : "";
                const helpKey = `${step.id}:${chk.id}`;
                const helpOpen = expandedCheckHelp.has(helpKey);
                const helpPanelId = `chk-help-${step.id}-${chk.id}`;
                return `
                  <div class="check-row ${isChecked ? "checked" : ""}">
                    <input
                      id="${esc(inputId)}"
                      type="checkbox"
                      class="check-box"
                      ${isChecked ? "checked" : ""}
                      data-action="toggle-check"
                      data-step-id="${esc(step.id)}"
                      data-check-id="${esc(chk.id)}"
                    />
                    <div class="check-body">
                      <div class="check-title-row">
                        <label class="check-head" for="${esc(inputId)}" style="cursor: pointer;">
                          <span class="pill ${checkKindPillClass(chk.kind)} mono">${esc(chk.kind)}</span>
                          <span class="check-label">${rt(chk.label)}</span>
                        </label>
                        ${
                          chk.help
                            ? `
                          <button
                            type="button"
                            class="check-help-btn ${helpOpen ? "open" : ""}"
                            data-action="toggle-check-help"
                            data-step-id="${esc(step.id)}"
                            data-check-id="${esc(chk.id)}"
                            aria-expanded="${helpOpen}"
                            aria-controls="${esc(helpPanelId)}"
                            aria-label="${esc(t(locale, "checkHelpAria"))}"
                            title="${esc(t(locale, "checkHelpButton"))}"
                          >
                            <span class="check-help-glyph" aria-hidden="true">?</span>
                            <span class="check-help-label">${esc(t(locale, "checkHelpButton"))}</span>
                          </button>
                        `
                            : ""
                        }
                      </div>
                      <div class="check-detail">${rt(chk.detail)}</div>
                      ${
                        chk.help
                          ? `
                        <div class="check-help-panel" id="${esc(helpPanelId)}" role="region" aria-labelledby="${esc(helpPanelId)}-title" ${helpOpen ? "" : "hidden"}>
                          <div class="check-help-title" id="${esc(helpPanelId)}-title">${esc(t(locale, "checkHelpTitle"))}</div>
                          <p class="check-help-lead">${rt(chk.help.overview)}</p>
                          <div class="check-help-section">
                            <div class="check-help-subtitle">${esc(t(locale, "checkHelpWhy"))}</div>
                            <p>${rt(chk.help.whyItMatters)}</p>
                          </div>
                          ${
                            chk.help.keyTerms && chk.help.keyTerms.length > 0
                              ? `
                            <div class="check-help-section">
                              <div class="check-help-subtitle">${esc(t(locale, "checkHelpTerms"))}</div>
                              <dl class="check-help-terms">
                                ${chk.help.keyTerms
                                  .map(
                                    (term) => `
                                  <dt>${rt(term.term)}</dt>
                                  <dd>${rt(term.meaning)}</dd>
                                `,
                                  )
                                  .join("")}
                              </dl>
                            </div>
                          `
                              : ""
                          }
                          ${
                            chk.help.readingTheOutput && chk.help.readingTheOutput.length > 0
                              ? `
                            <div class="check-help-section">
                              <div class="check-help-subtitle">${esc(t(locale, "checkHelpReading"))}</div>
                              <ul class="check-help-list">
                                ${chk.help.readingTheOutput.map((line) => `<li>${rt(line)}</li>`).join("")}
                              </ul>
                            </div>
                          `
                              : ""
                          }
                          ${
                            chk.help.ifItFails && chk.help.ifItFails.length > 0
                              ? `
                            <div class="check-help-section">
                              <div class="check-help-subtitle">${esc(t(locale, "checkHelpIfFails"))}</div>
                              <ul class="check-help-list">
                                ${chk.help.ifItFails.map((line) => `<li>${rt(line)}</li>`).join("")}
                              </ul>
                            </div>
                          `
                              : ""
                          }
                        </div>
                      `
                          : ""
                      }
                      ${
                        chk.howTo && chk.howTo.length > 0
                          ? `
                        <div class="check-howto">
                          <div class="check-howto-title">${esc(t(locale, "howToTitle"))}</div>
                          <ol class="check-steps">
                            ${chk.howTo.map((line) => `<li>${rt(line)}</li>`).join("")}
                          </ol>
                        </div>
                      `
                          : ""
                      }
                      ${
                        resolvedCommand
                          ? `
                        <div class="cmd-block">
                          <div class="cmd-head">
                            <span>Command to run</span>
                            <button class="btn btn-xs" type="button" data-action="copy-text" data-copy="${esc(resolvedCommand)}">📋 ${esc(t(locale, "copyCommand"))}</button>
                          </div>
                          <pre class="cmd-pre">${esc(resolvedCommand)}</pre>
                        </div>
                      `
                          : ""
                      }
                      <div class="check-expected"><strong>${esc(t(locale, "expectedOutcome"))}:</strong> ${rt(chk.expectedOutcome)}</div>
                    </div>
                  </div>
                `;
              })
              .join("")}
          </div>
        </section>

        <!-- Technical Reference Strip -->
        <section class="card">
          <h2 class="section-title" style="margin-bottom: 12px;">⚙ ${esc(t(locale, "techRefStrip"))}</h2>
          <div class="tech-grid">
            <div class="card-subtle">
              <div style="font-size: 11.5px; font-weight: 700; color: var(--text-muted); margin-bottom: 8px;">EXACT APIs (click to copy)</div>
              <div class="chip-row">
                ${
                  step.apis.length > 0
                    ? step.apis
                        .map(
                          (api) =>
                            `<button class="code-chip" data-action="copy-text" data-copy="${esc(api)}">${esc(api)}</button>`,
                        )
                        .join("")
                    : `<span style="font-size: 12px; color: var(--text-muted);">No direct API calls.</span>`
                }
              </div>
            </div>

            <div class="card-subtle">
              <div style="font-size: 11.5px; font-weight: 700; color: var(--text-muted); margin-bottom: 8px;">HIDDEN WORKERS & LOOPS</div>
              <div class="chip-row">
                ${
                  step.workers.length > 0
                    ? step.workers.map((w) => `<span class="pill pill-warn mono">${esc(w)}</span>`).join("")
                    : `<span style="font-size: 12px; color: var(--text-muted);">None triggered in this scene.</span>`
                }
              </div>
            </div>

            <div class="card-subtle">
              <div style="font-size: 11.5px; font-weight: 700; color: var(--text-muted); margin-bottom: 8px;">TRANSCRIPTS & SCHEMAS</div>
              <div class="chip-row">
                ${
                  step.transcripts.length > 0
                    ? step.transcripts.map((tr) => `<span class="pill pill-info mono">${esc(tr)}</span>`).join("")
                    : `<span style="font-size: 12px; color: var(--text-muted);">None in this scene.</span>`
                }
              </div>
            </div>

            <div class="card-subtle">
              <div style="font-size: 11.5px; font-weight: 700; color: var(--text-muted); margin-bottom: 8px;">SAFEGUARD CARDS</div>
              <div class="chip-row">
                ${
                  step.safeguardCards.length > 0
                    ? step.safeguardCards.map((sg) => `<span class="pill pill-pass mono">${esc(sg)}</span>`).join("")
                    : `<span style="font-size: 12px; color: var(--text-muted);">None in this scene.</span>`
                }
              </div>
            </div>
          </div>
        </section>

        <!-- Inline Data Setup & Scoped Reset Bar -->
        ${
          linkedDataActions.length > 0
            ? `
          <section class="card">
            <div class="section-head" style="margin-bottom: 10px;">
              <div>
                <h2 class="section-title">🧪 ${esc(t(locale, "inlineDataSetup"))}</h2>
                <p class="section-sub">Preview SQL/CLI/HTTP dry-runs or execute scoped fixtures right from this step.</p>
              </div>
            </div>
            <div class="chip-row">
              ${linkedDataActions
                .map((act) => {
                  const riskCls =
                    act.riskLevel === "DESTRUCTIVE"
                      ? "btn-fail"
                      : act.riskLevel === "MODERATE"
                        ? "btn-warn"
                        : "btn-pass";
                  return `
                    <button class="btn btn-sm ${riskCls}" data-action="open-data-action-modal" data-action-id="${esc(act.id)}">
                      ⚡ ${esc(act.title)} <span class="mono" style="opacity: 0.78;">[${esc(act.riskLevel)}]</span>
                    </button>
                  `;
                })
                .join("")}
            </div>
          </section>
        `
            : ""
        }

        <!-- Verdict & Evidence Control Bar -->
        <section class="card">
          <div class="section-head">
            <div>
              <h2 class="section-title">⚖ ${esc(t(locale, "verdictAndEvidence"))}</h2>
              <p class="section-sub">Record your verdict, HTTP/UI observation, trace IDs, or log a defect bound directly to <code class="mono">${esc(step.id)}</code>.</p>
            </div>
            <button class="btn btn-sm btn-fail" data-action="open-defect-modal" data-step-id="${esc(step.id)}">
              ${esc(t(locale, "logDefect"))}
            </button>
          </div>

          <div class="verdict-buttons">
            ${VERDICT_OPTIONS.map(
              (opt) => `
              <button
                class="verdict-btn ${stepState.verdict === opt.value ? "active" : ""}"
                data-action="set-verdict"
                data-step-id="${esc(step.id)}"
                data-verdict="${opt.value}"
              >
                ${esc(opt.label)}
              </button>
            `,
            ).join("")}
          </div>

          <div style="display: grid; gap: 12px;">
            <div>
              <label class="field-label" for="step-observed-input">${esc(t(locale, "observedResult"))}</label>
              <input
                id="step-observed-input"
                type="text"
                class="input mono"
                placeholder="e.g. HTTP 201 Created · paymentId=pay_01J... · ledger balanced"
                value="${esc(stepState.observedResult)}"
                data-action="step-observed-input"
                data-step-id="${esc(step.id)}"
              />
            </div>
            <div>
              <label class="field-label" for="step-notes-input">${esc(t(locale, "notesEvidence"))}</label>
              <textarea
                id="step-notes-input"
                class="textarea"
                placeholder="Paste response snippets, correlation IDs, screenshots refs, or contract observations…"
                data-action="step-notes-input"
                data-step-id="${esc(step.id)}"
              >${esc(stepState.notes)}</textarea>
            </div>
            <div style="display: flex; align-items: center; justify-content: space-between; gap: 10px;">
              <span style="font-size: 12px; color: var(--text-muted);" id="notes-save-indicator">
                ${notesDirty ? "Unsaved changes (auto-saves shortly)…" : "All notes synced to SQLite."}
              </span>
              <button class="btn btn-primary btn-sm" data-action="save-step-notes" data-step-id="${esc(step.id)}">
                💾 ${esc(t(locale, "saveNotes"))}
              </button>
            </div>
          </div>

          ${
            stepDefects.length > 0
              ? `
            <div style="margin-top: 16px; padding-top: 12px; border-top: 1px solid var(--border);">
              <div style="font-size: 12px; font-weight: 700; margin-bottom: 8px;">Logged Defects on This Step (${stepDefects.length})</div>
              <div class="list-stack">
                ${stepDefects
                  .map(
                    (d) => `
                  <div class="list-item">
                    <div>
                      <div class="chip-row" style="margin-bottom: 3px;">
                        <span class="pill pill-fail">${esc(d.severity)}</span>
                        <span class="pill pill-muted">${esc(d.status)}</span>
                      </div>
                      <div style="font-weight: 700; font-size: 13px;">${esc(d.title)}</div>
                      <div style="font-size: 12px; color: var(--text-muted);">${esc(d.description)}</div>
                    </div>
                  </div>
                `,
                  )
                  .join("")}
              </div>
            </div>
          `
              : ""
          }
        </section>

        ${
          isLastInAct
            ? `
          <div class="epilogue-banner">
            <div class="banner-eyebrow">ACT ${esc(String(currentAct.number).padStart(2, "0"))} · ${esc(t(locale, "actEpilogue"))}</div>
            <div style="font-size: 13.5px; color: var(--text);">${rt(currentAct.storyEpilogue)}</div>
          </div>
        `
            : ""
        }

        <!-- Prev / Next Story Navigation -->
        <div class="story-nav-footer">
          ${
            prevStep
              ? `<button class="btn" data-action="select-step" data-step-id="${esc(prevStep.id)}">${esc(t(locale, "prevStep"))}: ${esc(prevStep.title)}</button>`
              : `<span></span>`
          }
          ${
            nextStep
              ? `<button class="btn btn-primary" data-action="select-step" data-step-id="${esc(nextStep.id)}">${esc(t(locale, "nextStep"))}: ${esc(nextStep.title)}</button>`
              : `<button class="btn btn-pass" data-action="switch-view" data-view="export">Finish & Export Sign-Off Report →</button>`
          }
        </div>
      </main>
    </div>
  `;
}
