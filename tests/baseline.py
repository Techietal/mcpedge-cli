"""Black-box baseline tests. Only contacts local synthetic endpoints."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path
from fixtures import pair

exe = Path(sys.argv[1]).resolve()
count = 0


def run(code, *args):
    global count
    p = subprocess.run([exe, *args, '--json'], timeout=15, capture_output=True, text=True)
    assert p.returncode == code, (args, p.stdout, p.stderr)
    assert 'PRIVATE_DESCRIPTION' not in p.stdout + p.stderr
    count += 1
    return json.loads(p.stdout)


with tempfile.TemporaryDirectory() as tmp:
    def save(name, doc):
        path = Path(tmp) / (name + '.json')
        path.write_text(json.dumps(doc))
        return path

    def catalog(names):
        return {'tools': [{'name': n, 'description': 'PRIVATE_DESCRIPTION'} for n in names]}

    expected = ['t' + str(i) for i in range(54)]
    reduced = save('reduced', catalog(expected[:19]))
    full = save('full', {'jsonrpc': '2.0', 'id': 1, 'result': catalog(expected[::-1])})
    snapshot = run(0, 'snapshot', full)
    assert snapshot['required_tools'] == sorted(expected)
    contract = dict(version=1, minimum_tools=54, required_tools=expected[-9:])
    base = save('base', contract)

    def check(code, *paths):
        return run(code, 'check', *paths, '--baseline', base)['evidence']['baseline']

    both = check(1, reduced, reduced)
    assert both['failed_on'] == 'both' and both['direct_only_names'] == 0
    assert both['direct']['count_shortfall'] == 35
    assert both['route']['missing_required'] == expected[-9:]
    assert check(1, reduced)['failed_on'] == 'direct'
    assert check(1, full, reduced)['failed_on'] == 'route'
    assert check(1, reduced, full)['failed_on'] == 'direct'
    check(0, full, save('extra', catalog(expected + ['extra'])))
    assert check(1, save('same-size', catalog(expected[:-1]+['new'])))['direct']['missing_required'] == ['t53']
    assert check(1, save('too-few', catalog(expected[1:])))['direct']['missing_required'] == []
    for doc in [catalog(['a','a']), catalog(['']), dict(tools=[], nextCursor='more'),
                {'jsonrpc':'2.0','id':1,'error':{}}, {}, {'tools':None}]:
        run(2, 'check', save('bad', doc), '--baseline', base)
    for doc in [dict(contract, version=2), dict(contract, minimum_tools=-1),
                dict(contract, required_tools=['a','a']), dict(contract, typo=True),
                dict(version=1, minimum_tools=0, required_tools=[])]:
        run(2, 'check', full, '--baseline', save('invalid', doc))
    run(2, 'snapshot', save('empty', catalog([])))
    run(2, 'check', full)
    trace = 'examples/direct.jsonl'
    assert run(1, 'analyze', trace, trace, '--baseline', base)['stage'] == 'tools/list'
    with pair('normal') as (a,b):
        live = run(0, 'snapshot', '--direct', a)
        assert live['required_tools'] == ['extra', 'sample']
        ok = save('live', live)
        run(0, 'check', '--direct', b, '--baseline', ok)
        run(0, 'compare', '--direct', a, '--remote', b, '--baseline', ok)
        r = run(1, 'compare', '--direct', a, '--remote', b, '--baseline', base, '--call', 'sample')
        assert r['stage'] == 'tools/list' and r['evidence']['baseline']['failed_on'] == 'both'
        run(2, 'snapshot', '--direct', a, '--call', 'sample')
    with pair('missing-tool') as (a,b):
        r = run(1, 'compare', '--direct', a, '--remote', b, '--baseline', ok)
        assert r['evidence']['baseline']['failed_on'] == 'route'

print(count, 'baseline checks passed')
