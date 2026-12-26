// v3.2 application shell: top navigation, run status chip, locale toggle, skip link and footer.
import type { V3State } from "./api.ts";
import { h } from "./dom.ts";
import { getLocale, setLocale, t } from "./i18n.ts";
import type { Route } from "./router.ts";

const NAV_ITEMS: Array<{ route: Route["name"]; key: string; href: string }> = [
  { route: "home", key: "navHome", href: "/" },
  { route: "datalab", key: "navDataLab", href: "/data-lab" },
  { route: "coverage", key: "navCoverage", href: "/coverage" },
  { route: "signoff", key: "navSignoff", href: "/signoff" },
  { route: "glossary", key: "navGlossary", href: "/glossary" },
];

export interface ShellParts {
  header: HTMLElement;
  main: HTMLElement;
  footer: HTMLElement;
}

export function renderShell(route: Route, state: V3State): ShellParts {
  const activeRun = state.runs.find((run) => run.id === state.activeRunId) ?? state.runs[0];
  const brand = h(
    "a",
    { class: "v3-brand", href: "/" },
    h("span", { class: "v3-brand-mark", "aria-hidden": "true" }, "PG"),
    h("span", { class: "v3-brand-name" }, t("brand")),
    h("span", { class: "v3-version" }, "v3.2"),
  );

  const nav = h("nav", { class: "v3-nav", "aria-label": "Primary" });
  for (const item of NAV_ITEMS) {
    const active = route.name === item.route;
    nav.appendChild(
      h(
        "a",
        {
          class: active ? "v3-nav-link active" : "v3-nav-link",
          href: item.href,
          ...(active ? { "aria-current": "page" } : {}),
        },
        t(item.key),
      ),
    );
  }

  const runChip = h(
    "a",
    { class: "v3-run-chip", href: "/#runs", title: t("activeRun") },
    h("span", { class: "v3-dot v3-dot-ok", "aria-hidden": "true" }),
    h("span", { class: "v3-run-chip-label" }, t("activeRun")),
    h("strong", null, activeRun ? activeRun.name : "—"),
    activeRun ? h("span", { class: `v3-mode-chip mode-${activeRun.mode.toLowerCase().replace(/[^a-z]/g, "")}` }, activeRun.mode) : null,
  );

  const localeButton = h(
    "button",
    {
      type: "button",
      class: "v3-btn v3-btn-ghost",
      "data-uat-v3-locale-toggle": "true",
      onClick: () => {
        setLocale(getLocale() === "ar" ? "en" : "ar");
      },
    },
    t("languageSwitch"),
  );

  const header = h(
    "header",
    { class: "v3-topbar", "data-uat-v3-topbar": "true" },
    h("div", { class: "v3-topbar-inner" }, brand, nav, h("div", { class: "v3-topbar-right" }, runChip, localeButton)),
  );

  const skip = h("a", { class: "v3-skip-link", href: "#view-main" }, t("skipContent"));
  const main = h("main", { id: "view-main", class: "v3-main", dir: getLocale() === "ar" ? "rtl" : "ltr", tabindex: "-1" });

  const footer = h(
    "footer",
    { class: "v3-footer" },
    h("span", null, t("studioFooter")),
    h("span", { class: "v3-footer-meta" }, getLocale() === "ar" ? `15 فصلاً · 86 خطوة · عدد الجولات: ${state.runs.length}` : `15 chapters · 86 steps · ${state.runs.length} run${state.runs.length === 1 ? "" : "s"}`),
  );

  return { header: h("div", null, skip, header), main, footer };
}

export function renderNotFound(path: string): HTMLElement {
  return h(
    "section",
    { class: "v3-card v3-notfound" },
    h("h1", null, "View not found"),
    h("p", null, `No UAT Studio view matches ${path}.`),
    h("a", { class: "v3-btn v3-btn-primary", href: "/" }, t("navHome")),
  );
}
