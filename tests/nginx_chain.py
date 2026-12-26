"""Optional loopback integration. Arguments are the CLI and nginx executables."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import fixtures

exe, nginx = map(lambda p: Path(p).resolve(), sys.argv[1:3])
modern = sys.argv[3:] == ["--modern"]
contract = Path(__file__).resolve().parents[1]/'examples/contracts/performance.toml'
original = fixtures.mutate


def delayed(case, path, method, *args):
    if method == 'tools/list' and (not modern or b'nextCursor' not in args[2]):
        time.sleep(.22)
    return original(case, path, method, *args)


def trial(inject):
    fixtures.mutate = delayed if inject else original
    with fixtures.pair('modern' if modern else 'pulse') as (origin, middle), tempfile.TemporaryDirectory() as td:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        root = Path(td)
        (root/'logs').mkdir()
        (root/'nginx.conf').write_text(f"""
daemon off;
master_process off;
events {{ worker_connections 64; }}
http {{
 access_log off;
 server {{
  listen 127.0.0.1:{port};
  location /mcp {{
   proxy_pass {middle};
   proxy_buffering {"on" if inject else "off"};
  }}
 }}
}}
""")
        srv = subprocess.Popen([nginx,'-p',td+'/', '-c','nginx.conf','-e','stderr'])
        try:
            for _ in range(100):
                assert srv.poll() is None
                try:
                    socket.create_connection(('127.0.0.1',port),timeout=.2).close()
                    break
                except OSError:
                    time.sleep(.03)
            env = dict(os.environ, ORIGIN_URL=origin, MIDDLEWARE_URL=middle,
                       PROXY_URL=f'http://127.0.0.1:{port}/mcp')
            inventories=[]
            if modern:
                for k in ('ORIGIN_URL','MIDDLEWARE_URL','PROXY_URL'):
                    info=json.loads(subprocess.check_output([exe,'inventory','--direct',env[k],'--json']))
                    inventories.append(info)
                    assert info['protocol']=='2026-07-28' and info['pages']==3 and info['tools']==['extra','first','sample']
            p=subprocess.run([exe,'diagnose','--config',contract,'--live','--call','sample','--json'],
                             env=env,capture_output=True,text=True,timeout=90)
            d=json.loads(p.stdout)
            if inventories: d['inventories']=inventories
            print(json.dumps(d),flush=True)
            assert p.returncode == int(inject), d.get('findings')
            a,b=d['boundaries']
            if modern:
                assert [s['stage'] for s in a['latency']['stages']]==['server/discover','tools/list','tools/call']
            assert [s['stage'] for s in a['latency']['stages'] if s['sustained']]==(['tools/list'] if inject else [])
            assert not any(s['sustained'] for s in b['latency']['stages'])
            assert a['progress']['status']=='pass'
            assert b['progress']['first_late_update']==(1 if inject else None)
        finally:
            srv.terminate()
            srv.wait(timeout=5)
            fixtures.mutate=original


trial(True)
trial(False)
