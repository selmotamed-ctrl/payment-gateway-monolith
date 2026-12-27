import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "bun:test";
import { createUatServer, type UatServerInstance } from "../server/index.ts";
import { getStepContent } from "../catalog/content/index.ts";
import { computeGateSummary } from "../catalog/gate.ts";

interface Session {
  cookie: string;
  csrf: string;
}

const servers: UatServerInstance[] = [];

afterEach(() => {
  for (const instance of servers.splice(0)) instance.stop();
});

async function boot(): Promise<{ instance: UatServerInstance; session: Session }> {
  const instance = createUatServer({ port: 0, dbPath: ":memory:" });
  servers.push(instance);
  return { instance, session: await bootstrapSession(instance) };
}

async function bootstrapSession(instance: UatServerInstance): Promise<Session> {
  const res = await fetch(`${instance.url}/api/bootstrap`, { headers: { host: new URL(instance.url).host } });
  const setCookie = res.headers.get("set-cookie") ?? "";
  const cookie = setCookie.split(";")[0] ?? "";
  const body = (await res.json()) as { csrfToken: string };
  return { cookie, csrf: body.csrfToken };
}

async function call(
  instance: UatServerInstance,
  session: Session,
  method: string,
  path: string,
  body?: unknown,
  options: { csrf?: boolean } = {},
): Promise<{ status: number; json: any; text: string; headers: Headers }> {
  const headers: Record<string, string> = {
    host: new URL(instance.url).host,
    accept: "application/json",
    cookie: session.cookie,
  };
  if (options.csrf !== false) headers["x-pg-uat-csrf"] = session.csrf;
  const init: RequestInit = { method, headers };
  if (body !== undefined) {
    headers["content-type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  const res = await fetch(`${instance.url}${path}`, init);
  const text = await res.text();
  let json: any = null;
  try {
    json = text.length > 0 ? JSON.parse(text) : null;
  } catch {
    json = null;
  }
  return { status: res.status, json, text, headers: res.headers };
}

describe("v3 state routes — runs, steps, confirmations, defects, checks and exports", () => {
  test("GET /api/v3/state returns an active LOCAL run with empty state and environment diagnostics", async () => {
    const { instance, session } = await boot();
    const stateRes = await call(instance, session, "GET", "/api/v3/state");
    expect(stateRes.status).toBe(200);
    expect(stateRes.json.runs).toHaveLength(1);
    expect(stateRes.json.activeRunId).toBe(stateRes.json.runs[0].id);
    expect(stateRes.json.runs[0].mode).toBe("LOCAL");
    expect(stateRes.json.stepStates).toEqual([]);
    expect(stateRes.json.checks).toEqual([]);
    expect(stateRes.json.confirmations).toEqual([]);
    expect(stateRes.json.defects).toEqual([]);

    const envRes = await call(instance, session, "GET", "/api/v3/environment");
    expect(envRes.status).toBe(200);
    expect(Array.isArray(envRes.json.probes)).toBe(true);
    expect(envRes.json.probes.length).toBeGreaterThanOrEqual(7);
    expect(envRes.json.chapters).toBe(15);
    expect(envRes.json.steps).toBe(86);
    expect(envRes.json.coverageTabs).toBe(12);
  });

  test("manual verdicts persist across server restarts for the original session and run", async () => {
    const dir = mkdtempSync(join(tmpdir(), "uat-verdicts-"));
    const dbPath = join(dir, "uat.sqlite");
    let instance = createUatServer({ port: 0, dbPath });
    try {
      const session = await bootstrapSession(instance);
      const runId = (await call(instance, session, "GET", "/api/v3/state")).json.activeRunId;
      const url = `/api/v3/runs/${runId}/steps/act01-s01/status`;
      for (const status of ["not_started", "passed", "failed", "pending"]) {
        const saved = await call(instance, session, "PUT", url, { status });
        expect(saved.status).toBe(200);
        instance.stop();
        instance = createUatServer({ port: 0, dbPath });
        const { json } = await call(instance, session, "GET", "/api/v3/state");
        expect(json.activeRunId).toBe(runId);
        expect(json.stepStates).toMatchObject([{
          stepId: "act01-s01", status: status === "not_started" ? "pending" : status,
        }]);
      }
    } finally {
      instance.stop();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("run lifecycle, step status, confirmation, defect and reset", async () => {
    const { instance, session } = await boot();
    const initial = await call(instance, session, "GET", "/api/v3/state");
    const localRunId = initial.json.activeRunId;

    const created = await call(instance, session, "POST", "/api/v3/runs", {
      mode: "STAGING",
      name: "Staging rehearsal",
    });
    expect(created.status).toBe(201);
    const stagingRunId = created.json.run.id;
    expect(created.json.run.mode).toBe("STAGING");
    expect(created.json.run.active).toBe(false);

    const activated = await call(instance, session, "POST", `/api/v3/runs/${stagingRunId}/activate`, {});
    expect(activated.status).toBe(200);
    expect(activated.json.run.active).toBe(true);

    const status = await call(
      instance,
      session,
      "PUT",
      `/api/v3/runs/${stagingRunId}/steps/act01-s01/status`,
      { status: "passed", notes: "first pass" },
    );
    expect(status.status).toBe(200);
    expect(status.json.stepState.status).toBe("passed");

    const confirmation = await call(
      instance,
      session,
      "PUT",
      `/api/v3/runs/${stagingRunId}/steps/act07-s02/confirmations/conf-saw-payment-complete`,
      { checked: true },
    );
    expect(confirmation.status).toBe(200);
    expect(confirmation.json.confirmation.checked).toBe(true);

    const defect = await call(instance, session, "POST", `/api/v3/runs/${stagingRunId}/defects`, {
      stepId: "act07-s02",
      title: "Payment complete reference missing",
      severity: "HIGH",
      reproNotes: "paid with edfali 1234",
      expectedBehavior: "Reference starts PA-",
      actualBehavior: "Reference blank",
    });
    expect(defect.status).toBe(201);
    expect(defect.json.defect.status).toBe("OPEN");

    const detail = await call(instance, session, "GET", `/api/v3/runs/${stagingRunId}`);
    expect(detail.status).toBe(200);
    expect(detail.json.stepStates).toHaveLength(1);
    expect(detail.json.confirmations).toHaveLength(1);
    expect(detail.json.defects).toHaveLength(1);

    // The original run is isolated.
    const localDetail = await call(instance, session, "GET", `/api/v3/runs/${localRunId}`);
    expect(localDetail.json.stepStates).toEqual([]);

    const reset = await call(instance, session, "POST", `/api/v3/runs/${stagingRunId}/reset`, {});
    expect(reset.status).toBe(200);
    const afterReset = await call(instance, session, "GET", `/api/v3/runs/${stagingRunId}`);
    expect(afterReset.json.stepStates).toEqual([]);
    expect(afterReset.json.confirmations).toEqual([]);
    expect(afterReset.json.defects).toEqual([]);

    const deleted = await call(instance, session, "DELETE", `/api/v3/runs/${stagingRunId}`);
    expect(deleted.status).toBe(200);
    const afterDelete = await call(instance, session, "GET", "/api/v3/state");
    expect(afterDelete.json.activeRunId).toBe(localRunId);
    expect(afterDelete.json.runs).toHaveLength(1);
  });

  test("validation, CSRF guard, unknown step/run and check parameter gate", async () => {
    const { instance, session } = await boot();
    const created = await call(instance, session, "POST", "/api/v3/runs", { mode: "LOCAL", name: "Validation" });
    const runId = created.json.run.id;
    await call(instance, session, "POST", `/api/v3/runs/${runId}/activate`, {});

    const badMode = await call(instance, session, "POST", "/api/v3/runs", { mode: "PROD" });
    expect(badMode.status).toBe(400);
    const badStatus = await call(
      instance,
      session,
      "PUT",
      `/api/v3/runs/${runId}/steps/act01-s01/status`,
      { status: "done" },
    );
    expect(badStatus.status).toBe(400);
    const unknownStep = await call(
      instance,
      session,
      "PUT",
      `/api/v3/runs/${runId}/steps/nope/status`,
      { status: "passed" },
    );
    expect(unknownStep.status).toBe(404);
    const noCsrf = await call(
      instance,
      session,
      "POST",
      `/api/v3/runs/${runId}/reset`,
      {},
      { csrf: false },
    );
    expect(noCsrf.status).toBe(403);
    const foreignRun = await call(instance, session, "GET", "/api/v3/runs/does-not-exist");
    expect(foreignRun.status).toBe(404);

    const unknownVerifier = await call(
      instance,
      session,
      "POST",
      `/api/v3/runs/${runId}/steps/act09-s02/checks/no-such-check/run`,
      { params: {} },
    );
    expect(unknownVerifier.status).toBe(404);

    const invalidParam = await call(
      instance,
      session,
      "POST",
      `/api/v3/runs/${runId}/steps/act09-s02/checks/case-a-no-charge/run`,
      { params: { attemptId: "a", surprise: "b" } },
    );
    expect(invalidParam.status).toBe(400);

    // Missing required params are refused by the verifier without calling any product API.
    const missing = await call(
      instance,
      session,
      "POST",
      `/api/v3/runs/${runId}/steps/act09-s02/checks/case-a-no-charge/run`,
      { params: {} },
    );
    expect(missing.status).toBe(200);
    expect(missing.json.status).toBe("FAILED");
    expect(missing.json.reason).toContain("Missing required parameter");
    expect(typeof missing.json.resultId).toBe("string");
    const detail = await call(instance, session, "GET", `/api/v3/runs/${runId}`);
    expect(detail.json.checks).toHaveLength(1);
    expect(detail.json.checks[0].checkId).toBe("case-a-no-charge");
  });

  test("signoff exports produce Markdown, JSON and CSV for the active run", async () => {
    const { instance, session } = await boot();
    const state = await call(instance, session, "GET", "/api/v3/state");
    const runId = state.json.activeRunId;
    await call(instance, session, "PUT", `/api/v3/runs/${runId}/steps/act07-s02/status`, {
      status: "passed",
    });
    await call(instance, session, "POST", `/api/v3/runs/${runId}/defects`, {
      stepId: "act07-s02",
      title: "Sample defect",
      severity: "LOW",
    });

    await call(instance, session, "POST", `/api/v3/runs/${runId}/defects`, {
      stepId: "act07-s02",
      title: "=HYPERLINK(\"https://example.invalid\")",
      severity: "LOW",
    });

    const jsonExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=json");
    expect(jsonExport.status).toBe(200);
    expect(jsonExport.headers.get("content-disposition")).toContain("uat-go-live-signoff-local.json");
    expect(jsonExport.headers.get("x-content-type-options")).toBe("nosniff");
    expect(jsonExport.headers.get("x-frame-options")).toBe("DENY");
    expect(jsonExport.json.run.id).toBe(runId);
    expect(jsonExport.json.summary.steps).toBe(86);
    expect(jsonExport.json.defects).toHaveLength(2);

    const mdExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=markdown");
    expect(mdExport.status).toBe(200);
    expect(mdExport.text).toContain("# Go-Live Sign-Off");
    expect(mdExport.text).toContain("Sample defect");

    const csvExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=csv");
    expect(csvExport.status).toBe(200);
    expect(csvExport.headers.get("x-content-type-options")).toBe("nosniff");
    expect(csvExport.headers.get("content-security-policy")).toContain("default-src 'self'");
    expect(csvExport.text.split("\n")[0]).toBe(
      "record_type,run_id,mode,step_id,item_id,status,title_or_summary,timestamp",
    );
    expect(csvExport.text).toContain("step_state");
    expect(csvExport.text).toContain("defect");
    expect(csvExport.text).toContain("\"'=HYPERLINK(\"\"https://example.invalid\"\")\"");

    const bad = await call(instance, session, "GET", "/api/v3/signoff/export?format=pdf");
    expect(bad.status).toBe(400);
  });

  test("all 86 authored steps still stay blocked in Go-Live gate until verified", async () => {
    const { instance, session } = await boot();
    const state = await call(instance, session, "GET", "/api/v3/state");
    const runId = state.json.activeRunId;

    await call(instance, session, "PUT", `/api/v3/runs/${runId}/steps/act01-s01/status`, {
      status: "passed",
    });
    const nextState = await call(instance, session, "GET", "/api/v3/state");
    const gate = computeGateSummary(nextState.json);
    expect(gate.authoredSteps).toBe(86);
    expect(gate.passedSteps).toBe(1);
    expect(gate.verifiedSteps).toBe(0);
    expect(gate.ready).toBe(false);
    expect(gate.steps.find((step) => step.stepId === "act01-s01")?.verified).toBe(false);

    const jsonExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=json");
    expect(jsonExport.json.summary).toMatchObject({
      steps: 86,
      authoredSteps: 86,
      passedSteps: 1,
      verifiedSteps: 0,
      goLiveReady: false,
    });
    const mdExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=markdown");
    expect(mdExport.text).toContain("Go-Live Gate: BLOCKED");
    expect(mdExport.text).toContain("Authored steps: 86/86");
    expect(mdExport.text).toContain("Steps verified: 0/86 (manual passed: 1)");
  });

  test("authored step checks, confirmations, newer failure override and blocked runner evidence stay honest", async () => {
    const { instance, session } = await boot();
    const sessionId = session.cookie.split("=")[1]!;
    const state = await call(instance, session, "GET", "/api/v3/state");
    const runId = state.json.activeRunId;
    const content = getStepContent("act01-s01")!;
    const requiredChecks = content.checks
      .filter((check) => check.kind === "system")
      .map((check) => check.verifierId ?? check.id);

    await call(instance, session, "PUT", `/api/v3/runs/${runId}/steps/act01-s01/status`, {
      status: "passed",
    });
    for (const confirmation of content.confirmations) {
      await call(
        instance,
        session,
        "PUT",
        `/api/v3/runs/${runId}/steps/act01-s01/confirmations/${confirmation.id}`,
        { checked: true },
      );
    }
    instance.store.recordV3Check(sessionId, runId, {
      stepId: "act01-s01",
      checkId: requiredChecks[0]!,
      status: "PASSED",
      observed: { status: "PASSED" },
      checkedAt: "2026-12-25T00:01:00.000Z",
    });
    instance.store.recordV3Check(sessionId, runId, {
      stepId: "act01-s01",
      checkId: requiredChecks[1]!,
      status: "PASSED",
      observed: { status: "PASSED" },
      checkedAt: "2026-12-25T00:01:00.000Z",
    });
    const passedExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=json");
    expect(passedExport.json.summary.verifiedSteps).toBe(1);
    expect(passedExport.json.summary.passedSystemChecks).toBe(requiredChecks.length);
    expect(passedExport.json.summary.checkedConfirmations).toBe(content.confirmations.length);

    // A newer FAILED run of the first check overrides the earlier PASSED.
    instance.store.recordV3Check(sessionId, runId, {
      stepId: "act01-s01",
      checkId: requiredChecks[0]!,
      status: "FAILED",
      observed: { status: "FAILED" },
      checkedAt: "2026-12-25T00:02:00.000Z",
    });
    const failedExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=json");
    expect(failedExport.json.summary.verifiedSteps).toBe(0);
    expect(failedExport.json.summary.passedSystemChecks).toBe(requiredChecks.length - 1);
    const failedMarkdown = await call(instance, session, "GET", "/api/v3/signoff/export?format=markdown");
    expect(failedMarkdown.text).toContain("Go-Live Gate: BLOCKED");

    // A blocked runner log remains visible in Sign-Off state and exports (never a false pass).
    instance.store.recordV3Runner(sessionId, runId, {
      runnerId: "vr-evolution-e2e",
      ok: false,
      summary: "Blocked: missing UAT_EVOLUTION_RUNNER_BIN or UAT_EVOLUTION_TEST_DATABASE_URL",
      output: {
        summary: "Blocked: missing UAT_EVOLUTION_RUNNER_BIN or UAT_EVOLUTION_TEST_DATABASE_URL",
        stdout: "",
        stderr: "",
        details: { code: "EVOLUTION_RUNNER" },
      },
      durationMs: 3,
      createdAt: "2026-12-25T00:03:00.000Z",
    });
    const runnerState = await call(instance, session, "GET", "/api/v3/state");
    expect(runnerState.json.runnerLogs.some((log: any) => log.runnerId === "vr-evolution-e2e" && log.ok === false)).toBe(true);
    const runnerJson = await call(instance, session, "GET", "/api/v3/signoff/export?format=json");
    expect(runnerJson.json.runnerLogs.some((log: any) => log.runnerId === "vr-evolution-e2e" && log.ok === false)).toBe(true);
    const runnerMd = await call(instance, session, "GET", "/api/v3/signoff/export?format=markdown");
    expect(runnerMd.text).toContain("Runner vr-evolution-e2e: failed");
    expect(runnerMd.text).toContain("missing UAT_EVOLUTION_RUNNER_BIN");
  });
});
