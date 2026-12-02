#!/usr/bin/env python3
"""Create Linux release candidate archives from an already verified binary."""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parent.parent


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def include_tree(tar, path, prefix):
    for file in sorted(path.rglob('*')):
        if file.is_file() and not any(part in {'target', '__pycache__', '.git'}
                                      for part in file.relative_to(path).parts):
            tar.add(file, arcname=f'{prefix}/{file.relative_to(ROOT)}', recursive=False)


LEGAL_FILES = (
    'LICENSE', 'LICENSE.txt', 'LICENSE.md', 'LICENSE-MIT', 'LICENSE-APACHE',
    'NOTICE', 'NOTICE.txt', 'NOTICE.md',
    'THIRD_PARTY_NOTICES', 'THIRD_PARTY_NOTICES.txt', 'THIRD_PARTY_NOTICES.md',
)


def include_legal_files(tar, prefix, root=ROOT):
    # Release archives must carry the selected project license and notices.
    # They are optional until the owner chooses them; never invent a license.
    for name in LEGAL_FILES:
        path = root / name
        if path.is_symlink():
            raise ValueError(f'Release notice must be a regular file: {path}')
        if path.is_file():
            tar.add(path, arcname=f'{prefix}/{name}', recursive=False)


def checksum(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    output = args.output.resolve()
    version = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']
    toolchain = command('rustc', '-vV')
    target = re.search(r'^host: (.+)$', toolchain, re.M).group(1)
    if 'linux' not in target:
        raise SystemExit('Only native Linux release packages are currently supported')
    binary_version = command(str(binary), '--version')
    build_id = command(str(binary), '--native-build-id')
    if binary_version != f'tetelestui {version}' or not re.fullmatch(r'native-abi1-[0-9a-f]{16}', build_id):
        raise SystemExit('Binary version/build fingerprint does not match expected format')
    output.mkdir(parents=True, exist_ok=True)
    stem = f'tetelestui-{version}-{target}'
    metadata = output / f'{stem}.build.txt'
    metadata.write_text(f'{binary_version}\nnative build ID: {build_id}\nprofile: release\n'
                        f'{toolchain}\n{command("cargo", "-V")}\n'
                        f'Cargo.lock SHA256: {checksum(ROOT / "Cargo.lock")}\n', encoding='utf-8')
    binary_archive = output / f'{stem}.tar.gz'
    with tarfile.open(binary_archive, 'w:gz') as tar:
        tar.add(binary, arcname=f'{stem}/tetelestui', recursive=False)
        tar.add(metadata, arcname=f'{stem}/BUILD_INFO.txt', recursive=False)
        include_legal_files(tar, stem)
        for name in ('Project_Roadmap.txt', 'Roadmap_Based_Schema_Example.json'):
            tar.add(ROOT / name, arcname=f'{stem}/{name}', recursive=False)
        include_tree(tar, ROOT / 'docs/offline', stem)
        tar.add(ROOT / 'examples/gallery.json', arcname=f'{stem}/examples/gallery.json', recursive=False)
        for directory in ('examples/app', 'examples/json'):
            include_tree(tar, ROOT / directory, stem)
        for name in ('A_focus_groups_modal.json', 'A_focus_groups_modal_2.json', 'B_delayed_movement.json'):
            tar.add(ROOT / 'examples/demos' / name, arcname=f'{stem}/examples/{name}', recursive=False)
        for name in ('ownership_picker', 'file_manager'):
            schema = ROOT / 'standalone' / name / f'{name}.json'
            tar.add(schema, arcname=f'{stem}/standalone/{name}/{name}.json', recursive=False)
        plugins = tarfile.TarInfo(f'{stem}/plugins')
        plugins.type = tarfile.DIRTYPE
        plugins.mode = 0o755
        tar.addfile(plugins)
    source_stem = f'{stem}-plugin-source'
    source_archive = output / f'{source_stem}.tar.gz'
    with tarfile.open(source_archive, 'w:gz') as tar:
        tar.add(metadata, arcname=f'{source_stem}/BUILD_INFO.txt', recursive=False)
        include_legal_files(tar, source_stem)
        for name in ('Cargo.toml', 'Cargo.lock', 'build.rs', 'Project_Roadmap.txt',
                     'Roadmap_Based_Schema_Example.json', 'examples/schema_runtime_app_examples.rs',
                     'standalone/native_plugin_poc/build_external_fixtures.py'):
            tar.add(ROOT / name, arcname=f'{source_stem}/{name}', recursive=False)
        for name in ('src', 'docs/offline', 'standalone/plugin_author_example'):
            include_tree(tar, ROOT / name, source_stem)
    hashes = output / f'{stem}.SHA256SUMS'
    hashes.write_text(''.join(f'{checksum(path)}  {path.name}\n'
                             for path in (binary_archive, source_archive, metadata)), encoding='utf-8')
    for path in (binary_archive, source_archive, metadata, hashes):
        print(path)


if __name__ == '__main__':
    main()
