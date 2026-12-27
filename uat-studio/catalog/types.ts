// UAT Studio v3.2 catalog types.
// Pure data contracts consumed by the server, content gates and the browser UI.

export type RunMode = "LOCAL" | "STAGING" | "PRE-PROD-RC";

export type StepShape =
  | "Money Trace"
  | "Form Walkthrough"
  | "Fault & Chaos Drill"
  | "Dashboard Audit"
  | "Command Runbook"
  | "Investigation";

export const STEP_STATUSES = ["pending", "in_progress", "passed", "failed", "blocked"] as const;
export type StepStatus = typeof STEP_STATUSES[number];

export function isStepStatus(value: unknown): value is StepStatus {
  return STEP_STATUSES.some(status => status === value);
}

export type VerificationStatus = "PASSED" | "FAILED" | "BLOCKED" | "NOT_VERIFIED";

export interface VerificationEvidence {
  label: string;
  target: string;
  httpStatus: number | null;
  summary: string;
}

export interface VerificationResult {
  checkId: string;
  status: VerificationStatus;
  observed: string[];
  expected: string[];
  reason: string | null;
  fixHint: string | null;
  checkedAt: string;
  evidence: VerificationEvidence[];
}

export interface ChapterMeta {
  id: string;
  number: number;
  title: string;
  question: string;
  stepIds: string[];
}

export interface StepMeta {
  id: string;
  chapterId: string;
  chapterNumber: number;
  orderInChapter: number;
  orderOverall: number;
  title: string;
  path: string;
  chapterTitle: string;
  /** Internal authoring coverage note from plan §5; never rendered as UI text. */
  coverageNote: string;
}

export type StepBlock =
  | { kind: "paragraph"; text: string }
  | { kind: "bullets"; items: string[] }
  | { kind: "numbered"; start?: number; items: string[] }
  | { kind: "callout"; tone: "info" | "warning" | "success" | "danger"; title?: string; text: string }
  | { kind: "facts"; items: Array<{ label: string; value: string }> }
  | { kind: "code"; language?: string; label?: string; text: string }
  | { kind: "table"; caption?: string; headers: string[]; rows: string[][] }
  | { kind: "terms"; termIds: string[] };

export interface DataLabReference {
  actionId: string;
  /** Short visible label; must match the action title in DATA_LAB_CATALOG. */
  label: string;
  note?: string;
}

export interface StepCheck {
  id: string;
  kind: "system" | "tester" | "command";
  label: string;
  description?: string;
  /** System verifier check id (for kind=system). */
  verifierId?: string;
  /** Command to run or the read-only runner id (for kind=command). */
  command?: string;
  /** Expected output / pass condition shown to the tester. */
  expected?: string;
}

export interface TesterConfirmation {
  id: string;
  label: string;
}

export interface FailureHint {
  symptom: string;
  fix: string;
}

export interface EngineeringReference {
  title: string;
  lines: string[];
}

export interface StepContent {
  shape: StepShape;
  estimatedMinutes?: number;
  /** Markdown prose imported from `./<stepId>.md` (What you'll do, Before you start, tables, stages, details). */
  markdown?: string;
  /** Typed term ids for the Key terms card. Replaces the legacy walkthrough terms block. */
  termIds?: string[];
  /** Legacy typed prose blocks for steps not yet moved to per-step `.md` prose. */
  whatThisIs?: string;
  whyItMatters?: string;
  setupByHand?: StepBlock[];
  /** Step-specific guidance shown before shortcuts, e.g. when the only action is destructive cleanup. */
  dataLabGuidance?: string;
  optionalDataLab: DataLabReference[];
  walkthrough?: StepBlock[];
  behindTheScenes: string[];
  checks: StepCheck[];
  confirmations: TesterConfirmation[];
  failureHints: FailureHint[];
  engineeringReference: EngineeringReference;
}

export interface StepDefinition extends StepMeta {
  content: StepContent | null;
}

export interface GlossaryTerm {
  id: string;
  term: string;
  aliases?: string[];
  short: string;
  full: string;
  category: string;
  /** The first step in path order where the term is explained before use. */
  introducedIn?: string;
}

export interface Recipe {
  id: string;
  title: string;
  purpose: string;
  whenToUse: string;
  steps: string[];
  notes: string[];
  relatedStepIds: string[];
}

export type DataLabCategory =
  | "Sandbox API"
  | "Fake Rails"
  | "CLI seeder & sync"
  | "Scoped PostgreSQL reset"
  | "Time-shift helper"
  | "Live read-only";

export type DataLabRisk = "Read-only" | "Low" | "Moderate" | "Destructive";

export interface DataLabParam {
  name: string;
  label: string;
  type: "text" | "select" | "boolean";
  required?: boolean;
  defaultValue?: string;
  options?: string[];
  placeholder?: string;
  help?: string;
}

export interface DataLabActionMeta {
  id: string;
  title: string;
  category: DataLabCategory;
  plane: "Sandbox" | "Live (read-only)";
  mutates: boolean;
  risk: DataLabRisk;
  confirmPhrase: string | null;
  description: string;
  cleanup: string;
  params: DataLabParam[];
  replaces?: string[];
  /** Related chapters/steps for the optional Data Lab shortcut. */
  stepIds: string[];
}

export interface DataLabAction extends DataLabActionMeta {
  preflight?: string;
}

export interface VerificationRunnerMeta {
  id: string;
  title: string;
  description: string;
  plane: "Local read-only" | "Test server read-only" | "Test server controlled";
  mutates: boolean;
  confirmPhrase: string | null;
  command: string;
  cwd: string;
  prerequisites: string[];
  stepIds: string[];
  /** Whether the command requires database env; never expose secrets to browser. */
  requiredEnv: string[];
  produces: string;
}

export type CoverageCategory =
  | "pages-routes"
  | "dialogs-forms"
  | "binaries"
  | "cli-groups"
  | "crates"
  | "workers-loops"
  | "providers-modes"
  | "transcripts-cbl"
  | "evolution-v2"
  | "data-lab"
  | "verification-runners"
  | "failure-paths";

export interface CoverageTab {
  id: CoverageCategory;
  label: string;
  shortLabel: string;
  description: string;
  /** Plan §8 headline count where one exists; actual items may be larger after WP-00 audit. */
  planClaim?: string;
}

export interface CoverageItem {
  id: string;
  category: CoverageCategory;
  /** Visible name; exact label content gates should find in the mapped step text. */
  label: string;
  detail?: string;
  portal?: string;
  sourceRef?: string;
  stepIds: string[];
  tags?: string[];
}

export interface CoverageSummary {
  total: number;
  mapped: number;
  unmapped: number;
  byCategory: Record<CoverageCategory, number>;
}

export type DefectSeverity = "LOW" | "MEDIUM" | "HIGH" | "CRITICAL";
export type DefectStatus = "OPEN" | "TRIAGED" | "FIXED" | "WONTFIX";
