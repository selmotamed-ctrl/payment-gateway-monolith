import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import path from "node:path";
import { createUatServer, type UatServerInstance } from "../server/index.ts";
import { ALL_STEPS, DATA_LAB_ACTIONS, EVOLUTION_COVERAGE } from "../catalog/index.ts";

describe("UAT Studio Standalone Server API & SPA Serving", () => {
  let instance: UatServerInstance;
  let baseUrl: string;

  beforeAll(() => {
    instance = createUatServer({
      port: 0,
      hostname: "127.0.0.1",
      dbPath: ":memory:",
      distDir: path.resolve(import.meta.dir, "..", "dist"),
      repoRoot: path.resolve(import.meta.dir, "..", ".."),
    });
    baseUrl = `http://127.0.0.1:${instance.server.port}`;
  });

  afterAll(() => {
    instance.stop();
  });

  test("GET /api/health returns ok and serves built SPA assets", async () => {
    const healthRes = await fetch(`${baseUrl}/api/health`);
    expect(healthRes.status).toBe(200);
    const health = (await healthRes.json()) as { ok: boolean; service: string };
    expect(health.ok).toBe(true);
    expect(health.service).toBe("uat-studio");

    const indexRes = await fetch(`${baseUrl}/`);
    expect(indexRes.status).toBe(200);
    expect(indexRes.headers.get("content-type")).toContain("text/html");
    const html = await indexRes.text();
    expect(html).toContain('<div id="app">');
    expect(html).toContain('./app.js');

    const jsRes = await fetch(`${baseUrl}/app.js`);
    expect(jsRes.status).toBe(200);
    expect(jsRes.headers.get("content-type")).toContain("javascript");

    const cssRes = await fetch(`${baseUrl}/app.css`);
    expect(cssRes.status).toBe(200);
    expect(cssRes.headers.get("content-type")).toContain("text/css");
  });

  test("GET /api/catalog serves the integration lab, Evolution coverage and starter runs", async () => {
    const catRes = await fetch(`${baseUrl}/api/catalog`);
    expect(catRes.status).toBe(200);
    const cat = (await catRes.json()) as {
      acts: Array<{ id: string; steps: Array<{ id: string }> }>;
      summary: { totalActs: number; totalSteps: number; totalChecks: number; totalEvolutionFeatures: number };
      dataActions: unknown[];
      coverage: { evolution: Array<{ stepIds: string[] }> };
    };
    expect(cat.acts.length).toBe(18);
    expect(cat.summary.totalActs).toBe(18);
    expect(cat.acts[6].steps[0].id).toBe("act07-s01");
    expect(cat.acts[17].id).toBe("act-18");
    expect(cat.summary.totalSteps).toBe(ALL_STEPS.length);
    expect(cat.summary.totalChecks).toBe(550);
    expect(cat.summary.totalEvolutionFeatures).toBe(EVOLUTION_COVERAGE.length);
    expect(cat.dataActions.length).toBe(DATA_LAB_ACTIONS.length);
    expect(cat.coverage.evolution.length).toBe(EVOLUTION_COVERAGE.length);

    const evolutionPayload = cat.coverage.evolution as Array<{ stepIds: string[] }>;
    expect(evolutionPayload.some((feature) => feature.stepIds.includes("act16-s01"))).toBe(true);

    const runsRes = await fetch(`${baseUrl}/api/runs`);
    expect(runsRes.status).toBe(200);
    const runsBody = (await runsRes.json()) as {
      runs: Array<{ id: string; stackProfile: string }>;
    };
    expect(
      runsBody.runs.some((r) => r.id === "run-local-default" && r.stackProfile === "LOCAL"),
    ).toBe(true);
    expect(
      runsBody.runs.some((r) => r.id === "run-staging-default" && r.stackProfile === "STAGING"),
    ).toBe(true);
  });

  test("persists step verdicts, granular sub-checks, bulk toggles, defects, and LOCAL-vs-STAGING comparison", async () => {
    const firstStep = ALL_STEPS[0]!;
    // Pick an EXACT step so a PASSED → FAILED change is classified as a regression
    // rather than a known-deviation difference.
    const regressionStep = ALL_STEPS.find((s) => s.rustParity.status === "EXACT")!;
    expect(regressionStep.id).not.toBe(firstStep.id);

    // LOCAL baseline: the first step and one EXACT step PASSED.
    const putLocal1 = await fetch(`${baseUrl}/api/runs/run-local-default/steps/${firstStep.id}`, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        verdict: "PASSED",
        notes: "Verified mTLS 1.3 boot gate on core-rs",
        observedStatus: "200 OK",
        durationMinutes: 12,
      }),
    });
    expect(putLocal1.status).toBe(200);

    const bulkRes = await fetch(
      `${baseUrl}/api/runs/run-local-default/steps/${firstStep.id}/checks/bulk`,
      {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ checked: true }),
      },
    );
    expect(bulkRes.status).toBe(200);

    await fetch(`${baseUrl}/api/runs/run-local-default/steps/${regressionStep.id}`, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ verdict: "PASSED" }),
    });

    // STAGING candidate: same first step PASSED, EXACT step FAILED.
    await fetch(`${baseUrl}/api/runs/run-staging-default/steps/${firstStep.id}`, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ verdict: "PASSED" }),
    });
    await fetch(`${baseUrl}/api/runs/run-staging-default/steps/${regressionStep.id}`, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ verdict: "FAILED", observedStatus: "500 SERVER_ERROR" }),
    });

    // Create a defect with a formula-injection payload to test CSV escaping.
    const defRes = await fetch(`${baseUrl}/api/runs/run-local-default/defects`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        stepId: firstStep.id,
        title: "=CMD|'/C calc'!A0 formula test defect",
        severity: "HIGH",
        stack: "BOTH",
        reproNotes: "Triggered during smoke test",
      }),
    });
    expect(defRes.status).toBe(201);

    // Compare the LOCAL baseline against the STAGING candidate.
    const cmpRes = await fetch(
      `${baseUrl}/api/compare?runA=run-local-default&runB=run-staging-default`,
    );
    expect(cmpRes.status).toBe(200);
    const cmp = (await cmpRes.json()) as {
      comparison: {
        summaryCounts: { matchPass: number; regressionInB: number; expectedRust501: number };
      };
    };
    expect(cmp.comparison.summaryCounts.matchPass).toBeGreaterThanOrEqual(1);
    expect(cmp.comparison.summaryCounts.regressionInB).toBeGreaterThanOrEqual(1);
    expect(cmp.comparison.summaryCounts.expectedRust501).toBe(0);

    // Markdown Sign-Off Report.
    const mdRes = await fetch(
      `${baseUrl}/api/runs/run-local-default/export/markdown?compareWith=run-staging-default`,
    );
    expect(mdRes.status).toBe(200);
    const md = await mdRes.text();
    expect(md).toContain("UAT Sign-Off Report");
    expect(md).toContain("Act-by-Act Results");
    expect(md).toContain("Run Comparison Summary");
    expect(md).toContain(firstStep.id);

    // CSV Defect Export formula-injection neutralised.
    const csvRes = await fetch(`${baseUrl}/api/runs/run-local-default/export/defects.csv`);
    expect(csvRes.status).toBe(200);
    const csv = await csvRes.text();
    expect(csv).toContain("'=CMD");

    // JSON Backup & Restore Import round-trip.
    const jsonRes = await fetch(`${baseUrl}/api/runs/run-local-default/export/json`);
    expect(jsonRes.status).toBe(200);
    const snapshot = await jsonRes.json();

    const importRes = await fetch(`${baseUrl}/api/runs/import`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(snapshot),
    });
    expect(importRes.status).toBe(201);
  });

  test("Data Lab enforces dry-run previews and confirmation phrase guard on destructive resets", async () => {
    // Dry-run works for destructive action without confirmation phrase.
    const dryRes = await fetch(`${baseUrl}/api/runs/run-local-default/actions/sbx-reset-global`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ dryRun: true }),
    });
    expect(dryRes.status).toBe(200);
    const dryBody = (await dryRes.json()) as { ok: boolean; dryRun: boolean; preview: unknown };
    expect(dryBody.ok).toBe(true);
    expect(dryBody.dryRun).toBe(true);

    // Executing destructive action without exact confirmation phrase returns 400 CONFIRMATION_REQUIRED.
    const blockedRes = await fetch(
      `${baseUrl}/api/runs/run-local-default/actions/sbx-reset-global`,
      {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ dryRun: false, confirmPhrase: "WRONG" }),
      },
    );
    expect(blockedRes.status).toBe(400);
    const blocked = (await blockedRes.json()) as { code: string };
    expect(blocked.code).toBe("CONFIRMATION_REQUIRED");

    // PG scoped reset dry-run explicitly shows append-only protection note.
    const pgDryRes = await fetch(
      `${baseUrl}/api/runs/run-local-default/actions/pg-reset-onboarding`,
      {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ dryRun: true }),
      },
    );
    expect(pgDryRes.status).toBe(200);
    const pgDry = (await pgDryRes.json()) as {
      ok: boolean;
      outputText: string;
      preview: { appendOnlyNote: string };
    };
    expect(pgDry.ok).toBe(true);
    expect(pgDry.outputText.toLowerCase()).toContain("append-only");
    expect(pgDry.preview.appendOnlyNote.toLowerCase()).toContain("append-only");
  });
});
