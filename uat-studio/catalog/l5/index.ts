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
import {
  CASE_B_ACTIONS,
  CASE_B_PREDICTION,
  CASE_B_PREP,
} from "./caseB.ts";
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

// All 42 canonical screens in data/steps.md order (WP-09 36 + WP-10 six Case B screens).
export const SCREENS: ScreenMeta[] = STEPS_METADATA;

export { AREAS, CASE_A_ACTIONS, CASE_B_ACTIONS };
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

export { CASE_A_PREDICTION, CASE_B_PREDICTION, A13_PREDICTION };
export const PREDICTIONS: { caseA: Prediction; caseB: Prediction; a13: Prediction } = {
  caseA: CASE_A_PREDICTION,
  caseB: CASE_B_PREDICTION,
  a13: A13_PREDICTION,
};

export { STATES_CONTENT, HELP_CONTENT, NOTES_CONTENT, GLOSS_TEXT };
export { STEPS_METADATA, HOME_WALL_CARDS, CASE_A_PREP, CASE_B_PREP, A13_PAGE, DATA_LAB_COPY };

export function getCatalogSummary() {
  return {
    screens: SCREENS.length,
    steps: CASE_A_ACTIONS.length + CASE_B_ACTIONS.length + A13_ACTIONS.length,
    areas: AREAS.length,
    actions: DATA_LAB_ACTIONS.length,
    verifiers: VERIFIER_IDS.length,
  };
}
