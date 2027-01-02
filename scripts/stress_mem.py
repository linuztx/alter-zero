#!/usr/bin/env python3
"""Offline, real-CLI mixed-workload RAM stress probe (Linux, tmux;
docs/performance/memory.md).

python3 scripts/stress_mem.py target/release/alter-zero --turns 12

A loopback Chat Completions stand-in plays an agent that works hard every
turn: a parallel batch of `bash` commands with large outputs and a `read` of
a big source file, then an `edit` of that file and a `write` of a new one,
then a long markdown reply with a table and a code block, streamed in small
pieces. Each turn's prompt is new, so the conversation grows the way a real
working session does. The CLI's resident memory is sampled after every turn,
after Ctrl+O and Ctrl+D, after a resize both ways, after `/clear` and after
the turns that follow it. No API key is used and nothing leaves the machine.

`--output FILE` saves the readings as JSON; `--keep` keeps the scratch tree.
`--massif DIR` runs the binary under valgrind's massif and writes a detailed
heap snapshot per stage (`DIR/massif.turn_3` …, read with `ms_print`), which
names the allocation sites behind each reading; everything runs about thirty
times slower there, so ask for a few turns.
"""
import argparse
import hashlib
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


def big_source(lines):
    out = ['// A large file the agent reads and edits every turn.']
    for i in range(lines):
        out.append(f'pub fn item_{i}(value: usize) -> usize {{ value.wrapping_mul({i}).rotate_left(3) ^ 0x5bd1e995 }}')
    return '\n'.join(out) + '\n'


def written_file(turn, lines):
    out = [f'# Notes for revision {turn}', '']
    for i in range(lines):
        out.append(f'- step {i} of revision {turn}: check the invariant, record the result, move on')
    return '\n'.join(out) + '\n'


def long_reply(turn, lines):
    out = [f'## Revision {turn} summary', '',
           'The work below touched the reader, the cache and the request builder. '
           'Every change keeps the wire bytes identical and the rendering pixel for pixel. ' * 3, '',
           '| area | before | after | note |', '| --- | --- | --- | --- |']
    for i in range(12):
        out.append(f'| area {i} | {i * 17 % 101} kB | {i * 7 % 53} kB | measured over revision {turn} |')
    out += ['', '```rust']
    for i in range(lines // 2):
        out.append(f'    let value_{i} = table.get({i}).copied().unwrap_or_default() + offset; // revision {turn}')
    out += ['```', '']
    for i in range(lines // 2):
        out.append(f'{i + 1}. A point about revision {turn}: keep what the view shows, drop what it has seen, number {i}.')
    return '\n'.join(out) + '\n'


def memory(pid):
    status = Path(f'/proc/{pid}/status').read_text()
    result = {}
    for field, key in [('VmRSS', 'rss_kib'), ('VmHWM', 'peak_kib'), ('RssAnon', 'anon_kib'),
                       ('RssFile', 'file_kib'), ('Threads', 'threads')]:
        match = re.search(rf'^{field}:\s+(\d+)', status, re.M)
        if match:
            result[key] = int(match.group(1))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--turns', type=int, default=12)
    parser.add_argument('--after-clear', type=int, default=3, help='turns to run after /clear')
    parser.add_argument('--seq', type=int, default=60000, help='lines `seq` prints in the first command')
    parser.add_argument('--yes', type=int, default=20000, help='lines `yes` prints in the second command')
    parser.add_argument('--file-lines', type=int, default=3000, help='lines of the file read and edited')
    parser.add_argument('--write-lines', type=int, default=1500, help='lines of the file written each turn')
    parser.add_argument('--reply-lines', type=int, default=300, help='lines of the closing reply')
    parser.add_argument('--chunk', type=int, default=48, help='characters per streamed text piece')
    parser.add_argument('--verbose', action='store_true', help='each tool call its own cell (/settings Verbose output)')
    parser.add_argument('--massif', type=Path, help='heap snapshots per stage under valgrind massif, into DIR')
    parser.add_argument('--output', type=Path)
    parser.add_argument('--keep', action='store_true')
    args = parser.parse_args()
    if min(args.turns, args.seq, args.yes, args.file_lines, args.write_lines, args.reply_lines, args.chunk) < 1:
        parser.error('every size must be positive')
    if not Path('/proc/self/status').exists():
        parser.error('this resident-memory probe requires Linux /proc')
    if shutil.which('tmux') is None:
        parser.error('tmux must be available on PATH')
    binary = args.binary.resolve(strict=True)
    if args.massif and shutil.which('valgrind') is None:
        parser.error('--massif needs valgrind on PATH')
    slow = 10 if args.massif else 1
    scratch = Path(__file__).resolve().parent.parent / 'work'
    scratch.mkdir(exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix='stress-memory-', dir=scratch))
    for folder in ['cfg', 'sessions', 'skills', 'agents', 'project/gen']:
        (root / folder).mkdir(parents=True, exist_ok=True)
    # The whole stress history stays in context: no summarization request.
    (root / 'cfg' / 'settings.json').write_text('{"auto_compact": false}\n')
    big = root / 'project' / 'big.rs'
    big.write_text(big_source(args.file_lines))
    sock = str(root / 'tmux.sock')
    stats = {'requests': 0, 'max_request_bytes': 0, 'turns_seen': 0}

    class Stub(BaseHTTPRequestHandler):
        protocol_version = 'HTTP/1.1'

        def do_GET(self):
            body = b'{"object":"list","data":[{"id":"stress-model","context_length":4000000}]}'
            self.send_response(200)
            self.send_header('content-type', 'application/json')
            self.send_header('content-length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            raw = self.rfile.read(int(self.headers.get('content-length') or 0))
            stats['requests'] += 1
            stats['max_request_bytes'] = max(stats['max_request_bytes'], len(raw))
            messages = json.loads(raw)['messages']
            last_user = max(i for i, m in enumerate(messages) if m['role'] == 'user')
            rounds = sum(1 for m in messages[last_user:] if m['role'] == 'assistant' and m.get('tool_calls'))
            prompt = messages[last_user].get('content')
            if isinstance(prompt, list):
                prompt = ' '.join(p.get('text', '') for p in prompt if isinstance(p, dict))
            match = re.search(r'Revision (\d+)', prompt or '')
            turn = int(match.group(1)) if match else 0
            self.send_response(200)
            self.send_header('content-type', 'text/event-stream')
            self.send_header('connection', 'close')
            self.end_headers()

            def frame(payload):
                self.wfile.write(('data: ' + json.dumps(payload) + '\n\n').encode())

            def text(body):
                for at in range(0, len(body), args.chunk):
                    frame({'choices': [{'delta': {'content': body[at:at + args.chunk]}, 'finish_reason': None}]})

            def calls(specs):
                for index, (name, arguments) in enumerate(specs):
                    frame({'choices': [{'delta': {'tool_calls': [{'index': index, 'id': f'call_{turn}_{rounds}_{index}',
                           'type': 'function', 'function': {'name': name, 'arguments': ''}}]}, 'finish_reason': None}]})
                    encoded = json.dumps(arguments)
                    for at in range(0, len(encoded), 512):
                        frame({'choices': [{'delta': {'tool_calls': [{'index': index,
                               'function': {'arguments': encoded[at:at + 512]}}]}, 'finish_reason': None}]})
                frame({'choices': [{'delta': {}, 'finish_reason': 'tool_calls'}]})

            if rounds == 0:
                stats['turns_seen'] = max(stats['turns_seen'], turn)
                text(f'Starting revision {turn}: I will look at the numbers, the log and the source first.\n\n')
                calls([('bash', {'command': f'seq 1 {args.seq}', 'description': 'Print the sequence'}),
                       ('bash', {'command': f"yes 'lorem ipsum dolor sit amet, revision {turn}' | head -n {args.yes}",
                                 'description': 'Print the log'}),
                       ('read', {'file_path': str(big)})])
            elif rounds == 1:
                text('Now the edit and the notes.\n\n')
                old = f'pub fn item_{turn}(value: usize)'
                calls([('edit', {'file_path': str(big), 'old_string': old,
                                 'new_string': f'pub fn item_{turn}_r{turn}(value: usize)'}),
                       ('write', {'file_path': str(root / 'project' / 'gen' / f'turn_{turn}.md'),
                                  'content': written_file(turn, args.write_lines)})])
            else:
                text(long_reply(turn, args.reply_lines))
                frame({'choices': [{'delta': {}, 'finish_reason': 'stop'}]})
            frame({'choices': [], 'usage': {'prompt_tokens': len(raw) // 4, 'completion_tokens': 800,
                                            'total_tokens': len(raw) // 4 + 800}})
            self.wfile.write(b'data: [DONE]\n\n')
            self.wfile.flush()

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(('127.0.0.1', 0), Stub)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    providers = root / 'providers.toml'
    providers.write_text('[providers.stress]\nname = "Stress fixture"\n[providers.stress.kwargs]\n'
                         'api_base = "http://127.0.0.1:%d/v1"\n' % server.server_port)
    overrides = {
        'NO_PROXY': '127.0.0.1', 'no_proxy': '127.0.0.1',
        'ALTER_ZERO_CONFIG_DIR': str(root / 'cfg'), 'ALTER_ZERO_SESSIONS_DIR': str(root / 'sessions'),
        'ALTER_ZERO_SKILLS_DIR': str(root / 'skills'), 'ALTER_ZERO_AGENTS_DIR': str(root / 'agents'),
        'ALTER_ZERO_PROVIDERS_FILE': str(providers), 'ALTER_ZERO_PROVIDER': 'stress',
        'ALTER_ZERO_MODEL': 'stress-model', 'STRESS_API_KEY': 'stand-in',
        'ALTER_ZERO_HISTORY_FILE': '/dev/null', 'ALTER_ZERO_CHECKPOINTS': '0',
        'ALTER_ZERO_PROJECT_CONFIG': '0', 'ALTER_ZERO_PROJECT_DOC_MAX_BYTES': '0',
        'ALTER_ZERO_TELEMETRY': '0', 'ALTER_ZERO_UPDATE_CHECK': '0',
        'ALTER_ZERO_ANNOUNCEMENTS': '0', 'ALTER_ZERO_TIPS': '0',
        'ALTER_ZERO_MASCOT_ANIMATION': '0', 'ALTER_ZERO_PERMISSIONS': '0',
        'ALTER_ZERO_CONTEXT_WINDOW': '4000000', 'ALTER_ZERO_VERBOSE': '1' if args.verbose else '0',
    }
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
        return tmux('capture-pane', '-t', 'stress', '-p')

    def wait_for(check, timeout=300, interval=.05):
        deadline = time.monotonic() + timeout * slow
        while time.monotonic() < deadline:
            if check():
                return
            time.sleep(interval)
        raise RuntimeError('timed out\n' + pane())

    def summaries():
        total = 0
        for rollout in (root / 'sessions').rglob('*.jsonl'):
            with rollout.open() as handle:
                for line in handle:
                    if '"summary"' in line:
                        try:
                            total += json.loads(line).get('type') == 'summary'
                        except ValueError:
                            pass
        return total

    readings = []

    def pause(seconds):
        time.sleep(seconds * slow)

    def sample(stage):
        if args.massif:
            subprocess.run(['vgdb', f'--pid={pid}', 'detailed_snapshot', str(args.massif / f'massif.{stage}')],
                           capture_output=True, timeout=600)
        reading = {'stage': stage, **memory(pid)}
        readings.append(reading)
        print(json.dumps(reading), flush=True)

    def run_turn(turn, done_before):
        prompt = f'Keep improving the module. Revision {turn}.'
        tmux('send-keys', '-t', 'stress', '-l', prompt)
        wait_for(lambda: prompt in pane())
        pause(.2)
        tmux('send-keys', '-t', 'stress', 'Enter')
        wait_for(lambda: summaries() >= done_before + 1)
        pause(.6)

    try:
        launch = [str(binary)]
        if args.massif:
            args.massif.mkdir(parents=True, exist_ok=True)
            launch = ['valgrind', '--tool=massif', f'--massif-out-file={args.massif / "massif.out"}',
                      '--depth=40', '--threshold=0.5', '--vgdb=yes', *launch]
        command = 'exec ' + shlex.join(['env', *[f'{key}={val}' for key, val in overrides.items()], *launch])
        tmux('new-session', '-d', '-s', 'stress', '-x', 120, '-y', 40, '-c', root / 'project', command)
        pid = int(tmux('display-message', '-p', '-t', 'stress', '#{pane_pid}').strip())
        wait_for(lambda: '❯' in pane(), 20)
        pause(.5)
        sample('startup')
        started = time.monotonic()
        for turn in range(1, args.turns + 1):
            run_turn(turn, turn - 1)
            sample(f'turn_{turn}')
        elapsed = time.monotonic() - started
        tmux('send-keys', '-t', 'stress', 'C-o')
        wait_for(lambda: 'T R A N S C R I P T' in pane(), interval=.01)
        pause(.5)
        sample('transcript_open')
        tmux('send-keys', '-t', 'stress', 'C-o')
        pause(.3)
        tmux('send-keys', '-t', 'stress', 'C-d')
        pause(.8)
        sample('context_open')
        tmux('send-keys', '-t', 'stress', 'C-d')
        pause(.3)
        tmux('resize-window', '-t', 'stress', '-x', 90, '-y', 30)
        pause(1)
        tmux('resize-window', '-t', 'stress', '-x', 120, '-y', 40)
        pause(1)
        sample('resized')
        tmux('send-keys', '-t', 'stress', '-l', '/clear')
        wait_for(lambda: '/clear' in pane())
        pause(.2)
        tmux('send-keys', '-t', 'stress', 'Enter')
        wait_for(lambda: 'Revision' not in pane())
        pause(1)
        sample('clear')
        done = summaries()
        for extra in range(1, args.after_clear + 1):
            run_turn(args.turns + extra, done + extra - 1)
            sample(f'after_clear_{extra}')
        for path in (root / 'project' / 'gen').iterdir():
            expected = written_file(int(path.stem.split('_')[1]), args.write_lines)
            if path.read_text() != expected:
                raise RuntimeError(f'written file differs from the fixture: {path}')
        digest = hashlib.sha256(binary.read_bytes()).hexdigest()
        result = {'binary': str(binary), 'binary_sha256': digest, 'args': {k: str(v) for k, v in vars(args).items()},
                  'turn_seconds': round(elapsed / args.turns, 2), 'stub': stats, 'readings': readings}
        print(json.dumps({'turn_seconds': result['turn_seconds'], 'stub': stats}), flush=True)
        if args.output:
            args.output.write_text(json.dumps(result, indent=2) + '\n')
    finally:
        subprocess.run(['tmux', '-S', sock, '-f', '/dev/null', 'kill-server'], capture_output=True, env=inherited)
        server.shutdown()
        server.server_close()
        if args.keep:
            print(f'kept {root}', flush=True)
        else:
            shutil.rmtree(root)


if __name__ == '__main__':
    main()
