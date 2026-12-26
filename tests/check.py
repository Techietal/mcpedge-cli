"""Black-box smoke tests. Loopback only. Pass the previous lab path as a second argument for full regression."""
import json,sys,subprocess,os
from pathlib import Path
from fixtures import pair, RPC, RC
exe=Path(sys.argv[1]).resolve()
count=0
def run(expected,*args):
 global count
 p=subprocess.run([exe,*args,'--json'],capture_output=True,text=True,timeout=20)
 assert p.returncode==expected,(p.returncode,expected,args,p.stdout,p.stderr)
 d=json.loads(p.stdout)
 assert 'CANARY_DO_NOT_LOG' not in p.stdout+p.stderr
 count+=1
 return d
for name,code in [('partial',1),('batch',1),('shift',1),('fixed',0)]:
 d=run(code,'analyze','examples/direct.jsonl','examples/'+name+'.jsonl')
 if name in ('partial','batch'):assert d['evidence']['first_late_update']==(2 if name=='partial' else 1)
run(1,'demo')
run(1,'analyze','examples/result.jsonl','examples/opaque.jsonl')
run(2,'analyze','examples/result.jsonl','examples/direct.jsonl')
run(2,'analyze','examples/result.jsonl','examples/result.jsonl','--require-progress')
run(2,'compare','--direct','http://example.org/mcp','--remote','https://example.org/mcp')
os.environ['EDGE_TEST']='CANARY_DO_NOT_LOG'
for case in RPC+RC:
 expected=1 if case in RPC and case not in ['coalesced','slow-route'] else 0
 with pair(case) as (a,b):
  args=['compare','--direct',a,'--remote',b,'--remote-token-env','EDGE_TEST']
  # A heartbeat is not a JSON-RPC progress update. Isolate that assertion
  # from scheduler jitter on shared hosts. Archived traces retain defaults.
  if case in ('coalesced','slow-route','stream','slow-both'):
   d=run(0,*args,'--call','sample','--slow-ms','1000')
   timing=d['timing']
   assert timing['direct']['updates_ms']==timing['route']['updates_ms']==[]
   if case=='slow-route':
    # A separate deliberate completion delay must trip the default threshold.
    with pair('late-completion') as (direct,route):
     delayed=run(1,'compare','--direct',direct,'--remote',route,'--call','sample')
     assert delayed['findings']==['completion slower'],delayed
  else:
   d=run(expected,*args,'--call','sample')
  if case=='normal':
   run(2,*args,'--call','unavailable')
   run(0,*args)
  if case=='opaque-text':
   assert d['evidence']['structured_equal']
   run(0,*args)
  if case=='list-timeout-status':assert d['stage']=='tools/list'
 if len(sys.argv)>2:
  root=Path(sys.argv[2])/'logs'/case
  run(expected,'analyze',root/'direct.jsonl',root/'proxy.jsonl')
for case,late in [('pulse',None),('batch',1),('partial',2)]:
 with pair(case) as (a,b):
  # Check buffering independently of completion speed on shared CI runners.
  # The fixture holds the result for 500 ms after the final progress event.
  v=run(int(bool(late)),'compare','--direct',a,'--remote',b,'--call','sample',
        '--require-progress','--slow-ms','1000','--late-ms','250')
  timing=(v['evidence'] if late else v)['timing']
  assert len(timing['direct']['updates_ms'])==len(timing['route']['updates_ms'])==3
  if late: assert v['evidence']['first_late_update']==late
print(count,'checks passed')
