"""Check public registry versions only. Never send workspace names or local paths."""
import json
import tomllib
import urllib.request
from pathlib import Path


def audit(packages, fetch):
    versions = [(p['name'], p['version']) for p in packages if p.get('source') ==
                'registry+https://github.com/rust-lang/crates.io-index']
    if not versions or len(versions) != len(packages)-1:
        raise ValueError('Review changed source set before querying OSV')
    queries = [{'package': {'ecosystem': 'crates.io', 'name': name}, 'version': version}
               for name, version in versions]
    rows = fetch({'queries': queries})['results']
    if len(rows) != len(versions):
        raise ValueError('Incomplete OSV response')
    found = 0
    for (name, version), row in zip(versions, rows):
        if not isinstance(row, dict) or set(row) - {'vulns'}:
            raise ValueError('Unexpected or paginated OSV response')
        for advisory in row.get('vulns', []):
            print(name, version, advisory['id'])
            found += 1
    if found:
        raise SystemExit('Review OSV findings before packaging')
    print('OSV checked', len(versions), 'locked registry packages')


def fetch(body):
    request = urllib.request.Request('https://api.osv.dev/v1/querybatch',
                                     data=json.dumps(body).encode(),
                                     headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(request, timeout=40) as response:
        return json.load(response)


if __name__ == '__main__':
    audit(tomllib.loads(Path('Cargo.lock').read_text())['package'], fetch)
