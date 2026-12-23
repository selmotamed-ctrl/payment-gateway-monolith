export type FactKey = "where" | "do" | "enter" | "see" | "meaning" | "ifNot";
export type Facts = Record<FactKey, string>;
export type VerificationStatus = "PASSED" | "FAILED" | "BLOCKED" | "NOT_VERIFIED";
export interface VerificationResult {
  checkId: string; status: VerificationStatus; observed: string[]; expected: string[];
  reason: string | null; fixHint: string | null; checkedAt: string;
  evidence: Array<{label: string; target: string; httpStatus: number | null; summary: string}>;
}
export interface VerifierSpec {
  checkId: string; params: string[]; requiredParams: string[]; expected: string[];
  failedReason: string; failedFixHint: string;
  notVerifiedReason?: string; notVerifiedFixHint?: string;
}
export interface Fold { key: "howItWorks" | "proof"; title: string; body: string; }
export interface Prediction { question: string; options: string[]; answer: string; note: string; }
export interface ActionBlock {
  id: string;                 // case-a-1..7, case-b-0..4, a13-1..6
  title: string;
  plate: string | null;       // named plate for case-a-1..7 / a13-1..6; null for case-b-0
  facts: Facts;               // all six non-empty
  folds: Fold[];              // exactly two: key howItWorks + proof, titles How it works / Proof
  obstacles: string[];        // authored obstacles for this action (may be empty for pure step)
  verifierIds: string[];
}
export interface AreaPage {
  id: string;                 // A01..A18
  path: string;               // /areas/A01 .. /areas/A18
  wallName: string;           // canonical name after "A01 — " with the heading's trailing parenthetical scope descriptor removed; equals the area-A01 title in data/steps.md after the id
  title: string;              // exact `${id} — ${wallName}`; equals data/steps.md area-A01 Title (exact)
  wallCaption: string;        // exact from data/steps.md
  redTag: string;
  missingPart: string;
  wallPicture: string;
  surface: string;            // What this part does and how it connects
  firstAction: ActionBlock;   // id `area-aXX-first`, six facts, two folds
  folds: Fold[];              // two folds for the area page (the action's folds are the same two)
  strain: string;             // Where the wall strains
  related: Array<{label: string; href: string}>;
  verifierIds: string[];      // A01–A12/A14–A18: [area-aXX-...]; A13: six a13-* ids
}
export interface Term { term: string; short: string; full: string; ref: string; }
export interface Recipe { id: string; title: string; facts: Facts; }
export interface DataLabActionMeta {
  id: "prepare-case-a" | "reset-case-a" | "find-case-b";
  title: string; plane: string; mutates: boolean; risk: string;
  confirmPhrase: string | null; description: string; replaces: string[];
}
export interface ScreenMeta { id: string; path: string; title: string; wallCaption: string; nextPath: string | null; }
export interface HomeContent {
  eyebrow: string; h1: string; lead: string; primaryCta: string; secondaryCtas: string[];
  legend: string[]; sectionHeadings: string[]; everydayPayment: string[]; howItWorks: string; proof: string;
  whoStandsWhere: Array<{who: string; window: string; sees: string}>; whoStandsWhereNote: string;
  promises: Array<{heading: string; pain: string[]; parts: string; links: Array<{label: string; href: string}>}>;
  wallIntro: string; wallGroups: Array<{heading: string; areas: string[]}>;
  startSection: Array<{label: string; href: string; body: string}>;
  limits: string[]; states: {empty: string; loading: string};
}
export interface StatesContent {
  h1: string; lead: string;
  statusLines: string[];
  states: Array<{label: string; meaning: string; advice: string}>;
  wording: Array<{text: string; fix: string}>;
  moneyDefectRule: string;
}
export interface HelpContent {
  h1: string;
  sections: Array<{title: string; body: string}>;
}
export interface NotesContent {
  h1: string; purpose: string;
  sections: Array<{title: string; lines: string[]}>;
}
export interface GlossNode { type: "text" | "term"; text: string; term?: Term; glossed?: boolean; }
