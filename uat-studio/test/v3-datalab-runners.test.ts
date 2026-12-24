import { describe, expect, test } from "bun:test";
import manifestJson from "../catalog/ui-surface-manifest.json";
import { DATA_LAB_ACTIONS_V3, getDataLabActionV3 } from "../catalog/datalab.ts";
import { VERIFICATION_RUNNERS, getVerificationRunner } from "../catalog/runners.ts";
import { STEP_BY_ID } from "../catalog/path.ts";
import { previewCliAction } from "../server/datalab/cli-runner.ts";
import {
  preflightRunner,
  runRunner,
} from "../server/runners/v3-runners.ts";
import { UatStore } from "../server/store.ts";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const manifest = manifestJson as any;

describe("v3 Data Lab and Verification Runner catalogs", () => {
  test("Data Lab metadata covers all 23 manifest actions with matching ids/titles", () => {
    const manifestActions: Array<{ id: string; title: string }> = manifest.dataLab.actions;
    expect(DATA_LAB_ACTIONS_V3).toHaveLength(23);
    expect(new Set(DATA_LAB_ACTIONS_V3.map((action) => action.id)).size).toBe(23);
    for (const expected of manifestActions) {
      const action = getDataLabActionV3(expected.id);
      expect(action, expected.id).toBeTruthy();
      expect(action?.title, expected.id).toBe(expected.title);
      expect(action?.description.trim().length, expected.id).toBeGreaterThan(40);
      expect(action?.cleanup.trim().length, expected.id).toBeGreaterThan(10);
      for (const stepId of action?.stepIds ?? []) expect(STEP_BY_ID.has(stepId), `${expected.id} ${stepId}`).toBe(true);
      for (const param of action?.params ?? []) {
        expect(param.label.trim().length, `${expected.id}.${param.name}`).toBeGreaterThan(1);
        if (param.type === "select") {
          expect(param.options?.length, `${expected.id}.${param.name}`).toBeGreaterThan(0);
          if (param.defaultValue) expect(param.options).toContain(param.defaultValue);
        }
      }
      if (action?.mutates) {
        expect(action.confirmPhrase, expected.id).toBeTruthy();
      } else {
        expect(action?.confirmPhrase, expected.id).toBeNull();
      }
    }
    const phrases = DATA_LAB_ACTIONS_V3.filter((action) => action.mutates).map((action) => action.confirmPhrase);
    expect(new Set(phrases).size).toBe(phrases.length);
    expect(DATA_LAB_ACTIONS_V3.filter((action) => action.mutates && action.id.startsWith("dl-pg-reset-"))).toHaveLength(5);
    expect(DATA_LAB_ACTIONS_V3.filter((action) => action.category === "Fake Rails")).toHaveLength(4);
    expect(DATA_LAB_ACTIONS_V3.filter((action) => action.category === "CLI seeder & sync")).toHaveLength(5);
    expect(DATA_LAB_ACTIONS_V3.filter((action) => action.category === "Time-shift helper")).toHaveLength(2);
  });

  test("Verification Runner metadata covers all 9 manifest runners with matching ids/titles and unique confirmations", () => {
    const manifestRunners: Array<{ id: string; title: string }> = manifest.verificationRunners;
    expect(VERIFICATION_RUNNERS).toHaveLength(9);
    expect(new Set(VERIFICATION_RUNNERS.map((runner) => runner.id)).size).toBe(9);
    for (const expected of manifestRunners) {
      const runner = getVerificationRunner(expected.id);
      expect(runner, expected.id).toBeTruthy();
      expect(runner?.title, expected.id).toBe(expected.title);
      expect(runner?.description.trim().length, expected.id).toBeGreaterThan(30);
      expect(runner?.command.trim().length, expected.id).toBeGreaterThan(3);
      expect(runner?.produces.trim().length, expected.id).toBeGreaterThan(5);
      for (const stepId of runner?.stepIds ?? []) expect(STEP_BY_ID.has(stepId), `${expected.id} ${stepId}`).toBe(true);
      if (runner?.mutates) expect(runner.confirmPhrase, expected.id).toBeTruthy();
      else expect(runner?.confirmPhrase, expected.id).toBeNull();
    }
    expect(VERIFICATION_RUNNERS.filter((runner) => runner.mutates)).toHaveLength(1);
    expect(getVerificationRunner("vr-bench-smoke")?.plane).toBe("Test server controlled");
  });

  test("CLI preview exposes only the allowlisted command and env names, never secret values", () => {
    const preview = previewCliAction("dl-cli-pgctl-sandbox-sync", {
      tables: "currencies,business_calendar",
    });
    expect(preview.binary).toBe("pgctl");
    expect(preview.args).toEqual([
      "sandbox",
      "sync",
      "--execute",
      "--tables",
      "currencies,business_calendar",
    ]);
    expect(preview.envKeys).toEqual(["LIVE_DATABASE_URL", "SANDBOX_DATABASE_URL"]);
    expect(JSON.stringify(preview)).not.toContain("postgres://");
    expect(() =>
      previewCliAction("dl-cli-pgctl-sandbox-sync", { tables: "users" }),
    ).toThrow(/Refusing protected/);
    expect(() =>
      previewCliAction("dl-cli-seed-synthetic-compact", { seedKey: "../bad" }),
    ).toThrow(/seedKey/);
  });
});

describe("v3 runner backend executes real read-only packaged checks", () => {
  test("golden, transcript and companion checks verify packaged repo assets", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-v3-runner-"));
    const store = new UatStore(path.join(dir, "store.sqlite"));
    try {
      const session = store.createSession();
      for (const runnerId of [
        "vr-verify-golden",
        "vr-verify-transcripts",
        "vr-verify-companion",
      ]) {
        const preflight = await preflightRunner(runnerId, session.id);
        expect(preflight.ok, `${runnerId}: ${JSON.stringify(preflight.checks)}`).toBe(true);
        const result = await runRunner(runnerId, undefined, session.id, store);
        expect(result.ok, `${runnerId}: ${result.output.stderr}`).toBe(true);
        expect(result.exitCode).toBe(0);
        expect(result.logId.length).toBeGreaterThan(0);
      }
      const goldenLogs = store.listV3RunnerLogs(session.id, 10);
      expect(goldenLogs.length).toBeGreaterThanOrEqual(3);
      expect(goldenLogs.every((row) => row.ok)).toBe(true);
    } finally {
      store.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  test("mutating bench runner requires preflight and exact confirmation", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-v3-runner-"));
    const store = new UatStore(path.join(dir, "store.sqlite"));
    try {
      const session = store.createSession();
      const before = await runRunner("vr-bench-smoke", "RUN BENCH SMOKE", session.id, store).catch(
        (error) => error,
      );
      expect(String(before)).toMatch(/preflight first/i);
      const preflight = await preflightRunner("vr-bench-smoke", session.id);
      if (preflight.ok) {
        const wrong = await runRunner("vr-bench-smoke", "wrong phrase", session.id, store).catch(
          (error) => error,
        );
        expect(String(wrong)).toContain("CONFIRMATION_REQUIRED");
      }
    } finally {
      store.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});
