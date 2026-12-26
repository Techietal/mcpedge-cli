"""Collect upstream notices from the exact locked sources, including target crates."""
import json
import subprocess
from pathlib import Path


def notices():
    metadata = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--locked', '--format-version', '1']))
    sections = ['MCPedge third-party notices\nIncludes build and target-specific dependencies.']
    sources = [p for p in metadata['packages'] if p['source']]
    for package in sorted(sources, key=lambda p: (p['name'], p['version'])):
        root = Path(package['manifest_path']).parent
        label = package['name'] + ' ' + package['version']
        if not package['license'] or not package['source'].startswith('registry+'):
            raise ValueError('Review dependency terms for ' + label)
        sections.append('=== ' + label + ' | ' + package['license'] + ' ===')
        files = sorted(p for p in root.rglob('*') if p.is_file() and
                       p.name.lower().startswith(('license', 'licence', 'copyright',
                                                  'copying', 'notice', 'unlicense', 'authors')))
        if not any(p.parent == root and p.name.lower().startswith('license') for p in files):
            raise ValueError('Missing upstream license for ' + label)
        for path in files:
            content = path.read_text(encoding='utf-8').strip()
            if not content:
                raise ValueError('Empty notice in ' + label)
            sections.extend([path.relative_to(root).as_posix(), content])
    sysroot = subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip()
    docs = Path(sysroot) / 'share/doc/rust'
    library = (docs / 'COPYRIGHT-library.html').read_bytes()
    if not library:
        raise ValueError('Missing Rust library notices')
    result = {'THIRD-PARTY-NOTICES.txt': ('\n\n'.join(sections)+'\n').encode(),
              'rust/COPYRIGHT-library.html': library}
    for name in ['MIT.txt', 'Apache-2.0.txt']:
        result['rust/licenses/'+name] = (docs / 'licenses' / name).read_bytes()
    return result
