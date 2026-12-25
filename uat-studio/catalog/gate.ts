// Shared Go-Live gate calculation (Home, Sign-Off and server exports).
// A step is gate-verified only when it is manually marked passed, every required
// Check Now system check has a latest PASSED result in the active run, and every
// required tester confirmation checkbox is checked.
import { STEPS } from "./path.ts";
import { getStepContent } from "./content/index.ts";
import type { StepStatus, VerificationStatus } from "./types.ts";

export interface GateStateInput {
  stepStates: Array<{ stepId: string; status: StepStatus }>;
  checks: Array<{ stepId: string; checkId: string; status: VerificationStatus; checkedAt?: string }>;
  confirmations: Array<{ stepId: string; confirmationId: string; checked: boolean }>;
  defects: Array<{ status: string }>;
}

export interface GateStepState {
  stepId: string;
  authored: boolean;
  passed: boolean;
  verified: boolean;
  missingChecks: string[];
  missingConfirmations: string[];
}

export interface GateSummary {
  totalSteps: number;
  authoredSteps: number;
  passedSteps: number;
  verifiedSteps: number;
  totalSystemChecks: number;
  passedSystemChecks: number;
  totalConfirmations: number;
  checkedConfirmations: number;
  openDefects: number;
  ready: boolean;
  steps: GateStepState[];
}

export function computeGateSummary(input: GateStateInput): GateSummary {
  const statusByStep = new Map<string, StepStatus>();
  for (const row of input.stepStates) statusByStep.set(row.stepId, row.status);

  const latestCheck = new Map<string, VerificationStatus>();
  const latestStamp = new Map<string, string>();
  for (const row of input.checks) {
    const key = `${row.stepId}::${row.checkId}`;
    const stamp = row.checkedAt ?? "";
    // Callers pass store rows newest-first; keep the chronologically newest result.
    if (!latestCheck.has(key)) {
      latestCheck.set(key, row.status);
      latestStamp.set(key, stamp);
    } else {
      const current = latestStamp.get(key) ?? "";
      if (stamp > current) {
        latestCheck.set(key, row.status);
        latestStamp.set(key, stamp);
      }
    }
  }

  const confirmations = new Set<string>();
  for (const row of input.confirmations) {
    if (row.checked) confirmations.add(`${row.stepId}::${row.confirmationId}`);
  }

  const steps: GateStepState[] = [];
  let authoredSteps = 0;
  let passedSteps = 0;
  let verifiedSteps = 0;
  let totalSystemChecks = 0;
  let passedSystemChecks = 0;
  let totalConfirmations = 0;
  let checkedConfirmations = 0;

  for (const step of STEPS) {
    const content = getStepContent(step.id);
    const authored = content !== null;
    if (authored) authoredSteps += 1;
    const status = statusByStep.get(step.id) ?? "not_started";
    const passed = status === "passed";
    if (passed) passedSteps += 1;

    const requiredChecks = content
      ? content.checks
          .filter((check) => check.kind === "system")
          .map((check) => check.verifierId ?? check.id)
      : [];
    const requiredConfirmations = content
      ? [
          ...content.confirmations.map((confirmation) => confirmation.id),
          ...content.checks.filter((check) => check.kind !== "system").map((check) => check.id),
        ]
      : [];

    const missingChecks = requiredChecks.filter(
      (checkId) => latestCheck.get(`${step.id}::${checkId}`) !== "PASSED",
    );
    const missingConfirmations = requiredConfirmations.filter(
      (confirmationId) => !confirmations.has(`${step.id}::${confirmationId}`),
    );

    totalSystemChecks += requiredChecks.length;
    passedSystemChecks += requiredChecks.length - missingChecks.length;
    totalConfirmations += requiredConfirmations.length;
    checkedConfirmations += requiredConfirmations.length - missingConfirmations.length;

    const verified =
      authored && passed && missingChecks.length === 0 && missingConfirmations.length === 0;
    if (verified) verifiedSteps += 1;
    steps.push({ stepId: step.id, authored, passed, verified, missingChecks, missingConfirmations });
  }

  const openDefects = input.defects.filter((defect) => defect.status === "OPEN").length;
  const ready =
    authoredSteps === STEPS.length &&
    verifiedSteps === STEPS.length &&
    passedSystemChecks === totalSystemChecks &&
    checkedConfirmations === totalConfirmations &&
    openDefects === 0;

  return {
    totalSteps: STEPS.length,
    authoredSteps,
    passedSteps,
    verifiedSteps,
    totalSystemChecks,
    passedSystemChecks,
    totalConfirmations,
    checkedConfirmations,
    openDefects,
    ready,
    steps,
  };
}
