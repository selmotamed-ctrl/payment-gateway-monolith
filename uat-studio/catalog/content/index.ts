// Authored step content registry (v3.2).
// Chapter 1 and the timeout drill (act09-s02) were authored in WP-04 and migrated to
// per-step Markdown in WP-04P Phase 2. Later writing work packages extend STEP_CONTENT.
// The plan §5 bullets are internal coverage notes and are never rendered.
import type { StepContent } from "../types.ts";
import { CHAPTER1_CONTENT } from "./chapter1.ts";
import { ACT09_S02_CONTENT } from "./act09-s02.ts";
import act01S01Markdown from "./act01-s01.md" with { type: "text" };
import act01S02Markdown from "./act01-s02.md" with { type: "text" };
import act03S01Markdown from "./act03-s01.md" with { type: "text" };
import act07S02Markdown from "./act07-s02.md" with { type: "text" };
import act07S08Markdown from "./act07-s08.md" with { type: "text" };
import act01S03Markdown from "./act01-s03.md" with { type: "text" };
import act09S02Markdown from "./act09-s02.md" with { type: "text" };

/** Per-step Markdown prose files, imported at build time. */
export const STEP_MARKDOWN: Record<string, string> = {
  "act01-s01": act01S01Markdown,
  "act01-s02": act01S02Markdown,
  "act03-s01": act03S01Markdown,
  "act07-s02": act07S02Markdown,
  "act07-s08": act07S08Markdown,
  "act01-s03": act01S03Markdown,
  "act09-s02": act09S02Markdown,
};

function withMarkdown(content: StepContent, markdown: string): StepContent {
  return { ...content, markdown };
}

export const STEP_CONTENT: Record<string, StepContent> = {
  ...CHAPTER1_CONTENT,
  "act01-s01": withMarkdown(CHAPTER1_CONTENT["act01-s01"]!, act01S01Markdown),
  "act01-s02": withMarkdown(CHAPTER1_CONTENT["act01-s02"]!, act01S02Markdown),
  "act03-s01": withMarkdown(CHAPTER1_CONTENT["act03-s01"]!, act03S01Markdown),
  "act07-s02": withMarkdown(CHAPTER1_CONTENT["act07-s02"]!, act07S02Markdown),
  "act07-s08": withMarkdown(CHAPTER1_CONTENT["act07-s08"]!, act07S08Markdown),
  "act01-s03": withMarkdown(CHAPTER1_CONTENT["act01-s03"]!, act01S03Markdown),
  "act09-s02": withMarkdown(ACT09_S02_CONTENT, act09S02Markdown),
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
