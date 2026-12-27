import { chapterCopy, lessonFor, stepTitle } from "../lesson.ts";
// Story Walkthrough reader: collapsible outline, authored step content, checks, confirmations, defects.
import {
  CHAPTERS,
  STEPS,
  STEP_BY_ID,
  nextStepId,
  previousStepId,
} from "../../../../catalog/path.ts";
import { coverageForStep } from "../../../../catalog/coverage.ts";
import { TERM_BY_ID } from "../../../../catalog/terms.ts";
import { getVerifierSpec } from "../../../../catalog/verifiers.ts";
import type {
  StepBlock,
  StepCheck,
  StepContent,
  StepMeta,
  StepStatus,
  VerificationResult,
} from "../../../../catalog/types.ts";
import {
  createDefect,
  runStepCheck,
  setConfirmation,
  setStepStatus,
  type DefectRow,
  type VerificationResult as ApiVerificationResult,
} from "../api.ts";
import { h, formatDateTime } from "../dom.ts";
import { t } from "../i18n.ts";
import { renderMarkdownToHtml } from "../markdown.ts";
import { navigate } from "../router.ts";
import { readSessionJson, runStorageKey, writeSessionJson } from "../storage.ts";
import type { ViewContext } from "../context.ts";

import { runProgress, statusLabel } from "../progress.ts";

function statusChip(status: StepStatus) {
  return h("span", { class: `v3-status-chip status-${status}` }, statusLabel(status));
}

const STATUS_LABEL: Record<StepStatus, string> = {
  pending: "markPending",
  in_progress: "markInProgress",
  passed: "markPassed",
  failed: "markFailed",
  blocked: "markBlocked",
};

const paramCache = new Map<string, Map<string, string>>();
const defectDraft: {
  title: string;
  severity: DefectRow["severity"];
  reproNotes: string;
  expectedBehavior: string;
  actualBehavior: string;
} = { title: "", severity: "MEDIUM", reproNotes: "", expectedBehavior: "", actualBehavior: "" };
const checkingSet = new Set<string>();
const lastCheckErrors = new Map<string, string>();

function paramsForRun(runId: string): Map<string, string> {
  let map = paramCache.get(runId);
  if (!map) {
    const stored = readSessionJson<Record<string, string>>(runStorageKey(runId, "step-params"), {});
    map = new Map(Object.entries(stored));
    paramCache.set(runId, map);
  }
  return map;
}

function setParamValue(runId: string, key: string, value: string): void {
  const map = paramsForRun(runId);
  map.set(key, value);
  writeSessionJson(runStorageKey(runId, "step-params"), Object.fromEntries(map));
}

function urlAnchor(url: string): HTMLElement {
  return h("a", { href: url, target: "_blank", rel: "noopener noreferrer" }, url);
}

function inlineNodes(text: string): Node[] {
  const root = h("span");
  const stack: HTMLElement[] = [root];
  const current = (): HTMLElement => stack[stack.length - 1]!;
  const appendPlain = (chunk: string): void => {
    for (const ch of chunk) {
      if (ch === "(") {
        const paren = h("span", { class: "v3-paren" }, "(");
        current().appendChild(paren);
        stack.push(paren);
      } else if (ch === ")" && stack.length > 1) {
        current().appendChild(document.createTextNode(")"));
        stack.pop();
      } else {
        current().appendChild(document.createTextNode(ch));
      }
    }
  };
  const pattern = /(`[^`]+`|\*\*[^*]+\*\*|https?:\/\/[^\s<>"'`]+)/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > last) appendPlain(text.slice(last, match.index));
    const token = match[0];
    if (token.startsWith("`")) {
      const inner = token.slice(1, -1);
      const node = /^https?:\/\//i.test(inner)
        ? h("a", { href: inner, target: "_blank", rel: "noopener noreferrer" }, h("code", null, inner))
        : h("code", null, inner);
      current().appendChild(node);
    } else if (token.startsWith("**")) {
      current().appendChild(h("strong", null, ...inlineNodes(token.slice(2, -2))));
    } else {
      const { url, trailing } = trimUrlPunctuation(token);
      current().appendChild(urlAnchor(url));
      if (trailing) appendPlain(trailing);
    }
    last = match.index + token.length;
  }
  if (last < text.length) appendPlain(text.slice(last));
  return Array.from(root.childNodes);
}

function trimUrlPunctuation(raw: string): { url: string; trailing: string } {
  let url = raw;
  let trailing = "";
  while (url.length > 0) {
    const last = url[url.length - 1]!;
    if (".,;:!?".includes(last)) {
      trailing = last + trailing;
      url = url.slice(0, -1);
      continue;
    }
    if (last === ")" && (url.match(/\(/g)?.length ?? 0) < (url.match(/\)/g)?.length ?? 0)) {
      trailing = last + trailing;
      url = url.slice(0, -1);
      continue;
    }
    if (last === "]" && (url.match(/\[/g)?.length ?? 0) < (url.match(/\]/g)?.length ?? 0)) {
      trailing = last + trailing;
      url = url.slice(0, -1);
      continue;
    }
    break;
  }
  return { url, trailing };
}

function renderBlock(block: StepBlock, ctx: ViewContext): HTMLElement {
  switch (block.kind) {
    case "paragraph":
      return h("p", null, ...inlineNodes(block.text));
    case "bullets": {
      const list = h("ul", { class: "v3-list" });
      for (const item of block.items) list.appendChild(h("li", null, ...inlineNodes(item)));
      return list;
    }
    case "numbered": {
      const list = h("ol", {
        class: "v3-numbered",
        ...(block.start && block.start > 1 ? { start: block.start } : {}),
      });
      for (const item of block.items) list.appendChild(h("li", null, ...inlineNodes(item)));
      return list;
    }
    case "callout":
      return h(
        "div",
        { class: `v3-callout tone-${block.tone}` },
        block.title ? h("strong", null, block.title) : null,
        h("p", null, ...inlineNodes(block.text)),
      );
    case "facts": {
      const dl = h("dl", { class: "v3-facts" });
      for (const item of block.items) {
        dl.appendChild(h("dt", null, item.label));
        dl.appendChild(h("dd", null, ...inlineNodes(item.value)));
      }
      return dl;
    }
    case "code": {
      const copyButton = h(
        "button",
        {
          type: "button",
          class: "v3-btn v3-btn-small",
          "data-copy-code": "true",
          onClick: async () => {
            try {
              await navigator.clipboard.writeText(block.text);
              copyButton.textContent = t("copied");
              window.setTimeout(() => {
                copyButton.textContent = t("copy");
              }, 1500);
            } catch {
              ctx.toast(t("copyFailed"));
            }
          },
        },
        t("copy"),
      );
      return h(
        "div",
        { class: "v3-code-block" },
        h(
          "div",
          { class: "v3-code-head" },
          block.label ? h("span", { class: "v3-code-label" }, block.label) : h("span"),
          copyButton,
        ),
        h("pre", null, h("code", { class: block.language ? `language-${block.language}` : "" }, block.text)),
      );
    }
    case "table": {
      const table = h("table", { class: "v3-table" });
      if (block.caption) table.appendChild(h("caption", null, ...inlineNodes(block.caption)));
      const thead = h("thead");
      const headRow = h("tr");
      for (const cell of block.headers) headRow.appendChild(h("th", { scope: "col" }, ...inlineNodes(cell)));
      thead.appendChild(headRow);
      table.appendChild(thead);
      const tbody = h("tbody");
      for (const row of block.rows) {
        const tr = h("tr");
        for (const cell of row) tr.appendChild(h("td", null, ...inlineNodes(cell)));
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      return table;
    }
    case "terms": {
      const wrap = h("div", { class: "v3-term-chips" });
      for (const termId of block.termIds) {
        const term = TERM_BY_ID.get(termId);
        if (!term) {
          wrap.appendChild(h("span", { class: "v3-term-chip" }, termId));
          continue;
        }
        wrap.appendChild(
          h(
            "a",
            { class: "v3-term-chip", href: `/glossary?term=${encodeURIComponent(term.id)}`, title: term.full },
            h("strong", null, term.term),
            h("span", null, ...inlineNodes(term.short)),
          ),
        );
      }
      return wrap;
    }
    default:
      return h("pre", null, JSON.stringify(block));
  }
}

function renderBlocks(blocks: StepBlock[], ctx: ViewContext): HTMLElement[] {
  return blocks.map((block) => renderBlock(block, ctx));
}

function renderOutline(current: StepMeta, ctx: ViewContext): HTMLElement {
  const progress = runProgress(ctx.state);
  const aside = h("aside", { class: "v3-outline", "aria-label": t("outline") });
  aside.appendChild(h("h2", { class: "v3-outline-title" }, t("outline")));
  for (const chapter of CHAPTERS) {
    const isCurrent = chapter.number === current.chapterNumber;
    const details = h("details", { class: "v3-outline-chapter", ...(isCurrent ? { open: true } : {}) });
    details.appendChild(
      h(
        "summary",
        null,
        h("span", { class: "v3-outline-num" }, String(chapter.number)),
        h("span", null, chapterCopy(chapter).title,
          statusChip(progress.chapterProgress(chapter.stepIds).status)),
      ),
    );
    const list = h("ol", { class: "v3-outline-steps" });
    for (const stepId of chapter.stepIds) {
      const step = STEP_BY_ID.get(stepId);
      if (!step) continue;
      const active = step.id === current.id;
      list.appendChild(
        h(
          "li",
          null,
          h(
            "a",
            {
              href: step.path,
              class: active ? "v3-outline-link is-current" : "v3-outline-link",
              ...(active ? { "aria-current": "page" } : {}),
            },
            h("span", null, step.id, statusChip(progress.stepStatus(step.id))),
            h("span", null, stepTitle(step)),
          ),
        ),
      );
    }
    details.appendChild(list);
    aside.appendChild(details);
  }
  return aside;
}

function readResult(row: { observed: unknown }): ApiVerificationResult | null {
  const observed = row.observed;
  if (typeof observed === "object" && observed !== null && "status" in (observed as Record<string, unknown>)) {
    return observed as ApiVerificationResult;
  }
  return null;
}

function checkWidget(
  ctx: ViewContext,
  step: StepMeta,
  check: StepCheck,
  index: number,
): HTMLElement {
  const runId = ctx.state.activeRunId;
  const card = h("div", { class: "v3-check-card", "data-check-id": check.id });
  card.appendChild(
    h(
      "div",
      { class: "v3-check-head" },
      h("div", null, h("strong", null, ...inlineNodes(check.label)), check.description ? h("p", { class: "v3-muted" }, ...inlineNodes(check.description)) : null),
      h("span", { class: "v3-check-kind" }, check.kind === "system" ? t("checks") : check.kind === "command" ? t("commandCheck") : t("confirmations")),
    ),
  );

  if (check.kind === "system" && check.verifierId) {
    const verifierId = check.verifierId;
    const spec = getVerifierSpec(verifierId);
    let resultRow: (typeof ctx.state.checks)[number] | undefined;
    for (const row of ctx.state.checks) {
      if (row.stepId !== step.id || row.checkId !== verifierId) continue;
      if (!resultRow || (row.checkedAt ?? "") > (resultRow.checkedAt ?? "")) resultRow = row;
    }
    const lastResult = resultRow ? readResult(resultRow) : null;
    const expected = check.expected ?? (spec ? spec.expected.join(" ") : "");
    if (expected) {
      card.appendChild(h("p", { class: "v3-check-expected" }, h("strong", null, `${t("expectedOutput")}: `), ...inlineNodes(expected)));
    }
    const paramInputs = new Map<string, HTMLInputElement | HTMLSelectElement>();
    if (spec && spec.params.length > 0) {
      const paramRow = h("div", { class: "v3-param-grid" });
      const storedParams = paramsForRun(runId);
      for (const name of spec.params) {
        const key = `${step.id}:${verifierId}:${name}`;
        const sharedKey = `${step.id}:*:${name}`;
        const required = spec.requiredParams.includes(name);
        const input = h("input", {
          type: "text",
          class: "v3-input",
          value: storedParams.get(key) ?? storedParams.get(sharedKey) ?? "",
          placeholder: t(required ? "requiredLabel" : "optionalLabel"),
          "data-param": name,
          "data-param-run": runId,
          onInput: (event: Event) => {
            const value = (event.target as HTMLInputElement).value;
            setParamValue(runId, key, value);
            setParamValue(runId, sharedKey, value);
          },
        }) as HTMLInputElement;
        paramInputs.set(name, input);
        paramRow.appendChild(
          h(
            "label",
            { class: "v3-field" },
            h("span", null, `${name}${required ? ` (${t("requiredLabel")})` : ` (${t("optionalLabel")})`}`),
            input,
          ),
        );
      }
      card.appendChild(paramRow);
    }

    const error = lastCheckErrors.get(`${step.id}:${verifierId}`);
    if (error) card.appendChild(h("div", { class: "v3-callout tone-danger" }, error));

    const runButton = h(
      "button",
      {
        type: "button",
        class: "v3-btn v3-btn-primary v3-btn-small",
        disabled: checkingSet.has(`${step.id}:${verifierId}`),
        onClick: async () => {
          const key = `${step.id}:${verifierId}`;
          checkingSet.add(key);
          lastCheckErrors.delete(key);
          const params: Record<string, string> = {};
          const currentParams = paramsForRun(runId);
          for (const name of spec?.params ?? []) {
            const value =
              (currentParams.get(`${step.id}:${verifierId}:${name}`) ??
                currentParams.get(`${step.id}:*:${name}`) ??
                "").trim();
            if (value) params[name] = value;
          }
          ctx.rerender();
          try {
            const result: VerificationResult = await runStepCheck(runId, step.id, verifierId, params);
            if (result.status === "FAILED" && result.reason) {
              // Result is shown in the card; keep any transport-level hint separate.
            }
          } catch (errorValue) {
            lastCheckErrors.set(key, errorValue instanceof Error ? errorValue.message : String(errorValue));
          } finally {
            checkingSet.delete(key);
            await ctx.refreshState();
            ctx.rerender();
          }
        },
      },
      checkingSet.has(`${step.id}:${verifierId}`) ? t("checking") : `${t("checkNow")} (${index + 1})`,
    );
    card.appendChild(h("div", { class: "v3-check-actions" }, runButton));

    if (lastResult) {
      card.appendChild(renderVerificationResult(lastResult, resultRow?.checkedAt ?? lastResult.checkedAt));
    }
    return card;
  }

  // Command and tester checks are confirmed by the tester, never auto-passed.
  const row = ctx.state.confirmations.find((entry) => entry.stepId === step.id && entry.confirmationId === check.id);
  const checked = row?.checked ?? false;
  if (check.command) {
    card.appendChild(h("pre", { class: "v3-code-inline" }, h("code", null, check.command)));
  }
  if (check.expected) {
    card.appendChild(h("p", { class: "v3-check-expected" }, h("strong", null, `${t("expectedOutput")}: `), ...inlineNodes(check.expected)));
  }
  card.appendChild(
    h(
      "label",
      { class: "v3-checkbox-row" },
      h("input", {
        type: "checkbox",
        checked,
        onChange: async (event: Event) => {
          await setConfirmation(runId, step.id, check.id, (event.target as HTMLInputElement).checked);
          await ctx.refreshState();
          ctx.rerender();
        },
      }),
      h("span", null, ...inlineNodes(check.label)),
    ),
  );
  return card;
}

function renderVerificationResult(result: ApiVerificationResult, checkedAt?: string): HTMLElement {
  const tone =
    result.status === "PASSED"
      ? "success"
      : result.status === "FAILED"
        ? "danger"
        : result.status === "BLOCKED"
          ? "warning"
          : "info";
  const box = h("div", { class: `v3-check-result tone-${tone}` });
  box.appendChild(
    h(
      "div",
      { class: "v3-check-result-head" },
      h("strong", null, result.status),
      h("span", { class: "v3-muted v3-small" }, formatDateTime(checkedAt ?? result.checkedAt)),
    ),
  );
  if (result.reason) box.appendChild(h("p", null, ...inlineNodes(result.reason)));
  if (result.observed.length > 0) {
    const list = h("ul", { class: "v3-list v3-small" });
    for (const line of result.observed) list.appendChild(h("li", null, ...inlineNodes(line)));
    box.appendChild(h("div", { class: "v3-small" }, h("strong", null, `${t("observedLabel")}:`), list));
  }
  if (result.expected.length > 0) {
    box.appendChild(
      h("p", { class: "v3-small v3-muted" }, h("strong", null, `${t("expectedOutput")}: `), ...inlineNodes(result.expected.join(" "))),
    );
  }
  if (result.fixHint) box.appendChild(h("p", { class: "v3-small" }, h("strong", null, "Fix: "), ...inlineNodes(result.fixHint)));
  if (result.evidence.length > 0) {
    const details = h("details", { class: "v3-small" });
    details.appendChild(h("summary", null, `${t("evidenceLabel")} (${result.evidence.length})`));
    const list = h("ul", { class: "v3-list" });
    for (const entry of result.evidence) {
      list.appendChild(h("li", null, `${entry.label} · ${entry.target} · ${entry.summary}`));
    }
    details.appendChild(list);
    box.appendChild(details);
  }
  return box;
}

function renderDefectSection(ctx: ViewContext, step: StepMeta): HTMLElement {
  const runId = ctx.state.activeRunId;
  const section = h("section", { class: "v3-card v3-defects" });
  const stepDefects = ctx.state.defects.filter((defect) => defect.stepId === step.id);
  section.appendChild(h("h2", null, t("logDefect")));
  if (stepDefects.length > 0) {
    section.appendChild(h("h3", null, t("defectsForStep")));
    const list = h("ul", { class: "v3-defect-list" });
    for (const defect of stepDefects) {
      list.appendChild(
        h(
          "li",
          null,
          h("span", { class: `v3-sev sev-${defect.severity.toLowerCase()}` }, defect.severity),
          h("strong", null, defect.title),
          defect.reproNotes ? h("p", { class: "v3-muted v3-small" }, defect.reproNotes) : null,
        ),
      );
    }
    section.appendChild(list);
  }

  const titleInput = h("input", {
    type: "text",
    class: "v3-input",
    placeholder: t("shortDefectTitle"),
    value: defectDraft.title,
    onInput: (event: Event) => {
      defectDraft.title = (event.target as HTMLInputElement).value;
    },
  });
  const severitySelect = h("select", {
    class: "v3-input",
    onChange: (event: Event) => {
      defectDraft.severity = (event.target as HTMLSelectElement).value as DefectRow["severity"];
    },
  });
  for (const severity of ["LOW", "MEDIUM", "HIGH", "CRITICAL"] as const) {
    severitySelect.appendChild(h("option", { value: severity, ...(defectDraft.severity === severity ? { selected: true } : {}) }, severity));
  }
  const reproInput = h("textarea", {
    class: "v3-input",
    rows: "2",
    placeholder: t("defectRepro"),
    onInput: (event: Event) => {
      defectDraft.reproNotes = (event.target as HTMLTextAreaElement).value;
    },
  });
  const expectedInput = h("input", {
    type: "text",
    class: "v3-input",
    placeholder: t("defectExpected"),
    value: defectDraft.expectedBehavior,
    onInput: (event: Event) => {
      defectDraft.expectedBehavior = (event.target as HTMLInputElement).value;
    },
  });
  const actualInput = h("input", {
    type: "text",
    class: "v3-input",
    placeholder: t("defectActual"),
    value: defectDraft.actualBehavior,
    onInput: (event: Event) => {
      defectDraft.actualBehavior = (event.target as HTMLInputElement).value;
    },
  });
  const addButton = h(
    "button",
    {
      type: "button",
      class: "v3-btn v3-btn-primary v3-btn-small",
      onClick: async () => {
        const title = defectDraft.title.trim();
        if (!title) {
          ctx.toast(t("needDefectTitle"));
          return;
        }
        await createDefect(runId, {
          stepId: step.id,
          title,
          severity: defectDraft.severity,
          reproNotes: defectDraft.reproNotes,
          expectedBehavior: defectDraft.expectedBehavior,
          actualBehavior: defectDraft.actualBehavior,
        });
        defectDraft.title = "";
        defectDraft.reproNotes = "";
        defectDraft.expectedBehavior = "";
        defectDraft.actualBehavior = "";
        ctx.toast(t("defectCreated"));
        await ctx.refreshState();
        ctx.rerender();
      },
    },
    t("addDefect"),
  );
  section.appendChild(
    h(
      "div",
      { class: "v3-defect-form" },
      h("label", { class: "v3-field" }, h("span", null, t("defectTitle")), titleInput),
      h("label", { class: "v3-field" }, h("span", null, t("defectSeverity")), severitySelect),
      h("label", { class: "v3-field" }, h("span", null, t("defectRepro")), reproInput),
      h("label", { class: "v3-field" }, h("span", null, t("defectExpected")), expectedInput),
      h("label", { class: "v3-field" }, h("span", null, t("defectActual")), actualInput),
      addButton,
    ),
  );
  return section;
}

function renderMarkdownProse(markdown: string, ctx: ViewContext, lang: string): HTMLElement {
  const card = h("section", { class: "v3-card v3-md-prose" });
  const body = h("div", { class: "v3-prose v3-md-body", lang, dir: lang === "ar" ? "rtl" : "ltr" });
  body.innerHTML = renderMarkdownToHtml(markdown);
  for (const button of body.querySelectorAll<HTMLButtonElement>("[data-copy-code]")) {
    button.textContent = t("copy");
  }
  body.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as Element | null)?.closest?.("[data-copy-code]") as HTMLButtonElement | null;
    if (!button) return;
    const code = button.closest(".v3-code-block")?.querySelector("pre code")?.textContent ?? "";
    void navigator.clipboard
      .writeText(code)
      .then(() => {
        button.textContent = t("copied");
        window.setTimeout(() => {
          button.textContent = t("copy");
        }, 1500);
      })
      .catch(() => ctx.toast(t("copyFailed")));
  });
  card.appendChild(body);
  return card;
}

function renderOptionalDataLabCard(content: StepContent): HTMLElement {
  const quick = h(
    "aside",
    { class: "v3-card v3-md-datalab" },
    h("h2", null, t("optionalDataLab")),
    h(
      "p",
      { class: "v3-muted v3-small" },
      ...inlineNodes(
        content.dataLabGuidance ??
          "Data Lab is optional. Each shortcut opens Data Lab with the action selected. Press **Preflight** until **Preflight · PASSED**, type the exact phrase under **Type exactly:** into **Type the exact confirmation phrase**, press **Run action**, and read the **Result** box. A shortcut replaces only the matching by-hand step; the testing and proof stay with you. Do not assume the shortcut ran; if **Result · Run failed**, follow the failure hints below.",
      ),
    ),
  );
  for (const ref of content.optionalDataLab) {
    quick.appendChild(
      h(
        "div",
        { class: "v3-quick-row" },
        h(
          "a",
          { class: "v3-btn v3-btn-small", href: `/data-lab?action=${encodeURIComponent(ref.actionId)}` },
          ref.label,
        ),
        ref.note ? h("span", { class: "v3-muted v3-small" }, ...inlineNodes(ref.note)) : null,
      ),
    );
  }
  return quick;
}

function renderContentCompleted(ctx: ViewContext, step: StepMeta, content: StepContent, lang: string): HTMLElement {
  const wrap = h("div", { class: "v3-step-content" });

  const introducedTermIds = [
    ...new Set([
      ...(content.termIds ?? []),
      ...[...(content.setupByHand ?? []), ...(content.walkthrough ?? [])]
        .filter((block): block is Extract<StepBlock, { kind: "terms" }> => block.kind === "terms")
        .flatMap((block) => block.termIds),
    ]),
  ];
  if (introducedTermIds.length > 0) {
    const termCard = h(
      "section",
      { class: "v3-card v3-key-terms", "data-uat-v3-key-terms": "true" },
      h("h2", null, t("keyTerms")),
      h(
        "div",
        { class: "v3-term-chips" },
        introducedTermIds.map((termId) => {
          const term = TERM_BY_ID.get(termId);
          if (!term) return h("span", { class: "v3-term-chip" }, termId);
          return h(
            "a",
            {
              class: "v3-term-chip",
              href: `/glossary?term=${encodeURIComponent(term.id)}`,
              title: term.full,
            },
            h("strong", null, term.term),
            h("span", null, ...inlineNodes(term.short)),
          );
        }),
      ),
    );
    wrap.appendChild(termCard);
  }

  if (content.markdown) {
    const hasOptionalDataLab = content.optionalDataLab.length > 0;
    const layout = h("div", {
      class: hasOptionalDataLab ? "v3-md-layout" : "v3-md-layout is-single",
    });
    layout.appendChild(renderMarkdownProse(content.markdown, ctx, lang));
    if (hasOptionalDataLab) layout.appendChild(renderOptionalDataLabCard(content));
    wrap.appendChild(layout);
  } else {
    wrap.appendChild(
      h(
        "section",
        { class: "v3-card" },
        h("h2", null, t("whatThisIs")),
        h("p", { class: "v3-lead-text" }, ...inlineNodes(content.whatThisIs ?? "")),
        h("h2", null, t("whyItMatters")),
        h("p", null, ...inlineNodes(content.whyItMatters ?? "")),
      ),
    );

    // Dual-path setup (hide the Optional Data Lab column when this step has no shortcuts)
    const hasOptionalDataLab = content.optionalDataLab.length > 0;
    const setup = h("section", { class: hasOptionalDataLab ? "v3-setup-grid" : "v3-setup-grid is-single" });
    setup.appendChild(
      h(
        "div",
        { class: "v3-card" },
        h("h2", null, t("setupByHand")),
        ...renderBlocks(content.setupByHand ?? [], ctx),
      ),
    );
    if (hasOptionalDataLab) {
      setup.appendChild(renderOptionalDataLabCard(content));
    }
    wrap.appendChild(setup);

    // Walkthrough (terms blocks are lifted into the "Key terms" card above)
    wrap.appendChild(
      h(
        "section",
        { class: "v3-card" },
        h("h2", null, t("walkthroughSection")),
        h(
          "div",
          { class: "v3-prose" },
          ...renderBlocks((content.walkthrough ?? []).filter((block) => block.kind !== "terms"), ctx),
        ),
      ),
    );
  }

  // Behind the scenes (always visible)
  wrap.appendChild(
    h(
      "section",
      { class: "v3-card v3-behind" },
      h("h2", null, t("behindScenes")),
      h(
        "ul",
        { class: "v3-list" },
        content.behindTheScenes.map((line) => h("li", null, ...inlineNodes(line))),
      ),
    ),
  );

  // Checks + confirmations
  const checkSection = h("section", { class: "v3-card v3-checks-section" });
  checkSection.appendChild(h("h2", null, t("checks")));
  if (content.checks.length === 0) {
    checkSection.appendChild(h("p", { class: "v3-muted" }, t("emptyChecks")));
  }
  content.checks.forEach((check, index) => {
    checkSection.appendChild(checkWidget(ctx, step, check, index));
  });
  if (content.confirmations.length > 0) {
    checkSection.appendChild(h("h3", null, t("confirmations")));
    const list = h("div", { class: "v3-confirm-list" });
    for (const confirmation of content.confirmations) {
      const row = ctx.state.confirmations.find(
        (entry) => entry.stepId === step.id && entry.confirmationId === confirmation.id,
      );
      list.appendChild(
        h(
          "label",
          { class: "v3-checkbox-row" },
          h("input", {
            type: "checkbox",
            checked: row?.checked ?? false,
            "data-confirmation-id": confirmation.id,
            onChange: async (event: Event) => {
              await setConfirmation(
                ctx.state.activeRunId,
                step.id,
                confirmation.id,
                (event.target as HTMLInputElement).checked,
              );
              await ctx.refreshState();
              ctx.rerender();
            },
          }),
          h("span", null, ...inlineNodes(confirmation.label)),
        ),
      );
    }
    checkSection.appendChild(list);
  }
  wrap.appendChild(checkSection);

  // Failure hints
  if (content.failureHints.length > 0) {
    const hints = h("section", { class: "v3-card" });
    hints.appendChild(h("h2", null, t("failureHints")));
    const table = h("table", { class: "v3-table" });
    const thead = h("thead");
    thead.appendChild(h("tr", null, h("th", { scope: "col" }, t("hintSymptom")), h("th", { scope: "col" }, t("hintAction"))));
    table.appendChild(thead);
    const tbody = h("tbody");
    for (const hint of content.failureHints) {
      tbody.appendChild(h("tr", null, h("td", null, ...inlineNodes(hint.symptom)), h("td", null, ...inlineNodes(hint.fix))));
    }
    table.appendChild(tbody);
    hints.appendChild(table);
    wrap.appendChild(hints);
  }

  // Collapsed engineering reference + covered items
  const eng = h("details", { class: "v3-card v3-eng-ref" });
  eng.appendChild(h("summary", null, `${t("engineeringRef")} — ${content.engineeringReference.title}`));
  const engBody = h("div", { class: "v3-prose" });
  for (const line of content.engineeringReference.lines) {
    engBody.appendChild(h("p", null, ...inlineNodes(line)));
  }
  const covered = coverageForStep(step.id);
  if (covered.length > 0) {
    engBody.appendChild(h("h3", null, `${t("coveredItems")} (${covered.length})`));
    engBody.appendChild(
      h(
        "div",
        { class: "v3-term-chips" },
        covered.map((item) =>
          h("span", { class: "v3-coverage-chip", title: item.detail ?? item.label }, item.label),
        ),
      ),
    );
  }
  eng.appendChild(engBody);
  wrap.appendChild(eng);

  wrap.appendChild(renderDefectSection(ctx, step));
  return wrap;
}

export function renderWalkthrough(
  ctx: ViewContext,
  chapterNumber: number,
  stepId: string,
): HTMLElement {
  const root = h("div", { class: "v3-view v3-walkthrough-view" });
  const step = STEP_BY_ID.get(stepId);
  if (!step || step.chapterNumber !== chapterNumber) {
    root.appendChild(
      h(
        "section",
        { class: "v3-card v3-notfound" },
        h("h1", null, t("stepNotFoundTitle")),
        h("p", null, t("stepNotFoundBody")),
        h("a", { class: "v3-btn v3-btn-primary", href: "/" }, t("navHome")),
      ),
    );
    return root;
  }

  const layout = h("div", { class: "v3-walkthrough-layout" });
  layout.appendChild(renderOutline(step, ctx));
  const article = h("article", { class: "v3-article" });
  const stateRow = ctx.state.stepStates.find((row) => row.stepId === step.id);
  const status: StepStatus = stateRow?.status ?? "pending";
  const { content, lang } = lessonFor(step.id);
  const chapter = CHAPTERS.find((entry) => entry.number === step.chapterNumber);

  const header = h("header", { class: "v3-card v3-step-header" });
  header.appendChild(
    h(
      "div",
      { class: "v3-step-breadcrumb" },
      h("a", { href: "/" }, t("navHome")),
      " / ",
      h("span", null, `${t("chapterLabel")} ${step.chapterNumber} — ${chapter ? chapterCopy(chapter).title : ""}`),
      " / ",
      h("span", null, step.id),
    ),
  );
  header.appendChild(h("h1", null, stepTitle(step)));
  const meta = h(
    "div",
    { class: "v3-step-meta" },
    h("span", { class: `v3-status-chip status-${status}`, "data-uat-v3-step-status": "true" }, statusLabel(status)),
    content ? h("span", { class: "v3-chip" }, `${t("shapeLabel")}: ${t(content.shape)}`) : null,
    content?.estimatedMinutes ? h("span", { class: "v3-chip" }, t("minutesLabel").replace("{minutes}", String(content.estimatedMinutes))) : null,
    h("span", { class: "v3-chip v3-mono" }, step.id),
  );
  header.appendChild(meta);

  const statusControls = h("div", { class: "v3-status-controls" });
  statusControls.appendChild(h("span", { class: "v3-muted v3-small" }, `${t("statusLabel")}:`));
  const saveError = h("span", { role: "alert" });
  for (const nextStatus of ["pending", "in_progress", "passed", "failed", "blocked"] as const) {
    if (!content && nextStatus === "passed") continue;
    statusControls.appendChild(
      h(
        "button",
        {
          type: "button",
          class: `v3-btn v3-btn-small${status === nextStatus ? " v3-btn-primary" : ""}`,
          "aria-pressed": String(status === nextStatus),
          "data-step-status": nextStatus,
          onClick: async () => {
            const buttons = statusControls.querySelectorAll("button");
            buttons.forEach(button => button.disabled = true);
            saveError.textContent = "";
            try {
              await setStepStatus(ctx.state.activeRunId, step.id, nextStatus, stateRow?.notes);
              await ctx.refreshState();
              ctx.rerender();
            } catch {
              saveError.textContent = t("statusSaveError");
            } finally {
              buttons.forEach(button => button.disabled = false);
            }
          },
        },
        t(STATUS_LABEL[nextStatus]),
      ),
    );
  }
  statusControls.appendChild(saveError);
  header.appendChild(statusControls);

  const prevId = previousStepId(step.id);
  const nextId = nextStepId(step.id);
  const prev = prevId ? STEPS.find((entry) => entry.id === prevId) : null;
  const next = nextId ? STEPS.find((entry) => entry.id === nextId) : null;
  header.appendChild(
    h(
      "div",
      { class: "v3-step-nav" },
      prev ? h("a", { class: "v3-btn v3-btn-small", href: prev.path }, `${t("previous")}: ${prev.id}`) : h("span", null),
      next ? h("a", { class: "v3-btn v3-btn-small", href: next.path }, `${t("next")}: ${next.id}`) : h("span", null),
    ),
  );
  article.appendChild(header);

  if (content) {
    article.appendChild(renderContentCompleted(ctx, step, content, lang));
  } else {
    const placeholder = h("section", { class: "v3-card" });
    placeholder.appendChild(h("p", { class: "v3-callout tone-info" }, t("notAuthored")));
    const covered = coverageForStep(step.id);
    if (covered.length > 0) {
      placeholder.appendChild(h("h2", null, `${t("coveredItems")} (${covered.length})`));
      placeholder.appendChild(
        h(
          "div",
          { class: "v3-term-chips" },
          covered.map((item) =>
            h("span", { class: "v3-coverage-chip", title: item.detail ?? item.label }, item.label),
          ),
        ),
      );
    }
    placeholder.appendChild(renderDefectSection(ctx, step));
    article.appendChild(placeholder);
  }

  layout.appendChild(article);
  root.appendChild(layout);

  // Persist step navigation through the custom router.
  root.addEventListener("click", (event: MouseEvent) => {
    const anchor = (event.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
    if (!anchor) return;
    const href = anchor.getAttribute("href") ?? "";
    if (!href.startsWith("/") || href.startsWith("//") || href.startsWith("/api/")) return;
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    navigate(href);
  });

  return root;
}
