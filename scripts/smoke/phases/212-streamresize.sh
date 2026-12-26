#!/usr/bin/env bash
# Phase 212 — a resize mid-reply redraws what the reply had said in the same frame

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A resize purges the screen and its scrollback and writes them again
# (docs/architecture/flicker.md). The rows of a reply still streaming were
# left for the draw after it, so everything above the strip's few rows was gone
# for a frame, on every step of a dragged window edge.
#
# Phase 17 reads the screen once it has settled, which hides that; this one
# reads the frame itself. The stub stops the reply at its hardest place: under
# a list, in a paragraph of many rows whose last words have just opened a
# `**`. Nothing of that line may be written until the marker closes, except
# the rows that had been written before it opened.
S212="${S}_streamresize"
RAW212="$SMOKE_TMP/resize.raw"
python3 - "$SMOKE_TMP" <<'PY' &
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root = Path(sys.argv[1])

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"data":[{"id":"stub-model"}]}')

    def do_POST(self):
        self.rfile.read(int(self.headers.get("content-length") or 0))
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()

        def send(delta, finish=None):
            choice = {"delta": delta, "finish_reason": finish}
            self.wfile.write(f"data: {json.dumps({'choices': [choice]})}\n\n".encode())
            self.wfile.flush()

        for n in range(1, 21):
            send({"content": f"- step{n:02d} of the plan\n"})
        send({"content": "\n"})
        for n in range(1, 121):
            send({"content": f"word{n:03d} "})
            time.sleep(0.002)
        send({"content": "**and the end"})
        (root / "held").touch()
        deadline = time.monotonic() + 60
        while not (root / "go").exists() and time.monotonic() < deadline:
            time.sleep(0.05)
        send({"content": " in bold**."})
        send({}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")

    def log_message(self, *_args):
        pass

server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
(root / "port.new").write_text(str(server.server_port))
(root / "port.new").rename(root / "port")
server.serve_forever()
PY
smoke_on_exit "kill $! 2>/dev/null"
wait_file 10 "$SMOKE_TMP/port" . || fail "the stub never started"
cat >"$SMOKE_TMP/providers212.toml" <<EOF2
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
EOF2
RESIZE_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers212.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -c "$(work_dir streamresize)" "$S212" 80 24 "$RESIZE_APP"
submit "$S212" "write a long answer"
poll 20 test -e "$SMOKE_TMP/held" || fail "the reply never reached the place it is held at"
before="$(wait_pane 10 "$S212" -S - -- -F "word120")" || fail "the paragraph never reached the screen"
dump "the reply, held in the middle of a line" "$before"
tmux pipe-pane -t "$S212" -o "cat > '$RAW212'"
tmux resize-window -t "$S212" -x 72 -y 12
poll 10 grep -q $'\x1b\\[3J' "$RAW212" || fail "the resize never rebuilt the screen"
sleep 0.5
tmux pipe-pane -t "$S212"
resized="$(pane "$S212" -S -)"
dump "after the resize" "$resized"
touch "$SMOKE_TMP/go"
settled="$(wait_pane 15 "$S212" -S - -- -E "^$SUMMARY_RE")" || fail "the turn never settled"
dump "the settled reply" "$settled"

# The frame that purged: everything the reply had said, once each.
python3 - "$RAW212" <<'PY' || fail "the frame that purged the screen left part of the reply for a later one"
import re, sys

data = open(sys.argv[1], "rb").read()
frames = re.findall(rb"\x1b\[\?2026h(.*?)\x1b\[\?2026l", data, re.S)
purged = [frame.partition(b"\x1b[3J")[2].decode() for frame in frames if b"\x1b[3J" in frame]
if not purged:
    sys.exit("no synchronized frame holds the purge")
said = ["step%02d" % n for n in range(1, 21)] + ["word%03d" % n for n in range(1, 121)]
for n, frame in enumerate(purged, 1):
    wrong = ["%s ×%d" % (mark, frame.count(mark)) for mark in said if frame.count(mark) != 1]
    print("purge %d of %d: %d of %d marks once" % (n, len(purged), len(said) - len(wrong), len(said)))
    if wrong:
        sys.exit("not written exactly once: " + ", ".join(wrong[:12]))
PY
for mark in step01 step20 word001 word060 word120; do
	expect_eq "$(grep -cF "$mark" <<<"$settled")" 1 "the settled reply should hold '$mark' once"
done
