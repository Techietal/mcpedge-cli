"""Build without embedding local home, registry or checkout paths in panic locations."""
import os
import subprocess
import shlex
from pathlib import Path

if __name__ == '__main__':
    env = os.environ.copy()
    # Preserve existing encoded flags and target-specific arguments containing spaces.
    flags = (env['CARGO_ENCODED_RUSTFLAGS'].split('\x1f') if 'CARGO_ENCODED_RUSTFLAGS' in env
             else shlex.split(env.get('RUSTFLAGS', '')))
    for root, label in [(Path.home(), '/home/build'), (Path.cwd(), '/source'),
                        (Path(env.get('CARGO_HOME', Path.home()/'.cargo')), '/cargo')]:
        flags.append('--remap-path-prefix=' + str(root.resolve()) + '=' + label)
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    subprocess.run(['cargo', 'build', '--release', '--locked'], env=env, check=True)
