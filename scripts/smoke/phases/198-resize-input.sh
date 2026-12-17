#!/usr/bin/env bash
# Phase 198 — a resize and a key ready together must both reach the app
#
# Stop draining the pty as the first large Ctrl+O paint starts. It cannot
# fit in the pty buffer, so the next input poll can see both edges at once.
# Returning the first event used to strand the other until another resize
# or key (vendor/README.md). Send neither until both effects are visible.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

if ! python3 - "$APP_ABS" <<'PY'; then
import fcntl, os, pty, select, shlex, signal, struct, subprocess, sys, termios, time

def resize(cols):
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 120, cols, 0, 0))

def wait_for(*markers):
    deadline = time.monotonic() + 10
    data = bytearray()
    while not all(marker in data for marker in markers):
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([master], [], [], left)[0]:
            missing = [marker for marker in markers if marker not in data]
            raise RuntimeError(f"missing {missing!r} in {data[-200:]!r}")
        data.extend(os.read(master, 4096))

master, slave = pty.openpty()
resize(480)
app = subprocess.Popen(shlex.split(sys.argv[1]), stdin=slave, stdout=slave,
                       start_new_session=True, cwd=os.environ["HOME"])
try:
    wait_for(b"\x1b[6n")
    os.write(master, b"\x1b[1;1R")
    wait_for(b"\x1b[?2026l")
    for cols in (450, 480):
        os.write(master, b"\x0f")
        wait_for(b"\x1b[?1049h")
        resize(cols)
        # The pty is not the child's controlling terminal.
        os.kill(app.pid, signal.SIGWINCH)
        os.write(master, b"q")
        # q leaves the alternate screen, and the width change forces a
        # purge rebuild. Either event may be delivered first.
        wait_for(b"\x1b[?1049l", b"\x1b[3J")
finally:
    if app.poll() is None:
        app.kill()
        app.wait()
    os.close(slave)
    os.close(master)
PY
	fail "a simultaneous resize and q must both reach the app without further input"
fi
