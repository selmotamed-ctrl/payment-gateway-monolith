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

const EMPTY_HOME: HomeContent = {
  eyebrow: "",
  h1: "",
  lead: "",
  primaryCta: "",
  secondaryCtas: [],
  legend: [],
  sectionHeadings: [],
  everydayPayment: [],
  howItWorks: "",
  proof: "",
  whoStandsWhere: [],
  whoStandsWhereNote: "",
  promises: [],
  wallIntro: "",
  wallGroups: [],
  startSection: [],
  limits: [],
  states: { empty: "", loading: "" },
};

const EMPTY_PREDICTION: Prediction = {
  question: "",
  options: [],
  answer: "",
  note: "",
};

const EMPTY_STATES: StatesContent = {
  h1: "",
  lead: "",
  statusLines: [],
  states: [],
  wording: [],
  moneyDefectRule: "",
};

const EMPTY_HELP: HelpContent = {
  h1: "",
  sections: [],
};

const EMPTY_NOTES: NotesContent = {
  h1: "",
  purpose: "",
  sections: [],
};

export const SCREENS: ScreenMeta[] = [];
export const AREAS: AreaPage[] = [];
export const CASE_A_ACTIONS: ActionBlock[] = [];
export const CASE_B_ACTIONS: ActionBlock[] = [];
export const A13_ACTIONS: ActionBlock[] = [];
export const DATA_LAB_ACTIONS: DataLabActionMeta[] = [];
export const HOME_CONTENT: HomeContent = EMPTY_HOME;
export const HOME_PROMISES: string[] = [];
export const TERMS: Term[] = [];
export const VERIFIER_IDS: string[] = Object.keys(VERIFIER_SPECS).sort();
export { VERIFIER_SPECS };
export function getExpected(checkId: string): string[] {
  return VERIFIER_SPECS[checkId]?.expected ?? [];
}
export const CHROME_EN: Record<string, string> = {};
export const CHROME_AR: Record<string, string> = {};
export const RECIPES: Recipe[] = [];
export const PREDICTIONS: { caseA: Prediction; a13: Prediction; caseB?: Prediction } = {
  caseA: EMPTY_PREDICTION,
  a13: EMPTY_PREDICTION,
};
export const STATES_CONTENT: StatesContent = EMPTY_STATES;
export const HELP_CONTENT: HelpContent = EMPTY_HELP;
export const NOTES_CONTENT: NotesContent = EMPTY_NOTES;

export function GLOSS_TEXT(text: string, seen: Set<string>): GlossNode[] {
  return [{ type: "text", text }];
}

export function getCatalogSummary() {
  return { screens: 0, steps: 18, areas: 18, actions: 3, verifiers: 40 };
}
