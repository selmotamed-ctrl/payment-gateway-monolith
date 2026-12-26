#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
echo "== G5 cold-reader evidence =="
python3 - <<'PY'
import json, struct, sys
from datetime import datetime
from pathlib import Path
manifest=Path('design/16-uat-redesign/1214/reviews/cold-reader/manifest.json')
if not manifest.is_file():
    print('FAIL: design/16-uat-redesign/1214/reviews/cold-reader/manifest.json missing; no independent cold-reader evidence exists')
    sys.exit(1)
try:
    data=json.loads(manifest.read_text())
except Exception as e:
    print(f'FAIL: invalid manifest JSON: {e}'); sys.exit(1)
if not isinstance(data, dict): print('FAIL: manifest must be a JSON object with authorId/implementerId/stations'); sys.exit(1)
if data.get('authorId') != 'deepseek-v4.1-flash-1214': print(f'FAIL: manifest authorId must be deepseek-v4.1-flash-1214, got {data.get("authorId")!r}'); sys.exit(1)
if not isinstance(data.get('implementerId'), str) or len(data.get('implementerId').strip()) < 3: print('FAIL: manifest missing implementerId'); sys.exit(1)
if data.get('implementerId') == data.get('authorId'): print('FAIL: implementerId must differ from authorId'); sys.exit(1)
rows=data.get('stations')
if not isinstance(rows, list): print('FAIL: manifest has no stations list'); sys.exit(1)
required=['S-01-TRUST','S-02-SIGN-IN','S-03-ACCESS','S-04-SETTINGS','S-05-ONBOARD','S-06-WORKSPACE','S-07-PROVIDER','S-08-LINK-CHECKOUT','S-09-UNKNOWN','S-10-REFUND-DISPUTE','S-11-RECONCILE','S-12-LEDGER','S-13-PRICING','S-14-CASHOUT','S-15-GOVERNANCE','S-16-AML','S-17-REPORTS','S-18-SANDBOX','S-19-TESTBENCH','S-20-EVOLUTION','S-21-BACKUP','S-22-VAULT','S-23-MONITOR','S-24-GUIDE-ACADEMY','S-25-SIGNOFF']
by={r.get('stationId'):r for r in rows if isinstance(r,dict)}
if len(rows)!=25: print(f'FAIL: manifest has {len(rows)} rows, expected 25'); sys.exit(1)
missing=[s for s in required if s not in by]
if missing: print('FAIL: no cold-reader record for stations:', missing); sys.exit(1)
seen=set()
authors=set()
implementers=set()
for s in required:
    r=by[s]
    if r.get('verdict') != 'PASS': print(f'FAIL: {s} verdict is {r.get("verdict")!r}, not PASS'); sys.exit(1)
    rid=r.get('readerId'); aid=r.get('authorId'); iid=r.get('implementerId')
    if not rid or not aid or not iid:
        print(f'FAIL: {s} missing readerId/authorId/implementerId'); sys.exit(1)
    if aid != data.get('authorId'):
        print(f'FAIL: {s} authorId {aid!r} must equal manifest authorId {data.get("authorId")!r}'); sys.exit(1)
    if iid != data.get('implementerId'):
        print(f'FAIL: {s} implementerId {iid!r} must equal manifest implementerId {data.get("implementerId")!r}'); sys.exit(1)
    if rid == aid or rid == iid:
        print(f'FAIL: {s} reader is the author or implementer (author separation violated)'); sys.exit(1)
    if rid in seen: print(f'FAIL: reader reused across stations (must be fresh per read): {s}'); sys.exit(1)
    seen.add(rid); authors.add(aid); implementers.add(iid)
    answers=r.get('answers')
    prefix='design/16-uat-redesign/1214/reviews/cold-reader/'
    if not answers or not str(answers).startswith(prefix) or s not in str(answers) or not Path(answers).is_file():
        print(f'FAIL: {s} answers file missing or outside cold-reader evidence directory with station id in name: {answers!r}'); sys.exit(1)
    ans=Path(answers).read_text()
    if len(ans.strip()) < 500: print(f'FAIL: {s} cold-reader answers are too short to be real answers'); sys.exit(1)
    att=r.get('readerAttestation')
    if not isinstance(att,str) or not att.startswith(prefix) or s not in att or not Path(att).is_file(): print(f'FAIL: {s} missing readerAttestation file under cold-reader directory with station id in name: {att!r}'); sys.exit(1)
    att_text=Path(att).read_text(errors='replace')
    if len(att_text.strip()) < 200 or s not in att_text or str(rid) not in att_text:
        print(f'FAIL: {s} readerAttestation is too short or does not bind readerId/stationId: {att}'); sys.exit(1)
    for q in ['What this step is for','What it will do','What should happen','How you will know you passed']:
        low=ans.lower(); ql=q.lower(); idx=low.find(ql)
        if idx < 0: print(f'FAIL: {s} cold-reader answers missing section "{q}"'); sys.exit(1)
        tail=ans[idx+len(q):]
        nxt=min([tail.lower().find(x.lower()) for x in ['What this step is for','What it will do','What should happen','How you will know you passed'] if tail.lower().find(x.lower()) >= 0] + [len(tail)])
        if len(tail[:nxt].strip(' :\n\r\t-')) < 30:
            print(f'FAIL: {s} cold-reader answer for "{q}" is empty/too short'); sys.exit(1)
    if 'parity' in ans.lower(): print(f'FAIL: {s} cold-reader mentions parity'); sys.exit(1)
    for bad in ['not verified','i guess','unclear','i do not know','i don\'t know','not sure']:
        if bad in ans.lower(): print(f'FAIL: {s} cold-reader answer contains uncertainty: {bad}'); sys.exit(1)
    shots=r.get('screenshots') or []
    if not isinstance(shots,list) or len(shots)<2:
        print(f'FAIL: {s} needs at least two screenshots (desktop+mobile or EN/AR)'); sys.exit(1)
    for shot in shots:
        sp=Path(shot)
        if not str(shot).startswith(prefix) or s not in str(shot):
            print(f'FAIL: {s} screenshot path must be under cold-reader directory with station id in name: {shot!r}'); sys.exit(1)
        if not sp.is_file(): print(f'FAIL: {s} screenshot missing: {shot}'); sys.exit(1)
        raw=sp.read_bytes()
        if len(raw) < 4096 or raw[:8] != b'\x89PNG\r\n\x1a\n':
            print(f'FAIL: {s} screenshot is not a real non-trivial PNG: {shot}'); sys.exit(1)
        width,height=struct.unpack('>II', raw[16:24])
        if width < 300 or height < 300:
            print(f'FAIL: {s} screenshot too small ({width}x{height}): {shot}'); sys.exit(1)
    ts=r.get('reviewedAt')
    if not ts or not isinstance(ts,str) or 'T' not in ts:
        print(f'FAIL: {s} missing ISO reviewedAt'); sys.exit(1)
    try:
        datetime.fromisoformat(ts.replace('Z','+00:00'))
    except Exception:
        print(f'FAIL: {s} reviewedAt is not valid ISO time: {ts!r}'); sys.exit(1)
print(f'PASS: 25/25 cold-reader records pass with distinct fresh readers, author separation, answers and screenshots')
PY
echo "GATE 5 PASS"
