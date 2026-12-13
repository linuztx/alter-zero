#!/usr/bin/env python3
"""Configured idle RAM on Linux. See docs/performance/memory.md before running."""
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile
import time


TOOLS = {'az': 'Alter Zero', 'claude': 'Claude Code', 'codex': 'Codex CLI',
         'opencode': 'OpenCode'}


def ready(tool, screen):
    if tool == 'az':
        return '? shortcuts' in screen and re.search(r'^❯\s*$', screen, re.M) is not None
    if tool == 'claude':
        return re.search(r'^❯[ \t\u00a0]*(?:Try .*|$)\n─', screen, re.M) is not None
    if tool == 'codex':
        return 'for shortcuts' in screen and re.search(r'^›', screen, re.M) is not None
    return 'Ask anything' in screen and 'ctrl+p commands' in screen


def sample(root, processes, proc=Path('/proc')):
    children = {}
    for line in processes.splitlines():
        pid, parent = map(int, line.split())
        children.setdefault(parent, []).append(pid)
    pending = [root]
    pss = rss = 0
    while pending:
        pid = pending.pop()
        pending.extend(children.get(pid, ()))
        try:
            rollup = (proc / str(pid) / 'smaps_rollup').read_text()
        except (FileNotFoundError, ProcessLookupError):
            if pid == root:
                raise
            continue  # A helper exited or became a zombie after ps.
        fields = dict(re.findall(r'^(Pss|Rss):\s+(\d+)', rollup, re.M))
        pss += int(fields['Pss'])
        rss += int(fields['Rss'])
    return pss, rss


def medians(readings):
    return tuple(map(median, zip(*readings)))


def launch(tool):
    with tempfile.TemporaryDirectory() as directory:
        tmux = ['tmux', '-S', f'{directory}/socket', '-f', '/dev/null']

        def at_prompt():
            screen = subprocess.check_output(tmux + ['capture-pane', '-p'], text=True)
            return ready(tool, screen)

        try:
            root = int(subprocess.check_output(tmux + [
                'new-session', '-dP', '-F', '#{pane_pid}', '-x', '120', '-y', '36',
                f'exec {tool}']))
            deadline = time.monotonic() + 45
            while not at_prompt():
                if time.monotonic() >= deadline:
                    raise RuntimeError(f'{tool}: no prompt; check login and project trust')
                time.sleep(0.25)
            time.sleep(8)
            readings = []
            for index in range(5):
                if index:
                    time.sleep(1)
                if not at_prompt():
                    raise RuntimeError(f'{tool}: lost prompt during sampling')
                processes = subprocess.check_output(['ps', '-eo', 'pid=,ppid='], text=True)
                readings.append(sample(root, processes))
            return medians(readings)
        finally:
            subprocess.run(tmux + ['kill-server'], stderr=subprocess.DEVNULL)


def main():
    versions = {tool: subprocess.check_output([tool, '--version'], text=True).strip()
                for tool in TOOLS}
    runs = {tool: [] for tool in TOOLS}
    for number in range(1, 4):
        for tool in TOOLS:
            print(f'Round {number}: {tool}', file=sys.stderr, flush=True)
            runs[tool].append(launch(tool))
    print('| Harness | Command | Version output | PSS (MiB) | RSS (MiB) |')
    print('| --- | --- | --- | ---: | ---: |')
    for tool, name in TOOLS.items():
        pss, rss = medians(runs[tool])
        print(f'| {name} | `{tool}` | {versions[tool]} | {pss/1024:.2f} | {rss/1024:.2f} |')


if __name__ == '__main__':
    main()
