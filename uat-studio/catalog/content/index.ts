// Authored step content registry (v3.2).
// Chapter 1 and the timeout drill (act09-s02) were authored in WP-04; later writing work packages
// extend STEP_CONTENT. The plan §5 bullets are internal coverage notes and are never rendered.
import type { StepContent } from "../types.ts";
import { CHAPTER1_CONTENT } from "./chapter1.ts";
import { ACT09_S02_CONTENT } from "./act09-s02.ts";
import act03S01Markdown from "./act03-s01.md" with { type: "text" };

/** Per-step Markdown prose files, imported at build time. */
export const STEP_MARKDOWN: Record<string, string> = {
  "act03-s01": act03S01Markdown,
};

const act03S01 = CHAPTER1_CONTENT["act03-s01"]!;

export const STEP_CONTENT: Record<string, StepContent> = {
  ...CHAPTER1_CONTENT,
  "act03-s01": { ...act03S01, markdown: act03S01Markdown },
  "act09-s02": ACT09_S02_CONTENT,
};

export function getStepContent(stepId: string): StepContent | null {
  return STEP_CONTENT[stepId] ?? null;
}

/** Raw Markdown prose for a step, when its prose lives in `./<stepId>.md`. */
export function getStepMarkdown(stepId: string): string | null {
  return STEP_MARKDOWN[stepId] ?? null;
}

/** Test helper: all authored step ids in canonical path order. */
export function authoredStepIds(): string[] {
  return Object.keys(STEP_CONTENT);
}
