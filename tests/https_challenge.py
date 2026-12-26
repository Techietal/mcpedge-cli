"""Opt-in HTTPS validation. Only loopback responses are altered."""
import http.server
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
from urllib.parse import urlsplit

exe, url = sys.argv[1:]
u = urlsplit(url)
assert u.scheme == 'https' and u.path == '/mcp' and not (u.username or u.password or u.query or u.fragment)
captured = []


def fetch(data):
    with tempfile.TemporaryDirectory() as tmp:
        headers = Path(tmp) / 'headers'
        p = subprocess.run([
            'curl', '-q', '--max-time', '10', '-sS', '-D', str(headers),
            *(['-H','Mcp-Method: server/discover','-H','MCP-Protocol-Version: 2026-07-28'] if json.loads(data)['method']=='server/discover' else []),
            '-H', 'Content-Type: application/json', '-H', 'Accept: application/json, text/event-stream',
            '--data-binary', '@-', url
        ], input=data, capture_output=True, check=True)
        lines = headers.read_text().strip().split('\n\n')[-1].splitlines()
        assert int(lines[0].split()[1]) == 401
        h = {k.lower(): v.strip() for k, v in (s.split(':', 1) for s in lines[1:] if ':' in s)}
        assert 'resource_metadata' in h['www-authenticate']
        return h, p.stdout


class Relay(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers['Content-Length']))
        assert json.loads(data)['method'] in ('initialize','server/discover')
        assert 'Authorization' not in self.headers
        index = int(self.path[-1])
        if len(captured) < 2:
            captured.append(fetch(data))
        h, body = captured[index]
        self.send_response(401)
        if index != self.server.omit:
            self.send_header('WWW-Authenticate', h['www-authenticate'])
        self.send_header('Content-Type', h.get('content-type', 'text/plain'))
        self.end_headers()
        self.wfile.write(body)


with http.server.HTTPServer(('127.0.0.1', 0), Relay) as srv:
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = 'http://127.0.0.1:' + str(srv.server_port)
    # First test forwards both requests. Controls reuse those exact responses.
    for command, omit in [('compare', 1), ('oauth', 1), ('compare', None), ('compare', 0)]:
        srv.omit = omit
        result = subprocess.run([exe, command, '--direct', base+'/0', '--remote', base+'/1', '--json'],
                                capture_output=True, text=True, timeout=30)
        assert len(captured) == 2 and u.hostname not in result.stdout + result.stderr
        report = json.loads(result.stdout)
        if omit is None:
            assert result.returncode == 2 and report['verdict'] == 'inconclusive'
        else:
            side = 'route' if omit else 'direct endpoint'
            assert result.returncode == 1 and report['stage'] == ('initialize' if command=='oauth' else 'server/discover')
            assert 'WWW-Authenticate missing on ' + side in report['findings']
            e = report['evidence']
            assert e['http'] == [401, 401]
            assert e['direct']['www_authenticate'] == bool(omit)
            assert e['route']['www_authenticate'] != bool(omit)
        print(json.dumps(dict(command=command, omit=omit, exit=result.returncode, report=report)))
    srv.shutdown()
