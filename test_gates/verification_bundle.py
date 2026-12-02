#!/usr/bin/env python3
"""One uploadable archive per verification invocation, even on test failure."""
import datetime as dt
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import traceback

ROOT = Path(__file__).resolve().parent.parent
GATES = {
    'gate1': ['bash', 'test_gates/tetelestui_verify_gate1.sh'],
    'gate2': [sys.executable, 'test_gates/tetelestui_verify_gate2.py'],
    'gate3': [sys.executable, 'test_gates/tetelestui_verify_gate3.py'],
    'level3': ['bash', 'standalone/native_plugin_poc/test_level3.sh'],
    'gate4': [sys.executable, 'test_gates/tetelestui_verify_gate4.py'],
}

# Preserve Gate 1's exclusions; also omit caches and previously generated bundles.
SOURCE_EXCLUDES = [
    './target', '*/target', '*/target/*', './.git', './node_modules', './logs',
    './.env', './.env.*', './.cargo/credentials*', '*.pem', '*.key', '*.p12',
    '*.pfx', 'id_rsa*', 'id_ed25519*', '*token*', '*secret*', '*.log',
    'tetelestui_verification_*.tar.gz', 'tetelestui_source_*.tar.gz',
    'tetelestui_tests_*.tar.gz', '*/__pycache__', '*.pyc',
]


def run_check(root, stage, name, command, env):
    print(f'\n=== {name} ===', flush=True)
    log = stage / f'{name}_console.log'
    try:
        with log.open('wb') as output:
            with subprocess.Popen(command, cwd=root, env=env, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT) as proc:
                for line in iter(proc.stdout.readline, b''):
                    output.write(line)
                    output.flush()
                    sys.stdout.buffer.write(line)
                    sys.stdout.buffer.flush()
                code = proc.wait()
    except OSError as error:
        log.write_text(str(error) + '\n', encoding='utf-8')
        code = 127
    print(f'{name}: exit={code}', flush=True)
    return code


def main(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    selection = args.pop(0) if args else 'all'
    if selection not in ('all', *GATES):
        print('Usage: verification_bundle.py [all|gate1|gate2|gate3|level3|gate4]', file=sys.stderr)
        return 2
    root = ROOT
    if selection == 'gate1' and len(args) == 2 and args[0] == '--root':
        root = Path(args[1]).resolve()
        args = []
    if selection == 'all' and args:
        print('run_tests.sh takes no arguments.', file=sys.stderr)
        return 2
    logs = root / 'logs'
    logs.mkdir(exist_ok=True)
    stamp = dt.datetime.now().strftime('%Y%m%d_%H%M%S_%f')
    dest = logs / f'tetelestui_tests_{selection}_{stamp}.tar.gz'
    # Stage under logs so the source snapshot never contains the report itself.
    # Old logs are not removed. New runs leave only their final archive.
    with tempfile.TemporaryDirectory(prefix='.verification-', dir=logs) as directory:
        stage = Path(directory)
        env = dict(os.environ, TETELESTUI_TEST_LOG_DIR=str(stage))
        results = {}
        try:
            for name in (GATES if selection == 'all' else [selection]):
                command = [*GATES[name], *args]
                if name == 'gate4' and results.get('level3', 0) != 0:
                    # A failed native build can leave an older production binary in target.
                    # Run independent CLI cases only against a fresh successful build.
                    code = run_check(root, stage, 'gate4_build',
                                     ['cargo', 'build', '--bin', 'tetelestui'], env)
                    results['gate4_build'] = code
                    if code != 0:
                        message = 'Gate 4 skipped: current production binary failed to build.\n'
                        (stage / 'gate4_console.log').write_text(message, encoding='utf-8')
                        print(message, end='', flush=True)
                        results['gate4'] = code
                        continue
                    command += ['--cli-only', '--binary', str(root / 'target/debug/tetelestui')]
                    if os.environ.get('CARGO_TARGET_DIR'):
                        command[-1] = str((root / os.environ['CARGO_TARGET_DIR'] / 'debug/tetelestui').resolve())
                results[name] = run_check(root, stage, name, command, env)
        except KeyboardInterrupt:
            results['interrupted'] = 130
        except Exception:
            (stage / 'runner_error.log').write_text(traceback.format_exc(), encoding='utf-8')
            results['runner'] = 2
        if selection in ('all', 'gate1'):
            results['source_archive'] = run_check(root, stage, 'source_archive', [
                'tar', '-czf', str(stage / 'source.tar.gz'),
                *[f'--exclude={item}' for item in SOURCE_EXCLUDES], '-C', str(root), '.'], env)
        (stage / 'summary.json').write_text(json.dumps(results, indent=2) + '\n', encoding='utf-8')
        with tarfile.open(dest, 'x:gz') as bundle:
            for item in sorted(stage.iterdir()):
                bundle.add(item, arcname=item.name)
    print('\nVerification results:')
    for name, code in results.items():
        print(f'  {name}: exit={code}')
    print(f'\nUpload this single file: {dest}')
    if selection in ('all', 'gate1'):
        print('Includes the source snapshot. Review it for private data before uploading.')
    return 1 if any(results.values()) else 0


if __name__ == '__main__':
    raise SystemExit(main())
