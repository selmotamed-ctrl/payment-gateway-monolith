import {
  ALL_STEPS,
  KNOWN_BUGS,
  PORTAL_ROUTE_COVERAGE,
  RUST_DEVIATIONS,
  SAFEGUARD_COVERAGE,
  STORY_ACTS,
  TRANSCRIPT_COVERAGE,
  WORKER_COVERAGE,
} from "../catalog/index.ts";
import type {
  KnownBugItem,
  PortalRouteCoverageItem,
  RustDeviationItem,
  RustParityStatus,
  SafeguardCoverageItem,
  StepVerdict,
  TranscriptCoverageItem,
  UatStep,
  WorkerCoverageItem,
} from "../catalog/types.ts";
import type {
  DefectRecord,
  DefectSeverity,
  StepResultRecord,
  UatRun,
  UatStore,
} from "./db.ts";

export interface VerdictCounts {
  totalSteps: number;
  completedSteps: number;
  completionPercent: number;
  passRatePercent: number;
  passed: number;
  failed: number;
  blocked: number;
  rust501Expected: number;
  skipped: number;
  inProgress: number;
  notStarted: number;
}

export interface ActMetrics extends VerdictCounts {
  actId: string;
  number: number;
  title: string;
  chapterTag: string;
  totalChecks: number;
  checkedChecks: number;
  checkCompletionPercent: number;
  defectCount: number;
}

export type CoverageLiveStatus =
  | "COVERED_PASS"
  | "HAS_FAILURE"
  | "BLOCKED"
  | "IN_PROGRESS"
  | "NOT_STARTED";

export interface CoverageItemMetrics {
  linkedSteps: number;
  passed: number;
  failed: number;
  blocked: number;
  rust501Expected: number;
  inProgress: number;
  notStarted: number;
  status: CoverageLiveStatus;
}

export interface CoverageMatrixSummary {
  total: number;
  coveredPass: number;
  hasFailure: number;
  blocked: number;
  inProgress: number;
  notStarted: number;
}

export interface LiveCoverageSnapshot {
  workers: {
    summary: CoverageMatrixSummary;
    items: Array<WorkerCoverageItem & { live: CoverageItemMetrics }>;
  };
  routes: {
    summary: CoverageMatrixSummary;
    items: Array<PortalRouteCoverageItem & { live: CoverageItemMetrics }>;
  };
  transcripts: {
    summary: CoverageMatrixSummary;
    items: Array<TranscriptCoverageItem & { live: CoverageItemMetrics }>;
  };
  safeguards: {
    summary: CoverageMatrixSummary;
    items: Array<SafeguardCoverageItem & { live: CoverageItemMetrics }>;
  };
  knownBugs: {
    summary: CoverageMatrixSummary;
    items: Array<KnownBugItem & { live: CoverageItemMetrics }>;
  };
  rustDeviations: {
    summary: CoverageMatrixSummary;
    items: Array<RustDeviationItem & { live: CoverageItemMetrics }>;
  };
}

export interface RunMetrics {
  runId: string;
  overall: VerdictCounts;
  checks: {
    totalChecks: number;
    checkedChecks: number;
    completionPercent: number;
  };
  defects: {
    total: number;
    open: number;
    bySeverity: Record<DefectSeverity, number>;
    openBySeverity: Record<DefectSeverity, number>;
  };
  acts: ActMetrics[];
  coverage: LiveCoverageSnapshot;
}

export type ParityClassification =
  | "MATCH_PASS"
  | "BOTH_PENDING"
  | "REGRESSION_IN_B"
  | "FIXED_IN_B"
  | "EXPECTED_RUST_501"
  | "KNOWN_DEVIATION_DIFF"
  | "MISMATCH";

export interface ParityDiffRow {
  stepId: string;
  actId: string;
  actNumber: number;
  actTitle: string;
  stepTitle: string;
  portal: string;
  routePath: string;
  expectedRustParity: RustParityStatus;
  rustParityNote: string;
  verdictA: StepVerdict;
  verdictB: StepVerdict;
  notesA: string;
  notesB: string;
  observedStatusA: string;
  observedStatusB: string;
  classification: ParityClassification;
}

export interface ParityComparisonReport {
  generatedAt: string;
  runA: UatRun;
  runB: UatRun;
  summaryCounts: {
    totalSteps: number;
    matchPass: number;
    bothPending: number;
    regressionInB: number;
    fixedInB: number;
    expectedRust501: number;
    knownDeviationDiff: number;
    mismatch: number;
  };
  rows: ParityDiffRow[];
}

function roundPercent(numerator: number, denominator: number): number {
  if (denominator <= 0) return 0;
  return Math.round((numerator / denominator) * 1000) / 10;
}

function emptyVerdictCounts(totalSteps: number): VerdictCounts {
  return {
    totalSteps,
    completedSteps: 0,
    completionPercent: 0,
    passRatePercent: 0,
    passed: 0,
    failed: 0,
    blocked: 0,
    rust501Expected: 0,
    skipped: 0,
    inProgress: 0,
    notStarted: 0,
  };
}

function accumulateVerdict(counts: VerdictCounts, verdict: StepVerdict): void {
  switch (verdict) {
    case "PASSED":
      counts.passed += 1;
      counts.completedSteps += 1;
      break;
    case "FAILED":
      counts.failed += 1;
      counts.completedSteps += 1;
      break;
    case "BLOCKED":
      counts.blocked += 1;
      counts.completedSteps += 1;
      break;
    case "RUST_501_EXPECTED":
      counts.rust501Expected += 1;
      counts.completedSteps += 1;
      break;
    case "SKIPPED":
      counts.skipped += 1;
      counts.completedSteps += 1;
      break;
    case "IN_PROGRESS":
      counts.inProgress += 1;
      break;
    case "NOT_STARTED":
    default:
      counts.notStarted += 1;
      break;
  }
}

function finalizeVerdictCounts(counts: VerdictCounts): VerdictCounts {
  counts.completionPercent = roundPercent(counts.completedSteps, counts.totalSteps);
  counts.passRatePercent = roundPercent(
    counts.passed + counts.rust501Expected,
    counts.totalSteps,
  );
  return counts;
}

function computeCoverageItem(
  stepIds: string[],
  verdictByStep: Map<string, StepVerdict>,
): CoverageItemMetrics {
  let passed = 0;
  let failed = 0;
  let blocked = 0;
  let rust501Expected = 0;
  let inProgress = 0;
  let notStarted = 0;

  for (const stepId of stepIds) {
    const v = verdictByStep.get(stepId) ?? "NOT_STARTED";
    if (v === "PASSED") passed += 1;
    else if (v === "FAILED") failed += 1;
    else if (v === "BLOCKED") blocked += 1;
    else if (v === "RUST_501_EXPECTED") rust501Expected += 1;
    else if (v === "IN_PROGRESS") inProgress += 1;
    else if (v === "SKIPPED") passed += 1;
    else notStarted += 1;
  }

  let status: CoverageLiveStatus = "NOT_STARTED";
  if (stepIds.length > 0) {
    if (failed > 0) {
      status = "HAS_FAILURE";
    } else if (blocked > 0) {
      status = "BLOCKED";
    } else if (passed + rust501Expected === stepIds.length) {
      status = "COVERED_PASS";
    } else if (passed + rust501Expected + inProgress > 0) {
      status = "IN_PROGRESS";
    } else {
      status = "NOT_STARTED";
    }
  }

  return {
    linkedSteps: stepIds.length,
    passed,
    failed,
    blocked,
    rust501Expected,
    inProgress,
    notStarted,
    status,
  };
}

function buildCoverageGroup<T extends { stepIds: string[] }>(
  items: T[],
  verdictByStep: Map<string, StepVerdict>,
): { summary: CoverageMatrixSummary; items: Array<T & { live: CoverageItemMetrics }> } {
  const summary: CoverageMatrixSummary = {
    total: items.length,
    coveredPass: 0,
    hasFailure: 0,
    blocked: 0,
    inProgress: 0,
    notStarted: 0,
  };

  const enriched = items.map((item) => {
    const live = computeCoverageItem(item.stepIds, verdictByStep);
    if (live.status === "COVERED_PASS") summary.coveredPass += 1;
    else if (live.status === "HAS_FAILURE") summary.hasFailure += 1;
    else if (live.status === "BLOCKED") summary.blocked += 1;
    else if (live.status === "IN_PROGRESS") summary.inProgress += 1;
    else summary.notStarted += 1;
    return { ...item, live };
  });

  return { summary, items: enriched };
}

export function computeRunMetrics(store: UatStore, runId: string): RunMetrics {
  const stepResults = store.listStepResults(runId);
  const checkResults = store.listCheckResults(runId);
  const defects = store.listDefects(runId);

  const verdictByStep = new Map<string, StepVerdict>();
  for (const sr of stepResults) {
    verdictByStep.set(sr.stepId, sr.verdict);
  }

  const checkedSet = new Set<string>();
  for (const cr of checkResults) {
    if (cr.checked) {
      checkedSet.add(`${cr.stepId}::${cr.checkId}`);
    }
  }

  const defectsByStep = new Map<string, number>();
  const bySeverity: Record<DefectSeverity, number> = {
    CRITICAL: 0,
    HIGH: 0,
    MEDIUM: 0,
    LOW: 0,
  };
  const openBySeverity: Record<DefectSeverity, number> = {
    CRITICAL: 0,
    HIGH: 0,
    MEDIUM: 0,
    LOW: 0,
  };
  let openDefects = 0;

  for (const d of defects) {
    bySeverity[d.severity] += 1;
    if (d.status === "OPEN" || d.status === "IN_PROGRESS") {
      openDefects += 1;
      openBySeverity[d.severity] += 1;
    }
    if (d.stepId) {
      defectsByStep.set(d.stepId, (defectsByStep.get(d.stepId) ?? 0) + 1);
    }
  }

  const overall = emptyVerdictCounts(ALL_STEPS.length);
  let totalChecks = 0;
  let checkedChecks = 0;

  const acts: ActMetrics[] = STORY_ACTS.map((act) => {
    const actCounts = emptyVerdictCounts(act.steps.length);
    let actTotalChecks = 0;
    let actCheckedChecks = 0;
    let actDefects = 0;

    for (const step of act.steps) {
      const verdict = verdictByStep.get(step.id) ?? "NOT_STARTED";
      accumulateVerdict(actCounts, verdict);
      accumulateVerdict(overall, verdict);

      for (const chk of step.checks) {
        actTotalChecks += 1;
        totalChecks += 1;
        if (checkedSet.has(`${step.id}::${chk.id}`)) {
          actCheckedChecks += 1;
          checkedChecks += 1;
        }
      }

      actDefects += defectsByStep.get(step.id) ?? 0;
    }

    finalizeVerdictCounts(actCounts);

    return {
      ...actCounts,
      actId: act.id,
      number: act.number,
      title: act.title,
      chapterTag: act.chapterTag,
      totalChecks: actTotalChecks,
      checkedChecks: actCheckedChecks,
      checkCompletionPercent: roundPercent(actCheckedChecks, actTotalChecks),
      defectCount: actDefects,
    };
  });

  finalizeVerdictCounts(overall);

  const coverage: LiveCoverageSnapshot = {
    workers: buildCoverageGroup(WORKER_COVERAGE, verdictByStep),
    routes: buildCoverageGroup(PORTAL_ROUTE_COVERAGE, verdictByStep),
    transcripts: buildCoverageGroup(TRANSCRIPT_COVERAGE, verdictByStep),
    safeguards: buildCoverageGroup(SAFEGUARD_COVERAGE, verdictByStep),
    knownBugs: buildCoverageGroup(KNOWN_BUGS, verdictByStep),
    rustDeviations: buildCoverageGroup(RUST_DEVIATIONS, verdictByStep),
  };

  return {
    runId,
    overall,
    checks: {
      totalChecks,
      checkedChecks,
      completionPercent: roundPercent(checkedChecks, totalChecks),
    },
    defects: {
      total: defects.length,
      open: openDefects,
      bySeverity,
      openBySeverity,
    },
    acts,
    coverage,
  };
}

// ── Run Comparison (baseline vs candidate) ────────────────────────────────────────────────────────

function isPendingVerdict(v: StepVerdict): boolean {
  return v === "NOT_STARTED" || v === "IN_PROGRESS";
}

function classifyStepParity(
  step: UatStep,
  verdictA: StepVerdict,
  verdictB: StepVerdict,
): ParityClassification {
  if (verdictA === "PASSED" && verdictB === "PASSED") {
    return "MATCH_PASS";
  }

  if (isPendingVerdict(verdictA) && isPendingVerdict(verdictB)) {
    return "BOTH_PENDING";
  }

  if (
    verdictB === "RUST_501_EXPECTED" ||
    verdictA === "RUST_501_EXPECTED" ||
    (step.rustParity.status === "RUST_501_DEFERRED" &&
      verdictA === "PASSED" &&
      verdictB === "SKIPPED")
  ) {
    return "EXPECTED_RUST_501";
  }

  if (
    step.rustParity.status === "KNOWN_DEVIATION" &&
    verdictA !== verdictB &&
    !isPendingVerdict(verdictA) &&
    !isPendingVerdict(verdictB)
  ) {
    return "KNOWN_DEVIATION_DIFF";
  }

  if (verdictA === "PASSED" && (verdictB === "FAILED" || verdictB === "BLOCKED")) {
    return "REGRESSION_IN_B";
  }

  if ((verdictA === "FAILED" || verdictA === "BLOCKED") && verdictB === "PASSED") {
    return "FIXED_IN_B";
  }

  return "MISMATCH";
}

export function compareRunsParity(
  store: UatStore,
  runAId: string,
  runBId: string,
): ParityComparisonReport | null {
  const runA = store.getRun(runAId);
  const runB = store.getRun(runBId);
  if (!runA || !runB) return null;

  const mapA = new Map<string, StepResultRecord>();
  for (const r of store.listStepResults(runAId)) mapA.set(r.stepId, r);

  const mapB = new Map<string, StepResultRecord>();
  for (const r of store.listStepResults(runBId)) mapB.set(r.stepId, r);

  const actMeta = new Map<string, { number: number; title: string }>();
  for (const act of STORY_ACTS) {
    actMeta.set(act.id, { number: act.number, title: act.title });
  }

  const summaryCounts = {
    totalSteps: ALL_STEPS.length,
    matchPass: 0,
    bothPending: 0,
    regressionInB: 0,
    fixedInB: 0,
    expectedRust501: 0,
    knownDeviationDiff: 0,
    mismatch: 0,
  };

  const rows: ParityDiffRow[] = ALL_STEPS.map((step) => {
    const recA = mapA.get(step.id);
    const recB = mapB.get(step.id);
    const verdictA: StepVerdict = recA?.verdict ?? "NOT_STARTED";
    const verdictB: StepVerdict = recB?.verdict ?? "NOT_STARTED";
    const classification = classifyStepParity(step, verdictA, verdictB);

    switch (classification) {
      case "MATCH_PASS":
        summaryCounts.matchPass += 1;
        break;
      case "BOTH_PENDING":
        summaryCounts.bothPending += 1;
        break;
      case "REGRESSION_IN_B":
        summaryCounts.regressionInB += 1;
        break;
      case "FIXED_IN_B":
        summaryCounts.fixedInB += 1;
        break;
      case "EXPECTED_RUST_501":
        summaryCounts.expectedRust501 += 1;
        break;
      case "KNOWN_DEVIATION_DIFF":
        summaryCounts.knownDeviationDiff += 1;
        break;
      case "MISMATCH":
        summaryCounts.mismatch += 1;
        break;
    }

    const act = actMeta.get(step.actId) ?? { number: 0, title: step.actId };

    return {
      stepId: step.id,
      actId: step.actId,
      actNumber: act.number,
      actTitle: act.title,
      stepTitle: step.title,
      portal: step.portal,
      routePath: step.routePath,
      expectedRustParity: step.rustParity.status,
      rustParityNote: step.rustParity.note,
      verdictA,
      verdictB,
      notesA: recA?.notes ?? "",
      notesB: recB?.notes ?? "",
      observedStatusA: recA?.observedStatus ?? "",
      observedStatusB: recB?.observedStatus ?? "",
      classification,
    };
  });

  return {
    generatedAt: new Date().toISOString(),
    runA,
    runB,
    summaryCounts,
    rows,
  };
}

// ── Markdown Sign-Off Report ─────────────────────────────────────────────────

function mdEscape(text: string): string {
  return text.replace(/\|/g, "\\|").replace(/\r?\n/g, " ").trim();
}

export function renderMarkdownSignOffReport(
  store: UatStore,
  runId: string,
  compareWithRunId?: string,
): string | null {
  const run = store.getRun(runId);
  if (!run) return null;

  const metrics = computeRunMetrics(store, runId);
  const stepResults = store.listStepResults(runId);
  const defects = store.listDefects(runId);
  const parity =
    compareWithRunId && compareWithRunId !== runId
      ? compareRunsParity(store, runId, compareWithRunId)
      : null;

  const stepById = new Map<string, UatStep>();
  for (const s of ALL_STEPS) stepById.set(s.id, s);

  const generatedAt = new Date().toISOString();
  const hasBlockers =
    metrics.overall.failed > 0 ||
    metrics.defects.openBySeverity.CRITICAL > 0 ||
    metrics.defects.openBySeverity.HIGH > 0;

  const recommendation = hasBlockers
    ? "NO-GO (Open failures or Critical/High defects require resolution)"
    : metrics.overall.completionPercent < 100
      ? "CONDITIONAL GO (Walkthrough incomplete — remaining steps pending)"
      : "GO (All UAT walkthrough steps verified with zero blocking defects)";

  const lines: string[] = [
    `# UAT Sign-Off Report — ${run.name}`,
    "",
    "## Run Metadata",
    "",
    "| Field | Value |",
    "| :--- | :--- |",
    `| **Run ID** | \`${run.id}\` |`,
    `| **Stack Profile** | \`${run.stackProfile}\` |`,
    `| **Tester / Lead** | ${mdEscape(run.testerName || "Unassigned")} |`,
    `| **Created At** | \`${run.createdAt}\` |`,
    `| **Last Updated** | \`${run.updatedAt}\` |`,
    `| **Report Generated** | \`${generatedAt}\` |`,
    `| **Release Recommendation** | **${recommendation}** |`,
    "",
  ];

  if (run.notes.trim()) {
    lines.push(`> **Run Notes:** ${run.notes.trim()}`, "");
  }

  // Executive Summary
  lines.push(
    "## Executive Summary",
    "",
    "| Metric | Value |",
    "| :--- | ---: |",
    `| **Overall Step Completion** | ${metrics.overall.completedSteps} / ${metrics.overall.totalSteps} (${metrics.overall.completionPercent}%) |`,
    `| **Pass + 501 Boundary Rate** | ${metrics.overall.passed + metrics.overall.rust501Expected} / ${metrics.overall.totalSteps} (${metrics.overall.passRatePercent}%) |`,
    `| **Passed** | ${metrics.overall.passed} |`,
    `| **Failed** | ${metrics.overall.failed} |`,
    `| **Blocked** | ${metrics.overall.blocked} |`,
    `| **501 Boundary** | ${metrics.overall.rust501Expected} |`,
    `| **Skipped** | ${metrics.overall.skipped} |`,
    `| **In Progress / Not Started** | ${metrics.overall.inProgress} / ${metrics.overall.notStarted} |`,
    `| **Subchecks Verified** | ${metrics.checks.checkedChecks} / ${metrics.checks.totalChecks} (${metrics.checks.completionPercent}%) |`,
    `| **Defects Logged (Open / Total)** | ${metrics.defects.open} / ${metrics.defects.total} (Critical: ${metrics.defects.openBySeverity.CRITICAL}, High: ${metrics.defects.openBySeverity.HIGH}) |`,
    `| **Workers Covered (Pass)** | ${metrics.coverage.workers.summary.coveredPass} / ${metrics.coverage.workers.summary.total} |`,
    `| **Portal Routes Covered (Pass)** | ${metrics.coverage.routes.summary.coveredPass} / ${metrics.coverage.routes.summary.total} |`,
    `| **Transcripts Covered (Pass)** | ${metrics.coverage.transcripts.summary.coveredPass} / ${metrics.coverage.transcripts.summary.total} |`,
    `| **Safeguard Cards Covered (Pass)** | ${metrics.coverage.safeguards.summary.coveredPass} / ${metrics.coverage.safeguards.summary.total} |`,
    "",
  );

  // Act-by-Act Results Table
  lines.push(
    "## Act-by-Act Results",
    "",
    "| Act | Title | Steps | Passed | Failed | Blocked | 501 Boundary | Subchecks | Defects | Completion |",
    "| ---: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
  );

  for (const act of metrics.acts) {
    lines.push(
      `| ${act.number} | ${mdEscape(act.title)} | ${act.totalSteps} | ${act.passed} | ${act.failed} | ${act.blocked} | ${act.rust501Expected} | ${act.checkedChecks}/${act.totalChecks} | ${act.defectCount} | ${act.completionPercent}% |`,
    );
  }
  lines.push("");

  // Failed / Blocked Steps
  const problemSteps = stepResults.filter(
    (s) => s.verdict === "FAILED" || s.verdict === "BLOCKED",
  );
  if (problemSteps.length > 0) {
    lines.push(
      "## Failed & Blocked Steps",
      "",
      "| Step ID | Title | Verdict | Observed Status | Notes |",
      "| :--- | :--- | :--- | :--- | :--- |",
    );
    for (const sr of problemSteps) {
      const meta = stepById.get(sr.stepId);
      lines.push(
        `| \`${sr.stepId}\` | ${mdEscape(meta?.title ?? sr.stepId)} | **${sr.verdict}** | ${mdEscape(sr.observedStatus || "-")} | ${mdEscape(sr.notes || "-")} |`,
      );
    }
    lines.push("");
  }

  // Defect Register
  lines.push("## Defect Register", "");
  if (defects.length === 0) {
    lines.push("_No defects logged for this run._", "");
  } else {
    lines.push(
      "| ID | Severity | Status | Stack | Step | Title | Expected | Actual |",
      "| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |",
    );
    for (const d of defects) {
      lines.push(
        `| \`${d.id}\` | **${d.severity}** | ${d.status} | ${d.stack} | ${d.stepId ? `\`${d.stepId}\`` : "-"} | ${mdEscape(d.title)} | ${mdEscape(d.expectedBehavior || "-")} | ${mdEscape(d.actualBehavior || "-")} |`,
      );
    }
    lines.push("");
  }

  // Run Comparison Summary
  if (parity) {
    lines.push(
      `## Run Comparison Summary (${mdEscape(parity.runA.name)} vs ${mdEscape(parity.runB.name)})`,
      "",
      "| Classification | Count |",
      "| :--- | ---: |",
      `| **Match Pass** | ${parity.summaryCounts.matchPass} |`,
      `| **501 Boundary** | ${parity.summaryCounts.expectedRust501} |`,
      `| **Known Deviation Diff** | ${parity.summaryCounts.knownDeviationDiff} |`,
      `| **Regressions in ${mdEscape(parity.runB.stackProfile)} (Run B)** | ${parity.summaryCounts.regressionInB} |`,
      `| **Fixed in ${mdEscape(parity.runB.stackProfile)} (Run B)** | ${parity.summaryCounts.fixedInB} |`,
      `| **Other Mismatches** | ${parity.summaryCounts.mismatch} |`,
      `| **Both Pending** | ${parity.summaryCounts.bothPending} |`,
      "",
    );

    const diffs = parity.rows.filter(
      (r) =>
        r.classification === "REGRESSION_IN_B" ||
        r.classification === "MISMATCH" ||
        r.classification === "KNOWN_DEVIATION_DIFF",
    );
    if (diffs.length > 0) {
      lines.push(
        "### Run Comparison Exceptions & Regressions",
        "",
        "| Step ID | Title | Run A | Run B | Classification | Contract Status Note |",
        "| :--- | :--- | :--- | :--- | :--- | :--- |",
      );
      for (const r of diffs) {
        lines.push(
          `| \`${r.stepId}\` | ${mdEscape(r.stepTitle)} | ${r.verdictA} | ${r.verdictB} | **${r.classification}** | ${mdEscape(r.rustParityNote)} |`,
        );
      }
      lines.push("");
    }
  }

  // Institutional Sign-Off Block
  lines.push(
    "## Sign-Off Block",
    "",
    "| Role | Name | Decision | Signature / Ticket | Date |",
    "| :--- | :--- | :--- | :--- | :--- |",
    "| **UAT Lead / QA** | | `[ ] Approve  [ ] Reject` | | |",
    "| **Backend Engineering Lead** | | `[ ] Approve  [ ] Reject` | | |",
    "| **Security / Compliance Officer** | | `[ ] Approve  [ ] Reject` | | |",
    "| **Product / Operations Owner** | | `[ ] Approve  [ ] Reject` | | |",
    "",
  );

  return lines.join("\n");
}

// ── Formula-Injection-Safe CSV Export ────────────────────────────────────────

const FORMULA_PREFIX_RE = /^[=+\-@\t\r]/;

export function escapeCsvCell(raw: string | null | undefined): string {
  let value = raw ?? "";
  if (FORMULA_PREFIX_RE.test(value)) {
    value = `'${value}`;
  }
  if (/[",\r\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export function renderDefectsCsv(store: UatStore, runId: string): string | null {
  const run = store.getRun(runId);
  if (!run) return null;

  const defects: DefectRecord[] = store.listDefects(runId);
  const header = [
    "id",
    "runId",
    "stepId",
    "severity",
    "status",
    "stack",
    "title",
    "reproNotes",
    "expectedBehavior",
    "actualBehavior",
    "createdAt",
    "updatedAt",
  ].join(",");

  const rows = defects.map((d) =>
    [
      d.id,
      d.runId,
      d.stepId ?? "",
      d.severity,
      d.status,
      d.stack,
      d.title,
      d.reproNotes,
      d.expectedBehavior,
      d.actualBehavior,
      d.createdAt,
      d.updatedAt,
    ]
      .map(escapeCsvCell)
      .join(","),
  );

  return [header, ...rows].join("\r\n") + "\r\n";
}
