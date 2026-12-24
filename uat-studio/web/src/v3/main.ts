// UAT Studio v3.2 SPA entrypoint: bootstraps the session, loads state, routes the 6 views.
import {
  fetchEnvironment,
  fetchV3State,
  type EnvironmentDiagnostics,
  type V3State,
} from "./api.ts";
import { clear, h } from "./dom.ts";
import { applyDocumentLocale } from "./i18n.ts";
import { installRouter, navigate, parseRoute, type Route } from "./router.ts";
import { renderNotFound, renderShell } from "./shell.ts";
import type { ViewContext } from "./context.ts";
import { renderHome } from "./views/home.ts";
import { renderWalkthrough } from "./views/walkthrough.ts";
import { renderCoverage } from "./views/coverage.ts";
import { renderDataLab } from "./views/datalab.ts";
import { renderSignoff } from "./views/signoff.ts";
import { renderGlossary } from "./views/glossary.ts";

const root = document.getElementById("app");
if (!root) throw new Error("UAT Studio root element #app is missing.");

let state: V3State | null = null;
let env: EnvironmentDiagnostics | null = null;
let bootError: string | null = null;
let loading = true;
let toastMessage = "";
let toastTimer: number | null = null;

function currentRoute(): Route {
  return parseRoute(window.location.pathname, window.location.search);
}

function showToast(message: string): void {
  toastMessage = message;
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toastMessage = "";
    toastTimer = null;
    paint();
  }, 4000);
  paint();
}

async function refreshState(): Promise<V3State> {
  state = await fetchV3State();
  return state;
}

async function refreshEnv(): Promise<void> {
  try {
    env = await fetchEnvironment();
  } catch {
    env = null;
  }
}

function makeContext(): ViewContext {
  const currentState = state!;
  return {
    state: currentState,
    env,
    refreshState,
    refreshEnv,
    rerender: paint,
    navigate,
    toast: showToast,
  };
}

function renderRoute(route: Route, ctx: ViewContext): HTMLElement {
  switch (route.name) {
    case "home":
      return renderHome(ctx);
    case "walkthrough":
      return renderWalkthrough(ctx, route.chapter, route.stepId);
    case "coverage":
      return renderCoverage(ctx, route.tab, route.q);
    case "datalab":
      return renderDataLab(ctx, route.actionId);
    case "signoff":
      return renderSignoff(ctx);
    case "glossary":
      return renderGlossary(ctx, route.term);
    default:
      return renderNotFound(route.path);
  }
}

function paint(): void {
  const appRoot = document.getElementById("app");
  if (!appRoot) return;
  clear(appRoot);
  applyDocumentLocale();

  if (loading && !state) {
    appRoot.appendChild(
      h("div", { class: "v3-boot" }, h("p", { class: "v3-boot-title" }, "UAT Studio v3.2"), h("p", { class: "v3-muted" }, "Loading session and run state…")),
    );
    return;
  }
  if (bootError || !state) {
    appRoot.appendChild(
      h(
        "div",
        { class: "v3-boot" },
        h("p", { class: "v3-boot-title" }, "UAT Studio v3.2"),
        h("div", { class: "v3-callout tone-danger", role: "alert" }, bootError ?? "Unable to load UAT Studio state."),
        h(
          "button",
          {
            type: "button",
            class: "v3-btn v3-btn-primary",
            onClick: () => {
              void boot();
            },
          },
          "Retry",
        ),
      ),
    );
    return;
  }

  const route = currentRoute();
  const shell = renderShell(route, state);
  const ctx = makeContext();
  const view = renderRoute(route, ctx);
  shell.main.appendChild(view);
  appRoot.appendChild(h("div", { class: "v3-app" }, shell.header, shell.main, shell.footer));
  if (toastMessage) {
    appRoot.appendChild(h("div", { class: "v3-toast", role: "status", "data-uat-v3-toast": "true" }, toastMessage));
  }
}

async function boot(): Promise<void> {
  loading = true;
  bootError = null;
  paint();
  try {
    await Promise.all([refreshState(), refreshEnv()]);
  } catch (error) {
    bootError = error instanceof Error ? error.message : String(error);
  } finally {
    loading = false;
    paint();
  }
}

applyDocumentLocale();
installRouter(() => paint());
window.addEventListener("uat-v3:locale", () => paint());
void boot();
