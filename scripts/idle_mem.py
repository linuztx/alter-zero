#!/usr/bin/env python3
"""Configured idle RAM and CPU on Linux.

See docs/performance/memory.md and docs/performance/idle-cpu.md before running.
The startup comparison in docs/performance/startup.md shares the prompt and scope.
"""
import argparse
from contextlib import contextmanager
from pathlib import Path
import re
import shlex
import shutil
from statistics import median
import subprocess
import sys
import tempfile
import time


TOOLS = {'az': 'Alter Zero', 'claude': 'Claude Code', 'codex': 'Codex CLI',
         'opencode': 'OpenCode'}
RAM_SAMPLES = 5
CPU_SECONDS = 30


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


def cpu_scope(root, unit, proc=Path('/proc'), cgroups=Path('/sys/fs/cgroup')):
    # Never attribute the terminal's shared cgroup to the CLI.
    for line in (proc / str(root) / 'cgroup').read_text().splitlines():
        if line.startswith('0::/') and line.endswith('/' + unit):
            return cgroups / line[4:]
    raise RuntimeError(f'PID {root} is not in the expected cgroup v2 scope {unit}')


def cpu_reading(scope):
    fields = dict(line.split() for line in (scope / 'cpu.stat').read_text().splitlines())
    return time.monotonic_ns(), int(fields['usage_usec'])


def cpu_percent(start, end):
    elapsed_ns = end[0] - start[0]
    used_us = end[1] - start[1]
    if elapsed_ns <= 0 or used_us < 0:
        raise ValueError('invalid CPU interval or counter reset')
    return 100 * used_us * 1000 / elapsed_ns


def report_cpu(start, end):
    percent = cpu_percent(start, end)
    print(f'  {(end[1]-start[1])/1000:.3f} ms CPU in {(end[0]-start[0])/1e9:.3f} s'
          f' ({percent:.6f}%)', file=sys.stderr)
    return percent


def cpu_supported():
    if not shutil.which('systemd-run') or not shutil.which('systemctl'):
        return False
    if not Path('/sys/fs/cgroup/cgroup.controllers').is_file():
        return False
    return subprocess.run(['systemctl', '--user', 'show', '--property=Version'],
                          stdout=subprocess.DEVNULL).returncode == 0


def measure(tool, root, at_prompt, scope):
    readings = []
    start = cpu_reading(scope) if scope is not None else None
    first = time.monotonic()
    # Sample RAM as before, then keep verifying the prompt through the CPU window.
    for index in range(CPU_SECONDS + 1 if start else RAM_SAMPLES):
        if index:
            time.sleep(max(0, first + index - time.monotonic()))
        if not at_prompt():
            raise RuntimeError(f'{tool}: lost prompt during sampling')
        if index < RAM_SAMPLES:
            processes = subprocess.check_output(['ps', '-eo', 'pid=,ppid='], text=True)
            readings.append(sample(root, processes))
    if start is None:
        return medians(readings)
    percent = report_cpu(start, cpu_reading(scope))
    return (*medians(readings), percent)


def screen(tmux):
    return subprocess.check_output(tmux + ['capture-pane', '-p'], text=True)


@contextmanager
def prompt(tool, cpu, *, command=None, poll=0.25):
    """Yield the first recognized prompt, keeping the private pane and scope alive."""
    with tempfile.TemporaryDirectory() as directory:
        tmux = ['tmux', '-S', f'{directory}/socket', '-f', '/dev/null']
        command = command or [tool]
        scope = None
        if cpu:
            unit = f'alter-zero-idle-{Path(directory).name}.scope'
            command = ['systemd-run', '--user', '--scope', '--quiet', f'--unit={unit}',
                       '--', *command]

        try:
            root = int(subprocess.check_output(tmux + [
                'new-session', '-dP', '-F', '#{pane_pid}', '-x', '120', '-y', '36',
                f'exec {shlex.join(command)}']))
            deadline = time.monotonic() + 45
            while not ready(tool, screen(tmux)):
                if time.monotonic() >= deadline:
                    raise RuntimeError(f'{tool}: no prompt; check login and project trust')
                time.sleep(poll)
            if cpu:
                scope = cpu_scope(root, unit)
            yield tmux, root, scope
        finally:
            subprocess.run(tmux + ['kill-server'], stderr=subprocess.DEVNULL)
            if cpu:
                # A helper can survive the pane. The scope may also be gone already.
                stop = subprocess.run(['systemctl', '--user', 'stop', unit],
                                      stderr=subprocess.DEVNULL)
                if stop.returncode and scope is not None and scope.exists():
                    raise RuntimeError(f'could not stop {unit}')


def launch(tool, cpu=False):
    with prompt(tool, cpu) as (tmux, root, scope):
        time.sleep(8)
        return measure(tool, root, lambda: ready(tool, screen(tmux)), scope)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cpu', action='store_true',
                        help=f'also measure {CPU_SECONDS} s of CPU per launch (systemd user scopes)')
    args = parser.parse_args(argv)
    if args.cpu and not cpu_supported():
        parser.error('--cpu requires cgroup v2, systemd-run and a running systemd user manager')
    versions = {tool: subprocess.check_output([tool, '--version'], text=True).strip()
                for tool in TOOLS}
    runs = {tool: [] for tool in TOOLS}
    for number in range(1, 4):
        for tool in TOOLS:
            print(f'Round {number}: {tool}', file=sys.stderr, flush=True)
            runs[tool].append(launch(tool, cpu=args.cpu))
    print('| Harness | Command | Version output | PSS (MiB) | RSS (MiB) |'
          + (' CPU (one core) |' if args.cpu else ''))
    print('| --- | --- | --- | ---: | ---: |' + (' ---: |' if args.cpu else ''))
    for tool, name in TOOLS.items():
        pss, rss, *cpu = medians(runs[tool])
        print(f'| {name} | `{tool}` | {versions[tool]} | {pss/1024:.2f} | {rss/1024:.2f} |'
              + (f' {cpu[0]:.3f}% |' if args.cpu else ''))


if __name__ == '__main__':
    main()
