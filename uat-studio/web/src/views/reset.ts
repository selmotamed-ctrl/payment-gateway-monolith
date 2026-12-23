import { resetProgress, getProgressSnapshot, getSummary } from "../api.ts";
import { h, renderScreenNav, type ViewContext } from "../dom.ts";
import { t } from "../i18n.ts";
import { updateProgressUi } from "./shell.ts";

const RESET_BODY =
  "Resetting progress clears only which screens this browser has visited and the last screen it opened. It does not change any product data, Sandbox workspace, fake bank scenario, journal or account. To reset the Sandbox practice workspace, use Recipe R1 (Merchant portal → Sandbox Overview & Seeder → Reset my sandbox data) or the Data Lab action Reset Case A preparation. To restore Edfali, use Recipe R4.";

export function renderReset(ctx: ViewContext): HTMLElement {
  const root = h("article", { class: "screen reset-page" });
  root.appendChild(h("h1", { tabindex: "-1" }, t("resetProgressTitle")));
  const body = h("p", { class: "prose reset-body" });
  body.appendChild(ctx.gloss(RESET_BODY));
  root.appendChild(body);

  const resultHost = h("div", { class: "reset-result", role: "status", "aria-live": "polite" });
  const button = h("button", { type: "button", class: "btn btn-danger-outline" }, t("resetProgressConfirm")) as HTMLButtonElement;
  button.addEventListener("click", async () => {
    button.disabled = true;
    try {
      await resetProgress();
      updateProgressUi(document, getProgressSnapshot(), getSummary(), window.location.pathname);
      resultHost.replaceChildren(
        h("p", { class: "success-line" }, t("progressResetSuccess")),
      );
    } catch (error) {
      resultHost.replaceChildren(
        h("p", { class: "error-line" }, error instanceof Error ? error.message : "Reset failed."),
      );
    } finally {
      button.disabled = false;
    }
  });
  root.appendChild(h("p", null, button));
  root.appendChild(resultHost);

  root.appendChild(
    h(
      "ul",
      { class: "reset-links" },
      h("li", null, h("a", { href: "/data-lab/actions/reset-case-a" }, "Open Reset Case A preparation (Data Lab)")),
      h("li", null, h("a", { href: "/case-a#prep" }, "Open Recipe R1 on Case A")),
      h("li", null, h("a", { href: "/" }, "Back to Home")),
    ),
  );

  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/", null));
  return root;
}
