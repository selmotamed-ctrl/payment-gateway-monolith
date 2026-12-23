import { SCREENS } from "../../catalog/l5/index.ts";
import type { ScreenMeta } from "../../catalog/l5/types.ts";

const ROUTE_BY_PATH = new Map<string, ScreenMeta>();
for (const screen of SCREENS) ROUTE_BY_PATH.set(screen.path, screen);

export function matchScreen(pathname: string): ScreenMeta | null {
  const clean = pathname.replace(/\/+$/, "") || "/";
  return ROUTE_BY_PATH.get(clean) ?? null;
}

export function navigateTo(href: string, replace = false): void {
  const url = new URL(href, window.location.origin);
  const next = `${url.pathname}${url.search}${url.hash}`;
  if (replace) window.history.replaceState({}, "", next);
  else window.history.pushState({}, "", next);
  window.dispatchEvent(new Event("uat:navigate"));
}

let routerInstalled = false;

export function closeDisclosures(): void {
  for (const details of Array.from(document.querySelectorAll("details[data-jump-menu]"))) {
    (details as HTMLDetailsElement).open = false;
  }
  const mobileLinks = document.querySelector(".wall-strip .wall-links");
  if (mobileLinks) mobileLinks.classList.remove("open");
  const mobileToggle = document.querySelector("#all-areas-toggle");
  if (mobileToggle) mobileToggle.setAttribute("aria-expanded", "false");
}

export function installRouter(onNavigate: () => void): void {
  if (routerInstalled) return;
  routerInstalled = true;
  window.addEventListener("popstate", () => {
    closeDisclosures();
    onNavigate();
  });
  window.addEventListener("uat:navigate", () => onNavigate());
  document.addEventListener("click", (event: MouseEvent) => {
    if (event.defaultPrevented || event.button !== 0) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const target = event.target as Element | null;
    const anchor = target?.closest?.("a[href]") as HTMLAnchorElement | null;
    if (!anchor) return;
    if (anchor.target && anchor.target !== "_self") return;
    const href = anchor.getAttribute("href") ?? "";
    if (!href || href.startsWith("#")) return;
    if (!href.startsWith("/")) return;
    event.preventDefault();
    closeDisclosures();
    navigateTo(href);
  });
}

export function currentRoute(): { pathname: string; hash: string; screen: ScreenMeta | null } {
  const pathname = window.location.pathname;
  return {
    pathname,
    hash: window.location.hash,
    screen: matchScreen(pathname),
  };
}
