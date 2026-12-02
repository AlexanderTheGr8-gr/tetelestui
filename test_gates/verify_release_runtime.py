#!/usr/bin/env python3
"""Verify the actual Linux distribution, not the original source checkout.

Checksums and metadata are checked before running the extracted executable.
The independent author example is built using the extracted source kit.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tempfile


def sha256(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def extract_archive(archive, destination, prefix):
    import tarfile

    seen = set()
    with tarfile.open(archive, 'r:gz') as tar:
        for entry in tar:
            path = PurePosixPath(entry.name)
            if (path.is_absolute() or '..' in path.parts or not path.parts
                    or path.parts[0] != prefix or len(path.parts) < 2):
                raise ValueError(f'Unexpected release archive path: {entry.name}')
            target = destination.joinpath(*path.parts)
            if target in seen:
                raise ValueError(f'Duplicate release archive path: {entry.name}')
            seen.add(target)
            if entry.isdir():
                target.mkdir(parents=True, exist_ok=True)
            elif entry.isfile():
                target.parent.mkdir(parents=True, exist_ok=True)
                with tar.extractfile(entry) as source, target.open('xb') as output:
                    shutil.copyfileobj(source, output)
                target.chmod(entry.mode & 0o777)
            else:
                raise ValueError(f'Unsupported release archive entry: {entry.name}')
    return destination / prefix


def unpack_release(checksums, destination):
    checksums = checksums.resolve(strict=True)
    if not checksums.name.endswith('.SHA256SUMS'):
        raise ValueError('Expected a .SHA256SUMS file')
    stem = checksums.name.removesuffix('.SHA256SUMS')
    binary_name = f'{stem}.tar.gz'
    source_stem = f'{stem}-plugin-source'
    source_name = f'{source_stem}.tar.gz'
    info_name = f'{stem}.build.txt'
    expected_names = {binary_name, source_name, info_name}
    hashes = {}
    for line in checksums.read_text(encoding='utf-8').splitlines():
        digest, separator, name = line.partition('  ')
        if (not separator or name not in expected_names or name in hashes
                or not re.fullmatch(r'[0-9a-f]{64}', digest)):
            raise ValueError(f'Invalid release checksum entry: {line}')
        hashes[name] = digest
    if hashes.keys() != expected_names:
        raise ValueError('Release checksum manifest must cover both archives and build metadata')
    for name, digest in hashes.items():
        if sha256(checksums.parent / name) != digest:
            raise ValueError(f'Release checksum mismatch: {name}')

    binary_root = extract_archive(checksums.parent / binary_name, destination, stem)
    source_root = extract_archive(checksums.parent / source_name, destination, source_stem)
    metadata = (checksums.parent / info_name).read_bytes()
    if any((root / 'BUILD_INFO.txt').read_bytes() != metadata for root in (binary_root, source_root)):
        raise ValueError('Release archives do not share the published build metadata')
    lines = metadata.decode('utf-8').splitlines()
    version = next((line for line in lines if line.startswith('tetelestui ')), None)
    build_id = next((line.removeprefix('native build ID: ') for line in lines
                     if line.startswith('native build ID: ')), None)
    if (version is None or not re.fullmatch(r'native-abi1-[0-9a-f]{16}', build_id or '')
            or 'profile: release' not in lines):
        raise ValueError('Invalid release build metadata')
    if f'Cargo.lock SHA256: {sha256(source_root / "Cargo.lock")}' not in lines:
        raise ValueError('Extracted plugin source lockfile does not match the release')
    return binary_root, source_root, version, build_id


def verify_runtime(checksums, target_dir, report_dir):
    # Import the existing production PTY runner only for actual Linux execution.
    import tetelestui_verify_gate2 as gate2
    from tetelestui_verify_gate3 import cli_result_text, extract_cli_result

    report_dir = report_dir.resolve()
    report_dir.mkdir(parents=True, exist_ok=True)
    gate2.OUT = report_dir
    report = {'passed': False, 'cases': []}
    try:
        with tempfile.TemporaryDirectory(prefix='tetelestui-release-') as temporary:
            directory = Path(temporary)
            binary_root, source_root, version, build_id = unpack_release(checksums, directory)
            binary = binary_root / 'tetelestui'
            if not os.access(binary, os.X_OK):
                raise ValueError('Packaged Tetelestui is not executable')
            home = directory / 'home'
            home.mkdir()
            config = directory / 'config'
            config.mkdir()
            env = gate2.clean_cli_environment()
            env.update(HOME=str(home), XDG_CONFIG_HOME=str(config))
            for option, expected in (('--version', version), ('--native-build-id', build_id)):
                actual = subprocess.check_output([str(binary), option], cwd=binary_root,
                                                 env=env, text=True, timeout=10).strip()
                if actual != expected:
                    raise ValueError(f'Packaged binary {option}: expected {expected}, got {actual}')
            report['build_id'] = build_id
            catalog = subprocess.check_output([str(binary), '--gallery', '--list'],
                                              cwd=binary_root, env=env, text=True, timeout=10)
            for path in ('examples/B_delayed_movement.json',
                         'examples/json/rat_widget_choice.json',
                         'standalone/ownership_picker/ownership_picker.json'):
                if path not in catalog:
                    raise ValueError(f'Packaged gallery is missing {path}')
            (report_dir / 'gallery_catalog.txt').write_text(catalog, encoding='utf-8')

            # No source checkout, original binary, fixture plugin, or developer
            # environment is used to execute these packaged schemas.
            demo = binary_root / 'examples/B_delayed_movement.json'
            result = gate2.run_tui(binary, 'packaged_builtin', str(demo), (32, 100),
                                   [(1.0, 'key', b'q')], argv=[demo], cwd=binary_root,
                                   environment=env)
            report['cases'].append(result)
            terminal = (report_dir / 'packaged_builtin_terminal.log').read_bytes()
            if result['status'] != 'PASS' or cli_result_text(terminal) != '':
                result['status'] = 'FAIL'
                raise RuntimeError('Packaged built-in example did not quit silently')

            # Build with the same compiler/flags and Cargo cache as the release,
            # but with the source dependency from the extracted archive.
            # Do not replace HOME for Cargo (it needs the installed toolchain).
            build_env = dict(os.environ, CARGO_TARGET_DIR=str(target_dir.resolve()))
            author = source_root / 'standalone/plugin_author_example'
            with (report_dir / 'author_build.log').open('wb') as log:
                subprocess.run(['bash', str(author / 'build.sh'), '--release'], cwd=source_root,
                               env=build_env, stdout=log, stderr=subprocess.STDOUT, check=True)
            plugin = target_dir / 'author-plugins-release/libtetelestui_plugin_author_example.so'
            # Install only this independently built plugin into the actual
            # executable distribution, using its default plugins directory.
            shutil.copy2(plugin, binary_root / 'plugins' / plugin.name)
            schema = author / 'schema.json'
            result = gate2.run_tui(binary, 'packaged_author_plugin', str(schema), (32, 100),
                                   [(1.0, 'key', b'q')], argv=[schema], cwd=binary_root,
                                   environment=env)
            report['cases'].append(result)
            terminal = (report_dir / 'packaged_author_plugin_terminal.log').read_bytes()
            visible = re.sub(rb'[^a-z0-9]', b'', re.sub(
                rb'\x1b\[[0-?]*[ -/]*[@-~]', b'', terminal).lower())
            result['plugin_rendered'] = b'hellofromanindependentplugin' in visible
            result['actual'] = extract_cli_result(terminal)
            expected = {'result': 'author plugin rendered'}
            if (result['status'] != 'PASS' or not result['plugin_rendered']
                    or result['actual'] != expected):
                result['status'] = 'FAIL'
                raise RuntimeError('Packaged author plugin did not render and return the expected value')
            report['passed'] = True
    except Exception as error:
        report['error'] = str(error)
        raise
    finally:
        (report_dir / 'summary.json').write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(f'Extracted release and independent plugin: PASS ({report_dir})')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--checksums', required=True, type=Path)
    parser.add_argument('--target-dir', required=True, type=Path)
    parser.add_argument('--report-dir', required=True, type=Path)
    args = parser.parse_args()
    verify_runtime(args.checksums, args.target_dir.resolve(), args.report_dir)


if __name__ == '__main__':
    main()
