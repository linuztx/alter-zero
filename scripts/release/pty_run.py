#!/usr/bin/env python3
"""Run a command on a terminal of its own and keep every byte it writes, so
the selftest can read what install.sh draws on a terminal
(docs/distribution/installer-hatching.md).

    python3 scripts/release/pty_run.py [--type WHEN KEYS] [--limit SECONDS] COLS ROWS OUTPUT CMD [ARG...]

The command runs on a new pseudo-terminal, COLS columns by ROWS rows from
its first byte, which is also its controlling terminal: `stty size
</dev/tty` answers as a real terminal would. Everything it writes, escape
codes included (and the terminal's own CR before each LF), goes to OUTPUT,
and this exits with the command's status: 128 + N for a signal N, or 124 if
it is still running after 60 seconds (--limit SECONDS), when it is killed,
whether or not it has closed the terminal by then.

With --type, KEYS are typed on the terminal once the command has written
WHEN, escape codes aside, as someone at the keyboard would: Enter is a CR,
Ctrl+C a byte 3. The terminal's line discipline handles them as it would a
person's keys, echoing them or raising a signal.
"""
import fcntl
import os
import pty
import re
import select
import signal
import struct
import sys
import termios
import time

LIMIT_SECONDS = 60
ESCAPE = re.compile(rb"\x1b\[[0-9;?]*[A-Za-z]")


def main():
    args = sys.argv[1:]
    typing = None
    limit = LIMIT_SECONDS
    while args[:1] in (["--type"], ["--limit"]):
        if args[0] == "--type":
            typing = (os.fsencode(args[1]), os.fsencode(args[2]))
            args = args[3:]
        else:
            limit = float(args[1])
            args = args[2:]
    cols, rows, output = int(args[0]), int(args[1]), args[2]
    argv = args[3:]
    pid, master = pty.fork()
    if pid == 0:
        # The child's side of the terminal: sized before anything runs, so
        # the first `stty size` already reads COLS x ROWS.
        fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        os.execvp(argv[0], argv)
    written = []
    deadline = time.monotonic() + limit
    timed_out = False
    while True:
        left = deadline - time.monotonic()
        if left <= 0:
            timed_out = True
            os.kill(pid, signal.SIGKILL)
            break
        ready, _, _ = select.select([master], [], [], min(left, 0.5))
        if not ready:
            continue
        try:
            data = os.read(master, 65536)
        except OSError:
            # EIO on Linux once the command and everything it started have
            # closed the terminal; macOS reads an empty string instead.
            data = b""
        if not data:
            break
        written.append(data)
        if typing and typing[0] in ESCAPE.sub(b"", b"".join(written)):
            os.write(master, typing[1])
            typing = None
    # The terminal can close before the command ends: one that shuts its side
    # and goes on running is held to the same deadline.
    status = None
    while status is None:
        done, waited = os.waitpid(pid, os.WNOHANG)
        if done:
            status = waited
        elif time.monotonic() >= deadline:
            timed_out = True
            os.kill(pid, signal.SIGKILL)
            _, status = os.waitpid(pid, 0)
        else:
            time.sleep(0.05)
    with open(output, "wb") as fh:
        fh.write(b"".join(written))
    if timed_out:
        sys.exit(124)
    if os.WIFSIGNALED(status):
        sys.exit(128 + os.WTERMSIG(status))
    sys.exit(os.WEXITSTATUS(status))


main()
