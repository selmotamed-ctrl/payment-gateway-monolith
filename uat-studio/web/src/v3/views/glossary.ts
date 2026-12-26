// Glossary & Environment: searchable terms, setup recipes, run reset and live diagnostics.
import { stepTitle } from "../lesson.ts";
import { STEP_BY_ID } from "../../../../catalog/path.ts";
import { RECIPES } from "../../../../catalog/recipes.ts";
import { TERMS } from "../../../../catalog/terms.ts";
import { resetRun } from "../api.ts";
import { h } from "../dom.ts";
import { t } from "../i18n.ts";
import type { ViewContext } from "../context.ts";

const glossaryState = {
  query: "",
  confirmReset: false,
};

function renderTerms(highlightId: string | null): HTMLElement {
  const list = h("div", { class: "v3-term-list", "data-uat-v3-terms": "true" });
  const paint = () => {
    list.replaceChildren();
    const q = glossaryState.query.trim().toLowerCase();
    const terms = TERMS.filter((term) => {
      if (!q) return true;
      return `${term.term} ${(term.aliases ?? []).join(" ")} ${term.short} ${term.full} ${term.category}`
        .toLowerCase()
        .includes(q);
    });
    if (terms.length === 0) {
      list.appendChild(h("p", { class: "v3-empty" }, t("noTerms")));
      return;
    }
    for (const term of terms) {
      const step = term.introducedIn ? STEP_BY_ID.get(term.introducedIn) : null;
      const card = h(
        "article",
        {
          class: term.id === highlightId ? "v3-term-card is-highlighted" : "v3-term-card",
          id: `term-${term.id}`,
        },
        h(
          "div",
          { class: "v3-term-head" },
          h("h3", null, term.term),
          h("span", { class: "v3-chip" }, term.category),
        ),
        term.aliases && term.aliases.length > 0
          ? h("p", { class: "v3-muted v3-small" }, `${t("aliasesLabel")}: ${term.aliases.join(", ")}`)
          : null,
        h("p", null, h("strong", null, term.short)),
        h("p", { class: "v3-small" }, term.full),
        step
          ? h(
              "p",
              { class: "v3-small v3-muted" },
              `${t("introducedInLabel")}: `,
              h("a", { href: step.path }, `${step.id} — ${stepTitle(step)}`),
            )
          : null,
      );
      list.appendChild(card);
    }
    if (highlightId) {
      const target = list.querySelector(`#term-${CSS.escape(highlightId)}`);
      target?.scrollIntoView({ block: "center" });
    }
  };
  const search = h("input", {
    type: "search",
    class: "v3-input v3-search-input",
    placeholder: t("glossarySearch"),
    value: glossaryState.query,
    "data-uat-v3-term-search": "true",
  }) as HTMLInputElement;
  search.addEventListener("input", () => {
    glossaryState.query = search.value;
    paint();
  });
  paint();
  return h("div", null, search, list);
}

function renderRecipes(): HTMLElement {
  const grid = h("div", { class: "v3-recipe-grid", "data-uat-v3-recipes": "true" });
  for (const recipe of RECIPES) {
    const card = h("article", { class: "v3-card v3-recipe-card" });
    card.appendChild(
      h(
        "div",
        { class: "v3-recipe-head" },
        h("h3", null, recipe.title),
        h("span", { class: "v3-chip v3-mono" }, recipe.id),
      ),
    );
    card.appendChild(h("p", { class: "v3-small" }, h("strong", null, "Purpose: "), recipe.purpose));
    card.appendChild(h("p", { class: "v3-small v3-muted" }, h("strong", null, "When: "), recipe.whenToUse));
    const steps = h("ol", { class: "v3-numbered v3-small" });
    for (const line of recipe.steps) steps.appendChild(h("li", null, line));
    card.appendChild(steps);
    if (recipe.notes.length > 0) {
      const notes = h("ul", { class: "v3-list v3-small v3-muted" });
      for (const note of recipe.notes) notes.appendChild(h("li", null, note));
      card.appendChild(notes);
    }
    const related = h("div", { class: "v3-coverage-steps" });
    related.appendChild(h("span", { class: "v3-small v3-muted" }, `${t("relatedSteps")}:`));
    for (const stepId of recipe.relatedStepIds) {
      const step = STEP_BY_ID.get(stepId);
      related.appendChild(h("a", { class: "v3-step-pill", href: step?.path ?? "/" }, stepId));
    }
    card.appendChild(related);
    grid.appendChild(card);
  }
  return grid;
}

function renderRunReset(ctx: ViewContext): HTMLElement {
  const activeRun = ctx.state.runs.find((run) => run.id === ctx.state.activeRunId);
  const card = h("section", { class: "v3-card", "data-uat-v3-reset": "true" });
  card.appendChild(h("h2", null, t("runPanel")));
  card.appendChild(h("p", { class: "v3-muted" }, t("resetNote")));
  if (activeRun) {
    card.appendChild(
      h(
        "p",
        null,
        h("strong", null, activeRun.name),
        " · ",
        h("span", { class: `v3-mode-chip mode-${activeRun.mode.toLowerCase().replace(/[^a-z]/g, "")}` }, activeRun.mode),
        " · ",
        h("span", { class: "v3-muted" }, `${ctx.state.stepStates.filter((row) => row.status === "passed").length} passed`),
      ),
    );
  }
  if (!glossaryState.confirmReset) {
    card.appendChild(
      h(
        "button",
        {
          type: "button",
          class: "v3-btn v3-btn-danger-ghost",
          "data-uat-v3-reset-start": "true",
          onClick: () => {
            glossaryState.confirmReset = true;
            ctx.rerender();
          },
        },
        t("resetRun"),
      ),
    );
  } else {
    card.appendChild(
      h(
        "div",
        { class: "v3-callout tone-warning" },
        h("strong", null, `${t("confirmResetTitle")}: `),
        t("resetRunConfirm"),
      ),
    );
    card.appendChild(
      h(
        "div",
        { class: "v3-action-row" },
        h(
          "button",
          {
            type: "button",
            class: "v3-btn v3-btn-primary",
            "data-uat-v3-reset-confirm": "true",
            onClick: async () => {
              await resetRun(ctx.state.activeRunId);
              glossaryState.confirmReset = false;
              await ctx.refreshState();
              ctx.toast(t("resetDone"));
              ctx.rerender();
            },
          },
          t("confirmResetButton"),
        ),
        h(
          "button",
          {
            type: "button",
            class: "v3-btn",
            onClick: () => {
              glossaryState.confirmReset = false;
              ctx.rerender();
            },
          },
          t("cancel"),
        ),
      ),
    );
  }
  return card;
}

function renderEnvironment(ctx: ViewContext): HTMLElement {
  const card = h("section", { class: "v3-card", "data-uat-v3-environment": "true" });
  card.appendChild(
    h(
      "div",
      { class: "v3-section-head" },
      h("h2", null, t("envTitle")),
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
  );
  const env = ctx.env;
  if (!env) {
    card.appendChild(h("p", { class: "v3-muted" }, t("loading")));
    return card;
  }
  if (env.probes.length === 0) {
    card.appendChild(h("p", { class: "v3-muted" }, t("noProbes")));
  } else {
    const table = h("table", { class: "v3-table" });
    table.appendChild(
      h(
        "thead",
        null,
        h(
          "tr",
          null,
          h("th", { scope: "col" }, "Probe"),
          h("th", { scope: "col" }, "Status"),
          h("th", { scope: "col" }, "URL"),
          h("th", { scope: "col" }, "Detail"),
        ),
      ),
    );
    const tbody = h("tbody");
    for (const probe of env.probes) {
      tbody.appendChild(
        h(
          "tr",
          null,
          h("td", null, probe.label),
          h(
            "td",
            null,
            h("span", { class: `v3-status-chip status-${probe.ok ? "passed" : "failed"}` }, probe.ok ? t("probeOk") : t("probeFail")),
          ),
          h("td", null, h("code", { class: "v3-small" }, probe.url)),
          h(
            "td",
            null,
            `${probe.detail}${probe.status !== null && !probe.detail.includes(`HTTP ${probe.status}`) ? ` · HTTP ${probe.status}` : ""}`,
          ),
        ),
      );
    }
    table.appendChild(tbody);
    card.appendChild(h("div", { class: "v3-table-scroll" }, table));
  }

  card.appendChild(h("h3", null, t("environmentFlags")));
  const flags = h("dl", { class: "v3-facts" });
  for (const [key, value] of Object.entries(env.environment)) {
    flags.appendChild(h("dt", null, key));
    flags.appendChild(h("dd", null, String(value)));
  }
  card.appendChild(flags);

  card.appendChild(h("h3", null, t("portalLinks")));
  const links = h("div", { class: "v3-term-chips" });
  for (const [name, url] of Object.entries(env.links)) {
    links.appendChild(h("a", { class: "v3-btn v3-btn-small", href: url, target: "_blank", rel: "noreferrer" }, `${name}: ${url}`));
  }
  card.appendChild(links);
  return card;
}

export function renderGlossary(ctx: ViewContext, highlightTerm: string | null): HTMLElement {
  const root = h("div", { class: "v3-view v3-glossary" });
  root.appendChild(
    h(
      "div",
      { class: "v3-page-head" },
      h("div", null, h("h1", null, t("glossaryTitle")), h("p", { class: "v3-muted" }, "Every new word is explained the first time it appears in the path, and collected here.")),
      h("span", { class: "v3-chip" }, t("termsCount").replace("{count}", String(TERMS.length))),
    ),
  );
  root.appendChild(h("section", { class: "v3-card" }, h("h2", null, t("navGlossary")), renderTerms(highlightTerm)));

  root.appendChild(
    h(
      "section",
      { class: "v3-section" },
      h("h2", null, t("recipesTitle")),
      renderRecipes(),
    ),
  );
  root.appendChild(renderRunReset(ctx));
  root.appendChild(renderEnvironment(ctx));
  return root;
}
