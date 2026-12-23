import { AREAS, CHROME_EN, STEPS_METADATA } from "../../../catalog/l5/index.ts";
import type { ScreenMeta } from "../../../catalog/l5/types.ts";
import type { CatalogSummary, ProgressState } from "../api.ts";
import { h } from "../dom.ts";
import { getLocale, setLocale, t } from "../i18n.ts";
import { FOOTER_LINKS, jumpLinks, NAV_LINKS } from "../nav.ts";

export interface ShellOptions {
  screen: ScreenMeta | null;
  pathname: string;
  progress: ProgressState;
  summary: CatalogSummary;
}

export interface ShellParts {
  skip: HTMLElement;
  header: HTMLElement;
  wallBand: HTMLElement;
  main: HTMLElement;
  footer: HTMLElement;
  backToTop: HTMLButtonElement;
}

export function progressText(progress: ProgressState, summary: CatalogSummary): string {
  const visitedCount = new Set(progress.visited).size;
  const total = summary.screens;
  return t("progressVisited").replace("{visited}", String(visitedCount)).replace("{total}", String(total));
}

export function renderShell(options: ShellOptions): ShellParts {
  const { screen, pathname, progress, summary } = options;
  const caption = screen ? screen.wallCaption : t("notFoundHeading");

  const skip = h("a", { class: "skip-link", href: "#content" }, t("skip"));

  const brand = h("a", { class: "brand", href: "/" }, t("brand"));
  const here = h("span", { class: "topbar-here" }, `${t("youAreHere")} ${caption}`);
  const nav = h("nav", { class: "topnav", "aria-label": "Primary" });
  for (const [key, href] of NAV_LINKS) {
    const cls = pathname === href ? "nav-link active" : "nav-link";
    nav.appendChild(h("a", { class: cls, href }, t(key)));
  }

  const jumpList = h("ul", { class: "jump-list" });
  const jumpItems = jumpLinks();
  let jumpSummary: HTMLElement | null = null;
  const jumpMenu = h(
    "details",
    {
      class: "jump-menu",
      dataset: { jumpMenu: "true" },
      onKeydown: (event: Event) => {
        const key = (event as KeyboardEvent).key;
        if (key === "Escape" && (jumpMenu as HTMLDetailsElement).open) {
          event.preventDefault();
          (jumpMenu as HTMLDetailsElement).open = false;
          if (jumpSummary) jumpSummary.focus();
        }
      },
    },
    h("summary", null, t("jumpToScreen")),
    jumpList,
  );
  jumpSummary = jumpMenu.querySelector("summary");
  for (const item of jumpItems) {
    jumpList.appendChild(
      h(
        "li",
        null,
        h(
          "a",
          {
            href: item.href,
            onClick: () => {
              (jumpMenu as HTMLDetailsElement).open = false;
            },
          },
          item.label,
        ),
      ),
    );
  }

  const localeButton = h(
    "button",
    {
      type: "button",
      class: "btn locale-toggle",
      dataset: { uatLocaleToggle: "true" },
      onClick: () => {
        setLocale(getLocale() === "ar" ? "en" : "ar");
      },
    },
    t("languageSwitch"),
  );

  const topRow = h(
    "div",
    { class: "topbar-row" },
    brand,
    here,
    nav,
    jumpMenu,
    localeButton,
  );

  const wallLinks = h("div", { class: "wall-links", id: "wall-links" });
  for (const area of AREAS) {
    const visited = progress.visited.includes(`area-${area.id}`);
    const current = pathname === `/areas/${area.id}`;
    const link = h(
      "a",
      {
        href: `/areas/${area.id}`,
        class: visited ? "wall-link is-visited" : "wall-link is-outline",
        title: area.wallName,
        "aria-label": area.wallName,
        dataset: { wallLink: area.id, wallState: visited ? "solid" : "outline" },
        ...(current ? { "aria-current": "page" } : {}),
      },
      area.id,
    );
    wallLinks.appendChild(link);
  }

  const setAreasOpen = (open: boolean): void => {
    wallLinks.classList.toggle("open", open);
    mobileAreasButton.setAttribute("aria-expanded", open ? "true" : "false");
  };

  const mobileAreasButton = h(
    "button",
    {
      type: "button",
      class: "btn all-areas-toggle",
      id: "all-areas-toggle",
      "aria-controls": "wall-links",
      "aria-expanded": "false",
      onClick: () => {
        setAreasOpen(!wallLinks.classList.contains("open"));
      },
    },
    t("navAllAreas"),
  );

  wallLinks.addEventListener("click", (event: Event) => {
    const target = event.target as Element | null;
    if (target && target.closest && target.closest("a[href]")) {
      setAreasOpen(false);
    }
  });

  const wallStrip = h(
    "div",
    { class: "wall-strip", dataset: { uatWallStrip: "true" } },
    h("span", { class: "wall-rail" }, t("wallRail")),
    mobileAreasButton,
    wallLinks,
  );

  const header = h(
    "header",
    { class: "uat-topbar", dataset: { uatTopbar: "true" } },
    topRow,
    wallStrip,
  );

  const currentArea = AREAS.find((area) => pathname === area.path) ?? null;
  const wallBand = h(
    "div",
    { class: "wall-band", dataset: { wallBand: "true" } },
    h("div", { class: "wall-band-inner" },
      h("span", { class: "wall-band-rail" }, t("wallRail")),
      currentArea
        ? h("span", { class: "wall-band-plaque current" }, `${currentArea.id} — ${currentArea.wallName}`)
        : null,
      h("span", {
        class: "brass-pin",
        dataset: { brassPin: "true" },
        title: "Brass pin: you are here. The wall never rubs anything out.",
        "aria-hidden": "true",
      }, "●"),
      h("span", { class: "wall-band-caption" }, `${t("youAreHere")} ${caption}`),
    ),
  );

  const main = h("main", { id: "content", class: "pg-main", tabindex: "-1", dir: "ltr" });
  main.appendChild(h("div", { class: "view-host", id: "view-host" }));

  const footerLinks = h("nav", { class: "footer-links", "aria-label": "Footer" });
  for (const [key, href] of FOOTER_LINKS) {
    footerLinks.appendChild(h("a", { href }, t(key)));
  }
  const footer = h(
    "footer",
    { class: "uat-footer" },
    footerLinks,
    h(
      "div",
      { class: "footer-progress" },
      h("strong", { class: "progress-heading" }, t("progressHeading")),
      " ",
      h("span", { class: "progress-text", dataset: { progressText: "true" } }, progressText(progress, summary)),
    ),
  );

  const backToTop = h(
    "button",
    { type: "button", class: "btn back-to-top", hidden: true },
    t("backToTop"),
  ) as HTMLButtonElement;

  return { skip, header, wallBand, main, footer, backToTop };
}

export function updateProgressUi(
  root: ParentNode,
  progress: ProgressState,
  summary: CatalogSummary,
  pathname: string,
): void {
  const text = progressText(progress, summary);
  const el = root.querySelector("[data-progress-text]");
  if (el) el.textContent = text;
  for (const area of AREAS) {
    const visited = progress.visited.includes(`area-${area.id}`);
    const state = visited ? "solid" : "outline";
    for (const link of Array.from(root.querySelectorAll<HTMLAnchorElement>(`[data-wall-link="${area.id}"]`))) {
      link.dataset.wallState = state;
      link.classList.toggle("is-visited", visited);
      link.classList.toggle("is-outline", !visited);
      if (pathname === area.path) link.setAttribute("aria-current", "page");
      else link.removeAttribute("aria-current");
    }
    for (const card of Array.from(root.querySelectorAll<HTMLElement>(`[data-wall-area="${area.id}"]`))) {
      card.dataset.cardState = state;
    }
  }
}

export function renderNotFound(): HTMLElement {
  return h(
    "section",
    { class: "not-found" },
    h("h1", { tabindex: "-1" }, t("notFoundHeading")),
    h("p", null, t("notFoundBody")),
    h("p", null, h("a", { href: "/" }, t("notFoundBack"))),
  );
}

export function nextTitleFor(pathname: string): string {
  return STEPS_METADATA.find((s) => s.path === pathname)?.title ?? pathname;
}

export { CHROME_EN };
