"""Read-only contracts and a three-hop synthetic path. Optional live 401 control."""
import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
from urllib.parse import urlsplit
from fixtures import pair

exe = Path(sys.argv[1]).resolve()
count = 0


def run(code, config, live=False, **env):
    global count
    path = root/'contract.toml'
    path.write_text(config)
    args = [exe, 'diagnose', '--config', path, '--json']
    if live:
        args.append('--live')
    p = subprocess.run(args, capture_output=True, text=True, env={**os.environ, **env}, timeout=40)
    assert p.returncode == code, (code, p.stdout, p.stderr)
    assert 'CANARY' not in p.stdout+p.stderr
    count += 1
    return json.loads(p.stdout)


def points(names):
    return ''.join(f'[[checkpoint]]\nname="{n}"\nurl_env="POINT_{n}"\n' for n in names)


def fetch(url, data):
    u = urlsplit(url)
    assert u.scheme == 'https' and u.path == '/mcp' and not (u.username or u.password or u.query or u.fragment)
    p = subprocess.run(['curl', '-q', '-sS', '--max-time', '12', '-D', '-', '-o', os.devnull,
                        '-H', 'Content-Type: application/json', '-H', 'Accept: application/json, text/event-stream',
                        '--data-binary', '@-', url], input=data, check=True, capture_output=True)
    lines = p.stdout.decode('latin1').strip().split('\r\n\r\n')[-1].splitlines()
    assert lines[0].split()[1] == '401'
    headers = [l.split(':', 1)[1].strip() for l in lines if l.lower().startswith('www-authenticate:')]
    assert len(headers) == 1
    return headers[0]


class Relay(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers['Content-Length']))
        assert json.loads(data)['method'] == 'initialize' and not self.headers.get('Authorization')
        if not self.server.header:
            self.server.header = fetch(sys.argv[2], data)
        self.send_response(401)
        if self.path != '/omit':
            self.send_header('WWW-Authenticate', self.server.header)
        self.end_headers()


with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    (root/'policy.json').write_text(json.dumps(dict(version=1, minimum_tools=2, required_tools=['extra'])))
    policy = 'version=1\ncheck="availability"\nbaseline="policy.json"\n'
    for key, names in [('full', ['sample', 'extra']), ('low', ['sample']), ('wrong', ['sample', 'other'])]:
        (root/key).write_text(json.dumps(dict(tools=[dict(name=n) for n in names])))

    def captured(*keys):
        return policy+''.join(f'[[checkpoint]]\nname="p{i}"\ncatalog="{k}"\n' for i,k in enumerate(keys))

    assert run(0, captured('full','full'))['boundaries'] == []
    assert run(1, captured('low','low'))['first_observed_regression'] is None
    r = run(1, captured('full','wrong','low','full'))
    assert [b['kind'] for b in r['boundaries']] == ['regression','recovery']
    assert r['first_observed_regression']['to'] == 'p1'
    r = run(2, captured('full','absent','low'))
    assert not r['boundaries'] and r['contract_failed']
    assert run(2, captured('absent'))['contract_failed'] is None
    run(2, policy+points('aa'), True)
    run(2, policy+points('a'))
    run(2, policy+'execute=true\n'+points('a'), True)
    run(2, policy+points('abcdefghijklmnopq'), True)
    with pair('missing-tool') as (a,b):
        r = run(1, policy+points('abc'), True, POINT_a=a, POINT_b=a, POINT_c=b)
        assert r['first_observed_regression']==dict(kind='regression', **{'from':'b','to':'c'})
    challenge = 'version=1\ncheck="challenge"\n'+points('abc')
    run(2, challenge+'token_env="CANARY"\n', True)
    with http.server.HTTPServer(('127.0.0.1',0), Relay) as srv:
        srv.header = None if len(sys.argv)>2 else 'Bearer resource_metadata="https://example.org/CANARY"'
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        url = f'http://127.0.0.1:{srv.server_port}'
        for routes,code in [('aaa',0),('abb',1),('aab',1),('aba',1),('bbb',1),('aaa',0)]:
            config = {f'POINT_{n}':url+('/omit' if k=='b' else '/full') for n,k in zip('abc',routes)}
            r=run(code,challenge,True,**config)
            expected={'aaa':[], 'abb':['regression'], 'aab':['regression'], 'aba':['regression','recovery'], 'bbb':[]}
            assert [b['kind'] for b in r['boundaries']]==expected[routes]
            if len(sys.argv)>2:
                print(json.dumps(r))
        srv.shutdown()
print(count,'diagnostic checks passed',file=sys.stderr)
