#!/usr/bin/env bash
# Phase 210 — a size the terminal takes on while the app is starting
#
# A terminal is not always its final size when the program in it starts:
# `docker run -it` sizes it a moment later, and a tiling window manager tiles
# the window it has just opened. No SIGWINCH is heard before the EventStream
# exists, so a size read once, ahead of the cursor query, was kept until the
# next resize: a box of the wrong width, or nothing at all from a terminal
# that began at no size (docs/architecture/design.md, the third invariant).
# Own the pty here, to size it at the exact moment.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

if ! python3 - "$APP_ABS" <<'PY'; then
import fcntl, os, pty, select, shlex, signal, struct, subprocess, sys, termios, time

RULE = "─".encode() * 100

def start(first, resize_at, answer_first):
    master, slave = pty.openpty()

    def size(cols, rows):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    data = bytearray()

    def wait_for(marker, what):
        deadline = time.monotonic() + 10
        while marker not in data:
            left = deadline - time.monotonic()
            if left <= 0 or not select.select([master], [], [], left)[0]:
                raise RuntimeError(f"{what}: no {marker[:24]!r}; last {bytes(data[-200:])!r}")
            data.extend(os.read(master, 16384))

    size(*first)
    app = subprocess.Popen(shlex.split(sys.argv[1]), stdin=slave, stdout=slave,
                           start_new_session=True, cwd=os.environ["HOME"])
    try:
        wait_for(b"\x1b[6n", "the cursor query")
        if answer_first:
            os.write(master, b"\x1b[1;1R")
        wait_for(resize_at, "the moment to resize")
        size(100, 30)
        # The pty is not the child's controlling terminal.
        os.kill(app.pid, signal.SIGWINCH)
        if not answer_first:
            os.write(master, b"\x1b[1;1R")
        # Nothing else is sent: the box must come out at the new width by
        # itself.
        wait_for(RULE, f"a box 100 columns wide after {first}")
        return bytes(data)
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()
        os.close(slave)
        os.close(master)

for first in ((0, 0), (80, 24)):
    # While the app waits for the cursor's place. It is known before anything
    # is drawn, so the terminal's own scrollback is left alone.
    if b"\x1b[3J" in start(first, b"\x1b[6n", answer_first=False):
        raise RuntimeError(f"a size known before the first frame purged the scrollback ({first})")
    # And between that answer and the first event read.
    start(first, b"\x1b[?2004h", answer_first=True)
PY
	fail "a size set while the app starts must reach its first frames"
fi
