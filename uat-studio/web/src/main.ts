import {
  AREAS,
  DATA_LAB_ACTIONS,
  HOME_CONTENT,
} from "../../catalog/l5/index.ts";
import {
  bootstrap,
  fetchProgress,
  getProgressSnapshot,
  getSummary,
  UatApiError,
  visitScreen,
  type ProgressState,
} from "./api.ts";
import { clear, h, type ViewContext } from "./dom.ts";
import { applyDocumentLocale } from "./i18n.ts";
import { closeTermPanel, glossFragment, installTermInteractions } from "./gloss.ts";
import { currentRoute, installRouter } from "./router.ts";
import {
  progressText,
  renderNotFound,
  renderShell,
  updateProgressUi,
} from "./views/shell.ts";
import { renderHome } from "./views/home.ts";
import { getCaseAAction, renderCaseAAction, renderCaseAPrep } from "./views/caseA.ts";
import { getCaseBAction, renderCaseBAction, renderCaseBPrep } from "./views/caseB.ts";
import { renderArea, renderAreasIndex } from "./views/area.ts";
import { renderDataLabAction, renderDataLabIndex } from "./views/dataLab.ts";
import { renderStates } from "./views/states.ts";
import { renderHelp } from "./views/help.ts";
import { renderReset } from "./views/reset.ts";
import { renderNotes } from "./views/notes.ts";

let renderSequence = 0;
let scrollHandler: (() => void) | null = null;

function renderBootError(app: HTMLElement, message: string): void {
  clear(app);
  app.appendChild(h("div", { class: "boot-error", role: "alert" }, message));
}

function renderView(ctx: ViewContext): HTMLElement {
  const screen = ctx.screen;
  if (!screen) return renderNotFound();
  switch (screen.id) {
    case "home":
      return renderHome(ctx);
    case "case-a":
      return renderCaseAPrep(ctx);
    case "case-b":
      return renderCaseBPrep(ctx);
    case "areas-index":
      return renderAreasIndex(ctx);
    case "data-lab":
      return renderDataLabIndex(ctx);
    case "states":
      return renderStates(ctx);
    case "help":
      return renderHelp(ctx);
    case "reset":
      return renderReset(ctx);
    case "notes":
      return renderNotes(ctx);
    default:
      break;
  }
  if (screen.id.startsWith("case-a-step-")) {
    const number = Number(screen.id.replace("case-a-step-", ""));
    const action = getCaseAAction(number);
    if (action) return renderCaseAAction(ctx, action, number);
  }
  if (screen.id.startsWith("case-b-step-")) {
    const number = Number(screen.id.replace("case-b-step-", ""));
    const action = getCaseBAction(number);
    if (action) return renderCaseBAction(ctx, action, number);
  }
  if (screen.id.startsWith("area-")) {
    const id = screen.id.replace("area-", "");
    const area = AREAS.find((entry) => entry.id === id);
    if (area) return renderArea(ctx, area);
  }
  if (screen.id.startsWith("data-lab-action-")) {
    const actionId = screen.path.split("/").pop() ?? "";
    const action = DATA_LAB_ACTIONS.find((entry) => entry.id === actionId);
    if (action) return renderDataLabAction(ctx, action);
  }
  return renderNotFound();
}

function setupBackToTop(button: HTMLButtonElement, app: HTMLElement): void {
  if (scrollHandler) window.removeEventListener("scroll", scrollHandler);
  const update = () => {
    if (window.scrollY > 400) button.removeAttribute("hidden");
    else button.setAttribute("hidden", "");
  };
  scrollHandler = update;
  window.addEventListener("scroll", update, { passive: true });
  update();
  button.addEventListener("click", () => {
    window.scrollTo(0, 0);
    const heading = app.querySelector("h1") as HTMLElement | null;
    if (heading) {
      if (!heading.hasAttribute("tabindex")) heading.setAttribute("tabindex", "-1");
      heading.focus({ preventScroll: true });
    }
  });
}

function showAuthMessage(app: HTMLElement, message: string): void {
  const host = app.querySelector("#view-host") ?? app;
  const banner = h("p", { class: "auth-error", role: "alert" }, message);
  host.prepend(banner);
}

async function renderCurrentRoute(): Promise<void> {
  const app = document.getElementById("app");
  if (!app) return;
  applyDocumentLocale();
  const seq = ++renderSequence;
  closeTermPanel();
  const route = currentRoute();
  const progress: ProgressState = getProgressSnapshot();
  const summary = getSummary();
  const seen = new Set<string>();
  const ctx: ViewContext = {
    pathname: route.pathname,
    hash: route.hash,
    screen: route.screen,
    seen,
    progress,
    summary,
    gloss: (text: string) => glossFragment(text, seen),
  };

  const shell = renderShell({
    screen: route.screen,
    pathname: route.pathname,
    progress,
    summary,
  });
  clear(app);
  app.append(shell.skip, shell.header, shell.wallBand, shell.main, shell.footer, shell.backToTop);
  const viewHost = shell.main.querySelector("#view-host") as HTMLElement;
  const view = renderView(ctx);
  viewHost.appendChild(view);
  setupBackToTop(shell.backToTop, app);

  if (route.hash) {
    const targetId = route.hash.slice(1);
    requestAnimationFrame(() => {
      const target = document.getElementById(targetId);
      if (target) target.scrollIntoView();
    });
  } else {
    window.scrollTo(0, 0);
  }

  if (route.screen) {
    try {
      await visitScreen(route.screen.id);
      const fresh = await fetchProgress();
      if (seq !== renderSequence) return;
      updateProgressUi(app, fresh, getSummary(), route.pathname);
    } catch (error) {
      if (seq !== renderSequence) return;
      if (error instanceof UatApiError && error.status === 401) {
        showAuthMessage(app, error.message);
      }
    }
  } else {
    // Unknown routes show the authored Not found block and are not recorded as visited.
  }
}

async function start(): Promise<void> {
  applyDocumentLocale();
  const app = document.getElementById("app");
  if (!app) return;
  clear(app);
  app.appendChild(h("p", { class: "boot-loading" }, HOME_CONTENT.states.loading));
  installTermInteractions();
  try {
    await bootstrap();
  } catch (error) {
    renderBootError(
      app,
      error instanceof Error && error.message ? error.message : HOME_CONTENT.states.empty,
    );
    return;
  }
  installRouter(() => {
    void renderCurrentRoute();
  });
  try {
    await fetchProgress();
  } catch {
    // keep bootstrap progress on failure
  }
  await renderCurrentRoute();
  void progressText;
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", () => {
    void start();
  });
} else {
  void start();
}
