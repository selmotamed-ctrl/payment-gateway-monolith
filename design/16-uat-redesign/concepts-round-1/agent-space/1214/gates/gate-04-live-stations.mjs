#!/usr/bin/env node
// Live browser gate for System Atlas. Uses real Chromium against the test-server UAT UI.
import { chromium } from '/home/salem/payment-gateway-monolith/tests/node_modules/playwright/index.mjs';
import fs from 'node:fs';
import path from 'node:path';

const [baseArg, chrome, evidenceDir, ...args] = process.argv.slice(2);
const base = (baseArg || 'http://127.0.0.1:5299').replace(/\/$/, '');
const stationIds = [
  'S-01-TRUST','S-02-SIGN-IN','S-03-ACCESS','S-04-SETTINGS','S-05-ONBOARD','S-06-WORKSPACE',
  'S-07-PROVIDER','S-08-LINK-CHECKOUT','S-09-UNKNOWN','S-10-REFUND-DISPUTE','S-11-RECONCILE',
  'S-12-LEDGER','S-13-PRICING','S-14-CASHOUT','S-15-GOVERNANCE','S-16-AML','S-17-REPORTS',
  'S-18-SANDBOX','S-19-TESTBENCH','S-20-EVOLUTION','S-21-BACKUP','S-22-VAULT','S-23-MONITOR',
  'S-24-GUIDE-ACADEMY','S-25-SIGNOFF'
];
const proofOf = {
  'S-01-TRUST':'P-01-TRUST','S-02-SIGN-IN':'P-02-SIGN-IN','S-03-ACCESS':'P-03-ACCESS',
  'S-04-SETTINGS':'P-04-SETTINGS','S-05-ONBOARD':'P-05-ONBOARD','S-06-WORKSPACE':'P-06-WORKSPACE',
  'S-07-PROVIDER':'P-07-PROVIDER','S-08-LINK-CHECKOUT':'P-08-CHECKOUT','S-09-UNKNOWN':'P-09-1',
  'S-10-REFUND-DISPUTE':'P-10-REFUND','S-11-RECONCILE':'P-11-RECONCILE','S-12-LEDGER':'P-12-LEDGER',
  'S-13-PRICING':'P-13-PRICING','S-14-CASHOUT':'P-14-CASHOUT','S-15-GOVERNANCE':'P-15-GOVERNANCE',
  'S-16-AML':'P-16-AML','S-17-REPORTS':'P-17-REPORTS','S-18-SANDBOX':'P-18-SANDBOX',
  'S-19-TESTBENCH':'P-19-TESTBENCH','S-20-EVOLUTION':'P-20-EVOLUTION','S-21-BACKUP':'P-21-BACKUP',
  'S-22-VAULT':'P-22-VAULT','S-23-MONITOR':'P-23-MONITOR','S-24-GUIDE-ACADEMY':'P-24-ACADEMY',
  'S-25-SIGNOFF':'P-25-SIGNOFF'
};
const fixtureStations = new Set([
  'S-02-SIGN-IN','S-03-ACCESS','S-04-SETTINGS','S-05-ONBOARD','S-06-WORKSPACE','S-07-PROVIDER',
  'S-08-LINK-CHECKOUT','S-09-UNKNOWN','S-10-REFUND-DISPUTE','S-11-RECONCILE','S-12-LEDGER',
  'S-13-PRICING','S-14-CASHOUT','S-15-GOVERNANCE','S-16-AML','S-17-REPORTS','S-18-SANDBOX',
  'S-20-EVOLUTION','S-21-BACKUP','S-22-VAULT','S-23-MONITOR','S-24-GUIDE-ACADEMY'
]);
const routeOf = (id) => {
  if (['S-01-TRUST','S-02-SIGN-IN','S-03-ACCESS','S-04-SETTINGS','S-05-ONBOARD','S-06-WORKSPACE'].includes(id)) return 'route-1-foundations';
  if (['S-07-PROVIDER','S-08-LINK-CHECKOUT','S-09-UNKNOWN','S-10-REFUND-DISPUTE','S-11-RECONCILE'].includes(id)) return 'route-2-payments';
  if (['S-12-LEDGER','S-13-PRICING','S-14-CASHOUT','S-15-GOVERNANCE','S-16-AML','S-17-REPORTS'].includes(id)) return 'route-3-money-rules';
  if (['S-18-SANDBOX','S-19-TESTBENCH','S-20-EVOLUTION'].includes(id)) return 'route-4-sandbox-evolution';
  if (['S-21-BACKUP','S-22-VAULT','S-23-MONITOR'].includes(id)) return 'route-5-operations';
  return 'route-6-learn-signoff';
};
function registryActions() {
  const text = fs.readFileSync('/home/salem/payment-gateway-monolith/design/16-uat-redesign/1214/action-registry.md', 'utf8');
  const rows = [];
  for (const line of text.split('\n')) {
    if (!line.startsWith('| `')) continue;
    const cols = line.split('|').slice(1, -1).map(c => c.trim());
    if (cols.length !== 11) continue;
    rows.push({ id: cols[0].replace(/`/g, ''), label: cols[1], stationId: cols[10].replace(/`/g, '') });
  }
  return rows;
}
function registryActionIds() {
  return registryActions().map(r => r.id);
}
const onlyStation = (() => { const i = args.indexOf('--station'); return i >= 0 ? args[i+1] : null; })();
const onlyRoute = (() => { const i = args.indexOf('--route'); return i >= 0 ? args[i+1] : null; })();
let targets = stationIds;
if (onlyStation) targets = [onlyStation];
else if (onlyRoute) targets = stationIds.filter(id => routeOf(id) === onlyRoute);
if (targets.length === 0) { console.error('GATE 4 FAIL: no station matches filter'); process.exit(1); }

const browser = await chromium.launch({ executablePath: chrome, headless: true, args: ['--no-sandbox'] });
const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
const page = await context.newPage();
const errors = [];
page.on('pageerror', e => errors.push(String(e)));
page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
let failed = false;
const fail = (msg) => { console.log(`GATE 4 FAIL: ${msg}`); failed = true; };
const fetchJson = async (pathname, init) => {
  return await page.evaluate(async ({ pathname, init }) => {
    const r = await fetch(pathname, init);
    let body = null;
    try { body = await r.json(); } catch {}
    return { status: r.status, body };
  }, { pathname, init: init || {} });
};
try {
  for (const id of targets) {
    const url = `${base}/s/${id}`;
    const resp = await page.goto(url, { waitUntil: 'networkidle', timeout: 20000 });
    if (!resp || resp.status() >= 400) { fail(`${id}: HTTP ${resp ? resp.status() : 'no response'}`); continue; }
    const root = page.locator(`[data-station-id="${id}"]`);
    if (await root.count() === 0) { fail(`${id}: station root [data-station-id] not found at ${url}`); continue; }
    if (await root.getAttribute('data-route-id') !== routeOf(id)) fail(`${id}: wrong data-route-id`);
    const text = await root.innerText();
    if (text.length < 1200) fail(`${id}: station text too small (${text.length} chars), not the full copy`);
    for (const section of ['What this is','Why it matters','Do this','What should happen','How you know it passed','If it did not pass']) {
      if (!text.includes(section)) fail(`${id}: missing station section "${section}"`);
    }
    if (text.includes('{{') || text.includes('}}')) fail(`${id}: unresolved token in rendered station`);
    if (await page.locator('[data-manual-verdict]').count() > 0) fail(`${id}: manual verdict control present`);
    if (await page.locator('input[type="checkbox"]').count() > 0) fail(`${id}: checkbox control present on station`);
    const fold = page.locator('details[data-engineers-fold]');
    if (await fold.count() !== 1) fail(`${id}: missing engineers fold`);
    else {
      if (await fold.first().getAttribute('open') !== null) fail(`${id}: engineers fold must be closed by default`);
      const ftext = await fold.first().innerText();
      for (const f of ['Endpoint','Request and response','State change','Code path','Logs']) {
        if (!ftext.includes(f)) fail(`${id}: fold missing field "${f}"`);
      }
      if (await page.locator('[data-engineers-fold] [data-fold-field]').count() < 5) fail(`${id}: fold fields need data-fold-field`);
    }
    if (fixtureStations.has(id)) {
      const prepare = page.locator('[data-atlas-action="prepare"]');
      if (await prepare.count() !== 1) fail(`${id}: fixture station missing [data-atlas-action="prepare"]`);
      else if (!(await prepare.isEnabled())) fail(`${id}: Prepare control is disabled`);
    }
    const result = page.locator('[data-proof-state]');
    if (await result.count() !== 1) fail(`${id}: missing proof result box`);
    else {
      if (await result.first().getAttribute('data-proof-id') !== proofOf[id]) fail(`${id}: result box data-proof-id is not ${proofOf[id]}`);
      const state = await result.first().getAttribute('data-proof-state');
      if (!['not_checked','ready','checking','passed','failed','blocked'].includes(state || '')) fail(`${id}: invalid proof state ${state}`);
      if (state !== 'passed') fail(`${id}: proof state is ${state}, expected passed with evidence (walk the station before this gate)`);
      else if (await page.locator('[data-proof-evidence]').count() === 0) fail(`${id}: passed proof lacks evidence block`);
      else if ((await page.locator('[data-proof-evidence]').first().innerText()).trim().length < 10) fail(`${id}: passed proof evidence empty`);
    }
    // direct link reload must stay on the same station
    await page.reload({ waitUntil: 'networkidle' });
    if (await page.locator(`[data-station-id="${id}"]`).count() === 0) fail(`${id}: reload lost station`);
    await page.screenshot({ path: path.join(evidenceDir, `${id}.png`), fullPage: true });
    if (id === 'S-09-UNKNOWN') {
      const verdictProbe = await fetchJson('/api/runs/run-test-server/stations/S-09-UNKNOWN/verdict', {
        method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ verdict: 'PASSED' })
      });
      if (verdictProbe.status !== 410) fail(`S-09-UNKNOWN: manual verdict endpoint answered ${verdictProbe.status}, expected 410`);
      const prepare = page.locator('[data-atlas-action="prepare"]');
      if (await prepare.count() !== 1) fail('S-09-UNKNOWN: Prepare control missing');
      else if (!(await prepare.isEnabled())) fail('S-09-UNKNOWN: Prepare control is disabled');
      else {
        await prepare.click();
        try {
          await page.waitForFunction(() => {
            const box = document.querySelector('[data-proof-state]');
            return box && ['ready','blocked','not_checked','failed'].includes(box.getAttribute('data-proof-state'));
          }, null, { timeout: 25000 });
        } catch {
          fail('S-09-UNKNOWN: Prepare did not settle to a non-passed proof state');
        }
        const st = await page.locator('[data-proof-state]').first().getAttribute('data-proof-state');
        if (st === 'passed') fail('S-09-UNKNOWN: proof passed before any payment action');
        else if (st === 'checking') fail('S-09-UNKNOWN: proof still checking after Prepare');
      }
      await page.locator('details[data-engineers-fold] summary').click();
      if (await page.locator('details[data-engineers-fold]').getAttribute('open') === null) fail('S-09-UNKNOWN: engineers fold does not open');
    }
    // Every station must not overflow at 360 px.
    await page.setViewportSize({ width: 360, height: 800 });
    await page.reload({ waitUntil: 'networkidle' });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1);
    if (overflow) fail(`${id}: horizontal overflow at 360px`);
    await page.screenshot({ path: path.join(evidenceDir, `${id}-360.png`), fullPage: true });
    await page.setViewportSize({ width: 1440, height: 1000 });
  }
  {
    for (const u of [`${base}/`, `${base}/coverage`, `${base}/settings`, `${base}/test-bench`]) {
      const r = await page.goto(u, { waitUntil: 'networkidle', timeout: 20000 });
      if (!r || r.status() >= 400) fail(`${u} -> ${r ? r.status() : 'none'}`);
    }
    const rows = await page.goto(`${base}/coverage`, { waitUntil: 'networkidle' }).then(() => page.locator('[data-capability-id]').count());
    if (rows !== 47) fail(`coverage matrix has ${rows} rows, expected 47`);
    const statuses = await page.locator('[data-capability-id]').evaluateAll(els => els.map(e => e.getAttribute('data-coverage-status')));
    if (statuses.some(s => !['covered','missing','blocked-external'].includes(s || ''))) fail('coverage matrix has blank/invalid statuses');
    await page.goto(`${base}/test-bench`, { waitUntil: 'networkidle' });
    const benchRows = await page.locator('[data-test-bench] tbody tr[data-action-id]').evaluateAll(els => els.map(e => ({
      id: e.getAttribute('data-action-id'),
      preview: e.querySelectorAll('[data-test-bench-action="preview"]').length,
      run: e.querySelectorAll('[data-test-bench-action="run"]').length,
      text: e.innerText
    })));
    const benchIds = benchRows.map(r => r.id);
    const regRows = registryActions();
    const wantedIds = regRows.map(r => r.id);
    if (benchIds.length !== 52) fail(`Test Bench has ${benchIds.length} action rows, expected 52`);
    const missingIds = wantedIds.filter(id => !benchIds.includes(id));
    if (missingIds.length) fail(`Test Bench missing action rows: ${missingIds.slice(0,10).join(', ')}`);
    for (const ra of regRows) {
      const row = benchRows.find(r => r.id === ra.id);
      if (!row) continue;
      if (!row.text.includes(ra.label)) fail(`Test Bench row ${ra.id} does not render registry label ${JSON.stringify(ra.label)}`);
      if (row.preview !== 1) fail(`Test Bench row ${ra.id} has ${row.preview} Preview controls, expected 1`);
      if (row.run !== 1) fail(`Test Bench row ${ra.id} has ${row.run} Run controls, expected 1`);
    }
    if (await page.locator('[data-test-bench-action="preview"]').count() < 52) fail('Test Bench rows lack Preview control');
    if (await page.locator('[data-test-bench-action="run"]').count() < 52) fail('Test Bench rows lack Run control');
    await page.goto(`${base}/settings`, { waitUntil: 'networkidle' });
    for (const p of ['admin-maker','admin-checker','admin-security','merchant','fake_rails']) {
      if (await page.locator(`[data-handoff-portal="${p}"]`).count() !== 1) fail(`settings missing handoff button data-handoff-portal="${p}"`);
    }
    if (await page.locator('[data-action="test-connections"]').count() !== 1) fail('settings missing Test connections button');
    if (await page.locator('[data-reset-progress]').count() !== 1) fail('settings missing reset-progress button');
    // AR/RTL chrome smoke on a station direct link.
    await page.goto(`${base}/s/S-01-TRUST?lang=ar`, { waitUntil: 'networkidle' });
    const rtl = await page.evaluate(() => ({ dir: document.documentElement.getAttribute('dir'), lang: document.documentElement.getAttribute('lang'), text: document.body.innerText }));
    if (rtl.dir !== 'rtl') fail('?lang=ar did not set html dir=rtl');
    if (!/[\u0600-\u06FF]/.test(rtl.text)) fail('?lang=ar did not render Arabic chrome');
    if (await page.locator('[data-station-id="S-01-TRUST"]').count() !== 1) fail('?lang=ar station direct link did not render');
    if (targets.length === stationIds.length) {
      // Reset-progress must clear only this run's stored proofs and never test-server data.
      await page.goto(`${base}/settings`, { waitUntil: 'networkidle' });
      const reset = await fetchJson('/api/runs/run-test-server/reset-progress', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({}) });
      if (reset.status !== 200 || !reset.body || reset.body.ok !== true) fail(`reset-progress failed: HTTP ${reset.status} ${JSON.stringify(reset.body)}`);
      const cov = await fetchJson('/api/runs/run-test-server/coverage');
      if (cov.status !== 200 || !cov.body || !cov.body.totals || cov.body.totals.covered !== 0) fail(`reset-progress did not clear covered proofs: ${JSON.stringify(cov.body && cov.body.totals)}`);
    }
  }
  if (errors.length) fail(`browser console/page errors: ${errors.slice(0,5).join(' | ')}`);
  if (failed) process.exit(1);
  console.log(`PASS: ${targets.length} station(s) rendered and checked live in Chromium at ${base}; screenshots in ${evidenceDir}`);
  await browser.close();
  process.exit(0);
} catch (e) {
  console.log(`GATE 4 FAIL: ${e instanceof Error ? e.message : String(e)}`);
  try { await browser.close(); } catch {}
  process.exit(1);
}
