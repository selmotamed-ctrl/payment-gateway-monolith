// Authored step content registry (v3.2).
// Filled progressively by writing work packages; the plan §5 bullets are never rendered.
import type { StepContent } from "../types.ts";

export const STEP_CONTENT: Record<string, StepContent> = {};

export function getStepContent(stepId: string): StepContent | null {
  return STEP_CONTENT[stepId] ?? null;
}
