"""Offline canaries. Never use real credentials in these tests."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

exe = Path(sys.argv[1]).resolve()
marker = 'MCPEDGE-PRIVACY-CANARY-93421'
env = dict(os.environ, PRIVATE_TOKEN=marker)


def run(code, *args):
    p = subprocess.run([exe, *args], capture_output=True, env=env, timeout=15)
    if marker.encode() in p.stdout + p.stderr:
        raise AssertionError('Sensitive output from ' + args[0])
    if p.returncode != code:
        raise AssertionError(f'{args[0]} returned {p.returncode}, expected {code}')
    return p.stdout


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    source = root / 'catalog.json'
    policy = root / 'policy.json'
    policy.write_text(json.dumps(dict(minimum_tools=2, required_tools=['search'], version=1)))
    result = root / 'finding.json'
    pages = [{'result': {'tools': [{'name': 'read', 'description': marker}],
                         'nextCursor': marker}},
             {'cursor': marker, 'result': {'tools': []}}]
    source.write_text(json.dumps(dict(pages=pages)))
    run(1, 'check', source, '--baseline', policy)
    result.write_bytes(run(1, 'check', source, '--baseline', policy, '--json'))
    if b'search' not in run(0, 'report', result):
        raise AssertionError('Missing diagnostic in HTML')
    run(0, 'snapshot', source)
    source.write_text(json.dumps(dict(pages=pages[:1])))
    run(2, 'snapshot', source)
    for name in ['direct', 'batch']:
        trace = (Path('examples') / (name+'.jsonl')).read_text(encoding='utf-8').splitlines()
        last = json.loads(trace[-1])
        last['raw']['result']['content'][0]['text'] = marker
        last['raw']['result']['structuredContent'] = {'private': marker}
        trace[-1] = json.dumps(last)
        (root/name).write_text('\n'.join(trace)+'\n', encoding='utf-8')
    result.write_bytes(run(1, 'analyze', root/'direct', root/'batch', '--json'))
    run(0, 'report', result)
    run(2, 'inventory', '--direct', 'https://user:'+marker+'@invalid.invalid/',
        '--direct-token-env', 'PRIVATE_TOKEN')
print('Privacy checks passed')
