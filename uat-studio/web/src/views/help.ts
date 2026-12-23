import { HELP_CONTENT } from "../../../catalog/l5/index.ts";
import { h, renderScreenNav, type ViewContext } from "../dom.ts";

export function renderHelp(ctx: ViewContext): HTMLElement {
  const root = h("article", { class: "screen help-page" });
  root.appendChild(h("h1", { tabindex: "-1" }, HELP_CONTENT.h1));
  for (const section of HELP_CONTENT.sections) {
    const block = h("section", { class: "help-section" });
    block.appendChild(h("h2", null, section.title));
    const body = h("p", { class: "prose" });
    body.appendChild(ctx.gloss(section.body));
    block.appendChild(body);
    root.appendChild(block);
  }
  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/notes", "/states", "Next"));
  return root;
}
