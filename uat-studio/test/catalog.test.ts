import { describe, expect, test } from "bun:test";
import {
  ACT_17_EVOLUTION,
  ALL_STEPS,
  DATA_ACTION_BY_ID,
  DATA_LAB_ACTIONS,
  EVOLUTION_COVERAGE,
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
import { RUN_TEMPLATE_KEYS, resolveRunText } from "../web/src/api.ts";

describe("UAT Studio Catalog Integrity (Zero Stones Unturned)", () => {
  test("contains all 17 sequential Story Acts with non-empty prose and steps", () => {
    expect(STORY_ACTS.length).toBe(17);
    STORY_ACTS.forEach((act, idx) => {
      expect(act.number).toBe(idx + 1);
      expect(act.id).toBe(`act-${String(idx + 1).padStart(2, "0")}`);
      expect(act.storyPrologue.length).toBeGreaterThan(40);
      expect(act.storyEpilogue.length).toBeGreaterThan(40);
      expect(act.steps.length).toBeGreaterThanOrEqual(3);
    });

    const evolutionAct = STORY_ACTS[STORY_ACTS.length - 1]!;
    expect(evolutionAct.id).toBe("act-17");
    expect(evolutionAct.number).toBe(17);
    expect(evolutionAct.steps).toHaveLength(ACT_17_EVOLUTION[0]!.steps.length);
    expect(evolutionAct.steps.every((step) => step.actId === "act-17")).toBe(true);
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
      expect(step.beforeYouStart?.length ?? 0).toBeGreaterThanOrEqual(2);
      expect(step.glossary?.length ?? 0).toBeGreaterThanOrEqual(2);
      expect(step.checks.length).toBeGreaterThanOrEqual(6);

      const validTokens = new Set<string>(RUN_TEMPLATE_KEYS);
      const devLeakRe = /codespaces-start|\.local\/|localhost:510|127\.0\.0\.1:410|127\.0\.0\.1:400|127\.0\.0\.1:1080|start full/i;
      const missingApiPrefixRe = /\{\{(adminApi|merchantApi|checkoutApi)\}\}\/v1\//;

      const stepProse = [
        step.title,
        step.narrative,
        step.learning.whyItExists,
        step.learning.underTheHood,
        step.rustParity.note,
        ...(step.beforeYouStart ?? []),
        ...(step.learning.keyInvariants ?? []),
        ...(step.learning.watchOutFor ?? []),
        ...(step.glossary ?? []).flatMap((g) => [g.term, g.meaning]),
      ].join("\n");
      expect(stepProse).not.toMatch(/\b(both stacks|ts stack|typescript backend|ts vs rust)\b/i);
      expect(stepProse).not.toContain("/home/");
      expect(stepProse).not.toMatch(devLeakRe);
      expect(stepProse).not.toMatch(missingApiPrefixRe);
      for (const m of stepProse.matchAll(/\{\{([^}]+)\}\}/g)) {
        expect(validTokens.has(m[1]!)).toBe(true);
      }

      for (const chk of step.checks) {
        const key = `${step.id}:${chk.id}`;
        expect(seenChecks.has(key)).toBe(false);
        seenChecks.add(key);
        expect(chk.label.length).toBeGreaterThan(3);
        expect(chk.howTo?.length ?? 0).toBeGreaterThanOrEqual(2);
        expect(chk.expectedOutcome.length).toBeGreaterThan(5);
        if (chk.help) {
          expect(chk.help.overview.length).toBeGreaterThan(60);
          expect(chk.help.whyItMatters.length).toBeGreaterThan(40);
        }
        const helpProse = chk.help
          ? [
              chk.help.overview,
              chk.help.whyItMatters,
              ...(chk.help.keyTerms ?? []).flatMap((term) => [term.term, term.meaning]),
              ...(chk.help.readingTheOutput ?? []),
              ...(chk.help.ifItFails ?? []),
            ].join("\n")
          : "";
        const chkProse = [
          chk.label,
          chk.detail,
          ...(chk.howTo ?? []),
          chk.command ?? "",
          chk.expectedOutcome,
          helpProse,
        ].join("\n");
        expect(chkProse).not.toMatch(/\b(both stacks|ts stack|typescript backend|ts vs rust)\b/i);
        expect(chkProse).not.toMatch(devLeakRe);
        expect(chkProse).not.toMatch(missingApiPrefixRe);
        for (const m of chkProse.matchAll(/\{\{([^}]+)\}\}/g)) {
          expect(validTokens.has(m[1]!)).toBe(true);
        }
        if (chk.command) {
          expect(chk.command).not.toMatch(/^ssh\s+/m);
        }
      }

      for (const actionId of step.dataActionIds) {
        expect(DATA_ACTION_BY_ID.has(actionId)).toBe(true);
      }
    }
  });

  test("infrastructure checks ship plain-English help for engineers without context", () => {
    const step = STEP_BY_ID.get("act02-s04");
    expect(step).toBeDefined();
    const check = step!.checks.find((candidate) => candidate.id === "act02-s04-c6");
    expect(check).toBeDefined();
    expect(check!.kind).toBe("WORKER");
    expect(check!.label).not.toMatch(/\bsingleton Audit Shipper\b/i);
    expect(check!.help).toBeDefined();
    expect(check!.help!.overview).toMatch(/advisory lock/i);
    expect(check!.help!.whyItMatters).toMatch(/audit/i);
    expect(check!.help!.keyTerms?.some((term) => /singleton/i.test(term.term))).toBe(true);
    expect(check!.help!.readingTheOutput?.length ?? 0).toBeGreaterThanOrEqual(3);
    expect(check!.help!.ifItFails?.length ?? 0).toBeGreaterThanOrEqual(3);
    expect(check!.howTo?.join(" ")).toMatch(/worker/i);
    expect(check!.command).toContain("/health");
  });

  test("coverage matrices cover all 33 workers/loops, 26 transcripts/schemas, 25 safeguards, 9 bugs, 10 deviation/501 entries, 27 Data Lab actions, 145 portal routes, and 9 Evolution features", () => {
    const summary = getCatalogSummary();
    expect(summary.totalActs).toBe(17);
    expect(summary.totalSteps).toBe(70);
    expect(summary.totalSteps).toBe(ALL_STEPS.length);
    expect(summary.totalChecks).toBe(489);
    expect(summary.totalWorkers).toBe(33);
    expect(summary.totalTranscripts).toBe(26);
    expect(summary.totalSafeguards).toBe(25);
    expect(summary.totalRoutes).toBe(145);
    expect(summary.totalKnownBugs).toBe(9);
    expect(summary.totalRustDeviations).toBe(10);
    expect(summary.totalDataActions).toBe(27);
    expect(summary.totalEvolutionFeatures).toBe(9);

    expect(WORKER_COVERAGE.length).toBe(33);
    expect(TRANSCRIPT_COVERAGE.length).toBe(26);
    expect(SAFEGUARD_COVERAGE.length).toBe(25);
    expect(KNOWN_BUGS.length).toBe(9);
    expect(RUST_DEVIATIONS.length).toBe(10);
    expect(DATA_LAB_ACTIONS.length).toBe(27);
    expect(PORTAL_ROUTE_COVERAGE.length).toBe(145);
    expect(EVOLUTION_COVERAGE.length).toBe(9);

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

    // Evolution coverage must map to real Act 17 steps and real Data Lab actions.
    const coveredAct17Steps = new Set<string>();
    for (const feature of EVOLUTION_COVERAGE) {
      expect(feature.surfaces.length).toBeGreaterThanOrEqual(1);
      expect(feature.apis.length).toBeGreaterThanOrEqual(1);
      expect(feature.stepIds.length).toBeGreaterThanOrEqual(1);
      for (const sid of feature.stepIds) {
        const step = STEP_BY_ID.get(sid);
        expect(step).toBeDefined();
        expect(step!.actId).toBe("act-17");
        coveredAct17Steps.add(sid);
      }
      expect(feature.dataActionIds.length).toBeGreaterThanOrEqual(1);
      for (const aid of feature.dataActionIds) {
        expect(DATA_ACTION_BY_ID.has(aid)).toBe(true);
      }
    }
    for (const step of ACT_17_EVOLUTION[0]!.steps) {
      expect(coveredAct17Steps.has(step.id)).toBe(true);
    }

    // Only the intentional SERVER_PDF boundary remains a RUST_501 entry, and no
    // story step is still marked as a deferred 501.
    expect(RUST_DEVIATIONS.filter((d) => d.category === "RUST_501").map((d) => d.id)).toEqual([
      "RUST-501-SERVER-PDF",
    ]);
    expect(ALL_STEPS.some((s) => s.rustParity.status === "RUST_501_DEFERRED")).toBe(false);
  });

  test("resolves all Run Settings placeholders cleanly for a remote deployed environment and validates bash command syntax", () => {
    const deployedUrls = {
      adminFront: "https://102.203.203.96:8443/",
      merchantFront: "https://102.203.203.96/",
      checkoutFront: "https://102.203.203.96:8445/",
      fakeRailsFront: "https://102.203.203.96:8444/",
      adminApi: "https://102.203.203.96:8443/",
      merchantApi: "https://102.203.203.96/",
      checkoutApi: "https://102.203.203.96:8445/",
      fakeRailsApi: "https://102.203.203.96:8444/",
      coreLive: "https://127.0.0.1:4000",
      coreSandbox: "https://127.0.0.1:4005",
      objectStorage: "https://127.0.0.1:4095",
      backupDaemon: "https://127.0.0.1:4090",
      maildev: "http://102.203.203.96:1080/",
      postgresHost: "102.203.203.96",
      postgresPort: 5432,
      redisHost: "102.203.203.96",
      redisPort: 6379,
    };

    expect(resolveRunText("ssh root@{{serverHost}} && curl -ksf {{adminApi}}/health", deployedUrls)).toBe(
      "ssh root@102.203.203.96 && curl -ksf https://102.203.203.96:8443/health",
    );

    let checkedCommands = 0;
    for (const step of ALL_STEPS) {
      for (const chk of step.checks) {
        if (!chk.command) continue;
        checkedCommands += 1;
        const resolved = resolveRunText(chk.command, deployedUrls);
        expect(resolved).not.toMatch(/\{\{[^}]+\}\}/);
        const proc = Bun.spawnSync(["bash", "-n"], {
          stdin: new TextEncoder().encode(resolved),
        });
        expect(proc.exitCode).toBe(0);
      }
    }
    expect(checkedCommands).toBeGreaterThanOrEqual(100);
  });
});

describe("Fake Rails + Sandbox redesign truth guards", () => {
  test("catalog contains only current provider-policy, portal API and mirror truths", () => {
    const act4 = STORY_ACTS.find((act) => act.id === "act-04");
    expect(act4).toBeDefined();
    const act4Text = JSON.stringify(act4);
    expect(act4Text).toContain("EMULATED_FAKE_RAILS");
    expect(act4Text).toContain("OFFICIAL_PROVIDER");
    expect(act4Text).toContain("TESTING_SERVER_ATTESTATION");
    expect(act4Text).toContain("provider-contracts");
    expect(act4Text).toContain("PROVIDER_POLICY_VIOLATION");
    expect(act4Text).toContain("35");
    expect(act4Text).not.toContain("34-route");
    expect(act4Text).not.toContain("BUG-09");
    expect(JSON.stringify(STORY_ACTS)).not.toContain("/portal/auth/");
    expect(JSON.stringify(STORY_ACTS)).not.toContain("/portal/chaos");

    const s03 = STEP_BY_ID.get("act04-s03");
    expect(s03).toBeDefined();
    expect(s03!.apis).toContain("POST /portal-api/auth/login (Fake Rails)");
    expect(s03!.apis).toContain("GET /portal-api/scenarios (Fake Rails)");
    expect(s03!.apis.some((api) => api.includes("/portal/auth") || api.includes("/portal/chaos"))).toBe(false);
    expect(s03!.knownBugIds ?? []).toEqual([]);
    expect(KNOWN_BUGS.map((bug) => bug.id)).not.toContain("BUG-09");

    const s17 = STEP_BY_ID.get("act17-s04");
    expect(s17).toBeDefined();
    const text17 = JSON.stringify(s17);
    expect(text17).toMatch(/never truncat|never a truncate/i);
    expect(text17).toContain("seed sandbox-providers");
    expect(text17).toContain("PROVIDER_POLICY_VIOLATION");
    expect(text17).toContain("SANDBOX_SYNC_SEMANTIC_EXCLUDED");

    const mirrorRoute = PORTAL_ROUTE_COVERAGE.find((route) => route.route === "/sandbox/mirror/*");
    expect(mirrorRoute?.screenName).toContain("35 Mirror Routes");
  });
});
