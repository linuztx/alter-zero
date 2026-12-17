#!/usr/bin/env bash
# Phase 197 — a terminal hangup ends the input stream even without SIGHUP
#
# A launcher can give the app a terminal without making it the controlling
# terminal of its session. Closing the master then wakes the reader with EOF
# instead of killing the app. The reader used to retry forever at full CPU.
# Own the master here so we can close it and still wait on the real process
# (vendor/README.md, docs/performance/idle-cpu.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

if ! python3 - "$APP_ABS" <<'PY'; then
import fcntl, os, pathlib, pty, select, shlex, struct, subprocess, sys, termios, time

def read_until(master, marker):
    deadline = time.monotonic() + 10
    data = b""
    while marker not in data:
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([master], [], [], left)[0]:
            raise RuntimeError(f"no {marker!r} in {data[-200:]!r}")
        data += os.read(master, 16384)

def check_hangup(during_paint):
    master, slave = pty.openpty()
    # A large frame cannot fit the pty buffer. Close as soon as it starts.
    rows, cols = (180, 400) if during_paint else (30, 100)
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    home = pathlib.Path(os.environ["HOME"])
    app = subprocess.Popen(shlex.split(sys.argv[1]), stdin=slave, stdout=slave,
                           start_new_session=True, cwd=home)
    os.close(slave)
    child = None
    try:
        read_until(master, b"\x1b[6n")
        os.write(master, b"\x1b[1;1R")
        read_until(master, b"\x1b[?2026l")
        if during_paint:
            # A write error can win the race with EOF. The shell must still
            # be stopped before the app exits, just as for a normal quit.
            os.write(master, b"!echo $$ > shell-pid; exec sleep 30")
            read_until(master, b"shell-pid")
            os.write(master, b"\r")
            read_until(master, b"Running")
            pidfile = home / "shell-pid"
            deadline = time.monotonic() + 5
            while not pidfile.exists() or not pidfile.read_text().strip():
                if time.monotonic() >= deadline:
                    raise RuntimeError("shell never started")
                time.sleep(0.02)
            child = int(pidfile.read_text())
            os.kill(child, 0)
            os.write(master, b"\x0f")
            read_until(master, b"\x1b[?1049h")
        else:
            # Record a turn so shutdown would normally print a resume hint.
            os.write(master, b"!echo hangup-$((6*7))")
            read_until(master, b"hangup-")
            os.write(master, b"\r")
            read_until(master, b"hangup-42")
        os.close(master)
        # Restoring a vanished tty can return an I/O error. A panic, signal
        # death or a reader still spinning on EOF is a failure.
        code = app.wait(timeout=5)
        if code not in (0, 1):
            raise RuntimeError(f"unexpected exit status {code}")
        if child is not None:
            try:
                os.kill(child, 0)
            except ProcessLookupError:
                child = None
            else:
                raise RuntimeError("command outlived the terminal")
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()
        if child is not None:
            try:
                os.kill(child, 9)
            except ProcessLookupError:
                pass

check_hangup(False)
check_hangup(True)
PY
	fail "the app and its shell did not shut down cleanly after a hangup"
fi
