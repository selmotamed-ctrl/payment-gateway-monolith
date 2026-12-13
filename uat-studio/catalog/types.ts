export type PortalId =
  | "admin-front"
  | "merchant-front"
  | "checkout-front"
  | "fake-rails-front"
  | "companion-app"
  | "cli-backend";

/**
 * Target environment of a UAT run. Every profile exercises the single Rust/ntex
 * stack (`core-rs`, the three edges, `fake-rails-rs`, storage/backup daemons);
 * the TypeScript backend was retired, so there is no TS or hybrid profile.
 */
export type StackProfile = "LOCAL" | "STAGING" | "RELEASE";

export type RustParityStatus =
  | "EXACT"
  | "KNOWN_DEVIATION"
  | "RUST_501_DEFERRED"
  | "CLI_GATE";

export type StepVerdict =
  | "NOT_STARTED"
  | "IN_PROGRESS"
  | "PASSED"
  | "FAILED"
  | "BLOCKED"
  | "RUST_501_EXPECTED"
  | "SKIPPED";

export type CheckKind =
  | "UI_BUTTON"
  | "DIALOG"
  | "ROUTE"
  | "API"
  | "WORKER"
  | "TRANSCRIPT"
  | "INVARIANT"
  | "LINK"
  | "PARITY";

export interface UatSubCheck {
  id: string;
  kind: CheckKind;
  label: string;
  detail: string;
  /** Numbered, concrete step-by-step instructions for a newcomer engineer. */
  howTo?: string[];
  /** Optional copy-pasteable shell or curl command to execute this check. */
  command?: string;
  expectedOutcome: string;
  /**
   * Optional plain-English explanation rendered behind the check's help button.
   * Use it when the label contains infrastructure jargon a newcomer may not know.
   */
  help?: CheckHelp;
}

/**
 * Extra context for a checklist item, shown on demand behind its "Explain" button.
 * Keep the prose newcomer-friendly: define every term the check's label assumes.
 */
export interface CheckHelp {
  /** One short paragraph: what this check is really proving, in plain English. */
  overview: string;
  /** Why the check exists and what failure it is designed to catch. */
  whyItMatters: string;
  /** Definitions of the jargon used by the label or command. */
  keyTerms?: GlossaryTerm[];
  /** How to interpret each interesting line or field in the output. */
  readingTheOutput?: string[];
  /** First triage steps when the check fails, before logging a defect. */
  ifItFails?: string[];
}

export interface GlossaryTerm {
  term: string;
  meaning: string;
}

export interface LearningBrief {
  whyItExists: string;
  underTheHood: string;
  keyInvariants: string[];
  guideRefs: string[];
  academyRefs: string[];
  watchOutFor?: string[];
}

export interface UatStep {
  id: string;
  actId: string;
  sceneTitle: string;
  title: string;
  narrative: string;
  portal: PortalId;
  routePath: string;
  persona: string;
  requiredAuthorities: string[];
  estimatedMinutes: number;
  /** Plain-English prerequisites: what must be running, which account to sign in with, or what tab to open first. */
  beforeYouStart?: string[];
  /** Plain-English definitions of domain or security terms introduced in this scene. */
  glossary?: GlossaryTerm[];
  learning: LearningBrief;
  checks: UatSubCheck[];
  apis: string[];
  workers: string[];
  transcripts: string[];
  safeguardCards: string[];
  dataActionIds: string[];
  rustParity: {
    status: RustParityStatus;
    note: string;
    deviationIds?: string[];
  };
  knownBugIds?: string[];
}

export interface StoryAct {
  id: string;
  number: number;
  title: string;
  subtitle: string;
  chapterTag: string;
  storyPrologue: string;
  storyEpilogue: string;
  personas: string[];
  estimatedMinutes: number;
  steps: UatStep[];
}

export type DataActionCategory =
  | "SANDBOX_API"
  | "FAKE_RAILS"
  | "CLI_SEEDER"
  | "PG_SCOPED_RESET"
  | "VERIFICATION_GATE";

export interface DataLabAction {
  id: string;
  category: DataActionCategory;
  title: string;
  description: string;
  targetPlane: "SANDBOX" | "LIVE" | "FAKE_RAILS" | "BOTH" | "LOCAL_CLI";
  riskLevel: "SAFE" | "MODERATE" | "DESTRUCTIVE";
  requiresConfirmPhrase?: string;
  appendOnlyNote: string;
  relatedActIds: string[];
  previewCommands: string[];
  params?: Array<{
    name: string;
    label: string;
    type: "text" | "select";
    defaultValue?: string;
    placeholder?: string;
    options?: string[];
  }>;
}

export interface WorkerCoverageItem {
  name: string;
  layer: "CORE_BASE" | "CORE_STORAGE" | "CORE_TIMER" | "FAKE_RAILS";
  cadence: string;
  singleton: boolean;
  purpose: string;
  rustStatus: "PORTED" | "PARTIAL_DEVIATION" | "N/A";
  stepIds: string[];
}

export interface TranscriptCoverageItem {
  id: string;
  category: "REPORT_ENGINE" | "GATEWAY_AI_IMPORTER" | "REGULATORY_SCHEMA" | "MIGRATION_PROMPT";
  filenameOrCode: string;
  description: string;
  rustParity: RustParityStatus;
  stepIds: string[];
}

export interface SafeguardCoverageItem {
  cardId: string;
  actionName: string;
  wiredInUi: boolean;
  stepIds: string[];
}

export interface KnownBugItem {
  id: string;
  area: string;
  severity: "HIGH" | "MEDIUM" | "LOW";
  summary: string;
  affectsStacks: "BOTH" | "BACKEND_ONLY" | "FRONTEND_ONLY";
  stepIds: string[];
}

export interface RustDeviationItem {
  id: string;
  category: "DEVIATION" | "RUST_501";
  surface: string;
  summary: string;
  stepIds: string[];
}

export interface PortalRouteCoverageItem {
  portal: PortalId;
  route: string;
  screenName: string;
  stepIds: string[];
}

/** Evolution v2 (Track E) feature → surfaces → covering story steps. */
export interface EvolutionCoverageItem {
  id: string;
  feature: string;
  surfaces: string[];
  apis: string[];
  verification: string;
  stepIds: string[];
  dataActionIds: string[];
}

export interface UatCatalogSummary {
  totalActs: number;
  totalSteps: number;
  totalChecks: number;
  totalWorkers: number;
  totalTranscripts: number;
  totalSafeguards: number;
  totalRoutes: number;
  totalKnownBugs: number;
  totalRustDeviations: number;
  totalDataActions: number;
  totalEvolutionFeatures: number;
  estimatedTotalMinutes: number;
}
