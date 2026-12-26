"""Performance checkpoint semantics and bounded live CLI checks."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from fixtures import pair

exe = Path(sys.argv[1]).resolve()
count = 0
offline = """version=1
check="performance"
streaming=true
[[checkpoint]]
name="origin"
[[checkpoint]]
name="middle"
pairs="a"
[[checkpoint]]
name="public"
pairs="b"
"""


def samples(name, slow=0, delay=0, shift=0):
    rows = [dict(pair=i+1, matched=True, direct=[1,1,1,500],
                 route=[1,1,201 if i<slow else 1,500+shift],
                 updates_ms=[[5,150,300],[5+shift,450+shift,460+shift]
                             if i<delay else [5+shift,150+shift,300+shift]])
            for i in range(5)]
    write(name,rows)
    return rows


def write(name,rows):
    (root/name).write_text(''.join(json.dumps(r)+'\n' for r in rows))


def run(code, config=offline, *args, **env):
    global count
    path=root/'config.toml'
    path.write_text(config)
    p=subprocess.run([exe,'diagnose','--config',path,'--json',*args],
                     text=True,capture_output=True,env=dict(os.environ,**env),timeout=60)
    assert p.returncode==code, (code,p.stdout,p.stderr)
    assert 'SECRET_CANARY' not in p.stdout+p.stderr
    count+=1
    return json.loads(p.stdout)


with tempfile.TemporaryDirectory() as td:
    root=Path(td)
    samples('a',4)
    samples('b',delay=4)
    d=run(1)
    a,b=d['boundaries']
    assert d['first_observed_regression']['to']=='middle'
    assert a['latency']['stages'][2]['sustained']
    assert b['progress']['first_late_update']==2 and b['progress']['late_counts']==[0,4,4]
    (root/'result').write_text(json.dumps(d))
    html=subprocess.check_output([exe,'report',root/'result']).decode()
    assert '0 / 4 / 4' in html and html.count('Inspect individual timings')==2
    assert html.count('Inspect progress arrivals')==2 and '5.00, 450.00, 460.00' in html
    samples('a',3)
    samples('b',delay=3)
    assert run(0)['contract_failed'] is False
    samples('a',shift=200)
    a=run(1)['boundaries'][0]
    assert a['progress']['status']=='pass' and a['latency']['stages'][3]['sustained']
    samples('ref',shift=200)
    run(0,offline.replace('pairs="a"','pairs="a"\nreference="ref"'))
    for bad in [None, [[],[]], [[0,1],[0,2,3]], [[1,2],[2,1]], [[0,501],[0,1]], 'SECRET_CANARY']:
        rows=samples('a')
        rows[0]['updates_ms']=bad
        write('a',rows)
        assert run(2)['contract_failed'] is None
    samples('b',delay=5)
    (root/'a').unlink()
    d=run(2)
    assert d['contract_failed'] and d['first_observed_regression']['from']=='middle'
    rows=samples('a')
    rows[2]['matched']=False
    write('a',rows)
    assert run(2)['boundaries'][0]['status']=='unknown'
    run(2,offline,'--call','sample')
    live=offline.split('[[checkpoint]]')[0]+'''[[checkpoint]]
name="origin"
url_env="P1"
[[checkpoint]]
name="proxy"
url_env="P2"
'''
    run(2,live,'--live')
    run(2,live,'--call','sample')
    run(2,live.replace('streaming=true','runs=101'),'--live')
    with pair('normal') as (left,right):
        run(0,live.replace('streaming=true','slow_ms=1000'),'--live',P1=left,P2=right)
        assert run(2,live,'--live','--call','sample',P1=left,P2=right)['contract_failed'] is None
    with pair('batch') as (left,right):
        b=run(1,live.replace('streaming=true','streaming=true\nslow_ms=1000\nlate_ms=200'),
              '--live','--call','sample',P1=left,P2=right)['boundaries'][0]
        assert b['progress']['first_late_update']==1
print(count,'performance checks passed')
