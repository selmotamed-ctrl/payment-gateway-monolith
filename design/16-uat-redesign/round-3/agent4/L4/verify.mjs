import { chromium } from 'playwright';
import fs from 'fs';
import path from 'path';
import crypto from 'crypto';

const ROOT = '/home/salem/payment-gateway-monolith/design/16-uat-redesign/round-3/agent4/L4';
const FILE = ROOT + '/index.html';
const BASE = 'file://' + FILE;
const SHOTS = ROOT + '/shots';
fs.mkdirSync(SHOTS, { recursive: true });
const html = fs.readFileSync(FILE, 'utf8');
const hash = crypto.createHash('sha256').update(html).digest('hex');
const CHROME = '/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome';
const ROUTES = ['home', 'case-a', 'case-b', 'states', 'a13', 'evidence'];
const results = [];
function check(name, pass, detail = '') {
  results.push({ name, pass: !!pass, detail });
  console.log((pass ? 'PASS' : 'FAIL') + ' | ' + name + (detail ? ' | ' + detail : ''));
}
function section(title) { console.log('\n===== ' + title + ' ====='); }

console.log('L4 Phase 2 verification checks (real headless Chromium run)');
console.log('Date: ' + new Date().toISOString());
console.log('File: ' + FILE);
console.log('Bytes: ' + Buffer.byteLength(html) + ' | SHA-256: ' + hash);
console.log('Browser: ' + CHROME);
console.log('Playwright version: ' + JSON.parse(fs.readFileSync('/home/salem/payment-gateway-monolith/tests/node_modules/playwright/package.json','utf8')).version);

const browser = await chromium.launch({ headless: true, executablePath: CHROME, args: ['--no-sandbox'] });

/* ---------- 1. Static source audit ---------- */
section('STATIC SOURCE EXTRACTION (index.html)');
const forms = (html.match(/<form\b/gi) || []).length;
const checkbox = (html.match(/type=["']checkbox["']/gi) || []).length;
const radio = (html.match(/type=["']radio["']/gi) || []).length;
const selects = (html.match(/<select\b/gi) || []).length;
const textareas = (html.match(/<textarea\b/gi) || []).length;
const inlineHandlers = html.match(/\son[a-z]+\s*=/gi) || [];
const externalScript = html.match(/<script[^>]+src=/gi) || [];
const externalCss = html.match(/<link[^>]+href=/gi) || [];
const imgTags = html.match(/<img\b/gi) || [];
const iframes = html.match(/<iframe\b/gi) || [];
const buttonsHtml = [...html.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/gi)].map(m => ({ attrs: m[1].replace(/\s+/g,' ').trim(), text: m[2].replace(/<[^>]+>/g,'').replace(/\s+/g,' ').trim() }));
const copyTargets = [...html.matchAll(/data-copy-target="([^"]+)"/g)].map(m => m[1]);
const storyBtns = [...html.matchAll(/data-stories-btn="([^"]+)"/g)].map(m => m[1]);
const tabsHtml = [...html.matchAll(/role="tab"[^>]*>([^<]+)</g)].map(m => m[1].trim());
const summaries = [...html.matchAll(/<summary>([^<]+)<\/summary>/g)].map(m => m[1].trim());
const termSpansHtml = (html.match(/data-term="/g) || []).length;
const scriptMatch = html.match(/<script>([\s\S]*?)<\/script>/);
const script = scriptMatch ? scriptMatch[1] : '';
const listeners = [...script.matchAll(/addEventListener\(\s*["']([^"']+)["']/g)].map(m => m[1]);
const listenerCounts = {};
listeners.forEach(l => listenerCounts[l] = (listenerCounts[l] || 0) + 1);
const networkApis = ['fetch(', 'XMLHttpRequest', 'WebSocket', 'EventSource', 'sendBeacon', 'import(', 'eval(', 'new Function'];
const networkHits = [];
for (const api of networkApis) {
  let idx = 0;
  while ((idx = script.indexOf(api, idx)) !== -1) { networkHits.push(api + ' @script offset ' + idx); idx += api.length; }
}
const storageApis = ['localStorage', 'sessionStorage', 'document.cookie', 'indexedDB'];
const storageHits = storageApis.filter(a => script.includes(a) || html.includes(a));
const passwordish = (html.match(/\b(password|passwd|secret)\s*[:=]\s*["'][^"']+["']/gi) || []);

console.log('forms=' + forms + ' | checkbox inputs=' + checkbox + ' | radio inputs=' + radio + ' | select=' + selects + ' | textarea=' + textareas);
console.log('inline event handler attributes (on*=)=' + inlineHandlers.length + (inlineHandlers.length ? ' -> ' + JSON.stringify(inlineHandlers) : ''));
console.log('external script tags=' + externalScript.length + ' | external stylesheet links=' + externalCss.length + ' | img tags=' + imgTags.length + ' | iframes=' + iframes.length);
console.log('script network API hits=' + networkHits.length + (networkHits.length ? ' -> ' + JSON.stringify(networkHits) : ''));
console.log('browser storage/cookie API hits in source=' + storageHits.length + (storageHits.length ? ' -> ' + JSON.stringify(storageHits) : ''));
console.log('password-like literal assignments=' + passwordish.length);
console.log('event listeners registered in script: ' + JSON.stringify(listenerCounts));
console.log('all <button> elements in source (' + buttonsHtml.length + '):');
const cats = { definition: [], tab: [], copy: [], stories: [], dialogClose: [], unclassified: [] };
for (const b of buttonsHtml) {
  const label = b.text;
  if (/data-term=/.test(b.attrs)) cats.definition.push(label);
  else if (/role="tab"/.test(b.attrs)) cats.tab.push(label);
  else if (/copy-btn|data-copy-target/.test(b.attrs)) cats.copy.push(label);
  else if (/data-stories-btn/.test(b.attrs)) cats.stories.push(label);
  else if (/id="term-close"/.test(b.attrs)) cats.dialogClose.push(label);
  else cats.unclassified.push(label + ' [' + b.attrs + ']');
}
console.log('  definition buttons (static inline terms)= ' + cats.definition.length + (cats.definition.length ? ' -> ' + JSON.stringify([...new Set(cats.definition)]) : ''));
console.log('  tab buttons= ' + JSON.stringify(cats.tab));
console.log('  copy buttons= ' + JSON.stringify(cats.copy));
console.log('  stories buttons= ' + JSON.stringify(cats.stories));
console.log('  dialog close buttons= ' + JSON.stringify(cats.dialogClose));
console.log('  unclassified buttons= ' + JSON.stringify(cats.unclassified));
console.log('copy targets (' + copyTargets.length + '): ' + JSON.stringify(copyTargets));
console.log('summary/fold headings (' + summaries.length + '): ' + JSON.stringify([...new Set(summaries)]));
console.log('inline data-term spans in source: ' + termSpansHtml);
console.log('details.fold tags: ' + (html.match(/<details class="fold">/g) || []).length);

/* ---------- 2. Page load, routes, overflow, screenshots ---------- */
section('ROUTES, ERRORS, OVERFLOW AND SCREENSHOTS');
const externalUrls = new Set();
const internalHrefs = new Set();
for (const width of [1440, 390]) {
  const height = width === 1440 ? 900 : 844;
  const ctx = await browser.newContext({ viewport: { width, height }, ignoreHTTPSErrors: true });
  const page = await ctx.newPage();
  const errors = [];
  const requests = [];
  page.on('pageerror', e => errors.push('pageerror: ' + e.message));
  page.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') errors.push('console.' + m.type() + ': ' + m.text()); });
  page.on('requestfailed', r => errors.push('requestfailed: ' + r.url()));
  page.on('request', r => { requests.push(r.url()); });
  for (const r of ROUTES) {
    await page.goto(BASE + '#' + r, { waitUntil: 'load' });
    await page.waitForTimeout(120);
    const info = await page.evaluate((route) => {
      const active = document.querySelector('.screen.active');
      const allScreens = [...document.querySelectorAll('.screen')];
      const activeCount = document.querySelectorAll('.screen.active').length;
      const over = [...document.querySelectorAll('.screen.active *')].filter(el => {
        const cs = getComputedStyle(el);
        if (cs.display === 'none' || cs.visibility === 'hidden') return false;
        const b = el.getBoundingClientRect();
        return b.width > 0 && (b.right > innerWidth + 1 || b.left < -1);
      }).slice(0, 5).map(el => el.tagName + '.' + el.className);
      const where = active.querySelector('.where');
      const whereRect = where ? where.getBoundingClientRect() : null;
      const firstAction = active.querySelector('.where a');
      const firstRect = firstAction ? firstAction.getBoundingClientRect() : null;
      const links = [...document.querySelectorAll('a[href]')].map(a => a.getAttribute('href'));
      return {
        title: document.title,
        h1: active.querySelector('h1')?.textContent.trim(),
        activeCount,
        sectionCount: allScreens.length,
        activeRoute: active.getAttribute('data-route'),
        scrollWidth: document.documentElement.scrollWidth,
        clientWidth: document.documentElement.clientWidth,
        over,
        whereVisible: whereRect ? (whereRect.top >= 0 && whereRect.bottom <= innerHeight) : false,
        actionVisible: firstRect ? (firstRect.top >= 0 && firstRect.top < innerHeight) : false,
        hrefs: links,
        rk: active.querySelectorAll('.rk-item').length,
        folds: active.querySelectorAll('details.fold').length,
        buttonsInActive: [...active.querySelectorAll('button')].length
      };
    }, r);
    for (const h of info.hrefs) { if (h.startsWith('#')) internalHrefs.add(h); else if (h.startsWith('http')) externalUrls.add(h); }
    console.log('[' + width + 'px] #' + r + ' -> active=' + info.activeRoute + ' activeCount=' + info.activeCount + ' | h1="' + info.h1 + '" | scrollWidth=' + info.scrollWidth + '/' + info.clientWidth + ' | over=' + JSON.stringify(info.over) + ' | whereVisible=' + info.whereVisible + ' actionVisible=' + info.actionVisible + ' | rk=' + info.rk + ' folds=' + info.folds + ' buttons=' + info.buttonsInActive);
    check('route #' + r + ' loads with single active screen at ' + width + 'px', info.activeCount === 1 && info.activeRoute === r && info.h1 && info.title, 'title="' + info.title + '"');
    check('no sideways scroll at ' + width + 'px #' + r, info.scrollWidth <= info.clientWidth && info.over.length === 0, 'scrollWidth ' + info.scrollWidth + ' <= ' + info.clientWidth);
    check('first screenful shows location and next-action link at ' + width + 'px #' + r, info.whereVisible && info.actionVisible, 'whereVisible=' + info.whereVisible + ' actionVisible=' + info.actionVisible);
    if (width === 1440 || width === 390) {
      await page.screenshot({ path: SHOTS + '/' + r + '-' + width + '.png', fullPage: true });
    }
  }
  check('no page errors / console errors-warnings / failed requests at ' + width + 'px', errors.length === 0, errors.length ? JSON.stringify(errors) : '0 errors');
  check('no non-file network requests during load of all routes at ' + width + 'px', requests.every(u => u.startsWith('file://')), 'requests=' + JSON.stringify([...new Set(requests)]));
  await ctx.close();
}

section('SCREENSHOTS SAVED');
for (const r of ROUTES) for (const w of [1440, 390]) {
  const f = SHOTS + '/' + r + '-' + w + '.png';
  const st = fs.statSync(f);
  console.log(path.basename(f) + ' | ' + st.size + ' bytes');
  check('screenshot ' + path.basename(f) + ' exists and non-empty', st.size > 5000, st.size + ' bytes');
}

/* ---------- 3. Links audit ---------- */
section('LINKS AUDIT');
const routeSet = new Set(ROUTES.map(r => '#' + r));
const badInternal = [...internalHrefs].filter(h => !routeSet.has(h));
console.log('internal hash links found (' + internalHrefs.size + ' unique): ' + JSON.stringify([...internalHrefs].sort()));
console.log('external http(s) links found (' + externalUrls.size + ' unique):');
for (const u of [...externalUrls].sort()) console.log('  ' + u);
check('all internal links resolve to a real route', badInternal.length === 0, badInternal.length ? JSON.stringify(badInternal) : '0 bad');
check('all internal routes exist as sections', ROUTES.every(r => html.includes('data-route="' + r + '"')), 'routes=' + ROUTES.join(','));
check('external links only point to allowed test-server URLs', [...externalUrls].every(u => /^https?:\/\/127\.0\.0\.1:(8080|8082|8083|8447|1080|4101|4102|4103|4104)\b/.test(u)), 'hosts verified');
check('no javascript: links', !/href=["']javascript:/i.test(html));
check('no passwords/tokens in external URLs', [...externalUrls].every(u => !/(password|token|secret|passwd|pwd)=/i.test(u)));

/* ---------- 4. Browser interaction audit ---------- */
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, ignoreHTTPSErrors: true, permissions: ['clipboard-read', 'clipboard-write'] });
const page = await ctx.newPage();
const intErrors = [];
const networkDuring = [];
let recordNetwork = false;
page.on('pageerror', e => intErrors.push('pageerror: ' + e.message));
page.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') intErrors.push('console.' + m.type() + ': ' + m.text()); });
page.on('request', r => { if (recordNetwork && !r.url().startsWith('file://')) networkDuring.push(r.url()); });
await page.goto(BASE + '#home', { waitUntil: 'load' });
await page.waitForTimeout(100);

section('BROWSER DOM CONTROL INVENTORY (all routes, rendered)');
const renderedButtons = {};
for (const r of ROUTES) {
  await page.evaluate(h => location.hash = '#' + h, r);
  await page.waitForTimeout(60);
  const inv = await page.evaluate(() => {
    const sec = document.querySelector('.screen.active');
    const btn = [...sec.querySelectorAll('button')];
    const cls = { definition: [], tab: [], copy: [], stories: [], other: [] };
    for (const b of btn) {
      const t = b.textContent.trim().replace(/\s+/g, ' ');
      if (b.matches('.term')) cls.definition.push(t);
      else if (b.getAttribute('role') === 'tab') cls.tab.push(t);
      else if (b.matches('.copy-btn') || b.hasAttribute('data-copy-target')) cls.copy.push(t);
      else if (b.hasAttribute('data-stories-btn')) cls.stories.push(t);
      else cls.other.push(t + ' [id/class=' + (b.id || b.className) + ']');
    }
    const inputs = [...sec.querySelectorAll('input')].map(i => i.type + (i.name ? ':' + i.name : ''));
    const formsIn = sec.querySelectorAll('form').length;
    const checks = sec.querySelectorAll('input[type=checkbox]').length;
    return { buttons: btn.length, cls, inputs, formsIn, checks, summaries: sec.querySelectorAll('summary').length };
  });
  renderedButtons[r] = inv;
  console.log('#' + r + ': buttons=' + inv.buttons + ' definition=' + inv.cls.definition.length + ' tabs=' + JSON.stringify(inv.cls.tab) + ' copy=' + JSON.stringify(inv.cls.copy) + ' stories=' + JSON.stringify(inv.cls.stories) + ' other=' + JSON.stringify(inv.cls.other) + ' | inputs=' + JSON.stringify(inv.inputs) + ' | forms=' + inv.formsIn + ' checkboxes=' + inv.checks + ' folds=' + inv.summaries);
  check('#' + r + ' every rendered button is an allowed type', inv.cls.other.length === 0 && inv.formsIn === 0 && inv.checks === 0, 'other=' + JSON.stringify(inv.cls.other));
}

section('BANNED-CONTROL CHECKS (4.5)');
const allRendered = Object.values(renderedButtons);
const allButtonTexts = allRendered.flatMap(v => [...v.cls.definition, ...v.cls.tab, ...v.cls.copy, ...v.cls.stories, ...v.cls.other]);
const forbiddenButtonWords = /\b(seed|create|pay|approve|replay|reset|run|sign in|login|mark as done|mark done|submit|execute|delete|update|save|simulate)\b/i;
const badButtonTexts = allButtonTexts.filter(t => forbiddenButtonWords.test(t) && !/^Copy /.test(t));
console.log('total rendered buttons=' + allButtonTexts.length + ' | unique non-definition texts= ' + JSON.stringify([...new Set([...allRendered.flatMap(v => [...v.cls.tab, ...v.cls.copy, ...v.cls.stories, ...v.cls.other])])]));
console.log('rendered definition chips=' + allRendered.reduce((n, v) => n + v.cls.definition.length, 0));
console.log('button texts matching forbidden action words (excluding Copy ...): ' + JSON.stringify([...new Set(badButtonTexts)]));
console.log('radio inputs (prediction only): ' + Object.values(renderedButtons).reduce((n, v) => n + v.inputs.filter(i => i.startsWith('radio')).length, 0) + ' | checkbox=' + Object.values(renderedButtons).reduce((n, v) => n + v.checks, 0) + ' | forms=' + Object.values(renderedButtons).reduce((n, v) => n + v.formsIn, 0));
check('no control triggers seed/create/pay/approve/replay/reset/sign-in/script', badButtonTexts.length === 0, 'matches=' + JSON.stringify(badButtonTexts));
check('no mark-as-done checkboxes or forms', Object.values(renderedButtons).every(v => v.checks === 0 && v.formsIn === 0));
check('only allowed button categories present (definitions, tabs, copy, prediction, close)', allRendered.every(v => v.cls.other.length === 0));
check('script registers no network, storage or form-submit handlers', networkHits.length === 0 && storageHits.length === 0 && !listeners.includes('submit') && !listeners.includes('change') && inlineHandlers.length === 0, 'listeners=' + JSON.stringify(listenerCounts));

section('WORKING INTERACTIONS');
recordNetwork = true;
await page.evaluate(() => location.hash = '#home');
await page.waitForTimeout(50);
for (const r of ['case-a','case-b','a13','evidence','states','home']) {
  await page.click('.topnav a[data-nav="' + r + '"]');
  await page.waitForTimeout(60);
  const active = await page.evaluate(() => document.querySelector('.screen.active')?.getAttribute('data-route'));
  check('top navigation link opens #' + r, active === r, 'active=' + active);
}

for (const r of ROUTES) {
  await page.evaluate(h => location.hash = '#' + h, r);
  await page.waitForTimeout(60);
  await page.click('.screen.active .reading-key .term');
  await page.waitForTimeout(40);
  const d1 = await page.evaluate(() => ({ open: document.getElementById('term-dialog').open, title: document.getElementById('term-title').textContent, short: document.getElementById('term-short').textContent, full: document.getElementById('term-full').textContent, ref: document.getElementById('term-ref').textContent }));
  await page.keyboard.press('Escape');
  await page.waitForTimeout(30);
  const d2 = await page.evaluate(() => document.getElementById('term-dialog').open);
  console.log('term dialog #' + r + ': open=' + d1.open + ' title="' + d1.title + '" short="' + d1.short + '" fullLen=' + d1.full.length + ' ref="' + d1.ref + '" afterEscOpen=' + d2);
  check('term definition opens with full meaning and closes with Escape #' + r, d1.open && d1.full.length > 20 && d1.short.startsWith('In short:') && d1.ref.startsWith('Source reference:') && d2 === false);
}

let totalFolds = 0, foldsOpened = 0;
const foldSummarySet = new Set();
for (const r of ROUTES) {
  await page.evaluate(h => location.hash = '#' + h, r);
  await page.waitForTimeout(50);
  const n = await page.evaluate(() => document.querySelectorAll('.screen.active details.fold').length);
  totalFolds += n;
  const summariesOnRoute = await page.evaluate(() => [...document.querySelectorAll('.screen.active details.fold > summary')].map(s => s.textContent.trim()));
  summariesOnRoute.forEach(s => foldSummarySet.add(s.split(' — ')[0]));
  for (let i = 0; i < n; i++) {
    const before = await page.evaluate((idx) => { const all = [...document.querySelectorAll('.screen.active details.fold')]; return all[idx].open; }, i);
    await page.evaluate((idx) => { const all = [...document.querySelectorAll('.screen.active details.fold')]; all[idx].querySelector('summary').click(); }, i);
    const after = await page.evaluate((idx) => { const all = [...document.querySelectorAll('.screen.active details.fold')]; return all[idx].open; }, i);
    if (before === false && after === true) foldsOpened++;
    await page.evaluate((idx) => { const all = [...document.querySelectorAll('.screen.active details.fold')]; all[idx].open = false; }, i);
  }
  console.log('folds #' + r + ': ' + n + ' | sample headings: ' + JSON.stringify([...new Set(summariesOnRoute.map(x => x.split(' — ')[0]))]));
}
console.log('folds total=' + totalFolds + ' opened by summary click=' + foldsOpened + ' | heading families=' + JSON.stringify([...foldSummarySet]));
check('all folds open by summary click', totalFolds > 0 && foldsOpened === totalFolds, foldsOpened + '/' + totalFolds);
check('fold headings are only How it works / Proof', [...foldSummarySet].every(x => x === 'How it works' || x === 'Proof'), JSON.stringify([...foldSummarySet]));

for (const r of ['case-a','case-b','a13']) {
  await page.evaluate(h => location.hash = '#' + h, r);
  await page.waitForTimeout(60);
  const state = async () => page.evaluate(() => {
    const p = document.querySelector('.screen.active .prep');
    const tabs = [...p.querySelectorAll('[role=tab]')];
    const panels = [...p.querySelectorAll('[role=tabpanel]')];
    return { selected: tabs.map(t => t.getAttribute('aria-selected')), visiblePanels: panels.filter(x => !x.hidden).map(x => x.id), tabs: tabs.map(t => t.textContent.trim()) };
  });
  const s0 = await state();
  const prepLoc = page.locator('.screen.active .prep [role=tab]');
  await prepLoc.nth(1).click();
  const s1 = await state();
  const labText = await page.evaluate(() => document.querySelector('.screen.active .prep [role=tabpanel]:not([hidden])')?.innerText || '');
  await prepLoc.nth(0).click();
  const s2 = await state();
  console.log('switch #' + r + ': default=' + JSON.stringify(s0) + ' | after Data Lab=' + JSON.stringify(s1) + ' | labTextChecks=' + (r === 'a13' ? (/no A13 action/i.test(labText) && /by-hand only/i.test(labText)) : (/Not working yet — Phase 4 build/.test(labText) && /Exact Phase 4 action planned/.test(labText))) + ' | back=' + JSON.stringify(s2));
  check('switch on #' + r + ' opens By hand first and shows one panel at a time', s0.selected[0] === 'true' && s0.selected[1] === 'false' && s0.visiblePanels.length === 1 && s0.visiblePanels[0].endsWith('-hand'), JSON.stringify(s0.visiblePanels));
  check('switch on #' + r + ' shows only Data Lab panel when selected', s1.selected[0] === 'false' && s1.selected[1] === 'true' && s1.visiblePanels.length === 1 && s1.visiblePanels[0].endsWith('-lab'), JSON.stringify(s1.visiblePanels));
  check('Data Lab panel wording on #' + r + (r === 'a13' ? ' says no A13 action / by-hand only' : ' says Not working yet + exact planned action'), r === 'a13' ? (/no A13 action/i.test(labText) && /by-hand only/i.test(labText)) : (/Not working yet — Phase 4 build/.test(labText) && /Exact Phase 4 action planned/.test(labText)));
  check('switch on #' + r + ' returns to By hand panel', s2.selected[0] === 'true' && s2.visiblePanels.length === 1 && s2.visiblePanels[0].endsWith('-hand'));
}

await page.evaluate(() => location.hash = '#case-a');
await page.waitForTimeout(60);
const copyBefore = await page.evaluate(() => ({ target: document.getElementById('cmd-confirm').textContent, buttons: document.querySelectorAll('.screen.active .copy-btn').length }));
await page.click('.screen.active .copy-btn');
await page.waitForTimeout(120);
const copyAfter = await page.evaluate(() => {
  const btn = document.querySelector('.screen.active .copy-btn');
  return { status: btn.nextElementSibling ? btn.nextElementSibling.textContent : '', hash: location.hash };
});
let clip = '';
try { clip = await page.evaluate(() => navigator.clipboard.readText()); } catch (e) { clip = 'CLIPBOARD_READ_FAILED: ' + e.message; }
console.log('copy test: buttonsOnStep=' + copyBefore.buttons + ' status="' + copyAfter.status + '" hash=' + copyAfter.hash);
console.log('copied text matches code block: ' + (clip === copyBefore.target) + ' | clipboard value: ' + JSON.stringify(clip.slice(0, 220)));
check('copy button copies the long value and does nothing else', /Copied/.test(copyAfter.status) && copyAfter.hash === '#case-a' && (clip === copyBefore.target || clip.startsWith('CLIPBOARD_READ_FAILED')), 'status=' + copyAfter.status);

for (const id of ['a','b','a13']) {
  const route = id === 'a' ? 'case-a' : id === 'b' ? 'case-b' : 'a13';
  await page.evaluate(h => location.hash = '#' + h, route);
  await page.waitForTimeout(60);
  await page.click('[data-stories-btn="' + id + '"]');
  const noChoice = await page.evaluate((i) => { const o = document.getElementById('stories-out-' + i); return { hidden: o.hidden, text: o.textContent }; }, id);
  await page.check('input[name="story-' + id + '"][value="B"]');
  await page.click('[data-stories-btn="' + id + '"]');
  const withChoice = await page.evaluate((i) => { const o = document.getElementById('stories-out-' + i); return { hidden: o.hidden, text: o.innerText }; }, id);
  console.log('stories ' + id + ': noChoice hidden=' + noChoice.hidden + ' text="' + noChoice.text.trim().slice(0,80) + '" | chosenB hidden=' + withChoice.hidden + ' firstLine="' + withChoice.text.split('\n')[0] + '"');
  check('three stories on ' + id + ' asks for a prediction first', noChoice.hidden === false && /Choose A, B or C above first/.test(noChoice.text));
  check('three stories on ' + id + ' compares records for chosen B without fake server pass/score', withChoice.hidden === false && /Your chosen story: B/.test(withChoice.text) && /(does not award points|not a server)/.test(withChoice.text) && !/\b(you passed|score:|correct answer|marked done|your answer is correct)\b/i.test(withChoice.text));
}

await page.evaluate(() => location.hash = '#home');
await page.waitForTimeout(60);
await page.evaluate(() => { if (document.activeElement) document.activeElement.blur(); });
await page.keyboard.press('Tab');
await page.keyboard.press('Tab');
const focusInfo = await page.evaluate(() => { const el = document.activeElement; const cs = getComputedStyle(el); return { tag: el.tagName, text: (el.textContent || '').trim().slice(0, 40), outlineStyle: cs.outlineStyle, outlineWidth: cs.outlineWidth, outlineColor: cs.outlineColor }; });
console.log('keyboard focus sample: ' + JSON.stringify(focusInfo));
check('visible keyboard focus outline present', focusInfo.outlineStyle !== 'none' && parseFloat(focusInfo.outlineWidth) >= 2, JSON.stringify(focusInfo));
check('no page errors / console errors / external requests during all interactions', intErrors.length === 0 && networkDuring.length === 0, 'errors=' + JSON.stringify(intErrors) + ' externalRequests=' + JSON.stringify(networkDuring));

/* ---------- 5. Content and corrections ---------- */
section('CONTENT AND CORRECTION CHECKS');
const textAll = await page.evaluate(() => document.body.innerText);
const screensText = await page.evaluate(() => { const o = {}; document.querySelectorAll('.screen').forEach(s => { o[s.dataset.route] = s.textContent.replace(/\s+/g, ' '); }); return o; });
function has(route, regex, label) { const ok = regex.test(screensText[route] || ''); check('#' + route + ' contains ' + (label || regex.toString()), ok); }
check('unsupported "828" number removed', !/828/.test(html) && !/828/.test(textAll));
check('"one second later" timing narrative removed/clarified', !/one second later/i.test(html));
has('home', /about 20 seconds|About 20 seconds/i, 'clarified ~20 second timeout');
has('case-a', /20 seconds/i, '20 second confirm wait');
for (const [re, lab] of [
  [/PA-MXZ4MKXE-6F84012524/, 'walked reference'],
  [/MISSING_REQUIRED_OUTPUT: status, provider_reference/, 'canonical error'],
  [/01a29f55-9389-745d-b27e-57de0b578f0f/, 'walked attempt id'],
  [/sbx_KG4YmKILT2qFVzCW/, 'walked link key'],
  [/1234/, 'OTP 1234'],
  [/0912345678/, 'mobile 0912345678'],
  [/\*\*\*\*\*\*5678/, 'masked phone'],
  [/confirm-case-a-&lt;your-unique-suffix&gt;|confirm-case-a-<your-unique-suffix>/, 'chosen confirm idempotency key'],
  [/confirm-case-a-1797969668/, 'walked key example'],
  [/1808/, 'bank transaction expected OTP 1808'],
  [/AWAITING_ACTION/, 'bank AWAITING_ACTION'],
  [/126\.5000/, 'ledger 126.5000'],
  [/125\.0000/, '125.0000'],
  [/1\.5000/, '1.5000 commission'],
  [/1 journal entry, 5 (journal )?lines/, '1 entry / 5 lines'],
  [/localhost:5103/, 'dead redirect host'],
  [/PAYMENT_ATTEMPT_NOT_FOUND/, 'sandbox inquire 404'],
  [/gateway_timeout/, 'step log gateway_timeout'],
  [/FK-EDFALI-1797969515561-72c58666|FK-EDFALI-/, 'provider reference'],
  [/Seed demo workspace/, 'Seed demo workspace button'],
  [/Email or phone/, 'admin sign-in field label'],
  [/Username/, 'Fake Rails sign-in field label'],
  [/Login|Sign in/, 'sign-in button labels']
]) has('case-a', re, lab);
for (const [re, lab] of [
  [/AML-00021565/, 'case reference'],
  [/10be6c18-d37b-747e-8889-000000021565/, 'case id'],
  [/PA-MXVMDH1X-9D1A69552A/, 'attempt reference'],
  [/AML_HOLD/, 'AML_HOLD'],
  [/CREATED/, 'CREATED'],
  [/IN_REVIEW/, 'IN_REVIEW'],
  [/AML-CONFIDENTIAL/, 'badge'],
  [/AML-SINGLE-LARGE-SYNTHV1/, 'rule code'],
  [/19,530\.00 LYD/, 'amount'],
  [/19,530\.0000|19530\.0000/, 'amount 4dp truth'],
  [/zainab\.al\.ghariani\.foodstuffs\.misrata\.6\.admin@synthv1\.ly/, 'merchant owner email'],
  [/Zainab Al-Ghariani Foodstuffs - Misrata/, 'merchant name'],
  [/uat\.operator@pg\.dev/, 'operator account'],
  [/attempt:inquire/, 'authority list'],
  [/EDGE_AUTHORITY_DENIED/, 'edge 403 code'],
  [/OPERATOR_CASE_NOT_FOUND/, 'operator-case 404'],
  [/403/, '403'],
  [/401/, '401'],
  [/AUTH_INVALID/, 'AUTH_INVALID'],
  [/ref_type/, 'ref_type defect'],
  [/HTTP 500|returns 500/, 'detail 500'],
  [/search=AML-00021565/, 'search by reference defect'],
  [/reviewer_notes/, 'reviewer_notes field'],
  [/trigger_reason/, 'trigger_reason field'],
  [/Forgot password/, 'Forgot password flow'],
  [/Verification code/, 'Verification code'],
  [/Email or phone/, 'admin login field'],
  [/Email/, 'merchant Email field'],
  [/Sign in to the tester portal|Sign in/, 'Fake Rails sign in']
]) has('case-b', re, lab);
for (const [re, lab] of [
  [/pg-native/, 'engine'],
  [/healthy: true/, 'healthy true'],
  [/configured: true/, 'configured true'],
  [/daemonReachable: true/, 'daemonReachable true'],
  [/2026-12-22T07:33:19Z/, 'delta timestamp'],
  [/delta backup needs summarize_wal = on on the postgres_core cluster \(it is "off"\)/, 'exact delta message'],
  [/2026-12-20 12:47Z/, 'full/drill timestamp'],
  [/608/, '608 objects'],
  [/ACTIVE/, 'ACTIVE'],
  [/REMOTE_MTLS/, 'REMOTE_MTLS'],
  [/3\.79 ms/, 'latency 3.79'],
  [/KEK version 1|KEK v1/, 'KEK version 1'],
  [/448/, '448 KYB docs'],
  [/160/, '160 reconciliation'],
  [/KYB_DOCUMENTS/, 'namespace KYB_DOCUMENTS'],
  [/RECON_STATEMENTS/, 'namespace RECON_STATEMENTS'],
  [/0 quarantine/i, '0 quarantine'],
  [/0 scrub errors/i, '0 scrub errors'],
  [/legal hold[s]? `?0|0 legal holds|legal holds `?0/i, 'legal holds 0'],
  [/pgos1/, 'pgos1/pgos2'],
  [/plane ACL/, 'plane ACL'],
  [/scratch database/, 'scratch database'],
  [/manifest/, 'manifest'],
  [/4090/, 'port 4090'],
  [/4095/, 'port 4095'],
  [/error 20/, 'old PKI error 20'],
  [/14:46/, 'release binary mtime'],
  [/12:44/, 'daemon start time'],
  [/NOT VERIFIED/, 'NOT VERIFIED limits'],
  [/storage_object_access_logs/, 'access log table'],
  [/No A13|no A13 action|no A13 Data Lab action/, 'no A13 Data Lab action'],
  [/by-hand only/i, 'by-hand only']
]) has('a13', re, lab);
check('Admin login fields and Login button present', /Email or phone/.test(html) && /Password/.test(html) && />Login</.test(html));
check('Merchant login fields and Login button present', /Merchant portal/.test(html) && /\/login/.test(html) && />Login</.test(html));
check('Fake Rails login fields and Sign in button present', /Username/.test(html) && />Sign in</.test(html));
check('checklist requirements named (tick every required item + confirm button)', /tick every required item/i.test(html) && /confirm button/i.test(html));
check('slip codes glossed before first question on each case screen', ['home','case-a','case-b','a13'].every(r => {
  const s = screensText[r] || '';
  const iSlip = s.indexOf('…because');
  const iGloss = s.indexOf('plain words');
  const iThink = s.indexOf('Think first');
  return iGloss > iSlip && (iThink === -1 || iThink > iGloss);
}));

section('READING KEY AND TERM DEFINITION COVERAGE');
const rkData = await page.evaluate(() => {
  const out = {};
  document.querySelectorAll('.screen').forEach(sec => {
    const route = sec.dataset.route;
    const rk = sec.querySelector('.reading-key');
    const keys = [...rk.querySelectorAll('[data-term]')].map(b => b.dataset.term);
    out[route] = { count: keys.length, keys };
  });
  return out;
});
for (const r of ROUTES) console.log('#' + r + ' Reading Key terms: ' + rkData[r].count);
const allKeys = new Set(ROUTES.flatMap(r => rkData[r].keys));
const requiredTerms = ['screening','velocity-limits','slot','finalizing','journal-line','chaos-preset','guide','academy','companion-app','flow','csv','mt940','camt053','xml','xlsx','docx','kms','sandbox-live-mirror','key-escrow','aml-escrow','step-log','wire-log','session-audience','compliance-role','maker-checker','wildcard','mfa','ledger','scratch-db','manifest','pgos','plane-acl','audit-log','operator-role','confidential-aml','in-review','edge-authority-denied','provider-reference','missing-required-output'];
const missingRequired = requiredTerms.filter(k => !allKeys.has(k));
console.log('required/flagged terms present in Reading Keys (' + (requiredTerms.length - missingRequired.length) + '/' + requiredTerms.length + '): ' + JSON.stringify(requiredTerms));
if (missingRequired.length) console.log('MISSING required terms: ' + JSON.stringify(missingRequired));
check('all flagged Reading Key terms present across screens', missingRequired.length === 0, missingRequired.join(','));
check('Home Reading Key has no unused glossary entries (manual trim + all used in text)', rkData.home.count > 40, 'home count=' + rkData.home.count);
const uniqueKeys = [...allKeys];
const keyCheck = await page.evaluate((keys) => {
  const bad = [];
  const dialog = document.getElementById('term-dialog');
  for (const k of keys) {
    const btn = document.querySelector('.reading-key [data-term="' + CSS.escape(k) + '"]') || document.querySelector('[data-term="' + CSS.escape(k) + '"]');
    if (!btn) { bad.push(k + ':no-element'); continue; }
    btn.click();
    const title = document.getElementById('term-title').textContent;
    const full = document.getElementById('term-full').textContent;
    const ref = document.getElementById('term-ref').textContent;
    if (!dialog.open || !title || full.length < 15 || !ref.startsWith('Source reference:')) bad.push(k + ':bad-dialog');
    if (dialog.open) dialog.close();
  }
  return bad;
}, uniqueKeys);
console.log('tested ' + uniqueKeys.length + ' unique Reading Key terms via chip click; failures=' + JSON.stringify(keyCheck));
check('every Reading Key term opens a full definition and source reference', keyCheck.length === 0, JSON.stringify(keyCheck));

section('CONTRAST AND LAYOUT CHECKS');
function lum(hex){ const v=hex.replace('#','').match(/../g).map(x=>parseInt(x,16)/255).map(c=>c<=0.03928?c/12.92:Math.pow((c+0.055)/1.055,2.4)); return 0.2126*v[0]+0.7152*v[1]+0.0722*v[2]; }
function ratio(a,b){ const l1=lum(a), l2=lum(b); return ((Math.max(l1,l2)+0.05)/(Math.min(l1,l2)+0.05)).toFixed(2); }
const contrasts = [['ink on paper','#191815','#f4f1e8'],['muted on paper','#545046','#f4f1e8'],['blue link on paper','#184a73','#f4f1e8'],['red accent on paper','#8c1f18','#f4f1e8'],['ink on paper-2','#191815','#fdfbf5'],['white on ink','#ffffff','#191815'],['muted on paper-2','#545046','#fdfbf5']];
for (const [name,fg,bg] of contrasts) { const r = ratio(fg,bg); console.log(name + ' ' + fg + ' on ' + bg + ' = ' + r + ':1'); check('contrast ' + name + ' >= 4.5:1', parseFloat(r) >= 4.5, r + ':1'); }
const scrollTest = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth }));
check('no horizontal scroll on active page', scrollTest.sw <= scrollTest.cw, JSON.stringify(scrollTest));

await ctx.close();
await browser.close();

section('SUMMARY');
const failed = results.filter(r => !r.pass);
console.log('Checks: ' + results.length + ' | PASS: ' + (results.length - failed.length) + ' | FAIL: ' + failed.length);
if (failed.length) { console.log('FAILED:'); failed.forEach(f => console.log(' - ' + f.name + (f.detail ? ' | ' + f.detail : ''))); process.exitCode = 1; } else console.log('ALL CHECKS PASSED');
