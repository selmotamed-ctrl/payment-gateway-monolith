import type { StepStatus } from "../../../catalog/types.ts";
import type { V3State } from "./api.ts";
import { t } from "./i18n.ts";

const labels: Record<StepStatus, string> = {
  pending: "statusPending",
  passed: "statusPassed",
  failed: "statusFailed",
  in_progress: "statusInProgress",
  blocked: "statusBlocked",
};

export function statusLabel(status: StepStatus): string {
  return t(labels[status]);
}

export function runProgress(state: Pick<V3State, "stepStates">) {
  const saved = new Map(state.stepStates.map(row => [row.stepId, row.status]));
  const stepStatus = (id: string): StepStatus => saved.get(id) ?? "pending";
  function chapterProgress(ids: readonly string[]) {
    const statuses = ids.map(stepStatus);
    const passed = statuses.filter(status => status === "passed").length;
    const status: StepStatus = statuses.includes("failed") ? "failed"
      : statuses.includes("blocked") ? "blocked"
      : statuses.includes("in_progress") ? "in_progress"
      : passed > 0 && passed === ids.length ? "passed" : "pending";
    return { status, passed, total: ids.length };
  }
  return { stepStatus, chapterProgress };
}
