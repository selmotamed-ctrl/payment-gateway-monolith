import type {
  ActionBlock,
  AreaPage,
  DataLabActionMeta,
  GlossNode,
  HelpContent,
  HomeContent,
  NotesContent,
  Prediction,
  Recipe,
  ScreenMeta,
  StatesContent,
  Term,
} from "./types.ts";
import { VERIFIER_SPECS } from "./verifiers.ts";
import { TERMS } from "./terms.ts";
import { CHROME_EN, CHROME_AR } from "./chrome.ts";
import { STEPS_METADATA } from "./steps.ts";
import { HOME_CONTENT, HOME_PROMISES, HOME_WALL_CARDS } from "./home.ts";
import { RECIPES } from "./recipes.ts";
import {
  CASE_A_ACTIONS,
  CASE_A_PREDICTION,
  CASE_A_PREP,
} from "./caseA.ts";
import { AREAS } from "./areas.ts";
import { A13_ACTIONS, A13_PREDICTION, A13_PAGE } from "./a13.ts";
import { DATA_LAB_ACTIONS, DATA_LAB_COPY } from "./datalab.ts";
import { STATES_CONTENT } from "./states.ts";
import { HELP_CONTENT } from "./help.ts";
import { NOTES_CONTENT } from "./notes.ts";
import { GLOSS_TEXT } from "./gloss.ts";

export type {
  ActionBlock,
  AreaPage,
  DataLabActionMeta,
  GlossNode,
  HelpContent,
  HomeContent,
  NotesContent,
  Prediction,
  Recipe,
  ScreenMeta,
  StatesContent,
  Term,
};

// WP-09 implements 36 routes. WP-10 appends the six Case B screens.
export const SCREENS: ScreenMeta[] = STEPS_METADATA.filter(
  (screen) => !screen.id.startsWith("case-b"),
);

export { AREAS, CASE_A_ACTIONS };
export const CASE_B_ACTIONS: ActionBlock[] = [];
export { A13_ACTIONS };

export { DATA_LAB_ACTIONS };
export { HOME_CONTENT, HOME_PROMISES };
export { TERMS };

export const VERIFIER_IDS: string[] = Object.keys(VERIFIER_SPECS).sort();
export { VERIFIER_SPECS };
export function getExpected(checkId: string): string[] {
  return VERIFIER_SPECS[checkId]?.expected ?? [];
}

export { CHROME_EN, CHROME_AR };
export { RECIPES };

export { CASE_A_PREDICTION, A13_PREDICTION };
export const PREDICTIONS: { caseA: Prediction; a13: Prediction; caseB?: Prediction } = {
  caseA: CASE_A_PREDICTION,
  a13: A13_PREDICTION,
};

export { STATES_CONTENT, HELP_CONTENT, NOTES_CONTENT, GLOSS_TEXT };
export { STEPS_METADATA, HOME_WALL_CARDS, CASE_A_PREP, A13_PAGE, DATA_LAB_COPY };

export function getCatalogSummary() {
  return {
    screens: SCREENS.length,
    steps: CASE_A_ACTIONS.length + CASE_B_ACTIONS.length + A13_ACTIONS.length,
    areas: AREAS.length,
    actions: DATA_LAB_ACTIONS.length,
    verifiers: VERIFIER_IDS.length,
  };
}
