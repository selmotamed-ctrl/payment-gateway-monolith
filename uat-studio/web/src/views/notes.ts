import { NOTES_CONTENT } from "../../../catalog/l5/index.ts";
import { h, renderScreenNav, type ViewContext } from "../dom.ts";

export function renderNotes(ctx: ViewContext): HTMLElement {
  const root = h("article", { class: "screen notes-page" });
  root.appendChild(h("h1", { tabindex: "-1" }, NOTES_CONTENT.h1));
  root.appendChild(h("p", { class: "prose notes-purpose" }, NOTES_CONTENT.purpose));
  for (const section of NOTES_CONTENT.sections) {
    const block = h("section", { class: "notes-section" });
    block.appendChild(h("h2", null, section.title));
    if (section.lines.length === 1) {
      const p = h("p", { class: "prose" });
      p.appendChild(ctx.gloss(section.lines[0] ?? ""));
      block.appendChild(p);
    } else {
      const ul = h("ul");
      for (const line of section.lines) {
        const li = h("li");
        li.appendChild(ctx.gloss(line));
        ul.appendChild(li);
      }
      block.appendChild(ul);
    }
    root.appendChild(block);
  }
  root.appendChild(
    h(
      "p",
      { class: "notes-links" },
      h("a", { href: "/" }, "Back to Home"),
      " · ",
      h("a", { href: "/help" }, "Open Help"),
      " · ",
      h("a", { href: "/states" }, "Open If something goes wrong"),
    ),
  );
  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/", "/help", "Next"));
  return root;
}
