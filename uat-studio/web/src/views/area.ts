import {
  A13_ACTIONS,
  A13_PAGE,
  A13_PREDICTION,
  AREAS,
  HOME_CONTENT,
} from "../../../catalog/l5/index.ts";
import type { AreaPage } from "../../../catalog/l5/types.ts";
import {
  h,
  renderFactsBlock,
  renderFolds,
  renderObstacles,
  renderPrediction,
  renderScreenNav,
  type ViewContext,
} from "../dom.ts";
import { nextTitleFor } from "./shell.ts";
import { createVerifyCard } from "../verify.ts";
import { appendCopyableText } from "../copy.ts";
import { t } from "../i18n.ts";

// Visible long example identifiers/timestamps printed on A13 (non-secret).
export const A13_COPY_TOKENS = [
  "2026-12-22T07:33:19Z",
  "2026-12-20 12:47Z",
  "DEPLOY_STATE_BACKUP_ENABLED",
  "KYB_DOCUMENTS",
  "RECON_STATEMENTS",
  "REMOTE_MTLS",
];

export function renderAreasIndex(ctx: ViewContext): HTMLElement {
  const root = h("article", { class: "screen areas-index" });
  root.appendChild(h("h1", { tabindex: "-1" }, ctx.screen?.title ?? "All areas — the wall index"));
  const lead = h("p", { class: "lead" });
  lead.appendChild(ctx.gloss(
    "Every area is open from day one. Pick any outline; each page explains its own words and gives one real first action in the running system. Order is reading order only.",
  ));
  root.appendChild(lead);

  for (const group of HOME_CONTENT.wallGroups) {
    const section = h("section", { class: "areas-group" });
    section.appendChild(h("h2", null, group.heading));
    const list = h("ul", { class: "areas-list" });
    for (const id of group.areas) {
      const area = AREAS.find((a) => a.id === id);
      if (!area) continue;
      const li = h("li", { class: "areas-item" });
      li.appendChild(h("a", { href: area.path, class: "area-link" }, `${area.id} — ${area.wallName}`));
      li.appendChild(document.createTextNode(" — "));
      li.appendChild(h("span", { class: "red-tag" }, area.redTag));
      list.appendChild(li);
    }
    section.appendChild(list);
    root.appendChild(section);
  }

  root.appendChild(
    h(
      "p",
      { class: "index-links" },
      h("a", { href: "/" }, t("navHome")),
      " · ",
      h("a", { href: "/case-a" }, t("navCaseA")),
      " · ",
      h("a", { href: "/case-b" }, t("navCaseB")),
    ),
  );

  const nextPath = ctx.screen?.nextPath ?? "/areas/A01";
  root.appendChild(renderScreenNav(nextPath, "/"));
  return root;
}

function renderAreaTemplate(ctx: ViewContext, area: AreaPage): HTMLElement {
  const root = h("article", { class: "screen area-page", dataset: { areaId: area.id } });
  root.appendChild(h("h1", { tabindex: "-1" }, area.title));

  const labels = h("div", { class: "area-metadata" });
  const redLine = h("p", { class: "area-red-tag" }, h("span", { class: "field-label" }, "Red tag"), " ");
  redLine.appendChild(h("span", { class: "red-tag" }, `“${area.redTag}”`));
  labels.appendChild(redLine);
  const missingLine = h("p", null, h("span", { class: "field-label" }, "What is missing"), " ");
  const missingText = h("span");
  missingText.appendChild(ctx.gloss(area.missingPart));
  missingLine.appendChild(missingText);
  labels.appendChild(missingLine);
  const pictureLine = h("p", null, h("span", { class: "field-label" }, "Wall picture"), " ");
  const pictureText = h("span");
  pictureText.appendChild(ctx.gloss(area.wallPicture));
  pictureLine.appendChild(pictureText);
  labels.appendChild(pictureLine);
  root.appendChild(labels);

  root.appendChild(h("h2", null, "What this part does and how it connects"));
  const surface = h("p", { class: "prose" });
  surface.appendChild(ctx.gloss(area.surface));
  root.appendChild(surface);

  root.appendChild(h("h2", null, "Your first action in the running machine"));
  root.appendChild(renderFactsBlock(ctx, area.firstAction.facts));

  for (const checkId of area.verifierIds) {
    root.appendChild(
      createVerifyCard({
        checkId,
        showExpected: true,
        gloss: ctx.gloss,
      }),
    );
  }

  root.appendChild(renderFolds(ctx, area.folds));

  const strain = h("p", { class: "wall-strain" }, h("span", { class: "field-label" }, "Where the wall strains"), " ");
  const strainText = h("span");
  strainText.appendChild(ctx.gloss(area.strain));
  strain.appendChild(strainText);
  root.appendChild(strain);

  const related = h("p", { class: "related-parts" }, h("span", { class: "field-label" }, "Related parts"), " ");
  area.related.forEach((link, index) => {
    if (index > 0) related.appendChild(document.createTextNode(" · "));
    related.appendChild(h("a", { href: link.href }, link.label));
  });
  root.appendChild(related);

  const nextPath = ctx.screen?.nextPath ?? null;
  const nextLabel = nextPath ? `${t("next")}: ${nextTitleFor(nextPath)}` : t("next");
  root.appendChild(renderScreenNav(nextPath, "/areas", nextLabel, t("navAllAreas")));
  return root;
}

function renderA13(ctx: ViewContext): HTMLElement {
  const root = h("article", { class: "screen area-page a13-page", dataset: { areaId: "A13" } });
  const page = A13_PAGE;
  const copyUsed = new Set<string>();
  const renderText = (parent: Node, text: string) =>
    appendCopyableText(parent, ctx.gloss, text, A13_COPY_TOKENS, copyUsed);
  const textOptions = { renderText };

  root.appendChild(h("h1", { tabindex: "-1" }, page.h1));
  const lead = h("p", { class: "lead" });
  renderText(lead, page.lead);
  root.appendChild(lead);

  root.appendChild(h("h2", null, "What you will prove"));
  const surface = h("p", { class: "prose" });
  renderText(surface, page.surface);
  root.appendChild(surface);

  root.appendChild(renderPrediction(ctx, A13_PREDICTION, page.predictionHeading));

  const ready = h("section", { class: "surface" });
  ready.appendChild(h("h2", null, page.getReadyHeading));
  const need = h("p");
  need.appendChild(h("strong", null, "You will need: "));
  need.appendChild(document.createTextNode(page.youWillNeed));
  ready.appendChild(need);
  const byHand = h("p");
  byHand.appendChild(h("strong", null, "By hand (opens first): "));
  byHand.appendChild(document.createTextNode(page.byHandHeading ? "" : ""));
  byHand.appendChild(ctx.gloss(page.byHandHeading));
  ready.appendChild(byHand);
  ready.appendChild(renderFactsBlock(ctx, page.byHandFacts, textOptions));
  const note = h("p", { class: "a13-datalab-note" });
  note.appendChild(h("strong", null, "Data Lab (quick) — not available for this area. "));
  renderText(note, page.dataLabNote);
  ready.appendChild(note);
  const readyWhen = h("p");
  readyWhen.appendChild(h("strong", null, `${t("readyHeading")}: `));
  renderText(readyWhen, page.readyWhen);
  ready.appendChild(readyWhen);
  root.appendChild(ready);

  root.appendChild(h("h2", null, page.walkHeading));
  A13_ACTIONS.forEach((action, index) => {
    const goalIndex = index === 0 ? 0 : index === 2 ? 1 : index === 4 ? 2 : -1;
    if (goalIndex >= 0 && page.goalHeadings[goalIndex]) {
      root.appendChild(h("h3", { class: "goal-heading" }, page.goalHeadings[goalIndex]));
    }
    const block = h("section", { class: "action-block a13-action", dataset: { a13Action: action.id } });
    block.appendChild(h("h4", null, action.title));
    if (action.plate) {
      block.appendChild(h("p", { class: "plate-line" }, "Plate: ", h("strong", null, action.plate)));
    }
    block.appendChild(renderFactsBlock(ctx, action.facts, textOptions));
    const obstacles = renderObstacles(ctx, action.obstacles, textOptions);
    if (obstacles) block.appendChild(obstacles);
    block.appendChild(renderFolds(ctx, action.folds, textOptions));
    for (const checkId of action.verifierIds) {
      block.appendChild(
        createVerifyCard({
          checkId,
          showExpected: true,
          gloss: ctx.gloss,
        }),
      );
    }
    root.appendChild(block);
  });

  const proved = h("section", { class: "a13-proved" });
  proved.appendChild(h("h2", null, page.provedHeading));
  proved.appendChild(h("h3", null, "You proved:"));
  const ul = h("ul");
  for (const item of page.provedBullets) {
    const li = h("li");
    renderText(li, item);
    ul.appendChild(li);
  }
  proved.appendChild(ul);
  const failure = h("p");
  failure.appendChild(h("strong", null, "A real failure to report immediately: "));
  const failureText = h("span");
  renderText(failureText, page.realFailure);
  failure.appendChild(failureText);
  proved.appendChild(failure);
  const end = h("p", { class: "a13-end" });
  end.appendChild(document.createTextNode("End of A13. "));
  end.appendChild(h("a", { href: "/" }, t("notFoundBack")));
  end.appendChild(document.createTextNode(" · "));
  end.appendChild(h("a", { href: "/areas" }, t("navAllAreas")));
  proved.appendChild(end);
  root.appendChild(proved);

  const nextPath = ctx.screen?.nextPath ?? "/areas/A14";
  root.appendChild(renderScreenNav(nextPath, "/areas", `${t("next")}: ${nextTitleFor(nextPath)}`, t("navAllAreas")));
  return root;
}

export function renderArea(ctx: ViewContext, area: AreaPage): HTMLElement {
  if (area.id === "A13") return renderA13(ctx);
  return renderAreaTemplate(ctx, area);
}
