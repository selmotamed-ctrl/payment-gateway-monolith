import {
  CASE_A_ACTIONS,
  CASE_A_PREDICTION,
  CASE_A_PREP,
  RECIPES,
} from "../../../catalog/l5/index.ts";
import type { ActionBlock } from "../../../catalog/l5/types.ts";
import { getLastPreparedLinkKey } from "../api.ts";
import {
  h,
  renderFactsBlock,
  renderFolds,
  renderObstacles,
  renderPrediction,
  renderScreenNav,
  type ViewContext,
} from "../dom.ts";
import { createVerifyCard } from "../verify.ts";
import { appendCopyableText } from "../copy.ts";
import { t } from "../i18n.ts";

// Long example IDs printed in CASE_A_PREP.walkedExample (visible, non-secret).
export const CASE_A_COPY_TOKENS = [
  "sbx_KG4YmKILT2qFVzCW",
  "01a29f55-9389-745d-b27e-57de0b578f0f",
  "PA-MXZ4MKXE-6F84012524",
  "01a29f55-9429-775c-ac25-eceabd9060d6",
  "FK-EDFALI-1797969515561-72c58666",
];

const DATA_LAB_RESULT_LINES = [
  "Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link.",
  "Applied timeout_on_confirm to edfali on the Sandbox plane.",
  "Returned the link key and rail so the shared ready check can prove both facts.",
];

export function renderCaseAPrep(ctx: ViewContext): HTMLElement {
  const prep = CASE_A_PREP;
  const root = h("article", { class: "screen case-a-prep" });

  root.appendChild(h("h1", { tabindex: "-1" }, prep.h1));
  const lead = h("p", { class: "lead" });
  lead.appendChild(ctx.gloss(prep.lead));
  root.appendChild(lead);

  const prove = h("section", { class: "surface" });
  prove.appendChild(h("h2", null, "What you will prove"));
  const proveP = h("p");
  proveP.appendChild(ctx.gloss(prep.whatYouWillProve));
  prove.appendChild(proveP);
  const walked = h("p", { class: "walked-example" });
  walked.appendChild(h("strong", null, "Walked example (your run will have its own ids): "));
  const walkedText = h("span");
  appendCopyableText(walkedText, ctx.gloss, prep.walkedExample, CASE_A_COPY_TOKENS, new Set<string>());
  walked.appendChild(walkedText);
  prove.appendChild(walked);
  root.appendChild(prove);

  root.appendChild(renderPrediction(ctx, CASE_A_PREDICTION, prep.predictionHeading));

  const need = h("section", { class: "surface" });
  need.appendChild(h("h2", null, "You will need"));
  const needList = h("ul");
  for (const item of prep.youWillNeed) {
    const li = h("li");
    li.appendChild(ctx.gloss(item));
    needList.appendChild(li);
  }
  need.appendChild(needList);
  root.appendChild(need);

  const readySection = h("section", { class: "prep-section", id: "prep" });
  readySection.appendChild(h("h2", null, prep.getReadyHeading));

  const handBranch = h("div", { class: "prep-branch", id: "prep-by-hand" });
  const quickBranch = h("div", { class: "prep-branch", id: "prep-quick", hidden: true });

  const handButton = h(
    "button",
    { type: "button", class: "btn switch-btn active", "aria-pressed": "true" },
    t("switchByHand"),
  ) as HTMLButtonElement;
  const quickButton = h(
    "button",
    { type: "button", class: "btn switch-btn", "aria-pressed": "false" },
    t("switchQuick"),
  ) as HTMLButtonElement;

  const setMode = (mode: "hand" | "quick") => {
    const hand = mode === "hand";
    handButton.setAttribute("aria-pressed", hand ? "true" : "false");
    quickButton.setAttribute("aria-pressed", hand ? "false" : "true");
    handButton.classList.toggle("active", hand);
    quickButton.classList.toggle("active", !hand);
    if (hand) {
      handBranch.removeAttribute("hidden");
      quickBranch.setAttribute("hidden", "");
    } else {
      quickBranch.removeAttribute("hidden");
      handBranch.setAttribute("hidden", "");
    }
  };
  handButton.addEventListener("click", () => setMode("hand"));
  quickButton.addEventListener("click", () => setMode("quick"));
  readySection.appendChild(h("div", { class: "prep-switch", role: "group" }, handButton, quickButton));

  // By hand branch: exact screen 02 preparation blocks + inline Recipes R1–R4.
  handBranch.appendChild(h("h3", null, prep.byHandHeading));
  for (const step of prep.preparations) {
    const block = h("section", { class: "prep-step" });
    const heading = h("h4");
    heading.appendChild(ctx.gloss(step.heading));
    block.appendChild(heading);
    block.appendChild(renderFactsBlock(ctx, step.facts));
    handBranch.appendChild(block);
  }
  const recipeWrap = h("div", { class: "recipe-list" });
  for (const recipe of RECIPES.filter((r) => ["R1", "R2", "R3", "R4"].includes(r.id))) {
    const recipeBlock = h("section", { class: "recipe", id: `recipe-${recipe.id}` });
    const recipeTitle = h("h4", null, `${recipe.id} — ${recipe.title}`);
    recipeBlock.appendChild(recipeTitle);
    recipeBlock.appendChild(renderFactsBlock(ctx, recipe.facts));
    recipeWrap.appendChild(recipeBlock);
  }
  handBranch.appendChild(recipeWrap);

  // Data Lab (quick) branch.
  quickBranch.appendChild(h("h3", null, prep.dataLabHeading));
  quickBranch.appendChild(
    h(
      "p",
      null,
      h("a", { href: "/data-lab/actions/prepare-case-a", class: "btn btn-primary" }, "Prepare timeout-on-confirm Sandbox payment"),
    ),
  );
  quickBranch.appendChild(h("p", null, "Action page: /data-lab/actions/prepare-case-a, titled Prepare timeout-on-confirm Sandbox payment. Banner: Preparation only — Data Lab never performs the behaviour under test."));
  quickBranch.appendChild(h("h4", null, prep.dataLabCopy.whatHeading));
  quickBranch.appendChild(renderFactsBlock(ctx, prep.dataLabCopy.facts));
  quickBranch.appendChild(h("p", null, h("strong", null, "Data Lab just did these for you:")));
  const didList = h("ol");
  for (const line of DATA_LAB_RESULT_LINES) didList.appendChild(h("li", null, line));
  quickBranch.appendChild(didList);
  readySection.appendChild(handBranch);
  readySection.appendChild(quickBranch);

  // Ready check shared by both ways.
  const readyHeading = prep.readyHeading.startsWith("You are ready when")
    ? `${t("readyHeading")}${prep.readyHeading.slice("You are ready when".length)}`
    : t("readyHeading");
  readySection.appendChild(h("h3", null, readyHeading));
  const readyLines = h("ol");
  for (const line of prep.readyLines) {
    const li = h("li");
    li.appendChild(ctx.gloss(line));
    readyLines.appendChild(li);
  }
  readySection.appendChild(readyLines);

  const initialLink = getLastPreparedLinkKey() ?? "";
  readySection.appendChild(
    createVerifyCard({
      checkId: prep.verifierId,
      fieldLabels: { linkKey: prep.fieldLabel },
      placeholders: { linkKey: prep.placeholder },
      initialValues: { linkKey: initialLink },
      alwaysShowExpected: true,
      showExpected: true,
      gloss: ctx.gloss,
    }),
  );
  root.appendChild(readySection);

  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/case-a/1", "/"));
  return root;
}

export function renderCaseAAction(
  ctx: ViewContext,
  action: ActionBlock,
  index: number,
): HTMLElement {
  const root = h("article", { class: "screen case-a-action", dataset: { actionId: action.id } });
  root.appendChild(h("h1", { tabindex: "-1" }, action.title));
  if (action.plate) {
    root.appendChild(h("p", { class: "plate-line" }, "Plate: ", h("strong", null, action.plate)));
  }
  root.appendChild(renderFactsBlock(ctx, action.facts));
  const obstacles = renderObstacles(ctx, action.obstacles);
  if (obstacles) root.appendChild(obstacles);
  root.appendChild(renderFolds(ctx, action.folds));
  for (const checkId of action.verifierIds) {
    root.appendChild(
      createVerifyCard({
        checkId,
        showExpected: true,
        gloss: ctx.gloss,
      }),
    );
  }
  const backPath = index === 0 ? "/case-a" : `/case-a/${index}`;
  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? null, backPath));
  return root;
}

export function getCaseAAction(index: number): ActionBlock | null {
  return CASE_A_ACTIONS[index - 1] ?? null;
}
