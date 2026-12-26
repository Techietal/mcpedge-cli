"""Offline HTML contract tests. Run with a built MCPedge executable."""
import json
import subprocess
import sys
import tempfile
from html.parser import HTMLParser
from pathlib import Path

exe = Path(sys.argv[1]).resolve()
count = 0


def run(status, *args):
    global count
    p = subprocess.run([exe, *args], text=True, capture_output=True, timeout=10)
    assert p.returncode == status, (args, p.stderr)
    assert 'SECRET_CANARY' not in p.stderr + p.stdout
    count += 1
    return p.stdout


class Offline(HTMLParser):
    def handle_starttag(self, tag, attrs):
        assert tag not in ('script', 'link', 'img', 'iframe', 'object', 'form', 'base')
        for k, v in attrs:
            assert not k.startswith('on') and k != 'src'
            if k == 'href':
                assert v.startswith('#')


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    src, out = root/'result', root/'report.html'
    demo = json.loads(run(1, 'demo', '--json'))
    demo['private'] = 'SECRET_CANARY'
    demo['findings'] = ['</li><script>alert(1)</script>']
    src.write_text(json.dumps(demo))
    html = run(0, 'report', '--title', 'A & B', '--label', '<img>', src)
    Offline().feed(html)
    assert 'A &amp; B' in html and '&lt;script&gt;' in html and '&lt;img&gt;' in html
    assert "default-src 'none'" in html and 'url(' not in html and '@import' not in html
    run(0, 'report', src, '--output', out)
    saved = out.read_bytes()
    run(2, 'report', src, '--output', out)
    assert saved == out.read_bytes()
    src.write_text((json.dumps(demo)+'\n')*2)
    assert run(0, 'report', src).count('alert(1)') == 2
    src.write_text(json.dumps(dict(command='compare', omit=1, exit=1, report=demo)))
    assert 'Header omitted' in run(0, 'report', src)
    for bad in ['', '{}', 'oops SECRET_CANARY', '{"verdict":"changed","latency_version":1}',
                (json.dumps(demo)+'\n')*33]:
        src.write_text(bad)
        assert not run(2, 'report', src)
    src.write_text(''.join(json.dumps(dict(pair=i+1, matched=True, direct=[1]*4,
                                          route=[125]*4))+'\n' for i in range(5)))
    src.write_text(run(1, 'latency', src, '--json'))
    html = run(0, 'report', src)
    assert html.count('1.00 / 125.00') == 20 and '5 / 5' in html
    src.write_text(json.dumps(dict(tools=[dict(name='test')])))
    baseline = root/'baseline'
    baseline.write_text(json.dumps(dict(version=1, minimum_tools=2, required_tools=['missing_tool'])))
    result = run(1, 'check', src, src, '--baseline', baseline, '--json')
    src.write_text(result)
    assert 'missing_tool' in run(0, 'report', src)
print(count, 'report checks passed')
