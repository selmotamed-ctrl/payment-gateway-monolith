import { stepTitle } from "../lesson.ts";
// Live Coverage Matrix: 12 searchable tabs over every mapped surface item.
import {
  COVERAGE_ITEMS_BY_CATEGORY,
  COVERAGE_TABS,
  coverageSummary,
} from "../../../../catalog/coverage.ts";
import { STEP_BY_ID } from "../../../../catalog/path.ts";
import type { CoverageCategory } from "../../../../catalog/types.ts";
import { h } from "../dom.ts";
import { t } from "../i18n.ts";
import type { ViewContext } from "../context.ts";

const coverageState = {
  tab: "pages-routes" as CoverageCategory,
  query: "",
};

function itemList(category: CoverageCategory, query: string): HTMLElement {
  const q = query.trim().toLowerCase();
  const items = COVERAGE_ITEMS_BY_CATEGORY[category].filter((item) => {
    if (!q) return true;
    const haystack = [item.label, item.detail ?? "", item.id, item.portal ?? "", item.sourceRef ?? "", ...(item.tags ?? [])]
      .join(" ")
      .toLowerCase();
    return haystack.includes(q);
  });
  if (items.length === 0) {
    return h("p", { class: "v3-empty" }, t("coverageEmpty"));
  }
  const list = h("div", { class: "v3-coverage-list" });
  for (const item of items) {
    const card = h("article", { class: "v3-coverage-item", "data-coverage-id": item.id });
    card.appendChild(
      h(
        "div",
        { class: "v3-coverage-head" },
        h("strong", null, item.label),
        item.portal ? h("span", { class: "v3-chip" }, item.portal) : null,
        ...(item.tags ?? []).map((tag) => h("span", { class: "v3-tag" }, tag)),
      ),
    );
    if (item.detail) card.appendChild(h("p", { class: "v3-muted v3-small" }, item.detail));
    if (item.sourceRef) card.appendChild(h("code", { class: "v3-source-ref" }, item.sourceRef));
    const steps = h("div", { class: "v3-coverage-steps" });
    steps.appendChild(h("span", { class: "v3-muted v3-small" }, `${t("mappedTo")}:`));
    for (const stepId of item.stepIds) {
      const step = STEP_BY_ID.get(stepId);
      steps.appendChild(
        h(
          "a",
          { class: "v3-step-pill", href: step?.path ?? `/`, title: step ? stepTitle(step) : stepId },
          stepId,
        ),
      );
    }
    card.appendChild(steps);
    list.appendChild(card);
  }
  return list;
}

export function renderCoverage(ctx: ViewContext, initialTab: string | null, initialQuery: string | null): HTMLElement {
  if (initialTab && COVERAGE_TABS.some((tab) => tab.id === initialTab)) {
    coverageState.tab = initialTab as CoverageCategory;
  }
  if (initialQuery !== null) coverageState.query = initialQuery;

  const summary = coverageSummary();
  const root = h("div", { class: "v3-view v3-coverage" });
  root.appendChild(
    h(
      "div",
      { class: "v3-page-head" },
      h("div", null, h("h1", null, t("coverageTitle")), h("p", { class: "v3-muted" }, t("coverageMapped").replace("{mapped}", String(summary.mapped)).replace("{total}", String(summary.total)))),
      h(
        "div",
        { class: "v3-summary-chips" },
        h("span", { class: "v3-chip" }, `${summary.mapped} / ${summary.total} mapped`),
        h("span", { class: "v3-chip" }, `${summary.unmapped} unmapped`),
      ),
    ),
  );

  const search = h("input", {
    type: "search",
    class: "v3-input v3-search-input",
    placeholder: t("coverageSearch"),
    value: coverageState.query,
    "data-uat-v3-coverage-search": "true",
  }) as HTMLInputElement;

  const tabs = h("div", { class: "v3-tabs", role: "tablist", "aria-label": "Coverage categories" });
  const content = h("div", { class: "v3-tab-content", "data-uat-v3-coverage-content": "true" });

  const setTab = (tabId: CoverageCategory) => {
    coverageState.tab = tabId;
    for (const button of Array.from(tabs.querySelectorAll("button[data-tab]"))) {
      const active = (button as HTMLElement).dataset.tab === tabId;
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-selected", active ? "true" : "false");
    }
    const tab = COVERAGE_TABS.find((entry) => entry.id === tabId);
    content.replaceChildren(
      h(
        "div",
        { class: "v3-tab-intro" },
        h("h2", null, `${tab?.label ?? tabId} · ${COVERAGE_ITEMS_BY_CATEGORY[tabId].length} items`),
        tab?.description ? h("p", { class: "v3-muted" }, tab.description) : null,
      ),
      itemList(tabId, coverageState.query),
    );
  };

  for (const tab of COVERAGE_TABS) {
    const count = COVERAGE_ITEMS_BY_CATEGORY[tab.id].length;
    tabs.appendChild(
      h(
        "button",
        {
          type: "button",
          role: "tab",
          class: coverageState.tab === tab.id ? "v3-tab is-active" : "v3-tab",
          "aria-selected": coverageState.tab === tab.id ? "true" : "false",
          dataset: { tab: tab.id },
          onClick: () => setTab(tab.id),
        },
        h("span", null, tab.shortLabel),
        h("span", { class: "v3-tab-count" }, String(count)),
      ),
    );
  }

  search.addEventListener("input", () => {
    coverageState.query = search.value;
    const tab = COVERAGE_TABS.find((entry) => entry.id === coverageState.tab);
    content.replaceChildren(
      h(
        "div",
        { class: "v3-tab-intro" },
        h("h2", null, `${tab?.label ?? coverageState.tab} · ${COVERAGE_ITEMS_BY_CATEGORY[coverageState.tab].length} items`),
        tab?.description ? h("p", { class: "v3-muted" }, tab.description) : null,
      ),
      itemList(coverageState.tab, coverageState.query),
    );
  });

  root.appendChild(h("div", { class: "v3-card v3-coverage-toolbar" }, search));
  root.appendChild(tabs);
  root.appendChild(content);
  setTab(coverageState.tab);
  return root;
}
