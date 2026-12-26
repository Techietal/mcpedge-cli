"""Run all CLI suites and package the exact native executable that passed."""
import hashlib
import platform
import os
import tomllib
from notices import notices
from onboarding import smoke
import subprocess
import sys
import zipfile
from pathlib import Path


def main():
    folder, target = sys.argv[1:]
    system = {'Darwin': 'macos', 'Linux': 'linux', 'Windows': 'windows'}[platform.system()]
    arch = {'amd64': 'x64', 'x86_64': 'x64', 'arm64': 'arm64',
            'aarch64': 'arm64'}[platform.machine().lower()]
    if target != f'{system}-{arch}':
        raise SystemExit('Runner does not match requested package')
    exe = Path(folder).resolve() / ('mcpedge.exe' if system == 'windows' else 'mcpedge')
    if os.environ.get('GITHUB_ACTIONS') == 'true':
        subprocess.run([sys.executable, 'tests/private_build.py'], check=True)
    version = subprocess.check_output([exe, '--version'], text=True).strip().split()[1]
    if f'version = "{version}"' not in Path('Cargo.toml').read_text().split('[dependencies]')[0]:
        raise SystemExit('CLI and package versions differ')
    if os.environ.get('GITHUB_ACTIONS') == 'true' and target == 'linux-x64':
        subprocess.run([sys.executable, 'tests/advisories.py'], check=True)
    subprocess.run([sys.executable, 'tests/security_reporting.py'], check=True)
    for suite in ['privacy', 'check', 'baseline', 'oauth', 'latency', 'report', 'diagnose', 'performance', 'verification', 'protocol', 'access']:
        args = ['tests/archive'] if suite == 'check' else []
        subprocess.run([sys.executable, f'tests/{suite}.py', exe, *args], check=True)
    package_binary(exe, version, target)


def package_binary(exe, version, target):
    binary = exe.read_bytes()
    home = str(Path.home())
    paths = [home, home.replace(chr(92), '/'), str(Path.cwd())]
    for path in paths:
        for encoding in ('utf-8', 'utf-16-le'):
            if len(path) > 3 and path.encode(encoding) in binary:
                raise ValueError('Local path in binary. Rebuild with tests/private_build.py')
    legal = notices()
    manifest = tomllib.loads(Path('Cargo.toml').read_text(encoding='utf-8'))['package']
    security = Path('SECURITY.md').read_bytes()
    if not security.strip():
        raise ValueError('Missing security reporting instructions')
    legal['LICENSE'] = Path('LICENSE').read_bytes()
    if manifest.get('license') != 'MIT' or b'Copyright (c) 2026 Techietal' not in legal['LICENSE']:
        raise ValueError('Review project license before packaging')
    out = Path('dist')
    out.mkdir(exist_ok=True)
    package = out / f'mcpedge-{version}-{target}.zip'
    with zipfile.ZipFile(package, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr(zipfile.ZipInfo.from_file(exe, exe.name), binary,
                   compress_type=zipfile.ZIP_DEFLATED)
        z.writestr('SECURITY.md', security)
        for name, data in legal.items():
            z.writestr(name, data)
        z.write('QUICKSTART.md', 'README.md')
        for name in ['CHANGELOG.md', 'Cargo.lock']:
            z.write(name)
        for name in ('batch', 'direct', 'fixed', 'opaque', 'partial', 'result', 'shift'):
            z.write(Path('examples') / (name + '.jsonl'))
        for name in ('access.toml', 'availability.toml', 'challenge.toml', 'performance.toml',
                     'full.json', 'policy.json', 'reduced.json'):
            z.write(Path('examples/contracts') / name)
    with zipfile.ZipFile(package) as z:
        for name, data in legal.items():
            if z.read(name) != data:
                raise ValueError('Archive notice mismatch')
        if z.read('SECURITY.md') != security:
            raise ValueError('Security policy mismatch')
        if z.testzip() or z.read(exe.name) != exe.read_bytes():
            raise SystemExit('Archive verification failed')
    digest = hashlib.sha256(package.read_bytes()).hexdigest()
    package.with_suffix('.zip.sha256').write_bytes(f'{digest}  {package.name}\n'.encode())
    smoke(package, target, version)
    print(package, digest)


if __name__ == '__main__':
    main()
