#!/usr/bin/env bash
# Phase 211 — a reply that is only a newline shows nothing, and the text after it starts clean

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A provider trims the whitespace a reply opens on, once per request. A
# newline after a thought in the middle of one opens a second run of text, so
# it reached the screen: a bullet beside nothing over a blank row, with the
# composer pushed down two rows to make room for them.
#
# It is no message at all, so a notice landing on it took the text and
# committed nothing, and left the renderer counting bytes of a text that was
# gone. The next words were cut by that many, and inside a character that is a
# panic (docs/rendering/markdown.md *A reply that is still blank*).
#
# The stub holds the newline there until /goal has printed its notice, then
# sends a word that opens on a three-byte character.
S211="${S}_blankreply"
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

        send({"content": "Starting here."})
        send({"reasoning_content": "Short thought"})
        send({"content": "\n"})
        deadline = time.monotonic() + 60
        while not (root / "go").exists() and time.monotonic() < deadline:
            time.sleep(0.05)
        send({"content": "界 Ready."})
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
cat >"$SMOKE_TMP/providers211.toml" <<EOF2
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
EOF2
BLANK_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers211.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -c "$(work_dir blankreply)" "$S211" 87 38 "$BLANK_APP"
tmux set-option -t "$S211" remain-on-exit on
submit "$S211" "say something"
blank="$(wait_pane 15 "$S211" -F "Thought for ")" || fail "the thought never settled"
# The newline came with the thought's end; give a bullet the time to show.
sleep 0.5
blank="$(pane "$S211")"
dump "a newline after the thought" "$blank"
expect_has "$blank" -F "● Starting here." "the text before the thought is gone"
expect_lacks "$blank" -E '^● *$' "a bullet stands beside no text"
thought="$(grep -nF "Thought for " <<<"$blank" | cut -d: -f1)"
under="$(grep -nF "esc to interrupt" <<<"$blank" | cut -d: -f1)"
expect_eq "$under" "$((thought + 2))" "the status line should sit one blank row under the thought"

keys "$S211" C-o
overlay="$(wait_pane 10 "$S211" -F "Short thought")" || fail "Ctrl+O never opened"
dump "the same moment in the Ctrl+O transcript" "$overlay"
expect_lacks "$overlay" -E '^● *$' "the transcript shows a bullet beside no text"
keys "$S211" C-o
wait_for 10 "$S211" -F "esc to interrupt" || fail "Ctrl+O never closed"

submit "$S211" "/goal"
wait_for 10 "$S211" -F "No goal is currently set" || fail "the notice never printed"
touch "$SMOKE_TMP/go"
ready="$(wait_pane 15 "$S211" -E "^$SUMMARY_RE|panicked")" || fail "the turn never settled"
dump "the text after the notice" "$ready"
expect_lacks "$ready" -F "panicked" "the text after a blank reply crashed the app"
expect_has "$ready" -F "● 界 Ready." "the text after a blank reply is not whole"
