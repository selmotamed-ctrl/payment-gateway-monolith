import { ACTS_01_04 } from "./acts-01-04.ts";
import { ACTS_05_06 } from "./acts-05-06.ts";
import { ACT_07_INTEGRATION } from "./act-07-integration.ts";
import { ACTS_08_11 } from "./acts-08-11.ts";
import { ACTS_12_15 } from "./acts-12-15.ts";
import { ACT_16_EVOLUTION } from "./act-16-evolution.ts";
import { ACTS_17_18 } from "./acts-17-18.ts";
import {
  DATA_LAB_ACTIONS,
  EVOLUTION_COVERAGE,
  KNOWN_BUGS,
  PORTAL_ROUTE_COVERAGE,
  RUST_DEVIATIONS,
  SAFEGUARD_COVERAGE,
  TRANSCRIPT_COVERAGE,
  WORKER_COVERAGE,
} from "./coverage.ts";
import type {
  DataLabAction,
  StoryAct,
  UatCatalogSummary,
  UatStep,
} from "./types.ts";

export * from "./types.ts";
export { ACTS_01_04 } from "./acts-01-04.ts";
export { ACTS_05_06 } from "./acts-05-06.ts";
export { ACT_07_INTEGRATION } from "./act-07-integration.ts";
export { ACTS_08_11 } from "./acts-08-11.ts";
export { ACTS_12_15 } from "./acts-12-15.ts";
export { ACT_16_EVOLUTION } from "./act-16-evolution.ts";
export { ACTS_17_18 } from "./acts-17-18.ts";
export {
  DATA_LAB_ACTIONS,
  EVOLUTION_COVERAGE,
  KNOWN_BUGS,
  PORTAL_ROUTE_COVERAGE,
  RUST_DEVIATIONS,
  SAFEGUARD_COVERAGE,
  TRANSCRIPT_COVERAGE,
  WORKER_COVERAGE,
} from "./coverage.ts";

export const STORY_ACTS: StoryAct[] = [
  ...ACTS_01_04,
  ...ACTS_05_06,
  ACT_07_INTEGRATION,
  ...ACTS_08_11,
  ...ACTS_12_15,
  ...ACT_16_EVOLUTION,
  ...ACTS_17_18,
];

export const ALL_STEPS: UatStep[] = STORY_ACTS.flatMap((act) => act.steps);

export const ACT_BY_ID: ReadonlyMap<string, StoryAct> = new Map(
  STORY_ACTS.map((act) => [act.id, act]),
);

export const STEP_BY_ID: ReadonlyMap<string, UatStep> = new Map(
  ALL_STEPS.map((step) => [step.id, step]),
);

export const DATA_ACTION_BY_ID: ReadonlyMap<string, DataLabAction> = new Map(
  DATA_LAB_ACTIONS.map((action) => [action.id, action]),
);

export function getCatalogSummary(): UatCatalogSummary {
  const totalChecks = ALL_STEPS.reduce((sum, step) => sum + step.checks.length, 0);
  const estimatedTotalMinutes = STORY_ACTS.reduce(
    (sum, act) => sum + act.estimatedMinutes,
    0,
  );

  return {
    totalActs: STORY_ACTS.length,
    totalSteps: ALL_STEPS.length,
    totalChecks,
    totalWorkers: WORKER_COVERAGE.length,
    totalTranscripts: TRANSCRIPT_COVERAGE.length,
    totalSafeguards: SAFEGUARD_COVERAGE.length,
    totalRoutes: PORTAL_ROUTE_COVERAGE.length,
    totalKnownBugs: KNOWN_BUGS.length,
    totalRustDeviations: RUST_DEVIATIONS.length,
    totalDataActions: DATA_LAB_ACTIONS.length,
    totalEvolutionFeatures: EVOLUTION_COVERAGE.length,
    estimatedTotalMinutes,
  };
}

export const UAT_CATALOG = {
  acts: STORY_ACTS,
  steps: ALL_STEPS,
  workers: WORKER_COVERAGE,
  transcripts: TRANSCRIPT_COVERAGE,
  safeguards: SAFEGUARD_COVERAGE,
  routes: PORTAL_ROUTE_COVERAGE,
  knownBugs: KNOWN_BUGS,
  rustDeviations: RUST_DEVIATIONS,
  dataActions: DATA_LAB_ACTIONS,
  evolution: EVOLUTION_COVERAGE,
  summary: getCatalogSummary(),
} as const;
