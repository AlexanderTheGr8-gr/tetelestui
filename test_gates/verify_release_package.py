#!/usr/bin/env python3
"""Exercise the actual Linux packager using a synthetic binary and toolchain.

This checks distribution contents, not Rust compilation or release execution.
"""
import hashlib
import os
from pathlib import Path
from runpy import run_path
import subprocess
import sys
import tarfile
import tempfile
import tomllib

from verify_release_runtime import extract_archive, unpack_release

ROOT = Path(__file__).resolve().parent.parent


def executable(path, text):
    path.write_text(text, encoding='utf-8')
    path.chmod(0o755)


def members(archive, prefix):
    result = {}
    with tarfile.open(archive, 'r:gz') as tar:
        for entry in tar.getmembers():
            assert entry.name.startswith(prefix + '/'), entry.name
            relative = entry.name[len(prefix) + 1:]
            assert relative and '..' not in Path(relative).parts, entry.name
            assert not entry.issym() and not entry.islnk(), entry.name
            assert relative not in result, entry.name
            result[relative] = tar.extractfile(entry).read() if entry.isfile() else None
    return result


def verify():
    version = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']
    target = 'x86_64-unknown-linux-gnu'
    stem = f'tetelestui-{version}-{target}'
    with tempfile.TemporaryDirectory(prefix='tet-release-test-') as tmp:
        tmp = Path(tmp)
        executable(tmp / 'rustc', f'#!/bin/sh\nprintf "rustc test\\nhost: {target}\\n"\n')
        executable(tmp / 'cargo', '#!/bin/sh\nprintf "cargo test\\n"\n')
        binary = tmp / 'tetelestui'
        executable(binary, f'''#!/bin/sh
case "$1" in
    --version) echo 'tetelestui {version}' ;;
    --native-build-id) echo native-abi1-0123456789abcdef ;;
    *) exit 2 ;;
esac
''')
        env = dict(os.environ, PATH=f'{tmp}{os.pathsep}{os.environ.get("PATH", "")}')
        output = tmp / 'dist'
        args = [sys.executable, str(ROOT / 'scripts/package_release.py'),
                '--binary', str(binary), '--output', str(output)]
        subprocess.run(args, cwd=ROOT, env=env, check=True, capture_output=True)
        binary_archive = output / f'{stem}.tar.gz'
        source_stem = stem + '-plugin-source'
        source_archive = output / f'{source_stem}.tar.gz'
        metadata = output / f'{stem}.build.txt'
        checksums = output / f'{stem}.SHA256SUMS'
        assert set(output.iterdir()) == {binary_archive, source_archive, metadata, checksums}
        hashes = dict(line.split('  ', 1)[::-1] for line in checksums.read_text().splitlines())
        assert set(hashes) == {binary_archive.name, source_archive.name, metadata.name}
        for name, digest in hashes.items():
            assert hashlib.sha256((output / name).read_bytes()).hexdigest() == digest, name
        binary_members = members(binary_archive, stem)
        source_members = members(source_archive, source_stem)
        packager = run_path(str(ROOT / 'scripts/package_release.py'))
        for name in packager['LEGAL_FILES']:
            path = ROOT / name
            if path.is_file():
                assert binary_members[name] == source_members[name] == path.read_bytes(), name
        # Exercise inclusion even before a project license has been selected.
        legal_root = tmp / 'legal'
        legal_root.mkdir()
        for name in ('LICENSE', 'THIRD_PARTY_NOTICES.txt', 'private.txt'):
            (legal_root / name).write_text(name, encoding='utf-8')
        legal_archive = tmp / 'legal.tar.gz'
        with tarfile.open(legal_archive, 'w:gz') as tar:
            packager['include_legal_files'](tar, stem, legal_root)
        assert members(legal_archive, stem) == {
            name: name.encode() for name in ('LICENSE', 'THIRD_PARTY_NOTICES.txt')
        }
        assert binary_members['tetelestui'] == binary.read_bytes()
        assert binary_members['BUILD_INFO.txt'] == source_members['BUILD_INFO.txt'] == metadata.read_bytes()
        assert hashlib.sha256((ROOT / 'Cargo.lock').read_bytes()).hexdigest().encode() in metadata.read_bytes()
        assert binary_members['plugins'] is None
        for name in ('ownership_picker', 'file_manager'):
            schema = f'standalone/{name}/{name}.json'
            assert binary_members[schema] == (ROOT / schema).read_bytes()
        for name in ('examples/gallery.json', 'examples/app/user_group_path_picker.json',
                     'examples/app/user_group_path_picker_data/users.json',
                     'examples/json/rat_widget_choice.json'):
            assert binary_members[name] == (ROOT / name).read_bytes(), name
        for path in (ROOT / 'docs/offline').rglob('*'):
            if path.is_file() and not any(p in {'target', '__pycache__', '.git'} for p in path.relative_to(ROOT / 'docs/offline').parts):
                key = path.relative_to(ROOT).as_posix()
                assert binary_members[key] == source_members[key] == path.read_bytes(), key
        for name in ('Cargo.toml', 'Cargo.lock', 'build.rs', 'src/lib.rs',
                     'standalone/plugin_author_example/Cargo.toml',
                     'standalone/plugin_author_example/src/lib.rs',
                     'standalone/native_plugin_poc/build_external_fixtures.py',
                     'examples/schema_runtime_app_examples.rs'):
            assert source_members[name] == (ROOT / name).read_bytes(), name
        assert not any(name.startswith('docs/') and not name.startswith('docs/offline/') for name in binary_members)
        assert not any(name.startswith('src/') or name.startswith('standalone/plugin_author_example/') for name in binary_members)
        assert not any(name.startswith('target/') or '/target/' in name for name in source_members)
        # Verify the exact extraction path used before the production smoke test.
        extracted = tmp / 'extracted'
        extracted.mkdir()
        binary_root, source_root, actual_version, build_id = unpack_release(checksums, extracted)
        assert actual_version == f'tetelestui {version}'
        assert build_id == 'native-abi1-0123456789abcdef'
        assert os.access(binary_root / 'tetelestui', os.X_OK)
        assert (source_root / 'Cargo.lock').read_bytes() == (ROOT / 'Cargo.lock').read_bytes()
        # Corrupt metadata without updating checksums; nothing should be extracted.
        metadata.write_bytes(metadata.read_bytes() + b'corrupt')
        rejected = tmp / 'rejected'
        rejected.mkdir()
        try:
            unpack_release(checksums, rejected)
        except ValueError as error:
            assert 'checksum mismatch' in str(error), error
        else:
            raise AssertionError('Modified metadata was accepted')
        assert not list(rejected.iterdir())
        # A release archive must not contain traversals or links.
        for entry in ('../outside', f'{stem}/../outside', f'{stem}/link'):
            unsafe = tmp / 'unsafe.tar.gz'
            with tarfile.open(unsafe, 'w:gz') as tar:
                info = tarfile.TarInfo(entry)
                if entry.endswith('/link'):
                    info.type = tarfile.SYMTYPE
                    info.linkname = '../outside'
                tar.addfile(info)
            try:
                extract_archive(unsafe, rejected, stem)
            except ValueError:
                pass
            else:
                raise AssertionError(f'Unsafe archive entry accepted: {entry}')
        assert not list(rejected.iterdir())
        executable(binary, '#!/bin/sh\necho invalid-version\n')
        failed = subprocess.run(args, cwd=ROOT, env=env, capture_output=True)
        assert failed.returncode != 0 and b'fingerprint' in failed.stderr
    print('Release packaging: PASS (synthetic binary, archive contents, checksums, safe extraction and version rejection)')


if __name__ == '__main__':
    verify()
