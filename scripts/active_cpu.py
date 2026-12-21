#!/usr/bin/env python3
"""Measure configured CLI startup and CPU while editing a draft on Linux.

Uses your profiles, types and clears text, and never submits a message.
See docs/performance/startup.md and docs/performance/input-latency.md.
"""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import idle_mem


POLL = 0.005
MARKER = 'zqx'
TYPED = 'check the changes'
PASTED = ' for bugs'
KEY_INTERVAL = 0.1
PROMPTS = {'az': '❯', 'claude': '❯', 'codex': '›', 'opencode': '┃'}


def timed_command(tool, stamp):
    # Start the clock inside the scope so tmux and systemd setup are excluded.
    launcher = """import os, sys, time
with open(sys.argv[1], 'w') as stamp:
    stamp.write(str(time.monotonic_ns()))
os.execvp(sys.argv[2], sys.argv[2:])
"""
    return [sys.executable, '-c', launcher, str(stamp), tool]


def shows(tool, screen, draft):
    if not draft:
        return idle_mem.ready(tool, screen)
    for line in screen.splitlines():
        line = line.lstrip()
        if line.startswith(PROMPTS[tool]) and line[1:].strip() == draft:
            return True
    return False


def wait_for_draft(tool, tmux, draft):
    deadline = time.monotonic() + 3
    while not shows(tool, idle_mem.screen(tmux), draft):
        if time.monotonic() >= deadline:
            raise RuntimeError(f'{tool}: expected composer text {draft!r}')
        time.sleep(POLL)


def edit(tool, tmux, scope):
    wait_for_draft(tool, tmux, '')
    start = idle_mem.cpu_reading(scope)
    due = time.monotonic()

    def action(*args):
        nonlocal due
        subprocess.run(tmux + list(args), check=True)
        due += KEY_INTERVAL
        remaining = due - time.monotonic()
        if remaining < 0:
            raise RuntimeError(f'{tool}: missed editing cadence')
        time.sleep(remaining)

    for _ in range(3):
        for char in TYPED:
            action('send-keys', '-l', char)
        wait_for_draft(tool, tmux, TYPED)
        action('set-buffer', '--', PASTED, ';', 'paste-buffer', '-dp')
        wait_for_draft(tool, tmux, TYPED + PASTED)
        for _ in TYPED + PASTED:
            action('send-keys', 'BSpace')
        wait_for_draft(tool, tmux, '')
    return idle_mem.report_cpu(start, idle_mem.cpu_reading(scope))


def launch(tool):
    with tempfile.TemporaryDirectory() as directory:
        stamp = Path(directory) / 'start'
        command = timed_command(tool, stamp)
        with idle_mem.prompt(tool, True, command=command, poll=POLL) as (tmux, _, scope):
            subprocess.run(tmux + ['send-keys', '-l', MARKER], check=True)
            wait_for_draft(tool, tmux, MARKER)
            startup_ms = (time.monotonic_ns() - int(stamp.read_text())) / 1e6
            print(f'  {startup_ms:.3f} ms to first input', file=sys.stderr)
            subprocess.run(tmux + ['send-keys', '-N', str(len(MARKER)), 'BSpace'], check=True)
            wait_for_draft(tool, tmux, '')
            time.sleep(8)
            return startup_ms, edit(tool, tmux, scope)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args(argv)
    if not idle_mem.cpu_supported():
        parser.error('requires cgroup v2, systemd-run and a running systemd user manager')
    versions = {tool: subprocess.check_output([tool, '--version'], text=True).strip()
                for tool in idle_mem.TOOLS}
    runs = {tool: [] for tool in idle_mem.TOOLS}
    for number in range(1, 4):
        for tool in idle_mem.TOOLS:
            print(f'Round {number}: {tool}', file=sys.stderr, flush=True)
            runs[tool].append(launch(tool))
    print('| Harness | Command | Version output | Startup | Active CPU (one core) |')
    print('| --- | --- | --- | ---: | ---: |')
    for tool, name in idle_mem.TOOLS.items():
        startup, percent = idle_mem.medians(runs[tool])
        print(f'| {name} | `{tool}` | {versions[tool]} | {startup:.0f} ms | {percent:.3f}% |')


if __name__ == '__main__':
    main()
