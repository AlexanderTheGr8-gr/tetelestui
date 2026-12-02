#!/usr/bin/env python3
"""Gate 4: production CLI invocation and real native-plugin discovery (Linux).

Run standalone/native_plugin_poc/test_level3.sh first. Every case uses an
isolated working directory, configuration directory and executable copy.
No user schemas, plugins, data or debug logs are modified.
"""
import argparse
import datetime as dt
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import traceback

import tetelestui_verify_gate2 as gate2
from tetelestui_verify_gate3 import cli_result_text, extract_cli_result

ROOT = gate2.ROOT
LOGS = Path(os.environ.get('TETELESTUI_TEST_LOG_DIR', ROOT / 'logs'))


def schema(marker, *, plugin=False, quit_only=False):
    return {
        'id': 'cli_root', 'type': 'xGreeting' if plugin else 'rFill',
        'global': True,
        'props': {'message': 'NativeDiscoveryMarker'} if plugin else {},
        'state': {'data': {'marker': marker}},
        'on': {'key:q': {'action': 'quit' if quit_only else 'return'}},
    }


def write_schema(path, marker, *, plugin=False, quit_only=False):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(schema(marker, plugin=plugin, quit_only=quit_only)),
                    encoding='utf-8')
    return path


def link_or_copy(source, dest):
    # Hard links save space; unlike symbolic links, the test binary's path
    # resolves to the isolated directory for executable-adjacent discovery.
    try:
        os.link(source, dest)
    except OSError:
        shutil.copy2(source, dest)


class CliGate:
    def __init__(self, sandbox, output, source_binary, plugins):
        self.sandbox = sandbox
        self.output = output
        self.plugins = plugins
        self.results = []
        self.bin_dir = sandbox / 'bin'
        self.bin_dir.mkdir()
        self.binary = self.bin_dir / 'tetelestui'
        link_or_copy(source_binary, self.binary)

    def case(self, name):
        directory = self.sandbox / name
        directory.mkdir()
        home = directory / 'home'
        home.mkdir()
        config = directory / 'config'
        config.mkdir()
        env = gate2.clean_cli_environment()
        env.update(HOME=str(home), XDG_CONFIG_HOME=str(config))
        return directory, env

    def record(self, result):
        self.results.append(result)
        print(f'{result["name"]}: {result["status"]}', flush=True)

    def interactive(self, name, cwd, env, argv, expected, *, outfile=None,
                    expect_plugin=False):
        try:
            result = gate2.run_tui(self.binary, name, name, (32, 100),
                                   [(1.0, 'key', b'q')], argv=argv,
                                   cwd=cwd, environment=env)
            terminal = (self.output / f'{name}_terminal.log').read_bytes()
            stdout_result = extract_cli_result(terminal)
            expected_result = {'marker': expected} if expected is not None else None
            if outfile is None:
                actual = stdout_result
                output_ok = actual == expected_result and (
                    expected is not None or cli_result_text(terminal) == '')
            else:
                raw = outfile.read_text(encoding='utf-8')
                actual = json.loads(raw) if raw else None
                output_ok = (cli_result_text(terminal) == '' and actual == expected_result
                             and (expected is not None or raw == ''))
            normalized = re.sub(rb'[^a-z0-9]', b'', re.sub(
                rb'\x1b\[[0-?]*[ -/]*[@-~]', b'', terminal).lower())
            plugin_ok = not expect_plugin or b'nativediscoverymarker' in normalized
            ok = result['status'] == 'PASS' and output_ok and plugin_ok
            result.update(expected=expected_result, actual=actual,
                          output_ok=output_ok, plugin_rendered=plugin_ok if expect_plugin else None,
                          status='PASS' if ok else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def rejected(self, name, cwd, env, argv, diagnostic):
        try:
            completed = subprocess.run([str(self.binary), *map(str, argv)], cwd=cwd,
                                       env=env, stdout=subprocess.PIPE,
                                       stderr=subprocess.STDOUT, timeout=10)
            output = completed.stdout.decode('utf-8', errors='replace')
            (self.output / f'{name}_terminal.log').write_text(output, encoding='utf-8')
            ok = (completed.returncode != 0 and diagnostic in output
                  and b'\x1b[?1049h' not in completed.stdout)
            result = {'name': name, 'status': 'PASS' if ok else 'FAIL',
                      'exit_code': completed.returncode, 'expected_diagnostic': diagnostic}
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def informational(self, name, option, expected):
        cwd, env = self.case(name)
        try:
            completed = subprocess.run([str(self.binary), option], cwd=cwd, env=env,
                                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                       timeout=10)
            output = completed.stdout.decode('utf-8', errors='replace')
            (self.output / f'{name}_terminal.log').write_text(output, encoding='utf-8')
            ok = (completed.returncode == 0 and expected in output
                  and b'\x1b[?1049h' not in completed.stdout)
            result = {'name': name, 'status': 'PASS' if ok else 'FAIL',
                      'exit_code': completed.returncode}
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def os_worker_case(self, name, allowed, permissions=None):
        cwd, env = self.case(name)
        target = cwd / 'fixture.txt'
        result_file = cwd / 'result.json'
        app = cwd / 'tetelestui.json'
        value = {
            'type': 'rParagraph', 'id': 'root', 'props': {'text': 'Worker test'},
            'state': {'data': {}},
            'on_global': {
                'app.ready': [
                    {'$fs.overwrite': {'path': str(target), 'text': 'A',
                                       'result': '$/data/first', 'on_error': 'continue'}},
                    {'$fs.write': {'path': str(target), 'text': 'B',
                                   'result': '$/data/second', 'on_error': 'continue'}},
                    'return'
                ],
                'key:escape': 'quit'
            }
        }
        if permissions is not None:
            value['app'] = {'permissions': permissions}
        app.write_text(json.dumps(value), encoding='utf-8')
        try:
            # No keypress: the worker must resume the action sequence itself.
            result = gate2.run_tui(self.binary, name, name, (20, 80), [],
                                   argv=[f'--out={result_file}'], cwd=cwd,
                                   environment=env, require_debug=False)
            if result['status'] != 'PASS':
                self.record(result)
                return
            actual = json.loads(result_file.read_text(encoding='utf-8'))
            correct = (actual['first']['ok'] is allowed and
                       actual['second']['ok'] is allowed and
                       (target.read_text(encoding='utf-8') == 'AB' if allowed else not target.exists()))
            result.update(actual=actual, status='PASS' if result['status'] == 'PASS' and correct else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def os_live_progress_case(self):
        name = 'os_live_progress'
        cwd, env = self.case(name)
        result_file = cwd / 'result.json'
        value = {
            'type': 'rParagraph', 'id': 'root', 'props': {'text': 'Live progress test'},
            'app': {'permissions': ['$process.run']},
            'state': {'data': {'saw_live': False}},
            'on_global': {
                'app.ready': [
                    {'$process.run': {
                        'program': sys.executable,
                        'args': ['-c', "import time,sys; print('first', flush=True); time.sleep(1.5); print('second', file=sys.stderr, flush=True)"],
                        'stream': True, 'job': 'stream', 'result': '$/data/result',
                        'on_error': 'continue'
                    }},
                    'return'
                ],
                'job.progress': {'$if': [
                    {'$and': [
                        {'$eq': ['$/runtime/jobs/stream/status', 'running']},
                        {'$eq': ['$/runtime/jobs/stream/progress/stdout_tail', 'first\n']}
                    ]},
                    {'action': 'set', 'target': '$/data/saw_live', 'value': True},
                    None
                ]}
            }
        }
        (cwd / 'tetelestui.json').write_text(json.dumps(value), encoding='utf-8')
        try:
            result = gate2.run_tui(self.binary, name, name, (20, 80), [],
                                   argv=[f'--out={result_file}'], cwd=cwd,
                                   environment=env, require_debug=False)
            if result['status'] != 'PASS':
                self.record(result)
                return
            actual = json.loads(result_file.read_text(encoding='utf-8'))
            correct = (actual['saw_live'] is True and actual['result']['ok'] is True
                       and actual['result']['data']['stdout'] == 'first\n'
                       and actual['result']['data']['stderr'] == 'second\n'
                       and actual['result']['progress']['stdout_bytes'] == 6)
            result.update(actual=actual, status='PASS' if result['status'] == 'PASS' and correct else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def example_gallery_case(self):
        name = 'example_gallery'
        cwd, env = self.case(name)
        root = cwd / 'gallery'
        apps = root / 'examples/app'
        apps.mkdir(parents=True)
        shutil.copy2(ROOT / 'examples/gallery.json', root / 'examples/gallery.json')
        for filename, marker in [('a.json', 'GalleryFirstDemo'), ('b.json', 'GallerySecondDemo')]:
            (apps / filename).write_text(json.dumps({
                'type': 'rParagraph', 'id': 'demo', 'props': {'text': marker},
                'on_global': {'key:q': 'quit'},
            }), encoding='utf-8')
        # Data files and backup copies must not be catalog entries.
        (apps / 'a.backup.json').write_text('{}', encoding='utf-8')
        (apps / 'data').mkdir()
        (apps / 'data/items.json').write_text('[]', encoding='utf-8')
        try:
            listing = subprocess.check_output(
                [str(self.binary), '--gallery', str(root), '--list'], cwd=cwd,
                env=env, text=True, timeout=10).splitlines()
            assert len(listing) == 2 and 'a.json' in listing[0] and 'b.json' in listing[1], listing
            result = gate2.run_tui(
                self.binary, name, str(root), (25, 100),
                [(1.0, 'key', b'\r'), (2.0, 'key', b'q'),
                 (3.0, 'key', b'\x1b[B'), (4.0, 'key', b'\r'),
                 (5.0, 'key', b'\x1b[24~'), (6.0, 'key', b'q')],
                argv=['--gallery', root], cwd=cwd, environment=env,
                require_debug=False, append_debug=False)
            terminal = (self.output / f'{name}_terminal.log').read_bytes()
            normalized = re.sub(rb'[^a-z0-9]', b'', re.sub(
                rb'\x1b\[[0-?]*[ -/]*[@-~]', b'', terminal).lower())
            first = b'galleryfirstdemo' in normalized
            second = b'galleryseconddemo' in normalized
            # The gallery is shown initially and after both demos. No child
            # return payload is printed when the gallery itself exits.
            gallery_visits = normalized.count(b'tetelestuiexamplegallery')
            ok = (result['status'] == 'PASS' and first and second
                  and gallery_visits >= 3 and cli_result_text(terminal) == '')
            result.update(first_demo=first, second_demo=second, gallery_visits=gallery_visits,
                          catalog=listing, status='PASS' if ok else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def ownership_picker_case(self):
        name = 'ownership_picker_single_schema'
        cwd, env = self.case(name)
        # Both selected values initially mean Don't change. Acknowledge the
        # empty mismatch list without calling chown or opening the table.
        fixture = cwd / 'fixture.txt'
        fixture.write_text('unchanged', encoding='utf-8')
        before = fixture.stat()
        schema_path = ROOT / 'standalone/ownership_picker/ownership_picker.json'
        result_file = cwd.parent / 'ownership_picker_result.json'

        def state_is(screen, ready):
            def observed(debug_path):
                if not debug_path.exists():
                    return False
                for line in reversed(debug_path.read_text(encoding='utf-8', errors='replace').splitlines()):
                    if not line.startswith('{'):
                        continue
                    try:
                        widgets = json.loads(line).get('widgets', {})
                    except json.JSONDecodeError:
                        continue
                    return widgets.get('screen') == screen and widgets.get('ready') == ready
                return False
            return observed

        try:
            result = gate2.run_tui(self.binary, name, str(schema_path), (25, 160),
                                   [(0.8, 'wait', state_is('ownership', True)),
                                    (1.0, 'key', b'\r'),
                                    (1.5, 'wait', state_is('notice', False)),
                                    (2.5, 'key', b'\r')],
                                   argv=[schema_path, f'--out={result_file}'], cwd=cwd,
                                   environment=env)
            raw = result_file.read_text(encoding='utf-8')
            # This standalone utility quits without producing JSON. Its final
            # debug snapshot still permits checking that no mutation ran.
            debug_path = self.output / f'{name}_debug.log'
            snapshots = []
            for line in debug_path.read_text(encoding='utf-8').splitlines():
                if line.startswith('{'):
                    try:
                        snapshots.append(json.loads(line))
                    except json.JSONDecodeError:
                        # The debug writer can truncate very large snapshots.
                        continue
            actual = snapshots[-1]['widgets']['picker']
            after = fixture.stat()
            correct = (raw == '' and actual['user']['id'] is None and actual['group']['id'] is None
                       and actual['selected_paths'] == [] and actual['result'] is None
                       and snapshots[-1]['data'] == {}
                       and snapshots[-1]['widgets']['screen'] == 'notice'
                       and snapshots[-1]['widgets']['message'] == 'No files need an ownership change.'
                       and 'user' in result['focus_ids'] and 'acknowledge' in result['focus_ids']
                       and 'paths_table' not in result['focus_ids']
                       and (before.st_uid, before.st_gid) == (after.st_uid, after.st_gid)
                       and fixture.read_text(encoding='utf-8') == 'unchanged')
            result.update(actual=actual, status='PASS' if result['status'] == 'PASS' and correct else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def file_manager_case(self):
        name = 'file_manager_single_schema'
        cwd, env = self.case(name)
        # The browsed directory contains exactly one child and the child
        # contains exactly one file. Destinations, logs and output stay outside
        # the browsed tree, so each selection is deterministic.
        root = cwd / 'browser'
        source = root / 'source'
        source.mkdir(parents=True)
        payload = b'file manager fixture\n'
        (source / 'original.txt').write_bytes(payload)
        copy_target = cwd / 'copy-target'
        move_target = cwd / 'move-target'
        copy_target.mkdir()
        move_target.mkdir()
        schema_path = ROOT / 'standalone/file_manager/file_manager.json'
        result_file = cwd / 'result.json'
        # Exercise the shipped schema without editing its nodes or actions.
        # Synchronize with debug snapshots between dependent steps: typing a
        # long destination and processing each render can exceed a fixed delay.
        def state_is(*, data=None, widgets=None):
            def ready(debug_path):
                if not debug_path.exists():
                    return False
                for line in reversed(debug_path.read_text(encoding='utf-8', errors='replace').splitlines()):
                    if not line.startswith('{'):
                        continue
                    try:
                        snapshot = json.loads(line)
                    except json.JSONDecodeError:
                        continue
                    return all(snapshot.get(section, {}).get(key) == value
                               for section, expected in (('data', data), ('widgets', widgets))
                               for key, value in (expected or {}).items())
                return False
            return ready

        def browse(path):
            return state_is(data={'path': str(path)}, widgets={'screen': 'browse', 'busy': False})

        def command(operation):
            return state_is(widgets={'operation': operation, 'screen': 'command', 'busy': False})

        def completed(operation):
            return state_is(widgets={'operation': operation, 'screen': 'browse', 'busy': False,
                                     'message': 'Operation completed.'})

        schedule = [
            (1.8, 'wait', browse(root)),
            (2.0, 'key', b'\r'),                  # Open source.
            (2.2, 'wait', browse(source)),
            (3.8, 'key', b'\x1b[18~'),            # F7: parent.
            (4.0, 'wait', browse(root)),
            (5.2, 'key', b'\r'),                  # Reopen source.
            (5.4, 'wait', browse(source)),
            (6.6, 'key', b' '),
            (7.0, 'key', b'\x1b[12~'),            # F2: rename.
            (7.2, 'wait', command('rename')),
            (7.5, 'key', b'renamed.txt'),
            (7.8, 'wait', state_is(data={'argument': 'renamed.txt'})),
            (8.1, 'key', b'\r'),
            (8.3, 'wait', completed('rename')),
            (9.6, 'key', b' '),
            (10.0, 'key', b'\x1b[13~'),           # F3: copy.
            (10.2, 'wait', command('copy')),
            (10.5, 'key', os.fsencode(copy_target)),
            (10.8, 'wait', state_is(data={'argument': str(copy_target)})),
            (11.4, 'key', b'\r'),
            (11.6, 'wait', completed('copy')),
            (12.9, 'key', b' '),
            (13.3, 'key', b'\x1b[19~'),           # F8: delete, then cancel.
            (13.5, 'wait', command('delete')),
            (13.8, 'key', b'\x1b'),
            (14.0, 'wait', browse(source)),
            (14.4, 'key', b'\x1b[14~'),           # F4: move remaining selection.
            (14.6, 'wait', command('move')),
            (14.9, 'key', os.fsencode(move_target)),
            (15.2, 'wait', state_is(data={'argument': str(move_target)})),
            (15.8, 'key', b'\r'),
            (16.0, 'wait', completed('move')),
            (17.3, 'key', b'\x1b[17~'),           # F6: mkdir.
            (17.5, 'wait', command('mkdir')),
            (17.8, 'key', b'remove-me'),
            (18.0, 'wait', state_is(data={'argument': 'remove-me'})),
            (18.3, 'key', b'\r'),
            (18.5, 'wait', completed('mkdir')),
            (19.8, 'key', b' '),
            (20.2, 'key', b'\x1b[19~'),           # F8: delete empty directory.
            (20.4, 'wait', command('delete')),
            (20.7, 'key', b'\r'),
            (20.9, 'wait', completed('delete')),
            (22.2, 'key', b'\x1b[17~'),           # F6: persistent mkdir.
            (22.4, 'wait', command('mkdir')),
            (22.7, 'key', b'created'),
            (22.9, 'wait', state_is(data={'argument': 'created'})),
            (23.2, 'key', b'\r'),
            (23.4, 'wait', completed('mkdir')),
            (24.7, 'key', b'\x1b[18~'),           # F7: parent.
            (24.9, 'wait', browse(root)),
            (26.2, 'key', b'\x1b'),               # Silent quit.
        ]
        try:
            result = gate2.run_tui(self.binary, name, str(schema_path), (30, 150),
                                   schedule, argv=[schema_path, f'--out={result_file}'],
                                   cwd=root, environment=env)
            if result['status'] != 'PASS':
                self.record(result)
                return
            snapshots = []
            debug_path = self.output / f'{name}_debug.log'
            for line in debug_path.read_text(encoding='utf-8').splitlines():
                if line.startswith('{'):
                    try:
                        snapshots.append(json.loads(line))
                    except json.JSONDecodeError:
                        continue
            completed = []
            completed_jobs = set()
            paths = []
            cancelled_delete = False
            pending_delete = False
            for snapshot in snapshots:
                widgets = snapshot['widgets']
                data = snapshot['data']
                path = data.get('path')
                if path and (not paths or paths[-1] != path):
                    paths.append(path)
                operation = widgets.get('operation')
                operation_result = widgets.get('result') or {}
                job = operation_result.get('job')
                if (widgets.get('message') == 'Operation completed.'
                        and widgets.get('screen') == 'browse' and not widgets.get('busy')
                        and operation_result.get('ok') is True
                        and operation_result.get('operation') == f'fs.{operation}'
                        and job is not None and job not in completed_jobs):
                    completed.append(operation)
                    completed_jobs.add(job)
                if (widgets.get('screen') == 'command' and widgets.get('operation') == 'delete'
                        and data.get('selected') == [str(source / 'renamed.txt')]):
                    pending_delete = True
                if (pending_delete and widgets.get('screen') == 'browse'
                        and data.get('selected') == [str(source / 'renamed.txt')]
                        and widgets.get('operation') == 'delete'
                        and not widgets.get('busy')):
                    cancelled_delete = True
            expected_paths = [str(root), str(source), str(root), str(source), str(root)]
            actual_paths = [p for p in paths if p != '.']
            correct = (result_file.read_bytes() == b''
                       and actual_paths == expected_paths
                       and completed == ['rename', 'copy', 'move', 'mkdir', 'delete', 'mkdir']
                       and cancelled_delete
                       and {'files_table', 'command_argument'} <= set(result['focus_ids'])
                       and (copy_target / 'renamed.txt').read_bytes() == payload
                       and (move_target / 'renamed.txt').read_bytes() == payload
                       and sorted(p.name for p in source.iterdir()) == ['created']
                       and (source / 'created').is_dir())
            result.update(actual={'completed': completed, 'paths': actual_paths,
                                  'cancelled_delete': cancelled_delete},
                          status='PASS' if correct else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def zip_worker_case(self):
        name = 'zip_worker_round_trip'
        cwd, env = self.case(name)
        fixture = cwd / 'fixture.bin'
        payload = bytes(range(256)) * 1000
        fixture.write_bytes(payload)
        result_file = cwd / 'result.json'
        schema_path = cwd / 'tetelestui.json'
        value = {
            'type': 'rParagraph', 'id': 'root', 'props': {'text': 'ZIP worker'},
            'app': {'permissions': ['$archive.create', '$archive.list', '$archive.extract']},
            'on_global': {'app.ready': [
                {'$archive.create': {'from': str(fixture), 'to': 'out.zip', 'result': '$/data/create'}},
                {'$archive.list': {'path': 'out.zip', 'into': '$/data/entries'}},
                {'$archive.extract': {'path': 'out.zip', 'to': 'restored', 'result': '$/data/extract'}},
                'return'
            ], 'key:escape': 'quit'}
        }
        schema_path.write_text(json.dumps(value), encoding='utf-8')
        try:
            import zipfile
            result = gate2.run_tui(self.binary, name, name, (20, 80), [],
                                   argv=[f'--out={result_file}'], cwd=cwd,
                                   environment=env, require_debug=False)
            if result['status'] != 'PASS':
                self.record(result)
                return
            actual = json.loads(result_file.read_text(encoding='utf-8'))
            with zipfile.ZipFile(cwd / 'out.zip') as archive:
                external_ok = archive.testzip() is None and archive.read('fixture.bin') == payload
            correct = (actual['create']['ok'] is True and actual['extract']['ok'] is True
                       and actual['entries'] == [{'path': 'fixture.bin', 'kind': 'file', 'size': len(payload)}]
                       and (cwd / 'restored/fixture.bin').read_bytes() == payload and external_ok)
            result.update(actual=actual, status='PASS' if result['status'] == 'PASS' and correct else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def foreground_case(self, mode):
        name = f'foreground_{mode}'
        cwd, env = self.case(name)
        result_file = cwd / 'result.json'
        child_input = cwd / 'child-input.txt'
        if mode == 'input':
            # Leave the terminal in raw mode deliberately. Tetelestui must
            # restore its original baseline before entering its own raw mode.
            script = ("import sys, tty; from pathlib import Path; "
                      "print('CHILD READY', flush=True); "
                      "Path(sys.argv[1]).write_text(sys.stdin.readline()); tty.setraw(0)")
            program, args = sys.executable, ['-c', script, str(child_input)]
            schedule = [(0.8, 'key', b'\x1b[12~'), (2.0, 'key', b'Hello foreground\n'), (3.4, 'key', b'q')]
        elif mode == 'interrupt':
            program, args = 'sleep', ['10']
            schedule = [(0.8, 'key', b'\x1b[12~'), (2.0, 'key', b'\x03'), (3.4, 'key', b'q')]
        else:
            program, args = str(cwd / 'missing-program'), []
            schedule = [(0.8, 'key', b'\x1b[12~'), (2.0, 'key', b'q')]
        value = {
            'type': 'rParagraph', 'id': 'root', 'props': {'text': '$/widgets/message'},
            'app': {'permissions': ['$process.interactive']},
            'state': {'widgets': {'message': 'Before foreground'}},
            'on_global': {
                'key:f2': [
                    {'$process.interactive': {'program': program, 'args': args,
                                               'timeout_ms': 5000, 'result': '$/data/child', 'on_error': 'continue'}},
                    {'action': 'set', 'target': '$/widgets/message', 'value': 'Resumed foreground'},
                    {'action': 'set', 'target': '$/data/resumed', 'value': True}
                ],
                'key:q': 'return', 'key:escape': 'quit'
            }
        }
        (cwd / 'tetelestui.json').write_text(json.dumps(value), encoding='utf-8')
        try:
            result = gate2.run_tui(self.binary, name, name, (24, 80), schedule,
                                   argv=[f'--out={result_file}'], cwd=cwd, environment=env)
            if result['status'] != 'PASS':
                self.record(result)
                return
            actual = json.loads(result_file.read_text(encoding='utf-8'))
            terminal = (self.output / f'{name}_terminal.log').read_bytes()
            restored = terminal.count(b'\x1b[?1049h') >= 2 and terminal.count(b'\x1b[?1049l') >= 2
            child = actual['child']
            if mode == 'input':
                correct = child['ok'] is True and child['data']['exit_code'] == 0 and child_input.read_text() == 'Hello foreground\n'
            elif mode == 'interrupt':
                correct = child['ok'] is False and child['data']['signal'] == 2
            else:
                correct = child['ok'] is False and child['errors'][0]['code'] == 'operation_failed'
            correct = correct and actual['resumed'] is True and restored
            result.update(actual=actual, terminal_restored=restored,
                          status='PASS' if result['status'] == 'PASS' and correct else 'FAIL')
        except Exception as error:
            result = {'name': name, 'status': 'ERROR', 'error': str(error),
                      'traceback': traceback.format_exc()}
        self.record(result)

    def run(self, *, cli_only=False):
        self.informational('version', '--version', 'tetelestui ')
        self.informational('build_id', '--native-build-id', 'native-abi1-')
        self.informational('help', '--help', 'Usage: tetelestui')
        # Schema-path argument wins over both environment sources.
        cwd, env = self.case('argument_precedence')
        explicit = write_schema(cwd / 'explicit.json', 'argument')
        env['TETELESTUI_SCHEMA_PATH'] = str(write_schema(cwd / 'env.json', 'path'))
        env['TETELESTUI_SCHEMA'] = json.dumps(schema('inline'))
        self.interactive('argument_precedence', cwd, env, [explicit], 'argument')

        cwd, env = self.case('environment_path')
        env['TETELESTUI_SCHEMA_PATH'] = str(write_schema(cwd / 'schema.yml', 'path'))
        env['TETELESTUI_SCHEMA'] = json.dumps(schema('inline'))
        self.interactive('environment_path', cwd, env, [], 'path')

        for format_name, source in (
            ('json', json.dumps(schema('json'))),
            ('hjson', '{\n # comment\n' + json.dumps(schema('hjson'))[1:]),
            ('yaml', '---\nid: cli_root\ntype: rFill\nglobal: true\n'
                     'state:\n  data:\n    marker: yaml\non:\n  "key:q": return\n'),
        ):
            name = f'inline_{format_name}'
            cwd, env = self.case(name)
            env['TETELESTUI_SCHEMA'] = source
            self.interactive(name, cwd, env, [], format_name)

        cwd, env = self.case('inline_absolute_data')
        data_path = cwd / 'data.json'
        data_path.write_text('"imported"', encoding='utf-8')
        value = schema('not imported')
        value['data_files'] = {'$/data/marker': str(data_path)}
        env['TETELESTUI_SCHEMA'] = json.dumps(value)
        self.interactive('inline_absolute_data', cwd, env, [], 'imported')

        cwd, env = self.case('inline_relative_data_rejected')
        value = schema('relative')
        value['data_files'] = {'$/data/marker': 'data.json'}
        env['TETELESTUI_SCHEMA'] = json.dumps(value)
        self.rejected('inline_relative_data_rejected', cwd, env, [], 'requires an absolute path')

        cwd, env = self.case('cwd_schema_precedence')
        write_schema(cwd / 'schema.json', 'fallback')
        write_schema(cwd / 'tetelestui.json', 'cwd')
        write_schema(Path(env['XDG_CONFIG_HOME']) / 'tetelestui' / 'tetelestui.json', 'config')
        self.interactive('cwd_schema_precedence', cwd, env, [], 'cwd')

        cwd, env = self.case('cwd_other_format')
        write_schema(cwd / 'schema.hjson', 'cwd_hjson')
        self.interactive('cwd_other_format', cwd, env, [], 'cwd_hjson')

        cwd, env = self.case('xdg_schema')
        write_schema(Path(env['XDG_CONFIG_HOME']) / 'tetelestui' / 'schema.yaml', 'xdg')
        self.interactive('xdg_schema', cwd, env, [], 'xdg')

        cwd, env = self.case('home_schema')
        env.pop('XDG_CONFIG_HOME')
        write_schema(Path(env['HOME']) / '.config' / 'tetelestui' / 'schema.json', 'home')
        self.interactive('home_schema', cwd, env, [], 'home')

        cwd, env = self.case('executable_schema')
        exe_schema = write_schema(self.bin_dir / 'schema.json', 'executable')
        try:
            self.interactive('executable_schema', cwd, env, [], 'executable')
        finally:
            exe_schema.unlink()

        cwd, env = self.case('missing_schema')
        self.rejected('missing_schema', cwd, env, [], 'No schema found')

        cwd, env = self.case('invalid_explicit_no_fallback')
        write_schema(cwd / 'tetelestui.json', 'must not run')
        invalid = cwd / 'invalid.json'
        invalid.write_text('{not valid JSON', encoding='utf-8')
        self.rejected('invalid_explicit_no_fallback', cwd, env, [invalid], 'failed to parse schema JSON')

        cwd, env = self.case('output_return')
        path = write_schema(cwd / 'app.json', 'file')
        out = cwd / 'output.json'
        out.write_text('old content', encoding='utf-8')
        self.interactive('output_return', cwd, env, [path, '--out', out], 'file', outfile=out)

        cwd, env = self.case('output_quit')
        path = write_schema(cwd / 'app.json', 'never returned', quit_only=True)
        out = cwd / 'output.json'
        out.write_text('old content', encoding='utf-8')
        self.interactive('output_quit', cwd, env, [path, f'--out={out}'], None, outfile=out)

        self.os_worker_case('os_worker_default_denied', False)
        self.os_worker_case('os_worker_allowed', True, ['all'])
        self.os_worker_case('os_worker_explicit_allowlist', True, ['$fs.overwrite', '$fs.write'])
        self.os_worker_case('os_worker_denied', False, ['read'])
        self.os_live_progress_case()
        self.example_gallery_case()
        self.ownership_picker_case()
        self.file_manager_case()
        self.zip_worker_case()
        for mode in ('input', 'interrupt', 'launch_failure'):
            self.foreground_case(mode)

        if cli_only:
            return

        # Test actual widget rendering, not merely that a directory was read.
        cwd, env = self.case('plugins_argument_precedence')
        path = write_schema(cwd / 'app.json', 'cli_plugins', plugin=True)
        env['TETELESTUI_PLUGINS_DIR'] = str(cwd / 'does-not-exist')
        self.interactive('plugins_argument_precedence', cwd, env,
                         [path, '--plugins-dir', self.plugins], 'cli_plugins', expect_plugin=True)

        cwd, env = self.case('plugins_environment_precedence')
        path = write_schema(cwd / 'app.json', 'env_plugins', plugin=True)
        (cwd / 'plugins').mkdir()
        (cwd / 'plugins' / 'invalid.so').write_bytes(b'invalid library')
        env['TETELESTUI_PLUGINS_DIR'] = str(self.plugins)
        self.interactive('plugins_environment_precedence', cwd, env, [path],
                         'env_plugins', expect_plugin=True)

        cwd, env = self.case('plugins_default')
        path = write_schema(cwd / 'app.json', 'cwd_plugins', plugin=True)
        (cwd / 'plugins').mkdir()
        greeting = self.plugins / 'libtetelestui_plugin_greeting.so'
        link_or_copy(greeting, cwd / 'plugins' / greeting.name)
        self.interactive('plugins_default', cwd, env, [path], 'cwd_plugins', expect_plugin=True)

        cwd, env = self.case('plugins_missing_explicit')
        path = write_schema(cwd / 'app.json', 'must not run')
        env['TETELESTUI_PLUGINS_DIR'] = str(self.plugins)
        self.rejected('plugins_missing_explicit', cwd, env,
                      [path, f'--plugins-dir={cwd / "missing"}'], 'cannot read plugins directory')

        cwd, env = self.case('plugins_empty_explicit')
        path = write_schema(cwd / 'app.json', 'empty_plugins')
        empty = cwd / 'empty'
        empty.mkdir()
        self.interactive('plugins_empty_explicit', cwd, env, [path, f'--plugins-dir={empty}'],
                         'empty_plugins')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    target = (ROOT / Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target/native-plugin-poc'))).resolve()
    parser.add_argument('--binary', type=Path, default=target / 'debug/tetelestui')
    parser.add_argument('--plugins-dir', type=Path, default=target / 'installed-level3-plugins')
    parser.add_argument('--cli-only', action='store_true', help='Skip dependent native fixture cases')
    args = parser.parse_args()
    binary = args.binary.resolve()
    plugins = args.plugins_dir.resolve()
    if not binary.is_file() or (not args.cli_only and not (plugins / 'libtetelestui_plugin_greeting.so').is_file()):
        parser.error('Build the production binary and fixtures with test_level3.sh first.')
    LOGS.mkdir(exist_ok=True)
    output = LOGS / f'tetelestui_gate4_{dt.datetime.now():%Y%m%d_%H%M%S}'
    output.mkdir()
    gate2.OUT = output
    report = {'passed': False, 'cases': []}
    try:
        with tempfile.TemporaryDirectory(prefix='tetelestui-cli-gate-') as directory:
            gate = CliGate(Path(directory), output, binary, plugins)
            report['cases'] = gate.results
            gate.run(cli_only=args.cli_only)
            if args.cli_only:
                report['blocked'] = 'Five native discovery cases require successful Level 3 fixtures.'
            report['passed'] = len(gate.results) == 36 and all(
                result['status'] == 'PASS' for result in gate.results)
    except Exception as error:
        report['error'] = str(error)
        report['traceback'] = traceback.format_exc()
    (output / 'summary.json').write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(f'Gate 4: {"PASS" if report["passed"] else "NEEDS REVIEW"}')
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    if not os.environ.get('TETELESTUI_TEST_LOG_DIR') and sys.argv[1:] != ['--self-test']:
        from verification_bundle import main as bundle_main
        raise SystemExit(bundle_main(['gate4', *sys.argv[1:]]))
    raise SystemExit(main())
