#!/usr/bin/env bash
# Phase 216 — one blank row stands between a parallel batch and the status line

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A cell settles shorter than it ran, and the strip keeps the rows it gives up
# for the next cell to land on (docs/architecture/slow-stream.md). In a batch
# the next cell is up already: nothing came for those rows, and three blank ones
# stood under the last `⎿ Waiting…` for as long as the next call ran. The stub
# asks for four commands at once:
#   1. one that prints a page as it exits, and like any script takes a moment
#      to be gone. Its cell settles straight from its `⎿ Running…` row, without
#      opening a tail it would have to give back (docs/tools/tool-streaming.md
#      *The tail waits out a burst*);
#   2. one that says nothing until this phase lets it go, so the gap is read
#      under a call that is certainly running;
#   3. one that prints for longer than the tail waits, whose cell does settle
#      shorter: three rows, its first block being one line;
#   4. another that says nothing, under which those rows are let go.
S216="${S}_batchgap"
RAW216="$SMOKE_TMP/batch.raw"
WORK="$(work_dir batch)"
{
	printf 'Title: One of five searches\nURL: https://example.com/one\n\n'
	seq 1 97
} >"$WORK/page.txt"
python3 - "$SMOKE_TMP" <<'PY' &
import json, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root = Path(sys.argv[1])
page = "cat page.txt; sleep 0.05"
held = "until [ -e %s ]; do sleep 0.05; done; " + page
commands = [
    "sleep 0.5; " + page,
    held % "second",
    "echo replies; echo; for i in 1 2 3 4 5 6 7 8; do echo reply $i; sleep 0.1; done",
    held % "fourth",
]


class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(b'{"data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)))
        if body["messages"][-1]["role"] == "user":
            calls = [{"index": i, "id": f"call_216_{i}", "type": "function",
                      "function": {"name": "bash", "arguments": json.dumps({"command": command})}}
                     for i, command in enumerate(commands)]
            deltas = [({"tool_calls": calls}, None), ({}, "tool_calls")]
        else:
            deltas = [({"content": "All four are back."}, None), ({}, "stop")]
        frames = ["data: " + json.dumps({"choices": [{"delta": delta, "finish_reason": finish}]})
                  for delta, finish in deltas]
        self.answer("\n\n".join([*frames, "data: [DONE]", ""]).encode(), "text/event-stream")

    def answer(self, data, kind):
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
(root / "port.new").write_text(str(server.server_port))
(root / "port.new").rename(root / "port")
server.serve_forever()
PY
smoke_on_exit "kill $! 2>/dev/null"
wait_file 10 "$SMOKE_TMP/port" . || fail "the stub never started"
cat >"$SMOKE_TMP/providers216.toml" <<EOF
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
EOF
BATCH_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers216.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -c "$WORK" "$S216" 87 50 "$BATCH_APP"
tmux pipe-pane -t "$S216" -o "cat > '$RAW216'"
submit "$S216" "look four things up at once"

# gap CAPTURE — the blank rows straight above the status line.
gap() {
	awk '/esc to interrupt/ { print blank + 0; exit } { blank = /[^ ]/ ? 0 : blank + 1 }' <<<"$1"
}
one_blank_row() { [ "$(gap "$(pane "$S216")")" = 1 ]; }
# running N — the Nth call of the batch is up and running: N-1 cells are done,
# and the ones behind it wait.
running() {
	local shown
	shown="$(pane "$S216")"
	[ "$(grep -cF 'ctrl+o to expand' <<<"$shown")" -eq $(($1 - 1)) ] &&
		[ "$(grep -cF '⎿  Waiting…' <<<"$shown")" -eq $((4 - $1)) ] &&
		grep -qF '⎿  Running…' <<<"$shown"
}

# 1 and 2. A page printed on the way out leaves nothing behind.
poll 20 running 2 || fail "the first call never settled over a running second"
poll 5 one_blank_row
shown="$(pane "$S216")"
dump "the first call done, the second running" "$shown"
expect_eq "$(gap "$shown")" 1 "blank rows stand between the batch and the status line"
tails="$(grep -aoE '\+[0-9]+ lines? \([0-9]+s · wait 2m\)' "$RAW216" | head -3)"
expect_eq "$tails" "" "a command that prints as it exits flashed the tail of its output"

# 3 and 4. A call that ran with its tail open gives rows back. They are held
# for the next one to print on, then let go.
touch "$WORK/second"
poll 20 running 4 || fail "the third call never settled over a running fourth"
expect_file_has "$RAW216" -a -E '\+[0-9]+ lines? \([0-9]+s · wait 2m\)' "the third call never tailed its output, so it gave nothing back"
poll 5 one_blank_row
shown="$(pane "$S216")"
dump "the third call done, the fourth running" "$shown"
expect_eq "$(gap "$shown")" 1 "blank rows stand under a call that has nothing to print on them"

touch "$WORK/fourth"
settled="$(wait_settled 20 "$S216" -S - -- -E "^$SUMMARY_RE")" || fail "the turn never settled"
dump "the settled turn" "$settled"
expect_eq "$(grep -cF '● Bash(' <<<"$settled")" 4 "the settled turn should hold the four calls"
expect_has "$settled" -F "All four are back." "the reply is missing"
