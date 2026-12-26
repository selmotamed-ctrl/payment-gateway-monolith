#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
UAT_BASE_URL="${UAT_BASE_URL:-http://127.0.0.1:5299}"
python3 - "$UAT_BASE_URL" <<'PY'
import json, re, sys, time, urllib.request, urllib.error
from pathlib import Path
base=sys.argv[1].rstrip('/')
registry_path=Path('design/16-uat-redesign/1214/action-registry.md')
if not registry_path.is_file():
    print('FAIL: action-registry.md missing'); sys.exit(1)

def schema_prop_names(text):
    text=text.strip()
    if text=='{}':
        return set()
    m=re.search(r'properties\s*:\s*\{', text)
    if not m:
        return None
    i=m.end(); depth=1; in_str=False; esc=False
    while i < len(text):
        ch=text[i]
        if in_str:
            if esc: esc=False
            elif ch=='\\': esc=True
            elif ch=='"': in_str=False
        else:
            if ch=='"': in_str=True
            elif ch=='{': depth+=1
            elif ch=='}':
                depth-=1
                if depth==0: break
        i+=1
    inner=text[m.end():i]
    parts=[]; cur=''; depth=0; in_str=False; esc=False
    for ch in inner:
        if in_str:
            cur+=ch
            if esc: esc=False
            elif ch=='\\': esc=True
            elif ch=='"': in_str=False
            continue
        if ch=='"': in_str=True; cur+=ch; continue
        if ch in '{[': depth+=1; cur+=ch; continue
        if ch in '}]': depth-=1; cur+=ch; continue
        if ch==',' and depth==0:
            parts.append(cur); cur=''; continue
        cur+=ch
    if cur.strip(): parts.append(cur)
    keys=set()
    for part in parts:
        if ':' in part:
            key=part.split(':',1)[0].strip().strip('"')
            if key: keys.add(key)
    return keys

registry={}
for line in registry_path.read_text().splitlines():
    if not line.startswith('| `'):
        continue
    cols=[c.strip() for c in line.strip().strip('|').split('|')]
    if len(cols)!=11:
        print(f'FAIL: action-registry.md malformed row ({len(cols)} columns): {line[:120]}'); sys.exit(1)
    aid=cols[0].strip('`')
    confirm=None if cols[6]=='null' else cols[6].strip('`')
    try:
        default_params=json.loads(cols[8].strip('`'))
    except Exception as e:
        print(f'FAIL: action-registry.md bad defaultParams for {aid}: {e}'); sys.exit(1)
    registry[aid]={
        'label':cols[1], 'description':cols[2], 'scope':cols[3], 'plane':cols[4],
        'risk':cols[5], 'confirmPhrase':confirm, 'paramsSchemaProps':schema_prop_names(cols[7].strip('`')),
        'defaultParams':default_params, 'timeoutMs':int(cols[9]), 'stationId':cols[10].strip('`')
    }
if len(registry)!=52:
    print(f'FAIL: action-registry.md has {len(registry)} rows, expected 52'); sys.exit(1)
def call(path, method='GET', body=None, timeout=60):
    data=None if body is None else json.dumps(body).encode()
    req=urllib.request.Request(base+path, data=data, method=method, headers={'content-type':'application/json'})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()
    except Exception as e:
        return 0, str(e)

status, body = call('/api/test-bench/actions')
if status != 200:
    print(f'FAIL: GET /api/test-bench/actions returned {status} {body[:200]}')
    print('CURRENT BASELINE: Test Bench API is not implemented; no mutations were attempted.')
    sys.exit(1)
try:
    actions = json.loads(body).get('actions', [])
except Exception as e:
    print('FAIL: invalid actions JSON', e); sys.exit(1)
by_id={a.get('id'):a for a in actions}
if len(actions)!=52 or len(by_id)!=52:
    print(f'FAIL: GET /api/test-bench/actions must return exactly 52 unique descriptors, got {len(actions)} rows / {len(by_id)} unique ids'); sys.exit(1)
legacy = [
 'cli-dev-users','cli-db-seed','cli-seed-sandbox-providers','cli-seed-case-showcase','cli-seed-synthetic-compact',
 'cli-verify-transcripts','cli-verify-route-inventory','cli-verify-golden','cli-verify-codegen','cli-verify-companion',
 'cli-live-shadow-smoke','cli-evolution-e2e','cli-pgctl-sandbox-sync','sbx-seed-demo','sbx-seed-history',
 'sbx-reset-merchant','sbx-reset-global','fr-reset-accounts','fr-chaos-preset','fr-generate-statement','fr-settle-clearing',
 'pg-reset-onboarding','pg-reset-links-pos','pg-reset-webhooks-notifs','pg-reset-jobs-inquiries','pg-reset-academy-progress',
 'pg-reset-full-sandbox-db']
fixtures = [
 'fx-auth-user','fx-staff-access','fx-settings','fx-onboarding','fx-workspace','fx-provider-sandbox',
 'fx-checkout-link','fx-silent-bank','fx-refund-payment','fx-dispute-payment','fx-dispute-resolve-lost',
 'fx-reconcile','fx-ledger-entry','fx-pricing','fx-cashout','fx-governance','fx-aml','fx-report','fx-sandbox',
 'fx-evolution','fx-backup-status','fx-vault','fx-monitor','fx-monitor-resolve','fx-academy']
for group, name in ((legacy,'legacy'),(fixtures,'fixture')):
    missing=[x for x in group if x not in by_id]
    if missing:
        print(f'FAIL: missing {name} actions:', missing); sys.exit(1)
allowed_planes={'LIVE','SANDBOX','BOTH','FAKE_RAILS'}
if set(by_id)!=set(registry):
    print(f'FAIL: /api/test-bench/actions id set differs from action-registry.md; missing={sorted(set(registry)-set(by_id))} extra={sorted(set(by_id)-set(registry))}'); sys.exit(1)
for aid in legacy+fixtures:
    a=by_id[aid]
    exp=registry[aid]
    for key in ('label','description','scope','plane','risk','confirmPhrase','paramsSchema','defaultParams','timeoutMs','stationId','fixture'):
        if key not in a:
            print(f'FAIL: action {aid} missing descriptor field {key}'); sys.exit(1)
    if a.get('plane') not in allowed_planes:
        print(f'FAIL: action {aid} invalid plane {a.get("plane")!r}'); sys.exit(1)
    for key in ('label','description','scope','plane','risk','confirmPhrase','stationId'):
        if a.get(key) != exp[key]:
            print(f'FAIL: action {aid} descriptor {key} mismatch: got {a.get(key)!r}, registry {exp[key]!r}'); sys.exit(1)
    if not isinstance(a.get('label'),str) or len(a.get('label').strip())<3 or not isinstance(a.get('description'),str) or len(a.get('description').strip())<10:
        print(f'FAIL: action {aid} has empty label/description'); sys.exit(1)
    if a.get('stationId') not in ['S-%02d-%s'%(i,s) for i,s in [(1,'TRUST'),(2,'SIGN-IN'),(3,'ACCESS'),(4,'SETTINGS'),(5,'ONBOARD'),(6,'WORKSPACE'),(7,'PROVIDER'),(8,'LINK-CHECKOUT'),(9,'UNKNOWN'),(10,'REFUND-DISPUTE'),(11,'RECONCILE'),(12,'LEDGER'),(13,'PRICING'),(14,'CASHOUT'),(15,'GOVERNANCE'),(16,'AML'),(17,'REPORTS'),(18,'SANDBOX'),(19,'TESTBENCH'),(20,'EVOLUTION'),(21,'BACKUP'),(22,'VAULT'),(23,'MONITOR'),(24,'GUIDE-ACADEMY'),(25,'SIGNOFF')]]:
        print(f'FAIL: action {aid} invalid stationId {a.get("stationId")!r}'); sys.exit(1)
    if a.get('risk')=='DESTRUCTIVE' and not a.get('confirmPhrase'):
        print(f'FAIL: destructive action {aid} has no confirmPhrase'); sys.exit(1)
    if a.get('fixture') is not (aid in fixtures):
        print(f'FAIL: action {aid} fixture flag {a.get("fixture")!r} does not match registry group'); sys.exit(1)
    if a.get('timeoutMs') != exp['timeoutMs']:
        print(f'FAIL: action {aid} timeoutMs mismatch: got {a.get("timeoutMs")!r}, registry {exp["timeoutMs"]}'); sys.exit(1)
    if a.get('defaultParams') != exp['defaultParams']:
        print(f'FAIL: action {aid} defaultParams mismatch: got {a.get("defaultParams")!r}, registry {exp["defaultParams"]!r}'); sys.exit(1)
    ps=a.get('paramsSchema')
    if not isinstance(ps,dict) or ps.get('type')!='object' or ps.get('additionalProperties') is not False:
        print(f'FAIL: action {aid} paramsSchema must be strict object with additionalProperties:false, got {ps!r}'); sys.exit(1)
    props=ps.get('properties')
    got_props = sorted(props.keys()) if isinstance(props, dict) else props
    if not isinstance(props,dict) or set(props.keys()) != exp['paramsSchemaProps']:
        print(f'FAIL: action {aid} paramsSchema property names mismatch: got {got_props!r}, registry {sorted(exp["paramsSchemaProps"])}'); sys.exit(1)

# Secret params must be refused on preview and run before any mutation, for all 52 actions.
secret_keys=['databaseUrl','bearerToken','fakeRailsToken','controlToken','seederToken','allowLivePlane','token','password','secret']
for aid in legacy+fixtures:
    for mode in ('preview','run'):
        for secret_key in secret_keys:
            st, txt = call(f'/api/test-bench/actions/{aid}/{mode}', 'POST', {'params': {secret_key:'postgresql://forbidden'}})
            if st == 200 and '"ok":true' in txt.replace(' ',''):
                print(f'FAIL: secret param {secret_key} accepted for {mode} {aid}: {txt[:200]}'); sys.exit(1)
            if st not in (400, 422):
                print(f'FAIL: secret param {secret_key} {mode} {aid} returned {st} {txt[:200]}'); sys.exit(1)
            try:
                if json.loads(txt).get('code') != 'SECRET_PARAM_FORBIDDEN':
                    print(f'FAIL: secret param {secret_key} {mode} {aid} wrong code: {txt[:200]}'); sys.exit(1)
            except Exception:
                print(f'FAIL: secret param {secret_key} {mode} {aid} non-JSON: {txt[:200]}'); sys.exit(1)

# Every action must preview safely with its own default params (no mutation).
for aid in legacy+fixtures:
    a=by_id[aid]
    st, txt = call(f'/api/test-bench/actions/{aid}/preview', 'POST', {'params': a.get('defaultParams') or {}})
    if st != 200:
        print(f'FAIL: preview {aid} returned {st} {txt[:300]}'); sys.exit(1)
    try:
        j=json.loads(txt)
        if not j.get('actionId') or not j.get('summary') or not (j.get('plan') or j.get('steps') or j.get('sql') or j.get('http')):
            print(f'FAIL: preview {aid} missing actionId/summary/real plan'); sys.exit(1)
    except Exception:
        print(f'FAIL: preview {aid} invalid JSON'); sys.exit(1)

def run_action(aid, body):
    a=by_id[aid]
    st, txt = call(f'/api/test-bench/actions/{aid}/run','POST',body, timeout=120)
    try: j=json.loads(txt)
    except Exception: j={}
    if st == 202 and j.get('ok') and j.get('jobId'):
        deadline=time.time()+max(120, int(a.get('timeoutMs') or 120000)/1000)
        while time.time()<deadline:
            time.sleep(1)
            jst, jtxt = call(f'/api/test-bench/jobs/{j["jobId"]}')
            try: jj=json.loads(jtxt)
            except Exception: jj={}
            if jj.get('status') in ('COMPLETED','FAILED'):
                res=jj.get('result') or {}
                if jj.get('status')=='COMPLETED' and res.get('ok') is True:
                    j={'ok':True,'summary':res.get('summary')}
                else:
                    j={'ok':False,'summary':(res.get('summary') or jj.get('error') or 'job failed')}
                break
            if jst!=200: break
        else:
            j={'ok':False,'summary':'job timeout'}
        st=200
    if st not in (200,202) or not j.get('ok'):
        print(f'FAIL: live action {aid} returned {st} {txt[:500]}'); sys.exit(1)
    return j

# Seed test accounts/base data first so the bound Sandbox fixture merchant/user exists.
pre_done=[]
for aid in ('cli-dev-users','cli-db-seed'):
    a=by_id[aid]
    body={'params': a.get('defaultParams') or {}}
    if a.get('confirmPhrase'): body['confirmPhrase']=a['confirmPhrase']
    run_action(aid, body)
    pre_done.append(aid)

# Deterministic prerequisite fixture data for the live legacy actions that need a link/clearing rows.
for aid in ('fx-silent-bank','fx-reconcile'):
    a=by_id[aid]
    run_action(aid, {'params': a.get('defaultParams') or {}})

# Live-run every legacy action with registry default params and confirm phrase; destructive resets last.
protected = ('pg-reset-full-sandbox-db','sbx-reset-global','sbx-reset-merchant','pg-reset-onboarding','pg-reset-links-pos','pg-reset-webhooks-notifs','pg-reset-jobs-inquiries','pg-reset-academy-progress')
order = [x for x in legacy if x not in protected] + ['pg-reset-onboarding','pg-reset-links-pos','pg-reset-webhooks-notifs','pg-reset-jobs-inquiries','pg-reset-academy-progress','sbx-reset-merchant','sbx-reset-global','pg-reset-full-sandbox-db']
results=list(pre_done)
for aid in order:
    if aid in pre_done:
        continue
    a=by_id[aid]
    body={'params': a.get('defaultParams') or {}}
    if a.get('confirmPhrase'): body['confirmPhrase']=a['confirmPhrase']
    run_action(aid, body)
    results.append(aid)

# Live-run every fixture action with default params (idempotent test fixtures), allowing the intentionally
# unresolved fx-dispute-resolve-lost default to return a real DISPUTE_NOT_FOUND error, not a fake success.
fixture_failures=[]
for aid in fixtures:
    a=by_id[aid]
    body={'params': a.get('defaultParams') or {}}
    if a.get('confirmPhrase'): body['confirmPhrase']=a['confirmPhrase']
    st, txt = call(f'/api/test-bench/actions/{aid}/run','POST',body, timeout=120)
    try: j=json.loads(txt)
    except Exception: j={}
    if st == 202 and j.get('ok') and j.get('jobId'):
        deadline=time.time()+max(120, int(a.get('timeoutMs') or 120000)/1000)
        while time.time()<deadline:
            time.sleep(1)
            jst, jtxt = call(f'/api/test-bench/jobs/{j["jobId"]}')
            try: jj=json.loads(jtxt)
            except Exception: jj={}
            if jj.get('status') in ('COMPLETED','FAILED'):
                res=jj.get('result') or {}
                j=res if jj.get('status')=='COMPLETED' else {'ok':False,'code':(res.get('code') or jj.get('error') or 'JOB_FAILED'),'summary':(res.get('summary') or jj.get('error') or 'job failed')}
                break
            if jst!=200: break
        else:
            j={'ok':False,'code':'JOB_TIMEOUT','summary':'job timeout'}
        st=200
    if st == 200 and j.get('ok') is True:
        continue
    if aid == 'fx-dispute-resolve-lost' and j.get('code') in ('DISPUTE_NOT_FOUND','404'):
        continue
    fixture_failures.append((aid, st, j.get('code'), (j.get('summary') or txt)[:160]))
if fixture_failures:
    print('FAIL: live fixture actions failed:', fixture_failures); sys.exit(1)
# Restore a clean Sandbox fixture state via the fixture action (not a legacy destructive reset).
a=by_id['fx-silent-bank']
run_action('fx-silent-bank', {'params': a.get('defaultParams') or {}})

st, txt = call('/api/test-bench/logs?limit=200')
if st != 200:
    print('FAIL: logs endpoint returned', st); sys.exit(1)
try: logs=json.loads(txt).get('logs',[])
except Exception: logs=[]
run_ids={l.get('actionId') for l in logs if l.get('mode')=='run' and l.get('ok') in (1,True)}
missing_logs=[x for x in order if x not in run_ids]
if missing_logs:
    print('FAIL: successful run logs missing for', missing_logs[:10]); sys.exit(1)
secret_patterns=[r'postgresql://', r'frs_[A-Za-z0-9]', r'frk_[A-Za-z0-9]', r'FAKE_RAILS_CONTROL_TOKEN\s*=', r'BEGIN [A-Z ]*PRIVATE KEY', r'oneTimeSecrets\s*[:=]', r'testApiKey\s*[:=]']
for l in logs:
    blob=json.dumps(l)
    if any(re.search(pat, blob) for pat in secret_patterns):
        print(f'FAIL: secret leaked into test bench logs row action={l.get("actionId")} mode={l.get("mode")}'); sys.exit(1)
if not any(l.get('actionId')=='cli-verify-route-inventory' and l.get('mode')=='run' and l.get('ok') in (1,True) and '679' in (l.get('outputText') or '') for l in logs):
    print('FAIL: cli-verify-route-inventory did not report the real 679 route count'); sys.exit(1)
print(f'PASS: 27/27 legacy + {len(fixtures)} fixture actions present with planes/defaultParams/stationId; {len(results)}/27 live legacy runs + 25 fixture actions executed live (fx-dispute-resolve-lost expected DISPUTE_NOT_FOUND without a dispute); all secret keys refused; previews non-mutating with real plans; logs complete and secret-free')
PY
echo "GATE 3 PASS"
