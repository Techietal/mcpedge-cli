"""Local challenge, discovery and redaction regression checks."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from fixtures import pair, AUTH, AC

exe = Path(sys.argv[1]).resolve()
count = 0


def check(exit_code, *args):
    global count
    result = subprocess.run([exe, *args, '--json'], capture_output=True, text=True, timeout=15)
    assert result.returncode == exit_code, (args, result.stdout, result.stderr)
    assert 'CANARY_DO_NOT_LOG' not in result.stdout + result.stderr
    count += 1
    return json.loads(result.stdout)


for case in AUTH + AC:
    with pair(case) as (direct, route):
        flags = ['--direct', direct, '--remote', route]
        report = check(int(case in AUTH), 'oauth', *flags)
        if case in AC:
            assert report['scope'] == 'OAuth discovery only'
        elif case in ('redirect', 'challenge-lost'):
            assert report['stage'] == 'initialize'
        elif case.startswith('prm') or case == 'wrong-resource':
            assert report['stage'] == 'oauth/resource'
        else:
            assert report['stage'] == 'oauth/issuer'
        if case == 'challenge-lost':
            assert check(1, 'compare', *flags)['findings'] == ['WWW-Authenticate missing on route']
            assert check(1, 'compare', '--direct', route, '--remote', direct)['findings'] == ['WWW-Authenticate missing on direct endpoint']
        if case == 'auth-normal':
            assert check(2, 'compare', *flags)['evidence']['route']['bearer']
            check(2, 'oauth', *flags, '--direct-token-env', 'CANARY_DO_NOT_LOG')
            check(2, 'oauth', '--direct', direct+'?token=CANARY_DO_NOT_LOG', '--remote', route)
            check(2, 'oauth', *flags, '--call', 'sample')

with tempfile.TemporaryDirectory() as td:
    def trace(name, header):
        rows = []
        for direction in ['c2s', 's2c']:
            raw = dict(id=1, jsonrpc='2.0', method='initialize', params={}) if direction=='c2s' else {}
            rows.append(json.dumps(dict(ts='2026-12-25T00:00:00Z', session_id='test', transport='http',
                                       exchange=1, direction=direction, status=401, raw=raw, transport_headers=header)))
        path = Path(td)/name
        path.write_text('\n'.join(rows))
        return path

    ref = trace('ref', {'WWW-Authenticate': ['Basic realm="test"', 'Bearer resource_metadata="https://example.invalid/CANARY_DO_NOT_LOG"']})
    absent = trace('absent', {'www_authenticate': []})
    check(2, 'analyze', ref, trace('unobserved', {}))
    check(2, 'analyze', ref, ref)
    assert check(1, 'analyze', ref, absent)['findings'] == ['WWW-Authenticate missing on route']
    assert check(1, 'analyze', ref, trace('basic', {'www-authenticate':'Basic'}))['findings'] == ['Bearer challenge changed']
    assert check(1, 'analyze', ref, trace('bearer', {'www-authenticate':'Bearer'}))['findings'] == ['Bearer resource_metadata parameter changed']
print(count, 'OAuth checks passed')
