import {
  CASE_B_ACTIONS,
  CASE_B_PREDICTION,
  CASE_B_PREP,
  RECIPES,
  VERIFIER_SPECS,
} from "../../../catalog/l5/index.ts";
import type { ActionBlock } from "../../../catalog/l5/types.ts";
import { getLastCaseBLookup } from "../api.ts";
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
import { t } from "../i18n.ts";

// Preserve exact authored Case B labels such as "Governance → AML Cases",
// "AML-00021565", "Created", "substatus" and "AML_HOLD" as term chips instead of
// inserting the first-use parenthetical inside those required strings.
function prepareCaseBTerms(ctx: ViewContext): void {
  ctx.seen.add("AML");
  ctx.seen.add("AML_HOLD");
  ctx.seen.add("CREATED");
  ctx.seen.add("Substatus");
}

export function attachUseLastLookup(card: HTMLElement, checkId: string): HTMLElement {
  const params = VERIFIER_SPECS[checkId]?.params ?? [];
  if (!params.includes("caseId")) return card;
  const lookup = getLastCaseBLookup();
  const button = h(
    "button",
    {
      type: "button",
      class: "btn use-last-lookup",
      ...(lookup ? {} : { disabled: true }),
    },
    "Use last lookup",
  ) as HTMLButtonElement;
  button.addEventListener("click", () => {
    const current = getLastCaseBLookup();
    if (!current) return;
    const setInput = (name: string, value: string): void => {
      const input = card.querySelector<HTMLInputElement>(
        `input[id="verify-${checkId}-${name}"]`,
      );
      if (input) input.value = value;
    };
    setInput("caseId", current.caseId);
    if (params.includes("reference") && current.subjectReference) {
      setInput("reference", current.subjectReference);
    }
  });
  const actions = card.querySelector(".verify-actions");
  if (actions) actions.appendChild(button);
  else card.appendChild(button);
  return card;
}

export function renderCaseBPrep(ctx: ViewContext): HTMLElement {
  prepareCaseBTerms(ctx);
  const prep = CASE_B_PREP;
  const root = h("article", { class: "screen case-b-prep" });

  root.appendChild(h("h1", { tabindex: "-1" }, prep.h1));
  const lead = h("p", { class: "lead" });
  lead.appendChild(ctx.gloss(prep.lead));
  root.appendChild(lead);

  const prove = h("section", { class: "surface" });
  prove.appendChild(h("h2", null, "What you will prove"));
  const proveP = h("p");
  proveP.appendChild(ctx.gloss(prep.whatYouWillProve));
  prove.appendChild(proveP);
  root.appendChild(prove);

  root.appendChild(renderPrediction(ctx, CASE_B_PREDICTION, prep.predictionHeading));

  const need = h("section", { class: "surface" });
  need.appendChild(h("h2", null, prep.viewpointsHeading));
  const table = h("table", { class: "data-table" });
  table.appendChild(
    h(
      "thead",
      null,
      h("tr", null, h("th", null, "Who"), h("th", null, "Account / evidence"), h("th", null, "Why")),
    ),
  );
  const tbody = h("tbody");
  for (const row of prep.viewpoints) {
    const tr = h("tr");
    const who = h("td");
    who.appendChild(ctx.gloss(row.who));
    const evidence = h("td");
    evidence.appendChild(ctx.gloss(row.evidence));
    const why = h("td");
    why.appendChild(ctx.gloss(row.why));
    tr.append(who, evidence, why);
    tbody.appendChild(tr);
  }
  table.appendChild(tbody);
  need.appendChild(h("div", { class: "table-wrap" }, table));
  const note = h("p", { class: "prose note" });
  note.appendChild(ctx.gloss(prep.viewpointsNote));
  need.appendChild(note);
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

  // By hand branch: exact screen 04 preparation blocks + inline Recipe R7.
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
  for (const recipe of RECIPES.filter((r) => r.id === "R7")) {
    const recipeBlock = h("section", { class: "recipe", id: `recipe-${recipe.id}` });
    recipeBlock.appendChild(h("h4", null, `${recipe.id} — ${recipe.title}`));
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
      h(
        "a",
        { href: "/data-lab/actions/find-case-b", class: "btn btn-primary" },
        "Find one confidential AML case",
      ),
    ),
  );
  quickBranch.appendChild(h("p", null, prep.dataLabCopy.actionLine));
  quickBranch.appendChild(h("h4", null, prep.dataLabCopy.whatHeading));
  quickBranch.appendChild(renderFactsBlock(ctx, prep.dataLabCopy.facts));
  quickBranch.appendChild(h("p", null, h("strong", null, prep.dataLabCopy.didForYouHeading)));
  const didList = h("ol");
  for (const line of prep.dataLabCopy.didForYou) didList.appendChild(h("li", null, line));
  quickBranch.appendChild(didList);
  readySection.appendChild(handBranch);
  readySection.appendChild(quickBranch);

  // Ready check shared by both ways.
  const readyHeading = prep.readyHeading.startsWith("You are ready when")
    ? `${t("readyHeading")}${prep.readyHeading.slice("You are ready when".length)}`
    : t("readyHeading");
  readySection.appendChild(h("h3", null, readyHeading));
  readySection.appendChild(h("p", null, prep.readyIntro));
  const readyLines = h("ol");
  for (const line of prep.readyLines) {
    const li = h("li");
    li.appendChild(ctx.gloss(line));
    readyLines.appendChild(li);
  }
  readySection.appendChild(readyLines);

  const lookup = getLastCaseBLookup();
  if (lookup) {
    const reminder = h("section", {
      class: "case-b-lookup-reminder surface",
      dataset: { caseBReminder: "true" },
    });
    reminder.appendChild(h("h3", null, prep.lookupReminderHeading));
    reminder.appendChild(
      h(
        "pre",
        { class: "result-code" },
        [
          `caseRef: ${lookup.caseRef}`,
          `subjectReference: ${lookup.subjectReference}`,
          `merchantEmail: ${lookup.merchantEmail}`,
        ].join("\n"),
      ),
    );
    readySection.appendChild(reminder);
  }

  readySection.appendChild(
    createVerifyCard({
      checkId: prep.verifierId,
      alwaysShowExpected: true,
      showExpected: true,
      gloss: ctx.gloss,
    }),
  );
  root.appendChild(readySection);

  const notes = h("section", { class: "prep-notes" });
  notes.appendChild(h("h2", null, prep.notesHeading));
  const notesP = h("p");
  notesP.appendChild(ctx.gloss(prep.notes));
  notes.appendChild(notesP);
  root.appendChild(notes);

  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? "/case-b/0", "/"));
  return root;
}

export function renderCaseBAction(
  ctx: ViewContext,
  action: ActionBlock,
  index: number,
): HTMLElement {
  prepareCaseBTerms(ctx);
  const root = h("article", { class: "screen case-b-action", dataset: { actionId: action.id } });
  root.appendChild(h("h1", { tabindex: "-1" }, action.title));
  if (action.plate) {
    root.appendChild(h("p", { class: "plate-line" }, "Plate: ", h("strong", null, action.plate)));
  }
  root.appendChild(renderFactsBlock(ctx, action.facts));
  const obstacles = renderObstacles(ctx, action.obstacles);
  if (obstacles) root.appendChild(obstacles);
  root.appendChild(renderFolds(ctx, action.folds));
  if (action.verifierIds.length === 0) {
    root.appendChild(
      h(
        "p",
        { class: "no-verifier-note" },
        "No read-only verifier for the human action; the shared case-b-lookup check in preparation proves the merchant account fixture exists. (If you sign in with the fallback account, the merchant row in Step B3 is the same merchant id.)",
      ),
    );
  }
  for (const checkId of action.verifierIds) {
    const card = createVerifyCard({
      checkId,
      showExpected: true,
      gloss: ctx.gloss,
    });
    root.appendChild(attachUseLastLookup(card, checkId));
  }
  const backPath = index === 0 ? "/case-b" : `/case-b/${index - 1}`;
  root.appendChild(renderScreenNav(ctx.screen?.nextPath ?? null, backPath));
  return root;
}

export function getCaseBAction(index: number): ActionBlock | null {
  return CASE_B_ACTIONS[index] ?? null;
}
