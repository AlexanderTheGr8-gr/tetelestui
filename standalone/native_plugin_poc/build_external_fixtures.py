#!/usr/bin/env python3
"""Build the native fixtures as separate Cargo projects outside Tetelestui.

Seed each project from the host lockfile, not the historical PoC workspace
lockfile. Refuse differing dependency versions/features before loading them.
This is a build check, not a proof of Rust ABI compatibility.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
FIXTURES = ('greeting', 'greeting_clone', 'parity_probe', 'incompatible')


def cargo(manifest, *args, capture=False):
    return subprocess.run(
        ['cargo', args[0], '--manifest-path', str(manifest), *args[1:]],
        cwd=ROOT, check=True, text=True,
        stdout=subprocess.PIPE if capture else None,
    ).stdout


def dependency_graph(manifest, locked=True):
    args = ['tree', '-p', 'tetelestui', '--edges', 'normal,build',
            '--prefix', 'none', '--format', '{p}|{f}']
    if locked:
        args.append('--locked')
    output = cargo(manifest, *args, capture=True)
    # Cargo uses (*) for a subtree already shown. Compare package identity
    # and enabled feature sets, ignoring that presentation-only marker.
    return {line.removesuffix(' (*)').strip() for line in output.splitlines()
            if line.strip()}


def stage_fixture(name, destination):
    source = (ROOT / 'standalone/plugin_author_example' if name == 'author_example'
              else HERE / 'plugins' / name)
    shutil.copytree(source, destination, ignore=shutil.ignore_patterns('target', 'Cargo.lock'))
    manifest = destination / 'Cargo.toml'
    text = manifest.read_text()
    if name != 'incompatible':
        old = ('tetelestui = { path = "../.." }' if name == 'author_example'
               else 'tetelestui = { path = "../../../.." }')
        if text.count(old) != 1:
            raise RuntimeError(f'Unexpected Tetelestui dependency in {source}')
        text = text.replace(old, f'tetelestui = {{ path = {json.dumps(str(ROOT), ensure_ascii=False)} }}')
        manifest.write_text(text)
        shutil.copy2(ROOT / 'Cargo.lock', destination / 'Cargo.lock')
    return manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target-dir', required=True, type=Path)
    parser.add_argument('--release', action='store_true')
    parser.add_argument('--author-example', action='store_true',
                        help='Build only the standalone plugin-author example')
    args = parser.parse_args()
    os.environ['CARGO_TARGET_DIR'] = str(args.target_dir.resolve())
    host = dependency_graph(ROOT / 'Cargo.toml')
    with tempfile.TemporaryDirectory(prefix='tetelestui-external-fixtures-') as temporary:
        for name in (('author_example',) if args.author_example else FIXTURES):
            manifest = stage_fixture(name, Path(temporary) / name)
            if name != 'incompatible':
                # Adding this independent package to the copied lockfile is
                # allowed; changing the host's actual dependency graph is not.
                plugin = dependency_graph(manifest, locked=False)
                if host != plugin:
                    raise SystemExit(
                        f'{name}: incompatible dependency graph\n'
                        f'Host only: {sorted(host - plugin)}\n'
                        f'Plugin only: {sorted(plugin - host)}')
                build_args = ['build', '--locked']
            else:
                build_args = ['build']
            if args.release:
                build_args.append('--release')
            cargo(manifest, *build_args)
            print(f'Independently built {name}', flush=True)


if __name__ == '__main__':
    main()
