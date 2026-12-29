import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { CHAPTERS, STEPS, STEP_BY_ID, nextStepId, previousStepId } from "../catalog/path.ts";
import { TERMS, TERM_BY_ID, findTermsInText, getTerm, termsForStep } from "../catalog/terms.ts";
import { RECIPES, RECIPE_BY_ID, getRecipe, recipesForStep } from "../catalog/recipes.ts";
import manifestJson from "../catalog/ui-surface-manifest.json";

describe("v3 catalog foundations", () => {
  test("path helpers walk the 86-step order safely", () => {
    expect(CHAPTERS).toHaveLength(15);
    expect(STEPS).toHaveLength(86);
    expect(nextStepId("act01-s01")).toBe("act01-s02");
    expect(previousStepId("act01-s01")).toBeNull();
    expect(nextStepId("act18-s05")).toBeNull();
    expect(STEP_BY_ID.get("act09-s02")?.title).toBe(
      "Triggering UNKNOWN on Timeout, Proving Zero Premature Charge, Inquiry Resolution & Idempotent Replay",
    );
    expect(STEPS.every((step) => step.coverageNote.length > 0)).toBe(true);
  });

  test("glossary terms are unique, explained and reference real steps", () => {
    expect(TERMS.length).toBeGreaterThanOrEqual(90);
    expect(new Set(TERMS.map((term) => term.id)).size).toBe(TERMS.length);
    const termsByName = new Map<string, string>();
    for (const term of TERMS) {
      expect(term.term.trim().length).toBeGreaterThan(1);
      expect(term.short.trim().length).toBeGreaterThan(5);
      expect(term.full.trim().length).toBeGreaterThan(20);
      expect(term.category.trim().length).toBeGreaterThan(1);
      if (term.introducedIn) expect(STEP_BY_ID.has(term.introducedIn)).toBe(true);
      for (const label of [term.term, ...(term.aliases ?? [])]) {
        const key = label.toLowerCase();
        const previous = termsByName.get(key);
        expect(previous, `${label} duplicated by ${term.id} and ${previous}`).toBeUndefined();
        termsByName.set(key, term.id);
      }
    }
    expect(TERM_BY_ID.size).toBe(TERMS.length);
    for (const id of [
      "payment-gateway",
      "sandbox-plane",
      "live-plane",
      "idempotency-key",
      "unknown-status",
      "six-digit-code",
      "fake-rails",
      "edfali",
      "journal-entry",
      "double-entry-ledger",
      "inquiry",
      "poll-worker",
      "operator-case",
      "data-lab",
      "checknow",
    ]) {
      expect(getTerm(id)).toBeTruthy();
    }
    expect(termsForStep("act01-s03").some((term) => term.id === "unknown-status")).toBe(true);
    expect(termsForStep("act08-s02").some((term) => term.id === "idempotency-key")).toBe(true);
    const found = findTermsInText("The UNKNOWN status keeps the idempotency key and asks Fake Rails for an inquiry.");
    expect(found.some((term) => term.id === "unknown-status")).toBe(true);
    expect(found.some((term) => term.id === "idempotency-key")).toBe(true);
    expect(found.some((term) => term.id === "fake-rails")).toBe(true);
    expect(found.some((term) => term.id === "inquiry")).toBe(true);
    // Avoid false positives inside unrelated words.
    expect(findTermsInText("An unknownable idempotencykeys string").length).toBe(0);
  });

  test("recipes are complete and reference real steps", () => {
    expect(RECIPES.length).toBeGreaterThanOrEqual(12);
    expect(new Set(RECIPES.map((recipe) => recipe.id)).size).toBe(RECIPES.length);
    for (const recipe of RECIPES) {
      expect(recipe.id.startsWith("R")).toBe(true);
      expect(recipe.title.trim().length).toBeGreaterThan(5);
      expect(recipe.purpose.trim().length).toBeGreaterThan(10);
      expect(recipe.whenToUse.trim().length).toBeGreaterThan(5);
      expect(recipe.steps.length).toBeGreaterThan(0);
      expect(recipe.notes.length).toBeGreaterThan(0);
      expect(recipe.relatedStepIds.length).toBeGreaterThan(0);
      for (const stepId of recipe.relatedStepIds) expect(STEP_BY_ID.has(stepId)).toBe(true);
      for (const line of [...recipe.steps, ...recipe.notes]) {
        expect(line.trim().length).toBeGreaterThan(0);
        expect(line.includes("TBD")).toBe(false);
        expect(line.includes("TODO")).toBe(false);
      }
    }
    expect(RECIPE_BY_ID.size).toBe(RECIPES.length);
    expect(getRecipe("R8")?.title).toContain("idempotency");
    expect(recipesForStep("act09-s02").map((recipe) => recipe.id)).toEqual(
      expect.arrayContaining(["R5", "R6", "R7", "R8", "R12"]),
    );
  });

  test("investigation routes match portal sources and the committed core policy", () => {
    const root = resolve(import.meta.dir, "../..");
    const { routes } = manifestJson.frontend;
    for (const portal of ["admin-front", "merchant-front"] as const) {
      const router = readFileSync(resolve(root, portal, "src/router/index.ts"), "utf8");
      const paths = routes[portal].map((row) => row.path);
      expect(new Set(paths).size).toBe(portal === "admin-front" ? 140 : 62);
      for (const row of routes[portal].filter((r) => r.path.endsWith("/:id") || r.path.endsWith("/inbound-webhooks"))) {
        expect(router).toContain('path: "' + row.path.replace(/^\/(portal\/)?/, "") + '"');
        expect(readFileSync(resolve(root, row.source), "utf8").length).toBeGreaterThan(0);
      }
    }
    const policy = JSON.parse(readFileSync(resolve(root, "backend-rs/bins/core-rs/routes-policy.json"), "utf8"));
    expect(manifestJson.coreRoutePolicy.items).toEqual(
      policy.map((row: { method: string; path: string }) => row.method + " " + row.path),
    );
  });

  test("manifest reports consistent real counts and no placeholder wording", () => {
    const manifest = manifestJson as any;
    expect(manifest.actualCounts.binaries.binaryTargets).toBe(11);
    expect(manifest.actualCounts.cli.pgctlTopLevel).toBe(30);
    expect(manifest.actualCounts.cli.coreRsTopLevel).toBe(11);
    expect(manifest.actualCounts.crates).toBe(31);
    expect(manifest.actualCounts.workers.registeredWorkers).toBe(29);
    expect(manifest.actualCounts.workers.runtimeLoops).toBe(5);
    expect(manifest.actualCounts.providers).toBe(20);
    expect(manifest.actualCounts.collectionModes).toBe(9);
    expect(manifest.actualCounts.evolutionCapabilities).toBe(9);
    expect(manifest.actualCounts.honestBoundaries).toBe(7);
    expect(manifest.actualCounts.operatorCaseDefinitions.total).toBe(67);
    expect(manifest.actualCounts.approvalSubjects).toBe(33);
    expect(manifest.actualCounts.attemptStates).toBe(14);
    expect(manifest.actualCounts.dataLabActions).toBe(23);
    expect(manifest.actualCounts.verificationRunners).toBe(9);
    expect(manifest.dialogs["admin-front"].standaloneNamedFiles).toHaveLength(19);
    expect(manifest.dialogs["checkout-front"].renderers).toHaveLength(5);
    expect(manifest.dialogs["merchant-front"].standaloneNamedFiles).toHaveLength(3);
    expect(manifest.dialogs["fake-rails-front"].standaloneNamedFiles).toHaveLength(1);
    expect(manifest.dialogs["fake-rails-front"].inlineOverlays).toHaveLength(12);

    const repoRoot = resolve(import.meta.dir, "../..");
    for (const rel of [
      "uat-studio/catalog/types.ts",
      "uat-studio/catalog/path.ts",
      "uat-studio/catalog/coverage.ts",
      "uat-studio/catalog/terms.ts",
      "uat-studio/catalog/recipes.ts",
      "uat-studio/catalog/ui-surface-manifest.json",
    ]) {
      const text = readFileSync(resolve(repoRoot, rel), "utf8");
      expect(text.includes("TBD"), rel).toBe(false);
      expect(text.includes("TODO"), rel).toBe(false);
    }
  });
});
