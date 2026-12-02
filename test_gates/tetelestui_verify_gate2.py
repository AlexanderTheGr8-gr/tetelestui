#!/usr/bin/env python3
"""Tetelestui Gate 2: real PTY-based interactive smoke tests (Python stdlib only)."""

import datetime as dt
import errno
import fcntl
import json
import os
import pathlib
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import termios
import time

EXAMPLE = 'schema_runtime_app_examples'
BINARY = 'tetelestui'


def find_project_root():
    script_path = pathlib.Path(__file__).resolve()
    for candidate in (*script_path.parents, pathlib.Path.cwd().resolve()):
        if ((candidate / 'Cargo.toml').is_file()
                and (candidate / 'examples' / f'{EXAMPLE}.rs').is_file()):
            return candidate
    return script_path.parent.parent


ROOT = find_project_root()
STAMP = dt.datetime.now().strftime('%Y%m%d_%H%M%S')
LOGS = pathlib.Path(os.environ.get('TETELESTUI_TEST_LOG_DIR', ROOT / 'logs'))
DEBUG_LOG_PATH = LOGS / 'schema_runtime_app_debug.log'
OUT = LOGS / f'tetelestui_gate2_{STAMP}'
CASES = [
    ('playground_medium', 'examples/app/interactive_adapters_breakpoints.json', (42, 105), [
        (0.9, 'key', b'\t'), (1.3, 'key', b'\x1b[12~'),  # F2: open FileDialog
        (1.9, 'resize', (45, 150)), (2.3, 'resize', (32, 65)),
        (2.8, 'key', b'\x1b'), (3.5, 'key', b'q'),
    ]),
    ('playground_small', 'examples/app/interactive_adapters_breakpoints.json', (32, 65), [
        (0.9, 'key', b'\t'), (1.25, 'key', b'\x1b[B'),
        (1.6, 'key', b'\x1b[<0;12;12M\x1b[<0;12;12m'),
        (2.4, 'key', b'q'),
    ]),
    ('playground_large', 'examples/app/interactive_adapters_breakpoints.json', (48, 160), [
        (0.9, 'key', b'\t'), (1.25, 'key', b'\t'),
        (1.6, 'key', b'\x1b[Z'), (2.2, 'key', b'q'),
    ]),
    ('roadmap_reference', 'Roadmap_Based_Schema_Example.json', (42, 110), [
        (1.0, 'key', b'\t'), (1.4, 'key', b'\x1b[B'),
        (2.0, 'key', b'q'),
    ]),
]


def save(path, text):
    path.write_text(text, encoding='utf-8')


def read_exit(pid):
    try:
        waited, status = os.waitpid(pid, os.WNOHANG)
    except ChildProcessError:
        return None
    if not waited:
        return None
    if os.WIFEXITED(status):
        return os.WEXITSTATUS(status)
    if os.WIFSIGNALED(status):
        return -os.WTERMSIG(status)
    return -1


def resize(fd, pid, rows, columns):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', rows, columns, 0, 0))
    os.kill(pid, signal.SIGWINCH)


def summarize_debug(path):
    observations = {'snapshots': 0, 'max_event_count': 0, 'max_render_count': 0,
                    'focus_ids': [], 'file_dialog_open': False, 'last_event': None}
    if not path.exists():
        return observations
    focus_ids = set()
    for line in path.read_text(encoding='utf-8', errors='replace').splitlines():
        if not line.startswith('{'):
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        observations['snapshots'] += 1
        observations['max_event_count'] = max(observations['max_event_count'], event.get('event_count', 0))
        observations['max_render_count'] = max(observations['max_render_count'], event.get('render_count', 0))
        observations['last_event'] = event.get('last_event')
        if event.get('focus'):
            focus_ids.add(event['focus'])
        widgets = event.get('widgets') or {}
        if isinstance(widgets, dict) and (widgets.get('file_dialog') or {}).get('active') is True:
            observations['file_dialog_open'] = True
    observations['focus_ids'] = sorted(focus_ids)
    return observations


def has_app_error_screen(terminal_data):
    # Ratatui emits cursor movements between words, not literal spaces.
    # Detect the error-panel heading after stripping terminal controls.
    without_csi = re.sub(rb'\x1b\[[0-?]*[ -/]*[@-~]', b'', terminal_data)
    normalized = re.sub(rb'[^a-z0-9]', b'', without_csi.lower())
    return b'schemaruntimeapperror' in normalized


def clean_cli_environment():
    env = os.environ.copy()
    for key in ('TETELESTUI_SCHEMA_PATH', 'TETELESTUI_SCHEMA',
                'TETELESTUI_PLUGINS_DIR', 'TETELESTUI_DEBUG_LOG',
                'TETELESTUI_RUNTIME_DEBUG', 'TETELESTUI_ALLOW_PROCESSES',
                'TETELESTUI_ALLOW_OS'):
        env.pop(key, None)
    return env


def cargo_binary_path():
    target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target'))
    return (ROOT / target / 'debug' / BINARY).resolve()


# The PTY is a byte stream, not a terminal emulator. Crossterm can ask
# for a cursor-position report when rat-salsa clears a restored terminal.
# Full-screen gate cases do not depend on the exact cursor coordinates;
# reply with a valid home position, including requests split across reads.
CURSOR_QUERY = b'\x1b[6n'
CURSOR_REPLY = b'\x1b[1;1R'


def cursor_position_requests(tail, chunk):
    combined = tail + chunk
    return combined.count(CURSOR_QUERY), combined[-(len(CURSOR_QUERY) - 1):]


def run_tui(binary, name, schema, dimensions, schedule, *, argv=None,
            cwd=None, environment=None, require_debug=True, append_debug=True):
    debug_path = OUT / f'{name}_debug.log'
    if debug_path.exists():
        debug_path.unlink()
    env = clean_cli_environment() if environment is None else environment.copy()
    env.update(TERM='xterm-256color', COLUMNS=str(dimensions[1]), LINES=str(dimensions[0]),
               TETELESTUI_DEBUG_LOG=str(debug_path))
    if argv is None:
        empty_plugins = OUT / 'empty_plugins'
        empty_plugins.mkdir(exist_ok=True)
        argv = [str(ROOT / schema), '--plugins-dir', str(empty_plugins)]
    cwd = ROOT if cwd is None else cwd
    pid, fd = pty.fork()
    if pid == 0:
        try:
            os.chdir(cwd)
            os.execve(str(binary), [str(binary), *map(str, argv),
                                    *(['--debug'] if append_debug else [])], env)
        except BaseException as err:
            print(f'Unable to launch TUI: {err}', file=sys.stderr)
            os._exit(127)

    os.set_blocking(fd, False)
    resize(fd, pid, *dimensions)
    data = bytearray()
    cursor_query_tail = b''
    next_action = 0
    started = time.monotonic()
    ready_at = None
    schedule_delay = 0.0
    wait_started = None
    exit_code = None
    limit = max((t for t, _, _ in schedule), default=0.0) + 7.0
    timed_out = False

    try:
        while True:
            now = time.monotonic()
            # Start the input schedule only after the app initialized its
            # terminal and wrote its initial debug snapshot.
            if ready_at is None:
                if require_debug and debug_path.is_file() and debug_path.stat().st_size > 0:
                    ready_at = now
                elif not require_debug and b'\x1b[?1049h' in data:
                    ready_at = now
            elapsed = now - ready_at - schedule_delay if ready_at is not None else 0.0
            while (ready_at is not None and next_action < len(schedule)
                   and elapsed >= schedule[next_action][0]):
                _, kind, value = schedule[next_action]
                if kind == 'wait':
                    # Wait for the application to observe an earlier action.
                    # Shift the remaining schedule rather than sending queued
                    # input in a burst as soon as the condition is satisfied.
                    if not value(debug_path):
                        if wait_started is None:
                            wait_started = now
                        break
                    if wait_started is not None:
                        schedule_delay += now - wait_started
                        elapsed = now - ready_at - schedule_delay
                        wait_started = None
                else:
                    try:
                        if kind == 'resize':
                            resize(fd, pid, *value)
                        else:
                            os.write(fd, value)
                    except OSError:
                        pass
                next_action += 1
            try:
                ready, _, _ = select.select([fd], [], [], 0.06)
                if ready:
                    chunk = os.read(fd, 65536)
                    if chunk:
                        requests, cursor_query_tail = cursor_position_requests(cursor_query_tail, chunk)
                        if requests:
                            os.write(fd, CURSOR_REPLY * requests)
                        if len(data) < 2_000_000:
                            data.extend(chunk[:2_000_000 - len(data)])
            except OSError as err:
                if err.errno not in (errno.EIO, errno.EBADF):
                    raise
            exit_code = read_exit(pid)
            if exit_code is not None:
                # The final return value may still be queued in the PTY after
                # waitpid reports exit. Read the remainder before decoding it.
                while len(data) < 2_000_000:
                    try:
                        chunk = os.read(fd, min(65536, 2_000_000 - len(data)))
                    except OSError as err:
                        if err.errno not in (errno.EIO, errno.EBADF, errno.EAGAIN):
                            raise
                        break
                    if not chunk:
                        break
                    data.extend(chunk)
                break
            if ((ready_at is None and now - started > 15.0)
                    or (wait_started is not None and now - wait_started > 15.0)
                    or (wait_started is None and elapsed > limit)):
                timed_out = True
                os.kill(pid, signal.SIGTERM)
                time.sleep(0.2)
                exit_code = read_exit(pid)
                if exit_code is None:
                    os.kill(pid, signal.SIGKILL)
                    os.waitpid(pid, 0)
                    exit_code = -signal.SIGKILL
                break
    finally:
        os.close(fd)

    tty_file = OUT / f'{name}_terminal.log'
    tty_file.write_bytes(bytes(data))
    debug = summarize_debug(debug_path)
    screen_error = has_app_error_screen(bytes(data))
    succeeded = (exit_code == 0 and not timed_out and not screen_error
                 and (not require_debug or debug['max_event_count'] > 0))
    result = {'name': name, 'schema': schema, 'exit_code': exit_code,
              'timed_out': timed_out, 'screen_error': screen_error,
              'status': 'PASS' if succeeded else 'FAIL', **debug}
    if timed_out and wait_started is not None:
        result['blocked_schedule_step'] = next_action
    return result


def verify_cursor_position_reply():
    # Exercise the actual PTY loop with a child waiting for two DSR replies,
    # not just the byte matcher. No Rust toolchain is required for this test.
    import tempfile

    global OUT
    saved_out = OUT
    try:
        with tempfile.TemporaryDirectory(prefix='tetelestui-cursor-test-') as tmp:
            OUT = pathlib.Path(tmp)
            child = OUT / 'child.py'
            child.write_text(
                "import os, time, tty\n"
                "tty.setraw(0)\n"
                "os.write(1, b'\\x1b[?1049h')\n"
                "for chunks in [(b'\\x1b[', b'6n'), (b'\\x1b[6n',)]:\n"
                "    for chunk in chunks:\n"
                "        os.write(1, chunk)\n"
                "        time.sleep(0.08)\n"
                "    reply = b''\n"
                "    while len(reply) < 6:\n"
                "        reply += os.read(0, 6 - len(reply))\n"
                "    assert reply == b'\\x1b[1;1R', reply\n"
                "assert os.read(0, 1) == b'q'\n"
                "os.write(1, b'\\x1b[?1049l')\n",
                encoding='utf-8',
            )
            result = run_tui(sys.executable, 'cursor_reply', 'synthetic', (24, 80),
                             [(0.8, 'key', b'q')], argv=[child], cwd=OUT,
                             require_debug=False)
            assert result['status'] == 'PASS', result
    finally:
        OUT = saved_out


def verify_schedule_wait():
    import tempfile

    global OUT
    saved_out = OUT
    try:
        with tempfile.TemporaryDirectory(prefix='tetelestui-schedule-test-') as tmp:
            OUT = pathlib.Path(tmp)
            child = OUT / 'child.py'
            child.write_text(
                "import os, select, time, tty\n"
                "from pathlib import Path\n"
                "tty.setraw(0)\n"
                "os.write(1, b'\\x1b[?1049h')\n"
                "assert os.read(0, 1) == b'a'\n"
                "assert not select.select([0], [], [], 0.7)[0]\n"
                "Path(os.environ['TETELESTUI_DEBUG_LOG']).write_text('ready')\n"
                "assert not select.select([0], [], [], 0.1)[0]\n"
                "assert os.read(0, 1) == b'b'\n"
                "os.write(1, b'\\x1b[?1049l')\n",
                encoding='utf-8',
            )
            result = run_tui(
                sys.executable, 'schedule_wait', 'synthetic', (24, 80),
                [(0.1, 'key', b'a'), (0.2, 'wait', lambda path: path.exists()),
                 (0.5, 'key', b'b')],
                argv=[child], cwd=OUT, require_debug=False,
            )
            assert result['status'] == 'PASS', result
    finally:
        OUT = saved_out


def main():
    if len(sys.argv) == 2 and sys.argv[1] == '--self-test':
        assert has_app_error_screen(b'\x1b[1;1Hschema\x1b[1;8Hruntime\x1b[1;16Happ\x1b[1;20Herror')
        assert not has_app_error_screen(b'\x1b[1;1Hinteractive adapters showcase')
        print('Gate 2 error-screen detection self-test: PASS')
        for split in range(len(CURSOR_QUERY) + 1):
            first, tail = cursor_position_requests(b'', CURSOR_QUERY[:split])
            second, tail = cursor_position_requests(tail, CURSOR_QUERY[split:])
            third, _ = cursor_position_requests(tail, b'other output')
            assert first + second == 1 and third == 0
        requests, _ = cursor_position_requests(b'', CURSOR_QUERY * 2)
        assert requests == 2
        verify_cursor_position_reply()
        print('Gate 2 PTY cursor-position response self-test: PASS')
        verify_schedule_wait()
        print('Gate 2 PTY state-aware schedule self-test: PASS')
        return 0
    if not (ROOT / 'Cargo.toml').exists() or not (ROOT / 'examples' / f'{EXAMPLE}.rs').exists():
        print(f'ERROR: Tetelestui project root not found near {__file__}.', file=sys.stderr)
        return 2
    LOGS.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(exist_ok=False)
    cmd = ['cargo', 'build', '--locked', '--bin', BINARY,
           '--example', 'level1_runner_verification']
    print('Building production TUI executable ...', flush=True)
    build = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, text=True, errors='replace')
    save(OUT / 'build.log', build.stdout)
    results = []
    if build.returncode:
        print(f'BUILD FAILED (exit={build.returncode}); see build.log', flush=True)
    else:
        binary = cargo_binary_path()
        for name, schema, dimensions, schedule in CASES:
            print(f'Running {name} ... ', end='', flush=True)
            try:
                result = run_tui(binary, name, schema, dimensions, schedule)
            except Exception as err:
                result = {'name': name, 'status': 'ERROR', 'error': str(err)}
            results.append(result)
            print(result['status'], flush=True)
        from tetelestui_verify_gate3 import extract_cli_result
        runner = binary.parent / 'examples' / 'level1_runner_verification'
        for name, argv, schedule in (
            ('level1_delayed_key', [], [(0.5, 'key', b'q')]),
            ('level1_prequeued_delay', ['--prequeued'], []),
        ):
            print(f'Running {name} ... ', end='', flush=True)
            try:
                result = run_tui(runner, name, name, (20, 80), schedule,
                                 argv=argv, require_debug=False)
                actual = extract_cli_result((OUT / f'{name}_terminal.log').read_bytes())
                expected = {'marker': 'resumed', 'preserved': True}
                result.update(actual=actual, expected=expected)
                if actual != expected:
                    result['status'] = 'FAIL'
            except Exception as err:
                result = {'name': name, 'status': 'ERROR', 'error': str(err)}
            results.append(result)
            print(result['status'], flush=True)
    report = {'build_exit': build.returncode, 'scenarios': results,
              'pass': build.returncode == 0 and len(results) == len(CASES) + 2
                      and all(case['status'] == 'PASS' for case in results)}
    save(OUT / 'summary.json', json.dumps(report, indent=2) + '\n')
    print(f'\nResult: {"PASS" if report["pass"] else "NEEDS REVIEW"}')
    return 0 if report['pass'] else 1


if __name__ == '__main__':
    if not os.environ.get('TETELESTUI_TEST_LOG_DIR') and sys.argv[1:] != ['--self-test']:
        from verification_bundle import main as bundle_main
        raise SystemExit(bundle_main(['gate2', *sys.argv[1:]]))
    raise SystemExit(main())
