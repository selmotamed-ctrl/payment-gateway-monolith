// Authored step content registry (v3.2).
// Chapter 1 and the timeout drill (act09-s02) were authored in WP-04; later writing work packages
// extend STEP_CONTENT. The plan §5 bullets are internal coverage notes and are never rendered.
import type { StepContent } from "../types.ts";
import { CHAPTER1_CONTENT } from "./chapter1.ts";
import { ACT09_S02_CONTENT } from "./act09-s02.ts";

export const STEP_CONTENT: Record<string, StepContent> = {
  ...CHAPTER1_CONTENT,
  "act09-s02": ACT09_S02_CONTENT,
};

export function getStepContent(stepId: string): StepContent | null {
  return STEP_CONTENT[stepId] ?? null;
}

/** Test helper: all authored step ids in canonical path order. */
export function authoredStepIds(): string[] {
  return Object.keys(STEP_CONTENT);
}
