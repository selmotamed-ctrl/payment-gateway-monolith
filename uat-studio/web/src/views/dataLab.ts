import {
  DATA_LAB_ACTIONS,
  DATA_LAB_COPY,
} from "../../../catalog/l5/index.ts";
import type { DataLabActionMeta, VerificationResult } from "../../../catalog/l5/types.ts";
import {
  fetchDatalabActions,
  fetchDatalabLogs,
  runDatalabAction,
  runPreflight,
  runVerify,
  type ActionLogRow,
  type PreflightCheck,
  type PreflightResult,
  type RunResult,
} from "../api.ts";
import {
  h,
  renderScreenNav,
  type ViewContext,
} from "../dom.ts";
import { createVerifyCard, renderVerificationResult } from "../verify.ts";

function banner(): HTMLElement {
  return h("div", { class: "datalab-header" },
    h("p", { class: "datalab-banner" }, DATA_LAB_COPY.banner),
    h("p", { class: "datalab-secondary" }, DATA_LAB_COPY.secondary),
  );
}

function copyText(text: string): void {
  const nav = navigator as Navigator & { clipboard?: Clipboard };
  if (nav.clipboard && typeof nav.clipboard.writeText === "function") {
    void nav.clipboard.writeText(text).catch(() => fallbackCopy(text));
    return;
  }
  fallbackCopy(text);
}

function fallbackCopy(text: string): void {
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  try {
    document.execCommand("copy");
  } catch {
    // clipboard unavailable
  }
  area.remove();
}

function copyButton(label: string, text: string): HTMLButtonElement {
  const btn = h("button", { type: "button", class: "btn copy-btn" }, "Copy") as HTMLButtonElement;
  btn.addEventListener("click", () => {
    copyText(text);
    btn.textContent = "Copied";
    setTimeout(() => {
      if (document.contains(btn)) btn.textContent = "Copy";
    }, 1500);
  });
  btn.setAttribute("aria-label", `${label} Copy`);
  return btn;
}

function renderLogsTable(host: HTMLElement): void {
  const section = h("section", { class: "datalab-logs" });
  section.appendChild(h("h2", null, DATA_LAB_COPY.logsHeading));
  const tbody = h("tbody");
  const table = h(
    "table",
    { class: "data-table" },
    h(
      "thead",
      null,
      h("tr", null, DATA_LAB_COPY.logColumns.map((col) => h("th", null, col))),
    ),
    tbody,
  );
  const empty = h("p", { class: "empty-state", hidden: true }, DATA_LAB_COPY.logsEmpty);
  section.appendChild(h("div", { class: "table-wrap" }, table));
  section.appendChild(empty);
  host.appendChild(section);

  fetchDatalabLogs(25)
    .then((logs: ActionLogRow[]) => {
      tbody.replaceChildren();
      if (logs.length === 0) {
        empty.removeAttribute("hidden");
        return;
      }
      for (const log of logs) {
        const time = log.createdAt.replace("T", " ").replace(/\.\d+Z$/, "Z");
        tbody.appendChild(
          h(
            "tr",
            null,
            h("td", null, time),
            h("td", null, log.actionId),
            h("td", null, log.result),
            h("td", null, `${log.durationMs} ms`),
          ),
        );
      }
    })
    .catch(() => {
      empty.removeAttribute("hidden");
    });
}

export function renderDataLabIndex(ctx: ViewContext): HTMLElement {
  const root = h("article", { class: "screen datalab-page" });
  root.appendChild(banner());
  root.appendChild(h("h1", { tabindex: "-1" }, DATA_LAB_COPY.h1));
  const intro = h("p", { class: "lead" });
  intro.appendChild(ctx.gloss(DATA_LAB_COPY.intro));
  root.appendChild(intro);

  const readiness = h("section", { class: "readiness-panel surface" });
  readiness.appendChild(h("h2", null, DATA_LAB_COPY.readinessHeading));
  for (const row of DATA_LAB_COPY.readinessRows) {
    readiness.appendChild(
      createVerifyCard({
        checkId: row.checkId,
        heading: row.label,
        showExpected: false,
        initialStatusText: "Not run yet",
        gloss: ctx.gloss,
      }),
    );
  }
  root.appendChild(readiness);

  const actionsSection = h("section", { class: "datalab-actions", "aria-label": "Actions" });
  const cards = h("div", { class: "action-cards" });
  for (const action of DATA_LAB_ACTIONS) {
    const card = h("article", {
      class: "action-card surface",
      dataset: { actionId: action.id },
    });
    card.appendChild(h("h2", null, action.title));
    card.appendChild(h("p", { class: "action-purpose" }, action.description));
    const badges = h("p", { class: "badge-row" });
    badges.appendChild(h("span", { class: "badge" }, action.plane));
    badges.appendChild(
      h("span", { class: "badge" }, action.mutates ? DATA_LAB_COPY.mutatesLabel : DATA_LAB_COPY.readOnlyLabel),
    );
    badges.appendChild(h("span", { class: "badge" }, action.risk));
    card.appendChild(badges);
    card.appendChild(
      h("p", null, h("a", { href: `/data-lab/actions/${action.id}`, class: "btn btn-primary" }, DATA_LAB_COPY.openAction)),
    );
    cards.appendChild(card);
  }
  actionsSection.appendChild(cards);
  root.appendChild(actionsSection);

  const logsHost = h("div");
  root.appendChild(logsHost);
  renderLogsTable(logsHost);

  const removedBody = h("p", null, DATA_LAB_COPY.removedFoldBody);
  const removed = h(
    "details",
    { class: "fold removed-actions-fold" },
    h("summary", null, DATA_LAB_COPY.removedFoldTitle),
    removedBody,
  );
  root.appendChild(removed);

  const safety = h("section", { class: "safety-footer" });
  const safetyList = h("ul");
  for (const line of DATA_LAB_COPY.safety) {
    safetyList.appendChild(h("li", null, line));
  }
  safety.appendChild(safetyList);
  root.appendChild(safety);

  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/data-lab/actions/prepare-case-a", "/", "Next"));
  // Ensure actions list from API is available for consistency (static catalog is source of truth).
  void fetchDatalabActions().catch(() => []);
  return root;
}

interface PreflightRowRefs {
  row: HTMLElement;
  status: HTMLElement;
  detail: HTMLElement;
}

function createPreflightRows(criteria: Array<{ code: string; label: string }>): {
  host: HTMLElement;
  refs: Map<string, PreflightRowRefs>;
} {
  const host = h("div", { class: "preflight-rows" });
  const refs = new Map<string, PreflightRowRefs>();
  for (const criterion of criteria) {
    const status = h("span", { class: "preflight-status" }, DATA_LAB_COPY.prepare.notRunYet);
    const detail = h("span", { class: "preflight-detail" });
    const row = h(
      "div",
      { class: "preflight-row preflight-pending", dataset: { preflightCode: criterion.code } },
      status,
      " ",
      h("code", { class: "preflight-code" }, criterion.code),
      " ",
      h("span", { class: "preflight-label" }, criterion.label),
      " ",
      detail,
    );
    refs.set(criterion.code, { row, status, detail });
    host.appendChild(row);
  }
  return { host, refs };
}

function applyPreflightResult(
  result: PreflightResult,
  refs: Map<string, PreflightRowRefs>,
  criteria: Array<{ code: string; label: string }>,
): void {
  for (const criterion of criteria) {
    const refsForCode = refs.get(criterion.code);
    const check = result.checks.find((entry: PreflightCheck) => entry.code === criterion.code);
    if (!refsForCode) continue;
    if (!check) {
      refsForCode.row.className = "preflight-row preflight-fail";
      refsForCode.status.textContent = "✗";
      refsForCode.detail.textContent = "";
      continue;
    }
    refsForCode.row.className = `preflight-row ${check.ok ? "preflight-pass" : "preflight-fail"}`;
    refsForCode.status.textContent = check.ok ? "✓" : "✗";
    refsForCode.detail.textContent = check.detail;
  }
}

interface PreflightCopy {
  criteria: Array<{ code: string; label: string }>;
  preflightHeading: string;
}

function renderPreflightPanel(
  actionId: string,
  copy: PreflightCopy,
  onState: (ok: boolean) => void,
): { panel: HTMLElement; rerun: () => Promise<void> } {
  const shared = DATA_LAB_COPY.prepare;
  const panel = h("section", { class: "preflight-panel" });
  panel.appendChild(h("h2", null, shared.step1Heading));
  const { host: rowsHost, refs } = createPreflightRows(copy.criteria);
  const resultHeading = h("h2", { class: "preflight-result-heading", hidden: true }, copy.preflightHeading);
  const outcomeLine = h("p", { class: "preflight-outcome", hidden: true });
  const preflightButton = h("button", { type: "button", class: "btn" }, shared.preflightButton) as HTMLButtonElement;
  const body = h(
    "div",
    { class: "preflight-body" },
    resultHeading,
    outcomeLine,
    rowsHost,
  );
  panel.appendChild(body);
  panel.appendChild(h("div", { class: "preflight-actions" }, preflightButton));

  const runPreflightOnce = async (): Promise<void> => {
    preflightButton.disabled = true;
    preflightButton.textContent = "Preflight";
    onState(false);
    try {
      const result = await runPreflight(actionId);
      resultHeading.removeAttribute("hidden");
      outcomeLine.removeAttribute("hidden");
      if (result.ok) {
        outcomeLine.className = "preflight-outcome preflight-ok";
        outcomeLine.textContent = shared.passedLine;
      } else {
        outcomeLine.className = "preflight-outcome preflight-error";
        outcomeLine.textContent = shared.failedLine;
      }
      applyPreflightResult(result, refs, copy.criteria);
      onState(result.ok === true);
    } catch (error) {
      resultHeading.removeAttribute("hidden");
      outcomeLine.removeAttribute("hidden");
      outcomeLine.className = "preflight-outcome preflight-error";
      outcomeLine.textContent = shared.failedLine;
      const message = error instanceof Error ? error.message : "Preflight failed.";
      for (const ref of refs.values()) {
        ref.row.className = "preflight-row preflight-fail";
        ref.status.textContent = "✗";
        ref.detail.textContent = message;
      }
      onState(false);
    } finally {
      preflightButton.disabled = false;
    }
  };
  preflightButton.addEventListener("click", () => {
    void runPreflightOnce();
  });
  return { panel, rerun: runPreflightOnce };
}

function renderVerificationBlock(result: VerificationResult): HTMLElement {
  return h("div", { class: "result-verification" }, renderVerificationResult(result));
}

function renderDidForYou(lines: string[]): HTMLElement | null {
  if (!lines || lines.length === 0) return null;
  const wrap = h("div", { class: "did-for-you" });
  wrap.appendChild(h("p", null, h("strong", null, DATA_LAB_COPY.prepare.didForYouHeading)));
  const ol = h("ol");
  for (const line of lines) ol.appendChild(h("li", null, line));
  wrap.appendChild(ol);
  return wrap;
}

function renderPrepareResult(
  response: RunResult,
  action: DataLabActionMeta,
  ctx: ViewContext,
): HTMLElement {
  const r = response.result ?? {};
  const wrap = h("section", { class: "action-result surface" });
  if (!response.ok) {
    const copy = DATA_LAB_COPY.prepare;
    wrap.appendChild(h("h2", null, copy.failedHeading));
    wrap.appendChild(h("p", { class: "error-line" }, copy.nothingReadyLine));
    if (response.error) {
      wrap.appendChild(h("p", { class: "error-detail" }, `${response.error.step}: ${response.error.code} — ${response.error.message}`));
    }
    wrap.appendChild(renderVerificationBlock(response.verification));
    return wrap;
  }
  const copy = DATA_LAB_COPY.prepare;
  wrap.appendChild(h("h2", null, copy.successHeading));
  const linkKey = typeof r.linkKey === "string" ? r.linkKey : "";
  const checkoutUrl = typeof r.checkoutUrl === "string" ? r.checkoutUrl : "";
  const resultLines: HTMLElement[] = [];

  const linkLine = h("p", { class: "result-line" }, h("strong", null, copy.linkKeyPrefix), h("code", null, linkKey), " ", copyButton("Link key", linkKey));
  resultLines.push(linkLine);
  resultLines.push(h("p", { class: "result-line" }, h("strong", null, copy.checkoutUrlPrefix), h("code", null, checkoutUrl), " ", copyButton("Checkout URL", checkoutUrl)));
  const amount = typeof r.amount === "string" ? r.amount : "";
  const currency = typeof r.currency === "string" ? r.currency : "";
  resultLines.push(h("p", { class: "result-line" }, h("strong", null, copy.amountPrefix), `${amount} ${currency}`.trim()));
  const rail = typeof r.rail === "string" ? r.rail : "edfali";
  const railDisplay = rail === "edfali" ? "Edfali" : rail;
  resultLines.push(h("p", { class: "result-line" }, h("strong", null, copy.railPrefix), `${rail} (${railDisplay})`));
  resultLines.push(h("p", { class: "result-line" }, h("strong", null, copy.planePrefix), action.plane));
  if (r.scenario && typeof r.scenario === "object") {
    const s = r.scenario as Record<string, unknown>;
    const text = `Scenario: ${String(s.preset ?? "")} active (overallFailureChancePercent ${String(s.overallFailureChancePercent ?? "")}, submit fail weight ${String(s.submitFailWeight ?? "")}, TIMEOUT_HANG_ABOVE_STEP_TTL ${String(s.timeoutHangWeight ?? "")})`;
    resultLines.push(h("p", { class: "result-line scenario-line" }, text));
  }
  if (typeof r.merchantId === "string") {
    resultLines.push(h("p", { class: "result-line" }, h("strong", null, copy.merchantIdPrefix), r.merchantId));
  }
  if (r.workspace && typeof r.workspace === "object") {
    const w = r.workspace as Record<string, unknown>;
    resultLines.push(
      h(
        "p",
        { class: "result-line" },
        `Workspace: ${String(w.wallets ?? 0)} wallet, ${String(w.applications ?? 0)} application, ${String(w.links ?? 0)} payment links, ${String(w.payments ?? 0)} payments`,
      ),
    );
  }
  for (const line of resultLines) wrap.appendChild(line);

  const did = renderDidForYou(response.didForYou);
  if (did) wrap.appendChild(did);
  wrap.appendChild(renderVerificationBlock(response.verification));

  const statusHost = h("div", { class: "result-extra-verification" });
  const checkStatusBtn = h("button", { type: "button", class: "btn" }, copy.checkStatus) as HTMLButtonElement;
  checkStatusBtn.addEventListener("click", async () => {
    checkStatusBtn.disabled = true;
    try {
      const result = await runVerify("datalab-case-a-ready", {});
      statusHost.replaceChildren(renderVerificationBlock(result));
    } catch (error) {
      statusHost.replaceChildren(
        h("p", { class: "error-line" }, error instanceof Error ? error.message : "Check failed."),
      );
    } finally {
      checkStatusBtn.disabled = false;
    }
  });
  wrap.appendChild(
    h(
      "div",
      { class: "result-actions" },
      h("a", { href: "/case-a#prep", class: "btn btn-primary" }, copy.openCaseA),
      " ",
      checkStatusBtn,
    ),
  );
  wrap.appendChild(statusHost);
  void ctx;
  return wrap;
}

function renderResetResult(response: RunResult): HTMLElement {
  const copy = DATA_LAB_COPY.reset;
  const wrap = h("section", { class: "action-result surface" });
  if (!response.ok) {
    wrap.appendChild(h("h2", null, copy.failedHeading));
    if (response.error) {
      wrap.appendChild(
        h("p", { class: "error-line" }, `${response.error.step}: ${response.error.code} — ${response.error.message}`),
      );
    }
    wrap.appendChild(renderVerificationBlock(response.verification));
    return wrap;
  }
  wrap.appendChild(h("h2", null, copy.successHeading));
  const r = response.result ?? {};
  const reset = (r.reset && typeof r.reset === "object" ? r.reset : {}) as Record<string, unknown>;
  wrap.appendChild(
    h(
      "p",
      { class: "result-line" },
      `Reset counts: links ${String(reset.links ?? 0)}, applications ${String(reset.applications ?? 0)}, attempts ${String(reset.attempts ?? 0)}, disputes ${String(reset.disputes ?? 0)}`,
    ),
  );
  const scenario = (r.scenario && typeof r.scenario === "object" ? r.scenario : {}) as Record<string, unknown>;
  wrap.appendChild(
    h(
      "p",
      { class: "result-line" },
      `Edfali scenario: healthy baseline (failure ${String(scenario.overallFailureChancePercent ?? 0)}%, SUBMIT weight ${String(scenario.submitFailWeight ?? 40)}, timeout-hang weight ${String(scenario.timeoutHangWeight ?? 14)})`,
    ),
  );
  const did = renderDidForYou(response.didForYou);
  if (did) wrap.appendChild(did);
  wrap.appendChild(renderVerificationBlock(response.verification));
  return wrap;
}

function renderFindResult(response: RunResult): HTMLElement {
  const copy = DATA_LAB_COPY.find;
  const wrap = h("section", { class: "action-result surface" });
  if (!response.ok) {
    wrap.appendChild(h("h2", null, copy.failedHeading));
    if (response.error?.code === "NO_CONFIDENTIAL_CASE" || response.error?.code === "NO_CONFIDENTIAL_CASE_FOUND") {
      wrap.appendChild(h("p", { class: "result-line" }, copy.noCaseLine));
    } else if (response.error?.code === "MISSING_ACCOUNT" || response.error?.message?.startsWith("Missing")) {
      wrap.appendChild(h("p", { class: "error-line" }, response.error.message));
    } else if (response.error) {
      wrap.appendChild(h("p", { class: "error-line" }, `${response.error.step}: ${response.error.code} — ${response.error.message}`));
    }
    wrap.appendChild(renderVerificationBlock(response.verification));
    return wrap;
  }
  wrap.appendChild(h("h2", null, copy.successHeading));
  const r = response.result ?? {};
  const allowed = Array.isArray(r.allowedRole)
    ? r.allowedRole.filter((x): x is string => typeof x === "string").join(" or ")
    : "";
  const accounts = (r.accounts && typeof r.accounts === "object" ? r.accounts : {}) as Record<string, unknown>;
  const lines = [
    `caseId: ${String(r.caseId ?? "")}`,
    `caseRef: ${String(r.caseRef ?? "")}`,
    `subjectReference: ${String(r.subjectReference ?? "")}`,
    `merchantEmail: ${String(r.merchantEmail ?? "")}`,
    `confidential: ${String(r.confidential === true)}`,
    `allowedRole: ${allowed}`,
    `deniedRole: ${String(r.deniedRole ?? "")}`,
    `accounts: ${String(accounts.operator ?? "")} / ${String(accounts.merchantOwner ?? "")}`,
  ];
  wrap.appendChild(h("pre", { class: "result-code" }, lines.join("\n")));
  const did = renderDidForYou(response.didForYou);
  if (did) wrap.appendChild(did);
  wrap.appendChild(h("p", { class: "redaction-note" }, copy.redactionNote));
  wrap.appendChild(renderVerificationBlock(response.verification));
  return wrap;
}

export function renderDataLabAction(
  ctx: ViewContext,
  action: DataLabActionMeta,
): HTMLElement {
  const root = h("article", { class: "screen datalab-action-page" });
  root.appendChild(banner());
  root.appendChild(h("h1", { tabindex: "-1" }, action.title));

  const copy =
    action.id === "prepare-case-a"
      ? DATA_LAB_COPY.prepare
      : action.id === "reset-case-a"
        ? DATA_LAB_COPY.reset
        : DATA_LAB_COPY.find;

  const badgeRow = h("p", { class: "badge-row" });
  for (const badge of copy.badge) badgeRow.appendChild(h("span", { class: "badge" }, badge));
  root.appendChild(badgeRow);

  root.appendChild(h("p", { class: "lead" }, copy.purpose));

  if (action.id === "prepare-case-a") {
    const prepCopy = DATA_LAB_COPY.prepare;
    root.appendChild(h("h2", null, prepCopy.replacesHeading));
    const ol = h("ol");
    for (const step of prepCopy.replacesSteps) ol.appendChild(h("li", null, step));
    root.appendChild(ol);
  }

  let preflightOk = false;
  const resultHost = h("div", { class: "action-result-host" });
  const runButton = h("button", { type: "button", class: "btn btn-primary", disabled: true }, copy.runButton) as HTMLButtonElement;
  let phraseInput: HTMLInputElement | null = null;

  const updateRunEnabled = () => {
    let phraseOk = true;
    if (phraseInput) {
      phraseOk = phraseInput.value.trim() === action.confirmPhrase;
    }
    runButton.disabled = !(preflightOk && phraseOk);
  };

  const preflight = renderPreflightPanel(action.id, copy, (ok) => {
    preflightOk = ok;
    updateRunEnabled();
  });
  root.appendChild(preflight.panel);

  const runSection = h("section", { class: "run-panel" });
  if (action.id === "prepare-case-a") {
    runSection.appendChild(h("h2", null, DATA_LAB_COPY.prepare.step2Heading));
  }
  if (action.confirmPhrase) {
    const inputId = `confirm-phrase-${action.id}`;
    phraseInput = h("input", {
      type: "text",
      id: inputId,
      autocomplete: "off",
      spellcheck: "false",
    }) as HTMLInputElement;
    phraseInput.addEventListener("input", updateRunEnabled);
    runSection.appendChild(
      h(
        "div",
        { class: "field-block" },
        h("label", { htmlFor: inputId }, "confirmLabel" in copy ? String((copy as any).confirmLabel) : "Confirmation phrase"),
        phraseInput,
        h("p", { class: "field-hint" }, "confirmHint" in copy ? String((copy as any).confirmHint) : ""),
      ),
    );
  }
  runSection.appendChild(h("div", { class: "run-actions" }, runButton));
  const runningLine = h("p", { class: "running-line", hidden: true }, copy.runningLine);
  runSection.appendChild(runningLine);
  runSection.appendChild(resultHost);
  root.appendChild(runSection);

  runButton.addEventListener("click", async () => {
    if (runButton.disabled) return;
    runButton.disabled = true;
    runningLine.removeAttribute("hidden");
    resultHost.replaceChildren();
    try {
      const confirmPhrase = action.confirmPhrase
        ? (phraseInput?.value.trim() ?? "")
        : undefined;
      const response = await runDatalabAction(action.id, confirmPhrase);
      runningLine.setAttribute("hidden", "");
      let block: HTMLElement;
      if (action.id === "prepare-case-a") block = renderPrepareResult(response, action, ctx);
      else if (action.id === "reset-case-a") block = renderResetResult(response);
      else block = renderFindResult(response);
      if (!response.ok) {
        const retry = h(
          "button",
          {
            type: "button",
            class: "btn retry-preflight",
            onClick: () => {
              void preflight.rerun();
            },
          },
          copy.retryPreflight,
        );
        block.appendChild(h("div", { class: "result-actions" }, retry));
      }
      resultHost.replaceChildren(block);
      await refreshLogsOnPage(root);
    } catch (error) {
      runningLine.setAttribute("hidden", "");
      resultHost.replaceChildren(
        h("p", { class: "error-line" }, error instanceof Error ? error.message : "The action failed."),
      );
      const retry = h(
        "button",
        {
          type: "button",
          class: "btn retry-preflight",
          onClick: () => {
            void preflight.rerun();
          },
        },
        copy.retryPreflight,
      );
      resultHost.appendChild(retry);
    } finally {
      updateRunEnabled();
    }
  });

  const logsHost = h("div");
  root.appendChild(logsHost);
  renderLogsTable(logsHost);
  void refreshLogsOnPage(root);

  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/data-lab", "/data-lab", "Next"));
  return root;
}

async function refreshLogsOnPage(root: HTMLElement): Promise<void> {
  const existing = root.querySelector<HTMLElement>(".datalab-logs");
  if (!existing) return;
  const tbody = existing.querySelector("tbody");
  const empty = existing.querySelector<HTMLElement>(".empty-state");
  if (!tbody) return;
  try {
    const logs = await fetchDatalabLogs(25);
    tbody.replaceChildren();
    if (logs.length === 0) {
      empty?.removeAttribute("hidden");
      return;
    }
    empty?.setAttribute("hidden", "");
    for (const log of logs) {
      const time = log.createdAt.replace("T", " ").replace(/\.\d+Z$/, "Z");
      tbody.appendChild(
        h("tr", null, h("td", null, time), h("td", null, log.actionId), h("td", null, log.result), h("td", null, `${log.durationMs} ms`)),
      );
    }
  } catch {
    // ignore log refresh errors
  }
}
