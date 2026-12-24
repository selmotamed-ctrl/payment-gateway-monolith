import { afterEach, describe, expect, test } from "bun:test";
import { createUatServer, type UatServerInstance } from "../server/index.ts";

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
  const res = await fetch(`${instance.url}/api/bootstrap`, { headers: { host: new URL(instance.url).host } });
  const setCookie = res.headers.get("set-cookie") ?? "";
  const cookie = setCookie.split(";")[0] ?? "";
  const body = (await res.json()) as { csrfToken: string };
  return { instance, session: { cookie, csrf: body.csrfToken } };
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
      `/api/v3/runs/${stagingRunId}/steps/act07-s02/confirmations/conf-see-complete`,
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

    const jsonExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=json");
    expect(jsonExport.status).toBe(200);
    expect(jsonExport.headers.get("content-disposition")).toContain("uat-go-live-signoff-local.json");
    expect(jsonExport.json.run.id).toBe(runId);
    expect(jsonExport.json.summary.steps).toBe(86);
    expect(jsonExport.json.defects).toHaveLength(1);

    const mdExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=markdown");
    expect(mdExport.status).toBe(200);
    expect(mdExport.text).toContain("# Go-Live Sign-Off");
    expect(mdExport.text).toContain("Sample defect");

    const csvExport = await call(instance, session, "GET", "/api/v3/signoff/export?format=csv");
    expect(csvExport.status).toBe(200);
    expect(csvExport.text.split("\n")[0]).toBe(
      "record_type,run_id,mode,step_id,item_id,status,title_or_summary,timestamp",
    );
    expect(csvExport.text).toContain("step_state");
    expect(csvExport.text).toContain("defect");

    const bad = await call(instance, session, "GET", "/api/v3/signoff/export?format=pdf");
    expect(bad.status).toBe(400);
  });
});
