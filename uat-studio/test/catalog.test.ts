import { describe, expect, test } from "bun:test";
import {
  ALL_STEPS,
  DATA_ACTION_BY_ID,
  DATA_LAB_ACTIONS,
  KNOWN_BUGS,
  PORTAL_ROUTE_COVERAGE,
  RUST_DEVIATIONS,
  SAFEGUARD_COVERAGE,
  STEP_BY_ID,
  STORY_ACTS,
  TRANSCRIPT_COVERAGE,
  WORKER_COVERAGE,
  getCatalogSummary,
} from "../catalog/index.ts";

describe("UAT Studio Catalog Integrity (Zero Stones Unturned)", () => {
  test("contains all 16 sequential Story Acts with non-empty prose and steps", () => {
    expect(STORY_ACTS.length).toBe(16);
    STORY_ACTS.forEach((act, idx) => {
      expect(act.number).toBe(idx + 1);
      expect(act.id).toBe(`act-${String(idx + 1).padStart(2, "0")}`);
      expect(act.storyPrologue.length).toBeGreaterThan(40);
      expect(act.storyEpilogue.length).toBeGreaterThan(40);
      expect(act.steps.length).toBeGreaterThanOrEqual(3);
    });
  });

  test("every step has unique ID, rich learning brief, granular checks, and valid dataActionIds", () => {
    const seenSteps = new Set<string>();
    const seenChecks = new Set<string>();

    for (const step of ALL_STEPS) {
      expect(seenSteps.has(step.id)).toBe(false);
      seenSteps.add(step.id);

      expect(step.learning.whyItExists.length).toBeGreaterThan(30);
      expect(step.learning.underTheHood.length).toBeGreaterThan(30);
      expect(step.learning.keyInvariants.length).toBeGreaterThanOrEqual(1);
      expect(step.checks.length).toBeGreaterThanOrEqual(6);

      for (const chk of step.checks) {
        const key = `${step.id}:${chk.id}`;
        expect(seenChecks.has(key)).toBe(false);
        seenChecks.add(key);
        expect(chk.label.length).toBeGreaterThan(3);
        expect(chk.expectedOutcome.length).toBeGreaterThan(5);
      }

      for (const actionId of step.dataActionIds) {
        expect(DATA_ACTION_BY_ID.has(actionId)).toBe(true);
      }
    }
  });

  test("coverage matrices cover all 33 workers/loops, 26 transcripts/schemas, 25 safeguards, 10 bugs, 13 Rust parity items, and 25 Data Lab actions with valid step references", () => {
    const summary = getCatalogSummary();
    expect(summary.totalActs).toBe(16);
    expect(summary.totalSteps).toBe(ALL_STEPS.length);
    expect(summary.totalSteps).toBeGreaterThanOrEqual(60);
    expect(summary.totalChecks).toBeGreaterThanOrEqual(400);
    expect(WORKER_COVERAGE.length).toBe(33);
    expect(TRANSCRIPT_COVERAGE.length).toBe(26);
    expect(SAFEGUARD_COVERAGE.length).toBe(25);
    expect(KNOWN_BUGS.length).toBe(10);
    expect(RUST_DEVIATIONS.length).toBe(13);
    expect(DATA_LAB_ACTIONS.length).toBe(25);
    expect(PORTAL_ROUTE_COVERAGE.length).toBeGreaterThanOrEqual(120);

    for (const w of WORKER_COVERAGE) {
      expect(w.stepIds.length).toBeGreaterThanOrEqual(1);
      for (const sid of w.stepIds) expect(STEP_BY_ID.has(sid)).toBe(true);
    }
    for (const t of TRANSCRIPT_COVERAGE) {
      expect(t.stepIds.length).toBeGreaterThanOrEqual(1);
      for (const sid of t.stepIds) expect(STEP_BY_ID.has(sid)).toBe(true);
    }
    for (const s of SAFEGUARD_COVERAGE) {
      expect(s.stepIds.length).toBeGreaterThanOrEqual(1);
      for (const sid of s.stepIds) expect(STEP_BY_ID.has(sid)).toBe(true);
    }
    for (const b of KNOWN_BUGS) {
      expect(b.stepIds.length).toBeGreaterThanOrEqual(1);
      for (const sid of b.stepIds) expect(STEP_BY_ID.has(sid)).toBe(true);
    }
    for (const d of RUST_DEVIATIONS) {
      expect(d.stepIds.length).toBeGreaterThanOrEqual(1);
      for (const sid of d.stepIds) expect(STEP_BY_ID.has(sid)).toBe(true);
    }
    for (const r of PORTAL_ROUTE_COVERAGE) {
      expect(r.stepIds.length).toBeGreaterThanOrEqual(1);
      for (const sid of r.stepIds) expect(STEP_BY_ID.has(sid)).toBe(true);
    }
  });
});
