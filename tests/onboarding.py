"""Run the native quick start exactly as shipped, away from the checkout."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile


def smoke(package, target, version):
    windows = target == 'windows-x64'
    language = 'powershell' if windows else 'bash'
    exe = 'mcpedge.exe' if windows else 'mcpedge'
    with tempfile.TemporaryDirectory(prefix='MCPedge test ') as td:
        root = Path(td).resolve()
        env = dict(os.environ, TMPDIR=td, TEMP=td, TMP=td)
        shutil.copy(package, root)
        shutil.copy(str(package)+'.sha256', root)
        with zipfile.ZipFile(package) as z:
            guide = z.read('README.md').decode()
            for link in re.findall(r'\]\(([^)]+)\)', guide):
                if not link.startswith('https://') and link not in z.namelist():
                    raise ValueError('Broken archive link: '+link)
        install, repair = re.findall(r'~~~'+language+r'\n(.*?)\n~~~', guide, re.S)

        def block(script, directory):
            cmd = (['pwsh', '-NoProfile', '-NonInteractive', '-Command', script]
                   if windows else ['bash', '-c', script])
            return subprocess.check_output(cmd, cwd=directory, env=env, text=True, timeout=60)

        block(install, root)
        folder = root/'mcpedge-beta'
        binary = folder/exe
        for flag in ('--version', '--help'):
            if version not in subprocess.check_output([binary, flag], cwd=folder, text=True):
                raise ValueError('Unexpected version')
        demo = subprocess.run([binary, 'demo'], cwd=folder, capture_output=True)
        if demo.returncode != 1 or b'DIFFERENCE' not in demo.stdout:
            raise ValueError('Demo should detect a difference')
        report = Path(block(repair, folder).strip().splitlines()[-1]).resolve()
        if not report.is_relative_to(root):
            raise ValueError('Walkthrough wrote outside its temporary workspace')
        if not report.is_file() or b'fixed' not in report.read_bytes():
            raise ValueError('Missing repair report or fixed verdict')
        before = json.loads((report.parent/'before.json').read_bytes())
        after = json.loads((report.parent/'check.json').read_bytes())
        boundary = before['first_observed_regression']
        if (boundary['from'], boundary['to']) != ('middleware', 'public'):
            raise ValueError('Unexpected regression boundary')
        if after['outcome'] != 'fixed' or len(after['changes']['resolved']) != 2:
            raise ValueError('Repair verification failed')
        print('Packaged walkthrough passed on', target)
