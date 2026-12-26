import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const uatDir = process.argv[2];
const stepsMdPath = process.argv[3];
if (!uatDir || !stepsMdPath) {
  console.error("FAIL: usage: gate-08-content-check.ts <uat-studio-dir> <data/steps.md>");
  process.exit(2);
}

let failures = 0;
function check(name: string, condition: boolean, detail?: string) {
  if (condition) {
    console.log(`PASS: ${name}`);
  } else {
    failures += 1;
    console.log(`FAIL: ${name}${detail ? ` — ${detail}` : ""}`);
  }
}

let mod: any;
try {
  mod = await import(pathToFileURL(join(uatDir, "catalog/l5/index.ts")).href);
} catch (error) {
  console.log(`FAIL: cannot import catalog/l5/index.ts — ${(error as Error).message}`);
  process.exit(1);
}

const requiredExports = [
  "SCREENS", "AREAS", "CASE_A_ACTIONS", "CASE_B_ACTIONS", "A13_ACTIONS",
  "DATA_LAB_ACTIONS", "HOME_CONTENT", "HOME_PROMISES", "TERMS", "VERIFIER_IDS", "VERIFIER_SPECS",
  "CHROME_EN", "CHROME_AR", "RECIPES", "PREDICTIONS", "STATES_CONTENT",
  "HELP_CONTENT", "NOTES_CONTENT", "GLOSS_TEXT", "getCatalogSummary",
];
for (const name of requiredExports) {
  check(`export ${name} exists`, name in mod);
}
if (failures > 0) process.exit(1);

const factKeys = ["where", "do", "enter", "see", "meaning", "ifNot"] as const;
function hasSixFacts(facts: any): boolean {
  if (!facts || typeof facts !== "object") return false;
  return factKeys.every((k) => typeof facts[k] === "string" && facts[k].trim().length > 0);
}
function nonEmpty(s: any): boolean {
  return typeof s === "string" && s.trim().length > 0;
}
function hasTwoFolds(folds: any, where: string): boolean {
  if (!Array.isArray(folds) || folds.length !== 2) return false;
  const keys = folds.map((f) => f?.key).sort();
  const titles = folds.map((f) => f?.title);
  return JSON.stringify(keys) === JSON.stringify(["howItWorks", "proof"])
    && titles.includes("How it works") && titles.includes("Proof")
    && folds.every((f) => nonEmpty(f?.body));
}
function validateAction(a: any, where: string): string[] {
  const bad: string[] = [];
  if (!nonEmpty(a?.id)) bad.push("id");
  if (!nonEmpty(a?.title)) bad.push("title");
  if (!hasSixFacts(a?.facts)) bad.push("facts");
  if (!hasTwoFolds(a?.folds, where)) bad.push("folds");
  if (!Array.isArray(a?.obstacles) || !a.obstacles.every(nonEmpty)) bad.push("obstacles");
  if (!Array.isArray(a?.verifierIds)) bad.push("verifierIds");
  return bad.map((b) => `${where}.${a?.id ?? "?"}.${b}`);
}

const expectedVerifierIds = [
  "a13-backup-overview", "a13-delta-status", "a13-limits", "a13-restore-drill",
  "a13-vault-controls", "a13-vault-summary",
  "area-a01-jobs-outbox", "area-a02-routes", "area-a03-merchants", "area-a04-pay-summary",
  "area-a05-transactions", "area-a06-journal-entry", "area-a07-cashouts", "area-a08-approvals",
  "area-a09-aml-queue", "area-a10-aml-reports", "area-a11-operator-cases", "area-a12-fake-rails",
  "area-a14-platform-settings", "area-a15-users", "area-a16-communication", "area-a17-portals",
  "area-a18-guide",
  "case-a-bank-approve", "case-a-healthy-scenario", "case-a-initiate", "case-a-no-charge",
  "case-a-ready", "case-a-replay", "case-a-resolved", "case-a-timeout",
  "case-b-lookup", "case-b-merchant-row", "case-b-operator-denied", "case-b-reviewer-detail",
  "case-b-reviewer-list", "case-b-same-record",
  "datalab-case-a-ready", "datalab-case-b-ready", "datalab-credentials",
];

const summary = mod.getCatalogSummary();
check("getCatalogSummary exact counts", summary?.screens === 42 && summary?.steps === 18 && summary?.areas === 18 && summary?.actions === 3 && summary?.verifiers === 40, JSON.stringify(summary));
check("SCREENS length matches summary", Array.isArray(mod.SCREENS) && mod.SCREENS.length === 42);

// Parse the canonical screen metadata table from data/steps.md.
const stepsMd = readFileSync(stepsMdPath, "utf8");
const expectedScreens: Array<{ id: string; path: string; title: string; wallCaption: string; nextPath: string | null }> = [];
let inTable = false;
for (const line of stepsMd.split(/\r?\n/)) {
  if (line.startsWith("## Global routes")) { inTable = true; continue; }
  if (inTable && line.startsWith("## ")) break;
  if (!inTable || !line.startsWith("| `")) continue;
  const cells = line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
  if (cells.length < 5) continue;
  const unh = (s: string) => s.replace(/^`|`$/g, "");
  expectedScreens.push({
    id: unh(cells[0]), path: unh(cells[1]), title: cells[2], wallCaption: unh(cells[3]),
    nextPath: cells[4] === "`null`" ? null : unh(cells[4]),
  });
}
check("steps.md provides 42 screen metadata rows", expectedScreens.length === 42, `got ${expectedScreens.length}`);
const screens: any[] = mod.SCREENS;
check("SCREENS metadata exactly matches data/steps.md (ids, paths, titles, wallCaption, nextPath)",
  JSON.stringify(screens.map((s) => ({ id: s?.id, path: s?.path, title: s?.title, wallCaption: s?.wallCaption, nextPath: s?.nextPath }))) === JSON.stringify(expectedScreens));
check("SCREENS ids and paths unique", new Set(screens.map((s) => s?.id)).size === screens.length && new Set(screens.map((s) => s?.path)).size === screens.length);
const requiredPaths = expectedScreens.map((s) => s.path);
const missingPaths = requiredPaths.filter((p) => !screens.some((s) => s?.path === p));
check("SCREENS covers every required route", missingPaths.length === 0, `missing: ${missingPaths.join(", ")}`);

const verifierIds: string[] = mod.VERIFIER_IDS;
check("VERIFIER_IDS has exactly the 40 canonical ids", JSON.stringify([...verifierIds].sort()) === JSON.stringify(expectedVerifierIds));
check("VERIFIER_IDS unique", new Set(verifierIds).size === verifierIds.length);
const verifierSet = new Set(verifierIds);

const specs: Record<string, any> = mod.VERIFIER_SPECS ?? {};
check("VERIFIER_SPECS has exactly the 40 canonical ids", JSON.stringify(Object.keys(specs).sort()) === JSON.stringify(expectedVerifierIds));
check("every VERIFIER_SPEC has params, requiredParams, non-empty expected, failedReason and failedFixHint", Object.values(specs).every((s: any) => Array.isArray(s.params) && s.params.every((p: string) => ["linkKey","attemptId","reference","caseId"].includes(p)) && Array.isArray(s.requiredParams) && s.requiredParams.every((p: string) => s.params.includes(p)) && Array.isArray(s.expected) && s.expected.length > 0 && s.expected.every(nonEmpty) && nonEmpty(s.failedReason) && nonEmpty(s.failedFixHint)));
check("a13-limits spec has authored fixed failedReason/failedFixHint schema strings", specs["a13-limits"]?.failedReason === "This check is always NOT VERIFIED on this single test host and never fails." && specs["a13-limits"]?.failedFixHint === "No fix applies; read the single-host limits on /notes and in A13 Action 6.");
check("a13-limits spec has exact NOT_VERIFIED reason", specs["a13-limits"]?.notVerifiedReason === "Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are not available on this single test host.");
check("a13-limits spec has exact NOT_VERIFIED fixHint", specs["a13-limits"]?.notVerifiedFixHint === "Review the single-host limits on /notes and in A13 Action 6; do not claim two-host recovery from this one host.");
check("case-a-healthy-scenario spec default weights 40 and 14", (specs["case-a-healthy-scenario"]?.expected ?? []).join(" ").includes("SUBMIT weight 40") && (specs["case-a-healthy-scenario"]?.expected ?? []).join(" ").includes("timeout-hang weight 14"));

const caseA: any[] = mod.CASE_A_ACTIONS;
check("CASE_A_ACTIONS length 7", caseA.length === 7);
check("CASE_A_ACTIONS ids case-a-1..7", JSON.stringify(caseA.map((a) => a.id)) === JSON.stringify(["case-a-1","case-a-2","case-a-3","case-a-4","case-a-5","case-a-6","case-a-7"]));
check("CASE_A_ACTIONS have plates/six facts/two folds/obstacles/verifiers", caseA.every((a) => nonEmpty(a.plate)) && caseA.every((a) => validateAction(a, "caseA").length === 0));
check("CASE_A_ACTIONS each references existing verifier", caseA.every((a) => Array.isArray(a.verifierIds) && a.verifierIds.length > 0 && a.verifierIds.every((v: string) => verifierSet.has(v))));

const caseB: any[] = mod.CASE_B_ACTIONS;
check("CASE_B_ACTIONS length 5", caseB.length === 5);
check("CASE_B_ACTIONS ids case-b-0..4", JSON.stringify(caseB.map((a) => a.id)) === JSON.stringify(["case-b-0","case-b-1","case-b-2","case-b-3","case-b-4"]));
check("CASE_B_ACTIONS fields valid (B0 plate null, no verifier)", caseB.every((a) => validateAction(a, "caseB").length === 0) && caseB[0]?.plate === null && Array.isArray(caseB[0]?.verifierIds) && caseB[0].verifierIds.length === 0);
check("CASE_B_ACTIONS B1-B4 reference existing verifiers", caseB.slice(1).every((a) => a.verifierIds.length > 0 && a.verifierIds.every((v: string) => verifierSet.has(v))));

const a13: any[] = mod.A13_ACTIONS;
check("A13_ACTIONS length 6", a13.length === 6);
check("A13_ACTIONS ids a13-1..6", JSON.stringify(a13.map((a) => a.id)) === JSON.stringify(["a13-1","a13-2","a13-3","a13-4","a13-5","a13-6"]));
check("A13_ACTIONS six non-empty facts, folds, plates and verifiers", a13.every((a) => nonEmpty(a.plate)) && a13.every((a) => validateAction(a, "a13").length === 0) && a13.every((a) => a.verifierIds.length > 0 && a.verifierIds.every((v: string) => verifierSet.has(v))));

const areas: any[] = mod.AREAS;
check("AREAS length 18 in A01..A18 order", areas.length === 18 && JSON.stringify(areas.map((a) => a.id)) === JSON.stringify(Array.from({ length: 18 }, (_, i) => `A${String(i + 1).padStart(2, "0")}`)));
const areaBad: string[] = [];
for (const a of areas) {
  for (const f of ["id","path","wallName","title","wallCaption","redTag","missingPart","wallPicture","surface","strain"]) if (!nonEmpty(a?.[f])) areaBad.push(`${a?.id}.${f}`);
  if (a?.path !== `/areas/${a?.id}`) areaBad.push(`${a?.id}.path`);
  if (a?.title !== `${a?.id} — ${a?.wallName}`) areaBad.push(`${a?.id}.title`);
  if (!Array.isArray(a?.related) || a.related.length === 0 || !a.related.every((r: any) => nonEmpty(r?.label) && nonEmpty(r?.href))) areaBad.push(`${a?.id}.related`);
  if (!Array.isArray(a?.folds) || a.folds.length !== 2) areaBad.push(`${a?.id}.folds`);
  const fa = a?.firstAction;
  if (!nonEmpty(fa?.id) || !nonEmpty(fa?.title) || !hasSixFacts(fa?.facts) || !hasTwoFolds(fa?.folds, `${a?.id}.firstAction`)) areaBad.push(`${a?.id}.firstAction`);
  if (!Array.isArray(a?.verifierIds)) areaBad.push(`${a?.id}.verifierIds`);
  const sc = expectedScreens.find((s) => s.id === `area-${a?.id}`);
  if (sc) {
    if (a?.wallCaption !== sc.wallCaption) areaBad.push(`${a?.id}.wallCaption`);
    if (a?.title !== sc.title) areaBad.push(`${a?.id}.title-vs-steps`);
    if (a?.wallName !== sc.title.replace(`${a?.id} — `, "")) areaBad.push(`${a?.id}.wallName-vs-steps`);
  } else {
    areaBad.push(`${a?.id}.missing-steps-row`);
  }
}
check("AREAS all authored fields valid", areaBad.length === 0, areaBad.slice(0, 8).join(", "));
check("AREAS verifier ids: A13 six a13-*, others one area-aXX-*", areas.every((a) => {
  const ids: string[] = a.verifierIds ?? [];
  if (a.id === "A13") return ids.length === 6 && ids.every((v) => v.startsWith("a13-") && verifierSet.has(v));
  return ids.length === 1 && ids[0] === `area-${a.id.toLowerCase()}-${ids[0].split("-").slice(2).join("-")}` && ids[0].startsWith(`area-${a.id.toLowerCase()}-`) && verifierSet.has(ids[0]);
}));

const dl: any[] = mod.DATA_LAB_ACTIONS;
check("DATA_LAB_ACTIONS length 3 exact order", JSON.stringify(dl.map((a) => a.id)) === JSON.stringify(["prepare-case-a", "reset-case-a", "find-case-b"]));
check("DATA_LAB_ACTIONS confirmation rules", dl[0]?.confirmPhrase === "PREPARE CASE A" && dl[0]?.mutates === true && dl[1]?.confirmPhrase === "RESET CASE A" && dl[1]?.mutates === true && dl[2]?.confirmPhrase === null && dl[2]?.mutates === false);
check("DATA_LAB_ACTIONS metadata complete", dl.every((a) => ["title", "plane", "risk", "description"].every((k) => nonEmpty(a[k])) && Array.isArray(a.replaces)));

const recipes: any[] = mod.RECIPES;
check("RECIPES has R1..R8 with six facts each", Array.isArray(recipes) && recipes.length === 8 && recipes.every((r, i) => r.id === `R${i + 1}` && nonEmpty(r.title) && hasSixFacts(r.facts)));

const pred = mod.PREDICTIONS;
const noteText = "Prediction only; nothing is recorded as a product result.";
check("PREDICTIONS caseA/caseB/a13 complete", ["caseA","caseB","a13"].every((k) => nonEmpty(pred?.[k]?.question) && Array.isArray(pred?.[k]?.options) && pred[k].options.length >= 3 && pred[k].options.every(nonEmpty) && nonEmpty(pred?.[k]?.answer) && pred?.[k]?.note === noteText));

const home: any = mod.HOME_CONTENT;
const homeBad: string[] = [];
for (const f of ["eyebrow","h1","lead","primaryCta","howItWorks","proof","whoStandsWhereNote","wallIntro"]) if (!nonEmpty(home?.[f])) homeBad.push(f);
for (const f of ["secondaryCtas","legend","sectionHeadings","everydayPayment","limits"]) if (!Array.isArray(home?.[f]) || home[f].length === 0 || !home[f].every(nonEmpty)) homeBad.push(f);
if (!Array.isArray(home?.everydayPayment) || home.everydayPayment.length < 6) homeBad.push("everydayPayment");
if (!Array.isArray(home?.promises) || home.promises.length !== 6 || !home.promises.every((p: any) => nonEmpty(p?.heading) && Array.isArray(p?.pain) && p.pain.length > 0 && nonEmpty(p?.parts) && Array.isArray(p?.links) && p.links.length > 0)) homeBad.push("promises");
if (!Array.isArray(home?.wallGroups) || home.wallGroups.length !== 4) homeBad.push("wallGroups");
const allHomeAreas = (home?.wallGroups ?? []).flatMap((g: any) => g?.areas ?? []);
if (JSON.stringify([...allHomeAreas].sort()) !== JSON.stringify(Array.from({ length: 18 }, (_, i) => `A${String(i + 1).padStart(2, "0")}`))) homeBad.push("wallGroups areas");
check("HOME_CONTENT complete typed fields", homeBad.length === 0, homeBad.join(", "));
const promises: string[] = mod.HOME_PROMISES;
check("HOME_PROMISES length 6", Array.isArray(promises) && promises.length === 6);
const promiseChecks = [
  (p: string[]) => p.some((s) => s.includes("Never charge a buyer twice for the same request.")),
  (p: string[]) => p.some((s) => s.includes("Never say") && s.includes("when we do not know.")),
  (p: string[]) => p.some((s) => s.includes("Every dinar in the books equals every dinar out.")),
  (p: string[]) => p.some((s) => s.includes("A secret stays with the people allowed to see it.")),
  (p: string[]) => p.some((s) => s.includes("A dangerous change needs two different people, and leaves a mark forever.")),
  (p: string[]) => p.some((s) => s.includes("Nothing important is lost, forgotten or left lying at 3 a.m.")),
];
check("HOME_PROMISES contains all six promise headings", promiseChecks.every((fn) => fn(promises ?? [])));

const states: any = mod.STATES_CONTENT;
check("STATES_CONTENT four states and wording", nonEmpty(states?.h1) && nonEmpty(states?.lead) && Array.isArray(states?.states) && states.states.length === 4 && JSON.stringify(states.states.map((s: any) => s.label)) === JSON.stringify(["Passed","Failed","Blocked","NOT VERIFIED"]) && states.states.every((s: any) => nonEmpty(s.meaning) && nonEmpty(s.advice)) && Array.isArray(states?.wording) && states.wording.length >= 20 && states.wording.every((w: any) => nonEmpty(w.text) && nonEmpty(w.fix)) && nonEmpty(states?.moneyDefectRule));
const help: any = mod.HELP_CONTENT;
check("HELP_CONTENT sections complete", nonEmpty(help?.h1) && Array.isArray(help?.sections) && help.sections.length >= 7 && help.sections.every((s: any) => nonEmpty(s.title) && nonEmpty(s.body)));
const notes: any = mod.NOTES_CONTENT;
check("NOTES_CONTENT sections complete", nonEmpty(notes?.h1) && nonEmpty(notes?.purpose) && Array.isArray(notes?.sections) && notes.sections.length >= 3 && notes.sections.every((s: any) => nonEmpty(s.title) && Array.isArray(s.lines) && s.lines.length > 0 && s.lines.every(nonEmpty)));

const terms: any[] = mod.TERMS;
check("TERMS has all canonical rows (>=184)", Array.isArray(terms) && terms.length >= 184, `got ${terms?.length}`);
check("TERMS fields complete", terms.every((t) => ["term", "short", "full", "ref"].every((k) => nonEmpty(t?.[k]))));
check("TERMS short meanings are 5–12 words", terms.every((t) => {
  const n = String(t.short).trim().split(/\s+/).length;
  return n >= 5 && n <= 12;
}));
check("TERMS keys unique", new Set(terms.map((t) => t.term.toLowerCase())).size === terms.length);

const chromeEn: Record<string, string> = mod.CHROME_EN;
const chromeAr: Record<string, string> = mod.CHROME_AR;
const enKeys = Object.keys(chromeEn ?? {}).sort();
const arKeys = Object.keys(chromeAr ?? {}).sort();
check("CHROME_EN/CHROME_AR have identical non-empty keys (>=45)", enKeys.length >= 45 && JSON.stringify(enKeys) === JSON.stringify(arKeys) && enKeys.every((k) => nonEmpty(chromeEn[k]) && nonEmpty(chromeAr[k])));
const enVals = Object.values(chromeEn ?? {});
const arVals = Object.values(chromeAr ?? {});
for (const required of [
  "Home", "Data Lab", "Copy", "Close", "Reset", "Passed", "Failed", "Blocked", "NOT VERIFIED",
  "How it works", "Proof", "By hand", "Data Lab (quick)", "You are here:", "Shop → Payment Gateway → Bank",
  "Preparation only — Data Lab never performs the behaviour under test.", "Progress",
  "{visited} of {total} screens visited", "Progress reset. Only visit marks were cleared.",
  "Jump to a screen", "Not found", "This address does not match a screen.", "Back to Home", "THE PART WALL", "العربية",
]) {
  check(`CHROME_EN contains exact label ${required}`, enVals.includes(required));
}
for (const required of [
  "الرئيسية", "مختبر البيانات", "نسخ", "إغلاق", "إعادة ضبط", "ناجح", "فشل", "محجوب", "غير مُتحقَّق",
  "كيف يعمل", "الدليل", "يدويًا", "مختبر البيانات (سريع)", "أنت هنا:", "المتجر ← بوابة الدفع ← المصرف",
  "تحضير فقط — لا ينفذ مختبر البيانات السلوك محل الاختبار.", "التقدم",
  "{visited} من {total} شاشة تمت زيارتها", "تمت إعادة ضبط التقدم. مسح علامات الزيارة فقط.",
  "انتقل إلى شاشة", "غير موجود", "هذا العنوان لا يطابق أي شاشة.", "العودة إلى الرئيسية", "THE PART WALL", "English",
]) {
  check(`CHROME_AR contains exact label ${required}`, arVals.includes(required));
}
check("CHROME key exact values for languageSwitch/brand", chromeEn.languageSwitch === "العربية" && chromeAr.languageSwitch === "English" && chromeEn.brand === "THE PART WALL" && chromeAr.brand === "THE PART WALL");
const nonArabicAllowed = new Set(["languageSwitch", "brand"]);
check("CHROME_AR every value except languageSwitch/brand contains Arabic characters", Object.entries(chromeAr ?? {}).every(([k, v]) => nonArabicAllowed.has(k) || /[\u0600-\u06FF]/.test(v)));

// Gloss behaviour: first use once, later chip, and every term matches itself.
let glossWorks = false;
try {
  const gloss = mod.GLOSS_TEXT;
  const pgTerm = terms.find((t) => t.term.toLowerCase() === "payment gateway")?.term ?? "Payment gateway";
  const seen = new Set<string>();
  const first = gloss(`A ${pgTerm} keeps a ledger.`, seen) as any[];
  const firstTerm = first?.find((n) => n?.type === "term");
  if (firstTerm && firstTerm.glossed === true) {
    for (const t of terms) seen.add(t.term);
    const second = gloss(`Another ${pgTerm} appears.`, seen) as any[];
    const secondTerm = second?.find((n) => n?.type === "term");
    glossWorks = Boolean(secondTerm) && secondTerm.glossed !== true;
  }
} catch {
  glossWorks = false;
}
check("GLOSS_TEXT glosses first use once and later uses as chips", glossWorks);
try {
  const gloss = mod.GLOSS_TEXT;
  const failedTerms: string[] = [];
  for (const t of terms) {
    const nodes = gloss(`Text ${t.term} text`, new Set()) as any[];
    if (!nodes.some((n) => n?.type === "term" && n?.term?.term === t.term)) failedTerms.push(t.term);
  }
  check("GLOSS_TEXT matches every canonical term on first use", failedTerms.length === 0, failedTerms.slice(0, 6).join(", "));
} catch (error) {
  check("GLOSS_TEXT matches every canonical term on first use", false, String((error as Error)?.message ?? error));
}

// Object-value content checks (not raw source comments).
const serialized = JSON.stringify({
  screens: mod.SCREENS, areas: mod.AREAS, caseA: mod.CASE_A_ACTIONS, caseB: mod.CASE_B_ACTIONS,
  a13: mod.A13_ACTIONS, dl: mod.DATA_LAB_ACTIONS, home: mod.HOME_CONTENT, terms: mod.TERMS,
  specs: mod.VERIFIER_SPECS, chromeEn: mod.CHROME_EN, chromeAr: mod.CHROME_AR,
  recipes: mod.RECIPES, predictions: mod.PREDICTIONS, states: mod.STATES_CONTENT,
  help: mod.HELP_CONTENT, notes: mod.NOTES_CONTENT,
});
for (const required of [
  "Grow the Machine — The Part Wall",
  "Start here: Case A — the bank goes quiet",
  "Then Case B — the confidential file",
  "Open A13 — vault & backups",
  "Nothing is locked. The order is reading order only.",
  "Shop → Payment Gateway → Bank",
  "Never charge a buyer twice for the same request.",
  "Every dinar in the books equals every dinar out.",
  "125.0000", "121.2500", "3.7500", "1.5000", "126.5000",
  "GATEWAY_CLEARING", "GATEWAY_FEE_EXPENSE", "MERCHANT_WALLET", "PLATFORM_INCOME", "GATEWAY_FEE_ACCRUAL",
  "Platform-held confirmation with gateway fee accrual",
  "Governance → AML Cases",
  "reviewer_notes",
  "The merchant screen displays only Created; it does not render",
  "AML_HOLD",
  "Operations → Backups",
 "Operations → Object & Asset Storage",
  "Preparation only — Data Lab never performs the behaviour under test.",
  "PREPARE CASE A",
  "RESET CASE A",
  "Payment Reference",
  "Payment Complete",
  "You can close this page and return to the merchant.",
  "NOT VERIFIED",
  "Data Lab (quick)",
  "By hand",
  "XLSX_PARSER_UNAVAILABLE",
  "SERVER_PDF_NOT_CONFIGURED",
  "REPORT_SCHEMA_NOT_CONFIRMED",
  "TypeScript-to-Rust migration-parity",
  "SUBMIT weight 40",
  "timeout-hang weight 14",
  "2,847", "14,915", "1,176", "608",
  "Passed. The server read the real state and every expected fact matched.",
  "NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass.",
]) {
  check(`catalog object values contain exact copy: ${required.slice(0, 70)}`, serialized.includes(required));
}

// Raw source must not contain banned strings (comments included).
function walk(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) out.push(...walk(full));
    else if (full.endsWith(".ts")) out.push(full);
  }
  return out;
}
const files = walk(join(uatDir, "catalog/l5"));
const source = files.map((f) => readFileSync(f, "utf8")).join("\n");
for (const banned of [
  "RustParityStatus", "RUST_501", "RUST-501", "DEV-", "AML & Compliance", "localhost:5101",
  "localhost:5102", "localhost:5103", "localhost:5104", "[object Object]", "TBD", "TODO",
  "18 acts", "80 steps", "550 checks", "27 Data Lab", "RUST_DEVIATIONS", "case-b-owner-ready",
]) {
  check(`catalog source has no banned string ${banned}`, !source.includes(banned));
}
check("catalog source has no orphan sweep claim", !/orphan[- ]sweep/i.test(source));
const webSource = walk(join(uatDir, "web/src")).filter((f) => f.endsWith(".ts")).map((f) => readFileSync(f, "utf8")).join("\n");
check("catalog source keeps terms inside links non-navigating (preventDefault+stopPropagation)", (source + "\n" + webSource).includes("preventDefault") && (source + "\n" + webSource).includes("stopPropagation"));

// Authored screen/data source consistency: no retired literals in build screens.
const repoRoot = join(uatDir, "..");
const buildDir = join(repoRoot, "design/16-uat-redesign/build");
const screensDir = join(buildDir, "screens");
const dataDir = join(buildDir, "data");
try {
  const screenFiles = readdirSync(screensDir).filter((f) => f.endsWith(".md"));
  const screenText = screenFiles.map((f) => readFileSync(join(screensDir, f), "utf8")).join("\n");
  for (const banned of ["AML & Compliance", "localhost:5101", "localhost:5102", "localhost:5103", "localhost:5104"]) {
    check(`authored screens contain no banned string ${banned}`, !screenText.includes(banned));
  }
} catch {
  check("authored screens readable for banned-string check", false);
}

// ---------------------------------------------------------------------------
// Verbatim authored-copy conformance (attack-report-2 M-08).
// Reads the authored screens/data directly and compares typed catalog fields.
// ---------------------------------------------------------------------------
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
function splitMarkdownRow(line: string): string[] {
  const parts: string[] = [];
  let cur = "";
  let inCode = false;
  for (const ch of line) {
    if (ch === "`") { inCode = !inCode; cur += ch; }
    else if (ch === "|" && !inCode) { parts.push(cur.trim()); cur = ""; }
    else cur += ch;
  }
  parts.push(cur.trim());
  return parts;
}
function splitOutsideCode(text: string, sep: string): string[] {
  const out: string[] = [];
  let cur = "";
  let inCode = false;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (ch === "`") { inCode = !inCode; cur += ch; continue; }
    if (!inCode && text.startsWith(sep, i)) {
      out.push(cur.trim());
      cur = "";
      i += sep.length - 1;
      continue;
    }
    cur += ch;
  }
  out.push(cur.trim());
  return out.filter((s) => s.length > 0);
}
function stripOuterBackticks(s: string): string {
  const t = s.trim();
  return t.startsWith("`") && t.endsWith("`") && t.length >= 2 ? t.slice(1, -1).trim() : t;
}
type ParsedFacts = Record<string, string>;
type ParsedAction = { facts: ParsedFacts; folds: Record<string, string>; obstacles: string[] };
const FACT_LABELS: Array<[string, string]> = [["Where", "where"], ["Do", "do"], ["Enter", "enter"], ["See", "see"], ["Meaning", "meaning"], ["If not", "ifNot"]];
function factKey(label: string): string | null {
  const hit = FACT_LABELS.find(([l]) => l === label);
  return hit ? hit[1] : null;
}
function parseActionsFromSection(section: string): ParsedAction {
  const lines = section.split(/\r?\n/);
  const facts: ParsedFacts = {};
  const folds: Record<string, string> = {};
  const obstacles: string[] = [];
  let currentFact: string | null = null;
  let currentFold: string | null = null;
  const flush = () => { currentFact = null; currentFold = null; };
  for (const raw of lines) {
    const line = raw.replace(/\r$/, "");
    const factMatch = line.match(/^\s*-\s+\*\*(Where|Do|Enter|See|Meaning|If not):\*\*\s*(.*)$/);
    if (factMatch) {
      flush();
      const key = factKey(factMatch[1]);
      if (key) { facts[key] = factMatch[2]; currentFact = key; }
      continue;
    }
    const foldMatch = line.match(/^(?:-\s+)?\*\*Fold — (How it works|Proof)([^*]*):\*\*\s*(.*)$/);
    if (foldMatch) {
      flush();
      const key = foldMatch[1] === "How it works" ? "howItWorks" : "proof";
      folds[key] = foldMatch[3];
      currentFold = key;
      continue;
    }
    if (line.trim() === "") { flush(); continue; }
    if (line.startsWith("**Obstacles for this action:**")) { flush(); continue; }
    if (/^(?:#{1,6}\s|\*\*Action\s+\d+|\*\*Read-only verification\*\*|\*\*Step\s|---)/.test(line)) { flush(); continue; }
    if (currentFact) { facts[currentFact] = `${facts[currentFact]} ${line.trim()}`; continue; }
    if (currentFold) { folds[currentFold] = `${folds[currentFold]} ${line.trim()}`; continue; }
    if (/^\s*-\s+/.test(line) && !/\*\*Fold/.test(line)) {
      // Obstacle bullets are handled by the dedicated obstacle extractor below.
    }
  }
  return { facts, folds, obstacles };
}
function splitByHeading(text: string, regex: RegExp): string[] {
  const lines = text.split(/\r?\n/);
  const parts: string[] = [];
  let current: string[] = [];
  for (const line of lines) {
    if (regex.test(line)) {
      if (current.length) parts.push(current.join("\n"));
      current = [line];
    } else if (current.length) current.push(line);
  }
  if (current.length) parts.push(current.join("\n"));
  return parts;
}
function extractObstacleBullets(text: string, headingRegex: RegExp): string[] {
  const lines = text.split(/\r?\n/);
  let inSection = false;
  const out: string[] = [];
  for (const raw of lines) {
    const line = raw.replace(/\r$/, "");
    if (headingRegex.test(line)) { inSection = true; continue; }
    if (inSection && /^#{1,6}\s/.test(line)) break;
    if (!inSection) continue;
    const m = line.match(/^\s*-\s+(.*)$/);
    if (m) out.push(normCopy(m[1]));
  }
  return out.filter(Boolean);
}
function assertFactsExact(label: string, source: ParsedFacts, catalog: any, factsKeys = ["where","do","enter","see","meaning","ifNot"]) {
  const bad: string[] = [];
  for (const key of factsKeys) {
    const src = normCopy(source[key] ?? "");
    const got = normCopy(catalog?.facts?.[key] ?? "");
    if (!src || src !== got) bad.push(`${label}.${key}`);
  }
  check(`${label} six facts exactly match authored source`, bad.length === 0, bad.slice(0, 4).join(", "));
}
function foldBody(folds: any, key: string): string {
  if (!Array.isArray(folds)) return "";
  const found = folds.find((f: any) => f?.key === key);
  return normCopy(found?.body ?? "");
}
function assertFoldsExact(label: string, source: Record<string, string>, catalogFolds: any) {
  const bad: string[] = [];
  for (const key of ["howItWorks","proof"]) {
    const src = normCopy(source[key] ?? "");
    const got = foldBody(catalogFolds, key);
    if (!src || src !== got) bad.push(`${label}.${key}`);
  }
  check(`${label} How it works/Proof fold bodies exactly match authored source`, bad.length === 0, bad.slice(0, 4).join(", "));
}
function extractPerActionObstacles(section: string, label: string): string[] | null {
  const lines = section.split(/\r?\n/);
  const start = lines.findIndex((line) => line.startsWith("**Obstacles for this action:**"));
  if (start < 0) return null;
  const out: string[] = [];
  for (let i = start + 1; i < lines.length; i += 1) {
    const line = lines[i];
    if (line.startsWith("**") || line.startsWith("#") || line.startsWith("---")) break;
    const m = line.match(/^\s*-\s+(.*)$/);
    if (m) out.push(normCopy(m[1]));
  }
  return out.filter(Boolean);
}
function assertedPerActionObstacles(label: string, sections: string[], catalogActions: any[], expectedCount: number) {
  const bad: string[] = [];
  let flattened = 0;
  for (let i = 0; i < catalogActions.length; i += 1) {
    const source = sections[i] ? extractPerActionObstacles(sections[i], `${label}[${i}]`) : null;
    if (source === null) { bad.push(`${label}[${i}] missing **Obstacles for this action:** marker`); continue; }
    const got: string[] = Array.isArray(catalogActions[i]?.obstacles) ? catalogActions[i].obstacles.map((x: string) => normCopy(x)) : [];
    if (JSON.stringify(source) !== JSON.stringify(got)) {
      bad.push(`${label}[${i}] source=[${source.length}] catalog=[${got.length}]`);
    }
    flattened += source.length;
  }
  if (flattened !== expectedCount) bad.push(`authored total ${flattened} != ${expectedCount}`);
  if (new Set(sections.flatMap((s) => extractPerActionObstacles(s, label) ?? [])).size !== expectedCount) {
    bad.push("duplicate authored obstacle bullets");
  }
  check(`${label} obstacles exactly match each authored action's **Obstacles for this action:** list in order (${expectedCount} total)`, bad.length === 0, bad.slice(0, 6).join(", "));
}

// Case A screens/03 facts/folds/obstacles
try {
  const caseAtext = readFileSync(join(screensDir, "03-case-a-walk.md"), "utf8");
  const sections = splitByHeading(caseAtext, /^## Action \d+ ·/);
  check("authored screens/03 has 7 Action sections", sections.length === caseA.length && sections.length === 7, `got ${sections.length}`);
  for (let i = 0; i < 7 && i < sections.length; i += 1) {
    const parsed = parseActionsFromSection(sections[i]);
    const cat = caseA[i];
    assertFactsExact(`CASE_A_ACTIONS[${i}]`, parsed.facts, cat);
    assertFoldsExact(`CASE_A_ACTIONS[${i}]`, parsed.folds, cat?.folds);
  }
  assertedPerActionObstacles("CASE_A_ACTIONS", sections, caseA, 7);
} catch (e) {
  check("authored screens/03 parsed for exact copy", false, String((e as Error)?.message ?? e));
}

// A13 screens/06 facts/folds/obstacles
try {
  const a13Text = readFileSync(join(screensDir, "06-a13.md"), "utf8");
  const sections = splitByHeading(a13Text, /^\*\*Action \d+ ·/);
  check("authored screens/06 has 6 Action sections", sections.length === a13.length && sections.length === 6, `got ${sections.length}`);
  for (let i = 0; i < 6 && i < sections.length; i += 1) {
    const parsed = parseActionsFromSection(sections[i]);
    const cat = a13[i];
    assertFactsExact(`A13_ACTIONS[${i}]`, parsed.facts, cat);
    assertFoldsExact(`A13_ACTIONS[${i}]`, parsed.folds, cat?.folds);
  }
  assertedPerActionObstacles("A13_ACTIONS", sections, a13, 8);
} catch (e) {
  check("authored screens/06 parsed for exact copy", false, String((e as Error)?.message ?? e));
}

// Case B screens/05 facts/folds/obstacles (B0 now has authored folds too)
try {
  const caseBText = readFileSync(join(screensDir, "05-case-b-walk.md"), "utf8");
  const sections = splitByHeading(caseBText, /^## Step B\d+ ·/);
  check("authored screens/05 has 5 Step sections", sections.length === caseB.length && sections.length === 5, `got ${sections.length}`);
  for (let i = 0; i < 5 && i < sections.length; i += 1) {
    const parsed = parseActionsFromSection(sections[i]);
    const cat = caseB[i];
    assertFactsExact(`CASE_B_ACTIONS[${i}]`, parsed.facts, cat);
    assertFoldsExact(`CASE_B_ACTIONS[${i}]`, parsed.folds, cat?.folds);
  }
  assertedPerActionObstacles("CASE_B_ACTIONS", sections, caseB, 7);
} catch (e) {
  check("authored screens/05 parsed for exact copy", false, String((e as Error)?.message ?? e));
}

// Areas data/areas.md typed fields + first-action facts/folds exactly match authored source
try {
  const areasText = readFileSync(join(dataDir, "areas.md"), "utf8");
  const blocks = splitByHeading(areasText, /^## A\d\d —/);
  const areaBadHeading: string[] = [];
  check("authored data/areas.md has 18 area blocks", blocks.length === areas.length && blocks.length === 18, `got ${blocks.length}`);
  for (let i = 0; i < 18 && i < blocks.length; i += 1) {
    const block = blocks[i];
    const cat = areas[i];
    const headingMatch = block.match(/^## (A\d\d) — (.+?)(?:\s+\([^()]*\))?\s*$/m);
    if (!headingMatch || headingMatch[1] !== cat?.id || normCopy(headingMatch[2]) !== normCopy(cat?.wallName ?? "")) {
      areaBadHeading.push(`${cat?.id}.heading-wallName`);
    }
    const lineValue = (label: string) => {
      const m = block.match(new RegExp(`^-\\s+\\*\\*${label}:\\*\\*\\s*(.+)$`, "m"));
      return normCopy(m?.[1] ?? "");
    };
    const parsed = parseActionsFromSection(block);
    const bad: string[] = [];
    for (const [label, field] of [["Red tag","redTag"],["Missing part","missingPart"],["Wall picture","wallPicture"],["What this part does and how it connects","surface"],["Where the wall strains","strain"]] as const) {
      const src = lineValue(label);
      const got = normCopy(cat?.[field] ?? "");
      if (!src || src !== got) bad.push(`${cat?.id}.${field}`);
    }
    if (!Array.isArray(cat?.firstAction?.obstacles) || cat.firstAction.obstacles.length !== 0) bad.push(`${cat?.id}.firstAction.obstacles`);
    check(`${cat?.id} authored area fields exactly match data/areas.md`, bad.length === 0, bad.slice(0, 4).join(", "));
    assertFactsExact(`${cat?.id}.firstAction`, parsed.facts, cat?.firstAction);
    assertFoldsExact(`${cat?.id}.firstAction`, parsed.folds, cat?.firstAction?.folds);
  }
  check("AREAS wallName/title exactly match every data/areas.md heading with its scope parenthetical removed", areaBadHeading.length === 0, areaBadHeading.slice(0, 6).join(", "));
} catch (e) {
  check("authored data/areas.md parsed for exact copy", false, String((e as Error)?.message ?? e));
}

// Recipes: every authored recipe has exactly the six labelled facts and exact title
try {
  const recipesText = readFileSync(join(dataDir, "recipes.md"), "utf8");
  const blocks = splitByHeading(recipesText, /^## R\d+ —/);
  check("authored data/recipes.md has 8 recipe blocks", blocks.length === 8 && recipes.length === 8, `got ${blocks.length}`);
  for (let i = 0; i < 8 && i < blocks.length; i += 1) {
    const titleMatch = blocks[i].match(/^## R\d+ —\s*(.+)$/m);
    const sourceTitle = normCopy(titleMatch?.[1] ?? "");
    const sourceFacts: Record<string, string> = {};
    for (const line of blocks[i].split(/\r?\n/)) {
      const m = line.match(/^\s*\d+\.\s+\*\*(Where|Do|Enter|See|Meaning|If not):\*\*\s*(.*)$/);
      if (m) {
        const key = factKey(m[1]);
        if (key) {
          if (sourceFacts[key] !== undefined) sourceFacts[`duplicate:${key}`] = "duplicate";
          sourceFacts[key] = m[2];
        }
      }
    }
    const bad: string[] = [];
    if (!sourceTitle || sourceTitle !== normCopy(recipes[i]?.title ?? "")) bad.push("title");
    if (Object.keys(sourceFacts).length !== 6) bad.push(`source-keys=${Object.keys(sourceFacts).join(",")}`);
    for (const key of ["where","do","enter","see","meaning","ifNot"]) {
      if (normCopy(sourceFacts[key] ?? "") !== normCopy(recipes[i]?.facts?.[key] ?? "")) bad.push(key);
    }
    check(`RECIPES[${i}] (R${i + 1}) title and all six facts exactly match authored data/recipes.md`, bad.length === 0, bad.slice(0, 4).join(", "));
  }
} catch (e) {
  check("authored data/recipes.md parsed for exact copy", false, String((e as Error)?.message ?? e));
}

// Verifier expected lines and exact FAILED reason/fixHint tables vs VERIFIER_SPECS
try {
  const verifiersText = readFileSync(join(dataDir, "verifiers.md"), "utf8");
  const expectedFromDoc: Record<string, string[]> = {};
  let expectedMode = false;
  for (const line of verifiersText.split(/\r?\n/)) {
    if (line.startsWith("## Case A verifiers")) expectedMode = true;
    else if (line.startsWith("## Exact")) expectedMode = false;
    if (!expectedMode || !line.startsWith("| `")) continue;
    const parts = splitMarkdownRow(line);
    if (parts.length !== 5 || !/^`[^`]+`$/.test(parts[1])) continue;
    const id = parts[1].slice(1, -1);
    if (!expectedVerifierIds.includes(id)) continue;
    const expCell = parts[3];
    const segs = splitOutsideCode(expCell, " · ");
    const lines = segs.map((seg) => stripOuterBackticks(seg.trim())).filter((s) => s.length > 0);
    expectedFromDoc[id] = lines;
  }
  const missingExpected = expectedVerifierIds.filter((id) => !(id in expectedFromDoc));
  const badExpected: string[] = [];
  for (const id of expectedVerifierIds) {
    if (!(id in expectedFromDoc)) continue;
    if (JSON.stringify(specs[id]?.expected ?? null) !== JSON.stringify(expectedFromDoc[id])) badExpected.push(id);
  }
  check("VERIFIER_SPECS expected[] exactly matches all 40 authored expected lines in data/verifiers.md", missingExpected.length === 0 && badExpected.length === 0, `missing=[${missingExpected.slice(0,4).join(",")}] mismatch=[${badExpected.slice(0,4).join(",")}]`);

  const failuresFromDoc: Record<string, { reason: string; fixHint: string }> = {};
  let failMode = false;
  for (const line of verifiersText.split(/\r?\n/)) {
    if (line.startsWith("## Exact")) failMode = true;
    else if (line.startsWith("`BLOCKED`")) failMode = false;
    if (!failMode || !line.startsWith("| `")) continue;
    const parts = splitMarkdownRow(line);
    if (parts.length !== 5) continue;
    const id = parts[1].slice(1, -1);
    if (!expectedVerifierIds.includes(id)) continue;
    const reasonSpans = [...parts[2].matchAll(/`([^`]*)`/g)].map((m) => m[1]);
    const fixSpans = [...parts[3].matchAll(/`([^`]*)`/g)].map((m) => m[1]);
    if (reasonSpans.length && fixSpans.length) failuresFromDoc[id] = { reason: reasonSpans[0], fixHint: fixSpans[0] };
  }
  const missingFail = expectedVerifierIds.filter((id) => !(id in failuresFromDoc));
  const badFail: string[] = [];
  for (const [id, row] of Object.entries(failuresFromDoc)) {
    if (specs[id]?.failedReason !== row.reason || specs[id]?.failedFixHint !== row.fixHint) badFail.push(id);
  }
  check("VERIFIER_SPECS failedReason/failedFixHint exactly match the authored FAILED table (all 40 ids incl. a13-limits schema fields)", missingFail.length === 0 && Object.keys(failuresFromDoc).length >= 40 && badFail.length === 0, `missing=[${missingFail.slice(0,4).join(",")}] mismatch=[${badFail.slice(0,4).join(",")}]`);

  // Allowed/required params table exact (trailing ? = optional; gate-08 R4-m-02).
  const paramsFromDoc: Record<string, { params: string[]; requiredParams: string[] }> = {};
  let paramsMode = false;
  const expandParamId = (rawId: string) => {
    const id = stripOuterBackticks(rawId);
    if (id === "a13-*") return expectedVerifierIds.filter((v) => v.startsWith("a13-"));
    if (id === "area-*") return expectedVerifierIds.filter((v) => v.startsWith("area-") && v !== "area-a04-pay-summary");
    return [id];
  };
  for (const line of verifiersText.split(/\r?\n/)) {
    if (line.startsWith("### Allowed params per checkId")) { paramsMode = true; continue; }
    if (paramsMode && line.startsWith("## ")) paramsMode = false;
    if (!paramsMode || !line.startsWith("| `")) continue;
    const parts = splitMarkdownRow(line);
    if (parts.length < 3) continue;
    const idMatch = parts[1].match(/^`[^`]+`/);
    if (!idMatch) continue;
    const idPart = idMatch[0];
    const cell = parts[2];
    const tokens = [...cell.matchAll(/`([^`]+)`/g)].map((m) => m[1]);
    const allowed: string[] = [];
    const required: string[] = [];
    for (const token of tokens) {
      if (token === "none") continue;
      const optional = token.endsWith("?");
      const key = optional ? token.slice(0, -1) : token;
      allowed.push(key);
      if (!optional) required.push(key);
    }
    for (const id of expandParamId(idPart)) {
      paramsFromDoc[id] = { params: allowed, requiredParams: required };
    }
  }
  const missingParams = expectedVerifierIds.filter((id) => !(id in paramsFromDoc));
  const badParams: string[] = [];
  for (const id of expectedVerifierIds) {
    if (!(id in paramsFromDoc)) continue;
    const doc = paramsFromDoc[id];
    if (JSON.stringify(specs[id]?.params ?? null) !== JSON.stringify(doc.params)) badParams.push(`${id}.params`);
    if (JSON.stringify(specs[id]?.requiredParams ?? null) !== JSON.stringify(doc.requiredParams)) badParams.push(`${id}.requiredParams`);
  }
  check("VERIFIER_SPECS params/requiredParams exactly match the authored Allowed params table for all 40 ids (trailing ? optional)", missingParams.length === 0 && badParams.length === 0, `missing=[${missingParams.slice(0,4).join(",")}] mismatch=[${badParams.slice(0,4).join(",")}]`);
} catch (e) {
  check("authored data/verifiers.md parsed for exact catalog contract", false, String((e as Error)?.message ?? e));
}

// Terms table exact values
try {
  const termsText = readFileSync(join(dataDir, "terms.md"), "utf8");
  const rows: Array<{ term: string; short: string; full: string; ref: string }> = [];
  for (const line of termsText.split(/\r?\n/)) {
    if (!line.startsWith("|")) continue;
    const cells = splitMarkdownRow(line);
    if (cells.length < 6) continue; // leading/trailing empties + 4 columns
    if (cells[1] === "Term" || /^:?-+/.test(cells[1])) continue;
    rows.push({ term: cells[1], short: cells[2], full: cells[3], ref: cells[4] });
  }
  const badTerms: string[] = [];
  if (rows.length !== terms.length) badTerms.push(`count ${terms.length}/${rows.length}`);
  for (let i = 0; i < Math.min(rows.length, terms.length); i += 1) {
    const r = rows[i]; const c = terms[i];
    for (const k of ["term", "short", "full", "ref"] as const) {
      if (normCopy(r[k]) !== normCopy(c?.[k] ?? "")) { badTerms.push(`${i}:${k}`); break; }
    }
  }
  check("TERMS exactly matches every row of data/terms.md (term/short/full/ref)", badTerms.length === 0, badTerms.slice(0, 5).join(", "));
} catch (e) {
  check("authored data/terms.md parsed for exact terms", false, String((e as Error)?.message ?? e));
}

// Chrome table exact all EN/AR labels
try {
  const shellText = readFileSync(join(screensDir, "00-shell-navigation.md"), "utf8");
  const enDoc: Record<string, string> = {};
  const arDoc: Record<string, string> = {};
  let inChromeTable = false;
  for (const line of shellText.split(/\r?\n/)) {
    if (/^\|\s*Key\s*\|/.test(line)) { inChromeTable = true; continue; }
    if (!inChromeTable) continue;
    if (!line.startsWith("|")) { if (Object.keys(enDoc).length) break; else continue; }
    const cells = splitMarkdownRow(line);
    if (cells.length < 6) continue;
    if (/^:?-+/.test(cells[1]) || cells[1] === "Key") continue;
    const key = stripOuterBackticks(cells[1]);
    const en = stripOuterBackticks(cells[3]);
    const ar = stripOuterBackticks(cells[4]);
    if (!key) continue;
    enDoc[key] = en; arDoc[key] = ar;
  }
  const keysDoc = Object.keys(enDoc).sort();
  const keysEn = Object.keys(chromeEn).sort();
  const keysAr = Object.keys(chromeAr).sort();
  const badChrome = JSON.stringify(keysDoc) !== JSON.stringify(keysEn) || JSON.stringify(keysDoc) !== JSON.stringify(keysAr)
    || keysDoc.some((k) => (chromeEn as any)[k] !== enDoc[k] || (chromeAr as any)[k] !== arDoc[k]);
  check("CHROME_EN/CHROME_AR exactly match every EN/AR row of screens/00-shell-navigation.md", keysDoc.length >= 45 && !badChrome, `doc=${keysDoc.length} en=${keysEn.length} ar=${keysAr.length}`);
} catch (e) {
  check("authored screens/00 parsed for exact chrome table", false, String((e as Error)?.message ?? e));
}

// Home claimed limits exact list (Section 6) and /notes, /states exact copy (R4-MJ-07).
function sliceBetween(text: string, startRegex: RegExp, endRegex: RegExp): string {
  const m = startRegex.exec(text);
  if (!m) return "";
  const rest = text.slice(m.index + m[0].length);
  const end = endRegex.exec(rest);
  return end ? rest.slice(0, end.index) : rest;
}
function assertNormLinesExact(label: string, sourceLines: string[], catalogLines: any[]) {
  const src = sourceLines.map(normCopy).filter(Boolean);
  const got = Array.isArray(catalogLines) ? catalogLines.map((x: any) => normCopy(x)) : [];
  const same = src.length > 0 && JSON.stringify(src) === JSON.stringify(got);
  check(label, same, `source=${src.length} catalog=${got.length} missing=[${src.filter((x) => !got.includes(x)).slice(0, 2).join(" | ")}] extra=[${got.filter((x) => !src.includes(x)).slice(0, 2).join(" | ")}]`);
}
try {
  const homeText = readFileSync(join(screensDir, "01-home.md"), "utf8");
  const homeH1Match = homeText.match(/^\s*-\s*H1:\s*`([^`]+)`\s*$/m);
  const homeH1 = normCopy(homeH1Match?.[1] ?? "");
  const homeTitle = screens.find((s: any) => s?.id === "home")?.title;
  check("HOME_CONTENT.h1 and SCREENS home title exactly match screens/01 H1", homeH1.length > 0 && normCopy(home?.h1 ?? "") === homeH1 && homeTitle === homeH1, `screens/01='${homeH1}' catalog.h1='${normCopy(home?.h1 ?? "")}' steps.title='${homeTitle}'`);
  const sec6 = sliceBetween(homeText, /^### Section 6[^\n]*\n/m, /^### /m);
  const homeLimits = sec6.split(/\r?\n/).map((l) => l.match(/^\s*-\s+(.*)$/)?.[1] ?? null).filter((x): x is string => x !== null).map(normCopy);
  check("authored screens/01 Section 6 has 6 limit bullets", homeLimits.length === 6, `got ${homeLimits.length}`);
  assertNormLinesExact("HOME_CONTENT.limits exactly matches screens/01 Section 6 'What this test server cannot prove' (order + text)", homeLimits, home?.limits);
} catch (e) {
  check("authored screens/01 limits parsed for exact copy", false, String((e as Error)?.message ?? e));
}
try {
  const statesText = readFileSync(join(screensDir, "09-states.md"), "utf8");
  const h1Match = statesText.match(/^H1:\s*`([^`]+)`\s*$/m);
  const leadMatch = statesText.match(/^Lead:\s*`([^`]+)`\s*$/m);
  check("STATES_CONTENT h1/lead exactly match screens/09", normCopy(states?.h1 ?? "") === normCopy(h1Match?.[1] ?? "") && normCopy(states?.lead ?? "") === normCopy(leadMatch?.[1] ?? ""));

  const statusBlock = sliceBetween(statesText, /^Exact status line rendered for a result[^\n]*\n/m, /^\s*$/m);
  const statusLines = statusBlock.split(/\r?\n/).map((l) => l.match(/^\s*-\s+(.*)$/)?.[1] ?? null).filter((x): x is string => x !== null).map((x) => normCopy(stripOuterBackticks(x.trim())));
  check("authored screens/09 has 4 exact status lines", statusLines.length === 4, `got ${statusLines.length}`);
  assertNormLinesExact("STATES_CONTENT.statusLines exactly matches the four authored status sentences", statusLines, states?.statusLines);

  const tableBlock = sliceBetween(statesText, /^\| Label \(exact\) \| Meaning \| What to do \|\s*\n\|[-|]+\|\s*\n/m, /^\s*$/m);
  const tableRows = tableBlock.split(/\r?\n/).filter((l) => l.startsWith("|")).map((l) => {
    const cells = splitMarkdownRow(l);
    return { label: stripOuterBackticks(cells[1] ?? ""), meaning: normCopy(cells[2] ?? ""), advice: normCopy(cells[3] ?? "") };
  });
  const catStates = Array.isArray(states?.states) ? states.states.map((s: any) => ({ label: normCopy(s?.label ?? ""), meaning: normCopy(s?.meaning ?? ""), advice: normCopy(s?.advice ?? "") })) : [];
  check("STATES_CONTENT.states exactly matches screens/09 four-state table (labels, meanings, advice)", tableRows.length === 4 && JSON.stringify(tableRows) === JSON.stringify(catStates), `source=${tableRows.length} catalog=${catStates.length}`);

  const wordingSection = sliceBetween(statesText, /^## Common blocked and failure wording[^\n]*\n/m, /^## /m);
  const wordingRows = wordingSection.split(/\r?\n/).map((l) => l.match(/^-\s+\*\*(.+?)\*\*\s+—\s+(.+)$/u)).filter((m): m is RegExpMatchArray => m !== null).map((m) => ({ text: normCopy(m[1]), fix: normCopy(m[2]) }));
  const catWording = Array.isArray(states?.wording) ? states.wording.map((w: any) => ({ text: normCopy(w?.text ?? ""), fix: normCopy(w?.fix ?? "") })) : [];
  check("STATES_CONTENT.wording exactly matches screens/09 'Common blocked and failure wording' (all rows, order, text, fix)", wordingRows.length >= 20 && JSON.stringify(wordingRows) === JSON.stringify(catWording), `source=${wordingRows.length} catalog=${catWording.length}`);

  const moneyParagraph = normCopy(statesText.split(/^## Money-defect stop rule\s*\n/m)[1] ?? "");
  check("STATES_CONTENT.moneyDefectRule exactly matches screens/09 Money-defect stop rule paragraph", moneyParagraph.length > 0 && normCopy(states?.moneyDefectRule ?? "") === moneyParagraph, `source=${moneyParagraph.slice(0, 60)}`);
} catch (e) {
  check("authored screens/09 states parsed for exact copy", false, String((e as Error)?.message ?? e));
}
try {
  const notesText = readFileSync(join(screensDir, "10-reset-help-notes.md"), "utf8");
  const notesSection = sliceBetween(notesText, /^## `\/notes` — Notes and limits\s*\n/m, /^Controls:/m);
  const h1Match = notesSection.match(/^H1:\s*`([^`]+)`\s*$/m);
  // Purpose paragraph: lines after `Purpose:` until blank line.
  const purposeMatch = notesSection.match(/^Purpose:\s*([\s\S]*?)\n\s*\n/m);
  const purpose = normCopy((purposeMatch?.[1] ?? "").replace(/\r?\n/g, " "));
  check("NOTES_CONTENT h1/purpose exactly match screens/10", normCopy(notes?.h1 ?? "") === normCopy(h1Match?.[1] ?? "") && normCopy(notes?.purpose ?? "") === purpose && purpose.length > 0);

  const afterSections = notesSection.split(/^Sections:\s*$/m)[1] ?? "";
  const parsedSections: Array<{ title: string; lines: string[] }> = [];
  let current: { title: string; lines: string[] } | null = null;
  let paragraph: string[] = [];
  const flushPara = () => {
    if (current && paragraph.length) current.lines.push(normCopy(paragraph.join(" ")));
    paragraph = [];
  };
  for (const raw of afterSections.split(/\r?\n/)) {
    const line = raw.replace(/\r$/, "");
    const bold = line.match(/^\*\*(.+?)\*\*\s*$/);
    if (bold) {
      flushPara();
      current = { title: normCopy(bold[1]), lines: [] };
      parsedSections.push(current);
      continue;
    }
    const bullet = line.match(/^\s*-\s+(.*)$/);
    if (bullet) {
      flushPara();
      if (current) current.lines.push(normCopy(stripOuterBackticks(bullet[1].trim())));
      continue;
    }
    if (line.trim() === "") {
      flushPara();
      continue;
    }
    if (line.startsWith("Controls:")) break;
    if (current && !line.startsWith("#") && !line.startsWith("---")) {
      paragraph.push(line.trim());
    }
  }
  flushPara();
  const catSections = Array.isArray(notes?.sections) ? notes.sections.map((s: any) => ({ title: normCopy(s?.title ?? ""), lines: Array.isArray(s?.lines) ? s.lines.map((x: any) => normCopy(x)) : [] })) : [];
  check("NOTES_CONTENT.sections exactly matches screens/10 /notes sections, titles and lines (all 4 sections in order)", parsedSections.length === 4 && JSON.stringify(parsedSections) === JSON.stringify(catSections), `source=${parsedSections.length} catalog=${catSections.length} titles=[${parsedSections.map((s) => s.title).join(" | ").slice(0, 120)}]`);
} catch (e) {
  check("authored screens/10 notes parsed for exact copy", false, String((e as Error)?.message ?? e));
}

if (failures > 0) {
  console.log(`CONTENT CHECK FAILED (${failures} failures)`);
  process.exit(1);
}
console.log("CONTENT CHECK PASSED");
