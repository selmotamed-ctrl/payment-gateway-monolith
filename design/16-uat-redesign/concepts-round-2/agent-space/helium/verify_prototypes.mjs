import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { execSync } from "node:child_process";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { chromium } = require("/home/salem/payment-gateway-monolith/tests/node_modules/playwright");

const BASE = "/home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2";
const CONCEPTS = [
  { slug: "concept-1-clearinghouse", vec: [1, 1, 1, 1, 1, 1], fold1Btn: '[data-seam="fold1"]', fold2Btn: '[data-seam="fold2"]', glossSel: '[data-gloss]', nextSel: '#next-case-btn', stateSel: '.preview-bar button[data-state="pass"]', stateFailSel: '.preview-bar button[data-state="fail"]', stateBlockedSel: '.preview-bar button[data-state="blocked"]', stateBeforeSel: '.preview-bar button[data-state="before"]' },
  { slug: "concept-2-docket", vec: [3, 3, 3, 3, 3, 3], fold1Btn: '[data-annex="1"]', fold2Btn: '[data-annex="2"]', glossSel: '[data-t]', nextSel: '#next-docket-link', stateSel: '.state-strip button[data-p="pass"]', stateFailSel: '.state-strip button[data-p="fail"]', stateBlockedSel: '.state-strip button[data-p="blocked"]', stateBeforeSel: '.state-strip button[data-p="before"]' },
  { slug: "concept-3-interlock", vec: [2, 2, 2, 2, 2, 2], fold1Btn: '#tab-f1', fold2Btn: '#tab-f2', glossSel: '[data-chip]', nextSel: '#bench-next', stateSel: '.switch-bank button[data-s="pass"]', stateFailSel: '.switch-bank button[data-s="fail"]', stateBlockedSel: '.switch-bank button[data-s="blocked"]', stateBeforeSel: '.switch-bank button[data-s="before"]' },
  { slug: "concept-4-tape", vec: [5, 5, 5, 5, 5, 5], fold1Btn: '[data-rtab="why"]', fold2Btn: '[data-rtab="proof"]', glossSel: '[data-lex]', nextSel: '#tape-next', stateSel: '.mode-pills button[data-m="pass"]', stateFailSel: '.mode-pills button[data-m="fail"]', stateBlockedSel: '.mode-pills button[data-m="blocked"]', stateBeforeSel: '.mode-pills button[data-m="before"]' }
];

const glossaryRef = JSON.parse(fs.readFileSync(path.join(BASE, "glossary.json"), "utf8"));
const systemRef = JSON.parse(fs.readFileSync(path.join(BASE, "system-index.json"), "utf8"));

const lines = [];
const log = (s = "") => { console.log(s); lines.push(s); };
let failures = 0;

function extractConstJson(html, name) {
  const marker = `const ${name} = `;
  const start = html.indexOf(marker);
  if (start === -1) return null;
  let i = start + marker.length;
  let depth = 0;
  let inStr = false;
  let esc = false;
  for (; i < html.length; i++) {
    const ch = html[i];
    if (inStr) {
      if (esc) esc = false;
      else if (ch === "\\") esc = true;
      else if (ch === '"') inStr = false;
      continue;
    }
    if (ch === '"') { inStr = true; continue; }
    if (ch === "{") depth++;
    else if (ch === "}") {
      depth--;
      if (depth === 0) {
        return JSON.parse(html.slice(start + marker.length, i + 1));
      }
    }
  }
  return null;
}

function wordsOf(txt) {
  return (txt || "").replace(/\s+/g, " ").trim().split(" ").filter(Boolean);
}

function sentencesOf(txt) {
  return (txt || "").split(/(?<=[.!?])\s+|\n+/).map(s => s.replace(/\s+/g, " ").trim()).filter(s => wordsOf(s).length >= 10);
}

function hamming(a, b) {
  let d = 0;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) d++;
  return d;
}

function canonicalize(obj) {
  if (Array.isArray(obj)) return obj.map(canonicalize);
  if (obj && typeof obj === "object") {
    const out = {};
    for (const k of Object.keys(obj).sort()) out[k] = canonicalize(obj[k]);
    return out;
  }
  return obj;
}

log("=== ROUND 2 DETERMINISTIC VERIFICATION ===");
log(`Date: ${new Date().toISOString()}`);

// 0. Doc word counts
for (const doc of ["reconciliation.md", "morphology.md"]) {
  const wc = wordsOf(fs.readFileSync(path.join(BASE, doc), "utf8")).length;
  log(`[DOC] ${doc}: ${wc} words`);
}

// 1. Pairwise Zwicky Hamming distance
log("\n=== 1. ZWICKY PAIRWISE HAMMING DISTANCE (must be >= 4/6) ===");
for (let i = 0; i < CONCEPTS.length; i++) {
  for (let j = i + 1; j < CONCEPTS.length; j++) {
    const d = hamming(CONCEPTS[i].vec, CONCEPTS[j].vec);
    log(`  ${CONCEPTS[i].slug} vs ${CONCEPTS[j].slug}: ${d}/6 ${d >= 4 ? "PASS" : "FAIL"}`);
    if (d < 4) failures++;
  }
}

// 2. Glossary & System Index Single-Source + Zero-Auto-Action Static Audit
log("\n=== 2. STATIC GLOSSARY, SYSTEM-INDEX & AUTO-ACTION AUDIT ===");
const FORBIDDEN_BTN_RE = /(make bank go silent|send 25|seed fixture|replay webhook|prepare this step|run & pass|i saw it pass|mark complete|auto-login|simulate payment|trigger timeout|reset sandbox)/i;
const FORBIDDEN_NET_RE = /\bfetch\s*\(|XMLHttpRequest|WebSocket|src\s*=\s*["']https?:|href\s*=\s*["']https?:\/\/cdn|fonts\.googleapis/i;
const EMOJI_RE = /[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}]/u;

for (const c of CONCEPTS) {
  const file = path.join(BASE, c.slug, "index.html");
  const html = fs.readFileSync(file, "utf8");
  const gObj = extractConstJson(html, "GLOSSARY");
  const sObj = extractConstJson(html, "SYSTEM_INDEX");
  const gMatch = JSON.stringify(canonicalize(gObj)) === JSON.stringify(canonicalize(glossaryRef));
  const sMatch = JSON.stringify(canonicalize(sObj)) === JSON.stringify(canonicalize(systemRef));
  if (!gMatch || !sMatch) failures++;

  const hasFetchOrCdn = FORBIDDEN_NET_RE.test(html);
  const hasEmoji = EMOJI_RE.test(html);
  const hasFormOrInput = /<(form|input|select|textarea)\b/i.test(html);
  const hasForbiddenBtn = FORBIDDEN_BTN_RE.test(html.replace(/const GLOSSARY =[\s\S]*?const SYSTEM_INDEX =[\s\S]*?};/, ""));
  if (hasFetchOrCdn || hasEmoji || hasFormOrInput || hasForbiddenBtn) failures++;

  // Check duplicate multi-sentence glossary definitions outside GLOSSARY const
  const bodyAfterIndex = html.slice(html.indexOf("const SYSTEM_INDEX ="));
  let dupGloss = 0;
  for (const [k, v] of Object.entries(glossaryRef)) {
    if (v.plain_def && bodyAfterIndex.includes(v.plain_def)) dupGloss++;
  }
  if (dupGloss > 0) failures++;

  log(`  ${c.slug}: ${Buffer.byteLength(html)}B | GLOSSARY=${gMatch ? "EXACT" : "DIFF"} | SYSTEM_INDEX=${sMatch ? "EXACT" : "DIFF"} | net/cdn=${hasFetchOrCdn} | form/input=${hasFormOrInput} | emoji=${hasEmoji} | forbidden_btn=${hasForbiddenBtn} | dup_gloss_outside=${dupGloss}`);
}

// 3. Headless Chromium Rendering, Layout, Interaction, Duplicate-Sentence & Word-Count Audit
log("\n=== 3. HEADLESS CHROMIUM (1440x900) PROBE, WORD COUNTS & DUPLICATE SCAN ===");
const inputsDir = path.join(BASE, "cold-reads", "inputs");
fs.mkdirSync(inputsDir, { recursive: true });

const browser = await chromium.launch({ headless: true });
const divergence = [];

for (const c of CONCEPTS) {
  const shotDir = path.join(BASE, "screenshots", c.slug);
  fs.mkdirSync(shotDir, { recursive: true });
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(`pageerror: ${e.message}`));
  page.on("console", m => { if (m.type() === "error") errors.push(`console.error: ${m.text()}`); });

  const urlBase = `file://${path.join(BASE, c.slug, "index.html")}`;
  const stopTexts = {};
  let maxDomDepth = 0;
  let borderedCount = 0;
  let landmarks = [];
  let layoutMode = "";
  let totalControls = 0;

  for (const stop of ["case-a", "case-b", "home"]) {
    await page.goto(`${urlBase}#${stop}`, { waitUntil: "load" });
    await page.waitForTimeout(120);

    const probe = await page.evaluate(() => {
      const ovf = document.documentElement.scrollWidth > document.documentElement.clientWidth;
      const bodyText = document.body.innerText;
      const mainEl = document.querySelector("main");
      const mainText = mainEl ? mainEl.innerText : bodyText;

      // DOM depth
      let maxD = 0;
      const walk = (el, d) => { if (d > maxD) maxD = d; for (const ch of el.children) walk(ch, d + 1); };
      walk(document.body, 0);

      // Bordered box count (elements with all 4 visible borders > 0 and width >= 80, height >= 36)
      let boxes = 0;
      for (const el of document.querySelectorAll("*")) {
        const cs = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        if (r.width >= 80 && r.height >= 36 &&
            parseFloat(cs.borderTopWidth) > 0 && parseFloat(cs.borderRightWidth) > 0 &&
            parseFloat(cs.borderBottomWidth) > 0 && parseFloat(cs.borderLeftWidth) > 0) {
          boxes++;
        }
      }

      // Landmarks
      const lm = ["header", "nav", "main", "aside", "footer"].filter(tag => document.querySelector(tag));

      // Primary CSS layout mode
      const mainCs = getComputedStyle(document.querySelector("main"));
      const shell = document.querySelector(".shell, .bilateral, .docket-body, .console-split");
      const layout = shell ? `${shell.className}:${getComputedStyle(shell).display}` : `main:${mainCs.display}`;

      // Enumerate controls
      const controls = [...document.querySelectorAll("button, a[href]")].map(el => ({
        tag: el.tagName,
        text: (el.innerText || el.getAttribute("aria-label") || "").replace(/\s+/g, " ").trim().slice(0, 60),
        href: el.getAttribute("href") || ""
      }));

      // Check dead hash links
      const deadHashes = controls.filter(x => x.href.startsWith("#") && !["#home", "#case-a", "#case-b"].includes(x.href));

      // Contrast spot-check (body fg vs bg)
      const bcs = getComputedStyle(document.body);
      const scrollH = document.documentElement.scrollHeight;
      const failVisible = !!(mainEl && /if .*fail|if falsified|if faulted|if leaked|if any lane leaks|if unauthorized|if the tape diverges/i.test(mainEl.innerText));
      const failRect = (() => {
        const cand = [...document.querySelectorAll(".fail-path, .refusal-note, .fault-bar, .fail-strip")][0];
        return cand ? cand.getBoundingClientRect().bottom : null;
      })();

      // Per-zone word counts (heuristic Diataxis budgets)
      const countTxt = (sel) => {
        const el = document.querySelector(sel);
        return el ? (el.innerText || "").replace(/\s+/g, " ").trim().split(" ").filter(Boolean).length : 0;
      };
      const zones = {
        anchor: countTxt(".anchor-strip p, .kicker, .bench-kicker, .crumb"),
        whatWhy: countTxt(".what-why, .lead-claim, .bench-purpose, .brief"),
        steps: [...document.querySelectorAll("ol.steps li, ol.procedure li, ol.ops li, ol.tape-steps li")].map(li => (li.innerText || "").replace(/\s+/g, " ").trim().split(" ").filter(Boolean).length),
        checkRows: document.querySelectorAll("table.checks tbody tr, table.exhibit tbody tr, table.meter tbody tr, table.check-tape tbody tr").length
      };

      return { ovf, sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth, scrollH, bodyText, mainText, maxD, boxes, lm, layout, controls, deadHashes, fg: bcs.color, bg: bcs.backgroundColor, failVisible, failRect, zones };
    });

    stopTexts[stop] = probe.mainText;
    if (probe.maxD > maxDomDepth) maxDomDepth = probe.maxD;
    if (stop === "case-a") { borderedCount = probe.boxes; landmarks = probe.lm; layoutMode = probe.layout; totalControls = probe.controls.length; }

    const mainWords = wordsOf(probe.mainText).length;
    const bodyWords = wordsOf(probe.bodyText).length;
    const aboveFoldFail = stop === "home" ? "n/a" : (probe.failRect !== null && probe.failRect <= 900 ? `YES (bottom=${Math.round(probe.failRect)}px)` : `NO (bottom=${probe.failRect})`);
    if (probe.ovf || probe.deadHashes.length > 0 || (stop !== "home" && (!probe.failVisible || (probe.failRect !== null && probe.failRect > 900)))) failures++;

    const maxStep = probe.zones.steps.length ? Math.max(...probe.zones.steps) : 0;
    const stepFlag = (probe.zones.steps.length > 6 || maxStep > 18) ? " OVER" : "";
    const zoneStr = stop === "home" ? "" : ` | zones[anchor=${probe.zones.anchor}/20, whatWhy=${probe.zones.whatWhy}/55, steps=${probe.zones.steps.length}x(max ${maxStep}/18)${stepFlag}, checks=${probe.zones.checkRows}/4]`;
    log(`  [${c.slug} #${stop}] ovf=${probe.ovf} (${probe.sw}/${probe.cw}) | height=${probe.scrollH}px | mainWords=${mainWords} (body=${bodyWords})${zoneStr} | deadHashes=${probe.deadHashes.length} | failAbove900=${aboveFoldFail} | controls=${probe.controls.length}`);
    if (stop === "case-a") {
      log(`    controls_enum: ${probe.controls.map(x => `${x.tag}:${x.text || x.href}`).join(" ; ")}`);
    }

    // Save clean default screenshot + innerText for cold readers
    await page.screenshot({ path: path.join(shotDir, `${stop}.png`), fullPage: false });
    fs.writeFileSync(path.join(inputsDir, `${c.slug}-${stop}.txt`), probe.bodyText, "utf8");
  }

  // Duplicate >=10-word explanatory sentence scan across #home, #case-a, #case-b
  const seen = new Map();
  let dups = [];
  for (const stop of ["home", "case-a", "case-b"]) {
    const sents = new Set(sentencesOf(stopTexts[stop]));
    for (const s of sents) {
      const norm = s.toLowerCase();
      if (seen.has(norm) && seen.get(norm) !== stop) {
        dups.push(`${seen.get(norm)} & ${stop}: "${s}"`);
      } else {
        seen.set(norm, stop);
      }
    }
  }
  log(`  [${c.slug}] duplicate >=10-word sentences across views: ${dups.length}${dups.length ? " -> " + dups.join(" | ") : " (PASS)"}`);
  if (dups.length > 0) failures++;

  // Interactive probes on #case-a: Next Case, Fold 1, Fold 2, Glossary, State Preview, RTL
  await page.goto(`${urlBase}#case-a`, { waitUntil: "load" });
  await page.click(c.glossSel);
  await page.waitForTimeout(60);
  const glossOk = await page.evaluate(() => /numeric\(18,4\)|bank did not answer|unique key|practice bank|helper app|status inquiry|uneditable money/i.test(document.body.innerText));

  await page.click(c.fold1Btn);
  await page.waitForTimeout(60);
  const fold1Text = await page.evaluate(() => document.body.innerText);
  const fold1Ok = /24\.000|UNKNOWN|idempotency/i.test(fold1Text);

  await page.click(c.fold2Btn);
  await page.waitForTimeout(60);
  const fold2Ok = await page.evaluate(() => /confirm_writes\.rs:91|attempts\.rs:110/.test(document.body.innerText));

  // State preview switcher checks + pass screenshot
  await page.click(c.stateSel);
  await page.waitForTimeout(60);
  const passOk = await page.evaluate(() => /SUCCEEDED|Idempotent|zero-sum|CONFIRMED|24\+1=25\.000|Single entry|Idempotent return/i.test(document.body.innerText));
  await page.screenshot({ path: path.join(shotDir, "case-a-pass.png"), fullPage: false });

  await page.click(c.stateFailSel);
  await page.waitForTimeout(60);
  const failOk = await page.evaluate(() => /50\.000|2nd debit|FAILED|TIMEOUT!/i.test(document.body.innerText));

  await page.click(c.stateBlockedSel);
  await page.waitForTimeout(60);
  const blkOk = await page.evaluate(() => /\/ready|UNPOWERED|NO SEED|Data Lab off|UNREACHABLE|BLOCKED/i.test(document.body.innerText));

  await page.click(c.stateBeforeSel);
  await page.waitForTimeout(60);

  // One obvious Next Case click to #case-b
  await page.click(c.nextSel);
  await page.waitForTimeout(100);
  const nextOk = page.url().endsWith("#case-b") && await page.evaluate(() => /AML_CONFIDENTIAL_ROLE_REQUIRED|AML/i.test(document.body.innerText));

  // RTL sanity check screenshot on #case-a
  await page.goto(`${urlBase}#case-a`, { waitUntil: "load" });
  await page.evaluate(() => document.documentElement.setAttribute("dir", "rtl"));
  await page.waitForTimeout(80);
  const rtlOvf = await page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth);
  await page.screenshot({ path: path.join(shotDir, "rtl-case-a.png"), fullPage: false });

  if (!glossOk || !fold1Ok || !fold2Ok || !passOk || !failOk || !blkOk || !nextOk || rtlOvf || errors.length > 0) failures++;
  log(`  [${c.slug}] interactive: gloss=${glossOk} fold1=${fold1Ok} fold2=${fold2Ok} pass=${passOk} fail=${failOk} blocked=${blkOk} nextCase=${nextOk} rtlOvf=${rtlOvf} errors=${errors.length}`);
  if (errors.length) log(`    ERRORS: ${errors.join("; ")}`);

  divergence.push({ slug: c.slug, bytes: fs.statSync(path.join(BASE, c.slug, "index.html")).size, maxDomDepth, borderedCount, landmarks: landmarks.join(","), layoutMode, controls: totalControls });
  await ctx.close();
}

// Render Canary Screen for Cold-Reader Calibration
{
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  await page.goto(`file://${path.join(BASE, "cold-reads", "canary.html")}`, { waitUntil: "load" });
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(BASE, "cold-reads", "canary.png"), fullPage: false });
  const canaryTxt = await page.evaluate(() => document.body.innerText);
  fs.writeFileSync(path.join(BASE, "cold-reads", "canary.txt"), canaryTxt, "utf8");
  await ctx.close();
  log("\n[CANARY] Rendered cold-reads/canary.png + canary.txt");
}

await browser.close();

log("\n=== 4. STRUCTURAL DIVERGENCE MATRIX ===");
for (const d of divergence) {
  log(`  ${d.slug.padEnd(25)} | ${String(d.bytes).padStart(6)}B | domDepth=${d.maxDomDepth} | borderedBoxes=${d.borderedCount} | controls=${d.controls} | landmarks=[${d.landmarks}] | layout=${d.layoutMode}`);
}

log("\n=== 5. UNTRACKED-SAFE BASELINE DIFF & GIT STATUS ===");
const currentHashes = execSync(
  'find design/16-uat-redesign -path design/16-uat-redesign/concepts-round-2 -prune -o -type f -print0 | sort -z | xargs -0 -r sha256sum',
  { cwd: "/home/salem/payment-gateway-monolith", encoding: "utf8" }
);
const baseline = fs.readFileSync(path.join(BASE, ".baseline-sha256.txt"), "utf8");
const hashClean = currentHashes === baseline;
log(`  baseline_sha256_diff: ${hashClean ? "EMPTY (CLEAN)" : "CHANGED!"}`);
if (!hashClean) failures++;

const gitStatus = execSync("git status --short", { cwd: "/home/salem/payment-gateway-monolith", encoding: "utf8" }).trim();
const gitDiff = execSync("git diff --name-only", { cwd: "/home/salem/payment-gateway-monolith", encoding: "utf8" }).trim();
log(`  git_status_short: ${gitStatus || "(empty)"}`);
log(`  git_diff_name_only: ${gitDiff || "(empty)"}`);

log(`\n=== SUMMARY: ${failures === 0 ? "ALL CHECKS PASSED" : `${failures} FAILURE(S)`} ===`);
fs.writeFileSync(path.join(BASE, "checks.txt"), lines.join("\n") + "\n", "utf8");
process.exit(failures === 0 ? 0 : 1);
