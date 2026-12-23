import { STATES_CONTENT, VERIFIER_SPECS } from "../../catalog/l5/index.ts";
import type { VerificationResult, VerificationStatus } from "../../catalog/l5/types.ts";
import { runVerify, UatApiError } from "./api.ts";
import { h } from "./dom.ts";
import { t } from "./i18n.ts";

export const LOADING_LINE = "Checking the real server state…";
export const AUTH_REQUIRED_MESSAGE = "Open the UAT Studio page first.";

const SHARED_LABELS: Record<string, string> = {
  linkKey: "Link key",
  attemptId: "Attempt id",
  reference: "Reference",
  caseId: "Case id",
};

const STATUS_ORDER: VerificationStatus[] = ["PASSED", "FAILED", "BLOCKED", "NOT_VERIFIED"];
const STATUS_LABEL_KEY: Record<VerificationStatus, string> = {
  PASSED: "statusPassed",
  FAILED: "statusFailed",
  BLOCKED: "statusBlocked",
  NOT_VERIFIED: "statusNotVerified",
};

export function statusLineFor(status: VerificationStatus): string {
  const index = STATUS_ORDER.indexOf(status);
  return STATES_CONTENT.statusLines[index] ?? "";
}

export function statusLabelFor(status: VerificationStatus): string {
  const key = STATUS_LABEL_KEY[status];
  return key ? t(key) : status;
}

// The verifier returns an ISO-8601 UTC timestamp; normalize it so the card always
// shows a UTC time (Z) even if a caller supplies an equivalent offset timestamp.
export function formatCheckedAtUtc(value: string): string {
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) return value;
  return parsed.toISOString();
}

export function renderVerificationResult(
  result: VerificationResult,
  gloss?: (text: string) => DocumentFragment,
): HTMLElement {
  const root = h("div", {
    class: `verify-result verify-${result.status.toLowerCase()}`,
    dataset: { verifyStatus: result.status },
  });
  void gloss;
  root.appendChild(
    h(
      "div",
      { class: "verify-status-row" },
      h("span", { class: `status-badge status-${result.status.toLowerCase()}` }, statusLabelFor(result.status)),
      h("p", { class: "status-line" }, statusLineFor(result.status)),
    ),
  );
  if (result.reason) {
    const reason = h("p", { class: "reason-line" }, result.reason);
    root.appendChild(reason);
  }
  if (result.fixHint) {
    const fix = h("p", { class: "fix-line" });
    fix.appendChild(h("strong", null, "Fix: "));
    fix.appendChild(h("span", null, result.fixHint));
    root.appendChild(fix);
  }
  const observedList = h("ul", { class: "observed-list" });
  for (const line of result.observed ?? []) {
    observedList.appendChild(h("li", null, line));
  }
  root.appendChild(h("div", { class: "verify-list-block" }, h("h4", null, "Observed"), observedList));

  const expectedList = h("ul", { class: "expected-list" });
  for (const line of result.expected ?? []) {
    expectedList.appendChild(h("li", null, line));
  }
  root.appendChild(h("div", { class: "verify-list-block" }, h("h4", null, "Expected"), expectedList));
  root.appendChild(
    h("p", { class: "checked-at" }, `Checked at ${formatCheckedAtUtc(result.checkedAt)}`),
  );
  return root;
}

export interface VerifyCardOptions {
  checkId: string;
  fieldLabels?: Record<string, string>;
  placeholders?: Record<string, string>;
  initialValues?: Record<string, string>;
  alwaysShowExpected?: boolean;
  showExpected?: boolean;
  heading?: string;
  initialStatusText?: string;
  gloss?: (text: string) => DocumentFragment;
  onResult?: (result: VerificationResult) => void;
}

export function createVerifyCard(options: VerifyCardOptions): HTMLElement {
  const spec = VERIFIER_SPECS[options.checkId];
  const card = h("section", {
    class: "verify-card surface",
    dataset: { verifyCard: "true", checkId: options.checkId },
  });
  if (options.heading) card.appendChild(h("h3", null, options.heading));

  const inputs = new Map<string, HTMLInputElement>();
  const params = spec?.params ?? [];
  if (params.length > 0) {
    const fields = h("div", { class: "verify-fields" });
    for (const name of params) {
      const inputId = `verify-${options.checkId}-${name}`;
      const labelText = options.fieldLabels?.[name] ?? SHARED_LABELS[name] ?? name;
      const input = h("input", {
        type: "text",
        id: inputId,
        autocomplete: "off",
        spellcheck: "false",
        value: options.initialValues?.[name] ?? "",
        ...(options.placeholders?.[name] ? { placeholder: options.placeholders[name] } : {}),
      }) as HTMLInputElement;
      inputs.set(name, input);
      fields.appendChild(
        h(
          "div",
          { class: "verify-field" },
          h("label", { htmlFor: inputId }, labelText),
          input,
        ),
      );
    }
    card.appendChild(fields);
  }

  const resultHost = h("div", { class: "verify-result-host", "aria-live": "polite" });
  if (options.initialStatusText) {
    resultHost.appendChild(h("span", { class: "status-badge status-neutral" }, options.initialStatusText));
  }

  const checkButton = h(
    "button",
    { type: "button", class: "btn verify-check" },
    t("checkNow"),
  ) as HTMLButtonElement;

  card.appendChild(h("div", { class: "verify-actions" }, checkButton));

  const expectedHost = h("div", { class: "verify-expected" });
  if (options.showExpected !== false) {
    expectedHost.appendChild(h("p", { class: "verify-expected-title" }, "Expected"));
    const ul = h("ul", { class: "expected-list" });
    for (const line of spec?.expected ?? []) {
      ul.appendChild(h("li", null, line));
    }
    expectedHost.appendChild(ul);
  }
  card.appendChild(expectedHost);
  card.appendChild(resultHost);

  let running = false;
  checkButton.addEventListener("click", async () => {
    if (running) return;
    running = true;
    checkButton.disabled = true;
    checkButton.textContent = t("checking");
    resultHost.replaceChildren(h("p", { class: "verify-loading" }, LOADING_LINE));
    const paramsObject: Record<string, string> = {};
    for (const name of params) {
      paramsObject[name] = inputs.get(name)?.value ?? "";
    }
    try {
      const result = await runVerify(options.checkId, paramsObject);
      resultHost.replaceChildren(renderVerificationResult(result, options.gloss));
      if (options.onResult) options.onResult(result);
    } catch (error) {
      const message =
        error instanceof UatApiError ? error.message : "The check could not be run. Try again.";
      resultHost.replaceChildren(h("p", { class: "reason-line" }, message));
    } finally {
      running = false;
      checkButton.disabled = false;
      checkButton.textContent = t("checkNow");
    }
  });

  return card;
}
