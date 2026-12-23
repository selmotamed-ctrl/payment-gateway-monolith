import { STATES_CONTENT } from "../../../catalog/l5/index.ts";
import { h, renderScreenNav, type ViewContext } from "../dom.ts";

export function renderStates(ctx: ViewContext): HTMLElement {
  const content = STATES_CONTENT;
  const root = h("article", { class: "screen states-page" });
  root.appendChild(h("h1", { tabindex: "-1" }, content.h1));
  const lead = h("p", { class: "lead" });
  lead.appendChild(ctx.gloss(content.lead));
  root.appendChild(lead);

  root.appendChild(h("h2", null, "The four verification states"));
  const table = h("table", { class: "data-table" });
  table.appendChild(
    h(
      "thead",
      null,
      h("tr", null, h("th", null, "Label (exact)"), h("th", null, "Meaning"), h("th", null, "What to do")),
    ),
  );
  const tbody = h("tbody");
  for (const row of content.states) {
    tbody.appendChild(h("tr", null, h("td", null, row.label), h("td", null, row.meaning), h("td", null, row.advice)));
  }
  table.appendChild(tbody);
  root.appendChild(h("div", { class: "table-wrap" }, table));

  root.appendChild(h("h2", null, "Exact status line rendered for a result"));
  const statusList = h("ul", { class: "status-lines" });
  for (const line of content.statusLines) {
    statusList.appendChild(h("li", null, line));
  }
  root.appendChild(statusList);

  root.appendChild(h("h2", null, "Common blocked and failure wording (exact, with fixes)"));
  const wording = h("ul", { class: "wording-list" });
  for (const row of content.wording) {
    const li = h("li", { class: "wording-item" });
    li.appendChild(h("strong", { class: "wording-text" }, row.text));
    li.appendChild(document.createTextNode(" — "));
    li.appendChild(h("span", { class: "wording-fix" }, row.fix));
    wording.appendChild(li);
  }
  root.appendChild(wording);

  root.appendChild(h("h2", null, "Money-defect stop rule"));
  root.appendChild(h("p", { class: "money-rule" }, content.moneyDefectRule));

  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/help", "/", "Next"));
  return root;
}
