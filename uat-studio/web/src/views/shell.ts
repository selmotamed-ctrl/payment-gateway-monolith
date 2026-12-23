import { AREAS, CHROME_EN, STEPS_METADATA } from "../../../catalog/l5/index.ts";
import type { ScreenMeta } from "../../../catalog/l5/types.ts";
import type { CatalogSummary, ProgressState } from "../api.ts";
import { h } from "../dom.ts";
import { t } from "../i18n.ts";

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

const NAV_LINKS: Array<[string, string]> = [
  ["navHome", "/"],
  ["navCaseA", "/case-a"],
  ["navCaseB", "/case-b"],
  ["navAllAreas", "/areas"],
  ["navDataLab", "/data-lab"],
  ["navStates", "/states"],
  ["navHelp", "/help"],
  ["navNotes", "/notes"],
  ["navReset", "/reset"],
];

const FOOTER_LINKS: Array<[string, string]> = [
  ["navHome", "/"],
  ["navAllAreas", "/areas"],
  ["navDataLab", "/data-lab"],
  ["navStates", "/states"],
  ["navReset", "/reset"],
  ["navHelp", "/help"],
  ["navNotes", "/notes"],
];

const JUMP_BASE: Array<{ label: string; href: string }> = [
  { label: t("navHome"), href: "/" },
  { label: t("navCaseA"), href: "/case-a" },
  { label: t("navCaseB"), href: "/case-b" },
  { label: "A13", href: "/areas/A13" },
  { label: t("navAllAreas"), href: "/areas" },
  { label: t("navDataLab"), href: "/data-lab" },
  { label: t("navStates"), href: "/states" },
  { label: t("navHelp"), href: "/help" },
  { label: t("navReset"), href: "/reset" },
  { label: t("navNotes"), href: "/notes" },
];

function jumpLinks(): Array<{ label: string; href: string }> {
  const stepIds = [
    ...Array.from({ length: 7 }, (_, i) => `case-a-step-${i + 1}`),
    ...Array.from({ length: 5 }, (_, i) => `case-b-step-${i}`),
  ];
  const steps = stepIds
    .map((id) => STEPS_METADATA.find((s) => s.id === id))
    .filter((s): s is ScreenMeta => Boolean(s))
    .map((s) => ({ label: s.title, href: s.path }));
  return [...JUMP_BASE, ...steps];
}

export function progressText(progress: ProgressState, summary: CatalogSummary): string {
  const visitedCount = new Set(progress.visited).size;
  const total = summary.screens;
  return t("progressVisited").replace("{visited}", String(visitedCount)).replace("{total}", String(total));
}

export function renderShell(options: ShellOptions): ShellParts {
  const { screen, pathname, progress, summary } = options;
  const caption = screen ? screen.wallCaption : "Not found";

  const skip = h("a", { class: "skip-link", href: "#content" }, t("skip"));

  const brand = h("a", { class: "brand", href: "/" }, t("brand"));
  const here = h("span", { class: "topbar-here" }, `${t("youAreHere")} ${caption}`);
  const nav = h("nav", { class: "topnav", "aria-label": "Primary" });
  for (const [key, href] of NAV_LINKS) {
    const cls = pathname === href ? "nav-link active" : "nav-link";
    nav.appendChild(h("a", { class: cls, href }, t(key)));
  }

  const jumpList = h("ul", { class: "jump-list" });
  for (const item of jumpLinks()) {
    jumpList.appendChild(h("li", null, h("a", { href: item.href }, item.label)));
  }
  const jumpMenu = h(
    "details",
    { class: "jump-menu", dataset: { jumpMenu: "true" } },
    h("summary", null, t("jumpToScreen")),
    jumpList,
  );

  const localeButton = h(
    "button",
    {
      type: "button",
      class: "btn locale-toggle",
      dataset: { uatLocaleToggle: "true" },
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

  const wallLinks = h("div", { class: "wall-links" });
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

  const mobileAreasButton = h(
    "button",
    {
      type: "button",
      class: "btn all-areas-toggle",
      id: "all-areas-toggle",
      onClick: () => {
        wallLinks.classList.toggle("open");
      },
    },
    t("navAllAreas"),
  );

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

  const main = h("main", { id: "content", class: "pg-main", tabindex: "-1" });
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
