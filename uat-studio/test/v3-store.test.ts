import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { UatStore } from "../server/store.ts";

function tempStorePath(): { dir: string; dbPath: string } {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-v3-store-"));
  return { dir, dbPath: path.join(dir, "uat-studio.sqlite") };
}

describe("UatStore v3", () => {
  test("creates v3 tables, schema metadata and keeps legacy tables", () => {
    const { dir, dbPath } = tempStorePath();
    const store = new UatStore(dbPath);
    try {
      expect(store.schemaVersion).toBe(3);
      const db = new Database(dbPath, { readonly: true });
      const tables = (
        db.prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name").all() as Array<{ name: string }>
      ).map((row) => row.name);
      db.close();
      expect(tables).toContain("uat_sessions");
      expect(tables).toContain("uat_progress");
      expect(tables).toContain("uat_v3_runs");
      expect(tables).toContain("uat_v3_step_state");
      expect(tables).toContain("uat_v3_check_results");
      expect(tables).toContain("uat_v3_confirmations");
      expect(tables).toContain("uat_v3_defects");
      expect(tables).toContain("uat_v3_action_logs");
      expect(tables).toContain("uat_v3_runner_logs");
      const meta = dbMeta(dbPath);
      expect(meta).toBe("3");
    } finally {
      store.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  test("runs are per-session, activated explicitly and isolated between sessions", () => {
    const { dir, dbPath } = tempStorePath();
    const store = new UatStore(dbPath);
    try {
      const a = store.createSession();
      const b = store.createSession();
      const runA = store.ensureActiveV3Run(a.id, "LOCAL");
      expect(runA.mode).toBe("LOCAL");
      expect(runA.active).toBe(true);
      expect(store.ensureActiveV3Run(a.id, "STAGING").id).toBe(runA.id);
      const runA2 = store.createV3Run(a.id, { mode: "STAGING", name: "Staging candidate" });
      expect(runA2.active).toBe(false);
      expect(store.listV3Runs(a.id)).toHaveLength(2);
      expect(store.getActiveV3Run(a.id)?.id).toBe(runA.id);
      expect(store.activateV3Run(a.id, runA2.id).active).toBe(true);
      expect(store.getActiveV3Run(a.id)?.id).toBe(runA2.id);
      expect(store.getActiveV3Run(b.id)).toBeNull();
      expect(store.listV3Runs(b.id)).toEqual([]);

      expect(() => store.setV3StepStatus(b.id, runA.id, "act01-s01", "passed")).toThrow();
      expect(() => store.listV3Checks(b.id, runA.id)).toThrow();
      expect(() => store.deleteV3Run(b.id, runA.id)).not.toThrow();
      expect(store.deleteV3Run(b.id, runA.id)).toBe(false);
      expect(store.deleteV3Run(a.id, runA2.id)).toBe(true);
      expect(store.getActiveV3Run(a.id)?.id).toBe(runA.id);
    } finally {
      store.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  test("records step status, confirmations, checks, defects, actions and runner logs with redaction and reset", () => {
    const { dir, dbPath } = tempStorePath();
    const store = new UatStore(dbPath);
    try {
      const session = store.createSession();
      const run = store.ensureActiveV3Run(session.id, "LOCAL");
      const step = "act09-s02";

      store.setV3StepStatus(session.id, run.id, step, "in_progress", "Started with token=supersecret123");
      const stepStates = store.listV3StepStates(session.id, run.id);
      expect(stepStates).toHaveLength(1);
      expect(stepStates[0]!.status).toBe("in_progress");
      expect(stepStates[0]!.notes).toContain("[REDACTED]");
      expect(stepStates[0]!.notes.includes("supersecret123")).toBe(false);

      store.setV3StepStatus(session.id, run.id, step, "passed", "done");
      expect(store.listV3StepStates(session.id, run.id)[0]!.status).toBe("passed");

      const confirm = store.setV3Confirmation(session.id, run.id, step, "saw-payment-complete", true);
      expect(confirm.checked).toBe(true);
      expect(store.listV3Confirmations(session.id, run.id)).toEqual([confirm]);
      expect(store.setV3Confirmation(session.id, run.id, step, "saw-payment-complete", false).checked).toBe(false);

      const observed = {
        status: "UNKNOWN",
        token: "pg_test_ABC123",
        evidence: [{ summary: "Authorization: Bearer abc.def.ghi" }],
      };
      const checkId = store.recordV3Check(session.id, run.id, {
        stepId: step,
        checkId: "v-a09-unknown-no-charge",
        status: "PASSED",
        observed,
      });
      expect(checkId.length).toBeGreaterThan(10);
      const checks = store.listV3Checks(session.id, run.id, step);
      expect(checks).toHaveLength(1);
      expect(checks[0]!.status).toBe("PASSED");
      expect(JSON.stringify(checks[0]!.observed)).toContain("[REDACTED]");
      expect(JSON.stringify(checks[0]!.observed).includes("pg_test_ABC123")).toBe(false);
      expect(JSON.stringify(checks[0]!.observed).includes("abc.def.ghi")).toBe(false);

      expect(() =>
        store.recordV3Check(session.id, run.id, {
          stepId: step,
          checkId: "bad",
          status: "OK" as any,
        }),
      ).toThrow();

      const defect = store.createV3Defect(session.id, run.id, {
        stepId: step,
        title: "Held amount still shown after approval",
        severity: "MEDIUM",
        reproNotes: "password=neverstore",
        expectedBehavior: "Held amount clears",
        actualBehavior: "Held amount stays 125.0000",
      });
      expect(defect.title).toBe("Held amount still shown after approval");
      expect(defect.reproNotes).toContain("[REDACTED]");
      expect(store.listV3Defects(session.id, run.id)).toHaveLength(1);
      expect(() => store.createV3Defect(session.id, run.id, { title: "x" })).toThrow();

      store.recordV3Action(session.id, run.id, {
        actionId: "dl-prep-edfali-timeout",
        dryRun: true,
        ok: true,
        summary: "preview with databaseUrl=postgres://secret",
        result: { testToken: "not-a-secret", ok: true },
        durationMs: 12.4,
      });
      const actions = store.listV3Actions(session.id);
      expect(actions).toHaveLength(1);
      expect(actions[0]!.summary).toContain("[REDACTED]");
      expect(actions[0]!.durationMs).toBe(12);
      expect((actions[0]!.result as any).testToken).toBe("[REDACTED]");

      store.recordV3Runner(session.id, run.id, {
        runnerId: "vr-verify-golden",
        ok: true,
        summary: "55 files ok",
        output: { bearer: "Bearer abc" },
        durationMs: 30,
      });
      const runners = store.listV3RunnerLogs(session.id);
      expect(runners).toHaveLength(1);
      expect(runners[0]!.runnerId).toBe("vr-verify-golden");
      expect(JSON.stringify(runners[0]!.output)).toContain("[REDACTED]");

      store.resetV3Run(session.id, run.id);
      expect(store.listV3StepStates(session.id, run.id)).toEqual([]);
      expect(store.listV3Confirmations(session.id, run.id)).toEqual([]);
      expect(store.listV3Checks(session.id, run.id)).toEqual([]);
      expect(store.listV3Defects(session.id, run.id)).toEqual([]);
      expect(store.listV3Actions(session.id)).toEqual([]);
      expect(store.listV3RunnerLogs(session.id)).toEqual([]);
      expect(store.listV3Runs(session.id)).toHaveLength(1);
    } finally {
      store.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  test("legacy session, progress, verification and action methods still work", () => {
    const { dir, dbPath } = tempStorePath();
    const store = new UatStore(dbPath);
    try {
      const session = store.createSession();
      store.visit(session.id, "case-a", new Date().toISOString());
      expect(store.getProgress(session.id).visited).toEqual(["case-a"]);
      store.recordVerification({
        sessionId: session.id,
        checkId: "case-a-ready",
        status: "PASSED",
        observed: ["ok"],
      });
      store.recordAction({
        sessionId: session.id,
        actionId: "reset-case-a",
        ok: true,
        result: { ok: true },
        summary: "legacy",
        durationMs: 5,
      });
      expect(store.listActionLogs()).toHaveLength(1);
      store.resetProgress(session.id);
      expect(store.getProgress(session.id).visited).toEqual([]);
    } finally {
      store.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

function dbMeta(dbPath: string): string | null {
  const db = new Database(dbPath, { readonly: true });
  const row = db.prepare("SELECT value FROM uat_schema_meta WHERE key = 'schema_version'").get() as
    | { value: string }
    | null;
  db.close();
  return row?.value ?? null;
}

test("manual step verdicts survive database reopen and remain scoped to their run", () => {
  const { dir, dbPath } = tempStorePath();
  let store = new UatStore(dbPath);
  try {
    const session = store.createSession();
    const run = store.ensureActiveV3Run(session.id, "LOCAL");
    const other = store.createV3Run(session.id, { mode: "LOCAL", name: "Separate run" });
    for (const status of ["passed", "failed", "pending"] as const) {
      store.setV3StepStatus(session.id, run.id, "act01-s01", status);
      store.close();
      store = new UatStore(dbPath);
      expect(store.getActiveV3Run(session.id)?.id).toBe(run.id);
      expect(store.listV3StepStates(session.id, run.id)).toMatchObject([{ stepId: "act01-s01", status }]);
      expect(store.listV3StepStates(session.id, other.id)).toEqual([]);
    }
  } finally {
    store.close();
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
