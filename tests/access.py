"""Local role matrix. Pass an nginx executable as argument two for a third checkpoint."""
import contextlib
import http.client
import http.server
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time

exe = Path(sys.argv[1]).resolve()
nginx = Path(sys.argv[2]).resolve() if len(sys.argv)>2 else None
config = (Path(__file__).resolve().parents[1]/'examples/contracts/access.toml').read_text()
version = '2026-07-28'
count = 0
events = []
fault = 'swap'


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args):
        pass

    def do_POST(self):
        data=self.rfile.read(int(self.headers['Content-length']))
        req=json.loads(data)
        method=req['method']
        events.append(method)
        assert method in ('server/discover','tools/list')
        token=self.headers.get('Authorization','')
        if self.server.upstream:
            if fault=='swap':
                token={'Bearer CANARY-A':'Bearer CANARY-B','Bearer CANARY-B':'Bearer CANARY-A'}.get(token,token)
            if fault=='strip':
                token=''
            conn=http.client.HTTPConnection('127.0.0.1',self.server.upstream,timeout=4)
            h={'Content-Type':'application/json','Authorization':token}
            conn.request('POST','/mcp',data,h)
            resp=conn.getresponse()
            self.send_response(resp.status)
            self.send_header('Content-Type','application/json')
            self.end_headers()
            self.wfile.write(resp.read())
            conn.close()
            return
        if not token or fault=='deny' and method=='tools/list':
            self.send_response(403 if token else 401)
            self.end_headers()
            return
        assert token in ('Bearer CANARY-A','Bearer CANARY-B')
        if method=='server/discover':
            result={'supportedVersions':[version],'capabilities':{'tools':{}},'_meta':{'io.modelcontextprotocol/serverInfo':{'name':'lab','version':'1'}}}
        elif 'cursor' not in req['params']:
            result={'tools':[{'name':'read'}],'nextCursor':'CANARY-CURSOR'}
        else:
            assert req['params']['cursor']=='CANARY-CURSOR'
            result={'tools':[{'name':'publish'}] if token.endswith('-A') else []}
            if fault=='truncated':
                result['nextCursor']='CANARY-CURSOR'
        self.send_response(200)
        self.send_header('Content-Type','application/json')
        self.end_headers()
        self.wfile.write(json.dumps(dict(id=req['id'],jsonrpc='2.0',result=result)).encode())


@contextlib.contextmanager
def serve(upstream=None):
    with http.server.HTTPServer(('127.0.0.1',0),Handler) as srv:
        srv.upstream=upstream
        threading.Thread(target=srv.serve_forever,daemon=True).start()
        try:
            yield srv.server_port
        finally:
            srv.shutdown()


@contextlib.contextmanager
def proxy(root,middle):
    if not nginx:
        yield None
        return
    with socket.socket() as sock:
        sock.bind(('127.0.0.1',0))
        port=sock.getsockname()[1]
    (root/'logs').mkdir()
    (root/'nginx.conf').write_text(f"""
daemon off;
master_process off;
events {{ worker_connections 64; }}
http {{ access_log off; server {{ listen 127.0.0.1:{port};
 location /mcp {{ proxy_pass http://127.0.0.1:{middle}/mcp; }}
}} }}
""")
    proc=subprocess.Popen([nginx,'-p',str(root)+'/', '-c','nginx.conf','-e','stderr'])
    try:
        for _ in range(100):
            assert proc.poll() is None
            try:
                socket.create_connection(('127.0.0.1',port),timeout=.2).close()
                break
            except OSError:
                time.sleep(.03)
        yield port
    finally:
        proc.terminate()
        proc.wait(timeout=5)


def run(code,*args):
    global count
    p=subprocess.run([exe,*args,'--json'],env=env,capture_output=True,encoding='utf-8',timeout=25)
    assert p.returncode==code,(args,p.stdout,p.stderr)
    assert 'CANARY' not in p.stdout+p.stderr and '127.0.0.1' not in p.stdout
    count+=1
    return json.loads(p.stdout)


def save(name,value):
    path=root/name
    path.write_text(json.dumps(value),encoding='utf-8')
    return path


with tempfile.TemporaryDirectory() as td, serve() as origin, serve(origin) as middle, proxy(Path(td),middle) as front:
    root=Path(td)
    env=os.environ.copy()
    for name,port in [('ORIGIN',origin),('GATEWAY',middle),('NGINX',front)]:
        env[name+'_URL']=f'http://127.0.0.1:{port}/mcp'
        env[name+'_WRITER']='CANARY-A'
        env[name+'_READER']='CANARY-B'
    if front:
        config+='\n[[checkpoint]]\nname="nginx"\nurl_env="NGINX_URL"\ntokens={contributor="NGINX_WRITER",reader="NGINX_READER"}\n'
    path=root/'access.toml'
    path.write_text(config)
    command=['diagnose','--config',path,'--live']
    broken=run(1,*command)
    assert broken['first_observed_regression']['to']=='gateway / contributor'
    rows=broken['checkpoints']
    assert rows[3]['violations']==['missing publish'] and rows[4]['violations']==['forbidden publish']
    assert rows[2]['status']=='pass' and rows[0]['evidence']['pages']==2
    assert any(d.get('removed')==['publish'] and d['axis']=='route' for d in broken['differences'])
    prior=save('before.json',broken)
    fault='clean'
    clean=run(0,*command)
    assert all(r['status']=='pass' for r in clean['checkpoints'])
    fixed=run(0,'verify','--against',prior,'--config',path,'--live')
    assert fixed['outcome']=='fixed' and len(fixed['changes']['resolved'])==(4 if front else 2)
    if front:
        assert rows[7]['violations']==['forbidden publish']
        for v in (broken,clean,fixed):
            print(json.dumps(v))
    fault='strip'
    stripped=run(1,*command)
    assert stripped['checkpoints'][3]['violations']==['unexpected HTTP 401']
    fault='deny'
    denied=run(1,*command)
    assert denied['checkpoints'][0]['evidence']=={'http':403,'stage':'tools/list'}
    fault='truncated'
    incomplete=run(2,*command)
    assert incomplete['checkpoints'][0]['status']=='unknown'
    run(2,'verify','--against',prior,'--after',save('bad.json',incomplete))
    fault='clean'
    run(2,*command,'--call','publish')
    run(2,*command[:-1])
    env['ORIGIN_READER']='CANARY-A'
    run(2,*command)
    env['ORIGIN_READER']='CANARY-B'
    env['GATEWAY_URL']+='?token=CANARY'
    run(2,*command)
    for change in [config.replace('["publish"]','["read"]'),config.replace('reader = "GATEWAY_READER"','other = "GATEWAY_READER"'),config.replace('name = "reader"','name = "contributor"')]:
        path.write_text(change)
        run(2,*command)
    assert set(events)=={'tools/list','server/discover'}
    path.write_text('''version=1
check="access"
protocol="manifest"
[[profile]]
name="author"
expect="manifest"
scopes={edit="write"}
[[profile]]
name="reviewer"
expect="manifest"
scopes={edit="read"}
[[checkpoint]]
name="service"
captures={author="a.json",reviewer="b.json"}
''')
    save('a.json',[dict(name='edit',scope='write')])
    save('b.json',[dict(name='edit',scope='write')])
    offline=command[:-1]
    wrong=run(1,*offline)
    assert wrong['checkpoints'][1]['violations']==['scope edit expected read']
    save('b.json',[dict(name='edit',scope='read')])
    correct=run(0,*offline)
    assert correct['differences'][0]['scope_changed']==['edit']
    run(0,'verify','--against',save('wrong.json',wrong),'--after',save('correct.json',correct))
    save('b.json',[dict(name='edit',scope='read')]*2)
    run(2,*offline)
    path.write_text("""version=1
check="access"
protocol="auto"
[[profile]]
name="configured"
expect="catalog"
minimum_tools=1
[[profile]]
name="public"
anonymous=true
expect="401"
[[checkpoint]]
name="origin"
captures={configured="a.json",public="b.json"}
""")
    save('b.json',dict(http=401,stage='server/discover'))
    data=dict(http=200,protocol=version,catalog=dict(tools=[]))
    save('a.json',data)
    empty=run(1,*offline)
    assert empty['checkpoints'][0]['violations']==['minimum tools']
    data['catalog']={'pages':[{'result':{'tools':[], 'nextCursor':''}}, {'cursor':'','result':{'tools':[{'name':'read'}]}}]}
    save('a.json',data)
    ok=run(0,*offline)
    assert ok['checkpoints'][0]['evidence']['pages']==2
    run(0,'verify','--against',save('empty.json',empty),'--after',save('ok.json',ok))
    data['protocol']='2025-11-25'
    save('a.json',data)
    run(2,'verify','--against',root/'empty.json','--config',path)
    save('b.json',data)
    assert run(1,*offline)['checkpoints'][1]['violations']==['unexpected catalog']
    data['catalog']['pages'].pop()
    save('a.json',data)
    run(2,*offline)
    html=subprocess.check_output([exe,'report',prior,root/'correct.json'])
    assert b'forbidden publish' in html and b'Scope changed' in html and b'CANARY' not in html
    if not front:
        print(count,'access checks passed')
