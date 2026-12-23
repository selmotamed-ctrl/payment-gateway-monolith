import {
  AREAS,
  HOME_CONTENT,
  HOME_WALL_CARDS,
} from "../../../catalog/l5/index.ts";
import { h, renderFolds, renderScreenNav, type ViewContext } from "../dom.ts";
import { t } from "../i18n.ts";
import { appendCopyableText } from "../copy.ts";

// Visible long example table/identifier names on Home that are safe to copy.
export const HOME_COPY_TOKENS = [
  "payment_links",
  "payment_attempts",
  "gateway_wire_logs",
  "attempt_step_logs",
  "journal_entries",
  "journal_lines",
  "SERVER_PDF_NOT_CONFIGURED",
];

function glossedParagraph(ctx: ViewContext, text: string, cls = "prose"): HTMLElement {
  const p = h("p", { class: cls });
  p.appendChild(ctx.gloss(text));
  return p;
}

export function renderHome(ctx: ViewContext): HTMLElement {
  const root = h("article", { class: "screen home-screen" });
  const home = HOME_CONTENT;
  const copyUsed = new Set<string>();
  const renderText = (parent: Node, text: string) =>
    appendCopyableText(parent, ctx.gloss, text, HOME_COPY_TOKENS, copyUsed);

  const hero = h("section", { class: "hero" });
  hero.appendChild(h("p", { class: "eyebrow" }, home.eyebrow));
  hero.appendChild(h("h1", { tabindex: "-1" }, home.h1));
  const lead = h("p", { class: "lead" });
  // Keep the authored lead sentence contiguous while its term stays clickable.
  ctx.seen.add("Payment gateway");
  lead.appendChild(ctx.gloss(home.lead));
  hero.appendChild(lead);
  hero.appendChild(
    h(
      "div",
      { class: "hero-actions" },
      h("a", { class: "btn btn-primary hero-primary", href: "/case-a" }, home.primaryCta),
      h("a", { class: "btn btn-secondary", href: "/case-b" }, home.secondaryCtas[0] ?? ""),
      h("a", { class: "btn btn-secondary", href: "/areas/A13" }, home.secondaryCtas[1] ?? ""),
    ),
  );
  const legend = h("ul", { class: "legend" });
  for (const line of home.legend) {
    const li = h("li");
    li.appendChild(ctx.gloss(line));
    legend.appendChild(li);
  }
  hero.appendChild(legend);
  root.appendChild(hero);

  // Section 1
  const s1 = h("section", { class: "home-section" });
  s1.appendChild(h("h2", null, home.sectionHeadings[0] ?? ""));
  for (const para of home.everydayPayment) {
    s1.appendChild(glossedParagraph(ctx, para, "story-paragraph"));
  }
  const miniRail = h(
    "div",
    { class: "mini-rail" },
    h("span", { class: "rail-label" }, "Shop"),
    h("span", { class: "rail-sep" }, "·"),
    h("span", { class: "rail-label" }, "Payment Gateway"),
    h("span", { class: "rail-sep" }, "·"),
    h("span", { class: "rail-label" }, "Bank"),
    h("span", { class: "rail-diagram" }, "Shop → Payment Gateway → Bank"),
  );
  s1.appendChild(miniRail);
  s1.appendChild(
    renderFolds(
      ctx,
      [
        { key: "howItWorks", title: t("foldHowItWorks"), body: home.howItWorks },
        { key: "proof", title: t("foldProof"), body: home.proof },
      ],
      { renderText },
    ),
  );
  root.appendChild(s1);

  // Section 2
  const s2 = h("section", { class: "home-section" });
  s2.appendChild(h("h2", null, home.sectionHeadings[1] ?? ""));
  const table = h("table", { class: "data-table" });
  table.appendChild(
    h(
      "thead",
      null,
      h(
        "tr",
        null,
        h("th", null, "Who"),
        h("th", null, "Window"),
        h("th", null, "What they see / how they sign in"),
      ),
    ),
  );
  const tbody = h("tbody");
  for (const row of home.whoStandsWhere) {
    const tr = h("tr");
    for (const value of [row.who, row.window, row.sees]) {
      const td = h("td");
      td.appendChild(ctx.gloss(value));
      tr.appendChild(td);
    }
    tbody.appendChild(tr);
  }
  table.appendChild(tbody);
  s2.appendChild(h("div", { class: "table-wrap" }, table));
  s2.appendChild(glossedParagraph(ctx, home.whoStandsWhereNote, "prose note"));
  root.appendChild(s2);

  // Section 3
  const s3 = h("section", { class: "home-section" });
  s3.appendChild(h("h2", null, home.sectionHeadings[2] ?? ""));
  const promises = h("ol", { class: "promise-list" });
  for (const promise of home.promises) {
    const li = h("li", { class: "promise" });
    const heading = h("h3", { class: "promise-heading" });
    heading.appendChild(ctx.gloss(promise.heading));
    li.appendChild(heading);
    const pains = h("p", { class: "promise-pains" }, h("strong", null, "Pain: "));
    promise.pain.forEach((pain, index) => {
      if (index > 0) pains.appendChild(document.createTextNode(", "));
      pains.appendChild(h("span", { class: "pain-tag" }, pain));
    });
    li.appendChild(pains);
    const parts = h("p", { class: "promise-parts" }, h("strong", null, "Parts: "));
    parts.appendChild(ctx.gloss(promise.parts));
    li.appendChild(parts);
    const links = h("p", { class: "promise-links" });
    promise.links.forEach((link, index) => {
      if (index > 0) links.appendChild(document.createTextNode(" · "));
      links.appendChild(h("a", { href: link.href, class: "promise-link" }, link.label));
    });
    li.appendChild(links);
    promises.appendChild(li);
  }
  s3.appendChild(promises);
  root.appendChild(s3);

  // Section 4
  const s4 = h("section", { class: "home-section" });
  s4.appendChild(h("h2", null, home.sectionHeadings[3] ?? ""));
  const wallIntro = h("p", { class: "prose" });
  wallIntro.appendChild(ctx.gloss(home.wallIntro));
  s4.appendChild(wallIntro);
  for (const group of home.wallGroups) {
    const band = h("div", { class: "wall-group" });
    band.appendChild(h("h3", { class: "wall-group-heading" }, group.heading));
    const cards = h("div", { class: "wall-cards" });
    for (const areaId of group.areas) {
      const card = HOME_WALL_CARDS[areaId];
      const area = AREAS.find((a) => a.id === areaId);
      if (!card || !area) continue;
      const visited = ctx.progress.visited.includes(`area-${areaId}`);
      const state = visited ? "solid" : "outline";
      const article = h("article", {
        class: `wall-card wall-card-${state}`,
        dataset: { wallArea: areaId, cardState: state },
      });
      article.appendChild(h("span", { class: "red-tag" }, card.redTag));
      article.appendChild(
        h(
          "h4",
          { class: "wall-card-title" },
          h("a", { href: `/areas/${areaId}` }, `${areaId} — ${card.name}`),
        ),
      );
      const description = h("p", { class: "wall-card-desc" });
      description.appendChild(ctx.gloss(card.description));
      article.appendChild(description);
      cards.appendChild(article);
    }
    band.appendChild(cards);
    s4.appendChild(band);
  }
  s4.appendChild(h("p", { class: "wall-all-link" }, h("a", { href: "/areas" }, "All areas in one list")));
  root.appendChild(s4);

  // Section 5
  const s5 = h("section", { class: "home-section" });
  s5.appendChild(h("h2", null, home.sectionHeadings[4] ?? ""));
  for (const entry of home.startSection) {
    const block = h("div", { class: "start-entry" });
    block.appendChild(h("a", { href: entry.href, class: "start-link" }, entry.label));
    const body = h("p", { class: "prose" });
    body.appendChild(ctx.gloss(entry.body));
    block.appendChild(body);
    s5.appendChild(block);
  }
  root.appendChild(s5);

  // Section 6
  const s6 = h("section", { class: "home-section limits-section" });
  s6.appendChild(h("h2", null, home.sectionHeadings[5] ?? ""));
  const limits = h("ul", { class: "limits-list" });
  for (const limit of home.limits) {
    const li = h("li");
    renderText(li, limit);
    limits.appendChild(li);
  }
  s6.appendChild(limits);
  root.appendChild(s6);

  const nextPath = ctx.screen?.nextPath ?? null;
  root.appendChild(renderScreenNav(nextPath, null, "Next"));
  return root;
}
