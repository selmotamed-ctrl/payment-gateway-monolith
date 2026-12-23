import type { Facts, Fold, Prediction, ScreenMeta } from "../../catalog/l5/types.ts";
import type { ProgressState } from "./api.ts";
import type { CatalogSummary } from "./api.ts";
import { t } from "./i18n.ts";

export type Child = Node | string | number | null | undefined | false | Child[];

export interface Attrs {
  [key: string]: unknown;
}

export function h(tag: string, attrs: Attrs | null = null, ...children: Child[]): HTMLElement {
  const node = document.createElement(tag);
  if (attrs) {
    for (const [key, raw] of Object.entries(attrs)) {
      if (raw === null || raw === undefined || raw === false) continue;
      if (key === "class" || key === "className") {
        node.className = String(raw);
      } else if (key === "dataset" && typeof raw === "object" && raw !== null) {
        for (const [dk, dv] of Object.entries(raw as Record<string, unknown>)) {
          if (dv !== null && dv !== undefined && dv !== false) {
            (node.dataset as Record<string, string>)[dk] = String(dv);
          }
        }
      } else if (key === "htmlFor") {
        node.setAttribute("for", String(raw));
      } else if (key.startsWith("on") && typeof raw === "function") {
        node.addEventListener(key.slice(2).toLowerCase(), raw as EventListener);
      } else if (raw === true) {
        node.setAttribute(key, "");
      } else {
        node.setAttribute(key, String(raw));
      }
    }
  }
  appendChildren(node, children);
  return node;
}

export function appendChildren(parent: Node, children: Child[]): void {
  for (const child of children) {
    if (child === null || child === undefined || child === false) continue;
    if (Array.isArray(child)) {
      appendChildren(parent, child);
    } else if (child instanceof Node) {
      parent.appendChild(child);
    } else {
      parent.appendChild(document.createTextNode(String(child)));
    }
  }
}

export function clear(node: Node): void {
  while (node.firstChild) node.removeChild(node.firstChild);
}

export interface ViewContext {
  pathname: string;
  hash: string;
  screen: ScreenMeta | null;
  seen: Set<string>;
  progress: ProgressState;
  summary: CatalogSummary;
  gloss: (text: string) => DocumentFragment;
}

const FACT_LABELS: Array<[keyof Facts, string]> = [
  ["where", "Where"],
  ["do", "Do"],
  ["enter", "Enter"],
  ["see", "See"],
  ["meaning", "Meaning"],
  ["ifNot", "If not"],
];

export interface TextRenderOptions {
  renderText?: (parent: Node, text: string) => void;
}

export function defaultRenderText(ctx: ViewContext): (parent: Node, text: string) => void {
  return (parent, text) => parent.appendChild(ctx.gloss(text));
}

export function renderFactsBlock(
  ctx: ViewContext,
  facts: Facts,
  options: TextRenderOptions = {},
): HTMLElement {
  const renderText = options.renderText ?? defaultRenderText(ctx);
  const dl = h("dl", { class: "facts" });
  for (const [key, label] of FACT_LABELS) {
    dl.appendChild(h("dt", null, label));
    const dd = h("dd");
    renderText(dd, facts[key] ?? "");
    dl.appendChild(dd);
  }
  return dl;
}

const FOLD_TITLE_KEYS: Record<string, string> = {
  howItWorks: "foldHowItWorks",
  proof: "foldProof",
};

export function renderFolds(
  ctx: ViewContext,
  folds: Fold[],
  options: TextRenderOptions = {},
): HTMLElement {
  const renderText = options.renderText ?? defaultRenderText(ctx);
  const wrap = h("div", { class: "folds" });
  for (const fold of folds) {
    const titleKey = FOLD_TITLE_KEYS[fold.key];
    const title = titleKey ? t(titleKey) : fold.title;
    const body = h("div", { class: "fold-body", hidden: true });
    let populated = false;
    const details = h(
      "details",
      {
        class: "fold",
        onToggle: (event: Event) => {
          const el = event.currentTarget as HTMLDetailsElement;
          if (el.open) {
            if (!populated) {
              populated = true;
              body.removeAttribute("hidden");
              const p = h("p");
              renderText(p, fold.body);
              body.appendChild(p);
            } else {
              body.removeAttribute("hidden");
            }
          } else if (populated) {
            body.setAttribute("hidden", "");
          }
        },
      },
      h("summary", null, title),
      body,
    );
    wrap.appendChild(details);
  }
  return wrap;
}

export function renderObstacles(
  ctx: ViewContext,
  obstacles: string[],
  options: TextRenderOptions = {},
): HTMLElement | null {
  if (!obstacles || obstacles.length === 0) return null;
  const renderText = options.renderText ?? defaultRenderText(ctx);
  const section = h("section", { class: "obstacles" }, h("h3", null, "Obstacles for this action"));
  const ul = h("ul");
  for (const obstacle of obstacles) {
    const li = h("li");
    renderText(li, obstacle);
    ul.appendChild(li);
  }
  section.appendChild(ul);
  return section;
}

export function renderScreenNav(
  nextPath: string | null,
  backPath: string | null,
  nextLabel = t("next"),
  backLabel = t("back"),
): HTMLElement {
  const nav = h("nav", { class: "screen-nav", "aria-label": "Screen navigation" });
  if (backPath) {
    nav.appendChild(h("a", { href: backPath, class: "btn btn-secondary screen-back" }, backLabel));
  }
  if (nextPath) {
    nav.appendChild(h("a", { href: nextPath, class: "btn btn-primary screen-next", dataset: { nextLink: "true" } }, nextLabel));
  }
  return nav;
}

export function renderPrediction(
  ctx: ViewContext,
  prediction: Prediction,
  heading?: string,
): HTMLElement {
  const root = h("section", {
    class: "prediction surface",
    dataset: { prediction: "true" },
  });
  if (heading) root.appendChild(h("h2", null, heading));
  const q = h("p", { class: "prediction-question" });
  q.appendChild(ctx.gloss(prediction.question));
  root.appendChild(q);

  const fieldset = h("div", { class: "prediction-options" });
  prediction.options.forEach((option, index) => {
    const id = `prediction-opt-${index}`;
    const input = h("input", {
      type: "radio",
      name: "prediction",
      id,
      value: String.fromCharCode(65 + index),
    });
    const label = h("label", { htmlFor: id, class: "prediction-option" },
      input,
      h("span", null, option),
    );
    fieldset.appendChild(label);
  });
  root.appendChild(fieldset);

  const answer = h("div", { class: "prediction-answer", hidden: true });
  const answerP = h("p");
  answerP.appendChild(ctx.gloss(prediction.answer));
  answer.appendChild(answerP);

  const showButton = h(
    "button",
    {
      type: "button",
      class: "btn",
      onClick: () => {
        answer.removeAttribute("hidden");
        showButton.setAttribute("hidden", "");
      },
    },
    t("showAnswer"),
  );
  const note = h("p", { class: "prediction-note" });
  note.appendChild(ctx.gloss(t("predictionLabel")));
  root.appendChild(showButton);
  root.appendChild(answer);
  root.appendChild(note);
  return root;
}
