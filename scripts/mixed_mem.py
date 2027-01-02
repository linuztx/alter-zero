#!/usr/bin/env python3
"""Offline mixed-workload RAM stress probe for the real CLI. Linux + tmux.

python3 scripts/mixed_mem.py target/release/alter-zero --turns 6

A loopback Chat Completions stand-in drives each turn through one round of
parallel tool calls -- a `bash` command printing --bash-kib of output and a
`read` of a --read-lines source file -- and then a long markdown reply
(--reply-kib of headings, code blocks and tables). After the turns it opens
Ctrl+O and Ctrl+D, resizes the terminal both ways, runs /clear and then
/resume of the session it recorded, reading /proc RSS at every stage. No API
key is used and nothing the fixture writes is executed.

--wrap runs the binary under a prefix command, e.g. valgrind's massif, and
--massif-snapshots DIR takes a detailed massif snapshot at every stage
through vgdb (`docs/performance/memory.md`, *A stress replay*). --turns-only stops after
the turns, for a short profile of what a turn allocates.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


def reply_text(kib, turn):
    parts = [f'## Turn {turn} findings\n\nHere is what the commands showed.\n\n']
    size = len(parts[0])
    section = 0
    while size < kib * 1024:
        section += 1
        block = (f'### Section {section}\n\nThe parser walks every record and keeps **only** the '
                 f'fields it reads; see `src/lib{section}.rs` for the shape.\n\n'
                 + '```rust\n' + ''.join(
                     f'fn handler_{section}_{k}(input: &str) -> Option<usize> {{ input.find("needle_{k}") }}\n'
                     for k in range(12)) + '```\n\n'
                 + '| column | value | note |\n|---|---|---|\n' + ''.join(
                     f'| row {k} | {k * section} | item {k} of section {section} |\n' for k in range(8)) + '\n')
        parts.append(block)
        size += len(block)
    return ''.join(parts)


def memory(pid):
    status = Path(f'/proc/{pid}/status').read_text()
    result = {}
    for field, key in [('VmRSS', 'rss_kib'), ('VmHWM', 'peak_kib'), ('RssAnon', 'anon_kib'), ('RssFile', 'file_kib')]:
        match = re.search(rf'^{field}:\s+(\d+)', status, re.M)
        if match:
            result[key] = int(match.group(1))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--turns', type=int, default=6)
    parser.add_argument('--bash-kib', type=int, default=2048)
    parser.add_argument('--read-lines', type=int, default=4000)
    parser.add_argument('--reply-kib', type=int, default=24)
    parser.add_argument('--turns-only', action='store_true')
    parser.add_argument('--wrap', default='', help='prefix command for the binary, e.g. "valgrind --tool=massif"')
    parser.add_argument('--massif-snapshots', type=Path, help='take a vgdb detailed_snapshot here at every stage')
    parser.add_argument('--timeout', type=float, default=180, help='seconds each wait may take')
    parser.add_argument('--output', type=Path)
    parser.add_argument('--keep', action='store_true')
    args = parser.parse_args()
    if min(args.turns, args.bash_kib, args.read_lines, args.reply_kib) < 1:
        parser.error('--turns, --bash-kib, --read-lines and --reply-kib must be positive')
    if not Path('/proc/self/status').exists():
        parser.error('this resident-memory probe requires Linux /proc')
    if shutil.which('tmux') is None:
        parser.error('tmux must be available on PATH')
    binary = args.binary.resolve(strict=True)
    if not os.access(binary, os.X_OK):
        parser.error('binary is not executable')
    wrap = shlex.split(args.wrap)
    slow = 3.0 if wrap else 1.0
    scratch = Path(__file__).resolve().parent.parent / 'work'
    scratch.mkdir(exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix='mixed-memory-', dir=scratch))
    for folder in ['cfg', 'sessions', 'skills', 'agents', 'project/src']:
        (root / folder).mkdir(parents=True, exist_ok=True)
    # Keep the whole stress history in context: no summarization request.
    (root / 'cfg' / 'settings.json').write_text('{"auto_compact": false}\n')
    big = root / 'project' / 'src' / 'big.rs'
    big.write_text(''.join(f'pub fn generated_function_{i}(value: u64) -> u64 {{ value.wrapping_mul({i}) ^ {i % 9999} }}\n'
                           for i in range(args.read_lines)))
    sock = str(root / 'tmux.sock')
    turn_counter = [0]
    requests = []

    class Stub(BaseHTTPRequestHandler):
        protocol_version = 'HTTP/1.1'

        def do_GET(self):
            body = b'{"object":"list","data":[{"id":"memory-fixture-model","context_length":1000000}]}'
            self.send_response(200)
            self.send_header('content-type', 'application/json')
            self.send_header('content-length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            body = self.rfile.read(int(self.headers.get('content-length') or 0))
            messages = json.loads(body)['messages']
            requests.append({'bytes': len(body), 'messages': len(messages), 'last_role': messages[-1]['role']})
            self.send_response(200)
            self.send_header('content-type', 'text/event-stream')
            self.send_header('connection', 'close')
            self.end_headers()

            def frame(delta, finish=None):
                payload = {'choices': [{'delta': delta, 'finish_reason': finish}]}
                self.wfile.write(('data: ' + json.dumps(payload) + '\n\n').encode())
                self.wfile.flush()
            if messages[-1]['role'] == 'user':
                turn_counter[0] += 1
                turn = turn_counter[0]
                frame({'content': f'Turn {turn}: running the checks.\n\n'})
                calls = [
                    ('bash', {'command': f'head -c {args.bash_kib * 1024} /dev/zero | tr "\\0" "x" | fold -w 120; echo; echo done {turn}',
                              'description': 'Print a large log'}),
                    ('read', {'file_path': str(big)}),
                ]
                for index, (name, arguments) in enumerate(calls):
                    frame({'tool_calls': [{'index': index, 'id': f'call_{turn}_{index}', 'type': 'function',
                                           'function': {'name': name, 'arguments': ''}}]})
                    text = json.dumps(arguments)
                    for at in range(0, len(text), 256):
                        frame({'tool_calls': [{'index': index, 'function': {'arguments': text[at:at + 256]}}]})
                frame({}, 'tool_calls')
            else:
                text = reply_text(args.reply_kib, turn_counter[0])
                for at in range(0, len(text), 96):
                    frame({'content': text[at:at + 96]})
                frame({}, 'stop')
            self.wfile.write(b'data: [DONE]\n\n')
            self.wfile.flush()

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(('127.0.0.1', 0), Stub)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    providers = root / 'providers.toml'
    providers.write_text('[providers.fixture]\nname = "Memory fixture"\n[providers.fixture.kwargs]\napi_base = "http://127.0.0.1:%d/v1"\n' % server.server_port)
    overrides = {
        'NO_PROXY': '127.0.0.1', 'no_proxy': '127.0.0.1',
        'ALTER_ZERO_CONFIG_DIR': str(root / 'cfg'), 'ALTER_ZERO_SESSIONS_DIR': str(root / 'sessions'),
        'ALTER_ZERO_SKILLS_DIR': str(root / 'skills'), 'ALTER_ZERO_AGENTS_DIR': str(root / 'agents'),
        'ALTER_ZERO_PROVIDERS_FILE': str(providers), 'ALTER_ZERO_PROVIDER': 'fixture',
        'ALTER_ZERO_MODEL': 'memory-fixture-model', 'FIXTURE_API_KEY': 'stand-in',
        'ALTER_ZERO_HISTORY_FILE': '/dev/null', 'ALTER_ZERO_CHECKPOINTS': '0',
        'ALTER_ZERO_PROJECT_CONFIG': '0', 'ALTER_ZERO_PROJECT_DOC_MAX_BYTES': '0',
        'ALTER_ZERO_TELEMETRY': '0', 'ALTER_ZERO_UPDATE_CHECK': '0',
        'ALTER_ZERO_ANNOUNCEMENTS': '0', 'ALTER_ZERO_TIPS': '0',
        'ALTER_ZERO_MASCOT_ANIMATION': '0', 'ALTER_ZERO_VERBOSE': '1',
        'ALTER_ZERO_PERMISSIONS': '0', 'ALTER_ZERO_CONTEXT_WINDOW': '1000000',
    }
    # Isolate all app-specific overrides and model keys; keep the runtime's
    # proxy, CA trust and the caller's MALLOC_* tunables.
    inherited = {key: value for key, value in os.environ.items()
                 if not key.startswith(('ALTER_ZERO_', 'HERDR_'))
                 and not key.endswith('API_KEY')
                 and key not in {'OLLAMA_HOST', 'NO_COLOR', 'DISPLAY', 'WAYLAND_DISPLAY', 'XAUTHORITY'}}

    def tmux(*parts):
        proc = subprocess.run(['tmux', '-S', sock, '-f', '/dev/null', *map(str, parts)],
                              capture_output=True, text=True, env=inherited)
        if proc.returncode:
            raise RuntimeError(proc.stderr)
        return proc.stdout

    def pane():
        return tmux('capture-pane', '-t', 'memory', '-p', '-S', '-200')

    def wait_for(check, timeout=args.timeout):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if check():
                return
            time.sleep(.1)
        raise RuntimeError('timed out\n' + pane())

    def summaries():
        total = 0
        for rollout in (root / 'sessions').rglob('*.jsonl'):
            for line in rollout.read_text().splitlines():
                try:
                    total += json.loads(line).get('type') == 'summary'
                except ValueError:
                    pass
        return total

    def send(text):
        tmux('send-keys', '-t', 'memory', '-l', text)
        wait_for(lambda: text in pane())
        time.sleep(.2)
        tmux('send-keys', '-t', 'memory', 'Enter')

    readings = []

    def sample(stage):
        reading = {'stage': stage, **memory(pid)}
        readings.append(reading)
        print(json.dumps(reading), flush=True)
        if args.massif_snapshots:
            args.massif_snapshots.mkdir(parents=True, exist_ok=True)
            out = args.massif_snapshots / f'snap-{len(readings):02d}-{stage}.txt'
            subprocess.run(['vgdb', f'--pid={pid}', 'detailed_snapshot', str(out)],
                           capture_output=True, timeout=600)

    def stages():
        tmux('send-keys', '-t', 'memory', 'C-o')
        wait_for(lambda: 'T R A N S C R I P T' in pane())
        time.sleep(slow)
        sample('transcript_open')
        tmux('send-keys', '-t', 'memory', 'C-o')
        time.sleep(.5)
        tmux('send-keys', '-t', 'memory', 'C-d')
        time.sleep(slow)
        sample('context_open')
        tmux('send-keys', '-t', 'memory', 'C-d')
        time.sleep(.5)
        tmux('resize-window', '-t', 'memory', '-x', 90, '-y', 30)
        time.sleep(slow)
        sample('resize_90')
        tmux('resize-window', '-t', 'memory', '-x', 120, '-y', 40)
        time.sleep(slow)
        sample('resize_120')
        send('/clear')
        time.sleep(slow)
        sample('clear')
        send('/resume')
        time.sleep(slow)
        tmux('send-keys', '-t', 'memory', 'Enter')
        # Every reply ends on a table row; the cleared screen and the
        # picker's previews hold none.
        wait_for(lambda: 'item 7 of section' in pane())
        time.sleep(slow)
        sample('resume')

    pid = None
    try:
        command = 'exec ' + shlex.join(['env', *[f'{key}={val}' for key, val in overrides.items()], *wrap, str(binary)])
        tmux('new-session', '-d', '-s', 'memory', '-x', 120, '-y', 40, '-c', root / 'project', command)
        pid = int(tmux('display-message', '-p', '-t', 'memory', '#{pane_pid}').strip())
        wait_for(lambda: '❯' in pane(), 120 if wrap else 20)
        time.sleep(.5)
        sample('startup')
        for turn in range(1, args.turns + 1):
            send(f'Check the build log, revision {turn}.')
            wait_for(lambda: summaries() >= turn)
            time.sleep(slow / 2)
            sample(f'turn_{turn}')
        if not args.turns_only:
            stages()
        if args.output:
            args.output.write_text(json.dumps({
                'binary': str(binary), 'turns': args.turns, 'bash_kib': args.bash_kib,
                'read_lines': args.read_lines, 'reply_kib': args.reply_kib,
                'readings': readings, 'requests': requests}, indent=2) + '\n')
        if wrap:
            # A profiler writes its report as the process exits: quit cleanly.
            send('/quit')
            deadline = time.monotonic() + 300
            while time.monotonic() < deadline and Path(f'/proc/{pid}').exists():
                time.sleep(1)
    finally:
        subprocess.run(['tmux', '-S', sock, '-f', '/dev/null', 'kill-server'], capture_output=True, env=inherited)
        server.shutdown()
        server.server_close()
        if args.keep:
            print(f'kept {root}', flush=True)
        else:
            shutil.rmtree(root, ignore_errors=True)


if __name__ == '__main__':
    main()
