"""Offline verification outcomes, evidence guards and a live loopback recheck."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from fixtures import pair

exe=Path(sys.argv[1]).resolve()
count=0


def command(code,*args,**env):
    global count
    p=subprocess.run([exe,*args,'--json'],capture_output=True,text=True,timeout=20,env={**os.environ,**env})
    assert p.returncode==code,(args,p.stdout,p.stderr)
    assert 'SECRET_CANARY' not in p.stdout+p.stderr
    count+=1
    return json.loads(p.stdout)


def store(name,v):
    path=root/name
    path.write_text(json.dumps(v))
    return path


def diagnose(name,names,status):
    store('tools',dict(tools=[dict(name=n,description='SECRET_CANARY') for n in names]))
    return store(name,command(status,'diagnose','--config',config))


def verify(a,b,code,expected):
    d=command(code,'verify','--against',a,'--after',b)
    assert d.get('outcome')==expected
    return d


with tempfile.TemporaryDirectory() as td:
    root=Path(td)
    config=root/'contract.toml'
    config.write_text('version=1\ncheck="availability"\nbaseline="policy"\n[[checkpoint]]\nname="origin"\ncatalog="tools"\n')
    store('policy',dict(version=1,minimum_tools=2,required_tools=['alpha','beta']))
    bad=diagnose('bad',[],1)
    partial=diagnose('partial',['alpha','extra'],1)
    replacement=diagnose('replacement',['beta','extra'],1)
    good=diagnose('good',['alpha','beta'],0)
    assert len(verify(bad,good,0,'fixed')['changes']['resolved'])==3
    verify(good,good,0,'clean')
    verify(bad,bad,1,'persistent')
    verify(bad,partial,1,'partial')
    changed=verify(partial,replacement,1,'regressed')
    assert changed['changes']['introduced']==['origin / missing alpha']
    assert changed['changes']['resolved']==['origin / missing beta']
    assert command(0,'verify','--against',bad,'--config',config)['outcome']=='fixed'
    command(2,'verify','--against',bad,'--after',good,'--live')
    command(2,'verify','--against',bad,'--config',config,'--call','write')
    for key,value in [('policy',{}),('scope','challenge'),('verdict','changed'),('checkpoints',[])]:
        raw=json.loads(good.read_text())
        raw[key]=value
        verify(bad,store('tampered',raw),2,None)
    store('policy',dict(version=1,minimum_tools=1,required_tools=[]))
    command(2,'verify','--against',bad,'--config',config)
    (root/'tools').unlink()
    unknown=store('unknown',command(2,'diagnose','--config',config))
    verify(unknown,good,2,None)
    verify(good,unknown,2,None)
    config.write_text('version=1\ncheck="challenge"\n[[checkpoint]]\nname="origin"\nurl_env="A"\n[[checkpoint]]\nname="proxy"\nurl_env="B"\n')
    with pair('challenge-lost') as (a,b):
        x=command(1,'diagnose','--live','--config',config,A=a,B=b)
        assert x['diagnoses'][0]['alternative']
        path=store('live',x)
    with pair('auth-normal') as (a,b):
        repaired=command(0,'verify','--against',path,'--config',config,'--live',A=a,B=b)
        assert repaired['outcome']=='fixed'
    html=subprocess.check_output([exe,'report',path,store('checked',repaired)]).decode()
    assert 'Possible explanation' in html and 'WWW-Authenticate absent' in html and '1 resolved' in html
    config.write_text('version=1\ncheck="performance"\nstreaming=true\n[[checkpoint]]\nname="origin"\n[[checkpoint]]\nname="proxy"\npairs="pairs"\n')
    def timed(delay,buffered):
        rows=[dict(pair=i+1,matched=True,direct=[1,1,1,500],route=[1,1,delay,500],
                   updates_ms=[[2,100],[490,490] if buffered else [2,100]]) for i in range(5)]
        (root/'pairs').write_text(''.join(json.dumps(r)+'\n' for r in rows))
        return command(int(delay>101 or buffered),'diagnose','--config',config)
    t1=store('t1',timed(240,True))
    t2=store('t2',timed(1,False))
    assert len(verify(t1,t2,0,'fixed')['changes']['resolved'])==3
    verify(t1,store('t3',timed(1,True)),1,'partial')
    data=json.loads(t2.read_text())
    data['boundaries'][0]['latency']['samples'][0]['updates_ms'][1]=[480,480]
    verify(t1,store('invalid',data),2,None)
    config.write_text(config.read_text().replace('streaming=true','streaming=true\nslow_ms=500'))
    command(2,'verify','--against',t1,'--config',config)
print(count,'verification checks passed')
