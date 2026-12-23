import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  A13_ACTIONS,
  A13_PAGE,
  A13_PREDICTION,
  AREAS,
  CASE_A_ACTIONS,
  CASE_A_PREDICTION,
  CASE_A_PREP,
  CASE_B_ACTIONS,
  CASE_B_PREDICTION,
  CASE_B_PREP,
  CHROME_AR,
  CHROME_EN,
  DATA_LAB_ACTIONS,
  DATA_LAB_COPY,
  GLOSS_TEXT,
  HELP_CONTENT,
  HOME_CONTENT,
  HOME_PROMISES,
  HOME_WALL_CARDS,
  NOTES_CONTENT,
  PREDICTIONS,
  RECIPES,
  SCREENS,
  STATES_CONTENT,
  TERMS,
  VERIFIER_IDS,
  VERIFIER_SPECS,
  getCatalogSummary,
} from "../catalog/l5/index.ts";

const repoRoot = resolve(import.meta.dir, "../..");
const buildDir = resolve(repoRoot, "design/uat-redesign/build");

function normCopy(input: string): string {
  return String(input)
    .replace(/\r/g, "")
    .replace(/^\s*[-*]\s+/gm, "")
    .replace(/^\s*\d+\.\s+/gm, "")
    .replace(/\*\*/g, "")
    .replace(/`/g, "")
    .replace(/[“”"]/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

function sliceBetween(text: string, startRegex: RegExp, endRegex: RegExp): string {
  const match = startRegex.exec(text);
  if (!match) return "";
  const rest = text.slice(match.index + match[0].length);
  const end = endRegex.exec(rest);
  return end ? rest.slice(0, end.index) : rest;
}

function readView(name: string): string {
  return readFileSync(resolve(repoRoot, "uat-studio/web/src/views", name), "utf8");
}

describe("L5 catalog slice — WP-09/WP-10", () => {
  test("catalog summary and 42 implemented screens with exact data/steps.md metadata", () => {
    expect(getCatalogSummary()).toEqual({ screens: 42, steps: 18, areas: 18, actions: 3, verifiers: 40 });
    expect(SCREENS.length).toBe(42);
    expect(new Set(SCREENS.map((s) => s.id)).size).toBe(42);
    expect(new Set(SCREENS.map((s) => s.path)).size).toBe(42);
    expect(SCREENS.every((s) => s.id && s.path.startsWith("/") && s.title && s.wallCaption)).toBe(true);
    const stepsMd = readFileSync(resolve(buildDir, "data/steps.md"), "utf8");
    const expected: Array<{ id: string; path: string; title: string; wallCaption: string; nextPath: string | null }> = [];
    let inTable = false;
    for (const line of stepsMd.split(/\r?\n/)) {
      if (line.startsWith("## Global routes")) { inTable = true; continue; }
      if (inTable && line.startsWith("## ")) break;
      if (!inTable || !line.startsWith("| `")) continue;
      const cells = line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
      if (cells.length < 5) continue;
      const unh = (s: string) => s.replace(/^`|`$/g, "");
      expected.push({
        id: unh(cells[0]),
        path: unh(cells[1]),
        title: cells[2],
        wallCaption: unh(cells[3]),
        nextPath: cells[4] === "`null`" ? null : unh(cells[4]),
      });
    }
    expect(expected.length).toBe(42);
    expect(SCREENS.map((s) => ({ id: s.id, path: s.path, title: s.title, wallCaption: s.wallCaption, nextPath: s.nextPath }))).toEqual(expected);
    expect(SCREENS.filter((s) => s.id.startsWith("case-b")).map((s) => [s.id, s.path, s.nextPath])).toEqual([
      ["case-b", "/case-b", "/case-b/0"],
      ["case-b-step-0", "/case-b/0", "/case-b/1"],
      ["case-b-step-1", "/case-b/1", "/case-b/2"],
      ["case-b-step-2", "/case-b/2", "/case-b/3"],
      ["case-b-step-3", "/case-b/3", "/case-b/4"],
      ["case-b-step-4", "/case-b/4", "/areas/A13"],
    ]);
    const home = SCREENS.find((s) => s.path === "/");
    expect(home?.title).toBe("Grow the Machine — The Part Wall");
    expect(home?.wallCaption).toBe("the bare rail");
    expect(home?.nextPath).toBe("/case-a");
    const paths = new Set(SCREENS.map((s) => s.path));
    for (const required of [
      "/", "/case-a", "/case-a/1", "/case-a/2", "/case-a/3", "/case-a/4", "/case-a/5",
      "/case-a/6", "/case-a/7", "/case-b", "/case-b/0", "/case-b/1", "/case-b/2",
      "/case-b/3", "/case-b/4", "/areas", "/data-lab", "/data-lab/actions/prepare-case-a",
      "/data-lab/actions/reset-case-a", "/data-lab/actions/find-case-b", "/states", "/help",
      "/reset", "/notes",
    ]) {
      expect(paths.has(required)).toBe(true);
    }
    for (let i = 1; i <= 18; i += 1) expect(paths.has(`/areas/A${String(i).padStart(2, "0")}`)).toBe(true);
  });

  test("every screen is free of banned/retired wording", () => {
    const surface = JSON.stringify({
      SCREENS,
      AREAS,
      CASE_A_ACTIONS,
      CASE_B_ACTIONS,
      CASE_B_PREP,
      CASE_B_PREDICTION,
      PREDICTIONS,
      A13_ACTIONS,
      DATA_LAB_ACTIONS,
      HOME_CONTENT,
      TERMS,
      CHROME_EN,
      CHROME_AR,
      RECIPES,
      STATES_CONTENT,
      HELP_CONTENT,
      NOTES_CONTENT,
    });
    for (const banned of [
      "RustParityStatus", "RUST_501", "RUST-501", "DEV-", "AML & Compliance",
      "localhost:5101", "localhost:5102", "localhost:5103", "localhost:5104",
      "[object Object]", "TBD", "TODO", "18 acts", "80 steps", "550 checks",
      "27 Data Lab", "RUST_DEVIATIONS", "case-b-owner-ready",
    ]) {
      expect(surface.includes(banned)).toBe(false);
    }
    expect(/orphan[- ]sweep/i.test(surface)).toBe(false);
  });

  test("areas have all typed fields and canonical wallName/title/wallCaption", () => {
    expect(AREAS.length).toBe(18);
    expect(AREAS.map((a) => a.id)).toEqual(Array.from({ length: 18 }, (_, i) => `A${String(i + 1).padStart(2, "0")}`));
    const verifierSet = new Set(VERIFIER_IDS);
    for (const area of AREAS) {
      expect(area.path).toBe(`/areas/${area.id}`);
      expect(area.title).toBe(`${area.id} — ${area.wallName}`);
      expect(area.wallName.includes(" (")).toBe(false);
      expect(area.title.includes(" (")).toBe(false);
      const meta = SCREENS.find((s) => s.id === `area-${area.id}`);
      expect(meta?.title).toBe(area.title);
      expect(meta?.wallCaption).toBe(area.wallCaption);
      for (const field of [area.redTag, area.missingPart, area.wallPicture, area.surface, area.strain]) {
        expect(typeof field).toBe("string");
        expect(field.trim().length).toBeGreaterThan(0);
      }
      expect(area.related.length).toBeGreaterThan(0);
      expect(area.related.every((r) => r.label.length > 0 && r.href.startsWith("/"))).toBe(true);
      expect(area.folds.length).toBe(2);
      expect(area.folds.map((f) => f.title)).toEqual(["How it works", "Proof"]);
      const fa = area.firstAction;
      expect(fa.id).toBe(`area-${area.id.toLowerCase()}-first`);
      expect(fa.facts).toBeTruthy();
      for (const key of ["where", "do", "enter", "see", "meaning", "ifNot"] as const) {
        expect(fa.facts[key].trim().length).toBeGreaterThan(0);
      }
      expect(fa.folds.length).toBe(2);
      expect(fa.obstacles).toEqual([]);
      expect(fa.verifierIds.length).toBeGreaterThan(0);
      expect(area.verifierIds.every((id) => verifierSet.has(id))).toBe(true);
      if (area.id === "A13") expect(area.verifierIds.length).toBe(6);
      else expect(area.verifierIds.length).toBe(1);
    }
  });

  test("Case A has 7 actions with six facts, two folds, plates and authored obstacle distribution", () => {
    expect(CASE_A_ACTIONS.length).toBe(7);
    expect(CASE_A_ACTIONS.map((a) => a.id)).toEqual(Array.from({ length: 7 }, (_, i) => `case-a-${i + 1}`));
    expect(CASE_A_ACTIONS.map((a) => a.plate)).toEqual([
      "Pay counter", "Unknown lamp", "Twin books", "Rehearsal stage",
      "Rehearsal bank hold/approve", "Inquiry window", "Idempotency latch",
    ]);
    expect(CASE_A_ACTIONS.map((a) => a.obstacles.length)).toEqual([3, 0, 1, 2, 0, 1, 0]);
    expect(CASE_A_ACTIONS.reduce((sum, a) => sum + a.obstacles.length, 0)).toBe(7);
    const verifierSet = new Set(VERIFIER_IDS);
    for (const action of CASE_A_ACTIONS) {
      expect(action.title.startsWith(`Action ${action.id.split("-").pop()} · `)).toBe(true);
      for (const key of ["where", "do", "enter", "see", "meaning", "ifNot"] as const) {
        expect(action.facts[key].trim().length).toBeGreaterThan(0);
      }
      expect(action.folds.map((f) => f.key)).toEqual(["howItWorks", "proof"]);
      expect(action.folds.map((f) => f.title)).toEqual(["How it works", "Proof"]);
      expect(action.folds.every((f) => f.body.trim().length > 0)).toBe(true);
      expect(action.verifierIds.length).toBeGreaterThan(0);
      expect(action.verifierIds.every((id) => verifierSet.has(id))).toBe(true);
    }
    expect(CASE_A_PREDICTION.options.length).toBe(3);
    expect(CASE_A_PREDICTION.note).toBe("Prediction only; nothing is recorded as a product result.");
    expect(CASE_A_PREP.readyLines.length).toBe(2);
    expect(CASE_A_PREP.preparations.length).toBe(3);
    expect(CASE_A_PREP.fieldLabel).toBe("Your sbx_ link key");
  });

  test("A13 has 6 actions, prediction, exact obstacle distribution and full page copy", () => {
    expect(A13_ACTIONS.length).toBe(6);
    expect(A13_ACTIONS.map((a) => a.id)).toEqual(Array.from({ length: 6 }, (_, i) => `a13-${i + 1}`));
    expect(A13_ACTIONS.map((a) => a.obstacles.length)).toEqual([3, 0, 0, 1, 0, 4]);
    expect(A13_ACTIONS.reduce((sum, a) => sum + a.obstacles.length, 0)).toBe(8);
    const verifierSet = new Set(VERIFIER_IDS);
    for (const action of A13_ACTIONS) {
      expect(action.plate).toBeTruthy();
      for (const key of ["where", "do", "enter", "see", "meaning", "ifNot"] as const) {
        expect(action.facts[key].trim().length).toBeGreaterThan(0);
      }
      expect(action.folds.map((f) => f.key)).toEqual(["howItWorks", "proof"]);
      expect(action.folds.every((f) => f.body.trim().length > 0)).toBe(true);
      expect(action.verifierIds.every((id) => verifierSet.has(id))).toBe(true);
    }
    expect(A13_PREDICTION.options.length).toBe(3);
    expect(A13_PREDICTION.note).toBe("Prediction only; nothing is recorded as a product result.");
    expect(A13_PAGE.h1).toBe("A13 — Fireproof vault & time machine");
    expect(A13_PAGE.goalHeadings.length).toBe(3);
    expect(A13_PAGE.provedBullets.length).toBe(3);
    expect(A13_PAGE.dataLabNote).toContain("There is no Data Lab action for A13");
  });

  test("terms, recipes, chrome and predictions metadata are complete", () => {
    expect(TERMS.length).toBe(184);
    expect(new Set(TERMS.map((t) => t.term.toLowerCase())).size).toBe(TERMS.length);
    for (const term of TERMS) {
      expect(term.term.length).toBeGreaterThan(0);
      expect(term.full.length).toBeGreaterThan(0);
      expect(term.ref.length).toBeGreaterThan(0);
      const words = term.short.trim().split(/\s+/).length;
      expect(words).toBeGreaterThanOrEqual(5);
      expect(words).toBeLessThanOrEqual(12);
    }
    expect(RECIPES.length).toBe(8);
    expect(RECIPES.map((r) => r.id)).toEqual(["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8"]);
    for (const recipe of RECIPES) {
      expect(recipe.title.length).toBeGreaterThan(0);
      for (const key of ["where", "do", "enter", "see", "meaning", "ifNot"] as const) {
        expect(recipe.facts[key].trim().length).toBeGreaterThan(0);
      }
    }
    expect(Object.keys(CHROME_EN).length).toBeGreaterThanOrEqual(45);
    expect(Object.keys(CHROME_EN).sort()).toEqual(Object.keys(CHROME_AR).sort());
    expect(CHROME_EN.brand).toBe("THE PART WALL");
    expect(CHROME_EN.languageSwitch).toBe("العربية");
    expect(CHROME_AR.languageSwitch).toBe("English");
    expect(CHROME_EN.progressVisited).toBe("{visited} of {total} screens visited");
    expect(PREDICTIONS.caseA).toEqual(CASE_A_PREDICTION);
    expect(PREDICTIONS.caseB).toEqual(CASE_B_PREDICTION);
    expect(PREDICTIONS.a13).toEqual(A13_PREDICTION);
  });

  test("Case B has prep, prediction, 5 steps with exact obstacle distribution and required copy", () => {
    expect(CASE_B_ACTIONS.length).toBe(5);
    expect(CASE_B_ACTIONS.map((a) => a.id)).toEqual(["case-b-0", "case-b-1", "case-b-2", "case-b-3", "case-b-4"]);
    expect(CASE_B_ACTIONS.map((a) => a.plate)).toEqual([
      null, "Red confidential room", "Role badge lock", "One-way mirror", "Marker on the payment",
    ]);
    expect(CASE_B_ACTIONS.map((a) => a.obstacles.length)).toEqual([2, 3, 1, 1, 0]);
    expect(CASE_B_ACTIONS.reduce((sum, a) => sum + a.obstacles.length, 0)).toBe(7);
    expect(CASE_B_ACTIONS.map((a) => a.verifierIds)).toEqual([
      [],
      ["case-b-reviewer-list", "case-b-reviewer-detail"],
      ["case-b-operator-denied"],
      ["case-b-merchant-row"],
      ["case-b-same-record"],
    ]);
    const verifierSet = new Set(VERIFIER_IDS);
    for (const action of CASE_B_ACTIONS) {
      expect(action.title.startsWith(`Step B${action.id.split("-").pop()} · `)).toBe(true);
      for (const key of ["where", "do", "enter", "see", "meaning", "ifNot"] as const) {
        expect(action.facts[key].trim().length).toBeGreaterThan(0);
      }
      expect(action.folds.map((f) => f.key)).toEqual(["howItWorks", "proof"]);
      expect(action.folds.map((f) => f.title)).toEqual(["How it works", "Proof"]);
      expect(action.folds.every((f) => f.body.trim().length > 0)).toBe(true);
      expect(action.verifierIds.every((id) => verifierSet.has(id))).toBe(true);
    }
    expect(CASE_B_ACTIONS[0]?.verifierIds).toEqual([]);
    expect(CASE_B_ACTIONS[1]?.verifierIds).toEqual(["case-b-reviewer-list", "case-b-reviewer-detail"]);
    expect(CASE_B_PREDICTION.question).toBe(
      "A suspicious-payment case is opened. What must stand between the file and everyone else?",
    );
    expect(CASE_B_PREDICTION.options).toEqual([
      "A — A note asking staff not to tell anyone.",
      "B — A locked room with named key-holders, a second lock at every door, and a one-way mirror that shows the shop only its own payment row.",
      "C — Delete the case so nobody can see it.",
    ]);
    expect(CASE_B_PREDICTION.answer).toBe(
      "B. The lock is enforced twice (edge and core), on the menu, on the route and on the API; the shop sees only its own ordinary payment row and is never told why.",
    );
    expect(CASE_B_PREDICTION.note).toBe("Prediction only; nothing is recorded as a product result.");
    expect(CASE_B_PREP.h1).toBe("Case B — The confidential file");
    expect(CASE_B_PREP.wallCaption).toBe("the red room");
    expect(CASE_B_PREP.verifierId).toBe("case-b-lookup");
    expect(CASE_B_PREP.viewpoints.length).toBe(4);
    expect(CASE_B_PREP.readyLines.length).toBe(3);
    expect(CASE_B_PREP.lookupReminderHeading).toBe("Case B identifiers found");
    const serialized = JSON.stringify({ CASE_B_ACTIONS, CASE_B_PREP, CASE_B_PREDICTION });
    for (const required of [
      "Governance → AML Cases",
      "reviewer_notes",
      "Created",
      "substatus",
      "AML_HOLD",
      "The merchant screen displays only Created; it does not render AML_HOLD anywhere.",
      "uat.caseb.owner@uat.local",
      "/data-lab/actions/find-case-b",
    ]) {
      expect(serialized.includes(required)).toBe(true);
    }
    expect(serialized.includes("AML & Compliance")).toBe(false);
    expect(serialized.includes("case-b-owner-ready")).toBe(false);
  });

  test("Case B views render prediction, prep-only button switches, verify cards and Use last lookup", () => {
    const caseBView = readView("caseB.ts");
    const mainSource = readFileSync(resolve(repoRoot, "uat-studio/web/src/main.ts"), "utf8");
    const verifySource = readFileSync(resolve(repoRoot, "uat-studio/web/src/verify.ts"), "utf8");
    expect(caseBView).toContain("renderPrediction(ctx, CASE_B_PREDICTION");
    expect(caseBView).toContain('"aria-pressed": "true"');
    expect(caseBView).toContain('"aria-pressed": "false"');
    expect(caseBView).toContain('"By hand"');
    expect(caseBView).toContain('"Data Lab (quick)"');
    expect(caseBView).toContain("prep-switch");
    expect(caseBView).toContain("attachUseLastLookup");
    expect(caseBView).toContain('"Use last lookup"');
    expect(caseBView).toContain("disabled: true");
    expect(caseBView).toContain('params.includes("caseId")');
    expect(caseBView).toContain("getLastCaseBLookup()");
    expect(caseBView).toContain("prep.lookupReminderHeading");
    expect(caseBView).toContain("for (const checkId of action.verifierIds)");
    expect(caseBView).not.toContain("<form");
    expect(caseBView).not.toContain("<select");
    expect(caseBView).not.toContain("<textarea");
    const actionSource = caseBView.slice(caseBView.indexOf("export function renderCaseBAction"));
    expect(actionSource.includes("By hand")).toBe(false);
    expect(actionSource.includes("Data Lab (quick)")).toBe(false);
    expect(actionSource.includes("prep-switch")).toBe(false);
    expect(actionSource.includes("renderPrediction")).toBe(false);
    expect(mainSource).toContain('case "case-b":');
    expect(mainSource).toContain('screen.id.startsWith("case-b-step-")');
    expect(mainSource).toContain("renderCaseBAction(ctx, action, number)");
    // Every caseId? card gets labelled Case id input + Use last lookup; case-b-lookup has no params/inputs.
    const caseIdSpecs = Object.values(VERIFIER_SPECS)
      .filter((spec) => spec.params.includes("caseId"))
      .map((spec) => spec.checkId)
      .sort();
    expect(caseIdSpecs).toEqual([
      "case-b-merchant-row", "case-b-operator-denied", "case-b-reviewer-detail",
      "case-b-reviewer-list", "case-b-same-record",
    ]);
    expect(VERIFIER_SPECS["case-b-lookup"]?.params).toEqual([]);
    expect(VERIFIER_SPECS["case-b-merchant-row"]?.params).toEqual(["caseId", "reference"]);
    for (const id of caseIdSpecs) {
      expect(caseBView).toContain('params.includes("caseId")');
      expect(VERIFIER_IDS.includes(id)).toBe(true);
    }
    expect(verifySource).toContain('dataset: { verifyCard: "true", checkId: options.checkId }');
    expect(verifySource).toContain('caseId: "Case id"');
    expect(verifySource).toContain('reference: "Reference"');
    expect(verifySource).toContain('h("label", { htmlFor: inputId }, labelText)');
    expect(verifySource).toContain('type: "text"');
    // Find-case-b result joins allowedRole with " or " and includes the accounts line.
    const dataLabView = readView("dataLab.ts");
    expect(dataLabView).toContain('.join(" or ")');
    expect(dataLabView).toContain('accounts: ${String(accounts.operator');
    expect(HOME_CONTENT.startSection.some((s) => s.href === "/case-b")).toBe(true);
    // B0 is observational: no verifier card and the view renders the authored fallback note.
    expect(CASE_B_ACTIONS[0]?.verifierIds).toEqual([]);
    expect(caseBView).toContain("No read-only verifier for the human action");
    expect(caseBView).toContain("action.verifierIds.length === 0");
  });

  test("DATA_LAB_ACTIONS metadata and exact page copy", () => {
    expect(DATA_LAB_ACTIONS.map((a) => a.id)).toEqual(["prepare-case-a", "reset-case-a", "find-case-b"]);
    expect(DATA_LAB_ACTIONS[0]?.confirmPhrase).toBe("PREPARE CASE A");
    expect(DATA_LAB_ACTIONS[1]?.confirmPhrase).toBe("RESET CASE A");
    expect(DATA_LAB_ACTIONS[2]?.confirmPhrase).toBeNull();
    expect(DATA_LAB_ACTIONS[2]?.mutates).toBe(false);
    expect(DATA_LAB_COPY.banner).toBe("Preparation only — Data Lab never performs the behaviour under test.");
    expect(DATA_LAB_COPY.prepare.criteria.map((c) => c.code)).toEqual([
      "CREDENTIALS_PRESENT", "ADMIN_LOGIN", "SANDBOX_PLANE", "FAKE_RAILS_REACHABLE", "API_CONTRACT",
    ]);
    expect(DATA_LAB_COPY.find.criteria.map((c) => c.code)).toEqual([
      "CREDENTIALS_PRESENT", "AML_READ", "OPERATOR_ACCOUNT", "MERCHANT_ACCOUNT",
    ]);
    expect(DATA_LAB_COPY.prepare.failedLine).toBe(
      "Preflight failed — Run is disabled until the failed check is fixed.",
    );
  });

  test("Home content contains all promises, six+ story paragraphs, 18 outlines and exact limits", () => {
    expect(HOME_CONTENT.h1).toBe("Grow the Machine — The Part Wall");
    expect(HOME_CONTENT.eyebrow).toBe("THE PART WALL");
    expect(HOME_CONTENT.primaryCta).toBe("Start here: Case A — the bank goes quiet");
    expect(HOME_CONTENT.secondaryCtas).toEqual([
      "Then Case B — the confidential file",
      "Open A13 — vault & backups",
    ]);
    expect(HOME_CONTENT.legend.length).toBe(4);
    expect(HOME_CONTENT.everydayPayment.length).toBeGreaterThanOrEqual(6);
    expect(HOME_CONTENT.everydayPayment.join(" ")).toContain("That is the whole machine.");
    expect(HOME_CONTENT.sectionHeadings).toEqual([
      "One everyday payment on the bare rail",
      "Who stands where",
      "Six promises the machine keeps",
      "What hangs on the wall — all 18 outlines are open",
      "Where to start on day one",
      "What this test server cannot prove",
    ]);
    expect(HOME_CONTENT.promises.length).toBe(6);
    expect(HOME_PROMISES).toEqual(HOME_CONTENT.promises.map((p) => p.heading));
    expect(HOME_PROMISES).toContain("Never charge a buyer twice for the same request.");
    expect(HOME_PROMISES).toContain("Nothing important is lost, forgotten or left lying at 3 a.m.");
    expect(HOME_CONTENT.promises.every((p) => p.pain.length > 0 && p.parts.length > 0 && p.links.length > 0)).toBe(true);
    expect(HOME_CONTENT.whoStandsWhere.length).toBe(6);
    expect(HOME_CONTENT.wallGroups.length).toBe(4);
    const homeAreas = HOME_CONTENT.wallGroups.flatMap((g) => g.areas).sort();
    expect(homeAreas).toEqual(Array.from({ length: 18 }, (_, i) => `A${String(i + 1).padStart(2, "0")}`));
    expect(Object.keys(HOME_WALL_CARDS).length).toBe(18);
    for (const id of homeAreas) {
      expect(HOME_WALL_CARDS[id]?.name ?? "").toBe(AREAS.find((a) => a.id === id)?.wallName ?? "");
      expect(HOME_WALL_CARDS[id]?.redTag.length).toBeGreaterThan(0);
      expect(HOME_WALL_CARDS[id]?.description.length).toBeGreaterThan(0);
    }
    expect(HOME_CONTENT.startSection.some((s) => s.href === "/case-a")).toBe(true);
    expect(HOME_CONTENT.startSection.some((s) => s.href === "/case-b")).toBe(true);
    expect(HOME_CONTENT.states.loading).toBe("Loading the wall…");
    expect(HOME_CONTENT.states.empty).toBe("The wall could not load. Reload the page.");

    const homeMd = readFileSync(resolve(buildDir, "screens/01-home.md"), "utf8");
    const sec6 = sliceBetween(homeMd, /^### Section 6[^\n]*\n/m, /^### /m);
    const authoredLimits = sec6
      .split(/\r?\n/)
      .map((l) => l.match(/^\s*-\s+(.*)$/)?.[1] ?? null)
      .filter((x): x is string => x !== null)
      .map(normCopy);
    expect(HOME_CONTENT.limits.map(normCopy)).toEqual(authoredLimits);
  });

  test("states, help and notes match the authored screens", () => {
    expect(STATES_CONTENT.h1).toBe("If something goes wrong");
    expect(STATES_CONTENT.statusLines).toEqual([
      "Passed. The server read the real state and every expected fact matched.",
      "Failed. The server read the real state and one or more expected facts did not match. Read the observed lines below, fix the cause, then press Check now again.",
      "Blocked. The check could not run. Read the reason and fix, then press Check now again.",
      "NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass.",
    ]);
    expect(STATES_CONTENT.states.map((s) => s.label)).toEqual(["Passed", "Failed", "Blocked", "NOT VERIFIED"]);
    expect(STATES_CONTENT.states.every((s) => s.meaning.length > 0 && s.advice.length > 0)).toBe(true);
    expect(STATES_CONTENT.wording.length).toBeGreaterThanOrEqual(20);
    expect(STATES_CONTENT.moneyDefectRule).toContain("Record the timestamp (UTC), ids");

    const statesMd = readFileSync(resolve(buildDir, "screens/09-states.md"), "utf8");
    const money = normCopy(statesMd.split(/^## Money-defect stop rule\s*\n/m)[1] ?? "");
    expect(normCopy(STATES_CONTENT.moneyDefectRule)).toBe(money.endsWith(" ") ? money.trim() : money.slice(0, money.length));

    expect(HELP_CONTENT.h1).toBe("How to read this wall");
    expect(HELP_CONTENT.sections.map((s) => s.title)).toEqual([
      "The wall", "Terms", "Action blocks", "Folds", "By hand and Data Lab",
      "Read-only verification", "Secrets", "Language", "Direct links", "Where the records live",
    ]);
    expect(HELP_CONTENT.sections.every((s) => s.body.length > 0)).toBe(true);

    expect(NOTES_CONTENT.h1).toBe("Notes and limits");
    expect(NOTES_CONTENT.sections.map((s) => s.title)).toEqual([
      "Honest product limits", "Single-host limits (A13)", "Seed notes", "What the tester does with findings",
    ]);
    expect(NOTES_CONTENT.sections.map((s) => s.lines.length)).toEqual([10, 4, 3, 1]);
    expect(NOTES_CONTENT.sections[3]?.lines[0]).toContain("Record your own notes in your working document.");
    const notesText = NOTES_CONTENT.sections.flatMap((s) => s.lines).join("\n");
    for (const token of ["XLSX_PARSER_UNAVAILABLE", "SERVER_PDF_NOT_CONFIGURED", "REPORT_SCHEMA_NOT_CONFIRMED", "NOT VERIFIED"]) {
      expect(notesText.includes(token)).toBe(true);
    }
  });

  test("states/help/notes/reset view copy tests", () => {
    const statesView = readView("states.ts");
    const helpView = readView("help.ts");
    const notesView = readView("notes.ts");
    const resetView = readView("reset.ts");
    expect(statesView).toContain("The four verification states");
    expect(statesView).toContain("Common blocked and failure wording (exact, with fixes)");
    expect(statesView).toContain("Money-defect stop rule");
    expect(helpView).toContain("renderHelp");
    expect(helpView).toContain("HELP_CONTENT.sections");
    expect(notesView).toContain("NOTES_CONTENT.sections");
    expect(notesView).toContain("Back to Home");
    expect(resetView).toContain("Reset my progress");
    expect(resetView).toContain("Progress reset. Only visit marks were cleared.");
    expect(resetView).toContain("Open Reset Case A preparation (Data Lab)");
    expect(resetView).toContain("Open Recipe R1 on Case A");
    expect(resetView).toContain("does not change any product data");
    const helpMd = readFileSync(resolve(buildDir, "screens/10-reset-help-notes.md"), "utf8");
    expect(normCopy(helpMd)).toContain(normCopy("How to read this wall"));
  });

  test("glossText: deterministic, longest match, boundaries, meta terms and first-use chips", () => {
    const seen = new Set<string>();
    const first = GLOSS_TEXT("A Payment gateway keeps a ledger.", seen);
    const firstTerm = first.find((n) => n.type === "term");
    expect(firstTerm?.term?.term).toBe("Payment gateway");
    expect(firstTerm?.glossed).toBe(true);
    expect(seen.has("Payment gateway")).toBe(true);
    const second = GLOSS_TEXT("Another payment gateway appears.", seen);
    const secondTerm = second.find((n) => n.type === "term");
    expect(secondTerm?.term?.term).toBe("Payment gateway");
    expect(secondTerm?.glossed).toBe(false);

    // longest match wins at the earliest offset
    const longest = GLOSS_TEXT("A Wallet and Fake Rails portal and Payment gateway.", new Set());
    const terms = longest.filter((n) => n.type === "term").map((n) => n.term?.term);
    expect(terms).toContain("Wallet");
    expect(terms).not.toContain("WAL");
    expect(terms).toContain("Fake Rails portal");
    expect(terms).toContain("Payment gateway");
    expect(terms).not.toContain("Gateway");

    // ASCII word boundary: no match inside a larger word
    const boundary = GLOSS_TEXT("Payment gateways and WalletX.", new Set());
    expect(boundary.every((n) => n.type === "text")).toBe(true);

    // regex metacharacters are literal phrase text
    for (const metaTerm of ["Wildcard authority *", "sandbox:write", "STR / LTR"]) {
      const nodes = GLOSS_TEXT(`Use ${metaTerm} here.`, new Set());
      expect(nodes.some((n) => n.type === "term" && n.term?.term === metaTerm)).toBe(true);
    }
    const wrong = GLOSS_TEXT("Wildcard authorityx anything and sandboxXwrite.", new Set());
    expect(wrong.every((n) => n.type === "text")).toBe(true);

    // every canonical term matches itself exactly
    for (const term of TERMS) {
      const nodes = GLOSS_TEXT(`Text ${term.term} text`, new Set());
      expect(nodes.some((n) => n.type === "term" && n.term?.term === term.term)).toBe(true);
    }

    // empty input and preserving plain text
    expect(GLOSS_TEXT("", new Set())).toEqual([]);
    expect(GLOSS_TEXT("plain words", new Set())).toEqual([{ type: "text", text: "plain words" }]);

    // wall-card descriptions produce term nodes when glossed (they are sibling <p>, not inside anchors)
    const wallDescNodes = GLOSS_TEXT(HOME_WALL_CARDS.A18.description, new Set());
    expect(wallDescNodes.some((n) => n.type === "term")).toBe(true);
    const homeView = readView("home.ts");
    expect(homeView).toContain('h("a", { href: `/areas/${areaId}` }');
    expect(homeView).toContain('class: "wall-card-desc"');
    expect(homeView).toContain("description.appendChild(ctx.gloss(card.description))");
    const glossSource = readFileSync(resolve(repoRoot, "uat-studio/web/src/gloss.ts"), "utf8");
    expect(glossSource).toContain("preventDefault()");
    expect(glossSource).toContain("stopPropagation()");
    expect(glossSource).toContain("data-term-panel");
  });

  test("verifier ids referenced by every action/area exist in VERIFIER_SPECS", () => {
    const verifierSet = new Set(VERIFIER_IDS);
    expect(verifierSet.size).toBe(40);
    expect(Object.keys(VERIFIER_SPECS).length).toBe(40);
    for (const list of [CASE_A_ACTIONS, CASE_B_ACTIONS, A13_ACTIONS, AREAS]) {
      for (const item of list) {
        for (const id of item.verifierIds) expect(verifierSet.has(id)).toBe(true);
      }
    }
    expect(CASE_B_ACTIONS.length).toBe(5);
  });
});
