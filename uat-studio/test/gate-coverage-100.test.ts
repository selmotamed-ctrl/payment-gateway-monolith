import { describe, expect, test } from "bun:test";
import manifestJson from "../catalog/ui-surface-manifest.json";
import {
  COVERAGE_BY_STEP,
  COVERAGE_ITEMS,
  COVERAGE_ITEMS_BY_CATEGORY,
  COVERAGE_TABS,
  coverageForStep,
  coverageSummary,
} from "../catalog/coverage.ts";
import { CHAPTERS, STEPS, STEP_BY_ID } from "../catalog/path.ts";

const manifest = manifestJson as any;

describe("gate-coverage-100 — every surface item is mapped to at least one canonical step", () => {
  test("the path has 15 chapters and 86 unique starting steps in stable order", () => {
    expect(CHAPTERS).toHaveLength(15);
    expect(STEPS).toHaveLength(86);
    expect(new Set(STEPS.map((step) => step.id)).size).toBe(86);
    expect(new Set(CHAPTERS.map((chapter) => chapter.id)).size).toBe(15);
    const chapterStepIds = CHAPTERS.flatMap((chapter) => chapter.stepIds);
    expect(chapterStepIds).toEqual(STEPS.map((step) => step.id));
    expect(STEPS.map((step) => step.orderOverall)).toEqual(
      Array.from({ length: 86 }, (_, index) => index + 1),
    );
    for (const chapter of CHAPTERS) {
      const steps = STEPS.filter((step) => step.chapterId === chapter.id);
      expect(chapter.stepIds).toEqual(steps.map((step) => step.id));
      for (const step of steps) {
        expect(step.chapterTitle).toBe(chapter.title);
        expect(step.path).toBe(`/chapters/${chapter.number}/${step.id}`);
        expect(step.title.trim().length).toBeGreaterThan(0);
      }
    }
  });

  test("coverage has the 12 matrix tabs and zero unmapped items", () => {
    expect(COVERAGE_TABS).toHaveLength(12);
    expect(COVERAGE_TABS.map((tab) => tab.label)).toEqual([
      "Pages & Routes (145+)",
      "Dialogs & Forms (35)",
      "Binaries (10 packages / 11 targets)",
      "CLI Groups (30 pgctl + 11 core-rs)",
      "Crates / Engines (31)",
      "Workers & Loops (34)",
      "Providers (20) & Modes (9)",
      "Transcripts & CBL (26)",
      "Evolution v2 (9)",
      "Data Lab (Setup) (23)",
      "Verification Runners (9)",
      "Failure Paths & Boundaries",
    ]);
    const summary = coverageSummary();
    expect(summary.total).toBeGreaterThan(600);
    expect(summary.unmapped).toBe(0);
    expect(summary.mapped).toBe(COVERAGE_ITEMS.length);
    for (const tab of COVERAGE_TABS) {
      expect(summary.byCategory[tab.id]).toBeGreaterThan(0);
      expect(COVERAGE_ITEMS_BY_CATEGORY[tab.id].length).toBeGreaterThan(0);
    }
    expect(new Set(COVERAGE_ITEMS.map((item) => item.id)).size).toBe(COVERAGE_ITEMS.length);
    for (const item of COVERAGE_ITEMS) {
      expect(item.label.trim().length).toBeGreaterThan(0);
      expect(item.stepIds.length).toBeGreaterThan(0);
      for (const stepId of item.stepIds) {
        expect(STEP_BY_ID.has(stepId)).toBe(true);
        expect(coverageForStep(stepId).some((entry) => entry.id === item.id)).toBe(true);
      }
    }
    for (const step of STEPS) {
      expect(Array.isArray(COVERAGE_BY_STEP[step.id])).toBe(true);
    }
  });

  test("all frontend routes and all 35 companion Vue views are covered", () => {
    for (const [portal, routes] of Object.entries(manifest.frontend.routes as Record<string, any[]>)) {
      for (const route of routes) {
        const item = COVERAGE_ITEMS.find(
          (entry) =>
            entry.category === "pages-routes" &&
            entry.portal === portal &&
            entry.sourceRef === route.source &&
            entry.label.startsWith(`${portal} ${route.path}`),
        );
        expect(item, `${portal} ${route.path}`).toBeTruthy();
      }
    }
    expect(manifest.companionViews).toHaveLength(35);
    for (const view of manifest.companionViews) {
      const item = COVERAGE_ITEMS.find(
        (entry) =>
          entry.category === "pages-routes" &&
          entry.portal === "companion-app" &&
          entry.sourceRef === view.source,
      );
      expect(item, `companion ${view.source}`).toBeTruthy();
    }
  });

  test("plan §3 binaries, CLI groups, crates and workers are all covered", () => {
    const binaryLabels = new Set(COVERAGE_ITEMS_BY_CATEGORY.binaries.map((item) => item.label));
    for (const name of [
      "core-rs",
      "admin-edge",
      "merchant-edge",
      "checkout-edge",
      "fake-rails-rs",
      "fake-rails-load",
      "backup-daemon-rs",
      "object-storage-daemon-rs",
      "wal-fetch",
      "pgctl",
      "pg-bench",
    ]) {
      expect(binaryLabels.has(name)).toBe(true);
    }

    const cliLabels = COVERAGE_ITEMS_BY_CATEGORY["cli-groups"].map((item) => item.label);
    const pgctlPlan = manifest.cli.pgctl.planGroups as Array<{ name: string; commands: string[] }>;
    expect(pgctlPlan).toHaveLength(18);
    for (const group of pgctlPlan) {
      const label = cliLabels.find((entry) => entry.startsWith(`pgctl ${group.name} (`));
      expect(label, `pgctl ${group.name}`).toBeTruthy();
      for (const command of group.commands) {
        for (const option of command.split("|")) {
          expect(label!, `pgctl ${group.name} includes ${option}`).toContain(option);
        }
      }
    }
    for (const extra of manifest.cli.pgctl.topLevel) {
      expect(
        cliLabels.some((label) => label === `pgctl ${extra}` || label.startsWith(`pgctl ${extra} (`)),
        `extra pgctl ${extra}`,
      ).toBe(true);
    }
    const corePlan = manifest.cli["core-rs"].planGroups as Array<{ name: string; commands: string[] }>;
    expect(corePlan).toHaveLength(4);
    for (const group of corePlan) {
      const label = cliLabels.find((entry) => entry.startsWith(`core-rs ${group.name} (`));
      expect(label, `core-rs ${group.name}`).toBeTruthy();
      for (const command of group.commands) {
        for (const option of command.split("|")) {
          const clean = option.replace(/\s*\(.+\)$/, "").trim();
          expect(label!, `core-rs ${group.name} includes ${clean}`).toContain(clean);
        }
      }
    }
    for (const group of manifest.cli["core-rs"].topLevel) {
      expect(
        cliLabels.some((label) => label === `core-rs ${group}` || label.startsWith(`core-rs ${group} (`)),
        `core-rs ${group}`,
      ).toBe(true);
    }

    const crateLabels = new Set(COVERAGE_ITEMS_BY_CATEGORY.crates.map((item) => item.label));
    expect(crateLabels.size).toBe(31);
    for (const crate of manifest.crates) expect(crateLabels.has(crate)).toBe(true);

    const workerLabels = new Set(COVERAGE_ITEMS_BY_CATEGORY["workers-loops"].map((item) => item.label));
    const planWorkers = manifest.workers.registeredWorkers
      .filter((worker: any) => worker.planListed)
      .map((worker: any) => worker.name);
    expect(planWorkers).toHaveLength(28);
    for (const worker of planWorkers) expect(workerLabels.has(worker)).toBe(true);
    expect(workerLabels.has("AmlMonitoringWorker")).toBe(true);
    for (const loop of manifest.workers.runtimeLoops) expect(workerLabels.has(loop.planName)).toBe(true);
    for (const check of manifest.platformMonitorChecks) {
      expect(workerLabels.has(`PlatformMonitor check ${check.id}`)).toBe(true);
    }
    expect(manifest.platformMonitorChecks).toHaveLength(14);
  });

  test("providers, modes, transcripts/CBL, operator cases, enums, Evolution and boundaries are covered", () => {
    const providerItems = COVERAGE_ITEMS_BY_CATEGORY["providers-modes"];
    const providerCodes = new Set(providerItems.filter((item) => item.tags?.includes("provider")).map((item) => item.label));
    expect(providerCodes.size).toBe(20);
    for (const provider of manifest.providers) expect(providerCodes.has(provider.code)).toBe(true);
    const modes = providerItems.filter((item) => item.tags?.includes("collection-mode")).map((item) => item.label);
    expect(modes).toEqual(manifest.collectionModes);
    expect(modes).toHaveLength(9);

    const transcriptLabels = new Set(COVERAGE_ITEMS_BY_CATEGORY["transcripts-cbl"].map((item) => item.label));
    for (const entry of manifest.transcriptsAndCbl) expect(transcriptLabels.has(entry.id)).toBe(true);
    expect(manifest.transcriptsAndCbl).toHaveLength(26);
    for (const opCase of manifest.operatorCaseDefinitions) expect(transcriptLabels.has(opCase.code)).toBe(true);
    expect(manifest.operatorCaseDefinitions).toHaveLength(67);
    for (const kind of manifest.operatorCaseKinds) expect(transcriptLabels.has(`OperatorCaseKind ${kind}`)).toBe(true);
    for (const subject of manifest.approvalSubjects) {
      expect(transcriptLabels.has(`ApprovalSubjectType ${subject}`)).toBe(true);
    }
    expect(manifest.approvalSubjects).toHaveLength(33);
    for (const state of manifest.attemptStates) expect(transcriptLabels.has(`AttemptStatus ${state}`)).toBe(true);
    expect(manifest.attemptStates).toHaveLength(14);

    const evoLabels = new Set(COVERAGE_ITEMS_BY_CATEGORY["evolution-v2"].map((item) => item.label));
    expect(evoLabels.size).toBe(9);
    for (const capability of manifest.evolutionCapabilities) expect(evoLabels.has(capability.tag)).toBe(true);

    const dataLabIds = COVERAGE_ITEMS_BY_CATEGORY["data-lab"].map((item) => item.label);
    expect(dataLabIds).toHaveLength(23);
    for (const action of manifest.dataLab.actions) expect(dataLabIds.includes(action.id)).toBe(true);

    const runnerIds = COVERAGE_ITEMS_BY_CATEGORY["verification-runners"].map((item) => item.label);
    expect(runnerIds).toHaveLength(9);
    for (const runner of manifest.verificationRunners) expect(runnerIds.includes(runner.id)).toBe(true);

    const boundaries = COVERAGE_ITEMS_BY_CATEGORY["failure-paths"].map((item) => item.label);
    for (const boundary of manifest.honestBoundaries) expect(boundaries.includes(boundary.name)).toBe(true);
    expect(manifest.honestBoundaries).toHaveLength(7);
    expect(COVERAGE_ITEMS_BY_CATEGORY["failure-paths"].length).toBeGreaterThanOrEqual(18);
  });
});
