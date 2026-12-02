#!/usr/bin/env python3
"""Tetelestui Gate 3: schema format and CLI result acceptance (stdlib only).

Run from any working directory: python3 /path/to/project/test_gates/tetelestui_verify_gate3.py
No project source files are changed. Results are saved under project_root/logs/.
"""
import datetime as dt
import importlib.util
import json
import os
import pathlib
import re
import subprocess
import sys
import traceback

BINARY = 'tetelestui'


def find_project_root():
    script_path = pathlib.Path(__file__).resolve()
    for candidate in (*script_path.parents, pathlib.Path.cwd().resolve()):
        if ((candidate / 'Cargo.toml').is_file()
                and (candidate / 'test_gates' / 'tetelestui_verify_gate2.py').is_file()):
            return candidate
    return script_path.parent.parent


ROOT = find_project_root()
STAMP = dt.datetime.now().strftime('%Y%m%d_%H%M%S')
LOGS = pathlib.Path(os.environ.get('TETELESTUI_TEST_LOG_DIR', ROOT / 'logs'))
OUT = LOGS / f'tetelestui_gate3_{STAMP}'
SCHEMA_DIR = OUT / 'schemas'
BASE_DATA = {'marker': 'original', 'count': 0}

def load_gate2():
    path = ROOT / 'test_gates' / 'tetelestui_verify_gate2.py'
    spec = importlib.util.spec_from_file_location('tetelestui_gate2_lib', path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f'Unable to load {path}')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.OUT = OUT
    return module

def make_schema(actions, extra_events=None):
    events = {'key:q': actions}
    events.update(extra_events or {})
    return {
        'id': 'gate3_root',
        'type': 'rFill',
        # The gate tests global keyboard actions. An unfocused rFill does not
        # receive targeted key events, so its handlers must use global capture.
        'global': True,
        'state': {'data': dict(BASE_DATA)},
        'on': events,
    }

def write_schemas():
    SCHEMA_DIR.mkdir(parents=True, exist_ok=True)
    baseline = make_schema([
        {'action': 'set', 'target': '$/data/marker', 'value': 'updated'},
        {'action': 'quit'},
    ])
    (SCHEMA_DIR / 'format.json').write_text(json.dumps(baseline, indent=2) + '\n', encoding='utf-8')
    (SCHEMA_DIR / 'format.yaml').write_text('''id: gate3_root
type: rFill
global: true
state:
  data:
    marker: original
    count: 0
on:
  "key:q":
    - action: set
      target: "$/data/marker"
      value: updated
    - action: quit
''', encoding='utf-8')
    (SCHEMA_DIR / 'format.hjson').write_text('''{
  # HJSON comments and omitted commas are intentional.
  id: gate3_root
  type: rFill
  global: true
  state: {
    data: {
      marker: original
      count: 0
    }
  }
  on: {
    "key:q": [
      {"action": "set", "target": "$/data/marker", "value": "updated"},
      {"action": "quit"}
    ]
  }
}
''', encoding='utf-8')
    examples = {
        'set_return.json': make_schema([
            {'action': 'set_return', 'payload': {'result': 'override', 'number': 42}},
            {'action': 'return'},
        ]),
        'quit_override.json': make_schema([
            {'action': 'set_return', 'payload': {'will': 'not appear'}},
            {'action': 'quit'},
        ]),
        'return_default.json': make_schema([
            {'action': 'return'},
        ]),
        'return.json': make_schema([
            {'action': 'return', 'payload': {'result': 'direct', 'enabled': True}},
        ]),
        'queued_event.json': make_schema([
            {'action': 'set', 'target': '$/data/marker', 'value': 'before'},
            {'action': 'emit', 'name': 'gate3_finish'},
            {'action': 'set', 'target': '$/data/marker', 'value': 'after'},
        ], {'gate3_finish': [
            {'action': 'set', 'target': '$/data/marker', 'value': 'queued'},
            {'action': 'quit'},
        ]}),
    }
    for name, schema in examples.items():
        (SCHEMA_DIR / name).write_text(json.dumps(schema, indent=2) + '\n', encoding='utf-8')
    return [
        ('json_schema', 'format.json', None),
        ('yaml_schema', 'format.yaml', None),
        ('hjson_schema', 'format.hjson', None),
        ('set_return', 'set_return.json', {'result': 'override', 'number': 42}),
        ('return', 'return.json', {'result': 'direct', 'enabled': True}),
        ('return_default', 'return_default.json', BASE_DATA),
        ('quit_ignores_override', 'quit_override.json', None),
        ('queued_named_event', 'queued_event.json', None),
    ]

def cli_result_text(output):
    """Return the text following terminal restoration, preserving null vs silence."""
    marker = b'\x1b[?1049l'
    if marker not in output:
        raise ValueError('Application did not leave alternate screen')
    tail = output.rsplit(marker, 1)[-1].decode('utf-8', errors='replace')
    return re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', tail).strip()

def extract_cli_result(output):
    """Decode JSON printed after ratatui exits its alternate screen."""
    tail = cli_result_text(output)
    if not tail:
        return None
    try:
        result, end = json.JSONDecoder().raw_decode(tail)
    except json.JSONDecodeError as err:
        raise ValueError(f'No valid JSON return value after terminal restore: {tail[:300]!r}') from err
    if tail[end:].strip():
        raise ValueError(f'Unexpected output after returned JSON: {tail[end:end+160]!r}')
    return result

def self_test():
    assert make_schema([{'action': 'quit'}])['global'] is True
    output = b'\x1b[?1049h\x1b[?1049l{\r\n  "ok": true\r\n}\r\n'
    assert extract_cli_result(output) == {'ok': True}
    assert extract_cli_result(b'\x1b[?1049h\x1b[?1049l') is None
    assert cli_result_text(b'\x1b[?1049l') == ''
    assert cli_result_text(b'\x1b[?1049lnull') == 'null'
    try:
        extract_cli_result(b'no terminal restore')
    except ValueError:
        pass
    else:
        raise AssertionError('Missing terminal restore must fail')
    print('Gate 3 output parser self-test: PASS')

def main():
    if len(sys.argv) == 2 and sys.argv[1] == '--self-test':
        self_test()
        return 0
    if not (ROOT / 'Cargo.toml').exists() or not (ROOT / 'test_gates' / 'tetelestui_verify_gate2.py').exists():
        print('ERROR: Keep Gate 2 and Gate 3 in the project test_gates/ directory.', file=sys.stderr)
        return 2
    LOGS.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(exist_ok=False)
    results = []
    try:
        cases = write_schemas()
        gate2 = load_gate2()
        cmd = ['cargo', 'build', '--locked', '--bin', BINARY]
        print('Building real TUI application ...', flush=True)
        build = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               text=True, errors='replace')
        (OUT / 'build.log').write_text(build.stdout, encoding='utf-8')
        if build.returncode:
            print(f'BUILD FAILED (exit={build.returncode})', flush=True)
        else:
            binary = gate2.cargo_binary_path()
            for name, filename, expected in cases:
                print(f'Running {name} ... ', end='', flush=True)
                try:
                    basic = gate2.run_tui(binary, name, str(SCHEMA_DIR / filename),
                                          (32, 100), [(0.9, 'key', b'q')])
                    output = (OUT / f'{name}_terminal.log').read_bytes()
                    actual = extract_cli_result(output)
                    ok = (basic['status'] == 'PASS' and actual == expected
                          and (expected is not None or cli_result_text(output) == ''))
                    basic.update(expected=expected, actual=actual,
                                 status='PASS' if ok else 'FAIL')
                except Exception as err:
                    basic = {'name': name, 'status': 'ERROR', 'error': str(err),
                             'traceback': traceback.format_exc()}
                results.append(basic)
                print(basic['status'], flush=True)
        report = {'build_exit': build.returncode,
                  'cases': results,
                  'passed': build.returncode == 0 and len(results) == len(cases)
                            and all(x['status'] == 'PASS' for x in results)}
        (OUT / 'summary.json').write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    except Exception as err:
        (OUT / 'error.txt').write_text(traceback.format_exc(), encoding='utf-8')
        report = {'passed': False, 'error': str(err)}
        (OUT / 'summary.json').write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(f'\nGate 3: {"PASS" if report["passed"] else "NEEDS REVIEW"}')
    return 0 if report['passed'] else 1

if __name__ == '__main__':
    if not os.environ.get('TETELESTUI_TEST_LOG_DIR') and sys.argv[1:] != ['--self-test']:
        from verification_bundle import main as bundle_main
        raise SystemExit(bundle_main(['gate3', *sys.argv[1:]]))
    raise SystemExit(main())
