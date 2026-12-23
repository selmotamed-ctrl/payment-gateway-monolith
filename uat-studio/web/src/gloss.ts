import { GLOSS_TEXT, TERMS } from "../../catalog/l5/index.ts";
import type { Term } from "../../catalog/l5/types.ts";
import { h } from "./dom.ts";
import { t } from "./i18n.ts";

const TERM_BY_NAME = new Map<string, Term>();
for (const term of TERMS) TERM_BY_NAME.set(term.term, term);

export function glossFragment(text: string, seen: Set<string>): DocumentFragment {
  const frag = document.createDocumentFragment();
  for (const node of GLOSS_TEXT(text, seen)) {
    if (node.type === "term" && node.term) {
      const button = h(
        "button",
        {
          type: "button",
          class: node.glossed ? "term term-first" : "term term-chip",
          dataset: {
            term: node.term.term,
            glossed: node.glossed ? "true" : "false",
          },
          title: node.term.short,
        },
        node.glossed ? `${node.text} (${node.term.short})` : node.text,
      );
      frag.appendChild(button);
    } else {
      frag.appendChild(document.createTextNode(node.text));
    }
  }
  return frag;
}

let panelRoot: HTMLElement | null = null;
let panelOrigin: HTMLElement | null = null;

export function closeTermPanel(): void {
  if (panelRoot) {
    panelRoot.remove();
    panelRoot = null;
  }
  const origin = panelOrigin;
  panelOrigin = null;
  if (origin && document.contains(origin)) {
    origin.focus();
  }
}

export function openTermPanel(termEl: HTMLElement): void {
  const name = termEl.dataset.term ?? "";
  const term = TERM_BY_NAME.get(name);
  if (!term) return;
  if (panelRoot) {
    panelRoot.remove();
    panelRoot = null;
  }
  panelOrigin = termEl;
  const closeButton = h(
    "button",
    {
      type: "button",
      class: "btn term-close",
      onClick: (event: Event) => {
        event.preventDefault();
        event.stopPropagation();
        closeTermPanel();
      },
    },
    t("close"),
  );
  const root = h(
    "div",
    {
      class: "term-panel-overlay",
      role: "dialog",
      "aria-modal": "false",
      "aria-label": term.term,
      dataset: { termPanel: "true" },
      onClick: (event: Event) => {
        if (event.target === root) {
          event.preventDefault();
          closeTermPanel();
        }
      },
    },
    h(
      "div",
      { class: "term-panel-card" },
      h("h2", null, term.term),
      h("p", { class: "term-short" }, term.short),
      h("p", { class: "term-full" }, term.full),
      h(
        "details",
        { class: "fold term-dev" },
        h("summary", null, "For developers"),
        h("code", null, term.ref),
      ),
      h("div", { class: "term-panel-actions" }, closeButton),
    ),
  );
  panelRoot = root;
  document.body.appendChild(root);
  closeButton.focus();
}

let termInteractionsInstalled = false;

export function installTermInteractions(): void {
  if (termInteractionsInstalled) return;
  termInteractionsInstalled = true;
  document.addEventListener(
    "click",
    (event: Event) => {
      const target = event.target as Element | null;
      const termEl = target?.closest?.("[data-term]") as HTMLElement | null;
      if (termEl) {
        event.preventDefault();
        event.stopPropagation();
        openTermPanel(termEl);
        return;
      }
      if (panelRoot && !(target && target.closest && target.closest("[data-term-panel]"))) {
        closeTermPanel();
      }
    },
    true,
  );
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Escape" && panelRoot) {
      event.preventDefault();
      closeTermPanel();
    }
  });
}

export { TERM_BY_NAME };
