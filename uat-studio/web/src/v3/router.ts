// Client-side router for the 6-view UAT Studio v3.2 shell.
export type Route =
  | { name: "home" }
  | { name: "walkthrough"; chapter: number; stepId: string }
  | { name: "coverage"; tab: string | null; q: string | null }
  | { name: "datalab"; actionId: string | null }
  | { name: "signoff" }
  | { name: "glossary"; term: string | null }
  | { name: "notfound"; path: string };

export function parseRoute(pathname: string, search = ""): Route {
  const clean = pathname.replace(/\/+$/, "") || "/";
  const params = new URLSearchParams(search);
  if (clean === "/") return { name: "home" };
  if (clean === "/coverage") {
    return { name: "coverage", tab: params.get("tab"), q: params.get("q") };
  }
  if (clean === "/data-lab") {
    return { name: "datalab", actionId: params.get("action") };
  }
  if (clean === "/signoff") return { name: "signoff" };
  if (clean === "/glossary") {
    return { name: "glossary", term: params.get("term") };
  }
  const chapterMatch = /^\/chapters\/(\d+)\/([^/]+)$/.exec(clean);
  if (chapterMatch) {
    let stepId = chapterMatch[2]!;
    try {
      stepId = decodeURIComponent(stepId);
    } catch {
      // keep raw id; lookup below will fall back to not found
    }
    return { name: "walkthrough", chapter: Number(chapterMatch[1]), stepId };
  }
  return { name: "notfound", path: clean };
}

export function navigate(href: string, replace = false): void {
  const url = new URL(href, window.location.origin);
  const next = `${url.pathname}${url.search}${url.hash}`;
  if (replace) window.history.replaceState({}, "", next);
  else window.history.pushState({}, "", next);
  window.dispatchEvent(new Event("uat-v3:navigate"));
}

let installed = false;

export function installRouter(onChange: () => void): void {
  if (installed) return;
  installed = true;
  window.addEventListener("popstate", onChange);
  window.addEventListener("uat-v3:navigate", onChange);
  document.addEventListener("click", (event: MouseEvent) => {
    if (event.defaultPrevented || event.button !== 0) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const target = event.target as Element | null;
    const anchor = target?.closest?.("a[href]") as HTMLAnchorElement | null;
    if (!anchor) return;
    if (anchor.target && anchor.target !== "_self") return;
    if (anchor.hasAttribute("download")) return;
    const href = anchor.getAttribute("href") ?? "";
    if (!href || href.startsWith("#") || href.startsWith("http")) return;
    if (!href.startsWith("/")) return;
    if (href.startsWith("/api/")) return;
    event.preventDefault();
    navigate(href);
  });
}
