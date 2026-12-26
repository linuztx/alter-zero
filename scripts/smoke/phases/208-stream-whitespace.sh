#!/usr/bin/env bash
# Phase 208 — a blank reply segment keeps the strip still and resets before the next answer

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The provider trims leading whitespace once per request. A newline after
# an intermediate thought starts a new segment in the same request, so it
# reaches the strip. Hold it there until /goal has split the reply again.
session="${S}_whitespace"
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
        self.rfile.read(int(self.headers["content-length"]))
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()

        def emit(**delta):
            part = {"choices": [{"delta": delta}]}
            self.wfile.write(f"data: {json.dumps(part)}\n\n".encode())

        emit(content="Starting here.")
        emit(reasoning_content="Short thought")
        emit(content="\n")
        self.wfile.flush()
        deadline = time.monotonic() + 40
        while not (root / "answer").exists():
            if time.monotonic() >= deadline:
                return
            time.sleep(0.05)

        emit(content="界 Ready.")
        self.wfile.write(b'data: {"choices":[{"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n')

server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
if ! wait_file 5 "$SMOKE_TMP/port" -E '^[0-9]+$'; then
	fail "the loopback provider never started"
	exit 1
fi
cat >"$SMOKE_TMP/providers.toml" <<TOML
[providers.stub]
name = "Stub"
[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
TOML
provider="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_VERBOSE=0 ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"
launch -c "$(work_dir whitespace)" "$session" 87 38 "$provider $BIN_ABS" || exit 1
tmux set-option -t "$session" remain-on-exit on
submit "$session" "Hello"
blank="$(wait_pane 10 "$session" -F 'Thought for ')" || fail "the thought never settled"
dump "a newline after an intermediate thought" "$blank"
expect_has "$blank" -F "● Starting here." "the text before the thought disappeared"
expect_lacks "$blank" -E '^● *$' "the blank reply flashed a bullet"
thought="$(grep -nF 'Thought for ' <<<"$blank" | cut -d: -f1)"
spinner="$(grep -nF 'esc to interrupt' <<<"$blank" | cut -d: -f1)"
expect_eq "$spinner" "$((thought + 2))" "the blank reply moved the composer"

keys "$session" C-o
transcript="$(wait_pane 5 "$session" -F 'Short thought')" || fail "the transcript never opened"
dump "the same reply in Ctrl+O" "$transcript"
expect_lacks "$transcript" -E '^● *$' "the blank reply flashed a bullet in Ctrl+O"
keys "$session" C-o
wait_for 5 "$session" -F 'esc to interrupt' || fail "Ctrl+O did not return to the turn"

# A notice consumes the blank segment. Reusing its byte offset (1) on
# the next chunk would split the first multibyte character and panic.
submit "$session" "/goal"
wait_for 5 "$session" -F 'No goal is currently set' || fail "the notice never arrived"
touch "$SMOKE_TMP/answer"
answer="$(wait_pane 10 "$session" -E "^$SUMMARY_RE|panicked")" || fail "the turn never settled"
dump "the next segment" "$answer"
expect_has "$answer" -F "● 界 Ready." "the multibyte reply after the notice is missing"
expect_lacks "$answer" -F 'panicked' "the renderer reused the previous segment's byte offset"
