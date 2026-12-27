import { expect, test } from "bun:test";
import type { StepStatus } from "../catalog/types.ts";
import { runProgress } from "../web/src/v3/progress.ts";

test("chapter labels reflect the active run and prioritize failures over partial progress", () => {
  const steps = ["a", "b", "c"];
  function chapter(...statuses: StepStatus[]) {
    const stepStates = statuses.map((status, index) => ({
      runId: "run", stepId: steps[index]!, status, notes: "", updatedAt: "",
    }));
    return runProgress({ stepStates }).chapterProgress(steps);
  }
  expect(chapter()).toEqual({ status: "pending", passed: 0, total: 3 });
  expect(chapter("passed", "pending")).toEqual({ status: "pending", passed: 1, total: 3 });
  expect(chapter("passed", "in_progress").status).toBe("in_progress");
  expect(chapter("in_progress", "blocked", "passed").status).toBe("blocked");
  expect(chapter("blocked", "passed", "failed").status).toBe("failed");
  expect(chapter("passed", "passed", "passed")).toEqual({ status: "passed", passed: 3, total: 3 });
});
